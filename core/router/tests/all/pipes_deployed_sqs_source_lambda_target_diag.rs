// SPDX-License-Identifier: CC0-1.0

//! The CloudFormation-declared pipe of
//! [`crate::cfn_declared_pipe_delivers_to_a_long_polling_consumer`], driven against the emulator
//! a client STARTS: the built binary, on its own port, with request authentication on, reached
//! over TLS with SigV4-signed calls.
//!
//! RULE: **a template-provisioned `AWS::Pipes::Pipe` with an Amazon SQS source and a Lambda
//! target delivers its source record to that target — whose own effect is what a client observes
//! — and the delivery is handed to a consumer whose `ReceiveMessage` long poll of the
//! destination was ALREADY IN FLIGHT before the record was sent; and that holds on the emulator
//! as it is STARTED, not only on a router a test assembles in its own process.**
//!
//! The in-process suite spans what the rule generalises over (the reading the consumer does, the
//! count of records moved, and the permission differential beside it in
//! [`crate::cfn_pipes_missing_role_differential`]). The emulator a client runs is a different
//! configuration of the same code: the credentials are verified, each call arrives over its own
//! TLS connection, and the pipe's own poll, its target invocation and the handler's own SDK call
//! are all made on the binary's own multi-thread runtime. This suite is the one that pins the
//! long poll THERE — a client's read standing open across the whole of the deployment's own
//! delivery — because a delivery only a read begun afterwards can see is a failure a client sees
//! and no suite reports.
//!
//! And beside it, the PERMISSION DIFFERENTIAL the same scenario is graded by, on the same started
//! emulator: **a pipe whose execution role — written through IAM's own `CreateRole` and
//! `PutRolePolicy`, which is how a client grants one outside a template — grants only a source
//! call that does NOT take the records (`sqs:GetQueueAttributes`) is still accepted by
//! `CreatePipe`, comes to rest in a startup state `DescribePipe` reports, invokes its target zero
//! times, and leaves its record AVAILABLE for retrieval on its own source with nothing in
//! flight.** The withheld leg is graded against the DELIVERING one and never on its own:
//! "nothing arrived" means "correctly withheld" only once something else arrived through the same
//! wiring. [`crate::cfn_pipes_missing_role_differential`] drives that differential in a test's own
//! process off a role the TEMPLATE declared; the axes new here are the role written through the
//! IAM API and the started binary it is all driven against.
//!
//! ONE started emulator and ONE deployment serve both legs, because starting the binary costs what
//! starting the emulator costs.
//!
//! Nothing here invokes a function: the only data-plane calls are the `SendMessage`s that put a
//! record on a source queue and the reads of the queues. Every body read back off a result queue
//! was sent by the handler's own `boto3` call out of the batch the pipe handed it. Every assertion
//! quotes the emulator's own log, which is where a delivery that could not be made says so — on a
//! started binary that log is the only account of what the pipe's own task did, so this is the leg
//! a non-delivery is DIAGNOSED from.
//!
//! Every wait is on a CONDITION with a generous deadline, and nothing asserts on elapsed time.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

// The declaration, the states a pipe rests in, the attributes a queue is read by and the window a
// leg that expects nothing is watched for are the in-process suite's own: one spelling of each, so
// the two configurations of this scenario cannot drift apart on what they drive or expect.
use crate::cfn_declared_pipe_delivers_to_a_long_polling_consumer::{
    template, AVAILABLE, IN_FLIGHT, QUIET, RUNNING, TERMINAL_STARTUP_STATES,
};
use crate::cfn_deployed_pipeline_on_a_started_emulator::{deployed, output, Started};
use crate::query_wire::element;

/// The API version IAM's own awsQuery wire takes (`iam`'s model).
const IAM_VERSION: &str = "2010-05-08";

/// How long the deployment, the pipe's own settling and the delivery are given. Every step is
/// owed by the CLOCK, so each wait is on the CONDITION — looked for again until it holds — and
/// this bound is generous slack whose only job is that the wait TERMINATES.
const SETTLE: Duration = Duration::from_secs(120);

