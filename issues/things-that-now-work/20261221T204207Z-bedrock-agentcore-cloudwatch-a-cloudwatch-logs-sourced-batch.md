Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__cloudwatch.batch-evaluation-filter-matching-no-logged-session-publishes-no-metrics bedrock-agentcore__cloudwatch.batch-evaluation-session-ids-filter-publishes-metrics-only-for-listed-sessions bedrock-agentcore__cloudwatch.batch-evaluation-ground-truth-scores-reach-own-metrics-namespace-per-label bedrock-agentcore__cloudwatch.batch-evaluation-aws-prefixed-metrics-namespace-rejected
Issue-Key: bedrock-agentcore__cloudwatch.batch-evaluation-filter-matching-no-logged-session-publishes-no-metrics|_poll#17|AssertionError|raise AssertionError(f"{label} not reached within {limit_s:.0f}s; last result {got!r}")
Issue-Key: bedrock-agentcore__cloudwatch.batch-evaluation-session-ids-filter-publishes-metrics-only-for-listed-sessions|_poll#19|AssertionError|raise AssertionError(f"{label} not reached within {limit_s:.0f}s; last result {got!r}")
Issue-Key: bedrock-agentcore__cloudwatch.batch-evaluation-ground-truth-scores-reach-own-metrics-namespace-per-label|_wait_for#23|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last answer {answer!r}")
Issue-Key: bedrock-agentcore__cloudwatch.batch-evaluation-aws-prefixed-metrics-namespace-rejected|_retry#28|AssertionError|raise AssertionError(f"{what}: not within {timeout_s:.0f}s; last {got!r}")
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 854e795800d59204974f83fe0339ca1339833c9d

# bedrock-agentcore__cloudwatch: a CloudWatch-Logs-sourced batch evaluation never leaves PENDING, and a COMPLETED job publishes no evaluator-score datapoint to its metricsNamespace (2 causes)

