// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH accounts a stored policy's scope is resolved
//! against on the readers narrowed by a (policy, member account) pair.
//!
//! RULE: membership of the caller's organization is AWS Organizations' own
//! state, so the accounts a policy that specifies no `IncludeMap` applies to —
//! "If you do not specify an IncludeMap, then Firewall Manager applies the policy
//! to all accounts except for those specified by the ExcludeMap"
//! (`smithy_query(query="doc", shape="com.amazonaws.fms#Policy",
//! member="IncludeMap")`) — are the accounts Organizations records as belonging
//! to that organization TOGETHER with the accounts this service's own control
//! plane records, the same membership every other surface of this service weighs
//! an account against. An account Organizations records as a member is therefore
//! in such a policy's scope however little Firewall Manager has been told about
//! it, and an account NEITHER roster holds is in no policy's scope.
//!
//! The surfaces the rule covers are the four reads narrowed by that pair:
//! `GetComplianceDetail`, `GetViolationDetails` and `GetProtectionStatus`, which
//! answer the modelled `ResourceNotFoundException` for an account the policy does
//! not apply to, and `ListComplianceStatus`, which serves one entry per account
//! it does. They are asserted together, so the answer cannot depend on which
//! surface of the policy was asked.
//!
//! The rows span what the rule generalises over:
//!
//! * the SCOPE MAPS of the stored policy — neither map, an `IncludeMap` that
//!   names nothing, an `IncludeMap` naming the roster accounts, one naming
//!   another account, one naming only an organizational unit, an `ExcludeMap`
//!   naming the roster accounts and one naming another account — so the rule is
//!   read on both sides: the roster is the base "all accounts" only where no
//!   `IncludeMap` specifies the scope, and an `ExcludeMap` still takes a roster
//!   account out of it;
//! * the FORM of the member account id, over the modelled `AWSAccountId`
//!   (`smithy_query(query="shape", shape="com.amazonaws.fms#AWSAccountId")`:
//!   `^[0-9]+$`, length 1..1024) — a 12-digit id, the shortest the constraint
//!   admits, one longer than an account id ever is, and the longest it admits;
//! * the CONTROL account: a well-formed id neither Organizations nor this
//!   service records, which no row puts in a policy's scope.
//!
//! Membership is seeded in the AWS ORGANIZATIONS store on the shared engine — the
//! way this service's handlers read it, through the helpers of the sibling suite
//! that pins the same membership for the administrator write — and every
//! assertion is made over the awsJson1_1 wire. Each account under test carries a
//! recorded violation of the policy, so a served answer is the account
//! RESOLVING, not a resource happening to exist.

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
/// — which serves only Shield Advanced policies ("Other policy types are
/// currently unsupported") — can be asked about the same policy as the other
/// three readers.
const SHIELD_ADVANCED: &str = "SHIELD_ADVANCED";

/// A 12-digit account id that is a member of the caller's organization but that
/// no row's scope map names, used where one member is enough.
const MEMBER_ACCOUNT: &str = "222222222222";

/// A well-formed account id that no row's scope map names and that is in neither
/// roster: the control.
const FOREIGN_ACCOUNT: &str = "999999999999";

/// An account id no roster holds that a row's scope map names, so an
/// `IncludeMap`/`ExcludeMap` row names an account other than the members.
const OTHER_ACCOUNT: &str = "555555555555";

/// The resource type the seeded violations are recorded under, from this
/// service's own catalogue of resource types.
const VIOLATED_RESOURCE_TYPE: &str = state::RESOURCE_TYPE_ELBV2_LOAD_BALANCER;

/// The resource id [`seed_violations`] records its first violation under.
const VIOLATED_RESOURCE_ID: &str = "violator-0000";

