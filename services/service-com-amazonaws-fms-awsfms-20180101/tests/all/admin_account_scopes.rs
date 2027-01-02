// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the Firewall Manager administrator accounts and the
//! administrative scope each of them may manage: `PutAdminAccount` (the write)
//! and `GetAdminScope` (the read that proves what it persisted).
//!
//! Every test drives the service the way a client does — an awsJson1_1 `POST /`
//! through the router, reusing the request harness in
//! [`crate::policy_lifecycle`] — so the assertions are about the WIRE response.
//!
//! The rules asserted here, each over a TABLE of scopes rather than one
//! request:
//!
//! * `PutAdminAccount` persists the `AdminScope` it was sent for the account it
//!   names, and `GetAdminScope` reports exactly that scope back;
//! * a newly onboarded administrator is `ONBOARDING` and the CLOCK makes
//!   `ONBOARDING_COMPLETE` due; a read never moves that status itself;
//! * a repeated call is idempotent and an absent `AdminScope` leaves the stored
//!   one unchanged, while a different one replaces it;
//! * the organization's DEFAULT administrator has the whole organization as its
//!   scope and this operation cannot narrow it, and its reported
//!   `PolicyTypeScope` names every modelled policy type — including the
//!   third-party one, which only that administrator may manage;
//! * a `PolicyTypeScope`'s two members are independent grants, so the policy
//!   types a scope grants are the ones either of them names;
//! * an `AdminScope` that breaks one of the constraints the model documents is
//!   refused and writes nothing;
//! * the "you cannot specify both" rule that `AccountScope` and
//!   `OrganizationalUnitScope` each state is ONE judgement over both of them, so
//!   each member's refusal is the same sentence over that member's own names and
//!   each accepts the same combinations;
//! * an administrator manages the calling account exactly when its
//!   `AccountScope` covers it, which `ListAdminsManagingAccount` reports;
//! * an administrator manages the calling account just as well when its
//!   `OrganizationalUnitScope` covers an organizational unit the caller's
//!   organization holds that account in — the hierarchy being AWS Organizations'
//!   own state, seeded in that service's store on the shared engine;
//! * both operations are organisation-scoped, so with no administrator
//!   association they are refused before they read or write anything.

use std::sync::Arc;
use std::thread::sleep;
use std::time::Duration;

use serde_json::{json, Map, Value};
use service_com_amazonaws_fms_awsfms_20180101::ops::types::{
    AdminScope, PolicyTypeScope, ORGANIZATION_STATUS_VALUES, SECURITY_SERVICE_TYPE_VALUES,
};
use service_com_amazonaws_fms_awsfms_20180101::state::{
    admin_scope_manages_policy_type, default_admin_scope, SECURITY_SERVICE_THIRD_PARTY_FIREWALL,
};
use service_com_amazonaws_organizations_awsorganizationsv20161128::state as organizations;

use crate::administrator_gated_operations::{associate_admin, error_message};
use crate::management_account_only_calls::{record_member_account, with_organization};
use crate::policy_lifecycle::{call, call_in, emulator, emulator_with_engine, error_code, ACCOUNT, REGION};

/// A second Region, to assert an answer does not depend on which Region the
/// request addresses.
const OTHER_REGION: &str = "eu-central-1";

/// The account ids onboarded as administrators below. The model constrains
/// `AWSAccountId` only to `^[0-9]+$` with length 1..1024, so these differ in
/// length and digits — including the one-digit and the long forms.
const DELEGATED_ACCOUNTS: &[&str] = &["222233334444", "7", "000000000001", "99999999999999999999"];

/// How long a new administrator stays `ONBOARDING`, from the service's own
/// constant, plus a margin so a waiting test is not racing it. `pub(crate)` so
/// the sibling suite that enumerates the organization's administrators waits out
/// the SAME span rather than keeping a second copy of the wait rule.
///
/// A blocking `std::thread::sleep` on purpose: this workspace's `tokio` is
/// built without the `time` feature, so `tokio::time::sleep` is not available
/// here, and a test that waits out one chosen span has nothing else to do
/// meanwhile.
pub(crate) fn wait_out_the_onboarding() {
    sleep(
        service_com_amazonaws_fms_awsfms_20180101::state::ADMIN_ONBOARDING_SPAN
            + Duration::from_millis(250),
    );
}

/// `name` as the model's own `OrganizationStatus` catalog spells it, so an
/// expectation below names a value the enum actually carries instead of a
/// free-standing string. `pub(crate)` so a sibling suite asserting the same
/// statuses reads them out of the same catalog.
pub(crate) fn organization_status(name: &str) -> &'static str {
    ORGANIZATION_STATUS_VALUES
        .iter()
        .copied()
        .find(|value| *value == name)
        .unwrap_or_else(|| {
            panic!(
                "{name} must be a modelled OrganizationStatus, catalog is \
                 {ORGANIZATION_STATUS_VALUES:?}"
            )
        })
}

/// `name` as the model's own `SecurityServiceType` catalog spells it — the
/// source of every policy type a `PolicyTypeScope` below names.
fn policy_type(name: &str) -> &'static str {
    SECURITY_SERVICE_TYPE_VALUES
        .iter()
        .copied()
        .find(|value| *value == name)
        .unwrap_or_else(|| {
            panic!(
                "{name} must be a modelled SecurityServiceType, catalog is \
                 {SECURITY_SERVICE_TYPE_VALUES:?}"
            )
        })
}

/// A member of `value` that is present and not null.
fn member<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    value.get(name).filter(|held| !held.is_null())
}

/// A boolean member, defaulting to the `false` the model gives every flag of
/// `AdminScope`'s four scopes.
fn flag(value: &Value, name: &str) -> bool {
    member(value, name).and_then(Value::as_bool).unwrap_or(false)
}

/// A list member, defaulting to the empty list.
fn list(value: &Value, name: &str) -> Value {
    member(value, name)
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()))
}

/// A wire `AdminScope` with every defaulted member filled in, so an
/// expectation and a response compare as the same value whether or not the
/// serializer emitted a default `false` flag or an absent empty list.
///
/// A scope the request left out stays out: an administrator granted no
/// `RegionScope` is not the same as one granted an empty one.
///
/// `pub(crate)` so the sibling suite asserting what `GetAdminScope` reports
/// across the administrator lifecycle compares wire scopes through the SAME
/// normalisation rather than keeping a second copy of it.
pub(crate) fn normalize_scope(scope: &Value) -> Value {
    let mut normalized = Map::new();
    if let Some(accounts) = member(scope, "AccountScope") {
        normalized.insert(
            "AccountScope".to_string(),
            json!({
                "Accounts": list(accounts, "Accounts"),
                "AllAccountsEnabled": flag(accounts, "AllAccountsEnabled"),
                "ExcludeSpecifiedAccounts": flag(accounts, "ExcludeSpecifiedAccounts"),
            }),
        );
    }
    if let Some(units) = member(scope, "OrganizationalUnitScope") {
        normalized.insert(
            "OrganizationalUnitScope".to_string(),
            json!({
                "OrganizationalUnits": list(units, "OrganizationalUnits"),
                "AllOrganizationalUnitsEnabled": flag(units, "AllOrganizationalUnitsEnabled"),
                "ExcludeSpecifiedOrganizationalUnits":
                    flag(units, "ExcludeSpecifiedOrganizationalUnits"),
            }),
        );
    }
    if let Some(regions) = member(scope, "RegionScope") {
        normalized.insert(
            "RegionScope".to_string(),
            json!({
                "Regions": list(regions, "Regions"),
                "AllRegionsEnabled": flag(regions, "AllRegionsEnabled"),
            }),
        );
    }
    if let Some(types) = member(scope, "PolicyTypeScope") {
        normalized.insert(
            "PolicyTypeScope".to_string(),
            json!({
                "PolicyTypes": list(types, "PolicyTypes"),
                "AllPolicyTypesEnabled": flag(types, "AllPolicyTypesEnabled"),
            }),
        );
    }
    Value::Object(normalized)
}

