// SPDX-License-Identifier: CC0-1.0

//! WHERE a replication group's nodes and roles are PUBLISHED, and what the DNS of the VPC they
//! were placed in answers for their names.
//!
//! RULE: every endpoint a cache publishes is an ADDRESS a connection to that endpoint is accepted
//! at, dialled exactly as it was published — this emulator's own address in the loopback block its
//! listeners are bound on — and never a hostname composed in a zone no resolver on this machine
//! answers, which would be an endpoint no client could reach. Each MEMBER of a group is published
//! at the address its own socket is reached at (`NodeGroupMember$ReadEndpoint`), one per node; each
//! ROLE of a cluster mode disabled group placed in a VPC of the account is published at an address
//! of that role's own (`NodeGroup$PrimaryEndpoint` / `NodeGroup$ReaderEndpoint`), which belongs to
//! the group rather than to a member and is answered by whichever member holds the role when a
//! connection is opened.
//!
//! What the group's NAMES are for is the resolver of the VPC it was placed in: a node's own name
//! answers with the private address that node's interface holds there — one `A` record per node,
//! inside the CIDR of the subnet of the Availability Zone the node sits in
//! (`NodeGroupMember$PreferredAvailabilityZone`, "the name of the Availability Zone in which the
//! node is located") — and the writer name answers the address of the member holding the primary
//! role while the reader name answers the addresses a read is served from, so what each resolves to
//! follows the roles the group holds NOW. A name under a group's own zone that names no node of it
//! does not exist, a name under no group's zone is not this service's to answer, and a group a
//! delete has begun on names nothing at all.
//!
//! The rows span what the rule generalises over: how many members a group has (one, two, three),
//! whether automatic failover and Multi-AZ are asked for, which Availability Zones the members
//! land in, and whether the group was placed in a VPC of the account at all — a group in no VPC
//! is named by no resolver of this emulator, and its role endpoints carry the address of the
//! member holding the role.
//!
//! Every assertion goes over a wire or through a register another crate reads: the control-plane
//! reads are `awsQuery` requests through the production router, the node addresses and the subnet
//! CIDRs are read through Amazon EC2's OWN `DescribeNetworkInterfaces` / `DescribeSubnets`, the
//! in-VPC answers come out of the register the DNS of a VPC resolves a resource name through
//! (`service_common::vpc_resource_names`), and a session is opened on the published endpoint
//! itself. Nothing sleeps for a span: the group is waited for by LOOKING AGAIN at its status.

use std::collections::{BTreeMap, BTreeSet};
use std::net::Ipv4Addr;
use std::time::Duration;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;
use service_common::vpc_resource_names::{InVpcNameAnswer, VpcResourceNameRegister};
use state::vpc_cache_node_names::{group_zone, node_host_in, role_host_in, READER_LABEL, WRITER_LABEL};

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, dialed_in_vpc_from, Resp};
use crate::harness::{
    every_pending_change_due_in, params, poll_replication_group_available, poll_until, Emulator,
    Reply, REGION, TEST_NODE_TYPE,
};
use service_com_amazonaws_elasticache_amazonelasticachev9::state::ec2_cache_node_interfaces::{
    interface_description, CACHE_INTERFACE_REQUESTER,
};

/// The cache subnet group the placed groups of this suite sit in.
const SUBNET_GROUP: &str = "node-name-subnets";

/// One row: the group to stand up and what it has to publish.
struct Row {
    case: &'static str,
    /// The `ReplicationGroupId` it is created with.
    id: &'static str,
    /// What the create sends beside the identity, the node type and the engine.
    extra: &'static [(&'static str, &'static str)],
    /// Whether the group is placed in [`SUBNET_GROUP`], which puts it in the account's VPC.
    placed: bool,
    /// How many member clusters the group runs.
    members: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "three members with automatic failover across two zones",
        id: "node-name-three",
        extra: &[
            ("NumCacheClusters", "3"),
            ("AutomaticFailoverEnabled", "true"),
            ("MultiAZEnabled", "true"),
        ],
        placed: true,
        members: 3,
    },
    Row {
        case: "two members with automatic failover",
        id: "node-name-two",
        extra: &[("NumCacheClusters", "2"), ("AutomaticFailoverEnabled", "true")],
        placed: true,
        members: 2,
    },
    Row {
        case: "a single member, which has no replica to read from",
        id: "node-name-one",
        extra: &[("NumCacheClusters", "1")],
        placed: true,
        members: 1,
    },
    Row {
        case: "a group in no VPC of the account",
        id: "node-name-vpc-less",
        extra: &[("NumCacheClusters", "2"), ("AutomaticFailoverEnabled", "true")],
        placed: false,
        members: 2,
    },
];

