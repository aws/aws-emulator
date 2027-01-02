// SPDX-License-Identifier: CC0-1.0

//! Whether the host of a published `Repository$repositoryUri` is one a client OFF THIS PROCESS
//! can resolve — the half a reader inside this process cannot answer for itself.
//!
//! The rule under test: **a `host:port` this service publishes for a client to dial resolves to
//! the interface this emulator's listeners are bound on with nothing of this emulator's own to
//! consult — an address literal of that interface, the name RFC 6761 reserves for it, a name UNDER
//! that reserved zone, which the same RFC reserves for the same interface, or the host this
//! emulator is served under — and never a name in a zone nothing answers with that interface. The
//! path after the first `/` is exactly `Repository$repositoryName`.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations": the value is handed to a container client, which splits it
//! on the first `/`, RESOLVES the authority and opens a connection to it. On AWS that authority is
//! the registry's own DNS name (`AuthorizationData$proxyEndpoint`: "The Amazon ECR registry URL
//! format is `https://aws_account_id.dkr.ecr.region.amazonaws.com`"), a name every client's
//! resolver answers with hosts serving the registry API. What carries over to an emulator is that
//! the value RESOLVES for whoever holds it and that the registry answers there — so those same
//! labels are published over the zone RFC 6761 reserves for the loopback interface, which reserves
//! `localhost` "and any names falling within `.localhost.`" for that interface, so a resolver off
//! this process answers such a name with the interface the core bound. A name in ANY OTHER zone
//! resolves for the readers of this process (which compare hosts) and for nothing else: a client
//! that resolves names through its own operating system is answered nothing for it, so the push and
//! the pull the member documents cannot be made at all.
//!
//! What this suite adds to its siblings — `crate::published_repository_uri_is_a_bound_socket` and
//! `crate::published_authority_is_a_bound_socket_by_one_reading`, which read the address through
//! this workspace's own predicates, and
//! `crate::published_repository_uri_host_is_one_this_process_answers_on`, which holds the port —
//! is the SPELLING test made WITHOUT those predicates: the host is compared against the forms a
//! resolver off this process answers, written out here, so a host nothing but this process's own
//! readers resolve fails these rows however plausible its labels.
//!
//! The rows differ along what the rule generalises over: the address this emulator's own API is
//! served at, the Region — and so the partition — whose registry holds the repository, the
//! repository-name forms `RepositoryName`'s pattern admits, and the operation reporting the
//! repository (the create, a read by name, the registry's own listing, and the delete, which
//! echoes what it removed).
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use serde_json::{json, Value};

use crate::wire::{
    at, emulator_served_at_with_engine, ok_in_region, registry_connect_and_get,
    registry_socket_address,
};

/// The one DNS name RFC 6761 reserves for the loopback interface, written out here rather than
/// imported so a published host that only this process's own readers resolve fails these rows.
///
/// Source: RFC 6761 section 6.3, which reserves `localhost` — the name every resolver answers
/// with that interface — "and any names falling within `.localhost.`" in the same sentence, so a
/// name UNDER that zone is answered with the same interface and a name in any other zone is
/// answered by nobody.
const LOOPBACK_NAME: &str = "localhost";

/// The addresses the rows serve this emulator's own API at: two ports of the loopback interface,
/// an IPv6 socket, the reserved name itself, and a host an operator serves the process under.
const SERVED_BASES: [(&str, &str); 5] = [
    ("a loopback literal", "https://127.0.0.1:9297"),
    ("another port of that interface", "https://127.0.0.1:34567"),
    ("an IPv6 loopback socket", "https://[::1]:9443"),
    ("the reserved loopback name", "https://localhost:9297"),
    ("a host an operator serves it under", "https://registry.emulator.test:8443"),
];

/// The Regions the rows hold repositories in — commercial, isolated and GovCloud partitions, so
/// the partition a Region belongs to cannot decide the published host.
const HOLDING_REGIONS: [&str; 3] = ["us-east-1", "cn-north-1", "us-gov-west-1"];

/// The repository names the rows span — forms `RepositoryName`'s pattern admits: the shortest its
/// `@length(min: 2)` allows, a plain name, and a namespaced one whose own `/` follows the
/// authority's.
const REPOSITORY_NAMES: [&str; 3] = ["ab", "resolvable", "team/resolvable"];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// The host of `authority`, without its port and without the brackets an IPv6 literal carries.
fn bare_host(authority: &str) -> String {
    let host = match authority.starts_with('[') {
        // `[<v6>]:<port>` — the brackets end the host, whatever colons it holds.
        true => authority
            .split_once(']')
            .map_or(authority, |(host, _port)| host)
            .trim_start_matches('['),
        false => authority
            .rsplit_once(':')
            .map_or(authority, |(host, _port)| host),
    };
    host.trim_end_matches('.').to_string()
}

