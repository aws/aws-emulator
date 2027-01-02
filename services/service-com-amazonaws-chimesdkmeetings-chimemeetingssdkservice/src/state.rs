// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-chimesdkmeetings-chimemeetingssdkservice service.
//!
//! The meeting is this service's primary resource and its attendees live INSIDE it, so one
//! [`StoredMeeting`] map holds both, and every one of this service's sixteen operations
//! reaches it. Which of them WRITE it and which only READ it is what a caller after them
//! sees, so both sets are named here — a reader changing this map's shape, its locking or
//! its bounds needs the whole set, and only the writers can leave a later caller seeing
//! something different:
//!
//! | what it changes in the map | operations |
//! |---|---|
//! | the meeting record itself | `CreateMeeting` and `CreateMeetingWithAttendees` insert one ([`create_meeting`]); `DeleteMeeting` removes one, with everything nested in it and every REPLICA attached to it ([`ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::forget_meeting_and_replicas`]) |
//! | the attendees nested under a meeting | `CreateAttendee`, `BatchCreateAttendee` and `CreateMeetingWithAttendees` insert them ([`admit_attendees`]); `DeleteAttendee` removes one; `UpdateAttendeeCapabilities` and `BatchUpdateAttendeeCapabilitiesExcept` assign `Attendee.Capabilities` |
//! | the transcription in force for a meeting | `StartMeetingTranscription` and `StopMeetingTranscription` write [`StoredMeeting::transcription`] |
//! | nothing — these only READ it | `GetMeeting`, `GetAttendee` and `ListAttendees` project what is stored (the single-attendee routes resolve their pair through [`ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::addressed_attendee`], which writes nothing); `TagResource`, `UntagResource` and `ListTagsForResource` read whether the `ResourceARN` addresses a meeting at all ([`tagging_address_refusal`]), of which the first two then write the tag directory below and the third writes nothing at all; and the media plane (`crate::service::media_plane`) resolves a dialled address against it |
//!
//! `tests/all/stored_meeting_map_access.rs` pins that split: it drives each of the sixteen
//! operations, and a dialled media address, over the wire and compares the map before and
//! after.
//!
//! Nesting the attendees under their meeting is what makes `DeleteMeeting` remove them
//! transitively and makes it impossible for `ListAttendees`/`GetAttendee` to reach another
//! meeting's attendees.
//!
//! The derivations beside the map — the GUID minting, the `MediaPlacement` endpoints (in
//! [`media_endpoints`]), the ARN, the documented capability defaults (in
//! [`capability_defaults`]) and the documented attendee ceiling — live here rather than in a
//! handler because several operation files share them, and a second copy of any of them
//! would let two operations disagree about one meeting.
//!
//! # Every store here is bounded
//!
//! This process authenticates nobody, so a caller that reaches it must not be able to
//! grow its memory without limit:
//!
//! | store | ceiling | release |
//! |---|---|---|
//! | [`ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::meetings`] | [`MAX_MEETINGS`] | `DeleteMeeting`, or either create — `CreateMeeting` and `CreateMeetingWithAttendees` — is refused ([`meeting_capacity_refusal`]) |
//! | [`StoredMeeting::attendees`] | [`attendee_ceiling`] per meeting | `DeleteAttendee`/`DeleteMeeting`, or any of the three routes that admit attendees — `CreateAttendee`, `BatchCreateAttendee` and `CreateMeetingWithAttendees` — is refused ([`attendee_capacity_refusal`]) |
//! | [`ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::meeting_by_client_request_token`] | one entry per live meeting | the entry is dropped with its meeting |
//! | the record of ended meetings | [`MAX_ENDED_MEETINGS`] | the oldest id is forgotten when the next meeting ends |
//!
//! One thing this service reads is NOT in the struct below, because the other Chime
//! services read and write it too and the engine keys state by type: the family's
//! ARN-keyed TAG directory ([`chime_tags`]), which holds the tags of every meeting —
//! including the ones a create was given.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest as _, Sha256};

use ::service_common::page_tokens::{scope_digest, PageTokenKey};

use crate::ops::types::{
    Attendee, AttendeeCapabilities, BadRequestException, CreateAttendeeError2,
    CreateAttendeeRequestItem, ForbiddenException, LimitExceededException, MediaPlacement, Meeting,
    MeetingFeaturesConfiguration, NotFoundException, NotificationsConfiguration,
    ResourceNotFoundException, ServiceFailureException, Tag, TranscriptionConfiguration,
};

/// The addresses a meeting's `MediaPlacement` announces, which every projection of a
/// meeting composes on this emulator's one published endpoint base, whichever request
/// reads it.
mod media_endpoints;
pub use media_endpoints::*;

/// The verdict the three generic tagging operations share: whether a `ResourceARN` may be
/// addressed at all, and which refusal it earns when it may not.
mod tagging;
pub use tagging::*;

/// The meeting and attendee events a meeting's `NotificationsConfiguration` is delivered,
/// and the one place this crate delivers them.
mod meeting_notifications;
pub use meeting_notifications::*;

/// The per-item rule a meeting admits ONE attendee by, which the three operations that
/// create attendees share.
mod attendee_admission;
pub use attendee_admission::*;

/// The meeting record a create mints and persists, which the two operations that create a
/// meeting share.
mod meeting_creation;
pub use meeting_creation::*;

/// WHICH meeting a `PrimaryMeetingId` may name, and what becomes of the replicas attached to
/// a meeting when that meeting is deleted.
mod media_replication;
pub use media_replication::*;

/// WHICH Regions a meeting may be created in — the closed list the model documents on
/// `MediaRegion`, which the two operations that create a meeting share.
mod media_region;
pub use media_region::*;

/// WHICH `MeetingFeatures` a created meeting carries: the settings its create named, and no
/// configuration at all when it named none.
mod meeting_features;
pub use meeting_features::*;

/// WHEN a meeting must name its own `MeetingFeatures.Attendee.MaxCount` — the
/// co-requirement the model documents on the top value of each maximum-resolution axis,
/// which the two operations that create a meeting share.
mod attendee_max_count;
pub use attendee_max_count::*;

/// WHICH refusal a request pairing one `AttendeeId` with one `MeetingId` earns, and in
/// which order the two facts behind it are read, for the three operations that address a
/// single attendee inside a meeting.
mod attendee_lookup;
pub use attendee_lookup::*;

/// WHICH capability set an attendee created with none of its own takes from its meeting's
/// `MeetingFeatures`, which the three operations that create attendees share.
mod capability_defaults;
pub use capability_defaults::*;

/// The `arnNamespace` this service's ARNs carry (`OPERATIONS.md`, `## Wire protocol`).
pub const ARN_NAMESPACE: &str = "chime";

/// The resource TYPE a meeting's ARN carries (`…:chime:<region>:<account>:meeting/<id>`,
/// as [`meeting_arn`] derives it). It is the one resource type this service mints, so it
/// is the one an ARN has to carry for this store to say whether the resource exists.
pub const MEETING_RESOURCE_TYPE: &str = "meeting";

/// How many tags one resource of THIS service carries at once: the bound its own model
/// declares on `TagList` (`@length(min: 0, max: 50)`,
/// `smithy_query(query="shape",shape="TagList")`), which is the family's usual one — so
/// the shared directory's default bound is this service's bound too.
pub const MAX_TAGS_PER_RESOURCE: usize = ::service_common::chime_tags::MAX_TAGS_PER_RESOURCE;

// The values of the model's `MediaCapabilities` enum
// (`smithy_query(query="shape",shape="MediaCapabilities")` -> `SendReceive | Send |
// Receive | None`). Named once here so the capability rules below read as the
// documentation states them.
pub const CAPABILITY_SEND_RECEIVE: &str = "SendReceive";
pub const CAPABILITY_SEND: &str = "Send";
pub const CAPABILITY_RECEIVE: &str = "Receive";
pub const CAPABILITY_NONE: &str = "None";

/// The `None` member of both `VideoResolution` and `ContentResolution`.
pub const RESOLUTION_NONE: &str = "None";

/// The resolution a meeting's video features carry when the request names none.
///
/// From the model: `VideoFeatures$MaxResolution` documents "Defaults to `HD`."
pub const DEFAULT_VIDEO_MAX_RESOLUTION: &str = "HD";

/// The resolution a meeting's content features carry when the request names none.
///
/// From the model: `ContentFeatures$MaxResolution` documents "Defaults to `FHD`."
pub const DEFAULT_CONTENT_MAX_RESOLUTION: &str = "FHD";

/// The TOP `VideoResolution` value: the one a request may ask for only when it also names
/// its own `MeetingFeatures.Attendee.MaxCount` ([`attendee_max_count_refusal`]), and the one
/// that reduces the attendee count the documentation gives a meeting.
pub const VIDEO_RESOLUTION_FHD: &str = "FHD";

