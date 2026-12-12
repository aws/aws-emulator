// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the TEARDOWN of a `Parallel` state nested inside a `Parallel`
//! branch, driven over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! RULE: every concurrent unit a failing sibling stops is torn down wherever it sits, so a
//! state the failure caught IN FLIGHT records the aborted event `HistoryEventType` models
//! for its kind — once, and whether its entry was recorded by this call or by an earlier
//! one — and is never reported as LEFT.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `describe_execution`,
//! `string`) is the one `state_machine_lifecycle` builds, the history reader is
//! `execution_history`'s and the activity helpers are `activity_tasks`'; `tests/all/main.rs`
//! picks every suite of this target up, so each is reached through `crate::<suite>`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::activity_tasks::{claimed, create_activity};
use crate::execution_history::history;
use crate::state_machine_lifecycle::{
    create_machine, describe_execution, start_execution, string, Emulator,
};

/// How long a poll waits for the outcome the clock owes before giving up.
///
/// Generous: what the loop waits for is the CONDITION, so no case turns on how fast this
/// host runs.
const PATIENCE: Duration = Duration::from_secs(90);

/// How long one poll pauses between two looks.
const POLL_PAUSE: Duration = Duration::from_millis(25);

/// The error the worker of the failing branch reports, which the outer `Parallel`'s own
/// `Catch` names.
const REPORTED_ERROR: &str = "WorkerSaysNo";

/// The cause that worker reports beside it.
const REPORTED_CAUSE: &str = "the ledger did not balance";

/// The events this suite reads off a history, as `HistoryEventType` models them
/// (`smithy_query(query="shape",shape="HistoryEventType")`).
const PARALLEL_STATE_ABORTED: &str = "ParallelStateAborted";
const PARALLEL_STATE_FAILED: &str = "ParallelStateFailed";
const PARALLEL_STATE_SUCCEEDED: &str = "ParallelStateSucceeded";
const PARALLEL_STATE_ENTERED: &str = "ParallelStateEntered";
const TASK_STATE_ABORTED: &str = "TaskStateAborted";
const TASK_STATE_EXITED: &str = "TaskStateExited";
const ACTIVITY_SUCCEEDED: &str = "ActivitySucceeded";

/// One branch whose single `Task` state waits for `activity`, named `state`.
fn activity_branch(state: &str, activity: &str) -> Value {
    json!({
        "StartAt": state,
        "States": { state: { "Type": "Task", "Resource": activity, "End": true } },
    })
}

/// The definition under test: an outer `Parallel` whose first branch hands work to one
/// activity's worker and whose second branch is a `Parallel` of its own handing work to
/// another, with a `Catch` on the outer state naming the error the first worker reports.
///
/// `nested` says whether the second branch's `Task` sits inside that extra `Parallel`
/// level or directly in the branch, which is what the rule generalises over.
fn definition(first: &str, second: &str, nested: bool) -> String {
    let holding = match nested {
        true => json!({
            "StartAt": "Books",
            "States": {
                "Books": {
                    "Type": "Parallel",
                    "Branches": [activity_branch("Reconcile", second)],
                    "End": true,
                }
            },
        }),
        false => activity_branch("Reconcile", second),
    };
    json!({
        "StartAt": "Close",
        "States": {
            "Close": {
                "Type": "Parallel",
                "Branches": [activity_branch("Audit", first), holding],
                "Catch": [{ "ErrorEquals": [REPORTED_ERROR], "Next": "Recovered" }],
                "End": true,
            },
            "Recovered": { "Type": "Pass", "End": true },
        },
    })
    .to_string()
}

