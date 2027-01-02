Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-function-scaling-config-published-version
Issue-Step: task#15
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-function-scaling-config-published-version lambda-onyx-traj-filter-criteria-fix-attempt-on-the-stream-mapping
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|GetFunctionScalingConfig|2xx->2xx|$.RequestedFunctionScalingConfig
Issue-Key: lambda|GetFunctionScalingConfig|2xx->2xx|$
Issue-Key: lambda|UpdateEventSourceMapping|2xx->2xx|$.FilterCriteria
Issue-Key: lambda|GetEventSourceMapping|2xx->2xx|$.FilterCriteria
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 828ec297093f83c93e4c484249a94c6234ea0655

# lambda: GetFunctionScalingConfig and event-source-mapping reads echo members AWS omits (4 causes)

> _Note: this issue was identified against the code base at commit `828ec297093f83c93e4c484249a94c6234ea0655`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFunctionScalingConfig

## Description
Four net-new causes from the wire replay of trace set simparity-wire-aws-v1, all under the `lambda` service token, none marked ALREADY FILED (empty stub_path) and none OWNED (empty owned_by) by the replay report. They share one fault: an optional structure member that AWS leaves ABSENT because the thing it reports is not outstanding is instead serialized by the emulator, mirrored from the applied/stored value or as an empty husk. In each case the HTTP status and every other member match — the extra member is the whole divergence. A fixer must close ALL FOUR before submitting.

