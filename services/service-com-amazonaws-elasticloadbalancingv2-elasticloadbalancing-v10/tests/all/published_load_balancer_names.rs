// SPDX-License-Identifier: CC0-1.0

//! The DNS NAMES one load balancer publishes, and what each of them resolves to — read both at
//! the seam every resolver of this emulator asks and over a real DNS exchange from inside it.
//!
//! RULE under test: **a load balancer publishes its own name (`LoadBalancer$DNSName`, "the
//! public DNS name of the load balancer") plus one name per Availability Zone it has a node in,
//! the zone's name prefixed to its own; its own name resolves to the addresses of EVERY node it
//! has, `<zone>.<name>` resolves to the addresses of the nodes in THAT zone alone, and
//! `<zone>.<name>` naming a zone the load balancer has no node in resolves to nothing, which a
//! resolver answers as the name that does not exist.** Which address a node answers at is its
//! `Scheme`'s: "the nodes of an Internet-facing load balancer have public IP addresses. … The
//! DNS name of an Internet-facing load balancer is publicly resolvable to the public IP
//! addresses of the nodes", while an internal one's "have only private IP addresses … publicly
//! resolvable to the private IP addresses of the nodes"
//! (`CreateLoadBalancerInput$Scheme`). The Smithy model describes no DNS at all, so the names
//! themselves are recorded behaviour; the ADDRESSES are read off the nodes this service places
//! in the account's EC2 inventory (`src/state/service_interfaces.rs`), never minted for an
//! answer.
//!
//! Nothing here is canned. Every load balancer is created through `CreateLoadBalancer`, its
//! nodes are read back out of the EC2 inventory that `DescribeNetworkInterfaces` answers from,
//! and the expectation of each row is computed from those records — so a name answered with an
//! address no node holds, or with the nodes of the wrong zone, fails.
//!
//! The rows span what the rule generalises over: the SCHEME that decides which address a node
//! answers at (an internal load balancer's private addresses, which differ per zone, and an
//! internet-facing one's public addresses), the FAMILY (`application` and `network`), how many
//! zones the load balancer has a node in (two and one), the spellings a resolver may be handed
//! one of those names in (fully qualified, in another case), the label of a zone of the account
//! the load balancer is NOT attached to, a label naming no zone at all, and the names of a load
//! balancer that has been deleted.
//!
//! The last test is the same rule over the WIRE, from where a client sits: a function of the
//! account reads the nameserver out of its own resolver configuration and exchanges one DNS
//! message with it for each name, so what is asserted is a real exchange — the response code, the
//! owner name of every answer and the addresses it carried — rather than a reading this emulator
//! agreed with itself.

use std::io::Write as _;
use std::net::IpAddr;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_ec2_amazonec2::ops::types as ec2_types;
use service_com_amazonaws_ec2_amazonec2::state as ec2;
use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use service_common::published_resource_names::PublishedResourceNameRegister;
use smithy_server_runtime::MultiServiceRouter;

use crate::alb_lambda_target_published_address::{activate_functions, lambda};
use crate::provisioning_loop::{action, call, p};

/// The VPC the rows' load balancers are placed in, and its range.
const VPC: &str = "vpc-0dc1b2c3d4e5f6071";
/// See [`VPC`].
const VPC_CIDR: &str = "10.90.0.0/16";

/// One subnet of that VPC: its id, its range and the Availability Zone it sits in. The third is
/// a subnet of the ACCOUNT no row attaches a load balancer to, so the zone it names is a real
/// zone the load balancer has no node in.
const SUBNETS: [(&str, &str, &str); 3] = [
    ("subnet-0dc1b2c3d4e5f6071", "10.90.1.0/24", "us-west-2a"),
    ("subnet-0dc1b2c3d4e5f6072", "10.90.2.0/24", "us-west-2b"),
    ("subnet-0dc1b2c3d4e5f6073", "10.90.3.0/24", "us-west-2c"),
];

/// A label of no Availability Zone at all, prefixed to a published name the way a zone's name
/// is: a name the load balancer publishes nothing under.
const NOT_A_ZONE: &str = "spare";

/// One row: the load balancer to create and which of [`SUBNETS`] it is attached to.
struct Row {
    case: &'static str,
    name: &'static str,
    /// `CreateLoadBalancer$Type`, from the model's `LoadBalancerTypeEnum`.
    lb_type: &'static str,
    /// `CreateLoadBalancer$Scheme`, from the model's `LoadBalancerSchemeEnum`.
    scheme: &'static str,
    /// The indices into [`SUBNETS`] the load balancer is placed in — one zone each.
    subnets: &'static [usize],
}

