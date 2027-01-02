// SPDX-License-Identifier: CC0-1.0

//! What this service RECORDS of the calls it serves: the management events CloudTrail's
//! `LookupEvents` reports for ElastiCache, and which the account's CloudTrail republishes onto
//! the default event bus as `AWS API Call via CloudTrail`.
//!
//! RULE: every control-plane call an account's API serves is a management event of that
//! service's own event source — `elasticache.amazonaws.com` here — recorded in the account's
//! event history whether or not a trail exists, a call the service served and a call its handler
//! refused alike, each carrying the operation's modelled name, the Region the call was signed
//! for, the account it was served for, the operation's own `readOnly`, the parameters it was
//! dispatched with under CloudTrail's lower-first-letter spelling of the model, what a mutating
//! call answered — the RESULT, without the per-operation element this wire wraps it in — and,
//! for a refusal, the fault the caller was answered with, with every value that IS a credential
//! (a cache's AUTH token, a user's passwords) replaced by CloudTrail's mask. That record is the
//! `detail` of the event the fan-out publishes, so what a rule written over this service's
//! control plane receives is exactly what a lookup reports.
//!
//! The rows span what the rule generalises over: which operation was called, the two outcomes a
//! call can have, the two kinds of call — one that only REPORTS what the account holds and one
//! that CHANGES it — the four shapes an answer takes on this wire (a result element wrapping
//! the resource the call made, an answer carrying a list, an answer that IS the resource, and
//! one that declares no member at all), and both members of this API whose value a record
//! withholds, on a served call and on a refused one.
//!
//! Every call goes over the wire through the production dispatch path exactly as a client's
//! would, and the records are read back out of the SHARED log in the engine the service was
//! mounted on: the one store CloudTrail's `LookupEvents` reports and the one the fan-out is
//! built from. The channel those records travel to an EventBridge rule is pinned where it can
//! be — across the four services it runs through — in
//! `core/router/tests/all/cloudtrail_elasticache_api_call_events.rs`.

use serde_json::{json, Value};
use service_common::management_events::{ManagementEvent, ManagementEventLog};

use crate::harness::{params, Emulator, REGION};

/// The account every resource of this emulator belongs to, as a record's `recipientAccountId`
/// carries it.
const ACCOUNT: &str = "000000000000";

/// The `eventSource` CloudTrail stamps on a management event of this service, spelled here
/// independently of the crate under test.
const EVENT_SOURCE: &str = "elasticache.amazonaws.com";

/// The cache parameter group family the rows create their groups in: one of the families the
/// create's own member documents
/// (`smithy_query(query="doc",shape="CreateCacheParameterGroupMessage",
/// member="CacheParameterGroupFamily")`).
const FAMILY: &str = "redis7";

/// The literal a record carries in place of a value it withholds, spelled out here rather than
/// imported so a wrong constant in the implementation cannot make this suite pass. It is
/// CloudTrail's own.
const MASK: &str = "HIDDEN_DUE_TO_SECURITY_REASONS";

/// A password of the engine's role-based access control, drawn from the alphabet and length the
/// API documents for one ("at least 16 characters"), which a row sends so its record can be held
/// to withholding it.
const USER_PASSWORD: &str = "audited-user-password-0123";

/// A cache's own AUTH token, likewise within the documented alphabet and length.
const AUTH_TOKEN: &str = "audited-auth-token-0123456789";

/// Every record the shared log holds, oldest first.
fn recorded(emulator: &Emulator) -> Vec<ManagementEvent> {
    let log = emulator.engine().state::<ManagementEventLog>();
    let guard = log.lock();
    guard.iter().cloned().collect()
}

