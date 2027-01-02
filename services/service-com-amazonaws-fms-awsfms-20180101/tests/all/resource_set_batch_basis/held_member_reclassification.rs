// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what the two resource-set batch membership operations
//! make of an item the set ALREADY holds once what that set admits has changed
//! since the item was associated.
//!
//! Every test drives the service the way a client does — an awsJson1_1 `POST /`
//! through the router, reusing the request harness in
//! [`crate::policy_lifecycle`] — so the assertions are about the WIRE response,
//! and the membership each call left is read back through the modelled reader
//! (`ListResourceSetResources`).
//!
//! The rule under test is one sentence: a resource set's membership is a SET of
//! URIs, so an item the set already holds is a member and is classified no
//! further by either membership operation — associating it again is the same
//! association, which fails nothing and changes nothing, and disassociating it
//! removes it — whatever the set's declared types or the organization's accounts
//! say about it now.
//!
//! That matters because what a set admits can change AFTER a resource joined it:
//! `PutResourceSet` rewrites the `ResourceTypeList` and keeps the membership,
//! and which accounts belong to the organization is AWS Organizations' own state
//! and changes on its own. Re-reading a member against the current
//! classification would put a URI into `FailedItems` — "the resources that
//! failed to associate to the resource set" — while `GetResourceSet` and
//! `ListResourceSetResources` keep reporting that very URI as a member, so the
//! response would contradict the store it was read from.
//!
//! The rows of [`cases`] are the class the rule ranges over: they differ in WHAT
//! changed about the set's admission (its declared types rewritten past its
//! members, narrowed to one of two, or widened so the members still classify;
//! the account that owns the members leaving the organization), in the ARN form
//! of the held members (a regional resource, a global service's ARN that names
//! no Region, a resource of another account of the organization), in how many
//! members the set holds, and in what else the same batch names beside them
//! (nothing, resources no set can hold, and a resource the changed set can hold
//! and does not).
//!
//! Each row whose change strands its members also names a WITNESS: a resource of
//! the very kind the set holds which it does NOT hold, so the reason the service
//! reports that witness under is the proof, in the same response, that the
//! change really took effect and that the members were spared by membership
//! rather than by an unchanged classification.

use std::sync::Arc;

use serde_json::json;
use service_com_amazonaws_organizations_awsorganizationsv20161128::state as organizations;
use smithy_server_runtime::MultiServiceRouter;

// The parent suite owns the resource-set seam these rows drive — the item ARN
// forms, the set creator and the `FailedItems` reader — so this suite reaches
// them through it rather than growing a second copy of any of them.
use super::{create_set, distribution, firewall, instance, reported_failures};
use crate::administrator_gated_operations::associate_admin;
use crate::management_account_only_calls::{record_member_account, with_organization};
use crate::policy_lifecycle::{call, emulator_with_engine, ACCOUNT, REGION};
use crate::resource_set_membership_last_update_time::{
    backdate, reported_last_update_time, reported_membership, reported_update_token,
};

/// Another account of the caller's organization, so a row can hold a resource
/// whose owner can LEAVE that organization without the calling account leaving
/// it.
const MEMBER_ACCOUNT: &str = "222222222222";

/// An EC2 instance ARN of `account` and this Region, one per index — the
/// parent's [`instance`] for an account other than the caller's.
fn instance_of(account: &str, index: usize) -> String {
    format!("arn:aws:ec2:{REGION}:{account}:instance/i-{index:017x}")
}

/// A VPC ARN of this account and Region.
fn vpc(id: &str) -> String {
    format!("arn:aws:ec2:{REGION}:{ACCOUNT}:vpc/vpc-{id}")
}

