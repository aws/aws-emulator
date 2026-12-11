// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the REGISTRY a hosted variant's resolved image path is resolvable
//! at: the pull a `DeployedImage` exists to make possible, made inside this emulator.
//!
//! The RULE under test, over a TABLE of references rather than one recorded call:
//!
//! > `DeployedImage` states the resolution in so many words — an image path specified in the
//! > `registry/repository[:tag]` form "resolves to a path of the form
//! > `registry/repository[@digest]`", and `DeployedImage$ResolvedImage` is "The specific digest
//! > path of the image hosted in this `ProductionVariant`"
//! > (`smithy_query(query="shape",shape="DeployedImage")`). So the resolved path carries the
//! > registry and the repository the create specified, with whatever qualified the image inside
//! > that repository replaced by the digest the image resolved to; and the path so composed is
//! > one the container registry this emulator answers for RESOLVES — split on its first `/`, that
//! > authority is asked for the repository's manifest by that digest and serves the very manifest
//! > the push stored.
//!
//! The first half of the rule is `tests/all/deployed_image_registry_is_served.rs`'s (whose
//! harness this suite drives, rather than growing a second copy of it); what this suite adds is
//! the second: a client that reads the published digest path and hands it back to the registry is
//! served HERE, at the very authority the path names, for the repository and digest the path
//! spells. So the registry component is no dead name — it is the one the caller specified, and
//! the registry this emulator serves answers for it.
//!
//! Three assertions per row make the authority, the repository/digest and the credential
//! dimensions each able to fail: the path's own authority serves the manifest; the SAME path
//! addressed to the registry host of ANOTHER Region of the same account — which holds no such
//! repository — is refused as that API's own `NAME_UNKNOWN`; and the pull presenting no `docker
//! login` credential at all is refused `UNAUTHORIZED`, because that plane authorises itself
//! rather than by SigV4. The pull is dispatched at the router, with the authority the path names
//! as its `Host`: what is under test is that this emulator ANSWERS that address for that image —
//! resolving the name through the machine's own resolver is out of scope here, as it is for every
//! address this emulator publishes.
//!
//! The rows differ along what the rule generalises over: how the reference spells the registry
//! (the host AWS publishes for this account's registry, and the address Amazon ECR of this
//! emulator published for the repository), how it names the image inside the repository (a tag,
//! no tag at all, a pinned digest), whether the repository name is namespaced, and which
//! Region's registry holds the image.
//!
//! Every control-plane case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>` and
//! Amazon ECR's own target form, `awsJson1_1`) and every registry case over the Docker Registry
//! v2 path space a `docker pull` talks to, both through the same `MultiServiceRouter` the
//! production router assembles, with the two services mounted on ONE engine.

use serde_json::{json, Value};

use crate::deployed_image_registry_is_served::{specified_registry_and_repository, Emulator};

/// The canonical account id every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`), which is
/// the account whose container registry this emulator serves.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The media type of the Docker image manifest V2 schema 2, which every row of this suite pushes
/// its image in. Spelled out here rather than imported, so what the registry serves is compared
/// against a value this suite states.
const DOCKER_V2_MANIFEST: &str = "application/vnd.docker.distribution.manifest.v2+json";

/// The header a registry states the content digest of what it served in.
const CONTENT_DIGEST_HEADER: &str = "docker-content-digest";

/// The Region whose registry holds NONE of the images this suite pushes, used to address a pull
/// at a registry that cannot answer it.
const FOREIGN_REGION: &str = "eu-central-1";

/// The Docker Registry HTTP API V2 error-code table's entry for a repository the registry does
/// not hold, and the status it is answered with.
const NAME_UNKNOWN: (u16, &str) = (404, "NAME_UNKNOWN");

/// Its entry for a request presenting no credential this registry honours.
const UNAUTHORIZED: (u16, &str) = (401, "UNAUTHORIZED");

/// The `docker login` credential this registry issues for `region`, as a client presents it: the
/// token IS the base64 of `AWS:<password>` "for private registry authentication using `docker
/// login`" (`AuthorizationData$authorizationToken`), so `Basic <token>` is the header a container
/// client sends.
async fn docker_login(emulator: &Emulator, case: &str, region: &str) -> String {
    let (status, issued) = emulator
        .ecr(region, "GetAuthorizationToken", &json!({}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a credential must be issued for {region}, got {status} with {issued}"
    );
    let token = issued
        .pointer("/authorizationData/0/authorizationToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected an authorization token, got {issued}"));
    format!("Basic {token}")
}

