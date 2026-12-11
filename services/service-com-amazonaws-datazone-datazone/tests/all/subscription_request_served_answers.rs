// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what the ANSWERS of the DataZone subscription flow carry: the
//! status a created request is served with, the subscribed listing's glossary-term
//! projection, the name the reader gives the user that made the ask, the repeat of a
//! decision already recorded, and the miss an access identifier nothing holds is answered
//! with.
//!
//! Every assertion is made on the HTTP answer only — a handler that answered from a
//! hardcoded value instead of from the store fails here. One FIXTURE seam reaches into a
//! store, the shared helper every suite that needs a project the caller does not own uses
//! ([`crate::harness::attribute_project_to`]), because a project is attributed to the user
//! that created it and this emulator authenticates every caller as one user. Nothing is
//! ASSERTED from a store.
//!
//! The rules under test, each asserted over a TABLE of inputs:
//!
//! 1. `CreateSubscriptionRequest` MINTS a request, so the ask is served `201 Created`.
//! 2. A subscribed asset listing reports `glossaryTerms` as a LIST: the terms the published
//!    entity attached, each with the name and short description the term's own record
//!    carries, and the EMPTY list where it attached none — never a missing member, so a
//!    consumer iterating them iterates zero times instead of finding nothing there. The
//!    create and the reader report the one projection.
//! 3. `GetSubscriptionRequestDetails` names the user that made the ask under `creatorName`,
//!    the display name of that user's own stored profile, as often as it is asked.
//! 4. A decision operation asked for the decision its request already carries REPEATS it:
//!    both are `@idempotent` (smithy_query
//!    operation="AcceptSubscriptionRequest,RejectSubscriptionRequest"), so the answer is the
//!    record the first decision left, no second access is granted, and only the OPPOSITE
//!    decision is refused.
//! 5. An access identifier the domain holds no subscription for is a miss, answered with
//!    the service's own wording by every operation that resolves one.

use crate::harness::{attribute_project_to, Emulator};
use serde_json::{json, Value};
use std::sync::Arc;

/// The DataZone user every call here is attributed to, read from the service's own
/// constant so a drift between it and the value on the wire fails here.
const CALLER: &str = service_com_amazonaws_datazone_datazone::state::CALLER_USER_PROFILE_ID;

/// How that user is NAMED: the name of the IAM principal its profile is for, read from the
/// tree's single definition of that principal rather than spelled here.
const CALLER_DISPLAY_NAME: &str = ::service_common::caller_principal::AMBIENT_USER_NAME;

/// A `UserProfileId`-shaped id of some OTHER DataZone user: who a producing project the
/// caller does not own belongs to, so an ask made here awaits a decision.
const ANOTHER_OWNER: &str = "c3d4e5f6-1a2b-4c3d-8e9f-0a1b2c3d4e5f";

/// The `ResourceNotFoundException` message DataZone answers for an access it cannot find.
///
/// The recorded wording, spelled out here rather than read from the service's constant:
/// the text itself is the requirement, so a change to it has to fail this test.
const SUBSCRIPTION_NOT_FOUND: &str = "subscription entity not found";

/// A member of a body as a string, or `"<absent>"` so a message says which member was
/// missing.
fn member(body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or("<absent>")
        .to_string()
}

/// The value at `path` of `body`, or `Value::Null`.
fn at(body: &Value, path: &[&str]) -> Value {
    let mut cursor = body;
    for step in path {
        match cursor.get(step) {
            Some(next) => cursor = next,
            None => return Value::Null,
        }
    }
    cursor.clone()
}

/// The one subscribed listing a request reports.
fn subscribed_listing(body: &Value) -> Value {
    body.get("subscribedListings")
        .and_then(Value::as_array)
        .and_then(|listings| listings.first())
        .cloned()
        .unwrap_or(Value::Null)
}

