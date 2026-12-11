// SPDX-License-Identifier: CC0-1.0

//! Which addresses a Resolver endpoint may answer on: the addresses of the
//! subnet the request names them in.
//!
//! The rules under test:
//!
//! * An address a request asks a Resolver endpoint to answer on has to be one
//!   the subnet the request named it in spans and does not reserve — an endpoint
//!   answers on the address of an elastic network interface IN that subnet, and
//!   AWS reserves five addresses of every IPv4 subnet block (the first four and
//!   the last) and the first four of an IPv6 one (Amazon VPC User Guide, "Subnet
//!   CIDR blocks"). A request naming any other address is refused with the
//!   `InvalidRequestException` the operation models at HTTP 400, under the
//!   Resolver service error code for that fault, with the address and the subnet
//!   id quoted from the request and nothing written. Both the create, which
//!   places an endpoint's addresses, and the single-address addition apply it.
//! * An addition whose `IpAddress` names no subnet at all is refused with the
//!   `InvalidParameterException` the operation models at HTTP 400, under the
//!   service error code for THAT fault, whose sentence is entirely fixed text:
//!   `IpAddressUpdate$SubnetId` is not individually required by the model, so
//!   the service is what refuses a request that leaves it out.
//! * An addition naming an address the endpoint already answers on is refused
//!   with the `ResourceExistsException` the operation models at HTTP 400, under
//!   the service error code for that fault, naming the address in use and the
//!   subnet the request named it in. Every fault of this write path answers HTTP
//!   400, so the bracketed code inside `Message` is what tells them apart.
//!
//! The rows differ along what the rules generalise over: which addresses of a
//! block are refused (each reserved one, the one past each published bound, an
//! address of another subnet, an address of another range entirely), the address
//! family (IPv4 and IPv6 both have a block and a reserved set), and the
//! operation that places the address (the create and the addition).
//!
//! Every case goes over the wire the service actually speaks, through the shared
//! [`super::harness`].

use std::net::{Ipv4Addr, Ipv6Addr};

use serde_json::{json, Value};

use super::harness::{call, emulator, error_type, ok, string_member, Emulator};

/// The IPv6 block the subnets of these cases hold, inside the documentation
/// range RFC 3849 sets aside.
const IPV6_BLOCK: &str = "2001:db8:1234:5678::/64";

/// A block of the same documentation range that no subnet of the account holds.
const OTHER_IPV6_BLOCK: &str = "2001:db8:4321:8765::/64";

/// The `ResolverEndpoint` of a create or associate response.
fn endpoint(body: &Value) -> &Value {
    body.get("ResolverEndpoint")
        .unwrap_or_else(|| panic!("the response carries a ResolverEndpoint, got {body}"))
}

/// The address `offset` places into the block of the subnet `subnet`, counted
/// from the block's own base — including the addresses the subnet reserves,
/// which [`Emulator::address_in_subnet`] will not hand out.
fn address_at(router: &Emulator, subnet: &str, offset: u32) -> String {
    let block = router
        .cidr_block_of_subnet(subnet)
        .unwrap_or_else(|| panic!("the account holds the subnet {subnet:?}"));
    let base = block
        .split_once('/')
        .map(|(base, _)| base)
        .unwrap_or(block.as_str())
        .parse::<Ipv4Addr>()
        .unwrap_or_else(|error| panic!("the block {block:?} is an IPv4 block: {error}"));
    Ipv4Addr::from(u32::from(base) + offset).to_string()
}

/// The IPv6 address `offset` places into `block`, counted from its base.
fn ipv6_address_at(block: &str, offset: u128) -> String {
    let base = block
        .split_once('/')
        .map(|(base, _)| base)
        .unwrap_or(block)
        .parse::<Ipv6Addr>()
        .unwrap_or_else(|error| panic!("the block {block:?} is an IPv6 block: {error}"));
    Ipv6Addr::from(u128::from(base) + offset).to_string()
}

/// The message Resolver answers for an address the named subnet does not span,
/// or reserves: its service error code for that fault, with the address and the
/// subnet id the REQUEST carried quoted inside it.
fn out_of_range_message(address: &str, subnet_id: &str) -> String {
    format!(
        r#"[RSLVR-00405] IPv6 address "{address}" is either not in subnet "{subnet_id}" CIDR range or is reserved."#
    )
}

/// The message Resolver answers for an addition that names no subnet: entirely
/// fixed text under the service error code for that fault.
const SUBNET_ID_EMPTY_MESSAGE: &str = "[RSLVR-00403] Subnet ID cannot be empty.";