/// `GetAdminScope` for `account`, as `(http status, error code or "", scope,
/// status)`.
///
/// `pub(crate)` so the sibling suite asserting the lifecycle status this
/// operation reports drives it through the same reader.
pub(crate) async fn admin_scope(
    router: &smithy_server_runtime::MultiServiceRouter,
    account: &str,
) -> (u16, String, Value, String) {
    let (status, body) = call(router, "GetAdminScope", &json!({ "AdminAccount": account })).await;
    let code = if status == 200 {
        String::new()
    } else {
        error_code(&body)
    };
    let scope = normalize_scope(&body["AdminScope"]);
    let organization_status = body["Status"].as_str().unwrap_or_default().to_string();
    (status, code, scope, organization_status)
}

/// The widest `AdminScope` a CLIENT can send: every "all … enabled" member of
/// `AdminScope`'s four scopes set, and no list named.
///
/// `pub(crate)` so the sibling suites that grant an administrator everything
/// they can grant send the same document rather than restating it. The scope
/// the organization's DEFAULT administrator is reported with is
/// [`default_administrator_scope`], which is wider: only that administrator may
/// manage third-party policy types.
pub(crate) fn full_admin_scope() -> Value {
    json!({
        "AccountScope": { "AllAccountsEnabled": true },
        "OrganizationalUnitScope": { "AllOrganizationalUnitsEnabled": true },
        "RegionScope": { "AllRegionsEnabled": true },
        "PolicyTypeScope": { "AllPolicyTypesEnabled": true },
    })
}

/// The `AdminScope` the organization's DEFAULT administrator is REPORTED with:
/// [`full_admin_scope`], and a `PolicyTypeScope` that names every modelled
/// policy type as well as setting the flag — "the default administrator can
/// manage third-party firewalls and has full administrative scope"
/// (`AdminAccountSummary$DefaultAdmin`), while `AllPolicyTypesEnabled` on its
/// own allows "all Firewall Manager policy types, except for third-party policy
/// types" (`PolicyTypeScope$AllPolicyTypesEnabled`). The list is the model's own
/// `SecurityServiceType` catalog in the order the service reports it, so the
/// expectation is not a hand-written one.
///
/// It is NOT a scope a client may send, which is why it is not
/// [`full_admin_scope`]: a delegated administrator's `PolicyTypes` may not name
/// the third-party type.
///
/// `pub(crate)` so every suite reading the default administrator's reported
/// scope expects the same document.
pub(crate) fn default_administrator_scope() -> Value {
    let mut scope = full_admin_scope();
    scope["PolicyTypeScope"]["PolicyTypes"] = Value::Array(
        SECURITY_SERVICE_TYPE_VALUES
            .iter()
            .map(|name| Value::String(policy_type(name).to_string()))
            .collect(),
    );
    scope
}

/// One row of the scope table: a name for the assertion messages, and the
/// `AdminScope` a client sends.
struct ScopeCase {
    name: &'static str,
    scope: Value,
}

/// The administrative-scope class the persistence rule is asserted over.
///
/// The rows differ along what an `AdminScope` can vary in: which of its four
/// scopes are configured at all, whether a scope grants EVERYTHING
/// (`All…Enabled`), a LIST of named resources, or a list it EXCLUDES, the
/// COUNT of entries in that list (none, one, several), and the FORM of those
/// entries (account ids of different lengths, OU ids, Region names, policy
/// types). Every policy type named here comes from the model's own
/// `SecurityServiceType` catalog, and includes `NETWORK_ACL_COMMON` and
/// `IMPORT_NETWORK_FIREWALL`, which the issue did not cite.
fn scope_cases() -> Vec<ScopeCase> {
    vec![
        ScopeCase {
            // The minimum an AdminScope can be: nothing granted yet.
            name: "an empty scope",
            scope: json!({}),
        },
        ScopeCase {
            name: "all accounts",
            scope: json!({ "AccountScope": { "AllAccountsEnabled": true } }),
        },
        ScopeCase {
            name: "one named account",
            scope: json!({ "AccountScope": { "Accounts": [ACCOUNT] } }),
        },
        ScopeCase {
            name: "several named accounts of differing length",
            scope: json!({
                "AccountScope": { "Accounts": ["7", "000000000001", "99999999999999999999"] },
            }),
        },
        ScopeCase {
            name: "every account except the named ones",
            scope: json!({
                "AccountScope": {
                    "Accounts": ["555566667777"],
                    "ExcludeSpecifiedAccounts": true,
                },
            }),
        },
        ScopeCase {
            name: "an empty exclusion list",
            scope: json!({
                "AccountScope": { "Accounts": [], "ExcludeSpecifiedAccounts": true },
            }),
        },
        ScopeCase {
            name: "all organizational units",
            scope: json!({
                "OrganizationalUnitScope": { "AllOrganizationalUnitsEnabled": true },
            }),
        },
        ScopeCase {
            name: "named organizational units",
            scope: json!({
                "OrganizationalUnitScope": {
                    "OrganizationalUnits": ["ou-abc1-11111111", "ou-abc1-22222222"],
                },
            }),
        },
        ScopeCase {
            name: "every organizational unit except the named one",
            scope: json!({
                "OrganizationalUnitScope": {
                    "OrganizationalUnits": ["ou-abc1-33333333"],
                    "ExcludeSpecifiedOrganizationalUnits": true,
                },
            }),
        },
        ScopeCase {
            name: "all Regions",
            scope: json!({ "RegionScope": { "AllRegionsEnabled": true } }),
        },
        ScopeCase {
            name: "named Regions",
            scope: json!({
                "RegionScope": { "Regions": [REGION, OTHER_REGION, "ap-southeast-2"] },
            }),
        },
        ScopeCase {
            name: "all policy types",
            scope: json!({ "PolicyTypeScope": { "AllPolicyTypesEnabled": true } }),
        },
        ScopeCase {
            name: "named policy types from the modelled catalog",
            scope: json!({
                "PolicyTypeScope": {
                    "PolicyTypes": [
                        policy_type("NETWORK_ACL_COMMON"),
                        policy_type("IMPORT_NETWORK_FIREWALL"),
                        policy_type("SHIELD_ADVANCED"),
                    ],
                },
            }),
        },
        ScopeCase {
            name: "all four scopes at once",
            scope: json!({
                "AccountScope": { "Accounts": ["123456789012", "7"] },
                "OrganizationalUnitScope": {
                    "OrganizationalUnits": ["ou-abc1-44444444"],
                    "ExcludeSpecifiedOrganizationalUnits": true,
                },
                "RegionScope": { "Regions": [REGION] },
                "PolicyTypeScope": { "PolicyTypes": [policy_type("WAFV2")] },
            }),
        },
    ]
}

/// Onboard `account` with `scope`, asserting the 200 and the empty body
/// `PutAdminAccount` models. `pub(crate)` so a sibling suite onboards an
/// administrator through the same helper.
pub(crate) async fn put_admin_account(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    account: &str,
    scope: Option<&Value>,
) {
    let mut request = json!({ "AdminAccount": account });
    if let Some(scope) = scope {
        request["AdminScope"] = scope.clone();
    }
    let (status, body) = call(router, "PutAdminAccount", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutAdminAccount({account}) to answer 200, got {status} with \
         {body:?}"
    );
    assert_eq!(
        body,
        json!({}),
        "case {case:?}: PutAdminAccount models no output members, so the body must be empty, got \
         {body:?}"
    );
}

