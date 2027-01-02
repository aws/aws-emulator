Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.jsonata-retrier-maxattempts-expression-rejected-literal-zero-runs-once stepfunctions.retry-backoffrate-string-rejected-numeric-has-no-ceiling
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.jsonata-retrier-maxattempts-expression-rejected-literal-zero-runs-once|run#20|AssertionError|assert (verdict["result"], verdict["diagnostics"]) == ("FAIL", [{
Issue-Key: stepfunctions.retry-backoffrate-string-rejected-numeric-has-no-ceiling|run#18|AssertionError|assert got == want, f"BackoffRate '2.0' must be refused as {want!r}; got {got!r}"
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: ab8ebbaf7e5899c0bdb0ec43ff13181d54f90a37

# stepfunctions: 2 causes — the retrier type diagnostics use the emulator's own wording ("must be a POSITIVE INTEGER" / "must be a NUMBER") instead of AWS's "Expected value of type Integer" and "Expected numeric value", in both ValidateStateMachineDefinition diagnostics and the InvalidDefinition message

> _Note: this issue was identified against the code base at commit `ab8ebbaf7e5899c0bdb0ec43ff13181d54f90a37`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStateMachine

## Description
Two root causes in the ASL definition validator's Retrier schema diagnostics. The definitions ARE now refused (result FAIL / InvalidDefinition), so the refusal itself is right; the diagnostic MESSAGE text is not AWS's. Net-new against the open issue 20261217T075200Z-stepfunctions-9-causes-states-datalimitexceeded-is-not-catchable.md: its cause 3 recorded that BackoffRate as a string was ACCEPTED (its replay key is the "CreateStateMachine accepted BackoffRate as a string" assertion), whereas the failure below is a different assertion in the same check — the definition is refused and only the message diverges — and that issue says nothing about the MaxAttempts diagnostic under QueryLanguage JSONata.

Cause 1 of 2: a Retry MaxAttempts that is not an integer is reported as "must be a POSITIVE INTEGER" instead of "Expected value of type Integer".
AWS: under QueryLanguage JSONata a retrier's MaxAttempts takes no {% %} expression — it is a type violation, reported by ValidateStateMachineDefinition as result FAIL with exactly one diagnostic {severity: "ERROR", code: "SCHEMA_VALIDATION_FAILED", message: "Expected value of type Integer", location: "/States/<StateName>/Retry[<i>]/MaxAttempts"}, and by CreateStateMachine as 400 InvalidDefinition with message `Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: Expected value of type Integer at /States/<StateName>/Retry[<i>]/MaxAttempts'`. The fixed text is `SCHEMA_VALIDATION_FAILED`, `Expected value of type Integer` and the `at <location>` frame; the variable parts are the state name and the retrier index in the JSON-pointer location, taken from the submitted definition. Smithy: ValidateStateMachineDefinition returns required members result (enum) + diagnostics; CreateStateMachine models InvalidDefinition (client, httpError 400) — the message wording itself is recorded behavior only.
Emulator: answers FAIL with message "The value for the field 'MaxAttempts' must be a POSITIVE INTEGER" at the same location — its own template, and also the wrong diagnosis (the value is rejected for not being an integer, not for being non-positive; a literal 0 is accepted by AWS and must still run the state exactly once).
Why: the diagnostic message is the validator's entire product. A deploy pipeline that surfaces or asserts on it, and a developer told the value "must be POSITIVE" when a literal 0 is in fact legal, are both misled.
Fix: the ASL definition validator's Retrier schema diagnostics for MaxAttempts.
Traces: stepfunctions.jsonata-retrier-maxattempts-expression-rejected-literal-zero-runs-once.

Cause 2 of 2: a Retry BackoffRate that is not a number is reported as "must be a NUMBER" instead of "Expected numeric value".
AWS: a string BackoffRate is refused by CreateStateMachine with 400 InvalidDefinition and message `Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: Expected numeric value at /States/<StateName>/Retry[<i>]/BackoffRate'` — fixed text plus the state name and retrier index from the definition. recorded behavior only for the wording; Smithy: CreateStateMachine errors include InvalidDefinition (client, httpError 400).
Emulator: refuses with the right code (InvalidDefinition) but the message `Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: The value for the field 'BackoffRate' must be a NUMBER at /States/<StateName>/Retry[<i>]/BackoffRate'` — the emulator's own sentence, which additionally embeds an unescaped single-quoted field name inside the already single-quoted message.
Why: same as cause 1 — clients and CI that match the InvalidDefinition message see a text AWS never emits, and the nested quoting makes the message unparseable for anything that splits on the quotes.
Fix: the ASL definition validator's Retrier schema diagnostics for BackoffRate (shared message-template component with cause 1).
Traces: stepfunctions.retry-backoffrate-string-rejected-numeric-has-no-ceiling.

## Evidence
Cause 1 — ValidateStateMachineDefinition with MaxAttempts '{% 0 %}' under QueryLanguage JSONata:
expected ('FAIL', [{'severity': 'ERROR', 'code': 'SCHEMA_VALIDATION_FAILED', 'message': 'Expected value of type Integer', 'location': '/States/Reserve/Retry[0]/MaxAttempts'}]);
got FAIL with [{'severity': 'ERROR', 'code': 'SCHEMA_VALIDATION_FAILED', 'message': "The value for the field 'MaxAttempts' must be a POSITIVE INTEGER", 'location': '/States/Reserve/Retry[0]/MaxAttempts'}]. (The state name 'Reserve' and index [0] are this recording's values, supplied by the definition; the message text is the requirement.) The companion CreateStateMachine refusal must read "Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: Expected value of type Integer at <location>'".

Cause 2 — CreateStateMachine with BackoffRate given as the string "2.0":
expected ('InvalidDefinition', "Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: Expected numeric value at /States/Fanout/Retry[0]/BackoffRate'");
got ('InvalidDefinition', "Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: The value for the field 'BackoffRate' must be a NUMBER at /States/Fanout/Retry[0]/BackoffRate'"). Error code and HTTP 400 match; only the message diverges.

## Steps to Reproduce
1. Cause 1: build a STANDARD definition with "QueryLanguage": "JSONata" whose state carries Retry: [{"ErrorEquals": ["States.ALL"], "MaxAttempts": "{% 0 %}"}]. Call ValidateStateMachineDefinition(definition=..., type="STANDARD") — result is FAIL (correct) but the single diagnostic's message is "The value for the field 'MaxAttempts' must be a POSITIVE INTEGER" instead of "Expected value of type Integer". Then CreateStateMachine with the same definition and compare the InvalidDefinition message.
2. Confirm the non-defect baseline: the same definition with a LITERAL MaxAttempts 0 must be created, and its execution must fail without ever re-entering the state (this part already passes).
3. Cause 2: CreateStateMachine with Retry: [{"ErrorEquals": ["States.ALL"], "BackoffRate": "2.0"}] (a string). The call is refused with InvalidDefinition (correct) but the message is "...SCHEMA_VALIDATION_FAILED: The value for the field 'BackoffRate' must be a NUMBER at /States/<State>/Retry[0]/BackoffRate" instead of "...SCHEMA_VALIDATION_FAILED: Expected numeric value at /States/<State>/Retry[0]/BackoffRate".
