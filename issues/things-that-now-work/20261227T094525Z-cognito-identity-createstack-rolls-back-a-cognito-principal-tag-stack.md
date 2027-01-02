Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity.deploy-cognito-identity-3-cfn-principal-tag-governs-tenant-access
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity.deploy-cognito-identity-3-cfn-principal-tag-governs-tenant-access|_wait_stack#9|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: 3cb80f5034847aaa77b31847ed662a9f24677ff2

# CreateStack rolls back a Cognito principal-tag stack because its AWS::S3::Bucket is refused by S3 with 400 AuthorizationHeaderMalformed ('expecting us-east-1')

> _Note: this issue was identified against the code base at commit `3cb80f5034847aaa77b31847ed662a9f24677ff2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose template declares an AWS::S3::Bucket (with an explicit, valid, lower-case BucketName) alongside AWS::Cognito::UserPool, ::UserPoolClient, ::IdentityPool, ::IdentityPoolPrincipalTag, ::IdentityPoolRoleAttachment and a federated AWS::IAM::Role settles at ROLLBACK_COMPLETE instead of CREATE_COMPLETE, because the provisioning call CloudFormation itself makes for the bucket is refused by the emulator's S3 with a SigV4 credential-scope region error. Failing check: cognito-identity.deploy-cognito-identity-3-cfn-principal-tag-governs-tenant-access.

AWS: CloudFormation provisions AWS::S3::Bucket by calling S3 CreateBucket for the named bucket in the stack's own region (CreateBucketConfiguration.LocationConstraint set to that region when it is not us-east-1). The resource reaches ResourceStatus CREATE_COMPLETE, Fn::GetAtt on its Arn resolves for the role policy that scopes s3:GetObject by ${aws:PrincipalTag/...}, and the stack reaches StackStatus CREATE_COMPLETE. Smithy (s3): CreateBucket models only BucketAlreadyExists and BucketAlreadyOwnedByYou; AuthorizationHeaderMalformed is S3's refusal for a request whose SigV4 credential-scope region does not match the region of the addressed endpoint/bucket, and it is not a correct answer for a CreateBucket addressed to and signed for the caller's own region. Smithy (cloudformation): StackStatus carries CREATE_COMPLETE and ROLLBACK_COMPLETE and ResourceStatus carries CREATE_COMPLETE/CREATE_FAILED — the enum values are well-formed, the terminal state is wrong. Recorded behavior only: in this very check the harness's own s3 clients, signed for the request region, are accepted by this emulator (PutObject/GetObject against the same style of bucket succeed elsewhere in the suite); only the call CloudFormation makes for itself is refused.

Emulator: DescribeStacks settles the stack at ROLLBACK_COMPLETE, and DescribeStackEvents carries the bucket's logical id with ResourceStatus CREATE_FAILED and ResourceStatusReason: Resource handler returned message: "The authorization header is malformed; the region '<region signed for>' is wrong; expecting '<region the emulator expects>' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region '<region signed for>' is wrong; expecting '<region the emulator expects>' ..." (RequestToken: <token>, HandlerErrorCode: InvalidRequest). In that message the fixed text is "The authorization header is malformed; the region '...' is wrong; expecting '...'"; the two region names are values taken from the request and the emulator's state (us-west-2 and us-east-1 in this run), and the request ids, request token, SDK attempt count, generated stack name and generated bucket name are per-run values that are no part of the requirement. The refusal's HTTP status 400 and error code AuthorizationHeaderMalformed are what the emulator's S3 returned; the requirement is that no such refusal occurs at all for a regional CreateBucket made by the stack's own provisioner.

Why: a client cannot deploy the documented Cognito identity-pool principal-tag estate. The bucket whose objects the tag-scoped role policy gates never exists, every other resource in the stack (user pool, identity pool, principal-tag mapping, role attachment) is torn down by the rollback, and the behaviour that depends on it — a federated Cognito session whose principal tag alone decides which tenant prefix s3:GetObject may read, including the in-place PrincipalTags update and the UseDefaults=true swap to {client: aud, username: sub} — can never be exercised. Effectively any stack that merely contains an S3 bucket is undeployable outside us-east-1.

Hypothesis (stated by neither the model nor the recording): the provisioner's in-process S3 client resolves an endpoint the emulator treats as us-east-1 while signing for the stack's region, or the S3 SigV4 credential-scope region gate fixes the expected region at us-east-1 for internally originated calls.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm and the region/endpoint its in-process S3 client resolves — equivalently the S3 SigV4 credential-scope region check that insists on us-east-1 for a regional bucket.

Open issues that do NOT cover this check (none carries its replay key, and the suite did not mark it OWNED or ALREADY FILED): 20261227T082950Z-cloudformation-cognito-identity-sts-the-aws-s3-bucket.md reports the same region gate for the cloudformation__cognito-identity__sts heading and a different check id; 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md, 20261227T075343Z-cloudformation-s3-s3control-an-aws-s3-bucket-in.md, 20261227T074935Z-cloudformation-events-sqs-cdk-bootstrap-fails-the-staging.md and 20261227T075830Z-cloudformation-dynamodb-s3-every-s3-call-cloudformation-makes.md report it behind other front doors and other service headings.

Traces: cognito-identity.deploy-cognito-identity-3-cfn-principal-tag-governs-tenant-access.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 418/435 passed (96.1%); cognito-identity scored 321/331 and this is the only failing check in it that the report did not mark OWNED/ALREADY FILED.

Expected (AWS): DescribeStacks(StackName=<stack>).Stacks[0].StackStatus == 'CREATE_COMPLETE' with the AWS::S3::Bucket resource CREATE_COMPLETE and the stack Outputs (UserPoolId, ClientId, IdentityPoolId, ProviderName, PrincipalTagRef, BucketName) populated, after which the federated Cognito session's principal tag gates s3:GetObject on the templated tenant prefixes.

Actual (emulator): AssertionError: stack sim2real-cfn-cip-ptag-<suffix> reached 'ROLLBACK_COMPLETE': [('Bucket', 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' ..." (RequestToken: <token>, HandlerErrorCode: InvalidRequest)')]

The region pair, request ids, request token and generated stack/bucket names are this run's values; the requirement is that CloudFormation's CreateBucket for a bucket in the request's region succeeds and both the bucket resource and the stack reach CREATE_COMPLETE.

## Steps to Reproduce
1. Build and boot the emulator from this checkout in a non-us-east-1 region and replay simparity-behavioral-aws-v1, re-running cognito-identity.deploy-cognito-identity-3-cfn-principal-tag-governs-tenant-access.
2. Or directly: cloudformation CreateStack with Capabilities=['CAPABILITY_NAMED_IAM'] and a template whose Resources include {"Bucket": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": "<unique lower-case name>", "Tags": [...]}}} together with AWS::Cognito::UserPool, ::UserPoolClient, ::IdentityPool, ::IdentityPoolPrincipalTag (PrincipalTags {tenant: 'custom:tenant'}, UseDefaults false), ::IdentityPoolRoleAttachment and an AWS::IAM::Role trusted by cognito-identity.amazonaws.com whose inline policy scopes s3:GetObject to Fn::GetAtt Bucket.Arn + '/tenant/${aws:PrincipalTag/tenant}/*'.
3. Poll DescribeStacks until terminal — observe ROLLBACK_COMPLETE, and DescribeStackEvents showing the bucket's logical id CREATE_FAILED with S3's 400 AuthorizationHeaderMalformed "The authorization header is malformed; the region '<request region>' is wrong; expecting 'us-east-1'" as its ResourceStatusReason.
4. Requirement: the bucket resource and the stack both reach CREATE_COMPLETE. A direct s3 CreateBucket/PutObject signed for the same region already succeeds against this emulator, so only the call CloudFormation makes for itself diverges.
