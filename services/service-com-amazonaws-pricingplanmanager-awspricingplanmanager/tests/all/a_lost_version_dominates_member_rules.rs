// SPDX-License-Identifier: CC0-1.0

//! Where a mutation's `If-Match` is weighed against the rules about everything else the
//! request carries.
//!
//! RULE: an operation that resolves a subscription under `If-Match` weighs the caller's
//! version of the record BEFORE it states any rule about the request's other members or
//! about the record's own state, and a version that is not the record's current one is a
//! value the caller must correct — the modelled business-rule class, HTTP 400
//! `ValidationException` (`smithy_query(query="operation", operation="CancelSubscription")`),
//! stating `Invalid or outdated ETag '<tag>': retrieve current ETag and retry.` with the
//! rejected tag quoted and no resource named — whatever else the request carries and whatever
//! state the record stands in, and nothing is written. Only once the caller's version has
//! been admitted are those other rules weighed, and the same request under the record's
//! current tag is then answered by the rule it actually breaks, in its own sentence.
//!
//! So a client that re-reads the subscription and retries on the business-rule class is sent
//! to do exactly that by every request that lost its version, and the conflict class is never
//! spent on one: a stale tag is never reported as a conflict with the resource's state, and a
//! request that breaks a rule about its own members is never reported as a stale tag.
//!
//! This is the `If-Match` arm of the ordering `absent_subscription_dominates_member_rules`
//! pins for the arm that cannot resolve the ARN at all. Which class each arm of that
//! two-arm refusal is answered with, across every mutator and every form of rejected tag, is
//! `precondition_failure_is_one_mapping`'s table, and the partition between the two client
//! error classes is `a_lost_version_is_the_validation_class`'s, so neither is repeated here:
//! what is pinned below is the ORDER — which of two refusals a request that would earn both
//! is answered with.
//!
//! The rows differ along what the rule generalises over: the operation, which other member
//! carries the offending value, which rule that value breaks (an entry's syntax, a set that
//! names one resource twice, a set that would lose a resource the plan family requires, a tier
//! no plan sells, the record's own status), how many entries the list carries, whether the
//! request is one the record would otherwise be ADMITTED to, and the form of the rejected tag.
//! The sentence each of those rules states belongs to the suite that owns that rule, so a row
//! asserts the class it answers in and that it is NOT either precondition sentence rather than
//! copying the wording.
//!
//! The HTTP harness, the body builder and the ARN builders are the sibling suites' — the ONE
//! harness of this crate's integration tests — so this suite adds no second copy of any of
//! them, and no row waits on wall-clock time: an instant a row needs is WRITTEN into the
//! store the handlers read.

use std::sync::Arc;

use aws_smithy_types::DateTime;
use serde_json::{json, Value};

use service_com_amazonaws_pricingplanmanager_awspricingplanmanager::state::ComAmazonawsPricingplanmanagerAwspricingplanmanagerState as ServiceState;

use super::precondition_failure_is_one_mapping::stale_tag_message;
use super::subscription_lifecycle::{create_body_naming, distribution, hosted_zone, web_acl};
use super::subscription_wire_form::{call, create, router_on, Answer};

/// The plan family whose resource composition the model documents, whose required pair every
/// row's subject covers.
const CLOUDFRONT: &str = "CloudFront";

/// An instant no run of this suite reaches, written over the instant a change being applied
/// is due to have taken effect — so the row whose subject is applying a change keeps that
/// status for as long as the row takes, however fast or slow the host runs.
const OUT_OF_REACH: i64 = 32_000_000_000;

/// What the record answers the row's request once the request carries the version the record
/// published — which is what the rejected tag below is weighed before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Control {
    /// A rule about the request's own members, or about the record's state, refuses it.
    Refused,
    /// Nothing refuses it: the request is admitted, and a request that changes nothing is a
    /// report of the record as it stands.
    Admitted,
}

/// One request asked of a stored subscription both under a version of the record that is not
/// its current one and under the version it published.
struct Row {
    case: &'static str,
    operation: &'static str,
    /// The plan tier the subject is created on.
    tier: &'static str,
    /// The resources the subject covers, the documented pair first.
    held: fn() -> Vec<String>,
    /// The request's members beyond `arn`.
    request: fn() -> Value,
    /// The resource an `AssociateResourcesToSubscription` of the harness's own adds to drive
    /// the subject into the status that refuses the row's request; `None` for a row whose
    /// request is refused by its own members instead.
    driven_by_adding: Option<fn() -> String>,
    /// What the row's request earns under the record's current version.
    control: Control,
    /// The `If-Match` the row's request is weighed against, which the subject never
    /// published: this service's own tag is a small decimal revision.
    rejected: &'static str,
}

