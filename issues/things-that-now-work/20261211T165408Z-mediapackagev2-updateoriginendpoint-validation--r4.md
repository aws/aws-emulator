Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Commit: bce8ba1e26eaa7959f11e7281c66489a3bf6e8d8

# The origin-endpoint input-type/container rule table drops several ValidationExceptionType combinations the model declares (multiview segment and start-tag members, ISM container with SCTE, ClipStartTime with Start/End)

_Filed: 2026-12-11T16:54:08Z_
_Operation: UpdateOriginEndpoint | Class: validation_

> _Note: this issue was identified against the code base at commit `bce8ba1e26eaa7959f11e7281c66489a3bf6e8d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateOriginEndpoint` (and the create beside it) reduces its request to `crate::state::SubmittedOriginEndpointMembers` and judges it against `ORIGIN_ENDPOINT_INPUT_TYPE_RULES`, whose own doc comment claims to hold EVERY parent-`InputType` restriction the model states for an origin endpoint's settings, "one row per `ValidationExceptionType` that names one", and names "the four" MULTIVIEW ones. The model's `ValidationExceptionType` enum declares more such combinations than the table has rows for, and nothing else in the crate reads them, so the update stores and reports configurations the service names a discriminator to refuse:

* `MULTIVIEW_INPUT_TYPE_WITH_SEGMENT_DURATION`, `MULTIVIEW_INPUT_TYPE_WITH_IFRAME_ONLY_STREAMS`, `MULTIVIEW_TS_USE_AUDIO_RENDITION_GROUP_DISABLED`, `MULTIVIEW_INPUT_TYPE_WITH_START_TAG` and `MULTIVIEW_INPUT_TYPE_WITH_FILTER_CONFIGURATION` — the table restricts only `containerType` (ISM), `lowLatencyHlsManifests`, `mssManifests`, `startoverWindowSeconds` and `filterConfiguration.multiview` by the parent input type, so a `Segment.SegmentDurationSeconds` / `IncludeIframeOnlyStreams` / `TsUseAudioRenditionGroup` and a manifest `StartTag` are accepted and materialised on an endpoint of a MULTIVIEW channel exactly as on an HLS one.
* `ISM_CONTAINER_TYPE_WITH_SCTE` — the crate enforces the other two ISM-container member restrictions the model names (`ISM_CONTAINER_WITH_KEY_ROTATION`, `ENCRYPTION_CONTRACT_WITH_ISM_CONTAINER_INCOMPATIBLE`) inside `segment_encryption_rejection`, but `materialized_segment` hands the submitted `Segment.Scte` block to `materialized_scte` with no container check at all, so an ISM endpoint is stored with an SCTE block.
* `CLIP_START_TIME_WITH_START_OR_END` — `FilterConfiguration` is the one block the crate already walks for cross-member rules (`filter_time_delay_violation`, `multiview_filter_violation`), yet `clip_start_time` exists only as a struct field: no rule reads it, so a manifest carrying `ClipStartTime` together with `Start`/`End` is stored.

This is not a new feature: the crate has the rule table, the submitted-member reduction and the per-manifest filter/start-tag walks these checks would plug into, and its own comment asserts the table is complete.

## Evidence

Model (`smithy_query(query="shape", shape="ValidationExceptionType")`) declares, among its values: `"CLIP_START_TIME_WITH_START_OR_END"`, `"ISM_CONTAINER_TYPE_WITH_SCTE"`, `"MULTIVIEW_INPUT_TYPE_WITH_FILTER_CONFIGURATION"`, `"MULTIVIEW_INPUT_TYPE_WITH_START_TAG"`, `"MULTIVIEW_INPUT_TYPE_WITH_IFRAME_ONLY_STREAMS"`, `"MULTIVIEW_INPUT_TYPE_WITH_SEGMENT_DURATION"`, `"MULTIVIEW_TS_USE_AUDIO_RENDITION_GROUP_DISABLED"`.

The crate's own completeness claim — services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/state.rs:3695-3706:
```
/// Every parent-`InputType` restriction the model states for an origin endpoint's
/// settings, one row per `ValidationExceptionType` that names one.
...
/// `ValidationExceptionType` names one value per remaining combination —
/// `ONLY_CMAF_INPUT_TYPE_ALLOW_FORCE_ENDPOINT_ERROR_CONFIGURATION` for the failover
/// settings, and `MULTIVIEW_INPUT_TYPE_WITH_ISM_CONTAINER`,
/// `MULTIVIEW_INPUT_TYPE_WITH_LL_HLS_MANIFEST`, `MULTIVIEW_INPUT_TYPE_WITH_MSS_MANIFEST`
/// and `MULTIVIEW_STARTOVER_WINDOW_NOT_ALLOWED` for the four an endpoint of a channel that
/// composites its tiles from other channels may not carry
```
but the table it heads has rows for only seven members (state.rs:3716-3766): `streamNameOutputMode`, `forceEndpointErrorConfiguration`, `containerType`, `lowLatencyHlsManifests`, `mssManifests`, `startoverWindowSeconds`, `filterConfiguration.multiview` — and the struct it is read through (state.rs:3642-3655 `SubmittedOriginEndpointMembers`) carries no field for a segment member or a start tag at all.

