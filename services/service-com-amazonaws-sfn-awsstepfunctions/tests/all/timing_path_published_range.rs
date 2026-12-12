// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a TIMING `*Path` member whose resolved figure is out of
//! RANGE reports, driven over this service's own wire protocol (`awsJson1_0`, `POST /`
//! with `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! RULE: a `*Path` member that holds a whole number of seconds publishes a range for it —
//! 0 to `MAX_WINDOW_SECONDS`, the maximum the Amazon States Language publishes for a
//! window of seconds — so a path that resolves a whole number OUTSIDE that range fails the
//! execution with `States.Runtime` before anything is scheduled, and the cause states that
//! range beside the figure that was read; a figure the member's integer cannot be read
//! from at all is the PARSE failure of the member instead, and one at either end of the
//! range is used as the bound it is.
//!
//! The rows differ along what the rule generalises over: WHICH member the definition wrote
//! (`TimeoutSecondsPath`, `HeartbeatSecondsPath`, a `Wait`'s `SecondsPath`), WHICH end of
//! the range the figure broke (one past the maximum, and below the lowest), and the kind of
//! value that is no figure at all.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`,
//! `describe_execution`, `string`) is the one `state_machine_lifecycle` builds, the history
//! reader is `execution_history`'s and the activity helpers are `activity_tasks`';
//! `tests/all/main.rs` picks every suite of this target up, so each is reached through
//! `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::{
    MAX_WINDOW_SECONDS, RUNTIME_ERROR,
};

use crate::activity_tasks::{claimed, create_activity};
use crate::execution_history::history;
use crate::state_machine_lifecycle::{
    create_machine, describe_execution, settled_execution, start_execution, string, Emulator,
};

/// The state every row's definition names, which is what the cause names.
const STATE: &str = "Bounded";

/// The reference path every row writes in the member under test.
const REFERENCE: &str = "$.window";

/// What a cause states for a figure a `*Path` member resolved and the range it publishes
/// does not admit: the member, the two ends of that range, and the figure.
fn out_of_range(member: &str, figure: &str) -> String {
    format!(
        "The value referenced by {member} must be an integer between 0 and {MAX_WINDOW_SECONDS} \
         but was {figure}"
    )
}

/// What a cause states for a value the member's whole number could not be read from at
/// all: the member, the path as the definition wrote it, and the value it selected.
fn not_a_long(member: &str, figure: &str) -> String {
    format!("The {member} parameter cannot be parsed as a long value: {REFERENCE} == {figure}")
}

/// The diagnosis `diagnosis` as the state `state`, entered at the event `entered`, reports
/// it: the ONE wrapper every failure the interpreter raises while executing a state is
/// reported under.
fn executing_state(state: &str, entered: i64, diagnosis: &str) -> String {
    format!(
        "An error occurred while executing the state '{state}' (entered at the event id \
         #{entered}). {diagnosis}"
    )
}

/// The id of the one event `events` holds the entry of `name` at.
fn entered_at(events: &[Value], case: &str, name: &str) -> i64 {
    let entries: Vec<i64> = events
        .iter()
        .filter(|event| {
            event
                .get("stateEnteredEventDetails")
                .and_then(|details| details.get("name"))
                .and_then(Value::as_str)
                == Some(name)
        })
        .filter_map(|event| event.get("id").and_then(Value::as_i64))
        .collect();
    assert_eq!(
        entries.len(),
        1,
        "case {case:?}: expected {name} to be entered once, got {entries:?}"
    );
    entries[0]
}

/// One row: the state under test, the figure its path resolves, and the cause the failure
/// must state.
struct Row {
    case: &'static str,
    /// The members the `Task` or `Wait` state carries beside its own kind.
    members: Value,
    /// Whether the state is the `Task` state that would schedule an activity task, which
    /// is what makes the refusal one that happens BEFORE anything is scheduled.
    activity: bool,
    /// The figure the reference path resolves, as the input's own JSON.
    figure: String,
    diagnosis: String,
}

