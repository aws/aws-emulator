// SPDX-License-Identifier: CC0-1.0

//! The POLL LOOP an in-guest worker program runs: an inline `python3` program that takes its
//! work off an Amazon SQS queue with the long poll the service documents, driven end to end
//! with Systems Manager, Amazon EC2, IAM and Amazon SQS on one engine.
//!
//! RULE under test: A COMMAND'S SCRIPT RUNS IN THE GUEST TO ITS END, INCLUDING THE WAITS ITS
//! PROGRAM ASKS ANOTHER SERVICE FOR — "the duration (in seconds) for which the call waits for a
//! message to arrive in the queue before returning" is up to twenty seconds
//! (`ReceiveMessage$WaitTimeSeconds`), and a worker asks for one such wait per pass — so an
//! invocation whose program polls several times reports the program's own line, `Success` and
//! `ResponseCode` 0, rather than a program this emulator stopped part way through its loop.
//!
//! WHY IT MATTERS: taking work off a queue is what a client ships to a machine it can only
//! reach from inside the VPC, and a worker is a LOOP. A bound shorter than a few of those waits
//! reports the worker as failed whatever it did, so neither what it wrote nor what it left on
//! the queue can be observed at all.
//!
//! Every call goes through a front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, the instance over EC2's `ec2Query` wire,
//! its role and instance profile over IAM's `awsQuery` wire, and the queue and its messages over
//! Amazon SQS's `awsJson1_0` wire. The node is the managed node the launched instance became
//! (`tests/all/ec2_instance_managed_nodes.rs`) and the send and the read are the shared ones the
//! sibling guest suites drive (`tests/all/run_command_in_the_guest.rs`).
//!
//! The rows differ along what the rule generalises over: HOW MANY passes the worker's loop makes
//! — one, which one wait covers, and several, whose waits together outlast any one of them — and
//! whether the queue had work on it for the loop to take.
//!
//! Nothing here sleeps for a span or asserts on elapsed time: the waits are the WORKER's own,
//! asked of the queue, and the invocation is LOOKED AT AGAIN until it reaches a terminal status.

use serde_json::{json, Value};

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{finish_due, finished, send};

/// The wait each pass of the worker asks the service for: the longest one a receive may ask for
/// ("Valid values: 1 to 20", `ReceiveMessage$WaitTimeSeconds`), which is what a worker written
/// as a poll loop asks for.
const LONG_POLL_SECONDS: u32 = 20;

/// Launch an instance that becomes a managed node, running as a role that may take messages off
/// the queues of this suite, and answer its id.
async fn node(emulator: &Emulator, case: &str, role: &str) -> String {
    let profile = emulator
        .profile(case, role, &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    emulator
        .iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", role),
                ("PolicyName", "guest-worker-poll-loop"),
                (
                    "PolicyDocument",
                    &json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": ["sqs:ReceiveMessage", "sqs:DeleteMessage"],
                            "Resource": "arn:aws:sqs:*:*:*",
                        }],
                    })
                    .to_string(),
                ),
            ],
        )
        .await;
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    let reported = emulator.nodes(case, REGION).await;
    assert!(
        reported.contains_key(&instance),
        "case {case:?}: the launched instance must become a managed node first, got {:?}",
        reported.keys().collect::<Vec<_>>()
    );
    instance
}

/// Create the queue `name` and answer its URL.
async fn queue(emulator: &Emulator, case: &str, name: &str) -> String {
    let created = emulator
        .sqs(case, "CreateQueue", &json!({"QueueName": name}))
        .await;
    created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateQueue must answer a URL: {created}"))
        .to_string()
}

/// The WORKER the script ships to the guest: an inline program that makes `rounds` passes over
/// the queue, each asking the service to wait for a message for as long as a receive may, takes
/// every message a pass hands it and deletes it, and prints one line of its own for the client
/// to parse.
fn worker_script(url: &str, rounds: u32) -> Vec<String> {
    let mut lines: Vec<String> = vec!["set -e".to_string(), "python3 - <<'PY'".to_string()];
    lines.extend([
        "import json".to_string(),
        "import boto3".to_string(),
        format!("QUEUE = {url:?}"),
        format!("ROUNDS = {rounds}"),
        format!("WAIT = {LONG_POLL_SECONDS}"),
        "client = boto3.client('sqs')".to_string(),
        "polls = 0".to_string(),
        "taken = []".to_string(),
        "while polls < ROUNDS:".to_string(),
        "    polls += 1".to_string(),
        "    answered = client.receive_message(".to_string(),
        "        QueueUrl=QUEUE, WaitTimeSeconds=WAIT, MaxNumberOfMessages=1)".to_string(),
        "    for message in answered.get('Messages', []):".to_string(),
        "        taken.append(message['Body'])".to_string(),
        "        client.delete_message(".to_string(),
        "            QueueUrl=QUEUE, ReceiptHandle=message['ReceiptHandle'])".to_string(),
        "print(json.dumps({'polls': polls, 'taken': taken}))".to_string(),
    ]);
    lines.push("PY".to_string());
    lines
}

