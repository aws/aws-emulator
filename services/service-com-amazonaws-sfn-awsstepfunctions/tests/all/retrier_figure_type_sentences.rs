// SPDX-License-Identifier: CC0-1.0

//! How a figure of one `Retry` retrier that is NOT a number is STATED: the sentence is the
//! schema's own, and the only part of the report the submitted definition supplies is the
//! PLACE.
//!
//! RULE: a member the Amazon States Language declares as a number carries the number it is
//! written as, in either query language — no retrier field takes an embedded expression —
//! so a value of any other JSON type is a schema violation reported at that member's JSON
//! pointer with the FIXED sentence for the type the schema declares there: `Expected value
//! of type Integer` for a member declared as a whole number, `Expected numeric value` for
//! one declared as a fractional number. The sentence names neither the member nor the value
//! it was handed; the state's name and the retrier's index are variable parts of the
//! LOCATION alone, taken from the submitted definition.
//!
//! The same subject is reported on both surfaces, because one walk answers both:
//! `ValidateStateMachineDefinition` reports it as one `ERROR` diagnostic under
//! `SCHEMA_VALIDATION_FAILED`, and `CreateStateMachine` refuses the definition
//! `InvalidDefinition` (HTTP 400) with that subject in its message envelope — which
//! therefore carries exactly the envelope's own pair of quotes, nothing nested inside it.
//!
//! The rows span what the rule generalises over: the MEMBER (the first interval, the
//! attempt count, the delay ceiling, the backoff rate — the two sentence families between
//! them), the JSON TYPE written instead (a string, a boolean, an object, an array, `null`,
//! and an embedded expression where the query language admits expressions elsewhere), the
//! QUERY LANGUAGE the state machine declares, and the PLACE (the state's name, and a
//! retrier written at the head of the array and after another retrier). The complement —
//! every figure written as the number it is, the attempt count of literal zero included —
//! is created and read back, so the rule is about the type and not about the field.
//!
//! Driven end to end over this service's own wire protocol through the production router.
//! The harness (`Emulator`, `error_code`, `string`, `create_machine`) is the one
//! `state_machine_lifecycle` builds and the validation readers are
//! `definition_validation`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::SCHEMA_VALIDATION_FAILED;
use service_com_amazonaws_sfn_awsstepfunctions::state::{
    INVALID_STATE_MACHINE_DEFINITION, SEVERITY_ERROR, VALIDATION_RESULT_FAIL, VALIDATION_RESULT_OK,
};

use crate::definition_validation::{diagnostics, result_of, validate};
use crate::state_machine_lifecycle::{create_machine, error_code, string, Emulator, ROLE_ARN};

/// The sentence the schema states for a member it declares as a WHOLE number.
const EXPECTED_INTEGER: &str = "Expected value of type Integer";

/// The sentence it states for a member it declares as a FRACTIONAL number.
const EXPECTED_NUMERIC: &str = "Expected numeric value";

/// The figures one `Retry` retrier declares, each paired with the sentence its declared
/// type earns.
///
/// Source: the Amazon States Language's error-handling reference, which declares
/// "IntervalSeconds" and "MaxDelaySeconds" as numbers of SECONDS and "MaxAttempts" as a
/// count of attempts — whole numbers, every one — and "BackoffRate […] The value must be
/// greater than or equal to 1.0", a rate it writes as a decimal.
fn retrier_figures() -> Vec<(&'static str, &'static str)> {
    vec![
        ("IntervalSeconds", EXPECTED_INTEGER),
        ("MaxAttempts", EXPECTED_INTEGER),
        ("MaxDelaySeconds", EXPECTED_INTEGER),
        ("BackoffRate", EXPECTED_NUMERIC),
    ]
}

/// The error names the retriers written BEFORE the one under test take over.
///
/// Source: the language's published error names. They are named rather than the catch-all
/// because `States.ALL` matches every error already, so the language admits it only as the
/// single entry of the LAST retrier — which is where the retrier under test sits.
const LEADING_ERRORS: &[&str] = &["States.Timeout", "States.TaskFailed"];