/// Create an endpoint over two subnets, each with an address of its own, and
/// answer `(endpoint id, the subnets)`.
async fn seed_endpoint(router: &Emulator, creator: &str) -> (String, Vec<String>) {
    let subnets: Vec<String> = (0..2)
        .map(|index| format!("subnet-{creator}-{index}"))
        .collect();
    router.hold_subnets(&subnets);
    let ip_addresses: Vec<Value> = subnets
        .iter()
        .map(|subnet| json!({ "SubnetId": subnet, "Ip": router.address_in_subnet(subnet, 10) }))
        .collect();
    let created = ok(
        router,
        "CreateResolverEndpoint",
        json!({
            "CreatorRequestId": creator,
            "Direction": "OUTBOUND",
            "SecurityGroupIds": ["sg-00000000000000001"],
            "IpAddresses": ip_addresses,
        }),
    )
    .await;
    (string_member(endpoint(&created), "Id"), subnets)
}

/// Every address of one endpoint, as `ListResolverEndpointIpAddresses` reports
/// them.
async fn stored_addresses(router: &Emulator, endpoint_id: &str) -> Vec<Value> {
    ok(
        router,
        "ListResolverEndpointIpAddresses",
        json!({ "ResolverEndpointId": endpoint_id }),
    )
    .await
    .get("IpAddresses")
    .and_then(Value::as_array)
    .cloned()
    .unwrap_or_else(|| panic!("the listing of {endpoint_id} carries an IpAddresses array"))
}

