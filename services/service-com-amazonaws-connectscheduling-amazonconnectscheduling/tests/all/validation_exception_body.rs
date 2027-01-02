// SPDX-License-Identifier: CC0-1.0

//! WHAT a refusal of a modelled input constraint says, driven end to end over the wire
//! (restJson1) through the same `MultiServiceRouter` the production router serves with.
//!
//! THE RULE UNDER TEST: a request that breaks a constraint the model declares on one of its
//! input members is refused with the modelled `ValidationException` (400), and that body
//! carries all three of the members the model declares for it — the required `Message`, the
//! `Reason` a client is documented to branch on (`FIELD_VALIDATION_FAILED`, since a modelled
//! constraint is a rule about an input field) and a `FieldList` with one entry per failing
//! member, each naming the field by the dotted path the model spells it at and stating the
//! ONE rule that member broke. The sentence is built from the member's OWN constraint as the
//! model declares it — the bound, the expression, or the value set — never from the value the
//! request carried, and the top-level `Message` is what the single failing field states.
//!
//! The rows span what the rule generalises over: the constraint class (a required member
//! absent, a value outside its declared pattern, a value outside an enumerated type's set, a
//! value under a declared minimum length, a value over a declared maximum length), where the
//! member travels (a URI label and a body member), how deep it sits (a top-level member and a
//! member of the nested `Duration` a balance carries, whose field path is dotted) and which
//! operation carries it (all six this service publishes). Every constraint cited here is the
//! member's own, read from
//! `smithy_query(query="operation",operation="CreateTimeOff,GetTimeOff,ApproveTimeOff,\
//! RejectTimeOff,CancelTimeOff,PutTimeOffBalance")` and
//! `smithy_query(query="shape",shape="Duration,Description,ClientToken")`.
//!
//! A well-formed request is the control: it reaches the operation, which answers its own
//! modelled error rather than a refusal of the input.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state as connect_state;
use smithy_server_runtime::MultiServiceRouter;

/// The region every row signs for, and the one the registered instance lives in.
const REGION: &str = "us-east-1";

/// The instance every row addresses, which the account holds — so a refusal below is about
/// the request's own values and not about the caller's access to the instance.
const INSTANCE: &str = "33333333-4444-5555-6666-777777777777";

const USER: &str = "user-7";
const ACTIVITY: &str = "vacation";

/// A `TimeOffId` of the modelled form (`^[a-z0-9-]+$`, length 1..64) that no create minted.
const SOME_TIME_OFF_ID: &str = "to-0000000000000001";

/// The status and the shape name a restJson1 client resolves a refusal of the input from
/// (`ValidationException`, `@error("client")` at `@httpError(400)`).
const INVALID: (u16, &str) = (400, "ValidationException");

/// The value of `ValidationExceptionReason` a refusal of a modelled constraint carries.
const REASON: &str = "FIELD_VALIDATION_FAILED";

/// The emulator under test: one shared engine, mounted in the router the production boot path
/// assembles.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_connectscheduling_amazonconnectscheduling::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        let emulator = Self { router, engine };
        assert!(
            connect_state::register_instance(&*emulator.engine, REGION, INSTANCE),
            "Amazon Connect's registry took no record of instance {INSTANCE:?}"
        );
        emulator
    }

    /// Call `path` with `method` and an optional JSON body, and answer the status, the
    /// `x-amzn-errortype` header and the parsed body.
    async fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> (u16, Option<String>, Value) {
        let payload = body.map(Value::to_string).unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://connect.{REGION}.amazonaws.com{path}"))
            .header("host", format!("connect.{REGION}.amazonaws.com"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/connect/\
                     aws4_request, SignedHeaders=host;x-amz-date, Signature=deadbeef"
                ),
            )
            .body(bytes::Bytes::from(payload))
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let errortype = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let raw = response.into_body();
        let parsed = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or_else(|error| {
                panic!(
                    "{method} {path}: response body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&raw)
                )
            })
        };
        (status, errortype, parsed)
    }
}

/// The path of a time off request's own route, optionally with an action appended.
fn time_off_path(time_off_id: &str, action: Option<&str>) -> String {
    let base = format!("/scheduling/instances/{INSTANCE}/users/{USER}/timeoffs/{time_off_id}");
    match action {
        Some(action) => format!("{base}/{action}"),
        None => base,
    }
}

/// The path `CreateTimeOff` is addressed at.
fn create_path() -> String {
    format!("/scheduling/instances/{INSTANCE}/users/{USER}/timeoffs")
}

/// The path a balance write is addressed at.
fn balance_path() -> String {
    format!("/scheduling/instances/{INSTANCE}/users/{USER}/timeoff-balances/{ACTIVITY}")
}

/// A well-formed `CreateTimeOff` body, which the create rows vary one member of.
fn create_body() -> Value {
    json!({
        "ShiftActivityId": ACTIVITY,
        "StartAt": 1_900_000_000,
        "EndAt": 1_900_028_800,
        "ApprovalType": "AWAIT_APPROVAL",
    })
}

