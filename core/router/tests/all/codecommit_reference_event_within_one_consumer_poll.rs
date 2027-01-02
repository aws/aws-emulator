// SPDX-License-Identifier: CC0-1.0

//! WHEN an accepted CodeCommit reference write reaches the Amazon SQS target of an EventBridge
//! rule: by the time the consumer's NEXT poll of that queue answers.
//!
//! The RULE under test: **a CodeCommit write that is ACCEPTED and leaves a branch reference
//! pointing somewhere new publishes its `CodeCommit Repository State Change` envelope onto the
//! account's default bus as part of serving that write, so the envelope is handed over by the
//! ONE `ReceiveMessage` a consumer makes after the write rather than by some later look; and a
//! write the service REFUSES moves no reference and publishes nothing, so the envelope of the
//! accepted write that follows a refusal is the only one that poll hands over.**
//!
//! Why this is its own suite. Which envelope each write face publishes is
//! [`crate::codecommit_reference_write_publishes_a_repository_state_change`]'s, and which
//! consumer documents admit it is
//! [`crate::codecommit_event_delivery_under_a_scoped_queue_policy`]'s; both look again up to
//! thirty times before calling an envelope undelivered, which is right for what they assert and
//! is exactly what leaves this reading unpinned: a delivery made on some later look would pass
//! them while leaving a consumer that polls ONCE per write with nothing. That consumer is the
//! recorded one, and the positive control of every CodeCommit event scenario is its single poll,
//! so the promptness is stated here as a CONDITION — what the answer of ONE poll holds, with the
//! wait that consumer itself asks for — and never as a reading of the clock.
//!
//! Source for the envelope: CodeCommit's EventBridge events, which no Smithy model expresses
//! (`smithy_query(query="operation", operation="PutFile")` models the synchronous response
//! alone). Every value asserted is one this run's own calls reported: the repository ARN from
//! `CreateRepository`, each commit id from the write's own answer, and the refusal's wording from
//! the refused call itself.
//!
//! Three crates have to agree for the rule to hold — CodeCommit publishes the write, EventBridge
//! matches the envelope and hands it over, and Amazon SQS holds what it was handed — so the suite
//! lives here rather than in any one of them.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudwatch_alarm_action_reaches_its_subscribed_queue::router;
// The wire every CodeCommit event suite of this directory shares
// ([`crate::codecommit_event_wire`]): one definition of the signed call and of each service it
// addresses.
use crate::codecommit_event_wire::{codecommit, codecommit_answered, drain_waiting, events, sqs};

/// What the envelope says about itself, spelled out here rather than imported from the service
/// crate, so a wrong constant in the implementation cannot make this suite pass.
const EVENT_SOURCE: &str = "aws.codecommit";
const REPOSITORY_STATE_CHANGE: &str = "CodeCommit Repository State Change";

/// The `detail.event` of each class of reference write.
const REFERENCE_CREATED: &str = "referenceCreated";
const REFERENCE_UPDATED: &str = "referenceUpdated";
const REFERENCE_DELETED: &str = "referenceDeleted";

/// The prefix that qualifies a branch name as a git reference, and git's null object name — the
/// value a reference update carries for a reference that points at nothing, which is what the
/// event of a REMOVED reference names.
const REFS_HEADS: &str = "refs/heads/";
const NULL_COMMIT: &str = "0000000000000000000000000000000000000000";

/// The service principal EventBridge delivers to a queue target as, which is what that queue's
/// own resource policy has to allow.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";

/// The branches the legs write, and the files they write on them.
const MAIN: &str = "main";
const RELEASE: &str = "release";

/// The wait the ONE poll asks for: the wait the recorded consumer of these events asks for, not a
/// span chosen here. It is the whole of what this suite allows a delivery — one poll, with that
/// consumer's own wait, has to hand the envelope over, and a delivery that needs a SECOND look
/// fails the suite. A receive answers as soon as the envelope is there ("if a message is available,
/// the call returns sooner than `WaitTimeSeconds`" — `ReceiveMessageRequest$WaitTimeSeconds`), so a
/// prompt delivery spends none of it. Nothing here reads the clock or asserts how long anything
/// took.
const ONE_POLL_WAIT: u32 = 5;

/// A repository of this run and the ARN `CreateRepository` reported for it.
async fn given_repository(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let created = codecommit(
        router,
        case,
        "CreateRepository",
        &json!({ "repositoryName": name }),
    )
    .await;
    created["repositoryMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no repositoryMetadata.Arn in {created}"))
        .to_string()
}

