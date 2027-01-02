// SPDX-License-Identifier: CC0-1.0

//! What the ten `AWS::MediaConnect::*` arms read out of a declaration and out of MediaConnect's
//! own answer, held to without a service to call.

use super::*;

/// A `StoredResource` of one of these types, as a deployment hands it to the arms above.
fn declared(resource_type: &str, properties: Value) -> StoredResource {
    StoredResource {
        logical_id: "Subject".to_string(),
        resource_type: resource_type.to_string(),
        physical_resource_id: "a-name".to_string(),
        attributes: BTreeMap::new(),
        metadata: None,
        properties,
        materialised: false,
        deletion_policy: None,
        update_replace_policy: None,
    }
}

/// The ten type names this module owns are exactly the ones it claims, and nothing else: a near
/// miss of one is another type's, which this module must not answer for.
#[test]
fn the_owned_types_are_the_ten_mediaconnect_types() {
    let cases: &[(&str, Option<Kind>)] = &[
        (MEDIACONNECT_FLOW, Some(Kind::Flow)),
        (MEDIACONNECT_FLOW_SOURCE, Some(Kind::FlowSource)),
        (MEDIACONNECT_FLOW_OUTPUT, Some(Kind::FlowOutput)),
        (MEDIACONNECT_FLOW_MEDIA_STREAM, Some(Kind::FlowMediaStream)),
        (
            MEDIACONNECT_FLOW_VPC_INTERFACE,
            Some(Kind::FlowVpcInterface),
        ),
        (MEDIACONNECT_GATEWAY, Some(Kind::Gateway)),
        (
            MEDIACONNECT_ROUTER_NETWORK_INTERFACE,
            Some(Kind::RouterNetworkInterface),
        ),
        (MEDIACONNECT_ROUTER_INPUT, Some(Kind::RouterInput)),
        (MEDIACONNECT_ROUTER_OUTPUT, Some(Kind::RouterOutput)),
        (MEDIACONNECT_SOURCE_ENDPOINT, Some(Kind::SourceEndpoint)),
        // The `AWS::MediaConnect::*` types no arm here owns, and near misses of the names above:
        // each is another type's, so this module answers for none of them.
        ("AWS::MediaConnect::Bridge", None),
        ("AWS::MediaConnect::BridgeOutput", None),
        ("AWS::MediaConnect::FlowEntitlement", None),
        ("AWS::MediaConnect::Flows", None),
        ("AWS::MediaLive::Input", None),
        ("", None),
    ];
    for (resource_type, expected) in cases {
        let actual = kind_of(resource_type);
        assert_eq!(
            actual, *expected,
            "case {resource_type:?}: expected kind_of {expected:?}, got {actual:?}"
        );
    }
}

