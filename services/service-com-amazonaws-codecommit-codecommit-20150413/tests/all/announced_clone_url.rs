// SPDX-License-Identifier: CC0-1.0

//! WHAT `RepositoryMetadata.cloneUrlHttp` announces, and what a git client handed
//! that value can do with it.
//!
//! The rule under test: a clone URL this service publishes is the form CodeCommit
//! publishes it in — the scheme the member documents ("The URL to use for cloning the
//! repository over HTTPS", `smithy_query(query="shape",shape="RepositoryMetadata")`),
//! the git host of the repository's Region, and the repository under `/v1/repos/` —
//! rendered from the repository's Region and name and from nothing else. That form is
//! what carries the repository's Region to a client, which is what the credential
//! tooling documented for this transport reads out of the URL to sign for, and it is
//! the same value off this machine as on it.
//!
//! So this suite asserts the announcement in two directions:
//!
//! 1. every face that reports a `RepositoryMetadata` announces that one form, over a
//!    table of repository names spanning the model's own `RepositoryName` bounds, before
//!    and after a rename;
//! 2. the announced URL is SERVED: a git request addressed by the announced host at the
//!    announced path — which this emulator claims by path for exactly that host's label,
//!    as it serves every AWS host a client points at it — is answered by the transport,
//!    and it CHECKS the credential presented: the pair the account issued is served,
//!    that user name with a password it never minted and a user name it holds no
//!    credential for are refused, and a request presenting none is challenged.
//!
//! The address this MACHINE holds open for the same transport
//! (`crate::state::git_endpoint`) is asserted to answer the announced path too, dialled
//! as a socket (`crate::git_transport::dialled`), so the announcement and the open port
//! are one transport rather than two.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::git_transport::{dialled, DialledRequest};
use crate::repository_lifecycle::{
    emulator, emulator_with_engine, ok, published_clone_url, served_git_authority, string_at,
    REGION,
};

/// The two git services a client asks the announced address for: a fetch or clone,
/// and a push.
const GIT_SERVICES: [&str; 2] = ["git-upload-pack", "git-receive-pack"];

/// The challenge a `401` of this transport carries, which is what makes a git client
/// ask its credential helper for credentials and send the request again.
const BASIC_CHALLENGE: &str = "Basic realm=\"\"";

/// The announced clone URL of `repository`, asserted to be the published form, read for
/// its `(host, path)`.
fn announced_parts(label: &str, announced: &str, repository: &str) -> (String, String) {
    assert_eq!(
        announced,
        published_clone_url("https", REGION, repository),
        "case {label:?}: expected the published URL for cloning over HTTPS, got {announced:?}"
    );
    let (host, path) = announced
        .strip_prefix("https://")
        .and_then(|rest| rest.split_once('/'))
        .unwrap_or_else(|| panic!("case {label:?}: {announced:?} names no host and path"));
    (host.to_string(), format!("/{path}"))
}

#[tokio::test]
async fn every_face_announces_the_published_clone_url_of_the_repository() {
    let router = emulator();

    // The rows span what the announced value varies with: the repository name's length
    // and the characters `RepositoryName` admits — `[\w\.-]{1,100}`, read from the
    // model's own constraint (`smithy_query(query="shape",shape="RepositoryName")`) —
    // including both of its published bounds.
    let names: [(&str, String); 4] = [
        ("a one-character name", "r".to_string()),
        ("a plain name", "announced-scheme-repo".to_string()),
        (
            "every punctuation the name pattern admits",
            "Announced_scheme.repo-v2".to_string(),
        ),
        ("a name at the 100-character maximum", "n".repeat(100)),
    ];

    for (label, name) in &names {
        let created = ok(
            &router,
            "CreateRepository",
            &json!({ "repositoryName": name }),
        )
        .await;
        let announced = string_at(&created, "/repositoryMetadata/cloneUrlHttp");
        announced_parts(label, &announced, name);

        // Every face that reports a RepositoryMetadata reports the one announcement:
        // the value is rendered on every read, not stored per face.
        let read = ok(&router, "GetRepository", &json!({ "repositoryName": name })).await;
        let batch = ok(
            &router,
            "BatchGetRepositories",
            &json!({ "repositoryNames": [name] }),
        )
        .await;
        for (face, reported) in [
            (
                "GetRepository",
                string_at(&read, "/repositoryMetadata/cloneUrlHttp"),
            ),
            (
                "BatchGetRepositories",
                string_at(&batch, "/repositories/0/cloneUrlHttp"),
            ),
        ] {
            assert_eq!(
                reported, announced,
                "case {label:?}: expected {face} to announce {announced:?}, got {reported:?}"
            );
        }
    }

    // A rename is announced the same way, under the new name: the URL is rendered on
    // every read.
    let renamed = "announced-scheme-repo-renamed";
    ok(
        &router,
        "UpdateRepositoryName",
        &json!({ "oldName": "announced-scheme-repo", "newName": renamed }),
    )
    .await;
    let read = ok(
        &router,
        "GetRepository",
        &json!({ "repositoryName": renamed }),
    )
    .await;
    let announced = string_at(&read, "/repositoryMetadata/cloneUrlHttp");
    announced_parts("a renamed repository", &announced, renamed);
}

