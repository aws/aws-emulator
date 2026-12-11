Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__iam__ssm.change-set-role-arn-on-update-is-kept-for-later-change-sets
Issue-Key: cloudformation__iam__ssm.change-set-role-arn-on-update-is-kept-for-later-change-sets|run#26|AssertionError|assert _DENIED.match(reasons[0]), f"C CREATE_FAILED reason: {reasons[0]!r}"
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.ssm#AmazonSSM
Issue-Commit: aca202aa11fb16d15d003096cda1aec10e91bec1

# cloudformation__iam__ssm: the AWS::SSM::Parameter handler's AccessDenied ResourceStatusReason leaks the raw IAM denial instead of SSM's fixed "Access denied for operation 'PutParameter'." text

> _Note: this issue was identified against the code base at commit `aca202aa11fb16d15d003096cda1aec10e91bec1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackEvents

## Description
One net-new root cause, grounded in the single failing check the suite lists under `### cloudformation__iam__ssm` that is marked neither ALREADY FILED nor OWNED. Related OPEN issues that do NOT carry this check's replay key and therefore do not cover it: 20261126T174146Z-cloudformation-iam-logs-the-aws-logs-loggroup-handler.md (the same class of defect, but for the AWS::Logs::LogGroup handler and with a DIFFERENT required text — there AWS keeps the IAM sentence and appends the SDK exception suffix) and 20261126T173230Z-cloudformation-iam-sqs-a-denied-tagging-call-in.md (the AWS::SQS::Queue handler's tagging denial). A fixer should dedupe against both, but neither covers the AWS::SSM::Parameter handler.

Cause 1 of 1: when the stack's service role (RoleARN) refuses the AWS::SSM::Parameter handler's PutParameter call, CloudFormation records the wrong ResourceStatusReason text on the resource's CREATE_FAILED event. Failing check: cloudformation__iam__ssm.change-set-role-arn-on-update-is-kept-for-later-change-sets.
AWS: recorded behavior only for the wording — Smithy (com.amazonaws.cloudformation) models StackEvent.ResourceStatusReason only as a free-form success/failure message (no pattern), so the model states no text. The recording shows the AWS::SSM::Parameter resource handler reporting its OWN generic denial summary, with no IAM principal, action, resource ARN or policy detail and no SDK exception suffix, in this fixed form: `Resource handler returned message: "Access denied for operation '<HandlerOperation>'." (RequestToken: <uuid>, HandlerErrorCode: AccessDenied)`. Fixed text: `Resource handler returned message: "Access denied for operation '`, `'." (RequestToken: `, `, HandlerErrorCode: AccessDenied)`. Variable parts: the SSM API operation the handler was refused (here `PutParameter`, taken from which handler call was denied) and the per-run request token. The resource and stack statuses AWS produces alongside it — UPDATE_ROLLBACK_COMPLETE on the stack, exactly one CREATE_FAILED event for the new logical resource, HandlerErrorCode AccessDenied, the denied parameter absent afterwards (GetParameter -> ParameterNotFound), and the stack's RoleARN retained for the later change set that omits it — all already match.
Emulator: the reason quotes the raw IAM authorization failure inside the handler message instead: `Resource handler returned message: "Error occurred during operation 'PutParameter': User: arn:aws:sts::<account>:assumed-role/<role>/AWSCloudFormation is not authorized to perform: ssm:PutParameter on resource: arn:aws:ssm:<region>:<account>:parameter/<name> because no identity-based policy allows the ssm:PutParameter action" (RequestToken: <uuid>, HandlerErrorCode: AccessDenied)`. Two things diverge: the `Error occurred during operation '<op>': ` prefix replaces AWS's `Access denied for operation '<op>'.` sentence, and the whole IAM denial (principal ARN, action, resource ARN, policy clause) is appended where AWS emits nothing.
Why: deploy tooling and operators match CloudFormation's documented handler-denial reason to classify a rollback as a service-role permission problem; a client pinned to AWS's sentence sees an unrecognised reason and cannot classify the failure, while anything parsing the text for the denied operation finds it behind a different prefix. The leaked principal/resource ARNs also change the contract of the field (AWS deliberately does not expose them on this handler), so a message a client logs or forwards now carries account- and role-identifying detail AWS does not put there.
Fix: the AWS::SSM::Parameter resource handler's error-to-ResourceStatusReason rendering on the CloudFormation side — the component that turns a denied handler call into the quoted handler message must emit SSM's fixed `Access denied for operation '<op>'.` summary rather than wrapping the underlying authorization error.
Traces: cloudformation__iam__ssm.change-set-role-arn-on-update-is-kept-for-later-change-sets, which asserts the single CREATE_FAILED reason of the logical resource `C` written outside the role's policy.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the booted emulator, service heading `cloudformation__iam__ssm` (0/3, 3 failed; the other two are OWNED by 20261102T091623Z-cloudformation-stack-change-set-rolearn-is-not-the.md).

