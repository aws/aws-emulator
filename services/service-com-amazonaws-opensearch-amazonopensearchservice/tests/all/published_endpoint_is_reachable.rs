// SPDX-License-Identifier: CC0-1.0

//! That the endpoint a domain PUBLISHES is one a client of this emulator can really send to.
//!
//! RULE, one level above the recorded case: **the member a control plane publishes as the
//! endpoint a client submits data-plane requests to carries an address that client can open a
//! connection to on this emulator — this process's own `host[:port]` with the reserved path
//! that names the service's data plane and the resource behind it — and the request a client
//! sends to exactly that value, with nothing added and nothing resolved, is answered by that
//! resource. A name a resolver on the client's machine answers with no port this emulator
//! bound is never published: a client that does exactly what
//! `DomainStatus$Endpoint` ("the domain-specific endpoint used to submit index, search, and
//! data upload requests to the domain") tells it to would then reach no data plane at all,
//! while the control plane kept reporting the domain as up.**
//!
//! What a case here asserts is that the published value is USED: every request below is built
//! from the value the control plane handed it, split the way a client splits a base address it
//! appends a path to ([`super::published_domain_address::split_address`]) — never from the
//! domain's name, its ARN or the `host:port` of the listener the emulator opened beside the
//! front door. A published value that named nothing this process answers could not pass a row.
//!
//! The rows span what the rule generalises over: the engine the domain runs (an OpenSearch
//! release and a legacy Elasticsearch one), the domain name across its modelled length
//! (`DomainName`, 3..28) and two domains in one store — so an answer could not be the one
//! domain a single-domain store leaves no choice about — and, per domain, the request a client
//! sends to the published value: the cluster banner at its root, an index create, a document
//! write, the read of that document back, a search over it and a bulk load, which is the whole
//! shape of what a client configured with that endpoint does.
//!
//! Every call travels the real wire path — an HTTP request through the multi-service router
//! into the mounted service — so what is asserted is what a client sees. The control-plane
//! harness is this crate's own ([`super::domain_lifecycle`]) and the published-address helpers
//! come from [`super::published_domain_address`]; this suite adds no second copy of either.

use serde_json::{json, Value};

use super::domain_lifecycle::{settled_domain, Emulator, DEFAULT_ACCESS_KEY_ID};
use super::published_domain_address::{
    addresses_the_domains_plane, at_address, published_endpoint, split_address,
};

/// One domain the rule is read on: the engine it runs and the name it is created under.
struct Row {
    case: &'static str,
    domain: &'static str,
    engine_version: &'static str,
}

/// The table: both engines a domain runs, at both ends of the modelled name length.
const ROWS: &[Row] = &[
    Row {
        case: "an OpenSearch domain at the shortest name",
        domain: "rch",
        engine_version: "OpenSearch_2.11",
    },
    Row {
        case: "a legacy Elasticsearch domain at the longest name",
        domain: "reachable-published-endpoint",
        engine_version: "Elasticsearch_7.10",
    },
];

/// A `CreateDomain` body for one row: the smallest cluster the model admits, so what a row
/// observes is the published address and not a placement decision.
fn create_body(row: &Row) -> Value {
    json!({
        "DomainName": row.domain,
        "EngineVersion": row.engine_version,
        "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
    })
}

