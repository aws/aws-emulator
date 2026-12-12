// SPDX-License-Identifier: CC0-1.0

//! The ENVELOPE and the FRAMING of the answer a deployed stage gives when a Lambda proxy
//! integration produced no response the gateway can pass on.
//!
//! RULE under test: **an `AWS_PROXY` integration whose backend produced no usable proxy
//! response is answered by API Gateway's OWN fault document — the fixed text
//! `{"message": "Internal server error"}`, serialized the way the service serializes a body
//! it writes itself, with a space after the member separator and no terminator — and the
//! response FRAMES exactly
//! those bytes, so its `content-length` is their length. The document is the whole of what the
//! class carries: it names nothing of the request, the path, the function or the failure, so
//! the same bytes answer every such call. A refusal the api answers through one of its own
//! GATEWAY RESPONSES is rendered from that response type's own default template
//! (`{"message":$context.error.messageString}`) instead, which is COMPACT and terminated by
//! one newline — so the two
//! serializations are distinct on the wire, and a client that byte-compares, hashes or
//! length-checks either one reads what the service sent.**
//!
//! Why it matters: a client of a deployed REST API reads the gateway's error document rather
//! than anything the handler produced, and contract tests, response-digest caches and proxies
//! that re-frame a gateway error compare those bytes. A body one byte shorter than AWS's, or a
//! `content-length` that disagrees with the bytes that follow it, is not the payload AWS
//! returns even where the status matches.
//!
//! The rows differ along what the rule generalises over: HOW the backend failed (the handler
//! raised, it returned a document carrying no `statusCode`, it returned a value that is no
//! document at all), the SHAPE of the request that earned the answer (a body-less `GET` of a
//! single unmatched segment, a `GET` of a nested path carrying a query string, a `POST`
//! carrying a payload, a `DELETE`), and whether the path was matched by a literal resource or
//! by the greedy `{proxy+}` catch-all a proxied REST API is built around — beside the two
//! controls the answer is weighed against: a call the handler SERVES, whose body is the
//! handler's own document, and a refusal the api answers through its own gateway response,
//! whose body is the compact rendering.
//!
//! Only a suite driving two services can pin it: the function that fails is AWS Lambda's,
//! while the api, the integration and the stage are API Gateway's — so both are mounted on one
//! engine through the harness the sibling proxy suites share.

use bytes::Bytes;
use serde_json::json;

use crate::proxy_event_call_facts::{
    apigw, created_function, emulator, grant, invocation_uri, invoke, member,
    method_with_integration, resource, root_resource, Answered, ECHO_HANDLER, STAGE,
};

/// The function every method of this api is integrated with.
const FUNCTION: &str = "proxy-fault-envelope";

/// API Gateway's own document for a call it could not pass on: fixed text for the class, with
/// the space after the member separator that the service's own serializer writes. Recorded
/// behaviour of the `execute-api` data plane, which no Smithy model covers.
const FAULT_BODY: &str = r#"{"message": "Internal server error"}"#;

/// The status a proxy integration whose backend produced no proxy response earns: "If the
/// response is not in this format, API Gateway returns a 502 Bad Gateway error response."
const BAD_GATEWAY: u16 = 502;

/// The document the endpoint answers a request that addresses no method of the deployment
/// with, as that gateway response type's own default template renders it: the COMPACT
/// serialization, terminated by one newline — the two things that tell this rendering from the
/// one the service writes itself.
const NO_SUCH_METHOD_BODY: &str = "{\"message\":\"Missing Authentication Token\"}\n";

/// The media type every one of those answers declares.
const JSON: &str = "application/json";

/// The greedy catch-all a proxied REST API is built around: "a greedy path variable"
/// (`Resource$pathPart`), which matches every path under the resource that holds it.
const GREEDY: &str = "{proxy+}";

