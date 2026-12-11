Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.jsonata-malformed-string-and-arguments-schema-validation-messages stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.jsonata-malformed-string-and-arguments-schema-validation-messages|run#9|AssertionError|assert _diag_fail(sfn, non_object_args) == [
Issue-Key: stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections|_only_diagnostic#13|AssertionError|assert resp["result"] == "FAIL", f"expected FAIL, got {resp!r}"
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: c0aa93f166d8c319be7b6286ab297e48eec8000b

# stepfunctions: 2 causes in ValidateStateMachineDefinition — wrong SCHEMA_VALIDATION_FAILED wording for a non-object 'Arguments', and a variable-shorthand ResultPath validates clean instead of failing

> _Note: this issue was identified against the code base at commit `c0aa93f166d8c319be7b6286ab297e48eec8000b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidateStateMachineDefinition

## Description
Two net-new root causes in the Step Functions static definition validator (ValidateStateMachineDefinition, and the same checker reused by CreateStateMachine). Both are about the diagnostics the validator produces for a malformed definition: one produces a diagnostic whose message is emulator-worded rather than AWS-worded, the other produces no diagnostic at all where AWS fails the definition. Neither is covered by an open issue (the nearest, 20261127T221043Z-stepfunctions-10-causes-the-jsonata-evaluator-is-missing.md, is about JSONata *evaluation* at execution time, not about these static diagnostics).

Cause 1 of 2: the SCHEMA_VALIDATION_FAILED message for a Task 'Arguments' field that is neither a JSON object nor a JSONata string is worded differently from AWS.
AWS: ValidateStateMachineDefinition returns result=FAIL with exactly one diagnostic for a JSONata state machine whose Task state has a non-object, non-string Arguments (e.g. Arguments: 5): severity 'ERROR', code 'SCHEMA_VALIDATION_FAILED', location '/States/<stateName>/Arguments', message "The value for the field 'Arguments' must be a JSON object or a JSONata string". Smithy: ValidateStateMachineDefinition output members result (ValidateStateMachineDefinitionResultCode, required) and diagnostics (ValidateStateMachineDefinitionDiagnosticList, required) — the model does not enumerate the message text, so the wording above is recorded behavior only. Fixed text of the message is "The value for the field '" + <field name> + "' must be a JSON object or a JSONata string"; the only variable part is the offending field name ('Arguments' here) and, in the location, the state name taken from the submitted definition. The sibling diagnostics in the same recording are produced correctly, which pins the divergence to this one message: a plain (unwrapped) Choice Condition yields "Only JSONata strings starting with {% and ending with %} are permitted", an unclosed one yields "JSONata string must start with {% and end with %}", and a null Arguments yields "The value for the 'Arguments' field cannot be null" — all three match.
Emulator: returns the right severity, code and location but the message "'Arguments' must be a JSON object or a JSONata expression" — it drops the "The value for the field " prefix and says "JSONata expression" where AWS says "JSONata string".
Why: clients and CDK/CLI users assert on, log and surface these diagnostic messages verbatim (CreateStateMachine embeds the same text inside its InvalidDefinition message, "Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: <message> at <location>'"), so a definition linter or a test gating on AWS's wording fails against the emulator even though the definition was correctly rejected.
Fix: the message catalogue of the JSONata-field schema check in the Step Functions definition validator used by ValidateStateMachineDefinition and CreateStateMachine (service-com-amazonaws-sfn-awsstepfunctions).
Traces: stepfunctions.jsonata-malformed-string-and-arguments-schema-validation-messages.

Cause 2 of 2: a variable-shorthand ResultPath is not rejected — the definition validates clean.
AWS: ResultPath must be a raw Reference Path. The variable shorthand '$myvar' (an initial '$' not followed by '.' or '[') is not a valid Reference Path, so ValidateStateMachineDefinition returns result=FAIL with exactly one diagnostic: code 'SCHEMA_VALIDATION_FAILED', location '/States/<stateName>/ResultPath', message "Value is not a Reference Path: Initial '$' must be followed by '.' or '['" (recorded behavior only; the Smithy model carries the diagnostic shape but no message text). The message is entirely fixed text; the only variable part is the state name in the location. The ordinary reference path '$.result' in the same field must still validate clean (result=OK, empty diagnostics), so the rule is specifically about the character following the initial '$'.
Emulator: answers HTTP 200 with {'result': 'OK', 'diagnostics': [], 'truncated': False} for a Task state carrying Assign {'myvar': 1} and ResultPath '$myvar' — no diagnostic is produced at all, so an invalid definition passes static validation (and, by the same checker, would be accepted by CreateStateMachine).
Why: a client relying on AWS's static validation to catch the common mistake of writing a variable name where a reference path is required gets a green validation and then a state machine that misbehaves at runtime; the pre-deploy gate that AWS provides is silently absent.
Fix: the ResultPath (Reference Path) syntax check in the Step Functions definition validator — the initial-'$' rule is missing from the path parser used by ValidateStateMachineDefinition/CreateStateMachine (service-com-amazonaws-sfn-awsstepfunctions). Note the neighbouring checks in the same recording already pass: VARIABLE_COUNT_LIMIT_EXCEEDED at 51 assigned variables and "Field 'Assign' is not supported" on a Retrier are both correct.
Traces: stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections.

## Evidence
Cause 1 — stepfunctions.jsonata-malformed-string-and-arguments-schema-validation-messages
Request: ValidateStateMachineDefinition(type=STANDARD, definition={"QueryLanguage":"JSONata","StartAt":"T","States":{"T":{"Type":"Task","Resource":"arn:aws:states:::aws-sdk:sts:getCallerIdentity","Arguments":5,"End":true}}})
Expected (AWS): result=FAIL, diagnostics=[("ERROR", "SCHEMA_VALIDATION_FAILED", "/States/T/Arguments", "The value for the field 'Arguments' must be a JSON object or a JSONata string")]
Actual (emulator): result=FAIL, diagnostics=[("ERROR", "SCHEMA_VALIDATION_FAILED", "/States/T/Arguments", "'Arguments' must be a JSON object or a JSONata expression")]
AssertionError: non-object Arguments diagnostics: [('ERROR', 'SCHEMA_VALIDATION_FAILED', '/States/T/Arguments', "'Arguments' must be a JSON object or a JSONata expression")]
Severity, code and location match; only the message text diverges.

Cause 2 — stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections
Request: ValidateStateMachineDefinition(definition={"StartAt":"TaskState","States":{"TaskState":{"Type":"Task","Resource":"arn:aws:states:::lambda:invoke","Parameters":{"FunctionName":"dummy","Payload":{}},"Assign":{"myvar":1},"ResultPath":"$myvar","End":true}}})
Expected (AWS): result=FAIL with exactly one diagnostic — code 'SCHEMA_VALIDATION_FAILED', location '/States/TaskState/ResultPath', message "Value is not a Reference Path: Initial '$' must be followed by '.' or '['"
Actual (emulator): HTTP 200, {'result': 'OK', 'diagnostics': [], 'truncated': False}
AssertionError: expected FAIL, got {'result': 'OK', 'diagnostics': [], 'truncated': False, ...}
Control in the same check: the same state with ResultPath '$.result' must validate result=OK — that part is correct and must stay correct.

## Steps to Reproduce
1. Boot the emulator and point an SFN client at it.
2. Cause 1: call ValidateStateMachineDefinition with type=STANDARD and definition {"QueryLanguage":"JSONata","StartAt":"T","States":{"T":{"Type":"Task","Resource":"arn:aws:states:::aws-sdk:sts:getCallerIdentity","Arguments":5,"End":true}}}. Observe the single diagnostic's message is "'Arguments' must be a JSON object or a JSONata expression" instead of AWS's "The value for the field 'Arguments' must be a JSON object or a JSONata string". Re-check the sibling cases (Arguments: null, unwrapped Choice Condition "true", unclosed "{% true") still produce AWS's wording.
3. Cause 2: call ValidateStateMachineDefinition with definition {"StartAt":"TaskState","States":{"TaskState":{"Type":"Task","Resource":"arn:aws:states:::lambda:invoke","Parameters":{"FunctionName":"dummy","Payload":{}},"Assign":{"myvar":1},"ResultPath":"$myvar","End":true}}}. Observe result=OK with no diagnostics; AWS answers result=FAIL with the SCHEMA_VALIDATION_FAILED Reference-Path diagnostic at /States/TaskState/ResultPath. Then repeat with ResultPath "$.result" and confirm result=OK is preserved.
4. Re-replay stepfunctions.jsonata-malformed-string-and-arguments-schema-validation-messages and stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections.
