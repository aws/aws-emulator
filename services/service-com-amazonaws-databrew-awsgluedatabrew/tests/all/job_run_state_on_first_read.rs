// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: a job run reports the state its WORK reached — `StartJobRun`
//! performs the run and records that state — and it reaches it on the CLOCK: the run is
//! accepted in a non-terminal state, so the read a client takes straight after the start
//! reports the run in flight, and the read taken once the run's completion falls due reports
//! the terminal state together with the `CompletedOn`, the `ExecutionTime` and the `Outputs`
//! that go with it, which `ListJobRuns` reports alike. No read invents a terminal state the
//! work did not reach.
//!
//! A terminal state is only ever the one the work got to, so the table spans the outcomes
//! a run's work reaches — the profile or the output written (`SUCCEEDED`), an input the run
//! could not read (`FAILED` with the reason as its `ErrorMessage`), and work its job's
//! `Timeout` cut off before it began (`TIMEOUT`, which writes nothing) — across both kinds
//! of job (`CreateProfileJob` and `CreateRecipeJob`), two forms of output prefix and
//! datasets of different sizes.
//!
//! Driven end to end with the emulator's own Amazon S3 and IAM mounted beside this service
//! on one engine — what `core/router` assembles — so the artifact a run reports is read
//! back out of the service that owns objects.

use serde_json::{json, Value};

use crate::databrew_harness::{poll_until_terminal, Emulator, Reply, ROLE_ARN, TERMINAL_RUN_STATES};

/// The bucket every case stages its dataset object in and writes its artifact to.
const BUCKET: &str = "brew-first-read";

