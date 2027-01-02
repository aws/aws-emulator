Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iotdeviceadvisor.list-suite-runs-malformed-version-filter-rejected
Issue-Shape-Id: com.amazonaws.iotdeviceadvisor#IotSenateService
Issue-Key: iotdeviceadvisor.list-suite-runs-malformed-version-filter-rejected|run#12|AssertionError|assert message == expected_message, f"expected message {expected_message!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.iotdeviceadvisor#IotSenateService
Issue-Trace-Services: com.amazonaws.iotdeviceadvisor#IotSenateService
Issue-Commit: d619061b9478bcf716a22730032cc78fe1a1bd46

# iotdeviceadvisor ListSuiteRuns rejects a malformed nextToken with the wrong ValidationException message ('Invalid Request: encryptedString is not a valid Base64 encoded string' instead of 'Invalid nextToken')

> _Note: this issue was identified against the code base at commit `d619061b9478bcf716a22730032cc78fe1a1bd46`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSuiteRuns

## Description
Cause 1 of 1: ListSuiteRuns refuses an unparseable pagination token with the right error code but the wrong error message, leaking an internal codec diagnostic instead of the message AWS words for this error class. Failing check id: iotdeviceadvisor.list-suite-runs-malformed-version-filter-rejected.

AWS: Smithy (services/service-com-amazonaws-iotdeviceadvisor-iotsenateservice) models ListSuiteRuns with input member nextToken -> Token (@length min 0, max 2000, bound as httpQuery 'nextToken') and errors ValidationException (client, httpError 400) and InternalServerException (server, 500). The model does not carry the message text, so the message is recorded behavior only: Device Advisor answers a nextToken it cannot decode with HTTP 400, error code 'ValidationException', and the message 'Invalid nextToken'. That message is entirely fixed text — it interpolates nothing from the request, so it does not vary with the token value, the suiteDefinitionId, or the account/region. The same call's other behaviors AWS exhibits and the check also asserts (the rejected call leaves the suite definition untouched; ListSuiteRuns without a token returns an empty suiteRunsList for a fresh suite; a well-formed but unmatched suiteDefinitionVersion filter is accepted and simply yields no runs) were NOT the failure point here.

Emulator: the emulator does return code 'ValidationException' (the check's code assertion passed), but the accompanying message is 'Invalid Request: encryptedString is not a valid Base64 encoded string'. That is a message from the emulator's opaque-token/base64 decoding layer, naming an internal parameter ('encryptedString') that appears nowhere in the Device Advisor API surface, rather than naming the request member that was bad. It is not a per-run value difference: the text is wrong text, not a differing id or timestamp.

Why: a client that branches on, logs, or surface-matches the error message for an expired/garbled pagination cursor — which is the normal way to distinguish 'restart the pagination loop' from 'the request was structurally wrong' — sees a message that matches nothing AWS emits. Test suites and retry wrappers asserting on 'Invalid nextToken' fail against the emulator, and operators reading the emulator's message are pointed at a nonexistent 'encryptedString' parameter, so the message actively misdirects diagnosis. It also leaks the emulator's internal token encoding as part of the public contract.

Fix: belongs in the ListSuiteRuns handler's nextToken validation in the iotdeviceadvisor service crate — the pagination-token decode should not propagate its codec-level error text to the wire. The handler should catch an undecodable token and raise ValidationException with the fixed message 'Invalid nextToken', keeping HTTP 400 and the existing code. If the token decode is shared across iotdeviceadvisor's paginated operations, the mapping from decode failure to the service-worded ValidationException belongs at the handler/validation boundary, not in the shared codec.

Traces: iotdeviceadvisor.list-suite-runs-malformed-version-filter-rejected. Related but distinct open issues for this service (NOT covering this cause): 20261231T121246Z-iotdeviceadvisor-2-net-new-causes-a-stored-rootgroup.md and 20261126T104537Z-iotdeviceadvisor-2-net-new-causes-getendpoint-now-answers.md.

## Evidence
Check: iotdeviceadvisor.list-suite-runs-malformed-version-filter-rejected
Request: ListSuiteRuns(suiteDefinitionId=<id of a freshly created suite>, nextToken='sim2real-behav-not-a-real-pagination-token')

Expected (AWS): HTTP 400, Error.Code = 'ValidationException', Error.Message = 'Invalid nextToken' (message is fixed text, no variable parts).

Actual (emulator): Error.Code = 'ValidationException' (correct), Error.Message = 'Invalid Request: encryptedString is not a valid Base64 encoded string'.

Assertion: AssertionError: expected message 'Invalid nextToken', got 'Invalid Request: encryptedString is not a valid Base64 encoded string'
  at check_iotdeviceadvisor_list_suite_runs_malformed_version_filter_rejected.py line 39:
  assert message == expected_message, f"expected message {expected_message!r}, got {message!r}"

Model citation: Smithy ListSuiteRuns input nextToken -> Token @length 0..2000, httpQuery 'nextToken'; errors ValidationException (client, httpError 400), InternalServerException (server, 500); http GET /suiteRuns, success code 200.

## Steps to Reproduce
1. CreateSuiteDefinition with suiteDefinitionConfiguration {suiteDefinitionName: <unique>, rootGroup: '', devicePermissionRoleArn: arn:aws:iam::<account>:role/<any-role-name>, intendedForQualification: true} and capture suiteDefinitionId.
2. Call ListSuiteRuns(suiteDefinitionId=<that id>, nextToken='sim2real-behav-not-a-real-pagination-token') — any string that is not a token the service issued.
3. Inspect the ClientError: Error.Code is 'ValidationException' as expected, but Error.Message is 'Invalid Request: encryptedString is not a valid Base64 encoded string' instead of AWS's 'Invalid nextToken'.
4. Confirm the rest of the contract still holds (these passed and are not the defect): GetSuiteDefinition(suiteDefinitionId) still returns the suite; ListSuiteRuns(suiteDefinitionId) returns suiteRunsList == []; ListSuiteRuns(suiteDefinitionId, suiteDefinitionVersion='does-not-exist-99') is accepted and returns suiteRunsList == [].
5. Clean up with DeleteSuiteDefinition(suiteDefinitionId=<that id>).
