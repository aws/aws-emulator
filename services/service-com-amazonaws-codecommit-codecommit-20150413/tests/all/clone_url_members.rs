// SPDX-License-Identifier: CC0-1.0

//! The two clone-URL members of `RepositoryMetadata`, read as ONE announcement.
//!
//! The rule under test: a repository's `cloneUrlHttp` and `cloneUrlSsh` are ONE address
//! of this EMULATOR with the repository named under the `/v1/repos/` path its git
//! transport serves, differing ONLY in the scheme each member documents ("The URL to use
//! for cloning the repository over HTTPS" and "The URL to use for cloning the repository
//! over SSH", `smithy_query(query="shape",shape="RepositoryMetadata")`). A clone URL is
//! handed to a git client, so it names the address this emulator answers that transport
//! on — the one this machine holds open for it when there is one, and the endpoint the
//! reading request reached otherwise — and never a host of AWS's own, which no client of
//! this emulator can reach.
//!
//! The rows span what the announcement varies with (the repository name at both published
//! bounds of `RepositoryName` and every character class its pattern admits, the face that
//! reports it, a rename, and — where this process holds no address open — the endpoint
//! the read arrived at) and what it must NOT vary with: the Region the repository was
//! created in, since one emulator serves every repository it holds.
//!
//! [`crate::announced_clone_url`] asserts what the announced host SERVES; this suite
//! asserts that the two members are one announcement of one served address.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::repository_lifecycle::{
    announced_clone_url, emulator_with_engine, ok, served_git_authority, string_at,
    ENDPOINT_AUTHORITY, REGION,
};

/// Assert that the pair of clone-URL members `metadata` carries is the one announcement
/// of `repository` on `authority`, and answer the host both of them name.
fn announced_host(
    label: &str,
    metadata: &Value,
    http: &str,
    ssh: &str,
    authority: &str,
    repository: &str,
) -> String {
    let announced_http = string_at(metadata, http);
    let announced_ssh = string_at(metadata, ssh);
    assert_eq!(
        announced_http,
        announced_clone_url("https", authority, repository),
        "case {label:?}: cloneUrlHttp is the served URL for cloning over HTTPS, got \
         {announced_http:?}"
    );
    assert_eq!(
        announced_ssh,
        announced_clone_url("ssh", authority, repository),
        "case {label:?}: cloneUrlSsh is the served URL for cloning over SSH, got \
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
async fn both_clone_url_members_announce_the_one_served_address_of_the_repository() {
    let (router, engine) = emulator_with_engine();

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
        // The address this machine holds open for the transport, which the create above
        // opened: the authority every face announces the repository on.
        let authority = served_git_authority(&engine);

        // Every face that reports a RepositoryMetadata announces the same pair: the
        // values are rendered from the serving endpoint and the name, not stored per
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
            let host = announced_host(&case, payload, http, ssh, &authority, &name);
            hosts.push((case, host));
        }
    }

    // ONE address serves every repository this emulator holds, because the repository is
    // named by the path: every row and every face names that one host.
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
        &served_git_authority(&engine),
        renamed,
    );
    assert_eq!(
        host, first,
        "case \"a renamed repository\": expected the announced host {first:?}, got {host:?}"
    );
}

#[tokio::test]
async fn both_members_name_the_served_address_whatever_region_the_repository_is_in() {
    let (router, engine) = emulator_with_engine();

    // The rows span the Region a repository is created in. It is NOT part of the
    // announced address: one emulator answers the git transport for every repository it
    // holds, whichever Region the repository belongs to, so the Region is carried by the
    // repository's ARN and not by its clone URLs.
    for (label, region) in [
        ("the harness's Region", REGION),
        ("another Region", "eu-west-1"),
        ("a Region whose name is longer", "ap-southeast-4"),
    ] {
        let name = format!("served-host-{region}");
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
        let authority = served_git_authority(&engine);
        assert_eq!(
            string_at(&created, "/repositoryMetadata/Arn"),
            format!(
                "arn:aws:codecommit:{region}:{}:{name}",
                engine::emulator_account_id()
            ),
            "case {label:?}: the repository's ARN carries its Region"
        );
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
            let host = announced_host(&case, payload, http, ssh, &authority, &name);
            assert_eq!(
                host, authority,
                "case {case:?}: both members name the address this emulator serves the \
                 transport at, whatever Region the repository is in, got {host:?}"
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
async fn both_members_name_the_endpoint_the_read_reached_when_this_process_holds_none_open() {
    let (router, engine) = emulator_with_engine();
    // This store was never written through `CreateRepository`, so this process holds no
    // git address of its own open (`crate::state::git_endpoint`): the announcement is
    // then the endpoint the READ reached this emulator at, which is where the client
    // handed the URL is already talking.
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
    // brackets hold colons of their own), and no endpoint at all — a request that
    // reached no address, which is answered CodeCommit's published git host.
    let endpoints: [(&str, Option<&str>, String); 5] = [
        (
            "the endpoint the harness addresses",
            Some(ENDPOINT_AUTHORITY),
            ENDPOINT_AUTHORITY.to_string(),
        ),
        (
            "a container endpoint with a port",
            Some("emulator.internal:8080"),
            "emulator.internal:8080".to_string(),
        ),
        (
            "a loopback endpoint with a port",
            Some("127.0.0.1:9297"),
            "127.0.0.1:9297".to_string(),
        ),
        (
            "an IPv6 endpoint with a port",
            Some("[::1]:9297"),
            "[::1]:9297".to_string(),
        ),
        // Only an in-process caller sends no Host at all.
        (
            "no endpoint at all",
            None,
            format!("git-codecommit.{REGION}.amazonaws.com"),
        ),
    ];

    for (label, host, expected_authority) in endpoints {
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
            let announced =
                announced_host(&case, payload, http, ssh, &expected_authority, repository);
            assert_eq!(
                announced, expected_authority,
                "case {case:?}: the announced host is the endpoint the read reached, got \
                 {announced:?}"
            );
        }
    }
}
