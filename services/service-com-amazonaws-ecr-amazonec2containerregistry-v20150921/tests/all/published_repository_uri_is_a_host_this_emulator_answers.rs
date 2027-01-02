// SPDX-License-Identifier: CC0-1.0

//! WHOSE host the authority of a published `Repository$repositoryUri` is — this emulator's own,
//! or a host somebody else's resolver answers.
//!
//! The rule under test: **the authority every `Repository`-shaped response publishes ahead of the
//! repository's name stands over an ADDRESS THIS EMULATOR is reached at — the registry HOLDING it,
//! named as AWS names a registry, over the zone of the socket serving it or, for
//! an emulator that was given no listener at all, of the endpoint the caller reached it on —
//! and never a host AWS's own resolvers answer, because a
//! client that does what the member documents opens a connection to the value it was handed and
//! only an address of this process answers.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations". On AWS the authority half is the registry's own DNS name
//! (`AuthorizationData$proxyEndpoint`: "The Amazon ECR registry URL format is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com`"), a host the client's resolver answers
//! with the hosts serving the registry API it then pushes to and pulls from. What carries over is
//! that the value NAMES the registry and RESOLVES for its holder: those same labels are published
//! over the zone of an address of this process — RFC 6761 reserves `localhost` and every name under
//! it for the loopback interface the core binds on — and the socket's own bare address is served
//! beside it. A resolver
//! on the machine this emulator runs on answers AWS's
//! own zone with genuine Amazon ECR — the next push would leave the emulated environment carrying
//! the credential its `docker login` was issued with — so that zone is never published. WHICH
//! registry holds the repository is reported beside the value, by
//! `Repository$registryId` and `Repository$repositoryArn`, and by the registry the address serves.
//!
//! What this suite adds to its siblings — which assert a client DIALS the value
//! (`crate::published_repository_address_is_dialable`), that it is the socket the
//! core bound (`crate::published_repository_uri_is_a_bound_socket`) and that the registry an
//! address serves is the one holding the repository
//! (`crate::published_authority_resolves_to_the_registry_serving_it`) — is the NEGATIVE half: the
//! published authority is asserted NOT to sit in a zone of AWS's own and NOT to be the host the
//! caller itself addressed, across every address this emulator may be reached at, including an
//! emulator served at no address of its own; and the socket's own bare address is asserted to
//! be SERVED beside the name it publishes.
//!
//! The rows differ along what the rule generalises over: the address this emulator is SERVED at
//! (two ports of the loopback interface, the loopback zone's own name, this service's own
//! endpoint host and a host an operator serves the process under), the Region — and so the
//! partition — whose registry holds the repository, the repository-name forms
//! `RepositoryName`'s pattern admits, and the operation reporting the repository.
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use serde_json::{json, Value};
use service_com_amazonaws_ecr_amazonec2containerregistry_v20150921 as ecr;

use crate::wire::{
    assert_published_registry_authority, at, call_addressed_to, dialled_repository_uri,
    emulator_served_at_with_engine, emulator_unserved, endpoint_host, ok_in_region,
    registry_connect_and_get, registry_socket_address, REGISTRY_ID,
};

/// The addresses the rows serve this emulator's own API at: two ports of the loopback interface,
/// the name RFC 6761 reserves for that interface, this service's own endpoint host under it, and
/// a host an operator serves the process under — none of which is what a repository is published
/// at, since that is the socket serving its own registry.
const SERVED_BASES: [(&str, &str); 5] = [
    ("a loopback literal", "https://127.0.0.1:9297"),
    ("another port of the loopback interface", "https://127.0.0.1:34567"),
    ("the loopback zone's own name", "https://localhost:39355"),
    ("this service's own endpoint host", "https://ecr.localhost:8443"),
    (
        "a host an operator serves the process under",
        "https://registry.emulator.test:8443",
    ),
];

