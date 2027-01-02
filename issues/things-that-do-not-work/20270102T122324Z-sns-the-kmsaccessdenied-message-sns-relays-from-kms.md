Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sns.encrypted-topic-whose-key-policy-withholds-usage-refuses-publish
Issue-Shape-Id: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Key: sns.encrypted-topic-whose-key-policy-withholds-usage-refuses-publish|run#19|AssertionError|assert (code, message) == ("KMSAccessDenied", expected), (
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: a16a8b50657586a0411d9326c7dbfccb0963eb3d

# sns: the KMSAccessDenied message SNS relays from KMS for a key-policy denial appends an authorization-details trailer AWS does not emit

> _Note: this issue was identified against the code base at commit `a16a8b50657586a0411d9326c7dbfccb0963eb3d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Publish

## Description
Cause 1 of 1: Publish to an SSE-KMS topic whose key policy grants no data-key usage is correctly refused KMSAccessDenied, but the message the emulator relays from KMS carries an extra sentence — a console authorization-details link and a GetRequestAuthorizationDetails authorization id — that AWS's relayed message for this resource-policy denial does not contain. Failing check id: sns.encrypted-topic-whose-key-policy-withholds-usage-refuses-publish.

AWS: Smithy: Publish error KMSAccessDeniedException, awsQueryError code KMSAccessDenied, HTTP 400 (services/service-com-amazonaws-sns-amazonsimplenotificationservice model). The message text itself is recorded behavior only: SNS relays the KMS refusal verbatim, and for a key whose key policy does not allow the data-key action the relayed text is exactly
  'User: <caller-arn> is not authorized to perform: kms:GenerateDataKey on resource: <key-arn> because no resource-based policy allows the kms:GenerateDataKey action (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <kms-request-id>; Proxy: null)'
Fixed text: 'User: ', ' is not authorized to perform: kms:GenerateDataKey on resource: ', ' because no resource-based policy allows the kms:GenerateDataKey action', and the parenthesised relay suffix '(Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: ', '; Proxy: null)'. Variable parts taken from the request and state: the caller's assumed-role ARN, the topic key's ARN, and the per-call KMS request id (a UUID; the check normalises it, so it is NOT the divergence). There is NO authorization-details sentence between the policy clause and the relay suffix.

Emulator: the same denial returns code KMSAccessDenied with the message
  '... because no resource-based policy allows the kms:GenerateDataKey action. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<auth-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <auth-id> (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <uuid>; Proxy: null)'
i.e. the policy clause is terminated with a period and a whole extra sentence (console link plus authorization id) is inserted before the relay suffix. The clause itself, the status and the error code all match; only that inserted sentence diverges.

Why: a client that asserts on, parses or matches the relayed KMS refusal (the common way an SNS publisher distinguishes 'key policy withholds usage' from other KMS failures, and the way tests and runbooks key off the refusal text) sees text AWS never produces; code that splits the message on its final ': ' to recover the relay's request id instead picks up a fabricated authorization id. The opposite-direction defect is tracked for KMS's own identity-based denials in 20261229T143122Z-iam-kms-kms-accessdeniedexception-messages-omit-the-per-request-authorization.md and for EC2 in 20261225T073115Z-ec2-iam-sts-…; neither covers the message SNS Publish relays, so this is filed separately.

Fix: the KMS-denial text the SNS Publish handler relays into KMSAccessDeniedException — the authorization-details sentence must not be appended for a resource-based-policy (key-policy) denial; the relayed text must end at '… action' followed directly by the '(Service: AWSKMS; …)' relay suffix.

Traces: sns.encrypted-topic-whose-key-policy-withholds-usage-refuses-publish.

## Evidence
AssertionError from check sns.encrypted-topic-whose-key-policy-withholds-usage-refuses-publish:
Expected (code, message) == ('KMSAccessDenied', "User: <assumed-role-arn> is not authorized to perform: kms:GenerateDataKey on resource: <key-arn> because no resource-based policy allows the kms:GenerateDataKey action (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <uuid>; Proxy: null)")
Actual: code 'KMSAccessDenied' (correct) with message "User: <assumed-role-arn> is not authorized to perform: kms:GenerateDataKey on resource: <key-arn> because no resource-based policy allows the kms:GenerateDataKey action. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<auth-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <auth-id> (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <uuid>; Proxy: null)".
The diff is solely the inserted period plus the 'Go to … authorization id: <auth-id>' sentence; the check derives the KMS request id from the actual message, so the per-run request id is not part of the mismatch.

## Steps to Reproduce
1. CreateKey with a key policy that allows the account root only the admin actions (kms:Create*, kms:Describe*, kms:Enable*, kms:List*, kms:Put*, kms:Update*, kms:Revoke*, kms:Disable*, kms:Get*, kms:Delete*, kms:TagResource, kms:UntagResource, kms:ScheduleKeyDeletion, kms:CancelKeyDeletion) — no kms:GenerateDataKey*/kms:Decrypt.
2. CreateTopic with Attributes={'KmsMasterKeyId': <that key id>}.
3. Create a role trusted by the account root whose inline policy allows sns:Publish on the topic and kms:GenerateDataKey*/kms:Decrypt on '*', assume it, and Publish to the topic with those credentials.
4. Read the ClientError: the code is KMSAccessDenied (correct) but the message contains an extra 'Go to https://…/authorization-details/<id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>' sentence that AWS's relayed KMS message for this key-policy denial does not include.