/// What one member of a group reports, as this suite reads it off the control plane's answer.
#[derive(Debug, Clone)]
struct Member {
    cache_cluster_id: String,
    cache_node_id: String,
    zone: String,
    role: String,
    /// `NodeGroupMember$ReadEndpoint$Address`: the endpoint a client reads this node through.
    read_endpoint: String,
    /// The port that endpoint carries.
    read_port: String,
}

/// The members `DescribeReplicationGroups` reports, in the order it reports them.
///
/// Every member of a cluster mode disabled group carries all five values once the group is
/// available, which is the moment a client takes them.
fn members_of(case: &str, reply: &Reply) -> Vec<Member> {
    let columns = [
        "NodeGroupMember/CacheClusterId",
        "NodeGroupMember/CacheNodeId",
        "NodeGroupMember/PreferredAvailabilityZone",
        "NodeGroupMember/CurrentRole",
        "NodeGroupMember/ReadEndpoint/Address",
        "NodeGroupMember/ReadEndpoint/Port",
    ]
    .map(|path| reply.all(path));
    let reported = columns[0].len();
    for (path, column) in [
        "CacheNodeId",
        "PreferredAvailabilityZone",
        "CurrentRole",
        "ReadEndpoint/Address",
        "ReadEndpoint/Port",
    ]
    .iter()
    .zip(columns.iter().skip(1))
    {
        assert_eq!(
            column.len(),
            reported,
            "case {case:?}: every member must report {path}, got {column:?} for {reported} \
             members in {}",
            reply.body
        );
    }
    (0..reported)
        .map(|index| Member {
            cache_cluster_id: columns[0][index].to_string(),
            cache_node_id: columns[1][index].to_string(),
            zone: columns[2][index].to_string(),
            role: columns[3][index].to_string(),
            read_endpoint: columns[4][index].to_string(),
            read_port: columns[5][index].to_string(),
        })
        .collect()
}

/// Create the group of `row`, make the transition the clock owes it due, and read it back until
/// it reports itself `available` — the moment a client takes its endpoints.
async fn available_group(emulator: &Emulator, row: &Row) -> Reply {
    let mut request = params(&[
        ("ReplicationGroupId", row.id),
        ("ReplicationGroupDescription", "a group of this suite"),
        ("CacheNodeType", TEST_NODE_TYPE),
        ("Engine", "redis"),
    ]);
    request.extend(params(row.extra));
    if row.placed {
        request.extend(params(&[("CacheSubnetGroupName", SUBNET_GROUP)]));
    }
    let created = emulator.call("CreateReplicationGroup", &request).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: CreateReplicationGroup must answer 200, got {} {}",
        row.case, created.status, created.body
    );
    every_pending_change_due_in(emulator, Duration::ZERO);
    poll_replication_group_available(emulator, row.case, row.id).await
}

/// The private address the interface this service placed for one node holds in the account's
/// VPC, read through `ec2:DescribeNetworkInterfaces` — the service that owns interfaces.
async fn interface_addresses(emulator: &Emulator) -> BTreeMap<String, Ipv4Addr> {
    let placed_by_elasticache = ::aws_sdk_ec2::types::Filter::builder()
        .name("requester-id")
        .values(CACHE_INTERFACE_REQUESTER)
        .build();
    let described = emulator
        .ec2(REGION)
        .describe_network_interfaces()
        .filters(placed_by_elasticache)
        .send()
        .await
        .expect("EC2 must report the account's network interfaces");
    described
        .network_interfaces()
        .iter()
        .filter_map(|interface| {
            Some((
                interface.description()?.to_string(),
                interface.private_ip_address()?.parse().ok()?,
            ))
        })
        .collect()
}

/// The CIDR block of each subnet the placed groups sit in, by Availability Zone, read through
/// `ec2:DescribeSubnets` — only the subnets of [`SUBNET_GROUP`], which are the subnets a node of
/// a group placed in it is given an address out of.
async fn subnet_cidrs(
    emulator: &Emulator,
    subnets: &[String],
) -> BTreeMap<String, (Ipv4Addr, u32)> {
    let described = emulator
        .ec2(REGION)
        .describe_subnets()
        .send()
        .await
        .expect("EC2 must report the account's subnets");
    described
        .subnets()
        .iter()
        .filter(|subnet| {
            subnet
                .subnet_id()
                .is_some_and(|id| subnets.iter().any(|wanted| wanted == id))
        })
        .filter_map(|subnet| {
            let (base, prefix) = subnet.cidr_block()?.split_once('/')?;
            Some((
                subnet.availability_zone()?.to_string(),
                (base.parse().ok()?, prefix.parse().ok()?),
            ))
        })
        .collect()
}

