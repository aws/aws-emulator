// SPDX-License-Identifier: CC0-1.0

//! What this service RECORDS of the calls it serves: the management events CloudTrail's
//! `LookupEvents` reports for DataBrew.
//!
//! RULE: a service records every control-plane call it serves as a management event of its
//! own event source, whatever that call answered — a call it served and a call its handler
//! refused are both events of the account, each carrying the operation's own `readOnly`, the
//! members the request carried as `requestParameters` under the names this API's own JSON
//! document gives them, the document a mutating call answered as `responseElements`, the
//! error code and message the caller was answered with, and the `requestID` that very
//! response named.
//!
//! The rows span what the rule generalises over: which operation was called (a dataset
//! create, a profile-job create, a read of one job, a listing that names no resource, a
//! project update, a delete), the two outcomes a served call can have, and the operation's
//! own read/write kind.
//!
//! Every call goes over the wire the way a client's does, and the records are read back out of
//! the SHARED log in the engine the service is mounted on: the one store CloudTrail's
//! `LookupEvents` reports.

use serde_json::{json, Value};
use service_common::management_events::{ManagementEvent, ManagementEventLog};

use crate::databrew_harness::{label, Emulator, Reply};

/// The `eventSource` CloudTrail stamps on a management event of this service, spelled here
/// independently of the crate under test (the model's own
/// `awsService.cloudTrailEventSource`).
const EVENT_SOURCE: &str = "databrew.amazonaws.com";

/// The `eventCategory` of a management event, spelled here independently of the crate under
/// test.
const EVENT_CATEGORY: &str = "Management";

/// The Region the harness signs every request for, which is the Region each record belongs to.
const SIGNED_REGION: &str = "us-east-1";

/// The literal a record carries in place of a value the serving API withholds, spelled here
/// independently of the crate under test.
const REDACTED: &str = "HIDDEN_DUE_TO_SECURITY_REASONS";

/// The `RoleArn` a job create carries.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/brew";

/// Every record the shared log holds, newest last.
fn recorded(emulator: &Emulator) -> Vec<ManagementEvent> {
    let log = emulator.engine().state::<ManagementEventLog>();
    let guard = log.lock();
    guard.iter().cloned().collect()
}

/// The ONE record naming request `request_id` — the join a client holding a response makes
/// into event history — as the document CloudTrail reports in an event's `CloudTrailEvent`.
fn joined_by_request_id(case: &str, records: &[ManagementEvent], request_id: &str) -> Value {
    assert!(
        !request_id.is_empty(),
        "case {case:?}: the response named no request id, so no record can be joined to it"
    );
    let found: Vec<&ManagementEvent> = records
        .iter()
        .filter(|record| record.request_id == request_id)
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one record naming request {request_id:?}, got {}",
        found.len()
    );
    assert_eq!(
        found[0].event_category, EVENT_CATEGORY,
        "case {case:?}: expected a management event, got {:?}",
        found[0].event_category
    );
    found[0].to_cloudtrail_event_json()
}

