// SPDX-License-Identifier: CC0-1.0

//! WHAT a validation diagnostic says, judged where the definition is submitted.
//!
//! The rules under test, each over a table whose rows differ along what the rule
//! generalises over rather than along the one definition that exposed it:
//!
//! 1. a value the Amazon States Language reads as an embedded JSONata expression is
//!    stated by the condition it broke: text that carries the marks an expression is
//!    delimited by without being one whole expression is stated as the FORM such a
//!    string takes, and a plain string at a member whose only string form is such an
//!    expression as the member permitting only those. Both sentences are fixed text, so
//!    neither quotes the submitted value back at the caller;
//! 2. a name assigned in a scope a surrounding scope already assigns is stated with the
//!    NAME, and located at the Assign KEY that collided rather than at the block;
//! 3. a block assigning more variables than one state may is stated with the STATE and
//!    the COUNT the definition submitted;
//! 4. a field the language RESOLVES a path at, naming a variable nothing in scope
//!    assigns, is stated with the variable's name — without the sigil a read spells it
//!    with — and with the FIELD that referenced it, located at the object that carries
//!    that field.
//!
//! Each rule is read through `ValidateStateMachineDefinition`'s own `diagnostics[]` and,
//! for one row of each, through the `InvalidDefinition` refusal `CreateStateMachine`
//! answers for the same definition, which cannot disagree because one walk answers both.
//!
//! Driven end to end over this service's own wire protocol through the production
//! router. The harness (`Emulator`, `error_code`, `string`, `ROLE_ARN`) is the one
//! `state_machine_lifecycle` builds and the validation readers are
//! `definition_validation`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`.

