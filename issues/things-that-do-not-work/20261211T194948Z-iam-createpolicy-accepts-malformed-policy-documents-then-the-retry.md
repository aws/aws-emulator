Issue-Source: trace-sweep-divergence
Issue-Trace: iam-create-policy-action-notaction-exclusive
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-create-policy-action-notaction-exclusive iam-create-policy-duplicate-sid-rejected iam-create-policy-sid-charset-rejected iam-create-policy-unknown-element-rejected iam-malformed-condition-block-create-policy
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|CreatePolicy|4xx->2xx|$.ErrorResponse
Issue-Key: iam|CreatePolicy|4xx->2xx|status
Issue-Key: iam|CreatePolicy|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|CreatePolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|CreatePolicy|4xx->4xx|status
Issue-Key: iam|CreatePolicy|2xx->4xx|$.CreatePolicyResponse
Issue-Key: iam|CreatePolicy|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: b9413dd922e4cbeb7bc4869737d196360d2fdeae

# CreatePolicy accepts malformed policy documents, then the retry collides

> _Note: this issue was identified against the code base at commit `b9413dd922e4cbeb7bc4869737d196360d2fdeae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePolicy

## Description
3 causes: one root defect (no policy-document validation) and the two state divergences it produces downstream in the same scenarios.

Cause 1 of 3 — a syntactically invalid policy document is accepted.
AWS: Smithy CreatePolicy models MalformedPolicyDocumentException (errorKind client, httpError 400, awsQueryError code `MalformedPolicyDocument`) and PolicyDocument -> policyDocumentType @length {min 1, max 131072}. The length/charset constraints are not the whole contract: AWS parses the document and refuses a document that mixes Action with NotAction, repeats a Sid, uses a Sid outside the permitted charset, carries an unknown top-level element, or carries a malformed Condition block, with HTTP 400, Error.Type `Sender`, Error.Code `MalformedPolicyDocument`, Error.Message `Syntax errors in policy.` — fixed text, no variable part.
Emulator: answers HTTP 200 and creates the policy; no ErrorResponse is produced for any of the five recorded malformed documents (Action/NotAction exclusivity, duplicate Sid, Sid charset, unknown element, malformed Condition).
Why: the emulator will store policy documents AWS would never accept, so every later read, attach and simulate in the account operates on a document with no AWS counterpart — a policy-authoring tool validated against the emulator ships documents AWS rejects.
Fix: a policy-document parser/validator in the CreatePolicy handler's validation, ahead of state insert, emitting MalformedPolicyDocument.
Trace: iam-create-policy-action-notaction-exclusive#task#1 (cluster also covers iam-create-policy-duplicate-sid-rejected#task#1, iam-create-policy-sid-charset-rejected#task#1, iam-create-policy-unknown-element-rejected#task#1, iam-malformed-condition-block-create-policy#task#1).

Cause 2 of 3 — the follow-up CreatePolicy in the same scenario is refused as a duplicate.
AWS: because the first call was refused, the policy name is still free; the recorded second call is again refused with 400 `MalformedPolicyDocument` / `Syntax errors in policy.`
Emulator: answers HTTP 409 Error.Code `EntityAlreadyExists` with `A policy called <policyName> already exists. Duplicate names are not allowed.` — the name was consumed by the call that should have failed.
Why: the account's name space diverges from AWS after any malformed-document attempt; a caller retrying with a corrected document hits a phantom conflict.
Fix: follows from cause 1 (no state written on a rejected document); verify the EntityAlreadyExists path is reached only for genuinely taken names.
Trace: iam-create-policy-action-notaction-exclusive#task#2.

Cause 3 of 3 — the scenario's legitimate CreatePolicy (well-formed document, same name) is refused.
AWS: HTTP 200 with CreatePolicyResult/Policy (PolicyName, Arn, Path, DefaultVersionId v1, AttachmentCount 0, PermissionsBoundaryUsageCount 0, IsAttachable true, CreateDate/UpdateDate/PolicyId as generated values).
Emulator: HTTP 409 EntityAlreadyExists, no CreatePolicyResponse at all.
Why: a request AWS satisfies fails, so the scenario cannot proceed — the strongest client-visible form of this defect.
Fix: as cause 1.
Trace: iam-create-policy-action-notaction-exclusive#task#3.

## Evidence
Replay output (verdict mismatch):
- task#1: expected_status 400 -> actual 200; $.ErrorResponse missing (expected {'Error': {'Type': 'Sender', 'Code': 'MalformedPolicyDocument', 'Message': 'Syntax errors in policy.'}}, got None); affected_count 5 (five distinct malformed-document fixtures).
- task#2: expected_status 400 -> actual 409; Error.Code expected 'MalformedPolicyDocument' got 'EntityAlreadyExists'; Error.Message expected 'Syntax errors in policy.' got 'A policy called <policyName> already exists. Duplicate names are not allowed.'
- task#3: expected_status 200 -> actual 409; $.CreatePolicyResponse missing (expected CreatePolicyResult/Policy with DefaultVersionId 'v1', AttachmentCount '0', PermissionsBoundaryUsageCount '0', IsAttachable 'true', got None).
Smithy: CreatePolicy errors include MalformedPolicyDocumentException (client, 400, awsQueryError code MalformedPolicyDocument) and EntityAlreadyExistsException (client, 409).

## Steps to Reproduce
1. Replay the wire corpus (replay_wire_corpus).
2. Fixture iam-create-policy-action-notaction-exclusive step task#1: CreatePolicy with a statement carrying both Action and NotAction; observe HTTP 200 and a created policy instead of 400 MalformedPolicyDocument 'Syntax errors in policy.'.
3. Step task#2 of the same fixture: repeat the malformed create; observe 409 EntityAlreadyExists instead of the 400 refusal.
4. Step task#3: create the same-named policy with a well-formed document; observe 409 EntityAlreadyExists instead of HTTP 200 with CreatePolicyResult.
5. The same cause-1 behaviour reproduces on iam-create-policy-duplicate-sid-rejected, iam-create-policy-sid-charset-rejected, iam-create-policy-unknown-element-rejected and iam-malformed-condition-block-create-policy (step task#1 each).
