// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule: a hypervisor this service holds no record of is refused
//! the same way whichever MEMBER of the request named it, and a record this service DOES
//! hold is never refused that way whatever the request goes on to state about it.
//!
//! A hypervisor is named two ways here. By its ARN: the member an operation resolves in
//! order to read, write or act on the record (`HypervisorArn`, `ServerArn`), and the one
//! member the tagging operations resolve ANY resource of this service by (`ResourceARN` /
//! `ResourceArn`), whose kind is read off the ARN. By its HOST: the configuration test,
//! whose input carries no hypervisor ARN at all — `GatewayArn`, `Host`, `Username` and
//! `Password` are its only members
//! (`smithy_query(query="shape",shape="TestHypervisorConfigurationInput")`) — so the
//! hypervisor it reaches is resolved by the host the record carries. Either way the resource
//! the action requires is a hypervisor this service does not have, so the refusal is the one
//! this service states for that condition: the modelled `ResourceNotFoundException` at HTTP
//! 400 with `ErrorCode` `HypervisorNotFound` and the fixed sentence for it, and nothing is
//! written.
//!
//! The carve-out is the other half of the rule: what a request states ABOUT a record this
//! service holds is not a missing hypervisor. A credential pair that is none of the held
//! record's makes the whole request one this service will not act on, as a `GatewayArn`
//! naming no gateway does for the same operation, and a held record carrying no property
//! mappings is a missing MAPPINGS resource — three answers no held record may collapse onto
//! the missing-hypervisor one.
//!
//! Every case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter`,
//! reusing the harness of `gateway_lifecycle`, so what is asserted is the wire behaviour.
//!
//! The table below spans the class the rule generalises over: every member that can name a
//! hypervisor, crossed with hypervisors that came to be missing in different ways (never
//! imported, imported and deleted) and hosts differing in form and in length — including
//! each published bound of the modelled `Host` and a host a record was imported at and then
//! deleted from.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::gateway_lifecycle::{build_engine, build_router, call, create, Reply};
use crate::gateway_server_association::{arn_of, import};
use crate::hypervisor_configuration_test::{message_of, store_snapshot};
use crate::hypervisor_credentials::{import_with, test_with};

/// What one refusal said, reduced to the parts a client branches on.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Refusal {
    status: u16,
    /// The awsJson error discriminator, namespace stripped.
    shape: Option<String>,
    /// The `ErrorCode` member of the modelled error shape.
    error_code: Option<String>,
    message: String,
}

fn refusal_of(reply: &Reply) -> Refusal {
    Refusal {
        status: reply.status,
        shape: reply.code.clone(),
        error_code: reply.str_at("/ErrorCode").map(str::to_string),
        message: message_of(reply),
    }
}

/// The refusal this service states for a hypervisor it holds no record of. Written out here
/// rather than read off the crate, so what is asserted does not depend on the code under
/// test: the status this service answers the condition with, the modelled shape that carries
/// it, the `ErrorCode` naming the kind of resource that is missing, and AWS's fixed sentence
/// for it.
fn missing_hypervisor() -> Refusal {
    Refusal {
        status: 400,
        shape: Some("ResourceNotFoundException".to_string()),
        error_code: Some("HypervisorNotFound".to_string()),
        message: "The hypervisor is not found.".to_string(),
    }
}

/// The refusal this service states for a request whose PARAMETERS it will not act on.
fn invalid_parameters() -> Refusal {
    Refusal {
        status: 400,
        shape: Some("ValidationException".to_string()),
        error_code: Some("InvalidParameter".to_string()),
        message: "The specified request contains invalid parameters.".to_string(),
    }
}

/// The refusal this service states for a hypervisor it DOES hold that carries no property
/// mappings — its own kind of missing resource, with its own code and sentence.
fn missing_mappings() -> Refusal {
    Refusal {
        status: 400,
        shape: Some("ResourceNotFoundException".to_string()),
        error_code: Some("HypervisorPropertyMappingsNotFound".to_string()),
        message: "The hypervisor property mappings is not found.".to_string(),
    }
}

/// An IAM role ARN the modelled `IamRoleArn` pattern accepts
/// (`smithy_query(query="operation",operation="PutHypervisorPropertyMappings")`), so the put
/// below is refused for the hypervisor it cannot resolve and not for its own members.
fn mappings_role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/backup-gateway-two-ways",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// One request that names a hypervisor, and the member it names it by.
struct Route {
    case: String,
    /// The input member that carried the hypervisor's identity, for the assertion message.
    member: &'static str,
    operation: &'static str,
    body: Value,
}

