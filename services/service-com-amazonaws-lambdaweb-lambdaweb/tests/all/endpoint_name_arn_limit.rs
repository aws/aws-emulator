// SPDX-License-Identifier: CC0-1.0

//! What a create SAYS when the `endpointName` it names its endpoint by is past the limit
//! the member's documentation states, driven over the wire through the same router the
//! emulator mounts.
//!
//! RULE, one level above the recorded case: **an endpoint name a create carries is
//! assembled into the endpoint's identity — its ARN under the function's own, which
//! carries the function name, the Region and the account — so a name past the documented
//! 64-character limit, though inside the modelled 1..256 bound, is refused as an invalid
//! endpoint ARN rather than as a member too long**: `ValidationException` (HTTP 400)
//! stating "The endpoint ARN <endpointName> with the function name <functionName>, the
//! region <region> and the account id <accountId> is invalid."
//!
//! Two bounds, therefore two different refusals, and this suite pins both halves:
//!
//! * past the MODELLED bound (256) the boundary validator reports its counted clause,
//!   naming the member path, the value and the maximum;
//! * past the documented 64-character limit but within that bound, the service's own
//!   stage reports the invalid endpoint ARN with the three identifiers it was assembled
//!   from, and at the limit itself the endpoint is created and reads back.
//!
//! The rows span what the rule generalises over: how far past the limit the name is,
//! which create path named it (the initial endpoint of `CreateWebFunction` and
//! `CreateWebFunctionEndpoint`), the endpoint's type, the function it would hang off and
//! the Region the call acts in. Every expected sentence is written out here — never taken
//! from the service's own helpers — so a case pins the wording a client reads.

use serde_json::{json, Value};

use super::web_function_lifecycle::{build_config, expected_arn, role_arn, Emulator, Reply};

/// The longest `endpointName` the service accepts, stated by the member's own
/// documentation beside the modelled bound: "The name can contain letters, numbers,
/// hyphens (-), and underscores (_), and can't begin or end with a hyphen or an
/// underscore. The name is limited to 64 characters in length." (source:
/// `smithy_query(query="doc", shape="EndpointConfig", member="endpointName")`).
const ENDPOINT_NAME_LIMIT: usize = 64;

/// The modelled `@length` maximum of `EndpointName` (source:
/// `smithy_query(query="shape", shape="EndpointName")`), which the boundary validator
/// enforces and reports in its counted clause.
const MODELLED_NAME_MAX: usize = 256;

/// A name of `chars` characters, legal in every other respect (letters only, so no
/// alphabet and no first/last-character clause is engaged).
fn name_of(chars: usize) -> String {
    "e".repeat(chars)
}

/// A `revisionConfig` good enough for a create that is refused for, or accepted despite,
/// the endpoint name — an endpoint serves at least one revision, so every create here
/// carries one.
fn revision_config(case: &str) -> Value {
    json!({
        "buildConfig": build_config("nodejs24.x", "demo-bucket", "app.zip", None),
        "serviceConfig": { "executionRoleArn": role_arn(case) },
    })
}

/// The `endpointConfig` / `CreateWebFunctionEndpoint` members a case asks for.
fn endpoint_body(endpoint_name: &str, endpoint_type: &str, regions: Option<&[&str]>) -> Value {
    let mut body = json!({
        "endpointName": endpoint_name,
        "endpointType": endpoint_type,
        "authType": "IamAuth",
    });
    if let Some(regions) = regions {
        body["regions"] = json!(regions);
    }
    body
}

/// `PUT /web-functions` with the function, its initial revision and its initial endpoint.
async fn create_with_initial_endpoint(
    emulator: &Emulator,
    region: &str,
    function_name: &str,
    endpoint: Value,
) -> Reply {
    emulator
        .send(
            "PUT",
            "/web-functions",
            region,
            Some(json!({
                "functionName": function_name,
                "revisionConfig": revision_config(function_name),
                "endpointConfig": endpoint,
            })),
        )
        .await
}