/// The Regions the rows hold repositories in: two commercial Regions, one whose partition
/// publishes a DNS suffix of its own, and a GovCloud Region.
///
/// Source: the `region` label of the registry URL format `AuthorizationData$proxyEndpoint`
/// documents; the partitions are those the AWS SDK partition metadata (`endpoints.json`)
/// publishes.
const HOLDING_REGIONS: [&str; 4] = ["us-west-2", "eu-west-1", "cn-north-1", "us-gov-west-1"];

/// The repository names the rows span — forms `RepositoryName`'s pattern admits: the shortest the
/// length bound allows, a plain name, and a namespaced one whose own `/` follows the authority's.
const REPOSITORY_NAMES: [&str; 3] = ["ab", "answered", "team/answered"];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// Read the `Repository` at `pointer`, assert its `repositoryUri` is `<authority>/<name>` whose
/// authority is a host this emulator is reached at rather than a
/// host of AWS's own, and answer the authority.
fn consumed_authority(case: &str, body: &Value, pointer: &str, name: &str) -> String {
    let uri = text(case, body, &format!("{pointer}/repositoryUri"));
    let (authority, path) = dialled_repository_uri(case, &uri);
    assert_eq!(
        path, name,
        "case {case:?}: expected the repository's own name as the path of {uri:?}, got {path:?}"
    );

    // The negative half of the rule: whose resolver answers the published host decides whether
    // the client that received it reaches this registry at all — and a host of AWS's own is read
    // back by the tree's one reading of that question, which no published authority may be.
    assert!(
        !::service_common::data_plane_addressing::addresses_an_aws_endpoint(
            ::service_common::data_plane_addressing::host_only(&authority)
        ),
        "case {case:?}: expected a host this emulator answers rather than one AWS's own \
         resolvers answer, got {authority:?}"
    );
    assert_published_registry_authority(case, &authority);
    authority
}

/// RULE: every `Repository`-shaped response publishes its `repositoryUri` on a `host:port` of the
/// interface the core binds its listeners on — whichever address this emulator is served at,
/// whatever Region holds the repository, whatever the repository is named, and whichever
/// operation reports it.
#[tokio::test]
async fn every_published_repository_uri_carries_a_host_this_emulator_is_reached_at() {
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
                let published = consumed_authority(&case, &created, "/repository", name);

                // The address published is the socket this emulator serves that registry on, so
                // the value is dialable wherever the control plane itself is served.
                let socket = registry_socket_address(&engine, region);
                let port = service_common::data_plane_addressing::addressed_port(Some(&socket))
                    .unwrap_or_else(|| panic!("case {case:?}: expected a port in {socket:?}"));
                assert_eq!(
                    service_common::data_plane_addressing::addressed_port(Some(&published)),
                    Some(port),
                    "case {case:?}: expected the port of the socket serving this registry in \
                     {published:?}, got {socket:?}"
                );

                // The read-back and the delete publish the same address a client already holds.
                let described = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DescribeRepositories",
                    &json!({"repositoryNames": [name]}),
                )
                .await;
                let read = consumed_authority(&case, &described, "/repositories/0", name);
                assert_eq!(
                    read, published,
                    "case {case:?}: expected the read to publish the address the create did, got \
                     {read:?}"
                );

                let removed = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DeleteRepository",
                    &json!({"repositoryName": name, "force": true}),
                )
                .await;
                let echoed = consumed_authority(&case, &removed, "/repository", name);
                assert_eq!(
                    echoed, published,
                    "case {case:?}: expected the delete to echo the address the create published, \
                     got {echoed:?}"
                );
            }
        }
    }
}

