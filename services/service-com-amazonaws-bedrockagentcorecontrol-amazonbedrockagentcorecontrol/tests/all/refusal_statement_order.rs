// SPDX-License-Identifier: CC0-1.0

//! The ORDER this control plane states a constraint refusal in, end to end over HTTP: the
//! order the clauses about ONE member are stated in, and the order an enum clause enumerates
//! a type's values in.
//!
//! `tests/all/validation_message_rendering.rs` is the suite for WHICH clauses a refusal
//! states and `tests/all/validation_value_half.rs` for what each quotes; this one is for the
//! two orders, which no clause of its own shows. Both rules are read off
//! `src/service/validation.rs` (rules 1 and 7) and both are properties of this ENDPOINT
//! rather than of any one operation, so the rows span several families and several types:
//!
//! 1. A MEMBER'S BROKEN RULES are stated in the order the BACKEND serving the operation
//!    states them, which this endpoint reads off the RESOURCE the operation addresses — the
//!    literal segments of its URI, one level deeper than the family its echo policy and its
//!    clause form are read off, because one endpoint fronts several AgentCore services and
//!    two resources of ONE family can be served by two of them. The gateway's rate limits,
//!    and the branch name of a configuration bundle, state the `@length` FLOOR a value broke
//!    first, then the `@pattern` the value had to match, then every other requirement — the
//!    `@length` CEILING included — whatever order the validating walk ran the checks in; the
//!    `/payments` resources, the gateway's RULES (a sibling of its rate limits under one
//!    family) and the agent runtimes state the `@length` BOUND the value broke, its ceiling as
//!    much as its floor, ahead of the expression. The rows span four families, both halves of
//!    the window, a member bound to a path label, to a query
//!    string and to the body, a value whose characters the expression admits and one whose
//!    characters it does not, and a member broken by one rule alone: the order is the serving
//!    BACKEND's, not a property of the member, the shape it targets or the
//!    classes the value broke.
//! 2. AN ENUM CLAUSE ENUMERATES a type's values in the order this endpoint's own table of
//!    them is walked, which is not the order the shipped snapshot declares them in — and it
//!    is derived from the values themselves, so a type whose declaration order the table
//!    happens to agree with is enumerated exactly as declared.
//!
//! Sources: `smithy_query(query="operation", operation="GetGatewayRateLimit,\
//! DeleteGatewayRateLimit,UpdateGatewayRateLimit,GetGatewayRule,DeleteGatewayRule,\
//! UpdateGatewayRule,GetAgentRuntime,GetConfigurationBundle,CreateDataset,\
//! CreatePaymentManager,CreateGateway,UpdateAgentInsightStore")` for every route, member and
//! constraint asserted, and `smithy_query(query="shape", shape="DatasetSchemaType,\
//! PaymentsAuthorizerType,AuthorizerType,AgentInsightStoreEnablementStatus")` for the values
//! each enumerated type declares.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region the rows sign for.
const REGION: &str = "us-east-1";

/// A `gatewayIdentifier` inside `GatewayIdentifier`'s `@pattern`
/// `^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$`, for the rows whose offending member is the rate
/// limit's own id. No gateway is created under it: the centralized constraint walk answers
/// ahead of every handler, so what a row reads is the clause and not a lookup.
const VALID_GATEWAY_ID: &str = "probegateway-abcdefghij";

/// A `bundleId` inside `ConfigurationBundleId`'s `@pattern`
/// `^[a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}$`, for the rows whose offending member is
/// the branch name.
const VALID_BUNDLE_ID: &str = "bundle-abcdefghij";

/// A `roleArn` inside `RoleArn`'s `@pattern`, for the rows that must carry one.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/ProbeRole";

/// `GatewayRateLimitId`'s modelled `@length` bounds and `@pattern`
/// (`smithy_query(query="operation", operation="GetGatewayRateLimit")`).
const RATE_LIMIT_ID_MIN: usize = 2;
const RATE_LIMIT_ID_MAX: usize = 64;
const RATE_LIMIT_ID_PATTERN: &str = r"^[a-zA-Z0-9][a-zA-Z0-9\-_\.]{0,62}[a-zA-Z0-9]$";

