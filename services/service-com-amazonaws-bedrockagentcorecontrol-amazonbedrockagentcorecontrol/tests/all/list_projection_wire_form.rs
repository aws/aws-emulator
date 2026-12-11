// SPDX-License-Identifier: CC0-1.0

//! The wire form of what this service's LIST projections and the reads beside them report,
//! and the guardrail providers a policy engine carries.
//!
//! Three rules are under test, each read off the Smithy model or the documented semantics
//! rather than off any one recorded value:
//!
//! 1. Every read of a policy engine reports its guardrail providers, and that map always
//!    carries the BUILT-IN provider: "The guardrail providers registered on this policy
//!    engine, keyed by provider ID, including the built-in `BedrockGuardrails` provider"
//!    (`smithy_query(query="doc",shape="PolicyEngine",
//!    member="policyInformationProviderConfiguration")`), while a request may register only
//!    third-party providers — "Amazon Bedrock Guardrails (`BedrockGuardrails`) is a built-in
//!    provider on every policy engine. You can't include it in this map"
//!    (`smithy_query(query="doc",shape="CreatePolicyEngineRequest",
//!    member="policyInformationProviderConfiguration")`, and the same sentence on
//!    `UpdatePolicyEngineRequest`). So the built-in entry is on every engine, with the
//!    checks it offers, whatever the request registered, and naming it in a request is
//!    refused.
//! 2. A member whose target carries `@timestampFormat("date-time")` is serialized on
//!    restJson1 as an RFC 3339 / ISO-8601 STRING — never restJson1's default epoch-seconds
//!    number — on a LIST entry exactly as on the read of the same resource, since the form
//!    is the member's and not the operation's.
//! 3. A member targeting a plain `smithy.api#Timestamp` keeps restJson1's default form, an
//!    epoch-seconds NUMBER, and AWS reports at most millisecond precision in it, so a value
//!    carrying more fractional digits than three is a number no client could round-trip.
//!
//! The rows differ along what each rule generalises over: the providers an engine was
//! created with and the Region it was created in, the operation and shape a timestamp member
//! is reported on, and how many resources the listing pages over.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_smithy_schema::traits::TimestampFormat;
use aws_smithy_schema::Schema;
use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::ops::types::{
    AgentRuntimeEndpoint, CreateGatewayRuleOutput, GatewayRuleDetail, GetGatewayRuleOutput, Policy,
    PolicyEngine, UpdateAgentRuntimeEndpointOutput,
};
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region most rows sign for; one row signs for another to show the built-in provider's
/// endpoint follows the request rather than being a fixed string.
const REGION: &str = "us-east-1";

/// The provider ID of the built-in guardrail provider, and the checks it offers — the names
/// a policy's guardrails condition block writes.
const BUILT_IN_PROVIDER: &str = "BedrockGuardrails";
/// The checks the built-in provider offers, each with one category its result reports.
///
/// Source: `src/state/policy_information_providers.rs`, which lists Amazon Bedrock
/// Guardrails' own content-filter types, prompt-attack categories and
/// sensitive-information entity types. The category named per check is one the issue did
/// not cite, so a catalogue that reports only what the issue quoted would fail this row.
const BUILT_IN_CHECKS: [(&str, &str); 3] = [
    ("BedrockGuardrails::ContentFilter", "MISCONDUCT"),
    ("BedrockGuardrails::PromptAttack", "PROMPT_LEAKAGE"),
    (
        "BedrockGuardrails::SensitiveInformation",
        "US_SOCIAL_SECURITY_NUMBER",
    ),
];

/// The methods a check's result offers: "Methods include `allowed`, which reports whether a
/// profile check allows the content, and the aggregations `maxConfidenceScore`,
/// `minConfidenceScore`, `count`, and `categories`"
/// (`smithy_query(query="doc",shape="PolicyInformationProviderMethod")`).
const BUILT_IN_METHODS: [&str; 5] = [
    "allowed",
    "count",
    "maxConfidenceScore",
    "minConfidenceScore",
    "categories",
];

/// The most fractional digits AWS reports in an epoch-seconds timestamp: millisecond
/// precision.
const MAX_FRACTIONAL_DIGITS: usize = 3;