/// One call under test and what its record must carry.
struct Audited {
    case: &'static str,
    /// The operation's modelled name, which is the `eventName` its calls are published under.
    operation: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    /// The HTTP status the caller must see.
    status: u16,
    /// The event's `readOnly`: the operation's own property, whatever the call answered.
    read_only: bool,
    /// The `errorCode` the record must carry, and `None` for a call that was served.
    error_code: Option<&'static str>,
    /// `(pointer, value)` pairs the record's `requestParameters` must hold.
    parameters: Vec<(&'static str, Value)>,
    /// `(pointer, value)` pairs the record's `responseElements` must hold; empty for a record
    /// that must carry no `responseElements` at all.
    response: Vec<(&'static str, Value)>,
}

/// A call that must be served, panicking with what it answered otherwise.
async fn ok(emulator: &Emulator, method: &str, uri: &str, body: Option<Value>) -> Reply {
    let answered = emulator.call(method, uri, body).await;
    assert_eq!(
        answered.status, 200,
        "the fixture {method} {uri} must be served, got {} {:?}",
        answered.status, answered.body
    );
    answered
}

/// RULE: every control-plane call this service serves — answered or refused — is recorded in
/// the account's event history as a management event of `databrew.amazonaws.com`, carrying the
/// operation's name and read/write kind, the Region the call was signed for, the members the
/// request carried, what a mutating call answered, and the refusal the caller was answered
/// with.
#[tokio::test]
async fn every_control_plane_call_is_recorded_as_a_management_event() {
    let emulator = Emulator::new();
    ok(
        &emulator,
        "POST",
        "/datasets",
        Some(json!({
            "Name": "audited-orders",
            "Format": "CSV",
            "Input": {"S3InputDefinition": {"Bucket": "brew-bucket", "Key": "input/rows.csv"}},
        })),
    )
    .await;
    ok(
        &emulator,
        "POST",
        "/profileJobs",
        Some(json!({
            "Name": "audited-read-back",
            "DatasetName": "audited-orders",
            "RoleArn": ROLE_ARN,
            "OutputLocation": {"Bucket": "brew-bucket", "Key": "profiles/"},
        })),
    )
    .await;

    let rows = vec![
        Audited {
            case: "a dataset create the handler serves",
            operation: "CreateDataset",
            method: "POST",
            uri: "/datasets".to_string(),
            body: Some(json!({
                "Name": "audited-rows",
                "Format": "CSV",
                "Input": {
                    "S3InputDefinition": {"Bucket": "brew-bucket", "Key": "input/more.csv"},
                },
            })),
            status: 200,
            read_only: false,
            error_code: None,
            parameters: vec![
                ("/Name", json!("audited-rows")),
                ("/Format", json!("CSV")),
                (
                    "/Input/S3InputDefinition/Bucket",
                    json!("brew-bucket"),
                ),
            ],
            response: vec![("/Name", json!("audited-rows"))],
        },
        Audited {
            case: "a profile-job create the handler serves",
            operation: "CreateProfileJob",
            method: "POST",
            uri: "/profileJobs".to_string(),
            body: Some(json!({
                "Name": "audited-profile",
                "DatasetName": "audited-orders",
                "RoleArn": ROLE_ARN,
                "OutputLocation": {"Bucket": "brew-bucket", "Key": "profiles/"},
            })),
            status: 200,
            read_only: false,
            error_code: None,
            parameters: vec![
                ("/Name", json!("audited-profile")),
                ("/DatasetName", json!("audited-orders")),
                ("/RoleArn", json!(ROLE_ARN)),
                ("/OutputLocation/Bucket", json!("brew-bucket")),
                ("/OutputLocation/Key", json!("profiles/")),
            ],
            response: vec![("/Name", json!("audited-profile"))],
        },
        Audited {
            case: "a profile-job create the handler refuses for a dataset nothing holds",
            operation: "CreateProfileJob",
            method: "POST",
            uri: "/profileJobs".to_string(),
            body: Some(json!({
                "Name": "audited-orphan",
                "DatasetName": "never-created",
                "RoleArn": ROLE_ARN,
                "OutputLocation": {"Bucket": "brew-bucket", "Key": "profiles/"},
            })),
            status: 404,
            read_only: false,
            error_code: Some("ResourceNotFoundException"),
            parameters: vec![
                ("/Name", json!("audited-orphan")),
                ("/DatasetName", json!("never-created")),
            ],
            response: vec![],
        },
        Audited {
            case: "a read of one job",
            operation: "DescribeJob",
            method: "GET",
            uri: format!("/jobs/{}", label("audited-read-back")),
            body: None,
            status: 200,
            read_only: true,
            error_code: None,
            parameters: vec![("/Name", json!("audited-read-back"))],
            response: vec![],
        },
        Audited {
            case: "a read the handler refuses for a job nothing holds",
            operation: "DescribeJob",
            method: "GET",
            uri: format!("/jobs/{}", label("never-created")),
            body: None,
            status: 404,
            read_only: true,
            error_code: Some("ResourceNotFoundException"),
            parameters: vec![("/Name", json!("never-created"))],
            response: vec![],
        },
        Audited {
            case: "a listing that names no resource",
            operation: "ListJobs",
            method: "GET",
            uri: "/jobs".to_string(),
            body: None,
            status: 200,
            read_only: true,
            error_code: None,
            parameters: vec![],
            response: vec![],
        },
        Audited {
            case: "a project update the handler refuses for a project nothing holds",
            operation: "UpdateProject",
            method: "PUT",
            uri: format!("/projects/{}", label("never-created")),
            body: Some(json!({"RoleArn": ROLE_ARN})),
            status: 404,
            read_only: false,
            error_code: Some("ResourceNotFoundException"),
            parameters: vec![
                ("/Name", json!("never-created")),
                ("/RoleArn", json!(ROLE_ARN)),
            ],
            response: vec![],
        },
        Audited {
            case: "a delete whose answer names the resource it removed",
            operation: "DeleteJob",
            method: "DELETE",
            uri: format!("/jobs/{}", label("audited-read-back")),
            body: None,
            status: 200,
            read_only: false,
            error_code: None,
            parameters: vec![("/Name", json!("audited-read-back"))],
            response: vec![("/Name", json!("audited-read-back"))],
        },
    ];

    for row in rows {
        let answered = emulator.call(row.method, &row.uri, row.body.clone()).await;
        assert_eq!(
            answered.status, row.status,
            "case {:?}: expected {} to answer {}, got {} with {:?}",
            row.case, row.operation, row.status, answered.status, answered.body
        );
        let record = joined_by_request_id(row.case, &recorded(&emulator), &answered.request_id);
        assert_eq!(
            (
                record.get("eventSource"),
                record.get("eventName"),
                record.get("awsRegion"),
                record.get("readOnly"),
            ),
            (
                Some(&json!(EVENT_SOURCE)),
                Some(&json!(row.operation)),
                Some(&json!(SIGNED_REGION)),
                Some(&json!(row.read_only)),
            ),
            "case {:?}: wrong event identity, got {record}",
            row.case
        );
        assert_eq!(
            record.get("errorCode").and_then(Value::as_str),
            row.error_code,
            "case {:?}: wrong recorded errorCode, got {record}",
            row.case
        );
        // The message a record carries is the one the CALLER was answered with.
        let answered_message = answered.error_message();
        let recorded_message = record
            .get("errorMessage")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            recorded_message, answered_message,
            "case {:?}: expected the caller's own message {answered_message:?}, got {record}",
            row.case
        );
        for (pointer, expected) in &row.parameters {
            assert_eq!(
                record.pointer(&format!("/requestParameters{pointer}")),
                Some(expected),
                "case {:?}: expected requestParameters{pointer} to be {expected}, got {record}",
                row.case
            );
        }
        if row.response.is_empty() {
            assert_eq!(
                record.get("responseElements"),
                Some(&Value::Null),
                "case {:?}: expected no responseElements, got {record}",
                row.case
            );
        } else {
            for (pointer, expected) in &row.response {
                assert_eq!(
                    record.pointer(&format!("/responseElements{pointer}")),
                    Some(expected),
                    "case {:?}: expected responseElements{pointer} to be {expected}, got \
                     {record}",
                    row.case
                );
            }
        }
    }
}

/// RULE: a record carries the redaction literal in place of a member this model marks
/// `@sensitive`, so the session id a project session hands out reaches no audit record.
///
/// The rows are the two calls that carry this model's one marked member: the start that
/// ANSWERS it, and the session action that SENDS it back.
#[tokio::test]
async fn the_sensitive_member_of_a_project_session_is_recorded_redacted() {
    let emulator = Emulator::new();
    let (dataset, recipe) = crate::databrew_harness::seed_dataset_and_recipe(&emulator, "audited")
        .await;
    let project = "audited-project";
    ok(
        &emulator,
        "POST",
        "/projects",
        Some(json!({
            "Name": project,
            "DatasetName": dataset,
            "RecipeName": recipe,
            "RoleArn": ROLE_ARN,
        })),
    )
    .await;

    let started = ok(
        &emulator,
        "PUT",
        &format!("/projects/{}/startProjectSession", label(project)),
        Some(json!({"AssumeControl": true})),
    )
    .await;
    let session_id = started.text("ClientSessionId");
    assert!(
        !session_id.is_empty(),
        "case \"a session start\": StartProjectSession must answer a ClientSessionId, got {:?}",
        started.body
    );
    let start_record = joined_by_request_id(
        "a session start",
        &recorded(&emulator),
        &started.request_id,
    );
    assert_eq!(
        start_record.pointer("/responseElements/ClientSessionId"),
        Some(&json!(REDACTED)),
        "case \"a session start\": the session id it answered must be withheld, got \
         {start_record}"
    );

    let acted = ok(
        &emulator,
        "PUT",
        &format!("/projects/{}/sendProjectSessionAction", label(project)),
        Some(json!({"ClientSessionId": session_id, "Preview": true})),
    )
    .await;
    let action_record =
        joined_by_request_id("a session action", &recorded(&emulator), &acted.request_id);
    assert_eq!(
        (
            action_record.pointer("/requestParameters/ClientSessionId"),
            action_record.pointer("/requestParameters/Preview"),
        ),
        (Some(&json!(REDACTED)), Some(&json!(true))),
        "case \"a session action\": the session id must be withheld and the rest of the \
         request recorded, got {action_record}"
    );
}
