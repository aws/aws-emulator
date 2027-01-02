// SPDX-License-Identifier: CC0-1.0

//! A Nova Act call in CloudTrail event history, read back through CloudTrail's own
//! `LookupEvents`, with both services mounted on ONE engine.
//!
//! RULE: a service that serves a CONTROL-PLANE API call records it as a management event of
//! THAT service, whatever the call answered, so `cloudtrail:LookupEvents` reports the call
//! under its own `eventName` with the serving service's `eventSource` — the call that was
//! served and the one its handler REFUSED alike, each joined to the response its caller got by
//! the request id that response named. A value the serving API withholds is withheld from the
//! record too. A call on the CONTENTS of one resource is a DATA event instead, which is never
//! event history, so a lookup reports no record of it at all. That is how a client answers
//! "find the trace of this call", and how it tells "the attempt was refused" from "nobody
//! tried".
//!
//! The record is written by the service that SERVES the call (Nova Act, `restJson1`) and read
//! back through CloudTrail (`awsJson1_1`), so both are mounted here on one engine exactly as
//! `core/router/src/lib.rs` mounts them — which is all this suite needs, so it lives in the
//! crate that owns the recording rather than in the router's own test target.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_novaact_amazonnovaagentsdataplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region the calls below are signed for, and the Region their records are looked up in.
const REGION: &str = "us-east-1";

/// The access key id every call carries: a key IAM holds no record of, so it resolves to the
/// account's own identity, which carries no IAM policies and is allowed every action.
const ACCOUNT_KEY: &str = "EMULATORTESTKEY12345";

/// The signing name of the service under audit.
const SIGNING_NAME: &str = "nova-act";

/// The `eventSource` CloudTrail stamps on a management event of this service: its endpoint
/// prefix in CloudTrail's `<prefix>.amazonaws.com` form.
const EVENT_SOURCE: &str =
    service_com_amazonaws_novaact_amazonnovaagentsdataplane::service::management_events::EVENT_SOURCE;

/// The definition the served calls address.
const DEFINITION: &str = "audited-workflow";

/// A definition name no create of this suite ever used, which the refused read names.
const ABSENT: &str = "audited-absent";

/// The description the create carries: a value the serving API withholds from its records
/// (`WorkflowDescription` is `@sensitive`), so no record may carry it.
const WITHHELD_DESCRIPTION: &str = "a sentence no audit record may repeat";

/// What one call answered.
struct Answer {
    status: u16,
    request_id: String,
    body: Bytes,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&self.body).unwrap_or(Value::Null)
        }
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

/// Nova Act and CloudTrail on one shared engine, reached through the production router.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature is never checked here: what the credential scope carries is the key id and
    // the Region a handler reads.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_cloudtrail_cloudtrail_20131101::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router
}

/// Dispatch one request signed for `signing_name` in [`REGION`].
async fn dispatch(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Bytes,
) -> Answer {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host.clone())
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential={ACCOUNT_KEY}/20260101/{REGION}/{signing_name}/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        );
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder.body(body).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let request_id = response
        .headers()
        .get("x-amzn-RequestId")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        request_id,
        body,
    }
}

