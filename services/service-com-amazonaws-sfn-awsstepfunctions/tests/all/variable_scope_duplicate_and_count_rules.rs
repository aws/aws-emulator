// SPDX-License-Identifier: CC0-1.0

//! The two rules the VARIABLES one state assigns are judged by where the definition is
//! submitted, driven end to end over this service's own wire protocol (`awsJson1_0`,
//! `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! router.
//!
//! The rules under test:
//!
//! 1. a state machine NESTED in a state — a `Map` state's processor, a `Parallel`
//!    state's branch — assigns in a scope of its own, so a name it assigns that a scope
//!    around it assigns too stands for two different variables: the definition is
//!    refused where it is submitted (`DUPLICATE_VARIABLE_NAME`) instead of being created
//!    with both. The diagnostic is located at the `Assign` KEY that collided, so a block
//!    of several assignments says which one of them did. The chain of scopes a name is
//!    looked for in stops where inheritance
//!    does, so a processor whose items are child workflow executions — which begin with
//!    no variables at all — may assign any name, and two scopes neither of which
//!    encloses the other (two branches of one `Parallel`) may each assign the same name;
//! 2. one block of assignments declares at most `MAX_ASSIGNED_VARIABLES` variables, and
//!    a block past that bound is reported under the service's own code for the quota
//!    (`VARIABLE_COUNT_LIMIT_EXCEEDED`), at the block that carries it, stating the state
//!    it was written in and how many variables it assigned.
//!
//! Both rules hold at every position the language declares assignments at — a state's
//! own `Assign`, a `Catch` catcher's and a `Choice` rule's — and at every depth a
//! definition nests state machines to, which is what the tables below span; and what
//! `ValidateStateMachineDefinition` reports `FAIL` for is what `CreateStateMachine`
//! refuses, which each table checks for one of its rows.
//!
//! The harness (`Emulator`, `error_code`, `string`, `ROLE_ARN`) is the one
//! `state_machine_lifecycle` builds and the validation readers are
//! `definition_validation`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`.

