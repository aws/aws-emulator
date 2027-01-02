// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `ORG_UNIT` key of a stored policy's `IncludeMap` /
//! `ExcludeMap`.
//!
//! RULE: an `ORG_UNIT` entry of a policy's scope map names every account the
//! caller's organization holds in the organizational units it lists — "specifying
//! an OU is the equivalent of specifying all accounts in the OU and in any of its
//! child OUs" (`smithy_query(query="doc", shape="com.amazonaws.fms#Policy",
//! member="IncludeMap")`, and the identical sentence on `Policy$ExcludeMap`) — so
//! an `IncludeMap` naming a unit scopes the policy to that unit's accounts and an
//! `ExcludeMap` naming one takes them out of the organization-wide scope, exactly
//! as the `ACCOUNT` key beside it does for the accounts it names.
//!
//! Which units of the organization hold which of its accounts is AWS
//! Organizations' own state, so the hierarchy is seeded in THAT service's store on
//! the shared engine — the way this service's handlers read it — and a unit that
//! hierarchy holds no account in names no account.
//!
//! The rows span what the rule generalises over:
//!
//! * WHICH map carries the key — the `IncludeMap`, which specifies the scope, and
//!   the `ExcludeMap`, which narrows the organization-wide one;
//! * WHERE the organization holds the account relative to the named unit — in the
//!   unit itself, in a CHILD unit of it, under the root in no unit at all;
//! * the unit NAMED — one holding accounts, one holding none, and a value that is
//!   no unit of this organization at all (a `CustomerPolicyScopeId` is a free-form
//!   string);
//! * the KEYS a map carries — the `ORG_UNIT` key alone, and accounts and units
//!   together in one map ("specify accounts and OUs together in a single map").
//!
//! Every row is asserted on the page surface (`ListComplianceStatus`) and on every
//! reader narrowed by a (policy, member account) pair (`GetComplianceDetail`,
//! `GetProtectionStatus`, `GetViolationDetails`), so the scope a policy has cannot
//! depend on which surface of it was asked. Each account under test carries a
//! recorded violation of the policy, so a served answer is the account RESOLVING
//! rather than a resource happening to exist.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_fms_awsfms_20180101::state;
use service_com_amazonaws_organizations_awsorganizationsv20161128::state as organizations;
use smithy_server_runtime::MultiServiceRouter;

// The wire harness, the administrator association, the violation seeding and the
// AWS Organizations seam each live in one place for this test target, so this
// suite signs a request and seeds a store exactly as its siblings do.
use crate::administrator_gated_operations::{associate_admin, error_message};
use crate::compliance_status::seed_violations;
use crate::management_account_only_calls::{record_member_account, with_organization};
use crate::policy_lifecycle::{call, emulator_with_engine, error_code, ACCOUNT};
use crate::protection_status::put_scoped_policy;

/// The security-service type every row's policy carries, so `GetProtectionStatus`
/// — which serves only Shield Advanced policies ("Other policy types are currently
/// unsupported") — can be asked about the same policy as the other readers.
const SHIELD_ADVANCED: &str = "SHIELD_ADVANCED";

/// The account the organization holds in the unit directly under its root.
const IN_PARENT_UNIT: &str = "111111111111";

/// The account the organization holds in a CHILD unit of that one, so the unit
/// above it is on its path.
const IN_CHILD_UNIT: &str = "222222222222";

/// The account the organization holds directly under its root, in no unit at all.
const UNDER_THE_ROOT: &str = "333333333333";

/// A well-formed `ou-<root suffix>-<suffix>` id that is no unit of the seeded
/// organization: a `CustomerPolicyScopeId` is a free-form string, so a scope map
/// may name one.
const UNKNOWN_UNIT: &str = "ou-abc1-12345678";

/// The resource type the seeded violations are recorded under, from this service's
/// own catalogue of resource types.
const VIOLATED_RESOURCE_TYPE: &str = state::RESOURCE_TYPE_ELBV2_LOAD_BALANCER;

/// The resource id [`seed_violations`] records its first violation under.
const VIOLATED_RESOURCE_ID: &str = "violator-0000";

/// When the seeded violations were detected: 2026-01-01T00:00:00Z in Unix seconds,
/// the form Firewall Manager documents for its `TimeStamp` members.
const VIOLATION_DETECTED_SECS: u64 = 1_767_225_600;

