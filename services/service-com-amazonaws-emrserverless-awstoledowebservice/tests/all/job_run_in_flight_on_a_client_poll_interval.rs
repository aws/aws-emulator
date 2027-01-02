// SPDX-License-Identifier: CC0-1.0

//! A SUBMITTED JOB RUN IS READABLE IN THE NON-TERMINAL STATES BY A CLIENT WATCHING IT ON ITS
//! OWN INTERVAL, end to end over HTTP.
//!
//! RULE: every state the clock owes a submitted job run lasts a span of its own, so a run a
//! client submitted and left alone stays in the non-terminal `JobRunState` values
//! (`SUBMITTED`, `PENDING`, `QUEUED`, `SCHEDULED`, `RUNNING`) across several of the looks a
//! client takes at the lifecycle on an interval of its own — `GetJobRun` reports a non-terminal
//! state and `ListJobRuns` filtered on those states reports the run — rather than passing
//! through all of them inside one such look. Nothing but a cancel or the run's own work takes
//! it out of them.
//!
//! What the rule rests on in the model: `JobRunState` enumerates `SUBMITTED`, `PENDING`,
//! `SCHEDULED`, `RUNNING`, `SUCCESS`, `FAILED`, `CANCELLING`, `CANCELLED` and `QUEUED`;
//! `JobRun$queuedDurationMilliseconds` is "the total time for a job in the QUEUED state" and
//! `startedAt` is "the date and time when the job moved to the RUNNING state", so each of
//! those is a state a run is READ in and then leaves, and `ListJobRunsRequest$states` is "an
//! optional filter for job run states" that a client uses to find exactly those runs
//! (`smithy_query(query="shape",shape="JobRunState,JobRunSummary")`,
//! `smithy_query(query="operation",operation="ListJobRuns")`).
//!
//! The rows differ along what the rule generalises over: WHAT the submitted work is — an entry
//! point the object store holds nothing at, a Python application it holds that computes and
//! ends at once, and a driver this emulator runs nothing for — because the states a run is
//! admitted through are the clock's whatever the work turns out to be, including work that
//! answers the instant it is claimed.
//!
//! Every wait here is a POLL for a CONDITION with a generous deadline, taken at the interval a
//! client watches on; nothing is asserted about how fast the host runs.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::application_lifecycle::{
    cancel_job_run, emulator, get_job_run, given_spark_bucket, list_job_runs, put_object,
    start_job_run, started_application, EXECUTION_ROLE, JOB_RUN_REST_DEADLINE, SPARK_BUCKET,
};

/// The interval a client that watches a job run looks at it on.
///
/// A client drives a job-run lifecycle with a waiter or a hand-written loop that looks about
/// this often, not every few milliseconds, and what it is told must not depend on how finely it
/// asks. This is the interval every poll in this suite takes: more than one of its looks lands
/// inside the one span a run's admission takes, which is what makes the run observable in
/// flight to it at all.
const CLIENT_POLL_INTERVAL: Duration = Duration::from_secs(1);

/// How many of those looks must find a run the client left alone still in flight.
///
/// More than one: a window a single look can straddle is a window no client observes at all,
/// which is the same as a run that was never in flight.
const LOOKS_IN_FLIGHT: usize = 2;

/// The non-terminal `JobRunState` values a client filters a listing on to find the work in
/// flight, and the terminal one a cancelled run comes to rest in.
///
/// Source: `smithy_query(query="shape",shape="JobRunState")` — the enum's values less the
/// three terminal ones (`SUCCESS`, `FAILED`, `CANCELLED`) and less `CANCELLING`, which is the
/// leg a cancel inserts rather than a state a submitted run is admitted through. Written out
/// here rather than imported, so a wrong set in `src/` cannot make this suite pass.
const IN_FLIGHT_STATES: &[&str] = &["SUBMITTED", "PENDING", "SCHEDULED", "QUEUED", "RUNNING"];

/// The `JobRunState` values a run never leaves. Source: the same enum.
const TERMINAL_STATES: &[&str] = &["SUCCESS", "FAILED", "CANCELLED"];

/// One submitted workload the rule is asserted over.
struct Row {
    case: &'static str,
    /// The `jobDriver` the submit carries.
    driver: Value,
    /// The program the object store is to hold at the row's entry point, when the row stages
    /// one of its own.
    program: Option<&'static str>,
}

/// The rows the rule is asserted over. See the suite docs for what they span.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an entry point the object store holds nothing at",
            driver: json!({
                "sparkSubmit": { "entryPoint": format!("s3://{SPARK_BUCKET}/flight/absent.py") }
            }),
            program: None,
        },
        Row {
            case: "a Python application the object store holds that ends at once",
            driver: json!({
                "sparkSubmit": { "entryPoint": format!("s3://{SPARK_BUCKET}/flight/computes.py") }
            }),
            program: Some("value = sum(index for index in range(10))\n"),
        },
        Row {
            case: "a driver this emulator runs nothing for",
            driver: json!({ "hive": { "query": "SELECT 1" } }),
            program: None,
        },
    ]
}

