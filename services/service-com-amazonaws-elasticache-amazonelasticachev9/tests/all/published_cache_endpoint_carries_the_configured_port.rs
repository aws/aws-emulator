// SPDX-License-Identifier: CC0-1.0

//! The PORT every endpoint of a REPLICATION GROUP publishes, and that the pair it publishes is one
//! a connection to that group's node is accepted at.
//!
//! RULE: every `Endpoint` ElastiCache publishes for a replication group — a shard's
//! `PrimaryEndpoint` and `ReaderEndpoint`, each `NodeGroupMember$ReadEndpoint`, the
//! `CacheNode$Endpoint` of each member cluster and the group's `ConfigurationEndpoint` — carries the
//! port that group's ENGINE accepts connections on: the `Port` the create configured ("the port
//! number on which each member of the replication group accepts connections"), or the engine's own
//! default where the create named none, reported identically on every endpoint of the group because
//! it is one property of the group. A group's members are several nodes over several sockets, and a
//! client that keys a topology by ADDRESS — a cluster-aware client reading `CLUSTER SLOTS`,
//! following `-MOVED` — needs as many addresses as the group has nodes, so what tells the group's
//! endpoints apart is the ADDRESS each of them carries, one per node, and the pair a client dials is
//! served that node's own engine out of that group's own keyspace.
//!
//! The rows span what the rule generalises over: whether the create NAMED a `Port` and whether that
//! port is the engine's own default or one of the client's choosing, which ENGINE the group runs
//! (both spellings of the engine this emulator serves a RESP wire for), how many members it holds,
//! and whether the group was PLACED in a VPC of the account (a cache subnet group over the
//! account's own subnets, guarded by a security group Amazon EC2 minted) or in no VPC at all. The
//! recorded case — a replication group created with `Port=6379`, read back through
//! `DescribeReplicationGroups` and `DescribeCacheClusters` — is one row of it.
//!
//! The second test is the other half of the rule: the published port carries nothing of the RUN
//! serving the group — two boots of the emulator, each binding its own sockets, publish the same
//! configured port for the same group.
//!
//! A CACHE CLUSTER is the sibling rule ([`crate::published_cache_endpoint_is_a_pair_a_client_dials`]):
//! it is served at ONE socket serving its one node, nothing of it collides at that socket's own
//! pair, so that pair is what it publishes and an ordinary client of this machine dials it.
//!
//! Every session here is opened at the EXACT pair the control plane published, through the register
//! of the planes this emulator serves ([`crate::cache_data_plane::open_in_vpc`], which asserts that
//! the published authority is the one this cache's own plane is held under) — the way the code this
//! emulator runs inside the group's VPC, the vantage point an endpoint carrying a port no socket of
//! this process was assigned is reachable from, opens one. Nothing reaches into the service's
//! state, and nothing waits a fixed time for a status.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, endpoint_of, node_endpoint, open_in_vpc, Resp, Session};
use crate::harness::{
    every_pending_change_due_in, params, poll_until, Emulator, Reply, REGION, TEST_NODE_TYPE,
};

/// The cache subnet group the placed rows of this suite sit in.
const SUBNET_GROUP: &str = "configured-port-subnets";

/// One row: the group to stand up, and what it has to publish.
struct Row {
    case: &'static str,
    /// The `ReplicationGroupId` it is created with.
    id: &'static str,
    /// The engine it runs, which decides the port its clients reach it on when the create names
    /// none.
    engine: &'static str,
    /// The `Port` the create names — the port the group's ENGINE accepts connections on — or
    /// `None` for a create that names none and takes the engine's own.
    port: Option<i32>,
    /// What the create sends beside the identity, the node type, the engine and the placement.
    extra: &'static [(&'static str, &'static str)],
    /// Whether the group is placed in [`SUBNET_GROUP`], which puts it in the account's VPC.
    placed: bool,
    /// How many member nodes the group runs.
    nodes: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "a replication group with a replica, in the account's VPC",
        id: "configured-port-group",
        engine: "redis",
        port: None,
        extra: &[("NumCacheClusters", "2")],
        placed: true,
        nodes: 2,
    },
    Row {
        case: "a replication group created with a port of the client's choosing",
        id: "configured-port-group-own",
        engine: "redis",
        port: Some(6381),
        extra: &[("NumCacheClusters", "2")],
        placed: false,
        nodes: 2,
    },
    Row {
        case: "a single-member valkey group in the account's VPC on the engine's own port",
        id: "configured-port-group-valkey",
        engine: "valkey",
        port: Some(6379),
        extra: &[("NumCacheClusters", "1")],
        placed: true,
        nodes: 1,
    },
];

