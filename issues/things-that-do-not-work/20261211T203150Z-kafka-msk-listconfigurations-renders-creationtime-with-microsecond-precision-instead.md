Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|ListConfigurations|2xx->2xx|$.configurations[arn="arn:aws:kafka:us-west-2:000000000000:configuration/sim2real-probe-kafka-ts-a552a933/e1b67d39-3546-4833-a583-f9aceb8c06f7-1"].creationTime
Issue-Key: kafka|ListConfigurations|2xx->2xx|$.configurations[arn="arn:aws:kafka:us-west-2:000000000000:configuration/sim2real-probe-kafka-ts-a552a933/e1b67d39-3546-4833-a583-f9aceb8c06f7-1"].latestRevision.creationTime
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 211c72fd30f20a0fb12634c4f2fb0828ffb4666d

# MSK ListConfigurations renders creationTime with microsecond precision instead of milliseconds

> _Note: this issue was identified against the code base at commit `211c72fd30f20a0fb12634c4f2fb0828ffb4666d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConfigurations

## Description
The kafka (MSK) emulator's ListConfigurations response serializes configuration timestamps with more fractional-second precision than MSK emits, so the list body is well-formed (status 200 on both sides) but the timestamp strings have a shape AWS never returns.

Cause 1 of 1 - ListConfigurations configuration/latestRevision creationTime precision.
AWS: Smithy ListConfigurations (GET /v1/configurations, code 200) returns Configurations: __listOfConfiguration with jsonName 'configurations'. Smithy Configuration.CreationTime -> com.amazonaws.kafka#__timestampIso8601, jsonName 'creationTime', timestampFormat 'date-time' (RFC3339), required; Configuration.LatestRevision -> ConfigurationRevision, whose CreationTime is the same __timestampIso8601 member with jsonName 'creationTime'. The model fixes the format family but not the fractional-second width, so for the width this is recorded behavior only: the recording shows MSK accepting up to nine fractional digits on write and rendering each listed configuration's creationTime and latestRevision.creationTime on read as a UTC RFC3339 instant with exactly three fractional digits and a 'Z' offset (<yyyy-mm-dd>T<hh:mm:ss>.<mmm>Z). The requirement is that serialized shape - three fractional digits, UTC 'Z' - and NOT any particular instant: the instant is a per-run value and the fixture asserts the shape only.
Emulator: emits six fractional digits for both members of the listed configuration, e.g. $.configurations[arn=...].creationTime = '2026-12-11T20:12:41.606749Z' and $.configurations[arn=...].latestRevision.creationTime = '2026-12-11T20:12:41.622558Z', which fails the recorded shape assertion.
Why: a client that parses, string-compares or round-trips MSK timestamps from a configuration listing sees a precision AWS never produces - fixed-width RFC3339 parsers reject or mis-slice the value, and golden-file/console comparisons of a configuration listing differ from the real service.
Fix: the kafka timestamp serializer used by the ListConfigurations response path (the per-element Configuration/ConfigurationRevision serializer) - truncate or round __timestampIso8601 to milliseconds before rendering, same as the describe paths.
Traces: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read#task#7.

Relation to existing issues: the open issue 20261209T105328Z-kafka-msk-read-responses-omit-server-side-defaults-and.md describes the same family of precision defects and even mentions ListConfigurations, but it does NOT carry this step's replay key - its ListConfigurations Issue-Key embeds a per-run generated configuration ARN (configuration/sim2real-probe-kafka-ts-398e1e03/...) that no longer matches the ARN this replay produced (configuration/sim2real-probe-kafka-ts-a552a933/...), so the replay reported this cluster as unowned. It is filed here so the ListConfigurations step is actually re-replayed when the shared serializer is fixed. A fix to the shared millisecond-truncation helper should close both.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 65 fixtures, 300 steps, 271 passed, 29 mismatched, score 90.3%, emulator_up=true.

Divergence cluster service=kafka|ListConfigurations|status=200->200, fixture kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read step task#7, verdict mismatch, expected status 200 / actual status 200:
- $.configurations[arn="arn:aws:kafka:us-west-2:000000000000:configuration/sim2real-probe-kafka-ts-a552a933/e1b67d39-3546-4833-a583-f9aceb8c06f7-1"].creationTime: value_mismatch (expected the recorded three-fractional-digit UTC 'Z' shape - asserted as <shaped-not-asserted> for the instant itself - got '2026-12-11T20:12:41.606749Z', six fractional digits).
- $.configurations[arn="..."].latestRevision.creationTime: value_mismatch (expected the same three-fractional-digit UTC 'Z' shape, got '2026-12-11T20:12:41.622558Z', six fractional digits).

The ARNs, the configuration name suffix and the instants above are per-run values from this replay and are not part of the requirement; the requirement is the fractional-second width (three) and the UTC 'Z' offset.

## Steps to Reproduce
1. Clone this repository and boot the emulator built from the checkout.
2. Replay trace set simparity-wire-aws-v1.
3. Representative step: fixture kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read, step task#7 - the fixture creates an MSK configuration (CreateConfiguration, writing a timestamp with high fractional precision) and then calls ListConfigurations (GET /v1/configurations).
4. In the 200 response body, inspect $.configurations[*].creationTime and $.configurations[*].latestRevision.creationTime: each must be an RFC3339 UTC instant with exactly three fractional-second digits and a 'Z' suffix. The emulator emits six fractional digits.
5. The step passes when both members are rendered at millisecond precision with the 'Z' offset.
