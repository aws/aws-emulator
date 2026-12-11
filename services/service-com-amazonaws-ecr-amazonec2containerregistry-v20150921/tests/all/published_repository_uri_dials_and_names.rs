// SPDX-License-Identifier: CC0-1.0

//! The two things `Repository$repositoryUri` has to be AT ONCE: an address a client reaches
//! this registry at, and a value that resolves to the registry holding the repository.
//!
//! The rule under test: **a URI this service publishes for a client to dial is addressed at an
//! address this emulator ANSWERS ON — the `host:port` of the socket serving that registry, whose
//! host names no registry and no zone at all — followed by EXACTLY the repository's own name,
//! which is AWS's own `<registry>/<repositoryName>` layout; the registry holding the repository
//! is the one that address SERVES, one socket per registry.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations": a container client splits the value on the first `/`,
//! OPENS A CONNECTION to what is ahead of that `/` and asks it for the path. So the authority has
//! to be an address something answers at — a NAME this emulator composed out of a registry's
//! labels resolves to nothing on the machine the client runs on, whatever zone is written after
//! them, and a name in a zone AWS serves resolves at genuine Amazon ECR — while the path stays
//! exactly the repository's own name, because that is what a client appending a tag, a digest or
//! a `/v2` route to the value sends.
//!
//! What this suite adds to its siblings, which read the member off every response shape
//! (`crate::repository_uri_on_every_repository_shaped_response`), hold the whole layout
//! (`crate::published_repository_uri_is_an_address_and_a_name`) and dial it
//! (`crate::published_repository_address_is_dialable`), is the PAIR held together on one value:
//! the authority is asserted to name no registry and no zone — the form of the host, not only
//! that something answers there — while the registry holding the repository is recovered from
//! that address by this service's own reading of it, and the row then dials the authority and
//! pulls what the push stored through the whole published value.
//!
//! The rows differ along what the rule generalises over: the Region — and so the partition —
//! whose registry holds the repository, the repository-name forms `RepositoryName`'s pattern
//! allows, and the address the emulator itself is served at, including a host of an operator's
//! own, which is what a value taking its zone from the serving endpoint would follow.
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use serde_json::{json, Value};
use service_com_amazonaws_ecr_amazonec2containerregistry_v20150921 as ecr;

use crate::wire::{
    assert_published_registry_authority, at,
    dialled_repository_reference, emulator_served_at_with_engine, given_layer_in_region,
    ok_in_region, published_repository_uri, registry_connect_and_get,
};

/// The media type a Docker v2 manifest is pushed and served under.
const DOCKER_V2_MANIFEST: &str = "application/vnd.docker.distribution.manifest.v2+json";

/// The media type of the config blob a Docker v2 manifest references.
const DOCKER_CONFIG_MEDIA_TYPE: &str = "application/vnd.docker.container.image.v1+json";

/// The tag every row pushes its image under.
const TAG: &str = "v1";

/// The base URLs the rows serve the emulator at: a loopback socket, and a host an operator
/// serves this process under — the one a value that took its zone from the serving endpoint
/// would write into the authority it published.
const SERVED_BASES: [(&str, &str); 2] = [
    ("a loopback socket", "https://127.0.0.1:9297"),
    ("a host of an operator's own", "https://emulator.internal:8443"),
];

/// The Regions the rows hold repositories in, of three partitions, so a value taking its
/// Region or its suffix from anywhere but the record shows up here.
const HOLDING_REGIONS: [&str; 3] = ["us-west-2", "cn-north-1", "us-gov-east-1"];

