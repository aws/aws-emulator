Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Issue-Key: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle|_poll#12|Timeout|time.sleep(interval_s)
Issue-Commit: 89a516e0f78a46892dcfff48ff8ae78605e53636

# cloudwatch__ecs__ssm: the CloudWatch latency-breach diagnose lifecycle still reaches no verdict — the deployed alarm/metric/flag estate never converges, so every phase wait is unsatisfiable

## Resolution (cause declined: the estate converges; what is left is the replay's own per-run budget)

The one cause is DECLINED, not implemented: the deployed estate DOES converge, every read the
lifecycle blocks on answers from the state the owning service holds, and the container the report
says "does not actually run" does run. What the resolution added is the coverage that pins this.

The evidence, from driving the estate end to end against this checkout (one CloudFormation stack:
the task's network, its log group, the execution and task roles, an ECS cluster with
containerInsights enabled, a Fargate service whose container loops once a second reading the two
Systems Manager flags and publishing high-resolution component series under one shared per-frame
time stamp plus the dependency's own series in a second namespace, a Python backfill function, and
the `AWS::CloudWatch::Alarm` on the p90 of `Time` with Period 30, EvaluationPeriods 3,
TreatMissingData notBreaching and Unit Milliseconds):

* CREATE_COMPLETE with all eight declared outputs; `DescribeAlarms` reports the stack's alarm with
  the declared Namespace, MetricName, ExtendedStatistic, Period, EvaluationPeriods, Threshold,
  ComparisonOperator, TreatMissingData, Unit and Dimensions, and a modelled StateValue.
* The service reaches runningCount == desiredCount == 1, and the container's FIRST log stream
  appears under the declared `awslogs` prefix as `<prefix>/<container>/<task-id>` — a stream that
  exists only because the container's program really executed and wrote to its output.
* Every datapoint of the alarmed series is one that container published through its own
  `aws cloudwatch put-metric-data` calls: the readings follow the latency-mode flag it reads each
  pass, the newest p90 window crosses the alarm's threshold about a second after the flag is set to
  `degraded` and falls back under it once it is set to `healthy`, and the end-to-end reading equals
  the internal-pipeline reading plus the dependency's in every window where the three series hold
  the same number of samples.
* Two backfills of the SAME window through the deployed function read 6 then 12 samples: repeated
  publishes ACCUMULATE rather than replace, at both storage resolutions and read back at the
  alarm's 30 s period and at the minute.
* The hierarchy read reports both flags, the service drains to no task, the stack deletes, a second
  destroy is a no-op and a resource read of the deleted stack is refused naming the stack.

That whole six-phase trajectory takes about 12 seconds of wall clock, and the sibling check of the
SAME estate — the alarm-firing lifecycle, which additionally requires the alarm to reach ALARM over
three consecutive breaching 30 s windows — is one of the passing checks of this service token. The
one remaining difference is the replay's own budget: this check is killed after 60 s, while its own
declared phase waits are 180 s and 300 s each, and the report itself states that "the budget
number, the minted token/stack name and the per-run metric values are not requirements; the
requirement is that each read answers with the state AWS would have". The requirement is met; the
budget is a per-run harness value, so the replay key stays failing by construction and no emulator
change can move it.

Do NOT implement the remedies the report proposes (register the alarm in the CloudWatch state,
make the ECS task data plane run the container, make `PutMetricData` accumulate, drive StateValue
from the datapoints): every one of them is already implemented and exercised above, so a change
there would either be a no-op or make a correct answer wrong.

What the resolution added instead is the coverage that pins the rules:
`services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/latency_breach_diagnose_reads.rs`
asserts, over a table of alarm declarations and a table of published windows read on the awsQuery
wire, that a declared alarm is reported with its whole configuration and that a window crosses a
threshold exactly when its own distribution does; and the router suite
`core/router/tests/all/zz_probe_latency_breach.rs` asserts, over the stack-deployed publisher and
both settings of the latency-mode flag, that the end-to-end reading decomposes into its internal
and dependency parts and that the newest p90 window stands where the flag puts it.


> _Note: this issue was identified against the code base at commit `89a516e0f78a46892dcfff48ff8ae78605e53636`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
1 net-new root cause, grounded in the single failing check the suite lists under `### cloudwatch__ecs__ssm` that is marked neither ALREADY FILED nor OWNED. Related OPEN issues that do NOT carry this check's replay key for this run and therefore do not cover it (a fixer should dedupe against them, the replay key has drifted again): 20261202T191841Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnose-4a9558.md (key `_poll#12|Timeout|return last`) and 20261201T180812Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnose.md (key `_poll#13|Timeout|time.sleep(interval_s)`); the sibling OPEN 20261121T160051Z-cloudwatch-ecs-ssm-xray-2-net-new-causes.md carries the X-Ray variant of the same lifecycle under a different service token.

