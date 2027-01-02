Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfigcloudextension.get-flag-of-freeform-profile-rejected appconfigcloudextension.get-flag-on-unreadable-freeform-profile-rejected appconfigcloudextension.get-configuration-identifier-length-bounds-rejected appconfigcloudextension.get-flag-context-size-bounds-rejected
Issue-Shape-Id: com.amazonaws.appconfigcloudextension#AppConfig
Issue-Key: appconfigcloudextension.get-flag-of-freeform-profile-rejected|run#55|AssertionError|assert refused == expected, f"GetFlag of the freeform profile answered {refused!r}"
Issue-Key: appconfigcloudextension.get-flag-on-unreadable-freeform-profile-rejected|run#46|AssertionError|assert answer == expected, f"GetFlag on a profile holding no flag answered {answer!r}"
Issue-Key: appconfigcloudextension.get-configuration-identifier-length-bounds-rejected|_create_function#43|AssertionError|assert time.monotonic() < deadline, "function stayed Pending"
Issue-Key: appconfigcloudextension.get-flag-context-size-bounds-rejected|_create_function#40|AssertionError|assert time.monotonic() < deadline, "function stayed Pending"
Issue-Finder-Service: com.amazonaws.appconfigcloudextension#AppConfig
Issue-Trace-Services: com.amazonaws.appconfigcloudextension#AppConfig
Issue-Commit: 90232ebd3421306e392fab8f730c4a3c5e043f0a

# appconfigcloudextension: 2 causes — GetFlag on a non-flag configuration is refused FLAG_NOT_FOUND instead of FLAG_UNREADABLE, and a relay function never leaves State 'Pending' in GetFunctionConfiguration

> _Note: this issue was identified against the code base at commit `90232ebd3421306e392fab8f730c4a3c5e043f0a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFlag

## Description
Two net-new root causes reached through the AppConfig cloud-extension behavioral checks. Both are listed by the suite under `### appconfigcloudextension`. The service is bootstrapped, so both are fidelity findings, not bootstrap gaps.

Cause 1 of 2: GetFlag against a configuration profile that is not a feature-flag profile is refused with the wrong semanticError problem and the wrong message.
  AWS: recorded behavior only — the Smithy model for AppConfigCloudExtension#GetFlag declares ValidationException (client, httpError 400) with required `message`, required `reason` (ValidationExceptionReason: FIELD_VALIDATION_FAILED | CANNOT_PARSE | UNKNOWN_OPERATION) and `errors` (list of ValidationError, union of fieldConstraint | semanticError; SemanticError.problem is a required UPPER_SNAKE code, with optional `item` and `value`). The model's `errors` doc names RESOURCE_NOT_FOUND and FLAG_NOT_FOUND only as examples and says nothing about an unreadable flag, so the wire shape for this class comes from the recording. The recording shows that when the named configuration profile is not a flag profile — an AWS.Freeform profile, whether its document is a JSON object, a JSON scalar value for the key, or text/plain content — GetFlag answers HTTP 400, X-Amzn-Errortype ValidationException, with body {"__type": "ValidationException", "reason": "FIELD_VALIDATION_FAILED", "errors": [{"semanticError": {"problem": "FLAG_UNREADABLE", "item": "flag", "value": "<the request's flag key>"}}], "message": "unable to read flag '<flag>' from configuration '<configuration>'; use a configuration type that supports flags (e.g. AWS.AppConfig.FeatureFlags)"}. In that message the fixed text is "unable to read flag '" ... "' from configuration '" ... "'; use a configuration type that supports flags (e.g. AWS.AppConfig.FeatureFlags)"; the two variable parts are the request's `flag` member and the request's `configuration` member (the configuration profile id from the caller's request/state). Note the distinction the recording draws: the profile being the wrong TYPE is FLAG_UNREADABLE, which is a different class from a flag key that is genuinely absent from a flag profile (FLAG_NOT_FOUND).
  Emulator: the status (400), the errortype header and `reason` are right, but the emulator classifies every such request as a missing flag. It answers {"__type": "ValidationException", "message": "flag '<flag>' not found in configuration '<configuration>'", "reason": "FIELD_VALIDATION_FAILED", "errors": [{"semanticError": {"problem": "FLAG_NOT_FOUND", "item": "flag", "value": "<flag>"}}]} — wrong `problem` (FLAG_NOT_FOUND where AWS sends FLAG_UNREADABLE) and wrong message template ("flag 'X' not found in configuration 'Y'" where AWS sends the "unable to read flag ... use a configuration type that supports flags ..." sentence). It does so even when the freeform document literally contains the flag key, which shows the type of the configuration profile is never consulted before the lookup result is classified.
  Why: a client that branches on semanticError.problem — the very member the model tells callers to read instead of the message — cannot tell a misconfigured profile type (fix: deploy the key to an AWS.AppConfig.FeatureFlags profile, or call GetConfiguration) from a typo'd flag key (fix: correct the flag name). Retry/repair logic keyed on FLAG_NOT_FOUND will loop or give up on the wrong remedy, and any message-matching client sees text AWS never emits.
  Fix: the GetFlag handler's flag-resolution path and its ValidationException construction for the cloud-extension AppConfig extension: classify "the configuration profile's type cannot hold flags / the value at the key is not a flag object" as FLAG_UNREADABLE with the sentence above, and keep FLAG_NOT_FOUND for a flag profile that does not hold the key.
  Traces: appconfigcloudextension.get-flag-of-freeform-profile-rejected (AWS.Freeform profile holding the flag document), appconfigcloudextension.get-flag-on-unreadable-freeform-profile-rejected (a JSON-scalar profile and a text/plain profile; both asserted the same expected refusal).