/// The repository names the rows span: the shortest the pattern admits, a namespaced one, and
/// one carrying the separators the pattern allows.
const REPOSITORY_NAMES: [&str; 3] = ["ab", "team/app/web", "a.b_c--d"];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// Push one image into `repository` of `region`'s registry through the documented sequence and
/// answer the manifest that push stored, so a pull answers what the push put there.
async fn given_image(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    region: &str,
    repository: &str,
) -> String {
    let config_bytes = format!("config of {repository} in {region}").into_bytes();
    let config = given_layer_in_region(router, case, region, repository, &config_bytes).await;
    let manifest = json!({
        "schemaVersion": 2,
        "mediaType": DOCKER_V2_MANIFEST,
        "config": {
            "mediaType": DOCKER_CONFIG_MEDIA_TYPE,
            "digest": config,
            "size": config_bytes.len(),
        },
        "layers": [],
    })
    .to_string();
    ok_in_region(
        router,
        case,
        region,
        "PutImage",
        &json!({
            "repositoryName": repository,
            "imageManifest": manifest,
            "imageTag": TAG,
        }),
    )
    .await;
    manifest
}

/// RULE: the authority a repository is published at is an address this emulator answers on and
/// names no registry, while the path is exactly the repository's own name — one value a client
/// dials and asks, whatever address the emulator itself is served at.
#[tokio::test]
async fn a_published_uri_is_dialed_as_an_address_and_asked_for_the_repository_name() {
    for (served_case, served_base) in SERVED_BASES {
        for region in HOLDING_REGIONS {
            let (router, engine) = emulator_served_at_with_engine(served_base);
            for name in REPOSITORY_NAMES {
                let case = format!("{served_case}, {region}, repository {name}");

                let created = ok_in_region(
                    &router,
                    &case,
                    region,
                    "CreateRepository",
                    &json!({"repositoryName": name}),
                )
                .await;
                let uri = text(&case, &created, "/repository/repositoryUri");
                assert_eq!(
                    uri,
                    published_repository_uri(&engine, region, name),
                    "case {case:?}: expected the value composed from the address the core bound \
                     for that registry and the repository's own name, got {uri:?}"
                );

                let (authority, path) = dialled_repository_reference(&case, &uri);
                assert_published_registry_authority(&case, &authority);
                assert_eq!(
                    path, name,
                    "case {case:?}: expected the repository's own name as the path of \
                     {uri:?}, got {path:?}"
                );

                // The AUTHORITY is an address, so it names no registry: a host carrying a
                // registry's labels is a name no client on this machine resolves, whatever zone
                // follows them — which is the form this rule exists to keep out of the value.
                let host = ::service_common::data_plane_addressing::host_only(&authority);
                let named = ecr::state::registry_host_parts(host);
                assert!(
                    named.is_none(),
                    "case {case:?}: expected the authority of {uri:?} to be an address naming no \
                     registry, got the host {host:?}, which names {named:?}"
                );
                assert!(
                    !host.contains(".dkr.ecr."),
                    "case {case:?}: expected no registry labels in the host dialled, got {host:?}"
                );
                assert!(
                    ::service_common::data_plane_addressing::names_the_loopback_interface(host)
                        && host.parse::<::std::net::IpAddr>().is_ok(),
                    "case {case:?}: expected the address of the interface the core binds its \
                     listeners on, which needs no name resolved at all, got {host:?}"
                );

                // The IDENTITY of the registry holding the repository is the registry this
                // address SERVES, which this service's own reading of the question recovers.
                let served = ecr::state::registry_region_served_at(&*engine, &authority);
                assert_eq!(
                    served.as_deref(),
                    Some(region),
                    "case {case:?}: expected the authority of {uri:?} to serve this account's \
                     registry in {region:?}, got {served:?}"
                );

                // What the pair is FOR: a client holding nothing but the value opens a
                // connection to the authority and asks for the path it carries.
                let manifest = given_image(&router, &case, region, name).await;
                let issued =
                    ok_in_region(&router, &case, region, "GetAuthorizationToken", &json!({})).await;
                let token = text(&case, &issued, "/authorizationData/0/authorizationToken");
                let (status, served) = registry_connect_and_get(
                    &engine,
                    &case,
                    &authority,
                    &format!("/v2/{path}/manifests/{TAG}"),
                    &token,
                    Some(DOCKER_V2_MANIFEST),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: a pull of {uri:?} must reach the repository it names, got \
                     HTTP {status} with {served:?}"
                );
                assert_eq!(
                    served, manifest,
                    "case {case:?}: expected the manifest the push stored, got {served:?}"
                );
            }
        }
    }
}
