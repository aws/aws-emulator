// SPDX-License-Identifier: CC0-1.0

//! WHICH error identity a refusal of this service names in the `x-amzn-errortype` response
//! header a `restJson1` client resolves the error shape from.
//!
//! The RULE under test: the identity is the PLANE's that answered. The three operations
//! addressed by a resource ARN — the ones the model binds to `/tags/{resourceArn}` — are
//! fronted by the tagging stack, and every refusal of theirs names THAT stack's generic
//! identity: `BadRequestException` for a request it refuses, `NotFoundException` for an ARN
//! that resolves to no resource. Every operation addressed by a resource ID names the modelled
//! shape its own handler raised (`ValidationException` at 400, `ResourceNotFoundException` at
//! 404), the body of every refusal keeps naming the shape the handler really raised, and a
//! served call names no error shape at all.
//!
//! The rows differ along what the rule generalises over: which plane answered (the tagging
//! surface, the Domain surface, the patient-insights runtime host), which of the two refusal
//! classes the plane met (a request it refuses, a resource that does not resolve), which HTTP
//! method carried the request (`GET`, `POST`, `DELETE`), and — the part a single recorded
//! refusal cannot show — which LAYER of this service rendered the failure: a handler's own
//! modelled error, a refusal raised at the request boundary before any handler ran, a request
//! the routing key named no operation for that is served by the route its method and path
//! addressed, and an operation served behind the patient-insights runtime front door.
//!
//! Sources for every value written by hand here:
//!
//! * `smithy_query(query="operation",operation="TagResource,UntagResource,ListTagsForResource",model_path="services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json")`
//!   — the three operations the model binds to `/tags/{resourceArn}`, each with `errors: []`,
//!   so neither identity below is a shape their own model declares: both are recorded
//!   behaviour of the stack in front of them.
//! * `smithy_query(query="shape",shape="ValidationException,ResourceNotFoundException",model_path="services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json")`
//!   — `ValidationException` is `@error client` `@httpError 400` and
//!   `ResourceNotFoundException` `@error client` `@httpError 404`, each with a single `message`
//!   member: the shapes the service's own planes name and the statuses every row expects.
//!
//! The harness (`Emulator`, `error_code`) and the routes are the sibling suites': one way of
//! driving this service, not two.

use serde_json::{json, Value};

use service_com_amazonaws_connecthealth_connecthealth::service::error_type_locator::{
    TAGGING_BAD_REQUEST, TAGGING_NOT_FOUND,
};

use crate::domain_subscription_lifecycle::{error_code, string_at, Emulator};
use crate::patient_insights_job_lifecycle::job_path;
use crate::resource_tag_removal::untag_path;
use crate::resource_tagging::tags_path;

/// The Region every request of this suite is signed for.
const REGION: &str = "us-west-2";

/// The header a `restJson1` client resolves a failure's error shape from.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The two shapes this service's OWN planes raise and name (see the module doc for the
/// `smithy_query` they come from).
const MODELLED_VALIDATION: &str = "ValidationException";
const MODELLED_NOT_FOUND: &str = "ResourceNotFoundException";

/// The code the patient-insights runtime host's authorization layer refuses with — the answer
/// of the layer in front of the service, which names no shape the service raised.
const AUTHORIZER_CODE: &str = "AccessDeniedException";

/// A `domainId` inside what `DomainId` declares (`@length 20..25`, `^(hai-|dom-)[a-z0-9]+$`)
/// that no domain of this service was ever created under.
const UNKNOWN_DOMAIN_ID: &str = "dom-0123456789abcdef";

/// A `jobId` of the form the model declares, naming no job this service holds.
const WELL_FORMED_JOB_ID: &str = "job-000000000000";

/// An ARN of this service's own form that names no resource it holds.
fn unresolvable_arn() -> String {
    format!("arn:aws:health-agent:{REGION}:000000000000:domain/{UNKNOWN_DOMAIN_ID}")
}

/// One failure this service answers, and what identifies it on the wire.
struct Row {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The status the plane that answered refuses with.
    status: u16,
    /// The identity that plane names in [`ERROR_TYPE_HEADER`].
    identity: &'static str,
    /// The shape the BODY names, which is the one the handler raised.
    rendered: &'static str,
}

