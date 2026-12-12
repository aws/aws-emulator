// SPDX-License-Identifier: CC0-1.0

//! The pair a CACHE CLUSTER's endpoints publish, and that an ordinary client dialling exactly that
//! pair reaches the cache's engine.
//!
//! RULE: an endpoint a service publishes for a resource's data plane is a pair a connection to that
//! resource is ACCEPTED at, dialled exactly as it was published, with nothing resolving, rewriting
//! or re-spelling it on the way (`Endpoint`, "represents the information required for client
//! programs to connect to a cache node"). A cache CLUSTER is served at ONE socket serving its one
//! node, so every endpoint it publishes — each `CacheNode$Endpoint` and its
//! `ConfigurationEndpoint` — carries the pair THAT SOCKET answers at: the port the core assigned
//! it, which is the port this cache's engine is listening on (`Endpoint$Port`, "the port number
//! that the cache engine is listening on"), at the address the core says that socket is dialable
//! at. No endpoint of such a cache collides there, so the pair published is the pair an ORDINARY
//! socket of this machine opens a connection to — the cache is reachable by every client that was
//! handed its endpoint, not by an in-process client alone — and what answers there is this cache's
//! own engine over this cache's own keyspace.
//!
//! The rows span what the rule generalises over: whether the create NAMED a `Port` and whether that
//! port is the engine's own default or one of the client's choosing, which ENGINE the cluster runs
//! (both spellings of the engine this emulator serves a RESP wire for), and whether the cluster was
//! PLACED in a VPC of the account (a cache subnet group over the account's own subnets, guarded by
//! a security group Amazon EC2 minted) or in no VPC at all. The port the create configured stays
//! what it is a property of the ENGINE for — the port the security-group rules guarding the cluster
//! are read against, which is why each row's rule names it — and
//! [`crate::published_cache_endpoint_carries_the_configured_port`] is the sibling rule for a
//! REPLICATION GROUP, whose members are several nodes over several sockets and so are told apart by
//! the address each carries.
//!
//! The second test is the other half of the rule: a client that captured a cluster's endpoint is
//! handed a pair THIS boot's socket accepts a connection at — two boots of the emulator each bind
//! their own sockets, and each publishes its own.
//!
//! Every session here goes over an ordinary socket of this machine
//! ([`crate::cache_data_plane::open`], which holds the published address to one naming this
//! machine's own interface), opened at exactly what the control plane published. Nothing reaches
//! into the service's state, and nothing waits a fixed time for a status.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, node_endpoint, open, Resp};
use crate::harness::{
    every_pending_change_due_in, params, poll_until, Emulator, Reply, REGION, TEST_NODE_TYPE,
};
use crate::published_cache_endpoint_carries_the_configured_port::counter_round_trip;

/// The cache subnet group the placed rows of this suite sit in.
const SUBNET_GROUP: &str = "dialable-pair-subnets";

/// One row: the cluster to stand up, and what its endpoint has to be.
struct Row {
    case: &'static str,
    /// The `CacheClusterId` it is created with.
    id: &'static str,
    /// The engine it runs, which decides the port its clients reach it on when the create names
    /// none.
    engine: &'static str,
    /// The `Port` the create names — the port the cluster's ENGINE accepts connections on — or
    /// `None` for a create that names none and takes the engine's own.
    port: Option<i32>,
    /// What the create sends beside the identity, the node type, the engine and the placement.
    extra: &'static [(&'static str, &'static str)],
    /// Whether the cluster is placed in [`SUBNET_GROUP`], which puts it in the account's VPC.
    placed: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a single-node redis cluster in the account's VPC on the engine's own port",
        id: "dialable-pair-cluster",
        engine: "redis",
        port: Some(6379),
        extra: &[("NumCacheNodes", "1"), ("TransitEncryptionEnabled", "false")],
        placed: true,
    },
    Row {
        case: "a redis cluster in the account's VPC on a port the client chose",
        id: "dialable-pair-own-port",
        engine: "redis",
        port: Some(6380),
        extra: &[("NumCacheNodes", "1")],
        placed: true,
    },
    Row {
        case: "a valkey cluster in the account's VPC naming no port",
        id: "dialable-pair-valkey",
        engine: "valkey",
        port: None,
        extra: &[("NumCacheNodes", "1")],
        placed: true,
    },
    Row {
        case: "a redis cluster in no VPC of the account",
        id: "dialable-pair-vpc-less",
        engine: "redis",
        port: Some(6379),
        extra: &[("NumCacheNodes", "1")],
        placed: false,
    },
];

/// The port the cluster of `row` accepts its clients' connections on: the `Port` the create named,
/// or the engine's own default where it named none — the figure a client's rule on the security
/// group guarding the cluster names, which is what those rules are read against whatever pair the
/// endpoint publishes.
fn engine_port(row: &Row) -> i32 {
    row.port.unwrap_or_else(|| state::default_port(row.engine))
}

