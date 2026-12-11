// SPDX-License-Identifier: CC0-1.0

//! What `PutSubscriptionFilter` answers when the service that owns the filter's destination
//! reports it holds NO such stream — end to end with the Kinesis emulator mounted beside this
//! service on one engine, so whether the stream is there is answered by the service that owns it.
//!
//! RULE: the put validates the destination by delivering one test message to it, so a
//! `destinationArn` whose owning service reports it holds nothing under it is refused
//! `InvalidParameterException` at HTTP 400, and the message is this service's undeliverable
//! sentence for that KIND of destination followed by the sentence the owning service answered the
//! look-up with — which is what names the stream the ARN addressed and the account it was looked
//! for under, and what tells a missing stream apart from a stream that is merely not in a state to
//! take the record. Nothing of the refused filter is stored.
//!
//! The rows differ along what the rule generalises over: the stream name's character class and
//! both published bounds of `StreamName`, whether the name is a prefix of a held stream's or the
//! held name in another case, and whether the stream was never created or created and then
//! deleted. The positive control is the same put against a stream the owning service holds and
//! reports usable, which is served and stored.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::harness::{error_code, REGION};
use crate::subscription_fan_out::{role_arn, stream_arn, Emulator};

/// The operations this suite drives, and the `X-Amz-Target` prefixes they are reached under.
const PUT_FILTER: &str = "PutSubscriptionFilter";
const DESCRIBE_FILTERS: &str = "DescribeSubscriptionFilters";
const LOGS_PREFIX: &str = "Logs_20140328";
const KINESIS_PREFIX: &str = "Kinesis_20131202";

/// The refusal `PutSubscriptionFilter` models for a parameter specified incorrectly, which is
/// what it refuses an undeliverable destination with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// How long a case waits for a deleted stream to be gone, and how often it looks: the removal is
/// owed by the clock, so the wait ends as soon as the owning service says the stream is gone. The
/// deadline is generous — it is not a limit this suite tests, only room for a loaded host.
const ABSENT_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The stream `StreamName` bounds a name at: `@length(min: 1, max: 128)`. Source:
/// `smithy_query(query="shape", shape="StreamName",
/// model_path="services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json")`.
const MAX_STREAM_NAME: usize = 128;

/// The refusal AWS answers a Kinesis destination the owning service holds nothing under: this
/// service's undeliverable sentence for a Kinesis destination, then that service's own sentence
/// for a stream it does not hold — the stream read off the `destinationArn` and the account it was
/// looked for under.
fn missing_stream_message(stream: &str) -> String {
    format!(
        "Could not deliver test message to specified Kinesis stream. Stream {stream} under \
         account {} not found.",
        engine::emulator_account_id()
    )
}

/// One `PutSubscriptionFilter` against `destination_arn`, returning `(status, body)`.
async fn put_filter(
    emulator: &Emulator,
    group: &str,
    filter: &str,
    destination_arn: &str,
) -> (u16, Value) {
    emulator
        .call(
            "logs",
            LOGS_PREFIX,
            PUT_FILTER,
            &json!({
                "logGroupName": group,
                "filterName": filter,
                "filterPattern": "",
                "destinationArn": destination_arn,
                "roleArn": role_arn(),
            }),
        )
        .await
}

/// The filters the service reports for `group`.
async fn reported_filters(emulator: &Emulator, case: &str, group: &str) -> Vec<Value> {
    let page = emulator
        .logs(case, DESCRIBE_FILTERS, &json!({"logGroupName": group}))
        .await;
    page["subscriptionFilters"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case}: {DESCRIBE_FILTERS} reports a list, got {page}"))
}

/// One log group to configure a filter on.
async fn log_group(emulator: &Emulator, case: &str, group: &str) {
    emulator
        .logs(case, "CreateLogGroup", &json!({"logGroupName": group}))
        .await;
}

