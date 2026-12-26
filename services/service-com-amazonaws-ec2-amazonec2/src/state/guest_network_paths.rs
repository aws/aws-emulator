// SPDX-License-Identifier: CC0-1.0

//! Whether a program inside one instance's guest can OPEN A CONNECTION to an address of the
//! account's own network, and what decides it.
//!
//! # Why a guest needs this
//!
//! "Can this machine reach that one on that port" is the question every program that probes a
//! deployment asks, and the answer is never a property of one machine: it is what the network
//! BETWEEN them does with the packets. Three things decide it, and a client can observe the
//! decision only from inside the machine that made the attempt:
//!
//! * the security groups on the two interfaces — the one the packet leaves and the one it
//!   arrives at — which this crate decides in one place
//!   ([`super::security_group_admission`]), and which TRACK the connection: a group admits the
//!   reply to a request it let through whatever its own rules for the other direction say;
//! * the NETWORK ACLS of the two subnets, which this crate decides in one place
//!   ([`super::network_acl_admission`]) and which do NOT track it: an ACL is read once per
//!   direction per subnet boundary, so the reply to an admitted request is dropped where the
//!   entries carrying it back do not admit it;
//! * the FIREWALL ENDPOINT the route to that address names, where the VPC's route tables send
//!   the traffic through one: "you use this to identify the firewall endpoint in the VPC route
//!   tables, when you redirect traffic to it"
//!   (`com.amazonaws.networkfirewall#Attachment$EndpointId`), so a packet that follows such a
//!   route crosses the firewall and what the firewall's own policy says about it decides
//!   whether it goes on. That decision belongs to the service that owns firewalls and is read
//!   out of the shared register of endpoint verdicts
//!   ([`::service_common::firewall_endpoint_packets`]) — this crate holds no copy of anybody's
//!   rules;
//! * the ROUTES the two subnets hold for each other's address: a packet goes only where a route
//!   of its own subnet sends it, and the answer comes back only where the other side's subnet
//!   has one too, so a path across a peering nobody has accepted, one missing the return route
//!   and one whose VPCs' address space overlaps all carry nothing;
//! * and what is LISTENING at the address: a connection to a port no server of that machine is
//!   listening on is refused by the machine itself ([`super::guest_services`]), which is a
//!   different answer from a packet nothing carried.
//!
//! The three are independent, and a program that cannot tell them apart cannot tell a firewall
//! that is filtering from one that is inert — which is exactly what a probe of a firewall
//! deployment is written to find out.
//!
//! # What is real here
//!
//! Every answer comes off this store: the instance the address belongs to, the ports its own
//! guest is listening on, the security groups the two launches named, the route the subnet's
//! own route table holds for the address, and the firewall verdict the owning service computes
//! over ITS records. Nothing opens a socket, resolves a name or reaches the host, and no
//! address outside this account's own network is reachable at all — a connection to one is a
//! connection this emulator carries nothing for.
//!
//! The view a program is given ([`GuestNetworkView`]) is read out of the store BEFORE that
//! program runs, for the same reason the machine's devices are ([`super::guest_console`]): the
//! program is performed with the store's own guard held, so what it may ask about has to be in
//! hand already. It holds the instances that are up, the groups on their interfaces and the
//! endpoints on the path between them — bounded by what the store holds — and nothing it
//! answers is invented: an address no instance of the account has resolves to nothing.
//!
//! LOCK ORDER: the firewall verdict is asked through the register, which takes the OWNING
//! service's store. This crate's own store guard is held while a guest's program runs, so the
//! order is always this store and then the firewall service's — never the other way round,
//! which is why the firewall service asks about this crate's resources with no guard of its own
//! held.

use ::std::collections::BTreeMap;
use ::std::sync::{Arc, Mutex};

use ::service_common::firewall_endpoint_packets::{
    EndpointPacketFilters, InspectedHttpRequest, InspectedPacket, PacketVerdict,
};
use ::service_common::posix_shell_volume::StreamSink;

use super::guest_services::{GuestHttpResponse, GuestServer, served_by};
use super::network_acl_admission::network_acl_admits;
use super::security_group_admission::{
    group_admits_ingress, group_admits_outbound, PrefixListSources,
};
use super::{ComAmazonawsEc2Amazonec2State, InstanceStateName};
use crate::ops::types::{NetworkAclEntry, SecurityGroup};

/// The protocol a connection a program opens carries, as a rule names it.
pub const CONNECTION_PROTOCOL: &str = "tcp";

/// The protocol an ECHO carries, as a rule names it: `ping` sends an ICMP echo request, so a
/// group has to name that protocol for one to be admitted at all.
pub const ECHO_PROTOCOL: &str = "icmp";

/// The ICMP TYPE of an echo request, which is what a rule on that protocol states where a port
/// range stands: "for the ICMP ... protocols, you must also specify the ICMP/ICMPv6 type and
/// code" (`AuthorizeSecurityGroupIngressRequest$FromPort` carries the type), and an echo request
/// is type 8.
pub const ECHO_REQUEST_TYPE: u16 = 8;

/// The address of the VPC ROUTER inside a subnet, which is the hop an ICMP error about a packet
/// too large for the next link comes FROM: "AWS reserves five IP addresses in each subnet CIDR
/// block" and the second of them — the first address after the network address — is "reserved by
/// AWS for the VPC router" (Amazon VPC User Guide, "Subnet CIDR blocks").
///
/// `None` for a block this emulator cannot read as an IPv4 CIDR, which names no router.
#[must_use]
pub fn vpc_router_address(cidr_block: &str) -> Option<String> {
    let (address, prefix) = cidr_block.trim().split_once('/')?;
    let prefix: u32 = prefix.parse().ok()?;
    if prefix > 32 {
        return None;
    }
    let address: ::std::net::Ipv4Addr = address.parse().ok()?;
    // The NETWORK address of the block, whatever host bits the block was written with, and the
    // address after it.
    let mask = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix) };
    let network = u32::from(address) & mask;
    Some(::std::net::Ipv4Addr::from(network.saturating_add(1)).to_string())
}

/// ONE route of the sending subnet's own table, as the path to an address beyond this account's
/// network is read off it: the range it matches, the MTU of the link its target names
/// ([`ComAmazonawsEc2Amazonec2State::route_link_mtu`]), and whether that target can carry a
/// PRIVATE address at all.
///
/// Both facts are the STORE's: which class a target belongs to is decided where every other
/// reader of a route decides it, and what is done here is the prefix match alone — "when
/// determining how to route traffic, we use the route with the most specific match"
/// (`CreateRoute`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct RoutedPrefix {
    /// The range the route matches, as the table holds it.
    destination: String,
    /// The MTU of the link its target names.
    link_mtu: u32,
    /// Whether its target reaches a network of this account: an internet-facing one carries
    /// nothing to an address outside the internet's own routable space.
    carries_private_addresses: bool,
}

/// What one ECHO a program of a guest sent came to: whether anything answered it, the address it
/// was sent to, the MTU of the path it crossed and the hop that would report a packet too large
/// for the next link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestEchoPath {
    /// Whether the machine at that address answered.
    pub answer: GuestEcho,
    /// The address the echo was sent to, which is the one a name resolved to.
    pub address: String,
    /// The MTU of the path to it ([`super::guest_path_mtu`]), and `None` where nothing carries a
    /// packet there at all.
    pub path_mtu: Option<u32>,
    /// The VPC router of the sending subnet ([`vpc_router_address`]), which is the hop an ICMP
    /// "fragmentation needed" error comes from — `None` for a machine whose own subnet this
    /// store holds no address range of.
    pub router: Option<String>,
}

/// What an echo came to, as the program that sent it reads the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestEcho {
    /// The machine at that address answered it.
    Replied,
    /// Something between the two dropped it — no route carries it, or no security group of
    /// either interface admits the protocol — so nothing came back.
    Dropped,
    /// Nothing of this account's own network has that address.
    Unreachable,
}

/// The port a connection comes FROM, as the one offered to a firewall's criteria states it: a
/// client's own port is one the kernel picks out of the ephemeral range, and nothing of this
/// emulator's state decides which. It is in that range ([`EPHEMERAL_PORT_RANGE`], and the IANA
/// dynamic range starts at 49152), so a rule naming a SOURCE port range matches a connection
/// the way it matches a client's.
pub(super) const EPHEMERAL_SOURCE_PORT: u16 = 49_152;

/// The path the kernel publishes the EPHEMERAL PORT RANGE at: "`ip_local_port_range` …
/// contains two numbers defining the minimum and maximum of the range of port numbers used by
/// TCP and UDP to choose the local port" (`ip(7)`), written as two numbers separated by a tab.
///
/// It is where a program inside the guest reads which ports the connections it OPENS come
/// from, which is what a client has to know to write the rules that admit its own return
/// traffic — the ports a stateless network ACL has to admit inbound for a connection the
/// machine made outbound.
pub const GUEST_EPHEMERAL_PORT_RANGE_PATH: &str = "/proc/sys/net/ipv4/ip_local_port_range";

/// The range those ports are picked from, as the kernel of these images is configured: the
/// Linux default of `32768 60999`, which is what an Amazon Linux guest publishes at
/// [`GUEST_EPHEMERAL_PORT_RANGE_PATH`].
///
/// The port this emulator reports a guest's own connections coming from
/// ([`EPHEMERAL_SOURCE_PORT`]) is inside it, so the range a program reads and the port the
/// account's own flow records carry cannot disagree.
pub const EPHEMERAL_PORT_RANGE: (u16, u16) = (32_768, 60_999);