use serde_json::{json, Map, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::{
    duplicate_variable_name_message, variable_count_limit_message, DUPLICATE_VARIABLE_NAME,
    MAX_ASSIGNED_VARIABLES, VARIABLE_COUNT_LIMIT_EXCEEDED,
};
use service_com_amazonaws_sfn_awsstepfunctions::state::{
    VALIDATION_RESULT_FAIL, VALIDATION_RESULT_OK,
};

use crate::definition_validation::{diagnostics, result_of, validate};
use crate::state_machine_lifecycle::{error_code, string, Emulator, ROLE_ARN};

/// One diagnostic, read as the triple the tables state: its code, its location and its
/// message.
fn triples(body: &Value) -> Vec<(String, String, String)> {
    diagnostics(body)
        .iter()
        .map(|found| {
            let member = |name: &str| {
                found
                    .get(name)
                    .and_then(Value::as_str)
                    .unwrap_or("<absent>")
                    .to_string()
            };
            (member("code"), member("location"), member("message"))
        })
        .collect()
}

/// A definition whose `States` map is `states`, starting at `start`.
fn machine(start: &str, states: Value) -> Value {
    json!({ "StartAt": start, "States": states })
}

/// A state that assigns `assign` and hands over to `next`.
fn assigning(assign: Value, next: &str) -> Value {
    json!({ "Type": "Pass", "Assign": assign, "Next": next })
}

/// A block of assignments of `count` variables, each a literal: `v0` … `v<count-1>`.
fn variables(count: usize) -> Value {
    let mut block = Map::new();
    for index in 0..count {
        block.insert(format!("v{index}"), json!(index));
    }
    Value::Object(block)
}

/// What `CreateStateMachine` answers for `definition`: the status, the error code and
/// the message.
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

// ---------------------------------------------------------------------------
// Rule 1: one name, two scopes
// ---------------------------------------------------------------------------

/// A name a nested state machine assigns that a scope around it assigns too is refused at
/// the KEY that assigns it a second time, wherever that block sits — and a name no
/// enclosing scope holds is not.
#[tokio::test]
async fn a_name_two_scopes_assign_is_refused_at_the_nested_block() {
    let emulator = Emulator::new();

    // The rows differ along the member that declares the nested machine (`Branches`, an
    // `ItemProcessor`, an `Iterator`), along the mode the processor runs its items in
    // (which is what decides whether anything is inherited at all), along the POSITION
    // of the block that assigns the name a second time (a state's own, a catcher's, a
    // `Choice` rule's), along the DEPTH the second block sits at, and along whether the
    // two scopes are nested at all.
    let rows: Vec<(&str, Value, Option<String>)> = vec![
        (
            "a Parallel branch's state reassigning what the state before it assigned",
            machine(
                "Seed",
                json!({
                    "Seed": assigning(json!({ "total": 1 }), "P"),
                    "P": {
                        "Type": "Parallel",
                        "Branches": [machine("Inner", json!({
                            "Inner": { "Type": "Pass", "Assign": { "total": 2 }, "End": true },
                        }))],
                        "End": true,
                    },
                }),
            ),
            Some("/States/P/Branches[0]/States/Inner/Assign/total".to_string()),
        ),
        (
            "an inline Map processor's state reassigning what the Map state assigns",
            machine(
                "M",
                json!({
                    "M": {
                        "Type": "Map",
                        "Assign": { "total": 1 },
                        "ItemProcessor": {
                            "ProcessorConfig": { "Mode": "INLINE" },
                            "StartAt": "Inner",
                            "States": {
                                "Inner": { "Type": "Pass", "Assign": { "total": 2 }, "End": true },
                            },
                        },
                        "End": true,
                    },
                }),
            ),
            Some("/States/M/ItemProcessor/States/Inner/Assign/total".to_string()),
        ),
        (
            // Each item of a DISTRIBUTED processor "starts a child workflow execution",
            // which begins with no variables, so nothing it assigns can collide with the
            // scope around it.
            "a distributed Map processor's state assigning what the Map state assigns",
            machine(
                "M",
                json!({
                    "M": {
                        "Type": "Map",
                        "Assign": { "total": 1 },
                        "ItemProcessor": {
                            "ProcessorConfig": { "Mode": "DISTRIBUTED", "ExecutionType": "STANDARD" },
                            "StartAt": "Inner",
                            "States": {
                                "Inner": { "Type": "Pass", "Assign": { "total": 2 }, "End": true },
                            },
                        },
                        "End": true,
                    },
                }),
            ),
            None,
        ),
        (
            "a catcher's block inside a branch reassigning an outer name",
            machine(
                "Seed",
                json!({
                    "Seed": assigning(json!({ "total": 1 }), "P"),
                    "P": {
                        "Type": "Parallel",
                        "Branches": [machine("T", json!({
                            "T": {
                                "Type": "Task",
                                "Resource": "arn:aws:states:::aws-sdk:sts:getCallerIdentity",
                                "Catch": [{
                                    "ErrorEquals": ["States.ALL"],
                                    "Assign": { "total": 2 },
                                    "Next": "Done",
                                }],
                                "End": true,
                            },
                            "Done": { "Type": "Succeed" },
                        }))],
                        "End": true,
                    },
                }),
            ),
            Some("/States/P/Branches[0]/States/T/Catch[0]/Assign/total".to_string()),
        ),
        (
            "a Choice rule's block inside an Iterator reassigning an outer name",
            machine(
                "Seed",
                json!({
                    "Seed": assigning(json!({ "total": 1 }), "M"),
                    "M": {
                        "Type": "Map",
                        "Iterator": machine("Route", json!({
                            "Route": {
                                "Type": "Choice",
                                "Choices": [{
                                    "Variable": "$.n",
                                    "NumericGreaterThan": 0,
                                    "Assign": { "total": 2 },
                                    "Next": "Done",
                                }],
                                "Default": "Done",
                            },
                            "Done": { "Type": "Succeed" },
                        })),
                        "End": true,
                    },
                }),
            ),
            Some("/States/M/Iterator/States/Route/Choices[0]/Assign/total".to_string()),
        ),
        (
            "a branch nested two levels deep reassigning the outermost name",
            machine(
                "Seed",
                json!({
                    "Seed": assigning(json!({ "total": 1 }), "P"),
                    "P": {
                        "Type": "Parallel",
                        "Branches": [machine("M", json!({
                            "M": {
                                "Type": "Map",
                                "ItemProcessor": machine("Deep", json!({
                                    "Deep": {
                                        "Type": "Pass",
                                        "Assign": { "total": 3 },
                                        "End": true,
                                    },
                                })),
                                "End": true,
                            },
                        }))],
                        "End": true,
                    },
                }),
            ),
            Some(
                "/States/P/Branches[0]/States/M/ItemProcessor/States/Deep/Assign/total"
                    .to_string(),
            ),
        ),
        (
            // Two scopes neither of which encloses the other: each branch's variable is
            // its own, so one name in both is two variables nothing can confuse.
            "two branches of one Parallel each assigning the same name",
            machine(
                "P",
                json!({
                    "P": {
                        "Type": "Parallel",
                        "Branches": [
                            machine("First", json!({
                                "First": { "Type": "Pass", "Assign": { "total": 1 }, "End": true },
                            })),
                            machine("Second", json!({
                                "Second": { "Type": "Pass", "Assign": { "total": 2 }, "End": true },
                            })),
                        ],
                        "End": true,
                    },
                }),
            ),
            None,
        ),
        (
            // Within ONE scope a name is one variable, assigned again by the state that
            // runs later: that is what an assignment is for.
            "two states of one state machine assigning the same name",
            machine(
                "Seed",
                json!({
                    "Seed": assigning(json!({ "total": 1 }), "Again"),
                    "Again": { "Type": "Pass", "Assign": { "total": 2 }, "End": true },
                }),
            ),
            None,
        ),
        (
            "a nested branch assigning a name no scope around it assigns",
            machine(
                "Seed",
                json!({
                    "Seed": assigning(json!({ "total": 1 }), "P"),
                    "P": {
                        "Type": "Parallel",
                        "Branches": [machine("Inner", json!({
                            "Inner": { "Type": "Pass", "Assign": { "subtotal": 2 }, "End": true },
                        }))],
                        "End": true,
                    },
                }),
            ),
            None,
        ),
    ];

    for (case, definition, refused_at) in rows {
        let body = validate(
            &emulator,
            case,
            &json!({ "definition": definition.to_string() }),
        )
        .await;
        let found = triples(&body);
        match &refused_at {
            Some(location) => {
                assert_eq!(
                    found,
                    vec![(
                        DUPLICATE_VARIABLE_NAME.to_string(),
                        location.clone(),
                        duplicate_variable_name_message("total"),
                    )],
                    "case {case:?}: expected the one duplicate-name diagnostic at {location}, got \
                     {found:?}"
                );
                assert_eq!(
                    result_of(&body),
                    VALIDATION_RESULT_FAIL,
                    "case {case:?}: a definition carrying that error FAILS, got {body:?}"
                );
            }
            None => {
                assert_eq!(
                    found,
                    Vec::new(),
                    "case {case:?}: expected no diagnostic at all, got {found:?}"
                );
                assert_eq!(
                    result_of(&body),
                    VALIDATION_RESULT_OK,
                    "case {case:?}: expected OK, got {body:?}"
                );
            }
        }
    }
}

/// What the validation reports `FAIL` for, `CreateStateMachine` refuses: the refusal
/// states the diagnostic's own code, detail and location, and no state machine is left
/// behind.
#[tokio::test]
async fn a_duplicate_variable_name_is_refused_at_create() {
    let emulator = Emulator::new();

    let definition = machine(
        "Seed",
        json!({
            "Seed": assigning(json!({ "total": 1 }), "P"),
            "P": {
                "Type": "Parallel",
                "Branches": [machine("Inner", json!({
                    "Inner": { "Type": "Pass", "Assign": { "total": 2 }, "End": true },
                }))],
                "End": true,
            },
        }),
    );

    let (status, code, message) = created(&emulator, "duplicate-variable-name", &definition).await;
    assert_eq!(
        (status, code.as_str()),
        (400, "InvalidDefinition"),
        "expected 400 InvalidDefinition, got {status} {code} with message {message:?}"
    );
    let stated = format!(
        "{DUPLICATE_VARIABLE_NAME}: {} at /States/P/Branches[0]/States/Inner/Assign/total",
        duplicate_variable_name_message("total")
    );
    assert!(
        message.contains(&stated),
        "expected the refusal to state {stated:?}, got {message:?}"
    );

    // The same definition with the inner assignment renamed is created, so the refusal
    // is about the one name and not about the nesting.
    let served = machine(
        "Seed",
        json!({
            "Seed": assigning(json!({ "total": 1 }), "P"),
            "P": {
                "Type": "Parallel",
                "Branches": [machine("Inner", json!({
                    "Inner": { "Type": "Pass", "Assign": { "subtotal": 2 }, "End": true },
                }))],
                "End": true,
            },
        }),
    );
    let (status, code, message) = created(&emulator, "distinct-variable-names", &served).await;
    assert_eq!(
        status, 200,
        "expected the definition assigning two names to be created, got {status} {code} with \
         message {message:?}"
    );
}

// ---------------------------------------------------------------------------
// Rule 2: how many variables one block assigns
// ---------------------------------------------------------------------------

/// One row of the table below: what makes it different, the definition, and — for a row
/// the bound refuses — the location of the block, the state the diagnostic names and the
/// count it states.
type CountRow = (&'static str, Value, Option<(String, &'static str, usize)>);