/// `PutAdminAccount` persists the scope it was sent and `GetAdminScope`
/// reports exactly that scope back — for every row of the scope table, over
/// account-id forms spanning the modelled `AWSAccountId`.
#[tokio::test]
async fn put_admin_account_persists_the_scope_that_get_admin_scope_reports() {
    for (index, case) in scope_cases().into_iter().enumerate() {
        // Each row is asserted on a different account-id form, so the rule is
        // not asserted only for one shape of identifier.
        let account = DELEGATED_ACCOUNTS[index % DELEGATED_ACCOUNTS.len()];
        let router = emulator();
        associate_admin(&router).await;
        let name = case.name;

        // Nothing is an administrator before the write.
        let (status, code, _, _) = admin_scope(&router, account).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ResourceNotFoundException"),
            "case {name:?} / {account}: before the write the account is no administrator, so \
             GetAdminScope must answer 400 ResourceNotFoundException, got {status} / {code:?}"
        );

        put_admin_account(&router, name, account, Some(&case.scope)).await;

        let (status, code, scope, organization) = admin_scope(&router, account).await;
        assert_eq!(
            (status, code.as_str()),
            (200, ""),
            "case {name:?} / {account}: expected GetAdminScope to answer 200 after the write, \
             got {status} / {code:?}"
        );
        assert_eq!(
            scope,
            normalize_scope(&case.scope),
            "case {name:?} / {account}: expected GetAdminScope to report the scope that was \
             written, got {scope:?}"
        );
        assert_eq!(
            organization,
            organization_status("ONBOARDING"),
            "case {name:?} / {account}: a just-onboarded administrator is still onboarding, got \
             {organization:?}"
        );

        // A read changes nothing a later caller sees.
        let (_, _, again, organization_again) = admin_scope(&router, account).await;
        assert_eq!(
            (again, organization_again),
            (scope.clone(), organization.clone()),
            "case {name:?} / {account}: a repeated GetAdminScope must answer identically"
        );
    }
}

/// The onboarding a `PutAdminAccount` starts is completed by the CLOCK: the
/// administrator is `ONBOARDING` straight after the call — so a caller acting
/// immediately still observes the transient status — and
/// `ONBOARDING_COMPLETE` once the span has passed, with its scope untouched.
#[tokio::test]
async fn the_onboarding_of_a_new_administrator_is_completed_by_the_clock() {
    let rows = [
        (
            "all accounts",
            DELEGATED_ACCOUNTS[0],
            json!({ "AccountScope": { "AllAccountsEnabled": true } }),
        ),
        (
            "named Regions and policy types",
            DELEGATED_ACCOUNTS[1],
            json!({
                "RegionScope": { "Regions": [REGION] },
                "PolicyTypeScope": { "PolicyTypes": [policy_type("WAFV2")] },
            }),
        ),
    ];

    for (case, account, scope) in rows {
        let router = emulator();
        associate_admin(&router).await;
        put_admin_account(&router, case, account, Some(&scope)).await;

        let (status, _, before, organization) = admin_scope(&router, account).await;
        assert_eq!(
            (status, organization.as_str()),
            (200, organization_status("ONBOARDING")),
            "case {case:?}: a caller reading straight after the call must still see the \
             transient status, got {status} / {organization:?}"
        );

        wait_out_the_onboarding();
        let (status, _, after, settled) = admin_scope(&router, account).await;
        assert_eq!(
            (status, settled.as_str()),
            (200, organization_status("ONBOARDING_COMPLETE")),
            "case {case:?}: once the onboarding span has passed the administrator is onboarded, \
             got {status} / {settled:?}"
        );
        assert_eq!(
            after, before,
            "case {case:?}: completing the onboarding must not change the scope, got {after:?}"
        );
    }
}

/// A repeated `PutAdminAccount` is idempotent, an absent `AdminScope` leaves
/// the stored one unchanged, and a different one replaces it — without
/// re-onboarding the account.
#[tokio::test]
async fn a_second_put_admin_account_updates_the_scope_in_place() {
    let account = DELEGATED_ACCOUNTS[0];
    let first = json!({ "AccountScope": { "Accounts": [ACCOUNT] } });
    let second = json!({
        "AccountScope": { "AllAccountsEnabled": true },
        "RegionScope": { "Regions": [REGION] },
    });

    let router = emulator();
    associate_admin(&router).await;
    put_admin_account(&router, "create", account, Some(&first)).await;
    wait_out_the_onboarding();

    // The same scope again: nothing changes, and the account is not onboarded
    // a second time.
    put_admin_account(&router, "same scope again", account, Some(&first)).await;
    let (status, _, scope, organization) = admin_scope(&router, account).await;
    assert_eq!(
        (status, scope.clone(), organization.as_str()),
        (
            200,
            normalize_scope(&first),
            organization_status("ONBOARDING_COMPLETE")
        ),
        "case \"same scope again\": a repeated write must leave the administrator as it was, got \
         {status} / {scope:?} / {organization:?}"
    );

    // No `AdminScope` at all: the stored scope is unchanged, not emptied.
    put_admin_account(&router, "no scope sent", account, None).await;
    let (_, _, scope, organization) = admin_scope(&router, account).await;
    assert_eq!(
        (scope.clone(), organization.as_str()),
        (
            normalize_scope(&first),
            organization_status("ONBOARDING_COMPLETE")
        ),
        "case \"no scope sent\": an absent AdminScope leaves the stored scope unchanged, got \
         {scope:?} / {organization:?}"
    );

    // A different scope: it replaces the stored one wholesale.
    put_admin_account(&router, "a different scope", account, Some(&second)).await;
    let (_, _, scope, organization) = admin_scope(&router, account).await;
    assert_eq!(
        (scope.clone(), organization.as_str()),
        (
            normalize_scope(&second),
            organization_status("ONBOARDING_COMPLETE")
        ),
        "case \"a different scope\": the update must replace the stored scope, got {scope:?} / \
         {organization:?}"
    );
}

/// The organization's DEFAULT administrator manages the whole organization, and
/// `PutAdminAccount` cannot narrow that: it is refused with the modelled
/// `InvalidOperationException` and the default administrator's scope still
/// reads as the full one.
#[tokio::test]
async fn the_default_administrator_has_full_scope_and_cannot_be_rescoped() {
    let full = default_administrator_scope();
    // The widest scope a client can SEND, for the rescoping attempt below.
    let sendable = full_admin_scope();

    for region in [REGION, OTHER_REGION] {
        let router = emulator();
        associate_admin(&router).await;

        let (status, code, scope, organization) = admin_scope(&router, ACCOUNT).await;
        assert_eq!(
            (status, code.as_str()),
            (200, ""),
            "region {region}: expected GetAdminScope of the default administrator to answer 200, \
             got {status} / {code:?}"
        );
        assert_eq!(
            scope,
            normalize_scope(&full),
            "region {region}: the default administrator has full administrative scope, got \
             {scope:?}"
        );
        assert_eq!(
            organization,
            organization_status("ONBOARDING_COMPLETE"),
            "region {region}: an associated default administrator is onboarded, got \
             {organization:?}"
        );

        // Narrower, wider and absent scopes alike: the account is the default
        // administrator, so there is nothing this operation can do to it.
        let rows = [
            ("a narrower scope", Some(json!({ "AccountScope": { "Accounts": ["7"] } }))),
            ("the full scope again", Some(sendable.clone())),
            ("no scope at all", None),
        ];
        for (case, sent) in rows {
            let mut request = json!({ "AdminAccount": ACCOUNT });
            if let Some(scope) = sent {
                request["AdminScope"] = scope;
            }
            let (status, body) = call_in(&router, "PutAdminAccount", &request, region).await;
            let code = error_code(&body);
            assert_eq!(
                (status, code.as_str()),
                (400, "InvalidOperationException"),
                "case {case:?} in {region}: rescoping the default administrator is not possible, \
                 so expected 400 InvalidOperationException, got {status} / {code:?} with {body:?}"
            );
        }

        let (_, _, scope, _) = admin_scope(&router, ACCOUNT).await;
        assert_eq!(
            scope,
            normalize_scope(&full),
            "region {region}: a refused PutAdminAccount must leave the default administrator's \
             scope untouched, got {scope:?}"
        );
    }
}

