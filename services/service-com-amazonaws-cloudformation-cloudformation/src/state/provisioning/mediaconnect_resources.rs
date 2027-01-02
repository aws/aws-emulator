// SPDX-License-Identifier: CC0-1.0

//! The `AWS::MediaConnect::*` types a stack declares, created in AWS Elemental MediaConnect
//! itself: the FLOW and the source, output, media stream and VPC interface of one, the GATEWAY of
//! a hybrid deployment, and the router estate — a network interface, an input and an output of the
//! router, and the source endpoint registered against it.
//!
//! This is the per-type half of provisioning for ten resource types, the half
//! [`super::super::provisioner`] holds for every other type this emulator creates; it lives in
//! its own module beside [`super::medialive_resources`] for the reason that module records — the
//! catalogue file is far past the length a change to this repository may touch — and is reached
//! through the same seam ([`super::Owner`]).
//!
//! ## Why the resources are really created
//!
//! Every one of them is addressed by an ARN that service MINTS, and by nothing else: `CreateFlow`
//! answers the `flowArn` it built, `AddFlowOutputs` and `AddFlowSources` the `outputArn` /
//! `sourceArn` of each resource they attached, `CreateGateway` the `gatewayArn`, and each router
//! create the `arn` it drew around a twelve-character id (`smithy_query(query="operation",
//! operation="CreateFlow,AddFlowSources,AddFlowOutputs,AddFlowMediaStreams,\
//! AddFlowVpcInterfaces,CreateGateway,CreateRouterNetworkInterface,CreateRouterInput,\
//! CreateRouterOutput,RegisterSourceEndpoint",
//! model_path="services/service-com-amazonaws-mediaconnect-mediaconnect/smithy-model/\
//! com-amazonaws-mediaconnect-mediaconnect.json")`). A stack that reported one of them created
//! while nothing created it publishes, through `Ref` and its outputs, an ARN that resolves to
//! nothing: `DescribeFlow`, `DescribeGateway`, `GetRouterInput` and their siblings answer for no
//! such resource, nothing can be attached to it, and the stack's own deletion has nothing to
//! delete. All ten types are therefore provisioned here rather than left declared-only.
//!
//! ## What each type's identity is
//!
//! The identity in force is the ARN MediaConnect answered with, which is what each type's `Ref`
//! returns and what every later call of that service on the resource takes. The two types that
//! service addresses by a PAIR — a media stream and a VPC interface are each named WITHIN their
//! flow, so `RemoveFlowMediaStream` and `RemoveFlowVpcInterface` take the flow's ARN beside the
//! resource's own name — carry that pair as their identity
//! ([`crate::state::template::composite_identity_pair`]), which is what such a type's `Ref`
//! returns, so the handle the stack publishes is exactly what every call on the resource takes.
//!
//! ## The properties
//!
//! MediaConnect's model spells its members in LOWER camel case while a resource type spells the
//! same members with an initial capital, so each declared property is the create's own member
//! re-cased at every depth ([`crate::state::provisioner::lower_camel_members`]) — with the members
//! that model types as NUMBERS read out of the text a template may have quoted them as
//! ([`modelled_scalar`]), and the `Tags` property of the router family rendered as the tag MAP
//! those creates take ([`mediaconnect_tags`]).
//!
//! A declared property none of those calls carries is REFUSED rather than dropped
//! ([`refuse_unapplied_properties`]): a resource reported created with less than its declaration
//! asked for is the shallow success these arms exist to avoid.
//!
//! ## What a changed declaration applies
//!
//! Each update MediaConnect publishes takes the members that CAN change on a resource that
//! exists, which is fewer than its create takes ([`update_members`]): `UpdateFlow` takes a flow's
//! failover, maintenance, monitoring and NDI settings and its size, the calls that change a
//! resource attached to a flow take every setting of it but its NAME, and each router update
//! takes the resource's name and settings but neither its Region nor its tags. A property none of
//! them carries is one CloudFormation REPLACES the resource over
//! ([`crate::state::template::replacement_properties`]), and a GATEWAY and a VPC INTERFACE are
//! fixed once made — that service publishes no update of either — so a changed declaration of one
//! replaces it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use super::{
    applicable_tags, call_rest_json_named, lower_camel, modelled_declaration, percent_encoded,
    Created, ModelledScalar, Readiness, Refusal, Removal,
};
use crate::state::provisioner::{
    attribute_text, declared_name, lower_camel_members, tags_as_map, tags_of,
};
use crate::state::template::{composite_identity_pair, composite_identity_pair_parts};
use crate::state::StoredResource;

/// The resource types this module provisions. Visible to the rest of this service's state
/// because more than one module answers about them: the catalogue of types a template may
/// declare and the identity in force each name them.
pub(in crate::state) const MEDIACONNECT_FLOW: &str = "AWS::MediaConnect::Flow";
/// See [`MEDIACONNECT_FLOW`].
pub(in crate::state) const MEDIACONNECT_FLOW_SOURCE: &str = "AWS::MediaConnect::FlowSource";
/// See [`MEDIACONNECT_FLOW`].
pub(in crate::state) const MEDIACONNECT_FLOW_OUTPUT: &str = "AWS::MediaConnect::FlowOutput";
/// See [`MEDIACONNECT_FLOW`].
pub(in crate::state) const MEDIACONNECT_FLOW_MEDIA_STREAM: &str =
    "AWS::MediaConnect::FlowMediaStream";
/// See [`MEDIACONNECT_FLOW`].
pub(in crate::state) const MEDIACONNECT_FLOW_VPC_INTERFACE: &str =
    "AWS::MediaConnect::FlowVpcInterface";
/// See [`MEDIACONNECT_FLOW`].
pub(in crate::state) const MEDIACONNECT_GATEWAY: &str = "AWS::MediaConnect::Gateway";
/// See [`MEDIACONNECT_FLOW`].
pub(in crate::state) const MEDIACONNECT_ROUTER_NETWORK_INTERFACE: &str =
    "AWS::MediaConnect::RouterNetworkInterface";
/// See [`MEDIACONNECT_FLOW`].
pub(in crate::state) const MEDIACONNECT_ROUTER_INPUT: &str = "AWS::MediaConnect::RouterInput";
/// See [`MEDIACONNECT_FLOW`].
pub(in crate::state) const MEDIACONNECT_ROUTER_OUTPUT: &str = "AWS::MediaConnect::RouterOutput";
/// See [`MEDIACONNECT_FLOW`].
pub(in crate::state) const MEDIACONNECT_SOURCE_ENDPOINT: &str =
    "AWS::MediaConnect::SourceEndpoint";

/// MediaConnect's signing name, which is what routes an in-process call to its own handlers
/// (that model's `sigv4Name` and `awsService.endpointPrefix`, both `mediaconnect`). It speaks
/// `restJson1`, so each call below rides [`call_rest_json_named`] on the method and URI the
/// called operation's own `@http` binding declares.
const MEDIACONNECT_SIGNING_NAME: &str = "mediaconnect";