/// One case: the job started, and what the one read that follows the start must report.
struct Case {
    case: &'static str,
    /// The bytes staged as the dataset's object, or `None` to stage NO object at all, so
    /// the run's read of its input is what fails.
    object: Option<&'static str>,
    /// Whether the job is a profile job (`CreateProfileJob`) or a recipe job
    /// (`CreateRecipeJob`).
    profile: bool,
    /// The key prefix the job's output is addressed by.
    prefix: &'static str,
    /// The `Timeout` the job is created with, in minutes; 0 asks for none.
    timeout: i64,
    /// The state the run reaches once its completion falls due.
    expected: &'static str,
    /// Whether the run must have left exactly one object under `prefix`.
    artifact: bool,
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

#[tokio::test]
async fn a_run_reports_the_state_its_work_reached() {
    let cases = [
        Case {
            case: "a profile run of a readable dataset",
            object: Some("sku,qty,colour\na,2,red\nb,,blue\nc,3,\nd,3,red\n"),
            profile: true,
            prefix: "profiles/",
            timeout: 0,
            expected: "SUCCEEDED",
            artifact: true,
        },
        Case {
            case: "a profile run writing under a nested prefix",
            object: Some("size\n1\n"),
            profile: true,
            prefix: "nested/under/here/",
            timeout: 0,
            expected: "SUCCEEDED",
            artifact: true,
        },
        Case {
            case: "a profile run whose input object was never staged",
            object: None,
            profile: true,
            prefix: "profiles/",
            timeout: 0,
            expected: "FAILED",
            artifact: false,
        },
        Case {
            case: "a profile run its job's timeout cut off",
            object: Some("size\n1\n2\n"),
            profile: true,
            prefix: "profiles/",
            timeout: 1,
            expected: "TIMEOUT",
            artifact: false,
        },
        Case {
            case: "a recipe run of a readable dataset",
            object: Some("name,size\nhalyard,2\nboom,7\n"),
            profile: false,
            prefix: "out/",
            timeout: 0,
            expected: "SUCCEEDED",
            artifact: true,
        },
        Case {
            case: "a recipe run whose input object was never staged",
            object: None,
            profile: false,
            prefix: "out/",
            timeout: 0,
            expected: "FAILED",
            artifact: false,
        },
    ];

    for (nth, case) in cases.iter().enumerate() {
        let emulator = Emulator::with_object_store_and_iam();
        emulator.given_bucket(BUCKET).await;
        let key = format!("in/data-{nth}.csv");
        if let Some(object) = case.object {
            emulator.given_object(BUCKET, &key, object).await;
        }
        let dataset = format!("ds-{nth}");
        let job = format!("job-{nth}");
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

        let started = emulator
            .call("POST", &format!("/jobs/{job}/startJobRun"), None)
            .await;
        assert_eq!(
            started.status, 200,
            "case {:?}: StartJobRun must be served, got {} {:?}",
            case.case, started.status, started.body
        );
        let run_id = started.text("RunId");
        let run_uri = format!("/jobs/{job}/jobRun/{run_id}");

        // The read taken as soon as the start answered: a run is accepted in a non-terminal
        // state, which is the window a stop is admitted in and a second start refused in.
        let in_flight = emulator.call("GET", &run_uri, None).await;
        assert_eq!(
            in_flight.status, 200,
            "case {:?}: the minted RunId must resolve, got {} {:?}",
            case.case, in_flight.status, in_flight.body
        );
        assert!(
            !TERMINAL_RUN_STATES.contains(&in_flight.text("State").as_str()),
            "case {:?}: a run is accepted in a non-terminal state, got {:?}",
            case.case,
            in_flight.body
        );

        // And the state its work settled, once the clock makes the completion due.
        let read = poll_until_terminal(&emulator, &run_uri).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: the minted RunId must resolve, got {} {:?}",
            case.case, read.status, read.body
        );
        let state = read.text("State");
        assert!(
            TERMINAL_RUN_STATES.contains(&state.as_str()),
            "case {:?}: the settled run reports a state it no longer moves out of, got \
             {state:?}",
            case.case
        );
        assert_eq!(
            state, case.expected,
            "case {:?}: expected {}, got {state:?} {:?}",
            case.case, case.expected, read.body
        );
        assert_eq!(
            read.text("RunId"),
            run_id,
            "case {:?}: the read must echo the id the start minted, got {:?}",
            case.case,
            read.body["RunId"]
        );
        assert_eq!(
            read.text("JobName"),
            job,
            "case {:?}: the run names the job it ran, got {:?}",
            case.case,
            read.body["JobName"]
        );
        assert_eq!(
            read.text("DatasetName"),
            dataset,
            "case {:?}: the run names the dataset it read, got {:?}",
            case.case,
            read.body["DatasetName"]
        );

        // A finished run reports WHEN it completed and how long it consumed.
        let started_on = read.body["StartedOn"].as_f64().unwrap_or_default();
        let completed_on = read.body["CompletedOn"].as_f64().unwrap_or_default();
        assert!(
            started_on > 0.0 && completed_on >= started_on,
            "case {:?}: expected CompletedOn at or after StartedOn, got {started_on} -> \
             {completed_on}",
            case.case
        );
        assert!(
            read.body["ExecutionTime"].as_i64().unwrap_or(-1) >= 0,
            "case {:?}: expected the seconds the run consumed, got {:?}",
            case.case,
            read.body["ExecutionTime"]
        );
        // The diagnosis belongs to the outcome: a run that did not finish its work says
        // why, while a run cut off by its job's own period reports the state as the whole
        // diagnosis.
        match case.expected {
            "FAILED" => assert!(
                !read.text("ErrorMessage").is_empty(),
                "case {:?}: a FAILED run must report why, got {:?}",
                case.case,
                read.body
            ),
            _ => assert!(
                read.is_absent("ErrorMessage"),
                "case {:?}: expected no ErrorMessage, got {:?}",
                case.case,
                read.body["ErrorMessage"]
            ),
        }

        // `ListJobRuns` reads the same run out of the same store.
        let listed = emulator
            .call("GET", &format!("/jobs/{job}/jobRuns"), None)
            .await;
        assert_eq!(
            listed.body["JobRuns"][0]["State"],
            json!(case.expected),
            "case {:?}: ListJobRuns must report the state DescribeJobRun did, got {:?}",
            case.case,
            listed.body["JobRuns"]
        );

        // The state is backed by what the run left behind: an artifact under the output
        // prefix for work that finished, and nothing at all for work that did not.
        let keys = emulator.keys_under(BUCKET, case.prefix).await;
        assert_eq!(
            keys.len(),
            usize::from(case.artifact),
            "case {:?}: expected {} object(s) under {:?}, got {keys:?}",
            case.case,
            usize::from(case.artifact),
            case.prefix
        );

        if !case.artifact {
            continue;
        }
        // What the run REPORTS is the artifact it wrote: one output, in the bucket and
        // under the prefix the job was created with.
        let outputs = read.member("Outputs");
        let outputs = outputs.as_array().unwrap_or_else(|| {
            panic!("case {:?}: a finished run reports its output, got {outputs:?}", case.case)
        });
        assert_eq!(
            outputs.len(),
            1,
            "case {:?}: the job writes one output, so the run reports one, got {outputs:?}",
            case.case
        );
        assert_eq!(
            outputs[0]["Location"]["Bucket"],
            json!(BUCKET),
            "case {:?}: the output names the job's bucket, got {:?}",
            case.case,
            outputs[0]["Location"]
        );
        if !case.profile {
            continue;
        }
        // A profile run mints the key of the ONE document it writes, so the location it
        // reports is that object — readable, and naming the run that produced it.
        let written = outputs[0]["Location"]["Key"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            written.starts_with(case.prefix) && written.ends_with(".json"),
            "case {:?}: expected a .json document under {:?}, got {written:?}",
            case.case,
            case.prefix
        );
        assert_eq!(
            keys,
            vec![written.clone()],
            "case {:?}: the reported output must be the object the run wrote",
            case.case
        );
        let document = emulator
            .object_text(BUCKET, &written)
            .await
            .unwrap_or_else(|| panic!("case {:?}: {written} must be readable", case.case));
        let document: Value = serde_json::from_str(&document).unwrap_or_else(|error| {
            panic!(
                "case {:?}: {written} must be the profile JSON document ({error}): {document}",
                case.case
            )
        });
        assert_eq!(
            document["jobName"],
            json!(job),
            "case {:?}: the document names the job that wrote it, got {:?}",
            case.case,
            document["jobName"]
        );
        assert_eq!(
            document["jobRunId"],
            json!(run_id),
            "case {:?}: the document names the run that wrote it, got {:?}",
            case.case,
            document["jobRunId"]
        );
    }
}
