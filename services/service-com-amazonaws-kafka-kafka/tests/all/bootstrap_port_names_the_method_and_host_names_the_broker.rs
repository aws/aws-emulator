// SPDX-License-Identifier: CC0-1.0

//! WHAT each half of a published `hostname:port` pair identifies, driven end to end over the
//! same `MultiServiceRouter` the emulator serves from (the shared harness in
//! `tests/all/kafka_harness.rs`).
//!
//! RULE under test: in a bootstrap string, the PORT is a property of the ACCESS METHOD and the
//! HOST is the address THIS emulator accepts that method's connections at. So every entry of one
//! `bootstrapBrokerString*` member carries the SAME port — and two methods of one cluster never
//! share one, which is what lets a client, a security-group rule or a listener mapping read the
//! method off a port — and the same host, the one a client that dials the entry as given
//! reaches. The identity of a BROKER NODE is a DNS NAME of the form
//! `b-<broker-index>.<cluster DNS name>`, reported by `ListNodes`: the leading
//! label is that node's broker index and everything behind the first dot is the ONE cluster DNS
//! name every node of the cluster shares — the name this emulator answers that node under where
//! it answers names, and not a host a client is sent to dial.
//!
//! What this adds to the suites beside it: `bootstrap_broker_ports` and
//! `bootstrap_brokers_multi_auth_endpoints` assert the per-method port and
//! `bootstrap_hosts_name_each_broker` asserts the pairs are answered — neither asks
//! that the NAMES the control plane reports be per-broker names of the documented form with one
//! shared cluster DNS name behind them, which is what a client that addresses a single broker,
//! derives the cluster DNS name from a node's name or follows a broker through DNS depends on.
//!
//! The rows differ along what the rule generalises over: how many broker nodes the cluster holds
//! (one, two, three, and the model's own maximum of fifteen, where an index label carries two
//! digits), how many client subnets they are spread over, which access methods the cluster
//! enables (the plaintext and TLS pair, both SASL mechanisms, and the public, multi-VPC and
//! dual-stack siblings), and the cluster NAME the shared suffix is minted from (short,
//! hyphenated and one written in another case).

use std::collections::{BTreeMap, BTreeSet};

use crate::bootstrap_broker_cardinality::{published, split};
use crate::bootstrap_broker_ports::method_of;
use crate::bootstrap_hosts_name_each_broker::reported_names;
use crate::kafka_harness::{poll_until_active, ClusterRequest, Emulator};

/// One row: the cluster to stand up, how many broker nodes it holds, and one member it is known
/// to publish — which is what the wait below looks for.
struct Row {
    case: &'static str,
    brokers: i32,
    created: ClusterRequest,
    awaited: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The four methods a cluster that admits unauthenticated clients and both SASL
            // mechanisms over `TLS_PLAINTEXT` publishes: four ports, four strings, one set of
            // hosts.
            case: "two broker nodes, unauthenticated plus both SASL mechanisms",
            brokers: 2,
            created: ClusterRequest {
                client_broker: Some("TLS_PLAINTEXT"),
                unauthenticated: Some(true),
                sasl_scram: Some(true),
                sasl_iam: Some(true),
                brokers: 2,
                subnets: vec!["subnet-a", "subnet-b"],
                ..ClusterRequest::named("method-port-two-four-methods")
            },
            awaited: "bootstrapBrokerString",
        },
        Row {
            // `NumberOfBrokerNodes` is `__integerMin1Max15`, so one node is the published
            // minimum: one name, and no sibling to be told apart from.
            case: "one broker node in one subnet, in the clear",
            brokers: 1,
            created: ClusterRequest {
                client_broker: Some("PLAINTEXT"),
                brokers: 1,
                subnets: vec!["subnet-a"],
                ..ClusterRequest::named("method-port-one")
            },
            awaited: "bootstrapBrokerString",
        },
        Row {
            // The public and multi-VPC siblings of a scheme are methods of their own, and a
            // dual-stack cluster offers each of them over both network layers. The name is
            // written in another case, which the shared suffix is folded through.
            case: "three broker nodes published publicly, over multi-VPC and on both layers",
            brokers: 3,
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
                ..ClusterRequest::named("Method-Port-Three")
            },
            awaited: "bootstrapBrokerStringPublicSaslIam",
        },
        Row {
            // The largest cluster the model admits, which is where an index label carries two
            // digits — so a reader that sorts labels as text or takes one character is wrong
            // here and nowhere else.
            case: "the largest cluster the model admits, on SASL/SCRAM",
            brokers: 15,
            created: ClusterRequest {
                client_broker: Some("TLS"),
                sasl_scram: Some(true),
                brokers: 15,
                subnets: vec!["subnet-a"],
                ..ClusterRequest::named("method-port-fifteen-node-cluster")
            },
            awaited: "bootstrapBrokerStringSaslScram",
        },
    ]
}

