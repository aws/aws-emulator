// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule of `TestHypervisorConfiguration`, which "tests your
//! hypervisor configuration to validate that backup gateway can connect with the
//! hypervisor and its resources"
//! (`smithy_query(query="operation",operation="TestHypervisorConfiguration")`): the
//! configuration is judged WHOLE — every parameter of it is resolved against the records
//! this service holds, and which answer a disagreeing parameter takes is decided by what
//! that member IS.
//!
//! * The `GatewayArn` and the hypervisor's `Username` / `Password` are parameters of the
//!   configuration the caller asked this service to judge, so either disagreeing with the
//!   store makes the whole REQUEST one this service will not act on: the common
//!   `ValidationException` at HTTP 400 with `ErrorCode` `InvalidParameter` and the fixed
//!   sentence of that condition. The two take the SAME answer, because they are the same
//!   kind of member — which is what this suite asserts directly, rather than one half at a
//!   time.
//! * The `Host` names the hypervisor the test is to reach, a resource this call resolves,
//!   so a host no record carries takes the one missing-hypervisor refusal this service
//!   gives everywhere: `ResourceNotFoundException` at HTTP 400 with `ErrorCode`
//!   `HypervisorNotFound`.
//! * No parameter of the configuration is ever answered with the missing-GATEWAY refusal
//!   the operations that act on a gateway give, and no disagreement is reported as a
//!   connection that was made.
//! * A credential neither the request nor the record states contradicts nothing, so it
//!   narrows the test no further, and the test passes with an empty 200 only when every
//!   parameter agrees with a record the store holds.
//!
//! Every case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter`,
//! reusing the harness of `gateway_lifecycle`, the refusal reading of
//! `gateway_arn_refusal_depends_on_what_it_names` and the credential tables of
//! `hypervisor_credentials`, so what is asserted is the wire behaviour and the only way a
//! request can see what an earlier one wrote is the shared store.
//!
//! The table spans the class: credential pairs differing in form and in length (each
//! published bound of the modelled members), requests stating both credentials, one alone
//! and neither, records holding a pair and holding none, every way a stated pair can differ
//! from a stored one, each end of the configuration missing on its own, and two ends
//! disagreeing at once — rather than one recorded request.

use std::collections::BTreeMap;

use serde_json::json;

use crate::gateway_arn_refusal_depends_on_what_it_names::{
    invalid_parameters, not_found, refusal_of, Refusal, GATEWAY_NOT_FOUND, HYPERVISOR_NOT_FOUND,
    HYPERVISOR_NOT_FOUND_MESSAGE,
};
use crate::gateway_lifecycle::{build_engine, build_router, create, never_created_arn};
use crate::hypervisor_configuration_test::store_snapshot;
use crate::hypervisor_credentials::{
    a_different_credential, credential_pairs, credentials_that_are_not, import_with, test_with,
};

/// The host the credentialed configuration of each scene is imported at, and a second one
/// imported with no credentials at all. Both satisfy the modelled `Host`
/// (`@length(min: 3, max: 128)`, pattern `^.+$`).
const HOST: &str = "198.51.100.40";
const UNCREDENTIALED_HOST: &str = "vcenter.open.example.com";

/// A host no record of either scene carries.
const ABSENT_HOST: &str = "203.0.113.200";

/// The cases the final invariants name, so the three members' answers are compared to each
/// other and not only to a row's expectation.
const MISSING_GATEWAY_CASE: &str = "a gateway that was never created";
const CONTRADICTED_CREDENTIALS_CASE: &str = "neither the stored username nor the stored password";
const ABSENT_HOST_CASE: &str = "a host no record of this service carries";

/// What a configuration test answers: the empty 200 of a configuration this service holds
/// every parameter of, or the refusal a disagreeing parameter takes.
type Answer = Option<Refusal>;

/// The service's one missing-hypervisor refusal — the answer the member that names a
/// resource this call resolves takes.
fn hypervisor_missing() -> Answer {
    Some(not_found(
        HYPERVISOR_NOT_FOUND,
        HYPERVISOR_NOT_FOUND_MESSAGE,
    ))
}

