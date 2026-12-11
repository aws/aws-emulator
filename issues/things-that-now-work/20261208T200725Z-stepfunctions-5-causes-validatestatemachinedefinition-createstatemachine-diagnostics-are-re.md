Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.jsonata-fail-error-and-cause-each-get-their-own-diagnostic stepfunctions.jsonata-malformed-string-and-arguments-schema-validation-messages stepfunctions.jsonata-variable-scope-nested-map-parallel-boundaries stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections stepfunctions.sfn-undefined-variable-is-error-not-warning-in-jsonpath-fields
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.jsonata-fail-error-and-cause-each-get-their-own-diagnostic|run#6|AssertionError|assert diags == [("ERROR", "SCHEMA_VALIDATION_FAILED", "/States/F/Error", _UNCLOSED)], (
Issue-Key: stepfunctions.jsonata-malformed-string-and-arguments-schema-validation-messages|run#5|AssertionError|assert _diag_fail(sfn, plain_string) == [
Issue-Key: stepfunctions.jsonata-variable-scope-nested-map-parallel-boundaries|_check_duplicate_variable_name_rejected#3|AssertionError|assert message == (
Issue-Key: stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections|run#4|AssertionError|assert over["message"] == (
Issue-Key: stepfunctions.sfn-undefined-variable-is-error-not-warning-in-jsonpath-fields|_undefined_variable_tuples#6|AssertionError|assert message.startswith(prefix) and suffix in message, (
Issue-Commit: 0f440fd0d09e7fd1b2b7e25bbd53ee86cfa0360c

# stepfunctions: 5 causes — ValidateStateMachineDefinition/CreateStateMachine diagnostics are re-worded (malformed JSONata collapsed into one message, DUPLICATE_VARIABLE_NAME, VARIABLE_COUNT_LIMIT_EXCEEDED, UNDEFINED_VARIABLE)

