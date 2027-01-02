// SPDX-License-Identifier: CC0-1.0

//! WHICH answer a `GetPropertyValue` request is served, end to end over HTTP.
//!
//! RULE under test: what a request ADDRESSES decides the shape of its answer. A
//! read addressed at ONE component of an entity — by `componentName`, or by the
//! `componentPath` of a composite component — is answered with the
//! `propertyValues` map: one entry per selected property, keyed by the property
//! name, each carrying the `propertyReference` the request addressed it by
//! (`componentName`/`componentPath`, `entityId` and `propertyName`) and a
//! `propertyValue` only where the property reads as a value. One component is
//! one instance of its component type, so that is the answer such a read gets
//! whatever `tabularConditions` it carries beside it: those conditions select
//! and order ROWS, and this answer has none. Only a read addressed at a
//! component TYPE, which has an instance per entity, is answered with the
//! `tabularPropertyValues` table.
//!
//! The rows below differ along what the rule generalises over: the CONDITIONS
//! the request carries (none, an empty object, a filter, an ordering key, both,
//! a filter no value of the addressed component satisfies, a condition over a
//! property that was not selected), HOW the component is addressed (by name and
//! by the path of a composite component), WHETHER the selected property reads as
//! a value, and HOW MANY properties are selected.

use serde_json::{json, Value};

use crate::harness::{Emulator, Resp};

/// The workspace every case below reads from.
const WORKSPACE: &str = "answershape";

/// The component type whose properties are read: `zone` reads as nothing (no
/// value written and no default declared) and `reading` carries a default the
/// entity's own write replaces.
const SENSOR: &str = "com.example.sensor";

/// A component type declaring a COMPOSITE component of [`SENSOR`], so the entity
/// carries one addressed by the path `rig/inner`.
const ASSEMBLY: &str = "com.example.assembly";

/// The entity every case reads.
const ENTITY: &str = "unit-1";