/// The same body with one member replaced, or — for `Value::Null` — removed.
fn create_body_with(member: &str, value: Value) -> Value {
    let mut body = create_body();
    let fields = body.as_object_mut().expect("the create body is an object");
    match value {
        Value::Null => fields.remove(member),
        carried => fields.insert(member.to_string(), carried),
    };
    body
}

/// One row: the case, the request, the field a refusal must name and the sentence it must
/// state for that field.
struct Row {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    field: &'static str,
    sentence: String,
}

/// Every constraint class, on every operation that can carry it.
fn rows() -> Vec<Row> {
    // A `TimeOffId` of the modelled alphabet that is one character past the declared maximum
    // (@length max 64), so the only rule it breaks is that bound.
    let over_long_id = "t".repeat(65);
    // A `Description` one character past its declared maximum (@length max 500).
    let over_long_description = "d".repeat(501);
    // A `ClientToken` one character past its declared maximum (@length max 500).
    let over_long_token = "k".repeat(501);
    vec![
        // A required member absent, in the body and nested inside the body's structure.
        Row {
            case: "CreateTimeOff with its approval type absent",
            method: "POST",
            path: create_path(),
            body: Some(create_body_with("ApprovalType", Value::Null)),
            field: "ApprovalType",
            sentence: "ApprovalType is required.".to_string(),
        },
        Row {
            case: "CreateTimeOff with its activity absent",
            method: "POST",
            path: create_path(),
            body: Some(create_body_with("ShiftActivityId", Value::Null)),
            field: "ShiftActivityId",
            sentence: "ShiftActivityId is required.".to_string(),
        },
        Row {
            case: "PutTimeOffBalance with the balance absent",
            method: "PUT",
            path: balance_path(),
            body: Some(json!({})),
            field: "Balance",
            sentence: "Balance is required.".to_string(),
        },
        Row {
            case: "PutTimeOffBalance with the balance's unit absent",
            method: "PUT",
            path: balance_path(),
            body: Some(json!({ "Balance": { "Value": 480 } })),
            field: "Balance.Unit",
            sentence: "Balance.Unit is required.".to_string(),
        },
        // A value outside an enumerated type's set, at the top level and nested.
        Row {
            case: "CreateTimeOff with an approval type outside its set",
            method: "POST",
            path: create_path(),
            body: Some(create_body_with("ApprovalType", json!("WHENEVER"))),
            field: "ApprovalType",
            sentence: "ApprovalType must satisfy enum value set: [AUTOMATIC, AWAIT_APPROVAL]."
                .to_string(),
        },
        Row {
            case: "CreateTimeOff with a rule failure action outside its set",
            method: "POST",
            path: create_path(),
            body: Some(create_body_with("RuleFailureAction", json!("IGNORE"))),
            field: "RuleFailureAction",
            sentence: "RuleFailureAction must satisfy enum value set: [OVERRIDE, REJECT]."
                .to_string(),
        },
        Row {
            case: "ApproveTimeOff with a rule failure action outside its set",
            method: "POST",
            path: time_off_path(SOME_TIME_OFF_ID, Some("approve")),
            body: Some(json!({ "RuleFailureAction": "IGNORE" })),
            field: "RuleFailureAction",
            sentence: "RuleFailureAction must satisfy enum value set: [OVERRIDE, REJECT]."
                .to_string(),
        },
        Row {
            case: "PutTimeOffBalance with a unit outside its set",
            method: "PUT",
            path: balance_path(),
            body: Some(json!({ "Balance": { "Value": 480, "Unit": "FORTNIGHTS" } })),
            field: "Balance.Unit",
            sentence: "Balance.Unit must satisfy enum value set: [HOURS, DAYS, MINUTES]."
                .to_string(),
        },
        // A value outside a declared pattern, which for this model is always a URI label.
        Row {
            case: "GetTimeOff with an identifier outside its expression",
            method: "GET",
            path: time_off_path("Upper_Case_Id", None),
            body: None,
            field: "TimeOffId",
            sentence: "TimeOffId must satisfy regular expression pattern: [a-z0-9-]+."
                .to_string(),
        },
        Row {
            case: "CancelTimeOff with an identifier outside its expression",
            method: "POST",
            path: time_off_path("Upper_Case_Id", Some("cancel")),
            body: Some(json!({})),
            field: "TimeOffId",
            sentence: "TimeOffId must satisfy regular expression pattern: [a-z0-9-]+."
                .to_string(),
        },
        // A value under a declared minimum length.
        Row {
            case: "RejectTimeOff with an empty description",
            method: "POST",
            path: time_off_path(SOME_TIME_OFF_ID, Some("reject")),
            body: Some(json!({ "Description": "" })),
            field: "Description",
            sentence: "Description must have length greater than or equal to 1.".to_string(),
        },
        Row {
            case: "ApproveTimeOff with an empty description",
            method: "POST",
            path: time_off_path(SOME_TIME_OFF_ID, Some("approve")),
            body: Some(json!({ "Description": "" })),
            field: "Description",
            sentence: "Description must have length greater than or equal to 1.".to_string(),
        },
        Row {
            case: "CreateTimeOff with an empty client token",
            method: "POST",
            path: create_path(),
            body: Some(create_body_with("ClientToken", json!(""))),
            field: "ClientToken",
            sentence: "ClientToken must have length greater than or equal to 1.".to_string(),
        },
        // A value over a declared maximum length, in a label and in the body.
        Row {
            case: "CancelTimeOff with an identifier past its maximum length",
            method: "POST",
            path: time_off_path(&over_long_id, Some("cancel")),
            body: Some(json!({})),
            field: "TimeOffId",
            sentence: "TimeOffId must have length less than or equal to 64.".to_string(),
        },
        Row {
            case: "GetTimeOff with an identifier past its maximum length",
            method: "GET",
            path: time_off_path(&over_long_id, None),
            body: None,
            field: "TimeOffId",
            sentence: "TimeOffId must have length less than or equal to 64.".to_string(),
        },
        Row {
            case: "RejectTimeOff with a description past its maximum length",
            method: "POST",
            path: time_off_path(SOME_TIME_OFF_ID, Some("reject")),
            body: Some(json!({ "Description": over_long_description })),
            field: "Description",
            sentence: "Description must have length less than or equal to 500.".to_string(),
        },
        Row {
            case: "CreateTimeOff with a client token past its maximum length",
            method: "POST",
            path: create_path(),
            body: Some(create_body_with("ClientToken", json!(over_long_token))),
            field: "ClientToken",
            sentence: "ClientToken must have length less than or equal to 500.".to_string(),
        },
    ]
}