/// What the kernel publishes about its own NETWORKING to a guest, as `(path, contents)`.
///
/// The parameters under `/proc/sys/net` are the kernel's own configuration rather than
/// anything of one instance, so every guest of this emulator publishes the same ones: the
/// ephemeral port range its connections come from ([`GUEST_EPHEMERAL_PORT_RANGE_PATH`]). They
/// are published by the service that owns the machine ([`super::guest_console::guest_volume`]
/// seals them) and are readable by a program of the guest, never writable by it.
#[must_use]
pub fn published_network_sysctl_files() -> Vec<(String, String)> {
    let (low, high) = EPHEMERAL_PORT_RANGE;
    vec![(
        GUEST_EPHEMERAL_PORT_RANGE_PATH.to_string(),
        format!("{low}\t{high}\n"),
    )]
}

/// How many connection attempts of ONE program are kept for the store to account.
///
/// A bound on what one run may leave behind, the way every other guest bound is: a program
/// opening connections without end carries the first [`MAX_RECORDED_ATTEMPTS`] of them into the
/// store's own capture ([`super::flow_log_capture`]) and nothing more.
const MAX_RECORDED_ATTEMPTS: usize = 256;

/// How many requests ANOTHER machine's servers logged for one program are kept for the store to
/// write into those machines' own logs.
///
/// The same bound, for the same reason: a program fetching without end has the first
/// [`MAX_RECORDED_REQUEST_LOGS`] of what it asked for logged on the machines that answered, and
/// nothing more.
const MAX_RECORDED_REQUEST_LOGS: usize = MAX_RECORDED_ATTEMPTS;

/// What one attempt to open a connection from inside a guest came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestConnection {
    /// The connection was made: something at that address is listening on that port and
    /// everything between the two admitted the packets.
    Opened,
    /// The address is there and nothing is listening on that port, so the machine itself
    /// refused the connection.
    Refused,
    /// Something between the two dropped the packets — a security group that admits none of
    /// them, or a firewall endpoint on the route whose policy blocks them — so nothing came
    /// back at all.
    Dropped,
    /// Nothing of this account's own network has that address, so this emulator carries no
    /// packet to it.
    Unreachable,
}

impl GuestConnection {
    /// Whether the connection was made, which is what a probe branches on.
    #[must_use]
    pub fn is_opened(self) -> bool {
        self == Self::Opened
    }
}

/// One machine of the account as a connection from another one reaches it.
#[derive(Debug, Clone)]
struct ReachableHost {
    /// The instance whose machine it is, which is whose own storage a line its server logged
    /// goes into ([`GuestRequestLogged`]).
    instance_id: String,
    /// The VPC its interfaces sit in — the network that HOLDS its private addresses, so a
    /// program of another machine of that same network reaches it at one of them
    /// ([`GuestNetworkView::reached`]).
    vpc_id: String,
    /// The interface a packet arriving at it crosses when the address it was sent to names no
    /// interface of its own — the machine's PRIMARY one, and `None` for a machine this store
    /// holds no attached interface of.
    ///
    /// Which interface a packet actually arrives at is a fact of the ADDRESS it was sent to
    /// ([`Self::interface_at`]): a machine holds one interface per attachment and each answers
    /// at its own addresses, so the `interface-id` of a flow log record of that arrival
    /// ([`super::flow_log_capture`]) is the interface that HOLDS the destination address.
    network_interface_id: Option<String>,
    /// The addresses its own interfaces answer at.
    addresses: Vec<String>,
    /// Which of its interfaces answers at each of those addresses, so a packet is accounted to
    /// the interface it really crossed rather than to the machine's primary one.
    interface_of_address: BTreeMap<String, String>,
    /// The DNS names the account's own resolver answers for it — the private DNS name its
    /// launch gave it, which is what a program inside another guest of the VPC reaches it by
    /// when it names the machine rather than its address (the Amazon-provided DNS server
    /// resolves those names inside the VPC).
    dns_names: Vec<String>,
    /// The SUBNET its interface sits in, which is the boundary a packet to it crosses: the
    /// network ACL of that subnet is what decides the packet there, and two machines of ONE
    /// subnet exchange packets that cross no such boundary at all
    /// ([`GuestNetworkView::crosses_a_subnet_boundary`]).
    subnet_id: String,
    /// The entries of the network ACL in force on that subnet
    /// ([`ComAmazonawsEc2Amazonec2State::subnet_network_acl_entries`]), and `None` for a subnet
    /// this store holds no ACL for — which is filtered by nothing.
    acl_entries: Option<Vec<NetworkAclEntry>>,
    /// The ports its guest is listening on ([`super::guest_services`]).
    listening: Vec<i32>,
    /// Whether what it is listening on is KNOWN at all
    /// ([`ComAmazonawsEc2Amazonec2State::instance_guest_listening_is_known`]): a machine whose
    /// own program asked for a command this emulator performs nothing of may be listening on a
    /// port no record of it names, so no port of it is reported closed.
    listening_is_known: bool,
    /// The security groups on its interface, as this store holds them.
    groups: Vec<SecurityGroup>,
    /// The firewall endpoints a packet between this host and the machine the view belongs to
    /// CROSSES: the endpoint the route to each other's address names, where a route table
    /// sends the traffic through one.
    endpoints_on_path: Vec<String>,
    /// Whether the network between this host and the machine the view belongs to CARRIES the
    /// packets at all: each side's subnet has to hold a route to the other's address, through a
    /// target that is available ([`ComAmazonawsEc2Amazonec2State::route_to_address`]).
    carries_packets: bool,
    /// The MTU of the path FROM the machine the view belongs to TO each address this host
    /// answers at ([`ComAmazonawsEc2Amazonec2State::path_mtu_to_address`]), and no entry at all
    /// for an address the sending subnet forwards through nothing.
    ///
    /// Per ADDRESS rather than per host, because which link a packet crosses is a fact of the
    /// address it was sent to: the same interface reaches a peer's private address inside the
    /// VPC and its public one through a gateway to the internet, which are two paths with two
    /// MTUs.
    path_mtu_of_address: BTreeMap<String, u32>,
    /// The SERVERS its guest is listening with, by port — what answers a request this view's
    /// machine makes to one of its addresses ([`served_by`]).
    servers: BTreeMap<i32, GuestServer>,
    /// The files its own storage holds, which is what those servers serve out of: a document
    /// one machine fetches from another is the document that machine's own program wrote.
    files: BTreeMap<String, String>,
}

impl ReachableHost {
    /// The interface of this machine a packet sent to `address` arrives at: the one that ANSWERS
    /// at that address, and the machine's primary interface for an address none of its
    /// interfaces is held to answer at.
    ///
    /// "The ID of the network interface" (the `interface-id` field of a flow log record) is the
    /// interface the recorded traffic crossed, and a machine holds one interface per attachment:
    /// a packet to a secondary interface's address arrives at THAT interface, so the flow log of
    /// that interface is the one reporting it.
    fn interface_at(&self, address: &str) -> Option<String> {
        self.interface_of_address
            .get(address)
            .cloned()
            .or_else(|| self.network_interface_id.clone())
    }
}

/// What the guest of ONE machine can reach over the account's own network, read out of this
/// store before that machine's program runs.
#[derive(Debug, Clone, Default)]
pub struct GuestNetworkView {
    /// The interface the machine's own packets LEAVE — the `interface-id` a flow log record of
    /// what it sent names ([`super::flow_log_capture`]), and `None` for a view of no machine
    /// or of one this store holds no attached interface of.
    source_interface_id: Option<String>,
    /// The address the machine's own interface sends from, and the empty string for a view of
    /// no machine at all.
    source_address: String,
    /// The VPC the machine's own interface sits in — the network its private address belongs
    /// to, which is what decides WHICH machine an address of that network names
    /// ([`Self::reached`]).
    source_vpc_id: String,
    /// The SUBNET that interface sits in, and the empty string for a view of no machine at
    /// all: the network ACL of that subnet decides the machine's own packets as they leave it
    /// and as the replies to them come back.
    source_subnet_id: String,
    /// The entries of the network ACL in force on that subnet
    /// ([`ComAmazonawsEc2Amazonec2State::subnet_network_acl_entries`]), and `None` for a subnet
    /// this store holds no ACL for — which is filtered by nothing.
    source_acl_entries: Option<Vec<NetworkAclEntry>>,
    /// The ids of the security groups on that interface, which a rule naming another security
    /// group as its source matches on.
    source_group_ids: Vec<String>,
    /// Those groups as this store holds them, which is what decides whether a packet LEAVES.
    source_groups: Vec<SecurityGroup>,
    /// The entries of the account's managed prefix lists, which is what a rule naming one as its
    /// source admits ([`PrefixListSources`]): read out of the store with everything else here,
    /// so a packet this view decides is decided against the lists as they stood when it was
    /// taken.
    prefix_lists: PrefixListSources,
    /// The ports the machine's own guest is listening on, for a connection it opens to itself.
    own_listening: Vec<i32>,
    /// The servers its own guest is listening WITH, by port — what answers a connection it
    /// opens to one of its own addresses ([`GuestServer`]).
    own_servers: BTreeMap<i32, GuestServer>,
    /// The VPC ROUTER of the subnet this machine's interface sits in
    /// ([`vpc_router_address`]), which is the hop that reports a packet too large for the next
    /// link ([`GuestEchoPath::router`]).
    source_router_address: Option<String>,
    /// The ROUTES the machine's own subnet holds, as the MTU of each one's link
    /// ([`RoutedPrefix`]) — what decides the path to an address NO machine of the account
    /// answers at, which a packet still leaves the VPC for.
    routes: Vec<RoutedPrefix>,
    /// Every other machine of the account that is up, by the addresses it answers at.
    hosts: Vec<ReachableHost>,
    /// The register the firewall verdict of an endpoint on the path is read out of
    /// ([`::service_common::firewall_endpoint_packets`]), and `None` on an engine that vends
    /// none — where no endpoint decides anything.
    filters: Option<EndpointPacketFilters>,
    /// The `host:port` the API of this account's Region is reached at, which is the address
    /// THIS EMULATOR is served at ([`super::ComAmazonawsEc2Amazonec2State::emulator_endpoint`])
    /// — what a request a program of this guest makes to that address is answered by
    /// ([`super::guest_api_endpoint`]). `None` for a view taken before this service has served
    /// a request, where no such address is known yet.
    api_endpoint: Option<String>,
    /// The attempts a program of this machine MADE, in the order it made them — the flows the
    /// account's own network carried for it, kept here because the program runs with the
    /// store's guard given up and accounted to the interfaces they crossed once it is over
    /// ([`ComAmazonawsEc2Amazonec2State::record_guest_connection_flows`]).
    ///
    /// Shared by every clone of this view, so the attempts of a program reaching the network
    /// through any of them are the one machine's.
    attempts: Arc<Mutex<Vec<GuestConnectionAttempt>>>,
    /// The requests ANOTHER machine's server ANSWERED for a program of this one, as that
    /// server's own request log carries them — kept here for the same reason the attempts above
    /// are, and written into the storage of the machine that answered once the program is over
    /// ([`ComAmazonawsEc2Amazonec2State::apply_guest_request_logs`]).
    request_logs: Arc<Mutex<Vec<GuestRequestLogged>>>,
}

