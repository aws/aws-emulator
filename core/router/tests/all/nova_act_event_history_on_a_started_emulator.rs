// SPDX-License-Identifier: CC0-1.0

//! The Nova Act control-plane journey on the emulator a customer STARTS, with its records read
//! back through CloudTrail's `LookupEvents` over the same front door.
//!
//! RULE: every control-plane call an account's API serves is a management event of the serving
//! service, recorded in the account's event history under the id the caller was answered with, so
//! a client holding a response finds that call's record by asking `LookupEvents` for the serving
//! service's `eventSource` alone — the served calls and the refused ones alike. A call on the
//! CONTENTS of one resource is a data event, which event history never holds.
//!
//! This suite needs two services on ONE engine, which the owning crate's own test target mounts
//! (`services/service-com-amazonaws-novaact-amazonnovaagentsdataplane/tests/all/event_history_audit_journey.rs`
//! drives the same journey in process); what it adds is the STARTED binary reached over its HTTPS
//! front door at a loopback endpoint, which is how a client configured with an endpoint URL calls
//! it.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::started_emulator::Started;

/// The Region every call is signed for.
const REGION: &str = "us-east-1";

/// The signing name of the service under audit, which is also the routing key the front door
/// resolves its signed requests on.
const SIGNING_NAME: &str = "nova-act";

/// The `eventSource` CloudTrail stamps on a management event of that service.
const EVENT_SOURCE: &str = "nova-act.amazonaws.com";

/// The definition this journey builds its chain under.
const DEFINITION: &str = "started-audit-journey";

/// How long a transition the clock owes may take to come due. Generous: what is asserted is that
/// it happens at all, never how fast the host runs.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often this suite looks again for it.
const LOOK_INTERVAL: Duration = Duration::from_millis(50);

/// What one call answered: its status, the id it was answered under, and its body.
struct Answer {
    status: u16,
    request_id: String,
    body: Value,
    text: String,
}

/// One signed call on the started emulator's HTTPS front door, at the loopback endpoint a client
/// configured with an endpoint URL reaches it at.
fn call(
    started: &Started,
    signing_name: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&Value>,
) -> Answer {
    let host = format!("127.0.0.1:{}", started.port());
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let payload = body.map_or_else(Vec::new, |value| value.to_string().into_bytes());
    let request = builder.body(payload).expect("the test request is well formed");
    let request = started.signed(request, signing_name, REGION);
    let request: reqwest::blocking::Request = request
        .try_into()
        .expect("the request converts to a client request");
    let response = started
        .client()
        .execute(request)
        .unwrap_or_else(|error| panic!("expected an answer from {method} {path}, got {error}"));
    let status = response.status().as_u16();
    let request_id = response
        .headers()
        .get("x-amzn-requestid")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let text = response.text().unwrap_or_default();
    Answer {
        status,
        request_id,
        body: serde_json::from_str(&text).unwrap_or(Value::Null),
        text,
    }
}

/// One `restJson1` call to the service under audit.
fn nova_act(started: &Started, method: &str, path: &str, body: Option<&Value>) -> Answer {
    call(
        started,
        SIGNING_NAME,
        method,
        path,
        &[("content-type", "application/json")],
        body,
    )
}

/// Every record `LookupEvents` reports for one attribute, paged to the end.
fn lookup(started: &Started, key: &str, value: &str) -> Vec<Value> {
    let mut records = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut input = json!({
            "LookupAttributes": [{ "AttributeKey": key, "AttributeValue": value }],
            "MaxResults": 50,
        });
        if let Some(token) = &token {
            input["NextToken"] = json!(token);
        }
        let answered = call(
            started,
            "cloudtrail",
            "POST",
            "/",
            &[
                ("content-type", "application/x-amz-json-1.1"),
                ("x-amz-target", "CloudTrail_20131101.LookupEvents"),
            ],
            Some(&input),
        );
        assert_eq!(
            answered.status, 200,
            "LookupEvents({key}={value}) must be served, got {} with {:?}",
            answered.status, answered.text
        );
        for event in answered.body["Events"]
            .as_array()
            .unwrap_or_else(|| panic!("a lookup reports an Events list, got {}", answered.text))
        {
            let raw = event["CloudTrailEvent"]
                .as_str()
                .unwrap_or_else(|| panic!("an event carries its CloudTrailEvent: {event}"));
            records.push(serde_json::from_str(raw).unwrap_or(Value::Null));
        }
        match answered.body["NextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => return records,
        }
    }
}

