// SPDX-License-Identifier: CC0-1.0

//! WHO makes the write a completed run owes: every operation that reports the run finished.
//!
//! A run's output objects are owed at the location the run reports (`runOutputUri`) from the
//! instant its completion fell due, whether or not anybody polled. So the owed write is not
//! the private business of one reader: a client that learns a run is finished through ANY
//! reporting operation of this service — the read of one run, a listing, a batch reader — and
//! then reads that location through the object store's own API finds the objects there.
//!
//! The RULES under test:
//!
//! 1. Whichever reporting operation a client watches a run with, the outputs of a run that
//!    reached the modelled `COMPLETED` are at its output location once that operation reports
//!    it finished — at the key beneath `runOutputUri` the service stores them under, as the
//!    text a run's outputs document is written as, and stored the way a service's own upload
//!    stores them: under the object store's default media type for an upload that states
//!    none, carrying the CRC32 full-object checksum the upload declared, under the bucket's
//!    default encryption.
//! 2. A run that did NOT complete leaves NOTHING there: a run its caller cancelled and a run
//!    whose work this emulator could not carry out each leave the output bucket exactly as
//!    empty as the caller left it, so that bucket can still be deleted.
//!
//! The rows of rule 1 differ along which operation materialises the run's clock-due state,
//! and along whether the run is one `StartRun` started or one a batch submitted (and whether
//! its output is computed by a task or from the run's own parameter). The rows of rule 2
//! differ along WHY the run produced nothing — a cancel, or work that was not carried out.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — and reads the objects back
//! through Amazon S3's own `GetObject`, mounted on the same engine as the assembled router
//! mounts it. The harness is the one `run_output_objects` owns, and each row gets its own
//! emulator so that one row's reads cannot make another row's owed write.

use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_omics_omics::state::RUN_OUTPUTS_OBJECT_KEY;

use crate::run_output_objects::{definition_zip, Emulator, POLL_DEADLINE, POLL_PAUSE};

/// The bucket a run of this suite writes into. One per row, so a row's output location holds
/// nothing another row put there.
fn bucket_of(row: usize) -> String {
    format!("omics-owed-outputs-{row}")
}

/// The prefix inside it a run's `outputUri` names.
const OUTPUT_PREFIX: &str = "runs";

/// The workflow name every definition below declares, which is how the outputs document
/// qualifies each output.
const WORKFLOW_NAME: &str = "echoing";

/// The role every run of this suite is started with.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/OmicsWorkflowRole";

/// The `Content-Type` Amazon S3 reports for an object stored with no stated type: the default
/// the Amazon S3 User Guide gives such an upload. A run's outputs are written without a media
/// type of this service's own, so this is what a client reading them is served.
const DEFAULT_MEDIA_TYPE: &str = "binary/octet-stream";

/// The `ChecksumType` a one-shot upload's checksum is recorded under.
/// Source: `smithy_query(query="shape",shape="ChecksumType")` -> COMPOSITE | FULL_OBJECT.
const FULL_OBJECT_CHECKSUM_TYPE: &str = "FULL_OBJECT";

/// The `ServerSideEncryption` value a general purpose bucket's default encryption applies.
/// Source: `smithy_query(query="shape",shape="ServerSideEncryption")` -> AES256 | aws:backup |
/// aws:fsx | aws:kms | aws:kms:dsse; `AES256` is SSE-S3, which every bucket has by default.
const DEFAULT_SSE_ALGORITHM: &str = "AES256";

/// The run parameter the definitions below take, as a parameters document spells a
/// workflow's input: the input's name qualified by the workflow's own.
fn parameters(label: &str) -> Value {
    let mut document = serde_json::Map::new();
    document.insert(format!("{WORKFLOW_NAME}.label"), json!(label));
    Value::Object(document)
}

/// The outputs document a run of those definitions must leave: the workflow's one output,
/// qualified by the workflow's own name, carrying `echoed`.
fn outputs(echoed: &str) -> Value {
    let mut document = serde_json::Map::new();
    document.insert(format!("{WORKFLOW_NAME}.echoed"), json!(echoed));
    Value::Object(document)
}

/// A definition whose single output is computed from the run's own parameter, with no task.
fn parameter_echo() -> String {
    format!(
        "version 1.1\n\n\
         workflow {WORKFLOW_NAME} {{\n  \
           input {{\n    String label\n  }}\n  \
           output {{\n    String echoed = label\n  }}\n\
         }}\n"
    )
}

