Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eventbridgev2__iam__sqs.put-events-one-entry-failing-source-condition-denies-whole-request-rejected
Issue-Key: eventbridgev2__iam__sqs.put-events-one-entry-failing-source-condition-denies-whole-request-rejected|_refused#27|AssertionError|raise AssertionError(f"PutEvents was accepted: {answer.get('Entries')!r}")
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.eventbridgev2#AWSEventsV2 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 21b5ee04752c1c61ac384eda50036e7caee6638d

# eventbridgev2 PutEvents is not authorized per entry: a batch whose entry fails an IAM events:source condition is published instead of denied

> _Note: this issue was identified against the code base at commit `21b5ee04752c1c61ac384eda50036e7caee6638d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
One cause.

Cause 1 of 1: PutEvents ignores the caller's identity-based IAM condition on the event source, so an entry the policy excludes is accepted.

AWS: PutEvents is authorized against the caller's policy for every entry in the request. When a narrowed principal's policy allows events:PutEvents only for a condition on the entry's Source (e.g. a StringEquals on events:source), a request containing ANY entry whose Source falls outside the condition is refused as a whole with HTTP 400 AccessDeniedException — no entry in the batch is published. Recorded behavior only for the exact message text; the status (400) and class (AccessDenied) are what the recording shows, and the recording shows NO successful entry.

Emulator: answers HTTP 200 with every entry marked published — Entries: [{EventId: ..., SequenceNumber: '2', SuccessCode: 'PUBLISHED'}, {EventId: ..., SequenceNumber: '3', SuccessCode: 'PUBLISHED'}] — for the batch containing the entry the condition excludes.

Why: a tenant-scoping policy that restricts which sources a principal may publish is inert. A caller that relies on IAM to fence event sources can inject events under any source, and the subscriber on the other side of the bus receives traffic the account's policy forbids; the negative half of every publish-authorization test passes vacuously.

Fix: the PutEvents handler's authorization step for the v2 bus — evaluate the caller's policy per entry (including the events:source condition key) before any entry is accepted, and deny the whole request when one entry fails.

Traces: eventbridgev2__iam__sqs.put-events-one-entry-failing-source-condition-denies-whole-request-rejected.

## Evidence
Expected (AWS): the PutEvents call is refused (AccessDeniedException) and nothing is published.
Actual (emulator): "PutEvents was accepted: [{'EventId': '76328ca2-2c13-b92c-6e73-e372e2338aca', 'SequenceNumber': '2', 'SuccessCode': 'PUBLISHED'}, {'EventId': '44b68a81-d747-fa76-6303-3b0ca389c35a', 'SequenceNumber': '3', 'SuccessCode': 'PUBLISHED'}]".

## Steps to Reproduce
1. Create an eventbridgev2 bus and a role whose policy allows events:PutEvents only when events:source equals one specific source value.
2. With that role's credentials, call PutEvents(EventBusArn=<bus>, Entries=[<entry with the allowed source>, <entry with another source>]).
3. The call answers 200 with both entries PUBLISHED; AWS denies the whole request.
