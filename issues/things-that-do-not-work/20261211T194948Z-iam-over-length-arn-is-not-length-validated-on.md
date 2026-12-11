Issue-Source: trace-sweep-divergence
Issue-Trace: iam-get-policy-arn-length-edge
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-get-policy-arn-length-edge iam-get-policy-version-policy-arn-length-edge iam-list-policy-versions-arn-and-marker-length-edges iam-list-entities-for-policy-arn-and-path-prefix-length-edges iam-get-role-template-version-template-arn-length-edge iam-delegation-requests-owner-filter-errors
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetPolicy|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|GetPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|GetPolicy|4xx->4xx|status
Issue-Key: iam|GetPolicyVersion|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|GetPolicyVersion|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|GetPolicyVersion|4xx->4xx|status
Issue-Key: iam|ListPolicyVersions|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|ListPolicyVersions|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|ListPolicyVersions|4xx->4xx|status
Issue-Key: iam|ListEntitiesForPolicy|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|ListEntitiesForPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|ListEntitiesForPolicy|4xx->4xx|status
Issue-Key: iam|GetRoleTemplateVersion|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|GetRoleTemplateVersion|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|GetRoleTemplateVersion|4xx->4xx|status
Issue-Key: iam|ListDelegationRequests|4xx->2xx|$.ErrorResponse
Issue-Key: iam|ListDelegationRequests|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: b9413dd922e4cbeb7bc4869737d196360d2fdeae

# Over-length ARN is not length-validated on policy read, list and delegation paths

> _Note: this issue was identified against the code base at commit `b9413dd922e4cbeb7bc4869737d196360d2fdeae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPolicy

## Description
6 causes on the read/list side of the same fault: an ARN input past its modelled 2048-character ceiling is passed to entity lookup (or ignored outright) instead of being refused as unparseable.

Shared shape —
AWS: Smithy: every ARN member below targets `arnType` with @length min 20, max 2048 (e.g. GetSAMLProvider.SAMLProviderArn, AcquireRole.TemplateArn in the same model confirm the shared constraint). AWS refuses a value past that ceiling with HTTP 400, Error.Type `Sender`, Error.Code `ValidationError`, Error.Message `Invalid ARN:  Could not be parsed!` — fixed text, no variable part. `ValidationError` is the query-protocol service-common validation fault rather than a per-operation modelled error shape.
Emulator: answers 404 `NoSuchEntity` with a message that echoes the supplied ARN (`Policy <arn> ...`, `Role Template <arn> ...`), or — for ListDelegationRequests — answers 200 with a normal result page, never validating the filter ARN at all.
Why: callers cannot tell malformed input from a missing resource, and in the ListDelegationRequests case a request AWS rejects returns a success page, so a client that supplied a corrupt owner ARN silently receives an unfiltered/empty list it will treat as authoritative.
Fix: ARN length/format validation in each operation's input validation, before state lookup; serialize through the shared query-protocol ValidationError path.

Cause 1 of 6 — GetPolicy, over-length PolicyArn: expected 400/ValidationError/'Invalid ARN:  Could not be parsed!', got 404/NoSuchEntity/'Policy <arn> ...'. Trace: iam-get-policy-arn-length-edge#task#3.
Cause 2 of 6 — GetPolicyVersion, same expected vs actual. Trace: iam-get-policy-version-policy-arn-length-edge#task#2.
Cause 3 of 6 — ListPolicyVersions, same expected vs actual. Trace: iam-list-policy-versions-arn-and-marker-length-edges#task#4.
Cause 4 of 6 — ListEntitiesForPolicy, same expected vs actual. Trace: iam-list-entities-for-policy-arn-and-path-prefix-length-edges#task#3.
Cause 5 of 6 — GetRoleTemplateVersion, over-length role-template ARN: expected 400/ValidationError/'Invalid ARN:  Could not be parsed!', got 404/NoSuchEntity/'Role Template <arn> does not exist'-style text. Trace: iam-get-role-template-version-template-arn-length-edge#task#1.
Cause 6 of 6 — ListDelegationRequests with an over-length owner-filter ARN: expected 400 with the ErrorResponse envelope {Error:{Type:'Sender', Code:'ValidationError', Message:'Invalid ARN:  Could not be parsed!'}}, got HTTP 200 and a result body (no ErrorResponse at all). Trace: iam-delegation-requests-owner-filter-errors#task#4.

The attach/detach/write side of this fault is filed separately in this same pass.

## Evidence
Replay output per cause (verdict mismatch):
- causes 1-5: expected_status 400 -> actual_status 404; $.ErrorResponse.Error.Code expected 'ValidationError' got 'NoSuchEntity'; $.ErrorResponse.Error.Message expected 'Invalid ARN:  Could not be parsed!' got 'Policy <request arn> ...' / 'Role Template <request arn> ...'.
- cause 6: expected_status 400 -> actual_status 200; $.ErrorResponse missing (expected {'Error': {'Type': 'Sender', 'Code': 'ValidationError', 'Message': 'Invalid ARN:  Could not be parsed!'}}, got None).
Smithy: arnType @length {min 20, max 2048} on every ARN member involved.

## Steps to Reproduce
1. Replay the wire corpus (replay_wire_corpus).
2. Cause 1: fixture iam-get-policy-arn-length-edge step task#3 — GetPolicy with a PolicyArn longer than 2048 characters; observe 404 NoSuchEntity rather than 400 ValidationError 'Invalid ARN:  Could not be parsed!'.
3. Cause 6: fixture iam-delegation-requests-owner-filter-errors step task#4 — ListDelegationRequests with an over-length owner ARN; observe HTTP 200 with a result page instead of the 400 ValidationError.
4. Repeat with the remaining fixture#step pairs under Traces.
