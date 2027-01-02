// SPDX-License-Identifier: CC0-1.0

//! The OPEN `@pattern` of this model held to the whole value, end to end over
//! HTTP.
//!
//! RULE under test: a member whose modelled `@pattern` is the open expression
//! `.*` — the one this model declares for its free-text members, which publishes
//! no grammar at all — is measured against the WHOLE value, where a `.` matches
//! no line terminator. A value carrying one (a line feed, a carriage return, the
//! next-line character, the line and paragraph separators) is therefore refused
//! with the modelled `ValidationException` (HTTP 400), whose clause names the
//! member the value was sent at and the expression the endpoint publishes for
//! it; every single-line value is admitted, whatever else it holds.
//!
//! The rows below differ along what the rule generalises over: WHICH member
//! carries the value — a top-level one, an element of a list, a member of a
//! structure nested inside a list inside a structure, and a `DataValue` reached
//! through two request maps — WHICH operation carries it, which line terminator
//! the value carries and WHERE in the value it sits.

use serde_json::{json, Value};

use crate::harness::{Emulator, Resp};

/// The workspace every case below addresses.
const WORKSPACE: &str = "wholevalue";

/// The component type whose properties the requests below name.
const SENSOR: &str = "com.example.sensor";

/// The entity every case addresses.
const ENTITY: &str = "unit-1";

/// The expression this model declares for a free-text member, which the clause
/// quotes as this endpoint publishes it
/// (`smithy_query(query="shape", shape="String,NextToken")`: `@pattern(".*")`,
/// written inside no `^`…`$` pair, so it is published as written).
const OPEN_EXPRESSION: &str = ".*";

/// The workspace, component type and entity every case below addresses.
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
            json!({"propertyDefinitions": {"Zone": {"dataType": {"type": "STRING"}}}}),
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

/// The clause a value at `member` earns for the open expression.
fn clause(value: &str, member: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {OPEN_EXPRESSION}"
    )
}

/// RULE: a value carrying a line terminator at a member the model gives the open
/// expression is refused, naming that member and the expression.
#[tokio::test]
async fn a_value_carrying_a_line_terminator_is_refused_at_its_own_member() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // (case, the request as sent, the clause the refusal states)
    let rows: Vec<(&str, Resp, String)> = vec![
        (
            "a filter's operator, a structure member inside a list inside a structure",
            emulator
                .get_property_value(
                    WORKSPACE,
                    json!({
                        "entityId": ENTITY,
                        "componentName": "site",
                        "selectedProperties": ["Zone"],
                        "tabularConditions": {"propertyFilters": [
                            {"propertyName": "Zone", "operator": "=\n",
                             "value": {"stringValue": "north"}},
                        ]},
                    }),
                )
                .await,
            clause(
                "=\n",
                "tabularConditions.propertyFilters.1.member.operator",
            ),
        ),
        (
            "a filter's property name, with a carriage return",
            emulator
                .get_property_value(
                    WORKSPACE,
                    json!({
                        "entityId": ENTITY,
                        "componentName": "site",
                        "selectedProperties": ["Zone"],
                        "tabularConditions": {"propertyFilters": [
                            {"propertyName": "Zone\r", "operator": "=",
                             "value": {"stringValue": "north"}},
                        ]},
                    }),
                )
                .await,
            clause(
                "Zone\r",
                "tabularConditions.propertyFilters.1.member.propertyName",
            ),
        ),
        (
            "an ordering key's property name, with the paragraph separator",
            emulator
                .get_property_value(
                    WORKSPACE,
                    json!({
                        "entityId": ENTITY,
                        "componentName": "site",
                        "selectedProperties": ["Zone"],
                        "tabularConditions": {"orderBy": [{"propertyName": "Zone\u{2029}"}]},
                    }),
                )
                .await,
            clause(
                "Zone\u{2029}",
                "tabularConditions.orderBy.1.member.propertyName",
            ),
        ),
        (
            "a page token, a top-level member, with the line separator",
            emulator
                .get_property_value(
                    WORKSPACE,
                    json!({
                        "entityId": ENTITY,
                        "componentName": "site",
                        "selectedProperties": ["Zone"],
                        "nextToken": "resume\u{2028}here",
                    }),
                )
                .await,
            clause("resume\u{2028}here", "nextToken"),
        ),
        (
            "a written value reached through two request maps, with the next-line character",
            emulator
                .create_entity(
                    WORKSPACE,
                    json!({
                        "entityId": "unit-2",
                        "entityName": "unit-2",
                        "components": {"site": {
                            "componentTypeId": SENSOR,
                            "properties": {"Zone": {"value": {"stringValue": "north\u{0085}"}}},
                        }},
                    }),
                )
                .await,
            clause(
                "north\u{0085}",
                "components.site.member.properties.Zone.member.value.stringValue",
            ),
        ),
        (
            "a history filter's operator, on the other operation that carries filters",
            emulator
                .get_property_value_history(
                    WORKSPACE,
                    json!({
                        "entityId": ENTITY,
                        "componentName": "site",
                        "selectedProperties": ["Zone"],
                        "propertyFilters": [
                            {"propertyName": "Zone", "operator": "=\r\n",
                             "value": {"stringValue": "north"}},
                        ],
                    }),
                )
                .await,
            clause("=\r\n", "propertyFilters.1.member.operator"),
        ),
    ];

    for (case, refused, expected) in rows {
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected the modelled refusal, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            expected,
            "case {case:?}: expected {expected:?}, got {refused:?}"
        );
    }
}

