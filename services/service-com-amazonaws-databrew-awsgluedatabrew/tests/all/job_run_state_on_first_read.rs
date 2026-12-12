// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: a DataBrew job runs at most ONE run at a time, and the run a
//! `StartJobRun` admits is still IN FLIGHT when that call answers — so the client holding
//! the minted id can decide the rule for itself.
//!
//! The read straight after the start reports the run in a `JobRunState` it is still moving
//! through (`STARTING` or `RUNNING`) with no `CompletedOn`, and while it is in that state a
//! further `StartJobRun` on the same job is refused HTTP 409, error code
//! `ConflictException`, message "Job is already running." — fixed text that names neither
//! the job nor the run. The refused call mints and records nothing, so `ListJobRuns` still
//! reports exactly the one run the start minted, however often the refusal is repeated.
//! Once that run reaches a terminal state the identical call is admitted again and answers
//! a NEW `RunId`, which the listing then carries beside the first.
//!
//! The rule is the JOB's rather than a job type's or an outcome's, so the table spans both
//! kinds of job (`CreateProfileJob` and `CreateRecipeJob`) and the outcomes a run's work
//! reaches — the artifact written (`SUCCEEDED`), an input object that was never staged
//! (`FAILED`), and work a job's own `Timeout` cuts off before it begins (`TIMEOUT`) — over
//! datasets of different sizes and two forms of output prefix. What TERMINAL state each run
//! settles in, and what it leaves behind, is `crate::job_run_state_progression`'s.
//!
//! Driven end to end with the emulator's own Amazon S3 and IAM mounted beside this service
//! on one engine — what `core/router` assembles. Nothing here waits for a span: the one
//! wait is a poll for the CONDITION (`crate::databrew_harness::poll_until_terminal`).

use serde_json::json;

use crate::databrew_harness::{
    poll_until_terminal, Emulator, Reply, IN_FLIGHT_RUN_STATES, ROLE_ARN,
};

/// The bucket every case stages its dataset object in and writes its artifact to.
const BUCKET: &str = "brew-busy";

/// The whole message DataBrew words the busy-job refusal with: fixed text with no variable
/// part — it echoes neither the job name nor the run id.
const BUSY_MESSAGE: &str = "Job is already running.";

/// The bounds a `RunId` is modelled with (model:
/// `smithy_query(query="operation", operation="StartJobRun")` — output `RunId`, `JobRunId`,
/// length 1..255).
const RUN_ID_BOUNDS: (usize, usize) = (1, 255);

/// One case: the job a run is started on, and the shape of the dataset behind it.
struct Case {
    case: &'static str,
    /// The bytes staged as the dataset's object, or `None` to stage NO object at all, so
    /// the run's work fails rather than succeeds.
    object: Option<&'static str>,
    /// Whether the job is a profile job (`CreateProfileJob`) or a recipe job
    /// (`CreateRecipeJob`).
    profile: bool,
    /// The key prefix the job's output is addressed by.
    prefix: &'static str,
    /// The `Timeout` the job is created with, in minutes; 0 asks for none.
    timeout: i64,
}

/// `CreateDataset` over the object `key`, whether or not anything is staged under it.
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

/// `CreateProfileJob` or `CreateRecipeJob` for `case`, writing under its prefix.
async fn create_job(emulator: &Emulator, case: &Case, job: &str, dataset: &str) -> Reply {
    let (uri, mut body) = if case.profile {
        (
            "/profileJobs",
            json!({
                "Name": job,
                "DatasetName": dataset,
                "RoleArn": ROLE_ARN,
                "OutputLocation": {"Bucket": BUCKET, "Key": case.prefix},
            }),
        )
    } else {
        (
            "/recipeJobs",
            json!({
                "Name": job,
                "DatasetName": dataset,
                "RoleArn": ROLE_ARN,
                "Outputs": [{"Location": {"Bucket": BUCKET, "Key": case.prefix}}],
            }),
        )
    };
    if case.timeout != 0 {
        body["Timeout"] = json!(case.timeout);
    }
    emulator.call("POST", uri, Some(body)).await
}

/// `StartJobRun` on `job`.
async fn start_job_run(emulator: &Emulator, job: &str) -> Reply {
    emulator
        .call("POST", &format!("/jobs/{job}/startJobRun"), None)
        .await
}

