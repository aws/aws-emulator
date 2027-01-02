Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event
Issue-Key: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event|_drain#45|Timeout|resp = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 86acb4c4614224367d455d8d2600eeaa0670e431

# codecommit__events__sqs: a reference-moving CodeCommit write publishes no 'CodeCommit Repository State Change' event, so the stale-parent negative-delivery check never reaches a verdict

> _Note: this issue was identified against the code base at commit `86acb4c4614224367d455d8d2600eeaa0670e431`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutFile

## Description
One net-new root cause behind the surviving codecommit__events__sqs failure. (Related open issue 20261022T171422Z-codecommit-events-sqs-codecommit-createbranch-is-a-501-stub-and-no.md names this check id in its own trace list, but the replay report did NOT mark this failure as OWNED by it, so it is filed here; a fixer should treat the two as the same reference-eventing gap and close both only after re-replaying the check id below.)

Cause 1 of 1: an accepted CodeCommit write that moves a branch reference emits no EventBridge event, so the positive control of the negative-delivery differential can never be satisfied and the check burns its whole deadline.
AWS: recorded behavior only — eventing is not in the Smithy model (com-amazonaws-codecommit-codecommit-20150413 models PutFile with required repositoryName/branchName/fileContent/filePath, optional parentCommitId, and errors including ParentCommitIdOutdatedException and ParentCommitDoesNotExistException, all client/400; it says nothing about events). AWS CodeCommit publishes, with no opt-in, a 'CodeCommit Repository State Change' event to the account's default event bus for every write that moves a reference: source 'aws.codecommit', resources containing the repository ARN, detail.event = 'referenceCreated' when the write creates the branch and 'referenceUpdated' when the branch already existed, detail.referenceName = the BARE branch name (e.g. 'main'), detail.referenceFullName = the full ref ('refs/heads/main'), and detail.commitId = exactly the commitId PutFile returned. A PutFile refused with ParentCommitIdOutdatedException (HTTP 400, message fixed text "The parent commit ID is not valid because it is not the current tip of the branch. You must provide the commit ID for the tip of the branch. The most common reason for this error is that your local repository is not synchronized to the latest changes in the AWS CodeCommit repository. Either synchronize your local repo by using the git pull command, or use GetBranch to retrieve the latest commit ID for the branch, and then try again." — this message has no variable parts) moves no reference and emits NO event.
Emulator: the check reports 'Check timed out after 60.0s'. It creates the repository, an SQS queue with an events.amazonaws.com SendMessage policy, and an EventBridge rule whose pattern is {source: ['aws.codecommit'], detail-type: ['CodeCommit Repository State Change'], resources: [<repo ARN>]} with that queue as a target (PutTargets reports FailedEntryCount 0), then does the branch-creating PutFile and long-polls the queue. No message with that detail-type ever arrives, so the first _poll_until (budget 240 s) never settles and the harness kills the check at 60 s before any assertion about referenceName/referenceFullName/detail.event, the refusal code/message, the frozen branch tip, or the held negative is ever graded. Hypothesis: the codecommit crate's write path publishes nothing to the EventBridge default bus.
Why: every event-driven CodeCommit integration sees nothing at all — a build or pipeline triggered on push never fires, a mirroring or audit consumer never advances. Worse, a consumer cannot distinguish the property under test ('no event because the write was refused') from 'this service never emits events', so the emulator silently looks correct for the negative case while being wrong for every positive one.
Fix: event publication in the codecommit crate's reference-moving write path (the PutFile handler and its siblings DeleteFile / CreateCommit / MergeBranches / UpdateBranch state mutation), emitting one 'CodeCommit Repository State Change' envelope into the EventBridge default bus only after the write is accepted and the ref actually moved, with detail.event chosen by whether the ref existed before the write, detail.referenceName the bare branch name and detail.referenceFullName the full ref. Refused writes must continue to emit nothing.
Traces: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event.

## Evidence
Expected: within seconds of an accepted cc.put_file(repositoryName=R, branchName='main', filePath='seed.txt', fileContent=b'seed\n'), one SQS message on the rule's target carrying an EventBridge envelope with source 'aws.codecommit', detail-type 'CodeCommit Repository State Change', resources including the repository ARN, detail.event 'referenceCreated', detail.referenceName 'main', detail.referenceFullName 'refs/heads/main' and detail.commitId equal to the commitId PutFile returned; then a second such message with detail.event 'referenceUpdated' for the accepted follow-up commit; then NO further event for the PutFile refused with ParentCommitIdOutdatedException.
Actual: no message with that detail-type is ever delivered. The check's positive-control poll (timeout_s=240, long-polling receive_message with WaitTimeSeconds=5) never satisfies its predicate and the suite reports 'Check timed out after 60.0s'. Because the check dies in its positive control, every later assertion is ungraded, including the refusal code 'ParentCommitIdOutdatedException' and its exact message, the unchanged GetBranch tip, the FileDoesNotExistException/'Could not find path <path>' probe, and the 3x-latency leak hold.