/// How often the pipe is looked at again while waiting for it to settle.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// The `WaitTimeSeconds` the consumer's read waits for a record with: "The duration (in seconds)
/// for which the call waits for a message to arrive in the queue before returning. If a message
/// is available, the call returns sooner than WaitTimeSeconds"
/// (`ReceiveMessageRequest$WaitTimeSeconds`).
const LONG_POLL_SECONDS: i32 = 5;

/// One Amazon SQS call over its `awsJson1.0` wire, as its status and parsed body.
fn sqs(emulator: &Started, operation: &str, body: &Value) -> (u16, Value) {
    let (status, text) = emulator.rpc(
        "sqs",
        &format!("AmazonSQS.{operation}"),
        "application/x-amz-json-1.0",
        body,
    );
    let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::String(text));
    (status, parsed)
}

/// The `marker` of every body the queue at `url` hands over now, each message DELETED as it is
/// read, which is what a client draining a queue does.
fn drained(emulator: &Started, case: &str, url: &str, wait: Option<i32>) -> Vec<String> {
    let mut request = json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 });
    if let Some(wait) = wait {
        request["WaitTimeSeconds"] = json!(wait);
    }
    let (status, answered) = sqs(emulator, "ReceiveMessage", &request);
    assert_eq!(
        status, 200,
        "case {case:?}: ReceiveMessage({url:?}) answered {status} {answered}"
    );
    let mut markers = Vec::new();
    for message in answered["Messages"].as_array().cloned().unwrap_or_default() {
        if let Some(marker) = message["Body"]
            .as_str()
            .and_then(|body| serde_json::from_str::<Value>(body).ok())
            .and_then(|body| body["marker"].as_str().map(str::to_string))
        {
            markers.push(marker);
        }
        let (status, deleted) = sqs(
            emulator,
            "DeleteMessage",
            &json!({
                "QueueUrl": url,
                "ReceiptHandle": message["ReceiptHandle"].as_str().unwrap_or_default(),
            }),
        );
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteMessage({url:?}) answered {status} {deleted}"
        );
    }
    markers
}

/// The `CurrentState` and `StateReason` the pipe `name` reports now.
fn pipe_state(emulator: &Started, case: &str, name: &str) -> (String, String) {
    let (status, body) = emulator.call("pipes", "GET", &format!("/v1/pipes/{name}"), &[], Vec::new());
    assert_eq!(
        status, 200,
        "case {case:?}: DescribePipe({name:?}) answered {status} {body}"
    );
    let described: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    (
        described["CurrentState"].as_str().unwrap_or_default().to_string(),
        described["StateReason"].as_str().unwrap_or_default().to_string(),
    )
}

