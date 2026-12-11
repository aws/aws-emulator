// SPDX-License-Identifier: CC0-1.0

//! The LAYOUT `Repository$repositoryUri` carries: an authority, one `/`, and then exactly the
//! repository's own name.
//!
//! The rule under test: **`Repository$repositoryUri` is the registry's address, one `/` and
//! exactly the repository's own name — the `<registry>/<repositoryName>` layout AWS publishes
//! the member in, with nothing written between the two — where the authority is an ADDRESS this
//! emulator answers that repository's own registry at, and the registry holding the repository is
//! the one that address serves.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations", and the registry URL format documented beside it
//! (`AuthorizationData$proxyEndpoint`: "The Amazon ECR registry URL format is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com`") is the registry half of it. A client
//! splits the value on the first `/`, opens a connection to what is ahead of that `/` and asks it
//! for what follows — so what follows is the repository's name and nothing else, because a client
//! composing a container reference appends a tag, a digest or a `/v2` route to the value it was
//! handed and a registry is asked for the repository that path names. The authority is an address
//! this emulator answers that registry at rather than the name AWS publishes, which resolves at
//! genuine Amazon ECR instead of anywhere near this process.
//!
//! WHICH registry holds the repository therefore comes off the ADDRESS — this emulator serves one
//! registry per socket, so the Region it answers for there is the Region the record is held in —
//! and off the members modelled for that identity, `Repository$registryId` and
//! `Repository$repositoryArn`, read beside the value on the very same response.
//!
//! The rows differ along what the rule generalises over: the Region — and so the partition —
//! whose registry holds the repository, the repository-name forms `RepositoryName`'s pattern
//! admits (the shortest, a namespaced one, and one carrying its separators), and the
//! `Repository`-shaped response the value is read off (the create, a named read, a page of an
//! enumerating read, and the delete that echoes the record it removed).
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_ecr_amazonec2containerregistry_v20150921 as ecr;

use crate::wire::{
    assert_published_registry_authority, at, dialled_repository_uri, emulator_with_engine,
    given_layer_in_region, ok_in_region, published_registry_authority, published_repository_uri,
    registry_connect_and_get, registry_host_in, REGISTRY_ID,
};

/// The media type a Docker v2 manifest is pushed and served under.
const DOCKER_V2_MANIFEST: &str = "application/vnd.docker.distribution.manifest.v2+json";

/// The media type of the config blob a Docker v2 manifest references.
const DOCKER_CONFIG_MEDIA_TYPE: &str = "application/vnd.docker.container.image.v1+json";

/// The tag every row pushes its image under.
const TAG: &str = "v1";

/// The Regions the rows hold repositories in, of three partitions — so a value taking its Region
/// or its suffix from anywhere but the record shows up here.
const HOLDING_REGIONS: [&str; 3] = ["us-west-2", "cn-north-1", "us-gov-east-1"];

