// SPDX-License-Identifier: CC0-1.0

//! What a definition may write where the Amazon States Language NAMES a Map Run and where
//! it bounds a figure, judged where the definition is SUBMITTED.
//!
//! Driven end to end over this service's own wire protocol through the production router,
//! so what is asserted is what a signed SDK request observes — the refusal
//! `CreateStateMachine` answers, that nothing was created by it, and the `diagnostics[]`
//! `ValidateStateMachineDefinition` reports for the same definition, which cannot
//! disagree because one walk answers both.
//!
//! Three rules, each one the language's own:
//!
//! 1. a `Map` state's `Label` is the NAME its Map Runs are identified by — this service
//!    derives the Map Run's ARN and the labeled state machine ARN of every child workflow
//!    execution from it — so it is a name this service admits, no longer than 40
//!    characters, and one no other state of the definition declares. A definition breaking
//!    any of those names a Map Run no client could address, and is refused
//!    `InvalidDefinition` under the code the model documents for it
//!    (`DUPLICATE_LABEL_NAME`, `INVALID_LABEL_NAME`), located at the STATE that declares
//!    the label;
//! 2. a figure the language bounds is refused outside the bound at EITHER end, which the
//!    `MaxItems` of an `ItemReader`'s `ReaderConfig` is: the member publishes a ceiling of
//!    100,000,000 items;
//! 3. a `Retry` retrier's figures are NUMBERS in both query languages — no retrier field
//!    takes a JSONata expression — so a retrier writing one of them as a string is refused
//!    whichever language the state machine declares, at the figure itself, in the fixed
//!    sentence the type the schema declares for the member earns.
//!
//! The rows span what each rule generalises over: which rule is broken, which `Label`
//! position declares the clashing name (two states of one machine, a state of a nested
//! machine), the length either side of the published bound, the figure either side of its
//! ceiling, and which retrier figure carries a string and in which query language. The
//! complement rows — a label at the bound, labels that differ, a figure at the ceiling,
//! retriers written as the numbers they are — are created, so each rule is about the
//! condition and not about the field.
//!
//! The harness (`Emulator`, `error_code`, `string`, `ROLE_ARN`, `ACCOUNT`, `REGION`) is
//! the one `state_machine_lifecycle` builds and the validation readers are
//! `definition_validation`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::{
    INVALID_STATE_MACHINE_DEFINITION, VALIDATION_RESULT_FAIL, VALIDATION_RESULT_OK,
};

use crate::definition_validation::{diagnostics, result_of, validate};
use crate::state_machine_lifecycle::{error_code, string, Emulator, ACCOUNT, REGION, ROLE_ARN};

/// The codes the rules above are reported under: the two the model documents for a label
/// (`smithy_query(query="doc",shape="ValidateStateMachineDefinitionDiagnostic")` lists
/// `DUPLICATE_LABEL_NAME`, "A label name appears more than once", and
/// `INVALID_LABEL_NAME`, "You have provided an invalid label name"), and the one every
/// other defect of the language's schema is reported under.
const DUPLICATE_LABEL_NAME: &str = "DUPLICATE_LABEL_NAME";
const INVALID_LABEL_NAME: &str = "INVALID_LABEL_NAME";
const SCHEMA_VALIDATION_FAILED: &str = "SCHEMA_VALIDATION_FAILED";

/// The most characters a `Map` state's `Label` may carry: "must not exceed 40 characters
/// in length" (the `Map` state's own `Label` reference).
const LABEL_MAX: usize = 40;

/// The largest `MaxItems` an `ItemReader`'s `ReaderConfig` declares: "MaxItems […] The
/// maximum value you can specify is 100,000,000" (the `ItemReader` reference).
const READER_ITEMS_MAX: i64 = 100_000_000;

/// What `CreateStateMachine` answers for `definition`: the status, the error code and the
/// message.
async fn created(emulator: &Emulator, name: &str, definition: &Value) -> (u16, String, String) {
    let body = json!({
        "name": name,
        "definition": definition.to_string(),
        "roleArn": ROLE_ARN,
    });
    let (status, answered) = emulator.call("CreateStateMachine", &body).await;
    let message = match status {
        200 => String::new(),
        _ => string(&answered, "message"),
    };
    (status, error_code(&answered), message)
}

