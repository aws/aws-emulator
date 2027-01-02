Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__nova-act.latency-metric-milliseconds-one-sample-per-request
Issue-Key: cloudwatch__nova-act.latency-metric-milliseconds-one-sample-per-request|run#12|AssertionError|raise AssertionError(f"Latency never held 4 samples for the definition: {plain!r}")
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.novaact#AmazonNovaAgentsDataPlane
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# cloudwatch__nova-act: Nova Act publishes no AWS/NovaAct Latency metric — a served request records no sample, so GetMetricStatistics stays empty

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkflowDefinition

## Description
Cause 1 of 1: a Nova Act request that the emulator serves successfully publishes no AWS/NovaAct Latency datapoint to CloudWatch.
AWS: recorded behavior only (the Nova Act Smithy model carries no metric declarations; AWS documents the series at https://docs.aws.amazon.com/nova-act/latest/userguide/monitoring-overview.html). Each served Nova Act request records exactly one Latency sample in the AWS/NovaAct namespace, dimensioned by WorkflowDefinitionName and Operation, with Unit Milliseconds; four GetWorkflowDefinition calls therefore read back as one hour-long datapoint with SampleCount 4, 0 < Minimum <= Maximum, Sum between four times Minimum and four times Maximum, and p50/p99 from ExtendedStatistics inside [Minimum, Maximum].
Emulator: CreateWorkflowDefinition and four GetWorkflowDefinition calls all succeed, but GetMetricStatistics on Namespace=AWS/NovaAct, MetricName=Latency with those two dimensions returns an empty Datapoints list for the whole polling budget — the samples are never published, so SampleCount, Unit, the bounds and the percentiles can none of them be graded.
Why: any client, dashboard or alarm that watches Nova Act latency sees a permanently empty series: an alarm on it never leaves INSUFFICIENT_DATA and a latency dashboard renders no data, even though the requests it is measuring were served.
Fix: metric emission on the Nova Act request path (publish one Latency sample per served request, in Milliseconds, under AWS/NovaAct with the WorkflowDefinitionName and Operation dimensions) and the percentile/ExtendedStatistics read of that series.
Traces: cloudwatch__nova-act.latency-metric-milliseconds-one-sample-per-request

## Evidence
AssertionError: Latency never held 4 samples for the definition: [] — GetMetricStatistics(Namespace='AWS/NovaAct', MetricName='Latency', Dimensions=[{WorkflowDefinitionName: <definition>}, {Operation: 'GetWorkflowDefinition'}], Period=3600, Statistics=['SampleCount','Sum','Minimum','Maximum']) returned no Datapoints after four served GetWorkflowDefinition calls. Expected a single datapoint with SampleCount == 4.0, Unit == 'Milliseconds', 0 < Minimum <= Maximum, Minimum*4 <= Sum <= Maximum*4, and ExtendedStatistics p50/p99 within [Minimum, Maximum].

## Steps to Reproduce
1. In us-east-1, nova-act CreateWorkflowDefinition(name=<unique>, clientToken=<64 hex>).
2. Call nova-act GetWorkflowDefinition(workflowDefinitionName=<name>) four times (each succeeds).
3. Poll cloudwatch GetMetricStatistics(Namespace='AWS/NovaAct', MetricName='Latency', Dimensions=[{'Name':'WorkflowDefinitionName','Value':<name>},{'Name':'Operation','Value':'GetWorkflowDefinition'}], StartTime=now-5min, EndTime=+1h, Period=3600, Statistics=['SampleCount','Sum','Minimum','Maximum']) — AWS returns one datapoint with SampleCount 4 in Milliseconds; the emulator returns [] indefinitely.
4. Repeat the read with ExtendedStatistics=['p50','p99'] — AWS returns percentiles inside the sample bounds.
