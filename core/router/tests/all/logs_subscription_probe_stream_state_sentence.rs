// SPDX-License-Identifier: CC0-1.0

//! WHEN `PutSubscriptionFilter` sends a client to the STREAM rather than to the grant.
//!
//! RULE: the put validates the wiring it is asked to configure by test-delivering one record to
//! `destinationArn` under `roleArn` ("an IAM role that grants CloudWatch Logs permissions to
//! deliver ingested log events to the destination stream"), so a configuration that record could
//! not be delivered for is refused HTTP 400 `InvalidParameterException` and nothing is stored. The
//! sentence states which condition the probe found, because the three ask different things of a
//! client:
//!
//! * the stream's OWN SERVICE reports it in a status other than the one it takes records in
//!   (`StreamStatus` — "ACTIVE: the stream exists and is ready for read and write operations"), so
//!   the refusal is this service's stream-state sentence, the answer a look again once the stream
//!   is ready resolves;
//! * that service reports it holds NO such resource, so the refusal is this service's
//!   undeliverable sentence for that kind of stream closed by the sentence that service answers a
//!   resource it does not hold with — which names the stream and the account, the one thing a
//!   client cannot read off the other two answers;
//! * the stream is one a record CAN be put on and the service that owns it would not AUTHORIZE the
//!   write under the configured role, so the refusal passes that service's own authorization answer
//!   on — the session the write is made as, the action it is authorized under, the destination
//!   resource and the rule that withheld it.
//!
//! The stream's own state is read FIRST, so a configuration whose stream could not take a record is
//! answered about the stream whatever its role is allowed: no service judged a write that was never
//! attempted, so there is no grant to name.
//!
//! The rows differ along what the rule generalises over: the state the destination stream is in
//! when the put arrives (never created, deleted and reported gone, still being created, its shard
//! count still being changed, and ready), what the delivery role's own permissions state about the
//! write (nothing at all, the write on the destination), and so which of the three answers the
//! configuration earns. Every row names its own stream, role and log group, so no row's answer can
//! be explained by another's state.
//!
//! This suite needs CloudWatch Logs, IAM and Kinesis on one engine — CloudWatch Logs reaches IAM
//! and the destination over the in-process callback, so a single-service router has neither to ask
//! — which is why it lives here. It reuses the harness and the wordings of
//! `logs_subscription_filter_test_delivery_authorization.rs`, whose own rows grade the
//! authorization half of the same rule, so the two cannot drift apart.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_kinesis_kinesis_20131202::state::{
    STREAM_ACTIVE, STREAM_CREATING, STREAM_UPDATING,
};

use super::logs_subscription_filter_test_delivery_authorization::{
    error_code, identity_policy, no_identity_policy_allows, not_deliverable_stream_state, role_arn,
    stream_arn, trust, undeliverable, Emulator, INVALID_PARAMETER, PUT_RECORD,
};

/// The kind of stream every row here delivers to, as a refusal names it. Source:
/// `PutSubscriptionFilter$destinationArn` — "An Amazon Kinesis data stream".
const KINESIS: &str = "Kinesis";

/// The filter every row configures, and the pattern it carries — the empty pattern selects every
/// event of a batch.
const FILTER: &str = "to-stream";
const PATTERN: &str = "";

/// AWS's sentence for a destination whose owning service reports it holds no such stream: this
/// service's undeliverable sentence for that kind of stream, then the sentence Kinesis answers a
/// data stream this account holds nothing under with. Stated here independently of the crates under
/// test.
fn undeliverable_absent_stream(stream: &str) -> String {
    format!(
        "Could not deliver test message to specified {KINESIS} stream. Stream {stream} under \
         account {} not found.",
        engine::emulator_account_id()
    )
}

/// How long a wait for something the emulator's clock owes is given, and how often it looks again.
/// Generous on purpose: what a row needs is the CONDITION — the stream's own service reporting it
/// gone — never how fast the host reaches it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// The state the row's destination stream is in when its put arrives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stream {
    /// No stream was ever created under that name.
    NeverCreated,
    /// A stream created and then deleted, waited for until its own service reports it gone.
    Gone,
    /// A stream created immediately before the put, so the transition its create armed has not
    /// fallen due and it reports `CREATING`.
    BeingCreated,
    /// A ready stream whose shard count was changed immediately before the put, so it reports
    /// `UPDATING`.
    BeingUpdated,
    /// A stream waited for until it reports the status it takes records in.
    Ready,
}

