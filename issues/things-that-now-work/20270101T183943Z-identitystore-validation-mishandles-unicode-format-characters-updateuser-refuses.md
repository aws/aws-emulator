Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: identitystore.create-user-nickname-outside-character-classes-rejected identitystore.list-groups-filter-value-pattern-whitespace
Issue-Shape-Id: com.amazonaws.identitystore#AWSIdentityStore
Issue-Key: identitystore|UpdateUser|ValidationException
Issue-Key: identitystore.list-groups-filter-value-pattern-whitespace|run#22|AssertionError|assert (code, msg) == ("ValidationException", second), (
Issue-Finder-Service: com.amazonaws.identitystore#AWSIdentityStore
Issue-Trace-Services: com.amazonaws.identitystore#AWSIdentityStore
Issue-Commit: 3fc24d99f34ebd7b5de52a707c9ec8e165bbbcaa

# identitystore validation mishandles Unicode format characters: UpdateUser refuses a nickName holding U+200D, and the ListGroups filter-value re-check reports a member-qualified path

> _Note: this issue was identified against the code base at commit `3fc24d99f34ebd7b5de52a707c9ec8e165bbbcaa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateUser

## Description
Two net-new root causes in the identitystore emulator, both in how it applies the Unicode character-class pattern that guards user/filter string values. Neither is covered by an open issue: 20261231T115629Z-identitystore-refusals-carry-the-wrong-error-type-status.md covers the revision, attribute-path and attribute-value LENGTH checks on DeleteGroup/GetGroupId/ListGroups, not the character-class pattern or its message path, and 20261231T115629Z-identitystore-accepts-requests-aws-refuses-arn-partition-extension.md covers ARN partition / extension name / store existence.

Cause 1 of 2 — UpdateUser refuses a nickName value holding a Unicode format character (U+200D ZERO WIDTH JOINER) that AWS stores verbatim.
AWS: UpdateUser carries its new values as AttributeOperation.AttributeValue, which the model declares as a `document` with no @pattern and no @length at all (Smithy: UpdateUserRequest.Operations -> AttributeOperations @length 1..100; AttributeOperation.AttributePath @length 1..255 @pattern "^(?:\\p{L}+:\\p{L}+:\\p{L}+(?:\\.\\p{L}+){0,3}|\\p{L}+(?:\\.\\p{L}+){0,2})$"; AttributeOperation.AttributeValue -> AttributeValue, a document type, unconstrained). Recorded behavior: UpdateUser(Operations=[{AttributePath:"nickName", AttributeValue:"Jane<U+200D>Doe"}]) succeeds and the following DescribeUser reads NickName back as the exact string that was sent. Even the boundary character-class check AWS does apply to SensitiveStringType values (CreateUser.NickName) admits format characters: the refusal AWS serves for a genuinely out-of-class character names the pattern `[\p{L}\p{M}\p{S}\p{N}\p{P}\p{Cf}\t\n\r <U+00A0><U+3000>]+`, i.e. with \p{Cf} present — and the emulator reproduces that message correctly on CreateUser in this same check (the U+2003 refusal asserted earlier in the check passed).
Emulator: the UpdateUser path applies a DIFFERENT, \p{Cf}-less pattern and refuses the call with HTTP 400, code ValidationException, message `1 validation error detected: Value at 'nickName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r <U+00A0><U+3000>]+` — the allowed set has lost the \p{Cf} (format character) class that the emulator's own CreateUser message still lists. The check fails as an uncaught ValidationException from UpdateUser.
Why: any caller updating a user attribute to a value that contains a zero-width joiner, a zero-width non-joiner, a soft hyphen or any other Cf character — ordinary in emoji sequences, Indic and Arabic text, and in names pasted from rich-text sources — gets a hard 400 where AWS accepts the write. The two code paths also disagree with each other, so the same value is accepted by CreateUser and refused by UpdateUser on the same user.
Fix: the UpdateUser handler's attribute validation — AttributeOperation.AttributeValue is an unconstrained document and must not be run through the SensitiveStringType character-class check at all; where that character class is applied (CreateUser and the shared validator), it must include \p{Cf}, matching the class AWS names in its own refusal.
Traces: identitystore.create-user-nickname-outside-character-classes-rejected.