/// An account that was never onboarded as an administrator is no administrator
/// resource to report: the modelled `ResourceNotFoundException`, not an empty
/// scope.
#[tokio::test]
async fn an_account_that_is_no_administrator_is_not_found() {
    let router = emulator();
    associate_admin(&router).await;
    // One administrator IS onboarded, so "not found" cannot be an artefact of
    // an empty store.
    put_admin_account(&router, "seed", DELEGATED_ACCOUNTS[0], None).await;

    let unknown = ["555566667777", "1", "0", "123456789012345678901234567890"];
    for account in unknown {
        let (status, code, _, _) = admin_scope(&router, account).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ResourceNotFoundException"),
            "case {account:?}: expected 400 ResourceNotFoundException for an account that is no \
             administrator, got {status} / {code:?}"
        );
    }
}

/// An `AdminScope` that breaks one of the constraints the model documents is
/// refused with the modelled `InvalidInputException`, and the refusal writes
/// nothing — neither a new administrator nor a change to an existing one.
#[tokio::test]
async fn an_admin_scope_that_breaks_a_documented_constraint_is_refused_and_writes_nothing() {
    // Each row names the documented constraint it breaks.
    let rows = vec![
        (
            // "You can either enable management of all accounts through this
            // operation, or you can specify a list of accounts to manage in
            // AccountScope$Accounts. You cannot specify both."
            "all accounts and a list of accounts",
            json!({
                "AccountScope": { "AllAccountsEnabled": true, "Accounts": ["7"] },
            }),
        ),
        (
            // The same sentence, from AccountScope$ExcludeSpecifiedAccounts.
            "all accounts and an exclusion",
            json!({
                "AccountScope": {
                    "AllAccountsEnabled": true,
                    "ExcludeSpecifiedAccounts": true,
                },
            }),
        ),
        (
            // OrganizationalUnitScope$AllOrganizationalUnitsEnabled: "You can
            // either enable management of all OUs through this operation, or
            // you can specify OUs to manage … You cannot specify both."
            "all organizational units and a list of them",
            json!({
                "OrganizationalUnitScope": {
                    "AllOrganizationalUnitsEnabled": true,
                    "OrganizationalUnits": ["ou-abc1-11111111"],
                },
            }),
        ),
        (
            "all organizational units and an exclusion",
            json!({
                "OrganizationalUnitScope": {
                    "AllOrganizationalUnitsEnabled": true,
                    "ExcludeSpecifiedOrganizationalUnits": true,
                },
            }),
        ),
        (
            // PolicyTypeScope$AllPolicyTypesEnabled: "Third-party policy types
            // can only be managed by the Firewall Manager default
            // administrator."
            "a third-party policy type alone",
            json!({
                "PolicyTypeScope": { "PolicyTypes": [policy_type("THIRD_PARTY_FIREWALL")] },
            }),
        ),
        (
            "a third-party policy type among others",
            json!({
                "PolicyTypeScope": {
                    "PolicyTypes": [
                        policy_type("WAFV2"),
                        policy_type("THIRD_PARTY_FIREWALL"),
                        policy_type("DNS_FIREWALL"),
                    ],
                },
            }),
        ),
    ];

    let held = json!({ "AccountScope": { "Accounts": [ACCOUNT] } });
    for (case, scope) in &rows {
        let router = emulator();
        associate_admin(&router).await;
        let fresh = DELEGATED_ACCOUNTS[1];
        let existing = DELEGATED_ACCOUNTS[2];
        put_admin_account(&router, case, existing, Some(&held)).await;

        for account in [fresh, existing] {
            let (status, body) = call(
                &router,
                "PutAdminAccount",
                &json!({ "AdminAccount": account, "AdminScope": scope }),
            )
            .await;
            let code = error_code(&body);
            assert_eq!(
                (status, code.as_str()),
                (400, "InvalidInputException"),
                "case {case:?} / {account}: expected 400 InvalidInputException, got {status} / \
                 {code:?} with {body:?}"
            );
        }

        // Nothing was created for the account that was not an administrator…
        let (status, code, _, _) = admin_scope(&router, fresh).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: a refused PutAdminAccount must onboard no administrator, but \
             GetAdminScope({fresh}) now answers {status} / {code:?}"
        );
        // …and the administrator that did exist still holds the scope it held.
        let (_, _, scope_after, _) = admin_scope(&router, existing).await;
        assert_eq!(
            scope_after,
            normalize_scope(&held),
            "case {case:?}: a refused PutAdminAccount must leave the stored scope untouched, got \
             {scope_after:?}"
        );
    }
}

