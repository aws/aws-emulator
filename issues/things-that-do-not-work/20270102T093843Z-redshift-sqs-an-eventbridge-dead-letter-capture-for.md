Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive
Issue-Key: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive|run#17|AssertionError|assert error_code == "NO_PERMISSIONS", (
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.sqs#AmazonSQS
Issue-Commit: cfdde156d8bbd4518aa0b63a783f224ffa47dba5

# redshift__sqs: an EventBridge dead-letter capture for a policy-less SQS target is classified ERROR_CODE=NO_RESOURCE instead of NO_PERMISSIONS

> _Note: this issue was identified against the code base at commit `cfdde156d8bbd4518aa0b63a783f224ffa47dba5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Cause 1 of 1: the emulator's EventBridge rule-target delivery path misclassifies an authorization failure against an existing SQS target as a missing-resource failure when it writes the dead-letter message. Failing check id: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive.

AWS: recorded behavior only — the dead-letter message attributes EventBridge stamps on a failed target delivery are not in any Smithy model (smithy_query over the eventbridge/sqs models exposes PutEvents/PutTargets/DeadLetterConfig shapes but no DLQ attribute vocabulary), so the requirement comes from AWS's documented dead-letter-queue behavior and from the recording. When a rule fires and the target SQS queue EXISTS but its resource policy does not allow events.amazonaws.com to sqs:SendMessage on it, EventBridge cannot invoke the target, gives up (here MaximumRetryAttempts=0), and writes the event to the target's DeadLetterConfig queue with the message attributes RULE_ARN (the firing rule's ARN), TARGET_ARN, ERROR_CODE and ERROR_MESSAGE. For a permission failure the ERROR_CODE attribute carries the fixed string 'NO_PERMISSIONS'. 'NO_RESOURCE' is the distinct code AWS uses for the other class of failure — the target resource does not exist at all. The variable parts of the capture are the rule ARN, the target ARN and the event body; the codes themselves are fixed text and are the classification contract.

Emulator: the dead-letter capture happens and carries the correct event body and the correct RULE_ARN (both of those assertions passed), but the ERROR_CODE message attribute is the string 'NO_RESOURCE'. Replay output: AssertionError: expected ERROR_CODE=NO_PERMISSIONS (missing SQS resource policy), got 'NO_RESOURCE'. The queue in question was created by CreateQueue in the same check and was readable by GetQueueAttributes/ReceiveMessage throughout, so it plainly existed; the only thing wrong with it was the absent queue policy, and after SetQueueAttributes granted that policy the very next event was delivered to the same queue.

Why: a client relying on AWS's behavior reads ERROR_CODE off the dead-letter message to decide what to repair. NO_PERMISSIONS tells an operator or an automated remediation to fix the target's resource policy / trust of events.amazonaws.com; NO_RESOURCE tells it the target is gone and to recreate it or re-point the rule. Against the emulator every permission-denied delivery is reported as a vanished resource, so policy misconfiguration is invisible and remediation is aimed at the wrong thing — and alarms/filters keyed on NO_PERMISSIONS never fire.

Fix: the EventBridge target-delivery component — the rule-target dispatch path that classifies a delivery failure and constructs the dead-letter message's attributes. It must distinguish 'target resource not found' from 'target found but the invocation was refused by the target's resource policy' and stamp ERROR_CODE accordingly, rather than collapsing every unsuccessful SQS SendMessage into NO_RESOURCE. The SQS-side authorization decision (queue exists, policy denies) has to be propagated back to the dispatcher as a denial rather than as an absence.

Traces: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive (the only failing check grounding this issue; the other two redshift__sqs failures in this run are OWNED by 20261204T022259Z-redshift-sqs-a-withevent-true-data-api-statement.md and are not part of this cause). No open issue covers this classification: 20261215T115412Z-events-2-net-new-causes-a-disabled-rule.md concerns a DISABLED rule producing NO dead-letter verdict at all, which is a different cause — here the letter is produced and only its ERROR_CODE diverges.

## Evidence
Check: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive [mismatch]

Setup performed by the check:
  - CreateQueue dlq + CreateQueue target (target intentionally left with NO queue policy)
  - PutRule (pattern source=['sim2real.dlqtest'], detail-type=['DLQ Capture Test'], State=ENABLED)
  - SetQueueAttributes on the DLQ granting events.amazonaws.com sqs:SendMessage for the rule ARN
  - PutTargets target -> target queue ARN with DeadLetterConfig.Arn = dlq ARN, RetryPolicy {MaximumRetryAttempts: 0, MaximumEventAgeInSeconds: 60}
  - PutEvents one entry matching the pattern

Expected (AWS): one message on the DLQ whose Body carries the event detail, with MessageAttributes RULE_ARN = the rule's ARN and ERROR_CODE = "NO_PERMISSIONS" (fixed text; the rule/target ARNs and the event body are the variable parts taken from the request and state).

Actual (emulator): the DLQ message arrives, Body/detail token matches, RULE_ARN matches, but
  AssertionError: expected ERROR_CODE=NO_PERMISSIONS (missing SQS resource policy), got 'NO_RESOURCE'
  at check_redshift__sqs_sqs_dead_letter_queue_captures_failed_eventbridge_delivery_positive.py line 61

Corroboration that the target resource existed: the same queue URL answered GetQueueAttributes (QueueArn) before the rule was wired, answered ReceiveMessage during the absence assertion, and — after SetQueueAttributes installed the identical policy on it — received the follow-up event successfully. Only the resource policy was missing, so the failure class is authorization, not absence.

## Steps to Reproduce
1. sqs.create_queue(QueueName=<dlq>) and sqs.create_queue(QueueName=<target>); read each QueueArn with get_queue_attributes.
2. events.put_rule(Name=<rule>, EventPattern={"source":["sim2real.dlqtest"],"detail-type":["DLQ Capture Test"]}, State="ENABLED").
3. sqs.set_queue_attributes on the DLQ ONLY, with a Policy allowing Principal Service events.amazonaws.com, Action sqs:SendMessage, Resource <dlq arn>, Condition ArnEquals aws:SourceArn = <rule arn>. Leave the target queue with no policy.
4. events.put_targets(Rule=<rule>, Targets=[{Id:"1", Arn:<target arn>, DeadLetterConfig:{Arn:<dlq arn>}, RetryPolicy:{MaximumRetryAttempts:0, MaximumEventAgeInSeconds:60}}]).
5. events.put_events(Entries=[{Source:"sim2real.dlqtest", DetailType:"DLQ Capture Test", Detail:'{"token":"..."}'}]).
6. sqs.receive_message(QueueUrl=<dlq url>, MaxNumberOfMessages=10, WaitTimeSeconds=5, MessageAttributeNames=["All"]).
7. Inspect MessageAttributes.ERROR_CODE.StringValue: AWS gives "NO_PERMISSIONS"; the emulator gives "NO_RESOURCE".
