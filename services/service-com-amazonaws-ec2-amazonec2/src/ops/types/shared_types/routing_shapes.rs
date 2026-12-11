// SPDX-License-Identifier: CC0-1.0

//! The shapes of routing: route tables, their associations, the routes in them, the
//! route servers that advertise them, the gateway firewall on a route, and the route
//! tables a local gateway and a transit gateway carry.
//!
//! A part of [`super`], which holds the shapes more than one operation reaches: the
//! parent re-exports everything declared here, so every path that named one of these
//! still resolves. Split off so no file in this crate runs past the project's length
//! limit.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-ec2-amazonec2.json");

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LocalGatewayRoute")]
#[derive(Debug, Clone, Default)]
pub struct LocalGatewayRoute {
    pub destination_cidr_block: Option<String>,
    pub local_gateway_virtual_interface_group_id: Option<String>,
    pub r#type: Option<String>,
    pub state: Option<String>,
    pub local_gateway_route_table_id: Option<String>,
    pub local_gateway_route_table_arn: Option<String>,
    pub owner_id: Option<String>,
    pub subnet_id: Option<String>,
    pub coip_pool_id: Option<String>,
    pub network_interface_id: Option<String>,
    pub destination_prefix_list_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LocalGatewayRouteTable")]
#[derive(Debug, Clone, Default)]
pub struct LocalGatewayRouteTable {
    pub local_gateway_route_table_id: Option<String>,
    pub local_gateway_route_table_arn: Option<String>,
    pub local_gateway_id: Option<String>,
    pub outpost_arn: Option<String>,
    pub owner_id: Option<String>,
    pub state: Option<String>,
    pub tags: Option<Vec<Tag>>,
    pub mode: Option<String>,
    pub state_reason: Option<StateReason>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#StateReason")]
#[derive(Debug, Clone, Default)]
pub struct StateReason {
    pub code: Option<String>,
    pub message: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LocalGatewayRouteTableVirtualInterfaceGroupAssociation")]
#[derive(Debug, Clone, Default)]
pub struct LocalGatewayRouteTableVirtualInterfaceGroupAssociation {
    pub local_gateway_route_table_virtual_interface_group_association_id: Option<String>,
    pub local_gateway_virtual_interface_group_id: Option<String>,
    pub local_gateway_id: Option<String>,
    pub local_gateway_route_table_id: Option<String>,
    pub local_gateway_route_table_arn: Option<String>,
    pub owner_id: Option<String>,
    pub state: Option<String>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LocalGatewayRouteTableVpcAssociation")]
#[derive(Debug, Clone, Default)]
pub struct LocalGatewayRouteTableVpcAssociation {
    pub local_gateway_route_table_vpc_association_id: Option<String>,
    pub local_gateway_route_table_id: Option<String>,
    pub local_gateway_route_table_arn: Option<String>,
    pub local_gateway_id: Option<String>,
    pub vpc_id: Option<String>,
    pub owner_id: Option<String>,
    pub state: Option<String>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LocalGatewayVirtualInterface")]
#[derive(Debug, Clone, Default)]
pub struct LocalGatewayVirtualInterface {
    pub local_gateway_virtual_interface_id: Option<String>,
    pub local_gateway_id: Option<String>,
    pub local_gateway_virtual_interface_group_id: Option<String>,
    pub local_gateway_virtual_interface_arn: Option<String>,
    pub outpost_lag_id: Option<String>,
    pub vlan: Option<i32>,
    pub local_address: Option<String>,
    pub peer_address: Option<String>,
    pub local_bgp_asn: Option<i32>,
    pub peer_bgp_asn: Option<i32>,
    pub peer_bgp_asn_extended: Option<i64>,
    pub owner_id: Option<String>,
    pub tags: Option<Vec<Tag>>,
    pub configuration_state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LocalGatewayVirtualInterfaceGroup")]
#[derive(Debug, Clone, Default)]
pub struct LocalGatewayVirtualInterfaceGroup {
    pub local_gateway_virtual_interface_group_id: Option<String>,
    pub local_gateway_virtual_interface_ids: Option<Vec<String>>,
    pub local_gateway_id: Option<String>,
    pub owner_id: Option<String>,
    pub local_bgp_asn: Option<i32>,
    pub local_bgp_asn_extended: Option<i64>,
    pub local_gateway_virtual_interface_group_arn: Option<String>,
    pub tags: Option<Vec<Tag>>,
    pub configuration_state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RouteServer")]
#[derive(Debug, Clone, Default)]
pub struct RouteServer {
    pub route_server_id: Option<String>,
    pub amazon_side_asn: Option<i64>,
    pub state: Option<String>,
    pub tags: Option<Vec<Tag>>,
    pub persist_routes_state: Option<String>,
    pub persist_routes_duration: Option<i64>,
    pub sns_notifications_enabled: Option<bool>,
    pub sns_topic_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RouteServerEndpoint")]
#[derive(Debug, Clone, Default)]
pub struct RouteServerEndpoint {
    pub route_server_id: Option<String>,
    pub route_server_endpoint_id: Option<String>,
    pub vpc_id: Option<String>,
    pub subnet_id: Option<String>,
    pub eni_id: Option<String>,
    pub eni_address: Option<String>,
    pub state: Option<String>,
    pub failure_reason: Option<String>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RouteServerPeer")]
#[derive(Debug, Clone, Default)]
pub struct RouteServerPeer {
    pub route_server_peer_id: Option<String>,
    pub route_server_endpoint_id: Option<String>,
    pub route_server_id: Option<String>,
    pub vpc_id: Option<String>,
    pub subnet_id: Option<String>,
    pub state: Option<String>,
    pub failure_reason: Option<String>,
    pub endpoint_eni_id: Option<String>,
    pub endpoint_eni_address: Option<String>,
    pub peer_address: Option<String>,
    pub bgp_options: Option<RouteServerBgpOptions>,
    pub bgp_status: Option<RouteServerBgpStatus>,
    pub bfd_status: Option<RouteServerBfdStatus>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RouteServerBgpOptions")]
#[derive(Debug, Clone, Default)]
pub struct RouteServerBgpOptions {
    pub peer_asn: Option<i64>,
    pub peer_liveness_detection: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RouteServerBgpStatus")]
#[derive(Debug, Clone, Default)]
pub struct RouteServerBgpStatus {
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RouteServerBfdStatus")]
#[derive(Debug, Clone, Default)]
pub struct RouteServerBfdStatus {
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RouteTable")]
#[derive(Debug, Clone, Default)]
pub struct RouteTable {
    pub associations: Option<Vec<RouteTableAssociation>>,
    pub propagating_vgws: Option<Vec<PropagatingVgw>>,
    pub route_table_id: Option<String>,
    pub routes: Option<Vec<Route>>,
    pub tags: Option<Vec<Tag>>,
    pub vpc_id: Option<String>,
    pub owner_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RouteTableAssociation")]
#[derive(Debug, Clone, Default)]
pub struct RouteTableAssociation {
    pub main: Option<bool>,
    pub route_table_association_id: Option<String>,
    pub route_table_id: Option<String>,
    pub subnet_id: Option<String>,
    pub gateway_id: Option<String>,
    pub public_ipv4_pool: Option<String>,
    pub association_state: Option<RouteTableAssociationState>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#PropagatingVgw")]
#[derive(Debug, Clone, Default)]
pub struct PropagatingVgw {
    pub gateway_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#Route")]
#[derive(Debug, Clone, Default)]
pub struct Route {
    pub destination_cidr_block: Option<String>,
    pub destination_ipv6_cidr_block: Option<String>,
    pub destination_prefix_list_id: Option<String>,
    pub egress_only_internet_gateway_id: Option<String>,
    pub gateway_id: Option<String>,
    pub instance_id: Option<String>,
    pub instance_owner_id: Option<String>,
    pub nat_gateway_id: Option<String>,
    pub transit_gateway_id: Option<String>,
    pub local_gateway_id: Option<String>,
    pub carrier_gateway_id: Option<String>,
    pub network_interface_id: Option<String>,
    pub origin: Option<String>,
    pub state: Option<String>,
    pub vpc_peering_connection_id: Option<String>,
    pub core_network_arn: Option<String>,
    pub odb_network_arn: Option<String>,
    pub ip_address: Option<String>,
    pub igw_firewall: Option<IgwFirewall>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#IgwFirewall")]
#[derive(Debug, Clone, Default)]
pub struct IgwFirewall {
    pub firewall_arn: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayPrefixListReference")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayPrefixListReference {
    pub transit_gateway_route_table_id: Option<String>,
    pub prefix_list_id: Option<String>,
    pub prefix_list_owner_id: Option<String>,
    pub state: Option<String>,
    pub blackhole: Option<bool>,
    pub transit_gateway_attachment: Option<TransitGatewayPrefixListAttachment>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayPrefixListAttachment")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayPrefixListAttachment {
    pub transit_gateway_attachment_id: Option<String>,
    pub resource_type: Option<String>,
    pub resource_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayRoute")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayRoute {
    pub destination_cidr_block: Option<String>,
    pub prefix_list_id: Option<String>,
    pub transit_gateway_route_table_announcement_id: Option<String>,
    pub transit_gateway_attachments: Option<Vec<TransitGatewayRouteAttachment>>,
    pub r#type: Option<String>,
    pub state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayRouteAttachment")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayRouteAttachment {
    pub resource_id: Option<String>,
    pub transit_gateway_attachment_id: Option<String>,
    pub resource_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayRouteTable")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayRouteTable {
    pub transit_gateway_route_table_id: Option<String>,
    pub transit_gateway_id: Option<String>,
    pub state: Option<String>,
    pub default_association_route_table: Option<bool>,
    pub default_propagation_route_table: Option<bool>,
    pub creation_time: Option<::aws_smithy_types::DateTime>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayRouteTableAnnouncement")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayRouteTableAnnouncement {
    pub transit_gateway_route_table_announcement_id: Option<String>,
    pub transit_gateway_id: Option<String>,
    pub core_network_id: Option<String>,
    pub peer_transit_gateway_id: Option<String>,
    pub peer_core_network_id: Option<String>,
    pub peering_attachment_id: Option<String>,
    pub announcement_direction: Option<String>,
    pub transit_gateway_route_table_id: Option<String>,
    pub state: Option<String>,
    pub creation_time: Option<::aws_smithy_types::DateTime>,
    pub tags: Option<Vec<Tag>>,
}
