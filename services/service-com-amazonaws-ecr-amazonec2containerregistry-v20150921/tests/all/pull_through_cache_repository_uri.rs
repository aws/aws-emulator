// SPDX-License-Identifier: CC0-1.0

//! What a client that MIRRORS an upstream image builds out of a published repository URI, and
//! what following it reaches.
//!
//! The rule under test: **a reference a consumer composes by APPENDING path segments and a tag
//! to a published `Repository$repositoryUri` keeps the whole published value — the authority it
//! DIALS, which is the socket serving the registry that published the value — and names the
//! repository in that registry whose own published URI is exactly that composed value without
//! the tag.** `Repository$repositoryUri` is "The URI for the repository.
//! You can use this URI for container image `push` and `pull` operations":
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! so every consumer that wants an image under a path DEEPER than the repository it was handed
//! — an ECS task definition `image`, an EKS pod image, a Lambda `ImageUri`, a buildspec push
//! target — writes the deeper path after the value and a tag after that. Under a pull through
//! cache rule that is the ordinary case: "a pull through cache rule provides a way to cache
//! images from an upstream registry source in your Amazon ECR private registry"
//! (`CreatePullThroughCacheRule`), so the private reference for an upstream image is the URI
//! published under the rule's prefix with the upstream image's own path appended, and the
//! FIRST pull of it is what mints the cache repository `<prefix>/<upstream path>`.
//!
//! What that requires of the published value is that it survive being EXTENDED: whatever a
//! consumer writes after it, the address a client dials is still the one the registry published
//! and still serves that registry, and the extended value is still the published URI of a
//! repository of this registry — the one the pull mints. Everything a consumer appends lands in
//! the path, so the registry's identity has to travel ahead of it, in the authority — a value
//! whose authority named something else, or that carried the registry's address after the
//! repository's own name, would lose the registry the moment a consumer appended anything.
//! Which registry that authority names is read back from the socket serving it
//! (`crate::wire::registry_region_served_at`), and is reported beside the value by
//! `Repository$registryId` and `Repository$repositoryArn`.
//!
//! The published LAYOUT itself, across every operation that reports a `Repository`, is
//! `crate::repository_uri_registry_layout`; the value read off a repository created under a
//! rule's prefix, and followed as a reference of its own, is
//! `crate::repository_registry_uri` (`the_reported_uri_is_the_reference_a_client_pulls_the_image_by`);
//! the mirror the registry mints for itself is `crate::cached_repository_registry_address`.
//! This suite is the one question none of those asks: what a consumer gets by COMPOSING PAST
//! the repository name it was handed. An earlier revision of this file left that question with
//! no suite of its own, on the ground that driving the create-and-pull sequence a second time
//! asserts nothing new; what is asserted below is the COMPOSITION itself — a path appended to a
//! value handed out for another repository, read back and followed — which is the reading every
//! consumer of the member makes and which none of those suites performs.
//!
//! The second test holds the other half of the member for the same client: the LABELS the value
//! it is handed carries, spelled out here rather than read through this service's own reader of a
//! registry host, over the authority this emulator ANSWERS that registry at. The registry URL
//! format the model writes down (`AuthorizationData$proxyEndpoint`: "The Amazon ECR registry URL
//! format is `https://aws_account_id.dkr.ecr.region.amazonaws.com`") is the FIXED part of the
//! template — the owning account's registry id, then the literal labels `dkr` and `ecr`, then the
//! Region — and the zone and port that stands over are an address of this process, because the
//! value is published AND served. A repository minted under a cache rule's prefix is the case
//! where that matters most: its name is itself `<prefix>/<upstream path>`, so a consumer feeding
//! the value to a task definition, a pod spec or a `docker pull` has to recover the registry from
//! the authority ahead of a multi-segment path.

use serde_json::json;

use crate::wire::{
    assert_published_registry_authority, at, dialled_repository_reference, dialled_repository_uri,
    emulator_with_engine, ok_in_region, published_registry_authority, published_repository_uri,
    registry_connect_and_get, registry_get, registry_region_served_at, REGISTRY_ID,
};

/// The upstream these rules cache from, and the `UpstreamRegistry` value that URL belongs to
/// (`smithy_query(query="operation", operation="CreatePullThroughCacheRule")`, members
/// `upstreamRegistry` and `upstreamRegistryUrl`).
const UPSTREAM: (&str, &str) = ("ecr-public", "public.ecr.aws");