/// RULE: on the emulator a client starts, the declared pipe takes the record from its Amazon SQS
/// source and invokes its Lambda target with it, and the marker the handler forwards is handed to
/// the consumer whose long poll of the result queue was already in flight when the record was
/// sent; and the pipe created beside it over the same deployment's resources, acting as a role
/// IAM's own calls put in force that grants only the source call which does NOT take the records,
/// is accepted, rests in a startup state, forwards nothing, and leaves its record available on its
/// own source.
///
/// ONE started emulator and ONE deployment serve both legs, because starting the binary costs what
/// starting the emulator costs — and the withheld leg is only readable against the delivery.
#[test]
fn a_started_emulators_declared_pipe_delivers_and_its_under_permissioned_sibling_withholds() {
    let case = "the declared pipe and its under-permissioned sibling on a started emulator";
    let emulator = Arc::new(Started::start());
    let prefix = "pipes-declared-waiting-poll";
    let stack = format!("{prefix}-stack");

    // The deploy-and-settle walk is the shared harness's, which states the `CAPABILITY_IAM` this
    // template's roles need and waits for a terminal `StackStatus`.
    let outputs = deployed(&emulator, case, &stack, &template(prefix));
    let source = output(&outputs, case, "SourceQueueGoodUrl");
    let result = output(&outputs, case, "ResultQueueGoodUrl");
    let pipe = output(&outputs, case, "PipeGoodName");
    let bad_source_url = output(&outputs, case, "SourceQueueBadUrl");
    let bad_source_arn = output(&outputs, case, "SourceQueueBadArn");
    let bad_result = output(&outputs, case, "ResultQueueBadUrl");
    let bad_target = output(&outputs, case, "ForwarderFunctionBadArn");

    // The declaration's pipe is the one EventBridge Pipes reports, under the name the stack
    // published for it, resting in the state a pipe polls in.
    let giving_up_at = Instant::now() + SETTLE;
    let mut reported = pipe_state(&emulator, case, &pipe);
    while reported.0 != RUNNING && Instant::now() < giving_up_at {
        std::thread::sleep(LOOK_AGAIN);
        reported = pipe_state(&emulator, case, &pipe);
    }
    assert_eq!(
        reported.0, RUNNING,
        "case {case:?}: expected the declared pipe {pipe:?} {RUNNING}, it reports {:?} ({:?}); \
         the log:\n{}",
        reported.0,
        reported.1,
        emulator.log()
    );

    // The consumer the scenario runs: a long poll of the result queue, deleting what it reads,
    // begun BEFORE the record is sent — so the delivery lands while a read of it is in flight.
    let marker = format!("{prefix}-marker");
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let watching = Arc::clone(&seen);
    let watcher_emulator = Arc::clone(&emulator);
    let watcher_result = result.clone();
    let watched_for = format!("{prefix}-marker");
    let watcher = std::thread::spawn(move || {
        let giving_up_at = Instant::now() + SETTLE;
        while Instant::now() < giving_up_at {
            let read = drained(
                &watcher_emulator,
                "the waiting consumer",
                &watcher_result,
                Some(LONG_POLL_SECONDS),
            );
            let mut collected = watching.lock().expect("the record of what was read");
            collected.extend(read);
            if collected.contains(&watched_for) {
                return;
            }
        }
    });

    let (status, sent) = sqs(
        &emulator,
        "SendMessage",
        &json!({
            "QueueUrl": source,
            "MessageBody": json!({ "marker": marker }).to_string(),
        }),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: SendMessage({source:?}) answered {status} {sent}"
    );
    watcher.join().expect("the consumer thread runs to completion");

    let read_by_the_waiting_consumer = seen.lock().expect("the record of what was read").clone();
    assert!(
        read_by_the_waiting_consumer.contains(&marker),
        "case {case:?}: expected the pipe to invoke its target with the record, whose handler \
         forwards {marker:?}; the waiting consumer read {read_by_the_waiting_consumer:?}; the \
         log:\n{}",
        emulator.log()
    );

    // That delivery is the gate the WITHHELD leg is read against: the pipe created now over the
    // same deployment's resources, acting as a role IAM's own calls put in force, may read its
    // source's attributes and invoke its target, and may not take the source's records. Nothing
    // about that role makes `CreatePipe` fail.
    let bad_role = role_granting(
        &emulator,
        case,
        &format!("{prefix}-pipe-role"),
        &json!([
            {
                "Effect": "Allow",
                "Action": "sqs:GetQueueAttributes",
                "Resource": bad_source_arn,
            },
            {
                "Effect": "Allow",
                "Action": "lambda:InvokeFunction",
                "Resource": bad_target,
            },
        ]),
    );
    let bad_pipe = format!("{prefix}-bad-pipe");
    let (status, created) = emulator.call(
        "pipes",
        "POST",
        &format!("/v1/pipes/{bad_pipe}"),
        &[("content-type", "application/json")],
        json!({
            "RoleArn": bad_role,
            "Source": bad_source_arn,
            "SourceParameters": { "SqsQueueParameters": { "BatchSize": 1 } },
            "Target": bad_target,
            "TargetParameters": {
                "LambdaFunctionParameters": { "InvocationType": "REQUEST_RESPONSE" },
            },
        })
        .to_string()
        .into_bytes(),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: CreatePipe({bad_pipe:?}) must be accepted, got {status} with {created}"
    );
    let (bad_state, bad_reason) = settled_pipe(&emulator, case, &bad_pipe, &TERMINAL_STARTUP_STATES);
    assert!(
        TERMINAL_STARTUP_STATES.contains(&bad_state.as_str()),
        "case {case:?}: expected {bad_pipe:?} to rest in one of {TERMINAL_STARTUP_STATES:?}, it \
         reports {bad_state:?} ({bad_reason:?}); the log:\n{}",
        emulator.log()
    );

    // Its record is never forwarded, however long its result queue is watched.
    let bad_marker = format!("{prefix}-bad");
    send(&emulator, case, &bad_source_url, &bad_marker);
    let watching_until = Instant::now() + QUIET;
    let mut forwarded: Vec<String> = Vec::new();
    while Instant::now() < watching_until {
        forwarded.extend(drained(&emulator, case, &bad_result, None));
        std::thread::sleep(LOOK_AGAIN);
    }
    assert!(
        !forwarded.contains(&bad_marker),
        "case {case:?}: expected no invocation for the pipe that may not take its source's \
         records, its result queue handed over {forwarded:?}; the log:\n{}",
        emulator.log()
    );

    // And the record is still AVAILABLE on its source with nothing in flight, which is what says
    // the queue can still hand it to another consumer — and then it does.
    let available = counted(&emulator, case, &bad_source_url, AVAILABLE);
    let in_flight = counted(&emulator, case, &bad_source_url, IN_FLIGHT);
    assert_eq!(
        (available, in_flight),
        (1, 0),
        "case {case:?}: expected the record still available on the under-permissioned source with \
         nothing in flight, got {AVAILABLE}={available} {IN_FLIGHT}={in_flight}; the log:\n{}",
        emulator.log()
    );
    let waiting = drained(&emulator, case, &bad_source_url, None);
    assert!(
        waiting.contains(&bad_marker),
        "case {case:?}: expected the source to hand {bad_marker:?} to another consumer, its \
         receive answered {waiting:?}; the log:\n{}",
        emulator.log()
    );
}

