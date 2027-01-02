Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3__stepfunctions.cfn-deploy-missing-sfn-permission-negative lambda__s3__stepfunctions.cfn-deploy-s3-notification-to-lambda-positive lambda__s3__stepfunctions.cfn-deploy-sfn-lambda-s3-stack-positive
Issue-Key: lambda__s3__stepfunctions.cfn-deploy-missing-sfn-permission-negative|_deploy_cfn#4|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: lambda__s3__stepfunctions.cfn-deploy-s3-notification-to-lambda-positive|_deploy_cfn#4|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: lambda__s3__stepfunctions.cfn-deploy-sfn-lambda-s3-stack-positive|_deploy_cfn#4|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 69e137ad8296741ecd0a9c9447070408db167b73

# lambda__s3__stepfunctions: every CreateStack composing AWS::S3::Bucket + AWS::IAM::Role + AWS::Lambda::Function (inline ZipFile) ends ROLLBACK_COMPLETE instead of CREATE_COMPLETE, so no cross-service CFN pipeline can be deployed

> _Note: this issue was identified against the code base at commit `69e137ad8296741ecd0a9c9447070408db167b73`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause under the suite heading `### lambda__s3__stepfunctions`, grounded in the three failing checks in trace_ids, none of which the replay marked ALREADY FILED or OWNED. The heading scored 23/26 and all three failures are the same symptom.

=== Cause 1 of 1: a stack whose template composes an S3 bucket, IAM roles and an inline-ZipFile Lambda function never reaches CREATE_COMPLETE — create fails and the stack rolls back ===
AWS: CreateStack with a TemplateBody (Capabilities CAPABILITY_IAM/CAPABILITY_NAMED_IAM) provisions each resource and the stack reaches StackStatus CREATE_COMPLETE with its Outputs populated; the three templates here use only AWS::S3::Bucket (BucketName via Fn::Sub, one of them with NotificationConfiguration.LambdaConfigurations), AWS::IAM::Role with inline Policies, AWS::Lambda::Function with Code.ZipFile and Runtime python3.11, AWS::Lambda::Permission and AWS::StepFunctions::StateMachine with an inline DefinitionString — all long-supported types with valid, in-range property values (bucket names stay under 63 characters, the role trust policies are well formed). Smithy: CreateStack's modeled errors are AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException; a provisioning failure is reported through stack events (CREATE_FAILED + ResourceStatusReason) and the terminal status, not through the CreateStack response — CreateStack itself returned 200 with a StackId here.
Emulator: all three stacks reach ROLLBACK_COMPLETE within the 300 s poll, so DescribeStacks never reports CREATE_COMPLETE and the checks cannot read Outputs (FunctionName, LambdaRoleName, StateMachineArn, BucketName, FunctionArn) at all. The checks assert on the terminal status only and therefore do not capture which resource failed or its ResourceStatusReason — a fixer must read DescribeStackEvents for the failing logical id. Hypothesis: the resource that fails is the AWS::S3::Bucket present in all three templates, refused by the same S3 SigV4 credential-scope Region gate that makes CloudFormation's other S3 traffic answer "The authorization header is malformed; the region '<request region>' is wrong; expecting 'us-east-1'" (see 20261227T075830Z-cloudformation-dynamodb-lambda-cdk-bootstrap-cannot-create-the.md, where `cdk bootstrap` cannot create its StagingBucket for that reason, and 20261227T092406Z-cloudformation-iam-s3-createchangeset-with-a-templateurl-in.md); the inline-ZipFile Lambda and the named IAM roles are the other candidates.
Why: the whole deploy-then-exercise path is dead for these clients — a CFN-deployed Lambda→Step Functions pipeline, an S3→Lambda notification wiring and the negative control that proves a missing states:StartExecution grant is what denies an invocation all fail at the deploy step, so neither the wiring nor the IAM behaviour behind it can be relied on.
Fix: the CloudFormation crate's create path for these resource types — the provisioning of AWS::S3::Bucket (and the Region/credential scope its internal S3 call signs with), then AWS::IAM::Role with inline Policies and AWS::Lambda::Function with Code.ZipFile — plus the stack-event reason it records for the failing resource.
Traces (check ids): lambda__s3__stepfunctions.cfn-deploy-sfn-lambda-s3-stack-positive, lambda__s3__stepfunctions.cfn-deploy-s3-notification-to-lambda-positive and lambda__s3__stepfunctions.cfn-deploy-missing-sfn-permission-negative.

No open issue carries these replay keys; the CFN fan-out failures under `### events__lambda__s3__stepfunctions` are OWNED by 20261227T074935Z-events-lambda-s3-stepfunctions-both-cloudformation-fan-out.md and are a disjoint set of check ids.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 1580/1650 passed (95.8%); `### lambda__s3__stepfunctions` scored 23/26 with these 3 failures.

- cfn-deploy-sfn-lambda-s3-stack-positive [mismatch]: AssertionError: Stack <name> ended in ROLLBACK_COMPLETE (template: Bucket + LambdaExecutionRole + SFNExecutionRole + StateMachine + LambdaFunction with Code.ZipFile).
- cfn-deploy-s3-notification-to-lambda-positive [mismatch]: AssertionError: Stack <name> ended in ROLLBACK_COMPLETE (template: LambdaRole + LambdaFunction + LambdaPermission + Bucket with NotificationConfiguration).
- cfn-deploy-missing-sfn-permission-negative [mismatch]: AssertionError: Stack <name> ended in ROLLBACK_COMPLETE (template: Bucket + SFNExecRole + StateMachine + LambdaRole + LambdaFunction).
- In each case CreateStack itself succeeded (a StackId was returned) and the harness polled DescribeStacks every 5 s for up to 300 s; the terminal status was ROLLBACK_COMPLETE, never CREATE_COMPLETE. Stack and resource names are per-run values (sim2real-xsvc-stk-<hex> and Fn::Sub-derived names); the requirement is that a stack of these resource types reaches CREATE_COMPLETE with its Outputs.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check ids in trace_ids.
2. CreateStack(StackName=<new name>, TemplateBody=<the heading's sfn-lambda-s3-stack.yaml>, Capabilities=['CAPABILITY_IAM','CAPABILITY_NAMED_IAM'], Tags=[...]) in the run's Region.
3. Poll DescribeStacks until the status is terminal. AWS reaches CREATE_COMPLETE with Outputs BucketName/FunctionArn/FunctionName/StateMachineArn; the emulator reaches ROLLBACK_COMPLETE.
4. Call DescribeStackEvents on the StackId and read the CREATE_FAILED event's LogicalResourceId and ResourceStatusReason to identify the refused resource (the three templates' only shared resource types are AWS::S3::Bucket, AWS::IAM::Role and AWS::Lambda::Function with Code.ZipFile).
