// SPDX-License-Identifier: CC0-1.0

//! The operators a property FILTER may carry, end to end over HTTP.
//!
//! RULE under test: a `PropertyFilter` carries one of the comparisons this
//! service publishes — `>`, `>=`, `<`, `<=`, `<>`, `=` — so inequality is
//! spelled `<>` and no other spelling of it is a comparison a filter may carry;
//! a filter naming no operator at all compares for equality. A request carrying
//! any other operator is refused with the modelled `ValidationException`
//! (HTTP 400) naming EVERY filter at fault by the property it filters on and
//! then the whole set, and the same holds wherever a filter is carried — the
//! `tabularConditions.propertyFilters` of `GetPropertyValue` and the
//! `propertyFilters` of `GetPropertyValueHistory` alike.
//!
//! The rows below differ along what the rule generalises over: WHICH operator
//! the filter carries (every published one, and several spellings outside the
//! set — including the `!=` other query languages spell inequality with), HOW
//! MANY filters of one request are at fault, and WHICH operation carries the
//! filter.

use serde_json::{json, Value};
use service_com_amazonaws_iottwinmaker_awsiottwinmaker::state::COMPARISON_OPERATORS;

use crate::harness::{Emulator, Resp};

/// The workspace every case below reads from.
const WORKSPACE: &str = "filterops";

/// The component type whose properties the filters below name. `Reading` is a
/// time-series property, so the history read reaches its filters too.
const SENSOR: &str = "com.example.sensor";

/// The entity every case reads.
const ENTITY: &str = "unit-1";

/// The operators this service PUBLISHES, as the refusal below lists them —
/// copied from the recorded refusal's own sentence ("Valid operator is >, >=, <,
/// <=, <>, =.") rather than read off the constant under test, so a change to
/// that constant is a failure here.
const PUBLISHED: &[&str] = &[">", ">=", "<", "<=", "<>", "="];