/// How long a row waits for a transition the clock owes a policy engine. Generous: the
/// CONDITION is polled, never timed, so a loaded host only takes more turns of the loop.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service in `region`: what the router routes on,
/// and what the handlers read the ARN and endpoint Region from.
fn authorization(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    region: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization(region))
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Send one request and require it to have succeeded: a row says nothing about a wire form
/// the service never produced.
async fn ok(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    region: &str,
    body: Option<&Value>,
) -> Value {
    let (status, answer) = send(router, method, uri, region, body).await;
    assert!(
        (200..300).contains(&status),
        "{method} {uri} must succeed for this suite to say anything, got {status} with {answer}"
    );
    answer
}

/// The member at `pointer`, or `Value::Null` when the body carries none.
fn at(body: &Value, pointer: &str) -> Value {
    body.pointer(pointer).cloned().unwrap_or(Value::Null)
}

fn text(body: &Value, pointer: &str) -> String {
    at(body, pointer).as_str().unwrap_or_default().to_string()
}

/// The error code `restJson1` puts in the body's `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// An API key credential provider ARN inside
/// `PolicyInformationProviderApiKeyCredentialProvider$arn`'s grammar, which a third-party
/// provider is registered with.
fn api_key_credential_provider(region: &str) -> Value {
    json!({"apiKey": {"arn": format!(
        "arn:aws:bedrock-agentcore:{region}:000000000000:token-vault/default/\
         apikeycredentialprovider/guardrails"
    )}})
}

/// A Cedar definition that constrains its resource position, which a policy of this plane
/// has to do.
fn cedar_definition(action: &str) -> Value {
    json!({"cedar": {"statement": format!(
        "permit(principal, action == Action::\"{action}\", resource is AgentCore::Gateway);"
    )}})
}

/// Assert one `DateTimestamp` member's wire form: a JSON STRING that parses as an RFC 3339
/// date-time and renders back to the very same text, naming a real instant.
///
/// Parsed and re-rendered rather than matched against a literal: the instant comes from this
/// process's clock, so what is under test is the JSON type and the lexical form.
fn assert_date_time(case: &str, member: &str, value: &Value) {
    assert!(
        !value.is_number(),
        "case {case:?}: {member} targets DateTimestamp (@timestampFormat date-time), so it \
         must be an RFC 3339 string and never an epoch-seconds number, got {value:?}"
    );
    let rendered = value.as_str().unwrap_or_else(|| {
        panic!("case {case:?}: {member} must be an RFC 3339 date-time string, got {value:?}")
    });
    let parsed = DateTime::from_str(rendered, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {member} must parse as a date-time ({error}), got {rendered:?}")
    });
    let again = parsed
        .fmt(Format::DateTime)
        .unwrap_or_else(|error| panic!("case {case:?}: {member} does not re-render ({error})"));
    assert_eq!(
        again, rendered,
        "case {case:?}: {member} must already be in the canonical date-time form, got \
         {rendered:?} against {again:?}"
    );
    assert!(
        parsed.secs() > 0,
        "case {case:?}: {member} must name a real instant, got {rendered:?}"
    );
}

/// Assert one plain-`Timestamp` member's wire form: an epoch-seconds JSON NUMBER naming a
/// real instant, with at most millisecond precision.
///
/// The fractional digits are counted off the number's own shortest round-tripping rendering,
/// which is what a client reads: a value truncated to whole milliseconds renders with three
/// of them at most, while one carried at the host clock's resolution renders with more.
fn assert_epoch_seconds(case: &str, member: &str, value: &Value) {
    let seconds = value.as_f64().unwrap_or_else(|| {
        panic!(
            "case {case:?}: {member} targets smithy.api#Timestamp with no @timestampFormat, so \
             it is an epoch-seconds number, got {value:?}"
        )
    });
    assert!(
        seconds > 0.0,
        "case {case:?}: {member} must name a real instant, got {seconds}"
    );
    let rendered = value.to_string();
    let digits = rendered
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len());
    assert!(
        digits <= MAX_FRACTIONAL_DIGITS,
        "case {case:?}: {member} carries at most millisecond precision, so at most \
         {MAX_FRACTIONAL_DIGITS} fractional digits, got {digits} in {rendered}"
    );
}