/// A declared property document reaches MediaConnect as the members its own model spells, at
/// every depth, with the numbers among them read out of the text a template may have quoted them
/// as.
///
/// The rows differ along what the rule generalises over: which type's document it is, how deeply
/// the property nests, and whether the declaration quoted the members the model types as numbers.
#[test]
fn a_declaration_reaches_the_members_the_model_spells() {
    let cases: &[(&str, Kind, Value, Value)] = &[
        (
            "a flow source's ports and latencies, quoted",
            Kind::FlowSource,
            serde_json::json!({
                "FlowArn": "arn:aws:mediaconnect:us-east-1:000000000000:flow:1-aa:f",
                "Name": "primary",
                "Protocol": "rtp",
                "WhitelistCidr": "0.0.0.0/0",
                "IngestPort": "5000",
                "MaxLatency": 2000
            }),
            serde_json::json!({
                "name": "primary",
                "protocol": "rtp",
                "whitelistCidr": "0.0.0.0/0",
                "ingestPort": 5000,
                "maxLatency": 2000
            }),
        ),
        (
            "a flow output's nested VPC interface attachment",
            Kind::FlowOutput,
            serde_json::json!({
                "FlowArn": "arn:aws:mediaconnect:us-east-1:000000000000:flow:1-aa:f",
                "Name": "out",
                "Protocol": "zixi-push",
                "Port": "1024",
                "VpcInterfaceAttachment": {"VpcInterfaceName": "vpc-1"}
            }),
            serde_json::json!({
                "name": "out",
                "protocol": "zixi-push",
                "port": 1024,
                "vpcInterfaceAttachment": {"vpcInterfaceName": "vpc-1"}
            }),
        ),
        (
            "a media stream's identifier and clock rate",
            Kind::FlowMediaStream,
            serde_json::json!({
                "FlowArn": "arn:aws:mediaconnect:us-east-1:000000000000:flow:1-aa:f",
                "MediaStreamName": "audio-1",
                "MediaStreamType": "audio",
                "MediaStreamId": "1",
                "ClockRate": "48000",
                "Attributes": {"Fmtp": {"ChannelOrder": "SMPTE2110.(ST)"}}
            }),
            serde_json::json!({
                "mediaStreamName": "audio-1",
                "mediaStreamType": "audio",
                "mediaStreamId": 1,
                "clockRate": 48000,
                "attributes": {"fmtp": {"channelOrder": "SMPTE2110.(ST)"}}
            }),
        ),
        (
            "a router input's bitrate and union configuration",
            Kind::RouterInput,
            serde_json::json!({
                "Name": "input-1",
                "MaximumBitrate": "50000000",
                "RoutingScope": "REGIONAL",
                "Tier": "INPUT_50",
                "Configuration": {"Standard": {"NetworkInterfaceArn": "arn:aws:mediaconnect:\
us-east-1:000000000000:routerNetworkInterface:aaaaaaaaaaaa"}},
                "Tags": {"team": "broadcast"}
            }),
            serde_json::json!({
                "maximumBitrate": 50000000,
                "routingScope": "REGIONAL",
                "tier": "INPUT_50",
                "configuration": {"standard": {"networkInterfaceArn": "arn:aws:mediaconnect:\
us-east-1:000000000000:routerNetworkInterface:aaaaaaaaaaaa"}}
            }),
        ),
    ];
    for (case, kind, properties, expected) in cases {
        let carried = carried_members(properties, &create_members(*kind))
            .unwrap_or_else(|refusal| panic!("case {case:?}: the members were refused: {refusal:?}"));
        let actual = modelled(Value::Object(carried));
        assert_eq!(
            &actual, expected,
            "case {case:?}: expected the request {expected}, got {actual}"
        );
    }
}

/// The identity the stack records is the ARN MediaConnect answered with — and, for the two types
/// that service addresses WITHIN a flow, the pair of that flow and the resource's own name.
#[test]
fn the_identity_is_what_mediaconnect_answered() {
    const FLOW: &str = "arn:aws:mediaconnect:us-east-1:000000000000:flow:1-aa:f";
    let cases: &[(&str, Kind, Value, Value, &str)] = &[
        (
            "a flow",
            Kind::Flow,
            serde_json::json!({"Name": "f"}),
            serde_json::json!({"flowArn": FLOW, "name": "f"}),
            FLOW,
        ),
        (
            "a flow output",
            Kind::FlowOutput,
            serde_json::json!({"FlowArn": FLOW, "Name": "out"}),
            serde_json::json!({
                "outputArn": "arn:aws:mediaconnect:us-east-1:000000000000:output:1-aa:out"
            }),
            "arn:aws:mediaconnect:us-east-1:000000000000:output:1-aa:out",
        ),
        (
            "a media stream, addressed within its flow",
            Kind::FlowMediaStream,
            serde_json::json!({"FlowArn": FLOW, "MediaStreamName": "audio-1"}),
            serde_json::json!({"mediaStreamName": "audio-1", "fmt": 96}),
            "arn:aws:mediaconnect:us-east-1:000000000000:flow:1-aa:f|audio-1",
        ),
        (
            "a VPC interface, addressed within its flow",
            Kind::FlowVpcInterface,
            serde_json::json!({"FlowArn": FLOW, "Name": "vpc-1"}),
            serde_json::json!({"name": "vpc-1", "networkInterfaceIds": ["eni-1"]}),
            "arn:aws:mediaconnect:us-east-1:000000000000:flow:1-aa:f|vpc-1",
        ),
        (
            "a router output",
            Kind::RouterOutput,
            serde_json::json!({"Name": "out-1"}),
            serde_json::json!({
                "arn": "arn:aws:mediaconnect:us-east-1:000000000000:routerOutput:aaaaaaaaaaaa",
                "id": "aaaaaaaaaaaa"
            }),
            "arn:aws:mediaconnect:us-east-1:000000000000:routerOutput:aaaaaaaaaaaa",
        ),
    ];
    for (case, kind, properties, reported, expected) in cases {
        let resource = declared("AWS::MediaConnect::Subject", properties.clone());
        let actual = identity_of(*kind, &resource, reported)
            .unwrap_or_else(|refusal| panic!("case {case:?}: no identity was read: {refusal:?}"));
        assert_eq!(
            actual, *expected,
            "case {case:?}: expected the identity {expected:?}, got {actual:?}"
        );
    }
}

