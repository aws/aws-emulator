// SPDX-License-Identifier: CC0-1.0

//! The targets a route whose destination lies inside the VPC's OWN address space may name,
//! end to end over the ec2Query wire through the crate's shared [`super::ec2_query`] harness.
//!
//! The rule under test: EVERY ROUTE TABLE CARRIES THE VPC'S OWN TRAFFIC THROUGH ITS LOCAL
//! ROUTE, so a route whose destination is EQUAL TO OR MORE SPECIFIC THAN one of the blocks the
//! VPC holds is admitted only toward a target that is itself inside the VPC — a network
//! interface or an instance — and refused toward every other target at HTTP 400
//! `InvalidParameterValue`, in one fixed sentence whose only variable part is the destination
//! the request gave. A destination the VPC does not hold, and one WIDER than a block it holds,
//! are outside the rule and are stored like any other route. The VPC ENDPOINT target EC2
//! reaches through an endpoint network interface of the VPC is one of the targets inside it
//! too; its rows live in [`super::route_target_member_resolution`], beside that member's own
//! resolution.
//!
//! The rule holds of the two operations that point a route at a target: `CreateRoute` and
//! `ReplaceRoute`, which resolves a route's new target by the same reading — so a route cannot
//! be re-pointed at a target it could not have been created toward.
//!
//! The rows span what the rule generalises over rather than the one case a caller hits: which
//! block of the VPC the destination falls inside (its primary block, a second block associated
//! afterwards, its Amazon-provided IPv6 block), how specific the destination is (the block
//! itself, a longer prefix, a single address), which address family it is in, which target the
//! route names (an internet gateway, an egress-only internet gateway, a network interface, an
//! instance), and which way the route is written (created, or replaced onto another target).
//! Every refused row is followed by a read of the table, because a refused route must not be
//! stored.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-east-2";

/// The AMI the one launch of this suite names: which image an instance runs is not the subject.
const AMI: &str = "ami-0123456789abcdef0";

/// The HTTP status EC2 answers a refused request with, and the code this refusal carries.
const REFUSED: u16 = 400;
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The two IPv4 blocks the fixture VPC holds: the one it was created with, and one associated
/// afterwards — so a destination inside EITHER is inside the VPC's own address space.
const PRIMARY_BLOCK: &str = "10.80.0.0/16";
const SECOND_BLOCK: &str = "10.81.0.0/16";

/// The sentence EC2 answers a route whose destination shadows the VPC's own address space:
/// fixed text around the destination the REQUEST gave, naming the two targets such a route may
/// have. Written out here rather than read from the crate, so the test pins the text a client
/// matches on.
fn shadows_the_vpc_message(destination: &str) -> String {
    format!(
        "The destination CIDR block {destination} is equal to or more specific than one of this \
         VPC's CIDR blocks. This route can target only an interface or an instance."
    )
}