/// The refusal message `CreateStateMachine` states for a definition carrying the one
/// problem `subject` states.
fn refusal(subject: &str) -> String {
    format!("{INVALID_STATE_MACHINE_DEFINITION}: '{subject}'")
}

/// One subject of such a refusal: the code, the detail and the place it was found.
fn subject(code: &str, detail: &str, location: &str) -> String {
    format!("{code}: {detail} at {location}")
}

/// A `Map` state carrying `members` beside its processor, under the state name `name`.
fn map_state(name: &str, members: Value) -> Value {
    let mut state = json!({
        "Type": "Map",
        "ItemProcessor": {
            "ProcessorConfig": { "Mode": "DISTRIBUTED", "ExecutionType": "STANDARD" },
            "StartAt": name,
            "States": { name: { "Type": "Pass", "End": true } },
        },
        "Items": [1],
        "End": true,
    });
    for (member, value) in members.as_object().expect("the members are an object") {
        state[member] = value.clone();
    }
    state
}

/// A one-state definition whose `Map` state declares `label`.
fn labelled(label: Value) -> Value {
    json!({
        "StartAt": "M",
        "States": { "M": map_state("P", json!({ "Label": label })) },
    })
}

/// A definition whose TWO `Map` states each declare a label, the second continuing from
/// the first.
fn two_labels(first: &str, second: &str) -> Value {
    let mut head = map_state("P", json!({ "Label": first }));
    head["Next"] = json!("N");
    head.as_object_mut().expect("the state is an object").remove("End");
    json!({
        "StartAt": "M",
        "States": { "M": head, "N": map_state("Q", json!({ "Label": second })) },
    })
}

/// A definition whose outer `Map` state declares `outer` and whose processor declares a
/// `Map` state of its own carrying `inner`: the state machines nested in a definition are
/// one workflow, so the labels they declare share one namespace.
fn nested_labels(outer: &str, inner: &str) -> Value {
    let mut state = map_state("P", json!({ "Label": outer }));
    state["ItemProcessor"]["StartAt"] = json!("I");
    state["ItemProcessor"]["States"] = json!({ "I": map_state("P", json!({ "Label": inner })) });
    json!({ "StartAt": "M", "States": { "M": state } })
}

/// A one-state `Map` definition whose `ItemReader` reads one S3 object under `config`.
fn reader(config: Value) -> Value {
    json!({
        "StartAt": "M",
        "States": {
            "M": map_state(
                "P",
                json!({
                    "ItemReader": {
                        "Resource": "arn:aws:states:::s3:getObject",
                        "ReaderConfig": config,
                        "Parameters": { "Bucket": "a-bucket", "Key": "a-key" },
                    },
                }),
            ),
        },
    })
}

/// A one-state `Task` definition, written in `language`, whose `Retry` carries one retrier
/// of the shape `retrier`.
fn retrier(language: &str, retrier: Value) -> Value {
    let mut entry = json!({ "ErrorEquals": ["States.ALL"] });
    for (member, value) in retrier.as_object().expect("the retrier is an object") {
        entry[member] = value.clone();
    }
    json!({
        "QueryLanguage": language,
        "StartAt": "T",
        "States": {
            "T": {
                "Type": "Task",
                "Resource": "arn:aws:states:::aws-sdk:sts:getCallerIdentity",
                "Retry": [entry],
                "End": true,
            },
        },
    })
}

/// The sentence a diagnostic states for a label a second state of the definition declares.
fn duplicate(label: &str) -> String {
    format!("Duplicate Label name: {label}")
}

/// The sentence it states for a label longer than the service admits.
fn too_long(label: &str, state: &str) -> String {
    format!(
        "Invalid Label name: Label '{label}' for State '{state}' exceeds the \
         {LABEL_MAX}-character limit allowed by the service"
    )
}

/// The sentence it states for a label carrying a character a name may not carry.
fn not_a_label(label: &str, state: &str) -> String {
    format!("Invalid Label name: Label '{label}' for State '{state}' contains invalid characters")
}