/// Assert that `authority` is spelled so a resolver OFF this process answers it: an address
/// literal, the reserved loopback name, a name under that reserved zone, or the host this emulator
/// is served under — and that nothing is prefixed to the operator's own serving host, which
/// reserves nothing under it.
fn assert_resolvable_off_this_process(case: &str, authority: &str, served_host: &str) {
    let host = bare_host(authority);
    let lowered = host.to_ascii_lowercase();
    let spelled_as_an_address = host.parse::<std::net::IpAddr>().is_ok();
    let spelled_in_the_reserved_zone = lowered == LOOPBACK_NAME
        || lowered.ends_with(&format!(".{LOOPBACK_NAME}"));
    let spelled_as_the_serving_host = host.eq_ignore_ascii_case(served_host);
    assert!(
        spelled_as_an_address || spelled_in_the_reserved_zone || spelled_as_the_serving_host,
        "case {case:?}: expected a host a resolver off this process answers — an address \
         literal, {LOOPBACK_NAME:?} or a name under it, or the serving host {served_host:?} — got \
         {host:?} in {authority:?}"
    );
    // The same statement from the other side for a host of an operator's own: that name reserves
    // nothing beneath it, so nothing may be prefixed to it.
    if !served_host.eq_ignore_ascii_case(LOOPBACK_NAME) {
        assert!(
            !lowered.ends_with(&format!(".{}", served_host.to_ascii_lowercase())),
            "case {case:?}: expected nothing prefixed to {served_host:?}, got {host:?} in \
             {authority:?}"
        );
    }
}

/// Read the `Repository` at `pointer`, assert its `repositoryUri` is `<authority>/<name>` whose
/// authority resolves off this process, and answer that authority.
fn assert_published_uri(
    case: &str,
    body: &Value,
    pointer: &str,
    name: &str,
    served_host: &str,
) -> String {
    let uri = text(case, body, &format!("{pointer}/repositoryUri"));
    let (authority, path) = uri
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: expected <authority>/<repository>, got {uri:?}"));
    assert_eq!(
        path, name,
        "case {case:?}: expected the repository's own name as the path of {uri:?}, got {path:?}"
    );
    assert_resolvable_off_this_process(case, authority, served_host);
    authority.to_string()
}

/// RULE: every operation that reports a `Repository` publishes its `repositoryUri` on a host a
/// client off this process resolves, and the registry API answers at that very value — while the
/// registry's own documented name over the same socket is served beside it.
#[tokio::test]
async fn every_published_repository_uri_resolves_for_a_client_off_this_process() {
    for (served_case, base) in SERVED_BASES {
        let served_host = bare_host(base.trim_start_matches("https://"));
        for region in HOLDING_REGIONS {
            let (router, engine) = emulator_served_at_with_engine(base);
            for name in REPOSITORY_NAMES {
                let case = format!("{served_case} ({base}), {region}, repository {name}");

                let created = ok_in_region(
                    &router,
                    &case,
                    region,
                    "CreateRepository",
                    &json!({"repositoryName": name}),
                )
                .await;
                let published =
                    assert_published_uri(&case, &created, "/repository", name, &served_host);

                // Read back through the reader a client discovers the push target with, through
                // the registry's own listing, and through the delete's echo: one value.
                let described = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DescribeRepositories",
                    &json!({"repositoryNames": [name]}),
                )
                .await;
                assert_eq!(
                    assert_published_uri(
                        &case,
                        &described,
                        "/repositories/0",
                        name,
                        &served_host
                    ),
                    published,
                    "case {case:?}: expected the read to publish the create's own value"
                );

                let listed =
                    ok_in_region(&router, &case, region, "DescribeRepositories", &json!({})).await;
                let entries = at(&listed, "/repositories")
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                let index = entries
                    .iter()
                    .position(|entry| entry["repositoryName"].as_str() == Some(name))
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected {name:?} in the listing, got {listed}")
                    });
                assert_eq!(
                    assert_published_uri(
                        &case,
                        &listed,
                        &format!("/repositories/{index}"),
                        name,
                        &served_host
                    ),
                    published,
                    "case {case:?}: expected the listing to publish the create's own value"
                );

                // A client holding nothing but the published value opens a connection to it and
                // is answered the version check every registry client makes first.
                let token = text(
                    &case,
                    &ok_in_region(&router, &case, region, "GetAuthorizationToken", &json!({})).await,
                    "/authorizationData/0/authorizationToken",
                );
                let (status, body) =
                    registry_connect_and_get(&engine, &case, &published, "/v2/", &token, None).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the registry API to answer a connection opened to \
                     {published:?}, got HTTP {status} with {body:?}"
                );

                // And the socket's own bare address, which the published name stands over, is
                // SERVED beside it, for a client holding that address instead.
                let served_address = registry_socket_address(&engine, region);
                let (named_status, named_body) =
                    registry_connect_and_get(&engine, &case, &served_address, "/v2/", &token, None)
                        .await;
                assert_eq!(
                    named_status, 200,
                    "case {case:?}: expected the registry API to answer a connection opened to \
                     the served {served_address:?}, got HTTP {named_status} with {named_body:?}"
                );

                let deleted = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DeleteRepository",
                    &json!({"repositoryName": name}),
                )
                .await;
                assert_eq!(
                    assert_published_uri(&case, &deleted, "/repository", name, &served_host),
                    published,
                    "case {case:?}: expected the delete to echo the create's own value"
                );
            }
        }
    }
}