/// Both scope members that state the model's "you cannot specify both" rule are
/// weighed by ONE judgement, so each member's refusal is that one sentence over
/// that member's own three names, and each member accepts the same
/// combinations: the flag with nothing listed beside it (an absent and an empty
/// list specify the same nothing), and a list with an exclusion but no flag.
#[tokio::test]
async fn the_all_or_specified_rule_is_one_judgement_over_both_scope_members() {
    /// One `AdminScope` a client sends, and what that one judgement must answer
    /// for it: the refusal verbatim, or `None` for a scope it lets stand.
    struct Row {
        case: &'static str,
        scope: Value,
        refusal: Option<String>,
    }

    // One list entry per member, in the form the member's own model shape
    // takes: `AWSAccountId` is `^[0-9]+$`, an organizational unit id is an
    // AWS Organizations OU id.
    let listed_account = DELEGATED_ACCOUNTS[0];
    let listed_unit = "ou-abc1-11111111";
    let rows = vec![
        Row {
            case: "all accounts and a list of accounts",
            scope: json!({
                "AccountScope": { "AllAccountsEnabled": true, "Accounts": [listed_account] },
            }),
            refusal: Some(
                "AccountScope$AllAccountsEnabled and AccountScope$Accounts cannot both be \
                 specified: either enable management of all accounts or list the accounts to \
                 manage"
                    .to_string(),
            ),
        },
        Row {
            case: "all accounts and an exclusion",
            scope: json!({
                "AccountScope": { "AllAccountsEnabled": true, "ExcludeSpecifiedAccounts": true },
            }),
            refusal: Some(
                "AccountScope$AllAccountsEnabled and AccountScope$ExcludeSpecifiedAccounts \
                 cannot both be specified: either enable management of all accounts or exclude \
                 the accounts in AccountScope$Accounts"
                    .to_string(),
            ),
        },
        Row {
            case: "all organizational units and a list of them",
            scope: json!({
                "OrganizationalUnitScope": {
                    "AllOrganizationalUnitsEnabled": true,
                    "OrganizationalUnits": [listed_unit],
                },
            }),
            refusal: Some(
                "OrganizationalUnitScope$AllOrganizationalUnitsEnabled and \
                 OrganizationalUnitScope$OrganizationalUnits cannot both be specified: either \
                 enable management of all organizational units or list the ones to manage"
                    .to_string(),
            ),
        },
        Row {
            case: "all organizational units and an exclusion",
            scope: json!({
                "OrganizationalUnitScope": {
                    "AllOrganizationalUnitsEnabled": true,
                    "ExcludeSpecifiedOrganizationalUnits": true,
                },
            }),
            refusal: Some(
                "OrganizationalUnitScope$AllOrganizationalUnitsEnabled and \
                 OrganizationalUnitScope$ExcludeSpecifiedOrganizationalUnits cannot both be \
                 specified: either enable management of all organizational units or exclude the \
                 ones in OrganizationalUnitScope$OrganizationalUnits"
                    .to_string(),
            ),
        },
        Row {
            case: "all accounts with no account listed",
            scope: json!({ "AccountScope": { "AllAccountsEnabled": true } }),
            refusal: None,
        },
        Row {
            case: "all accounts with an empty list of accounts",
            scope: json!({ "AccountScope": { "AllAccountsEnabled": true, "Accounts": [] } }),
            refusal: None,
        },
        Row {
            case: "all organizational units with an empty list of them",
            scope: json!({
                "OrganizationalUnitScope": {
                    "AllOrganizationalUnitsEnabled": true,
                    "OrganizationalUnits": [],
                },
            }),
            refusal: None,
        },
        Row {
            case: "a list of accounts excluded, without the flag",
            scope: json!({
                "AccountScope": {
                    "Accounts": [listed_account],
                    "ExcludeSpecifiedAccounts": true,
                },
            }),
            refusal: None,
        },
        Row {
            case: "a list of organizational units excluded, without the flag",
            scope: json!({
                "OrganizationalUnitScope": {
                    "OrganizationalUnits": [listed_unit],
                    "ExcludeSpecifiedOrganizationalUnits": true,
                },
            }),
            refusal: None,
        },
    ];

    for row in &rows {
        let case = row.case;
        let router = emulator();
        associate_admin(&router).await;
        let account = DELEGATED_ACCOUNTS[1];
        let (status, body) = call(
            &router,
            "PutAdminAccount",
            &json!({ "AdminAccount": account, "AdminScope": row.scope }),
        )
        .await;

        let Some(expected) = row.refusal.as_deref() else {
            assert_eq!(
                status, 200,
                "case {case:?}: a scope that specifies nothing beside the flag must be accepted, \
                 got {status} with {body:?}"
            );
            let (status, code, stored, _) = admin_scope(&router, account).await;
            assert_eq!(
                (status, code.as_str()),
                (200, ""),
                "case {case:?}: GetAdminScope must report the accepted scope, got {status} / \
                 {code:?}"
            );
            assert_eq!(
                stored,
                normalize_scope(&row.scope),
                "case {case:?}: expected the stored scope to be {:?}, got {stored:?}",
                normalize_scope(&row.scope)
            );
            continue;
        };

        let code = error_code(&body);
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidInputException"),
            "case {case:?}: expected 400 InvalidInputException, got {status} / {code:?} with \
             {body:?}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the refusal {expected:?}, got {message:?}"
        );
        let (status, code, _, _) = admin_scope(&router, account).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: a refused PutAdminAccount must write nothing, but \
             GetAdminScope({account}) answers {status} / {code:?}"
        );
    }
}

/// An `AccountScope$Accounts` entry that is not an Amazon Web Services account
/// id is refused with a 400 client error and writes nothing.
#[tokio::test]
async fn an_account_scope_naming_a_non_account_is_refused() {
    // The model's `AWSAccountId` is `^[0-9]+$`, length 1..1024.
    let rows = [
        ("letters", json!(["not-an-account"])),
        ("an ARN", json!([format!("arn:aws:fms:{REGION}:{ACCOUNT}:policy/abc")])),
        ("an empty string", json!([""])),
        ("a valid id beside an invalid one", json!([ACCOUNT, "12a4"])),
    ];

    for (case, accounts) in rows {
        let router = emulator();
        associate_admin(&router).await;
        let account = DELEGATED_ACCOUNTS[0];

        let (status, body) = call(
            &router,
            "PutAdminAccount",
            &json!({
                "AdminAccount": account,
                "AdminScope": { "AccountScope": { "Accounts": accounts } },
            }),
        )
        .await;
        let code = error_code(&body);
        assert_eq!(
            status, 400,
            "case {case:?}: expected an account list that is not account ids to be refused with \
             400, got {status} / {code:?} with {body:?}"
        );
        assert!(
            code == "InvalidInputException" || code == "ValidationException",
            "case {case:?}: expected the refusal to carry a modelled client error code, got \
             {code:?} with {body:?}"
        );

        let (status, code, _, _) = admin_scope(&router, account).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: a refused PutAdminAccount must onboard no administrator, got \
             {status} / {code:?}"
        );
    }
}

