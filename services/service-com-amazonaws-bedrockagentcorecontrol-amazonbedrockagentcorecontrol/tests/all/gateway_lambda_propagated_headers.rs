// SPDX-License-Identifier: CC0-1.0

//! How a Lambda target is HANDED the headers the gateway propagates to it: the one field of
//! the invocation's client context they travel in, and the encoding the target chooses for it.
//!
//! THE RULE UNDER TEST, one level above the recorded call:
//!
//! > A target reached by an INVOCATION has no HTTP request of its own, so the gateway states
//! > the headers it propagates to it in the invocation's client context: "The gateway adds
//! > propagated headers and query parameters to the context object as the
//! > `bedrockAgentCorePropagatedHeaders` and `bedrockAgentCorePropagatedQueryParameters`
//! > fields" (`smithy_query shape=McpLambdaTargetConfiguration`). The field carries the
//! > call's credential for the target and the headers the target ADMITS
//! > (`metadataConfiguration.allowedRequestHeaders`) as ONE object, named in lower case
//! > because a header name is case-insensitive, and the target decides its ENCODING: a nested
//! > JSON object, which "is the default" and the encoding the gateway uses for a target that
//! > states none, or the serialized JSON text of that same object for `JSON_STRING`
//! > (`smithy_query shape=PropagatedHeadersEncoding`).
//!
//! The rows differ along what the rule generalises over: the encoding the target states
//! (unstated, each of the two the enumeration admits — the catalogue is that enumeration, and
//! the unstated row is the model's documented default) and, with it, the JSON type the field
//! is. The headers themselves are held fixed so the rows differ in the encoding alone; how
//! many headers an interceptor sets and in which case it names them is the dimension
//! [`crate::gateway_interceptor_target_headers`] spans.
//!
//! Lambda is mounted beside this service through the suite that stands this pair up
//! ([`crate::gateway_http_target_interceptors`]), so both the interceptor and the target below
//! are real functions invoked through the gateway's in-process callback into this same router.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::gateway_http_target_interceptors::{
    call, create_function, create_gateway, dispatch, router, settled, text, Answer,
};

/// The tool every target below declares.
const TOOL: &str = "echo";

/// The header the interceptor propagates a credential in, and the value it mints for it: the
/// case the interceptor STATES it in is upper, and what the target reads is the lower-case name
/// a header is read by.
const CREDENTIAL_HEADER: &str = "Authorization";
/// See [`CREDENTIAL_HEADER`].
const CREDENTIAL_VALUE: &str = "Bearer minted-by-the-interceptor";
/// A second propagated header, so the field is an object of more than one member.
const PROBE_HEADER: &str = "x-probe";
/// See [`PROBE_HEADER`].
const PROBE_VALUE: &str = "carried-forward";
/// A header the interceptor sets that NO target below admits, so every row also shows that the
/// field carries the admitted set and nothing else.
const UNLISTED_HEADER: &str = "x-unlisted";

/// The TARGET: it answers the propagated-headers field of the client context it was invoked
/// with, and the JSON type that field is, so one call shows both what the gateway handed over
/// and how it spelled it.
const TARGET_HANDLER: &str = r#"
def handler(event, context):
    client = getattr(context, "client_context", None)
    custom = (getattr(client, "custom", None) or {}) if client is not None else {}
    field = custom.get("bedrockAgentCorePropagatedHeaders")
    return {
        "kind": type(field).__name__,
        "field": field,
        "customKeys": sorted(custom.keys()),
    }
"#;

/// The INTERCEPTOR: it sets the two headers above on the transformed request, beside one no
/// target admits, for every call.
const INTERCEPTOR_HANDLER: &str = r#"
def handler(event, context):
    return {"interceptorOutputVersion": "1.0", "mcp": {"transformedGatewayRequest": {
        "headers": {"Authorization": "Bearer minted-by-the-interceptor",
                    "x-probe": "carried-forward",
                    "x-unlisted": "left behind"},
    }}}
"#;

