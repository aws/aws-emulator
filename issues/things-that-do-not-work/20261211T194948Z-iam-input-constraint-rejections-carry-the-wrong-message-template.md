Issue-Source: trace-sweep-divergence
Issue-Trace: iam-list-policies-path-prefix-length-edge
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-list-policies-path-prefix-length-edge iam-list-roles-path-prefix-and-marker-length-edges iam-list-entities-for-policy-arn-and-path-prefix-length-edges iam-list-instance-profiles-for-role-name-and-marker-length-edge iam-list-policy-versions-arn-and-marker-length-edges iam-list-role-policies-name-and-marker-lengths-past-maximum-rejected iam-service-specific-credential-list-length-edges iam-delegation-requests-owner-filter-errors iam-list-policies-granting-service-access-namespace-length-boundary iam-untag-instance-profile-tag-key-length-bound
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|ListPolicies|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|ListRoles|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|ListInstanceProfilesForRole|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|ListRolePolicies|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|ListServiceSpecificCredentials|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|ListDelegationRequests|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|ListDelegationRequests|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|ListPoliciesGrantingServiceAccess|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|UntagInstanceProfile|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Related: 20261211T194948Z-iam-over-length-arn-is-not-length-validated-on.md
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: b9413dd922e4cbeb7bc4869737d196360d2fdeae

# Input-constraint rejections carry the wrong message template for pathPrefix, marker and list members