/// The error code MediaConnect answers for a resource it does not hold (`NotFoundException`, the
/// modelled 404 of its reads and deletes), which is what says a delete has nothing left to
/// remove. Judged on the CODE and never on a message carrying the request's own values.
const NOT_FOUND: &str = "NotFoundException";

/// The code a refusal of this module's own carries for a declaration it cannot act on: the same
/// one every other arm of this layer uses for a property this emulator does not apply.
const NOT_IMPLEMENTED: &str = "NotImplemented";

/// The code a create that answered 2xx without the resource it made is reported under.
const UNIDENTIFIED_FAILURE: &str = "InternalFailure";

/// Which of the ten types one resource is.
///
/// Visible to the whole of this service's state module, because it travels with
/// [`super::Owner`]: the algorithm resolves a type's owner once and passes it back here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum Kind {
    /// `AWS::MediaConnect::Flow`.
    Flow,
    /// `AWS::MediaConnect::FlowSource`.
    FlowSource,
    /// `AWS::MediaConnect::FlowOutput`.
    FlowOutput,
    /// `AWS::MediaConnect::FlowMediaStream`.
    FlowMediaStream,
    /// `AWS::MediaConnect::FlowVpcInterface`.
    FlowVpcInterface,
    /// `AWS::MediaConnect::Gateway`.
    Gateway,
    /// `AWS::MediaConnect::RouterNetworkInterface`.
    RouterNetworkInterface,
    /// `AWS::MediaConnect::RouterInput`.
    RouterInput,
    /// `AWS::MediaConnect::RouterOutput`.
    RouterOutput,
    /// `AWS::MediaConnect::SourceEndpoint`.
    SourceEndpoint,
}

/// The kind `resource_type` names, or `None` for a type this module does not own.
pub(in crate::state) fn kind_of(resource_type: &str) -> Option<Kind> {
    match resource_type {
        MEDIACONNECT_FLOW => Some(Kind::Flow),
        MEDIACONNECT_FLOW_SOURCE => Some(Kind::FlowSource),
        MEDIACONNECT_FLOW_OUTPUT => Some(Kind::FlowOutput),
        MEDIACONNECT_FLOW_MEDIA_STREAM => Some(Kind::FlowMediaStream),
        MEDIACONNECT_FLOW_VPC_INTERFACE => Some(Kind::FlowVpcInterface),
        MEDIACONNECT_GATEWAY => Some(Kind::Gateway),
        MEDIACONNECT_ROUTER_NETWORK_INTERFACE => Some(Kind::RouterNetworkInterface),
        MEDIACONNECT_ROUTER_INPUT => Some(Kind::RouterInput),
        MEDIACONNECT_ROUTER_OUTPUT => Some(Kind::RouterOutput),
        MEDIACONNECT_SOURCE_ENDPOINT => Some(Kind::SourceEndpoint),
        _ => None,
    }
}

/// Whether a resource of `kind` is one MediaConnect addresses INSIDE a flow: a source, an
/// output, a media stream and a VPC interface are each attached to the flow their declaration
/// names, so their create is a call on that flow rather than on a collection of their own.
fn is_attached_to_a_flow(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::FlowSource | Kind::FlowOutput | Kind::FlowMediaStream | Kind::FlowVpcInterface
    )
}

/// The property each type names the resource by, which CloudFormation decided rather than the
/// declaration's own text, and the property the four attached types name their FLOW by.
const NAME: &str = "Name";
/// See [`NAME`].
const FLOW_ARN: &str = "FlowArn";
/// See [`NAME`]: the name a MEDIA STREAM is addressed within its flow by, which that type spells
/// with the resource's noun in front of it. Visible to the rest of this service's state because
/// the naming rules read a declaration's name out of that property.
pub(in crate::state) const MEDIA_STREAM_NAME_PROPERTY: &str = "MediaStreamName";
/// See [`MEDIA_STREAM_NAME_PROPERTY`].
const MEDIA_STREAM_NAME: &str = MEDIA_STREAM_NAME_PROPERTY;
/// The property the router family carries its tags in, which reaches each of those creates as
/// the `tags` MAP its own model takes.
const TAGS: &str = "Tags";

/// Every property each type publishes, which are the members its own create takes under the same
/// names with an initial capital, plus the flow an attached type is created inside. A declared
/// property these lists do not carry is one no call here applies, and is refused rather than
/// dropped.
const FLOW_PROPERTIES: &[&str] = &[
    "AvailabilityZone",
    "EncodingConfig",
    "FlowSize",
    "Maintenance",
    "MediaStreams",
    NAME,
    "NdiConfig",
    "Source",
    "SourceFailoverConfig",
    "SourceMonitoringConfig",
    "VpcInterfaces",
];
/// See [`FLOW_PROPERTIES`].
const FLOW_SOURCE_PROPERTIES: &[&str] = &[
    "Decryption",
    "Description",
    "EntitlementArn",
    FLOW_ARN,
    "GatewayBridgeSource",
    "IngestPort",
    "MaxBitrate",
    "MaxLatency",
    "MaxSyncBuffer",
    "MediaStreamSourceConfigurations",
    "MinLatency",
    NAME,
    "Protocol",
    "SenderControlPort",
    "SenderIpAddress",
    "SourceListenerAddress",
    "SourceListenerPort",
    "StreamId",
    "VpcInterfaceName",
    "WhitelistCidr",
];
/// See [`FLOW_PROPERTIES`].
const FLOW_OUTPUT_PROPERTIES: &[&str] = &[
    "CidrAllowList",
    "Description",
    "Destination",
    "Encryption",
    FLOW_ARN,
    "MaxLatency",
    "MediaStreamOutputConfigurations",
    "MinLatency",
    NAME,
    "NdiProgramName",
    "NdiSpeedHqQuality",
    "OutputStatus",
    "Port",
    "Protocol",
    "RemoteId",
    "SenderControlPort",
    "SmoothingLatency",
    "StreamId",
    "VpcInterfaceAttachment",
];
/// See [`FLOW_PROPERTIES`].
const FLOW_MEDIA_STREAM_PROPERTIES: &[&str] = &[
    "Attributes",
    "ClockRate",
    "Description",
    FLOW_ARN,
    "MediaStreamId",
    MEDIA_STREAM_NAME,
    "MediaStreamType",
    "VideoFormat",
];
/// See [`FLOW_PROPERTIES`].
const FLOW_VPC_INTERFACE_PROPERTIES: &[&str] = &[
    FLOW_ARN,
    NAME,
    "NetworkInterfaceType",
    "RoleArn",
    "SecurityGroupIds",
    "SubnetId",
];
/// See [`FLOW_PROPERTIES`].
const GATEWAY_PROPERTIES: &[&str] = &["EgressCidrBlocks", NAME, "Networks"];
/// See [`FLOW_PROPERTIES`].
const ROUTER_NETWORK_INTERFACE_PROPERTIES: &[&str] =
    &["Configuration", NAME, "RegionName", TAGS];