/// Whether `address` lies inside the CIDR `base`/`prefix`.
fn inside(address: Ipv4Addr, (base, prefix): (Ipv4Addr, u32)) -> bool {
    let mask = match prefix {
        0 => 0,
        bits => u32::MAX << (32 - bits.min(32)),
    };
    u32::from(address) & mask == u32::from(base) & mask
}

/// What the DNS of the VPC `vpc_id` answers for `name`, out of the register the resolvers of
/// this emulator read a resource name through.
fn answered(emulator: &Emulator, vpc_id: &str, name: &str) -> Option<InVpcNameAnswer> {
    VpcResourceNameRegister::of(&**emulator.engine())
        .expect("the engine vends the register of in-VPC resource names")
        .answer(vpc_id, name)
}

/// The addresses `name` answers with inside `vpc_id`, and an empty list for a name that answers
/// with none at all.
fn resolved(emulator: &Emulator, case: &str, vpc_id: &str, name: &str) -> Vec<Ipv4Addr> {
    match answered(emulator, vpc_id, name) {
        Some(InVpcNameAnswer::Addresses(addresses)) => addresses,
        other => panic!(
            "case {case:?}: the VPC's resolver must answer {name} with the addresses of the \
             node(s) it names, got {other:?}"
        ),
    }
}

/// Stand up the cache subnet group every placed row sits in, and answer the VPC it is in beside
/// the subnets it holds.
async fn placement(emulator: &Emulator) -> (String, Vec<String>) {
    let reported = emulator.account_subnets().await;
    let vpc = reported
        .first()
        .map(|subnet| subnet.vpc.clone())
        .expect("the account must have a subnet to place a group in");
    let subnets = account_subnet_ids(emulator).await;
    let held: Vec<String> = subnets[..2].to_vec();
    let created = emulator
        .call(
            "CreateCacheSubnetGroup",
            &subnet_group_params(
                SUBNET_GROUP,
                "the subnets the groups of this suite sit in",
                &held,
            ),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateCacheSubnetGroup must answer 200, got {} {}",
        created.status, created.body
    );
    (vpc, held)
}