const ROWS: &[Row] = &[
    Row {
        case: "an internal application load balancer across two zones",
        name: "dns-alb-internal",
        lb_type: "application",
        scheme: "internal",
        subnets: &[0, 1],
    },
    Row {
        case: "an internet-facing application load balancer across the same two zones",
        name: "dns-alb-public",
        lb_type: "application",
        scheme: "internet-facing",
        subnets: &[0, 1],
    },
    Row {
        case: "an internal network load balancer in one zone",
        name: "dns-nlb-internal",
        lb_type: "network",
        scheme: "internal",
        subnets: &[0],
    },
];

/// One created load balancer of a row: its ARN, the name it published and the addresses its
/// nodes answer at, per zone.
struct Published {
    arn: String,
    /// What `CreateLoadBalancer` reported as `DNSName`.
    dns_name: String,
    /// The zone name and the addresses of the nodes in it, in the order the row's subnets are
    /// listed.
    zones: Vec<(String, Vec<IpAddr>)>,
}

impl Published {
    /// The NAME inside the published value — what a RESOLVER is asked — without the port the
    /// plane answers on, which the published value carries beside it
    /// (`src/state/load_balancer_endpoint.rs`).
    fn name(&self) -> &str {
        service_common::data_plane_addressing::host_only(&self.dns_name)
    }

    /// Every address a node of this load balancer answers at, as its own name resolves to them:
    /// IPv4 first, as a resolver that prefers it answers, and each address once.
    fn all_addresses(&self) -> Vec<IpAddr> {
        let mut addresses: Vec<IpAddr> = Vec::new();
        for (_zone, held) in &self.zones {
            for address in held {
                if !addresses.contains(address) {
                    addresses.push(*address);
                }
            }
        }
        sorted(addresses)
    }
}

/// `addresses` in the order a resolver answers them, which is the order the register answers
/// with: IPv4 before IPv6, then by the address itself.
fn sorted(mut addresses: Vec<IpAddr>) -> Vec<IpAddr> {
    addresses.sort_by_key(|address| (address.is_ipv6(), address.to_string()));
    addresses
}

/// Seed the account's EC2 inventory with the VPC and the three subnets of [`SUBNETS`], through
/// the inventory's own records, so a load balancer placed in them really has somewhere for its
/// nodes to go.
fn seed_network(engine: &Arc<engine::InMemoryEngine>) {
    let state = ec2::service_state(&**engine).expect("the shared engine holds an EC2 inventory");
    let mut store = state.lock();
    store.vpcs.insert(
        VPC.to_string(),
        ec2_types::Vpc {
            vpc_id: Some(VPC.to_string()),
            cidr_block: Some(VPC_CIDR.to_string()),
            ..ec2_types::Vpc::default()
        },
    );
    for (subnet_id, cidr, zone) in SUBNETS {
        store.subnets.insert(
            subnet_id.to_string(),
            ec2_types::Subnet {
                subnet_id: Some(subnet_id.to_string()),
                vpc_id: Some(VPC.to_string()),
                cidr_block: Some(cidr.to_string()),
                availability_zone: Some(zone.to_string()),
                ..ec2_types::Subnet::default()
            },
        );
    }
}

