// SPDX-License-Identifier: CC0-1.0

//! The two clone-URL members of `RepositoryMetadata`, read as ONE announcement.
//!
//! The rule under test: a repository's `cloneUrlHttp` and `cloneUrlSsh` are the form
//! CodeCommit PUBLISHES a clone URL in — the git host of the repository's Region
//! (`git-codecommit.<region>.amazonaws.com`) with the repository under `/v1/repos/` —
//! differing ONLY in the scheme each member documents ("The URL to use for cloning
//! the repository over HTTPS" and "The URL to use for cloning the repository over
//! SSH", `smithy_query(query="shape",shape="RepositoryMetadata")`). The Region and the
//! repository's name are the only variable parts, so the pair does not vary with the
//! endpoint the asking request arrived at, with the face that reports it, or with
//! whether this process has opened a git address of its own.
//!
//! The rows span what the announcement varies with (the repository name at both
//! published bounds of `RepositoryName` and every character class its pattern admits,
//! the Region, the face that reports the metadata, and a rename) and what it must NOT
//! vary with (the endpoint a read arrives at: an AWS-style host with no port, a loopback
//! address with one, an IPv6 literal with one, a container endpoint, and no `Host` at
//! all).
//!
//! [`crate::announced_clone_url`] asserts what the announced host SERVES; this suite
//! asserts that the two members are one announcement of one published address.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::repository_lifecycle::{
    emulator, emulator_with_engine, ok, published_clone_url, string_at, ENDPOINT_AUTHORITY, REGION,
};

/// Assert that the pair of clone-URL members `metadata` carries is the published
/// announcement of `repository` in `region`, and answer the host both of them name.
fn announced_host(
    label: &str,
    metadata: &Value,
    http: &str,
    ssh: &str,
    region: &str,
    repository: &str,
) -> String {
    let announced_http = string_at(metadata, http);
    let announced_ssh = string_at(metadata, ssh);
    assert_eq!(
        announced_http,
        published_clone_url("https", region, repository),
        "case {label:?}: cloneUrlHttp is the published URL for cloning over HTTPS, got \
         {announced_http:?}"
    );
    assert_eq!(
        announced_ssh,
        published_clone_url("ssh", region, repository),
        "case {label:?}: cloneUrlSsh is the published URL for cloning over SSH, got \
         {announced_ssh:?}"
    );
    // One repository has ONE git address: the two members differ in their scheme and in
    // nothing else, so the rest of each value is the same text.
    assert_eq!(
        announced_http.strip_prefix("https"),
        announced_ssh.strip_prefix("ssh"),
        "case {label:?}: both members announce one address, got {announced_http:?} and \
         {announced_ssh:?}"
    );
    announced_http
        .strip_prefix("https://")
        .and_then(|rest| rest.split_once('/'))
        .map(|(host, _path)| host.to_string())
        .unwrap_or_else(|| panic!("case {label:?}: {announced_http:?} names no host"))
}

/// The repository names the rows span: the model's own `RepositoryName` constraint is
/// `[\w\.-]{1,100}` (`smithy_query(query="shape",shape="RepositoryName")`), so the
/// rows carry both published bounds and every character class the pattern admits.
fn name_rows() -> Vec<(&'static str, String)> {
    vec![
        ("a one-character name", "c".to_string()),
        ("a plain name", "clone-url-members".to_string()),
        (
            "every punctuation the name pattern admits",
            "Clone_url.members-v2".to_string(),
        ),
        ("a name at the 100-character maximum", "m".repeat(100)),
    ]
}