/// Assert the provider map `reported` carries the built-in provider with its catalogue, plus
/// an entry for each of `registered`, and nothing else.
fn assert_built_in_provider(case: &str, where_: &str, reported: &Value, registered: &[&str]) {
    let map = reported.as_object().unwrap_or_else(|| {
        panic!(
            "case {case:?}: {where_} must report policyInformationProviderConfiguration, got \
             {reported}"
        )
    });
    let keys: BTreeSet<String> = map.keys().cloned().collect();
    let mut expected: BTreeSet<String> = registered.iter().map(|id| (*id).to_string()).collect();
    expected.insert(BUILT_IN_PROVIDER.to_string());
    assert_eq!(
        keys, expected,
        "case {case:?}: {where_} reports the built-in provider beside every registered one, \
         got {reported}"
    );

    let built_in = &map[BUILT_IN_PROVIDER];
    assert_eq!(
        at(built_in, "/credentialProvider"),
        json!({"iam": {}}),
        "case {case:?}: {where_} reports the built-in provider's IAM credential type, got \
         {built_in}"
    );
    assert!(
        at(built_in, "/url")
            .as_str()
            .is_some_and(|url| url.starts_with("https://")),
        "case {case:?}: {where_} reports the endpoint the engine calls the provider at, got \
         {built_in}"
    );
    assert!(
        at(built_in, "/settings/windowSize").is_number(),
        "case {case:?}: {where_} reports the provider's windowSize setting, got {built_in}"
    );

    let capabilities = at(built_in, "/providerCapabilities");
    for (check, category) in BUILT_IN_CHECKS {
        let capability = at(&capabilities, &format!("/{check}"));
        assert!(
            !capability.is_null(),
            "case {case:?}: {where_} reports the check {check} the provider offers, got \
             {capabilities}"
        );
        assert!(
            at(&capability, "/argumentTypes")
                .as_array()
                .is_some_and(|types| !types.is_empty()),
            "case {case:?}: {where_} reports what {check} takes, got {capability}"
        );
        // The result is a record of the categories the check assessed, each carrying the
        // provider's confidence in it, which is what the aggregations below read.
        assert_eq!(
            at(&capability, "/outputType/paramType"),
            json!("record"),
            "case {case:?}: {where_} reports the type {check} returns, got {capability}"
        );
        assert_eq!(
            at(
                &capability,
                &format!("/outputType/fields/{category}/fields/confidenceScore/paramType")
            ),
            json!("decimal"),
            "case {case:?}: {where_} reports {check}'s {category} category with the \
             provider's confidence in it, got {capability}"
        );
        for method in BUILT_IN_METHODS {
            assert!(
                !at(&capability, &format!("/availableMethods/{method}/outputType/paramType"))
                    .is_null(),
                "case {case:?}: {where_} reports the method {method} callable on {check}'s \
                 result, got {capability}"
            );
        }
    }
}

