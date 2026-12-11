// SPDX-License-Identifier: CC0-1.0

//! The CONDITIONAL WRITE a worker program makes inside a node's guest: `PutObject` carrying
//! `If-None-Match`, driven end to end with Systems Manager, Amazon EC2, IAM and Amazon S3 on one
//! engine.
//!
//! RULE under test: A CALL A PROGRAM MAKES INSIDE A GUEST IS THE CALL THE PROGRAM ASKED FOR,
//! CARRYING EVERY REQUEST MEMBER IT NAMED, AND WHAT IT COMES TO IS THE CALLED SERVICE'S OWN
//! DECISION. "Uploads the object only if the object key name does not already exist in the
//! bucket specified … Otherwise, Amazon S3 returns a 412 Precondition Failed error"
//! (`PutObjectRequest$IfNoneMatch`), so a program that claims a result key with
//! `If-None-Match: *` writes it where the key is free and is refused `PreconditionFailed` where
//! another writer has it — rather than having its call refused as one the guest cannot make,
//! which would leave the object unwritten whatever S3 would have decided.
//!
//! WHY IT MATTERS: a conditional write is how two workers draining one queue make each job's
//! result land exactly once under an at-least-once delivery. A member the guest dropped, or
//! refused the whole call for, would make every such worker write nothing, or write twice.
//!
//! Every call goes through a front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, the instance over EC2's `ec2Query` wire,
//! its role and instance profile over IAM's `awsQuery` wire, and the objects over Amazon S3's
//! `restXml` wire. The node is the managed node the launched instance became
//! (`tests/all/ec2_instance_managed_nodes.rs`) and the send and the read are the shared ones the
//! sibling guest suites drive (`tests/all/run_command_in_the_guest.rs`).
//!
//! The cases differ along what the rule generalises over: WHICH PROGRAM of the guest makes the
//! write — the interpreter's own AWS SDK and the `aws` command line the image ships, which is
//! how the same worker is written either way — whether the write names a condition at all,
//! whether the key it claims is free or already held, and whether the program reads a key that
//! holds nothing, which is the shape of a poisoned job whose input is not there.

use serde_json::{json, Value};

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{finish_due, finished, send};

/// The bucket the program writes its results into.
const BUCKET: &str = "guest-conditional-write-bucket";

/// The XML namespace a client puts on an Amazon S3 request payload.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The error code Amazon S3 refuses a write whose condition did not hold with: "412 Precondition
/// Failed" (`PutObjectRequest$IfNoneMatch`).
const PRECONDITION_FAILED: &str = "PreconditionFailed";

/// The error code it refuses a read of a key holding nothing with
/// (`smithy_query(query="shape",shape="NoSuchKey")`).
const NO_SUCH_KEY: &str = "NoSuchKey";

/// Launch an instance that becomes a managed node, running as a role that may read and write the
/// one bucket, and answer its id.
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
                ("PolicyName", "guest-conditional-write"),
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
                            // A caller the bucket's contents are listable by is answered that a
                            // key holds NOTHING, rather than being refused the read altogether,
                            // which is the other answer Amazon S3 gives a read of an absent key.
                            {
                                "Effect": "Allow",
                                "Action": ["s3:ListBucket"],
                                "Resource": format!("arn:aws:s3:::{BUCKET}"),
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

/// Create the bucket the program writes into.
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
}

/// The program the script ships to the guest: one labelled outcome per call it makes — a plain
/// write, a conditional write of a free key, the same conditional write once that key is held,
/// and a read of a key holding nothing — each caught, so the invocation reports what every call
/// came to rather than the first failure.
fn write_probe_script(free: &str, claimed: &str, missing: &str) -> Vec<String> {
    let mut lines = vec!["set -e".to_string(), "python3 - <<'PY'".to_string()];
    lines.extend([
        "import json".to_string(),
        "import boto3".to_string(),
        format!("BUCKET = {BUCKET:?}"),
        "client = boto3.client('s3')".to_string(),
        "report = {}".to_string(),
        "".to_string(),
        "def outcome(label, call):".to_string(),
        "    try:".to_string(),
        "        call()".to_string(),
        "        report[label] = {'served': True}".to_string(),
        "    except Exception as error:".to_string(),
        "        answered = getattr(error, 'response', None) or {}".to_string(),
        "        detail = answered.get('Error') or {}".to_string(),
        "        report[label] = {".to_string(),
        "            'served': False,".to_string(),
        "            'code': detail.get('Code'),".to_string(),
        "            'message': detail.get('Message') or str(error),".to_string(),
        "        }".to_string(),
        "".to_string(),
        format!(
            "outcome('plain', lambda: client.put_object(Bucket=BUCKET, Key={free:?}, \
             Body=b'written in the guest'))"
        ),
        format!(
            "outcome('claimed', lambda: client.put_object(Bucket=BUCKET, Key={claimed:?}, \
             Body=b'the first writer', IfNoneMatch='*'))"
        ),
        format!(
            "outcome('contended', lambda: client.put_object(Bucket=BUCKET, Key={claimed:?}, \
             Body=b'the second writer', IfNoneMatch='*'))"
        ),
        format!("outcome('absent', lambda: client.get_object(Bucket=BUCKET, Key={missing:?}))"),
        "print(json.dumps(report))".to_string(),
    ]);
    lines.push("PY".to_string());
    lines
}