> _Note: this issue was identified against the code base at commit `b9413dd922e4cbeb7bc4869737d196360d2fdeae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPolicies

## Description
10 causes, one fault: the emulator decides for itself which layer rejects an out-of-range input, so the error code and message text do not match the layer AWS uses. Three sub-shapes, all of them a message/code requirement:

(a) Over-length pathPrefix (3 causes). AWS: Smithy ListPolicies.PathPrefix / ListRoles.PathPrefix / ListEntitiesForPolicy.PathPrefix target `policyPathType`/`pathType` with @length {min 1, max 512} and a pattern. A value past 512 is caught by the query-protocol constraint validator, HTTP 400 Error.Code `ValidationError`, message template `N validation error detected: Value at '<memberName>' failed to satisfy constraint: Member must have length less than or equal to <limit>` — fixed text with the count, member name and limit as its variable parts. Emulator: emits its own semantic text, `The specified value for pathPrefix is invalid. It must begin with the / character and contain only alphanumeric characters and/or / characters.`, i.e. it reports a pattern failure where AWS reports a length failure.

(b) Over-length pagination marker (5 causes). AWS: markerType is @length {min 1, max 320}, but the recorded refusal for a marker past that bound is the pagination layer's own fixed text `Invalid Marker.` (ListInstanceProfilesForRole, ListPolicyVersions, ListRolePolicies, ListServiceSpecificCredentials), and for ListDelegationRequests Error.Code `ValidationError` with Error.Message `Invalid pagination marker` — both fixed texts with no variable part. Emulator: emits the constraint-validator template `1 validation error detected: Value at 'marker' failed to satisfy constraint: Member must have length less than or equal to 320` instead, and for ListDelegationRequests also uses Error.Code `InvalidInput` with `Invalid Marker.` where AWS uses `ValidationError` with `Invalid pagination marker`.

(c) Over-length member of a list input (2 causes). AWS: for a constrained list member, the template names the aggregate member and enumerates the member's whole constraint set, e.g. `1 validation error detected: Value at 'serviceNamespaces' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 64, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\w-]*, Member must not be null]` and the tagKeys equivalent (pattern `[\p{L}\p{Z}\p{N}_.:/=+\-@]+`, max 128). Emulator: names an indexed element and only the violated clause — `Value at 'serviceNamespaces.2.member' ...` / `Value at 'tagKeys.1.member' ...`.

Why: these messages are contract surface. SDK/CLI users and test suites assert on the code and the text; a message that names a pattern failure where AWS names a length failure, or an indexed element where AWS names the aggregate, misdirects every consumer of the error, and in sub-shape (b) the error code itself differs, which changes retry classification.
Fix: the per-operation input validation and the shared query-protocol validation serializer — route length violations of pathPrefix and of constrained list members through the constraint template (aggregate member name, full constraint set), and route marker violations to the pagination layer's fixed refusal instead of the constraint validator.

Cause 1 of 10 — ListPolicies pathPrefix, sub-shape (a). Trace: iam-list-policies-path-prefix-length-edge#task#2.
Cause 2 of 10 — ListRoles pathPrefix, sub-shape (a). Trace: iam-list-roles-path-prefix-and-marker-length-edges#task#3.
Cause 3 of 10 — ListEntitiesForPolicy pathPrefix, sub-shape (a). Trace: iam-list-entities-for-policy-arn-and-path-prefix-length-edges#task#4.
Cause 4 of 10 — ListInstanceProfilesForRole marker, sub-shape (b). Trace: iam-list-instance-profiles-for-role-name-and-marker-length-edge#task#6.
Cause 5 of 10 — ListPolicyVersions marker, sub-shape (b). Trace: iam-list-policy-versions-arn-and-marker-length-edges#task#5.
Cause 6 of 10 — ListRolePolicies marker, sub-shape (b). Trace: iam-list-role-policies-name-and-marker-lengths-past-maximum-rejected#task#4.
Cause 7 of 10 — ListServiceSpecificCredentials marker, sub-shape (b). Trace: iam-service-specific-credential-list-length-edges#task#4.
Cause 8 of 10 — ListDelegationRequests marker, sub-shape (b) plus a code divergence (expected ValidationError/'Invalid pagination marker', got InvalidInput/'Invalid Marker.'). Trace: iam-delegation-requests-owner-filter-errors#task#6.
Cause 9 of 10 — ListPoliciesGrantingServiceAccess serviceNamespaces, sub-shape (c). Trace: iam-list-policies-granting-service-access-namespace-length-boundary#task#3.
Cause 10 of 10 — UntagInstanceProfile tagKeys, sub-shape (c). Trace: iam-untag-instance-profile-tag-key-length-bound#task#2.

## Evidence
Replay output, status 400 on both sides in every cause; only Error.Message (and Error.Code in cause 8) diverge:
(a) expected "1 validation error detected: Value at 'pathPrefix' failed to satisfy constraint: Member must have length less than or equal to 512", got 'The specified value for pathPrefix is invalid. It must begin with the / character and contain only alphanumeric characters and/or / characters.'
(b) expected 'Invalid Marker.', got "1 validation error detected: Value at 'marker' failed to satisfy constraint: Member must have length less than or equal to 320"; cause 8 expected Code 'ValidationError' / Message 'Invalid pagination marker', got Code 'InvalidInput' / Message 'Invalid Marker.'
(c) expected "1 validation error detected: Value at 'serviceNamespaces' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 64, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\w-]*, Member must not be null]", got "... Value at 'serviceNamespaces.2.member' failed to satisfy constraint: Member must have length less than or equal to 64"; the tagKeys cause is the same shape with pattern [\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]+ and max 128.
Smithy: ListPolicies.PathPrefix -> policyPathType @length{1,512} @pattern; ListPolicies.Marker -> markerType @length{1,320} @pattern '^[\\u0020-\\u00FF]+$'; UntagMFADevice/UntagPolicy TagKeys -> tagKeyListType @length{0,50}.

## Steps to Reproduce
1. Replay the wire corpus (replay_wire_corpus).
2. Cause 1: fixture iam-list-policies-path-prefix-length-edge step task#2 — ListPolicies with a 513-character PathPrefix; compare Error.Message with the '1 validation error detected: Value at 'pathPrefix' ...' template.
3. Cause 4: fixture iam-list-instance-profiles-for-role-name-and-marker-length-edge step task#6 — a marker past 320 characters; expect the fixed text 'Invalid Marker.'.
4. Cause 9: fixture iam-list-policies-granting-service-access-namespace-length-boundary step task#3 — an over-long ServiceNamespaces member; expect the aggregate member name and the full constraint list.
5. Repeat with every fixture#step under Traces.
