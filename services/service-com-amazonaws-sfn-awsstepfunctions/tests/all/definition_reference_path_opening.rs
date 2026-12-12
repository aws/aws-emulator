// SPDX-License-Identifier: CC0-1.0

//! What a definition may write after the ROOT MARKER of a RAW REFERENCE PATH — the
//! member a state, and each of its catchers, PLACES its result through — judged where
//! the definition is submitted.
//!
//! RULE: a reference path selects the single node of the state's data a value is placed
//! at, so the only things that may follow the `$` it opens with are the two ways the
//! Amazon States Language steps into a value — a `.` naming a member and a `[` opening a
//! subscript — or nothing at all, which is the root itself. Text that writes anything
//! else after the marker is the NAME it reads as (the shorthand `$myvar` names a
//! variable, and `$$` the context object) rather than a step into the data, so it names
//! no node any execution could place a value at: the definition is a defect of the
//! language's schema, reported `FAIL` by `ValidateStateMachineDefinition` with the schema
//! code, the fixed sentence such a value is worded with and the JSON path of the field
//! that carries it, and refused `InvalidDefinition` (HTTP 400) by `CreateStateMachine`
//! with that same subject. The sentence quotes none of the submitted value.
//!
//! The rows span what the rule generalises over: the FORM the text after the marker takes
//! (a variable's name, a name with a member step after it, a name beginning with an
//! underscore, the marker doubled, the context object read through it) and WHERE the
//! member sits (a state's own, a `Catch` catcher's, a state nested in a `Map`'s item
//! processor). The controls are what such a member MAY carry — the root itself, a member
//! of the data, a bracketed member, a deeper path, and `null`, which is how the language
//! discards the result — and the read-path family, which the rule leaves alone: a member
//! the language RESOLVES a path at may name a variable, so the shorthand is served there.
//!
//! Driven end to end over this service's own wire protocol through the production router.
//! The harness (`Emulator`, `error_code`, `string`, `ROLE_ARN`) is the one
//! `state_machine_lifecycle` builds and the validation readers are
//! `definition_validation`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::{
    NOT_A_REFERENCE_PATH_MESSAGE, SCHEMA_VALIDATION_FAILED,
};
use service_com_amazonaws_sfn_awsstepfunctions::state::{
    INVALID_STATE_MACHINE_DEFINITION, VALIDATION_RESULT_FAIL, VALIDATION_RESULT_OK,
};

use crate::definition_validation::{diagnostics, result_of, validate};
use crate::state_machine_lifecycle::{error_code, string, Emulator, ROLE_ARN};

/// The whole sentence such a value earns: that the value is no reference path, and then
/// the reading's own diagnosis of what was written after the marker.
///
/// The diagnosis is RECORDED text, stated here as the service words it rather than read
/// off the implementation, which is what makes this an assertion about the wording.
fn sentence() -> String {
    format!("{NOT_A_REFERENCE_PATH_MESSAGE}: Initial '$' must be followed by '.' or '['")
}

/// The whole message `CreateStateMachine` refuses such a definition with: the service's
/// envelope over the one subject the broken schema earns, at `location`.
fn refusal(location: &str) -> String {
    format!(
        "{INVALID_STATE_MACHINE_DEFINITION}: '{SCHEMA_VALIDATION_FAILED}: {} at {location}'",
        sentence()
    )
}

/// What `CreateStateMachine` answers for `definition`: the status, the error code and the
/// message.
async fn created(emulator: &Emulator, name: &str, definition: &Value) -> (u16, String, String) {
    let (status, answered) = emulator
        .call(
            "CreateStateMachine",
            &json!({
                "name": name,
                "definition": definition.to_string(),
                "roleArn": ROLE_ARN,
            }),
        )
        .await;
    let message = match status {
        200 => String::new(),
        _ => string(&answered, "message"),
    };
    (status, error_code(&answered), message)
}

/// Every reported diagnostic as the quadruple this suite states: severity, code, location
/// and message.
fn reported(body: &Value) -> Vec<(String, String, String, String)> {
    diagnostics(body)
        .iter()
        .map(|found| {
            (
                string(found, "severity"),
                string(found, "code"),
                string(found, "location"),
                string(found, "message"),
            )
        })
        .collect()
}

/// A definition whose state `Place` carries `member` holding `written`, reached from a
/// state that ASSIGNS the variables a row's text may name — so a value naming one is no
/// undefined read and the only problem the definition carries is the one under test.
fn placing(member: &str, written: Value) -> Value {
    json!({
        "StartAt": "Keep",
        "States": {
            "Keep": {
                "Type": "Pass",
                "Assign": { "myvar": { "id": 1 }, "_tmp": 2, "result": 3 },
                "Next": "Place",
            },
            "Place": {
                "Type": "Pass",
                "Result": 1,
                member: written,
                "End": true,
            },
        },
    })
}

/// Every FORM text after the marker takes that steps nowhere into the data.
///
/// Source: the language's own definition of a Reference Path, whose segments are a `.`
/// naming a member and a `[` opening a subscript, and of the two things an initial `$`
/// otherwise reads as — the shorthand a variable is read by and the `$$` of the context
/// object. The variables such a row names are assigned by the state before it
/// ([`placing`]), so each row is one problem.
fn openings_that_step_nowhere() -> Vec<(&'static str, Value)> {
    vec![
        ("the shorthand a variable is read by", json!("$myvar")),
        ("a variable's name with a member step after it", json!("$myvar.id")),
        ("a name beginning with an underscore", json!("$_tmp")),
        ("the root marker doubled", json!("$$")),
        ("the context object read through the marker", json!("$$.Execution.Id")),
        ("a name the data could never carry a step into", json!("$result")),
    ]
}

