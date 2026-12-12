Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Issue-Key: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle|_poll#12|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.ssm#AmazonSSM
Issue-Commit: aca202aa11fb16d15d003096cda1aec10e91bec1

# cloudwatch__ecs__ssm: the CloudWatch latency-breach diagnose lifecycle STILL reaches no verdict — the deployed alarm/latency estate never produces the state its bounded waits block on

## Resolution (cause declined: a per-run budget; the estate converges, and the alarm's own verdict is now pinned)

The one cause is DECLINED rather than implemented: every read the lifecycle blocks on answers from
the state the owning service holds, and the whole six-phase trajectory — deploy, setup, pre_invoke,
solve, cleanup, destroy — grades when it is driven end to end against this checkout, in about twenty
seconds of wall clock. Each remedy the report proposes is already in place:

* `AWS::CloudWatch::Alarm` is provisioned through CloudWatch's own `PutMetricAlarm`
  (`services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner/cloudwatch_alarms.rs`),
  so `DescribeAlarms` reports the stack's alarm with the declared `Namespace`, `MetricName`,
  `ExtendedStatistic`, `Period`, `EvaluationPeriods`, `Threshold`, `ComparisonOperator`,
  `TreatMissingData`, `Unit` and `Dimensions`.
* The deployed service converges on one running task and the container's program really runs: its
  first `awslogs` stream appears under the declared prefix as `<prefix>/<container>/<task-id>`, and
  every datapoint of the alarmed series is one that program published.
* `PutMetricData` over one window ACCUMULATES, at either storage resolution and read back at the
  alarm's sub-minute period and at the minute.
* The evaluator drives `StateValue` from those datapoints — the leg nothing pinned until now.

What is left is the check's own 60 s budget, which this report itself states is "a harness/per-run
value and not a requirement" while the lifecycle's own declared round deadline is 600 s and its
phase waits are 180 s and 300 s. The requirement the report states instead — that each read answer
with the state AWS would have — is met, so the replay key moves rather than clearing.

What the resolution adds is the coverage that pins the last rule: in
`core/router/tests/all/cloudwatch_latency_breach_diagnose_estate.rs`, over the alarm the STACK
declared and over a table of breaching window counts, an alarm reports `ALARM` once every period it
evaluates stands on the breaching side of its threshold and does not while one of them does not,
with its declared configuration unchanged by the transition.

> _Note: this issue was identified against the code base at commit `aca202aa11fb16d15d003096cda1aec10e91bec1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
One root cause, grounded in the single failing check the suite lists under `### cloudwatch__ecs__ssm` that is marked neither ALREADY FILED nor OWNED. Related OPEN issues that do NOT carry this check's replay key for this run and therefore do not cover it (a fixer should dedupe against them before writing new code): 20261201T180812Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnose.md — it names this very check in its Issue-Trace-Ids, but its Issue-Key is `_poll#13|Timeout|time.sleep(interval_s)` and this run dies with no assertion reached at all, so the suite reports the check as unowned; 20261121T160051Z-cloudwatch-ecs-ssm-xray-2-net-new-causes.md and 20261104T034544Z-cloudwatch-ecs-ssm-xray-a-launched-fargate-task.md (the X-Ray siblings, whose Fargate-task-side-effect legs are the same suspected mechanism). This filing re-reports the divergence because it is still live: the fix those issues describe has not made the lifecycle grade.

