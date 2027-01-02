// SPDX-License-Identifier: CC0-1.0

//! Whether the URI a repository is published at is an address a client OUT OF THIS PROCESS can
//! open a connection to — the half a `docker login`, a `docker push` and a task definition's
//! image all depend on.
//!
//! The rule under test: **a URI an operation publishes for a client to DIAL carries, as its
//! authority, an address this emulator ANSWERS ON — a host a resolver answers with the interface
//! the core binds its listeners on, which is a loopback address literal or a name under the zone
//! RFC 6761 reserves for that interface, and never a name in a zone AWS serves — with the port
//! of the socket serving the resource — so the value is usable as it stands.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations": the member is DIALLED — a container client splits it on
//! the first `/`, opens a connection to the authority and asks it for the repository the path
//! names — as well as read. The one layout AWS documents for a registry
//! (`AuthorizationData$proxyEndpoint`: "The Amazon ECR registry URL format is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com`") is a name of AWS's own zone: in that
//! zone it resolves at genuine Amazon ECR, so nothing of this emulator's is published there. The
//! same labels over the zone RFC 6761 reserves for the loopback interface ARE published, because
//! that RFC reserves `localhost` "and any names falling within `.localhost.`" for that interface:
//! a resolver answers such a name with the address the core bound, so the value is dialable as it
//! stands AND still carries the labels a consumer reads the owning account and the Region back
//! from. A name in anybody else's zone would be published for nobody: the call
//! succeeds, and the client's next connect fails with nothing in the response to react to.
//!
//! What this suite adds to its siblings — which read the member off every response shape
//! (`crate::repository_uri_on_every_repository_shaped_response`) and against the authority the
//! engine recorded (`crate::repository_uri_registry_layout`) — is the HOST FORM, spelled out
//! here rather than imported, over a table that varies what the rule generalises over, plus the
//! round trip that proves the value: a client holding nothing but the published URI pulls the
//! manifest the push stored at it. The identity half is read beside it, as the model places it:
//! `Repository$registryId` and the Region `Repository$repositoryArn` names.
//!
//! The rows differ along what the rule generalises over: the address this emulator is SERVED at
//! (a loopback literal, another port of it, an IPv6 literal, the loopback name, a name an
//! operator serves the process under, and one carrying no port at all), the Region — and so the
//! partition — whose registry holds the repository, and the repository-name forms
//! `RepositoryName`'s pattern admits:
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use serde_json::{json, Value};

use crate::wire::{
    at, dialled_repository_reference,
    emulator_served_at_with_engine, given_layer_in_region, ok_in_region, registry_connect_and_get,
    registry_region_served_at, REGISTRY_ID,
};

/// The DNS suffixes AWS publishes its OWN endpoints under, spelled out here rather than imported
/// so that an address this service announces slipping into one of them fails this suite.
///
/// Source: `service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`, the tree's one
/// list of them.
const AWS_ENDPOINT_DNS_SUFFIXES: [&str; 4] =
    [".amazonaws.com", ".amazonaws.com.cn", ".api.aws", ".on.aws"];

/// The zone RFC 6761 reserves for the loopback interface — `localhost` — spelled out here rather
/// than imported so a published name drifting into a zone a resolver answers with something else,
/// or with nothing at all, fails this suite. That RFC reserves the name itself AND "any names
/// falling within `.localhost.`" for that interface, so a name under it is answered with the
/// address the core bound and a name in any OTHER zone is answered by nobody.
///
/// Source: `service_common::data_plane_addressing::LOOPBACK_ZONE`, the tree's one spelling of it.
const LOOPBACK_ZONE: &str = "localhost";

/// The media type a Docker v2 manifest is pushed and served under.
const DOCKER_V2_MANIFEST: &str = "application/vnd.docker.distribution.manifest.v2+json";
/// The media type of the config blob a Docker v2 manifest references.
const DOCKER_CONFIG_MEDIA_TYPE: &str = "application/vnd.docker.container.image.v1+json";

/// The tag every image of these rows is pushed under.
const TAG: &str = "v1";

/// Where this emulator is SERVED for one row — the address its own API answers at, which a
/// published address must not be derived into a name the caller cannot dial.
struct Served {
    case: &'static str,
    base: &'static str,
}