/// A block of assignments is admitted up to the count one state may assign and reported
/// one past it, at the block that carries it, wherever that block sits.
#[tokio::test]
async fn a_block_past_the_variable_count_is_reported_at_that_block() {
    let emulator = Emulator::new();

    // The rows differ along the COUNT the block declares (far below the bound, exactly
    // on it, one past it, far past it) and along the POSITION of the block (a state's
    // own, a catcher's, a `Choice` rule's, one inside a nested state machine). A row the
    // bound refuses carries the location of the block, the STATE the diagnostic names and
    // the count it states.
    let rows: Vec<CountRow> = vec![
        (
            "a state's own block well inside the bound",
            machine(
                "S",
                json!({ "S": { "Type": "Pass", "Assign": variables(1), "End": true } }),
            ),
            None,
        ),
        (
            "a state's own block exactly on the bound",
            machine(
                "S",
                json!({
                    "S": {
                        "Type": "Pass",
                        "Assign": variables(MAX_ASSIGNED_VARIABLES),
                        "End": true,
                    },
                }),
            ),
            None,
        ),
        (
            "a state's own block one past the bound",
            machine(
                "S",
                json!({
                    "S": {
                        "Type": "Pass",
                        "Assign": variables(MAX_ASSIGNED_VARIABLES + 1),
                        "End": true,
                    },
                }),
            ),
            Some((
                "/States/S/Assign".to_string(),
                "S",
                MAX_ASSIGNED_VARIABLES + 1,
            )),
        ),
        (
            "a state's own block far past the bound",
            machine(
                "S",
                json!({
                    "S": {
                        "Type": "Pass",
                        "Assign": variables(MAX_ASSIGNED_VARIABLES * 2),
                        "End": true,
                    },
                }),
            ),
            Some((
                "/States/S/Assign".to_string(),
                "S",
                MAX_ASSIGNED_VARIABLES * 2,
            )),
        ),
        (
            "a catcher's block one past the bound",
            machine(
                "T",
                json!({
                    "T": {
                        "Type": "Task",
                        "Resource": "arn:aws:states:::aws-sdk:sts:getCallerIdentity",
                        "Catch": [{
                            "ErrorEquals": ["States.ALL"],
                            "Assign": variables(MAX_ASSIGNED_VARIABLES + 1),
                            "Next": "Done",
                        }],
                        "End": true,
                    },
                    "Done": { "Type": "Succeed" },
                }),
            ),
            Some((
                "/States/T/Catch[0]/Assign".to_string(),
                "T",
                MAX_ASSIGNED_VARIABLES + 1,
            )),
        ),
        (
            "a Choice rule's block one past the bound",
            machine(
                "Route",
                json!({
                    "Route": {
                        "Type": "Choice",
                        "Choices": [{
                            "Variable": "$.n",
                            "NumericGreaterThan": 0,
                            "Assign": variables(MAX_ASSIGNED_VARIABLES + 1),
                            "Next": "Done",
                        }],
                        "Default": "Done",
                    },
                    "Done": { "Type": "Succeed" },
                }),
            ),
            Some((
                "/States/Route/Choices[0]/Assign".to_string(),
                "Route",
                MAX_ASSIGNED_VARIABLES + 1,
            )),
        ),
        (
            "a block inside a Map processor one past the bound",
            machine(
                "M",
                json!({
                    "M": {
                        "Type": "Map",
                        "ItemProcessor": machine("Inner", json!({
                            "Inner": {
                                "Type": "Pass",
                                "Assign": variables(MAX_ASSIGNED_VARIABLES + 1),
                                "End": true,
                            },
                        })),
                        "End": true,
                    },
                }),
            ),
            Some((
                "/States/M/ItemProcessor/States/Inner/Assign".to_string(),
                "Inner",
                MAX_ASSIGNED_VARIABLES + 1,
            )),
        ),
    ];

    for (case, definition, reported_at) in rows {
        let body = validate(
            &emulator,
            case,
            &json!({ "definition": definition.to_string() }),
        )
        .await;
        let found = triples(&body);
        match &reported_at {
            Some((location, state, count)) => {
                assert_eq!(
                    found,
                    vec![(
                        VARIABLE_COUNT_LIMIT_EXCEEDED.to_string(),
                        location.clone(),
                        variable_count_limit_message(state, *count),
                    )],
                    "case {case:?}: expected the one variable-count diagnostic at {location}, got \
                     {found:?}"
                );
                assert_eq!(
                    result_of(&body),
                    VALIDATION_RESULT_FAIL,
                    "case {case:?}: a definition carrying that error FAILS, got {body:?}"
                );
            }
            None => {
                assert_eq!(
                    found,
                    Vec::new(),
                    "case {case:?}: expected no diagnostic at all, got {found:?}"
                );
                assert_eq!(
                    result_of(&body),
                    VALIDATION_RESULT_OK,
                    "case {case:?}: expected OK, got {body:?}"
                );
            }
        }
    }
}

