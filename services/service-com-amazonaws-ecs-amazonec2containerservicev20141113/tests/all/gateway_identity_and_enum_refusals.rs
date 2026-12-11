// SPDX-License-Identifier: CC0-1.0

//! What IDENTIFIES a gateway, and how the gateway surface words a value outside an enum's set.
//!
//! The rules under test, each over a table that spans its class rather than the one request
//! that exposed it:
//!
//! 1. A gateway's ARN names the gateway rather than the name a request asked for: its
//!    resource part is `gateway/<name>/<id>`, where `<id>` is the identifier Amazon ECS mints
//!    for that gateway. Two gateways created under ONE name — the second after the first was
//!    deleted — therefore carry different ARNs, every read reports the ARN the create answered,
//!    and the whole ARN names the gateway back.
//! 2. A request member of this surface whose value is not one its modelled enum publishes is
//!    refused HTTP 400 `InvalidParameterException` naming the member as the model spells it,
//!    quoting the value the request carried and listing the values the enum publishes — while
//!    the older operations of this API keep their own wording for the same condition, which is
//!    what the contrast rows assert.
//! 3. `maxAlbCount` is "the maximum number of Application Load Balancers that the gateway
//!    manages", so a ceiling of none is no ceiling a gateway can run under and either call
//!    naming one is refused with nothing written, while the documented default and anything
//!    above it are served: the member states a default and no cap.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door
//! a client uses, so nothing reaches into the state struct and a response that is not computed
//! from persisted state cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, gateway_arn_of, ok, refusal, register_definition, service, string,
};
use crate::express_gateway_services::infrastructure_role;

/// The error code every refusal here carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// Create one gateway named `name`, with the `hostSharedAlb` configuration `configuration`,
/// and answer the ARN the create reported — asserted to be of the form this service hands a
/// gateway ARN out in.
async fn create_gateway(
    router: &MultiServiceRouter,
    name: &str,
    configuration: Value,
    case: &str,
) -> String {
    let created = ok(
        router,
        "CreateGateway",
        json!({
            "name": name,
            "infrastructureRoleArn": infrastructure_role(),
            "deletionProtection": false,
            "configuration": { "hostSharedAlb": configuration },
        }),
        case,
    )
    .await;
    gateway_arn_of(&created, name, case)
}

/// The ARN `DescribeGateway` reports for `reference`.
async fn described_arn(router: &MultiServiceRouter, reference: &str, case: &str) -> String {
    let body = ok(
        router,
        "DescribeGateway",
        json!({ "gateway": reference }),
        case,
    )
    .await;
    string(&body["gateway"], "gatewayArn", case)
}

#[tokio::test]
async fn a_gateway_arn_carries_the_id_its_own_gateway_was_minted() {
    let case = "the gateways of one account";
    let router = service();

    // Names spanning the forms the name rule admits, so the id segment is shown to be the
    // service's own rather than anything read out of the name.
    let names = ["edge", "store_front-1", "20261209", &"g".repeat(255)];
    let mut minted: Vec<String> = Vec::new();
    for name in names {
        let arn = create_gateway(&router, name, json!({}), case).await;
        // Every read of the gateway reports the ARN the create answered, by either of the two
        // documented forms of the reference.
        for reference in [name.to_string(), arn.clone()] {
            assert_eq!(
                described_arn(&router, &reference, case).await,
                arn,
                "case {case:?}: expected the stored ARN for {reference:?}"
            );
        }
        minted.push(arn);
    }

    // The ids are the gateways' own: no two gateways of the account share one.
    let mut ids: Vec<&str> = minted
        .iter()
        .map(|arn| {
            arn.rsplit('/')
                .next()
                .unwrap_or_else(|| panic!("case {case:?}: expected an id segment in {arn:?}"))
        })
        .collect();
    let distinct = {
        ids.sort_unstable();
        ids.dedup();
        ids.len()
    };
    assert_eq!(
        distinct,
        names.len(),
        "case {case:?}: expected one id per gateway, got {minted:?}"
    );

    // And the NAME is not the identifier: the gateway created after a delete frees the name is
    // another gateway, so it carries another ARN, and the first gateway's ARN names nothing.
    let reused = "edge";
    let first = minted[0].clone();
    ok(
        &router,
        "DeleteGateway",
        json!({ "gateway": reused }),
        case,
    )
    .await;
    let second = create_gateway(&router, reused, json!({}), case).await;
    assert_ne!(
        second, first,
        "case {case:?}: expected the gateway created under a freed name to carry its own ARN"
    );
    assert_eq!(
        described_arn(&router, reused, case).await,
        second,
        "case {case:?}: expected the name to resolve the gateway that holds it now"
    );
}

/// The sentence a `maxAlbCount` of none earns: a gateway manages its load balancers under
/// that ceiling, so a ceiling of none is no ceiling it can run under.
const ALB_CEILING_REFUSAL: &str = "maxAlbCount must be greater than 0";

