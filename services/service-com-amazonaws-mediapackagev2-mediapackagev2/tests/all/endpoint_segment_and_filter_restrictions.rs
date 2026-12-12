// SPDX-License-Identifier: CC0-1.0

//! What an origin endpoint's `Segment` and its manifests' `FilterConfiguration` may be
//! configured with, driven end-to-end over HTTP through the same router the emulator boots
//! and reusing the restJson1 client in `channel_lifecycle`.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than over one
//! recorded request:
//!
//! 1. A setting the model restricts to the endpoints of particular parent-channel
//!    `InputType`s is refused — with the `ValidationExceptionType` the model names for that
//!    combination, and with nothing stored — under a channel whose input type is not one of
//!    them, and accepted under one whose is; a restricted setting with a service-applied
//!    value is materialised only where it may be carried. The settings here are the ones
//!    INSIDE the segment and the manifests, which the sibling suite
//!    `endpoint_settings_by_input_type` does not reach: `Segment.SegmentDurationSeconds`
//!    (`MULTIVIEW_INPUT_TYPE_WITH_SEGMENT_DURATION`), `Segment.IncludeIframeOnlyStreams`
//!    (`MULTIVIEW_INPUT_TYPE_WITH_IFRAME_ONLY_STREAMS`), a manifest's `StartTag`
//!    (`MULTIVIEW_INPUT_TYPE_WITH_START_TAG`) and the members of a manifest's
//!    `FilterConfiguration` beside the pin and the egress delay
//!    (`MULTIVIEW_INPUT_TYPE_WITH_FILTER_CONFIGURATION`). The same restriction stated on a
//!    VALUE rather than on a member's presence is here too:
//!    `Segment.TsUseAudioRenditionGroup` may not be switched off on such an endpoint
//!    (`MULTIVIEW_TS_USE_AUDIO_RENDITION_GROUP_DISABLED`).
//! 2. A setting the endpoint's own `ContainerType` cannot act on is refused the same way:
//!    the Microsoft Smooth Streaming container signals no SCTE-35 messages, so a
//!    `Segment.Scte` block on one is `ISM_CONTAINER_TYPE_WITH_SCTE` — beside the two
//!    restrictions that container states on the segment's encryption block, which
//!    `origin_endpoint_encryption_settings` covers.
//! 3. A manifest's filter block names ONE window for its egress: a `ClipStartTime` beside
//!    a `Start` or an `End` is `CLIP_START_TIME_WITH_START_OR_END`, whatever the parent
//!    channel is.
//!
//! Every discriminator is the model's own (`smithy_query(query="shape",
//! shape="ValidationExceptionType")`), and the members each rule reads are the model's own
//! too (`smithy_query(query="shape", shape="Segment,FilterConfiguration,ContainerType")`:
//! the filter block declares `ManifestFilter`, `DrmSettings`, `Start`, `End`,
//! `TimeDelaySeconds`, `ClipStartTime` and `Multiview`, and `ContainerType` is CMAF | ISM |
//! TS).
//!
//! The rows span the model's whole `InputType` enum (HLS | CMAF | MULTIVIEW) plus the
//! absent case its doc defaults to HLS, both values of each restricted toggle, each
//! container type, the manifest family and the list position the offending member sits at,
//! and the absent case where the service's own value is reported instead. Each row is
//! driven through BOTH writers of an endpoint: the create, which must mint nothing when it
//! refuses, and the update, which must leave the stored endpoint and its entity tag exactly
//! as they were.

use serde_json::{json, Value};

use crate::channel_lifecycle::{at, error_type, minimal_endpoint, Emulator};
use crate::endpoint_settings_by_input_type::pin;
use crate::multiview_configuration_validation::multiview;

/// The CMAF channels a multiview parent offers as tiles:
/// `MultiviewConfiguration$AvailableSources` requires each source to be a channel of the
/// same group with an `InputType` of `CMAF`.
const SOURCES: [&str; 2] = ["segment-tile-one", "segment-tile-two"];

/// The layout such a parent offers, from the model's `MultiviewLayoutType` enum — the
/// two-tile one, so the source list above is the number of tiles it composites.
const LAYOUT: &str = "LAYOUT_2EH";

