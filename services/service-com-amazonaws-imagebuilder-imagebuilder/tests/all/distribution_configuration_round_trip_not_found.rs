// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what the DISTRIBUTION configuration round trip answers once the
//! configuration it created is gone: a create, a read back, an optional update and a delete,
//! followed by the read and the update of the dead ARN.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is what a
//! signed AWS SDK request observes.
//!
//! The rule under test: a distribution configuration the calling Region holds nothing under is
//! reported, on EVERY route of that family that resolves one — its own read
//! (`GetDistributionConfiguration`) and its update (`UpdateDistributionConfiguration`) among
//! them — with the not-found error this service models for a resource it does not hold
//! (`ResourceNotFoundException`, HTTP 404; the shape carries one `message` member and no text,
//! `smithy_query(query="shape",shape="ResourceNotFoundException")`), as the required resource it
//! is, naming the kind its ARN identifies: "The following required resource
//! 'DistributionConfiguration' cannot be found: '<arn>'." Its fixed text is "The following
//! required resource '", "' cannot be found: '" and "'."; its variable parts are the kind the
//! ARN identifies and that ARN as the request carried it, and nothing else of the request —
//! the Region it was signed for, the client token, the tags the configuration carried, how many
//! target Regions it distributed to — reaches the sentence. The sibling INFRASTRUCTURE
//! configuration's own read is the recorded exception the boundary test pins: it quotes the ARN
//! alone, "The resource ARN '<arn>' was not found."
//!
//! The rows span what the rule generalises over: the form of the configuration name the modelled
//! pattern admits (`DistributionConfigurationArn` is
//! `^arn:aws[^:]*:imagebuilder:[^:]+:(?:[0-9]{12}|aws):distribution-configuration/[a-z0-9-_]+$`,
//! `smithy_query(query="shape",shape="DistributionConfigurationArn")`), how many target Regions
//! the configuration held while it lived (none, one, two), whether it carried tags and a
//! description, whether an UPDATE ran between the create and the delete, and which route of the
//! family asks for the dead ARN afterwards.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call is signed for unless a case says otherwise.
const REGION: &str = "us-west-2";

/// A second Region, so an update can add a target Region the create did not carry.
const OTHER_REGION: &str = "eu-west-1";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every minted ARN carries.
const ACCOUNT: &str = "000000000000";

/// The sentence every route of the distribution-configuration family reports a configuration it
/// could not resolve in. Spelled out here rather than taken from the crate, so a reworded
/// refusal fails.
fn kind_sentence(kind: &str, arn: &str) -> String {
    format!("The following required resource '{kind}' cannot be found: '{arn}'.")
}

/// The sentence the INFRASTRUCTURE configuration's own read carries: the ARN alone.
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
/// folded into the body as `__type` and the header and the body are read as one.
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

/// One `distributions` entry naming `region` as its target, with an AMI name of its own — the
/// least an entry may carry beside its Region.
fn entry(region: &str, name: &str) -> Value {
    json!({
        "region": region,
        "amiDistributionConfiguration": { "name": format!("{name}-{{{{ imagebuilder:buildDate }}}}") },
    })
}

/// `GET /GetDistributionConfiguration` for `arn`.
fn read_uri(arn: &str) -> String {
    format!("/GetDistributionConfiguration?distributionConfigurationArn={arn}")
}

/// The body an `UpdateDistributionConfiguration` of `arn` carries: the replacement
/// `distributions` list and an idempotency token of its own, both of which the model requires.
fn update_body(arn: &str, token: &str, distributions: Value) -> Value {
    json!({
        "distributionConfigurationArn": arn,
        "clientToken": token,
        "distributions": distributions,
    })
}

