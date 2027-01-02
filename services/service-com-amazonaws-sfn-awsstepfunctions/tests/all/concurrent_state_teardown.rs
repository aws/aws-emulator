// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a CONCURRENT state does with the units it has in flight,
//! driven over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! The rules under test:
//!
//! 1. the iterations of an inline `Map` run CONCURRENTLY, so every iteration the state's
//!    concurrency admits reaches its own first state whatever the others are waiting at;
//! 2. a `Parallel` branch whose retriers are SPENT fails the state with the error the
//!    work reported, so the execution reaches a terminal status rather than waiting for a
//!    branch that has nothing left to try;
//! 3. `StopExecution` records the execution as ABORTED and writes no EXIT event for a
//!    state that was still in flight: a state a stop caught mid-flight did not complete,
//!    so nothing in the history says it did.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `describe_execution`,
//! `settled_execution`) is the one `state_machine_lifecycle` builds, the history reader is
//! `execution_history`'s and the activity helpers are `activity_tasks`'; `tests/all/main.rs`
//! picks this file up, so each is reached through `crate::<suite>`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::activity_tasks::{claimed, create_activity};
use crate::execution_history::history;
use crate::state_machine_lifecycle::{
    create_machine, describe_execution, settled_execution, start_execution, Emulator,
};

/// How often a wait looks again, and how long it waits at all.
///
/// The wait is for the CONDITION — the events the history holds, the status the execution
/// reports — so the deadline is generous and a host that gets there quickly spends none of
/// it: nothing here measures how fast the host runs.
const POLL: Duration = Duration::from_millis(25);
/// See [`POLL`].
const DEADLINE: Duration = Duration::from_secs(60);

