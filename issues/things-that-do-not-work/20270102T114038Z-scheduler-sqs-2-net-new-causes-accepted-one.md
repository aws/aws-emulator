Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers
Issue-Key: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers|_first_message#35|AssertionError|raise AssertionError(f"no message reached the FIFO queue within {budget_s:.0f}s")
Issue-Key: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers|_await#30|AssertionError|raise AssertionError(f"the standard queue received nothing within {budget_s:.0f}s")
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService com.amazonaws.sqs#AmazonSQS
Issue-Commit: b9c2929a68cb54f849b2de3790b6a29d19ef09dc

# scheduler__sqs: 2 net-new causes — accepted one-time at() schedules with SQS queue targets never perform SendMessage (FIFO target with SqsParameters.MessageGroupId, and plain standard-queue target)

> _Note: this issue was identified against the code base at commit `b9c2929a68cb54f849b2de3790b6a29d19ef09dc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
TWO net-new root causes, both under the service heading `### scheduler__sqs`, both grounded in failing behavioral checks of this replay that are neither blocked by an unimplemented scaffold stub nor marked OWNED by an open issue. The two other scheduler__sqs failures in this run are skipped: `scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers` is OWNED by the open issue 20261223T144305Z-scheduler-sqs-an-accepted-one-time-at-schedule.md, and `scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers` / `scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers` carry replay keys no open issue holds. The resolved issue 20261221T132856Z-scheduler-sqs-3-net-new-causes-sqs-targets.md claimed to close exactly these two shapes; a resolved issue does not cover a live failure, and the non-delivery is live again on this checkout. This is NOT reported as a regressed refusal: every refusal and read-back leg of both checks still PASSES — the divergence is the missing occurrence/invocation.

=== Cause 1 of 2: a one-time at() schedule whose Target names a FIFO queue ARN, an execution role, an Input and SqsParameters.MessageGroupId is accepted and stored intact, but its due occurrence never performs SendMessage, so the FIFO queue receives nothing and no message ever carries the requested MessageGroupId. Failing check id: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers ===

