// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ENTRY a state records when its own INPUT-SIDE data flow
//! fails, driven over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! RULE: a state is ENTERED first and its `InputPath` is applied afterwards — "the string
//! that contains the JSON input data for the state" is the document the state was handed —
//! so when that path selects nothing the history of the failing execution holds the
//! `<Type>StateEntered` event of that state, carrying its name, and the id the cause names
//! is that event's; the failure is `States.Runtime`, which no catcher answers for, so no
//! handler and no `Next` state is entered after it.
//!
//! The rows differ along what the rule generalises over: the KIND of state whose
//! `InputPath` fails (`Pass`, `Wait`, `Choice`, `Task`, `Parallel`, `Map` — each of which
//! `HistoryEventType` models its own `<Type>StateEntered` for) and HOW DEEP it sits (the
//! top level of the definition, and inside a `Parallel` branch behind a `Choice`).
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`,
//! `string`) is the one `state_machine_lifecycle` builds, the history reader is
//! `execution_history`'s and the activity helpers are `activity_tasks`';
//! `tests/all/main.rs` picks every suite of this target up, so each is reached through
//! `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::RUNTIME_ERROR;
use service_com_amazonaws_sfn_awsstepfunctions::state::STATE_ENTERED_SUFFIX;

use crate::activity_tasks::create_activity;
use crate::execution_history::history;
use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, string, Emulator,
};

/// The reference path every row writes in the failing state's `InputPath`, and the input
/// every row runs over — which carries no value at that path.
const SELECTS_NOTHING: &str = "$.order";
const INPUT: &str = r#"{"item":{"sku":"x"}}"#;

/// The name of the state whose `InputPath` fails in every row, so one reader finds it in
/// each history.
const FAILING: &str = "Pick";

/// The state a catcher of the enclosing `Parallel` would carry the execution on at, the
/// state the failing state's own `Next` names, and the state the enclosing `Parallel`'s
/// `Next` names: none of the three is entered, because `States.Runtime` is answered by no
/// catcher.
const HANDLER: &str = "Handler";
const ONWARD: &str = "Onward";
const AFTER: &str = "Done";

/// One row: the kind of state whose `InputPath` selects nothing, the definition it runs in,
/// and whether that definition nests it inside a `Parallel` branch.
struct Row {
    case: &'static str,
    /// The state's `Type`, which is what the entry event's own type is built from.
    state_type: &'static str,
    definition: String,
}

/// The failing state itself: a state of `state_type` carrying the `InputPath` that selects
/// nothing, plus whatever other members that kind needs to be executed at all.
///
/// Every kind transitions to [`ONWARD`] rather than ending its state list, which is what
/// makes that state one the failure must be shown NOT to reach.
fn failing_state(state_type: &str, activity_arn: &str) -> Value {
    let passes = json!({ "Variable": "$.item", "IsPresent": true, "Next": ONWARD });
    let mut state = match state_type {
        "Pass" => json!({ "Type": "Pass", "Next": ONWARD }),
        "Wait" => json!({ "Type": "Wait", "Seconds": 0, "Next": ONWARD }),
        "Choice" => json!({ "Type": "Choice", "Choices": [passes], "Default": ONWARD }),
        "Task" => json!({ "Type": "Task", "Resource": activity_arn, "Next": ONWARD }),
        "Parallel" => json!({
            "Type": "Parallel",
            "Branches": [{ "StartAt": "Inner", "States": { "Inner": { "Type": "Pass", "End": true } } }],
            "Next": ONWARD,
        }),
        // `Map` is the kind left: the list above is this suite's own.
        _ => json!({
            "Type": "Map",
            "Items": [1],
            "ItemProcessor": {
                "StartAt": "Each",
                "States": { "Each": { "Type": "Pass", "End": true } },
            },
            "Next": ONWARD,
        }),
    };
    let members = state.as_object_mut().expect("the state is an object");
    members.insert("InputPath".to_string(), json!(SELECTS_NOTHING));
    state
}

/// The definition for a row whose failing state sits at the TOP LEVEL, with the state a
/// `Next` would reach declared beside it.
fn top_level(state_type: &str, activity_arn: &str) -> String {
    json!({
        "StartAt": FAILING,
        "States": {
            FAILING: failing_state(state_type, activity_arn),
            ONWARD: { "Type": "Pass", "End": true },
        },
    })
    .to_string()
}