use serde_json::{json, Map, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::{
    duplicate_variable_name_message, undefined_variable_message, variable_count_limit_message,
    DUPLICATE_VARIABLE_NAME, JSONATA_STRING_ONLY_MESSAGE, MALFORMED_JSONATA_STRING_MESSAGE,
    MAX_ASSIGNED_VARIABLES, SCHEMA_VALIDATION_FAILED, UNDEFINED_VARIABLE,
    VARIABLE_COUNT_LIMIT_EXCEEDED,
};
use service_com_amazonaws_sfn_awsstepfunctions::state::{
    INVALID_STATE_MACHINE_DEFINITION, VALIDATION_RESULT_FAIL,
};

use crate::definition_validation::{diagnostics, result_of, validate};
use crate::state_machine_lifecycle::{error_code, string, Emulator, ROLE_ARN};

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

/// One subject of an `InvalidDefinition` refusal: the code, the sentence and the place.
fn subject(code: &str, detail: &str, location: &str) -> String {
    format!("{code}: {detail} at {location}")
}

/// Every reported diagnostic as the quadruple these tables state: severity, code,
/// location and message.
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

/// A JSONata definition whose single state `name` is `state`.
fn jsonata_state(name: &str, state: Value) -> Value {
    json!({
        "QueryLanguage": "JSONata",
        "StartAt": name,
        "States": { name: state },
    })
}

/// A JSONata `Choice` definition whose one rule tests `condition`.
fn jsonata_choice(condition: Value) -> Value {
    json!({
        "QueryLanguage": "JSONata",
        "StartAt": "Route",
        "States": {
            "Route": {
                "Type": "Choice",
                "Choices": [{ "Condition": condition, "Next": "A" }],
                "Default": "A",
            },
            "A": { "Type": "Pass", "End": true },
        },
    })
}

// ---------------------------------------------------------------------------
// Rule 1: the two conditions a JSONata string can break
// ---------------------------------------------------------------------------

/// A string the language reads as an embedded expression is stated by the condition it
/// broke, and by neither the other condition's sentence nor its own text.
///
/// The rows differ along the member (a `Fail` state's `Error` and `Cause`, a `Choice`
/// rule's `Condition`, a state's `Output`, a `Task`'s `Arguments`, a `Map`'s `Items`, a
/// member of a nested document), along HOW the value fails to be one expression (opened
/// and never closed, closed without being opened, text outside the marks, two pairs in
/// one value, no marks at all) and so along which of the two sentences states it.
#[tokio::test]
async fn a_jsonata_string_is_stated_by_the_condition_it_broke() {
    // (case, the definition, the location, the sentence)
    let rows: Vec<(&str, Value, &str, &str)> = vec![
        (
            "a Fail state's Error opened and never closed",
            jsonata_state("F", json!({ "Type": "Fail", "Error": "{% bad" })),
            "/States/F/Error",
            MALFORMED_JSONATA_STRING_MESSAGE,
        ),
        (
            "a Fail state's Cause opened and never closed",
            jsonata_state("F", json!({ "Type": "Fail", "Cause": "{% bad" })),
            "/States/F/Cause",
            MALFORMED_JSONATA_STRING_MESSAGE,
        ),
        (
            "a Choice rule's Condition opened and never closed",
            jsonata_choice(json!("{% $states.input.n > 1")),
            "/States/Route/Choices[0]/Condition",
            MALFORMED_JSONATA_STRING_MESSAGE,
        ),
        (
            "an Output closed without being opened",
            jsonata_state(
                "P",
                json!({ "Type": "Pass", "Output": "$states.input %}", "End": true }),
            ),
            "/States/P/Output",
            MALFORMED_JSONATA_STRING_MESSAGE,
        ),
        (
            "a nested document member carrying text outside the marks",
            jsonata_state(
                "P",
                json!({
                    "Type": "Pass",
                    "Output": { "deep": { "er": "value: {% $states.input %}" } },
                    "End": true,
                }),
            ),
            "/States/P/Output/deep/er",
            MALFORMED_JSONATA_STRING_MESSAGE,
        ),
        (
            "an Items member carrying two expressions in one value",
            jsonata_state(
                "M",
                json!({
                    "Type": "Map",
                    "Items": "{% [1] %}{% [2] %}",
                    "ItemProcessor": {
                        "StartAt": "P",
                        "States": { "P": { "Type": "Pass", "End": true } },
                    },
                    "End": true,
                }),
            ),
            "/States/M/Items",
            MALFORMED_JSONATA_STRING_MESSAGE,
        ),
        (
            // A DIFFERENT condition: nothing was opened at all, so the member is stated
            // as permitting only an embedded expression.
            "a Choice rule's Condition written as a plain string",
            jsonata_choice(json!("true")),
            "/States/Route/Choices[0]/Condition",
            JSONATA_STRING_ONLY_MESSAGE,
        ),
        (
            "an Arguments member written as a plain string",
            jsonata_state(
                "T",
                json!({
                    "Type": "Task",
                    "Resource": "arn:aws:states:::aws-sdk:sts:getCallerIdentity",
                    "Arguments": "plain",
                    "End": true,
                }),
            ),
            "/States/T/Arguments",
            JSONATA_STRING_ONLY_MESSAGE,
        ),
        (
            "an Items member written as a plain string",
            jsonata_state(
                "M",
                json!({
                    "Type": "Map",
                    "Items": "plain",
                    "ItemProcessor": {
                        "StartAt": "P",
                        "States": { "P": { "Type": "Pass", "End": true } },
                    },
                    "End": true,
                }),
            ),
            "/States/M/Items",
            JSONATA_STRING_ONLY_MESSAGE,
        ),
    ];

    let emulator = Emulator::new();
    // The two sentences, spelled out here rather than read from the crate: the wording is
    // the requirement, so a re-worded diagnostic must fail this suite. Each carries no part
    // of the submitted value.
    assert_eq!(
        MALFORMED_JSONATA_STRING_MESSAGE,
        "JSONata string must start with {% and end with %}",
        "the sentence for a string that carries the marks without being one expression"
    );
    assert_eq!(
        JSONATA_STRING_ONLY_MESSAGE,
        "Only JSONata strings starting with {% and ending with %} are permitted",
        "the sentence for a plain string at a member that permits only an expression"
    );
    for (index, (case, definition, location, sentence)) in rows.iter().enumerate() {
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
        let at_member: Vec<(String, String)> = reported(&validated)
            .into_iter()
            .filter(|(_, code, reported_at, _)| {
                reported_at == location && code == SCHEMA_VALIDATION_FAILED
            })
            .map(|(severity, _, _, message)| (severity, message))
            .collect();
        assert_eq!(
            at_member,
            vec![("ERROR".to_string(), (*sentence).to_string())],
            "case {case:?}: expected one ERROR {SCHEMA_VALIDATION_FAILED} at {location} stating \
             {sentence:?}, got {validated:?}"
        );
        let other = match *sentence == MALFORMED_JSONATA_STRING_MESSAGE {
            true => JSONATA_STRING_ONLY_MESSAGE,
            false => MALFORMED_JSONATA_STRING_MESSAGE,
        };
        let messages: Vec<String> = reported(&validated)
            .into_iter()
            .map(|(_, _, _, message)| message)
            .collect();
        assert!(
            !messages.iter().any(|message| message == other),
            "case {case:?}: expected the other condition's sentence {other:?} not to be stated, \
             got {validated:?}"
        );
        let (status, code, message) = created(
            &emulator,
            &format!("jsonata-string-{index}"),
            definition,
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidDefinition"),
            "case {case:?}: expected 400 InvalidDefinition, got {status} {code} with {message:?}"
        );
        let stated = subject(SCHEMA_VALIDATION_FAILED, sentence, location);
        assert!(
            message.contains(&stated),
            "case {case:?}: expected the refusal to state {stated:?}, got {message:?}"
        );
    }
}

/// Two malformed fields of one state are two problems to fix, so the refusal states one
/// clause per field, in the order the definition writes them.
#[tokio::test]
async fn each_malformed_field_of_one_state_earns_its_own_clause() {
    let emulator = Emulator::new();
    let definition = jsonata_state(
        "F",
        json!({ "Type": "Fail", "Error": "{% bad", "Cause": "{% worse" }),
    );

    let validated = validate(
        &emulator,
        "a Fail state whose Error and Cause are each unclosed",
        &json!({ "definition": definition.to_string() }),
    )
    .await;
    assert_eq!(
        reported(&validated),
        vec![
            (
                "ERROR".to_string(),
                SCHEMA_VALIDATION_FAILED.to_string(),
                "/States/F/Error".to_string(),
                MALFORMED_JSONATA_STRING_MESSAGE.to_string(),
            ),
            (
                "ERROR".to_string(),
                SCHEMA_VALIDATION_FAILED.to_string(),
                "/States/F/Cause".to_string(),
                MALFORMED_JSONATA_STRING_MESSAGE.to_string(),
            ),
        ],
        "expected one diagnostic per field, in field order, got {validated:?}"
    );

    let (status, code, message) = created(&emulator, "two-unclosed-fields", &definition).await;
    assert_eq!(
        (status, code.as_str()),
        (400, "InvalidDefinition"),
        "expected 400 InvalidDefinition, got {status} {code} with {message:?}"
    );
    let expected = format!(
        "{INVALID_STATE_MACHINE_DEFINITION}: '{}, {}'",
        subject(
            SCHEMA_VALIDATION_FAILED,
            MALFORMED_JSONATA_STRING_MESSAGE,
            "/States/F/Error"
        ),
        subject(
            SCHEMA_VALIDATION_FAILED,
            MALFORMED_JSONATA_STRING_MESSAGE,
            "/States/F/Cause"
        ),
    );
    assert_eq!(
        message, expected,
        "expected the refusal {expected:?}, got {message:?}"
    );
}

// ---------------------------------------------------------------------------
// Rule 2: which Assign key collided
// ---------------------------------------------------------------------------

/// A duplicate name is stated with the name and located at the KEY that assigned it a
/// second time, so a block of several assignments says which one of them collided.
///
/// The rows differ along the NAME (so the sentence's one value is read off the request),
/// along how many other names the colliding block assigns, along the position of that
/// block (a state's own, a `Choice` rule's) and along the member that declares the
/// nested machine.
#[tokio::test]
async fn a_duplicate_name_is_located_at_the_key_that_collided() {
    // (case, the definition, the name, the location)
    let rows: Vec<(&str, Value, &str, &str)> = vec![
        (
            "the only name a nested branch's block assigns",
            json!({
                "StartAt": "Seed",
                "States": {
                    "Seed": { "Type": "Pass", "Assign": { "outer": 1 }, "Next": "P" },
                    "P": {
                        "Type": "Parallel",
                        "Branches": [{
                            "StartAt": "Inner",
                            "States": {
                                "Inner": {
                                    "Type": "Pass",
                                    "Assign": { "outer": 2 },
                                    "End": true,
                                },
                            },
                        }],
                        "End": true,
                    },
                },
            }),
            "outer",
            "/States/P/Branches[0]/States/Inner/Assign/outer",
        ),
        (
            "one of three names that block assigns",
            json!({
                "StartAt": "Seed",
                "States": {
                    "Seed": { "Type": "Pass", "Assign": { "shared": 1 }, "Next": "P" },
                    "P": {
                        "Type": "Parallel",
                        "Branches": [{
                            "StartAt": "Inner",
                            "States": {
                                "Inner": {
                                    "Type": "Pass",
                                    "Assign": { "first": 1, "shared": 2, "last": 3 },
                                    "End": true,
                                },
                            },
                        }],
                        "End": true,
                    },
                },
            }),
            "shared",
            "/States/P/Branches[0]/States/Inner/Assign/shared",
        ),
        (
            "a reference field assigning the name, which the pointer spells as written",
            json!({
                "StartAt": "Seed",
                "States": {
                    "Seed": { "Type": "Pass", "Assign": { "carried": 1 }, "Next": "P" },
                    "P": {
                        "Type": "Parallel",
                        "Branches": [{
                            "StartAt": "Inner",
                            "States": {
                                "Inner": {
                                    "Type": "Pass",
                                    "Assign": { "carried.$": "$.n" },
                                    "End": true,
                                },
                            },
                        }],
                        "End": true,
                    },
                },
            }),
            "carried",
            "/States/P/Branches[0]/States/Inner/Assign/carried.$",
        ),
        (
            "a Choice rule's own block inside an inline Map processor",
            json!({
                "StartAt": "Seed",
                "States": {
                    "Seed": { "Type": "Pass", "Assign": { "tally": 1 }, "Next": "M" },
                    "M": {
                        "Type": "Map",
                        "ItemProcessor": {
                            "ProcessorConfig": { "Mode": "INLINE" },
                            "StartAt": "Route",
                            "States": {
                                "Route": {
                                    "Type": "Choice",
                                    "Choices": [{
                                        "Variable": "$.n",
                                        "NumericGreaterThan": 0,
                                        "Assign": { "tally": 2 },
                                        "Next": "Done",
                                    }],
                                    "Default": "Done",
                                },
                                "Done": { "Type": "Succeed" },
                            },
                        },
                        "End": true,
                    },
                },
            }),
            "tally",
            "/States/M/ItemProcessor/States/Route/Choices[0]/Assign/tally",
        ),
    ];

    let emulator = Emulator::new();
    // The sentence, spelled out rather than read from the crate: its fixed text is the
    // requirement and the variable part is the name the definition assigned.
    assert_eq!(
        duplicate_variable_name_message("tally"),
        "The variable name 'tally' was already defined in a parent scope.",
        "the sentence for a name two scopes assign"
    );
    for (index, (case, definition, name, location)) in rows.iter().enumerate() {
        let validated = validate(
            &emulator,
            case,
            &json!({ "definition": definition.to_string() }),
        )
        .await;
        assert_eq!(
            reported(&validated),
            vec![(
                "ERROR".to_string(),
                DUPLICATE_VARIABLE_NAME.to_string(),
                (*location).to_string(),
                duplicate_variable_name_message(name),
            )],
            "case {case:?}: expected the one duplicate-name diagnostic at {location}, got \
             {validated:?}"
        );
        let (status, code, message) =
            created(&emulator, &format!("duplicate-{index}"), definition).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidDefinition"),
            "case {case:?}: expected 400 InvalidDefinition, got {status} {code} with {message:?}"
        );
        let stated = subject(
            DUPLICATE_VARIABLE_NAME,
            &duplicate_variable_name_message(name),
            location,
        );
        assert!(
            message.contains(&stated),
            "case {case:?}: expected the refusal to state {stated:?}, got {message:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 3: which state assigned how many variables
// ---------------------------------------------------------------------------

/// A block past the variable count a state may assign is stated with the state's name
/// and the count the definition submitted.
///
/// The rows differ along the COUNT (one past the bound, two past it, far past it), along
/// the state NAME and along the position of the block, which is what the two values in
/// the sentence are read off.
#[tokio::test]
async fn the_variable_count_diagnostic_names_the_state_and_the_count() {
    /// A block of assignments of `count` variables, each a literal.
    fn variables(count: usize) -> Value {
        let mut block = Map::new();
        for index in 0..count {
            block.insert(format!("v{index}"), json!(index));
        }
        Value::Object(block)
    }

    // (case, the state name, the count, the definition, the location)
    let rows: Vec<(&str, &str, usize, Value, String)> = vec![
        (
            "one past the bound, in the state's own block",
            "TaskState",
            MAX_ASSIGNED_VARIABLES + 1,
            json!({
                "StartAt": "TaskState",
                "States": {
                    "TaskState": {
                        "Type": "Pass",
                        "Assign": variables(MAX_ASSIGNED_VARIABLES + 1),
                        "End": true,
                    },
                },
            }),
            "/States/TaskState/Assign".to_string(),
        ),
        (
            "two past the bound, under a different state name",
            "Collect",
            MAX_ASSIGNED_VARIABLES + 2,
            json!({
                "StartAt": "Collect",
                "States": {
                    "Collect": {
                        "Type": "Pass",
                        "Assign": variables(MAX_ASSIGNED_VARIABLES + 2),
                        "End": true,
                    },
                },
            }),
            "/States/Collect/Assign".to_string(),
        ),
        (
            "far past the bound, in a catcher's block",
            "Work",
            MAX_ASSIGNED_VARIABLES * 3,
            json!({
                "StartAt": "Work",
                "States": {
                    "Work": {
                        "Type": "Task",
                        "Resource": "arn:aws:states:::aws-sdk:sts:getCallerIdentity",
                        "Catch": [{
                            "ErrorEquals": ["States.ALL"],
                            "Assign": variables(MAX_ASSIGNED_VARIABLES * 3),
                            "Next": "Done",
                        }],
                        "End": true,
                    },
                    "Done": { "Type": "Succeed" },
                },
            }),
            "/States/Work/Catch[0]/Assign".to_string(),
        ),
    ];

    let emulator = Emulator::new();
    // The sentence, spelled out rather than read from the crate: its fixed text is the
    // requirement and its variable parts are the state and the count submitted.
    assert_eq!(
        variable_count_limit_message("TaskState", 51),
        "State 'TaskState' assigned 51 variables. A state can assign a maximum of 50 \
         variables.",
        "the sentence for a block past the variables one state may assign"
    );
    for (index, (case, state, count, definition, location)) in rows.iter().enumerate() {
        let validated = validate(
            &emulator,
            case,
            &json!({ "definition": definition.to_string() }),
        )
        .await;
        assert_eq!(
            reported(&validated),
            vec![(
                "ERROR".to_string(),
                VARIABLE_COUNT_LIMIT_EXCEEDED.to_string(),
                location.clone(),
                variable_count_limit_message(state, *count),
            )],
            "case {case:?}: expected the one variable-count diagnostic naming {state:?} and \
             {count}, got {validated:?}"
        );
        let (status, code, message) =
            created(&emulator, &format!("variable-count-{index}"), definition).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidDefinition"),
            "case {case:?}: expected 400 InvalidDefinition, got {status} {code} with {message:?}"
        );
        let stated = subject(
            VARIABLE_COUNT_LIMIT_EXCEEDED,
            &variable_count_limit_message(state, *count),
            location,
        );
        assert!(
            message.contains(&stated),
            "case {case:?}: expected the refusal to state {stated:?}, got {message:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 4: which field referenced the variable
// ---------------------------------------------------------------------------

/// Every field of one definition that resolves a path naming a variable nothing assigns
/// earns its own diagnostic, stating the variable's name without the sigil a read spells
/// it with and the FIELD that referenced it, located at the object carrying that field.
///
/// One definition reads nine such fields, so the rule is read over the whole set at once:
/// the fields differ along the family (`*Path` members of four state types, a `Choice`
/// rule's `Variable`, a timestamp comparator's operand, a payload template's reference
/// field), which is what the sentence's field name is read off, and along the container
/// the location names (a state, a rule, a nested document).
#[tokio::test]
async fn each_resolving_field_states_the_variable_and_the_field_that_read_it() {
    let definition = json!({
        "StartAt": "WaitState",
        "States": {
            "WaitState": {
                "Type": "Wait",
                "SecondsPath": "$waitSeconds",
                "Next": "ChoiceState",
            },
            "ChoiceState": {
                "Type": "Choice",
                "Choices": [
                    { "Variable": "$routeVar", "StringEquals": "go", "Next": "MapState" },
                    {
                        "Variable": "$.when",
                        "TimestampEqualsPath": "$tsVar",
                        "Next": "MapState",
                    },
                ],
                "Default": "MapState",
            },
            "MapState": {
                "Type": "Map",
                "ItemsPath": "$itemsVar",
                "ItemProcessor": {
                    "StartAt": "Inner",
                    "States": { "Inner": { "Type": "Pass", "End": true } },
                },
                "Next": "TaskState",
            },
            "TaskState": {
                "Type": "Task",
                "Resource": "arn:aws:states:::aws-sdk:sts:getCallerIdentity",
                "InputPath": "$taskInput",
                "OutputPath": "$taskOutput",
                "Parameters": { "Payload": { "key.$": "$payloadVar" } },
                "Next": "FailState",
            },
            "FailState": {
                "Type": "Fail",
                "ErrorPath": "$errVar",
                "CausePath": "$causeVar",
            },
        },
    });

    // (the variable, the field that referenced it, the object the location names)
    let expected: Vec<(&str, &str, &str)> = vec![
        ("waitSeconds", "SecondsPath", "/States/WaitState"),
        ("routeVar", "Variable", "/States/ChoiceState/Choices[0]"),
        ("tsVar", "TimestampEqualsPath", "/States/ChoiceState/Choices[1]"),
        ("itemsVar", "ItemsPath", "/States/MapState"),
        ("taskInput", "InputPath", "/States/TaskState"),
        ("taskOutput", "OutputPath", "/States/TaskState"),
        ("payloadVar", "key.$", "/States/TaskState/Parameters/Payload"),
        ("errVar", "ErrorPath", "/States/FailState"),
        ("causeVar", "CausePath", "/States/FailState"),
    ];

    let emulator = Emulator::new();
    // The sentence, spelled out rather than read from the crate: its fixed text is the
    // requirement and its variable parts are the variable's name — without the sigil a
    // read spells it with — and the field that referenced it.
    assert_eq!(
        undefined_variable_message("waitSeconds", "SecondsPath"),
        "Variable 'waitSeconds' referenced in the field 'SecondsPath' is not defined.",
        "the sentence for a resolving field naming a variable nothing assigns"
    );
    let validated = validate(
        &emulator,
        "nine fields resolving a path naming a variable nothing assigns",
        &json!({ "definition": definition.to_string() }),
    )
    .await;
    assert_eq!(
        result_of(&validated),
        VALIDATION_RESULT_FAIL,
        "expected {VALIDATION_RESULT_FAIL}, got {validated:?}"
    );
    let mut found = reported(&validated);
    found.sort();
    let mut wanted: Vec<(String, String, String, String)> = expected
        .iter()
        .map(|(name, field, location)| {
            (
                "ERROR".to_string(),
                UNDEFINED_VARIABLE.to_string(),
                (*location).to_string(),
                undefined_variable_message(name, field),
            )
        })
        .collect();
    wanted.sort();
    assert_eq!(
        found, wanted,
        "expected one {UNDEFINED_VARIABLE} diagnostic per referencing field, got {validated:?}"
    );

    let (status, code, message) = created(&emulator, "undefined-variables", &definition).await;
    assert_eq!(
        (status, code.as_str()),
        (400, "InvalidDefinition"),
        "expected 400 InvalidDefinition, got {status} {code} with {message:?}"
    );
    for (name, field, location) in &expected {
        let stated = subject(
            UNDEFINED_VARIABLE,
            &undefined_variable_message(name, field),
            location,
        );
        assert!(
            message.contains(&stated),
            "case {field:?}: expected the refusal to state {stated:?}, got {message:?}"
        );
    }
}
