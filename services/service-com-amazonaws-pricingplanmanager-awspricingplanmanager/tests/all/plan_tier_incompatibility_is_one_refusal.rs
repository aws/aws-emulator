// SPDX-License-Identifier: CC0-1.0

//! A resource set the PLAN does not admit earns ONE refusal, whichever question weighed it
//! and whichever operation asked.
//!
//! RULE: a request refused because the resource set it would leave a subscription covering
//! is not one its plan admits — the tier not covering a resource, or the family's documented
//! composition not being provided — is answered with the modelled business-rule error
//! (`ValidationException`, HTTP 400) carrying the fixed plan-tier sentence quoting the tier
//! the subscription is on and no `resourceId`, because what failed is the SET against the
//! plan rather than any one resource.
//!
//! The crate states that refusal in ONE constructor, so the two halves of it — the sentence
//! and the identifier it travels with — cannot come apart between the questions that reach
//! it. This suite drives that one constructor through every operation that reaches it: the
//! composition gate `CreateSubscription` weighs a named set on, the same gate weighed on the
//! set an `AssociateResourcesToSubscription` or a `DisassociateResourcesFromSubscription`
//! would leave behind, and the tier-coverage question either a create or an association is
//! refused by. Every row at one tier must be answered with the very same body.
//!
//! The rows differ along what the rule generalises over: which question refuses the set,
//! which operation asked, which required kind is missing or doubled, the resource kinds the
//! request names, and the tier the subscription is on — every published one.
//!
//! The responses themselves are pinned by the sibling suites (`plan_tier_incompatibility_refusal`,
//! `plan_catalog_and_resource_changes`, `subscription_plan_composition`); what this one adds
//! is that the paths agree with each other.

use serde_json::{json, Value};

// The HTTP harness, the body builder, the ARN builders, the read-back and the expected
// sentence are the sibling suites' — the ONE harness of this crate's integration tests — so
// this suite adds no second copy of any of them.
use super::plan_tier_incompatibility_refusal::{incompatible_with_tier, read_back};
use super::subscription_lifecycle::{
    create_body_naming, distribution, hosted_zone, key_value_store, web_acl,
};
use super::subscription_wire_form::{call, create, router};

/// The plan family whose composition the model documents: "the associated resources must
/// always include exactly one Amazon CloudFront distribution and exactly one WAF web ACL"
/// (`smithy_query(query="doc",shape="DisassociateResourcesFromSubscription")`).
const FAMILY: &str = "CloudFront";

/// The published plan tiers: "`FREE`, `PRO`, `BUSINESS`, or `PREMIUM`"
/// (`smithy_query(query="doc",shape="Subscription",member="planTier")`).
const TIERS: [&str; 4] = ["FREE", "PRO", "BUSINESS", "PREMIUM"];

/// The approval mode that leaves a created subscription active at once, which is the state
/// a change to its resources is weighed in; it is the only one the free tier supports.
const IMMEDIATE: &str = "IMMEDIATE";

