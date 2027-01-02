// SPDX-License-Identifier: CC0-1.0

//! What a REQUEST interceptor's transformed request HANDS THE TARGET the call reaches: the
//! headers it set on it.
//!
//! THE RULE UNDER TEST, one level above the recorded call:
//!
//! > A REQUEST interceptor may set headers on the transformed gateway request, and the target
//! > the call then reaches observes the credential it minted for that target, plus the headers
//! > the target ADMITS — "A list of HTTP headers that are allowed to be propagated from
//! > incoming client requests to the target"
//! > (`metadataConfiguration.allowedRequestHeaders`), matched case-insensitively — and nothing
//! > else. A target reached by an HTTP request observes them as request headers
//! > (`gateway_http_target_interceptors`); a target reached by an INVOCATION has no HTTP
//! > request of its own, so the gateway hands the propagated set over beside the event, as the
//! > one PROPAGATED-HEADERS field of the invocation's client context the model names — beside,
//! > and never in place of, the call's own metadata.
//!
//! The rows differ along what the rule generalises over: how many headers the interceptor
//! sets, whether it sets one beside rewriting the body, the case the names are stated in, and
//! whether the target admits the name at all. The ENCODING of that field is a dimension of its
//! own ([`crate::gateway_lambda_propagated_headers`]).
//!
//! The CHANNEL an invocation carries them over is the one the model states: "The gateway adds
//! propagated headers and query parameters to the context object as the
//! `bedrockAgentCorePropagatedHeaders` and `bedrockAgentCorePropagatedQueryParameters`
//! fields" (`smithy_query shape=McpLambdaTargetConfiguration`).
//!
//! Lambda is mounted beside this service through the suite that stands this pair up
//! ([`crate::gateway_http_target_interceptors`]), so both the interceptor and the target below
//! are real functions invoked through the gateway's in-process callback into this same router.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::gateway_http_target_interceptors::{
    call, create_function, create_gateway, dispatch, router, settled, text, Answer,
};

/// The tool the target declares, and the name the gateway advertises it under.
const TOOL: &str = "echo";

/// The TARGET of the tool call: it answers the event it was handed and the custom values of the
/// client context it was invoked with, so one call shows both what the gateway delivered and
/// what it said about the call.
const TARGET_HANDLER: &str = r#"
def handler(event, context):
    client = getattr(context, "client_context", None)
    custom = (getattr(client, "custom", None) or {}) if client is not None else {}
    return {"delivered": event, "custom": custom}
"#;

/// The INTERCEPTOR: it sets on the transformed request the headers the case states, read out of
/// the caller's own `x-set` header so one function serves every row.
const INTERCEPTOR_HANDLER: &str = r#"
import json


def handler(event, context):
    mcp = event.get("mcp") or {}
    request = mcp.get("gatewayRequest") or {}
    asked = json.loads((request.get("headers") or {}).get("x-set") or "{}")
    transformed = {"headers": asked}
    body = request.get("body") or {}
    if asked.get("x-rewrite-body"):
        params = dict(body.get("params") or {})
        arguments = dict(params.get("arguments") or {})
        arguments["stamped"] = True
        params["arguments"] = arguments
        body = dict(body)
        body["params"] = params
        transformed["body"] = body
    return {"interceptorOutputVersion": "1.0", "mcp": {"transformedGatewayRequest": transformed}}
"#;

/// The header names the target ADMITS beside the call's own credential, which is what decides
/// whether a header the interceptor set travels to it
/// (`MetadataConfiguration$allowedRequestHeaders`, at most 10 names).
const ADMITTED_HEADERS: [&str; 1] = ["x-tenant"];

/// Add the Lambda tool target the rows call, admitting [`ADMITTED_HEADERS`], and answer its
/// `targetId` once it is READY.
async fn create_lambda_target(
    router: &MultiServiceRouter,
    gateway_id: &str,
    name: &str,
    lambda_arn: &str,
) -> String {
    let created = call(
        router,
        "bedrock-agentcore",
        "POST",
        &format!("/gateways/{gateway_id}/targets/"),
        json!({
            "name": name,
            "credentialProviderConfigurations": [{"credentialProviderType": "GATEWAY_IAM_ROLE"}],
            "metadataConfiguration": {"allowedRequestHeaders": ADMITTED_HEADERS},
            "targetConfiguration": {"mcp": {"lambda": {
                "lambdaArn": lambda_arn,
                "toolSchema": {"inlinePayload": [{
                    "name": TOOL,
                    "description": "answer what it was handed",
                    "inputSchema": {"type": "object"},
                }]},
            }}},
        }),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "setup CreateGatewayTarget({name:?}): expected HTTP 202, got {} with {}",
        created.status, created.text
    );
    let target_id = text(&created.body, "targetId");
    settled(
        router,
        &format!("/gateways/{gateway_id}/targets/{target_id}/"),
    )
    .await;
    target_id
}

/// One `tools/call` at the endpoint the gateway published, asking the interceptor to set
/// `asked`.
async fn tools_call(
    router: &MultiServiceRouter,
    url: &str,
    target: &str,
    asked: &Value,
) -> Answer {
    let rest = url
        .strip_prefix("https://")
        .expect("the published gateway URL is an https URL");
    let (host, path) = match rest.find('/') {
        Some(at) => (rest[..at].to_string(), rest[at..].to_string()),
        None => (rest.to_string(), "/".to_string()),
    };
    let asked = asked.to_string();
    dispatch(
        router,
        "bedrock-agentcore",
        "POST",
        &host,
        &path,
        json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {"name": format!("{target}___{TOOL}"), "arguments": {"word": "quiet"}},
        }),
        &[("x-set", asked.as_str())],
    )
    .await
}

