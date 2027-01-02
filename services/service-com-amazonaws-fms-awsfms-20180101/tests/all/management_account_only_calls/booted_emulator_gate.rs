// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what the management-account-only gate answers on an emulator whose
//! account belongs to an organization ANOTHER account manages: every control plane mounted,
//! and no store seeded by hand.
//!
//! RULE: the organization an account belongs to is recorded by a REQUEST to AWS
//! Organizations — a mounted control plane records none, and accepting the invitation to
//! join one that this account has received is what makes it a member of an organization
//! another account manages — so once that request is served, every Firewall Manager call the
//! model reserves to the organization's management account is refused for this caller with
//! the modelled `InvalidOperationException` naming the calling account and that management
//! account. The management account named is the one AWS Organizations itself reports as
//! `Organization$MasterAccountId` (`DescribeOrganization`, "This operation can be called
//! from any account in the organization"), read here over the wire, so the two control
//! planes can never contradict each other.
//!
//! What is NOT in that class is asserted beside it: a read a caller makes about its OWN
//! account is not an action only the management account can perform, so `GetAdminScope`
//! for the calling account is answered from this service's own lookup — its modelled
//! `ResourceNotFoundException` while the organization holds no administration — and
//! `GetAdminAccount` likewise.
//!
//! Asserted as a TABLE over what the rule generalises over: the OPERATION (the
//! enumeration, the write, and the read of another account's scope), the payload forms
//! each admits (no members, a page bound, a scope, and account ids spanning
//! `AWSAccountId`'s own `^[0-9]+$` from one digit upwards), the signing REGION (this
//! refusal names accounts, not a Region), each call made twice — a refusal is not a
//! one-shot a repeat turns into a success — and several independent boots.
//!
//! The parent suite [`super`] asserts the same gate over every membership topology a
//! store can be seeded into; this one asserts it over the membership a CLIENT establishes
//! over the wire.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::{http, MultiServiceRouter};

use crate::administrator_gated_operations::error_message;
use crate::policy_lifecycle::{call_in, error_code, ACCOUNT, REGION};

/// A second Region, so the refusal is shown not to depend on the Region a request is
/// signed for.
const OTHER_SIGNING_REGION: &str = "eu-central-1";

/// How many independent boots each rule is asserted over, so an answer that happened to be
/// right once cannot carry the assertion.
const BOOTS: usize = 2;

/// A booted emulator the account has JOINED an organization on: one shared engine with
/// BOTH control planes mounted on one router, the way `core/router/src/lib.rs` assembles
/// them, and the invitation to join an organization that this account received accepted
/// over AWS Organizations' own wire — which is what makes it a member of an organization
/// another account manages. No store is written by hand.
async fn emulator_in_a_member_account() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router
        .register_service(
            service_com_amazonaws_fms_awsfms_20180101::EmulatedService::new(Arc::clone(&engine)),
        )
        .register_service(
            service_com_amazonaws_organizations_awsorganizationsv20161128::EmulatedService::new(
                engine,
            ),
        );

    let listed = organizations(&router, "ListHandshakesForAccount", &json!({})).await;
    let handshake_id = listed["Handshakes"][0]["Id"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("setup: the environment presents one invitation to answer, got {listed:?}")
        })
        .to_owned();
    organizations(
        &router,
        "AcceptHandshake",
        &json!({ "HandshakeId": handshake_id }),
    )
    .await;
    router
}

/// One AWS Organizations call over that service's own wire (`POST /` with an
/// `X-Amz-Target`, `awsJson1_1`), required to be served.
async fn organizations(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSOrganizationsV20161128.{operation}"),
        )
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/organizations/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=deadbeef",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a valid request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case AWS Organizations {operation}: expected 200, got {status} with {answered:?}"
    );
    answered
}