/// The sentence it states for a figure written past a ceiling the language publishes.
fn maximum(bound: i64) -> String {
    format!("Maximum value is {bound}")
}

/// A definition breaking one of the rules is refused `InvalidDefinition`, states the one
/// subject at the place the problem is, creates nothing, and is reported `FAIL` with that
/// same one diagnostic by the validation API.
#[tokio::test]
async fn a_definition_breaking_a_label_or_figure_rule_is_refused_and_creates_nothing() {
    let over_the_bound = "L".repeat(LABEL_MAX + 1);
    // (case, the definition, the code, the detail, the location it is reported at)
    let rows: Vec<(&str, Value, &str, String, &str)> = vec![
        (
            "two Map states of one machine declaring the same label",
            two_labels("fanout", "fanout"),
            DUPLICATE_LABEL_NAME,
            duplicate("fanout"),
            "/States/N",
        ),
        (
            "a Map state nested in a processor declaring the enclosing state's label",
            nested_labels("fanout", "fanout"),
            DUPLICATE_LABEL_NAME,
            duplicate("fanout"),
            "/States/M/ItemProcessor/States/I",
        ),
        (
            "a label one character past the published bound",
            labelled(json!(over_the_bound)),
            INVALID_LABEL_NAME,
            too_long(&over_the_bound, "M"),
            "/States/M",
        ),
        (
            "a label far past the published bound",
            labelled(json!("L".repeat(LABEL_MAX * 3))),
            INVALID_LABEL_NAME,
            too_long(&"L".repeat(LABEL_MAX * 3), "M"),
            "/States/M",
        ),
        (
            // The characters a name of this service may not carry, which a label may not
            // either: "must not contain […] white space […] brackets […] wildcard
            // characters […] special characters".
            "a label carrying a space",
            labelled(json!("fan out")),
            INVALID_LABEL_NAME,
            not_a_label("fan out", "M"),
            "/States/M",
        ),
        (
            "a label carrying a special character",
            labelled(json!("fan|out")),
            INVALID_LABEL_NAME,
            not_a_label("fan|out", "M"),
            "/States/M",
        ),
        (
            "an empty label, which names nothing",
            labelled(json!("")),
            INVALID_LABEL_NAME,
            not_a_label("", "M"),
            "/States/M",
        ),
        (
            "a reader asking for one item more than the service delivers",
            reader(json!({ "InputType": "JSON", "MaxItems": READER_ITEMS_MAX + 1 })),
            SCHEMA_VALIDATION_FAILED,
            maximum(READER_ITEMS_MAX),
            "/States/M/ItemReader/ReaderConfig/MaxItems",
        ),
        (
            "a reader asking for far more items than that",
            reader(json!({ "InputType": "JSON", "MaxItems": READER_ITEMS_MAX * 10 })),
            SCHEMA_VALIDATION_FAILED,
            maximum(READER_ITEMS_MAX),
            "/States/M/ItemReader/ReaderConfig/MaxItems",
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, definition, code, detail, location)) in rows.iter().enumerate() {
        let name = format!("label-figure-{index}");
        let expected = refusal(&subject(code, detail, location));
        let (status, answered, message) = created(&emulator, &name, definition).await;
        assert_eq!(
            (status, answered.as_str()),
            (400, "InvalidDefinition"),
            "case {case:?}: expected 400 InvalidDefinition, got {status} {answered} with \
             {message:?}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected the message {expected:?}, got {message:?}"
        );
        // And the refused create left nothing behind: the ARN its name would have minted
        // answers for no state machine.
        let (status, code_read) = emulator
            .err(
                "DescribeStateMachine",
                &json!({
                    "stateMachineArn":
                        format!("arn:aws:states:{REGION}:{ACCOUNT}:stateMachine:{name}"),
                }),
            )
            .await;
        assert_eq!(
            (status, code_read.as_str()),
            (400, "StateMachineDoesNotExist"),
            "case {case:?}: expected the refused create to have created nothing, got {status} \
             {code_read}"
        );
        // The validation API reports the same one diagnostic, at the same place.
        let validated = validate(
            &emulator,
            case,
            &json!({ "definition": definition.to_string() }),
        )
        .await;
        assert_eq!(
            result_of(&validated),
            VALIDATION_RESULT_FAIL,
            "case {case:?}: expected a failing validation, got {validated:?}"
        );
        let reported: Vec<(String, String, String)> = diagnostics(&validated)
            .iter()
            .map(|diagnostic| {
                (
                    string(diagnostic, "code"),
                    string(diagnostic, "location"),
                    string(diagnostic, "message"),
                )
            })
            .collect();
        assert_eq!(
            reported,
            vec![(
                (*code).to_string(),
                (*location).to_string(),
                detail.clone()
            )],
            "case {case:?}: expected one diagnostic at the field, got {validated:?}"
        );
    }
}

