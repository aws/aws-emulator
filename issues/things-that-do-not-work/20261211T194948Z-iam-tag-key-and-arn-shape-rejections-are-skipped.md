Issue-Source: trace-sweep-divergence
Issue-Trace: iam-untag-mfa-device-invalid-input
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-untag-mfa-device-invalid-input iam-untag-policy-invalid-input iam-attach-group-policy-non-policy-arn-rejected iam-policy-tags-list-errors
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|UntagMFADevice|4xx->2xx|$.ErrorResponse
Issue-Key: iam|UntagMFADevice|4xx->2xx|status
Issue-Key: iam|UntagPolicy|4xx->2xx|$.ErrorResponse
Issue-Key: iam|UntagPolicy|4xx->2xx|status
Issue-Key: iam|UntagMFADevice|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|ListPolicyTags|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Related: 20261211T194948Z-iam-over-length-policy-arn-resolves-as-nosuchentity-on.md
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: b9413dd922e4cbeb7bc4869737d196360d2fdeae

# Tag-key and ARN-shape rejections are skipped or mis-coded on tagging and attach paths

> _Note: this issue was identified against the code base at commit `b9413dd922e4cbeb7bc4869737d196360d2fdeae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UntagMFADevice

## Description
5 causes, one fault: input the control plane refuses is either accepted outright or refused under the wrong error class.

Cause 1 of 5 — UntagMFADevice accepts reserved `aws:` tag keys.
AWS: Smithy UntagMFADevice errors include InvalidInputException (errorKind client, httpError 400, awsQueryError code `InvalidInput`). A TagKeys entry beginning with any case of the reserved `aws:` prefix is refused with HTTP 400, Error.Type `Sender`, Error.Code `InvalidInput`, Error.Message `The provided tag keys must not start with any case of "aws:", e.g. "AWS:", "Aws:", etc. since they are reserved AWS system tag keys.` — fixed text, no variable part.
Emulator: answers HTTP 200 with no ErrorResponse; the untag is treated as valid.
Why: a caller can address AWS system tag keys through the emulator, so a tag-governance test that relies on the reservation passes here and fails on AWS.
Fix: tag-key validation in the UntagMFADevice handler's input validation (shared tag-key validator), before state mutation.
Trace: iam-untag-mfa-device-invalid-input#task#3 (3 recorded steps in the cluster).

Cause 2 of 5 — UntagPolicy accepts a null/empty tag key.
AWS: HTTP 400, Error.Code `InvalidInput`, Error.Message `The provided tag keys must not be null/empty.` — fixed text. Smithy: UntagPolicy.TagKeys -> tagKeyListType, required; InvalidInputException modelled at 400/`InvalidInput`.
Emulator: HTTP 200, no ErrorResponse.
Why: same class of failure — an invalid tag request succeeds, and the caller believes a key was removed.
Fix: UntagPolicy input validation, same shared tag-key validator.
Trace: iam-untag-policy-invalid-input#task#4.

Cause 3 of 5 — UntagMFADevice not-found message is resource-worded instead of ARN-worded.
AWS: for a SerialNumber that is not a parseable MFA device ARN, the recorded refusal is HTTP 404 with Error.Message `Invalid ARN: <serialNumber>.` — fixed prefix `Invalid ARN: `, then the serial number from the request, then a period.
Emulator: HTTP 404 (status matches) with `MFA Device with serial number <serialNumber> does not exist.`
Why: the message is the only thing distinguishing 'you gave me something that is not an ARN' from 'that device is gone'; clients and operators branch on it.
Fix: the UntagMFADevice handler's not-found/ARN-parse refusal text.
Trace: iam-untag-mfa-device-invalid-input#task#5.

Cause 4 of 5 — AttachGroupPolicy uses InvalidInput where AWS uses ValidationError for a non-policy ARN.
AWS: an ARN that parses but is not an IAM policy ARN is refused with HTTP 400 Error.Code `ValidationError` (the query-protocol service-common validation fault).
Emulator: HTTP 400 (status matches) with Error.Code `InvalidInput`.
Why: the code, not just the text, is the contract; InvalidInput and ValidationError are different error shapes with different retry/handling semantics in the SDKs.
Fix: the AttachGroupPolicy input validation's error classification for ARN-shape failures.
Trace: iam-attach-group-policy-non-policy-arn-rejected#task#3.

Cause 5 of 5 — ListPolicyTags uses InvalidInput where AWS uses ValidationError.
AWS: HTTP 400 Error.Code `ValidationError` for the recorded invalid input.
Emulator: HTTP 400 with Error.Code `InvalidInput`.
Why and Fix: as cause 4, in the ListPolicyTags handler's validation path.
Trace: iam-policy-tags-list-errors#task#5.

## Evidence
Replay output (verdict mismatch):
- iam-untag-mfa-device-invalid-input#task#3: expected_status 400 -> actual 200; $.ErrorResponse missing (expected {'Error': {'Type': 'Sender', 'Code': 'InvalidInput', 'Message': 'The provided tag keys must not start with any case of "aws:", e.g. "AWS:", "Aws:", etc. since they are reserved AWS system tag keys.'}}, got None). Cluster also covers task#4 and task#6 of the same fixture.
- iam-untag-policy-invalid-input#task#4: expected_status 400 -> actual 200; expected Code 'InvalidInput', Message 'The provided tag keys must not be null/empty.'; got no ErrorResponse.
- iam-untag-mfa-device-invalid-input#task#5: 404 both sides; Error.Message expected 'Invalid ARN: <serial>.' got 'MFA Device with serial number <serial> does not exist.'
- iam-attach-group-policy-non-policy-arn-rejected#task#3: 400 both sides; Error.Code expected 'ValidationError' got 'InvalidInput'.
- iam-policy-tags-list-errors#task#5: 400 both sides; Error.Code expected 'ValidationError' got 'InvalidInput'.
Smithy: UntagMFADevice/UntagPolicy both model InvalidInputException (400, awsQueryError code InvalidInput) and NoSuchEntityException (404).

## Steps to Reproduce
1. Replay the wire corpus (replay_wire_corpus).
2. Cause 1: fixture iam-untag-mfa-device-invalid-input step task#3 — UntagMFADevice with a TagKeys entry starting 'aws:'; observe HTTP 200 instead of 400 InvalidInput with the reserved-prefix message.
3. Cause 2: fixture iam-untag-policy-invalid-input step task#4 — UntagPolicy with an empty tag key; observe HTTP 200 instead of 400 InvalidInput 'The provided tag keys must not be null/empty.'.
4. Cause 3: same MFA fixture step task#5 — an unparseable SerialNumber; compare the 404 message with 'Invalid ARN: <serial>.'.
5. Causes 4-5: fixtures iam-attach-group-policy-non-policy-arn-rejected#task#3 and iam-policy-tags-list-errors#task#5 — compare Error.Code with 'ValidationError'.
