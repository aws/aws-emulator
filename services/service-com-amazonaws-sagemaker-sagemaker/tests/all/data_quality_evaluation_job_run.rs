// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for what a model-customization JOB whose workload this service
//! PERFORMS actually does: the evaluation `CreateJob`'s configuration document declares over
//! the dataset it names, the reports it writes, the terminal status the clock then reveals,
//! and the release `DeleteJob` performs.
//!
//! Driven with the emulator's own Amazon S3 and IAM mounted beside SageMaker on ONE shared
//! engine (the harness [`crate::training_job_execution`] owns), so the dataset the job reads
//! and the reports it writes are Amazon S3's own objects: what these tests assert about a
//! job's product is what a client with a bucket would see.
//!
//! The RULE, asserted over a TABLE of inputs rather than one recorded call: a job whose
//! configuration document declares an evaluation this service performs leaves `InProgress`
//! for the terminal status the clock owes it, and that status is backed by the work the job
//! really did — one record-level entry per record of the dataset, an aggregate over those
//! records, a metadata document naming both under the declared output path, the job's own
//! configuration document republished with that metadata, and the dataset itself recording the
//! job that ran over it. A job whose dataset cannot be read ends `Failed` with the reason and
//! writes nothing, never a `Completed` for reports nobody wrote. The rows differ along the
//! records the dataset holds, how many objects it holds them in, the shape of the declared
//! output prefix and the column the evaluation reads.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message};
use crate::training_job_execution::{read_and_write, str_field, Emulator, BUCKET};

/// The account every ARN below is minted under, as the emulator mints it.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The region the harness signs every call for.
const REGION: &str = "us-east-1";

/// The hub every case imports its dataset into.
const HUB: &str = "evaluation-hub";

/// The `JobCategory` whose workload is a dataset evaluation
/// (`smithy_query(query="shape", shape="JobCategory")`).
const CATEGORY: &str = "DataQualityEvaluation";

/// The job TYPE that category is named by in the sentence the READER of a job the account
/// does not hold is reported with.
const JOB_TYPE: &str = "DATASET_QUALITY_EVALUATION";

/// Far longer than the span this state lays a job's work out over, so the deadline bounds a
/// lifecycle that never settles rather than the condition a case waits for.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits before looking again: it bounds how often the condition is re-read,
/// not how long a case waits for it.
const POLL_EVERY: Duration = Duration::from_millis(25);

/// The `JobStatus` members nothing leaves on its own
/// (`smithy_query(query="shape", shape="JobStatus")`).
const TERMINAL_STATUSES: [&str; 3] = ["Completed", "Failed", "Stopped"];

/// One row of the table: the dataset a job evaluates and where it writes its reports.
struct Row<'case> {
    case: &'case str,
    /// The job's own name, which is the folder its output sits in.
    job: &'case str,
    /// The objects the dataset holds its records in, as `(key suffix, body)`.
    objects: &'case [(&'case str, &'case str)],
    /// The column the evaluation's view names.
    column: &'case str,
    /// The `S3OutputPath` the configuration declares, as a suffix of the bucket's URI.
    output_suffix: &'case str,
    /// The key prefix that output path names inside the bucket.
    output_prefix: &'case str,
    /// The word counts the records hold, written out here rather than computed, so the
    /// expectation does not come from the code under test.
    counts: &'case [i64],
}

