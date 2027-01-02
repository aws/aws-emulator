// SPDX-License-Identifier: CC0-1.0

//! The whole control-plane journey of this service, audited and read back through CloudTrail's
//! `LookupEvents` on a front door that VERIFIES every request — the emulator a client is served
//! by.
//!
//! RULE: every control-plane call an account's API serves is a management event of the serving
//! service, recorded in the account's event history under the id the caller was answered with,
//! so a client holding a response finds that call's record by asking `LookupEvents` for the
//! serving service's `eventSource` alone — the served calls and the REFUSED ones alike, each
//! carrying its own `eventName`, the call's Region, its read/write class and, for a refusal, the
//! fault the caller was answered with. A call on the CONTENTS of one resource is a data event
//! instead, which event history never holds. A value the serving API withholds is withheld from
//! the record too.
//!
//! The suite beside this one (`audited_call_event_class`) drives the same classification through
//! the service's own store; what this one adds is the reader and the front door a client really
//! uses: both services mounted on ONE engine exactly as `core/router/src/lib.rs` mounts them,
//! every request SIGNED with the credentials the emulator publishes and verified by the same
//! front door that verifies a client's, and the records read back by PAGING `LookupEvents` for
//! `EventSource` — not by reading the log the recorder wrote to.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_novaact_amazonnovaagentsdataplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for, and the Region its records are looked up in.
const REGION: &str = "us-east-1";

/// The signing name of the service under audit.
const SIGNING_NAME: &str = "nova-act";

/// The `eventSource` CloudTrail stamps on a management event of this service.
const EVENT_SOURCE: &str =
    service_com_amazonaws_novaact_amazonnovaagentsdataplane::service::management_events::EVENT_SOURCE;

/// The definition the journey below builds its chain under.
const DEFINITION: &str = "audited-journey";

/// The description the create carries: a value the serving API withholds from its records
/// (`WorkflowDescription` is `@sensitive`), so no record may repeat it.
const WITHHELD_DESCRIPTION: &str = "a sentence no audit record may repeat";

/// How long the journey waits for a transition the clock owes (the definition's removal, which
/// `DeleteWorkflowDefinition` makes due): generous, because what is asserted is that the removal
/// happens at all, never how fast the host runs.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How often the journey looks again for that transition.
const LOOK_INTERVAL: Duration = Duration::from_millis(20);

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

/// Nova Act and CloudTrail on one shared engine, behind a front door that verifies every
/// request's signature, with the key pair that front door accepts.
struct Emulator {
    router: MultiServiceRouter,
    key_id: String,
    secret: String,
}

