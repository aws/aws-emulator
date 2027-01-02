// SPDX-License-Identifier: CC0-1.0

//! The values a Classic load balancer PUBLISHES for a client to resolve, the addresses they
//! resolve to, and whether anything behind it is serving.
//!
//! `CreateAccessPointOutput$DNSName` is "the DNS name of the load balancer" — the value a client
//! is handed and then RESOLVES — and what it stands for is the load balancer's NODES: `Scheme` is
//! the choice between "an Internet-facing load balancer with a DNS name that resolves to public
//! IP addresses" and one "with a DNS name that resolves to private IP addresses". A node is one
//! of the service-managed elastic network interfaces this service places in each subnet the load
//! balancer is attached to ([`super::service_interfaces`]), so the addresses are read off the
//! account's EC2 inventory at the instant the name is resolved — the same records
//! `DescribeNetworkInterfaces` answers with — and never minted here. A load balancer the
//! inventory holds no interface for, one in EC2-Classic or one placed where there was no
//! inventory to put an interface in, is answered at the one address this emulator serves it at
//! ([`super::LoadBalancerEndpoint::dialled_authority`]), which is where its traffic is taken
//! here.
//!
//! A load balancer of this emulator publishes ONE value for a client to resolve
//! ([`published_value`]): the NAME Elastic Load Balancing's own form gives it, which is what the
//! control plane handed the client as `DNSName` ([`super::LoadBalancer::dns_name`],
//! [`super::load_balancer_endpoint`]). The published value is the one a client — a Route 53 alias
//! record set naming this load balancer among them — was HANDED, so it has to resolve to the load
//! balancer it was handed for rather than to the interface a listener of this process bound; it is
//! matched AS IT STANDS, nothing sitting under it. The `host:port` the socket opened beside the
//! name answers at ([`super::LoadBalancerEndpoint::dialled_authority`]) is no name to resolve: it
//! is an address a client of this emulator's own dials directly.
//!
//! Beside the addresses, the register states whether the load balancer is SERVING: "either no
//! Amazon EC2 instances are healthy or the load balancer itself is unhealthy" is what makes such
//! a resource unhealthy for whatever routes to it, so a load balancer is serving exactly while
//! one of its registered instances is `InService` — the verdict this service's own health checks
//! have reached for it ([`super::LoadBalancer::instance_health`]), the one
//! `DescribeInstanceHealth` reports. Nothing is settled here: this is a reading of the verdicts
//! the clock has already made, so asking it changes nothing a later caller sees.
//!
//! The name is answered through the register the owning service records itself in
//! ([`::service_common::published_resource_names`]), which is what the resolvers of this emulator
//! ask — the authoritative name servers of a hosted zone holding an alias to this load balancer
//! among them. The service is recorded when it is mounted ([`register_published_names`]) and
//! every question is answered out of this store and EC2's, so a load balancer that has been
//! attached to another subnet or deleted is answered out of what the two services hold NOW.
//!
//! LOCK ORDER: this service's store is taken first and released before EC2's, exactly as
//! [`super::service_interfaces`] takes them — EC2 never reaches this service, so no cycle exists.

use ::std::net::IpAddr;
use ::std::sync::Arc;

use ::service_com_amazonaws_ec2_amazonec2::state as ec2;
use ::service_common::published_resource_names::{
    PublishedNameAnswer, PublishedResourceNameRegister, PublishedResourceNames, ZoneAuthority,
};

use super::instance_checks::STATE_IN_SERVICE;
use super::ComAmazonawsElasticloadbalancingElasticloadbalancingV7State as ElbState;

/// The key this service's reading is recorded in the register under.
///
/// The register holds ONE reading per key, and the Classic surface shares its signing name with
/// the ELBv2 surface, which records its own load balancers' names there as well
/// (`service_interfaces` of that crate places their interfaces): so this surface records its
/// reading under a key of its own, and a name is answered by whichever of the two publishes it
/// rather than by one surface replacing the other.
const SERVICE_SIGNING_NAME: &str = "elasticloadbalancing-classic";

/// Record this service as the publisher of its load balancers' names on `engine`, so every
/// resolver of this emulator answers them out of this service's own store.
///
/// Called when the service is mounted; mounting it again records the same reading over the same
/// stores. Nothing is recorded on an engine that vends no register, where a published name simply
/// resolves to nothing, as it did before one existed.
pub fn register_published_names<Eng: Send + Sync + 'static>(engine: &Eng) {
    let Some(register) = PublishedResourceNameRegister::of(engine) else {
        return;
    };
    let Some(state) = super::service_state(engine) else {
        return;
    };
    register.registering(
        SERVICE_SIGNING_NAME,
        Arc::new(PublishedClassicLoadBalancerNames {
            state,
            interfaces: ec2::service_state(engine),
        }),
    );
}