impl Stream {
    /// The `StreamStatus` the owning service must report for a row in this state when its put
    /// arrives, and `None` for a state in which it holds no such stream at all.
    fn reported(self) -> Option<&'static str> {
        match self {
            Self::NeverCreated | Self::Gone => None,
            Self::BeingCreated => Some(STREAM_CREATING),
            Self::BeingUpdated => Some(STREAM_UPDATING),
            Self::Ready => Some(STREAM_ACTIVE),
        }
    }
}

/// What the row's delivery role is allowed on that stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grant {
    /// No permissions document at all, so nothing readable allows the write.
    Nothing,
    /// An inline policy allowing the record write on the row's own stream.
    TheWrite,
}

/// What the row's put must answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// Served: the filter is stored and reported back.
    Configured,
    /// Refused with this service's own sentence about the state of the named kind of stream.
    StreamState,
    /// Refused with its undeliverable sentence for the kind of stream, closed by the owning
    /// service's own sentence for a resource it does not hold — which names the stream.
    UndeliverableDestination,
    /// Refused with the authorization answer of the service that owns the stream, closed by the
    /// default deny that names the action nothing granted.
    AuthorizationNothingAllows,
}

/// One row: the state of the destination stream, what the role may do, and the answer the put owes.
struct Row {
    case: &'static str,
    /// The row's own suffix: its stream, role and log group are all named from it.
    name: &'static str,
    stream: Stream,
    grant: Grant,
    answer: Answer,
}

fn rows() -> Vec<Row> {
    vec![
        // No stream, so no status to report: the destination itself is what could not be
        // delivered to.
        Row {
            case: "a destination stream that was never created",
            name: "never-created",
            stream: Stream::NeverCreated,
            grant: Grant::TheWrite,
            answer: Answer::UndeliverableDestination,
        },
        Row {
            case: "a destination stream deleted and reported gone",
            name: "gone",
            stream: Stream::Gone,
            grant: Grant::TheWrite,
            answer: Answer::UndeliverableDestination,
        },
        // The stream is there and reports a status no record can be put on, so the client is sent
        // to the stream's state — which is what the sentence says.
        Row {
            case: "a destination stream still being created",
            name: "being-created",
            stream: Stream::BeingCreated,
            grant: Grant::TheWrite,
            answer: Answer::StreamState,
        },
        Row {
            case: "a destination stream whose shard count is still being changed",
            name: "being-updated",
            stream: Stream::BeingUpdated,
            grant: Grant::TheWrite,
            answer: Answer::StreamState,
        },
        // The stream's state is read first, so a stream that could not take the record is what the
        // refusal is about even where the role is allowed nothing either.
        Row {
            case: "a stream still being created under a role allowed nothing",
            name: "creating-and-ungranted",
            stream: Stream::BeingCreated,
            grant: Grant::Nothing,
            answer: Answer::StreamState,
        },
        // The stream CAN take a record, so what refused the write is the destination service's own
        // authorization answer, and that is what the refusal states.
        Row {
            case: "a ready stream under a role carrying no permissions document",
            name: "ready-and-ungranted",
            stream: Stream::Ready,
            grant: Grant::Nothing,
            answer: Answer::AuthorizationNothingAllows,
        },
        Row {
            case: "a ready stream under a role allowed the write on it",
            name: "ready-and-granted",
            stream: Stream::Ready,
            grant: Grant::TheWrite,
            answer: Answer::Configured,
        },
    ]
}

/// The role and log group a row is driven with, and the name of the stream it delivers to.
/// Everything except the state that stream is left in, which is arranged immediately before the
/// put.
async fn arrange(aws: &Emulator, row: &Row) -> (String, String) {
    let case = row.case;
    let stream = format!("stream-{}", row.name);
    let group = format!("/aws/emulator/{}", row.name);
    aws.iam_ok(
        case,
        "CreateRole",
        &[
            ("RoleName", row.name.to_string()),
            ("AssumeRolePolicyDocument", trust()),
        ],
    )
    .await;
    if row.grant == Grant::TheWrite {
        aws.iam_ok(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", row.name.to_string()),
                ("PolicyName", "delivery".to_string()),
                (
                    "PolicyDocument",
                    identity_policy(&[("Allow", PUT_RECORD, stream_arn(&stream))]),
                ),
            ],
        )
        .await;
    }
    aws.logs_ok(case, "CreateLogGroup", &json!({"logGroupName": &group}))
        .await;
    (stream, group)
}