/// The two query languages a state machine is written in, which a retrier's figures are
/// numbers in either of.
const LANGUAGES: &[&str] = &["JSONPath", "JSONata"];

/// The ways a figure is written that carry NO number, under the query language `language`.
///
/// The JSON types the language's schema admits nowhere a number is declared, plus — where
/// the state machine is written in JSONata, which admits an embedded expression wherever
/// the language says a value is evaluated — an embedded expression, which a retrier field
/// is not one of the places for.
fn values_that_are_no_number(language: &str) -> Vec<(&'static str, Value)> {
    let mut written = vec![
        ("a string", json!("2.0")),
        ("a boolean", json!(true)),
        ("a JSON object", json!({ "figure": 1 })),
        ("a JSON array", json!([1])),
        ("null", json!(null)),
    ];
    if language == "JSONata" {
        written.push(("an embedded expression", json!("{% 0 %}")));
    }
    written
}

/// A one-state `Task` definition written in `language`, whose state is named `state` and
/// whose `Retry` array writes `member` as `written` in the retrier at `index`, after
/// `index` retriers that take over named errors.
fn definition(
    language: &str,
    state: &str,
    index: usize,
    member: &str,
    written: Value,
) -> Option<Value> {
    let mut entries: Vec<Value> = LEADING_ERRORS
        .get(..index)?
        .iter()
        .map(|named| json!({ "ErrorEquals": [named] }))
        .collect();
    let mut entry = json!({ "ErrorEquals": ["States.ALL"] });
    entry[member] = written;
    entries.push(entry);
    Some(json!({
        "QueryLanguage": language,
        "StartAt": state,
        "States": {
            state: {
                "Type": "Task",
                "Resource": "arn:aws:states:::aws-sdk:sts:getCallerIdentity",
                "Retry": entries,
                "End": true,
            },
        },
    }))
}

/// The subject such a refusal states: the code, the sentence and the place.
fn subject(sentence: &str, location: &str) -> String {
    format!("{SCHEMA_VALIDATION_FAILED}: {sentence} at {location}")
}