/// The repository names the rows span: the shortest `RepositoryName`'s pattern admits, a
/// namespaced one, and one carrying the separators it allows.
const REPOSITORY_NAMES: [&str; 3] = ["ab", "team/app/web", "a.b_c--d"];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// Assert the `Repository` at `pointer` of `body` carries the published layout for `name` in
/// `region`'s registry, and answer the authority it is published at.
///
/// The whole rule, on one response: the value is the authority and the name with nothing between
/// them, the authority is the address the engine recorded for that registry (never the host AWS
/// serves it at), the registry that address serves is the one holding the repository, and the
/// identity members beside the value name the same registry.
fn assert_published_layout(
    case: &str,
    engine: &Arc<engine::InMemoryEngine>,
    body: &Value,
    pointer: &str,
    region: &str,
    name: &str,
) -> String {
    let uri = text(case, body, &format!("{pointer}/repositoryUri"));

    // The value, whole: the address this emulator answers that registry at, then the name.
    let expected = published_repository_uri(engine, region, name);
    assert_eq!(
        uri, expected,
        "case {case:?}: expected the address serving the registry holding {name:?} and the \
         repository's own name, {expected:?}, got {uri:?}"
    );
    assert!(
        !uri.contains("://"),
        "case {case:?}: the form AWS publishes the member in carries no scheme, got {uri:?}"
    );

    // What a container client splits off it: the authority ahead of the first `/`, and the path
    // after it, which is the repository's own name and NOTHING else — no segment between the two,
    // so a reference composed on the value asks the registry for the repository it names.
    let (authority, path) = dialled_repository_uri(case, &uri);
    assert_eq!(
        path, name,
        "case {case:?}: expected the path of {uri:?} to be the repository's own name {name:?}, \
         got {path:?}"
    );
    assert_eq!(
        uri.matches('/').count(),
        name.matches('/').count() + 1,
        "case {case:?}: expected nothing between the authority and the repository name in \
         {uri:?}, got {path:?} after {authority:?}"
    );

    // The authority: an address this emulator answers on, carrying the port of the socket serving
    // that registry, and never the host AWS publishes for it, which resolves at genuine Amazon
    // ECR rather than anywhere near this process.
    assert_published_registry_authority(case, &authority);
    assert_eq!(
        authority,
        published_registry_authority(engine, region),
        "case {case:?}: expected the authority the engine recorded for {region:?}'s registry, got \
         {authority:?}"
    );
    assert_ne!(
        authority,
        registry_host_in(region),
        "case {case:?}: expected an address this emulator answers on rather than the host AWS \
         serves {region:?}'s registry at, got {authority:?}"
    );

    // WHICH registry holds the repository: the one that address serves, and the identity members
    // reported beside the value off the same record.
    let served = ecr::state::registry_region_served_at(&*engine.clone(), &authority);
    assert_eq!(
        served.as_deref(),
        Some(region),
        "case {case:?}: expected the authority of {uri:?} to serve the registry of {region:?}, \
         got {served:?}"
    );
    let registry_id = text(case, body, &format!("{pointer}/registryId"));
    let arn = text(case, body, &format!("{pointer}/repositoryArn"));
    assert_eq!(
        (registry_id.as_str(), arn.split(':').nth(3)),
        (REGISTRY_ID, Some(region)),
        "case {case:?}: expected the owning account and the Region holding {name:?} beside \
         {uri:?}, got {registry_id:?} and {arn:?}"
    );
    authority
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

/// RULE: every operation that reports a repository publishes it as the address this emulator
/// answers its registry at followed by exactly the repository's own name.
#[tokio::test]
async fn every_repository_shaped_response_publishes_the_address_and_the_name() {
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
            let published =
                assert_published_layout(&case, &engine, &created, "/repository", region, name);

            // A named read, and a page of the enumerating read, report the same value: the
            // address is read off the one record of the socket serving that registry.
            let named = ok_in_region(
                &router,
                &case,
                region,
                "DescribeRepositories",
                &json!({"repositoryNames": [name]}),
            )
            .await;
            assert_eq!(
                published,
                assert_published_layout(
                    &case,
                    &engine,
                    &named,
                    "/repositories/0",
                    region,
                    name
                ),
                "case {case:?}: expected a named read to publish the address the create did"
            );
            let page = ok_in_region(
                &router,
                &case,
                region,
                "DescribeRepositories",
                &json!({"maxResults": 100}),
            )
            .await;
            let entries = at(&page, "/repositories");
            let index = entries
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: expected a repository list, got {page}"))
                .iter()
                .position(|entry| at(entry, "/repositoryName") == json!(name))
                .unwrap_or_else(|| panic!("case {case:?}: expected {name:?} in the page {page}"));
            assert_eq!(
                published,
                assert_published_layout(
                    &case,
                    &engine,
                    &page,
                    &format!("/repositories/{index}"),
                    region,
                    name
                ),
                "case {case:?}: expected a page of the registry to publish the same address"
            );
        }
    }
}

/// RULE: the published value is one a client USES as it stands — it opens a connection to the
/// authority and asks for exactly the path the value carries, which is the repository the push
/// stored the image in.
#[tokio::test]
async fn a_client_holding_the_published_value_pulls_what_the_push_stored() {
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
            let uri = text(&case, &created, "/repository/repositoryUri");
            let manifest = given_image(&router, &case, region, name).await;
            let issued =
                ok_in_region(&router, &case, region, "GetAuthorizationToken", &json!({})).await;
            let token = text(&case, &issued, "/authorizationData/0/authorizationToken");

            // The reference a client writes from the value (`<uri>:<tag>`), dialled the way a
            // container client dials one: the authority as the host, and the rest of the
            // reference as the manifest route.
            let reference = format!("{uri}:{TAG}");
            let (authority, rest) = dialled_repository_uri(&case, &reference);
            let (path, tag) = rest
                .rsplit_once(':')
                .unwrap_or_else(|| panic!("case {case:?}: {reference:?} names no tag"));
            assert_eq!(
                (path, tag),
                (name, TAG),
                "case {case:?}: expected the reference to name {name:?} tagged {TAG:?}, got \
                 {reference:?}"
            );
            let (status, served) = registry_connect_and_get(
                &engine,
                &case,
                &authority,
                &format!("/v2/{path}/manifests/{tag}"),
                &token,
                Some(DOCKER_V2_MANIFEST),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: a pull of {reference:?} must reach the repository it names, got \
                 HTTP {status} with {served:?}"
            );
            assert_eq!(
                served, manifest,
                "case {case:?}: expected the manifest the push stored, got {served:?}"
            );
        }
    }
}

/// RULE: the delete that echoes the record it removed publishes the same value every read of it
/// published — the layout is composed from the record and the socket serving its registry, not
/// from anything the removing call carried.
#[tokio::test]
async fn the_delete_echoes_the_value_every_read_published() {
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
            let published = text(&case, &created, "/repository/repositoryUri");

            let removed = ok_in_region(
                &router,
                &case,
                region,
                "DeleteRepository",
                &json!({"repositoryName": name}),
            )
            .await;
            let echoed =
                assert_published_layout(&case, &engine, &removed, "/repository", region, name);
            assert_eq!(
                format!("{echoed}/{name}"),
                published,
                "case {case:?}: expected the delete to echo the value the create published, got \
                 {echoed:?}"
            );
        }
    }
}
