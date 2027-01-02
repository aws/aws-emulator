Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys
Issue-Key: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys|_assert_workgroup_queries#17|AssertionError|assert result["StatusCode"] == 200 and "FunctionError" not in result, (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.rds#AmazonRDSv19 com.amazonaws.route53#AWSDnsV20130401 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: db3807ec3bb3e53475b050bf86ccaf2817864f99

# athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm: the storage estate's Athena query-executor Lambda ends Unhandled, so the workgroup's two queries are never started (1 cause)

> _Note: this issue was identified against the code base at commit `db3807ec3bb3e53475b050bf86ccaf2817864f99`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1: a synchronous Lambda Invoke of the CDK storage estate's QueryExecutorFunction — the function whose handler starts the estate's two Athena queries under the stack's workgroup — completes with an unhandled handler exception instead of a successful handler result, so the serve phase of the estate never reaches Athena at all.

AWS: Lambda Invoke (Smithy: Invoke, POST /2015-03-31/functions/{FunctionName}/invocations, response code 200; output members StatusCode (httpResponseCode), FunctionError (X-Amz-Function-Error header), Payload (httpPayload)). FunctionError is set ONLY when the function itself raised: AWS documents the two values "Handled" and "Unhandled", and omits the header entirely for a successful invocation. Recorded behavior only for the handler's own contract: the recording shows this Invoke returning StatusCode 200 with NO X-Amz-Function-Error header and a JSON payload of the form {"statusCode": 200, "body": "[{\"query\": 1, \"query_id\": \"<id>\"}, {\"query\": 2, \"query_id\": \"<id>\"}]"} — i.e. the handler ran to completion and returned the ids of two queries it started under the stack's workgroup. The two ids and the function's physical name are per-run values, not part of the requirement; the requirement is the absent FunctionError and the two-element body keyed 1 and 2.

Emulator: the same Invoke answers StatusCode 200 with X-Amz-Function-Error: Unhandled, i.e. the handler raised an exception that it did not catch. Because FunctionError is set, the check stops before it can read the payload, so the handler's own output and the downstream Athena assertions (GetQueryExecution reaching SUCCEEDED, the workgroup-enforced OutputLocation s3://<results-bucket>/results/<query-id>.csv, the COUNT(*) and LIMIT 10 result sets, and the LazySimpleSerDe text-table read-back) are never exercised. Every stack of the estate is CREATE_COMPLETE at this point, so deployment is not the problem — the failure is at the first in-function AWS call.

Hypothesis (neither the model nor the recording states the handler's internals): the in-function AWS SDK call the handler makes first — Athena StartQueryExecution with the stack's WorkGroup, against the Glue database/table the AthenaTable stack created — is answered in a way the handler does not expect (an error response, or a response missing QueryExecutionId), and the resulting SDK exception propagates out of the handler. The fix must establish which in-function call fails and make it answer as recorded; the divergence reported here is only that the handler ends Unhandled where AWS returns a clean 200 with no FunctionError.

Why: a client that deploys this estate and drives its query executor gets an opaque function failure in place of two started query executions. Nothing downstream of the executor can run: no query id is returned, so no caller can poll GetQueryExecution, fetch GetQueryResults, or rely on the workgroup's enforced result location. Because Invoke still answers HTTP 200, a caller that does not inspect the FunctionError header reads this as success and then fails on an empty/garbage payload.

Fix: belongs in whichever in-function AWS operation the handler calls first — on current evidence the athena StartQueryExecution handler and its workgroup/Glue-catalog resolution, reached through the lambda Invoke execution path that surfaces a handler exception as FunctionError=Unhandled. Reproduce the handler's in-function call chain, capture the exception text the emulator's Lambda runtime records for the invocation, and correct the operation that refuses; the Lambda Invoke path itself is reporting the handler failure correctly.

Note: this is NOT the cause already filed as 20261227T200654Z-athena-codebuild-dynamodb-ec2-ecs-kinesi-athena-codebuild-dynamodb-ec2-ecs-kinesis-rds-route53-211321.md, which is a `cdk destroy --all` exit-1 on a DynamoDB table carrying a resource policy — that one is in the estate's teardown phase, this one is in its serve phase and is reached first.

Traces: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys.

## Evidence
Failing check: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys [mismatch].

All thirty estate stacks in both regions are CREATE_COMPLETE (the per-stack DescribeStacks assertion before this one passes). The check then calls, in _assert_workgroup_queries:

    result = lam.invoke(FunctionName=out["LambdaFunctionName"], Payload=b"{}")
    assert result["StatusCode"] == 200 and "FunctionError" not in result

Expected (AWS / recording): StatusCode 200, no FunctionError member, Payload {"statusCode": 200, "body": "[{...query: 1...}, {...query: 2...}]"}; the two query ids then resolve to SUCCEEDED executions whose ResultConfiguration.OutputLocation is s3://<QueryResultsBucket>/results/<query-id>.csv, with rows [["_col0"], ["0"]] for the COUNT(*) and [["name", "created_date"]] for the LIMIT 10.

Actual (emulator):
  AssertionError: Invoke of '<estate-prefix>-QueryExecutorFunction...' returned 200 FunctionError='Unhandled'

(the function name in the report, 'sim2real-ds-6b2612aa2d34-QueryExecutorFunction626C-253E7D0B239F', is a per-run generated physical id and is not part of the requirement.)

Smithy (lambda): Invoke — output members StatusCode (httpResponseCode, default 0), FunctionError (X-Amz-Function-Error), Payload (httpPayload, @sensitive), ExecutedVersion; http {method: POST, uri: /2015-03-31/functions/{FunctionName}/invocations, code: 200}. FunctionError is present only for a handler-raised error ("Handled" or "Unhandled").

## Steps to Reproduce
1. Deploy the cdk_storage_estate CDK app against the emulator (`cdk bootstrap` in us-east-1 and us-west-2, then `cdk deploy --all --require-approval never`), as the check does; confirm all thirty stacks are CREATE_COMPLETE.
2. Read the AthenaWorkgroup stack's outputs: LambdaFunctionName, WorkgroupName, QueryResultsBucket, DatabaseName.
3. Call lambda Invoke on LambdaFunctionName with Payload=b"{}" (default RequestResponse invocation type).
4. Observe the response carries X-Amz-Function-Error: Unhandled (botocore surfaces it as result["FunctionError"] == "Unhandled") with StatusCode 200, instead of a 200 with no FunctionError and a payload of {"statusCode": 200, "body": "[{\"query\": 1, ...}, {\"query\": 2, ...}]"}.
5. Read the invocation's log/Payload to see which in-function AWS call raised (expected site: athena StartQueryExecution with WorkGroup=<WorkgroupName> over the estate's Glue database), then re-run that call directly with the same arguments to reproduce the refusal outside Lambda.
