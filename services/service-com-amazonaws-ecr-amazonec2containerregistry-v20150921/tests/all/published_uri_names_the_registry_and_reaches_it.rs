// SPDX-License-Identifier: CC0-1.0

//! The REGISTRY a consumer of `Repository$repositoryUri` recovers from the value, and whether the
//! authority it recovered it from answers.
//!
//! The rule under test: **the authority every `Repository`-shaped response publishes ahead of the
//! repository's name is that repository's registry written as a registry is NAMED — the owning
//! account's registry id, the literal labels `dkr` and `ecr`, then the registry's Region — over a
//! zone an address this emulator answers that registry at stands in, carrying that address's own
//! port; and the path after the first `/` is exactly `Repository$repositoryName`. The same
//! authority is what a `docker login` is pointed at
//! (`AuthorizationData$proxyEndpoint`), and a client holding nothing but the published value
//! reaches that registry's own registry API at it.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! smithy_query(query="doc",shape="AuthorizationData",member="proxyEndpoint",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations", and the registry URL format the model states is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com` (`AuthorizationData$proxyEndpoint`). A
//! consumer does TWO things with the authority it splits out of such a value: it READS which
//! registry holds the repository out of the labels ahead of the zone — the account to ask
//! `GetAuthorizationToken` for, the Region to scope an `ecr:` call to, the registry a container
//! client logs in to — and it DIALS that host to push or pull. Both have to hold at once, which is
//! what these rows assert: the labels are AWS's own, and the zone they stand over is one a
//! resolver answers with the interface the core binds its listeners on (RFC 6761 reserves
//! `localhost` "and any names falling within `.localhost.`" for it), never one AWS serves its own
//! registries in, where a name is answered with genuine Amazon ECR.
//!
//! What this suite adds to its siblings: `crate::repository_uri_registry_dns_labels` reads the
//! labels off every reporting operation and `crate::published_repository_address_is_dialable`
//! dials the value; this one is the RECOVERY table — for each row it recovers the registry id and
//! the Region out of the authority, compares them with the account this emulator serves and the
//! Region the call was signed for, and then has a client holding nothing but the value open a
//! connection to that authority and be served that registry's version check. The rows end on the
//! read-back and on the login URL, so the create, the read and `GetAuthorizationToken` cannot
//! disagree about which registry the repository is in.
//!
//! The rows differ along what the rule generalises over: the Region — and so the partition —
//! whose registry holds the repository, the repository-name forms `RepositoryName`'s pattern
//! admits (including the `<cachePrefix>/<upstream path>` name a repository minted under a pull
//! through cache rule carries, whose own `/` separators all follow the first), and how the
//! repository came to exist (named by the client, or named under a cache rule's prefix).
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use serde_json::{json, Value};

use crate::wire::{
    at, dialled_repository_uri, emulator_with_engine, ok_in_region, registry_connect_and_get,
    registry_region_served_at, REGISTRY_ID,
};

/// The label run AWS writes between the owning account's registry id and the registry's Region,
/// spelled out here rather than read through this service's own reader so a value spelling it
/// differently fails these rows.
///
/// Source: `AuthorizationData$proxyEndpoint`, "The Amazon ECR registry URL format is
/// `https://aws_account_id.dkr.ecr.region.amazonaws.com`".
const REGISTRY_LABELS: &str = ".dkr.ecr.";

/// The upstream a row's cache rule mirrors: the registry and the URL `CreatePullThroughCacheRule`
/// takes for Amazon ECR Public.
const UPSTREAM: (&str, &str) = ("ecr-public", "public.ecr.aws");

/// One repository this registry holds, and how it came to hold it.
struct Held {
    case: &'static str,
    /// The Region whose registry holds it — the `region` label of the registry URL format.
    region: &'static str,
    /// The cache-rule prefix the repository is named under, or `None` for a name the client chose
    /// for itself.
    cache_prefix: Option<&'static str>,
    /// The repository's own name: the whole of it, cache prefix included.
    name: &'static str,
}