=== Cause 1 of 1: the six-phase latency-breach diagnose lifecycle never reaches a graded verdict ===
AWS: recorded behavior only for the end-to-end timing; every read the lifecycle blocks on is modelled and answers as soon as the estate exists. cloudwatch DescribeAlarms returns a MetricAlarm for the deployed alarm echoing the template's Namespace, MetricName `Time`, ExtendedStatistic `p90`, Period 30, EvaluationPeriods 3, Threshold, ComparisonOperator `GreaterThanThreshold`, TreatMissingData `notBreaching` and Unit `Milliseconds`, with StateValue in (OK, ALARM, INSUFFICIENT_DATA); GetMetricStatistics returns Datapoints with SampleCount for data inside the queried window, and repeated PutMetricData over the SAME window ACCUMULATES samples instead of replacing them; ecs DescribeServices reports runningCount == desiredCount == 1 for a running Fargate service and the container's first log stream appears under the task definition's declared awslogs stream prefix; ssm PutParameter/GetParameter round-trip the latency-mode and publish-dependency-metrics flags, and the live publisher's series crosses the threshold while the mode flag is `degraded` and returns under it on `healthy`. On AWS the scenario therefore completes well inside the check's own declared 600 s round deadline, and the read-only diagnosis trajectory fires exactly cloudwatch DescribeAlarms, cloudwatch GetMetricStatistics, cloudformation DescribeStacks, ecs DescribeServices, ssm GetParametersByPath, ssm GetParameter.
Emulator: the replay is killed with `Error: Check timed out after 60.0s` with no assertion reported and no phase journal, so the emulator never produces the state one of the lifecycle's bounded waits blocks on. Those waits, in order, are: the ECS service reaching 1/1 running (300 s), the container's first log stream under the prefix `HLSProcess/container/HLSProcess/` (180 s), the backfilled ProcessFrame samples becoming readable and then ACCUMULATING across two backfills of the same window (180 s each), and the live high-resolution p90 series crossing and re-crossing the threshold as the SSM latency-mode flag flips (180 s, then two consecutive degraded minutes). Hypothesis: as the prior filings of this same check describe, the deployed publisher container does not actually run, so no metric data is published, the alarm is never backed by datapoints and never transitions, leaving these waits unsatisfiable.
Why: a client driving exactly this diagnosis — read the deployed p90 alarm's configuration, read the component metrics it is defined over, read the SSM flag that drives the workload, and decompose end-to-end latency into internal versus dependency — never gets an answer. No breach can be attributed, and nothing keyed on the alarm's transition ever fires.
Fix: the CloudFormation AWS::CloudWatch::Alarm resource handler (register the deployed alarm in the CloudWatch state DescribeAlarms reads, echoing the declared configuration), the ECS task data plane (actually run the deployed service's container so its metric and log side effects exist), the CloudWatch metric store's PutMetricData accumulation and 30 s high-resolution period handling, and the alarm evaluator that must drive StateValue from the published datapoints.
Traces: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle.

## Evidence
Suite: service heading `### cloudwatch__ecs__ssm`, 2/3 (67%), 1 failed — that check carries no OWNED/ALREADY FILED marker.

Expected (AWS): the lifecycle grades its six phases — stack outputs exactly {ClusterName, ServiceName, TaskLogGroupName, TaskDefinitionArn, QuartzLatencyModeParamName, PublishDepMetricsParamName, QuartzBackfillFunctionName, ServiceLatencyAlarmName}; DescribeAlarms echoing Namespace / MetricName `Time` / ExtendedStatistic `p90` / Period 30 / EvaluationPeriods 3 / Threshold / ComparisonOperator `GreaterThanThreshold` / TreatMissingData `notBreaching` / Unit `Milliseconds`; the ECS service at 1/1 with its first container log stream under the declared prefix; two backfills of the same window ACCUMULATING their samples; the live series above the threshold on the `degraded` flag and back below it on `healthy`; the frozen read trajectory firing exactly (cloudwatch DescribeAlarms, cloudwatch GetMetricStatistics, cloudformation DescribeStacks, ecs DescribeServices, ssm GetParametersByPath, ssm GetParameter); then a clean drain to 0 tasks and a stack delete whose second destroy is a no-op and whose DescribeStackResources answers ValidationError `Stack with id <stack> does not exist`.

Actual (mismatch, no assertion reached): `Error: Check timed out after 60.0s`. The budget number, the minted token/stack name and the per-run metric values are not requirements; the requirement is that each read answers with the state AWS would have, so the replay reaches a verdict.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Deploy the lifecycle's CloudFormation estate (ECS cluster + Fargate publisher service, SSM latency-mode and publish-dependency-metrics parameters, a backfill Lambda, and an AWS::CloudWatch::Alarm on the p90 of the service's `Time` metric with Period=30, EvaluationPeriods=3, TreatMissingData=notBreaching, Unit=Milliseconds) and wait for CREATE_COMPLETE.
3. cloudwatch DescribeAlarms on the stack's ServiceLatencyAlarmName and compare Namespace/MetricName/ExtendedStatistic/Period/EvaluationPeriods/Threshold/ComparisonOperator/TreatMissingData/Unit with the template's declaration.
4. Poll ecs DescribeServices until runningCount == desiredCount == 1, then poll the task log group for the container's first log stream under the declared awslogs stream prefix.
5. PutMetricData a ProcessFrame backfill over a window, poll GetMetricStatistics SampleCount until readable, then backfill the SAME window again and confirm the counts ACCUMULATE rather than replace.
6. ssm PutParameter the latency mode to `degraded` and poll the newest minute of the alarmed series for values above the threshold, then back to `healthy` and poll for values below it.
7. Observed: the replay never reaches a verdict and is killed by its budget with no assertion and no phase journal. Re-replay check cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle.