/// The refusal a parameter of the configuration under test takes.
fn request_refused() -> Answer {
    Some(invalid_parameters())
}

/// One `TestHypervisorConfiguration` request: its three parameters and the answer the rule
/// decides for it.
struct Row {
    case: String,
    gateway_arn: String,
    host: String,
    username: Option<String>,
    password: Option<String>,
    expected: Answer,
}

fn row(
    case: &str,
    gateway_arn: &str,
    host: &str,
    username: Option<String>,
    password: Option<String>,
    expected: Answer,
) -> Row {
    Row {
        case: case.to_string(),
        gateway_arn: gateway_arn.to_string(),
        host: host.to_string(),
        username,
        password,
        expected,
    }
}

/// Every request of one scene: a gateway the store holds, a configuration at [`HOST`]
/// holding `username` / `password`, and one at [`UNCREDENTIALED_HOST`] holding neither.
fn rows_for(gateway: &str, username: &str, password: &str) -> Vec<Row> {
    let absent_gateway = never_created_arn();
    let mut rows = vec![
        // Every parameter agrees with the record the host resolves to.
        row(
            "every parameter agrees",
            gateway,
            HOST,
            Some(username.to_string()),
            Some(password.to_string()),
            None,
        ),
        // A credential the request omits states nothing about that member, so the
        // configuration's own stands: both members are optional.
        row("neither credential stated", gateway, HOST, None, None, None),
        row(
            "the stored username alone",
            gateway,
            HOST,
            Some(username.to_string()),
            None,
            None,
        ),
        row(
            "the stored password alone",
            gateway,
            HOST,
            None,
            Some(password.to_string()),
            None,
        ),
        // A record that holds no credential has nothing for a stated pair to contradict.
        row(
            "a configuration holding no credentials, with a pair stated",
            gateway,
            UNCREDENTIALED_HOST,
            Some(username.to_string()),
            Some(password.to_string()),
            None,
        ),
        // The gateway end: a parameter of the configuration, so the whole request is
        // refused — never the missing-gateway answer the operations that act on a gateway
        // give.
        row(
            MISSING_GATEWAY_CASE,
            &absent_gateway,
            HOST,
            Some(username.to_string()),
            Some(password.to_string()),
            request_refused(),
        ),
        // The host end: the resource this call resolves, so it takes the service's one
        // missing-hypervisor refusal.
        row(
            ABSENT_HOST_CASE,
            gateway,
            ABSENT_HOST,
            Some(username.to_string()),
            Some(password.to_string()),
            hypervisor_missing(),
        ),
        // A host no record carries is still the missing hypervisor, whatever the request
        // states for the credentials of a record there is none of.
        row(
            "a host no record carries, with credentials that are not the stored pair",
            gateway,
            ABSENT_HOST,
            Some(a_different_credential(username)),
            Some(a_different_credential(password)),
            hypervisor_missing(),
        ),
        // Where two ends disagree at once, the configuration is resolved in one order —
        // the gateway, then the hypervisor the host names, then that record's credentials —
        // so the first parameter that disagrees is the one answered for.
        row(
            "a gateway that was never created and a host no record carries",
            &absent_gateway,
            ABSENT_HOST,
            Some(username.to_string()),
            Some(password.to_string()),
            request_refused(),
        ),
    ];

    // The credential end: a parameter of the same configuration, refused the same way the
    // gateway end is, however the stated pair differs from the stored one.
    for (case, stated_username, stated_password) in credentials_that_are_not(username, password) {
        rows.push(row(
            &case,
            gateway,
            HOST,
            stated_username,
            stated_password,
            request_refused(),
        ));
    }
    rows.push(row(
        "a gateway that was never created and credentials that are not the stored pair",
        &absent_gateway,
        HOST,
        Some(a_different_credential(username)),
        Some(a_different_credential(password)),
        request_refused(),
    ));

    rows
}