/// The names this service publishes, read off the two stores that hold the facts: the load
/// balancers and the account's network interfaces.
struct PublishedClassicLoadBalancerNames {
    /// The ONE shared store the control plane writes, so a name is answered out of the load
    /// balancer a create, a subnet change or a delete has just persisted.
    state: ::engine::ServiceState<ElbState>,
    /// The account's EC2 inventory, where a load balancer's own node interfaces live
    /// ([`super::service_interfaces`]); `None` on an engine that holds none, and then a node's
    /// address is the one address this emulator serves the load balancer at.
    interfaces: Option<::engine::ServiceState<ec2::ComAmazonawsEc2Amazonec2State>>,
}

/// What ONE load balancer's published name comes to: which of its own node interfaces it names,
/// whether their public or their private addresses are what it resolves to, and the address this
/// emulator serves it at for a load balancer the inventory holds no interface for.
struct Asked {
    /// The interfaces this load balancer holds in the account's inventory, its OWN nodes — so an
    /// interface of the account in one of the same subnets, and the node of another load balancer
    /// beside it, is never answered as one of this load balancer's.
    interfaces: Vec<String>,
    /// Whether this load balancer's nodes carry PUBLIC addresses, which is what its scheme
    /// decides ([`super::service_interfaces::carries_public_addresses`]).
    public_nodes: bool,
    /// The `host` of the address this emulator serves the load balancer at, for a load balancer
    /// whose nodes the account's inventory holds no interface for — there is no interface to read
    /// an address off, and the one address it answers at is where its nodes are.
    served_host: Option<IpAddr>,
}

impl PublishedResourceNames for PublishedClassicLoadBalancerNames {
    fn published_name_answer(&self, name: &str) -> Option<PublishedNameAnswer> {
        let asked = normalized(name);
        if asked.is_empty() {
            return None;
        }
        let (published, asked) = self.asked(&asked)?;
        let addresses = self.node_addresses(&asked);
        // A name of this load balancer's that names NO address — one whose nodes the account's
        // inventory holds nothing for, on an emulator serving it at no address of its own — is
        // still a name the zone it sits in decides: it is answered as one that does not exist,
        // with that zone's authority, rather than as an answer carrying no address.
        if addresses.is_empty() {
            return Some(PublishedNameAnswer::Nonexistent(zone_authority(&published)));
        }
        Some(PublishedNameAnswer::Addresses(addresses))
    }

    fn published_name_health(&self, name: &str) -> Option<bool> {
        let asked = normalized(name);
        if asked.is_empty() {
            return None;
        }
        let store = self.state.lock();
        let record = store
            .regions
            .values()
            .flat_map(|region| region.values())
            .find(|record| publishes(record, &asked))?;
        // "Either no Amazon EC2 instances are healthy or the load balancer itself is unhealthy":
        // the load balancer is serving exactly while one of its registered instances is in
        // service, which is the verdict its own health checks have reached — a READING of what
        // the clock already settled, so nothing is moved by asking.
        let serving = record
            .instances
            .iter()
            .any(|instance_id| record.instance_health(instance_id).state == STATE_IN_SERVICE);
        Some(serving)
    }
}

impl PublishedClassicLoadBalancerNames {
    /// The published value `asked` names and what it stands for, or `None` for a value no load
    /// balancer of this service publishes — a name this service decides nothing about.
    fn asked(&self, asked: &str) -> Option<(String, Asked)> {
        let store = self.state.lock();
        for (region, records) in &store.regions {
            for record in records.values() {
                if !publishes(record, asked) {
                    continue;
                }
                return Some((
                    asked.to_string(),
                    Asked {
                        interfaces: record.network_interface_ids.clone(),
                        public_nodes: super::service_interfaces::carries_public_addresses(record),
                        served_host: served_host(&store, region, &record.name),
                    },
                ));
            }
        }
        None
    }