fn rows() -> Vec<Row> {
    // One past the maximum the language publishes, and one below the lowest figure the
    // range admits: the two ends of the published range, read off the one constant.
    let past_the_maximum = (MAX_WINDOW_SECONDS + 1).to_string();
    vec![
        Row {
            case: "TimeoutSecondsPath resolving one past the published maximum",
            members: json!({ "TimeoutSecondsPath": REFERENCE }),
            activity: true,
            figure: past_the_maximum.clone(),
            diagnosis: out_of_range("TimeoutSecondsPath", &past_the_maximum),
        },
        Row {
            case: "HeartbeatSecondsPath resolving one past the published maximum",
            members: json!({ "HeartbeatSecondsPath": REFERENCE, "TimeoutSeconds": 120 }),
            activity: true,
            figure: past_the_maximum.clone(),
            diagnosis: out_of_range("HeartbeatSecondsPath", &past_the_maximum),
        },
        Row {
            case: "TimeoutSecondsPath resolving below the lowest figure the range admits",
            members: json!({ "TimeoutSecondsPath": REFERENCE }),
            activity: true,
            figure: "-1".to_string(),
            diagnosis: out_of_range("TimeoutSecondsPath", "-1"),
        },
        Row {
            // The parse failure stays its own: a value the member's integer cannot be read
            // from at all names the path and the value, and states no range.
            case: "TimeoutSecondsPath resolving to the figure written as a string",
            members: json!({ "TimeoutSecondsPath": REFERENCE }),
            activity: true,
            figure: format!("\"{past_the_maximum}\""),
            diagnosis: not_a_long("TimeoutSecondsPath", &format!("\"{past_the_maximum}\"")),
        },
        Row {
            // The same rule for the other member the language gives a published range of
            // whole seconds: a `Wait` state's own span.
            case: "a Wait state's SecondsPath resolving one past the published maximum",
            members: json!({ "SecondsPath": REFERENCE }),
            activity: false,
            figure: past_the_maximum.clone(),
            diagnosis: out_of_range("SecondsPath", &past_the_maximum),
        },
    ]
}

/// The definition one row runs: its one state, carrying the row's own members.
fn definition(row: &Row, activity_arn: &str) -> String {
    let mut state = match row.activity {
        true => json!({ "Type": "Task", "Resource": activity_arn, "End": true }),
        false => json!({ "Type": "Wait", "End": true }),
    };
    let members = state.as_object_mut().expect("the state is an object");
    for (member, value) in row.members.as_object().expect("the members are an object") {
        members.insert(member.clone(), value.clone());
    }
    json!({ "StartAt": STATE, "States": { STATE: state } }).to_string()
}

/// A timing `*Path` whose path resolves a whole number outside the range the language
/// publishes for the member fails the execution with that range stated, and a value the
/// member could not be read from at all keeps the parse failure of its own.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_timing_path_outside_the_published_range_states_that_range() {
    let emulator = Emulator::new();
    let activity = create_activity(&emulator, "out-of-range").await;
    let rows = rows();
    // Every row's execution is started before any is read: each settles on the clock the
    // service owes it, so the rows settle together rather than one after another.
    let mut started = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("out-of-range-{index}"),
            &definition(row, &activity),
        )
        .await;
        let input = format!(r#"{{"window":{}}}"#, row.figure);
        started.push(start_execution(&emulator, &machine, "only", &input).await);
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
        let expected = executing_state(STATE, entered_at(&events, case, STATE), &row.diagnosis);
        let cause = string(&described, "cause");
        assert_eq!(
            cause, expected,
            "case {case:?}: expected the cause {expected:?}, got {cause:?}"
        );
        // Nothing was scheduled for a state that could not read its own bound: the
        // refusal happens before the work is handed over.
        let scheduled: Vec<&str> = events
            .iter()
            .filter_map(|event| event.get("type").and_then(Value::as_str))
            .filter(|kind| kind.starts_with("Activity"))
            .collect();
        assert!(
            scheduled.is_empty(),
            "case {case:?}: expected nothing to be scheduled, got {scheduled:?}"
        );
    }
}

/// At the published MAXIMUM itself the figure is a bound and not a refusal: the task is
/// scheduled with it, and the execution waits for the worker that is handed it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_timing_path_at_the_published_maximum_bounds_the_task() {
    let emulator = Emulator::new();
    let case = "TimeoutSecondsPath resolving to the published maximum";
    let activity = create_activity(&emulator, "at-the-maximum").await;
    let row = Row {
        case,
        members: json!({ "TimeoutSecondsPath": REFERENCE }),
        activity: true,
        figure: MAX_WINDOW_SECONDS.to_string(),
        diagnosis: String::new(),
    };
    let machine = create_machine(&emulator, "at-the-maximum", &definition(&row, &activity)).await;
    let input = format!(r#"{{"window":{MAX_WINDOW_SECONDS}}}"#);
    let execution = start_execution(&emulator, &machine, "only", &input).await;

    // The task really was handed out, which is what says the bound was taken as one.
    let (_token, handed) = claimed(&emulator, case, &activity, None).await;
    assert_eq!(
        handed,
        json!({ "window": MAX_WINDOW_SECONDS }),
        "case {case:?}: expected the state's effective input on the task, got {handed:?}"
    );
    let described = describe_execution(&emulator, &execution).await;
    assert_eq!(
        described.get("status").and_then(Value::as_str),
        Some("RUNNING"),
        "case {case:?}: expected the execution to wait at the task, got {described:?}"
    );
    let events = history(&emulator, &execution, json!({})).await;
    let bound = events
        .iter()
        .find_map(|event| event.get("activityScheduledEventDetails"))
        .and_then(|details| details.get("timeoutInSeconds"))
        .and_then(Value::as_i64);
    assert_eq!(
        bound,
        i64::try_from(MAX_WINDOW_SECONDS).ok(),
        "case {case:?}: expected the task scheduled with the resolved bound, got {events:?}"
    );
}
