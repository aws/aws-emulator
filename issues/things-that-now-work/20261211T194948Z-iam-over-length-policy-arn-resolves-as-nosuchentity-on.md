Issue-Source: trace-sweep-divergence
Issue-Trace: iam-attach-group-policy-name-and-arn-length-edges
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-attach-group-policy-name-and-arn-length-edges iam-attach-role-policy-name-and-arn-length-edges iam-attach-user-policy-name-and-arn-length-edges iam-create-policy-version-policy-arn-length-edge iam-delete-policy-arn-length-edge iam-delete-policy-version-policy-arn-length-edge iam-detach-group-policy-name-and-arn-length-edges iam-detach-role-policy-lengths-past-maximum-rejected iam-detach-user-policy-name-and-arn-length-edges iam-set-default-policy-version-policy-arn-length-edge
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|AttachGroupPolicy|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|AttachGroupPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|AttachGroupPolicy|4xx->4xx|status
Issue-Key: iam|AttachRolePolicy|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|AttachRolePolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|AttachRolePolicy|4xx->4xx|status
Issue-Key: iam|AttachUserPolicy|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|AttachUserPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|AttachUserPolicy|4xx->4xx|status
Issue-Key: iam|CreatePolicyVersion|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|CreatePolicyVersion|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|CreatePolicyVersion|4xx->4xx|status
Issue-Key: iam|DeletePolicy|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|DeletePolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|DeletePolicy|4xx->4xx|status
Issue-Key: iam|DeletePolicyVersion|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|DeletePolicyVersion|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|DeletePolicyVersion|4xx->4xx|status
Issue-Key: iam|DetachGroupPolicy|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|DetachGroupPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|DetachGroupPolicy|4xx->4xx|status
Issue-Key: iam|DetachRolePolicy|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|DetachRolePolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|DetachRolePolicy|4xx->4xx|status
Issue-Key: iam|DetachUserPolicy|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|DetachUserPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|DetachUserPolicy|4xx->4xx|status
Issue-Key: iam|SetDefaultPolicyVersion|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|SetDefaultPolicyVersion|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|SetDefaultPolicyVersion|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: b9413dd922e4cbeb7bc4869737d196360d2fdeae

# Over-length policy ARN resolves as NoSuchEntity on attach, detach and policy-write paths

> _Note: this issue was identified against the code base at commit `b9413dd922e4cbeb7bc4869737d196360d2fdeae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachGroupPolicy

## Description
10 causes, one per operation, all of the same fault: a PolicyArn longer than the modelled maximum is carried into entity lookup instead of being rejected as a malformed ARN, so the request fails 404 NoSuchEntity rather than 400 ValidationError.

Shared shape of every cause —
AWS: Smithy: the PolicyArn member of each of these operations targets `arnType` with @length min 20, max 2048 (verified for AttachRolePolicy.PolicyArn, UntagPolicy.PolicyArn). A value past that ceiling is not a resource that may or may not exist; the control plane refuses it at ARN parsing, with HTTP 400, Error.Type `Sender`, Error.Code `ValidationError` and Error.Message `Invalid ARN:  Could not be parsed!` (fixed text, exactly as recorded, including the double space; the message carries no variable part). Note `ValidationError` is not one of the operation's modelled error shapes — it is the query-protocol service-common validation fault, which is why the model alone does not name it; the recorded responses do.
Emulator: answers HTTP 404 with Error.Code `NoSuchEntity` and a message of the form `Policy <the-request-arn> ...` — i.e. it echoes the over-long ARN back as a not-found entity, having skipped ARN-length/format validation entirely.
Why: a client cannot distinguish a client-side programming error (malformed ARN) from a missing policy. 400 ValidationError is non-retryable input validation; 404 NoSuchEntity is an interpretable 'create it first' state. SDK waiters and CDK/Terraform-style reconcilers branch on exactly this distinction and will retry or attempt to create a policy whose ARN can never be valid.
Fix: the ARN length/format guard belongs in each operation's input validation, ahead of the state lookup, emitting the shared query-protocol ValidationError serializer.

Cause 1 of 10 — AttachGroupPolicy. Expected 400/ValidationError/'Invalid ARN:  Could not be parsed!', got 404/NoSuchEntity. Trace: iam-attach-group-policy-name-and-arn-length-edges#task#5.
Cause 2 of 10 — AttachRolePolicy. Same expected vs actual. Trace: iam-attach-role-policy-name-and-arn-length-edges#task#5.
Cause 3 of 10 — AttachUserPolicy. Same expected vs actual. Trace: iam-attach-user-policy-name-and-arn-length-edges#task#6.
Cause 4 of 10 — CreatePolicyVersion. Same expected vs actual. Trace: iam-create-policy-version-policy-arn-length-edge#task#3.
Cause 5 of 10 — DeletePolicy. Same expected vs actual. Trace: iam-delete-policy-arn-length-edge#task#4.
Cause 6 of 10 — DeletePolicyVersion. Same expected vs actual. Trace: iam-delete-policy-version-policy-arn-length-edge#task#4.
Cause 7 of 10 — DetachGroupPolicy. Same expected vs actual. Trace: iam-detach-group-policy-name-and-arn-length-edges#task#6.
Cause 8 of 10 — DetachRolePolicy. Same expected vs actual. Trace: iam-detach-role-policy-lengths-past-maximum-rejected#task#6.
Cause 9 of 10 — DetachUserPolicy. Same expected vs actual. Trace: iam-detach-user-policy-name-and-arn-length-edges#task#7.
Cause 10 of 10 — SetDefaultPolicyVersion. Same expected vs actual. Trace: iam-set-default-policy-version-policy-arn-length-edge#task#2.

A companion issue filed in this same pass covers the identical fault on the read/list paths (GetPolicy, GetPolicyVersion, ListPolicyVersions, ListEntitiesForPolicy, GetRoleTemplateVersion, ListDelegationRequests); the two issues share the fix site but are separate work items.

## Evidence
Per cause, replay reports (verdict mismatch):
- expected_status 400, actual_status 404
- $.ErrorResponse.Error.Code: expected 'ValidationError', got 'NoSuchEntity'
- $.ErrorResponse.Error.Message: expected 'Invalid ARN:  Could not be parsed!', got 'Policy arn:aws:iam::<account>:policy/<the over-long name supplied in the request> ...'
The actual message varies only by the request's own ARN; the expected message is fixed text with no variable part.
Smithy (services/service-com-amazonaws-iam-awsidentitymanagementv20100508): AttachRolePolicy.PolicyArn -> arnType, @length {min 20, max 2048}; identical binding on the other nine inputs.

## Steps to Reproduce
1. Replay the wire corpus against the emulator (replay_wire_corpus).
2. For cause 1, replay fixture iam-attach-group-policy-name-and-arn-length-edges step task#5: AttachGroupPolicy with a PolicyArn whose resource portion pushes the ARN past 2048 characters.
3. Observe HTTP 404 ErrorResponse/Error/Code=NoSuchEntity instead of HTTP 400 Code=ValidationError, Message='Invalid ARN:  Could not be parsed!'.
4. Repeat with each fixture#step listed under Traces for the other nine operations.
