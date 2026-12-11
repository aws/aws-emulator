Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.get-parameter-history-rejects-unissued-next-token ssm.get-parameters-by-path-rejects-unissued-next-token ssm.get-parameters-by-path-pagination-token-exactness ssm.parameter-history-rejects-an-unissued-token-while-issued-tokens-page-versions-in-order
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.get-parameter-history-rejects-unissued-next-token|run#11|AssertionError|assert got == ("InvalidNextToken", f"The following token is invalid: {_FORGED}."), (
Issue-Key: ssm.get-parameters-by-path-rejects-unissued-next-token|run#16|AssertionError|assert got == ("InvalidNextToken", f"The following token is invalid: {forged}."), (
Issue-Key: ssm.get-parameters-by-path-pagination-token-exactness|run#22|AssertionError|assert bad.get("Message") == expected_message, (
Issue-Key: ssm.parameter-history-rejects-an-unissued-token-while-issued-tokens-page-versions-in-order|run#25|AssertionError|assert (code, message) == want, (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: aca202aa11fb16d15d003096cda1aec10e91bec1

# ssm: InvalidNextToken refusals carry an EMPTY Message on GetParametersByPath and GetParameterHistory

> _Note: this issue was identified against the code base at commit `aca202aa11fb16d15d003096cda1aec10e91bec1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetParametersByPath

## Description
One net-new root cause, grounded in the four failing checks the suite lists under `### ssm` that are marked neither ALREADY FILED nor OWNED. Related OPEN issues that do NOT carry these checks' replay keys and therefore do not cover them: 20261209T103655Z-autoscaling-nexttoken-charset-validation-and-invalidnexttoken-contract-diverge.md (a different service's nextToken contract) and 20261206T173848Z-cloudwatch-describealarms-answers-an-unissued-garbage-nexttoken-with--r2.md (CloudWatch, and there the page is wrong rather than the message empty).

Cause 1 of 1: a NextToken the service never issued is correctly classified as InvalidNextToken, but the error is serialized with no Message at all. Failing checks: ssm.get-parameter-history-rejects-unissued-next-token, ssm.get-parameters-by-path-rejects-unissued-next-token, ssm.get-parameters-by-path-pagination-token-exactness, ssm.parameter-history-rejects-an-unissued-token-while-issued-tokens-page-versions-in-order.
AWS: Smithy (com.amazonaws.ssm) models GetParametersByPath and GetParameterHistory as @paginated {inputToken: NextToken, outputToken: NextToken, pageSize: MaxResults} and both list InvalidNextToken among their errors; shape com.amazonaws.ssm#InvalidNextToken is an @error("client") structure with httpError 400, doc "The specified token isn't valid.", and a single member `Message` targeting String. The wording is not in the model, so it is recorded behavior only: AWS answers HTTP 400 with Code `InvalidNextToken` and populates that Message member with the single-sentence form `The following token is invalid: <token>.` — fixed text `The following token is invalid: ` followed by the NextToken value copied verbatim from the request, then a trailing period. The token in the message is always the request's own value (a value from the request, never a constant); the recordings happen to show `sim2real-history-cursor-never-issued`, `sim2real-behav-not-a-real-token` and a per-run forged cursor, and those are fill-ins for that one variable, not part of the requirement.
Emulator: the status and Code are right but Message is the empty string — the replays report the refusal as `('InvalidNextToken', '')` on GetParameterHistory and GetParametersByPath, and the exactness check reports `expected message 'The following token is invalid: sim2real-behav-not-a-real-token.', got ''`. The positive legs of all four checks pass (issued tokens page the hierarchy/version history in order), so the divergence is confined to the refusal's Message.
Why: a client cannot tell WHICH cursor was rejected, and cannot distinguish a forged/expired cursor from any other InvalidNextToken condition. SDK users see `ClientError` with an empty message, every log line and alert raised from `e.response['Error']['Message']` is blank, and retry/paging logic or tests that match AWS's sentence (or extract the offending token from it) break even though the error code is correct.
Fix: the ssm GetParametersByPath and GetParameterHistory handlers' NextToken validation / the InvalidNextToken construction in the ssm service crate — the error is raised without filling its `Message` member, so the JSON error serializer emits no message. The same construction should be audited for the other ssm paginated readers that model InvalidNextToken.
Traces: the four failing check ids listed above, each of which forges a cursor the service never issued and asserts (Code, Message).

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the booted emulator, service heading `ssm` (421/468, 47 failed; the four ids below are the only ones of this cluster not marked ALREADY FILED / OWNED).

[mismatch] ssm.get-parameter-history-rejects-unissued-next-token
  AssertionError: an unissued NextToken gave ('InvalidNextToken', '')
  Expected (AWS): ('InvalidNextToken', 'The following token is invalid: <the forged token from the request>.')

[mismatch] ssm.get-parameters-by-path-rejects-unissued-next-token
  AssertionError: an unissued NextToken gave ('InvalidNextToken', '')
  Expected (AWS): ('InvalidNextToken', 'The following token is invalid: <the forged token from the request>.')

[mismatch] ssm.get-parameters-by-path-pagination-token-exactness
  AssertionError: expected message 'The following token is invalid: sim2real-behav-not-a-real-token.', got ''

[mismatch] ssm.parameter-history-rejects-an-unissued-token-while-issued-tokens-page-versions-in-order
  AssertionError: a token the service never issued should be refused; got ('InvalidNextToken', '')

HTTP status (400) and error Code (InvalidNextToken) match AWS; only the Message is absent. Smithy consulted: com.amazonaws.ssm GetParametersByPath / GetParameterHistory (errors + @paginated config) and shape InvalidNextToken (client error, httpError 400, member Message: String).

## Steps to Reproduce
1. Clone the repo and replay the behavioral suite; all four ids in trace_ids reproduce.
2. PutParameter three String parameters under one hierarchy, e.g. /<root>/alpha, /<root>/bravo, /<root>/charlie.
3. Page them with GetParametersByPath(Path="/<root>", Recursive=true, MaxResults=2) following only the NextToken values the service issues — this part already behaves.
4. Call GetParametersByPath(Path="/<root>", Recursive=true, MaxResults=2, NextToken="not-a-real-token").
5. Expected: HTTP 400, Error.Code `InvalidNextToken`, Error.Message `The following token is invalid: not-a-real-token.` Actual: Code `InvalidNextToken` with Error.Message `''`.
6. Repeat against GetParameterHistory: PutParameter the same name three times (alpha/bravo/charlie) so it has three versions, page the history with MaxResults=1, then call GetParameterHistory(Name=<name>, MaxResults=1, NextToken="never-issued-cursor") — same empty Message.
7. Re-replay the four ids in trace_ids to confirm the fix.
