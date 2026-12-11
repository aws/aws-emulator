Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__ssm.automation-definition-target-without-role-arn-rejected-and-with-role-starts-runbook events__ssm.automation-target-without-role-arn-rejected
Issue-Key: events__ssm.automation-definition-target-without-role-arn-rejected-and-with-role-starts-runbook|run#26|AssertionError|assert message.startswith("RoleArn is required for target ") and message.endswith(
Issue-Key: events__ssm.automation-target-without-role-arn-rejected|run#28|AssertionError|assert message == template.replace("<runbook>", definition), (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.ssm#AmazonSSM
Issue-Commit: e376d8e8a986859ccd29e1142ab39c8ebec51ee4

# events PutTargets: the refusal of a role-less SSM automation-definition target is worded "Rule <rule> does not have RoleArn assigned to invoke target <arn>." instead of "RoleArn is required for target <arn>."

> _Note: this issue was identified against the code base at commit `e376d8e8a986859ccd29e1142ab39c8ebec51ee4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
One net-new root cause in the EventBridge PutTargets refusal wording, grounded in two behavioral checks.

Cause 1 of 1: PutTargets refuses a target whose Arn names a Systems Manager automation definition and which carries no RoleArn with the wrong message text.

AWS: Smithy: PutTargets input {Rule: RuleName required @length 1..64 @pattern ^[\.\-_A-Za-z0-9]+$, Targets: TargetList required @length 1..100}; the operation models only ConcurrentModificationException, InternalException, LimitExceededException, ManagedRuleException and ResourceNotFoundException, so this refusal travels on the protocol 400 ValidationException channel (and the emulator does already answer that code). Target$RoleArn is documented as "The Amazon Resource Name (ARN) of the IAM role to be used for this target when the rule is triggered", and the operation documentation says EventBridge "relies on IAM roles that you specify in the RoleARN argument in PutTargets" for the target classes it reaches by making an API call. The MESSAGE itself is not modeled — recorded behavior only: for a target whose Arn is an SSM automation definition (arn:<partition>:ssm:<region>:<account>:automation-definition/<document name>:<qualifier>), the call is refused 400 ValidationException with the message "RoleArn is required for target <the target ARN exactly as the request gave it>." The fixed text is "RoleArn is required for target " and the trailing period; the only variable part is the target ARN copied from the request (in the recordings that ARN ends in its :$DEFAULT qualifier, which is a value from the request and not part of the template — the rule name does NOT appear in the message at all).

Emulator: the status (400) and the error code (ValidationException) match, but the message is "Rule <rule name> does not have RoleArn assigned to invoke target <target ARN>." — a different sentence, built from a different pair of values (it names the rule, which AWS's message for this class does not). The two checks observe it as 'Rule sim2real-xsvc-autotgt-<id> does not have RoleArn assigned to invoke target arn:aws:ssm:<region>:<account>:automation-definition/<doc>:$DEFAULT.' and 'Rule sim2real-xsvc-rule-<id> does not have RoleArn assigned to invoke target <runbook ARN>.' (the rule names, document names and account/region in those strings are per-run values).

Why: the error message is a requirement. A client (or an IaC/test layer) that matches PutTargets' role-less-target refusal — on the whole string, on the "RoleArn is required for target " prefix, or by parsing the ARN out of it — does not recognize the emulator's sentence, so a correct, deliberately role-less PutTargets call is refused with text that neither matches AWS nor identifies the missing member in AWS's terms. Operators reading the message are pointed at the rule rather than at the target's RoleArn member.

Fix: the wording of the role-less-target refusal in the events state layer's request validation (the role_less_target helper reached from request_validation::target_role_violation, which the PutTargets handler calls). Note the scope: that one helper words the refusal identically for EVERY class it marks as role-invoked (Step Functions state machines, Kinesis streams, EC2 instances, ECS clusters, SSM automation definitions, event buses, and any cross-account target), so the class the two checks ground — an ssm automation-definition ARN — must be worded as AWS words it without silently re-wording the classes whose current text other replays already accept; the helper needs the per-class message rather than one shared sentence.

Traces: events__ssm.automation-definition-target-without-role-arn-rejected-and-with-role-starts-runbook and events__ssm.automation-target-without-role-arn-rejected. Code citations: services/service-com-amazonaws-eventbridge-awsevents/src/ops/put_targets.rs:373-381 (the handler's role gate) -> services/service-com-amazonaws-eventbridge-awsevents/src/state/request_validation.rs:830-849 (target_role_violation and role_less_target, where the sentence is formatted) and :864-880 (ROLE_INVOKED_TARGETS, which lists the SSM automation definition among the role-invoked classes). Smithy model consulted: services/service-com-amazonaws-eventbridge-awsevents/smithy-model/com-amazonaws-eventbridge-awsevents.json (PutTargets signature and errors, Target$RoleArn documentation).

Related open issues that do NOT cover this (named for the fixer): 20261210T165808Z-events-6-causes-refusal-wording-clause-order-bus (other events refusal wordings and an over-strict PutTargets HttpParameters header gate), 20261127T115057Z-events-5-causes-putevents-accepts-an-over-deep (PutTargets accepting values AWS refuses) and 20261208T220250Z-events-ssm-3-causes-an-ssm-refused-target (dead-letter reporting for an SSM-refused target invocation). None of them carries this refusal message.

## Evidence
Behavioral suite: 747/897 passed, 135 mismatched, 15 errored, bootstrap_signal false (the emulator was serving).

Check events__ssm.automation-target-without-role-arn-rejected [mismatch]:
  AssertionError: PutTargets without RoleArn answered 'Rule sim2real-xsvc-rule-9687ac334d1b does not have RoleArn assigned to invoke target <runbook>.', expected 'RoleArn is required for target <runbook>.'
  (the check compares the message against the template 'RoleArn is required for target <runbook>.' with <runbook> replaced by the automation-definition ARN it submitted)

Check events__ssm.automation-definition-target-without-role-arn-rejected-and-with-role-starts-runbook [mismatch]:
  assert message.startswith("RoleArn is required for target ") and message.endswith(":$DEFAULT.")
  AssertionError: the refusal of a role-less automation-definition target does not say a RoleArn is required: 'Rule sim2real-xsvc-autotgt-fc5d27760cad does not have RoleArn assigned to invoke target arn:aws:ssm:us-west-2:000000000000:automation-definition/sim2real-xsvc-autotgt-eb13f788e896:$DEFAULT.'

In both checks the preceding assertion on the error CODE (ValidationException) passed, and the first check's following assertion that the refused target was not stored was not reached but is not implicated: only the message text diverges.

Expected (AWS, recorded): HTTP 400, code ValidationException, message "RoleArn is required for target <target ARN from the request>."
Actual (emulator): HTTP 400, code ValidationException, message "Rule <rule name from the request> does not have RoleArn assigned to invoke target <target ARN from the request>."

Bootstrap gate: get_bootstrap_status() reports NO pending services (its tokens are crate names such as service-com-amazonaws-eventbridge-awsevents / service-com-amazonaws-ssm-amazonssm rather than the suite's events/ssm tokens), and the suite ran against a serving emulator, so this is a fidelity finding on stood-up services.

## Steps to Reproduce
1. ssm CreateDocument Name=<doc> DocumentType=Automation DocumentFormat=JSON with a minimal schemaVersion 0.3 content (one aws:sleep step).
2. events PutRule Name=<rule> State=ENABLED EventPattern={"source":["com.example.maintenance"],"detail-type":["<detail type>"]}.
3. events PutTargets Rule=<rule> Targets=[{Id: "runbook", Arn: "arn:aws:ssm:<region>:<account>:automation-definition/<doc>:$DEFAULT"}] — i.e. a role-invoked target class with NO RoleArn member.
4. Observe the refusal: expected 400 ValidationException with Message "RoleArn is required for target arn:aws:ssm:<region>:<account>:automation-definition/<doc>:$DEFAULT."; the emulator answers 400 ValidationException with Message "Rule <rule> does not have RoleArn assigned to invoke target arn:aws:ssm:<region>:<account>:automation-definition/<doc>:$DEFAULT."
5. (Unaffected, for context) re-issue the same PutTargets with RoleArn set to a role EventBridge can assume: it is accepted with FailedEntryCount 0.
