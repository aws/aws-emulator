// SPDX-License-Identifier: CC0-1.0

//! WHOSE HOST a published `Repository$repositoryUri` carries: one of the hosts THIS PROCESS is
//! reached at, by the workspace's own reading of that question.
//!
//! The rule under test: **the authority a repository is published at stands over an address this
//! emulator ANSWERS ON — the registry HOLDING the repository, named as AWS names a registry, over
//! the zone of the interface the core binds its listeners on and carrying the port of the socket
//! serving that registry — and the path after
//! the first `/` is exactly the repository's own name. The zone AWS serves its own registries in
//! is never published.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations": the value is READ and DIALLED — the labels ahead of the
//! zone say which registry holds the repository, and the host is resolved by the holder's own
//! resolver, which answers `localhost` and every name RFC 6761 reserves under it with the loopback
//! interface the core binds on. So the registry host layout AWS publishes is written over the zone
//! of that interface, and the socket's own bare address is served beside it. A host
//! in the zone AWS
//! serves its own registries in is published least of all: it resolves at genuine Amazon ECR, which
//! would send the next push out of the emulated environment carrying the credential its
//! `docker login` was issued with. WHICH registry
//! holds the repository is reported beside the value too, by `Repository$registryId` and the
//! Region of `Repository$repositoryArn`.
//!
//! What this suite adds to its siblings — which assert the value is reported from the registry's
//! own record (`crate::repository_uri_is_reported_from_the_registrys_published_record`) and that
//! a client dials it (`crate::published_repository_address_is_dialable`) — is the HOST test
//! itself, made through the one reading of it this workspace states
//! (`service_common::data_plane_addressing::names_the_loopback_interface`), so a published host
//! this process does not answer on fails here however plausible
//! its spelling.
//!
//! The rows differ along what the rule generalises over: the address this emulator's own API is
//! served at, the Region — and so the partition — whose registry holds the repository, and the
//! repository-name forms `RepositoryName`'s pattern admits.
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use serde_json::{json, Value};

use crate::wire::{
    at, dialled_repository_uri, emulator_served_at_with_engine, ok_in_region,
    registry_connect_and_get, registry_socket_address, REGISTRY_ID,
};

/// The addresses the rows serve this emulator's own API at: two ports of the loopback interface,
/// the name RFC 6761 reserves for that interface, and a host an operator serves the process
/// under — none of which may change the fact that what is published is a socket of this process.
const SERVED_BASES: [(&str, &str); 4] = [
    ("a loopback literal", "https://127.0.0.1:9297"),
    ("another port of the loopback interface", "https://127.0.0.1:34567"),
    ("the loopback zone's own name", "https://localhost:39355"),
    (
        "a host an operator serves the process under",
        "https://registry.emulator.test:8443",
    ),
];

/// The Regions the rows hold repositories in: two commercial Regions, one whose partition
/// publishes a DNS suffix of its own, and a GovCloud Region — the `region` label of the registry
/// URL format `AuthorizationData$proxyEndpoint` documents.
const HOLDING_REGIONS: [&str; 4] = ["us-west-2", "ap-southeast-2", "cn-north-1", "us-gov-west-1"];

