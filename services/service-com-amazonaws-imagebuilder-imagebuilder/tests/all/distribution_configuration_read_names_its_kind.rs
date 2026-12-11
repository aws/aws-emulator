// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the routes of the DISTRIBUTION configuration family that report a
//! configuration they could not resolve by NAMING ITS KIND — every route of the family, its own
//! read included — against the ARN-only sentence the sibling INFRASTRUCTURE configuration's own
//! read carries.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is what
//! a signed AWS SDK request observes.
//!
//! The rule under test: a lookup this service resolves to nothing is refused with the error it
//! models for a resource it does not hold (`ResourceNotFoundException`, HTTP 404;
//! `smithy_query(query="shape",shape="ResourceNotFoundException")` gives the shape and no
//! message text), and WHICH sentence that refusal carries follows the ROUTE that looked the
//! resource up, not the shape of the request: every route of the distribution-configuration
//! family — its own read, a route that MUTATES one, a tagging write, and a reference another
//! resource's request carried — reports it as the required resource it is, naming the kind its
//! ARN identifies, "The following required resource '<Kind>' cannot be found: '<arn>'." — while
//! the INFRASTRUCTURE configuration's own read quotes the ARN it was asked for by itself, "The
//! resource ARN '<arn>' was not found.", which the contrast test pins.
//!
//! The rows span what the rule generalises over: which route of the family performs the lookup,
//! why the ARN resolves to nothing (nothing ever created it, it was created and deleted, it is
//! a stored configuration reached through another Region's endpoint), the form of the
//! configuration name the modelled pattern admits, and the account field of the ARN
//! (`DistributionConfigurationArn` admits a 12-digit account or the literal `aws`,
//! `smithy_query(query="shape",shape="DistributionConfigurationArn")`).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The ARN a tagging route takes in its URI path travels percent-encoded, through the one helper
// this suite's siblings already share for it.
use crate::untag_resource::encode_label;

/// The Region a call is signed for unless a row says otherwise.
const REGION: &str = "us-west-2";

/// A second Region, so a stored configuration of one Region can be asked for through
/// another's endpoint.
const OTHER_REGION: &str = "eu-west-1";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN carries.
const ACCOUNT: &str = "000000000000";

/// The sentence a route that mutates a resource or resolves a reference to one carries, naming
/// the kind its ARN identifies. Spelled out here rather than taken from the crate, so a
/// reworded refusal fails.
fn kind_sentence(kind: &str, arn: &str) -> String {
    format!("The following required resource '{kind}' cannot be found: '{arn}'.")
}

/// The sentence a CONFIGURATION's own read carries: the ARN alone.
fn arn_sentence(arn: &str) -> String {
    format!("The resource ARN '{arn}' was not found.")
}

/// One emulator with an empty store, mounted exactly as the router mounts it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_imagebuilder_imagebuilder::EmulatedService::new(engine),
    );
    router
}

/// A request signed for `imagebuilder` in `region` — the signal the router routes on and the
/// handlers read the Region from.
fn request(
    region: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> http::Request<bytes::Bytes> {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("imagebuilder.{region}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDIMAGEBUILDER/20260101/{region}/imagebuilder/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        );
    let payload = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            bytes::Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
        }
        None => bytes::Bytes::new(),
    };
    builder.body(payload).expect("a well-formed test request")
}

/// Status and parsed body of one call; the error code travels in `x-amzn-errortype`, so it is
/// folded into the body as `__type` and the header and body are read as one.
async fn call_in(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let response = router.dispatch(request(region, method, uri, body)).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body();
    let mut parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
        map.entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    (status, parsed)
}

/// The text one member of an answer carries.
fn text(case: &str, body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected text in {member} of {body}"))
        .to_string()
}