/// One call that must be served, as its body.
async fn ok(router: &MultiServiceRouter, case: &str, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a served body, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// The one network the rows are read against: a VPC holding two IPv4 blocks and an
/// Amazon-provided IPv6 block, one route table of it, and one target of each kind the rule
/// tells apart.
struct Network {
    router: MultiServiceRouter,
    route_table_id: String,
    /// The VPC's Amazon-provided IPv6 block, as the association reported it.
    ipv6_block: String,
    internet_gateway_id: String,
    egress_only_gateway_id: String,
    network_interface_id: String,
    instance_id: String,
}

impl Network {
    /// Stand the network up through the operations that mint each resource, so every id a row
    /// names is one the service issued.
    async fn create() -> Self {
        let case = "the network";
        let (router, _engine) = super::ec2_query::emulator();
        let vpc = ok(
            &router,
            case,
            "CreateVpc",
            &[param("CidrBlock", PRIMARY_BLOCK)],
        )
        .await;
        let vpc_id = member(case, &vpc, "vpcId");
        ok(
            &router,
            case,
            "AssociateVpcCidrBlock",
            &[param("VpcId", &vpc_id), param("CidrBlock", SECOND_BLOCK)],
        )
        .await;
        let associated = ok(
            &router,
            case,
            "AssociateVpcCidrBlock",
            &[
                param("VpcId", &vpc_id),
                param("AmazonProvidedIpv6CidrBlock", "true"),
            ],
        )
        .await;
        let ipv6_block = member(case, &associated, "ipv6CidrBlock");
        let subnet = ok(
            &router,
            case,
            "CreateSubnet",
            &[param("VpcId", &vpc_id), param("CidrBlock", "10.80.1.0/24")],
        )
        .await;
        let subnet_id = member(case, &subnet, "subnetId");
        let table = ok(
            &router,
            case,
            "CreateRouteTable",
            &[param("VpcId", &vpc_id)],
        )
        .await;
        let route_table_id = member(case, &table, "routeTableId");
        let gateway = ok(&router, case, "CreateInternetGateway", &[]).await;
        let internet_gateway_id = member(case, &gateway, "internetGatewayId");
        ok(
            &router,
            case,
            "AttachInternetGateway",
            &[
                param("InternetGatewayId", &internet_gateway_id),
                param("VpcId", &vpc_id),
            ],
        )
        .await;
        let egress_only = ok(
            &router,
            case,
            "CreateEgressOnlyInternetGateway",
            &[param("VpcId", &vpc_id)],
        )
        .await;
        let egress_only_gateway_id = member(case, &egress_only, "egressOnlyInternetGatewayId");
        let interface = ok(
            &router,
            case,
            "CreateNetworkInterface",
            &[param("SubnetId", &subnet_id)],
        )
        .await;
        let network_interface_id = member(case, &interface, "networkInterfaceId");
        let launched = ok(
            &router,
            case,
            "RunInstances",
            &[
                param("ImageId", AMI),
                param("MinCount", "1"),
                param("MaxCount", "1"),
                param("SubnetId", &subnet_id),
            ],
        )
        .await;
        let instance_id = member(case, &launched, "instanceId");
        Self {
            router,
            route_table_id,
            ipv6_block,
            internet_gateway_id,
            egress_only_gateway_id,
            network_interface_id,
            instance_id,
        }
    }

    /// The destinations the route table's routes carry, both families, as the describe reports
    /// them — the set a refused route must not have joined.
    async fn routed_destinations(&self, case: &str) -> Vec<String> {
        let body = ok(
            &self.router,
            case,
            "DescribeRouteTables",
            &[param("RouteTableId.1", &self.route_table_id)],
        )
        .await;
        let mut destinations = elements(&body, "destinationCidrBlock");
        destinations.extend(elements(&body, "destinationIpv6CidrBlock"));
        destinations.sort();
        destinations
    }

    /// The first `/64` of the VPC's own IPv6 block: the base address of the block it was given,
    /// under a longer prefix — so a destination strictly inside the VPC's IPv6 space, whatever
    /// block the service minted for it.
    fn ipv6_prefix_inside(&self) -> String {
        let base = self
            .ipv6_block
            .split_once('/')
            .map(|(base, _)| base)
            .unwrap_or(&self.ipv6_block);
        format!("{base}/64")
    }

    /// The parameters naming one destination of either family.
    fn destination(&self, destination: &str) -> Param {
        if destination.contains(':') {
            param("DestinationIpv6CidrBlock", destination)
        } else {
            param("DestinationCidrBlock", destination)
        }
    }
}

/// RULE: a destination inside the VPC's own address space is refused toward every target but a
/// network interface or an instance, in EC2's sentence for that class, and nothing is stored.
#[tokio::test]
async fn a_destination_inside_the_vpcs_own_space_is_refused_toward_any_other_target() {
    let network = Network::create().await;
    let before = network.routed_destinations("before the refused routes").await;
    let ipv6_inside = network.ipv6_prefix_inside();

    // (case, the destination, the target member, the target id)
    let rows: Vec<(&str, String, &str, &String)> = vec![
        (
            "the VPC's own primary block, toward an internet gateway",
            PRIMARY_BLOCK.to_string(),
            "GatewayId",
            &network.internet_gateway_id,
        ),
        (
            "a longer prefix inside that block",
            "10.80.7.0/24".to_string(),
            "GatewayId",
            &network.internet_gateway_id,
        ),
        (
            "one address of that block",
            "10.80.7.9/32".to_string(),
            "GatewayId",
            &network.internet_gateway_id,
        ),
        (
            "a prefix inside the block associated after the create",
            "10.81.3.0/24".to_string(),
            "GatewayId",
            &network.internet_gateway_id,
        ),
        (
            "the second block itself",
            SECOND_BLOCK.to_string(),
            "GatewayId",
            &network.internet_gateway_id,
        ),
        (
            "an IPv6 prefix inside the VPC's own IPv6 block, toward an egress-only gateway",
            ipv6_inside.clone(),
            "EgressOnlyInternetGatewayId",
            &network.egress_only_gateway_id,
        ),
    ];

    for (case, destination, target_member, target_id) in rows {
        let (status, body) = call(
            &network.router,
            REGION,
            "CreateRoute",
            &[
                param("RouteTableId", &network.route_table_id),
                network.destination(&destination),
                param(target_member, target_id),
            ],
        )
        .await;
        assert_eq!(
            status, REFUSED,
            "case {case:?}: expected HTTP {REFUSED}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_PARAMETER_VALUE,
            "case {case:?}: expected the code {INVALID_PARAMETER_VALUE:?}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            shadows_the_vpc_message(&destination),
            "case {case:?}: expected EC2's sentence for a route shadowing the VPC, got {body}"
        );
    }

    let after = network.routed_destinations("after the refused routes").await;
    assert_eq!(
        after, before,
        "the refused routes must have left the table exactly as it was"
    );
}

/// RULE, the other half: a destination inside the VPC's space IS served toward a network
/// interface and toward an instance, and a destination the VPC does not hold — or one wider
/// than a block it holds — is served toward any target.
#[tokio::test]
async fn the_targets_inside_the_vpc_and_the_destinations_outside_it_are_served() {
    let network = Network::create().await;

    // (case, the destination, the target member, the target id)
    let rows: Vec<(&str, String, &str, &String)> = vec![
        (
            "a prefix inside the VPC, toward a network interface",
            "10.80.9.0/24".to_string(),
            "NetworkInterfaceId",
            &network.network_interface_id,
        ),
        (
            "one address of the VPC, toward an instance",
            "10.80.9.9/32".to_string(),
            "InstanceId",
            &network.instance_id,
        ),
        (
            "a prefix of the VPC's second block, toward a network interface",
            "10.81.9.0/24".to_string(),
            "NetworkInterfaceId",
            &network.network_interface_id,
        ),
        (
            "a block the VPC does not hold at all",
            "192.0.2.0/24".to_string(),
            "GatewayId",
            &network.internet_gateway_id,
        ),
        (
            "a block WIDER than one the VPC holds",
            "10.0.0.0/8".to_string(),
            "GatewayId",
            &network.internet_gateway_id,
        ),
        (
            "every address there is",
            "0.0.0.0/0".to_string(),
            "GatewayId",
            &network.internet_gateway_id,
        ),
        (
            "an IPv6 prefix outside the VPC's own, toward an egress-only gateway",
            "2001:db8::/64".to_string(),
            "EgressOnlyInternetGatewayId",
            &network.egress_only_gateway_id,
        ),
    ];

    let mut expected = network.routed_destinations("before the served routes").await;
    for (case, destination, target_member, target_id) in rows {
        let body = ok(
            &network.router,
            case,
            "CreateRoute",
            &[
                param("RouteTableId", &network.route_table_id),
                network.destination(&destination),
                param(target_member, target_id),
            ],
        )
        .await;
        assert_eq!(
            element(&body, "return").as_deref(),
            Some("true"),
            "case {case:?}: expected the create to report success, got {body}"
        );
        expected.push(destination.clone());
        expected.sort();
        let held = network.routed_destinations(case).await;
        assert_eq!(
            held, expected,
            "case {case:?}: expected the stored route to be read back, got {held:?}"
        );
    }
}

/// RULE: `ReplaceRoute` resolves a route's new target by the same rule, so a route of a
/// destination inside the VPC cannot be re-pointed from an interface at a gateway — while a
/// replacement onto the other target the rule admits is served.
#[tokio::test]
async fn a_route_inside_the_vpcs_space_cannot_be_replaced_onto_another_target() {
    let network = Network::create().await;
    let destination = "10.80.12.0/24";
    ok(
        &network.router,
        "the route the replacements act on",
        "CreateRoute",
        &[
            param("RouteTableId", &network.route_table_id),
            param("DestinationCidrBlock", destination),
            param("NetworkInterfaceId", &network.network_interface_id),
        ],
    )
    .await;

    let case = "replaced onto an internet gateway";
    let (status, body) = call(
        &network.router,
        REGION,
        "ReplaceRoute",
        &[
            param("RouteTableId", &network.route_table_id),
            param("DestinationCidrBlock", destination),
            param("GatewayId", &network.internet_gateway_id),
        ],
    )
    .await;
    assert_eq!(
        status, REFUSED,
        "case {case:?}: expected HTTP {REFUSED}, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_PARAMETER_VALUE,
        "case {case:?}: expected the code {INVALID_PARAMETER_VALUE:?}, got {body}"
    );
    assert_eq!(
        error_message(&body),
        shadows_the_vpc_message(destination),
        "case {case:?}: expected EC2's sentence for a route shadowing the VPC, got {body}"
    );

    // The route still points where it did: a refused replacement writes nothing.
    let described = ok(
        &network.router,
        case,
        "DescribeRouteTables",
        &[param("RouteTableId.1", &network.route_table_id)],
    )
    .await;
    assert!(
        described.contains(&network.network_interface_id),
        "case {case:?}: expected the route to still name the interface, got {described}"
    );

    // And onto the OTHER target the rule admits, which is served.
    let case = "replaced onto an instance";
    ok(
        &network.router,
        case,
        "ReplaceRoute",
        &[
            param("RouteTableId", &network.route_table_id),
            param("DestinationCidrBlock", destination),
            param("InstanceId", &network.instance_id),
        ],
    )
    .await;
    let described = ok(
        &network.router,
        case,
        "DescribeRouteTables",
        &[param("RouteTableId.1", &network.route_table_id)],
    )
    .await;
    assert!(
        described.contains(&network.instance_id),
        "case {case:?}: expected the replaced route to name the instance, got {described}"
    );
}
