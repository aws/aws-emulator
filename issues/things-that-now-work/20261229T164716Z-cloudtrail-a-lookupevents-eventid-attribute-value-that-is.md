Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail.lookup-events-event-id-value-must-be-a-uuid-rejected
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail.lookup-events-event-id-value-must-be-a-uuid-rejected|_refusal#23|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# cloudtrail: a LookupEvents EventId attribute value that is not a hyphenated UUID is accepted and answered with zero events instead of refused with InvalidLookupAttributesException

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
Cause 1 of 1: LookupEvents does not validate the value of an `EventId` lookup attribute.

AWS: LookupEvents takes at most one LookupAttribute, and when its AttributeKey is `EventId` the AttributeValue must be a hyphenated UUID. A value that is not one — a braced form `{<uuid>}`, an unhyphenated form, a value with a leading space, a truncated UUID, or a `urn:uuid:<uuid>` form — is refused with HTTP 400 and error code `InvalidLookupAttributesException`, message `EventId must be a valid UUID.` (the whole message is fixed text for this error class; it carries no value from the request). Smithy: LookupEvents errors include `InvalidLookupAttributesException` (client error, httpError 400, awsQueryError code `InvalidLookupAttributes`). A value that IS a well-formed UUID is accepted even when no event carries it (zero events), and matching is case-sensitive, so an upper-cased spelling of a real EventId matches nothing.

Emulator: every malformed spelling is accepted. The call returns HTTP 200 with `Events: []` — the check's helper reports `the lookup was accepted with 0 events instead of refused`. The emulator therefore treats "not a UUID" and "a UUID nothing matches" as the same outcome.

Why: a client that distinguishes a bad request from an empty result by catching `InvalidLookupAttributesException` (console filters, audit tooling that validates user-supplied event ids, paginating lookups that retry on the refusal) is told its malformed input succeeded and silently reports "no such event" for a request AWS would reject, so the input defect is never surfaced.

Fix: the LookupEvents handler's lookup-attribute validation — the per-AttributeKey value check that must reject a non-UUID `EventId` with InvalidLookupAttributesException(400) before any lookup is performed.

Traces: cloudtrail.lookup-events-event-id-value-must-be-a-uuid-rejected (the positive controls in the same check — this run's own EventId resolving to exactly one record, an upper-cased and an unused UUID matching none — all held; only the five malformed spellings were wrongly accepted).

## Evidence
Verdict mismatch. Detail: `AssertionError: the lookup was accepted with 0 events instead of refused` raised from the check's `_refusal` helper, which asserts the refusal is exactly `("InvalidLookupAttributesException", "EventId must be a valid UUID.")`.

Expected: HTTP 400, Error.Code `InvalidLookupAttributesException`, Error.Message `EventId must be a valid UUID.` for each of the braced, unhyphenated, leading-space, truncated and urn-form spellings of a valid EventId.
Actual: HTTP 200 with an empty `Events` list for the first of those spellings.

## Steps to Reproduce
1. Call cloudtrail.lookup_events(LookupAttributes=[{"AttributeKey": "EventId", "AttributeValue": "<a valid lower-case hyphenated UUID>"}]) — accepted (zero or one event), as AWS does.
2. Call cloudtrail.lookup_events(LookupAttributes=[{"AttributeKey": "EventId", "AttributeValue": "{<that UUID>}"}]).
3. AWS refuses with 400 InvalidLookupAttributesException / "EventId must be a valid UUID."; the emulator answers 200 with Events: [].
4. Repeat with the unhyphenated UUID, " <uuid>" (leading space), the UUID with its last character cut, and "urn:uuid:<uuid>" — all are accepted.
