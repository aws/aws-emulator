// SPDX-License-Identifier: CC0-1.0

//! How this service words a request its own modelled constraints refuse — driven end to
//! end over the real wire path (a restJson1 request through the multi-service router into
//! the mounted service), so every assertion is about what a client observes.
//!
//! RULE under test: a value outside a modelled constraint, and a required member the
//! request left out, are refused `ValidationException` (HTTP 400) whose message states the
//! offending MEMBER PATH and the CONSTRAINT that member violated — the bound taken from
//! the model — and NOTHING of the value the caller sent. An absent member is the one
//! exception, reported as the `null` it was, which is a fact of the request's shape rather
//! than a value. The clauses are carried in AWS's envelope, which counts them. A `@pattern`
//! requirement quotes the expression the service PUBLISHES: the model's text without the
//! whole-value anchors the model writes around it.
//!
//! And the rule that decides WHETHER a request's other members are judged at all: a call
//! addressed to a resource inside an instance is authorized against that INSTANCE first, so
//! a well-formed `instanceId` naming no instance of this account is `AccessDeniedException`
//! (403) with the gateway's sentence, whatever else the request breaks.
//!
//! And the same one-sentence-per-refusal rule for the one request value no modelled
//! constraint can judge: a `nextToken` is refused by the listing that would have issued it,
//! so every paginated listing of this service answers a token it did not issue with ONE
//! `ValidationException` (400) sentence, identical whichever listing was asked.
//!
//! The rows below span the constraint classes this service's own model declares — a
//! `@range` bound, a `@length` bound on a string and on a payload, a `@pattern`, an
//! enumerated value set, and an absent `@required` member — across more than one operation,
//! because the wording belongs to the service's validation layer rather than to any
//! handler. That is also why a row may address an operation whose handler is still a
//! scaffold: the refusal happens at the boundary, before any handler runs.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::ops::types::DATA_INTEGRATION_EVENT_TYPE_VALUES;
use service_com_amazonaws_supplychain_galaxypublicapigateway::state::INSTANCE_STATE_ACTIVE;
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names this service (`scn`), which
/// is how the router picks the service that claims the request. Signature verification is
/// switched off for the test router, so the signature itself is never read.
const SCN_CREDENTIAL: &str = "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/scn/aws4_request, SignedHeaders=host, Signature=00";

/// The published bounds of the members these rows violate, as the model declares them
/// (`smithy_query(query="operation", operation="ListInstances,SendDataIntegrationEvent")`):
/// `ListInstances$maxResults` targets `InstanceMaxResults` with `@range(min: 0, max: 20)`,
/// `SendDataIntegrationEvent$data` targets `DataIntegrationEventData` with
/// `@length(min: 1, max: 1048576)`, and `$eventGroupId` targets
/// `DataIntegrationEventGroupId` with `@length(min: 1, max: 255)`.
///
/// The instances listing's page-size minimum is the one the SERVICE requires rather than the
/// zero that shape publishes: a page of none is not a page.
const MAX_RESULTS_MIN: i64 = 1;
const MAX_RESULTS_MAX: i64 = 20;
const DATA_MAX_LENGTH: usize = 1_048_576;
const EVENT_GROUP_ID_MIN_LENGTH: usize = 1;

/// The smallest page size that still reports an instance, so the first page of `ListInstances`
/// leaves a record behind and the listing issues a token for it.
const SMALLEST_REPORTING_PAGE: i64 = 1;

/// The `@range` MINIMUM each paginated listing's own page-size shape declares, which is the
/// bound a refusal of that listing's page size quotes
/// (`smithy_query(query="shape", shape="InstanceMaxResults,DataLakeNamespaceMaxResults,DataLakeDatasetMaxResults,DataIntegrationFlowMaxResults,DataIntegrationFlowExecutionMaxResults,DataIntegrationEventMaxResults", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`).
/// Three of the six declare zero and three declare one; every one of them declares twenty as
/// its maximum ([`MAX_RESULTS_MAX`]).
///
/// The INSTANCES listing is the one member whose published floor the service does not hold to:
/// its validator refuses a page of none, naming ONE, so that is the bound its refusal quotes
/// ([`MAX_RESULTS_MIN`]).
const MODELLED_PAGE_SIZE_MINIMA: &[(&str, i64)] = &[
    ("ListInstances", MAX_RESULTS_MIN),
    ("ListDataLakeNamespaces", 1),
    ("ListDataLakeDatasets", 0),
    ("ListDataIntegrationFlows", 0),
    ("ListDataIntegrationFlowExecutions", 1),
    ("ListDataIntegrationEvents", 1),
];

/// The minimum page `listing` serves ([`MODELLED_PAGE_SIZE_MINIMA`]).
fn modelled_page_size_minimum(listing: &str) -> i64 {
    MODELLED_PAGE_SIZE_MINIMA
        .iter()
        .find(|(named, _)| *named == listing)
        .map(|(_, minimum)| *minimum)
        .unwrap_or_else(|| panic!("{listing} is a paginated listing with a declared minimum"))
}

/// The `@pattern` of the modelled `UUID` shape every `instanceId` and `executionId`
/// targets, exactly as the model declares it
/// (`smithy_query(query="shape", shape="UUID", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`).
const UUID_PATTERN: &str = "^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$";

/// The `@pattern` of `DataIntegrationFlowName`, the shape the flow-execution URI's
/// `flowName` label targets
/// (`smithy_query(query="operation", operation="GetDataIntegrationFlowExecution")`).
const FLOW_NAME_PATTERN: &str = "^[A-Za-z0-9-]+$";

/// The published maximum length of `DataIntegrationFlowName`, from the same source.
const FLOW_NAME_MAX_LENGTH: usize = 256;

/// The `@pattern` of `DataLakeNamespaceName`, the shape the namespace URI's `name` label
/// targets (`smithy_query(query="operation", operation="CreateDataLakeNamespace")`).
const NAMESPACE_NAME_PATTERN: &str = "^[a-z0-9_]+$";

/// `pattern` as this service PUBLISHES it, through the tree's one statement of that
/// rendering (`service_common::validation::unanchored`) — the same reading the service
/// renders with, so a row cannot pass by agreeing with a second copy of the rule written
/// here.
fn published(pattern: &str) -> String {
    ::service_common::validation::unanchored(pattern)
}

/// The value set of `DataIntegrationEventType` as the SERVICE publishes it: its own
/// enumeration order, which is the order a refusal lists the admitted values in and is neither
/// the order the model declares its members in
/// (`smithy_query(query="shape", shape="DataIntegrationEventType", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`)
/// nor the sorted order the crate's own `DATA_INTEGRATION_EVENT_TYPE_VALUES` holds them in.
/// Written out HERE rather than read from the crate: the set a refusal lists is the
/// requirement, so a drift in the constant the service answers from fails this suite instead
/// of travelling with it.
const PUBLISHED_EVENT_TYPE_VALUES: [&str; 16] = [
    "scn.data.dataset",
    "scn.data.processheader",
    "scn.data.inboundorder",
    "scn.data.supplyplan",
    "scn.data.processoperation",
    "scn.data.shipment",
    "scn.data.forecast",
    "scn.data.shipmentstop",
    "scn.data.processproduct",
    "scn.data.inboundorderlineschedule",
    "scn.data.reservation",
    "scn.data.inventorylevel",
    "scn.data.inboundorderline",
    "scn.data.shipmentstoporder",
    "scn.data.outboundshipment",
    "scn.data.outboundorderline",
];

/// The emulator under test: one engine, one service, driven through the router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Send one request and return its HTTP status, its `x-amzn-errortype` header (the one a
    /// restJson1 client resolves an error shape from) and its JSON body.
    async fn send_detailed(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, String, Value) {
        let body_bytes = match &body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize request body")),
            None => Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://scn.us-east-1.amazonaws.com{path}"))
            .header("host", "scn.us-east-1.amazonaws.com")
            .header("authorization", SCN_CREDENTIAL)
            .header("content-type", "application/json")
            .body(body_bytes)
            .expect("build the request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "{method} {path}: body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        (status, error_type, parsed)
    }

    /// Send one request and return its HTTP status and JSON body.
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let (status, _, parsed) = self.send_detailed(method, path, body).await;
        (status, parsed)
    }

    /// A live instance of this account, returning its `instanceId`.
    async fn given_instance(&self) -> String {
        let (status, body) = self.send("POST", "/api/instance", Some(json!({}))).await;
        assert_eq!(
            status, 200,
            "CreateInstance expected 200, got {status} with {body}"
        );
        body["instance"]["instanceId"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateInstance carried no instanceId: {body}"))
            .to_string()
    }
}

/// The error code a refusal envelope carries.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The sentence a refusal envelope carries.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// AWS's envelope over ONE clause.
fn one_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The clause a violation of `requirement` at `path` states: the member and the
/// requirement, and no value.
fn clause(path: &str, requirement: &str) -> String {
    format!("Value at '{path}' failed to satisfy constraint: {requirement}")
}

/// The URI `SendDataIntegrationEvent` is addressed at, as the model's `http` trait spells
/// it.
fn send_event_path(instance_id: &str) -> String {
    format!("/api-data/data-integration/instance/{instance_id}/data-integration-events")
}

/// The URI `GetDataIntegrationFlowExecution` is addressed at.
fn flow_execution_path(instance_id: &str, flow_name: &str, execution_id: &str) -> String {
    format!(
        "/api-data/data-integration/instance/{instance_id}/data-integration-flows/{flow_name}\
         /executions/{execution_id}"
    )
}

/// The URI `ListDataIntegrationFlows` is addressed at.
fn list_flows_path(instance_id: &str) -> String {
    format!("/api/data-integration/instance/{instance_id}/data-integration-flows")
}

/// The URI the namespace operations are addressed at.
fn namespace_path(instance_id: &str, name: &str) -> String {
    format!("/api/datalake/instance/{instance_id}/namespaces/{name}")
}

/// An `executionId` of the modelled `UUID` form.
const VALID_EXECUTION_ID: &str = "00000001-0000-4000-8000-000000000001";

/// A well-formed `instanceId` — the modelled `UUID` shape admits it — that names no
/// instance of this account.
const UNKNOWN_INSTANCE: &str = "00000000-0000-4000-8000-000000000000";

/// The canonical account id this emulator serves (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// The URI prefix the DATA LAKE API of this gateway serves its routes under, as the model's
/// own `@http` patterns spell it.
const DATA_LAKE_URI_PREFIX: &str = "/api/datalake/";

/// The sentence the DATA LAKE API refuses a call addressed to an instance this account does
/// not hold with: the whole sentence is fixed, and it names neither the instance nor the
/// account.
const DATA_LAKE_DENIAL_SENTENCE: &str = "Access denied, instance not belong to account";

/// The sentence the API serving `path` refuses a call addressed to an instance this account
/// does not hold with: the data lake states its own fixed sentence
/// ([`DATA_LAKE_DENIAL_SENTENCE`]), and every other API of this gateway one that is fixed
/// except for the `instanceId` the request's URI carried and the account the request was
/// served for.
fn expected_authorization_failure(path: &str, instance_id: &str) -> String {
    if path.starts_with(DATA_LAKE_URI_PREFIX) {
        return DATA_LAKE_DENIAL_SENTENCE.to_string();
    }
    format!(
        "Authorization Failed (Public). The instanceId {instance_id} does not exist, or does not \
         belong to the account {ACCOUNT}"
    )
}

/// RULE: the clause names the member and the constraint, never the value — across every
/// constraint class this service's model declares, and across operations.
#[tokio::test]
async fn a_constraint_refusal_names_the_member_and_the_requirement_only() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    // A payload one byte past the modelled maximum: the smallest value the bound refuses.
    let oversized = "x".repeat(DATA_MAX_LENGTH + 1);
    let valid_event = json!({
        "eventType": DATA_INTEGRATION_EVENT_TYPE_VALUES[0],
        "eventGroupId": "group-one",
        "data": "{}",
    });

    // Rows: (case, the call, the clause the refusal must carry, the value the caller sent
    // and the message must not quote).
    let rows: Vec<(&str, (u16, Value), String, String)> = vec![
        (
            "a @range maximum, one past the bound",
            emulator
                .send("GET", &format!("/api/instance?maxResults={}", MAX_RESULTS_MAX + 1), None)
                .await,
            clause(
                "maxResults",
                &format!("Member must have value less than or equal to {MAX_RESULTS_MAX}"),
            ),
            (MAX_RESULTS_MAX + 1).to_string(),
        ),
        (
            "a @range maximum, far past the bound",
            emulator
                .send("GET", "/api/instance?maxResults=4096", None)
                .await,
            clause(
                "maxResults",
                &format!("Member must have value less than or equal to {MAX_RESULTS_MAX}"),
            ),
            "4096".to_string(),
        ),
        (
            // The clause quotes the bound the service holds this member to, which for the
            // instances listing is one: a page of none is not a page.
            "a @range minimum, one below the modelled bound",
            emulator
                .send("GET", &format!("/api/instance?maxResults={}", MAX_RESULTS_MIN - 1), None)
                .await,
            clause(
                "maxResults",
                &format!("Member must have value greater than or equal to {MAX_RESULTS_MIN}"),
            ),
            (MAX_RESULTS_MIN - 1).to_string(),
        ),
        (
            "a @range minimum, far below the modelled bound",
            emulator
                .send("GET", "/api/instance?maxResults=-4096", None)
                .await,
            clause(
                "maxResults",
                &format!("Member must have value greater than or equal to {MAX_RESULTS_MIN}"),
            ),
            "-4096".to_string(),
        ),
        (
            "a @length maximum on a @sensitive payload",
            emulator
                .send(
                    "POST",
                    &send_event_path(&instance_id),
                    Some(json!({
                        "eventType": DATA_INTEGRATION_EVENT_TYPE_VALUES[0],
                        "eventGroupId": "group-one",
                        "data": oversized,
                    })),
                )
                .await,
            clause(
                "data",
                &format!("Member must have length less than or equal to {DATA_MAX_LENGTH}"),
            ),
            oversized[..64].to_string(),
        ),
        (
            "a @length minimum on a string",
            emulator
                .send(
                    "POST",
                    &send_event_path(&instance_id),
                    Some(json!({
                        "eventType": DATA_INTEGRATION_EVENT_TYPE_VALUES[0],
                        "eventGroupId": "",
                        "data": "{}",
                    })),
                )
                .await,
            clause(
                "eventGroupId",
                &format!(
                    "Member must have length greater than or equal to {EVENT_GROUP_ID_MIN_LENGTH}"
                ),
            ),
            String::new(),
        ),
        (
            "a @pattern, on a value of the right length",
            emulator
                .send(
                    "POST",
                    &send_event_path("gggggggg-gggg-gggg-gggg-gggggggggggg"),
                    Some(valid_event.clone()),
                )
                .await,
            clause(
                "instanceId",
                &format!(
                    "Member must satisfy regular expression pattern: {}",
                    published(UUID_PATTERN)
                ),
            ),
            "gggggggg-gggg-gggg-gggg-gggggggggggg".to_string(),
        ),
        (
            "a value outside an enumerated set",
            emulator
                .send(
                    "POST",
                    &send_event_path(&instance_id),
                    Some(json!({
                        "eventType": "scn.data.nothing",
                        "eventGroupId": "group-one",
                        "data": "{}",
                    })),
                )
                .await,
            clause(
                "eventType",
                &format!(
                    "Member must satisfy enum value set: [{}]",
                    PUBLISHED_EVENT_TYPE_VALUES.join(", ")
                ),
            ),
            "scn.data.nothing".to_string(),
        ),
    ];

    for (case, (status, body), clause, sent) in rows {
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message,
            one_error(&clause),
            "case {case:?}: expected the member-and-requirement wording, got {message:?}"
        );
        if !sent.is_empty() {
            assert!(
                !message.contains(&sent),
                "case {case:?}: the message must not quote the value the caller sent, got \
                 {message:?}"
            );
        }
        // A payload is never summarised either: no byte count stands in for it.
        assert!(
            !message.contains("bytes"),
            "case {case:?}: the message must not describe the value at all, got {message:?}"
        );
    }
}