/// The rows: one dataset per form its records take.
fn rows() -> Vec<Row<'static>> {
    vec![
        Row {
            case: "json-line records in one object",
            job: "quality-one",
            objects: &[(
                "rows.jsonl",
                "{\"text\":\"the quick brown fox\"}\n\
                 {\"text\":\"jumps over the lazy dog\"}\n\
                 {\"text\":\"seven words make up this short sentence\"}\n\
                 {\"text\":\"two words\"}\n\
                 {\"text\":\"one\"}\n",
            )],
            column: "text",
            output_suffix: "/out/",
            output_prefix: "out/",
            counts: &[4, 5, 7, 2, 1],
        },
        Row {
            case: "records split over two objects, a nested output prefix",
            job: "quality-two",
            objects: &[
                ("part-1.jsonl", "{\"text\":\"alpha beta\"}\n"),
                (
                    "part-2.jsonl",
                    "{\"text\":\"gamma\"}\n{\"text\":\"delta epsilon zeta\"}\n",
                ),
            ],
            column: "text",
            output_suffix: "/nested/reports",
            output_prefix: "nested/reports/",
            counts: &[2, 1, 3],
        },
        Row {
            case: "a second column beside the one the view names, the bucket root",
            job: "quality-three",
            objects: &[(
                "rows.jsonl",
                "{\"id\":1,\"body\":\"one two three\"}\n{\"id\":2,\"body\":\"four\"}\n",
            )],
            column: "body",
            output_suffix: "",
            output_prefix: "",
            counts: &[3, 1],
        },
    ]
}

/// The prefix one row's dataset objects sit under.
fn dataset_prefix(job: &str) -> String {
    format!("datasets/{job}")
}

/// The document a DataSet hub content carries: the dataset's file format, its type, and the
/// bucket and prefix its files sit under — the members a bring-your-own-data dataset declares.
fn dataset_document(job: &str) -> String {
    json!({
        "DatasetFileFormat": "Custom",
        "DatasetType": "BYOD",
        "DatasetS3Bucket": BUCKET,
        "DatasetS3Prefix": dataset_prefix(job),
    })
    .to_string()
}

/// A `JobConfigDocument` declaring one `word_count` operation over `column` of the dataset
/// `dataset_arn` names, writing under `output_path`.
fn config_document(dataset_arn: &str, output_path: &str, column: &str) -> String {
    json!({
        "InputDataConfig": [{ "DatasetArn": dataset_arn }],
        "OutputDataConfig": { "S3OutputPath": output_path },
        "EvaluationConfig": {
            "Operations": [{
                "Operator": "word_count",
                "Config": { "View": [{ "Role": "Text", "Column": column }] },
            }],
        },
    })
    .to_string()
}

/// A `CreateJob` body for `job`.
fn create_body(job: &str, role_arn: &str, document: &str) -> Value {
    json!({
        "JobName": job,
        "JobCategory": CATEGORY,
        // The version this service publishes for the category, which is the one its own
        // `ListJobSchemaVersions` reports first.
        "JobConfigSchemaVersion": "3.0.0",
        "JobConfigDocument": document,
        "RoleArn": role_arn,
    })
}

/// Stage `row`'s dataset in Amazon S3 and import the hub content that names it, answering the
/// `HubContentArn` the import minted.
async fn given_dataset(emulator: &Emulator, row: &Row<'_>) -> String {
    for (key, body) in row.objects {
        emulator
            .given_object(BUCKET, &format!("{}/{key}", dataset_prefix(row.job)), body)
            .await;
    }
    let imported = emulator
        .sagemaker_ok(
            "ImportHubContent",
            &json!({
                "HubName": HUB,
                "HubContentName": row.job,
                "HubContentType": "DataSet",
                "DocumentSchemaVersion": "1.0.0",
                "HubContentDocument": dataset_document(row.job),
            }),
        )
        .await;
    str_field(&imported, "HubContentArn")
}

/// Poll `DescribeJob` until `job` reports a status nothing leaves on its own, answering that
/// read.
///
/// A wait for the CONDITION and never for a span: the clock owes the job its terminal status
/// at an instant of its own, past the window the stages of its work are revealed over, so the
/// reader looks again until the job is terminal under a deadline far longer than any schedule
/// this state lays out.
async fn settled_job(emulator: &Emulator, job: &str, case: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = emulator
            .sagemaker_ok("DescribeJob", &json!({ "JobName": job, "JobCategory": CATEGORY }))
            .await;
        if TERMINAL_STATUSES.contains(&str_field(&described, "JobStatus").as_str()) {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the job must leave InProgress, last read {described}"
        );
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// One object of the emulator's own Amazon S3, parsed as JSON.
async fn object_json(emulator: &Emulator, uri: &str, case: &str) -> Value {
    let key = uri
        .strip_prefix(&format!("s3://{BUCKET}/"))
        .unwrap_or_else(|| panic!("case {case:?}: {uri} must name an object of {BUCKET}"));
    let bytes = emulator
        .object_bytes(BUCKET, key)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: Amazon S3 must hold {uri}"));
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|error| panic!("case {case:?}: {uri} must be JSON: {error}"))
}