/// Send the probe to the node, look at the invocation until it ends, and answer the document the
/// program printed — asserting first that the invocation reports the guest's own success, since
/// every call the program makes is one it caught.
async fn probe_report(emulator: &Emulator, case: &str, instance: &str, script: &[String]) -> Value {
    let commands: Vec<&str> = script.iter().map(String::as_str).collect();
    let command_id = send(emulator, case, instance, &commands).await;
    finish_due(emulator, &command_id);
    let answered = finished(emulator, case, &command_id, instance).await;
    assert_eq!(
        (
            answered["Status"].as_str(),
            answered["ResponseCode"].as_i64(),
        ),
        (Some("Success"), Some(0)),
        "case {case:?}: expected the probe program to run to its end, got {answered}"
    );
    let written = answered["StandardOutputContent"]
        .as_str()
        .unwrap_or_default();
    let line = written
        .lines()
        .rfind(|line| !line.trim().is_empty())
        .unwrap_or_default();
    serde_json::from_str(line).unwrap_or_else(|error| {
        panic!("case {case:?}: expected the probe's own JSON line, got {written:?}: {error}")
    })
}

/// The bytes Amazon S3 holds under `key`, and `None` for a key it holds nothing under.
async fn stored(emulator: &Emulator, key: &str) -> Option<String> {
    let (status, body) = emulator
        .s3("GET", &format!("/{BUCKET}/{key}"), "", "application/octet-stream")
        .await;
    (status == 200).then_some(body)
}

/// RULE: every member a guest program names on a write travels, and what the write comes to is
/// Amazon S3's own decision — so a conditional claim of a free key is stored, the same claim of a
/// key already held is refused `PreconditionFailed` and stores nothing, and a read of a key
/// holding nothing is refused `NoSuchKey`.
#[tokio::test]
async fn a_conditional_write_made_in_a_guest_is_decided_by_amazon_s3() {
    let case = "a worker claiming its result key";
    let emulator = Emulator::new();
    bucket(&emulator, case).await;
    let instance = node(&emulator, case, "guest-conditional-write-role").await;

    let free = "out/plain.txt";
    let claimed = "out/claimed.txt";
    let missing = "in/not-there";
    let script = write_probe_script(free, claimed, missing);
    let report = probe_report(&emulator, case, &instance, &script).await;

    // The plain write and the conditional claim of a FREE key are both carried out, and the
    // bytes each wrote are the bytes the bucket holds.
    for (label, key, expected) in [
        ("plain", free, "written in the guest"),
        ("claimed", claimed, "the first writer"),
    ] {
        assert_eq!(
            report[label]["served"].as_bool(),
            Some(true),
            "case {case:?}: expected the {label} write to be carried out, got {report}"
        );
        assert_eq!(
            stored(&emulator, key).await.as_deref(),
            Some(expected),
            "case {case:?}: expected the {label} write's bytes under {key:?}, got {report}"
        );
    }

    // ... the SAME claim of a key another writer already holds is refused by Amazon S3, and
    // stores nothing: the bytes under the key are still the first writer's.
    assert_eq!(
        (
            report["contended"]["served"].as_bool(),
            report["contended"]["code"].as_str(),
        ),
        (Some(false), Some(PRECONDITION_FAILED)),
        "case {case:?}: expected the contended claim to be refused by Amazon S3, got {report}"
    );
    assert_eq!(
        stored(&emulator, claimed).await.as_deref(),
        Some("the first writer"),
        "case {case:?}: expected the refused claim to have stored nothing, got {report}"
    );

    // ... and a read of a key holding nothing — the shape of a poisoned job, whose input is not
    // there — is refused the error Amazon S3 words for one, with nothing written for it.
    assert_eq!(
        (
            report["absent"]["served"].as_bool(),
            report["absent"]["code"].as_str(),
        ),
        (Some(false), Some(NO_SUCH_KEY)),
        "case {case:?}: expected the read of a key holding nothing to be refused, got {report}"
    );
    assert_eq!(
        stored(&emulator, missing).await,
        None,
        "case {case:?}: a refused read must leave the key holding nothing, got {report}"
    );
}

/// The status the `aws` command line answers when the service refused its request: "254 -- …
/// the service returned an error" (AWS CLI return codes), which is the status a worker written
/// as a shell-and-interpreter program branches on.
const CLI_SERVICE_ERROR: i64 = 254;

/// ... and the one it answers for a command it carried out: "0 -- Command was successful" (same
/// reference).
const CLI_SUCCEEDED: i64 = 0;

