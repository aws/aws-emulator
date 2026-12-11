Issue-Source: trace-sweep-divergence
Issue-Trace: storagegateway-tape-pool-lifecycle
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: storagegateway-tape-pool-lifecycle storagegateway-tape-pool-resource-not-found-errors
Issue-Shape-Id: com.amazonaws.storagegateway#StorageGateway_20130630
Issue-Key: storagegateway|ListTagsForResource|2xx->2xx|$.Tags[*]
Issue-Key: storagegateway|ListTagsForResource|4xx->4xx|$.error.errorCode
Issue-Key: storagegateway|ListTagsForResource|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.storagegateway#StorageGateway_20130630
Issue-Trace-Services: com.amazonaws.storagegateway#StorageGateway_20130630
Issue-Commit: e376d8e8a986859ccd29e1142ab39c8ebec51ee4

# Storage Gateway ListTagsForResource misreports tape pool tags and unknown-pool refusal

> _Note: this issue was identified against the code base at commit `e376d8e8a986859ccd29e1142ab39c8ebec51ee4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
Two causes, both in the tape-pool path of `ListTagsForResource` (service `storagegateway`). A fixer must close BOTH before submitting.

Cause 1 of 2: a tape pool's tags are not reported — `ListTagsForResource` answers 200 with an EMPTY `Tags` list for a custom tape pool that carries a tag (fixture `storagegateway-tape-pool-lifecycle`, step `task#4`).
  AWS: Smithy: `ListTagsForResource` (input `ResourceARN` @required @length 50..500, `Marker`, `Limit`; output `ResourceARN`, `Marker`, `Tags` -> list of `Tag{Key,Value}`), documented as "Lists the tags that have been added to the specified resource. This operation is supported in storage gateways of all types." A tape pool ARN whose pool carries tags — whether the tags were supplied on `CreateTapePool` (`Tags` member, "A list of up to 50 tags that can be assigned to tape pool") or added later by `AddTagsToResource` (`ResourceARN` + `Tags`, both @required) — must be reported back by `ListTagsForResource`, one `Tag` entry per stored key-value pair, until a tag is removed. Nothing in the model or the recording makes a tag write-only.
  Emulator: the call succeeds with HTTP 200 but `Tags` has no element at all: replay reports `$.Tags[0]: missing (expected {'Key': ..., 'Value': ...}, got None)`. The pool itself resolves (no refusal is raised), so the ARN lookup worked and the tag set attached to that pool record is empty.
  Why: a client that tags a tape pool and then reads its tags back — cost-allocation tooling, `ListTagsForResource`-driven inventory, any tag-based access or reporting flow — sees an untagged resource. Tag reads silently lose data instead of failing, so callers conclude the tag was never set and either re-tag in a loop or treat the pool as out of scope.
  Fix: the tape-pool tag state and the writer that populates it — `ComAmazonawsStoragegatewayStoragegateway20130630State::tags_of` reads `TapePool::tags`, so whichever call sets those tags must persist them on the pool record that `ListTagsForResource` then reads. Hypothesis: the tag on this pool is set by the fixture's tagging call rather than by the create, and `AddTagsToResource` is still an unimplemented scaffold (see the open issue `20261209T104455Z-storagegateway-addtagstoresource-stub.md`, which covers only the 501 of that operation and carries no replay key for this step); that issue does NOT cover this divergence, because the divergence here is the 200-with-no-tags answer of `ListTagsForResource`. If the tags arrive on `CreateTapePool`'s `Tags` member instead, the loss is in the create's persistence or in the list operation's serializer.
  Traces: `storagegateway-tape-pool-lifecycle#task#4`.