/// RULE: every refusal names the identity of the plane that answered it, in the header a
/// client resolves the error shape from, while the body keeps naming the shape its handler
/// raised.
#[tokio::test]
async fn every_refusal_names_the_identity_of_the_plane_that_answered() {
    let emulator = Emulator::new(REGION);
    // A live domain, so the rows that need a resolvable resource have one and the rows that do
    // not are refused for the reason they state rather than for a missing domain.
    let created = emulator
        .create_domain(&json!({ "name": "clinic-error-identity" }))
        .await;
    let domain_id = string_at(&created, "domainId");
    let live_arn = string_at(&created, "arn");
    let absent = unresolvable_arn();
    let over_long_key = "k".repeat(129);

    let rows = vec![
        // ---- the tagging surface: the front door's own identity, on both of its classes ----
        Row {
            case: "a tag key the surface refuses (TagResource)",
            method: "POST",
            path: tags_path(&live_arn),
            body: Some(json!({ "tags": { over_long_key: "v" } })),
            status: 400,
            identity: TAGGING_BAD_REQUEST,
            rendered: MODELLED_VALIDATION,
        },
        Row {
            case: "an ARN naming no resource (TagResource)",
            method: "POST",
            path: tags_path(&absent),
            body: Some(json!({ "tags": { "env": "test" } })),
            status: 404,
            identity: TAGGING_NOT_FOUND,
            rendered: MODELLED_NOT_FOUND,
        },
        Row {
            case: "an ARN naming no resource (ListTagsForResource)",
            method: "GET",
            path: tags_path(&absent),
            body: None,
            status: 404,
            identity: TAGGING_NOT_FOUND,
            rendered: MODELLED_NOT_FOUND,
        },
        Row {
            case: "an ARN naming no resource (UntagResource)",
            method: "DELETE",
            path: untag_path(&absent, &["env".to_string()]),
            body: None,
            status: 404,
            identity: TAGGING_NOT_FOUND,
            rendered: MODELLED_NOT_FOUND,
        },
        Row {
            // The routing key names NO operation for this request: it is served by the route
            // its method and path addressed, which is a route of the tagging surface, so the
            // refusal its boundary raises carries that surface's identity too.
            case: "the required query-bound member absent (UntagResource)",
            method: "DELETE",
            path: tags_path(&live_arn),
            body: None,
            status: 400,
            identity: TAGGING_BAD_REQUEST,
            rendered: MODELLED_VALIDATION,
        },
        // ---- the Domain surface: the modelled shape the handler raised ----
        Row {
            case: "a domain id naming no domain (GetDomain)",
            method: "GET",
            path: format!("/domain/{UNKNOWN_DOMAIN_ID}"),
            body: None,
            status: 404,
            identity: MODELLED_NOT_FOUND,
            rendered: MODELLED_NOT_FOUND,
        },
        Row {
            case: "a domain id naming no domain (DeleteDomain)",
            method: "DELETE",
            path: format!("/domain/{UNKNOWN_DOMAIN_ID}"),
            body: None,
            status: 404,
            identity: MODELLED_NOT_FOUND,
            rendered: MODELLED_NOT_FOUND,
        },
        Row {
            // Refused at the request BOUNDARY, before any handler ran.
            case: "a domain id outside its shape (GetDomain)",
            method: "GET",
            path: "/domain/not-a-domain-id".to_string(),
            body: None,
            status: 400,
            identity: MODELLED_VALIDATION,
            rendered: MODELLED_VALIDATION,
        },
        Row {
            // Also a boundary refusal, on a BODY member rather than a path label.
            case: "the required body member absent (CreateDomain)",
            method: "POST",
            path: "/domain".to_string(),
            body: Some(json!({})),
            status: 400,
            identity: MODELLED_VALIDATION,
            rendered: MODELLED_VALIDATION,
        },
        Row {
            // A tag map the create carries is judged by the create's own plane, not by the
            // tagging front door: the same refused key earns the modelled shape here.
            case: "a tag key the create refuses (CreateDomain)",
            method: "POST",
            path: "/domain".to_string(),
            body: Some(json!({
                "name": "clinic-error-identity-create",
                "tags": { "k".repeat(129): "v" },
            })),
            status: 400,
            identity: MODELLED_VALIDATION,
            rendered: MODELLED_VALIDATION,
        },
        // ---- the patient-insights runtime host ----
        Row {
            // Served behind the runtime front door: the domain resolves, so the door lets the
            // request through and the SERVICE answers with its own modelled shape.
            case: "a job naming nothing under a live domain (GetPatientInsightsJob)",
            method: "GET",
            path: job_path(&domain_id, WELL_FORMED_JOB_ID),
            body: None,
            status: 404,
            identity: MODELLED_NOT_FOUND,
            rendered: MODELLED_NOT_FOUND,
        },
        Row {
            // That door's OWN refusal: the layer in front of the service, which names its own
            // code in both places.
            case: "a domain the runtime host cannot authorize (GetPatientInsightsJob)",
            method: "GET",
            path: job_path("not-a-domain-id", WELL_FORMED_JOB_ID),
            body: None,
            status: 403,
            identity: AUTHORIZER_CODE,
            rendered: AUTHORIZER_CODE,
        },
    ];

    for row in rows {
        let case = row.case;
        let response = send(&emulator, row.method, &row.path, row.body.as_ref()).await;
        let status = response.status().as_u16();
        let carried: Vec<String> = response
            .headers()
            .get_all(ERROR_TYPE_HEADER)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .map(str::to_string)
            .collect();
        let body: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        assert_eq!(
            status, row.status,
            "case {case:?}: expected HTTP {}, got {status} with {body}",
            row.status
        );
        assert_eq!(
            carried,
            vec![row.identity.to_string()],
            "case {case:?}: expected {ERROR_TYPE_HEADER} {:?}, got {carried:?}",
            row.identity
        );
        assert_eq!(
            error_code(&body),
            row.rendered,
            "case {case:?}: the body must name the shape the handler raised ({:?}), got {body}",
            row.rendered
        );
    }
}