#[tokio::test]
async fn a_load_balancer_ceiling_of_none_is_refused_whichever_call_names_it() {
    let case = "the ceiling a gateway runs under";
    let router = service();
    let held = create_gateway(&router, GATEWAY, json!({ "maxAlbCount": 4 }), case).await;

    // The rows differ along WHICH call names the ceiling and how far below one it is.
    for (row, operation, request) in [
        (
            "a create naming no load balancer",
            "CreateGateway",
            json!({
                "name": "no-ceiling",
                "infrastructureRoleArn": infrastructure_role(),
                "configuration": { "hostSharedAlb": { "maxAlbCount": 0 } },
            }),
        ),
        (
            "a create naming a negative ceiling",
            "CreateGateway",
            json!({
                "name": "negative-ceiling",
                "infrastructureRoleArn": infrastructure_role(),
                "configuration": { "hostSharedAlb": { "maxAlbCount": -4 } },
            }),
        ),
        (
            "an update naming no load balancer",
            "UpdateGateway",
            json!({
                "gateway": GATEWAY,
                "configuration": { "hostSharedAlb": { "maxAlbCount": 0 } },
            }),
        ),
        (
            "an update naming a negative ceiling, by the gateway's ARN",
            "UpdateGateway",
            json!({
                "gateway": held.clone(),
                "configuration": { "hostSharedAlb": { "maxAlbCount": -1 } },
            }),
        ),
    ] {
        let (code, message) = refusal(&router, operation, request, row).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, ALB_CEILING_REFUSAL),
            "case {row:?}: expected the ceiling refusal, got {code} with {message:?}"
        );
    }

    // Nothing was written: the gateway still runs under the ceiling its create named, and the
    // refused creates stored no gateway.
    let read = ok(
        &router,
        "DescribeGateway",
        json!({ "gateway": GATEWAY }),
        case,
    )
    .await;
    assert_eq!(
        read["gateway"]["configuration"]["hostSharedAlb"]["maxAlbCount"],
        json!(4),
        "case {case:?}: expected the refused updates to leave the ceiling alone, got {read}"
    );
    for name in ["no-ceiling", "negative-ceiling"] {
        let (code, _) = refusal(
            &router,
            "DescribeGateway",
            json!({ "gateway": name }),
            case,
        )
        .await;
        assert_eq!(
            code, "AccessDeniedException",
            "case {case:?}: expected the refused create of {name:?} to have stored nothing"
        );
    }

    // A ceiling of one or more is a ceiling the gateway can run under, the documented default
    // and above it alike: the member states a default and no cap, so only the floor refuses.
    for (row, ceiling) in [
        ("the smallest ceiling", 1),
        ("the documented default", 10),
        ("a ceiling above it", 25),
    ] {
        let created = create_gateway(&router, &format!("ceiling-{ceiling}"), json!({ "maxAlbCount": ceiling }), row).await;
        let read = ok(
            &router,
            "DescribeGateway",
            json!({ "gateway": created }),
            row,
        )
        .await;
        assert_eq!(
            read["gateway"]["configuration"]["hostSharedAlb"]["maxAlbCount"],
            json!(ceiling),
            "case {row:?}: expected the ceiling the create named, got {read}"
        );
    }
}

struct EnumRow {
    case: &'static str,
    operation: &'static str,
    request: Value,
    message: &'static str,
}

/// The gateway the update rows address, and the cluster and family the contrast rows need.
const GATEWAY: &str = "edge";
const CLUSTER: &str = "enumgw";
const FAMILY: &str = "enumgwfamily";