/// The result of a tool call, as the target answered it: the one text item of the result,
/// parsed as the JSON document it carries.
fn result(answer: &Answer) -> Value {
    let text = answer
        .body
        .pointer("/result/content/0/text")
        .and_then(Value::as_str)
        .unwrap_or_default();
    serde_json::from_str(text).unwrap_or(Value::Null)
}

/// RULE: the headers a REQUEST interceptor sets on the transformed request are handed to the
/// target the call reaches, beside the metadata the gateway states about the call, and the
/// metadata is never displaced by one of them.
#[tokio::test]
async fn the_headers_a_request_interceptor_sets_reach_the_lambda_target() {
    let router = router();
    let target_fn = create_function(&router, "ihtarget", TARGET_HANDLER).await;
    let interceptor_fn = create_function(&router, "ihint", INTERCEPTOR_HANDLER).await;
    let (gateway_id, url) =
        create_gateway(&router, "ihgw", &interceptor_fn, json!(["REQUEST"]), false).await;
    let target_name = "ihttarget";
    let target_id = create_lambda_target(&router, &gateway_id, target_name, &target_fn).await;

    // (case, the headers the interceptor sets, the headers the target must observe, the names
    // it must NOT observe)
    //
    // The rows differ along what the rule generalises over: how many headers are set, whether
    // the interceptor rewrites the body beside them, the case the names are stated in — HTTP
    // header names are case-insensitive, so a target reads one name however it was written —
    // and whether the target admits the name at all.
    /// One row: the case, the headers the interceptor sets on the transformed request, the
    /// headers the target the call reaches must observe, and the names it must not.
    type HeaderRow = (
        &'static str,
        Value,
        &'static [(&'static str, &'static str)],
        &'static [&'static str],
    );
    let rows: Vec<HeaderRow> = vec![
        ("no header at all", json!({}), &[], &[]),
        (
            "a credential the interceptor minted, which the target need not list",
            json!({"authorization": "Bearer minted-for-the-target"}),
            &[("authorization", "Bearer minted-for-the-target")],
            &[],
        ),
        (
            "two headers, one of them named in another case",
            json!({"Authorization": "Bearer other", "X-Tenant": "acme"}),
            &[("authorization", "Bearer other"), ("x-tenant", "acme")],
            &[],
        ),
        (
            "a header beside a rewritten body",
            json!({"authorization": "Bearer rewritten", "x-rewrite-body": "yes"}),
            &[("authorization", "Bearer rewritten")],
            // The name the target does not admit stays behind, even though the interceptor
            // set it on the very same request.
            &["x-rewrite-body"],
        ),
        (
            "a header the target does not admit, set on its own",
            json!({"x-unlisted": "left behind"}),
            &[],
            &["x-unlisted"],
        ),
    ];
    for (case, asked, observed, withheld) in rows {
        let answer = tools_call(&router, &url, target_name, &asked).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the tools/call must be served, got {} with {}",
            answer.status, answer.text
        );
        let answered = result(&answer);
        let custom = answered["custom"].clone();
        let propagated = custom["bedrockAgentCorePropagatedHeaders"].clone();
        for (name, value) in observed {
            assert_eq!(
                propagated[*name].as_str(),
                Some(*value),
                "case {case:?}: the target must observe the header {name:?} the interceptor \
                 set, it was handed {custom}"
            );
        }
        // A call the gateway propagated nothing on states no field for propagated headers:
        // the field is the set it carried forward.
        assert_eq!(
            propagated.is_null(),
            observed.is_empty(),
            "case {case:?}: the propagated-headers field must be stated exactly where a header \
             was propagated, the target was handed {custom}"
        );
        // A name the target does not admit travels nowhere — neither into the field nor
        // beside it.
        for name in withheld {
            assert!(
                propagated[*name].is_null() && custom[*name].is_null(),
                "case {case:?}: the header {name:?} is not admitted by the target and must not \
                 reach it, it was handed {custom}"
            );
        }
        // What the gateway says about the CALL is its own: a header cannot be mistaken for it,
        // and it is there whether or not the interceptor set anything.
        assert_eq!(
            (
                custom["bedrockAgentCoreGatewayId"].as_str(),
                custom["bedrockAgentCoreTargetId"].as_str(),
                custom["bedrockAgentCoreToolName"].as_str(),
                custom["bedrockAgentCoreMcpMessageId"].as_str(),
            ),
            (
                Some(gateway_id.as_str()),
                Some(target_id.as_str()),
                Some(format!("{target_name}___{TOOL}").as_str()),
                Some("11"),
            ),
            "case {case:?}: the client context must still name the call, it carried {custom}"
        );
        // The transformed BODY is delivered beside the headers, for the row that rewrote one.
        let delivered = answered["delivered"].clone();
        assert_eq!(
            delivered["stamped"].as_bool(),
            asked.get("x-rewrite-body").map(|_| true),
            "case {case:?}: the event must be the transformed arguments, the target was handed \
             {delivered}"
        );
        assert_eq!(
            delivered["word"].as_str(),
            Some("quiet"),
            "case {case:?}: the caller's own argument must reach the target, it was handed \
             {delivered}"
        );
    }
}