/// An addition naming an address the subnet does not span, or reserves, is
/// refused with the coded body and writes nothing — for every address of the
/// block the subnet keeps to itself, for the address one past each published
/// bound, and for an address of some other range.
#[tokio::test]
async fn an_added_address_outside_the_named_subnets_range_is_refused() {
    let router = emulator();
    let (id, subnets) = seed_endpoint(&router, "range-add").await;
    router.hold_subnets(["subnet-range-add-new"]);
    let new_subnet = "subnet-range-add-new";
    let before = stored_addresses(&router, &id).await;

    // Each row: the address the addition names, counted into the new subnet's
    // own block where the fault is about that block.
    let rows: Vec<(&str, String)> = vec![
        (
            "the block's own network address, the first AWS reserves",
            address_at(&router, new_subnet, 0),
        ),
        (
            "the second address of the block, which AWS reserves",
            address_at(&router, new_subnet, 1),
        ),
        (
            "the fourth address of the block, the last AWS reserves at the bottom",
            address_at(&router, new_subnet, 3),
        ),
        (
            "the last address of the block, which AWS reserves",
            address_at(&router, new_subnet, 255),
        ),
        (
            "an address of ANOTHER subnet of the same VPC",
            address_at(&router, &subnets[0], 10),
        ),
        (
            "an address of the block just above this subnet's",
            address_at(&router, new_subnet, 256 + 10),
        ),
        (
            "an address of a range no subnet of the account holds",
            "192.0.2.10".to_string(),
        ),
    ];

    for (case, address) in &rows {
        let (status, parsed) = call(
            &router,
            "AssociateResolverEndpointIpAddress",
            json!({
                "ResolverEndpointId": id,
                "IpAddress": { "SubnetId": new_subnet, "Ip": address },
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for {address}, got {status}: {parsed}"
        );
        assert!(
            error_type(&parsed).contains("InvalidRequestException"),
            "case {case:?}: expected InvalidRequestException for {address}, got {parsed}"
        );
        assert_eq!(
            string_member(&parsed, "Message"),
            out_of_range_message(address, new_subnet),
            "case {case:?}: unexpected Message for {address}, got {parsed}"
        );
    }

    assert_eq!(
        stored_addresses(&router, &id).await,
        before,
        "no refused addition may change the stored address set"
    );
}

/// The addresses the subnet DOES span, and does not reserve, are served — the
/// lowest and the highest of them included, so the refusals above are about the
/// addresses and not about the operation.
#[tokio::test]
async fn an_added_address_of_the_named_subnet_is_served() {
    let router = emulator();
    let (id, _subnets) = seed_endpoint(&router, "range-served").await;

    // The window AWS leaves a network interface: four addresses above the
    // block's base, up to the address below the one it reserves at the top.
    for (case, offset) in [
        ("the lowest assignable address of the block", 4u32),
        ("an address in the middle of the block", 128),
        ("the highest assignable address of the block", 254),
    ] {
        let subnet = format!("subnet-range-served-{offset}");
        router.hold_subnets([subnet.clone()]);
        let address = address_at(&router, &subnet, offset);
        let (status, parsed) = call(
            &router,
            "AssociateResolverEndpointIpAddress",
            json!({
                "ResolverEndpointId": id,
                "IpAddress": { "SubnetId": subnet.clone(), "Ip": address.clone() },
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: an address of the subnet must be served, got {status}: {parsed}"
        );
        let listed = stored_addresses(&router, &id).await;
        assert!(
            listed
                .iter()
                .any(|held| string_member(held, "Ip") == address
                    && string_member(held, "SubnetId") == subnet),
            "case {case:?}: the served address {address} must be stored in {subnet}, got {listed:?}"
        );
    }
}

/// The rule holds for the IPv6 family too: the address has to be one of the
/// subnet's own IPv6 block, and not one of the four AWS reserves at its bottom.
#[tokio::test]
async fn an_added_ipv6_address_outside_the_subnets_ipv6_block_is_refused() {
    let router = emulator();
    let (id, _subnets) = seed_endpoint(&router, "range-v6").await;
    let subnet = "subnet-range-v6-new";
    router.hold_subnets([subnet]);
    router.hold_subnet_ipv6_block(subnet, IPV6_BLOCK);
    let before = stored_addresses(&router, &id).await;

    for (case, address) in [
        (
            "the block's own base address, the first AWS reserves",
            ipv6_address_at(IPV6_BLOCK, 0),
        ),
        (
            "the fourth address of the block, the last AWS reserves",
            ipv6_address_at(IPV6_BLOCK, 3),
        ),
        (
            "an address of a block the subnet does not hold",
            ipv6_address_at(OTHER_IPV6_BLOCK, 9),
        ),
    ] {
        let (status, parsed) = call(
            &router,
            "AssociateResolverEndpointIpAddress",
            json!({
                "ResolverEndpointId": id,
                "IpAddress": { "SubnetId": subnet, "Ipv6": address.clone() },
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for {address}, got {status}: {parsed}"
        );
        assert!(
            error_type(&parsed).contains("InvalidRequestException"),
            "case {case:?}: expected InvalidRequestException for {address}, got {parsed}"
        );
        assert_eq!(
            string_member(&parsed, "Message"),
            out_of_range_message(&address, subnet),
            "case {case:?}: unexpected Message for {address}, got {parsed}"
        );
    }
    assert_eq!(
        stored_addresses(&router, &id).await,
        before,
        "no refused addition may change the stored address set"
    );

    // The first address past the reserved window is served.
    let served = ipv6_address_at(IPV6_BLOCK, 4);
    let (status, parsed) = call(
        &router,
        "AssociateResolverEndpointIpAddress",
        json!({
            "ResolverEndpointId": id,
            "IpAddress": { "SubnetId": subnet, "Ipv6": served.clone() },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "an IPv6 address of the subnet's own block must be served, got {status}: {parsed}"
    );
    let listed = stored_addresses(&router, &id).await;
    assert!(
        listed
            .iter()
            .any(|held| string_member(held, "Ipv6") == served),
        "the served IPv6 address {served} must be stored, got {listed:?}"
    );
}

/// `CreateResolverEndpoint` places addresses in the subnets it names, so it
/// applies the same rule: a create naming an address outside one of them is
/// refused with the same coded body and stores no endpoint.
#[tokio::test]
async fn a_create_naming_an_address_outside_its_subnet_is_refused() {
    // Each row: which address of the list is outside its subnet, and by what.
    for (case, bad_at, offset) in [
        ("the first address, the block's own network address", 0usize, 0u32),
        ("the last address, the block's reserved top", 1, 255),
        ("the first address, three above the base", 0, 3),
    ] {
        let router = emulator();
        let subnets: Vec<String> = (0..2)
            .map(|index| format!("subnet-create-range-{index}"))
            .collect();
        router.hold_subnets(&subnets);

        let mut refused_address = String::new();
        let ip_addresses: Vec<Value> = subnets
            .iter()
            .enumerate()
            .map(|(index, subnet)| {
                let ip = if index == bad_at {
                    let bad = address_at(&router, subnet, offset);
                    refused_address = bad.clone();
                    bad
                } else {
                    router.address_in_subnet(subnet, 10)
                };
                json!({ "SubnetId": subnet, "Ip": ip })
            })
            .collect();

        let (status, parsed) = call(
            &router,
            "CreateResolverEndpoint",
            json!({
                "CreatorRequestId": "req-create-range",
                "Direction": "INBOUND",
                "SecurityGroupIds": ["sg-00000000000000001"],
                "IpAddresses": ip_addresses,
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {parsed}"
        );
        assert!(
            error_type(&parsed).contains("InvalidRequestException"),
            "case {case:?}: expected InvalidRequestException, got {parsed}"
        );
        assert_eq!(
            string_member(&parsed, "Message"),
            out_of_range_message(&refused_address, &subnets[bad_at]),
            "case {case:?}: unexpected Message, got {parsed}"
        );

        let listed = ok(&router, "ListResolverEndpoints", json!({})).await;
        assert_eq!(
            listed
                .get("ResolverEndpoints")
                .and_then(Value::as_array)
                .map(Vec::len),
            Some(0),
            "case {case:?}: a refused create must store no endpoint, got {listed}"
        );
    }
}

/// An addition naming an address the endpoint already answers on is refused
/// with the coded sentence for THAT fault, which names the address in use and
/// the subnet the request named it in — a different fault, and a different
/// code, from an address the subnet does not span.
#[tokio::test]
async fn an_added_address_already_in_use_is_refused_with_the_coded_sentence() {
    let router = emulator();
    let (id, _subnets) = seed_endpoint(&router, "in-use").await;
    let held = stored_addresses(&router, &id).await;
    let held_ip = string_member(&held[0], "Ip");
    let held_subnet = string_member(&held[0], "SubnetId");

    // An IPv6 address the endpoint also holds, so the fault is covered for both
    // families.
    let ipv6_subnet = "subnet-in-use-v6";
    router.hold_subnets([ipv6_subnet]);
    router.hold_subnet_ipv6_block(ipv6_subnet, IPV6_BLOCK);
    let held_ipv6 = ipv6_address_at(IPV6_BLOCK, 9);
    ok(
        &router,
        "AssociateResolverEndpointIpAddress",
        json!({
            "ResolverEndpointId": id,
            "IpAddress": { "SubnetId": ipv6_subnet, "Ipv6": held_ipv6.clone() },
        }),
    )
    .await;

    let before = stored_addresses(&router, &id).await;
    for (case, ip_address, address, subnet) in [
        (
            "an IPv4 address the endpoint already answers on",
            json!({ "SubnetId": held_subnet.clone(), "Ip": held_ip.clone() }),
            held_ip.clone(),
            held_subnet.clone(),
        ),
        (
            "an IPv6 address the endpoint already answers on",
            json!({ "SubnetId": ipv6_subnet, "Ipv6": held_ipv6.clone() }),
            held_ipv6.clone(),
            ipv6_subnet.to_string(),
        ),
    ] {
        let (status, parsed) = call(
            &router,
            "AssociateResolverEndpointIpAddress",
            json!({ "ResolverEndpointId": id, "IpAddress": ip_address }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {parsed}"
        );
        assert!(
            error_type(&parsed).contains("ResourceExistsException"),
            "case {case:?}: expected ResourceExistsException, got {parsed}"
        );
        assert_eq!(
            string_member(&parsed, "Message"),
            format!(
                r#"[RSLVR-00407] The IP address "{address}" in subnet "{subnet}" is already in use."#
            ),
            "case {case:?}: unexpected Message, got {parsed}"
        );
    }

    assert_eq!(
        stored_addresses(&router, &id).await,
        before,
        "no refused addition may change the stored address set"
    );
}

/// An addition whose `IpAddress` names no subnet is refused with the coded,
/// entirely fixed sentence for that fault, whatever else the member carries.
#[tokio::test]
async fn an_addition_that_names_no_subnet_is_refused_with_the_coded_sentence() {
    let router = emulator();
    let (id, subnets) = seed_endpoint(&router, "no-subnet").await;
    let before = stored_addresses(&router, &id).await;
    let in_range = router.address_in_subnet(&subnets[0], 20);

    for (case, ip_address) in [
        ("no SubnetId and no address at all", json!({})),
        (
            "an IPv4 address and no SubnetId",
            json!({ "Ip": in_range.clone() }),
        ),
        (
            "an IPv6 address and no SubnetId",
            json!({ "Ipv6": ipv6_address_at(IPV6_BLOCK, 7) }),
        ),
        (
            "a SubnetId of nothing but blank space",
            json!({ "SubnetId": "   ", "Ip": in_range.clone() }),
        ),
    ] {
        let (status, parsed) = call(
            &router,
            "AssociateResolverEndpointIpAddress",
            json!({ "ResolverEndpointId": id, "IpAddress": ip_address }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {parsed}"
        );
        assert!(
            error_type(&parsed).contains("InvalidParameterException"),
            "case {case:?}: expected InvalidParameterException, got {parsed}"
        );
        assert_eq!(
            string_member(&parsed, "Message"),
            SUBNET_ID_EMPTY_MESSAGE,
            "case {case:?}: unexpected Message, got {parsed}"
        );
    }

    assert_eq!(
        stored_addresses(&router, &id).await,
        before,
        "no refused addition may change the stored address set"
    );
}