/// The TOP `ContentResolution` value, under the same co-requirement and with the same
/// effect on the documented attendee count as [`VIDEO_RESOLUTION_FHD`].
pub const CONTENT_RESOLUTION_UHD: &str = "UHD";

/// How many attendees a meeting admits when it names no `MeetingFeatures.Attendee.MaxCount`
/// and asks for neither `Video.MaxResolution: FHD` nor `Content.MaxResolution: UHD`.
///
/// From the model: `AttendeeFeatures` documents "the maximum number of attendees changes
/// from the default of `250` to `25`" in those two cases, and `AttendeeMax` is
/// `@range(1..250)`.
pub const DEFAULT_MAX_ATTENDEES: usize = 250;

/// How many attendees the documentation gives a meeting that asks for
/// `Video.MaxResolution: FHD` or `Content.MaxResolution: UHD` and names no
/// `Attendee.MaxCount` of its own (`AttendeeFeatures`, same sentence as
/// [`DEFAULT_MAX_ATTENDEES`]) — a combination neither create stores, because the top value
/// of either axis may be asked for only beside that count
/// ([`attendee_max_count_refusal`]).
pub const REDUCED_MAX_ATTENDEES: usize = 25;

/// The page size `ListAttendees` serves when the request names no `MaxResults`: the
/// maximum the model allows that member (`ListAttendeesRequest$MaxResults`, range 1..100).
pub const MAX_LIST_PAGE_SIZE: i32 = 100;

/// The most meetings this emulator holds at once.
///
/// `meetings` grows by one record per create this store ADMITS — every operation that
/// mints a meeting reaches the ONE insert into it ([`create_meeting`]), having first read
/// this ceiling's one verdict ([`meeting_capacity_refusal`]), while a create replaying its
/// own operation's `ClientRequestToken`
/// ([`ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::replayed_meeting`]) answers
/// with the meeting that token already names and grows it by none — and it shrinks only on
/// `DeleteMeeting`, so without a ceiling its size is set by how many requests a caller
/// makes. WHICH operations mint one is named once, in the bound table of the module
/// header, and deliberately not counted again here: a second list of them beside that one
/// drifts behind the code the moment a call site is added, whereas the condition — reaching
/// that insert — stays true however many operations reach it, and what keeps it honest is a
/// test (`tests/all/meeting_store_growth_census.rs`) rather than a comment.
///
/// AWS bounds the same thing with an adjustable per-account
/// service quota that is not in the model, so this number is the EMULATOR's own bound
/// rather than a claim about AWS's — while the refusal it produces is the error the model
/// declares for exactly this case: `LimitExceededException` (HTTP 400, "The request
/// exceeds the resource limit.").
pub const MAX_MEETINGS: usize = 250;

/// How many ENDED meetings this emulator remembers having ended.
///
/// A meeting that was deleted is reported differently from an id that never named one
/// (see [`ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::meeting_absent`]), so
/// the ids of deleted meetings have to be remembered — and that record, unlike the
/// meetings themselves, is never released by a client call. It is therefore a bounded
/// FIFO: the oldest id is forgotten when the next one is recorded, after which that id
/// reads as one that never named a meeting again. The bound is the EMULATOR's own, chosen
/// to match [`MAX_MEETINGS`] so a caller that deletes every meeting it created still sees
/// every one of them reported as ended.
pub const MAX_ENDED_MEETINGS: usize = MAX_MEETINGS;

// The failures these operations share. Each handler raises them through its OWN
// operation's error enum (the variants a model declares differ per operation), but the
// payload inside is the same refusal, and a payload built inline in each handler that
// raises it drifts in wording. These constructors are the one place each payload's
// `Code`, message and `RequestId` are chosen.

/// The `RequestId` one refusal names the refused call by.
///
/// EVERY error shape of this service declares the member: `BadRequestException`,
/// `ForbiddenException`, `LimitExceededException`, `NotFoundException`,
/// `ResourceNotFoundException`, `ServiceFailureException`, `ServiceUnavailableException`,
/// `ThrottlingException`, `UnauthorizedException`, `UnprocessableEntityException`,
/// `ConflictException` and `TooManyTagsException` all carry `Code`, `Message` and
/// `RequestId` (`smithy_query(query="shape",shape="NotFoundException")`), the last
/// documented "The request ID associated with the call responsible for the exception." —
/// so every refusal fills it, whichever operation refused and whichever class it refused
/// with. It is what an SDK surfaces as the failed call's request id and what a client
/// quotes when reporting the failure, so a refusal without it leaves a client-side failure
/// impossible to correlate with the refusal that caused it.
///
/// One id per refusal, minted by the one source every emulated service's responses name
/// their request with, so two refusals are distinguishable. It is derived from NOTHING in
/// the request or in this store — the id NAMES the call, it does not describe it — which
/// is also why a reporting operation answers with one without writing to the state it
/// reports on.
fn refusal_request_id() -> Option<String> {
    Some(::service_common::query_error_envelope::new_request_id())
}

/// The `Code` every `BadRequestException` of this service carries: the request broke a rule
/// the service enforces, which is the fact the shape itself states.
pub const BAD_REQUEST_CODE: &str = "BadRequest";

/// `BadRequestException`'s payload: the request broke a rule the service enforces but the
/// model cannot express, so the boundary validator passed it.
pub fn bad_request(message: impl Into<String>) -> BadRequestException {
    bad_request_with_code(BAD_REQUEST_CODE, message)
}

/// `BadRequestException`'s payload carrying a `Code` this service did not pick: the one the
/// member owning a WITHDRAWN resource published for a tagging call naming its ARN
/// (`::service_common::chime_tags::Withdrawal`).
///
/// Only the SHAPE and the `RequestId` are this service's — the shape is what THIS model
/// declares, the id names THIS call. The `Code` and the sentence are the owner's, because
/// they state a fact about the owner's resource and the `Code` is what a client branches on,
/// so a code picked here instead would be one the owner never serves for that ARN.
pub fn bad_request_with_code(
    code: impl Into<String>,
    message: impl Into<String>,
) -> BadRequestException {
    BadRequestException {
        code: Some(code.into()),
        message: Some(message.into()),
        request_id: refusal_request_id(),
    }
}

/// The prefix the model RESERVES in the two caller-supplied identifiers of this service.
///
/// From the model: `CreateAttendeeRequest$ExternalUserId` and
/// `CreateMeetingRequest$ExternalMeetingId` both document "Values that begin with `aws:`
/// are reserved. You can't configure a value that uses this prefix. Case insensitive."
/// (`smithy_query(query="doc",shape="CreateAttendeeRequest",member="ExternalUserId")`) —
/// which is why [`reserved_prefix_refusal`] compares it without regard to case.
pub const RESERVED_IDENTIFIER_PREFIX: &str = "aws:";

/// How a request naming the reserved prefix in `member` is refused.
///
/// The sentence is FIXED text for this error class apart from the INPUT MEMBER it names,
/// which is what tells a caller which of the identifiers it supplied was the offending
/// one; no value of the request is in it — the prefix it quotes is the reserved one as the
/// documentation writes it, not the casing the request happened to use.
pub fn reserved_prefix_problem(member: &str) -> String {
    format!("Validation error for {member}, prefix '{RESERVED_IDENTIFIER_PREFIX}' is reserved.")
}

/// `None` when `value` may be stored under `member`, or the refusal when it begins with
/// the prefix the model reserves.
///
/// The comparison is CASE-INSENSITIVE, as the documentation of both members states ("Case
/// insensitive."), so the reserved namespace cannot be entered by changing the casing of
/// the prefix. Only the beginning of the value is compared: one that merely CONTAINS the
/// prefix is admitted, because the rule is about what a value BEGINS with.
///
/// One function for every caller-supplied identifier the rule is documented on, so the
/// attendee's and the meeting's external ids cannot enforce it differently.
pub fn reserved_prefix_refusal(member: &str, value: &str) -> Option<BadRequestException> {
    value
        .get(..RESERVED_IDENTIFIER_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(RESERVED_IDENTIFIER_PREFIX))
        .then(|| bad_request(reserved_prefix_problem(member)))
}

/// The input member of `CreateAttendee` the external-identifier rules are documented on.
pub const EXTERNAL_USER_ID_MEMBER: &str = "ExternalUserId";

/// The input member of `CreateMeeting` the same rules are documented on.
pub const EXTERNAL_MEETING_ID_MEMBER: &str = "ExternalMeetingId";