/// The lines of one JSON-lines object of the emulator's own Amazon S3.
async fn object_lines(emulator: &Emulator, uri: &str, case: &str) -> Vec<Value> {
    let key = uri
        .strip_prefix(&format!("s3://{BUCKET}/"))
        .unwrap_or_else(|| panic!("case {case:?}: {uri} must name an object of {BUCKET}"));
    let bytes = emulator
        .object_bytes(BUCKET, key)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: Amazon S3 must hold {uri}"));
    String::from_utf8_lossy(&bytes)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("case {case:?}: {line} must be JSON: {error}"))
        })
        .collect()
}

/// The ONE object a report of `metadata` is written as: a report names the list of objects it
/// was written as, and every report this run writes is one object.
fn report_object(metadata: &Value, report: &str, case: &str) -> String {
    let named = metadata["Reports"][report]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: {report} must name its objects: {metadata}"));
    assert_eq!(
        named.len(),
        1,
        "case {case:?}: expected {report} to name the one object it was written as, got \
         {named:?}"
    );
    named[0]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: {report} must name an Amazon S3 URI"))
        .to_string()
}

/// An emulator holding the bucket, the hub and an execution role that may read the dataset and
/// write the reports.
async fn emulator_with_dataset_access(role: &str) -> (Emulator, String) {
    let emulator = Emulator::new();
    emulator.given_bucket(BUCKET).await;
    let role_arn = emulator.given_role(role, Some(&read_and_write())).await;
    emulator
        .sagemaker_ok(
            "CreateHub",
            &json!({ "HubName": HUB, "HubDescription": "the datasets jobs evaluate" }),
        )
        .await;
    (emulator, role_arn)
}

