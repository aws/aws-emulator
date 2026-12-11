// SPDX-License-Identifier: CC0-1.0

//! Where the CAPTCHA application integration is PUBLISHED, and that the integration is
//! SERVED there — end to end over the wire.
//!
//! `ListAPIKeysResponse$ApplicationIntegrationURL` is "the CAPTCHA application integration
//! URL, for use in your JavaScript implementation" and
//! `GetWebACLResponse$ApplicationIntegrationURL` "the URL to use in SDK integrations"
//! (`smithy_query(query="doc",shape="ListAPIKeysResponse",member="ApplicationIntegrationURL")`):
//! an address a client LOADS the integration from — a script element in a page, a build step
//! that fetches it, a host allow-list entry something then loads from.
//!
//! The RULE asserted here: such a URL is published on an address THIS emulator answers on —
//! the emulator's own endpoint the call reached, over the scheme that address is dialled over
//! — carrying the PATH WAF publishes the integration under, `/<integration id>/`: the
//! account's integration id as the single path segment with its trailing `/`, which is what a
//! client splits the id off and appends an entry point to. The authority AWS publishes the
//! integration at (`<id>.<region>.captcha-sdk.awswaf.com`) is NOT published here, because
//! nothing in this emulator resolves or answers on that name. And the integration is SERVED
//! at the path that URL names: a client that follows the URL exactly as published loads the
//! integration script, so does one that fetches the same path at another address this
//! emulator answers on, and so does one that appends either entry point WAF's client
//! application integration documents. Both halves are asserted on every row, because an
//! address that answers nothing publishes no integration however well-formed the URL is.
//!
//! The rows span what the rule generalises over — what one answer can be composed from, and
//! what must not change it: a client that dialled a host naming a service, one that dialled
//! the emulator's own endpoint, one that dialled another address of this emulator, the address
//! and scheme a forwarding front end states the client dialled, an emulator served at a NAMED
//! host rather than an address literal, an emulator served on no port at all, and a call
//! signed for another Region, which must move nothing. Each row then LOADS the integration
//! from the URL the answer published, and the entry points it serves are a table of their own.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::web_acl_lifecycle::visibility;

/// How many lowercase hex characters the account's integration id carries — the width the
/// recorded `ApplicationIntegrationURL` publishes it at, spelled out here independently of
/// the service's own constant.
const INTEGRATION_ID_LENGTH: usize = 12;

/// The domain AWS publishes every CAPTCHA integration host under — a name nothing in this
/// emulator resolves or answers on, so no address this emulator publishes may carry it.
const CAPTCHA_SDK_DOMAIN: &str = "captcha-sdk.awswaf.com";

/// The Region most calls of this suite are signed for.
const TEST_REGION: &str = "us-west-2";

/// The base address the emulator of most rows is served at.
const SERVED_BASE: &str = "https://127.0.0.1:38081";

/// The authority that base names.
const SERVED_AUTHORITY: &str = "127.0.0.1:38081";

/// The header a forwarding front end states the host a client dialled it at in.
const FORWARDED_HOST: &str = "x-forwarded-host";

/// The header it states the scheme in.
const FORWARDED_PROTO: &str = "x-forwarded-proto";

/// What one fetch of a published address answered.
#[derive(Debug)]
struct Fetched {
    status: u16,
    content_type: Option<String>,
    content_length: Option<String>,
    body: String,
}

