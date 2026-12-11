// SPDX-License-Identifier: CC0-1.0

//! The IP addresses a Resolver endpoint answers DNS queries on, as every
//! operation that reports or places one reads them.
//!
//! Two rules live here, so no handler grows its own copy:
//!
//! * what an address reports in `IpAddressResponse$StatusMessage` — "a message
//!   that provides additional information about the status of the request"
//!   (`smithy_query(query="doc",shape="IpAddressResponse",member="StatusMessage")`)
//!   — which is DERIVED from the address's own `IpAddressStatus`, so a
//!   projection cannot report one lifecycle step with another step's sentence;
//! * which addresses a request may place in the subnet it names: an endpoint
//!   answers on an address of an elastic network interface IN that subnet, so
//!   the address has to be one of the subnet's own, and not one the subnet
//!   reserves.

use super::*;

/// The `StatusMessage` an address reports once it stands attached to the
/// endpoint's network interface.
///
/// What the member carries is prose about the step the address stands in, and
/// the step an attached address stands in is the one where it serves queries,
/// so the sentence is fixed text with no part of the request or of the account's
/// inventory in it. It fits `StatusMessage` (length 0..255).
pub const IP_ADDRESS_STATUS_MESSAGE_ATTACHED: &str = "This IP address is operational.";

/// The `StatusMessage` the lifecycle step `status` leaves on one endpoint IP
/// address, or `None` for a step Resolver states nothing for.
///
/// Derived from the status rather than held beside it, exactly as a DNS Firewall
/// resource's sentence is ([`firewall_domain_list_status_message`]): the one
/// step this slice reports a sentence for is the settled one
/// ([`IP_STATUS_ATTACHED`]), reached when the clock owes the attach
/// ([`IpAddressRecord::status_at`]); the transient steps an address passes
/// through on its way there state nothing, so nothing is invented for them.
pub fn endpoint_ip_address_status_message(status: &str) -> Option<String> {
    match status {
        IP_STATUS_ATTACHED => Some(IP_ADDRESS_STATUS_MESSAGE_ATTACHED.to_string()),
        _ => None,
    }
}

/// The Route 53 Resolver service error code reported when the `IpAddress` of a
/// request that adds an address to an endpoint names no subnet to place it in.
///
/// Carried for the same reason as [`RSLVR_CODE_ENDPOINT_NOT_FOUND`]: the HTTP
/// status (400 for every modelled Resolver error) and the exception shape name
/// together still do not say which Resolver fault occurred, and the model states
/// no message text, so this code comes from the recorded responses of the
/// operation that raises it.
pub const RSLVR_CODE_ENDPOINT_IP_SUBNET_ID_EMPTY: &str = "RSLVR-00403";

/// The Route 53 Resolver service error code reported when an address a request
/// asks an endpoint to answer on is not an address of the subnet the request
/// named it in.
///
/// Carried for the same reason as [`RSLVR_CODE_ENDPOINT_IP_SUBNET_ID_EMPTY`].
pub const RSLVR_CODE_ENDPOINT_IP_OUTSIDE_SUBNET_RANGE: &str = "RSLVR-00405";

/// The `InvalidParameterException` an address addition answers when its
/// `IpAddress` names no subnet.
///
/// An added address lives IN a subnet — "If you specify a subnet ID, Resolver
/// chooses an IP address for you from the available IPs in the specified subnet"
/// — and `IpAddressUpdate$SubnetId` is not individually required by the model,
/// so this is the service's own refusal of a request that leaves it out. The
/// sentence is ENTIRELY fixed text under the service error code for the fault
/// ([`RSLVR_CODE_ENDPOINT_IP_SUBNET_ID_EMPTY`]): nothing of the request is
/// echoed, because the member the fault is about is the one that is missing.
pub fn endpoint_ip_subnet_id_empty() -> InvalidParameterException {
    InvalidParameterException {
        message: rslvr_message(
            RSLVR_CODE_ENDPOINT_IP_SUBNET_ID_EMPTY,
            "Subnet ID cannot be empty",
        ),
        field_name: Some("IpAddress.SubnetId".to_string()),
    }
}

/// The `InvalidRequestException` an endpoint write answers for an address that
/// the subnet it was named in does not span, or that the subnet reserves.
///
/// Under the service error code for that fault
/// ([`RSLVR_CODE_ENDPOINT_IP_OUTSIDE_SUBNET_RANGE`]), with exactly two variable
/// parts — the address and the subnet id, both quoted as the request wrote them
/// — and the rest fixed text, as the service words this refusal for an address
/// of either family.
pub fn endpoint_ip_outside_subnet_range(
    address: &str,
    subnet_id: &str,
) -> InvalidRequestException {
    InvalidRequestException {
        message: Some(rslvr_message(
            RSLVR_CODE_ENDPOINT_IP_OUTSIDE_SUBNET_RANGE,
            &format!(
                r#"IPv6 address "{address}" is either not in subnet "{subnet_id}" CIDR range or is reserved"#
            ),
        )),
    }
}

