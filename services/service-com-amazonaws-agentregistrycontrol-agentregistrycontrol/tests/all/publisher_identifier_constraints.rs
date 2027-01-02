// SPDX-License-Identifier: CC0-1.0

//! The constraints the model declares for the PUBLISHER IDENTIFIER a request names, driven
//! over HTTP through this service's own router so every assertion goes through routing,
//! deserialization, the handler and serialization.
//!
//! The rules under test:
//!
//! * a value outside what the model declares for the member of `Identifier` the request sets —
//!   `DomainName`'s `@length(1, 253)` and its `@pattern`, which requires at least two labels
//!   (`smithy_query(query="shape", shape="Identifier")`) — is refused with the modelled
//!   `ValidationException` (HTTP 400), in the constraint envelope this service states every
//!   such refusal in, and nothing is created for it; and
//! * a value the model admits mints a publisher whose ARN ends in the id that publisher was
//!   minted with — 16 lowercase hexadecimal characters — and that ARN is the one every read of
//!   the publisher reports, the item read and the replay of the create included, each of which
//!   echoes the stored identity rather than drawing a new one.
//!
//! The framework's own validating walk applies NEITHER constraint: the member sits inside a
//! union, whose generated member schema carries no constraint traits, so these rules are only
//! observable over the wire.
//!
//! Each test asserts over a TABLE of inputs whose rows differ along what the rule generalises
//! over — how many labels the domain has, what each label holds, and the value's length — so a
//! rule holds for a class of requests rather than for one domain. This suite needs THIS
//! service and nothing else, so it lives in this crate.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The host that names this service's endpoint — the `endpointPrefix` its model publishes.
const HOST: &str = "agent-registry-control.us-west-2.amazonaws.com";

/// A SigV4 `Authorization` header whose credential scope names this service's signing name.
/// The signature is never checked: this router runs with request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTAGENTREGISTRY/20260101/us-west-2/agent-registry/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";

/// The ARN namespace the model publishes, which is also this service's signing name.
const ARN_NAMESPACE: &str = "agent-registry";

/// The expression `DomainName` declares, as a refusal of this service QUOTES it: the model's
/// own text (`smithy_query(query="shape", shape="DomainName")`) without the pair of
/// whole-value anchors it wraps it in, which is the rendering this service advertises.
const QUOTED_DOMAIN_PATTERN: &str =
    r"(?=.{1,253}$)([a-zA-Z0-9]([a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?\.)+[a-zA-Z]{2,63}";

/// How many characters a minted publisher id carries, and the class each is drawn from: the
/// last segment of a `PublisherIdentifierArn` is 16 lowercase hexadecimal characters.
const PUBLISHER_ID_LENGTH: usize = 16;

/// Whether `id` is a minted publisher id: [`PUBLISHER_ID_LENGTH`] characters, each of them a
/// lowercase hexadecimal digit.
fn is_publisher_id(id: &str) -> bool {
    id.len() == PUBLISHER_ID_LENGTH
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// One HTTP answer, reduced to what these tests assert on.
struct Reply {
    status: u16,
    /// The wire error code, from `x-amzn-errortype` or the body's `__type`.
    code: String,
    body: Value,
}

impl Reply {
    fn str_field(&self, name: &str) -> &str {
        self.body[name].as_str().unwrap_or_default()
    }
}

/// Percent-encode a path segment the way an SDK encodes a non-greedy `@httpLabel`, so an ARN
/// (which carries `:` and `/`) can be given where the model binds one.
fn encode_label(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// A router carrying this service over one shared engine.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_agentregistrycontrol_agentregistrycontrol::EmulatedService::new(
            engine,
        ),
    );
    router
}

