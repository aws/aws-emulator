Issue-Source: trace-sweep-divergence
Issue-Trace: cloudtrail-trail-event-aggregation-configuration-round-trip
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudtrail-trail-event-aggregation-configuration-round-trip cloudtrail-trail-logging-start-stop-with-data-selectors cloudtrail-trail-status-across-logging-transitions
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail|GetEventConfiguration|2xx->2xx|$.AggregationConfigurations
Issue-Key: cloudtrail|PutEventConfiguration|2xx->2xx|$.AggregationConfigurations
Issue-Key: cloudtrail|PutEventConfiguration|4xx->4xx|$.message
Issue-Key: cloudtrail|GetTrailStatus|2xx->2xx|$.StartLoggingTime
Issue-Key: cloudtrail|GetTrailStatus|2xx->2xx|$.StopLoggingTime
Issue-Commit: 87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74

# cloudtrail event-configuration and trail-status responses omit modeled members and misrender instants (5 causes)

> _Note: this issue was identified against the code base at commit `87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEventConfiguration

## Description
Five net-new causes in what the event-configuration and trail-status read paths put on the wire: a modeled list member is omitted where AWS reports it empty, one refusal is reworded, and the trail-status instants are rendered in a shape the corpus does not accept. Every cause below must be closed before this issue is submitted.

Cause 1 of 5: GetEventConfiguration omits AggregationConfigurations.
AWS: GetEventConfigurationResponse models AggregationConfigurations (list of AggregationConfiguration, @length 0..1) (Smithy: GetEventConfiguration output). For a trail with no aggregation configured the recorded 200 response carries the member as an EMPTY LIST ([]), not as an absent member.
Emulator: the member is missing from the JSON body entirely.
Why: a client that reads response.AggregationConfigurations gets null/undefined where AWS gives an empty list, so iterating it throws or the client must special-case the emulator; code that distinguishes "configured with nothing" from "not reported" reads the wrong answer.
Fix: the GetEventConfiguration handler/serializer - always emit the list member, empty when nothing is configured.
Traces: cloudtrail-trail-event-aggregation-configuration-round-trip#task#5 (and #task#11).

Cause 2 of 5: PutEventConfiguration's success echo omits AggregationConfigurations the same way.
AWS: PutEventConfigurationResponse models the same AggregationConfigurations member, and the recorded 200 echo carries it as an empty list ([]) when the configuration holds none.
Emulator: the member is absent from the response body.
Why: as cause 1, on the write path - a client reading back what it just put cannot tell an empty configuration from an unreported one.
Fix: the PutEventConfiguration handler/serializer - echo the list member, empty when nothing is configured.
Traces: cloudtrail-trail-event-aggregation-configuration-round-trip#task#10.

Cause 3 of 5: PutEventConfiguration rewords the invalid-parameter refusal.
AWS: PutEventConfiguration models InvalidParameterException (httpError 400). For a request that supplies no aggregation configurations the recorded answer is 400 with `message` "Parameter is invalid" - the whole sentence is fixed text, with no member name or value interpolated. Status and error class already match.
Emulator: `message` "You must specify the aggregation configurations." - an emulator-authored sentence.
Why: clients and tests matching the service's message see text AWS never emits for this error class.
Fix: the PutEventConfiguration validation path's message for InvalidParameterException.
Traces: cloudtrail-trail-event-aggregation-configuration-round-trip#task#8.

Cause 4 of 5: GetTrailStatus renders StartLoggingTime in a shape the corpus does not accept.
AWS: recorded behavior only - the corpus asserts the SHAPE of GetTrailStatus's Date members rather than their per-run value (expected "<shaped-not-asserted>"), and every recorded CloudTrail Date member is a whole-second epoch number (the fraction is .0, e.g. the ValidityStartTime/ValidityEndTime values in the same corpus). Smithy: GetTrailStatus output StartLoggingTime targets Date (timestamp).
Emulator: emits a sub-second fractional epoch derived straight from the host clock (e.g. 1796810428.6821234), which fails the step's shape assertion. This is NOT a complaint about the instant itself (a per-run clock value is not asserted) - it is the rendered form of the number.
Why: a client that formats or compares the reported instant - or an SDK/assertion that expects CloudTrail's whole-second epoch rendering - gets a value whose shape no AWS response has.
Fix: the GetTrailStatus handler/serializer where the stored instant is converted to the response timestamp (the Date members built from state), so the instant is rendered as AWS renders it.
Traces: cloudtrail-trail-logging-start-stop-with-data-selectors#task#10 (cluster also covers cloudtrail-trail-status-across-logging-transitions#task#7); code: services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/get_trail_status.rs lines 266-267.

Cause 5 of 5: the same shape defect on StopLoggingTime (and StartLoggingTime) after logging has been stopped.
AWS: as cause 4 - both StartLoggingTime and StopLoggingTime are shape-asserted and both are recorded as whole-second epoch numbers.
Emulator: both are emitted as sub-second fractional epochs (e.g. 1796810428.6821234 and 1796810428.6970413) and both fail the step's shape assertion.
Why: as cause 4, for the stop-logging leg of the status report.
Fix: as cause 4 - the same conversion covers both members; listed separately because it is its own replayed assertion and must be re-run.
Traces: cloudtrail-trail-logging-start-stop-with-data-selectors#task#12 (cluster also covers cloudtrail-trail-status-across-logging-transitions#task#9).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout:
- cloudtrail-trail-event-aggregation-configuration-round-trip#task#5 (GetEventConfiguration, cluster also #task#11): $.AggregationConfigurations missing (expected [], got None), status 200 both sides.
- cloudtrail-trail-event-aggregation-configuration-round-trip#task#10 (PutEventConfiguration): $.AggregationConfigurations missing (expected [], got None), status 200 both sides.
- cloudtrail-trail-event-aggregation-configuration-round-trip#task#8 (PutEventConfiguration): $.message expected "Parameter is invalid", got "You must specify the aggregation configurations." (400 both sides).
- cloudtrail-trail-logging-start-stop-with-data-selectors#task#10 (GetTrailStatus, cluster also cloudtrail-trail-status-across-logging-transitions#task#7): $.StartLoggingTime expected '<shaped-not-asserted>', got 1796810428.6821234.
- cloudtrail-trail-logging-start-stop-with-data-selectors#task#12 (GetTrailStatus, cluster also cloudtrail-trail-status-across-logging-transitions#task#9): $.StartLoggingTime and $.StopLoggingTime expected '<shaped-not-asserted>', got 1796810428.6821234 and 1796810428.6970413.
All clusters report verdict=mismatch with empty stub_path and empty owned_by.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout.
2. Run replay_wire_corpus on simparity-wire-aws-v1 and read the service=cloudtrail clusters for GetEventConfiguration, PutEventConfiguration and GetTrailStatus.
3. By hand: (a) CreateTrail, then GetEventConfiguration for it -> expect "AggregationConfigurations": [] in the 200 body, observe the member absent; (b) PutEventConfiguration with MaxEventSize/ContextKeySelectors only -> expect the same empty list in the echo, observe it absent; (c) PutEventConfiguration with no aggregation configurations where the recording shows the refusal -> expect 400 message "Parameter is invalid", observe "You must specify the aggregation configurations."; (d) StartLogging then GetTrailStatus, and StopLogging then GetTrailStatus -> compare the rendered shape of StartLoggingTime/StopLoggingTime against the recorded whole-second epoch form (the value itself is not asserted).
