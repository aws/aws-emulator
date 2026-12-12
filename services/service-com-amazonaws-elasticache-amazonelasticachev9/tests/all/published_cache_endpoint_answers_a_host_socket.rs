// SPDX-License-Identifier: CC0-1.0

//! That a published cache endpoint which carries the pair of the SOCKET serving it answers an
//! ordinary socket of THIS MACHINE — dialled exactly as it was published, host and port — and that
//! many connections to it at once are served by one engine over one keyspace.
//!
//! RULE: an endpoint a service publishes for a resource's data plane is an address a connection to
//! that resource is ACCEPTED at, dialled exactly as published, with nothing resolving, rewriting or
//! re-spelling it on the way (`Endpoint`, "represents the information required for client programs
//! to connect to a cache node"). A SERVERLESS cache's two endpoints carry the host and the port of
//! the socket serving each role — no request configures a port for them — so each of them is a pair
//! a socket of this machine really reaches, and what answers there is that cache's own engine: the
//! increments many connections send to one key are applied one at a time, so each reply is the
//! counter's next value and none of them is lost or handed out twice.
//!
//! WHICH endpoints these are, and why the clients differ: a REPLICATION GROUP's endpoints carry the
//! port the group's engine was configured to accept connections on
//! ([`crate::published_cache_endpoint_carries_the_configured_port`]), which is no port of this
//! process's own sockets, so the exact pair they publish is reached through the register of the
//! planes this emulator serves, the way the code this emulator runs inside the cache's VPC opens a
//! connection ([`crate::published_cache_endpoint_is_dialable`] dials each of them). The endpoints
//! under test here are the ones whose port IS their socket's, which a client of this machine dials
//! — a serverless cache's two roles, and a cache cluster's own endpoints
//! ([`crate::published_cache_endpoint_is_a_pair_a_client_dials`]).
//!
//! WHO is served at such an endpoint is the cache's security groups' to say, and the port those
//! rules are read against is the port the cache ENGINE accepts connections on
//! (`state::serverless_endpoint_ports`): the cache below is guarded by a group naming that engine
//! port alone, so a connection the rules did not admit would be dropped and the dials would fail.
//!
//! Every data-plane assertion goes over a socket of this machine dialled at the published pair and
//! a TLS handshake this emulator's own certificate answers — a serverless cache is served TLS-only,
//! which is the only way ElastiCache serves one. The control plane is driven through the production
//! router, the clock is driven rather than waited on, and nothing reaches into the service's state.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_pairs};
use crate::cache_data_plane::{command, endpoint_of, open_tls, Resp};
use crate::harness::{params, poll_until, settle_pending_changes, Emulator, REGION};

/// The serverless cache this suite drives, and the engine it runs.
const CACHE: &str = "host-socket-counter";
/// See [`CACHE`].
const ENGINE: &str = "valkey";

/// How many connections the concurrency case opens to the one published endpoint, and how many
/// `INCR`s each of them sends.
const CONCURRENT_SESSIONS: i64 = 8;
/// See [`CONCURRENT_SESSIONS`].
const INCREMENTS_PER_SESSION: i64 = 50;

#[tokio::test]
async fn concurrent_increments_at_a_published_endpoint_answered_on_a_host_socket_lose_none() {
    let emulator = Emulator::new();
    let subnets = account_subnet_ids(&emulator).await;
    // The rules a client writes so the clients of this cache may open a connection to it at all:
    // one per port the cache's ENGINE accepts connections on, for the two roles it publishes.
    let security_group = emulator.security_group_named(CACHE).await;
    let (writer_port, reader_port) = state::serverless_endpoint_ports(ENGINE);
    for port in [writer_port, reader_port] {
        emulator
            .authorize_tcp_ingress_from_anywhere(&security_group, port)
            .await;
    }
    let mut pairs = params(&[("ServerlessCacheName", CACHE), ("Engine", ENGINE)]);
    pairs.extend(subnet_pairs("SubnetId", &subnets[..2]));
    pairs.push((
        "SecurityGroupIds.SecurityGroupId.1".to_string(),
        security_group.clone(),
    ));
    let created = emulator.call("CreateServerlessCache", &pairs).await;
    assert_eq!(
        created.status, 200,
        "setup: CreateServerlessCache must answer 200, got {} {}",
        created.status, created.body
    );
    // The create reports the transient status and the clock owes the cache the settled one; a
    // suite drives that clock rather than waiting for it to pass.
    settle_pending_changes(&emulator);
    let described = poll_until(
        &emulator,
        REGION,
        CACHE,
        "the serverless cache reaching available",
        "DescribeServerlessCaches",
        &params(&[("ServerlessCacheName", CACHE)]),
        |reply| reply.text("Status") == Some("available"),
    )
    .await;
    let (address, port) = endpoint_of(&described, "Endpoint/Address", "Endpoint/Port", CACHE);

    // Every connection increments the SAME key, all of them at once, and each reply is the value
    // the counter took. The sessions are opened first — over ordinary sockets of this machine,
    // dialled at exactly what the control plane published — and then driven together, so every
    // one of them is live while the others are sending.
    let key = "one-key".to_string();
    let mut opened = Vec::new();
    for index in 0..CONCURRENT_SESSIONS {
        let what = format!("{CACHE}'s endpoint to session {index}");
        opened.push(open_tls(&what, &address, &port).await);
    }
    let mut sessions = Vec::new();
    for mut session in opened {
        let key = key.clone();
        sessions.push(::tokio::spawn(async move {
            let mut answered = Vec::with_capacity(INCREMENTS_PER_SESSION as usize);
            for _ in 0..INCREMENTS_PER_SESSION {
                answered.push(command(CACHE, &mut session, &["INCR", &key]).await);
            }
            answered
        }));
    }
    let mut counted: Vec<i64> = Vec::new();
    for session in sessions {
        let answered = session.await.expect("a session of this case must finish");
        for reply in answered {
            match reply {
                Resp::Integer(value) => counted.push(value),
                other => panic!("case {CACHE:?}: INCR {key} must answer an integer, got {other:?}"),
            }
        }
    }
    counted.sort_unstable();
    let expected: Vec<i64> = (1..=CONCURRENT_SESSIONS * INCREMENTS_PER_SESSION).collect();
    assert_eq!(
        counted, expected,
        "case {CACHE:?}: {CONCURRENT_SESSIONS} connections sending {INCREMENTS_PER_SESSION} INCRs \
         each must be answered the counter's every successive value exactly once, got {counted:?}"
    );

    // And a FRESH connection to the published endpoint reads that same total: the pair answers
    // every client out of the one keyspace, not a new one per connection.
    let mut again = open_tls("the endpoint after the increments", &address, &port).await;
    let read = command(CACHE, &mut again, &["GET", &key]).await;
    assert_eq!(
        read,
        Resp::Bulk((CONCURRENT_SESSIONS * INCREMENTS_PER_SESSION).to_string()),
        "case {CACHE:?}: GET {key} must answer the total of every increment, got {read:?}"
    );
}