/// The repository names the rows span — forms `RepositoryName`'s pattern admits: the shortest its
/// length bound allows, a plain name, a namespaced one whose own `/` follows the authority's, and
/// one carrying each separator the pattern allows.
const REPOSITORY_NAMES: [&str; 4] = ["ab", "reached", "team/reached", "a.b_c--d"];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// RULE: every reported `repositoryUri` carries the registry's own documented labels over a
/// `host:port` of the interface this emulator binds its listeners on, never AWS's own zone, with
/// the repository's own name as the path — wherever the control plane is served, whatever Region
/// holds the repository and whatever the repository is named.
#[tokio::test]
async fn every_published_repository_uri_carries_a_host_this_process_answers_on() {
    for (served_case, served_base) in SERVED_BASES {
        let (router, engine) = emulator_served_at_with_engine(served_base);
        for region in HOLDING_REGIONS {
            for name in REPOSITORY_NAMES {
                let case = format!("{served_case} ({served_base}), {region}, repository {name}");

                let created = ok_in_region(
                    &router,
                    &case,
                    region,
                    "CreateRepository",
                    &json!({"repositoryName": name}),
                )
                .await;
                let uri = text(&case, &created, "/repository/repositoryUri");
                let (authority, path) = dialled_repository_uri(&case, &uri);
                assert_eq!(
                    path, name,
                    "case {case:?}: expected the repository's own name as the path of {uri:?}, \
                     got {path:?}"
                );

                // The host test itself: an address of the interface this process binds its
                // listeners on, carrying the port it answers on.
                let host = service_common::data_plane_addressing::host_only(&authority);
                assert!(
                    service_common::data_plane_addressing::names_the_loopback_interface(host)
                        && service_common::data_plane_addressing::addressed_port(Some(&authority))
                            .is_some_and(|port| (1..=i32::from(u16::MAX)).contains(&port)),
                    "case {case:?}: expected an address of the interface this emulator binds \
                     its listeners on, and the port it answers on, in {uri:?}, got {authority:?}"
                );
                assert_eq!(
                    service_common::data_plane_addressing::addressed_port(Some(&authority)),
                    service_common::data_plane_addressing::addressed_port(Some(
                        &registry_socket_address(&engine, region)
                    )),
                    "case {case:?}: expected the port of the socket serving this registry in \
                     {uri:?}, got {authority:?}"
                );

                // ...and the registry host layout AWS publishes stands ahead of that zone, which
                // is what a consumer recovers the owning account and the Region from. Spelled out
                // here rather than read through this service's own reader, so a value spelling
                // those labels differently fails this row even where that reader were taught to
                // accept it — and the value is then put to this emulator, which answers WHICH
                // registry it serves it for.
                let aws_layout = format!("{REGISTRY_ID}.dkr.ecr.{region}.");
                assert!(
                    host.starts_with(&aws_layout),
                    "case {case:?}: expected {aws_layout:?} ahead of the zone this registry is \
                     served in, got {uri:?}"
                );
                let by_name = service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::
                    state::registry_region_served_at(&*engine, &authority);
                assert_eq!(
                    by_name.as_deref(),
                    Some(region),
                    "case {case:?}: expected {authority:?} to be served for the registry holding \
                     the repository, got {by_name:?}"
                );

                // WHICH registry holds the repository is reported beside the address.
                let reported = text(&case, &created, "/repository/registryId");
                assert_eq!(
                    reported, REGISTRY_ID,
                    "case {case:?}: expected the owning account beside {uri:?}, got {reported:?}"
                );
                let arn = text(&case, &created, "/repository/repositoryArn");
                let names_the_registry = format!(":{region}:{REGISTRY_ID}:repository/{name}");
                assert!(
                    arn.ends_with(&names_the_registry),
                    "case {case:?}: expected an ARN ending {names_the_registry:?} beside {uri:?}, \
                     got {arn:?}"
                );

                // The read-back publishes the very same address, so a client that discovered the
                // push target through a read holds what the create handed out.
                let described = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DescribeRepositories",
                    &json!({"repositoryNames": [name]}),
                )
                .await;
                let read = text(&case, &described, "/repositories/0/repositoryUri");
                assert_eq!(
                    read, uri,
                    "case {case:?}: expected the read to publish the create's own value, got \
                     {read:?}"
                );
            }
        }
    }
}

/// RULE: a client holding NOTHING BUT the published value reaches that registry's registry API at
/// it — the version check every container client makes first is answered on a connection opened
/// to the published authority, for every Region's registry.
#[tokio::test]
async fn a_client_holding_only_the_published_value_reaches_the_registry() {
    let (router, engine) = emulator_served_at_with_engine("https://127.0.0.1:9297");
    for region in HOLDING_REGIONS {
        let case = format!("{region}, dialled at the value it published");
        let created = ok_in_region(
            &router,
            &case,
            region,
            "CreateRepository",
            &json!({"repositoryName": "reached/by-its-value"}),
        )
        .await;
        let uri = text(&case, &created, "/repository/repositoryUri");
        let (authority, _path) = dialled_repository_uri(&case, &uri);
        let token = text(
            &case,
            &ok_in_region(&router, &case, region, "GetAuthorizationToken", &json!({})).await,
            "/authorizationData/0/authorizationToken",
        );
        let (status, body) =
            registry_connect_and_get(&engine, &case, &authority, "/v2/", &token, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the registry API to answer a connection opened to the \
             published {authority:?}, got HTTP {status} with {body:?}"
        );
    }
}
