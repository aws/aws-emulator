// SPDX-License-Identifier: CC0-1.0

//! WHICH ADDRESS a replication group publishes for its endpoints, and what a client that dials
//! exactly that pair is served.
//!
//! RULE: every endpoint member a cache publishes (`Endpoint`, "represents the information
//! required for client programs to connect to a cache node", whose `Address` is the host and
//! whose `Port` is "the port number that the cache engine is listening on") is a pair a
//! connection to that endpoint is ACCEPTED at, dialled exactly as it was published — an address
//! of THIS EMULATOR's own: one in the loopback block the core binds its listeners on, or the host
//! an operator serves this emulator under
//! (`service_com_amazonaws_elasticache_amazonelasticachev9::state::announced_addresses`). It is
//! never a hostname this service composed in a zone of its own, because nothing on the machine a
//! client runs on resolves one, so such an endpoint is one no client can reach at all — and the
//! security properties a protected cache has (an unauthenticated command refused, nothing served
//! in the clear on a transit-encryption endpoint) are then never reached either.
//!
//! The rows span what the rule generalises over: how many members a group has (one, two, three),
//! whether it was PLACED in a VPC of the account, whether its keyspace is partitioned (a cluster
//! mode enabled group is reached through its own `ConfigurationEndpoint` instead of a shard's
//! role endpoints), whether the wire is encrypted, and whether the group carries an auth token.
//! Each row's every published endpoint is read off the control plane and dialled as it stands.
//!
//! Two consequences of the rule are driven on their own, because they are what a client of a
//! protected cache depends on and neither is reachable through an endpoint nothing answers at:
//! a command sent before `AUTH` on a group carrying a token is refused `-NOAUTH Authentication
//! required.` and served only once the token has been accepted, and a transit-encryption endpoint
//! answers no RESP in the clear. A third is the role endpoints' own: a failover moves WHICH member
//! the writer endpoint reaches without moving the address it is published at.
//!
//! Every assertion goes over a wire: the control-plane reads are `awsQuery` requests through the
//! production router, and every session is opened on the exact published pair through the register
//! of the data planes this emulator serves ([`crate::cache_data_plane`]), which is how the code
//! this emulator runs inside the cache's VPC reaches one. Nothing sleeps for a span: the group is
//! waited for by LOOKING AGAIN at its status.

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{
    command, dialed_in_vpc_from, endpoint_of, open_in_vpc, open_tls_in_vpc, Resp,
};
use crate::harness::{
    every_pending_change_due_in, params, poll_replication_group_available, poll_until, Emulator,
    Reply, REGION, TEST_NODE_TYPE,
};

/// The cache subnet group the placed groups of this suite sit in.
const SUBNET_GROUP: &str = "own-address-subnets";

/// The token the groups of this suite that carry one are created with: "AuthToken can be
/// specified only on replication groups where TransitEncryptionEnabled is true", of the printable
/// length `CreateReplicationGroupMessage$AuthToken` admits.
const TOKEN: &str = "a-token-of-at-least-sixteen-characters";

/// How long a read of a connection nothing answers on is given before it is taken as unanswered:
/// generous, because what is asserted is that no RESP reply arrives and never how fast the host
/// is. A TLS server meeting bytes that are no handshake ends the connection, so a refused
/// plaintext session is answered long before this.
const UNANSWERED_AFTER: Duration = Duration::from_secs(30);