/// A definition whose single output is read back out of what a TASK's command wrote.
fn task_echo() -> String {
    format!(
        "version 1.1\n\n\
         task shout {{\n  \
           input {{\n    String label\n  }}\n  \
           command <<<\n    echo ~{{label}}!\n  >>>\n  \
           output {{\n    String said = read_string(stdout())\n  }}\n\
         }}\n\n\
         workflow {WORKFLOW_NAME} {{\n  \
           input {{\n    String label\n  }}\n  \
           call shout {{ input: label = label }}\n  \
           output {{\n    String echoed = shout.said\n  }}\n\
         }}\n"
    )
}

/// A definition whose work this emulator does not carry out, so no run of it completes.
fn unperformable() -> String {
    format!(
        "version 1.1\n\n\
         workflow {WORKFLOW_NAME} {{\n  \
           scatter (item in [1, 2]) {{\n    Int doubled = item * 2\n  }}\n\
         }}\n"
    )
}

/// Which reporting operation a row's client watches its run with. Each is ONE call of this
/// service, and none of them is the read of the object the run owes.
#[derive(Clone, Copy, Debug)]
enum Reader {
    /// `GET /run/{id}`.
    GetRun,
    /// `GET /run`.
    ListRuns,
    /// `GET /run/{id}/task`.
    ListRunTasks,
    /// `GET /runBatch/{batchId}`.
    GetBatch,
    /// `GET /runBatch/{batchId}/run`.
    ListRunsInBatch,
}

impl Reader {
    /// Whether a run watched through this reader is one a BATCH submitted.
    fn is_batch(self) -> bool {
        matches!(self, Reader::GetBatch | Reader::ListRunsInBatch)
    }

    /// Make one call of this reader, and answer `(status, body)`.
    async fn read(self, emulator: &Emulator, run_id: &str, batch_id: &str) -> (u16, Value) {
        match self {
            Reader::GetRun => emulator.call("GET", &format!("/run/{run_id}"), None).await,
            Reader::ListRuns => emulator.call("GET", "/run", None).await,
            Reader::ListRunTasks => {
                emulator
                    .call("GET", &format!("/run/{run_id}/task"), None)
                    .await
            }
            Reader::GetBatch => {
                emulator
                    .call("GET", &format!("/runBatch/{batch_id}"), None)
                    .await
            }
            Reader::ListRunsInBatch => {
                emulator
                    .call("GET", &format!("/runBatch/{batch_id}/run"), None)
                    .await
            }
        }
    }
}

/// One row of rule 1: the operation the client watches with, the definition it runs and what
/// the run must leave behind.
struct OwedRow {
    case: &'static str,
    reader: Reader,
    document: String,
    label: &'static str,
    /// The outputs document the run must leave at its output location.
    outputs: Value,
}

fn owed_rows() -> Vec<OwedRow> {
    vec![
        OwedRow {
            case: "a run watched through GetRun",
            reader: Reader::GetRun,
            document: parameter_echo(),
            label: "read-by-id",
            outputs: outputs("read-by-id"),
        },
        OwedRow {
            case: "a run watched through ListRuns",
            reader: Reader::ListRuns,
            document: parameter_echo(),
            label: "listed",
            outputs: outputs("listed"),
        },
        OwedRow {
            case: "a run watched through ListRunTasks",
            reader: Reader::ListRunTasks,
            document: task_echo(),
            label: "tasked",
            outputs: outputs("tasked!"),
        },
        OwedRow {
            case: "a batch's run watched through GetBatch",
            reader: Reader::GetBatch,
            document: parameter_echo(),
            label: "batched",
            outputs: outputs("batched"),
        },
        OwedRow {
            case: "a batch's run watched through ListRunsInBatch",
            reader: Reader::ListRunsInBatch,
            document: task_echo(),
            label: "batch-tasked",
            outputs: outputs("batch-tasked!"),
        },
    ]
}

/// A started row: the emulator it runs on, where its outputs go and how to watch it.
struct Started {
    case: &'static str,
    reader: Reader,
    emulator: Emulator,
    bucket: String,
    key: String,
    run_id: String,
    batch_id: String,
    outputs: Value,
}

/// Create the workflow `document` on `emulator` and answer its id.
async fn workflow(emulator: &Emulator, case: &str, document: &str) -> String {
    let (status, created) = emulator
        .call(
            "POST",
            "/workflow",
            Some(&json!({
                "requestId": "wf",
                "name": "wf",
                "engine": "WDL",
                "definitionZip": definition_zip(document),
            })),
        )
        .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateWorkflow, got {created:?}"
    );
    created
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: CreateWorkflow reports the workflow id"))
        .to_string()
}

/// The string member `member` of `body`, or a panic naming the case.
fn member(case: &str, body: &Value, path: &str) -> String {
    body.get(path)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {path} member, got {body:?}"))
        .to_string()
}

