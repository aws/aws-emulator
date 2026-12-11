// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the not-found sentence each CONFIGURATION's own READ carries: the
//! INFRASTRUCTURE configuration's read, which quotes the ARN it was asked for by itself, beside
//! the DISTRIBUTION configuration's read and the routes that MUTATE a configuration, which name
//! the kind the ARN identifies.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is what
//! a signed AWS SDK request observes.
//!
//! The rule under test: a lookup this service resolves to nothing is refused with the error it
//! models for a resource it does not hold (`ResourceNotFoundException`, HTTP 404;
//! `smithy_query(query="shape",shape="ResourceNotFoundException")` gives the shape and no
//! message text), and WHICH sentence that refusal carries follows the ROUTE that looked the
//! resource up, not the shape of the request: the INFRASTRUCTURE configuration's own read
//! (`smithy_query(query="operation",operation="GetInfrastructureConfiguration")`, whose whole
//! subject is one configuration's own ARN) quotes that ARN by itself, "The resource ARN '<arn>'
//! was not found.", while every other lookup — every route of the DISTRIBUTION configuration
//! family, its own read
//! (`smithy_query(query="operation",operation="GetDistributionConfiguration")`) included, a
//! route that MUTATES a configuration, and a reference another resource's request carried —
//! reports it as the required resource it is, naming the kind its ARN identifies: "The
//! following required resource '<Kind>' cannot be found: '<arn>'."
//!
//! The rows span what the rule generalises over: why the ARN resolves to nothing (nothing ever
//! created it, it was created and deleted, it was created and then updated and deleted, its name
//! only resembles a stored one, it is a stored configuration reached through another Region's
//! endpoint), the form of the configuration name the modelled pattern admits, and the account
//! field of the ARN (`DistributionConfigurationArn` admits a 12-digit account or the literal
//! `aws`, `smithy_query(query="shape",shape="DistributionConfigurationArn")`).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region a call is signed for unless a row says otherwise.
const REGION: &str = "us-west-2";

/// A second Region, so a stored configuration of one Region can be asked for through
/// another's endpoint.
const OTHER_REGION: &str = "eu-west-1";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN carries.
const ACCOUNT: &str = "000000000000";

/// The sentence a resource of this service is reported missing in where the route that looked
/// it up names the kind its ARN identifies. Spelled out here rather than taken from the crate,
/// so a reworded refusal fails.
fn kind_sentence(kind: &str, arn: &str) -> String {
    format!("The following required resource '{kind}' cannot be found: '{arn}'.")
}

/// The sentence the INFRASTRUCTURE configuration's own read carries: the ARN alone.
fn arn_sentence(arn: &str) -> String {
    format!("The resource ARN '{arn}' was not found.")
}

