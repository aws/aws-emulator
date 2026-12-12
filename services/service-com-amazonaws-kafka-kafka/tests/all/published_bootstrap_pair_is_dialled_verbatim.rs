// SPDX-License-Identifier: CC0-1.0

//! Whether a published bootstrap pair is reachable by a client that holds NOTHING of this
//! emulator's own naming, driven end to end over the same `MultiServiceRouter` the emulator
//! serves from (the shared harness in `tests/all/kafka_harness.rs`).
//!
//! RULE under test: every `host:port` this service publishes for a caller to dial — each entry
//! of every `bootstrapBrokerString*` member, and every broker the `Metadata` answer behind one
//! of them reports — carries an address THIS emulator accepts connections at: the host a core
//! listener of its own was bound on, which is an ADDRESS of this machine and not a name some
//! resolver has to be taught. A client reads the pair, hands the host to its own stock resolver
//! and then to its socket, so a host that only this process can resolve is an address no client
//! can use, however well formed it looks.
//!
//! What this adds to the suites beside it: `bootstrap_endpoints_are_served_here` and
//! `bootstrap_addresses_dialled_as_published` open their sessions through this crate's shared
//! Kafka client, which dials the PORT of a pair on the loopback literal, and
//! `bootstrap_host_is_resolved_and_answered` hands the host to the register of the planes this
//! emulator serves in process — so none of them fails when the published HOST is a name only
//! this emulator answers. This suite takes the pair exactly as published: it resolves the host
//! through the platform's own resolver and opens a real TCP connection to `(host, port)` as
//! written, which is what a customer of this emulator does.
//!
//! The rows differ along what the rule generalises over: how many broker nodes stand behind the
//! published address (one, two, three, and the model's own maximum), how many client subnets
//! they are spread over, and which access-method families the cluster publishes — in the clear,
//! over TLS, over each SASL mechanism, and the public, multi-VPC and dual-stack siblings of
//! those. The boundary is the cluster kind that holds no broker node of its own (MSK
//! Serverless), which publishes the one endpoint it stands behind.
//!
//! Amazon MSK gives every broker node a host of its own and shares one port per access method
//! across them. This emulator shares BOTH, because the socket the core binds for a method
//! answers at one address: what the pairs of a string number is the cluster's broker nodes, and
//! the one DISTINCT address they carry is the one a client can dial. How many distinctly
//! addressed broker endpoints a cluster stands behind is a separate question, with an open issue
//! of its own; the assertions below are about the pair being dialable, which is this suite's
//! subject.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};

use ::tokio::net::TcpStream;

use crate::bootstrap_broker_cardinality::{published, split};
use crate::broker_data_plane::Client;
use crate::kafka_harness::{ClusterRequest, Emulator};

/// Assert the HOST of a published pair is an address this emulator is reached on, as a client
/// that resolves nothing of this emulator's own naming reads it.
///
/// Two readings, both of them the customer's: the workspace's own question of whether the host
/// leads back to this process, and then whether the host is the very ADDRESS this emulator's
/// listeners are bound on rather than a NAME — the published host of a plane served on a core
/// listener is what
/// `service_common::data_plane_addressing::published_listener_authority` says the listener is
/// dialable at, which for the interface the core binds unless an operator names another (the
/// loopback one, `Ipv4Addr::LOCALHOST`, and the configuration these rows run) is that address
/// written as an address. The first reading is the RULE; the second is what the rule yields
/// for this bind, and is what [`accepts_a_connection_as_published`] then dials.
fn assert_the_host_is_one_a_foreign_client_can_use(host: &str, case: &str) {
    assert!(
        ::service_common::data_plane_addressing::names_the_loopback_interface(host),
        "case {case:?}: expected a host this emulator is reached at, got {host:?}"
    );
    assert!(
        !::service_common::data_plane_addressing::addresses_an_aws_endpoint(host),
        "case {case:?}: a published host must name no endpoint of AWS's own, got {host:?}"
    );
    let bound = IpAddr::V4(Ipv4Addr::LOCALHOST);
    assert_eq!(
        host.trim_matches(['[', ']']).parse::<IpAddr>().ok(),
        Some(bound),
        "case {case:?}: expected the address the core binds this emulator's listeners on \
         ({bound}) — a client of this emulator resolves no name of its own — got {host:?}"
    );
}