Cause 2 of 2: an unknown tape pool ARN is refused with an unmodeled error code and the wrong message (fixture `storagegateway-tape-pool-resource-not-found-errors`, step `task#3`).
  AWS: Smithy: `ListTagsForResource` declares exactly two errors, `InternalServerError` (HTTP 500) and `InvalidGatewayRequestException` (HTTP 400, members `message` and `error` -> `StorageGatewayError{errorCode: ErrorCode, errorDetails}`). The `ErrorCode` enum has no tape-pool not-found member (it lists `GatewayNotFound`, `VolumeNotFound`, `SnapshotNotFound`, `TapeCartridgeNotFound`, ... and the generic `InvalidParameters`). The recording shows AWS answering HTTP 400 `InvalidGatewayRequestException` with `error.errorCode` = `InvalidParameters` and `message` = "<ResourceARN> is not a valid tape pool": fixed text " is not a valid tape pool", with the leading value taken verbatim from the request's `ResourceARN` member. So for a tapepool ARN that names no pool AWS classifies it as a bad parameter, not as a resource-kind-specific not-found.
  Emulator: HTTP 400 with `$.error.errorCode` = `PoolNotFound` — a value the shipped `ErrorCode` enum does not contain — and `$.message` = "The specified pool was not found.", a fixed sentence that carries nothing from the request.
  Why: `error.errorCode` is the whole discriminator a Storage Gateway client branches on. A client matching the modeled `InvalidParameters` falls through to a generic failure path on an unknown code, and a client echoing the message loses the ARN that identifies which parameter was wrong, so the caller cannot tell which of several ARNs it passed was rejected.
  Fix: the tape-pool refusal in this service's state layer — `tape_pool_not_found()` / `ERROR_CODE_POOL_NOT_FOUND` and the `TAPE_POOL_RESOURCE` branch of `tags_of`, which build the refusal from the generic `resource_not_found(<code>, <noun>)` helper; a tapepool ARN naming no pool must instead produce `InvalidParameters` with the ARN-interpolated message above, while the gateway and file-share branches keep their own kind's codes.
  Traces: `storagegateway-tape-pool-resource-not-found-errors#task#3`.

## Evidence
Replay of trace set `simparity-wire-aws-v1` against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, 185 steps, 94 passed).

Cause 1 — fixture `storagegateway-tape-pool-lifecycle`, step `task#4`, operation `ListTagsForResource`, verdict mismatch, expected status 200, actual status 200:
  `$.Tags[0]: missing (expected {'Key': 'sim2real', 'Value': 'storagegateway-probe'}, got None)`
  Expected: `Tags` contains one entry per tag stored on the pool (the recorded run's key/value are that run's probe values, not a requirement; the requirement is that a tag set on the pool is reported back).
  Actual: `Tags` is empty.

Cause 2 — fixture `storagegateway-tape-pool-resource-not-found-errors`, step `task#3`, operation `ListTagsForResource`, verdict mismatch, expected status 400, actual status 400:
  `$.error.errorCode: value_mismatch (expected 'InvalidParameters', got 'PoolNotFound')`
  `$.message: value_mismatch (expected 'arn:aws:storagegateway:us-west-2:000000000000:tapepool/pool-FFFFFFFFFFFFFFFFF is not a valid tape pool', got 'The specified pool was not found.')`
  The ARN in the expected message is the request's own `ResourceARN` value (region/account/pool id vary per environment); the fixed text is " is not a valid tape pool". The emulator's `PoolNotFound` is not a member of the model's `ErrorCode` enum (confirmed via smithy_query shape `ErrorCode`), and its message is a constant that omits the ARN.

Model evidence: smithy_query operation `ListTagsForResource`, `CreateTapePool`, `AddTagsToResource` and shapes `InvalidGatewayRequestException`, `StorageGatewayError`, `ErrorCode`, `Tags`, `Tag` on services/service-com-amazonaws-storagegateway-storagegateway-20130630/smithy-model/com-amazonaws-storagegateway-storagegateway-20130630.json. Code citations: services/service-com-amazonaws-storagegateway-storagegateway-20130630/src/ops/list_tags_for_resource.rs lines 179-198; src/state/tags.rs lines 34-57; src/state/tape_pools.rs lines 128-133; src/state.rs lines 682-687; src/ops/create_tape_pool.rs lines 203-223.

## Steps to Reproduce
1. Boot the storagegateway emulator built from this checkout.
2. Cause 1: replay fixture `storagegateway-tape-pool-lifecycle` up to step `task#4` — create a custom tape pool, set a tag on it, then call `ListTagsForResource` with that pool's ARN. Observe HTTP 200 with an empty `Tags` list instead of the tag that was set.
3. Cause 2: replay fixture `storagegateway-tape-pool-resource-not-found-errors` step `task#3` — call `ListTagsForResource` with a syntactically valid `arn:aws:storagegateway:<region>:<account>:tapepool/<pool-id>` ARN that names no existing pool. Observe HTTP 400 with `error.errorCode` = `PoolNotFound` and message "The specified pool was not found." instead of `InvalidParameters` with "<ResourceARN> is not a valid tape pool".
