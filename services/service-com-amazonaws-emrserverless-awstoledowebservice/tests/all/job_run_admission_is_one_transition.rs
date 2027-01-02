// SPDX-License-Identifier: CC0-1.0

//! A SUBMITTED JOB RUN'S WHOLE ADMISSION IS ONE TRANSITION OF THE CLOCK'S, end to end over
//! HTTP.
//!
//! RULE: the states a job run is admitted through are stations inside the ONE transition the
//! submit started, not pieces of work that each take a transition of their own — so a run whose
//! own work has answered is at rest one such span after its submit, every state it passes
//! through falling due inside that span as an equal share of it, and a client that submits work
//! and then waits for the run's verdict to a deadline of its own is given that verdict rather
//! than finding the run still in flight.
//!
//! What the rule rests on in the model: `JobRunState` enumerates `SUBMITTED`, `PENDING`,
//! `SCHEDULED`, `RUNNING`, `SUCCESS`, `FAILED`, `CANCELLING`, `CANCELLED` and `QUEUED`;
//! `JobRun$queuedDurationMilliseconds` is "the total time for a job in the QUEUED state in
//! milliseconds", `startedAt` is "the date and time when the job moved to the RUNNING state" and
//! `endedAt` is "the date and time when the job was terminated"
//! (`smithy_query(query="shape",shape="JobRun,JobRunState")`). Each of those is therefore a
//! state the run is READ in and then LEAVES, and the instants the run reports say when each move
//! fell DUE — which is why this suite asserts the rule on those reported instants and on the
//! state the run came to, and never on how fast the host ran.
//!
//! The rows differ along what the rule generalises over: WHAT the submitted work is — the
//! example the Amazon EMR image ships, a Python application of the caller's own, an entry point
//! the object store holds nothing at, an entry point that is no Python application at all, and a
//! driver this emulator runs nothing for — and HOW the application the run was submitted to came
//! up: started beforehand, or started by the submit itself because the application's
//! `autoStartConfiguration` enables it, which is what a client that creates an application and
//! submits one run to it does.
//!
//! Every wait here is a POLL for a CONDITION with a generous deadline; nothing sleeps a span
//! out.

use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_emrserverless_awstoledowebservice::state::{
    non_terminal_job_run_window, JOB_RUN_STAGES, JOB_RUN_STAGE_TRANSITION,
};

use super::application_lifecycle::{
    create_application, emulator, get_application, given_spark_bucket, put_object, settled_job_run,
    start_job_run, started_application, Answer, EXECUTION_ROLE, JOB_RUN_REST_DEADLINE, SPARK_BUCKET,
};

/// The `JobRunState` values a run never leaves.
///
/// Source: `smithy_query(query="shape",shape="JobRunState")` — the three of the enum's values
/// that name a finished run. Written out here rather than imported, so a wrong set in `src/`
/// cannot make this suite pass.
const TERMINAL_STATES: &[&str] = &["SUCCESS", "FAILED", "CANCELLED"];

/// How often this suite looks again while it polls for a condition.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The span this emulator may hold a submitted job run in flight for on the CLOCK's own account
/// — its whole ADMISSION, from the submit to the state its own work answered — both ends of it.
///
/// Written out here rather than imported, so an admission in `src/` that spends a transition of
/// its own on each state the run passes through cannot make this suite pass: a run admitted that
/// way outlasts the deadline a client waiting for its verdict waits to, and such a client is told
/// a timeout instead of the state the run came to. Deliberately not zero at the other end, so a
/// caller reading the run straight after the submit still finds it in flight.
const SHORTEST_CHOSEN_ADMISSION: Duration = Duration::from_secs(1);
/// See [`SHORTEST_CHOSEN_ADMISSION`].
const LONGEST_CHOSEN_ADMISSION: Duration = Duration::from_secs(5);

/// The examples JAR an Amazon EMR image ships, named with the scheme a Spark submit names a
/// file already on the image with.
const IMAGE_EXAMPLES_JAR: &str = "local:///usr/lib/spark/examples/jars/spark-examples.jar";

/// One submitted workload the rule is asserted over.
struct Row {
    case: &'static str,
    /// The `jobDriver` the submit carries.
    driver: Value,
    /// The program the object store is to hold at the row's entry point, for a row that stages
    /// one of its own.
    program: Option<(&'static str, &'static str)>,
    /// Whether this row's work is decided without RUNNING any of it, so the state the run comes
    /// to rest in is owed by the clock alone and falls due with the last share of the admission.
    /// A row whose work really runs rests no earlier than that, and later only while that work
    /// is still in flight.
    answers_without_running: bool,
}