/// Open a real connection to the pair EXACTLY as published, and answer whether this emulator
/// accepted it.
///
/// [`assert_the_host_is_one_a_foreign_client_can_use`] has pinned `host` to the address the core
/// binds this emulator's listeners on before this is called, and the target here is picked by
/// MATCHING the published host against it — so the pair dialled is the pair published, the
/// target is a port of THIS emulator, and a published host that is anything else is named here
/// rather than dialled.
async fn accepts_a_connection_as_published(host: &str, port: u16) -> std::io::Result<()> {
    match host.trim_matches(['[', ']']) {
        "127.0.0.1" => TcpStream::connect(("127.0.0.1", port)).await.map(|_| ()),
        other => panic!(
            "the published host {other:?} is not the loopback address the core binds this \
             emulator's listeners on"
        ),
    }
}

/// One row: the cluster to stand up, how many broker nodes it holds, whether it is created
/// through the serverless body, and one member it is known to publish — which is what the wait
/// below looks for.
struct Row {
    case: &'static str,
    name: &'static str,
    brokers: usize,
    serverless: bool,
    created: ClusterRequest,
    awaited: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // `NumberOfBrokerNodes` is `__integerMin1Max15`, so one node is the published
            // minimum: one pair, in the clear and over TLS.
            case: "one broker node reached in the clear and over TLS",
            name: "dialled-verbatim-one",
            brokers: 1,
            serverless: false,
            created: ClusterRequest {
                client_broker: Some("TLS_PLAINTEXT"),
                unauthenticated: Some(true),
                brokers: 1,
                subnets: vec!["subnet-a"],
                ..ClusterRequest::named("dialled-verbatim-one")
            },
            awaited: "bootstrapBrokerString",
        },
        Row {
            case: "two broker nodes reached over both SASL mechanisms",
            name: "dialled-verbatim-two",
            brokers: 2,
            serverless: false,
            created: ClusterRequest {
                client_broker: Some("TLS"),
                sasl_scram: Some(true),
                sasl_iam: Some(true),
                brokers: 2,
                subnets: vec!["subnet-a", "subnet-b"],
                ..ClusterRequest::named("dialled-verbatim-two")
            },
            awaited: "bootstrapBrokerStringSaslScram",
        },
        Row {
            // Every remaining member family: the public and multi-VPC siblings of a scheme are
            // access methods of their own, and a dual-stack cluster offers each method it
            // publishes over both network layers.
            case: "three broker nodes published publicly, over multi-VPC and on both layers",
            name: "dialled-verbatim-three",
            brokers: 3,
            serverless: false,
            created: ClusterRequest {
                client_broker: Some("TLS"),
                tls_auth: Some(true),
                sasl_iam: Some(true),
                public_access: Some("SERVICE_PROVIDED_EIPS"),
                vpc_tls: Some(true),
                vpc_iam: Some(true),
                network_type: Some("DUAL"),
                brokers: 3,
                subnets: vec!["subnet-a", "subnet-b", "subnet-c"],
                ..ClusterRequest::named("dialled-verbatim-three")
            },
            awaited: "bootstrapBrokerStringPublicSaslIam",
        },
        Row {
            // The model's own maximum: the most nodes one published address stands for.
            case: "the largest cluster the model admits, in one subnet",
            name: "dialled-verbatim-fifteen",
            brokers: 15,
            serverless: false,
            created: ClusterRequest {
                client_broker: Some("TLS_PLAINTEXT"),
                unauthenticated: Some(true),
                brokers: 15,
                subnets: vec!["subnet-a"],
                ..ClusterRequest::named("dialled-verbatim-fifteen")
            },
            awaited: "bootstrapBrokerString",
        },
        Row {
            // The boundary: MSK Serverless provisions its brokers itself, so it holds no node
            // of its own and publishes the one endpoint it stands behind, on its one method.
            case: "an MSK Serverless cluster authenticating with IAM",
            name: "dialled-verbatim-serverless",
            brokers: 1,
            serverless: true,
            created: ClusterRequest::named("dialled-verbatim-serverless"),
            awaited: "bootstrapBrokerStringSaslIam",
        },
    ]
}