/// What a registry answered one read: the status, the `docker-content-digest` it stated, the
/// error code its error document carries (empty for an answer that is none) and the body.
struct Served {
    status: u16,
    content_digest: String,
    code: String,
    body: String,
}

/// One read of the registry's `/v2` path space, exactly as a container client makes it: the
/// `GET`, the path, the AUTHORITY the reference named in the `Host` header, and whatever
/// credential the case presents — never a SigV4 signature, which is the whole point of that
/// plane.
async fn registry_get(
    emulator: &Emulator,
    authority: &str,
    path: &str,
    credential: Option<&str>,
) -> Served {
    let mut request = http::Request::builder()
        .method("GET")
        .uri(path)
        .header("host", authority)
        .header("accept", DOCKER_V2_MANIFEST);
    if let Some(credential) = credential {
        request = request.header("authorization", credential);
    }
    let request = request
        .body(bytes::Bytes::new())
        .expect("a well-formed request");
    let response = emulator.router().dispatch(request).await;
    let status = response.status().as_u16();
    let content_digest = response
        .headers()
        .get(CONTENT_DIGEST_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let body = String::from_utf8_lossy(response.body()).to_string();
    // A registry refusal is that API's own error document,
    // `{"errors":[{"code":…,"message":…}]}`; an answer that is not one carries no code.
    let code = serde_json::from_str::<Value>(&body)
        .ok()
        .and_then(|document| {
            document
                .pointer("/errors/0/code")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();
    Served {
        status,
        content_digest,
        code,
        body,
    }
}

/// How a row's reference names the image inside the repository it addresses.
#[derive(Debug, Clone, Copy)]
enum Qualifier {
    /// `registry/repository:<tag>`, the form `DeployedImage` documents the resolution of.
    Tag,
    /// `registry/repository`, which names the registry's own default tag.
    None,
    /// `registry/repository@<digest>`, the other form a container image member admits.
    Digest,
}

/// How a row spells the registry holding its image.
#[derive(Debug, Clone, Copy)]
enum Registry {
    /// `<account>.dkr.ecr.<region>.amazonaws.com`, the host AWS publishes a registry under.
    AwsPublishedHost,
    /// The authority Amazon ECR of THIS emulator published the repository at
    /// (`Repository$repositoryUri`), which is the address a client that pushed the image here was
    /// handed.
    PublishedAuthority,
}

/// One row of the table: an image pushed to this emulator's registry, the way the model's
/// container names it, and the Region it all happens in.
struct Row {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The Region every call of the row is signed for, which is the Region its registry holds the
    /// image in.
    region: &'static str,
    /// The repository the image is pushed to.
    repository: &'static str,
    /// The tag it is pushed under.
    tag: &'static str,
    /// How the reference spells the registry.
    registry: Registry,
    /// How the reference names the image inside the repository.
    qualifier: Qualifier,
}

/// The references the rule is asserted over (the module docs state what the rows span).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the host AWS publishes this account's registry under, named by tag",
            region: "us-west-2",
            repository: "inference",
            tag: "1",
            registry: Registry::AwsPublishedHost,
            qualifier: Qualifier::Tag,
        },
        Row {
            case: "a namespaced repository named with no tag at all",
            region: "eu-west-1",
            repository: "team/inference",
            // The tag a reference naming none addresses, which is the convention a `docker push`
            // of a bare repository writes.
            tag: "latest",
            registry: Registry::AwsPublishedHost,
            qualifier: Qualifier::None,
        },
        Row {
            case: "a reference that pins the digest the registry minted",
            region: "ap-southeast-2",
            repository: "pinned-inference",
            tag: "3",
            registry: Registry::AwsPublishedHost,
            qualifier: Qualifier::Digest,
        },
        Row {
            case: "the address this emulator's registry published for the repository",
            region: "us-east-1",
            repository: "published-inference",
            tag: "2",
            registry: Registry::PublishedAuthority,
            qualifier: Qualifier::Tag,
        },
    ]
}

/// The authority a row's reference writes ahead of the repository.
async fn specified_registry(emulator: &Emulator, row: &Row) -> String {
    match row.registry {
        Registry::AwsPublishedHost => registry_host(row.region),
        Registry::PublishedAuthority => {
            let uri = emulator
                .published_repository_uri(row.case, row.region, row.repository)
                .await;
            uri.split_once('/')
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: expected <authority>/<repository>, got {uri:?}",
                        row.case
                    )
                })
                .0
                .to_string()
        }
    }
}