/// See [`FLOW_PROPERTIES`].
const ROUTER_INPUT_PROPERTIES: &[&str] = &[
    "AvailabilityZone",
    "Configuration",
    "ContentQualityAnalysisConfiguration",
    "MaintenanceConfiguration",
    "MaximumBitrate",
    NAME,
    "RegionName",
    "RoutingScope",
    TAGS,
    "Tier",
    "TransitEncryption",
];
/// See [`FLOW_PROPERTIES`].
const ROUTER_OUTPUT_PROPERTIES: &[&str] = &[
    "AvailabilityZone",
    "Configuration",
    "FabricConfiguration",
    "MaintenanceConfiguration",
    "MaximumBitrate",
    NAME,
    "Processors",
    "RegionName",
    "RoutingScope",
    TAGS,
    "Tier",
];
/// See [`FLOW_PROPERTIES`]. A source endpoint publishes no `Name` of its own: the name it is
/// reported under is the one MediaConnect derives from the resource its configuration names
/// (`RegisterSourceEndpoint` takes no name member at all).
const SOURCE_ENDPOINT_PROPERTIES: &[&str] = &["Configuration", "Description", "RegionName", TAGS];

/// Every property the type of `kind` publishes, for the one check that refuses a declared
/// property no call this module makes carries.
fn properties_of(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Flow => FLOW_PROPERTIES,
        Kind::FlowSource => FLOW_SOURCE_PROPERTIES,
        Kind::FlowOutput => FLOW_OUTPUT_PROPERTIES,
        Kind::FlowMediaStream => FLOW_MEDIA_STREAM_PROPERTIES,
        Kind::FlowVpcInterface => FLOW_VPC_INTERFACE_PROPERTIES,
        Kind::Gateway => GATEWAY_PROPERTIES,
        Kind::RouterNetworkInterface => ROUTER_NETWORK_INTERFACE_PROPERTIES,
        Kind::RouterInput => ROUTER_INPUT_PROPERTIES,
        Kind::RouterOutput => ROUTER_OUTPUT_PROPERTIES,
        Kind::SourceEndpoint => SOURCE_ENDPOINT_PROPERTIES,
    }
}

/// Those of a type's properties that reach the owning CREATE as members of its own: every
/// property it publishes except the ones carried by a rule of their own — the NAME the resource
/// is created under, the tag MAP, and the FLOW an attached resource is created inside, which is
/// that call's own `@httpLabel`.
fn create_members(kind: Kind) -> Vec<&'static str> {
    let carried_by_a_rule: &[&str] = match kind {
        // A media stream's own name is a member of the entry rather than the resource's name
        // property, so it travels with the rest of the entry.
        Kind::FlowMediaStream => &[FLOW_ARN],
        Kind::FlowSource | Kind::FlowOutput | Kind::FlowVpcInterface => &[FLOW_ARN],
        Kind::Flow | Kind::Gateway => &[NAME],
        Kind::RouterNetworkInterface | Kind::RouterInput | Kind::RouterOutput => &[NAME, TAGS],
        Kind::SourceEndpoint => &[TAGS],
    };
    properties_of(kind)
        .iter()
        .copied()
        .filter(|property| !carried_by_a_rule.contains(property))
        .collect()
}

/// How deeply a declared property document is already nested where the re-casing walk reaches
/// it: the property's value stands under the resource's own property document, so one level.
const PROPERTY_NESTING: usize = 1;

/// The members MediaConnect's own model types as a NUMBER rather than as text, in the lower-camel
/// spelling the re-casing walk has already put them in: the ports a flow's source and output
/// listen and send on, the latencies and bitrates of a transport, the identifiers and rates of a
/// media stream, the thresholds a monitoring setting waits out, the bitrate a router resource is
/// capped at, and the percentage an entitled resource bills on
/// (`smithy_query(query="shape",shape="SetSourceRequest,AddOutputRequest,\
/// AddMediaStreamRequest,FailoverConfig,MonitoringConfig,NdiConfig")` and
/// `smithy_query(query="operation",operation="CreateRouterInput,CreateRouterOutput")`).
const MODELLED_NUMBERS: &[&str] = &[
    "clockRate",
    "dataTransferSubscriberFeePercent",
    "destinationPort",
    "discoveryServerPort",
    "fmt",
    "ingestPort",
    "inputPort",
    "maxBitrate",
    "maxLatency",
    "maxSyncBuffer",
    "maximumBitrate",
    "mediaStreamId",
    "minLatency",
    "ndiAudioReferenceLevel",
    "ndiSpeedHqQuality",
    "port",
    "recoveryWindow",
    "senderControlPort",
    "smoothingLatency",
    "sourceListenerPort",
    "thresholdSeconds",
];

/// The members carrying a resource's tags, whose KEYS and values are the caller's own data: a
/// tag key that happens to spell one of [`MODELLED_NUMBERS`] is still a tag key, so the whole
/// subtree under one travels as the text the declaration wrote.
const TAG_MEMBERS: &[&str] = &[
    "tags",
    "flowTags",
    "sourceTags",
    "outputTags",
    "mediaStreamTags",
    "vpcInterfaceTags",
];

/// Create the resource one of these ten declarations asks for, in AWS Elemental MediaConnect
/// itself — so a client that deployed the stack can pass `!Ref <resource>` straight to that
/// service's own API, and the handle the stack publishes is the one it answered with.
///
/// The ARN MediaConnect minted REPLACES the stand-in the naming rules computed: it is what `Ref`
/// resolves to, and what every call of that service on the resource takes.
///
/// `Err` is MediaConnect's own refusal — a protocol it does not admit, a flow that cannot hold
/// another source, a media stream whose declaration it will not accept — which is what the
/// resource fails with.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(&resource.properties, resource, properties_of(kind))?;
    let reported = if is_attached_to_a_flow(kind) {
        attached_to_a_flow(ctx, region, kind, resource).await?
    } else {
        created_on_its_own(ctx, region, kind, resource, propagated).await?
    };
    let identity = identity_of(kind, resource, &reported)?;
    Ok(Created {
        physical_resource_id: Some(identity),
        attributes: attribute_values(&reported, reported_attributes(kind)),
    })
}

