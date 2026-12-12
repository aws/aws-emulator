// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `ListObjectTypeAttributeValues`.
//!
//! The rule under test: the attributes of a profile object type are the fields its
//! definition declares, and the values of one attribute are the values the objects
//! ingested under that type carry at that field's `Source`. The listing reports each
//! DISTINCT value once however many of the domain's profiles carry it, stamped with the
//! most recent instant an object carrying it was ingested, most recently updated first,
//! one page at a time. A name the object type declares no field for names no attribute of
//! it and is `BadRequestException` (400); a domain, or an object type within it, the store
//! does not hold is `ResourceNotFoundException` (404).
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test
//! harness, in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::service_state;

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator, REGION};
use crate::profile_objects::{contact, ingest, put_contact_type, put_object_type};

/// `ListObjectTypeAttributeValues` over the wire:
/// `GET /domains/{DomainName}/object-types/{ObjectTypeName}/attributes/{AttributeName}/values`.
async fn list_values(
    emulator: &Emulator,
    domain: &str,
    object_type: &str,
    attribute: &str,
    query: &str,
) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!(
                "/domains/{domain}/object-types/{object_type}/attributes/{attribute}/values{query}"
            ),
            None,
        )
        .await
}

/// One page of values, asserting the listing succeeded.
async fn page(
    emulator: &Emulator,
    domain: &str,
    object_type: &str,
    attribute: &str,
    query: &str,
) -> Value {
    let (status, body) = list_values(emulator, domain, object_type, attribute, query).await;
    assert_eq!(
        status, 200,
        "listing {attribute} values of {object_type}: expected 200, got {status} {body:?}"
    );
    body
}

