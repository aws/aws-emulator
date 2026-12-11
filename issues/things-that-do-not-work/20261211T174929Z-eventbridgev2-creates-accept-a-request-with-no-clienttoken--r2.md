Issue-Source: trace-sweep-divergence
Issue-Trace: eventbridgev2-create-event-bus-validation-errors
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eventbridgev2-create-event-bus-validation-errors eventbridgev2-event-source-and-subscriber-reference-missing-bus
Issue-Shape-Id: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Key: eventbridgev2|CreateEventBus|4xx->2xx|$.Message
Issue-Key: eventbridgev2|CreateEventBus|4xx->2xx|$.__type
Issue-Key: eventbridgev2|CreateEventBus|4xx->2xx|status
Issue-Key: eventbridgev2|CreateEventSource|4xx->4xx|$.Message
Issue-Key: eventbridgev2|CreateEventSource|4xx->4xx|$.__type
Issue-Key: eventbridgev2|CreateEventSource|4xx->4xx|status
Issue-Key: eventbridgev2|CreateSubscriber|4xx->4xx|$.Message
Issue-Key: eventbridgev2|CreateSubscriber|4xx->4xx|$.__type
Issue-Key: eventbridgev2|CreateSubscriber|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Trace-Services: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Commit: 45c41a49ced8b5006c1e832d15ef1b0d12b047d4

# eventbridgev2 creates accept a request with no ClientToken instead of refusing it 400 InvalidInputException "ClientToken is required"