/// The resource MediaConnect reported for one of the six types its own create makes on a
/// collection of that type: a flow, a gateway, the three router resources and a source endpoint.
async fn created_on_its_own(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Value, Refusal> {
    let mut request = carried_members(&resource.properties, &create_members(kind))?;
    if takes_a_name(kind) {
        request.insert(lower_camel(NAME), Value::String(declared_name(resource)));
    }
    if takes_tags(kind) {
        let tags = mediaconnect_tags(&resource.properties, propagated);
        if !tags.is_empty() {
            request.insert(lower_camel(TAGS), Value::Object(tags));
        }
    }
    let answered = call(
        ctx,
        region,
        create_operation(kind),
        "POST",
        collection_uri(kind),
        Some(&modelled(Value::Object(request))),
    )
    .await?;
    answered
        .get(reported_member(kind))
        .cloned()
        .ok_or_else(|| answered_nothing(kind))
}

/// The resource MediaConnect reported for one of the four types it attaches to a FLOW.
///
/// Each of those calls takes a LIST of resources to attach and answers the list of what it
/// attached, so the declaration travels as the one entry it is and the resource is read back out
/// of the first entry of the answer — the resource this call was asked to make.
async fn attached_to_a_flow(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<Value, Refusal> {
    let entry = carried_members(&resource.properties, &create_members(kind))?;
    let mut request = Map::new();
    request.insert(
        reported_member(kind).to_string(),
        Value::Array(vec![Value::Object(entry)]),
    );
    let answered = call(
        ctx,
        region,
        create_operation(kind),
        "POST",
        &attached_collection_uri(kind, &declared_flow_arn(resource)?),
        Some(&modelled(Value::Object(request))),
    )
    .await?;
    answered
        .get(reported_member(kind))
        .and_then(Value::as_array)
        .and_then(|attached| attached.first())
        .cloned()
        .ok_or_else(|| answered_nothing(kind))
}

/// The refusal a create that answered 2xx without the resource it made is reported as: such an
/// answer identifies nothing, so the resource failed rather than being recorded as created.
fn answered_nothing(kind: Kind) -> Refusal {
    Refusal {
        code: UNIDENTIFIED_FAILURE.to_string(),
        message: format!(
            "MediaConnect answered {} without the {} it created",
            create_operation(kind),
            resource_noun(kind)
        ),
    }
}

/// Whether the create of `kind` takes the name CloudFormation decided for the resource as a
/// member of its own: a flow, a gateway and the three router resources are each created under a
/// name, while an attached resource carries its name inside its own entry and a SOURCE ENDPOINT
/// takes no name at all.
fn takes_a_name(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Flow | Kind::Gateway | Kind::RouterNetworkInterface | Kind::RouterInput
            | Kind::RouterOutput
    )
}

/// Whether the type of `kind` publishes a `Tags` property its own create takes: the four router
/// types do (`tags`, a map of key to value), and no type of the flow family does.
fn takes_tags(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::RouterNetworkInterface
            | Kind::RouterInput
            | Kind::RouterOutput
            | Kind::SourceEndpoint
    )
}

/// The identity the stack records for the resource MediaConnect reported.
///
/// For eight of the types it is the ARN that service minted, read off the member its own shape
/// publishes it under. The two it addresses by a PAIR — a media stream and a VPC interface, each
/// named within its flow — carry the flow's ARN joined with the resource's own name, which is
/// what every call of that service on one takes.
fn identity_of(kind: Kind, resource: &StoredResource, reported: &Value) -> Result<String, Refusal> {
    match kind {
        Kind::FlowMediaStream => Ok(composite_identity_pair(
            &declared_flow_arn(resource)?,
            &reported_text(reported, lower_camel(MEDIA_STREAM_NAME).as_str())
                .ok_or_else(|| answered_nothing(kind))?,
        )),
        Kind::FlowVpcInterface => Ok(composite_identity_pair(
            &declared_flow_arn(resource)?,
            &reported_text(reported, lower_camel(NAME).as_str())
                .ok_or_else(|| answered_nothing(kind))?,
        )),
        _ => reported_text(reported, identity_member(kind)).ok_or_else(|| answered_nothing(kind)),
    }
}

/// The member a resource of `kind` carries the ARN MediaConnect minted for it under, as that
/// service's own model spells it.
fn identity_member(kind: Kind) -> &'static str {
    match kind {
        Kind::Flow => "flowArn",
        Kind::FlowSource => "sourceArn",
        Kind::FlowOutput => "outputArn",
        Kind::Gateway => "gatewayArn",
        // The router family and the source endpoint each report their ARN under the one member
        // their shapes share.
        _ => "arn",
    }
}

/// One member of a reported resource, where it is a non-empty scalar.
fn reported_text(reported: &Value, member: &str) -> Option<String> {
    member_at(reported, member)
        .map(attribute_text)
        .filter(|text| !text.is_empty())
}

/// One member of a reported resource, named by the dotted path to it — which is how a value
/// nested inside the resource is reached (a flow reports its source under `source`, and the
/// source's own ARN under `sourceArn` inside it).
fn member_at<'a>(reported: &'a Value, path: &str) -> Option<&'a Value> {
    let mut value = reported;
    for member in path.split('.') {
        value = value.get(member)?;
    }
    (!value.is_null()).then_some(value)
}

/// One published read-only value: the `Fn::GetAtt` attribute's own name, and the dotted path to
/// the member MediaConnect reports it under.
type Reported = (&'static str, &'static str);

/// The read-only values MediaConnect reports for a resource of `kind` beside its identity, which
/// the type publishes as `Fn::GetAtt` attributes. Each is read off that service's own answer
/// rather than computed here, and a value the answer does not carry is reported by nothing.
///
/// A value the type publishes as a LIST (a VPC interface's `NetworkInterfaceIds`) is not carried:
/// the attribute map is string-valued, and reporting one element of a list as the whole of it
/// would be worse than reporting no value.
fn reported_attributes(kind: Kind) -> &'static [Reported] {
    match kind {
        Kind::Flow => &[
            ("EgressIp", "egressIp"),
            ("FlowArn", "flowArn"),
            ("FlowAvailabilityZone", "availabilityZone"),
            ("Source.IngestIp", "source.ingestIp"),
            ("Source.SourceArn", "source.sourceArn"),
            ("Source.SourceIngestPort", "source.ingestPort"),
        ],
        Kind::FlowSource => &[
            ("IngestIp", "ingestIp"),
            ("SourceArn", "sourceArn"),
            ("SourceIngestPort", "ingestPort"),
        ],
        Kind::FlowOutput => &[("OutputArn", "outputArn")],
        Kind::FlowMediaStream => &[("Fmt", "fmt")],
        Kind::FlowVpcInterface => &[],
        Kind::Gateway => &[
            ("GatewayArn", "gatewayArn"),
            ("GatewayState", "gatewayState"),
        ],
        Kind::RouterNetworkInterface => &[
            ("Arn", "arn"),
            ("CreatedAt", "createdAt"),
            ("Id", "id"),
            ("NetworkInterfaceType", "networkInterfaceType"),
            ("State", "state"),
            ("UpdatedAt", "updatedAt"),
        ],
        Kind::RouterInput => &[
            ("Arn", "arn"),
            ("AvailabilityZone", "availabilityZone"),
            ("CreatedAt", "createdAt"),
            ("Id", "id"),
            ("InputType", "inputType"),
            ("IpAddress", "ipAddress"),
            ("State", "state"),
            ("UpdatedAt", "updatedAt"),
        ],
        Kind::RouterOutput => &[
            ("Arn", "arn"),
            ("AvailabilityZone", "availabilityZone"),
            ("CreatedAt", "createdAt"),
            ("Id", "id"),
            ("IpAddress", "ipAddress"),
            ("OutputType", "outputType"),
            ("RoutedState", "routedState"),
            ("State", "state"),
            ("UpdatedAt", "updatedAt"),
        ],
        Kind::SourceEndpoint => &[
            ("Arn", "arn"),
            ("AvailabilityZone", "availabilityZone"),
            ("AvailabilityZoneId", "availabilityZoneId"),
            ("ConnectionState", "connectionState"),
            ("CreatedAt", "createdAt"),
            ("Id", "id"),
            ("Name", "name"),
            ("RegistrationState", "registrationState"),
            ("SourceType", "sourceType"),
            ("UpdatedAt", "updatedAt"),
        ],
    }
}

