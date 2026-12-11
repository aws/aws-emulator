Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event
Issue-Key: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event|_drain#45|Timeout|resp = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 471132eb520a51ab5f5cab978c10a41a4d5bfa3e

# codecommit__events__sqs: a PutFile that creates a branch emits no 'CodeCommit Repository State Change' event, so an EventBridge rule targeting SQS never receives the referenceCreated/referenceUpdated notification

> _Note: this issue was identified against the code base at commit `471132eb520a51ab5f5cab978c10a41a4d5bfa3e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutFile

## Description
Cause 1 of 1: a successful CodeCommit commit that creates or advances a branch reference produces no `CodeCommit Repository State Change` event on the default event bus, so an enabled EventBridge rule whose pattern matches `source: ["aws.codecommit"]`, that detail-type and the repository ARN in `resources` never delivers anything to its SQS target. The check that asserts both the positive delivery (a commit emits exactly one state-change event naming the commit id) and the negative (a commit refused for a stale parentCommitId emits none) never gets past the first poll and exhausts its window.

AWS: not modeled in Smithy — CodeCommit's EventBridge integration is documented behavior only (https://docs.aws.amazon.com/codecommit/latest/userguide/monitoring-events.html, with PutFile at https://docs.aws.amazon.com/codecommit/latest/APIReference/API_PutFile.html). A PutFile that commits to a branch publishes one event with `source` = `aws.codecommit`, `detail-type` = `CodeCommit Repository State Change`, the repository ARN in `resources`, and a `detail` carrying the committed `commitId`, the `referenceName`/`referenceFullName` of the moved ref and `event` = `referenceCreated` for the commit that creates the branch, `referenceUpdated` for a later commit on it. Delivery to a matching rule's SQS target is observable within seconds. A call AWS refuses (stale `parentCommitId`, which fails with `ParentCommitIdOutdatedException` and the documented "The parent commit ID is not valid because it is not the current tip of the branch. ..." message) moves no reference and publishes no such event.

Emulator: the first poll after `PutFile` finds no matching message on the queue and the check reports `Check timed out after 60.0s` with no state-change event ever drained, so neither the positive nor the negative half of the assertion is reachable. `PutFile` itself succeeds and returns a commitId; only the event publication is missing. The repository, queue, rule and target are all created successfully in the same check (`put_targets` reports `FailedEntryCount` 0), so the wiring under test exists and the gap is the absent publication.

Why: a client that drives automation off CodeCommit events — build triggers, mirror/replication jobs, audit pipelines, branch-policy enforcement reacting to `referenceCreated`/`referenceUpdated` — observes nothing at all against the emulator. Worse for test fidelity, the negative case is indistinguishable from the positive one: a user cannot tell "the refused commit correctly emitted nothing" from "nothing is ever emitted", so an emulated event-driven workflow silently passes while being wholly unexercised.

Fix: the CodeCommit commit/reference-update path (the PutFile / CreateCommit / branch-tip update seam in the CodeCommit crate's state) must publish a `CodeCommit Repository State Change` event onto the default EventBridge bus on every successful reference move, and must not publish one when the commit is refused; the EventBridge rule-matching and SQS delivery path is separately exercised and passes for other sources in this suite.

Traces: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event. Open issue 20261022T171422Z-codecommit-events-sqs-codecommit-createbranch-is-a-501-stub-and-no.md records a related gap (CreateBranch is a stub and CodeCommit repository/pull-request events do not reach EventBridge) but does not carry this check's replay key and the suite does not report this check as owned by it; it is named here so the two can be reconciled. Note the harness cut this check at 60 s while the check itself budgets 240 s for the delivery poll — the grounding observation is that no event arrived in the ~55 s of polling that did run, where AWS delivers within seconds.

## Evidence
`codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event` [mismatch]: `Error: Check timed out after 60.0s`, inside the first `_poll_until` over `_drain(queue_url, seconds=6)` looking for a `CodeCommit Repository State Change` message whose `detail.commitId` equals the commitId `PutFile` just returned, filtered to the repository's own ARN in `resources`.

Expected (real AWS): within seconds of the seeding `PutFile`, one message on the SQS target with `source` = `aws.codecommit`, `detail-type` = `CodeCommit Repository State Change`, `resources` containing `arn:aws:codecommit:<region>:<account>:<repositoryName>`, and `detail` carrying that `commitId`, `referenceName` `main` / `referenceFullName` `refs/heads/main` and `event` = `referenceCreated`; a second, `referenceUpdated`, for the retried commit against the current tip; and no additional event for the commit refused with `ParentCommitIdOutdatedException`.

Actual (emulator): zero matching messages ever arrive — the queue yields nothing for this repository ARN for the whole polling window, so the check never reaches its negative assertion. The repository name, ARN, commit ids and queue/rule names are per-run values, not part of the requirement.

## Steps to Reproduce
1. `cc.create_repository(repositoryName=R)` and note `repositoryMetadata.Arn`.
2. Create an SQS queue and allow `events.amazonaws.com` to `sqs:SendMessage` to it.
3. `events.put_rule` with pattern `{"source":["aws.codecommit"],"detail-type":["CodeCommit Repository State Change"],"resources":[<repo ARN>]}`, State ENABLED, and `events.put_targets` with the queue ARN (observe `FailedEntryCount` 0).
4. `cc.put_file(repositoryName=R, branchName='main', filePath='seed.txt', fileContent=b'seed\n', commitMessage='seed')` — succeeds and returns a commitId.
5. Receive from the queue: expect one message with `detail-type` `CodeCommit Repository State Change`, the repository ARN in `resources`, `detail.commitId` equal to step 4's commitId and `detail.event` = `referenceCreated`; observe no message at all.
6. Re-replay codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event.