/// ONE request a server of ANOTHER machine answered, as that machine's own request log carries
/// it ([`super::guest_services::request_logged`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestRequestLogged {
    /// The instance whose server answered it, whose own storage holds the log.
    pub instance_id: String,
    /// The file of that machine the line goes into.
    pub file: String,
    /// The line itself, as that server's own log format spells it.
    pub line: String,
}

/// ONE connection a program inside a guest opened, as the network between the two machines
/// decided it — what a flow log record of that traffic reports
/// ([`super::flow_log_capture`]).
#[derive(Debug, Clone)]
pub struct GuestConnectionAttempt {
    /// The interface the packets LEFT.
    pub source_interface_id: String,
    /// The address they left from, and the port the machine's own stack sent them from
    /// ([`EPHEMERAL_SOURCE_PORT`]).
    pub source_address: String,
    pub source_port: u16,
    /// The interface they ARRIVED at, and `None` when nothing carried them to one: an address
    /// no interface of the account answers at, a path with no route, or a packet a firewall
    /// endpoint on the way dropped.
    pub destination_interface_id: Option<String>,
    /// The address they were sent to, and the port they were sent to it on.
    pub destination_address: String,
    pub destination_port: u16,
    /// Whether the security groups on the SOURCE interface admitted them out of it.
    pub egress_admitted: bool,
    /// Whether the groups on the DESTINATION interface admitted them in, and `None` when the
    /// packets never got there.
    pub ingress_admitted: Option<bool>,
}

/// What the network did with ONE connection's packets, decision by decision — what the
/// connection came to, and what each interface on the way saw of it.
#[derive(Debug, Clone, Copy)]
struct PathOutcome {
    /// What the attempt came to, as the program that made it reads the answer.
    connection: GuestConnection,
    /// Whether the network CARRIED the packets off the source interface at all: a path with no
    /// route between the two subnets carries none, and an interface no packet crossed observes
    /// no flow.
    carried: bool,
    /// Whether the groups on the source interface admitted them out of it.
    egress_admitted: bool,
    /// Whether the groups on the destination interface admitted them in, and `None` when they
    /// never reached it.
    ingress_admitted: Option<bool>,
}

impl GuestNetworkView {
    /// Whether `host` and `port` address the API of this account's Region, which is the address
    /// THIS EMULATOR is served at ([`Self::api_endpoint`]).
    ///
    /// Matched on the WHOLE address, host and port: another port of the same host is whatever is
    /// listening there and not the API. An address recorded without a port is reached at the one
    /// the request named, which is what such an address means — the port of its own scheme.
    #[must_use]
    pub fn addresses_the_api(&self, host: &str, port: i32) -> bool {
        use ::service_common::data_plane_addressing as addressing;

        let Some(served_at) = self.api_endpoint.as_deref() else {
            return false;
        };
        let host = host.trim().trim_end_matches('.');
        host.eq_ignore_ascii_case(addressing::host_only(served_at))
            && addressing::addressed_port(Some(served_at)).is_none_or(|served| served == port)
    }

    /// What an attempt to open a connection to `port` at `host` from this machine comes to.
    ///
    /// The decisions are taken in the order the packet meets them ([`Self::reaches`]), and a
    /// connection to one of the machine's own addresses is answered before any of them.
    #[must_use]
    pub fn connect(&self, host: &str, port: u16) -> GuestConnection {
        let host = host.trim();
        if self.source_address.is_empty() {
            return GuestConnection::Unreachable;
        }
        // A connection to one of the machine's OWN addresses never leaves it, so no filter and
        // no route decides it: what answers is whatever of this guest is listening there.
        if is_own_address(host) || host == self.source_address {
            return listening_answer(&self.own_listening, true, port);
        }
        let Some(reached) = self.reached(host) else {
            // Nothing of this account's own network has that address, so no packet of this
            // emulator reaches an interface of it. The packets still LEFT this machine's own
            // interface, or its groups stopped them there, which is the flow that interface
            // observed ([`Self::record_attempt`]).
            self.record_attempt(host, port, None, self.left_the_interface(port));
            return GuestConnection::Unreachable;
        };
        // A connection a program OPENS carries no application-layer request of its own: what
        // the program writes into it afterwards is not something this attempt states, so a
        // firewall criterion over that layer has nothing of this flow to match
        // ([`::service_common::firewall_endpoint_packets::InspectedPacket::http`]).
        self.reaches(reached, host, port, None)
    }

    /// What an ECHO REQUEST this machine sends to `host` comes to, and the path it crosses.
    ///
    /// The decisions are the ones a packet of any protocol meets — what the network between the
    /// two carries, then the groups on the interface it leaves, then the firewall endpoints the
    /// route sends it through, then the groups on the interface it arrives at — asked for the
    /// protocol an echo carries ([`ECHO_PROTOCOL`]) and its type ([`ECHO_REQUEST_TYPE`]): a
    /// group that admits a port of another protocol admits no echo, which is why a client whose
    /// rules name only its application's port sees its own ping time out. Nothing is LISTENING
    /// for an echo — the machine's own stack answers it — so a machine the packets reach
    /// replies.
    ///
    /// The path MTU is the one the ADDRESS resolved to is reached over
    /// ([`ReachableHost::path_mtu_of_address`]), so an echo to a peer's private address and one
    /// to its public address report the two paths they really cross.
    #[must_use]
    pub fn echo(&self, host: &str) -> GuestEchoPath {
        let host = host.trim();
        let unreachable = |address: &str| GuestEchoPath {
            answer: GuestEcho::Unreachable,
            address: address.to_string(),
            path_mtu: None,
            router: self.source_router_address.clone(),
        };
        if self.source_address.is_empty() {
            return unreachable(host);
        }
        // An echo to one of the machine's OWN addresses never leaves it: the loopback interface
        // answers it, and that interface's own MTU is what the packet is held to.
        if is_own_address(host) || host == self.source_address {
            return GuestEchoPath {
                answer: GuestEcho::Replied,
                address: host.to_string(),
                path_mtu: Some(super::guest_network_devices::GUEST_LOOPBACK_MTU),
                router: self.source_router_address.clone(),
            };
        }
        let Some(reached) = self.reached(host) else {
            // Nothing of this account's own network answers at that address — but the machine's
            // own subnet may still FORWARD a packet to it, and the hop that route names is what
            // answers for a packet too large to carry. So the path has an MTU even where nothing
            // at the far end answers an echo, which is what makes the MTU of a path out of the
            // VPC discoverable at all.
            return GuestEchoPath {
                answer: GuestEcho::Unreachable,
                address: host.to_string(),
                path_mtu: self.routed_path_mtu(host),
                router: self.source_router_address.clone(),
            };
        };
        let address = Self::addressed(reached, host);
        let path_mtu = reached.path_mtu_of_address.get(&address).copied();
        let answer = if path_mtu.is_none() || !reached.carries_packets {
            // Nothing carries the packet: no route of one of the two subnets forwards the
            // address, or the route that matched cannot deliver it.
            GuestEcho::Dropped
        } else if !self.echo_admitted(reached, &address) {
            GuestEcho::Dropped
        } else {
            GuestEcho::Replied
        };
        GuestEchoPath {
            answer,
            address,
            path_mtu,
            router: self.source_router_address.clone(),
        }
    }

    /// The MTU of the path the machine's own subnet FORWARDS `address` over, for an address no
    /// machine of the account answers at: the most specific route of that subnet whose target can
    /// carry it ([`RoutedPrefix`]), and `None` where the subnet forwards it through nothing.
    fn routed_path_mtu(&self, address: &str) -> Option<u32> {
        let private = super::address_is_not_internet_routable(address);
        self.routes
            .iter()
            .filter(|route| {
                (route.carries_private_addresses || !private)
                    && super::cidr_block_contains_address(&route.destination, address)
            })
            .filter_map(|route| {
                let prefix = route.destination.split_once('/')?.1.parse::<u32>().ok()?;
                Some((prefix, route.link_mtu))
            })
            .max_by_key(|(prefix, _)| *prefix)
            .map(|(_, link_mtu)| link_mtu)
    }

