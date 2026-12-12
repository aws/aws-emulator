Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|ListConfigurations|2xx->2xx|$.configurations[arn="arn:aws:kafka:us-west-2:000000000000:configuration/sim2real-probe-kafka-ts-b54e936c/06d82f19-55a4-4133-b19e-a0510baa8f4e-1"].creationTime
Issue-Key: kafka|ListConfigurations|2xx->2xx|$.configurations[arn="arn:aws:kafka:us-west-2:000000000000:configuration/sim2real-probe-kafka-ts-b54e936c/06d82f19-55a4-4133-b19e-a0510baa8f4e-1"].latestRevision.creationTime
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 74e7c75dc101120f535799f54efb1c2599875a04

# Configuration list path emits sub-millisecond creationTime precision unmatched by MSK

> _Note: this issue was identified against the code base at commit `74e7c75dc101120f535799f54efb1c2599875a04`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConfigurations

## Description
The MSK (kafka) emulator answers ListConfigurations with HTTP 200 and a well-formed body, but renders the configuration timestamps in each list element with more fractional-second precision than MSK ever emits. The single-configuration read paths (DescribeConfiguration, DescribeConfigurationRevision) have the same defect and are already gated by an open issue; the LIST path is asserted on its own JSONPath and is NOT gated, so it is filed here.

Cause 1 of 1: ListConfigurations element creationTime and latestRevision.creationTime are serialized with six fractional-second digits instead of three.

AWS: Smithy ListConfigurations is GET /v1/configurations with success code 200; its output member Configurations targets com.amazonaws.kafka#__listOfConfiguration with jsonName 'configurations'. Smithy Configuration.CreationTime targets com.amazonaws.kafka#__timestampIso8601, jsonName 'creationTime', required, @timestampFormat 'date-time' (RFC3339); Configuration.LatestRevision targets com.amazonaws.kafka#ConfigurationRevision, whose CreationTime is the same __timestampIso8601 with jsonName 'creationTime', required, 'date-time'. The model fixes the format family but not the fractional precision, so for precision this is recorded behavior only: MSK accepts up to nine fractional digits on the CreateConfiguration write and renders the value on every read as a UTC RFC3339 instant with exactly THREE fractional digits and a 'Z' offset, i.e. the fixed shape <yyyy>-<mm>-<dd>T<hh>:<mm>:<ss>.<mmm>Z. The requirement is that serialized shape — three fractional digits, UTC 'Z' — for every element of the list and for the nested latestRevision. The instant itself is a per-run value and is not a requirement.

Emulator: for the created configuration's element it serializes both $.configurations[*].creationTime and $.configurations[*].latestRevision.creationTime with SIX fractional digits (this run produced '2026-12-12T03:45:09.467389Z' and '2026-12-12T03:45:09.484203Z' — the digit count is the defect, the instants are per-run values). Status is 200 on both sides, so only the rendered precision diverges.

Why: a client that parses, string-compares, sorts or round-trips MSK configuration timestamps taken from the paginated list path sees a precision AWS never emits. Fixed-width RFC3339 parsers reject it, golden-file and response-diff comparisons fail, and tooling that correlates a ListConfigurations element against the corresponding DescribeConfiguration result gets two different string renderings of one instant. Because the list path and the describe paths are asserted independently, a client that only paginates configurations stays broken even once the describe paths are corrected.

Fix: the serializer for the ListConfigurations response — the shared kafka __timestampIso8601 rendering used by the configuration read paths. Truncate or round to milliseconds before rendering and apply the same rendering to the nested latestRevision.creationTime inside each Configuration element.

Traces: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read#task#7.

Related open issues (none of which the replay report reports as owning this step): 20261209T105328Z-kafka-msk-read-responses-omit-server-side-defaults-and.md (mentions the precision defect in prose and gates the DescribeConfiguration/DescribeConfigurationRevision steps of this same fixture), 20261210T012754Z, 20261211T102418Z, 20261211T163822Z, 20261211T203150Z and 20261212T013056Z (all describing this ListConfigurations precision defect). Their recorded replay keys embed the per-run configuration ARN inside the JSONPath ($.configurations[arn="..."].creationTime), and that ARN changes on every run, so the ownership match never succeeds and this step keeps replaying as un-owned. A fixer should close this once by fixing the shared millisecond rendering, and should treat the ARN-bearing replay keys as the reason this divergence has been re-filed repeatedly rather than as six separate defects.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true, 65 fixtures replayed, 300 steps, 271 passed, 29 mismatched, 0 errored, 0 blocked, score 90.3%, 15 divergence clusters.

Divergence cluster divergence_key 'service=kafka|ListConfigurations|status=200->200|keys=$.configurations[arn="..."].creationTime,$.configurations[arn="..."].latestRevision.creationTime', fixture kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read, step task#7, verdict mismatch, affected_count 1, stub_path (none), owned_by (none).

Expected (AWS recording) vs actual (emulator), both HTTP 200:
- $.configurations[arn="<configuration ARN>"].creationTime: expected the recorded UTC RFC3339 shape with exactly three fractional digits and a 'Z' suffix (reported as '<shaped-not-asserted>' because the instant is per-run); got a six-fractional-digit value, '2026-12-12T03:45:09.467389Z' in this run.
- $.configurations[arn="<configuration ARN>"].latestRevision.creationTime: same six-digit precision mismatch; got '2026-12-12T03:45:09.484203Z' in this run.

Model citations: ListConfigurations http {method GET, uri /v1/configurations, code 200}, output Configurations -> __listOfConfiguration (jsonName 'configurations'); Configuration.CreationTime -> com.amazonaws.kafka#__timestampIso8601 (jsonName 'creationTime', required, timestampFormat 'date-time'); Configuration.LatestRevision -> ConfigurationRevision with CreationTime of the same type and traits; com.amazonaws.kafka#__timestampIso8601 is a timestamp with timestampFormat 'date-time'.

The same fixture's steps task#3/task#4/task#5 (DescribeConfiguration, DescribeConfigurationRevision) show the identical six-digit rendering and are reported as owned by 20261209T105328Z-kafka-msk-read-responses-omit-server-side-defaults-and.md; step task#7 on the list path is reported un-owned.

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator, and replay trace set simparity-wire-aws-v1.
2. Run fixture kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read. Its earlier steps create an MSK configuration with CreateConfiguration using a creationTime carrying more than three fractional digits.
3. At step task#7 issue GET /v1/configurations (ListConfigurations) and locate the created configuration's element in $.configurations by its arn.
4. Count the fractional-second digits of that element's .creationTime and of its .latestRevision.creationTime. AWS renders exactly three digits with a 'Z' offset; the emulator renders six.
5. Confirm a fix by re-replaying kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read#task#7: the shape assertion on both JSONPaths must pass while the instants themselves remain per-run values.