/// The error code a refusal carries, read from the folded `__type`.
fn error_code(case: &str, body: &Value) -> String {
    text(case, body, "__type")
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// `GET /GetDistributionConfiguration` for `arn`.
fn distribution_read(arn: &str) -> String {
    format!("/GetDistributionConfiguration?distributionConfigurationArn={arn}")
}

/// The ARN a distribution configuration named `name` carries in `region` under `account`.
fn distribution_arn(region: &str, account: &str, name: &str) -> String {
    format!("arn:aws:imagebuilder:{region}:{account}:distribution-configuration/{name}")
}

/// One `distributions` entry naming `region` as its target, with the AMI settings that are the
/// least an entry may carry.
fn entry(region: &str) -> Value {
    json!({ "region": region, "amiDistributionConfiguration": {} })
}

/// Store one distribution configuration named `name` in `region`, answering the minted ARN.
async fn create_distribution(router: &MultiServiceRouter, region: &str, name: &str) -> String {
    let case = format!("create the distribution configuration {name} in {region}");
    let body = json!({
        "name": name,
        "clientToken": format!("dist-{region}-{name}"),
        "distributions": [entry(region)],
    });
    let (status, answer) = call_in(
        router,
        region,
        "PUT",
        "/CreateDistributionConfiguration",
        Some(&body),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {answer}"
    );
    text(&case, &answer, "distributionConfigurationArn")
}

/// Assert one call is refused as the modelled not-found error carrying `expected`, and answer
/// the message it carried.
async fn assert_reports_missing(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
    expected: &str,
) -> String {
    let (status, answer) = call_in(router, region, method, uri, body).await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected HTTP 404, got {status} with {answer}"
    );
    let code = error_code(case, &answer);
    assert_eq!(
        code, "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {code:?} with {answer}"
    );
    let actual = text(case, &answer, "message");
    assert_eq!(
        actual, expected,
        "case {case:?}: expected the message {expected:?}, got {actual:?}"
    );
    actual
}

/// Every route of the distribution-configuration family that reports a configuration it could
/// not resolve by naming its kind — its own read among them — as (the route's name, method,
/// target, body) for one ARN.
fn kind_naming_routes(arn: &str) -> Vec<(String, &'static str, String, Option<Value>)> {
    let name = arn.rsplit('/').next().unwrap_or(arn);
    vec![
        (
            "GetDistributionConfiguration".to_string(),
            "GET",
            distribution_read(arn),
            None,
        ),
        (
            "UpdateDistributionConfiguration".to_string(),
            "PUT",
            "/UpdateDistributionConfiguration".to_string(),
            Some(json!({
                "distributionConfigurationArn": arn,
                "clientToken": format!("update-{name}"),
                "distributions": [entry(REGION)],
            })),
        ),
        (
            "DeleteDistributionConfiguration".to_string(),
            "DELETE",
            format!("/DeleteDistributionConfiguration?distributionConfigurationArn={arn}"),
            None,
        ),
        (
            "TagResource".to_string(),
            "POST",
            format!("/tags/{}", encode_label(arn)),
            Some(json!({ "tags": { "owner": "platform" } })),
        ),
        (
            "UntagResource".to_string(),
            "DELETE",
            format!("/tags/{}?tagKeys=owner", encode_label(arn)),
            None,
        ),
    ]
}