/// The `type` of each event of a history, in the order the service answered them.
fn types(events: &[Value]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| event.get("type").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// The history of `execution_arn` once it holds at least `count` events of `kind`, looked
/// for again until it does or [`DEADLINE`] passes.
async fn history_holding(
    emulator: &Emulator,
    case: &str,
    execution_arn: &str,
    kind: &str,
    count: usize,
) -> Vec<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let recorded = types(&history(emulator, execution_arn, json!({})).await);
        if recorded.iter().filter(|event| *event == kind).count() >= count {
            return recorded;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {count} {kind} event(s), got {recorded:?}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// A `Wait` far longer than this test runs, so an execution that got past one is one
/// whose span nothing waited out.
const LONG_WAIT_SECONDS: u64 = 3_600;

// ---------------------------------------------------------------------------
// 1. The iterations of an inline `Map` run concurrently
// ---------------------------------------------------------------------------

/// Every iteration an inline `Map` admits at once reaches its own first state: two
/// iterations whose first state is a long `Wait` produce two `WaitStateEntered` events.
///
/// The rows differ along the number of items the state fans out over and along the
/// concurrency it declares (the default — "no limit" — and a limit wider than the item
/// count), because the rule is about the iterations the state admits rather than about one
/// item count.
#[tokio::test]
async fn every_iteration_an_inline_map_admits_reaches_its_own_first_state() {
    let emulator = Emulator::new();

    // (case, the items, the `MaxConcurrency` the state declares)
    let rows: Vec<(&str, Value, Option<i64>)> = vec![
        ("two items under the default concurrency", json!([1, 2]), None),
        ("three items under the default concurrency", json!([1, 2, 3]), None),
        ("two items under a wider limit", json!([1, 2]), Some(5)),
    ];

    for (index, (case, items, concurrency)) in rows.into_iter().enumerate() {
        let count = items.as_array().expect("the items are an array").len();
        let mut map = json!({
            "Type": "Map",
            "ItemsPath": "$.items",
            "ItemProcessor": {
                "StartAt": "Hold",
                "States": {
                    "Hold": { "Type": "Wait", "Seconds": LONG_WAIT_SECONDS, "Next": "Done" },
                    "Done": { "Type": "Pass", "End": true },
                },
            },
            "End": true,
        });
        if let Some(limit) = concurrency {
            map.as_object_mut()
                .expect("the state is an object")
                .insert("MaxConcurrency".to_string(), json!(limit));
        }
        let definition = json!({
            "StartAt": "Fan",
            "States": { "Fan": map },
        });
        let name = format!("inline-map-concurrency-{index}");
        let machine = create_machine(&emulator, &name, &definition.to_string()).await;
        let execution = start_execution(
            &emulator,
            &machine,
            "only",
            &json!({ "items": items }).to_string(),
        )
        .await;
        let recorded =
            history_holding(&emulator, case, &execution, "WaitStateEntered", count).await;
        assert_eq!(
            recorded
                .iter()
                .filter(|event| *event == "MapIterationStarted")
                .count(),
            count,
            "case {case:?}: expected one started iteration per item, got {recorded:?}"
        );
        // And none of them got PAST its wait: the span is far ahead of this test.
        assert!(
            !recorded.iter().any(|event| event == "WaitStateExited"),
            "case {case:?}: expected every iteration to be waiting, got {recorded:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// 2. A branch whose retriers are spent fails the execution
// ---------------------------------------------------------------------------

/// A `Parallel` branch whose `Task` has a spent retrier fails the EXECUTION with the
/// error the worker reported, after exactly as many attempts as the retrier allows.
///
/// The rows differ along the attempts the retrier allows (one rerun and two), along the
/// branch the failing task sits in, along what the SIBLING branch is doing while the
/// attempts are answered (finished, waiting at work of its own, held at a span of its own,
/// and retrying a task of the SAME activity), and along the error handling the definition
/// carries around the failing task (none, a catcher on the task, a catcher on the
/// `Parallel`) — because the rule is about the retrier running out rather than about one
/// shape of state.
#[tokio::test]
async fn a_branch_whose_retrier_is_spent_fails_the_execution() {
    let emulator = Emulator::new();

    /// What the branch BESIDE the failing one is doing while the attempts are answered.
    #[derive(Clone, Copy, PartialEq)]
    enum Sibling {
        /// There is no sibling: the `Parallel` declares the one branch.
        None,
        /// It finished at once.
        Done,
        /// It is waiting at an activity task of its own that no worker answers.
        Waiting,
        /// It is held at a `Wait` state far longer than this test runs.
        Held,
        /// It is retrying a task of the SAME activity, so the worker is handed the two
        /// branches' tasks in turn.
        SameActivity,
    }

    /// Where the definition declares a catcher for the failure the spent retrier lets
    /// through, which decides what the execution then reaches.
    #[derive(Clone, Copy, PartialEq)]
    enum Caught {
        /// Nowhere: the failure is the execution's.
        Nowhere,
        /// On the failing `Task` state itself.
        OnTheTask,
        /// On the `Parallel` state around it.
        OnTheParallel,
    }

    // (case, the attempts the retrier allows, the index the failing branch sits at, what
    // the sibling branch is doing, where a catcher stands)
    let rows: &[(&str, i64, usize, Sibling, Caught)] = &[
        ("one rerun, the first branch", 1, 0, Sibling::Done, Caught::Nowhere),
        ("one rerun, the second branch", 1, 1, Sibling::Done, Caught::Nowhere),
        ("two reruns, the first branch", 2, 0, Sibling::Done, Caught::Nowhere),
        (
            "one rerun beside a branch still waiting",
            1,
            0,
            Sibling::Waiting,
            Caught::Nowhere,
        ),
        (
            "one rerun beside a branch held at a span",
            1,
            0,
            Sibling::Held,
            Caught::Nowhere,
        ),
        (
            "one rerun, the second branch, beside one held at a span",
            1,
            1,
            Sibling::Held,
            Caught::Nowhere,
        ),
        (
            "one rerun in the only branch the state declares",
            1,
            0,
            Sibling::None,
            Caught::Nowhere,
        ),
        (
            "one rerun beside a branch retrying the same activity",
            1,
            0,
            Sibling::SameActivity,
            Caught::Nowhere,
        ),
        (
            "one rerun the task's own catcher answers for",
            1,
            0,
            Sibling::Done,
            Caught::OnTheTask,
        ),
        (
            "one rerun the parallel's own catcher answers for",
            1,
            0,
            Sibling::Done,
            Caught::OnTheParallel,
        ),
    ];

    for (index, (case, attempts, at, sibling, caught)) in rows.iter().enumerate() {
        let name = format!("branch-retry-{index}");
        let activity = create_activity(&emulator, &name).await;
        let mut failing = json!({
            "StartAt": "Work",
            "States": {
                "Work": {
                    "Type": "Task",
                    "Resource": activity,
                    "Retry": [{
                        "ErrorEquals": ["States.TaskFailed"],
                        "MaxAttempts": attempts,
                        "IntervalSeconds": 1,
                    }],
                    "End": true,
                },
            },
        });
        if *caught == Caught::OnTheTask {
            failing["States"]["Work"]
                .as_object_mut()
                .expect("the state is an object")
                .insert(
                    "Catch".to_string(),
                    json!([{ "ErrorEquals": ["States.ALL"], "Next": "Caught" }]),
                );
            failing["States"]
                .as_object_mut()
                .expect("the states are an object")
                .insert("Caught".to_string(), json!({ "Type": "Pass", "End": true }));
        }
        // The sibling: a branch that finishes at once, one waiting at an activity task of
        // its OWN that no worker ever answers, one held at a span of its own, and one
        // retrying a task of the same activity as the failing branch.
        let quiet = match sibling {
            Sibling::None | Sibling::Done => json!({
                "StartAt": "Quiet",
                "States": { "Quiet": { "Type": "Pass", "End": true } },
            }),
            Sibling::Waiting => {
                let other = create_activity(&emulator, &format!("{name}-sibling")).await;
                json!({
                    "StartAt": "Quiet",
                    "States": {
                        "Quiet": { "Type": "Task", "Resource": other, "End": true },
                    },
                })
            }
            Sibling::Held => json!({
                "StartAt": "Quiet",
                "States": {
                    "Quiet": {
                        "Type": "Wait",
                        "Seconds": LONG_WAIT_SECONDS,
                        "Next": "Later",
                    },
                    "Later": { "Type": "Pass", "End": true },
                },
            }),
            Sibling::SameActivity => json!({
                "StartAt": "Quiet",
                "States": {
                    "Quiet": {
                        "Type": "Task",
                        "Resource": activity,
                        "Retry": [{
                            "ErrorEquals": ["States.TaskFailed"],
                            "MaxAttempts": attempts,
                            "IntervalSeconds": 1,
                        }],
                        "End": true,
                    },
                },
            }),
        };
        let branches = match (sibling, at) {
            (Sibling::None, _) => json!([failing]),
            (_, 0) => json!([failing, quiet]),
            _ => json!([quiet, failing]),
        };
        let mut parallel = json!({ "Type": "Parallel", "Branches": branches, "End": true });
        let mut states = json!({});
        if *caught == Caught::OnTheParallel {
            parallel
                .as_object_mut()
                .expect("the state is an object")
                .insert(
                    "Catch".to_string(),
                    json!([{ "ErrorEquals": ["States.ALL"], "Next": "Caught" }]),
                );
            states
                .as_object_mut()
                .expect("the states are an object")
                .insert("Caught".to_string(), json!({ "Type": "Pass", "End": true }));
        }
        states
            .as_object_mut()
            .expect("the states are an object")
            .insert("Split".to_string(), parallel);
        let definition = json!({ "StartAt": "Split", "States": states });
        let machine = create_machine(&emulator, &name, &definition.to_string()).await;
        let execution = start_execution(&emulator, &machine, "only", "{}").await;
        // Each attempt is answered with the worker's own failure: the attempts the
        // retrier allows, plus the first one it is spent on — for each branch that is
        // answering on this activity.
        let answering = match sibling {
            Sibling::SameActivity => 2,
            _ => 1,
        };
        for attempt in 0..(answering * (*attempts + 1)) {
            let (token, _) = claimed(&emulator, case, &activity, None).await;
            emulator
                .ok(
                    "SendTaskFailure",
                    &json!({
                        "taskToken": token,
                        "error": "WorkerSaidNo",
                        "cause": format!("attempt {attempt}"),
                    }),
                )
                .await;
        }
        let described = settled_execution(&emulator, case, &execution).await;
        // What the spent retrier then reaches: the EXECUTION's own failure, under the error
        // the worker reported, where no catcher answers for it — and the catcher's own
        // `Next`, where one does. Either way the run reaches a terminal status rather than
        // waiting for a branch that has nothing left to try.
        let reached = (
            described.get("status").and_then(Value::as_str),
            described.get("error").and_then(Value::as_str),
        );
        match caught {
            Caught::Nowhere => assert_eq!(
                reached,
                (Some("FAILED"), Some("WorkerSaidNo")),
                "case {case:?}: expected the spent retrier to fail the execution with the \
                 worker's own error, got {described:?}"
            ),
            _ => assert_eq!(
                reached,
                (Some("SUCCEEDED"), None),
                "case {case:?}: expected the catcher to carry the execution on, got \
                 {described:?}"
            ),
        }
    }
}

// ---------------------------------------------------------------------------
// 3. A stop writes no exit event for a state it caught in flight
// ---------------------------------------------------------------------------

/// `StopExecution` while concurrent units are in flight ends the history at
/// `ExecutionAborted`: no state the stop caught mid-flight records an exit or a success
/// event, because none of them completed.
///
/// The rows differ along the concurrent state the units belong to (a `Parallel`'s
/// branches and an inline `Map`'s iterations), because the rule is about work in flight
/// rather than about one state type.
#[tokio::test]
async fn a_stop_writes_no_exit_event_for_a_state_it_caught_in_flight() {
    let emulator = Emulator::new();
    // Each branch of one `Parallel` declares state names of its own: a definition that
    // repeats a name across branches is refused when it is created.
    let waiting = |suffix: &str| {
        json!({
            "StartAt": format!("Hold{suffix}"),
            "States": {
                format!("Hold{suffix}"): {
                    "Type": "Wait",
                    "Seconds": LONG_WAIT_SECONDS,
                    "Next": format!("Done{suffix}"),
                },
                format!("Done{suffix}"): { "Type": "Pass", "End": true },
            },
        })
    };

    // (case, the definition, the input, how many units reach the wait)
    let rows: Vec<(&str, Value, &str, usize)> = vec![
        (
            "two branches of a Parallel",
            json!({
                "StartAt": "Split",
                "States": {
                    "Split": {
                        "Type": "Parallel",
                        "Branches": [waiting("Left"), waiting("Right")],
                        "End": true,
                    },
                },
            }),
            "{}",
            2,
        ),
        (
            "two iterations of an inline Map",
            json!({
                "StartAt": "Fan",
                "States": {
                    "Fan": {
                        "Type": "Map",
                        "ItemsPath": "$.items",
                        "ItemProcessor": waiting("Item"),
                        "End": true,
                    },
                },
            }),
            r#"{"items":[1,2]}"#,
            2,
        ),
    ];

    for (index, (case, definition, input, units)) in rows.into_iter().enumerate() {
        let name = format!("stopped-in-flight-{index}");
        let machine = create_machine(&emulator, &name, &definition.to_string()).await;
        let execution = start_execution(&emulator, &machine, "only", input).await;
        history_holding(&emulator, case, &execution, "WaitStateEntered", units).await;
        emulator
            .ok("StopExecution", &json!({ "executionArn": execution }))
            .await;
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("ABORTED"),
            "case {case:?}: expected the stop to abort the execution, got {described:?}"
        );
        let recorded = types(&history(&emulator, &execution, json!({})).await);
        assert_eq!(
            recorded.last().map(String::as_str),
            Some("ExecutionAborted"),
            "case {case:?}: expected the history to end at ExecutionAborted, got {recorded:?}"
        );
        assert!(
            !recorded
                .iter()
                .any(|event| event.ends_with("StateExited") || event.ends_with("Succeeded")),
            "case {case:?}: expected no exit event for a state the stop caught in flight, got \
             {recorded:?}"
        );
    }
}

/// And a state the stop did NOT catch in flight keeps the exit event it really wrote:
/// what the rule above withholds is an exit for work that did not finish, not every exit.
#[tokio::test]
async fn a_stop_keeps_the_exit_event_of_a_state_that_completed() {
    let emulator = Emulator::new();
    let definition = json!({
        "StartAt": "First",
        "States": {
            "First": { "Type": "Pass", "Result": { "ok": true }, "Next": "Hold" },
            "Hold": { "Type": "Wait", "Seconds": LONG_WAIT_SECONDS, "Next": "Done" },
            "Done": { "Type": "Pass", "End": true },
        },
    });
    let case = "a Pass state that completed before the stop";
    let machine = create_machine(&emulator, "stopped-after-a-pass", &definition.to_string()).await;
    let execution = start_execution(&emulator, &machine, "only", "{}").await;
    history_holding(&emulator, case, &execution, "WaitStateEntered", 1).await;
    emulator
        .ok("StopExecution", &json!({ "executionArn": execution }))
        .await;
    let described = describe_execution(&emulator, &execution).await;
    assert!(
        described.get("status").and_then(Value::as_str).is_some(),
        "case {case:?}: expected the stopped execution to be reported, got {described:?}"
    );
    let recorded = types(&history(&emulator, &execution, json!({})).await);
    assert!(
        recorded.contains(&"PassStateExited".to_string())
            && !recorded.contains(&"WaitStateExited".to_string()),
        "case {case:?}: expected the completed state's exit and none for the wait, got \
         {recorded:?}"
    );
}