/// RULE: a required member the request left out is reported as the `null` it was, at its
/// own member path — the one case where the clause names anything about the value.
#[tokio::test]
async fn an_absent_required_member_is_reported_as_null() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;

    // Rows differ along WHICH required member of one operation the request omits.
    let rows = [
        (
            "no eventType",
            json!({ "eventGroupId": "group-one", "data": "{}" }),
            "eventType",
        ),
        (
            "no eventGroupId",
            json!({ "eventType": DATA_INTEGRATION_EVENT_TYPE_VALUES[0], "data": "{}" }),
            "eventGroupId",
        ),
        (
            "no data",
            json!({
                "eventType": DATA_INTEGRATION_EVENT_TYPE_VALUES[0],
                "eventGroupId": "group-one",
            }),
            "data",
        ),
    ];

    for (case, request, member) in rows {
        let (status, body) = emulator
            .send("POST", &send_event_path(&instance_id), Some(request))
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body),
            one_error(&format!(
                "Value null at '{member}' failed to satisfy constraint: Member must not be null"
            )),
            "case {case:?}: expected the absent-member wording, got {body}"
        );
    }
}

/// RULE: a `@pattern` requirement quotes the expression the service PUBLISHES — the
/// model's text without the whole-value anchors the model writes around it — so a client
/// that lifts the expression out of the message and re-validates locally is held to the
/// expression the service advertises.
///
/// The rows span the `@pattern`-carrying label shapes of this service's model and more than
/// one operation, because the rendering belongs to the service's validation layer rather
/// than to any handler: `UUID` (the shape `instanceId` and `executionId` target),
/// `DataIntegrationFlowName` and `DataLakeNamespaceName`. Each row addresses a LIVE
/// instance except the one whose offending member IS the `instanceId`.
#[tokio::test]
async fn a_pattern_requirement_quotes_the_expression_without_the_models_anchors() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    let valid_event = json!({
        "eventType": DATA_INTEGRATION_EVENT_TYPE_VALUES[0],
        "eventGroupId": "group-one",
        "data": "{}",
    });

    // Rows: (case, the call, the member the clause names, the pattern the model declares
    // for it).
    let rows: Vec<(&str, (u16, Value), &str, &str)> = vec![
        (
            "the instanceId of a data-plane send",
            emulator
                .send(
                    "POST",
                    &send_event_path("gggggggg-gggg-gggg-gggg-gggggggggggg"),
                    Some(valid_event.clone()),
                )
                .await,
            "instanceId",
            UUID_PATTERN,
        ),
        (
            "an executionId of the right length and the wrong alphabet",
            emulator
                .send(
                    "GET",
                    &flow_execution_path(
                        &instance_id,
                        "orders-flow",
                        "GGGGGGGG-GGGG-GGGG-GGGG-GGGGGGGGGGGG",
                    ),
                    None,
                )
                .await,
            "executionId",
            UUID_PATTERN,
        ),
        (
            "a flowName carrying a character its shape does not admit",
            emulator
                .send(
                    "GET",
                    &flow_execution_path(&instance_id, "orders_flow", VALID_EXECUTION_ID),
                    None,
                )
                .await,
            "flowName",
            FLOW_NAME_PATTERN,
        ),
        (
            "a namespace name carrying uppercase",
            emulator
                .send("PUT", &namespace_path(&instance_id, "Orders"), Some(json!({})))
                .await,
            "name",
            NAMESPACE_NAME_PATTERN,
        ),
    ];

    for (case, (status, body), member, pattern) in rows {
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message,
            one_error(&clause(
                member,
                &format!(
                    "Member must satisfy regular expression pattern: {}",
                    published(pattern)
                )
            )),
            "case {case:?}: expected the published expression {:?}, got {message:?}",
            published(pattern)
        );
        // The anchored spelling is the model's own, and the service publishes neither it
        // nor a bare anchor.
        assert!(
            !message.contains(pattern) && !message.contains('^') && !message.contains('$'),
            "case {case:?}: the message must not carry the model's anchors, got {message:?}"
        );
    }
}

/// RULE: a resource NAME inside an instance is held to its modelled constraint only once
/// the addressed INSTANCE is authorized, so a well-formed `instanceId` naming no instance
/// of this account is refused `AccessDeniedException` (403) with the gateway's sentence and
/// the flow name is never judged — whatever that name says.
///
/// The rows span the ways a name breaks its shape (`DataIntegrationFlowName`: `@length
/// 1..256`, `@pattern ^[A-Za-z0-9-]+$`) as well as names the shape admits, so the answer
/// does not depend on the name at all.
#[tokio::test]
async fn an_unknown_instance_is_authorized_before_the_flow_name_is_judged() {
    let emulator = Emulator::new();

    // Rows differ along HOW the flow name the request carries breaks its modelled
    // constraint — the expression's alphabet, a percent-escaped character outside it, and
    // the published length bound — plus one name the shape admits, so the answer is the
    // same whatever the name says.
    let rows: [(&str, String); 5] = [
        (
            "a name carrying a character the expression does not admit",
            "orders_flow".to_string(),
        ),
        (
            "a name whose escaped character is outside the expression",
            "orders%20flow".to_string(),
        ),
        (
            "a name one character past the published maximum length",
            "f".repeat(FLOW_NAME_MAX_LENGTH + 1),
        ),
        (
            "a name of digits and hyphens, inside the expression",
            "2026-orders".to_string(),
        ),
        (
            "a name the shape admits that no flow was ever created under",
            "orders-flow".to_string(),
        ),
    ];

    for (case, flow_name) in rows {
        let path = flow_execution_path(UNKNOWN_INSTANCE, &flow_name, VALID_EXECUTION_ID);
        let (status, error_type, body) = emulator.send_detailed("GET", &path, None).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (403, "AccessDeniedException"),
            "case {case:?}: expected 403 AccessDeniedException, got {status} with {body}"
        );
        // The header a restJson1 client resolves the error SHAPE from must name it too.
        assert!(
            error_type.contains("AccessDeniedException"),
            "case {case:?}: expected an x-amzn-errortype naming AccessDeniedException, got \
             {error_type:?}"
        );
        let message = error_message(&body);
        assert_eq!(
            message,
            expected_authorization_failure(&path, UNKNOWN_INSTANCE),
            "case {case:?}: expected the gateway's authorization sentence, got {message:?}"
        );
        assert!(
            !message.contains("validation error") && !message.contains("flowName"),
            "case {case:?}: the flow name must not be judged at all, got {message:?}"
        );
    }
}

/// RULE, the other side of the one above: the IDENTIFIER labels and the body members are
/// held to their modelled constraints BEFORE the instance is authorized — a value that is
/// not of the form the service mints names nothing it could authorize — and a resource name
/// outside its own constraint under an instance this account DOES hold is still refused as
/// the bad request it is, with the clause the boundary states.
#[tokio::test]
async fn an_identifier_or_body_member_is_judged_before_the_instance_is_authorized() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;

    // Rows: (case, the call, the message the refusal must carry). The rows naming
    // UNKNOWN_INSTANCE are the ones that pin the order: the member is refused even though
    // the instance would not have been authorized.
    let rows: Vec<(&str, (u16, Value), String)> = vec![
        (
            "a malformed executionId under an instance this account does not hold",
            emulator
                .send(
                    "GET",
                    &flow_execution_path(
                        UNKNOWN_INSTANCE,
                        "orders-flow",
                        "GGGGGGGG-GGGG-GGGG-GGGG-GGGGGGGGGGGG",
                    ),
                    None,
                )
                .await,
            one_error(&clause(
                "executionId",
                &format!(
                    "Member must satisfy regular expression pattern: {}",
                    published(UUID_PATTERN)
                ),
            )),
        ),
        (
            "a body member below its modelled length under an instance this account does \
             not hold",
            emulator
                .send(
                    "POST",
                    &send_event_path(UNKNOWN_INSTANCE),
                    Some(json!({
                        "eventType": DATA_INTEGRATION_EVENT_TYPE_VALUES[0],
                        "eventGroupId": "",
                        "data": "{}",
                    })),
                )
                .await,
            one_error(&clause(
                "eventGroupId",
                &format!(
                    "Member must have length greater than or equal to \
                     {EVENT_GROUP_ID_MIN_LENGTH}"
                ),
            )),
        ),
        (
            "an instanceId of the right length and the wrong alphabet",
            emulator
                .send(
                    "GET",
                    &flow_execution_path(
                        "gggggggg-gggg-gggg-gggg-gggggggggggg",
                        "orders-flow",
                        VALID_EXECUTION_ID,
                    ),
                    None,
                )
                .await,
            one_error(&clause(
                "instanceId",
                &format!(
                    "Member must satisfy regular expression pattern: {}",
                    published(UUID_PATTERN)
                ),
            )),
        ),
        (
            // Shorter than the modelled length as well, so the envelope carries both
            // clauses the walk found, in the order it found them.
            "an instanceId shorter than the modelled length",
            emulator
                .send(
                    "GET",
                    &flow_execution_path("not-a-uuid", "orders-flow", VALID_EXECUTION_ID),
                    None,
                )
                .await,
            format!(
                "2 validation errors detected: {}; {}",
                clause(
                    "instanceId",
                    "Member must have length greater than or equal to 36"
                ),
                clause(
                    "instanceId",
                    &format!(
                        "Member must satisfy regular expression pattern: {}",
                        published(UUID_PATTERN)
                    )
                ),
            ),
        ),
        (
            "a flowName outside its pattern under a live instance",
            emulator
                .send(
                    "GET",
                    &flow_execution_path(&instance_id, "orders_flow", VALID_EXECUTION_ID),
                    None,
                )
                .await,
            one_error(&clause(
                "flowName",
                &format!(
                    "Member must satisfy regular expression pattern: {}",
                    published(FLOW_NAME_PATTERN)
                ),
            )),
        ),
        (
            "a page size past the modelled maximum under a live instance",
            emulator
                .send(
                    "GET",
                    &format!(
                        "{}?maxResults={}",
                        list_flows_path(&instance_id),
                        MAX_RESULTS_MAX + 1
                    ),
                    None,
                )
                .await,
            one_error(&clause(
                "maxResults",
                &format!("Member must have value less than or equal to {MAX_RESULTS_MAX}"),
            )),
        ),
    ];

    for (case, (status, body), expected) in rows {
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the member-and-requirement wording, got {message:?}"
        );
    }
}

/// A second well-formed `instanceId` naming no instance of this account, so the one
/// variable part of the gateway's sentence is seen taking more than one value.
const OTHER_UNKNOWN_INSTANCE: &str = "ffffffff-ffff-4fff-bfff-ffffffffffff";

/// An `eventId` of the modelled `UUID` form.
const VALID_EVENT_ID: &str = "00000002-0000-4000-8000-000000000002";

/// A `DataIntegrationFlowName` the shape admits.
const FLOW_NAME: &str = "orders-flow";

/// A `DataLakeNamespaceName` the shape admits and the service does not reserve.
const NAMESPACE_NAME: &str = "orders";

/// A `DataLakeDatasetName` the shape admits.
const DATASET_NAME: &str = "shipment_lines";

/// The smallest `DataLakeDatasetSchema` the model admits (`fields` is `@length` 1..500), so
/// a dataset write reaches its handler rather than being refused at the boundary.
fn minimal_dataset_schema() -> Value {
    json!({
        "name": "MinimalSchema",
        "fields": [{ "name": "id", "type": "STRING", "isRequired": true }],
    })
}

/// The smallest flow payload the model admits: one S3 source, no transformation, an S3
/// target — so a flow write reaches its handler rather than being refused at the boundary
/// for an absent `@required` member.
fn minimal_flow_body() -> Value {
    json!({
        "sources": [{
            "sourceType": "S3",
            "sourceName": "orders",
            "s3Source": { "bucketName": "supply-landing", "prefix": "orders/" },
        }],
        "transformation": { "transformationType": "NONE" },
        "target": {
            "targetType": "S3",
            "s3Target": { "bucketName": "supply-exports", "prefix": "orders/" },
        },
    })
}

