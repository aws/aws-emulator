// SPDX-License-Identifier: CC0-1.0

//! The destinations a route to a VPC ENDPOINT may match on, driven over the wire the service
//! actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body carries
//! `Action=<Operation>`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: **a route whose target is a VPC endpoint is matched on whole subnets of
//! the VPC, so a destination that falls inside one of the VPC's subnet CIDR blocks has to BE one
//! of those blocks** — a longer prefix inside a subnet names a part of that subnet, which is not
//! a destination traffic can be steered to an endpoint for, and it is refused with HTTP 400,
//! `InvalidParameterValue` and AWS's fixed sentence "Route destination doesn't match any subnet
//! CIDR blocks.", leaving the route table as it was. A destination NO subnet covers is not held
//! to this at all: it addresses something beyond the VPC's subnets, which is what the
//! `0.0.0.0/0` route of every inspection deployment matches. It is a rule about the ENDPOINT
//! target, so every other target kind is unaffected, and it holds for both operations that point
//! a route at a target: `CreateRoute` and `ReplaceRoute`.
//!
//! The rows differ along what the rule generalises over: which subnet of the VPC covers the
//! destination, how much narrower than that subnet it is (one bit, and a single address), the
//! subnet block itself, a block of the VPC no subnet covers, a block outside the VPC, every
//! address at once, and the same narrow destination toward a target that is not an endpoint.

use ec2::ops::create_route::DESTINATION_MATCHES_NO_SUBNET_BLOCK;
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The block the VPC these routes belong to is created with.
const VPC_CIDR: &str = "10.42.0.0/16";

/// The subnet the firewall endpoint sits in — deliberately a different size from the two
/// below, so a row inside it is narrower than a block of another width.
const FIREWALL_SUBNET_CIDR: &str = "10.42.0.0/28";

/// The subnet the packets would leave from.
const SOURCE_SUBNET_CIDR: &str = "10.42.1.0/24";

/// The subnet they would be addressed to.
const DESTINATION_SUBNET_CIDR: &str = "10.42.2.0/24";

/// The endpoint service the endpoint is created for: one of the PARTNER family
/// (`com.amazonaws.vpce.<region>.<service-id>`), the family a Gateway Load Balancer endpoint is
/// created to — "supported for Gateway Load Balancer endpoints only"
/// (`CreateRouteRequest$VpcEndpointId`) being the one endpoint type a route may name.
const ENDPOINT_SERVICE: &str = "com.amazonaws.vpce.us-east-1.vpce-svc-0123456789abcdef0";

/// The code a refused destination carries.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a response body, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// The network the rows are named to: a VPC with three subnets, a Gateway Load Balancer endpoint
/// in the firewall subnet, a network interface in the source subnet — the target that is NOT an
/// endpoint — and a route table of that VPC.
struct Network {
    vpc_endpoint_id: String,
    network_interface_id: String,
    route_table_id: String,
}

/// Build that network through EC2's own operations; every id is the one EC2 minted.
async fn network(router: &MultiServiceRouter) -> Network {
    let case = "the network the destinations are named to";
    let vpc = ok(case, router, "CreateVpc", &[param("CidrBlock", VPC_CIDR)]).await;
    let vpc_id = member(case, &vpc, "vpcId");
    let mut subnets = Vec::new();
    for (index, cidr) in [
        FIREWALL_SUBNET_CIDR,
        SOURCE_SUBNET_CIDR,
        DESTINATION_SUBNET_CIDR,
    ]
    .into_iter()
    .enumerate()
    {
        let zone = format!("{REGION}{}", ["a", "b", "c"][index]);
        let subnet = ok(
            case,
            router,
            "CreateSubnet",
            &[
                param("VpcId", &vpc_id),
                param("CidrBlock", cidr),
                param("AvailabilityZone", &zone),
            ],
        )
        .await;
        subnets.push(member(case, &subnet, "subnetId"));
    }
    let endpoint = ok(
        case,
        router,
        "CreateVpcEndpoint",
        &[
            param("VpcId", &vpc_id),
            param("ServiceName", ENDPOINT_SERVICE),
            param("VpcEndpointType", "GatewayLoadBalancer"),
            param("SubnetId.1", &subnets[0]),
        ],
    )
    .await;
    let interface = ok(
        case,
        router,
        "CreateNetworkInterface",
        &[param("SubnetId", &subnets[1])],
    )
    .await;
    let table = ok(case, router, "CreateRouteTable", &[param("VpcId", &vpc_id)]).await;
    Network {
        vpc_endpoint_id: member(case, &endpoint, "vpcEndpointId"),
        network_interface_id: member(case, &interface, "networkInterfaceId"),
        route_table_id: member(case, &table, "routeTableId"),
    }
}

/// One row: a destination, the target member it is pointed at, and whether the route is admitted.
struct Row {
    case: &'static str,
    destination: &'static str,
    /// Whether the target is the VPC endpoint; the other target is the network interface, which
    /// no such rule holds for.
    toward_the_endpoint: bool,
    admitted: bool,
}