/// The ids `ListJobRuns` reports for `job`, across every page.
async fn listed_run_ids(emulator: &Emulator, job: &str) -> Vec<String> {
    let mut ids = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let uri = match &token {
            Some(token) => format!("/jobs/{job}/jobRuns?nextToken={token}"),
            None => format!("/jobs/{job}/jobRuns"),
        };
        let listed = emulator.call("GET", &uri, None).await;
        assert_eq!(
            listed.status, 200,
            "job {job:?}: ListJobRuns must be served, got {} {:?}",
            listed.status, listed.body
        );
        if let Some(runs) = listed.body["JobRuns"].as_array() {
            for run in runs {
                ids.push(run["RunId"].as_str().unwrap_or_default().to_string());
            }
        }
        let next = listed.text("NextToken");
        token = (!next.is_empty()).then_some(next);
        if token.is_none() {
            return ids;
        }
    }
}

#[tokio::test]
async fn a_second_start_while_the_jobs_run_is_in_flight_is_refused_and_records_nothing() {
    let cases = [
        Case {
            case: "a profile job whose run writes its profile",
            object: Some("sku,qty\na,2\nb,3\n"),
            profile: true,
            prefix: "profiles/",
            timeout: 0,
        },
        Case {
            case: "a profile job whose input object was never staged",
            object: None,
            profile: true,
            prefix: "nested/under/here/",
            timeout: 0,
        },
        Case {
            case: "a profile job whose timeout cuts its run off",
            object: Some("size\n1\n2\n"),
            profile: true,
            prefix: "profiles/",
            timeout: 1,
        },
        Case {
            case: "a recipe job whose run writes its output",
            object: Some("name,size\nhalyard,2\nboom,7\ngaff,11\n"),
            profile: false,
            prefix: "out/",
            timeout: 0,
        },
        Case {
            case: "a recipe job whose input object was never staged",
            object: None,
            profile: false,
            prefix: "out/",
            timeout: 0,
        },
    ];

    for (nth, case) in cases.iter().enumerate() {
        let emulator = Emulator::with_object_store_and_iam();
        emulator.given_bucket(BUCKET).await;
        let key = format!("in/data-{nth}.csv");
        if let Some(object) = case.object {
            emulator.given_object(BUCKET, &key, object).await;
        }
        let dataset = format!("busy-ds-{nth}");
        let job = format!("busy-job-{nth}");
        assert_eq!(
            create_dataset(&emulator, &dataset, &key).await.status,
            200,
            "case {:?}: the dataset must be created",
            case.case
        );
        let created = create_job(&emulator, case, &job, &dataset).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: the job must be created, got {} {:?}",
            case.case, created.status, created.body
        );

        let started = start_job_run(&emulator, &job).await;
        assert_eq!(
            started.status, 200,
            "case {:?}: the first StartJobRun must be served, got {} {:?}",
            case.case, started.status, started.body
        );
        let first_id = started.text("RunId");
        let (shortest, longest) = RUN_ID_BOUNDS;
        assert!(
            (shortest..=longest).contains(&first_id.chars().count()),
            "case {:?}: expected a RunId of {shortest}..{longest} characters, got {first_id:?}",
            case.case
        );

        // The run the start admitted is in flight: the first read of it reports a state a
        // run is still moving through, and nothing has completed.
        let run_uri = format!("/jobs/{job}/jobRun/{first_id}");
        let in_flight = emulator.call("GET", &run_uri, None).await;
        assert_eq!(
            in_flight.status, 200,
            "case {:?}: the minted RunId must resolve, got {} {:?}",
            case.case, in_flight.status, in_flight.body
        );
        let state = in_flight.text("State");
        assert!(
            IN_FLIGHT_RUN_STATES.contains(&state.as_str()),
            "case {:?}: expected the run in flight, got {state:?} {:?}",
            case.case,
            in_flight.body
        );
        assert!(
            in_flight.is_absent("CompletedOn"),
            "case {:?}: a run in flight has not completed, got {:?}",
            case.case,
            in_flight.member("CompletedOn")
        );

        // Every further start while that run is in flight is refused, in the same words,
        // and records nothing: the job keeps the one run it has.
        for attempt in ["the second start", "a start retried straight after the refusal"] {
            let refused = start_job_run(&emulator, &job).await;
            assert_eq!(
                refused.status, 409,
                "case {:?}/{attempt}: expected 409, got {} {:?}",
                case.case, refused.status, refused.body
            );
            assert_eq!(
                refused.error_type.as_deref(),
                Some("ConflictException"),
                "case {:?}/{attempt}: expected ConflictException, got {:?}",
                case.case,
                refused.error_type
            );
            assert_eq!(
                refused.error_message(),
                BUSY_MESSAGE,
                "case {:?}/{attempt}: unexpected refusal message, got {:?}",
                case.case,
                refused.error_message()
            );
            assert!(
                refused.is_absent("RunId"),
                "case {:?}/{attempt}: a refused start mints no run id, got {:?}",
                case.case,
                refused.member("RunId")
            );
            assert_eq!(
                listed_run_ids(&emulator, &job).await,
                vec![first_id.clone()],
                "case {:?}/{attempt}: a refused start must record no run",
                case.case
            );
        }

        // Once the run is terminal the identical call is admitted, under an id of its own,
        // and the listing carries both runs.
        poll_until_terminal(&emulator, &run_uri).await;
        let again = start_job_run(&emulator, &job).await;
        assert_eq!(
            again.status, 200,
            "case {:?}: a start after the run is terminal must be served, got {} {:?}",
            case.case, again.status, again.body
        );
        let second_id = again.text("RunId");
        assert_ne!(
            second_id, first_id,
            "case {:?}: the admitted start must mint a new id, got {first_id:?} twice",
            case.case
        );
        let mut both = vec![first_id.clone(), second_id.clone()];
        both.sort();
        let mut listed = listed_run_ids(&emulator, &job).await;
        listed.sort();
        assert_eq!(
            listed, both,
            "case {:?}: the admitted start must record its run beside the first",
            case.case
        );
    }
}

