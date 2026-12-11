// SPDX-License-Identifier: CC0-1.0

//! What a read of a stored log event reports about the ENTITY the `PutLogEvents` call that stored
//! it carried — end to end over the wire, from the ingestion to the record `GetLogRecord` reports.
//!
//! RULE: `PutLogEvents$entity` is "the entity associated with the log events" of that call, so an
//! entity this service can READ is attached to every event the call stored and surfaces on each of
//! those events' records as one field per submitted entry — named `@entity.`, then the entity map
//! the entry came from (`KeyAttributes` for `keyAttributes`, `Attributes` for `attributes`), then
//! the key it is stored under — carrying the submitted value. An entity the service REJECTS
//! (`rejectedEntityInfo` is "only returned when the entity is rejected") joins the events to
//! nothing, so their records carry no `@entity`-prefixed field at all, and neither do the events of
//! a call that carried no entity.
//!
//! The rows differ along what the rule generalises over: which kind of entity it is (one identified
//! by name, one identified by resource type and identifier), how many entries its identity map
//! carries, whether it carries additional attributes beside that identity, and — for the half that
//! attaches nothing — which part of the entity could not be read.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it, the pointer read
//! off a query's own row — so a record the handler does not compute from the stored event cannot
//! pass.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::harness::{base_ms, now_ms, Logs};

/// The operations this suite drives.
const PUT: &str = "PutLogEvents";
const START: &str = "StartQuery";
const RESULTS: &str = "GetQueryResults";
const RECORD: &str = "GetLogRecord";

/// The log group and stream every case ingests into.
const GROUP: &str = "/entity/attached";
const STREAM: &str = "producer";

/// The status a finished query reports, as the model's `QueryStatus` spells it.
const COMPLETE: &str = "Complete";

/// How long a case waits, in all, for a started query to reach the status the clock owes it, and
/// how often it looks. The deadline is generous: it is not a limit this suite tests, only room for
/// a loaded host.
const STATUS_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The prefix a field of an attached entity carries.
const ENTITY_PREFIX: &str = "@entity.";

/// One row: what it is called, the entity the ingestion carries, and the `@entity` fields the
/// stored event's record must carry — empty for an ingestion that attaches nothing.
struct Row {
    case: &'static str,
    entity: Option<Value>,
    fields: Vec<(&'static str, &'static str)>,
    /// Whether the response must report the entity as rejected.
    rejected: bool,
}

/// The table.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a service entity naming its environment",
            entity: Some(json!({"keyAttributes": {
                "Type": "Service",
                "Name": "checkout-api",
                "Environment": "checkout",
            }})),
            fields: vec![
                ("@entity.KeyAttributes.Type", "Service"),
                ("@entity.KeyAttributes.Name", "checkout-api"),
                ("@entity.KeyAttributes.Environment", "checkout"),
            ],
            rejected: false,
        },
        Row {
            case: "a service entity identified by its name alone",
            entity: Some(json!({"keyAttributes": {"Type": "Service", "Name": "orders"}})),
            fields: vec![
                ("@entity.KeyAttributes.Type", "Service"),
                ("@entity.KeyAttributes.Name", "orders"),
            ],
            rejected: false,
        },
        Row {
            case: "a resource entity, identified by its type and identifier",
            entity: Some(json!({"keyAttributes": {
                "Type": "Resource",
                "ResourceType": "AWS::EC2::Instance",
                "Identifier": "i-0123456789abcdef0",
            }})),
            fields: vec![
                ("@entity.KeyAttributes.Type", "Resource"),
                ("@entity.KeyAttributes.ResourceType", "AWS::EC2::Instance"),
                ("@entity.KeyAttributes.Identifier", "i-0123456789abcdef0"),
            ],
            rejected: false,
        },
        Row {
            case: "an AWS-managed service entity carrying additional attributes",
            entity: Some(json!({
                "keyAttributes": {"Type": "AWS::Service", "Name": "payments"},
                "attributes": {
                    "AWS.ServiceNameSource": "UserConfiguration",
                    "PlatformType": "AWS::EKS",
                },
            })),
            fields: vec![
                ("@entity.KeyAttributes.Type", "AWS::Service"),
                ("@entity.KeyAttributes.Name", "payments"),
                ("@entity.Attributes.AWS.ServiceNameSource", "UserConfiguration"),
                ("@entity.Attributes.PlatformType", "AWS::EKS"),
            ],
            rejected: false,
        },
        Row {
            case: "an entity carrying a key name outside the five the member admits",
            entity: Some(json!({"keyAttributes": {
                "Type": "Service",
                "Name": "orders",
                "Owner": "team-a",
            }})),
            fields: Vec::new(),
            rejected: true,
        },
        Row {
            case: "a service entity carrying a resource entity's identifier",
            entity: Some(json!({"keyAttributes": {
                "Type": "Service",
                "Name": "orders",
                "Identifier": "i-0123456789abcdef0",
            }})),
            fields: Vec::new(),
            rejected: true,
        },
        Row {
            case: "an entity whose type is outside the catalogue",
            entity: Some(json!({"keyAttributes": {"Type": "NotAnEntityType", "Name": "orders"}})),
            fields: Vec::new(),
            rejected: true,
        },
        Row {
            case: "an entity that names no identifying attribute of its type",
            entity: Some(json!({"keyAttributes": {"Type": "Service", "Environment": "prod"}})),
            fields: Vec::new(),
            rejected: true,
        },
        Row {
            case: "no entity at all",
            entity: None,
            fields: Vec::new(),
            rejected: false,
        },
    ]
}