/// Assert one call was refused as the modelled not-found error carrying `expected`, and answer
/// the message it carried.
async fn assert_reports_missing(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
    expected: &str,
) -> String {
    let (status, answer) = call_in(router, REGION, method, uri, body).await;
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

/// One round trip to the refusal: what the create carries, and whether an update runs before
/// the delete.
struct RoundTrip {
    /// What this row is, named in every assertion it makes.
    case: &'static str,
    /// The configuration name the create carries, which the minted ARN is derived from.
    name: &'static str,
    /// The target Regions the create's `distributions` list names.
    targets: &'static [&'static str],
    /// The tags the create carries, if any.
    tagged: bool,
    /// The description the create carries, if any.
    described: bool,
    /// Whether an update replaces the distributions list before the delete.
    updated: bool,
}

/// RULE: a distribution configuration a round trip created and deleted is reported by its own
/// READ, and by its own UPDATE, as the required resource it is — naming the kind its ARN
/// identifies and quoting that ARN, whatever the configuration carried while it lived and
/// whichever of the two routes asks for it.
#[tokio::test]
async fn a_deleted_distribution_configuration_is_reported_by_its_kind_on_its_own_routes() {
    // The rows differ in the form of the name, the number of target Regions, the optional
    // members the create carried, and whether an update ran before the delete.
    let rows: &[RoundTrip] = &[
        RoundTrip {
            case: "a hyphenated name, one target Region, tags and a description",
            name: "round-trip-one",
            targets: &[REGION],
            tagged: true,
            described: true,
            updated: false,
        },
        RoundTrip {
            case: "a name of underscores and digits, no tags, updated before the delete",
            name: "round_trip_2",
            targets: &[REGION],
            tagged: false,
            described: false,
            updated: true,
        },
        RoundTrip {
            case: "a short name and two target Regions",
            name: "r33",
            targets: &[REGION, OTHER_REGION],
            tagged: false,
            described: true,
            updated: false,
        },
        RoundTrip {
            case: "a long name, no target Region at all, updated before the delete",
            name: "round-trip-with-a-much-longer-generated-name-0123456789",
            targets: &[],
            tagged: true,
            described: false,
            updated: true,
        },
    ];

    for row in rows {
        let router = emulator();

        // The create, carrying what this row says it carries.
        let mut create = json!({
            "name": row.name,
            "clientToken": format!("create-{}", row.name),
            "distributions": row.targets
                .iter()
                .map(|region| entry(region, row.name))
                .collect::<Vec<_>>(),
        });
        if row.tagged {
            create["tags"] = json!({ "owner": "platform" });
        }
        if row.described {
            create["description"] = json!("the configuration this row deletes");
        }
        let (status, created) = call_in(
            &router,
            REGION,
            "PUT",
            "/CreateDistributionConfiguration",
            Some(&create),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from the create, got {status} with {created}",
            row.case
        );
        let arn = text(row.case, &created, "distributionConfigurationArn");
        let prefix = format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:distribution-configuration/");
        assert!(
            arn.starts_with(&prefix),
            "case {:?}: expected an ARN of this Region's account under {prefix:?}, got {arn:?}",
            row.case
        );

        // It reads back while it is stored, so the refusals below report an ARN that resolved a
        // moment earlier.
        let (status, stored) = call_in(&router, REGION, "GET", &read_uri(&arn), None).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 reading it back, got {status} with {stored}",
            row.case
        );

        if row.updated {
            let replacement = json!([entry(REGION, row.name), entry(OTHER_REGION, row.name)]);
            let body = update_body(&arn, &format!("update-{}", row.name), replacement);
            let (status, updated) = call_in(
                &router,
                REGION,
                "PUT",
                "/UpdateDistributionConfiguration",
                Some(&body),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?}: expected the update to be accepted, got {status} with {updated}",
                row.case
            );
            let (status, after) = call_in(&router, REGION, "GET", &read_uri(&arn), None).await;
            assert_eq!(
                status, 200,
                "case {:?}: expected HTTP 200 after the update, got {status} with {after}",
                row.case
            );
            let targets = after
                .get("distributionConfiguration")
                .and_then(|configuration| configuration.get("distributions"))
                .and_then(Value::as_array)
                .map(Vec::len)
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: expected distributions in {after}",
                        row.case
                    )
                });
            assert_eq!(
                targets, 2,
                "case {:?}: expected the update's two target Regions, got {targets}",
                row.case
            );
        }

        let (status, deleted) = call_in(
            &router,
            REGION,
            "DELETE",
            &format!("/DeleteDistributionConfiguration?distributionConfigurationArn={arn}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from the delete, got {status} with {deleted}",
            row.case
        );

        // The two routes of the family whose whole subject is this ARN both report it as the
        // required resource it is.
        let expected = kind_sentence("DistributionConfiguration", &arn);
        let read_message = assert_reports_missing(
            &router,
            &format!("{}: the read after the delete", row.case),
            "GET",
            &read_uri(&arn),
            None,
            &expected,
        )
        .await;
        let update = update_body(
            &arn,
            &format!("after-{}", row.name),
            json!([entry(REGION, row.name)]),
        );
        assert_reports_missing(
            &router,
            &format!("{}: the update after the delete", row.case),
            "PUT",
            "/UpdateDistributionConfiguration",
            Some(&update),
            &expected,
        )
        .await;

        // A read writes nothing, so asking again answers the same sentence.
        let again = assert_reports_missing(
            &router,
            &format!("{}: the read repeated", row.case),
            "GET",
            &read_uri(&arn),
            None,
            &expected,
        )
        .await;
        assert_eq!(
            again, read_message,
            "case {:?}: expected the repeated read to carry {read_message:?}, got {again:?}",
            row.case
        );

        // The sentence's fixed text is the same for every row: strip the ARN out of it and what
        // is left is the template, the kind included.
        let skeleton = read_message.replace(arn.as_str(), "<arn>");
        let template = kind_sentence("DistributionConfiguration", "<arn>");
        assert_eq!(
            skeleton, template,
            "case {:?}: expected the fixed text {template:?}, got {skeleton:?}",
            row.case
        );
    }
}