/// An onboarded administrator manages the calling account exactly when its
/// `AccountScope` covers that account, which is what
/// `ListAdminsManagingAccount` reports beside the default administrator.
#[tokio::test]
async fn an_administrator_manages_the_caller_exactly_when_its_account_scope_covers_it() {
    let other = "555566667777";
    // Each row: the scope granted, and whether it covers the calling account.
    let rows = vec![
        (
            "all accounts",
            json!({ "AccountScope": { "AllAccountsEnabled": true } }),
            true,
        ),
        (
            "the caller is listed",
            json!({ "AccountScope": { "Accounts": [ACCOUNT] } }),
            true,
        ),
        (
            "another account is listed",
            json!({ "AccountScope": { "Accounts": [other] } }),
            false,
        ),
        (
            "another account is excluded",
            json!({
                "AccountScope": { "Accounts": [other], "ExcludeSpecifiedAccounts": true },
            }),
            true,
        ),
        (
            "the caller is excluded",
            json!({
                "AccountScope": { "Accounts": [ACCOUNT], "ExcludeSpecifiedAccounts": true },
            }),
            false,
        ),
        (
            "no account scope at all",
            json!({ "RegionScope": { "AllRegionsEnabled": true } }),
            false,
        ),
    ];

    for (case, scope, manages) in rows {
        let router = emulator();
        associate_admin(&router).await;
        let account = DELEGATED_ACCOUNTS[0];
        put_admin_account(&router, case, account, Some(&scope)).await;
        wait_out_the_onboarding();

        let (status, body) = call(&router, "ListAdminsManagingAccount", &json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListAdminsManagingAccount to answer 200, got {status} with \
             {body:?}"
        );
        let mut admins: Vec<String> = body["AdminAccounts"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .map(|value| value.as_str().unwrap_or_default().to_string())
            .collect();
        admins.sort();
        // The default administrator manages every account in the organization,
        // so it is always there; the onboarded one only when its scope covers
        // the caller.
        let mut expected = vec![ACCOUNT.to_string()];
        if manages {
            expected.push(account.to_string());
        }
        expected.sort();
        assert_eq!(
            admins, expected,
            "case {case:?}: expected the administrators managing the caller to be {expected:?}, \
             got {admins:?}"
        );

        // The onboarded administrator is an account of the organization from
        // then on, whatever its scope covers.
        let (status, body) = call(&router, "ListMemberAccounts", &json!({})).await;
        let members: Vec<String> = body["MemberAccounts"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .map(|value| value.as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListMemberAccounts to answer 200, got {status} with {body:?}"
        );
        assert!(
            members.contains(&account.to_string()),
            "case {case:?}: an onboarded administrator is a member account of the organization, \
             got {members:?}"
        );
    }
}

/// The number of administrator accounts an organization holds is bounded: the
/// bound itself is accepted, one past it is refused with the modelled
/// `LimitExceededException`, and updating an administrator that already exists
/// still succeeds at the bound.
#[tokio::test]
async fn the_number_of_administrator_accounts_is_bounded() {
    // The service's own bound, read off the behaviour rather than hard-coded:
    // onboard accounts until one is refused.
    let router = emulator();
    associate_admin(&router).await;

    let mut onboarded: Vec<String> = Vec::new();
    let mut refused: Option<(String, u16, String)> = None;
    for index in 0..64 {
        let account = format!("9000000000{index:02}");
        let (status, body) = call(
            &router,
            "PutAdminAccount",
            &json!({
                "AdminAccount": account,
                "AdminScope": { "AccountScope": { "AllAccountsEnabled": true } },
            }),
        )
        .await;
        if status == 200 {
            onboarded.push(account);
            continue;
        }
        refused = Some((account, status, error_code(&body)));
        break;
    }

    let (account, status, code) = refused.expect(
        "case bound: the number of administrator accounts must be bounded, but 64 of them were \
         onboarded",
    );
    assert_eq!(
        (status, code.as_str()),
        (400, "LimitExceededException"),
        "case bound: expected the write past the bound to answer 400 LimitExceededException, got \
         {status} / {code:?}"
    );
    assert!(
        !onboarded.is_empty(),
        "case bound: expected at least one administrator to be onboarded before the bound"
    );

    // The refused account was not stored…
    let (status, code, _, _) = admin_scope(&router, &account).await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ResourceNotFoundException"),
        "case bound: a refused PutAdminAccount must onboard no administrator, got {status} / \
         {code:?}"
    );
    // …and an UPDATE of one that exists is still answered at the bound: it
    // creates nothing.
    let held = &onboarded[0];
    put_admin_account(
        &router,
        "update at the bound",
        held,
        Some(&json!({ "AccountScope": { "Accounts": [ACCOUNT] } })),
    )
    .await;
    let (_, _, scope, _) = admin_scope(&router, held).await;
    assert_eq!(
        scope,
        normalize_scope(&json!({ "AccountScope": { "Accounts": [ACCOUNT] } })),
        "case \"update at the bound\": expected the update to replace the stored scope, got \
         {scope:?}"
    );
}

/// `PutAdminAccount` administers the organisation's Firewall Manager
/// administrators, which only the organization's management account can do, so
/// with no Firewall Manager administrator association it is refused with the
/// modelled HTTP 400 `InvalidOperationException` naming the calling account and
/// the organization's management account — whatever its payload and whichever
/// Region the request is signed for — before anything is read or written. The
/// read beside it is not in that class: `GetAdminScope` answers from its own
/// lookup of the account it names, so it is the modelled
/// `ResourceNotFoundException` for an account that is no administrator.
#[tokio::test]
async fn both_operations_are_refused_without_an_administrator_association() {
    let payloads = vec![
        (
            "PutAdminAccount with a scope",
            "PutAdminAccount",
            json!({
                "AdminAccount": DELEGATED_ACCOUNTS[0],
                "AdminScope": { "AccountScope": { "AllAccountsEnabled": true } },
            }),
        ),
        (
            "PutAdminAccount with no scope",
            "PutAdminAccount",
            json!({ "AdminAccount": DELEGATED_ACCOUNTS[1] }),
        ),
        (
            "PutAdminAccount with a scope that is invalid anyway",
            "PutAdminAccount",
            json!({
                "AdminAccount": DELEGATED_ACCOUNTS[2],
                "AdminScope": { "AccountScope": { "AllAccountsEnabled": true, "Accounts": ["7"] } },
            }),
        ),
    ];

    for region in [REGION, OTHER_REGION] {
        let router = emulator();
        for (case, operation, body) in &payloads {
            let (status, answered) = call_in(&router, operation, body, region).await;
            let code = error_code(&answered);
            assert_eq!(
                (status, code.as_str()),
                (400, "InvalidOperationException"),
                "case {case:?} in {region}: with no administrator association expected 400 \
                 InvalidOperationException, got {status} / {code:?} with {answered:?}"
            );
            let message = error_message(&answered);
            assert!(
                message.contains(ACCOUNT),
                "case {case:?} in {region}: the refusal's message is built from state, so it must \
                 name the calling account and the organization's management account, got \
                 {message:?}"
            );
        }

        // The read answers from its own lookup instead, for the calling account
        // and for an account no record of the store names alike.
        for account in [ACCOUNT, DELEGATED_ACCOUNTS[0]] {
            let (status, answered) = call_in(
                &router,
                "GetAdminScope",
                &json!({ "AdminAccount": account }),
                region,
            )
            .await;
            let code = error_code(&answered);
            assert_eq!(
                (status, code.as_str()),
                (400, "ResourceNotFoundException"),
                "case {account} in {region}: an account that is no administrator is this read's \
                 own not-found, got {status} / {code:?} with {answered:?}"
            );
        }

        // The refused writes stored nothing: once an administrator IS
        // associated, none of those accounts is an administrator.
        associate_admin(&router).await;
        for account in &DELEGATED_ACCOUNTS[..3] {
            let (status, code, _, _) = admin_scope(&router, account).await;
            assert_eq!(
                (status, code.as_str()),
                (400, "ResourceNotFoundException"),
                "region {region}: a refused PutAdminAccount must write nothing, but \
                 GetAdminScope({account}) answers {status} / {code:?}"
            );
        }
    }
}

/// The DEFAULT administrator's reported `PolicyTypeScope` names every modelled
/// policy type, the third-party one included.
///
/// `AllPolicyTypesEnabled` on its own allows "all Firewall Manager policy types,
/// except for third-party policy types. Third-party policy types can only be
/// managed by the Firewall Manager default administrator"
/// (`PolicyTypeScope$AllPolicyTypesEnabled`), while this is the administrator
/// that "can manage third-party firewalls and has full administrative scope"
/// (`AdminAccountSummary$DefaultAdmin`) — so the flag alone would report this
/// administrator as barred from the one policy type only it may manage, and the
/// `PolicyTypes` list beside it is what states that type.
#[tokio::test]
async fn the_default_administrators_reported_scope_names_every_policy_type() {
    let router = emulator();
    associate_admin(&router).await;

    let (status, code, scope, organization) = admin_scope(&router, ACCOUNT).await;
    assert_eq!(
        (status, code.as_str(), organization.as_str()),
        (200, "", organization_status("ONBOARDING_COMPLETE")),
        "expected GetAdminScope of the default administrator to be served, got {status} / \
         {code:?} / {organization:?}"
    );
    assert_eq!(
        scope,
        normalize_scope(&default_administrator_scope()),
        "the default administrator's whole reported scope must grant everything each of its \
         four scopes can grant, got {scope:?}"
    );

    let reported = list(&scope["PolicyTypeScope"], "PolicyTypes");
    let reported = reported.as_array().cloned().unwrap_or_default();
    // Asserted over the model's own `SecurityServiceType` catalog, so no policy
    // type of it is left out of the expectation — `NETWORK_ACL_COMMON` and
    // `IMPORT_NETWORK_FIREWALL`, which the issue did not cite, among them.
    for name in SECURITY_SERVICE_TYPE_VALUES {
        assert!(
            reported.contains(&json!(policy_type(name))),
            "case {name:?}: the default administrator's reported PolicyTypes must name every \
             modelled policy type, got {reported:?}"
        );
    }
    assert!(
        flag(&scope["PolicyTypeScope"], "AllPolicyTypesEnabled"),
        "the default administrator's scope allows all policy types, got {scope:?}"
    );
}

/// One row of the policy-type table: a name for the assertion messages, the
/// scope an administrator holds, and which policy types that scope grants.
struct PolicyTypeCase {
    name: &'static str,
    scope: AdminScope,
    manages: fn(&str) -> bool,
}

/// An `AdminScope` whose only configured scope is a `PolicyTypeScope` with
/// these members — the member pair the rule below is asserted over. Each named
/// policy type is checked against the model's own catalog by [`policy_type`].
fn policy_type_scope(policy_types: Option<&[&str]>, all_policy_types_enabled: bool) -> AdminScope {
    AdminScope {
        policy_type_scope: Some(PolicyTypeScope {
            policy_types: policy_types.map(|named| {
                named
                    .iter()
                    .map(|name| policy_type(name).to_string())
                    .collect()
            }),
            all_policy_types_enabled,
        }),
        ..AdminScope::default()
    }
}

/// A `PolicyTypeScope`'s two members are INDEPENDENT grants, and the policy
/// types an administrator may manage are the ones either of them covers: the
/// listed `PolicyTypes` — "the list of policy types that the specified Firewall
/// Manager administrator can manage" — plus, when `AllPolicyTypesEnabled` is
/// set, every policy type "except for third-party policy types".
///
/// The rule is read through the service's OWN resolution of a scope document,
/// the one every status and refusal it derives from a scope goes through, so the
/// document `GetAdminScope` reports above and the policy types it grants cannot
/// disagree: the default administrator's derived scope is the first row.
#[test]
fn a_policy_type_scope_grants_what_either_of_its_members_names() {
    assert!(
        SECURITY_SERVICE_TYPE_VALUES.contains(&SECURITY_SERVICE_THIRD_PARTY_FIREWALL),
        "the model's SecurityServiceType catalog must carry the third-party policy type, got \
         {SECURITY_SERVICE_TYPE_VALUES:?}"
    );

    // The rows differ along what a PolicyTypeScope can vary in: whether the
    // flag is set, whether a list is named at all, the COUNT of entries in it
    // (none, one, several), and whether it names the third-party type that only
    // the default administrator may manage.
    let cases = vec![
        PolicyTypeCase {
            name: "the default administrator's derived scope",
            scope: default_admin_scope(),
            manages: |_| true,
        },
        PolicyTypeCase {
            name: "all policy types enabled, none listed",
            scope: policy_type_scope(None, true),
            manages: |policy_type| policy_type != SECURITY_SERVICE_THIRD_PARTY_FIREWALL,
        },
        PolicyTypeCase {
            name: "all policy types enabled and the third-party type listed",
            scope: policy_type_scope(Some(&[SECURITY_SERVICE_THIRD_PARTY_FIREWALL]), true),
            manages: |_| true,
        },
        PolicyTypeCase {
            name: "two listed policy types",
            scope: policy_type_scope(
                Some(&["NETWORK_ACL_COMMON", "IMPORT_NETWORK_FIREWALL"]),
                false,
            ),
            manages: |policy_type| {
                policy_type == "NETWORK_ACL_COMMON" || policy_type == "IMPORT_NETWORK_FIREWALL"
            },
        },
        PolicyTypeCase {
            name: "one listed policy type",
            scope: policy_type_scope(Some(&["SHIELD_ADVANCED"]), false),
            manages: |policy_type| policy_type == "SHIELD_ADVANCED",
        },
        PolicyTypeCase {
            name: "an empty list",
            scope: policy_type_scope(Some(&[]), false),
            manages: |_| false,
        },
        PolicyTypeCase {
            name: "no policy type scope at all",
            scope: AdminScope::default(),
            manages: |_| false,
        },
    ];

    for case in cases {
        let name = case.name;
        for policy_type in SECURITY_SERVICE_TYPE_VALUES {
            let granted = admin_scope_manages_policy_type(&case.scope, policy_type);
            assert_eq!(
                granted,
                (case.manages)(policy_type),
                "case {name:?} / {policy_type:?}: expected the scope to grant it = {}, got \
                 {granted} for {:?}",
                (case.manages)(policy_type),
                case.scope
            );
        }
    }
}

/// Where the caller's organization holds the CALLING account, which is what an
/// administrator's `OrganizationalUnitScope` is read against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CallerPlacement {
    /// Directly under the organization's root, so in no organizational unit at
    /// all — where creating an organization puts its management account.
    UnderTheRoot,
    /// In the organizational unit directly under the root.
    InTheUnit,
    /// In a CHILD of that unit, so the unit above is on the account's path: a
    /// unit holds "all accounts in the OU and in any of its child OUs".
    InTheChildUnit,
}