/// The rows the rule is asserted over. See the suite docs for what they span.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the example the image ships",
            driver: json!({
                "sparkSubmit": {
                    "entryPoint": IMAGE_EXAMPLES_JAR,
                    "entryPointArguments": ["2"],
                    "sparkSubmitParameters":
                        "--class org.apache.spark.examples.SparkPi --conf spark.executor.cores=1",
                }
            }),
            program: None,
            answers_without_running: false,
        },
        Row {
            case: "a Python application the object store holds",
            driver: json!({
                "sparkSubmit": { "entryPoint": format!("s3://{SPARK_BUCKET}/admission/computes.py") }
            }),
            program: Some((
                "admission/computes.py",
                "value = sum(index for index in range(10))\n",
            )),
            answers_without_running: false,
        },
        Row {
            case: "an entry point the object store holds nothing at",
            driver: json!({
                "sparkSubmit": { "entryPoint": format!("s3://{SPARK_BUCKET}/admission/absent.py") }
            }),
            program: None,
            answers_without_running: false,
        },
        Row {
            case: "an entry point that is no Python application",
            driver: json!({
                "sparkSubmit": { "entryPoint": format!("s3://{SPARK_BUCKET}/admission/notes.txt") }
            }),
            program: None,
            answers_without_running: true,
        },
        Row {
            case: "a driver this emulator runs nothing for",
            driver: json!({ "hive": { "query": "SELECT 1" } }),
            program: None,
            answers_without_running: true,
        },
    ]
}

/// How the application a row's run is submitted to came up.
struct Host {
    case: &'static str,
    /// Whether the application is brought to `STARTED` before anything is submitted to it, or
    /// left in `CREATED` for the submit's own `autoStartConfiguration` to start.
    started_beforehand: bool,
}

/// Both ways an application a run is submitted to comes up.
fn hosts() -> Vec<Host> {
    vec![
        Host {
            case: "an application started beforehand",
            started_beforehand: true,
        },
        Host {
            case: "an application the submit starts itself",
            started_beforehand: false,
        },
    ]
}

