// SPDX-License-Identifier: CC0-1.0

//! The `defaultSubscribedLocation` of a subscription request: where the grants of that
//! request are fulfilled by default.
//!
//! RULE: the account and Region a subscription request is asked with are RECORDED on that
//! request, and every operation that reports the request — or the subscription its
//! acceptance materialises — reports them back unchanged, for as long as the record
//! stands; a request asked with no location reports none, which is the in-place default
//! ("If you don't specify a location, the grant is fulfilled in place, in the same account
//! and Region as the published resource", smithy_query shape="SubscribedLocation"). The
//! location is only ever ASKED FOR: no modelled input member carries one on a decision, an
//! update or a subscription (smithy_query
//! operation="CreateSubscriptionRequest,AcceptSubscriptionRequest,UpdateSubscriptionRequest,RevokeSubscription"),
//! so nothing after the create may change what is reported.
//!
//! Every case drives the service over a real `restJson1` request and asserts on the
//! response body alone, so a handler reporting a location it did not persist fails here.

use crate::harness::Emulator;
use crate::subscription_request_decisions::publish_asset_listing;
use serde_json::{json, Value};
use std::sync::Arc;

/// A `UserProfileId`-shaped id (smithy_query shape="UserProfileId") of some OTHER DataZone
/// user: the producing project is handed to it so every ask made here awaits a decision,
/// which is what lets a case take one.
const ANOTHER_OWNER: &str = "d4e5f6a7-8b9c-4d1e-8f2a-3b4c5d6e7f80";

/// One `defaultSubscribedLocation` a request may be asked with, and the label a failing
/// assertion names it by.
struct LocationCase {
    label: &'static str,
    /// The member the `CreateSubscriptionRequest` body carries, absent when the ask names
    /// no location at all.
    asked: Option<Value>,
}

/// The rows span what the rule generalises over: whether a location is asked for at all,
/// and — where one is — the account ids and Regions the modelled shape admits.
///
/// `SubscribedLocation.accountId` is `AwsAccountId`, `^\d{12}$`, and `region` is
/// `AwsRegion`, `^[a-z]{2}-[a-z]{4,10}-\d$` (smithy_query shape="SubscribedLocation"), so
/// the rows carry a leading-zero account id and an all-nines one, and Regions whose middle
/// segment sits at each published bound of that pattern, 4 and 10.
fn location_cases() -> Vec<LocationCase> {
    vec![
        LocationCase {
            label: "no location asked for, so the grants are fulfilled in place",
            asked: None,
        },
        LocationCase {
            label: "an account id with a leading zero, a Region at the pattern's shortest \
                    middle segment",
            asked: Some(json!({ "accountId": "012345678901", "region": "us-east-1" })),
        },
        LocationCase {
            label: "an all-nines account id, a nine-letter middle segment",
            asked: Some(json!({ "accountId": "999999999999", "region": "ap-southeast-3" })),
        },
        LocationCase {
            label: "a Region at the pattern's longest middle segment",
            asked: Some(json!({ "accountId": "100000000001", "region": "eu-centralxyz-9" })),
        },
    ]
}

/// The `defaultSubscribedLocation` of a response body, or `Value::Null` so a failing
/// assertion says the member was missing.
fn reported(body: &Value) -> Value {
    body.get("defaultSubscribedLocation")
        .cloned()
        .unwrap_or(Value::Null)
}

/// What the rule says a response must report for a request asked with `asked`: the
/// location as asked for, or nothing at all.
fn expected(asked: &Option<Value>) -> Value {
    asked.clone().unwrap_or(Value::Null)
}

/// A domain with a producing project the CALLER does not own and a consuming project,
/// so every ask made in it awaits a decision.
async fn catalog(dz: &Emulator, engine: &Arc<engine::InMemoryEngine>, name: &str) -> (String, String, String) {
    let domain = dz.available_domain(name).await;
    let producer = dz.project(&domain, "producer").await;
    let consumer = dz.project(&domain, "consumer").await;
    crate::harness::attribute_project_to(engine, &domain, &producer, ANOTHER_OWNER);
    (domain, producer, consumer)
}