/// One `restJson1` call to Nova Act.
async fn nova_act(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Answer {
    let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
    dispatch(
        router,
        SIGNING_NAME,
        method,
        path,
        &[("content-type", "application/json")],
        payload,
    )
    .await
}

/// `cloudtrail:LookupEvents` in [`REGION`], filtered on one attribute, answering each reported
/// event's envelope paired with its parsed `CloudTrailEvent` document.
async fn lookup(
    router: &MultiServiceRouter,
    attribute_key: &str,
    attribute_value: &str,
) -> Vec<(Value, Value)> {
    let answered = dispatch(
        router,
        "cloudtrail",
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", "CloudTrail_20131101.LookupEvents"),
        ],
        Bytes::from(
            json!({
                "LookupAttributes": [{
                    "AttributeKey": attribute_key,
                    "AttributeValue": attribute_value,
                }],
                "MaxResults": 50,
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "LookupEvents({attribute_key}={attribute_value}) must succeed, got {} with {:?}",
        answered.status,
        answered.text()
    );
    answered.json()["Events"]
        .as_array()
        .unwrap_or_else(|| panic!("LookupEvents reports an Events list, got {}", answered.text()))
        .iter()
        .map(|event| {
            let raw = event["CloudTrailEvent"]
                .as_str()
                .unwrap_or_else(|| panic!("an event carries its CloudTrailEvent: {event}"));
            let document: Value = serde_json::from_str(raw)
                .unwrap_or_else(|error| panic!("CloudTrailEvent is JSON ({error}): {raw}"));
            (event.clone(), document)
        })
        .collect()
}

/// The ONE reported event of `records` whose record names request `request_id` — the join a
/// client holding a response makes.
fn joined_by_request_id(
    case: &str,
    records: &[(Value, Value)],
    request_id: &str,
) -> (Value, Value) {
    let found: Vec<&(Value, Value)> = records
        .iter()
        .filter(|(_, document)| document.get("requestID") == Some(&json!(request_id)))
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one record naming request {request_id:?}, got {found:?}"
    );
    found[0].clone()
}

#[tokio::test]
async fn nova_act_workflow_management_calls_are_in_cloudtrail_event_history() {
    let router = emulator();

    // The three management calls this suite is about: a create that changes what the account
    // holds, a read that reports it, and a read its handler REFUSED.
    let created = nova_act(
        &router,
        "PUT",
        "/workflow-definitions",
        Some(&json!({ "name": DEFINITION, "description": WITHHELD_DESCRIPTION })),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "the create must be served, got {} with {:?}",
        created.status,
        created.text()
    );
    let read = nova_act(
        &router,
        "GET",
        &format!("/workflow-definitions/{DEFINITION}"),
        None,
    )
    .await;
    assert_eq!(
        read.status,
        200,
        "the read must be served, got {} with {:?}",
        read.status,
        read.text()
    );
    let refused = nova_act(
        &router,
        "GET",
        &format!("/workflow-definitions/{ABSENT}"),
        None,
    )
    .await;
    assert_eq!(
        refused.status,
        404,
        "a definition nothing created must be refused, got {} with {:?}",
        refused.status,
        refused.text()
    );

    // Every response named its own request, which is what joins a call to its record.
    for (case, request_id) in [
        ("the create", &created.request_id),
        ("the read", &read.request_id),
        ("the refused read", &refused.request_id),
    ] {
        assert!(
            !request_id.is_empty(),
            "case {case:?}: every response names the request it answered"
        );
    }

    // The create, found the way a client finds the record of its own call.
    let (created_event, create_record) = joined_by_request_id(
        "the create",
        &lookup(&router, "EventName", "CreateWorkflowDefinition").await,
        &created.request_id,
    );
    assert_eq!(
        (
            create_record.get("eventName"),
            create_record.get("eventSource"),
            create_record.get("readOnly"),
            create_record.get("awsRegion"),
            create_record.get("managementEvent"),
            create_record.get("errorCode"),
            create_record.pointer("/requestParameters/name"),
        ),
        (
            Some(&json!("CreateWorkflowDefinition")),
            Some(&json!(EVENT_SOURCE)),
            Some(&json!(false)),
            Some(&json!(REGION)),
            Some(&json!(true)),
            None,
            Some(&json!(DEFINITION)),
        ),
        "case \"the create\": expected the served call's own record, got {create_record}"
    );
    assert_eq!(
        created_event.get("EventSource"),
        Some(&json!(EVENT_SOURCE)),
        "case \"the create\": expected the envelope of its own record, got {created_event}"
    );
    // The value the serving API withholds is withheld from the record as well: this service's
    // records carry NO KEY for such a member, so the member is absent from the document a
    // lookup reports and the sentence the caller sent is nowhere in the record.
    assert_eq!(
        create_record.pointer("/requestParameters/description"),
        None,
        "case \"the create\": expected no key at all for the withheld member, got \
         {create_record}"
    );
    assert!(
        !create_record.to_string().contains(WITHHELD_DESCRIPTION),
        "case \"the create\": a record must not carry a withheld value, got {create_record}"
    );

    // The read beside it, recorded as the read it is.
    let (_, read_record) = joined_by_request_id(
        "the read",
        &lookup(&router, "EventName", "GetWorkflowDefinition").await,
        &read.request_id,
    );
    assert_eq!(
        (
            read_record.get("readOnly"),
            read_record.get("eventSource"),
            read_record.get("errorCode"),
            read_record.pointer("/requestParameters/workflowDefinitionName"),
        ),
        (
            Some(&json!(true)),
            Some(&json!(EVENT_SOURCE)),
            None,
            Some(&json!(DEFINITION)),
        ),
        "case \"the read\": expected the served read's own record, got {read_record}"
    );

    // And the refusal: the same event name, carrying the fault the caller was answered with, so
    // "the attempt was refused" is tellable from "nobody tried".
    let (_, refused_record) = joined_by_request_id(
        "the refused read",
        &lookup(&router, "EventName", "GetWorkflowDefinition").await,
        &refused.request_id,
    );
    assert_eq!(
        (
            refused_record.get("eventSource"),
            refused_record.get("errorCode"),
            refused_record.pointer("/requestParameters/workflowDefinitionName"),
        ),
        (
            Some(&json!(EVENT_SOURCE)),
            Some(&json!("ResourceNotFoundException")),
            Some(&json!(ABSENT)),
        ),
        "case \"the refused read\": expected the refusal's own record, got {refused_record}"
    );

    // The chain under a definition beside them. A workflow RUN is one more resource of the
    // account, so its create is the management event it is; the SESSION opened inside that run
    // is a call on the run's CONTENTS, which CloudTrail classes as a data event — never event
    // history, so a lookup reports no record of it at all.
    let run = nova_act(
        &router,
        "PUT",
        &format!("/workflow-definitions/{DEFINITION}/workflow-runs"),
        Some(&json!({
            "modelId": "nova-act-v1",
            "clientInfo": { "compatibilityVersion": 1 },
        })),
    )
    .await;
    assert_eq!(
        run.status,
        201,
        "the run must be created, got {} with {:?}",
        run.status,
        run.text()
    );
    let run_id = run.json()["workflowRunId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create answers a workflowRunId, got {}", run.text()))
        .to_string();
    let session = nova_act(
        &router,
        "PUT",
        &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}/sessions"),
        Some(&json!({})),
    )
    .await;
    assert_eq!(
        session.status,
        201,
        "the session must be created, got {} with {:?}",
        session.status,
        session.text()
    );
    assert!(
        !session.request_id.is_empty(),
        "every response names the request it answered"
    );

    // The run's create is joined to its own response the same way the definition's was, so a
    // client holding that response finds that call's record and no other.
    let (_, run_record) = joined_by_request_id(
        "the run's create",
        &lookup(&router, "EventName", "CreateWorkflowRun").await,
        &run.request_id,
    );
    assert_eq!(
        (
            run_record.get("eventName"),
            run_record.get("eventSource"),
            run_record.get("readOnly"),
            run_record.get("managementEvent"),
            run_record.pointer("/requestParameters/workflowDefinitionName"),
        ),
        (
            Some(&json!("CreateWorkflowRun")),
            Some(&json!(EVENT_SOURCE)),
            Some(&json!(false)),
            Some(&json!(true)),
            Some(&json!(DEFINITION)),
        ),
        "case \"the run's create\": expected the served call's own record, got {run_record}"
    );

    // The session opened inside that run is a DATA event: a lookup reports management and
    // Insights events, so the id the caller was answered under names no record of it — neither
    // among this service's own records nor under its own event name.
    for (case, attribute_key, attribute_value) in [
        (
            "the session's create, looked up by this service",
            "EventSource",
            EVENT_SOURCE,
        ),
        (
            "the session's create, looked up by its event name",
            "EventName",
            "CreateSession",
        ),
    ] {
        let records = lookup(&router, attribute_key, attribute_value).await;
        let naming_it: Vec<&(Value, Value)> = records
            .iter()
            .filter(|(_, document)| document.get("requestID") == Some(&json!(session.request_id)))
            .collect();
        assert!(
            naming_it.is_empty(),
            "case {case:?}: a data event never reaches event history, got {naming_it:?}"
        );
    }
}