/// RULE: a job whose configuration document declares an evaluation this service performs
/// walks out of `InProgress` into the terminal status the clock owes it, and that status is
/// backed by the work it did: one record-level entry per record of the dataset carrying the
/// metric named for the operator and the column, an aggregate counting those records and
/// summarising the measurement over them, a metadata document naming both reports under the
/// declared output path in the job's own folder, the configuration document republished with
/// that metadata, and a `JobMetadata` entry on the dataset the job evaluated.
#[tokio::test]
async fn a_completed_evaluation_writes_the_reports_its_metadata_names() {
    let (emulator, role_arn) = emulator_with_dataset_access("dq-run-role").await;

    // Every row's job is submitted FIRST and each one read back afterwards, so the suite waits
    // out the clock-owed walks of all of them together rather than one after another.
    let mut submitted: Vec<(Row<'_>, String, String)> = Vec::new();
    for row in rows() {
        let case = row.case;
        let dataset_arn = given_dataset(&emulator, &row).await;
        let output_path = format!("s3://{BUCKET}{}", row.output_suffix);
        let document = config_document(&dataset_arn, &output_path, row.column);
        let created = emulator
            .sagemaker_ok("CreateJob", &create_body(row.job, &role_arn, &document))
            .await;
        let job_arn = str_field(&created, "JobArn");
        assert_eq!(
            job_arn,
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:job/{CATEGORY}/{}", row.job),
            "case {case:?}: the ARN the create minted"
        );
        submitted.push((row, document, job_arn));
    }

    for (row, document, job_arn) in submitted {
        let case = row.case;
        let settled = settled_job(&emulator, row.job, case).await;
        assert_eq!(
            (
                str_field(&settled, "JobStatus"),
                str_field(&settled, "SecondaryStatus"),
            ),
            ("Completed".to_string(), "Completed".to_string()),
            "case {case:?}: the terminal status of a job whose work was done, got {settled}"
        );
        assert!(
            settled.get("EndTime").is_some() && settled.get("FailureReason").is_none(),
            "case {case:?}: a terminal job carries an EndTime and nothing failed, got {settled}"
        );
        // The history names every stage the job was in, in order, ending in the status it
        // reached.
        let stages: Vec<String> = settled
            .get("SecondaryStatusTransitions")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected the history in {settled}"))
            .iter()
            .map(|entry| str_field(entry, "Status"))
            .collect();
        assert_eq!(
            stages,
            vec![
                "Starting".to_string(),
                "Evaluating".to_string(),
                "Publishing".to_string(),
                "Completed".to_string(),
            ],
            "case {case:?}: the stages the job passed through, got {settled}"
        );

        // The republished document names the metadata this run wrote, under the declared
        // output path in the job's own folder.
        let republished: Value =
            serde_json::from_str(&str_field(&settled, "JobConfigDocument")).unwrap_or_else(
                |error| panic!("case {case:?}: the republished document must be JSON: {error}"),
            );
        let folder = format!(
            "s3://{BUCKET}/{}data-quality-evaluation/{}",
            row.output_prefix, row.job
        );
        let metadata_uri = str_field(&republished, "MetadataS3Uri");
        assert!(
            metadata_uri.starts_with(&folder),
            "case {case:?}: expected the metadata under {folder}, got {metadata_uri}"
        );

        // The metadata document Amazon S3 holds names the job it belongs to and both reports.
        let metadata = object_json(&emulator, &metadata_uri, case).await;
        assert_eq!(
            (
                metadata["JobArn"].as_str(),
                metadata["JobName"].as_str(),
                metadata["JobType"].as_str(),
                metadata["MetadataS3Uri"].as_str(),
            ),
            (
                Some(job_arn.as_str()),
                Some(row.job),
                Some(CATEGORY),
                Some(metadata_uri.as_str()),
            ),
            "case {case:?}: the metadata must name the job that wrote it, got {metadata}"
        );
        // What the create declared is in the metadata too, so a client reading it holds the
        // configuration the reports were produced under.
        assert_eq!(
            metadata["EvaluationConfig"],
            serde_json::from_str::<Value>(&document).expect("the declared document is JSON")
                ["EvaluationConfig"],
            "case {case:?}: the declared evaluation must survive, got {metadata}"
        );
        // Each report is named as the list of objects it was written as.
        let record_level = report_object(&metadata, "RecordLevel", case);
        let aggregate_uri = report_object(&metadata, "Aggregate", case);
        for named in [&record_level, &aggregate_uri] {
            assert!(
                named.starts_with(&folder),
                "case {case:?}: expected the report under {folder}, got {named}"
            );
        }

        // The record-level report: one entry per record of the dataset, naming the record it
        // was taken over and carrying that record's own measurement.
        let metric = format!("dq_word_count__{}", row.column);
        let lines = object_lines(&emulator, &record_level, case).await;
        let measured: Vec<i64> = lines
            .iter()
            .map(|line| line[&metric].as_i64().unwrap_or_default())
            .collect();
        assert_eq!(
            measured.as_slice(),
            row.counts,
            "case {case:?}: expected the word count of each record under {metric}, got {lines:?}"
        );
        for line in &lines {
            let value = line[row.column]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: an entry names its record: {line}"));
            assert_eq!(
                line[&metric].as_i64(),
                Some(value.split_whitespace().count() as i64),
                "case {case:?}: the metric must count the words of the record it names, got \
                 {line}"
            );
        }

        // The aggregate: the record count and the measurement summarised over them, one entry
        // per column the operator ran over.
        let aggregate = object_json(&emulator, &aggregate_uri, case).await;
        let expected_mean = row.counts.iter().sum::<i64>() as f64 / row.counts.len() as f64;
        assert_eq!(
            aggregate["total_samples"].as_i64(),
            Some(row.counts.len() as i64),
            "case {case:?}: total_samples, got {aggregate}"
        );
        assert_eq!(
            aggregate["word_count"].as_array().map(Vec::len),
            Some(1),
            "case {case:?}: one summary per column the operator ran over, got {aggregate}"
        );
        let summary = &aggregate["word_count"][0];
        assert_eq!(
            (
                summary["metric"].as_str(),
                summary["column"].as_str(),
                summary["result"]["min"].as_f64(),
                summary["result"]["max"].as_f64(),
                summary["result"]["mean"].as_f64(),
            ),
            (
                Some(metric.as_str()),
                Some(row.column),
                row.counts.iter().copied().min().map(|value| value as f64),
                row.counts.iter().copied().max().map(|value| value as f64),
                Some(expected_mean),
            ),
            "case {case:?}: the aggregate summary, got {aggregate}"
        );

        // The dataset records the job that ran over it.
        let described = emulator
            .sagemaker_ok(
                "DescribeHubContent",
                &json!({
                    "HubName": HUB,
                    "HubContentType": "DataSet",
                    "HubContentName": row.job,
                }),
            )
            .await;
        let dataset: Value = serde_json::from_str(&str_field(&described, "HubContentDocument"))
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the dataset document must be JSON: {error}")
            });
        assert_eq!(
            dataset["JobMetadata"],
            json!([{ "JobName": row.job, "JobType": CATEGORY }]),
            "case {case:?}: the dataset must record the job that evaluated it, got {dataset}"
        );
    }
}

