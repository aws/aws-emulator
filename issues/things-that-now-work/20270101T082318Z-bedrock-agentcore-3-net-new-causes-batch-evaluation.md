Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.batch-evaluation-cloudwatch-time-range-kept-through-completion bedrock-agentcore.batch-evaluation-scores-each-discovered-session-with-each-evaluator bedrock-agentcore.batch-evaluation-time-range-end-excludes-later-sessions bedrock-agentcore.batch-evaluation-time-range-ending-before-it-starts-rejected bedrock-agentcore.stop-batch-evaluation-after-it-completes-on-its-own-rejected bedrock-agentcore.start-batch-evaluation-duplicate-name-both-succeed
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.batch-evaluation-cloudwatch-time-range-kept-through-completion|_settle#13|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: bedrock-agentcore.batch-evaluation-scores-each-discovered-session-with-each-evaluator|_wait#21|AssertionError|raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {value!r}")
Issue-Key: bedrock-agentcore.batch-evaluation-time-range-end-excludes-later-sessions|_poll#21|AssertionError|raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {value!r}")
Issue-Key: bedrock-agentcore.batch-evaluation-time-range-ending-before-it-starts-rejected|_settle#19|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: bedrock-agentcore.stop-batch-evaluation-after-it-completes-on-its-own-rejected|_settle#12|AssertionError|raise AssertionError(f"the job still reads {job['status']!r} after {budget_s:.0f} s")
Issue-Key: bedrock-agentcore.start-batch-evaluation-duplicate-name-both-succeed|run#13|AssertionError|assert len(successes) == 2, f"expected both concurrent starts to succeed, got {outcomes}"
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: fab85612ca9c90684859394b59d3ec37d18f426e

# bedrock-agentcore: 3 net-new causes — batch-evaluation jobs never leave PENDING even after their evaluators have scored, a stopped job never settles STOPPED, and StartBatchEvaluation refuses a duplicate batchEvaluationName

