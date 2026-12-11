// SPDX-License-Identifier: CC0-1.0

//! The POISONED JOB an in-guest worker cannot do: what it writes, what it leaves on the queue,
//! and where the queue sends the message afterwards — driven end to end with Systems Manager,
//! Amazon EC2, IAM, Amazon SQS and Amazon S3 on one engine.
//!
//! RULE under test: A WORKER'S JOB IS DONE ONLY WHERE EVERY STEP OF IT WAS — so a job whose
//! input object is not there leaves NO result object under the output prefix and its message
//! undeleted, while the jobs whose input is there each leave exactly the result the worker
//! computed; and a message handed over as many times as the queue's `RedrivePolicy` allows is
//! moved to the dead-letter queue it names ("the dead-letter queue of a source queue is a queue
//! to which Amazon SQS moves messages that can't be processed successfully",
//! `QueueAttributeName$RedrivePolicy`) rather than delivered again.
//!
//! WHY IT MATTERS: this is the whole contract a client depends on when it ships a worker to a
//! machine it can only reach from inside the VPC. Each half of it is a NEGATIVE guarantee — no
//! partial result for a job that failed, no silent consumption of a message nothing could
//! process — and neither is observable unless the worker really runs, its reads and writes are
//! really the account's, and the queue really redrives.
//!
//! Every call goes through a front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, the instance over EC2's `ec2Query` wire,
//! its role and instance profile over IAM's `awsQuery` wire, the queues and their messages over
//! Amazon SQS's `awsJson1_0` wire and the objects over Amazon S3's `restXml` wire. The node is
//! the managed node the launched instance became (`tests/all/ec2_instance_managed_nodes.rs`) and
//! the send and the read are the shared ones the sibling guest suites drive
//! (`tests/all/run_command_in_the_guest.rs`).
//!
//! The jobs span what the rule generalises over: one whose input object is there, a second one
//! of its own, and one whose input key holds nothing — so what the worker did for one job is
//! told apart from what it did for another, and the result objects are compared against the
//! answer this suite computes itself rather than against anything the guest reported.
//!
//! Nothing here sleeps for a span or asserts on elapsed time: every condition is LOOKED FOR
//! AGAIN until it holds or a generous deadline passes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sha2::Digest;

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{finish_due, finished, send};

/// The bucket the jobs' inputs are read from and their results written to.
const BUCKET: &str = "guest-worker-poison-bucket";

/// The XML namespace a client puts on an Amazon S3 request payload.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The prefix the worker writes one result object per job under, and the one the jobs' inputs
/// are read from.
const OUTPUT_PREFIX: &str = "out/";
const INPUT_PREFIX: &str = "in/";

/// How many times the source queue hands one message over before it moves it to the
/// dead-letter queue ("maxReceiveCount – the number of times a message is delivered to the
/// source queue before being moved to the dead-letter queue", `QueueAttributeName$RedrivePolicy`).
const MAX_RECEIVE_COUNT: u32 = 2;

/// How long the source queue holds a handed-over message invisible, as a client that drives a
/// worker configures it (`QueueAttributeName$VisibilityTimeout`). The worker gives a message it
/// could not do back at once rather than waiting this out.
const VISIBILITY_TIMEOUT: u32 = 30;

/// How many passes over the queue the worker's loop makes: enough that the poisoned message is
/// handed over every time the queue may hand it over and the pass after that finds it gone.
const WORKER_PASSES: u32 = MAX_RECEIVE_COUNT + 2;

/// How long one pass asks the service to wait for a message, which is a short wait because the
/// messages are already on the queue when the worker runs.
const POLL_SECONDS: u32 = 2;

/// How long a condition another component's clock owes is looked for. Generous on purpose:
/// nothing asserts on elapsed time.
const DEADLINE: Duration = Duration::from_secs(120);

/// How often it is looked for again. Not a bound on anything.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// One WELL-FORMED job the check queues: its name, and the bytes the key its input is read
/// from holds. The poisoned job has no such key at all, which is the only way it differs.
struct Job {
    name: &'static str,
    input: String,
}