/// The values of `reported` those attributes name, as the text an attribute map carries: a
/// member the answer does not carry, or carries as a structure or a list, is reported by nothing
/// rather than rendered as a document.
fn attribute_values(reported: &Value, attributes: &[Reported]) -> BTreeMap<String, String> {
    let mut published = BTreeMap::new();
    for (attribute, path) in attributes {
        let Some(value) = member_at(reported, path) else {
            continue;
        };
        if value.is_object() || value.is_array() {
            continue;
        }
        let text = attribute_text(value);
        if !text.is_empty() {
            published.insert((*attribute).to_string(), text);
        }
    }
    published
}

/// Whether MediaConnect reports the created resource ready.
///
/// Four of the ten are answered in a state a new resource is still COMING UP in, which this asks
/// about rather than assumes: `CreateGateway` answers a gateway `CREATING`, and each router
/// create answers the resource `CREATING`, which that service settles into the state it rests in
/// (`smithy_query(query="shape",shape="GatewayState,RouterNetworkInterfaceState,\
/// RouterInputState,RouterOutputState")`). Each is held open until that service reports one of
/// the states the resource is usable in.
///
/// The other six EXIST the moment their call answers: a flow is answered `STANDBY`, the state a
/// created flow rests in until it is started, a source endpoint `REGISTERED`, and the four
/// resources attached to a flow are part of the flow as the call that attached them returns.
pub(super) async fn readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(settling) = settling_states(kind) else {
        return Ok(Readiness::Ready);
    };
    let Some(state) = reported_state(ctx, region, kind, physical_resource_id).await? else {
        return Ok(Readiness::Failed(format!(
            "MediaConnect holds no {} {physical_resource_id}",
            resource_noun(kind)
        )));
    };
    if settling.ready.contains(&state.as_str()) {
        return Ok(Readiness::Ready);
    }
    if settling.coming_up.contains(&state.as_str()) {
        return Ok(Readiness::Pending(state));
    }
    Ok(Readiness::Failed(format!(
        "MediaConnect reports the {} {physical_resource_id} in state {state}",
        resource_noun(kind)
    )))
}

/// The attributes MediaConnect publishes for a resource it now reports up: the LIFECYCLE value a
/// type whose resource comes up through a transient state publishes, read again once that service
/// reports the resource settled — every other value the create already answered.
pub(super) async fn ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    let mut settled = BTreeMap::new();
    if settling_states(kind).is_none() {
        return Ok(settled);
    }
    let Some(state) = reported_state(ctx, region, kind, physical_resource_id).await? else {
        return Ok(settled);
    };
    let attribute = reported_attributes(kind)
        .iter()
        .find(|(_, path)| *path == lifecycle_member(kind))
        .map(|(attribute, _)| *attribute);
    if let Some(attribute) = attribute {
        settled.insert(attribute.to_string(), state);
    }
    Ok(settled)
}

/// Whether MediaConnect has finished removing a deleted resource.
///
/// A GATEWAY and the three ROUTER resources are each deleted ASYNCHRONOUSLY — their deletes
/// answer the resource in the transient state that service settles the removal out of — so the
/// teardown holds each of those open until that service reports the resource terminal or holds it
/// no longer. The other six deletes take the resource away as they answer: `DeleteFlow` removes
/// the flow and everything attached to it, `DeregisterSourceEndpoint` the endpoint, and each
/// removal of an attached resource takes it off the flow.
pub(super) async fn removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    if !matches!(
        kind,
        Kind::Gateway | Kind::RouterNetworkInterface | Kind::RouterInput | Kind::RouterOutput
    ) {
        return Ok(Removal::Gone);
    }
    match reported_state(ctx, region, kind, physical_resource_id).await? {
        None => Ok(Removal::Gone),
        Some(state) if state == DELETED => Ok(Removal::Gone),
        Some(state) => Ok(Removal::Pending(state)),
    }
}

/// The terminal state a deleted MediaConnect resource rests in, which is what says its removal is
/// finished (`GatewayState` publishes it, and a read of a gateway answers it until that service
/// lets the record go).
const DELETED: &str = "DELETED";

/// Apply a CHANGED declaration to the resource the stack already has, through the update
/// MediaConnect publishes for its type — so the resource keeps the ARN that service minted and
/// nothing is replaced.
///
/// Each of those updates takes the members that CAN change on a resource that exists
/// ([`update_members`]), which is fewer than its create takes: a property the update carries no
/// member for is one CloudFormation REPLACES the resource over
/// ([`crate::state::template::replacement_properties`]), so it never reaches this arm.
///
/// `Ok(None)` is a change no call of that API can make: MediaConnect publishes no update of a
/// GATEWAY or of a VPC INTERFACE attached to a flow at all, so a changed declaration of one
/// replaces the resource instead.
pub(super) async fn update(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    // The DECLARED document, not the record's: by the time this is reached the resource carries
    // the properties it was CREATED with, so a property the new declaration introduces is only in
    // `declared`, and one no call here applies is refused rather than reported as applied.
    refuse_unapplied_properties(declared, resource, properties_of(kind))?;
    let Some(operation) = update_operation(kind) else {
        return Ok(None);
    };
    let request = carried_members(declared, &update_members(kind))?;
    let answered = call(
        ctx,
        region,
        operation,
        "PUT",
        &addressed_at(kind, resource)?,
        Some(&modelled(Value::Object(request))),
    )
    .await?;
    let reported = answered
        .get(updated_member(kind))
        .cloned()
        .unwrap_or(Value::Null);
    // The resource keeps the ARN its create published, so the update reports none anew — only the
    // read-only values that service now reports for it.
    Ok(Some(Created::attributes(attribute_values(
        &reported,
        reported_attributes(kind),
    ))))
}

/// The call MediaConnect publishes for changing a resource of `kind`, or `None` for a type it
/// publishes no update of: a GATEWAY is fixed once created (that service publishes
/// `UpdateGatewayInstance` and no update of the gateway), and a VPC INTERFACE is added to a flow
/// and removed from it and never changed in place.
fn update_operation(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Flow => Some("UpdateFlow"),
        Kind::FlowSource => Some("UpdateFlowSource"),
        Kind::FlowOutput => Some("UpdateFlowOutput"),
        Kind::FlowMediaStream => Some("UpdateFlowMediaStream"),
        Kind::RouterNetworkInterface => Some("UpdateRouterNetworkInterface"),
        Kind::RouterInput => Some("UpdateRouterInput"),
        Kind::RouterOutput => Some("UpdateRouterOutput"),
        Kind::SourceEndpoint => Some("UpdateSourceEndpoint"),
        Kind::Gateway | Kind::FlowVpcInterface => None,
    }
}

