// SPDX-License-Identifier: CC0-1.0

//! What a finished recommendation job REPORTS: `GetRecommendation`'s `recommendationResult`.
//!
//! THE RULE: a recommendation is the output of the RUN, so a job that has run to its end
//! reports the result it produced — the variant of `RecommendationResult` that goes with the
//! configuration it was started with, one entry per tool a tool-description job was given —
//! and a job still on its way reports none. The result is a projection of stored state, so
//! two reads of one job report the same result and reading one advances nothing.
//!
//! NO LANGUAGE MODEL RUNS IN THIS EMULATOR, so the optimized text says so instead of being
//! text synthesised to look like inference: what each case asserts of it is that it is there,
//! that the explanation beside it states what the job read, and that NEITHER carries the
//! caller's own `@sensitive` text answered back as if it had been optimized.
//!
//! The rows span what the rule generalises over: the `RecommendationType`, the member of
//! `RecommendationConfig` that goes with it, whether the thing to optimize was given inline or
//! sourced from a configuration bundle, how many tools a tool-description job carries and
//! which member of `AgentTracesConfig` the traces come from.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with,
//! so what is asserted is the body a client parses.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// A configuration bundle, in the form `ConfigurationBundleArn` publishes as its pattern
/// (source: smithy_query query="shape" shape="SystemPromptConfigurationBundle").
const CONFIGURATION_BUNDLE_ARN: &str =
    "arn:aws:bedrock-agentcore:us-east-1:123456789012:configuration-bundle/checkout-0a1b2c3d4e";

/// The system prompt text a case asks to have optimized. `SystemPromptText` is `@sensitive`,
/// so no part of it may come back in the result.
const SENSITIVE_SYSTEM_PROMPT: &str =
    "You are a careful checkout assistant; always confirm the order total.";

/// The tool description text a case asks to have optimized, `@sensitive` for the same reason.
const SENSITIVE_TOOL_DESCRIPTION: &str = "Places an order for the customer's current basket.";

/// The emulator, with request authentication off so a test signs nothing, plus the shared
/// engine so a case can age a stored job's clock without sleeping.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Send one request and return its status and parsed JSON body (`Value::Null` for an empty
/// body). The SigV4 credential scope is what routes the request to this service.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |v| bytes::Bytes::from(v.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://bedrock-agentcore.us-east-1.amazonaws.com{path}"))
        .header("host", "bedrock-agentcore.us-east-1.amazonaws.com")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// `StartRecommendation`: `POST /recommendations`.
async fn start_recommendation(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    send(router, "POST", "/recommendations", Some(body)).await
}

/// `GetRecommendation`: `GET /recommendations/{recommendationId}`.
async fn get_recommendation(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    send(router, "GET", &format!("/recommendations/{id}"), None).await
}

/// One member of a JSON object, or `Value::Null` when it is absent.
fn member<'a>(body: &'a Value, name: &str) -> &'a Value {
    body.get(name).unwrap_or(&Value::Null)
}

/// One member of a JSON object as a string, or `""`.
fn text<'a>(body: &'a Value, name: &str) -> &'a str {
    member(body, name).as_str().unwrap_or("")
}

/// Move a stored job's lifecycle clock `by` further into the past, so a case reaches the far
/// side of a lifecycle span without sleeping for it. This is the test reaching into the store
/// the handlers share, not an emulator behaviour.
fn age_recommendation(engine: &engine::InMemoryEngine, id: &str, by: Duration) {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let mut store = state.lock();
    let job = store
        .recommendations
        .get_mut(id)
        .expect("the recommendation that was just started");
    job.created_at -= by;
}

/// Agent traces given inline, as `AgentTracesConfig`'s `sessionSpans` member carries them:
/// OpenTelemetry spans, which the model types as documents.
fn session_spans(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| {
                json!({
                    "name": format!("agent.turn.{index}"),
                    "traceId": format!("{index:032x}"),
                    "attributes": {"gen_ai.system": "bedrock-agentcore"},
                })
            })
            .collect(),
    )
}