/// `Organization$MasterAccountId` as AWS Organizations reports it to this caller, read
/// over the wire: the account the refusals below have to name.
async fn management_account_reported_by_organizations(router: &MultiServiceRouter) -> String {
    let body = organizations(router, "DescribeOrganization", &json!({})).await;
    let management = body["Organization"]["MasterAccountId"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(
        management.len() == 12 && management.chars().all(|digit| digit.is_ascii_digit()),
        "case DescribeOrganization: expected a MasterAccountId matching ^\\d{{12}}$, got \
         {body:?}"
    );
    assert_ne!(
        management, ACCOUNT,
        "case DescribeOrganization: the account this emulator serves is a member of an \
         organization it does not manage, got {body:?}"
    );
    management
}

/// The refusal the live service words for a caller performing an action only the
/// organization's management account can perform. The fixed text is the requirement; the
/// two accounts in it are state — the account the request is made by, and the
/// organization's management account. Spelled out here rather than imported, so a wrong
/// constant in the implementation cannot make this suite pass.
fn management_account_refusal(caller: &str, management_account: &str) -> String {
    format!(
        "{caller} is not the management account of the Organization but is attempting to \
         perform an action that only the Organization management account can perform. The \
         Organization management account is {management_account}"
    )
}

/// Every call this service reserves to the organization's management account, with payload
/// forms that differ in shape: no members at all, a page bound, a scope, and the account
/// ids `AWSAccountId` (`^[0-9]+$`, length 1..1024) admits, from one digit up.
fn management_account_only_calls() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "the enumeration with no members",
            "ListAdminAccountsForOrganization",
            json!({}),
        ),
        (
            "the enumeration with a page bound",
            "ListAdminAccountsForOrganization",
            json!({ "MaxResults": 1 }),
        ),
        (
            "the write naming a 12-digit account",
            "PutAdminAccount",
            json!({ "AdminAccount": "123456789012" }),
        ),
        (
            "the write naming a one-digit account, with a scope",
            "PutAdminAccount",
            json!({
                "AdminAccount": "9",
                "AdminScope": {
                    "OrganizationalUnitScope": { "AllOrganizationalUnitsEnabled": true }
                },
            }),
        ),
        (
            "the scope read of a 12-digit account that administers nothing",
            "GetAdminScope",
            json!({ "AdminAccount": "999999999999" }),
        ),
        (
            "the scope read of a one-digit account",
            "GetAdminScope",
            json!({ "AdminAccount": "1" }),
        ),
    ]
}

/// On an emulator the account has joined an organization on, it is a member of an
/// organization it does not manage, so every call reserved to that organization's
/// management account is refused with the modelled `InvalidOperationException` naming the
/// caller and the management account AWS Organizations reports — in either Region, twice
/// over.
#[tokio::test]
async fn a_booted_emulator_refuses_every_management_account_only_call() {
    for boot in 1..=BOOTS {
        let router = emulator_in_a_member_account().await;
        let management = management_account_reported_by_organizations(&router).await;
        let expected = management_account_refusal(ACCOUNT, &management);

        for region in [REGION, OTHER_SIGNING_REGION] {
            for (name, operation, payload) in management_account_only_calls() {
                for round in 1..=2 {
                    let case = format!("{name} in {region} on boot {boot}, call {round}");
                    let (status, body) = call_in(&router, operation, &payload, region).await;
                    assert_eq!(
                        status, 400,
                        "case {case}: expected 400, got {status} with {body:?}"
                    );
                    assert_eq!(
                        error_code(&body),
                        "InvalidOperationException",
                        "case {case}: expected InvalidOperationException, got {body:?}"
                    );
                    assert_eq!(
                        error_message(&body),
                        expected,
                        "case {case}: expected the refusal naming the caller and the \
                         organization's management account, got {body:?}"
                    );
                }
            }
        }

        // The management account AWS Organizations reports has not moved under the refused
        // calls, so the two control planes still agree.
        let after = management_account_reported_by_organizations(&router).await;
        assert_eq!(
            after, management,
            "case boot {boot}: a refused call changes no membership, got {after} after \
             {management}"
        );
    }
}

/// The contrast, in the same boot: a read a caller makes about its OWN account is not an
/// action only the management account can perform, so it is answered from this service's
/// own lookup — the modelled `ResourceNotFoundException` while the organization holds no
/// Firewall Manager administration — and so is the read of the administrator account
/// itself.
#[tokio::test]
async fn a_booted_emulator_answers_a_callers_own_reads_from_its_own_lookup() {
    for boot in 1..=BOOTS {
        let router = emulator_in_a_member_account().await;
        let management = management_account_reported_by_organizations(&router).await;
        let refusal = management_account_refusal(ACCOUNT, &management);

        let own_reads: Vec<(&str, Value)> = vec![
            ("GetAdminScope", json!({ "AdminAccount": ACCOUNT })),
            ("GetAdminAccount", json!({})),
        ];
        for (operation, payload) in own_reads {
            for round in 1..=2 {
                let case = format!("{operation} on boot {boot}, call {round}");
                let (status, body) = call_in(&router, operation, &payload, REGION).await;
                assert_eq!(
                    status, 400,
                    "case {case}: expected 400, got {status} with {body:?}"
                );
                assert_eq!(
                    error_code(&body),
                    "ResourceNotFoundException",
                    "case {case}: a read about the caller's own account is answered from \
                     this service's own lookup, got {body:?}"
                );
                assert_ne!(
                    error_message(&body),
                    refusal,
                    "case {case}: this read is not refused as a management-account-only \
                     call, got {body:?}"
                );
            }
        }
    }
}