/// The organizational units of the seeded organization, by the ids AWS
/// Organizations minted for them.
struct Hierarchy {
    /// A unit directly under the organization's root, holding [`IN_PARENT_UNIT`]
    /// and the child unit below.
    parent_unit: String,
    /// A unit under [`Hierarchy::parent_unit`], holding [`IN_CHILD_UNIT`].
    child_unit: String,
    /// A unit under the root that the organization holds no account in.
    empty_unit: String,
}

/// Create one organizational unit under `parent_id` the way AWS Organizations
/// does, and report the id it minted for it.
fn create_unit(
    store: &mut organizations::ComAmazonawsOrganizationsAwsorganizationsv20161128State,
    parent_id: &str,
    name: &str,
) -> String {
    let organization = store
        .organization
        .as_ref()
        .expect("the caller manages an organization")
        .id
        .clone();
    let root = store.root().expect("the organization's root").id.clone();
    let root_suffix = root
        .strip_prefix(organizations::ROOT_ID_PREFIX)
        .unwrap_or(root.as_str())
        .to_string();
    let id = store
        .mint_organizational_unit_id(&root_suffix)
        .expect("a fresh organizational unit id");
    let path = store
        .path_under(parent_id, &id)
        .expect("the parent's path in the organization");
    store.insert_organizational_unit(organizations::OrganizationalUnitRecord {
        arn: ::engine::emulator_arn(
            organizations::ARN_SERVICE,
            organizations::ARN_REGION,
            &format!("ou/{organization}/{id}"),
        ),
        id: id.clone(),
        name: name.to_string(),
        parent_id: parent_id.to_string(),
        path,
        tags: Vec::new(),
    });
    id
}

/// Record `account` as a member of the organization and hang it under `parent_id`
/// — a unit of the organization or its root — the way AWS Organizations holds the
/// hierarchy: one account record plus the parent -> child edge a listing of that
/// parent's children pages over.
fn place_account(engine: &Arc<engine::InMemoryEngine>, account: &str, parent_id: &str) {
    record_member_account(engine, account);
    with_organization(engine, |store| {
        store
            .children
            .entry(parent_id.to_string())
            .or_default()
            .push(organizations::ChildRef {
                id: account.to_string(),
                child_type: organizations::CHILD_TYPE_ACCOUNT.to_string(),
            });
    });
}

/// Record an organization the CALLER manages in AWS Organizations, with two units
/// one above the other, a third holding nothing, and one account in each place the
/// rows read: who belongs to an organization and where it sits in the hierarchy is
/// that service's own state, so a test puts them there.
fn seed_organization(engine: &Arc<engine::InMemoryEngine>) -> Hierarchy {
    let (hierarchy, root) = with_organization(engine, |store| {
        store.clear_membership();
        store.create_organization(organizations::DEFAULT_FEATURE_SET);
        let root = store.root().expect("the organization's root").id.clone();
        let parent_unit = create_unit(store, &root, "Parent");
        let child_unit = create_unit(store, &parent_unit, "Child");
        let empty_unit = create_unit(store, &root, "Empty");
        (
            Hierarchy {
                parent_unit,
                child_unit,
                empty_unit,
            },
            root,
        )
    });
    place_account(engine, IN_PARENT_UNIT, &hierarchy.parent_unit);
    place_account(engine, IN_CHILD_UNIT, &hierarchy.child_unit);
    place_account(engine, UNDER_THE_ROOT, &root);
    hierarchy
}

/// Every account the rows are read for: the organization's management account —
/// which is also the Firewall Manager administrator — and the three member
/// accounts the hierarchy holds.
fn accounts_under_test() -> Vec<String> {
    vec![
        ACCOUNT.to_string(),
        IN_PARENT_UNIT.to_string(),
        IN_CHILD_UNIT.to_string(),
        UNDER_THE_ROOT.to_string(),
    ]
}

/// One row of the scope table: the stored policy's scope maps, and the accounts
/// the policy therefore applies to.
struct ScopeRow {
    name: &'static str,
    include: Option<Value>,
    exclude: Option<Value>,
    in_scope: Vec<String>,
}

