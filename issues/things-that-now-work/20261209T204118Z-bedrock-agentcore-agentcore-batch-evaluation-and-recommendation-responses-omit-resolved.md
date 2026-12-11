Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-batch-evaluation-start-list-delete
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-batch-evaluation-start-list-delete bedrock-agentcore-batch-evaluation-stopped-then-stop-refused bedrock-agentcore-recommendation-client-token-reuse-conflict system-prompt-recommendation-from-inline-session
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|StartBatchEvaluation|2xx->2xx|$.createdAt
Issue-Key: bedrock-agentcore|StartBatchEvaluation|2xx->2xx|$.outputConfig.cloudWatchConfig.logStreamName
Issue-Key: bedrock-agentcore|StartBatchEvaluation|2xx->2xx|$.outputConfig.cloudWatchConfig.metricsNamespace
Issue-Key: bedrock-agentcore|GetBatchEvaluation|2xx->2xx|$.createdAt
Issue-Key: bedrock-agentcore|GetBatchEvaluation|2xx->2xx|$.evaluationResults
Issue-Key: bedrock-agentcore|GetBatchEvaluation|2xx->2xx|$.outputConfig.cloudWatchConfig.logStreamName
Issue-Key: bedrock-agentcore|GetBatchEvaluation|2xx->2xx|$.outputConfig.cloudWatchConfig.metricsNamespace
Issue-Key: bedrock-agentcore|GetBatchEvaluation|2xx->2xx|$.updatedAt
Issue-Key: bedrock-agentcore|StartBatchEvaluation|2xx->2xx|$.outputConfig
Issue-Key: bedrock-agentcore|GetBatchEvaluation|2xx->2xx|$.outputConfig
Issue-Key: bedrock-agentcore|GetRecommendation|2xx->2xx|$.recommendationResult
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# AgentCore batch evaluation and recommendation responses omit resolved outputConfig, results and date-time timestamps (5 causes)

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBatchEvaluation

## Description
5 causes. Four are batch-evaluation responses that do not report the output configuration the service resolved (nor the job's result counters), and all four also serialize @timestampFormat("date-time") members as epoch numbers; the fifth is GetRecommendation never populating recommendationResult. Statuses match throughout (202/200), so these are body-shaping defects.

Shared AWS facts: Smithy StartBatchEvaluationResponse.createdAt and GetBatchEvaluationResponse.createdAt/updatedAt are Timestamps with @timestampFormat("date-time"), so AWS emits ISO-8601 date-time STRINGS, not epoch numbers. Both responses carry `outputConfig` (OutputConfig) and GetBatchEvaluation also carries `evaluationResults` (EvaluationJobResults). The recording shows AWS resolving the CloudWatch output configuration server-side: metricsNamespace is the fixed constant 'Bedrock-AgentCore/Evaluations', resultDestination 'DEDICATED_LOG_GROUP', logGroupName '/aws/bedrock-agentcore/evaluations/batch-evaluations/results/default' and logStreamName 'run-' + the generated batchEvaluationId (fixed text 'run-' plus the id from state — NOT the stream name the request supplied). A related open issue for the other service, 20261209T100707Z-bedrock-agentcore-control-online-evaluation-config-results-log-group-name-omits.md, covers the control-plane log-group path only; 20261209T100707Z-bedrock-agentcore-control-timestamps-modeled-timestampformat-date-time-are-emitted-as.md states the date-time rule for bedrock-agentcore-control. Neither carries the replay keys below.

Cause 1 of 5: StartBatchEvaluation does not resolve the CloudWatch output config and emits createdAt as a number.
AWS: outputConfig.cloudWatchConfig.metricsNamespace = 'Bedrock-AgentCore/Evaluations'; logStreamName = 'run-<batchEvaluationId>' even when the request named a different stream; createdAt is an ISO-8601 date-time string.
Emulator: 202 with metricsNamespace absent, logStreamName echoed verbatim from the request, and createdAt an epoch float.
Why: a client that reads the response to find where results will be written looks in the wrong log stream and has no metrics namespace at all; an SDK deserializing a date-time member from a number fails or yields a nonsense instant.
Fix: the StartBatchEvaluation handler must resolve and store the full output configuration at start time, and its response serializer must use the date-time timestamp encoder.
Traces: bedrock-agentcore-batch-evaluation-start-list-delete#task#3.

Cause 2 of 5: GetBatchEvaluation omits evaluationResults and the same output-config members.
AWS: GetBatchEvaluation returns evaluationResults with totalNumberOfSessions / numberOfSessionsCompleted / numberOfSessionsFailed / numberOfSessionsIgnored / numberOfSessionsInProgress (all 0 for a job with no sessions yet — the counters come from job state), the resolved outputConfig with metricsNamespace and logStreamName 'run-<batchEvaluationId>', and createdAt/updatedAt as ISO-8601 date-time strings.
Emulator: 200 with $.evaluationResults absent, metricsNamespace absent, logStreamName the request's literal value, and both timestamps epoch floats.
Why: progress polling is impossible — a client watching the counters to decide when a batch is done sees no counters at all.
Fix: batch-evaluation state must hold the per-job session counters, and the GetBatchEvaluation projection must emit evaluationResults and the resolved outputConfig.
Traces: bedrock-agentcore-batch-evaluation-start-list-delete#task#4.

Cause 3 of 5: StartBatchEvaluation omits outputConfig entirely when the request supplies none.
AWS: with no outputConfig in the request AWS still returns the DEFAULT resolved one: cloudWatchConfig {logGroupName '/aws/bedrock-agentcore/evaluations/batch-evaluations/results/default', logStreamName 'run-<batchEvaluationId>', metricsNamespace 'Bedrock-AgentCore/Evaluations', resultDestination 'DEDICATED_LOG_GROUP'}; createdAt as a date-time string.
Emulator: 202 with $.outputConfig missing altogether and createdAt an epoch float.
Why: the caller is never told where the service decided to write results, so nothing can find the output of a default-configured batch.
Fix: the StartBatchEvaluation handler's default-output-config resolution (apply the service defaults instead of leaving the member unset).
Traces: bedrock-agentcore-batch-evaluation-stopped-then-stop-refused#task#2.

Cause 4 of 5: GetBatchEvaluation omits the defaulted outputConfig on read.
AWS: the same resolved default outputConfig is returned on read, with createdAt/updatedAt as date-time strings.
Emulator: 200 with $.outputConfig missing and both timestamps epoch floats, so re-reading the job does not repair the omission.
Fix: the GetBatchEvaluation projection over stored job state (same resolution as cause 3).
Traces: bedrock-agentcore-batch-evaluation-stopped-then-stop-refused#task#4.

Cause 5 of 5: GetRecommendation never returns recommendationResult.
AWS: Smithy: GetRecommendationResponse.recommendationResult targets RecommendationResult. For a completed SYSTEM_PROMPT_RECOMMENDATION the recording shows recommendationResult.systemPromptRecommendationResult with both `explanation` and `recommendedSystemPrompt` populated (their text is model-generated, so only their presence is a requirement).
Emulator: 200 with $.recommendationResult absent, so the job reports completion but carries no recommendation.
Why: the whole point of the operation — reading the recommended system prompt — is unavailable; a client that dereferences recommendationResult after seeing a terminal status gets nothing.
Fix: the recommendation job state/handler must store and project the produced result into GetRecommendation's response.
Traces: bedrock-agentcore-recommendation-client-token-reuse-conflict#task#4 (cluster also covers system-prompt-recommendation-from-inline-session#task#2).

## Evidence
Replay of simparity-wire-aws-v1:
- StartBatchEvaluation 202->202: "$.outputConfig.cloudWatchConfig.metricsNamespace: missing (expected 'Bedrock-AgentCore/Evaluations', got None)"; "$.outputConfig.cloudWatchConfig.logStreamName: value_mismatch (expected 'run-{{batch_id}}', got 'helpfulness-results')"; "$.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1796847788.0539935)".
- GetBatchEvaluation 200->200: "$.evaluationResults: missing (expected {'numberOfSessionsCompleted': 0, 'numberOfSessionsFailed': 0, 'numberOfSessionsIgnored': 0, 'numberOfSessionsInProgress': 0, 'totalNumberOfSessions': 0}, got None)"; logStreamName expected 'run-sim2real_probe_agbe_92ef2f3ad5-9601500001'; metricsNamespace missing; createdAt/updatedAt epoch floats.
- StartBatchEvaluation 202->202 (second fixture): "$.outputConfig: missing (expected {'cloudWatchConfig': {'logGroupName': '/aws/bedrock-agentcore/evaluations/batch-evaluations/results/default', 'logStreamName': 'run-<id>', 'metricsNamespace': 'Bedrock-AgentCore/Evaluations', 'resultDestination': 'DEDICATED_LOG_GROUP'}}, got None)".
- GetBatchEvaluation 200->200 (second fixture): same outputConfig omission plus createdAt/updatedAt.
- GetRecommendation 200->200: "$.recommendationResult: missing (expected {'systemPromptRecommendationResult': {'explanation': '<shaped-not-asserted>', 'recommendedSystemPrompt': '<shaped-not-asserted>'}}, got None)".

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay bedrock-agentcore-batch-evaluation-start-list-delete steps task#3 and task#4: metricsNamespace absent, logStreamName echoed from the request instead of 'run-<batchEvaluationId>', evaluationResults absent, createdAt/updatedAt epoch numbers.
3. Replay bedrock-agentcore-batch-evaluation-stopped-then-stop-refused steps task#2 and task#4: $.outputConfig is absent entirely.
4. Replay bedrock-agentcore-recommendation-client-token-reuse-conflict step task#4: $.recommendationResult is absent on a completed recommendation.