/// EVERY instance-scoped route of this service, addressed at `instance_id`: the operation,
/// its method, its URI as the model's `http` trait spells it, and a body the model's
/// `@required` members admit, so each request reaches its handler's authorization step
/// rather than stopping at the boundary walk.
///
/// SOURCE of the list: the operations whose `instanceId` names the instance a resource lives
/// INSIDE
/// (`smithy_query(query="digest", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`)
/// and that model `AccessDeniedException` for it — the data-integration flows, their
/// executions, the data-integration events and the data-lake namespaces and datasets, reads
/// and writes alike. The instance operations themselves are not here (the instance IS their
/// resource, so an unknown one is their own not-found), nor are the tagging operations,
/// which address a resource by ARN, nor the withdrawn bill-of-materials import API, which
/// refuses every caller whatever it addresses.
fn instance_scoped_routes(instance_id: &str) -> Vec<(&'static str, &'static str, String, Option<Value>)> {
    let flow_path =
        format!("/api/data-integration/instance/{instance_id}/data-integration-flows/{FLOW_NAME}");
    let namespace = namespace_path(instance_id, NAMESPACE_NAME);
    let dataset = format!(
        "/api/datalake/instance/{instance_id}/namespaces/{NAMESPACE_NAME}/datasets/{DATASET_NAME}"
    );
    let event = json!({
        "eventType": DATA_INTEGRATION_EVENT_TYPE_VALUES[0],
        "eventGroupId": "group-one",
        "data": "{}",
    });
    vec![
        (
            "CreateDataIntegrationFlow",
            "PUT",
            flow_path.clone(),
            Some(minimal_flow_body()),
        ),
        ("GetDataIntegrationFlow", "GET", flow_path.clone(), None),
        (
            "UpdateDataIntegrationFlow",
            "PATCH",
            flow_path.clone(),
            Some(minimal_flow_body()),
        ),
        ("DeleteDataIntegrationFlow", "DELETE", flow_path, None),
        (
            "ListDataIntegrationFlows",
            "GET",
            list_flows_path(instance_id),
            None,
        ),
        (
            "GetDataIntegrationFlowExecution",
            "GET",
            flow_execution_path(instance_id, FLOW_NAME, VALID_EXECUTION_ID),
            None,
        ),
        (
            "ListDataIntegrationFlowExecutions",
            "GET",
            format!(
                "/api-data/data-integration/instance/{instance_id}/data-integration-flows\
                 /{FLOW_NAME}/executions"
            ),
            None,
        ),
        (
            "GetDataIntegrationEvent",
            "GET",
            format!(
                "/api-data/data-integration/instance/{instance_id}/data-integration-events\
                 /{VALID_EVENT_ID}"
            ),
            None,
        ),
        (
            "ListDataIntegrationEvents",
            "GET",
            send_event_path(instance_id),
            None,
        ),
        (
            "SendDataIntegrationEvent",
            "POST",
            send_event_path(instance_id),
            Some(event),
        ),
        (
            "CreateDataLakeNamespace",
            "PUT",
            namespace.clone(),
            Some(json!({})),
        ),
        ("GetDataLakeNamespace", "GET", namespace.clone(), None),
        (
            "UpdateDataLakeNamespace",
            "PATCH",
            namespace.clone(),
            Some(json!({ "description": "the orders namespace" })),
        ),
        ("DeleteDataLakeNamespace", "DELETE", namespace, None),
        (
            "ListDataLakeNamespaces",
            "GET",
            format!("/api/datalake/instance/{instance_id}/namespaces"),
            None,
        ),
        (
            "ListDataLakeDatasets",
            "GET",
            format!("/api/datalake/instance/{instance_id}/namespaces/{NAMESPACE_NAME}/datasets"),
            None,
        ),
        (
            "CreateDataLakeDataset",
            "PUT",
            dataset.clone(),
            Some(json!({ "schema": minimal_dataset_schema() })),
        ),
        ("GetDataLakeDataset", "GET", dataset.clone(), None),
        (
            "UpdateDataLakeDataset",
            "PATCH",
            dataset.clone(),
            Some(json!({ "description": "the orders dataset" })),
        ),
        ("DeleteDataLakeDataset", "DELETE", dataset, None),
    ]
}

/// RULE: an instance-scoped call whose `instanceId` names no instance of the calling account
/// is refused `AccessDeniedException` (HTTP 403) carrying the sentence the API serving the
/// route states for that refusal — the same status, the same error shape and the same
/// sentence on every route of one API, reads and writes alike, because the decision belongs
/// to the gateway's authorization step rather than to any one operation.
///
/// The rows span EVERY instance-scoped route of this service
/// ([`instance_scoped_routes`]) — four HTTP methods, bodied and bodiless requests, single
/// reads, listings, creates, updates, deletes and a data-plane send, over both APIs that
/// word the denial — crossed with two
/// well-formed `instanceId`s that name no instance, which is the data-integration sentence's
/// one variable part.
#[tokio::test]
async fn every_instance_scoped_route_refuses_an_unknown_instance_with_the_gateway_sentence() {
    let emulator = Emulator::new();

    for unknown in [UNKNOWN_INSTANCE, OTHER_UNKNOWN_INSTANCE] {
        for (route, method, path, request) in instance_scoped_routes(unknown) {
            let case = format!("{route} addressed at {unknown}");
            let (status, error_type, body) =
                emulator.send_detailed(method, &path, request).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (403, "AccessDeniedException"),
                "case {case:?}: expected 403 AccessDeniedException, got {status} with {body}"
            );
            // The header a restJson1 client resolves the error SHAPE from must name it too.
            assert!(
                error_type.contains("AccessDeniedException"),
                "case {case:?}: expected an x-amzn-errortype naming AccessDeniedException, got \
                 {error_type:?}"
            );
            let message = error_message(&body);
            assert_eq!(
                message,
                expected_authorization_failure(&path, unknown),
                "case {case:?}: expected the serving API's authorization sentence, got \
                 {message:?}"
            );
        }
    }
}

/// RULE, the other side of the one above: an instance this account DOES hold passes the
/// gateway's authorization step on every instance-scoped route, so no such call is answered
/// that refusal — whatever the route then makes of the resource it addresses.
///
/// Driven over the same every-route table, so the shared decision is exercised for both of
/// its answers rather than only for the refusal.
#[tokio::test]
async fn every_instance_scoped_route_authorizes_an_instance_this_account_holds() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;

    for (route, method, path, request) in instance_scoped_routes(&instance_id) {
        let case = format!("{route} addressed at a live instance");
        let refusal = expected_authorization_failure(&path, &instance_id);
        let (status, _, body) = emulator.send_detailed(method, &path, request).await;
        assert_ne!(
            status, 403,
            "case {case:?}: an instance this account holds must pass the authorization step, \
             got {status} with {body}"
        );
        let message = error_message(&body);
        assert_ne!(
            message, refusal,
            "case {case:?}: an instance this account holds must not be refused the gateway's \
             authorization sentence, got {message:?}"
        );
    }
}

/// The sentence EVERY paginated listing of this service refuses a `nextToken` it did not
/// issue with: fixed, carrying nothing of the request, and naming neither the listing that
/// was asked nor the resource it pages over.
///
/// Written out HERE rather than read from the crate: the wording is the requirement, so a
/// drift in the constant the handlers answer from fails this suite instead of travelling
/// with it.
const UNISSUED_TOKEN_SENTENCE: &str = "nextToken is not a pagination token this service issued";

/// EVERY paginated listing of this service, addressed at `instance_id` and carrying `token`
/// in the `nextToken` `@httpQuery` each of them binds: the operation, and its URI as the
/// model's `http` trait spells it.
///
/// SOURCE of the list: the operations the model marks `paginated` with `inputToken:
/// nextToken`
/// (`smithy_query(query="operation", operation="ListInstances,ListDataLakeNamespaces,ListDataLakeDatasets,ListDataIntegrationFlows,ListDataIntegrationFlowExecutions,ListDataIntegrationEvents", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`).
/// `ListTagsForResource` is NOT among them: it models no `nextToken` and pages over nothing.
fn paginated_listings(instance_id: &str, token: &str) -> Vec<(&'static str, String)> {
    paginated_listings_with_query(instance_id, &format!("nextToken={token}"))
}

/// EVERY paginated listing of this service, addressed at `instance_id` and asked for a page
/// of `max_results` through the `maxResults` `@httpQuery` each of them binds.
fn paginated_listings_at_page_size(
    instance_id: &str,
    max_results: i64,
) -> Vec<(&'static str, String)> {
    paginated_listings_with_query(instance_id, &format!("maxResults={max_results}"))
}

/// EVERY paginated listing of this service, addressed at `instance_id` with `query` as its
/// query string — the one table of listing URIs, so a rule about all of them is driven over
/// the same list whatever it asks each listing for.
fn paginated_listings_with_query(instance_id: &str, query: &str) -> Vec<(&'static str, String)> {
    vec![
        ("ListInstances", format!("/api/instance?{query}")),
        (
            "ListDataLakeNamespaces",
            format!("/api/datalake/instance/{instance_id}/namespaces?{query}"),
        ),
        (
            "ListDataLakeDatasets",
            format!(
                "/api/datalake/instance/{instance_id}/namespaces/{NAMESPACE_NAME}/datasets\
                 ?{query}"
            ),
        ),
        (
            "ListDataIntegrationFlows",
            format!("{}?{query}", list_flows_path(instance_id)),
        ),
        (
            "ListDataIntegrationFlowExecutions",
            format!(
                "/api-data/data-integration/instance/{instance_id}/data-integration-flows\
                 /{FLOW_NAME}/executions?{query}"
            ),
        ),
        (
            "ListDataIntegrationEvents",
            format!("{}?{query}", send_event_path(instance_id)),
        ),
    ]
}

/// RULE: a listing's page size is held to the `@range` its OWN member declares, so a request
/// asking for fewer than that member's minimum is refused `ValidationException` (HTTP 400)
/// stating the member and the minimum the MODEL declares for it — the same wording on every
/// paginated listing, each quoting its own bound.
///
/// The rows span EVERY paginated listing of this service
/// ([`paginated_listings_with_query`]) — three whose page-size shape declares a minimum of
/// zero and three that declare one — crossed with a page size at and below that member's own
/// minimum.
#[tokio::test]
async fn every_paginated_listing_refuses_a_page_size_below_its_members_modelled_minimum() {
    let emulator = Emulator::new();
    let instance_id = given_pageable_instance(&emulator).await;

    // Rows: one below the member's own minimum, and far below it.
    for (form, steps_below) in [("a page one below its minimum", 1), ("a page far below it", 7)] {
        for (listing, _) in paginated_listings_with_query(&instance_id, "") {
            let minimum = modelled_page_size_minimum(listing);
            let expected = one_error(&clause(
                "maxResults",
                &format!("Member must have value greater than or equal to {minimum}"),
            ));
            let path = paginated_listings_at_page_size(&instance_id, minimum - steps_below)
                .into_iter()
                .find(|(named, _)| *named == listing)
                .map(|(_, path)| path)
                .expect("the listing is in the table it was read from");
            let case = format!("{listing} asked for {form}");
            let (status, error_type, body) = emulator.send_detailed("GET", &path, None).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected 400 ValidationException, got {status} with {body}"
            );
            // The header a restJson1 client resolves the error SHAPE from must name it too.
            assert!(
                error_type.contains("ValidationException"),
                "case {case:?}: expected an x-amzn-errortype naming ValidationException, got \
                 {error_type:?}"
            );
            let message = error_message(&body);
            assert_eq!(
                message, expected,
                "case {case:?}: expected the modelled minimum in the clause, got {message:?}"
            );
        }
    }
}

/// RULE, the other side of the one above: every page size its own member ADMITS is served, at
/// both bounds of that member's range, so the refusal is about the bound and not about the
/// member being read at all.
#[tokio::test]
async fn every_paginated_listing_serves_a_page_inside_its_members_modelled_range() {
    let emulator = Emulator::new();
    let instance_id = given_pageable_instance(&emulator).await;

    for (listing, _) in paginated_listings_with_query(&instance_id, "") {
        for (bound, max_results) in [
            ("its member's minimum", modelled_page_size_minimum(listing)),
            ("the maximum", MAX_RESULTS_MAX),
        ] {
            let path = paginated_listings_at_page_size(&instance_id, max_results)
                .into_iter()
                .find(|(named, _)| *named == listing)
                .map(|(_, path)| path)
                .expect("the listing is in the table it was read from");
            let case = format!("{listing} asked for {bound}");
            let (status, body) = emulator.send("GET", &path, None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} with {body}"
            );
        }
    }
}

/// The ways a value a caller sends fails to be a `nextToken` any of these listings issued,
/// each one a form a client could actually put in the query string: a value that is not the
/// hex encoding the listings issue, hex over bytes that are no text at all, hex over text
/// carrying no boundary stamp, hex over a stamp no listing of this service writes, hex over
/// an earlier format version of one that does, and hex over a stamp with a field too many
/// behind it.
///
/// Every row is foreign to ALL six listings, so one table drives every one of them.
fn unissued_token_forms() -> Vec<(&'static str, String)> {
    vec![
        (
            "not the hex encoding a listing issues",
            "zz-not-hex".to_string(),
        ),
        ("hex over bytes that are no text", "deadbeef".to_string()),
        (
            "hex over text carrying no stamp",
            ::hex::encode("the next page of orders, please"),
        ),
        (
            "hex over a stamp no listing writes",
            ::hex::encode("scn:1:supply-plan:3"),
        ),
        (
            "hex over an earlier format version of a stamp",
            ::hex::encode("scn:1:instance:3"),
        ),
        (
            "hex over a stamp with a field too many behind it",
            ::hex::encode("scn:1:namespace:3:4:5:6"),
        ),
    ]
}

