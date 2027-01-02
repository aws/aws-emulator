// SPDX-License-Identifier: CC0-1.0

//! The meeting record a create MINTS and PERSISTS, and the tags that create was given —
//! written here once for the two operations that create a meeting.
//!
//! `CreateMeeting` and `CreateMeetingWithAttendees` mint the same resource: a `MeetingId`
//! no meeting holds, a `MeetingArn` DERIVED from it and the Region of the endpoint the
//! call was signed for, the caller's own members stored as supplied, the idempotency
//! record that makes a replay of that operation answer with this meeting, and — in the
//! family's shared ARN-keyed directory — that ARN as a LIVE meeting beside the create-time
//! tags written under it. The two differ only in
//! which operation's idempotency record is written and in what the call goes on to do with
//! the meeting, so the record itself is built in one place: a second copy of the `Meeting`
//! literal would let one create carry a member the other drops, and a second copy of the
//! tag write would let one create lose the tags it was given.
//!
//! WHETHER a meeting may be minted at all is stated here for the same reason
//! ([`meeting_capacity_refusal`]): the store's ceiling is one verdict both creates read, so
//! neither can admit a meeting the other would refuse.
//!
//! # Before anything is resolved: the REQUEST
//!
//! What a create reads about its own REQUEST — before anything is resolved, minted or
//! stored — is stated here as one sequence too ([`meeting_create_refusal`]): which facts a
//! create reads about the members it was sent, and in which ORDER — the `Tags` it carries
//! included, since those pairs are a tag WRITE into the family's shared directory and are held
//! to the same reserved-key rule as the pairs the tagging routes carry
//! ([`system_tag_mutation_refusal`]). Each individual rule is
//! already stated in exactly one place; composing them per handler is what let one create
//! gain a rule, lose one or swap two of them while the other's comment went on promising
//! that both read the same three — the same drift the per-item attendee rule
//! ([`super::attendee_admission`]) records having already happened in this crate. The
//! handlers keep only what genuinely differs between them: which operation's error enum the
//! one returned payload is lifted into.

use super::*;

/// `None` when a create may proceed as far as its REQUEST can say, or the modelled
/// `BadRequestException` for the first documented rule its members break.
///
/// The four facts a create reads about its request, in this order:
///
/// 1. the documented rules on `ExternalMeetingId` — its character pattern and the reserved
///    prefix ([`external_identifier_refusal`]);
/// 2. the closed list of Regions a meeting is available in, documented on `MediaRegion`
///    ([`media_region_refusal`]);
/// 3. the co-requirement documented on the TOP value of each maximum-resolution axis of
///    `MeetingFeatures` — asking for one is legal only beside the request's own
///    `Attendee.MaxCount` ([`attendee_max_count_refusal`]);
/// 4. the tag-key namespace the platform reserves for its OWN tags, closed to the `Tags` a
///    create carries exactly as it is closed to the pairs `TagResource` carries
///    ([`create_time_tag_refusal`]) — the create-time pairs are written into the very
///    directory those routes read, so a key refused at one of them cannot be admitted here.
///
/// The order follows the order the two creates declare the members in their input: the
/// external identifier, then the Region, then the features, then the tags. A request breaking
/// more than one is answered about the first of them, so one request gets one answer whichever
/// create it was sent through.
///
/// Reads nothing of this store and writes nothing: every one of the four is a fact about
/// the REQUEST alone, so a create applies this before anything is resolved, minted or
/// stored — a refused create leaves both stores exactly as they were. All four carry the
/// same modelled exception, so the one payload is all a handler needs: it lifts it into its
/// own operation's `BadRequestException` variant.
pub fn meeting_create_refusal(
    external_meeting_id: &str,
    media_region: &str,
    meeting_features: Option<&MeetingFeaturesConfiguration>,
    tags: Option<&[Tag]>,
) -> Option<BadRequestException> {
    external_identifier_refusal(EXTERNAL_MEETING_ID_MEMBER, external_meeting_id)
        .or_else(|| media_region_refusal(MEDIA_REGION_MEMBER, media_region))
        .or_else(|| attendee_max_count_refusal(meeting_features))
        .or_else(|| create_time_tag_refusal(tags))
}

/// `None` when this store may admit another meeting, or the refusal when it already holds
/// as many as it ever holds at once ([`MAX_MEETINGS`]).
///
/// The ceiling is a limit on the STORE, so a create is judged BEFORE anything is minted:
/// one that would take the store past it mints nothing, stores nothing and is refused with
/// the modelled `LimitExceededException` ([`meeting_limit_reached`]), leaving the store
/// exactly as it was. Every operation that mints a meeting reads this one verdict, so none
/// of them can admit a meeting another would refuse — which collection is counted and how
/// its size is compared with the ceiling are stated here and nowhere else.
pub fn meeting_capacity_refusal(
    store: &ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState,
) -> Option<LimitExceededException> {
    (store.meetings.len() >= MAX_MEETINGS).then(meeting_limit_reached)
}