async fn call(router: &MultiServiceRouter, method: &str, path: &str, body: Option<Value>) -> Reply {
    let payload = match &body {
        Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serializable body")),
        None => bytes::Bytes::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{HOST}{path}"))
        .header("host", HOST)
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(payload)
        .expect("a valid request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let header_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let bytes = response.into_body();
    let body: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    let code = if header_code.is_empty() {
        body.get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    } else {
        header_code
    };
    let code = code.rsplit(['#', '/']).next().unwrap_or_default().to_string();
    Reply { status, code, body }
}

/// Create a publisher for `domain`.
async fn create_publisher(router: &MultiServiceRouter, domain: &str) -> Reply {
    call(
        router,
        "POST",
        "/publishers",
        Some(json!({ "value": { "domain": domain } })),
    )
    .await
}

/// Create a publisher for `domain` under `token`, so the same call can be replayed.
async fn create_publisher_with_token(
    router: &MultiServiceRouter,
    domain: &str,
    token: &str,
) -> Reply {
    call(
        router,
        "POST",
        "/publishers",
        Some(json!({ "value": { "domain": domain }, "clientToken": token })),
    )
    .await
}

/// A client token of `ClientToken`'s shape (`@length(33, 256)`,
/// `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}$`), distinct per `row` so two cases never share one.
fn client_token(row: usize) -> String {
    format!("sim2real-publisher-identity-token-{row}")
}

/// The id segment of a publisher's ARN: its last `/`-separated segment.
fn id_of(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or_default()
}

/// The ARN a publisher of `domain` with id `publisher_id` is named by: region-less (a
/// publisher is a GLOBAL resource), account-qualified, and with a resource part naming the
/// publisher resource. A DNS name is case-insensitive, so the identifier segment carries the
/// domain folded.
fn publisher_arn(domain: &str, publisher_id: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        "",
        &format!("publisher/domain/{}/{publisher_id}", domain.to_lowercase()),
    )
}

/// The whole message a refusal naming one broken requirement at `value.domain` states.
fn one_violation(requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at 'value.domain' failed to satisfy constraint: \
         {requirement}"
    )
}

/// The requirement clause a value outside the declared expression states.
fn pattern_requirement() -> String {
    format!("Member must satisfy regular expression pattern: {QUOTED_DOMAIN_PATTERN}")
}

#[tokio::test]
async fn a_domain_outside_the_modelled_class_is_refused_and_nothing_is_created() {
    // The rows differ along WHAT about the value the expression excludes — a value with no
    // top-level label at all, a top-level label shorter than it admits or holding a digit, a
    // label opening or closing with a hyphen, a character outside every label's class, and a
    // value past the declared size — so the refusal follows from the declared class rather
    // than from one domain's shape.
    let rows: Vec<(&str, String)> = vec![
        ("a single label, with no top-level label", "localhost".to_string()),
        (
            "a single label that looks like a host name",
            "sim2real-behav-tld".to_string(),
        ),
        (
            "a trailing dot, which leaves no top-level label",
            "acme.example.".to_string(),
        ),
        (
            "a one-character top-level label",
            "acme.e".to_string(),
        ),
        (
            "a digit-only top-level label",
            "acme.123".to_string(),
        ),
        (
            "a label opening with a hyphen",
            "-acme.example".to_string(),
        ),
        (
            "a label closing with a hyphen",
            "acme-.example".to_string(),
        ),
        (
            "an underscore, outside every label's class",
            "acme_tools.example".to_string(),
        ),
        (
            "a space, outside every label's class",
            "acme tools.example".to_string(),
        ),
        (
            "a label longer than the 63 characters a label admits",
            format!("{}.example", "a".repeat(64)),
        ),
    ];

    for (case, domain) in rows {
        let router = router();
        let refused = create_publisher(&router, &domain).await;
        assert_eq!(
            (
                refused.status,
                refused.code.as_str(),
                refused.str_field("message")
            ),
            (
                400,
                "ValidationException",
                one_violation(&pattern_requirement()).as_str()
            ),
            "case {case:?}: expected the modelled constraint refusal for {domain:?}, got {} {:?} \
             with {:?}",
            refused.status,
            refused.code,
            refused.body
        );
        // The refusal is about the REQUEST, so it is answered before any state is written: the
        // account holds no publisher at all afterwards.
        let listed = call(&router, "GET", "/publishers", None).await;
        assert_eq!(
            (listed.status, listed.body["items"].as_array().map(Vec::len)),
            (200, Some(0)),
            "case {case:?}: a refused create leaves the account holding no publisher, got {} with \
             {:?}",
            listed.status,
            listed.body
        );
    }
}