/// The workspace, component types and entity every case below reads.
async fn seed(emulator: &Emulator) {
    let created = emulator.create_workspace(WORKSPACE).await;
    assert_eq!(
        created.status, 200,
        "CreateWorkspace: expected 200, got {created:?}"
    );

    for (component_type_id, body) in [
        (
            SENSOR,
            json!({
                "propertyDefinitions": {
                    "zone": {"dataType": {"type": "STRING"}},
                    "reading": {"dataType": {"type": "DOUBLE"}, "defaultValue": {"doubleValue": 1.0}},
                },
            }),
        ),
        (
            ASSEMBLY,
            json!({"compositeComponentTypes": {"inner": {"componentTypeId": SENSOR}}}),
        ),
    ] {
        let created = emulator
            .create_component_type(WORKSPACE, component_type_id, body)
            .await;
        assert_eq!(
            created.status, 200,
            "CreateComponentType {component_type_id:?}: expected 200, got {created:?}"
        );
    }

    let created = emulator
        .create_entity(
            WORKSPACE,
            json!({
                "entityId": ENTITY,
                "entityName": ENTITY,
                "components": {
                    "site": {
                        "componentTypeId": SENSOR,
                        "properties": {"reading": {"value": {"doubleValue": 7.5}}},
                    },
                    "rig": {"componentTypeId": ASSEMBLY},
                },
                "compositeComponents": {"rig/inner": {}},
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "CreateEntity: expected 200, got {created:?}"
    );
}

/// One case of the rule: how the read addresses its component, what it selects,
/// what conditions it carries, and the entries the map has to hold.
struct Case {
    /// What this row is about, quoted by every assertion it makes.
    what: &'static str,
    /// The addressing members: `componentName`, or the `componentPath` of the
    /// composite component.
    component_name: Option<&'static str>,
    component_path: Option<&'static str>,
    selected: Vec<&'static str>,
    /// The `tabularConditions` the request carries, if any.
    conditions: Option<Value>,
    /// The `propertyValue` each selected property reads as, or `None` where the
    /// property reads as nothing at all.
    expected: Vec<(&'static str, Option<Value>)>,
}

/// The `propertyValues` entry the answer holds for `property`.
fn entry<'r>(read: &'r Resp, property: &str) -> &'r Value {
    &read.member("propertyValues")[property]
}

/// RULE: an entity-addressed read is answered with the `propertyValues` map —
/// one entry per selected property, carrying the echoed reference and the value
/// the property reads as — whatever conditions the request carries.
#[tokio::test]
async fn an_entity_addressed_read_is_answered_with_the_property_values_map() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    let cases = vec![
        Case {
            what: "no conditions at all, a property carrying a written value",
            component_name: Some("site"),
            component_path: None,
            selected: vec!["reading"],
            conditions: None,
            expected: vec![("reading", Some(json!({"doubleValue": 7.5})))],
        },
        Case {
            what: "no conditions at all, a property that reads as nothing",
            component_name: Some("site"),
            component_path: None,
            selected: vec!["zone"],
            conditions: None,
            expected: vec![("zone", None)],
        },
        Case {
            what: "an empty tabularConditions object",
            component_name: Some("site"),
            component_path: None,
            selected: vec!["zone"],
            conditions: Some(json!({})),
            expected: vec![("zone", None)],
        },
        Case {
            what: "a filter on the selected property, which carries no value to compare",
            component_name: Some("site"),
            component_path: None,
            selected: vec!["zone"],
            conditions: Some(json!({"propertyFilters": [
                {"propertyName": "zone", "operator": "=", "value": {"stringValue": "north"}},
            ]})),
            expected: vec![("zone", None)],
        },
        Case {
            what: "a filter the addressed component's value does not satisfy",
            component_name: Some("site"),
            component_path: None,
            selected: vec!["reading"],
            conditions: Some(json!({"propertyFilters": [
                {"propertyName": "reading", "operator": ">", "value": {"doubleValue": 100.0}},
            ]})),
            expected: vec![("reading", Some(json!({"doubleValue": 7.5})))],
        },
        Case {
            what: "an ordering key",
            component_name: Some("site"),
            component_path: None,
            selected: vec!["reading"],
            conditions: Some(json!({"orderBy": [{"propertyName": "reading"}]})),
            expected: vec![("reading", Some(json!({"doubleValue": 7.5})))],
        },
        Case {
            what: "a filter and an ordering key together",
            component_name: Some("site"),
            component_path: None,
            selected: vec!["zone", "reading"],
            conditions: Some(json!({
                "propertyFilters": [
                    {"propertyName": "reading", "operator": "<=", "value": {"doubleValue": 7.5}},
                ],
                "orderBy": [{"propertyName": "reading", "order": "DESCENDING"}],
            })),
            expected: vec![
                ("reading", Some(json!({"doubleValue": 7.5}))),
                ("zone", None),
            ],
        },
        Case {
            what: "conditions over a property the request did not select",
            component_name: Some("site"),
            component_path: None,
            selected: vec!["zone"],
            conditions: Some(json!({"orderBy": [{"propertyName": "reading"}]})),
            expected: vec![("zone", None)],
        },
        Case {
            what: "a composite component addressed by its componentPath, with conditions",
            component_name: None,
            component_path: Some("rig/inner"),
            selected: vec!["reading", "zone"],
            conditions: Some(json!({"propertyFilters": [
                {"propertyName": "reading", "operator": "=", "value": {"doubleValue": 1.0}},
            ]})),
            expected: vec![
                // Nothing was written to the composite component's properties,
                // so `reading` reads as the default its definition declares.
                ("reading", Some(json!({"doubleValue": 1.0}))),
                ("zone", None),
            ],
        },
        Case {
            what: "a composite component addressed by its componentPath, with no conditions",
            component_name: None,
            component_path: Some("rig/inner"),
            selected: vec!["zone"],
            conditions: None,
            expected: vec![("zone", None)],
        },
    ];

    for case in cases {
        let what = case.what;
        let mut body = json!({
            "entityId": ENTITY,
            "selectedProperties": case.selected,
        });
        if let Some(component_name) = case.component_name {
            body["componentName"] = json!(component_name);
        }
        if let Some(component_path) = case.component_path {
            body["componentPath"] = json!(component_path);
        }
        if let Some(conditions) = case.conditions.clone() {
            body["tabularConditions"] = conditions;
        }

        let read = emulator.get_property_value(WORKSPACE, body).await;
        assert_eq!(read.status, 200, "case {what:?}: expected 200, got {read:?}");
        assert!(
            read.member("tabularPropertyValues").is_null(),
            "case {what:?}: a read of one component is answered with no table, got {read:?}"
        );

        let mut reported: Vec<String> = read
            .member("propertyValues")
            .as_object()
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        reported.sort();
        let mut wanted: Vec<String> = case
            .expected
            .iter()
            .map(|(property, _)| (*property).to_string())
            .collect();
        wanted.sort();
        assert_eq!(
            reported, wanted,
            "case {what:?}: expected one entry per selected property, got {read:?}"
        );

        for (property, value) in &case.expected {
            let reported = entry(&read, property);
            // The reference echoes what the request addressed the property by.
            let expected_reference = {
                let mut reference = json!({
                    "entityId": ENTITY,
                    "propertyName": property,
                });
                match (case.component_name, case.component_path) {
                    (Some(component_name), _) => {
                        reference["componentName"] = json!(component_name);
                    }
                    (None, Some(component_path)) => {
                        reference["componentPath"] = json!(component_path);
                        // A composite component is reported under its own name
                        // as well as the path it was addressed by.
                        reference["componentName"] = json!(component_path
                            .rsplit('/')
                            .next()
                            .unwrap_or_default());
                    }
                    (None, None) => unreachable!("every case addresses a component"),
                }
                reference
            };
            assert_eq!(
                reported["propertyReference"], expected_reference,
                "case {what:?}, property {property:?}: expected the echoed reference \
                 {expected_reference}, got {reported:?}"
            );
            match value {
                Some(value) => assert_eq!(
                    &reported["propertyValue"], value,
                    "case {what:?}, property {property:?}: expected {value}, got {reported:?}"
                ),
                None => assert!(
                    reported["propertyValue"].is_null(),
                    "case {what:?}, property {property:?}: a property that reads as nothing \
                     carries no propertyValue, got {reported:?}"
                ),
            }
        }
    }
}

