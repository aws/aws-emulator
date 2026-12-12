Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__events__lambda.lambda-target-in-another-account-without-role-arn-rejected
Issue-Key: cloudwatch__events__lambda.lambda-target-in-another-account-without-role-arn-rejected|run#26|AssertionError|assert got == want, f"PutTargets naming another account's function answered {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.eventbridge#AWSEvents com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 6c89bbfd8fa874435011185b95de2d8a5e5db661

# events PutTargets: the cross-account Lambda target refused without RoleArn still carries the wrong ValidationException message ("Rule <rule> does not have RoleArn assigned to invoke target <arn>.")

> _Note: this issue was identified against the code base at commit `6c89bbfd8fa874435011185b95de2d8a5e5db661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
One net-new root cause, grounded in one behavioral check of the `cloudwatch__events__lambda` service heading.

Cause 1 of 1: PutTargets correctly refuses a Lambda target that lives in ANOTHER account when the target carries no RoleArn, and correctly classifies it 400 / ValidationException, but the refusal message is the emulator's own sentence instead of AWS's.
Failing check id for this cause: cloudwatch__events__lambda.lambda-target-in-another-account-without-role-arn-rejected.

AWS: Smithy (services/service-com-amazonaws-eventbridge-awsevents/smithy-model/com-amazonaws-eventbridge-awsevents.json) — PutTargets input {Rule: RuleName required @length 1..64 @pattern ^[\.\-_A-Za-z0-9]+$, EventBusName: EventBusNameOrArn, Targets: TargetList required @length 1..100}; the operation models only ConcurrentModificationException, InternalException, LimitExceededException, ManagedRuleException and ResourceNotFoundException, so this refusal travels on the protocol ValidationException channel at HTTP 400 — which the emulator already answers. Target$RoleArn is documented as "The Amazon Resource Name (ARN) of the IAM role to be used for this target when the rule is triggered. If one rule triggers multiple targets, you can use a different IAM role for each target." The MESSAGE is not modeled — recorded behavior only: the call is refused 400 ValidationException with message `RoleArn is required for target <target ARN>.` The FIXED text is `RoleArn is required for target ` plus the trailing `.`; the ONLY variable part is the target ARN, copied verbatim from the offending Targets entry of the request. The rule name does NOT appear in AWS's message for this class. (The documentation-account function ARN in the recording — arn:aws:lambda:<region>:111122223333:function:<name> — is one run's filler value, not part of the template.)

Emulator: the HTTP status (400), the error code (ValidationException) and the refusal itself are right, but the message is `Rule <rule name> does not have RoleArn assigned to invoke target <target ARN>.`, a different sentence that interpolates the rule name AWS's message omits.

Why: an error message is a requirement. A client, IaC provider or test layer that matches EventBridge's documented refusal to tell "this cross-account target needs a role" apart from the other ValidationException causes of PutTargets gets a string it cannot match, so log and alarm rules keyed on AWS's wording never fire and the caller is not told which member to repair in AWS's terms.

Fix: the wording of the role-less-target refusal in the events service's request validation — the `role_less_target` helper reached from `request_validation::target_role_violation`, which the PutTargets handler calls. For this class the gate is the cross-account branch (`target_account::names_another_account`), not the ROLE_INVOKED_TARGETS table; both branches share the one sentence, so the helper needs AWS's per-class message rather than one shared sentence.

Traces: cloudwatch__events__lambda.lambda-target-in-another-account-without-role-arn-rejected. Code citations: services/service-com-amazonaws-eventbridge-awsevents/src/state/request_validation.rs:830-837 (target_role_violation, whose cross-account branch calls names_another_account) and :847-849 (role_less_target, where the sentence is formatted); the handler gate in services/service-com-amazonaws-eventbridge-awsevents/src/ops/put_targets.rs.

Filed because the suite does NOT mark this check as OWNED or ALREADY FILED. The open issue 20261211T214931Z-cloudwatch-events-lambda-events-puttargets-the-cross-account-target-refused-without.md describes the same wording divergence for this class, but it carries no Issue-Corpus/Issue-Trace-Ids/Issue-Key headers, so it does not carry this check's replay key and the suite could not bind the check to it; this issue supplies that binding in trace_ids. A fixer should treat the two as the same work and close both. Also related but NOT covering this class: 20261211T221518Z-events-ssm-events-puttargets-the-refusal-of-a-role-less.md (SSM automation-definition class only).

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 1074/1168 passed, 82 mismatched, 12 errored, bootstrap_signal false (the emulator was serving). Service heading `cloudwatch__events__lambda` 1/2 (50%), 1 failed — this check, which the report marks neither ALREADY FILED nor OWNED.

[mismatch] cloudwatch__events__lambda.lambda-target-in-another-account-without-role-arn-rejected
  check_cloudwatch__events__lambda_lambda_target_in_another_account_without_role_arn_rejected.py, line 139, in run
  assert got == want, f"PutTargets naming another account's function answered {got!r}, expected {want!r}"
  AssertionError: PutTargets naming another account's function answered ('ValidationException', 'Rule sim2real-xsvc-xacctrule-7ee528a86539 does not have RoleArn assigned to invoke target arn:aws:lambda:us-west-2:111122223333:function:sim2real-xsvc-xacct-c54a304d14c6.'), expected ('ValidationException', 'RoleArn is required for target arn:aws:lambda:us-west-2:111122223333:function:sim2real-xsvc-xacct-c54a304d14c6.')

Expected (AWS, recorded): HTTP 400, code ValidationException, message `RoleArn is required for target <target ARN from the request>.`
Actual (emulator):        HTTP 400, code ValidationException, message `Rule <rule name from the request> does not have RoleArn assigned to invoke target <target ARN from the request>.`

Fixed text vs values: `RoleArn is required for target ` and the trailing `.` are the fixed text; the target ARN is the one value, taken from the request's Targets entry. The rule name and the generated function name in the string above are per-run values and are NOT part of the requirement. The 400/ValidationException classification itself matches — only the sentence diverges.

Smithy consulted: PutTargets signature + modeled errors (no ValidationException modeled -> protocol channel, 400), Target$RoleArn documentation.

Bootstrap gate: get_bootstrap_status() reports NO pending services, so this is a fidelity finding on stood-up services.

## Steps to Reproduce
1. events PutRule Name=<rule> on the default event bus in your account/Region.
2. events PutTargets Rule=<rule> Targets=[{Id:"x", Arn:"arn:aws:lambda:<region>:111122223333:function:<name>"}] — a Lambda function in a DIFFERENT account (the documentation account 111122223333), carrying NO RoleArn member.
3. Expect: refused 400 ValidationException with Message exactly `RoleArn is required for target arn:aws:lambda:<region>:111122223333:function:<name>.`
   Observe: 400 ValidationException with Message `Rule <rule> does not have RoleArn assigned to invoke target arn:aws:lambda:<region>:111122223333:function:<name>.`
4. (Unaffected, for context) the same cross-account target WITH a RoleArn naming an assumable EventBridge role is accepted with FailedEntryCount 0.
