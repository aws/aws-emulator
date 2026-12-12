// SPDX-License-Identifier: CC0-1.0

//! What the event-configuration pair puts on the wire for a resource whose
//! configuration holds NOTHING, driven end to end over the wire through the shared
//! harness (`tests/all/emulator.rs`).
//!
//! THE RULE UNDER TEST: the list member that carries the addressed resource's
//! configured set — `AggregationConfigurations` for a trail, `ContextKeySelectors`
//! for an event data store
//! (`smithy_query(query="operation",operation="GetEventConfiguration")` lists both
//! on the answer) — is ALWAYS reported, as an EMPTY list when nothing is configured,
//! never as an absent member. So a client that reads the member finds a list it can
//! iterate whatever the resource holds, and "configured with nothing" is told apart
//! from "not reported".
//!
//! The rows span what the rule generalises over: the KIND of resource addressed
//! (trail, event data store), how the resource reached the empty set (never
//! configured, configured and then configured with an empty list), how many entries
//! the non-empty contrast rows carry, and both halves of the pair (the write's echo
//! and the read) — since both answers are built from the same stored record.
//!
//! The event data store registry is seeded through the service's public `state`
//! module because `CreateEventDataStore` is still a scaffold stub; trails are created
//! over the wire through `CreateTrail`.

use serde_json::{json, Value};

use service_com_amazonaws_cloudtrail_cloudtrail_20131101::ops::types::{
    EVENT_CATEGORY_AGGREGATION_VALUES, TEMPLATE_VALUES, TYPE_VALUES,
};
use service_com_amazonaws_cloudtrail_cloudtrail_20131101::state::{
    event_data_store_arn, trail_arn, EventDataStoreRecord, EventDataStoreState,
};

use super::emulator::{Emulator, HOME_REGION};

/// The id of the store the store rows configure.
const STORE_ID: &str = "55555555-5555-4555-8555-555555555555";

/// The trail the trail rows configure.
const TRAIL_NAME: &str = "empty-configuration-trail";

/// The bucket that trail delivers to; the harness records it for the call.
const BUCKET: &str = "empty-configuration-logs";

/// Seed the store the store rows address, as `CreateEventDataStore` will persist one
/// once it is implemented.
fn seed_store(emulator: &Emulator) {
    let record = EventDataStoreRecord {
        id: STORE_ID.to_string(),
        name: format!("lake-{STORE_ID}"),
        region: HOME_REGION.to_string(),
        status: EventDataStoreState::Enabled,
        ..EventDataStoreRecord::default()
    };
    emulator
        .state()
        .lock()
        .event_data_stores
        .insert(record.id.clone(), record);
}

/// Create the trail the trail rows address.
async fn create_trail(emulator: &Emulator) {
    emulator
        .call(
            "CreateTrail",
            &json!({ "Name": TRAIL_NAME, "S3BucketName": BUCKET }),
        )
        .await
        .expect_ok("CreateTrail");
}

/// One context key selector, as the wire carries it. The `Type` values come from the
/// model's own enum (`crate::ops::types::TYPE_VALUES`).
fn selector(index: usize) -> Value {
    json!({
        "Type": TYPE_VALUES[index % TYPE_VALUES.len()],
        "Equals": [format!("ctx:Key{index}")],
    })
}

/// One aggregation configuration, as the wire carries it; both member value sets come
/// from the model's own enums.
fn aggregation() -> Value {
    json!({
        "Templates": [TEMPLATE_VALUES[0]],
        "EventCategory": EVENT_CATEGORY_AGGREGATION_VALUES[0],
    })
}

/// The list member `name` a reply reports, asserting it is PRESENT and a list.
fn reported_list<'a>(case: &str, body: &'a Value, name: &str) -> &'a Vec<Value> {
    let Some(reported) = body.get(name) else {
        panic!("case {case:?}: expected the member {name} to be reported, got {body:?}");
    };
    reported.as_array().unwrap_or_else(|| {
        panic!("case {case:?}: expected {name} to be a list, got {reported:?}")
    })
}

