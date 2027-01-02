// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares AWS Elemental MediaConnect resources deploys: the FLOW and
//! the source, output, media stream and VPC interface attached to one, the GATEWAY of a hybrid
//! deployment, and the router network interface, input, output and source endpoint of the router
//! estate are each created in MediaConnect's own control plane — and deleting the stack takes every
//! one of them away.
//!
//! The rule under test: **a resource type AWS publishes is one a template may declare, and a
//! declaration of it is DEPLOYED by calling the service that OWNS the type — so the handle the
//! stack publishes (`Ref`) is the identifier that service minted, the values the type publishes are
//! the ones it answered with, and the resource is one that service's own reads report until the
//! stack is deleted.** Two crates have to agree for that to hold (CloudFormation submits the
//! template and makes the calls, and MediaConnect serves the ten `AWS::MediaConnect::*` types), so
//! the suite lives here: a crate-local test can only ever see one side of it.
//!
//! The rows differ along what the rule generalises over: WHICH of the types a body declares and how
//! deep in an estate it sits, whether a declaration names its parent by `Ref` or by a literal
//! identifier, which published return value an output reads (`Ref`, `Fn::GetAtt`), whether the
//! type's identity is one ARN or the PAIR MediaConnect addresses it by, and whether the resource is
//! one MediaConnect brings up through a transient state.
//!
//! Nothing here waits a fixed time: a stack's transition and MediaConnect's own coming-up states
//! are clock-owed, so every wait polls the condition until it holds or a generous deadline passes
//! ([`poll_until`], [`settled_stack`]).

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery percent-encoder and the XML readers every awsQuery suite in this crate shares,
// written once in `all/query_wire.rs` so no suite re-derives the encoding or the reading its
// assertions depend on.
use crate::query_wire::{elements, form_encode, opt_element, outputs_of};

/// The region every request here is signed for, and so the region the stacks and the resources they
/// deploy belong to.
const REGION: &str = "us-east-1";

/// The account id every ARN this emulator mints carries.
const ACCOUNT_ID: &str = "000000000000";

/// How long a clock-owed transition is waited for before the wait is a failure: generously more
/// than the span a stack or a MediaConnect resource owes, so a loaded host still reaches the
/// condition.
const SETTLE_DEADLINE: Duration = Duration::from_secs(90);

/// How often a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// MediaConnect's signing name, which is also its ARN namespace (`sigv4Name: mediaconnect`,
/// `awsService.arnNamespace: mediaconnect`).
const MEDIACONNECT: &str = "mediaconnect";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with, which
/// is what the defect this suite pins answered for types AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The resource types under test.
const FLOW_TYPE: &str = "AWS::MediaConnect::Flow";
const FLOW_SOURCE_TYPE: &str = "AWS::MediaConnect::FlowSource";
const FLOW_OUTPUT_TYPE: &str = "AWS::MediaConnect::FlowOutput";
const FLOW_MEDIA_STREAM_TYPE: &str = "AWS::MediaConnect::FlowMediaStream";
const FLOW_VPC_INTERFACE_TYPE: &str = "AWS::MediaConnect::FlowVpcInterface";
const GATEWAY_TYPE: &str = "AWS::MediaConnect::Gateway";
const ROUTER_NETWORK_INTERFACE_TYPE: &str = "AWS::MediaConnect::RouterNetworkInterface";
const ROUTER_INPUT_TYPE: &str = "AWS::MediaConnect::RouterInput";
const ROUTER_OUTPUT_TYPE: &str = "AWS::MediaConnect::RouterOutput";
const SOURCE_ENDPOINT_TYPE: &str = "AWS::MediaConnect::SourceEndpoint";

/// Build the emulator with the two services this suite exercises, on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them: CloudFormation, and the AWS Elemental MediaConnect control
/// plane the stack calls for its `AWS::MediaConnect::*` types.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_mediaconnect_mediaconnect::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes the
/// request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, Signature=00000000"
    )
}