/// The `Items` of a page.
fn items(body: &Value) -> Vec<Value> {
    body.get("Items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `Value` of each item, in the order the page reported them.
fn reported_values(body: &Value) -> Vec<String> {
    items(body)
        .iter()
        .map(|item| {
            item.get("Value")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The `LastUpdatedAt` of each item, in the order the page reported them: the epoch
/// seconds a `timestamp` travels as under restJson1.
fn reported_instants(body: &Value) -> Vec<f64> {
    items(body)
        .iter()
        .map(|item| {
            item.get("LastUpdatedAt")
                .and_then(Value::as_f64)
                .unwrap_or_default()
        })
        .collect()
}

/// Whole seconds since the epoch, as the wire reports an instant.
fn epoch_seconds(instant: SystemTime) -> f64 {
    instant
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs() as f64
}

/// The three contact records the value tests ingest: each carries its own phone number, so
/// each lands on a profile of its own, and they share some attribute values and not others.
fn contact_records() -> Vec<Value> {
    vec![
        contact(
            "c-1",
            json!({ "phone": "+15551110001", "city": "Seattle", "firstName": "Ada" }),
            json!({}),
        ),
        contact(
            "c-2",
            json!({ "phone": "+15551110002", "city": "Seattle", "firstName": "Grace" }),
            json!({}),
        ),
        contact(
            "c-3",
            json!({ "phone": "+15551110003", "city": "Boston" }),
            json!({ "accountNumber": 4242 }),
        ),
    ]
}

/// Each attribute of an object type reports the DISTINCT values its ingested objects carry
/// for it, once across profiles — over a table spanning how deep in the object the data
/// sits, whether the value arrives as a JSON string or a JSON number, whether two profiles
/// share the value, and a declared field no ingested object carries at all.
#[tokio::test]
async fn an_attribute_reports_each_ingested_value_once_across_profiles() {
    let emulator = Emulator::new();
    emulator.create_domain("attrvaldom", 90).await;
    put_contact_type(&emulator, "attrvaldom", "Contact_Record", true).await;
    for object in contact_records() {
        ingest(&emulator, "attrvaldom", "Contact_Record", &object).await;
    }

    // The three objects must really sit on three different profiles, or "once across
    // profiles" would be asserting nothing.
    let profiles: BTreeSet<String> = {
        let state = service_state(&*emulator.engine).expect("the service's store");
        let store = state.lock();
        let domain = store
            .domain(REGION, "attrvaldom")
            .expect("the domain created above");
        domain
            .profile_objects
            .keys()
            .map(|(_, profile_id, _)| profile_id.clone())
            .collect()
    };
    assert_eq!(
        profiles.len(),
        3,
        "the ingested objects must sit on three distinct profiles, got {profiles:?}"
    );

    // Each row is one attribute of the type and the values its objects carry for it. The
    // attribute names and the paths they read are the object type's own `Fields`
    // (`tests/all/profile_objects.rs`).
    let rows: Vec<(&str, &str, Vec<&str>)> = vec![
        (
            "a value two profiles share, nested two levels down",
            "city",
            vec!["Boston", "Seattle"],
        ),
        (
            "a value every object carries its own of",
            "firstName",
            vec!["Ada", "Grace"],
        ),
        (
            "a value that arrived as a JSON number, at the top level",
            "account",
            vec!["4242"],
        ),
        (
            "the key that identifies each object",
            "contactId",
            vec!["c-1", "c-2", "c-3"],
        ),
        (
            "a phone number, one per object",
            "phone",
            vec!["+15551110001", "+15551110002", "+15551110003"],
        ),
        (
            "a field the type declares that no ingested object carries",
            "email",
            vec![],
        ),
    ];

    for (case, attribute, expected) in rows {
        let body = page(&emulator, "attrvaldom", "Contact_Record", attribute, "").await;
        let reported: BTreeSet<String> = reported_values(&body).into_iter().collect();
        let wanted: BTreeSet<String> = expected.iter().map(|value| (*value).to_string()).collect();
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected the values {wanted:?} for {attribute}, got {body:?}"
        );
        assert_eq!(
            reported_values(&body).len(),
            reported.len(),
            "case {case:?}: no value may be reported twice, got {body:?}"
        );
        assert!(
            reported_instants(&body)
                .iter()
                .all(|instant| *instant > 0.0),
            "case {case:?}: every item must carry the instant its value was updated, \
             got {body:?}"
        );
        assert!(
            body.get("NextToken").is_none() || body["NextToken"].is_null(),
            "case {case:?}: a page holding every value hands back no token, got {body:?}"
        );
    }
}

/// The values of one attribute are reported most recently updated first, and a value two
/// objects carry reports the LATER of their instants. One page at a time, resumable only
/// through a token this store issued.
#[tokio::test]
async fn attribute_values_are_ordered_and_paged_by_when_they_were_updated() {
    let emulator = Emulator::new();
    emulator.create_domain("attrordedom", 90).await;
    put_contact_type(&emulator, "attrordedom", "Contact_Record", true).await;
    let keys: Vec<String> = {
        let mut keys = Vec::new();
        for object in contact_records() {
            keys.push(ingest(&emulator, "attrordedom", "Contact_Record", &object).await);
        }
        keys
    };

    // Age the three stored objects apart through the SAME shared engine the router handed
    // the service: the instants are what the order under test is taken from, and three
    // calls made in one second would report one instant.
    let now = SystemTime::now();
    let ages = [
        Duration::from_secs(300),
        Duration::from_secs(200),
        Duration::from_secs(100),
    ];
    {
        let state = service_state(&*emulator.engine).expect("the service's store");
        let mut store = state.lock();
        let domain = store
            .domain_mut(REGION, "attrordedom")
            .expect("the domain created above");
        for (unique_key, age) in keys.iter().zip(ages) {
            let stored = domain
                .profile_objects
                .iter_mut()
                .find(|((_, _, key), _)| key == unique_key)
                .map(|(_, stored)| stored)
                .unwrap_or_else(|| panic!("the object {unique_key} ingested above is stored"));
            stored.last_updated_at = now - age;
        }
    }

    // `city` is "Seattle" on the first two objects and "Boston" on the third, so the two
    // distinct values are ordered by the most recent sighting of each: Boston at 100s ago,
    // then Seattle at 200s ago (its later of 300s and 200s).
    let body = page(&emulator, "attrordedom", "Contact_Record", "city", "").await;
    assert_eq!(
        reported_values(&body),
        vec!["Boston".to_string(), "Seattle".to_string()],
        "the more recently updated value comes first, got {body:?}"
    );
    assert_eq!(
        reported_instants(&body),
        vec![
            epoch_seconds(now - Duration::from_secs(100)),
            epoch_seconds(now - Duration::from_secs(200)),
        ],
        "a value two objects carry reports the later of their instants, got {body:?}"
    );

    // One value per page: the first page stops after Boston and hands back the token the
    // second resumes at, which stops at the last value and hands back none.
    let first = page(
        &emulator,
        "attrordedom",
        "Contact_Record",
        "city",
        "?max-results=1",
    )
    .await;
    assert_eq!(
        reported_values(&first),
        vec!["Boston".to_string()],
        "a page of one holds one value, got {first:?}"
    );
    let token = first
        .get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("an unfinished page hands back a token, got {first:?}"))
        .to_string();
    let second = page(
        &emulator,
        "attrordedom",
        "Contact_Record",
        "city",
        &format!("?max-results=1&next-token={token}"),
    )
    .await;
    assert_eq!(
        reported_values(&second),
        vec!["Seattle".to_string()],
        "the second page resumes where the first stopped, got {second:?}"
    );
    assert!(
        second.get("NextToken").is_none() || second["NextToken"].is_null(),
        "the last page hands back no token, got {second:?}"
    );

    // A token this store never issued is refused rather than resumed at a position it
    // never offered.
    let (status, body) = list_values(
        &emulator,
        "attrordedom",
        "Contact_Record",
        "city",
        "?next-token=deadbeef",
    )
    .await;
    assert_eq!(
        (status, error_code(&body)),
        (400, "BadRequestException"),
        "a token this store did not issue is refused, got {status} {body:?}"
    );
}

/// Every page of a listing walks the values in the order the page cursors encode, so a
/// paged walk reports each value exactly once and terminates — including when two values'
/// instants fall inside the SAME reported second, which is the granularity a `timestamp`
/// of this service travels at.
#[tokio::test]
async fn a_paged_walk_reports_each_value_once_and_terminates() {
    let emulator = Emulator::new();
    emulator.create_domain("attrpagedom", 90).await;
    put_contact_type(&emulator, "attrpagedom", "Contact_Record", true).await;
    let mut keys = Vec::new();
    for object in contact_records() {
        keys.push(ingest(&emulator, "attrpagedom", "Contact_Record", &object).await);
    }

    // The three objects are stamped inside one second, a different nanosecond each: the
    // sub-second part is not reported, so it must not decide the order a page is cut at
    // either. The nanoseconds are chosen so the value that sorts LAST alphabetically holds
    // the latest of them, which is where an order finer than the cursor would disagree
    // with the order a page resumes in.
    let second = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let nanos = [
        Duration::from_nanos(1),
        Duration::from_nanos(999_999_999),
        Duration::from_nanos(500_000_000),
    ];
    {
        let state = service_state(&*emulator.engine).expect("the service's store");
        let mut store = state.lock();
        let domain = store
            .domain_mut(REGION, "attrpagedom")
            .expect("the domain created above");
        for (unique_key, offset) in keys.iter().zip(nanos) {
            let stored = domain
                .profile_objects
                .iter_mut()
                .find(|((_, _, key), _)| key == unique_key)
                .map(|(_, stored)| stored)
                .unwrap_or_else(|| panic!("the object {unique_key} ingested above is stored"));
            stored.last_updated_at = second + offset;
        }
    }

    // A page of one at a time, following each token until the listing hands back none.
    // The walk is bounded: a token that does not advance would otherwise loop for ever.
    let mut walked: Vec<String> = Vec::new();
    let mut query = "?max-results=1".to_string();
    for step in 0..10 {
        let body = page(&emulator, "attrpagedom", "Contact_Record", "city", &query).await;
        walked.extend(reported_values(&body));
        match body.get("NextToken").and_then(Value::as_str) {
            Some(token) => query = format!("?max-results=1&next-token={token}"),
            None => break,
        }
        assert!(
            step < 9,
            "the paged walk must terminate, got {walked:?} after {step} page(s)"
        );
    }

    let distinct: BTreeSet<String> = walked.iter().cloned().collect();
    assert_eq!(
        (walked.len(), distinct.clone()),
        (
            2,
            ["Boston".to_string(), "Seattle".to_string()]
                .into_iter()
                .collect()
        ),
        "a paged walk reports each distinct value exactly once, got {walked:?}"
    );
}

/// The refusals: a name the object type declares no field for — including a field another
/// object type of the same domain declares — and a domain or object type the store does
/// not hold.
#[tokio::test]
async fn the_listing_refuses_an_attribute_no_field_of_the_object_type_declares() {
    let emulator = Emulator::new();
    emulator.create_domain("attrrefusedom", 90).await;
    put_contact_type(&emulator, "attrrefusedom", "Contact_Record", true).await;
    // A second object type of the same domain, declaring a field the first does not.
    put_object_type(
        &emulator,
        "attrrefusedom",
        "Order_Record",
        json!({
            "Description": "an order record",
            "AllowProfileCreation": false,
            "Fields": {
                "orderTotal": {
                    "ContentType": "NUMBER",
                    "Source": "_source.orderTotal",
                    "Target": "_profile.Attributes.orderTotal",
                },
            },
        }),
    )
    .await;

    // Each row is one (object type, attribute) pair and the answer it must get: a field of
    // the type named is served, any other name is refused.
    let rows: Vec<(&str, &str, &str, u16)> = vec![
        (
            "a name no object type of the domain declares",
            "Contact_Record",
            "colour",
            400,
        ),
        (
            "a field another object type declares",
            "Contact_Record",
            "orderTotal",
            400,
        ),
        (
            "a field of the object type named, carried by no object yet",
            "Order_Record",
            "orderTotal",
            200,
        ),
        (
            "a field of the object type named",
            "Contact_Record",
            "city",
            200,
        ),
        (
            "a key name of the object type, which is no field of it",
            "Contact_Record",
            "_phone",
            400,
        ),
    ];

    for (case, object_type, attribute, expected_status) in rows {
        let (status, body) =
            list_values(&emulator, "attrrefusedom", object_type, attribute, "").await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} {body:?}"
        );
        if expected_status == 400 {
            assert_eq!(
                (error_code(&body), error_message(&body)),
                (
                    "BadRequestException",
                    format!(
                        "Attribute {attribute} not found for ObjectType {object_type} \
                         and Domain attrrefusedom"
                    )
                    .as_str()
                ),
                "case {case:?}: expected the undeclared-attribute refusal, got {body:?}"
            );
        }
    }

    // A domain, and an object type within it, the store does not hold.
    let absent: Vec<(&str, &str, &str, &str)> = vec![
        (
            "a domain that is not stored",
            "nosuchdomain",
            "Contact_Record",
            "Domain nosuchdomain is not found",
        ),
        (
            "an object type the domain does not hold",
            "attrrefusedom",
            "Never_Defined",
            "ObjectType Never_Defined not found",
        ),
    ];
    for (case, domain, object_type, expected_message) in absent {
        let (status, body) = list_values(&emulator, domain, object_type, "city", "").await;
        assert_eq!(
            (status, error_code(&body), error_message(&body)),
            (404, "ResourceNotFoundException", expected_message),
            "case {case:?}: expected the absent-resource refusal, got {status} {body:?}"
        );
    }
}