#[tokio::test]
async fn a_domain_past_the_declared_size_is_refused_for_the_bound_as_well_as_the_expression() {
    // `@length(1, 253)` and the expression's own leading look-around both state the value's
    // size, so a value past it breaks both — the expression's requirement first, then the
    // bound, which is the order a request breaking two requirements of one member reports
    // them in.
    let router = router();
    // 254 characters: 247 label characters, a dot, and the six of `exampl` — one past the
    // declared ceiling.
    let too_long = format!("{}.exampl", "a".repeat(247));
    assert_eq!(
        too_long.chars().count(),
        254,
        "the row is one character past the declared ceiling, got {}",
        too_long.chars().count()
    );
    let refused = create_publisher(&router, &too_long).await;
    let expected = format!(
        "2 validation errors detected: Value at 'value.domain' failed to satisfy constraint: {}; \
         Value at 'value.domain' failed to satisfy constraint: Member must have length less than \
         or equal to 253",
        pattern_requirement()
    );
    assert_eq!(
        (
            refused.status,
            refused.code.as_str(),
            refused.str_field("message")
        ),
        (400, "ValidationException", expected.as_str()),
        "case {:?}: expected both clauses counted as one refusal, got {} {:?} with {:?}",
        "a value past the declared ceiling",
        refused.status,
        refused.code,
        refused.body
    );
}

#[tokio::test]
async fn a_domain_the_model_admits_mints_a_publisher_the_reads_report_by_its_arn() {
    // The rows differ along what the expression admits: how many labels the domain has, the
    // digits and hyphens a label may hold, the length of the top-level label, and the case the
    // domain was given in (a DNS name is case-insensitive, so the ARN carries it folded).
    let longest_top_level_label = "a".repeat(63);
    let rows: Vec<(&str, String)> = vec![
        ("an apex domain", "acme.example".to_string()),
        ("a subdomain", "tools.acme.example".to_string()),
        ("a deeper domain", "eu.west.tools.acme.example".to_string()),
        (
            "digits and hyphens inside a label",
            "probe-7-agents2.example.com".to_string(),
        ),
        (
            "the longest top-level label the expression admits",
            format!("acme.{longest_top_level_label}"),
        ),
        ("a domain given in mixed case", "Mixed.Case.Example".to_string()),
    ];

    let router = router();
    let mut minted: Vec<String> = Vec::new();
    for (case, domain) in rows {
        let created = create_publisher(&router, &domain).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: CreatePublisher answers 201 for {domain:?}, got {} {:?} with {:?}",
            created.status, created.code, created.body
        );
        let arn = created.str_field("publisherArn").to_string();
        let publisher_id = id_of(&arn).to_string();
        assert_eq!(
            arn,
            publisher_arn(&domain, &publisher_id),
            "case {case:?}: expected a region-less ARN naming the publisher resource, got {arn:?}"
        );
        assert!(
            publisher_id.len() == PUBLISHER_ID_LENGTH
                && publisher_id
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
            "case {case:?}: expected the ARN to end in {PUBLISHER_ID_LENGTH} lowercase \
             hexadecimal characters, got {publisher_id:?} in {arn:?}"
        );
        assert!(
            !minted.contains(&publisher_id),
            "case {case:?}: expected an id no other publisher holds, got {publisher_id:?} again"
        );
        minted.push(publisher_id);

        // The ARN the create handed out is the one that resolves, and the read reports the
        // domain exactly as the create supplied it.
        let got = call(
            &router,
            "GET",
            &format!("/publishers/{}", encode_label(&arn)),
            None,
        )
        .await;
        assert_eq!(
            (
                got.status,
                got.str_field("publisherArn"),
                got.body["value"]["domain"].as_str().unwrap_or_default(),
            ),
            (200, arn.as_str(), domain.as_str()),
            "case {case:?}: a read reports the publisher the create minted, got {} {:?} with {:?}",
            got.status,
            got.code,
            got.body
        );
    }
}