/// Look again until `condition` holds or a generous deadline passes, panicking with `case`
/// and whatever the last look saw.
///
/// What is waited for is a CONDITION the clock makes true — the transition a create owes —
/// never an elapsed time, so nothing here sleeps for a span and then asserts.
async fn poll_until<F, Fut>(case: &str, waiting_for: &str, mut look: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = (bool, String)>,
{
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (held, seen) = look().await;
        if held {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: timed out waiting for {waiting_for}; last saw {seen}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: the providers a policy engine is created with, and the Region it is created in.
struct EngineRow {
    case: &'static str,
    region: &'static str,
    /// The provider IDs the create registers, each with its own documented default URL.
    registered: &'static [&'static str],
}

/// RULE 1: every read of a policy engine — the create, the read, and the entry a listing
/// carries — reports the built-in guardrail provider with its capability catalogue, beside
/// whatever third-party providers the request registered.
#[tokio::test]
async fn every_read_of_a_policy_engine_reports_the_built_in_guardrail_provider() {
    let rows = [
        EngineRow {
            case: "an engine created with no provider map at all",
            region: REGION,
            registered: &[],
        },
        EngineRow {
            case: "an engine created with one third-party provider",
            region: REGION,
            registered: &["CheckPoint"],
        },
        EngineRow {
            case: "an engine created with two third-party providers",
            region: REGION,
            registered: &["CheckPoint", "Zscaler"],
        },
        EngineRow {
            case: "an engine created in another Region",
            region: "eu-west-1",
            registered: &["PromptSecurity"],
        },
    ];

    // One router, so the listing below pages over a page holding EVERY engine these rows
    // created: the member is owed on every element, not just on a single-entry page.
    let router = router();
    let mut created_ids: Vec<(&str, &'static [&'static str], String, String)> = Vec::new();

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let mut body = json!({"name": format!("WireEngine{index}")});
        if !row.registered.is_empty() {
            let credential_provider = api_key_credential_provider(row.region);
            let providers: serde_json::Map<String, Value> = row
                .registered
                .iter()
                .map(|provider| {
                    (
                        (*provider).to_string(),
                        json!({"credentialProvider": credential_provider}),
                    )
                })
                .collect();
            body["policyInformationProviderConfiguration"] = Value::Object(providers);
        }

        let created = ok(&router, "POST", "/policy-engines", row.region, Some(&body)).await;
        assert_built_in_provider(
            case,
            "CreatePolicyEngine",
            &at(&created, "/policyInformationProviderConfiguration"),
            row.registered,
        );
        let engine_id = text(&created, "/policyEngineId");
        assert!(
            !engine_id.is_empty(),
            "case {case:?}: the create reports the minted policyEngineId, got {created}"
        );

        let read = ok(
            &router,
            "GET",
            &format!("/policy-engines/{engine_id}"),
            row.region,
            None,
        )
        .await;
        assert_built_in_provider(
            case,
            "GetPolicyEngine",
            &at(&read, "/policyInformationProviderConfiguration"),
            row.registered,
        );
        // The endpoint the engine calls the built-in provider at follows the Region the
        // engine was created in, so it is not one fixed string for every account.
        let url = text(&read, "/policyInformationProviderConfiguration/BedrockGuardrails/url");
        assert!(
            url.contains(row.region),
            "case {case:?}: the built-in provider's endpoint is the one of this engine's \
             Region, got {url:?}"
        );
        created_ids.push((case, row.registered, engine_id, url));
    }

    // Every element of a page holding more than one engine carries the member.
    let listed = ok(&router, "GET", "/policy-engines?maxResults=100", REGION, None).await;
    let entries = at(&listed, "/policyEngines");
    let entries = entries
        .as_array()
        .expect("ListPolicyEngines reports an array of engines");
    assert_eq!(
        entries.len(),
        created_ids.len(),
        "the page holds every engine the rows created, got {listed}"
    );
    for (case, registered, engine_id, url) in &created_ids {
        let entry = entries
            .iter()
            .find(|entry| text(entry, "/policyEngineId") == *engine_id)
            .unwrap_or_else(|| panic!("case {case:?}: the page carries the engine, got {listed}"));
        assert_built_in_provider(
            case,
            "ListPolicyEngines entry",
            &at(entry, "/policyInformationProviderConfiguration"),
            registered,
        );
        assert_eq!(
            text(entry, "/policyInformationProviderConfiguration/BedrockGuardrails/url"),
            *url,
            "case {case:?}: the entry reports the provider the read reports, got {entry}"
        );
    }
}

