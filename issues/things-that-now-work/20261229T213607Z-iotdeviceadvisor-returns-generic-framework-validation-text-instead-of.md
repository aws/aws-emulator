Issue-Source: trace-sweep-divergence
Issue-Trace: get-endpoint-authentication-method-outside-enum-rejected
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: get-endpoint-authentication-method-outside-enum-rejected iotdeviceadvisor-create-suite-definition-device-role-arn-validated-by-role-not-length iotdeviceadvisor-create-suite-definition-tag-count-bound iotdeviceadvisor-create-suite-definition-tag-value-length-bound list-suite-definitions-unissued-next-token-rejected
Issue-Shape-Id: com.amazonaws.iotdeviceadvisor#IotSenateService
Issue-Key: iotdeviceadvisor|GetEndpoint|4xx->4xx|$.message
Issue-Key: iotdeviceadvisor|CreateSuiteDefinition|4xx->4xx|$.message
Issue-Key: iotdeviceadvisor|CreateSuiteDefinition|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: iotdeviceadvisor|ListSuiteDefinitions|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.iotdeviceadvisor#IotSenateService
Issue-Trace-Services: com.amazonaws.iotdeviceadvisor#IotSenateService
Issue-Commit: a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f

# iotdeviceadvisor returns generic framework validation text instead of Device Advisor ValidationException messages

> _Note: this issue was identified against the code base at commit `a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEndpoint

## Description
Four net-new root causes in the iotdeviceadvisor emulator, all grounded in replayed wire fixtures of simparity-wire-aws-v1 and all of one family: the emulator refuses an invalid request with the right HTTP status (400) but answers the generic constraint-validator report `N validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: ...` where Device Advisor answers its OWN ValidationException message. The error message is part of the wire contract, so each of these is a divergence a client matching on the message sees. They are bundled because they share one service; a fixer must close ALL FOUR causes before submitting.

Cause 1 of 4: GetEndpoint with an authenticationMethod outside the enum answers the generic enum-constraint report instead of Device Advisor's conversion message.
AWS: Smithy (com-amazonaws-iotdeviceadvisor-iotsenateservice): GetEndpoint is GET /endpoint, code 200; GetEndpointRequest$authenticationMethod -> AuthenticationMethod, an enum whose values are [X509ClientCertificate, SignatureVersion4], bound as httpQuery `authenticationMethod`; modelled client errors ResourceNotFoundException (404) and ValidationException (400). The refusal text is recorded behavior: HTTP 400 with message `Invalid request: Cannot convert String to AuthenticationMethod, please provide a valid AuthenticationMethod` — entirely FIXED text; neither the offending value nor the member path nor the permitted value set is interpolated into it.
Emulator: HTTP 400 (correct) with message `1 validation error detected: Value 'SignatureVersion5' at 'authenticationMethod' failed to satisfy constraint: Member must satisfy enum value set: [X509ClientCertificate, SignatureVersion4]` — the framework's constraint report, which echoes the rejected value and the member path AWS does not mention.
Why: a client that branches on the refusal text (or a recorded-trace comparison, a log assertion, or a user-facing error surface built from Message) sees a message of a different shape for every bad enum value, instead of the one constant sentence Device Advisor returns; nothing about the request or the account changes that text in AWS, so it is a requirement, not a per-run value.
Fix: the ValidationException message construction for GetEndpoint's input validation — the enum-member refusal must carry Device Advisor's fixed sentence rather than the shared constraint validator's report (the crate already keeps service-worded refusals as constants, e.g. crate::state::EMPTY_ROOT_GROUP_MESSAGE at src/state.rs line 1172; this one belongs beside them).
Traces: get-endpoint-authentication-method-outside-enum-rejected#task#1, get-endpoint-authentication-method-outside-enum-rejected#task#2.

Cause 2 of 4: CreateSuiteDefinition refuses an over-long deviceRoleArn with the length-constraint report, where AWS refuses it as a role it cannot assume.
AWS: Smithy: DeviceUnderTest$deviceRoleArn -> AmazonResourceName @length 20..2048; only modelled client error ValidationException (400). Recorded behavior: AWS does not report the length violation at all — it answers HTTP 400 with `Invalid Request: There is an issue with your deviceRoleArn arn. Please make sure it’s a valid ARN and allow AWS Device Advisor to assume this.` (entirely fixed text, `Invalid Request: ` prefix, U+2019 apostrophe in `it’s`, no value interpolated), i.e. the deviceRoleArn is validated by resolving the ROLE, and anything that is not a resolvable, assumable role — including an over-long string — is refused with that one message.
Emulator: HTTP 400 (correct) with `1 validation error detected: Value 'arn:aws:iam::000000000000:role/dddd...' [2049 bytes]' at 'suiteDefinitionConfiguration.devices.1.member.deviceRoleArn' failed to satisfy constraint: Member must have length less than or equal to 2048` — the constraint report, echoing a truncated copy of the rejected ARN and the member path.
Why: the client is told its ARN is too long when the service's actual complaint is that the role is not usable; a client that keys remediation off the message (shorten the value vs fix the role trust policy) is sent the wrong way, and the two services' refusals for the same request are not interchangeable in any recorded comparison.
Fix: CreateSuiteDefinition's deviceRoleArn validation — the device-role member must be refused through the service's role-resolution refusal (one message, as above) rather than through the shared length-constraint report, so that the message does not depend on WHICH way the ARN is unusable.
Traces: iotdeviceadvisor-create-suite-definition-device-role-arn-validated-by-role-not-length#task#6, iotdeviceadvisor-create-suite-definition-device-role-arn-validated-by-role-not-length#task#7.