/// The organizational units this suite builds the organization's hierarchy
/// from. Their ids are MINTED by AWS Organizations, so a row names them by what
/// they are rather than by a literal id.
struct Hierarchy {
    /// The unit directly under the organization's root.
    unit: String,
    /// A unit under [`Hierarchy::unit`].
    child_unit: String,
    /// A unit under the root that holds no account at all.
    other_unit: String,
}

/// Create one organizational unit under `parent` in AWS Organizations, the way
/// that service's own `CreateOrganizationalUnit` does — a minted id, the path
/// under its parent and the edge from that parent — and report its id.
///
/// `pub(crate)` so the sibling suite that reads a policy's scope through an
/// administrator's `OrganizationalUnitScope` builds its hierarchy with the same
/// helper rather than keeping a second copy of it.
pub(crate) fn create_unit(engine: &Arc<engine::InMemoryEngine>, parent: &str) -> String {
    with_organization(engine, |store| {
        let root_suffix = store
            .root()
            .expect("the organization has a root")
            .suffix()
            .to_string();
        let organization = store
            .organization
            .as_ref()
            .expect("the caller manages an organization")
            .id
            .clone();
        let id = store
            .mint_organizational_unit_id(&root_suffix)
            .expect("a fresh organizational unit id");
        let path = store
            .path_under(parent, &id)
            .expect("the parent has a path in the organization");
        store.insert_organizational_unit(organizations::OrganizationalUnitRecord {
            arn: format!("arn:aws:organizations::{ACCOUNT}:ou/{organization}/{id}"),
            name: format!("unit-{id}"),
            id: id.clone(),
            parent_id: parent.to_string(),
            path,
            tags: Vec::new(),
        });
        id
    })
}

/// Hold `account` under `parent` in the organization's hierarchy, as moving an
/// account does: ONE account edge, under its new parent only. `pub(crate)` for
/// the reason [`create_unit`] is.
pub(crate) fn place_account(engine: &Arc<engine::InMemoryEngine>, account: &str, parent: &str) {
    with_organization(engine, |store| {
        for children in store.children.values_mut() {
            children.retain(|child| {
                !(child.id == account && child.child_type == organizations::CHILD_TYPE_ACCOUNT)
            });
        }
        store
            .children
            .entry(parent.to_string())
            .or_default()
            .push(organizations::ChildRef {
                id: account.to_string(),
                child_type: organizations::CHILD_TYPE_ACCOUNT.to_string(),
            });
    });
}

/// Record the organization the caller manages in AWS Organizations with the
/// three units of a [`Hierarchy`], and hold the calling account where
/// `placement` says: who belongs to an organization, and which organizational
/// unit holds which of its accounts, is that service's own state, so the
/// hierarchy an `OrganizationalUnitScope` names is seeded THERE.
fn seed_hierarchy(engine: &Arc<engine::InMemoryEngine>, placement: CallerPlacement) -> Hierarchy {
    with_organization(engine, |store| {
        store.clear_membership();
        store.create_organization(organizations::DEFAULT_FEATURE_SET);
    });
    let root = with_organization(engine, |store| {
        store
            .root()
            .expect("the organization has a root")
            .id
            .clone()
    });
    let unit = create_unit(engine, &root);
    let child_unit = create_unit(engine, &unit);
    let other_unit = create_unit(engine, &root);
    let parent = match placement {
        CallerPlacement::UnderTheRoot => root,
        CallerPlacement::InTheUnit => unit.clone(),
        CallerPlacement::InTheChildUnit => child_unit.clone(),
    };
    place_account(engine, ACCOUNT, &parent);
    Hierarchy {
        unit,
        child_unit,
        other_unit,
    }
}