/// The rows: Regions of four partitions, the repository-name forms the model admits, and both
/// ways a repository comes to exist.
const HELD: &[Held] = &[
    Held {
        case: "the shortest name the length bound admits",
        region: "us-east-1",
        cache_prefix: None,
        name: "ab",
    },
    Held {
        case: "a plain name in another commercial Region",
        region: "ap-southeast-2",
        cache_prefix: None,
        name: "named",
    },
    Held {
        case: "a namespaced name in a partition publishing its own DNS suffix",
        region: "cn-north-1",
        cache_prefix: None,
        name: "team/named",
    },
    Held {
        case: "a name carrying each separator the pattern admits, in a GovCloud Region",
        region: "us-gov-west-1",
        cache_prefix: None,
        name: "a.b_c--d",
    },
    Held {
        case: "a single-segment upstream path under a cache prefix",
        region: "eu-central-1",
        cache_prefix: Some("mirror"),
        name: "mirror/alpine",
    },
    Held {
        case: "a three-level upstream path under a cache prefix",
        region: "us-west-2",
        cache_prefix: Some("ptc"),
        name: "ptc/docker/library/busybox",
    },
];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// Recover the registry and the repository from the published `uri` the way a consumer does —
/// split on the FIRST `/`, read the labels ahead of the zone — asserting each half, and answer the
/// authority it would dial.
fn recovered_registry(case: &str, uri: &str, region: &str, name: &str) -> String {
    let (authority, path) = dialled_repository_uri(case, uri);
    assert_eq!(
        path, name,
        "case {case:?}: expected the repository's own name as the whole path of {uri:?}, got \
         {path:?}"
    );
    let host = service_common::data_plane_addressing::host_only(&authority).to_ascii_lowercase();
    // The registry a client authenticates against is read out of the authority: the label run AWS
    // documents has to be there to be read at all.
    assert!(
        host.contains(REGISTRY_LABELS),
        "case {case:?}: expected {REGISTRY_LABELS:?} in the authority of {uri:?}, got {host:?}"
    );
    // And the labels around it name THIS account's registry in the Region the call was signed for,
    // composed here from the request and this emulator's own identity.
    let names_the_registry = format!("{REGISTRY_ID}{REGISTRY_LABELS}{region}.");
    assert!(
        host.starts_with(&names_the_registry),
        "case {case:?}: expected the authority of {uri:?} to name the registry \
         {names_the_registry:?} holds, got {host:?}"
    );
    // The zone those labels stand over is one a resolver answers with the interface this emulator
    // binds its listeners on, and never one AWS publishes its own endpoints in, where the name
    // would be answered with genuine Amazon ECR.
    assert!(
        service_common::data_plane_addressing::names_the_loopback_interface(&host),
        "case {case:?}: expected the registry's labels over a zone that resolves to the interface \
         this emulator binds its listeners on in {uri:?}, got {host:?}"
    );
    for suffix in service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES {
        assert!(
            !host.ends_with(suffix),
            "case {case:?}: expected a zone this emulator answers in rather than {suffix:?} in \
             {uri:?}, got {host:?}"
        );
    }
    // It carries the port the registry's own socket answers on, so the value is an address and not
    // a name alone.
    let port = service_common::data_plane_addressing::addressed_port(Some(&authority));
    assert!(
        port.is_some_and(|port| (1..=i32::from(u16::MAX)).contains(&port)),
        "case {case:?}: expected the port serving this registry in {uri:?}, got {port:?}"
    );
    authority
}

/// RULE: every repository this registry holds is published at an authority that NAMES the registry
/// holding it and ANSWERS for it — whatever Region holds it, whatever the repository is named, and
/// whether the client named it or a pull through cache rule's prefix did.
#[tokio::test]
async fn a_published_repository_uri_names_its_registry_and_answers_at_that_name() {
    for row in HELD {
        let (router, engine) = emulator_with_engine();
        let case = format!("{}, in {}", row.case, row.region);

        if let Some(prefix) = row.cache_prefix {
            ok_in_region(
                &router,
                &case,
                row.region,
                "CreatePullThroughCacheRule",
                &json!({
                    "ecrRepositoryPrefix": prefix,
                    "upstreamRegistry": UPSTREAM.0,
                    "upstreamRegistryUrl": UPSTREAM.1,
                }),
            )
            .await;
        }

        let created = ok_in_region(
            &router,
            &case,
            row.region,
            "CreateRepository",
            &json!({"repositoryName": row.name}),
        )
        .await;
        let uri = text(&case, &created, "/repository/repositoryUri");
        let authority = recovered_registry(&case, &uri, row.region, row.name);

        // The registry the recovered authority ADDRESSES is the one holding the repository, by
        // this service's own reading of that question — the reading another service resolves a
        // reference written on a published value by.
        assert_eq!(
            registry_region_served_at(&engine, &authority).as_deref(),
            Some(row.region),
            "case {case:?}: expected {authority:?} to address the registry holding {:?}",
            row.name
        );

        // The registry a `docker login` is pointed at is that same authority behind a scheme, so
        // the registry a client authenticates against is the registry its image reference names.
        let issued =
            ok_in_region(&router, &case, row.region, "GetAuthorizationToken", &json!({})).await;
        let proxy = text(&case, &issued, "/authorizationData/0/proxyEndpoint");
        assert_eq!(
            proxy,
            format!("https://{authority}"),
            "case {case:?}: expected the login URL to name the registry {uri:?} is published at"
        );

        // And a client holding NOTHING BUT the published value opens a connection to that
        // authority and is served this registry's own version check, which is what makes the value
        // usable rather than merely well shaped.
        let token = text(&case, &issued, "/authorizationData/0/authorizationToken");
        let (status, body) =
            registry_connect_and_get(&engine, &case, &authority, "/v2/", &token, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the registry API to answer a connection opened to the \
             published {authority:?}, got HTTP {status} with {body:?}"
        );

        // The read a client discovers the push target through reports the very same value, so a
        // container reference built on either is the same reference.
        let described = ok_in_region(
            &router,
            &case,
            row.region,
            "DescribeRepositories",
            &json!({"repositoryNames": [row.name]}),
        )
        .await;
        let read = text(&case, &described, "/repositories/0/repositoryUri");
        assert_eq!(
            read, uri,
            "case {case:?}: expected the read to publish the create's own value"
        );
        recovered_registry(&case, &read, row.region, row.name);

        // The delete echoes what it removed, at that same value.
        let deleted = ok_in_region(
            &router,
            &case,
            row.region,
            "DeleteRepository",
            &json!({"repositoryName": row.name}),
        )
        .await;
        assert_eq!(
            text(&case, &deleted, "/repository/repositoryUri"),
            uri,
            "case {case:?}: expected the delete to echo the value the create published"
        );
    }
}