/// One emulator with the wafv2 service mounted, served at a base address this suite names.
///
/// A harness of this suite's own rather than the shared one, because what is asserted here is
/// the ADDRESSING: each row chooses the host the client dialled, the headers a front end in
/// front of the emulator added, the Region the call is signed for, and the URL it then
/// fetches.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    /// One emulator served at `base`.
    fn served_at(base: &str) -> Self {
        let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // This suite exercises addressing, not SigV4: the `Authorization` header below is
        // present so the request ROUTES and names a Region, and is never verified.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_wafv2_awswaf_20190729::EmulatedService::new(engine),
        );
        router.set_url_base(
            ::smithy_server_runtime::EndpointUrl::parse(base).expect("a bare https base URL"),
        );
        Self { router }
    }

    /// One awsJson1_1 call to wafv2 signed for `region`, as a client that dialled `host` makes
    /// it, carrying the `forwarded` headers a front end in front of this emulator would have
    /// added. It must answer 200.
    async fn call(
        &self,
        region: &str,
        operation: &str,
        body: Value,
        host: &str,
        forwarded: &[(&str, &str)],
    ) -> Value {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLEWAFV2/20260101/{region}/wafv2/\
             aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
        );
        let mut builder = ::http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}/"))
            .header("host", host)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AWSWAF_20190729.{operation}"))
            .header("authorization", authorization);
        for (name, value) in forwarded {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(::bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = String::from_utf8_lossy(response.body()).into_owned();
        assert_eq!(
            status, 200,
            "{operation} must succeed, got status {status} and body {payload}"
        );
        serde_json::from_str(&payload).expect("a JSON response body")
    }

    /// A fetch of `url`, as the client that was handed it makes one: the URL dialled exactly
    /// as published, with the authority it names as the `Host`.
    async fn fetch(&self, method: &str, url: &str) -> Fetched {
        let authority = authority_of(url);
        let request = ::http::Request::builder()
            .method(method)
            .uri(url)
            .header("host", authority)
            .body(::bytes::Bytes::new())
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
        };
        Fetched {
            status: response.status().as_u16(),
            content_type: header("content-type"),
            content_length: header("content-length"),
            body: String::from_utf8_lossy(response.body()).into_owned(),
        }
    }
}

/// The authority a URL names: what follows its `scheme://`, up to the path.
pub(crate) fn authority_of(url: &str) -> &str {
    let after_scheme = url
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or_else(|| panic!("a published URL carries a scheme, got {url:?}"));
    after_scheme.split('/').next().unwrap_or(after_scheme)
}

/// The `ApplicationIntegrationURL` a `ListAPIKeys` answer published, for a client that
/// dialled `host` behind `forwarded` and signed for `region`.
async fn published_url(
    emulator: &Emulator,
    region: &str,
    host: &str,
    forwarded: &[(&str, &str)],
) -> String {
    let listed = emulator
        .call(
            region,
            "ListAPIKeys",
            json!({ "Scope": "REGIONAL" }),
            host,
            forwarded,
        )
        .await;
    listed["ApplicationIntegrationURL"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("the listing must report an ApplicationIntegrationURL, got {listed}")
        })
        .to_string()
}

/// The integration id `url` carries, asserting the whole published form for a call answered at
/// `expected_base` (`scheme://host[:port]`, no path): that base exactly, followed by the
/// account's integration id as the single path segment with its trailing `/` — and no part of
/// the value under a name this emulator does not answer on.
///
/// Shared with the sibling suites that read the same member, so one reading of the published
/// form covers every operation that reports it.
pub(crate) fn asserted_published_form(url: &str, expected_base: &str, case: &str) -> String {
    let path = url.strip_prefix(expected_base).unwrap_or_else(|| {
        panic!(
            "case {case:?}: the URL must be published on the address this emulator answers \
             on, {expected_base:?}, got {url:?}"
        )
    });
    assert!(
        !url.contains(CAPTCHA_SDK_DOMAIN),
        "case {case:?}: nothing resolves or answers on {CAPTCHA_SDK_DOMAIN} here, so no \
         published address may carry it, got {url:?}"
    );
    let id = path
        .strip_prefix('/')
        .and_then(|segment| segment.strip_suffix('/'))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the path must be the integration id and a trailing slash, got \
                 {path:?} in {url:?}"
            )
        });
    assert!(
        id.chars().count() == INTEGRATION_ID_LENGTH
            && id.chars().all(|digit| matches!(digit, '0'..='9' | 'a'..='f')),
        "case {case:?}: the path segment must be the {INTEGRATION_ID_LENGTH}-character \
         lowercase hex integration id, got {id:?} in {url:?}"
    );
    id.to_string()
}

/// Load the integration from the URL `url` an answer published, asserting that the address
/// serves it: the client script at the URL itself — which is the address a page loads the
/// integration from — and at each entry point WAF's client application integration is loaded
/// by. Every fetch dials the URL exactly as published, so what is asserted is that a client
/// holding it loads the integration.
async fn asserted_integration_is_served(emulator: &Emulator, url: &str, case: &str) {
    for address in [
        url.to_string(),
        format!("{url}jsapi.js"),
        format!("{url}challenge.js"),
    ] {
        let script = emulator.fetch("GET", &address).await;
        assert_eq!(
            script.status, 200,
            "case {case:?}: {address:?} must serve the integration script, got {script:?}"
        );
        assert_eq!(
            script.content_type.as_deref(),
            Some("text/javascript"),
            "case {case:?}: {address:?} must be served as a script, got {script:?}"
        );
        assert!(
            script.body.contains("AwsWafIntegration"),
            "case {case:?}: {address:?} must serve the client integration, got {script:?}"
        );
    }
}