/// The definition for the row whose failing state sits inside a `Parallel` BRANCH, behind a
/// `Choice` the branch passes through first — with catchers on the `Parallel` naming the
/// error the failure carries and the wildcard, neither of which answers for it.
fn in_a_parallel_branch(state_type: &str, activity_arn: &str) -> String {
    json!({
        "StartAt": "Fanout",
        "States": {
            "Fanout": {
                "Type": "Parallel",
                "Branches": [{
                    "StartAt": "Gate",
                    "States": {
                        "Gate": {
                            "Type": "Choice",
                            "Choices": [{
                                "Variable": "$.item",
                                "IsPresent": true,
                                "Next": FAILING,
                            }],
                            "Default": FAILING,
                        },
                        FAILING: failing_state(state_type, activity_arn),
                        ONWARD: { "Type": "Pass", "End": true },
                    },
                }],
                "Catch": [
                    { "ErrorEquals": [RUNTIME_ERROR], "Next": HANDLER },
                    { "ErrorEquals": ["States.ALL"], "Next": HANDLER },
                ],
                "Next": AFTER,
            },
            HANDLER: { "Type": "Pass", "End": true },
            AFTER: { "Type": "Pass", "End": true },
        },
    })
    .to_string()
}

fn rows(activity_arn: &str) -> Vec<Row> {
    let mut rows: Vec<Row> = ["Pass", "Wait", "Choice", "Task", "Parallel", "Map"]
        .into_iter()
        .map(|state_type| Row {
            case: state_type,
            state_type,
            definition: top_level(state_type, activity_arn),
        })
        .collect();
    rows.push(Row {
        case: "a Pass inside a Parallel branch, behind a Choice",
        state_type: "Pass",
        definition: in_a_parallel_branch("Pass", activity_arn),
    });
    rows
}

/// The names of the states `events` reports as ENTERED, in the order their ids run.
fn entered(events: &[Value]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| {
            event
                .get("stateEnteredEventDetails")
                .and_then(|details| details.get("name"))
                .and_then(Value::as_str)
        })
        .map(str::to_string)
        .collect()
}

/// The one event `events` holds the entry of `name` at: its id and its type.
fn entry_of(events: &[Value], case: &str, name: &str) -> (i64, String) {
    let entries: Vec<(i64, String)> = events
        .iter()
        .filter(|event| {
            event
                .get("stateEnteredEventDetails")
                .and_then(|details| details.get("name"))
                .and_then(Value::as_str)
                == Some(name)
        })
        .map(|event| {
            (
                event
                    .get("id")
                    .and_then(Value::as_i64)
                    .unwrap_or_else(|| panic!("case {case:?}: expected an id on {event:?}")),
                event
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect();
    assert_eq!(
        entries.len(),
        1,
        "case {case:?}: expected {name} entered once, got {entries:?} in {:?}",
        entered(events)
    );
    entries[0].clone()
}

/// A state whose `InputPath` selects nothing is recorded as ENTERED — by the event its own
/// kind records — and the cause names that entry.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_state_whose_input_path_fails_is_recorded_as_entered() {
    let emulator = Emulator::new();
    let activity = create_activity(&emulator, "input-path-entry").await;
    let rows = rows(&activity);
    // Every row's execution is started before any is read: each settles on the clock the
    // service owes it, so the rows settle together rather than one after another.
    let mut started = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("input-path-entry-{index}"),
            &row.definition,
        )
        .await;
        started.push(start_execution(&emulator, &machine, "only", INPUT).await);
    }

    for (row, execution) in rows.iter().zip(started) {
        let case = row.case;
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("error").and_then(Value::as_str),
            ),
            (Some("FAILED"), Some(RUNTIME_ERROR)),
            "case {case:?}: expected FAILED with {RUNTIME_ERROR}, got {described:?}"
        );
        let events = history(&emulator, &execution, json!({})).await;
        let (entered_id, entry_type) = entry_of(&events, case, FAILING);
        // The entry is the one event `HistoryEventType` models for a state of this kind.
        let expected_type = format!("{}{STATE_ENTERED_SUFFIX}", row.state_type);
        assert_eq!(
            entry_type, expected_type,
            "case {case:?}: expected the entry of {FAILING} to be a {expected_type}, got \
             {entry_type:?}"
        );
        // And the cause the execution reports names that very event, so the failure can be
        // followed back to the state that raised it.
        let cause = string(&described, "cause");
        let names = format!("(entered at the event id #{entered_id})");
        assert!(
            cause.contains(&names) && cause.contains(FAILING),
            "case {case:?}: expected the cause to name {FAILING} entered at #{entered_id}, got \
             {cause:?}"
        );
        // Nothing after it was entered: `States.Runtime` is answered by no catcher, so
        // neither the handler a catcher names nor the state after the enclosing one runs.
        let entered = entered(&events);
        assert_eq!(
            entered.last().map(String::as_str),
            Some(FAILING),
            "case {case:?}: expected {FAILING} to be the last state entered, got {entered:?}"
        );
        for never in [HANDLER, ONWARD, AFTER] {
            assert!(
                !entered.iter().any(|name| name == never),
                "case {case:?}: expected {never} never to be entered, got {entered:?}"
            );
        }
    }
}