/// RULE: see the module docs — every published pair is dialled EXACTLY as published, through
/// the platform's own resolver and a real socket.
#[tokio::test]
async fn every_published_pair_is_dialled_exactly_as_published() {
    let emulator = Emulator::new();
    let rows = rows();
    let mut clusters = Vec::new();
    // Created first, together: the move out of `CREATING` is one the CLOCK owes each cluster,
    // so the rows serve their spans alongside each other rather than one after another.
    for row in &rows {
        clusters.push(match row.serverless {
            true => {
                emulator
                    .create_serverless_ok(
                        row.name,
                        &[vec!["subnet-0a1b2c3d", "subnet-1b2c3d4e"]],
                        Some(true),
                    )
                    .await
            }
            false => emulator.create_ok(&row.created).await,
        });
    }

    let mut dialled = 0_usize;
    for (row, cluster) in rows.iter().zip(&clusters) {
        let case = row.case;
        // A cluster still provisioning publishes no endpoints, and that move is one the clock
        // owes it, so this LOOKS AGAIN until it publishes rather than waiting out a span.
        emulator
            .published_bootstrap(cluster, row.awaited, case)
            .await;
        let members = published(&emulator, cluster, case).await;
        assert!(
            members.iter().any(|(member, _)| member == row.awaited),
            "case {case:?}: expected {} to be published, got {members:?}",
            row.awaited
        );
        for (member, pairs) in &members {
            let probe = format!("{case} / {member}");
            // One pair per broker node the cluster holds: what a client that splits the string
            // counts is the cluster's nodes.
            assert_eq!(
                pairs.len(),
                row.brokers,
                "case {probe:?}: expected one hostname:port pair per broker node, got {pairs:?}"
            );
            for pair in pairs.iter().collect::<BTreeSet<&String>>() {
                let (host, port) = split(pair, &probe);
                assert_the_host_is_one_a_foreign_client_can_use(&host, &probe);
                // THE PAIR AS PUBLISHED, through the platform's own resolver: a client hands
                // the host and the port it read to `getaddrinfo` and dials what comes back.
                let resolved: Vec<std::net::SocketAddr> = (host.as_str(), port)
                    .to_socket_addrs()
                    .unwrap_or_else(|error| {
                        panic!(
                            "case {probe:?}: {pair:?} must resolve through the platform's own \
                             resolver, got {error}"
                        )
                    })
                    .collect();
                assert!(
                    !resolved.is_empty()
                        && resolved.iter().all(|address| address.ip().is_loopback()),
                    "case {probe:?}: expected {pair:?} to resolve to this machine's loopback \
                     interface, got {resolved:?}"
                );
                // And a real connection to it is ACCEPTED: the socket the core bound for this
                // access method is listening at the very address the string published.
                let accepted = accepts_a_connection_as_published(&host, port).await;
                assert!(
                    accepted.is_ok(),
                    "case {probe:?}: {pair:?} must accept a connection as published, got {:?}",
                    accepted.err()
                );
                dialled += 1;
            }
        }

        // And the broker behind the published address speaks the protocol and reports its
        // brokers at addresses of the same kind: a client that bootstraps re-resolves the
        // cluster from its `Metadata` and dials what it is told there. Asked over the method a
        // client reaches with no credential, which is the one this suite can drive before a
        // SASL exchange.
        let Some((member, pairs)) = members
            .iter()
            .find(|(member, _)| member.as_str() == "bootstrapBrokerString")
        else {
            continue;
        };
        let bootstrap = pairs
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: {member} carries no pair"));
        let probe = format!("{case} / {member} / {bootstrap}");
        let mut client = Client::plaintext(&probe, bootstrap).await;
        let negotiated = client.api_versions(&probe).await;
        assert_eq!(
            negotiated.error_code, 0,
            "case {probe:?}: the broker behind {bootstrap:?} must negotiate ApiVersions, got \
             error {}",
            negotiated.error_code
        );
        let reported: Vec<String> = client
            .metadata(&probe)
            .await
            .brokers
            .iter()
            .map(|broker| format!("{}:{}", broker.host.as_str(), broker.port))
            .collect();
        assert_eq!(
            reported.len(),
            row.brokers,
            "case {probe:?}: expected Metadata to report the cluster's {} broker nodes, got \
             {reported:?}",
            row.brokers
        );
        for address in &reported {
            let (host, _port) = split(address, &probe);
            assert_the_host_is_one_a_foreign_client_can_use(&host, &probe);
            assert!(
                pairs.contains(address),
                "case {probe:?}: expected every broker to be reported at one of the published \
                 pairs {pairs:?}, got {address:?}"
            );
        }
    }
    assert!(
        dialled >= rows.len(),
        "every row must have published an address to dial, got {dialled} across {} rows",
        rows.len()
    );
}