/// RULE (the other half): a read addressed at a component TYPE is answered with
/// the table, and with no `propertyValues` map — that type has an instance per
/// entity, so its values are rows.
#[tokio::test]
async fn a_component_type_read_is_answered_with_the_table() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    let read = emulator
        .get_property_value(
            WORKSPACE,
            json!({
                "componentTypeId": SENSOR,
                "selectedProperties": ["reading"],
                "tabularConditions": {"orderBy": [{"propertyName": "reading"}]},
            }),
        )
        .await;
    assert_eq!(read.status, 200, "expected 200, got {read:?}");
    assert!(
        read.member("propertyValues").is_null(),
        "a component type read is answered with no propertyValues map, got {read:?}"
    );
    let rows = read.member("tabularPropertyValues")[0]
        .as_array()
        .cloned()
        .unwrap_or_default();
    // The component of `site` and the composite component of `rig/inner` are the
    // two instances of this component type.
    assert_eq!(
        rows,
        vec![
            json!({"reading": {"doubleValue": 1.0}}),
            json!({"reading": {"doubleValue": 7.5}}),
        ],
        "expected a row per instance of {SENSOR}, got {read:?}"
    );
}

/// RULE: the conditions an entity-addressed read carries decide nothing about
/// its answer, but they are still the request's — one this service cannot apply
/// is refused, exactly as it is for the same request addressed at the component
/// type.
#[tokio::test]
async fn the_conditions_of_an_entity_addressed_read_are_still_held_to_their_requirements() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    let refusals: Vec<(&str, Value)> = vec![
        (
            "a filter on a property the addressed component does not have",
            json!({"propertyFilters": [
                {"propertyName": "NoSuchProperty", "operator": "=", "value": {"stringValue": "a"}},
            ]}),
        ),
        (
            "an ordering key over a property the addressed component does not have",
            json!({"orderBy": [{"propertyName": "NoSuchProperty"}]}),
        ),
        (
            "an orderBy order outside the modelled Order enum",
            json!({"orderBy": [{"propertyName": "reading", "order": "SIDEWAYS"}]}),
        ),
        (
            "a filter carrying no value to compare against",
            json!({"propertyFilters": [{"propertyName": "reading", "operator": "="}]}),
        ),
    ];

    for (what, conditions) in refusals {
        let refused = emulator
            .get_property_value(
                WORKSPACE,
                json!({
                    "entityId": ENTITY,
                    "componentName": "site",
                    "selectedProperties": ["reading"],
                    "tabularConditions": conditions,
                }),
            )
            .await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some("ValidationException")),
            "case {what:?}: expected the modelled refusal, got {refused:?}"
        );
    }
}
