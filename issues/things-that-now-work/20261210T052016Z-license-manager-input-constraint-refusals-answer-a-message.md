Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-asset-group-delete-arn-grammar
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-asset-group-delete-arn-grammar license-manager-asset-ruleset-delete-arn-length license-manager-create-license-validity-begin-grammar license-manager-create-license-validity-end-length license-manager-received-licenses-of-own-license
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|DeleteLicenseAssetGroup|4xx->4xx|$.Message
Issue-Key: license-manager|DeleteLicenseAssetGroup|4xx->4xx|$.__type
Issue-Key: license-manager|DeleteLicenseAssetRuleset|4xx->4xx|$.Message
Issue-Key: license-manager|DeleteLicenseAssetRuleset|4xx->4xx|$.__type
Issue-Key: license-manager|CreateLicense|4xx->4xx|$.Message
Issue-Key: license-manager|CreateLicense|4xx->4xx|$.__type
Issue-Key: license-manager|ListReceivedLicenses|4xx->4xx|$.Message
Issue-Key: license-manager|ListReceivedLicenses|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: 11bc737b3d99e003e8a0aa7eb543e382d49c306e

# license-manager input-constraint refusals answer a message-less ValidationException instead of AWS's InvalidParameterValueException (4 causes)

> _Note: this issue was identified against the code base at commit `11bc737b3d99e003e8a0aa7eb543e382d49c306e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteLicenseAssetGroup

## Description
Four causes, all one shared fault: when an input value fails a constraint, this service's generic Smithy constraint layer refuses the request before the operation handler runs and serializes `{"__type": "ValidationException"}` with NO `Message` member at all. AWS License Manager refuses these same requests with its own modeled `InvalidParameterValueException` and a specific message. The HTTP status (400) is already right in all four; the error code and the whole message are wrong/absent. This issue bundles FOUR causes — a fixer must close all four before submitting.

Cause 1 of 4 — DeleteLicenseAssetGroup, ARN that is not a license-asset-group ARN (fixture license-manager-asset-group-delete-arn-grammar, step task#3).
AWS: Smithy: DeleteLicenseAssetGroup.LicenseAssetGroupArn targets `Arn` (@length 0..2048, ARN @pattern); the operation models both `InvalidParameterValueException` (httpError 400) and `ValidationException` (httpError 400). For an ARN whose grammar is not the license-asset-group form, the recording shows AWS picks `InvalidParameterValueException` with Message `Invalid license asset group ARN <arn>.` — fixed text `Invalid license asset group ARN ` + the request's LicenseAssetGroupArn reproduced verbatim + `.`. The sentence itself is recorded behavior only (the model states the error, not its text).
Emulator: HTTP 400, `__type` = `ValidationException`, and `Message` is absent entirely.
Why: a client that branches on the error code (`InvalidParameterValueException` vs `ValidationException`) takes the wrong branch, and a client or operator that logs/shows `Message` gets nothing, so the request cannot be diagnosed.
Fix: the pre-handler constraint layer for this operation plus DeleteLicenseAssetGroup's own ARN-grammar validation — the ARN check must be made by the handler and raised as InvalidParameterValueException carrying the sentence above, not short-circuited by the generic validator.
Traces: license-manager-asset-group-delete-arn-grammar#task#3.

Cause 2 of 4 — DeleteLicenseAssetRuleset, over-long ARN (fixture license-manager-asset-ruleset-delete-arn-length, step task#3).
AWS: Smithy: DeleteLicenseAssetRuleset.LicenseAssetRulesetArn targets `Arn` (@length 0..2048, ARN @pattern); errors include `InvalidParameterValueException` 400. The recorded refusal is `InvalidParameterValueException` with Message `Invalid license asset rule set ARN <arn>.` — fixed text `Invalid license asset rule set ARN `, then the request's LicenseAssetRulesetArn verbatim (here a partition field padded far past the ARN pattern's 62-character field bound while the whole string stays under @length 2048), then `.`. Recorded behavior for the wording.
Emulator: HTTP 400, `__type` = `ValidationException`, no `Message`.
Why: same as cause 1 — wrong error code and no message; an over-long ARN and a syntactically fine but unknown ARN become indistinguishable to the caller.
Fix: DeleteLicenseAssetRuleset's validation/error mapping (same seam as cause 1), with the rule-set wording.
Traces: license-manager-asset-ruleset-delete-arn-length#task#3.

Cause 3 of 4 — CreateLicense, Validity timestamp that does not match the ISO8601DateTime pattern (fixture license-manager-create-license-validity-begin-grammar, step task#1; the same cluster also covers license-manager-create-license-validity-end-length#task#1, i.e. the `validity.end` member).
AWS: Smithy: CreateLicense.Validity targets `DatetimeRange`, whose `Begin` (@required) and `End` target `ISO8601DateTime` with @length 0..50 and @pattern `^(-?(?:[1-9][0-9]*)?[0-9]{4})-(1[0-2]|0[1-9])-(3[0-1]|0[1-9]|[1-2][0-9])T(2[0-3]|[0-1][0-9]):([0-5][0-9]):([0-5][0-9])(\.[0-9]+)?(Z|[+-](?:2[ 0-3]|[0-1][0-9]):[0-5][0-9])+$`; CreateLicense models `InvalidParameterValueException` 400. For a value that violates that pattern (e.g. a space where the grammar requires `T`), AWS answers `InvalidParameterValueException` with the constraint-report message `1 validation error detected: Value '<offending value>' at '<lowerCamel member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: <the member's pattern>`. Fixed text: `1 validation error detected: Value '`, `' at '`, `' failed to satisfy constraint: Member must satisfy regular expression pattern: `; variable parts: the offending value from the request, the member path as the wire names it (`validity.begin`, `validity.end`), and the pattern taken from the model.
Emulator: HTTP 400, `__type` = `ValidationException`, no `Message` — so neither the offending value, nor the member, nor the pattern reaches the caller.
Why: this is the message clients and humans use to find which member of a nested structure was wrong; with no Message and the wrong code, a malformed validity range is reported as an unattributable failure.
Fix: the constraint-refusal serializer for this service — it must emit `InvalidParameterValueException` with the rendered `1 validation error detected: ...` sentence (value, lowerCamel member path, pattern), not a bare message-less ValidationException.
Traces: license-manager-create-license-validity-begin-grammar#task#1, license-manager-create-license-validity-end-length#task#1.

Cause 4 of 4 — ListReceivedLicenses, MaxResults below the modeled range (fixture license-manager-received-licenses-of-own-license, step task#8).
AWS: Smithy: ListReceivedLicenses.MaxResults targets `MaxSize100` with @range min 1 max 100; the operation models `InvalidParameterValueException` 400. For MaxResults = 0, AWS answers `InvalidParameterValueException` with Message `Invalid parameter value 0 for maxResults` — fixed text `Invalid parameter value `, then the offending value from the request, then ` for `, then the wire member name (`maxResults`), with NO trailing period.
Emulator: HTTP 400, `__type` = `ValidationException`, no `Message`.
Why: paginating clients that probe limits cannot tell a range refusal from any other validation failure, and the code they catch (`InvalidParameterValueException`) is never raised.
Fix: the range-constraint refusal path for this service's list operations (same seam as causes 1-3), rendering the `Invalid parameter value <value> for <member>` sentence under InvalidParameterValueException.
Traces: license-manager-received-licenses-of-own-license#task#8.

## Evidence
All four steps: HTTP status matches (400); the body's error code and message diverge.

Cause 1 — DeleteLicenseAssetGroup (license-manager-asset-group-delete-arn-grammar#task#3):
  expected $.__type = 'InvalidParameterValueException', $.Message = 'Invalid license asset group ARN <the request's ARN>.'
  actual   $.__type = 'ValidationException', $.Message absent (None).

Cause 2 — DeleteLicenseAssetRuleset (license-manager-asset-ruleset-delete-arn-length#task#3):
  expected $.__type = 'InvalidParameterValueException', $.Message = 'Invalid license asset rule set ARN <the request's over-long ARN>.'
  actual   $.__type = 'ValidationException', $.Message absent (None).

Cause 3 — CreateLicense (license-manager-create-license-validity-begin-grammar#task#1, also license-manager-create-license-validity-end-length#task#1):
  expected $.__type = 'InvalidParameterValueException', $.Message = "1 validation error detected: Value '2026-01-01 00:00:00Z' at 'validity.begin' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(-?(?:[1-9][0-9]*)?[0-9]{4})-(1[0-2]|0[1-9])-(3[0-1]|0[1-9]|[1-2][0-9])T(2[0-3]|[0-1][0-9]):([0-5][0-9]):([0-5][0-9])(\.[0-9]+)?(Z|[+-](?:2[ 0-3]|[0-1][0-9]):[0-5][0-9])+$" (the quoted value and the member path are the request's; the pattern is the model's)
  actual   $.__type = 'ValidationException', $.Message absent (None).

Cause 4 — ListReceivedLicenses (license-manager-received-licenses-of-own-license#task#8):
  expected $.__type = 'InvalidParameterValueException', $.Message = 'Invalid parameter value 0 for maxResults'
  actual   $.__type = 'ValidationException', $.Message absent (None).

## Steps to Reproduce
1. Boot the emulator and point a license-manager client at it.
2. Cause 1: call DeleteLicenseAssetGroup with LicenseAssetGroupArn set to an ARN that is not a license-asset-group ARN (e.g. 'arn:aws:license-manager:us-west-2:000000000000:license-asset-group:<malformed id>'). Observe 400 with __type ValidationException and no Message; AWS returns InvalidParameterValueException with 'Invalid license asset group ARN <arn>.'.
3. Cause 2: call DeleteLicenseAssetRuleset with an ARN whose partition field is padded well past the ARN pattern's field bound (total length still < 2048). Same message-less ValidationException; AWS returns InvalidParameterValueException with 'Invalid license asset rule set ARN <arn>.'.
4. Cause 3: call CreateLicense with every required member and Validity={'Begin': '2026-01-01 00:00:00Z', 'End': '2099-12-31T00:00:00Z'} (a space instead of 'T'). Same message-less ValidationException; AWS returns InvalidParameterValueException with the '1 validation error detected: ... at 'validity.begin' ... regular expression pattern: ...' sentence. Repeat with the bad value on Validity.End to hit the 'validity.end' path.
5. Cause 4: call ListReceivedLicenses with MaxResults=0. Same message-less ValidationException; AWS returns InvalidParameterValueException with 'Invalid parameter value 0 for maxResults'.
6. Re-replay fixtures license-manager-asset-group-delete-arn-grammar (task#3), license-manager-asset-ruleset-delete-arn-length (task#3), license-manager-create-license-validity-begin-grammar (task#1), license-manager-create-license-validity-end-length (task#1) and license-manager-received-licenses-of-own-license (task#8) to confirm.
