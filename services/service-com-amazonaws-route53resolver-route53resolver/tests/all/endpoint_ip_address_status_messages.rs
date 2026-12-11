// SPDX-License-Identifier: CC0-1.0

//! The sentence every IP address of a Resolver endpoint states about the step
//! it stands in.
//!
//! The rule under test: each `IpAddressResponse` a Resolver endpoint's address
//! listing reports carries, in `StatusMessage`, the sentence Resolver states for
//! that address's OWN `IpAddressStatus` — "a message that provides additional
//! information about the status of the request"
//! (`smithy_query(query="doc",shape="IpAddressResponse",member="StatusMessage")`,
//! length 0..255) — so an attached address reports that it is operational and an
//! address still on its way to being attached states nothing. The sentence is
//! derived from the status the very same record reports, so the two can never
//! disagree, and it is fixed text: nothing of the request, the subnet or the
//! address is quoted inside it.
//!
//! The rows differ along what the rule generalises over: the direction of the
//! endpoint (all three the model's `ResolverEndpointDirection` declares), the
//! address family of the addresses it holds, how many addresses it holds, and
//! how an address came to be held (placed by the create, or added afterwards by
//! `AssociateResolverEndpointIpAddress`).
//!
//! Every case goes over the wire the service actually speaks, through the shared
//! [`super::harness`].

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::harness::{ok, string_member, Emulator};

/// The sentence an ATTACHED address states, as AWS words it.
const OPERATIONAL: &str = "This IP address is operational.";

/// `StatusMessage`'s modelled maximum length, from the member's `length` trait
/// (0..255) on `IpAddressResponse$StatusMessage`.
const STATUS_MESSAGE_MAX: usize = 255;

/// The `IpAddressStatus` an address reports once it is attached to the interface
/// that carries it, from the model's enum
/// (`smithy_query(query="shape",shape="IpAddressStatus")`).
const ATTACHED: &str = "ATTACHED";

/// How long a row waits for the attach the clock owes before giving up.
///
/// Generous on purpose: the CONDITION is what is waited for, so a loaded host
/// only makes the wait longer and never changes the outcome.
const ATTACH_DEADLINE: Duration = Duration::from_secs(60);

/// How long one look at the listing is apart from the next.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// One row of the table: the endpoint to create, and the address to add to it
/// afterwards.
#[derive(Debug)]
struct Case {
    case: &'static str,
    direction: &'static str,
    /// How many addresses the create places, each in a subnet of its own.
    placed: usize,
    /// Whether the create NAMES each address or leaves the choice to Resolver.
    names_addresses: bool,
    /// The IPv6 address each placed address carries, if any, as a prefix the
    /// row counts from.
    ipv6_prefix: Option<&'static str>,
    /// Whether the row adds one more address with
    /// `AssociateResolverEndpointIpAddress` before reading the listing.
    adds_one: bool,
}

/// Every address of one endpoint, as `ListResolverEndpointIpAddresses` reports
/// them.
async fn listed(router: &Emulator, endpoint_id: &str) -> Vec<Value> {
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

/// The sentence an address of `status` must state, as the rule gives it: the
/// operational one for an attached address, and nothing for any other step.
fn expected_message(status: &str) -> Option<&'static str> {
    (status == ATTACHED).then_some(OPERATIONAL)
}

/// Assert the pairing on every listed address: the sentence it states is the one
/// its own status gives it, whatever step the addresses stand in when the
/// listing is taken.
fn assert_pairing(case: &str, addresses: &[Value]) {
    assert!(
        !addresses.is_empty(),
        "case {case:?}: the endpoint must report the addresses it holds"
    );
    for (index, address) in addresses.iter().enumerate() {
        let status = string_member(address, "Status");
        let reported = address.get("StatusMessage").and_then(Value::as_str);
        assert_eq!(
            reported,
            expected_message(&status),
            "case {case:?}: address {index} reports status {status:?}, so its StatusMessage must \
             be {:?}, got {address}",
            expected_message(&status)
        );
        if let Some(reported) = reported {
            assert!(
                reported.len() <= STATUS_MESSAGE_MAX,
                "case {case:?}: address {index}: StatusMessage must satisfy its modelled length \
                 0..{STATUS_MESSAGE_MAX}, got {reported:?}"
            );
            for member in ["IpId", "SubnetId", "Ip", "Ipv6"] {
                if let Some(value) = address.get(member).and_then(Value::as_str) {
                    assert!(
                        !reported.contains(value),
                        "case {case:?}: address {index}: StatusMessage must not quote {member} \
                         ({value:?}), got {reported:?}"
                    );
                }
            }
        }
    }
}