/// The key under the suite's bucket the row's entry point names, for a row that stages a
/// program of its own.
fn staged_key(row: &Row) -> String {
    row.driver
        .pointer("/sparkSubmit/entryPoint")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit_once(&format!("{SPARK_BUCKET}/"))
        .map(|(_bucket, key)| key.to_string())
        .unwrap_or_default()
}

/// Submit every row's work to one application, the rows together, and answer the run id of
/// each.
async fn submit_rows(
    router: &MultiServiceRouter,
    application_id: &str,
    token_prefix: &str,
    rows: &[Row],
) -> Vec<String> {
    let mut submitted = Vec::new();
    for (ordinal, row) in rows.iter().enumerate() {
        let case = row.case;
        if let Some(program) = row.program {
            let key = staged_key(row);
            assert!(
                !key.is_empty(),
                "case {case:?}: a row that stages a program names one in the bucket under test"
            );
            put_object(router, &key, Bytes::from(program)).await;
        }
        let answer = start_job_run(
            router,
            application_id,
            json!({
                "clientToken": format!("{token_prefix}-{ordinal}"),
                "executionRoleArn": EXECUTION_ROLE,
                "name": format!("{token_prefix}-{ordinal}"),
                "jobDriver": row.driver,
            }),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: StartJobRun expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        submitted.push(
            answer
                .at("/jobRunId")
                .as_str()
                .unwrap_or_default()
                .to_string(),
        );
    }
    submitted
}

/// The `JobRunState` `GetJobRun` reports for one run.
async fn state_of(router: &MultiServiceRouter, application_id: &str, job_run_id: &str) -> String {
    let answer = get_job_run(router, application_id, job_run_id).await;
    assert_eq!(
        answer.status, 200,
        "GetJobRun expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
        .at("/jobRun/state")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The ids a `ListJobRuns` filtered on `states` reports, asserted to be a 200.
async fn listed_ids(
    router: &MultiServiceRouter,
    application_id: &str,
    case: &str,
    states: &[&str],
) -> BTreeSet<String> {
    let filter = states
        .iter()
        .map(|state| format!("states={state}"))
        .collect::<Vec<String>>()
        .join("&");
    let listed = list_job_runs(router, application_id, &format!("?{filter}")).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: ListJobRuns expected 200, got {} with {:?}",
        listed.status, listed.body
    );
    listed
        .body
        .get("jobRuns")
        .and_then(Value::as_array)
        .unwrap_or(&Vec::new())
        .iter()
        .map(|summary| summary["id"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// RULE: a run a client submitted and left alone is still reported by a listing filtered on
/// the non-terminal states once that client has watched a SIBLING run of the same application
/// through a cancel on its own poll interval — the cancelled run is reported under
/// `CANCELLED`, the untouched ones under the states they are in flight in, and neither
/// listing names the other's runs.
#[tokio::test]
async fn a_run_left_alone_is_still_in_flight_when_a_siblings_cancel_has_been_observed() {
    let router = emulator();
    given_spark_bucket(&router).await;
    let application_id = started_application(&router, "tok-sibling-cancel").await;

    // The run the client cancels, submitted first so it is the oldest work of the
    // application, and then the runs it leaves alone.
    let cancelled_run = submit_rows(
        &router,
        &application_id,
        "sibling-cancelled",
        &rows()[..1],
    )
    .await
    .remove(0);
    let rows = rows();
    let left_alone = submit_rows(&router, &application_id, "sibling-flight", &rows).await;

    let cancel = cancel_job_run(&router, &application_id, &cancelled_run, "").await;
    assert_eq!(
        cancel.status, 200,
        "CancelJobRun expected 200, got {} with {:?}",
        cancel.status, cancel.body
    );

    // The client watches its OWN run through the cancel, on its own interval, exactly as a
    // waiter does: look, and look again only after the interval has passed.
    let deadline = Instant::now() + JOB_RUN_REST_DEADLINE;
    let mut seen: Vec<String> = Vec::new();
    loop {
        let state = state_of(&router, &application_id, &cancelled_run).await;
        seen.push(state.clone());
        if state == "CANCELLED" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the cancelled run never reached CANCELLED, having been {seen:?}"
        );
        tokio::time::sleep(CLIENT_POLL_INTERVAL).await;
    }

    // ... and at that point the runs it never touched are still in flight, to `GetJobRun` and
    // to the listing a client filters on the non-terminal states alike.
    let in_flight = listed_ids(
        &router,
        &application_id,
        "the non-terminal listing",
        IN_FLIGHT_STATES,
    )
    .await;
    for (ordinal, row) in rows.iter().enumerate() {
        let case = row.case;
        let job_run_id = &left_alone[ordinal];
        let state = state_of(&router, &application_id, job_run_id).await;
        assert!(
            IN_FLIGHT_STATES.contains(&state.as_str()),
            "case {case:?}: a run nobody cancelled is in flight while its sibling's cancel is \
             being watched on a {CLIENT_POLL_INTERVAL:?} interval, got {state:?} after the \
             sibling went {seen:?}"
        );
        assert!(
            in_flight.contains(job_run_id),
            "case {case:?}: a run in {state} must be reported by a listing filtered on the \
             non-terminal states, got {in_flight:?}"
        );
    }
    assert!(
        !in_flight.contains(&cancelled_run),
        "the cancelled run must not be reported by the non-terminal listing, got {in_flight:?}"
    );

    // The terminal filter is the other half of the same answer: it names the cancelled run and
    // none of the runs still in flight.
    let cancelled = listed_ids(
        &router,
        &application_id,
        "the CANCELLED listing",
        &["CANCELLED"],
    )
    .await;
    assert_eq!(
        cancelled,
        BTreeSet::from([cancelled_run.clone()]),
        "a listing filtered on CANCELLED names the cancelled run and nothing else, got \
         {cancelled:?}"
    );
}

/// RULE: a client that looks at a submitted run on an interval of its own reads it in flight
/// over MORE THAN ONE of those looks, and the listing filtered on the non-terminal states
/// reports it at every one of them — whatever the submitted work is — before the run comes to
/// rest for good.
#[tokio::test]
async fn a_client_looking_on_its_own_interval_reads_a_submitted_run_in_flight_more_than_once() {
    let router = emulator();
    given_spark_bucket(&router).await;
    let application_id = started_application(&router, "tok-client-interval").await;

    // Every row's work is submitted first and the runs are then watched TOGETHER, so the suite
    // waits out one run's window rather than one per row.
    let rows = rows();
    let submitted = submit_rows(&router, &application_id, "client-interval", &rows).await;

    // What each run was seen in, look by look, until every one of them has come to rest.
    let deadline = Instant::now() + JOB_RUN_REST_DEADLINE;
    let mut observed: Vec<Vec<String>> = vec![Vec::new(); rows.len()];
    loop {
        let in_flight = listed_ids(
            &router,
            &application_id,
            "the non-terminal listing",
            IN_FLIGHT_STATES,
        )
        .await;
        let mut at_rest = 0;
        for (ordinal, row) in rows.iter().enumerate() {
            let case = row.case;
            let job_run_id = &submitted[ordinal];
            let state = state_of(&router, &application_id, job_run_id).await;
            if IN_FLIGHT_STATES.contains(&state.as_str()) {
                assert!(
                    in_flight.contains(job_run_id),
                    "case {case:?}: a run in {state} must be reported by a listing filtered on \
                     the non-terminal states, got {in_flight:?}"
                );
            } else {
                assert!(
                    TERMINAL_STATES.contains(&state.as_str()),
                    "case {case:?}: a run nobody cancelled is either in flight or at rest, got \
                     {state:?}"
                );
                at_rest += 1;
            }
            observed[ordinal].push(state);
        }
        if at_rest == rows.len() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "a submitted run never came to rest, having been {observed:?}"
        );
        tokio::time::sleep(CLIENT_POLL_INTERVAL).await;
    }

    for (ordinal, row) in rows.iter().enumerate() {
        let case = row.case;
        let seen = &observed[ordinal];
        let looks_in_flight = seen
            .iter()
            .filter(|state| IN_FLIGHT_STATES.contains(&state.as_str()))
            .count();
        assert!(
            looks_in_flight >= LOOKS_IN_FLIGHT,
            "case {case:?}: a client looking every {CLIENT_POLL_INTERVAL:?} must read the run \
             in flight at {LOOKS_IN_FLIGHT} looks or more, got {looks_in_flight} of {seen:?}"
        );
        assert!(
            seen.first()
                .is_some_and(|state| IN_FLIGHT_STATES.contains(&state.as_str())),
            "case {case:?}: the first look a client takes finds the run in flight, got {seen:?}"
        );
        // ... and the lifecycle only ever moves one way: once a look finds the run at rest,
        // every later look finds it there too.
        let rested_at = seen
            .iter()
            .position(|state| TERMINAL_STATES.contains(&state.as_str()))
            .unwrap_or_else(|| panic!("case {case:?}: the run must come to rest, got {seen:?}"));
        assert!(
            seen[rested_at..]
                .iter()
                .all(|state| state == &seen[rested_at]),
            "case {case:?}: a run at rest stays in the state it rested in, got {seen:?}"
        );
    }
}
