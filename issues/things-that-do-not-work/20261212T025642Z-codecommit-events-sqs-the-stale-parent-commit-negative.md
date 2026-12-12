Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event
Issue-Key: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event|_drain#45|Timeout|resp = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 9372579ab008292d50358e5dc778dcdefe81ddab

# codecommit__events__sqs: the stale-parent-commit negative-delivery scenario reaches no verdict — the branch-creating commit's 'CodeCommit Repository State Change' event never arrives, so the run is cut off at the harness cap

> _Note: this issue was identified against the code base at commit `9372579ab008292d50358e5dc778dcdefe81ddab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutFile

## Description
1 net-new root cause, grounded in the one failing check under the `codecommit__events__sqs` heading that is neither ALREADY FILED nor OWNED (its sibling, approval-rule-template-create-and-update-reach-a-rule-queue-with-the-template-digest, is OWNED by 20261207T205054Z-codecommit-events-sqs-a-putevents-event-from-a.md and is skipped).

Related open issue that does NOT carry this check's replay key and therefore does not cover it: 20261022T171422Z-codecommit-events-sqs-codecommit-createbranch-is-a-501-stub-and-no.md ('CodeCommit CreateBranch is a 501 stub and no CodeCommit repository/pull-request events reach EventBridge'). It describes the same delivery gap in prose but names neither this check nor this scenario, so a fixer closing it must re-replay the check id below rather than assume it is covered. This check uses PutFile (not CreateBranch) to create the branch, so the stub named there is not on its path.

Cause 1 of 1: a commit made through CodeCommit's data plane publishes no `aws.codecommit` / 'CodeCommit Repository State Change' event to the default bus, so the scenario's positive control never converges and the run produces no verdict at all.
  AWS: the control surface the check uses is modelled (Smithy codecommit: CreateRepository -> repositoryMetadata.Arn; PutFile with repositoryName/branchName/fileContent/filePath/commitMessage and optional parentCommitId, errors including ParentCommitIdOutdatedException; GetBranch). The eventing semantics are documented behavior only (CodeCommit monitoring-events documentation): a commit that moves or creates a branch reference causes CodeCommit to emit an event with `source` `aws.codecommit`, `detail-type` 'CodeCommit Repository State Change', `resources` containing the repository ARN, and a `detail` carrying `event` (`referenceCreated` for the commit that creates the branch, `referenceUpdated` for one that moves an existing tip), `referenceName` holding the BARE branch name (`main`), `referenceFullName` holding the full ref (`refs/heads/main`), and `commitId` holding the new commit id — the two reference fields are distinct members, not one field spelled two ways. A PutFile carrying a stale `parentCommitId` is refused with error code `ParentCommitIdOutdatedException` and AWS's fixed message text 'The parent commit ID is not valid because it is not the current tip of the branch. You must provide the commit ID for the tip of the branch. The most common reason for this error is that your local repository is not synchronized to the latest changes in the AWS CodeCommit repository. Either synchronize your local repo by using the git pull command, or use GetBranch to retrieve the latest commit ID for the branch, and then try again.' (no variable parts), leaves the branch tip unchanged and emits NO state-change event; retried against the current tip it commits and emits one `referenceUpdated` event.
  Emulator: nothing is answered for the eventing leg — the replay reports only `Error: Check timed out after 60.0s`, with no assertion reached, no HTTP status and no error code recorded. The first blocking wait in the check is its positive control: after CreateRepository, PutRule on {"source":["aws.codecommit"],"detail-type":["CodeCommit Repository State Change"],"resources":[<repo arn>]} and PutTargets to a queue allowing `events.amazonaws.com`, it calls PutFile to create `main` and polls (bounded 240 s, ReceiveMessage with WaitTimeSeconds=5) for an event whose `detail.commitId` equals the returned commitId. That poll never becomes true inside the budget, so the subject assertions (the stale-parent refusal's code/message, the unchanged branch tip, the absence of any further event during the held quiet window, and the retried commit's `referenceUpdated` event) are all unobservable. Hypothesis (the replay output reports only the cutoff, so it cannot name the blocked poll): CodeCommit's commit path emits no EventBridge event at all, matching what 20261022T171422Z reports for the repository events generally.
  Why: a client gets neither an event nor an error. Every CodeCommit-triggered pipeline built the documented way — an EventBridge rule on 'CodeCommit Repository State Change' fanning out to a queue, a Lambda or a build — never fires against this emulator, and the absence is silent: PutFile succeeds and returns a commitId, PutRule/PutTargets report FailedEntryCount 0, so there is no failure for the client to retry on. It also makes the negative half untestable: an emulator that emits nothing cannot be distinguished from one that correctly withholds the event for the refused commit.
  Fix: the CodeCommit commit/reference-write path and its EventBridge emitter — PutFile (and the other reference-moving operations) must publish an `aws.codecommit` 'CodeCommit Repository State Change' event to the default bus naming the repository ARN in `resources` and carrying detail.event/referenceName/referenceFullName/commitId, with `referenceCreated` on the commit that creates the branch and `referenceUpdated` afterwards; and must publish nothing for a commit it refuses for a stale parentCommitId.
  Traces: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event.

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout. Per-service pass rate: codecommit__events__sqs 3/5 (60%), 2 failed — one OWNED, and this one.

[mismatch] codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event
```
Error: Check timed out after 60.0s
```
No assertion in the check body was reached, so the emulator recorded no status, no error code and no message for any step. The check's own worst-case budget is declared as 1200 s and its first poll is bounded at 240 s, so the cutoff means that first poll — the CodeCommit -> EventBridge -> SQS positive control — did not converge.

Expected (AWS), in order:
  1. CreateRepository returns repositoryMetadata.Arn; PutRule + PutTargets on that ARN answer FailedEntryCount 0.
  2. PutFile creating branch `main` yields a commitId, and within seconds one 'CodeCommit Repository State Change' event arrives on the queue whose `resources` holds the repository ARN and whose detail is {event: 'referenceCreated', referenceName: 'main', referenceFullName: 'refs/heads/main', commitId: <that commitId>}.
  3. PutFile with a stale `parentCommitId` is refused with `ParentCommitIdOutdatedException` and AWS's fixed message text quoted in the description (no variable parts), GetBranch still reports the previous tip, and no further state-change event arrives during the held quiet window.
  4. The same PutFile retried against the current tip commits and emits one event with detail.event 'referenceUpdated'.
Actual (emulator): step 2 never happens — no event is ever received — and the run is terminated at the harness cap with steps 3 and 4 unreached. The 60 s value is the harness's cap and the repository/queue/rule names and commit ids are per-run values; the requirement is that the event is published and that the refused commit publishes none.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Replay simparity-behavioral-aws-v1 and re-run codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event (report heading `codecommit__events__sqs`).
3. Isolate the first wait: codecommit.CreateRepository(repositoryName=<repo>) and keep repositoryMetadata.Arn; create an SQS queue and set a Policy allowing Principal {"Service":"events.amazonaws.com"} sqs:SendMessage on its ARN; events.PutRule(Name=<rule>, EventPattern={"source":["aws.codecommit"],"detail-type":["CodeCommit Repository State Change"],"resources":[<repo arn>]}, State="ENABLED"); events.PutTargets(Rule=<rule>, Targets=[{Id:"q", Arn:<queue arn>}]) and assert FailedEntryCount 0.
4. codecommit.PutFile(repositoryName=<repo>, branchName="main", fileContent=b"seed\n", filePath="seed.txt", commitMessage="seed"), then ReceiveMessage on the queue.
   Expected: one 'CodeCommit Repository State Change' event with detail {event:'referenceCreated', referenceName:'main', referenceFullName:'refs/heads/main', commitId:<returned commitId>}. Actual: nothing arrives — this is where the run blocks.
5. With the event leg answering, continue: PutFile again with parentCommitId set to a stale commit id and expect `ParentCommitIdOutdatedException` with AWS's fixed message text; confirm GetBranch still reports the old tip and that no further event arrives; then retry with the current tip and expect one event with detail.event 'referenceUpdated'.
