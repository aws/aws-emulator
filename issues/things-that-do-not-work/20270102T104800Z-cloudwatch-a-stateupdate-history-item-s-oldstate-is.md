Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.alarm-evaluation-engine-state-machine-advances-only-from-published-data
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.alarm-evaluation-engine-state-machine-advances-only-from-published-data|run#29|AssertionError|assert data["oldState"] == items[idx - 1][1]["newState"], (
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 0790260f2b3e8d55d6f4b455b53d6266ca08134c

# cloudwatch: a StateUpdate history item's oldState is a freshly recomputed evaluation instead of the previous StateUpdate's newState, so the alarm state chain does not join

> _Note: this issue was identified against the code base at commit `0790260f2b3e8d55d6f4b455b53d6266ca08134c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarmHistory

## Description
Cause 1 of 1: the `oldState` object inside a StateUpdate AlarmHistoryItem's HistoryData is a state record the emulator recomputes at the moment of the transition, not the state record the alarm was actually holding, so consecutive StateUpdate items for one alarm do not chain (item N's oldState != item N-1's newState).

Failing check for this cause: cloudwatch.alarm-evaluation-engine-state-machine-advances-only-from-published-data.

AWS: recorded behavior only for the JSON content. Smithy (com.amazonaws.cloudwatch#GraniteServiceVersion20100801) models DescribeAlarmHistory -> DescribeAlarmHistoryOutput.AlarmHistoryItems : AlarmHistoryItem (sole modeled error InvalidNextToken, 400), and documents AlarmHistoryItem$HistoryData only as "Data about the alarm, in JSON format." The recorded HistoryData of a StateUpdate item is {"version":"1.0","oldState":{...},"newState":{...}}, where each state carries stateValue, stateReason and stateReasonData (version, queryDate, startDate, statistic, period, recentDatapoints, threshold, evaluatedDatapoints). The recorded invariant is that `oldState` is the alarm's STORED previous state record and is therefore identical, member for member, to the `newState` of the immediately preceding StateUpdate item for that alarm: CloudWatch writes a new state record only when the state VALUE transitions, so an evaluation that leaves the alarm in the state it is already in appends no history item and does not replace the stored stateReason/stateReasonData. The consequence a client depends on is that the StateUpdate items read back in TimestampAscending order form an unbroken chain, and that DescribeAlarms' StateValue/StateReason/StateReasonData equal the newState of the latest StateUpdate.

Emulator: the chain is broken. For a high-resolution alarm (Period 10, EvaluationPeriods 3, DatapointsToAlarm 3, Statistic Maximum, Threshold 50, GreaterThanThreshold, TreatMissingData=missing) driven INSUFFICIENT_DATA -> OK -> ALARM -> OK by published datapoints only, the StateUpdate transitions themselves are recorded with the right (oldState.stateValue, newState.stateValue) pairs, but the second item's oldState is not the first item's newState. The first item's newState records stateReason "Threshold Crossed: 3 out of the last 3 datapoints [...] were not greater than the threshold (50.0) (minimum 1 datapoint for ALARM -> OK transition)." with stateReasonData.recentDatapoints = the three in-range values and its own queryDate/startDate/evaluatedDatapoints; the next item's oldState instead carries a DIFFERENT, later evaluation of the same OK state — stateReason "Threshold Crossed: 1 out of the last 3 datapoints [...] was not greater than the threshold (50.0) (minimum 1 datapoint for ALARM -> OK transition).", a later queryDate, a later startDate, different evaluatedDatapoints, and recentDatapoints that already contain the breaching values from the window at transition time. (The concrete timestamps, the 12.0/87.0 values and the 50.0 threshold in the replay output are this run's inputs filling the template; the requirement is the identity of the two objects, not those numbers.) In other words the evaluator rewrites the alarm's stored state reason on every evaluation, including evaluations that do not change the state value, and then snapshots that rewritten record as the next transition's oldState.

Why: a client that reconstructs an alarm's state timeline from DescribeAlarmHistory — every alarm auditor, incident timeline builder and "what did the alarm look like before it fired" report — cannot join the items: the state it is told the alarm left is not the state the previous item says it entered, and the pre-transition reason it is shown already mentions the breaching datapoints that caused the transition, so the record of the period before the breach is lost. Clients that poll DescribeAlarms also see StateReason/StateReasonData churn under a steady StateValue, which on AWS only changes at a transition.

Fix: the CloudWatch alarm evaluator in the cloudwatch service crate — the state-record update step and the alarm-history writer it feeds. A completed evaluation must only replace the alarm's stored stateReason/stateReasonData when the state VALUE changes, and the StateUpdate item it then appends must serialize oldState from the stored previous state record verbatim rather than from a fresh evaluation of the current window.

Traces: cloudwatch.alarm-evaluation-engine-state-machine-advances-only-from-published-data.

## Evidence
Expected: for StateUpdate items read with DescribeAlarmHistory(AlarmName=<alarm>, HistoryItemType="StateUpdate", ScanBy="TimestampAscending"), json.loads(item[N].HistoryData)["oldState"] == json.loads(item[N-1].HistoryData)["newState"] for every N>0 — the same stateValue, the same stateReason string and the same stateReasonData (version, queryDate, startDate, statistic, period, recentDatapoints, threshold, evaluatedDatapoints).

Actual: AssertionError "transition 1's oldState ... is not the previous transition's newState ...". Both states read stateValue 'OK', but:
  previous newState: stateReason 'Threshold Crossed: 3 out of the last 3 datapoints [12.0 (02/01/27 10:27:00), 12.0 (02/01/27 10:26:50), 12.0 (02/01/27 10:26:40)] were not greater than the threshold (50.0) (minimum 1 datapoint for ALARM -> OK transition).', stateReasonData {version 1.0, queryDate 2027-01-02T10:27:19.241+0000, startDate 2027-01-02T10:26:40.000+0000, statistic Maximum, period 10, recentDatapoints [12.0, 12.0, 12.0], threshold 50.0, evaluatedDatapoints [{10:27:00, value 12.0}]}
  next oldState:   stateReason 'Threshold Crossed: 1 out of the last 3 datapoints [12.0 (02/01/27 10:27:20)] was not greater than the threshold (50.0) (minimum 1 datapoint for ALARM -> OK transition).', stateReasonData {version 1.0, queryDate 2027-01-02T10:27:50.815+0000, startDate 2027-01-02T10:27:20.000+0000, statistic Maximum, period 10, recentDatapoints [12.0, 87.0, 87.0], threshold 50.0, evaluatedDatapoints [{10:27:20, value 12.0}]}

Fixed text of the reason template: 'Threshold Crossed: {k} out of the last {n} datapoints [{value} ({dd/mm/yy HH:MM:SS}), ...] {was|were} {relation} the threshold ({threshold}) (minimum {m} datapoint(s) for {FROM} -> {TO} transition).' The k/n/values/timestamps/threshold/relation are taken from the request and the published data; the timestamps, 12.0, 87.0 and 50.0 above are this run's values. The divergence is not a per-run value difference: the two objects are different EVALUATIONS (different queryDate, startDate, recentDatapoints and evaluatedDatapoints), where AWS records one object twice.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. PutMetricAlarm with Namespace=<fresh namespace>, MetricName=Load, Statistic=Maximum, Period=10, EvaluationPeriods=3, DatapointsToAlarm=3, Threshold=50, ComparisonOperator=GreaterThanThreshold, TreatMissingData=missing, ActionsEnabled=false.
3. PutMetricData (StorageResolution=1) an in-range value (12.0) into the last four 10-second buckets and poll DescribeAlarms until the alarm leaves INSUFFICIENT_DATA for OK.
4. PutMetricData a breaching value (87.0) into each fresh 10-second bucket until DescribeAlarms reports ALARM.
5. PutMetricData the in-range value into fresh buckets until DescribeAlarms reports OK again.
6. DescribeAlarmHistory(AlarmName=<alarm>, HistoryItemType='StateUpdate', ScanBy='TimestampAscending') and json-decode each HistoryData.
   Expected: items[1]['oldState'] == items[0]['newState'] and items[2]['oldState'] == items[1]['newState'].
   Actual: items[1]['oldState'] is a later re-evaluation of OK (different queryDate/startDate/recentDatapoints/evaluatedDatapoints) than items[0]['newState'].
7. Replay cloudwatch.alarm-evaluation-engine-state-machine-advances-only-from-published-data to confirm.