Cause 2 of 2: the Lambda relay function the extension checks deploy never leaves State "Pending" when polled with GetFunctionConfiguration.
  AWS: Smithy: lambda#State is an enum of Pending | Active | Inactive | Failed | Deactivating | Deactivated | ActiveNonInvocable | Deleting, and FunctionConfiguration carries State/StateReason/StateReasonCode. AWS creates a function in Pending and transitions it to Active within seconds, and GetFunctionConfiguration reports that transition — it is the read the documented create-then-wait pattern polls.
  Emulator: GetFunctionConfiguration keeps answering State "Pending" for the whole poll window (the checks poll every 2 s until a deadline of up to 180 s and only ever see "Pending", then fail "function stayed Pending"). The function is in fact usable: sibling checks in the same service that wait with the botocore `function_active_v2` waiter (which reads GetFunction) go on to Invoke the same kind of function successfully, so the readiness is reached but GetFunctionConfiguration's State member does not reflect it. Hypothesis: GetFunctionConfiguration serves a State that was frozen at create time rather than the state GetFunction derives.
  Why: every client that follows the documented create-and-wait pattern with GetFunctionConfiguration — including the AWS CLI's `lambda wait function-updated`-style loops and hand-written pollers — blocks forever on a function that is actually ready, so any automation that provisions a function before using it never proceeds.
  Fix: the Lambda GetFunctionConfiguration handler / the function-state projection in Lambda's state, so the State (and StateReason/StateReasonCode) it serves is the same lifecycle value GetFunction reports and advances Pending -> Active when the function becomes invocable.
  Traces: appconfigcloudextension.get-configuration-identifier-length-bounds-rejected, appconfigcloudextension.get-flag-context-size-bounds-rejected (both fail in _create_function at `assert time.monotonic() < deadline, "function stayed Pending"`). Because the poll never completes, the validation assertions those two checks exist for (identifier length bounds, context size bounds) were never exercised at all.