[mismatch] cloudformation__iam__ssm.change-set-role-arn-on-update-is-kept-for-later-change-sets
  AssertionError: C CREATE_FAILED reason: 'Resource handler returned message: "Error occurred during operation \'PutParameter\': User: arn:aws:sts::<account>:assumed-role/<role>/AWSCloudFormation is not authorized to perform: ssm:PutParameter on resource: arn:aws:ssm:<region>:<account>:parameter/<name> because no identity-based policy allows the ssm:PutParameter action" (RequestToken: <uuid>, HandlerErrorCode: AccessDenied)'
  Expected (AWS), the check's own regex: ^Resource handler returned message: "Access denied for operation 'PutParameter'\." \(RequestToken: [0-9a-f-]{36}, HandlerErrorCode: AccessDenied\)$

The account id, region, role name, generated parameter name and request token above are per-run values; the requirement is the fixed sentence and the denied operation name. Everything the check asserts before this line passed: the UPDATE change set carrying RoleARN becomes the stack's role, DescribeStacks keeps that RoleARN on a later change set that omits it, the out-of-policy write rolls the update back (UPDATE_ROLLBACK_COMPLETE) and produces exactly one CREATE_FAILED event with HandlerErrorCode AccessDenied — so only the reason text diverges.

Smithy consulted: com.amazonaws.cloudformation StackEvent.ResourceStatusReason / ResourceStatus / LogicalResourceId (no wording constraint), which is why the message requirement is stated as recorded behavior; com.amazonaws.ssm PutParameter is the denied handler call.

## Steps to Reproduce
1. Clone the repo and replay the behavioral suite; the id in trace_ids reproduces.
2. iam CreateRole with a trust policy for cloudformation.amazonaws.com, and PutRolePolicy granting `ssm:*` on `arn:aws:ssm:<region>:<account>:parameter/<prefix>/*` only.
3. cloudformation CreateStack with a template whose resources are AWS::SSM::Parameter entries under <prefix>, and wait for CREATE_COMPLETE (no RoleARN yet).
4. CreateChangeSet(ChangeSetType=UPDATE, RoleARN=<the role>) adding a second parameter inside <prefix>, execute it, and wait for UPDATE_COMPLETE; DescribeStacks now reports that RoleARN.
5. CreateChangeSet(ChangeSetType=UPDATE) with NO RoleARN, adding a third AWS::SSM::Parameter whose Name is OUTSIDE <prefix>, and execute it. The stack must reach UPDATE_ROLLBACK_COMPLETE.
6. DescribeStackEvents and read the single CREATE_FAILED event for that new logical resource.
7. Expected ResourceStatusReason: Resource handler returned message: "Access denied for operation 'PutParameter'." (RequestToken: <uuid>, HandlerErrorCode: AccessDenied). Actual: the quoted message is `Error occurred during operation 'PutParameter': <full IAM not-authorized sentence>`.
8. Re-replay the id in trace_ids to confirm the fix.