/// One row: the group to stand up, and the shape of what it publishes.
struct Row {
    case: &'static str,
    /// The `ReplicationGroupId` it is created with.
    id: &'static str,
    /// What the create sends beside the identity, the node type and the engine.
    extra: &'static [(&'static str, &'static str)],
    /// Whether the group is placed in [`SUBNET_GROUP`], which puts it in the account's VPC.
    placed: bool,
    /// Whether its endpoints are served TLS from the first byte, which is how a client reaches a
    /// cache with in-transit encryption.
    tls: bool,
    /// The token a session must send before the cache serves it, where the group carries one.
    token: Option<&'static str>,
    /// Whether the keyspace is partitioned, in which case the group is reached through its own
    /// `ConfigurationEndpoint` and reports no per-member read endpoint.
    sharded: bool,
    /// How many `NodeGroupMember$ReadEndpoint`s the group reports.
    read_endpoints: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "a single member in the account's VPC",
        id: "own-address-one",
        extra: &[("NumCacheClusters", "1")],
        placed: true,
        tls: false,
        token: None,
        sharded: false,
        read_endpoints: 1,
    },
    Row {
        case: "two members with automatic failover, in the account's VPC",
        id: "own-address-two",
        extra: &[("NumCacheClusters", "2"), ("AutomaticFailoverEnabled", "true")],
        placed: true,
        tls: false,
        token: None,
        sharded: false,
        read_endpoints: 2,
    },
    Row {
        case: "three members across two zones, in the account's VPC",
        id: "own-address-three",
        extra: &[
            ("NumCacheClusters", "3"),
            ("AutomaticFailoverEnabled", "true"),
            ("MultiAZEnabled", "true"),
        ],
        placed: true,
        tls: false,
        token: None,
        sharded: false,
        read_endpoints: 3,
    },
    Row {
        case: "in-transit encryption required, behind an auth token, in the account's VPC",
        id: "own-address-protected",
        extra: &[
            ("NumCacheClusters", "2"),
            ("AutomaticFailoverEnabled", "true"),
            ("TransitEncryptionEnabled", "true"),
            ("TransitEncryptionMode", "required"),
            ("AuthToken", TOKEN),
        ],
        placed: true,
        tls: true,
        token: Some(TOKEN),
        sharded: false,
        read_endpoints: 2,
    },
    Row {
        case: "a partitioned keyspace, reached through the group's configuration endpoint",
        id: "own-address-sharded",
        extra: &[
            ("ClusterMode", "enabled"),
            ("NumNodeGroups", "2"),
            ("ReplicasPerNodeGroup", "0"),
        ],
        placed: true,
        tls: false,
        token: None,
        sharded: true,
        read_endpoints: 0,
    },
    Row {
        case: "a group in no VPC of the account",
        id: "own-address-vpc-less",
        extra: &[("NumCacheClusters", "2"), ("AutomaticFailoverEnabled", "true")],
        placed: false,
        tls: false,
        token: None,
        sharded: false,
        read_endpoints: 2,
    },
];

/// Stand up the cache subnet group the placed rows sit in.
async fn subnet_group(emulator: &Emulator) {
    let subnets = account_subnet_ids(emulator).await;
    let created = emulator
        .call(
            "CreateCacheSubnetGroup",
            &subnet_group_params(
                SUBNET_GROUP,
                "the subnets the groups of this suite sit in",
                &subnets[..2],
            ),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateCacheSubnetGroup must answer 200, got {} {}",
        created.status, created.body
    );
}

/// Create the group of `row`, make the transition the clock owes it due, and read it back until
/// it reports `available` — the moment a client takes its endpoints.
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