/// The subject of one row: the state it stands in, read through the service's own reader.
struct Subject {
    router: smithy_server_runtime::MultiServiceRouter,
    arn: String,
    /// The record as a read reports it before either call of the row is made.
    body: Value,
    /// The version that read published.
    etag: String,
}

/// The rows: every mutator that resolves a subscription under `If-Match` and carries a rule
/// of its own, and the rule each one's request breaks.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a cancellation of a subscription still applying a change",
            operation: "CancelSubscription",
            tier: "PRO",
            held: || vec![distribution("E1LOSTVERSION"), web_acl("acl-lost-version")],
            request: || json!({}),
            driven_by_adding: Some(|| hosted_zone("Z1LOSTVERSION")),
            control: Control::Refused,
            rejected: "stale-etag",
        },
        Row {
            case: "an association naming a value that is no ARN at all",
            operation: "AssociateResourcesToSubscription",
            tier: "BUSINESS",
            held: || vec![distribution("E2LOSTVERSION"), web_acl("acl-no-arn")],
            request: || json!({"resourceArns": ["probe-distribution"]}),
            driven_by_adding: None,
            control: Control::Refused,
            rejected: "",
        },
        Row {
            case: "an association naming one resource twice",
            operation: "AssociateResourcesToSubscription",
            tier: "PREMIUM",
            held: || vec![distribution("E3LOSTVERSION"), web_acl("acl-twice")],
            request: || {
                json!({"resourceArns": [hosted_zone("Z3LOSTVERSION"), hosted_zone("Z3LOSTVERSION")]})
            },
            driven_by_adding: None,
            control: Control::Refused,
            rejected: "0",
        },
        Row {
            case: "an association naming the modelled maximum of malformed entries",
            operation: "AssociateResourcesToSubscription",
            tier: "PRO",
            held: || vec![distribution("E4LOSTVERSION"), web_acl("acl-ten")],
            request: || {
                // Ten entries, the modelled maximum for `resourceArns` (@length 1..10), so the
                // boundary validator admits the list and every entry is outside the form its
                // owner writes that resource type's ids in.
                let malformed: Vec<String> = (0..10)
                    .map(|index| distribution(&format!("not-a-distribution-{index}")))
                    .collect();
                json!({"resourceArns": malformed})
            },
            driven_by_adding: None,
            control: Control::Refused,
            rejected: "4096",
        },
        Row {
            case: "a disassociation taking the family's required distribution off",
            operation: "DisassociateResourcesFromSubscription",
            tier: "PREMIUM",
            held: || {
                vec![
                    distribution("E5LOSTVERSION"),
                    web_acl("acl-required"),
                    hosted_zone("Z5LOSTVERSION"),
                ]
            },
            request: || json!({"resourceArns": [distribution("E5LOSTVERSION")]}),
            driven_by_adding: None,
            control: Control::Refused,
            rejected: "ffffffffffffffffffffffffffffffff",
        },
        Row {
            // Nothing refuses this one: taking a resource the subscription does not cover off
            // it removes nothing, so the lost version is weighed before a request the record
            // would otherwise be admitted to.
            case: "a disassociation naming a resource the subscription does not cover",
            operation: "DisassociateResourcesFromSubscription",
            tier: "PRO",
            held: || {
                vec![
                    distribution("E7LOSTVERSION"),
                    web_acl("acl-uncovered"),
                    hosted_zone("Z7LOSTVERSION"),
                ]
            },
            request: || json!({"resourceArns": [hosted_zone("Z7UNCOVERED")]}),
            driven_by_adding: None,
            control: Control::Admitted,
            rejected: "not-a-revision",
        },
        Row {
            case: "an update to a tier no plan of the family sells",
            operation: "UpdateSubscription",
            tier: "PRO",
            held: || vec![distribution("E6LOSTVERSION"), web_acl("acl-tier")],
            request: || json!({"planTier": "PLATINUM"}),
            driven_by_adding: None,
            control: Control::Refused,
            rejected: "1.0",
        },
    ]
}

