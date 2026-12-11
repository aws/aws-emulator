Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanrooms.update-collaboration-whitespace-name-rejected cleanrooms.id-namespace-association-to-missing-namespace-rejected
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms.update-collaboration-whitespace-name-rejected|run#10|AssertionError|assert code == "ValidationException", f"a whitespace-only name was refused with {code!r}"
Issue-Key: cleanrooms.id-namespace-association-to-missing-namespace-rejected|run#37|AssertionError|assert refused["Error"]["Code"] == "ResourceNotFoundException", (
Issue-Commit: 24a4d662d4924748a117391123b6fdcac5eeb66f

# cleanrooms: UpdateCollaboration answers 501 NotImplemented (no name-pattern refusal, no rename), and CreateIdNamespaceAssociation never validates the referenced Entity Resolution namespace

> _Note: this issue was identified against the code base at commit `24a4d662d4924748a117391123b6fdcac5eeb66f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateCollaboration

## Description
Two root causes in the cleanrooms control plane, both reached through operations that answer HTTP 501 `NotImplemented` instead of AWS behaviour. Each cause below must be closed before submitting.

Cause 1 of 2: UpdateCollaboration is not implemented, so it neither refuses an invalid `name` with ValidationException nor stores a valid rename.
AWS: UpdateCollaboration updates collaboration metadata and returns the updated `collaboration` (HTTP 200). Smithy (services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/smithy-model/com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda.json): UpdateCollaborationInput.name -> CollaborationName, @length 1..100, @pattern ^(?!\s*$)[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDBFF-\uDC00\uDFFF\t]*$; UpdateCollaborationInput.description -> CollaborationDescription, @length 0..255; modeled errors AccessDeniedException (403), InternalServerException (500), ThrottlingException (429), ValidationException (400). A whitespace-only name therefore fails the member's own pattern and AWS refuses it with ValidationException (HTTP 400) whose message is the service's constraint-violation template: fixed text `The following request parameter is invalid: Value '` + the rejected value, exactly as sent + `' at '` + the member name (`name`) + `' failed to satisfy constraint: Member must satisfy regular expression pattern: ` + the member's pattern as the service quotes it (unanchored: `(?!\s*$)[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDBFF-\uDC00\uDFFF\t]*`) + `.` — the value, member name and pattern are the variable parts, the rest is fixed. The refusal must leave the collaboration's stored name unchanged, and a subsequent valid rename must be stored, must leave an omitted `description` as it was, and must become visible in ListCollaborations.
Emulator: every UpdateCollaboration call returns error code `NotImplemented` with message `operation UpdateCollaboration is scaffolded but not implemented in this emulator` (HTTP 501). The replayed check asserted the error code and read 'NotImplemented'. Note also that the whitespace-only name reached the handler at all, so the modeled @pattern/@length constraints on CollaborationName are not being refused ahead of the handler either; both the pattern refusal and the update itself are missing.
Why: a client that renames a collaboration gets a 501 that no AWS SDK models for this operation, so retry/error handling cannot classify it; validation tests expecting a 400 ValidationException see a server error instead, and no collaboration metadata can ever be edited (name/description/analyticsEngine), breaking every workflow that creates a collaboration and later edits it.
Fix: the operation's handler, plus its input validation (the modeled CollaborationName pattern/length refusal) and the collaboration state it must mutate so GetCollaboration and ListCollaborations read the new name.
Traces: cleanrooms.update-collaboration-whitespace-name-rejected.

Cause 2 of 2: CreateIdNamespaceAssociation does not exist, so associating an ID namespace that does not exist is not refused with ResourceNotFoundException.
AWS: CreateIdNamespaceAssociation creates an ID namespace association from `inputReferenceConfig.inputReferenceArn`. Smithy: inputReferenceConfig (IdNamespaceAssociationInputReferenceConfig) required, name (GenericResourceName, @length 1..100) required, membershipIdentifier (UUID) required; modeled errors include ResourceNotFoundException (HTTP 404) — "Request references a resource which does not exist" — ConflictException (409), ServiceQuotaExceededException (402), ValidationException (400). When the referenced Entity Resolution ID namespace does not exist, AWS resolves it through entityresolution:GetIdNamespace and refuses with ResourceNotFoundException whose message is the fixed text `The resource ARN: ` + the inputReferenceArn from the request + ` does not exist for operation: entityresolution:GetIdNamespace.` (the ARN is the only variable part), and the collaboration is left with no associations (ListCollaborationIdNamespaceAssociations returns an empty list). Once that namespace exists, the identical call succeeds and the association is readable through GetCollaborationIdNamespaceAssociation with the same name and inputReferenceArn and is the only entry listed.
Emulator: the call returns error code `NotImplemented` with message `operation CreateIdNamespaceAssociation is scaffolded but not implemented in this emulator` (HTTP 501); the check asserted ResourceNotFoundException and read 'NotImplemented'. An open issue filed for this suite names the unimplemented `CreateIdNamespaceAssociation` handler (services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/create_id_namespace_association.rs); this cause records the behaviour that handler must have beyond existing — the cross-service existence check of the referenced ID namespace, with AWS's 404 code and message, and no partial state left behind on refusal.
Why: a client validating a mistyped or not-yet-created namespace ARN gets a 501 instead of a modeled 404, so it cannot distinguish "namespace missing" from a server fault, and the ID-namespace association path (a prerequisite for ID mapping tables) cannot be exercised at all.
Fix: the operation's handler plus its validation (resolve inputReferenceArn against the Entity Resolution ID namespaces before creating anything) and the membership/collaboration association state the listing and collaboration-scoped read serve.
Traces: cleanrooms.id-namespace-association-to-missing-namespace-rejected.

## Evidence
Cause 1 — cleanrooms.update-collaboration-whitespace-name-rejected (verdict: mismatch):
  expected: UpdateCollaboration(collaborationIdentifier=<uuid>, name="   ") -> HTTP 400, Error.Code = "ValidationException", Error.Message = "The following request parameter is invalid: Value '   ' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: (?!\\s*$)[\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDBFF-\\uDC00\\uDFFF\\t]*."; the stored name unchanged; a following UpdateCollaboration(name=<new>) -> HTTP 200 with the new name in GetCollaboration and ListCollaborations and the description preserved.
  actual:   HTTP 501, Error.Code = "NotImplemented", Error.Message = "operation UpdateCollaboration is scaffolded but not implemented in this emulator".
  assertion: check_cleanrooms_update_collaboration_whitespace_name_rejected.py line 80 — AssertionError: a whitespace-only name was refused with 'NotImplemented'.

Cause 2 — cleanrooms.id-namespace-association-to-missing-namespace-rejected (verdict: mismatch):
  expected: CreateIdNamespaceAssociation(membershipIdentifier=<uuid>, name="people-link", inputReferenceConfig={inputReferenceArn: arn:aws:entityresolution:<region>:<account>:idnamespace/<name>, manageResourcePolicies: true}) -> HTTP 404, Error.Code = "ResourceNotFoundException", Error.Message = "The resource ARN: <namespace-arn> does not exist for operation: entityresolution:GetIdNamespace."; ListCollaborationIdNamespaceAssociations then returns []; after the namespace is created the same call returns HTTP 200 and the association is the only one listed.
  actual:   HTTP 501, Error.Code = "NotImplemented", Error.Message = "operation CreateIdNamespaceAssociation is scaffolded but not implemented in this emulator".
  assertion: check_cleanrooms_id_namespace_association_to_missing_namespace_rejected.py line 211 — AssertionError: associating a namespace that does not exist answered 'NotImplemented'.

## Steps to Reproduce
Cause 1:
1. cleanrooms.CreateCollaboration(name=<unique>, description="kept across a name-only update", members=[], creatorMemberAbilities=[CAN_QUERY, CAN_RECEIVE_RESULTS], creatorDisplayName="namer", queryLogStatus=DISABLED) -> note collaboration.id.
2. cleanrooms.UpdateCollaboration(collaborationIdentifier=<id>, name="   ") -> observe HTTP 501 NotImplemented; AWS answers HTTP 400 ValidationException with the constraint message above.
3. cleanrooms.UpdateCollaboration(collaborationIdentifier=<id>, name="<name>-edited") -> observe HTTP 501; AWS returns 200 and GetCollaboration/ListCollaborations then show the new name with the description unchanged.

Cause 2:
1. Create a collaboration and a membership in it (both succeed).
2. cleanrooms.CreateIdNamespaceAssociation(membershipIdentifier=<membership id>, name="people-link", inputReferenceConfig={inputReferenceArn: arn:aws:entityresolution:<region>:<account>:idnamespace/<a name that does not exist>, manageResourcePolicies: true}) -> observe HTTP 501 NotImplemented; AWS answers HTTP 404 ResourceNotFoundException naming the ARN and entityresolution:GetIdNamespace, and ListCollaborationIdNamespaceAssociations stays empty.
3. Create that ID namespace in Entity Resolution and repeat the call -> AWS returns 200 and GetCollaborationIdNamespaceAssociation reads back name "people-link" with the same inputReferenceArn.