/// The rows one finished query produced, each as its field/value pairs. The query's status is
/// LOOKED AT AGAIN until it reports itself finished, which is a condition the clock owes.
async fn finished_rows(logs: &Logs, window: (i64, i64)) -> Vec<BTreeMap<String, String>> {
    let started = logs
        .ok(
            START,
            &json!({
                "logGroupName": GROUP,
                "startTime": window.0,
                "endTime": window.1,
                "queryString": "fields @message",
            }),
        )
        .await;
    let query_id = started["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("{START} answers a queryId, got {started}"))
        .to_string();
    let deadline = Instant::now() + STATUS_DEADLINE;
    loop {
        let answer = logs.ok(RESULTS, &json!({"queryId": query_id})).await;
        if answer["status"].as_str() == Some(COMPLETE) {
            return answer["results"]
                .as_array()
                .unwrap_or_else(|| panic!("{RESULTS} answers a results list, got {answer}"))
                .iter()
                .map(|row| {
                    row.as_array()
                        .unwrap_or_else(|| panic!("every row is a list of fields, got {row}"))
                        .iter()
                        .map(|field| {
                            (
                                field["field"].as_str().unwrap_or_default().to_string(),
                                field["value"].as_str().unwrap_or_default().to_string(),
                            )
                        })
                        .collect()
                })
                .collect();
        }
        assert!(
            Instant::now() < deadline,
            "case the query: expected it to reach {COMPLETE}, got {answer}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The record `GetLogRecord` reports for `pointer`, as its field name/field value pairs.
async fn record(logs: &Logs, pointer: &str) -> BTreeMap<String, String> {
    let answer = logs
        .ok(RECORD, &json!({"logRecordPointer": pointer}))
        .await;
    answer["logRecord"]
        .as_object()
        .unwrap_or_else(|| panic!("{RECORD} answers a logRecord map, got {answer}"))
        .iter()
        .map(|(field, value)| {
            (
                field.clone(),
                value.as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The `@entity`-prefixed fields of a record, which is the whole of what an attached entity
/// surfaces as.
fn entity_fields(fields: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    fields
        .iter()
        .filter(|(field, _)| field.starts_with(ENTITY_PREFIX))
        .map(|(field, value)| (field.clone(), value.clone()))
        .collect()
}

/// The fields a row owes, as the map a record is compared against.
fn owed(row: &Row) -> BTreeMap<String, String> {
    row.fields
        .iter()
        .map(|(field, value)| ((*field).to_string(), (*value).to_string()))
        .collect()
}

/// RULE: an entity the service read surfaces on the record of every event its call stored, as one
/// field per submitted entry; a rejected entity, and no entity at all, surface as no field.
#[tokio::test]
async fn an_accepted_entity_surfaces_on_the_records_of_its_own_events() {
    let logs = Logs::new();
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": GROUP, "logStreamName": STREAM}),
    )
    .await;

    // Aligned on a whole second, because a query's window is stated in whole SECONDS.
    let base = base_ms() / 1_000 * 1_000;
    let table = rows();
    for (index, row) in table.iter().enumerate() {
        let timestamp = base + i64::try_from(index).expect("the row index fits an i64") * 1_000;
        let mut body = json!({
            "logGroupName": GROUP,
            "logStreamName": STREAM,
            "logEvents": [{"timestamp": timestamp, "message": row.case}],
        });
        if let Some(entity) = row.entity.clone() {
            body["entity"] = entity;
        }
        let answer = logs.ok(PUT, &body).await;
        let reported = answer["rejectedEntityInfo"]["errorType"].as_str();
        assert_eq!(
            reported.is_some(),
            row.rejected,
            "case {:?}: expected rejected={}, got {answer}",
            row.case,
            row.rejected
        );
    }

    // Every stored event, reached the way a client reaches a whole record: the `@ptr` a query's
    // own row carries.
    let window = (base / 1_000 - 60, now_ms() / 1_000 + 60);
    let produced = finished_rows(&logs, window).await;
    assert_eq!(
        produced.len(),
        table.len(),
        "case the rows: one row per ingested event, got {produced:?}"
    );

    for row in &table {
        let pointer = produced
            .iter()
            .find(|produced| produced.get("@message").map(String::as_str) == Some(row.case))
            .and_then(|produced| produced.get("@ptr").cloned())
            .unwrap_or_else(|| {
                panic!("case {:?}: a query row addresses its event, got {produced:?}", row.case)
            });
        let reported = record(&logs, &pointer).await;
        let actual = entity_fields(&reported);
        let expected = owed(row);
        assert_eq!(
            actual, expected,
            "case {:?}: expected the record to carry {expected:?}, got {reported:?}",
            row.case
        );
        // The record is still the whole event: the entity is reported BESIDE the fields every
        // record carries, not instead of them.
        assert_eq!(
            reported.get("@message").map(String::as_str),
            Some(row.case),
            "case {:?}: the record carries the event's own message, got {reported:?}",
            row.case
        );
        assert_eq!(
            reported.get("@logStream").map(String::as_str),
            Some(STREAM),
            "case {:?}: the record carries the stream it was ingested into, got {reported:?}",
            row.case
        );
    }
}

/// RULE: the entity is attached PER CALL, so a later call carrying another entity — or none —
/// attaches it to its OWN events and rewrites nothing already stored.
#[tokio::test]
async fn each_call_s_events_carry_that_call_s_own_entity() {
    let logs = Logs::new();
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": GROUP, "logStreamName": STREAM}),
    )
    .await;

    // (case, the entity the call carries, the fields its events owe)
    type Call = (&'static str, Option<Value>, Vec<(&'static str, &'static str)>);
    let calls: Vec<Call> = vec![
        (
            "first, an entity naming one service",
            Some(json!({"keyAttributes": {"Type": "Service", "Name": "first"}})),
            vec![
                ("@entity.KeyAttributes.Type", "Service"),
                ("@entity.KeyAttributes.Name", "first"),
            ],
        ),
        (
            "then another service's entity",
            Some(json!({"keyAttributes": {"Type": "RemoteService", "Name": "second"}})),
            vec![
                ("@entity.KeyAttributes.Type", "RemoteService"),
                ("@entity.KeyAttributes.Name", "second"),
            ],
        ),
        ("then no entity at all", None, Vec::new()),
        (
            "then a rejected entity",
            Some(json!({"keyAttributes": {"Type": "Service", "Environment": "prod"}})),
            Vec::new(),
        ),
    ];

    let base = base_ms() / 1_000 * 1_000;
    for (index, (case, entity, _)) in calls.iter().enumerate() {
        let timestamp = base + i64::try_from(index).expect("the call index fits an i64") * 1_000;
        let mut body = json!({
            "logGroupName": GROUP,
            "logStreamName": STREAM,
            // Two events per call, because the entity is attached to every event of its call.
            "logEvents": [
                {"timestamp": timestamp, "message": format!("{case} / one")},
                {"timestamp": timestamp + 1, "message": format!("{case} / two")},
            ],
        });
        if let Some(entity) = entity.clone() {
            body["entity"] = entity;
        }
        logs.ok(PUT, &body).await;
    }

    let window = (base / 1_000 - 60, now_ms() / 1_000 + 60);
    let produced = finished_rows(&logs, window).await;
    for (case, _, fields) in &calls {
        let expected: BTreeMap<String, String> = fields
            .iter()
            .map(|(field, value)| ((*field).to_string(), (*value).to_string()))
            .collect();
        for half in ["one", "two"] {
            let message = format!("{case} / {half}");
            let pointer = produced
                .iter()
                .find(|row| row.get("@message") == Some(&message))
                .and_then(|row| row.get("@ptr").cloned())
                .unwrap_or_else(|| {
                    panic!("case {message:?}: a query row addresses its event, got {produced:?}")
                });
            let reported = record(&logs, &pointer).await;
            let actual = entity_fields(&reported);
            assert_eq!(
                actual, expected,
                "case {message:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }
}