/// One row of the table: a shape of recommendation job, and what its finished result must
/// carry.
struct ResultRow<'a> {
    case: &'a str,
    /// The `StartRecommendation` body.
    request: Value,
    /// The member of `RecommendationResult` the result must carry.
    expected_variant: &'a str,
    /// The tools the result must report, in order, for a tool-description job; empty for a
    /// system-prompt one.
    expected_tools: Vec<&'a str>,
}

fn result_rows() -> Vec<ResultRow<'static>> {
    vec![
        ResultRow {
            case: "a-system-prompt-given-inline-over-inline-spans",
            request: json!({
                "name": "checkout_prompt",
                "type": "SYSTEM_PROMPT_RECOMMENDATION",
                "recommendationConfig": {"systemPromptRecommendationConfig": {
                    "systemPrompt": {"text": SENSITIVE_SYSTEM_PROMPT},
                    "agentTraces": {"sessionSpans": session_spans(2)},
                }},
            }),
            expected_variant: "systemPromptRecommendationResult",
            expected_tools: Vec::new(),
        },
        ResultRow {
            case: "a-system-prompt-from-a-bundle-over-cloud-watch-traces",
            request: json!({
                "name": "bundled_prompt",
                "type": "SYSTEM_PROMPT_RECOMMENDATION",
                "recommendationConfig": {"systemPromptRecommendationConfig": {
                    "systemPrompt": {"configurationBundle": {
                        "bundleArn": CONFIGURATION_BUNDLE_ARN,
                        "versionId": "3",
                        "systemPromptJsonPath": "$.agent.systemPrompt",
                    }},
                    "agentTraces": {"cloudwatchLogs": {
                        "logGroupArns": [
                            "arn:aws:logs:us-east-1:123456789012:log-group:/aws/bedrock-agentcore/checkout",
                        ],
                        "serviceNames": ["checkout-agent"],
                        "startTime": 1_767_225_600,
                        "endTime": 1_767_312_000,
                    }},
                }},
            }),
            expected_variant: "systemPromptRecommendationResult",
            expected_tools: Vec::new(),
        },
        ResultRow {
            case: "two-tool-descriptions-given-inline",
            request: json!({
                "name": "tool_text",
                "type": "TOOL_DESCRIPTION_RECOMMENDATION",
                "recommendationConfig": {"toolDescriptionRecommendationConfig": {
                    "toolDescription": {"toolDescriptionText": {"tools": [
                        {"toolName": "place_order", "toolDescription": {"text": SENSITIVE_TOOL_DESCRIPTION}},
                        {"toolName": "cancel_order", "toolDescription": {"text": "Cancels an order."}},
                    ]}},
                    "agentTraces": {"sessionSpans": session_spans(1)},
                }},
            }),
            expected_variant: "toolDescriptionRecommendationResult",
            expected_tools: vec!["place_order", "cancel_order"],
        },
        ResultRow {
            case: "one-tool-description-from-a-bundle-over-online-evaluation-traces",
            request: json!({
                "name": "tool_bundle",
                "type": "TOOL_DESCRIPTION_RECOMMENDATION",
                "recommendationConfig": {"toolDescriptionRecommendationConfig": {
                    "toolDescription": {"configurationBundle": {
                        "bundleArn": CONFIGURATION_BUNDLE_ARN,
                        "versionId": "7",
                        "tools": [{
                            "toolName": "refund_order",
                            "toolDescriptionJsonPath": "$.tools[0].description",
                        }],
                    }},
                    "agentTraces": {"onlineEvaluation": {
                        "onlineEvaluationConfigArn":
                            "arn:aws:bedrock-agentcore:us-east-1:123456789012:online-evaluation-config/quality-0a1b2c3d4e",
                        "startTime": 1_767_225_600,
                        "endTime": 1_767_312_000,
                    }},
                }},
            }),
            expected_variant: "toolDescriptionRecommendationResult",
            expected_tools: vec!["refund_order"],
        },
    ]
}