/// Call one CloudFormation action over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one MediaConnect operation on the method and URI its own `@http` binding names.
async fn mediaconnect(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|document| document.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("{MEDIACONNECT}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(MEDIACONNECT))
        .body(Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One MediaConnect GET, answered as the document that service reported.
async fn read(router: &MultiServiceRouter, case: &str, what: &str, uri: &str) -> Value {
    let (status, answered) = mediaconnect(router, "GET", uri, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 reading {what} at {uri}, got {status} with {answered}"
    );
    answered
}

/// The HTTP status a MediaConnect GET of `uri` answers, for the reads that must stop resolving
/// once the stack is gone.
async fn read_status(router: &MultiServiceRouter, uri: &str) -> (u16, Value) {
    mediaconnect(router, "GET", uri, None).await
}

/// Look again until `condition` holds or [`SETTLE_DEADLINE`] passes, panicking with `case` and
/// whatever the last look saw.
///
/// Every wait in this suite goes through here: what is being waited for is a CONDITION the clock
/// makes true, never an elapsed time, so nothing in this file sleeps for a span and then asserts.
async fn poll_until<F, Fut>(case: &str, waiting_for: &str, mut look: F) -> String
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = (bool, String)>,
{
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (held, seen) = look().await;
        if held {
            return seen;
        }
        if Instant::now() >= deadline {
            panic!("case {case:?}: timed out waiting for {waiting_for}; last saw {seen}");
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether a stack status is one a deployment STOPS in, rather than one it is passing through:
/// CloudFormation's own statuses end in `_IN_PROGRESS` while work is outstanding.
fn is_terminal(stack_status: &str) -> bool {
    stack_status.ends_with("_COMPLETE") || stack_status.ends_with("_FAILED")
}

/// Poll `DescribeStacks` until the stack rests in a terminal status, or until CloudFormation stops
/// reporting it at all — which the rollback of a create that never completed and a deletion that
/// did both reach — and answer the last body either way.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack_name: &str) -> String {
    poll_until(case, "the stack to rest in a terminal status", || async {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        if status != 200 {
            return (true, body);
        }
        let settled = opt_element(&body, "StackStatus").is_some_and(|it| is_terminal(&it));
        (settled, body)
    })
    .await
}

/// Every reason the stack's own events carry, which is what says WHICH resource failed and what the
/// service that owns it answered. Read only to word a failed assertion.
async fn stack_event_reasons(
    router: &MultiServiceRouter,
    stack_name: &str,
) -> Vec<(String, String)> {
    let (_, body) =
        cloudformation(router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
    elements(&body, "LogicalResourceId")
        .into_iter()
        .zip(elements(&body, "ResourceStatusReason"))
        .collect()
}

/// Create a stack, wait for it to settle and answer the `DescribeStacks` body, asserting the submit
/// was admitted and the create completed.
async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected every AWS Elemental MediaConnect type to be recognised, got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let settled = settled_stack(router, case, stack_name).await;
    assert_eq!(
        opt_element(&settled, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the create of {stack_name} to complete, got {settled} with \
         failure reasons {:?}",
        stack_event_reasons(router, stack_name).await
    );
    settled
}

/// Submit a REVISION of a stack's template, wait for it to settle and answer the `DescribeStacks`
/// body, asserting the update completed rather than rolling back.
async fn update_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "UpdateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with body {body}"
    );
    let settled = settled_stack(router, case, stack_name).await;
    assert_eq!(
        opt_element(&settled, "StackStatus").as_deref(),
        Some("UPDATE_COMPLETE"),
        "case {case:?}: expected the update of {stack_name} to complete, got {settled} with \
         failure reasons {:?}",
        stack_event_reasons(router, stack_name).await
    );
    settled
}

/// Delete a stack and wait for CloudFormation to report the deletion done.
async fn delete_and_settle(router: &MultiServiceRouter, case: &str, stack_name: &str) {
    let (status, deleted) =
        cloudformation(router, "DeleteStack", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack for {stack_name}, got {status} with \
         body {deleted}"
    );
    let settled = settled_stack(router, case, stack_name).await;
    assert!(
        !settled.contains("DELETE_FAILED"),
        "case {case:?}: expected {stack_name} to delete, got {settled} with failure reasons {:?}",
        stack_event_reasons(router, stack_name).await
    );
}

/// One output the stack must report, as the text it carries.
fn published(case: &str, body: &str, key: &str) -> String {
    outputs_of(body)
        .get(key)
        .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {body}"))
        .clone()
}

/// One union member, keyed by the property name a CloudFormation declaration spells it with — the
/// API member with its initial letter UPPER-cased, which is how a resource type publishes every
/// member of the resource it wraps.
fn union(member: &str, value: Value) -> Value {
    json!({ member: value })
}

/// The flow estate: a flow with the source its own declaration carries, and the four resources a
/// separate declaration attaches to it — a second source for its failover pair, an output, a media
/// stream and a VPC interface — each naming the flow by `Ref`.
///
/// Everything is read back through MediaConnect's own `DescribeFlow` by the identity the stack
/// published, and deleting the stack takes the flow away, which is what the post-delete read
/// answers for.
#[tokio::test]
async fn a_deployed_mediaconnect_flow_estate_is_held_by_mediaconnect() {
    let case = "a flow with a source, an output, a media stream and a VPC interface";
    let router = build_router();
    let stack = "mediaconnect-flow-estate";
    let template = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Flow": {
                "Type": FLOW_TYPE,
                "Properties": {
                    "Name": "estate-flow",
                    "AvailabilityZone": format!("{REGION}a"),
                    "Source": {
                        "Name": "estate-primary",
                        "Protocol": "rtp",
                        "WhitelistCidr": "10.0.0.0/16",
                        "IngestPort": 5000,
                    },
                    // Two sources may be attached only while source failover is ACTIVE
                    // (`FailoverConfig$State`), which is what the second source below needs.
                    "SourceFailoverConfig": {
                        "State": "ENABLED",
                        "FailoverMode": "FAILOVER",
                        "RecoveryWindow": 300,
                    },
                },
            },
            "Backup": {
                "Type": FLOW_SOURCE_TYPE,
                "Properties": {
                    "FlowArn": {"Ref": "Flow"},
                    "Name": "estate-backup",
                    "Protocol": "rtp",
                    "WhitelistCidr": "10.1.0.0/16",
                    "IngestPort": 5100,
                },
            },
            "Egress": {
                "Type": FLOW_OUTPUT_TYPE,
                "Properties": {
                    "FlowArn": {"Ref": "Flow"},
                    "Name": "estate-output",
                    "Protocol": "zixi-push",
                    "Destination": "198.51.100.10",
                    "Port": 1024,
                    "RemoteId": "estate-remote",
                },
            },
            "Stream": {
                "Type": FLOW_MEDIA_STREAM_TYPE,
                "Properties": {
                    "FlowArn": {"Ref": "Flow"},
                    "MediaStreamName": "estate-video",
                    "MediaStreamType": "video",
                    "MediaStreamId": 1,
                    "ClockRate": 90000,
                    "VideoFormat": "2160p",
                },
            },
            "Vpc": {
                "Type": FLOW_VPC_INTERFACE_TYPE,
                "Properties": {
                    "FlowArn": {"Ref": "Flow"},
                    "Name": "estate-vpc",
                    "RoleArn": format!("arn:aws:iam::{ACCOUNT_ID}:role/estate-mediaconnect"),
                    "SecurityGroupIds": ["sg-0123456789abcdef0"],
                    "SubnetId": "subnet-0123456789abcdef0",
                },
            },
        },
        "Outputs": {
            "FlowRef": {"Value": {"Ref": "Flow"}},
            "FlowArn": {"Value": {"Fn::GetAtt": ["Flow", "FlowArn"]}},
            "FlowZone": {"Value": {"Fn::GetAtt": ["Flow", "FlowAvailabilityZone"]}},
            "PrimarySourceArn": {"Value": {"Fn::GetAtt": ["Flow", "Source.SourceArn"]}},
            "BackupRef": {"Value": {"Ref": "Backup"}},
            "BackupSourceArn": {"Value": {"Fn::GetAtt": ["Backup", "SourceArn"]}},
            "EgressRef": {"Value": {"Ref": "Egress"}},
            "EgressOutputArn": {"Value": {"Fn::GetAtt": ["Egress", "OutputArn"]}},
            "StreamRef": {"Value": {"Ref": "Stream"}},
            "VpcRef": {"Value": {"Ref": "Vpc"}},
        },
    })
    .to_string();

    let settled = create_and_settle(&router, case, stack, &template).await;
    let flow_ref = published(case, &settled, "FlowRef");
    let flow_arn = published(case, &settled, "FlowArn");
    let flow_zone = published(case, &settled, "FlowZone");
    let primary_source_arn = published(case, &settled, "PrimarySourceArn");
    let backup_ref = published(case, &settled, "BackupRef");
    let backup_source_arn = published(case, &settled, "BackupSourceArn");
    let egress_ref = published(case, &settled, "EgressRef");
    let egress_output_arn = published(case, &settled, "EgressOutputArn");
    let stream_ref = published(case, &settled, "StreamRef");
    let vpc_ref = published(case, &settled, "VpcRef");

    // "Ref returns the flow ARN", which is the same value the type's own `FlowArn` attribute
    // publishes, and both are what MediaConnect answered rather than a name a rule computed.
    assert_eq!(
        (flow_ref.as_str(), flow_zone.as_str()),
        (flow_arn.as_str(), format!("{REGION}a").as_str()),
        "case {case:?}: expected Ref and FlowArn to be the one ARN MediaConnect minted and the \
         zone it created the flow in, got {flow_ref:?} / {flow_arn:?} / {flow_zone:?}"
    );
    assert!(
        flow_arn.starts_with(&format!("arn:aws:mediaconnect:{REGION}:{ACCOUNT_ID}:flow:")),
        "case {case:?}: expected a MediaConnect flow ARN, got {flow_arn:?}"
    );
    // The child attached to a flow by its own name is addressed by the PAIR that service takes,
    // which is what its `Ref` publishes.
    assert_eq!(
        (stream_ref.as_str(), vpc_ref.as_str()),
        (
            format!("{flow_arn}|estate-video").as_str(),
            format!("{flow_arn}|estate-vpc").as_str()
        ),
        "case {case:?}: expected the flow-and-name pair MediaConnect addresses a media stream \
         and a VPC interface by, got {stream_ref:?} / {vpc_ref:?}"
    );
    // ...while a source and an output are each addressed by an ARN of their own.
    assert_eq!(
        (backup_ref.as_str(), egress_ref.as_str()),
        (backup_source_arn.as_str(), egress_output_arn.as_str()),
        "case {case:?}: expected Ref to publish the ARN MediaConnect minted for the source and \
         the output, got {backup_ref:?} / {egress_ref:?}"
    );

    // Everything the stack declared really exists in MediaConnect, under the identity the stack
    // published and with the values the declaration asked for.
    let flow = read(
        &router,
        case,
        "the flow",
        &format!("/v1/flows/{}", percent_encoded(&flow_arn)),
    )
    .await;
    let reported = &flow["flow"];
    assert_eq!(
        (
            reported["name"].as_str(),
            reported["availabilityZone"].as_str(),
            reported["source"]["sourceArn"].as_str(),
            reported["source"]["name"].as_str(),
            reported["sourceFailoverConfig"]["state"].as_str(),
        ),
        (
            Some("estate-flow"),
            Some(format!("{REGION}a").as_str()),
            Some(primary_source_arn.as_str()),
            Some("estate-primary"),
            Some("ENABLED"),
        ),
        "case {case:?}: expected the flow the declaration asked for, got {flow}"
    );
    let sources: Vec<&str> = reported["sources"]
        .as_array()
        .map(|sources| {
            sources
                .iter()
                .filter_map(|source| source["sourceArn"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        sources.contains(&backup_source_arn.as_str()),
        "case {case:?}: expected the declared second source on the flow, got {flow}"
    );
    let outputs: Vec<&str> = reported["outputs"]
        .as_array()
        .map(|outputs| {
            outputs
                .iter()
                .filter_map(|output| output["outputArn"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        outputs.contains(&egress_output_arn.as_str()),
        "case {case:?}: expected the declared output on the flow, got {flow}"
    );
    assert_eq!(
        (
            reported["mediaStreams"][0]["mediaStreamName"].as_str(),
            reported["mediaStreams"][0]["mediaStreamType"].as_str(),
            reported["mediaStreams"][0]["mediaStreamId"].as_i64(),
            reported["mediaStreams"][0]["clockRate"].as_i64(),
            reported["vpcInterfaces"][0]["name"].as_str(),
            reported["vpcInterfaces"][0]["subnetId"].as_str(),
        ),
        (
            Some("estate-video"),
            Some("video"),
            Some(1),
            Some(90000),
            Some("estate-vpc"),
            Some("subnet-0123456789abcdef0"),
        ),
        "case {case:?}: expected the declared media stream and VPC interface on the flow, got \
         {flow}"
    );

    // Deleting the stack takes the flow away, so MediaConnect's own read of the ARN the stack
    // published stops resolving.
    delete_and_settle(&router, case, stack).await;
    let (status, gone) =
        read_status(&router, &format!("/v1/flows/{}", percent_encoded(&flow_arn))).await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected MediaConnect to hold no flow once the stack is deleted, got \
         {status} with {gone}"
    );
}

/// A GATEWAY is the type MediaConnect brings up through a transient state: `CreateGateway` answers
/// it `CREATING` and the clock settles it `ACTIVE`, so the stack's own create is not complete until
/// that service reports it up — and the state the type publishes is the settled one.
#[tokio::test]
async fn a_deployed_mediaconnect_gateway_comes_up_before_the_stack_completes() {
    let case = "a gateway with two networks";
    let router = build_router();
    let stack = "mediaconnect-gateway-estate";
    let template = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Gateway": {
                "Type": GATEWAY_TYPE,
                "Properties": {
                    "Name": "estate-gateway",
                    "EgressCidrBlocks": ["10.0.0.0/16"],
                    "Networks": [
                        {"Name": "estate-net-a", "CidrBlock": "10.1.0.0/16"},
                        {"Name": "estate-net-b", "CidrBlock": "10.2.0.0/16"},
                    ],
                },
            },
        },
        "Outputs": {
            "GatewayRef": {"Value": {"Ref": "Gateway"}},
            "GatewayArn": {"Value": {"Fn::GetAtt": ["Gateway", "GatewayArn"]}},
            "GatewayState": {"Value": {"Fn::GetAtt": ["Gateway", "GatewayState"]}},
        },
    })
    .to_string();

    let settled = create_and_settle(&router, case, stack, &template).await;
    let gateway_ref = published(case, &settled, "GatewayRef");
    let gateway_arn = published(case, &settled, "GatewayArn");
    let gateway_state = published(case, &settled, "GatewayState");
    assert_eq!(
        (gateway_ref.as_str(), gateway_state.as_str()),
        (gateway_arn.as_str(), "ACTIVE"),
        "case {case:?}: expected Ref to publish the gateway ARN and the published state to be \
         the one MediaConnect settled the gateway into, got {gateway_ref:?} / {gateway_state:?}"
    );

    let gateway = read(
        &router,
        case,
        "the gateway",
        &format!("/v1/gateways/{}", percent_encoded(&gateway_arn)),
    )
    .await;
    let networks: Vec<(Option<&str>, Option<&str>)> = gateway["gateway"]["networks"]
        .as_array()
        .map(|networks| {
            networks
                .iter()
                .map(|network| (network["name"].as_str(), network["cidrBlock"].as_str()))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        (gateway["gateway"]["name"].as_str(), networks),
        (
            Some("estate-gateway"),
            vec![
                (Some("estate-net-a"), Some("10.1.0.0/16")),
                (Some("estate-net-b"), Some("10.2.0.0/16")),
            ]
        ),
        "case {case:?}: expected the gateway the declaration asked for, got {gateway}"
    );

    delete_and_settle(&router, case, stack).await;
    let gone = read(
        &router,
        case,
        "the deleted gateway",
        &format!("/v1/gateways/{}", percent_encoded(&gateway_arn)),
    )
    .await;
    assert_eq!(
        gone["gateway"]["gatewayState"].as_str(),
        Some("DELETED"),
        "case {case:?}: expected MediaConnect to report the gateway deleted once the stack is \
         gone, got {gone}"
    );
}

/// The ROUTER estate: a network interface, the input ingesting on it, the output egressing from it
/// and the source endpoint registered over that output — each created by the router call that owns
/// its type, each naming what it sits on by `Ref`, and each brought up before the stack completes.
#[tokio::test]
async fn a_deployed_mediaconnect_router_estate_is_held_by_mediaconnect() {
    let case = "a router network interface with an input, an output and a source endpoint";
    let router = build_router();
    let stack = "mediaconnect-router-estate";
    let template = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Interface": {
                "Type": ROUTER_NETWORK_INTERFACE_TYPE,
                "Properties": {
                    "Name": "estate-interface",
                    "Configuration": union(
                        "Public",
                        json!({"AllowRules": [{"Cidr": "198.51.100.0/24"}]}),
                    ),
                    "Tags": {"estate": "router"},
                },
            },
            "Input": {
                "Type": ROUTER_INPUT_TYPE,
                "Properties": {
                    "Name": "estate-input",
                    "MaximumBitrate": 20000000,
                    "RoutingScope": "REGIONAL",
                    "Tier": "INPUT_20",
                    "Configuration": union(
                        "Standard",
                        json!({
                            "NetworkInterfaceArn": {"Ref": "Interface"},
                            "Protocol": "RTP",
                            "ProtocolConfiguration": union("Rtp", json!({"Port": 5000})),
                        }),
                    ),
                },
            },
            "Output": {
                "Type": ROUTER_OUTPUT_TYPE,
                "Properties": {
                    "Name": "estate-output",
                    "MaximumBitrate": 20000000,
                    "RoutingScope": "REGIONAL",
                    "Tier": "OUTPUT_20",
                    "Configuration": union(
                        "Standard",
                        json!({
                            "NetworkInterfaceArn": {"Ref": "Interface"},
                            "ProtocolConfiguration": union(
                                "Rtp",
                                json!({
                                    "DestinationAddress": "198.51.100.10",
                                    "DestinationPort": 5004,
                                }),
                            ),
                        }),
                    ),
                },
            },
            "Endpoint": {
                "Type": SOURCE_ENDPOINT_TYPE,
                "Properties": {
                    "Description": "the estate endpoint",
                    "Configuration": union(
                        "RouterOutput",
                        json!({"RouterOutputArn": {"Ref": "Output"}}),
                    ),
                },
            },
        },
        "Outputs": {
            "InterfaceRef": {"Value": {"Ref": "Interface"}},
            "InterfaceState": {"Value": {"Fn::GetAtt": ["Interface", "State"]}},
            "InputRef": {"Value": {"Ref": "Input"}},
            "InputState": {"Value": {"Fn::GetAtt": ["Input", "State"]}},
            "OutputRef": {"Value": {"Ref": "Output"}},
            "EndpointRef": {"Value": {"Ref": "Endpoint"}},
            "EndpointRegistration": {
                "Value": {"Fn::GetAtt": ["Endpoint", "RegistrationState"]}
            },
        },
    })
    .to_string();

    let settled = create_and_settle(&router, case, stack, &template).await;
    let interface_ref = published(case, &settled, "InterfaceRef");
    let interface_state = published(case, &settled, "InterfaceState");
    let input_ref = published(case, &settled, "InputRef");
    let input_state = published(case, &settled, "InputState");
    let output_ref = published(case, &settled, "OutputRef");
    let endpoint_ref = published(case, &settled, "EndpointRef");
    let endpoint_registration = published(case, &settled, "EndpointRegistration");

    // Each resource's `Ref` is the ARN that service minted, in the form its own model fixes, and
    // each published lifecycle value is the one MediaConnect settled the resource into.
    for (what, arn, resource) in [
        ("the network interface", &interface_ref, "routerNetworkInterface"),
        ("the router input", &input_ref, "routerInput"),
        ("the router output", &output_ref, "routerOutput"),
        ("the source endpoint", &endpoint_ref, "sourceEndpoint"),
    ] {
        assert!(
            arn.starts_with(&format!(
                "arn:aws:mediaconnect:{REGION}:{ACCOUNT_ID}:{resource}:"
            )),
            "case {case:?}: expected {what} to publish the ARN MediaConnect minted, got {arn:?}"
        );
    }
    assert_eq!(
        (
            interface_state.as_str(),
            input_state.as_str(),
            endpoint_registration.as_str(),
        ),
        ("ACTIVE", "STANDBY", "REGISTERED"),
        "case {case:?}: expected each published lifecycle value to be the state MediaConnect \
         settled the resource into, got {interface_state:?} / {input_state:?} / \
         {endpoint_registration:?}"
    );

    // The input really ingests on the interface the stack published, which is what a declaration
    // naming its parent by `Ref` asks for.
    let input = read(
        &router,
        case,
        "the router input",
        &format!("/v1/routerInput/{}", percent_encoded(&input_ref)),
    )
    .await;
    assert_eq!(
        (
            input["routerInput"]["name"].as_str(),
            input["routerInput"]["maximumBitrate"].as_i64(),
            input["routerInput"]["tier"].as_str(),
            input["routerInput"]["configuration"]["standard"]["networkInterfaceArn"].as_str(),
        ),
        (
            Some("estate-input"),
            Some(20_000_000),
            Some("INPUT_20"),
            Some(interface_ref.as_str()),
        ),
        "case {case:?}: expected the router input the declaration asked for, got {input}"
    );
    // ...and the interface carries the tags the declaration asked for. The three records
    // CloudFormation keeps about a resource it provisioned sit in AWS's reserved `aws:`
    // namespace, which is no caller's to write, so they are left off rather than sent to be
    // refused — the reading of that rule every provider of this layer shares.
    let interface = read(
        &router,
        case,
        "the router network interface",
        &format!("/v1/routerNetworkInterface/{}", percent_encoded(&interface_ref)),
    )
    .await;
    let reserved: Vec<&String> = interface["routerNetworkInterface"]["tags"]
        .as_object()
        .map(|tags| {
            tags.keys()
                .filter(|key| key.to_ascii_lowercase().starts_with("aws:"))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        (
            interface["routerNetworkInterface"]["tags"]["estate"].as_str(),
            reserved.as_slice(),
        ),
        (Some("router"), [].as_slice()),
        "case {case:?}: expected the declared tag and no key in the reserved namespace, got \
         {interface}"
    );
    // The endpoint really projects the output the stack published.
    let endpoint = read(
        &router,
        case,
        "the source endpoint",
        &format!("/v1/sourceEndpoint/{}", percent_encoded(&endpoint_ref)),
    )
    .await;
    assert_eq!(
        (
            endpoint["sourceEndpoint"]["description"].as_str(),
            endpoint["sourceEndpoint"]["configuration"]["routerOutput"]["routerOutputArn"]
                .as_str(),
        ),
        (Some("the estate endpoint"), Some(output_ref.as_str())),
        "case {case:?}: expected the source endpoint the declaration asked for, got {endpoint}"
    );

    // Deleting the stack takes every one of them away, each through the delete its own type
    // publishes — and the router removals are the ones the clock owes, so the reads are polled
    // until that service holds none of them.
    delete_and_settle(&router, case, stack).await;
    for (what, arn, collection) in [
        ("the network interface", &interface_ref, "routerNetworkInterface"),
        ("the router input", &input_ref, "routerInput"),
        ("the router output", &output_ref, "routerOutput"),
        ("the source endpoint", &endpoint_ref, "sourceEndpoint"),
    ] {
        let uri = format!("/v1/{collection}/{}", percent_encoded(arn));
        let polled = &router;
        poll_until(case, &format!("{what} to stop resolving"), || {
            let uri = uri.clone();
            async move {
                let (status, body) = read_status(polled, &uri).await;
                (status == 404, format!("{status} {body}"))
            }
        })
        .await;
    }
}