/// An instance of this account every paginated listing can be asked about: it holds the
/// data-lake namespace `ListDataLakeDatasets` pages the datasets of and the flow
/// `ListDataIntegrationFlowExecutions` pages the runs of, because each of those two reports
/// its own not-found for a resource the instance does not hold before it ever reads a
/// `nextToken`.
async fn given_pageable_instance(emulator: &Emulator) -> String {
    let instance_id = emulator.given_instance().await;
    let flow = format!(
        "/api/data-integration/instance/{instance_id}/data-integration-flows/{FLOW_NAME}"
    );
    let (status, body) = emulator
        .send("PUT", &flow, Some(minimal_flow_body()))
        .await;
    assert_eq!(
        status, 200,
        "CreateDataIntegrationFlow expected 200, got {status} with {body}"
    );
    let (status, body) = emulator
        .send(
            "PUT",
            &namespace_path(&instance_id, NAMESPACE_NAME),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateDataLakeNamespace expected 200, got {status} with {body}"
    );
    instance_id
}

/// Assert one listing refused `path` with the one unissued-token refusal.
async fn assert_unissued_token_refusal(emulator: &Emulator, case: &str, path: &str) {
    let (status, error_type, body) = emulator.send_detailed("GET", path, None).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected 400 ValidationException, got {status} with {body}"
    );
    // The header a restJson1 client resolves the error SHAPE from must name it too.
    assert!(
        error_type.contains("ValidationException"),
        "case {case:?}: expected an x-amzn-errortype naming ValidationException, got \
         {error_type:?}"
    );
    let message = error_message(&body);
    assert_eq!(
        message, UNISSUED_TOKEN_SENTENCE,
        "case {case:?}: expected the one unissued-page-token sentence, got {message:?}"
    );
}

/// RULE: a `nextToken` a listing did not issue is refused `ValidationException` (HTTP 400)
/// carrying the ONE sentence this service states for that refusal — the same status, the
/// same error shape and the same sentence on every paginated listing, because the refusal
/// belongs to the pagination contract the listings share rather than to any one of them.
///
/// The rows span EVERY paginated listing of this service ([`paginated_listings`]) — one
/// unscoped listing and five scoped to an instance, a namespace or a flow, over three URI
/// prefixes — crossed with every way a value fails to be a token one of them issued
/// ([`unissued_token_forms`]), which is what the rule generalises over.
#[tokio::test]
async fn every_paginated_listing_refuses_an_unissued_page_token_with_one_sentence() {
    let emulator = Emulator::new();
    let instance_id = given_pageable_instance(&emulator).await;

    for (form, token) in unissued_token_forms() {
        for (listing, path) in paginated_listings(&instance_id, &token) {
            let case = format!("{listing} asked with {form}");
            assert_unissued_token_refusal(&emulator, &case, &path).await;
        }
    }
}

/// RULE, the sharpest case of the one above: a token is a boundary of ONE listing's own
/// query, so a token this service really issued is still not one ANOTHER listing issued, and
/// is refused with the same single sentence — while the listing that issued it resumes on it
/// with a page.
#[tokio::test]
async fn a_token_one_listing_issued_is_unissued_to_every_other_listing() {
    let emulator = Emulator::new();
    let instance_id = given_pageable_instance(&emulator).await;
    // A second instance, so the smallest page `ListInstances` serves leaves a record behind
    // and the listing issues a token for it.
    let _second = emulator.given_instance().await;

    let (status, body) = emulator
        .send(
            "GET",
            &format!("/api/instance?maxResults={SMALLEST_REPORTING_PAGE}"),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "the first page of ListInstances expected 200, got {status} with {body}"
    );
    let issued = body["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("the first page of ListInstances carried no nextToken: {body}"))
        .to_string();

    for (listing, path) in paginated_listings(&instance_id, &issued) {
        // The listing that issued the token is the one listing it IS a boundary of.
        if listing == "ListInstances" {
            continue;
        }
        let case = format!("{listing} asked with a token ListInstances issued");
        assert_unissued_token_refusal(&emulator, &case, &path).await;
    }

    // The control: the listing that issued the token resumes on it rather than refusing it,
    // so the rule above is about the token's origin and not a blanket refusal.
    let (status, body) = emulator
        .send(
            "GET",
            &format!(
                "/api/instance?maxResults={SMALLEST_REPORTING_PAGE}&nextToken={issued}"
            ),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "case the issued token: resuming ListInstances expected 200, got {status} with {body}"
    );
    assert_eq!(
        body["instances"].as_array().map(Vec::len),
        Some(1),
        "case the issued token: resuming must report the one instance the first page left \
         behind, got {body}"
    );
}

/// RULE: a request is judged against the constraints the service states for its own members
/// before any judgement that needs the store, so a listing asked for a page size outside the
/// range its member declares AND carrying a `nextToken` it never issued is answered about
/// `maxResults` — the member refusal, never the token one, on every paginated listing alike.
///
/// The rows span EVERY paginated listing of this service ([`paginated_listings_with_query`])
/// — each quoting the bound its OWN page-size shape declares — crossed with each bound a page
/// size can fall outside of and with every way a value fails to be a token one of them issued
/// ([`unissued_token_forms`]).
#[tokio::test]
async fn every_paginated_listing_judges_the_page_size_before_the_page_token() {
    let emulator = Emulator::new();
    let instance_id = given_pageable_instance(&emulator).await;

    for (listing, _) in paginated_listings_with_query(&instance_id, "") {
        let minimum = modelled_page_size_minimum(listing);
        // Rows: each bound a page size can fall outside of, with the clause the refusal
        // states for it.
        let page_sizes = [
            (
                "a page below its member's minimum",
                minimum - 1,
                format!("Member must have value greater than or equal to {minimum}"),
            ),
            (
                "a page above the maximum",
                MAX_RESULTS_MAX + 1,
                format!("Member must have value less than or equal to {MAX_RESULTS_MAX}"),
            ),
        ];
        for (page_size, max_results, requirement) in page_sizes {
            let expected = one_error(&clause("maxResults", &requirement));
            for (form, token) in unissued_token_forms() {
                let query = format!("maxResults={max_results}&nextToken={token}");
                let path = paginated_listings_with_query(&instance_id, &query)
                    .into_iter()
                    .find(|(named, _)| *named == listing)
                    .map(|(_, path)| path)
                    .expect("the listing is in the table it was read from");
                let case = format!("{listing} asked for {page_size} with {form}");
                let (status, error_type, body) = emulator.send_detailed("GET", &path, None).await;
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, "ValidationException"),
                    "case {case:?}: expected 400 ValidationException, got {status} with {body}"
                );
                // The header a restJson1 client resolves the error SHAPE from must name it too.
                assert!(
                    error_type.contains("ValidationException"),
                    "case {case:?}: expected an x-amzn-errortype naming ValidationException, got \
                     {error_type:?}"
                );
                let message = error_message(&body);
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected the maxResults constraint wording to be answered \
                     ahead of the token refusal, got {message:?}"
                );
            }
        }
    }
}

/// RULE, the other side of the one above: the token is judged once nothing the service states
/// about the request's own members is broken, so a page size INSIDE the member's range leaves
/// the unissued-token refusal as the answer — the order above withholds no refusal, it only
/// states which comes first.
#[tokio::test]
async fn a_page_size_inside_the_published_bounds_still_refuses_an_unissued_page_token() {
    let emulator = Emulator::new();
    let instance_id = given_pageable_instance(&emulator).await;

    for (listing, _) in paginated_listings_with_query(&instance_id, "") {
        for (bound, max_results) in [
            ("its member's minimum", modelled_page_size_minimum(listing)),
            ("the maximum", MAX_RESULTS_MAX),
        ] {
            for (form, token) in unissued_token_forms() {
                let query = format!("maxResults={max_results}&nextToken={token}");
                let path = paginated_listings_with_query(&instance_id, &query)
                    .into_iter()
                    .find(|(named, _)| *named == listing)
                    .map(|(_, path)| path)
                    .expect("the listing is in the table it was read from");
                let case = format!("{listing} asked for {bound} with {form}");
                assert_unissued_token_refusal(&emulator, &case, &path).await;
            }
        }
    }
}

/// The published maximum length of `DataLakeNamespaceName`
/// (`smithy_query(query="operation", operation="CreateDataLakeNamespace")`, the same source
/// as [`NAMESPACE_NAME_PATTERN`]).
const NAMESPACE_NAME_MAX_LENGTH: usize = 50;

/// One route that carries a resource NAME label: the operation, its HTTP method, its URI as
/// the model's `http` trait spells it, a body its `@required` members admit, and the member
/// path the REQUEST spells that label at.
type NameRoute = (
    &'static str,
    &'static str,
    String,
    Option<Value>,
    &'static str,
);

/// The URI the four data-integration flow operations are addressed at.
fn flow_path(instance_id: &str, name: &str) -> String {
    format!("/api/data-integration/instance/{instance_id}/data-integration-flows/{name}")
}

/// The URI `ListDataIntegrationFlowExecutions` is addressed at.
fn flow_executions_path(instance_id: &str, flow_name: &str) -> String {
    format!(
        "/api-data/data-integration/instance/{instance_id}/data-integration-flows/{flow_name}\
         /executions"
    )
}

/// Every route whose URI carries a label of `DataIntegrationFlowName`, addressed at
/// `instance_id` with `name` as that label.
///
/// SOURCE of the list: the operations whose `http` URI carries a flow name
/// (`smithy_query(query="digest", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`)
/// — the four flow routes, which spell the label `name`, and the two flow-execution routes,
/// which spell it `flowName`.
fn flow_name_routes(instance_id: &str, name: &str) -> Vec<NameRoute> {
    let path = flow_path(instance_id, name);
    vec![
        (
            "CreateDataIntegrationFlow",
            "PUT",
            path.clone(),
            Some(minimal_flow_body()),
            "name",
        ),
        ("GetDataIntegrationFlow", "GET", path.clone(), None, "name"),
        (
            "UpdateDataIntegrationFlow",
            "PATCH",
            path.clone(),
            Some(minimal_flow_body()),
            "name",
        ),
        ("DeleteDataIntegrationFlow", "DELETE", path, None, "name"),
        (
            "GetDataIntegrationFlowExecution",
            "GET",
            flow_execution_path(instance_id, name, VALID_EXECUTION_ID),
            None,
            "flowName",
        ),
        (
            "ListDataIntegrationFlowExecutions",
            "GET",
            flow_executions_path(instance_id, name),
            None,
            "flowName",
        ),
    ]
}

/// Every route whose URI carries a label of `DataLakeNamespaceName`, addressed at
/// `instance_id` with `name` as that label — the four data-lake namespace routes, from the
/// same digest, each spelling the label `name`.
///
/// The data-lake DATASET routes carry a label of this shape too, spelled `namespace`, and
/// they ask the same authorization step before judging it; they are driven by
/// [`dataset_namespace_label_routes`], which also carries their second name label.
fn namespace_name_routes(instance_id: &str, name: &str) -> Vec<NameRoute> {
    let path = namespace_path(instance_id, name);
    vec![
        (
            "CreateDataLakeNamespace",
            "PUT",
            path.clone(),
            Some(json!({})),
            "name",
        ),
        ("GetDataLakeNamespace", "GET", path.clone(), None, "name"),
        (
            "UpdateDataLakeNamespace",
            "PATCH",
            path.clone(),
            Some(json!({ "description": "the orders namespace" })),
            "name",
        ),
        ("DeleteDataLakeNamespace", "DELETE", path, None, "name"),
    ]
}

/// The forms a resource name a caller spells in a URI takes, each one a client could really
/// send: a name both label shapes admit, one each shape admits and the other does not, an
/// alphabet neither admits, a percent-escaped character outside both, and a value past each
/// shape's published maximum length.
///
/// The same table drives every name-bearing route, because the rule under test does not
/// depend on what the name says.
fn resource_name_forms() -> Vec<(&'static str, String)> {
    vec![
        ("a name both label shapes admit", "orders".to_string()),
        (
            "a name only the flow shape admits",
            "orders-flow".to_string(),
        ),
        (
            "a name only the namespace shape admits",
            "orders_flow".to_string(),
        ),
        ("a name carrying uppercase", "Orders".to_string()),
        ("a name carrying a dot", "orders.flow".to_string()),
        (
            "a name whose escaped character is outside both shapes",
            "orders%20flow".to_string(),
        ),
        (
            "a name past the longest a flow name may be",
            "f".repeat(FLOW_NAME_MAX_LENGTH + 1),
        ),
        (
            "a name past the longest a namespace name may be",
            "z".repeat(NAMESPACE_NAME_MAX_LENGTH + 1),
        ),
    ]
}

/// RULE: on the DATA-INTEGRATION API a resource NAME addresses a resource INSIDE an
/// instance, so a call of that API
/// is authorized against the addressed instance before its name label is judged — a
/// well-formed
/// `instanceId` naming no instance of this account is `AccessDeniedException` (HTTP 403)
/// with that API's sentence, whatever the name says and whether or not the name's own
/// shape admits it.
///
/// The rows span EVERY route of that API that carries a resource-name label
/// ([`flow_name_routes`]: four HTTP methods, reads, a listing, creates, updates and deletes,
/// over two URI prefixes and two label
/// spellings) crossed with every form such a name takes ([`resource_name_forms`]) and with
/// two `instanceId`s that name no instance — so neither the route, nor the name, nor the
/// instance decides the answer.
#[tokio::test]
async fn every_flow_route_authorizes_the_instance_before_it_judges_the_name() {
    let emulator = Emulator::new();

    for unknown in [UNKNOWN_INSTANCE, OTHER_UNKNOWN_INSTANCE] {
        for (form, name) in resource_name_forms() {
            for (operation, method, path, request, member) in flow_name_routes(unknown, &name) {
                let case = format!("{operation} at {unknown} with {form}");
                let (status, error_type, body) =
                    emulator.send_detailed(method, &path, request).await;
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (403, "AccessDeniedException"),
                    "case {case:?}: expected 403 AccessDeniedException, got {status} with {body}"
                );
                // The header a restJson1 client resolves the error SHAPE from must name it too.
                assert!(
                    error_type.contains("AccessDeniedException"),
                    "case {case:?}: expected an x-amzn-errortype naming AccessDeniedException, \
                     got {error_type:?}"
                );
                let message = error_message(&body);
                assert_eq!(
                    message,
                    expected_authorization_failure(&path, unknown),
                    "case {case:?}: expected the gateway's authorization sentence, got \
                     {message:?}"
                );
                // And it does not send the caller to correct the name instead: neither the
                // label nor a constraint clause is mentioned at all.
                assert!(
                    !message.contains(&format!("'{member}'"))
                        && !message.contains("failed to satisfy constraint"),
                    "case {case:?}: the refusal must not be about the name label, got \
                     {message:?}"
                );
            }
        }
    }
}