/// The member that update's answer carries the resource under, which is not always the one the
/// create nests it under: the calls that change one resource ATTACHED to a flow answer it in the
/// singular (`source`, `output`, `mediaStream`) where the calls that attach one answer the list
/// they attached.
fn updated_member(kind: Kind) -> &'static str {
    match kind {
        Kind::FlowSource => "source",
        Kind::FlowOutput => "output",
        Kind::FlowMediaStream => "mediaStream",
        _ => reported_member(kind),
    }
}

/// Those of a type's properties the owning UPDATE carries as members of its own.
///
/// Fewer than its create takes, and per call: `UpdateFlow` takes a flow's failover, maintenance,
/// monitoring, NDI and encoding settings and its size and nothing else; `UpdateFlowSource` and
/// `UpdateFlowOutput` take every setting of the resource but its NAME; `UpdateFlowMediaStream`
/// takes a stream's attributes, clock rate, description, type and video format; and each router
/// update takes the resource's name and settings but neither its Region nor its tags
/// (`smithy_query(query="operation",operation="UpdateFlow,UpdateFlowSource,UpdateFlowOutput,\
/// UpdateFlowMediaStream,UpdateRouterNetworkInterface,UpdateRouterInput,UpdateRouterOutput,\
/// UpdateSourceEndpoint")`). Every property these lists leave out is one CloudFormation replaces
/// the resource over ([`crate::state::template::replacement_properties`]).
fn update_members(kind: Kind) -> Vec<&'static str> {
    let omitted: &[&str] = match kind {
        Kind::Flow => &[
            "AvailabilityZone",
            "MediaStreams",
            NAME,
            "Source",
            "VpcInterfaces",
        ],
        Kind::FlowSource | Kind::FlowOutput => &[FLOW_ARN, NAME],
        Kind::FlowMediaStream => &[FLOW_ARN, "MediaStreamId", MEDIA_STREAM_NAME],
        Kind::RouterNetworkInterface => &["RegionName", TAGS],
        Kind::RouterInput | Kind::RouterOutput => &["AvailabilityZone", "RegionName", TAGS],
        Kind::SourceEndpoint => &["RegionName", TAGS],
        Kind::Gateway | Kind::FlowVpcInterface => &[],
    };
    properties_of(kind)
        .iter()
        .copied()
        .filter(|property| !omitted.contains(property))
        .collect()
}

/// Bring a carried-forward resource's tags back to the set this deployment gives it, through
/// MediaConnect's own GLOBAL tagging calls — the only surface that changes the tags of a resource
/// that already exists, each create's `tags` member applying to the resource that call creates.
///
/// A global tag call "supports the following global resources: router inputs, router outputs and
/// router network interfaces", so those three are the types reconciled here. The SOURCE ENDPOINT
/// is the one taggable type outside that set — `UpdateSourceEndpoint` takes no tags either — so a
/// registered endpoint's tags are the ones its registration carried and nothing here changes them.
/// No type of the FLOW family publishes a `Tags` property at all, so none has a set to reconcile.
///
/// The set to end up with is the declaration's own tags beside the ones CloudFormation propagates,
/// less the reserved namespace ([`mediaconnect_tags`]), and what the resource CARRIES is read off
/// that service's own listing rather than off the stack's record, so it ends up with the declared
/// set whatever else touched it — the arithmetic of the two halves being the one every re-tagging
/// arm asks ([`crate::state::provisioner::tag_delta`]), which is what makes this idempotent.
///
/// Only a key CloudFormation itself gave the resource before this deployment (`applied_before`) is
/// taken away: every other key was written through that service's own tagging call and is none of
/// a deployment's to remove.
pub(super) async fn retag(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
    applied_before: &BTreeSet<String>,
) -> Result<(), Refusal> {
    if !is_globally_taggable(kind) || resource.physical_resource_id.is_empty() {
        return Ok(());
    }
    let addressed = global_tags_uri(&resource.physical_resource_id);
    let wanted: Vec<(String, String)> = mediaconnect_tags(declared, propagated)
        .into_iter()
        .map(|(key, value)| (key, attribute_text(&value)))
        .collect();
    let Some(held) = listed_tags(ctx, region, &addressed).await? else {
        return Ok(());
    };
    let (added, removed) = crate::state::provisioner::tag_delta(&held, &wanted);
    let removed: Vec<String> = removed
        .into_iter()
        .filter(|key| applied_before.contains(key))
        .collect();
    if !added.is_empty() {
        let mut request = Map::new();
        request.insert(lower_camel(TAGS), Value::Object(tags_as_map(&added)));
        call(
            ctx,
            region,
            TAG_GLOBAL_RESOURCE,
            "POST",
            &addressed,
            Some(&Value::Object(request)),
        )
        .await?;
    }
    if !removed.is_empty() {
        let keys: Vec<String> = removed
            .iter()
            .map(|key| format!("{TAG_KEYS_PARAMETER}={}", percent_encoded(key)))
            .collect();
        call(
            ctx,
            region,
            UNTAG_GLOBAL_RESOURCE,
            "DELETE",
            &format!("{addressed}?{}", keys.join("&")),
            None,
        )
        .await?;
    }
    Ok(())
}

/// Whether a resource of `kind` is one MediaConnect's GLOBAL tagging calls address: the three
/// router resources those calls name, and no other type.
fn is_globally_taggable(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::RouterNetworkInterface | Kind::RouterInput | Kind::RouterOutput
    )
}

/// The URI those three calls address one resource's tags at, which is the `@http` URI of each
/// (`/tags/global/{ResourceArn}`).
fn global_tags_uri(resource_arn: &str) -> String {
    format!("/tags/global/{}", percent_encoded(resource_arn))
}

/// The three global tagging calls, as that API's own model names them, and the query parameter the
/// untag binds its keys to (`UntagGlobalResource$TagKeys`, `@httpQuery("tagKeys")`).
const TAG_GLOBAL_RESOURCE: &str = "TagGlobalResource";
const UNTAG_GLOBAL_RESOURCE: &str = "UntagGlobalResource";
const LIST_TAGS_FOR_GLOBAL_RESOURCE: &str = "ListTagsForGlobalResource";
const TAG_KEYS_PARAMETER: &str = "tagKeys";

/// The tags MediaConnect reports the resource at `addressed` carrying, or `None` where it no
/// longer holds the resource — judged on the one not-found CODE that read answers.
async fn listed_tags(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    addressed: &str,
) -> Result<Option<Vec<(String, String)>>, Refusal> {
    let answered = match call(
        ctx,
        region,
        LIST_TAGS_FOR_GLOBAL_RESOURCE,
        "GET",
        addressed,
        None,
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let held = answered
        .get(lower_camel(TAGS).as_str())
        .and_then(Value::as_object)
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| (key.clone(), attribute_text(value)))
                .collect()
        })
        .unwrap_or_default();
    Ok(Some(held))
}

