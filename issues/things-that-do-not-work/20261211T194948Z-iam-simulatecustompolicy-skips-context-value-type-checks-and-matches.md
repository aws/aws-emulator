Issue-Source: trace-sweep-divergence
Issue-Trace: iam-simulate-custom-policy-context-value-type-checks
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-simulate-custom-policy-context-value-type-checks iam-simulate-custom-policy-resource-policy-length-bound
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|SimulateCustomPolicy|4xx->2xx|$.ErrorResponse
Issue-Key: iam|SimulateCustomPolicy|4xx->2xx|status
Issue-Key: iam|SimulateCustomPolicy|2xx->2xx|$.SimulateCustomPolicyResponse.SimulateCustomPolicyResult.EvaluationResults.member.EvalDecision
Issue-Key: iam|SimulateCustomPolicy|2xx->2xx|$.SimulateCustomPolicyResponse.SimulateCustomPolicyResult.EvaluationResults.member.MatchedStatements
Issue-Key: iam|SimulateCustomPolicy|2xx->2xx|$.SimulateCustomPolicyResponse.SimulateCustomPolicyResult.EvaluationResults.member.ResourceSpecificResults.member.EvalResourceDecision
Issue-Key: iam|SimulateCustomPolicy|2xx->2xx|$.SimulateCustomPolicyResponse.SimulateCustomPolicyResult.EvaluationResults.member.ResourceSpecificResults.member.MatchedStatements
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: b9413dd922e4cbeb7bc4869737d196360d2fdeae

# SimulateCustomPolicy skips context-value type checks and matches no statements

> _Note: this issue was identified against the code base at commit `b9413dd922e4cbeb7bc4869737d196360d2fdeae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SimulateCustomPolicy

## Description
3 causes in the custom-policy simulator: one missing input validation and two wrong evaluation outcomes.

Cause 1 of 3 — a ContextEntry value that does not parse as its declared ContextKeyType is accepted.
AWS: Smithy SimulateCustomPolicy takes ContextEntries -> ContextEntryListType, whose ContextEntry carries ContextKeyName, ContextKeyValues and ContextKeyType (ContextKeyTypeEnum); InvalidInputException is modelled at httpError 400 with awsQueryError code `InvalidInput`. AWS type-checks each value against the declared type and refuses a mismatch with HTTP 400, Error.Type `Sender`, Error.Code `InvalidInput`, Error.Message `Invalid context value for key <contextKeyName>: expected <TypeName> format.` — fixed text around two variable parts taken from the request: the context key name and the declared type name (the recorded instance is key `aws:CurrentTime` with type DateTime).
Emulator: answers HTTP 200 with a normal simulation result; no ErrorResponse for any of the four recorded type-mismatch steps.
Why: a caller gets a simulation verdict computed from a value AWS would not even accept, so the verdict is unfounded while looking authoritative.
Fix: ContextEntries type validation in the SimulateCustomPolicy handler's input validation, before evaluation.
Trace: iam-simulate-custom-policy-context-value-type-checks#task#2 (cluster also covers task#4, task#6 and task#8 of the same fixture).

Cause 2 of 3 — an identity-policy statement that AWS matches is not matched.
AWS: EvaluationResults.member.EvalDecision `allowed`, with MatchedStatements naming the matching statement: SourcePolicyId `PolicyInputList.1`, SourcePolicyType `IAM Policy`, and StartPosition/EndPosition Line/Column locating the statement inside the submitted document.
Emulator: EvalDecision `implicitDeny` and an empty MatchedStatements list.
Why: the simulator is the API clients use to prove an action is permitted; reporting implicitDeny for a policy that allows the action inverts the answer, and the absent MatchedStatements removes the evidence a reviewer needs.
Fix: the statement-matching stage of the policy-evaluation engine behind SimulateCustomPolicy, including the position/SourcePolicyId reporting in MatchedStatements.
Trace: iam-simulate-custom-policy-context-value-type-checks#task#7.

Cause 3 of 3 — a resource policy that AWS matches is not matched, at both result levels.
AWS: EvalDecision `allowed` and ResourceSpecificResults.member.EvalResourceDecision `allowed`, each with MatchedStatements naming SourcePolicyId `ResourcePolicy`, SourcePolicyType `Resource Policy` and the statement's Start/End positions.
Emulator: `implicitDeny` at both levels with empty MatchedStatements.
Why: as cause 2, for the resource-policy half of the evaluation — a resource policy that grants access is reported as granting nothing.
Fix: resource-policy handling in the same evaluation engine, including ResourceSpecificResults.
Trace: iam-simulate-custom-policy-resource-policy-length-bound#task#3.

Two open issues already describe other simulator gaps (20261128T090000Z-iam-five-policy-evaluation-causes-still-open and 20261207T164916Z-iam-2-net-new-causes, the permissions-boundary explicitDeny/implicitDeny cause); neither carries these replay keys, so these three causes are filed here.

## Evidence
Replay output (verdict mismatch):
- iam-simulate-custom-policy-context-value-type-checks#task#2: expected_status 400 -> actual 200; $.ErrorResponse missing (expected {'Error': {'Type': 'Sender', 'Code': 'InvalidInput', 'Message': 'Invalid context value for key aws:CurrentTime: expected DateTime format.'}}, got None); affected_count 4 (task#2, task#4, task#6, task#8).
- #task#7: 200 both sides; EvaluationResults.member.EvalDecision expected 'allowed' got 'implicitDeny'; MatchedStatements expected {'member': {'SourcePolicyId': 'PolicyInputList.1', 'SourcePolicyType': 'IAM Policy', 'StartPosition': {...}, 'EndPosition': {...}}} got '' (empty).
- iam-simulate-custom-policy-resource-policy-length-bound#task#3: 200 both sides; EvalDecision and ResourceSpecificResults.member.EvalResourceDecision expected 'allowed' got 'implicitDeny'; both MatchedStatements lists expected a member with SourcePolicyId 'ResourcePolicy', SourcePolicyType 'Resource Policy', got '' (empty).
Smithy: SimulateCustomPolicy errors = InvalidInputException (client, 400, awsQueryError code InvalidInput), PolicyEvaluationException (server, 500); ContextEntry = {ContextKeyName, ContextKeyValues, ContextKeyType}.

## Steps to Reproduce
1. Replay the wire corpus (replay_wire_corpus).
2. Fixture iam-simulate-custom-policy-context-value-type-checks step task#2: SimulateCustomPolicy with a ContextEntry whose value does not parse as its declared ContextKeyType; observe HTTP 200 instead of 400 InvalidInput 'Invalid context value for key <key>: expected <Type> format.'.
3. Step task#7 of the same fixture: simulate an action a submitted identity policy allows; observe EvalDecision implicitDeny with empty MatchedStatements instead of allowed with SourcePolicyId 'PolicyInputList.1'.
4. Fixture iam-simulate-custom-policy-resource-policy-length-bound step task#3: simulate with a granting ResourcePolicy; observe implicitDeny at both EvalDecision and EvalResourceDecision instead of allowed with SourcePolicyId 'ResourcePolicy'.
