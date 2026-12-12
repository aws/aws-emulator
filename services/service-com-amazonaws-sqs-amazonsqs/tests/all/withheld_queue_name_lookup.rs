// SPDX-License-Identifier: CC0-1.0

//! The name lookup of a queue a caller holds no permission on, end to end.
//!
//! The rule under test: **a queue the policies in force do not let the caller resolve is not
//! disclosed to it — the name lookup is refused with the queue's own absence class
//! (`QueueDoesNotExist`, HTTP 400, the legacy code
//! `AWS.SimpleQueueService.NonExistentQueue`) under one fixed sentence that states both
//! causes, "The specified queue does not exist or you do not have access to it.", naming
//! neither the queue, nor its ARN, nor the caller — while a principal a document DOES grant
//! the lookup to still resolves the same name to the queue's url.** The refused call is the
//! one no document in force allows, so nothing about the queue reaches a caller that may not
//! read it; a name the account holds no queue under is the plain ABSENCE and keeps that
//! class's own sentence, because there is no queue to conceal.
//!
//! The rows span what the rule generalises over: WHY the lookup is unauthorized (no
//! identity-based document at all, a document granting another action of this service on the
//! same queue, one granting this lookup on another queue, one granting it under an explicit
//! deny of it, and a queue document that delegates to the account rather than granting),
//! WHICH KIND of credential the caller presents (an IAM user's long-term key and an
//! assumed-role session's key), and WHERE a grant that does serve the lookup comes from (the
//! caller's identity-based document, or the queue's own `Policy` naming it).
//!
//! The other class of the one error code is pinned beside them: a name nothing was created
//! under reads the absence sentence
//! ([`service_com_amazonaws_sqs_amazonsqs::state::QUEUE_DOES_NOT_EXIST_MESSAGE`]) — for a
//! caller that may resolve names and for one that may not — so the two classes stay distinct
//! and neither sentence is answered for the other's condition.

use serde_json::{json, Value};
use service_com_amazonaws_sqs_amazonsqs::state::authorization::QUEUE_NOT_DISCLOSED_MESSAGE;
use service_com_amazonaws_sqs_amazonsqs::state::QUEUE_DOES_NOT_EXIST_MESSAGE;

use super::queue_policy_authorization::{policy, Emulator, OWNER_KEY};
use super::support::{account, error_code, expected_arn, message_of};

/// AWS's own sentence for a queue it will not disclose, written out here rather than read
/// off the service, so the constant the service exports stays pinned to it.
///
/// RECORDED: a `GetQueueUrl` by name, made by a principal whose documents do not grant
/// `sqs:GetQueueUrl` on the queue, is refused HTTP 400
/// `AWS.SimpleQueueService.NonExistentQueue` with exactly this text. It has no variable part
/// — stating which of the two causes holds is what the refusal withholds.
const NOT_DISCLOSED_SENTENCE: &str =
    "The specified queue does not exist or you do not have access to it.";

/// The error code that class is reported under in the awsJson body: the shape's own local
/// name, the legacy `AWS.SimpleQueueService.NonExistentQueue` being its `awsQueryError`
/// spelling (`smithy_query(query="shape", shape="QueueDoesNotExist",
/// model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`).
const ABSENCE_CODE: &str = "QueueDoesNotExist";

/// The status that shape carries (`httpError` 400 in the same model entry).
const ABSENCE_STATUS: u16 = 400;

/// A name no queue of the account is ever created under: the ABSENCE, the other class the one
/// error code carries.
const NEVER_CREATED: &str = "withheld-never-created";

/// One row of the table: the case, the caller's inline identity-based document (built from
/// the queue's ARN), the queue's own `Policy` (built from the caller's ARN and the queue's
/// ARN), and whether the lookup resolves under them.
struct Row {
    case: &'static str,
    identity_policy: fn(&str) -> Option<Value>,
    queue_policy: fn(&str, &str) -> Option<Value>,
    resolves: bool,
}

/// Assert that `reply` is the refusal that discloses nothing: the absence class at its own
/// status, under the fixed sentence, with none of `withheld` appearing in it.
fn assert_not_disclosed(case: &str, reply: (u16, Value), withheld: &[&str]) {
    let (status, body) = reply;
    let message = message_of(&body);
    assert_eq!(
        (status, error_code(&body).as_str(), message.as_str()),
        (ABSENCE_STATUS, ABSENCE_CODE, NOT_DISCLOSED_SENTENCE),
        "case {case:?}: expected a {ABSENCE_STATUS} {ABSENCE_CODE} reading \
         {NOT_DISCLOSED_SENTENCE:?}, got {status} with {body}"
    );
    for leaked in withheld {
        assert!(
            !message.contains(leaked),
            "case {case:?}: the refusal must not report {leaked:?} back, got {message:?}"
        );
    }
}