/// RULE, the DATA LAKE's own order: that API holds every modelled constraint of the request
/// FIRST, its name labels included, and authorizes the addressed instance after — so a name
/// label outside the shape it targets is `ValidationException` (HTTP 400) naming that member
/// even for an `instanceId` naming no instance of this account, while a name the shape
/// admits reaches the authorization step and is answered the data lake's own denial.
///
/// The rows span every data-lake route carrying a name label ([`namespace_name_routes`]:
/// four HTTP methods, a read, a create, an update and a delete) crossed with every form such
/// a name takes ([`resource_name_forms`], names the `DataLakeNamespaceName` shape admits and
/// names it refuses for each constraint class) and with two `instanceId`s naming no instance.
#[tokio::test]
async fn every_data_lake_name_route_judges_the_name_before_it_authorizes_the_instance() {
    let emulator = Emulator::new();

    for unknown in [UNKNOWN_INSTANCE, OTHER_UNKNOWN_INSTANCE] {
        for (form, name) in resource_name_forms() {
            // What the shape the label targets admits: `DataLakeNamespaceName`'s published
            // `@length` and `@pattern`, as the suite already states them.
            let admitted = name.len() <= NAMESPACE_NAME_MAX_LENGTH
                && !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
            for (operation, method, path, request, member) in namespace_name_routes(unknown, &name)
            {
                let case = format!("{operation} at {unknown} with {form}");
                let (status, error_type, body) =
                    emulator.send_detailed(method, &path, request).await;
                if admitted {
                    assert_eq!(
                        (status, error_code(&body).as_str()),
                        (403, "AccessDeniedException"),
                        "case {case:?}: a name the shape admits reaches the authorization \
                         step, got {status} with {body}"
                    );
                    assert_eq!(
                        error_message(&body),
                        DATA_LAKE_DENIAL_SENTENCE,
                        "case {case:?}: expected the data lake's denial sentence, got {body}"
                    );
                    continue;
                }
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, "ValidationException"),
                    "case {case:?}: a name outside its shape is refused about that member, \
                     got {status} with {body}"
                );
                // The header a restJson1 client resolves the error SHAPE from must name it too.
                assert!(
                    error_type.contains("ValidationException"),
                    "case {case:?}: expected an x-amzn-errortype naming ValidationException, \
                     got {error_type:?}"
                );
                let message = error_message(&body);
                assert!(
                    message.contains(&format!("'{member}'"))
                        && message.contains("failed to satisfy constraint"),
                    "case {case:?}: expected a clause naming the {member:?} label, got \
                     {message:?}"
                );
                // The refusal is about the request's own value, so it says nothing about the
                // instance it addressed.
                assert!(
                    !message.contains(unknown) && !message.contains(DATA_LAKE_DENIAL_SENTENCE),
                    "case {case:?}: the clause must not carry the denial, got {message:?}"
                );
            }
        }
    }
}

/// RULE, the other half: authorizing the instance first moves WHEN a name label is judged,
/// not whether it is — inside an instance this account holds, a name outside the shape its
/// label targets is still `ValidationException` (HTTP 400) stating that member and the
/// requirement it broke, and a refused write persists nothing.
///
/// The rows cross the two label shapes of this surface — `DataIntegrationFlowName`
/// (`@length 1..256`, `@pattern` [`FLOW_NAME_PATTERN`]) and `DataLakeNamespaceName`
/// (`@length 1..50`, `@pattern` [`NAMESPACE_NAME_PATTERN`]) — with the constraint classes a
/// name can break, over every route that carries a label of each.
#[tokio::test]
async fn inside_a_live_instance_a_name_outside_its_shape_is_refused_at_its_own_member() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    let outside = |pattern: &str| {
        format!(
            "Member must satisfy regular expression pattern: {}",
            published(pattern)
        )
    };
    let too_long = |max: usize| format!("Member must have length less than or equal to {max}");

    // Rows: (case, the name sent, the routes carrying a label of its shape, the requirement
    // the clause must state).
    type Routes = fn(&str, &str) -> Vec<NameRoute>;
    let rows: Vec<(&str, String, Routes, String)> = vec![
        (
            "a flow name carrying an underscore",
            "orders_flow".to_string(),
            flow_name_routes,
            outside(FLOW_NAME_PATTERN),
        ),
        (
            "a flow name carrying a dot",
            "orders.flow".to_string(),
            flow_name_routes,
            outside(FLOW_NAME_PATTERN),
        ),
        (
            "a flow name one character past the published maximum length",
            "f".repeat(FLOW_NAME_MAX_LENGTH + 1),
            flow_name_routes,
            too_long(FLOW_NAME_MAX_LENGTH),
        ),
        (
            "a namespace name carrying uppercase",
            "Orders".to_string(),
            namespace_name_routes,
            outside(NAMESPACE_NAME_PATTERN),
        ),
        (
            // A hyphen is inside the flow shape and outside this one, which is what makes
            // each label's own shape the one it is held to.
            "a namespace name carrying a hyphen",
            "orders-2026".to_string(),
            namespace_name_routes,
            outside(NAMESPACE_NAME_PATTERN),
        ),
        (
            "a namespace name one character past the published maximum length",
            "z".repeat(NAMESPACE_NAME_MAX_LENGTH + 1),
            namespace_name_routes,
            too_long(NAMESPACE_NAME_MAX_LENGTH),
        ),
    ];

    let mut refused_names: Vec<String> = Vec::new();
    for (form, name, routes, requirement) in rows {
        refused_names.push(name.clone());
        for (operation, method, path, request, member) in routes(&instance_id, &name) {
            let case = format!("{operation} with {form}");
            let (status, error_type, body) = emulator.send_detailed(method, &path, request).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected 400 ValidationException, got {status} with {body}"
            );
            // The header a restJson1 client resolves the error SHAPE from must name it too.
            assert!(
                error_type.contains("ValidationException"),
                "case {case:?}: expected an x-amzn-errortype naming ValidationException, got \
                 {error_type:?}"
            );
            let message = error_message(&body);
            assert_eq!(
                message,
                one_error(&clause(member, &requirement)),
                "case {case:?}: expected the member-and-requirement wording, got {message:?}"
            );
        }
    }

    // A refused write created nothing: neither listing of the instance reports a resource
    // under any of the names above.
    for (listing, path) in [
        ("ListDataIntegrationFlows", list_flows_path(&instance_id)),
        (
            "ListDataLakeNamespaces",
            format!("/api/datalake/instance/{instance_id}/namespaces"),
        ),
    ] {
        let (status, body) = emulator.send("GET", &path, None).await;
        assert_eq!(
            status, 200,
            "case {listing:?}: expected 200, got {status} with {body}"
        );
        let reported = body.to_string();
        for name in &refused_names {
            assert!(
                !reported.contains(name.as_str()),
                "case {listing:?}: a refused write must persist nothing, but {name:?} is in \
                 {reported}"
            );
        }
    }
}

/// RULE, the control for the two above: a name the shape its label targets ADMITS is not
/// refused about that label at all, so the check holds back only the names the model refuses
/// — on every route that carries one.
#[tokio::test]
async fn inside_a_live_instance_a_name_each_shape_admits_is_never_refused_about_the_label() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;

    let routes = flow_name_routes(&instance_id, FLOW_NAME)
        .into_iter()
        .chain(namespace_name_routes(&instance_id, NAMESPACE_NAME));
    for (operation, method, path, request, member) in routes {
        let (status, _, body) = emulator.send_detailed(method, &path, request).await;
        let message = error_message(&body);
        assert!(
            !message.contains(&format!("'{member}'")),
            "case {operation:?}: a name the shape admits must not be refused about the label, \
             got {status} with {body}"
        );
    }
}

/// The `@pattern` of `InstanceName`, the shape both instance writes bind their
/// `instanceName` member to, exactly as the model declares it
/// (`smithy_query(query="shape", shape="InstanceName", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`).
/// Its leading `(?!…)` is a negative LOOK-AHEAD.
const INSTANCE_NAME_PATTERN: &str = "^(?![ _ʼ'%-])[a-zA-Z0-9 _ʼ'%-]{0,62}[a-zA-Z0-9]$";

/// The published maximum length of `InstanceName`, from the same source.
const INSTANCE_NAME_MAX_LENGTH: usize = 63;

/// The `@pattern` of `InstanceWebAppDnsDomain`, the shape `CreateInstance$webAppDnsDomain`
/// binds (the same query with `shape="InstanceWebAppDnsDomain"`): a second expression
/// carrying a look-ahead, and one that states its own minimum length because the shape
/// declares no `@length` at all.
const WEB_APP_DNS_DOMAIN_PATTERN: &str = "^(?![-])[a-zA-Z0-9-]{1,62}[a-zA-Z0-9]$";

/// The fewest characters [`WEB_APP_DNS_DOMAIN_PATTERN`] admits, read off the expression
/// itself: one character of `[a-zA-Z0-9-]{1,62}` and the alphanumeric the value closes on.
///
/// `InstanceWebAppDnsDomain` declares NO `@length` (the shape query above answers a
/// `pattern` and no `length` key), so the expression is the only bound the model puts on the
/// member — and the only requirement that can refuse a value for its SIZE.
const WEB_APP_DNS_DOMAIN_MIN_LENGTH: usize = 2;

/// The most characters the same expression admits: 62 of that class plus the closing
/// alphanumeric.
const WEB_APP_DNS_DOMAIN_MAX_LENGTH: usize = 63;

/// The `@pattern` of `InstanceDescription`, the shape both instance writes bind their
/// `instanceDescription` member to (the same query with `shape="InstanceDescription"`): an
/// expression with no look-around, so the boundary walk applies it — the control that one
/// member's clause does not depend on which walk measured it.
const INSTANCE_DESCRIPTION_PATTERN: &str = "^([a-zA-Z0-9., _ʼ'%-]){0,500}$";

/// The requirement clause a value outside `pattern` fails, quoting the expression as this
/// service publishes it.
fn pattern_requirement(pattern: &str) -> String {
    format!(
        "Member must satisfy regular expression pattern: {}",
        published(pattern)
    )
}

/// AWS's envelope over TWO clauses.
fn two_errors(first: &str, second: &str) -> String {
    format!("2 validation errors detected: {first}; {second}")
}

/// How long a poll waiting for the clock-owed `Initializing` -> `Active` transition may keep
/// looking. GENEROUS: the poll waits for a CONDITION the emulator reaches, so the deadline is
/// only there to end a test that can never satisfy it, never a budget the host has to beat.
const ACTIVATION_DEADLINE: Duration = Duration::from_secs(30);

/// How long a poll loop waits between looks.
const ACTIVATION_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Look again until `id` reports `Active` — the state a mutation of an instance is served in
/// — or until [`ACTIVATION_DEADLINE`].
async fn poll_until_active(emulator: &Emulator, case: &str, id: &str) {
    let deadline = Instant::now() + ACTIVATION_DEADLINE;
    loop {
        let (status, body) = emulator
            .send("GET", &format!("/api/instance/{id}"), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetInstance expected 200, got {status} with {body}"
        );
        if body["instance"]["state"].as_str() == Some(INSTANCE_STATE_ACTIVE) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the instance never became Active, last answer {body}"
        );
        tokio::time::sleep(ACTIVATION_POLL_INTERVAL).await;
    }
}

/// The `instanceName` values the modelled expression REFUSES, one row per form it refuses
/// them for: a first character the look-ahead reserves, a last character the class does not
/// close on, a character the class excludes anywhere, and the empty value the expression's
/// own minimum refuses.
fn instance_names_outside_the_expression() -> Vec<(&'static str, String)> {
    vec![
        ("a leading space", " leading space".to_string()),
        ("a leading underscore", "_leading".to_string()),
        ("a leading percent sign", "%leading".to_string()),
        ("a leading hyphen", "-leading".to_string()),
        ("a leading apostrophe", "'leading".to_string()),
        (
            "a leading modifier-letter apostrophe",
            "ʼleading".to_string(),
        ),
        ("a trailing space", "trailing ".to_string()),
        ("a trailing hyphen", "trailing-".to_string()),
        ("a trailing underscore", "trailing_".to_string()),
        ("a path separator the class excludes", "bad/name".to_string()),
        (
            // A dot is inside `InstanceDescription`'s class and outside this one, which is
            // why each member is held to its OWN expression.
            "a dot the name's class excludes",
            "dotted.name".to_string(),
        ),
        ("an exclamation mark", "bad name!".to_string()),
        ("a tab", "tab\tname".to_string()),
        ("a non-ASCII letter", "naïve".to_string()),
        (
            "the empty value, which the expression's own minimum refuses",
            String::new(),
        ),
    ]
}

/// The `webAppDnsDomain` values the modelled expression REFUSES, spanning the same forms for
/// the second member that carries a look-ahead.
fn web_app_dns_domains_outside_the_expression() -> Vec<(&'static str, String)> {
    vec![
        ("a leading hyphen", "-leading".to_string()),
        ("a trailing hyphen", "trailing-".to_string()),
        (
            "a one-character label, below the minimum the expression states",
            "a".to_string(),
        ),
        ("an underscore the class excludes", "under_score".to_string()),
        ("a dot the class excludes", "dotted.label".to_string()),
        ("the empty value", String::new()),
    ]
}

