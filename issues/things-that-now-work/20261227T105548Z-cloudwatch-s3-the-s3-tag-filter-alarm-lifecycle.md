Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__s3.s3-tagfilter-alarm-e2e-check-lifecycle
Issue-Key: cloudwatch__s3.s3-tagfilter-alarm-e2e-check-lifecycle|phase#4|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.s3#AmazonS3
Issue-Commit: 7eb41f2d50c5fac9c1e2886826dea6e49096a683

# cloudwatch__s3: the S3 tag-filter alarm lifecycle stops in its deploy phase — the stack reaches ROLLBACK_COMPLETE instead of CREATE_COMPLETE

> _Note: this issue was identified against the code base at commit `7eb41f2d50c5fac9c1e2886826dea6e49096a683`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: phase 1 of 4 of the S3 tag-filter alarm lifecycle never completes — CreateStack on the lifecycle's template ends ROLLBACK_COMPLETE, so the tag-filtered bucket metrics, the alarm over them, the cleanup and the destroy phases are all ungraded.

AWS: CreateStack on a template carrying an AWS::S3::Bucket plus its tag-filtered metrics configuration and the CloudWatch alarm over those metrics reaches CREATE_COMPLETE in the caller's own region, and the alarm then evaluates the filtered bucket metrics. S3 CreateBucket in the stack's own region with a matching SigV4 credential scope succeeds (200); AWS answers 400 AuthorizationHeaderMalformed "The authorization header is malformed; the region '<signed>' is wrong; expecting '<expected>'" only on a genuine credential-scope/bucket region mismatch — fixed sentence frame, the two region names its only variable parts (recorded behavior only for the exact wording).

Emulator: the stack ends ROLLBACK_COMPLETE. Sibling checks in this same run that print their failed resources show the identical cause on their AWS::S3::Bucket resource: CREATE_FAILED with 'Resource handler returned message: "The authorization header is malformed; the region <caller region> is wrong; expecting <us-east-1> (Service: S3, Status Code: 400 ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed ..." (HandlerErrorCode: InvalidRequest)' — the bucket handler's own S3 calls are pinned to a us-east-1 credential scope, so both the create and the rollback delete are refused.

Why: no CloudWatch-over-S3 estate that declares its own bucket can be deployed outside us-east-1, so the whole tag-filtered bucket-metrics alarm feature is unreachable for clients.

Fix: the AWS::S3::Bucket resource handler's internal S3 client signing region / S3's request-authorization region gate; the stack's remaining resources (the bucket metrics configuration and the alarm) then have to create so the lifecycle can be graded.

Note: the same refusal is filed for other service headings (e.g. 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md); none carries this check's replay key.

Traces: the failing check below.

## Evidence
Expected (AWS): [phase 1/4 deploy] reaches CREATE_COMPLETE.
Actual (emulator): AssertionError: [phase 1/4 deploy] stack sim2real-tfa-e2e-... reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE; the AWS::S3::Bucket resource in the sibling stacks of this run is CREATE_FAILED with 'The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400 ...)'.

## Steps to Reproduce
1. Against a non-us-east-1 endpoint region, CreateStack from the tag-filter-alarm lifecycle template (an AWS::S3::Bucket with a tag-filtered metrics configuration plus a CloudWatch alarm over those metrics).
2. Poll DescribeStacks: the stack ends ROLLBACK_COMPLETE.
3. DescribeStackEvents: the bucket resource is CREATE_FAILED with the S3 AuthorizationHeaderMalformed 'expecting us-east-1' message on both the create and the rollback delete.
