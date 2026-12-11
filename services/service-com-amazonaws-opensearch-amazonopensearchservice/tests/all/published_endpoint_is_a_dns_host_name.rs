// SPDX-License-Identifier: CC0-1.0

//! The FORM of every endpoint a domain's descriptor publishes, and that the published one is
//! answered.
//!
//! RULE, one level above the recorded case: **the member that publishes the endpoint a client
//! SENDS its index, search and data-upload requests to carries an address that client can open
//! a connection to on this emulator — this process's own `host[:port]` with the reserved path
//! that names this service's data plane and the domain behind it — and that address is
//! ANSWERED by the domain it names. A host published BESIDE it, for an address of the domain
//! AWS gives a name of its own (`$EndpointV2` and every host of `$Endpoints`), carries that
//! name: a DNS HOST NAME, two or more dotted labels with no port, no path and no address
//! literal, as `ServiceUrl` documents it ("the domain endpoint to which index and search
//! requests are submitted. For example,
//! `search-imdb-movies-oopcnjfn6ugo.eu-west-1.es.amazonaws.com`",
//! `smithy_query(query="shape",shape="ServiceUrl")`). What is never published is a name
//! nothing on the client's machine resolves to a port this emulator bound: a client that does
//! exactly what the API tells it to would reach no data plane at all.**
//!
//! The rows span what the rule generalises over: every access mode a domain publishes an
//! endpoint in (public, public dual-stack, inside a VPC, dual-stack inside a VPC), so every
//! member that carries one is covered; the domain name at both ends of its modelled length
//! (`DomainName`, 3..28); and every reader of a descriptor (the single-domain read and the
//! batch read). The per-domain suffix label and the Region are values, not part of the
//! contract, so what a case asserts is the form and the labels.
//!
//! Every case drives the real wire path — a `restJson1` request through the multi-service
//! router into the mounted service — so what is asserted is what a client sees. The
//! control-plane harness is this crate's own ([`super::domain_lifecycle`]) and the
//! published-endpoint helpers come from [`super::published_domain_address`]; this suite adds no
//! second copy of either.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::domain_lifecycle::{settled_domain, Emulator, DEFAULT_ACCESS_KEY_ID, PREFIX, REGION};
use super::published_domain_address::{
    addresses_the_domains_plane, at_address, names_a_host, published_endpoint,
};

/// How many labels a host published BESIDE the public endpoint carries: the resource label,
/// the Region and the two of this service's own domain, or the three of its dual-stack one.
const PUBLISHED_HOST_LABELS: [usize; 2] = [4, 5];

/// One access mode to publish an endpoint in: how the domain is created, and which members of
/// its descriptor carry a host once it is up.
struct Row {
    case: &'static str,
    domain: &'static str,
    /// The `VPCOptions` the create carries, if any — a domain is reached inside a VPC exactly
    /// when it holds them.
    vpc_options: Option<Value>,
    /// The `IPAddressType` the create asks for, if any: one of `ipv4` and `dualstack`
    /// (`smithy_query(query="shape",shape="IPAddressType")`), or neither.
    ip_address_type: Option<&'static str>,
    /// The members that carry a host for this domain, sorted — `Endpoints.<key>` for a host of
    /// the VPC-access map.
    members: &'static [&'static str],
}

/// The table: both access modes over the `IPAddressType` values that decide whether a domain
/// has a dual-stack endpoint beside its IPv4 one, and the domain name at both ends of its
/// modelled length (`DomainName`, length 3..28).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a public domain naming no IPAddressType, at the shortest name",
            domain: "hn1",
            vpc_options: None,
            ip_address_type: None,
            members: &["Endpoint"],
        },
        Row {
            case: "a public dualstack domain, at the longest name",
            domain: "hostname-published-dualstack",
            vpc_options: None,
            ip_address_type: Some("dualstack"),
            members: &["Endpoint", "EndpointV2"],
        },
        Row {
            case: "a domain reached inside a VPC",
            domain: "hostname-vpc",
            vpc_options: Some(json!({
                "SubnetIds": ["subnet-0123456789abcdef0"],
                "SecurityGroupIds": ["sg-0123456789abcdef0"],
            })),
            ip_address_type: Some("ipv4"),
            members: &["Endpoints.vpc"],
        },
        Row {
            case: "a dualstack domain reached inside a VPC",
            domain: "hostname-vpc-dualstack",
            vpc_options: Some(json!({ "SubnetIds": ["subnet-00000000000000001"] })),
            ip_address_type: Some("dualstack"),
            members: &["Endpoints.vpc", "Endpoints.vpcv2"],
        },
    ]
}