/// Every request that names a hypervisor by an ARN the store holds no record under, over the
/// members that can carry one: the member each operation resolves on its own, and the one
/// member the tagging operations resolve any resource of this service by.
///
/// `live_gateway` is a gateway this store really holds, so the association's gateway end is
/// never the end that is refused.
fn arn_routes(case: &str, arn: &str, live_gateway: &str) -> Vec<Route> {
    let named = |member: &'static str, operation: &'static str, body: Value| Route {
        case: format!("{case} named by {member} of {operation}"),
        member,
        operation,
        body,
    };
    vec![
        named(
            "HypervisorArn",
            "GetHypervisor",
            json!({ "HypervisorArn": arn }),
        ),
        named(
            "HypervisorArn",
            "UpdateHypervisor",
            json!({ "HypervisorArn": arn, "Name": "renamed" }),
        ),
        named(
            "HypervisorArn",
            "DeleteHypervisor",
            json!({ "HypervisorArn": arn }),
        ),
        named(
            "HypervisorArn",
            "GetHypervisorPropertyMappings",
            json!({ "HypervisorArn": arn }),
        ),
        named(
            "HypervisorArn",
            "PutHypervisorPropertyMappings",
            json!({
                "HypervisorArn": arn,
                "IamRoleArn": mappings_role_arn(),
                "VmwareToAwsTagMappings": [{
                    "VmwareCategory": "department",
                    "VmwareTagName": "finance",
                    "AwsTagKey": "Department",
                    "AwsTagValue": "Finance",
                }],
            }),
        ),
        named(
            "ServerArn",
            "AssociateGatewayToServer",
            json!({ "GatewayArn": live_gateway, "ServerArn": arn }),
        ),
        named(
            "ResourceARN",
            "TagResource",
            json!({ "ResourceARN": arn, "Tags": [{ "Key": "env", "Value": "test" }] }),
        ),
        named(
            "ResourceArn",
            "ListTagsForResource",
            json!({ "ResourceArn": arn }),
        ),
        named(
            "ResourceARN",
            "UntagResource",
            json!({ "ResourceARN": arn, "TagKeys": ["env"] }),
        ),
    ]
}

/// Hosts no hypervisor of this endpoint carries, differing in the form and the length a host
/// takes: `Host` is `@length(min: 3, max: 128)` with pattern `^.+$`
/// (`smithy_query(query="shape",shape="Host")`), so the pattern constrains nothing beyond
/// non-emptiness and the extremes are the published bounds.
fn hosts_carried_by_no_record() -> Vec<(&'static str, String)> {
    vec![
        ("an IPv4 host", "203.0.113.201".to_string()),
        ("an FQDN host", "vcenter.example.invalid".to_string()),
        ("the 3-character minimum", "a.b".to_string()),
        (
            "the 128-character maximum",
            format!("{}.invalid", "h".repeat(128 - ".invalid".len())),
        ),
        ("a host carrying spaces", "the other hypervisor box".to_string()),
    ]
}

