// SPDX-License-Identifier: CC0-1.0

//! What an origin endpoint's `Segment` is judged against before the endpoint is stored
//! with it: the members the parent channel's `InputType` restricts, and the SCTE block the
//! endpoint's container format can signal.
//!
//! The sibling of [`super::endpoint_security`], which holds the same class of rule for the
//! ENCRYPTION block of the same segment: each refusal here is about one member of the
//! submitted segment against a fact OUTSIDE that segment — the input type of the channel
//! the endpoint hangs under, and the container format the endpoint packages with — so none
//! of them can be a model constraint, and the model names one `ValidationExceptionType`
//! per failure. Both writers of an endpoint's segment (`CreateOriginEndpoint` and
//! `UpdateOriginEndpoint`) read these rules, so the two cannot disagree about which
//! segments an endpoint can be stored with.

use super::*;

/// The member path of an origin endpoint's segment configuration, as a validation message
/// names it (lowerCamel, as on the wire) — the member every path below hangs under.
const SEGMENT_MEMBER: &str = "segment";

/// Which members of a submitted `Segment` the parent channel's `InputType` restricts, as
/// the reduction [`ORIGIN_ENDPOINT_INPUT_TYPE_RULES`] reads.
///
/// The ONE reading of a submitted segment into those flags, so the create and the update
/// cannot disagree about what the request asked for: each spreads it into the rest of the
/// reduction it builds from the request's own top-level members
/// (`..submitted_segment_members(…)`).
pub fn submitted_segment_members(segment: Option<&Segment>) -> SubmittedOriginEndpointMembers {
    SubmittedOriginEndpointMembers {
        segment_duration_seconds: segment
            .is_some_and(|segment| segment.segment_duration_seconds.is_some()),
        include_iframe_only_streams: segment
            .is_some_and(|segment| segment.include_iframe_only_streams.is_some()),
        ..SubmittedOriginEndpointMembers::default()
    }
}

/// Whether an endpoint of a channel of this input type may carry a segment target
/// duration at all.
///
/// Read off the same table a SUBMITTED duration is refused by
/// ([`origin_endpoint_input_type_violation`]), so the duration [`materialized_segment`]
/// stores and the one a request is refused for can never disagree about which channels
/// carry the member — exactly as [`input_type_carries_startover_window`] does for the
/// endpoint-level member with the same restriction.
pub fn input_type_carries_segment_duration(input_type: &str) -> bool {
    origin_endpoint_carries_member(
        |members| members.segment_duration_seconds = true,
        input_type,
    )
}

/// Whether an endpoint of a channel of this input type may carry the extra I-frame-only
/// stream at all, off that same table.
pub fn input_type_carries_iframe_only_streams(input_type: &str) -> bool {
    origin_endpoint_carries_member(
        |members| members.include_iframe_only_streams = true,
        input_type,
    )
}

/// The `ValidationExceptionType` the model declares for a segment that asks a multiview
/// channel's endpoint NOT to bundle its audio tracks in a rendition group, from the
/// model's `ValidationExceptionType` enum.
pub const VALIDATION_MULTIVIEW_TS_USE_AUDIO_RENDITION_GROUP_DISABLED: &str =
    "MULTIVIEW_TS_USE_AUDIO_RENDITION_GROUP_DISABLED";

/// The `TsUseAudioRenditionGroup` value an endpoint of a channel that composites its tiles
/// from other channels may not be configured with.
///
/// The VALUE half of the member's restriction, the way
/// [`channel_output_locking_mode_value_violation`] is the value half of the channel
/// member's: a multiview endpoint carries the member — it is materialised on every
/// endpoint ([`DEFAULT_TS_USE_AUDIO_RENDITION_GROUP`]) — at one of its two values only,
/// which is the only kind of refusal `MULTIVIEW_TS_USE_AUDIO_RENDITION_GROUP_DISABLED` can
/// name. The bundling is what lets any audio rendition play against any tile layout the
/// composite offers, so an endpoint of such a channel cannot have it turned off.
const MULTIVIEW_REFUSED_TS_USE_AUDIO_RENDITION_GROUP: bool = false;

/// The refusal a segment earns for asking a multiview channel's endpoint not to bundle its
/// audio tracks in a rendition group, or `None` when the request names no value for the
/// member or the parent channel may carry the one it names.
///
/// Decided from the request and the parent input type alone, so both writers settle it
/// before anything is stored.
pub fn segment_audio_rendition_group_violation(
    segment: Option<&Segment>,
    input_type: &str,
) -> Option<ValidationException> {
    let submitted = segment?.ts_use_audio_rendition_group?;
    let refused = submitted == MULTIVIEW_REFUSED_TS_USE_AUDIO_RENDITION_GROUP
        && is_multiview_input_type(input_type);
    refused.then(|| {
        validation_failed(
            &format!("{SEGMENT_MEMBER}.tsUseAudioRenditionGroup"),
            &format!(
                "TsUseAudioRenditionGroup can't be \
                 {MULTIVIEW_REFUSED_TS_USE_AUDIO_RENDITION_GROUP} when the channel \
                 InputType is {INPUT_TYPE_MULTIVIEW}. {CHECK_THE_VALUE}"
            ),
            VALIDATION_MULTIVIEW_TS_USE_AUDIO_RENDITION_GROUP_DISABLED,
        )
    })
}

/// The `ValidationExceptionType` the model declares for a segment-side SCTE block on an
/// endpoint whose container format carries none, from the model's
/// `ValidationExceptionType` enum.
pub const VALIDATION_ISM_CONTAINER_TYPE_WITH_SCTE: &str = "ISM_CONTAINER_TYPE_WITH_SCTE";

/// The refusal a segment earns for configuring SCTE on an endpoint whose container format
/// cannot signal it, or `None` when the request configures no SCTE block or the container
/// signals one.
///
/// The segment-side SCTE block decides which SCTE-35 message types become ad markers and
/// whether those messages are embedded in the segments themselves, and the Microsoft
/// Smooth Streaming container the model singles out ([`CONTAINER_TYPE_ISM`]) carries
/// neither — which is what `ISM_CONTAINER_TYPE_WITH_SCTE` names, beside the other two
/// restrictions the same container states on a segment's members
/// ([`VALIDATION_ISM_CONTAINER_WITH_KEY_ROTATION`],
/// [`VALIDATION_ENCRYPTION_CONTRACT_WITH_ISM_CONTAINER_INCOMPATIBLE`]). About the request
/// alone, so both writers settle it before the block is materialised
/// ([`materialized_scte`]) and stored.
pub fn segment_scte_container_violation(
    segment: Option<&Segment>,
    container: &str,
) -> Option<ValidationException> {
    segment?.scte.as_ref()?;
    is_ism_container(container).then(|| {
        validation_failed(
            &format!("{SEGMENT_MEMBER}.scte"),
            &format!(
                "An {container} container endpoint can't signal SCTE-35 messages. Remove \
                 the SCTE configuration, or create an origin endpoint whose container type \
                 signals them"
            ),
            VALIDATION_ISM_CONTAINER_TYPE_WITH_SCTE,
        )
    })
}
