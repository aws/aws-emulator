Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-queue-url-forms-resolution-and-refusals
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-queue-url-forms-resolution-and-refusals
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|ListQueueTags|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: 10f5c1cb1624c767400fa043a41863340d17ade1

# sqs: the InvalidAddress message still fills its address slot from the emulator's own listener instead of the caller's QueueUrl

> _Note: this issue was identified against the code base at commit `10f5c1cb1624c767400fa043a41863340d17ade1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListQueueTags

## Description
One root cause, in the component that renders SQS's InvalidAddress refusal message. This REOPENS the same replay key as the RESOLVED issue 20261229T045114Z-sqs-the-invalidaddress-message-names-the-emulator-s.md (Issue-Key: sqs|ListQueueTags|4xx->4xx|$.message) — the current replay shows the divergence present again, and the cluster carries no owned_by and no stub_path, so no open issue owns it. The related resolved issues 20261225T031037Z, 20261227T143701Z, 20261229T125556Z and 20261218T012245Z touch the same renderer from the opposite direction (message naming the Region's public endpoint, and status inversions between InvalidAddress and QueueDoesNotExist) and none of them own this key either; the open issue 20270101T020403Z-sqs-queue-urls-announce-an-authority-the-emulator.md covers the queue-URL *builder* on success responses, not this refusal message.

Cause 1 of 1: ListQueueTags' InvalidAddress message interpolates the emulator's served endpoint instead of the QueueUrl the request carried.

AWS: Smithy (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json) binds InvalidAddress to ListQueueTags with errorKind client, httpError 404 and awsQueryError {code InvalidAddress, httpResponseCode 404}; ListQueueTags input member QueueUrl is a required String. The model does not state message text, so recorded behavior only for the wording: AWS answers HTTP 404 with $.__type 'com.amazonaws.sqs#InvalidAddress', header x-amzn-query-error 'InvalidAddress;Sender' and the message 'The address <address> is not valid for this endpoint.' The FIXED text is 'The address ' and ' is not valid for this endpoint.'; the single VARIABLE part is <address>, and the recording shows it is taken from the request — the queue-URL root the caller supplied in QueueUrl, echoed back verbatim. The recording's concrete authority is only the value that one request carried; the requirement is that the slot is sourced from the input member, whatever its value.

Emulator: status 404, $.__type and x-amzn-query-error are all correct; only the message diverges. The address slot is rendered from the emulator's OWN data-listener authority (the host:port the request arrived on) rather than from the request's QueueUrl, so every InvalidAddress refusal reads identically whatever address was rejected. The specific loopback host and ephemeral port in the replayed string are per-run values and are not themselves the defect — the defect is the SOURCE of the interpolated value.

Why: the entire diagnostic value of InvalidAddress is that it quotes the offending address, so a client that mis-forms a queue URL can see what it got wrong. A client or operator reading a message that names the serving endpoint corrects nothing, because the address named is not the one that failed; tooling that asserts the refusal names the rejected queue URL cannot pass against any endpoint.

Fix: the SQS queue-URL resolution/refusal path in the sqs service crate — at the point where the InvalidAddress error value is constructed, carry the request's QueueUrl member into the message template instead of formatting the request's own endpoint authority.

Traces: sqs-queue-url-forms-resolution-and-refusals#task#12 (cluster of 1; affected_count 1).

## Evidence
Wire corpus replay (trace set simparity-wire-aws-v1): emulator_up=true (/__admin/health answered 200 and the data listener accepts), bootstrap_signal=false; 1185 steps total, 1107 passed, 77 mismatched, 1 blocked, score 93.4%, 12 divergence clusters. Eleven of the twelve clusters carry an owned_by open issue; this one carries owned_by [] and stub_path "", so it is net-new.

Cause 1 — [mismatch] sqs-queue-url-forms-resolution-and-refusals#task#12, service sqs, operation ListQueueTags, expected status 404, actual status 404, affected_count 1:
  $.message: value_mismatch (expected 'The address https://sqs.us-west-2.amazonaws.com/ is not valid for this endpoint.', got 'The address https://127.0.0.1:44685/ is not valid for this endpoint.')

divergence_key: service=sqs|ListQueueTags|status=404->404|keys=$.message

Message breakdown — fixed text that MUST match: 'The address ' ... ' is not valid for this endpoint.' (present and correct in the emulator's response). Variable part that diverges: the address, which AWS takes from the request's QueueUrl member and the emulator takes from its own data-listener authority. The literal hosts and ports in both the expected and actual strings are environment-specific and are NOT the requirement. Status (404), $.__type ('com.amazonaws.sqs#InvalidAddress') and $headers.x-amzn-query-error ('InvalidAddress;Sender') all matched on this step and are not part of this finding.

Model basis: smithy_query(operation=ListQueueTags) on services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json — input {QueueUrl: String, required}; errors include InvalidAddress (client, httpError 404, awsQueryError InvalidAddress/404), QueueDoesNotExist (400, AWS.SimpleQueueService.NonExistentQueue).

## Steps to Reproduce
1. git_clone() the repo and let the wire harness build and boot the emulator from that checkout (health at /__admin/health, data listener accepting).
2. replay_wire_corpus() over trace set simparity-wire-aws-v1.
3. Re-replay fixture sqs-queue-url-forms-resolution-and-refusals, step task#12: ListQueueTags with a QueueUrl that is not a usable queue address for this endpoint (the bare queue-URL root form, no /<accountId>/<queueName> path).
4. Read the 404 response body's `message`.
5. Expected: 'The address <the QueueUrl value the request supplied> is not valid for this endpoint.' Actual: the same sentence with the emulator's own listener authority (https://<bind-host>:<port>/) substituted for the supplied address.
6. Confirm the fix by re-replaying that step and checking the interpolated address equals the request's QueueUrl member, not the endpoint the request arrived on. Status 404, __type com.amazonaws.sqs#InvalidAddress and x-amzn-query-error 'InvalidAddress;Sender' must stay as they are.
