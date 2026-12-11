// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for WHERE a resolved container image path points: the registry and
//! repository components of `DeployedImage$ResolvedImage`, and the digest they are pinned to.
//!
//! The RULE under test, over a TABLE of references rather than one recorded call:
//!
//! > `DeployedImage` documents the resolution in so many words: an image path specified in the
//! > `registry/repository[:tag]` form "resolves to a path of the form
//! > `registry/repository[@digest]`", and `DeployedImage$ResolvedImage` is "The specific digest
//! > path of the image hosted in this `ProductionVariant`"
//! > (`smithy_query(query="shape",shape="DeployedImage")`). So a resolved path is the SAME
//! > registry and the SAME repository the caller specified, with whatever qualified the
//! > image inside that repository — a tag, nothing at all, a digest — replaced by the digest
//! > the image resolved to. Only the digest is this emulator's to compute; the registry and
//! > repository components are the ones the create was given, which is what lets a client that
//! > pins or audits a deployment compare the resolved path against the repository it asked for
//! > and hand that path back to the registry holding it.
//!
//! The rows span what the rule generalises over: WHOSE Amazon ECR registry the reference
//! addresses (the caller's own, another account's, and an account AWS publishes SageMaker's
//! containers from), which Region's registry it addresses and whether that is the Region the
//! request is signed for, the zone the registry host sits in, how the reference names the image
//! inside the repository (a tag, no tag at all, a pinned digest), whether the repository is
//! namespaced, a registry that is no Amazon ECR registry at all (carrying a port), and a bare
//! repository naming no registry at all.
//!
//! The digest is asserted against the value Amazon ECR of this emulator ITSELF minted for a
//! pushed manifest, read back over that service's own API on the SAME engine, so this suite
//! states "one image, one digest, whichever service reports it" rather than comparing against a
//! value it composed — and it asserts it for both spellings of one reference, the address that
//! registry publishes for a push (`Repository$repositoryUri`) and the host AWS publishes the
//! registry under, each of which keeps the spelling the caller wrote.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>` and Amazon
//! ECR's own target form, `awsJson1_1`) through the same `MultiServiceRouter` the production
//! router assembles, with both services mounted on ONE engine.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The canonical account id every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`), which
/// is the account whose Amazon ECR registry this emulator serves.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// A digest in the form `ImageDigest` carries, for the row that PINS the image it names.
const PINNED_DIGEST: &str =
    "sha256:2222222222222222222222222222222222222222222222222222222222222222";

/// What one push stored: the manifest document byte for byte, and the digest the registry
/// minted for it.
///
/// Both halves are what a reader of a resolved image path checks against — the digest the path
/// pins, and the bytes a pull of that path has to serve — so the push answers both
/// ([`Emulator::push_image`]).
pub(crate) struct Pushed {
    pub(crate) manifest: String,
    pub(crate) digest: String,
}