/// RULE: a hypervisor this service holds no record of takes one refusal — the modelled
/// `ResourceNotFoundException` at HTTP 400 with `ErrorCode` `HypervisorNotFound` and the
/// fixed sentence for it — whichever member of the request named that hypervisor, an ARN
/// member or the `Host` of the operation that carries no hypervisor ARN at all; and no
/// refusal writes anything.
#[tokio::test]
async fn every_member_that_names_a_missing_hypervisor_takes_one_refusal() {
    let engine = build_engine();
    let router = build_router(&engine);

    // A gateway this store really holds, so the operations that carry one beside the
    // hypervisor are refused for the hypervisor end and not for the gateway end.
    let live_gateway = create(&router, "gw-named-two-ways").await;

    // A hypervisor this service really minted and then deleted: its ARN was served here, and
    // the host it was imported at was carried by a record, so neither refusal below can be
    // about the shape of what the request carried.
    let deleted_host = "198.51.100.91";
    let deleted = import(&router, "hv-named-two-ways-deleted", deleted_host).await;
    let removed = call(
        &router,
        "DeleteHypervisor",
        &json!({ "HypervisorArn": deleted.clone() }),
    )
    .await;
    assert_eq!(
        removed.status, 200,
        "DeleteHypervisor must answer 200 before its ARN and host are reused as missing, \
         got {} {:?}",
        removed.status, removed.body
    );

    let mut routes = arn_routes(
        "a hypervisor that was never imported",
        &arn_of("hypervisor", "hype-2b2b2b2b"),
        &live_gateway,
    );
    routes.extend(arn_routes(
        "a hypervisor that was imported and deleted",
        &deleted,
        &live_gateway,
    ));
    for (case, host) in hosts_carried_by_no_record() {
        routes.push(Route {
            case: format!("{case} carried by no record"),
            member: "Host",
            operation: "TestHypervisorConfiguration",
            body: json!({ "GatewayArn": live_gateway, "Host": host }),
        });
    }
    routes.push(Route {
        case: "the host of a record that was imported and deleted".to_string(),
        member: "Host",
        operation: "TestHypervisorConfiguration",
        body: json!({ "GatewayArn": live_gateway, "Host": deleted_host }),
    });

    let before = store_snapshot(&engine);
    let expected = missing_hypervisor();
    let mut answers: BTreeSet<Refusal> = BTreeSet::new();
    let mut members: BTreeSet<&'static str> = BTreeSet::new();
    for Route {
        case,
        member,
        operation,
        body,
    } in routes
    {
        let reply = call(&router, operation, &body).await;
        let answer = refusal_of(&reply);
        assert_eq!(
            answer, expected,
            "case {case:?}: {operation}, which names the hypervisor by {member}, must answer \
             {expected:?}, got {answer:?}"
        );
        let host = body.get("Host").and_then(Value::as_str).unwrap_or("");
        assert!(
            host.is_empty() || !answer.message.contains(host),
            "case {case:?}: the refusal must not echo the host the request carried, got \
             {answer:?}"
        );
        answers.insert(answer);
        members.insert(member);
    }

    // Stated as the invariant too, so a status, a code or a wording that drifts in only SOME
    // of the members fails here even if the expectation above were updated with it.
    assert_eq!(
        answers.len(),
        1,
        "one condition must be answered one way whichever member named the hypervisor, got \
         {answers:?}"
    );
    assert_eq!(
        members,
        BTreeSet::from(["Host", "HypervisorArn", "ResourceARN", "ResourceArn", "ServerArn"]),
        "every member that can name a hypervisor must be driven, got {members:?}"
    );
    assert_eq!(
        store_snapshot(&engine),
        before,
        "no refusal of a missing hypervisor may change what a later caller sees"
    );
}

/// RULE (the carve-out half): a hypervisor this service DOES hold is never refused as a
/// missing one — what the request states ABOUT it is refused for what it is, as the whole
/// request's parameters or as the mappings resource the held record carries none of.
#[tokio::test]
async fn a_record_this_service_holds_is_never_refused_as_a_missing_hypervisor() {
    let engine = build_engine();
    let router = build_router(&engine);

    let live_gateway = create(&router, "gw-held-record-carve-out").await;
    let host = "198.51.100.92";
    let held = import_with(
        &router,
        "hv-held-record-carve-out",
        host,
        Some("Administrator@vsphere.local"),
        Some("Pa55word!"),
    )
    .await;

    let before = store_snapshot(&engine);
    // Each row names a condition about the record this service HOLDS, and the answer that
    // condition has: never the missing hypervisor, because the hypervisor is there.
    let rows: Vec<(&str, Refusal, Reply)> = vec![
        (
            "a username that is not the held record's",
            invalid_parameters(),
            test_with(
                &router,
                &live_gateway,
                host,
                Some("someone-else"),
                Some("Pa55word!"),
            )
            .await,
        ),
        (
            "a password that is not the held record's",
            invalid_parameters(),
            test_with(
                &router,
                &live_gateway,
                host,
                Some("Administrator@vsphere.local"),
                Some("another-password"),
            )
            .await,
        ),
        (
            "a gateway this service does not hold, for a host it does",
            invalid_parameters(),
            test_with(
                &router,
                &arn_of("gateway", "bgw-2222222222222222"),
                host,
                None,
                None,
            )
            .await,
        ),
        (
            "the property mappings a held record carries none of",
            missing_mappings(),
            call(
                &router,
                "GetHypervisorPropertyMappings",
                &json!({ "HypervisorArn": held }),
            )
            .await,
        ),
    ];

    let missing = missing_hypervisor();
    for (case, expected, reply) in rows {
        let answer = refusal_of(&reply);
        assert_eq!(
            answer, expected,
            "case {case:?}: must answer {expected:?}, got {answer:?}"
        );
        assert_ne!(
            answer, missing,
            "case {case:?}: a hypervisor this service holds must never be refused as a \
             missing one"
        );
    }

    // And the configuration the held record really is still passes, so the refusals above are
    // about what the request stated and not about the record.
    let passed = test_with(
        &router,
        &live_gateway,
        host,
        Some("Administrator@vsphere.local"),
        Some("Pa55word!"),
    )
    .await;
    assert_eq!(
        passed.status, 200,
        "the configuration the held record carries must still pass, got {} {:?}",
        passed.status, passed.body
    );
    assert_eq!(
        store_snapshot(&engine),
        before,
        "neither a refusal nor a passing test may change what a later caller sees"
    );
}