/// RULE: the address `DomainStatus$Endpoint` publishes is this emulator's own endpoint with
/// the domain named in the reserved path, and every request a client sends to that very value
/// is answered by that domain.
#[tokio::test]
async fn the_published_endpoint_is_an_address_this_emulator_answers_the_domain_at() {
    let emulator = Emulator::new();
    let account = ::engine::emulator_account_id();

    // Every domain is created before the first wait, so the provisioning spans the clock owes
    // the rows overlap instead of running end to end.
    for row in ROWS {
        let created = emulator.create(create_body(row)).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 from CreateDomain, got {} with {:?}",
            row.case, created.status, created.body
        );
    }

    let mut published = Vec::new();
    for row in ROWS {
        let case = row.case;
        settled_domain(&emulator, row.domain).await;
        let address = published_endpoint(&emulator, row.domain, case).await;

        // The FORM: this emulator's own endpoint with the reserved path naming this service's
        // data plane and the domain behind it — an address a client opens a connection to,
        // and never a name a resolver on the client's machine answers with no port this
        // process bound.
        assert!(
            addresses_the_domains_plane(&address, row.domain),
            "case {case:?}: expected the address this emulator answers the domain at, got \
             {address:?}"
        );
        assert!(
            !::service_common::data_plane_addressing::addresses_an_aws_endpoint(
                split_address(&address).0
            ),
            "case {case:?}: a zone Amazon Web Services serves is never published, got \
             {address:?}"
        );
        assert_ne!(
            split_address(&address).1,
            "",
            "case {case:?}: expected the published address to name the domain in its path, got \
             {address:?}"
        );

        // And it is USED: every request below is built from that value alone.
        let banner = at_address(&emulator, &address, DEFAULT_ACCESS_KEY_ID, "GET", "/", None).await;
        assert_eq!(
            (banner.status, banner.body["cluster_name"].as_str()),
            (200, Some(format!("{account}:{}", row.domain).as_str())),
            "case {case:?}: expected the published address to answer this domain's own cluster, \
             got {} with {:?}",
            banner.status,
            banner.body
        );

        let index = "reachable";
        let created_index = at_address(
            &emulator,
            &address,
            DEFAULT_ACCESS_KEY_ID,
            "PUT",
            &format!("/{index}"),
            Some(json!({ "settings": { "index": { "number_of_shards": 1 } } })),
        )
        .await;
        assert_eq!(
            created_index.status, 200,
            "case {case:?}: expected the index create at {address:?} to be served, got {} with \
             {:?}",
            created_index.status, created_index.body
        );

        let written = at_address(
            &emulator,
            &address,
            DEFAULT_ACCESS_KEY_ID,
            "PUT",
            &format!("/{index}/_doc/1?refresh=true"),
            Some(json!({ "domain": row.domain })),
        )
        .await;
        assert!(
            matches!(written.status, 200 | 201),
            "case {case:?}: expected the write at {address:?} to be taken, got {} with {:?}",
            written.status,
            written.body
        );
        let read = at_address(
            &emulator,
            &address,
            DEFAULT_ACCESS_KEY_ID,
            "GET",
            &format!("/{index}/_doc/1"),
            None,
        )
        .await;
        assert_eq!(
            read.body["_source"]["domain"].as_str(),
            Some(row.domain),
            "case {case:?}: expected the document to read back through {address:?}, got {} with \
             {:?}",
            read.status,
            read.body
        );
        let searched = at_address(
            &emulator,
            &address,
            DEFAULT_ACCESS_KEY_ID,
            "POST",
            &format!("/{index}/_search"),
            Some(json!({ "query": { "match_all": {} } })),
        )
        .await;
        assert_eq!(
            (
                searched.body["hits"]["total"]["value"].as_i64(),
                searched.body["hits"]["hits"][0]["_source"]["domain"].as_str(),
            ),
            (Some(1), Some(row.domain)),
            "case {case:?}: expected the search at {address:?} to select the written document, \
             got {} with {:?}",
            searched.status,
            searched.body
        );

        // A bulk load is what an ingest client sends to the published endpoint, and it carries
        // a body that is not one JSON document: it is answered there too.
        let (authority, prefix) = split_address(&address);
        let stream = format!(
            "{}\n{}\n",
            json!({ "index": { "_index": index, "_id": "2" } }),
            json!({ "domain": row.domain }),
        );
        let loaded = super::domain_rest_data_plane::rest_payload(
            &emulator,
            DEFAULT_ACCESS_KEY_ID,
            authority,
            "POST",
            &format!("{prefix}/_bulk"),
            stream,
        )
        .await;
        assert_eq!(
            (loaded.status, loaded.body["errors"].as_bool()),
            (200, Some(false)),
            "case {case:?}: expected the bulk load at {address:?} to be served, got {} with {:?}",
            loaded.status,
            loaded.body
        );

        published.push((row.domain, address));
    }

    // No two domains publish one address: the address names the domain it reaches.
    let addresses: Vec<&String> = published.iter().map(|(_, address)| address).collect();
    assert_ne!(
        addresses[0], addresses[1],
        "case \"two domains in one store\": expected each to publish its own address, got \
         {addresses:?}"
    );
    // And each address keeps answering for its OWN domain while both exist, so neither row's
    // answers above came from whichever domain happened to be the only one.
    for (domain, address) in &published {
        let banner = at_address(&emulator, address, DEFAULT_ACCESS_KEY_ID, "GET", "/", None).await;
        assert_eq!(
            banner.body["cluster_name"].as_str(),
            Some(format!("{account}:{domain}").as_str()),
            "case {domain:?}: expected {address:?} to keep answering for its own domain, got {} \
             with {:?}",
            banner.status,
            banner.body
        );
    }
}