/// SageMaker and Amazon ECR on ONE shared engine: the registry a reference addresses and the
/// digest it resolves to belong to that registry's store, so a push and a resolution have to
/// meet in one engine.
pub(crate) struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    pub(crate) fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests exercise handler behaviour, not SigV4; a request below carries a
        // credential scope only so the Region is the one it names.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_sagemaker_sagemaker::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::EmulatedService::new(
                engine,
            ),
        );
        Self { router }
    }

    /// The router every call of this harness goes through, for a suite that has to address a
    /// plane these helpers do not model — the registry's own `/v2` path space, which a
    /// container client talks to rather than an `awsJson1_1` target.
    pub(crate) fn router(&self) -> &MultiServiceRouter {
        &self.router
    }

    /// One call on an `awsJson1_1` target, signed for `region`, with whatever it answered.
    pub(crate) async fn call(
        &self,
        region: &str,
        service: &str,
        target: &str,
        body: &Value,
    ) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", target)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/{service}/\
                     aws4_request, SignedHeaders=host;x-amz-target, Signature=not-verified"
                ),
            )
            .body(bytes::Bytes::from(body.to_string()))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One SageMaker call in `region` that must be served.
    pub(crate) async fn sagemaker(
        &self,
        case: &str,
        region: &str,
        target: &str,
        body: &Value,
    ) -> Value {
        let (status, answered) = self
            .call(region, "sagemaker", &format!("SageMaker.{target}"), body)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {target} in {region}, got {status} with \
             {answered}"
        );
        answered
    }

    /// One Amazon ECR call in `region`, over that service's own target form.
    pub(crate) async fn ecr(&self, region: &str, operation: &str, body: &Value) -> (u16, Value) {
        self.call(
            region,
            "ecr",
            &format!("AmazonEC2ContainerRegistry_V20150921.{operation}"),
            body,
        )
        .await
    }

    /// The address Amazon ECR publishes `repository` of the registry this account owns in
    /// `region` at, read off `Repository$repositoryUri` — "The URI for the repository. You can
    /// use this URI for container image `push` and `pull` operations".
    ///
    /// Asked of that service's OWN API, so a reference built on it is the one a client that
    /// pushed an image would write, rather than an address this suite composed.
    pub(crate) async fn published_repository_uri(
        &self,
        case: &str,
        region: &str,
        repository: &str,
    ) -> String {
        let (status, created) = self
            .ecr(
                region,
                "DescribeRepositories",
                &json!({ "repositoryNames": [repository] }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the repository {repository} in {region} must be described, got \
             {status} with {created}"
        );
        created
            .pointer("/repositories/0/repositoryUri")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected a repositoryUri, got {created}"))
            .to_string()
    }

    /// Push a manifest to `repository` of `region`'s registry under `tag` through Amazon ECR's
    /// OWN `CreateRepository`/`PutImage`, and answer what that push stored: the manifest bytes
    /// and the digest that registry minted for them.
    ///
    /// The manifest declares no layer and no configuration blob, so the push needs no layer
    /// upload behind it; its annotation names the Region and the repository, so two pushes of
    /// two repositories store two different images.
    pub(crate) async fn push_image(
        &self,
        case: &str,
        region: &str,
        repository: &str,
        tag: &str,
    ) -> Pushed {
        let manifest = json!({
            "schemaVersion": 2,
            "mediaType": "application/vnd.docker.distribution.manifest.v2+json",
            "layers": [],
            "annotations": {
                "org.opencontainers.image.ref.name": format!("{region}/{repository}"),
            },
        })
        .to_string();
        let (status, created) = self
            .ecr(region, "CreateRepository", &json!({ "repositoryName": repository }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the repository {repository} must be created, got {status} with \
             {created}"
        );
        let (status, pushed) = self
            .ecr(
                region,
                "PutImage",
                &json!({
                    "repositoryName": repository,
                    "imageTag": tag,
                    "imageManifest": manifest,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the push of {repository}:{tag} must be served, got {status} with \
             {pushed}"
        );
        let digest = pushed
            .pointer("/image/imageId/imageDigest")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected a pushed digest, got {pushed}"))
            .to_string();
        Pushed { manifest, digest }
    }

    /// Host `image` on an endpoint and answer its first variant's first `DeployedImages` entry:
    /// a model around that one container image, an endpoint config naming it and an endpoint,
    /// all in `region`, then `DescribeEndpoint`.
    pub(crate) async fn deployed_image(
        &self,
        case: &str,
        region: &str,
        name: &str,
        image: &str,
    ) -> Value {
        self.sagemaker(
            case,
            region,
            "CreateModel",
            &json!({ "ModelName": name, "PrimaryContainer": { "Image": image } }),
        )
        .await;
        self.sagemaker(
            case,
            region,
            "CreateEndpointConfig",
            &json!({
                "EndpointConfigName": name,
                "ProductionVariants": [{
                    "VariantName": "AllTraffic",
                    "ModelName": name,
                    "InstanceType": "ml.m5.large",
                    "InitialInstanceCount": 1,
                }],
            }),
        )
        .await;
        self.sagemaker(
            case,
            region,
            "CreateEndpoint",
            &json!({ "EndpointName": name, "EndpointConfigName": name }),
        )
        .await;
        let described = self
            .sagemaker(case, region, "DescribeEndpoint", &json!({ "EndpointName": name }))
            .await;
        described
            .pointer("/ProductionVariants/0/DeployedImages/0")
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a DeployedImages entry in {described}")
            })
    }
}

/// Whether `digest` is in the form every reported image digest carries — the `ImageDigest`
/// shape's modelled pattern (`smithy_query(query="shape",shape="ImageDigest")`:
/// `^[Ss][Hh][Aa]256:[0-9a-fA-F]{64}$`).
pub(crate) fn is_image_digest(digest: &str) -> bool {
    match digest.split_once(':') {
        Some((algorithm, hex)) => {
            algorithm.eq_ignore_ascii_case("sha256")
                && hex.len() == 64
                && hex.chars().all(|digit| digit.is_ascii_hexdigit())
        }
        None => false,
    }
}

/// The `registry/repository` a reference names: everything the caller wrote, without the
/// `:tag` or `@digest` qualifying the reference's LAST component.
///
/// Written here independently of the service's own reading of a reference, so what the
/// assertions compare against is not the code under test. Only the component after the final
/// `/` can carry that qualifier, so a registry carrying a port keeps its port.
pub(crate) fn specified_registry_and_repository(image: &str) -> &str {
    let last = image.rfind('/').map_or(0, |slash| slash + 1);
    match image[last..].find(['@', ':']) {
        Some(qualifier) => &image[..last + qualifier],
        None => image,
    }
}

/// The resolved path a deployed image entry reports, with every member of the entry checked
/// against the rule first: `SpecifiedImage` echoes `image`, `ResolvedImage` is that path's own
/// registry and repository pinned to a digest in the modelled form — the check a client that
/// audits a deployment makes, `ResolvedImage` starting with the specified path's
/// `registry/repository` and `@sha256:` — and the resolution instant is reported.
///
/// Answers the digest the entry resolved to.
fn asserted_resolution(case: &str, deployed: &Value, image: &str) -> String {
    assert_eq!(
        deployed.get("SpecifiedImage").and_then(Value::as_str),
        Some(image),
        "case {case:?}: expected SpecifiedImage {image:?}, got {deployed}"
    );
    let resolved = deployed
        .get("ResolvedImage")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a ResolvedImage, got {deployed}"));
    let specified = specified_registry_and_repository(image);
    let pinned = format!("{specified}@sha256:");
    assert!(
        resolved.starts_with(&pinned),
        "case {case:?}: expected a path starting {pinned:?} — the registry and repository of \
         {image:?} pinned to a digest — got {resolved:?}"
    );
    let (named, digest) = resolved.rsplit_once('@').unwrap_or_else(|| {
        panic!("case {case:?}: expected <registry>/<repository>@<digest>, got {resolved:?}")
    });
    assert_eq!(
        named, specified,
        "case {case:?}: expected the registry and repository {specified:?} of {image:?}, got \
         {named:?} in {resolved:?}"
    );
    assert!(
        is_image_digest(digest),
        "case {case:?}: expected a sha256 digest in {resolved:?}, got {digest:?}"
    );
    assert!(
        deployed.get("ResolutionTime").and_then(Value::as_f64).is_some(),
        "case {case:?}: expected a ResolutionTime, got {deployed}"
    );
    digest.to_string()
}

/// One row of the table: a reference a model is created around, and what the resolved path it
/// is reported as has to pin.
struct Row {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The Region every call of the row is signed for.
    region: &'static str,
    /// The reference the model's container names.
    image: String,
    /// The digest the resolved path has to be pinned to, where the row's reference fixes it —
    /// a reference that pins a digest names the image by it.
    digest: Option<&'static str>,
}

/// The references the rule is asserted over (the module docs state what the rows span).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the caller's own registry in the Region the request is signed for",
            region: "us-east-1",
            image: format!("{ACCOUNT}.dkr.ecr.us-east-1.amazonaws.com/inference:1"),
            digest: None,
        },
        Row {
            case: "the caller's own registry in ANOTHER Region",
            region: "us-east-1",
            image: format!("{ACCOUNT}.dkr.ecr.us-west-2.amazonaws.com/inference:1"),
            digest: None,
        },
        Row {
            case: "a registry AWS publishes a built-in algorithm's image from",
            region: "us-west-2",
            image: "433757028032.dkr.ecr.us-west-2.amazonaws.com/xgboost:1".to_string(),
            digest: None,
        },
        Row {
            case: "another account's registry, a namespaced repository pinned by a digest",
            region: "eu-west-1",
            image: format!(
                "210987654321.dkr.ecr.eu-west-1.amazonaws.com/team/inference@{PINNED_DIGEST}"
            ),
            digest: Some(PINNED_DIGEST),
        },
        Row {
            case: "a repository named with no tag at all",
            region: "ap-southeast-2",
            image: format!("{ACCOUNT}.dkr.ecr.ap-southeast-2.amazonaws.com/inference"),
            digest: None,
        },
        Row {
            case: "a registry host in another partition's zone",
            region: "cn-north-1",
            image: format!("{ACCOUNT}.dkr.ecr.cn-north-1.amazonaws.com.cn/inference:1"),
            digest: None,
        },
        Row {
            case: "a registry that is no Amazon ECR registry, carrying a port",
            region: "us-east-1",
            image: "registry.example.com:5000/team/inference:v1.2".to_string(),
            digest: None,
        },
        Row {
            case: "a bare repository naming no registry at all",
            region: "us-east-1",
            image: "inference:latest".to_string(),
            digest: None,
        },
    ]
}

