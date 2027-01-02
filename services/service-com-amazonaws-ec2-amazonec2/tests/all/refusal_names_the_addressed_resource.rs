// SPDX-License-Identifier: CC0-1.0

//! WHICH resource an EC2 authorization refusal says the call was refused ON — driven end to
//! end over the wire the service speaks, with the role, its policies and the session held by
//! the IAM and STS services mounted on the SAME engine.
//!
//! THE RULE UNDER TEST: an EC2 action that supports resource-level permissions is judged
//! against the resources the REQUEST addresses ("Actions, resources, and condition keys for
//! Amazon EC2", IAM Service Authorization Reference), and an EC2 request addresses them by ID
//! while IAM names them by ARN — so every id kind a request can carry is read as the resource
//! type its prefix fixes, and a refusal names THAT resource. An id kind the reading does not
//! know would be judged, and refused, over every resource instead: the clause naming the
//! resource would simply be missing from the message a caller reads.
//!
//! The rows span the id kinds the reading turns into ARNs — the transit gateway family
//! (including its policy table), the traffic mirror family, a Verified Access resource, an
//! IPAM pool, a VPN gateway — and each asserts the ARN the refusal names is the one that id's
//! resource type publishes. The last row is the control: an action judged over EVERY resource
//! (the `Describe` family) names none, so the clause is a property of the ACTION and not a
//! decoration on every refusal.

use smithy_server_runtime::MultiServiceRouter;

use super::account_wide_read_authorization::{ACCOUNT_KEY_ID, REGION, emulator, statement};
use super::denied_launch_probe_encoded_message::{assumed, role_with};
use super::ec2_query::{API_VERSION, error_code, error_message};

/// EC2's error code for a caller that may not perform the action it asked for.
const UNAUTHORIZED_OPERATION: &str = "UnauthorizedOperation";

/// The role every row's session is minted of: it allows an action of ANOTHER service, so
/// nothing about EC2 is allowed and every row below is refused for the absence of a grant.
const ROLE_NAME: &str = "addressed-resource-role";

/// One EC2 call signed by `akid`.
async fn ec2_as(
    router: &MultiServiceRouter,
    akid: &str,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    super::ec2_query::query_call_as(router, REGION, "ec2", API_VERSION, akid, action, params).await
}

/// The ARN of the `resource_type` resource `resource_id` names in [`REGION`], as this emulator
/// builds every ARN.
fn resource_arn(resource_type: &str, resource_id: &str) -> String {
    ::engine::emulator_arn("ec2", REGION, &format!("{resource_type}/{resource_id}"))
}