/// The rows: the subnet blocks themselves, the prefixes inside them, the ranges of the VPC no
/// subnet covers, and the control toward a target that is not an endpoint.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a destination equal to a subnet block",
            destination: DESTINATION_SUBNET_CIDR,
            toward_the_endpoint: true,
            admitted: true,
        },
        Row {
            case: "the firewall subnet's own block, a different width",
            destination: FIREWALL_SUBNET_CIDR,
            toward_the_endpoint: true,
            admitted: true,
        },
        Row {
            case: "the lower half of a subnet block",
            destination: "10.42.2.0/25",
            toward_the_endpoint: true,
            admitted: false,
        },
        Row {
            case: "the upper half of the same subnet block",
            destination: "10.42.2.128/25",
            toward_the_endpoint: true,
            admitted: false,
        },
        Row {
            case: "one address inside a subnet",
            destination: "10.42.1.10/32",
            toward_the_endpoint: true,
            admitted: false,
        },
        Row {
            case: "a prefix inside the narrowest subnet",
            destination: "10.42.0.0/29",
            toward_the_endpoint: true,
            admitted: false,
        },
        Row {
            case: "a block of the VPC no subnet covers",
            destination: "10.42.9.0/24",
            toward_the_endpoint: true,
            admitted: true,
        },
        Row {
            case: "a block outside the VPC altogether",
            destination: "198.51.100.0/24",
            toward_the_endpoint: true,
            admitted: true,
        },
        Row {
            case: "every address at once",
            destination: "0.0.0.0/0",
            toward_the_endpoint: true,
            admitted: true,
        },
        Row {
            case: "a half-subnet toward an interface rather than an endpoint",
            destination: "10.42.2.0/25",
            toward_the_endpoint: false,
            admitted: true,
        },
    ]
}

/// RULE: a destination covered by a subnet of the VPC is admitted toward a VPC endpoint only
/// when it IS that subnet's block; every narrower one is refused with AWS's fixed sentence and
/// the table is left as it was.
#[tokio::test]
async fn an_endpoint_route_matches_whole_subnets_of_its_vpc() {
    let router = super::ec2_query::emulator().0;
    let built = network(&router).await;
    let mut admitted: Vec<String> = vec![VPC_CIDR.to_string()];

    for row in rows() {
        let case = row.case;
        let target = if row.toward_the_endpoint {
            param("VpcEndpointId", &built.vpc_endpoint_id)
        } else {
            param("NetworkInterfaceId", &built.network_interface_id)
        };
        let params = [
            param("RouteTableId", &built.route_table_id),
            param("DestinationCidrBlock", row.destination),
            target,
        ];
        let (status, body) = call(&router, "CreateRoute", &params).await;
        if row.admitted {
            assert_eq!(
                (status, element(&body, "return").as_deref()),
                (200, Some("true")),
                "case {case:?}: expected the destination {destination} admitted, got {status} \
                 with body {body}",
                destination = row.destination
            );
            admitted.push(row.destination.to_string());
        } else {
            assert_eq!(
                (
                    status,
                    error_code(&body).as_str(),
                    error_message(&body).as_str(),
                ),
                (
                    400,
                    INVALID_PARAMETER_VALUE,
                    DESTINATION_MATCHES_NO_SUBNET_BLOCK,
                ),
                "case {case:?}: expected the destination {destination} refused, got {status} \
                 with body {body}",
                destination = row.destination
            );
        }
    }

    // The table holds exactly the routes that were admitted — its VPC's own local route and
    // each accepted destination — so every refusal above wrote nothing.
    let read = ok(
        "the table the rows were named to",
        &router,
        "DescribeRouteTables",
        &[param("RouteTableId.1", &built.route_table_id)],
    )
    .await;
    assert_eq!(
        elements(&read, "destinationCidrBlock"),
        admitted,
        "expected only the admitted destinations in the table, got {read}"
    );
}

/// RULE, the same destination rule on the operation that RE-POINTS a route: a route a caller
/// created toward an interface cannot be re-pointed at a VPC endpoint when its destination is
/// narrower than the subnet covering it, and one whose destination is a subnet block can.
#[tokio::test]
async fn a_replacement_toward_an_endpoint_is_held_to_the_same_destinations() {
    let router = super::ec2_query::emulator().0;
    let built = network(&router).await;

    // (case, the destination of the route created toward the interface, whether the replacement
    //  toward the endpoint is admitted)
    let rows: [(&str, &str, bool); 3] = [
        ("a destination equal to a subnet block", DESTINATION_SUBNET_CIDR, true),
        ("half of a subnet block", "10.42.2.0/25", false),
        ("one address inside a subnet", "10.42.1.10/32", false),
    ];

    for (case, destination, admitted) in rows {
        ok(
            case,
            &router,
            "CreateRoute",
            &[
                param("RouteTableId", &built.route_table_id),
                param("DestinationCidrBlock", destination),
                param("NetworkInterfaceId", &built.network_interface_id),
            ],
        )
        .await;
        let (status, body) = call(
            &router,
            "ReplaceRoute",
            &[
                param("RouteTableId", &built.route_table_id),
                param("DestinationCidrBlock", destination),
                param("VpcEndpointId", &built.vpc_endpoint_id),
            ],
        )
        .await;
        if admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the replacement admitted, got {status} with body {body}"
            );
        } else {
            assert_eq!(
                (
                    status,
                    error_code(&body).as_str(),
                    error_message(&body).as_str(),
                ),
                (
                    400,
                    INVALID_PARAMETER_VALUE,
                    DESTINATION_MATCHES_NO_SUBNET_BLOCK,
                ),
                "case {case:?}: expected the replacement refused, got {status} with body {body}"
            );
        }

        // Either way the route still has exactly one target: the replacement that was refused
        // left it pointing at the interface it was created toward.
        let read = ok(
            case,
            &router,
            "DescribeRouteTables",
            &[param("RouteTableId.1", &built.route_table_id)],
        )
        .await;
        let expected_target = if admitted {
            built.vpc_endpoint_id.clone()
        } else {
            built.network_interface_id.clone()
        };
        assert!(
            read.contains(&expected_target),
            "case {case:?}: expected the route to point at {expected_target}, got {read}"
        );
    }
}