/// Create a glossary owned by `project` and answer its id.
async fn glossary(dz: &Emulator, domain: &str, project: &str, name: &str) -> String {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/glossaries"),
            Some(json!({ "name": name, "owningProjectIdentifier": project })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating glossary {name:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
    created.s("id")
}

/// Create one glossary term and answer its id.
async fn term(
    dz: &Emulator,
    domain: &str,
    glossary: &str,
    name: &str,
    short_description: &str,
) -> String {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/glossary-terms"),
            Some(json!({
                "glossaryIdentifier": glossary,
                "name": name,
                "shortDescription": short_description,
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating term {name:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
    created.s("id")
}

/// Create an asset type owned by `producer`.
async fn asset_type(dz: &Emulator, domain: &str, producer: &str, name: &str) {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/asset-types"),
            Some(json!({
                "name": name,
                "owningProjectIdentifier": producer,
                "formsInput": {},
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating asset type {name:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
}

/// Create an asset of type `type_identifier` attaching `terms`, publish it, and answer the
/// listing that records it.
async fn published_listing(
    dz: &Emulator,
    domain: &str,
    producer: &str,
    type_identifier: &str,
    name: &str,
    terms: &[String],
) -> String {
    let mut body = json!({
        "name": name,
        "typeIdentifier": type_identifier,
        "owningProjectIdentifier": producer,
    });
    if !terms.is_empty() {
        body["glossaryTerms"] = json!(terms);
    }
    let created = dz
        .call("POST", &format!("/v2/domains/{domain}/assets"), Some(body))
        .await;
    assert_eq!(
        created.status, 201,
        "creating asset {name:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
    let published = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/listings/change-set"),
            Some(json!({
                "entityIdentifier": created.s("id"),
                "entityType": "ASSET",
                "action": "PUBLISH",
            })),
        )
        .await;
    assert_eq!(
        published.status, 200,
        "publishing asset {name:?}: expected 200, got {} {:?}",
        published.status, published.body
    );
    published.s("listingId")
}

/// Ask for access to `listing` for the project `principal`.
async fn ask(
    dz: &Emulator,
    domain: &str,
    listing: &str,
    principal: Value,
    reason: &str,
) -> crate::harness::Answer {
    dz.call(
        "POST",
        &format!("/v2/domains/{domain}/subscription-requests"),
        Some(json!({
            "subscribedPrincipals": [principal],
            "subscribedListings": [{ "identifier": listing }],
            "requestReason": reason,
        })),
    )
    .await
}

/// One published entity and the glossary-term projection its subscribed listing owes.
struct TermCase {
    label: &'static str,
    /// The terms the published entity attaches, as (name, short description) pairs.
    terms: Vec<(&'static str, &'static str)>,
    /// Which arm of the modelled `SubscribedPrincipalInput` union the ask names.
    principal: &'static str,
}

/// The rows differ along what the rules generalise over: how many terms the published
/// entity attaches (none, one, several) and which principal arm the access is asked for.
fn term_cases() -> Vec<TermCase> {
    vec![
        TermCase {
            label: "an entity attaching no term at all, asked for a project",
            terms: Vec::new(),
            principal: "project",
        },
        TermCase {
            label: "an entity attaching one term, asked for a project",
            terms: vec![("revenue", "money taken in")],
            principal: "project",
        },
        TermCase {
            label: "an entity attaching three terms, asked for an IAM principal",
            terms: vec![
                ("orders", "what a customer bought"),
                ("regions", "where they bought it"),
                ("quarter", "when they bought it"),
            ],
            principal: "iam",
        },
    ]
}

#[tokio::test]
async fn a_created_request_is_served_as_created_and_projects_the_listings_terms() {
    let dz = Emulator::new();
    let domain = dz.available_domain("served-subscription-answers").await;
    let producer = dz.project(&domain, "producer").await;
    let consumer = dz.project(&domain, "consumer").await;
    let book = glossary(&dz, &domain, &producer, "the business glossary").await;
    let role = format!(
        "arn:aws:iam::{}:role/DataZoneConsumer",
        engine::emulator_account_id()
    );

    for (index, case) in term_cases().into_iter().enumerate() {
        // The terms this row's entity attaches, each created in the domain's glossary so
        // the projection has a record to resolve its name and description from.
        let mut attached: Vec<String> = Vec::new();
        for (name, short_description) in &case.terms {
            attached.push(
                term(
                    &dz,
                    &domain,
                    &book,
                    &format!("{name}-{index}"),
                    short_description,
                )
                .await,
            );
        }
        let type_name = format!("ServedType{index}");
        asset_type(&dz, &domain, &producer, &type_name).await;
        let listing = published_listing(
            &dz,
            &domain,
            &producer,
            &type_name,
            &format!("served-asset-{index}"),
            &attached,
        )
        .await;
        let principal = match case.principal {
            "iam" => json!({ "iam": { "identifier": role } }),
            _ => json!({ "project": { "identifier": consumer } }),
        };

        // Rule 1: the create MINTS a request, so it is served 201 Created.
        let created = ask(&dz, &domain, &listing, principal, "the served ask").await;
        assert_eq!(
            created.status, 201,
            "case {:?}: a created subscription request is served 201, got {} {:?}",
            case.label, created.status, created.body
        );

        // Rule 2: the terms the entity attached, in the order it attached them, each with
        // the name and short description its own record carries — and the EMPTY list where
        // it attached none.
        let expected_terms: Vec<Value> = case
            .terms
            .iter()
            .map(|(name, short_description)| {
                json!({
                    "name": format!("{name}-{index}"),
                    "shortDescription": short_description,
                })
            })
            .collect();
        let reported = subscribed_listing(&created.body);
        assert_eq!(
            at(&reported, &["item", "assetListing", "glossaryTerms"]),
            json!(expected_terms),
            "case {:?}: the subscribed listing's glossary terms, got {reported:?}",
            case.label
        );

        // Rule 3, and the round trip: the reader reports the same projection and names the
        // user that made the ask — which the create does not report.
        let id = created.s("id");
        let request_uri = format!("/v2/domains/{domain}/subscription-requests/{id}");
        assert_eq!(
            created.body.get("creatorName"),
            None,
            "case {:?}: the create reports no creator name, got {:?}",
            case.label,
            created.body
        );
        for look in ["the first read", "a second read"] {
            let read = dz.call("GET", &request_uri, None).await;
            assert_eq!(
                read.status, 200,
                "case {:?}: {look} of the request: expected 200, got {} {:?}",
                case.label, read.status, read.body
            );
            assert_eq!(
                member(&read.body, "creatorName"),
                CALLER_DISPLAY_NAME,
                "case {:?}: {look} names the user that made the ask, got {:?}",
                case.label,
                read.body
            );
            assert_eq!(
                at(
                    &subscribed_listing(&read.body),
                    &["item", "assetListing", "glossaryTerms"]
                ),
                json!(expected_terms),
                "case {:?}: {look} reports the same terms as the create, got {:?}",
                case.label,
                read.body
            );
        }
    }
}

/// The subscriptions the domain reports for one request, through the wire call that names
/// them.
async fn accesses_of(dz: &Emulator, domain: &str, request: &str) -> Vec<Value> {
    let listed = dz
        .call(
            "GET",
            &format!(
                "/v2/domains/{domain}/subscriptions?subscriptionRequestIdentifier={request}"
            ),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "listing the accesses of {request}: expected 200, got {} {:?}",
        listed.status, listed.body
    );
    listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

#[tokio::test]
async fn a_repeated_decision_reports_the_one_already_recorded() {
    // The rows span both decisions: each is asked for twice on a request of its own, and
    // the row carries the status it records, the comment the FIRST call made it with and
    // how many accesses that decision grants.
    let rows: Vec<(&str, &str, &str, &str, usize)> = vec![
        (
            "an accept asked for twice",
            "accept",
            "ACCEPTED",
            "the access is granted",
            1,
        ),
        (
            "a reject asked for twice",
            "reject",
            "REJECTED",
            "the access is refused",
            0,
        ),
    ];
    // The members a decided request is reported with, which a repeat may not change.
    let reported = [
        "id",
        "domainId",
        "status",
        "requestReason",
        "createdAt",
        "createdBy",
        "updatedAt",
        "updatedBy",
        "reviewerId",
        "decisionComment",
    ];

    for (index, (label, decision, expect_status, comment, accesses)) in
        rows.into_iter().enumerate()
    {
        let (dz, engine) = Emulator::with_engine();
        let domain = dz.available_domain(&format!("repeated-decision-{index}")).await;
        let producer = dz.project(&domain, "producer").await;
        let consumer = dz.project(&domain, "consumer").await;
        let type_name = "DecidedType";
        asset_type(&dz, &domain, &producer, type_name).await;
        let listing = published_listing(
            &dz,
            &domain,
            &producer,
            type_name,
            "decided-asset",
            &Vec::new(),
        )
        .await;
        // The asker does not own the producing project, so the ask awaits a decision.
        hand_to_another_owner(&engine, &domain, &producer);

        let created = ask(
            &dz,
            &domain,
            &listing,
            json!({ "project": { "identifier": consumer } }),
            "the ask a decision is taken on twice",
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {label:?}: the fixture's ask: got {} {:?}",
            created.status, created.body
        );
        let id = created.s("id");
        assert_eq!(
            member(&created.body, "status"),
            "PENDING",
            "case {label:?}: the fixture's ask awaits a decision, got {:?}",
            created.body
        );

        let decision_uri =
            format!("/v2/domains/{domain}/subscription-requests/{id}/{decision}");
        let first = dz
            .call("PUT", &decision_uri, Some(json!({ "decisionComment": comment })))
            .await;
        assert_eq!(
            first.status, 200,
            "case {label:?}: the first {decision}: got {} {:?}",
            first.status, first.body
        );
        assert_eq!(
            (
                member(&first.body, "status"),
                member(&first.body, "reviewerId"),
                member(&first.body, "decisionComment"),
            ),
            (
                expect_status.to_string(),
                CALLER.to_string(),
                comment.to_string()
            ),
            "case {label:?}: the decision records its status, reviewer and comment, got {:?}",
            first.body
        );
        let granted = accesses_of(&dz, &domain, &id).await;
        assert_eq!(
            granted.len(),
            accesses,
            "case {label:?}: what the decision granted, got {granted:?}"
        );

        // Rule 4: the SAME decision again asks for nothing that is not already so, so it
        // is answered with the record the first one left — the comment this call carries
        // is not recorded over it — and it grants nothing further.
        let repeated = dz
            .call(
                "PUT",
                &decision_uri,
                Some(json!({ "decisionComment": "a second opinion" })),
            )
            .await;
        assert_eq!(
            repeated.status, 200,
            "case {label:?}: a repeated {decision}: got {} {:?}",
            repeated.status, repeated.body
        );
        for name in reported {
            assert_eq!(
                repeated.body.get(name),
                first.body.get(name),
                "case {label:?}: the repeated {decision} reports the recorded {name}, got {:?}",
                repeated.body
            );
        }
        assert_eq!(
            accesses_of(&dz, &domain, &id).await,
            granted,
            "case {label:?}: the repeated {decision} granted nothing further"
        );

        // Only the OPPOSITE decision has none left to take.
        let opposite = if decision == "accept" {
            "reject"
        } else {
            "accept"
        };
        let refused = dz
            .call(
                "PUT",
                &format!("/v2/domains/{domain}/subscription-requests/{id}/{opposite}"),
                None,
            )
            .await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (400, "ValidationException"),
            "case {label:?}: a {opposite} on it: got {} {:?}",
            refused.status,
            refused.body
        );

        // The access the accept granted is readable, and reports the decision's own record.
        for access in &granted {
            let read = dz
                .call(
                    "GET",
                    &format!(
                        "/v2/domains/{domain}/subscriptions/{}",
                        member(access, "id")
                    ),
                    None,
                )
                .await;
            assert_eq!(
                (read.status, member(&read.body, "status")),
                (200, "APPROVED".to_string()),
                "case {label:?}: reading the access it granted, got {} {:?}",
                read.status,
                read.body
            );
        }
    }
}

/// Attribute `project` of `domain` to [`ANOTHER_OWNER`], so the calling identity does not
/// own it — the one fixture seam this suite documents at the top.
fn hand_to_another_owner(engine: &Arc<engine::InMemoryEngine>, domain: &str, project: &str) {
    attribute_project_to(engine, domain, project, ANOTHER_OWNER);
}

#[tokio::test]
async fn an_access_identifier_nothing_holds_is_a_miss_with_the_services_wording() {
    let dz = Emulator::new();
    let domain = dz.available_domain("missing-access-wording").await;
    let producer = dz.project(&domain, "producer").await;
    let type_name = "MissType";
    asset_type(&dz, &domain, &producer, type_name).await;
    let listing =
        published_listing(&dz, &domain, &producer, type_name, "miss-asset", &Vec::new()).await;
    // A subscription REQUEST is not a subscription, so its own id names no access either:
    // an identifier that resolves to another kind of record is as absent as one nothing
    // created.
    let request = ask(
        &dz,
        &domain,
        &listing,
        json!({ "project": { "identifier": producer } }),
        "an ask whose id is not an access",
    )
    .await;
    assert_eq!(
        request.status, 201,
        "the fixture's ask: got {} {:?}",
        request.status, request.body
    );

    // The rows span the identifiers `SubscriptionId`'s pattern admits — its shortest, a
    // middling one, the longest, and one that names a record of another kind — against
    // every operation that resolves an access.
    let identifiers: Vec<(&str, String)> = vec![
        ("the shortest id the model admits", "a".to_string()),
        ("an id nothing created", "no-such-subscription".to_string()),
        ("the longest id the model admits", "s".repeat(36)),
        ("the id of a subscription REQUEST", request.s("id")),
    ];
    let readers: Vec<(&str, &str, &str)> = vec![
        ("GetSubscription", "GET", ""),
        ("RevokeSubscription", "PUT", "/revoke"),
    ];

    for (what, identifier) in &identifiers {
        for (operation, method, suffix) in &readers {
            let answer = dz
                .call(
                    method,
                    &format!("/v2/domains/{domain}/subscriptions/{identifier}{suffix}"),
                    None,
                )
                .await;
            assert_eq!(
                (
                    answer.status,
                    answer.error_code.as_str(),
                    member(&answer.body, "message")
                ),
                (
                    404,
                    "ResourceNotFoundException",
                    SUBSCRIPTION_NOT_FOUND.to_string()
                ),
                "case {what:?} on {operation}: expected 404 ResourceNotFoundException \
                 {SUBSCRIPTION_NOT_FOUND:?}, got {} {:?}",
                answer.status,
                answer.body
            );
        }
    }
}