/// Ask for access to a listing of its own, carrying `asked` when the case names one, and
/// answer the whole `CreateSubscriptionRequest` response.
async fn ask(
    dz: &Emulator,
    domain: &str,
    producer: &str,
    consumer: &str,
    asset_type: &str,
    asked: &Option<Value>,
) -> crate::harness::Answer {
    let (_, listing) = publish_asset_listing(dz, domain, producer, asset_type).await;
    let mut body = json!({
        "subscribedPrincipals": [{ "project": { "identifier": consumer } }],
        "subscribedListings": [{ "identifier": listing }],
        "requestReason": "the consumer asks for the published asset",
    });
    if let Some(location) = asked {
        body["defaultSubscribedLocation"] = location.clone();
    }
    dz.call(
        "POST",
        &format!("/v2/domains/{domain}/subscription-requests"),
        Some(body),
    )
    .await
}

#[tokio::test]
async fn the_asked_default_location_is_reported_by_every_reader_of_the_request() {
    let (dz, engine) = Emulator::with_engine();
    let (domain, producer, consumer) = catalog(&dz, &engine, "default-location-domain").await;

    for (index, case) in location_cases().into_iter().enumerate() {
        let asset_type = format!("DefaultLocationType{index}");
        let created = ask(&dz, &domain, &producer, &consumer, &asset_type, &case.asked).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201, got {} {:?}",
            case.label, created.status, created.body
        );
        assert_eq!(
            reported(&created.body),
            expected(&case.asked),
            "case {:?}: the create reports the location asked for, got {:?}",
            case.label,
            created.body
        );
        let request = created.s("id");

        // The READER answers the same record, as often as it is asked: a read reports the
        // location and changes nothing about it.
        for look in 1..=2 {
            let read = dz
                .call(
                    "GET",
                    &format!("/v2/domains/{domain}/subscription-requests/{request}"),
                    None,
                )
                .await;
            assert_eq!(
                read.status, 200,
                "case {:?}: read {look} of the request: expected 200, got {} {:?}",
                case.label, read.status, read.body
            );
            assert_eq!(
                reported(&read.body),
                expected(&case.asked),
                "case {:?}: read {look} reports the location asked for, got {:?}",
                case.label,
                read.body
            );
        }

        // The DECISION reports the request it decided, location included.
        let accepted = dz
            .call(
                "PUT",
                &format!("/v2/domains/{domain}/subscription-requests/{request}/accept"),
                None,
            )
            .await;
        assert_eq!(
            accepted.status, 200,
            "case {:?}: accepting the ask: expected 200, got {} {:?}",
            case.label, accepted.status, accepted.body
        );
        assert_eq!(
            reported(&accepted.body),
            expected(&case.asked),
            "case {:?}: the accept reports the location asked for, got {:?}",
            case.label,
            accepted.body
        );

        // The ACCESS the accept materialised reports the default its request asked for,
        // through the listing, the reader and the revoke alike.
        let listed = dz
            .call(
                "GET",
                &format!(
                    "/v2/domains/{domain}/subscriptions?subscriptionRequestIdentifier={request}"
                ),
                None,
            )
            .await;
        let items = listed
            .body
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            items.len(),
            1,
            "case {:?}: the accept materialised exactly one access, got {:?}",
            case.label,
            listed.body
        );
        assert_eq!(
            reported(&items[0]),
            expected(&case.asked),
            "case {:?}: the listing reports the location the request asked for, got {:?}",
            case.label,
            listed.body
        );
        let subscription = items[0]
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("<absent>")
            .to_string();

        let read_access = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/subscriptions/{subscription}"),
                None,
            )
            .await;
        assert_eq!(
            read_access.status, 200,
            "case {:?}: reading the access: expected 200, got {} {:?}",
            case.label, read_access.status, read_access.body
        );
        assert_eq!(
            reported(&read_access.body),
            expected(&case.asked),
            "case {:?}: the reader reports the location the request asked for, got {:?}",
            case.label,
            read_access.body
        );

        let revoked = dz
            .call(
                "PUT",
                &format!("/v2/domains/{domain}/subscriptions/{subscription}/revoke"),
                Some(json!({ "retainPermissions": false })),
            )
            .await;
        assert_eq!(
            revoked.status, 200,
            "case {:?}: revoking the access: expected 200, got {} {:?}",
            case.label, revoked.status, revoked.body
        );
        assert_eq!(
            reported(&revoked.body),
            expected(&case.asked),
            "case {:?}: giving the access up does not change where its grants were to be \
             fulfilled, got {:?}",
            case.label,
            revoked.body
        );
    }
}

