// SPDX-License-Identifier: CC0-1.0

//! The ten AWS Elemental MediaConnect rows — the FLOW and the source, output, media stream and
//! VPC interface attached to one, the GATEWAY, and the router network interface, input, output
//! and source endpoint of the router estate — carried in a file of their own so [`super`] stays
//! inside the line bound this project holds a file to.

use super::*;
/// The ten type names and the arms that provision each resource, so this table and those arms
/// cannot name the same type or the same attribute differently.
use crate::state::provisioning::mediaconnect_resources as mediaconnect;

/// Which of the ten types `resource_type` names, or `None` for any other type — the one question
/// the table asks before it reaches this row.
pub(super) fn kind_of(resource_type: &str) -> Option<mediaconnect::Kind> {
    mediaconnect::kind_of(resource_type)
}

/// The two groups of the generated id MediaConnect mints for a flow, a gateway, a source and an
/// output, which its `FlowArn`/`GatewayArn` patterns admit: a generation prefix, a sixteen-character
/// group and a twelve-character one, all lowercase hexadecimal
/// (`arn:aws:mediaconnect:<region>:<account>:flow:1-<16>-<12>:<name>`).
const GENERATED_ID_PREFIX: &str = "1";
const GENERATED_ID_COUNTER_DIGITS: usize = 16;
const GENERATED_ID_OPAQUE_DIGITS: usize = 12;

/// The id the ROUTER estate's ARNs carry instead, whose patterns fix it at exactly twelve
/// lowercase alphanumeric characters and carry no name segment at all
/// (`^arn:(aws[a-zA-Z-]*):mediaconnect:[a-z0-9-]+:[0-9]{12}:routerInput:[a-z0-9]{12}$`, and the
/// same for `routerOutput`, `routerNetworkInterface` and `sourceEndpoint`).
const ROUTER_ID_DIGITS: usize = 12;

/// MediaConnect's ARN namespace, which is also its signing name (`awsService.arnNamespace`).
const MEDIACONNECT_ARN_NAMESPACE: &str = "mediaconnect";

/// The segment of an ARN this service minted that carries the resource's own generated id, which
/// is what a SUB-RESOURCE of a flow is addressed under (`…:flow:<flow id>:<name>` — the source of
/// that flow is `…:source:<flow id>:<name>`).
const ARN_RESOURCE_ID_SEGMENT: usize = 6;

/// What `Ref` returns for one of the ten resources, and what `Fn::GetAtt` reads off it.
///
/// Each identity is one MediaConnect MINTS — no create of that family takes an identifier for the
/// resource it makes — so the value is a STAND-IN of the form the type's own ARN pattern fixes,
/// which `super::super::provisioning` re-points at the ARN the create really answered
/// ([`mediaconnect`]). Publishing it is what lets a declaration that names its flow, its network
/// interface or its router output through `Fn::GetAtt` reach the resource that service really
/// made: the stand-in is the value the reference resolved to before the create, and the pair of
/// the two is what carries it over.
///
/// A resource MediaConnect addresses WITHIN its flow — a media stream and a VPC interface, each
/// named inside one — publishes the PAIR of that flow and its own name, which is what every call
/// of that service on one takes and so what its `Ref` returns.
pub(super) fn row(
    resource_type: &str,
    region: &str,
    name: &str,
    properties: &Value,
    scope: &Scope<'_>,
    budget: &mut Budget,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let Some(kind) = kind_of(resource_type) else {
        return (name.to_string(), attributes);
    };
    let flow_arn = declared_flow_arn(properties, scope, budget);
    let identity = match kind {
        mediaconnect::Kind::Flow => named_arn(resource_type, region, "flow", name),
        mediaconnect::Kind::FlowSource => {
            // A source is a sub-resource of its flow: its ARN carries the FLOW's generated id and
            // the source's own name, so it is built on the flow the declaration names.
            flow_arn
                .as_deref()
                .and_then(resource_id_of)
                .map(|flow_id| {
                    arn(region, &format!("source:{flow_id}:{name}"))
                })
                .unwrap_or_else(|| named_arn(resource_type, region, "source", name))
        }
        mediaconnect::Kind::FlowOutput => named_arn(resource_type, region, "output", name),
        mediaconnect::Kind::Gateway => named_arn(resource_type, region, "gateway", name),
        mediaconnect::Kind::FlowMediaStream | mediaconnect::Kind::FlowVpcInterface => {
            return (
                composite_identity_pair(flow_arn.as_deref().unwrap_or_default(), name),
                attributes,
            );
        }
        mediaconnect::Kind::RouterNetworkInterface
        | mediaconnect::Kind::RouterInput
        | mediaconnect::Kind::RouterOutput
        | mediaconnect::Kind::SourceEndpoint => {
            router_arn(resource_type, region, router_segment(kind), name)
        }
    };
    for attribute in identity_attributes(kind) {
        attributes.insert((*attribute).to_string(), identity.clone());
    }
    if let Some(attribute) = identifier_attribute(kind) {
        attributes.insert(
            attribute.to_string(),
            router_id(resource_type, name),
        );
    }
    (identity, attributes)
}