/// Every endpoint the settled group reports, as `(what it is, address, port)`: the role endpoints
/// of a group whose keyspace is not partitioned or the configuration endpoint of one whose is,
/// and each member's own read endpoint.
fn published_endpoints(row: &Row, described: &Reply) -> Vec<(String, String, String)> {
    let mut endpoints: Vec<(String, String, String)> = Vec::new();
    let group_endpoints: &[(&str, &str, &str)] = match row.sharded {
        true => &[(
            "the configuration endpoint",
            "ConfigurationEndpoint/Address",
            "ConfigurationEndpoint/Port",
        )],
        false => &[
            (
                "the writer endpoint",
                "NodeGroup/PrimaryEndpoint/Address",
                "NodeGroup/PrimaryEndpoint/Port",
            ),
            (
                "the reader endpoint",
                "NodeGroup/ReaderEndpoint/Address",
                "NodeGroup/ReaderEndpoint/Port",
            ),
        ],
    };
    for (what, address_path, port_path) in group_endpoints {
        let (address, port) = endpoint_of(described, address_path, port_path, row.case);
        endpoints.push(((*what).to_string(), address, port));
    }
    let addresses = described.all("NodeGroupMember/ReadEndpoint/Address");
    let ports = described.all("NodeGroupMember/ReadEndpoint/Port");
    let members = described.all("NodeGroupMember/CacheClusterId");
    assert_eq!(
        (addresses.len(), ports.len()),
        (row.read_endpoints, row.read_endpoints),
        "case {:?}: the group must report {} member read endpoint(s), got {addresses:?} / \
         {ports:?} in {}",
        row.case,
        row.read_endpoints,
        described.body
    );
    for ((member, address), port) in members.iter().zip(addresses).zip(ports) {
        endpoints.push((
            format!("{member}'s read endpoint"),
            address.to_string(),
            port.to_string(),
        ));
    }
    endpoints
}

/// Assert that `address`:`port` is a pair a client that was handed it can reach this emulator at:
/// an address in the loopback block the core binds its listeners on, which is where this
/// emulator's own endpoint is in every test of this crate — never a hostname of this service's
/// own composing, which no resolver of a client's answers.
fn assert_published_at_an_own_address(case: &str, what: &str, address: &str, port: &str) {
    let parsed: IpAddr = address.trim_matches(['[', ']']).parse().unwrap_or_else(|_| {
        panic!(
            "case {case:?}: {what} must be published at an address a connection to it is accepted \
             at, got the name {address:?}, which nothing on a client's machine resolves"
        )
    });
    assert!(
        parsed.is_loopback(),
        "case {case:?}: {what} must be published on the interface this emulator's listeners are \
         bound on, got {address:?}"
    );
    let parsed: Option<u16> = port.parse().ok();
    assert!(
        parsed.is_some_and(|port| port > 0),
        "case {case:?}: {what} must carry the port the cache's engine accepts connections on, got \
         {port:?}"
    );
}

/// Open a session on `address`:`port` as the row's clients reach it, send `PING`, and answer with
/// what the cache replied — a group behind a token authenticating first, which is what such a
/// cache serves anything only after.
async fn ping_the_published_endpoint(
    emulator: &Emulator,
    row: &Row,
    what: &str,
    address: &str,
    port: &str,
) -> Resp {
    let mut session = match row.tls {
        true => open_tls_in_vpc(emulator, row.case, address, port).await,
        false => open_in_vpc(emulator, row.case, address, port).await,
    };
    if let Some(token) = row.token {
        let accepted = command(row.case, &mut session, &["AUTH", token]).await;
        assert_eq!(
            accepted,
            Resp::Status("OK".to_string()),
            "case {:?}: the group's own token must authenticate a session on {what}, got \
             {accepted:?}",
            row.case
        );
    }
    command(row.case, &mut session, &["PING"]).await
}

