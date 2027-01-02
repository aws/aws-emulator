// SPDX-License-Identifier: CC0-1.0

//! The HOST a published `Repository$repositoryUri` carries — read the way a consumer holding
//! nothing but the response reads it: by splitting the string.
//!
//! The rule under test: **the authority of `Repository$repositoryUri` NAMES the registry holding
//! the repository — the owning account's registry id, the fixed `dkr` and `ecr` labels and that
//! registry's Region — over a zone this emulator answers that registry's registry API in, never a
//! zone AWS serves its own endpoints in, and the path after the first `/` is exactly
//! `Repository$repositoryName`. WHICH registry holds the repository is reported beside the value
//! by `Repository$registryId` and the Region of `Repository$repositoryArn`, and is recovered from
//! the labels and from the address that serves them.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations", and the registry URL format the model documents is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com` (`AuthorizationData$proxyEndpoint`).
//! That value is both READ and DIALLED by whoever holds it: a container client splits it on the
//! first `/`, takes the registry id and the Region off the labels of what precedes that `/` — so
//! it knows which registry to authenticate against — and then resolves that host and opens a
//! connection to it. So the labels AWS documents are published over the zone of an address this
//! emulator answers that registry at: RFC 6761 reserves `localhost` and every name under it for
//! the loopback interface the core binds its listeners on, so such a name resolves to the socket
//! serving the registry. AWS's own zone is never published, since a name there is answered at
//! genuine Amazon ECR, which would send the next push out of the emulated environment carrying the
//! credential its `docker login` was issued with. The socket's own bare `host:port` is SERVED
//! BESIDE the published name, for a client holding that instead, which the rows assert by opening
//! a connection to it.
//!
//! The rows differ along what the rule generalises over: the Region — and so the partition —
//! whose registry holds the repository, the repository-name forms `RepositoryName`'s pattern
//! admits, the operation reporting the repository (the create, a read by name, the registry's own
//! listing and the delete, which echoes what it removed), and the address this emulator is served
//! at.
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use serde_json::{json, Value};

use crate::wire::{
    at, emulator_served_at_with_engine, emulator_with_engine, ok_in_region, registry_connect_and_get,
    registry_region_served_at, REGISTRY_ID,
};

/// The Regions the rows hold repositories in: one of several partitions the AWS SDK partition
/// metadata (`endpoints.json`) declares, including Regions no issue cited.
const HOLDING_REGIONS: [&str; 6] = [
    "us-east-1",
    "ap-southeast-2",
    "eu-central-1",
    "cn-north-1",
    "us-gov-west-1",
    "us-iso-east-1",
];

/// The repository names the rows span — the forms `RepositoryName`'s pattern
/// `^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$` admits: the
/// shortest its `@length(min: 2)` allows, a plain name, a namespaced one whose own `/` follows the
/// authority's, and one carrying each separator the pattern allows.
const REPOSITORY_NAMES: [&str; 4] = ["ab", "labelled", "team/labelled", "a.b_c--d"];

/// The two fixed labels the registry URL format writes between the account id and the Region.
///
/// Source: `AuthorizationData$proxyEndpoint`, "The Amazon ECR registry URL format is
/// `https://aws_account_id.dkr.ecr.region.amazonaws.com`" — spelled out here rather than imported,
/// so a label the implementation spells differently fails these rows. The rows read them on the
/// authority every repository of that registry is PUBLISHED at.
const FIXED_LABELS: [&str; 2] = ["dkr", "ecr"];

/// The DNS suffixes AWS publishes its own endpoints under, spelled out here rather than imported
/// so an announced authority slipping into one of them fails these rows.
///
/// Source: `service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`, the tree's one list
/// of them.
const AWS_ENDPOINT_DNS_SUFFIXES: [&str; 4] =
    [".amazonaws.com", ".amazonaws.com.cn", ".api.aws", ".on.aws"];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// What a consumer reads off one `Repository`: the authority it would dial, and the path it would
/// then ask that authority for.
fn split_on_the_first_slash(case: &str, uri: &str) -> (String, String) {
    let (authority, path) = uri
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: expected <authority>/<repository>, got {uri:?}"));
    (authority.to_string(), path.to_string())
}