/// The program the second case ships: the SAME three writes, made through the `aws` COMMAND LINE
/// the image ships rather than through the interpreter's own SDK — the form a worker shipped to a
/// node is written in when it drives the CLI out of an interpreter
/// (`subprocess`), reporting each command's own exit status and the diagnostic it wrote.
fn command_line_probe_script(claimed: &str) -> Vec<String> {
    let mut lines = vec![
        "set -uo pipefail".to_string(),
        "printf 'the first writer' > /tmp/first".to_string(),
        "printf 'the second writer' > /tmp/second".to_string(),
        "python3 - <<'PY'".to_string(),
    ];
    lines.extend([
        "import json".to_string(),
        "import subprocess".to_string(),
        format!("BUCKET = {BUCKET:?}"),
        format!("KEY = {claimed:?}"),
        "".to_string(),
        "def aws(*args):".to_string(),
        "    return subprocess.run(['aws'] + list(args), capture_output=True, text=True)"
            .to_string(),
        "".to_string(),
        "report = {}".to_string(),
        "".to_string(),
        "def outcome(label, answered):".to_string(),
        "    report[label] = {'rc': answered.returncode,".to_string(),
        "                     'err': answered.stderr.strip()[-300:]}".to_string(),
        "".to_string(),
        "outcome('claimed', aws('s3api', 'put-object', '--bucket', BUCKET, '--key', KEY,"
            .to_string(),
        "                       '--body', '/tmp/first', '--if-none-match', '*'))".to_string(),
        "outcome('contended', aws('s3api', 'put-object', '--bucket', BUCKET, '--key', KEY,"
            .to_string(),
        "                         '--body', '/tmp/second', '--if-none-match', '*'))".to_string(),
        // What the key holds after that refusal, read back through the same command line: a
        // refused write stores nothing, so these are still the first writer's bytes.
        "outcome('read', aws('s3api', 'get-object', '--bucket', BUCKET, '--key', KEY,".to_string(),
        "                    '/tmp/held'))".to_string(),
        "with open('/tmp/held') as held:".to_string(),
        "    report['held'] = held.read()".to_string(),
        "outcome('unconditional', aws('s3api', 'put-object', '--bucket', BUCKET, '--key', KEY,"
            .to_string(),
        "                             '--body', '/tmp/second'))".to_string(),
        "print(json.dumps(report))".to_string(),
    ]);
    lines.push("PY".to_string());
    lines
}

/// RULE, over the guest's OTHER program: a `put-object` command line that names a precondition
/// makes that same conditional write — so claiming a free key succeeds, claiming a key another
/// writer holds exits with the status the CLI gives a service refusal and reports the code and
/// sentence Amazon S3 answered, and the write the line left unconditional replaces what the key
/// holds.
#[tokio::test]
async fn a_conditional_write_made_from_a_guest_command_line_is_decided_by_amazon_s3() {
    let case = "a worker claiming its result key from the command line";
    let emulator = Emulator::new();
    bucket(&emulator, case).await;
    let instance = node(&emulator, case, "guest-conditional-cli-role").await;

    let claimed = "out/claimed-from-the-command-line.txt";
    let script = command_line_probe_script(claimed);
    let report = probe_report(&emulator, case, &instance, &script).await;

    // The claim of a FREE key is carried out.
    assert_eq!(
        report["claimed"]["rc"].as_i64(),
        Some(CLI_SUCCEEDED),
        "case {case:?}: expected the claim of a free key to be carried out, got {report}"
    );

    // ... the SAME claim of the key it now holds is refused by Amazon S3: the command exits with
    // the status a service refusal gives it, reports the service's own code and sentence, and
    // stores nothing — the bytes the program reads back are still the first writer's.
    assert_eq!(
        report["contended"]["rc"].as_i64(),
        Some(CLI_SERVICE_ERROR),
        "case {case:?}: expected the contended claim to be refused, got {report}"
    );
    let diagnostic = report["contended"]["err"].as_str().unwrap_or_default();
    assert!(
        diagnostic.contains(PRECONDITION_FAILED)
            && diagnostic.contains("when calling the PutObject operation"),
        "case {case:?}: expected the service's own refusal of the contended claim, got \
         {diagnostic:?}"
    );
    assert_eq!(
        report["held"].as_str(),
        Some("the first writer"),
        "case {case:?}: expected the refused claim to have stored nothing, got {report}"
    );

    // ... and the write the line left UNCONDITIONAL is carried out over the same key, so what
    // refused the one above was the condition it named and not the command. What the bucket holds
    // at the end is that write's bytes, read through Amazon S3's own front door.
    assert_eq!(
        report["unconditional"]["rc"].as_i64(),
        Some(CLI_SUCCEEDED),
        "case {case:?}: expected the unconditional write to be carried out, got {report}"
    );
    assert_eq!(
        stored(&emulator, claimed).await.as_deref(),
        Some("the second writer"),
        "case {case:?}: expected the unconditional write's bytes under {claimed:?}, got {report}"
    );
}