Cause 1 of 4: GetFunctionScalingConfig reports a RequestedFunctionScalingConfig for a published version AWS reports none for.
AWS:      Smithy (services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json): GetFunctionScalingConfig is GET /2025-11-30/functions/{FunctionName}/function-scaling-config?Qualifier=, success 200, output GetFunctionScalingConfigResponse{FunctionArn, AppliedFunctionScalingConfig, RequestedFunctionScalingConfig} with all three members optional and both config members targeting FunctionScalingConfig{MinExecutionEnvironments, MaxExecutionEnvironments}. Recorded behavior: at this point of the fixture AWS answers 200 with AppliedFunctionScalingConfig populated and RequestedFunctionScalingConfig ABSENT — the member reports an outstanding request, not a copy of what is in force.
Emulator: 200 whose RequestedFunctionScalingConfig is present and equal to the applied configuration ({"MinExecutionEnvironments": 3} in this recording — that number is the fixture's value, not part of the requirement), where the recording has no member at all.
Why:      presence of RequestedFunctionScalingConfig is how a client distinguishes "a scaling change is still pending" from "the version is settled". Against the emulator a settled version always looks like it has an outstanding request, so drift displays report a pending change forever and any code that branches on the member takes the pending path.
Fix:      the GetFunctionScalingConfig handler/serializer and the function-scaling-config state it reads — emit RequestedFunctionScalingConfig only while a requested configuration has not yet been applied, never mirrored from the applied configuration.
Traces:   lambda-function-scaling-config-published-version#task#15.

Cause 2 of 4: an applied scaling request is never cleared, so the settle poll never terminates.
AWS:      same operation and shapes as cause 1; PutFunctionScalingConfig is PUT on the same URI with success 202 and output {FunctionState}. Recorded behavior: after PutFunctionScalingConfig on the published version, AWS converges to a 200 whose AppliedFunctionScalingConfig holds the requested minimum/maximum and whose RequestedFunctionScalingConfig is ABSENT — the request is consumed when it comes into force.
Emulator: the response converges to AppliedFunctionScalingConfig equal to the requested values but keeps RequestedFunctionScalingConfig set to those same values; the fixture polled 19 times across the 180 s cap and the member was present on every read.
Why:      every settle loop written against AWS ("poll GetFunctionScalingConfig until RequestedFunctionScalingConfig is gone") hangs against the emulator even though the change already applied, so a deploy or waiter blocks until its own budget kills it.
Fix:      the PutFunctionScalingConfig -> applied promotion in the function-scaling-config state: drop the requested configuration when it is promoted to applied instead of leaving both populated.
Traces:   lambda-function-scaling-config-published-version#task#18.

Cause 3 of 4: UpdateEventSourceMapping answers with an empty FilterCriteria where AWS omits the member.
AWS:      Smithy: UpdateEventSourceMapping is PUT /2015-03-31/event-source-mappings/{UUID}, success 202, output EventSourceMappingConfiguration whose FilterCriteria member targets FilterCriteria{Filters: FilterList} and is optional (there is no @required and no minimum on FilterList). Recorded behavior: when the update leaves the mapping with no filters (the fixture's attempt to fix the filter criteria of a stream mapping), AWS answers 202 with NO FilterCriteria member at all — an empty filter set is reported by the member's absence.
Emulator: 202 whose FilterCriteria is present as {"Filters": []}. Status 202 and every other member of the configuration match.
Why:      a client reads FilterCriteria to decide whether a mapping is filtered. Against the emulator every unfiltered mapping looks like it carries a filter object, so "is this mapping filtered?" (`'FilterCriteria' in response`) answers yes for a mapping with no filters, and a client that round-trips the response back into UpdateEventSourceMapping now sends a filter structure AWS never reported.
Fix:      the EventSourceMappingConfiguration serializer shared by the event-source-mapping handlers (and the update path that stores the cleared criteria): an empty filter set must be stored/serialized as an absent FilterCriteria, not as a structure holding an empty Filters list.
Traces:   lambda-onyx-traj-filter-criteria-fix-attempt-on-the-stream-mapping#task#11.

Cause 4 of 4: GetEventSourceMapping reads the same empty FilterCriteria back.
AWS:      Smithy: GetEventSourceMapping, success 200, same EventSourceMappingConfiguration output shape. Recorded behavior: the read-back of the mapping updated in cause 3 answers 200 with no FilterCriteria member.
Emulator: 200 with FilterCriteria = {"Filters": []}. This is the persisted side of cause 3 and is its own cluster: it must be re-verified separately, because a fix that only corrects the update response would still read back the empty husk.
Why:      as cause 3 — the stored state, not just one response, reports an unfiltered mapping as filtered.
Fix:      the event-source-mapping state's representation of "no filters" plus the GetEventSourceMapping serializer that renders it.
Traces:   lambda-onyx-traj-filter-criteria-fix-attempt-on-the-stream-mapping#task#12.

Related (none of these cover the causes above — the replay report marks all four clusters with an empty owned_by, so closing any of them does not re-replay these steps): the open issue 20261224T064208Z-lambda-4-net-new-wire-causes-deletefunction-answers.md describes the same two scaling-config leftovers as its causes 2 and 3 from an earlier sweep of this corpus, and the open behavioral issue 20261224T102734Z-lambda-getfunctionscalingconfig-never-drops-requestedfunctionscalingconfig-once-the-request.md describes cause 2 from a behavioral check; the open issue 20261223T092349Z-lambda-getfunctionscalingconfig-omits-requestedfunctionscalingconfig-so-a-version-with.md asserts the OPPOSITE (that a service-managed default should appear in RequestedFunctionScalingConfig) and must be reconciled against the recorded wire behavior in the same state transition.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 342 fixtures, 3501 steps, 3453 passed, 48 mismatched, 0 errored, 0 blocked, score 98.6%, emulator_up=true, bootstrap_signal=false, 24 divergence clusters. lambda is reported bootstrapped (get_bootstrap_status pending list is empty).

Cause 1 — fixture lambda-function-scaling-config-published-version, step task#15, operation GetFunctionScalingConfig, verdict mismatch:
  divergence_key service=lambda|GetFunctionScalingConfig|status=200->200|keys=$.RequestedFunctionScalingConfig
  expected_status 200, actual_status 200.
  detail: "$.RequestedFunctionScalingConfig: type_mismatch (expected None, got {'MinExecutionEnvironments': 3})".

Cause 2 — fixture lambda-function-scaling-config-published-version, step task#18, operation GetFunctionScalingConfig, verdict mismatch:
  divergence_key service=lambda|GetFunctionScalingConfig|status=200->200|keys=$,$.RequestedFunctionScalingConfig
  detail: "$: poll capped at 180s (expected {'AppliedFunctionScalingConfig': {'MaxExecutionEnvironments': 2, 'MinExecutionEnvironments': 1}, 'FunctionArn': 'arn:aws:lambda:<region>:<account>:function:<fn>:1', 'RequestedFunctionScalingConfig': None}, got {'FunctionArn': ..., 'AppliedFunctionScalingConfig': {'MinExecutionEnvironments': 1, 'MaxExecutionEnvironments': 2}, 'RequestedFunctionScalingConfig': {'MinExecutionEnvironments': 1, 'MaxExecutionEnvironments': 2}})"; "$.RequestedFunctionScalingConfig: poll: still present after 19 attempt(s)". The function ARN, account and Region in that body are per-run values and not part of the requirement; the leftover member is.

Cause 3 — fixture lambda-onyx-traj-filter-criteria-fix-attempt-on-the-stream-mapping, step task#11, operation UpdateEventSourceMapping, verdict mismatch:
  divergence_key service=lambda|UpdateEventSourceMapping|status=202->202|keys=$.FilterCriteria
  expected_status 202, actual_status 202. detail: "$.FilterCriteria: type_mismatch (expected None, got {'Filters': []})".

Cause 4 — fixture lambda-onyx-traj-filter-criteria-fix-attempt-on-the-stream-mapping, step task#12, operation GetEventSourceMapping, verdict mismatch:
  divergence_key service=lambda|GetEventSourceMapping|status=200->200|keys=$.FilterCriteria
  expected_status 200, actual_status 200. detail: "$.FilterCriteria: type_mismatch (expected None, got {'Filters': []})".

Model consulted: services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json — GetFunctionScalingConfig GET /2025-11-30/functions/{FunctionName}/function-scaling-config (200, output {FunctionArn, AppliedFunctionScalingConfig, RequestedFunctionScalingConfig}, all optional), PutFunctionScalingConfig PUT same URI (202, output {FunctionState}), UpdateEventSourceMapping PUT /2015-03-31/event-source-mappings/{UUID} (202, output EventSourceMappingConfiguration), FilterCriteria = structure{Filters: FilterList} with no required member and no list minimum.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout, point an SDK/botocore client at it, and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: create a Managed-Instances function on a capacity provider, PublishVersion, then GET /2025-11-30/functions/<name>/function-scaling-config?Qualifier=<version> (fixture lambda-function-scaling-config-published-version, step task#15). Observe RequestedFunctionScalingConfig present and equal to the applied configuration; the recording carries no such member.
3. Cause 2: PutFunctionScalingConfig on that published version, then poll GetFunctionScalingConfig until the request applies (same fixture, step task#18). Observe AppliedFunctionScalingConfig converge to the requested values while RequestedFunctionScalingConfig stays populated for the whole 180 s / 19-attempt poll; AWS drops it once applied.
4. Cause 3: on a stream event-source mapping, PUT /2015-03-31/event-source-mappings/<uuid> clearing the filter criteria (fixture lambda-onyx-traj-filter-criteria-fix-attempt-on-the-stream-mapping, step task#11). Observe 202 with FilterCriteria = {"Filters": []}; AWS answers 202 with no FilterCriteria member.
5. Cause 4: GET /2015-03-31/event-source-mappings/<uuid> (same fixture, step task#12). Observe the same empty FilterCriteria read back; AWS omits the member.
6. Re-replay lambda-function-scaling-config-published-version#task#15 and #task#18 and lambda-onyx-traj-filter-criteria-fix-attempt-on-the-stream-mapping#task#11 and #task#12; all four must pass.
