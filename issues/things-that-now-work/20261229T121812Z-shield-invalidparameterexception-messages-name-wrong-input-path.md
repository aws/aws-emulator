Issue-Source: trace-sweep-divergence
Issue-Trace: shield-create-protection-group-member-arn-pattern
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: shield-create-protection-group-member-arn-pattern shield-create-protection-tag-key-length-bound shield-list-protection-groups-pattern-filter-enum
Issue-Shape-Id: com.amazonaws.shield#AWSShield_20160616
Issue-Key: shield|CreateProtectionGroup|4xx->4xx|$.fields[*].message
Issue-Key: shield|CreateProtection|4xx->4xx|$.message
Issue-Key: shield|ListProtectionGroups|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.shield#AWSShield_20160616
Issue-Trace-Services: com.amazonaws.shield#AWSShield_20160616
Issue-Commit: 05aaaa0122cf385abf4ffa6548c83633477a5e21

# Shield InvalidParameterException messages name wrong input path

> _Note: this issue was identified against the code base at commit `05aaaa0122cf385abf4ffa6548c83633477a5e21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProtectionGroup

## Description
The emulator's Shield input-validation layer rejects the same requests AWS rejects and with the same HTTP status (400) and error code (InvalidParameterException), but it composes the human-readable text wrongly: it substitutes its own prose for AWS's fixed per-field sentence, and where AWS names the exact offending input path (list index and nested member included) it only names the top-level request member. 3 causes are bundled here; all three live in the same Shield validation/serialization path.

Cause 1 of 3: CreateProtectionGroup — per-field message for an unprotected/ill-formed member resource.
  AWS: Smithy (com.amazonaws.shield) CreateProtectionGroup.Members -> ProtectionGroupMembers, member ResourceArn @length 1..2048 @pattern "^arn:aws"; modeled error InvalidParameterException (client, HTTP 400) carries `fields: ValidationExceptionFieldList`, whose ValidationExceptionField has required `name` ("The name of the parameter that failed validation") and required `message` ("The message describing why the parameter failed validation"). For a Members entry that is not an ARN of a resource this account protects, the recorded response sets fields[0].message to the fixed sentence "One or more member resources are not protected". That whole sentence is fixed text for this error class — it has no variable parts; only the sibling `name` carries the request-derived member path.
  Emulator: returns 400 with fields[0].message = "This field should name only resources that this account protects" — wording the service never emits.
  Why: clients and test suites that branch on, log, or surface the per-field message (and AWS-documented runbooks quoting it) see a string that never appears in production, so the unprotected-member case cannot be recognised from the response.
  Fix: CreateProtectionGroup's input validation / the InvalidParameterException field-message construction for ProtectionGroupMembers — emit the service's fixed sentence rather than a locally worded one.
  Traces: shield-create-protection-group-member-arn-pattern#task#2.

Cause 2 of 3: CreateProtection — tag-key length violation reports the top-level member instead of the full nested path.
  AWS: Smithy CreateProtection.Tags -> TagList @length 0..200 of Tag, whose Key targets TagKey @length 1..128. A tag key outside that bound yields 400 InvalidParameterException whose top-level `message` is "Error validating the following inputs: tags.1.member.key". Fixed text: "Error validating the following inputs: " followed by a comma-separated list of offending input paths. Variable part: each path, which is the FULL path to the failing leaf in request terms — the top-level member, the 1-based index of the failing list element, the literal `member` hop for the list element, and the structure member that failed (here tags.<index>.member.key). The index and leaf member name come from the request; the shape of the path comes from the model.
  Emulator: returns 400 with message "Error validating the following inputs: tags" — it truncates the path at the top-level member and drops the element index and the failing structure member.
  Why: the message is the only thing that tells a caller WHICH tag and which half of the key:value pair was bad; collapsed to "tags", a client validating a 200-entry tag list learns nothing and cannot repair the request, and assertions on the path fail.
  Fix: the Shield constraint-validation path that formats input paths for InvalidParameterException — build the path from the full member traversal (member -> index -> "member" -> leaf) instead of only the outermost member.
  Traces: shield-create-protection-tag-key-length-bound#task#1, shield-create-protection-tag-key-length-bound#task#2.

Cause 3 of 3: ListProtectionGroups — inclusion-filter violation reports the top-level member instead of the nested filter path.
  AWS: Smithy ListProtectionGroups.InclusionFilters -> InclusionProtectionGroupFilters, whose Patterns member targets ProtectionGroupPatternFilters @length 1..1 of the ProtectionGroupPattern enum. A value outside that enum (or a list outside 1..1) yields 400 with top-level message "Error validating the following inputs: inclusionFilters.patterns" — same fixed prefix as Cause 2, with the variable path naming the containing request member and the failing nested structure member.
  Emulator: returns 400 with message "Error validating the following inputs: inclusionFilters", naming only the outer filter structure.
  Why: InclusionProtectionGroupFilters has four independently constrained members (ProtectionGroupIds, Patterns, ResourceTypes, Aggregations); naming only "inclusionFilters" leaves a caller unable to tell which filter it got wrong.
  Fix: same formatter as Cause 2, reached from ListProtectionGroups' input validation — descend into nested structure members when composing the path list.
  Traces: shield-list-protection-groups-pattern-filter-enum#task#1.

No open issue covers these; the only other open issue in the repo (20261227T112304Z-fms-deletepolicy-wrong-behavior--r2.md) is an FMS DeletePolicy doc/behaviour mismatch and is unrelated.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200):

Cause 1 — fixture shield-create-protection-group-member-arn-pattern, step task#2, CreateProtectionGroup:
  expected status 400, actual status 400
  $.fields[0].message: value_mismatch — expected 'One or more member resources are not protected', got 'This field should name only resources that this account protects'
  (divergence_key service=shield|CreateProtectionGroup|status=400->400|keys=$.fields[0].message; affected_count 1)

Cause 2 — fixture shield-create-protection-tag-key-length-bound, steps task#1 and task#2, CreateProtection:
  expected status 400, actual status 400
  $.message: value_mismatch — expected 'Error validating the following inputs: tags.1.member.key', got 'Error validating the following inputs: tags'
  (divergence_key service=shield|CreateProtection|status=400->400|keys=$.message; affected_count 2)

Cause 3 — fixture shield-list-protection-groups-pattern-filter-enum, step task#1, ListProtectionGroups:
  expected status 400, actual status 400
  $.message: value_mismatch — expected 'Error validating the following inputs: inclusionFilters.patterns', got 'Error validating the following inputs: inclusionFilters'
  (divergence_key service=shield|ListProtectionGroups|status=400->400|keys=$.message; affected_count 1)

In every case the HTTP status and the error code match AWS; only the message text / named input path diverges. Model evidence: InvalidParameterException (client, httpError 400) with members message/reason/fields; ValidationExceptionField.name and .message both required; TagKey @length 1..128; ProtectionGroupMembers member @pattern ^arn:aws; InclusionProtectionGroupFilters.Patterns @length 1..1 of ProtectionGroupPattern enum.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture shield-create-protection-group-member-arn-pattern step task#2 — POST a CreateProtectionGroup whose Members list contains an ARN the account does not protect / that does not satisfy ^arn:aws. Observe 400 InvalidParameterException whose fields[0].message reads 'This field should name only resources that this account protects' instead of AWS's fixed 'One or more member resources are not protected'.
3. Cause 2: replay fixture shield-create-protection-tag-key-length-bound steps task#1 and task#2 — POST a CreateProtection whose Tags list has an element whose Key violates TagKey @length 1..128. Observe message 'Error validating the following inputs: tags' instead of the full offending path 'Error validating the following inputs: tags.<1-based index>.member.key'.
4. Cause 3: replay fixture shield-list-protection-groups-pattern-filter-enum step task#1 — POST a ListProtectionGroups whose InclusionFilters.Patterns violates the ProtectionGroupPattern enum / the 1..1 length bound. Observe message 'Error validating the following inputs: inclusionFilters' instead of 'Error validating the following inputs: inclusionFilters.patterns'.
5. All three must report the exact AWS status (400), error code (InvalidParameterException) and message text, with the variable path segments taken from the request.