> _Note: this issue was identified against the code base at commit `fab85612ca9c90684859394b59d3ec37d18f426e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBatchEvaluation

## Description
Three independent root causes in the bedrock-agentcore batch-evaluation surface, each grounded in failing behavioral checks. A fixer must close ALL THREE before submitting.

=== Cause 1 of 3: a batch-evaluation job accepted by StartBatchEvaluation never advances out of PENDING, even when its evaluators have demonstrably already scored the discovered sessions. Failing check ids for this cause: bedrock-agentcore.batch-evaluation-scores-each-discovered-session-with-each-evaluator, bedrock-agentcore.batch-evaluation-time-range-end-excludes-later-sessions, bedrock-agentcore.batch-evaluation-cloudwatch-time-range-kept-through-completion, bedrock-agentcore.batch-evaluation-time-range-ending-before-it-starts-rejected.

AWS: Smithy (com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore) — StartBatchEvaluation is @http(POST /evaluations/batch-evaluate, code 202) @idempotent and answers a required `status` targeting BatchEvaluationStatus; GetBatchEvaluation is @http(GET /evaluations/batch-evaluate/{batchEvaluationId}, code 200) @readonly and answers the same required `status`, plus `evaluationResults` (EvaluationJobResults: numberOfSessionsCompleted / numberOfSessionsInProgress / numberOfSessionsFailed / totalNumberOfSessions / numberOfSessionsIgnored / evaluatorSummaries), `updatedAt` and `errorDetails`. BatchEvaluationStatus carries PENDING, IN_PROGRESS, COMPLETED, COMPLETED_WITH_ERRORS, FAILED, STOPPING, STOPPED, DELETING. A started job therefore advances PENDING -> IN_PROGRESS -> a terminal status (COMPLETED / COMPLETED_WITH_ERRORS / FAILED / STOPPED); the session counters move as the dataSourceConfig.cloudWatchLogs sessions selected by filterConfig (sessionIds / serviceNames / logGroupNames / timeRange) are read and scored, and evaluationResults is consistent with the status it is served beside. A job whose window selects no session still settles terminal with the counters describing that. The scoring itself is recorded behavior only; the status progression, the counters and their mutual consistency are modeled output members.

Emulator: GetBatchEvaluation answers 200 with status 'PENDING' on every poll for the job's whole life, and the payload it serves is internally inconsistent with that status: for a two-session source it answers totalNumberOfSessions 2 with evaluatorSummaries ALREADY filled for both named evaluators (per-evaluator statistics.averageScore present, totalEvaluated 2, totalFailed 0) while numberOfSessionsCompleted / numberOfSessionsInProgress / numberOfSessionsFailed / numberOfSessionsIgnored all stay 0 and `updatedAt` is never served. The evaluators have clearly run, but the job record's status is never advanced off PENDING and the counters are never maintained, so no poll loop can ever observe IN_PROGRESS or a terminal status. The same PENDING-forever answer is served for a filterConfig.timeRange-narrowed job, for an empty window, and for the ordered-window job of the inverted-timeRange check (whose refusal half — 400 ValidationException 'timeRange.startTime must be before timeRange.endTime' — passes).

Why: a client that starts a batch evaluation and polls GetBatchEvaluation for a terminal status hangs forever; it never learns a job finished, never sees the counters that tell it how many sessions were scored or ignored, and cannot distinguish 'still queued' from 'finished'. Worse, a client that reads evaluationResults.evaluatorSummaries alongside status sees scores for sessions the counters claim were never completed.

Why this is net-new: the open issues 20261226T154215Z-bedrock-agentcore-a-cloudwatch-logs-sourced-batch-evaluation.md, 20261224T221200Z-bedrock-agentcore-cloudwatch-a-timerange-filtered-cloudwatch-logs--r2.md, 20261227T101955Z-bedrock-agentcore-cloudwatch-a-reserved-namespace-control-batch.md and 20270101T044406Z-bedrock-agentcore-logs-a-cloudwatch-logs-sourced-batch.md describe the same shape of defect for OTHER replay keys (the cloudwatch- and logs-joined checks); none of them carries the four check ids listed above, so those checks stay unowned until this issue is closed against them. This issue additionally records the counters-vs-evaluatorSummaries inconsistency, which those issues do not (they report all-zero results).

Fix: the batch-evaluation job driver behind StartBatchEvaluation/GetBatchEvaluation in the bedrock-agentcore service — the state that holds a job must advance it off PENDING through IN_PROGRESS to a terminal status in bounded time, maintain evaluationResults (the session counters, not only evaluatorSummaries) and updatedAt as the selected sessions are scored, and keep the counters consistent with the status and the summaries served beside them.

Traces: the four check ids above; each only polls GetBatchEvaluation for a terminal status (and, for the timeRange checks, compares the window echoed back and the sessions selected by it).

=== Cause 2 of 3: a batch evaluation stopped while it is still PENDING is accepted, reads 'STOPPING', and never settles 'STOPPED'. Failing check id for this cause: bedrock-agentcore.stop-batch-evaluation-after-it-completes-on-its-own-rejected.

AWS: Smithy — StopBatchEvaluation is @http(POST /evaluations/batch-evaluate/{batchEvaluationId}/stop, code 202) and answers a required `status` targeting BatchEvaluationStatus, with ConflictException (httpError 409) modeled for a job that can no longer be stopped. STOPPING is a transitional value of that enum, never a resting one: an accepted stop drives the job to the terminal STOPPED within a bounded window, after which GetBatchEvaluation reports 'STOPPED' and a further StopBatchEvaluation is refused 409 ConflictException with that error class's fixed text ('Failed to update the resource as a concurrent request modified the resource. Retry the request after the other request has completed.').

Emulator: StopBatchEvaluation on a PENDING job is accepted (202, echoing the batchEvaluationId) and GetBatchEvaluation then answers 200 with status 'STOPPING' on every subsequent read — the job is never driven to 'STOPPED'. Hypothesis: the same missing job driver as Cause 1 — the stop writes the transitional status but nothing advances it, so STOPPING is a resting state here.

Why: a client that stops a job and waits for STOPPED before deleting it or reclaiming its name never terminates, and the documented post-stop behavior (the terminal status, then the 409 conflict on a repeat stop) is unreachable.

Fix: the StopBatchEvaluation path of the same job state machine in the bedrock-agentcore service — an accepted stop must converge STOPPING -> STOPPED in bounded time, and a stop on an already-terminal job must answer 409 ConflictException with that error class's wording.

Traces: bedrock-agentcore.stop-batch-evaluation-after-it-completes-on-its-own-rejected (the stop itself is accepted and echoes the right id; the failure is that the control job reads 'STOPPING' on every poll instead of settling 'STOPPED').

=== Cause 3 of 3: StartBatchEvaluation enforces uniqueness on batchEvaluationName and refuses the second of two concurrent starts with ConflictException, where AWS creates a second independent job. Failing check id for this cause: bedrock-agentcore.start-batch-evaluation-duplicate-name-both-succeed.

AWS: Smithy — StartBatchEvaluation's `batchEvaluationName` is a required BatchEvaluationName (@pattern ^[a-zA-Z][a-zA-Z0-9_]{0,47}$) and carries NO uniqueness trait; idempotency is expressed only through the separate @idempotencyToken `clientToken` member (ClientToken, length 33-256). Two starts that reuse one batchEvaluationName and supply NO clientToken are therefore two distinct creations: each answers 202 with its own required batchEvaluationId (pattern ^[a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}$) and batchEvaluationArn, and GetBatchEvaluation reads each id back reporting the same batchEvaluationName. ConflictException (409) is modeled for concurrent modification of one resource, not for a reused name. Recorded behavior only for the absence of the name conflict; the members and traits above are modeled.

Emulator: of two concurrent StartBatchEvaluation calls sharing one batchEvaluationName and no clientToken, one succeeds and the other is refused with error code ConflictException — outcomes [('error', 'ConflictException'), ('ok', '<id>')]. Only one job exists, so the second caller's evaluation is silently never created.

Why: a client that derives its job name from a workload (a pipeline stage, a dataset, a tenant) and starts several evaluations under it gets one arbitrary start refused 409 with no retry that can ever succeed, and code that treats ConflictException as 'already done, reuse the existing job' reads a job it did not configure. Name-based refusal also makes clientToken-based idempotency undetectable.

Fix: the StartBatchEvaluation handler's pre-store validation in the bedrock-agentcore service — drop the batchEvaluationName uniqueness check, mint a fresh batchEvaluationId/Arn per accepted start, and keep ConflictException for the concurrent-modification case only; idempotent replay must key on clientToken, not on the name.

Traces: bedrock-agentcore.start-batch-evaluation-duplicate-name-both-succeed (two concurrent starts under one name, then GetBatchEvaluation on each returned id).

## Evidence
Cause 1 — bedrock-agentcore.batch-evaluation-scores-each-discovered-session-with-each-evaluator (and the three timeRange checks)
Expected (AWS): GetBatchEvaluation eventually answers 200 with status in {COMPLETED, COMPLETED_WITH_ERRORS, FAILED, STOPPED}, with evaluationResults whose counters account for every session selected by dataSourceConfig.cloudWatchLogs/filterConfig and whose evaluatorSummaries agree with those counters, plus updatedAt.
Actual (emulator): GetBatchEvaluation answers 200 with status 'PENDING' on every poll until the budget is exhausted:
  AssertionError: the batch evaluation finishing not reached; last read {... 'status': 'PENDING', 'evaluators': [{'evaluatorId': 'Builtin.Helpfulness'}, {'evaluatorId': 'Builtin.GoalSuccessRate'}], 'evaluationResults': {'numberOfSessionsCompleted': 0, 'numberOfSessionsInProgress': 0, 'numberOfSessionsFailed': 0, 'totalNumberOfSessions': 2, 'numberOfSessionsIgnored': 0, 'evaluatorSummaries': [{'evaluatorId': 'Builtin.Helpfulness', 'statistics': {'averageScore': 1.0}, 'totalEvaluated': 2, 'totalFailed': 0}, ...]}}
  (check_bedrock_agentcore_batch_evaluation_scores_each_discovered_session_with_each_evaluator.py line 178 -> _wait line 53)
Note the inconsistency: totalEvaluated 2 per evaluator beside numberOfSessionsCompleted 0 and status 'PENDING'. The same PENDING answer for the timeRange-narrowed job:
  AssertionError: the cut batch evaluation finishing not reached; last read {... 'status': 'PENDING', 'dataSourceConfig': {'cloudWatchLogs': {... 'filterConfig': {'timeRange': {'startTime': ..., 'endTime': ...}}}}, 'evaluationResults': {'numberOfSessionsCompleted': 0, ..., 'totalNumberOfSessions': 1, ...}}
  (check_bedrock_agentcore_batch_evaluation_time_range_end_excludes_later_sessions.py line 180 -> _poll line 50)
  AssertionError: batch evaluation still 'PENDING' (check_bedrock_agentcore_batch_evaluation_cloudwatch_time_range_kept_through_completion.py line 135 -> _settle line 76; check_bedrock_agentcore_batch_evaluation_time_range_ending_before_it_starts_rejected.py line 156 -> _settle line 72)
Passing in the same checks (so not part of this cause): StartBatchEvaluation mints a batchEvaluationId matching the model pattern, echoes back batchEvaluationName/evaluators/dataSourceConfig/outputConfig and the exact filterConfig.timeRange it was given, and refuses an inverted window with 400 ValidationException 'timeRange.startTime must be before timeRange.endTime' while creating no job. (The ids, names, timestamps and the one-run averageScore above are per-run values, not requirements.)

Cause 2 — bedrock-agentcore.stop-batch-evaluation-after-it-completes-on-its-own-rejected
Expected (AWS): after StopBatchEvaluation(batchEvaluationId=<pending job>) answers 202, GetBatchEvaluation reports 'STOPPING' only transiently and then 'STOPPED'.
Actual (emulator): GetBatchEvaluation answers 200 with status 'STOPPING' on every poll.
  AssertionError: the job still reads 'STOPPING' (check_bedrock_agentcore_stop_batch_evaluation_after_it_completes_on_its_own_rejected.py line 89 -> _settle line 63)
Passing in the same check: the stop is accepted and its response names the same batchEvaluationId. Unreached because of the stall: the COMPLETED-then-stop refusal (409 ConflictException with 'Failed to update the resource as a concurrent request modified the resource. Retry the request after the other request has completed.' — fixed text, no variable part) and the post-delete 404 ResourceNotFoundException ('Failed to retrieve the resource because it doesn't exist. Retry the request with a different resource identifier.').

Cause 3 — bedrock-agentcore.start-batch-evaluation-duplicate-name-both-succeed
Expected (AWS): both concurrent StartBatchEvaluation calls sharing one batchEvaluationName and no clientToken answer 202 with two distinct batchEvaluationIds, and GetBatchEvaluation on each id reports that shared batchEvaluationName.
Actual (emulator): one start is refused with error code ConflictException.
  AssertionError: expected both concurrent starts to succeed, got [('error', 'ConflictException'), ('ok', 'simrealbe0439fe6fb85a4432a0e6f08c8cfd6df-0a11c00001')]
  (check_bedrock_agentcore_start_batch_evaluation_duplicate_name_both_succeed.py, run)

## Steps to Reproduce
Cause 1:
1. logs CreateLogGroup for a span log group (optionally write agent session spans into it).
2. bedrock-agentcore StartBatchEvaluation(batchEvaluationName=<name>, evaluators=[{'evaluatorId':'Builtin.Helpfulness'},{'evaluatorId':'Builtin.GoalSuccessRate'}], dataSourceConfig={'cloudWatchLogs':{'serviceNames':[<service>],'logGroupNames':[<group>]}} (optionally with filterConfig.timeRange), outputConfig={'cloudWatchConfig':{...}}).
3. Poll GetBatchEvaluation(batchEvaluationId=<returned id>).
   Expected: status moves off PENDING and settles COMPLETED (or another terminal value), with evaluationResults counters accounting for the selected sessions and updatedAt present.
   Actual: status stays 'PENDING' forever; the counters stay 0 while evaluatorSummaries already report totalEvaluated>0; updatedAt is never served.

Cause 2:
1. StartBatchEvaluation as above against a log group with no spans.
2. StopBatchEvaluation(batchEvaluationId=<id>) immediately, while the job is PENDING — it answers 202.
3. Poll GetBatchEvaluation(batchEvaluationId=<id>).
   Expected: 'STOPPING' briefly, then 'STOPPED'; a second StopBatchEvaluation on a terminal job is refused 409 ConflictException.
   Actual: 'STOPPING' on every read, indefinitely.

Cause 3:
1. logs CreateLogGroup for a source group.
2. From two threads at once, call StartBatchEvaluation with the SAME batchEvaluationName (matching ^[a-zA-Z][a-zA-Z0-9_]{0,47}$), the same dataSourceConfig/evaluators, and NO clientToken.
   Expected: both answer 202 with distinct batchEvaluationIds; GetBatchEvaluation on each reports the shared batchEvaluationName.
   Actual: one call is refused with 409 ConflictException and only one job is created.