/// Wait until the Kinesis emulator reports it holds no stream under `stream` — polled for,
/// because a deleted stream is removed at an instant the clock owes.
async fn await_absent_stream(emulator: &Emulator, case: &str, stream: &str) {
    let deadline = Instant::now() + ABSENT_DEADLINE;
    loop {
        let (status, body) = emulator
            .call(
                "kinesis",
                KINESIS_PREFIX,
                "DescribeStreamSummary",
                &json!({"StreamName": stream}),
            )
            .await;
        if status == 400 && error_code(&body) == "ResourceNotFoundException" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: expected Kinesis to report no stream {stream}, got {status} {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a destination the owning service holds nothing under is refused naming that stream and
/// the account, and the put stores nothing; the same put against a stream it holds is served.
#[tokio::test]
async fn the_refusal_names_the_stream_the_destination_addressed() {
    let emulator = Emulator::new();

    // The positive control: a stream the owning service holds and reports usable. Its name is
    // also what the rows below vary against — a prefix of it, and it in another case.
    let held = "subscribed-stream";
    emulator.usable_stream("a stream the owner holds", held).await;
    let control_group = "/filters/held-destination";
    log_group(&emulator, "a stream the owner holds", control_group).await;
    let (status, body) = put_filter(
        &emulator,
        control_group,
        "held-filter",
        &stream_arn(held),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a stream the owner holds\": the put is served, got {status} {body}"
    );
    let stored = reported_filters(&emulator, "a stream the owner holds", control_group).await;
    assert_eq!(
        stored
            .first()
            .and_then(|filter| filter["destinationArn"].as_str()),
        Some(stream_arn(held).as_str()),
        "case \"a stream the owner holds\": the served put stores the filter, got {stored:?}"
    );

    // A stream the owning service held and no longer does, so a name is refused for being absent
    // NOW rather than for never having existed.
    let deleted = "deleted-stream";
    emulator.usable_stream("a deleted stream", deleted).await;
    emulator
        .kinesis("a deleted stream", "DeleteStream", &json!({"StreamName": deleted}))
        .await;
    await_absent_stream(&emulator, "a deleted stream", deleted).await;

    // (case, the stream name the destinationArn addresses)
    let absent: Vec<(&str, String)> = vec![
        ("a stream never created", "absent-stream".to_string()),
        ("the held stream's name in another case", held.to_uppercase()),
        ("a prefix of the held stream's name", held[..held.len() / 2].to_string()),
        ("a name carrying dots, underscores and dashes", "team.one_stream-2".to_string()),
        ("a digits-only name", "20140328".to_string()),
        // Both published bounds of `StreamName`.
        ("the shortest name the model admits", "x".to_string()),
        ("the longest name the model admits", "q".repeat(MAX_STREAM_NAME)),
        ("a stream created and then deleted", deleted.to_string()),
    ];

    for (index, (case, stream)) in absent.iter().enumerate() {
        let group = format!("/filters/absent-{index}");
        log_group(&emulator, case, &group).await;
        let expected = missing_stream_message(stream);
        let (status, body) = put_filter(&emulator, &group, "absent-filter", &stream_arn(stream)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a destination the owner holds nothing under is refused, got {status} \
             {body}"
        );
        assert_eq!(
            (
                error_code(&body).as_str(),
                body["message"].as_str().unwrap_or_default()
            ),
            (INVALID_PARAMETER, expected.as_str()),
            "case {case:?}: expected ({INVALID_PARAMETER}, {expected:?}) in {REGION}, got {body}"
        );
        let after = reported_filters(&emulator, case, &group).await;
        assert!(
            after.is_empty(),
            "case {case:?}: a refused put stores no filter, got {after:?}"
        );
    }

    // The served filter is untouched by every refusal beside it.
    let still = reported_filters(&emulator, "a stream the owner holds", control_group).await;
    assert_eq!(
        still.len(),
        1,
        "case \"a stream the owner holds\": the stored filter is still reported, got {still:?}"
    );
}
