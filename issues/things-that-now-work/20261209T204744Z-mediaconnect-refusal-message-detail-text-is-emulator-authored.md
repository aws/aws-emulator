Issue-Source: trace-sweep-divergence
Issue-Trace: mediaconnect-offering-list-and-describe
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediaconnect-offering-list-and-describe mediaconnect-reservation-list-and-lookup-bounds
Issue-Shape-Id: com.amazonaws.mediaconnect#MediaConnect
Issue-Key: mediaconnect|DescribeOffering|4xx->4xx|$.message
Issue-Key: mediaconnect|ListReservations|4xx->4xx|$.message
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# mediaconnect: refusal message detail text is emulator-authored on DescribeOffering and ListReservations (2 causes)

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeOffering

## Description
Two net-new WIRE causes found replaying the wire fixture corpus simparity-wire-aws-v1 against the MediaConnect emulator (61/132 steps passed, 46.2%). Both belong to service `mediaconnect`. In both cases the HTTP status and the error code already agree with AWS; only the message DETAIL inside this service's refusal envelope is the emulator's own text. The MediaConnect model states that the precise meaning of BadRequestException/NotFoundException is documented in the error message, so the message is part of the contract clients read. BOTH causes must be closed before this issue is submitted.

=== Cause 1 of 2: DescribeOffering's not-found message echoes the requested ARN instead of AWS's fixed detail ===
AWS: Smithy model services/service-com-amazonaws-mediaconnect-mediaconnect/smithy-model/com-amazonaws-mediaconnect-mediaconnect.json — DescribeOffering, GET /v1/offerings/{OfferingArn} (`OfferingArn` is @required @httpLabel), success 200 with `Offering` (jsonName `offering`); modelled client errors BadRequestException (400), NotFoundException (404), TooManyRequestsException (429). Recorded behavior: reading an offering id the Region does not list is refused with HTTP 404, error code `NotFoundException` and message 'Not found: Offering not found'. The WHOLE string is fixed text for this error class — the service's `Not found: ` envelope wrapping the fixed detail `Offering not found`. There is no variable part: nothing from the request is interpolated.
Emulator: answers HTTP 404 with error code `NotFoundException` (status and code agree) but the message is `Not found: ` + the OfferingArn taken from the request — in the recorded run 'Not found: arn:aws:mediaconnect:us-west-2:offering:00000001', where the ARN is purely the caller's input reflected back (that particular ARN is this run's value, not part of the requirement).
Why: a client or operator matching MediaConnect's refusal text cannot recognise the message, cannot tell 'no such offering in this Region' from a resolvable-but-missing resource, and sees arbitrary caller-controlled input echoed into an error body.
Fix: the DescribeOffering handler's not-found path (services/service-com-amazonaws-mediaconnect-mediaconnect/src/ops/describe_offering.rs) and the shared NotFoundException message construction — emit the fixed detail `Offering not found` inside the `Not found: ` envelope instead of formatting the request's ARN into the message.
Note: the open behavioral issue 20261209T084031Z-mediaconnect-2-causes-union-typed-configuration-input-is.md describes this same DescribeOffering message as its Cause 2, but it is a behavioral-corpus issue and carries no `fixture#step` wire replay key, so this fixture step is ungated by it and is filed here. The resolved issue 20261029T221313Z-mediaconnect-read-paths-return-emulator-authored-content-a.md covered the echo pattern for DescribeFlow and the ListOfferings catalog, not DescribeOffering.
Traces: mediaconnect-offering-list-and-describe#task#3.

=== Cause 2 of 2: ListReservations' maxResults refusal uses the generic constraint template instead of MediaConnect's own detail ===
AWS: Smithy — ListReservations, GET /v1/reservations, success 200; input `MaxResults` is @httpQuery("maxResults") targeting MaxResults with @range(min 1, max 1000); modelled client errors BadRequestException (400) and TooManyRequestsException (429). Recorded behavior: maxResults=0 is refused with HTTP 400 and the message "Validation failed:\n'maxResults' must be bigger than 0 (value: 0)". The fixed text is the `Validation failed:\n` envelope plus the template "'<member>' must be bigger than 0 (value: <value>)"; the variable parts are the wire member name from the request (`maxResults`) and the rejected value from the request (0 here) — that 0 is this run's value filling the template, not part of it.
Emulator: answers HTTP 400 (status agrees) with the envelope but the generic modelled-constraint detail "Validation failed:\nValue '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1" — a Smithy-range template, not MediaConnect's wording, with the value and the member in the other order and a different sentence.
Why: callers and operators that parse or log MediaConnect's documented refusal prose misread the refusal, and tooling that distinguishes MediaConnect's own page-size rule from a generic framework constraint failure cannot do so. Only the detail text diverges, so the defect is invisible to status/code checks and silently wrong for anyone reading the message.
Fix: the ListReservations handler's maxResults validation and this service's shared validation-message construction — render the page-size refusal as "'<member>' must be bigger than 0 (value: <value>)" inside the `Validation failed:\n` envelope rather than letting the generic @range constraint template reach the client.
Traces: mediaconnect-reservation-list-and-lookup-bounds#task#3.

## Evidence
Wire replay summary (trace set simparity-wire-aws-v1): emulator_up true, 16 fixtures replayed, 132 steps — 61 passed, 17 mismatched, 54 blocked, score 46.2%. Both clusters below report verdict `mismatch` with expected_status == actual_status, carry no stub_path and are not owned by any open issue.

Cause 1 — mediaconnect-offering-list-and-describe#task#3, DescribeOffering (expected 404, actual 404):
  $.message: value_mismatch
  expected: 'Not found: Offering not found'      [whole string fixed text]
  actual:   'Not found: arn:aws:mediaconnect:us-west-2:offering:00000001'   [envelope + the ARN taken from the request; the ARN is this run's value]

Cause 2 — mediaconnect-reservation-list-and-lookup-bounds#task#3, ListReservations with maxResults=0 (expected 400, actual 400):
  $.message: value_mismatch
  expected: "Validation failed:\n'maxResults' must be bigger than 0 (value: 0)"   [fixed envelope + template; 'maxResults' and 0 come from the request]
  actual:   "Validation failed:\nValue '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1"

## Steps to Reproduce
Boot the emulator and replay the wire corpus (replay_wire_corpus), or exercise each cause directly against the emulator's mediaconnect endpoint:

Cause 1: GET /v1/offerings/{OfferingArn} with an offering ARN the Region does not list (e.g. take a listed ARN from GET /v1/offerings and increment its trailing numeric offering id until it is absent from the listing) -> the response is 404 NotFoundException; compare Error.Message to 'Not found: Offering not found'. The emulator answers 'Not found: <the ARN you passed>'.

Cause 2: GET /v1/reservations?maxResults=0 -> the response is 400; compare Error.Message to "Validation failed:\n'maxResults' must be bigger than 0 (value: 0)". The emulator answers the generic Smithy @range constraint sentence "Validation failed:\nValue '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