/// RULE's boundary: the sentence is a fact of the ROUTE that looked the resource up, so the same
/// round trip over the sibling INFRASTRUCTURE configuration is reported by its own read with the
/// ARN alone, naming no kind.
#[tokio::test]
async fn a_deleted_infrastructure_configuration_is_reported_by_its_arn_alone() {
    let router = emulator();

    for name in ["round-trip-infra", "round_trip_infra_2"] {
        let (status, created) = call_in(
            &router,
            REGION,
            "PUT",
            "/CreateInfrastructureConfiguration",
            Some(&json!({
                "name": name,
                "clientToken": format!("infra-{name}"),
                "instanceProfileName": "EC2InstanceProfileForImageBuilder",
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected HTTP 200 from the create, got {status} with {created}"
        );
        let arn = text(name, &created, "infrastructureConfigurationArn");

        let read = format!("/GetInfrastructureConfiguration?infrastructureConfigurationArn={arn}");
        let (status, stored) = call_in(&router, REGION, "GET", &read, None).await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected HTTP 200 reading it back, got {status} with {stored}"
        );

        let (status, deleted) = call_in(
            &router,
            REGION,
            "DELETE",
            &format!("/DeleteInfrastructureConfiguration?infrastructureConfigurationArn={arn}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected HTTP 200 from the delete, got {status} with {deleted}"
        );

        let message = assert_reports_missing(
            &router,
            &format!("{name}: the read after the delete"),
            "GET",
            &read,
            None,
            &arn_sentence(&arn),
        )
        .await;
        let kind_naming = kind_sentence("InfrastructureConfiguration", &arn);
        assert_ne!(
            message, kind_naming,
            "case {name:?}: expected the read's own sentence, got the kind-naming one \
             {kind_naming:?}"
        );
    }
}
