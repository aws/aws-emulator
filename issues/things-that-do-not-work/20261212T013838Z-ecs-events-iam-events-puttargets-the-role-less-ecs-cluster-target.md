Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-without-role-arn-rejected
Issue-Key: ecs__events__iam.ecs-target-without-role-arn-rejected|run#17|AssertionError|assert message == f"RoleArn is required for target {cluster_arn}.", (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 6c89bbfd8fa874435011185b95de2d8a5e5db661

# events PutTargets: the role-less ECS cluster target refusal is worded "Rule <rule> does not have RoleArn assigned to invoke target <cluster arn>." instead of "RoleArn is required for target <cluster arn>."

> _Note: this issue was identified against the code base at commit `6c89bbfd8fa874435011185b95de2d8a5e5db661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
One net-new root cause, grounded in one behavioral check of the `ecs__events__iam` service heading.

Cause 1 of 1: PutTargets correctly refuses an ECS target (a target whose Arn names an ECS CLUSTER, carrying EcsParameters) when the target has no RoleArn, and correctly classifies it 400 / ValidationException, but the refusal message is the emulator's own sentence rather than AWS's.
Failing check id for this cause: ecs__events__iam.ecs-target-without-role-arn-rejected.

AWS: Smithy (services/service-com-amazonaws-eventbridge-awsevents/smithy-model/com-amazonaws-eventbridge-awsevents.json) — PutTargets input {Rule: RuleName required @length 1..64 @pattern ^[\.\-_A-Za-z0-9]+$, Targets: TargetList required @length 1..100}; the operation models only ConcurrentModificationException, InternalException, LimitExceededException, ManagedRuleException and ResourceNotFoundException, so this refusal travels on the protocol ValidationException channel at HTTP 400 — which the emulator already answers. Target$RoleArn is documented as "The Amazon Resource Name (ARN) of the IAM role to be used for this target when the rule is triggered. If one rule triggers multiple targets, you can use a different IAM role for each target." The MESSAGE is not modeled — recorded behavior only: the call is refused 400 ValidationException with message `RoleArn is required for target <target ARN>.` The FIXED text is `RoleArn is required for target ` plus the trailing `.`; the ONLY variable part is the ECS cluster ARN, copied verbatim from the offending Targets entry of the request. The rule name does NOT appear in AWS's message for this class. (The cluster ARN in the recording is one run's filler value, not part of the template.)

Emulator: the HTTP status (400) and the error code (ValidationException) match — the check's code assertion passed — but the message is `Rule <rule name> does not have RoleArn assigned to invoke target <cluster ARN>.`, a different sentence that interpolates the rule name AWS's message omits.

Why: an error message is a requirement. A client or IaC provider that recognizes EventBridge's role-less-target refusal for an ECS target — by matching the whole string, by matching the `RoleArn is required for target ` prefix, or by parsing the cluster ARN out of a known template — does not recognize the emulator's sentence, so a deliberately role-less PutTargets is refused with text that neither matches AWS nor names the member to repair in AWS's terms. An operator reading it is pointed at the rule rather than at the target's RoleArn member.

Fix: the wording of the role-less-target refusal in the events service's request validation — the `role_less_target` helper reached from `request_validation::target_role_violation`, which the PutTargets handler calls. Scope note: that one helper words the refusal identically for every class in ROLE_INVOKED_TARGETS, which lists the ECS cluster resource among them, so the ECS class must be given AWS's message; the helper needs AWS's per-class message rather than one shared sentence.

Traces: ecs__events__iam.ecs-target-without-role-arn-rejected. Code citations: services/service-com-amazonaws-eventbridge-awsevents/src/state/request_validation.rs:830-837 (target_role_violation), :847-849 (role_less_target, where the sentence is formatted) and :864-885 (ROLE_INVOKED_TARGETS, whose entry (ECS_ARN_NAMESPACE, Some(ECS_CLUSTER_RESOURCE)) is the class this check grounds); the handler gate in services/service-com-amazonaws-eventbridge-awsevents/src/ops/put_targets.rs.

Related open issues that do NOT cover this check (named for the fixer): 20261211T221518Z-events-ssm-events-puttargets-the-refusal-of-a-role-less.md (SSM automation-definition class only) and 20261211T214931Z-cloudwatch-events-lambda-events-puttargets-the-cross-account-target-refused-without.md (cross-account Lambda class only). Neither carries the ECS cluster class, and this check is not marked OWNED by either in the suite report.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 1074/1168 passed, 82 mismatched, 12 errored, bootstrap_signal false (the emulator was serving). Service heading `ecs__events__iam` 9/10 (90%), 1 failed — this check.

[mismatch] ecs__events__iam.ecs-target-without-role-arn-rejected
  check_ecs__events__iam_ecs_target_without_role_arn_rejected.py, line 43, in run
  assert message == f"RoleArn is required for target {cluster_arn}."
  AssertionError: the refusal message was 'Rule sim2real-ebecs-1c5c626439e2 does not have RoleArn assigned to invoke target arn:aws:ecs:us-west-2:000000000000:cluster/sim2real-ebecs-1c5c626439e2.'

The check's earlier steps all passed: the control ECS target WITH a RoleArn was accepted (FailedEntryCount 0), and the preceding assertion on the error CODE (ValidationException) passed. Only the message text diverges.

Expected (AWS, recorded): HTTP 400, code ValidationException, message `RoleArn is required for target <ECS cluster ARN from the request>.`
Actual (emulator):        HTTP 400, code ValidationException, message `Rule <rule name from the request> does not have RoleArn assigned to invoke target <ECS cluster ARN from the request>.`

Fixed text vs values: `RoleArn is required for target ` and the trailing `.` are the fixed text; the cluster ARN is the one value, taken from the request's Targets entry. The rule name, cluster name, region and account id in the string above are per-run values and are NOT part of the requirement.

Smithy consulted: PutTargets signature + modeled errors (no ValidationException modeled -> protocol channel, 400), Target$RoleArn documentation.

Bootstrap gate: get_bootstrap_status() reports NO pending services, so this is a fidelity finding on stood-up services.

## Steps to Reproduce
1. ecs CreateCluster name=<cluster>; note the cluster ARN.
2. iam CreateRole for ECS tasks (trust ecs-tasks.amazonaws.com) and an EventBridge role (trust events.amazonaws.com) that may PassRole the task role.
3. ecs RegisterTaskDefinition family=<tok> using the task role.
4. events PutRule Name=<rule> ScheduleExpression="cron(05 23 27 * ? *)".
5. events PutTargets Rule=<rule> Targets=[{Id:"control", Arn:<cluster ARN>, RoleArn:<the EventBridge role>, EcsParameters:{TaskDefinitionArn:<td>, ...}, NetworkConfiguration:{...}}] — accepted, FailedEntryCount 0.
6. Re-issue the SAME target with the RoleArn member REMOVED: events PutTargets Rule=<rule> Targets=[{Id:"norole", Arn:<cluster ARN>, EcsParameters:{...}}].
   Expect: refused 400 ValidationException with Message exactly `RoleArn is required for target arn:aws:ecs:<region>:<account>:cluster/<cluster>.`
   Observe: 400 ValidationException with Message `Rule <rule> does not have RoleArn assigned to invoke target arn:aws:ecs:<region>:<account>:cluster/<cluster>.`
7. (Unaffected, for context) ListTargetsByRule shows the rule's target list unchanged by the refused call.
