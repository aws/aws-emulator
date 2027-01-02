Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-evaluate-span-missing-content-refuses-every-targeted-trace
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-evaluate-span-missing-content-refuses-every-targeted-trace bedrock-agentcore-evaluate-two-traces-each-refused
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|Evaluate|2xx->2xx|$.evaluationResults[*].errorMessage
Issue-Key: bedrock-agentcore|Evaluate|2xx->2xx|$.evaluationResults[*]
Issue-Related: 20261127T220709Z-bedrock-agentcore-evaluate-rating-and-the-default-browser-viewport-remain.md
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 13ff10aa4b0ef200ee0ba3fded07dcf35e4df0e6

# Evaluate misreports incomplete span data: the LogEventMissingException refusal is replaced by NoJudgeModelAvailable or names the wrong span

> _Note: this issue was identified against the code base at commit `13ff10aa4b0ef200ee0ba3fded07dcf35e4df0e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Evaluate

## Description
THREE net-new causes, all in the same place: the completeness test `Evaluate` applies to the spans a unit is rated over (`SpanContent::carries_log_event`) counts a span as carrying its corresponding log event when AWS does not, so the incomplete-span-data refusal is either not produced at all or is produced about the wrong span. They are reported together because one edit to that predicate closes all three; each must be closed and re-replayed separately.

All three are on a 200 response: `Evaluate` reports per-unit failure IN BAND, as `evaluationResults[i].errorCode` / `.errorMessage` (Smithy: `Evaluate` POST /evaluations/evaluate/{evaluatorId}, output `evaluationResults` required, `EvaluationResultContent`; `EvaluationErrorCode` is a bare string shape, so the code spellings below are recorded behavior only).

Cause 1 of 3: a span that records nothing of what happened inside it is treated as complete, so the unit reports that nothing judged it instead of refusing the span data.
AWS: for a unit whose own span data is incomplete — a span present in `evaluationInput.sessionSpans` with no corresponding log event — the result element carries `errorCode: "LogEventMissingException"` and `errorMessage` "Session span data is incomplete. Span with ID: <spanId> and name: <spanName> is missing a corresponding log event. Please retry the request with the complete span data". Everything outside `<spanId>` and `<spanName>` is that message's FIXED text; the two variable parts are the id and the `name` of the offending span, taken verbatim from the submitted span data (recorded behavior only — the model states no code or message text for `EvaluationResultContent.errorCode`/`errorMessage`).
Emulator: the same 200, same `evaluatorArn`/`evaluatorId`/`evaluatorName` and same `context.spanContext`, but `errorCode: "NoJudgeModelAvailable"` with `errorMessage` "No judge model runs in this emulator, so evaluator <evaluatorId> rated nothing for this <level> context." — i.e. it fell through to the no-judge-model branch because it decided the unit's spans were all complete.
Why: `NoJudgeModelAvailable` is not an AWS error code at all. A client that submits span data missing a log event is told the service simply could not rate it, instead of being told WHICH span to resubmit, so the documented remediation (retry with the complete span data) is unreachable and the emulator-only code leaks onto the wire where a modeled-service string belongs.
Fix: the span-completeness predicate feeding the refusal branch of the Evaluate handler — `SpanContent::carries_log_event` and the content extraction that fills it (`span_content`, the REQUEST/RESPONSE/TOOL_NAME attribute sets and the attached-log-record `other` half); one of those signals fires on span data AWS does not accept as a log event, so `incomplete_span` returns None and `reported` falls through to the no-judge-model branch.
Traces: bedrock-agentcore-evaluate-span-missing-content-refuses-every-targeted-trace#task#2.

Cause 2 of 3: the same substitution on the SECOND element of a multi-unit response, so a request evaluating several targeted units gets a partly wrong result list.
AWS: one `EvaluationResultContent` per evaluated unit, in the order the units were asked for; the element for a unit whose span data is incomplete carries `LogEventMissingException` and the incomplete-span-data message above, keeping the unit's own `context.spanContext` (sessionId + traceId).
Emulator: `evaluationResults[1]` carries the correct evaluator identity and `spanContext` but again `errorCode: NoJudgeModelAvailable` and the no-judge-model sentence in place of the refusal — reported by the replay as the element being simultaneously `missing` and `extra` because the whole element differs.
Why: a client iterating the result list cannot distinguish a unit it must resubmit from one the service merely did not rate, and per-unit error handling keyed on `LogEventMissingException` never triggers for any unit beyond the first.
Fix: same predicate as cause 1, applied per unit in `reported`; verify it is evaluated over each unit's own spans (`Unit::spans`) and not short-circuited after the first unit.
Traces: bedrock-agentcore-evaluate-span-missing-content-refuses-every-targeted-trace#task#3 (also bedrock-agentcore-evaluate-two-traces-each-refused#task#1).

Cause 3 of 3: where the refusal IS produced, it names the wrong span — a later span of the unit instead of the first one missing its log event.
AWS: the message names the span of that unit that is missing its log event; with several spans in the unit it is the FIRST one in trace order (the span a client has to resubmit first). The id and the name in the sentence are the request's own values for that span.
Emulator: `errorCode` is right (`LogEventMissingException`) but `errorMessage` names a different span of the same unit — the fixture's first-turn span is accepted as complete, so the scan reaches the next incomplete span and templates ITS id and name into the sentence (recorded: expected the span whose name is the agent's first turn, got the one whose name is its second turn).
Why: the message is a requirement, and its variable parts are the identity of the span to resubmit. A client told the wrong span resubmits the wrong span data and the evaluation fails again, with nothing in the response pointing at the real gap.
Fix: same predicate as cause 1 — with `carries_log_event` corrected, `incomplete_span`'s first-in-trace-order scan (spans are already sorted by `(start, at)`) selects the right span; no change to the message template itself, whose fixed text and substitution are already correct.
Traces: bedrock-agentcore-evaluate-two-traces-each-refused#task#2.

Relation to open issues: 20261127T220709Z-bedrock-agentcore-evaluate-rating-and-the-default-browser-viewport-remain.md owns the DIFFERENT, blocked cause that a COMPLETE trace carries no rating (`label`/`value`/`explanation`/`tokenUsage` absent, `NoJudgeModelAvailable` present) — it explicitly records the refusal path and the evaluate-two-traces-each-refused unit as passing, so the three causes above are net-new and not covered by it. 20261230T142917Z-bedrock-agentcore-5-net-new-causes-batch-evaluation.md covers batch evaluation jobs, not this synchronous surface.

## Evidence
Replay of simparity-wire-aws-v1 (688 steps, 663 passed, score 96.4%), bedrock-agentcore, operation Evaluate, expected 200 / actual 200 in every cause:

Cause 1 — bedrock-agentcore-evaluate-span-missing-content-refuses-every-targeted-trace#task#2:
  $.evaluationResults[0].errorCode: expected 'LogEventMissingException', got 'NoJudgeModelAvailable'
  $.evaluationResults[0].errorMessage: expected 'Session span data is incomplete. Span with ID: a7b6c5d4e3f20118 and name: invoke_agent OrdersDesk is missing a corresponding log event. Please retry the request with the complete span data', got 'No judge model runs in this emulator, so evaluator Builtin.Helpfulness rated nothing for this trace context.'
  (The id a7b6c5d4e3f20118 and the name 'invoke_agent OrdersDesk' are that recording's request values filling the template, not part of it.)

Cause 2 — bedrock-agentcore-evaluate-span-missing-content-refuses-every-targeted-trace#task#3 (cluster also covers bedrock-agentcore-evaluate-two-traces-each-refused#task#1):
  $.evaluationResults[1]: reported both 'missing' and 'extra'. Expected element: {evaluatorId/evaluatorName 'Builtin.Helpfulness', evaluatorArn 'arn:aws:bedrock-agentcore:::evaluator/Builtin.Helpfulness', context.spanContext{sessionId, traceId}, errorCode 'LogEventMissingException', errorMessage '<incomplete-span-data sentence>'}. Actual element: identical evaluator identity and spanContext, errorCode 'NoJudgeModelAvailable', errorMessage 'No judge model runs in this emulator, so evaluator Builtin.Helpfulness rated nothing for this trace context.'

Cause 3 — bedrock-agentcore-evaluate-two-traces-each-refused#task#2:
  $.evaluationResults[0].errorMessage: expected '... Span with ID: b7ad6b7169203331 and name: ledger_agent.first_turn is missing a corresponding log event. ...', got '... Span with ID: c3f2a1e0d9b8a796 and name: ledger_agent.second_turn is missing a corresponding log event. ...'. errorCode matches; only the substituted span identity differs, and both spans belong to the same submitted unit.

No cluster in this replay carried a stub_path, and none of the three carried an owned_by.

## Steps to Reproduce
1. Replay simparity-wire-aws-v1 against the emulator (the clone it is built from).
2. Cause 1: fixture bedrock-agentcore-evaluate-span-missing-content-refuses-every-targeted-trace, step task#2 — POST /evaluations/evaluate/Builtin.Helpfulness with a targeted trace one of whose submitted session spans records none of its own content. Expect evaluationResults[0].errorCode 'LogEventMissingException' with the incomplete-span-data sentence naming that span; observe 'NoJudgeModelAvailable' and the no-judge-model sentence.
3. Cause 2: same fixture, step task#3 (and bedrock-agentcore-evaluate-two-traces-each-refused step task#1) — a request evaluating two targeted units. Expect evaluationResults[1] to carry the LogEventMissingException refusal for the second unit; observe NoJudgeModelAvailable on that element.
4. Cause 3: fixture bedrock-agentcore-evaluate-two-traces-each-refused, step task#2 — a unit with several spans of which the earliest is missing its log event. Expect the message to name the earliest incomplete span in trace order; observe it naming a later span of the same unit.