/// The sentence it states for a figure the definition wrote as something other than a
/// number: that a value of the type the schema declares for the member was expected.
///
/// RECORDED text, stated here as the service words it: a whole number earns `Expected value
/// of type Integer`, and the rate a retrier grows its interval by, which the language
/// documents as "greater than or equal to 1.0", earns `Expected numeric value`.
fn names_the_type(field: &str) -> String {
    match field {
        "BackoffRate" => "Expected numeric value".to_string(),
        _ => "Expected value of type Integer".to_string(),
    }
}

/// A retrier figure the definition wrote as something other than a number is refused where
/// the definition is submitted, at the figure itself, whichever query language the state
/// machine declares — a retrier field takes no JSONata expression, so an embedded
/// expression is refused exactly as a plain string is.
///
/// The rows differ along which figure carries the value, the FORM of that value (an
/// embedded JSONata expression, a plain string) and the query language the state machine
/// declares. What each asserts is the refusal, its code, the place and the fixed sentence
/// the member's declared type earns; `retrier_figure_type_sentences` spans that sentence
/// family over every JSON type a figure may be written at and over both surfaces.
#[tokio::test]
async fn a_retrier_figure_that_is_not_a_number_is_refused_at_the_figure() {
    // (case, the definition, the figure the detail must name, the location)
    let rows: Vec<(&str, Value, &str, &str)> = vec![
        (
            // The row the defect was reported against: a JSONata state machine whose
            // retrier writes an attempt count as an embedded expression.
            "a JSONata retrier whose MaxAttempts is an expression",
            retrier("JSONata", json!({ "MaxAttempts": "{% 0 %}" })),
            "MaxAttempts",
            "/States/T/Retry[0]/MaxAttempts",
        ),
        (
            "a JSONPath retrier whose MaxAttempts is a string",
            retrier("JSONPath", json!({ "MaxAttempts": "3" })),
            "MaxAttempts",
            "/States/T/Retry[0]/MaxAttempts",
        ),
        (
            "a JSONata retrier whose IntervalSeconds is an expression",
            retrier("JSONata", json!({ "IntervalSeconds": "{% 1 %}" })),
            "IntervalSeconds",
            "/States/T/Retry[0]/IntervalSeconds",
        ),
        (
            "a JSONata retrier whose MaxDelaySeconds is an expression",
            retrier("JSONata", json!({ "MaxDelaySeconds": "{% 2 %}" })),
            "MaxDelaySeconds",
            "/States/T/Retry[0]/MaxDelaySeconds",
        ),
        (
            "a JSONata retrier whose BackoffRate is an expression",
            retrier("JSONata", json!({ "BackoffRate": "{% 2.0 %}" })),
            "BackoffRate",
            "/States/T/Retry[0]/BackoffRate",
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, definition, field, location)) in rows.iter().enumerate() {
        let name = format!("retrier-figure-{index}");
        let (status, answered, message) = created(&emulator, &name, definition).await;
        assert_eq!(
            (status, answered.as_str()),
            (400, "InvalidDefinition"),
            "case {case:?}: expected 400 InvalidDefinition, got {status} {answered} with \
             {message:?}"
        );
        let stated = format!(
            "{INVALID_STATE_MACHINE_DEFINITION}: '{SCHEMA_VALIDATION_FAILED}: {} at {location}'",
            names_the_type(field)
        );
        assert_eq!(
            message, stated,
            "case {case:?}: expected the refusal {stated:?}, got {message:?}"
        );
        // And the refused create left nothing behind.
        let (status, code_read) = emulator
            .err(
                "DescribeStateMachine",
                &json!({
                    "stateMachineArn":
                        format!("arn:aws:states:{REGION}:{ACCOUNT}:stateMachine:{name}"),
                }),
            )
            .await;
        assert_eq!(
            (status, code_read.as_str()),
            (400, "StateMachineDoesNotExist"),
            "case {case:?}: expected the refused create to have created nothing, got {status} \
             {code_read}"
        );
        // The validation API reports the same one diagnostic, at the same place.
        let validated = validate(
            &emulator,
            case,
            &json!({ "definition": definition.to_string() }),
        )
        .await;
        assert_eq!(
            result_of(&validated),
            VALIDATION_RESULT_FAIL,
            "case {case:?}: expected a failing validation, got {validated:?}"
        );
        let reported: Vec<(String, String, String)> = diagnostics(&validated)
            .iter()
            .map(|diagnostic| {
                (
                    string(diagnostic, "code"),
                    string(diagnostic, "location"),
                    string(diagnostic, "message"),
                )
            })
            .collect();
        assert_eq!(
            reported,
            vec![(
                SCHEMA_VALIDATION_FAILED.to_string(),
                (*location).to_string(),
                names_the_type(field)
            )],
            "case {case:?}: expected one diagnostic naming the type of {field:?} at the figure, \
             got {validated:?}"
        );
    }
}