/// One call under test and what its record must carry.
struct Row {
    case: &'static str,
    /// The operation the call resolves, which is the record's `eventName`.
    operation: &'static str,
    /// The `awsQuery` form pairs the call carries beside `Action` and `Version`.
    parameters: Vec<(String, String)>,
    /// The HTTP status the caller must see.
    status: u16,
    /// The event's `readOnly`: the operation's own property, whatever the call answered.
    read_only: bool,
    /// The fault shape the caller was answered with, which is the record's `errorCode`; `None`
    /// for a call the service served.
    refused_as: Option<&'static str>,
    /// `(pointer, value)` pairs the record's `requestParameters` must hold.
    request_members: Vec<(&'static str, Value)>,
    /// `(pointer, value)` pairs its `responseElements` must hold; empty for a call whose record
    /// carries none — a read, a call that was refused, and a mutation whose output declares no
    /// member at all.
    response_members: Vec<(&'static str, Value)>,
    /// Whether the record must carry NO `responseElements` at all.
    answers_nothing: bool,
}

/// Drive one row, assert the caller's own answer, and hand back the record the call appended to
/// the account's log.
async fn served(emulator: &Emulator, row: &Row) -> Value {
    let before = recorded(emulator).len();
    let reply = emulator.call(row.operation, &row.parameters).await;
    assert_eq!(
        reply.status, row.status,
        "case {:?}: expected HTTP {}, got {} with {}",
        row.case, row.status, reply.status, reply.body
    );
    let after = recorded(emulator);
    let appended = after.len() - before;
    assert_eq!(
        appended, 1,
        "case {:?}: expected the served call to append exactly one management event, got \
         {appended} new record(s)",
        row.case
    );
    after
        .last()
        .expect("the log holds the record just appended")
        .to_cloudtrail_event_json()
}

/// Hold one record to everything the rule says it carries.
fn assert_recorded(row: &Row, record: &Value) {
    let case = row.case;
    for (member, expected) in [
        ("eventSource", json!(EVENT_SOURCE)),
        ("eventName", json!(row.operation)),
        ("awsRegion", json!(REGION)),
        ("recipientAccountId", json!(ACCOUNT)),
        ("readOnly", json!(row.read_only)),
        ("eventCategory", json!("Management")),
        ("eventType", json!("AwsApiCall")),
        ("managementEvent", json!(true)),
    ] {
        assert_eq!(
            record[member], expected,
            "case {case:?}: expected {member} {expected}, got {record}"
        );
    }
    assert!(
        record["eventID"].as_str().is_some_and(|id| !id.is_empty()),
        "case {case:?}: expected a non-empty eventID, got {record}"
    );
    assert!(
        record["eventTime"]
            .as_str()
            .is_some_and(|at| at.ends_with('Z')),
        "case {case:?}: expected a Z-suffixed eventTime, got {record}"
    );
    // A dotted `eventVersion`, which is the form CloudTrail stamps on every record.
    assert!(
        record["eventVersion"]
            .as_str()
            .is_some_and(|version| version.split('.').count() == 2
                && version
                    .split('.')
                    .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))),
        "case {case:?}: expected a dotted eventVersion, got {record}"
    );
    assert_eq!(
        record["userIdentity"]["accountId"],
        json!(ACCOUNT),
        "case {case:?}: expected the record to name the calling account, got {record}"
    );
    assert!(
        record["userIdentity"]["type"]
            .as_str()
            .is_some_and(|kind| !kind.is_empty()),
        "case {case:?}: expected the record to name the caller's principal kind, got {record}"
    );
    assert!(
        record["sourceIPAddress"]
            .as_str()
            .is_some_and(|address| !address.is_empty()),
        "case {case:?}: expected a non-empty sourceIPAddress, got {record}"
    );
    match row.refused_as {
        Some(expected) => {
            assert_eq!(
                record["errorCode"],
                json!(expected),
                "case {case:?}: expected the record to carry the fault the caller was answered \
                 with ({expected:?}), got {record}"
            );
            assert!(
                record["errorMessage"]
                    .as_str()
                    .is_some_and(|text| !text.is_empty()),
                "case {case:?}: expected the refusal's own sentence, got {record}"
            );
        }
        None => {
            let code = record.get("errorCode").unwrap_or(&Value::Null);
            assert!(
                code.is_null(),
                "case {case:?}: expected no errorCode on a served call, got {record}"
            );
        }
    }
    for (pointer, expected) in &row.request_members {
        let found = record["requestParameters"].pointer(pointer);
        assert_eq!(
            found,
            Some(expected),
            "case {case:?}: expected requestParameters{pointer} {expected}, got {record}"
        );
    }
    if row.answers_nothing {
        let answered = record.get("responseElements").unwrap_or(&Value::Null);
        assert!(
            answered.is_null(),
            "case {case:?}: expected no responseElements, got {record}"
        );
    }
    for (pointer, expected) in &row.response_members {
        let found = record["responseElements"].pointer(pointer);
        assert_eq!(
            found,
            Some(expected),
            "case {case:?}: expected responseElements{pointer} {expected}, got {record}"
        );
    }
}