impl Emulator {
    /// Mount both services on one engine, exactly as the router mounts them.
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The front door a client is served by: every request's signature is re-computed and
        // checked, so a call this suite drives is one the emulator really admits.
        router.set_request_authentication(true);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_cloudtrail_cloudtrail_20131101::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        let published =
            ::emulator_server::request_authentication::SigV4Authenticator::minted_credentials()
                .expect("an authenticating emulator publishes its key pair");
        Self {
            router,
            key_id: published.access_key_id.clone(),
            secret: published.secret_access_key.clone(),
        }
    }

    /// Dispatch one SIGNED request for `signing_name` in [`REGION`], reaching the emulator at
    /// `host`.
    async fn at_host(
        &self,
        host: &str,
        signing_name: &str,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> Answer {
        let mut builder = ::http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", host);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let mut request = builder.body(body).expect("a well-formed request");
        ::service_common::in_process_sigv4::sign_in_process_request_as(
            &mut request,
            signing_name,
            REGION,
            &self.key_id,
            &self.secret,
        )
        .await
        .expect("the request signs");
        let (parts, body) = request.into_parts();
        let response = self
            .router
            .dispatch(::http::Request::from_parts(parts, Bytes::from(body)))
            .await;
        let request_id = response
            .headers()
            .get("x-amzn-requestid")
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

    /// Dispatch one signed request at this API's own regional endpoint host.
    async fn dispatch(
        &self,
        signing_name: &str,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> Answer {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        self.at_host(&host, signing_name, method, path, headers, body)
            .await
    }

    /// One `restJson1` call to the service under audit.
    async fn nova_act(&self, method: &str, path: &str, body: Option<&Value>) -> Answer {
        let payload = body.map_or_else(Vec::new, |value| value.to_string().into_bytes());
        self.dispatch(
            SIGNING_NAME,
            method,
            path,
            &[("content-type", "application/json")],
            payload,
        )
        .await
    }

    /// One `cloudtrail:LookupEvents` page, filtered on one attribute and continued from `token`.
    async fn lookup_page(&self, key: &str, value: &str, token: Option<&str>) -> Value {
        let mut input = json!({
            "LookupAttributes": [{ "AttributeKey": key, "AttributeValue": value }],
            "MaxResults": 50,
        });
        if let Some(token) = token {
            input["NextToken"] = json!(token);
        }
        let answered = self
            .dispatch(
                "cloudtrail",
                "POST",
                "/",
                &[
                    ("content-type", "application/x-amz-json-1.1"),
                    ("x-amz-target", "CloudTrail_20131101.LookupEvents"),
                ],
                input.to_string().into_bytes(),
            )
            .await;
        assert_eq!(
            answered.status,
            200,
            "LookupEvents({key}={value}) must be served, got {} with {:?}",
            answered.status,
            answered.text()
        );
        answered.json()
    }

    /// Every record `LookupEvents` reports for one attribute, PAGED to the end as a client's own
    /// paginator pages it, each as its parsed `CloudTrailEvent` document.
    async fn lookup(&self, key: &str, value: &str) -> Vec<Value> {
        let mut records = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let page = self.lookup_page(key, value, token.as_deref()).await;
            let events = page["Events"]
                .as_array()
                .unwrap_or_else(|| panic!("a lookup reports an Events list, got {page}"))
                .clone();
            for event in events {
                let raw = event["CloudTrailEvent"]
                    .as_str()
                    .unwrap_or_else(|| panic!("an event carries its CloudTrailEvent: {event}"));
                records.push(
                    serde_json::from_str(raw)
                        .unwrap_or_else(|error| panic!("CloudTrailEvent is JSON ({error}): {raw}")),
                );
            }
            match page["NextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        records
    }
}

/// One management call of the journey: the case, the operation it named, the id it was answered
/// under, and whether the operation only REPORTED state.
struct ManagementCall {
    case: &'static str,
    operation: &'static str,
    request_id: String,
    read_only: bool,
    /// The fault shape the caller was answered with, for a call the handler refused.
    error_code: Option<&'static str>,
}

/// The record of `request_id`, out of the records a lookup reported.
fn record_naming<'r>(records: &'r [Value], request_id: &str) -> Option<&'r Value> {
    records
        .iter()
        .find(|record| record.get("requestID") == Some(&json!(request_id)))
}

/// RULE: every control-plane call this service serves — answered and refused alike — is reported
/// by `LookupEvents` for this service's `eventSource` alone, under the id the caller was answered
/// with, as a `Management` record carrying the operation's own name, the Region the call was
/// signed for and its read/write class; a call on the contents of one workflow run is a data
/// event and is reported not at all.
///
/// The rows span the journey a client drives end to end — the definition's create, read,
/// enumeration and delete, the run's create, read, enumeration and delete, the session and act
/// enumerations, and the read the handler refused once the definition was gone — so the rule is
/// asserted over every management operation the journey reaches rather than over the one call it
/// was noticed on.
#[tokio::test]
async fn every_management_call_of_the_journey_is_reported_by_a_lookup_of_this_event_source() {
    let emulator = Emulator::new();
    let mut journey: Vec<ManagementCall> = Vec::new();
    let mut management = |case: &'static str,
                          operation: &'static str,
                          answered: &Answer,
                          read_only: bool,
                          error_code: Option<&'static str>| {
        assert!(
            !answered.request_id.is_empty(),
            "case {case:?}: every response names the request it answered"
        );
        journey.push(ManagementCall {
            case,
            operation,
            request_id: answered.request_id.clone(),
            read_only,
            error_code,
        });
    };

    let created = emulator
        .nova_act(
            "PUT",
            "/workflow-definitions",
            Some(&json!({ "name": DEFINITION, "description": WITHHELD_DESCRIPTION })),
        )
        .await;
    assert_eq!(
        created.status,
        201,
        "the definition's create must be served, got {} with {:?}",
        created.status,
        created.text()
    );
    management(
        "the definition's create",
        "CreateWorkflowDefinition",
        &created,
        false,
        None,
    );

    let read = emulator
        .nova_act("GET", &format!("/workflow-definitions/{DEFINITION}"), None)
        .await;
    assert_eq!(
        read.status,
        200,
        "the definition's read must be served, got {} with {:?}",
        read.status,
        read.text()
    );
    management(
        "the definition's read",
        "GetWorkflowDefinition",
        &read,
        true,
        None,
    );

    let listed = emulator
        .nova_act("POST", "/workflow-definitions", Some(&json!({})))
        .await;
    assert_eq!(
        listed.status,
        200,
        "the definition listing must be served, got {} with {:?}",
        listed.status,
        listed.text()
    );
    management(
        "the definition listing",
        "ListWorkflowDefinitions",
        &listed,
        true,
        None,
    );

    let run = emulator
        .nova_act(
            "PUT",
            &format!("/workflow-definitions/{DEFINITION}/workflow-runs"),
            Some(&json!({
                "modelId": "nova-act-v1.2",
                "clientInfo": { "compatibilityVersion": 1 },
            })),
        )
        .await;
    assert_eq!(
        run.status,
        201,
        "the run's create must be served, got {} with {:?}",
        run.status,
        run.text()
    );
    management("the run's create", "CreateWorkflowRun", &run, false, None);
    let run_id = run.json()["workflowRunId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create answers a workflowRunId, got {}", run.text()))
        .to_string();

    let run_read = emulator
        .nova_act(
            "GET",
            &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}"),
            None,
        )
        .await;
    assert_eq!(
        run_read.status,
        200,
        "the run's read must be served, got {} with {:?}",
        run_read.status,
        run_read.text()
    );
    management("the run's read", "GetWorkflowRun", &run_read, true, None);

    let run_listing = emulator
        .nova_act(
            "POST",
            &format!("/workflow-definitions/{DEFINITION}/workflow-runs"),
            Some(&json!({})),
        )
        .await;
    assert_eq!(
        run_listing.status,
        200,
        "the run listing must be served, got {} with {:?}",
        run_listing.status,
        run_listing.text()
    );
    management(
        "the run listing",
        "ListWorkflowRuns",
        &run_listing,
        true,
        None,
    );

    // The one DATA-plane call of the journey: a session opened inside that run, which event
    // history never holds.
    let session = emulator
        .nova_act(
            "PUT",
            &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}/sessions"),
            Some(&json!({})),
        )
        .await;
    assert_eq!(
        session.status,
        201,
        "the session's create must be served, got {} with {:?}",
        session.status,
        session.text()
    );
    assert!(
        !session.request_id.is_empty(),
        "every response names the request it answered"
    );
    let session_id = session.json()["sessionId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create answers a sessionId, got {}", session.text()))
        .to_string();

    let session_listing = emulator
        .nova_act(
            "POST",
            &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}"),
            Some(&json!({})),
        )
        .await;
    assert_eq!(
        session_listing.status,
        200,
        "the session listing must be served, got {} with {:?}",
        session_listing.status,
        session_listing.text()
    );
    management(
        "the run's session listing",
        "ListSessions",
        &session_listing,
        true,
        None,
    );

    let act_listing = emulator
        .nova_act(
            "POST",
            &format!(
                "/workflow-definitions/{DEFINITION}/acts\
                 ?workflowRunId={run_id}&sessionId={session_id}"
            ),
            Some(&json!({})),
        )
        .await;
    assert_eq!(
        act_listing.status,
        200,
        "the act listing must be served, got {} with {:?}",
        act_listing.status,
        act_listing.text()
    );
    management(
        "the session's act listing",
        "ListActs",
        &act_listing,
        true,
        None,
    );

    let run_delete = emulator
        .nova_act(
            "DELETE",
            &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}"),
            None,
        )
        .await;
    assert_eq!(
        run_delete.status,
        202,
        "the run's delete must be served, got {} with {:?}",
        run_delete.status,
        run_delete.text()
    );
    management(
        "the run's delete",
        "DeleteWorkflowRun",
        &run_delete,
        false,
        None,
    );

    let delete = emulator
        .nova_act("DELETE", &format!("/workflow-definitions/{DEFINITION}"), None)
        .await;
    assert_eq!(
        delete.status,
        202,
        "the definition's delete must be served, got {} with {:?}",
        delete.status,
        delete.text()
    );
    management(
        "the definition's delete",
        "DeleteWorkflowDefinition",
        &delete,
        false,
        None,
    );

    // The removal that delete made due, waited for by LOOKING AGAIN rather than by sleeping a
    // span: the read is refused once the definition is gone, and that refusal is itself a
    // management call of the account.
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    let refused = loop {
        let answered = emulator
            .nova_act("GET", &format!("/workflow-definitions/{DEFINITION}"), None)
            .await;
        if answered.status == 404 {
            break answered;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case \"the refused read\": the delete's removal must come due inside \
             {SETTLE_DEADLINE:?}, got {} with {:?}",
            answered.status,
            answered.text()
        );
        ::tokio::time::sleep(LOOK_INTERVAL).await;
    };
    assert_eq!(
        refused.json()["message"],
        json!("Workflow definition not found"),
        "case \"the refused read\": expected the refusal this service words for a definition it \
         does not hold, got {:?}",
        refused.text()
    );
    management(
        "the refused read",
        "GetWorkflowDefinition",
        &refused,
        true,
        Some("ResourceNotFoundException"),
    );

    // What a client holding those responses finds: the records of this service's calls, asked
    // for by its event source alone.
    let records = emulator.lookup("EventSource", EVENT_SOURCE).await;
    for call in &journey {
        let case = call.case;
        let Some(record) = record_naming(&records, &call.request_id) else {
            panic!(
                "case {case:?}: expected event history to hold the record of request {:?} \
                 ({}), got {} record(s) of {EVENT_SOURCE}: {records:?}",
                call.request_id,
                call.operation,
                records.len()
            );
        };
        assert_eq!(
            (
                record.get("eventName"),
                record.get("eventSource"),
                record.get("eventCategory"),
                record.get("managementEvent"),
                record.get("awsRegion"),
                record.get("readOnly"),
                record.get("errorCode"),
            ),
            (
                Some(&json!(call.operation)),
                Some(&json!(EVENT_SOURCE)),
                Some(&json!("Management")),
                Some(&json!(true)),
                Some(&json!(REGION)),
                Some(&json!(call.read_only)),
                call.error_code.map(|code| json!(code)).as_ref(),
            ),
            "case {case:?}: expected the served call's own record, got {record}"
        );
    }

    // The refusal's own record carries the sentence the caller was answered with and names the
    // definition the request addressed.
    let refusal = record_naming(&records, &refused.request_id)
        .expect("the refused read's record was found above");
    assert_eq!(
        (
            refusal.get("errorMessage"),
            refusal.pointer("/requestParameters/workflowDefinitionName"),
        ),
        (
            Some(&json!("Workflow definition not found")),
            Some(&json!(DEFINITION)),
        ),
        "case \"the refused read\": expected the refusal a reader tells from \"nobody tried\", \
         got {refusal}"
    );

    // The create's record names the definition and withholds the value the serving API
    // withholds — carrying no key at all for it, which is this service's own withholding.
    let create_record = record_naming(&records, &created.request_id)
        .expect("the definition create's record was found above");
    assert_eq!(
        (
            create_record.pointer("/requestParameters/name"),
            create_record.pointer("/requestParameters/description"),
        ),
        (Some(&json!(DEFINITION)), None),
        "case \"the definition's create\": expected the record to name the definition and to \
         carry no key for the withheld member, got {create_record}"
    );
    assert!(
        !create_record.to_string().contains(WITHHELD_DESCRIPTION),
        "case \"the definition's create\": a record must not carry a withheld value, got \
         {create_record}"
    );

    // And the data event: a lookup of this service's records reports no record of it at all.
    assert!(
        record_naming(&records, &session.request_id).is_none(),
        "case \"the session's create\": a data event never reaches event history, got {:?}",
        record_naming(&records, &session.request_id)
    );
}