#[tokio::test]
async fn a_completed_runs_outputs_are_owed_to_every_operation_that_reports_it_finished() {
    // START every row first, each on its own emulator, so the rows' runs walk their clocks
    // at the same time and no row's reads can make another row's owed write.
    let mut started = Vec::new();
    for (index, row) in owed_rows().into_iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let bucket = bucket_of(index);
        emulator
            .s3()
            .create_bucket()
            .bucket(&bucket)
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the store takes the bucket: {error}"));
        let workflow_id = workflow(&emulator, case, &row.document).await;
        let output_uri = format!("s3://{bucket}/{OUTPUT_PREFIX}");
        let parameters = parameters(row.label);

        let (run_id, batch_id) = if row.reader.is_batch() {
            let (status, batch) = emulator
                .call(
                    "POST",
                    "/runBatch",
                    Some(&json!({
                        "requestId": "batch",
                        "defaultRunSetting": {
                            "workflowId": workflow_id,
                            "roleArn": ROLE_ARN,
                            "outputUri": output_uri,
                            "parameters": parameters,
                        },
                        "batchRunSettings": {
                            "inlineSettings": [{ "runSettingId": "only" }],
                        },
                    })),
                )
                .await;
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 from StartRunBatch, got {batch:?}"
            );
            (String::new(), member(case, &batch, "id"))
        } else {
            let (status, run) = emulator
                .call(
                    "POST",
                    "/run",
                    Some(&json!({
                        "workflowId": workflow_id,
                        "requestId": "run",
                        "roleArn": ROLE_ARN,
                        "outputUri": output_uri,
                        "parameters": parameters,
                    })),
                )
                .await;
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 from StartRun, got {run:?}"
            );
            (member(case, &run, "id"), String::new())
        };
        started.push(Started {
            case,
            reader: row.reader,
            emulator,
            bucket,
            // Filled in below for a batch's run, whose id this call did not report.
            key: String::new(),
            run_id,
            batch_id,
            outputs: row.outputs,
        });
    }

    for mut row in started {
        let case = row.case;
        // A batch's run reports its id through the batch's own listing, which is the only
        // place a client learns it. The run is submitted well before it finishes, so this
        // learns the id while the run is still in flight and nothing is owed yet.
        if row.run_id.is_empty() {
            let deadline = Instant::now() + POLL_DEADLINE;
            loop {
                let (status, listed) = row
                    .emulator
                    .call("GET", &format!("/runBatch/{}/run", row.batch_id), None)
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected 200 from ListRunsInBatch, got {listed:?}"
                );
                if let Some(run_id) = listed
                    .get("runs")
                    .and_then(Value::as_array)
                    .and_then(|runs| runs.first())
                    .and_then(|run| run.get("runId"))
                    .and_then(Value::as_str)
                {
                    row.run_id = run_id.to_string();
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: expected the batch to report its run within \
                     {POLL_DEADLINE:?}, last read {listed:?}"
                );
                tokio::time::sleep(POLL_PAUSE).await;
            }
        }
        row.key = format!("{OUTPUT_PREFIX}/{}/{RUN_OUTPUTS_OBJECT_KEY}", row.run_id);

        // WATCH the run through this row's own reader, and look at the object store between
        // calls: the condition is the object the run owes, never a span of time. That reader
        // is the only operation of this service this row goes on calling, so an object that
        // appears was put there by the write it made.
        let deadline = Instant::now() + POLL_DEADLINE;
        let object = loop {
            let (status, body) = row
                .reader
                .read(&row.emulator, &row.run_id, &row.batch_id)
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from {:?}, got {body:?}",
                row.reader
            );
            let answered = row
                .emulator
                .s3()
                .get_object()
                .bucket(&row.bucket)
                .key(&row.key)
                // "To retrieve the checksum, this mode must be enabled"
                // (`GetObjectRequest$ChecksumMode`).
                .checksum_mode(::aws_sdk_s3::types::ChecksumMode::Enabled)
                .send()
                .await;
            if let Ok(object) = answered {
                break object;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {:?} to leave the run's outputs at {} in {} within \
                 {POLL_DEADLINE:?}",
                row.reader,
                row.key,
                row.bucket
            );
            tokio::time::sleep(POLL_PAUSE).await;
        };

        // HOW the objects are stored: the properties a service's own upload gives them.
        assert_eq!(
            object.content_type(),
            Some(DEFAULT_MEDIA_TYPE),
            "case {case:?}: expected the store's default media type for an upload that states \
             none, got {:?}",
            object.content_type()
        );
        assert!(
            object.checksum_crc32().is_some(),
            "case {case:?}: expected the CRC32 the upload declared, got {:?}",
            object.checksum_crc32()
        );
        assert_eq!(
            object.checksum_type().map(|value| value.as_str()),
            Some(FULL_OBJECT_CHECKSUM_TYPE),
            "case {case:?}: expected a one-shot upload's checksum type, got {:?}",
            object.checksum_type()
        );
        assert_eq!(
            object.server_side_encryption().map(|value| value.as_str()),
            Some(DEFAULT_SSE_ALGORITHM),
            "case {case:?}: expected the bucket's default encryption, got {:?}",
            object.server_side_encryption()
        );

        // And WHAT they carry: the values the performance computed, qualified by the
        // workflow's own name — as the TEXT a run's outputs document is written as, a JSON
        // object with one member per line, which is what the object's stored checksum covers.
        let bytes = object
            .body
            .collect()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the object's bytes are readable: {error}"))
            .into_bytes();
        let text = String::from_utf8(bytes.to_vec())
            .unwrap_or_else(|error| panic!("case {case:?}: {} is text: {error}", row.key));
        let document: Value = serde_json::from_str(&text)
            .unwrap_or_else(|error| panic!("case {case:?}: {} is JSON: {error}", row.key));
        assert_eq!(
            document, row.outputs,
            "case {case:?}: expected the outputs document {:?} at {}, got {document:?}",
            row.outputs, row.key
        );
        let written = serde_json::to_string_pretty(&row.outputs)
            .expect("the outputs document renders");
        assert_eq!(
            text, written,
            "case {case:?}: expected the stored document to read as {written:?}, got {text:?}"
        );
    }
}