    /// Whether the FILTERS on the way admit an echo between this machine and `reached`: the
    /// groups on the interface it leaves, the firewall endpoints the route sends it through, and
    /// the groups on the interface it arrives at.
    fn echo_admitted(&self, reached: &ReachableHost, address: &str) -> bool {
        let left = self
            .source_groups
            .iter()
            .any(|group| group_admits_outbound(group, ECHO_PROTOCOL, ECHO_REQUEST_TYPE));
        if !left {
            return false;
        }
        if let Some(filters) = self.filters.as_ref() {
            // An echo carries no ports and no application-layer request for a criterion to be
            // stated over: what a firewall endpoint on the path matches it on is its protocol
            // and the two addresses.
            let packet = InspectedPacket {
                protocol: ECHO_PROTOCOL.to_string(),
                source: self.source_address.clone(),
                source_port: 0,
                destination: address.to_string(),
                destination_port: 0,
                http: None,
            };
            for endpoint_id in &reached.endpoints_on_path {
                if filters.verdict(endpoint_id, &packet) == Some(PacketVerdict::Drop) {
                    return false;
                }
            }
        }
        reached.groups.iter().any(|group| {
            group_admits_ingress(
                group,
                ECHO_PROTOCOL,
                ECHO_REQUEST_TYPE,
                &self.source_address,
                &self.source_group_ids,
                &self.prefix_lists,
            )
        })
    }

    /// The MTU of the path from this machine to `host`, for a program that reports it without
    /// sending anything — `None` for an address nothing of this account answers at, and for one
    /// the sending subnet forwards through nothing.
    #[must_use]
    pub fn path_mtu(&self, host: &str) -> Option<u32> {
        self.echo(host).path_mtu
    }

    /// What the server LISTENING at `port` of `host` hands a client that connects to it: the
    /// bytes a bounded stream listener of that machine's guest was given to serve
    /// ([`GuestServer::stream_payload`]), and `None` for an address with no such listener.
    ///
    /// The machine's OWN addresses included: a program connecting to its own listener reads what
    /// that listener serves, which is how a guest proves its own server answers before anything
    /// crosses the network.
    #[must_use]
    pub fn stream_payload(&self, host: &str, port: u16) -> Option<String> {
        let host = host.trim();
        let port = i32::from(port);
        if is_own_address(host) || host == self.source_address {
            return self.own_servers.get(&port)?.stream_payload.clone();
        }
        self.reached(host)?.servers.get(&port)?.stream_payload.clone()
    }

    /// The instance whose guest is listening at `port` of `host`, with the FILE its listener
    /// writes what it receives into ([`GuestServer::request_log`]) — `None` unless both are
    /// there.
    ///
    /// What it is for is a client that SENDS: the bytes a program writes into the connection are
    /// what the listener on the other machine writes out, so they land on THAT machine's own
    /// storage ([`GuestRequestLogged`]), at the path the command that started the listener sent
    /// its stream to.
    #[must_use]
    pub fn stream_sink(&self, host: &str, port: u16) -> Option<(String, String)> {
        let host = host.trim();
        if is_own_address(host) || host == self.source_address {
            return None;
        }
        let reached = self.reached(host)?;
        let server = reached.servers.get(&i32::from(port))?;
        Some((reached.instance_id.clone(), server.request_log.clone()?))
    }

    /// Record `line` as a line the listener of `instance_id` wrote into `file`, which the store
    /// puts on that machine's own storage once this program is over
    /// ([`Self::taken_request_logs`]).
    pub fn record_stream_delivery(&self, instance_id: &str, file: &str, line: &str) {
        let Ok(mut logged) = self.request_logs.lock() else {
            return;
        };
        if logged.len() >= MAX_RECORDED_REQUEST_LOGS {
            return;
        }
        logged.push(GuestRequestLogged {
            instance_id: instance_id.to_string(),
            file: file.to_string(),
            line: line.to_string(),
        });
    }

    /// What one attempt to `port` did at the interface it LEFT, for a destination this view
    /// resolves no machine of the account for: the groups on that interface decide whether the
    /// packets went out at all, and nothing of the account received them.
    fn left_the_interface(&self, port: u16) -> PathOutcome {
        let egress_admitted = self.egress_admitted(port);
        PathOutcome {
            connection: GuestConnection::Unreachable,
            carried: true,
            egress_admitted,
            ingress_admitted: None,
        }
    }

    /// Whether the security groups on the interface the packets leave admit a connection to
    /// `port` out of it.
    fn egress_admitted(&self, port: u16) -> bool {
        self.source_groups
            .iter()
            .any(|group| group_admits_outbound(group, CONNECTION_PROTOCOL, port))
    }

    /// The machine of this view that answers at `host`, or `None` for an address and name none
    /// of them has.
    ///
    /// The ONE resolution of an address in this view, so a connection and the request made over
    /// it reach the same machine. A `host` is one of that machine's own addresses, or a DNS name
    /// the account's resolver answers for it ([`ReachableHost::dns_names`]).
    ///
    /// A private address belongs to the NETWORK that holds it: "the IPv4 CIDR block" of a VPC
    /// (`CreateVpcRequest$CidrBlock`) is the account's to choose and two VPCs may be given the
    /// same one, so one private address can name a machine in each of them. The machine of the
    /// program's OWN VPC answers for it — that is the network the address is an address of — and
    /// a machine of another VPC answers only where no machine of this one does, which is the
    /// case a route across a peering carries.
    fn reached(&self, host: &str) -> Option<&ReachableHost> {
        let answers = |reached: &&ReachableHost| {
            reached.addresses.iter().any(|address| address == host)
                || reached.dns_names.iter().any(|name| name == host)
        };
        self.hosts
            .iter()
            .find(|reached| answers(reached) && reached.vpc_id == self.source_vpc_id)
            .or_else(|| self.hosts.iter().find(answers))
    }

    /// The ADDRESS of `reached` a flow to `host` is about: the address `host` names, and that
    /// machine's own first address for a `host` that named it by DNS name — a record's `dstaddr`
    /// is "the destination address for outgoing traffic" (the field's own documentation), which
    /// is an address whatever the program typed.
    fn addressed(reached: &ReachableHost, host: &str) -> String {
        reached
            .addresses
            .iter()
            .find(|address| *address == host)
            .or_else(|| reached.addresses.first())
            .map_or_else(|| host.to_string(), String::clone)
    }

    /// What an attempt to open a connection to `port` at the already-resolved machine `reached`
    /// comes to, RECORDING the flow the account's network carried for it.
    ///
    /// `http` is the application-layer request the flow opens with, where the program made one
    /// — what a firewall endpoint on the path states its application-layer criteria over.
    ///
    /// The one place an attempt of this machine is accounted to the interfaces it crossed, so a
    /// connection and a request made over one are observed alike
    /// ([`Self::record_attempt`]).
    fn reaches(
        &self,
        reached: &ReachableHost,
        host: &str,
        port: u16,
        http: Option<&InspectedHttpRequest>,
    ) -> GuestConnection {
        let outcome = self.path_of(reached, host, port, http);
        // The ADDRESS the packets were sent to, and so the interface of that machine they
        // arrived at ([`ReachableHost::interface_at`]): a machine holding several interfaces
        // receives a packet at the one that answers at the destination address, which is the
        // interface whose flow log reports it.
        let address = Self::addressed(reached, host);
        self.record_attempt(
            &address,
            port,
            outcome
                .ingress_admitted
                .and(reached.interface_at(&address)),
            outcome,
        );
        outcome.connection
    }

    /// Record the flow one attempt to `port` at `host` carried, as `outcome` decided it, with
    /// `destination_interface_id` the interface of the account its packets ARRIVED at.
    ///
    /// Nothing is recorded for an attempt whose packets never left the interface's own machine,
    /// nor for a view of no machine at all: an interface no packet crossed observes no flow. The
    /// ledger is BOUNDED ([`MAX_RECORDED_ATTEMPTS`]), so a program opening connections without
    /// end is held to what one run of it may leave behind.
    fn record_attempt(
        &self,
        host: &str,
        port: u16,
        destination_interface_id: Option<String>,
        outcome: PathOutcome,
    ) {
        let Some(source_interface_id) = self.source_interface_id.clone() else {
            return;
        };
        // A record's addresses are ADDRESSES ("the destination address for outgoing traffic"),
        // so a destination this emulator resolved no address for is a flow it cannot report.
        if host.parse::<::std::net::IpAddr>().is_err() {
            return;
        }
        if !outcome.carried {
            return;
        }
        let Ok(mut attempts) = self.attempts.lock() else {
            return;
        };
        if attempts.len() >= MAX_RECORDED_ATTEMPTS {
            return;
        }
        attempts.push(GuestConnectionAttempt {
            source_interface_id,
            source_address: self.source_address.clone(),
            source_port: EPHEMERAL_SOURCE_PORT,
            destination_interface_id,
            destination_address: host.to_string(),
            destination_port: port,
            egress_admitted: outcome.egress_admitted,
            ingress_admitted: outcome.ingress_admitted,
        });
    }

    /// The attempts a program of this machine made, taken out of the view — what the store
    /// accounts to the interfaces they crossed once that program is over.
    #[must_use]
    pub fn taken_attempts(&self) -> Vec<GuestConnectionAttempt> {
        self.attempts
            .lock()
            .map(|mut attempts| ::std::mem::take(&mut *attempts))
            .unwrap_or_default()
    }

