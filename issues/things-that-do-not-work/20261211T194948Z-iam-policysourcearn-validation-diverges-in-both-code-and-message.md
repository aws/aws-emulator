Issue-Source: trace-sweep-divergence
Issue-Trace: iam-simulate-principal-policy-source-arn-length-edge
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-simulate-principal-policy-source-arn-length-edge iam-get-context-keys-for-principal-policy-source-arn-length-edge
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|SimulatePrincipalPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|SimulatePrincipalPolicy|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|SimulatePrincipalPolicy|4xx->4xx|status
Issue-Key: iam|GetContextKeysForPrincipalPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|GetContextKeysForPrincipalPolicy|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|GetContextKeysForPrincipalPolicy|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: b9413dd922e4cbeb7bc4869737d196360d2fdeae

# policySourceArn validation diverges in both code and message on the policy simulator

> _Note: this issue was identified against the code base at commit `b9413dd922e4cbeb7bc4869737d196360d2fdeae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SimulatePrincipalPolicy

## Description
4 causes covering the two operations that take a PolicySourceArn. Both the at-the-ceiling rejection text and the past-the-ceiling error class diverge.

AWS (both operations): PolicySourceArn targets `arnType`/`ResourceNameType` with a 2048-character ceiling in the model. Two distinct AWS behaviours are recorded:
 (a) a value that violates the member constraint is refused by the query-protocol validator with HTTP 400 Error.Code `ValidationError` and the standard constraint template — fixed text `N validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must have length less than or equal to <limit>`, where the count, the echoed value, the member name and the limit are the variable parts taken from the request and the model;
 (b) a syntactically well-formed but unresolvable principal ARN is refused by the simulator itself with HTTP 400 Error.Code `InvalidInput` and Error.Message `Invalid ARN provided in the request: <arn>` — fixed prefix plus the request's own ARN. Smithy confirms InvalidInputException (httpError 400, awsQueryError code `InvalidInput`) is modelled on SimulateCustomPolicy/SimulatePrincipalPolicy; `ValidationError` is the service-common validation fault.
Emulator: for (a) it emits a differently worded message for the same rejection; for (b) it resolves the principal through its entity store and answers HTTP 404 `NoSuchEntity`, treating an unparseable principal ARN as a missing user.
Why: a simulator client that distinguishes 'your input is wrong' (400) from 'that principal does not exist' (404) draws the wrong conclusion — e.g. an access-review tool reports a deleted principal where AWS reports a malformed request, and the 404 is not even a modelled error for these operations' input validation path.
Fix: the PolicySourceArn validator in each simulate/context-keys handler's input validation — length/format check first, emitting the ValidationError constraint template, then the InvalidInput ARN-parse refusal, both ahead of any entity lookup.

Cause 1 of 4 — SimulatePrincipalPolicy, over-length PolicySourceArn: Error.Message diverges from the `N validation error detected: Value '<arn>' at 'policySourceArn' failed to satisfy constraint: Member must have length less than or equal to 2048` template. Trace: iam-simulate-principal-policy-source-arn-length-edge#task#2.
Cause 2 of 4 — SimulatePrincipalPolicy, unparseable PolicySourceArn: expected 400/`InvalidInput`/`Invalid ARN provided in the request: <arn>`, got 404/`NoSuchEntity`. Trace: iam-simulate-principal-policy-source-arn-length-edge#task#3.
Cause 3 of 4 — GetContextKeysForPrincipalPolicy, over-length PolicySourceArn: same message-template divergence as cause 1. Trace: iam-get-context-keys-for-principal-policy-source-arn-length-edge#task#1.
Cause 4 of 4 — GetContextKeysForPrincipalPolicy, unparseable PolicySourceArn: expected 400/`InvalidInput`/`Invalid ARN provided in the request: <arn>`, got 404/`NoSuchEntity`. Trace: iam-get-context-keys-for-principal-policy-source-arn-length-edge#task#2.

## Evidence
Replay output (verdict mismatch):
- iam-simulate-principal-policy-source-arn-length-edge#task#2 and iam-get-context-keys-for-principal-policy-source-arn-length-edge#task#1: status 400 both sides, $.ErrorResponse.Error.Message value_mismatch against the expected "1 validation error detected: Value '<arn>' at 'policySourceArn' failed to satisfy constraint: Member must have length less than or equal to 2048" template.
- iam-simulate-principal-policy-source-arn-length-edge#task#3 and iam-get-context-keys-for-principal-policy-source-arn-length-edge#task#2: expected_status 400 -> actual_status 404; Error.Code expected 'InvalidInput' got 'NoSuchEntity'; Error.Message expected 'Invalid ARN provided in the request: <arn>' got 'NoSuchEntity'-style not-found text.
Smithy: InvalidInputException errorKind client, httpError 400, awsQueryError {code: InvalidInput}; CallerArn/ResourceOwner/PolicySourceArn length ceiling 2048.

## Steps to Reproduce
1. Replay the wire corpus (replay_wire_corpus).
2. Fixture iam-simulate-principal-policy-source-arn-length-edge step task#2: SimulatePrincipalPolicy with a PolicySourceArn one character past 2048; compare Error.Message with AWS's '1 validation error detected: ... at 'policySourceArn' ...' template.
3. Same fixture step task#3: a PolicySourceArn AWS cannot parse; observe 404 NoSuchEntity instead of 400 InvalidInput 'Invalid ARN provided in the request: <arn>'.
4. Repeat both steps for GetContextKeysForPrincipalPolicy using fixture iam-get-context-keys-for-principal-policy-source-arn-length-edge steps task#1 and task#2.