/// RULE (on the started binary): every management call of the journey is reported by a lookup of
/// this service's `eventSource`, under the id the caller was answered with; the data-plane call is
/// reported not at all.
#[test]
fn every_management_call_is_reported_by_a_lookup_on_the_started_emulator() {
    let started = Started::start("nova-act-event-history");

    let mut wanted: Vec<(&str, String)> = Vec::new();
    let created = nova_act(
        &started,
        "PUT",
        "/workflow-definitions",
        Some(&json!({ "name": DEFINITION, "description": "a withheld sentence" })),
    );
    assert_eq!(
        created.status,
        201,
        "the definition's create must be served, got {} with {:?}; the emulator's log:\n{}",
        created.status,
        created.text,
        started.log()
    );
    wanted.push(("CreateWorkflowDefinition", created.request_id.clone()));

    let read = nova_act(
        &started,
        "GET",
        &format!("/workflow-definitions/{DEFINITION}"),
        None,
    );
    assert_eq!(
        read.status, 200,
        "the definition's read must be served, got {} with {:?}",
        read.status, read.text
    );
    wanted.push(("GetWorkflowDefinition", read.request_id.clone()));

    let listed = nova_act(&started, "POST", "/workflow-definitions", Some(&json!({})));
    assert_eq!(
        listed.status, 200,
        "the definition listing must be served, got {} with {:?}",
        listed.status, listed.text
    );
    wanted.push(("ListWorkflowDefinitions", listed.request_id.clone()));

    let run = nova_act(
        &started,
        "PUT",
        &format!("/workflow-definitions/{DEFINITION}/workflow-runs"),
        Some(&json!({
            "modelId": "nova-act-v1.2",
            "clientInfo": { "compatibilityVersion": 1 },
        })),
    );
    assert_eq!(
        run.status, 201,
        "the run's create must be served, got {} with {:?}",
        run.status, run.text
    );
    wanted.push(("CreateWorkflowRun", run.request_id.clone()));
    let run_id = run.body["workflowRunId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create answers a workflowRunId, got {}", run.text))
        .to_string();

    let run_read = nova_act(
        &started,
        "GET",
        &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}"),
        None,
    );
    assert_eq!(
        run_read.status, 200,
        "the run's read must be served, got {} with {:?}",
        run_read.status, run_read.text
    );
    wanted.push(("GetWorkflowRun", run_read.request_id.clone()));

    let run_listing = nova_act(
        &started,
        "POST",
        &format!("/workflow-definitions/{DEFINITION}/workflow-runs"),
        Some(&json!({})),
    );
    assert_eq!(
        run_listing.status, 200,
        "the run listing must be served, got {} with {:?}",
        run_listing.status, run_listing.text
    );
    wanted.push(("ListWorkflowRuns", run_listing.request_id.clone()));

    let session = nova_act(
        &started,
        "PUT",
        &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}/sessions"),
        Some(&json!({})),
    );
    assert_eq!(
        session.status, 201,
        "the session's create must be served, got {} with {:?}",
        session.status, session.text
    );
    let session_id = session.body["sessionId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create answers a sessionId, got {}", session.text))
        .to_string();

    let session_listing = nova_act(
        &started,
        "POST",
        &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}"),
        Some(&json!({})),
    );
    assert_eq!(
        session_listing.status, 200,
        "the session listing must be served, got {} with {:?}",
        session_listing.status, session_listing.text
    );
    wanted.push(("ListSessions", session_listing.request_id.clone()));

    let act_listing = nova_act(
        &started,
        "POST",
        &format!(
            "/workflow-definitions/{DEFINITION}/acts\
             ?workflowRunId={run_id}&sessionId={session_id}"
        ),
        Some(&json!({})),
    );
    assert_eq!(
        act_listing.status, 200,
        "the act listing must be served, got {} with {:?}",
        act_listing.status, act_listing.text
    );
    wanted.push(("ListActs", act_listing.request_id.clone()));

    let run_delete = nova_act(
        &started,
        "DELETE",
        &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}"),
        None,
    );
    assert_eq!(
        run_delete.status, 202,
        "the run's delete must be served, got {} with {:?}",
        run_delete.status, run_delete.text
    );
    wanted.push(("DeleteWorkflowRun", run_delete.request_id.clone()));

    let delete = nova_act(
        &started,
        "DELETE",
        &format!("/workflow-definitions/{DEFINITION}"),
        None,
    );
    assert_eq!(
        delete.status, 202,
        "the definition's delete must be served, got {} with {:?}",
        delete.status, delete.text
    );
    wanted.push(("DeleteWorkflowDefinition", delete.request_id.clone()));

    // The removal the delete made due, waited for by LOOKING AGAIN.
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    let refused = loop {
        let answered = nova_act(
            &started,
            "GET",
            &format!("/workflow-definitions/{DEFINITION}"),
            None,
        );
        if answered.status == 404 {
            break answered;
        }
        assert!(
            Instant::now() < giving_up_at,
            "the delete's removal must come due inside {SETTLE_DEADLINE:?}, got {} with {:?}",
            answered.status,
            answered.text
        );
        std::thread::sleep(LOOK_INTERVAL);
    };
    wanted.push(("GetWorkflowDefinition (refused)", refused.request_id.clone()));

    let records = lookup(&started, "EventSource", EVENT_SOURCE);
    let reported: Vec<String> = records
        .iter()
        .filter_map(|record| record["requestID"].as_str().map(str::to_string))
        .collect();
    let missing: Vec<&(&str, String)> = wanted
        .iter()
        .filter(|(_, request_id)| !reported.contains(request_id))
        .collect();
    assert!(
        missing.is_empty(),
        "expected event history to hold every management call of the journey; missing \
         {missing:?} of {wanted:?}; the lookup reported {} record(s): {records:?}; the \
         emulator's log:\n{}",
        records.len(),
        started.log()
    );
    assert!(
        !reported.contains(&session.request_id),
        "a data event never reaches event history, got {records:?}"
    );
}
