// SPDX-License-Identifier: CC0-1.0

//! Whether every address this service hands a client to DIAL is a socket this process really
//! accepts connections at, driven end to end over the same `MultiServiceRouter` the emulator
//! serves from (the shared harness in `tests/all/kafka_harness.rs`).
//!
//! RULE under test: an address a client is told to connect to — every `host:port` of every
//! `bootstrapBrokerString*` member, every broker the `Metadata` answer behind one of them
//! reports, and the coordinator a `FindCoordinator` names — is an address THIS emulator
//! answers at: a host it answers that name under, at a port the core assigned a socket of its
//! own, and never a name in a zone Amazon Web Services serves its own endpoints in. A client
//! resolves the pair it was handed and then dials it, so a host nothing answers for is an
//! address no client can use, however it is spelled.
//!
//! Amazon MSK publishes one PORT per access method, shared by its broker nodes, and names its
//! nodes by the node's own `b-<index>` label on the one cluster DNS name every node shares —
//! the name `ListNodes` reports for it. Here that name is the node's IDENTITY and not an
//! address to dial: this emulator answers it where it answers names at all, in the register of
//! the planes it serves in process and in the DNS of the cluster's client VPC, while what every
//! published pair carries is the `host:port` the method's own socket accepts connections at —
//! the only address a client that resolves nothing of this process's naming can reach.
//!
//! The rows differ along what the rule generalises over: how many broker nodes the cluster
//! holds (one, two, three), how many client subnets they are spread over, and which access
//! methods the cluster entitles (in the clear, over TLS, over each SASL mechanism, and the
//! public and multi-VPC siblings of those).

use std::collections::{BTreeMap, BTreeSet};

use ::kafka_protocol::messages::{
    ApiKey, FindCoordinatorRequest, FindCoordinatorResponse, MetadataRequest, MetadataResponse,
};
use ::kafka_protocol::protocol::StrBytes;
use ::service_common::dialable_data_planes::DialablePlanes;

use crate::bootstrap_broker_cardinality::{published, split};
// The wire a published member is served over, and the per-node name the control plane holds:
// the suites that read either share one reading of it rather than each keeping a copy.
use crate::bootstrap_endpoints_are_served_here::encrypted;
use crate::bootstrap_hosts_name_each_broker::reported_names;
use crate::broker_data_plane::Client;
use crate::kafka_harness::{ClusterRequest, Emulator};

/// The consumer group a `FindCoordinator` below asks about. Any string is a group id; this
/// one only has to be the SAME in both asks, since a group has exactly one coordinator.
const GROUP: &str = "sim2real-published-addresses";

/// One row: the cluster to stand up, how many broker nodes it holds, and one member it is
/// known to publish — which is what the wait below looks for.
struct Row {
    case: &'static str,
    brokers: i32,
    created: ClusterRequest,
    awaited: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // `NumberOfBrokerNodes` is `__integerMin1Max15`, so one node is the published
            // minimum: one pair, and no sibling to be told apart from.
            case: "one broker node, in the clear and over TLS",
            brokers: 1,
            created: ClusterRequest {
                client_broker: Some("TLS_PLAINTEXT"),
                unauthenticated: Some(true),
                brokers: 1,
                subnets: vec!["subnet-a"],
                ..ClusterRequest::named("dialable-one")
            },
            awaited: "bootstrapBrokerString",
        },
        Row {
            case: "two broker nodes over two subnets, in the clear and over TLS",
            brokers: 2,
            created: ClusterRequest {
                client_broker: Some("TLS_PLAINTEXT"),
                unauthenticated: Some(true),
                brokers: 2,
                subnets: vec!["subnet-a", "subnet-b"],
                ..ClusterRequest::named("dialable-two")
            },
            awaited: "bootstrapBrokerString",
        },
        Row {
            // Both SASL mechanisms, whose members are published beside the TLS one: a SASL
            // socket serves nothing before its exchange, but `ApiVersions` is what a client
            // negotiates with before it authenticates, so each pair is still dialled.
            case: "three broker nodes on both SASL mechanisms over TLS",
            brokers: 3,
            created: ClusterRequest {
                client_broker: Some("TLS"),
                sasl_scram: Some(true),
                sasl_iam: Some(true),
                brokers: 3,
                subnets: vec!["subnet-a", "subnet-b", "subnet-c"],
                ..ClusterRequest::named("dialable-three-sasl")
            },
            awaited: "bootstrapBrokerStringSaslScram",
        },
        Row {
            // The public and multi-VPC siblings of a scheme are access methods of their own,
            // so this row publishes several methods at once.
            case: "two broker nodes published publicly and over multi-VPC connectivity",
            brokers: 2,
            created: ClusterRequest {
                client_broker: Some("TLS"),
                tls_auth: Some(true),
                sasl_iam: Some(true),
                public_access: Some("SERVICE_PROVIDED_EIPS"),
                vpc_tls: Some(true),
                vpc_iam: Some(true),
                brokers: 2,
                subnets: vec!["subnet-a", "subnet-b"],
                ..ClusterRequest::named("dialable-two-public")
            },
            awaited: "bootstrapBrokerStringPublicSaslIam",
        },
    ]
}