/// The Route 53 Resolver service error code reported when an address a request
/// asks an endpoint to answer on is an address something already holds.
///
/// Carried for the same reason as [`RSLVR_CODE_ENDPOINT_IP_SUBNET_ID_EMPTY`].
pub const RSLVR_CODE_ENDPOINT_IP_IN_USE: &str = "RSLVR-00407";

/// The `ResourceExistsException` `AssociateResolverEndpointIpAddress` answers
/// for an address the endpoint already holds: "The resource that you tried to
/// create already exists."
///
/// Under the service error code for that fault
/// ([`RSLVR_CODE_ENDPOINT_IP_IN_USE`]), with two variable parts — the address
/// that is in use and the subnet the request named it in, quoted as the request
/// wrote them — and the rest fixed text. The endpoint is not named: what the
/// fault is about is the address, which is unique within the VPC the subnet
/// belongs to whichever interface of it holds the address.
pub fn endpoint_ip_address_exists(address: &str, subnet_id: &str) -> ResourceExistsException {
    ResourceExistsException {
        message: Some(rslvr_message(
            RSLVR_CODE_ENDPOINT_IP_IN_USE,
            &format!(r#"The IP address "{address}" in subnet "{subnet_id}" is already in use"#),
        )),
        resource_type: Some(RESOURCE_TYPE_ENDPOINT_IP_ADDRESS.to_string()),
    }
}

/// Whether `address` is one of `block`'s addresses that an elastic network
/// interface of that subnet may hold.
///
/// The question is Amazon EC2's, because the subnet and its blocks are that
/// inventory's records and an endpoint's address IS an address of an interface
/// in them: both families are answered by that service's own accessors
/// ([`ec2::is_assignable_subnet_address`] and
/// [`ec2::is_assignable_subnet_ipv6_address`]), which is what makes an address a
/// caller names and one Resolver chooses out of the same subnet judged the same
/// way — reserved addresses included. A block of the other family spans no
/// address of this one, so a mismatched pair answers `false`.
pub fn address_is_placeable_in_block(block: &str, address: &str) -> bool {
    ec2::is_assignable_subnet_address(block, address)
        || ec2::is_assignable_subnet_ipv6_address(block, address)
}

/// The refusal an endpoint write earns for the addresses it asks to place in
/// the subnet `placement` describes, or `None` when both are addresses that
/// subnet may hold.
///
/// An endpoint answers on the addresses of its interfaces, and an interface of a
/// subnet holds addresses of that subnet's own blocks, so an address outside the
/// block of its family — or inside the part of it the subnet reserves — is one
/// no interface could carry and the write is refused for it
/// ([`endpoint_ip_outside_subnet_range`]). The IPv4 address is judged first,
/// because that is the member a request that names one address writes.
///
/// A block the account's inventory does not state is no range to judge against:
/// a subnet carrying none, and an engine with no Amazon EC2 store at all, leave
/// the address unjudged rather than refusing an address that may well be the
/// subnet's.
pub fn endpoint_address_subnet_range_refusal(
    placement: &SubnetPlacement,
    ip: Option<&str>,
    ipv6: Option<&str>,
) -> Option<InvalidRequestException> {
    let outside = |block: &Option<String>, address: Option<&str>| {
        let address = address?;
        let block = block.as_deref()?;
        (!address_is_placeable_in_block(block, address)).then(|| {
            endpoint_ip_outside_subnet_range(address, &placement.subnet_id)
        })
    };
    outside(&placement.cidr_block, ip).or_else(|| outside(&placement.ipv6_cidr_block, ipv6))
}

/// The IPv6 block the account's Amazon EC2 inventory holds the subnet
/// `subnet_id` with, or `None` when it holds none (and when this engine carries
/// no Amazon EC2 store at all).
///
/// Read through that service's own accessor, as every other fact about a subnet
/// is ([`subnet_placements`]), so one subnet is never described by two services
/// differently. It is what an operation that changes the IPv6 address of an
/// address ALREADY placed judges the new one against: that address's subnet is
/// the stored one, so the request does not name it.
///
/// LOCKING. As [`place_endpoint_address`]: the Amazon EC2 store lock is taken
/// for this one lookup and released before returning, and the caller may hold
/// this service's own store lock, so the order is always this service and then
/// Amazon EC2.
pub fn subnet_ipv6_block<Eng: Send + Sync + 'static>(
    engine: &Eng,
    subnet_id: &str,
) -> Option<String> {
    let state = ec2::service_state(engine)?;
    let store = state.lock();
    store.subnet_ipv6_cidr_block(subnet_id)
}