/// The accounts AWS Organizations records as belonging to the organization the
/// caller manages, spanning the forms the modelled `AWSAccountId` admits: a
/// 12-digit id, the shortest value the constraint admits, one longer than an
/// account id ever is, and the longest value the constraint admits.
fn organization_members() -> Vec<String> {
    vec![
        MEMBER_ACCOUNT.to_string(),
        "8".to_string(),
        "123456789012345678901234567890".to_string(),
        "7".repeat(1024),
    ]
}

/// Record an organization the CALLER manages in AWS Organizations with
/// [`organization_members`] as its member accounts: who belongs to an
/// organization is that service's own state, so a test puts an account in the
/// organization there.
fn seed_organization(engine: &Arc<engine::InMemoryEngine>) {
    with_organization(engine, |store| {
        store.clear_membership();
        store.create_organization(organizations::DEFAULT_FEATURE_SET);
    });
    for account in organization_members() {
        record_member_account(engine, &account);
    }
}

/// One row of the scope table: the stored policy's scope maps, and whether an
/// account Organizations records as a member of the caller's organization is in
/// the scope that policy therefore has.
struct ScopeRow {
    name: &'static str,
    include: Option<Value>,
    exclude: Option<Value>,
    members_in_scope: bool,
    /// Whether this row's scope maps NAME the member accounts, which is how an
    /// account comes to be recorded as the organization's by this service's own
    /// store: the rows that name none of them are the ones whose answer only the
    /// Organizations roster can carry.
    maps_name_the_members: bool,
}

/// The scope class the rule is read over.
fn rows() -> Vec<ScopeRow> {
    vec![
        ScopeRow {
            // "If you do not specify an IncludeMap, then Firewall Manager applies
            // the policy to all accounts except for those specified by the
            // ExcludeMap."
            name: "no-scope-maps",
            include: None,
            exclude: None,
            members_in_scope: true,
            maps_name_the_members: false,
        },
        ScopeRow {
            // A map whose every id list is empty specifies nothing, so it is no
            // inclusion at all and the ExcludeMap reading applies.
            name: "include-map-that-names-nothing",
            include: Some(json!({ "ACCOUNT": [] })),
            exclude: None,
            members_in_scope: true,
            maps_name_the_members: false,
        },
        ScopeRow {
            name: "exclude-map-naming-another-account",
            include: None,
            exclude: Some(json!({ "ACCOUNT": [OTHER_ACCOUNT] })),
            members_in_scope: true,
            maps_name_the_members: false,
        },
        ScopeRow {
            // An OU names the accounts the organization holds in it and in any of
            // its child OUs, and this organization holds none of its accounts in
            // any unit — the hierarchy is seeded by the sibling suite
            // [`super::organizational_unit_scope`] — but it is still an
            // `IncludeMap` that specifies the scope.
            name: "organizational-units-only",
            include: Some(json!({ "ORG_UNIT": ["ou-abc1-12345678"] })),
            exclude: None,
            members_in_scope: false,
            maps_name_the_members: false,
        },
        ScopeRow {
            name: "include-map-naming-another-account",
            include: Some(json!({ "ACCOUNT": [OTHER_ACCOUNT] })),
            exclude: None,
            members_in_scope: false,
            maps_name_the_members: false,
        },
        ScopeRow {
            name: "include-map-naming-the-organization-members",
            include: Some(json!({ "ACCOUNT": organization_members() })),
            exclude: None,
            members_in_scope: true,
            maps_name_the_members: true,
        },
        ScopeRow {
            // The other side of the same sentence: an `ExcludeMap` takes an
            // account out of the scope the roster is the base of.
            name: "exclude-map-naming-the-organization-members",
            include: None,
            exclude: Some(json!({ "ACCOUNT": organization_members() })),
            members_in_scope: false,
            maps_name_the_members: true,
        },
    ]
}