#[tokio::test]
async fn every_read_of_a_publisher_echoes_the_id_its_create_minted() {
    // The rows differ along the domain the publisher is minted for — how many labels it has,
    // the digits and hyphens inside a label, the size of the top-level label and the case the
    // value was given in — so the id's width and the reads' fidelity follow from the minting
    // rule rather than from one domain's shape. None of these domains is the one the defect was
    // observed on.
    let rows: Vec<(&str, String)> = vec![
        ("an apex domain", "widgets.example".to_string()),
        ("a subdomain", "agents.widgets.example".to_string()),
        (
            "a deeper domain",
            "eu.central.agents.widgets.example".to_string(),
        ),
        (
            "digits and hyphens inside a label",
            "probe-42-agents.example.net".to_string(),
        ),
        (
            "a three-character top-level label",
            "agents.widgets.com".to_string(),
        ),
        (
            "a domain given in mixed case",
            "Cased.Widgets.Example".to_string(),
        ),
    ];

    let router = router();
    // What each case minted: the case's name and the ARN its create answered with.
    let mut minted: Vec<(&str, String)> = Vec::new();
    for (row, (case, domain)) in rows.iter().enumerate() {
        let token = client_token(row);
        let created = create_publisher_with_token(&router, domain, &token).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: CreatePublisher answers 201 for {domain:?}, got {} {:?} with {:?}",
            created.status, created.code, created.body
        );
        let arn = created.str_field("publisherArn").to_string();
        let publisher_id = id_of(&arn).to_string();
        assert!(
            is_publisher_id(&publisher_id),
            "case {case:?}: expected the ARN to end in {PUBLISHER_ID_LENGTH} lowercase \
             hexadecimal characters, got {publisher_id:?} ({} characters) in {arn:?}",
            publisher_id.len()
        );
        assert_eq!(
            arn,
            publisher_arn(domain, &publisher_id),
            "case {case:?}: expected the minted id to terminate the publisher's own resource \
             path, got {arn:?}"
        );

        // A replay of the very same create answers with the identity the first call minted,
        // rather than drawing a second id for the same publisher.
        let replayed = create_publisher_with_token(&router, domain, &token).await;
        assert_eq!(
            (replayed.status, replayed.str_field("publisherArn")),
            (201, arn.as_str()),
            "case {case:?}: a replay of the create reports the minted identity, got {} {:?} with \
             {:?}",
            replayed.status,
            replayed.code,
            replayed.body
        );

        // Two reads of the publisher report one and the same ARN: a read neither re-mints the
        // id nor shortens it.
        for read in 0..2 {
            let got = call(
                &router,
                "GET",
                &format!("/publishers/{}", encode_label(&arn)),
                None,
            )
            .await;
            assert_eq!(
                (got.status, got.str_field("publisherArn")),
                (200, arn.as_str()),
                "case {case:?}: read {read} reports the stored ARN, got {} {:?} with {:?}",
                got.status,
                got.code,
                got.body
            );
        }
        minted.push((case, arn));
    }

    // Every publisher holds an id of its own: the width is wide enough, and the store mints
    // around a collision.
    let ids: std::collections::BTreeSet<&str> =
        minted.iter().map(|(_, arn)| id_of(arn)).collect();
    assert_eq!(
        ids.len(),
        minted.len(),
        "expected {} publishers to hold {} distinct ids, got {minted:?}",
        minted.len(),
        minted.len()
    );

    // The collection read reports each publisher by the ARN its create handed out.
    let listed = call(&router, "GET", "/publishers?maxResults=100", None).await;
    assert_eq!(
        listed.status, 200,
        "ListPublishers answers 200, got {} {:?} with {:?}",
        listed.status, listed.code, listed.body
    );
    let items = listed.body["items"].as_array().cloned().unwrap_or_default();
    let listed_arns: Vec<&str> = items
        .iter()
        .map(|item| item["publisherArn"].as_str().unwrap_or_default())
        .collect();
    for (case, arn) in &minted {
        assert!(
            listed_arns.contains(&arn.as_str()),
            "case {case:?}: expected the collection to report {arn:?}, got {listed_arns:?}"
        );
    }
    for arn in &listed_arns {
        let publisher_id = id_of(arn);
        assert!(
            is_publisher_id(publisher_id),
            "expected every listed publisher to carry a {PUBLISHER_ID_LENGTH}-character \
             lowercase hexadecimal id, got {publisher_id:?} in {arn:?}"
        );
    }
}
