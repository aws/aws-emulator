// SPDX-License-Identifier: CC0-1.0

//! The resource TYPE's SCHEMA a model read back from an owning service is projected onto.
//!
//! ## The rule this module carries
//!
//! The resource model this API reports is the resource TYPE's model: the properties its
//! registry schema declares and no others, each carried in the JSON type that schema declares
//! for it. That is the rule every provider of this crate already holds to for the types it
//! reads property by property ([`crate::state::native`] names each type's declared set, and
//! every value it projects it builds itself), and it is the rule this module carries for the
//! types read back through the OWNING service's own configuration read
//! ([`super::read`]) — where the answer is that service's record in that service's own
//! vocabulary: a member its describe answers that the type declares no property for, and a
//! number its wire protocol spells as text.
//!
//! Why it matters to a client: a model is diffed against a desired state and round-tripped
//! straight back into an update, so a key the schema does not declare is drift that does not
//! exist and a property the schema types as a number, reported as a string, is a type error in
//! a schema-validating client and a spurious change in a diff.
//!
//! ## What a row carries, and where it comes from
//!
//! [`TYPE_SCHEMAS`] is a catalogue: one row per resource type, carrying EVERY property that
//! type's schema declares with the JSON `type` it declares for it. Catalog source: the
//! `properties` object of each type's resource provider schema, as CloudFormation publishes it
//! (`DescribeType`), together with the read-only properties its `readOnlyProperties` points at
//! — which are properties of the type too, and are exactly the ones a read reports.
//!
//! A row has to be COMPLETE over what the owning service's read can answer: a property the
//! schema declares that a row omits would be dropped from the model of a resource that really
//! has it. So the catalogue is deliberately PARTIAL, as every schema catalogue in this crate
//! is — a type with NO row is reported exactly as the owning service answered it, which is what
//! this path did for every type before any row existed.

use ::serde_json::{Map, Value};

use crate::state::registry_schema::DeclaredType;

/// One resource type's declared properties, each with the JSON type its schema declares.
#[derive(Debug, Clone, Copy)]
struct TypeSchema {
    /// The type, as a request names it (`TypeName`).
    type_name: &'static str,
    /// EVERY property its schema declares, in the order that schema publishes them
    /// (alphabetically), each with its declared `type`.
    properties: &'static [(&'static str, DeclaredType)],
}