/// RULE 1, the other half: the built-in provider is not a provider a request registers, so
/// naming it in a create's or an update's provider map is the modelled `ValidationException`.
#[tokio::test]
async fn the_built_in_guardrail_provider_cannot_be_named_in_a_request() {
    let router = router();
    let credential_provider = api_key_credential_provider(REGION);

    let (status, refused) = send(
        &router,
        "POST",
        "/policy-engines",
        REGION,
        Some(&json!({
            "name": "BuiltInEngine",
            "policyInformationProviderConfiguration": {
                BUILT_IN_PROVIDER: {"credentialProvider": credential_provider.clone()}
            },
        })),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ValidationException"),
        "case \"a create naming the built-in provider\": expected the modelled refusal, got \
         {status} ({refused})"
    );

    let created = ok(
        &router,
        "POST",
        "/policy-engines",
        REGION,
        Some(&json!({"name": "UpdatedBuiltInEngine"})),
    )
    .await;
    let engine_id = text(&created, "/policyEngineId");

    // An update is only accepted once the engine's own create has settled, so the ACTIVE
    // the clock owes it is waited for rather than slept through.
    poll_until(
        "an update naming the built-in provider",
        "the engine to report ACTIVE",
        || async {
            let read = ok(
                &router,
                "GET",
                &format!("/policy-engines/{engine_id}"),
                REGION,
                None,
            )
            .await;
            let status = text(&read, "/status");
            (status == "ACTIVE", format!("status {status:?}"))
        },
    )
    .await;

    for (case, entry) in [
        (
            "an update registering the built-in provider",
            json!({"providerConfiguration": {"credentialProvider": credential_provider.clone()}}),
        ),
        ("an update removing the built-in provider", json!({})),
    ] {
        let (status, refused) = send(
            &router,
            "PATCH",
            &format!("/policy-engines/{engine_id}"),
            REGION,
            Some(&json!({
                "policyInformationProviderConfiguration": {BUILT_IN_PROVIDER: entry}
            })),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the modelled refusal, got {status} ({refused})"
        );
    }
}

/// RULE 2: every `DateTimestamp` member of the policy plane is an RFC 3339 string on the
/// wire, on a list ENTRY exactly as on the read of the same resource.
#[tokio::test]
async fn every_date_time_member_of_a_list_entry_is_an_rfc3339_string() {
    let router = router();
    let created_engine = ok(
        &router,
        "POST",
        "/policy-engines",
        REGION,
        Some(&json!({"name": "TimestampEngine"})),
    )
    .await;
    let engine_id = text(&created_engine, "/policyEngineId");
    let read_engine = ok(
        &router,
        "GET",
        &format!("/policy-engines/{engine_id}"),
        REGION,
        None,
    )
    .await;
    let listed_engines = ok(&router, "GET", "/policy-engines", REGION, None).await;

    // Two policies, so the listing's rows are entries of a page and not of a single-element
    // one, and the two definition kinds the union carries are both rendered.
    let created_policy = ok(
        &router,
        "POST",
        &format!("/policy-engines/{engine_id}/policies"),
        REGION,
        Some(&json!({
            "name": "TimestampPolicy",
            "definition": cedar_definition("invokeTool"),
        })),
    )
    .await;
    let policy_id = text(&created_policy, "/policyId");
    ok(
        &router,
        "POST",
        &format!("/policy-engines/{engine_id}/policies"),
        REGION,
        Some(&json!({
            "name": "SecondTimestampPolicy",
            "definition": {"policy": {"statement":
                "forbid(principal, action, resource) when { tool == \"search\" };"}},
        })),
    )
    .await;
    let read_policy = ok(
        &router,
        "GET",
        &format!("/policy-engines/{engine_id}/policies/{policy_id}"),
        REGION,
        None,
    )
    .await;
    let listed_policies = ok(
        &router,
        "GET",
        &format!("/policy-engines/{engine_id}/policies"),
        REGION,
        None,
    )
    .await;
    let listed_count = at(&listed_policies, "/policies")
        .as_array()
        .map_or(0, Vec::len);
    assert_eq!(
        listed_count, 2,
        "the listing reports both policies the rows created, got {listed_policies}"
    );

    // (case, body, member pointer) — one row per `DateTimestamp` member these operations
    // report, on the envelope of a create, of a read, and on each element of a listing.
    let rows: Vec<(&str, &Value, &str)> = vec![
        ("CreatePolicyEngine", &created_engine, "/createdAt"),
        ("CreatePolicyEngine", &created_engine, "/updatedAt"),
        ("GetPolicyEngine", &read_engine, "/createdAt"),
        ("GetPolicyEngine", &read_engine, "/updatedAt"),
        (
            "ListPolicyEngines/PolicyEngine",
            &listed_engines,
            "/policyEngines/0/createdAt",
        ),
        (
            "ListPolicyEngines/PolicyEngine",
            &listed_engines,
            "/policyEngines/0/updatedAt",
        ),
        ("CreatePolicy", &created_policy, "/createdAt"),
        ("CreatePolicy", &created_policy, "/updatedAt"),
        ("GetPolicy", &read_policy, "/createdAt"),
        ("GetPolicy", &read_policy, "/updatedAt"),
        ("ListPolicies/Policy", &listed_policies, "/policies/0/createdAt"),
        ("ListPolicies/Policy", &listed_policies, "/policies/0/updatedAt"),
        ("ListPolicies/Policy", &listed_policies, "/policies/1/createdAt"),
        ("ListPolicies/Policy", &listed_policies, "/policies/1/updatedAt"),
    ];
    for (case, body, pointer) in rows {
        let value = at(body, pointer);
        assert!(
            !value.is_null(),
            "case {case:?}: {pointer} is @required, so the answer must carry it, got {body}"
        );
        assert_date_time(case, pointer, &value);
    }

    // A listing entry reports the very instant the read of the same resource reports, in the
    // same rendering: the form belongs to the member, not to the operation.
    for (case, entry, read, member) in [
        (
            "the engine's entry beside its read",
            at(&listed_engines, "/policyEngines/0"),
            read_engine.clone(),
            "createdAt",
        ),
        (
            "the engine's entry beside its read",
            at(&listed_engines, "/policyEngines/0"),
            read_engine.clone(),
            "updatedAt",
        ),
    ] {
        assert_eq!(
            at(&entry, &format!("/{member}")),
            at(&read, &format!("/{member}")),
            "case {case:?}: the entry's {member} is the read's, got {entry} beside {read}"
        );
    }
    let listed_policy = at(&listed_policies, "/policies")
        .as_array()
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| text(entry, "/policyId") == policy_id)
                .cloned()
        })
        .unwrap_or(Value::Null);
    for member in ["createdAt", "updatedAt"] {
        assert_eq!(
            at(&listed_policy, &format!("/{member}")),
            at(&read_policy, &format!("/{member}")),
            "case \"the policy's entry beside its read\": the entry's {member} is the read's, \
             got {listed_policy} beside {read_policy}"
        );
    }
}

