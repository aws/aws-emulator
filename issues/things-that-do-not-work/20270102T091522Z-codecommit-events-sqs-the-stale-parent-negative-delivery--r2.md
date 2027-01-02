Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event
Issue-Key: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event|_drain#45|Timeout|resp = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 28b64bb40cc99bd6d8caab97667e3952919264d3

# codecommit__events__sqs: the stale-parent negative-delivery check reaches no verdict — no 'CodeCommit Repository State Change' event ever reaches the rule's SQS target

> _Note: this issue was identified against the code base at commit `28b64bb40cc99bd6d8caab97667e3952919264d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutFile

## Description
Cause 1 of 1: a CodeCommit write that moves a reference publishes no 'CodeCommit Repository State Change' event on the default event bus, so a consumer wired through an EventBridge rule to an SQS queue waits forever and the whole check is killed by the replay budget before it ever grades the negative-delivery property it exists for.

Note: the open issue 20261022T171422Z-codecommit-events-sqs-codecommit-createbranch-is-a-501-stub-and-no.md describes a CodeCommit-eventing gap and lists this same check id, but the replay report did not mark this failure as owned by it, so it is filed here and that issue is named rather than assumed to cover it.

AWS: recorded behavior only — CodeCommit eventing is not expressed in the Smithy model (com-amazonaws-codecommit-codecommit-20150413 models PutFile/GetBranch/GetFile and the ParentCommitIdOutdatedException and FileDoesNotExistException error shapes, but no event publication). AWS CodeCommit publishes 'CodeCommit Repository State Change' events with source 'aws.codecommit' to the default event bus with no opt-in whenever an accepted write moves a reference. The event's resources list carries the repository ARN, and its detail carries event ('referenceCreated' for the write that creates refs/heads/<branch>, 'referenceUpdated' for a write onto a branch that already exists), referenceName (the bare branch name), referenceFullName ('refs/heads/<branch>') and commitId (exactly the commit id PutFile returned). A PutFile refused for a stale parentCommitId moves no reference and publishes nothing.

Emulator: the check never reaches an assertion — the suite reports 'Check timed out after 60.0s' while the check long-polls (sqs.receive_message with WaitTimeSeconds) the SQS target of an EventBridge rule whose pattern is {source: ['aws.codecommit'], detail-type: ['CodeCommit Repository State Change'], resources: [<repo ARN>]}. The first poll in the check is its positive control — the branch-creating PutFile — and it is still unsatisfied when the budget expires, so none of the downstream assertions (the referenceCreated/referenceUpdated detail, the ParentCommitIdOutdatedException refusal, the frozen branch tip, the withheld event) is ever evaluated. Hypothesis: the codecommit service publishes no EventBridge events at all, so the positive control can never be satisfied and the check burns its whole deadline.

Why: every event-driven CodeCommit integration is dead — a build triggered by a push, a mirroring consumer, an audit pipeline all see nothing happen. Worse, a consumer cannot distinguish 'no event because the write was refused' (the property under test) from 'this service never emits events', so a client cannot even write a correct negative test against the emulator.

Fix: event publication in the codecommit crate's reference-moving write path (PutFile, DeleteFile, CreateCommit and the branch/ref writers), emitting a 'CodeCommit Repository State Change' envelope onto the EventBridge default bus only after the write is accepted, with detail.event distinguishing referenceCreated from referenceUpdated and detail.commitId equal to the commit id the call returned.

Traces: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event.

## Evidence
Expected: within seconds of an accepted cc.put_file onto branch 'main', the queue targeted by the rule carries an EventBridge envelope with source 'aws.codecommit', detail-type 'CodeCommit Repository State Change', the repository ARN in resources, and detail {event: 'referenceCreated', referenceName: 'main', referenceFullName: 'refs/heads/main', commitId: <the id PutFile returned>}; a later accepted write on the same branch carries detail.event 'referenceUpdated'; a PutFile refused with ParentCommitIdOutdatedException carries no event at all.

Actual: no message is ever observed. The suite reports 'Check timed out after 60.0s' with the check still inside its first positive-control poll (_drain -> sqs.receive_message on the rule's target queue), so the verdict for the refusal leg is never produced.

## Steps to Reproduce
1. Boot the emulator and point botocore at it.
2. cc.create_repository(repositoryName=R).
3. Create an SQS queue, give it a policy allowing events.amazonaws.com to sqs:SendMessage, and put an EventBridge rule on {'source': ['aws.codecommit'], 'detail-type': ['CodeCommit Repository State Change'], 'resources': [<repo ARN>]} with that queue as its only target (put_targets must report FailedEntryCount 0).
4. cc.put_file(repositoryName=R, branchName='main', filePath='seed.txt', fileContent=b'seed\n', commitMessage='seed') -> expect a matching message on the queue within seconds carrying detail.event 'referenceCreated' and detail.commitId equal to the returned commitId; observe no message (the poll runs to the deadline).
5. Re-replay the check id in trace_ids.