/// Delete the resource a stack created, addressed by the identity MediaConnect answered with.
///
/// A resource that service no longer holds is already in the state the delete asks for, judged on
/// the one not-found CODE its deletes answer and never on a message — which is also what a
/// resource attached to a flow the teardown has already deleted answers, the flow's own delete
/// having taken everything on it away.
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let uri = addressed_at(kind, resource)?;
    match call(ctx, region, delete_operation(kind), "DELETE", &uri, None).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The collection a resource of `kind` is created in, which is that type's create's own `@http`
/// URI. Answered for the six types created on a collection of their own; the four attached to a
/// flow are created inside one ([`attached_collection_uri`]).
fn collection_uri(kind: Kind) -> &'static str {
    match kind {
        Kind::Flow => "/v1/flows",
        Kind::Gateway => "/v1/gateways",
        Kind::RouterNetworkInterface => "/v1/routerNetworkInterface",
        Kind::RouterInput => "/v1/routerInput",
        Kind::RouterOutput => "/v1/routerOutput",
        Kind::SourceEndpoint => "/v1/sourceEndpoint",
        // The four attached types have no collection of their own.
        Kind::FlowSource | Kind::FlowOutput | Kind::FlowMediaStream | Kind::FlowVpcInterface => {
            "/v1/flows"
        }
    }
}

/// The collection of `kind` INSIDE the flow `flow_arn`, which is the `@http` URI of the call that
/// attaches one: `/v1/flows/{FlowArn}/source`, `/outputs`, `/mediaStreams` and `/vpcInterfaces`.
fn attached_collection_uri(kind: Kind, flow_arn: &str) -> String {
    format!(
        "/v1/flows/{}/{}",
        percent_encoded(flow_arn),
        attached_segment(kind)
    )
}

/// The segment of a flow's URI the resources of `kind` live under.
fn attached_segment(kind: Kind) -> &'static str {
    match kind {
        Kind::FlowSource => "source",
        Kind::FlowOutput => "outputs",
        Kind::FlowMediaStream => "mediaStreams",
        Kind::FlowVpcInterface => "vpcInterfaces",
        _ => "",
    }
}

/// The URI that addresses ONE resource, for the calls that read or delete it — the one place each
/// type's addressing is written, so a read and a delete cannot come to address different
/// resources.
///
/// The two types addressed by a PAIR are addressed inside the flow that half of their identity
/// names ([`composite_identity_pair_parts`]), so the pair the stack records is exactly the pair
/// every call on the resource takes. An identity carrying no flow half addresses no resource at
/// all — the stand-in the naming rules computed for one is such a value — and is REFUSED rather
/// than written into the collection another resource lives in.
fn addressed_at(kind: Kind, resource: &StoredResource) -> Result<String, Refusal> {
    let identity = resource.physical_resource_id.as_str();
    match kind {
        Kind::FlowMediaStream | Kind::FlowVpcInterface => {
            let (flow_arn, name) =
                composite_identity_pair_parts(identity).ok_or_else(|| Refusal {
                    code: NOT_IMPLEMENTED.to_string(),
                    message: format!(
                        "{} {identity} names no flow to address it inside",
                        resource.resource_type
                    ),
                })?;
            Ok(format!(
                "{}/{}",
                attached_collection_uri(kind, flow_arn),
                percent_encoded(name)
            ))
        }
        Kind::FlowSource | Kind::FlowOutput => Ok(format!(
            "{}/{}",
            attached_collection_uri(kind, &declared_flow_arn(resource)?),
            percent_encoded(identity)
        )),
        _ => Ok(collection_resource_uri(kind, identity)),
    }
}

/// The URI that addresses ONE resource of a type living in a collection of its own, which is the
/// `@http` URI of that type's read, update and delete alike — written once here, so the call that
/// waits for a resource to come up and the call that deletes it cannot come to address different
/// resources ([`addressed_at`] answers for the types addressed inside a flow instead).
fn collection_resource_uri(kind: Kind, identity: &str) -> String {
    format!("{}/{}", collection_uri(kind), percent_encoded(identity))
}

/// The create of `kind`, as that operation's own model names it — which is part of the
/// diagnostic MediaConnect's SDK words on a refused call ([`call_rest_json_named`]).
fn create_operation(kind: Kind) -> &'static str {
    match kind {
        Kind::Flow => "CreateFlow",
        Kind::FlowSource => "AddFlowSources",
        Kind::FlowOutput => "AddFlowOutputs",
        Kind::FlowMediaStream => "AddFlowMediaStreams",
        Kind::FlowVpcInterface => "AddFlowVpcInterfaces",
        Kind::Gateway => "CreateGateway",
        Kind::RouterNetworkInterface => "CreateRouterNetworkInterface",
        Kind::RouterInput => "CreateRouterInput",
        Kind::RouterOutput => "CreateRouterOutput",
        Kind::SourceEndpoint => "RegisterSourceEndpoint",
    }
}

/// The delete of `kind`. See [`create_operation`].
fn delete_operation(kind: Kind) -> &'static str {
    match kind {
        Kind::Flow => "DeleteFlow",
        Kind::FlowSource => "RemoveFlowSource",
        Kind::FlowOutput => "RemoveFlowOutput",
        Kind::FlowMediaStream => "RemoveFlowMediaStream",
        Kind::FlowVpcInterface => "RemoveFlowVpcInterface",
        Kind::Gateway => "DeleteGateway",
        Kind::RouterNetworkInterface => "DeleteRouterNetworkInterface",
        Kind::RouterInput => "DeleteRouterInput",
        Kind::RouterOutput => "DeleteRouterOutput",
        Kind::SourceEndpoint => "DeregisterSourceEndpoint",
    }
}

/// The read MediaConnect publishes for one resource of `kind`. See [`create_operation`].
fn read_operation(kind: Kind) -> &'static str {
    match kind {
        Kind::Gateway => "DescribeGateway",
        Kind::RouterNetworkInterface => "GetRouterNetworkInterface",
        Kind::RouterInput => "GetRouterInput",
        Kind::RouterOutput => "GetRouterOutput",
        Kind::SourceEndpoint => "GetSourceEndpoint",
        _ => "DescribeFlow",
    }
}

/// The member a create, an update or a read of `kind` carries the resource under: each call of
/// that service answers the resource inside a member named for it, and the four attached types
/// answer the LIST that member names.
fn reported_member(kind: Kind) -> &'static str {
    match kind {
        Kind::Flow => "flow",
        Kind::FlowSource => "sources",
        Kind::FlowOutput => "outputs",
        Kind::FlowMediaStream => "mediaStreams",
        Kind::FlowVpcInterface => "vpcInterfaces",
        Kind::Gateway => "gateway",
        Kind::RouterNetworkInterface => "routerNetworkInterface",
        Kind::RouterInput => "routerInput",
        Kind::RouterOutput => "routerOutput",
        Kind::SourceEndpoint => "sourceEndpoint",
    }
}

/// The member a resource of `kind` publishes its LIFECYCLE value under, as that service's own
/// shape spells it: a gateway's `gatewayState`, a router resource's `state`, a source endpoint's
/// `registrationState` and a flow's `status`.
fn lifecycle_member(kind: Kind) -> &'static str {
    match kind {
        Kind::Gateway => "gatewayState",
        Kind::RouterNetworkInterface | Kind::RouterInput | Kind::RouterOutput => "state",
        Kind::SourceEndpoint => "registrationState",
        _ => "status",
    }
}