/// Launch an instance that becomes a managed node, running as a role that may read and write the
/// bucket and work the queues, and answer its id.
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
                ("PolicyName", "guest-worker-poison"),
                (
                    "PolicyDocument",
                    &json!({
                        "Version": "2012-10-17",
                        "Statement": [
                            {
                                "Effect": "Allow",
                                "Action": ["s3:GetObject", "s3:PutObject"],
                                "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
                            },
                            {
                                "Effect": "Allow",
                                "Action": ["s3:ListBucket"],
                                "Resource": format!("arn:aws:s3:::{BUCKET}"),
                            },
                            {
                                "Effect": "Allow",
                                "Action": [
                                    "sqs:ReceiveMessage",
                                    "sqs:DeleteMessage",
                                    "sqs:ChangeMessageVisibility",
                                ],
                                "Resource": "arn:aws:sqs:*:*:*",
                            },
                        ],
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

/// Create the bucket the jobs are read from and written to, with versioning enabled the way a
/// client that wants one version per result object has it.
async fn bucket(emulator: &Emulator, case: &str) {
    let location = format!(
        "<CreateBucketConfiguration xmlns=\"{S3_XMLNS}\">\
         <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
    );
    let (status, body) = emulator
        .s3("PUT", &format!("/{BUCKET}"), &location, "application/xml")
        .await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: CreateBucket must be served, got {status}: {body}"
    );
    let versioning = format!(
        "<VersioningConfiguration xmlns=\"{S3_XMLNS}\"><Status>Enabled</Status>\
         </VersioningConfiguration>"
    );
    let (status, body) = emulator
        .s3(
            "PUT",
            &format!("/{BUCKET}?versioning"),
            &versioning,
            "application/xml",
        )
        .await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: PutBucketVersioning must be served, got {status}: {body}"
    );
}

/// Store `contents` under `key`.
async fn store(emulator: &Emulator, case: &str, key: &str, contents: &str) {
    let (status, body) = emulator
        .s3(
            "PUT",
            &format!("/{BUCKET}/{key}"),
            contents,
            "application/octet-stream",
        )
        .await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: the input object {key} must be stored, got {status}: {body}"
    );
}

/// Create the queue `name` with `attributes` and answer its URL.
async fn queue(emulator: &Emulator, case: &str, name: &str, attributes: Value) -> String {
    let created = emulator
        .sqs(
            case,
            "CreateQueue",
            &json!({"QueueName": name, "Attributes": attributes}),
        )
        .await;
    created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateQueue must answer a URL: {created}"))
        .to_string()
}

/// The ARN of the queue `url` names, which is what a redrive policy names its target by.
async fn queue_arn(emulator: &Emulator, case: &str, url: &str) -> String {
    let read = emulator
        .sqs(
            case,
            "GetQueueAttributes",
            &json!({"QueueUrl": url, "AttributeNames": ["QueueArn"]}),
        )
        .await;
    read["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the queue must report its ARN: {read}"))
        .to_string()
}

/// The WORKER the script ships to the guest: a program that makes several passes over the
/// queue and, for each message it is handed, reads the job's input object, writes ONE result
/// object for it and deletes the message — and for a job whose input is not there writes
/// nothing at all, leaves the message undeleted and gives it straight back to the queue.
///
/// It reports one line of its own: which jobs it did and which it refused, for the client to
/// parse.
fn worker_script(url: &str) -> Vec<String> {
    let mut lines = vec!["set -e".to_string(), "python3 - <<'PY'".to_string()];
    lines.extend([
        "import hashlib".to_string(),
        "import json".to_string(),
        "import boto3".to_string(),
        format!("QUEUE = {url:?}"),
        format!("BUCKET = {BUCKET:?}"),
        format!("OUTPUT = {OUTPUT_PREFIX:?}"),
        format!("PASSES = {WORKER_PASSES}"),
        format!("WAIT = {POLL_SECONDS}"),
        "objects = boto3.client('s3')".to_string(),
        "queues = boto3.client('sqs')".to_string(),
        "done = []".to_string(),
        "refused = []".to_string(),
        "for _ in range(PASSES):".to_string(),
        "    answered = queues.receive_message(".to_string(),
        "        QueueUrl=QUEUE, WaitTimeSeconds=WAIT, MaxNumberOfMessages=10)".to_string(),
        "    for message in answered.get('Messages', []):".to_string(),
        "        job = json.loads(message['Body'])".to_string(),
        "        handle = message['ReceiptHandle']".to_string(),
        "        try:".to_string(),
        "            read = objects.get_object(Bucket=BUCKET, Key=job['input_key'])".to_string(),
        "        except Exception as error:".to_string(),
        "            answer = getattr(error, 'response', None) or {}".to_string(),
        "            detail = answer.get('Error') or {}".to_string(),
        "            refused.append({'job': job['job'], 'code': detail.get('Code')})".to_string(),
        // The job was not done, so the message is NOT deleted: it goes straight back to the
        // queue for the next consumer, which is what a worker that cannot do a job does.
        "            queues.change_message_visibility(".to_string(),
        "                QueueUrl=QUEUE, ReceiptHandle=handle, VisibilityTimeout=0)".to_string(),
        "            continue".to_string(),
        "        held = read['Body'].read()".to_string(),
        "        digest = hashlib.sha256(held + job['salt'].encode()).hexdigest()".to_string(),
        "        body = 'sha256=' + digest + ' bytes=' + str(len(held) + len(job['salt']))"
            .to_string(),
        "        objects.put_object(".to_string(),
        "            Bucket=BUCKET, Key=OUTPUT + job['job'] + '.out',".to_string(),
        "            Body=body.encode(), IfNoneMatch='*')".to_string(),
        "        queues.delete_message(QueueUrl=QUEUE, ReceiptHandle=handle)".to_string(),
        "        done.append(job['job'])".to_string(),
        "print(json.dumps({'done': done, 'refused': refused}))".to_string(),
    ]);
    lines.push("PY".to_string());
    lines
}