/// The served addresses the rows span.
const SERVED: &[Served] = &[
    Served {
        case: "a loopback literal",
        base: "https://127.0.0.1:9297",
    },
    Served {
        case: "another port of the loopback interface",
        base: "https://127.0.0.1:34567",
    },
    Served {
        case: "an IPv6 literal",
        base: "https://[::1]:9443",
    },
    Served {
        case: "the loopback name with a port",
        base: "https://localhost:41181",
    },
    Served {
        case: "a name an operator serves the process under",
        base: "https://registry.emulator.test:8443",
    },
    Served {
        case: "a name carrying no port at all",
        base: "https://registry.emulator.test",
    },
];

/// The Regions the rows hold repositories in: two commercial Regions and one of a partition with
/// a DNS suffix of its own, none of them the Region this crate's harness signs for by default.
const HOLDING_REGIONS: [&str; 3] = ["us-west-2", "ap-southeast-2", "cn-north-1"];

/// The repository names the rows span — the forms `RepositoryName`'s pattern allows: the
/// shortest it admits, a plain name, a namespaced one and one carrying its punctuation.
const REPOSITORY_NAMES: [&str; 4] = ["ab", "dialled", "team/dialled", "a.b_c--d"];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// Whether `host` is one a client out of this process may ADDRESS: an address of the interface
/// the core binds its listeners on, spelled so that the client resolves it with nothing of this
/// emulator's — an address literal in `127.0.0.0/8` or the IPv6 loopback, bracketed or not, the
/// name RFC 6761 reserves for that interface (`localhost`), or a name under that zone, which the
/// same RFC reserves for the same interface ("any names falling within `.localhost.`"). A name in
/// ANY OTHER zone is not one of them: the resolver on the machine such a client runs on answers no
/// name of this emulator's own invention, least of all one in AWS's.
fn addressable_out_of_this_process(host: &str) -> bool {
    let host = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.');
    if host
        .parse::<std::net::IpAddr>()
        .is_ok_and(|address| address.is_loopback())
    {
        return true;
    }
    let lowered = host.to_ascii_lowercase();
    lowered == LOOPBACK_ZONE || lowered.ends_with(&format!(".{LOOPBACK_ZONE}"))
}

/// Assert that `uri` — a `Repository$repositoryUri` — is an address a client can dial followed by
/// the repository `name`, and answer the authority a client would dial.
fn assert_dialable(case: &str, uri: &str, name: &str) -> String {
    assert!(
        !uri.contains("://"),
        "case {case:?}: a container reference carries no scheme, got {uri:?}"
    );
    let (authority, path) = dialled_repository_reference(case, uri);
    assert_eq!(
        path, name,
        "case {case:?}: expected the repository's own name as the path of {uri:?}, \
         got {path:?}"
    );
    let lowered = authority.to_ascii_lowercase();
    assert!(
        !AWS_ENDPOINT_DNS_SUFFIXES
            .iter()
            .any(|suffix| lowered.ends_with(suffix)),
        "case {case:?}: expected an address this emulator answers on, got {authority:?}, which \
         is in a zone AWS publishes its own endpoints in"
    );
    let host = ::service_common::data_plane_addressing::host_only(&authority);
    assert!(
        addressable_out_of_this_process(host),
        "case {case:?}: expected the host of {uri:?} to be an address a client out of this \
         process can open a connection to — a loopback address literal, or a name under the zone \
         RFC 6761 reserves for that interface — got {host:?}, which no client outside this \
         process resolves"
    );
    let port = ::service_common::data_plane_addressing::addressed_port(Some(&authority));
    assert!(
        port.is_some_and(|port| (1..=65_535).contains(&port)),
        "case {case:?}: expected the port the socket serving the repository's registry answers \
         on, so {uri:?} is dialable as it stands, got {port:?}"
    );
    authority
}

