Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: a5c033dec3b7e657018e3d31e708d6e8b80b96a3

# The record re-mint rule is implemented twice: UpdateDataRetention and UpdateSignalingChannel hand-roll mint_version + assign instead of the crate's own remint_stream_version/remint_channel_version helpers

_Filed: 2026-12-08T03:56:01Z_
_Operation: UpdateDataRetention | Class: maintainability_

> _Note: this issue was identified against the code base at commit `a5c033dec3b7e657018e3d31e708d6e8b80b96a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` owns the "a write re-mints the record's `Version`" rule in two helpers, `ComAmazonawsKinesisvideoKinesisvideo20170930State::remint_stream_version` and `::remint_channel_version`, whose doc says the rule is "Stated once, so every writer of a stream's stored configuration re-mints the one way". Seven of the crate's nine writers call them. Two do not: `UpdateDataRetention` and `UpdateSignalingChannel` each write the same two steps out by hand — `store.mint_version()` into a local, then `record.version = version` — so the one rule exists in three places and the hand-rolled copies can drift from the helper (a later change to how a re-mint works, e.g. also bumping a sequence or touching a timestamp, would reach seven writers and miss two).

This is a pure refactor: `remint_stream_version` / `remint_channel_version` perform exactly `mint_version()` followed by `get_mut(name).version = version`, which is byte-for-byte what the two handlers do inline, and both handlers already hold the store across their resolution and their write, so the helper's "a miss leaves the version as it was" path is unreachable there just as it is in the seven callers. Every response and every existing test stays unchanged.

Note that `CreateStream` and `CreateSignalingChannel` also call `mint_version()` directly, and correctly so: they mint the FIRST version of a new record rather than re-minting an existing one, which is not what these helpers are for.

## Evidence

The rule, stated once — services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state.rs:1083-1093:
```
    /// Stated once, so every writer of a stream's stored configuration re-mints the one
    /// way. The record is reached by the region and the stream NAME, which is the primary
    /// index: a caller holds the store across its resolution and its write, so the record
    /// it just wrote is there, and a miss leaves the version as it was rather than
    /// inventing a record.
    pub fn remint_stream_version(&mut self, region: &str, stream_name: &str) {
        let version = self.mint_version();
        if let Some(stream) = self.region_mut(region).streams.get_mut(stream_name) {
            stream.version = version;
        }
    }
```
and its channel twin at src/state.rs:1095-1107 (`remint_channel_version`), whose doc says "the channel record's `Version` carries the same rule".

Copy 1 — src/ops/update_data_retention.rs:305-310:
```
        let version = store.mint_version();
        let Some(stream) = store.region_mut(&region).streams.get_mut(&stream_name) else {
            return Err(lookup_error(crate::state::LookupError::NotFound));
        };
        stream.data_retention_in_hours = i32::try_from(updated).unwrap_or(i32::MAX);
        stream.version = version;
```

Copy 2 — src/ops/update_signaling_channel.rs:236-254:
```
        let version = store.mint_version();
        let Some(channel) = store
            .region_mut(&region)
            .signaling_channels
            .get_mut(&channel_name)
        else {
...
        channel.version = version;
```

The seven writers that call the helper instead: src/ops/update_stream.rs:264 (`store.remint_stream_version(&region, &stream_name);`), src/ops/update_stream_storage_configuration.rs:239, src/ops/update_notification_configuration.rs:224, src/ops/update_image_generation_configuration.rs:230, src/ops/start_edge_configuration_update.rs:303, src/ops/delete_edge_configuration.rs:225, and src/ops/update_media_storage_configuration.rs:344 (`store.remint_channel_version(&region, &channel_name);`).

Test coverage that must stay green and unchanged: tests/all/version_token_read_paths.rs:237-266 drives `/updateDataRetention` and asserts `assert_ne!(reminted, described, "case {case:?}: a mutation must re-mint the token, still {reminted:?}")` across both stream read paths; tests/all/version_token_read_paths.rs:339-366 does the same for `/updateSignalingChannel` across both channel read paths. tests/all/state_roundtrip.rs and tests/all/stream_data_retention.rs exercise the same writes.

## Steps to Reproduce

1. Read src/state.rs:1083-1107: `remint_stream_version` and `remint_channel_version` are the crate's single statement of the re-mint rule ("Stated once, so every writer … re-mints the one way").
2. Read src/ops/update_data_retention.rs:305-310 and src/ops/update_signaling_channel.rs:236-254: both spell `mint_version()` + `record.version = version` out by hand instead of calling the helper.
3. Grep `remint_stream_version|remint_channel_version|mint_version` over src/: the seven other writers (update_stream.rs:264, update_stream_storage_configuration.rs:239, update_notification_configuration.rs:224, update_image_generation_configuration.rs:230, start_edge_configuration_update.rs:303, delete_edge_configuration.rs:225, update_media_storage_configuration.rs:344) call the helpers; only these two and the two creates call `mint_version` directly, and the creates mint a first version rather than re-minting.
4. Replace both inline copies with the helper call after the mutation and re-run tests/all/version_token_read_paths.rs: the asserted tokens, statuses and bodies are unchanged.
