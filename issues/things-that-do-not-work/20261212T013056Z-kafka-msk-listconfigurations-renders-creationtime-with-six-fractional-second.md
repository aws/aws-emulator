Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|ListConfigurations|2xx->2xx|$.configurations[arn="arn:aws:kafka:us-west-2:000000000000:configuration/sim2real-probe-kafka-ts-c8d0f54f/51edbb40-b034-496a-9240-cc76507a0c1a-1"].creationTime
Issue-Key: kafka|ListConfigurations|2xx->2xx|$.configurations[arn="arn:aws:kafka:us-west-2:000000000000:configuration/sim2real-probe-kafka-ts-c8d0f54f/51edbb40-b034-496a-9240-cc76507a0c1a-1"].latestRevision.creationTime
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: bd15a0b0dfee094de194921072bad2e587f4bc19

# MSK ListConfigurations renders creationTime with six fractional-second digits instead of three

> _Note: this issue was identified against the code base at commit `bd15a0b0dfee094de194921072bad2e587f4bc19`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConfigurations

## Description
The MSK (kafka) emulator's ListConfigurations response serializes configuration timestamps with more fractional-second precision than MSK emits, so the returned list elements are well-formed (status 200) but wrongly shaped.

Cause 1 of 1 - ListConfigurations element creationTime / latestRevision.creationTime precision.
AWS: Smithy ListConfigurations (GET /v1/configurations, code 200) returns Configurations: __listOfConfiguration with jsonName 'configurations'. Smithy Configuration.CreationTime targets com.amazonaws.kafka#__timestampIso8601 with timestampFormat 'date-time' (RFC3339), jsonName 'creationTime', and is required; Configuration.LatestRevision targets ConfigurationRevision, whose CreationTime is the same __timestampIso8601. Recorded behavior only for the precision: MSK accepts up to nine fractional digits on write and renders the value on read as a UTC RFC3339 instant with exactly THREE fractional digits and a 'Z' offset, i.e. '<yyyy-mm-dd>T<hh:mm:ss>.<mmm>Z'. The requirement is that serialized shape - three fractional digits, UTC 'Z' - for every element of the list; the particular instant is a per-run value and is not asserted.
Emulator: emits six fractional digits for both $.configurations[*].creationTime and $.configurations[*].latestRevision.creationTime (the replayed step produced values of the form '2026-12-12T01:11:51.263516Z' and '2026-12-12T01:11:51.279019Z'), which fails the recorded shape assertion on the list path. Status is 200 on both sides.
Why: a client that parses, string-compares or round-trips MSK configuration timestamps obtained from the list path sees a precision AWS never emits; fixed-width RFC3339 parsers, golden-file/response-diff comparisons and tooling that correlates the list result against a describe result all break. Because the describe paths and the list path are asserted separately, a client paginating configurations is affected even if the single-configuration reads are corrected.
Fix: the serializer for the ListConfigurations response's Configuration elements (the shared kafka __timestampIso8601 rendering used by the configuration read paths) - truncate/round to milliseconds before rendering, and apply it to the nested latestRevision.creationTime as well.
Traces: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read#task#7.

Related open issue: 20261209T105328Z-kafka-msk-read-responses-omit-server-side-defaults-and.md describes the same precision defect and mentions ListConfigurations in its prose, but its recorded Issue-Key for ListConfigurations embeds a configuration ARN from a different run, so it does NOT carry this step's replay key and this step is not gated by it. It is filed separately here so the list path is actually re-replayed when the precision fix lands.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 65 fixtures, 300 steps, 270 passed, 29 mismatched, score 90.0%.

Divergence cluster service=kafka|ListConfigurations|status=200->200, fixture kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read step task#7, verdict mismatch, owned_by: (none), stub_path: (none).

Expected (AWS recording) vs actual (emulator), both HTTP 200:
- $.configurations[arn="<configuration ARN>"].creationTime: expected the recorded UTC RFC3339 shape with exactly three fractional digits and a 'Z' suffix; got a six-fractional-digit value ('2026-12-12T01:11:51.263516Z' in this run - the instant is a per-run value, the digit count is the defect).
- $.configurations[arn="<configuration ARN>"].latestRevision.creationTime: same six-digit precision mismatch (this run: '2026-12-12T01:11:51.279019Z').

Model citations: Smithy ListConfigurations output Configurations -> __listOfConfiguration (jsonName 'configurations'); Configuration.CreationTime -> com.amazonaws.kafka#__timestampIso8601, timestampFormat 'date-time', jsonName 'creationTime', required; Configuration.LatestRevision -> ConfigurationRevision (nested CreationTime of the same type).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Fixture kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read, step task#7: after the fixture's CreateConfiguration, issue GET /v1/configurations (ListConfigurations).
3. For the created configuration's element in $.configurations, count the fractional-second digits of .creationTime and of .latestRevision.creationTime. AWS renders exactly three digits with a 'Z' offset; the emulator renders six.
4. Confirm the fix by re-replaying that fixture step - the shape assertion on both paths must pass while the instants themselves remain per-run values.