Cause 3 of 4: CreateSuiteDefinition with more than 50 tags answers the generic map-length report, and an x-amzn-errortype the fixture's asserted shape does not match.
AWS: Smithy: CreateSuiteDefinitionRequest$tags -> TagMap @length min 0 max 50; modelled client error ValidationException (400). Recorded behavior: HTTP 400 with message `The resultant tag set must not have more than 50 user tags.` — fixed text whose only variable part is the limit (50, the service's tag quota); the number of tags SENT and the member name are not interpolated.
Emulator: HTTP 400 with `1 validation error detected: Value '51 entries' at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50`, and header `x-amzn-errortype: ValidationException` reported as a shape mismatch against the recorded error type.
Why: tagging clients commonly detect the tag-quota refusal by its message (it is the one AWS-wide sentence for "too many user tags") and some catch a distinct error type for it; against this emulator neither matches, so the quota refusal is indistinguishable from any other constraint violation.
Fix: CreateSuiteDefinition's tag validation and its error channel — the >50-tags refusal must carry the service's tag-quota sentence and the error type the recording carries, instead of being produced by the shared constraint validator.
Traces: iotdeviceadvisor-create-suite-definition-tag-count-bound#task#4, iotdeviceadvisor-create-suite-definition-tag-value-length-bound#task#4.

Cause 4 of 4: ListSuiteDefinitions refuses an unissued nextToken with the length-constraint report, where AWS refuses it as a non-decodable token.
AWS: Smithy: ListSuiteDefinitionsRequest$nextToken -> Token @length min 0 max 2000, httpQuery `nextToken`; modelled client error ValidationException (400). Recorded behavior: AWS validates the token's CONTENT — it is an encrypted, base64-encoded cursor — and refuses one it did not issue with HTTP 400 and message `Invalid Request: encryptedString is not a valid Base64 encoded string`: fixed text (`Invalid Request: ` prefix, the internal field name `encryptedString`), with nothing from the request interpolated.
Emulator: HTTP 400 with `1 validation error detected: Value 'AAAA...' [2001 bytes]' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 2000` — it reports a length violation and never reaches the token check. Note the emulator's own unissued-token refusal is also differently worded (`Invalid nextToken`, crate::state::INVALID_PAGE_TOKEN_MESSAGE at src/state.rs line 1211) and its tokens are raw suite definition ids rather than base64 cursors (crate::state::page_request, src/state.rs lines 1247-1260), so the divergence survives shortening the token.
Why: a paging client that distinguishes "this cursor is not mine / is stale" from "this parameter is malformed" cannot do so here; it is told to shorten a cursor it did not construct, rather than that the cursor is not a token this service issued.
Fix: ListSuiteDefinitions' paging-token validation — an unissued or non-decodable nextToken must be refused with Device Advisor's base64/token message, and that check must own the refusal of a token of any length, instead of the shared length-constraint report pre-empting it.
Traces: list-suite-definitions-unissued-next-token-rejected#task#5, list-suite-definitions-unissued-next-token-rejected#task#6, list-suite-definitions-unissued-next-token-rejected#task#7.

None of these clusters was marked owned_by or blocked by a stub in the replay report. The open issues 20261126T104537Z-iotdeviceadvisor-2-net-new-causes-getendpoint-now-answers.md (the ADDRESS GetEndpoint announces) and 20261229T140800Z-iotdeviceadvisor-2-net-new-causes-createsuitedefinition-mints-a.md (suite definition id form, StartSuiteRun thing resolution) describe different causes and cover none of the four above; in particular the GetEndpoint issue concerns the success body's endpoint value, not the enum refusal's message.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 17 fixtures replayed, 123 steps, 85 passed, 30 mismatched, score 69.1%). In all four clusters the HTTP STATUS matched (400) and only the error body text (and, in Cause 3, the error-type header) diverged.

Cause 1 — GetEndpoint enum refusal message:
  fixture get-endpoint-authentication-method-outside-enum-rejected, step task#1, operation GetEndpoint, expected_status 400, actual_status 400
  detail: `$.message: value_mismatch (expected 'Invalid request: Cannot convert String to AuthenticationMethod, please provide a valid AuthenticationMethod', got "1 validation error detected: Value 'SignatureVersion5' at 'authenticationMethod' failed to satisfy constraint: Member must satisfy enum value set: [X509ClientCertificate, SignatureVersion4]")`
  affected: get-endpoint-authentication-method-outside-enum-rejected#task#1, #task#2
  Smithy: AuthenticationMethod enum values [X509ClientCertificate, SignatureVersion4]; GetEndpoint errors ValidationException 400, ResourceNotFoundException 404, InternalServerException 500.

