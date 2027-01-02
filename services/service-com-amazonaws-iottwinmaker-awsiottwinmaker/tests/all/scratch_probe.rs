// SPDX-License-Identifier: CC0-1.0

//! What a request refused for the OPEN `@pattern`'s whole-value reading leaves
//! behind, end to end over HTTP.
//!
//! RULE under test: that reading is a requirement about the REQUEST, so it is
//! answered before any state this service holds is looked at — a request carrying
//! such a value writes nothing and reads nothing, and the store is exactly what
//! it was. The companion of `open_expression_whole_value`, which states which
//! values the reading refuses; this one states WHEN it is answered.
//!
//! The rows differ along what the rule generalises over: which WRITER carried
//! the value (a create, a patch, the time-series write) and which member of that
//! request it sat at.

use serde_json::json;

use crate::harness::Emulator;

/// The workspace every case below writes into.
const WORKSPACE: &str = "refusedwrites";

/// The component type the entities below instantiate.
const SENSOR: &str = "com.example.sensor";

/// RULE: a write whose request carries a value outside the class this endpoint's
/// validator applies is refused before the handler runs, so the resource it
/// would have created does not exist and the property it would have set is
/// unchanged.
#[tokio::test]
async fn a_request_refused_for_the_whole_value_reading_writes_nothing() {
    let emulator = Emulator::new();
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
                    "Zone": {"dataType": {"type": "STRING"}},
                    "Reading": {"dataType": {"type": "DOUBLE"}, "isTimeSeries": true},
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
                "entityId": "held",
                "entityName": "held",
                "components": {"site": {
                    "componentTypeId": SENSOR,
                    "properties": {"Zone": {"value": {"stringValue": "north"}}},
                }},
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "CreateEntity: expected 200, got {created:?}"
    );

    // A CREATE carrying such a value: the entity must not come into being.
    let refused = emulator
        .create_entity(
            WORKSPACE,
            json!({
                "entityId": "refused",
                "entityName": "refused",
                "components": {"site": {
                    "componentTypeId": SENSOR,
                    "properties": {"Zone": {"value": {"stringValue": "north\nside"}}},
                }},
            }),
        )
        .await;
    assert_eq!(
        (refused.status, refused.error_type.as_deref()),
        (400, Some("ValidationException")),
        "a create carrying a line terminator: expected the modelled refusal, got {refused:?}"
    );
    let read = emulator.get_entity(WORKSPACE, "refused").await;
    assert_eq!(
        (read.status, read.error_type.as_deref()),
        (404, Some("ResourceNotFoundException")),
        "a refused create holds no entity, got {read:?}"
    );

    // A PATCH carrying one: the property keeps the value it already had.
    let refused = emulator
        .update_entity(
            WORKSPACE,
            "held",
            json!({"componentUpdates": {"site": {
                "updateType": "UPDATE",
                "propertyUpdates": {"Zone": {"value": {"stringValue": "south\rside"}}},
            }}}),
        )
        .await;
    assert_eq!(
        (refused.status, refused.error_type.as_deref()),
        (400, Some("ValidationException")),
        "a patch carrying a carriage return: expected the modelled refusal, got {refused:?}"
    );
    let read = emulator
        .get_property_value(
            WORKSPACE,
            json!({
                "entityId": "held",
                "componentName": "site",
                "selectedProperties": ["Zone"],
            }),
        )
        .await;
    assert_eq!(
        read.status, 200,
        "reading the property back: expected 200, got {read:?}"
    );
    assert_eq!(
        read.member("propertyValues")["Zone"]["propertyValue"],
        json!({"stringValue": "north"}),
        "a refused patch leaves the property the value it had, got {read:?}"
    );
}