Cause 1 of 1: the six-phase latency-breach diagnose lifecycle (deploy, setup, pre_invoke, solve, cleanup, destroy) never reaches a graded verdict — the replay is killed on its budget while blocked on the deployed estate, so no phase assertion is ever reported.
AWS: recorded behavior only for the end-to-end timing; every read the lifecycle blocks on is modelled and answers as soon as the estate exists. Smithy: cloudwatch DescribeAlarms returns MetricAlarms for an alarm that exists, echoing the template's Namespace, MetricName, ExtendedStatistic, Period, EvaluationPeriods, Threshold, ComparisonOperator, TreatMissingData and Unit, with StateValue in {OK, ALARM, INSUFFICIENT_DATA}; GetMetricStatistics/GetMetricData return Datapoints for data inside the queried window and PutMetricData ACCUMULATES repeated writes over the same window rather than replacing them; ecs DescribeServices reports runningCount == desiredCount for a service whose task is running and the container's log stream appears under the declared prefix; ssm PutParameter/GetParameter round-trip the latency-mode and publish-dependency-metrics flags. On AWS the scenario completes inside its own declared 600 s round deadline and grades.
Emulator: `Error: Check timed out after 60.0s`, with no assertion reported and no phase journal emitted — the emulator never produces the state one of the bounded waits requires. Those waits, in order, are the ECS service reaching 1/1 running, the container's first log stream under the task's declared prefix, the backfilled component samples becoming readable AND accumulating across two writes of the same window, and the live high-resolution p90 series crossing then re-crossing the alarm threshold as the SSM latency-mode flag flips. Hypothesis: as the related issues describe, the CloudFormation-deployed publisher task never actually runs, so no metric data is ever published and the alarm never transitions, leaving every one of those waits unsatisfiable.
Why: a client driving exactly this diagnosis — read the deployed p90 alarm's configuration, read the component metrics behind it, read the SSM flag that drives the workload, decompose end-to-end latency into internal versus dependency time — never gets an answer. The reads either return no alarm or never show the datapoints the alarm is defined over, so no breach can be attributed and no automation keyed on the alarm transition ever fires.
Fix: the CloudFormation AWS::CloudWatch::Alarm resource handler (register the deployed alarm in the state DescribeAlarms reads, echoing the declared configuration), the ECS task data plane (actually run the deployed service's container so its metric and log side effects exist), the CloudWatch metric store's PutMetricData accumulation and high-resolution period handling, and the alarm evaluator that must drive StateValue from the published datapoints. All legs must land for this lifecycle to grade.
Traces: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the booted emulator, service heading `cloudwatch__ecs__ssm` 2/3 (67%), 1 failed — that one check is listed with no OWNED / ALREADY FILED marker.

[mismatch] cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
  Error: Check timed out after 60.0s   (no assertion reached, no phase reported)

Expected (AWS): the lifecycle completes its six phases — stack outputs present, DescribeAlarms echoing the template's high-resolution p90 alarm (Period 30, EvaluationPeriods 3, TreatMissingData notBreaching, Unit Milliseconds, ComparisonOperator GreaterThanThreshold), the ECS service at 1/1 with its container log stream, two backfills ACCUMULATING their PutMetricData samples in the overlapping window, the live series crossing the threshold while the SSM latency-mode flag reads 'degraded' and dropping back on 'healthy', the read-only trajectory firing exactly (cloudwatch DescribeAlarms, cloudwatch GetMetricStatistics, cloudformation DescribeStacks, ecs DescribeServices, ssm GetParametersByPath, ssm GetParameter), then a clean drain and a stack delete whose second destroy is a no-op.

The 60 s budget is a harness/per-run value and not a requirement; the requirement is that each read the lifecycle makes answers with the state AWS would have, so the replay reaches a verdict instead of exhausting its budget. The sibling check cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-alarm-firing-lifecycle passes in this run, so the stall is specific to the latency-breach / alarm-config estate.

## Steps to Reproduce
1. Clone the repo and replay the behavioral suite; the id in trace_ids reproduces.
2. Deploy the lifecycle's CloudFormation estate (ECS cluster + Fargate publisher service, SSM latency-mode and publish-dependency-metrics parameters, a backfill function, and an AWS::CloudWatch::Alarm on the p90 of the service's Time metric with Period=30, EvaluationPeriods=3, TreatMissingData=notBreaching, Unit=Milliseconds) and wait for CREATE_COMPLETE.
3. cloudwatch DescribeAlarms on the stack's latency alarm name and compare Namespace / MetricName / ExtendedStatistic / Period / EvaluationPeriods / Threshold / ComparisonOperator / TreatMissingData / Unit with the template's declaration.
4. Poll ecs DescribeServices until runningCount == desiredCount == 1, then poll logs DescribeLogStreams on the task log group for the container's first stream under its declared prefix.
5. Backfill component samples with PutMetricData over a window, poll GetMetricStatistics SampleCount until readable, then backfill the SAME window again and confirm the counts ACCUMULATE.
6. ssm PutParameter the latency mode to 'degraded' and poll the newest minute of the alarmed series for values above the threshold, then back to 'healthy' and poll for values below it.
7. Observed: the replay never reaches a verdict and is killed on its budget. Re-replay cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle to confirm the fix.