/// The segment target duration the service applies to an endpoint whose write names none
/// (`state::DEFAULT_SEGMENT_DURATION_SECONDS`), and the extra-I-frame-only-stream and
/// audio-rendition-group toggles it applies then
/// (`state::DEFAULT_INCLUDE_IFRAME_ONLY_STREAMS`,
/// `state::DEFAULT_TS_USE_AUDIO_RENDITION_GROUP`).
const APPLIED_SEGMENT_DURATION: i64 = 6;
const APPLIED_IFRAME_ONLY_STREAMS: bool = false;
const APPLIED_AUDIO_RENDITION_GROUP: bool = true;

/// Both published ends of `Segment$SegmentDurationSeconds`' `@range(1, 30)`, so a row can
/// submit the member at either end of what the model admits.
const MIN_SEGMENT_DURATION: i64 = 1;
const MAX_SEGMENT_DURATION: i64 = 30;

/// An instant a filter block's `Start`, `End` or `ClipStartTime` names, as restJson1
/// carries a `Timestamp`: epoch seconds, whole here so the number the service echoes back
/// is the one the row sent.
const INSTANT: i64 = 1_704_067_200;

/// What a write carrying the row's configuration must answer.
enum Expected {
    /// 200, with these JSON pointers reporting these values on every projection of the
    /// endpoint. `Value::Null` means the endpoint reports no such member.
    Stored(Vec<(&'static str, Value)>),
    /// 400 `ValidationException` carrying this `ValidationExceptionType`, naming this
    /// member path, and stating this requirement — with the store left alone.
    Refused {
        exception_type: &'static str,
        member: &'static str,
        requirement: &'static str,
    },
}

/// One row: the parent channel's input type, the endpoint configuration a write submits,
/// and what the service answers.
struct Case {
    label: &'static str,
    /// `None` names no input type at all, which the member's doc defaults to HLS.
    input_type: Option<&'static str>,
    /// The `CreateOriginEndpoint` / `UpdateOriginEndpoint` body, container type and
    /// manifests included.
    body: Value,
    expected: Expected,
}

/// A body publishing one HLS manifest, with the segment the row configures.
fn endpoint_with_segment(segment: Value) -> Value {
    json!({
        "ContainerType": "CMAF",
        "HlsManifests": [{"ManifestName": "index"}],
        "Segment": segment,
    })
}

/// A body publishing `manifests` in `family`, so a row can put its member on a manifest of
/// either HLS family, on a DASH manifest, or at a chosen position in the list.
fn endpoint_with_manifests(family: &str, manifests: Value) -> Value {
    let mut body = json!({"ContainerType": "CMAF"});
    body[family] = manifests;
    body
}

/// A body publishing one HLS manifest that carries `filter`.
fn endpoint_with_filter(filter: Value) -> Value {
    endpoint_with_manifests(
        "HlsManifests",
        json!([{"ManifestName": "index", "FilterConfiguration": filter}]),
    )
}

/// The rows about the members INSIDE a segment, and the start tag beside them.
fn segment_cases() -> Vec<Case> {
    vec![
        Case {
            label: "a segment duration under a multiview channel",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_segment(json!({"SegmentDurationSeconds": 4})),
            expected: Expected::Refused {
                exception_type: "MULTIVIEW_INPUT_TYPE_WITH_SEGMENT_DURATION",
                member: "segment.segmentDurationSeconds",
                requirement: "SegmentDurationSeconds can only be configured when the \
                              channel InputType is HLS or CMAF",
            },
        },
        Case {
            label: "the smallest segment duration the member admits, under a multiview \
                    channel",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_segment(json!({"SegmentDurationSeconds": MIN_SEGMENT_DURATION})),
            expected: Expected::Refused {
                exception_type: "MULTIVIEW_INPUT_TYPE_WITH_SEGMENT_DURATION",
                member: "segment.segmentDurationSeconds",
                requirement: "SegmentDurationSeconds can only be configured when the \
                              channel InputType is HLS or CMAF",
            },
        },
        Case {
            label: "the largest segment duration the member admits, under a CMAF-input \
                    channel",
            input_type: Some("CMAF"),
            body: endpoint_with_segment(json!({"SegmentDurationSeconds": MAX_SEGMENT_DURATION})),
            expected: Expected::Stored(vec![(
                "/Segment/SegmentDurationSeconds",
                json!(MAX_SEGMENT_DURATION),
            )]),
        },
        Case {
            label: "a segment duration under a channel naming no input type",
            input_type: None,
            body: endpoint_with_segment(json!({"SegmentDurationSeconds": 4})),
            expected: Expected::Stored(vec![("/Segment/SegmentDurationSeconds", json!(4))]),
        },
        Case {
            label: "no segment at all under a multiview channel: the restricted members \
                    are withheld and the others applied",
            input_type: Some("MULTIVIEW"),
            body: json!({
                "ContainerType": "CMAF",
                "HlsManifests": [{"ManifestName": "index"}],
            }),
            expected: Expected::Stored(vec![
                ("/Segment/SegmentDurationSeconds", Value::Null),
                ("/Segment/IncludeIframeOnlyStreams", Value::Null),
                (
                    "/Segment/TsUseAudioRenditionGroup",
                    json!(APPLIED_AUDIO_RENDITION_GROUP),
                ),
                ("/Segment/SegmentName", json!("segment")),
            ]),
        },
        Case {
            label: "no segment at all under an HLS-input channel: the service applies its \
                    own values for the same members",
            input_type: Some("HLS"),
            body: json!({
                "ContainerType": "CMAF",
                "HlsManifests": [{"ManifestName": "index"}],
            }),
            expected: Expected::Stored(vec![
                (
                    "/Segment/SegmentDurationSeconds",
                    json!(APPLIED_SEGMENT_DURATION),
                ),
                (
                    "/Segment/IncludeIframeOnlyStreams",
                    json!(APPLIED_IFRAME_ONLY_STREAMS),
                ),
            ]),
        },
        Case {
            label: "an extra I-frame-only stream asked for under a multiview channel",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_segment(json!({"IncludeIframeOnlyStreams": true})),
            expected: Expected::Refused {
                exception_type: "MULTIVIEW_INPUT_TYPE_WITH_IFRAME_ONLY_STREAMS",
                member: "segment.includeIframeOnlyStreams",
                requirement: "IncludeIframeOnlyStreams can only be configured when the \
                              channel InputType is HLS or CMAF",
            },
        },
        Case {
            label: "the extra I-frame-only stream turned OFF under a multiview channel: \
                    the member is restricted, not its value",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_segment(json!({"IncludeIframeOnlyStreams": false})),
            expected: Expected::Refused {
                exception_type: "MULTIVIEW_INPUT_TYPE_WITH_IFRAME_ONLY_STREAMS",
                member: "segment.includeIframeOnlyStreams",
                requirement: "IncludeIframeOnlyStreams can only be configured when the \
                              channel InputType is HLS or CMAF",
            },
        },
        Case {
            label: "an extra I-frame-only stream asked for under a CMAF-input channel",
            input_type: Some("CMAF"),
            body: endpoint_with_segment(json!({"IncludeIframeOnlyStreams": true})),
            expected: Expected::Stored(vec![("/Segment/IncludeIframeOnlyStreams", json!(true))]),
        },
        Case {
            label: "the audio rendition group switched off under a multiview channel",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_segment(json!({"TsUseAudioRenditionGroup": false})),
            expected: Expected::Refused {
                exception_type: "MULTIVIEW_TS_USE_AUDIO_RENDITION_GROUP_DISABLED",
                member: "segment.tsUseAudioRenditionGroup",
                requirement: "TsUseAudioRenditionGroup can't be false when the channel \
                              InputType is MULTIVIEW",
            },
        },
        Case {
            label: "the audio rendition group named at the one value a multiview channel's \
                    endpoint may have",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_segment(json!({"TsUseAudioRenditionGroup": true})),
            expected: Expected::Stored(vec![("/Segment/TsUseAudioRenditionGroup", json!(true))]),
        },
        Case {
            label: "the audio rendition group switched off under a CMAF-input channel",
            input_type: Some("CMAF"),
            body: endpoint_with_segment(json!({"TsUseAudioRenditionGroup": false})),
            expected: Expected::Stored(vec![("/Segment/TsUseAudioRenditionGroup", json!(false))]),
        },
        Case {
            label: "a start tag on an HLS manifest under a multiview channel",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_manifests(
                "HlsManifests",
                json!([{"ManifestName": "index", "StartTag": {"TimeOffset": 20.0}}]),
            ),
            expected: Expected::Refused {
                exception_type: "MULTIVIEW_INPUT_TYPE_WITH_START_TAG",
                member: "startTag",
                requirement: "StartTag can only be configured when the channel InputType \
                              is HLS or CMAF",
            },
        },
        Case {
            label: "a start tag on the second HLS manifest under a multiview channel",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_manifests(
                "HlsManifests",
                json!([
                    {"ManifestName": "index"},
                    {"ManifestName": "second", "StartTag": {"TimeOffset": -20.0, "Precise": true}},
                ]),
            ),
            expected: Expected::Refused {
                exception_type: "MULTIVIEW_INPUT_TYPE_WITH_START_TAG",
                member: "startTag",
                requirement: "StartTag can only be configured when the channel InputType \
                              is HLS or CMAF",
            },
        },
        Case {
            label: "a start tag whose offset the durations admit, under a CMAF-input \
                    channel",
            input_type: Some("CMAF"),
            body: endpoint_with_manifests(
                "HlsManifests",
                json!([{"ManifestName": "index", "StartTag": {"TimeOffset": 20.0}}]),
            ),
            expected: Expected::Stored(vec![(
                "/HlsManifests/0/StartTag/TimeOffset",
                json!(20.0),
            )]),
        },
        Case {
            label: "a manifest carrying no start tag under a multiview channel",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_manifests(
                "HlsManifests",
                json!([{"ManifestName": "index", "ManifestWindowSeconds": 120}]),
            ),
            expected: Expected::Stored(vec![(
                "/HlsManifests/0/ManifestWindowSeconds",
                json!(120),
            )]),
        },
    ]
}

/// The rows about the SCTE block the endpoint's own container format decides, and about the
/// one window a manifest's filter block may name. Both are read from the request alone, so
/// each row runs under a channel that carries every container type — the service's own
/// input type.
fn container_and_filter_cases() -> Vec<Case> {
    vec![
        Case {
            label: "an SCTE block on an ISM container endpoint",
            input_type: Some("HLS"),
            body: json!({
                "ContainerType": "ISM",
                "MssManifests": [{"ManifestName": "smooth"}],
                "Segment": {"Scte": {"ScteFilter": ["BREAK", "PROVIDER_ADVERTISEMENT"]}},
            }),
            expected: Expected::Refused {
                exception_type: "ISM_CONTAINER_TYPE_WITH_SCTE",
                member: "segment.scte",
                requirement: "An ISM container endpoint can't signal SCTE-35 messages",
            },
        },
        Case {
            label: "an SCTE block carrying no member at all on an ISM container endpoint",
            input_type: Some("HLS"),
            body: json!({
                "ContainerType": "ISM",
                "MssManifests": [{"ManifestName": "smooth"}],
                "Segment": {"Scte": {}},
            }),
            expected: Expected::Refused {
                exception_type: "ISM_CONTAINER_TYPE_WITH_SCTE",
                member: "segment.scte",
                requirement: "An ISM container endpoint can't signal SCTE-35 messages",
            },
        },
        Case {
            label: "an ISM container endpoint configuring no SCTE block",
            input_type: Some("HLS"),
            body: json!({
                "ContainerType": "ISM",
                "MssManifests": [{"ManifestName": "smooth"}],
                "Segment": {"SegmentName": "smooth-seg"},
            }),
            expected: Expected::Stored(vec![
                ("/Segment/Scte", Value::Null),
                ("/Segment/SegmentName", json!("smooth-seg")),
            ]),
        },
        Case {
            label: "an SCTE block on a TS container endpoint",
            input_type: Some("HLS"),
            body: json!({
                "ContainerType": "TS",
                "HlsManifests": [{"ManifestName": "index"}],
                "Segment": {"Scte": {"ScteFilter": ["BREAK"]}},
            }),
            expected: Expected::Stored(vec![
                ("/Segment/Scte/ScteFilter/0", json!("BREAK")),
                ("/Segment/Scte/ScteInSegments", json!("NONE")),
            ]),
        },
        Case {
            label: "an SCTE block on a CMAF container endpoint",
            input_type: Some("HLS"),
            body: json!({
                "ContainerType": "CMAF",
                "HlsManifests": [{"ManifestName": "index"}],
                "Segment": {"Scte": {"ScteInSegments": "ALL"}},
            }),
            expected: Expected::Stored(vec![("/Segment/Scte/ScteInSegments", json!("ALL"))]),
        },
        Case {
            label: "a clip start time beside a start time",
            input_type: Some("HLS"),
            body: endpoint_with_filter(json!({"ClipStartTime": INSTANT, "Start": INSTANT})),
            expected: Expected::Refused {
                exception_type: "CLIP_START_TIME_WITH_START_OR_END",
                member: "hlsManifests.1.member.filterConfiguration.clipStartTime",
                requirement: "A clip start time can't be combined with a start or an end \
                              time",
            },
        },
        Case {
            label: "a clip start time beside an end time",
            input_type: Some("CMAF"),
            body: endpoint_with_filter(json!({
                "ClipStartTime": INSTANT,
                "End": INSTANT + 3600,
            })),
            expected: Expected::Refused {
                exception_type: "CLIP_START_TIME_WITH_START_OR_END",
                member: "hlsManifests.1.member.filterConfiguration.clipStartTime",
                requirement: "A clip start time can't be combined with a start or an end \
                              time",
            },
        },
        Case {
            label: "a clip start time beside both bounds",
            input_type: Some("HLS"),
            body: endpoint_with_filter(json!({
                "ClipStartTime": INSTANT,
                "Start": INSTANT,
                "End": INSTANT + 3600,
                "ManifestFilter": "video_height:100-800",
            })),
            expected: Expected::Refused {
                exception_type: "CLIP_START_TIME_WITH_START_OR_END",
                member: "hlsManifests.1.member.filterConfiguration.clipStartTime",
                requirement: "A clip start time can't be combined with a start or an end \
                              time",
            },
        },
        Case {
            label: "the second DASH manifest of a list carrying the clip start time beside \
                    a start time",
            input_type: Some("CMAF"),
            body: endpoint_with_manifests(
                "DashManifests",
                json!([
                    {"ManifestName": "first", "FilterConfiguration": {"Start": INSTANT}},
                    {
                        "ManifestName": "second",
                        "FilterConfiguration": {"ClipStartTime": INSTANT, "End": INSTANT + 60},
                    },
                ]),
            ),
            expected: Expected::Refused {
                exception_type: "CLIP_START_TIME_WITH_START_OR_END",
                member: "dashManifests.2.member.filterConfiguration.clipStartTime",
                requirement: "A clip start time can't be combined with a start or an end \
                              time",
            },
        },
        Case {
            label: "a clip start time on its own",
            input_type: Some("HLS"),
            body: endpoint_with_filter(json!({"ClipStartTime": INSTANT})),
            expected: Expected::Stored(vec![(
                "/HlsManifests/0/FilterConfiguration/ClipStartTime",
                json!(INSTANT),
            )]),
        },
        Case {
            label: "a start and an end time with no clip start time",
            input_type: Some("HLS"),
            body: endpoint_with_filter(json!({"Start": INSTANT, "End": INSTANT + 3600})),
            expected: Expected::Stored(vec![
                ("/HlsManifests/0/FilterConfiguration/Start", json!(INSTANT)),
                (
                    "/HlsManifests/0/FilterConfiguration/End",
                    json!(INSTANT + 3600),
                ),
            ]),
        },
    ]
}

/// The rows about the members of a filter block an endpoint of a channel that composites
/// its tiles from other channels may not be configured with — and the two it may: the
/// pinned combination, which only such an endpoint carries, and the egress time delay the
/// model names a multiview-specific refusal of its own for
/// (`MULTIVIEW_INVALID_TIME_DELAY_SECONDS`).
fn multiview_filter_cases() -> Vec<Case> {
    /// One refused filter member, as the member path inside the block and the label the
    /// refusal states for it.
    fn refused(member: &'static str, label: &'static str) -> Expected {
        Expected::Refused {
            exception_type: "MULTIVIEW_INPUT_TYPE_WITH_FILTER_CONFIGURATION",
            member,
            requirement: label,
        }
    }

    vec![
        Case {
            label: "a manifest filter under a multiview channel",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_filter(json!({"ManifestFilter": "video_height:100-800"})),
            expected: refused(
                "hlsManifests.1.member.filterConfiguration.manifestFilter",
                "ManifestFilter can only be configured when the channel InputType is HLS \
                 or CMAF",
            ),
        },
        Case {
            label: "a DRM setting under a multiview channel",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_filter(json!({"DrmSettings": "widevine"})),
            expected: refused(
                "hlsManifests.1.member.filterConfiguration.drmSettings",
                "DrmSettings can only be configured when the channel InputType is HLS or \
                 CMAF",
            ),
        },
        Case {
            label: "a start time under a multiview channel",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_filter(json!({"Start": INSTANT})),
            expected: refused(
                "hlsManifests.1.member.filterConfiguration.start",
                "Start can only be configured when the channel InputType is HLS or CMAF",
            ),
        },
        Case {
            label: "an end time under a multiview channel",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_filter(json!({"End": INSTANT + 60})),
            expected: refused(
                "hlsManifests.1.member.filterConfiguration.end",
                "End can only be configured when the channel InputType is HLS or CMAF",
            ),
        },
        Case {
            label: "a clip start time under a multiview channel",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_filter(json!({"ClipStartTime": INSTANT})),
            expected: refused(
                "hlsManifests.1.member.filterConfiguration.clipStartTime",
                "ClipStartTime can only be configured when the channel InputType is HLS \
                 or CMAF",
            ),
        },
        Case {
            label: "the first restricted member the block carries is the one reported",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_filter(json!({
                "End": INSTANT + 60,
                "ManifestFilter": "video_height:100-800",
            })),
            expected: refused(
                "hlsManifests.1.member.filterConfiguration.manifestFilter",
                "ManifestFilter can only be configured when the channel InputType is HLS \
                 or CMAF",
            ),
        },
        Case {
            label: "the second DASH manifest of a list carrying the manifest filter under \
                    a multiview channel",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_manifests(
                "DashManifests",
                json!([
                    {"ManifestName": "first"},
                    {
                        "ManifestName": "second",
                        "FilterConfiguration": {"ManifestFilter": "audio_sample_rate:0-44100"},
                    },
                ]),
            ),
            expected: refused(
                "dashManifests.2.member.filterConfiguration.manifestFilter",
                "ManifestFilter can only be configured when the channel InputType is HLS \
                 or CMAF",
            ),
        },
        Case {
            // The clip-start-time rule is about the request alone, so it is settled before
            // the parent channel is consulted at all.
            label: "a clip start time beside a start time under a multiview channel",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_filter(json!({"ClipStartTime": INSTANT, "Start": INSTANT})),
            expected: Expected::Refused {
                exception_type: "CLIP_START_TIME_WITH_START_OR_END",
                member: "hlsManifests.1.member.filterConfiguration.clipStartTime",
                requirement: "A clip start time can't be combined with a start or an end \
                              time",
            },
        },
        Case {
            label: "an egress time delay under a multiview channel, which carries the \
                    member",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_filter(json!({"TimeDelaySeconds": 60})),
            expected: Expected::Stored(vec![(
                "/HlsManifests/0/FilterConfiguration/TimeDelaySeconds",
                json!(60),
            )]),
        },
        Case {
            label: "a pinned combination the multiview channel offers",
            input_type: Some("MULTIVIEW"),
            body: endpoint_with_filter(pin(LAYOUT, &SOURCES)),
            expected: Expected::Stored(vec![(
                "/HlsManifests/0/FilterConfiguration/Multiview/Layout",
                json!(LAYOUT),
            )]),
        },
        Case {
            label: "a manifest filter under a CMAF-input channel",
            input_type: Some("CMAF"),
            body: endpoint_with_filter(json!({"ManifestFilter": "video_height:100-800"})),
            expected: Expected::Stored(vec![(
                "/HlsManifests/0/FilterConfiguration/ManifestFilter",
                json!("video_height:100-800"),
            )]),
        },
        Case {
            label: "a start and an end time under a channel naming no input type",
            input_type: None,
            body: endpoint_with_filter(json!({"Start": INSTANT, "End": INSTANT + 60})),
            expected: Expected::Stored(vec![(
                "/HlsManifests/0/FilterConfiguration/Start",
                json!(INSTANT),
            )]),
        },
    ]
}

/// Assert that `body` is this service's `ValidationException` carrying `exception_type`,
/// naming `member` in the message form this whole service states, and stating
/// `requirement`.
fn assert_refused(
    case: &str,
    projection: &str,
    status: u16,
    body: &Value,
    exception_type: &str,
    member: &str,
    requirement: &str,
) {
    assert_eq!(
        status, 400,
        "case {case:?}: {projection} expected 400, got {status} {body}"
    );
    assert_eq!(
        error_type(body),
        "ValidationException",
        "case {case:?}: {projection} expected ValidationException, got {body}"
    );
    assert_eq!(
        body.get("ValidationExceptionType")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        exception_type,
        "case {case:?}: {projection} expected ValidationExceptionType {exception_type}, \
         got {body}"
    );
    let message = body
        .get("Message")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let expected = format!("Validation error encountered at request.{member}: {requirement}");
    assert!(
        message.starts_with(&expected),
        "case {case:?}: {projection} expected a message starting {expected:?}, got \
         {message:?}"
    );
}

/// A channel group holding one channel of the given input type, with the tile sources a
/// multiview channel names seeded as CMAF channels of the same group first.
async fn parent_chain(emulator: &Emulator, case: &str, group: &str, channel: &str, body: Value) {
    let (status, answer) = emulator.create_group(group, json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateChannelGroup expected 200, got {status} {answer}"
    );
    if body.get("InputType") == Some(&json!("MULTIVIEW")) {
        for source in SOURCES {
            let (status, answer) = emulator
                .create_channel(group, source, json!({"InputType": "CMAF"}))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: seeding source {source} expected 200, got {status} {answer}"
            );
        }
    }
    let (status, answer) = emulator.create_channel(group, channel, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateChannel expected 200, got {status} {answer}"
    );
}

/// A channel body for one input type: `None` names no input type at all, and a multiview
/// channel carries the configuration its input type requires.
fn channel_body(input_type: Option<&str>) -> Value {
    match input_type {
        None => json!({}),
        Some("MULTIVIEW") => json!({
            "InputType": "MULTIVIEW",
            "MultiviewConfiguration": multiview(&SOURCES, &[LAYOUT]),
        }),
        Some(input_type) => json!({"InputType": input_type}),
    }
}

/// Drive every row of `cases` through both writers of an origin endpoint.
///
/// A row the service refuses is asserted twice: on the create, which must mint nothing, and
/// on an update of an endpoint that already exists, which must leave it — and the entity
/// tag its caller holds — exactly as it was. A row it stores is asserted on the create
/// response, on a later read, and on an update that re-submits the same configuration, so a
/// value the service applies is reported by every projection.
async fn drive(prefix: &str, cases: Vec<Case>) {
    let emulator = Emulator::new();

    for (index, case) in cases.into_iter().enumerate() {
        let label = case.label;
        let group = format!("{prefix}-group-{index}");
        let channel = format!("{prefix}-channel-{index}");
        let endpoint = format!("{prefix}-endpoint-{index}");
        parent_chain(
            &emulator,
            label,
            &group,
            &channel,
            channel_body(case.input_type),
        )
        .await;
        let container = case.body["ContainerType"]
            .as_str()
            .unwrap_or_else(|| panic!("case {label:?}: every row names a container type"))
            .to_string();

        let (status, created) = emulator
            .create_endpoint(&group, &channel, &endpoint, case.body.clone())
            .await;

        match &case.expected {
            Expected::Refused {
                exception_type,
                member,
                requirement,
            } => {
                assert_refused(
                    label,
                    "CreateOriginEndpoint",
                    status,
                    &created,
                    exception_type,
                    member,
                    requirement,
                );
                let (status, read) = emulator.get_endpoint(&group, &channel, &endpoint).await;
                assert_eq!(
                    status, 404,
                    "case {label:?}: a refused create must mint nothing, got {status} {read}"
                );

                // The same configuration through the update, against an endpoint that
                // exists: the same refusal, and the stored endpoint untouched.
                let (status, baseline) = emulator
                    .create_endpoint(
                        &group,
                        &channel,
                        &endpoint,
                        minimal_endpoint(&container),
                    )
                    .await;
                assert_eq!(
                    status, 200,
                    "case {label:?}: the baseline create expected 200, got {status} {baseline}"
                );
                let (status, answer) = emulator
                    .update_endpoint(&group, &channel, &endpoint, case.body.clone(), &[])
                    .await;
                assert_refused(
                    label,
                    "UpdateOriginEndpoint",
                    status,
                    &answer,
                    exception_type,
                    member,
                    requirement,
                );
                let (status, read) = emulator.get_endpoint(&group, &channel, &endpoint).await;
                assert_eq!(
                    status, 200,
                    "case {label:?}: the endpoint must still be readable, got {status} {read}"
                );
                assert_eq!(
                    read["ETag"], baseline["ETag"],
                    "case {label:?}: a refused update must not rotate the entity tag, got \
                     {read}"
                );
                assert_eq!(
                    read["Segment"], baseline["Segment"],
                    "case {label:?}: a refused update must leave the stored segment as it \
                     was, got {read}"
                );
            }
            Expected::Stored(pinned) => {
                assert_eq!(
                    status, 200,
                    "case {label:?}: CreateOriginEndpoint expected 200, got {status} {created}"
                );
                let (status, read) = emulator.get_endpoint(&group, &channel, &endpoint).await;
                assert_eq!(
                    status, 200,
                    "case {label:?}: GetOriginEndpoint expected 200, got {status} {read}"
                );
                let (status, updated) = emulator
                    .update_endpoint(&group, &channel, &endpoint, case.body.clone(), &[])
                    .await;
                assert_eq!(
                    status, 200,
                    "case {label:?}: UpdateOriginEndpoint expected 200, got {status} {updated}"
                );
                for (pointer, expected) in pinned {
                    for (projection, answer) in [
                        ("CreateOriginEndpoint", &created),
                        ("GetOriginEndpoint", &read),
                        ("UpdateOriginEndpoint", &updated),
                    ] {
                        let actual = at(answer, pointer);
                        assert_eq!(
                            &actual, expected,
                            "case {label:?}: {projection} {pointer} expected {expected}, \
                             got {actual}"
                        );
                    }
                }
            }
        }
    }
}

/// RULE — a member of an origin endpoint's segment, or a manifest's start tag, that the
/// model restricts to the endpoints of particular parent-channel input types is refused
/// with the model's own discriminator under a channel whose input type is not one of them,
/// accepted under one whose is, and its service-applied value materialised only where the
/// member may be carried at all.
#[tokio::test]
async fn a_segments_restricted_members_follow_the_parent_channels_input_type() {
    drive("segment-input", segment_cases()).await;
}

/// RULE — a `Segment.Scte` block is refused on an endpoint whose container format signals
/// no SCTE-35 messages, and a manifest's filter block names one window for its egress: a
/// clip start time beside a start or an end time is refused wherever it sits.
#[tokio::test]
async fn a_segment_and_filter_block_are_judged_against_the_container_and_each_other() {
    drive("container-filter", container_and_filter_cases()).await;
}

/// RULE — the members of a manifest's `FilterConfiguration` the model restricts to the
/// endpoints of a channel that ingests a stream of its own are refused on an endpoint of
/// one that composites its tiles from other channels, at the manifest the block sits on,
/// while the two members such an endpoint does carry — the pinned combination and the
/// egress time delay — are stored and reported back.
#[tokio::test]
async fn a_multiview_channels_endpoint_carries_only_the_filter_members_it_may() {
    drive("multiview-filter", multiview_filter_cases()).await;
}