/// RULE: a trail's `AggregationConfigurations` is always reported — empty when the
/// trail is configured with none.
#[tokio::test]
async fn a_trails_aggregation_configurations_are_always_reported() {
    let emulator = Emulator::new();
    create_trail(&emulator).await;
    let arn = trail_arn(HOME_REGION, TRAIL_NAME);

    // Rows: how the trail reached the set the read must report. The first row is the
    // trail nobody has configured at all; the others are written through
    // `PutEventConfiguration`, whose echo must report the same set as the read.
    let rows: Vec<(&str, Option<Vec<Value>>)> = vec![
        ("a trail nobody configured", None),
        ("a trail configured with one aggregation", Some(vec![aggregation()])),
        ("a trail configured with an empty list", Some(vec![])),
        (
            "a trail configured again with one aggregation",
            Some(vec![aggregation()]),
        ),
        ("a trail configured with an empty list again", Some(vec![])),
    ];

    for (case, written) in rows {
        let expected = written.clone().unwrap_or_default();
        if let Some(configurations) = written {
            let echo = emulator
                .call(
                    "PutEventConfiguration",
                    &json!({
                        "TrailName": TRAIL_NAME,
                        "AggregationConfigurations": configurations,
                    }),
                )
                .await;
            let echo = echo.expect_ok(case).clone();
            assert_eq!(
                reported_list(case, &echo, "AggregationConfigurations"),
                &expected,
                "case {case:?}: the write must echo the stored configuration {expected:?}, \
                 got {echo:?}"
            );
        }

        for (reader, identifier) in [("by name", TRAIL_NAME.to_string()), ("by ARN", arn.clone())] {
            let case = format!("{case}, read {reader}");
            let read = emulator
                .call("GetEventConfiguration", &json!({ "TrailName": identifier }))
                .await;
            let read = read.expect_ok(&case).clone();
            assert_eq!(
                reported_list(&case, &read, "AggregationConfigurations"),
                &expected,
                "case {case:?}: the read must report the stored configuration {expected:?}, \
                 got {read:?}"
            );
            assert_eq!(
                read.get("TrailARN"),
                Some(&json!(arn)),
                "case {case:?}: the answer must name the trail it reports on, got {read:?}"
            );
        }
    }
}

/// RULE: an event data store's `ContextKeySelectors` is always reported — empty when
/// the store is configured with none. It is the same rule as the trail's, on the
/// member that carries a STORE's configured set.
#[tokio::test]
async fn an_event_data_stores_context_key_selectors_are_always_reported() {
    let emulator = Emulator::new();
    seed_store(&emulator);
    let arn = event_data_store_arn(HOME_REGION, STORE_ID);

    // Rows spanning the sizes of the set the model admits (`ContextKeySelectors`,
    // length 0..2) and the order they are written in, so an empty set is reached both
    // from the store's initial state and after a non-empty one.
    let rows: Vec<(&str, &str, Vec<Value>)> = vec![
        ("no selectors", "Standard", vec![]),
        ("one selector", "Large", vec![selector(0)]),
        ("two selectors", "Large", vec![selector(0), selector(1)]),
        ("no selectors again", "Standard", vec![]),
    ];

    for (case, max_event_size, selectors) in rows {
        let echo = emulator
            .call(
                "PutEventConfiguration",
                &json!({
                    "EventDataStore": STORE_ID,
                    "MaxEventSize": max_event_size,
                    "ContextKeySelectors": selectors,
                }),
            )
            .await;
        let echo = echo.expect_ok(case).clone();
        assert_eq!(
            reported_list(case, &echo, "ContextKeySelectors"),
            &selectors,
            "case {case:?}: the write must echo the stored selectors {selectors:?}, got {echo:?}"
        );

        for (reader, identifier) in [("by id", STORE_ID.to_string()), ("by ARN", arn.clone())] {
            let case = format!("{case}, read {reader}");
            let read = emulator
                .call(
                    "GetEventConfiguration",
                    &json!({ "EventDataStore": identifier }),
                )
                .await;
            let read = read.expect_ok(&case).clone();
            assert_eq!(
                reported_list(&case, &read, "ContextKeySelectors"),
                &selectors,
                "case {case:?}: the read must report the stored selectors {selectors:?}, \
                 got {read:?}"
            );
            assert_eq!(
                read.get("EventDataStoreArn"),
                Some(&json!(arn)),
                "case {case:?}: the answer must name the store it reports on, got {read:?}"
            );
        }
    }
}

/// RULE: the member that belongs to the OTHER kind of resource is not reported at
/// all — an empty list says "configured with nothing", and only the addressed kind's
/// set is reported.
#[tokio::test]
async fn only_the_addressed_kinds_member_is_reported() {
    let emulator = Emulator::new();
    seed_store(&emulator);
    create_trail(&emulator).await;

    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a trail reports no store-level selectors",
            json!({ "TrailName": TRAIL_NAME }),
            "ContextKeySelectors",
        ),
        (
            "a store reports no trail-level aggregations",
            json!({ "EventDataStore": STORE_ID }),
            "AggregationConfigurations",
        ),
    ];

    for (case, request, withheld) in rows {
        let read = emulator.call("GetEventConfiguration", &request).await;
        let read = read.expect_ok(case).clone();
        assert_eq!(
            read.get(withheld),
            None,
            "case {case:?}: expected no {withheld} member, got {read:?}"
        );
    }
}