/// RULE 3: a member targeting a plain `Timestamp` is an epoch-seconds number with at most
/// millisecond precision, on a list entry exactly as on the read of the same resource.
///
/// The rows differ along how many resources the account holds (so the listing reports one
/// entry and then several) and along the operation the member is reported on.
#[tokio::test]
async fn an_epoch_seconds_timestamp_carries_at_most_millisecond_precision() {
    let router = router();

    for (case, count) in [("one memory", 1usize), ("three memories", 3usize)] {
        let mut created = Vec::new();
        for index in 0..count {
            let answer = ok(
                &router,
                "POST",
                "/memories/create",
                REGION,
                Some(&json!({
                    "name": format!("WireMemory{count}_{index}"),
                    "eventExpiryDuration": 30,
                })),
            )
            .await;
            for member in ["createdAt", "updatedAt"] {
                assert_epoch_seconds(
                    case,
                    &format!("CreateMemory/memory/{member}"),
                    &at(&answer, &format!("/memory/{member}")),
                );
            }
            created.push(text(&answer, "/memory/id"));
        }

        let listed = ok(
            &router,
            "POST",
            "/memories/",
            REGION,
            Some(&json!({"maxResults": 100})),
        )
        .await;
        let entries = at(&listed, "/memories");
        let entries = entries
            .as_array()
            .expect("ListMemories reports an array of summaries");
        for memory_id in &created {
            let entry = entries
                .iter()
                .find(|entry| text(entry, "/id") == *memory_id)
                .unwrap_or_else(|| panic!("case {case:?}: the page carries {memory_id}"));
            for member in ["createdAt", "updatedAt"] {
                assert_epoch_seconds(
                    case,
                    &format!("ListMemories/MemorySummary/{member}"),
                    &at(entry, &format!("/{member}")),
                );
            }

            let read = ok(
                &router,
                "GET",
                &format!("/memories/{memory_id}/details"),
                REGION,
                None,
            )
            .await;
            for member in ["createdAt", "updatedAt"] {
                assert_epoch_seconds(
                    case,
                    &format!("GetMemory/memory/{member}"),
                    &at(&read, &format!("/memory/{member}")),
                );
                assert_eq!(
                    at(entry, &format!("/{member}")),
                    at(&read, &format!("/memory/{member}")),
                    "case {case:?}: the summary's {member} is the read's, got {entry} beside \
                     {read}"
                );
            }
        }
    }
}