/// Send a git request to the announced URL exactly as a git client handed that URL
/// does: no SigV4 credential and no `X-Amz-Target`, the `Host` of the URL it was
/// given, and whatever git credentials it holds as HTTP Basic ones.
///
/// A client reaches this emulator by pointing the host it was handed at it, so the
/// request carries that host and the request target the announcement named.
async fn requested_at_the_announced_url(
    router: &MultiServiceRouter,
    host: &str,
    target: &str,
    authorization: Option<&str>,
) -> (u16, Option<String>, Vec<u8>) {
    let mut request = http::Request::builder()
        .method("GET")
        .uri(format!("https://{host}{target}"))
        .header("host", host)
        .header("user-agent", "git/2.43.0")
        .header("accept", "*/*");
    if let Some(authorization) = authorization {
        request = request.header("authorization", authorization);
    }
    let response = router
        .dispatch(
            request
                .body(bytes::Bytes::new())
                .expect("a well-formed request"),
        )
        .await;
    let challenge = response
        .headers()
        .get("www-authenticate")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    (
        response.status().as_u16(),
        challenge,
        response.body().to_vec(),
    )
}

#[tokio::test]
async fn the_announced_url_serves_the_transport_and_checks_the_credential_presented() {
    let (router, engine) = emulator_with_engine();
    let repository = "announced-scheme-dialled";
    let created = ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    let announced = string_at(&created, "/repositoryMetadata/cloneUrlHttp");
    let (host, path) = announced_parts("the announced URL", &announced, repository);

    // The rows span what the answer to a request on the announced URL varies with:
    // the git credentials the account ISSUED and whose password it keeps the verifier
    // of, the same user name with a password it never minted, a user name it holds no
    // credential for, and no credential at all. The announced value is an address only
    // if it both serves the transport and decides these apart, which is what a client
    // handed it and nothing else needs of it.
    let issued_pair = crate::wire::git_basic_credentials(
        &crate::wire::git_service_user_name(),
        crate::wire::GIT_SERVICE_PASSWORD,
    );
    let wrong_password = crate::wire::git_basic_credentials(
        &crate::wire::git_service_user_name(),
        &format!("{}x", crate::wire::GIT_SERVICE_PASSWORD),
    );
    let never_issued = crate::wire::git_basic_credentials(
        &format!("Nobody-at-{}", engine::emulator_account_id()),
        crate::wire::GIT_SERVICE_PASSWORD,
    );

    let rows: [(&str, Option<String>, u16); 4] = [
        ("the pair the account issued", Some(issued_pair.clone()), 200),
        (
            "that user name with a password the account never minted",
            Some(wrong_password),
            403,
        ),
        (
            "a user name the account holds no credential for",
            Some(never_issued),
            403,
        ),
        ("no credential at all", None, 401),
    ];

    for (case, authorization, expected) in rows {
        for service in GIT_SERVICES {
            let label = format!("{case} asking for {service}");
            // Addressed AS ANNOUNCED: the host the announcement named and the path it
            // named, with nothing in between to rewrite either.
            let (status, challenge, body) = requested_at_the_announced_url(
                &router,
                &host,
                &format!("{path}/info/refs?service={service}"),
                authorization.as_deref(),
            )
            .await;
            assert_eq!(
                status, expected,
                "case {label:?}: expected HTTP {expected} from the announced URL, got {status} \
                 with {:?}",
                String::from_utf8_lossy(&body)
            );
            let served = String::from_utf8_lossy(&body).to_string();
            if expected == 200 {
                assert!(
                    served.contains(&format!("# service={service}")),
                    "case {label:?}: expected the {service} advertisement, got {served:?}"
                );
            } else {
                assert!(
                    !served.contains("# service="),
                    "case {label:?}: expected nothing of the advertisement, got {served:?}"
                );
            }
            // Only the request that presented NOTHING is asked for credentials: a
            // credential the account never issued is not something a client would
            // present differently.
            let expected_challenge = (expected == 401).then_some(BASIC_CHALLENGE.to_string());
            assert_eq!(
                challenge, expected_challenge,
                "case {label:?}: expected the challenge {expected_challenge:?}, got \
                 {challenge:?}"
            );
        }
    }

    // The address this MACHINE holds open for the same transport answers the announced
    // PATH too, dialled as a socket and speaking TLS on it: the announcement and the
    // open port are one transport, so a client on this machine reaches the repository
    // the announcement named.
    let authority = served_git_authority(&engine);
    let answer = dialled(
        "the address this machine holds open",
        &authority,
        true,
        DialledRequest::advertisement(repository, "git-upload-pack", Some(issued_pair)),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case \"the address this machine holds open\": expected the git transport to answer \
         at {authority:?}, got {} with {:?}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    assert!(
        String::from_utf8_lossy(&answer.body).contains("# service=git-upload-pack"),
        "case \"the address this machine holds open\": expected the fetch advertisement, got \
         {:?}",
        String::from_utf8_lossy(&answer.body)
    );
}