/// The characters the model ADMITS in the two caller-supplied identifiers of this
/// service, written as the documentation writes them.
///
/// From the model: `CreateAttendeeRequest$ExternalUserId`, `Attendee$ExternalUserId` and
/// `CreateMeetingRequest$ExternalMeetingId` all document "Pattern:
/// `[-_&@+=,(){}\[\]\/«».:|'"#a-zA-Z0-9À-ÿ\s]*`" in the same paragraph as the reserved
/// prefix above
/// (`smithy_query(query="doc",shape="CreateAttendeeRequest",member="ExternalUserId")`).
/// NEITHER shape carries a Smithy `@pattern` trait (both are `string, length 2..64,
/// sensitive`), so nothing enforces the pattern before a handler and
/// [`external_identifier_pattern_refusal`] is what applies it.
pub const EXTERNAL_IDENTIFIER_PATTERN: &str = r##"[-_&@+=,(){}\[\]\/«».:|'"#a-zA-Z0-9À-ÿ\s]*"##;

/// Whether `candidate` is one of the characters [`EXTERNAL_IDENTIFIER_PATTERN`] admits.
///
/// The arms are that character class read left to right: the punctuation it lists
/// literally (its escapes `\[`, `\]` and `\/` stand for the brackets and the slash), the
/// two guillemets, the ASCII letters and digits, the `À-ÿ` Latin-1 range, and `\s`, whose
/// Unicode definition is [`char::is_whitespace`]. The class is CLOSED: a character it
/// does not list is not admitted.
fn admitted_identifier_char(candidate: char) -> bool {
    matches!(candidate,
        '-' | '_' | '&' | '@' | '+' | '=' | ',' | '(' | ')' | '{' | '}' | '[' | ']' | '/'
            | '«' | '»' | '.' | ':' | '|' | '\'' | '"' | '#'
            | 'a'..='z'
            | 'A'..='Z'
            | '0'..='9'
            | 'À'..='ÿ'
    ) || candidate.is_whitespace()
}

/// How a request carrying a character the documented pattern excludes in `member` is
/// refused.
///
/// The sentence is FIXED text for this error class apart from the INPUT MEMBER it names —
/// which tells the caller which of the identifiers it supplied was the offending one —
/// and the pattern, quoted as the documentation writes it, which tells it what is
/// admitted. No value of the request is in it: both members are `@sensitive`, so a
/// refusal never echoes one back.
pub fn pattern_problem(member: &str) -> String {
    format!(
        "Validation error for {member}, value must match the pattern \
         '{EXTERNAL_IDENTIFIER_PATTERN}'."
    )
}

/// `None` when every character of `value` is one [`EXTERNAL_IDENTIFIER_PATTERN`] admits,
/// or the refusal when any character is outside it.
///
/// The whole value is compared, so one out-of-pattern character anywhere in it — first,
/// inside or last — refuses the request.
pub fn external_identifier_pattern_refusal(
    member: &str,
    value: &str,
) -> Option<BadRequestException> {
    (!value.chars().all(admitted_identifier_char)).then(|| bad_request(pattern_problem(member)))
}

/// `None` when `value` may be stored under `member`, or the refusal for the first rule of
/// the documented paragraph it breaks.
///
/// Both sentences of that paragraph constrain the value — the character pattern and the
/// reserved prefix — and both are the same modelled refusal, so every operation that
/// takes one of these identifiers applies them through this ONE function rather than
/// picking a sentence. The pattern is read first, in the order the documentation states
/// the two rules; the reserved prefix is itself inside the pattern, so a value that
/// enters the reserved namespace with admitted characters is still reported as reserved.
pub fn external_identifier_refusal(member: &str, value: &str) -> Option<BadRequestException> {
    external_identifier_pattern_refusal(member, value)
        .or_else(|| reserved_prefix_refusal(member, value))
}

/// How a tagging call naming a `MeetingId` this service holds no meeting under is refused.
///
/// A meeting's tags live exactly as long as the meeting, so an ARN whose meeting this
/// store does not hold — one that never named a meeting here, or one that has ended —
/// addresses no resource and the refusal reports the id in it as invalid. Entirely fixed
/// text: it interpolates nothing from the request.
pub const INVALID_MEETING_ID_MESSAGE: &str = "Invalid meeting id";

/// `BadRequestException`'s payload for a tagging call whose `ResourceARN` carries a
/// `MeetingId` this store holds no meeting under.
pub fn invalid_meeting_id() -> BadRequestException {
    bad_request(INVALID_MEETING_ID_MESSAGE)
}

/// How a listing refuses a continuation token it never handed out.
///
/// A `NextToken` names a position inside ONE listing of this store, so a value the listing
/// did not issue names no position in it and the request cannot be served. Entirely fixed
/// text: it reports that the token cannot be read as a boundary, and nothing of the token
/// or of this store is interpolated into it — a `NextToken` is `@sensitive`-adjacent
/// opaque state a client is not owed an echo of, and the fact being reported is the same
/// whatever the value was.
pub const INVALID_PAGINATION_TOKEN_MESSAGE: &str = "Invalid pagination token";

/// `BadRequestException`'s payload for a continuation token this store's listing did not
/// issue. One function so every paginated listing of this service words the refusal
/// identically.
pub fn invalid_pagination_token() -> BadRequestException {
    bad_request(INVALID_PAGINATION_TOKEN_MESSAGE)
}

/// How a call that would SET the capabilities of a replica meeting's attendees is refused.
///
/// A meeting created with `PrimaryMeetingId` is a replica of that primary:
/// `CreateMeetingRequest$PrimaryMeetingId` documents "When specified, replicates the media
/// from the primary meeting to the new meeting", so what a replica's attendees may send and
/// receive follows the primary's media and is not the replica's to set. Entirely fixed
/// text: nothing of the request or of this store is interpolated into it.
pub const REPLICA_CAPABILITIES_MESSAGE: &str = "Cannot set capabilities for replica meeting attendees";

/// How this service words every `NotFoundException`: the kind of resource the request
/// named, then the id it supplied for that resource in angle brackets, then `not found`.
///
/// The message is built from the REQUEST — the id in it is the one the caller sent, never
/// a value from this store — so a client that logs or surfaces the message can see which
/// of the ids it passed was the absent one. One function so every call that meets the
/// situation words the refusal identically. WHICH calls those are is not listed here: a
/// list of handler names is a second record of a fact the code already states and goes
/// stale as soon as another call site is added, so the scope is stated once, as the
/// CONDITION that selects it, with the lookup that settles it — for a missing meeting at
/// [`ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::meeting_absent`]. An
/// `AttendeeId` absent from a meeting that EXISTS is not this refusal: see
/// [`attendee_not_in_meeting`].
fn not_found(kind: &str, id: &str) -> NotFoundException {
    NotFoundException {
        code: Some("NotFound".to_string()),
        message: Some(format!("{kind} <{id}> not found")),
        request_id: refusal_request_id(),
    }
}

/// `NotFoundException`'s payload for a well-formed id that names no stored meeting.
pub fn meeting_not_found(meeting_id: &str) -> NotFoundException {
    not_found("Meeting", meeting_id)
}

/// `NotFoundException`'s payload for a meeting that EXISTED and has since been deleted.
///
/// `DeleteMeeting` is documented as disconnecting every client and preventing new ones
/// from joining — it ENDS the meeting — so a later caller is told that outcome rather
/// than that its id is unknown: the id did name a meeting, and no retry or correction of
/// it will ever succeed. The message names no id because it reports a fact about the
/// meeting's lifecycle, not a value from the request.
pub fn meeting_ended() -> NotFoundException {
    NotFoundException {
        code: Some("NotFound".to_string()),
        message: Some("The meeting has ended".to_string()),
        request_id: refusal_request_id(),
    }
}

/// The `Code` every `ForbiddenException` of this service carries: access to the resource is
/// revoked for good, which is the fact the shape itself states.
pub const FORBIDDEN_CODE: &str = "Forbidden";

/// `ForbiddenException`'s payload wording `message`: the refusal for access that is
/// revoked for good rather than for a resource the request could not name
/// (`ForbiddenException` is documented "The client is permanently forbidden from making
/// the request").
pub fn forbidden(message: impl Into<String>) -> ForbiddenException {
    forbidden_with_code(FORBIDDEN_CODE, message)
}

/// `ForbiddenException`'s payload carrying a `Code` this service did not pick, for the same
/// reason as [`bad_request_with_code`]: a withdrawn resource's refusal is its OWNER's, and
/// only the shape and the request id are this model's.
pub fn forbidden_with_code(
    code: impl Into<String>,
    message: impl Into<String>,
) -> ForbiddenException {
    ForbiddenException {
        code: Some(code.into()),
        message: Some(message.into()),
        request_id: refusal_request_id(),
    }
}