// ---------------------------------------------------------------------------
// RULE: the URI a repository is published at is an address this emulator answers on, whatever
// address this emulator itself is served at, and the identity of the registry holding it travels
// in the members modelled for it.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_published_repository_uri_is_an_address_a_client_can_dial() {
    for served in SERVED {
        let (router, engine) = emulator_served_at_with_engine(served.base);
        for region in HOLDING_REGIONS {
            for name in REPOSITORY_NAMES {
                let case = format!(
                    "{} ({}), {region}, repository {name}",
                    served.case, served.base
                );

                let created = ok_in_region(
                    &router,
                    &case,
                    region,
                    "CreateRepository",
                    &json!({"repositoryName": name}),
                )
                .await;
                let uri = text(&case, &created, "/repository/repositoryUri");
                let authority = assert_dialable(&case, &uri, name);

                // The identity of the registry holding it, where the model puts it.
                let registry_id = text(&case, &created, "/repository/registryId");
                assert_eq!(
                    registry_id, REGISTRY_ID,
                    "case {case:?}: expected the owning account beside {uri:?}, got \
                     {registry_id:?}"
                );
                let arn = text(&case, &created, "/repository/repositoryArn");
                assert_eq!(
                    arn.split(':').nth(3),
                    Some(region),
                    "case {case:?}: expected the ARN beside {uri:?} to name the Region holding \
                     the repository, got {arn:?}"
                );
                // And the address itself serves that registry and no other.
                let served_region = registry_region_served_at(&engine, &authority);
                assert_eq!(
                    served_region.as_deref(),
                    Some(region),
                    "case {case:?}: expected {authority:?} to serve the registry of {region:?}, \
                     got {served_region:?}"
                );

                // Every reader reports the same address, and the delete echoes it.
                let described = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DescribeRepositories",
                    &json!({"repositoryNames": [name]}),
                )
                .await;
                assert_eq!(
                    text(&case, &described, "/repositories/0/repositoryUri"),
                    uri,
                    "case {case:?}: expected the read to report the URI the create published"
                );
                let removed = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DeleteRepository",
                    &json!({"repositoryName": name, "force": true}),
                )
                .await;
                assert_eq!(
                    text(&case, &removed, "/repository/repositoryUri"),
                    uri,
                    "case {case:?}: expected the delete to echo the URI the create published"
                );
            }
        }
    }
}

/// RULE: the value is dialable in fact, not only in form — a client holding nothing but the
/// published URI and the credential `GetAuthorizationToken` issued it opens a connection to the
/// authority and is served the manifest the push stored under the path.
#[tokio::test]
async fn a_client_holding_only_the_published_uri_pulls_what_the_push_stored() {
    for served in SERVED {
        let (router, engine) = emulator_served_at_with_engine(served.base);
        for region in HOLDING_REGIONS {
            // One name per Region: the name forms are spanned by the test above, and what varies
            // here is the address the connection is opened to.
            let name = "team/dialled";
            let case = format!("{} ({}), {region}", served.case, served.base);

            let created = ok_in_region(
                &router,
                &case,
                region,
                "CreateRepository",
                &json!({"repositoryName": name}),
            )
            .await;
            let uri = text(&case, &created, "/repository/repositoryUri");
            let authority = assert_dialable(&case, &uri, name);

            // One image, pushed through the documented sequence, so what the pull answers is
            // what the push stored rather than anything this suite composed.
            let config_bytes = format!("config of {name} in {region}").into_bytes();
            let config =
                given_layer_in_region(&router, &case, region, name, &config_bytes).await;
            let manifest = json!({
                "schemaVersion": 2,
                "mediaType": DOCKER_V2_MANIFEST,
                "config": {
                    "mediaType": DOCKER_CONFIG_MEDIA_TYPE,
                    "digest": config,
                    "size": config_bytes.len(),
                },
                // An image has to have at least one layer, and this one's is that same
                // blob: a manifest naming one blob as its configuration and as its only
                // layer is what the recorded probe images push.
                "layers": [{"digest": config, "size": config_bytes.len()}],
            })
            .to_string();
            ok_in_region(
                &router,
                &case,
                region,
                "PutImage",
                &json!({
                    "repositoryName": name,
                    "imageManifest": manifest,
                    "imageTag": TAG,
                }),
            )
            .await;
            let issued =
                ok_in_region(&router, &case, region, "GetAuthorizationToken", &json!({})).await;
            let token = text(&case, &issued, "/authorizationData/0/authorizationToken");

            // The version check a registry client makes first, on a connection opened to the
            // published authority itself.
            let (version_status, version_body) =
                registry_connect_and_get(&engine, &case, &authority, "/v2/", &token, None).await;
            assert_eq!(
                version_status, 200,
                "case {case:?}: expected the registry API to answer the version check on a \
                 connection opened to {authority:?}, got HTTP {version_status} with \
                 {version_body:?}"
            );
            // And the pull the published URI is for, composed on the value as a client composes
            // a tag on it.
            let (pull_status, pulled) = registry_connect_and_get(
                &engine,
                &case,
                &authority,
                &format!("/v2/{name}/manifests/{TAG}"),
                &token,
                Some(DOCKER_V2_MANIFEST),
            )
            .await;
            assert_eq!(
                (pull_status, pulled.as_str()),
                (200, manifest.as_str()),
                "case {case:?}: expected a pull at {uri:?} to answer the manifest the push \
                 stored, got HTTP {pull_status} with {pulled:?}"
            );
        }
    }
}