/// RULE: an emulator served at NO address of its own — the router a host process embeds and
/// drives in process, which reports the unserved base for itself — still publishes its registry
/// over a `host:port` of the interface the core binds its listeners on, and never over the
/// unserved name nor the host of AWS's own the caller addressed: the socket opened for the
/// registry is the address a client of that process reaches it at.
#[tokio::test]
async fn an_emulator_served_at_no_address_publishes_its_registry_over_the_socket_it_opened() {
    let router = emulator_unserved();
    for region in HOLDING_REGIONS {
        // The host the caller addressed, which is this service's own endpoint host for the Region
        // — a host of AWS's own, so a value derived from the address this caller reached would
        // resolve at AWS rather than anywhere near this process.
        let reached = endpoint_host(region);
        let case = format!("{region}, reached at {reached}");
        let created = call_addressed_to(
            &router,
            &reached,
            region,
            "CreateRepository",
            &json!({"repositoryName": "unlistened"}),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected the create to be served, got HTTP {} with {:?}",
            created.status, created.body
        );
        let uri = text(&case, &created.body, "/repository/repositoryUri");
        let (authority, path) = dialled_repository_uri(&case, &uri);
        assert_eq!(
            path, "unlistened",
            "case {case:?}: expected the repository's own name as the path of {uri:?}, got \
             {path:?}"
        );
        assert!(
            ecr::state::registry_host_parts(&authority)
                .is_some_and(|parts| parts.registry_id == REGISTRY_ID && parts.region == region),
            "case {case:?}: expected the registry holding the repository to be named by the \
             labels of the authority, got {authority:?}"
        );
        assert!(
            service_common::data_plane_addressing::names_the_loopback_interface(
                service_common::data_plane_addressing::host_only(&authority)
            ),
            "case {case:?}: expected an address of the interface the core binds its listeners on, \
             got {authority:?}"
        );
        assert_ne!(
            authority, reached,
            "case {case:?}: expected an address of this process rather than the host of AWS's own \
             this caller addressed, got {authority:?}"
        );
        assert_published_registry_authority(&case, &authority);
    }
}

/// RULE: the socket's own bare address is SERVED beside the registry's documented NAME a
/// repository is PUBLISHED at — a client holding that address reaches the same registry API —
/// while the value a client is HANDED names the registry holding the repository over the zone of
/// that socket.
#[tokio::test]
async fn the_sockets_own_address_is_served_beside_the_name_it_publishes() {
    let (router, engine) = emulator_served_at_with_engine("https://127.0.0.1:9297");
    for region in HOLDING_REGIONS {
        let case = format!("{region}, the registry's own name");
        let created = ok_in_region(
            &router,
            &case,
            region,
            "CreateRepository",
            &json!({"repositoryName": "served-by-name"}),
        )
        .await;
        let uri = text(&case, &created, "/repository/repositoryUri");
        let (published, _path) = dialled_repository_uri(&case, &uri);

        // The socket serving that registry, as the core reports it: SERVED beside the published
        // value rather than published in its place.
        let socket = registry_socket_address(&engine, region);
        assert_ne!(
            published, socket,
            "case {case:?}: expected the registry's own name rather than the bare address of the \
             socket serving it to be published, got {published:?}"
        );

        // The name that registry is addressed under on AWS, written over this socket's zone
        // and port: the owning account's registry id, the fixed `dkr` and `ecr` labels and the
        // Region, over the zone RFC 6761 reserves for the loopback interface the core binds its
        // listeners on. Composed here rather than imported, so a name the service publishes under
        // another spelling fails this row. It is what the repository is PUBLISHED at.
        let port = service_common::data_plane_addressing::addressed_port(Some(&socket))
            .unwrap_or_else(|| panic!("case {case:?}: expected a port in {socket:?}"));
        let name = format!("{REGISTRY_ID}.dkr.ecr.{region}.localhost:{port}");
        assert_eq!(
            published, name,
            "case {case:?}: expected the registry's own name over the socket serving it to be \
             published, got {published:?}"
        );

        // Both spellings reach this registry's own registry API from inside this process: the
        // version check every registry client makes first.
        let token = text(
            &case,
            &ok_in_region(&router, &case, region, "GetAuthorizationToken", &json!({})).await,
            "/authorizationData/0/authorizationToken",
        );
        for addressed in [name.as_str(), socket.as_str()] {
            let (status, body) =
                registry_connect_and_get(&engine, &case, addressed, "/v2/", &token, None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the registry API to answer at {addressed:?}, beside the \
                 published {published:?}, got HTTP {status} with {body:?}"
            );
        }
    }
}