/// `ForbiddenException`'s payload for an `AttendeeId` that names no attendee of a LIVE
/// meeting — one that was never created there, or one `DeleteAttendee` has removed.
///
/// The refusal is the modelled `ForbiddenException` (HTTP 403, "The client is permanently
/// forbidden from making the request") rather than a 404 because that is this operation
/// family's RECORDED answer for an attendee the meeting does not hold, with this wording;
/// `NotFoundException`'s broader documentation is served for the `MeetingId` half of the
/// same request (see [`not_found`]), which is what keeps the two halves distinguishable.
/// The 403 is a verdict about the attendee the request named and not about the caller: the
/// same client is served every call about an attendee that meeting does hold. A client
/// reading it stops retrying the id and re-joins instead. Which calls raise THIS payload is
/// not enumerated here either, for the reason given on [`not_found`]: it is every operation
/// that addresses one `AttendeeId` inside the meeting its path names, which is the
/// condition the one lookup those calls share is written against
/// ([`ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::addressed_attendee`]) — and
/// that same lookup answers the absent-meeting arm of the rule, so no call reaches one arm
/// without reaching the other and none of them can word one refusal its own way.
///
/// Both ids come from the REQUEST — never from this store — so a client that logs the
/// message sees the pair it asked about.
pub fn attendee_not_in_meeting(attendee_id: &str, meeting_id: &str) -> ForbiddenException {
    forbidden(format!(
        "Attendee <{attendee_id}> is not in the meeting <{meeting_id}>"
    ))
}

/// `ServiceFailureException`'s payload for a state store that could not be reached — the
/// one case a handler cannot serve from state at all.
pub fn store_unavailable() -> ServiceFailureException {
    ServiceFailureException {
        code: Some("ServiceFailure".to_string()),
        message: Some("the Chime SDK meeting store is unavailable".to_string()),
        request_id: refusal_request_id(),
    }
}

/// `LimitExceededException`'s payload for a store already holding [`MAX_MEETINGS`].
pub fn meeting_limit_reached() -> LimitExceededException {
    LimitExceededException {
        code: Some("LimitExceeded".to_string()),
        message: Some(format!(
            "this account already holds the maximum of {MAX_MEETINGS} Amazon Chime SDK meetings"
        )),
        request_id: refusal_request_id(),
    }
}

/// `LimitExceededException`'s payload for a call that would take a meeting past its
/// attendee ceiling; `ceiling` is how many attendees that meeting admits
/// ([`attendee_ceiling`]).
///
/// The sentence is FIXED text for this error class apart from the ceiling it names, which
/// is the limit the call would have exceeded and the only number a client can act on.
/// Nothing of the request is in it: the refusal is a fact about the meeting's quota, not
/// about which attendees were asked for.
pub fn attendee_limit_reached(ceiling: usize) -> LimitExceededException {
    LimitExceededException {
        code: Some("LimitExceeded".to_string()),
        message: Some(format!(
            "Exceeded maximum number of attendees ({ceiling}) in a meeting"
        )),
        request_id: refusal_request_id(),
    }
}

/// `None` when a meeting holding `held` attendees may admit `incoming` more under
/// `ceiling`, or the refusal when the call would take it past that ceiling.
///
/// The ceiling is a limit on the MEETING, so a call is judged as a whole and BEFORE
/// anything is minted: one that would carry the meeting past it adds nobody and is refused
/// with the modelled `LimitExceededException`, rather than admitting the attendees that
/// still fit. Every operation that adds attendees to a meeting — one at a time or in a
/// batch — reads this one verdict, so none of them can admit what another would refuse.
///
/// `incoming` is how many attendees the call would ADD, which for a call carrying a list of
/// items is the places its admissible items need ([`attendee_places_needed`]) — never
/// simply how many items it carries.
pub fn attendee_capacity_refusal(
    held: usize,
    incoming: usize,
    ceiling: usize,
) -> Option<LimitExceededException> {
    (held.saturating_add(incoming) > ceiling).then(|| attendee_limit_reached(ceiling))
}

/// `ResourceNotFoundException`'s payload for a tagging call whose `ResourceARN` names no
/// resource this service holds. Read by all three generic tagging operations, so the
/// three cannot word one refusal three ways. `ResourceName` carries the ARN the call
/// named, which is what that member documents ("The name of the resource that couldn't be
/// found").
pub fn tagged_resource_not_found(resource_arn: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        code: Some("NotFound".to_string()),
        message: Some(format!("resource {resource_arn} does not exist")),
        request_id: refusal_request_id(),
        resource_name: Some(resource_arn.to_string()),
    }
}

/// `ResourceNotFoundException`'s payload carrying a `Code` and a sentence this service did not
/// pick, for the reason [`bad_request_with_code`] gives: the refusal an ARN of ANOTHER family
/// member's resource earns is that member's, and only the SHAPE, the `RequestId` and the
/// `ResourceName` — which carries the ARN the call named, as that member documents — are this
/// service's.
pub fn tagged_resource_not_found_with_code(
    code: impl Into<String>,
    message: impl Into<String>,
    resource_arn: &str,
) -> ResourceNotFoundException {
    ResourceNotFoundException {
        code: Some(code.into()),
        message: Some(message.into()),
        request_id: refusal_request_id(),
        resource_name: Some(resource_arn.to_string()),
    }
}

/// How a tagging call that would leave one resource holding more than
/// [`MAX_TAGS_PER_RESOURCE`] tags is worded.
///
/// The family's one sentence for that refusal
/// (`::service_common::chime_tags::resultant_tag_set_message`), read here with THIS model's
/// tag ceiling: the generic tagging routes are served by whichever family member a request
/// reached, so the refusal a resource earns has to be the same whichever one answered it.
pub fn too_many_tags_message() -> String {
    ::service_common::chime_tags::resultant_tag_set_message(MAX_TAGS_PER_RESOURCE)
}

/// The payload a tagging call that would take a resource past [`MAX_TAGS_PER_RESOURCE`] tags
/// earns.
///
/// The modelled `BadRequestException` (HTTP 400, "The input parameters don't match the
/// service's restrictions"): the ceiling is a restriction on the `Tags` the request carries
/// measured against the pairs the resource already holds, so the pairs are the input that does
/// not match. One function so every route that writes a caller's tag pairs words that refusal
/// identically.
pub fn resultant_tag_set_too_large() -> BadRequestException {
    bad_request(too_many_tags_message())
}

/// Which operation created a meeting, and so which operation's `ClientRequestToken`
/// record names it.
///
/// `ClientRequestToken` is `@idempotencyToken` on `CreateMeetingRequest` and, separately,
/// on `CreateMeetingWithAttendeesRequest`: a token is the retry marker of the call it was
/// sent to, and the two calls do not produce the same thing — `CreateMeeting` creates a
/// meeting "with no initial attendees", `CreateMeetingWithAttendees` a meeting together
/// with the 1..20 attendees its `@required` `Attendees` list carries. So one call's record
/// cannot stand for the other's: replaying it would answer a request for attendees with a
/// meeting that holds none, creating none of them and reporting no refusal for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MeetingCreateCall {
    /// `CreateMeeting`.
    Meeting,
    /// `CreateMeetingWithAttendees`.
    MeetingWithAttendees,
}

/// One Amazon Chime SDK meeting as this service persists it: the modelled [`Meeting`] it
/// hands back, plus the request members the `Meeting` shape does not carry.
///
/// The `Meeting` record IS the stored value — not a parallel struct plus a conversion —
/// so a reader clones exactly what the writer stored and `GetMeeting` cannot drift from
/// what `CreateMeeting` returned.
///
/// `attendees` is a `BTreeMap` rather than a `HashMap` because `ListAttendees` is
/// `@paginated` and a page boundary is only meaningful over a stable order: the
/// `NextToken` a page returns names the first attendee it did NOT return, so the next
/// call resumes there.
#[derive(Debug, Clone)]
pub struct StoredMeeting {
    /// The meeting record as stored, which every reader returns with its
    /// `MediaPlacement` composed at projection time ([`Self::announced_meeting`]): the
    /// stored record carries no endpoints, because the address this emulator accepts
    /// connections at is a property of the deployment answering rather than of the meeting —
    /// and composing the set on that address ([`announced_authority`]) is what hands every
    /// reader a set of addresses it can dial.
    pub meeting: Meeting,
    /// The attendees of this meeting, keyed by `AttendeeId`.
    pub attendees: BTreeMap<String, Attendee>,
    /// `NotificationsConfiguration` as supplied: the resource targets this meeting's
    /// meeting and attendee events are delivered to ([`meeting_notifications`]). Reported by
    /// no operation — the `Meeting` shape has no member for it — so this is the one record
    /// of them, and it is read on every call that changes this meeting's lifecycle.
    pub notifications_configuration: Option<NotificationsConfiguration>,
    /// The `MediaPlacementNetworkType` the meeting was created with. Kept for the same
    /// reason: it is part of the meeting, and the `Meeting` shape has no member for it.
    pub media_placement_network_type: Option<String>,
    /// The `ClientRequestToken` that created this meeting, so deleting the meeting can
    /// drop its idempotency record too.
    pub client_request_token: String,
    /// The create operation that minted this meeting. Together with
    /// [`Self::client_request_token`] it names this meeting's idempotency record, so
    /// deleting the meeting drops that record and nothing else's.
    pub created_by: MeetingCreateCall,
    /// The transcription currently running in this meeting, as the call that started it
    /// configured it, or `None` when none is running — which is what a meeting starts out
    /// with and what stopping leaves behind.
    ///
    /// It is nested in the meeting rather than kept in a map beside the meetings so that
    /// it cannot outlive the meeting it belongs to: deleting the meeting drops it, and no
    /// second record can disagree about whether this meeting is being transcribed.
    /// Reported by no operation — neither the `Meeting` shape nor any output shape of this
    /// model carries a transcription member.
    pub transcription: Option<TranscriptionConfiguration>,
}

