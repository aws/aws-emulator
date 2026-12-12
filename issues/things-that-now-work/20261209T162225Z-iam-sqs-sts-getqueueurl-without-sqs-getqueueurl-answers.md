Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__sqs__sts.get-queue-url-by-name-denied-to-a-send-only-role-while-a-granted-twin-resolves
Issue-Key: iam__sqs__sts.get-queue-url-by-name-denied-to-a-send-only-role-while-a-granted-twin-resolves|run#24|AssertionError|assert denied == expected, f"the name lookup without sqs:GetQueueUrl gave {denied!r}, expected {expected!r}"
Issue-Commit: 9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490

# iam__sqs__sts: GetQueueUrl without sqs:GetQueueUrl answers AccessDenied instead of masking the queue as AWS.SimpleQueueService.NonExistentQueue

> _Note: this issue was identified against the code base at commit `9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetQueueUrl

## Description
One net-new root cause, grounded in the failing check under the `iam__sqs__sts` heading.

--- Cause 1 of 1: an unauthorized name lookup is reported as an authorization failure rather than as a non-existent queue ---
AWS: Smithy (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json) models QueueDoesNotExist with httpError 400 and awsQueryError code AWS.SimpleQueueService.NonExistentQueue, documented as "Ensure that the QueueUrl is correct and that the queue has not been deleted". Recorded behavior for GetQueueUrl called by a principal whose identity policy does not grant sqs:GetQueueUrl on the queue is that refusal, with the message "The specified queue does not exist or you do not have access to it." — entirely fixed text with no variable part: the existence of the queue is deliberately NOT disclosed, and the two causes (gone vs not permitted) are deliberately indistinguishable. A granted twin role resolving the same name must still succeed.
Emulator: answers code AccessDenied with an IAM-style explanation, "User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: sqs:getqueueurl on resource: <queue ARN> because no identity-based policy allows the sqs:getqueueurl action" — a different error code, a different HTTP class, and a message that confirms the queue exists and names its full ARN to a caller that has no permission on it.
Why: two things break. A client that handles AWS.SimpleQueueService.NonExistentQueue to mean "resolve this name some other way / provision it" instead sees an AccessDenied it classifies as a hard authorization failure and stops. And the masking is a confidentiality property: the emulator's message leaks the queue's existence and ARN (and the caller's assumed-role session identity) in exactly the case AWS hides them, so a principal can enumerate queue names it may not read.
Fix: the GetQueueUrl handler's authorization path — when the caller is not authorized for sqs:GetQueueUrl on the resolved queue, return the QueueDoesNotExist refusal (AWS.SimpleQueueService.NonExistentQueue, 400) with the message "The specified queue does not exist or you do not have access to it.", rather than surfacing the identity-policy denial; the granted-role path must stay unchanged.
Traces: iam__sqs__sts.get-queue-url-by-name-denied-to-a-send-only-role-while-a-granted-twin-resolves.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1): service heading `### iam__sqs__sts`; the check is not marked ALREADY FILED or OWNED.

  [mismatch] iam__sqs__sts.get-queue-url-by-name-denied-to-a-send-only-role-while-a-granted-twin-resolves
    "AssertionError: the name lookup without sqs:GetQueueUrl gave ('AccessDenied', 'User: arn:aws:sts::000000000000:assumed-role/sim2real-xsvc-sendonly-<id>/sim2real-name-lookup is not authorized to perform: sqs:getqueueurl on resource: arn:aws:sqs:us-west-2:000000000000:sim2real-xsvc-lookup-<id> because no identity-based policy allows the sqs:getqueueurl action'), expected ('AWS.SimpleQueueService.NonExistentQueue', 'The specified queue does not exist or you do not have access to it.')"

Message anatomy: the required message "The specified queue does not exist or you do not have access to it." is wholly fixed text — it contains no queue name, ARN, principal or per-run value, which is precisely the point of the masking. The role names, session name, account and queue ARN in the emulator's message are this run's values; the divergence is the error code and the disclosure, not those strings.

Model evidence: QueueDoesNotExist = httpError 400, awsQueryError code AWS.SimpleQueueService.NonExistentQueue; it is a modelled error of the queue-name/URL resolution operations.

## Steps to Reproduce
1. git clone the repo and let the behavioral suite build and boot the emulator.
2. Replay the behavioral suite (simparity-behavioral-aws-v1) and look at the `### iam__sqs__sts` section.
3. Re-replay iam__sqs__sts.get-queue-url-by-name-denied-to-a-send-only-role-while-a-granted-twin-resolves: create a queue; create a role whose identity policy grants sqs:SendMessage only (no sqs:GetQueueUrl) and a twin role that also grants sqs:GetQueueUrl; assume each with sts:AssumeRole.
4. Call GetQueueUrl with the queue's name as the send-only role. It must be refused with code AWS.SimpleQueueService.NonExistentQueue and message exactly "The specified queue does not exist or you do not have access to it." — not AccessDenied, and the message must not name the queue, its ARN or the caller.
5. Call GetQueueUrl with the same name as the granted twin role; it must still resolve to the queue's URL.