/// What changes about the set's admission AFTER its members were associated.
enum Change {
    /// `PutResourceSet` rewrites the set's `ResourceTypeList` — which
    /// "determines the resources that can be associated to the resource set"
    /// (`ResourceSet$ResourceTypeList`) — and keeps the membership.
    DeclaredTypes(&'static [&'static str]),
    /// The account that owns the members leaves the caller's organization, which
    /// is AWS Organizations' own per-account state.
    AccountLeavesOrganization(&'static str),
}

/// One row: a name for the assertion messages, the types the set declares while
/// its members are associated, those members, what then changes about the set's
/// admission, the items the call names beside the members (each with the
/// `FailedItemReason` both halves must report it under) and one resource the
/// changed set can hold and does not.
struct Case {
    name: &'static str,
    declared_types: &'static [&'static str],
    held: Vec<String>,
    change: Change,
    unassociable: Vec<(String, &'static str)>,
    newcomer: Option<String>,
}

/// The class the rule ranges over.
///
/// Every `AWS::<Service>::<Type>` below is a `ResourceSet$ResourceTypeList`
/// entry and every reason a value of the model's `FailedItemReason`
/// (`smithy_query(query="shape", shape="com.amazonaws.fms#FailedItemReason")`,
/// mirrored in `crate::ops::types::FAILED_ITEM_REASON_VALUES`, which the test
/// checks each row against).
fn cases() -> Vec<Case> {
    vec![
        Case {
            // The set's declared types are rewritten past its members
            // altogether, and the call names NOTHING but members: the exact
            // shape of a re-association that must change nothing at all.
            name: "only-members-after-the-types-were-rewritten",
            declared_types: &["AWS::EC2::Instance"],
            held: vec![instance(0)],
            change: Change::DeclaredTypes(&["AWS::EC2::VPC"]),
            unassociable: Vec::new(),
            newcomer: None,
        },
        Case {
            // The same rewrite, with a witness of the members' own kind and a
            // resource the rewritten set does admit in the same batch.
            name: "members-a-witness-and-a-newcomer-after-the-types-were-rewritten",
            declared_types: &["AWS::EC2::Instance"],
            held: vec![instance(0), instance(1)],
            change: Change::DeclaredTypes(&["AWS::EC2::VPC"]),
            unassociable: vec![
                (instance(5), "NOT_VALID_RESOURCE_TYPE"),
                ("this-is-not-an-arn-at-all".to_string(), "NOT_VALID_ARN"),
            ],
            newcomer: Some(vpc("0123456789abcdef0")),
        },
        Case {
            // Two declared types narrowed to one: one member still classifies
            // and one does not, so the row holds both halves of the rewrite.
            name: "members-of-two-types-after-the-list-was-narrowed-to-one",
            declared_types: &["AWS::EC2::Instance", "AWS::NetworkFirewall::Firewall"],
            held: vec![instance(2), firewall("edge")],
            change: Change::DeclaredTypes(&["AWS::EC2::Instance"]),
            unassociable: vec![(firewall("spare"), "NOT_VALID_RESOURCE_TYPE")],
            newcomer: Some(instance(3)),
        },
        Case {
            // A GLOBAL service's ARN, which names no Region at all, stranded by
            // the same kind of rewrite.
            name: "a-global-services-member-after-the-types-were-rewritten",
            declared_types: &["AWS::CloudFront::Distribution"],
            held: vec![distribution("E1EXAMPLE1EXAM")],
            change: Change::DeclaredTypes(&["AWS::EC2::Instance"]),
            unassociable: vec![(
                distribution("E2EXAMPLE2EXAM"),
                "NOT_VALID_RESOURCE_TYPE",
            )],
            newcomer: Some(instance(4)),
        },
        Case {
            // Not the set that changed but the ORGANIZATION: the account whose
            // resources the set holds is no longer one of its accounts.
            name: "a-members-owning-account-left-the-organization",
            declared_types: &["AWS::EC2::Instance"],
            held: vec![
                instance_of(MEMBER_ACCOUNT, 6),
                instance_of(MEMBER_ACCOUNT, 7),
            ],
            change: Change::AccountLeavesOrganization(MEMBER_ACCOUNT),
            unassociable: vec![(instance_of(MEMBER_ACCOUNT, 8), "NOT_VALID_ACCOUNT_ID")],
            newcomer: Some(instance(9)),
        },
        Case {
            // The control: a rewrite that still names the members' type, so
            // nothing about the batch is refused either way — the rule's answer
            // for a held member does not depend on the classification changing.
            name: "members-after-the-types-were-widened",
            declared_types: &["AWS::EC2::Instance"],
            held: vec![instance(0)],
            change: Change::DeclaredTypes(&["AWS::EC2::Instance", "AWS::EC2::VPC"]),
            unassociable: Vec::new(),
            newcomer: Some(vpc("fedcba9876543210f")),
        },
    ]
}

