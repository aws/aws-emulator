// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the endpoint IP-address write path:
//! `AssociateResolverEndpointIpAddress` and
//! `DisassociateResolverEndpointIpAddress`, read back through
//! `GetResolverEndpoint` and `ListResolverEndpointIpAddresses`.
//!
//! The rule under test is that one call adds, or removes, exactly one address
//! in the named endpoint's persisted address set, that the set stays inside the
//! bounds the model puts on the address list an endpoint is created with, and
//! that a refused call writes nothing. Every case goes over the wire the
//! service actually speaks, through the shared [`super::harness`].

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_route53resolver_route53resolver::state::{
    MAX_ENDPOINT_IP_ADDRESSES, MIN_ENDPOINT_IP_ADDRESSES,
};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{
    address_inside_block, call, emulator, error_type, expect_error, ok, parse_time, string_member,
    Emulator,
};

/// How long a case waits for the attach the clock owes before giving up.
///
/// Generous on purpose: the CONDITION is what is waited for, so a loaded host
/// only makes the wait longer and never changes the outcome.
const ATTACH_DEADLINE: Duration = Duration::from_secs(60);

/// How long one look at the stored addresses is apart from the next.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// A create request body with `count` IP addresses, one per subnet named
/// `subnet-<creator>-<index>`.
///
/// The addresses name no `Ip`: "If you specify a subnet ID, Resolver chooses an
/// IP address for you from the available IPs in the specified subnet", so each
/// seeded address is one of its own subnet's, whatever block the account holds
/// that subnet with.
fn create_body(creator: &str, count: usize) -> Value {
    let ip_addresses: Vec<Value> = (0..count)
        .map(|index| json!({ "SubnetId": format!("subnet-{creator}-{index}") }))
        .collect();
    json!({
        "CreatorRequestId": creator,
        "Direction": "OUTBOUND",
        "SecurityGroupIds": ["sg-00000000000000001"],
        "IpAddresses": ip_addresses,
    })
}

/// The `ResolverEndpoint` of an associate/disassociate/create/get response.
fn endpoint(body: &Value) -> &Value {
    body.get("ResolverEndpoint")
        .expect("the response carries a ResolverEndpoint")
}

/// Create an endpoint with `count` addresses and return its `Id`.
///
/// The subnets it is placed in are registered in the account's own Amazon EC2
/// store first: an endpoint's addresses live in subnets of the caller's VPC, and
/// the write path resolves every `SubnetId` against that store.
async fn seed_endpoint(router: &Emulator, creator: &str, count: usize) -> String {
    let body = create_body(creator, count);
    router.hold_subnets(
        (0..count)
            .map(|index| format!("subnet-{creator}-{index}"))
            .collect::<Vec<String>>(),
    );
    let created = ok(router, "CreateResolverEndpoint", body).await;
    string_member(endpoint(&created), "Id")
}

