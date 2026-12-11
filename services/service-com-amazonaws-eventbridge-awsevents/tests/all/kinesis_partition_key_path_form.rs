// SPDX-License-Identifier: CC0-1.0

//! The FORM a Kinesis data stream target's `PartitionKeyPath` has to have, driven
//! over the wire (`awsJson1_1`, `POST /` with `X-Amz-Target: AWSEvents.<Operation>`)
//! through the real `MultiServiceRouter` — so routing, deserialization, the
//! modelled-constraint validator, the handler and serialization are all exercised,
//! and both the refusal and what the rule holds afterwards are read where a client
//! reads them: off the error of the call, and off `ListTargetsByRule`.
//!
//! The RULE asserted here: `KinesisParameters` "enables you to specify a JSON path
//! to extract from the event and use as the partition key for the Amazon Kinesis
//! data stream, so that you can control the shard to which the event goes", and
//! `KinesisParameters$PartitionKeyPath` is "the JSON path to be extracted from the
//! event and used as the partition key" — ONE value of the event, named in the dot
//! notation this API's paths are written in ("when you specify `InputPath` or
//! `InputTransformer`, you must use JSON dot notation, not bracket notation",
//! `PutTargets`). So `PutTargets` refuses a target whose path is written in
//! bracket notation, is no reference path at all, or whose selectors name a LIST of
//! places rather than one — 400 `ValidationException`, worded for the member the
//! path sits at and naming the target's own `Id` — and the whole request is
//! refused: the rule keeps exactly the targets it had, rather than storing a target
//! every record of which would be keyed on nothing.
//!
//! `PutTargets` models no client-input error (`ConcurrentModificationException`,
//! `InternalException`, `LimitExceededException`, `ManagedRuleException` and
//! `ResourceNotFoundException` are its modelled errors), so the refusal travels on
//! this service's unmodelled 400 `ValidationException` channel.
//!
//! The table spans the class rather than the one recorded case: the refused rows
//! differ along HOW the path leaves that subset (a bracketed member name in single
//! and in double quotes, a bracketed name beside dot segments, a union of names, a
//! descendant, a wildcard in either notation, a slice, a path rooted at no `$`, the
//! empty path, a path deeper than the segment bound the evaluation carries),
//! against the accepted rows that keep it (the whole event, an envelope member, a
//! hyphenated envelope member, a member of the detail, an array element, a member
//! the event does not carry — a path that NAMES one place and selects nothing,
//! which is keyed on the empty JSON object at delivery rather than refused here) —
//! and against a target carrying no `KinesisParameters` at all.
//!
//! What such a target's records are KEYED on once it is stored is
//! `kinesis_target_delivery`'s and `kinesis_partition_key_json_text`'s table;
//! `kinesis_partition_key_is_read_from_the_published_event` owns the half about
//! WHICH text the path is read against.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for.
const REGION: &str = "eu-west-2";

/// The most segments the shared evaluation of a reference path reads, written out
/// rather than imported so a wrong bound in the implementation cannot make the row
/// past it pass (`service_common::json_reference_path::MAX_SEGMENTS`).
const DOCUMENTED_MAX_SEGMENTS: usize = 32;

/// The emulator: one router carrying only this service over one shared engine. No
/// stream is created anywhere — `PutTargets` judges the ARN a target names, not
/// whether the resource behind it exists.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// One `awsJson1_1` call against this service, answered with its status and body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let credential = format!(
        "AKIDTESTTESTTEST/20260101/{REGION}/events/aws4_request, SignedHeaders=host, \
         Signature=0000"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("events.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSEvents.{operation}"))
        .header("authorization", format!("AWS4-HMAC-SHA256 Credential={credential}"))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&bytes).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The wire error code (`__type`), without its namespace; the empty string on a
/// success.
fn error_code(body: &Value) -> &str {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
}

/// The `message` member of a failure body.
fn message(body: &Value) -> &str {
    body.get("message").and_then(Value::as_str).unwrap_or_default()
}

/// The account every ARN below belongs to.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// The data stream every target names.
fn stream_arn() -> String {
    format!("arn:aws:kinesis:{REGION}:{}:stream/telemetry", account())
}

/// The role a data stream target hands EventBridge: such a target is invoked AS
/// one, so every row names it and what each row is judged for is its path alone.
fn role_arn() -> String {
    format!("arn:aws:iam::{}:role/events-invoke", account())
}

/// The `Id` of the target already on the rule, which a refused request must leave
/// exactly where it was, and the `Id` every row submits its own target under.
const KEPT_TARGET: &str = "kept";
const ROW_TARGET: &str = "keyed";