    /// What the network does with an attempt to open a connection to `port` at the
    /// already-resolved machine `reached`, whose flow opens with the application-layer request
    /// `http` where the program made one.
    ///
    /// The decisions are taken in the order the packet meets them: what the network between the
    /// two carries, then the groups on the interface it leaves, then the NETWORK ACL of the
    /// subnet it leaves, then the firewall endpoints the route sends it through, then the
    /// network ACL of the subnet it arrives in, then the groups on the interface it arrives at,
    /// then whether the REPLY is admitted back out of that subnet and into this one, and last
    /// what is listening there.
    fn path_of(
        &self,
        reached: &ReachableHost,
        host: &str,
        port: u16,
        http: Option<&InspectedHttpRequest>,
    ) -> PathOutcome {
        // What the NETWORK between the two does with the packets, before any security group of
        // either machine is asked: a packet is carried only where each side's subnet holds a
        // route to the other's address — "when determining how to route traffic, we use the
        // route with the most specific match" (`CreateRoute`), and a route whose target is not
        // available carries nothing at all ("the `blackhole` state indicates that the route's
        // target isn't available", `Route$State`). A connection needs BOTH directions: the
        // request follows the route out and the answer follows the route back, so a path with a
        // route on one side only carries nothing either way. Nothing came back, which is a
        // DROPPED packet rather than a refusal.
        if !reached.carries_packets {
            return PathOutcome {
                connection: GuestConnection::Dropped,
                carried: false,
                egress_admitted: false,
                ingress_admitted: None,
            };
        }
        if !self.egress_admitted(port) {
            // The groups on the interface the packets would leave do not admit them, so
            // nothing left it: a flow that interface observes, and one no other does.
            return PathOutcome {
                connection: GuestConnection::Dropped,
                carried: true,
                egress_admitted: false,
                ingress_admitted: None,
            };
        }
        // The ADDRESS the packets are sent to, which is what the ACLs on the path compare
        // against their entries' own ranges: a program may have named the machine by a DNS name
        // the account's resolver answers, and a rule is written about addresses.
        let destination = Self::addressed(reached, host);
        // ... and the NETWORK ACL of the subnet they leave, which decides them as they cross
        // that subnet's boundary. The packets left the interface and the subnet dropped them,
        // so nothing of the other machine decided anything about them and nothing came back.
        if !self.acl_admits_out(reached, &destination, port) {
            return PathOutcome {
                connection: GuestConnection::Dropped,
                carried: true,
                egress_admitted: false,
                ingress_admitted: None,
            };
        }
        let packet = InspectedPacket {
            protocol: CONNECTION_PROTOCOL.to_string(),
            source: self.source_address.clone(),
            source_port: EPHEMERAL_SOURCE_PORT,
            destination: host.to_string(),
            destination_port: port,
            // ... and what the flow CARRIES, where the program that opened it stated a request:
            // a firewall inspects the content of a flow as well as its addresses, and the
            // request this machine sent is what such a criterion is matched against.
            http: http.cloned(),
        };
        if let Some(filters) = self.filters.as_ref() {
            for endpoint_id in &reached.endpoints_on_path {
                if filters.verdict(endpoint_id, &packet) == Some(PacketVerdict::Drop) {
                    // The packets left the source interface and got no further, so no group of
                    // the other machine decided anything about them.
                    return PathOutcome {
                        connection: GuestConnection::Dropped,
                        carried: true,
                        egress_admitted: true,
                        ingress_admitted: None,
                    };
                }
            }
        }
        // The NETWORK ACL of the subnet the packets arrive IN, which decides them as they cross
        // that boundary — independently of the entry that let them out of their own subnet,
        // because the two directions of two ACLs are four separate sets of rules.
        if !self.acl_admits_in(reached, port) {
            return PathOutcome {
                connection: GuestConnection::Dropped,
                carried: true,
                egress_admitted: true,
                ingress_admitted: Some(false),
            };
        }
        let ingress_admitted = reached.groups.iter().any(|group| {
            group_admits_ingress(
                group,
                CONNECTION_PROTOCOL,
                port,
                &self.source_address,
                &self.source_group_ids,
                &self.prefix_lists,
            )
        });
        if !ingress_admitted {
            return PathOutcome {
                connection: GuestConnection::Dropped,
                carried: true,
                egress_admitted: true,
                ingress_admitted: Some(false),
            };
        }
        PathOutcome {
            // A network ACL is STATELESS, so the REPLY is decided by rules of its own: it leaves
            // the far subnet and arrives in this one, addressed to the port this machine's
            // connection came FROM ([`EPHEMERAL_SOURCE_PORT`]). A reply those entries do not
            // admit is dropped, so this machine never sees the connection accepted however
            // widely the request itself was admitted — which is the whole difference between a
            // network ACL and the security groups above, whose tracking of the connection lets
            // the reply back whatever their own rules for the other direction say.
            connection: if self.acl_admits_reply(reached, &destination) {
                listening_answer(&reached.listening, reached.listening_is_known, port)
            } else {
                GuestConnection::Dropped
            },
            carried: true,
            egress_admitted: true,
            ingress_admitted: Some(true),
        }
    }

    /// Whether a packet of this machine's CROSSES a subnet boundary on its way to `reached` —
    /// `false` for a machine in this one's own subnet.
    ///
    /// "A network ACL allows or denies specific inbound or outbound traffic at the subnet level"
    /// (Amazon VPC User Guide, "Control subnet traffic with network access control lists"), so
    /// what an ACL decides is traffic crossing the EDGE of the subnet it is associated with: two
    /// machines of one subnet exchange packets that never reach that edge, and no entry of that
    /// subnet's ACL is read against them in either direction. A view of no machine at all, and a
    /// machine this store can place in no subnet, names no subnet to compare, so nothing is held
    /// to be inside one.
    fn crosses_a_subnet_boundary(&self, reached: &ReachableHost) -> bool {
        self.source_subnet_id.is_empty()
            || reached.subnet_id.is_empty()
            || reached.subnet_id != self.source_subnet_id
    }

    /// Whether the network ACL of this machine's own subnet admits the packet LEAVING it for
    /// `destination` on `port`.
    fn acl_admits_out(&self, reached: &ReachableHost, destination: &str, port: u16) -> bool {
        if !self.crosses_a_subnet_boundary(reached) {
            return true;
        }
        self.source_acl_entries.as_deref().is_none_or(|entries| {
            network_acl_admits(entries, true, CONNECTION_PROTOCOL, destination, port)
        })
    }

    /// Whether the network ACL of `reached`'s subnet admits that packet ARRIVING there: its
    /// other end is the address this machine sent from, and its port the one it was sent to.
    fn acl_admits_in(&self, reached: &ReachableHost, port: u16) -> bool {
        if !self.crosses_a_subnet_boundary(reached) {
            return true;
        }
        reached.acl_entries.as_deref().is_none_or(|entries| {
            network_acl_admits(
                entries,
                false,
                CONNECTION_PROTOCOL,
                &self.source_address,
                port,
            )
        })
    }

    /// Whether the two subnets' ACLs admit the REPLY to that packet: out of `reached`'s subnet
    /// towards this machine, and into this machine's own subnet from `destination` — both
    /// addressed to the port this machine's connection came from, which is the port a reply to
    /// it is sent to.
    fn acl_admits_reply(&self, reached: &ReachableHost, destination: &str) -> bool {
        if !self.crosses_a_subnet_boundary(reached) {
            return true;
        }
        let out_of_the_far_subnet = reached.acl_entries.as_deref().is_none_or(|entries| {
            network_acl_admits(
                entries,
                true,
                CONNECTION_PROTOCOL,
                &self.source_address,
                EPHEMERAL_SOURCE_PORT,
            )
        });
        out_of_the_far_subnet
            && self.source_acl_entries.as_deref().is_none_or(|entries| {
                network_acl_admits(
                    entries,
                    false,
                    CONNECTION_PROTOCOL,
                    destination,
                    EPHEMERAL_SOURCE_PORT,
                )
            })
    }

    /// What ONE HTTP request this machine makes to `port` at `host` comes to.
    ///
    /// The same decisions a connection to that address meets ([`Self::connect`]) — the groups on
    /// the two interfaces, the routes between them, the firewall endpoints on the path and what
    /// is listening there — and, where they let the packets through, the answer the machine at
    /// that address SERVES: computed by that machine's own server out of that machine's own
    /// files, through the one reading of what a guest's static server answers
    /// ([`served_by`]), so a document fetched from another machine and one fetched from inside
    /// it cannot be two different documents.
    ///
    /// `request` is what the client SENT, which is both what the server at that address is
    /// asked for and what a firewall endpoint on the path states its application-layer criteria
    /// over: a firewall inspects the content of a flow — the host a request names above all —
    /// and not only the addresses it is carried between.
    ///
    /// `None` for an address no machine of this account has an answer for in this view — the
    /// machine the view belongs to included, whose own loopback is a request that never leaves
    /// it and is answered where that request is read ([`super::guest_http_client`]).
    #[must_use]
    pub fn served(&self, host: &str, port: u16, request: &GuestHttpRequest<'_>) -> GuestFetch {
        let host = host.trim();
        let Some(reached) = self.reached(host) else {
            // Nothing of this account's own network has that address, so this view carries no
            // request to it at all — and the request's own packets are the flow the interface
            // they left observed, as they are for a connection to such an address
            // ([`Self::connect`]).
            self.record_attempt(host, port, None, self.left_the_interface(port));
            return GuestFetch::NotServed(GuestConnection::Unreachable);
        };
        let inspected = request.inspected(host);
        match self.reaches(reached, host, port, Some(&inspected)) {
            GuestConnection::Opened => match reached.servers.get(&i32::from(port)) {
                Some(server) => {
                    let answered = served_by(server, &reached.files, request.method, request.path);
                    // The machine that answered LOGGED the request, the way its server logs
                    // every request it answers ([`super::guest_services::request_logged`]) —
                    // recorded here and written into that machine's own storage once the
                    // program that made it is over, for the same reason the flow is
                    // ([`Self::record_attempt`]): this view is read while the store's guard is
                    // held and the program runs with it given up.
                    self.record_request_logged(
                        reached,
                        server,
                        &answered,
                        request.method,
                        request.path,
                    );
                    GuestFetch::Served(answered)
                }
                // Unreachable in practice: a connection is OPENED only where that port is one
                // this machine is listening on, and it is listening WITH the server at that
                // port. A view that somehow held the port without the server carries no answer,
                // which is a connection nothing accepted rather than an invented document.
                None => GuestFetch::NotServed(GuestConnection::Refused),
            },
            GuestConnection::Refused => GuestFetch::NotServed(GuestConnection::Refused),
            // Packets nothing carried — and a machine this emulator does not know what is
            // listening on, which may be listening on that port for all anything here can
            // tell. Either way NOTHING came back, which is what the client's own timeout
            // reports.
            GuestConnection::Dropped | GuestConnection::Unreachable => {
                GuestFetch::NotServed(GuestConnection::Dropped)
            }
        }
    }