/// The whole message `CreateStateMachine` refuses such a definition with.
fn refusal(sentence: &str, location: &str) -> String {
    format!(
        "{INVALID_STATE_MACHINE_DEFINITION}: '{}'",
        subject(sentence, location)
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

/// A retrier figure written at any other JSON type is reported with the FIXED sentence its
/// declared type earns, at the figure's own pointer, on both surfaces — and the sentence
/// itself carries nothing of the submitted definition.
#[tokio::test]
async fn a_retrier_figure_of_another_type_states_the_schema_type_and_nothing_else() {
    let emulator = Emulator::new();

    // (the state the retrier is written on, the retrier's index in the Retry array)
    let places: &[(&str, usize)] = &[("Reserve", 0), ("Fanout", 1)];

    let mut checked = 0usize;
    for (state, index) in places {
        for (member, sentence) in retrier_figures() {
            for language in LANGUAGES {
                for (form, written) in values_that_are_no_number(language) {
                    let case =
                        format!("{language} {state}/Retry[{index}]/{member} written as {form}");
                    let definition = definition(language, state, *index, member, written)
                        .unwrap_or_else(|| panic!("case {case:?}: too few leading error names"));
                    let location = format!("/States/{state}/Retry[{index}]/{member}");

                    // The validation API reports exactly one ERROR, at the figure, in the
                    // sentence the schema's declared type earns.
                    let validated = validate(
                        &emulator,
                        &case,
                        &json!({ "definition": definition.to_string() }),
                    )
                    .await;
                    assert_eq!(
                        result_of(&validated),
                        VALIDATION_RESULT_FAIL,
                        "case {case:?}: expected {VALIDATION_RESULT_FAIL}, got {validated:?}"
                    );
                    let reported: Vec<(String, String, String, String)> = diagnostics(&validated)
                        .iter()
                        .map(|found| {
                            (
                                string(found, "severity"),
                                string(found, "code"),
                                string(found, "message"),
                                string(found, "location"),
                            )
                        })
                        .collect();
                    let expected = vec![(
                        SEVERITY_ERROR.to_string(),
                        SCHEMA_VALIDATION_FAILED.to_string(),
                        sentence.to_string(),
                        location.clone(),
                    )];
                    assert_eq!(
                        reported, expected,
                        "case {case:?}: expected the one diagnostic {expected:?}, got {reported:?}"
                    );

                    // The sentence is the schema's own: it names neither the member that
                    // carried the value nor the state that declared it, and quotes nothing.
                    assert!(
                        !sentence.contains(member)
                            && !sentence.contains(state)
                            && !sentence.contains('\''),
                        "case {case:?}: expected a sentence naming no part of the definition and \
                         quoting nothing, got {sentence:?}"
                    );

                    // And CreateStateMachine refuses the same definition with that same
                    // subject, inside its own single pair of quotes and no other.
                    let name = format!("retrier-type-{checked}");
                    let (status, code, message) = created(&emulator, &name, &definition).await;
                    let stated = refusal(sentence, &location);
                    assert_eq!(
                        (status, code.as_str(), message.as_str()),
                        (400, "InvalidDefinition", stated.as_str()),
                        "case {case:?}: expected 400 InvalidDefinition stating {stated:?}, got \
                         {status} {code} with {message:?}"
                    );
                    assert_eq!(
                        message.matches('\'').count(),
                        2,
                        "case {case:?}: expected the refusal to quote its subject once and nest \
                         no quote inside it, got {message:?}"
                    );
                    checked += 1;
                }
            }
        }
    }

    assert!(
        checked > 0,
        "expected the table to have driven at least one case, got {checked}"
    );
}

/// The complement: a retrier writing its figures as the numbers they are is created — the
/// attempt count of literal zero, which the language documents as "a value of 0 means the
/// error […] is never retried", included — and reads back the definition it was created
/// with, so the rule above is about the TYPE written and not about the member.
#[tokio::test]
async fn a_retrier_carrying_numbers_is_created_and_reads_back() {
    let emulator = Emulator::new();

    // (case, the query language, the state, the retrier's index, the figures it writes)
    let rows: Vec<(&str, &str, &str, usize, Value)> = vec![
        (
            "a JSONata retrier whose attempt count is the literal zero",
            "JSONata",
            "Reserve",
            0,
            json!({ "MaxAttempts": 0 }),
        ),
        (
            "a JSONPath retrier whose attempt count is the literal zero",
            "JSONPath",
            "Reserve",
            0,
            json!({ "MaxAttempts": 0 }),
        ),
        (
            "a JSONata retrier after another retrier, carrying every figure",
            "JSONata",
            "Fanout",
            1,
            json!({
                "IntervalSeconds": 1,
                "MaxAttempts": 2,
                "MaxDelaySeconds": 5,
                "BackoffRate": 2.0,
            }),
        ),
        (
            "a JSONPath retrier carrying the backoff rate at its documented floor",
            "JSONPath",
            "Fanout",
            1,
            json!({ "BackoffRate": 1.0 }),
        ),
    ];

    for (index, (case, language, state, position, figures)) in rows.iter().enumerate() {
        let mut built = definition(language, state, *position, "Comment", json!("a retrier"))
            .unwrap_or_else(|| panic!("case {case:?}: too few leading error names"));
        let entry = &mut built["States"][state]["Retry"][*position];
        for (member, value) in figures.as_object().expect("the figures are an object") {
            entry[member] = value.clone();
        }

        let validated = validate(
            &emulator,
            case,
            &json!({ "definition": built.to_string() }),
        )
        .await;
        assert_eq!(
            (result_of(&validated), diagnostics(&validated).len()),
            (VALIDATION_RESULT_OK, 0),
            "case {case:?}: expected a clean verification, got {validated:?}"
        );

        let name = format!("retrier-numbers-{index}");
        let arn = create_machine(&emulator, &name, &built.to_string()).await;
        let described = emulator
            .ok("DescribeStateMachine", &json!({ "stateMachineArn": arn }))
            .await;
        assert_eq!(
            string(&described, "definition"),
            built.to_string(),
            "case {case:?}: expected the created definition to read back, got {described:?}"
        );
    }
}