/// RULE: see the module docs.
#[tokio::test]
async fn one_port_per_access_method_one_answered_host_and_a_broker_index_name_per_node() {
    let emulator = Emulator::new();
    let rows = rows();
    let mut clusters = Vec::new();
    // Created first, together: the move out of `CREATING` is one the CLOCK owes each cluster, so
    // the rows serve their spans alongside each other rather than one after another.
    for row in &rows {
        clusters.push(emulator.create_ok(&row.created).await);
    }

    for (row, cluster) in rows.iter().zip(&clusters) {
        let case = row.case;
        // A cluster still provisioning has no brokers to bootstrap against, so this LOOKS AGAIN
        // until it has settled rather than waiting out a span.
        poll_until_active(&emulator, cluster, case).await;
        emulator
            .published_bootstrap(cluster, row.awaited, case)
            .await;
        let members = published(&emulator, cluster, case).await;
        assert!(
            members.iter().any(|(member, _)| member == row.awaited),
            "case {case:?}: expected {} to be published, got {members:?}",
            row.awaited
        );
        // The name the control plane holds for each node: `ListNodes` reports it under
        // `BrokerNodeInfo$Endpoints`, and it is that node's identity — the broker index label on
        // the one cluster DNS name every node of the cluster shares.
        let held = reported_names(&emulator, cluster, case).await;
        let mut node_labels: BTreeSet<String> = BTreeSet::new();
        let mut node_suffixes: BTreeSet<String> = BTreeSet::new();
        for (id, name) in &held {
            let name = name.to_ascii_lowercase();
            let (label, suffix) = name.split_once('.').unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected broker {id} to be named b-<index>.<cluster DNS \
                     name>, got {name:?}"
                )
            });
            assert!(
                !suffix.is_empty(),
                "case {case:?}: expected a cluster DNS name behind broker {id}'s index label, \
                 got {name:?}"
            );
            node_labels.insert(label.to_string());
            node_suffixes.insert(suffix.to_string());
        }
        // THE LABELS ARE THE BROKER INDEXES, each node once.
        assert_eq!(
            node_labels,
            (1..=row.brokers)
                .map(|id| format!("b-{id}"))
                .collect::<BTreeSet<String>>(),
            "case {case:?}: expected the broker index labels of the cluster's nodes, got \
             {held:?}"
        );
        // AND ONE CLUSTER DNS NAME behind them, which is what a client derives the cluster's
        // own name from.
        assert_eq!(
            node_suffixes.len(),
            1,
            "case {case:?}: expected one shared cluster DNS name behind the index labels, got \
             {node_suffixes:?} in {held:?}"
        );

        let mut port_of_method: BTreeMap<&str, u16> = BTreeMap::new();
        let mut string_of_method: BTreeMap<&str, String> = BTreeMap::new();
        for (member, pairs) in &members {
            let probe = format!("{case} / {member}");
            // ONE ENTRY PER BROKER NODE: what a client that splits the string counts is the
            // cluster's nodes.
            assert_eq!(
                pairs.len(),
                usize::try_from(row.brokers).unwrap_or_default(),
                "case {probe:?}: expected one hostname:port pair per broker node, got {pairs:?}"
            );
            let mut ports: BTreeSet<u16> = BTreeSet::new();
            let mut hosts: BTreeSet<String> = BTreeSet::new();
            for pair in pairs {
                let (host, port) = split(pair, &probe);
                let host = host.to_ascii_lowercase();
                // THE HOST IS AN ADDRESS THIS EMULATOR ANSWERS: a client dials the entry as
                // given, so a host it cannot resolve is no address at all.
                assert!(
                    ::service_common::data_plane_addressing::names_the_loopback_interface(&host),
                    "case {probe:?}: expected the address this emulator answers the method at, \
                     got {pair:?}"
                );
                ports.insert(port);
                hosts.insert(host);
            }
            // THE PORT IS THE METHOD'S: one for the whole member, so a client that reads it off
            // one entry and reuses it for the others reaches the same method.
            assert_eq!(
                ports.len(),
                1,
                "case {probe:?}: expected every entry to carry the method's one port, got \
                 {ports:?} in {pairs:?}"
            );
            // AND THE HOST IS ONE: the address the method's socket was bound on.
            assert_eq!(
                hosts.len(),
                1,
                "case {probe:?}: expected every entry to carry the host this emulator answers \
                 the method at, got {hosts:?} in {pairs:?}"
            );
            let method = method_of(member, &probe);
            let port = ports.iter().copied().next().unwrap_or_default();
            // Two members of ONE method publish one string on one port: an `Ipv6` member is that
            // method reached over another network layer.
            if let Some(already) = port_of_method.get(method) {
                assert_eq!(
                    *already, port,
                    "case {probe:?}: two members of the {method} method must publish one port, \
                     got {port} beside {already}"
                );
            }
            if let Some(already) = string_of_method.get(method) {
                assert_eq!(
                    already,
                    &pairs.join(","),
                    "case {probe:?}: two members of the {method} method must publish the same \
                     string, got {pairs:?} beside {already:?}"
                );
            }
            port_of_method.insert(method, port);
            string_of_method.insert(method, pairs.join(","));
        }

        // ACROSS THE METHODS: a port of its own for each, so the four strings of a cluster that
        // enables four methods are four distinct values on four distinct ports.
        let distinct_ports: BTreeSet<u16> = port_of_method.values().copied().collect();
        assert_eq!(
            distinct_ports.len(),
            port_of_method.len(),
            "case {case:?}: expected a port of its own for every access method, got \
             {port_of_method:?}"
        );
        let distinct_strings: BTreeSet<&String> = string_of_method.values().collect();
        assert_eq!(
            distinct_strings.len(),
            string_of_method.len(),
            "case {case:?}: expected one distinct string per access method, got \
             {string_of_method:?}"
        );

        // Reporting the endpoints changes nothing a later caller sees: a second read answers the
        // same strings.
        let again = published(&emulator, cluster, case).await;
        assert_eq!(
            again, members,
            "case {case:?}: a second read must answer the same strings, got {again:?} after \
             {members:?}"
        );
    }
}