/// RULE: every route of the distribution-configuration family that looks a configuration up —
/// its own read, the routes that mutate one, and its tagging writes — names the kind of an ARN
/// it cannot resolve, whatever the reason the ARN resolves to nothing and whatever form the ARN
/// takes.
#[tokio::test]
async fn a_distribution_configuration_route_names_the_kind_it_could_not_resolve() {
    let router = emulator();

    // One configuration that WAS stored and then deleted, so a row names an ARN that resolved a
    // moment earlier, and one left standing, so a row can reach a stored configuration through
    // another Region's endpoint.
    let deleted = create_distribution(&router, REGION, "stored-then-deleted").await;
    let (status, cleared) = call_in(
        &router,
        REGION,
        "DELETE",
        &format!("/DeleteDistributionConfiguration?distributionConfigurationArn={deleted}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the delete that clears it\": expected HTTP 200, got {status} with {cleared}"
    );
    let standing = create_distribution(&router, REGION, "kept-one").await;

    // (row, the Region the calls are signed for, the ARN they name)
    let rows: Vec<(&str, &str, String)> = vec![
        ("a configuration that was deleted", REGION, deleted),
        (
            "a hyphenated name nothing created",
            REGION,
            distribution_arn(REGION, ACCOUNT, "absent-configuration"),
        ),
        (
            "a name of underscores and digits nothing created",
            REGION,
            distribution_arn(REGION, ACCOUNT, "absent_2_config_7"),
        ),
        (
            "a one-character name nothing created",
            REGION,
            distribution_arn(REGION, ACCOUNT, "k"),
        ),
        (
            "the account field's service-owned alternative",
            REGION,
            distribution_arn(REGION, "aws", "absent-service-owned"),
        ),
        (
            "a stored configuration reached through another Region's endpoint",
            OTHER_REGION,
            standing.clone(),
        ),
    ];

    for (row, region, arn) in &rows {
        let expected = kind_sentence("DistributionConfiguration", arn);
        for (operation, method, uri, body) in kind_naming_routes(arn) {
            let case = format!("{operation} on {row}");
            let message = assert_reports_missing(
                &router,
                &case,
                region,
                method,
                &uri,
                body.as_ref(),
                &expected,
            )
            .await;

            // Two rows differ in the ARN alone, so their sentences differ in the ARN alone:
            // strip the ARN out and what is left is one and the same fixed text.
            let skeleton = message.replace(arn.as_str(), "<arn>");
            let fixed = kind_sentence("DistributionConfiguration", "<arn>");
            assert_eq!(
                skeleton, fixed,
                "case {case:?}: expected the fixed text {fixed:?}, got {skeleton:?}"
            );
        }
    }

    // None of the refusals above touched the configuration left standing.
    let case = "the configuration left standing";
    let (status, read) = call_in(&router, REGION, "GET", &distribution_read(&standing), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {read}"
    );
}

/// RULE's boundary: the sentence follows the ROUTE, so the sibling INFRASTRUCTURE
/// configuration's own read reports the very same classes of miss with the ARN alone, naming no
/// kind — the one route family whose recorded answer quotes it.
#[tokio::test]
async fn the_infrastructure_configuration_read_quotes_the_arn_alone() {
    let router = emulator();

    let case = "create the infrastructure configuration that is then deleted";
    let (status, created) = call_in(
        &router,
        REGION,
        "PUT",
        "/CreateInfrastructureConfiguration",
        Some(&json!({
            "name": "read-then-deleted",
            "clientToken": "infra-read-then-deleted",
            "instanceProfileName": "EC2InstanceProfileForImageBuilder",
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {created}"
    );
    let deleted = text(case, &created, "infrastructureConfigurationArn");
    let (status, cleared) = call_in(
        &router,
        REGION,
        "DELETE",
        &format!("/DeleteInfrastructureConfiguration?infrastructureConfigurationArn={deleted}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the delete that clears it\": expected HTTP 200, got {status} with {cleared}"
    );

    let infrastructure_arn = |account: &str, name: &str| {
        format!("arn:aws:imagebuilder:{REGION}:{account}:infrastructure-configuration/{name}")
    };
    // (row, the ARN the read names)
    let rows: Vec<(&str, String)> = vec![
        ("a configuration that was deleted", deleted),
        (
            "a name nothing created",
            infrastructure_arn(ACCOUNT, "absent-for-the-read"),
        ),
        (
            "the account field's service-owned alternative",
            infrastructure_arn("aws", "absent-service-owned"),
        ),
    ];

    for (row, arn) in &rows {
        let read_message = assert_reports_missing(
            &router,
            row,
            REGION,
            "GET",
            &format!("/GetInfrastructureConfiguration?infrastructureConfigurationArn={arn}"),
            None,
            &arn_sentence(arn),
        )
        .await;
        let kind_naming = kind_sentence("InfrastructureConfiguration", arn);
        assert_ne!(
            read_message, kind_naming,
            "case {row:?}: expected the read's own sentence, got the kind-naming one \
             {kind_naming:?}"
        );
    }
}