/// The complement: a definition that satisfies each rule — at the published bound
/// included — is created and validates `OK`, so each rule is about the condition and not
/// about the field.
#[tokio::test]
async fn a_definition_satisfying_each_rule_is_created() {
    // (case, the definition)
    let rows: Vec<(String, Value)> = vec![
        (
            "a label exactly at the published bound".to_string(),
            labelled(json!("L".repeat(LABEL_MAX))),
        ),
        (
            "a label of one character".to_string(),
            labelled(json!("L")),
        ),
        (
            "two Map states declaring labels that differ".to_string(),
            two_labels("fanout", "fanin"),
        ),
        (
            "two labels differing only in case, which are two names".to_string(),
            two_labels("FanOut", "fanout"),
        ),
        (
            "a nested Map state declaring a label of its own".to_string(),
            nested_labels("outer", "inner"),
        ),
        (
            "a reader at the published ceiling of items".to_string(),
            reader(json!({ "InputType": "JSON", "MaxItems": READER_ITEMS_MAX })),
        ),
        (
            "a reader asking for one item".to_string(),
            reader(json!({ "InputType": "JSON", "MaxItems": 1 })),
        ),
        (
            "a JSONata retrier whose MaxAttempts is the literal zero".to_string(),
            retrier("JSONata", json!({ "MaxAttempts": 0 })),
        ),
        (
            "a JSONata retrier carrying every figure as a number".to_string(),
            retrier(
                "JSONata",
                json!({
                    "MaxAttempts": 2,
                    "IntervalSeconds": 1,
                    "MaxDelaySeconds": 5,
                    "BackoffRate": 2.0,
                }),
            ),
        ),
        (
            "a JSONPath retrier carrying the same figures".to_string(),
            retrier(
                "JSONPath",
                json!({
                    "MaxAttempts": 2,
                    "IntervalSeconds": 1,
                    "MaxDelaySeconds": 5,
                    "BackoffRate": 2.0,
                }),
            ),
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, definition)) in rows.iter().enumerate() {
        let (status, code, message) =
            created(&emulator, &format!("admitted-label-{index}"), definition).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the definition to be created, got {status} {code} with \
             {message:?}"
        );
        let validated = validate(
            &emulator,
            case,
            &json!({ "definition": definition.to_string() }),
        )
        .await;
        assert_eq!(
            result_of(&validated),
            VALIDATION_RESULT_OK,
            "case {case:?}: expected a passing validation, got {validated:?}"
        );
    }
}