/// Stand up `row`'s subject on a store of its own and bring it into the state the row is
/// about, reporting it as the service's own reader sees it.
async fn stand_up(row: &Row) -> Subject {
    let case = row.case;
    // A store of its own per row: a resource is covered by at most one subscription, so rows
    // naming resources of their own are independent accounts rather than one.
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(Arc::clone(&engine));
    let held = (row.held)();
    let created = create(
        &router,
        create_body_naming(CLOUDFRONT, row.tier, &held, Some("IMMEDIATE")),
    )
    .await;
    let arn = created.string("arn");

    if let Some(joining) = row.driven_by_adding {
        let applying = call(
            &router,
            "AssociateResourcesToSubscription",
            json!({"arn": arn.clone(), "resourceArns": [joining()]}),
            Some(&created.require_etag(case)),
        )
        .await;
        assert_eq!(
            (applying.status, applying.string("status")),
            (200, "SYNC_IN_PROGRESS".to_string()),
            "case {case:?}: the change must be accepted and be applying, got {} {:?}",
            applying.status,
            applying.body
        );
        // The instant the change is due to have taken effect, pushed out of reach: the row
        // is about a record that is still applying one, and no amount of time the host
        // spends on the row may settle it.
        let state = engine.state::<ServiceState>();
        let mut store = state.lock();
        let record = store
            .subscriptions
            .get_mut(&arn)
            .unwrap_or_else(|| panic!("case {case:?}: the subscription is stored"));
        assert!(
            record.sync_completes_at.is_some(),
            "case {case:?}: a record applying a change carries the instant it is due"
        );
        record.sync_completes_at = Some(DateTime::from_secs(OUT_OF_REACH));
    }

    let standing = call(&router, "GetSubscription", json!({"arn": arn.clone()}), None).await;
    assert_eq!(
        standing.status, 200,
        "case {case:?}: the subject must be readable, got {} {:?}",
        standing.status, standing.body
    );
    let etag = standing.require_etag(case);
    assert_ne!(
        etag, row.rejected,
        "case {case:?}: the rejected tag must differ from the record's current one"
    );

    Subject {
        router,
        arn,
        body: standing.body,
        etag,
    }
}

/// The row's request under `if_match`.
async fn ask(subject: &Subject, row: &Row, if_match: &str) -> Answer {
    let mut body = (row.request)();
    body["arn"] = json!(subject.arn.clone());
    call(&subject.router, row.operation, body, Some(if_match)).await
}

/// The ORDER: one and the same request is the lost version under a tag the record never
/// published — quoting that tag and nothing else — and the rule it really breaks once it
/// carries the record's current version. Neither answer writes.
#[tokio::test]
async fn a_lost_version_is_answered_before_every_other_rule_of_the_request() {
    for row in rows() {
        let case = row.case;
        let subject = stand_up(&row).await;

        // The caller's version first: the rejected tag is what answers, in the class a
        // caller corrects its own input on, naming no resource and publishing no tag.
        let lost = ask(&subject, &row, row.rejected).await;
        assert_eq!(
            (lost.status, lost.error_code.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: a lost version is 400 ValidationException, got {} {:?}",
            lost.status,
            lost.body
        );
        assert_eq!(
            lost.message(case),
            stale_tag_message(row.rejected),
            "case {case:?}: unexpected message for {:?}",
            lost.body
        );
        assert_eq!(
            lost.opt_string("resourceId"),
            None,
            "case {case:?}: the value that failed validation is a request header, which names \
             no resource, got {:?}",
            lost.body
        );
        assert_eq!(
            lost.etag, None,
            "case {case:?}: a refused mutation publishes no version, got {:?}",
            lost.etag
        );

        // The identical request under the version the record published: the rule it really
        // breaks answers it, in its own sentence — neither precondition sentence — or, where
        // no rule refuses it, the operation itself does.
        let answered = ask(&subject, &row, &subject.etag).await;
        match row.control {
            Control::Refused => {
                assert_eq!(
                    (answered.status, answered.error_code.as_deref()),
                    (400, Some("ValidationException")),
                    "case {case:?}: the rule the request breaks is 400 ValidationException, got \
                     {} {:?}",
                    answered.status,
                    answered.body
                );
                let message = answered.message(case);
                assert_ne!(
                    message,
                    stale_tag_message(row.rejected),
                    "case {case:?}: a request carrying the record's current version is not a \
                     lost version, got {message:?}"
                );
                assert_ne!(
                    message,
                    stale_tag_message(&subject.etag),
                    "case {case:?}: the record's own current version must never be reported \
                     stale, got {message:?}"
                );
                assert_ne!(
                    message,
                    lost.message(case),
                    "case {case:?}: the two refusals must state different sentences, got \
                     {message:?}"
                );
                assert_eq!(
                    answered.etag, None,
                    "case {case:?}: a refused mutation publishes no version, got {:?}",
                    answered.etag
                );
            }
            Control::Admitted => {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?}: the record's current version must be admitted, got {} {:?}",
                    answered.status, answered.body
                );
                assert_eq!(
                    answered.require_etag(case),
                    subject.etag,
                    "case {case:?}: a request that changes nothing reports the version the \
                     record already published"
                );
            }
        }

        // Neither call changed anything: the record a reader reports is still the one both
        // calls found, under the version it already published.
        let read = call(
            &subject.router,
            "GetSubscription",
            json!({"arn": subject.arn.clone()}),
            None,
        )
        .await;
        assert_eq!(
            read.body, subject.body,
            "case {case:?}: neither the refused nor the changeless call may change the \
             record, got {:?}",
            read.body
        );
        assert_eq!(
            read.require_etag(case),
            subject.etag,
            "case {case:?}: neither call may mint a new version"
        );
    }
}