/// What the resource of `kind` is called in a diagnostic about it.
fn resource_noun(kind: Kind) -> &'static str {
    match kind {
        Kind::Flow => "flow",
        Kind::FlowSource => "flow source",
        Kind::FlowOutput => "flow output",
        Kind::FlowMediaStream => "media stream",
        Kind::FlowVpcInterface => "VPC interface",
        Kind::Gateway => "gateway",
        Kind::RouterNetworkInterface => "router network interface",
        Kind::RouterInput => "router input",
        Kind::RouterOutput => "router output",
        Kind::SourceEndpoint => "source endpoint",
    }
}

/// The states a brand-new resource of `kind` is still COMING UP in and the ones it is up in, or
/// `None` for a type whose create answers the resource as it rests.
struct Settling {
    /// The states the resource is still settling out of.
    coming_up: &'static [&'static str],
    /// The states the resource is usable in.
    ready: &'static [&'static str],
}

/// See [`Settling`] and [`readiness`].
fn settling_states(kind: Kind) -> Option<Settling> {
    match kind {
        // `GatewayState`: a gateway comes up `CREATING` and takes its changes `UPDATING`; it is
        // usable `ACTIVE`.
        Kind::Gateway => Some(Settling {
            coming_up: &["CREATING", "UPDATING"],
            ready: &["ACTIVE"],
        }),
        // `RouterNetworkInterfaceState`: an interface comes up `CREATING`, takes its changes
        // `UPDATING` and recovers `RECOVERING`; it is usable `ACTIVE`.
        Kind::RouterNetworkInterface => Some(Settling {
            coming_up: &["CREATING", "RECOVERING", "UPDATING"],
            ready: &["ACTIVE"],
        }),
        // `RouterInputState` / `RouterOutputState`: each comes up `CREATING` and is usable in the
        // `STANDBY` a created resource rests in until it is started, and in the `ACTIVE` a started
        // one carries; `STARTING`, `STOPPING`, `UPDATING`, `RECOVERING` and (for an output)
        // `MIGRATING` are the states it is moving through.
        Kind::RouterInput | Kind::RouterOutput => Some(Settling {
            coming_up: &[
                "CREATING",
                "MIGRATING",
                "RECOVERING",
                "STARTING",
                "STOPPING",
                "UPDATING",
            ],
            ready: &["ACTIVE", "STANDBY"],
        }),
        _ => None,
    }
}

/// The state MediaConnect reports for one resource of `kind`, or `None` for one it no longer
/// holds — judged on the one not-found CODE its reads answer.
async fn reported_state(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    identifier: &str,
) -> Result<Option<String>, Refusal> {
    let uri = collection_resource_uri(kind, identifier);
    match call(ctx, region, read_operation(kind), "GET", &uri, None).await {
        Ok(answered) => Ok(answered
            .get(reported_member(kind))
            .and_then(|reported| reported_text(reported, lifecycle_member(kind)))),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The flow a declaration of one of the four attached types names, which is what the create and
/// every later call on the resource address it inside.
fn declared_flow_arn(resource: &StoredResource) -> Result<String, Refusal> {
    resource
        .properties
        .get(FLOW_ARN)
        .and_then(Value::as_str)
        .filter(|flow_arn| !flow_arn.is_empty())
        .map(str::to_string)
        .ok_or_else(|| Refusal {
            code: NOT_IMPLEMENTED.to_string(),
            message: format!("{} declares no {FLOW_ARN}", resource.resource_type),
        })
}

/// The members `properties` states, under the names MediaConnect's own call takes them by.
///
/// Each value is the declaration's own with every member name INSIDE it re-cased the way that
/// model spells the same member ([`lower_camel_members`], the crate's own re-casing walk, which
/// refuses a document nested deeper than it carries rather than truncating it).
fn carried_members(properties: &Value, members: &[&str]) -> Result<Map<String, Value>, Refusal> {
    let mut carried = Map::new();
    for property in members {
        let Some(value) = properties.get(*property).filter(|value| !value.is_null()) else {
            continue;
        };
        carried.insert(
            lower_camel(property),
            lower_camel_members(value, PROPERTY_NESTING)?,
        );
    }
    Ok(carried)
}

/// The request with every member MediaConnect's model types as a number read out of the text a
/// template may have quoted it as ([`modelled_declaration`], the one reading of a quoted scalar
/// every provisioning arm in this position shares).
fn modelled(request: Value) -> Value {
    modelled_declaration("", &request, &modelled_scalar)
}

/// What the owning model types one member as, where that is not text ([`MODELLED_NUMBERS`]) —
/// and the members whose whole subtree is the caller's own data ([`TAG_MEMBERS`]).
fn modelled_scalar(member: &str) -> ModelledScalar {
    if TAG_MEMBERS.contains(&member) {
        return ModelledScalar::TextThroughout;
    }
    if MODELLED_NUMBERS.contains(&member) {
        ModelledScalar::Number
    } else {
        ModelledScalar::AsWritten
    }
}

/// Those of the tags CloudFormation gives one of these resources that MediaConnect's own creates
/// will TAKE, as the map they take them in.
///
/// The resource carries the tags its declaration asks for plus the ones CloudFormation
/// propagates, less the keys in AWS's reserved namespace: that namespace is no caller's to write,
/// so they are left off rather than sent, since a deployment must not fail over tags
/// CloudFormation adds ([`applicable_tags`], the one place that rule is written).
fn mediaconnect_tags(properties: &Value, propagated: &[(String, String)]) -> Map<String, Value> {
    tags_as_map(&tags_of(properties, &applicable_tags(propagated)))
}

/// The refusal for a declared property no call this module makes carries, naming which property
/// it was: refusing is what keeps a resource from being reported as created — or as updated —
/// with less than its declaration asked for. `properties` is the document the deployment
/// DECLARES, which on an update is not the one the record carries.
fn refuse_unapplied_properties(
    properties: &Value,
    resource: &StoredResource,
    published: &[&str],
) -> Result<(), Refusal> {
    let Value::Object(properties) = properties else {
        return Ok(());
    };
    for property in properties.keys() {
        if published.contains(&property.as_str()) {
            continue;
        }
        return Err(Refusal {
            code: NOT_IMPLEMENTED.to_string(),
            message: format!(
                "this emulator does not apply the {property} property of {}",
                resource.resource_type
            ),
        });
    }
    Ok(())
}

/// Call one AWS Elemental MediaConnect operation on the `restJson1` wire its model declares, on
/// the method and URI that operation's own `@http` binding states, naming the operation so a
/// refusal carries the diagnostic that service's own SDK would word.
async fn call(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    method: &'static str,
    uri: &str,
    body: Option<&Value>,
) -> Result<Value, Refusal> {
    call_rest_json_named(
        ctx,
        MEDIACONNECT_SIGNING_NAME,
        region,
        operation,
        method,
        uri,
        body,
    )
    .await
}

#[cfg(test)]
mod tests;