#[tokio::test]
async fn every_node_of_a_group_in_a_vpc_is_published_at_an_address_and_named_by_its_resolver() {
    let emulator = Emulator::new();
    let (vpc, subnets) = placement(&emulator).await;
    let cidrs = subnet_cidrs(&emulator, &subnets).await;
    // Every address any node of the account answers at, so no two nodes of any group share one.
    let mut across: BTreeMap<Ipv4Addr, String> = BTreeMap::new();

    for row in ROWS {
        let described = available_group(&emulator, row).await;
        let members = members_of(row.case, &described);
        assert_eq!(
            members.len(),
            row.members,
            "case {:?}: the group must report {} member(s), got {members:?}",
            row.case,
            row.members
        );
        if !row.placed {
            // The boundary of the rule: a group in no VPC of the account is named by no resolver
            // of this emulator, so it keeps the address its own socket answers on.
            for member in &members {
                let parsed: ::std::net::IpAddr = member.read_endpoint.parse().unwrap_or_else(|_| {
                    panic!(
                        "case {:?}: a group in no VPC must publish the address its socket answers \
                         on, got {:?}",
                        row.case, member.read_endpoint
                    )
                });
                assert!(
                    parsed.is_loopback(),
                    "case {:?}: a group in no VPC must publish an address of the interface this \
                     emulator's listeners are bound on, got {:?}",
                    row.case,
                    member.read_endpoint
                );
            }
            continue;
        }

        let zone = emulator.with_state(|store| {
            group_zone(
                store
                    .replication_groups
                    .get(row.id)
                    .expect("the group this suite created is stored"),
            )
        });
        let placed = interface_addresses(&emulator).await;
        let mut by_member: BTreeMap<String, Ipv4Addr> = BTreeMap::new();
        let mut names: BTreeSet<String> = BTreeSet::new();

        for member in &members {
            let what = format!("{}'s read endpoint", member.cache_cluster_id);
            // An ADDRESS of this emulator's own, never a hostname of this service's composing:
            // a client dials exactly what it was handed, and no resolver on this machine
            // answers such a name.
            let published: ::std::net::IpAddr =
                member.read_endpoint.parse().unwrap_or_else(|_| {
                    panic!(
                        "case {:?}: {what} must be an address a connection to that node is \
                         accepted at, got {:?}",
                        row.case, member.read_endpoint
                    )
                });
            assert!(
                published.is_loopback(),
                "case {:?}: {what} must be an address of the interface this emulator's \
                 listeners are bound on, got {:?}",
                row.case,
                member.read_endpoint
            );
            assert!(
                names.insert(member.read_endpoint.clone()),
                "case {:?}: {what} is {:?}, which another member already publishes",
                row.case,
                member.read_endpoint
            );

            // The node's own NAME inside the VPC is what that VPC's resolver answers, with
            // exactly ONE address: the one this node's own interface holds, inside the subnet
            // of the zone the node sits in.
            let node_name = node_host_in(&zone, &member.cache_cluster_id, &member.cache_node_id);
            let answers = resolved(&emulator, row.case, &vpc, &node_name);
            assert_eq!(
                answers.len(),
                1,
                "case {:?}: {node_name} must answer with exactly one address, got {answers:?}",
                row.case
            );
            let address = answers[0];
            let held = placed
                .get(&interface_description(
                    &member.cache_cluster_id,
                    &member.cache_node_id,
                ))
                .copied();
            assert_eq!(
                held,
                Some(address),
                "case {:?}: {node_name} must answer with the address this node's own interface \
                 holds in {vpc}, got {address}",
                row.case
            );
            let cidr = cidrs.get(&member.zone).copied().unwrap_or_else(|| {
                panic!(
                    "case {:?}: the account must have a subnet in {}",
                    row.case, member.zone
                )
            });
            assert!(
                inside(address, cidr),
                "case {:?}: {node_name} must answer inside the CIDR {}/{} of the subnet of {}, \
                 got {address}",
                row.case,
                cidr.0,
                cidr.1,
                member.zone
            );
            let elsewhere = across.insert(address, what.clone());
            assert_eq!(
                elsewhere, None,
                "case {:?}: {what} answers {address}, which {elsewhere:?} already answers",
                row.case
            );
            by_member.insert(member.cache_cluster_id.clone(), address);

            // And the published endpoint is one a client INSIDE the VPC really reaches that
            // node's own engine at, dialled exactly as it was published.
            let mut session = dialed_in_vpc_from(
                &emulator,
                row.case,
                &member.read_endpoint,
                &member.read_port,
                None,
            )
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "case {:?}: {what}, {}:{}, must accept a connection, got {error}",
                    row.case, member.read_endpoint, member.read_port
                )
            });
            let answered = command(row.case, &mut session, &["PING"]).await;
            assert_eq!(
                answered,
                Resp::Status("PONG".to_string()),
                "case {:?}: {what} must answer PING, got {answered:?}",
                row.case
            );
        }

        // The ROLE endpoints are addresses of the group's own — one per role, so the writer and
        // the reader are told apart and neither is a member's — and each is an address a client
        // reaches the member holding its role at. The role NAMES answer the same way inside the
        // VPC: the writer the primary, and the reader every member a read is served from — the
        // replicas, or the primary itself for a shard that has none.
        let primary = members
            .iter()
            .find(|member| member.role == "primary")
            .unwrap_or_else(|| panic!("case {:?}: the group must report a primary", row.case));
        let writer = described
            .text("NodeGroup/PrimaryEndpoint/Address")
            .unwrap_or_else(|| panic!("case {:?}: the shard must publish a writer", row.case));
        let writer_port = described
            .text("NodeGroup/PrimaryEndpoint/Port")
            .unwrap_or_else(|| panic!("case {:?}: the writer must carry a port", row.case));
        let reader = described
            .text("NodeGroup/ReaderEndpoint/Address")
            .unwrap_or_else(|| panic!("case {:?}: the shard must publish a reader", row.case));
        for (role, address) in [("writer", writer), ("reader", reader)] {
            let parsed: ::std::net::IpAddr = address.parse().unwrap_or_else(|_| {
                panic!(
                    "case {:?}: the {role} endpoint must be an address a connection to it is \
                     accepted at, got {address:?}",
                    row.case
                )
            });
            assert!(
                parsed.is_loopback(),
                "case {:?}: the {role} endpoint must be an address of the interface this \
                 emulator's listeners are bound on, got {address:?}",
                row.case
            );
        }
        assert_ne!(
            writer, reader,
            "case {:?}: the writer and the reader endpoint are two endpoints of the group, so \
             they carry two addresses",
            row.case
        );
        for (role, address) in [("writer", writer), ("reader", reader)] {
            assert!(
                !names.contains(address),
                "case {:?}: the {role} endpoint {address} is a member's own endpoint, and a \
                 role endpoint belongs to the group",
                row.case
            );
        }
        // Dialled exactly as published, the writer endpoint reaches the member holding the
        // primary role: a write it accepts is a write the primary took.
        let mut session = dialed_in_vpc_from(&emulator, row.case, writer, writer_port, None)
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "case {:?}: the writer endpoint {writer}:{writer_port} must accept a \
                     connection, got {error}",
                    row.case
                )
            });
        let written = command(row.case, &mut session, &["SET", "role-endpoint", row.id]).await;
        assert_eq!(
            written,
            Resp::Status("OK".to_string()),
            "case {:?}: the writer endpoint must take a write, got {written:?}",
            row.case
        );
        assert_eq!(
            resolved(&emulator, row.case, &vpc, &role_host_in(&zone, WRITER_LABEL)),
            vec![by_member[&primary.cache_cluster_id]],
            "case {:?}: the writer name must answer the address of the member holding the \
             primary role",
            row.case
        );
        let expected_readers: Vec<Ipv4Addr> = members
            .iter()
            .filter(|member| match row.members {
                1 => member.role == "primary",
                _ => member.role != "primary",
            })
            .map(|member| by_member[&member.cache_cluster_id])
            .collect();
        assert_eq!(
            resolved(&emulator, row.case, &vpc, &role_host_in(&zone, READER_LABEL)),
            expected_readers,
            "case {:?}: the reader name must answer the addresses a read is served from",
            row.case
        );

        // A name under the zone this service publishes its caches' names in that names no node
        // of this VPC does not exist — a node index the group does not hold, and the group's own
        // names asked in another VPC — while a name under no zone of this service is not this
        // service's to answer at all.
        let absent = node_host_in(&zone, &format!("{}-099", row.id), "0001");
        let named = node_host_in(&zone, &members[0].cache_cluster_id, &members[0].cache_node_id);
        for (what, asked, in_vpc) in [
            ("a name naming no node of the group", absent.as_str(), vpc.as_str()),
            (
                "the same node name asked in another VPC",
                named.as_str(),
                "vpc-00000000",
            ),
        ] {
            assert_eq!(
                answered(&emulator, in_vpc, asked),
                Some(InVpcNameAnswer::Nonexistent),
                "case {:?}: {what} ({asked}) must not exist",
                row.case
            );
        }
        assert_eq!(
            answered(&emulator, &vpc, "broker.example.com"),
            None,
            "case {:?}: a name under no zone of this service is not this service's to answer",
            row.case
        );
    }
}