/// RULE: a member's modelled `@pattern` is a requirement about the REQUEST — a value the
/// expression does not admit is refused `ValidationException` (HTTP 400) whose clause names
/// that member and quotes the expression as the service publishes it — and that holds for
/// every expression the model declares, including one carrying look-around, which no
/// character grammar can state on its own.
///
/// The rows cross the two operations that bind such a member, the two members that carry such
/// an expression, and the forms each expression refuses; the description rows are the control
/// that a clause about one member reads the same whichever walk measured it, and the
/// two-clause rows that one request breaking two requirements is ONE counted refusal.
#[tokio::test]
async fn a_members_look_around_expression_is_applied_to_every_request() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    let update_path = format!("/api/instance/{instance_id}");
    let name_clause = clause("instanceName", &pattern_requirement(INSTANCE_NAME_PATTERN));
    let domain_clause = clause(
        "webAppDnsDomain",
        &pattern_requirement(WEB_APP_DNS_DOMAIN_PATTERN),
    );
    let description_clause = clause(
        "instanceDescription",
        &pattern_requirement(INSTANCE_DESCRIPTION_PATTERN),
    );
    let name_too_long = "n".repeat(INSTANCE_NAME_MAX_LENGTH + 1);

    // (case, method, path, request body, the whole message the refusal must carry).
    let mut rows: Vec<(String, &str, String, Value, String)> = Vec::new();
    for (form, name) in instance_names_outside_the_expression() {
        // The same value, on each operation that binds the member: the requirement belongs
        // to the member rather than to either handler.
        rows.push((
            format!("CreateInstance with {form}"),
            "POST",
            "/api/instance".to_string(),
            json!({ "instanceName": name }),
            one_error(&name_clause),
        ));
        rows.push((
            format!("UpdateInstance with {form}"),
            "PATCH",
            update_path.clone(),
            json!({ "instanceName": name }),
            one_error(&name_clause),
        ));
    }
    for (form, domain) in web_app_dns_domains_outside_the_expression() {
        rows.push((
            format!("CreateInstance with a webAppDnsDomain carrying {form}"),
            "POST",
            "/api/instance".to_string(),
            json!({ "webAppDnsDomain": domain }),
            one_error(&domain_clause),
        ));
    }
    rows.extend([
        (
            // Past the member's `@length` maximum AND outside its expression: the walk's own
            // clause and the one it could not see, stated together and counted once.
            "CreateInstance with a name one character past the modelled maximum".to_string(),
            "POST",
            "/api/instance".to_string(),
            json!({ "instanceName": name_too_long }),
            two_errors(
                &clause(
                    "instanceName",
                    &format!(
                        "Member must have length less than or equal to {INSTANCE_NAME_MAX_LENGTH}"
                    ),
                ),
                &name_clause,
            ),
        ),
        (
            "UpdateInstance with a name one character past the modelled maximum".to_string(),
            "PATCH",
            update_path.clone(),
            json!({ "instanceName": name_too_long }),
            two_errors(
                &clause(
                    "instanceName",
                    &format!(
                        "Member must have length less than or equal to {INSTANCE_NAME_MAX_LENGTH}"
                    ),
                ),
                &name_clause,
            ),
        ),
        (
            // Two members, each with its own expression: the clauses are stated in the order
            // the input shape declares the members.
            "CreateInstance with a name and a label the expressions both refuse".to_string(),
            "POST",
            "/api/instance".to_string(),
            json!({ "instanceName": "_leading", "webAppDnsDomain": "-leading" }),
            two_errors(&name_clause, &domain_clause),
        ),
        (
            // The description's expression carries no look-around, so the boundary applies
            // it: a request breaking one of each is still one refusal stating both clauses.
            "CreateInstance with a name and a description the expressions both refuse"
                .to_string(),
            "POST",
            "/api/instance".to_string(),
            json!({ "instanceName": "_leading", "instanceDescription": "bad/description" }),
            two_errors(&name_clause, &description_clause),
        ),
        (
            "CreateInstance with a description alone outside its expression".to_string(),
            "POST",
            "/api/instance".to_string(),
            json!({ "instanceDescription": "bad/description" }),
            one_error(&description_clause),
        ),
        (
            "UpdateInstance with a description alone outside its expression".to_string(),
            "PATCH",
            update_path.clone(),
            json!({ "instanceDescription": "bad/description" }),
            one_error(&description_clause),
        ),
    ]);

    for (case, method, path, body, expected) in rows {
        let (status, error_type, response) =
            emulator.send_detailed(method, &path, Some(body)).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {response}"
        );
        assert!(
            error_type.contains("ValidationException"),
            "case {case:?}: expected an x-amzn-errortype naming ValidationException, got \
             {error_type:?}"
        );
        let message = error_message(&response);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // Nothing above was served: the store still holds exactly the one instance the setup
    // created, and that instance carries no name.
    let (status, body) = emulator.send("GET", "/api/instance?maxResults=20", None).await;
    assert_eq!(
        status, 200,
        "case after the refusals: ListInstances expected 200, got {status} with {body}"
    );
    let listed = body["instances"]
        .as_array()
        .unwrap_or_else(|| panic!("case after the refusals: no instances member in {body}"));
    assert_eq!(
        listed.len(),
        1,
        "case after the refusals: a refused write must create nothing, got {body}"
    );
    assert_eq!(
        listed[0]["instanceName"].as_str(),
        None,
        "case after the refusals: a refused write must store nothing, got {body}"
    );
}

/// RULE, the control for the one above: a value the modelled expression ADMITS is served and
/// persisted, so the recovered requirement refuses exactly what the model refuses and nothing
/// more.
///
/// One row per form the expression admits — the shortest value, a value at the published
/// maximum, and each character the class admits inside a value — read back through
/// `GetInstance` rather than trusted from the write's own answer.
#[tokio::test]
async fn a_value_the_look_around_expression_admits_is_served_and_persisted() {
    let emulator = Emulator::new();
    let longest_name = "n".repeat(INSTANCE_NAME_MAX_LENGTH);
    let admitted_names: Vec<(&str, &str)> = vec![
        ("a single letter", "a"),
        ("a single digit", "7"),
        ("letters, digits and an inner hyphen", "orders-2026"),
        ("an inner space", "demo instance"),
        ("an inner underscore", "demo_instance"),
        ("an inner percent sign", "100% fresh"),
        ("an inner apostrophe", "o'connor supply"),
        ("an inner modifier-letter apostrophe", "oʼconnor supply"),
        ("the longest name the shape admits", longest_name.as_str()),
    ];
    for (case, name) in admitted_names {
        let (status, body) = emulator
            .send("POST", "/api/instance", Some(json!({ "instanceName": name })))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateInstance expected 200, got {status} with {body}"
        );
        let id = body["instance"]["instanceId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no instanceId in {body}"))
            .to_string();
        let (status, stored) = emulator
            .send("GET", &format!("/api/instance/{id}"), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetInstance expected 200, got {status} with {stored}"
        );
        assert_eq!(
            stored["instance"]["instanceName"].as_str(),
            Some(name),
            "case {case:?}: the stored name must be the one the request carried, got {stored}"
        );
    }

    let longest_label = format!("{}z", "l".repeat(62));
    let admitted_labels: Vec<(&str, &str)> = vec![
        ("the shortest label the expression admits", "a1"),
        ("an inner hyphen", "demo-two-parts"),
        ("mixed case and digits", "MixedCase9"),
        ("the longest label the expression admits", longest_label.as_str()),
    ];
    for (case, label) in admitted_labels {
        let (status, body) = emulator
            .send(
                "POST",
                "/api/instance",
                Some(json!({ "webAppDnsDomain": label })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateInstance expected 200, got {status} with {body}"
        );
        assert_eq!(
            body["instance"]["webAppDnsDomain"].as_str(),
            Some(label),
            "case {case:?}: the requested label must be reported, got {body}"
        );
    }

    // The same control through `UpdateInstance`: a rename to a name the expression admits is
    // served and read back.
    let (status, body) = emulator
        .send(
            "POST",
            "/api/instance",
            Some(json!({ "instanceName": "rename source" })),
        )
        .await;
    assert_eq!(
        status, 200,
        "case rename: CreateInstance expected 200, got {status} with {body}"
    );
    let id = body["instance"]["instanceId"]
        .as_str()
        .unwrap_or_else(|| panic!("case rename: no instanceId in {body}"))
        .to_string();
    poll_until_active(&emulator, "rename", &id).await;
    let (status, body) = emulator
        .send(
            "PATCH",
            &format!("/api/instance/{id}"),
            Some(json!({ "instanceName": "renamed 100% ok" })),
        )
        .await;
    assert_eq!(
        status, 200,
        "case rename: UpdateInstance expected 200, got {status} with {body}"
    );
    let (status, stored) = emulator
        .send("GET", &format!("/api/instance/{id}"), None)
        .await;
    assert_eq!(
        status, 200,
        "case rename: GetInstance expected 200, got {status} with {stored}"
    );
    assert_eq!(
        stored["instance"]["instanceName"].as_str(),
        Some("renamed 100% ok"),
        "case rename: GetInstance must show the persisted name, got {stored}"
    );
}

/// RULE: a modelled `@pattern` bounds the SIZE of a value as well as its characters, so a
/// member whose shape declares no `@length` is still refused for a value longer — or shorter
/// — than its expression admits, and that bound reaches the request however far past it the
/// value is.
///
/// One row per size the class divides at: each bound the expression publishes, one character
/// outside each of them, and sizes well past the maximum, which no `@length` on this shape
/// could have refused because it declares none.
#[tokio::test]
async fn the_expression_is_the_only_size_bound_a_label_has_and_it_is_applied() {
    let emulator = Emulator::new();
    let domain_clause = clause(
        "webAppDnsDomain",
        &pattern_requirement(WEB_APP_DNS_DOMAIN_PATTERN),
    );

    // (case, how many characters the label carries, whether the expression admits it).
    let sizes: [(&str, usize, bool); 7] = [
        (
            "one character, below the expression's minimum",
            WEB_APP_DNS_DOMAIN_MIN_LENGTH - 1,
            false,
        ),
        (
            "the expression's published minimum",
            WEB_APP_DNS_DOMAIN_MIN_LENGTH,
            true,
        ),
        (
            "one character inside the expression's maximum",
            WEB_APP_DNS_DOMAIN_MAX_LENGTH - 1,
            true,
        ),
        (
            "the expression's published maximum",
            WEB_APP_DNS_DOMAIN_MAX_LENGTH,
            true,
        ),
        (
            "one character past the expression's maximum",
            WEB_APP_DNS_DOMAIN_MAX_LENGTH + 1,
            false,
        ),
        (
            "twice the expression's maximum",
            WEB_APP_DNS_DOMAIN_MAX_LENGTH * 2,
            false,
        ),
        ("far past the expression's maximum", 300, false),
    ];

    let mut served = 0usize;
    for (case, length, admitted) in sizes {
        // Every character is one the expression's class admits, and the value neither opens
        // nor closes on a hyphen: its SIZE is the only thing a refusal can be about.
        let label = "a".repeat(length);
        let (status, _, body) = emulator
            .send_detailed(
                "POST",
                "/api/instance",
                Some(json!({ "webAppDnsDomain": label })),
            )
            .await;
        if admitted {
            served += 1;
            assert_eq!(
                status, 200,
                "case {case:?} ({length} characters): CreateInstance expected 200, got {status} \
                 with {body}"
            );
            assert_eq!(
                body["instance"]["webAppDnsDomain"].as_str(),
                Some(label.as_str()),
                "case {case:?} ({length} characters): the requested label must be reported, got \
                 {body}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?} ({length} characters): expected 400 ValidationException, got {status} \
             with {body}"
        );
        assert_eq!(
            error_message(&body),
            one_error(&domain_clause),
            "case {case:?} ({length} characters): expected the webAppDnsDomain clause, got {body}"
        );
    }

    // Only the rows the expression admits were served: a refused create persists nothing.
    let (status, body) = emulator
        .send("GET", "/api/instance?maxResults=20", None)
        .await;
    assert_eq!(
        status, 200,
        "case after the refusals: ListInstances expected 200, got {status} with {body}"
    );
    let listed = body["instances"]
        .as_array()
        .unwrap_or_else(|| panic!("case after the refusals: no instances member in {body}"));
    assert_eq!(
        listed.len(),
        served,
        "case after the refusals: expected only the {served} admitted creates to have been \
         served, got {body}"
    );
}

/// The path a clause names a constraint the ELEMENTS of the `instanceNameFilter` list broke
/// at: the LIST member itself. An element's position is a reading of the request rather than a
/// member the request's shape has, so no clause names one.
const FILTER_MEMBER_PATH: &str = "instanceNameFilter";

/// RULE, the third position of this model the same requirement reaches: a member whose shape
/// is a LIST of a shape carrying such an expression is held to it per ELEMENT, so a filter
/// value the expression refuses is refused before the listing runs — as ONE validation error
/// about the LIST, whose requirement is nested in AWS's list-member wrapper, whichever element
/// of it broke the expression.
///
/// `ListInstances$instanceNameFilter` targets `InstanceNameList`, whose element targets
/// `InstanceName` — the same look-around expression, reached through a collection
/// (`smithy_query(query="shape", shape="InstanceNameList", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`).
/// The rows differ in WHICH element breaks it, and in how many do, because neither changes the
/// one clause the refusal states.
#[tokio::test]
async fn a_look_around_expression_is_applied_to_every_element_of_a_list_member() {
    let emulator = Emulator::new();
    // An instance the listing would answer a page of, so a refusal below is the expression's
    // and not an empty store's.
    emulator.given_instance().await;
    let requirement = format!(
        "Member must satisfy constraint: [{}]",
        pattern_requirement(INSTANCE_NAME_PATTERN)
    );

    // (case, the filter values the query carries). Every value is spelt with characters a
    // query string carries literally, so what a row varies is the value's form, its POSITION
    // and how many values the expression refuses.
    let rows: Vec<(&str, Vec<&str>)> = vec![
        ("a leading underscore, alone", vec!["_leading"]),
        ("a trailing hyphen, alone", vec!["trailing-"]),
        ("a path separator the class excludes, alone", vec!["bad/name"]),
        (
            "a refused value after one the expression admits",
            vec!["orders-2026", "-leading"],
        ),
        (
            "a refused value after two the expression admits",
            vec!["orders-2026", "a", "dotted.name"],
        ),
        (
            // Two offending elements of one collection are still ONE validation error.
            "two refused values",
            vec!["_leading", "trailing-"],
        ),
    ];
    for (case, values) in rows {
        let query = values
            .iter()
            .map(|value| format!("instanceNameFilter={value}"))
            .collect::<Vec<_>>()
            .join("&");
        let (status, _, body) = emulator
            .send_detailed("GET", &format!("/api/instance?{query}"), None)
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body),
            one_error(&clause(FILTER_MEMBER_PATH, &requirement)),
            "case {case:?}: expected one clause naming the list, got {body}"
        );
    }

    // The control: a filter every element of which the expression admits is served.
    let (status, body) = emulator
        .send(
            "GET",
            "/api/instance?instanceNameFilter=orders-2026&instanceNameFilter=a",
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "case an admitted filter: ListInstances expected 200, got {status} with {body}"
    );
    assert!(
        body["instances"].is_array(),
        "case an admitted filter: expected a page of instances, got {body}"
    );
}

