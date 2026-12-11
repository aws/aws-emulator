// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: a job run STARTED over the wire is in flight when `StartJobRun`
//! answers. A DataBrew run is accepted in one of the non-terminal states the model carries
//! (`smithy_query(query="shape",shape="JobRunState")`: `STARTING` and `RUNNING` beside the
//! terminal `SUCCEEDED`, `FAILED`, `TIMEOUT` and `STOPPED`) and reaches a terminal one on
//! its own, so the window a client acts in is never empty: a read taken straight after the
//! start reports the run in flight, a second `StartJobRun` on the same job inside that
//! window is refused `ConflictException` ("a job runs at most one run at a time"), and the
//! terminal state the run finally reports is the one its WORK reached — a `SUCCEEDED` run
//! has written its output, a `FAILED` run says why and wrote nothing. Once that state is
//! reported, a further start of the same job is admitted again under a new id.
//!
//! The rows differ along what the rule generalises over: the kind of job (`CreateProfileJob`
//! and `CreateRecipeJob`), the outcome the run's work reaches (`SUCCEEDED` over a readable
//! dataset, `FAILED` over an input nothing staged) and the shape of the output location (the
//! bucket itself and a nested prefix) — the recorded case is one row of it.
//!
//! Driven over the emulator's own Amazon S3 and IAM mounted beside this service on one
//! engine, so a `SUCCEEDED` row's object is read back out of the service that owns objects.

use serde_json::json;

use crate::databrew_harness::{poll_until_terminal, Emulator, Reply, ROLE_ARN, TERMINAL_RUN_STATES};

/// The bucket each row stages its dataset object in and writes its artifact to.
const BUCKET: &str = "brew-in-flight";

/// The non-terminal `JobRunState` values a started run is reported in while it is in flight
/// (model: `JobRunState`, whose other non-terminal value `STOPPING` belongs to a run a
/// caller asked to stop).
const IN_FLIGHT_STATES: [&str; 2] = ["STARTING", "RUNNING"];

/// The fixed sentence DataBrew refuses a start with while the job already has a run in
/// flight. It names neither the job nor the run, so nothing of the request is echoed.
const ALREADY_RUNNING: &str = "Job is already running.";

/// One row: the kind of job, whether its input object is staged, where it writes, and the
/// terminal state its run's work therefore reaches.
struct Row {
    case: &'static str,
    /// Whether the job is a profile job (`CreateProfileJob`) or a recipe job
    /// (`CreateRecipeJob`).
    profile: bool,
    /// The bytes staged as the dataset's object, or `None` to stage nothing at all, so the
    /// run's read of its input is what fails.
    object: Option<&'static str>,
    /// The key prefix the job's output is addressed by.
    prefix: &'static str,
    /// The terminal state the run's work reaches.
    expected: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a profile job over a readable dataset, writing under a prefix",
            profile: true,
            object: Some("sku,qty\na,2\nb,3\n"),
            prefix: "profiles/",
            expected: "SUCCEEDED",
        },
        Row {
            case: "a recipe job over a readable dataset, writing under a nested prefix",
            profile: false,
            object: Some("name,size\nhalyard,2\nboom,7\n"),
            prefix: "out/nested/here/",
            expected: "SUCCEEDED",
        },
        Row {
            case: "a recipe job writing into the bucket itself",
            profile: false,
            object: Some("name,size\ngaff,1\n"),
            prefix: "",
            expected: "SUCCEEDED",
        },
        Row {
            case: "a profile job whose input object was never staged",
            profile: true,
            object: None,
            prefix: "profiles/",
            expected: "FAILED",
        },
    ]
}

async fn create_dataset(emulator: &Emulator, name: &str, key: &str) -> Reply {
    emulator
        .call(
            "POST",
            "/datasets",
            Some(json!({
                "Name": name,
                "Format": "CSV",
                "Input": {"S3InputDefinition": {"Bucket": BUCKET, "Key": key}},
            })),
        )
        .await
}

async fn create_job(emulator: &Emulator, row: &Row, job: &str, dataset: &str) -> Reply {
    let mut location = json!({"Bucket": BUCKET});
    if !row.prefix.is_empty() {
        location["Key"] = json!(row.prefix);
    }
    let (uri, body) = if row.profile {
        (
            "/profileJobs",
            json!({
                "Name": job,
                "DatasetName": dataset,
                "RoleArn": ROLE_ARN,
                "OutputLocation": location,
            }),
        )
    } else {
        (
            "/recipeJobs",
            json!({
                "Name": job,
                "DatasetName": dataset,
                "RoleArn": ROLE_ARN,
                "Outputs": [{"Location": location}],
            }),
        )
    };
    emulator.call("POST", uri, Some(body)).await
}