/// One mirroring client: the Region it works in, the rule's prefix, the repository it is handed
/// a URI for, the upstream image path it appends to that URI, and the tag it asks for.
struct Composed {
    case: &'static str,
    /// The Region the rule is registered and the repositories live in — a Region keys the
    /// stored record, so the rows span partitions rather than one Region.
    region: &'static str,
    /// `ecrRepositoryPrefix` as `CreatePullThroughCacheRule` carries it.
    prefix: &'static str,
    /// The repository the client reads `repositoryUri` off — the name it created under the
    /// rule's prefix, which is the prefix itself or a path under it.
    handed: &'static str,
    /// The path the client APPENDS to that URI, one or more segments deep.
    appended: &'static str,
    /// The tag the composed reference carries.
    tag: &'static str,
}

/// The rows the suite drives: the Region (and so the partition's DNS suffix), how deep the
/// prefix, the repository handed over and the appended path are, and the tag — which is what
/// the rule generalises over. None of them is the Region or the name any recorded run used.
const COMPOSED: &[Composed] = &[
    Composed {
        case: "a three-level upstream path appended to the prefix repository",
        region: "us-west-2",
        prefix: "ptc-mirror",
        handed: "ptc-mirror",
        appended: "docker/library/busybox",
        tag: "latest",
    },
    Composed {
        case: "one segment appended under a nested prefix, in another commercial Region",
        region: "ap-southeast-2",
        prefix: "team/mirror",
        handed: "team/mirror",
        appended: "alpine",
        tag: "3.20",
    },
    Composed {
        case: "a segment appended to a repository already deeper than the prefix",
        region: "us-gov-east-1",
        prefix: "ptc-mirror",
        handed: "ptc-mirror/docker",
        appended: "library/hello-world",
        tag: "1.0.0",
    },
    Composed {
        case: "a Region of a partition with its own DNS suffix",
        region: "cn-north-1",
        prefix: "ptc-mirror",
        handed: "ptc-mirror",
        appended: "library/nginx",
        tag: "stable",
    },
];

#[tokio::test]
async fn a_reference_composed_on_a_published_uri_names_the_cache_repository_it_pulls() {
    for row in COMPOSED {
        let (router, engine) = emulator_with_engine();
        let case = format!("{}, in {}", row.case, row.region);
        let cached = format!("{}/{}", row.handed, row.appended);

        ok_in_region(
            &router,
            &case,
            row.region,
            "CreatePullThroughCacheRule",
            &json!({
                "ecrRepositoryPrefix": row.prefix,
                "upstreamRegistry": UPSTREAM.0,
                "upstreamRegistryUrl": UPSTREAM.1,
            }),
        )
        .await;
        let created = ok_in_region(
            &router,
            &case,
            row.region,
            "CreateRepository",
            &json!({"repositoryName": row.handed}),
        )
        .await;
        let handed_uri = at(&created, "/repository/repositoryUri")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a repositoryUri, got {created}"))
            .to_string();

        // What the client writes: the value it was handed, the upstream image's own path, and
        // the tag. Then it reads its own reference back the way a container client does — the
        // authority ahead of the first '/', the tag after the last ':'.
        let reference = format!("{handed_uri}/{}:{}", row.appended, row.tag);
        let (addressed, tag) = reference.rsplit_once(':').unwrap_or_else(|| {
            panic!("case {case:?}: expected a tagged reference, got {reference:?}")
        });
        assert_eq!(
            tag, row.tag,
            "case {case:?}: expected the tag the client asked for in {reference:?}, got {tag:?}"
        );
        // Split through the one reading every suite of this crate follows a published value
        // past its authority by (`crate::wire::dialled_repository_reference`).
        let (authority, repository_path) = dialled_repository_reference(&case, addressed);

        // The registry the composed reference reaches is still the one that published the
        // value: the address it dials is that registry's own socket, so what the consumer
        // appended went into the path and left the registry's identity untouched.
        assert_eq!(
            authority,
            published_registry_authority(&engine, row.region),
            "case {case:?}: expected {reference:?} to dial the registry of {:?} that published \
             {handed_uri:?}, got {authority:?}",
            row.region
        );
        assert_published_registry_authority(&case, &authority);
        assert_eq!(
            registry_region_served_at(&engine, &authority).as_deref(),
            Some(row.region),
            "case {case:?}: expected the address {authority:?} of {reference:?} to serve the \
             registry of {:?} holding the image",
            row.region
        );
        assert_eq!(
            repository_path, cached,
            "case {case:?}: expected the composed reference to name the cache repository, got \
             {repository_path:?} in {reference:?}"
        );

        // The composed value, tag aside, IS the published URI of the repository it names — so
        // the client that appended a path is addressing a repository of this registry, not a
        // string of its own making.
        let composed_uri = format!("{authority}/{repository_path}");
        let published = published_repository_uri(&engine, row.region, &cached);
        assert_eq!(
            composed_uri, published,
            "case {case:?}: expected the composed reference to be the published URI of \
             {cached:?}, got {composed_uri:?}"
        );

        // Following it reaches this registry, which caches the upstream image the rule covers:
        // the first pull of a covered reference is what mints the mirrored repository.
        let issued =
            ok_in_region(&router, &case, row.region, "GetAuthorizationToken", &json!({})).await;
        let token = at(&issued, "/authorizationData/0/authorizationToken")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected an authorizationToken, got {issued}"))
            .to_string();
        let (status, body) = registry_get(
            &router,
            &authority,
            &format!("/v2/{repository_path}/manifests/{tag}"),
            &token,
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a pull at {reference:?} must reach the image the rule caches, got \
             HTTP {status} with {body:?}"
        );

        // Backed by state the registry answers for on its own: the mirrored repository the pull
        // minted is reported at its own published URI, which is the value the client composed.
        let described = ok_in_region(
            &router,
            &case,
            row.region,
            "DescribeRepositories",
            &json!({"repositoryNames": [cached]}),
        )
        .await;
        let reported = at(&described, "/repositories/0/repositoryUri");
        assert_eq!(
            reported,
            json!(composed_uri),
            "case {case:?}: expected the cached repository to be published at the value the \
             client composed, got {reported} in {described}"
        );
        // The identity the consumer reads instead of parsing the address, on the very response
        // that carries the composed URI.
        assert_eq!(
            at(&described, "/repositories/0/registryId"),
            json!(REGISTRY_ID),
            "case {case:?}: expected the cached repository to report the owning account beside \
             its URI, got {described}"
        );
        // `Repository$repositoryArn` "contains the `arn:aws:ecr` namespace, followed by the
        // region of the repository, Amazon Web Services account ID of the repository owner,
        // repository namespace, and repository name", so the tail of the ARN is what names this
        // Region, this account and the repository the pull minted; the partition label ahead of
        // it is not this suite's subject.
        let arn = at(&described, "/repositories/0/repositoryArn")
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            arn.ends_with(&format!(
                ":ecr:{}:{REGISTRY_ID}:repository/{cached}",
                row.region
            )),
            "case {case:?}: expected the cached repository's ARN to name its Region, this \
             account and {cached:?}, got {arn:?}"
        );
        let held = ok_in_region(
            &router,
            &case,
            row.region,
            "BatchGetImage",
            &json!({"repositoryName": cached, "imageIds": [{"imageTag": row.tag}]}),
        )
        .await;
        assert_eq!(
            at(&held, "/failures"),
            json!([]),
            "case {case:?}: expected the cached image to be held by {cached:?}, got {held}"
        );
        assert_eq!(
            at(&held, "/images/0/imageManifest"),
            json!(body),
            "case {case:?}: expected the API to report the very manifest the pull served, got \
             {held}"
        );
    }
}