/// RULE: a refusal of an action judged on the resources the request addresses names the ARN of
/// each id kind the request carried, and an action judged over every resource names none.
#[tokio::test]
async fn a_refusal_names_the_resource_the_request_addressed() {
    let router = emulator();
    let case = "a session whose role allows nothing of this service";
    role_with(&router, case, ROLE_NAME, &statement("Allow", "sns:*", "*")).await;
    let (akid, principal, _) = assumed(&router, case, ROLE_NAME, "addressed", None).await;

    // (the operation, the member carrying the id, the id, the resource type its prefix fixes)
    let rows: &[(&str, &str, &str, &str)] = &[
        (
            "DeleteTransitGatewayPolicyTable",
            "TransitGatewayPolicyTableId",
            "tgw-ptb-0123456789abcdef0",
            "transit-gateway-policy-table",
        ),
        (
            "DeleteTransitGateway",
            "TransitGatewayId",
            "tgw-0123456789abcdef0",
            "transit-gateway",
        ),
        (
            "DeleteTransitGatewayConnectPeer",
            "TransitGatewayConnectPeerId",
            "tgw-connect-peer-0123456789abcdef0",
            "transit-gateway-connect-peer",
        ),
        (
            "DeleteTransitGatewayMulticastDomain",
            "TransitGatewayMulticastDomainId",
            "tgw-mcast-domain-0123456789abcdef0",
            "transit-gateway-multicast-domain",
        ),
        (
            "DeleteTrafficMirrorSession",
            "TrafficMirrorSessionId",
            "tms-0123456789abcdef0",
            "traffic-mirror-session",
        ),
        (
            "DeleteTrafficMirrorTarget",
            "TrafficMirrorTargetId",
            "tmt-0123456789abcdef0",
            "traffic-mirror-target",
        ),
        (
            "DeleteVerifiedAccessInstance",
            "VerifiedAccessInstanceId",
            "vai-0123456789abcdef0",
            "verified-access-instance",
        ),
        (
            "DeleteIpamPool",
            "IpamPoolId",
            "ipam-pool-0123456789abcdef0",
            "ipam-pool",
        ),
        (
            "DeleteVpnGateway",
            "VpnGatewayId",
            "vgw-0123456789abcdef0",
            "vpn-gateway",
        ),
    ];

    for (action, member, resource_id, resource_type) in rows {
        let case = format!("{action} naming {resource_id}");
        let (status, body) = ec2_as(&router, &akid, action, &[(member, resource_id)]).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (403, UNAUTHORIZED_OPERATION),
            "case {case:?}: the call must be refused as unauthorized, got {status} {body}"
        );
        let message = error_message(&body);
        let expected = format!(
            "User: {principal} is not authorized to perform: ec2:{action} on resource: {}",
            resource_arn(resource_type, resource_id)
        );
        assert!(
            message.contains(&expected),
            "case {case:?}: expected the refusal to name the resource ({expected:?}), got \
             {message:?}"
        );
    }

    // The control: an action IAM judges over every resource names none, so the clause above is
    // a property of the action rather than of every refusal.
    let case = "an action judged over every resource";
    let (status, body) = ec2_as(&router, &akid, "DescribeVpcs", &[]).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (403, UNAUTHORIZED_OPERATION),
        "case {case:?}: the read must be refused as unauthorized, got {status} {body}"
    );
    assert!(
        !error_message(&body).contains("on resource:"),
        "case {case:?}: expected no resource to be named, got {:?}",
        error_message(&body)
    );

    // And the account's own credential is served the same call, so the rows above are about the
    // policies in force and not about the requests being unservable.
    let (status, body) = ec2_as(&router, ACCOUNT_KEY_ID, "DescribeVpcs", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the account's own credential must be served, got {status} {body}"
    );
}

/// RULE: a refusal of the delete of a transit gateway POLICY TABLE hands the caller the encoded
/// authorization failure message of that very decision, after the pointer at the record of it —
/// "only certain Amazon Web Services operations return an encoded message"
/// (`sts:DecodeAuthorizationMessage`), and this operation's recorded contract is one of them.
#[tokio::test]
async fn the_policy_table_delete_hands_over_the_encoded_authorization_message() {
    let router = emulator();
    let case = "a session whose role allows nothing of this service";
    role_with(&router, case, ROLE_NAME, &statement("Allow", "sns:*", "*")).await;
    let (akid, _, _) = assumed(&router, case, ROLE_NAME, "encoded", None).await;

    let (status, body) = ec2_as(
        &router,
        &akid,
        "DeleteTransitGatewayPolicyTable",
        &[(
            "TransitGatewayPolicyTableId",
            "tgw-ptb-0123456789abcdef0",
        )],
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (403, UNAUTHORIZED_OPERATION),
        "case {case:?}: the delete must be refused as unauthorized, got {status} {body}"
    );
    let message = error_message(&body);
    let (stated, blob) =
        super::denied_launch_probe_encoded_message::sentence_and_blob(case, &message);
    assert!(
        !blob.is_empty(),
        "case {case:?}: expected the refusal to close with the encoded message, got {message:?}"
    );
    assert!(
        super::ec2_query::refusal_authorization_id(&stated).is_some(),
        "case {case:?}: expected the pointer at the authorization details, got {message:?}"
    );
}