> _Resolution: all five causes are fixed. The two conditions a JSONata string can break are
> now two sentences, each fixed text that quotes nothing of the submitted value
> (`JSONata string must start with {% and end with %}` for a wrapper opened and not closed,
> `Only JSONata strings starting with {% and ending with %} are permitted` for a plain
> string at a member whose only string form is such an expression); `DUPLICATE_VARIABLE_NAME`
> states `The variable name '<name>' was already defined in a parent scope.` and is located
> at the `Assign` key that collided; `VARIABLE_COUNT_LIMIT_EXCEEDED` states the state and the
> count the definition submitted; and `UNDEFINED_VARIABLE` states the variable without its
> sigil and the field that referenced it, located at the object carrying that field.
> `tests/all/validation_diagnostic_wording.rs` is the table over all four rules._
>
> _Two divergences of the same recorded units are NOT this report's causes and remain open
> for a report of their own; the replay reaches them only now that these five are fixed, and
> withholds the recorded value each needs:_
>
> * _the sentence for a member of a declared shape holding a value of the wrong JSON TYPE
>   (a `Task`'s `Arguments` written as an array or a number). The emulator states
>   `'Arguments' must be a JSON object or a JSONata expression`; the recorded sentence is not
>   quoted anywhere (`jsonata-malformed-string-and-arguments-schema-validation-messages`,
>   assertion `run#9`)._
> * _one more definition of the recorded static variable-validation table that
>   `ValidateStateMachineDefinition` answers `{'result': 'OK', 'diagnostics': []}` for, past
>   the 51-key block that this report's cause 4 is about
>   (`sfn-static-variable-validation-field-and-syntax-rejections`, assertion
>   `_only_diagnostic#13`; the twelve definitions before it are now all reported). Neither the
>   definition nor the diagnostic leaks through the assertion, which prints only what the
>   emulator answered._

> _Note: this issue was identified against the code base at commit `0f440fd0d09e7fd1b2b7e25bbd53ee86cfa0360c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidateStateMachineDefinition

## Description
Five net-new root causes in the Step Functions ASL definition validator. In every one the diagnostic `result`/`code`/`severity` (and the InvalidDefinition error code on CreateStateMachine) are correct, but the diagnostic `message` — and in Cause 3 the `location` — are the emulator's own wording instead of the wording AWS serves, so a definition is refused with text no AWS client would ever see. Smithy: ValidateStateMachineDefinitionDiagnostic carries required `severity`, `code`, `message` plus an optional `location` documented as "/States/<StateName>/<FieldName>"; CreateStateMachine raises InvalidDefinition (client error, HTTP 400) whose `message` embeds the same code/message/location triples. The Smithy doc note asks clients not to depend on diagnostic wording, but the recorded AWS responses these checks were cut from show one exact message per condition, and the emulator's substitutes are not just differently worded — Causes 1+2 collapse two distinct AWS conditions into a single message, Causes 3-5 drop the request/state values AWS interpolates. Below, each cause names the fixed text and which parts are values taken from the request.

Cause 1 of 5: an unclosed `{% ... %}` JSONata field gets a value-echoing message instead of AWS's fixed one.
AWS: for a field whose value opens with `{%` but does not close with `%}`, one ERROR/SCHEMA_VALIDATION_FAILED diagnostic at the field's JSON pointer, message exactly `JSONata string must start with {% and end with %}` — the whole message is fixed text, with no part taken from the request (the offending value is NOT quoted into it). Recorded for `/States/F/Error`, `/States/F/Cause` and `/States/Route/Choices[0]/Condition`. On CreateStateMachine the same condition is refused with InvalidDefinition / HTTP 400 and message `Invalid State Machine Definition: '<CODE>: <message> at <location>'`, one clause per diagnostic joined by `, ` in field order (recorded: both the Fail state's Error and Cause produce their own clause).
Emulator: serves message `'{% bad' is not a JSONata expression: an expression is the whole value of the field, opened with '{%' and closed with '%}'` — its own wording, with the field's value interpolated (`'{% bad'` here is the request's value, not part of any template).
Why: a client (or CDK/CFN layer) that matches on AWS's rejection text, or a human reading the InvalidDefinition message, is told something AWS never says; the message also leaks the submitted expression, which AWS keeps out of this diagnostic.
Fix: the JSONata-field schema validation in the sfn definition validator that emits SCHEMA_VALIDATION_FAILED diagnostics (shared by ValidateStateMachineDefinition and the InvalidDefinition message builder for CreateStateMachine/UpdateStateMachine).
Traces: stepfunctions.jsonata-fail-error-and-cause-each-get-their-own-diagnostic, stepfunctions.jsonata-malformed-string-and-arguments-schema-validation-messages.

Cause 2 of 5: a plain (unwrapped) string in a JSONata-only field is reported with the unclosed-string message instead of its own.
AWS: in a `QueryLanguage: JSONata` machine, a field that accepts only a JSONata string (recorded: a Choice rule's `Condition` set to `true`) yields one ERROR/SCHEMA_VALIDATION_FAILED diagnostic at `/States/<StateName>/Choices[<i>]/Condition` with message exactly `Only JSONata strings starting with {% and ending with %} are permitted` — all fixed text. This is a DIFFERENT message from Cause 1: AWS distinguishes "not wrapped at all" from "opened but not closed".
Emulator: serves the same collapsed message as Cause 1, `'true' is not a JSONata expression: an expression is the whole value of the field, opened with '{%' and closed with '%}'` (`'true'` is the request's value).
Why: the two conditions become indistinguishable, so a client cannot tell a missing wrapper from a truncated expression, and neither message matches AWS.
Fix: same validation site as Cause 1 — it needs two distinct conditions/messages (no `{%` prefix vs. `{%` without `%}`).
Traces: stepfunctions.jsonata-malformed-string-and-arguments-schema-validation-messages.

Cause 3 of 5: DUPLICATE_VARIABLE_NAME is re-worded and its location stops at `Assign` instead of naming the variable.
AWS: assigning, inside a nested Parallel branch (or Map ItemProcessor) scope, a variable name already assigned in an enclosing scope is refused at CreateStateMachine with InvalidDefinition / HTTP 400 and message `Invalid State Machine Definition: 'DUPLICATE_VARIABLE_NAME: The variable name '<VariableName>' was already defined in a parent scope. at <location>'`, where `<VariableName>` is the Assign key from the request and `<location>` is the pointer down to that key — recorded `/States/Level1Parallel/Branches[0]/States/ReassignInner/Assign/OuterScopeVar`, i.e. `.../Assign/<VariableName>`. Fixed text: `The variable name '` … `' was already defined in a parent scope.`; variable parts: the name and the pointer, both derived from the submitted definition.
Emulator: `Invalid State Machine Definition: 'DUPLICATE_VARIABLE_NAME: Variable '<VariableName>' is already defined in an enclosing scope. at <location>'` with the location truncated at `/States/Level1Parallel/Branches[0]/States/ReassignInner/Assign` — wrong fixed text ("Variable 'X' is already defined in an enclosing scope." vs AWS's "The variable name 'X' was already defined in a parent scope.") and a location that does not identify which Assign key collided.
Why: a definition with several Assign keys gives the caller no way to find the offending variable from the location, and the message text does not match AWS.
Fix: the variable-scope (Assign) validation pass in the sfn definition validator — both the message template and the JSON pointer it reports (append the variable name).
Traces: stepfunctions.jsonata-variable-scope-nested-map-parallel-boundaries.

Cause 4 of 5: VARIABLE_COUNT_LIMIT_EXCEEDED names neither the state nor the submitted count.
AWS: a state assigning more than 50 variables yields one ERROR diagnostic with code VARIABLE_COUNT_LIMIT_EXCEEDED and message `State '<StateName>' assigned <N> variables. A state can assign a maximum of 50 variables.` — fixed text `State '`, `' assigned `, ` variables. A state can assign a maximum of 50 variables.`; variable parts: the state's name and the number of Assign keys in the request (recorded: 51 keys in state `TaskState`). Exactly 50 keys validates OK, so the quota itself is right.
Emulator: `The maximum number of variables that can be assigned in a state is 50.` — a generic sentence that names neither the state nor the count.
Why: in a multi-state definition the caller cannot tell which state overran, and text-matching clients diverge.
Fix: the Assign variable-count check in the sfn definition validator's diagnostic message template.
Traces: stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections.

Cause 5 of 5: UNDEFINED_VARIABLE messages do not name the referencing field and keep the `$` sigil.
AWS: in a JSONPath machine, each reference to an unassigned variable yields an ERROR/UNDEFINED_VARIABLE diagnostic whose message has the shape `Variable '<name>' referenced in the field '<FieldName>' ...` — fixed text `Variable '` and `' referenced in the field '`; variable parts: the variable name WITHOUT its leading `$`, and the name of the field that referenced it (recorded families: `SecondsPath`, `Variable`, `TimestampEqualsPath`, `ItemsPath`, `InputPath`, `OutputPath`, `ErrorPath`, `CausePath`, and a payload-template key `key.$`), with `location` the enclosing state/container pointer.
Emulator: `The variable '$waitSeconds' is not defined.` — its own wording, keeps the `$` in the name, and never names the referencing field.
Why: a caller cannot attribute the diagnostic to the field that referenced the variable (several fields of one state can reference different variables), and the name carries a sigil AWS strips.
Fix: the undefined-variable pass of the sfn definition validator — carry the referencing field name into the diagnostic and strip the `$` from the reported name.
Traces: stepfunctions.sfn-undefined-variable-is-error-not-warning-in-jsonpath-fields.

No open issue covers these: the nearest ones (20261127T221043Z-stepfunctions-10-causes-the-jsonata-evaluator-is-missing.md, 20261202T134007Z-stepfunctions-4-net-new-causes-the-256-kib.md) are about JSONata runtime evaluation and payload/timeout quotas, not the static validator's diagnostic wording.

## Evidence
Cause 1 — expected (AWS, recorded): diagnostics == [('ERROR','SCHEMA_VALIDATION_FAILED','/States/F/Error','JSONata string must start with {% and end with %}')]; actual (emulator): [('ERROR','SCHEMA_VALIDATION_FAILED','/States/F/Error',"'{% bad' is not a JSONata expression: an expression is the whole value of the field, opened with '{%' and closed with '%}'")]. CreateStateMachine expected InvalidDefinition/400 with message "Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: JSONata string must start with {% and end with %} at /States/F/Error, SCHEMA_VALIDATION_FAILED: JSONata string must start with {% and end with %} at /States/F/Cause'".

Cause 2 — expected: [('ERROR','SCHEMA_VALIDATION_FAILED','/States/Route/Choices[0]/Condition','Only JSONata strings starting with {% and ending with %} are permitted')]; actual: [('ERROR','SCHEMA_VALIDATION_FAILED','/States/Route/Choices[0]/Condition',"'true' is not a JSONata expression: an expression is the whole value of the field, opened with '{%' and closed with '%}'")].

Cause 3 — expected CreateStateMachine InvalidDefinition message "Invalid State Machine Definition: 'DUPLICATE_VARIABLE_NAME: The variable name 'OuterScopeVar' was already defined in a parent scope. at /States/Level1Parallel/Branches[0]/States/ReassignInner/Assign/OuterScopeVar'"; actual "Invalid State Machine Definition: 'DUPLICATE_VARIABLE_NAME: Variable 'OuterScopeVar' is already defined in an enclosing scope. at /States/Level1Parallel/Branches[0]/States/ReassignInner/Assign'" (name/pointer values come from the submitted definition; the diverging parts are the fixed sentence and the missing trailing `/<VariableName>` segment).

Cause 4 — expected diagnostic message "State 'TaskState' assigned 51 variables. A state can assign a maximum of 50 variables." (code VARIABLE_COUNT_LIMIT_EXCEEDED, 51 Assign keys submitted); actual "The maximum number of variables that can be assigned in a state is 50." The 50-key boundary case validates OK in the emulator, matching AWS.

Cause 5 — expected UNDEFINED_VARIABLE message shape "Variable '<name>' referenced in the field '<FieldName>'..." yielding (name, field, location) tuples {('waitSeconds','SecondsPath','/States/WaitState'), ('routeVar','Variable','/States/ChoiceState/Choices[0]'), ('tsVar','TimestampEqualsPath','/States/ChoiceState/Choices[1]'), ('itemsVar','ItemsPath','/States/MapState'), ('taskInput','InputPath','/States/TaskState'), ('payloadVar','key.$','/States/TaskState/Parameters/Payload'), ('taskOutput','OutputPath','/States/TaskState'), ('errVar','ErrorPath','/States/FailState'), ('causeVar','CausePath','/States/FailState')}; actual message "The variable '$waitSeconds' is not defined." — unparseable against that shape (no field name, `$` retained).

## Steps to Reproduce
All against the emulator's stepfunctions endpoint.

Cause 1: sfn validate-state-machine-definition --type STANDARD --definition '{"QueryLanguage":"JSONata","StartAt":"F","States":{"F":{"Type":"Fail","Error":"{% bad","Cause":"plain cause"}}}' → result FAIL with one SCHEMA_VALIDATION_FAILED diagnostic at /States/F/Error; compare its message with AWS's "JSONata string must start with {% and end with %}". Then create-state-machine with both Error and Cause set to unclosed expressions and compare the InvalidDefinition message (both clauses, in field order).

Cause 2: sfn validate-state-machine-definition --type STANDARD --definition '{"QueryLanguage":"JSONata","StartAt":"Route","States":{"Route":{"Type":"Choice","Choices":[{"Condition":"true","Next":"A"}],"Default":"B"},"A":{"Type":"Pass","End":true},"B":{"Type":"Pass","End":true}}}' → compare message with "Only JSONata strings starting with {% and ending with %} are permitted".

Cause 3: create-state-machine with '{"QueryLanguage":"JSONata","StartAt":"SeedOuter","States":{"SeedOuter":{"Type":"Pass","Assign":{"OuterScopeVar":"outer"},"Next":"Level1Parallel"},"Level1Parallel":{"Type":"Parallel","Branches":[{"StartAt":"ReassignInner","States":{"ReassignInner":{"Type":"Pass","Assign":{"OuterScopeVar":"inner"},"End":true}}}],"End":true}}}' → InvalidDefinition; inspect the DUPLICATE_VARIABLE_NAME sentence and whether the location ends in /Assign/OuterScopeVar.

Cause 4: sfn validate-state-machine-definition --definition '{"StartAt":"TaskState","States":{"TaskState":{"Type":"Pass","Assign":{"v0":0,...,"v50":50},"End":true}}}' (51 keys) → one VARIABLE_COUNT_LIMIT_EXCEEDED diagnostic; check that the message names the state and the submitted count.

Cause 5: sfn validate-state-machine-definition --definition with a JSONPath machine referencing unassigned variables in SecondsPath, Choice Variable, TimestampEqualsPath, ItemsPath, InputPath/OutputPath, a payload-template "key.$", ErrorPath and CausePath → nine ERROR/UNDEFINED_VARIABLE diagnostics; check each message is "Variable '<name>' referenced in the field '<FieldName>' ..." with no `$` on the name.
