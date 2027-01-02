// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the `Url` a Studio SPACE publishes — the value `DescribeSpace`
//! answers, which the member's own documentation has the caller FEDERATE into by appending a
//! parameter to it.
//!
//! RULE: an address this service publishes for a caller to reach by APPENDING a query
//! parameter to it is published with a query string already present, carrying the resource's
//! own half of the address, and this emulator serves that address with the appended parameter
//! on it. `DescribeSpaceResponse.Url`'s doc states exactly that use — "users can navigate to
//! the URL after appending the respective redirect parameter for the application type", listed
//! as `&redirect=JupyterServer`, `&redirect=JupyterLab` and `&redirect=CodeEditor`
//! (`smithy_query(query="doc", shape="DescribeSpaceResponse", member="Url")`) — and a
//! parameter appended to an address carrying no query at all is swallowed by that address's
//! last path segment instead of being read as a parameter, so the space is named in the query.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, on the shared `Emulator`
//! harness in `inference_deployment_lifecycle`, and every published address is fetched the way
//! a browser fetches it (`Emulator::fetch`).
//!
//! The cases are a TABLE over what the rule generalises: the `SpaceName` shape the address
//! carries (one character, a hyphenated name, the longest name the model admits) and each
//! application type the member's doc lists a redirect parameter for.

use std::time::Instant;

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{str_field, Emulator};
use crate::studio_domain_resolved_settings::{sign_in, signed_in_fetch};
use crate::studio_user_profiles::{
    minimal_domain_with_auth, wait_for_domain_in_service, POLL_INTERVAL, SETTLE_DEADLINE,
};

/// The Region every case below signs for.
const REGION: &str = "us-east-1";

/// The status a space reports once its provisioning is finished
/// (`smithy_query(query="shape", shape="SpaceStatus")`).
const IN_SERVICE: &str = "InService";

/// One row of the table: the space the address names, and the application type a holder of
/// that address federates into by appending its redirect parameter.
struct Row {
    case: &'static str,
    space_name: String,
    /// The value of the `redirect` parameter, as the member's doc lists it for that
    /// application type.
    redirect: &'static str,
}

/// The rows, differing along the `SpaceName` shape the published address carries and the
/// application type appended to it.
///
/// The redirect values are the three the member's doc names — Studio Classic
/// (`JupyterServer`), JupyterLab and Code Editor (`CodeEditor`) — and the longest name is the
/// 63 characters `SpaceName`'s modelled length admits inside its pattern
/// `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a one-character space name, federating into Studio Classic",
            space_name: "s".to_string(),
            redirect: "JupyterServer",
        },
        Row {
            case: "a hyphenated space name, federating into JupyterLab",
            space_name: "team-space".to_string(),
            redirect: "JupyterLab",
        },
        Row {
            case: "the longest space name the model admits, federating into Code Editor",
            space_name: format!("s{}", "a".repeat(62)),
            redirect: "CodeEditor",
        },
    ]
}

/// The path every Studio address of a domain carries: the ROOT of the host that domain's
/// Studio is published on, since the domain is named by the HOST and not by a path
/// (`crate::studio_published_address`, which owns that rule).
const STUDIO_PATH: &str = "/";

/// The path of the published address `url`, i.e. what stands between its authority and its
/// query.
fn path_of(url: &str) -> String {
    let after_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    let path_and_query = after_scheme
        .split_once('/')
        .map_or(String::new(), |(_authority, rest)| format!("/{rest}"));
    path_and_query
        .split_once('?')
        .map_or(path_and_query.clone(), |(path, _query)| path.to_string())
}