/// One row of the organizational-unit scope table: the `AdminScope` an
/// administrator is onboarded with, and whether it manages the calling account
/// at a given placement of that account.
struct UnitScopeRow {
    name: &'static str,
    scope: Value,
    manages: fn(CallerPlacement) -> bool,
}

/// The class the rule is read over: every form the model gives an
/// `OrganizationalUnitScope` — all units enabled, a list of units, a list it
/// excludes instead, and no unit scope at all — against each unit of the
/// hierarchy a listed row can name (the one under the root, a child of it, and
/// one holding nothing).
fn unit_scope_rows(hierarchy: &Hierarchy) -> Vec<UnitScopeRow> {
    let Hierarchy {
        unit,
        child_unit,
        other_unit,
    } = hierarchy;
    vec![
        UnitScopeRow {
            // "A boolean value that indicates if the administrator can apply
            // policies to all OUs within an organization. If true, the
            // administrator can manage all OUs within the organization."
            name: "all organizational units",
            scope: json!({ "OrganizationalUnitScope": { "AllOrganizationalUnitsEnabled": true } }),
            manages: |_| true,
        },
        UnitScopeRow {
            // "If ExcludeSpecifiedOrganizationalUnits is set to false, then the
            // Firewall Manager administrator can only apply policies to the OUs
            // in this list" — and an OU holds the accounts in it and in any of
            // its child OUs.
            name: "the unit under the root listed",
            scope: json!({
                "OrganizationalUnitScope": { "OrganizationalUnits": [unit] },
            }),
            manages: |placement| {
                matches!(
                    placement,
                    CallerPlacement::InTheUnit | CallerPlacement::InTheChildUnit
                )
            },
        },
        UnitScopeRow {
            name: "the child unit listed",
            scope: json!({
                "OrganizationalUnitScope": { "OrganizationalUnits": [child_unit] },
            }),
            manages: |placement| placement == CallerPlacement::InTheChildUnit,
        },
        UnitScopeRow {
            name: "a unit holding no account listed",
            scope: json!({
                "OrganizationalUnitScope": { "OrganizationalUnits": [other_unit] },
            }),
            manages: |_| false,
        },
        UnitScopeRow {
            name: "two units listed",
            scope: json!({
                "OrganizationalUnitScope": { "OrganizationalUnits": [other_unit, child_unit] },
            }),
            manages: |placement| placement == CallerPlacement::InTheChildUnit,
        },
        UnitScopeRow {
            // "If ExcludeSpecifiedOrganizationalUnits is set to true, then the
            // Firewall Manager administrator can apply policies to all OUs in
            // the organization except for the OUs in this list."
            name: "the unit under the root excluded",
            scope: json!({
                "OrganizationalUnitScope": {
                    "OrganizationalUnits": [unit],
                    "ExcludeSpecifiedOrganizationalUnits": true,
                },
            }),
            manages: |placement| {
                !matches!(
                    placement,
                    CallerPlacement::InTheUnit | CallerPlacement::InTheChildUnit
                )
            },
        },
        UnitScopeRow {
            name: "the child unit excluded",
            scope: json!({
                "OrganizationalUnitScope": {
                    "OrganizationalUnits": [child_unit],
                    "ExcludeSpecifiedOrganizationalUnits": true,
                },
            }),
            manages: |placement| placement != CallerPlacement::InTheChildUnit,
        },
        UnitScopeRow {
            name: "a unit holding no account excluded",
            scope: json!({
                "OrganizationalUnitScope": {
                    "OrganizationalUnits": [other_unit],
                    "ExcludeSpecifiedOrganizationalUnits": true,
                },
            }),
            manages: |_| true,
        },
        UnitScopeRow {
            // The control: a scope that configures no `OrganizationalUnitScope`
            // and no `AccountScope` grants no account at all.
            name: "no organizational unit scope at all",
            scope: json!({ "RegionScope": { "AllRegionsEnabled": true } }),
            manages: |_| false,
        },
    ]
}

/// The administrator accounts `ListAdminsManagingAccount` reports, walked page
/// by page so the answer does not depend on the page bound.
async fn managing_admins(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
) -> Vec<String> {
    let mut accounts = Vec::new();
    let mut request = json!({ "MaxResults": 2 });
    loop {
        let (status, body) = call(router, "ListAdminsManagingAccount", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListAdminsManagingAccount to answer 200, got {status} with \
             {body:?}"
        );
        for account in body["AdminAccounts"].as_array().cloned().unwrap_or_default() {
            accounts.push(account.as_str().unwrap_or_default().to_string());
        }
        match body["NextToken"].as_str() {
            Some(token) => request = json!({ "MaxResults": 2, "NextToken": token }),
            None => break,
        }
    }
    accounts.sort();
    accounts
}

/// An onboarded administrator manages the calling account when its
/// `OrganizationalUnitScope` covers an organizational unit the organization
/// holds that account in, just as it does when its `AccountScope` names the
/// account: `AdminScope$OrganizationalUnitScope` "defines the Organizations
/// organizational units (OUs) that the specified Firewall Manager administrator
/// can apply policies to", and `ListAdminsManagingAccount` "only returns the
/// managing administrators that have the requested account within their
/// AdminScope".
///
/// Read over every form the model gives that member, crossed with where the
/// organization holds the calling account — directly under its root, in the unit
/// under the root, and in a child of that unit. The hierarchy is AWS
/// Organizations' own state, so it is seeded in that service's store on the
/// shared engine; every assertion is made over the awsJson1_1 wire.
#[tokio::test]
async fn an_administrator_manages_the_caller_when_its_organizational_unit_scope_covers_it() {
    for placement in [
        CallerPlacement::UnderTheRoot,
        CallerPlacement::InTheUnit,
        CallerPlacement::InTheChildUnit,
    ] {
        // One emulator per placement, with every row's administrator onboarded
        // into the same organization: they differ only in the scope they hold,
        // so one page of `ListAdminsManagingAccount` answers for all of them.
        let (router, engine) = emulator_with_engine();
        let hierarchy = seed_hierarchy(&engine, placement);
        associate_admin(&router).await;

        let rows = unit_scope_rows(&hierarchy);
        let accounts: Vec<String> = (0..rows.len())
            .map(|index| format!("9000000000{index:02}"))
            .collect();
        for (row, account) in rows.iter().zip(&accounts) {
            let case = format!("{placement:?} / {}", row.name);
            // An administrator "must be a member of the organization that was
            // onboarded to Firewall Manager", which is Organizations' own state.
            record_member_account(&engine, account);
            put_admin_account(&router, &case, account, Some(&row.scope)).await;
        }
        // The scopes are in force once the onboarding the writes started has
        // completed.
        wait_out_the_onboarding();

        let reported = managing_admins(&router, &format!("{placement:?}")).await;
        let mut expected: Vec<String> = rows
            .iter()
            .zip(&accounts)
            .filter(|(row, _)| (row.manages)(placement))
            .map(|(_, account)| account.clone())
            .collect();
        // The default administrator's scope is the whole organization, so it
        // manages the caller at every placement.
        expected.push(ACCOUNT.to_string());
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {placement:?}: expected the administrators managing the caller to be \
             {expected:?}, got {reported:?}"
        );

        // Row by row, so a failure names the scope that answered wrongly.
        for (row, account) in rows.iter().zip(&accounts) {
            let manages = (row.manages)(placement);
            assert_eq!(
                reported.contains(account),
                manages,
                "case {placement:?} / {}: expected the administrator holding {} to manage the \
                 caller {manages}, got the page {reported:?}",
                row.name,
                row.scope
            );
        }
    }
}