/// Add a Lambda tool target admitting the probe header above — the credential travels whatever
/// the list says — and stating `encoding` for the propagated field (nothing at all where it is
/// `None`), and answer its name once it is READY.
async fn create_lambda_target(
    router: &MultiServiceRouter,
    gateway_id: &str,
    name: &str,
    lambda_arn: &str,
    encoding: Option<&str>,
) -> String {
    let mut lambda = json!({
        "lambdaArn": lambda_arn,
        "toolSchema": {"inlinePayload": [{
            "name": TOOL,
            "description": "answer the propagated headers it was handed",
            "inputSchema": {"type": "object"},
        }]},
    });
    if let Some(encoding) = encoding {
        lambda["propagatedHeadersEncoding"] = json!(encoding);
    }
    let created = call(
        router,
        "bedrock-agentcore",
        "POST",
        &format!("/gateways/{gateway_id}/targets/"),
        json!({
            "name": name,
            "credentialProviderConfigurations": [{"credentialProviderType": "GATEWAY_IAM_ROLE"}],
            "metadataConfiguration": {"allowedRequestHeaders": [PROBE_HEADER]},
            "targetConfiguration": {"mcp": {"lambda": lambda}},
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
    name.to_string()
}

/// One `tools/call` of `target`'s tool at the endpoint the gateway published.
async fn tools_call(router: &MultiServiceRouter, url: &str, target: &str) -> Answer {
    let rest = url
        .strip_prefix("https://")
        .expect("the published gateway URL is an https URL");
    let (host, path) = match rest.find('/') {
        Some(at) => (rest[..at].to_string(), rest[at..].to_string()),
        None => (rest.to_string(), "/".to_string()),
    };
    dispatch(
        router,
        "bedrock-agentcore",
        "POST",
        &host,
        &path,
        json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": {"name": format!("{target}___{TOOL}"), "arguments": {}},
        }),
        &[],
    )
    .await
}

/// The document the target answered, read out of the one text item of the tool result.
fn result(answer: &Answer) -> Value {
    let text = answer
        .body
        .pointer("/result/content/0/text")
        .and_then(Value::as_str)
        .unwrap_or_default();
    serde_json::from_str(text).unwrap_or(Value::Null)
}

/// RULE: the headers a target ADMITS reach it as the one
/// `bedrockAgentCorePropagatedHeaders` field of its invocation's client context, carrying the
/// same object under every encoding — nested for the default, serialized text for
/// `JSON_STRING` — and nothing the target does not admit travels at all.
#[tokio::test]
async fn a_lambda_target_is_handed_the_propagated_headers_under_the_encoding_it_states() {
    let router = router();
    let target_fn = create_function(&router, "phtarget", TARGET_HANDLER).await;
    let interceptor_fn = create_function(&router, "phint", INTERCEPTOR_HANDLER).await;
    let (gateway_id, url) =
        create_gateway(&router, "phgw", &interceptor_fn, json!(["REQUEST"]), false).await;

    // (case, the encoding the target states, the JSON type the field must be)
    //
    // The encodings are the whole of `PropagatedHeadersEncoding`
    // (`smithy_query shape=PropagatedHeadersEncoding`: JSON_NESTED, JSON_STRING), plus the
    // target that states none, which the model documents as JSON_NESTED.
    let rows: Vec<(&str, &str, Option<&str>, &str)> = vec![
        ("no encoding stated", "phtnone", None, "dict"),
        (
            "JSON_NESTED stated",
            "phtnested",
            Some("JSON_NESTED"),
            "dict",
        ),
        (
            "JSON_STRING stated",
            "phtstring",
            Some("JSON_STRING"),
            "str",
        ),
    ];
    for (case, target_name, encoding, kind) in rows {
        let target = create_lambda_target(&router, &gateway_id, target_name, &target_fn, encoding)
            .await;
        let answer = tools_call(&router, &url, &target).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the tools/call must be served, got {} with {}",
            answer.status, answer.text
        );
        let answered = result(&answer);
        assert_eq!(
            answered["kind"].as_str(),
            Some(kind),
            "case {case:?}: expected the propagated-headers field to be a {kind}, the target \
             answered {answered}"
        );
        // Whichever spelling it is, the field carries the SAME object: every header the
        // gateway propagated, under the lower-case name a header is read by.
        let field = answered["field"].clone();
        let carried: Value = match field.as_str() {
            Some(text) => serde_json::from_str(text).unwrap_or(Value::Null),
            None => field,
        };
        let mut expected = serde_json::Map::new();
        expected.insert(
            CREDENTIAL_HEADER.to_ascii_lowercase(),
            json!(CREDENTIAL_VALUE),
        );
        expected.insert(PROBE_HEADER.to_string(), json!(PROBE_VALUE));
        let expected = Value::Object(expected);
        assert_eq!(
            carried, expected,
            "case {case:?}: expected the propagated headers the interceptor set ({expected}), \
             the target was handed {carried}"
        );
        // The header no target admits travels nowhere, though the interceptor set it on the
        // very same request.
        assert!(
            carried[UNLISTED_HEADER].is_null(),
            "case {case:?}: the header {UNLISTED_HEADER:?} is not admitted by the target and \
             must not reach it, the target was handed {carried}"
        );
        // The gateway's own statement about the call stands beside the field, never inside it.
        let keys = answered["customKeys"].clone();
        for named in [
            "bedrockAgentCorePropagatedHeaders",
            "bedrockAgentCoreGatewayId",
            "bedrockAgentCoreToolName",
        ] {
            assert!(
                keys.as_array()
                    .is_some_and(|keys| keys.iter().any(|key| key.as_str() == Some(named))),
                "case {case:?}: the client context must carry {named:?}, it carried {keys}"
            );
        }
    }
}