/// The query parameters of `url`, in the order it carries them, each name paired with its
/// value — the view a client that READS the address has of it.
fn query_of(url: &str) -> Vec<(String, String)> {
    url.split_once('?')
        .map(|(_address, query)| {
            query
                .split('&')
                .filter(|pair| !pair.is_empty())
                .map(|pair| match pair.split_once('=') {
                    Some((name, value)) => (name.to_string(), value.to_string()),
                    None => (pair.to_string(), String::new()),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Poll `DescribeSpace` until the space reaches `InService`, which is the clock's to
/// materialise, and answer that read.
async fn wait_for_space_in_service(emulator: &Emulator, case: &str, request: &Value) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = emulator.ok("DescribeSpace", request).await;
        if str_field(&described, "Status") == IN_SERVICE {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the space to reach {IN_SERVICE}, last read {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: `DescribeSpace` publishes the space's `Url` as its domain's own Studio address with
/// the space named in the QUERY, so appending the documented redirect parameter
/// to that value leaves the address's path untouched and adds a parameter a reader of the
/// address sees — and this emulator serves the address with that parameter appended, as the
/// space's landing.
#[tokio::test]
async fn a_spaces_url_carries_a_query_the_documented_redirect_parameter_appends_to() {
    let emulator = Emulator::new();

    let (status, created) = emulator
        .call_in(
            REGION,
            "CreateDomain",
            &minimal_domain_with_auth("federation", "IAM"),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: expected HTTP 200 from CreateDomain, got {status} {created}"
    );
    let domain_id = str_field(&created, "DomainId");
    // A domain admits members only once its own provisioning has settled, which is the
    // clock's: wait for the CONDITION rather than for a span.
    wait_for_domain_in_service(&emulator, REGION, &domain_id).await;
    // The address a space's own is published under: read back through the implemented reader
    // rather than taken from the create, so the round trip is what the case compares against.
    let described_domain = emulator
        .ok("DescribeDomain", &json!({ "DomainId": domain_id }))
        .await;
    let domain_url = str_field(&described_domain, "Url");
    // A space is reached through its domain, so the domain's own sign-in is what reaches the
    // addresses under it.
    let grant = sign_in(&emulator, REGION, &domain_id).await;

    let mut published: Vec<String> = Vec::new();
    for row in rows() {
        let case = row.case;
        let name = row.space_name.as_str();
        let request = json!({ "DomainId": domain_id, "SpaceName": name });
        let (status, answered) = emulator.call_in(REGION, "CreateSpace", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateSpace, got {status} {answered}"
        );

        let described = emulator.ok("DescribeSpace", &request).await;
        let url = str_field(&described, "Url");
        let expected = format!("{domain_url}?spaceName={name}");
        assert_eq!(
            url, expected,
            "case {case:?}: expected the Url {expected:?}, got {url:?}"
        );
        // The space's half of the address is its NAME in the query, not a path segment: the
        // path stays the root of the domain's own Studio host.
        let expected_path = STUDIO_PATH.to_string();
        assert_eq!(
            path_of(&url),
            expected_path,
            "case {case:?}: expected the root of the domain's Studio host {expected_path:?} in \
             {url:?}, got {:?}",
            path_of(&url)
        );
        assert_eq!(
            query_of(&url),
            vec![("spaceName".to_string(), name.to_string())],
            "case {case:?}: expected the space named in the query of {url:?}, got {:?}",
            query_of(&url)
        );

        // What the member's doc has a caller DO with this value: append the redirect
        // parameter of the application type to be federated.
        let appended = format!("{url}&redirect={}", row.redirect);
        assert_eq!(
            path_of(&appended),
            expected_path,
            "case {case:?}: appending the redirect parameter must leave the path {expected_path:?} \
             untouched, got {:?} in {appended:?}",
            path_of(&appended)
        );
        assert_eq!(
            query_of(&appended),
            vec![
                ("spaceName".to_string(), name.to_string()),
                ("redirect".to_string(), row.redirect.to_string()),
            ],
            "case {case:?}: the appended parameter must be read as a parameter beside the \
             space's own, got {:?} in {appended:?}",
            query_of(&appended)
        );

        // A second read reports the same address: the value is composed from the space's name
        // and the endpoint the request reached, so it is stable across reads.
        let read_again = emulator.ok("DescribeSpace", &request).await;
        assert_eq!(
            str_field(&read_again, "Url"),
            url,
            "case {case:?}: the Url must be stable across reads, got {read_again}"
        );

        // Wait for the CONDITION the fetch below needs: the space's own move into service,
        // before which the landing serves nothing.
        wait_for_space_in_service(&emulator, case, &request).await;
        let (status, body) = signed_in_fetch(&emulator, &appended, &grant).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a signed-in fetch of {appended:?} must open the space's landing, \
             got {status} {body:?}"
        );
        let landing: Value = serde_json::from_str(&body).unwrap_or_else(|error| {
            panic!("case {case:?}: the landing must be JSON, got {body:?}: {error}")
        });
        for (member, expected) in [
            ("DomainId", domain_id.as_str()),
            ("SpaceName", name),
            ("SpaceStatus", IN_SERVICE),
        ] {
            assert_eq!(
                landing.get(member).and_then(Value::as_str),
                Some(expected),
                "case {case:?}: the landing reports the space's own {member}, got {landing}"
            );
        }
        published.push(url);
    }

    // One address per space: the query names which space of the domain the holder federates
    // into, so no two spaces of a domain publish the same address.
    for (index, url) in published.iter().enumerate() {
        assert!(
            published.iter().skip(index + 1).all(|other| other != url),
            "every space of a domain publishes its own address, got {url:?} twice in \
             {published:?}"
        );
        // `String1024`'s modelled length, which the member targets.
        assert!(
            url.len() <= 1024,
            "a published Url must stay inside len 0..1024, got {} bytes in {url:?}",
            url.len()
        );
    }
}