/// A queue granting EventBridge the send: the url a consumer polls and the ARN a rule targets,
/// both as this run's own calls reported them.
async fn given_queue(router: &MultiServiceRouter, case: &str, name: &str) -> (String, String) {
    let created = sqs(router, case, "CreateQueue", &json!({ "QueueName": name })).await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {created}"))
        .to_string();
    let attributes = sqs(
        router,
        case,
        "GetQueueAttributes",
        &json!({ "QueueUrl": &url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    let arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn in {attributes}"))
        .to_string();
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": EVENTS_PRINCIPAL },
            "Action": "sqs:SendMessage",
            "Resource": &arn,
        }],
    });
    sqs(
        router,
        case,
        "SetQueueAttributes",
        &json!({ "QueueUrl": &url, "Attributes": { "Policy": policy.to_string() } }),
    )
    .await;
    (url, arn)
}

/// An ENABLED rule on the default bus for this repository's state changes, with `target_arn` as
/// its only target.
async fn given_rule(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    repository_arn: &str,
    target_arn: &str,
) {
    let pattern = json!({
        "source": [EVENT_SOURCE],
        "detail-type": [REPOSITORY_STATE_CHANGE],
        "resources": [repository_arn],
    });
    events(
        router,
        case,
        "PutRule",
        &json!({ "Name": name, "State": "ENABLED", "EventPattern": pattern.to_string() }),
    )
    .await;
    let targets = events(
        router,
        case,
        "PutTargets",
        &json!({ "Rule": name, "Targets": [{ "Id": "q", "Arn": target_arn }] }),
    )
    .await;
    assert_eq!(
        targets["FailedEntryCount"],
        json!(0),
        "case {case:?}: PutTargets reported a failed entry: {targets}"
    );
}

/// What one leg expects the consumer's next poll to hand over.
struct Expected<'a> {
    /// What the leg is called in every assertion of it.
    leg: &'a str,
    /// The `detail.event` that class of write publishes.
    event: &'a str,
    /// The bare reference name the write names, which the event carries beside its qualified form.
    reference: &'a str,
    /// The commit the reference points at after the write.
    commit_id: &'a str,
    /// The commit it pointed at before, for a write on a reference that already existed.
    old_commit_id: Option<&'a str>,
    /// The repository the write was on.
    repository_arn: &'a str,
}

/// The consumer's next poll must hand over exactly the one envelope `expected` describes.
async fn the_next_poll_hands_over(
    router: &MultiServiceRouter,
    url: &str,
    expected: &Expected<'_>,
) {
    let leg = expected.leg;
    let arrived = drain_waiting(router, leg, url, ONE_POLL_WAIT).await;
    assert_eq!(
        arrived.len(),
        1,
        "case {leg:?}: the accepted write's envelope must be on the queue by the time the one \
         poll after it answers, got {arrived:?}"
    );
    let envelope = &arrived[0];
    assert_eq!(
        envelope["source"].as_str(),
        Some(EVENT_SOURCE),
        "case {leg:?}: source, got {envelope}"
    );
    assert_eq!(
        envelope["detail-type"].as_str(),
        Some(REPOSITORY_STATE_CHANGE),
        "case {leg:?}: detail-type, got {envelope}"
    );
    assert_eq!(
        envelope["resources"],
        json!([expected.repository_arn]),
        "case {leg:?}: the repository ARN must be the one resource, got {envelope}"
    );
    let detail = &envelope["detail"];
    for (member, value) in [
        ("event", expected.event.to_string()),
        ("referenceName", expected.reference.to_string()),
        (
            "referenceFullName",
            format!("{REFS_HEADS}{}", expected.reference),
        ),
        ("commitId", expected.commit_id.to_string()),
    ] {
        assert_eq!(
            detail[member].as_str(),
            Some(value.as_str()),
            "case {leg:?}: detail.{member} must be {value:?}, got {envelope}"
        );
    }
    assert_eq!(
        detail["oldCommitId"].as_str(),
        expected.old_commit_id,
        "case {leg:?}: detail.oldCommitId, got {envelope}"
    );
}

/// The commit id a write's own answer reported.
fn commit_of(case: &str, written: &Value) -> String {
    written["commitId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no commitId in {written}"))
        .to_string()
}

/// One accepted `PutFile` of `content` at `path` on `branch`, answering the commit it reported.
async fn put_file(
    router: &MultiServiceRouter,
    leg: &str,
    repository: &str,
    branch: &str,
    path: &str,
    content: &[u8],
    parent: Option<&str>,
) -> String {
    let mut body = json!({
        "repositoryName": repository,
        "branchName": branch,
        "filePath": path,
        "fileContent": ::aws_smithy_types::base64::encode(content),
        "commitMessage": leg,
    });
    if let Some(parent) = parent {
        body["parentCommitId"] = json!(parent);
    }
    let written = codecommit(router, leg, "PutFile", &body).await;
    commit_of(leg, &written)
}