/// The resource types whose read model this stage projects — see the module docs for what a row
/// carries and where it comes from.
const TYPE_SCHEMAS: &[TypeSchema] = &[
    // `AWS::EC2::Route`: a route is the table it is in, the destination it carries and the ONE
    // target it sends that destination's traffic to — one property per kind of target Amazon
    // EC2's own `CreateRoute` takes. `CidrBlock` is the read-only half of the identifier the
    // schema's `primaryIdentifier` points at, beside `RouteTableId`.
    //
    // Amazon EC2's own route structure (`DescribeRouteTables`) answers more than those: the
    // `Origin` that says which call created the route, the `State` it is in, and the
    // `InstanceOwnerId` of an instance target. None of them is a property of this type, so none
    // of them is part of a model of it.
    TypeSchema {
        type_name: "AWS::EC2::Route",
        properties: &[
            ("CarrierGatewayId", DeclaredType::Text),
            ("CidrBlock", DeclaredType::Text),
            ("CoreNetworkArn", DeclaredType::Text),
            ("DestinationCidrBlock", DeclaredType::Text),
            ("DestinationIpv6CidrBlock", DeclaredType::Text),
            ("DestinationPrefixListId", DeclaredType::Text),
            ("EgressOnlyInternetGatewayId", DeclaredType::Text),
            ("GatewayId", DeclaredType::Text),
            ("InstanceId", DeclaredType::Text),
            ("LocalGatewayId", DeclaredType::Text),
            ("NatGatewayId", DeclaredType::Text),
            ("NetworkInterfaceId", DeclaredType::Text),
            ("RouteTableId", DeclaredType::Text),
            ("TransitGatewayId", DeclaredType::Text),
            ("VpcEndpointId", DeclaredType::Text),
            ("VpcPeeringConnectionId", DeclaredType::Text),
        ],
    },
    // `AWS::ElasticLoadBalancingV2::Listener`: the load balancer the listener is on, the port
    // and protocol it takes traffic on, the actions of its default rule, the certificates and
    // policies that terminate TLS on it, the attributes a call of its own sets, and the
    // read-only `ListenerArn` Elastic Load Balancing minted. `Port` is an INTEGER in that
    // schema, while the awsQuery answer it is read from spells every member as text.
    TypeSchema {
        type_name: "AWS::ElasticLoadBalancingV2::Listener",
        properties: &[
            ("AlpnPolicy", DeclaredType::Collection),
            ("Certificates", DeclaredType::Collection),
            ("DefaultActions", DeclaredType::Collection),
            ("ListenerArn", DeclaredType::Text),
            ("ListenerAttributes", DeclaredType::Collection),
            ("LoadBalancerArn", DeclaredType::Text),
            ("MutualAuthentication", DeclaredType::Structure),
            ("Port", DeclaredType::Integer),
            ("Protocol", DeclaredType::Text),
            ("SslPolicy", DeclaredType::Text),
        ],
    },
    // `AWS::ElasticLoadBalancingV2::TargetGroup`: what the group takes traffic on, how it is
    // health-checked, the targets registered in it, its attributes and tags, and the four the
    // schema marks read-only (`TargetGroupArn`, `TargetGroupFullName`, `TargetGroupName` and the
    // `LoadBalancerArns` of the balancers that route to it). Its port, the two health-check
    // timings and the two thresholds are INTEGERS in that schema; `HealthCheckPort` is text,
    // since it admits the keyword that names the traffic port.
    TypeSchema {
        type_name: "AWS::ElasticLoadBalancingV2::TargetGroup",
        properties: &[
            ("HealthCheckEnabled", DeclaredType::Flag),
            ("HealthCheckIntervalSeconds", DeclaredType::Integer),
            ("HealthCheckPath", DeclaredType::Text),
            ("HealthCheckPort", DeclaredType::Text),
            ("HealthCheckProtocol", DeclaredType::Text),
            ("HealthCheckTimeoutSeconds", DeclaredType::Integer),
            ("HealthyThresholdCount", DeclaredType::Integer),
            ("IpAddressType", DeclaredType::Text),
            ("LoadBalancerArns", DeclaredType::Collection),
            ("Matcher", DeclaredType::Structure),
            ("Name", DeclaredType::Text),
            ("Port", DeclaredType::Integer),
            ("Protocol", DeclaredType::Text),
            ("ProtocolVersion", DeclaredType::Text),
            ("Tags", DeclaredType::Collection),
            ("TargetGroupArn", DeclaredType::Text),
            ("TargetGroupAttributes", DeclaredType::Collection),
            ("TargetGroupFullName", DeclaredType::Text),
            ("TargetGroupName", DeclaredType::Text),
            ("TargetType", DeclaredType::Text),
            ("Targets", DeclaredType::Collection),
            ("UnhealthyThresholdCount", DeclaredType::Integer),
            ("VpcId", DeclaredType::Text),
        ],
    },
];

/// `properties` as a model of `type_name`: the properties that type's schema declares, each in
/// the JSON type it declares — and `properties` exactly as it stands for a type with no row.
///
/// A value of another JSON type is carried in the declared one where its text spells one value
/// of that type ([`read_as`]), which is what an answer whose protocol spells every member as
/// text carries a number and a flag as; a value no reading of which is of the declared type is
/// left as it stands rather than dropped — the schema is what the model is projected onto, and
/// a value this cannot place says nothing about the property.
pub(super) fn projected(type_name: &str, properties: Value) -> Value {
    let Some(schema) = TYPE_SCHEMAS
        .iter()
        .find(|schema| schema.type_name == type_name)
    else {
        return properties;
    };
    let Value::Object(model) = properties else {
        return properties;
    };
    let projected: Map<String, Value> = model
        .into_iter()
        .filter_map(|(property, value)| {
            let declared = schema
                .properties
                .iter()
                .find(|(declared, _)| *declared == property)
                .map(|(_, declared)| *declared)?;
            Some((property, read_as(declared, value)))
        })
        .collect();
    Value::Object(projected)
}

/// `value` in the JSON type `declared`, where it is not already of it and its text spells one
/// value of it; `value` itself otherwise.
///
/// Only a number and a flag are read out of text: those are the types an awsQuery or ec2Query
/// answer carries as the text of an element, and each has exactly ONE reading — the number the
/// text spells, and the two spellings of a boolean. Nothing is read out of text for a
/// structure or a list, whose entries the read that produced them is what assembles.
fn read_as(declared: DeclaredType, value: Value) -> Value {
    if declared.admits(&value) {
        return value;
    }
    let Some(text) = value.as_str() else {
        return value;
    };
    let read = match declared {
        DeclaredType::Integer | DeclaredType::Number => text
            .parse::<::serde_json::Number>()
            .ok()
            .map(Value::Number),
        DeclaredType::Flag => text.parse::<bool>().ok().map(Value::Bool),
        DeclaredType::Text | DeclaredType::Structure | DeclaredType::Collection => None,
    };
    match read {
        Some(read) if declared.admits(&read) => read,
        _ => value,
    }
}

#[cfg(test)]
mod tests;
