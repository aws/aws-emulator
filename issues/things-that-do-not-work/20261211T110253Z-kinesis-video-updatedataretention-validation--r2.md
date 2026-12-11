Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: a2c1fb5ba6cf6d3fe4ab6bc6b9178a8cc7319b83

# UpdateDataRetention drives a MAPPED stream's retention to zero, producing the ENABLED media-storage state UpdateMediaStorageConfiguration refuses to create

_Filed: 2026-12-11T11:02:53Z_
_Operation: UpdateDataRetention | Class: validation_

> _Note: this issue was identified against the code base at commit `a2c1fb5ba6cf6d3fe4ab6bc6b9178a8cc7319b83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

NOTE: this is NOT the already-fixed DELETING-status gate on this operation (20261128T003153Z / 20261129T174043Z). It is a different condition: the channel\u2194stream media-storage mapping.

The model states a requirement about the STATE of an enabled media-storage configuration, not merely about the moment it is written: "If StorageStatus is enabled, the data will be stored in the StreamARN provided. In order for WebRTC Ingestion to work, the stream must have data retention enabled." This crate enforces that requirement in one place only \u2014 `UpdateMediaStorageConfiguration`, which refuses `NoDataRetentionException` when the stream named by an ENABLING request has zero retention \u2014 and it protects the same mapping at the other end by interlocking `DeleteStream` on `is_mapped_stream`, so an ENABLED configuration can never come to name a stream the store does not hold.

`UpdateDataRetention` is the third writer that can break the same pair and it applies neither gate. Its only arithmetic guards are the floor (`updated < 0`) and the shared ceiling helper; a `DECREASE_DATA_RETENTION` whose change equals the stream's current retention is accepted on a stream a signaling channel's ENABLED media-storage configuration points at, and writes `data_retention_in_hours = 0`.

The store is then left in exactly the combination the crate refuses to create: `DescribeMediaStorageConfiguration` on the channel reports `Status: ENABLED` with that `StreamARN`, `DescribeMappedResourceConfiguration` on the stream still lists the channel, and `crate::state::media_storage_stream_of` \u2014 the documented read seam for "the Kinesis video stream a signaling channel's media-storage configuration points at while that configuration is ENABLED" \u2014 resolves a stream that persists nothing. A caller cannot re-create that state through `UpdateMediaStorageConfiguration` (it answers `NoDataRetentionException`), yet `UpdateDataRetention` manufactures it, and the only way back is to disable and re-enable the mapping. The helpers both checks need (`Stream::has_data_retention`, `RegionStore::is_mapped_stream`) already exist in this crate and are already called by the two sibling handlers.

## Evidence

The model sentence stating the requirement about the enabled state (smithy_query(query="shape", shape="MediaStorageConfiguration")):
  "If <code>StorageStatus</code> is enabled, the data will be stored in the <code>StreamARN</code> provided. In order for WebRTC Ingestion to work, the stream must have data retention enabled."

The sibling that enforces it, quoting that very sentence \u2014 src/ops/update_media_storage_configuration.rs:253-268:
  "// \"In order for WebRTC Ingestion to work, the stream must have data\n// retention enabled\" \u2014 a stream that persists nothing cannot store a\n// channel's media, which is the case `NoDataRetentionException` is modeled\n// for.\nif !stream.has_data_retention() {\n    return Err(\n        UpdateMediaStorageConfigurationErrorModeled::NoDataRetentionException(...)"

The sibling that interlocks on the same mapping, with the helper already in place \u2014 src/ops/delete_stream.rs:241-255:
  "// The configuration is the ONE place the\n// mapping is held, so deleting the stream under it would leave an ENABLED\n// configuration naming a stream the store does not hold; the caller disables the\n// configuration and deletes the stream then.\nif store.region(&region).is_mapped_stream(&stream_arn) {\n    return Err(DeleteStreamErrorModeled::ResourceInUseException("

The handler that skips both \u2014 src/ops/update_data_retention.rs:247-250 and 267-310 (its complete set of post-version guards):
  "let change = i64::from(input.data_retention_change_in_hours);\nlet updated = match input.operation.as_str() {\n    crate::state::INCREASE_DATA_RETENTION => current.saturating_add(change),\n    crate::state::DECREASE_DATA_RETENTION => current.saturating_sub(change),"
  "if updated < 0 { ... }"   // the floor only
  "stream.data_retention_in_hours = i32::try_from(updated).unwrap_or(i32::MAX);"   // src/ops/update_data_retention.rs:309
No call to `is_mapped_stream` or `has_data_retention` appears anywhere in that file.

The read seam the broken state corrupts \u2014 src/state.rs:1396-1431, `media_storage_stream_of`, documented as "The Kinesis video stream a signaling channel's media-storage configuration points at while that configuration is `ENABLED`" and returning `channel.media_storage_stream_arn` whenever `media_storage_status == MEDIA_STORAGE_ENABLED`, with no retention reading.

The helpers the handler had available: src/state.rs:659-661 `pub fn has_data_retention(&self) -> bool { self.data_retention_in_hours > 0 }` (documented "Stated once here so those operations read the retention one way") and src/state.rs:1279-1281 `pub fn is_mapped_stream(&self, stream_arn: &str) -> bool` (documented "Read through [`Self::mapped_resources`], so the delete that is interlocked on the mapping and the listing that reports it read the one record the one way").

Test coverage: the mapping interlock is pinned for the DELETE side only \u2014 tests/all/stream_deletion_state.rs:576-587 "RULE: the channel\u2194stream media-storage mapping is held in ONE place \u2014 a signaling channel's `ENABLED` configuration naming the stream its media is stored in \u2014 and neither side of it is deletable while it is in place", `deleting_a_stream_a_channel_stores_its_media_in_is_refused_as_in_use`. Grepping tests/all/stream_data_retention.rs and tests/all/stream_data_retention_projection.rs for `mapped`/`MediaStorage` returns no matches, so no existing test pins the retention writer's behaviour on a mapped stream.

## Steps to Reproduce

1. POST /createStream with {"StreamName":"ingest","DataRetentionInHours":24} and poll /describeStream until StreamInfo.Status is ACTIVE; note StreamARN.
2. POST /createSignalingChannel with {"ChannelName":"cam"} and poll /describeSignalingChannel until ChannelInfo.ChannelStatus is ACTIVE; note ChannelARN and Version.
3. POST /updateMediaStorageConfiguration with {"ChannelARN":<ChannelARN>,"MediaStorageConfiguration":{"Status":"ENABLED","StreamARN":<StreamARN>}} \u2014 200. /describeMediaStorageConfiguration now reports ENABLED with that StreamARN, and /describeMappedResourceConfiguration on the stream lists the channel.
4. POST /describeStream to read the stream's current Version V.
5. POST /updateDataRetention with {"StreamName":"ingest","CurrentVersion":V,"Operation":"DECREASE_DATA_RETENTION","DataRetentionChangeInHours":24} \u2014 served 200, and /describeStream now reports DataRetentionInHours 0.
6. POST /describeMediaStorageConfiguration with {"ChannelARN":<ChannelARN>} \u2014 still {"Status":"ENABLED","StreamARN":<StreamARN>}, i.e. an enabled configuration naming a stream that persists nothing.
7. Contrast: with a fresh channel, POST /updateMediaStorageConfiguration naming the same zero-retention stream with Status ENABLED \u2014 refused 400 NoDataRetentionException ("The stream data retention is set to 0 hours."). The state reached in step 6 is the state that request is refused for creating.
8. Contrast the other interlock: POST /deleteStream for the mapped stream is refused 400 ResourceInUseException ("Disable MediaStorageConfiguration to delete the stream"), so the mapping is guarded against the delete writer but not against the retention writer.