/// RULE: the expression is applied to the REQUEST, so it is applied before any state this
/// service holds is consulted — a value outside it is refused about its own member whatever
/// the addressed instance is, and the stored record is left exactly as it was.
#[tokio::test]
async fn a_look_around_expression_is_applied_before_the_store_is_consulted() {
    let emulator = Emulator::new();
    let name_clause = clause("instanceName", &pattern_requirement(INSTANCE_NAME_PATTERN));

    // An instance this account does not hold: the lookup that would answer not-found never
    // happens, because the request itself is outside the model.
    let (status, _, body) = emulator
        .send_detailed(
            "PATCH",
            &format!("/api/instance/{UNKNOWN_INSTANCE}"),
            Some(json!({ "instanceName": " leading space" })),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case an unknown instance: expected the constraint refusal, got {status} with {body}"
    );
    assert_eq!(
        error_message(&body),
        one_error(&name_clause),
        "case an unknown instance: expected the instanceName clause, got {body}"
    );

    // An instance that exists and is not yet `Active`: the state gate never speaks either,
    // and the clause is the same one.
    let created = emulator.given_instance().await;
    let (status, _, body) = emulator
        .send_detailed(
            "PATCH",
            &format!("/api/instance/{created}"),
            Some(json!({ "instanceName": "trailing-" })),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case a live instance: expected the constraint refusal, got {status} with {body}"
    );
    assert_eq!(
        error_message(&body),
        one_error(&name_clause),
        "case a live instance: expected the instanceName clause, got {body}"
    );

    // And the stored record is untouched: a rename the expression refuses leaves the name the
    // instance already carried.
    let (status, body) = emulator
        .send(
            "POST",
            "/api/instance",
            Some(json!({ "instanceName": "state gate" })),
        )
        .await;
    assert_eq!(
        status, 200,
        "case the stored name: CreateInstance expected 200, got {status} with {body}"
    );
    let id = body["instance"]["instanceId"]
        .as_str()
        .unwrap_or_else(|| panic!("case the stored name: no instanceId in {body}"))
        .to_string();
    poll_until_active(&emulator, "the stored name", &id).await;
    for refused in ["%taken over", "bad/name", ""] {
        let (status, body) = emulator
            .send(
                "PATCH",
                &format!("/api/instance/{id}"),
                Some(json!({ "instanceName": refused })),
            )
            .await;
        assert_eq!(
            status, 400,
            "case the stored name ({refused:?}): expected 400, got {status} with {body}"
        );
        let (status, stored) = emulator
            .send("GET", &format!("/api/instance/{id}"), None)
            .await;
        assert_eq!(
            status, 200,
            "case the stored name ({refused:?}): GetInstance expected 200, got {status} with \
             {stored}"
        );
        assert_eq!(
            stored["instance"]["instanceName"].as_str(),
            Some("state gate"),
            "case the stored name ({refused:?}): a refused rename must store nothing, got \
             {stored}"
        );
    }
}

/// The `@pattern` of `DataLakeDatasetName`, the shape the dataset URI's `name` label targets
/// (`smithy_query(query="shape", shape="DataLakeDatasetName", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`).
const DATASET_NAME_PATTERN: &str = "^[a-z0-9_]+$";

/// The published maximum length of `DataLakeDatasetName`, from the same source — longer than
/// `DataLakeNamespaceName`'s [`NAMESPACE_NAME_MAX_LENGTH`], which is what makes the two
/// labels of one dataset URI answerable only by their own shapes.
const DATASET_NAME_MAX_LENGTH: usize = 75;

/// One data-lake dataset route: the operation, its HTTP method, its URI as the model's
/// `http` trait spells it, and a body its `@required` members admit.
type DatasetRoute = (&'static str, &'static str, String, Option<Value>);

/// The URI the four single-dataset operations are addressed at.
fn dataset_path(instance_id: &str, namespace: &str, name: &str) -> String {
    format!("/api/datalake/instance/{instance_id}/namespaces/{namespace}/datasets/{name}")
}

/// The URI `ListDataLakeDatasets` is addressed at.
fn list_datasets_path(instance_id: &str, namespace: &str) -> String {
    format!("/api/datalake/instance/{instance_id}/namespaces/{namespace}/datasets")
}

/// The four routes whose URI carries BOTH data-lake dataset labels — the `namespace` the
/// dataset lives in (`DataLakeNamespaceName`) and its own `name` (`DataLakeDatasetName`) —
/// addressed at `instance_id` with those two labels.
///
/// SOURCE of the list: the operations whose `http` URI carries a dataset name
/// (`smithy_query(query="digest", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`).
fn dataset_name_routes(instance_id: &str, namespace: &str, name: &str) -> Vec<DatasetRoute> {
    let path = dataset_path(instance_id, namespace, name);
    vec![
        (
            "CreateDataLakeDataset",
            "PUT",
            path.clone(),
            Some(json!({ "schema": minimal_dataset_schema() })),
        ),
        ("GetDataLakeDataset", "GET", path.clone(), None),
        (
            "UpdateDataLakeDataset",
            "PATCH",
            path.clone(),
            Some(json!({ "description": "the orders dataset" })),
        ),
        ("DeleteDataLakeDataset", "DELETE", path, None),
    ]
}

/// Every route whose URI carries a `namespace` label of `DataLakeNamespaceName` — the four
/// above plus `ListDataLakeDatasets`, which pages a namespace's datasets and so carries that
/// label alone — with the dataset label, where a route carries one, fixed to a name its own
/// shape admits, so `namespace` is the only label in question.
fn dataset_namespace_label_routes(instance_id: &str, namespace: &str) -> Vec<DatasetRoute> {
    let mut routes = dataset_name_routes(instance_id, namespace, DATASET_NAME);
    routes.push((
        "ListDataLakeDatasets",
        "GET",
        list_datasets_path(instance_id, namespace),
        None,
    ));
    routes
}

/// The forms the two labels of a dataset URI take together, each a pair a client could
/// really send: both admitted, each one alone outside the shape it targets, both outside, a
/// value past each shape's published maximum length, a percent-escaped character outside
/// both, and a value the dataset shape admits that the namespace shape is too short for.
fn dataset_label_forms() -> Vec<(&'static str, String, String)> {
    vec![
        (
            "two labels both shapes admit",
            NAMESPACE_NAME.to_string(),
            DATASET_NAME.to_string(),
        ),
        (
            "a namespace label carrying uppercase",
            "Orders".to_string(),
            DATASET_NAME.to_string(),
        ),
        (
            "a dataset label carrying a hyphen",
            NAMESPACE_NAME.to_string(),
            "shipment-lines".to_string(),
        ),
        (
            "both labels outside their expression",
            "Orders".to_string(),
            "Lines".to_string(),
        ),
        (
            "a namespace label past the longest a namespace name may be",
            "z".repeat(NAMESPACE_NAME_MAX_LENGTH + 1),
            DATASET_NAME.to_string(),
        ),
        (
            "a dataset label past the longest a dataset name may be",
            NAMESPACE_NAME.to_string(),
            "d".repeat(DATASET_NAME_MAX_LENGTH + 1),
        ),
        (
            "labels whose escaped character is outside both shapes",
            "orders%20lake".to_string(),
            "shipment%20lines".to_string(),
        ),
        (
            // Inside the dataset shape's bound and past the namespace shape's: a pair no
            // label-first refusal could tell apart from the row above.
            "a dataset label longer than a namespace name may be",
            NAMESPACE_NAME.to_string(),
            "d".repeat(NAMESPACE_NAME_MAX_LENGTH + 1),
        ),
    ]
}

/// RULE, the DATA LAKE's order on the routes that carry TWO name labels: every modelled
/// constraint of the request is held FIRST — each label to the shape IT targets — and the
/// addressed instance is authorized after, so a label outside its shape is
/// `ValidationException` (HTTP 400) naming that member even for a well-formed `instanceId`
/// naming no instance of this account, while a pair both shapes admit reaches the
/// authorization step and is answered the data lake's own denial.
///
/// The rows span every data-lake dataset route ([`dataset_namespace_label_routes`]: four
/// HTTP methods, a read, a listing, a create, an update and a delete) crossed with every
/// form the two labels take together ([`dataset_label_forms`]) and with two `instanceId`s
/// that name no instance — so neither the route nor the instance decides the answer, only
/// what the labels hold.
#[tokio::test]
async fn every_dataset_route_authorizes_the_instance_before_it_judges_its_labels() {
    let emulator = Emulator::new();

    // What the shapes the two labels target admit: their published `@length` and `@pattern`,
    // as this suite already states them.
    let admits = |value: &str, max: usize| {
        !value.is_empty()
            && value.len() <= max
            && value
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    };

    for unknown in [UNKNOWN_INSTANCE, OTHER_UNKNOWN_INSTANCE] {
        for (form, namespace, name) in dataset_label_forms() {
            let routes = dataset_name_routes(unknown, &namespace, &name)
                .into_iter()
                .chain([(
                    "ListDataLakeDatasets",
                    "GET",
                    list_datasets_path(unknown, &namespace),
                    None,
                )]);
            for (operation, method, path, request) in routes {
                let case = format!("{operation} at {unknown} with {form}");
                // The listing carries no dataset label, so only `namespace` is in question
                // for it.
                let judged_labels = operation != "ListDataLakeDatasets";
                let admitted = admits(&namespace, NAMESPACE_NAME_MAX_LENGTH)
                    && (!judged_labels || admits(&name, DATASET_NAME_MAX_LENGTH));
                let (status, error_type, body) =
                    emulator.send_detailed(method, &path, request).await;
                if admitted {
                    assert_eq!(
                        (status, error_code(&body).as_str()),
                        (403, "AccessDeniedException"),
                        "case {case:?}: labels both shapes admit reach the authorization \
                         step, got {status} with {body}"
                    );
                    assert_eq!(
                        error_message(&body),
                        DATA_LAKE_DENIAL_SENTENCE,
                        "case {case:?}: expected the data lake's denial sentence, got {body}"
                    );
                    continue;
                }
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, "ValidationException"),
                    "case {case:?}: a label outside its shape is refused about that member, \
                     got {status} with {body}"
                );
                // The header a restJson1 client resolves the error SHAPE from must name it too.
                assert!(
                    error_type.contains("ValidationException"),
                    "case {case:?}: expected an x-amzn-errortype naming ValidationException, \
                     got {error_type:?}"
                );
                let message = error_message(&body);
                assert!(
                    (message.contains("'namespace'") || message.contains("'name'"))
                        && message.contains("failed to satisfy constraint"),
                    "case {case:?}: expected a clause naming the label at fault, got \
                     {message:?}"
                );
                // The refusal is about the request's own values, so it says nothing about
                // the instance it addressed.
                assert!(
                    !message.contains(unknown) && !message.contains(DATA_LAKE_DENIAL_SENTENCE),
                    "case {case:?}: the clause must not carry the denial, got {message:?}"
                );
            }
        }
    }
}

/// RULE, the other half: authorizing the instance first moves WHEN a dataset route's labels
/// are judged, not whether they are — inside an instance this account holds, a label outside
/// the shape IT targets is still `ValidationException` (HTTP 400) stating that member and
/// the requirement it broke, each label held to its own shape, both reported when both
/// break, and a refused write persists nothing.
///
/// The rows cross the two label shapes of a dataset URI — `DataLakeNamespaceName`
/// (`@length 1..50`, `@pattern` [`NAMESPACE_NAME_PATTERN`]) at the `namespace` member and
/// `DataLakeDatasetName` (`@length 1..75`, `@pattern` [`DATASET_NAME_PATTERN`]) at the `name`
/// member — with the constraint classes a label can break, over every route that carries
/// each.
#[tokio::test]
async fn inside_a_live_instance_a_dataset_label_outside_its_shape_is_refused_at_its_own_member() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    let (status, body) = emulator
        .send(
            "PUT",
            &namespace_path(&instance_id, NAMESPACE_NAME),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateDataLakeNamespace expected 200, got {status} with {body}"
    );
    let outside = |pattern: &str| {
        format!(
            "Member must satisfy regular expression pattern: {}",
            published(pattern)
        )
    };
    let too_long = |max: usize| format!("Member must have length less than or equal to {max}");

    // Rows the `namespace` label owns, driven over every route that carries one — the
    // listing included, whose only name label it is.
    let namespace_rows: Vec<(&str, String, String)> = vec![
        (
            "a namespace label carrying uppercase",
            "Orders".to_string(),
            outside(NAMESPACE_NAME_PATTERN),
        ),
        (
            // A hyphen is inside the flow shape and outside this one.
            "a namespace label carrying a hyphen",
            "orders-2026".to_string(),
            outside(NAMESPACE_NAME_PATTERN),
        ),
        (
            "a namespace label one character past the published maximum length",
            "z".repeat(NAMESPACE_NAME_MAX_LENGTH + 1),
            too_long(NAMESPACE_NAME_MAX_LENGTH),
        ),
    ];
    let mut refused_labels: Vec<String> = Vec::new();
    for (form, namespace, requirement) in namespace_rows {
        refused_labels.push(namespace.clone());
        for (operation, method, path, request) in
            dataset_namespace_label_routes(&instance_id, &namespace)
        {
            let case = format!("{operation} with {form}");
            assert_label_refusal(
                &emulator,
                &case,
                method,
                &path,
                request,
                &one_error(&clause("namespace", &requirement)),
            )
            .await;
        }
    }

    // Rows the dataset `name` label owns, driven over the four routes that carry one.
    let name_rows: Vec<(&str, String, String)> = vec![
        (
            "a dataset label carrying uppercase",
            "Lines".to_string(),
            outside(DATASET_NAME_PATTERN),
        ),
        (
            "a dataset label carrying a hyphen",
            "shipment-lines".to_string(),
            outside(DATASET_NAME_PATTERN),
        ),
        (
            "a dataset label one character past the published maximum length",
            "d".repeat(DATASET_NAME_MAX_LENGTH + 1),
            too_long(DATASET_NAME_MAX_LENGTH),
        ),
    ];
    for (form, name, requirement) in name_rows {
        refused_labels.push(name.clone());
        for (operation, method, path, request) in
            dataset_name_routes(&instance_id, NAMESPACE_NAME, &name)
        {
            let case = format!("{operation} with {form}");
            assert_label_refusal(
                &emulator,
                &case,
                method,
                &path,
                request,
                &one_error(&clause("name", &requirement)),
            )
            .await;
        }
    }

    // Both labels outside their own shape: one envelope, a clause per label, in the order
    // the model declares the members — exactly what the boundary walk would have counted.
    let both = format!(
        "2 validation errors detected: {}; {}",
        clause("namespace", &outside(NAMESPACE_NAME_PATTERN)),
        clause("name", &outside(DATASET_NAME_PATTERN))
    );
    refused_labels.push("Lake".to_string());
    for (operation, method, path, request) in dataset_name_routes(&instance_id, "Lake", "Lines") {
        let case = format!("{operation} with both labels outside their expression");
        assert_label_refusal(&emulator, &case, method, &path, request, &both).await;
    }

    // A refused write created nothing: neither the namespace listing nor the dataset listing
    // of the namespace that does exist reports a resource under any of the labels above.
    for (listing, path) in [
        (
            "ListDataLakeNamespaces",
            format!("/api/datalake/instance/{instance_id}/namespaces"),
        ),
        (
            "ListDataLakeDatasets",
            list_datasets_path(&instance_id, NAMESPACE_NAME),
        ),
    ] {
        let (status, body) = emulator.send("GET", &path, None).await;
        assert_eq!(
            status, 200,
            "case {listing:?}: expected 200, got {status} with {body}"
        );
        let reported = body.to_string();
        for label in &refused_labels {
            assert!(
                !reported.contains(label.as_str()),
                "case {listing:?}: a refused write must persist nothing, but {label:?} is in \
                 {reported}"
            );
        }
    }
}