/// The two fixed labels an Amazon ECR registry host carries between the owning account's registry
/// id and the registry's Region, as the registry URL format the model documents spells them
/// (`AuthorizationData$proxyEndpoint`: "The Amazon ECR registry URL format is
/// `https://aws_account_id.dkr.ecr.region.amazonaws.com`"). Spelled out here rather than read
/// through this service's own reader of a registry host, so a published value spelling, ordering
/// or scoping them any other way fails these rows even where that reader were taught to accept it.
const FIXED_REGISTRY_LABELS: [&str; 2] = ["dkr", "ecr"];

/// One repository minted under a cache rule's prefix: the Region its registry lives in, the rule's
/// `ecrRepositoryPrefix`, and the upstream image path the repository's own name carries under it.
struct Mirrored {
    case: &'static str,
    region: &'static str,
    prefix: &'static str,
    /// The upstream image's own path, which follows the prefix in the repository's name — so the
    /// value published for it carries a path of more than one segment after its authority.
    upstream_path: &'static str,
}

/// The rows the labelling test drives: the Region (and so the partition), how deep the rule's
/// prefix is and how deep the upstream image path under it is — what the rule generalises over.
/// None of them is the Region or the prefix any recorded run used.
const MIRRORED: &[Mirrored] = &[
    Mirrored {
        case: "a three-level upstream path under a single-label prefix",
        region: "us-west-2",
        prefix: "mirror",
        upstream_path: "docker/library/redis",
    },
    Mirrored {
        case: "a one-segment upstream path under a nested prefix",
        region: "ap-south-1",
        prefix: "team/upstream",
        upstream_path: "alpine",
    },
    Mirrored {
        case: "a Region of a partition publishing its own DNS suffix",
        region: "cn-northwest-1",
        prefix: "cache",
        upstream_path: "library/nginx",
    },
    Mirrored {
        case: "a GovCloud Region",
        region: "us-gov-west-1",
        prefix: "ptc",
        upstream_path: "docker/library/hello-world",
    },
];