/// RULE: the resolved path a deployed image is reported as is the registry and repository the
/// create specified, with the tag or digest qualifying the image replaced by the digest it
/// resolved to — whichever registry the reference addresses, and whichever way it named the
/// image inside the repository.
#[tokio::test]
async fn a_deployed_image_resolves_the_specified_registry_and_repository_to_a_digest() {
    let emulator = Emulator::new();
    let mut resolved_digests: Vec<(&str, String)> = Vec::new();
    for (index, row) in rows().into_iter().enumerate() {
        let Row {
            case,
            region,
            image,
            digest,
        } = row;
        let name = format!("resolved-path-{index}");
        let deployed = emulator.deployed_image(case, region, &name, &image).await;
        let reported = asserted_resolution(case, &deployed, &image);
        match digest {
            Some(pinned) => assert_eq!(
                reported, pinned,
                "case {case:?}: a reference pinning a digest names the image by it, got \
                 {reported:?}"
            ),
            None => resolved_digests.push((case, reported)),
        }
    }
    // Each reference resolves to a digest of its own: nothing collapses two references onto
    // one digest, and nothing reports one reference's digest for another.
    let distinct: std::collections::BTreeSet<&String> =
        resolved_digests.iter().map(|(_, digest)| digest).collect();
    assert_eq!(
        distinct.len(),
        resolved_digests.len(),
        "expected one digest per reference, got {resolved_digests:?}"
    );
}