/// The sentence the DISTRIBUTION configuration's own read carries, as every other route of
/// that family does: the kind its ARN identifies.
fn distribution_sentence(arn: &str) -> String {
    kind_sentence("DistributionConfiguration", arn)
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

/// `GET /GetInfrastructureConfiguration` for `arn`.
fn infrastructure_read(arn: &str) -> String {
    format!("/GetInfrastructureConfiguration?infrastructureConfigurationArn={arn}")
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

/// RULE: the distribution configuration's own read reports an ARN it could not resolve as the
/// required resource it is, naming the kind that ARN identifies, whatever the reason the ARN
/// resolves to nothing and whatever form the ARN takes — and the ARN is that sentence's only
/// variable part beside the kind.
#[tokio::test]
async fn a_distribution_configuration_read_names_the_kind_of_the_arn_it_could_not_resolve() {
    let router = emulator();

    // One stored configuration per name form the modelled pattern admits, each read back, so
    // every row below reports what is absent rather than a store this suite broke.
    let mut stored = Vec::new();
    for name in ["kept-one", "kept_two_2", "k33"] {
        let arn = create_distribution(&router, REGION, name).await;
        let case = format!("the configuration {name} read back after its create");
        let (status, read) = call_in(&router, REGION, "GET", &distribution_read(&arn), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {read}"
        );
        stored.push(arn);
    }

    // One configuration that WAS stored and then deleted, and one that was updated before its
    // delete, so two rows read an ARN that resolved a moment earlier.
    let deleted = create_distribution(&router, REGION, "stored-then-deleted").await;
    let updated_then_deleted = create_distribution(&router, REGION, "updated-then-deleted").await;
    let (status, updated) = call_in(
        &router,
        REGION,
        "PUT",
        "/UpdateDistributionConfiguration",
        Some(&json!({
            "distributionConfigurationArn": updated_then_deleted,
            "clientToken": "update-before-the-delete",
            "distributions": [entry(REGION), entry(OTHER_REGION)],
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the update before the delete\": expected HTTP 200, got {status} with {updated}"
    );
    for arn in [&deleted, &updated_then_deleted] {
        let (status, cleared) = call_in(
            &router,
            REGION,
            "DELETE",
            &format!("/DeleteDistributionConfiguration?distributionConfigurationArn={arn}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case \"the delete of {arn}\": expected HTTP 200, got {status} with {cleared}"
        );
    }

    // (row, the Region the read is signed for, the ARN it names)
    let rows: Vec<(&str, &str, String)> = vec![
        ("a configuration that was deleted", REGION, deleted),
        (
            "a configuration that was updated and then deleted",
            REGION,
            updated_then_deleted,
        ),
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
            "a name that only resembles a stored one",
            REGION,
            distribution_arn(REGION, ACCOUNT, "kept-one-2"),
        ),
        (
            "the account field's service-owned alternative",
            REGION,
            distribution_arn(REGION, "aws", "absent-service-owned"),
        ),
        (
            "a name of another Region nothing created",
            REGION,
            distribution_arn(OTHER_REGION, ACCOUNT, "k33"),
        ),
        (
            "a stored configuration read through another Region's endpoint",
            OTHER_REGION,
            stored[1].clone(),
        ),
    ];

    for (row, region, arn) in &rows {
        let message = assert_reports_missing(
            &router,
            row,
            region,
            "GET",
            &distribution_read(arn),
            None,
            &distribution_sentence(arn),
        )
        .await;

        // The rows differ in the ARN alone, so their sentences differ in the ARN alone: strip
        // the ARN out and what is left is one and the same fixed text.
        let skeleton = message.replace(arn.as_str(), "<arn>");
        let fixed = distribution_sentence("<arn>");
        assert_eq!(
            skeleton, fixed,
            "case {row:?}: expected the fixed text {fixed:?}, got {skeleton:?}"
        );
    }

    // A read writes nothing: the same absent ARN read again answers the same sentence, and the
    // configurations the rows did not name still answer.
    let repeated = distribution_arn(REGION, ACCOUNT, "absent-configuration");
    assert_reports_missing(
        &router,
        "the same absent ARN read twice",
        REGION,
        "GET",
        &distribution_read(&repeated),
        None,
        &distribution_sentence(&repeated),
    )
    .await;
    for arn in &stored[1..] {
        let case = format!("the configuration {arn} left standing");
        let (status, read) = call_in(&router, REGION, "GET", &distribution_read(arn), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {read}"
        );
    }
}

/// RULE's boundary: the sibling INFRASTRUCTURE configuration's own read quotes the ARN alone for
/// the very same classes of miss, so the sentence belongs to the ROUTE that looked the resource
/// up rather than to every call addressed by a configuration's own ARN.
#[tokio::test]
async fn the_infrastructure_configuration_read_quotes_the_arn_alone() {
    let router = emulator();

    // One stored configuration, read back, so the rows report what is absent.
    let case = "create the infrastructure configuration kept-one";
    let (status, created) = call_in(
        &router,
        REGION,
        "PUT",
        "/CreateInfrastructureConfiguration",
        Some(&json!({
            "name": "kept-one",
            "clientToken": "infra-kept-one",
            "instanceProfileName": "EC2InstanceProfileForImageBuilder",
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {created}"
    );
    let stored = text(case, &created, "infrastructureConfigurationArn");

    let absent = |name: &str| {
        format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:infrastructure-configuration/{name}")
    };
    // (row, the Region the read is signed for, the ARN it names)
    let rows: Vec<(&str, &str, String)> = vec![
        ("a name nothing created", REGION, absent("absent-infra")),
        (
            "a name that only resembles a stored one",
            REGION,
            absent("kept-one-2"),
        ),
        (
            "a stored configuration read through another Region's endpoint",
            OTHER_REGION,
            stored.clone(),
        ),
    ];

    for (row, region, arn) in &rows {
        assert_reports_missing(
            &router,
            row,
            region,
            "GET",
            &infrastructure_read(arn),
            None,
            &arn_sentence(arn),
        )
        .await;
    }
}

/// RULE's boundary: the sentence follows the ROUTE, so the SAME absent ARNs are reported with
/// their kind named by the routes that MUTATE a configuration — a distribution configuration's
/// update and delete, an infrastructure configuration's update — and by a create that had to
/// RESOLVE one as a reference of the pipeline it was building.
#[tokio::test]
async fn a_mutation_or_a_resolved_reference_names_the_kind_of_the_configuration() {
    let router = emulator();

    let absent_distribution = distribution_arn(REGION, ACCOUNT, "absent-for-the-mutations");
    let absent_infrastructure =
        format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:infrastructure-configuration/absent-one");

    // A recipe the pipeline create below can resolve, so its refusal is about the distribution
    // configuration reference rather than about the recipe.
    let component_document = "name: HelloWorld\nschemaVersion: 1.0\nphases:\n  - name: build\n    \
                              steps:\n      - name: Greet\n        action: ExecuteBash\n        \
                              inputs:\n          commands:\n            - echo hello\n";
    let case = "create the component the recipe builds on";
    let (status, component) = call_in(
        &router,
        REGION,
        "PUT",
        "/CreateComponent",
        Some(&json!({
            "name": "boundary-component",
            "semanticVersion": "1.0.0",
            "platform": "Linux",
            "clientToken": "boundary-component-token",
            "data": component_document,
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {component}"
    );
    let component_arn = text(case, &component, "componentBuildVersionArn");

    let case = "create the recipe the pipeline builds";
    let (status, recipe) = call_in(
        &router,
        REGION,
        "PUT",
        "/CreateImageRecipe",
        Some(&json!({
            "name": "boundary-recipe",
            "semanticVersion": "1.0.0",
            "parentImage": "ami-0123456789abcdef0",
            "clientToken": "boundary-recipe-token",
            "components": [{ "componentArn": component_arn }],
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {recipe}"
    );
    let recipe_arn = text(case, &recipe, "imageRecipeArn");

    let case = "create the infrastructure configuration the pipeline builds in";
    let (status, infrastructure) = call_in(
        &router,
        REGION,
        "PUT",
        "/CreateInfrastructureConfiguration",
        Some(&json!({
            "name": "boundary-infra",
            "clientToken": "boundary-infra-token",
            "instanceProfileName": "EC2InstanceProfileForImageBuilder",
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {infrastructure}"
    );
    let infrastructure_arn = text(case, &infrastructure, "infrastructureConfigurationArn");

    // One route that reports a missing resource by naming the kind its ARN identifies.
    struct KindNamingRoute {
        /// What this row is, named in every assertion it makes.
        case: &'static str,
        /// The HTTP method the modelled operation binds.
        method: &'static str,
        /// The request target, the ARN included where the operation takes it in the URI.
        uri: String,
        /// The request body, for an operation that takes the ARN in one.
        body: Option<Value>,
        /// The kind the sentence has to name.
        kind: &'static str,
        /// The ARN the sentence has to quote, verbatim as the request carried it.
        arn: String,
    }

    let rows: Vec<KindNamingRoute> = vec![
        KindNamingRoute {
            case: "the delete of a distribution configuration nothing created",
            method: "DELETE",
            uri: format!(
                "/DeleteDistributionConfiguration?\
                 distributionConfigurationArn={absent_distribution}"
            ),
            body: None,
            kind: "DistributionConfiguration",
            arn: absent_distribution.clone(),
        },
        KindNamingRoute {
            case: "the update of a distribution configuration nothing created",
            method: "PUT",
            uri: "/UpdateDistributionConfiguration".to_string(),
            body: Some(json!({
                "distributionConfigurationArn": absent_distribution,
                "clientToken": "boundary-update-dist",
                "distributions": [entry(REGION)],
            })),
            kind: "DistributionConfiguration",
            arn: absent_distribution.clone(),
        },
        KindNamingRoute {
            case: "the update of an infrastructure configuration nothing created",
            method: "PUT",
            uri: "/UpdateInfrastructureConfiguration".to_string(),
            body: Some(json!({
                "infrastructureConfigurationArn": absent_infrastructure,
                "clientToken": "boundary-update-infra",
                "instanceProfileName": "EC2InstanceProfileForImageBuilder",
            })),
            kind: "InfrastructureConfiguration",
            arn: absent_infrastructure.clone(),
        },
        KindNamingRoute {
            case: "a pipeline create resolving a distribution configuration reference that \
                   reaches nothing",
            method: "PUT",
            uri: "/CreateImagePipeline".to_string(),
            body: Some(json!({
                "name": "boundary-pipeline",
                "clientToken": "boundary-pipeline-token",
                "imageRecipeArn": recipe_arn,
                "infrastructureConfigurationArn": infrastructure_arn,
                "distributionConfigurationArn": absent_distribution,
            })),
            kind: "DistributionConfiguration",
            arn: absent_distribution.clone(),
        },
    ];

    for row in &rows {
        assert_reports_missing(
            &router,
            row.case,
            REGION,
            row.method,
            &row.uri,
            row.body.as_ref(),
            &kind_sentence(row.kind, &row.arn),
        )
        .await;
    }
}