/// Put one record carrying `marker` on the queue at `url`.
fn send(emulator: &Started, case: &str, url: &str, marker: &str) {
    let (status, sent) = sqs(
        emulator,
        "SendMessage",
        &json!({
            "QueueUrl": url,
            "MessageBody": json!({ "marker": marker }).to_string(),
        }),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: SendMessage({url:?}) answered {status} {sent}"
    );
}

/// What the queue at `url` reports for `attribute`, or -1 for an answer carrying none.
fn counted(emulator: &Started, case: &str, url: &str, attribute: &str) -> i64 {
    let (status, answered) = sqs(
        emulator,
        "GetQueueAttributes",
        &json!({ "QueueUrl": url, "AttributeNames": [attribute] }),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: GetQueueAttributes({url:?}) answered {status} {answered}"
    );
    answered["Attributes"][attribute]
        .as_str()
        .unwrap_or_default()
        .parse()
        .unwrap_or(-1)
}

/// Wait until the pipe `name` rests in one of `wanted` and answer what it then reports.
fn settled_pipe(
    emulator: &Started,
    case: &str,
    name: &str,
    wanted: &[&str],
) -> (String, String) {
    let giving_up_at = Instant::now() + SETTLE;
    loop {
        let reported = pipe_state(emulator, case, name);
        if wanted.contains(&reported.0.as_str()) || Instant::now() >= giving_up_at {
            return reported;
        }
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// A role trusting EventBridge Pipes, written the way a client that is not deploying a template
/// writes one — IAM's own `CreateRole` — carrying `statements` as its one inline policy through
/// IAM's own `PutRolePolicy`. Answers the ARN IAM minted for it, which is what a pipe names.
fn role_granting(emulator: &Started, case: &str, name: &str, statements: &Value) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "pipes.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, created) = emulator.form_call(
        "iam",
        IAM_VERSION,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
    );
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole({name:?}) answered {status} with {created}"
    );
    let document = json!({ "Version": "2012-10-17", "Statement": statements }).to_string();
    let (status, granted) = emulator.form_call(
        "iam",
        IAM_VERSION,
        "PutRolePolicy",
        &[
            ("RoleName", name),
            ("PolicyName", "look-but-do-not-take"),
            ("PolicyDocument", &document),
        ],
    );
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy({name:?}) answered {status} with {granted}"
    );
    element(&created, "Arn")
}
