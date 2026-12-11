Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|ListConfigurations|2xx->2xx|$.configurations[arn="arn:aws:kafka:us-west-2:000000000000:configuration/sim2real-probe-kafka-ts-3408d729/8086c07e-b684-4edd-9f87-af08c5b1f0ec-1"].creationTime
Issue-Key: kafka|ListConfigurations|2xx->2xx|$.configurations[arn="arn:aws:kafka:us-west-2:000000000000:configuration/sim2real-probe-kafka-ts-3408d729/8086c07e-b684-4edd-9f87-af08c5b1f0ec-1"].latestRevision.creationTime
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 4475bd105b244c5a1017018223bac4f2335e7325

# ListConfigurations creationTime serialized with non-millisecond fractional precision

> _Note: this issue was identified against the code base at commit `4475bd105b244c5a1017018223bac4f2335e7325`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConfigurations

## Description
Cause 1 of 1: MSK ListConfigurations serializes the configuration timestamps with a fractional-second precision AWS never emits on a read path.

AWS: Smithy (services/service-com-amazonaws-kafka-kafka) models ListConfigurations as GET /v1/configurations, code 200, output member Configurations -> __listOfConfiguration (jsonName 'configurations'). Each com.amazonaws.kafka#Configuration carries required CreationTime (jsonName 'creationTime', target com.amazonaws.kafka#__timestampIso8601, @timestampFormat date-time) and required LatestRevision -> ConfigurationRevision, which carries its own CreationTime of the same __timestampIso8601 type. The model fixes the format as RFC3339 date-time but not the precision; recorded behavior only for the precision: MSK accepts up to nine fractional digits on a CreateConfiguration write and renders every configuration timestamp on read as a UTC RFC3339 instant with exactly three fractional digits and a literal 'Z' offset (<yyyy-mm-dd>T<hh:mm:ss>.<mmm>Z). The requirement is that serialized SHAPE — three fractional digits, UTC 'Z', no local offset — and it applies to both $.configurations[*].creationTime and $.configurations[*].latestRevision.creationTime. The instant itself is a per-run value and is not part of the requirement, which is why the fixture asserts the shape rather than a literal timestamp.

Emulator: status is 200 on both sides, so the body is well-formed but mis-shaped. For the configuration element it emits creationTime with five fractional digits ('...T16:19:07.99502Z') and latestRevision.creationTime with six ('...T16:19:08.011069Z') — i.e. it renders the stored instant at microsecond resolution and then trims trailing zeros, so the digit count is not even stable between two members of one response. Both assertions fail as value_mismatch against the recorded three-digit shape.

Why: a client relying on AWS's behavior parses or compares MSK timestamps with a fixed-width millisecond layout (RFC3339 with .SSS), so a five- or six-digit fraction either fails to parse or compares unequal; round-tripping the value back into a request, diffing it against a golden listing, or keying a cache on it all break. Variable digit counts within one response also defeat string ordering of configurations by creationTime.

Fix: the kafka timestamp serializer on the ListConfigurations response path — the list element serializer that renders Configuration.CreationTime and ConfigurationRevision.CreationTime must truncate __timestampIso8601 to milliseconds and always emit three fractional digits plus 'Z' (do not trim trailing zeros). This is the same underlying serializer defect that the open issue 20261209T105328Z-kafka-msk-read-responses-omit-server-side-defaults-and.md describes as its Cause 3, but that issue's ListConfigurations replay keys embed a per-run configuration ARN from an earlier recording, so they do not bind this step: this step is left un-gated by it and is filed separately so a re-replay actually exercises the list path.

Traces: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read#task#7 (ListConfigurations, 200 -> 200).

## Evidence
Replay of trace set simparity-wire-aws-v1 (65 fixtures, 300 steps, 271 passed, 29 mismatched, score 90.3%), fixture kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read step task#7, operation ListConfigurations, expected status 200 / actual status 200:

- $.configurations[arn="<configuration-arn>"].creationTime: expected the recorded shape (RFC3339 UTC, exactly three fractional digits, 'Z' suffix) — asserted as <shaped-not-asserted> because the instant is per-run; got '2026-12-11T16:19:07.99502Z' (five fractional digits).
- $.configurations[arn="<configuration-arn>"].latestRevision.creationTime: same expectation; got '2026-12-11T16:19:08.011069Z' (six fractional digits).

Divergence key: service=kafka|ListConfigurations|status=200->200|keys=$.configurations[...].creationTime,$.configurations[...].latestRevision.creationTime. No stub_path (operation is implemented) and no owning open issue carries this step's replay key.

Model citation: Smithy ListConfigurations output Configurations -> __listOfConfiguration; Configuration.CreationTime and ConfigurationRevision.CreationTime -> com.amazonaws.kafka#__timestampIso8601 with @timestampFormat date-time (both required). Precision: recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Fixture kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read: CreateConfiguration (write supplies up to nine fractional digits), then at step task#7 call ListConfigurations (GET /v1/configurations).
3. In the 200 body, inspect $.configurations[*].creationTime and $.configurations[*].latestRevision.creationTime: count the digits after the decimal point. AWS renders exactly three plus 'Z'; the emulator renders five and six respectively for the two members.
4. The fix is correct when both members are RFC3339 UTC with exactly three fractional digits and a 'Z' suffix, with no trailing-zero trimming, for every element of the list.