#[tokio::test]
async fn every_endpoint_a_group_publishes_is_an_own_address_that_answers_resp() {
    let emulator = Emulator::new();
    subnet_group(&emulator).await;

    for row in ROWS {
        let described = available_group(&emulator, row).await;
        let endpoints = published_endpoints(row, &described);
        assert!(
            !endpoints.is_empty(),
            "case {:?}: the settled group must publish an endpoint, got {}",
            row.case,
            described.body
        );
        let mut distinct: BTreeSet<(String, String)> = BTreeSet::new();
        for (what, address, port) in &endpoints {
            assert_published_at_an_own_address(row.case, what, address, port);
            let answered = ping_the_published_endpoint(&emulator, row, what, address, port).await;
            assert_eq!(
                answered,
                Resp::Status("PONG".to_string()),
                "case {:?}: {what}, published at {address}:{port}, must answer PING, got \
                 {answered:?}",
                row.case
            );
            distinct.insert((address.clone(), port.clone()));
        }
        // The group's own endpoints are the group's, not a member's: a client that reads the
        // writer and the reader is handed two endpoints, so neither of them is the other.
        if !row.sharded {
            let roles: BTreeSet<(String, String)> = endpoints
                .iter()
                .filter(|(what, _, _)| what.ends_with("writer endpoint") || what.ends_with("reader endpoint"))
                .map(|(_, address, port)| (address.clone(), port.clone()))
                .collect();
            let expected = match row.read_endpoints {
                // A shard with no replica serves its reads from the member holding the primary
                // role, so a group in no VPC of the account — whose role endpoints carry the
                // address of that member — publishes one pair for both roles there.
                1 if !row.placed => 1,
                _ => 2,
            };
            assert_eq!(
                roles.len(),
                expected,
                "case {:?}: the group must publish {expected} role endpoint address(es), got \
                 {roles:?}",
                row.case
            );
        }
    }
}

#[tokio::test]
async fn a_group_behind_an_auth_token_refuses_a_command_sent_before_auth() {
    // The group of the table that carries a token, reached at the endpoint the control plane
    // published for it: the one leg a client of a protected cache depends on.
    let emulator = Emulator::new();
    subnet_group(&emulator).await;
    let row = ROWS
        .iter()
        .find(|row| row.token.is_some())
        .expect("the table carries a group behind a token");
    let described = available_group(&emulator, row).await;
    assert_eq!(
        described.text("ReplicationGroup/AuthTokenEnabled"),
        Some("true"),
        "case {:?}: the group must report that it carries a token, got {}",
        row.case,
        described.body
    );
    let (address, port) = endpoint_of(
        &described,
        "NodeGroup/PrimaryEndpoint/Address",
        "NodeGroup/PrimaryEndpoint/Port",
        row.case,
    );
    assert_published_at_an_own_address(row.case, "the writer endpoint", &address, &port);

    // The rows of this leg: what the session has sent when it issues the command. A command
    // before `AUTH` is refused, and the cache serves the session only once its own token has
    // been accepted.
    let mut session = open_tls_in_vpc(&emulator, row.case, &address, &port).await;
    for (case, sent) in [
        ("before AUTH, a read", vec!["GET", "key"]),
        ("before AUTH, a write", vec!["SET", "key", "value"]),
        ("before AUTH, a ping", vec!["PING"]),
    ] {
        let refused = command(case, &mut session, &sent).await;
        assert_eq!(
            refused,
            Resp::Error("NOAUTH Authentication required.".to_string()),
            "case {case:?}: {sent:?} on an unauthenticated session must be refused, got \
             {refused:?}"
        );
    }
    let wrong = command("the wrong token", &mut session, &["AUTH", "not-the-token"]).await;
    assert_eq!(
        wrong.error_code(),
        Some("WRONGPASS"),
        "case \"the wrong token\": a token the group does not carry must authenticate nobody, got \
         {wrong:?}"
    );
    assert_eq!(
        command("the group's token", &mut session, &["AUTH", TOKEN]).await,
        Resp::Status("OK".to_string()),
        "case \"the group's token\": the token the group was created with must authenticate"
    );
    for (case, sent, expected) in [
        (
            "after AUTH, a write",
            vec!["SET", "key", "value"],
            Resp::Status("OK".to_string()),
        ),
        (
            "after AUTH, a read",
            vec!["GET", "key"],
            Resp::Bulk("value".to_string()),
        ),
        (
            "after AUTH, a ping",
            vec!["PING"],
            Resp::Status("PONG".to_string()),
        ),
    ] {
        let answered = command(case, &mut session, &sent).await;
        assert_eq!(
            answered, expected,
            "case {case:?}: {sent:?} must be served on an authenticated session, got {answered:?}"
        );
    }
}