AWS: Smithy (services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json, com.amazonaws.scheduler#AWSChronosService) models Target with required Arn (@length 1-1600) and required RoleArn (@length 1-1600, @pattern ^arn:aws[a-z-]*:iam::\d{12}:role\/[\w+=,.@\/-]+$), optional Input (@length min 1) and optional SqsParameters; SqsParameters.MessageGroupId is @length 1-128 and is documented as "The templated target type for the Amazon SQS SendMessage API operation. Contains the message group ID to use when the target is a FIFO queue." CreateSchedule is POST /schedules/{Name} -> 200 with a required ScheduleArn; client-side refusal is ValidationException (httpError 400). The model describes no invocation timing, so the delivery itself is recorded behavior only: a schedule with ScheduleExpression at(<yyyy-MM-ddTHH:mm:ss>), ScheduleExpressionTimezone UTC, FlexibleTimeWindow {Mode: OFF}, ActionAfterCompletion NONE, whose RoleArn trusts scheduler.amazonaws.com for sts:AssumeRole and grants sqs:SendMessage on just that queue, fires once at its nominal instant; the FIFO queue then holds at least one message whose Body is exactly Target.Input and whose system attribute MessageGroupId is exactly SqsParameters.MessageGroupId. Delivery is at-least-once, so repeats of that same Input under that same group are allowed and nothing else is.

Emulator: every control-plane assertion passes first, so none of them is at issue — the twin FIFO target WITHOUT SqsParameters is correctly refused with ('ValidationException', 'Parameters not valid due to the following reason: Parameters SqsParameters must be specified.'); GetSchedule on that refused Name correctly answers ('ResourceNotFoundException', 'Schedule <name> does not exist.'); ListSchedules in the group holds only the accepted grouped twin; and GetSchedule reads that twin's Target.SqsParameters back as {'MessageGroupId': <group>}. What never happens is the occurrence: ReceiveMessage long-polling (MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=['All']) across the whole observation window yields nothing at all — AssertionError "no message reached the FIFO queue within 30s". Not a wrong body, not a missing MessageGroupId on a delivered message, not a late or duplicated body: an empty queue.

Why: a client creates a FIFO-targeted schedule, gets HTTP 200 with a well-formed ScheduleArn, reads the stored SqsParameters back intact, and then waits forever for a message that never arrives. No API surface reports the failure — no error, no state change, no dead-letter record — so an ordered scheduled-job pipeline on Scheduler -> FIFO SQS silently stalls and its consumer blocks indefinitely.

Fix: the Scheduler occurrence/invocation path — the component that opens an accepted schedule's series, notices a due one-time occurrence, assumes Target.RoleArn and performs the templated SQS SendMessage of Target.Input to Target.Arn, passing SqsParameters.MessageGroupId as the message's MessageGroupId (the FIFO queue has ContentBasedDeduplication enabled, so no MessageDeduplicationId is required). It is NOT the CreateSchedule handler's validation (the no-SqsParameters refusal and its message are already correct), not the ResourceNotFoundException wording, and not the create/read state, which already round-trips Target.SqsParameters.

Traces: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers.

=== Cause 2 of 2: a one-time at() schedule whose Target names a STANDARD queue ARN, an execution role and an Input with NO SqsParameters is accepted and stored intact, but its due occurrence never performs SendMessage, so the standard queue receives nothing. Failing check id: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers ===

AWS: same model grounding (Target.Arn/RoleArn required, Input optional, SqsParameters optional and meaningful only for FIFO targets; CreateSchedule POST /schedules/{Name} -> 200 with required ScheduleArn; ValidationException 400). Recorded behavior only for the invocation: the plain twin (no SqsParameters) fires once at its at() instant and the standard queue holds at least one message whose Body is exactly Target.Input and which carries NO MessageGroupId system attribute.

Emulator: again every control-plane assertion passes first — CreateSchedule carrying SqsParameters.MessageGroupId against a STANDARD queue target is correctly refused with ('ValidationException', 'Parameters MessageGroupId not valid for the target.'); GetSchedule on that refused Name correctly answers ('ResourceNotFoundException', 'Schedule <name> does not exist.'); ListSchedules in the group holds only the accepted plain twin. The occurrence then never happens: ReceiveMessage long-polling (MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=['All']) yields nothing across the window — AssertionError "the standard queue received nothing within 30s". The check never even reaches its two delivery assertions (Body == Input, and MessageGroupId absent), because there is no message to assert on.

Why: identical client impact for the far more common plain standard-queue target — an accepted, readable schedule that silently never delivers, with no error and no observable signal that the occurrence was dropped.

Fix: the same Scheduler occurrence/invocation path; for a standard-queue target it must perform SendMessage of Target.Input to Target.Arn with no MessageGroupId set. Not the CreateSchedule validation (the MessageGroupId-on-standard-queue refusal and its message are already correct) and not the state layer.

Traces: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers.

All run-literal values in both checks (the queue, role, group and schedule names of the form sim2real-xsvc-*, the payloads {"order": "ord-<hex>"} / {"job": "nightly-<hex>"}, the message group ids 'billing' and 'tenant-a', the account, the region and the at() instant) are per-run state that merely fill the template; the requirement is that Target.Input reaches the queue named by Target.Arn once the occurrence is due, under SqsParameters.MessageGroupId when one is stored and under no message group when none is.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 356/367 passed (97.0%), 11 mismatched, 0 errored, 0 skipped, 0 unloadable, bootstrap_signal false. Service heading `### scheduler__sqs`: 10/13 passed, 3 failed — one of the three is marked OWNED by 20261223T144305Z-scheduler-sqs-an-accepted-one-time-at-schedule.md and is skipped; the two below are neither owned nor stub-blocked.

CAUSE 1 — [mismatch] scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers
  check_scheduler__sqs_fifo_queue_target_without_sqs_parameters_refused_while_grouped_twin_delivers.py:173 in run
    msg = _first_message(sqs, queue_url, budget)
  check_scheduler__sqs_fifo_queue_target_without_sqs_parameters_refused_while_grouped_twin_delivers.py:73 in _first_message
    AssertionError: no message reached the FIFO queue within 30s

EXPECTED (recorded behavior only; the model describes no invocation): after the one-time at() instant, ReceiveMessage on the FIFO target queue yields at least one message whose Body equals Target.Input exactly and whose MessageGroupId system attribute equals SqsParameters.MessageGroupId.
ACTUAL (emulator): no messages at all for the whole polling window.

Assertions that PASSED BEFORE the failure, so they are not at issue:
- CreateSchedule against the FIFO queue ARN WITHOUT SqsParameters is refused with exactly ('ValidationException', 'Parameters not valid due to the following reason: Parameters SqsParameters must be specified.') — all fixed text; the only variable part is the absent member name named by AWS's template.
- GetSchedule(Name=<refused name>, GroupName=<group>) answers ('ResourceNotFoundException', 'Schedule <name> does not exist.') — fixed text 'Schedule ' + the requested name + ' does not exist.'
- ListSchedules(GroupName=<group>) holds only the grouped twin.
- GetSchedule on the grouped twin reads Target.SqsParameters back as {'MessageGroupId': <the requested group id>}.

CAUSE 2 — [mismatch] scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers
  check_scheduler__sqs_standard_queue_target_with_message_group_refused_while_plain_twin_delivers.py:152 in run
    msg = _await(sqs, url, 240.0 if left is None else max(30.0, min(240.0, left - 45.0)))
  check_scheduler__sqs_standard_queue_target_with_message_group_refused_while_plain_twin_delivers.py:64 in _await
    AssertionError: the standard queue received nothing within 30s

EXPECTED (recorded behavior only): after the at() instant, ReceiveMessage on the standard target queue yields at least one message whose Body equals Target.Input exactly and which carries no MessageGroupId.
ACTUAL (emulator): no messages at all for the whole polling window; the Body and no-MessageGroupId assertions are never reached.

Assertions that PASSED BEFORE the failure, so they are not at issue:
- CreateSchedule with Target.SqsParameters={'MessageGroupId': <id>} against a STANDARD queue ARN is refused with exactly ('ValidationException', 'Parameters MessageGroupId not valid for the target.') — all fixed text.
- GetSchedule(Name=<refused name>, GroupName=<group>) answers ('ResourceNotFoundException', 'Schedule <name> does not exist.').
- ListSchedules(GroupName=<group>) holds only the plain twin.

Model grounding — smithy_query query="shape" shape="Target,SqsParameters" on services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json: Target.Arn required @length 1-1600; Target.RoleArn required @length 1-1600 @pattern ^arn:aws[a-z-]*:iam::\d{12}:role\/[\w+=,.@\/-]+$; Target.Input @length min 1 (max 256 KB per docs); Target.SqsParameters -> SqsParameters.MessageGroupId @length 1-128, documented as the templated target type for the Amazon SQS SendMessage API operation and as the message group ID to use when the target is a FIFO queue (which must have content-based deduplication enabled). CreateSchedule POST /schedules/{Name} -> 200 with required ScheduleArn; GetSchedule GET /schedules/{Name} -> 200 echoing Target, error ResourceNotFoundException (404).

Related filings: the open issue 20261223T144305Z-scheduler-sqs-an-accepted-one-time-at-schedule.md describes the same missing invocation for the plain-ARN shape under a DIFFERENT replay key and does not cover either check above; the resolved issue 20261221T132856Z-scheduler-sqs-3-net-new-causes-sqs-targets.md previously covered these two shapes and no longer does.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 (or just the two check ids in trace_ids).

Cause 1 (FIFO target):
2. sqs CreateQueue(QueueName=<name>.fifo, Attributes={'FifoQueue':'true','ContentBasedDeduplication':'true'}); GetQueueAttributes(AttributeNames=['QueueArn']) for its ARN.
3. iam CreateRole with a trust policy allowing sts:AssumeRole to Principal {'Service':'scheduler.amazonaws.com'}, then PutRolePolicy granting sqs:SendMessage on that queue ARN only.
4. scheduler CreateScheduleGroup(Name=<group>).
5. scheduler CreateSchedule(Name=<grouped>, GroupName=<group>, ScheduleExpression='at(<now+150s as %Y-%m-%dT%H:%M:%S>)', ScheduleExpressionTimezone='UTC', FlexibleTimeWindow={'Mode':'OFF'}, ActionAfterCompletion='NONE', Target={'Arn':<queue arn>,'RoleArn':<role arn>,'Input':<payload>,'SqsParameters':{'MessageGroupId':'billing'}}) — retry only on the refusal 'The execution role you provide must allow AWS EventBridge Scheduler to assume the role.' while the fresh role propagates. Accepted today.
6. Negative control (already passing — keep it passing): the identical CreateSchedule WITHOUT SqsParameters must be refused with ValidationException 'Parameters not valid due to the following reason: Parameters SqsParameters must be specified.', GetSchedule on that name must answer ResourceNotFoundException 'Schedule <name> does not exist.', and ListSchedules(GroupName=<group>) must hold only the grouped twin.
7. Poll sqs ReceiveMessage(QueueUrl=<url>, MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=['All']) across and past the at() instant. EXPECTED: at least one message whose Body is exactly the Input and whose MessageGroupId is 'billing'. OBSERVED: nothing at all.

Cause 2 (standard queue target):
8. sqs CreateQueue(QueueName=<name>) (standard); GetQueueAttributes for its ARN; iam role as in step 3; scheduler CreateScheduleGroup(Name=<group>).
9. scheduler CreateSchedule(Name=<plain>, GroupName=<group>, ScheduleExpression='at(<now+150s>)', ScheduleExpressionTimezone='UTC', FlexibleTimeWindow={'Mode':'OFF'}, ActionAfterCompletion='NONE', Target={'Arn':<queue arn>,'RoleArn':<role arn>,'Input':<body>}). Accepted today.
10. Negative control (already passing): the same request plus Target.SqsParameters={'MessageGroupId':'tenant-a'} must be refused with ValidationException 'Parameters MessageGroupId not valid for the target.', GetSchedule on that name must answer ResourceNotFoundException 'Schedule <name> does not exist.', and ListSchedules must hold only the plain twin.
11. Poll sqs ReceiveMessage(QueueUrl=<url>, MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=['All']) across and past the at() instant. EXPECTED: at least one message whose Body is exactly the Input and with NO MessageGroupId attribute. OBSERVED: nothing at all.
12. Re-replay BOTH check ids end to end; also re-replay scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers (owned by 20261223T144305Z), since it shares this invocation path.
