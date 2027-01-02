Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-create-queue-policy-eight-actions-in-a-statement
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-create-queue-policy-eight-actions-in-a-statement sqs-queue-policy-repeated-and-wildcard-action-entries sqs-add-permission-onto-a-twenty-statement-policy
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|CreateQueue|4xx->2xx|$.__type
Issue-Key: sqs|CreateQueue|4xx->2xx|$.message
Issue-Key: sqs|CreateQueue|4xx->2xx|$headers.x-amzn-query-error
Issue-Key: sqs|CreateQueue|4xx->2xx|status
Issue-Key: sqs|SetQueueAttributes|4xx->2xx|$
Issue-Key: sqs|SetQueueAttributes|4xx->2xx|$headers.x-amzn-query-error
Issue-Key: sqs|SetQueueAttributes|4xx->2xx|status
Issue-Key: sqs|GetQueueUrl|4xx->2xx|$.__type
Issue-Key: sqs|GetQueueUrl|4xx->2xx|$.message
Issue-Key: sqs|GetQueueUrl|4xx->2xx|$headers.x-amzn-query-error
Issue-Key: sqs|GetQueueUrl|4xx->2xx|status
Issue-Key: sqs|DeleteQueue|4xx->2xx|status
Issue-Key: sqs|GetQueueAttributes|2xx->2xx|$.Attributes.Policy
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# sqs queue policy limits and stored policy document diverge from AWS

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateQueue

## Description
The emulator never applies AWS's per-statement action-count limit to the queue `Policy` attribute, so queues and policies AWS refuses are accepted, and the policy document it stores for AddPermission is not the document AWS reads back. 5 causes, all on the SQS queue-policy path.

Cause 1 of 5 — CreateQueue accepts a Policy statement carrying more than 7 actions.
AWS: recorded behavior only (the Smithy model constrains Attributes only as a QueueAttributeMap; it declares no action-count trait). A CreateQueue whose Policy attribute contains a statement whose Action list holds more entries than the per-statement maximum is refused with HTTP 400, `__type` `com.amazon.coral.service#InvalidParameterValueException`, header `x-amzn-query-error: InvalidParameterValue;Sender`, and message `8 actions were found in a statement from the submitted policy, max allowed is 7`. Fixed text of that message: `<n> actions were found in a statement from the submitted policy, max allowed is 7` — only `<n>`, the number of action entries counted in the offending statement, comes from the request; the trailing `7` is AWS's fixed per-statement limit. No queue is created.
Emulator: answers HTTP 200 with a QueueUrl; no `__type`, no message, no `x-amzn-query-error` header, and the queue is created.
Why: a client that relies on AWS refusing an over-limit policy at creation time sees the queue succeed, keeps a policy AWS would never store, and never surfaces the InvalidParameterValue the SDK would raise — the over-limit policy only fails later (or never) against real AWS.
Fix: the Policy-attribute validation shared by CreateQueue's attribute handling in the sqs service crate — count the Action entries of each statement before the queue is created and raise InvalidParameterValue.
Traces: sqs-create-queue-policy-eight-actions-in-a-statement#task#1.

Cause 2 of 5 — SetQueueAttributes accepts the same over-limit statement instead of refusing it OverLimit.
AWS: Smithy: SetQueueAttributes declares error `com.amazonaws.sqs#OverLimit` (awsQueryError code `OverLimit`, httpResponseCode 403); its doc: "The specified action violates a limit." Recorded behavior: a SetQueueAttributes whose Policy statement lists more action entries than the maximum is refused with HTTP 403, `__type` `com.amazonaws.sqs#OverLimit`, header `x-amzn-query-error: OverLimit;Sender`, and the same message text as Cause 1 (`<n> actions were found in a statement from the submitted policy, max allowed is 7`). The recording shows AWS counts the raw entries of the Action list — repeated action names and wildcard entries each count, they are not de-duplicated or collapsed before the limit is applied.
Emulator: answers HTTP 200 with an empty body, no `x-amzn-query-error` header, and stores the policy.
Why: the same over-limit policy a client cannot create is also silently installable on an existing queue, and the client sees success where AWS raises OverLimit — note also that AWS uses a DIFFERENT error class for this same fault on this operation (403 OverLimit) than on CreateQueue (400 InvalidParameterValue), so a fix that raises one code everywhere stays divergent.
Fix: SetQueueAttributes' Policy validation in the sqs service crate (the same per-statement counter as Cause 1, raising OverLimit/403 on this operation).
Traces: sqs-queue-policy-repeated-and-wildcard-action-entries#task#2 (and #task#4).