/// The scope class the rule is read over, against the units `hierarchy` names.
fn rows(hierarchy: &Hierarchy) -> Vec<ScopeRow> {
    let Hierarchy {
        parent_unit,
        child_unit,
        empty_unit,
    } = hierarchy;
    vec![
        ScopeRow {
            // The control: with no map at all the policy applies to the whole
            // organization, which is what the ExcludeMap rows are narrowings of.
            name: "no-scope-maps",
            include: None,
            exclude: None,
            in_scope: accounts_under_test(),
        },
        ScopeRow {
            name: "include-a-unit-holding-one-account",
            include: Some(json!({ "ORG_UNIT": [child_unit] })),
            exclude: None,
            in_scope: vec![IN_CHILD_UNIT.to_string()],
        },
        ScopeRow {
            // "Specifying an OU is the equivalent of specifying all accounts in
            // the OU and in any of its child OUs."
            name: "include-a-unit-with-a-child-unit-under-it",
            include: Some(json!({ "ORG_UNIT": [parent_unit] })),
            exclude: None,
            in_scope: vec![IN_PARENT_UNIT.to_string(), IN_CHILD_UNIT.to_string()],
        },
        ScopeRow {
            // "Specify accounts and OUs together in a single map."
            name: "include-accounts-and-a-unit",
            include: Some(json!({ "ACCOUNT": [UNDER_THE_ROOT], "ORG_UNIT": [child_unit] })),
            exclude: None,
            in_scope: vec![IN_CHILD_UNIT.to_string(), UNDER_THE_ROOT.to_string()],
        },
        ScopeRow {
            name: "include-a-unit-holding-no-account",
            include: Some(json!({ "ORG_UNIT": [empty_unit] })),
            exclude: None,
            in_scope: Vec::new(),
        },
        ScopeRow {
            name: "include-a-value-that-names-no-unit-of-this-organization",
            include: Some(json!({ "ORG_UNIT": [UNKNOWN_UNIT] })),
            exclude: None,
            in_scope: Vec::new(),
        },
        ScopeRow {
            name: "exclude-a-unit-holding-one-account",
            include: None,
            exclude: Some(json!({ "ORG_UNIT": [child_unit] })),
            in_scope: vec![
                ACCOUNT.to_string(),
                IN_PARENT_UNIT.to_string(),
                UNDER_THE_ROOT.to_string(),
            ],
        },
        ScopeRow {
            name: "exclude-a-unit-with-a-child-unit-under-it",
            include: None,
            exclude: Some(json!({ "ORG_UNIT": [parent_unit] })),
            in_scope: vec![ACCOUNT.to_string(), UNDER_THE_ROOT.to_string()],
        },
        ScopeRow {
            name: "exclude-accounts-and-a-unit",
            include: None,
            exclude: Some(json!({ "ACCOUNT": [UNDER_THE_ROOT], "ORG_UNIT": [parent_unit] })),
            in_scope: vec![ACCOUNT.to_string()],
        },
        ScopeRow {
            name: "exclude-a-unit-holding-no-account",
            include: None,
            exclude: Some(json!({ "ORG_UNIT": [empty_unit] })),
            in_scope: accounts_under_test(),
        },
        ScopeRow {
            name: "exclude-a-value-that-names-no-unit-of-this-organization",
            include: None,
            exclude: Some(json!({ "ORG_UNIT": [UNKNOWN_UNIT] })),
            in_scope: accounts_under_test(),
        },
    ]
}

/// A fresh emulator with the organization and its hierarchy seeded in AWS
/// Organizations, the administrator associated, and one Shield Advanced policy
/// stored with `row`'s scope maps — with a violation of that policy recorded
/// against every account under test.
async fn seeded(index: usize) -> (MultiServiceRouter, ScopeRow, String) {
    let (router, engine) = emulator_with_engine();
    let hierarchy = seed_organization(&engine);
    associate_admin(&router).await;
    let mut table = rows(&hierarchy);
    let row = table.swap_remove(index);
    let policy_id = put_scoped_policy(
        &router,
        row.name,
        SHIELD_ADVANCED,
        row.include.clone(),
        row.exclude.clone(),
    )
    .await;
    for account in accounts_under_test() {
        seed_violations(
            &engine,
            &policy_id,
            &account,
            1,
            SystemTime::UNIX_EPOCH + Duration::from_secs(VIOLATION_DETECTED_SECS),
        );
    }
    (router, row, policy_id)
}

/// How many rows the table holds, so each row can be stood up in its OWN emulator:
/// the unit ids are minted per organization, so a row's expectations belong to the
/// organization they were built against.
fn row_count() -> usize {
    rows(&Hierarchy {
        parent_unit: String::new(),
        child_unit: String::new(),
        empty_unit: String::new(),
    })
    .len()
}