impl StoredMeeting {
    /// The attendee of this meeting whose `ExternalUserId` is `external_user_id`, or
    /// `None` when the meeting holds none.
    ///
    /// `CreateAttendeeRequest$ExternalUserId` is documented as "An idempotency token.
    /// Links the attendee to an identity managed by a builder application", so an external
    /// identity has at most ONE attendee in a meeting and a repeated create resolves to
    /// the attendee the first call minted instead of a second one. The scan is over this
    /// meeting's attendees alone, so one meeting's external identity never resolves
    /// through another's.
    ///
    /// Answers the FIRST attendee in `AttendeeId` order, which is a total order over a
    /// `BTreeMap`'s keys, so the answer does not depend on how the map was filled.
    pub fn attendee_with_external_user_id(&self, external_user_id: &str) -> Option<&Attendee> {
        self.attendees.values().find(|attendee| {
            attendee.external_user_id.as_deref() == Some(external_user_id)
        })
    }

    /// Whether this meeting is a REPLICA of another: one created with a `PrimaryMeetingId`,
    /// whose media is replicated from that primary.
    pub fn is_replica(&self) -> bool {
        created_as_replica(self.meeting.primary_meeting_id.as_deref())
    }

    /// The refusal a call that would set this meeting's attendees' capabilities earns, or
    /// `None` when the meeting is one whose capabilities may be set.
    ///
    /// A replica's attendees take their media from the primary ([`is_replica`]), so the
    /// capability set is not the replica's to write; every operation that writes an
    /// attendee's capability set reads this one verdict — the two update routes, and the
    /// three creation routes through [`admit_attendee`] — so neither a batch nor a create
    /// can set what a single-attendee update may not.
    ///
    /// A call that supplies NO capability set asks for no such write: it takes the
    /// meeting's documented defaults ([`default_capabilities`]), which are the meeting's
    /// own, so this verdict does not refuse it.
    ///
    /// [`is_replica`]: Self::is_replica
    pub fn capability_write_refusal(&self) -> Option<BadRequestException> {
        replica_capability_write_refusal(self.is_replica())
    }

    /// Why THIS meeting refuses the capability set a request CARRIES, or `None` when it
    /// admits it — this meeting's reading of [`requested_capability_refusal`], from the
    /// meeting as stored.
    ///
    /// Every route that writes an attendee's capability set asks this of the meeting the
    /// request names BEFORE it resolves which attendee of that meeting the request is
    /// about: the documentation refuses every request that includes a forbidden value
    /// ("all API requests that include …"), so the verdict follows from the set and the
    /// meeting alone and cannot depend on what the store holds for the identity named.
    pub fn requested_capability_refusal(
        &self,
        capabilities: &AttendeeCapabilities,
    ) -> Option<BadRequestException> {
        requested_capability_refusal(
            capabilities,
            self.is_replica(),
            self.meeting.meeting_features.as_ref(),
        )
    }
}

/// Why a meeting that is a replica when `replica` and whose features are `features` refuses
/// the capability set `capabilities` a request CARRIES, or `None` when it admits it.
///
/// The two halves of that verdict in their one order: whether the set may be written for
/// this meeting's attendees at all ([`replica_capability_write_refusal`]), and then whether
/// the meeting's features admit the value ([`capability_problem`]). Stated once so a create,
/// a single-attendee update and a batch update cannot disagree about one set, and taken from
/// the meeting rather than from the request that carries the set.
///
/// Reads neither the store nor any identity: the verdict follows from the set and the meeting
/// alone, which is what lets every route reach it before it resolves anything.
pub fn requested_capability_refusal(
    capabilities: &AttendeeCapabilities,
    replica: bool,
    features: Option<&MeetingFeaturesConfiguration>,
) -> Option<BadRequestException> {
    replica_capability_write_refusal(replica)
        .or_else(|| capability_problem(capabilities, features).map(bad_request))
}

/// Whether a meeting created with this `PrimaryMeetingId` is a REPLICA of another: the one
/// reading of that member, so a meeting the store holds ([`StoredMeeting::is_replica`]) and
/// the meeting a create is still minting are judged replicas by the same fact.
pub fn created_as_replica(primary_meeting_id: Option<&str>) -> bool {
    primary_meeting_id.is_some_and(|primary| !primary.is_empty())
}

/// The refusal a call that would set the capability set of a REPLICA meeting's attendees
/// earns, or `None` when `replica` is false.
///
/// The one place that verdict is worded. [`StoredMeeting::capability_write_refusal`] reads
/// it for a meeting the store holds; a create that is still minting its meeting reads it
/// for the meeting its own request describes.
pub fn replica_capability_write_refusal(replica: bool) -> Option<BadRequestException> {
    replica.then(|| bad_request(REPLICA_CAPABILITIES_MESSAGE))
}

/// Per-service state for com-amazonaws-chimesdkmeetings-chimemeetingssdkservice. A handler reaches it through [`service_state`].
///
/// The meetings map is NOT partitioned by region: a meeting records the `MediaRegion` it
/// was created in and its ARN the Region of the endpoint that created it,
/// but any later call reaches every meeting in the store whatever region it is signed for.
/// Partitioning the control plane by region is a separate change; nothing here claims it.
#[derive(Debug, Default)]
pub struct ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState {
    /// Every meeting that currently exists, keyed by its minted `MeetingId`.
    pub meetings: HashMap<String, StoredMeeting>,
    /// (the create operation, the `ClientRequestToken` it was given) -> the `MeetingId`
    /// that call created, so a replayed create returns the meeting its own first call
    /// created instead of minting a second one. Keyed by the operation as well as the
    /// token ([`MeetingCreateCall`]), because a retry marker is a marker for ONE
    /// operation's answer. Read and written through [`Self::replayed_meeting`] and
    /// [`Self::remember_meeting_create`]. One entry per live meeting: `DeleteMeeting`
    /// drops the meeting's entry with it, so this map is bounded by [`MAX_MEETINGS`] too.
    pub meeting_by_client_request_token: HashMap<(MeetingCreateCall, String), String>,
    /// The `MeetingId`s of meetings that EXISTED and have since been deleted, oldest
    /// first, so a reader can tell a meeting that ended from an id that never named one.
    /// Bounded by [`MAX_ENDED_MEETINGS`]: recording one past the bound drops the oldest.
    ended_meetings: VecDeque<String>,
    /// The secret this store's `ListAttendees` page tokens are authenticated under, drawn
    /// from the system's randomness when the store is created and never revealed. It is
    /// what tells a boundary this store OFFERED from one a caller assembled: a token
    /// carries its cursor under this key, and no caller can produce the authenticator for
    /// a cursor of its own ([`encode_page_token`]).
    page_token_key: PageTokenKey,
    /// Counter the minted ids and join tokens are derived from. Never an id itself.
    next_seq: u64,
}

impl ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState {
    /// The meeting `call` created with this `ClientRequestToken`, or `None` when that
    /// operation has created none with it — which is what makes the call a fresh create
    /// rather than a replay.
    ///
    /// The lookup is scoped to the operation that recorded the token: a create answers a
    /// replay only from its OWN record, never from another create operation's.
    pub fn replayed_meeting(
        &self,
        call: MeetingCreateCall,
        client_request_token: &str,
    ) -> Option<&StoredMeeting> {
        let meeting_id = self
            .meeting_by_client_request_token
            .get(&(call, client_request_token.to_string()))?;
        self.meetings.get(meeting_id)
    }

    /// Record that `call` created `meeting_id` with `client_request_token`, which is what
    /// a later call of the SAME operation carrying that token replays.
    pub fn remember_meeting_create(
        &mut self,
        call: MeetingCreateCall,
        client_request_token: &str,
        meeting_id: &str,
    ) {
        self.meeting_by_client_request_token.insert(
            (call, client_request_token.to_string()),
            meeting_id.to_string(),
        );
    }