    /// Whether `host` is the address of the machine this view belongs to — its own interface's,
    /// beside the loopback names every machine resolves to itself.
    ///
    /// A request a program makes to its OWN machine never leaves it, so no route and no group
    /// decides it: it is answered where a request to this machine is answered
    /// ([`super::guest_http_client`]), over the live tree of the session making it.
    #[must_use]
    pub fn is_own_machine(&self, host: &str) -> bool {
        let host = host.trim();
        !self.source_address.is_empty() && host == self.source_address
    }

    /// The address the machine this view belongs to SENDS from, which is the address a server
    /// that answered it saw the request come from.
    #[must_use]
    pub fn own_address(&self) -> &str {
        &self.source_address
    }

    /// Record the line the machine `reached` LOGGED for a request of this one its server
    /// answered, for the store to write into that machine's own storage
    /// ([`Self::taken_request_logs`]).
    ///
    /// Nothing is recorded for a server whose request log this emulator holds nowhere
    /// ([`super::guest_services::request_logged`]). The ledger is BOUNDED
    /// ([`MAX_RECORDED_REQUEST_LOGS`]), so a program fetching without end is held to what one
    /// run of it may leave on the machines that answered it.
    fn record_request_logged(
        &self,
        reached: &ReachableHost,
        server: &GuestServer,
        answered: &GuestHttpResponse,
        method: &str,
        path: &str,
    ) {
        let Some((file, line)) = super::guest_services::request_logged(
            server,
            &self.source_address,
            method,
            path,
            answered,
            ::std::time::SystemTime::now(),
        ) else {
            return;
        };
        let Ok(mut logged) = self.request_logs.lock() else {
            return;
        };
        if logged.len() >= MAX_RECORDED_REQUEST_LOGS {
            return;
        }
        logged.push(GuestRequestLogged {
            instance_id: reached.instance_id.clone(),
            file,
            line,
        });
    }

    /// The lines the machines this one reached LOGGED for its requests, taken out of the view —
    /// what the store writes into those machines' own storage once the program is over.
    #[must_use]
    pub fn taken_request_logs(&self) -> Vec<GuestRequestLogged> {
        self.request_logs
            .lock()
            .map(|mut logged| ::std::mem::take(&mut *logged))
            .unwrap_or_default()
    }
}

/// ONE HTTP request a program inside a guest makes to another machine of the account, as the
/// client SENT it.
///
/// What the server at that address is asked for, and — because a firewall endpoint on the path
/// inspects the content of the flow as well as its addresses — what the application-layer
/// criteria of a rule crossing that path are matched against
/// ([`::service_common::firewall_endpoint_packets::InspectedHttpRequest`]).
#[derive(Debug, Clone, Copy)]
pub struct GuestHttpRequest<'a> {
    /// The method it asks with.
    pub method: &'a str,
    /// The target it asks for: the path, with the query after it.
    pub path: &'a str,
    /// The `Host` header the client sends with it, where the invocation that made it named one
    /// of its own; `None` leaves the host the ADDRESS the request is made to, which is what a
    /// client states for a request carrying no header of its own.
    pub host_header: Option<&'a str>,
}

impl GuestHttpRequest<'_> {
    /// The request as a firewall's application-layer criteria are stated over it, made to
    /// `host`.
    fn inspected(&self, host: &str) -> InspectedHttpRequest {
        InspectedHttpRequest {
            host: self.host_header.unwrap_or(host).trim().to_string(),
            method: self.method.trim().to_string(),
            uri: self.path.to_string(),
        }
    }
}

/// What one HTTP request from inside a guest to ANOTHER machine of the account came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestFetch {
    /// The machine at that address answered, with this.
    Served(GuestHttpResponse),
    /// Nothing was served, for the reason the connection came to.
    NotServed(GuestConnection),
}

/// What a machine answers a connection to `port` with, given the ports it is `listening` on.
///
/// A machine listening there accepts the connection; one that is not refuses it. Where what the
/// machine is listening on is not known at all (`listening_is_known` is `false`), no port of it
/// is reported closed: such a guest may be listening on a port no record of it names, so the
/// attempt is answered as one this emulator carries nothing for rather than as a refusal the
/// machine never made.
fn listening_answer(listening: &[i32], listening_is_known: bool, port: u16) -> GuestConnection {
    if listening.iter().any(|open| *open == i32::from(port)) {
        return GuestConnection::Opened;
    }
    if listening_is_known {
        GuestConnection::Refused
    } else {
        GuestConnection::Unreachable
    }
}

/// Whether `host` is one of the machine's own addresses — the loopback interface it reaches
/// itself through, by address or by the name its own `/etc/hosts` publishes.
fn is_own_address(host: &str) -> bool {
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');
    host == "localhost" || host == "::1" || host == "0.0.0.0" || host.starts_with("127.")
}

/// What a guest's own network stack does with a CONNECTION its program opens: a redirection to
/// one of the machine's stream addresses
/// ([`::service_common::posix_shell_volume::STREAM_PATH_PREFIX`]) is decided here, so the shell
/// redirection and the connecting program reach the account's network the one way.
impl StreamSink for GuestNetworkView {
    fn connect(&self, host: &str, port: u16) -> bool {
        GuestNetworkView::connect(self, host, port).is_opened()
    }
}

impl ComAmazonawsEc2Amazonec2State {
    /// What the guest of the instance `instance_id` names can reach over the account's own
    /// network, as of now ([`GuestNetworkView`]).
    ///
    /// A READ: nothing of any instance, route table or security group moves. It is taken before
    /// that machine's own program runs, which is what lets the program ask about the network
    /// while this store's guard is held (see the module docs).
    #[must_use]
    pub fn guest_network_view(&self, instance_id: &str) -> GuestNetworkView {
        let Some(source) = self.instances.get(instance_id) else {
            return GuestNetworkView::default();
        };
        let source_group_ids = self.interface_group_ids(source);
        let source_subnet = source.subnet_id.clone().unwrap_or_default();
        let source_vpc = self.subnet_vpc(&source_subnet).unwrap_or_default();
        let hosts: Vec<ReachableHost> = self
            .instances
            .values()
            .filter(|instance| instance.instance_id != source.instance_id)
            // Every machine the account has brought up or is bringing up, whether or not its
            // operating system has come up yet: its interface is attached from the launch
            // onwards, so the groups on that interface decide a packet sent to its address
            // either way — which is the flow that interface observes
            // ([`super::flow_log_capture`]). What such a machine is LISTENING on is not known at
            // all until its guest is up, so nothing of it is reported closed
            // ([`ComAmazonawsEc2Amazonec2State::instance_guest_listening_is_known`]).
            .filter(|instance| {
                matches!(
                    instance.state,
                    InstanceStateName::Running | InstanceStateName::Pending
                )
            })
            .map(|instance| {
                let subnet = instance.subnet_id.clone().unwrap_or_default();
                let vpc = self.subnet_vpc(&subnet).unwrap_or_default();
                // Every address that machine's own interfaces answer at: a private IPv4 address
                // an interface holds is one the network delivers to the instance it is attached
                // to, the SECONDARY addresses of that interface among them — "when you move a
                // secondary private IP address to another network interface" the traffic for it
                // moves with it (`AssignPrivateIpAddresses`) — so a peer reaches a secondary
                // address exactly while the interface holds it, and reaches it no longer once an
                // unassignment has taken it off. Read off the ONE reading of what a machine's
                // interfaces present ([`super::guest_network_devices`]), so the addresses a peer
                // can reach and the ones the machine's own guest holds cannot disagree.
                let devices: Vec<_> = self
                    .guest_network_devices(&instance.instance_id)
                    .into_iter()
                    .filter(|device| device.is_network_interface())
                    .collect();
                // WHICH interface answers at each of those addresses, so a packet is accounted
                // to the interface it really arrived at
                // ([`ReachableHost::interface_at`]) rather than to the machine's primary one.
                let interface_of_address: BTreeMap<String, String> = devices
                    .iter()
                    .flat_map(|device| {
                        device.addresses.iter().map(|address| {
                            (address.clone(), device.network_interface_id.clone())
                        })
                    })
                    .collect();
                let mut addresses: Vec<String> = devices
                    .into_iter()
                    .flat_map(|device| device.addresses)
                    .collect();
                if addresses.is_empty() {
                    addresses.push(instance.private_ip.clone());
                }
                addresses.extend(instance.public_ip.clone());
                let endpoints_on_path = self.endpoints_between(
                    (&source_subnet, &source_vpc, &source.private_ip),
                    (&subnet, &vpc, &instance.private_ip),
                );
                // Whether the network carries packets between the two at all: each side's own
                // subnet has to forward the other's address through a target that can DELIVER
                // it there, read the one way this crate asks that
                // ([`Self::route_delivering_to_address`]) — so a path a describe reports as a
                // blackhole carries nothing here either, a peering with a route on one side
                // only carries nothing in either direction, and a side whose only matching
                // route sends private traffic to an internet-facing gateway carries nothing
                // either.
                let carries_packets = self
                    .route_delivering_to_address(&source_subnet, &source_vpc, &instance.private_ip)
                    .is_some()
                    && self
                        .route_delivering_to_address(&subnet, &vpc, &source.private_ip)
                        .is_some();
                // The MTU of the path to each address this machine answers at, read the one way
                // this crate asks it ([`Self::path_mtu_to_address`]): which link a packet
                // crosses is a fact of the address it was sent to, so the private address and
                // the public one are measured apart.
                let path_mtu_of_address: BTreeMap<String, u32> = addresses
                    .iter()
                    .filter_map(|address| {
                        let mtu =
                            self.path_mtu_to_address(&source_subnet, &source_vpc, address)?;
                        Some((address.clone(), mtu))
                    })
                    .collect();
                ReachableHost {
                    instance_id: instance.instance_id.clone(),
                    vpc_id: vpc.clone(),
                    subnet_id: subnet.clone(),
                    // The network ACL in force on the subnet its interface sits in, read through
                    // the one place this crate resolves that
                    // ([`Self::subnet_network_acl_entries`]).
                    acl_entries: self.subnet_network_acl_entries(&subnet, &vpc),
                    network_interface_id: self
                        .primary_network_interface_of_instance(&instance.instance_id)
                        .and_then(|interface| interface.network_interface_id.clone()),
                    addresses,
                    interface_of_address,
                    dns_names: [instance.private_dns_name.clone()]
                        .into_iter()
                        .filter(|name| !name.is_empty())
                        .collect(),
                    listening: self.instance_guest_server_ports(&instance.instance_id),
                    listening_is_known: self
                        .instance_guest_listening_is_known(&instance.instance_id),
                    groups: self.interface_groups(instance),
                    endpoints_on_path,
                    carries_packets,
                    path_mtu_of_address,
                    // What that machine is listening WITH, and the storage its servers serve
                    // out of: both read off the machine's own record, so a request one guest
                    // makes to another is answered by the second machine's own server over the
                    // second machine's own files.
                    servers: instance.guest_runtime.listening.clone(),
                    files: instance.guest_files.clone(),
                }
            })
            .collect();
        GuestNetworkView {
            source_interface_id: self
                .primary_network_interface_of_instance(instance_id)
                .and_then(|interface| interface.network_interface_id.clone()),
            source_address: source.private_ip.clone(),
            source_vpc_id: source_vpc.clone(),
            source_subnet_id: source_subnet.clone(),
            // The network ACL in force on the machine's own subnet, which decides its packets
            // as they leave that subnet and the replies as they come back into it.
            source_acl_entries: self.subnet_network_acl_entries(&source_subnet, &source_vpc),
            source_groups: self.interface_groups(source),
            source_group_ids,
            // The ranges a rule whose source is a managed prefix list admits
            // ([`Self::prefix_list_sources`]).
            prefix_lists: self.prefix_list_sources(),
            own_listening: self.instance_guest_server_ports(instance_id),
            // What its own guest is listening WITH, which is what answers a connection it opens
            // to one of its own addresses.
            own_servers: source.guest_runtime.listening.clone(),
            // The VPC router of its own subnet, which is the hop that reports a packet too large
            // for the next link ([`vpc_router_address`]).
            source_router_address: self
                .subnets
                .get(&source_subnet)
                .and_then(|subnet| subnet.cidr_block.as_deref())
                .and_then(vpc_router_address),
            // The routes its own subnet holds, which is what decides the path to an address no
            // machine of the account answers at ([`RoutedPrefix`]).
            routes: self
                .routed_path_mtus(&source_subnet, &source_vpc)
                .into_iter()
                .map(|(destination, link_mtu, carries_private_addresses)| RoutedPrefix {
                    destination,
                    link_mtu,
                    carries_private_addresses,
                })
                .collect(),
            hosts,
            filters: self.endpoint_packet_filters.clone(),
            // The address the API of this Region is reached at, which is the address this
            // emulator is served at ([`Self::emulator_endpoint`]).
            api_endpoint: self.emulator_endpoint.clone(),
            attempts: Arc::default(),
            request_logs: Arc::default(),
        }
    }