## Evidence
Cause 1 — appconfigcloudextension.get-flag-of-freeform-profile-rejected [mismatch]
  Expected (recorded AWS): {'status': 400, 'kind': 'ValidationException', 'body': {'__type': 'ValidationException', 'message': "unable to read flag '<flag>' from configuration '<configuration>'; use a configuration type that supports flags (e.g. AWS.AppConfig.FeatureFlags)", 'reason': 'FIELD_VALIDATION_FAILED', 'errors': [{'semanticError': {'problem': 'FLAG_UNREADABLE', 'item': 'flag', 'value': '<flag>'}}]}}
  Actual (emulator): {'status': 400, 'kind': 'ValidationException', 'body': {'__type': 'ValidationException', 'message': "flag 'rollout' not found in configuration '4pwhmf2'", 'reason': 'FIELD_VALIDATION_FAILED', 'errors': [{'semanticError': {'problem': 'FLAG_NOT_FOUND', 'item': 'flag', 'value': 'rollout'}}]}}
  ('rollout' is the request's flag key and '4pwhmf2' is that run's configuration profile id — they fill the template, they are not part of it.)

  appconfigcloudextension.get-flag-on-unreadable-freeform-profile-rejected [mismatch]
  AssertionError: GetFlag on a profile holding no flag answered {'status': 400, 'body': {'__type': 'ValidationException', 'message': "flag 'rollout' not found in configuration 'q92lkf0'", 'reason': 'FIELD_VALIDATION_FAILED', 'errors': [{'semanticError': {'problem': 'FLAG_NOT_FOUND', 'item': 'flag', 'value': 'rollout'}}]}}
  The same check asserts the FLAG_UNREADABLE refusal for two different documents (a JSON string value for the key, and text/plain content), and GetConfiguration on both profiles answered 200 with the right content and contentType — so only the GetFlag classification diverges.

Cause 2 — appconfigcloudextension.get-configuration-identifier-length-bounds-rejected [mismatch] and appconfigcloudextension.get-flag-context-size-bounds-rejected [mismatch]
  AssertionError: function stayed Pending
  raised by the poll loop:
    conf = lam.get_function_configuration(FunctionName=name)
    if conf["State"] == "Active": return
    assert conf["State"] == "Pending", ...
    assert time.monotonic() < deadline, "function stayed Pending"
  The loop's other assertion (State is one of Active/Pending) never fired, so every read returned exactly "Pending" until the deadline. Expected: State becomes "Active" within the poll window, as GetFunction already reports in the sibling checks that Invoke the same function shape successfully.

## Steps to Reproduce
Cause 1:
1. appconfig: CreateApplication, CreateEnvironment, CreateDeploymentStrategy.
2. Create a configuration profile with LocationUri=hosted and NO Type (i.e. AWS.Freeform); CreateHostedConfigurationVersion with any document that is not a feature-flag document for the key — e.g. {"rollout": "yes"} as application/json, or b"rollout=on" as text/plain, or even a full feature-flag JSON document; StartDeployment and let it complete.
3. Create a cloudextensions profile with interfaceDefaults.http.authentication.none=true and a profile entry binding extensionIdentifier "aws:appconfig" with approve=["appconfigdata"].
4. Through the extension's local HTTP interface, POST X-Amz-Target: AppConfig.GetFlag with {"application": <app>, "environment": <env>, "configuration": <that freeform profile id>, "flag": "rollout"}.
5. Observe HTTP 400 ValidationException with semanticError.problem FLAG_NOT_FOUND and message "flag 'rollout' not found in configuration '<id>'". AWS answers problem FLAG_UNREADABLE with "unable to read flag 'rollout' from configuration '<id>'; use a configuration type that supports flags (e.g. AWS.AppConfig.FeatureFlags)". A GetFlag against an AWS.AppConfig.FeatureFlags profile in the same environment answers 200, and GetConfiguration on the freeform profile answers 200 — only the refusal class is wrong.

Cause 2:
1. iam: CreateRole trusting lambda.amazonaws.com and PutRolePolicy.
2. lambda: CreateFunction (Runtime python3.13, x86_64, inline ZipFile code, a Layers=[...] entry, Timeout 120, MemorySize 256).
3. Poll GetFunctionConfiguration(FunctionName=...) every 2 s.
4. Observe State stays "Pending" indefinitely (>=180 s), while GetFunction / the botocore function_active_v2 waiter reports the function Active and Invoke on the same function succeeds.