/// The same integration, fetched at an authority of this emulator's own rather than at the
/// published host: the path the URL names, at `authority`.
///
/// A client that resolves nothing but this emulator's endpoint has that address already, so
/// the integration the published URL names has to be loadable there too.
async fn asserted_integration_is_served_at(
    emulator: &Emulator,
    authority: &str,
    url: &str,
    case: &str,
) {
    let path = url
        .split_once("://")
        .and_then(|(_scheme, rest)| rest.split_once('/'))
        .map(|(_authority, path)| path.to_string())
        .unwrap_or_else(|| panic!("case {case:?}: the published URL must carry a path, got {url:?}"));
    let address = format!("https://{authority}/{path}jsapi.js");
    let script = emulator.fetch("GET", &address).await;
    assert!(
        script.status == 200 && script.body.contains("AwsWafIntegration"),
        "case {case:?}: {address:?} must serve the integration at this emulator's own \
         address, got {script:?}"
    );
}

/// One row: what it is, the base the emulator is served at, the Region the call is signed
/// for, the host the client dialled, the headers a front end added, and the base the
/// published URL must then be composed on.
type AddressRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static str,
);

/// RULE: the integration URL an answer publishes is composed on an address this emulator
/// answers on — the emulator's own endpoint the call reached, over the scheme that address is
/// dialled over — carrying the account's integration id as the single path segment, and the
/// integration is served at that path, both at the published address and at the emulator's
/// own.
#[tokio::test]
async fn the_published_integration_url_is_served_at_the_path_it_names() {
    let rows: &[AddressRow] = &[
        (
            "a client that dialled a host naming a service",
            SERVED_BASE,
            TEST_REGION,
            "wafv2.example.com",
            &[],
            SERVED_BASE,
        ),
        (
            "a client that dialled this emulator's own endpoint",
            SERVED_BASE,
            TEST_REGION,
            SERVED_AUTHORITY,
            &[],
            SERVED_BASE,
        ),
        (
            "a client that dialled another address of this emulator",
            SERVED_BASE,
            TEST_REGION,
            "127.0.0.1:9443",
            &[],
            "https://127.0.0.1:9443",
        ),
        (
            "the address a front end states the client dialled",
            SERVED_BASE,
            TEST_REGION,
            "wafv2.example.com",
            &[(FORWARDED_HOST, "10.0.0.5:8443")],
            "https://10.0.0.5:8443",
        ),
        (
            "the scheme a front end states the client dialled over",
            SERVED_BASE,
            TEST_REGION,
            "wafv2.example.com",
            &[(FORWARDED_HOST, "10.0.0.5"), (FORWARDED_PROTO, "http")],
            "http://10.0.0.5",
        ),
        (
            "an emulator served at a named host rather than an address literal",
            "https://wafv2-integration.invalid",
            TEST_REGION,
            "wafv2.example.com",
            &[],
            "https://wafv2-integration.invalid",
        ),
        (
            "an emulator served on no port at all",
            ::smithy_server_runtime::UNSERVED_URL_BASE,
            TEST_REGION,
            "wafv2.example.com",
            &[],
            ::smithy_server_runtime::UNSERVED_URL_BASE,
        ),
        (
            "a call signed for another Region",
            SERVED_BASE,
            "eu-central-1",
            "wafv2.example.com",
            &[],
            SERVED_BASE,
        ),
    ];
    for (case, base, region, host, forwarded, expected_base) in rows {
        let emulator = Emulator::served_at(base);
        let url = published_url(&emulator, region, host, forwarded).await;
        let id = asserted_published_form(&url, expected_base, case);
        asserted_integration_is_served(&emulator, &url, case).await;
        asserted_integration_is_served_at(&emulator, authority_of(base), &url, case).await;

        // The integration is the ACCOUNT's, so the same id whatever address it is published
        // on: what the address the call arrived at changes is where the integration is
        // reached, not which integration it is, and the Region the call was signed for
        // changes neither.
        let again = published_url(&emulator, TEST_REGION, "wafv2.example.com", &[]).await;
        let also = asserted_published_form(&again, base, case);
        assert_eq!(
            also, id,
            "case {case:?}: the integration id is the account's, got {also:?} against {id:?}"
        );
    }
}