/// Leave the row's stream in the state the row names.
///
/// A state the clock owes is arranged with NOTHING between it and the put below, so the put arrives
/// while the stream still reports it; the test reads the status back and asserts it before putting,
/// so a row can never pass on a stream in another state than the one it is about. The one state
/// waited for is the stream being GONE, which is a condition the stream's own service reports.
async fn leave_in_state(aws: &Emulator, row: &Row, stream: &str) {
    let case = row.case;
    match row.stream {
        Stream::NeverCreated => {}
        Stream::Gone => {
            aws.active_stream(case, stream).await;
            aws.kinesis_ok(case, "DeleteStream", &json!({"StreamName": stream}))
                .await;
            let deadline = Instant::now() + SETTLE_DEADLINE;
            while described_status(aws, stream).await.is_some() {
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: expected the deleted stream {stream:?} to be reported gone"
                );
                tokio::time::sleep(LOOK_AGAIN).await;
            }
        }
        Stream::BeingCreated => {
            aws.kinesis_ok(
                case,
                "CreateStream",
                &json!({"StreamName": stream, "ShardCount": 1}),
            )
            .await;
            // A read of a stream's lifecycle answers once the transition the clock owes it has
            // fallen due, so the creation is armed a century out: the put below arrives while
            // the stream is still being created whatever the host's speed.
            aws.hold_stream_creating(case, stream);
        }
        Stream::BeingUpdated => {
            aws.active_stream(case, stream).await;
            aws.kinesis_ok(
                case,
                "UpdateShardCount",
                &json!({
                    "StreamName": stream,
                    "TargetShardCount": 2,
                    "ScalingType": "UNIFORM_SCALING",
                }),
            )
            .await;
        }
        Stream::Ready => {
            aws.active_stream(case, stream).await;
        }
    }
}

/// The `StreamStatus` the stream's own service reports for `stream`, and `None` where it answers
/// that it holds no such stream.
async fn described_status(aws: &Emulator, stream: &str) -> Option<String> {
    let (status, body) = aws
        .kinesis("DescribeStreamSummary", &json!({"StreamName": stream}))
        .await;
    if status != 200 {
        return None;
    }
    body["StreamDescriptionSummary"]["StreamStatus"]
        .as_str()
        .map(::std::string::ToString::to_string)
}

/// The whole message a row's refusal must carry, for the put against `stream` at `destination`.
fn expected_message(row: &Row, stream: &str, destination: &str) -> String {
    match row.answer {
        Answer::Configured => unreachable!("a served row is asserted against the stored filter"),
        Answer::StreamState => not_deliverable_stream_state(KINESIS),
        Answer::UndeliverableDestination => undeliverable_absent_stream(stream),
        Answer::AuthorizationNothingAllows => undeliverable(
            KINESIS,
            row.name,
            PUT_RECORD,
            destination,
            &no_identity_policy_allows(PUT_RECORD),
        ),
    }
}

