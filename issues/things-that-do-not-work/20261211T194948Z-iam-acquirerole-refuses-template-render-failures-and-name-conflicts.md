Issue-Source: trace-sweep-divergence
Issue-Trace: iam-acquire-role-replacement-value-invalid-input
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-acquire-role-replacement-value-invalid-input iam-acquire-role-template-arn-and-replacement-count-edges iam-acquire-role-name-held-by-plain-role-conflict
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|AcquireRole|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|AcquireRole|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|AcquireRole|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: b9413dd922e4cbeb7bc4869737d196360d2fdeae

# AcquireRole refuses template render failures and name conflicts as NoSuchEntity

> _Note: this issue was identified against the code base at commit `b9413dd922e4cbeb7bc4869737d196360d2fdeae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcquireRole

## Description
2 causes: AcquireRole collapses two distinct modelled refusals into a single not-found answer, because the role-template lookup fails before either rule is ever evaluated.

Cause 1 of 2 — a template whose ReplacementValues do not satisfy the template's parameters.
AWS: Smithy AcquireRole models InvalidInputException (errorKind client, httpError 400, awsQueryError code `InvalidInput`) and takes TemplateArn (arnType, @length 20-2048) with ReplacementValues (map, @length 0-30). When a required parameter has no replacement value the render fails with HTTP 400, Error.Type `Sender`, Error.Code `InvalidInput`, Error.Message `Failed to render template: Parameter '<parameterName>' not found.` — fixed text with the unresolved parameter name from the template as its only variable part (the recorded instance names `accountId`).
Emulator: answers HTTP 404 with Error.Code `NoSuchEntity` and `Role template not found: <templateArn>:<minorVersion>` — the published template ARN is not resolvable at all, so the replacement-value rule is never reached.
Why: the caller is told the template does not exist when the template does exist and the request is simply under-parameterised; a client cannot correct the request from a 404.
Fix: the role-template registry the AcquireRole handler reads, plus the handler's render/validation stage (resolve the template, then validate ReplacementValues, then emit InvalidInput).
Trace: iam-acquire-role-replacement-value-invalid-input#task#1 (cluster also covers task#3, task#5, task#7, task#9, task#10, task#11 of that fixture and iam-acquire-role-template-arn-and-replacement-count-edges#task#2).

Cause 2 of 2 — the template's role name is already held by a role not created from a template.
AWS: Smithy AcquireRole models NameConflictException (errorKind client, httpError 409, awsQueryError code `NameConflict`). The refusal is HTTP 409, Error.Code `NameConflict`, Error.Message `A role with this name already exists in the account but was not created from this template. Choose a different role name, or remove the existing role if it is no longer needed.` — fixed text, no variable part.
Emulator: HTTP 404 `NoSuchEntity` / `Role template not found: <templateArn>:<minorVersion>` again.
Why: the conflict is actionable (delete or rename the existing role); a 404 on the template hides a genuine account-state conflict and makes the modelled NameConflict error unreachable.
Fix: as cause 1 — once the template resolves, the pre-create name check in the AcquireRole handler must raise NameConflict.
Trace: iam-acquire-role-name-held-by-plain-role-conflict#task#2.

The open issue 20261210T054735Z-iam-acquirerole-refuses-every-aws-managed-role-template describes the empty role-template catalog; it does not carry these two replay keys, and these two causes are the specific refusals (InvalidInput render failure, NameConflict) that must answer correctly once the catalog resolves, so they are filed here and must be re-replayed against these fixtures.

## Evidence
Replay output (verdict mismatch):
- iam-acquire-role-replacement-value-invalid-input#task#1: expected_status 400 -> actual 404; Error.Code expected 'InvalidInput' got 'NoSuchEntity'; Error.Message expected "Failed to render template: Parameter 'accountId' not found." got 'Role template not found: arn:aws:iam::aws:role-template/<service>/<TemplateName>:<minorVersion>'; affected_count 8.
- iam-acquire-role-name-held-by-plain-role-conflict#task#2: expected_status 409 -> actual 404; Error.Code expected 'NameConflict' got 'NoSuchEntity'; Error.Message expected 'A role with this name already exists in the account but was not created from this template. Choose a different role name, or remove the existing role if it is no longer needed.' got the same 'Role template not found: ...' text.
Smithy: AcquireRole errors include InvalidInputException (400, awsQueryError code InvalidInput), NameConflictException (409, awsQueryError code NameConflict), NoSuchEntityException (404), RoleTemplateDisabledException (400).

## Steps to Reproduce
1. Replay the wire corpus (replay_wire_corpus).
2. Fixture iam-acquire-role-replacement-value-invalid-input step task#1: AcquireRole on a published AWS role template, omitting a required replacement value; observe 404 NoSuchEntity 'Role template not found: ...' instead of 400 InvalidInput "Failed to render template: Parameter '<name>' not found.".
3. Fixture iam-acquire-role-name-held-by-plain-role-conflict step task#2: create a plain role holding the template's role name, then AcquireRole that template; observe 404 NoSuchEntity instead of 409 NameConflict with the fixed conflict message.