/// Assert that `reply` is the ABSENCE refusal: the same class and status under the sentence
/// for a queue that is not there, which is the other sentence this one code carries.
fn assert_absent(case: &str, reply: (u16, Value)) {
    let (status, body) = reply;
    assert_eq!(
        (
            status,
            error_code(&body).as_str(),
            message_of(&body).as_str()
        ),
        (ABSENCE_STATUS, ABSENCE_CODE, QUEUE_DOES_NOT_EXIST_MESSAGE),
        "case {case:?}: expected a {ABSENCE_STATUS} {ABSENCE_CODE} reading \
         {QUEUE_DOES_NOT_EXIST_MESSAGE:?}, got {status} with {body}"
    );
}

/// A lookup is served only where the policies in force let the caller perform it, and a
/// caller they do not is told nothing of the queue.
#[tokio::test]
async fn a_name_lookup_is_withheld_as_an_absence_unless_a_document_grants_it() {
    let rows: &[Row] = &[
        Row {
            case: "no identity-based document at all",
            identity_policy: |_| None,
            queue_policy: |_, _| None,
            resolves: false,
        },
        Row {
            case: "a document granting another action of this service on the same queue",
            identity_policy: |queue| {
                Some(policy(json!([{
                    "Effect": "Allow",
                    "Action": "sqs:SendMessage",
                    "Resource": queue,
                }])))
            },
            queue_policy: |_, _| None,
            resolves: false,
        },
        Row {
            case: "a document granting this lookup on another queue of the account",
            identity_policy: |_| {
                Some(policy(json!([{
                    "Effect": "Allow",
                    "Action": "sqs:GetQueueUrl",
                    "Resource": expected_arn("withheld-other-queue"),
                }])))
            },
            queue_policy: |_, _| None,
            resolves: false,
        },
        Row {
            case: "a document granting this lookup under an explicit deny of it",
            identity_policy: |queue| {
                Some(policy(json!([
                    {"Effect": "Allow", "Action": "sqs:GetQueueUrl", "Resource": queue},
                    {"Effect": "Deny", "Action": "sqs:GetQueueUrl", "Resource": queue},
                ])))
            },
            queue_policy: |_, _| None,
            resolves: false,
        },
        Row {
            // A statement naming the ACCOUNT delegates to it rather than granting: the
            // principal still needs a permission of its own, so the lookup stays withheld.
            case: "a queue document naming the caller's account root",
            identity_policy: |_| None,
            queue_policy: |_, queue| {
                Some(policy(json!([{
                    "Effect": "Allow",
                    "Principal": {"AWS": format!("arn:aws:iam::{}:root", account())},
                    "Action": "sqs:GetQueueUrl",
                    "Resource": queue,
                }])))
            },
            resolves: false,
        },
        Row {
            case: "a document granting this lookup on the queue itself",
            identity_policy: |queue| {
                Some(policy(json!([{
                    "Effect": "Allow",
                    "Action": "sqs:GetQueueUrl",
                    "Resource": queue,
                }])))
            },
            queue_policy: |_, _| None,
            resolves: true,
        },
        Row {
            case: "a document granting every action of this service",
            identity_policy: |_| {
                Some(policy(json!([{
                    "Effect": "Allow",
                    "Action": "sqs:*",
                    "Resource": "*",
                }])))
            },
            queue_policy: |_, _| None,
            resolves: true,
        },
        Row {
            case: "the queue's own document granting this lookup to the caller",
            identity_policy: |_| None,
            queue_policy: |caller, queue| {
                Some(policy(json!([{
                    "Effect": "Allow",
                    "Principal": {"AWS": caller},
                    "Action": "sqs:GetQueueUrl",
                    "Resource": queue,
                }])))
            },
            resolves: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let name = format!("withheld-lookup-{index}");
        let arn = expected_arn(&name);
        let url = emulator.queue(case, &name).await;
        let (caller, key) = emulator
            .user(
                case,
                &format!("withheld-caller-{index}"),
                (row.identity_policy)(&arn).as_ref(),
                &[],
            )
            .await;
        if let Some(document) = (row.queue_policy)(&caller, &arn) {
            emulator.set_policy(case, &url, &document).await;
        }

        let reply = emulator
            .sqs(&key, "GetQueueUrl", &json!({"QueueName": name}))
            .await;
        if row.resolves {
            assert_eq!(
                reply.0, 200,
                "case {case:?}: the granted lookup must resolve the name, got {} with {}",
                reply.0, reply.1
            );
            assert_eq!(
                reply.1["QueueUrl"].as_str(),
                Some(url.as_str()),
                "case {case:?}: expected the lookup to answer {url}, got {}",
                reply.1
            );
            continue;
        }
        assert_not_disclosed(case, reply, &[&name, &arn, &caller]);

        // A name the account holds no queue under is the other class: the same caller reads
        // the plain absence sentence for it, because there is no queue for a document to be in
        // force over and none to conceal.
        let absent = emulator
            .sqs(&key, "GetQueueUrl", &json!({"QueueName": NEVER_CREATED}))
            .await;
        assert_absent(case, absent);

        // And the queue is still there for a principal that may resolve it, so what the rows
        // above withheld was the lookup rather than the queue.
        let resolved = emulator
            .sqs_ok(case, OWNER_KEY, "GetQueueUrl", json!({"QueueName": name}))
            .await;
        assert_eq!(
            resolved["QueueUrl"].as_str(),
            Some(url.as_str()),
            "case {case:?}: the owner's own lookup must still answer {url}, got {resolved}"
        );
    }
}

/// The same rule for a session credential: an assumed-role session holding no grant is
/// answered the absence class, and the queue's own document granting the role the lookup is
/// what makes that same session resolve the name.
#[tokio::test]
async fn an_assumed_role_session_resolves_a_name_only_once_a_document_grants_it() {
    let case = "an assumed-role session";
    let emulator = Emulator::new();
    let name = "withheld-session-lookup";
    let arn = expected_arn(name);
    let url = emulator.queue(case, name).await;
    let (role, key) = emulator
        .assumed_role(case, "withheld-session-role", &[])
        .await;

    // No document in force grants the session anything, so the queue is not disclosed to it,
    // while a name nothing was created under reads the absence sentence.
    assert_not_disclosed(
        case,
        emulator
            .sqs(&key, "GetQueueUrl", &json!({"QueueName": name}))
            .await,
        &[name, &arn, &role],
    );
    assert_absent(
        case,
        emulator
            .sqs(&key, "GetQueueUrl", &json!({"QueueName": NEVER_CREATED}))
            .await,
    );

    // The queue's own policy naming the role grants the lookup to its sessions, and the same
    // credential then resolves the same name.
    emulator
        .set_policy(
            case,
            &url,
            &policy(json!([{
                "Effect": "Allow",
                "Principal": {"AWS": role},
                "Action": "sqs:GetQueueUrl",
                "Resource": arn,
            }])),
        )
        .await;
    let resolved = emulator
        .sqs_ok(case, &key, "GetQueueUrl", json!({"QueueName": name}))
        .await;
    assert_eq!(
        resolved["QueueUrl"].as_str(),
        Some(url.as_str()),
        "case {case:?}: the granted session must resolve the name to {url}, got {resolved}"
    );
}

/// The sentence this service exports for a queue it withholds is AWS's own, so every refusal
/// that renders it renders what AWS serves.
#[test]
fn the_exported_withheld_message_is_awss_own_sentence() {
    assert_eq!(
        QUEUE_NOT_DISCLOSED_MESSAGE, NOT_DISCLOSED_SENTENCE,
        "case the exported withheld message: expected {NOT_DISCLOSED_SENTENCE:?}, got {:?}",
        QUEUE_NOT_DISCLOSED_MESSAGE
    );
}

/// The two classes of the one error code stay distinct: a caller that MAY resolve names reads
/// the absence sentence for a name nothing was created under, which is not the sentence a
/// withheld lookup reads.
#[tokio::test]
async fn a_caller_that_may_resolve_names_reads_the_absence_sentence() {
    let case = "a caller granted the lookup on every queue";
    let emulator = Emulator::new();
    let granted = policy(json!([{
        "Effect": "Allow",
        "Action": "sqs:GetQueueUrl",
        "Resource": "*",
    }]));
    let (_, key) = emulator
        .user(case, "withheld-granted-prober", Some(&granted), &[])
        .await;

    let answered = emulator
        .sqs(&key, "GetQueueUrl", &json!({"QueueName": NEVER_CREATED}))
        .await;
    assert_ne!(
        message_of(&answered.1),
        NOT_DISCLOSED_SENTENCE,
        "case {case:?}: the absence of a name must not read the sentence of a withheld lookup"
    );
    assert_absent(case, answered);
}