/// The workspace, component type and entity every case below reads.
async fn seed(emulator: &Emulator) {
    let created = emulator.create_workspace(WORKSPACE).await;
    assert_eq!(
        created.status, 200,
        "CreateWorkspace: expected 200, got {created:?}"
    );
    let created = emulator
        .create_component_type(
            WORKSPACE,
            SENSOR,
            json!({
                "propertyDefinitions": {
                    "Reading": {"dataType": {"type": "DOUBLE"}, "isTimeSeries": true},
                    "Zone": {"dataType": {"type": "STRING"}, "defaultValue": {"stringValue": "north"}},
                },
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "CreateComponentType: expected 200, got {created:?}"
    );
    let created = emulator
        .create_entity(
            WORKSPACE,
            json!({
                "entityId": ENTITY,
                "entityName": ENTITY,
                "components": {"site": {"componentTypeId": SENSOR}},
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "CreateEntity: expected 200, got {created:?}"
    );
}

/// The `message` a refusal carries, or the empty string when it carries none.
fn message(response: &Resp) -> String {
    response
        .member("message")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The refusal a request whose filters on `properties` carry an operator outside
/// the set earns.
fn refusal_naming(properties: &[&str]) -> String {
    format!(
        "Following filter properties have invalid operator : [{}]. Valid operator is {}.",
        properties.join(", "),
        PUBLISHED.join(", ")
    )
}

/// A tabular read of `ENTITY`'s component filtered by `filters`.
async fn read_filtered(emulator: &Emulator, filters: Value) -> Resp {
    emulator
        .get_property_value(
            WORKSPACE,
            json!({
                "entityId": ENTITY,
                "componentName": "site",
                "selectedProperties": ["Zone"],
                "tabularConditions": {"propertyFilters": filters},
            }),
        )
        .await
}

/// A history read of `ENTITY`'s component filtered by `filters`.
async fn read_history_filtered(emulator: &Emulator, filters: Value) -> Resp {
    emulator
        .get_property_value_history(
            WORKSPACE,
            json!({
                "entityId": ENTITY,
                "componentName": "site",
                "selectedProperties": ["Reading"],
                "propertyFilters": filters,
            }),
        )
        .await
}

/// RULE: the set of operators a filter may carry is exactly the one the refusal
/// publishes, and the shared constant every filtering operation reads it from
/// holds that set and nothing else.
#[test]
fn the_published_operator_set_is_the_one_a_filter_is_held_to() {
    assert_eq!(
        COMPARISON_OPERATORS, PUBLISHED,
        "expected the operators the refusal publishes, got {COMPARISON_OPERATORS:?}"
    );
}

/// RULE: every published operator is accepted by both filtering operations, and
/// a filter naming none compares for equality.
#[tokio::test]
async fn every_published_operator_is_accepted_by_both_filtering_operations() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // Every published operator, then the filter that names none at all.
    let mut carried: Vec<Option<&str>> = PUBLISHED.iter().map(|op| Some(*op)).collect();
    carried.push(None);

    for operator in carried {
        let case = operator.unwrap_or("<no operator>");

        let mut filter = json!({"propertyName": "Zone", "value": {"stringValue": "north"}});
        if let Some(operator) = operator {
            filter["operator"] = json!(operator);
        }
        let read = read_filtered(&emulator, json!([filter])).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected GetPropertyValue to accept the operator, got {read:?}"
        );

        let mut filter = json!({"propertyName": "Reading", "value": {"doubleValue": 7.5}});
        if let Some(operator) = operator {
            filter["operator"] = json!(operator);
        }
        let history = read_history_filtered(&emulator, json!([filter])).await;
        assert_eq!(
            history.status, 200,
            "case {case:?}: expected GetPropertyValueHistory to accept the operator, got \
             {history:?}"
        );
    }
}

/// RULE: an operator outside the published set is refused with the modelled
/// `ValidationException`, whose message names every filter at fault by its
/// property and then the whole set.
#[tokio::test]
async fn an_operator_outside_the_published_set_is_refused_naming_every_filter_at_fault() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // (case, the filters the request carries, the properties the refusal names)
    let rows: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "the name of a comparison rather than its spelling",
            json!([{"propertyName": "Zone", "operator": "EQUAL", "value": {"stringValue": "north"}}]),
            vec!["Zone"],
        ),
        (
            "the != other languages spell inequality with",
            json!([{"propertyName": "Zone", "operator": "!=", "value": {"stringValue": "north"}}]),
            vec!["Zone"],
        ),
        (
            "a doubled equals sign",
            json!([{"propertyName": "Zone", "operator": "==", "value": {"stringValue": "north"}}]),
            vec!["Zone"],
        ),
        (
            "an operator of punctuation the set does not hold",
            json!([{"propertyName": "Zone", "operator": "~=", "value": {"stringValue": "north"}}]),
            vec!["Zone"],
        ),
        (
            "a published operator written backwards",
            json!([{"propertyName": "Zone", "operator": "=>", "value": {"stringValue": "north"}}]),
            vec!["Zone"],
        ),
        (
            "two filters at fault, which is ONE refusal naming both",
            json!([
                {"propertyName": "Zone", "operator": "EQUAL", "value": {"stringValue": "north"}},
                {"propertyName": "Reading", "operator": "!=", "value": {"doubleValue": 7.5}},
            ]),
            vec!["Zone", "Reading"],
        ),
        (
            "one filter at fault beside one that is not",
            json!([
                {"propertyName": "Zone", "operator": "=", "value": {"stringValue": "north"}},
                {"propertyName": "Reading", "operator": "LESS", "value": {"doubleValue": 7.5}},
            ]),
            vec!["Reading"],
        ),
    ];

    for (case, filters, named) in rows {
        let expected = refusal_naming(&named);

        let refused = read_filtered(&emulator, filters.clone()).await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected the modelled refusal from GetPropertyValue, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            expected,
            "case {case:?}: GetPropertyValue expected {expected:?}, got {refused:?}"
        );

        let refused = read_history_filtered(&emulator, filters).await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected the modelled refusal from GetPropertyValueHistory, got \
             {refused:?}"
        );
        assert_eq!(
            message(&refused),
            expected,
            "case {case:?}: GetPropertyValueHistory expected {expected:?}, got {refused:?}"
        );
    }
}

/// RULE: `<>` is the inequality a filter carries, so it selects the rows whose
/// value does NOT compare equal — the operator is applied, not merely admitted.
#[tokio::test]
async fn the_published_inequality_selects_the_rows_that_do_not_compare_equal() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // `Zone` reads as the default its definition declares on the one instance in
    // scope, so one of the two filters selects that row and the other does not.
    let rows: Vec<(&str, &str, usize)> = vec![
        ("<> the value the row carries", "north", 0),
        ("<> a value no row carries", "south", 1),
    ];
    for (case, compared, expected) in rows {
        let read = emulator
            .get_property_value(
                WORKSPACE,
                json!({
                    "componentTypeId": SENSOR,
                    "selectedProperties": ["Zone"],
                    "tabularConditions": {"propertyFilters": [
                        {"propertyName": "Zone", "operator": "<>",
                         "value": {"stringValue": compared}},
                    ]},
                }),
            )
            .await;
        assert_eq!(read.status, 200, "case {case:?}: expected 200, got {read:?}");
        let served = read.member("tabularPropertyValues")[0]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default();
        assert_eq!(
            served, expected,
            "case {case:?}: expected {expected} row(s), got {read:?}"
        );
    }
}