> _Note: this issue was identified against the code base at commit `45c41a49ced8b5006c1e832d15ef1b0d12b047d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventBus

## Description
Three causes, one shared fault: the eventbridgev2 input-validation front door states NO requirement for the idempotency-token member, so a create whose wire request carries no ClientToken at all is admitted. AWS refuses that request class, before it looks at any resource, with HTTP 400 InvalidInputException and the message "ClientToken is required". The emulator instead either performs the create (CreateEventBus, 200) or falls through to its state lookup and answers a resource error (CreateEventSource / CreateSubscriber, 404 ResourceNotFoundException), so both the status and the error class diverge, and on CreateEventBus a resource is minted that AWS never created.

About the message: "ClientToken is required" is this error class's FIXED text in its entirety — the only name in it, ClientToken, is the member as the model spells it (not a value from the request), and there is no variable part. The error code is InvalidInputException (the recorded response carries it as __type "com.amazon.nexus.v20250515.exceptions#InvalidInputException", i.e. the shape name under the service's own exception namespace), on InvalidInputException's modelled @httpError 400. Note this requirement is about the value PRESENT ON THE WIRE: an SDK fills @idempotencyToken automatically, which is why the recorded happy-path creates (e.g. eventbridgev2-subscriber-delivers-published-event-to-sqs#task#4, which passes today) carry a token and are answered 200, while these three hand-built requests that send none are refused. The fix must not re-break that: a request that DOES state a usable token keeps being served.

Cause 1 of 3 — CreateEventBus (fixture eventbridgev2-create-event-bus-validation-errors, step task#1).
AWS: Smithy (com.amazonaws.eventbridgev2#CreateEventBus) models ClientToken as @idempotencyToken, @length 1..64, @pattern ^[\u0021-\u007E]+$, and declares InvalidInputException (@error client, @httpError 400, single member Message, "A request parameter is missing or not valid.") among its errors. The model does not itself state that the member must be present, so for presence this is recorded behavior only: the recording of a CreateEventBus submitted with no ClientToken is HTTP 400, __type com.amazon.nexus.v20250515.exceptions#InvalidInputException, Message "ClientToken is required".
Emulator: answers HTTP 200 and mints the event bus — the replay reports status expected 400 got 200, with $.__type and $.Message both absent from the response body.
Why: a client that omits the token (a raw HTTP caller, a hand-rolled signer, or an SDK path that does not auto-fill it) gets a bus created against AWS's refusal. Its error handling never sees InvalidInputException, and worse, a retry of what the client believes failed is a second un-deduplicated create, because there is no token to make the create idempotent.
Fix: the CreateEventBus input-validation path — the service's refusal front door, services/service-com-amazonaws-eventbridgev2-awseventsv2/src/service/validation.rs (its ModelledInputRefusal / refusal_table registration for CreateEventBus), which deliberately enforces the model's constraints only and so lets an absent ClientToken through; the handler's own idempotency read (src/ops/create_event_bus.rs) already assumes such a request was refused ahead of it.

Cause 2 of 3 — CreateEventSource (fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#2).
AWS: Smithy (CreateEventSource) models the same ClientToken member (@idempotencyToken, @length 1..64, @pattern ^[\u0021-\u007E]+$) and declares BOTH InvalidInputException (400) and ResourceNotFoundException (404). The recording shows the parameter refusal WINNING over resource resolution: a CreateEventSource that omits ClientToken and names an EventBusArn for a bus that does not exist is answered 400 / InvalidInputException / "ClientToken is required", not 404. So AWS validates the request's own parameters before it resolves the referenced bus; whether the bus exists is not reached.
Emulator: answers HTTP 404 with __type "ResourceNotFoundException" and Message "Event bus not found: <bus-name>" (replay: status expected 400 got 404; $.__type expected com.amazon.nexus.v20250515.exceptions#InvalidInputException got ResourceNotFoundException; $.Message expected "ClientToken is required" got the bus-not-found text, whose bus name is a value from the request, not part of the requirement).
Why: the client is told the wrong thing about its own bug. ResourceNotFoundException is a non-retryable "create the bus first" signal, so a caller fixes or provisions the bus and resubmits the same malformed request, which AWS still refuses; the actual defect (a missing required parameter) is never surfaced.
Fix: the CreateEventSource validation path — the same front door in src/service/validation.rs must state the ClientToken requirement so the refusal is decided from the request alone, ahead of the store; the bus lookup in src/ops/create_event_source.rs (reserve(), which returns ResourceNotFoundException from state.bus(...) first) must stay behind it.

Cause 3 of 3 — CreateSubscriber (fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#3).
AWS: Smithy (CreateSubscriber) models the same ClientToken member and declares InvalidInputException (400) and ResourceNotFoundException (404). Recorded behavior, same class as cause 2: a CreateSubscriber omitting ClientToken whose EventBusArn names a nonexistent bus is answered 400 / InvalidInputException / "ClientToken is required".
Emulator: answers HTTP 404 with __type "ResourceNotFoundException" and Message "Event bus not found: <bus-name>" (replay: status expected 400 got 404, with the same two body mismatches).
Why: same consequence as cause 2 — the subscriber create reports a missing bus instead of a missing parameter, and a client relying on AWS's precedence will loop on the wrong remedy. A subscriber created later with no token is also not idempotent on retry.
Fix: the CreateSubscriber validation path in src/service/validation.rs, ahead of the bus resolution in src/ops/create_subscriber.rs.

Related open issues that do NOT cover this: 20261210T215430Z-eventbridgev2-createeventbus-refuses-a-valid-create-with-400 is the inverse direction (a valid create refused 400) and its remedy — removing the token requirement outright, as src/service/validation.rs now documents — is what leaves these three steps diverging; the PutRawEvents, GetResourcePolicy and SNS-target subscriber issues concern other operations and other refusal classes.

Traces: eventbridgev2-create-event-bus-validation-errors#task#1; eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#2; eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#3.

## Evidence
Replay of corpus simparity-wire-aws-v1 (emulator up, 212 steps, 209 passed, 3 mismatched):

1) fixture eventbridgev2-create-event-bus-validation-errors, step task#1, operation CreateEventBus, service eventbridgev2, verdict mismatch:
   status: expected 400, got 200
   $.__type: missing (expected 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', got None)
   $.Message: missing (expected 'ClientToken is required', got None)

2) fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#2, operation CreateEventSource, verdict mismatch:
   status: expected 400, got 404
   $.__type: value_mismatch (expected 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', got 'ResourceNotFoundException')
   $.Message: value_mismatch (expected 'ClientToken is required', got 'Event bus not found: <requested bus name>')

3) fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#3, operation CreateSubscriber, verdict mismatch:
   status: expected 400, got 404
   $.__type: value_mismatch (expected 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', got 'ResourceNotFoundException')
   $.Message: value_mismatch (expected 'ClientToken is required', got 'Event bus not found: <requested bus name>')

Expected (AWS, recorded) for all three: HTTP 400, error code InvalidInputException, Message exactly "ClientToken is required" (fixed text; no request- or state-derived parts).
Actual (emulator): 200 with the bus created (CreateEventBus), or 404 ResourceNotFoundException naming the missing bus (CreateEventSource, CreateSubscriber).

Model evidence: smithy_query(query="operation", operation="CreateEventBus,CreateEventSource,CreateSubscriber", model_path="services/service-com-amazonaws-eventbridgev2-awseventsv2/smithy-model/com-amazonaws-eventbridgev2-awseventsv2.json") — each input declares ClientToken (ClientToken, @idempotencyToken, @length 1..64, @pattern ^[\u0021-\u007E]+$); errors include InvalidInputException @httpError 400 for all three and ResourceNotFoundException @httpError 404 for CreateEventSource/CreateSubscriber.
Code evidence: services/service-com-amazonaws-eventbridgev2-awseventsv2/src/service/validation.rs lines 48-60 state that a call declaring ClientToken is SERVED when the request states no value for it, and lines 370-401 register all three creates through that model-constraints-only door; src/ops/create_event_source.rs lines 435-463 resolve the bus (ResourceNotFoundException) before reading the token and comment that "A create that states no usable token in that member was refused for the parameter before the store was taken" — a refusal nothing now performs.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture eventbridgev2-create-event-bus-validation-errors step task#1 sends CreateEventBus to the eventbridgev2 endpoint with a valid Name and NO ClientToken member on the wire. Observe HTTP 200 with the bus minted, instead of HTTP 400 / InvalidInputException / "ClientToken is required".
3. Fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus step task#2 sends CreateEventSource with its required Name/Configuration, an EventBusArn whose bus does not exist, and NO ClientToken. Observe HTTP 404 with __type ResourceNotFoundException and "Event bus not found: ...", instead of HTTP 400 / InvalidInputException / "ClientToken is required".
4. Step task#3 of the same fixture sends CreateSubscriber with its required Name/EventBusArn/InvokeConfiguration against the same nonexistent bus and NO ClientToken. Observe the same 404 ResourceNotFoundException instead of the 400 refusal.
5. Regression guard: repeat each call WITH a ClientToken inside @length 1..64 and matching ^[\u0021-\u007E]+$ — those must still be served (CreateEventBus 200 in CREATING, as fixture eventbridgev2-subscriber-delivers-published-event-to-sqs#task#4 requires), and a repeat with the same token must still replay idempotently.