/// Send the worker to the node, look at the invocation until it ends, and answer the document
/// the program printed — asserting first that the invocation reports the guest's own success.
async fn worker_report(
    emulator: &Emulator,
    case: &str,
    instance: &str,
    url: &str,
    rounds: u32,
) -> Value {
    let script = worker_script(url, rounds);
    let commands: Vec<&str> = script.iter().map(String::as_str).collect();
    let command_id = send(emulator, case, instance, &commands).await;
    finish_due(emulator, &command_id);
    let answered = finished(emulator, case, &command_id, instance).await;
    assert_eq!(
        (
            answered["Status"].as_str(),
            answered["ResponseCode"].as_i64(),
            answered["StandardErrorContent"].as_str(),
        ),
        (Some("Success"), Some(0), Some("")),
        "case {case:?}: expected the worker's {rounds} pass(es) to run to the end of the loop, \
         got {answered}"
    );
    let written = answered["StandardOutputContent"]
        .as_str()
        .unwrap_or_default();
    let line = written
        .lines()
        .rfind(|line| !line.trim().is_empty())
        .unwrap_or_default();
    serde_json::from_str(line).unwrap_or_else(|error| {
        panic!("case {case:?}: expected the worker's own JSON line, got {written:?}: {error}")
    })
}

/// What the queue holds now, read the way a client checks a worker really took its message:
/// the bodies a receive of this suite's own hands over.
async fn left_on_the_queue(emulator: &Emulator, case: &str, url: &str) -> Vec<String> {
    let answered = emulator
        .sqs(
            case,
            "ReceiveMessage",
            &json!({"QueueUrl": url, "MaxNumberOfMessages": 10}),
        )
        .await;
    answered["Messages"]
        .as_array()
        .map(|messages| {
            messages
                .iter()
                .map(|message| message["Body"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: a worker whose loop makes ONE pass — the row any single wait covers — runs to its end
/// and reports what that pass found, which is nothing on a queue with nothing on it.
#[tokio::test]
async fn a_worker_making_one_pass_over_an_empty_queue_runs_to_its_end() {
    let case = "one pass over an empty queue";
    let emulator = Emulator::new();
    let instance = node(&emulator, case, "guest-worker-one-pass-role").await;
    let url = queue(&emulator, case, "guest-worker-one-pass-queue").await;

    let report = worker_report(&emulator, case, &instance, &url, 1).await;
    assert_eq!(
        (report["polls"].as_u64(), report["taken"].as_array()),
        (Some(1), Some(&Vec::new())),
        "case {case:?}: expected the one pass to have been made and to have found nothing, got \
         {report}"
    );
}

/// RULE: a worker whose loop makes SEVERAL passes — whose waits together outlast any one of them
/// — runs to its end too: every pass is made, the message the queue held is taken by the first
/// of them, and the delete the worker made really removed it.
#[tokio::test]
async fn a_worker_whose_passes_outlast_one_long_poll_runs_to_its_end() {
    let case = "three passes over a queue holding one message";
    let emulator = Emulator::new();
    let instance = node(&emulator, case, "guest-worker-poll-loop-role").await;
    let url = queue(&emulator, case, "guest-worker-poll-loop-queue").await;
    let body = "{\"job\":\"the-one-job\"}";
    emulator
        .sqs(
            case,
            "SendMessage",
            &json!({"QueueUrl": url, "MessageBody": body}),
        )
        .await;

    let rounds = 3;
    let report = worker_report(&emulator, case, &instance, &url, rounds).await;
    assert_eq!(
        report["polls"].as_u64(),
        Some(u64::from(rounds)),
        "case {case:?}: expected every pass of the loop to have been made, got {report}"
    );
    assert_eq!(
        report["taken"]
            .as_array()
            .map(|taken| taken.iter().map(|body| body.as_str()).collect::<Vec<_>>()),
        Some(vec![Some(body)]),
        "case {case:?}: expected the worker to have taken the message the queue held, got \
         {report}"
    );
    // ... and the delete it made is the queue's own: nothing is left for the next consumer.
    let left = left_on_the_queue(&emulator, case, &url).await;
    assert!(
        left.is_empty(),
        "case {case:?}: expected the worker's delete to have removed the message it took, got \
         {left:?}"
    );
}