/// A fresh emulator with the organization seeded in AWS Organizations, the
/// administrator associated, and one Shield Advanced policy stored with `row`'s
/// scope maps — with a violation of that policy recorded against every account
/// under test, so a served read is the account resolving rather than a resource
/// existing.
async fn seeded(row: &ScopeRow) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>, String) {
    let (router, engine) = emulator_with_engine();
    seed_organization(&engine);
    associate_admin(&router).await;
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
            SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_225_600),
        );
    }
    (router, engine, policy_id)
}

/// Every account the rows are read for: the organization's members and the
/// control account no roster holds.
fn accounts_under_test() -> Vec<String> {
    let mut accounts = organization_members();
    accounts.push(FOREIGN_ACCOUNT.to_string());
    accounts
}

/// The accounts `ListComplianceStatus` reports entries for, walked page by page
/// so the set does not depend on the page bound.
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

/// The accounts `ListMemberAccounts` reports, which is what THIS service records
/// about the organization.
async fn recorded_accounts(router: &MultiServiceRouter, case: &str) -> BTreeSet<String> {
    let mut accounts = BTreeSet::new();
    let mut request = json!({ "MaxResults": 2 });
    loop {
        let (status, body) = call(router, "ListMemberAccounts", &request).await;
        assert_eq!(
            status, 200,
            "case {case}: ListMemberAccounts must answer 200, got {status} with {body}"
        );
        for account in body["MemberAccounts"].as_array().cloned().unwrap_or_default() {
            if let Some(account) = account.as_str() {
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
/// with the payload a client sends: the member is spelled differently by each, so
/// the pair is named three ways.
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

/// What a SERVED answer of each reader reports about the pair, so a 200 is not
/// mistaken for the account resolving: the detail names the account and the
/// violator recorded against it, the violation detail is the recorded violation
/// of that account, and the attack report names the administrator and the
/// policy's own service type.
fn assert_reports_the_pair(case: &str, operation: &str, account: &str, body: &Value) {
    match operation {
        "GetComplianceDetail" => {
            let detail = &body["PolicyComplianceDetail"];
            assert_eq!(
                detail["MemberAccount"].as_str(),
                Some(account),
                "case {case}/{operation}: the detail must be of the account the request named, \
                 got {body}"
            );
            let violators: Vec<&str> = detail["Violators"]
                .as_array()
                .map(|violators| {
                    violators
                        .iter()
                        .filter_map(|violator| violator["ResourceId"].as_str())
                        .collect()
                })
                .unwrap_or_default();
            assert!(
                violators.contains(&VIOLATED_RESOURCE_ID),
                "case {case}/{operation}: the detail must name the violation recorded against \
                 the account, got {violators:?} in {body}"
            );
        }
        "GetViolationDetails" => {
            let detail = &body["ViolationDetail"];
            assert_eq!(
                (
                    detail["MemberAccount"].as_str(),
                    detail["ResourceId"].as_str(),
                    detail["ResourceType"].as_str(),
                ),
                (
                    Some(account),
                    Some(VIOLATED_RESOURCE_ID),
                    Some(VIOLATED_RESOURCE_TYPE),
                ),
                "case {case}/{operation}: the detail must be the violation recorded against the \
                 account, got {body}"
            );
        }
        "GetProtectionStatus" => {
            assert_eq!(
                (
                    body["AdminAccountId"].as_str(),
                    body["ServiceType"].as_str()
                ),
                (Some(ACCOUNT), Some(SHIELD_ADVANCED)),
                "case {case}/{operation}: the report must name the administrator and the \
                 policy's own service type, got {body}"
            );
        }
        other => panic!("case {case}: no served reading is defined for {other}"),
    }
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
                "case {case}/{operation}: an account the organization holds that the policy \
                 applies to must be reported, got {status} with {body}"
            );
            assert_reports_the_pair(case, operation, account, &body);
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

/// The rule, over the whole scope table: an account AWS Organizations records as
/// a member of the caller's organization is resolved against a policy's scope the
/// same way an account this service's own control plane recorded is — in scope
/// wherever no `IncludeMap` specifies one and no `ExcludeMap` names it — on every
/// reader narrowed by a (policy, member account) pair, while an account neither
/// roster holds is in no policy's scope.
#[tokio::test]
async fn an_account_organizations_records_is_in_the_scope_of_a_policy_with_no_include_map() {
    for row in &rows() {
        let (router, _engine, policy_id) = seeded(row).await;

        // The rows whose maps name none of the member accounts are only about
        // anything while Firewall Manager itself records nothing for those
        // accounts: no administrator record of theirs and no scope map naming
        // them, so the only state that puts them in the organization is the
        // Organizations roster.
        let recorded = recorded_accounts(&router, row.name).await;
        assert!(
            recorded.contains(ACCOUNT),
            "case {}: the associated administrator must be recorded by this service, got \
             {recorded:?}",
            row.name
        );
        if !row.maps_name_the_members {
            for account in organization_members() {
                assert!(
                    !recorded.contains(&account),
                    "case {}/{account}: this row is only about anything while this service \
                     records nothing for the account and AWS Organizations records it, got the \
                     accounts this service reports {recorded:?}",
                    row.name
                );
            }
        }

        for account in organization_members() {
            let case = format!("{}/{account}", row.name);
            assert_pair_readers_agree(&router, &case, &policy_id, &account, row.members_in_scope)
                .await;
        }

        // The control: an account NEITHER roster holds is in no policy's scope,
        // so the readers answer their modelled not-found for it whatever the
        // row's maps say — a recorded violation of its own does not make it a
        // member account.
        let case = format!("{}/{FOREIGN_ACCOUNT}", row.name);
        assert_pair_readers_agree(&router, &case, &policy_id, FOREIGN_ACCOUNT, false).await;
    }
}

/// The same rule on the surface that serves the scope as a PAGE: the accounts
/// `ListComplianceStatus` reports one entry per are exactly the accounts the
/// pair readers resolve, so an account Organizations records as a member is in
/// the page of a policy that specifies no `IncludeMap` and an account neither
/// roster holds is in no page.
#[tokio::test]
async fn the_compliance_page_holds_every_organization_member_the_policy_applies_to() {
    for row in &rows() {
        let (router, _engine, policy_id) = seeded(row).await;
        let reported = reported_accounts(&router, row.name, &policy_id).await;

        for account in organization_members() {
            assert_eq!(
                reported.contains(&account),
                row.members_in_scope,
                "case {}/{account}: expected the page to hold the account {}, got {reported:?}",
                row.name,
                row.members_in_scope
            );
        }
        assert!(
            !reported.contains(FOREIGN_ACCOUNT),
            "case {}: an account neither roster holds must be in no page, got {reported:?}",
            row.name
        );
    }
}

/// While AWS Organizations records no organization for the caller there is no
/// roster to resolve an account against, so a policy's scope is answered from
/// this service's own records alone: the administrator it associated is in the
/// scope of a policy with no scope maps, and an account it records nothing for is
/// not — the control on the state the sibling suites of this target drive.
#[tokio::test]
async fn with_no_organization_recorded_the_scope_is_answered_from_firewall_manager_state() {
    let (router, engine) = emulator_with_engine();
    with_organization(&engine, |store| store.clear_membership());
    associate_admin(&router).await;
    let policy_id = put_scoped_policy(
        &router,
        "no-organization-recorded",
        SHIELD_ADVANCED,
        None,
        None,
    )
    .await;
    for account in [ACCOUNT, MEMBER_ACCOUNT] {
        seed_violations(
            &engine,
            &policy_id,
            account,
            1,
            SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_225_600),
        );
    }

    assert_pair_readers_agree(&router, "the administrator", &policy_id, ACCOUNT, true).await;
    assert_pair_readers_agree(
        &router,
        "an account no roster holds",
        &policy_id,
        MEMBER_ACCOUNT,
        false,
    )
    .await;
}