Cause 2 of 2 — the second-stage ListGroups filter-value refusal names the offending member with a '.member.' segment AWS does not use.
AWS: a ListGroups Filter whose AttributeValue ends in a Unicode format character (U+200B ZERO WIDTH SPACE) passes the boundary validator — whose pattern includes \p{Cf} — and is then refused by a SECOND, service-side check with HTTP 400, code ValidationException, message `1 validation error detected: Value at 'filters.1.attributeValue' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r <U+00A0><U+3000>]+` — the model's own pattern, WITHOUT \p{Cf} (Smithy: Filter.AttributeValue -> SensitiveStringType, @length 1..1024, @pattern "^[\\p{L}\\p{M}\\p{S}\\p{N}\\p{P}\\t\\n\\r  \u3000]+$"). Fixed text of the message: "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: " and the pattern literal; the variable part is the member path, built from the request as `filters.<1-based index>.attributeValue` — note that this second-stage path has NO '.member.' segment, unlike the boundary validator's path for the same member (`filters.1.member.attributeValue`, which the emulator gets right for a vertical tab and which that earlier assertion in the same check confirmed).
Emulator: refuses with the right status and code but reports the boundary path for the second-stage check: `Value at 'filters.1.member.attributeValue' failed to satisfy constraint: ...` — i.e. it only has one validation stage and labels every filter-value refusal with the list-member path, so the Cf case is reported as if it had been caught at the boundary.
Why: the message is a requirement. A client (or a CloudFormation/SDK layer) that parses the member path out of a ValidationException to point at the offending input field is handed a path that does not correspond to AWS's, and a test or log assertion on the refusal text never matches.
Fix: the ListGroups handler's filter validation — keep the boundary pattern (with \p{Cf}) and its 'filters.N.member.attributeValue' path, and add the service-side re-check against the modelled pattern (without \p{Cf}) that reports 'filters.N.attributeValue'.
Traces: identitystore.list-groups-filter-value-pattern-whitespace.

## Evidence
Replay of simparity-behavioral-aws-v1 against the booted emulator; identitystore 106/113 passed, the rest owned by already-filed issues.

Cause 1 — [error] identitystore.create-user-nickname-outside-character-classes-rejected:
  botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the UpdateUser operation: 1 validation error detected: Value at 'nickName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r <U+00A0><U+3000>]+
  The check had already passed its CreateUser assertions: the U+2003 (EM SPACE) refusal matched, including the \p{Cf} that AWS lists in the allowed class, and the U+3000 value was created and read back. It then fails outright when UpdateUser(nickName = "Jane<U+200D>Doe") is refused; AWS applies the update and DescribeUser returns the value unchanged.

Cause 2 — [mismatch] identitystore.list-groups-filter-value-pattern-whitespace:
  AssertionError: a filter value ending in a zero-width space gave 'ValidationException' "1 validation error detected: Value at 'filters.1.member.attributeValue' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r <U+00A0><U+3000>]+", expected ValidationException "1 validation error detected: Value at 'filters.1.attributeValue' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r <U+00A0><U+3000>]+"
  Status (400), code (ValidationException) and pattern text all agree; the sole divergence is the member path — '.member.' must not appear in the second-stage refusal. The earlier assertion in the same check (a vertical tab, U+000B, in the filter value) passed with 'filters.1.member.attributeValue' and the \p{Cf}-bearing pattern, so the boundary stage is already right.

Model reference (services/service-com-amazonaws-identitystore-awsidentitystore/smithy-model/com-amazonaws-identitystore-awsidentitystore.json): SensitiveStringType @length 1..1024 @pattern "^[\\p{L}\\p{M}\\p{S}\\p{N}\\p{P}\\t\\n\\r  \u3000]+$"; CreateUserRequest.NickName -> SensitiveStringType; Filter.AttributeValue -> SensitiveStringType @required; AttributeOperation.AttributeValue -> AttributeValue (document, unconstrained); UpdateUser and ListGroups both declare ValidationException @httpError(400).

The user names, group display names and instance ids in the checks are per-run generated values filling the templates above, not requirements.

## Steps to Reproduce
1. Create an Identity Center instance (sso-admin CreateInstance) and wait for ACTIVE; take its IdentityStoreId as <store>.
2. Cause 1: identitystore CreateUser(IdentityStoreId=<store>, UserName=<name>, DisplayName="Jane Doe", Name={GivenName:"Jane",FamilyName:"Doe"}, NickName="Jane\u3000Doe") -> succeeds. Then UpdateUser(IdentityStoreId=<store>, UserId=<id>, Operations=[{AttributePath:"nickName", AttributeValue:"Jane\u200dDoe"}]).
   Observed: HTTP 400 ValidationException "1 validation error detected: Value at 'nickName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r \u00a0\u3000]+".
   Expected: the update is applied; DescribeUser(IdentityStoreId=<store>, UserId=<id>) returns NickName == "Jane\u200dDoe".
3. Cause 2: identitystore CreateGroup(IdentityStoreId=<store>, DisplayName=<label>) where <label> contains a tab and an ideographic space, then ListGroups(IdentityStoreId=<store>, Filters=[{AttributePath:"DisplayName", AttributeValue:<label> + "\u200b"}]).
   Observed: HTTP 400 ValidationException "... Value at 'filters.1.member.attributeValue' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r \u00a0\u3000]+".
   Expected: HTTP 400 ValidationException "... Value at 'filters.1.attributeValue' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r \u00a0\u3000]+" (no '.member.' segment).
   Control, already correct: the same call with <label> + "\u000b" must answer 'filters.1.member.attributeValue' and a pattern that includes \p{Cf}.
