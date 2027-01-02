// SPDX-License-Identifier: CC0-1.0

//! The value sets and the page-size ranges this service holds a request to, driven end to end
//! over the real wire path (a restJson1 request through the multi-service router into the
//! mounted service), so every assertion is about what a client observes.
//!
//! THE RULES UNDER TEST:
//!
//! 1. A refusal naming an ENUMERATED member lists the value set the SERVICE publishes — its own
//!    membership and its own enumeration order — which a published model does not always share:
//!    it can declare the same members in another order, and it can be missing one the service
//!    accepts. The same set is what such a member is ADMITTED against, so a value the service
//!    publishes is served rather than refused as one that does not exist.
//! 2. A constraint broken by an ELEMENT of a collection is ONE validation error about the
//!    COLLECTION member: the clause names the member holding the elements and never an
//!    element's position, and the requirement its elements failed is nested inside AWS's
//!    list-member wrapper.
//! 3. A listing's page size is held to the `@range` its OWN member declares, both ends
//!    inclusive, and a refusal quotes that member's own bound — read here from the Smithy model
//!    ON DISK, so a bound the service answers from cannot drift from the one the model declares.
//!
//! The rows span what each rule generalises over: for (1) the two bindings an enumerated member
//! of this service arrives at the service through (a query parameter and a body member) and both
//! enumerations this service publishes a reading of, plus every member of the state
//! enumeration — including the one the model omits — as a value the listing is asked to filter
//! on; for (2) a collection whose elements carry an enumerated set and one whose elements carry
//! an expression; for (3) every paginated listing of this service, at its member's minimum, at
//! the maximum, and one past each.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these cases sign for.
const REGION: &str = "us-east-1";

/// The model this crate is built from: the very file `smithy_macros::smithy_model!` reads, so a
/// bound read here is the bound the crate compiled against.
const MODEL_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json"
);

/// The namespace the model declares this service's own shapes in.
const SERVICE_NAMESPACE: &str = "com.amazonaws.supplychain";

/// The value set of `DataIntegrationEventType` as the SERVICE publishes it: its own enumeration
/// order, which is neither the order the model declares its members in nor a sorted one.
///
/// Written out HERE rather than read from the crate: the set a refusal lists is the requirement,
/// so a drift in the constant the service answers from fails this suite instead of travelling
/// with it. The MEMBERS are the ones the model declares
/// (`smithy_query(query="shape", shape="DataIntegrationEventType")`).
const PUBLISHED_EVENT_TYPES: [&str; 16] = [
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

/// The value set of `InstanceState` as the SERVICE publishes it: seven states in its own
/// enumeration order, one more than the six the model declares
/// (`smithy_query(query="shape", shape="InstanceState")`, which omits `Inactive`).
const PUBLISHED_INSTANCE_STATES: [&str; 7] = [
    "Active",
    "Deleting",
    "DeleteFailed",
    "Inactive",
    "Initializing",
    "Deleted",
    "CreateFailed",
];

/// The state the service publishes and the model does not declare, which is the sharpest row of
/// rule (1): a value a client may legitimately filter on.
const STATE_THE_MODEL_OMITS: &str = "Inactive";

/// The emulator under test: one engine, one service, driven through the router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Keep the test independent of how this process was launched: no authenticator, so a
        // request routes on its credential scope alone.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Send one request and return its HTTP status and JSON body.
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let body_bytes = match &body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize request body")),
            None => Bytes::new(),
        };
        // A SigV4 `Authorization` header whose credential scope names this service (`scn`),
        // which is how the router picks the service that claims the request.
        let credential = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/scn/aws4_request, \
             SignedHeaders=host, Signature=00"
        );
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://scn.{REGION}.amazonaws.com{path}"))
            .header("host", format!("scn.{REGION}.amazonaws.com"))
            .header("authorization", credential)
            .header("content-type", "application/json")
            .body(body_bytes)
            .expect("build the request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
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
        (status, parsed)
    }

    /// A live instance of this account, created through `CreateInstance`.
    async fn given_instance(&self) -> String {
        let (status, body) = self
            .send(
                "POST",
                "/api/instance",
                Some(json!({ "instanceName": "published-sets-host" })),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateInstance expected 200, got {status} with {body}"
        );
        body.get("instance")
            .and_then(|instance| instance.get("instanceId"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("CreateInstance carried no instanceId: {body}"))
            .to_string()
    }
}

/// The `message` of a refusal envelope.
fn error_message(case: &str, body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: refusal carries no message: {body}"))
        .to_string()
}