> _Note: this issue was identified against the code base at commit `854e795800d59204974f83fe0339ca1339833c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBatchEvaluation

## Description
Two net-new root causes on the bedrock-agentcore batch-evaluation surface where it meets CloudWatch metrics. Neither is carried by an open issue's replay key: the related open issues 20261221T074008Z-bedrock-agentcore-cloudwatch-a-completed-batch-evaluation-reports.md (its Cause 1 was the GetBatchEvaluation evaluatorSummaries KeyError on the very check that now fails one step later, at the metric read) and 20261221T035201Z-bedrock-agentcore-logs-3-net-new-batch-evaluation.md (a Builtin.TrajectoryExactOrderMatch job never leaving PENDING, observed over a logs-only pairing) describe the same surface at an earlier state, but the four failing checks below are not owned by either, so they are filed here rather than assumed covered.

Cause 1 of 2: a batch evaluation whose dataSourceConfig.cloudWatchLogs names log groups and service names — with or without filterConfig.sessionIds — never leaves status PENDING and never discovers a single session.
AWS: Smithy (com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore) — StartBatchEvaluation answers HTTP 202 with a required `status` of shape BatchEvaluationStatus, whose values are PENDING, IN_PROGRESS, COMPLETED, COMPLETED_WITH_ERRORS, FAILED, STOPPING, STOPPED, DELETING; GetBatchEvaluation (GET /evaluations/batch-evaluate/{batchEvaluationId}, 200) returns `evaluationResults` of shape EvaluationJobResults, documented as "Aggregated results from a batch evaluation, including session completion counts and evaluator score summaries", with numberOfSessionsCompleted/InProgress/Failed/Ignored and totalNumberOfSessions. CloudWatchFilterConfig.sessionIds is documented as "A list of specific session IDs to evaluate. If specified, only these sessions are included in the evaluation." Recorded behavior: a started job reads the named log groups, narrows to the sessions selected by filterConfig (listed session ids, or none when the filter matches nothing), scores each selected session with each evaluator, counts them into evaluationResults, and settles in a terminal status (COMPLETED here) — including the degenerate case where the filter matches no logged session, which still settles terminal with totalNumberOfSessions 0.
Emulator: GetBatchEvaluation keeps answering HTTP 200 with status 'PENDING' and evaluationResults {numberOfSessionsCompleted 0, numberOfSessionsInProgress 0, numberOfSessionsFailed 0, totalNumberOfSessions 0, numberOfSessionsIgnored 0} indefinitely; no transition to IN_PROGRESS or to any terminal status is ever observed, for any of the three checks below, each of which polls to its own budget. (The job ids, ARNs, names, log-group names and namespace suffixes in the recorded answers are per-run values; the invariant is the stuck PENDING state with zero sessions. The harness reported an already-exhausted wall-clock budget for these three replays — the polls ran against a negative remaining budget — so a fixer should re-replay all three ids to confirm the fix; the zero-session PENDING answer is consistent across all three and across the sibling check of the same shape in issue 20261221T074008Z.)
Why: a client that starts a batch evaluation and polls GetBatchEvaluation for completion — exactly the documented workflow — hangs forever. No evaluation is ever scored, no session counter advances, no result log stream is written, and nothing downstream (CloudWatch metrics, alarms, ground-truth comparison) ever receives data. Even the negative case a caller must be able to distinguish (filter matched no session) is indistinguishable from "still running".
Fix: the batch-evaluation job engine behind StartBatchEvaluation/GetBatchEvaluation — session discovery from the CloudWatch Logs source (serviceNames + logGroupNames, narrowed by filterConfig.sessionIds), the status progression PENDING -> IN_PROGRESS -> terminal, and the EvaluationJobResults counters it must maintain — plus whatever state the GetBatchEvaluation handler reads that status from.
Traces: bedrock-agentcore__cloudwatch.batch-evaluation-filter-matching-no-logged-session-publishes-no-metrics, bedrock-agentcore__cloudwatch.batch-evaluation-session-ids-filter-publishes-metrics-only-for-listed-sessions, bedrock-agentcore__cloudwatch.batch-evaluation-ground-truth-scores-reach-own-metrics-namespace-per-label.

Cause 2 of 2: a batch evaluation that does reach COMPLETED publishes no evaluator-score datapoint into the CloudWatch metrics namespace named by outputConfig.cloudWatchConfig.metricsNamespace.
AWS: Smithy — CloudWatchOutputConfig.metricsNamespace is documented as "The CloudWatch metrics namespace where evaluation result metrics are published. If you omit this value, the service publishes metrics to Bedrock-AgentCore/Evaluations. This value can't begin with AWS/". Recorded behavior: a completed job publishes one datapoint per evaluator into that namespace under a metric named for the evaluator (here Builtin.Helpfulness), dimensioned by the evaluated service name and the evaluation job, so ListMetrics/GetMetricData over the namespace return that series with the score; the published value equals the job's own aggregate (evaluationResults.evaluatorSummaries[*].statistics.averageScore).
Emulator: the AWS/-prefixed-namespace refusal that this check also asserts behaves, and the control job is accepted and reaches COMPLETED, but the configured namespace stays empty: polling CloudWatch for a Builtin.Helpfulness datapoint in the custom namespace returns an empty result list for the whole budget — the emulator never writes any metric for the job.
Why: the documented contract that evaluation results are observable as CloudWatch metrics is broken. A client that builds a dashboard or an alarm on the evaluation namespace, or that reconciles the published datapoint against the job's own average score, sees nothing at all and cannot tell an unpublished metric from a zero score.
Fix: the batch-evaluation job engine's CloudWatch metric publication step — the per-evaluator PutMetricData into outputConfig.cloudWatchConfig.metricsNamespace (defaulting to Bedrock-AgentCore/Evaluations when the member is omitted) performed as sessions are scored.
Traces: bedrock-agentcore__cloudwatch.batch-evaluation-aws-prefixed-metrics-namespace-rejected.

## Evidence
Cause 1 — replay of bedrock-agentcore__cloudwatch.batch-evaluation-filter-matching-no-logged-session-publishes-no-metrics:

  File "check_bedrock_agentcore__cloudwatch_batch_evaluation_filter_matching_no_logged_session_publishes_no_metrics.py", line 188, in evaluate
    return _poll(lambda: agc.get_batch_evaluation(batchEvaluationId=job_id), ...)
  AssertionError: the absent batch evaluation terminal not reached within -91s; last result {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'batchEvaluationId': '<job>', 'status': 'PENDING', 'evaluators': [{'evaluatorId': 'Builtin.TrajectoryExactOrderMatch'}], 'dataSourceConfig': {'cloudWatchLogs': {'serviceNames': ['<service>'], 'logGroupNames': ['<source group>'], 'filterConfig': {'sessionIds': ['<session>']}}}, 'outputConfig': {'cloudWatchConfig': {'logGroupName': '<results group>', 'logStreamName': 'run-<job>', 'metricsNamespace': '<own namespace>', 'resultDestination': 'DEDICATED_LOG_GROUP'}}, 'evaluationResults': {'numberOfSessionsCompleted': 0, 'numberOfSessionsInProgress': 0, 'numberOfSessionsFailed': 0, 'totalNumberOfSessions': 0, 'numberOfSessionsIgnored': 0}}

replay of bedrock-agentcore__cloudwatch.batch-evaluation-session-ids-filter-publishes-metrics-only-for-listed-sessions:

  AssertionError: the listed batch evaluation terminal not reached within -91s; last result {... 'status': 'PENDING', 'dataSourceConfig': {'cloudWatchLogs': {... 'filterConfig': {'sessionIds': ['<session a>', '<session b>']}}}, 'evaluationResults': {'numberOfSessionsCompleted': 0, 'numberOfSessionsInProgress': 0, 'numberOfSessionsFailed': 0, 'totalNumberOfSessions': 0, 'numberOfSessionsIgnored': 0}}

replay of bedrock-agentcore__cloudwatch.batch-evaluation-ground-truth-scores-reach-own-metrics-namespace-per-label:

  AssertionError: the batch evaluation to reach a terminal status did not happen within -61s; last answer {... 'status': 'PENDING', 'evaluators': [{'evaluatorId': 'Builtin.TrajectoryExactOrderMatch'}], 'evaluationResults': {'numberOfSessionsCompleted': 0, 'numberOfSessionsInProgress': 0, 'numberOfSessionsFailed': 0, 'totalNumberOfSessions': 0, 'numberOfSessionsIgnored': 0}}

Expected (AWS): GetBatchEvaluation reports status advancing out of PENDING and settling in a terminal BatchEvaluationStatus (COMPLETED here), with totalNumberOfSessions equal to the number of sessions the filter selected (0 for the no-match job, 2 for the two listed session ids) and numberOfSessionsCompleted matching. Actual (emulator): status stays 'PENDING' with all five EvaluationJobResults counters 0, for the whole poll budget, on all three jobs. The job ids/ARNs, names, generated log-group names, session ids, timestamps and namespace suffixes above are per-run values and are not part of the requirement.

Cause 2 — replay of bedrock-agentcore__cloudwatch.batch-evaluation-aws-prefixed-metrics-namespace-rejected:

  File "check_bedrock_agentcore__cloudwatch_batch_evaluation_aws_prefixed_metrics_namespace_rejected.py", line 84, in run
    published = _retry(lambda: _scores(cloudwatch, custom_ns, service, opened), bool, ...)
  AssertionError: a Builtin.Helpfulness datapoint in Evaluations/<namespace>: not within 5s; last []

The check reached that line, so the AWS/-prefixed StartBatchEvaluation was refused (ValidationException, "metricsNamespace must not use the reserved 'AWS/' prefix.", no job left behind), the control job with a custom namespace was accepted and read back COMPLETED, and the echoed outputConfig.cloudWatchConfig.metricsNamespace matched what was submitted. Expected (AWS): CloudWatch holds at least one datapoint for the evaluator metric Builtin.Helpfulness in that namespace, dimensioned by the evaluated service, with a value equal to the job's own evaluatorSummaries average score. Actual (emulator): the namespace is empty — the metric read returns [] for the whole budget. The namespace suffix and service name are per-run values; the requirement is that a completed job publishes the evaluator's score into the namespace it was configured with.

## Steps to Reproduce
Cause 1:
1. CreateLogGroup for a trace-source group and a results group; CreateLogStream and PutLogEvents with OpenTelemetry GenAI spans (invoke_agent plus execute_tool children) carrying service.name and session.id, and wait until a Logs Insights query returns them.
2. StartBatchEvaluation with evaluators=[{evaluatorId:'Builtin.TrajectoryExactOrderMatch'}], dataSourceConfig.cloudWatchLogs={serviceNames:[<service>], logGroupNames:[<source group>], filterConfig:{sessionIds:[...]}} and outputConfig.cloudWatchConfig={logGroupName:<results group>, metricsNamespace:'<own>/<suffix>'} — once with session ids that exist in the logs, once with a session id that appears in no log event.
3. Poll GetBatchEvaluation on each returned batchEvaluationId: both stay status 'PENDING' with all five evaluationResults counters at 0 and never reach IN_PROGRESS or any terminal status.

Cause 2:
1. CreateLogGroup/CreateLogStream/PutLogEvents with one OpenTelemetry GenAI invoke_agent span carrying service.name, session.id, gen_ai.task.input and gen_ai.task.output.
2. StartBatchEvaluation with outputConfig.cloudWatchConfig.metricsNamespace='AWS/<name>' — correctly refused with ValidationException.
3. Repeat the request with metricsNamespace='Evaluations/<name>' and poll GetBatchEvaluation until it reads 'COMPLETED'.
4. Call cloudwatch ListMetrics / GetMetricStatistics over namespace 'Evaluations/<name>' for metric 'Builtin.Helpfulness': no metric and no datapoint ever appears.
