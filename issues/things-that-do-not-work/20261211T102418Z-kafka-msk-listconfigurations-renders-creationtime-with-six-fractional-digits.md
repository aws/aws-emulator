Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|ListConfigurations|2xx->2xx|$.configurations[arn="arn:aws:kafka:us-west-2:000000000000:configuration/sim2real-probe-kafka-ts-e2266471/0619ab2c-4b6a-40a2-9cfd-2524c01ef5fb-1"].creationTime
Issue-Key: kafka|ListConfigurations|2xx->2xx|$.configurations[arn="arn:aws:kafka:us-west-2:000000000000:configuration/sim2real-probe-kafka-ts-e2266471/0619ab2c-4b6a-40a2-9cfd-2524c01ef5fb-1"].latestRevision.creationTime
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: dde68b2ea2c0cf8022381ad4199715431a8408c4

# MSK ListConfigurations renders creationTime with six fractional digits instead of milliseconds

> _Note: this issue was identified against the code base at commit `dde68b2ea2c0cf8022381ad4199715431a8408c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConfigurations

## Description
The kafka (MSK) emulator's ListConfigurations read path serializes configuration timestamps with more fractional-second precision than MSK ever emits, so a 200 response is well-formed but wrongly shaped.

Cause 1 of 1 - ListConfigurations configurations[*].creationTime and configurations[*].latestRevision.creationTime carry microsecond precision.
AWS: Smithy: ListConfigurations (GET /v1/configurations, code 200) returns Configurations: com.amazonaws.kafka#__listOfConfiguration (jsonName 'configurations'); Configuration.CreationTime and Configuration.LatestRevision (ConfigurationRevision).CreationTime both target com.amazonaws.kafka#__timestampIso8601 with timestampFormat 'date-time' (RFC3339) and are @required. The model fixes the format but not the precision, so for the digit count this is recorded behavior only: the recording accepts up to nine fractional digits on write and renders every configuration timestamp on read as a UTC RFC3339 instant with exactly three fractional digits and a 'Z' offset (<yyyy-mm-dd>T<hh:mm:ss>.<mmm>Z). The requirement is that serialized shape - three fractional digits, UTC 'Z' - and nothing about a particular instant: the instant, the configuration ARN and the configuration name in the recorded path are per-run values, not part of the contract.
Emulator: emits six fractional digits for both members on the list path - $.configurations[arn=...].creationTime and $.configurations[arn=...].latestRevision.creationTime (observed '2026-12-11T10:05:01.530282Z' and '2026-12-11T10:05:01.547805Z'), which fails the recorded shape assertion. Status is 200 on both sides and no error code or message is involved.
Why: a client parsing or string-comparing MSK timestamps sees a precision AWS never produces - fixed-width RFC3339 parsers reject the extra digits, golden-file and config-drift comparisons differ, and a value round-tripped back into a request no longer matches what the service would have returned.
Fix: the kafka timestamp serializer used by the ListConfigurations response element builder (the shared __timestampIso8601 rendering for Configuration/ConfigurationRevision) - truncate to milliseconds before rendering. This is the same shared serializer behind the DescribeConfiguration / DescribeConfigurationRevision instances of the defect, but the list path is asserted separately and this step's replay key is not carried by any open issue: open issue 20261209T105328Z-kafka-msk-read-responses-omit-server-side-defaults-and.md describes a ListConfigurations precision cause, but its Issue-Key for that cause embeds a per-run configuration ARN from a different run, so it does not own this cluster and the ownership check reported this divergence unowned. Fixing the shared serializer should close both.
Traces: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 (65 fixtures, 300 steps, 271 passed, 29 mismatched, score 90.3%).

Fixture kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read, step task#7, operation ListConfigurations, verdict mismatch, expected status 200 / actual status 200:
  $.configurations[arn="arn:aws:kafka:us-west-2:000000000000:configuration/sim2real-probe-kafka-ts-e2266471/0619ab2c-4b6a-40a2-9cfd-2524c01ef5fb-1"].creationTime: value_mismatch (expected '<shaped-not-asserted>' - i.e. the recorded three-fractional-digit UTC 'Z' form - got '2026-12-11T10:05:01.530282Z')
  $.configurations[arn="...-1"].latestRevision.creationTime: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-11T10:05:01.547805Z')

The diverging element is the fractional-second digit count (6 vs 3); the ARN, the configuration name and the instants above are per-run values and are not themselves the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Representative: fixture kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read, step task#7.
3. The fixture creates an MSK configuration (CreateConfiguration with a high-precision write), then calls ListConfigurations (GET /v1/configurations).
4. Inspect each element of $.configurations: both .creationTime and .latestRevision.creationTime must be UTC RFC3339 with exactly three fractional digits and a 'Z' suffix. The emulator emits six fractional digits.
5. Confirm the step passes after the change, re-replaying the fixture above.