The handler under review reduces its input to exactly those seven and judges nothing else — services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/ops/update_origin_endpoint.rs:561-584:
```
        if let Some(rejection) = crate::state::origin_endpoint_input_type_violation(
            crate::state::SubmittedOriginEndpointMembers {
                stream_name_output_mode: input.stream_name_output_mode.is_some(),
                ... startover_window_seconds: input.startover_window_seconds.is_some(),
                multiview_filter_configuration: crate::state::pins_multiview_combination(
```
(the identical reduction is at create_origin_endpoint.rs:449-467).

Sibling that DOES enforce ISM-container member restrictions — src/state/endpoint_security.rs:122-125:
```
/// rotation and the CMAF DRM-metadata toggle against the container
/// ([`VALIDATION_ISM_CONTAINER_WITH_KEY_ROTATION`],
/// [`VALIDATION_CMAF_EXCLUDE_SEGMENT_DRM_METADATA_INCOMPATIBLE_CONTAINER_TYPE`]),
```
while the SCTE block beside it is materialised with no container argument — src/state.rs:2157 and 2172-2179:
```
    segment.scte = materialized_scte(segment.scte.take());
...
pub fn materialized_scte(submitted: Option<Scte>) -> Option<Scte> {
    let mut scte = submitted?;
    scte.scte_in_segments = Some(...);
    Some(scte)
}
```

`FilterConfiguration.ClipStartTime` is declared and stored but never judged: src/ops/types/shared_types.rs:187 `pub clip_start_time: Option<::aws_smithy_types::DateTime>,` is the only occurrence of the field in `src/` (grep `clip_start_time`), whereas the same block's other cross-member rules are enforced in src/state/manifest_filters.rs:304-322 (`filter_time_delay_violation`) and :217-267 (`multiview_filter_violation`).

Test coverage of the rules that ARE enforced: tests/all/endpoint_member_input_type_restriction.rs, tests/all/endpoint_settings_by_input_type.rs, tests/all/segment_service_applied_blocks.rs, tests/all/multiview_configuration_validation.rs — none of them exercises a segment member, a start tag, an ISM SCTE block or a ClipStartTime against these discriminators.

## Steps to Reproduce

1. CreateChannelGroup `g`; CreateChannel `src` with InputType CMAF; CreateChannel `mv` with InputType MULTIVIEW and MultiviewConfiguration { AvailableSources: ["src"], AvailableLayouts: ["LAYOUT_2EH"] }.
2. CreateOriginEndpoint on `mv` with ContainerType CMAF, one DashManifest, and Segment { SegmentDurationSeconds: 4, IncludeIframeOnlyStreams: true, TsUseAudioRenditionGroup: false }.
3. Call UpdateOriginEndpoint re-sending the same ContainerType and that Segment: observe HTTP 200 and the segment echoed back, where the model declares MULTIVIEW_INPUT_TYPE_WITH_SEGMENT_DURATION / MULTIVIEW_INPUT_TYPE_WITH_IFRAME_ONLY_STREAMS / MULTIVIEW_TS_USE_AUDIO_RENDITION_GROUP_DISABLED.
4. On a non-multiview channel, UpdateOriginEndpoint with ContainerType ISM, one MssManifest and Segment { Scte: { ScteFilter: [...] } }: observe HTTP 200 with the SCTE block stored, where the model declares ISM_CONTAINER_TYPE_WITH_SCTE (compare the sibling ISM refusals ISM_CONTAINER_WITH_KEY_ROTATION / ENCRYPTION_CONTRACT_WITH_ISM_CONTAINER_INCOMPATIBLE, which this same handler does answer).
5. UpdateOriginEndpoint with an HlsManifest whose FilterConfiguration sets both ClipStartTime and Start (or End): observe HTTP 200, where the model declares CLIP_START_TIME_WITH_START_OR_END; the same block's TimeDelaySeconds rule IS answered.
6. GetOriginEndpoint and see each of those values reported back as stored.