/// Create the cluster of `row`, make the transition the clock owes it due, and read it back with
/// its node detail until it reports itself `available` — the moment a client takes its endpoint and
/// dials it.
async fn available_cluster(emulator: &Emulator, row: &Row, security_group: &str) -> Reply {
    let mut pairs = params(&[
        ("CacheClusterId", row.id),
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
    let created = emulator.call("CreateCacheCluster", &pairs).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: CreateCacheCluster must answer 200, got {} {}",
        row.case, created.status, created.body
    );
    // The create reports the transient status, and the clock owes the cluster the settled one; a
    // suite drives that clock rather than waiting for it to pass.
    every_pending_change_due_in(emulator, Duration::ZERO);
    poll_until(
        emulator,
        REGION,
        row.case,
        "the cluster reaching available",
        "DescribeCacheClusters",
        &params(&[("CacheClusterId", row.id), ("ShowCacheNodeInfo", "true")]),
        |reply| reply.text("CacheCluster/CacheClusterStatus") == Some("available"),
    )
    .await
}

/// Assert every `Port` the read `reply` carries is ONE port — the port the cluster's own socket
/// answers on, which is the same on every endpoint that read publishes because they are all that
/// one socket's — and that it is a port at all rather than a placeholder.
///
/// `where_from` names the read, so a failure says WHICH projection published the wrong port.
fn assert_one_socket_port_everywhere(row: &Row, where_from: &str, reply: &Reply) -> String {
    let ports = reply.all("Port");
    assert!(
        !ports.is_empty(),
        "case {:?} ({where_from}): the read must publish the cluster's endpoints, got {}",
        row.case,
        reply.body
    );
    let published = ports[0].to_string();
    assert!(
        published.parse::<u16>().is_ok_and(|port| port > 0),
        "case {:?} ({where_from}): a published endpoint carries the port its socket answers on, \
         got {ports:?}",
        row.case
    );
    for port in &ports {
        assert_eq!(
            *port, published,
            "case {:?} ({where_from}): every endpoint of one cluster is that one socket's, so it \
             carries one port ({published}), got {ports:?}",
            row.case
        );
    }
    published
}

/// Create the cache subnet group the placed rows sit in and the security group guarding them, with
/// one inbound rule per port the engines of this suite accept connections on — the port those rules
/// are read against — and answer that group's id.
async fn placement(emulator: &Emulator, group_name: &str) -> String {
    let subnets = account_subnet_ids(emulator).await;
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
    let security_group = emulator.security_group_named(group_name).await;
    let ports: BTreeSet<i32> = ROWS.iter().map(engine_port).collect();
    for port in ports {
        emulator
            .authorize_tcp_ingress_from_anywhere(&security_group, port)
            .await;
    }
    security_group
}

#[tokio::test]
async fn every_cluster_endpoint_is_a_pair_an_ordinary_client_dials_and_is_served_at() {
    let emulator = Emulator::new();
    let security_group = placement(&emulator, "dialable-pair-cache").await;

    // Every pair the clusters of this suite published, so no two of them are reached at one
    // endpoint while they are all reachable.
    let mut endpoints: BTreeMap<String, String> = BTreeMap::new();
    for row in ROWS {
        let described = available_cluster(&emulator, row, &security_group).await;
        let published = assert_one_socket_port_everywhere(row, "the cluster's own read", &described);
        let (address, port) = node_endpoint(&emulator, row.case, row.id).await;
        assert_eq!(
            port, published,
            "case {:?}: the node endpoint must carry the port the cluster's read published, got \
             {port}",
            row.case
        );
        let what = format!("the node endpoint of {}", row.id);
        let owner = endpoints.insert(format!("{address}:{port}"), what.clone());
        assert!(
            owner.is_none(),
            "case {:?}: {what} is {address}:{port}, which {owner:?} already publishes",
            row.case
        );

        // The dial: an ORDINARY socket of this machine, at exactly the pair that was published,
        // and what answers it is this cluster's own engine.
        let case = format!("{:?}: {what}", row.case);
        let mut session = open(&case, &address, &port).await;
        let answered = command(row.case, &mut session, &["PING"]).await;
        assert_eq!(
            answered,
            Resp::Status("PONG".to_string()),
            "case {:?}: {what}, {address}:{port}, must answer PING, got {answered:?}",
            row.case
        );
        let key = format!("{}:hits", row.id);
        counter_round_trip(row.case, &mut session, &key).await;

        // And a SECOND connection to that same pair reads what the first one wrote: the endpoint
        // is served out of THIS cluster's own keyspace, not a fresh one per connection.
        let mut again = open(&case, &address, &port).await;
        let read = command(row.case, &mut again, &["GET", &key]).await;
        assert_eq!(
            read,
            Resp::Bulk("102".to_string()),
            "case {:?}: a second session at {what}, {address}:{port}, must read what the first \
             wrote to {key}, got {read:?}",
            row.case
        );
    }
}

/// RULE, the other half: the pair a cluster publishes is one THIS boot's own socket accepts a
/// connection at. Two boots of the emulator each open their own listeners, on ports the core
/// assigns per boot — the difference between one run and the next for a client that captured a
/// cluster's endpoint once — and the pair each boot publishes is dialable on that boot.
#[tokio::test]
async fn every_boot_publishes_a_pair_its_own_socket_answers_at() {
    // Each boot builds its own engine, so each binds its own sockets.
    let boots = [
        ("the first boot", Emulator::new()),
        ("the second boot", Emulator::new()),
    ];
    let row = &ROWS[0];
    for (boot, emulator) in &boots {
        let security_group = placement(emulator, "per-boot-cache").await;
        let described = available_cluster(emulator, row, &security_group).await;
        assert_one_socket_port_everywhere(row, boot, &described);
        let (address, port) = node_endpoint(emulator, row.case, row.id).await;
        let what = format!("{boot}, the node endpoint of {}", row.id);
        let case = format!("{:?}: {what}", row.case);
        let mut session = open(&case, &address, &port).await;
        let answered = command(row.case, &mut session, &["PING"]).await;
        assert_eq!(
            answered,
            Resp::Status("PONG".to_string()),
            "case {:?}: {what}, {address}:{port}, must answer PING, got {answered:?}",
            row.case
        );
    }
}