/// The same bound at `CreateStateMachine`: a definition whose block sits on it is
/// created, and one block past it is refused with the diagnostic's own code.
#[tokio::test]
async fn the_variable_count_bound_decides_a_create() {
    let emulator = Emulator::new();

    let definition = |count: usize| {
        machine(
            "S",
            json!({ "S": { "Type": "Pass", "Assign": variables(count), "End": true } }),
        )
    };

    let (status, code, message) = created(
        &emulator,
        "variables-on-the-bound",
        &definition(MAX_ASSIGNED_VARIABLES),
    )
    .await;
    assert_eq!(
        status, 200,
        "a block of exactly {MAX_ASSIGNED_VARIABLES} variables is created, got {status} {code} \
         with message {message:?}"
    );

    let (status, code, message) = created(
        &emulator,
        "variables-past-the-bound",
        &definition(MAX_ASSIGNED_VARIABLES + 1),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "InvalidDefinition"),
        "a block one past the bound is refused, got {status} {code} with message {message:?}"
    );
    let stated = format!(
        "{VARIABLE_COUNT_LIMIT_EXCEEDED}: {} at /States/S/Assign",
        variable_count_limit_message("S", MAX_ASSIGNED_VARIABLES + 1)
    );
    assert!(
        message.contains(&stated),
        "expected the refusal to state {stated:?}, got {message:?}"
    );
}
