Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__scheduler__sqs.key-policy-bound-to-one-schedule-arn-context-rejects-a-sibling-schedule
Issue-Key: kms__scheduler__sqs.key-policy-bound-to-one-schedule-arn-context-rejects-a-sibling-schedule|run#30|Timeout|got = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=10)
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.scheduler#AWSChronosService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 0079a210a6ff887d5e76383198c3d86f7062f4df

# kms__scheduler__sqs: a schedule admitted by an encryption-context-scoped KMS key policy never delivers to its SQS target, so the check never reaches its delivery assertions

> _Note: this issue was identified against the code base at commit `0079a210a6ff887d5e76383198c3d86f7062f4df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
One net-new cause in the KMS-encrypted schedule delivery path. (Related but NOT covering this check: 20261217T025403Z-kms-scheduler-an-hmac-key-s-refusal-is.md carries the encryption-context *refusal* cause under check id kms__scheduler.key-policy-on-schedule-arn-context-admits-named-schedule-and-other-schedule-rejected, and 20261223T144305Z / 20261226T073137Z carry SQS non-delivery for plain and templated scheduler__sqs targets. Neither carries this check's replay key, and this check exercises the positive leg of the context-scoped key: the ADMITTED schedule must actually fire.)

Cause 1 of 1: a one-time at() schedule whose KmsKeyArn is a key whose policy admits exactly that schedule's ARN as the aws:scheduler:schedule:arn encryption context is accepted, but no occurrence ever reaches the SQS target, so the schedule's delivery and its Target.Input context-variable substitution are never observable.
AWS: Scheduler encrypts a schedule's payload under the customer managed key with an encryption context whose key is 'kms:EncryptionContext:aws:scheduler:schedule:arn' set to that schedule's ARN, so a key policy that denies kms:Encrypt/kms:Decrypt/kms:GenerateDataKey whenever that context is not the chosen schedule's ARN still admits the chosen schedule: at its at() time Scheduler assumes Target.RoleArn, decrypts under the key and performs exactly one sqs:SendMessage to Target.Arn, with the reserved context variable <aws.scheduler.schedule-arn> in Target.Input replaced by the firing schedule's ARN — so the queue receives exactly one message whose body is the Input with that ARN substituted. Reference: EventBridge Scheduler encryption-at-rest and context-variables documentation; Smithy (scheduler): CreateSchedule accepts KmsKeyArn and Target{Arn,RoleArn,Input} and returns ScheduleArn. The sibling leg (a second schedule on the same key, which the policy's StringNotEquals condition excludes) must be refused with 400 ValidationException 'Unable to access the KMS key <key-arn>. Check that the key exists, and that the IAM principal you use to call EventBridge Scheduler has permission to access the key, then try again.' — fixed text apart from <key-arn>, taken from the request's KmsKeyArn.
Emulator: the check does not reach its final assertions at all: it is killed by the harness at 60.0s while polling the target queue with sqs:ReceiveMessage, i.e. no message is observed for the admitted schedule. The earlier legs do not fail, so the refusal assertions for the excluded sibling were satisfied before the wait began; what is missing is the fire itself.
Hypothesis (not stated by the model or by any recorded response): the same non-firing scheduler timer behind the open scheduler__sqs non-delivery issues also governs a KMS-encrypted schedule, so no occurrence is produced and the queue stays empty for the whole observation window.
Why: a client that fences a key to a single schedule to isolate tenants gets a schedule that is accepted and reported as encrypted under that key but never does any work, and nothing it was supposed to send arrives; the <aws.scheduler.schedule-arn> substitution a consumer keys on is never produced either.
Fix: the scheduler crate's occurrence/dispatch path for a schedule carrying KmsKeyArn — the at() occurrence must fire, decrypt under the key with the schedule-ARN encryption context, substitute the reserved context variables into Target.Input and perform the SendMessage against the target queue.
Traces: kms__scheduler__sqs.key-policy-bound-to-one-schedule-arn-context-rejects-a-sibling-schedule

## Evidence
Check kms__scheduler__sqs.key-policy-bound-to-one-schedule-arn-context-rejects-a-sibling-schedule (mismatch):
  Error: Check timed out after 60.0s

The check's sequence is: create a symmetric key whose policy denies kms:Encrypt/Decrypt/GenerateDataKey when 'kms:EncryptionContext:aws:scheduler:schedule:arn' != the chosen schedule's ARN; create the target queue and the execution role (sqs:SendMessage + kms:Decrypt); CreateSchedule(<chosen>, KmsKeyArn=<key>, ScheduleExpression=at(<now+75s>), Target={Arn:<queue arn>, RoleArn:<role>, Input:{"from":"<aws.scheduler.schedule-arn>"}}); assert the sibling CreateSchedule is refused and does not read back; then poll ReceiveMessage for the chosen schedule's one message and assert its body is {"from": "<chosen schedule arn>"}.

expected: exactly one message in the queue whose body is Target.Input with <aws.scheduler.schedule-arn> replaced by the firing schedule's ARN
actual:   no message is ever returned by ReceiveMessage; the check is terminated at the 60.0s harness budget while still polling, so the delivery and substitution assertions are never evaluated. The assertions that precede the wait (the sibling's ValidationException refusal and its ResourceNotFoundException read-back) did not fail.

## Steps to Reproduce
1. Boot the emulator.
2. kms:CreateKey (symmetric) with a policy that allows the account root kms:* and denies kms:Encrypt/kms:Decrypt/kms:GenerateDataKey with Condition StringNotEquals {"kms:EncryptionContext:aws:scheduler:schedule:arn": "arn:aws:scheduler:<region>:<account>:schedule/default/<chosen>"}.
3. sqs:CreateQueue and read its QueueArn; iam:CreateRole trusted by scheduler.amazonaws.com with an inline policy allowing sqs:SendMessage on that queue and kms:Decrypt on the key.
4. scheduler:CreateSchedule(Name=<chosen>, KmsKeyArn=<key arn>, FlexibleTimeWindow={Mode:OFF}, ScheduleExpression=at(<now + short lead>), ScheduleExpressionTimezone=UTC, Target={Arn:<queue arn>, RoleArn:<role arn>, Input:'{"from":"<aws.scheduler.schedule-arn>"}'}).
5. After the at() time passes, poll sqs:ReceiveMessage on the queue. Expect exactly one message with body {"from":"arn:aws:scheduler:<region>:<account>:schedule/default/<chosen>"}; observe that the queue stays empty for the whole observation window.