/// The rows under test: every enum a gateway request carries, and the contrast rows that keep
/// the wording the older operations of this API state the same condition in.
///
/// The accepted values of each come from the model
/// (`smithy_query(query="closure",operation="CreateGateway,UpdateGateway")`):
/// `PropagateGatewayTags` [NONE, GATEWAY], `GatewayElbScheme` [internet-facing, internal],
/// `GatewayAlbProtocol` [HTTP, HTTPS], `GatewayAlbDesyncMitigationMode` [monitor, defensive,
/// strictest] and `GatewayElbIpAddressType` [ipv4, dualstack,
/// dualstack-without-public-ipv4] — each listed ascending, as the sentence lists them.
fn rows() -> Vec<EnumRow> {
    vec![
        EnumRow {
            case: "the recorded case: a propagateTags of another enum's value on an update",
            operation: "UpdateGateway",
            request: json!({ "gateway": GATEWAY, "propagateTags": "SERVICE" }),
            message: "Invalid propagateTags 'SERVICE'. Valid values are: [GATEWAY, NONE]",
        },
        EnumRow {
            case: "a lower-case propagateTags on a create",
            operation: "CreateGateway",
            request: json!({
                "name": "lower-case-propagate",
                "infrastructureRoleArn": infrastructure_role(),
                "configuration": { "hostSharedAlb": {} },
                "propagateTags": "gateway",
            }),
            message: "Invalid propagateTags 'gateway'. Valid values are: [GATEWAY, NONE]",
        },
        EnumRow {
            case: "an empty propagateTags on an update",
            operation: "UpdateGateway",
            request: json!({ "gateway": GATEWAY, "propagateTags": "" }),
            message: "Invalid propagateTags ''. Valid values are: [GATEWAY, NONE]",
        },
        EnumRow {
            case: "a scheme outside its set on a create",
            operation: "CreateGateway",
            request: json!({
                "name": "unknown-scheme",
                "infrastructureRoleArn": infrastructure_role(),
                "configuration": { "hostSharedAlb": { "scheme": "internet_facing" } },
            }),
            message: "Invalid scheme 'internet_facing'. Valid values are: [internal, \
                      internet-facing]",
        },
        EnumRow {
            case: "a lower-case protocol on a create",
            operation: "CreateGateway",
            request: json!({
                "name": "lower-case-protocol",
                "infrastructureRoleArn": infrastructure_role(),
                "configuration": { "hostSharedAlb": { "protocol": "https" } },
            }),
            message: "Invalid protocol 'https'. Valid values are: [HTTP, HTTPS]",
        },
        EnumRow {
            case: "an upper-case httpDesync on a create",
            operation: "CreateGateway",
            request: json!({
                "name": "upper-case-desync",
                "infrastructureRoleArn": infrastructure_role(),
                "configuration": { "hostSharedAlb": { "httpDesync": "DEFENSIVE" } },
            }),
            message: "Invalid httpDesync 'DEFENSIVE'. Valid values are: [defensive, monitor, \
                      strictest]",
        },
        EnumRow {
            case: "an httpDesync outside its set on an update",
            operation: "UpdateGateway",
            request: json!({
                "gateway": GATEWAY,
                "configuration": { "hostSharedAlb": { "httpDesync": "lenient" } },
            }),
            message: "Invalid httpDesync 'lenient'. Valid values are: [defensive, monitor, \
                      strictest]",
        },
        EnumRow {
            case: "an ipAddressType outside its set, nested two levels down",
            operation: "CreateGateway",
            request: json!({
                "name": "unknown-family",
                "infrastructureRoleArn": infrastructure_role(),
                "configuration": {
                    "hostSharedAlb": {
                        "networkConfiguration": { "ipAddressType": "ipv6" },
                    },
                },
            }),
            message: "Invalid ipAddressType 'ipv6'. Valid values are: [dualstack, \
                      dualstack-without-public-ipv4, ipv4]",
        },
        // The contrast rows: the same condition on a member of ANOTHER surface keeps the
        // wording those operations state it in, so this sentence is the gateway surface's and
        // not a service-wide rename.
        EnumRow {
            case: "a service's propagateTags, whose own enum publishes another set",
            operation: "CreateService",
            request: json!({
                "cluster": CLUSTER,
                "serviceName": "propagating",
                "taskDefinition": FAMILY,
                "desiredCount": 0,
                "propagateTags": "GATEWAY",
            }),
            message: "propagate tags should be one of [NONE,SERVICE,TASK_DEFINITION]",
        },
        EnumRow {
            case: "a service's schedulingStrategy",
            operation: "CreateService",
            request: json!({
                "cluster": CLUSTER,
                "serviceName": "scheduled",
                "taskDefinition": FAMILY,
                "desiredCount": 0,
                "schedulingStrategy": "replica",
            }),
            message: "scheduling strategy should be one of [DAEMON,REPLICA]",
        },
    ]
}

#[tokio::test]
async fn a_value_outside_a_gateway_members_enum_is_refused_in_this_surfaces_words() {
    let case = "fixture";
    let router = service();
    create_cluster(&router, CLUSTER, case).await;
    register_definition(&router, FAMILY, case).await;
    let arn = create_gateway(&router, GATEWAY, json!({}), case).await;

    for row in rows() {
        let case = row.case;
        let (code, message) = refusal(&router, row.operation, row.request.clone(), case).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, row.message),
            "case {case:?}: expected {:?}, got {code} with {message:?}",
            row.message
        );
    }

    // Every refused request wrote nothing: the gateway is as its create left it, and no
    // gateway was created under any of the names the refused creates asked for.
    assert_eq!(
        described_arn(&router, GATEWAY, "after the refusals").await,
        arn,
        "expected the refused calls to have left the gateway alone"
    );
    let listed = ok(&router, "ListGateways", json!({}), "after the refusals").await;
    assert_eq!(
        crate::ecs_wire::list(&listed, "gateways", "after the refusals").len(),
        1,
        "expected the refused creates to have stored nothing, got {listed}"
    );

    // And a value INSIDE each set is served, so the rows above are refused for the value they
    // carried and not for the member being present at all.
    let accepted = create_gateway(
        &router,
        "accepted",
        json!({
            "scheme": "internal",
            "protocol": "HTTPS",
            "httpDesync": "strictest",
            "networkConfiguration": { "ipAddressType": "ipv4" },
        }),
        "a request inside every set",
    )
    .await;
    ok(
        &router,
        "UpdateGateway",
        json!({ "gateway": accepted, "propagateTags": "NONE" }),
        "a propagateTags inside its set",
    )
    .await;
}