/// Assert the whole rule on the `Repository` at `pointer` of `body`, and answer the authority it
/// publishes.
fn assert_published_address(
    case: &str,
    body: &Value,
    pointer: &str,
    name: &str,
    region: &str,
) -> String {
    let uri = text(case, body, &format!("{pointer}/repositoryUri"));
    let (authority, path) = split_on_the_first_slash(case, &uri);
    assert_eq!(
        path, name,
        "case {case:?}: expected the repository's own name as the path of {uri:?}, got {path:?}"
    );

    // The host is the authority without the port of the address it is served at, which is what a
    // consumer reading the value looks at.
    let host = authority
        .rsplit_once(':')
        .map_or(authority.as_str(), |(host, _port)| host);
    let registry_layout =
        format!("{REGISTRY_ID}.{}.{}.{region}.", FIXED_LABELS[0], FIXED_LABELS[1]);
    assert!(
        host.starts_with(&registry_layout),
        "case {case:?}: expected the registry layout {registry_layout:?} of the registry holding \
         the repository ahead of the zone it is served in, got {uri:?}"
    );
    for suffix in AWS_ENDPOINT_DNS_SUFFIXES {
        assert!(
            !host.ends_with(suffix),
            "case {case:?}: expected a host this emulator answers on rather than one AWS serves, \
             got {host:?}"
        );
    }
    // Those labels stand over a zone a resolver answers with the interface this emulator binds its
    // listeners on, and the authority carries the port of the socket serving that registry — which
    // is what makes the value one a consumer opens a connection to as it stands.
    assert!(
        service_common::data_plane_addressing::names_the_loopback_interface(host),
        "case {case:?}: expected the registry's labels over a zone that resolves to the interface \
         this emulator binds its listeners on in {uri:?}, got {authority:?}"
    );
    assert!(
        service_common::data_plane_addressing::addressed_port(Some(&authority))
            .is_some_and(|port| (1..=i32::from(u16::MAX)).contains(&port)),
        "case {case:?}: expected the port of the socket serving its registry in {uri:?}, got \
         {authority:?}"
    );
    // The socket's own bare address, over which those labels are written, is SERVED beside the
    // published value — asserted in the rows below, which ask this emulator WHICH registry it
    // answers that address for rather than composing it and reading the composition back.

    // The identity a consumer recovers BESIDE the value, off the members the same body reports:
    // the owning account, and the Region the ARN names.
    let registry_id = text(case, body, &format!("{pointer}/registryId"));
    assert_eq!(
        registry_id, REGISTRY_ID,
        "case {case:?}: expected the owning account beside {uri:?}, got {registry_id:?}"
    );
    let arn = text(case, body, &format!("{pointer}/repositoryArn"));
    assert_eq!(
        arn.split(':').nth(3),
        Some(region),
        "case {case:?}: expected the ARN beside {uri:?} to name the Region holding it, got \
         {arn:?}"
    );
    authority
}

