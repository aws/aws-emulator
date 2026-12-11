Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.live-tail-stream-prefix-list-caps-at-one-hundred logs.put-log-events-unrecognised-entity-key-reports-invalid-key-attributes logs.put-subscription-filter-bogus-destination-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.live-tail-stream-prefix-list-caps-at-one-hundred|run#20|AssertionError|assert seen, (
Issue-Key: logs.put-log-events-unrecognised-entity-key-reports-invalid-key-attributes|run#16|AssertionError|assert attached == {
Issue-Key: logs.put-subscription-filter-bogus-destination-rejected|run#27|AssertionError|assert message == (
Issue-Commit: 7f27ffd2b3255d18aaefbcaa6a9dc7566e9dbd0d

# logs: 3 net-new causes — a Live Tail session with 100 stream-name prefixes streams no event, an accepted PutLogEvents entity never surfaces on the log record, and the PutSubscriptionFilter missing-Kinesis-stream refusal is generic

> _Note: this issue was identified against the code base at commit `7f27ffd2b3255d18aaefbcaa6a9dc7566e9dbd0d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartLiveTail

## Description
Three net-new root causes in the CloudWatch Logs surface, grounded in three failing behavioral checks. Each is independent and must be closed on its own.

Cause 1 of 3: a Live Tail session opened with the full 100 stream-name prefixes delivers no LiveTailSessionUpdate at all.
AWS: Smithy: StartLiveTail.logGroupIdentifiers @required @length 1..10; logStreamNamePrefixes -> InputLogStreamNames @length 1..100; output responseStream -> StartLiveTailResponseStream (@streaming), errors AccessDeniedException / InvalidOperationException / InvalidParameterException / LimitExceededException / ResourceNotFoundException; the operation is bound to the `stream-` host prefix. AWS opens the session with a sessionStart frame echoing the requested logGroupIdentifiers and logStreamNamePrefixes, and from then on streams a sessionUpdate frame per matched, newly ingested event: an event written to a stream whose name matches ANY of the listed prefixes (including the 100th and last one) is delivered, and an event in a stream matching NO prefix is never delivered. Only the per-frame delivery is recorded behavior; the prefix cap itself is modelled.
Emulator: the session opens and sessionStart echoes all 100 prefixes correctly, but no sessionUpdate ever arrives. The check wrote events into the stream matching the 100th prefix on every attempt and the session delivered nothing: "AssertionError: no event from the stream matching the 100th prefix arrived in 2 attempts; the session delivered []".
Why: a client tailing logs (console Live Tail, `aws logs start-live-tail`, any streaming consumer) blocks forever on a session that is reported as started. The prefix-scoping contract is unobservable too: because nothing is delivered, neither "the 100th prefix matches" nor "an unmatched stream is excluded" can be relied on, and the 101-entry refusal downstream of it (AWS: InvalidParameterException, message "1 validation error detected: Value '[<the submitted prefixes, comma-and-space joined>]' at 'logStreamNamePrefixes' failed to satisfy constraint: Member must have length less than or equal to 100" — fixed text with the submitted list and the modelled bound 100 as its variable parts) is never reached by the check, so it is NOT asserted here.
Fix: the StartLiveTail handler's session event pump — the seam that fans newly ingested log events of the subscribed log groups into sessionUpdate frames, and the prefix/name filter it applies. Related open issue 20261114T215119Z-logs-startlivetail-opens-a-session-but-never-streams.md describes the same no-delivery symptom for other live-tail checks but does not carry this check's replay key; this cause is filed separately and may share its fix.
Traces: logs.live-tail-stream-prefix-list-caps-at-one-hundred.

Cause 2 of 3: an ACCEPTED PutLogEvents entity is not attached to the ingested event, so GetLogRecord returns no @entity.* fields.
AWS: Smithy: PutLogEvents.entity -> Entity; Entity.keyAttributes -> EntityKeyAttributes @length 2..4, documented as "There are five allowed attributes (key names): Type, ResourceType, Identifier, Name, and Environment"; PutLogEventsResponse.rejectedEntityInfo -> RejectedEntityInfo.errorType -> EntityRejectionErrorType, whose values include InvalidKeyAttributes. An entity whose keyAttributes are all inside the documented set is ACCEPTED (no rejectedEntityInfo) and is attached to the events of that call, so the stored record carries one @entity.KeyAttributes.<Key> field per submitted key attribute — recorded behavior only for the field naming: the record read back for the accepted event carries @entity.KeyAttributes.Type, @entity.KeyAttributes.Name and @entity.KeyAttributes.Environment with exactly the submitted values, while an event whose entity was rejected carries no @entity.* field at all.
Emulator: the rejection half is right — the entity carrying an out-of-set key and the one carrying Identifier on a Service are both reported rejectedEntityInfo={'errorType': 'InvalidKeyAttributes'} with the events still ingested. The ACCEPTANCE half is lost: the control event's record read through GetLogRecord carries no @entity-prefixed field whatsoever — "AssertionError: the accepted entity surfaced as {}".
Why: entity attachment is the join between a log event and the CloudWatch service/resource it came from. A client that writes entity-tagged events and then reads them back (GetLogRecord, Logs Insights, Application Signals) sees the telemetry unlinked from its entity, and cannot distinguish an accepted entity from a rejected one by reading the data.
Fix: PutLogEvents' entity handling and the stored-event projection it feeds — the state that persists the accepted entity alongside the event, and the record serializer GetLogRecord/Insights read it through.
Traces: logs.put-log-events-unrecognised-entity-key-reports-invalid-key-attributes.

Cause 3 of 3: PutSubscriptionFilter's refusal for a Kinesis destination that does not exist carries a generic sentence instead of AWS's stream-not-found sentence.
AWS: Smithy: PutSubscriptionFilter.destinationArn @required, roleArn, errors include InvalidParameterException (client, HTTP 400). Before accepting a Kinesis subscription filter, CloudWatch Logs delivers a synchronous test record through roleArn; when the stream the destinationArn names does not exist, the call is refused InvalidParameterException at HTTP 400 with the message "Could not deliver test message to specified Kinesis stream. Stream <stream name> under account <account id> not found." The two sentences are fixed text; the stream name and the account id are taken from the submitted destinationArn (recorded behavior for the exact wording; the error class and status are modelled).
Emulator: the status and the code are right (400 InvalidParameterException) but the message is "Could not deliver test message to specified destination. Check if the destination is valid." — it names neither the stream nor the account, so it reads identically for every destination fault class. The positive control (same role, an existing ACTIVE stream) was accepted, so this is purely the refusal wording.
Why: the message is the only thing that tells a caller WHICH destination fault it hit — a missing stream, a destination in another account, or an unusable role. Clients and operators that match on the stream-not-found sentence (and humans reading it) get a verdict that cannot be acted on, and automation that retries only on the not-found class cannot classify it.
Fix: the PutSubscriptionFilter destination-probe error construction — the message built when the Kinesis destination lookup finds no such stream. Note the related FIXED issues 20261127T155721Z-iam-kinesis-logs-logs-4-net-new-causes-putdestination-and-putsubscriptionfilter.md and 20261129T174326Z-iam-kinesis-lambda-logs-logs-the-putsubscriptionfilter-refusal-for-a-delivery-role.md, which added the destination/role probe; this is the remaining message for the stream-absent class, not a regression of those (the call is refused here exactly as AWS refuses it).
Traces: logs.put-subscription-filter-bogus-destination-rejected.

## Evidence
Cause 1 — logs.live-tail-stream-prefix-list-caps-at-one-hundred [mismatch]
  Expected: with 100 logStreamNamePrefixes, sessionStart echoes the 100 prefixes (it does) and a sessionUpdate carries each new event written to the stream matching the 100th prefix, while the stream matching no prefix is never delivered.
  Actual: check_logs_live_tail_stream_prefix_list_caps_at_one_hundred.py line 126 — AssertionError: no event from the stream matching the 100th prefix arrived in 2 attempts; the session delivered [].
  Not asserted (never reached): the 101-entry refusal InvalidParameterException "1 validation error detected: Value '[...]' at 'logStreamNamePrefixes' failed to satisfy constraint: Member must have length less than or equal to 100".

Cause 2 — logs.put-log-events-unrecognised-entity-key-reports-invalid-key-attributes [mismatch]
  Expected: PutLogEvents with entity.keyAttributes={Type: Service, Name: <service>, Environment: checkout} is accepted (no rejectedEntityInfo) and the event's record carries exactly @entity.KeyAttributes.Type=Service, @entity.KeyAttributes.Name=<service>, @entity.KeyAttributes.Environment=checkout; the two entities carrying an out-of-set key report rejectedEntityInfo={'errorType': 'InvalidKeyAttributes'} and attach nothing.
  Actual: the rejectedEntityInfo assertions passed; check_logs_put_log_events_unrecognised_entity_key_reports_invalid_key_attributes.py line 98 — AssertionError: the accepted entity surfaced as {} (GetLogRecord returned no @entity.* field).

Cause 3 — logs.put-subscription-filter-bogus-destination-rejected [mismatch]
  Expected: 400 InvalidParameterException, message "Could not deliver test message to specified Kinesis stream. Stream <stream>  under account <account> not found." (fixed text; <stream> and <account> read from destinationArn).
  Actual: check_logs_put_subscription_filter_bogus_destination_rejected.py line 158 — AssertionError: unexpected message: 'Could not deliver test message to specified destination. Check if the destination is valid.' (code InvalidParameterException matched).

## Steps to Reproduce
Replay the behavioral suite and re-run the three listed checks under the `logs` service.

Cause 1: create a log group and two streams, one named with the 100th of 100 prefixes 'pfx000-'..'pfx099-' and one matching none; StartLiveTail(logGroupIdentifiers=[group ARN], logStreamNamePrefixes=<the 100 prefixes>); read the response stream; PutLogEvents into both streams; expect a sessionUpdate carrying only the matched stream's event.

Cause 2: create a log group and stream; PutLogEvents(entity={'keyAttributes': {'Type': 'Service', 'Name': <name>, 'Environment': 'checkout'}}) and observe no rejectedEntityInfo; find the event's @ptr via StartQuery/GetQueryResults and call GetLogRecord — expect @entity.KeyAttributes.Type / .Name / .Environment on the record. Repeat with a key outside {Type, ResourceType, Identifier, Name, Environment}: expect rejectedEntityInfo errorType InvalidKeyAttributes and no @entity.* field.

Cause 3: create a log group, an IAM role trusted by logs.amazonaws.com with kinesis:PutRecord on arn:aws:kinesis:<region>:<account>:stream/*, and one ACTIVE Kinesis stream; PutSubscriptionFilter to the real stream (succeeds), then PutSubscriptionFilter with a destinationArn naming a stream that was never created — expect 400 InvalidParameterException whose message names that stream and the account.

## Fixer note (2026-12-07)

Cause 2 and cause 3 are fixed and their replay keys pass.

Cause 1 is NOT fixed here. The prefix scoping and the ingestion-to-session pump it needs are already
served (`src/state/live_tail.rs`: the selector matches any listed prefix, including the 100th, and
excludes a stream matching none; `put_log_events` publishes each stored batch to the sessions tailing
its group). What is missing is the ability to send a frame BEFORE the request completes: a service
handler's response in this project is fully buffered (`EmulatorService::handle_request` ->
`http::Response<bytes::Bytes>`, `vendor/server/src/lib.rs:183-187`; the serve path hands that whole
body over at once, `vendor/server/src/lib.rs:986-987`; the resource-listener path likewise,
`vendor/server/src/listeners.rs:145-150`), so a client cannot observe `sessionStart` until the
session is already over, and one that writes its events only after observing it cannot write them
inside the session's window. Nothing of `StartLiveTail` was changed rather than answer the check with
a frame no session received. That cause is the same no-delivery defect as the open report
`20261114T215119Z-logs-startlivetail-opens-a-session-but-never-streams.md`, which this report says it
"may share its fix" with: its trace id `logs.live-tail-stream-prefix-list-caps-at-one-hundred` and its
replay key are carried there, together with the core change the fix needs, and that report stays
open.