/// RULE: every control-plane call this service serves — served and refused alike — is a
/// management event of `elasticache.amazonaws.com` in the account's event history, carrying the
/// operation's name, the Region and the account the call was served for, the operation's own
/// `readOnly`, the parameters it was dispatched with, the result a mutating call answered and,
/// for a refusal, the fault the caller was answered with.
#[tokio::test]
async fn every_control_plane_call_is_recorded_as_a_management_event() {
    let emulator = Emulator::new();

    // The group the refusal row collides with and the tagging write addresses, created through
    // the API so the record rows run against state the service itself holds.
    let held = emulator
        .call(
            "CreateCacheParameterGroup",
            &params(&[
                ("CacheParameterGroupName", "audited-held"),
                ("CacheParameterGroupFamily", FAMILY),
                ("Description", "the group a later row collides with"),
            ]),
        )
        .await;
    assert_eq!(
        held.status, 200,
        "setup: the create must be served, got {} with {}",
        held.status, held.body
    );
    let held_arn = held
        .text("ARN")
        .expect("a created cache parameter group carries its ARN")
        .to_string();

    let created_name = "audited-create";
    let created_arn = format!("arn:aws:elasticache:{REGION}:{ACCOUNT}:parametergroup:{created_name}");

    let rows = vec![
        Row {
            case: "a create the service served, whose result wraps the group it made",
            operation: "CreateCacheParameterGroup",
            parameters: params(&[
                ("CacheParameterGroupName", created_name),
                ("CacheParameterGroupFamily", FAMILY),
                ("Description", "the audited create"),
            ]),
            status: 200,
            read_only: false,
            refused_as: None,
            request_members: vec![
                ("/cacheParameterGroupName", json!(created_name)),
                ("/cacheParameterGroupFamily", json!(FAMILY)),
                ("/description", json!("the audited create")),
            ],
            // The RESULT the call answered, member for member: the per-operation element this
            // wire carries it in is not part of the record.
            response_members: vec![
                ("/cacheParameterGroupName", json!(created_name)),
                ("/cacheParameterGroupFamily", json!(FAMILY)),
                ("/description", json!("the audited create")),
                ("/isGlobal", json!(false)),
                ("/aRN", json!(created_arn)),
            ],
            answers_nothing: false,
        },
        Row {
            case: "a create the handler refused on a name the account already holds",
            operation: "CreateCacheParameterGroup",
            parameters: params(&[
                ("CacheParameterGroupName", "audited-held"),
                ("CacheParameterGroupFamily", FAMILY),
                ("Description", "a second group of the same name"),
            ]),
            status: 400,
            read_only: false,
            refused_as: Some("CacheParameterGroupAlreadyExistsFault"),
            request_members: vec![("/cacheParameterGroupName", json!("audited-held"))],
            response_members: Vec::new(),
            answers_nothing: true,
        },
        Row {
            case: "a read of the groups the account holds",
            operation: "DescribeCacheParameterGroups",
            parameters: params(&[("CacheParameterGroupName", "audited-held")]),
            status: 200,
            read_only: true,
            refused_as: None,
            request_members: vec![("/cacheParameterGroupName", json!("audited-held"))],
            response_members: Vec::new(),
            answers_nothing: true,
        },
        Row {
            case: "a write whose answer carries a list rather than a resource",
            operation: "AddTagsToResource",
            parameters: params(&[
                ("ResourceName", held_arn.as_str()),
                ("Tags.Tag.1.Key", "owner"),
                ("Tags.Tag.1.Value", "audit-suite"),
            ]),
            status: 200,
            read_only: false,
            refused_as: None,
            request_members: vec![("/tags/0/key", json!("owner"))],
            response_members: vec![("/tagList/0/value", json!("audit-suite"))],
            answers_nothing: false,
        },
        Row {
            case: "a create whose answer IS the resource it made",
            operation: "CreateUser",
            parameters: params(&[
                ("UserId", "audited-user"),
                ("UserName", "audited-user"),
                ("Engine", "redis"),
                ("AccessString", "on ~* +@all"),
                ("Passwords.member.1", USER_PASSWORD),
            ]),
            status: 200,
            read_only: false,
            refused_as: None,
            request_members: vec![
                ("/userId", json!("audited-user")),
                // The password the request carried is never stored: the record shows the member
                // was carried and holds CloudTrail's mask in place of its value.
                ("/passwords", json!(MASK)),
            ],
            response_members: vec![("/userId", json!("audited-user"))],
            answers_nothing: false,
        },
        Row {
            case: "a write carrying a cache's AUTH token, refused on a cluster nothing resolves",
            operation: "ModifyCacheCluster",
            parameters: params(&[
                ("CacheClusterId", "audited-absent-cluster"),
                ("AuthToken", AUTH_TOKEN),
                ("AuthTokenUpdateStrategy", "SET"),
            ]),
            status: 404,
            read_only: false,
            refused_as: Some("CacheClusterNotFoundFault"),
            request_members: vec![
                ("/cacheClusterId", json!("audited-absent-cluster")),
                // Withheld on a REFUSED call too: the record of a call the handler turned away
                // still reports the parameters it was dispatched with.
                ("/authToken", json!(MASK)),
            ],
            response_members: Vec::new(),
            answers_nothing: true,
        },
        Row {
            case: "a delete whose own answer declares no member",
            operation: "DeleteCacheParameterGroup",
            parameters: params(&[("CacheParameterGroupName", created_name)]),
            status: 200,
            read_only: false,
            refused_as: None,
            request_members: vec![("/cacheParameterGroupName", json!(created_name))],
            response_members: Vec::new(),
            answers_nothing: true,
        },
    ];

    for row in &rows {
        let record = served(&emulator, row).await;
        assert_recorded(row, &record);
    }
}

/// RULE: the event the fan-out publishes for a recorded call names the serving service as
/// EventBridge names it — the record's own `eventSource` with its `.amazonaws.com` suffix
/// replaced by the `aws.` prefix — so a rule written for `aws.elasticache` is the rule an
/// ElastiCache management event reaches.
#[test]
fn the_published_source_is_this_services_event_source_as_eventbridge_names_it() {
    let published = service_common::api_call_events::event_source_of(
        service_com_amazonaws_elasticache_amazonelasticachev9::service::management_events::EVENT_SOURCE,
    );
    assert_eq!(
        published, "aws.elasticache",
        "expected the fan-out of an ElastiCache call to be published under aws.elasticache, got \
         {published:?}"
    );
}