Cause 3 of 5 — GetQueueUrl answers 200 for the queue the refused CreateQueue should never have created.
AWS: Smithy: GetQueueUrl declares `com.amazonaws.sqs#QueueDoesNotExist` (awsQueryError `AWS.SimpleQueueService.NonExistentQueue`, httpResponseCode 400). Because the CreateQueue of Cause 1 is refused, the queue name resolves to nothing and GetQueueUrl answers HTTP 400, `__type` `com.amazonaws.sqs#QueueDoesNotExist`, header `x-amzn-query-error: AWS.SimpleQueueService.NonExistentQueue;Sender`, message `The specified queue does not exist.` (entirely fixed text).
Emulator: answers HTTP 200 and returns a QueueUrl for the queue it wrongly created.
Why: existence reads disagree with AWS for every name whose creation AWS refuses; a client probing for a queue it failed to create is told the queue exists. Follow-on of Cause 1 — enforcing Cause 1 restores this step, but it must be re-replayed to confirm.
Fix: no separate fix expected; CreateQueue's Policy validation (Cause 1).
Traces: sqs-create-queue-policy-eight-actions-in-a-statement#task#2.

Cause 4 of 5 — DeleteQueue answers 200 for that same never-created queue.
AWS: Smithy: DeleteQueue declares `com.amazonaws.sqs#QueueDoesNotExist` (awsQueryError `AWS.SimpleQueueService.NonExistentQueue`, 400). With the CreateQueue refused, deleting that queue URL is refused with HTTP 400.
Emulator: answers HTTP 200.
Why: a teardown that should report the queue absent reports a successful delete, so a client cannot distinguish "never created" from "deleted". Follow-on of Cause 1.
Fix: no separate fix expected; CreateQueue's Policy validation (Cause 1).
Traces: sqs-create-queue-policy-eight-actions-in-a-statement#teardown#6.

Cause 5 of 5 — the Policy read back after AddPermission onto a twenty-statement policy is not the document AWS stores.
AWS: Smithy: AddPermission declares `com.amazonaws.sqs#OverLimit` (403) for the permission limit and returns no body; the resulting document is observed through GetQueueAttributes' `Attributes.Policy`. Recorded behavior only: after an AddPermission against a queue whose Policy already carries twenty statements, GetQueueAttributes returns a policy document whose envelope is `"Version":"2008-10-17"` with an empty `"Id":""` member, and whose `Statement` array holds exactly the statements AWS retained, each rendered with `Effect`, `Principal.AWS` as the account-root ARN, a single-string `Action`, and `Resource` as the queue ARN. The Sid values and the queue ARN in any one recording are request/state-derived values, not requirements; the requirement is the envelope AWS re-serializes and which statements survive the AddPermission.
Emulator: GetQueueAttributes answers 200 but `$.Attributes.Policy` does not match that document (replay reports `$.Attributes.Policy: value_mismatch` for this step).
Why: a client that reads its queue policy back after AddPermission — to audit it, to edit-and-reput it, or to diff it — gets a document that differs from AWS's, so round-tripping the policy through GetQueueAttributes/SetQueueAttributes does not reproduce the grants AWS holds.
Hypothesis: the emulator stores the caller's submitted document rather than re-serializing AWS's normalized envelope and the retained statement set.
Fix: AddPermission's policy-mutation and policy serialization in the sqs service crate's queue state (the stored `Policy` attribute), so the document GetQueueAttributes serves is AWS's normalized document.
Traces: sqs-add-permission-onto-a-twenty-statement-policy#task#7.