/// Send the worker to the node, look at the invocation until it ends, and answer the document it
/// printed — asserting first that the invocation reports the guest's own success.
async fn worker_report(emulator: &Emulator, case: &str, instance: &str, url: &str) -> Value {
    let script = worker_script(url);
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
        "case {case:?}: expected the worker to run to its end in the guest, got {answered}"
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

/// The keys the bucket holds under `prefix`, as a client lists them.
async fn keys_under(emulator: &Emulator, case: &str, prefix: &str) -> Vec<String> {
    let (status, body) = emulator
        .s3(
            "GET",
            &format!("/{BUCKET}?list-type=2&prefix={prefix}"),
            "",
            "application/xml",
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the listing must be served, got {status}: {body}"
    );
    body.split("<Key>")
        .skip(1)
        .filter_map(|held| held.split("</Key>").next())
        .map(str::to_string)
        .collect()
}

/// The bytes the bucket holds under `key`, and `None` for a key it holds nothing under.
async fn stored(emulator: &Emulator, key: &str) -> Option<String> {
    let (status, body) = emulator
        .s3(
            "GET",
            &format!("/{BUCKET}/{key}"),
            "",
            "application/octet-stream",
        )
        .await;
    (status == 200).then_some(body)
}

/// The bodies a queue holds now, taken with one receive of this suite's own.
async fn on_the_queue(emulator: &Emulator, case: &str, url: &str) -> Vec<String> {
    let answered = emulator
        .sqs(
            case,
            "ReceiveMessage",
            &json!({"QueueUrl": url, "MaxNumberOfMessages": 10, "VisibilityTimeout": 0}),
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

/// RULE: the worker's result objects are exactly the jobs it could do, and the message of the
/// job it could not is moved to the dead-letter queue once the source queue has handed it over
/// as many times as its redrive policy allows.
#[tokio::test]
async fn a_poisoned_job_leaves_no_result_object_and_lands_on_the_dead_letter_queue() {
    let case = "a poisoned job beside two well-formed ones";
    let emulator = Emulator::new();
    bucket(&emulator, case).await;
    let instance = node(&emulator, case, "guest-worker-poison-role").await;

    // The dead-letter queue the source queue names, and the source queue itself: a message it
    // has handed over as many times as it may goes to that queue instead of to a consumer.
    let dead_letter = queue(&emulator, case, "guest-worker-poison-dlq", json!({})).await;
    let target = queue_arn(&emulator, case, &dead_letter).await;
    let jobs_url = queue(
        &emulator,
        case,
        "guest-worker-poison-jobs",
        json!({
            "VisibilityTimeout": VISIBILITY_TIMEOUT.to_string(),
            "RedrivePolicy": json!({
                "deadLetterTargetArn": target,
                "maxReceiveCount": MAX_RECEIVE_COUNT.to_string(),
            })
            .to_string(),
        }),
    )
    .await;

    // Two jobs whose input objects are there, and one POISONED job whose input key holds
    // nothing — the only difference between them.
    let salt = "the-salt-the-message-carried";
    let well_formed = [
        Job {
            name: "good-00",
            input: "the bytes of the first job".to_string(),
        },
        Job {
            name: "good-01",
            input: "the bytes of the second job, which differ".to_string(),
        },
    ];
    for job in &well_formed {
        store(
            &emulator,
            case,
            &format!("{INPUT_PREFIX}{}", job.name),
            &job.input,
        )
        .await;
    }
    let poisoned = "poison-00";
    for (name, key) in well_formed
        .iter()
        .map(|job| (job.name, format!("{INPUT_PREFIX}{}", job.name)))
        .chain([(poisoned, format!("{INPUT_PREFIX}{poisoned}"))])
    {
        emulator
            .sqs(
                case,
                "SendMessage",
                &json!({
                    "QueueUrl": jobs_url,
                    "MessageBody": json!({
                        "job": name,
                        "input_key": key,
                        "salt": salt,
                    })
                    .to_string(),
                }),
            )
            .await;
    }

    let report = worker_report(&emulator, case, &instance, &jobs_url).await;

    // The worker did the jobs whose input was there and refused the one whose input was not,
    // naming the error Amazon S3 answered the read of a key holding nothing with.
    let done: Vec<&str> = report["done"]
        .as_array()
        .map(|done| done.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    for job in &well_formed {
        assert!(
            done.contains(&job.name),
            "case {case:?}: expected the worker to report {:?} done, got {report}",
            job.name
        );
    }
    assert!(
        !done.contains(&poisoned),
        "case {case:?}: the poisoned job must not be reported done, got {report}"
    );
    let refused: Vec<&str> = report["refused"]
        .as_array()
        .map(|refused| {
            refused
                .iter()
                .filter_map(|held| held["job"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        refused.contains(&poisoned),
        "case {case:?}: expected the worker to report the poisoned job refused, got {report}"
    );

    // ... the bucket holds ONE result object per job it did and NONE for the poisoned job, and
    // each result is the answer this suite computes itself over the input it stored.
    let mut expected: Vec<String> = well_formed
        .iter()
        .map(|job| format!("{OUTPUT_PREFIX}{}.out", job.name))
        .collect();
    expected.sort();
    let mut written = keys_under(&emulator, case, OUTPUT_PREFIX).await;
    written.sort();
    assert_eq!(
        written, expected,
        "case {case:?}: only the jobs the worker could do may have result objects, got \
         {written:?}"
    );
    for job in &well_formed {
        let digest = answer_for(&job.input, salt);
        assert_eq!(
            stored(&emulator, &format!("{OUTPUT_PREFIX}{}.out", job.name))
                .await
                .as_deref(),
            Some(digest.as_str()),
            "case {case:?}: expected the result object of {:?} to hold the answer computed over \
             the bytes the bucket holds and the salt the message carried",
            job.name
        );
    }

    // ... and the poisoned message is moved to the dead-letter queue: the worker never deleted
    // it, so the source queue hands it over until its redrive policy is spent and then sends it
    // there. A receive of the SOURCE queue is what the move falls due on, so the wait looks at
    // both.
    let deadline = Instant::now() + DEADLINE;
    loop {
        let redriven = on_the_queue(&emulator, case, &dead_letter).await;
        if redriven.iter().any(|body| body.contains(poisoned)) {
            break;
        }
        let left = on_the_queue(&emulator, case, &jobs_url).await;
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the poisoned message on the dead-letter queue, the \
             source queue holds {left:?} and the dead-letter queue {redriven:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    // ... and nothing of it is left on the source queue, which is what MOVED means.
    let left = on_the_queue(&emulator, case, &jobs_url).await;
    assert!(
        left.is_empty(),
        "case {case:?}: a message moved to the dead-letter queue is no longer on the source \
         queue, got {left:?}"
    );
}

/// The answer the worker's program computes for a job, computed here independently: the digest
/// of the input object's bytes followed by the salt the message carried, and how many bytes that
/// is.
fn answer_for(input: &str, salt: &str) -> String {
    let digest = ::sha2::Sha256::digest(format!("{input}{salt}").as_bytes());
    format!("sha256={digest:x} bytes={}", input.len() + salt.len())
}