/// `PUT /web-functions` with the function and its initial revision alone.
async fn create_function(emulator: &Emulator, region: &str, function_name: &str) -> Reply {
    emulator
        .send(
            "PUT",
            "/web-functions",
            region,
            Some(json!({
                "functionName": function_name,
                "revisionConfig": revision_config(function_name),
            })),
        )
        .await
}

/// `PUT /web-functions/{functionName}/endpoints`.
async fn add_endpoint(
    emulator: &Emulator,
    region: &str,
    function_name: &str,
    endpoint: Value,
) -> Reply {
    emulator
        .send(
            "PUT",
            &format!("/web-functions/{function_name}/endpoints"),
            region,
            Some(endpoint),
        )
        .await
}

/// `GET /web-functions/{functionName}/endpoints/{endpointName}`.
async fn read_endpoint(
    emulator: &Emulator,
    region: &str,
    function_name: &str,
    endpoint_name: &str,
) -> Reply {
    emulator
        .send(
            "GET",
            &format!("/web-functions/{function_name}/endpoints/{endpoint_name}"),
            region,
            None,
        )
        .await
}

/// `POST /web-functions/{functionName}/list-endpoints`.
async fn list_endpoints(emulator: &Emulator, region: &str, function_name: &str) -> Reply {
    emulator
        .send(
            "POST",
            &format!("/web-functions/{function_name}/list-endpoints"),
            region,
            Some(json!({})),
        )
        .await
}

/// AWS's sentence for a name the service cannot assemble an endpoint ARN from: the name,
/// the function the endpoint would belong to, the Region and the account id. Written out
/// here rather than taken from the handler's helper, so a case pins the wording.
fn invalid_endpoint_arn_message(endpoint_name: &str, function_name: &str, region: &str) -> String {
    format!(
        "The endpoint ARN {endpoint_name} with the function name {function_name}, the region \
         {region} and the account id {account} is invalid.",
        account = engine::EMULATOR_ACCOUNT_ID
    )
}

/// The counted clause the boundary validator reports for a value past a `@length` maximum.
fn too_long_clause(value: &str, member_path: &str, max: usize) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member_path}' failed to satisfy \
         constraint: Member must have length less than or equal to {max}"
    )
}

/// Assert `reply` is the modelled `ValidationException` stating `expected`.
fn assert_refused(case: &str, reply: &Reply, expected: &str) {
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected HTTP 400, got {} with {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error(),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {:?}",
        reply.body
    );
    assert_eq!(
        reply.string("message").as_deref(),
        Some(expected),
        "case {case:?}: expected the message {expected:?}, got {:?}",
        reply.body
    );
}

/// Which create path named the endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Named {
    /// The initial endpoint `CreateWebFunction` creates from `endpointConfig`.
    WithTheFunction,
    /// An endpoint `CreateWebFunctionEndpoint` adds to a stored function.
    OnAStoredFunction,
}

/// One case of the rule: the endpoint a create names, and where it named it.
#[derive(Debug)]
struct Case {
    case: &'static str,
    region: &'static str,
    function_name: &'static str,
    name_length: usize,
    endpoint_type: &'static str,
    regions: Option<&'static [&'static str]>,
    named: Named,
}

/// Drive `case` and return the create's answer, having stored the function first where the
/// case adds the endpoint to one.
async fn refused_create(emulator: &Emulator, case: &Case, endpoint_name: &str) -> Reply {
    let body = endpoint_body(endpoint_name, case.endpoint_type, case.regions);
    match case.named {
        Named::WithTheFunction => {
            create_with_initial_endpoint(emulator, case.region, case.function_name, body).await
        }
        Named::OnAStoredFunction => {
            let created = create_function(emulator, case.region, case.function_name).await;
            assert_eq!(
                created.status,
                202,
                "case {:?}: the function the endpoint create addresses must exist, got {} with \
                 {:?}",
                case.case,
                created.status,
                created.body
            );
            add_endpoint(emulator, case.region, case.function_name, body).await
        }
    }
}