/// A rule carrying one stored target, so every refusal below is read against a
/// target list that must not change.
async fn given_rule(router: &MultiServiceRouter, case: &str, name: &str) {
    let pattern = json!({ "source": ["com.demo.orders"] }).to_string();
    let (status, body) = call(
        router,
        "PutRule",
        &json!({ "Name": name, "EventPattern": pattern, "State": "ENABLED" }),
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: PutRule answered {status} {body}");
    let (status, body) = call(
        router,
        "PutTargets",
        &json!({
            "Rule": name,
            "Targets": [{
                "Id": KEPT_TARGET,
                "Arn": stream_arn(),
                "RoleArn": role_arn(),
                "KinesisParameters": { "PartitionKeyPath": "$.detail.tenant" },
            }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutTargets answered {status} {body}"
    );
}

/// The `Id`s the rule lists, in the order it holds them.
async fn listed_ids(router: &MultiServiceRouter, case: &str, rule: &str) -> Vec<String> {
    let (status, body) = call(router, "ListTargetsByRule", &json!({ "Rule": rule })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListTargetsByRule answered {status} {body}"
    );
    body["Targets"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|target| target["Id"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// What the service states for a target whose `PartitionKeyPath` is not a path
/// this service reads: the member the path sits at, and the `Id` of the target that
/// carried it — the sentence every refusal of a target's JSON path is worded in.
fn invalid_partition_key_path(target_id: &str) -> String {
    format!("PartitionKeyPath for target {target_id} is invalid.")
}

/// One row: the `PartitionKeyPath` the target carries (`None` for a target carrying
/// no `KinesisParameters`) and whether this operation stores such a target.
struct Row {
    case: &'static str,
    path: Option<String>,
    stored: bool,
}

/// The rows, spanning HOW a path leaves the subset EventBridge extracts a partition
/// key through, beside the paths that stay inside it.
fn rows() -> Vec<Row> {
    let refused = |case: &'static str, path: String| Row {
        case,
        path: Some(path),
        stored: false,
    };
    let accepted = |case: &'static str, path: &str| Row {
        case,
        path: Some(path.to_string()),
        stored: true,
    };
    vec![
        refused(
            "a member named in bracket notation",
            "$['detail']".to_string(),
        ),
        refused(
            "members named in bracket notation throughout",
            "$['detail']['tenant']".to_string(),
        ),
        refused(
            "a member named in double-quoted bracket notation",
            "$[\"detail\"][\"tenant\"]".to_string(),
        ),
        refused(
            "a bracketed member name beside dot segments",
            "$.detail['tenant']".to_string(),
        ),
        refused(
            "a union of member names, which names several places",
            "$['n','tenant']".to_string(),
        ),
        refused(
            "a descendant segment, which names a place at every depth",
            "$..tenant".to_string(),
        ),
        refused(
            "a wildcard, which names every member of a place",
            "$.detail.*".to_string(),
        ),
        refused(
            "a bracketed wildcard, which names every element of a place",
            "$.detail.tags[*]".to_string(),
        ),
        refused(
            "a slice, which names a run of elements",
            "$.detail.tags[0:1]".to_string(),
        ),
        refused(
            "a path rooted at no event",
            "detail.tenant".to_string(),
        ),
        refused("the empty path", String::new()),
        refused(
            "a path deeper than the evaluation reads",
            format!("${}", ".a".repeat(DOCUMENTED_MAX_SEGMENTS + 1)),
        ),
        accepted("the event itself", "$"),
        accepted("a member of the envelope", "$.id"),
        // The envelope's own `detail-type`, whose name carries a hyphen: a member
        // name is the text between the dots, so this is dot notation like any
        // other.
        accepted("a hyphenated member of the envelope", "$.detail-type"),
        accepted("a member of the detail", "$.detail.tenant"),
        accepted("an element of an array in the detail", "$.detail.tags[0]"),
        // A path that NAMES one place and selects nothing is not refused here: the
        // record is keyed on the empty JSON object when it is delivered.
        accepted("a member the event does not carry", "$.detail.missing"),
        Row {
            case: "no KinesisParameters at all",
            path: None,
            stored: true,
        },
    ]
}

/// A Kinesis data stream target's `PartitionKeyPath` is held to the dot-notation
/// subset EventBridge extracts one value through: a path outside it refuses the
/// whole request and leaves the rule's targets alone, while a path inside it is
/// stored and read back.
#[tokio::test]
async fn put_targets_holds_a_partition_key_path_to_the_dot_notation_it_evaluates() {
    let router = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let rule = format!("partition-key-path-{index}");
        given_rule(&router, case, &rule).await;

        let mut target = json!({
            "Id": ROW_TARGET,
            "Arn": stream_arn(),
            "RoleArn": role_arn(),
        });
        if let Some(path) = &row.path {
            target["KinesisParameters"] = json!({ "PartitionKeyPath": path });
        }
        let (status, body) = call(
            &router,
            "PutTargets",
            &json!({ "Rule": rule, "Targets": [target] }),
        )
        .await;
        let ids = listed_ids(&router, case, &rule).await;

        if row.stored {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the path {:?} to be stored, got {status} {body}",
                row.path
            );
            assert_eq!(
                body["FailedEntryCount"],
                json!(0),
                "case {case:?}: PutTargets reported a failed entry: {body}"
            );
            assert_eq!(
                ids,
                vec![KEPT_TARGET.to_string(), ROW_TARGET.to_string()],
                "case {case:?}: expected the stored target beside the one the rule held, got \
                 {ids:?}"
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: expected the path {:?} to be refused, got {status} {body}",
            row.path
        );
        let code = error_code(&body);
        assert_eq!(
            code, "ValidationException",
            "case {case:?}: expected ValidationException, got {code:?} in {body}"
        );
        let actual = message(&body);
        let expected = invalid_partition_key_path(ROW_TARGET);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the refusal {expected:?}, got {actual:?}"
        );
        assert_eq!(
            ids,
            vec![KEPT_TARGET.to_string()],
            "case {case:?}: a refused request leaves the rule's targets alone, got {ids:?}"
        );
    }
}
