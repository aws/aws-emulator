// SPDX-License-Identifier: CC0-1.0

//! What the projection makes of a model an owning service answered.

use super::*;

/// RULE: the model reported for a resource of a type the catalogue carries is that type's
/// schema model — only the properties the schema declares, each in the JSON type it declares —
/// and the answer exactly as it stands for a type the catalogue carries no row for.
///
/// The rows differ along what the rule generalises over: which owning service answered, which
/// type the resource is of, which JSON type the schema declares for the property (text, an
/// integer, a flag, a list), how the answering protocol spelled the value, and whether the
/// answer carries a member the type declares no property for.
#[test]
fn a_reported_model_is_the_types_schema_model() {
    // (case, the type, what the owning service answered, the model this API reports)
    let rows: &[(&str, &str, Value, Value)] = &[
        (
            "a route to a network interface, as Amazon EC2's own route structure answers it",
            "AWS::EC2::Route",
            ::serde_json::json!({
                "DestinationCidrBlock": "10.43.7.0/24",
                "NetworkInterfaceId": "eni-0123456789abcdef0",
                "InstanceOwnerId": "000000000000",
                "Origin": "CreateRoute",
                "State": "blackhole",
                "RouteTableId": "rtb-0123456789abcdef0",
                "CidrBlock": "10.43.7.0/24",
            }),
            ::serde_json::json!({
                "CidrBlock": "10.43.7.0/24",
                "DestinationCidrBlock": "10.43.7.0/24",
                "NetworkInterfaceId": "eni-0123456789abcdef0",
                "RouteTableId": "rtb-0123456789abcdef0",
            }),
        ),
        (
            "a route to a gateway, whose target is another property of the same type",
            "AWS::EC2::Route",
            ::serde_json::json!({
                "DestinationCidrBlock": "0.0.0.0/0",
                "GatewayId": "igw-0123456789abcdef0",
                "Origin": "CreateRoute",
                "State": "active",
                "RouteTableId": "rtb-0123456789abcdef0",
                "CidrBlock": "0.0.0.0/0",
            }),
            ::serde_json::json!({
                "CidrBlock": "0.0.0.0/0",
                "DestinationCidrBlock": "0.0.0.0/0",
                "GatewayId": "igw-0123456789abcdef0",
                "RouteTableId": "rtb-0123456789abcdef0",
            }),
        ),
        (
            "a listener, whose port the schema declares an integer and the answer spells as text",
            "AWS::ElasticLoadBalancingV2::Listener",
            ::serde_json::json!({
                "ListenerArn": "arn:listener",
                "LoadBalancerArn": "arn:lb",
                "Port": "8080",
                "Protocol": "TCP",
                "DefaultActions": [{ "Type": "forward", "TargetGroupArn": "arn:tg" }],
            }),
            ::serde_json::json!({
                "ListenerArn": "arn:listener",
                "LoadBalancerArn": "arn:lb",
                "Port": 8080,
                "Protocol": "TCP",
                "DefaultActions": [{ "Type": "forward", "TargetGroupArn": "arn:tg" }],
            }),
        ),
        (
            "a listener on the lowest port a listener takes traffic on",
            "AWS::ElasticLoadBalancingV2::Listener",
            ::serde_json::json!({ "ListenerArn": "arn:listener", "Port": "1" }),
            ::serde_json::json!({ "ListenerArn": "arn:listener", "Port": 1 }),
        ),
        (
            // A type the report that led here did not cite, read through the same path: its
            // counts and timings are integers and its health-check switch a flag, while the
            // port the check is made on is text, the keyword naming the traffic port being one
            // of its values.
            "a target group, whose counts, timings and flag the schema types",
            "AWS::ElasticLoadBalancingV2::TargetGroup",
            ::serde_json::json!({
                "TargetGroupArn": "arn:tg",
                "TargetGroupName": "a-group",
                "Port": "80",
                "Protocol": "HTTP",
                "HealthCheckEnabled": "true",
                "HealthCheckIntervalSeconds": "30",
                "HealthCheckTimeoutSeconds": "5",
                "HealthyThresholdCount": "5",
                "UnhealthyThresholdCount": "2",
                "HealthCheckPort": "traffic-port",
                "VpcId": "vpc-0123456789abcdef0",
            }),
            ::serde_json::json!({
                "TargetGroupArn": "arn:tg",
                "TargetGroupName": "a-group",
                "Port": 80,
                "Protocol": "HTTP",
                "HealthCheckEnabled": true,
                "HealthCheckIntervalSeconds": 30,
                "HealthCheckTimeoutSeconds": 5,
                "HealthyThresholdCount": 5,
                "UnhealthyThresholdCount": 2,
                "HealthCheckPort": "traffic-port",
                "VpcId": "vpc-0123456789abcdef0",
            }),
        ),
        (
            // A value already of the declared type travels untouched, whichever side wrote it:
            // the projection states the type, it does not re-spell a value that has it.
            "a listener whose port the answer already carries as a number",
            "AWS::ElasticLoadBalancingV2::Listener",
            ::serde_json::json!({ "ListenerArn": "arn:listener", "Port": 443 }),
            ::serde_json::json!({ "ListenerArn": "arn:listener", "Port": 443 }),
        ),
        (
            // ...and a value no reading of which is of the declared type is left as it stands:
            // the schema is what the model is projected onto, and such a value says nothing
            // about the property.
            "a listener whose port the answer carries as text that spells no number",
            "AWS::ElasticLoadBalancingV2::Listener",
            ::serde_json::json!({ "ListenerArn": "arn:listener", "Port": "" }),
            ::serde_json::json!({ "ListenerArn": "arn:listener", "Port": "" }),
        ),
        (
            "a type the catalogue carries no row for, reported as the owning service answered",
            "AWS::EC2::VPC",
            ::serde_json::json!({ "VpcId": "vpc-0123456789abcdef0", "State": "available" }),
            ::serde_json::json!({ "VpcId": "vpc-0123456789abcdef0", "State": "available" }),
        ),
    ];

    for (case, type_name, answered, expected) in rows {
        let model = projected(type_name, answered.clone());
        assert_eq!(
            &model, expected,
            "case {case:?}: expected {expected}, got {model}"
        );
    }
}

/// A row is only safe if it is COMPLETE, so the properties it states are stated once each and
/// in the order the schema publishes them — which is how a reader checks a row against that
/// schema at all.
#[test]
fn every_row_states_each_property_once_in_the_schemas_own_order() {
    for schema in TYPE_SCHEMAS {
        let declared: Vec<&str> = schema
            .properties
            .iter()
            .map(|(property, _)| *property)
            .collect();
        let mut sorted = declared.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            declared, sorted,
            "case {:?}: expected each property once, in the order the schema publishes them",
            schema.type_name
        );
    }
}