/// RULE: a name past the documented limit, within the modelled bound, is refused as an
/// invalid endpoint ARN naming the function, the Region and the account — on every create
/// path that NAMES an endpoint.
///
/// The rows span how far past the limit the name is (one character, and far beyond it, up
/// to the modelled maximum itself), which path named it, the endpoint's type, the function
/// it would hang off and the Region the call acts in.
#[tokio::test]
async fn a_name_past_the_documented_limit_is_refused_as_an_invalid_endpoint_arn() {
    let cases = [
        Case {
            case: "one character past the limit, with the function",
            region: "us-east-1",
            function_name: "arn-limit-initial",
            name_length: ENDPOINT_NAME_LIMIT + 1,
            endpoint_type: "HomeRegion",
            regions: None,
            named: Named::WithTheFunction,
        },
        Case {
            case: "two characters past the limit, in another Region",
            region: "eu-west-1",
            function_name: "arn-limit-other-region",
            name_length: ENDPOINT_NAME_LIMIT + 2,
            endpoint_type: "HomeRegion",
            regions: None,
            named: Named::WithTheFunction,
        },
        Case {
            case: "far past the limit, on a multi-Region endpoint",
            region: "us-west-2",
            function_name: "arn-limit-multi-region",
            name_length: 128,
            endpoint_type: "MultiRegion",
            regions: Some(&["eu-central-1"]),
            named: Named::WithTheFunction,
        },
        Case {
            case: "at the modelled maximum, with the function",
            region: "us-east-1",
            function_name: "arn-limit-modelled-max",
            name_length: MODELLED_NAME_MAX,
            endpoint_type: "HomeRegion",
            regions: None,
            named: Named::WithTheFunction,
        },
        Case {
            case: "one character past the limit, on a stored function",
            region: "us-east-1",
            function_name: "arn-limit-added",
            name_length: ENDPOINT_NAME_LIMIT + 1,
            endpoint_type: "HomeRegion",
            regions: None,
            named: Named::OnAStoredFunction,
        },
        Case {
            case: "far past the limit, added in another Region on a per-Region endpoint",
            region: "ap-southeast-2",
            function_name: "arn-limit-added-per-region",
            name_length: 200,
            endpoint_type: "PerRegion",
            regions: Some(&["ap-northeast-1"]),
            named: Named::OnAStoredFunction,
        },
    ];

    for case in cases {
        let emulator = Emulator::new();
        let endpoint_name = name_of(case.name_length);
        let reply = refused_create(&emulator, &case, &endpoint_name).await;
        assert_refused(
            case.case,
            &reply,
            &invalid_endpoint_arn_message(&endpoint_name, case.function_name, case.region),
        );

        // A refused create stores nothing: the function that would have carried the
        // initial endpoint does not exist, and the stored function carries no endpoint.
        match case.named {
            Named::WithTheFunction => {
                let read = emulator
                    .send(
                        "GET",
                        &format!("/web-functions/{}", case.function_name),
                        case.region,
                        None,
                    )
                    .await;
                assert_eq!(
                    read.status, 404,
                    "case {:?}: a refused create stores no function, got {} with {:?}",
                    case.case, read.status, read.body
                );
            }
            Named::OnAStoredFunction => {
                let listed = list_endpoints(&emulator, case.region, case.function_name).await;
                assert_eq!(
                    listed.status, 200,
                    "case {:?}: expected the stored function's endpoints, got {} with {:?}",
                    case.case, listed.status, listed.body
                );
                let endpoints = listed
                    .field("endpoints")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                assert!(
                    endpoints.is_empty(),
                    "case {:?}: a refused create stores no endpoint, got {:?}",
                    case.case,
                    listed.body
                );
            }
        }
    }
}