/// Assert one dataset route refused `path` with `expected`: the status, the error shape the
/// `x-amzn-errortype` header names, and the whole sentence.
async fn assert_label_refusal(
    emulator: &Emulator,
    case: &str,
    method: &str,
    path: &str,
    request: Option<Value>,
    expected: &str,
) {
    let (status, error_type, body) = emulator.send_detailed(method, path, request).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected 400 ValidationException, got {status} with {body}"
    );
    // The header a restJson1 client resolves the error SHAPE from must name it too.
    assert!(
        error_type.contains("ValidationException"),
        "case {case:?}: expected an x-amzn-errortype naming ValidationException, got \
         {error_type:?}"
    );
    let message = error_message(&body);
    assert_eq!(
        message, expected,
        "case {case:?}: expected the member-and-requirement wording, got {message:?}"
    );
}

/// RULE, the control for the two above: a label the shape IT targets admits is not refused
/// about that label at all — including a dataset name longer than a namespace name may be,
/// which only the dataset shape's own bound can admit — on every dataset route.
#[tokio::test]
async fn inside_a_live_instance_dataset_labels_each_shape_admits_are_never_refused_about_a_label() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    let (status, body) = emulator
        .send(
            "PUT",
            &namespace_path(&instance_id, NAMESPACE_NAME),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateDataLakeNamespace expected 200, got {status} with {body}"
    );

    // Rows: a dataset name of the shortest length its shape admits, one of letters, digits
    // and underscores, one at the published maximum, and one past the longest a NAMESPACE
    // name may be — every one inside `DataLakeDatasetName`.
    let names = [
        ("the shortest dataset name the shape admits", "d".to_string()),
        (
            "a dataset name of letters, digits and underscores",
            "shipment_lines_2026".to_string(),
        ),
        (
            "a dataset name longer than a namespace name may be",
            "d".repeat(NAMESPACE_NAME_MAX_LENGTH + 1),
        ),
        (
            "the longest dataset name the shape admits",
            "d".repeat(DATASET_NAME_MAX_LENGTH),
        ),
    ];
    for (form, name) in names {
        for (operation, method, path, request) in
            dataset_name_routes(&instance_id, NAMESPACE_NAME, &name)
        {
            let case = format!("{operation} with {form}");
            let (status, _, body) = emulator.send_detailed(method, &path, request).await;
            let message = error_message(&body);
            assert!(
                !message.contains("'namespace'")
                    && !message.contains("'name'")
                    && !message.contains("failed to satisfy constraint"),
                "case {case:?}: labels both shapes admit must not be refused about a label, got \
                 {status} with {body}"
            );
        }
    }
}

/// An `instanceId` the modelled `UUID` shape refuses on BOTH its constraint classes: shorter
/// than the declared length and outside the declared expression.
const MALFORMED_INSTANCE: &str = "not-a-uuid";

/// One call a refusal is asserted about, with the clauses its envelope must carry: the case,
/// the HTTP method, the URI, the body, and those clauses in order.
type RefusedCall = (String, &'static str, String, Option<Value>, Vec<String>);

/// [`RefusedCall`] for a table whose cases are written out rather than built per route.
type RefusedCase = (
    &'static str,
    &'static str,
    String,
    Option<Value>,
    Vec<String>,
);

/// AWS's envelope over the clauses a refusal carries, counted the way the service counts them.
fn counted(clauses: &[String]) -> String {
    match clauses.len() {
        1 => one_error(&clauses[0]),
        n => format!("{n} validation errors detected: {}", clauses.join("; ")),
    }
}

/// The two clauses the boundary walk states for [`MALFORMED_INSTANCE`], in the order it
/// collects them — the bound before the expression.
fn malformed_instance_clauses() -> Vec<String> {
    vec![
        clause(
            "instanceId",
            "Member must have length greater than or equal to 36",
        ),
        clause("instanceId", &pattern_requirement(UUID_PATTERN)),
    ]
}

/// RULE: a refusal that happens before any handler counts a clause for EVERY modelled
/// constraint the request breaks, whichever walk judged the member — so a resource name label
/// this service judges after authorizing the instance keeps its clause when the request also
/// breaks a member the boundary walk judges, and the clauses are ordered by the input shape's
/// own member order.
///
/// Driven over EVERY route of this service that holds a name label back, with the one
/// companion every one of them carries — a malformed `instanceId`, which the walk refuses on
/// both its constraint classes — so no route can lose its label's clause unnoticed. The rows
/// cross the three label shapes and both label counts a URI carries (one label, and a
/// dataset's namespace AND name together).
#[tokio::test]
async fn a_label_judged_after_authorization_keeps_its_clause_on_every_route_that_holds_one_back() {
    let emulator = Emulator::new();

    // Rows: (case, method, URI, body, the clauses the held-back labels add after the two the
    // malformed instanceId states).
    let mut rows: Vec<RefusedCall> = Vec::new();
    for (operation, method, path, request, label) in
        flow_name_routes(MALFORMED_INSTANCE, "orders_flow")
    {
        rows.push((
            format!("{operation} with a flow name outside its expression"),
            method,
            path,
            request,
            vec![clause(label, &pattern_requirement(FLOW_NAME_PATTERN))],
        ));
    }
    for (operation, method, path, request, label) in namespace_name_routes(MALFORMED_INSTANCE, "Orders") {
        rows.push((
            format!("{operation} with a namespace name outside its expression"),
            method,
            path,
            request,
            vec![clause(label, &pattern_requirement(NAMESPACE_NAME_PATTERN))],
        ));
    }
    for (operation, method, path, request) in
        dataset_namespace_label_routes(MALFORMED_INSTANCE, "Orders")
    {
        rows.push((
            format!("{operation} with a dataset namespace label outside its expression"),
            method,
            path,
            request,
            vec![clause("namespace", &pattern_requirement(NAMESPACE_NAME_PATTERN))],
        ));
    }
    for (operation, method, path, request) in
        dataset_name_routes(MALFORMED_INSTANCE, "Orders", "Lines")
    {
        rows.push((
            format!("{operation} with both dataset labels outside their expression"),
            method,
            path,
            request,
            vec![
                clause("namespace", &pattern_requirement(NAMESPACE_NAME_PATTERN)),
                clause("name", &pattern_requirement(DATASET_NAME_PATTERN)),
            ],
        ));
    }

    for (case, method, path, request, label_clauses) in rows {
        let mut expected = malformed_instance_clauses();
        expected.extend(label_clauses);
        let (status, error_type, body) = emulator.send_detailed(method, &path, request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {body}"
        );
        assert!(
            error_type.contains("ValidationException"),
            "case {case:?}: expected an x-amzn-errortype naming ValidationException, got \
             {error_type:?}"
        );
        let message = error_message(&body);
        assert_eq!(
            message,
            counted(&expected),
            "case {case:?}: expected every clause the request's members break, got {message:?}"
        );
    }
}

/// RULE, the same parity against the OTHER classes of member a request can break beside a
/// held-back label: another identifier label of the URI, a query parameter outside its
/// modelled range, and a body member below its modelled length — each counted in one envelope
/// with the label's clause, in the input shape's member order.
///
/// The last rows are the controls that nothing else moved: a label the shape ADMITS adds no
/// clause, a label that is the only invalid value is still the handler's single-clause refusal
/// under a live instance, and a well-formed `instanceId` naming no instance of this account is
/// still the authorization failure with no clause at all.
#[tokio::test]
async fn a_label_judged_after_authorization_is_counted_with_whatever_else_the_request_breaks() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    let flow_outside = clause("flowName", &pattern_requirement(FLOW_NAME_PATTERN));
    let too_short = |path: &str| {
        clause(
            path,
            &format!("Member must have length greater than or equal to {EVENT_GROUP_ID_MIN_LENGTH}"),
        )
    };
    let absent = |path: &str| {
        format!("Value null at '{path}' failed to satisfy constraint: Member must not be null")
    };

    // Rows: (case, method, URI, body, the clauses the one envelope must carry in order).
    let rows: Vec<RefusedCase> = vec![
        (
            "a flow name outside its expression beside a malformed executionId",
            "GET",
            flow_execution_path(&instance_id, "orders_flow", MALFORMED_INSTANCE),
            None,
            vec![
                flow_outside.clone(),
                clause(
                    "executionId",
                    "Member must have length greater than or equal to 36",
                ),
                clause("executionId", &pattern_requirement(UUID_PATTERN)),
            ],
        ),
        (
            "a flow name outside its expression beside a page size past the modelled maximum",
            "GET",
            format!(
                "{}?maxResults={}",
                flow_executions_path(&instance_id, "orders_flow"),
                MAX_RESULTS_MAX + 1
            ),
            None,
            vec![
                flow_outside.clone(),
                clause(
                    "maxResults",
                    &format!("Member must have value less than or equal to {MAX_RESULTS_MAX}"),
                ),
            ],
        ),
        (
            "both dataset labels outside their expression beside an empty description",
            "PUT",
            dataset_path(&instance_id, "Orders", "Lines"),
            Some(json!({ "schema": minimal_dataset_schema(), "description": "" })),
            vec![
                clause("namespace", &pattern_requirement(NAMESPACE_NAME_PATTERN)),
                clause("name", &pattern_requirement(DATASET_NAME_PATTERN)),
                too_short("description"),
            ],
        ),
        (
            "a namespace name outside its expression beside an empty description",
            "PATCH",
            namespace_path(&instance_id, "Orders"),
            Some(json!({ "description": "" })),
            vec![
                clause("name", &pattern_requirement(NAMESPACE_NAME_PATTERN)),
                too_short("description"),
            ],
        ),
        (
            // The one request no label can be restored into: a body that omits a `@required`
            // member leaves no input built to read the label off at all, so the clause the
            // walk states for that member stands alone — the shared collecting walk's own
            // boundary, which every class of constraint judged outside it shares.
            "a flow name outside its expression beside a required member the body omits",
            "PUT",
            flow_path(&instance_id, "orders_flow"),
            Some(json!({})),
            vec![absent("sources")],
        ),
        (
            // The control: a label the shape admits contributes no clause, so the envelope
            // counts exactly what the other member broke.
            "a flow name the shape admits beside a malformed executionId",
            "GET",
            flow_execution_path(&instance_id, FLOW_NAME, MALFORMED_INSTANCE),
            None,
            vec![
                clause(
                    "executionId",
                    "Member must have length greater than or equal to 36",
                ),
                clause("executionId", &pattern_requirement(UUID_PATTERN)),
            ],
        ),
        (
            // The control the ordering rests on: a label that is the ONLY invalid value is
            // judged by the handler, after the instance it addresses is authorized — one
            // clause, as before.
            "a flow name that is the only invalid value of the request",
            "GET",
            flow_execution_path(&instance_id, "orders_flow", VALID_EXECUTION_ID),
            None,
            vec![flow_outside],
        ),
    ];

    for (case, method, path, request, expected) in rows {
        let (status, body) = emulator.send(method, &path, request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message,
            counted(&expected),
            "case {case:?}: expected every clause the request's members break, got {message:?}"
        );
    }

    // And the control for the step the held-back labels exist for: an instanceId of the form
    // the service mints that names no instance of this account is still the authorization
    // failure, with no clause about the label at all.
    let path = flow_execution_path(UNKNOWN_INSTANCE, "orders_flow", VALID_EXECUTION_ID);
    let (status, body) = emulator.send("GET", &path, None).await;
    let message = error_message(&body);
    assert_eq!(
        (status, error_code(&body).as_str(), message.as_str()),
        (
            403,
            "AccessDeniedException",
            expected_authorization_failure(&path, UNKNOWN_INSTANCE).as_str()
        ),
        "case \"an unknown instance beside a flow name outside its expression\": expected the \
         gateway's authorization sentence, got {status} with {body}"
    );
}