/// One row of rule 2: a run that produces nothing, and why.
struct EmptyRow {
    case: &'static str,
    document: String,
    /// Whether the caller cancels the run instead of letting it run on.
    cancel: bool,
    /// The terminal `RunStatus` the run must reach.
    /// Source: `smithy_query(query="shape",shape="RunStatus")` -> PENDING | STARTING |
    /// RUNNING | STOPPING | COMPLETED | DELETED | CANCELLED | FAILED.
    status: &'static str,
}

fn empty_rows() -> Vec<EmptyRow> {
    vec![
        EmptyRow {
            case: "a run its caller cancelled",
            document: parameter_echo(),
            cancel: true,
            status: "CANCELLED",
        },
        EmptyRow {
            case: "a run whose work was not carried out",
            document: unperformable(),
            cancel: false,
            status: "FAILED",
        },
    ]
}

#[tokio::test]
async fn a_run_that_did_not_complete_leaves_its_output_bucket_as_empty_as_the_caller_left_it() {
    for (index, row) in empty_rows().into_iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        // A bucket of this row's own, so what the row asserts about it is about this run.
        let bucket = format!("omics-no-outputs-{index}");
        emulator
            .s3()
            .create_bucket()
            .bucket(&bucket)
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the store takes the bucket: {error}"));
        let workflow_id = workflow(&emulator, case, &row.document).await;
        let (status, run) = emulator
            .call(
                "POST",
                "/run",
                Some(&json!({
                    "workflowId": workflow_id,
                    "requestId": "run",
                    "roleArn": ROLE_ARN,
                    "outputUri": format!("s3://{bucket}/{OUTPUT_PREFIX}"),
                    "parameters": parameters("unwanted"),
                })),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from StartRun, got {run:?}"
        );
        let run_id = member(case, &run, "id");
        if row.cancel {
            let (status, cancelled) = emulator
                .call("POST", &format!("/run/{run_id}/cancel"), None)
                .await;
            assert_eq!(
                status, 202,
                "case {case:?}: expected 202 from CancelRun, got {cancelled:?}"
            );
        }

        // Poll the CONDITION — the run's terminal status — rather than waiting a span.
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let (status, body) = emulator.call("GET", &format!("/run/{run_id}"), None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from GetRun, got {body:?}"
            );
            if body.get("status").and_then(Value::as_str) == Some(row.status) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the run to reach {} within {POLL_DEADLINE:?}, last \
                 read {body:?}",
                row.status
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }

        // Nothing is at the location the run reported, and the bucket the caller left empty
        // is still empty — which is what lets the caller delete it.
        let key = format!("{OUTPUT_PREFIX}/{run_id}/{RUN_OUTPUTS_OBJECT_KEY}");
        let answered = emulator
            .s3()
            .get_object()
            .bucket(&bucket)
            .key(&key)
            .send()
            .await;
        assert!(
            answered.is_err(),
            "case {case:?}: expected no object at {key}, got one"
        );
        let listed = emulator
            .s3()
            .list_objects_v2()
            .bucket(&bucket)
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the listing is answered: {error}"));
        assert_eq!(
            listed.key_count(),
            Some(0),
            "case {case:?}: expected the bucket to hold nothing, got {:?}",
            listed.contents()
        );
        emulator
            .s3()
            .delete_bucket()
            .bucket(&bucket)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the emptied bucket must be deletable: {error}")
            });
    }
}