/// The ONE handler every row runs. WHICH answer it gives is chosen by the request's own
/// `mode` query parameter, so one deployment package serves every row and the rows differ in
/// how the backend failed rather than in which function answered. A request naming no mode —
/// the body-less call of the recorded instance — raises.
const HANDLER_SOURCE: &str = r#"
import json


def lambda_handler(event, context):
    mode = (event.get("queryStringParameters") or {}).get("mode") or "raise"
    if mode == "served":
        return {
            "statusCode": 200,
            "headers": {"Content-Type": "application/json"},
            "body": json.dumps({"served": event["path"]}),
        }
    if mode == "nostatus":
        return {"message": "this is not a proxy response"}
    if mode == "text":
        return "not a document at all"
    raise RuntimeError("the handler itself failed")
"#;

/// One row: the request a client makes, and the answer it is owed.
struct Row {
    case: &'static str,
    verb: &'static str,
    /// The path inside the stage, query string included.
    path: &'static str,
    /// The payload the request carries, empty for a body-less one.
    body: &'static str,
    status: u16,
    /// The body the client is owed, byte for byte, or `None` for the served control, whose
    /// body is the handler's own document and is asserted on its own.
    expected: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "a body-less GET of one unmatched segment, matched by the greedy catch-all, \
               whose handler raises",
        verb: "GET",
        path: "/nopath",
        body: "",
        status: BAD_GATEWAY,
        expected: Some(FAULT_BODY),
    },
    Row {
        case: "a GET of a nested unmatched path carrying a query string, whose handler raises",
        verb: "GET",
        path: "/deep/leaf?mode=raise",
        body: "",
        status: BAD_GATEWAY,
        expected: Some(FAULT_BODY),
    },
    Row {
        case: "a POST carrying a payload, whose handler raises",
        verb: "POST",
        path: "/orders?mode=raise",
        body: r#"{"sent":true}"#,
        status: BAD_GATEWAY,
        expected: Some(FAULT_BODY),
    },
    Row {
        case: "a DELETE whose handler returns a document carrying no statusCode",
        verb: "DELETE",
        path: "/orders/1?mode=nostatus",
        body: "",
        status: BAD_GATEWAY,
        expected: Some(FAULT_BODY),
    },
    Row {
        case: "a GET on a LITERAL resource whose handler returns no document at all",
        verb: "GET",
        path: "/items?mode=text",
        body: "",
        status: BAD_GATEWAY,
        expected: Some(FAULT_BODY),
    },
    Row {
        case: "the control: a call the handler serves, whose body is its own document",
        verb: "GET",
        path: "/items?mode=served",
        body: "",
        status: 200,
        expected: None,
    },
    Row {
        case: "the control: a request addressing no method of the deployment, rendered from \
               the api's own gateway response",
        verb: "GET",
        path: "",
        body: "",
        status: 403,
        expected: Some(NO_SUCH_METHOD_BODY),
    },
];

/// The `content-length` the answer declared, as a number.
fn declared_length(answered: &Answered) -> Option<usize> {
    answered
        .header("content-length")
        .and_then(|value| value.trim().parse().ok())
}