    /// Mint a `MeetingId` no stored meeting holds.
    ///
    /// The caller must insert the record under the returned id while still holding the
    /// same state lock, or the id it returned names nothing.
    pub fn mint_meeting_id(&mut self) -> String {
        loop {
            let seq = self.next_seq();
            let candidate = guid_from(&format!(
                "chime-sdk-meetings/meeting/{seq}/{}",
                clock_nanos()
            ));
            // Neither a live meeting's id nor one recorded as ended, so the two records
            // stay disjoint and a fresh meeting is never read as an ended one.
            if !self.meetings.contains_key(&candidate) && !self.has_ended(&candidate) {
                return candidate;
            }
        }
    }

    /// Mint an `AttendeeId` no attendee of `meeting_id` holds.
    pub fn mint_attendee_id(&mut self, meeting_id: &str) -> String {
        loop {
            let seq = self.next_seq();
            let candidate = guid_from(&format!(
                "chime-sdk-meetings/attendee/{meeting_id}/{seq}/{}",
                clock_nanos()
            ));
            let taken = self
                .meetings
                .get(meeting_id)
                .is_some_and(|meeting| meeting.attendees.contains_key(&candidate));
            if !taken {
                return candidate;
            }
        }
    }

    /// Mint the `JoinToken` an attendee authenticates with.
    ///
    /// `Attendee$JoinToken` is `@sensitive` and the shape's own documentation asks that it
    /// be transferred securely, so it must not be derivable from the ids a client already
    /// knows: it is a digest of those ids together with this store's counter and the
    /// wall clock, which a caller holding only the `MeetingId` and `AttendeeId` cannot
    /// reproduce. 64 hex characters, inside `JoinTokenString`'s modelled length 2..2048.
    pub fn mint_join_token(&mut self, meeting_id: &str, attendee_id: &str) -> String {
        let seq = self.next_seq();
        let digest = Sha256::digest(
            format!(
                "chime-sdk-meetings/join-token/{meeting_id}/{attendee_id}/{seq}/{}",
                clock_nanos()
            )
            .as_bytes(),
        );
        hex::encode(digest)
    }

    /// Drop a meeting and everything recorded against it, so nothing outlives the meeting
    /// it belongs to: its attendees (nested in the record) and its idempotency entry.
    ///
    /// Answers the removed record, or `None` when no meeting had that id.
    ///
    /// The id itself is remembered as ENDED, which is what lets every later reader of it
    /// report the meeting's outcome instead of an unknown id.
    pub fn forget_meeting(&mut self, meeting_id: &str) -> Option<StoredMeeting> {
        let removed = self.drop_meeting_record(meeting_id)?;
        if !self.has_ended(meeting_id) {
            self.ended_meetings.push_back(meeting_id.to_string());
            while self.ended_meetings.len() > MAX_ENDED_MEETINGS {
                self.ended_meetings.pop_front();
            }
        }
        Some(removed)
    }

    /// Drop a meeting's record and the idempotency entry naming it, stating NOTHING about why
    /// it is gone: the record of meetings that ENDED is not written here.
    ///
    /// It is [`Self::forget_meeting`] without that record, for the one removal that is not a
    /// meeting ending on its own account — a replica removed because the primary whose media
    /// it replicates was deleted
    /// ([`Self::forget_meeting_and_replicas`]), which no call of the client's named.
    ///
    /// Answers the removed record, or `None` when no meeting had that id.
    fn drop_meeting_record(&mut self, meeting_id: &str) -> Option<StoredMeeting> {
        let removed = self.meetings.remove(meeting_id)?;
        self.meeting_by_client_request_token
            .remove(&(removed.created_by, removed.client_request_token.clone()));
        Some(removed)
    }

    /// Stop whatever transcription is running in `meeting_id`, leaving the meeting, its
    /// attendees and every other meeting exactly as they were.
    ///
    /// The configuration is DROPPED rather than kept beside a stopped flag: nothing
    /// reports a stopped transcription, and a later start supplies its own configuration.
    /// A meeting with nothing running, or an id this store holds no meeting under, is
    /// left untouched — stopping states the outcome "no transcription is running in this
    /// meeting", which already holds in both cases.
    pub fn stop_transcription(&mut self, meeting_id: &str) {
        if let Some(stored) = self.meetings.get_mut(meeting_id) {
            stored.transcription = None;
        }
    }

    /// Whether this id named a meeting this store has since deleted.
    pub fn has_ended(&self, meeting_id: &str) -> bool {
        self.ended_meetings.iter().any(|ended| ended == meeting_id)
    }

    /// The `NotFoundException` payload for a `MeetingId` this store holds no meeting for.
    ///
    /// Two situations reach it and a caller acts differently on each: a meeting that
    /// EXISTED and has ended (its media is gone, so the caller moves on to a new meeting),
    /// and an id that never named a meeting here (the caller has the wrong id). The
    /// distinction is the store's to make, so it is made once, here, for every operation
    /// that resolves a `MeetingId`.
    ///
    /// That scope is the whole census, and this doc is the only place it is stated: every
    /// call this service serves that must resolve a `MeetingId` before it can be served —
    /// whichever resource the call is about, whether it reads or writes, whether it names
    /// one attendee or a list of them, and the published media address a client dials as
    /// well — reports an absent meeting through this one sentence. The handlers are
    /// deliberately NOT listed: a list beside the code is a second record of the same fact
    /// and drifts behind it the moment a call site is added, whereas the condition stays
    /// true. The one operation that resolves a `MeetingId` and does NOT refuse is
    /// `DeleteMeeting`, which states an outcome that already holds and answers its modelled
    /// 204 instead.
    ///
    /// What keeps the census honest is a test rather than a comment: the suite
    /// `tests/all/absent_meeting_one_sentence.rs` drives every operation the condition
    /// selects and asserts the one sentence from each.
    ///
    /// The caller must have established that `self.meetings` holds no record under
    /// `meeting_id`.
    pub fn meeting_absent(&self, meeting_id: &str) -> NotFoundException {
        if self.has_ended(meeting_id) {
            meeting_ended()
        } else {
            meeting_not_found(meeting_id)
        }
    }

    /// The key this store's page tokens are authenticated under ([`encode_page_token`],
    /// [`decode_page_token`]).
    ///
    /// Handed out by value — [`PageTokenKey`] is `Copy` — so a listing can take the key
    /// off the store and go on to borrow the records it is about to report in the same
    /// call.
    pub fn page_token_key(&self) -> PageTokenKey {
        self.page_token_key
    }

    /// The next value of this store's monotonic id counter.
    fn next_seq(&mut self) -> u64 {
        self.next_seq = self.next_seq.wrapping_add(1);
        self.next_seq
    }

    /// Why a tagging call may NOT address `arn`, or `None` when it may.
    ///
    /// The family's one rule for which ARNs the shared tagging routes serve lives in
    /// [`::service_common::chime_tags::addresses_taggable_resource`]; this store answers
    /// the half of it only this service can — whether an ARN that names a resource THIS
    /// service mints (one of type [`MEETING_RESOURCE_TYPE`]) is one it still holds. The
    /// comparison is against the meeting's OWN ARN, so an ARN carrying a live meeting's id
    /// in another Region names no meeting here. An ARN of any other Chime resource type is
    /// another family member's, which this store cannot check.
    ///
    /// Which resource TYPE the ARN's resource field names
    /// ([`::service_common::arn::resource_type`]) is what decides whose resource it is, so
    /// EVERY spelling of this service's own type is this store's to resolve: the two
    /// id-separator forms (`meeting/<id>`, `meeting:<id>`) and the form that carries the
    /// type alone, which names this type with no id at all. The id is then what the store
    /// looks the meeting up under, and no id can be the id of a meeting — so one absent
    /// meeting cannot earn opposite verdicts by being spelled two ways.
    ///
    /// The two refusals differ because the caller's mistake does: an ARN of THIS service
    /// whose meeting the store does not hold carries an invalid `MeetingId`
    /// ([`TaggingRefusal::InvalidMeetingId`]), while a value that is no family resource ARN
    /// at all names nothing this service could resolve
    /// ([`TaggingRefusal::UnresolvedResource`]).
    pub fn tagging_refusal(&self, arn: &str) -> Option<TaggingRefusal> {
        // `Some(true)`/`Some(false)` when the ARN names a MEETING of this family, `None`
        // when it names another member's resource type or is no family ARN at all.
        let names_own_resource_type = ::service_common::arn::is_resource_arn_of(
            arn,
            ::service_common::chime_tags::CHIME_ARN_NAMESPACE,
        ) && ::service_common::arn::resource_type(arn) == Some(MEETING_RESOURCE_TYPE);
        let own_resource_exists = names_own_resource_type.then(|| {
            ::service_common::arn::resource_id_of_type(arn, MEETING_RESOURCE_TYPE).is_some_and(
                |id| {
                    self.meetings
                        .get(id)
                        .is_some_and(|stored| stored.meeting.meeting_arn.as_deref() == Some(arn))
                },
            )
        });
        if ::service_common::chime_tags::addresses_taggable_resource(arn, own_resource_exists) {
            return None;
        }
        if own_resource_exists == Some(false) {
            return Some(TaggingRefusal::InvalidMeetingId);
        }
        Some(TaggingRefusal::UnresolvedResource)
    }
}

