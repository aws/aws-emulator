Issue-Severity: MEDIUM
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 50f39976aca78df1598cba954673cd19b31f932e

# events PutTargets: the cross-account target refused without RoleArn carries the wrong ValidationException message

> _Note: this issue was identified against the code base at commit `50f39976aca78df1598cba954673cd19b31f932e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: PutTargets correctly refuses a Lambda target that lives in another account when the target carries no RoleArn, but the refusal message is the emulator's own sentence instead of AWS's.

AWS: Smithy (services/service-com-amazonaws-eventbridge-awsevents/smithy-model/com-amazonaws-eventbridge-awsevents.json) — PutTargets input {Rule required, EventBusName, Targets required}; Target.RoleArn is documented as "The Amazon Resource Name (ARN) of the IAM role to be used for this target when the rule is triggered"; PutTargets models ConcurrentModificationException, InternalException, LimitExceededException, ManagedRuleException and ResourceNotFoundException only, so this refusal travels on the protocol ValidationException channel (400). Recorded behavior for the message: error code ValidationException with the message `RoleArn is required for target <target ARN>.` — the fixed text is `RoleArn is required for target ` … `.` and the only variable part is the target's ARN, copied from the Targets entry of the request (the recording's `arn:aws:lambda:us-west-2:111122223333:function:...` is one run's filler value, not part of the requirement).

Emulator: the error code and the refusal itself are right (ValidationException), but the message is `Rule <rule name> does not have RoleArn assigned to invoke target <target ARN>.` — a different sentence that additionally names the rule, built from the rule name in request state rather than from AWS's fixed template.

Why: an error message is a requirement. A client (or an IaC/test harness) that matches EventBridge's documented refusal to tell "this cross-account target needs a role" from the other ValidationException causes of PutTargets gets a string it cannot match, and log/alarm rules keyed on AWS's wording never fire.

Fix: the PutTargets handler's per-target validation in the events service (services/service-com-amazonaws-eventbridge-awsevents/src/ops/put_targets.rs) — the cross-account/missing-role gate must render AWS's message `RoleArn is required for target <target ARN>.`, with the ARN taken from the offending Targets entry and nothing else interpolated.

Traces: cloudwatch__events__lambda.lambda-target-in-another-account-without-role-arn-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading `cloudwatch__events__lambda`; emulator serving (bootstrap_signal false).

[mismatch] cloudwatch__events__lambda.lambda-target-in-another-account-without-role-arn-rejected
  AssertionError: PutTargets naming another account's function answered ('ValidationException', 'Rule sim2real-xsvc-xacctrule-dcc3ccf928f3 does not have RoleArn assigned to invoke target arn:aws:lambda:us-west-2:111122223333:function:sim2real-xsvc-xacct-fd81d7b718a7.'), expected ('ValidationException', 'RoleArn is required for target arn:aws:lambda:us-west-2:111122223333:function:sim2real-xsvc-xacct-fd81d7b718a7.')

Expected: code ValidationException, message `RoleArn is required for target <target ARN>.`
Actual:   code ValidationException, message `Rule <rule name> does not have RoleArn assigned to invoke target <target ARN>.`
(The rule name and the generated function name are per-run values; the divergence is the fixed text of the sentence. The 400/ValidationException classification itself matches.)

Smithy consulted: PutTargets signature and errors (no ValidationException modeled -> protocol channel), Target.RoleArn documentation.

## Steps to Reproduce
1. PutRule <rule> on the default event bus in your account/Region.
2. PutTargets Rule=<rule> with a single target whose Arn names a Lambda function in a DIFFERENT account (e.g. the documentation account 111122223333) and which carries NO RoleArn.
3. Expect the call to be refused 400 ValidationException with message exactly `RoleArn is required for target arn:aws:lambda:<region>:111122223333:function:<name>.`; observe ValidationException with `Rule <rule> does not have RoleArn assigned to invoke target arn:aws:lambda:<region>:111122223333:function:<name>.`