/// A `ResultPath` whose marker is followed by something that steps nowhere breaks the
/// schema, whatever form that text takes: the validation fails with that one subject at
/// the field, and the create refuses the same definition with it.
#[tokio::test]
async fn a_result_path_whose_marker_steps_nowhere_breaks_the_schema() {
    let emulator = Emulator::new();
    let location = "/States/Place/ResultPath";
    for (index, (case, written)) in openings_that_step_nowhere().into_iter().enumerate() {
        let definition = placing("ResultPath", written);
        let validated = validate(
            &emulator,
            case,
            &json!({ "definition": definition.to_string() }),
        )
        .await;
        assert_eq!(
            result_of(&validated),
            VALIDATION_RESULT_FAIL,
            "case {case:?}: expected {VALIDATION_RESULT_FAIL}, got {validated:?}"
        );
        let expected = vec![(
            "ERROR".to_string(),
            SCHEMA_VALIDATION_FAILED.to_string(),
            location.to_string(),
            sentence(),
        )];
        assert_eq!(
            reported(&validated),
            expected,
            "case {case:?}: expected exactly {expected:?}, got {:?}",
            reported(&validated)
        );

        let (status, code, message) =
            created(&emulator, &format!("steps-nowhere-{index}"), &definition).await;
        let refused = refusal(location);
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidDefinition"),
            "case {case:?}: expected 400 InvalidDefinition, got {status} {code} with {message:?}"
        );
        assert_eq!(
            message, refused,
            "case {case:?}: expected the message {refused:?}, got {message:?}"
        );
    }
}

/// WHERE the member sits is the only part of the subject that varies: the same text is
/// reported at the place the field was written at, wherever in the document that is.
#[tokio::test]
async fn the_place_of_the_field_is_the_only_variable_part() {
    // (case, the definition, the place the subject must be placed at)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a state's own ResultPath",
            placing("ResultPath", json!("$myvar")),
            "/States/Place/ResultPath",
        ),
        (
            "a Catch catcher's own ResultPath",
            json!({
                "StartAt": "Work",
                "States": {
                    "Work": {
                        "Type": "Task",
                        "Resource": "arn:aws:states:::aws-sdk:s3:listBuckets",
                        "Catch": [{
                            "ErrorEquals": ["States.ALL"],
                            "ResultPath": "$caught",
                            "Next": "Done",
                        }],
                        "End": true,
                    },
                    "Done": { "Type": "Succeed" },
                },
            }),
            "/States/Work/Catch[0]/ResultPath",
        ),
        (
            "a state of a Map's item processor",
            json!({
                "StartAt": "Each",
                "States": {
                    "Each": {
                        "Type": "Map",
                        "ItemProcessor": {
                            "StartAt": "Item",
                            "States": {
                                "Item": {
                                    "Type": "Pass",
                                    "Result": 1,
                                    "ResultPath": "$item",
                                    "End": true,
                                },
                            },
                        },
                        "End": true,
                    },
                },
            }),
            "/States/Each/ItemProcessor/States/Item/ResultPath",
        ),
    ];

    let emulator = Emulator::new();
    for (case, definition, location) in rows {
        let validated = validate(
            &emulator,
            case,
            &json!({ "definition": definition.to_string() }),
        )
        .await;
        assert_eq!(
            result_of(&validated),
            VALIDATION_RESULT_FAIL,
            "case {case:?}: expected {VALIDATION_RESULT_FAIL}, got {validated:?}"
        );
        let subject = (
            "ERROR".to_string(),
            SCHEMA_VALIDATION_FAILED.to_string(),
            location.to_string(),
            sentence(),
        );
        assert!(
            reported(&validated).contains(&subject),
            "case {case:?}: expected {subject:?} among the diagnostics, got {:?}",
            reported(&validated)
        );
    }
}

/// The control: a value such a member MAY carry is served, and so is the shorthand at a
/// member the language RESOLVES a path at — the rule is about what follows the marker of
/// a path a value is PLACED through, and about nothing else.
///
/// The rows differ along the form of the value (the root itself, a member of the data, a
/// bracketed member, a deeper path with a subscript, `null`, which discards the result)
/// and along the member it is written at (the placement member, and the read-path family's
/// `InputPath` and `OutputPath`, where a variable's name is a value the language resolves).
#[tokio::test]
async fn a_value_the_member_may_carry_is_served() {
    // (case, the member, the value)
    let rows: Vec<(&str, &str, Value)> = vec![
        ("the root itself", "ResultPath", json!("$")),
        ("a member of the state's data", "ResultPath", json!("$.placed")),
        ("a bracketed member", "ResultPath", json!("$['placed']")),
        ("a deeper path with a subscript", "ResultPath", json!("$.placed[0].at")),
        ("null, which discards the result", "ResultPath", json!(null)),
        ("the shorthand at a member that reads a path", "InputPath", json!("$myvar.id")),
        ("the shorthand at the other read path", "OutputPath", json!("$myvar")),
        ("the context object at a member that reads a path", "InputPath", json!("$$.Execution.Id")),
    ];

    let emulator = Emulator::new();
    for (index, (case, member, written)) in rows.iter().enumerate() {
        let definition = placing(member, written.clone());
        let validated = validate(
            &emulator,
            case,
            &json!({ "definition": definition.to_string() }),
        )
        .await;
        assert_eq!(
            (result_of(&validated), diagnostics(&validated).len()),
            (VALIDATION_RESULT_OK, 0),
            "case {case:?} at {member}: expected a clean verification, got {validated:?}"
        );
        let (status, code, message) =
            created(&emulator, &format!("placed-{index}"), &definition).await;
        assert_eq!(
            status, 200,
            "case {case:?} at {member}: expected the definition to be served, got {status} \
             {code} with {message:?}"
        );
    }
}
