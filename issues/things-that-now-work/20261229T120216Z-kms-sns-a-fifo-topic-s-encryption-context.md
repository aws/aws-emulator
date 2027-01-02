Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__sns.fifo-topic-arn-suffix-is-part-of-the-encryption-context-a-key-policy-matches
Issue-Key: kms__sns|Publish|KMSAccessDenied
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# kms__sns: a FIFO topic's encryption context drops the .fifo suffix, so a key policy naming the suffixed topic ARN denies its own Publish (2 causes)

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Publish

## Description
Two causes, both observed on the single failing check.

Cause 1 of 2: Publish to an SSE-enabled FIFO topic is refused KMSAccessDenied even though the key policy's encryption-context condition names that topic's exact ARN.
AWS: when SNS asks KMS for a data key on behalf of a topic it passes the encryption context `aws:sns:topicArn` = the topic's full ARN, and a FIFO topic's ARN KEEPS its `.fifo` suffix. A key policy that Denies kms:GenerateDataKey*/kms:Decrypt under StringNotEquals on `kms:EncryptionContext:aws:sns:topicArn` = arn:<partition>:sns:<region>:<account>:<name>.fifo therefore permits the FIFO topic's publishes (each returning a 20-digit SequenceNumber) and refuses the unsuffixed sibling topic's (recorded behavior only; reference cited in the check: the SNS topic-encryption guide).
Emulator: the first Publish to the .fifo topic is refused KMSAccessDenied ('kms:GenerateDataKey ... with an explicit deny in a resource-based policy'), i.e. the Deny matched — the encryption context the emulator sends for a FIFO topic does not equal the topic ARN the key policy names (the `.fifo` suffix is dropped, or the context key is not populated at all).
Why: every encrypted FIFO topic whose CMK is scoped by an encryption-context condition — the pattern AWS documents for restricting a key to one topic — becomes unusable: every Publish is denied. A client cannot work around it, since the policy it must write is the one AWS documents.
Fix: the encryption-context the SNS Publish path builds before calling KMS GenerateDataKey (the topic's SSE/data-key component) — pass the topic's full ARN, `.fifo` suffix included.

Cause 2 of 2: the KMSAccessDenied message omits the authorization-details sentence AWS appends.
AWS: the message is `User: <caller arn> is not authorized to perform: kms:GenerateDataKey on resource: <key arn> with an explicit deny in a resource-based policy. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<authorization id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization id> (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <request id>; Proxy: null)`. Fixed text: everything outside the angle brackets, including the `. Go to https://... for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: ` sentence and the trailing `; Proxy: null)`. Variable parts: the caller ARN, the key ARN, the Region, and the two opaque per-request ids (an id value itself is never part of the requirement). Smithy (com.amazonaws.sns): Publish declares KMSAccessDeniedException, awsQueryError code KMSAccessDenied, HTTP 400 — the code and status are correct.
Emulator: the message jumps straight from `...with an explicit deny in a resource-based policy` to ` (Service: AWSKMS; Status Code: 400; ...)`, omitting the period and the whole console/GetRequestAuthorizationDetails sentence.
Why: the error message is a requirement; a client that surfaces or parses KMS's refusal loses the authorization-id trailer AWS always appends on an explicit-deny path.
Fix: the KMS access-denied message rendering used by the SNS publish path.

Traces (both causes): kms__sns.fifo-topic-arn-suffix-is-part-of-the-encryption-context-a-key-policy-matches.

## Evidence
Cause 1: botocore.errorfactory.KMSAccessDeniedException on Publish to the .fifo topic — "User: arn:aws:iam::<account>:user/<user> is not authorized to perform: kms:GenerateDataKey on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <id>; Proxy: null)". Expected: Publish succeeds with a 20-digit SequenceNumber, and only the unsuffixed topic's Publish is denied.
Cause 2: the same message is missing ". Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>" before the "(Service: AWSKMS; ...)" trailer.

## Steps to Reproduce
1. kms.create_key with a policy that Allows the account root kms:* and Denies kms:GenerateDataKey*/kms:Decrypt for the root principal under Condition StringNotEquals {"kms:EncryptionContext:aws:sns:topicArn": "arn:aws:sns:<region>:<account>:<base>.fifo"}.
2. sns.create_topic(Name='<base>.fifo', Attributes={'FifoTopic':'true','KmsMasterKeyId':<key arn>}) and sns.create_topic(Name='<base>', Attributes={'KmsMasterKeyId':<key arn>}).
3. sns.publish(TopicArn=<fifo arn>, Message=..., MessageGroupId='g1', MessageDeduplicationId='d0') — must succeed with a 20-digit SequenceNumber; the emulator refuses it KMSAccessDenied.
4. sns.publish(TopicArn=<unsuffixed arn>, Message=...) — must be refused KMSAccessDenied with the full message including the authorization-details sentence.