/// Why a tagging call cannot address the `ResourceARN` it named, as
/// [`ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::tagging_refusal`] decides
/// it. The three tagging handlers map each variant to the error their own model declares
/// for it, so one ARN gets one verdict whichever of them read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaggingRefusal {
    /// The ARN names a meeting of this service that the store holds no meeting under.
    InvalidMeetingId,
    /// The ARN names no resource of this family at all.
    UnresolvedResource,
}

/// The meeting's effective `MeetingFeatures.Video.MaxResolution`: what the request named,
/// or the documented default (`VideoFeatures$MaxResolution`, "Defaults to `HD`").
pub fn video_max_resolution(features: Option<&MeetingFeaturesConfiguration>) -> &str {
    features
        .and_then(|config| config.video.as_ref())
        .and_then(|video| video.max_resolution.as_deref())
        .unwrap_or(DEFAULT_VIDEO_MAX_RESOLUTION)
}

/// The meeting's effective `MeetingFeatures.Content.MaxResolution`: what the request
/// named, or the documented default (`ContentFeatures$MaxResolution`, "Defaults to
/// `FHD`").
pub fn content_max_resolution(features: Option<&MeetingFeaturesConfiguration>) -> &str {
    features
        .and_then(|config| config.content.as_ref())
        .and_then(|content| content.max_resolution.as_deref())
        .unwrap_or(DEFAULT_CONTENT_MAX_RESOLUTION)
}

/// How many attendees a meeting with these features admits.
///
/// From `AttendeeFeatures`: the ceiling is the meeting's own
/// `MeetingFeatures.Attendee.MaxCount` when it names one, else "the maximum number of
/// attendees changes from the default of `250` to `25`" if the meeting asked for
/// `Video.MaxResolution: FHD` or `Content.MaxResolution: UHD`, else 250.
///
/// A STORED meeting that asked for the top value of either axis always names its own count:
/// a create that asks for one without it is refused ([`attendee_max_count_refusal`]), which
/// is the co-requirement the two `$MaxResolution` members document. The reduced default
/// below therefore states what the documentation gives such a configuration, for whatever
/// features are handed to this function, rather than standing in for a count a create was
/// allowed to omit.
pub fn attendee_ceiling(features: Option<&MeetingFeaturesConfiguration>) -> usize {
    let max_count = features
        .and_then(|config| config.attendee.as_ref())
        .and_then(|attendee| attendee.max_count);
    if let Some(max_count) = max_count {
        // `AttendeeMax` is `@range(1..250)`, so the boundary validator has already
        // refused anything outside it by the time a handler reads this.
        return usize::try_from(max_count).unwrap_or(DEFAULT_MAX_ATTENDEES);
    }
    if video_max_resolution(features) == VIDEO_RESOLUTION_FHD
        || content_max_resolution(features) == CONTENT_RESOLUTION_UHD
    {
        REDUCED_MAX_ATTENDEES
    } else {
        DEFAULT_MAX_ATTENDEES
    }
}

/// Whether a `MediaCapabilities` value asks to send or receive media at all.
fn sends_or_receives(capability: &str) -> bool {
    capability == CAPABILITY_SEND_RECEIVE
        || capability == CAPABILITY_SEND
        || capability == CAPABILITY_RECEIVE
}

/// Whether a `MediaCapabilities` value asks to RECEIVE media.
fn receives(capability: &str) -> bool {
    capability == CAPABILITY_SEND_RECEIVE || capability == CAPABILITY_RECEIVE
}

/// Why REQUEST-SUPPLIED `capabilities` cannot hold for a meeting with `features`, or
/// `None` when they can.
///
/// The three rules are the "corner cases" the model's `AttendeeCapabilities`
/// documentation lists, and each one is refused with HTTP 400 — the status both of its
/// sentences name:
///
/// 1. `Video:MaxResolution:None` — "all API requests that include `SendReceive`, `Send`,
///    or `Receive` for `AttendeeCapabilities:Video` will be rejected".
/// 2. `Content:MaxResolution:None` — the same for `AttendeeCapabilities:Content`.
/// 3. "You can't set `content` capabilities to `SendReceive` or `Receive` unless you also
///    set `video` capabilities to `SendReceive` or `Receive`."
///
/// Each of the three answers with the sentence the service serves for that error class —
/// fixed text naming the capability member and the rule, with nothing of the request
/// spliced into it, so one rule always reads the same however it was broken.
///
/// Every caller judges the set it was GIVEN before it resolves what the store already
/// holds for that identity: the documentation refuses every request that includes a
/// forbidden value ("all API requests that include …"), so the refusal follows from the
/// request and the meeting's features alone — never from whether the identity named
/// already has an attendee.
pub fn capability_problem(
    capabilities: &AttendeeCapabilities,
    features: Option<&MeetingFeaturesConfiguration>,
) -> Option<String> {
    if video_max_resolution(features) == RESOLUTION_NONE
        && sends_or_receives(&capabilities.video)
    {
        return Some(max_resolution_none_problem(
            VIDEO_CAPABILITY_MEMBER,
            VIDEO_FEATURE_MEMBER,
        ));
    }
    if content_max_resolution(features) == RESOLUTION_NONE
        && sends_or_receives(&capabilities.content)
    {
        return Some(max_resolution_none_problem(
            CONTENT_CAPABILITY_MEMBER,
            CONTENT_FEATURE_MEMBER,
        ));
    }
    if receives(&capabilities.content) && !receives(&capabilities.video) {
        return Some(content_needs_video_problem());
    }
    None
}

/// How the capability member one of the two `MaxResolution` rules is about is named in that
/// rule's refusal: the attendee's capability in lower case, then the meeting feature in the
/// `MeetingFeatures` member's own case.
const VIDEO_CAPABILITY_MEMBER: &str = "video";
const VIDEO_FEATURE_MEMBER: &str = "Video";
const CONTENT_CAPABILITY_MEMBER: &str = "content";
const CONTENT_FEATURE_MEMBER: &str = "Content";

/// How a meeting whose `MeetingFeatures` maximum resolution for one axis is `None` refuses
/// a request asking to send or receive that medium.
///
/// The sentence is FIXED text for this error class: nothing from the request is in it, not
/// the rejected capability value and not either id. Only which axis it is about varies
/// (the `Video` and `Content` forms of the same sentence), which is why both callers reach
/// it through the member names rather than composing prose of their own.
fn max_resolution_none_problem(capability_member: &str, feature_member: &str) -> String {
    format!(
        "Attendee's {capability_member} capability must be {CAPABILITY_NONE} if MeetingFeatures \
         is configured with {feature_member}:MaxResolution:{RESOLUTION_NONE}"
    )
}

/// How content reception without video reception is refused.
///
/// Fixed text as well: it names the two capability members and the two admissible values
/// generically, and interpolates nothing from the request.
fn content_needs_video_problem() -> String {
    format!(
        "Attendee's {VIDEO_CAPABILITY_MEMBER} capability must be set to either \
         {CAPABILITY_SEND_RECEIVE} or {CAPABILITY_RECEIVE} when setting \
         {CONTENT_CAPABILITY_MEMBER} capability to {CAPABILITY_SEND_RECEIVE} or \
         {CAPABILITY_RECEIVE}."
    )
}

/// The `MeetingArn` of a meeting: `arn:aws:chime:<region>:<account>:meeting/<id>`, which
/// satisfies `AmazonResourceName`'s modelled `^arn:` pattern and length 1..1011.
///
/// `region` is the Region of the ENDPOINT the call was signed for ([`request_region`]),
/// not the meeting's `MediaRegion`: the ARN names the control-plane resource, so a client
/// that builds a meeting's ARN from its own Region and account — to tag it, to write an
/// IAM resource condition, or to compare it against a stored ARN — builds the same string
/// this service hands back. `MediaRegion` is an independent request parameter, reported as
/// supplied and part of no other value this service derives.
pub fn meeting_arn(meeting_id: &str, region: &str) -> String {
    ::engine::emulator_arn(ARN_NAMESPACE, region, &format!("meeting/{meeting_id}"))
}