/// RULE: the `Repository$repositoryUri` published for a repository minted under a pull through
/// cache rule's prefix names the registry holding it over an address this emulator ANSWERS
/// that registry's registry API at, followed by one `/` and exactly the repository's own name,
/// however many segments that name carries. So a consumer that splits the value on the first `/`
/// has the authority to dial ahead of the multi-segment path, and a client holding
/// nothing but the value opens a connection to it and is served that registry.
#[tokio::test]
async fn a_repository_minted_under_a_cache_rule_is_published_on_its_registrys_served_address() {
    for row in MIRRORED {
        let (router, engine) = emulator_with_engine();
        let case = format!("{}, in {}", row.case, row.region);
        let cached = format!("{}/{}", row.prefix, row.upstream_path);

        ok_in_region(
            &router,
            &case,
            row.region,
            "CreatePullThroughCacheRule",
            &json!({
                "ecrRepositoryPrefix": row.prefix,
                "upstreamRegistry": UPSTREAM.0,
                "upstreamRegistryUrl": UPSTREAM.1,
            }),
        )
        .await;
        let created = ok_in_region(
            &router,
            &case,
            row.region,
            "CreateRepository",
            &json!({"repositoryName": cached}),
        )
        .await;
        let uri = at(&created, "/repository/repositoryUri")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a repositoryUri, got {created}"))
            .to_string();

        // Read the way a container client reads it: the authority ahead of the first `/`, and
        // then exactly the repository the registry is asked for.
        let (authority, path) = dialled_repository_uri(&case, &uri);
        assert_eq!(
            path, cached,
            "case {case:?}: expected the repository's own name as the whole path of {uri:?}, got \
             {path:?}"
        );

        // The HOST half: what is published names the registry holding the cached repository in
        // AWS's own registry host layout, over the zone of an address this emulator answers that
        // registry at. The labels are spelled out
        // here rather than read through this service's own reader, so a value spelling them
        // differently fails this row even where that reader were taught to accept it, and the name
        // is then put to this emulator — which registry does it answer that name for — rather than
        // only composed.
        let host = ::service_common::data_plane_addressing::host_only(&authority).to_string();
        let registry_layout = format!(
            "{REGISTRY_ID}.{}.{}.{}.",
            FIXED_REGISTRY_LABELS[0], FIXED_REGISTRY_LABELS[1], row.region
        );
        assert!(
            host.starts_with(&registry_layout),
            "case {case:?}: expected {registry_layout:?} ahead of the zone this registry is served \
             in, ahead of {cached:?} in {uri:?}, got {host:?}"
        );
        assert_eq!(
            registry_region_served_at(&engine, &authority).as_deref(),
            Some(row.region),
            "case {case:?}: expected {authority:?} to be served for the registry of {:?}",
            row.region
        );
        assert_published_registry_authority(&case, &authority);
        assert_eq!(
            authority,
            published_registry_authority(&engine, row.region),
            "case {case:?}: expected {uri:?} to carry the authority the registry of {:?} publishes \
             its repositories at, got {authority:?}",
            row.region
        );
        assert_eq!(
            uri,
            published_repository_uri(&engine, row.region, &cached),
            "case {case:?}: expected the published URI of {cached:?}, got {uri:?}"
        );

        // PUBLISHED and SERVED: the address published serves the registry of this
        // Region, and a client holding nothing but the value opens a connection to it and is
        // answered the version check every registry client makes first.
        assert_eq!(
            registry_region_served_at(&engine, &authority).as_deref(),
            Some(row.region),
            "case {case:?}: expected the address {authority:?} of {uri:?} to serve the registry of \
             {:?}",
            row.region
        );
        let issued =
            ok_in_region(&router, &case, row.region, "GetAuthorizationToken", &json!({})).await;
        let token = at(&issued, "/authorizationData/0/authorizationToken")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected an authorizationToken, got {issued}"))
            .to_string();
        let (status, body) =
            registry_connect_and_get(&engine, &case, &authority, "/v2/", &token, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the registry API to answer a connection opened to the \
             published {authority:?}, got HTTP {status} with {body:?}"
        );

        // Read back through the API: the repository is reported at the value the create
        // published, so what a task definition built on the create's answer names is the
        // repository this registry holds.
        let described = ok_in_region(
            &router,
            &case,
            row.region,
            "DescribeRepositories",
            &json!({"repositoryNames": [cached]}),
        )
        .await;
        assert_eq!(
            at(&described, "/repositories/0/repositoryUri"),
            json!(uri),
            "case {case:?}: expected the read to report the value the create published, got \
             {described}"
        );
    }
}
