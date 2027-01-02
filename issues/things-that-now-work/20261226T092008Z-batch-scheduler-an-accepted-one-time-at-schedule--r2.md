Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__scheduler.schedule-name-over-64-chars-rejected-while-64-char-name-tags-batch-policy
Issue-Key: batch__scheduler.schedule-name-over-64-chars-rejected-while-64-char-name-tags-batch-policy|run#26|AssertionError|raise AssertionError(f"the policy carries tags {seen!r}; both schedules never fired")
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.scheduler#AWSChronosService
Issue-Commit: 64cd87655dd85e505439c295e6a2b2fe2cfbb2fe

# batch__scheduler: an accepted one-time at() schedule with a universal aws-sdk:batch:tagResource target never fires — the Batch scheduling policy is never tagged, and the same name in a second schedule group is never invoked either (1 cause)

> _Note: this issue was identified against the code base at commit `64cd87655dd85e505439c295e6a2b2fe2cfbb2fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
One net-new root cause, grounded in the one failing behavioral check the suite lists under `### batch__scheduler`, which it marks neither ALREADY FILED nor OWNED.

Related open issues about Scheduler occurrences that never fire, none of which carries this check's replay key or its service: 20261223T065659Z-iam-mq-scheduler-a-one-time-at-schedule.md (universal aws-sdk:mq:createTags target), 20261223T144305Z-scheduler-sqs-an-accepted-one-time-at-schedule.md and 20261226T073137Z-scheduler-sqs-2-net-new-causes-an-accepted.md (SQS targets). This one is the Batch-target face: the invocation that should call batch:TagResource on a scheduling policy.

=== Cause 1 of 1: an ENABLED one-time at() schedule whose Target is the universal `arn:aws:scheduler:::aws-sdk:batch:tagResource` never invokes that target, so the schedule's own effect never lands ===

AWS: Smithy (com.amazonaws.scheduler): `CreateSchedule` requires `Name` (@length 1..64, @pattern `^[0-9a-zA-Z-_.]+$`), `ScheduleExpression` ("You can use `at` expressions to create one-time schedules that invoke a target once, at the time and in the time zone, that you specify"), `FlexibleTimeWindow` and `Target`. `Target` requires `Arn` and `RoleArn` ("the ARN of the IAM role that EventBridge Scheduler will use for this target when the schedule is invoked") and carries `Input` ("The text, or well-formed JSON, passed to the target") and `RetryPolicy`; the shape's documentation states Scheduler "supports templated target that invoke common API operations, as well as universal targets that you can customize to invoke over 6,000 API operations across more than 270 services". So an ENABLED schedule with `ScheduleExpression=at(<now+lead>)`, `FlexibleTimeWindow={Mode: OFF}` and a universal target `arn:aws:scheduler:::aws-sdk:batch:tagResource` must, once that instant passes, assume the given RoleArn and call Batch's TagResource with the JSON in `Input` — including the `<aws.scheduler.schedule-arn>` context substitution, which resolves to that schedule's own ARN `arn:aws:scheduler:<region>:<account>:schedule/<groupName>/<scheduleName>`. A schedule name is unique only within its group, so the same 64-character name created in a second schedule group is a DISTINCT schedule that fires independently and substitutes its own group in that ARN. The effect is observable through Batch: ListTagsForResource on the scheduling policy then carries one tag key per fired schedule, each whose value is that schedule's ARN.

Emulator: the control-plane half is correct — CreateSchedule accepts the 64-character name, GetSchedule round-trips it, a 65-character name is refused, a duplicate name in the same group conflicts, ListSchedules shows only the legal name, and the same name is accepted in a second group. But neither occurrence is ever invoked. After polling Batch's ListTagsForResource on the scheduling policy for the whole observation window, the policy still carries only the tag set it was CREATED with — `{'sim2real': 'schedule-name-rule'}` — and neither schedule's tag key is ever added, so the check fails with "the policy carries tags {...}; both schedules never fired". No invocation reaches Batch at all, so the `<aws.scheduler.schedule-arn>` substitution and the per-group ARN distinction are unobservable too.

Why: a client that uses EventBridge Scheduler to drive a one-time action against another service (here, tagging a Batch scheduling policy, but equally any of the universal aws-sdk targets) gets a schedule that is accepted, readable and listable yet does nothing. The scheduled side effect never happens, no dead-letter delivery and no retry are observable, and nothing in the control-plane response distinguishes a schedule that will fire from one that never will — so a client cannot detect the failure except by the absent effect, long after the fact.

Fix: the schedule invocation path behind CreateSchedule — the occurrence dispatcher that must evaluate an `at()` expression, fire once at its instant under the target's RoleArn, resolve the `<aws.scheduler.schedule-arn>` context value to the schedule's own `schedule/<group>/<name>` ARN, and perform the universal `aws-sdk:<service>:<operation>` call (here Batch TagResource) with the target's `Input`, keying occurrences per (group, name) so identically named schedules in different groups each fire.

Traces: batch__scheduler.schedule-name-over-64-chars-rejected-while-64-char-name-tags-batch-policy.

## Evidence
Suite: 328/357 passed (91.9%); service `batch__scheduler` 0/1 (0%), 1 failed — the check below, marked neither ALREADY FILED nor OWNED.

[mismatch] batch__scheduler.schedule-name-over-64-chars-rejected-while-64-char-name-tags-batch-policy
  AssertionError: the policy carries tags {'sim2real': 'schedule-name-rule'}; both schedules never fired
  (check line 212, the poll on batch.list_tags_for_resource(resourceArn=<policyArn>))

  Expected (AWS): after the at() instant passes, ListTagsForResource on the Batch scheduling policy carries one tag key per fired schedule, each key's value being that schedule's own ARN `arn:aws:scheduler:<region>:<account>:schedule/<groupName>/<scheduleName>` — the two occurrences being the same 64-character name in two different schedule groups. The tag key names and the policy/group/schedule names are the check's inputs; the requirement is that each schedule fires exactly once and that the schedule-arn context value resolves to its own group's ARN.
  Actual: the policy carries only the tag it was created with; no key from either schedule is ever added within the observation window, i.e. no invocation of the universal `arn:aws:scheduler:::aws-sdk:batch:tagResource` target ever reaches Batch.

  The name-length and uniqueness assertions that precede it all passed, so this is purely the invocation half: 65-character names are refused with ValidationException and a duplicate name in one group conflicts, exactly as AWS does.

## Steps to Reproduce
1. batch:CreateSchedulingPolicy with a tag, keeping its arn.
2. Create an IAM role trusted by scheduler.amazonaws.com and allowed only batch:TagResource on that policy arn.
3. scheduler:CreateScheduleGroup twice (two distinct groups).
4. scheduler:CreateSchedule with a 64-character legal name in group 1: State=ENABLED, ScheduleExpression=at(<now + ~40s>), ScheduleExpressionTimezone=UTC, FlexibleTimeWindow={Mode: OFF}, Target={Arn: 'arn:aws:scheduler:::aws-sdk:batch:tagResource', RoleArn: <role>, Input: '{"ResourceArn": "<policyArn>", "Tags": {"fired-a": "<aws.scheduler.schedule-arn>"}}', RetryPolicy: {...}}.
5. CreateSchedule the SAME 64-character name in group 2 with tag key `fired-b`.
6. Poll batch:ListTagsForResource on the policy arn past the at() instant.
7. Observe: the policy's tags never gain `fired-a` or `fired-b`; neither schedule is ever invoked. In AWS both keys appear, each valued with its own schedule's `arn:aws:scheduler:<region>:<account>:schedule/<group>/<name>`.