    /// The addresses the nodes of `asked` answer at: the public address of each node for a load
    /// balancer whose scheme gives its nodes one, and the private address of each otherwise, read
    /// off the account's own inventory.
    ///
    /// A load balancer the inventory holds no interface for — one placed where there was no
    /// inventory to put one in, or one in EC2-Classic — is answered at the one address this
    /// emulator serves it at, which is where its nodes are reached here.
    fn node_addresses(&self, asked: &Asked) -> Vec<IpAddr> {
        let mut addresses: Vec<IpAddr> = Vec::new();
        if let Some(state) = &self.interfaces {
            let store = state.lock();
            for network_interface_id in &asked.interfaces {
                let Some(interface) = store.network_interfaces.get(network_interface_id) else {
                    continue;
                };
                let held = match asked.public_nodes {
                    true => interface
                        .association
                        .as_ref()
                        .and_then(|association| association.public_ip.clone()),
                    false => interface.private_ip_address.clone(),
                };
                for address in held.into_iter().filter_map(|held| held.parse::<IpAddr>().ok()) {
                    if !addresses.contains(&address) {
                        addresses.push(address);
                    }
                }
            }
        }
        if addresses.is_empty() {
            addresses.extend(asked.served_host);
        }
        // IPv4 first, as a resolver that prefers it answers.
        addresses.sort_by_key(|address| (address.is_ipv6(), address.to_string()));
        addresses
    }
}

/// The address this emulator SERVES the load balancer `(region, name)` at, for one whose nodes
/// the account's inventory holds no interface for.
///
/// The socket opened for the load balancer is recorded beside its published name
/// ([`super::LoadBalancerEndpoint::dialled_authority`]); the port that value carries belongs to
/// the socket and not to a node, so what a node answers at is the HOST of it.
fn served_host(store: &ElbState, region: &str, name: &str) -> Option<IpAddr> {
    let endpoint = store.endpoints.get(&(region.to_string(), name.to_string()))?;
    let authority = endpoint.dialled_authority()?;
    ::service_common::data_plane_addressing::host_only(authority)
        .parse::<IpAddr>()
        .ok()
}

/// `name` as it is compared: without the trailing dot that spells the root explicitly, and
/// case-folded, because a name is compared without regard to case (RFC 4343).
fn normalized(name: &str) -> String {
    name.trim().trim_end_matches('.').to_ascii_lowercase()
}

/// The value ONE load balancer publishes for a client to resolve it by, in the form a value is
/// compared in ([`normalized`]) and empty for a load balancer that publishes none.
///
/// A client of this emulator is handed ONE value for one load balancer and it NAMES it: the name
/// Elastic Load Balancing's own form gives it, which the control plane published as its
/// `DNSName` ([`super::LoadBalancer::dns_name`]) — "the DNS name of the load balancer", the one
/// value a Classic client is handed. So a client that resolves what it was given is answered the
/// addresses of the load balancer it was given it for.
fn published_value(record: &super::LoadBalancer) -> String {
    normalized(&record.dns_name)
}

/// Whether `asked` is the value `record` publishes ([`published_value`]), which is what
/// makes it a value this service answers for at all.
fn publishes(record: &super::LoadBalancer, asked: &str) -> bool {
    let published = published_value(record);
    !published.is_empty() && published == asked
}

/// The AUTHORITY the zone a load balancer's name sits in states for a name it publishes nothing
/// under: that zone's own `SOA`, which a negative answer carries so a resolver can cache the
/// absence (RFC 2308 §3).
///
/// The ZONE is the published name without its first label — that label names the load balancer
/// itself, and the rest is the zone its name sits in. A published value carries the port of the
/// socket this emulator serves the load balancer at, which is no part of any zone, so the zone is
/// read off the HOST of it; a published value whose host is an ADDRESS of this machine names no
/// zone to take a label off at all, and the zone reserved for the interface the core binds its
/// listeners on is the one the names under it sit in. The `SOA` names where the authority really
/// is: this machine's own name, the zone being answered by the resolvers of this emulator, which
/// run here — read through the tree's one reading of what the `SOA` of a zone Amazon Web Services
/// operates carries.
fn zone_authority(published: &str) -> ZoneAuthority {
    let host = ::service_common::data_plane_addressing::host_only(published);
    let zone = match host.parse::<IpAddr>().is_ok() {
        true => ::service_common::data_plane_addressing::LOOPBACK_ZONE.to_string(),
        false => host
            .split_once('.')
            .map_or(host, |(_label, zone)| zone)
            .to_string(),
    };
    ZoneAuthority {
        start_of_authority: format!(
            "{}. {}",
            ::service_common::data_plane_addressing::LOOPBACK_ZONE,
            ::service_common::dns_record_wire::ZONE_SOA_RDATA_TAIL
        ),
        zone,
        ttl: ::service_common::dns_record_wire::ZONE_SOA_TTL,
    }
}