/// Assert `host` is a host THIS emulator answers at: a name under the zone it announces its
/// own names in, or the address the core bound its listeners on — never a name in a zone
/// Amazon Web Services serves its own endpoints in, which is a name a client would resolve
/// away from this process.
fn assert_the_host_is_one_this_emulator_answers(host: &str, case: &str) {
    assert!(
        ::service_common::data_plane_addressing::names_the_loopback_interface(host),
        "case {case:?}: expected a host leading back to this emulator's own interface, got \
         {host:?}"
    );
    assert!(
        !::service_common::data_plane_addressing::addresses_an_aws_endpoint(host),
        "case {case:?}: a published host must name no endpoint of AWS's own, got {host:?}"
    );
    assert!(
        ::service_common::data_plane_addressing::is_host_shaped(host),
        "case {case:?}: a published host must be host-shaped, got {host:?}"
    );
}

/// RULE: see the module docs.
#[tokio::test]
async fn every_address_a_client_is_handed_is_a_socket_this_emulator_bound() {
    let emulator = Emulator::new();
    let rows = rows();
    let mut clusters = Vec::new();
    // Created first, together: the move out of `CREATING` is one the CLOCK owes each cluster,
    // so the rows serve their spans alongside each other rather than one after another.
    for row in &rows {
        clusters.push(emulator.create_ok(&row.created).await);
    }
    let planes = DialablePlanes::of(&*emulator.engine)
        .expect("the engine vends the register of the planes it serves");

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
        let brokers = usize::try_from(row.brokers).unwrap_or_default();
        // The names the control plane holds for the nodes: the identity `ListNodes` reports,
        // one of its own per node — which is what tells two brokers apart, while the ADDRESS
        // below is the one socket this emulator answers the method at.
        let names = reported_names(&emulator, cluster, case).await;
        let identities: BTreeSet<String> = names
            .values()
            .map(|name| name.to_ascii_lowercase())
            .collect();
        assert_eq!(
            identities.len(),
            brokers,
            "case {case:?}: expected a name of its own for every broker node, got {names:?}"
        );

        let mut hosts: BTreeSet<String> = BTreeSet::new();
        for (member, pairs) in &members {
            let probe = format!("{case} / {member}");
            // ONE PAIR PER BROKER NODE, every one of them the address the method's socket
            // accepts connections at: what a client takes from the string is where to
            // bootstrap, and it dials the pair exactly as given.
            assert_eq!(
                pairs.len(),
                brokers,
                "case {probe:?}: expected one hostname:port pair per broker node, got {pairs:?}"
            );
            let distinct: BTreeSet<&String> = pairs.iter().collect();
            assert_eq!(
                distinct.len(),
                1,
                "case {probe:?}: expected every pair to be the address this emulator answers \
                 the method at, got {pairs:?}"
            );
            let mut ports: BTreeSet<u16> = BTreeSet::new();
            for pair in pairs {
                let (host, port) = split(pair, &probe);
                assert_the_host_is_one_this_emulator_answers(&host, &probe);
                // And it is ANSWERED at that port: the register of the planes this
                // emulator serves in process holds a record under it, which is the vantage
                // point a VPC-only bootstrap address is reachable from.
                assert!(
                    planes.dialable(&host, port).is_some(),
                    "case {probe:?}: {pair:?} must resolve to a plane this emulator serves"
                );
                ports.insert(port);
                hosts.insert(host.to_ascii_lowercase());
            }
            assert_eq!(
                ports.len(),
                1,
                "case {probe:?}: expected every entry to carry the access method's one port, \
                 got {ports:?} in {pairs:?}"
            );

            // Every pair is DIALLED as published, over the wire its method is served on, and
            // the broker behind it negotiates the protocol.
            for pair in pairs {
                let session = format!("{probe} / {pair}");
                let mut client = match encrypted(member) {
                    true => Client::tls(&session, pair).await,
                    false => Client::plaintext(&session, pair).await,
                };
                let negotiated = client.api_versions(&session).await;
                assert_eq!(
                    negotiated.error_code, 0,
                    "case {session:?}: the broker behind {pair:?} must negotiate ApiVersions, \
                     got error {}",
                    negotiated.error_code
                );
            }
        }
        // ONE HOST across every method: a cluster's brokers are answered at the address this
        // emulator is reached on, so two methods differ in their port alone.
        assert_eq!(
            hosts.len(),
            1,
            "case {case:?}: expected the one host this emulator answers its broker sockets at \
             under every access method, got {hosts:?}"
        );

        // And the addresses the BROKER ITSELF hands back are the same ones: a client that
        // bootstraps re-resolves the cluster from its `Metadata` and dials the broker that
        // leads its partitions, and asks `FindCoordinator` where its group is coordinated —
        // so those answers have to be addresses this emulator accepts connections at too.
        // Asked over the method a client reaches with no credential, which is the one this
        // suite can drive before a SASL exchange.
        let Some((member, pairs)) = members
            .iter()
            .find(|(member, _)| !encrypted(member))
        else {
            continue;
        };
        let mut coordinators: BTreeSet<(i32, String)> = BTreeSet::new();
        for pair in pairs {
            let probe = format!("{case} / {member} / {pair}");
            let mut client = Client::plaintext(&probe, pair).await;
            client.api_versions(&probe).await;
            let metadata: MetadataResponse = client
                .call(
                    &probe,
                    ApiKey::Metadata,
                    9,
                    &MetadataRequest::default().with_topics(None),
                )
                .await;
            let reported: BTreeMap<i32, String> = metadata
                .brokers
                .iter()
                .map(|broker| {
                    (
                        broker.node_id.0,
                        format!("{}:{}", broker.host.as_str(), broker.port),
                    )
                })
                .collect();
            assert_eq!(
                reported.len(),
                brokers,
                "case {probe:?}: expected Metadata to report the cluster's {brokers} broker \
                 nodes, got {reported:?}"
            );
            for (node_id, address) in &reported {
                let (host, _port) = split(address, &probe);
                assert_the_host_is_one_this_emulator_answers(&host, &probe);
                assert!(
                    pairs.contains(address),
                    "case {probe:?}: expected broker {node_id} to be reported at one of the \
                     pairs {pairs:?} the string publishes, got {address:?}"
                );
            }
            // The pairs the string lists are in node-id order, so the address reported for a
            // node is the one that node is published at.
            assert_eq!(
                reported.values().cloned().collect::<Vec<String>>(),
                pairs.clone(),
                "case {probe:?}: expected each broker node at the pair published for it, got \
                 {reported:?}"
            );

            let coordinator: FindCoordinatorResponse = client
                .call(
                    &probe,
                    ApiKey::FindCoordinator,
                    2,
                    &FindCoordinatorRequest::default()
                        .with_key(StrBytes::from_static_str(GROUP))
                        .with_key_type(0),
                )
                .await;
            let answered = format!("{}:{}", coordinator.host.as_str(), coordinator.port);
            let (host, _port) = split(&answered, &probe);
            assert_the_host_is_one_this_emulator_answers(&host, &probe);
            assert_eq!(
                reported.get(&coordinator.node_id.0),
                Some(&answered),
                "case {probe:?}: expected the coordinator to be named at the address its own \
                 node is published at, got {answered:?} for node {} among {reported:?}",
                coordinator.node_id.0
            );
            coordinators.insert((coordinator.node_id.0, answered));
        }
        // One group has one coordinator, whichever of the cluster's brokers was asked.
        assert_eq!(
            coordinators.len(),
            1,
            "case {case:?}: one group has one coordinator, got {coordinators:?}"
        );
    }
}
