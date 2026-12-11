Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__lambda.function-url-config-lifecycle-calls-land-in-event-history cloudtrail__lambda.second-function-url-config-rejected-and-recorded-with-its-error cloudtrail__lambda.duplicate-function-url-config-rejected-and-url-calls-audited
Issue-Key: cloudtrail__lambda.function-url-config-lifecycle-calls-land-in-event-history|run#15|AssertionError|raise AssertionError(
Issue-Key: cloudtrail__lambda.second-function-url-config-rejected-and-recorded-with-its-error|run#14|AssertionError|raise AssertionError(f"event history showed {len(records)} of 2 create records")
Issue-Key: cloudtrail__lambda.duplicate-function-url-config-rejected-and-url-calls-audited|run#21|Timeout|time.sleep(pause)
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# CloudTrail eventName for Lambda calls carries the API-version suffix (CreateFunctionUrlConfig20211031), so event history cannot be looked up by operation name

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
Two net-new root causes in CloudTrail's record of Lambda control-plane calls.

Cause 1 of 2: eventName is the versioned wire target, not the API operation name.
AWS: a CloudTrail management event's eventName is the API operation name as published - 'CreateFunctionUrlConfig', 'GetFunctionUrlConfig', 'UpdateFunctionUrlConfig', 'DeleteFunctionUrlConfig', 'ListFunctionUrlConfigs', 'CreateFunction' - and LookupEvents with LookupAttributes [{AttributeKey: 'EventName', AttributeValue: 'CreateFunctionUrlConfig'}] returns them (Smithy: cloudtrail LookupEvents / Event member EventName; LookupAttributeKey includes EventName). The date segment of Lambda's internal operation targets is not part of eventName.
Emulator: records eventName with the version suffix appended - 'CreateFunctionUrlConfig20211031', 'GetFunction20150331v2', 'CreateFunction20150331' and so on - so a lookup or filter by the operation name matches nothing.
Why: every audit consumer is broken: LookupEvents by EventName returns no rows, CloudTrail Lake/Insights queries and any alerting keyed on operation names silently see zero events, and an operator cannot tell which API was called.
Fix: the CloudTrail event emission for the lambda service - map the internal operation target to the published operation name when filling eventName (and the same mapping on the LookupEvents EventName filter).
Traces: cloudtrail__lambda.function-url-config-lifecycle-calls-land-in-event-history, cloudtrail__lambda.second-function-url-config-rejected-and-recorded-with-its-error (the latter found 0 of the 2 CreateFunctionUrlConfig records, including the refused one that must be recorded with its errorCode/errorMessage).

Cause 2 of 2: the duplicate-function-URL audit scenario never completes.
AWS: a second CreateFunctionUrlConfig for the same function/qualifier is refused with ResourceConflictException (409) and both the successful and the refused call appear in event history; the whole sequence answers promptly.
Emulator: the check produces no response inside its budget ('Error: Check timed out after 60.0s') - nothing is served for the refusal and/or its audit record.
Why: a caller gets neither the conflict refusal nor an audit trail; it hangs.
Fix: the duplicate CreateFunctionUrlConfig refusal path and the CloudTrail record written for a refused call (errorCode/errorMessage on the event).
Traces: cloudtrail__lambda.duplicate-function-url-config-rejected-and-url-calls-audited

## Evidence
Cause 1: AssertionError: event history never showed ['CreateFunctionUrlConfig', 'DeleteFunctionUrlConfig', 'GetFunctionUrlConfig', 'ListFunctionUrlConfigs', 'UpdateFunctionUrlConfig']; events for the function: ['CreateFunction20150331', 'CreateFunctionUrlConfig20211031', 'DeleteFunctionUrlConfig20211031', 'GetFunction20150331v2', 'GetFunctionUrlConfig20211031', 'ListFunctionUrlConfigs20211031', 'UpdateFunctionUrlConfig20211031'] - every name carries a version suffix.
Also: AssertionError: event history showed 0 of 2 create records.
Cause 2: Error: Check timed out after 60.0s.

## Steps to Reproduce
1. CreateFunction, then CreateFunctionUrlConfig / GetFunctionUrlConfig / UpdateFunctionUrlConfig / ListFunctionUrlConfigs / DeleteFunctionUrlConfig for it.
2. Call cloudtrail LookupEvents and read eventName for those records (or filter by EventName='CreateFunctionUrlConfig').
3. Observe names like 'CreateFunctionUrlConfig20211031' and an empty result for the EventName filter.
4. Separately, call CreateFunctionUrlConfig twice for the same function and look for both records (the second with its errorCode) - the scenario never completes.