/// Every stored IP address of one endpoint, as `ListResolverEndpointIpAddresses`
/// reports them.
async fn stored_addresses(router: &MultiServiceRouter, endpoint_id: &str) -> Vec<Value> {
    let listed = ok(
        router,
        "ListResolverEndpointIpAddresses",
        json!({ "ResolverEndpointId": endpoint_id }),
    )
    .await;
    listed
        .get("IpAddresses")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// `IpAddressCount` of one endpoint as `GetResolverEndpoint` reports it.
async fn reported_count(router: &MultiServiceRouter, endpoint_id: &str) -> i64 {
    let fetched = ok(
        router,
        "GetResolverEndpoint",
        json!({ "ResolverEndpointId": endpoint_id }),
    )
    .await;
    endpoint(&fetched)
        .get("IpAddressCount")
        .and_then(Value::as_i64)
        .unwrap_or_default()
}

/// One row of the associate table: the subnet the request names the address in,
/// the address of that subnet it asks for (by the host counted into the
/// subnet's own block, `None` to leave the choice to Resolver), and the IPv6
/// address it carries.
#[derive(Debug)]
struct AssociateCase {
    case: &'static str,
    subnet: &'static str,
    host: Option<u8>,
    ipv6: Option<&'static str>,
}

/// An associated address is persisted: the response's `IpAddressCount` counts
/// it, `GetResolverEndpoint` reports the same count and
/// `ListResolverEndpointIpAddresses` reports the new address with an
/// emulator-minted `IpId`, the subnet the request named and the address
/// literals it carried.
///
/// The table spans what the rule generalises over: the address family (IPv4,
/// IPv6, both), an address the request leaves to Resolver to choose, and a
/// subnet the endpoint already holds an address in.
#[tokio::test]
async fn an_associated_ip_address_is_read_back_from_state() {
    let router = emulator();
    let id = seed_endpoint(&router, "assoc", 2).await;

    let cases = [
        AssociateCase {
            case: "IPv4 address in a new subnet",
            subnet: "subnet-assoc-new-a",
            host: Some(10),
            ipv6: None,
        },
        AssociateCase {
            case: "IPv6 address only",
            subnet: "subnet-assoc-new-b",
            host: None,
            ipv6: Some("2001:db8::50"),
        },
        AssociateCase {
            case: "both address families",
            subnet: "subnet-assoc-new-c",
            host: Some(11),
            ipv6: Some("2001:db8::51"),
        },
        AssociateCase {
            case: "subnet only, so Resolver chooses the address",
            subnet: "subnet-assoc-new-d",
            host: None,
            ipv6: None,
        },
        AssociateCase {
            case: "a second address in a subnet the endpoint already uses",
            subnet: "subnet-assoc-0",
            host: Some(11),
            ipv6: None,
        },
    ];

    let mut expected_count = 2;
    for AssociateCase {
        case,
        subnet,
        host,
        ipv6,
    } in &cases
    {
        // The subnet the addition names is one of the account's own, as on a
        // create.
        router.hold_subnets([subnet]);
        // An address the row names is an address of THAT subnet's own block,
        // read off the account's inventory now the subnet is held.
        let mut ip_address = json!({ "SubnetId": subnet });
        if let Some(host) = host {
            ip_address["Ip"] = json!(router.address_in_subnet(subnet, *host));
        }
        if let Some(ipv6) = ipv6 {
            ip_address["Ipv6"] = json!(ipv6);
        }
        let ip_address = ip_address;
        let before: Vec<String> = stored_addresses(&router, &id)
            .await
            .iter()
            .map(|address| string_member(address, "IpId"))
            .collect();

        let associated = ok(
            &router,
            "AssociateResolverEndpointIpAddress",
            json!({ "ResolverEndpointId": id, "IpAddress": ip_address.clone() }),
        )
        .await;
        let reported = endpoint(&associated);
        expected_count += 1;

        assert_eq!(
            reported.get("IpAddressCount").and_then(Value::as_i64),
            Some(expected_count),
            "case {case:?}: the response must count the added address, got {associated}"
        );
        assert_eq!(
            string_member(reported, "Status"),
            "UPDATING",
            "case {case:?}: attaching an address moves the endpoint to UPDATING, got {associated}"
        );
        assert_eq!(
            string_member(reported, "Id"),
            id,
            "case {case:?}: the response must describe the endpoint that was asked for, got {associated}"
        );
        assert_eq!(
            reported_count(&router, &id).await,
            expected_count,
            "case {case:?}: GetResolverEndpoint must report the same count as the write"
        );

        let after = stored_addresses(&router, &id).await;
        assert_eq!(
            after.len(),
            usize::try_from(expected_count).expect("a small count"),
            "case {case:?}: the stored set must hold one more address, got {after:?}"
        );
        let added: Vec<&Value> = after
            .iter()
            .filter(|address| !before.contains(&string_member(address, "IpId")))
            .collect();
        assert_eq!(
            added.len(),
            1,
            "case {case:?}: exactly one address must be new, got {added:?}"
        );
        let added = added[0];

        let ip_id = string_member(added, "IpId");
        assert!(
            ip_id.starts_with("rni-"),
            "case {case:?}: the added address must carry a minted IpId, got {ip_id:?}"
        );
        assert_eq!(
            added.get("SubnetId"),
            ip_address.get("SubnetId"),
            "case {case:?}: the stored address must keep the subnet the request named, got {added}"
        );
        match ip_address.get("Ip") {
            // An addition that names an IPv4 address keeps THAT address.
            Some(named) => assert_eq!(
                added.get("Ip"),
                Some(named),
                "case {case:?}: the stored address must keep the IPv4 address the request carried, got {added}"
            ),
            // "If you specify a subnet ID, Resolver chooses an IP address for
            // you from the available IPs in the specified subnet": an addition
            // that names no address at all is given one out of the subnet's own
            // block.
            None if ip_address.get("Ipv6").is_none() => {
                let subnet_id = string_member(added, "SubnetId");
                let block = router
                    .cidr_block_of_subnet(&subnet_id)
                    .unwrap_or_else(|| panic!("case {case:?}: the account holds {subnet_id:?}"));
                let chosen = string_member(added, "Ip");
                assert!(
                    address_inside_block(&block, &chosen),
                    "case {case:?}: Resolver must choose an address of the subnet's block \
                     {block:?}, got {added}"
                );
            }
            // An addition that describes the address by its IPv6 address has
            // named it, so no IPv4 address is chosen for it.
            None => assert_eq!(
                added.get("Ip"),
                None,
                "case {case:?}: an IPv6-only addition must carry no IPv4 address, got {added}"
            ),
        }
        assert_eq!(
            added.get("Ipv6"),
            ip_address.get("Ipv6"),
            "case {case:?}: the stored address must keep the IPv6 address the request carried, got {added}"
        );
        for member in ["CreationTime", "ModificationTime"] {
            parse_time(case, member, &string_member(added, member));
        }
    }
}

/// The attach the clock owes is observable: an address reports its transient
/// status straight after the associate and `ATTACHED` once the owed move falls
/// due, with the endpoint back in `OPERATIONAL`.
#[tokio::test]
async fn an_associated_address_attaches_once_the_clock_owes_it() {
    let router = emulator();
    let id = seed_endpoint(&router, "assoc-clock", 2).await;
    router.hold_subnets(["subnet-assoc-clock-new"]);
    let added_ip = router.address_in_subnet("subnet-assoc-clock-new", 10);

    let associated = ok(
        &router,
        "AssociateResolverEndpointIpAddress",
        json!({
            "ResolverEndpointId": id,
            "IpAddress": { "SubnetId": "subnet-assoc-clock-new", "Ip": added_ip.clone() },
        }),
    )
    .await;
    assert_eq!(
        string_member(endpoint(&associated), "Status"),
        "UPDATING",
        "the associate response must report the transient status, got {associated}"
    );

    let immediate = stored_addresses(&router, &id).await;
    let added = immediate
        .iter()
        .find(|address| string_member(address, "Ip") == added_ip)
        .expect("the added address is stored");
    assert_eq!(
        string_member(added, "Status"),
        "CREATING",
        "case \"immediately after the associate\": the added address must still be CREATING, got {added}"
    );

    // The attach the clock owes is waited for by LOOKING AGAIN until it has
    // landed, never for a span of the clock, so a loaded or a faster host
    // changes nothing about the outcome.
    let deadline = Instant::now() + ATTACH_DEADLINE;
    let settled = loop {
        let listed = stored_addresses(&router, &id).await;
        if listed
            .iter()
            .all(|address| string_member(address, "Status") == "ATTACHED")
        {
            break listed;
        }
        assert!(
            Instant::now() < deadline,
            "case \"after the owed transition\": every address must reach ATTACHED, got {listed:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    assert_eq!(
        settled.len(),
        3,
        "the endpoint must still hold the two seeded addresses and the added one, got {settled:?}"
    );
    let fetched = ok(
        &router,
        "GetResolverEndpoint",
        json!({ "ResolverEndpointId": id }),
    )
    .await;
    assert_eq!(
        string_member(endpoint(&fetched), "Status"),
        "OPERATIONAL",
        "once the owed transition falls due the endpoint must report OPERATIONAL, got {fetched}"
    );
}

/// One row of the disassociate table: how the request names the address to
/// remove.
#[derive(Debug)]
struct DisassociateCase {
    case: &'static str,
    /// `IpAddress` as the request carries it, `None` when the row names the
    /// address by the `IpId` the emulator minted (filled in at run time).
    ip_address: Option<Value>,
    /// The `Ip` of the address the row must remove.
    removes_ip: String,
}

/// A disassociated address is gone from state: the response's
/// `IpAddressCount`, `GetResolverEndpoint` and
/// `ListResolverEndpointIpAddresses` all stop counting it, and every other
/// address is left alone.
///
/// The table spans the ways `IpAddressUpdate` names one address: by `IpId`, by
/// the IPv4 address, by the IPv6 address, by address and subnet together, and
/// by subnet alone.
#[tokio::test]
async fn a_disassociated_ip_address_is_removed_from_state() {
    let router = emulator();
    let id = seed_endpoint(&router, "disassoc", 2).await;

    // Headroom, so each removal below is well clear of the minimum. Each extra
    // address is one of its own subnet's, read off the account's inventory.
    let mut extra_ips: Vec<String> = Vec::new();
    for (index, ipv6) in [
        (0, Some("2001:db8::60")),
        (1, None),
        (2, None),
        (3, None),
        (4, None),
    ] {
        let subnet = format!("subnet-disassoc-extra-{index}");
        router.hold_subnets([subnet.clone()]);
        let ip = router.address_in_subnet(&subnet, 10);
        let mut address = json!({ "SubnetId": subnet, "Ip": ip.clone() });
        if let Some(ipv6) = ipv6 {
            address["Ipv6"] = json!(ipv6);
        }
        extra_ips.push(ip);
        ok(
            &router,
            "AssociateResolverEndpointIpAddress",
            json!({ "ResolverEndpointId": id, "IpAddress": address }),
        )
        .await;
    }

    let cases = [
        DisassociateCase {
            case: "by the minted IpId",
            ip_address: None,
            removes_ip: extra_ips[1].clone(),
        },
        DisassociateCase {
            case: "by the IPv4 address",
            ip_address: Some(json!({ "Ip": extra_ips[2].clone() })),
            removes_ip: extra_ips[2].clone(),
        },
        DisassociateCase {
            case: "by the IPv6 address",
            ip_address: Some(json!({ "Ipv6": "2001:db8::60" })),
            removes_ip: extra_ips[0].clone(),
        },
        DisassociateCase {
            case: "by address and subnet together",
            ip_address: Some(json!({
                "SubnetId": "subnet-disassoc-extra-3",
                "Ip": extra_ips[3].clone(),
            })),
            removes_ip: extra_ips[3].clone(),
        },
        DisassociateCase {
            case: "by the subnet that holds it",
            ip_address: Some(json!({ "SubnetId": "subnet-disassoc-extra-4" })),
            removes_ip: extra_ips[4].clone(),
        },
    ];

    for DisassociateCase {
        case,
        ip_address,
        removes_ip,
    } in &cases
    {
        let before = stored_addresses(&router, &id).await;
        let doomed = before
            .iter()
            .find(|address| string_member(address, "Ip") == *removes_ip)
            .unwrap_or_else(|| panic!("case {case:?}: the address to remove is stored"));
        let doomed_ip_id = string_member(doomed, "IpId");
        let request = ip_address
            .clone()
            .unwrap_or_else(|| json!({ "IpId": doomed_ip_id.clone() }));

        let removed = ok(
            &router,
            "DisassociateResolverEndpointIpAddress",
            json!({ "ResolverEndpointId": id, "IpAddress": request }),
        )
        .await;
        let expected_count = i64::try_from(before.len() - 1).expect("a small count");
        assert_eq!(
            endpoint(&removed).get("IpAddressCount").and_then(Value::as_i64),
            Some(expected_count),
            "case {case:?}: the response must stop counting the removed address, got {removed}"
        );
        assert_eq!(
            string_member(endpoint(&removed), "Status"),
            "UPDATING",
            "case {case:?}: detaching an address moves the endpoint to UPDATING, got {removed}"
        );
        assert_eq!(
            reported_count(&router, &id).await,
            expected_count,
            "case {case:?}: GetResolverEndpoint must report the same count as the write"
        );

        let after = stored_addresses(&router, &id).await;
        assert!(
            !after
                .iter()
                .any(|address| string_member(address, "IpId") == doomed_ip_id),
            "case {case:?}: the removed address must be gone from state, got {after:?}"
        );
        let kept: Vec<String> = after
            .iter()
            .map(|address| string_member(address, "IpId"))
            .collect();
        let expected_kept: Vec<String> = before
            .iter()
            .map(|address| string_member(address, "IpId"))
            .filter(|ip_id| ip_id != &doomed_ip_id)
            .collect();
        assert_eq!(
            kept, expected_kept,
            "case {case:?}: every other address must be left alone and in order"
        );
    }
}

/// The address set stays inside the bounds the model puts on the address list
/// an endpoint is created with: a removal that would take it below the minimum,
/// and an addition past the maximum, are both refused and write nothing.
#[tokio::test]
async fn the_address_set_stays_within_its_modelled_bounds() {
    let router = emulator();

    // The minimum: an endpoint holding exactly the fewest addresses it could be
    // created with cannot give one up, however the request names it.
    let smallest = seed_endpoint(&router, "bounds-min", MIN_ENDPOINT_IP_ADDRESSES).await;
    let before = stored_addresses(&router, &smallest).await;
    let ip_id = string_member(&before[0], "IpId");
    let stored_ip = string_member(&before[0], "Ip");
    for (case, ip_address) in [
        ("named by IpId", json!({ "IpId": ip_id })),
        ("named by its IPv4 address", json!({ "Ip": stored_ip })),
        (
            "named by its subnet",
            json!({ "SubnetId": "subnet-bounds-min-1" }),
        ),
    ] {
        let (status, parsed) = call(
            &router,
            "DisassociateResolverEndpointIpAddress",
            json!({ "ResolverEndpointId": smallest, "IpAddress": ip_address }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a removal below the minimum must answer HTTP 400, got {status}: {parsed}"
        );
        assert!(
            error_type(&parsed).contains("InvalidRequestException"),
            "case {case:?}: a removal below the minimum must answer InvalidRequestException, got {parsed}"
        );
        // The fault carries its Resolver service error code and states the
        // minimum, which is what tells it apart from the other faults of this
        // operation.
        assert_eq!(
            string_member(&parsed, "Message"),
            format!(
                "[RSLVR-00505] Can only remove IP from resolver endpoints with more than \
                 {MIN_ENDPOINT_IP_ADDRESSES} IP addresses."
            ),
            "case {case:?}: unexpected message, got {parsed}"
        );
    }
    assert_eq!(
        stored_addresses(&router, &smallest).await,
        before,
        "a refused removal must leave every stored address alone"
    );

    // One above the minimum: the removal is served, and the next one is refused
    // — so the bound is on the resulting set and not on the operation.
    let id = seed_endpoint(&router, "bounds-edge", MIN_ENDPOINT_IP_ADDRESSES + 1).await;
    ok(
        &router,
        "DisassociateResolverEndpointIpAddress",
        json!({
            "ResolverEndpointId": id,
            "IpAddress": { "SubnetId": "subnet-bounds-edge-2" },
        }),
    )
    .await;
    assert_eq!(
        reported_count(&router, &id).await,
        i64::try_from(MIN_ENDPOINT_IP_ADDRESSES).expect("a small count"),
        "the served removal must leave the endpoint at the minimum"
    );
    expect_error(
        &router,
        "DisassociateResolverEndpointIpAddress",
        json!({
            "ResolverEndpointId": id,
            "IpAddress": { "SubnetId": "subnet-bounds-edge-1" },
        }),
        "one removal past the minimum",
        "InvalidRequestException",
    )
    .await;

    // The maximum: an endpoint already holding the most addresses it could be
    // created with takes no more.
    let largest = seed_endpoint(&router, "bounds-max", MAX_ENDPOINT_IP_ADDRESSES).await;
    router.hold_subnets(["subnet-bounds-max-new"]);
    let new_ip = router.address_in_subnet("subnet-bounds-max-new", 10);
    let full = stored_addresses(&router, &largest).await;
    expect_error(
        &router,
        "AssociateResolverEndpointIpAddress",
        json!({
            "ResolverEndpointId": largest,
            "IpAddress": { "SubnetId": "subnet-bounds-max-new", "Ip": new_ip.clone() },
        }),
        "one address past the maximum",
        "LimitExceededException",
    )
    .await;
    assert_eq!(
        stored_addresses(&router, &largest).await,
        full,
        "a refused addition must leave every stored address alone"
    );

    // Freeing a slot makes room again, so the cap is on the stored set.
    ok(
        &router,
        "DisassociateResolverEndpointIpAddress",
        json!({
            "ResolverEndpointId": largest,
            "IpAddress": { "SubnetId": "subnet-bounds-max-0" },
        }),
    )
    .await;
    ok(
        &router,
        "AssociateResolverEndpointIpAddress",
        json!({
            "ResolverEndpointId": largest,
            "IpAddress": { "SubnetId": "subnet-bounds-max-new", "Ip": new_ip },
        }),
    )
    .await;
    assert_eq!(
        reported_count(&router, &largest).await,
        i64::try_from(MAX_ENDPOINT_IP_ADDRESSES).expect("a small count"),
        "the endpoint must be back at the maximum"
    );
}

/// Every refused request on this path answers the modelled error for its fault
/// and writes nothing.
#[tokio::test]
async fn a_refused_request_writes_nothing() {
    let router = emulator();
    let id = seed_endpoint(&router, "refusals", 3).await;
    router.hold_subnets(["subnet-refusals-new"]);
    let before = stored_addresses(&router, &id).await;
    let stored_ip_id = string_member(&before[0], "IpId");
    // Addresses the endpoint already holds, with the subnets holding them, and
    // addresses of the new subnet's own block.
    let held_ip = string_member(&before[0], "Ip");
    let second_held_ip = string_member(&before[1], "Ip");
    let second_held_subnet = string_member(&before[1], "SubnetId");
    let new_ip = router.address_in_subnet("subnet-refusals-new", 10);
    let unused_ip = router.address_in_subnet("subnet-refusals-new", 11);

    let cases = [
        (
            "an endpoint id that was never created",
            "AssociateResolverEndpointIpAddress",
            json!({
                "ResolverEndpointId": "rslvr-out-0000000000000000",
                "IpAddress": { "SubnetId": "subnet-refusals-new", "Ip": new_ip.clone() },
            }),
            "ResourceNotFoundException",
        ),
        (
            "an endpoint id that was never created, on the removal",
            "DisassociateResolverEndpointIpAddress",
            json!({
                "ResolverEndpointId": "rslvr-out-0000000000000000",
                "IpAddress": { "Ip": held_ip.clone() },
            }),
            "ResourceNotFoundException",
        ),
        (
            "an IPv4 address the endpoint already holds",
            "AssociateResolverEndpointIpAddress",
            json!({
                "ResolverEndpointId": id,
                "IpAddress": { "SubnetId": second_held_subnet, "Ip": second_held_ip },
            }),
            "ResourceExistsException",
        ),
        (
            "an IpId on the addition, which only a removal may name",
            "AssociateResolverEndpointIpAddress",
            json!({
                "ResolverEndpointId": id,
                "IpAddress": { "IpId": stored_ip_id.clone(), "SubnetId": "subnet-refusals-new" },
            }),
            "InvalidParameterException",
        ),
        (
            "an addition that names no subnet",
            "AssociateResolverEndpointIpAddress",
            json!({ "ResolverEndpointId": id, "IpAddress": { "Ip": unused_ip.clone() } }),
            "InvalidParameterException",
        ),
        (
            "an IpId the endpoint does not hold",
            "DisassociateResolverEndpointIpAddress",
            json!({
                "ResolverEndpointId": id,
                "IpAddress": { "IpId": "rni-0000000000000000" },
            }),
            "ResourceNotFoundException",
        ),
        (
            "an address the endpoint does not hold",
            "DisassociateResolverEndpointIpAddress",
            json!({ "ResolverEndpointId": id, "IpAddress": { "Ip": unused_ip } }),
            "ResourceNotFoundException",
        ),
        (
            "an address in a subnet the endpoint does not use",
            "DisassociateResolverEndpointIpAddress",
            json!({
                "ResolverEndpointId": id,
                "IpAddress": { "SubnetId": "subnet-refusals-elsewhere", "Ip": held_ip },
            }),
            "ResourceNotFoundException",
        ),
        (
            "a removal that names no address at all",
            "DisassociateResolverEndpointIpAddress",
            json!({ "ResolverEndpointId": id, "IpAddress": {} }),
            "InvalidParameterException",
        ),
    ];

    for (case, operation, body, expected) in cases {
        expect_error(&router, operation, body, case, expected).await;
    }

    assert_eq!(
        stored_addresses(&router, &id).await,
        before,
        "no refused request may change the stored address set"
    );

    // And a well-formed call on the same endpoint is still served, so the
    // refusals above are about the requests and not about the endpoint.
    let (status, parsed) = call(
        &router,
        "AssociateResolverEndpointIpAddress",
        json!({
            "ResolverEndpointId": id,
            "IpAddress": { "SubnetId": "subnet-refusals-new", "Ip": new_ip },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a well-formed addition must still be served, got {status}: {parsed}"
    );
}