/// RULE: a terminal job is released by `DeleteJob` — after which the reader answers the
/// modelled `ResourceNotFound`, naming the job and the type its category is spelled by, and
/// the listing no longer reports it — while a job whose run is still going is refused
/// `ResourceInUse` and survives.
#[tokio::test]
async fn a_deleted_job_is_gone_from_the_reader_and_the_listing() {
    let (emulator, role_arn) = emulator_with_dataset_access("dq-delete-role").await;
    let table = rows();
    let row = &table[0];
    let dataset_arn = given_dataset(&emulator, row).await;
    let document = config_document(
        &dataset_arn,
        &format!("s3://{BUCKET}{}", row.output_suffix),
        row.column,
    );
    emulator
        .sagemaker_ok("CreateJob", &create_body(row.job, &role_arn, &document))
        .await;

    // A job whose work is still in flight is in use by its own run: the delete is refused and
    // the job stands.
    let (status, refused) = emulator
        .sagemaker(
            "DeleteJob",
            &json!({ "JobName": row.job, "JobCategory": CATEGORY }),
        )
        .await;
    if status != 200 {
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceInUse"),
            "case a running job: expected 400 ResourceInUse, got {status} with {refused}"
        );
        assert!(
            message(&refused).contains(row.job) && message(&refused).contains("StopJob"),
            "case a running job: the refusal names the job and the stop, got {:?}",
            message(&refused)
        );
    }

    let settled = settled_job(&emulator, row.job, "the delete case").await;
    assert_eq!(
        str_field(&settled, "JobStatus"),
        "Completed",
        "case the delete case: the job must finish its work first, got {settled}"
    );
    emulator
        .sagemaker_ok(
            "DeleteJob",
            &json!({ "JobName": row.job, "JobCategory": CATEGORY }),
        )
        .await;

    // Rows differ along WHICH operation is asked about the released job, and with it what that
    // operation states the one fact with: the READER names the job and the job type, the STOP
    // names the composite job KEY it probed as the ARN that key is written as, and the DELETE
    // reports the job store's own refusal of that key inside the envelope of the relayed call
    // (`crate::job_key_not_found_wording`, which owns that rule).
    let job_key = format!(
        "arn:aws:sagemaker:{REGION}:{ACCOUNT}:job/{CATEGORY}/{}",
        row.job
    );
    for (target, expected) in [
        (
            "DescribeJob",
            Some(format!("Job '{}' not found for jobType {JOB_TYPE}", row.job)),
        ),
        ("DeleteJob", None),
        ("StopJob", Some(format!("RFT job not found for key: {job_key}"))),
    ] {
        let (status, refused) = emulator
            .sagemaker(target, &json!({ "JobName": row.job, "JobCategory": CATEGORY }))
            .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceNotFound"),
            "case {target}: expected 400 ResourceNotFound for a released job, got {status} \
             with {refused}"
        );
        match expected {
            Some(expected) => assert_eq!(
                message(&refused),
                expected,
                "case {target}: the not-found sentence, got {refused}"
            ),
            None => {
                crate::job_key_not_found_wording::relayed_key_refusal_request_id(
                    target,
                    &refused,
                    REGION,
                    &format!("{CATEGORY}/{}", row.job),
                );
            }
        }
    }
    let listed = emulator
        .sagemaker_ok("ListJobs", &json!({ "JobCategory": CATEGORY }))
        .await;
    let names: Vec<String> = listed["JobSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("JobSummaries is a required member: {listed}"))
        .iter()
        .map(|summary| str_field(summary, "JobName"))
        .collect();
    assert!(
        !names.contains(&row.job.to_string()),
        "case the listing: a released job must be gone, got {names:?}"
    );
}