/// The modelled error class every one of these refusals travels in.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// Which operation a row asks, and therefore which of the requests the one refusal answers.
enum Asked {
    /// `CreateSubscription` names the refused set itself.
    Create,
    /// The subscription is created first, and this operation's request over the row's
    /// `named` resources is the refused one.
    Change(&'static str),
}

/// One request a plan refuses.
struct Case {
    label: &'static str,
    /// The tier the subscription is on, which is what the refusal states.
    tier: &'static str,
    /// The resources the subscription is created over — for a [`Asked::Create`] row, the
    /// set the refused request itself names.
    resources: Vec<String>,
    /// For a [`Asked::Change`] row, the resources the refused request names.
    named: Vec<String>,
    asked: Asked,
}

/// Every operation that weighs a resource set against its plan states that refusal in the
/// same words, with the same identifier, and writes nothing.
#[tokio::test]
async fn every_path_to_a_plan_refusal_answers_with_the_same_exception() {
    let cases = vec![
        Case {
            label: "create names a second distribution",
            tier: "FREE",
            resources: vec![
                distribution("E1ONEREF"),
                distribution("E2ONEREF"),
                web_acl("acl-one-ref-1"),
            ],
            named: Vec::new(),
            asked: Asked::Create,
        },
        Case {
            label: "create names a KeyValueStore the free tier does not cover",
            tier: "FREE",
            resources: vec![
                distribution("E3ONEREF"),
                web_acl("acl-one-ref-2"),
                key_value_store("kvs-one-ref-create"),
            ],
            named: Vec::new(),
            asked: Asked::Create,
        },
        Case {
            label: "an association would leave a second web ACL",
            tier: "FREE",
            resources: vec![distribution("E4ONEREF"), web_acl("acl-one-ref-3")],
            named: vec![web_acl("acl-one-ref-4")],
            asked: Asked::Change("AssociateResourcesToSubscription"),
        },
        Case {
            label: "an association names a KeyValueStore the free tier does not cover",
            tier: "FREE",
            resources: vec![distribution("E5ONEREF"), web_acl("acl-one-ref-5")],
            named: vec![key_value_store("kvs-one-ref-associate")],
            asked: Asked::Change("AssociateResourcesToSubscription"),
        },
        Case {
            label: "create names no web ACL at all",
            tier: "PRO",
            resources: vec![distribution("E6ONEREF")],
            named: Vec::new(),
            asked: Asked::Create,
        },
        Case {
            label: "an association would leave a second distribution",
            tier: "PRO",
            resources: vec![distribution("E7ONEREF"), web_acl("acl-one-ref-6")],
            named: vec![distribution("E8ONEREF")],
            asked: Asked::Change("AssociateResourcesToSubscription"),
        },
        Case {
            label: "create names two distributions and no web ACL",
            tier: "BUSINESS",
            resources: vec![distribution("E9ONEREF"), distribution("E10ONEREF")],
            named: Vec::new(),
            asked: Asked::Create,
        },
        Case {
            label: "a removal would take the required web ACL off",
            tier: "BUSINESS",
            resources: vec![
                distribution("E11ONEREF"),
                web_acl("acl-one-ref-7"),
                hosted_zone("Z1ONEREF"),
            ],
            named: vec![web_acl("acl-one-ref-7")],
            asked: Asked::Change("DisassociateResourcesFromSubscription"),
        },
        Case {
            label: "create names no distribution at all",
            tier: "PREMIUM",
            resources: vec![web_acl("acl-one-ref-8"), hosted_zone("Z2ONEREF")],
            named: Vec::new(),
            asked: Asked::Create,
        },
        Case {
            label: "a removal would take the required distribution off",
            tier: "PREMIUM",
            resources: vec![
                distribution("E12ONEREF"),
                web_acl("acl-one-ref-9"),
                hosted_zone("Z3ONEREF"),
            ],
            named: vec![distribution("E12ONEREF")],
            asked: Asked::Change("DisassociateResourcesFromSubscription"),
        },
    ];

    // Every refused body, so the rows at one tier can be held against each other below.
    let mut answered: Vec<(&str, &str, Value)> = Vec::new();

    for case in &cases {
        // A router of its own per row: a resource is covered by at most one subscription,
        // so rows naming resources of their own are independent accounts rather than one.
        let router = router();
        let label = case.label;
        let tier = case.tier;
        let body = create_body_naming(FAMILY, tier, &case.resources, Some(IMMEDIATE));

        let (refused, subject) = match case.asked {
            Asked::Create => (call(&router, "CreateSubscription", body, None).await, None),
            Asked::Change(operation) => {
                let created = create(&router, body).await;
                let arn = created.string("arn");
                let etag = created.require_etag(label);
                let refused = call(
                    &router,
                    operation,
                    json!({"arn": arn.clone(), "resourceArns": case.named}),
                    Some(&etag),
                )
                .await;
                (refused, Some((arn, etag)))
            }
        };

        assert_eq!(
            refused.status, 400,
            "case {label:?}: a set the plan does not admit must be refused 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code.as_deref(),
            Some(VALIDATION_EXCEPTION),
            "case {label:?}: unexpected error class for {:?}",
            refused.body
        );
        let expected = incompatible_with_tier(tier);
        let message = refused.message(label);
        assert_eq!(
            message, expected,
            "case {label:?}: expected the message {expected:?}, got {message:?}"
        );
        for named in case.resources.iter().chain(case.named.iter()) {
            assert!(
                !message.contains(named),
                "case {label:?}: a refusal about the set names no resource, got {message:?}"
            );
        }
        assert_eq!(
            refused.opt_string("resourceId"),
            None,
            "case {label:?}: a refusal about the set identifies no single resource, got {:?}",
            refused.body
        );

        // INERT either way: a refused create stored no subscription, and a refused change
        // left the subscription exactly as it was — the same resources, the same tag.
        match subject {
            None => {
                let listed = call(&router, "ListSubscriptions", json!({}), None).await;
                assert_eq!(
                    listed.status, 200,
                    "case {label:?}: ListSubscriptions must answer, got {} {:?}",
                    listed.status, listed.body
                );
                let stored = listed.body["subscriptionSummaries"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                assert!(
                    stored.is_empty(),
                    "case {label:?}: a refused create must store no subscription, got {stored:?}"
                );
            }
            Some((arn, etag_before)) => {
                let (read, etag_after) = read_back(&router, &arn, label).await;
                assert_eq!(
                    read["resourceArns"],
                    json!(case.resources),
                    "case {label:?}: a refused change must keep the resources it covered, \
                     got {read:?}"
                );
                assert_eq!(
                    etag_after, etag_before,
                    "case {label:?}: a refused change must not move the ETag"
                );
            }
        }

        answered.push((label, tier, refused.body));
    }

    // The point of the one constructor: at a given tier, every question and every operation
    // answered with the very same body.
    for tier in TIERS {
        let of_tier: Vec<&(&str, &str, Value)> = answered
            .iter()
            .filter(|(_, row_tier, _)| *row_tier == tier)
            .collect();
        assert!(
            of_tier.len() > 1,
            "case {tier:?}: the tier must be reached by more than one path, got {} row(s)",
            of_tier.len()
        );
        let (first_label, _, first_body) = of_tier[0];
        for (label, _, body) in &of_tier[1..] {
            assert_eq!(
                body, first_body,
                "case {label:?}: must answer exactly as {first_label:?} does at tier \
                 {tier:?}, got {body:?} against {first_body:?}"
            );
        }
    }
}