/// RULE: the digest the resolved path pins is the one the registry HOLDING the image minted for
/// it, and the registry and repository are the ones the reference named — so the two spellings
/// of one reference, the address Amazon ECR publishes for a push and the host AWS publishes the
/// registry under, pin the SAME digest while each keeping the path the caller wrote.
#[tokio::test]
async fn the_resolved_path_pins_the_digest_the_registry_holds() {
    let case = "an image pushed to this emulator's own registry";
    let region = "us-east-1";
    let repository = "held-inference";
    let emulator = Emulator::new();
    let pushed = emulator
        .push_image(case, region, repository, "1")
        .await
        .digest;
    assert!(
        is_image_digest(&pushed),
        "case {case:?}: the registry must mint a sha256 digest, got {pushed:?}"
    );
    let published = emulator
        .published_repository_uri(case, region, repository)
        .await;

    // Two spellings of the one reference: the address Amazon ECR handed the client that pushed
    // the image, and the host AWS publishes that registry under.
    let references = [
        ("the address the registry published", format!("{published}:1")),
        (
            "the host AWS publishes the registry under",
            format!("{ACCOUNT}.dkr.ecr.{region}.amazonaws.com/{repository}:1"),
        ),
    ];
    for (spelling, image) in references {
        let case = format!("{case}, named by {spelling}");
        let name = format!("held-{}", spelling.replace(' ', "-"));
        let deployed = emulator.deployed_image(&case, region, &name, &image).await;
        let reported = asserted_resolution(&case, &deployed, &image);
        assert_eq!(
            reported, pushed,
            "case {case:?}: expected the digest the registry minted ({pushed:?}), got \
             {reported:?}"
        );
    }
}

/// RULE: the same resolution holds wherever a deployed image is reported — an inference
/// component's own container reports the registry and repository its specification named,
/// pinned to a digest, exactly as a production variant does.
#[tokio::test]
async fn an_inference_component_resolves_its_specified_path_to_a_digest() {
    let case = "an inference component carrying its own container";
    let region = "us-east-1";
    let emulator = Emulator::new();
    let image = format!("{ACCOUNT}.dkr.ecr.{region}.amazonaws.com/component:3");
    emulator
        .sagemaker(
            case,
            region,
            "CreateEndpointConfig",
            &json!({
                "EndpointConfigName": "component-config",
                "ProductionVariants": [{
                    "VariantName": "AllTraffic",
                    "InstanceType": "ml.m5.large",
                    "InitialInstanceCount": 1,
                }],
            }),
        )
        .await;
    emulator
        .sagemaker(
            case,
            region,
            "CreateEndpoint",
            &json!({
                "EndpointName": "component-endpoint",
                "EndpointConfigName": "component-config",
            }),
        )
        .await;
    emulator
        .sagemaker(
            case,
            region,
            "CreateInferenceComponent",
            &json!({
                "InferenceComponentName": "image-component",
                "EndpointName": "component-endpoint",
                "VariantName": "AllTraffic",
                "Specification": {
                    "Container": { "Image": image },
                    "ComputeResourceRequirements": { "MinMemoryRequiredInMb": 1024 },
                },
                "RuntimeConfig": { "CopyCount": 1 },
            }),
        )
        .await;

    let described = emulator
        .sagemaker(
            case,
            region,
            "DescribeInferenceComponent",
            &json!({ "InferenceComponentName": "image-component" }),
        )
        .await;
    let deployed = described
        .pointer("/Specification/Container/DeployedImage")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected a DeployedImage in {described}"));
    asserted_resolution(case, &deployed, &image);
}