#[tokio::test]
async fn a_rejected_request_still_reports_the_location_it_asked_for() {
    let (dz, engine) = Emulator::with_engine();
    let (domain, producer, consumer) = catalog(&dz, &engine, "rejected-location-domain").await;

    for (index, case) in location_cases().into_iter().enumerate() {
        let asset_type = format!("RejectedLocationType{index}");
        let created = ask(&dz, &domain, &producer, &consumer, &asset_type, &case.asked).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201, got {} {:?}",
            case.label, created.status, created.body
        );
        let request = created.s("id");

        let rejected = dz
            .call(
                "PUT",
                &format!("/v2/domains/{domain}/subscription-requests/{request}/reject"),
                Some(json!({ "decisionComment": "the ask is turned down" })),
            )
            .await;
        assert_eq!(
            rejected.status, 200,
            "case {:?}: rejecting the ask: expected 200, got {} {:?}",
            case.label, rejected.status, rejected.body
        );
        assert_eq!(
            reported(&rejected.body),
            expected(&case.asked),
            "case {:?}: a turned-down ask still reports the location it asked for, got {:?}",
            case.label,
            rejected.body
        );
    }
}

#[tokio::test]
async fn a_location_outside_the_modelled_class_is_refused() {
    let (dz, engine) = Emulator::with_engine();
    let (domain, producer, consumer) = catalog(&dz, &engine, "refused-location-domain").await;
    let (_, listing) = publish_asset_listing(&dz, &domain, &producer, "RefusedLocationType").await;

    // Each row is one way a `SubscribedLocation` can fail its modelled shape: an account
    // id one digit short of `^\d{12}$` and one digit long, a Region whose middle segment
    // is one letter short of `^[a-z]{2}-[a-z]{4,10}-\d$`'s minimum and one letter past its
    // maximum, a Region outside the pattern's character class, and each of the two members
    // the shape marks required left out (smithy_query shape="SubscribedLocation").
    let refusals = [
        (
            "an account id of eleven digits, one short of the pattern",
            json!({ "accountId": "01234567890", "region": "us-east-1" }),
        ),
        (
            "an account id of thirteen digits, one past the pattern",
            json!({ "accountId": "0123456789012", "region": "us-east-1" }),
        ),
        (
            "a Region whose middle segment is three letters, one short of the minimum",
            json!({ "accountId": "111122223333", "region": "us-eas-1" }),
        ),
        (
            "a Region whose middle segment is eleven letters, one past the maximum",
            json!({ "accountId": "111122223333", "region": "eu-centralxyzw-1" }),
        ),
        (
            "a Region outside the pattern's character class",
            json!({ "accountId": "111122223333", "region": "US-EAST-1" }),
        ),
        (
            "no account id, which the shape requires",
            json!({ "region": "us-east-1" }),
        ),
        (
            "no Region, which the shape requires",
            json!({ "accountId": "111122223333" }),
        ),
    ];

    for (label, location) in refusals {
        let answer = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/subscription-requests"),
                Some(json!({
                    "subscribedPrincipals": [{ "project": { "identifier": consumer } }],
                    "subscribedListings": [{ "identifier": listing }],
                    "requestReason": "the consumer asks for the published asset",
                    "defaultSubscribedLocation": location,
                })),
            )
            .await;
        assert_eq!(
            answer.status, 400,
            "case {label:?}: expected 400, got {} {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code, "ValidationException",
            "case {label:?}: expected ValidationException, got {:?} {:?}",
            answer.error_code, answer.body
        );
    }
}