/// The window belongs to the JOB that is busy: a start of ANOTHER job is admitted while
/// this one has a run in flight, and each job's run history stays its own.
#[tokio::test]
async fn a_run_in_flight_holds_off_only_its_own_jobs_starts() {
    let emulator = Emulator::with_object_store_and_iam();
    emulator.given_bucket(BUCKET).await;
    emulator
        .given_object(BUCKET, "in/shared.csv", "name,size\nhalyard,2\n")
        .await;
    assert_eq!(
        create_dataset(&emulator, "shared-ds", "in/shared.csv")
            .await
            .status,
        200,
        "the dataset must be created"
    );
    let busy = Case {
        case: "the busy job",
        object: Some("name,size\nhalyard,2\n"),
        profile: false,
        prefix: "busy-out/",
        timeout: 0,
    };
    for job in ["job-one", "job-two"] {
        let created = create_job(&emulator, &busy, job, "shared-ds").await;
        assert_eq!(
            created.status, 200,
            "the job {job} must be created, got {} {:?}",
            created.status, created.body
        );
    }

    let first = start_job_run(&emulator, "job-one").await;
    assert_eq!(
        first.status, 200,
        "case \"the busy job's own start\": expected 200, got {} {:?}",
        first.status, first.body
    );
    let busy_run = first.text("RunId");

    let other = start_job_run(&emulator, "job-two").await;
    assert_eq!(
        other.status, 200,
        "case \"another job's start\": a run of one job must not hold another job off, \
         got {} {:?}",
        other.status, other.body
    );
    let other_run = other.text("RunId");
    assert_ne!(
        other_run, busy_run,
        "case \"another job's start\": each run carries an id of its own, got {busy_run:?} twice"
    );

    let refused = start_job_run(&emulator, "job-one").await;
    assert_eq!(
        refused.status, 409,
        "case \"the busy job, started again\": expected 409, got {} {:?}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.error_message(),
        BUSY_MESSAGE,
        "case \"the busy job, started again\": unexpected refusal message, got {:?}",
        refused.error_message()
    );

    assert_eq!(
        listed_run_ids(&emulator, "job-one").await,
        vec![busy_run.clone()],
        "case \"the busy job\": the refusal must leave it the one run it started"
    );
    assert_eq!(
        listed_run_ids(&emulator, "job-two").await,
        vec![other_run.clone()],
        "case \"another job\": its own run is the only one it holds"
    );
}