/// Describe `execution` until it reports `status`, and answer what it then said.
async fn reported_as(emulator: &Emulator, case: &str, execution: &str, status: &str) -> Value {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let described = describe_execution(emulator, execution).await;
        if described.get("status").and_then(Value::as_str) == Some(status) {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {execution} to report {status}, got {described:?}"
        );
        ::tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// The types of the events an execution's history holds, in the order their ids run.
fn event_types(events: &[Value]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| event.get("type").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// How many events of `types` are of the type `kind`.
fn count(types: &[String], kind: &str) -> usize {
    types.iter().filter(|seen| *seen == kind).count()
}

/// The names of the states `events` reports as ENTERED, in order.
fn entered(events: &[Value]) -> Vec<String> {
    details_names(events, "stateEnteredEventDetails")
}

/// The names of the states `events` reports as LEFT, in order.
fn exited(events: &[Value]) -> Vec<String> {
    details_names(events, "stateExitedEventDetails")
}

/// The `name` each event's `member` details carry, in order.
fn details_names(events: &[Value], member: &str) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| {
            event
                .get(member)
                .and_then(|details| details.get("name"))
                .and_then(Value::as_str)
        })
        .map(str::to_string)
        .collect()
}

/// A worker's failure in one branch aborts the concurrent work of its sibling wherever it
/// sits: the `Parallel` nested inside that sibling branch is reported aborted once and
/// never left, both `Task` states in flight are aborted, and the outer `Parallel`'s own
/// `Catch` takes the execution on.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_branch_failure_aborts_the_parallel_nested_in_its_sibling() {
    let emulator = Emulator::new();
    // The cases differ along whether the sibling branch's task sits inside a `Parallel`
    // of its own: the teardown is the same rule at either depth, and only the nested case
    // has a `Parallel` to report aborted.
    for (index, nested) in [true, false].into_iter().enumerate() {
        let case = match nested {
            true => "the sibling branch's task sits inside a nested Parallel",
            false => "the sibling branch's task sits in the branch itself",
        };
        let first = create_activity(&emulator, &format!("audit-{index}")).await;
        let second = create_activity(&emulator, &format!("reconcile-{index}")).await;
        let machine = create_machine(
            &emulator,
            &format!("nested-abort-{index}"),
            &definition(&first, &second, nested),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", "{}").await;

        // Both tasks really are handed out: the one in the branch itself and the one
        // below the extra `Parallel` level.
        let (failing, _input) = claimed(&emulator, case, &first, None).await;
        let (_held, _held_input) = claimed(&emulator, case, &second, None).await;
        emulator
            .ok(
                "SendTaskFailure",
                &json!({
                    "taskToken": failing,
                    "error": REPORTED_ERROR,
                    "cause": REPORTED_CAUSE,
                }),
            )
            .await;

        let ended = reported_as(&emulator, case, &execution, "SUCCEEDED").await;
        let output: Value = serde_json::from_str(&string(&ended, "output"))
            .unwrap_or_else(|why| panic!("case {case:?}: expected JSON output, got {why}"));
        assert_eq!(
            output,
            json!({ "Error": REPORTED_ERROR, "Cause": REPORTED_CAUSE }),
            "case {case:?}: expected the catcher's error output, got {output:?}"
        );

        let events = history(&emulator, &execution, json!({})).await;
        let types = event_types(&events);
        let aborted_parallels = match nested {
            true => 1,
            false => 0,
        };
        assert_eq!(
            (
                count(&types, PARALLEL_STATE_ABORTED),
                count(&types, PARALLEL_STATE_FAILED),
                count(&types, PARALLEL_STATE_SUCCEEDED),
            ),
            (aborted_parallels, 1, 0),
            "case {case:?}: expected {aborted_parallels} aborted and one failed Parallel, got \
             {types:?}"
        );
        assert_eq!(
            (
                count(&types, TASK_STATE_ABORTED),
                count(&types, TASK_STATE_EXITED),
                count(&types, ACTIVITY_SUCCEEDED),
            ),
            (2, 0, 0),
            "case {case:?}: expected both Task states aborted and neither left, got {types:?}"
        );
        let entered = entered(&events);
        let exited = exited(&events);
        assert_eq!(
            count(&types, PARALLEL_STATE_ENTERED),
            1 + aborted_parallels,
            "case {case:?}: expected each Parallel entered once, got {types:?}"
        );
        if nested {
            assert!(
                entered.iter().any(|name| name == "Books") && !exited.iter().any(|name| name == "Books"),
                "case {case:?}: expected the nested Parallel entered and never left, entered \
                 {entered:?} and left {exited:?}"
            );
        }
        assert!(
            exited.iter().any(|name| name == "Close"),
            "case {case:?}: expected the caught outer Parallel to be left, left {exited:?}"
        );
    }
}
