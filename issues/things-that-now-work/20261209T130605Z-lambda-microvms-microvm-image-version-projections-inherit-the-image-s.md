Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-microvms-image-version-delete
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-image-version-delete
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|GetMicrovmImageVersion|2xx->2xx|$.tags
Issue-Key: lambda-microvms|ListMicrovmImageVersions|2xx->2xx|$.items[*]
Issue-Key: lambda-microvms|ListMicrovmImageVersions|2xx->2xx|$.items[*].tags
Issue-Commit: 70e89c15aee54d561b138ed139f223897f50e03e

# MicroVM image version projections inherit the image's tag set, so a version reports tags it does not carry

> _Note: this issue was identified against the code base at commit `70e89c15aee54d561b138ed139f223897f50e03e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMicrovmImageVersion

## Description
Shared fault: this service copies the IMAGE's tag set onto every MicroVM image VERSION record it mints, and then projects it as the version's own `tags`. AWS keeps the two tag sets separate: a version's `tags` are the key-value pairs attached to that VERSION, so a version of an image that was created with image-level tags — and that nothing tagged at version level — reports NO `tags` member at all. Because the wrong value is persisted on the version record at mint time, every projection of that version repeats it; the three causes below are the same wrong stored tag set seen through the version read and the version listing, and a fix must make all three agree with AWS.

Cause 1 of 3: GetMicrovmImageVersion response member `$.tags`.
  AWS: Smithy: GetMicrovmImageVersion (GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}, @readonly, success 200); output member `GetMicrovmImageVersionOutput$tags` (target `Tags`, a map of TagKey len 1..128 to TagValue len 0..256) — documented on the version summary shape as "Key-value pairs associated with the version". The model does not say that an image's tags propagate to its versions; for the propagation itself: recorded behavior only. The recording shows a version of an image that WAS created with image-level tags answering 200 with `tags` ABSENT — the image's tags are reported by the image-addressed operations (GetMicrovmImage/ListTags), not by the version read.
  Emulator: answers 200 with the right shape but includes `tags` carrying the image's whole tag map (in this recording the single pair the image was created with).
  Why: a client that reads a version to discover what is tagged on that version — to decide whether to tag it, to drive cost allocation or an attribute-based access-control decision per version, or to diff version tags against image tags — is told the version carries tags that do not exist on it. Against AWS the member is absent, so the client takes its "untagged version" branch; against the emulator it takes the "already tagged" branch, and an UntagResource built from that reading addresses keys the version never had.
  Fix: the version record's tag set in this service's state — the two version-minting paths that seed it from the image — not this operation's serializer, which correctly projects whatever the record holds. A version must start with its own (empty) tag set and only the version-addressed tagging operations may populate it.
  Traces: lambda-microvms-image-version-delete#task#9 (status 200 both sides; detail `$.tags: type_mismatch (expected None, got {'sim2real': 'image-version-delete'})`; the tag pair is this recording's value, the requirement is that no `tags` member be reported for a version that carries none). Code: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/ops/get_microvm_image_version.rs line 334 (`tags: crate::state::wire_map(&version.tags)`); services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/ops/create_microvm_image.rs line 431 (`tags: tags.clone()` on the `MicrovmImageVersion` it mints); services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/ops/update_microvm_image.rs lines 367-369 and 413 ("`tags` is not an input of this operation, so the new version carries the tag set the image carries").

Cause 2 of 3: ListMicrovmImageVersions rows for an image holding MORE THAN ONE version — `$.items[*]`.
  AWS: Smithy: ListMicrovmImageVersions (GET /2025-09-09/microvm-images/{imageIdentifier}/versions, @readonly, @paginated items=items, success 200); each `items` entry is a `MicrovmImageVersionSummary` whose `tags` member (target `Tags`) is "Key-value pairs associated with the version". The recording shows 200 with every listed version's `tags` absent for an image whose own tag set is non-empty.
  Emulator: answers 200 and stamps the image's tag map onto the listed rows, so no expected row matches: the replay reports `$.items[0]: missing` with the actual element differing from the expected one by carrying `tags`, and the cluster's diverging keys cover `$.items[0]` and `$.items[1]` — i.e. BOTH versions this image held at that point (the one the create minted and the one the update minted), which is why this cause names both version-minting paths.
  Why: a client enumerating an image's versions to build a per-version tag inventory, or to find versions missing a required tag, reads tags on every row. Against AWS those rows are untagged, so a compliance sweep flags them; against the emulator they all look compliant, and the sweep's result inverts.
  Fix: same component as Cause 1 — the tag set persisted on each version record; the listing's row projection needs no change once the record is right.
  Traces: lambda-microvms-image-version-delete#task#10 (status 200 both sides; detail `$.items[0]: missing`, expected element reporting `tags` None while the actual element carries the image's tag map; divergence keys `$.items[0],$.items[1]`).

Cause 3 of 3: ListMicrovmImageVersions row for the single version remaining after a version delete — `$.items[0].tags`.
  AWS: same operation and shape as Cause 2; the recording shows 200 and the surviving version's `tags` absent.
  Emulator: answers 200 and reports the image's tag map on that row.
  Why: same as Cause 2 — the inherited map survives the deletion of the sibling version, so a client's tag view of the image's remaining version stays wrong for the life of the record.
  Fix: same component as Cause 1.
  Traces: lambda-microvms-image-version-delete#task#14 (status 200 both sides; detail `$.items[0].tags: type_mismatch (expected None, got {'sim2real': 'image-version-delete'})`).

Not covered by the open lambda-microvms issues: 20261209T005606Z-lambda-microvms-microvm-image-base-image-pedigree-resolves-to-a.md concerns `baseImageVersion` only and carries none of these replay keys; 20261107T201003Z-lambda-microvms-microvm-endpoint-listener-presents-an-untrusted.md (endpoint TLS) and 20261109T152104Z-cloudformation-iam-lambda-microvms-s3-aws-lambda-microvmimage.md (CloudFormation resource type) are unrelated faults.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (150 steps, 141 passed, 9 mismatched). Fixture `lambda-microvms-image-version-delete`, three of its mismatches:

1. task#9 GetMicrovmImageVersion — verdict mismatch, expected status 200, actual 200; detail: `$.tags: type_mismatch (expected None, got {'sim2real': 'image-version-delete'})`.
2. task#10 ListMicrovmImageVersions — verdict mismatch, expected status 200, actual 200; detail: `$.items[0]: missing (expected {... 'imageVersion': '2.0', ... 'tags': None ...}, got {... 'imageVersion': '2.0', ... 'tags': {'sim2real': 'image-version-d...)`; divergence keys `$.items[0],$.items[1]`.
3. task#14 ListMicrovmImageVersions — verdict mismatch, expected status 200, actual 200; detail: `$.items[0].tags: type_mismatch (expected None, got {'sim2real': 'image-version-delete'})`.

Expected (AWS, recorded): a MicroVM image version reports NO `tags` member when nothing has tagged that version, even though its image carries a tag set (the image's own tag set is reported unchanged by the image-addressed operations — those steps of the same fixture passed).
Actual (emulator): every version projection carries the image's tag map, because the version record is minted with `tags` copied from the image (services/.../src/ops/create_microvm_image.rs:431 and services/.../src/ops/update_microvm_image.rs:369,413) and both the version read (services/.../src/ops/get_microvm_image_version.rs:334) and the version listing project that stored map.
No status code, error code or error message diverges in these three steps; only the tag map does. The pair `{'sim2real': 'image-version-delete'}` is this recording's tag value, not part of the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `lambda-microvms-image-version-delete` of trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. The fixture's setup creates a MicroVM image WITH an image-level tag set (POST /2025-09-09/microvm-images) and then calls UpdateMicrovmImage to mint a second version; no tagging call is addressed at either VERSION.
3. Step task#9: GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion} (GetMicrovmImageVersion). Observe `$.tags` in the 200 body: the emulator reports the image's tag map where the recording reports no `tags` member.
4. Step task#10: GET /2025-09-09/microvm-images/{imageIdentifier}/versions (ListMicrovmImageVersions) while the image holds two versions. Observe `tags` on every element of `$.items`: present on both rows, so neither expected row matches.
5. Step task#14: after the fixture deletes one version, repeat ListMicrovmImageVersions. Observe `$.items[0].tags`: still the image's tag map.
6. After the fix, re-replay all three steps (lambda-microvms-image-version-delete#task#9, #task#10, #task#14); none of the version projections may report a `tags` member until something tags that version.