/// `BranchName`'s modelled `@length` bounds and `@pattern`
/// (`smithy_query(query="operation", operation="GetConfigurationBundle")`).
const BRANCH_NAME_MIN: usize = 1;
const BRANCH_NAME_MAX: usize = 128;
const BRANCH_NAME_PATTERN: &str = "^[a-zA-Z][a-zA-Z0-9_/-]{0,127}$";

/// `PaymentManagerName`'s modelled `@length` bounds and `@pattern`
/// (`smithy_query(query="operation", operation="CreatePaymentManager")`).
const MANAGER_NAME_MIN: usize = 1;
const MANAGER_NAME_MAX: usize = 48;
const MANAGER_NAME_PATTERN: &str = "^[a-zA-Z][a-zA-Z0-9]{0,47}$";

/// `GatewayRuleId`'s modelled `@length` window — a single length, its floor and its ceiling
/// alike — and its `@pattern`
/// (`smithy_query(query="operation", operation="GetGatewayRule")`).
const RULE_ID_LENGTH: usize = 36;
const RULE_ID_PATTERN: &str =
    "^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$";

/// `AgentRuntimeVersion`'s modelled `@length` bounds and `@pattern`
/// (`smithy_query(query="operation", operation="GetAgentRuntime")`), carried by a member
/// bound to the QUERY STRING rather than to a path label or the body.
const RUNTIME_VERSION_MAX: usize = 5;
const RUNTIME_VERSION_PATTERN: &str = "^([1-9][0-9]{0,4})$";

/// An `agentRuntimeId` inside `AgentRuntimeId`'s `@pattern`
/// `^[a-zA-Z][a-zA-Z0-9_]{0,99}-[a-zA-Z0-9]{10}$`, for the rows whose offending member is
/// the runtime's version. No runtime is created under it: the centralized constraint walk
/// answers ahead of every handler, so what a row reads is the clause and not a lookup.
const VALID_RUNTIME_ID: &str = "probeRuntime-abcdefghij";

/// A `ruleId` ONE character past `GatewayRuleId`'s single modelled length: every character
/// is one the expression admits and the groups are its own, so the expression rejects it
/// only because the value carries one character too many — which is why the two clauses are
/// about one value.
const OVER_LONG_RULE_ID: &str = "00000000-0000-4000-8000-0000000000000";

/// A `ruleId` one character SHORT of that length, the other half of the window.
const TOO_SHORT_RULE_ID: &str = "0000000-0000-4000-8000-000000000000";