#[tokio::test]
async fn both_clone_url_members_announce_the_one_published_address_of_the_repository() {
    let router = emulator();

    let mut hosts: Vec<(String, String)> = Vec::new();
    for (label, name) in name_rows() {
        let created = ok(
            &router,
            "CreateRepository",
            &json!({ "repositoryName": name }),
        )
        .await;
        let read = ok(&router, "GetRepository", &json!({ "repositoryName": name })).await;
        let batch = ok(
            &router,
            "BatchGetRepositories",
            &json!({ "repositoryNames": [name] }),
        )
        .await;

        // Every face that reports a RepositoryMetadata announces the same pair: the
        // values are rendered from the repository's Region and name, not stored per
        // face.
        for (face, payload, http, ssh) in [
            (
                "CreateRepository",
                &created,
                "/repositoryMetadata/cloneUrlHttp",
                "/repositoryMetadata/cloneUrlSsh",
            ),
            (
                "GetRepository",
                &read,
                "/repositoryMetadata/cloneUrlHttp",
                "/repositoryMetadata/cloneUrlSsh",
            ),
            (
                "BatchGetRepositories",
                &batch,
                "/repositories/0/cloneUrlHttp",
                "/repositories/0/cloneUrlSsh",
            ),
        ] {
            let case = format!("{label} through {face}");
            let host = announced_host(&case, payload, http, ssh, REGION, &name);
            hosts.push((case, host));
        }
    }

    // ONE host serves every repository of a Region, because the repository is named by
    // the path: every row and every face names that one host.
    let (first_label, first) = hosts
        .first()
        .cloned()
        .expect("the table holds at least one row");
    for (label, host) in &hosts {
        assert_eq!(
            host, &first,
            "case {label:?}: expected the host case {first_label:?} announced ({first:?}), \
             got {host:?}"
        );
    }

    // A rename moves the PATH of both members and leaves the host alone: the pair is
    // rendered on every read.
    let repository = "clone-url-members";
    let renamed = "clone-url-members-renamed";
    ok(
        &router,
        "UpdateRepositoryName",
        &json!({ "oldName": repository, "newName": renamed }),
    )
    .await;
    let after = ok(
        &router,
        "GetRepository",
        &json!({ "repositoryName": renamed }),
    )
    .await;
    let host = announced_host(
        "a renamed repository",
        &after,
        "/repositoryMetadata/cloneUrlHttp",
        "/repositoryMetadata/cloneUrlSsh",
        REGION,
        renamed,
    );
    assert_eq!(
        host, first,
        "case \"a renamed repository\": expected the announced host {first:?}, got {host:?}"
    );
}

#[tokio::test]
async fn both_members_name_the_published_host_of_the_repositorys_own_region() {
    let router = emulator();

    // The rows span the Region a repository is created in — the one variable part of
    // the published host — read back through the endpoint of ANOTHER Region, since the
    // repository's own Region is what addresses its git transport.
    for (label, region) in [
        ("the harness's Region", REGION),
        ("another Region", "eu-west-1"),
        ("a Region whose name is longer", "ap-southeast-4"),
    ] {
        let name = format!("published-host-{region}");
        let created = crate::wire::ok_as_in_region(
            &router,
            crate::wire::DEFAULT_ACCESS_KEY_ID,
            region,
            "CreateRepository",
            &json!({ "repositoryName": name }),
        )
        .await;
        let read = ok(&router, "GetRepository", &json!({ "repositoryName": name })).await;
        let batch = ok(
            &router,
            "BatchGetRepositories",
            &json!({ "repositoryNames": [name] }),
        )
        .await;
        for (face, payload, http, ssh) in [
            (
                "CreateRepository",
                &created,
                "/repositoryMetadata/cloneUrlHttp",
                "/repositoryMetadata/cloneUrlSsh",
            ),
            (
                "GetRepository",
                &read,
                "/repositoryMetadata/cloneUrlHttp",
                "/repositoryMetadata/cloneUrlSsh",
            ),
            (
                "BatchGetRepositories",
                &batch,
                "/repositories/0/cloneUrlHttp",
                "/repositories/0/cloneUrlSsh",
            ),
        ] {
            let case = format!("{label} through {face}");
            let host = announced_host(&case, payload, http, ssh, region, &name);
            assert_eq!(
                host,
                format!("git-codecommit.{region}.amazonaws.com"),
                "case {case:?}: both members name the published git host of the \
                 repository's own Region, got {host:?}"
            );
        }
    }
}