/// The accounts `ListComplianceStatus` reports entries for, walked page by page so
/// the set does not depend on the page bound.
async fn reported_accounts(
    router: &MultiServiceRouter,
    case: &str,
    policy_id: &str,
) -> BTreeSet<String> {
    let mut accounts = BTreeSet::new();
    let mut request = json!({ "PolicyId": policy_id, "MaxResults": 2 });
    loop {
        let (status, body) = call(router, "ListComplianceStatus", &request).await;
        assert_eq!(
            status, 200,
            "case {case}: ListComplianceStatus must answer 200, got {status} with {body}"
        );
        for entry in body["PolicyComplianceStatusList"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            if let Some(account) = entry["MemberAccount"].as_str() {
                accounts.insert(account.to_string());
            }
        }
        match body["NextToken"].as_str() {
            Some(token) => request["NextToken"] = json!(token),
            None => return accounts,
        }
    }
}

/// The three readers that answer about ONE (policy, member account) pair, each
/// with the payload a client sends: the member is spelled differently by each.
fn pair_readers(policy_id: &str, account: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "GetComplianceDetail",
            json!({ "PolicyId": policy_id, "MemberAccount": account }),
        ),
        (
            "GetProtectionStatus",
            json!({ "PolicyId": policy_id, "MemberAccountId": account }),
        ),
        (
            "GetViolationDetails",
            json!({
                "PolicyId": policy_id,
                "MemberAccount": account,
                "ResourceId": VIOLATED_RESOURCE_ID,
                "ResourceType": VIOLATED_RESOURCE_TYPE,
            }),
        ),
    ]
}

/// Assert every reader of the pair agrees that `policy_id` applies to `account`
/// (`in_scope`) or does not.
async fn assert_pair_readers_agree(
    router: &MultiServiceRouter,
    case: &str,
    policy_id: &str,
    account: &str,
    in_scope: bool,
) {
    for (operation, request) in pair_readers(policy_id, account) {
        let (status, body) = call(router, operation, &request).await;
        if in_scope {
            assert_eq!(
                status, 200,
                "case {case}/{operation}: an account the policy applies to must be reported, got \
                 {status} with {body}"
            );
        } else {
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ResourceNotFoundException"),
                "case {case}/{operation}: an account the policy does not apply to must be the \
                 modelled not-found, got {status} with {body}"
            );
            assert_eq!(
                error_message(&body),
                state::RESOURCE_NOT_FOUND_MESSAGE,
                "case {case}/{operation}: expected the service's not-found text, got {body}"
            );
        }
    }
}

/// The rule on the surface that serves a policy's whole scope as a page: the
/// accounts `ListComplianceStatus` reports are the accounts the organization holds
/// in the units the policy's scope maps name, together with the accounts those
/// maps name directly.
#[tokio::test]
async fn an_org_unit_key_scopes_the_policy_to_the_accounts_that_unit_holds() {
    for index in 0..row_count() {
        let (router, row, policy_id) = seeded(index).await;
        let reported = reported_accounts(&router, row.name, &policy_id).await;
        let expected: BTreeSet<String> = row.in_scope.iter().cloned().collect();
        assert_eq!(
            reported, expected,
            "case {}: expected the page to hold exactly the accounts the policy applies to, got \
             {reported:?}",
            row.name
        );

        // Repeating the read answers identically: resolving a scope writes
        // nothing a later caller can see.
        let repeated = reported_accounts(&router, row.name, &policy_id).await;
        assert_eq!(
            repeated, reported,
            "case {}: repeating the read must report the same accounts, got {repeated:?}",
            row.name
        );
    }
}

/// The same rule on every reader narrowed by a (policy, member account) pair: an
/// account a named unit holds is served, and an account outside the scope is the
/// modelled not-found — so the scope does not depend on which surface was asked.
#[tokio::test]
async fn every_member_account_reader_agrees_about_an_org_unit_scoped_policy() {
    for index in 0..row_count() {
        let (router, row, policy_id) = seeded(index).await;
        for account in accounts_under_test() {
            let in_scope = row.in_scope.contains(&account);
            let case = format!("{}/{account}", row.name);
            assert_pair_readers_agree(&router, &case, &policy_id, &account, in_scope).await;
        }
    }
}
