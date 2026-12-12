Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names
Issue-Key: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names|poll#49|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.s3#AmazonS3
Issue-Commit: 6c89bbfd8fa874435011185b95de2d8a5e5db661

# cloudtrail PutEventSelectors: widening a trail's advanced event selectors to a new event-bus ARN never starts logging PutEvents data events for that bus, though GetEventSelectors reports the widened selector

> _Note: this issue was identified against the code base at commit `6c89bbfd8fa874435011185b95de2d8a5e5db661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEventSelectors

## Description
One net-new root cause, grounded in one behavioral check of the `cloudtrail__events__s3` service heading.

Cause 1 of 1: a logging trail whose AdvancedEventSelectors are REPLACED by a second PutEventSelectors call that names an additional resources.ARN (a second EventBridge event bus) goes on logging only the originally-selected bus. PutEvents calls made to the newly-named bus after the update are never delivered to the trail's S3 bucket as data events, even though GetEventSelectors already reports both bus ARNs in the trail's selectors. The trail's data-event logging decision is evidently bound to the selector set that was in force when logging started and is not re-read after an update.
Failing check id for this cause: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names.

AWS: Smithy (services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/smithy-model/com-amazonaws-cloudtrail-cloudtrail-20131101.json) — PutEventSelectors input {TrailName: String required, EventSelectors, AdvancedEventSelectors}; the operation is @idempotent and returns {TrailARN, EventSelectors, AdvancedEventSelectors}, i.e. the selector set it just installed; GetEventSelectors returns the same triple for the trail. The model does not state when a selector takes effect, so the EFFECT is recorded behavior only: with an advanced selector whose FieldSelectors carry eventCategory=Data, resources.type=AWS::Events::EventBus and resources.ARN Equals [<bus A>], PutEvents to bus A is logged to the trail bucket as a record with eventName=PutEvents, eventSource=events.amazonaws.com, eventCategory=Data, managementEvent=false, a resources entry of type AWS::Events::EventBus, and recipientAccountId = the caller's account, while PutEvents to a second bus B sent alongside is NOT logged. After PutEventSelectors replaces the selector with resources.ARN Equals [<bus A>, <bus B>], subsequent PutEvents calls to bus B ARE logged as data events the same way. Reference the check cites: https://docs.aws.amazon.com/eventbridge/latest/userguide/logging-using-cloudtrail.html

Emulator: the FIRST phase is right — a data event for the originally-selected bus does reach the trail bucket with the correct eventSource/eventCategory/managementEvent/resources.type/recipientAccountId (every one of those assertions passed), and the widened PutEventSelectors is accepted and read back correctly by GetEventSelectors (the assertion that the widened selector names BOTH bus ARNs passed). But after the widening, PutEvents to the newly-named bus is resent every 60s for the whole delivery budget and no data event for it ever appears: the trail bucket still holds exactly the 1 PutEvents record from the first phase. The check fails with `AssertionError: no PutEvents data event for the bus once the selector names it reached the trail bucket within <budget>s; 1 PutEvents record(s) seen`.

Why: a client relying on AWS's behavior believes PutEventSelectors is how it changes what a live trail audits. Here the control-plane read-back lies: GetEventSelectors reports the new scope while the data plane keeps the old one, so a caller that widens a trail to audit an additional event bus — and verifies the change by reading the selectors back, exactly as AWS lets it — gets silent audit loss with no error anywhere. Compliance and security tooling that adds resources to an existing trail sees a trail it believes is covering a bus and which is in fact logging nothing for it; narrowing a selector would be equally ineffective, so a trail cannot be re-scoped at all after StartLogging.

Fix: the data-event selection path of the cloudtrail service — the trail's stored AdvancedEventSelectors must be consulted per candidate data event at emit time rather than captured once (at StartLogging or at the first PutEventSelectors), so that a replacement selector set installed by PutEventSelectors governs every subsequent PutEvents. The PutEventSelectors handler already persists the new set correctly (GetEventSelectors proves it); the defect is in the state the data-event emitter reads, in the cloudtrail service's trail/selector state and the events-side data-event hook that matches resources.ARN against it.

Traces: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 1074/1168 passed, 82 mismatched, 12 errored, bootstrap_signal false (the emulator was serving). Service heading `cloudtrail__events__s3` 0/1 (0%), 1 failed — this check, which the report marks neither ALREADY FILED nor OWNED.

[mismatch] cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names
  check_cloudtrail__events__s3_put_events_is_logged_as_a_data_event_only_for_the_bus_a_selector_names.py, line 272, in run
    records = poll(
  check_...py, line 226, in poll
    raise AssertionError(
  AssertionError: no PutEvents data event for the bus once the selector names it reached the trail bucket within -60s; 1 PutEvents record(s) seen

What passed before the failure (so these are NOT implicated and bound the defect tightly):
  - CreateTrail + StartLogging; GetTrailStatus IsLogging is true.
  - Phase 1 poll: a PutEvents data event for the SELECTED bus reached the bucket, with eventSource == 'events.amazonaws.com', eventCategory == 'Data', managementEvent is False, 'AWS::Events::EventBus' among its resources types, and recipientAccountId == the caller's account.
  - PutEventSelectors widening AdvancedEventSelectors to resources.ARN Equals [<bus A>, <bus B>], then GetEventSelectors: the assertion `named == sorted([logged_arn, quiet_arn])` ('widened selector does not name both buses') PASSED — the control plane stored and reports the widened scope.

What diverges:
  Expected (AWS, recorded): after the widening, a PutEvents to bus B is logged to the trail bucket as a data event (eventName=PutEvents, eventCategory=Data, resources naming bus B's ARN under type AWS::Events::EventBus), with an eventTime after the widening.
  Actual (emulator): no such record ever appears; the bucket still contains only the 1 PutEvents record for bus A from phase 1, despite PutEvents to bus B being re-sent every 60s for the entire delivery budget.

No status code or error code is involved — every API call in the check succeeded; the divergence is missing data-plane audit output. The bus names, bucket name, trail name, account id and the budget figure in the message are per-run values.

Smithy consulted: PutEventSelectors (input {TrailName required, EventSelectors, AdvancedEventSelectors}, @idempotent, output echoes the installed selectors) and GetEventSelectors (output {TrailARN, EventSelectors, AdvancedEventSelectors}).

Bootstrap gate: get_bootstrap_status() reports NO pending services, so this is a fidelity finding on stood-up services.

## Steps to Reproduce
1. s3 CreateBucket <bucket> and PutBucketPolicy granting cloudtrail.amazonaws.com s3:GetBucketAcl on the bucket and s3:PutObject on AWSLogs/<account>/*, both conditioned on aws:SourceArn = the trail ARN.
2. events CreateEventBus Name=<busA> and events CreateEventBus Name=<busB>; note both EventBusArns.
3. cloudtrail CreateTrail Name=<trail> S3BucketName=<bucket> IsMultiRegionTrail=false IncludeGlobalServiceEvents=false.
4. cloudtrail PutEventSelectors TrailName=<trail> AdvancedEventSelectors=[ a selector whose FieldSelectors are eventCategory Equals ["Data"], resources.type Equals ["AWS::Events::EventBus"], resources.ARN Equals [<busA ARN>] ].
5. cloudtrail StartLogging Name=<trail>; GetTrailStatus reports IsLogging true.
6. events PutEvents to <busA> and to <busB>, repeatedly. Read AWSLogs/ objects from <bucket>: a PutEvents record naming <busA> appears (eventCategory Data, eventSource events.amazonaws.com, managementEvent false) and none naming <busB>. This part matches AWS.
7. cloudtrail PutEventSelectors TrailName=<trail> AdvancedEventSelectors=[ the same selector but resources.ARN Equals [<busA ARN>, <busB ARN>] ].
8. cloudtrail GetEventSelectors TrailName=<trail> — it reports BOTH bus ARNs under resources.ARN.
9. events PutEvents to <busB> repeatedly and keep reading AWSLogs/ from <bucket>.
   Expect: a PutEvents data event naming <busB> (eventTime after step 7) is delivered.
   Observe: no record naming <busB> is ever delivered; the bucket still holds only the <busA> record from step 6.
