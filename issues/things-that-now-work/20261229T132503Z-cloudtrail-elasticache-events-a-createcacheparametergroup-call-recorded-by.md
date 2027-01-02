Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__elasticache__events.create-cache-parameter-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__elasticache__events.create-cache-parameter-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_drain#2|Timeout|msgs = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.elasticache#AmazonElastiCacheV9 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 2f9d51fd77ad9da5d9a60989d650554f85d8ba70

# cloudtrail__elasticache__events: a CreateCacheParameterGroup call recorded by the account's trail never reaches a default-bus rule, so the check reaches no verdict inside the ceiling

> _Note: this issue was identified against the code base at commit `2f9d51fd77ad9da5d9a60989d650554f85d8ba70`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCacheParameterGroup

## Description
THIS BUNDLE CARRIES 1 CAUSE (Cause 1 of 1); it must be closed before submitting.

Cause 1 of 1 — an ElastiCache management call recorded by the account's CloudTrail trail is never delivered to an EventBridge default-bus rule as an 'AWS API Call via CloudTrail' event, so the check exhausts its 60 s ceiling with no event to grade. Failing check: cloudtrail__elasticache__events.create-cache-parameter-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event.
  AWS: recorded behavior only (the ElastiCache, CloudTrail and EventBridge models describe the calls, not the cross-service delivery; see https://docs.aws.amazon.com/AmazonElastiCache/latest/dg/logging-using-cloudtrail.html and https://docs.aws.amazon.com/eventbridge/latest/userguide/eb-service-event-cloudtrail.html). With a trail recording management events and a default-bus rule matching source 'aws.elasticache', detail-type 'AWS API Call via CloudTrail' and detail.eventSource 'elasticache.amazonaws.com' / detail.eventName 'CreateCacheParameterGroup', a successful CreateCacheParameterGroup is delivered to the rule's target within seconds to minutes as an event whose envelope carries version '0', the caller's account and region, a non-empty id and a Z-suffixed time, resources [], and whose detail carries eventSource/eventName, awsRegion, recipientAccountId, eventType 'AwsApiCall', eventCategory 'Management', managementEvent true, readOnly false, a <major>.<minor> eventVersion, eventID/eventTime, userIdentity (type/accountId), sourceIPAddress, requestParameters.cacheParameterGroupName and .cacheParameterGroupFamily, and responseElements {aRN, cacheParameterGroupName, cacheParameterGroupFamily, description, isGlobal} echoing the API result under lower-camel names, with no errorCode/errorMessage.
  Emulator: 'Error: Check timed out after 60.0s' with no traceback — the check's wire/trigger/far_end journal never gets past the trigger beat: it creates a cache parameter group under a fresh name up to five times (one every 45 s) and no matching message ever reaches the rule's queue, so no envelope or record member is ever graded.
  Why: anything that audits ElastiCache control-plane activity through CloudTrail→EventBridge (compliance rules, drift detectors, notification fan-out) sees no events at all against the emulator; a client cannot develop or test such a rule locally.
  Fix: the CloudTrail→EventBridge management-event delivery path for ElastiCache (the recorded-call ingestion that must publish an 'AWS API Call via CloudTrail' event on the default bus with the CloudTrail record as its detail), and the ElastiCache handler emitting its call record.
  Related: open issue 20261229T120216Z-cloudtrail-events-sns-a-createtopic-api-call-recorded.md reports the same missing delivery for SNS's CreateTopic; this failure is the ElastiCache one and no open issue carries its replay key (the report lists it under '### cloudtrail__elasticache__events' with no OWNED/ALREADY FILED marker).
  Traces: cloudtrail__elasticache__events.create-cache-parameter-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout: 213/247 passed (86.2%); 26 mismatched, 8 errored. Service cloudtrail__elasticache__events: 0/1 (0%), 1 failed.

Under the report heading `### cloudtrail__elasticache__events`:
  [mismatch] cloudtrail__elasticache__events.create-cache-parameter-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
    Error: Check timed out after 60.0s

The check wires an SQS queue as the target of a default-bus rule whose pattern is {source:['aws.elasticache'], detail-type:['AWS API Call via CloudTrail'], detail:{eventSource:['elasticache.amazonaws.com'], eventName:['CreateCacheParameterGroup'], requestParameters:{cacheParameterGroupName:[{prefix:<this run's name prefix>}]}}}, then calls CreateCacheParameterGroup (family 'redis7') under a fresh name up to 5 times, 45 s apart, polling the queue.
Expected (AWS): one of those calls is delivered to the queue as an 'AWS API Call via CloudTrail' event with the envelope and detail members listed in the description, including responseElements echoing the created group's aRN, cacheParameterGroupName, cacheParameterGroupFamily, description and isGlobal.
Observed: nothing matching ever arrives and the check is cut at the 60 s ceiling with no verdict. Generated group names, the account id, event ids and times are per-run values and are not requirements.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay suite simparity-behavioral-aws-v1 (run_behavioral_suite).
1. Ensure the account has a CloudTrail trail recording management events.
2. Create an SQS queue and an EventBridge default-bus rule with pattern {source:['aws.elasticache'], detail-type:['AWS API Call via CloudTrail'], detail:{eventSource:['elasticache.amazonaws.com'], eventName:['CreateCacheParameterGroup']}} targeting that queue.
3. Call elasticache:CreateCacheParameterGroup(CacheParameterGroupName=<new name>, CacheParameterGroupFamily='redis7', Description=...).
4. OBSERVE: no message ever reaches the queue; the check is cut at its 60 s ceiling. EXPECT an 'AWS API Call via CloudTrail' event whose envelope has version '0', the caller's account and region, a non-empty id, a Z-suffixed time and resources [], and whose detail carries eventSource 'elasticache.amazonaws.com', eventName 'CreateCacheParameterGroup', awsRegion, recipientAccountId, eventType 'AwsApiCall', eventCategory 'Management', managementEvent true, readOnly false, a <major>.<minor> eventVersion, eventID/eventTime, userIdentity, sourceIPAddress, requestParameters.cacheParameterGroupName/.cacheParameterGroupFamily and responseElements {aRN, cacheParameterGroupName, cacheParameterGroupFamily, description, isGlobal}, with no errorCode/errorMessage.
5. Re-replay cloudtrail__elasticache__events.create-cache-parameter-group-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event to confirm.