#[tokio::test]
async fn a_transit_encryption_endpoint_answers_no_resp_in_the_clear() {
    // The same protected group, dialled at the pair it published — in the CLEAR. A cache whose
    // in-transit encryption is required is served TLS from the first byte, so a plaintext
    // session is answered no RESP at all.
    let emulator = Emulator::new();
    subnet_group(&emulator).await;
    let row = ROWS
        .iter()
        .find(|row| row.tls)
        .expect("the table carries a group with in-transit encryption");
    let described = available_group(&emulator, row).await;
    assert_eq!(
        described.text("ReplicationGroup/TransitEncryptionEnabled"),
        Some("true"),
        "case {:?}: the group must report in-transit encryption, got {}",
        row.case,
        described.body
    );
    let (address, port) = endpoint_of(
        &described,
        "NodeGroup/PrimaryEndpoint/Address",
        "NodeGroup/PrimaryEndpoint/Port",
        row.case,
    );
    let mut session = dialed_in_vpc_from(&emulator, row.case, &address, &port, None)
        .await
        .unwrap_or_else(|error| {
            panic!(
                "case {:?}: the published endpoint {address}:{port} must be an address this \
                 emulator serves, got {error}",
                row.case
            )
        });
    // Every command form a client's first write takes, in the clear: a `PING`, and the `AUTH`
    // such a client would send first.
    for (case, sent) in [
        ("a ping in the clear", "*1\r\n$4\r\nPING\r\n".to_string()),
        (
            "an AUTH in the clear",
            format!("*2\r\n$4\r\nAUTH\r\n${}\r\n{TOKEN}\r\n", TOKEN.len()),
        ),
    ] {
        // A write on a connection the server has already closed is an error of its own, which
        // is itself the refusal this asserts.
        if session.write_all(sent.as_bytes()).await.is_err() {
            continue;
        }
        let _ = session.flush().await;
        let mut answer = [0u8; 64];
        let read = ::tokio::time::timeout(UNANSWERED_AFTER, session.read(&mut answer)).await;
        let served = match read {
            // Nothing arrived before a deadline no client would wait past: nothing was served.
            Err(_elapsed) => None,
            // The connection ended, or failed: nothing was served either.
            Ok(Err(_)) | Ok(Ok(0)) => None,
            Ok(Ok(count)) => Some(answer[..count].to_vec()),
        };
        if let Some(bytes) = served {
            let marker = bytes[0];
            assert!(
                !matches!(marker, b'+' | b'-' | b':' | b'$' | b'*'),
                "case {case:?}: a transit-encryption endpoint must answer no RESP reply in the \
                 clear, got {:?}",
                String::from_utf8_lossy(&bytes)
            );
        }
    }

    // And the control: over TLS, the same published pair serves the authenticated session.
    let mut secured = open_tls_in_vpc(&emulator, row.case, &address, &port).await;
    assert_eq!(
        command("over TLS", &mut secured, &["AUTH", TOKEN]).await,
        Resp::Status("OK".to_string()),
        "case \"over TLS\": the published endpoint must serve a client that opens the handshake \
         the cache answers"
    );
    assert_eq!(
        command("over TLS", &mut secured, &["PING"]).await,
        Resp::Status("PONG".to_string()),
        "case \"over TLS\": an authenticated session on the published endpoint is served"
    );
}