/// The host AWS publishes this account's registry in `region` under, which is the spelling a
/// client writes a reference into that registry by hand in (the registry URL format
/// `AuthorizationData$proxyEndpoint` documents,
/// `https://aws_account_id.dkr.ecr.region.amazonaws.com`).
fn registry_host(region: &str) -> String {
    format!("{ACCOUNT}.dkr.ecr.{region}.amazonaws.com")
}

/// RULE: the digest path a hosted variant's image is reported as is the registry and repository
/// the create specified with the digest of the image in place of whatever qualified it — and that
/// path RESOLVES at the registry this emulator serves, which answers the authority the path names
/// with the manifest the push stored, answers nothing for the same path at another Region's
/// registry, and answers nothing at all without the credential it minted.
#[tokio::test]
async fn a_deployed_image_path_is_pulled_back_at_the_registry_it_names() {
    let emulator = Emulator::new();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let region = row.region;
        let pushed = emulator
            .push_image(case, region, row.repository, row.tag)
            .await;
        let registry = specified_registry(&emulator, &row).await;
        let image = match row.qualifier {
            Qualifier::Tag => format!("{registry}/{}:{}", row.repository, row.tag),
            Qualifier::None => format!("{registry}/{}", row.repository),
            Qualifier::Digest => format!("{registry}/{}@{}", row.repository, pushed.digest),
        };

        // What the deployment recorded: the path as specified, that path at the digest the
        // registry holds for it, and the instant it was resolved.
        let name = format!("served-path-{index}");
        let deployed = emulator.deployed_image(case, region, &name, &image).await;
        assert_eq!(
            deployed.get("SpecifiedImage").and_then(Value::as_str),
            Some(image.as_str()),
            "case {case:?}: expected SpecifiedImage {image:?}, got {deployed}"
        );
        let expected = format!(
            "{}@{}",
            specified_registry_and_repository(&image),
            pushed.digest
        );
        let resolved = deployed
            .get("ResolvedImage")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected a ResolvedImage, got {deployed}"));
        assert_eq!(
            resolved, expected,
            "case {case:?}: expected the specified registry and repository at the digest the \
             registry minted ({expected:?}), got {resolved:?}"
        );
        assert!(
            deployed
                .get("ResolutionTime")
                .and_then(Value::as_f64)
                .is_some(),
            "case {case:?}: expected a ResolutionTime, got {deployed}"
        );

        // The pull that path exists to make possible, read the way a container client reads it:
        // split on the first `/`, ask that authority for the repository's manifest by the digest
        // the path pins.
        let (authority, held) = resolved.split_once('/').unwrap_or_else(|| {
            panic!("case {case:?}: expected <registry>/<repository>@<digest>, got {resolved:?}")
        });
        let (held_repository, digest) = held.rsplit_once('@').unwrap_or_else(|| {
            panic!("case {case:?}: expected <repository>@<digest>, got {held:?}")
        });
        let credential = docker_login(&emulator, case, region).await;
        let path = format!("/v2/{held_repository}/manifests/{digest}");
        let served = registry_get(&emulator, authority, &path, Some(&credential)).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: expected the registry at {authority:?} to serve {path:?}, got {} \
             with {:?}",
            served.status, served.body
        );
        assert_eq!(
            served.content_digest, pushed.digest,
            "case {case:?}: expected the manifest's own digest from {path:?}, got {:?}",
            served.content_digest
        );
        assert_eq!(
            served.body, pushed.manifest,
            "case {case:?}: expected the manifest the push stored from {path:?}, got {:?}",
            served.body
        );

        // The authority is read: an Amazon ECR registry is one account's in ONE Region, so the
        // same path addressed to another Region's registry of this account reaches no image.
        let foreign = registry_host(FOREIGN_REGION);
        let elsewhere = registry_get(&emulator, &foreign, &path, Some(&credential)).await;
        assert_eq!(
            (elsewhere.status, elsewhere.code.as_str()),
            NAME_UNKNOWN,
            "case {case:?}: expected the registry at {foreign:?} to hold no {path:?}, got {} \
             with {:?}",
            elsewhere.status,
            elsewhere.body
        );

        // And the credential is read: that plane authorises itself with what
        // `GetAuthorizationToken` minted, so a pull presenting none reaches no repository.
        let anonymous = registry_get(&emulator, authority, &path, None).await;
        assert_eq!(
            (anonymous.status, anonymous.code.as_str()),
            UNAUTHORIZED,
            "case {case:?}: expected {path:?} to reach no repository without a credential, got \
             {} with {:?}",
            anonymous.status,
            anonymous.body
        );
    }
}