/// What a create operation supplies for the meeting it mints: every caller-owned member of
/// the stored record, and the create-time tags.
///
/// The server-owned members are NOT here — the id, the ARN and the `MediaPlacement` are
/// this service's to derive, never the request's to carry.
#[derive(Debug)]
pub struct MeetingCreate {
    /// Which operation is creating the meeting, which is whose `ClientRequestToken`
    /// record names it ([`MeetingCreateCall`]).
    pub call: MeetingCreateCall,
    /// The `ClientRequestToken` this create was sent with.
    pub client_request_token: String,
    /// `ExternalMeetingId`, already judged against its documented rules by the caller.
    pub external_meeting_id: String,
    /// `MediaRegion`: the Region the meeting's media is placed in, already judged against
    /// the documented list of available Regions by the caller
    /// ([`media_region_refusal`]).
    pub media_region: String,
    /// `MeetingHostId`.
    pub meeting_host_id: Option<String>,
    /// `MeetingFeatures` as supplied. NOT filled in with the resolution defaults the model
    /// documents — those are what an ABSENT member MEANS (see [`video_max_resolution`]),
    /// and echoing a configuration the caller never sent would claim the meeting carries
    /// one. By the same reading, a structure that names none of its settings is no
    /// configuration, and the record stores none ([`configured_meeting_features`]).
    pub meeting_features: Option<MeetingFeaturesConfiguration>,
    /// `PrimaryMeetingId`, when this meeting replicates another's media.
    pub primary_meeting_id: Option<String>,
    /// `TenantIds` as supplied; a create that named none stores no list, and the projection
    /// reports the member as the empty list ([`announced_tenant_ids`]).
    pub tenant_ids: Option<Vec<String>>,
    /// `NotificationsConfiguration`: the resource targets this meeting's meeting and
    /// attendee events are delivered to.
    pub notifications_configuration: Option<NotificationsConfiguration>,
    /// `MediaPlacementNetworkType` as supplied.
    pub media_placement_network_type: Option<String>,
    /// `Tags`: the tags the meeting is created WITH, written under the meeting's own ARN.
    pub tags: Option<Vec<Tag>>,
}

/// Mint the meeting `request` asks for, store it, record its idempotency marker, publish its
/// ARN as a live meeting of this service's resource type and write the tags it was created
/// with. Answers the minted `MeetingId`.
///
/// `endpoint_region` is the Region of the ENDPOINT the call was signed for — what the
/// meeting's ARN names, as against the request's own `MediaRegion`, which scopes its media
/// endpoints.
///
/// `store` and `tags` are the two stores a create publishes to, both already locked by the
/// caller and in the one order this crate declares
/// ([`lock_store_and_tag_directory`]): the meeting and the tags it was created with are
/// published as ONE fact, so nothing observes the stored meeting as a resource carrying
/// none of them. The caller must have established that the create may proceed — the
/// identifier rules, the replay and the store's meeting ceiling
/// ([`meeting_capacity_refusal`]) are the whole call's to judge before anything is minted.
pub fn create_meeting(
    store: &mut ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState,
    tags: &mut ::service_common::chime_tags::ChimeTagDirectory,
    endpoint_region: &str,
    request: MeetingCreate,
) -> String {
    let meeting_id = store.mint_meeting_id();
    // Bound once and used both for the record and for the tag directory's key, so a
    // create-time tag can never be written under a different ARN than the one the meeting
    // carries — nor be dropped for want of one.
    let arn = meeting_arn(&meeting_id, endpoint_region);
    let meeting = Meeting {
        // Server-owned: the ARN is DERIVED from the minted id, never taken from the
        // request. `MediaPlacement` is NOT stored: every one of its members is an address
        // this process ACCEPTS A CONNECTION at, which is a property of the deployment
        // answering rather than of the meeting — so the set is composed at projection time
        // (`StoredMeeting::announced_meeting`) on that address (`announced_authority`), so
        // that every reader is told an address it can actually dial.
        media_placement: None,
        meeting_arn: Some(arn.clone()),
        meeting_id: Some(meeting_id.clone()),
        // Caller-owned: stored as supplied, so a reader reports what was asked for.
        meeting_host_id: request.meeting_host_id,
        external_meeting_id: Some(request.external_meeting_id),
        media_region: Some(request.media_region),
        // The settings the request NAMED: a feature structure carrying none of its own
        // settings states nothing about the meeting, so it is stored as no configuration
        // rather than as a present, empty one ([`configured_meeting_features`]).
        meeting_features: configured_meeting_features(request.meeting_features),
        primary_meeting_id: request.primary_meeting_id,
        // `TenantIds` is stored exactly as supplied; a create that named none stores no
        // list, which every reader projects as the empty list
        // ([`announced_tenant_ids`]).
        tenant_ids: request.tenant_ids,
    };

    store.remember_meeting_create(request.call, &request.client_request_token, &meeting_id);
    store.meetings.insert(
        meeting_id.clone(),
        StoredMeeting {
            meeting,
            attendees: BTreeMap::new(),
            notifications_configuration: request.notifications_configuration,
            media_placement_network_type: request.media_placement_network_type,
            client_request_token: request.client_request_token,
            created_by: request.call,
            // A meeting is created with no transcription running; starting one is a call
            // of its own.
            transcription: None,
        },
    );

    // The meeting's ARN is PUBLISHED as one this service now holds, which is what a SIBLING
    // reads: the family's five members bind the same three tagging routes, a request naming
    // no family endpoint host is served by whichever one owns that shared space, and that
    // member cannot read this store — so without the publication it would take this live
    // meeting's ARN for one of the resource type this service publishes as it is MOUNTED
    // ([`publish_owned_resource_kinds`]) and holds nothing under, and refuse a tagging call
    // for a meeting that exists. The two publications together are what make one ARN earn one
    // verdict whichever member serves the call.
    tags.publish_live_resource(&arn, absent_meeting_refusal);

    // The pairs go to the family's shared directory, which is the one place any tagging
    // call reads them from. `Tag$Value` may be empty but a tag always has both members, so
    // the pairs are stored exactly as supplied — the keys having already been held to the
    // reserved-namespace rule every write of a caller's pairs is held to
    // ([`meeting_create_refusal`]), which the caller applied before anything was minted.
    let pairs: Vec<(String, String)> = request
        .tags
        .unwrap_or_default()
        .into_iter()
        .map(|tag| (tag.key, tag.value))
        .collect();
    if !pairs.is_empty() {
        tags.tag(&arn, pairs);
    }

    meeting_id
}