/// The application state `GetApplication` reports, polled for until it is `want` or a generous
/// deadline passes.
async fn poll_application_state(
    router: &MultiServiceRouter,
    case: &str,
    application_id: &str,
    want: &str,
) {
    let deadline = Instant::now() + JOB_RUN_REST_DEADLINE;
    loop {
        let answer = get_application(router, application_id).await;
        let state = answer
            .at("/application/state")
            .as_str()
            .unwrap_or_default()
            .to_string();
        if state == want {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the application never reached {want}, last saw {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// An application whose `autoStartConfiguration` enables the start a submit makes, left in
/// `CREATED` so only a submit can start it.
async fn auto_starting_application(router: &MultiServiceRouter, token: &str) -> String {
    let answer = create_application(
        router,
        json!({
            "clientToken": token,
            "releaseLabel": "emr-7.1.0",
            "type": "SPARK",
            "autoStartConfiguration": { "enabled": true },
            "maximumCapacity": { "cpu": "8vCPU", "memory": "32GB" },
        }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {token:?}: CreateApplication expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    let application_id = answer
        .at("/applicationId")
        .as_str()
        .unwrap_or_default()
        .to_string();
    poll_application_state(router, token, &application_id, "CREATED").await;
    application_id
}

/// One instant the run reports, as the epoch-seconds number this protocol carries it as.
fn instant_of(case: &str, run: &Answer, member: &str) -> f64 {
    run.at(&format!("/jobRun/{member}"))
        .as_f64()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: a settled run reports its {member}, got {:?}",
                run.body
            )
        })
}

/// The whole milliseconds between two reported epoch-seconds instants.
///
/// Every instant this API reports is carried at millisecond resolution, so the span between two
/// of them is a whole number of milliseconds once the reading is taken back out of the
/// epoch-seconds number it travelled in.
fn millis_between(from: f64, to: f64) -> i64 {
    ((to - from) * 1_000.0).round() as i64
}

/// RULE: whatever the submitted work is, and however the application it was submitted to came
/// up, a job run's whole admission is ONE transition of the clock's: the run leaves the states
/// it is admitted through, reports the move to `RUNNING` and the span it spent `QUEUED` as
/// shares of that one transition, and is at rest one whole transition after its submit — later
/// only while its own work is still in flight.
#[tokio::test]
async fn a_submitted_runs_whole_admission_is_one_transition_of_the_clock() {
    // The share of the admission each state it owes takes, and the admission itself, both as
    // the milliseconds the reported instants are carried at.
    let share = i64::try_from(JOB_RUN_STAGE_TRANSITION.as_millis()).unwrap_or(i64::MAX);
    let admission = i64::try_from(non_terminal_job_run_window().as_millis()).unwrap_or(i64::MAX);
    // Which share of the admission the move to `RUNNING` is: the stages ahead of it, and the
    // move itself.
    let running_share = i64::try_from(
        JOB_RUN_STAGES
            .iter()
            .position(|(state, _details)| *state == "RUNNING")
            .unwrap_or_else(|| panic!("RUNNING is one of the states a run is admitted through"))
            + 1,
    )
    .unwrap_or(i64::MAX);
    assert_eq!(
        share * (i64::try_from(JOB_RUN_STAGES.len()).unwrap_or(i64::MAX) + 1),
        admission,
        "the admission's span is shared between the states it owes, got {share} ms each of \
         {admission} ms"
    );
    assert!(
        (SHORTEST_CHOSEN_ADMISSION..=LONGEST_CHOSEN_ADMISSION)
            .contains(&non_terminal_job_run_window()),
        "a run's whole admission must be one transition this emulator chooses, between \
         {SHORTEST_CHOSEN_ADMISSION:?} and {LONGEST_CHOSEN_ADMISSION:?}, got {:?}",
        non_terminal_job_run_window()
    );

    let router = emulator();
    given_spark_bucket(&router).await;

    // Every row's work is staged and submitted FIRST, to both applications, and the runs are
    // read back afterwards, so they are in flight together and the suite waits out one run's
    // admission rather than one per row.
    let rows = rows();
    let hosts = hosts();
    let mut submitted: Vec<(usize, usize, String, String)> = Vec::new();
    for (host_ordinal, host) in hosts.iter().enumerate() {
        let token = format!("tok-admission-{host_ordinal}");
        let application_id = if host.started_beforehand {
            started_application(&router, &token).await
        } else {
            auto_starting_application(&router, &token).await
        };
        for (row_ordinal, row) in rows.iter().enumerate() {
            let case = format!("{} submitting {}", host.case, row.case);
            if let Some((key, program)) = row.program {
                put_object(&router, key, Bytes::from(program)).await;
            }
            let answer = start_job_run(
                &router,
                &application_id,
                json!({
                    "clientToken": format!("job-admission-{host_ordinal}-{row_ordinal}"),
                    "executionRoleArn": EXECUTION_ROLE,
                    "name": format!("admission-{host_ordinal}-{row_ordinal}"),
                    "jobDriver": row.driver,
                }),
            )
            .await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: StartJobRun expected 200, got {} with {:?}",
                answer.status, answer.body
            );
            submitted.push((
                host_ordinal,
                row_ordinal,
                application_id.clone(),
                answer
                    .at("/jobRunId")
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            ));
        }
        // An application a submit starts is STARTED by that submit: the run's admission is not
        // waiting on an application that never leaves the state the create left it in.
        poll_application_state(&router, host.case, &application_id, "STARTED").await;
    }

    for (host_ordinal, row_ordinal, application_id, job_run_id) in &submitted {
        let row = &rows[*row_ordinal];
        let case = format!("{} submitting {}", hosts[*host_ordinal].case, row.case);
        let rested = settled_job_run(&router, application_id, job_run_id).await;
        assert_eq!(
            rested.status, 200,
            "case {case:?}: GetJobRun expected 200, got {} with {:?}",
            rested.status, rested.body
        );
        let state = rested
            .at("/jobRun/state")
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            TERMINAL_STATES.contains(&state.as_str()),
            "case {case:?}: a submitted run leaves the states it is admitted through and comes \
             to rest, got {state:?} with {:?}",
            rested.at("/jobRun/stateDetails")
        );

        let created_at = instant_of(&case, &rested, "createdAt");
        let started_at = instant_of(&case, &rested, "startedAt");
        let ended_at = instant_of(&case, &rested, "endedAt");

        // "The date and time when the job moved to the RUNNING state": that move is one of the
        // shares the admission is divided into, so it falls due exactly that many shares after
        // the submit — whatever the work turns out to be.
        let to_running = millis_between(created_at, started_at);
        assert_eq!(
            to_running,
            share * running_share,
            "case {case:?}: the move to RUNNING is share {running_share} of the admission, which \
             is {} ms after the submit, got {to_running} ms",
            share * running_share
        );

        // ... and "the total time for a job in the QUEUED state in milliseconds" is the one
        // share that state lasts, not a whole transition of its own.
        let queued = rested.at("/jobRun/queuedDurationMilliseconds");
        assert_eq!(
            queued.as_i64(),
            Some(share),
            "case {case:?}: a run reports the {share} ms share of the admission it spent QUEUED, \
             got {queued:?}"
        );

        // The state the run comes to REST in falls due with the last share of the admission, so
        // a run is never at rest before its whole admission is over ...
        let to_rest = millis_between(created_at, ended_at);
        assert!(
            to_rest >= admission,
            "case {case:?}: a run is at rest no earlier than the {admission} ms its admission \
             takes, got {to_rest} ms"
        );
        // ... and no later than that, unless its own WORK was still in flight: a row whose work
        // is decided without running any of it rests on the clock's own instant.
        if row.answers_without_running {
            assert_eq!(
                to_rest, admission,
                "case {case:?}: work nothing had to run rests the run one whole {admission} ms \
                 admission after its submit, got {to_rest} ms"
            );
        }
        assert!(
            millis_between(started_at, ended_at) >= share,
            "case {case:?}: the state the run's work answered falls due a share after the move \
             to RUNNING, got {} ms",
            millis_between(started_at, ended_at)
        );
    }
}