/// The port the group of `row` accepts its clients' connections on: the `Port` the create named,
/// or the engine's own default where it named none — the service's own figure, so the rule a
/// client writes on the security group guarding the group names the port the group really answers
/// on, and so does every endpoint the group publishes.
fn engine_port(row: &Row) -> i32 {
    row.port.unwrap_or_else(|| state::default_port(row.engine))
}

/// Open a RESP session at the endpoint the control plane published, through the register of the
/// planes this emulator serves — the client the code this emulator runs inside the group's VPC
/// has, and the vantage point such an endpoint is reachable from.
///
/// The dial is held to exactly what that client requires: the EXACT published authority must be
/// the one this cache's own plane is held under, so an endpoint carrying a pair nothing answers at
/// fails there, naming the address and the port it published. `what` says WHICH endpoint was
/// dialled, so such a failure names it.
async fn dial(emulator: &Emulator, case: &str, what: &str, address: &str, port: &str) -> Session {
    open_in_vpc(emulator, &format!("{case:?}: {what}"), address, port).await
}

/// Create the group of `row`, make the transition the clock owes it due, and read it back until
/// it reports itself `available` — which is the moment a client takes its endpoint and dials it.
async fn available_group(emulator: &Emulator, row: &Row, security_group: &str) -> Reply {
    let mut pairs = params(&[
        ("ReplicationGroupId", row.id),
        ("ReplicationGroupDescription", "a cache of this suite"),
        ("CacheNodeType", TEST_NODE_TYPE),
        ("Engine", row.engine),
    ]);
    if let Some(port) = row.port {
        pairs.extend(params(&[("Port", &port.to_string())]));
    }
    pairs.extend(params(row.extra));
    if row.placed {
        pairs.extend(params(&[
            ("CacheSubnetGroupName", SUBNET_GROUP),
            ("SecurityGroupIds.SecurityGroupId.1", security_group),
        ]));
    }
    let created = emulator.call("CreateReplicationGroup", &pairs).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: CreateReplicationGroup must answer 200, got {} {}",
        row.case, created.status, created.body
    );
    // The create reports the transient status, and the clock owes the group the settled one; a
    // suite drives that clock rather than waiting for it to pass.
    every_pending_change_due_in(emulator, Duration::ZERO);
    poll_until(
        emulator,
        REGION,
        row.case,
        "the group reaching available",
        "DescribeReplicationGroups",
        &params(&[("ReplicationGroupId", row.id)]),
        |reply| reply.text("ReplicationGroup/Status") == Some("available"),
    )
    .await
}