/// RULE: every operation that reports a `Repository` publishes it on the holding registry's own
/// documented name over an address this emulator answers that registry's registry API at, with the
/// repository's own name as the path — in every Region, for every repository-name form.
#[tokio::test]
async fn every_reported_repository_carries_an_address_this_emulator_answers() {
    for region in HOLDING_REGIONS {
        let (router, engine) = emulator_with_engine();
        for name in REPOSITORY_NAMES {
            let case = format!("{region}, repository {name}");

            let created = ok_in_region(
                &router,
                &case,
                region,
                "CreateRepository",
                &json!({"repositoryName": name}),
            )
            .await;
            let published = assert_published_address(&case, &created, "/repository", name, region);

            // The read a client discovers the push target through, by name and by enumerating the
            // registry, and the echo a delete answers with: one value, published once.
            let described = ok_in_region(
                &router,
                &case,
                region,
                "DescribeRepositories",
                &json!({"repositoryNames": [name]}),
            )
            .await;
            let read = assert_published_address(&case, &described, "/repositories/0", name, region);
            assert_eq!(
                read, published,
                "case {case:?}: expected the read to publish the create's own value, got {read:?}"
            );

            let listed = ok_in_region(&router, &case, region, "DescribeRepositories", &json!({}))
                .await;
            let entries = at(&listed, "/repositories")
                .as_array()
                .cloned()
                .unwrap_or_default();
            let index = entries
                .iter()
                .position(|entry| entry["repositoryName"].as_str() == Some(name))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected {name:?} in the registry's listing, got {listed}")
                });
            let enumerated = assert_published_address(
                &case,
                &listed,
                &format!("/repositories/{index}"),
                name,
                region,
            );
            assert_eq!(
                enumerated, published,
                "case {case:?}: expected the listing to publish the create's own value, got \
                 {enumerated:?}"
            );

            // WHICH registry the published authority addresses is the one holding the repository.
            let served = registry_region_served_at(&engine, &published);
            assert_eq!(
                served.as_deref(),
                Some(region),
                "case {case:?}: expected {published:?} to address the registry holding {name:?}, \
                 got {served:?}"
            );

            // And the bare `host:port` of the socket those labels are written over is SERVED
            // beside the published name: this emulator answers that address for the registry
            // holding the repository too, which is what lets a consumer holding it reach the same
            // registry API.
            let socket = crate::wire::registry_socket_address(&engine, region);
            assert!(
                service_common::data_plane_addressing::authority_names_a_bound_socket(&socket),
                "case {case:?}: expected the address beside {published:?} to be a `host:port` of \
                 the interface this emulator binds its listeners on, got {socket:?}"
            );
            let by_address = registry_region_served_at(&engine, &socket);
            assert_eq!(
                by_address.as_deref(),
                Some(region),
                "case {case:?}: expected {socket:?} to be served for the registry holding \
                 {name:?}, got {by_address:?}"
            );

            let deleted = ok_in_region(
                &router,
                &case,
                region,
                "DeleteRepository",
                &json!({"repositoryName": name}),
            )
            .await;
            let echoed = assert_published_address(&case, &deleted, "/repository", name, region);
            assert_eq!(
                echoed, published,
                "case {case:?}: expected the delete to echo the create's own value, got {echoed:?}"
            );
        }
    }
}

/// RULE: the authority published is the HOLDING registry's own name over its own serving socket, so
/// it does not move with the address this emulator's own API is served at — and it is one this
/// emulator ANSWERS the registry API at, asserted by opening a connection to the published value
/// itself, as is the socket's own bare address served beside it.
#[tokio::test]
async fn the_published_address_answers_wherever_the_emulator_is_served() {
    // The bases span what the rule generalises over: a loopback socket, another port of it, an
    // IPv6 socket, and a name an operator serves the process under.
    let bases = [
        "https://127.0.0.1:9297",
        "https://127.0.0.1:34567",
        "https://[::1]:9443",
        "https://registry.emulator.test:8443",
    ];
    let name = "served/anywhere";
    for base in bases {
        for region in HOLDING_REGIONS {
            let case = format!("{region}, served at {base}");
            let (router, engine) = emulator_served_at_with_engine(base);
            let created = ok_in_region(
                &router,
                &case,
                region,
                "CreateRepository",
                &json!({"repositoryName": name}),
            )
            .await;
            let published = assert_published_address(&case, &created, "/repository", name, region);

            // A client inside this process that holds nothing but the published value opens a
            // connection to it and is served this registry's own registry API.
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

            // And the socket's own bare address, which those labels are written over, is SERVED
            // beside the published name: a client holding that address reaches the same registry
            // API.
            let socket = crate::wire::registry_socket_address(&engine, region);
            let layout =
                format!("{REGISTRY_ID}.{}.{}.{region}.", FIXED_LABELS[0], FIXED_LABELS[1]);
            assert!(
                published.starts_with(&layout),
                "case {case:?}: expected the published authority to carry {layout:?}, got \
                 {published:?}"
            );
            let (named_status, named_body) =
                registry_connect_and_get(&engine, &case, &socket, "/v2/", &token, None).await;
            assert_eq!(
                named_status, 200,
                "case {case:?}: expected the registry API to answer a connection opened to \
                 {socket:?}, got HTTP {named_status} with {named_body:?}"
            );
        }
    }
}