/// RULE: every parameter of the configuration `TestHypervisorConfiguration` is asked to
/// test is judged against the records this service holds, and the answer a disagreeing
/// parameter takes is decided by what the member is — the gateway ARN and the credentials
/// are parameters of the configuration, so they refuse the whole request, one way; the host
/// names the hypervisor the call resolves, so it takes this service's missing-hypervisor
/// refusal; and the test passes only when every parameter agrees, writing nothing either
/// way.
#[tokio::test]
async fn every_parameter_of_the_configuration_is_judged_by_what_its_member_is() {
    for (pair_case, username, password) in credential_pairs() {
        // One store per credential pair, so what its rows assert over is exactly what the
        // scene wrote.
        let engine = build_engine();
        let router = build_router(&engine);

        let gateway = create(&router, "gw-under-test").await;
        import_with(
            &router,
            "hv-credentialed",
            HOST,
            Some(username.as_str()),
            Some(password.as_str()),
        )
        .await;
        import_with(&router, "hv-open", UNCREDENTIALED_HOST, None, None).await;

        // The scene is complete, so from here on the store is what no configuration test
        // may change: the operation TESTS a configuration, it mints nothing and moves no
        // status.
        let before = store_snapshot(&engine);

        let mut answers: BTreeMap<String, Answer> = BTreeMap::new();
        for case in rows_for(&gateway, &username, &password) {
            let reply = test_with(
                &router,
                &case.gateway_arn,
                &case.host,
                case.username.as_deref(),
                case.password.as_deref(),
            )
            .await;
            let answer: Answer = match &case.expected {
                // A configuration this service holds every parameter of passes with an
                // empty 200: the modelled output declares no members, so the answer IS the
                // 200 and the body carries nothing.
                None => {
                    assert_eq!(
                        (reply.status, &reply.body),
                        (200, &json!({})),
                        "case {pair_case:?} / {:?}: a configuration this service holds \
                         every parameter of must pass with an empty 200, got {} {:?}",
                        case.case,
                        reply.status,
                        reply.body
                    );
                    None
                }
                // The refusal is compared whole — status, error shape, `ErrorCode` and the
                // sentence AWS states for the condition — so a reworded sentence, or one
                // carrying a value the request sent, fails here.
                Some(expected) => {
                    let refused = refusal_of(&reply);
                    assert_eq!(
                        &refused,
                        expected,
                        "case {pair_case:?} / {:?}: the configuration test must answer what \
                         the member that disagrees is, got {refused:?}",
                        case.case
                    );
                    Some(refused)
                }
            };
            answers.insert(case.case.clone(), answer);
        }

        // The two parameters of the configuration under test take ONE answer: that is the
        // premise the gateway half's departure from this service's missing-resource refusal
        // rests on, so the credential half must not answer differently.
        let gateway_half = answers
            .get(MISSING_GATEWAY_CASE)
            .expect("the missing-gateway row ran");
        let credential_half = answers
            .get(CONTRADICTED_CREDENTIALS_CASE)
            .expect("the contradicted-credential row ran");
        assert_eq!(
            gateway_half, credential_half,
            "case {pair_case:?}: the gateway and the credentials are parameters of one \
             configuration, so they must take one answer, got {gateway_half:?} and \
             {credential_half:?}"
        );

        // And the member that names a resource this call resolves does NOT share it.
        let host_half = answers
            .get(ABSENT_HOST_CASE)
            .expect("the absent-host row ran");
        assert_ne!(
            host_half, gateway_half,
            "case {pair_case:?}: a host no record carries is a missing resource and not an \
             invalid request, got {host_half:?}"
        );

        // No parameter of a configuration is ever answered with the missing-GATEWAY refusal
        // the operations that act on a gateway give.
        for (case, answer) in &answers {
            assert_ne!(
                answer
                    .as_ref()
                    .and_then(|refusal| refusal.error_code.as_deref()),
                Some(GATEWAY_NOT_FOUND),
                "case {pair_case:?} / {case:?}: a parameter of the configuration under test \
                 must not take the missing-gateway refusal, got {answer:?}"
            );
        }

        // Nothing above wrote: every record, every member and every id counter is what the
        // scene left.
        assert_eq!(
            store_snapshot(&engine),
            before,
            "case {pair_case:?}: a configuration test must leave the store exactly as it \
             found it"
        );
    }
}