Cause 2 — over-long deviceRoleArn refusal message:
  fixture iotdeviceadvisor-create-suite-definition-device-role-arn-validated-by-role-not-length, step task#6, operation CreateSuiteDefinition, expected_status 400, actual_status 400
  detail: `$.message: value_mismatch (expected 'Invalid Request: There is an issue with your deviceRoleArn arn. Please make sure it’s a valid ARN and allow AWS Device Advisor to assume this.', got "1 validation error detected: Value 'arn:aws:iam::000000000000:role/ddd… [2049 bytes]' at 'suiteDefinitionConfiguration.devices.1.member.deviceRoleArn' failed to satisfy constraint: Member must have length less than or equal to 2048")`
  affected: ...#task#6, ...#task#7
  Smithy: DeviceUnderTest$deviceRoleArn -> AmazonResourceName @length 20..2048.

Cause 3 — >50 tags refusal message and error type:
  fixture iotdeviceadvisor-create-suite-definition-tag-count-bound, step task#4, operation CreateSuiteDefinition, expected_status 400, actual_status 400
  detail: `$.message: value_mismatch (expected 'The resultant tag set must not have more than 50 user tags.', got "1 validation error detected: Value '51 entries' at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50")` and `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')`
  affected: iotdeviceadvisor-create-suite-definition-tag-count-bound#task#4, iotdeviceadvisor-create-suite-definition-tag-value-length-bound#task#4
  Smithy: CreateSuiteDefinitionRequest$tags -> TagMap @length 0..50.

Cause 4 — unissued nextToken refusal message:
  fixture list-suite-definitions-unissued-next-token-rejected, step task#5, operation ListSuiteDefinitions, expected_status 400, actual_status 400
  detail: `$.message: value_mismatch (expected 'Invalid Request: encryptedString is not a valid Base64 encoded string', got "1 validation error detected: Value 'AAAA… [2001 bytes]' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 2000")`
  affected: list-suite-definitions-unissued-next-token-rejected#task#5, #task#6, #task#7
  Smithy: ListSuiteDefinitionsRequest$nextToken -> Token @length 0..2000, paginated inputToken.
  Emulator source: src/state.rs line 1211 (INVALID_PAGE_TOKEN_MESSAGE = "Invalid nextToken") and lines 1247-1260 (page_request matches the token against stored ids rather than decoding a base64 cursor).

## Steps to Reproduce
Cause 1 (GetEndpoint enum refusal message):
1. Boot the emulator from this checkout.
2. GET /endpoint?authenticationMethod=SignatureVersion5 (any value outside [X509ClientCertificate, SignatureVersion4]).
3. Observe HTTP 400 whose message is `1 validation error detected: Value 'SignatureVersion5' at 'authenticationMethod' failed to satisfy constraint: Member must satisfy enum value set: [...]` instead of the fixed `Invalid request: Cannot convert String to AuthenticationMethod, please provide a valid AuthenticationMethod`.
4. Repeat with a different out-of-enum value: AWS's message is unchanged, the emulator's echoes the new value — which is what shows the text is templated where it must be fixed.
5. Re-replay fixture get-endpoint-authentication-method-outside-enum-rejected (task#1, task#2) to confirm the fix.

Cause 2 (over-long deviceRoleArn refusal message):
1. Boot the emulator from this checkout.
2. Call CreateSuiteDefinition with a second devices entry whose deviceRoleArn is an IAM role ARN of 2049 characters.
3. Observe HTTP 400 with the length-constraint report naming `suiteDefinitionConfiguration.devices.1.member.deviceRoleArn`, instead of HTTP 400 with `Invalid Request: There is an issue with your deviceRoleArn arn. Please make sure it’s a valid ARN and allow AWS Device Advisor to assume this.`
4. Re-replay fixture iotdeviceadvisor-create-suite-definition-device-role-arn-validated-by-role-not-length (task#6, task#7) to confirm the fix.

Cause 3 (>50 tags refusal message and error type):
1. Boot the emulator from this checkout.
2. Call CreateSuiteDefinition with 51 tags (valid keys and values).
3. Observe HTTP 400 with `1 validation error detected: Value '51 entries' at 'tags' ...` instead of `The resultant tag set must not have more than 50 user tags.`, and check the x-amzn-errortype header against the recorded error type.
4. Re-replay fixtures iotdeviceadvisor-create-suite-definition-tag-count-bound (task#4) and iotdeviceadvisor-create-suite-definition-tag-value-length-bound (task#4) to confirm the fix.

Cause 4 (unissued nextToken refusal message):
1. Boot the emulator from this checkout and create at least one suite definition.
2. Call ListSuiteDefinitions with a nextToken this service never issued (e.g. 2001 'A' characters, and again a short non-base64 string).
3. Observe HTTP 400 with the nextToken length-constraint report (long token) or `Invalid nextToken` (short token), instead of `Invalid Request: encryptedString is not a valid Base64 encoded string`.
4. Re-replay fixture list-suite-definitions-unissued-next-token-rejected (task#5, task#6, task#7) to confirm the fix.