/// One published-value row: the case name, the type the answer is about, the document
/// MediaConnect reported and the attributes the row must publish from it.
type PublishedRow = (&'static str, Kind, Value, &'static [(&'static str, &'static str)]);

/// Every published value is read off MediaConnect's own answer, at whatever depth that answer
/// nests it, and a value the answer does not carry — or carries as a list — is published by
/// nothing.
#[test]
fn the_published_values_are_read_off_the_answer() {
    let cases: &[PublishedRow] = &[
        (
            "a flow, whose source is nested inside it",
            Kind::Flow,
            serde_json::json!({
                "flowArn": "arn:aws:mediaconnect:us-east-1:000000000000:flow:1-aa:f",
                "availabilityZone": "us-east-1a",
                "status": "STANDBY",
                "source": {
                    "sourceArn": "arn:aws:mediaconnect:us-east-1:000000000000:source:1-aa:s",
                    "ingestIp": "10.0.0.7",
                    "ingestPort": 5000
                }
            }),
            &[
                ("FlowArn", "arn:aws:mediaconnect:us-east-1:000000000000:flow:1-aa:f"),
                ("FlowAvailabilityZone", "us-east-1a"),
                ("Source.IngestIp", "10.0.0.7"),
                (
                    "Source.SourceArn",
                    "arn:aws:mediaconnect:us-east-1:000000000000:source:1-aa:s",
                ),
                ("Source.SourceIngestPort", "5000"),
            ],
        ),
        (
            "a gateway, which publishes the state it comes up in",
            Kind::Gateway,
            serde_json::json!({
                "gatewayArn": "arn:aws:mediaconnect:us-east-1:000000000000:gateway:1-aa:g",
                "gatewayState": "CREATING",
                "name": "g"
            }),
            &[
                ("GatewayArn", "arn:aws:mediaconnect:us-east-1:000000000000:gateway:1-aa:g"),
                ("GatewayState", "CREATING"),
            ],
        ),
        (
            "a VPC interface, whose only published value is a list",
            Kind::FlowVpcInterface,
            serde_json::json!({"name": "vpc-1", "networkInterfaceIds": ["eni-1", "eni-2"]}),
            &[],
        ),
    ];
    for (case, kind, reported, expected) in cases {
        let actual = attribute_values(reported, reported_attributes(*kind));
        let wanted: BTreeMap<String, String> = expected
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            actual, wanted,
            "case {case:?}: expected the attributes {wanted:?}, got {actual:?}"
        );
    }
}