/// The member schemas the codec reads the wire form off: a member whose target carries
/// `@timestampFormat("date-time")` carries the format, and a member targeting a plain
/// `Timestamp` carries none, so it keeps the protocol's epoch-seconds default.
///
/// This is what fails if any of these schemas goes back to the vendored codegen's output,
/// which drops the trait (see `src/ops/types/date_time_wire.rs`).
#[test]
fn every_reported_timestamp_member_schema_carries_the_format_the_model_names() {
    // Source: `smithy_query(query="shape",shape="Policy,PolicyEngine,AgentRuntimeEndpoint,
    // GatewayRuleDetail")` and `smithy_query(query="operation",operation="GetGatewayRule,
    // CreateGatewayRule,UpdateAgentRuntimeEndpoint")` — every member of these shapes
    // targeting `DateTimestamp`.
    let date_time_members: Vec<(&str, &Schema)> = vec![
        ("Policy$createdAt", &Policy::M_CREATED_AT),
        ("Policy$updatedAt", &Policy::M_UPDATED_AT),
        ("PolicyEngine$createdAt", &PolicyEngine::M_CREATED_AT),
        ("PolicyEngine$updatedAt", &PolicyEngine::M_UPDATED_AT),
        (
            "AgentRuntimeEndpoint$createdAt",
            &AgentRuntimeEndpoint::M_CREATED_AT,
        ),
        (
            "AgentRuntimeEndpoint$lastUpdatedAt",
            &AgentRuntimeEndpoint::M_LAST_UPDATED_AT,
        ),
        (
            "UpdateAgentRuntimeEndpointResponse$createdAt",
            &UpdateAgentRuntimeEndpointOutput::M_CREATED_AT,
        ),
        (
            "UpdateAgentRuntimeEndpointResponse$lastUpdatedAt",
            &UpdateAgentRuntimeEndpointOutput::M_LAST_UPDATED_AT,
        ),
        ("GatewayRuleDetail$createdAt", &GatewayRuleDetail::M_CREATED_AT),
        ("GatewayRuleDetail$updatedAt", &GatewayRuleDetail::M_UPDATED_AT),
        ("GetGatewayRuleResponse$createdAt", &GetGatewayRuleOutput::M_CREATED_AT),
        ("GetGatewayRuleResponse$updatedAt", &GetGatewayRuleOutput::M_UPDATED_AT),
        (
            "CreateGatewayRuleResponse$createdAt",
            &CreateGatewayRuleOutput::M_CREATED_AT,
        ),
    ];
    for (case, schema) in date_time_members {
        let format = schema.timestamp_format().map(|trait_| trait_.format());
        assert!(
            matches!(format, Some(TimestampFormat::DateTime)),
            "case {case:?}: the member schema must carry @timestampFormat(date-time), got \
             {format:?}"
        );
    }

    // A member the model annotates no format for keeps the protocol's default form, so
    // nothing above put a format where the model names none. `MemorySummary`'s own
    // timestamps target `smithy.api#Timestamp` with no `@timestampFormat`
    // (`smithy_query(query="shape",shape="MemorySummary")`), which the epoch-seconds rows
    // above check end to end on the wire.
    for (case, schema) in [
        ("Policy$policyArn", &Policy::M_POLICY_ARN),
        ("Policy$status", &Policy::M_STATUS),
        ("GatewayRuleDetail$ruleId", &GatewayRuleDetail::M_RULE_ID),
        (
            "AgentRuntimeEndpoint$agentRuntimeArn",
            &AgentRuntimeEndpoint::M_AGENT_RUNTIME_ARN,
        ),
    ] {
        let format = schema.timestamp_format().map(|trait_| trait_.format());
        assert!(
            format.is_none(),
            "case {case:?}: the model annotates no format for this member, got {format:?}"
        );
    }
}