/// The member cache clusters of `row`'s group, in the order the control plane reports them.
fn members_of(reply: &Reply) -> Vec<String> {
    reply
        .all("NodeGroupMember/CacheClusterId")
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// Assert every `Port` the read `reply` reports anywhere is the port `row`'s group engine accepts
/// connections on, and that the read reported any at all.
///
/// `where_from` names the read, so a failure says WHICH projection published the wrong port.
fn assert_every_port_is_the_engines(row: &Row, where_from: &str, reply: &Reply) {
    let expected = engine_port(row).to_string();
    let ports = reply.all("Port");
    assert!(
        !ports.is_empty(),
        "case {:?} ({where_from}): the read must publish the group's endpoints, got {}",
        row.case,
        reply.body
    );
    for port in &ports {
        assert_eq!(
            *port, expected,
            "case {:?} ({where_from}): every endpoint must carry the port the group's engine \
             accepts connections on ({expected}), got {ports:?}",
            row.case
        );
    }
}

/// Drive the counter surface a client of a cache uses on the session just opened, under a key of
/// this endpoint's own, and assert each reply.
///
/// What the engine answers is what makes the dial worth making: the pair accepted the connection
/// AND what is behind it is this cache's own engine over its own keyspace, which a counter read
/// back through a SECOND connection to the same endpoint is the proof of.
///
/// `pub(crate)` because the sibling rule's suite
/// ([`crate::published_cache_endpoint_is_a_pair_a_client_dials`]) drives the same surface at the
/// endpoints IT dials: what the two suites differ in is which pair a cache publishes and which
/// client reaches it, never what the engine behind it answers.
pub(crate) async fn counter_round_trip(case: &str, session: &mut Session, key: &str) {
    for expected in 1..=2 {
        let answered = command(case, session, &["INCR", key]).await;
        assert_eq!(
            answered,
            Resp::Integer(expected),
            "case {case:?}: INCR {key} must answer the counter's next value {expected}, got \
             {answered:?}"
        );
    }
    for (sent, expected) in [
        (vec!["GET", key], Resp::Bulk("2".to_string())),
        (vec!["STRLEN", key], Resp::Integer(1)),
        (vec!["INCRBY", key, "100"], Resp::Integer(102)),
        (
            vec!["OBJECT", "ENCODING", key],
            Resp::Bulk("int".to_string()),
        ),
    ] {
        let answered = command(case, session, &sent).await;
        assert_eq!(
            answered, expected,
            "case {case:?}: {sent:?} must answer {expected:?}, got {answered:?}"
        );
    }
}

#[tokio::test]
async fn every_published_group_endpoint_carries_the_port_its_engine_was_configured_on() {
    let emulator = Emulator::new();
    let subnets = account_subnet_ids(&emulator).await;
    let created = emulator
        .call(
            "CreateCacheSubnetGroup",
            &subnet_group_params(
                SUBNET_GROUP,
                "the subnets the caches of this suite sit in",
                &subnets[..2],
            ),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: the cache subnet group must be created, got {} {}",
        created.status, created.body
    );
    let security_group = emulator.security_group_named("configured-port-cache").await;
    // The rules a client writes so the clients of the caches this group guards may open a
    // connection to them at all: one per PORT the engines of this suite accept connections on.
    let ports: BTreeSet<i32> = ROWS.iter().map(engine_port).collect();
    for port in &ports {
        emulator
            .authorize_tcp_ingress_from_anywhere(&security_group, *port)
            .await;
    }

    // Every endpoint the groups of this suite published, so no two of them are reached at one
    // endpoint while they are all reachable.
    let mut endpoints: BTreeMap<String, String> = BTreeMap::new();
    for row in ROWS {
        let described = available_group(&emulator, row, &security_group).await;
        // The port is the group's, reported identically on every endpoint of the read that
        // published it — its shard endpoints and its members' read endpoints included.
        assert_every_port_is_the_engines(row, "the group's own read", &described);
        let members = members_of(&described);
        assert_eq!(
            members.len(),
            row.nodes,
            "case {:?}: the group must report {} member node(s), got {members:?}",
            row.case,
            row.nodes
        );

        // Each MEMBER's own node endpoint, as `DescribeCacheClusters` publishes it, dialled
        // exactly as the control plane published it.
        let mut node_endpoints: Vec<(String, String, String)> = Vec::new();
        for member in &members {
            let read = emulator
                .call(
                    "DescribeCacheClusters",
                    &params(&[("CacheClusterId", member), ("ShowCacheNodeInfo", "true")]),
                )
                .await;
            assert_eq!(
                read.status, 200,
                "case {:?}: {member} must be a cluster of this account, got {} {}",
                row.case, read.status, read.body
            );
            assert_every_port_is_the_engines(row, &format!("the cluster read of {member}"), &read);
            let (address, port) = node_endpoint(&emulator, row.case, member).await;
            let what = format!("the node endpoint of {member}");
            let mut session = dial(&emulator, row.case, &what, &address, &port).await;
            let answered = command(row.case, &mut session, &["PING"]).await;
            assert_eq!(
                answered,
                Resp::Status("PONG".to_string()),
                "case {:?}: {what}, {address}:{port}, must answer PING, got {answered:?}",
                row.case
            );
            // Every endpoint of the account is its own: the port is a property of the group, so
            // the ADDRESS is what tells one node's endpoint from another's.
            let owner = endpoints.insert(format!("{address}:{port}"), what.clone());
            assert!(
                owner.is_none(),
                "case {:?}: {what} is {address}:{port}, which {owner:?} already publishes",
                row.case
            );
            node_endpoints.push((member.clone(), address, port));
        }

        // The endpoint a client of this group WRITES through: the primary endpoint of its shard,
        // which is the endpoint its writers use, because a replica answers a read and refuses a
        // write.
        let (address, port) = endpoint_of(
            &described,
            "NodeGroup/PrimaryEndpoint/Address",
            "NodeGroup/PrimaryEndpoint/Port",
            row.id,
        );
        let what = format!("the primary endpoint of {}", row.id);
        let key = format!("{}:hits", row.id);
        let mut writer = dial(&emulator, row.case, &what, &address, &port).await;
        let answered = command(row.case, &mut writer, &["PING"]).await;
        assert_eq!(
            answered,
            Resp::Status("PONG".to_string()),
            "case {:?}: {what}, {address}:{port}, must answer PING, got {answered:?}",
            row.case
        );
        counter_round_trip(row.case, &mut writer, &key).await;

        // And a SECOND connection to EVERY node endpoint this group published reads what that
        // write left: each of them is served out of THIS group's own keyspace, not a fresh one
        // per connection.
        for (member, address, port) in &node_endpoints {
            let what = format!("the node endpoint of {member}");
            let mut again = dial(&emulator, row.case, &what, address, port).await;
            let read = command(row.case, &mut again, &["GET", &key]).await;
            assert_eq!(
                read,
                Resp::Bulk("102".to_string()),
                "case {:?}: a session at {what}, {address}:{port}, must read what was written to \
                 {key} through {what}, got {read:?}",
                row.case
            );
        }
    }
}

/// The row the per-boot test stands up: a replication group created on a port of the client's
/// choosing, in no VPC of the account.
const ACROSS_BOOTS: &Row = &Row {
    case: "a replication group on a port of the client's choosing",
    id: "per-run-group",
    engine: "redis",
    port: Some(6381),
    extra: &[("NumCacheClusters", "2")],
    placed: false,
    nodes: 2,
};

/// RULE, the other half: the port a group publishes is a property of the GROUP and carries nothing
/// of the run serving it. Two boots of the emulator each open their own listeners, on ports the
/// core assigns per boot — the difference between one run and the next for a client that captured a
/// group's endpoint once — and the port both of them publish for the same group is the port its
/// create configured.
#[tokio::test]
async fn the_published_port_is_the_configured_one_on_every_boot() {
    // Each boot builds its own engine, so each binds its own sockets.
    let boots = [
        ("the first boot", Emulator::new()),
        ("the second boot", Emulator::new()),
    ];
    for (boot, emulator) in &boots {
        let security_group = emulator.security_group_named("per-run-cache").await;
        let described = available_group(emulator, ACROSS_BOOTS, &security_group).await;
        assert_every_port_is_the_engines(ACROSS_BOOTS, boot, &described);
        // And the same figure on the per-NODE read, which is the other projection of the
        // same stored port.
        for member in members_of(&described) {
            let read = emulator
                .call(
                    "DescribeCacheClusters",
                    &params(&[("CacheClusterId", &member), ("ShowCacheNodeInfo", "true")]),
                )
                .await;
            assert_eq!(
                read.status, 200,
                "case {:?} ({boot}): {member} must be a cluster of this account, got {} {}",
                ACROSS_BOOTS.case, read.status, read.body
            );
            assert_every_port_is_the_engines(
                ACROSS_BOOTS,
                &format!("{boot}, the cluster read of {member}"),
                &read,
            );
        }
    }
}