/// Read a repository's metadata through one face, as a request that arrived at
/// `host` — `None` for an in-process caller that sends no `Host` at all.
async fn metadata_arriving_at(
    router: &MultiServiceRouter,
    host: Option<&str>,
    operation: &str,
    body: &Value,
) -> Value {
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("CodeCommit_20150413.{operation}"))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDTESTKEY/20260101/us-west-2/codecommit/aws4_request, \
             SignedHeaders=host;x-amz-target, Signature=0000",
        );
    if let Some(host) = host {
        request = request.header("host", host);
    }
    let response = router
        .dispatch(
            request
                .body(bytes::Bytes::from(
                    serde_json::to_vec(body).expect("the request body serializes"),
                ))
                .expect("a well-formed request"),
        )
        .await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "operation {operation} arriving at {host:?}: {:?}",
        String::from_utf8_lossy(response.body())
    );
    serde_json::from_slice(response.body()).expect("a JSON response")
}

#[tokio::test]
async fn both_members_announce_the_published_address_whatever_endpoint_the_read_arrived_at() {
    let (router, engine) = emulator_with_engine();
    // This store was never written through `CreateRepository`, so this process opened no
    // git address of its own (`crate::state::git_endpoint`) — which changes nothing: the
    // announcement is the published form of the repository's Region and name, not a
    // reading of where this emulator happens to answer.
    let repository = "fallback-endpoint";
    let seeded_key = crate::harness::seeded_encryption_key(&engine, REGION);
    engine
        .state::<service_com_amazonaws_codecommit_codecommit_20150413::ComAmazonawsCodecommitCodecommit20150413State>()
        .lock()
        .repositories
        .insert(
            repository.to_string(),
            service_com_amazonaws_codecommit_codecommit_20150413::state::Repository::new(
                repository,
                None,
                seeded_key,
                BTreeMap::new(),
                REGION,
                std::time::SystemTime::now(),
            ),
        );

    // The rows span the forms an endpoint's authority takes: a host with no port, a
    // host with one, a loopback address with one, an IPv6 literal with one (whose
    // brackets hold colons of their own), and no endpoint at all. None of them changes
    // what the members announce.
    let endpoints: [(&str, Option<&str>); 5] = [
        ("the endpoint the harness addresses", Some(ENDPOINT_AUTHORITY)),
        ("a container endpoint with a port", Some("emulator.internal:8080")),
        ("a loopback endpoint with a port", Some("127.0.0.1:9297")),
        ("an IPv6 endpoint with a port", Some("[::1]:9297")),
        // Only an in-process caller sends no Host at all.
        ("no endpoint at all", None),
    ];

    for (label, host) in endpoints {
        let read = metadata_arriving_at(
            &router,
            host,
            "GetRepository",
            &json!({ "repositoryName": repository }),
        )
        .await;
        let batch = metadata_arriving_at(
            &router,
            host,
            "BatchGetRepositories",
            &json!({ "repositoryNames": [repository] }),
        )
        .await;
        for (face, payload, http, ssh) in [
            (
                "GetRepository",
                &read,
                "/repositoryMetadata/cloneUrlHttp",
                "/repositoryMetadata/cloneUrlSsh",
            ),
            (
                "BatchGetRepositories",
                &batch,
                "/repositories/0/cloneUrlHttp",
                "/repositories/0/cloneUrlSsh",
            ),
        ] {
            let case = format!("{label} through {face}");
            let announced = announced_host(&case, payload, http, ssh, REGION, repository);
            assert_eq!(
                announced,
                format!("git-codecommit.{REGION}.amazonaws.com"),
                "case {case:?}: the announced host is the published git host of the \
                 repository's Region, whatever endpoint the read arrived at, got \
                 {announced:?}"
            );
        }
    }
}
