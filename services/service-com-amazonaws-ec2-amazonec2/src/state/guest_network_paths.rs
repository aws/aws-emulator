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
//!   ([`super::security_group_admission`]);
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
    EndpointPacketFilters, InspectedPacket, PacketVerdict,
};
use ::service_common::posix_shell_volume::StreamSink;

use super::guest_services::{GuestHttpResponse, GuestServer, served_by};
use super::security_group_admission::{group_admits_ingress, group_admits_outbound};
use super::{ComAmazonawsEc2Amazonec2State, InstanceStateName};
use crate::ops::types::SecurityGroup;

/// The protocol a connection a program opens carries, as a rule names it.
pub const CONNECTION_PROTOCOL: &str = "tcp";

/// The port a connection comes FROM, as the one offered to a firewall's criteria states it: a
/// client's own port is one the kernel picks out of the ephemeral range, and nothing of this
/// emulator's state decides which. It is in that range (the IANA dynamic range starts at
/// 49152), so a rule naming a SOURCE port range matches a connection the way it matches a
/// client's.
const EPHEMERAL_SOURCE_PORT: u16 = 49_152;

/// The id prefix a VPC endpoint carries, which is what makes a route's gateway target an
/// endpoint rather than a gateway (`com.amazonaws.ec2#CreateRouteRequest$VpcEndpointId` is
/// reported on the route as its `GatewayId`).
const VPC_ENDPOINT_ID_PREFIX: &str = "vpce-";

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
    /// The interface a packet arriving at it crosses — the `interface-id` a flow log record of
    /// that arrival names ([`super::flow_log_capture`]), and `None` for a machine this store
    /// holds no attached interface of.
    network_interface_id: Option<String>,
    /// The addresses its own interfaces answer at.
    addresses: Vec<String>,
    /// The DNS names the account's own resolver answers for it — the private DNS name its
    /// launch gave it, which is what a program inside another guest of the VPC reaches it by
    /// when it names the machine rather than its address (the Amazon-provided DNS server
    /// resolves those names inside the VPC).
    dns_names: Vec<String>,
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
    /// The SERVERS its guest is listening with, by port — what answers a request this view's
    /// machine makes to one of its addresses ([`served_by`]).
    servers: BTreeMap<i32, GuestServer>,
    /// The files its own storage holds, which is what those servers serve out of: a document
    /// one machine fetches from another is the document that machine's own program wrote.
    files: BTreeMap<String, String>,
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
    /// The ids of the security groups on that interface, which a rule naming another security
    /// group as its source matches on.
    source_group_ids: Vec<String>,
    /// Those groups as this store holds them, which is what decides whether a packet LEAVES.
    source_groups: Vec<SecurityGroup>,
    /// The ports the machine's own guest is listening on, for a connection it opens to itself.
    own_listening: Vec<i32>,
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
        self.reaches(reached, host, port)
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
    fn reached(&self, host: &str) -> Option<&ReachableHost> {
        self.hosts.iter().find(|reached| {
            reached.addresses.iter().any(|address| address == host)
                || reached.dns_names.iter().any(|name| name == host)
        })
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
    /// The one place an attempt of this machine is accounted to the interfaces it crossed, so a
    /// connection and a request made over one are observed alike
    /// ([`Self::record_attempt`]).
    fn reaches(&self, reached: &ReachableHost, host: &str, port: u16) -> GuestConnection {
        let outcome = self.path_of(reached, host, port);
        self.record_attempt(
            &Self::addressed(reached, host),
            port,
            outcome
                .ingress_admitted
                .and(reached.network_interface_id.clone()),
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
    /// already-resolved machine `reached`.
    ///
    /// The decisions are taken in the order the packet meets them: what the network between the
    /// two carries, then the groups on the interface it leaves, then the firewall endpoints the
    /// route sends it through, then the groups on the interface it arrives at, and last what is
    /// listening there.
    fn path_of(&self, reached: &ReachableHost, host: &str, port: u16) -> PathOutcome {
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
        let packet = InspectedPacket {
            protocol: CONNECTION_PROTOCOL.to_string(),
            source: self.source_address.clone(),
            source_port: EPHEMERAL_SOURCE_PORT,
            destination: host.to_string(),
            destination_port: port,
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
        let ingress_admitted = reached.groups.iter().any(|group| {
            group_admits_ingress(
                group,
                CONNECTION_PROTOCOL,
                port,
                &self.source_address,
                &self.source_group_ids,
            )
        });
        PathOutcome {
            connection: if ingress_admitted {
                listening_answer(&reached.listening, reached.listening_is_known, port)
            } else {
                GuestConnection::Dropped
            },
            carried: true,
            egress_admitted: true,
            ingress_admitted: Some(ingress_admitted),
        }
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
    /// `None` for an address no machine of this account has an answer for in this view — the
    /// machine the view belongs to included, whose own loopback is a request that never leaves
    /// it and is answered where that request is read ([`super::guest_http_client`]).
    #[must_use]
    pub fn served(&self, host: &str, port: u16, method: &str, path: &str) -> GuestFetch {
        let host = host.trim();
        let Some(reached) = self.reached(host) else {
            // Nothing of this account's own network has that address, so this view carries no
            // request to it at all — and the request's own packets are the flow the interface
            // they left observed, as they are for a connection to such an address
            // ([`Self::connect`]).
            self.record_attempt(host, port, None, self.left_the_interface(port));
            return GuestFetch::NotServed(GuestConnection::Unreachable);
        };
        match self.reaches(reached, host, port) {
            GuestConnection::Opened => match reached.servers.get(&i32::from(port)) {
                Some(server) => {
                    let answered = served_by(server, &reached.files, method, path);
                    // The machine that answered LOGGED the request, the way its server logs
                    // every request it answers ([`super::guest_services::request_logged`]) —
                    // recorded here and written into that machine's own storage once the
                    // program that made it is over, for the same reason the flow is
                    // ([`Self::record_attempt`]): this view is read while the store's guard is
                    // held and the program runs with it given up.
                    self.record_request_logged(reached, server, &answered, method, path);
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
                let mut addresses = vec![instance.private_ip.clone()];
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
                ReachableHost {
                    instance_id: instance.instance_id.clone(),
                    network_interface_id: self
                        .primary_network_interface_of_instance(&instance.instance_id)
                        .and_then(|interface| interface.network_interface_id.clone()),
                    addresses,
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
            source_groups: self.interface_groups(source),
            source_group_ids,
            own_listening: self.instance_guest_server_ports(instance_id),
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
            let Some(target) = route.gateway_id.as_deref() else {
                continue;
            };
            if !target.starts_with(VPC_ENDPOINT_ID_PREFIX)
                || !self.vpc_endpoints.contains_key(target)
                || crossed.iter().any(|held| held == target)
            {
                continue;
            }
            crossed.push(target.to_string());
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
    /// which is a server this emulator starts nothing for.
    fn connected(&self, arguments: &[String]) -> Option<::service_common::posix_shell_session::ProgramStreams> {
        if arguments.iter().any(|word| is_listen_option(word)) {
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
            output: Vec::new(),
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

/// Whether `word` is the option that makes the program LISTEN rather than connect.
fn is_listen_option(word: &str) -> bool {
    word == "--listen"
        || (word.starts_with('-') && !word.starts_with("--") && word.contains('l'))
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
        self.connected(arguments)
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
        self.connected(invocation.arguments)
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