async fn start(emulator: &Emulator, job: &str) -> Reply {
    emulator
        .call("POST", &format!("/jobs/{job}/startJobRun"), None)
        .await
}

#[tokio::test]
async fn a_started_run_is_in_flight_and_holds_a_second_start_off() {
    for (nth, row) in rows().iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::with_object_store_and_iam();
        emulator.given_bucket(BUCKET).await;
        let key = format!("in/data-{nth}.csv");
        if let Some(object) = row.object {
            emulator.given_object(BUCKET, &key, object).await;
        }
        let dataset = format!("ds-{nth}");
        let job = format!("job-{nth}");
        assert_eq!(
            create_dataset(&emulator, &dataset, &key).await.status,
            200,
            "case {case:?}: the dataset this row reads must be created"
        );
        let created = create_job(&emulator, row, &job, &dataset).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the job must be created, got {} {:?}",
            created.status, created.body
        );

        let started = start(&emulator, &job).await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: StartJobRun must be served, got {} {:?}",
            started.status, started.body
        );
        let run_id = started.text("RunId");
        let run_uri = format!("/jobs/{job}/jobRun/{run_id}");

        // The window is not empty: the run a client reads straight after the start is one of
        // the non-terminal states a DataBrew run is accepted in.
        let in_flight = emulator.call("GET", &run_uri, None).await;
        assert_eq!(
            in_flight.status, 200,
            "case {case:?}: the minted RunId must resolve, got {} {:?}",
            in_flight.status, in_flight.body
        );
        assert!(
            IN_FLIGHT_STATES.contains(&in_flight.text("State").as_str()),
            "case {case:?}: expected the run in one of {IN_FLIGHT_STATES:?}, got {:?}",
            in_flight.body
        );

        // A job runs at most ONE run at a time, so the second start inside that window is
        // refused — and records nothing.
        let refused = start(&emulator, &job).await;
        assert_eq!(
            refused.status, 409,
            "case {case:?}: ConflictException is modelled @httpError(409), got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type.as_deref(),
            Some("ConflictException"),
            "case {case:?}: expected ConflictException, got {:?} {:?}",
            refused.error_type,
            refused.body
        );
        assert_eq!(
            refused.error_message(),
            ALREADY_RUNNING,
            "case {case:?}: expected {ALREADY_RUNNING:?}, got {:?}",
            refused.error_message()
        );
        let listed = emulator
            .call("GET", &format!("/jobs/{job}/jobRuns"), None)
            .await;
        assert_eq!(
            listed.body["JobRuns"]
                .as_array()
                .map(Vec::len)
                .unwrap_or_default(),
            1,
            "case {case:?}: a refused start records no run, got {:?}",
            listed.body["JobRuns"]
        );

        // The state the run finally reports is the one its WORK reached.
        let settled = poll_until_terminal(&emulator, &run_uri).await;
        assert!(
            TERMINAL_RUN_STATES.contains(&settled.text("State").as_str()),
            "case {case:?}: the settled run reports a terminal state, got {:?}",
            settled.body
        );
        assert_eq!(
            settled.text("State"),
            row.expected,
            "case {case:?}: expected {:?}, got {:?}",
            row.expected,
            settled.body
        );
        let keys = emulator.keys_under(BUCKET, row.prefix).await;
        if row.expected == "SUCCEEDED" {
            assert!(
                !settled
                    .body
                    .get("ErrorMessage")
                    .and_then(|message| message.as_str())
                    .is_some_and(|message| !message.is_empty()),
                "case {case:?}: a run that did its work reports no ErrorMessage, got {:?}",
                settled.body["ErrorMessage"]
            );
            assert!(
                keys.iter().any(|written| written.starts_with(row.prefix)),
                "case {case:?}: a SUCCEEDED run has written its output under {:?}, got \
                 {keys:?}",
                row.prefix
            );
        } else {
            assert!(
                !settled.text("ErrorMessage").is_empty(),
                "case {case:?}: a FAILED run says why, got {:?}",
                settled.body
            );
            assert!(
                keys.is_empty(),
                "case {case:?}: a run that did not do its work writes nothing, got {keys:?}"
            );
        }

        // And once the run is terminal the job takes a new run again, under a new id.
        let again = start(&emulator, &job).await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: a start after the run is terminal must be served, got {} {:?}",
            again.status, again.body
        );
        assert_ne!(
            again.text("RunId"),
            run_id,
            "case {case:?}: the accepted start mints a new id, got {run_id:?} twice"
        );
    }
}
