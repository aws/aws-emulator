Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events.bus-target-without-role-arn-rejected-in-both-regions-and-the-rule-keeps-its-targets events.put-targets-omitted-role-arn-rejected-leaves-prior-target-unchanged
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events.bus-target-without-role-arn-rejected-in-both-regions-and-the-rule-keeps-its-targets|run#12|AssertionError|assert msg == f"RoleArn is required for target {target_arn}.", (
Issue-Key: events.put-targets-omitted-role-arn-rejected-leaves-prior-target-unchanged|run#15|AssertionError|assert (code, msg) == expected, f"expected {expected!r}, got {(code, msg)!r}"
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 6c89bbfd8fa874435011185b95de2d8a5e5db661

# events PutTargets: the role-less target refusal is worded "Rule <rule> does not have RoleArn assigned to invoke target <arn>." instead of "RoleArn is required for target <arn>." (event-bus and Step Functions classes)

> _Note: this issue was identified against the code base at commit `6c89bbfd8fa874435011185b95de2d8a5e5db661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
One net-new root cause in EventBridge's PutTargets refusal wording, grounded in two behavioral checks of the `events` service heading.

Cause 1 of 1: PutTargets correctly REFUSES a role-invoked target that carries no RoleArn, and correctly classifies it 400 / ValidationException, but it renders its own sentence instead of AWS's. The two checks ground two distinct role-invoked target classes: an event-bus target (same-Region and cross-Region custom bus) and a Step Functions state-machine target.
Failing check ids for this cause: events.bus-target-without-role-arn-rejected-in-both-regions-and-the-rule-keeps-its-targets, events.put-targets-omitted-role-arn-rejected-leaves-prior-target-unchanged.

AWS: Smithy (services/service-com-amazonaws-eventbridge-awsevents/smithy-model/com-amazonaws-eventbridge-awsevents.json) — PutTargets input {Rule: RuleName required @length 1..64 @pattern ^[\.\-_A-Za-z0-9]+$, EventBusName: EventBusNameOrArn @length 1..1600, Targets: TargetList required @length 1..100}; the operation models only ConcurrentModificationException, InternalException, LimitExceededException, ManagedRuleException and ResourceNotFoundException, so this refusal travels on the protocol ValidationException channel at HTTP 400 — which the emulator already answers. Target$RoleArn is documented as "The Amazon Resource Name (ARN) of the IAM role to be used for this target when the rule is triggered. If one rule triggers multiple targets, you can use a different IAM role for each target." The MESSAGE is not modeled — recorded behavior only: the call is refused 400 ValidationException with message `RoleArn is required for target <target ARN>.` The FIXED text is `RoleArn is required for target ` plus the trailing `.`; the ONLY variable part is the target ARN, copied verbatim from the offending entry of the request's Targets list. The rule name does NOT appear in AWS's message for this class at all. (The ARNs in the recordings — a custom event-bus ARN, a stateMachine ARN — are one run's filler values, not part of the template.)

Emulator: the HTTP status (400) and the error code (ValidationException) match, but the message is `Rule <rule name> does not have RoleArn assigned to invoke target <target ARN>.` — a different sentence built from a different pair of values, interpolating the rule name from the request that AWS's message omits. Observed as 'Rule <rule> does not have RoleArn assigned to invoke target arn:aws:events:<region>:<account>:event-bus/<bus>.' for the bus target and 'Rule <rule> does not have RoleArn assigned to invoke target arn:aws:states:<region>:<account>:stateMachine:<name>.' for the state-machine target. Everything else both checks assert passed: the refusal IS whole-request (not a FailedEntries row), and the rule's stored target list is left unchanged.

Why: an error message is a requirement. A client, IaC provider or test layer that recognizes EventBridge's role-less-target refusal — by matching the whole string, by matching the `RoleArn is required for target ` prefix, or by parsing the target ARN out of a known template — does not recognize the emulator's sentence, so a deliberately role-less PutTargets is refused with text that neither matches AWS nor names the member to repair in AWS's terms. Log and alarm rules keyed on AWS's wording never fire, and an operator reading the message is pointed at the rule rather than at the target's RoleArn member.

Fix: the wording of the role-less-target refusal in the events service's request validation — the `role_less_target` helper reached from `request_validation::target_role_violation`, which the PutTargets handler calls. Note the scope: that ONE helper words the refusal identically for EVERY class listed in ROLE_INVOKED_TARGETS (Step Functions state machines, Kinesis streams, EC2 instances, ECS clusters, SSM automation definitions) and for every cross-account target, so the helper needs AWS's per-class message rather than one shared sentence; the two classes grounded here must be worded as AWS words them.

Traces: events.bus-target-without-role-arn-rejected-in-both-regions-and-the-rule-keeps-its-targets and events.put-targets-omitted-role-arn-rejected-leaves-prior-target-unchanged. Code citations: services/service-com-amazonaws-eventbridge-awsevents/src/state/request_validation.rs:830-837 (target_role_violation) and :847-849 (role_less_target, where the sentence is formatted), :864-885 (ROLE_INVOKED_TARGETS); the handler gate in services/service-com-amazonaws-eventbridge-awsevents/src/ops/put_targets.rs.

Related open issues that do NOT cover these two checks (named for the fixer): 20261211T221518Z-events-ssm-events-puttargets-the-refusal-of-a-role-less.md carries the SSM automation-definition class only, 20261211T214931Z-cloudwatch-events-lambda-events-puttargets-the-cross-account-target-refused-without.md carries the cross-account Lambda class only, and 20261127T115057Z-events-5-causes-putevents-accepts-an-over-deep.md is about PutTargets ACCEPTING values AWS refuses. None of them carries the event-bus or Step Functions class, and neither of the two checks here is marked OWNED by any of them in the suite report.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 1074/1168 passed, 82 mismatched, 12 errored, bootstrap_signal false (the emulator was serving). Service heading `events` (252/271, 19 failed; the other 17 are marked OWNED/ALREADY FILED and are skipped).

[mismatch] events.bus-target-without-role-arn-rejected-in-both-regions-and-the-rule-keeps-its-targets
  check_events_bus_target_without_role_arn_rejected_in_both_regions_and_the_rule_keeps_its_targets.py, line 41, in run
  assert msg == f"RoleArn is required for target {target_arn}."
  AssertionError: the same-region refusal message was 'Rule sim2real-behav-rule-9ee1099d4b14 does not have RoleArn assigned to invoke target arn:aws:events:us-west-2:000000000000:event-bus/sim2real-behav-bus-4a53468124c9.'
  (The preceding assertion on the error CODE — ValidationException — passed.)

[mismatch] events.put-targets-omitted-role-arn-rejected-leaves-prior-target-unchanged
  check_events_put_targets_omitted_role_arn_rejected_leaves_prior_target_unchanged.py, line 45, in run
  assert (code, msg) == expected
  AssertionError: expected ('ValidationException', 'RoleArn is required for target arn:aws:states:us-west-2:000000000000:stateMachine:sim2real-behav-sm-3a7a9aaf833f.'), got ('ValidationException', 'Rule sim2real-behav-rule-63f389a41680 does not have RoleArn assigned to invoke target arn:aws:states:us-west-2:000000000000:stateMachine:sim2real-behav-sm-3a7a9aaf833f.')
  (The check's preceding assertion that the refusal is a whole-request exception rather than a FailedEntries row passed.)

Expected (AWS, recorded): HTTP 400, code ValidationException, message `RoleArn is required for target <target ARN from the request>.`
Actual (emulator):        HTTP 400, code ValidationException, message `Rule <rule name from the request> does not have RoleArn assigned to invoke target <target ARN from the request>.`

Fixed text vs values: `RoleArn is required for target ` and the trailing `.` are the fixed text; the target ARN is the one value, taken from the request's Targets entry. The rule names, bus names, state-machine names, region and account id in the strings above are per-run values and are NOT part of the requirement.

Smithy consulted: PutTargets signature + modeled errors (no ValidationException modeled -> protocol channel, 400), Target$RoleArn documentation.

Bootstrap gate: get_bootstrap_status() reports NO pending services, so this is a fidelity finding on a stood-up service.

## Steps to Reproduce
1. events CreateEventBus Name=<bus> (a custom bus), and note its returned EventBusArn.
2. events PutRule Name=<rule> EventBusName=<bus> State=ENABLED EventPattern={"source":["<source>"]}.
3. events PutTargets Rule=<rule> EventBusName=<bus> Targets=[{Id:"q", Arn:<an SQS queue ARN>}] — accepted, FailedEntryCount 0.
4. events PutTargets Rule=<rule> EventBusName=<bus> Targets=[{Id:"q", Arn:<queue ARN>}, {Id:"bus", Arn:<the custom bus ARN from step 1>}] — the second target carries NO RoleArn.
   Expect: refused 400 ValidationException, Message exactly `RoleArn is required for target arn:aws:events:<region>:<account>:event-bus/<bus>.`
   Observe: 400 ValidationException, Message `Rule <rule> does not have RoleArn assigned to invoke target arn:aws:events:<region>:<account>:event-bus/<bus>.`
5. Repeat step 4 with the bus ARN of a bus in a SECOND Region — same expected and same observed divergence.
6. Same class, Step Functions: events PutRule Name=<rule2> with a RoleArn of its own, then events PutTargets Rule=<rule2> Targets=[{Id:"t1", Arn:"arn:aws:states:<region>:<account>:stateMachine:<name>"}] with NO Target RoleArn.
   Expect: 400 ValidationException `RoleArn is required for target arn:aws:states:<region>:<account>:stateMachine:<name>.`
   Observe: 400 ValidationException `Rule <rule2> does not have RoleArn assigned to invoke target arn:aws:states:<region>:<account>:stateMachine:<name>.`
7. (Unaffected, for context) ListTargetsByRule shows the refused target was not stored, and re-issuing the same PutTargets WITH a Target RoleArn is accepted with FailedEntryCount 0.