/// `uris` in the ascending order [`reported_membership`] reports a membership
/// in.
fn sorted(mut uris: Vec<String>) -> Vec<String> {
    uris.sort();
    uris
}

/// Make the change the row names, after its members were associated.
async fn apply_change(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &Case,
    id: &str,
) {
    match case.change {
        Change::DeclaredTypes(types) => {
            // A conditional rewrite, as a client that read the set sends one:
            // the same name (it "can't be changed after you create it") and the
            // token the set currently carries.
            let token = reported_update_token(router, case.name, id).await;
            let (status, body) = call(
                router,
                "PutResourceSet",
                &json!({
                    "ResourceSet": {
                        "Id": id,
                        "Name": format!("set-{}", case.name),
                        "ResourceTypeList": types,
                        "UpdateToken": token,
                    },
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?}: expected PutResourceSet to rewrite the declared types with 200, got \
                 {status} with {body}",
                case.name
            );
            assert_eq!(
                body["ResourceSet"]["ResourceTypeList"]
                    .as_array()
                    .map(Vec::len),
                Some(types.len()),
                "case {:?}: the rewrite must store the new ResourceTypeList, got {body}",
                case.name
            );
            // The rewrite keeps the membership, which is what makes the
            // re-association below a re-association at all.
            let still_held = reported_membership(router, case.name, id).await;
            assert_eq!(
                still_held,
                sorted(case.held.clone()),
                "case {:?}: rewriting the document must keep the membership, got {still_held:?}",
                case.name
            );
        }
        Change::AccountLeavesOrganization(account) => {
            let left = with_organization(engine, |store| store.accounts.remove(account));
            assert!(
                left.is_some(),
                "case {:?}: the account {account} must have been in the organization before it \
                 left it",
                case.name
            );
        }
    }
}

/// Neither membership operation re-classifies a resource the set already holds:
/// associating it again reports no failure for it and leaves it a member with
/// the set untouched, and disassociating it removes it — while the items the
/// call names that the set does NOT hold are reported with their own reasons by
/// both halves.
#[tokio::test]
async fn a_held_member_is_never_reported_as_having_failed_to_associate() {
    let reasons = service_com_amazonaws_fms_awsfms_20180101::ops::types::FAILED_ITEM_REASON_VALUES;
    for case in cases() {
        for (uri, reason) in &case.unassociable {
            assert!(
                reasons.contains(reason),
                "case {:?}: {reason:?} for {uri:?} is not in the model's FailedItemReason catalog \
                 {reasons:?}",
                case.name
            );
        }

        let (router, engine) = emulator_with_engine();
        // Which accounts belong to the caller's organization is AWS
        // Organizations' own state, so a row that takes an account out of the
        // organization seeds it there, the way this service's handlers read it.
        with_organization(&engine, |store| {
            store.create_organization(organizations::DEFAULT_FEATURE_SET);
        });
        record_member_account(&engine, MEMBER_ACCOUNT);
        associate_admin(&router).await;
        let (id, _arn) = create_set(&router, case.name, case.declared_types).await;

        // The members really are members: they associate cleanly while the set
        // still declares the types they were created under.
        let (status, body) = call(
            &router,
            "BatchAssociateResource",
            &json!({ "ResourceSetIdentifier": id, "Items": case.held }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the seeding BatchAssociateResource to answer 200, got {status} \
             with {body}",
            case.name
        );
        assert_eq!(
            reported_failures(&body),
            Vec::<(String, String)>::new(),
            "case {:?}: every member must associate while the set still admits it, got {body}",
            case.name
        );
        let seeded = reported_membership(&router, case.name, &id).await;
        assert_eq!(
            seeded,
            sorted(case.held.clone()),
            "case {:?}: the set must hold exactly the seeded members, got {seeded:?}",
            case.name
        );

        // What the set admits changes AFTER they became members.
        apply_change(&router, &engine, &case, &id).await;

        // Dated back, so an instant a later write would record is separated from
        // the one the seeding wrote by more than a reported timestamp's
        // precision can blur.
        backdate(&engine, case.name, &id);
        let before_time = reported_last_update_time(&router, case.name, &id).await;

        let mut items = case.held.clone();
        items.extend(case.unassociable.iter().map(|(uri, _)| uri.clone()));
        items.extend(case.newcomer.clone());
        let mut expected_failures: Vec<(String, String)> = case
            .unassociable
            .iter()
            .map(|(uri, reason)| (uri.clone(), (*reason).to_string()))
            .collect();
        expected_failures.sort();

        // The ASSOCIATING half.
        let (status, body) = call(
            &router,
            "BatchAssociateResource",
            &json!({ "ResourceSetIdentifier": id, "Items": items }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected BatchAssociateResource to answer 200, got {status} with {body}",
            case.name
        );
        let reported = reported_failures(&body);
        for uri in &case.held {
            assert!(
                !reported.iter().any(|(failed, _)| failed == uri),
                "case {:?}: {uri:?} is a member of the set, so it must not be reported as having \
                 failed to associate, got {reported:?}",
                case.name
            );
        }
        assert_eq!(
            reported, expected_failures,
            "case {:?}: only the items the set does not hold may be reported, expected \
             {expected_failures:?}, got {reported:?}",
            case.name
        );

        let expected_membership = sorted(
            case.held
                .iter()
                .cloned()
                .chain(case.newcomer.clone())
                .collect(),
        );
        let after = reported_membership(&router, case.name, &id).await;
        assert_eq!(
            after, expected_membership,
            "case {:?}: the set must hold what it held plus what the call added, expected \
             {expected_membership:?}, got {after:?}",
            case.name
        );

        let after_time = reported_last_update_time(&router, case.name, &id).await;
        if case.newcomer.is_some() {
            assert!(
                after_time > before_time,
                "case {:?}: associating a resource the set did not hold must move \
                 LastUpdateTime on from {before_time}, got {after_time}",
                case.name
            );
        } else {
            assert_eq!(
                after_time, before_time,
                "case {:?}: a call naming only resources the set already holds changed nothing, \
                 so LastUpdateTime must stay at {before_time}, got {after_time}",
                case.name
            );
        }

        // The DISASSOCIATING half, over the very same items: the two halves read
        // a held member the same way, so every member the call names is removed
        // and the same non-members are reported with the same reasons.
        let (status, body) = call(
            &router,
            "BatchDisassociateResource",
            &json!({ "ResourceSetIdentifier": id, "Items": items }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected BatchDisassociateResource to answer 200, got {status} with \
             {body}",
            case.name
        );
        assert_eq!(
            reported_failures(&body),
            expected_failures,
            "case {:?}: both halves must report the same items, expected {expected_failures:?}, \
             got {body}",
            case.name
        );
        let left = reported_membership(&router, case.name, &id).await;
        assert_eq!(
            left,
            Vec::<String>::new(),
            "case {:?}: every member the call named must be removed whatever the set admits now, \
             got {left:?}",
            case.name
        );
    }
}