/// A REVISION of a template is APPLIED to the resources the stack already has, through the update
/// MediaConnect publishes for each type: the resource keeps the ARN that service minted and
/// carries the values the new declaration asks for.
///
/// The two rows are the two update shapes this family has: a FLOW, whose update takes the settings
/// of the flow itself and no name, and a ROUTER INPUT, whose update takes its name, its tier and
/// its maximum bitrate — so a renamed input is the same input under a new name rather than a new
/// one.
#[tokio::test]
async fn a_revised_mediaconnect_declaration_is_applied_to_the_resource_the_stack_has() {
    let case = "a flow's monitoring settings and a router input's name, tier and bitrate";
    let router = build_router();
    let stack = "mediaconnect-revised-estate";
    let template = |flow_monitoring: Value, input_name: &str, tier: &str, bitrate: i64| {
        json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": {
                "Flow": {
                    "Type": FLOW_TYPE,
                    "Properties": {
                        "Name": "revised-flow",
                        "Source": {
                            "Name": "revised-source",
                            "Protocol": "rtp",
                            "WhitelistCidr": "10.0.0.0/16",
                        },
                        "SourceMonitoringConfig": flow_monitoring,
                    },
                },
                "Interface": {
                    "Type": ROUTER_NETWORK_INTERFACE_TYPE,
                    "Properties": {
                        "Name": "revised-interface",
                        "Configuration": union(
                            "Public",
                            json!({"AllowRules": [{"Cidr": "198.51.100.0/24"}]}),
                        ),
                    },
                },
                "Input": {
                    "Type": ROUTER_INPUT_TYPE,
                    "Properties": {
                        "Name": input_name,
                        "MaximumBitrate": bitrate,
                        "RoutingScope": "REGIONAL",
                        "Tier": tier,
                        "Configuration": union(
                            "Standard",
                            json!({
                                "NetworkInterfaceArn": {"Ref": "Interface"},
                                "Protocol": "RTP",
                                "ProtocolConfiguration": union("Rtp", json!({"Port": 5000})),
                            }),
                        ),
                    },
                },
            },
            "Outputs": {
                "FlowRef": {"Value": {"Ref": "Flow"}},
                "InputRef": {"Value": {"Ref": "Input"}},
            },
        })
        .to_string()
    };

    let settled = create_and_settle(
        &router,
        case,
        stack,
        &template(
            json!({"ThumbnailState": "DISABLED"}),
            "revised-input",
            "INPUT_20",
            20_000_000,
        ),
    )
    .await;
    let flow_ref = published(case, &settled, "FlowRef");
    let input_ref = published(case, &settled, "InputRef");

    let revised = update_and_settle(
        &router,
        case,
        stack,
        &template(
            json!({"ThumbnailState": "ENABLED"}),
            "revised-input-renamed",
            "INPUT_50",
            50_000_000,
        ),
    )
    .await;    assert_eq!(
        (
            published(case, &revised, "FlowRef"),
            published(case, &revised, "InputRef")
        ),
        (flow_ref.clone(), input_ref.clone()),
        "case {case:?}: expected the revision to keep the ARNs MediaConnect minted, got {revised}"
    );

    let flow = read(
        &router,
        case,
        "the revised flow",
        &format!("/v1/flows/{}", percent_encoded(&flow_ref)),
    )
    .await;
    assert_eq!(
        flow["flow"]["sourceMonitoringConfig"]["thumbnailState"].as_str(),
        Some("ENABLED"),
        "case {case:?}: expected the flow to carry the monitoring setting the revision asks for, \
         got {flow}"
    );
    let input = read(
        &router,
        case,
        "the revised router input",
        &format!("/v1/routerInput/{}", percent_encoded(&input_ref)),
    )
    .await;
    assert_eq!(
        (
            input["routerInput"]["name"].as_str(),
            input["routerInput"]["tier"].as_str(),
            input["routerInput"]["maximumBitrate"].as_i64(),
            input["routerInput"]["arn"].as_str(),
        ),
        (
            Some("revised-input-renamed"),
            Some("INPUT_50"),
            Some(50_000_000),
            Some(input_ref.as_str()),
        ),
        "case {case:?}: expected the input the revision asks for, under the ARN it already had, \
         got {input}"
    );

    delete_and_settle(&router, case, stack).await;
}