/// RULE's other half: a response that is not a failure names no error shape at all — the
/// header is a property of a failure, so nothing writes one onto a served call, on the tagging
/// surface or anywhere else.
#[tokio::test]
async fn a_served_call_names_no_error_shape() {
    let emulator = Emulator::new(REGION);
    let created = emulator
        .create_domain(&json!({ "name": "clinic-error-identity-served" }))
        .await;
    let domain_id = string_at(&created, "domainId");
    let arn = string_at(&created, "arn");

    for (case, method, path, body, expected) in [
        (
            "the create itself",
            "POST",
            "/domain".to_string(),
            Some(json!({ "name": "clinic-error-identity-second" })),
            201u16,
        ),
        (
            "a domain read back",
            "GET",
            format!("/domain/{domain_id}"),
            None,
            200,
        ),
        (
            "a tagging call",
            "POST",
            tags_path(&arn),
            Some(json!({ "tags": { "env": "test" } })),
            204,
        ),
        ("the tags read back", "GET", tags_path(&arn), None, 200),
        (
            "a removal",
            "DELETE",
            untag_path(&arn, &["env".to_string()]),
            None,
            204,
        ),
    ] {
        let response = send(&emulator, method, &path, body.as_ref()).await;
        let status = response.status().as_u16();
        let carried: Vec<String> = response
            .headers()
            .get_all(ERROR_TYPE_HEADER)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .map(str::to_string)
            .collect();
        assert_eq!(
            status, expected,
            "case {case:?}: expected HTTP {expected}, got {status}"
        );
        assert!(
            carried.is_empty(),
            "case {case:?}: a served call must name no error shape, got {carried:?}"
        );
    }
}

/// Dispatch one signed request and hand back the whole response, so its headers are readable:
/// the JSON-shaped half of the harness reports the body alone, and this suite's rule is about a
/// HEADER.
async fn send(
    emulator: &Emulator,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> http::Response<bytes::Bytes> {
    let payload = body
        .map(|body| serde_json::to_vec(body).expect("a serializable body"))
        .unwrap_or_default();
    emulator
        .send_bytes(
            method,
            path,
            &[("content-type", "application/json")],
            payload,
        )
        .await
}