/// A `CreateDomain` body for one row.
fn create_body(row: &Row) -> Value {
    let mut body = json!({
        "DomainName": row.domain,
        "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
    });
    if let Some(vpc_options) = &row.vpc_options {
        body["VPCOptions"] = vpc_options.clone();
    }
    if let Some(ip_address_type) = row.ip_address_type {
        body["IPAddressType"] = json!(ip_address_type);
    }
    body
}

/// Every member of `status` that carries an endpoint host, as `(member, host)` sorted by
/// member: the public endpoint, its dual-stack twin, and each host of the VPC-access map.
///
/// A member present but not a string fails the case rather than being skipped, so a malformed
/// answer cannot read as an absent host.
fn published_hosts(status: &Value, case: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for member in ["Endpoint", "EndpointV2"] {
        match &status[member] {
            Value::Null => {}
            Value::String(host) => found.push((member.to_string(), host.clone())),
            other => panic!("case {case:?}: expected {member} to be a string, got {other:?}"),
        }
    }
    match &status["Endpoints"] {
        Value::Null => {}
        Value::Object(map) => {
            for (key, host) in map {
                let host = host.as_str().unwrap_or_else(|| {
                    panic!("case {case:?}: expected a host under Endpoints[{key:?}], got {host:?}")
                });
                found.push((format!("Endpoints.{key}"), host.to_string()));
            }
        }
        other => panic!("case {case:?}: expected an Endpoints map or none, got {other:?}"),
    }
    found.sort();
    found
}

/// `DescribeDomains` over one domain — the BATCH reader of a descriptor, so a case can hold
/// both readers to the same rule.
async fn described_in_batch(emulator: &Emulator, domain: &str) -> Value {
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/opensearch/domain-info"),
            Some(json!({ "DomainNames": [domain] })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case DescribeDomains({domain:?}): expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["DomainStatusList"][0].clone()
}

/// RULE: the member that publishes the endpoint a client sends to carries an address this
/// emulator answers, every host published beside it carries a DNS host name, and both are the
/// same value on every reader and on every read.
#[tokio::test]
async fn every_published_endpoint_is_an_address_a_client_of_this_emulator_reaches() {
    let emulator = Emulator::new();
    let table = rows();

    // Every domain is created before the one wait below, so the provisioning spans the clock
    // owes the rows overlap instead of running end to end.
    for row in &table {
        let created = emulator.create(create_body(row)).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 from CreateDomain, got {} with {:?}",
            row.case, created.status, created.body
        );
    }

    let mut public_endpoints: BTreeSet<String> = BTreeSet::new();
    for row in &table {
        let case = row.case;
        settled_domain(&emulator, row.domain).await;
        let read = emulator.describe(row.domain).await;
        let status = read.body["DomainStatus"].clone();
        let published = published_hosts(&status, case);
        let members: Vec<&str> = published.iter().map(|(member, _)| member.as_str()).collect();
        assert_eq!(
            members, row.members,
            "case {case:?}: expected the members {:?} to publish a host, got {published:?}",
            row.members
        );

        for (member, host) in &published {
            if member == "Endpoint" {
                // The PUBLISHED public endpoint: the address THIS emulator answers its whole
                // surface at, with the reserved path that names this service's data plane and
                // the domain behind it, because a client opens a connection to the value it
                // was handed.
                assert!(
                    addresses_the_domains_plane(host, row.domain),
                    "case {case:?}: expected the address this emulator answers the domain at, \
                     got {host:?}"
                );
                assert!(
                    !::service_common::data_plane_addressing::addresses_an_aws_endpoint(host),
                    "case {case:?}: a zone Amazon Web Services serves is never published, got \
                     {host:?}"
                );
                public_endpoints.insert(host.clone());
                continue;
            }
            assert!(
                names_a_host(host),
                "case {case:?} ({member}): expected a dotted DNS host name with no port and no \
                 path, got {host:?}"
            );
            assert!(
                !host.contains(':') && !host.contains('/') && !host.contains("://"),
                "case {case:?} ({member}): a host name carries no port, no path and no scheme, \
                 got {host:?}"
            );
            assert!(
                host.parse::<std::net::IpAddr>().is_err(),
                "case {case:?} ({member}): a host name is no address literal, got {host:?}"
            );
            let labels: Vec<&str> = host.split('.').collect();
            assert!(
                PUBLISHED_HOST_LABELS.contains(&labels.len()),
                "case {case:?} ({member}): expected <label>.<region>.<service domain>, got \
                 {host:?}"
            );
            assert!(
                !labels[0].is_empty(),
                "case {case:?} ({member}): expected a resource label, got {host:?}"
            );
        }

        // A read does not move the value, and the batch reader publishes the same hosts: a
        // caller that stored what one reader told it keeps a name that still resolves.
        let again = emulator.describe(row.domain).await;
        assert_eq!(
            published_hosts(&again.body["DomainStatus"], case),
            published,
            "case {case:?}: expected two reads to publish the same hosts"
        );
        assert_eq!(
            published_hosts(&described_in_batch(&emulator, row.domain).await, case),
            published,
            "case {case:?} (DescribeDomains): expected the batch reader to publish the same \
             hosts"
        );
    }

    // And no two domains publish one address: the address names the domain it reaches.
    let publishing: Vec<&Row> = table
        .iter()
        .filter(|row| row.members.contains(&"Endpoint"))
        .collect();
    assert_eq!(
        public_endpoints.len(),
        publishing.len(),
        "case \"every public domain\": expected one address per domain, got \
         {public_endpoints:?}"
    );
}