/// RULE's other half: the documented limit and the modelled bound are DISTINCT refusals.
/// At the limit the endpoint is created and reads back; one character past it the service
/// states the invalid endpoint ARN; past the modelled maximum the boundary validator
/// states its counted clause instead.
///
/// The rows sit at each published bound and one past it.
#[tokio::test]
async fn the_documented_limit_and_the_modelled_bound_are_distinct_refusals() {
    const FUNCTION: &str = "endpoint-name-bounds";
    const REGION: &str = "us-east-1";

    // (case, the name's length, the message the create is refused with, or `None` for a
    // create that is accepted)
    let rows: [(&str, usize, Option<String>); 4] = [
        ("at the documented limit", ENDPOINT_NAME_LIMIT, None),
        (
            "one character past the documented limit",
            ENDPOINT_NAME_LIMIT + 1,
            Some(invalid_endpoint_arn_message(
                &name_of(ENDPOINT_NAME_LIMIT + 1),
                FUNCTION,
                REGION,
            )),
        ),
        (
            "at the modelled maximum",
            MODELLED_NAME_MAX,
            Some(invalid_endpoint_arn_message(
                &name_of(MODELLED_NAME_MAX),
                FUNCTION,
                REGION,
            )),
        ),
        (
            "one character past the modelled maximum",
            MODELLED_NAME_MAX + 1,
            Some(too_long_clause(
                &name_of(MODELLED_NAME_MAX + 1),
                "endpointConfig.endpointName",
                MODELLED_NAME_MAX,
            )),
        ),
    ];

    for (case, length, refusal) in rows {
        let emulator = Emulator::new();
        let endpoint_name = name_of(length);
        let reply = create_with_initial_endpoint(
            &emulator,
            REGION,
            FUNCTION,
            endpoint_body(&endpoint_name, "HomeRegion", None),
        )
        .await;
        match refusal {
            Some(expected) => assert_refused(case, &reply, &expected),
            None => {
                assert_eq!(
                    reply.status, 202,
                    "case {case:?}: expected HTTP 202, got {} with {:?}",
                    reply.status, reply.body
                );
                // The accepted name is stored under that very name, reported by the
                // endpoint's own read with the ARN the service assembled from it.
                let read = read_endpoint(&emulator, REGION, FUNCTION, &endpoint_name).await;
                assert_eq!(
                    read.status, 200,
                    "case {case:?}: expected the created endpoint to read back, got {} with {:?}",
                    read.status, read.body
                );
                assert_eq!(
                    read.string("endpointName").as_deref(),
                    Some(endpoint_name.as_str()),
                    "case {case:?}: expected the endpoint to report its own name, got {:?}",
                    read.body
                );
                let expected_endpoint_arn = format!(
                    "{}/endpoint/{endpoint_name}",
                    expected_arn(REGION, FUNCTION)
                );
                assert_eq!(
                    read.string("endpointArn").as_deref(),
                    Some(expected_endpoint_arn.as_str()),
                    "case {case:?}: expected the endpoint ARN {expected_endpoint_arn:?}, got {:?}",
                    read.body
                );
            }
        }
    }
}

/// The two stages of the name rule, in order: what a name may BE is decided first, so a
/// name that is ALSO past the documented limit is still refused for the clause of the
/// member it broke — the limit is only reached by a name the service would otherwise
/// assemble into an ARN.
///
/// The rows span the clauses the member states: its alphabet, and the characters a name
/// may not begin or end with.
#[tokio::test]
async fn a_name_outside_the_alphabet_is_refused_for_that_clause_first() {
    // (case, the name, the clause it earns)
    let rows: [(&str, String, &str); 4] = [
        (
            "a character outside the alphabet, within the limit",
            format!("{}!", name_of(8)),
            "Member must contain only letters, numbers, hyphens (-) and underscores (_): \
             endpointName",
        ),
        (
            "a character outside the alphabet, past the limit",
            format!("{}!", name_of(ENDPOINT_NAME_LIMIT)),
            "Member must contain only letters, numbers, hyphens (-) and underscores (_): \
             endpointName",
        ),
        (
            "beginning with an underscore, within the limit",
            format!("_{}", name_of(8)),
            "Member must not begin or end with a hyphen (-) or an underscore (_): endpointName",
        ),
        (
            "ending with a hyphen, past the limit",
            format!("{}-", name_of(ENDPOINT_NAME_LIMIT + 4)),
            "Member must not begin or end with a hyphen (-) or an underscore (_): endpointName",
        ),
    ];

    for (case, endpoint_name, expected) in rows {
        let emulator = Emulator::new();
        let reply = create_with_initial_endpoint(
            &emulator,
            "us-east-1",
            "endpoint-name-form",
            endpoint_body(&endpoint_name, "HomeRegion", None),
        )
        .await;
        assert_refused(case, &reply, expected);
    }
}