/// RULE: the integration serves the entry points a page loads it by, and nothing else under
/// its address.
///
/// The rows span what the reading generalises over: the integration URL itself, the index
/// spelled out, each documented entry point, a script name the integration does not publish,
/// a path nested below it, and an address under an integration id that is not this account's.
#[tokio::test]
async fn the_integration_serves_the_entry_points_a_page_loads_it_by() {
    let emulator = Emulator::served_at(SERVED_BASE);
    let url = published_url(&emulator, TEST_REGION, "wafv2.example.com", &[]).await;
    let id = asserted_published_form(&url, SERVED_BASE, "the URL");
    let elsewhere = format!(
        "https://{SERVED_AUTHORITY}/{}/jsapi.js",
        "0".repeat(INTEGRATION_ID_LENGTH)
    );

    // (case, the address fetched, whether the integration serves it)
    let rows: &[(&str, String, bool)] = &[
        ("the integration URL itself", url.clone(), true),
        ("the index naming the entry points", format!("{url}index.html"), true),
        ("the CAPTCHA JavaScript API", format!("{url}jsapi.js"), true),
        (
            "the challenge JavaScript API",
            format!("{url}challenge.js"),
            true,
        ),
        (
            "an entry point the integration does not publish",
            format!("{url}sdk.js"),
            false,
        ),
        (
            "a path nested below the integration",
            format!("{url}nested/jsapi.js"),
            false,
        ),
        (
            "an integration id that is not this account's",
            elsewhere,
            false,
        ),
    ];
    for (case, address, served) in rows {
        let answered = emulator.fetch("GET", address).await;
        assert_eq!(
            answered.status == 200,
            *served,
            "case {case:?}: fetching {address:?} must {} be served, got {answered:?}",
            if *served { "" } else { "not" }
        );
    }

    // A `HEAD` asks only what is there: the same answer without the body, still reporting
    // the document's own size.
    let script_url = format!("{url}jsapi.js");
    let fetched = emulator.fetch("GET", &script_url).await;
    let head = emulator.fetch("HEAD", &script_url).await;
    assert_eq!(
        (
            head.status,
            head.content_length.as_deref(),
            head.body.as_str()
        ),
        (200, fetched.content_length.as_deref(), ""),
        "case \"a HEAD of an entry point\": expected the GET's own status and length with no \
         body, got {head:?} against {fetched:?}"
    );

    // The integration is a document a client READS: a write to its address is not served as
    // one, and the integration is unchanged afterwards.
    let written = emulator.fetch("PUT", &script_url).await;
    assert_ne!(
        written.status, 200,
        "case \"a write to the integration's address\": expected it not to be served, got \
         {written:?}"
    );
    let after = published_url(&emulator, TEST_REGION, "wafv2.example.com", &[]).await;
    assert_eq!(
        asserted_published_form(&after, SERVED_BASE, "after a write"),
        id,
        "case \"after a write\": the account's integration must be unchanged, got {after:?}"
    );
}

/// RULE, on the other operation that reports the member: the URL `GetWebACL` publishes for a
/// web ACL that integrates with its application is the same account integration, published
/// over the address the read was answered at and served there.
#[tokio::test]
async fn a_web_acl_read_publishes_the_same_served_integration() {
    let case = "a web ACL that has WAF inject the challenge SDK";
    let emulator = Emulator::served_at(SERVED_BASE);
    let name = "served-integration-acl";
    let host = SERVED_AUTHORITY;
    let created = emulator
        .call(
            TEST_REGION,
            "CreateWebACL",
            json!({
                "Name": name,
                "Scope": "REGIONAL",
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility(name),
                "Rules": [],
                "AssociationConfig": {
                    "ChallengeJavascriptSdkInjection": { "API_GATEWAY": {} },
                },
            }),
            host,
            &[],
        )
        .await;
    let id = created["Summary"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create must answer an Id, got {created}"))
        .to_string();

    let read = emulator
        .call(
            TEST_REGION,
            "GetWebACL",
            json!({ "Name": name, "Scope": "REGIONAL", "Id": id }),
            host,
            &[],
        )
        .await;
    let url = read["ApplicationIntegrationURL"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the read must report an URL, got {read}"));
    asserted_published_form(url, SERVED_BASE, case);
    asserted_integration_is_served(&emulator, url, case).await;

    let listed = published_url(&emulator, TEST_REGION, host, &[]).await;
    assert_eq!(
        listed, url,
        "case {case:?}: both operations publish the account's one integration URL, got \
         {listed:?} against {url:?}"
    );
}