/// The domain whose published address the serving rows address, and a second one so an answer
/// could not be the only domain a single-domain store leaves no choice about.
const SERVED: [&str; 2] = ["hostname-served-first", "hostname-served-second"];

/// RULE: the address the control plane publishes is ANSWERED by the domain it names — the
/// whole path of the request past it stays the client's, and an address of the same shape that
/// names no domain of this store is answered by nothing.
#[tokio::test]
async fn the_published_host_name_is_answered_by_the_domain_it_names() {
    let emulator = Emulator::new();
    let account = ::engine::emulator_account_id();
    for domain in SERVED {
        let created = emulator
            .create(json!({
                "DomainName": domain,
                "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
                "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
            }))
            .await;
        assert_eq!(
            created.status, 200,
            "case \"CreateDomain({domain:?})\": expected 200, got {} with {:?}",
            created.status, created.body
        );
    }

    for domain in SERVED {
        settled_domain(&emulator, domain).await;
        let host = published_endpoint(&emulator, domain, domain).await;

        // The banner at the ROOT of the published name is this domain's own cluster: the name
        // resolved the domain rather than any domain.
        let banner = at_address(&emulator, &host, DEFAULT_ACCESS_KEY_ID, "GET", "/", None).await;
        assert_eq!(
            (banner.status, banner.body["cluster_name"].as_str()),
            (200, Some(format!("{account}:{domain}").as_str())),
            "case {domain:?}: expected the published name {host:?} to answer this domain's own \
             cluster, got {} with {:?}",
            banner.status,
            banner.body
        );

        // And a document written through it reads back through it: the name is the whole
        // address, with every path segment the client's own.
        let written = at_address(
            &emulator,
            &host,
            DEFAULT_ACCESS_KEY_ID,
            "PUT",
            "/catalog/_doc/1",
            Some(json!({ "title": domain })),
        )
        .await;
        assert!(
            matches!(written.status, 200 | 201),
            "case {domain:?}: expected the write at {host:?} to be taken, got {} with {:?}",
            written.status,
            written.body
        );
        let read = at_address(
            &emulator,
            &host,
            DEFAULT_ACCESS_KEY_ID,
            "GET",
            "/catalog/_doc/1",
            None,
        )
        .await;
        assert_eq!(
            read.body["_source"]["title"].as_str(),
            Some(domain),
            "case {domain:?}: expected the document to read back through {host:?}, got {} with \
             {:?}",
            read.status,
            read.body
        );
    }

    // An address OF THE SAME SHAPE that names no domain of this store is answered by nothing:
    // the published address reaches the domain because the store holds it, not because of its
    // shape. The same holds for the name this emulator announces for a domain it does not
    // hold.
    let namespace = ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE;
    let zone = ::service_common::data_plane_addressing::LOOPBACK_ZONE;
    for absent in [
        format!(
            "{}/{namespace}/es/hostname-absent",
            super::published_domain_address::emulator_authority()
        ),
        format!("search-hostname-absent-a1b2c3d4e5f6.{REGION}.es.{zone}"),
    ] {
        let answered =
            at_address(&emulator, &absent, DEFAULT_ACCESS_KEY_ID, "GET", "/", None).await;
        assert!(
            !(200..300).contains(&answered.status),
            "case \"an address no domain publishes\": expected {absent:?} to reach no data \
             plane, got {} with {:?}",
            answered.status,
            answered.body
        );
    }
}
