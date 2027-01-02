Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__iam.logs-api-key-rejected-by-metrics-ingest cloudwatch__iam.metrics-api-key-inactive-rejected-until-reactivated cloudwatch__iam.metrics-api-key-secret-shown-once-and-reset-retires-it
Issue-Key: iam|CreateServiceSpecificCredential|NoSuchEntity
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# IAM CreateServiceSpecificCredential refuses cloudwatch.amazonaws.com, so CloudWatch OTLP API keys cannot be created

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateServiceSpecificCredential

## Description
Cause 1 of 1: CreateServiceSpecificCredential rejects the service name cloudwatch.amazonaws.com, so no CloudWatch API key (bearer token) can be minted and the whole OTLP bearer-token ingest surface is unreachable.

AWS: recorded behavior only — the set of supported service names is not in the Smithy model. AWS supports cloudwatch.amazonaws.com as a service-specific-credential service and returns a ServiceSpecificCredential carrying ServiceName, Status 'Active', a ServiceSpecificCredentialId (word characters, 20-128) and a one-time ServiceCredentialSecret used as the Bearer token for the OTLP endpoints (https://docs.aws.amazon.com/AmazonCloudWatch/latest/monitoring/CloudWatch-OTLP-MetricsBearerTokenAuth.html). NoSuchEntity with 'No such service <name> is supported for Service Specific Credentials' is AWS's refusal for an UNSUPPORTED service name only.

Emulator: every CreateServiceSpecificCredential for cloudwatch.amazonaws.com answers NoSuchEntity 'No such service cloudwatch.amazonaws.com is supported for Service Specific Credentials', so the three CloudWatch API-key traces cannot reach the ingest endpoint at all (they fail on the first call).

Why: a client cannot obtain a CloudWatch API key; bearer-token metrics/logs ingest, key deactivation and key reset are all unusable, and the refusal wrongly states the service is unsupported.

Fix: the CreateServiceSpecificCredential handler's supported-service list (and the companion List/Update/Delete and Reset paths), plus the OTLP endpoints that must accept the minted secret — an Inactive key must make ingest answer 403 with body {"code": 7, "message": "Authentication failed: invalid API key."}.

Traces: cloudwatch__iam.logs-api-key-rejected-by-metrics-ingest, cloudwatch__iam.metrics-api-key-inactive-rejected-until-reactivated, cloudwatch__iam.metrics-api-key-secret-shown-once-and-reset-retires-it.

## Evidence
All three checks fail on the same call: 'botocore.errorfactory.NoSuchEntityException: An error occurred (NoSuchEntity) when calling the CreateServiceSpecificCredential operation: No such service cloudwatch.amazonaws.com is supported for Service Specific Credentials'.
Expected: a ServiceSpecificCredential with ServiceName cloudwatch.amazonaws.com, Status 'Active' and a ServiceCredentialSecret.

## Steps to Reproduce
1. CreateUser and attach a policy allowing cloudwatch:PutMetricData and cloudwatch:CallWithBearerToken.
2. Call CreateServiceSpecificCredential(UserName=<user>, ServiceName='cloudwatch.amazonaws.com', CredentialAgeDays=1).
3. Observe NoSuchEntity instead of a credential.