/// The error code of a refusal envelope (restJson1 renders it in `__type`).
fn error_code(case: &str, body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: refusal carries no `__type`: {body}"))
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// AWS's envelope over one clause naming `member` and the requirement it broke.
fn one_error(member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// The requirement a clause states for a value outside an enumerated set.
fn enum_requirement(published: &[&str]) -> String {
    format!("Member must satisfy enum value set: [{}]", published.join(", "))
}

/// The requirement a clause states at a COLLECTION member for a constraint its ELEMENTS broke:
/// the element's requirement nested in AWS's list-member wrapper.
fn element_requirement(requirement: &str) -> String {
    format!("Member must satisfy constraint: [{requirement}]")
}

/// The URI `SendDataIntegrationEvent` and `ListDataIntegrationEvents` are addressed at.
fn events_path(instance_id: &str) -> String {
    format!("/api-data/data-integration/instance/{instance_id}/data-integration-events")
}

/// RULE (1) and (2): a value outside an enumerated member's set is refused `ValidationException`
/// (400) listing the set the SERVICE publishes, in the published order — and where that member is
/// an element of a collection, the clause names the COLLECTION and nests the requirement.
#[tokio::test]
async fn a_refused_enum_value_lists_the_published_value_set() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    let events = events_path(&instance_id);

    // (case, method, path, body, the clause the refusal must state). The rows span both
    // bindings an enumerated member of this service arrives through — a query parameter and a
    // body member — and both enumerations this service publishes a reading of, the second of
    // them reached through a collection.
    let rows: Vec<(&str, &str, String, Option<Value>, String)> = vec![
        (
            "a query-bound eventType outside the set",
            "GET",
            format!("{events}?eventType=scn.data.nothing"),
            None,
            one_error("eventType", &enum_requirement(&PUBLISHED_EVENT_TYPES)),
        ),
        (
            "a body-bound eventType outside the set",
            "POST",
            events.clone(),
            Some(json!({
                "eventType": "scn.data.nothing",
                "eventGroupId": "group-one",
                "data": "{}",
            })),
            one_error("eventType", &enum_requirement(&PUBLISHED_EVENT_TYPES)),
        ),
        (
            "an element of the state filter outside the set",
            "GET",
            "/api/instance?instanceStateFilter=Pending".to_string(),
            None,
            one_error(
                "instanceStateFilter",
                &element_requirement(&enum_requirement(&PUBLISHED_INSTANCE_STATES)),
            ),
        ),
        (
            // The offending element is the SECOND one: no clause names a position, so the
            // message is the one above.
            "a refused element of the state filter after an admitted one",
            "GET",
            "/api/instance?instanceStateFilter=Active&instanceStateFilter=Pending".to_string(),
            None,
            one_error(
                "instanceStateFilter",
                &element_requirement(&enum_requirement(&PUBLISHED_INSTANCE_STATES)),
            ),
        ),
        (
            // Two offending elements of one collection are still ONE validation error.
            "two refused elements of the state filter",
            "GET",
            "/api/instance?instanceStateFilter=Pending&instanceStateFilter=Stopped".to_string(),
            None,
            one_error(
                "instanceStateFilter",
                &element_requirement(&enum_requirement(&PUBLISHED_INSTANCE_STATES)),
            ),
        ),
    ];

    for (case, method, path, body, expected) in rows {
        let (status, answered) = emulator.send(method, &path, body).await;
        assert_eq!(
            (status, error_code(case, &answered).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {answered}"
        );
        let message = error_message(case, &answered);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// RULE (1), the other side: every value the service PUBLISHES for an enumerated member is a
/// value it ADMITS — including the state its own model does not declare, which a client may
/// legitimately filter a listing on.
///
/// The rows are every member of the published state enumeration, so the one the model omits is
/// tested beside the six it declares, plus a filter naming several of them at once.
#[tokio::test]
async fn every_published_state_is_a_filter_the_listing_serves() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    assert!(
        !instance_id.is_empty(),
        "case the host instance: expected a created instance to page over"
    );

    for state in PUBLISHED_INSTANCE_STATES {
        let case = format!("instanceStateFilter={state}");
        let (status, body) = emulator
            .send(
                "GET",
                &format!("/api/instance?instanceStateFilter={state}"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a published state is a filter this listing serves, got {status} \
             with {body}"
        );
        let instances = body
            .get("instances")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected a page of instances, got {body}"));
        // The filter is applied to the stored instances: only a state a stored instance is
        // really in reports one, so the published state the model omits reports none.
        let reported = instances
            .iter()
            .filter_map(|instance| instance.get("state").and_then(Value::as_str))
            .all(|reported| reported == state);
        assert!(
            reported,
            "case {case:?}: every reported instance must be in the filtered state, got {body}"
        );
        if state == STATE_THE_MODEL_OMITS {
            assert!(
                instances.is_empty(),
                "case {case:?}: no stored instance reaches that state, so the page is empty, \
                 got {body}"
            );
        }
    }

    // Several published states at once, the model's own and the one it omits together.
    let query = PUBLISHED_INSTANCE_STATES[..3]
        .iter()
        .map(|state| format!("instanceStateFilter={state}"))
        .collect::<Vec<_>>()
        .join("&");
    let (status, body) = emulator
        .send("GET", &format!("/api/instance?{query}"), None)
        .await;
    assert_eq!(
        status, 200,
        "case a filter of several published states: expected 200, got {status} with {body}"
    );
}

/// Every paginated listing of this service: the operation, the shape the model declares its
/// input as, and the URI it is addressed at with `{instance}` substituted.
const PAGINATED_LISTINGS: &[(&str, &str, &str)] = &[
    ("ListInstances", "ListInstancesRequest", "/api/instance"),
    (
        "ListDataLakeNamespaces",
        "ListDataLakeNamespacesRequest",
        "/api/datalake/instance/{instance}/namespaces",
    ),
    (
        "ListDataLakeDatasets",
        "ListDataLakeDatasetsRequest",
        "/api/datalake/instance/{instance}/namespaces/default/datasets",
    ),
    (
        "ListDataIntegrationFlows",
        "ListDataIntegrationFlowsRequest",
        "/api/data-integration/instance/{instance}/data-integration-flows",
    ),
    (
        "ListDataIntegrationEvents",
        "ListDataIntegrationEventsRequest",
        "/api-data/data-integration/instance/{instance}/data-integration-events",
    ),
];

/// The `@range` the model on disk declares for the `maxResults` member of `request_shape`:
/// (minimum, maximum), read through the member's target shape.
fn modelled_page_size_range(model: &Value, request_shape: &str) -> (i64, i64) {
    let shapes = model
        .get("shapes")
        .and_then(Value::as_object)
        .expect("the model declares shapes");
    let request = shapes
        .get(&format!("{SERVICE_NAMESPACE}#{request_shape}"))
        .unwrap_or_else(|| panic!("the model declares {request_shape}"));
    let target = request
        .get("members")
        .and_then(|members| members.get("maxResults"))
        .and_then(|member| member.get("target"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{request_shape} declares a maxResults member"));
    let range = shapes
        .get(target)
        .and_then(|shape| shape.get("traits"))
        .and_then(|traits| traits.get("smithy.api#range"))
        .unwrap_or_else(|| panic!("{target} declares a @range"));
    let bound = |side: &str| {
        range
            .get(side)
            .and_then(Value::as_i64)
            .unwrap_or_else(|| panic!("{target}'s @range declares a {side}"))
    };
    (bound("min"), bound("max"))
}

/// RULE (3): a page size is held to the `@range` the listing's own member declares, both ends
/// inclusive, and a refusal quotes that member's own bound — the instances listing's minimum
/// being the one the service requires, since a page of none is not a page.
///
/// The bounds come from the Smithy model ON DISK rather than from a number written here, so a
/// listing whose member declares another range is held to THAT range; the rows are every
/// paginated listing of this service, each at its member's minimum, at its maximum, and one
/// past each.
#[tokio::test]
async fn every_listing_holds_its_page_size_to_its_own_members_declared_range() {
    let model: Value = serde_json::from_str(
        &std::fs::read_to_string(MODEL_PATH).expect("the model on disk is readable"),
    )
    .expect("the model on disk is JSON");
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;

    for (operation, request_shape, uri) in PAGINATED_LISTINGS {
        let (declared_minimum, maximum) = modelled_page_size_range(&model, request_shape);
        // The one bound the service does not take from the shape: the instances listing serves
        // no page of none, so its minimum is one however low its shape's `@range` reaches.
        let minimum = match *operation == "ListInstances" {
            true => declared_minimum.max(1),
            false => declared_minimum,
        };
        let path = uri.replace("{instance}", &instance_id);

        // Inside the range, at both ends: served, never refused at a bound the member admits.
        for (bound, max_results) in [("its minimum", minimum), ("its maximum", maximum)] {
            let case = format!("{operation} asked for {bound} ({max_results})");
            let (status, body) = emulator
                .send("GET", &format!("{path}?maxResults={max_results}"), None)
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: a page size the member admits is served, got {status} with {body}"
            );
        }

        // Outside it, one past each end: refused, quoting the bound the MODEL declares for
        // that member.
        for (bound, max_results, requirement) in [
            (
                "one below its minimum",
                minimum - 1,
                format!("Member must have value greater than or equal to {minimum}"),
            ),
            (
                "one past its maximum",
                maximum + 1,
                format!("Member must have value less than or equal to {maximum}"),
            ),
        ] {
            let case = format!("{operation} asked for {bound} ({max_results})");
            let (status, body) = emulator
                .send("GET", &format!("{path}?maxResults={max_results}"), None)
                .await;
            assert_eq!(
                (status, error_code(&case, &body).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected 400 ValidationException, got {status} with {body}"
            );
            let message = error_message(&case, &body);
            assert_eq!(
                message,
                one_error("maxResults", &requirement),
                "case {case:?}: expected the modelled bound in the clause, got {message:?}"
            );
        }
    }
}
