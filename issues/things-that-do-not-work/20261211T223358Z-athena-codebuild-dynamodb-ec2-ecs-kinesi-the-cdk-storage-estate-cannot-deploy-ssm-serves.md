Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys
Issue-Key: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys|_run_cli#13|AssertionError|assert result.returncode == 0, (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.rds#AmazonRDSv19 com.amazonaws.route53#AWSDnsV20130401 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: 6f9e1e494967479e2dad48138530142f7054ce7e

# The CDK storage estate cannot deploy: SSM serves no AWS-owned /aws/service/* public parameter, so CloudFormation cannot resolve the Canonical Ubuntu ami-id parameter and `cdk deploy --all` exits 1

> _Note: this issue was identified against the code base at commit `6f9e1e494967479e2dad48138530142f7054ce7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetParameters

## Description
One net-new root cause.

Cause 1 of 1: the AWS-owned, read-only public-parameter namespace rooted at /aws/service/* is absent from the emulator's SSM parameter store, so GetParameters reports a published Canonical Ubuntu ami-id path as an invalid name and CloudFormation cannot resolve a template parameter of type AWS::SSM::Parameter::Value<AWS::EC2::Image::Id> that points at it. Every stack of the two-Region CDK storage estate that declares an SSM-resolved machine image therefore fails, and `cdk deploy --all` exits non-zero before any of the estate's assertions can run. Failing check: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys (verdict: mismatch).

AWS: Smithy (com.amazonaws.ssm#AmazonSSM): GetParameters input Names is required, a list with @length min 1 / max 10 of PSParameterName; output GetParametersResult carries Parameters (ParameterList) and InvalidParameters (the subset of requested names that resolve to nothing); the only modeled errors are InternalServerError (500) and InvalidKeyId (400) — an unresolvable name is reported in InvalidParameters, not as an error. Beyond the parameters an account writes, AWS serves a read-only AWS-owned namespace rooted at /aws/service/*, in which Canonical publishes Ubuntu AMI ids at /aws/service/canonical/ubuntu/server/<release>/stable/current/<architecture>/hvm/<root-device>/ami-id. For a published release AWS answers HTTP 200 with that path under Parameters (Name echoing the requested path verbatim, Type "String", Value the Region's "ami-"-prefixed image id) and an empty InvalidParameters, in every Region the release is published in. CloudFormation resolves a template parameter whose Type is AWS::SSM::Parameter::Value<AWS::EC2::Image::Id> through exactly that call before it creates any resource; only when the name comes back under InvalidParameters does it refuse the stack, with the fixed text "Unable to fetch parameters [" … "] from parameter store for this account." whose single variable part is the requested parameter path taken from the template. The release number, architecture, root-device token and the resolved AMI id are values taken from the template and the Region's catalog, never literals of one run.

Emulator: the deploy of the storage estate ends with CloudFormation reporting `Unable to fetch parameters [/aws/service/canonical/ubuntu/server/22.04/stable/current/amd64/hvm/ebs-gp2/ami-id` … , i.e. SSM returned that published path under InvalidParameters (no Parameter, no Value) rather than resolving it to an "ami-"-prefixed image id. The CloudFormation refusal itself is the right shape for an unresolvable name; what diverges is that the name is unresolvable at all — the emulator's parameter store holds only account-written parameters and has no /aws/service/* catalog, so a path AWS publishes is indistinguishable from one it never published. `cdk deploy --all` exits 1 and the estate's post-deploy checks (ECS capacity, SNS fan-out, SSM-managed nodes, WAF ACL, the second Region's peer stacks) never run.

Why: resolving a distro image through an AWS-owned SSM public parameter is the documented, Region-portable way for CDK/CloudFormation templates and launch tooling to pin an AMI without hard-coding an id, and it is what aws-cdk-lib's MachineImage.fromSsmParameter / UbuntuImage emit. A client relying on AWS's behavior gets a hard deploy failure for a template AWS deploys: it cannot create any EC2/ASG/ECS-backed resource through an SSM-resolved image, and because the published and unpublished paths are refused identically it cannot tell "this release is not published in this Region" from "this store serves no public parameters", so fallback logic keyed on the empty InvalidParameters list never triggers correctly.

Fix: the ssm crate's parameter state needs the read-only AWS-owned /aws/service/* public-parameter catalog, and the GetParameter/GetParameters handlers need to resolve names against it (returning the path under Parameters with Type "String" and an "ami-" Value instead of listing it under InvalidParameters), with the resolved value joined to the EC2 public AMI catalog so DescribeImages serves the image it names. Related but distinct, and not covering this check: open issue 20261129T132721Z-ec2-ssm-ssm-getparameter-does-not-serve-the.md reports the same missing namespace through a direct ssm.GetParameter call under the ec2__ssm heading; this check reaches it through CloudFormation's SSM-typed template-parameter resolution during a CDK deploy and carries its own replay key. Open issue 20261127T205235Z-ec2-aws-owned-ami-snapshot-and-prefix-list.md covers EC2's own AWS-owned catalogs, not SSM's public parameters.

Traces: behavioral check athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys.

## Evidence
Failing check: [mismatch] athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys

Replay output (tail):
  File "check_athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm_cdk_storage_estate_two_regions_serves_and_destroys.py", line 1072, in _cdk
    _run_cli(ctx, cmd, work, timeout_s, f"`cdk {' '.join(args[:2])}`")
  File "...", line 1083, in _run_cli
    assert result.returncode == 0, (
  AssertionError: `cdk deploy --all` exited 1, expected 0; output tail: "... WARNING minHealthyPercent has not been configured ... sim2real-ds-<id>-Ecs/FargateService\nUnable to fetch parameters [/aws/service/canonical/ubuntu/server/22.04/stable/current/amd64 ..."

Expected (AWS):
  ssm.GetParameters(Names=["/aws/service/canonical/ubuntu/server/22.04/stable/current/amd64/hvm/ebs-gp2/ami-id"])
  -> HTTP 200, Parameters=[{Name: <the requested path, echoed verbatim>, Type: "String", Value: "ami-..." (the Region's Canonical Ubuntu 22.04 image id)}], InvalidParameters=[].
  CloudFormation then resolves the AWS::SSM::Parameter::Value<AWS::EC2::Image::Id> template parameter to that id and the stacks reach CREATE_COMPLETE, so `cdk deploy --all` exits 0.

Actual (emulator):
  the published path comes back under InvalidParameters (no Parameters entry, no Value), so CloudFormation refuses the stack with "Unable to fetch parameters [<path>] from parameter store for this account." — fixed text "Unable to fetch parameters [" / "] from parameter store for this account.", variable part the parameter path taken from the template — and `cdk deploy --all` exits 1.

The emulator refuses the published /22.04/ path exactly as it would an unpublished release, which is what shows the whole /aws/service/* namespace is absent rather than partially published. The stack ids, bucket names and temp paths in the output tail are per-run values, not part of the requirement.

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Run check athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys and observe `cdk deploy --all` exit 1 with CloudFormation reporting "Unable to fetch parameters [/aws/service/canonical/ubuntu/server/22.04/stable/current/amd64/hvm/ebs-gp2/ami-id] ...".
3. Or reproduce directly without CDK:
   a. ssm.get_parameters(Names=["/aws/service/canonical/ubuntu/server/22.04/stable/current/amd64/hvm/ebs-gp2/ami-id"]) -> observe the path in InvalidParameters and an empty Parameters list, instead of one Parameter with Type "String" and an "ami-"-prefixed Value.
   b. cloudformation.create_stack with a template declaring Parameters: {Ami: {Type: "AWS::SSM::Parameter::Value<AWS::EC2::Image::Id>", Default: "/aws/service/canonical/ubuntu/server/22.04/stable/current/amd64/hvm/ebs-gp2/ami-id"}} and one AWS::EC2::Instance using !Ref Ami -> observe the stack refused with "Unable to fetch parameters [...]" instead of creating the instance from the resolved AMI id.
   c. ec2.describe_images(ImageIds=[<the Value from (a)>]) -> never reached; should serve exactly that one available, public, x86_64 hvm/ebs image.