/// RULE: the refusal states the condition the probe found — the stream's own state where the stream
/// could not take the record, the destination where its service holds no such resource, and the
/// authorization answer where the write itself was refused — and a refused put stores no filter.
#[tokio::test]
async fn the_refusal_states_the_stream_s_state_only_where_the_stream_could_not_take_the_record() {
    let aws = Emulator::new();
    for row in rows() {
        let case = row.case;
        let (stream, group) = arrange(&aws, &row).await;
        leave_in_state(&aws, &row, &stream).await;
        let reported = described_status(&aws, &stream).await;
        assert_eq!(
            reported.as_deref(),
            row.stream.reported(),
            "case {case:?}: this case is about a stream its own service reports as {:?}, and it \
             reports {reported:?}",
            row.stream.reported()
        );
        let destination = stream_arn(&stream);

        let (status, body) = aws
            .logs(
                "PutSubscriptionFilter",
                &json!({
                    "logGroupName": &group,
                    "filterName": FILTER,
                    "filterPattern": PATTERN,
                    "destinationArn": &destination,
                    "roleArn": role_arn(row.name),
                }),
            )
            .await;

        if row.answer == Answer::Configured {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the put to be served, got {status} {body}"
            );
            let held = aws.held_filters(case, &group).await;
            assert_eq!(
                (
                    held.len(),
                    held.first()
                        .and_then(|filter| filter["destinationArn"].as_str()),
                ),
                (1, Some(destination.as_str())),
                "case {case:?}: the group holds the filter the put configured, got {held:?}"
            );
            continue;
        }

        let expected = expected_message(&row, &stream, &destination);
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                body["message"].as_str().unwrap_or_default(),
            ),
            (400, INVALID_PARAMETER, expected.as_str()),
            "case {case:?}: expected 400 {INVALID_PARAMETER} {expected:?}, got {status} {body}"
        );
        let held: Vec<Value> = aws.held_filters(case, &group).await;
        assert!(
            held.is_empty(),
            "case {case:?}: a refused put stores no filter, got {held:?}"
        );
    }
}

/// RULE, the other way round: the stream-state sentence is the answer a LOOK AGAIN resolves. The
/// identical configuration that was refused while its stream was still being created is served once
/// that stream reports itself ready, and the filter is then stored — so the sentence sends a client
/// to a condition that passes, never to a grant it would have to change.
#[tokio::test]
async fn the_same_configuration_is_served_once_the_stream_reports_itself_ready() {
    let case = "the same put while the stream is being created and once it is ready";
    let aws = Emulator::new();
    let name = "settles";
    let stream = format!("stream-{name}");
    let group = format!("/aws/emulator/{name}");
    let row = Row {
        case,
        name,
        stream: Stream::BeingCreated,
        grant: Grant::TheWrite,
        answer: Answer::StreamState,
    };
    arrange(&aws, &row).await;

    // Created with nothing between the create and the put, so the put arrives while the stream
    // still reports the status its create left it in — the creation armed a century out, so the
    // read a client polls with cannot settle it first.
    aws.kinesis_ok(
        case,
        "CreateStream",
        &json!({"StreamName": &stream, "ShardCount": 1}),
    )
    .await;
    aws.hold_stream_creating(case, &stream);
    let reported = described_status(&aws, &stream).await;
    assert_eq!(
        reported.as_deref(),
        Some(STREAM_CREATING),
        "case {case:?}: this case is about a stream still being created, and it reports \
         {reported:?}"
    );
    let destination = stream_arn(&stream);
    let put = json!({
        "logGroupName": &group,
        "filterName": FILTER,
        "filterPattern": PATTERN,
        "destinationArn": &destination,
        "roleArn": role_arn(name),
    });

    let (status, body) = aws.logs("PutSubscriptionFilter", &put).await;
    let expected = not_deliverable_stream_state(KINESIS);
    assert_eq!(
        (
            status,
            error_code(&body).as_str(),
            body["message"].as_str().unwrap_or_default(),
        ),
        (400, INVALID_PARAMETER, expected.as_str()),
        "case {case:?}: expected 400 {INVALID_PARAMETER} {expected:?}, got {status} {body}"
    );
    assert!(
        aws.held_filters(case, &group).await.is_empty(),
        "case {case:?}: the refused put stores no filter"
    );

    // The CONDITION is what is waited for: the creation is made due, as the clock makes it once
    // its span has passed, and the stream then reports the status it takes records in — the
    // identical put is served.
    aws.settle_stream_creation(case, &stream);
    aws.await_active_stream(case, &stream).await;
    let (status, body) = aws.logs("PutSubscriptionFilter", &put).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the identical put to be served once the stream is ready, got \
         {status} {body}"
    );
    let held = aws.held_filters(case, &group).await;
    assert_eq!(
        (
            held.len(),
            held.first()
                .and_then(|filter| filter["destinationArn"].as_str()),
        ),
        (1, Some(destination.as_str())),
        "case {case:?}: the group holds the filter the served put configured, got {held:?}"
    );
}