/// The attribute each type publishes its own ARN under, which is the same value its `Ref`
/// returns: the one return value these rules can compute a stand-in for, every other published
/// value being one only MediaConnect can state and so one the create's own answer carries.
fn identity_attributes(kind: mediaconnect::Kind) -> &'static [&'static str] {
    match kind {
        mediaconnect::Kind::Flow => &["FlowArn"],
        mediaconnect::Kind::FlowSource => &["SourceArn"],
        mediaconnect::Kind::FlowOutput => &["OutputArn"],
        mediaconnect::Kind::Gateway => &["GatewayArn"],
        mediaconnect::Kind::RouterNetworkInterface
        | mediaconnect::Kind::RouterInput
        | mediaconnect::Kind::RouterOutput
        | mediaconnect::Kind::SourceEndpoint => &["Arn"],
        // The two types addressed within a flow publish no ARN of their own.
        mediaconnect::Kind::FlowMediaStream | mediaconnect::Kind::FlowVpcInterface => &[],
    }
}

/// The attribute the ROUTER estate publishes the id INSIDE that ARN under, which those types
/// report beside it (`RouterInput$Id`, "the unique identifier of the router input").
fn identifier_attribute(kind: mediaconnect::Kind) -> Option<&'static str> {
    matches!(
        kind,
        mediaconnect::Kind::RouterNetworkInterface
            | mediaconnect::Kind::RouterInput
            | mediaconnect::Kind::RouterOutput
            | mediaconnect::Kind::SourceEndpoint
    )
    .then_some("Id")
}

/// The resource segment each router-estate ARN carries before that id.
fn router_segment(kind: mediaconnect::Kind) -> &'static str {
    match kind {
        mediaconnect::Kind::RouterNetworkInterface => "routerNetworkInterface",
        mediaconnect::Kind::RouterInput => "routerInput",
        mediaconnect::Kind::RouterOutput => "routerOutput",
        _ => "sourceEndpoint",
    }
}

/// The flow a declaration of a resource attached to one names, as the declaration resolves it —
/// the stand-in of the flow's own identity where the flow is declared in the same template, which
/// is the value this row builds the attached resource's identity on.
fn declared_flow_arn(
    properties: &Value,
    scope: &Scope<'_>,
    budget: &mut Budget,
) -> Option<String> {
    properties
        .get("FlowArn")
        .and_then(|value| text(value, scope, 0, budget))
        .filter(|flow_arn| !flow_arn.is_empty())
}

/// The generated id the resource-id segment of `arn` carries, or `None` for a value that carries
/// no such segment — the inverse of the fragments below, and how a sub-resource of a flow is
/// built under the flow's own id.
fn resource_id_of(arn: &str) -> Option<&str> {
    arn.split(':')
        .nth(ARN_RESOURCE_ID_SEGMENT)
        .filter(|segment| !segment.is_empty())
}

/// An ARN of the form `…:<resource>:<generated id>:<name>`, the shape MediaConnect mints for a
/// flow, a gateway, a source and an output.
fn named_arn(salt: &str, region: &str, resource: &str, name: &str) -> String {
    arn(
        region,
        &format!("{resource}:{}:{name}", generated_id(salt, name)),
    )
}

/// An ARN of the form `…:<resource>:<twelve characters>`, the shape it mints for the router
/// estate.
fn router_arn(salt: &str, region: &str, resource: &str, name: &str) -> String {
    arn(region, &format!("{resource}:{}", router_id(salt, name)))
}

/// One MediaConnect ARN in this emulator's own account.
fn arn(region: &str, resource: &str) -> String {
    ::emulator_server::emulator_arn(MEDIACONNECT_ARN_NAMESPACE, region, resource)
}

/// The two-part generated id such an ARN carries, stable across reads for the reason
/// [`derived_digits`] gives.
fn generated_id(salt: &str, name: &str) -> String {
    format!(
        "{GENERATED_ID_PREFIX}-{}-{}",
        derived_digits(salt, name, GENERATED_ID_COUNTER_DIGITS, Alphabet::Lower),
        derived_digits(
            GENERATED_ID_PREFIX,
            name,
            GENERATED_ID_OPAQUE_DIGITS,
            Alphabet::Lower
        )
    )
}

/// The twelve-character id a router-estate ARN carries, stable for the same reason.
fn router_id(salt: &str, name: &str) -> String {
    derived_digits(salt, name, ROUTER_ID_DIGITS, Alphabet::Lower)
}
