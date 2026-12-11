Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-schema-listing-membership
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-schema-listing-membership
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|ListSchemas|2xx->2xx|$.schemas[name="sim2real-probe-pers-lst-sch-00a78582"].creationDateTime
Issue-Key: personalize|ListSchemas|2xx->2xx|$.schemas[name="sim2real-probe-pers-lst-sch-00a78582"].lastUpdatedDateTime
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 5ca2aadffc6962f684448388cd41cc4fb67a01a8

# ListSchemas schema summaries carry sub-millisecond timestamp precision AWS never returns

> _Note: this issue was identified against the code base at commit `5ca2aadffc6962f684448388cd41cc4fb67a01a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSchemas

## Description
ListSchemas serialises the Date members of every returned schema summary with more sub-second precision than the shape AWS returns, so the member value never has the recorded timestamp shape even though the HTTP status matches (200 vs 200). 1 cause.

Cause 1 of 1: $.schemas[*].creationDateTime and $.schemas[*].lastUpdatedDateTime are emitted as epoch-second numbers with sub-millisecond (microsecond/nanosecond-derived) fractional digits.
AWS: Smithy ListSchemas -> ListSchemasResponse.schemas (Schemas, length 0-100) of DatasetSchemaSummary, whose creationDateTime and lastUpdatedDateTime both target `Date` (type timestamp) with no `timestampFormat` override ("The date and time (in Unix time) that the schema was created / was last updated"). Under awsJson1_1 a timestamp with no override is serialised as epoch seconds, and the recorded response carries these as epoch-second numbers whose SHAPE the corpus asserts; the literal instant is per-run, so the fixture records it as '<shaped-not-asserted>' — recorded behavior only for the precision. Hypothesis: the asserted shape is epoch seconds at AWS's at-most-millisecond resolution (no more than three fractional digits). The requirement is that the number match that recorded timestamp shape, never that it equal any one run's instant. No status, error code or error message is involved: the step is 200 vs 200 and only the generated value's shape diverges.
Emulator: it returns the raw f64 conversion of the stored instant — seven fractional digits — for both members of each listed schema, so the shape assertion fails on every ListSchemas page that contains a schema.
Why: a client that round-trips the value (persisting it, re-sending it, or comparing it with a timestamp obtained from another AWS API) sees a precision the real service never produces; strict deserialisers that map epoch seconds onto a millisecond-resolution instant, and consumers that render or hash the raw JSON number, disagree with AWS. It also leaks the emulator's wall-clock resolution through a modelled value.
Fix: the shared timestamp serialisation helper the Personalize read handlers funnel through — the SystemTime -> aws_smithy_types::DateTime conversion in the service's state module (see Traces for file/line) — must construct the DateTime at AWS's epoch-seconds resolution rather than from the full as_secs_f64 value; ListSchemas and the other Describe*/List* outputs then inherit the correct shape.
Related open issue: 20261210T064126Z-personalize-mints-response-values-with-the-wrong-shape.md describes the same serialisation fault and lists a ListSchemas Issue-Key, but that key embeds a per-run generated schema name (sim2real-probe-pers-lst-sch-105c87e2), so it does not own this replay's ListSchemas cluster (sim2real-probe-pers-lst-sch-00a78582) and the replay reported it unowned. It is filed here with its own replay key and the two should be closed together.
Traces: personalize-schema-listing-membership#task#2 (ListSchemas, 200 vs 200). Code: services/service-com-amazonaws-personalize-amazonpersonalize/src/state.rs lines 451-457 (`timestamp_of`, `DateTime::from_secs_f64(since_epoch.as_secs_f64())`).

## Evidence
Cause 1 — personalize-schema-listing-membership#task#2, ListSchemas, expected status 200, actual status 200, verdict mismatch:
  "$.schemas[name=\"sim2real-probe-pers-lst-sch-00a78582\"].creationDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796923903.4571748)"
  "$.schemas[name=\"sim2real-probe-pers-lst-sch-00a78582\"].lastUpdatedDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796923903.4571748)"
Expected: an epoch-seconds number with the recorded timestamp shape (at most millisecond resolution). Actual: an epoch-seconds number with seven fractional digits. The schema name in the JSON path and the numeric instant are per-run values, not part of the requirement; the requirement is the fractional-digit shape of the Date member. No error code or error message is involved (the response is a successful 200).

## Steps to Reproduce
1. CreateSchema(name=<n>, schema=<avro schema json>) against the emulator's Personalize endpoint.
2. Call ListSchemas and locate the entry whose `name` is <n>.
3. Read $.schemas[...].creationDateTime and $.schemas[...].lastUpdatedDateTime: both are epoch-seconds numbers carrying sub-millisecond (seven-digit) fractional precision instead of the at-most-millisecond shape AWS returns.
Equivalently: replay fixture personalize-schema-listing-membership, step task#2.