/// RULE: a job whose work could not be done ends in the modelled `Failed` with the reason that
/// stopped it and writes no report at all — never a `Completed` for a product nobody wrote.
#[tokio::test]
async fn a_job_whose_work_cannot_be_done_fails_with_the_reason() {
    let (emulator, role_arn) = emulator_with_dataset_access("dq-failure-role").await;
    let table = rows();
    let row = &table[0];
    let dataset_arn = given_dataset(&emulator, row).await;
    let output_path = format!("s3://{BUCKET}/failures/");

    // Rows differ along WHAT stops the work: a dataset this account holds nothing under, a
    // dataset whose objects are not there, an output location that names no bucket, and an
    // operator this emulator computes nothing for.
    let absent_dataset = format!(
        "arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub-content/{HUB}/DataSet/no-such-dataset"
    );
    let failures: [(&str, &str, String); 4] = [
        (
            "a dataset nothing holds",
            "fail-absent",
            config_document(&absent_dataset, &output_path, row.column),
        ),
        (
            "no dataset named at all",
            "fail-unnamed",
            json!({
                "InputDataConfig": [],
                "OutputDataConfig": { "S3OutputPath": output_path },
                "EvaluationConfig": {
                    "Operations": [{
                        "Operator": "word_count",
                        "Config": { "View": [{ "Column": "text" }] },
                    }],
                },
            })
            .to_string(),
        ),
        (
            "an output location that is no Amazon S3 bucket",
            "fail-output",
            config_document(&dataset_arn, "https://example.invalid/out/", row.column),
        ),
        (
            "an operator nothing here computes",
            "fail-operator",
            json!({
                "InputDataConfig": [{ "DatasetArn": dataset_arn }],
                "OutputDataConfig": { "S3OutputPath": output_path },
                "EvaluationConfig": {
                    "Operations": [{
                        "Operator": "sentiment",
                        "Config": { "View": [{ "Column": "text" }] },
                    }],
                },
            })
            .to_string(),
        ),
    ];

    // Every row's job is submitted FIRST and each one read back afterwards, so the suite waits
    // out the clock-owed walks of all of them together rather than one after another.
    for (_, job, document) in &failures {
        emulator
            .sagemaker_ok("CreateJob", &create_body(job, &role_arn, document))
            .await;
    }
    for (case, job, document) in &failures {
        let settled = settled_job(&emulator, job, case).await;
        assert_eq!(
            (
                str_field(&settled, "JobStatus"),
                str_field(&settled, "SecondaryStatus"),
            ),
            ("Failed".to_string(), "Failed".to_string()),
            "case {case:?}: expected the modelled Failed, got {settled}"
        );
        assert!(
            !str_field(&settled, "FailureReason").is_empty(),
            "case {case:?}: a failed job states why, got {settled}"
        );
        // Nothing was published for work that did not run: the document is the one the
        // create carried, naming no metadata.
        assert_eq!(
            &str_field(&settled, "JobConfigDocument"),
            document,
            "case {case:?}: a failed job republishes nothing, got {settled}"
        );
    }
}