## Steps to Reproduce
1. Boot the emulator and point botocore at it.
2. cc.create_repository(repositoryName=R) and note repositoryMetadata.Arn.
3. sqs.create_queue(QueueName=Q); set a Policy allowing Principal Service events.amazonaws.com to sqs:SendMessage on the queue ARN.
4. events.put_rule(Name=N, EventPattern={"source":["aws.codecommit"],"detail-type":["CodeCommit Repository State Change"],"resources":[<repo ARN>]}, State='ENABLED'); events.put_targets(Rule=N, Targets=[{'Id':'q','Arn':<queue ARN>}]) -> FailedEntryCount 0.
5. cc.put_file(repositoryName=R, branchName='main', filePath='seed.txt', fileContent=b'seed\n', commitMessage='seed') -> 200 with a commitId.
6. Long-poll the queue: expect a matching envelope within seconds with detail.event 'referenceCreated', detail.referenceName 'main', detail.referenceFullName 'refs/heads/main', detail.commitId = that commitId. Observe: nothing arrives; the poll runs to its deadline.
7. Re-replay the check id in trace_ids to confirm a fix (it also grades the accepted-update 'referenceUpdated' event, the ParentCommitIdOutdatedException refusal and the no-leak hold).

## Resolution

Cause 1 is DECLINED: the publication the cause reports as absent is MADE, and every observable the
scenario reads is served by this checkout. The difference the replay reports is the WALL CLOCK the
check's own long polls consume against the harness's 60 s cap — not a value, a status, a message, an
envelope member or a delivery.

The reference-write path publishes at the ONE place a reference moves
(`Repository::set_branch_tip` / `commit_on_branch`) and the one place it is removed
(`remove_branch_tip`), rendered by `src/state/repository_state_events.rs` and delivered by
`src/state/event_bus.rs`, so `PutFile`, `CreateCommit`, `CreateBranch`, `DeleteFile`,
`DeleteBranch`, the branch and pull-request merges and the git transport's push each publish the
envelope their write owes, and a refused write publishes nothing.

Measured by driving the recorded wiring against the binary a client STARTS (request authentication
on, signed calls, a default-bus rule on `source`/`detail-type`/the repository ARN, a queue granting
`events.amazonaws.com` `sqs:SendMessage` conditioned `ArnLike` on
`arn:*:events:<region>:<account>:rule/*`, and the recorded consumer's own drain —
`MaxNumberOfMessages` 10 with a five second wait, looped until a receive hands over nothing):

- the whole wiring was in place 68 ms after the first call;
- the branch-creating write's envelope was handed over by the FIRST receive after the call, with
  `detail.event` `referenceCreated`, `referenceName` `main`, `referenceFullName` `refs/heads/main`,
  `referenceType` `branch`, the repository's ARN as the single `resources` entry and the commit id
  the write's own answer reported;
- the fast-forward write's envelope arrived the same way, with `referenceUpdated` and the previous
  tip as `oldCommitId`;
- the write naming a parent the branch had moved past answered HTTP 400
  `ParentCommitIdOutdatedException` with AWS's fixed sentence group, and the queue handed over
  nothing for it.

Those four legs took 20.9 s, of which 20.0 s was the four receives that END each drain: a receive on
an EMPTY queue honours the wait its caller asked for — "the duration (in seconds) for which the call
waits for a message to arrive in the queue before returning. If a message is available, the call
returns sooner than `WaitTimeSeconds`" (`ReceiveMessageRequest$WaitTimeSeconds`) — so each of the
check's drains costs five seconds whatever is delivered, here and on AWS alike, and the check makes
more of them than fit the harness's cutoff. Returning early from an empty receive is the only lever
left on that cutoff and it would be a fidelity regression.

What this change adds is the reading the existing coverage left unpinned. The suites that already
read this chain look again up to thirty times before calling an envelope undelivered, so a delivery
made on some later look would pass them while leaving the recorded consumer — which polls ONCE per
write — with nothing. `core/router/tests/all/codecommit_reference_event_within_one_consumer_poll.rs`
requires each accepted write's envelope to be in the answer of the SINGLE `ReceiveMessage` made after
it, over `PutFile` creating and moving a branch, `CreateBranch`, `DeleteFile` and `DeleteBranch`, and
requires the accepted write after a refused one to be the only envelope that poll holds.