Related open issues that do NOT cover these causes: `20261225T230708Z-sqs-attribute-refusal-precedence-wrong-attribute-and-wrong.md` (which attribute/error is chosen when several attributes are faulty — it owns the precedence clusters, not the un-enforced action-count limit) and `20261226T203014Z-sqs-getqueueattributes-reports-approximatenumberofmessages-0-on-the-queue--r2.md` (which owns the GetQueueAttributes body mismatch in the repeated-action fixture).

## Evidence
Replay of trace_set simparity-wire-aws-v1 (emulator up, /__admin/health 200):

Cause 1 — sqs-create-queue-policy-eight-actions-in-a-statement#task#1 CreateQueue:
  expected status 400, got 200
  $.__type: expected 'com.amazon.coral.service#InvalidParameterValueException', got None
  $.message: expected '8 actions were found in a statement from the submitted policy, max allowed is 7', got None
  $headers.x-amzn-query-error: expected 'InvalidParameterValue;Sender', got None

Cause 2 — sqs-queue-policy-repeated-and-wildcard-action-entries#task#2 SetQueueAttributes (also #task#4):
  expected status 403, got 200
  $: empty_body (expected {'__type': 'com.amazonaws.sqs#OverLimit', 'message': '8 actions were found in a statement from the submitted policy, max allowed is 7'}, got {})
  $headers.x-amzn-query-error: expected 'OverLimit;Sender', got None
  (the submitted statement lists 8 Action entries of which 4 are repeats — AWS counts them all)

Cause 3 — sqs-create-queue-policy-eight-actions-in-a-statement#task#2 GetQueueUrl:
  expected status 400, got 200
  $.__type: expected 'com.amazonaws.sqs#QueueDoesNotExist', got None
  $.message: expected 'The specified queue does not exist.', got None
  $headers.x-amzn-query-error: expected 'AWS.SimpleQueueService.NonExistentQueue;Sender', got None

Cause 4 — sqs-create-queue-policy-eight-actions-in-a-statement#teardown#6 DeleteQueue:
  expected status 400, got 200

Cause 5 — sqs-add-permission-onto-a-twenty-statement-policy#task#7 GetQueueAttributes:
  status 200 both; $.Attributes.Policy: value_mismatch
  expected document envelope: {"Version":"2008-10-17","Id":"","Statement":[{"Sid":"Held00","Effect":"Allow","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":"sqs:GetQueueAttributes","Resource":"<queue arn>"}, ... ]} — the retained statements only (the recording's statement list skips the Sid that AddPermission displaced)

Smithy model (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json):
  SetQueueAttributes errors include OverLimit {awsQueryError: OverLimit, httpResponseCode 403} and QueueDoesNotExist {AWS.SimpleQueueService.NonExistentQueue, 400}
  CreateQueue errors include InvalidAttributeValue (400) — no action-count trait is modeled, so the limit is recorded behavior
  AddPermission errors include OverLimit (403)

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture sqs-create-queue-policy-eight-actions-in-a-statement, step task#1 — CreateQueue with an Attributes.Policy whose single statement lists 8 actions. Observe 200 + QueueUrl instead of 400 InvalidParameterValue with '8 actions were found in a statement from the submitted policy, max allowed is 7'.
4. Cause 2: replay sqs-queue-policy-repeated-and-wildcard-action-entries, step task#2 — SetQueueAttributes with a Policy statement whose Action list holds 8 entries (4 of them repeats). Observe 200 with an empty body instead of 403 OverLimit.
5. Causes 3 and 4: continue sqs-create-queue-policy-eight-actions-in-a-statement to task#2 (GetQueueUrl) and teardown#6 (DeleteQueue) — both answer 200 because the queue of step 3 exists in the emulator; AWS answers 400 QueueDoesNotExist for both.
6. Cause 5: replay sqs-add-permission-onto-a-twenty-statement-policy to step task#7 — GetQueueAttributes with AttributeNames=[Policy] and compare the returned document to the recorded one.