/// A finished job reports the result of the kind it was started for, twice over, and neither
/// half of that result carries the caller's own sensitive text.
#[tokio::test]
async fn a_finished_recommendation_reports_the_result_of_the_kind_it_was_started_for() {
    // Two lifecycle spans carry a job from PENDING to the end of its run.
    let past_the_run = agentcore::state::RECOMMENDATION_TRANSITION_SPAN * 3;

    for row in result_rows() {
        let ResultRow {
            case,
            request,
            expected_variant,
            expected_tools,
        } = row;
        let (router, engine) = emulator();
        let (status, started) = start_recommendation(&router, request).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 from StartRecommendation, got {status} with {started:?}"
        );
        let id = text(&started, "recommendationId").to_string();

        age_recommendation(&engine, &id, past_the_run);

        let (status, read) = get_recommendation(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetRecommendation, got {status} with {read:?}"
        );
        assert_eq!(
            text(&read, "status"),
            "COMPLETED",
            "case {case:?}: expected a job past its run to be COMPLETED, got {read:?}"
        );
        let result = member(&read, "recommendationResult").clone();
        let carried = result.get(expected_variant).unwrap_or_else(|| {
            panic!("case {case:?}: expected recommendationResult.{expected_variant}, got {result:?}")
        });
        assert_eq!(
            result.as_object().map(serde_json::Map::len),
            Some(1),
            "case {case:?}: expected exactly the one union member {expected_variant}, got {result:?}"
        );
        // Nothing failed, and no bundle version was published for the result, so neither is
        // reported.
        for absent in ["errorCode", "errorMessage", "configurationBundle"] {
            assert_eq!(
                member(carried, absent),
                &Value::Null,
                "case {case:?}: expected no {absent} on a result nothing failed for, got {carried:?}"
            );
        }

        // Every piece of optimized text the result carries, with the explanation beside it.
        let texts: Vec<(String, String, String)> = if expected_tools.is_empty() {
            vec![(
                "the system prompt".to_string(),
                text(carried, "recommendedSystemPrompt").to_string(),
                text(carried, "explanation").to_string(),
            )]
        } else {
            let tools = member(carried, "tools")
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                tools
                    .iter()
                    .map(|tool| text(tool, "toolName").to_string())
                    .collect::<Vec<String>>(),
                expected_tools
                    .iter()
                    .map(|name| (*name).to_string())
                    .collect::<Vec<String>>(),
                "case {case:?}: expected one result per tool the job was given, in order, got {carried:?}"
            );
            tools
                .iter()
                .map(|tool| {
                    (
                        format!("tool {}", text(tool, "toolName")),
                        text(tool, "recommendedToolDescription").to_string(),
                        text(tool, "explanation").to_string(),
                    )
                })
                .collect()
        };

        for (label, optimized, explanation) in &texts {
            assert!(
                !optimized.is_empty(),
                "case {case:?}: expected optimized text for {label}, got {carried:?}"
            );
            assert!(
                !explanation.is_empty(),
                "case {case:?}: expected an explanation for {label}, got {carried:?}"
            );
            // The text the caller asked to have optimized is `@sensitive`: it is not echoed
            // back as if a model had rewritten it, and no part of it appears in either
            // member.
            for sensitive in [SENSITIVE_SYSTEM_PROMPT, SENSITIVE_TOOL_DESCRIPTION] {
                assert!(
                    !optimized.contains(sensitive) && !explanation.contains(sensitive),
                    "case {case:?}: expected the caller's sensitive text to stay out of the result for {label}, got {carried:?}"
                );
            }
        }

        // Reading the job again reports the same result: it is a projection of what the
        // start stored, and reading advances nothing.
        let (status, again) = get_recommendation(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the second read, got {status} with {again:?}"
        );
        assert_eq!(
            member(&again, "recommendationResult"),
            &result,
            "case {case:?}: expected the same result on a second read, got {again:?}"
        );
    }
}