/// A declared property no call this module makes carries is REFUSED, whichever type declares it,
/// and every property the type publishes is applied.
#[test]
fn a_property_no_call_carries_is_refused() {
    let cases: &[(&str, &str, Kind, Value, bool)] = &[
        (
            "every property of a flow the create takes",
            MEDIACONNECT_FLOW,
            Kind::Flow,
            serde_json::json!({"Name": "f", "AvailabilityZone": "us-east-1a", "Source": {}}),
            true,
        ),
        (
            "a flow property no MediaConnect call takes",
            MEDIACONNECT_FLOW,
            Kind::Flow,
            serde_json::json!({"Name": "f", "Entitlements": []}),
            false,
        ),
        (
            "every property of a router input the create takes",
            MEDIACONNECT_ROUTER_INPUT,
            Kind::RouterInput,
            serde_json::json!({"Name": "i", "Tier": "INPUT_50", "Tags": {"a": "b"}}),
            true,
        ),
        (
            "a router input property no MediaConnect call takes",
            MEDIACONNECT_ROUTER_INPUT,
            Kind::RouterInput,
            serde_json::json!({"Name": "i", "RoutedOutputs": 2}),
            false,
        ),
        (
            "a source endpoint named as if it carried a name",
            MEDIACONNECT_SOURCE_ENDPOINT,
            Kind::SourceEndpoint,
            serde_json::json!({"Name": "e", "Configuration": {}}),
            false,
        ),
    ];
    for (case, resource_type, kind, properties, applied) in cases {
        let resource = declared(resource_type, properties.clone());
        let judged = refuse_unapplied_properties(properties, &resource, properties_of(*kind));
        assert_eq!(
            judged.is_ok(),
            *applied,
            "case {case:?}: expected applied={applied}, got {judged:?}"
        );
    }
}

/// Each call is addressed at the resource the stack recorded: a resource of its own collection by
/// the ARN that service minted, one attached to a flow inside that flow — and an identity naming
/// no flow addresses nothing.
#[test]
fn a_call_is_addressed_at_the_recorded_resource() {
    const FLOW: &str = "arn:aws:mediaconnect:us-east-1:000000000000:flow:1-aa:f";
    let cases: &[(&str, Kind, &str, Value, Option<&str>)] = &[
        (
            "a flow",
            Kind::Flow,
            FLOW,
            serde_json::json!({}),
            Some("/v1/flows/arn%3Aaws%3Amediaconnect%3Aus-east-1%3A000000000000%3Aflow%3A1-aa%3Af"),
        ),
        (
            "a media stream inside its flow",
            Kind::FlowMediaStream,
            "arn:aws:mediaconnect:us-east-1:000000000000:flow:1-aa:f|audio-1",
            serde_json::json!({"FlowArn": FLOW}),
            Some(
                "/v1/flows/arn%3Aaws%3Amediaconnect%3Aus-east-1%3A000000000000%3Aflow%3A1-aa%3Af/\
                 mediaStreams/audio-1",
            ),
        ),
        (
            "a media stream whose identity names no flow",
            Kind::FlowMediaStream,
            "audio-1",
            serde_json::json!({"FlowArn": FLOW}),
            None,
        ),
        (
            "a router input",
            Kind::RouterInput,
            "arn:aws:mediaconnect:us-east-1:000000000000:routerInput:aaaaaaaaaaaa",
            serde_json::json!({}),
            Some(
                "/v1/routerInput/arn%3Aaws%3Amediaconnect%3Aus-east-1%3A000000000000%3A\
                 routerInput%3Aaaaaaaaaaaaa",
            ),
        ),
    ];
    for (case, kind, identity, properties, expected) in cases {
        let mut resource = declared("AWS::MediaConnect::Subject", properties.clone());
        resource.physical_resource_id = (*identity).to_string();
        let actual = addressed_at(*kind, &resource).ok();
        let wanted = expected.map(str::to_string);
        assert_eq!(
            actual, wanted,
            "case {case:?}: expected the URI {wanted:?}, got {actual:?}"
        );
    }
}