/// Look at the listing again until every address reports [`ATTACHED`], and
/// answer that listing.
///
/// The pairing is asserted on EVERY look, so the transient step each address
/// passes through is covered by the same rule as the settled one.
async fn attached_addresses(router: &Emulator, case: &str, endpoint_id: &str) -> Vec<Value> {
    let deadline = Instant::now() + ATTACH_DEADLINE;
    loop {
        let addresses = listed(router, endpoint_id).await;
        assert_pairing(case, &addresses);
        if addresses
            .iter()
            .all(|address| string_member(address, "Status") == ATTACHED)
        {
            return addresses;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: every address of {endpoint_id} must reach {ATTACHED}, got {addresses:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every address an endpoint reports states the sentence its own step gives it:
/// an attached address reports that it is operational, and an address still
/// being attached states nothing at all.
#[tokio::test]
async fn every_listed_address_states_the_sentence_of_its_own_step() {
    let cases = [
        Case {
            case: "an inbound endpoint, two addresses Resolver chose",
            direction: "INBOUND",
            placed: 2,
            names_addresses: false,
            ipv6_prefix: None,
            adds_one: false,
        },
        Case {
            case: "an outbound endpoint, two addresses the request named",
            direction: "OUTBOUND",
            placed: 2,
            names_addresses: true,
            ipv6_prefix: None,
            adds_one: false,
        },
        Case {
            case: "an inbound endpoint whose addresses carry both families",
            direction: "INBOUND",
            placed: 2,
            names_addresses: true,
            ipv6_prefix: Some("2001:db8:7::"),
            adds_one: false,
        },
        Case {
            case: "an inbound delegation endpoint with five addresses",
            direction: "INBOUND_DELEGATION",
            placed: 5,
            names_addresses: true,
            ipv6_prefix: None,
            adds_one: false,
        },
        Case {
            case: "an inbound endpoint with a third address added afterwards",
            direction: "INBOUND",
            placed: 2,
            names_addresses: true,
            ipv6_prefix: None,
            adds_one: true,
        },
        Case {
            case: "an outbound endpoint with a chosen address added afterwards",
            direction: "OUTBOUND",
            placed: 2,
            names_addresses: false,
            ipv6_prefix: None,
            adds_one: true,
        },
    ];

    for (row, case) in cases.iter().enumerate() {
        // Each row gets its own emulator, so the listing holds exactly this
        // row's addresses.
        let router = super::harness::emulator();
        let subnets: Vec<String> = (0..case.placed)
            .map(|index| format!("subnet-msg-{row}-{index}"))
            .collect();
        router.hold_subnets(&subnets);

        let ip_addresses: Vec<Value> = subnets
            .iter()
            .enumerate()
            .map(|(index, subnet)| {
                let mut address = json!({ "SubnetId": subnet });
                if case.names_addresses {
                    address["Ip"] = json!(router.address_in_subnet(subnet, 10));
                }
                if let Some(prefix) = case.ipv6_prefix {
                    address["Ipv6"] = json!(format!("{prefix}{}", index + 1));
                }
                address
            })
            .collect();

        let created = ok(
            &router,
            "CreateResolverEndpoint",
            json!({
                "CreatorRequestId": format!("req-msg-{row}"),
                "Direction": case.direction,
                "SecurityGroupIds": ["sg-00000000000000001"],
                "IpAddresses": ip_addresses,
            }),
        )
        .await;
        let endpoint_id = string_member(
            created
                .get("ResolverEndpoint")
                .unwrap_or_else(|| panic!("case {:?}: the create answers an endpoint", case.case)),
            "Id",
        );

        // The first look, taken straight after the create, and every look after
        // it: the sentence is the one the status reports beside it.
        assert_pairing(case.case, &listed(&router, &endpoint_id).await);

        if case.adds_one {
            let added_subnet = format!("subnet-msg-{row}-added");
            router.hold_subnets([added_subnet.clone()]);
            let mut address = json!({ "SubnetId": added_subnet.clone() });
            if case.names_addresses {
                address["Ip"] = json!(router.address_in_subnet(&added_subnet, 20));
            }
            ok(
                &router,
                "AssociateResolverEndpointIpAddress",
                json!({ "ResolverEndpointId": endpoint_id, "IpAddress": address }),
            )
            .await;
            assert_pairing(case.case, &listed(&router, &endpoint_id).await);
        }

        let settled = attached_addresses(&router, case.case, &endpoint_id).await;
        let expected = case.placed + usize::from(case.adds_one);
        assert_eq!(
            settled.len(),
            expected,
            "case {:?}: the endpoint must report every address it holds, got {settled:?}",
            case.case
        );
        for (index, address) in settled.iter().enumerate() {
            assert_eq!(
                address.get("StatusMessage").and_then(Value::as_str),
                Some(OPERATIONAL),
                "case {:?}: attached address {index} must report the operational sentence, \
                 got {address}",
                case.case
            );
        }
    }
}