#[tokio::test]
async fn a_deleted_groups_node_names_stop_resolving() {
    let emulator = Emulator::new();
    let (vpc, _subnets) = placement(&emulator).await;
    let row = &ROWS[1];
    let described = available_group(&emulator, row).await;
    let members = members_of(row.case, &described);
    let zone = emulator.with_state(|store| {
        group_zone(
            store
                .replication_groups
                .get(row.id)
                .expect("the group this suite created is stored"),
        )
    });
    for member in &members {
        let node_name = node_host_in(&zone, &member.cache_cluster_id, &member.cache_node_id);
        assert!(
            !resolved(&emulator, row.case, &vpc, &node_name).is_empty(),
            "case {:?}: {}'s name must resolve while the group is available",
            row.case,
            member.cache_cluster_id
        );
    }

    let deleted = emulator
        .call(
            "DeleteReplicationGroup",
            &params(&[("ReplicationGroupId", row.id)]),
        )
        .await;
    assert_eq!(
        deleted.status, 200,
        "case {:?}: DeleteReplicationGroup must answer 200, got {} {}",
        row.case, deleted.status, deleted.body
    );
    every_pending_change_due_in(&emulator, Duration::ZERO);

    // The teardown takes the group's nodes out of the VPC, so its names stop standing for an
    // address: asked again, they are names this service's own zone establishes do not exist —
    // which is what a client reads once the group it named is gone.
    for name in members
        .iter()
        .map(|member| node_host_in(&zone, &member.cache_cluster_id, &member.cache_node_id))
        .chain([role_host_in(&zone, WRITER_LABEL), role_host_in(&zone, READER_LABEL)])
    {
        poll_until(
            &emulator,
            REGION,
            row.case,
            &format!("{name} stopping resolving once the group is deleted"),
            "DescribeReplicationGroups",
            &params(&[]),
            |_reply| answered(&emulator, &vpc, &name) == Some(InVpcNameAnswer::Nonexistent),
        )
        .await;
    }
}