/// RULE: a constraint one ELEMENT of a list broke is stated at the LIST, so the
/// selected property carrying a line terminator is refused with the clause this
/// endpoint states for a collection — quoting the whole collection and nesting
/// every requirement the element shape declares, the open expression among them.
#[tokio::test]
async fn a_selected_property_carrying_a_line_terminator_is_stated_at_the_list() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    let refused = emulator
        .get_property_value(
            WORKSPACE,
            json!({
                "entityId": ENTITY,
                "componentName": "site",
                "selectedProperties": ["Zone\n"],
            }),
        )
        .await;
    assert_eq!(
        (refused.status, refused.error_type.as_deref()),
        (400, Some("ValidationException")),
        "expected the modelled refusal, got {refused:?}"
    );
    let expected = format!(
        "1 validation error detected: Value '[Zone\n]' at 'selectedProperties' failed to \
         satisfy constraint: Member must satisfy constraint: [Member must have length less \
         than or equal to 256, Member must have length greater than or equal to 1, Member \
         must satisfy regular expression pattern: {OPEN_EXPRESSION}]"
    );
    assert_eq!(
        message(&refused),
        expected,
        "expected {expected:?}, got {refused:?}"
    );
}

/// RULE (the other side): every SINGLE-LINE value is admitted at those same
/// members, whatever else it holds — the class refuses a line terminator and
/// nothing else, and a member whose expression states a grammar of its own is
/// left to that grammar.
#[tokio::test]
async fn every_single_line_value_is_admitted_at_those_members() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // (case, the value, whether the read is served)
    let rows: Vec<(&str, Value)> = vec![
        (
            "a filter operator and property name of plain text",
            json!({"propertyFilters": [
                {"propertyName": "Zone", "operator": "=", "value": {"stringValue": "north"}},
            ]}),
        ),
        (
            "a compared value carrying a tab, which is no line terminator",
            json!({"propertyFilters": [
                {"propertyName": "Zone", "operator": "=", "value": {"stringValue": "north\tside"}},
            ]}),
        ),
        (
            "a compared value carrying punctuation no grammar admits",
            json!({"propertyFilters": [
                {"propertyName": "Zone", "operator": "=", "value": {"stringValue": "north/ side: 1"}},
            ]}),
        ),
    ];

    for (case, conditions) in rows {
        let read = emulator
            .get_property_value(
                WORKSPACE,
                json!({
                    "entityId": ENTITY,
                    "componentName": "site",
                    "selectedProperties": ["Zone"],
                    "tabularConditions": conditions,
                }),
            )
            .await;
        assert_eq!(read.status, 200, "case {case:?}: expected 200, got {read:?}");
    }

    // A multi-line QUERY STATEMENT: its own expression admits every character,
    // so the class above is none of its business
    // (`smithy_query(query="shape", shape="QueryStatement")`: `^[\s\S]+$`).
    let queried = emulator
        .execute_query(json!({
            "workspaceId": WORKSPACE,
            "queryStatement": "SELECT e.entityId\nFROM EntityGraph MATCH (e)",
        }))
        .await;
    assert_eq!(
        queried.status, 200,
        "a query statement written across lines: expected 200, got {queried:?}"
    );
}