    /// The VPC the subnet `subnet_id` is a resource of, as this store holds the subnet.
    ///
    /// The ONE reading of that, so every rule scoped to a VPC — which address space a
    /// resource of the subnet draws from, which hosts a packet may reach — reads the same
    /// answer.
    pub fn subnet_vpc(&self, subnet_id: &str) -> Option<String> {
        self.subnets.get(subnet_id)?.vpc_id.clone()
    }

    /// The security groups on the interface of `instance`, as this store holds them.
    fn interface_groups(&self, instance: &super::InstanceRecord) -> Vec<SecurityGroup> {
        self.interface_group_ids(instance)
            .iter()
            .filter_map(|group_id| self.security_groups.get(group_id).cloned())
            .collect()
    }

    /// The ids of those groups, which a rule naming another security group as its source
    /// matches on.
    ///
    /// Read through the ONE reading of an instance's groups
    /// ([`ComAmazonawsEc2Amazonec2State::instance_security_groups`]) — the groups of its
    /// PRIMARY network interface — so what decides a packet and what `Instance$SecurityGroups`
    /// reports cannot disagree. That matters for a launch that named no group at all: such an
    /// instance is given its VPC's DEFAULT group on that interface, and that is the group its
    /// traffic is judged by.
    fn interface_group_ids(&self, instance: &super::InstanceRecord) -> Vec<String> {
        self.instance_security_groups(instance)
            .into_iter()
            .filter_map(|group| group.group_id)
            .collect()
    }

    /// The FIREWALL ENDPOINTS a packet between the two placements crosses: the endpoint the
    /// route each subnet's own route table holds for the other's address names, where that
    /// route's target is a VPC endpoint this store holds.
    ///
    /// Both directions are read, because a firewall is interposed by routing in the direction
    /// the traffic takes: a deployment that sends the workload subnet's traffic to the
    /// endpoint and the target subnet's traffic back through it names the endpoint in two
    /// route tables, and either route is enough for the packets to cross the firewall. The
    /// route is resolved the one way this crate resolves one
    /// ([`ComAmazonawsEc2Amazonec2State::route_to_address`]), so the endpoint a packet crosses
    /// and the route a report of the table shows cannot disagree.
    fn endpoints_between(
        &self,
        from: (&str, &str, &str),
        to: (&str, &str, &str),
    ) -> Vec<String> {
        let (from_subnet, from_vpc, from_address) = from;
        let (to_subnet, to_vpc, to_address) = to;
        let mut crossed: Vec<String> = Vec::new();
        for (subnet, vpc, address) in [
            (from_subnet, from_vpc, to_address),
            (to_subnet, to_vpc, from_address),
        ] {
            let Some((_, route)) = self.route_to_address(subnet, vpc, address) else {
                continue;
            };
            // Which target is an endpoint is read through the one place this crate asks that
            // ([`ComAmazonawsEc2Amazonec2State::endpoint_target_of_route`]), so the endpoint a
            // packet crosses and the one a path analysis reports are the same endpoint.
            let Some(target) = self.endpoint_target_of_route(&route) else {
                continue;
            };
            if crossed.iter().any(|held| held == &target) {
                continue;
            }
            crossed.push(target);
        }
        crossed
    }

    /// Record `filters` as the register this store reads a firewall endpoint's verdict out of,
    /// which the service does when it is mounted on the engine
    /// ([`crate::service::EmulatedService::new`]).
    ///
    /// The register is engine-scoped and this store has no engine of its own, so the handle is
    /// planted here once: a guest's program is performed when the CLOCK brings the machine up,
    /// with no request of its own to reach an engine through.
    pub fn record_endpoint_packet_filters(&mut self, filters: EndpointPacketFilters) {
        self.endpoint_packet_filters = Some(filters);
    }
}

/// Plant the register of firewall-endpoint verdicts of `engine` on this service's own store,
/// which the service does when it is mounted on it
/// ([`ComAmazonawsEc2Amazonec2State::record_endpoint_packet_filters`]).
///
/// An engine that vends no such register, and one this emulator did not build, plants nothing:
/// no endpoint then decides anything about a packet, which is where every connection stood
/// before a firewall existed.
pub fn record_endpoint_packet_filters_of<Eng: Send + Sync + 'static>(engine: &Eng) {
    if let (Some(state), Some(filters)) = (
        super::service_state(engine),
        EndpointPacketFilters::of(engine),
    ) {
        state.lock().record_endpoint_packet_filters(filters);
    }
}

/// The programs a guest opens a CONNECTION with, over `view`.
///
/// One program: the one every documented "is that port open" line is written with — "`nc -z`:
/// Only scan for listening daemons, without sending any data to them", the form `nc` reports a
/// port's reachability with. The DATAGRAM form of the same program is the machine's own stack's
/// ([`super::guest_services`]) and is asked before this one, so a send is never read as a
/// connection.
#[must_use]
pub fn network_programs(
    view: &GuestNetworkView,
) -> Box<dyn ::service_common::posix_shell_session::EnvironmentPrograms> {
    Box::new(GuestNetwork { view: view.clone() })
}

/// The names the program that opens a connection is invoked under, the same three names its
/// datagram form is ([`super::guest_services`]).
const CONNECT_PROGRAMS: &[&str] = &["nc", "ncat", "netcat"];

/// The options of that program whose VALUE is the next word, so the address it was given is
/// read off the operands alone.
const CONNECT_VALUE_OPTIONS: &[&str] = &["-w", "-q", "-p", "-s", "-i", "-X", "-x"];

/// The status `nc` exits with when the connection was made, and the one it exits with when it
/// was not: "`nc` will exit with 0 on success, or 1 otherwise" (its own manual).
const CONNECTED: i32 = 0;
const NOT_CONNECTED: i32 = 1;

/// The guest's own network, as one environment of programs.
#[derive(Debug)]
struct GuestNetwork {
    /// What this machine can reach ([`GuestNetworkView`]).
    view: GuestNetworkView,
}