#[tokio::test]
async fn a_failover_moves_what_the_writer_endpoint_reaches_and_not_the_address_it_publishes() {
    // A role endpoint belongs to the GROUP: which member answers there is whichever holds the
    // role when a connection is opened, so a failover moves what a client reaches without
    // moving what the control plane published — the property the DNS name AWS gives a role has.
    let emulator = Emulator::new();
    subnet_group(&emulator).await;
    let row = ROWS
        .iter()
        .find(|row| row.placed && row.read_endpoints == 2 && row.token.is_none())
        .expect("the table carries a placed group with a replica");
    let described = available_group(&emulator, row).await;
    let (address, port) = endpoint_of(
        &described,
        "NodeGroup/PrimaryEndpoint/Address",
        "NodeGroup/PrimaryEndpoint/Port",
        row.case,
    );
    let members: Vec<String> = described
        .all("NodeGroupMember/CacheClusterId")
        .into_iter()
        .map(str::to_string)
        .collect();
    let roles: Vec<String> = described
        .all("NodeGroupMember/CurrentRole")
        .into_iter()
        .map(str::to_string)
        .collect();
    let demoted = members
        .iter()
        .zip(&roles)
        .find(|(_, role)| role.as_str() == "primary")
        .map(|(member, _)| member.clone())
        .expect("the group reports the member holding the primary role");
    let mut writer = open_in_vpc(&emulator, "before the failover", &address, &port).await;
    assert_eq!(
        command("before the failover", &mut writer, &["SET", "written", "before"]).await,
        Resp::Status("OK".to_string()),
        "the writer endpoint must take a write before the failover"
    );

    let failed_over = emulator
        .call(
            "TestFailover",
            &params(&[
                ("ReplicationGroupId", row.id),
                ("NodeGroupId", "0001"),
            ]),
        )
        .await;
    assert_eq!(
        failed_over.status, 200,
        "TestFailover must answer 200, got {} {}",
        failed_over.status, failed_over.body
    );
    every_pending_change_due_in(&emulator, Duration::ZERO);
    let settled = poll_until(
        &emulator,
        REGION,
        row.case,
        "the promoted member holding the primary role",
        "DescribeReplicationGroups",
        &params(&[("ReplicationGroupId", row.id)]),
        |reply| {
            reply.text("ReplicationGroup/Status") == Some("available")
                && reply.all("NodeGroupMember/CacheClusterId").first()
                    != Some(&demoted.as_str())
        },
    )
    .await;
    let (after_address, after_port) = endpoint_of(
        &settled,
        "NodeGroup/PrimaryEndpoint/Address",
        "NodeGroup/PrimaryEndpoint/Port",
        row.case,
    );
    assert_eq!(
        (after_address.as_str(), after_port.as_str()),
        (address.as_str(), port.as_str()),
        "the address the writer endpoint is published at must not move when the role does"
    );

    // What the published pair REACHES is the promoted member: a write is taken there, and the
    // demoted member — dialled at its own read endpoint — refuses one, which is what tells the
    // two apart.
    let mut writer = open_in_vpc(&emulator, "after the failover", &address, &port).await;
    assert_eq!(
        command("after the failover", &mut writer, &["SET", "written", "after"]).await,
        Resp::Status("OK".to_string()),
        "the writer endpoint must take a write once the role has moved"
    );
    assert_eq!(
        command("after the failover", &mut writer, &["GET", "written"]).await,
        Resp::Bulk("after".to_string()),
        "the promoted member serves the one keyspace the group holds"
    );
    let demoted_endpoint = settled
        .all("NodeGroupMember/CacheClusterId")
        .into_iter()
        .zip(settled.all("NodeGroupMember/ReadEndpoint/Address"))
        .zip(settled.all("NodeGroupMember/ReadEndpoint/Port"))
        .find(|((member, _), _)| *member == demoted.as_str())
        .map(|((_, address), port)| (address.to_string(), port.to_string()))
        .expect("the demoted member reports its own read endpoint");
    let mut old = open_in_vpc(
        &emulator,
        "the demoted member",
        &demoted_endpoint.0,
        &demoted_endpoint.1,
    )
    .await;
    let refused = command("the demoted member", &mut old, &["SET", "written", "on-the-replica"]).await;
    assert_eq!(
        refused.error_code(),
        Some("READONLY"),
        "the demoted member must refuse a write, which is what makes the writer endpoint the \
         promoted member's: got {refused:?}"
    );
}