/// The Region the caller signed this request for, from the SigV4 credential scope;
/// [`DEFAULT_REGION`] for a request carrying no scope.
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .filter(|region| !region.is_empty())
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// The Region an unsigned request is attributed to; the emulator's default.
const DEFAULT_REGION: &str = "us-east-1";

/// One id in the `GuidString` form this service's ids take:
/// `^[a-fA-F0-9]{8}(?:-[a-fA-F0-9]{4}){3}-[a-fA-F0-9]{12}$`, with RFC 4122's version-4
/// and variant bits stamped in, so the value is also a well-formed random UUID — which is
/// what an SDK that parses a `MeetingId` or `AttendeeId` expects.
///
/// The unpredictability is this module's: the sixteen bytes are the leading half of the
/// digest of `label`, which mixes this store's counter with the wall clock
/// ([`clock_nanos`]). Only the LAYOUT — the version and variant bits and the
/// `8-4-4-4-12` grouping — comes from [`::service_common::uuid_from_random_bytes`], the
/// one statement of it this workspace keeps.
///
/// This function is the one statement of the derivation AROUND that layout — digest the
/// label, take its leading sixteen bytes, render them — and every id this crate mints goes
/// through it: the `MeetingId`s and `AttendeeId`s this store mints (`mint_meeting_id`,
/// `mint_attendee_id`) and the `id` of each notification record a meeting's targets are owed
/// (`meeting_notifications::record_id`), which differ only in the `label` they are derived
/// from.
fn guid_from(label: &str) -> String {
    let digest = Sha256::digest(label.as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    ::service_common::uuid_from_random_bytes(bytes)
}

/// Nanoseconds since the Unix epoch at THIS instant: the entropy mixed into a minted id, so
/// successive ids do not expose this store's counter.
fn clock_nanos() -> u128 {
    nanos_since_epoch(SystemTime::now())
}

/// `at` as nanoseconds since the Unix epoch, and 0 for an instant BEFORE the epoch, which no
/// id this crate mints can be derived from a negative reading of.
///
/// The one statement of that reading here: both the clock this store mints its ids over
/// ([`clock_nanos`]) and the instant a notification record's id is minted over
/// (`meeting_notifications::record_id`) read it through this function.
fn nanos_since_epoch(at: SystemTime) -> u128 {
    at.duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos())
}

/// The page size `ListAttendees` serves for a request whose `MaxResults` is `max_results`.
///
/// An absent `MaxResults` asks for as many attendees as the modelled range allows, not an
/// empty page. A caller-supplied bound is already inside `@range(1..100)` by the time a
/// handler runs; clamping again costs nothing and keeps this total.
pub fn page_size(max_results: Option<i32>) -> usize {
    let bound = max_results
        .unwrap_or(MAX_LIST_PAGE_SIZE)
        .clamp(1, MAX_LIST_PAGE_SIZE);
    usize::try_from(bound).unwrap_or(1)
}

/// The byte separating the two parts of the cursor inside a page token, and which neither
/// part contains: the sequence ahead of it is hexadecimal ([`scope_digest`]) and the
/// position behind it a `GuidString`.
const CURSOR_SEPARATOR: char = '\u{1f}';

/// The text naming ONE listing of this service: the collection walked, and the parent it
/// is walked under.
///
/// A page boundary is a position in ONE sequence, so the sequence is part of what a token
/// carries: this service's only paginated read walks the attendees of one meeting
/// (`GET /meetings/{MeetingId}/attendees`), and a position in one meeting's attendee order
/// names nothing in another's. The scope travels inside a token as the fixed-width
/// [`scope_digest`] of this text rather than verbatim, so what an issued token costs on the
/// wire is a property of this service and not of the request that asked for it.
pub fn attendee_listing_scope(meeting_id: &str) -> String {
    format!("ListAttendees/meetings/{meeting_id}/attendees")
}

/// The opaque `NextToken` that resumes the listing of `scope` AT `next_id`, authenticated
/// under the issuing store's `key`.
///
/// Opaque to the caller because the model gives `NextToken` no structure: a client passes
/// back what it was handed and cannot construct one. The cursor travels under
/// [`PageTokenKey`]'s authenticator — the one way this emulator's services tell a token
/// they ISSUED from one a caller built — so the only boundaries this service reads are the
/// ones it offered, for the listing it offered them for. It is rendered hexadecimal, this
/// service's spelling for every opaque value it hands out, which also travels unchanged in
/// the `next-token` query string the operation binds the member to; 2 characters per byte
/// keeps the result far inside the modelled length 0..4096. The digits are the LOWER-CASE
/// ones, which is the whole of this spelling: a token is read back only in the rendering
/// it was handed out in ([`decode_page_token`]).
pub fn encode_page_token(key: &PageTokenKey, scope: &str, next_id: &str) -> String {
    hex::encode(key.mint(&format!(
        "{}{CURSOR_SEPARATOR}{next_id}",
        scope_digest(scope)
    )))
}

/// The position `token` resumes the listing of `scope` at, or `None` for any value that
/// listing did not issue.
///
/// Four ways a value names no boundary here, which is every way one can fail to be a
/// token of this listing: it is not hexadecimal at all; it is hexadecimal in a SPELLING
/// this listing never hands out; it is not a token this store minted
/// ([`PageTokenKey::cursor_of`] answers `None` — too short, tampered with, or minted
/// under another store's key, which is what a caller assembling its own value cannot get
/// past); or it was minted for ANOTHER listing, whose position means nothing here. The
/// caller refuses such a token rather than seeking its own listing to a position the
/// caller chose.
///
/// The spelling is part of what makes a value one this listing issued, because a token is
/// OPAQUE: the caller hands back the string it was given, so the only strings that name a
/// boundary are the ones [`encode_page_token`] writes. Decoding hexadecimal reads the
/// upper-case digits `A-F` as well as the lower-case ones the encoder emits, so the same
/// bytes have renderings the encoder cannot produce; comparing `token` against the
/// rendering of the bytes it decoded to admits exactly the one spelling this listing
/// offered and leaves every other rendering of them a value it did not issue.
pub fn decode_page_token(key: &PageTokenKey, scope: &str, token: &str) -> Option<String> {
    let bytes = hex::decode(token).ok()?;
    if hex::encode(&bytes) != token {
        return None;
    }
    let cursor = key.cursor_of(&bytes)?;
    let (minted_for, position) = cursor.split_once(CURSOR_SEPARATOR)?;
    (minted_for == scope_digest(scope)).then(|| position.to_string())
}

/// One page of an ordered `(key, record)` sequence, plus the `NextToken` that continues
/// it — `None` when the page reached the end.
///
/// The token names the KEY OF THE FIRST RECORD NOT RETURNED, and a resumed call starts at
/// the first key at or after it. Resuming is therefore well defined even when the record
/// the token names was deleted between the two calls: the scan simply continues at the
/// next key. Together with the stable key order of a `BTreeMap`, that is what makes a
/// paging client see each attendee exactly once.
///
/// The token handed back is minted for `scope` under `key` ([`encode_page_token`]) — the
/// same pair the caller read the incoming token with — so a listing can only be continued
/// by the listing that offered the boundary.
pub fn page<'a, T: Clone + 'a>(
    ordered: impl IntoIterator<Item = (&'a String, &'a T)>,
    resume_at: Option<&str>,
    page_size: usize,
    key: &PageTokenKey,
    scope: &str,
) -> (Vec<T>, Option<String>) {
    let mut records = Vec::new();
    for (record_key, record) in ordered {
        if resume_at.is_some_and(|from| record_key.as_str() < from) {
            continue;
        }
        if records.len() == page_size {
            return (records, Some(encode_page_token(key, scope, record_key)));
        }
        records.push(record.clone());
    }
    (records, None)
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState>)
}

/// The SHARED Chime TAG directory in the shared engine: call it with a handler's
/// `&*self.engine`.
///
/// A resource's tags are keyed by ARN and live in ONE directory
/// ([`::service_common::chime_tags::ChimeTagDirectory`]) rather than on the
/// [`StoredMeeting`]s of this state struct, because the family's generic tagging routes
/// are served by one member for every member's resource: a copy inside
/// [`ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState`] would be invisible to the
/// sibling serving a tagging call, which would then report "no tags" for a meeting that
/// has them.
///
/// LOCK ORDER: a caller that needs both takes [`service_state`] first and this directory
/// second — the order [`lock_store_and_tag_directory`] states once for every such caller —
/// and holds the first across what it does with the second, so a fact spanning the two
/// stores is published and read as one and the order cannot invert.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn chime_tags<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<::service_common::chime_tags::ChimeTagDirectory>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<::service_common::chime_tags::ChimeTagDirectory>)
}