/// One row of the client-spelling table: the case, the host the request is addressed to, its
/// method and path, the headers it carries, the status it is served with, and the operation its
/// record names.
struct Spelling {
    case: &'static str,
    host: String,
    method: &'static str,
    path: String,
    headers: Vec<(&'static str, &'static str)>,
    status: u16,
    operation: &'static str,
}

/// RULE: the recording is a property of SERVING the call, not of how the client spelled the
/// request — so a call made the way an SDK's own serializer makes it is served and recorded
/// exactly as one made at this API's regional host with a body on every method is.
///
/// The rows differ along what a real client varies and what the record is read by: the host the
/// request was addressed to (this API's regional endpoint, and the loopback endpoint a client
/// configured with an endpoint URL reaches), whether the request carries a body at all (a `POST`
/// of an operation whose members are all bound to the URI carries none), and whether it carries
/// a content type (a `GET` or a `DELETE` with no body carries none).
#[tokio::test]
async fn a_call_spelled_the_way_a_client_sends_it_is_recorded_too() {
    let emulator = Emulator::new();
    let definition = "client-spelled";
    let created = emulator
        .nova_act(
            "PUT",
            "/workflow-definitions",
            Some(&json!({ "name": definition })),
        )
        .await;
    assert_eq!(
        created.status,
        201,
        "the definition's create must be served, got {} with {:?}",
        created.status,
        created.text()
    );
    let loopback = "127.0.0.1:9297";

    // The rows a real client's serializer produces, each as the call it sends.
    let rows: Vec<Spelling> = vec![
        Spelling {
            case: "an enumeration with no body and no content type",
            host: format!("{SIGNING_NAME}.{REGION}.amazonaws.com"),
            method: "POST",
            path: "/workflow-definitions".to_string(),
            headers: Vec::new(),
            status: 200,
            operation: "ListWorkflowDefinitions",
        },
        Spelling {
            case: "a read with no body and no content type",
            host: format!("{SIGNING_NAME}.{REGION}.amazonaws.com"),
            method: "GET",
            path: format!("/workflow-definitions/{definition}"),
            headers: Vec::new(),
            status: 200,
            operation: "GetWorkflowDefinition",
        },
        Spelling {
            case: "a read at the loopback endpoint a client is configured with",
            host: loopback.to_string(),
            method: "GET",
            path: format!("/workflow-definitions/{definition}"),
            headers: vec![("content-type", "application/json")],
            status: 200,
            operation: "GetWorkflowDefinition",
        },
        Spelling {
            case: "an enumeration at that loopback endpoint, with no body",
            host: loopback.to_string(),
            method: "POST",
            path: "/workflow-definitions".to_string(),
            headers: Vec::new(),
            status: 200,
            operation: "ListWorkflowDefinitions",
        },
        Spelling {
            case: "a delete with no body and no content type",
            host: format!("{SIGNING_NAME}.{REGION}.amazonaws.com"),
            method: "DELETE",
            path: format!("/workflow-definitions/{definition}"),
            headers: Vec::new(),
            status: 202,
            operation: "DeleteWorkflowDefinition",
        },
    ];

    let mut answered_as: Vec<(&str, &str, String)> = Vec::new();
    for row in rows {
        let case = row.case;
        let status = row.status;
        let answer = emulator
            .at_host(
                &row.host,
                SIGNING_NAME,
                row.method,
                &row.path,
                &row.headers,
                Vec::new(),
            )
            .await;
        assert_eq!(
            answer.status,
            status,
            "case {case:?}: expected HTTP {status}, got {} with {:?}",
            answer.status,
            answer.text()
        );
        assert!(
            !answer.request_id.is_empty(),
            "case {case:?}: every response names the request it answered"
        );
        answered_as.push((case, row.operation, answer.request_id));
    }

    let records = emulator.lookup("EventSource", EVENT_SOURCE).await;
    for (case, operation, request_id) in &answered_as {
        let found = record_naming(&records, request_id);
        assert_eq!(
            found.and_then(|record| record.get("eventName")),
            Some(&json!(operation)),
            "case {case:?}: expected event history to hold the record of request \
             {request_id:?} under {operation}, got {found:?} of {} record(s)",
            records.len()
        );
    }
}