/// RULE: see the module docs — the bytes of the fault envelope, the framing that carries
/// them, and the compact rendering the same endpoint answers a gateway-response refusal with.
#[tokio::test]
async fn a_proxy_integration_fault_carries_the_services_own_envelope_and_frames_it() {
    let router = emulator();
    let function = created_function(&router, FUNCTION, ECHO_HANDLER, HANDLER_SOURCE).await;
    // The grant names no `SourceArn`, so WHICH method invokes the function is not what these
    // rows vary: every row's call reaches the handler.
    grant(&router, "every method", FUNCTION, "apigateway-invoke", &[]).await;

    let api = member(
        "CreateRestApi",
        &apigw(
            &router,
            "CreateRestApi",
            "POST",
            "/restapis",
            Some(json!({ "name": "proxy-fault-envelope" })),
            201,
        )
        .await,
        "id",
    );
    let root = root_resource(&router, &api).await;
    // The shape a proxied REST API is built around: one literal resource and the greedy
    // catch-all beside it, both on `ANY`, so every verb and every path under the stage reaches
    // the function — and the stage ROOT, which carries no method, is the one address the
    // deployment holds nothing for.
    let items = resource(&router, &api, &root, "items").await;
    let greedy = resource(&router, &api, &root, GREEDY).await;
    let integration = json!({
        "type": "AWS_PROXY",
        // `integrationHttpMethod` travels under its `jsonName`, which is what
        // `smithy_query(query="operation", operation="PutIntegration")` reports.
        "httpMethod": "POST",
        "uri": invocation_uri(&function),
    });
    for proxied in [&items, &greedy] {
        method_with_integration(
            &router,
            &api,
            proxied,
            "ANY",
            json!({ "authorizationType": "NONE" }),
            integration.clone(),
        )
        .await;
    }
    apigw(
        &router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;

    let mut answered_bodies: Vec<(&str, String)> = Vec::with_capacity(ROWS.len());
    for row in ROWS {
        let case = row.case;
        let answered = invoke(
            &router,
            &api,
            row.verb,
            row.path,
            &[("content-type", JSON)],
            Bytes::from_static(row.body.as_bytes()),
        )
        .await;
        assert_eq!(
            answered.status, row.status,
            "case {case:?} ({} {}): expected HTTP {}, got {} with {:?}",
            row.verb,
            row.path,
            row.status,
            answered.status,
            answered.text()
        );
        assert_eq!(
            answered.header("content-type").as_deref(),
            Some(JSON),
            "case {case:?}: expected the media type {JSON:?}, got {:?}",
            answered.header("content-type")
        );
        match row.expected {
            Some(expected) => assert_eq!(
                answered.text(),
                expected,
                "case {case:?}: expected the body {expected:?} byte for byte, got {:?}",
                answered.text()
            ),
            // The served control: the body is the handler's own document, which is what says
            // the rows above are the gateway answering rather than the function.
            None => assert_eq!(
                answered.json(),
                json!({ "served": "/items" }),
                "case {case:?}: expected the handler's own document, got {:?}",
                answered.text()
            ),
        }
        // The answer FRAMES what it carries: a declared length that disagrees with the bytes
        // that follow it is a payload no client can read back whole.
        let declared = declared_length(&answered);
        assert_eq!(
            declared,
            Some(answered.body.len()),
            "case {case:?}: expected a content-length of {} for the {} bytes answered, got \
             {declared:?}",
            answered.body.len(),
            answered.body.len()
        );
        answered_bodies.push((row.case, answered.text()));
    }

    // The two renderings are distinct ON THE WIRE, weighed on the bytes those rows were really
    // answered with: the document the gateway serializes ITSELF carries the space and no
    // terminator, while the one its gateway response's own default template rendered is the
    // compact rendering of the same kind of document, terminated by one newline.
    let rendering = |case: &str| -> (String, String) {
        let body = answered_bodies
            .iter()
            .find(|(answered_case, _)| *answered_case == case)
            .map(|(_, body)| body.clone())
            .unwrap_or_else(|| panic!("case {case:?}: no body was recorded for it"));
        let document: serde_json::Value = serde_json::from_str(&body)
            .unwrap_or_else(|error| panic!("case {case:?}: expected JSON, got {body:?}: {error}"));
        let compact = document.to_string();
        (body, compact)
    };
    let (fault, fault_compacted) = rendering(ROWS[0].case);
    assert_ne!(
        fault, fault_compacted,
        "the envelope the gateway serializes itself must not be the compact rendering of the \
         same document"
    );
    assert!(
        !fault.ends_with('\n'),
        "the envelope the gateway serializes itself must carry no terminator, got {fault:?}"
    );
    let (templated, templated_compacted) = rendering(ROWS[ROWS.len() - 1].case);
    assert_eq!(
        templated,
        format!("{templated_compacted}\n"),
        "a body a gateway response's own default template rendered must be the compact one, \
         terminated by one newline"
    );
}