/// RULE: every refusal of a modelled input constraint answers 400 `ValidationException`
/// carrying `Message`, `Reason` and a `FieldList` naming the failing field by its dotted model
/// path and stating the rule that field's own constraint declares — whichever constraint
/// class, whichever operation, and whether the member travels in the URI or in the body.
#[tokio::test]
async fn every_constraint_refusal_states_the_field_and_its_rule() {
    let emulator = Emulator::new();

    for Row {
        case,
        method,
        path,
        body,
        field,
        sentence,
    } in rows()
    {
        let (status, errortype, answered) = emulator.call(method, &path, body.as_ref()).await;
        assert_eq!(
            (status, errortype.as_deref()),
            (INVALID.0, Some(INVALID.1)),
            "case {case:?}: expected {INVALID:?}, got {status} {errortype:?} with {answered}"
        );
        assert_eq!(
            answered.get("Reason").and_then(Value::as_str),
            Some(REASON),
            "case {case:?}: expected the reason a client branches on, got {answered}"
        );
        let fields = answered
            .get("FieldList")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected a FieldList, got {answered}"));
        assert_eq!(
            fields.len(),
            1,
            "case {case:?}: expected the one failing field, got {answered}"
        );
        assert_eq!(
            (
                fields[0].get("Name").and_then(Value::as_str),
                fields[0].get("Message").and_then(Value::as_str),
                answered.get("Message").and_then(Value::as_str),
            ),
            (Some(field), Some(sentence.as_str()), Some(sentence.as_str())),
            "case {case:?}: expected the field {field:?} to state {sentence:?} and the body's \
             Message to say the same, got {answered}"
        );
    }
}

/// RULE: a request whose members satisfy every constraint the model declares is NOT refused as
/// invalid — it reaches the operation, which answers from this service's own state.
#[tokio::test]
async fn a_request_the_model_admits_reaches_the_operation() {
    let emulator = Emulator::new();

    /// One row: a case name, the request, and the answer the operation itself gives.
    type Admitted = (
        &'static str,
        &'static str,
        String,
        Option<Value>,
        (u16, Option<&'static str>),
    );
    let admitted: [Admitted; 4] = [
        (
            "a create the model admits",
            "POST",
            create_path(),
            Some(create_body()),
            (200, None),
        ),
        (
            "a balance write the model admits",
            "PUT",
            balance_path(),
            Some(json!({ "Balance": { "Value": 480, "Unit": "MINUTES" } })),
            (200, None),
        ),
        (
            "a read of a request that was never created",
            "GET",
            time_off_path(SOME_TIME_OFF_ID, None),
            None,
            (404, Some("ResourceNotFoundException")),
        ),
        (
            "an approval of a request that was never created",
            "POST",
            time_off_path(SOME_TIME_OFF_ID, Some("approve")),
            Some(json!({ "RuleFailureAction": "OVERRIDE" })),
            (404, Some("ResourceNotFoundException")),
        ),
    ];

    for (case, method, path, body, expected) in &admitted {
        let (status, errortype, answered) = emulator.call(method, path, body.as_ref()).await;
        assert_eq!(
            (status, errortype.as_deref()),
            *expected,
            "case {case:?}: expected {expected:?}, got {status} {errortype:?} with {answered}"
        );
    }
}