/// A REVISION that changes only a router resource's TAGS is applied through MediaConnect's own
/// global tagging calls: the resource keeps the ARN that service minted and carries the tag set
/// the revision asks for, with the key the earlier revision gave it taken away.
#[tokio::test]
async fn a_revised_tag_set_is_applied_to_the_router_resource_the_stack_has() {
    let case = "a router network interface re-tagged by a revision";
    let router = build_router();
    let stack = "mediaconnect-retagged-estate";
    let template = |tags: Value| {
        json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": {
                "Interface": {
                    "Type": ROUTER_NETWORK_INTERFACE_TYPE,
                    "Properties": {
                        "Name": "retagged-interface",
                        "Configuration": union(
                            "Public",
                            json!({"AllowRules": [{"Cidr": "198.51.100.0/24"}]}),
                        ),
                        "Tags": tags,
                    },
                },
            },
            "Outputs": {"InterfaceRef": {"Value": {"Ref": "Interface"}}},
        })
        .to_string()
    };

    let settled = create_and_settle(
        &router,
        case,
        stack,
        &template(json!({"estate": "router", "dropped": "yes"})),
    )
    .await;
    let interface_ref = published(case, &settled, "InterfaceRef");

    let revised = update_and_settle(
        &router,
        case,
        stack,
        &template(json!({"estate": "broadcast", "added": "yes"})),
    )
    .await;
    assert_eq!(
        published(case, &revised, "InterfaceRef"),
        interface_ref,
        "case {case:?}: expected the re-tagging to keep the ARN MediaConnect minted, got {revised}"
    );

    let interface = read(
        &router,
        case,
        "the re-tagged router network interface",
        &format!("/v1/routerNetworkInterface/{}", percent_encoded(&interface_ref)),
    )
    .await;
    let tags = &interface["routerNetworkInterface"]["tags"];
    assert_eq!(
        (
            tags["estate"].as_str(),
            tags["added"].as_str(),
            tags.get("dropped").is_none(),
        ),
        (Some("broadcast"), Some("yes"), true),
        "case {case:?}: expected the declared tag set the revision asks for, with the key the \
         earlier revision gave the resource taken away, got {interface}"
    );

    delete_and_settle(&router, case, stack).await;
}

/// One value as a single URI path segment: everything outside RFC 3986's unreserved set escaped,
/// which is what an AWS SDK sends for a non-greedy `@httpLabel` and so what a MediaConnect ARN
/// written into a URI here is spelled as.
fn percent_encoded(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}