/// RULE: every accepted write that moves a reference has its envelope on the rule's queue target
/// by the time the ONE poll a consumer makes after that write answers, and a refused write
/// publishes nothing, so the accepted write after a refusal is the only envelope that poll holds.
#[tokio::test]
async fn an_accepted_reference_write_is_on_the_queue_by_the_next_consumer_poll() {
    let router = router();
    let stem = "one-consumer-poll";
    let setup = "the recorded consumer's wiring";
    let repository_arn = given_repository(&router, setup, stem).await;
    let (url, queue_arn) = given_queue(&router, setup, stem).await;
    given_rule(&router, setup, stem, &repository_arn, &queue_arn).await;

    // The legs differ along the CLASS of the write and the face that makes it: a reference the
    // repository did not hold, one that moves, one removed, through `PutFile` with no parent and
    // as a fast-forward, `CreateBranch`, `DeleteFile` and `DeleteBranch` — and, between them, a
    // write the service refuses.
    let leg = "PutFile creating the branch";
    let first = put_file(&router, leg, stem, MAIN, "README.md", b"one\n", None).await;
    the_next_poll_hands_over(
        &router,
        &url,
        &Expected {
            leg,
            event: REFERENCE_CREATED,
            reference: MAIN,
            commit_id: &first,
            old_commit_id: None,
            repository_arn: &repository_arn,
        },
    )
    .await;

    let leg = "PutFile moving the branch";
    let second = put_file(
        &router,
        leg,
        stem,
        MAIN,
        "extra.txt",
        b"two\n",
        Some(&first),
    )
    .await;
    the_next_poll_hands_over(
        &router,
        &url,
        &Expected {
            leg,
            event: REFERENCE_UPDATED,
            reference: MAIN,
            commit_id: &second,
            old_commit_id: Some(&first),
            repository_arn: &repository_arn,
        },
    )
    .await;

    let leg = "CreateBranch at that commit";
    codecommit(
        &router,
        leg,
        "CreateBranch",
        &json!({ "repositoryName": stem, "branchName": RELEASE, "commitId": &second }),
    )
    .await;
    the_next_poll_hands_over(
        &router,
        &url,
        &Expected {
            leg,
            event: REFERENCE_CREATED,
            reference: RELEASE,
            commit_id: &second,
            old_commit_id: None,
            repository_arn: &repository_arn,
        },
    )
    .await;

    let leg = "DeleteFile on the branch";
    let third = commit_of(
        leg,
        &codecommit(
            &router,
            leg,
            "DeleteFile",
            &json!({
                "repositoryName": stem,
                "branchName": MAIN,
                "filePath": "extra.txt",
                "parentCommitId": &second,
                "commitMessage": leg,
            }),
        )
        .await,
    );
    the_next_poll_hands_over(
        &router,
        &url,
        &Expected {
            leg,
            event: REFERENCE_UPDATED,
            reference: MAIN,
            commit_id: &third,
            old_commit_id: Some(&second),
            repository_arn: &repository_arn,
        },
    )
    .await;

    // The refused write, naming a parent the branch has moved past: it moves no reference, so it
    // publishes nothing — which is what the NEXT accepted write's poll says, by holding that
    // write's envelope and nothing else.
    let leg = "a write refused for a stale parent";
    let (status, refused) = codecommit_answered(
        &router,
        "PutFile",
        &json!({
            "repositoryName": stem,
            "branchName": MAIN,
            "filePath": "stale.txt",
            "fileContent": ::aws_smithy_types::base64::encode(b"stale\n"),
            "commitMessage": leg,
            "parentCommitId": &first,
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {leg:?}: the write must be refused, got {status} with {refused}"
    );
    assert_eq!(
        refused["__type"].as_str(),
        Some("ParentCommitIdOutdatedException"),
        "case {leg:?}: the refusal's class, got {refused}"
    );

    let leg = "the accepted write after the refusal";
    let fourth = put_file(
        &router,
        leg,
        stem,
        MAIN,
        "accepted.txt",
        b"four\n",
        Some(&third),
    )
    .await;
    the_next_poll_hands_over(
        &router,
        &url,
        &Expected {
            leg,
            event: REFERENCE_UPDATED,
            reference: MAIN,
            commit_id: &fourth,
            old_commit_id: Some(&third),
            repository_arn: &repository_arn,
        },
    )
    .await;

    let leg = "DeleteBranch";
    codecommit(
        &router,
        leg,
        "DeleteBranch",
        &json!({ "repositoryName": stem, "branchName": RELEASE }),
    )
    .await;
    the_next_poll_hands_over(
        &router,
        &url,
        &Expected {
            leg,
            event: REFERENCE_DELETED,
            reference: RELEASE,
            commit_id: NULL_COMMIT,
            old_commit_id: Some(&second),
            repository_arn: &repository_arn,
        },
    )
    .await;
}