impl GuestNetwork {
    /// What one invocation of the connecting program answers, or `None` for an invocation that
    /// is no connection at all: one naming no address, and one asking this program to LISTEN,
    /// which is the machine's own stack rather than this layer
    /// ([`super::guest_services::is_listen_option`]).
    ///
    /// `standard_input` is what the command read, which is what a client WRITES INTO the
    /// connection: the listener on the other machine writes out what arrives on it, so those
    /// bytes land on that machine's own storage ([`GuestNetworkView::stream_sink`]). What the
    /// listener itself serves is what this program writes back out, which is how a probe reads a
    /// nonce off the machine it dialled. A SCAN sends and reads nothing
    /// ([`super::guest_services::is_scan_option`]).
    fn connected(
        &self,
        arguments: &[String],
        standard_input: Option<&str>,
    ) -> Option<::service_common::posix_shell_session::ProgramStreams> {
        if arguments
            .iter()
            .any(|word| super::guest_services::is_listen_option(word))
        {
            return None;
        }
        let mut operands: Vec<&String> = Vec::new();
        let mut words = arguments.iter();
        while let Some(word) = words.next() {
            if word.starts_with('-') {
                if CONNECT_VALUE_OPTIONS.contains(&word.as_str()) {
                    let _ = words.next();
                }
                continue;
            }
            operands.push(word);
        }
        let [host, port] = operands.as_slice() else {
            return None;
        };
        let port: u16 = port.parse().ok()?;
        let reached = self.view.connect(host, port);
        let scan = arguments
            .iter()
            .any(|word| super::guest_services::is_scan_option(word));
        let mut output: Vec<String> = Vec::new();
        if reached.is_opened() && !scan {
            // What the listener at that address serves is what the client reads back.
            if let Some(payload) = self.view.stream_payload(host, port) {
                output.extend(payload.lines().map(str::to_string));
            }
            // ... and what this command read is what that listener writes out, on the machine it
            // runs on.
            if let Some(sent) = standard_input.filter(|text| !text.is_empty()) {
                if let Some((instance_id, file)) = self.view.stream_sink(host, port) {
                    for line in sent.lines() {
                        self.view.record_stream_delivery(&instance_id, &file, line);
                    }
                }
            }
        }
        // What the program REPORTS is what it was asked to: a verbose invocation writes the
        // outcome of the attempt on standard error, where this program writes its diagnostics,
        // and a plain one writes nothing at all. Either way the STATUS is the attempt's.
        let verbose = arguments.iter().any(|word| is_verbose_option(word));
        let errors = if verbose {
            vec![connection_diagnostic(reached, host, port)]
        } else {
            Vec::new()
        };
        Some(::service_common::posix_shell_session::ProgramStreams {
            status: if reached.is_opened() {
                CONNECTED
            } else {
                NOT_CONNECTED
            },
            output,
            errors,
        })
    }
}

/// What a verbose invocation writes for the attempt: the two outcomes `nc` words — a connection
/// it made, and one it could not make — naming the address it was asked for.
fn connection_diagnostic(reached: GuestConnection, host: &str, port: u16) -> String {
    match reached {
        GuestConnection::Opened => {
            format!("Connection to {host} {port} port [tcp/*] succeeded!")
        }
        GuestConnection::Refused => format!("connect to {host} port {port} (tcp) failed: Connection refused"),
        GuestConnection::Dropped | GuestConnection::Unreachable => {
            format!("connect to {host} port {port} (tcp) failed: Connection timed out")
        }
    }
}

/// Whether `word` is the option that makes it report the attempt on standard error.
fn is_verbose_option(word: &str) -> bool {
    word == "--verbose"
        || (word.starts_with('-') && !word.starts_with("--") && word.contains('v'))
}

impl ::service_common::posix_shell_session::EnvironmentPrograms for GuestNetwork {
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        _files: &mut dyn ::service_common::posix_shell_session::ProgramFiles,
    ) -> Option<::service_common::posix_shell_session::ProgramOutcome> {
        if !CONNECT_PROGRAMS.contains(&name) {
            return None;
        }
        self.connected(arguments, None)
            .map(|streams| ::service_common::posix_shell_session::ProgramOutcome {
                status: streams.status,
                output: streams.output,
            })
    }

    fn run_with_input(
        &self,
        name: &str,
        arguments: &[String],
        standard_input: Option<&str>,
        _files: &mut dyn ::service_common::posix_shell_session::ProgramFiles,
    ) -> Option<::service_common::posix_shell_session::ProgramOutcome> {
        if !CONNECT_PROGRAMS.contains(&name) {
            return None;
        }
        self.connected(arguments, standard_input)
            .map(|streams| ::service_common::posix_shell_session::ProgramOutcome {
                status: streams.status,
                output: streams.output,
            })
    }

    fn run_invocation(
        &self,
        invocation: &::service_common::posix_shell_session::ProgramInvocation<'_>,
        _files: &mut dyn ::service_common::posix_shell_session::ProgramFiles,
    ) -> Option<::service_common::posix_shell_session::ProgramStreams> {
        if !CONNECT_PROGRAMS.contains(&invocation.name) {
            return None;
        }
        self.connected(invocation.arguments, invocation.standard_input)
    }

    /// The names this machine HAS that program under, answered without performing anything: a
    /// program running inside the guest starts the machine's programs as CHILDREN of its own,
    /// and a child is a command SEARCH before it is a run, so a guest that cannot say it has
    /// this program reports it as one that is not there
    /// ([`::service_common::posix_shell_session::EnvironmentPrograms::provides`]).
    fn provides(&self, name: &str) -> bool {
        let name = ::service_common::posix_shell_session::command_base_name(name);
        CONNECT_PROGRAMS.contains(&name)
    }
}

/// The addresses of the hosts a view holds, for a caller that reports what one machine can
/// reach — used by this crate's own tests and by nothing on the request path.
#[must_use]
pub fn reachable_addresses(view: &GuestNetworkView) -> BTreeMap<String, Vec<i32>> {
    view.hosts
        .iter()
        .flat_map(|reached| {
            let listening = reached.listening.clone();
            reached
                .addresses
                .clone()
                .into_iter()
                .map(move |address| (address, listening.clone()))
        })
        .collect()
}

/// A view over nothing, for a caller that performs a program in a guest with no network of its
/// own to ask about ([`Arc`] so a session can hold it).
#[must_use]
pub fn no_network() -> Arc<GuestNetworkView> {
    Arc::new(GuestNetworkView::default())
}

#[cfg(test)]
mod tests {
    use super::{
        published_network_sysctl_files, ReachableHost, EPHEMERAL_PORT_RANGE,
        EPHEMERAL_SOURCE_PORT, GUEST_EPHEMERAL_PORT_RANGE_PATH,
    };
    use ::std::collections::BTreeMap;

    /// One machine holding two interfaces, each answering at its own address: the one its
    /// launch attached and one attached beside it.
    fn reached() -> ReachableHost {
        ReachableHost {
            instance_id: "i-0123456789abcdef0".to_string(),
            vpc_id: "vpc-0123456789abcdef0".to_string(),
            subnet_id: "subnet-0123456789abcdef0".to_string(),
            acl_entries: None,
            network_interface_id: Some("eni-0000000000000first".to_string()),
            addresses: vec!["10.0.1.10".to_string(), "10.0.1.20".to_string()],
            interface_of_address: BTreeMap::from([
                ("10.0.1.10".to_string(), "eni-0000000000000first".to_string()),
                (
                    "10.0.1.20".to_string(),
                    "eni-000000000000second".to_string(),
                ),
            ]),
            dns_names: Vec::new(),
            listening: Vec::new(),
            listening_is_known: true,
            groups: Vec::new(),
            endpoints_on_path: Vec::new(),
            carries_packets: true,
            path_mtu_of_address: BTreeMap::new(),
            servers: BTreeMap::new(),
            files: BTreeMap::new(),
        }
    }

    /// RULE: a packet is observed at the interface that HOLDS the address it was sent to — "the
    /// ID of the network interface" of a record is the interface the traffic crossed — so each
    /// of a machine's interfaces answers for its own addresses, and an address none of them is
    /// held to answer at is accounted to the interface its launch attached.
    #[test]
    fn a_packet_arrives_at_the_interface_holding_its_destination_address() {
        // (case, the address the packets were sent to, the interface they arrived at)
        let cases: [(&str, &str, Option<&str>); 3] = [
            (
                "the address the launch's own interface answers at",
                "10.0.1.10",
                Some("eni-0000000000000first"),
            ),
            (
                "the address an interface attached beside it answers at",
                "10.0.1.20",
                Some("eni-000000000000second"),
            ),
            (
                "an address no interface of it is held to answer at",
                "10.0.1.30",
                Some("eni-0000000000000first"),
            ),
        ];
        let host = reached();
        for (case, address, expected) in cases {
            let at = host.interface_at(address);
            assert_eq!(
                at.as_deref(),
                expected,
                "case {case:?}: expected the flow at {address} to be observed on {expected:?}, \
                 got {at:?}"
            );
        }
    }

    /// RULE: the ephemeral port range the kernel publishes to a guest is the range the
    /// connections of that guest really come from — so the port this emulator reports a guest's
    /// own connection coming from is inside the range a program of that guest reads, and the
    /// file carries the two numbers the way the kernel writes them.
    #[test]
    fn the_published_port_range_holds_the_port_a_guests_connections_come_from() {
        let (low, high) = EPHEMERAL_PORT_RANGE;
        assert!(
            low < high,
            "case \"the published range\": expected a range, got {low}..{high}"
        );
        assert!(
            (low..=high).contains(&EPHEMERAL_SOURCE_PORT),
            "case \"the source port of a guest's own connection\": expected {EPHEMERAL_SOURCE_PORT} \
             inside the published range {low}..{high}"
        );
        let published = published_network_sysctl_files();
        let range = published
            .iter()
            .find(|(path, _)| path == GUEST_EPHEMERAL_PORT_RANGE_PATH)
            .map(|(_, contents)| contents.clone())
            .unwrap_or_default();
        assert_eq!(
            range,
            format!("{low}\t{high}\n"),
            "case \"the published file\": expected the two numbers the kernel writes, got \
             {range:?}"
        );
    }
}