/// One answer: the status, the `x-amzn-errortype` header and the `message` the body carries.
struct Answer {
    status: u16,
    error_type: String,
    message: String,
}

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    crate::authorized_signing_identity::given_authorized_caller(&engine);
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service, signed as the principal the access
/// decision this endpoint takes ahead of validation allows — so every row reads the clause
/// the OPERATION words.
fn authorization() -> String {
    let key = crate::authorized_signing_identity::AUTHORIZED_KEY_ID;
    format!(
        "AWS4-HMAC-SHA256 Credential={key}/20260101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> Answer {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.us-east-1.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    Answer {
        status: response.status().as_u16(),
        error_type,
        message: parsed
            .pointer("/message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    }
}

/// Assert the status and the error code every constraint refusal of this service carries.
fn assert_refused(answer: &Answer, case: &str) {
    assert_eq!(
        (answer.status, answer.error_type.as_str()),
        (400, "ValidationException"),
        "case {case:?}: a value outside its modelled constraints is refused 400 \
         ValidationException, got {} {:?} with {:?}",
        answer.status,
        answer.error_type,
        answer.message
    );
}

/// How a `@length` minimum reads as a requirement.
fn min_length(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// How a `@length` maximum reads as a requirement.
fn max_length(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// How a `@pattern` reads as a requirement: the expression WITHOUT the whole-value anchors
/// the model spells it with, which is the rendering `tests/all/validation_value_half.rs`
/// owns the rule for.
fn pattern(modelled: &str) -> String {
    let unanchored = modelled
        .strip_prefix('^')
        .and_then(|rest| rest.strip_suffix('$'))
        .expect("every modelled pattern below is anchored at both ends");
    format!("Member must satisfy regular expression pattern: {unanchored}")
}

/// Whether the family serving a row quotes the value the member held.
#[derive(Debug, Clone, Copy)]
enum Echo {
    /// `/gateways`, `/runtimes` and `/payments`: the clause quotes the submitted value.
    Submitted,
    /// `/configuration-bundles` and `/datasets`: the clause states the member and the
    /// requirement alone.
    Suppressed,
}

impl Echo {
    /// The subject a clause of this family opens with for `submitted`.
    fn subject(self, submitted: &str) -> String {
        match self {
            Self::Submitted => format!("Value '{submitted}'"),
            Self::Suppressed => "Value".to_string(),
        }
    }
}

/// The whole `message` a refusal states: the count, then one clause per requirement, in the
/// order the row expects them.
fn expected_message(echo: Echo, submitted: &str, member: &str, requirements: &[String]) -> String {
    let clauses: Vec<String> = requirements
        .iter()
        .map(|requirement| {
            format!(
                "{} at '{member}' failed to satisfy constraint: {requirement}",
                echo.subject(submitted)
            )
        })
        .collect();
    let detected = if clauses.len() == 1 {
        "1 validation error detected".to_string()
    } else {
        format!("{} validation errors detected", clauses.len())
    };
    format!("{detected}: {}", clauses.join("; "))
}

/// One refused request: the route it addresses, the member it breaks and the requirements
/// its clauses must state, in order.
struct OrderRow {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    /// The member path every clause of this row names.
    member: &'static str,
    /// What the request put in that member.
    submitted: String,
    /// Whether this row's family quotes that value.
    echo: Echo,
    /// The requirements the clauses state, in the order the refusal must state them.
    requirements: Vec<String>,
}

/// An `UpdateGatewayRateLimit` body whose `entries` are inside `LimitEntries`'
/// `@length(1, 1000)` and whose rate is inside `RateConfig`'s `@range(0, 10000000)`, so a row
/// observes the one member it is about.
fn rate_limit_update_body() -> Value {
    json!({
        "entries": [{
            "dimensions": {"targetName": "orders"},
            "requests": [{"rate": 25.0, "period": "second"}],
        }],
    })
}

/// RULE 1: the clauses about ONE member are stated in the order the BACKEND serving the
/// operation states them — the gateway's rate limits and the configuration bundles with the
/// `@length` FLOOR that member's value broke ahead of the `@pattern` the same value broke and
/// every other requirement (the `@length` CEILING included) behind the expression, and the
/// `/payments` resources, the gateway's RULES and the agent runtimes with the bound the value
/// broke ahead of it — across four resource families, a
/// family
/// that quotes the
/// submitted value and one that does not, a member bound to a path label, to the query
/// string and to the body, both halves of the `@length` window, and a member broken by one
/// rule alone.
#[tokio::test]
async fn a_members_broken_rules_are_stated_in_the_order_its_backend_states_them() {
    // One id past `GatewayRateLimitId`'s ceiling: every character is one the expression
    // admits, so the expression rejects it only because its own quantifier bounds the value
    // to the same ceiling — which is why the two clauses are about one value.
    let over_long_id = "r".repeat(RATE_LIMIT_ID_MAX + 1);
    // Far past it, and ending in a character the expression's last class excludes.
    let far_past_id = format!("{}-", "r".repeat(RATE_LIMIT_ID_MAX * 3));
    // Below the floor, which the expression cannot admit either: no value shorter than two
    // characters matches an expression whose own shortest match is two.
    let short_id = "-".to_string();
    let over_long_branch = "b".repeat(BRANCH_NAME_MAX + 1);
    let digit_led_branch = format!("9{}", "b".repeat(BRANCH_NAME_MAX));
    // The same situation in a family that answers off another backend: one character past
    // `PaymentManagerName`'s ceiling, every character admitted.
    let over_long_manager_name = format!("p{}", "x".repeat(MANAGER_NAME_MAX));
    // A version past `AgentRuntimeVersion`'s ceiling whose characters the expression admits,
    // and one whose characters it does not admit at all.
    let over_long_version = "1".repeat(RUNTIME_VERSION_MAX + 1);
    let unnumbered_version = "DEFAULT";

    let rows: Vec<OrderRow> = vec![
        OrderRow {
            case: "DeleteGatewayRateLimit, an id past its ceiling the expression also rejects",
            method: "DELETE",
            uri: format!("/gateways/{VALID_GATEWAY_ID}/rate-limits/{over_long_id}"),
            body: None,
            member: "rateLimitId",
            submitted: over_long_id.clone(),
            echo: Echo::Submitted,
            requirements: vec![
                pattern(RATE_LIMIT_ID_PATTERN),
                max_length(RATE_LIMIT_ID_MAX),
            ],
        },
        OrderRow {
            case: "GetGatewayRateLimit, the same id on the read route",
            method: "GET",
            uri: format!("/gateways/{VALID_GATEWAY_ID}/rate-limits/{over_long_id}"),
            body: None,
            member: "rateLimitId",
            submitted: over_long_id.clone(),
            echo: Echo::Submitted,
            requirements: vec![
                pattern(RATE_LIMIT_ID_PATTERN),
                max_length(RATE_LIMIT_ID_MAX),
            ],
        },
        OrderRow {
            case: "UpdateGatewayRateLimit, the same id with a body the model accepts",
            method: "PATCH",
            uri: format!("/gateways/{VALID_GATEWAY_ID}/rate-limits/{over_long_id}"),
            body: Some(rate_limit_update_body()),
            member: "rateLimitId",
            submitted: over_long_id.clone(),
            echo: Echo::Submitted,
            requirements: vec![
                pattern(RATE_LIMIT_ID_PATTERN),
                max_length(RATE_LIMIT_ID_MAX),
            ],
        },
        OrderRow {
            case: "GetGatewayRateLimit, an id far past the ceiling and outside the last class",
            method: "GET",
            uri: format!("/gateways/{VALID_GATEWAY_ID}/rate-limits/{far_past_id}"),
            body: None,
            member: "rateLimitId",
            submitted: far_past_id.clone(),
            echo: Echo::Submitted,
            requirements: vec![
                pattern(RATE_LIMIT_ID_PATTERN),
                max_length(RATE_LIMIT_ID_MAX),
            ],
        },
        OrderRow {
            // The other half of the window: the FLOOR, which this order states ahead of the
            // expression, where the ceiling above it is stated behind the expression.
            case: "DeleteGatewayRateLimit, an id below its floor the expression also rejects",
            method: "DELETE",
            uri: format!("/gateways/{VALID_GATEWAY_ID}/rate-limits/{short_id}"),
            body: None,
            member: "rateLimitId",
            submitted: short_id.clone(),
            echo: Echo::Submitted,
            requirements: vec![
                min_length(RATE_LIMIT_ID_MIN),
                pattern(RATE_LIMIT_ID_PATTERN),
            ],
        },
        OrderRow {
            // One rule alone: the order states the clauses a refusal has, and invents none.
            case: "GetGatewayRateLimit, an id inside its window and outside its expression",
            method: "GET",
            uri: format!("/gateways/{VALID_GATEWAY_ID}/rate-limits/-ab"),
            body: None,
            member: "rateLimitId",
            submitted: "-ab".to_string(),
            echo: Echo::Submitted,
            requirements: vec![pattern(RATE_LIMIT_ID_PATTERN)],
        },
        OrderRow {
            case: "GetConfigurationBundle, a branch past its ceiling, in a value-less family",
            method: "GET",
            uri: format!(
                "/configuration-bundles/{VALID_BUNDLE_ID}?branchName={over_long_branch}"
            ),
            body: None,
            member: "branchName",
            submitted: over_long_branch.clone(),
            echo: Echo::Suppressed,
            requirements: vec![pattern(BRANCH_NAME_PATTERN), max_length(BRANCH_NAME_MAX)],
        },
        OrderRow {
            case: "GetConfigurationBundle, a branch past its ceiling that also starts wrong",
            method: "GET",
            uri: format!(
                "/configuration-bundles/{VALID_BUNDLE_ID}?branchName={digit_led_branch}"
            ),
            body: None,
            member: "branchName",
            submitted: digit_led_branch.clone(),
            echo: Echo::Suppressed,
            requirements: vec![pattern(BRANCH_NAME_PATTERN), max_length(BRANCH_NAME_MAX)],
        },
        OrderRow {
            case: "GetConfigurationBundle, an empty branch, below its floor and outside it",
            method: "GET",
            uri: format!("/configuration-bundles/{VALID_BUNDLE_ID}?branchName="),
            body: None,
            member: "branchName",
            submitted: String::new(),
            echo: Echo::Suppressed,
            requirements: vec![min_length(BRANCH_NAME_MIN), pattern(BRANCH_NAME_PATTERN)],
        },
        OrderRow {
            // Another backend of the same `/gateways` family, and a member whose `@length`
            // declares ONE admissible length: one character past it.
            case: "GetGatewayRule, a rule id one character past its single modelled length",
            method: "GET",
            uri: format!("/gateways/{VALID_GATEWAY_ID}/rules/{OVER_LONG_RULE_ID}"),
            body: None,
            member: "ruleId",
            submitted: OVER_LONG_RULE_ID.to_string(),
            echo: Echo::Submitted,
            requirements: vec![max_length(RULE_ID_LENGTH), pattern(RULE_ID_PATTERN)],
        },
        OrderRow {
            case: "DeleteGatewayRule, the same rule id on the delete route",
            method: "DELETE",
            uri: format!("/gateways/{VALID_GATEWAY_ID}/rules/{OVER_LONG_RULE_ID}"),
            body: None,
            member: "ruleId",
            submitted: OVER_LONG_RULE_ID.to_string(),
            echo: Echo::Submitted,
            requirements: vec![max_length(RULE_ID_LENGTH), pattern(RULE_ID_PATTERN)],
        },
        OrderRow {
            case: "UpdateGatewayRule, the same rule id with a body the model accepts",
            method: "PATCH",
            uri: format!("/gateways/{VALID_GATEWAY_ID}/rules/{OVER_LONG_RULE_ID}"),
            body: Some(json!({"priority": 10})),
            member: "ruleId",
            submitted: OVER_LONG_RULE_ID.to_string(),
            echo: Echo::Submitted,
            requirements: vec![max_length(RULE_ID_LENGTH), pattern(RULE_ID_PATTERN)],
        },
        OrderRow {
            // The floor of that same single-length window, one character short.
            case: "GetGatewayRule, a rule id one character short of that length",
            method: "GET",
            uri: format!("/gateways/{VALID_GATEWAY_ID}/rules/{TOO_SHORT_RULE_ID}"),
            body: None,
            member: "ruleId",
            submitted: TOO_SHORT_RULE_ID.to_string(),
            echo: Echo::Submitted,
            requirements: vec![min_length(RULE_ID_LENGTH), pattern(RULE_ID_PATTERN)],
        },
        OrderRow {
            // A member bound to the QUERY STRING, whose value the expression excludes on its
            // characters and not only on its length.
            case: "GetAgentRuntime, a version past its ceiling the expression never admits",
            method: "GET",
            uri: format!("/runtimes/{VALID_RUNTIME_ID}/?version={unnumbered_version}"),
            body: None,
            member: "agentRuntimeVersion",
            submitted: unnumbered_version.to_string(),
            echo: Echo::Submitted,
            requirements: vec![
                max_length(RUNTIME_VERSION_MAX),
                pattern(RUNTIME_VERSION_PATTERN),
            ],
        },
        OrderRow {
            // The same member, a value the expression admits every character of.
            case: "GetAgentRuntime, a numeric version one digit past its ceiling",
            method: "GET",
            uri: format!("/runtimes/{VALID_RUNTIME_ID}/?version={over_long_version}"),
            body: None,
            member: "agentRuntimeVersion",
            submitted: over_long_version.clone(),
            echo: Echo::Submitted,
            requirements: vec![
                max_length(RUNTIME_VERSION_MAX),
                pattern(RUNTIME_VERSION_PATTERN),
            ],
        },
        OrderRow {
            // A family that answers off ANOTHER backend, which states the bound the value
            // broke ahead of the expression.
            case: "CreatePaymentManager, a name past its ceiling the expression also rejects",
            method: "POST",
            uri: "/payments/managers".to_string(),
            body: Some(json!({
                "name": over_long_manager_name,
                "authorizerType": "AWS_IAM",
                "roleArn": ROLE_ARN,
            })),
            member: "name",
            submitted: over_long_manager_name.clone(),
            echo: Echo::Submitted,
            requirements: vec![
                max_length(MANAGER_NAME_MAX),
                pattern(MANAGER_NAME_PATTERN),
            ],
        },
        OrderRow {
            // And its FLOOR, which that backend states ahead of the expression too.
            case: "CreatePaymentManager, an empty name, below its floor and outside it",
            method: "POST",
            uri: "/payments/managers".to_string(),
            body: Some(json!({
                "name": "",
                "authorizerType": "AWS_IAM",
                "roleArn": ROLE_ARN,
            })),
            member: "name",
            submitted: String::new(),
            echo: Echo::Submitted,
            requirements: vec![
                min_length(MANAGER_NAME_MIN),
                pattern(MANAGER_NAME_PATTERN),
            ],
        },
    ];

    let router = router();
    for row in rows {
        let case = row.case;
        let answer = send(&router, row.method, &row.uri, row.body.as_ref()).await;
        assert_refused(&answer, case);
        let expected = expected_message(row.echo, &row.submitted, row.member, &row.requirements);
        assert_eq!(
            answer.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message
        );
    }
}

/// `ClientToken`'s modelled `@length` bounds and `@pattern`
/// (`smithy_query(query="operation", operation="CreatePaymentManager")`), carried by a member
/// of the request BODY.
const CLIENT_TOKEN_MIN: usize = 33;
const CLIENT_TOKEN_PATTERN: &str = "^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}$";

/// The requirements a refusal stated about `member`, in the order it stated them: each clause
/// read back down to the requirement behind the constraint marker, so only the ORDER is read.
fn requirements_at(message: &str, member: &str) -> Vec<String> {
    let needle = format!(" at '{member}' ");
    message
        .split("; ")
        .filter(|clause| clause.contains(&needle))
        .filter_map(|clause| {
            clause
                .split_once("failed to satisfy constraint: ")
                .map(|(_, requirement)| requirement.to_owned())
        })
        .collect()
}

/// RULE 1 over ONE refusal that carries both halves of the window at once, on a backend that
/// states the `@length` bound a value broke ahead of the expression: the member past its
/// ceiling states that ceiling first and the expression behind it, and the member under its
/// floor states the floor first and the expression behind it.
///
/// Both members are of one request, refused by one walk, so the order is a property of
/// neither the request nor the order the walk ran the checks in — it is the place of each
/// requirement among one member's clauses, as the serving backend states them.
#[tokio::test]
async fn one_refusal_states_each_length_bound_at_its_own_place_around_the_expression() {
    // One character past `PaymentManagerName`'s ceiling, every character admitted: the
    // expression rejects it only because its own quantifier bounds the value to that ceiling.
    let over_long_name = format!("p{}", "x".repeat(MANAGER_NAME_MAX));
    let router = router();
    let answer = send(
        &router,
        "POST",
        "/payments/managers",
        Some(&json!({
            "name": over_long_name,
            "authorizerType": "AWS_IAM",
            "roleArn": ROLE_ARN,
            // Below `ClientToken`'s floor, and outside an expression no empty value matches.
            "clientToken": "",
        })),
    )
    .await;
    assert_refused(&answer, "a name past its ceiling beside a token below its floor");

    let rows: [(&str, &str, Vec<String>); 2] = [
        (
            "the member past its ceiling: the ceiling, then the expression",
            "name",
            vec![
                max_length(MANAGER_NAME_MAX),
                pattern(MANAGER_NAME_PATTERN),
            ],
        ),
        (
            "the member under its floor: the floor, then the expression",
            "clientToken",
            vec![
                min_length(CLIENT_TOKEN_MIN),
                pattern(CLIENT_TOKEN_PATTERN),
            ],
        ),
    ];

    for (case, member, expected) in rows {
        let actual = requirements_at(&answer.message, member);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the clauses at {member:?} in that order, got {actual:?} \
             in {:?}",
            answer.message
        );
    }
}

/// RULE 1's KEY: the order is the serving backend's, named by the RESOURCE the operation
/// addresses rather than by the family its first URI segment names — so two resources of ONE
/// family are ordered differently, the gateway's rules stating the `@length` ceiling ahead of
/// the expression and its rate limits stating it behind.
///
/// The two requests are the same situation on the same family, one route segment apart: a
/// path-label identifier ONE character past its `@length` ceiling, every character of it one
/// the member's own expression admits, so each refusal carries exactly the two clauses and
/// only their order can differ. The rows also assert the two orders are not the same, which is
/// what no rule over the family, the member or the classes the value broke could produce.
#[tokio::test]
async fn two_resources_of_one_family_state_one_members_clauses_in_their_own_orders() {
    // One past `GatewayRateLimitId`'s ceiling, inside every class its expression admits.
    let over_long_rate_limit_id = "r".repeat(RATE_LIMIT_ID_MAX + 1);

    let rows: [(&str, String, &str, &str, Vec<String>); 2] = [
        (
            "the gateway's rules: the ceiling, then the expression",
            format!("/gateways/{VALID_GATEWAY_ID}/rules/{OVER_LONG_RULE_ID}"),
            "ruleId",
            OVER_LONG_RULE_ID,
            vec![max_length(RULE_ID_LENGTH), pattern(RULE_ID_PATTERN)],
        ),
        (
            "the gateway's rate limits: the expression, then the ceiling",
            format!("/gateways/{VALID_GATEWAY_ID}/rate-limits/{over_long_rate_limit_id}"),
            "rateLimitId",
            over_long_rate_limit_id.as_str(),
            vec![
                pattern(RATE_LIMIT_ID_PATTERN),
                max_length(RATE_LIMIT_ID_MAX),
            ],
        ),
    ];

    let router = router();
    let mut stated_orders: Vec<Vec<String>> = Vec::new();
    for (case, uri, member, submitted, expected) in &rows {
        let answer = send(&router, "GET", uri, None).await;
        assert_refused(&answer, case);
        let actual = requirements_at(&answer.message, member);
        assert_eq!(
            &actual, expected,
            "case {case:?}: expected the clauses at {member:?} in that order for {submitted:?}, \
             got {actual:?} in {:?}",
            answer.message
        );
        // Each requirement read down to the CLASS it is about, so the two rows' orders are
        // comparable across their different members, bounds and expressions.
        stated_orders.push(
            actual
                .iter()
                .map(|requirement| {
                    requirement
                        .split_once("regular expression")
                        .map_or_else(|| "length".to_owned(), |_| "expression".to_owned())
                })
                .collect(),
        );
    }
    assert_ne!(
        stated_orders[0], stated_orders[1],
        "case \"two resources of one family\": the two backends must not state one member's \
         clauses in the same order, got {stated_orders:?}"
    );
}

/// One refused request whose member carries a value outside an enumerated type.
struct ValueSetRow {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    member: &'static str,
    /// The value submitted, which no value of the type is.
    submitted: &'static str,
    echo: Echo,
    /// The values the clause must enumerate, in the order it must enumerate them.
    enumerated: &'static [&'static str],
}

/// RULE 7: an enum clause enumerates the type's values in the order this endpoint's own
/// table of them is walked — over four types of four different families, spanning a
/// two-value set, a three-value set, a four-value set, and a type whose declaration order
/// that table agrees with.
#[tokio::test]
async fn an_enum_clause_enumerates_the_value_set_in_this_endpoints_own_order() {
    let rows: Vec<ValueSetRow> = vec![
        ValueSetRow {
            // `DatasetSchemaType` is declared PREDEFINED, SIMULATED, THIRD_PARTY and
            // enumerated with the SIMULATED schema first.
            case: "CreateDataset, a schema type outside the modelled set",
            method: "POST",
            uri: "/datasets".to_string(),
            body: Some(json!({
                "datasetName": "probeDataset",
                "schemaType": "NOT_A_SCHEMA_TYPE",
            })),
            member: "schemaType",
            submitted: "NOT_A_SCHEMA_TYPE",
            echo: Echo::Suppressed,
            enumerated: &[
                "AGENTCORE_EVALUATION_SIMULATED_V1",
                "AGENTCORE_EVALUATION_PREDEFINED_V1",
                "THIRD_PARTY_EVALUATION_V1",
            ],
        },
        ValueSetRow {
            // `PaymentsAuthorizerType` is declared CUSTOM_JWT, AWS_IAM and enumerated the
            // other way round.
            case: "CreatePaymentManager, an authorizer type outside the modelled set",
            method: "POST",
            uri: "/payments/managers".to_string(),
            body: Some(json!({
                "name": "probeManager",
                "authorizerType": "API_KEY",
                "roleArn": ROLE_ARN,
            })),
            member: "authorizerType",
            submitted: "API_KEY",
            echo: Echo::Submitted,
            enumerated: &["AWS_IAM", "CUSTOM_JWT"],
        },
        ValueSetRow {
            case: "CreatePaymentManager, a wrong case of a value the type declares",
            method: "POST",
            uri: "/payments/managers".to_string(),
            body: Some(json!({
                "name": "probeManager",
                "authorizerType": "aws_iam",
                "roleArn": ROLE_ARN,
            })),
            member: "authorizerType",
            submitted: "aws_iam",
            echo: Echo::Submitted,
            enumerated: &["AWS_IAM", "CUSTOM_JWT"],
        },
        ValueSetRow {
            // The gateway plane's own `AuthorizerType`, declared CUSTOM_JWT, AWS_IAM, NONE,
            // AUTHENTICATE_ONLY: four values, enumerated in neither that order nor sorted.
            case: "CreateGateway, a four-value authorizer type outside the modelled set",
            method: "POST",
            uri: "/gateways/".to_string(),
            body: Some(json!({
                "name": "probe-gateway",
                "roleArn": ROLE_ARN,
                "authorizerType": "API_KEY",
            })),
            member: "authorizerType",
            submitted: "API_KEY",
            echo: Echo::Submitted,
            enumerated: &["AWS_IAM", "AUTHENTICATE_ONLY", "NONE", "CUSTOM_JWT"],
        },
        ValueSetRow {
            // A type the table happens to walk in its declared order, which is what keeps
            // the rule a derivation rather than a re-sort of every set.
            case: "UpdateAgentInsightStore, a type enumerated exactly as declared",
            method: "PUT",
            uri: "/agent-insight-stores/probe-store".to_string(),
            body: Some(json!({"enablementStatus": "PAUSED"})),
            member: "enablementStatus",
            submitted: "PAUSED",
            echo: Echo::Suppressed,
            enumerated: &["ENABLED", "DISABLED"],
        },
    ];

    let router = router();
    for row in rows {
        let case = row.case;
        let answer = send(&router, row.method, &row.uri, row.body.as_ref()).await;
        assert_refused(&answer, case);
        let requirement = format!(
            "Member must satisfy enum value set: [{}]",
            row.enumerated.join(", ")
        );
        let expected = expected_message(row.echo, row.submitted, row.member, &[requirement]);
        assert_eq!(
            answer.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message
        );
    }
}