/// The addresses the load balancer `arn`'s own nodes in `subnet_id` answer at, read off the
/// account's EC2 inventory: the public address of each node for a load balancer whose nodes
/// carry one, and the private address of each otherwise.
///
/// Read through the inventory itself — the records `DescribeNetworkInterfaces` answers with —
/// so a row's expectation is the account's own account of its interfaces.
fn node_addresses(
    engine: &Arc<engine::InMemoryEngine>,
    description: &str,
    subnet_id: &str,
    public_nodes: bool,
) -> Vec<IpAddr> {
    let state = ec2::service_state(&**engine).expect("the shared engine holds an EC2 inventory");
    let store = state.lock();
    let mut addresses: Vec<IpAddr> = Vec::new();
    for interface in store.network_interfaces.values() {
        if interface.subnet_id.as_deref() != Some(subnet_id)
            || interface.description.as_deref() != Some(description)
            || interface.requester_id.as_deref() != Some(elb::service_interfaces::SERVICE_REQUESTER)
        {
            continue;
        }
        let held = match public_nodes {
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
    sorted(addresses)
}

/// Create the load balancer `row` names and answer what it published, with the addresses of its
/// nodes per zone read back out of the EC2 inventory.
async fn create(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    row: &Row,
) -> Published {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", row.name));
    form.push(p("Type", row.lb_type));
    form.push(p("Scheme", row.scheme));
    for (index, subnet) in row.subnets.iter().enumerate() {
        form.push(p(
            &format!("Subnets.member.{}", index + 1),
            SUBNETS[*subnet].0,
        ));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected CreateLoadBalancer to be served, got {} body {}",
        row.case, reply.status, reply.body
    );
    let arn = reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {:?}: no LoadBalancerArn in {}", row.case, reply.body));
    let dns_name = reply
        .text("DNSName")
        .unwrap_or_else(|| panic!("case {:?}: no DNSName in {}", row.case, reply.body));
    // How the inventory describes an interface of THIS load balancer, so a row reads back its
    // own nodes and never another row's.
    let description = format!(
        "ELB {}/{}/{}",
        match row.lb_type {
            "network" => "net",
            "gateway" => "gwy",
            _other => "app",
        },
        row.name,
        arn.rsplit('/')
            .next()
            .expect("the ARN carries the load balancer's id"),
    );
    let public_nodes = row.scheme == "internet-facing";
    let zones: Vec<(String, Vec<IpAddr>)> = row
        .subnets
        .iter()
        .map(|index| {
            let (subnet_id, _cidr, zone) = SUBNETS[*index];
            (
                zone.to_string(),
                node_addresses(engine, &description, subnet_id, public_nodes),
            )
        })
        .collect();
    for (zone, addresses) in &zones {
        assert!(
            !addresses.is_empty(),
            "case {:?}: expected the inventory to hold a node of {dns_name} in {zone}",
            row.case
        );
    }
    Published {
        arn,
        dns_name,
        zones,
    }
}

/// The register every resolver of this emulator answers a published name out of.
fn published_names(engine: &Arc<engine::InMemoryEngine>) -> PublishedResourceNameRegister {
    PublishedResourceNameRegister::of(&**engine).expect("the engine vends the register")
}

/// RULE: a load balancer's own name resolves to every node it has, each zonal name to the nodes
/// of that zone alone, and a zonal name of a zone it has no node in to nothing.
#[tokio::test]
async fn each_published_name_resolves_to_the_nodes_it_names() {
    let (router, engine) = crate::lambda_health_check_verdict_reasons::emulator();
    seed_network(&engine);
    let register = published_names(&engine);
    for row in ROWS {
        let published = create(&router, &engine, row).await;
        let name = published.dns_name.as_str();

        // The load balancer's own name: every node it has. Both spellings of the published
        // value name it — the value the control plane answered, which carries the port the
        // plane answers on, and the NAME inside it, which is what a resolver is asked.
        for spelling in [name, published.name()] {
            let answered = register.addresses_of(spelling);
            assert_eq!(
                answered,
                published.all_addresses(),
                "case {:?}: expected {spelling} to resolve to every node of the load balancer, \
                 got {answered:?}",
                row.case
            );
        }

        // Each zone's own name: the nodes in that zone, whichever spelling it is asked in.
        for (zone, addresses) in &published.zones {
            for spelling in [
                format!("{zone}.{name}"),
                format!("{zone}.{name}."),
                format!("{zone}.{name}").to_ascii_uppercase(),
            ] {
                let answered = register.addresses_of(&spelling);
                assert_eq!(
                    &answered, addresses,
                    "case {:?}: expected {spelling} to resolve to the nodes in {zone} \
                     ({addresses:?}), got {answered:?}",
                    row.case
                );
            }
        }

        // A zone of the account the load balancer has no node in, and a label naming no zone at
        // all: nothing is published under either.
        let unattached: Vec<String> = SUBNETS
            .iter()
            .map(|(_subnet, _cidr, zone)| (*zone).to_string())
            .filter(|zone| !published.zones.iter().any(|(held, _)| held == zone))
            .chain(std::iter::once(NOT_A_ZONE.to_string()))
            .collect();
        for label in unattached {
            let asked = format!("{label}.{name}");
            let answered = register.addresses_of(&asked);
            assert!(
                answered.is_empty(),
                "case {:?}: expected {asked} to resolve to nothing, got {answered:?}",
                row.case
            );
        }
    }
}

/// RULE (the other end of it): the names a load balancer published resolve to nothing once the
/// load balancer is gone — the register answers out of the store, so a delete withdraws every
/// name with the resource.
#[tokio::test]
async fn a_deleted_load_balancers_names_resolve_to_nothing() {
    let (router, engine) = crate::lambda_health_check_verdict_reasons::emulator();
    seed_network(&engine);
    let register = published_names(&engine);
    let row = &ROWS[0];
    let published = create(&router, &engine, row).await;
    let name = published.dns_name.clone();
    let zonal = format!("{}.{name}", published.zones[0].0);
    assert!(
        !register.addresses_of(&name).is_empty() && !register.addresses_of(&zonal).is_empty(),
        "case {:?}: the created load balancer must publish both names first",
        row.case
    );

    let mut form = action("DeleteLoadBalancer");
    form.push(p("LoadBalancerArn", &published.arn));
    let reply = call(&router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected DeleteLoadBalancer to be served, got {} body {}",
        row.case, reply.status, reply.body
    );
    for asked in [name.as_str(), zonal.as_str()] {
        let answered = register.addresses_of(asked);
        assert!(
            answered.is_empty(),
            "case {:?}: expected {asked} to resolve to nothing once the load balancer is \
             deleted, got {answered:?}",
            row.case
        );
    }
}

/// The handler the relay runs: it reads the NAMESERVER out of the resolver configuration every
/// POSIX environment publishes — the only conforming way a program asks a question of its own —
/// and exchanges one DNS message with it for each name the event lists, reporting the response
/// code and the records the answer carried.
///
/// Everything is framed and read here, by the client, so what the rows assert is a real
/// exchange; an error the sandbox raised is reported instead of a reply, so an assertion can
/// quote the refusal it saw.
const RELAY_SOURCE: &str = r#"
import socket
import struct

# How long one exchange waits for its reply. Generous for an answer served in this same
# process, and nothing here measures a span: the invocation's own Timeout bounds every wait.
WAIT = 30

# The port DNS is served at.
DNS_PORT = 53

# Where a POSIX environment publishes its resolver configuration.
RESOLV_CONF = "/etc/resolv.conf"


def _nameserver():
    with open(RESOLV_CONF, "r") as published:
        for line in published:
            fields = line.split()
            if len(fields) >= 2 and fields[0] == "nameserver":
                return fields[1]
    raise OSError("the resolver configuration names no nameserver")


def _name_bytes(name):
    labels = [label for label in name.rstrip(".").split(".") if label]
    return b"".join(bytes([len(label)]) + label.encode("ascii") for label in labels) + b"\x00"


def _query(name, kind, qid):
    return (
        struct.pack(">HHHHHH", qid, 0x0100, 1, 0, 0, 0)
        + _name_bytes(name)
        + struct.pack(">HH", kind, 1)
    )


def _read_name(data, at):
    labels = []
    while True:
        length = data[at]
        if length == 0:
            at += 1
            break
        if length & 0xC0 == 0xC0:
            pointer = ((length & 0x3F) << 8) | data[at + 1]
            labels.extend(_read_name(data, pointer)[0])
            at += 2
            break
        at += 1
        labels.append(data[at : at + length].decode("ascii"))
        at += length
    return labels, at


def _value(data, kind, start, length):
    if kind == 1:
        return ".".join(str(octet) for octet in data[start : start + 4])
    if kind == 28:
        groups = [data[at] * 256 + data[at + 1] for at in range(start, start + 16, 2)]
        return ":".join("%04x" % group for group in groups)
    if kind in (2, 5, 12):
        return ".".join(_read_name(data, start)[0])
    return data[start : start + length].hex()


def _records(data, at, count):
    read = []
    for _ in range(count):
        name, at = _read_name(data, at)
        kind = int.from_bytes(data[at : at + 2], "big")
        length = int.from_bytes(data[at + 8 : at + 10], "big")
        start = at + 10
        at = start + length
        read.append({"name": ".".join(name), "type": kind, "value": _value(data, kind, start, length)})
    return read, at


def _asked(name, kind, qid):
    try:
        server = _nameserver()
    except OSError as failed:
        return {"ok": False, "error": "%s: %s" % (type(failed).__name__, failed)}
    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    sock.settimeout(WAIT)
    try:
        sock.sendto(_query(name, kind, qid), (server, DNS_PORT))
        reply = sock.recvfrom(4096)[0]
    except OSError as failed:
        return {"ok": False, "error": "%s: %s" % (type(failed).__name__, failed)}
    finally:
        sock.close()
    at = 12
    for _ in range(int.from_bytes(reply[4:6], "big")):
        at = _read_name(reply, at)[1] + 4
    answers, at = _records(reply, at, int.from_bytes(reply[6:8], "big"))
    authority, _at = _records(reply, at, int.from_bytes(reply[8:10], "big"))
    return {
        "ok": True,
        "server": server,
        "rcode": reply[3] & 0x0F,
        "answers": answers,
        "authority": authority,
    }


def handler(event, context):
    return {
        "replies": [
            _asked(probe["name"], int(probe["type"]), 0x5c0 + index)
            for index, probe in enumerate(event.get("probes", []))
        ]
    }
"#;

/// The name of the relay, and what it is created with.
const RELAY: &str = "dns-name-relay";
/// See [`RELAY`].
const RELAY_ROLE: &str = "arn:aws:iam::000000000000:role/dns-name-relay";
/// See [`RELAY`].
const RELAY_RUNTIME: &str = "python3.12";
/// See [`RELAY`]. The entry point of the package written below.
const RELAY_HANDLER: &str = "lambda_function.handler";
/// See [`RELAY`]. Generous: nothing here measures a span, and this is the only bound on the
/// handler's own waits.
const RELAY_TIMEOUT: u64 = 60;

/// The record type the probes ask for and the response codes they are answered with, as RFC
/// 1035 §3.2.2 and §4.1.1 number them.
const TYPE_A: u64 = 1;
/// See [`TYPE_A`]: the type of the record a negative answer carries in its authority section.
const TYPE_SOA: u64 = 6;
/// See [`TYPE_A`].
const RCODE_NOERROR: u64 = 0;
/// See [`TYPE_A`].
const RCODE_NXDOMAIN: u64 = 3;

/// A .zip deployment package holding [`RELAY_SOURCE`], written in memory the way a caller
/// uploads one.
fn relay_package() -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        writer
            .write_all(RELAY_SOURCE.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// Create the relay through Lambda's own API, ready to be invoked.
async fn create_relay(router: &MultiServiceRouter, engine: &Arc<engine::InMemoryEngine>) {
    let (status, created) = lambda(
        router,
        "POST",
        "/2015-03-31/functions",
        json!({
            "FunctionName": RELAY,
            "Role": RELAY_ROLE,
            "Runtime": RELAY_RUNTIME,
            "Handler": RELAY_HANDLER,
            "Timeout": RELAY_TIMEOUT,
            "Code": { "ZipFile": aws_smithy_types::base64::encode(relay_package()) },
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup CreateFunction: expected 201, got {status} {created}"
    );
    // The activation span Lambda owes a freshly created function, placed rather than slept for.
    activate_functions(engine);
}

/// Ask the relay for each name in `names` and answer the reply it reported for each.
async fn relayed(router: &MultiServiceRouter, case: &str, names: &[String]) -> Vec<Value> {
    let probes: Vec<Value> = names
        .iter()
        .map(|name| json!({ "name": name, "type": TYPE_A }))
        .collect();
    let (status, answered) = lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{RELAY}/invocations"),
        json!({ "probes": probes }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the invocation to be served, got {status} {answered}"
    );
    assert!(
        answered.get("errorMessage").is_none(),
        "case {case:?}: expected the handler to run to completion, got {answered}"
    );
    let replies: Vec<Value> = answered["replies"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected one reply per probe, got {answered}"))
        .clone();
    assert_eq!(
        replies.len(),
        names.len(),
        "case {case:?}: expected one reply per probe, got {answered}"
    );
    for reply in &replies {
        assert_eq!(
            reply["ok"].as_bool(),
            Some(true),
            "case {case:?}: expected the relay to exchange the query rather than fail before it \
             is sent, got {reply}"
        );
    }
    replies
}

/// The `A` records one reply carried, as `(owner name, address)` pairs.
fn answered_addresses(reply: &Value) -> Vec<(String, String)> {
    reply["answers"]
        .as_array()
        .map(|records| {
            records
                .iter()
                .filter(|record| record["type"].as_u64() == Some(TYPE_A))
                .map(|record| {
                    (
                        record["name"].as_str().unwrap_or_default().to_string(),
                        record["value"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The owner names of the `SOA` records one reply carried in its AUTHORITY section.
fn authority_owners(reply: &Value) -> Vec<String> {
    reply["authority"]
        .as_array()
        .map(|records| {
            records
                .iter()
                .filter(|record| record["type"].as_u64() == Some(TYPE_SOA))
                .map(|record| record["name"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// RULE over the WIRE: a program inside this emulator that resolves a load balancer's zonal
/// names through the nameserver its environment publishes is answered the nodes of that zone, and
/// the name that does not exist for a zone the load balancer has no node in.
///
/// The names are built from the NAME inside the published value, because that is what a resolver
/// is asked: the published value carries the port the plane answers on beside it
/// (`src/state/load_balancer_endpoint.rs`), and a port is no part of a DNS name.
#[tokio::test]
async fn a_relay_resolves_each_published_name_over_dns() {
    let (router, engine) = crate::lambda_health_check_verdict_reasons::emulator();
    seed_network(&engine);
    create_relay(&router, &engine).await;
    // The internal load balancer of the table: its nodes carry the private address of their own
    // subnet, so an answer limited to one zone is visibly limited to it.
    let row = &ROWS[0];
    let published = create(&router, &engine, row).await;
    let name = published.name();

    // The load balancer's OWN name and every zonal name beside it, in one invocation: its own
    // name, each zone it has a node in, the zone of the account it has none in, and a label
    // naming no zone.
    let mut asked: Vec<String> = vec![name.to_string()];
    let mut expected: Vec<(&str, Vec<IpAddr>)> = vec![(
        "the load balancer's own published name",
        published.all_addresses(),
    )];
    for (zone, addresses) in &published.zones {
        asked.push(format!("{zone}.{name}"));
        expected.push(("the name of a zone it has a node in", addresses.clone()));
    }
    let unattached = SUBNETS[2].2;
    asked.push(format!("{unattached}.{name}"));
    expected.push(("the name of a zone it has no node in", Vec::new()));
    asked.push(format!("{NOT_A_ZONE}.{name}"));
    expected.push(("a label naming no zone at all", Vec::new()));

    let replies = relayed(&router, row.case, &asked).await;
    // The zone the load balancer's names sit in — its published name without the first label,
    // which names the load balancer itself — is the authority a negative answer cites.
    let regional_zone = name
        .split_once('.')
        .map_or(name, |(_label, zone)| zone)
        .to_string();
    for ((name_asked, reply), (case, addresses)) in asked.iter().zip(&replies).zip(&expected) {
        let answered = answered_addresses(reply);
        let code = reply["rcode"].as_u64();
        match addresses.is_empty() {
            // A name nothing is published under does not exist, carries no answer, and cites
            // the zone the load balancer's own name sits in as the authority that says so.
            true => {
                assert_eq!(
                    code,
                    Some(RCODE_NXDOMAIN),
                    "case {case:?} ({name_asked}): expected response code {RCODE_NXDOMAIN}, got \
                     {reply}"
                );
                assert!(
                    answered.is_empty(),
                    "case {case:?} ({name_asked}): expected no answer record, got {answered:?}"
                );
                let owners = authority_owners(reply);
                assert_eq!(
                    owners,
                    vec![regional_zone.clone()],
                    "case {case:?} ({name_asked}): expected the authority section to carry the \
                     SOA of {regional_zone}, got {reply}"
                );
            }
            false => {
                assert_eq!(
                    code,
                    Some(RCODE_NOERROR),
                    "case {case:?} ({name_asked}): expected response code {RCODE_NOERROR}, got \
                     {reply}"
                );
                let carried: Vec<String> =
                    answered.iter().map(|(_owner, value)| value.clone()).collect();
                let wanted: Vec<String> =
                    addresses.iter().map(std::string::ToString::to_string).collect();
                assert_eq!(
                    carried, wanted,
                    "case {case:?} ({name_asked}): expected the addresses {wanted:?}, got \
                     {answered:?}"
                );
                for (owner, _value) in &answered {
                    assert_eq!(
                        owner.to_ascii_lowercase(),
                        name_asked.to_ascii_lowercase(),
                        "case {case:?} ({name_asked}): expected every answer to be owned by the \
                         name asked about, got {answered:?}"
                    );
                }
            }
        }
    }
}
