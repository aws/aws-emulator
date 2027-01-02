// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-mediatailor-mediatailor service.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::ops::types::*;

/// WHERE a channel's outputs are announced for playback — the one statement of the hosts
/// and paths the playback URLs of every channel this service mints carry.
mod channel_playback;
pub use channel_playback::*;

/// WHERE a playback configuration's ad-insertion planes are announced — the one
/// statement of the playback, session and manifest endpoint prefixes every
/// projection of a configuration carries.
mod configuration_endpoints;
pub use configuration_endpoints::*;

/// WHAT a playback configuration holds for each configuration container — the
/// one statement of the service-side value a write that named none leaves.
mod playback_configuration_defaults;
pub use playback_configuration_defaults::*;

/// The alerts this service holds AGAINST a resource — the one store every read
/// of a resource's alerts reports.
mod alerts;
pub use alerts::*;

/// The functions this service holds, and the one statement of which
/// `FunctionType` is defined by which configuration.
mod functions;
pub use functions::*;

/// The source locations this service holds — the containers its sources are
/// fetched through — and the one rendering every read of one reports.
mod source_locations;
pub use source_locations::*;

/// The sources a source location CONTAINS — its VOD sources and its live sources
/// — and the one rendering every read of one reports.
mod sources;
pub use sources::*;

/// The continuation token every paginated read of this service issues.
mod page_token;
pub use page_token::*;

/// What a read of a resource's alerts reports, driven through the router with
/// this service mounted on it.
#[cfg(test)]
#[path = "state/alerts_read_over_the_wire.rs"]
mod alerts_read_over_the_wire;

/// What the function writes store and the function reads report, driven through
/// the router with this service mounted on it.
#[cfg(test)]
#[path = "state/functions_over_the_wire.rs"]
mod functions_over_the_wire;

/// What the source-location writes store and the source-location reads report,
/// driven through the router with this service mounted on it.
#[cfg(test)]
#[path = "state/source_locations_over_the_wire.rs"]
mod source_locations_over_the_wire;

/// What the channel listing reports, and what it refuses, driven through the
/// router with this service mounted on it.
#[cfg(test)]
#[path = "state/channel_listing_over_the_wire.rs"]
mod channel_listing_over_the_wire;

/// What a source create stores and what it refuses, driven through the router
/// with this service mounted on it.
#[cfg(test)]
#[path = "state/source_create_over_the_wire.rs"]
mod source_create_over_the_wire;

/// What a read of the VOD sources one source location contains reports, and what
/// it refuses, driven through the router with this service mounted on it.
#[cfg(test)]
#[path = "state/vod_source_listing_over_the_wire.rs"]
mod vod_source_listing_over_the_wire;

/// What a read of the live sources one source location contains reports, and
/// what it refuses, driven through the router with this service mounted on it.
#[cfg(test)]
#[path = "state/live_source_listing_over_the_wire.rs"]
mod live_source_listing_over_the_wire;

/// How a request that addresses a playback configuration the account does not
/// hold is refused, driven through the router with this service mounted on it.
#[cfg(test)]
#[path = "state/playback_configuration_miss_over_the_wire.rs"]
mod playback_configuration_miss_over_the_wire;

/// The number of playback configurations this emulator will hold at once.
///
/// A real account's playback configurations are limited per Region through
/// Service Quotas. This emulator does not reproduce that figure, so the number
/// here is CHOSEN: its purpose is that the store cannot grow without bound on
/// request-chosen names, and that the ceiling is reached through the service's
/// modelled client error rather than by exhausting memory. Capacity is released
/// by `DeletePlaybackConfiguration`, as on the real service, and replacing an
/// existing configuration never consumes more.
pub const MAX_PLAYBACK_CONFIGURATIONS: usize = 500;

/// The number of channels this emulator will hold at once.
///
/// As with [`MAX_PLAYBACK_CONFIGURATIONS`] this figure is CHOSEN, not AWS's:
/// its purpose is that the store cannot grow without bound on request-chosen
/// channel names, and that the ceiling is reached through the service's
/// modelled client error rather than by exhausting memory. `DeleteChannel`
/// releases capacity.
pub const MAX_CHANNELS: usize = 500;

/// The number of outputs one channel carries, and the number of audiences.
///
/// `RequestOutputs` and `Audiences` are caller-sized lists and the model
/// declares no `length` constraint on either, so both figures are CHOSEN: their
/// purpose is that one stored channel cannot grow without bound. They are far
/// above any real channel's output or audience set.
pub const MAX_OUTPUTS_PER_CHANNEL: usize = 20;
/// See [`MAX_OUTPUTS_PER_CHANNEL`].
pub const MAX_AUDIENCES_PER_CHANNEL: usize = 100;

/// `TimeShiftConfiguration$MaxTimeDelaySeconds`' documented bounds: "The
/// minimum allowed maximum time delay is 0 seconds, and the maximum allowed
/// maximum time delay is 21600 seconds (6 hours)."
pub const MIN_TIME_SHIFT_DELAY_SECONDS: i32 = 0;
/// See [`MIN_TIME_SHIFT_DELAY_SECONDS`].
pub const MAX_TIME_SHIFT_DELAY_SECONDS: i32 = 21_600;

/// `Tier`'s value for a channel whose request names no tier: BASIC is the
/// channel tier MediaTailor assigns unless STANDARD is asked for.
pub const DEFAULT_CHANNEL_TIER: &str = "BASIC";

/// The two states `ChannelState` models, named so the operations that move a
/// channel between them spell neither value twice: a channel is either playing
/// or it is not, with no transient value in between — the enum's whole value
/// set, as the generated `CHANNEL_STATE_VALUES` in `crate::ops::types`
/// enumerates it — so the state a start or a stop leaves the channel in is
/// reached by the call that asked for it.
pub const RUNNING_CHANNEL_STATE: &str = "RUNNING";
/// See [`RUNNING_CHANNEL_STATE`].
pub const STOPPED_CHANNEL_STATE: &str = "STOPPED";

/// The state a channel is in once it has been created: a new channel is not
/// playing until `StartChannel` starts it, so this is the one a channel that
/// has never been started is in.
pub const INITIAL_CHANNEL_STATE: &str = STOPPED_CHANNEL_STATE;

/// The form of SCTE-35 ad markup an HLS channel output advertises when the
/// request that created it named none.
///
/// `HlsPlaylistSettings$AdMarkupType` "[d]etermines the type of SCTE 35 tags to
/// use in ad markup", and its own documentation ties each value to a tag form:
/// `DATERANGE` uses `DATERANGE` tags "(for live or VOD content)" while
/// `SCTE35_ENHANCED` uses `EXT-X-CUE-OUT`/`EXT-X-CUE-IN` tags "(for VOD content
/// only)". An HLS manifest carries one of those forms whether or not the caller
/// chose it, so a channel output always advertises a markup type, and the one it
/// advertises when no type was chosen is the form that serves either content
/// kind. The model declares no `@default` for the member, so the value lives
/// here: should a later revision declare one, that default replaces this
/// constant.
pub const DEFAULT_AD_MARKUP_TYPE: &str = "DATERANGE";

/// The HLS playlist settings one channel output is STORED with, given the
/// settings its request carried.
///
/// An output that asked for no HLS playlist has none — a DASH-only output is
/// reported without the member — but one that did advertises an ad-markup type
/// even when the request named no member, so the stored settings carry
/// [`DEFAULT_AD_MARKUP_TYPE`] in that case and every read of the channel reports
/// it. A request that names the member is stored as it sent it: the model
/// constrains the list's values, not their order or their number, so the types
/// an output advertises are the caller's whenever the caller chose them.
pub fn stored_hls_playlist_settings(
    requested: Option<&HlsPlaylistSettings>,
) -> Option<HlsPlaylistSettings> {
    requested.map(|settings| HlsPlaylistSettings {
        ad_markup_type: Some(
            settings
                .ad_markup_type
                .clone()
                .unwrap_or_else(|| vec![DEFAULT_AD_MARKUP_TYPE.to_string()]),
        ),
        ..settings.clone()
    })
}

/// The number of ad-markup types one HLS playlist names.
///
/// `AdMarkupType` is a caller-sized list and the model declares no `length`
/// constraint on it, so this figure is CHOSEN, as the other list ceilings in
/// this module are: its purpose is that one stored channel output cannot grow
/// without bound. It is far above the member's whole modelled value set (the
/// generated `AD_MARKUP_TYPE_VALUES` in `crate::ops::types`), so a request that
/// names every type it can name never reaches it.
pub const MAX_AD_MARKUP_TYPES_PER_PLAYLIST: usize = 20;

/// The number of tags one resource holds: AWS's documented tagging limit of 50
/// tags per resource. `PutPlaybackConfiguration` and `TagResource` refuse a
/// request that would leave a resource above it.
pub const MAX_TAGS_PER_RESOURCE: usize = 50;

/// The length of a tag key: AWS's documented tagging limit of 128 characters.
pub const MAX_TAG_KEY_LENGTH: usize = 128;

/// The length of a tag value: AWS's documented tagging limit of 256 characters.
pub const MAX_TAG_VALUE_LENGTH: usize = 256;

/// The number of dynamic variables one configuration carries aliases for, and
/// the number of aliases under one variable.
///
/// `ConfigurationAliasesRequest` is a caller-sized map of caller-sized maps and
/// the model declares no `length` constraint on either, so both figures are
/// CHOSEN: their purpose is that one stored configuration cannot grow without
/// bound. They are far above any real configuration's alias set.
pub const MAX_CONFIGURATION_ALIAS_VARIABLES: usize = 50;
/// See [`MAX_CONFIGURATION_ALIAS_VARIABLES`].
pub const MAX_ALIASES_PER_VARIABLE: usize = 100;

/// `AdDecisionServerUrl`'s documented maximum: "The maximum length is 25,000
/// characters."
pub const MAX_AD_DECISION_SERVER_URL_LENGTH: usize = 25_000;

/// `VideoContentSourceUrl`'s documented maximum: "The maximum length is 512
/// characters."
pub const MAX_VIDEO_CONTENT_SOURCE_URL_LENGTH: usize = 512;

/// The number of event types one log-configuration list names.
///
/// `EnabledLoggingStrategies`, the interaction-log event-type lists and a
/// channel's `LogTypes` are caller-sized and the model declares no `length`
/// constraint on any of them,
/// so this figure is CHOSEN: its purpose is that one stored log configuration
/// cannot grow without bound however many times logs are configured. It is far
/// above every one of those lists' modelled value sets, so a request that names
/// each event type it has to name never reaches it.
pub const MAX_LOG_EVENT_TYPES_PER_LIST: usize = 100;

/// The largest page a paginated read of this service serves, and the page size
/// it applies when the request names none: `MaxResults`' modelled `range 1..100`
/// on each of them, whose maximum is also the documented default ("The default
/// value is 100."). Each handler clamps to it itself rather than relying on
/// boundary validation.
pub const MAX_PAGE_SIZE: usize = 100;

/// Per-service state for com-amazonaws-mediatailor-mediatailor. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsMediatailorMediatailorState {
    /// Every playback configuration this emulator holds, keyed by its `Name` —
    /// the identifier `PUT /playbackConfiguration` creates it under and every
    /// other playback-configuration route addresses it by. A `BTreeMap` so
    /// `ListPlaybackConfigurations` walks the configurations in one stable order
    /// and a continuation token can name the page boundary.
    pub playback_configurations: BTreeMap<String, PlaybackConfigurationRecord>,
    /// Every channel this emulator holds, keyed by its `ChannelName` — the
    /// identifier `POST /channel/{ChannelName}` creates it under and every other
    /// channel route addresses it by. A `BTreeMap` so `ListChannels` walks the
    /// channels in one stable order and a continuation token can name the page
    /// boundary.
    pub channels: BTreeMap<String, ChannelRecord>,
    /// Every program this emulator holds, keyed by the `ChannelName` of the
    /// channel it is scheduled on and then by its own `ProgramName` — the two
    /// identifiers `POST /channel/{ChannelName}/program/{ProgramName}` mints it
    /// under and every other program route addresses it by.
    ///
    /// A program belongs to ONE channel, so the outer key is that channel and
    /// `DeleteChannel` drops the whole entry with the channel: a program cannot
    /// outlive the schedule it is on. The inner `BTreeMap` walks one channel's
    /// programs in one stable order, which is what lets the schedule read break
    /// a tie between two programs scheduled for the same instant and name a page
    /// boundary.
    ///
    /// This is the SINGLE source of truth for a channel's schedule:
    /// `GetChannelSchedule` reports it, and the program writes own it. No
    /// request grows it yet — the program writes are still scaffolds — and the
    /// write that fills it bounds how many programs one channel holds, the way
    /// [`MAX_CHANNELS`] bounds the channel store.
    pub programs: BTreeMap<String, BTreeMap<String, ProgramRecord>>,
    /// The tags of every taggable resource, keyed by resource ARN. This is the
    /// SINGLE source of truth for tags: `TagResource`/`UntagResource`/
    /// `ListTagsForResource` read and write it, `PutPlaybackConfiguration` seeds
    /// it from the request's `Tags`, and the playback-configuration reads render
    /// their `Tags` member from it — so a tag written through either surface is
    /// visible through both.
    ///
    /// Every key is a stored resource's OWN ARN — the tagging operations refuse
    /// any other ARN (see [`Self::resource_exists`]), a replacement
    /// that re-mints the ARN moves the entry, and a delete removes it — so this
    /// map holds at most one entry per stored resource.
    pub tags_by_arn: BTreeMap<String, BTreeMap<String, String>>,
    /// The alerts held against every resource that carries one, keyed by that
    /// resource's ARN and then by the alert's own `AlertCode`. This is the
    /// SINGLE source of truth for alerts: `ListAlerts` reports it, and a
    /// resource's entry is released with the resource by the delete that
    /// removes it, so the store holds at most one entry per stored resource.
    /// See [`AlertRecord`] for what raises an alert and what does not.
    pub alerts: BTreeMap<String, BTreeMap<String, AlertRecord>>,
    /// Every function this emulator holds, keyed by its `FunctionId` — the
    /// identifier `PUT /function/{FunctionId}` stores it under and every other
    /// function route addresses it by. A `BTreeMap` so `ListFunctions` walks
    /// the functions in one stable order and a continuation token can name the
    /// page boundary.
    pub functions: BTreeMap<String, FunctionRecord>,
    /// Every source location this emulator holds, keyed by its
    /// `SourceLocationName` — the identifier
    /// `POST /sourceLocation/{SourceLocationName}` creates it under and every
    /// other source-location route addresses it by. A `BTreeMap` so
    /// `ListSourceLocations` walks the source locations in one stable order and
    /// a continuation token can name the page boundary.
    pub source_locations: BTreeMap<String, SourceLocationRecord>,
    /// Every VOD source this emulator holds, keyed by the `SourceLocationName`
    /// of the source location that contains it and then by its own
    /// `VodSourceName` — the two identifiers
    /// `POST /sourceLocation/{SourceLocationName}/vodSource/{VodSourceName}`
    /// mints it under and every other VOD-source route addresses it by.
    ///
    /// A source belongs to ONE source location, so the outer key is that
    /// container and nothing under it outlives it: the source location cannot be
    /// deleted while it holds a source (see
    /// [`Self::source_location_delete_violation`]). The inner `BTreeMap` walks
    /// one container's sources in one stable order, which is what lets a read
    /// name a page boundary.
    pub vod_sources: BTreeMap<String, BTreeMap<String, SourceRecord>>,
    /// Every live source this emulator holds, keyed the same way and for the
    /// same reasons as [`Self::vod_sources`].
    pub live_sources: BTreeMap<String, BTreeMap<String, SourceRecord>>,
}

impl ComAmazonawsMediatailorMediatailorState {
    /// The tags of `arn` as the wire shape renders them: the empty map when the
    /// resource carries none.
    ///
    /// A read of a resource answers what that resource's tags ARE, and for an
    /// untagged resource the answer is "none" — an empty map, not an absent
    /// member — so the caller dereferences a map either way.
    pub fn tags_of(&self, arn: &str) -> HashMap<String, String> {
        self.tags_by_arn
            .get(arn)
            .map(|tags| {
                tags.iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether a configuration named `name` can be stored: either it is already
    /// stored (a replacement, which consumes no further capacity) or the store
    /// is below [`MAX_PLAYBACK_CONFIGURATIONS`].
    pub fn can_hold_configuration(&self, name: &str) -> bool {
        self.playback_configurations.contains_key(name)
            || self.playback_configurations.len() < MAX_PLAYBACK_CONFIGURATIONS
    }

    /// Whether one more channel can be stored: the store holds at most
    /// [`MAX_CHANNELS`] of them, and `DeleteChannel` releases capacity.
    pub fn can_hold_channel(&self) -> bool {
        self.channels.len() < MAX_CHANNELS
    }

    /// Whether `arn` names a resource this emulator currently holds, so a route
    /// that addresses a resource by its ARN — the tagging operations, the read
    /// of a resource's alerts — can refuse an ARN that addresses nothing.
    ///
    /// The whole ARN has to match the one the resource itself reports — its
    /// partition, region and account as well as its type and name — so an ARN
    /// that merely ends in a stored resource's name addresses nothing. That is
    /// also what bounds [`Self::tags_by_arn`]: every key it can ever hold is a
    /// stored resource's own ARN, released when that resource is deleted, so
    /// the tag store is bounded by the same ceilings the resource stores are.
    ///
    /// Every MediaTailor resource type this emulator persists is listed here:
    /// an ARN naming a type it does not persist yet addresses nothing, and an
    /// ARN this service does not own is not a resource of this service at all.
    pub fn resource_exists(&self, arn: &str) -> bool {
        let stored_arn = match resource_from_arn(arn) {
            Some(("playbackConfiguration", name)) => self
                .playback_configurations
                .get(name)
                .map(|record| record.arn.as_str()),
            Some(("channel", name)) => self.channels.get(name).map(|record| record.arn.as_str()),
            Some(("function", function_id)) => self
                .functions
                .get(function_id)
                .map(|record| record.arn.as_str()),
            Some(("sourceLocation", name)) => self
                .source_locations
                .get(name)
                .map(|record| record.arn.as_str()),
            // A source is addressed through the source location that contains
            // it, so the resource path of its ARN carries both identifiers.
            Some(("vodSource", path)) => path.split_once('/').and_then(|(container, name)| {
                self.source(SourceKind::Vod, container, name)
                    .map(|record| record.arn.as_str())
            }),
            Some(("liveSource", path)) => path.split_once('/').and_then(|(container, name)| {
                self.source(SourceKind::Live, container, name)
                    .map(|record| record.arn.as_str())
            }),
            _ => None,
        };
        stored_arn == Some(arn)
    }
}

/// How this service states that the channel a request addresses does not exist.
///
/// Every channel route that addresses a stored channel by name answers a miss
/// the same way, and the wording lives here once so the channel read and the
/// channel writes cannot drift into two accounts of the same miss. The sentence
/// has NO variable part: it states that the channel the request named does not
/// exist, and the caller already knows which name it sent. The caller returns it
/// through [`crate::scaffolded::Scaffolded::not_found`], the service's HTTP 404.
pub const CHANNEL_NOT_FOUND_MESSAGE: &str = "The specified channel doesn't exist.";

/// How the playback-configuration WRITE paths state that `name` addresses no
/// playback configuration this account holds.
///
/// Unlike the channel sentence this one DOES carry the name the request sent:
/// fixed text around the `PlaybackConfigurationName` the caller addressed. It is
/// the sentence recorded for the log-configuration write's miss, and it is NOT
/// the one the READ of a configuration answers
/// ([`playback_configuration_read_not_found_message`]): MediaTailor words the
/// same resource's miss differently per operation, so each route answers the
/// sentence recorded for IT, as the service's HTTP 404.
pub fn playback_configuration_not_found_message(name: &str) -> String {
    format!("PlaybackConfiguration {name} not found")
}

/// How the playback-configuration READ states that `name` addresses no playback
/// configuration this account holds.
///
/// Two variable parts: the `Name` the caller addressed, and the account the
/// configuration was looked for in — the caller's own, which is the account
/// every resource of this emulator belongs to (`engine::EMULATOR_ACCOUNT_ID`),
/// and which is how a caller tells "no such configuration in THIS account" from
/// a lookup against another one. Returned as the service's HTTP 404.
pub fn playback_configuration_read_not_found_message(name: &str) -> String {
    format!(
        "configuration {name} not found for awsAccountId: {}",
        ::engine::EMULATOR_ACCOUNT_ID
    )
}

/// How this service states that the ARN a request addresses names no resource
/// this account holds.
///
/// The routes that address a resource by ARN rather than by name — the tagging
/// operations and the read of a resource's alerts — answer a miss with a
/// sentence that says only that the resource was not found: it has NO variable
/// part, so the caller gets this text whichever ARN it sent, and the text is
/// those routes' own — distinct from the sentence a channel route answers a
/// missing channel with. Returned as the service's HTTP 404, the same status a
/// read of the resource itself answers.
pub const RESOURCE_NOT_FOUND_MESSAGE: &str = "Resource was not found";

/// Why a tag set cannot be stored, or `None` when it can.
///
/// Checked against the set that WOULD be stored — the replacement set on the
/// Put path, the merge result on the `TagResource` path — so the stored set is
/// bounded in both the number of tags and the size of each one however it was
/// written. The caller words the refusal with its own modelled error.
pub fn tag_set_violation(tags: &BTreeMap<String, String>) -> Option<String> {
    if tags.len() > MAX_TAGS_PER_RESOURCE {
        return Some(format!(
            "a resource holds at most {MAX_TAGS_PER_RESOURCE} tags, and this request would leave it with {}",
            tags.len()
        ));
    }
    for (key, value) in tags {
        if key.chars().count() > MAX_TAG_KEY_LENGTH {
            return Some(format!(
                "a tag key is at most {MAX_TAG_KEY_LENGTH} characters: {key}"
            ));
        }
        if value.chars().count() > MAX_TAG_VALUE_LENGTH {
            return Some(format!(
                "the value of tag {key} is at most {MAX_TAG_VALUE_LENGTH} characters"
            ));
        }
    }
    None
}

/// The resource type and name a MediaTailor ARN addresses, or `None` when `arn`
/// is not an ARN of this service's resources.
///
/// The ARN form is the one this service mints:
/// `arn:aws:mediatailor:<region>:<account>:<type>/<name>`, with `mediatailor`
/// the service's modelled `arnNamespace`.
pub fn resource_from_arn(arn: &str) -> Option<(&str, &str)> {
    let mut fields = arn.splitn(6, ':');
    let (Some("arn"), Some(_partition), Some("mediatailor"), Some(_region), Some(_account), Some(resource)) = (
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) else {
        return None;
    };
    let (kind, name) = resource.split_once('/')?;
    (!kind.is_empty() && !name.is_empty()).then_some((kind, name))
}

/// The region an ARN a request mints is scoped to: the region the caller signed
/// for, which is the region whose endpoint the request addressed. Emulators
/// default to `us-east-1` when the request carries no SigV4 scope.
pub fn request_region(ctx: &smithy_server_runtime::OperationContext<'_>) -> String {
    ::emulator_server::sigv4_credential_scope(&ctx.parts().headers)
        .map(|scope| scope.region)
        .unwrap_or_else(|| "us-east-1".to_string())
}

/// The instant this service stamps a resource it is writing NOW with.
///
/// Every instant MediaTailor reports — `CreationTime`, `LastModifiedTime`, a
/// schedule entry's `ApproximateStartTime` — is modelled `__timestampUnix` with
/// `@timestampFormat("epoch-seconds")`
/// (`smithy_query(query="operation",operation="CreateSourceLocation")`), so the
/// instant a response carries is a count of SECONDS: the resolution of the
/// member is one second, and a stamp read off a finer-grained clock is held to
/// it here rather than reported with a sub-second fraction the member cannot
/// express.
pub fn now() -> ::aws_smithy_types::DateTime {
    epoch_seconds(::aws_smithy_types::DateTime::from(
        ::std::time::SystemTime::now(),
    ))
}

/// `at` at the resolution an epoch-seconds member carries: the whole second it
/// falls in. See [`now`] for why every instant this service reports goes through
/// it.
pub fn epoch_seconds(at: ::aws_smithy_types::DateTime) -> ::aws_smithy_types::DateTime {
    ::aws_smithy_types::DateTime::from_secs(at.secs())
}

/// The instant a MODIFICATION of a resource last modified at `previous` is
/// stamped with.
///
/// `LastModifiedTime` is "the timestamp that indicates when the resource was last
/// modified", so each modification of a resource is reported at a LATER instant
/// than the modification before it: that is what lets a client tell a resource it
/// has re-read from one that changed under it. The member carries whole seconds
/// ([`now`]), so two modifications inside one second would otherwise report the
/// same instant; the second of them is stamped at the next second the member can
/// express instead.
pub fn modified_now(previous: Option<::aws_smithy_types::DateTime>) -> ::aws_smithy_types::DateTime {
    let now = now();
    match previous {
        Some(previous) if previous.secs() >= now.secs() => {
            ::aws_smithy_types::DateTime::from_secs(previous.secs() + 1)
        }
        _ => now,
    }
}

/// The instant `millis` epoch milliseconds names, at the resolution an
/// epoch-seconds member carries.
///
/// A program's position in the schedule is held in epoch MILLISECONDS, the way
/// `Transition$ScheduledStartTimeMillis` carries it, while the schedule reports
/// that position through an epoch-seconds member — so the reported instant is the
/// whole second the stored millisecond falls in.
pub fn epoch_seconds_from_millis(millis: i64) -> ::aws_smithy_types::DateTime {
    ::aws_smithy_types::DateTime::from_secs(millis.div_euclid(1_000))
}

/// One persisted playback configuration: the members the request carried, plus
/// the fields the service derives when it mints the configuration (its ARN and
/// its playback/session/manifest endpoint prefixes) and the log settings the
/// logging operations own.
///
/// `Tags` is deliberately NOT here: tags live once, in
/// [`ComAmazonawsMediatailorMediatailorState::tags_by_arn`], keyed by this
/// record's `arn`.
/// `Default` is deliberately NOT derived: the configuration containers below are
/// always held at a value, and the value the SERVICE applies to a container the
/// write named nothing for is stated in [`playback_configuration_defaults`] —
/// never the container's own `Default`, which is what an empty one is.
#[derive(Debug, Clone)]
pub struct PlaybackConfigurationRecord {
    pub name: String,
    pub arn: String,
    pub ad_decision_server_url: Option<String>,
    pub video_content_source_url: Option<String>,
    pub slate_ad_url: Option<String>,
    pub transcode_profile_name: Option<String>,
    pub insertion_mode: String,
    /// The ad buffet mode the configuration applies to LIVE content.
    ///
    /// Always a value: MediaTailor reports a mode on every read of a configuration,
    /// including one stored before the setting existed, so a request that names none
    /// stores [`DEFAULT_AD_BUFFET_MODE`] rather than leaving the setting unset.
    pub live_ad_buffet_mode: String,
    /// The ad buffet mode the configuration applies to VOD content, held for the same
    /// reason as [`Self::live_ad_buffet_mode`].
    pub vod_ad_buffet_mode: String,
    pub personalization_threshold_seconds: Option<i32>,
    /// The configuration containers a playback configuration ALWAYS holds, each
    /// at the value its write named or at the service's own
    /// ([`playback_configuration_defaults`]) — not an `Option`, because every
    /// projection of a configuration reports every one of them, so none of them
    /// can be dropped by a view or left unset by a write.
    ///
    /// The DASH and HLS containers carry the manifest endpoint prefixes this
    /// service derives for the configuration beside the write's own settings, so
    /// they are held for the same reason.
    pub cdn_configuration: CdnConfiguration,
    /// See [`Self::cdn_configuration`].
    pub dash_configuration: DashConfiguration,
    /// See [`Self::cdn_configuration`].
    pub hls_configuration: HlsConfiguration,
    /// See [`Self::cdn_configuration`].
    pub manifest_processing_rules: ManifestProcessingRules,
    /// See [`Self::cdn_configuration`].
    pub avail_suppression: AvailSuppression,
    /// See [`Self::cdn_configuration`].
    pub bumper: Bumper,
    pub configuration_aliases: Option<HashMap<String, HashMap<String, String>>>,
    /// See [`Self::cdn_configuration`].
    pub live_pre_roll_configuration: LivePreRollConfiguration,
    /// See [`Self::cdn_configuration`].
    pub ad_conditioning_configuration: AdConditioningConfiguration,
    pub ad_decision_server_configuration: Option<AdDecisionServerConfiguration>,
    pub yield_optimization_configuration: Option<YieldOptimizationConfiguration>,
    pub function_mapping: Option<HashMap<String, String>>,
    pub ads_personalization_timeouts: Option<AdsPersonalizationTimeouts>,
    pub ads_personalization_concurrency: Option<AdsPersonalizationConcurrency>,
    /// See [`Self::cdn_configuration`].
    pub beaconing_configuration: BeaconingConfiguration,
    /// Owned by the logging operations, not by `PutPlaybackConfiguration`: a
    /// later Put over the same name carries it forward unchanged.
    pub log_configuration: LogConfiguration,
    pub playback_endpoint_prefix: String,
    pub dual_stack_playback_endpoint_prefix: String,
    pub session_initialization_endpoint_prefix: String,
    pub dual_stack_session_initialization_endpoint_prefix: String,
}

/// The ad buffet mode a playback configuration holds when the request that stored it
/// named none.
///
/// Recorded behaviour: the shipped model declares neither member nor a value set for
/// them, and the configuration the corpus records a read of reports `INSERT_ALL` for
/// both the live and the VOD mode. MediaTailor reports a mode on every read, so a
/// configuration stored without one is reported at the service's own default, the way
/// `InsertionMode` ([`DEFAULT_INSERTION_MODE`]) is.
pub const DEFAULT_AD_BUFFET_MODE: &str = "INSERT_ALL";

/// Renders a stored configuration into one of the three wire shapes the model
/// declares for it.
///
/// `PutPlaybackConfigurationResponse`, `GetPlaybackConfigurationResponse` and
/// the `PlaybackConfiguration` list item carry the same members for everything
/// the configuration stores, so every one of them is the stored record viewed
/// through a different generated struct. Implementing one rendering for all
/// three is what keeps the Put response, the Get response and the list item
/// from drifting apart; a shape that carries a member the other two do not
/// declare fills it beside the shared set, from the same record.
pub trait PlaybackConfigurationView: Sized {
    fn from_record(record: &PlaybackConfigurationRecord, tags: HashMap<String, String>) -> Self;
}

macro_rules! impl_playback_configuration_view {
    (
        $record:ident,
        $($shape:ty $(=> { $($extra:ident : $value:expr),* $(,)? })?),+ $(,)?
    ) => {
        $(impl PlaybackConfigurationView for $shape {
            fn from_record(
                $record: &PlaybackConfigurationRecord,
                tags: HashMap<String, String>,
            ) -> Self {
                Self {
                    name: Some($record.name.clone()),
                    playback_configuration_arn: Some($record.arn.clone()),
                    ad_decision_server_url: $record.ad_decision_server_url.clone(),
                    video_content_source_url: $record.video_content_source_url.clone(),
                    slate_ad_url: $record.slate_ad_url.clone(),
                    transcode_profile_name: $record.transcode_profile_name.clone(),
                    insertion_mode: $record.insertion_mode.clone(),
                    personalization_threshold_seconds: $record.personalization_threshold_seconds,
                    cdn_configuration: Some($record.cdn_configuration.clone()),
                    dash_configuration: Some($record.dash_configuration.clone()),
                    hls_configuration: Some($record.hls_configuration.clone()),
                    manifest_processing_rules: Some($record.manifest_processing_rules.clone()),
                    avail_suppression: Some($record.avail_suppression.clone()),
                    bumper: Some($record.bumper.clone()),
                    configuration_aliases: $record.configuration_aliases.clone(),
                    live_pre_roll_configuration: Some(
                        $record.live_pre_roll_configuration.clone(),
                    ),
                    ad_conditioning_configuration: Some(
                        $record.ad_conditioning_configuration.clone(),
                    ),
                    ad_decision_server_configuration: $record
                        .ad_decision_server_configuration
                        .clone(),
                    yield_optimization_configuration: $record
                        .yield_optimization_configuration
                        .clone(),
                    function_mapping: $record.function_mapping.clone(),
                    ads_personalization_timeouts: $record.ads_personalization_timeouts.clone(),
                    ads_personalization_concurrency: $record
                        .ads_personalization_concurrency
                        .clone(),
                    beaconing_configuration: Some($record.beaconing_configuration.clone()),
                    log_configuration: Some($record.log_configuration.clone()),
                    playback_endpoint_prefix: Some($record.playback_endpoint_prefix.clone()),
                    dual_stack_playback_endpoint_prefix: Some(
                        $record.dual_stack_playback_endpoint_prefix.clone(),
                    ),
                    session_initialization_endpoint_prefix: Some(
                        $record.session_initialization_endpoint_prefix.clone(),
                    ),
                    dual_stack_session_initialization_endpoint_prefix: Some(
                        $record.dual_stack_session_initialization_endpoint_prefix.clone(),
                    ),
                    // Always present: the tag map, empty for an untagged
                    // configuration.
                    tags: Some(tags),
                    $($($extra: $value,)*)?
                }
            }
        })+
    };
}

impl_playback_configuration_view!(
    record,
    // The write's echo is the same projection as the read: the response of a Put
    // is the configuration it stored, so the two shapes report the two ad buffet
    // modes alike and neither can drift from the other. The list item is the one
    // shape that declares neither.
    PutPlaybackConfigurationOutput => {
        live_ad_buffet_mode: Some(record.live_ad_buffet_mode.clone()),
        vod_ad_buffet_mode: Some(record.vod_ad_buffet_mode.clone()),
    },
    GetPlaybackConfigurationOutput => {
        live_ad_buffet_mode: Some(record.live_ad_buffet_mode.clone()),
        vod_ad_buffet_mode: Some(record.vod_ad_buffet_mode.clone()),
    },
    PlaybackConfiguration,
);

/// One persisted channel: the members the request carried, the fields the
/// service derives when it mints the channel (its ARN, each output's playback
/// URLs, its timestamps and its initial state) and the log settings the logging
/// operation owns.
///
/// `Tags` is deliberately NOT here: tags live once, in
/// [`ComAmazonawsMediatailorMediatailorState::tags_by_arn`], keyed by this
/// record's `arn`.
#[derive(Debug, Clone)]
pub struct ChannelRecord {
    pub name: String,
    pub arn: String,
    /// `RUNNING` or `STOPPED`: a created channel starts [`INITIAL_CHANNEL_STATE`]
    /// and the start/stop operations move it.
    pub channel_state: String,
    pub creation_time: ::aws_smithy_types::DateTime,
    pub last_modified_time: ::aws_smithy_types::DateTime,
    /// The channel's outputs as they are REPORTED: each request output plus the
    /// playback URLs the service derives for it.
    pub outputs: Vec<ResponseOutputItem>,
    pub playback_mode: String,
    pub tier: String,
    pub filler_slate: Option<SlateSource>,
    pub time_shift_configuration: Option<TimeShiftConfiguration>,
    /// The audiences defined in this channel, none when the request that created
    /// it named none: the member says which audiences the channel has, so the
    /// answer for a channel with none is an empty list rather than nothing.
    pub audiences: Vec<String>,
    /// Owned by `ConfigureLogsForChannel`, not by the create path: the log types
    /// enabled on this channel, none until that operation enables some.
    pub log_types: Vec<String>,
}

impl ChannelRecord {
    /// Moves this channel into `state`, which is one of
    /// [`RUNNING_CHANNEL_STATE`] / [`STOPPED_CHANNEL_STATE`].
    ///
    /// A start or a stop names the state the channel is to be IN rather than a
    /// change to apply, so the call is idempotent: one made against a channel
    /// already in that state leaves the stored record exactly as it was,
    /// `LastModifiedTime` included — that instant says when the channel was
    /// last modified, so it moves only when the channel itself did, and then to
    /// the instant of this modification ([`modified_now`]).
    pub fn set_channel_state(&mut self, state: &str) {
        if self.channel_state != state {
            self.channel_state = state.to_string();
            self.last_modified_time = modified_now(Some(self.last_modified_time));
        }
    }

    /// The stored channel as the create path reports it.
    ///
    /// `Tags` and `Audiences` are ALWAYS reported: each member says what the
    /// channel HAS — the tags it carries, the audiences defined in it — and a
    /// channel with none of either has an empty set rather than nothing, so a
    /// caller dereferences a map and a list whatever the channel was created
    /// with. Each of this channel's outputs is reported with the playlist
    /// settings it was stored with, which carry their own always-present members
    /// (see [`stored_hls_playlist_settings`]).
    ///
    /// Every channel-shaped response is this one rendering of the stored
    /// record: [`ChannelRecord::describe_output`] re-uses it member for member,
    /// so the create response and the read cannot drift apart.
    pub fn create_output(&self, tags: HashMap<String, String>) -> CreateChannelOutput {
        CreateChannelOutput {
            arn: Some(self.arn.clone()),
            channel_name: Some(self.name.clone()),
            channel_state: Some(self.channel_state.clone()),
            creation_time: Some(self.creation_time),
            filler_slate: self.filler_slate.clone(),
            last_modified_time: Some(self.last_modified_time),
            outputs: Some(self.outputs.clone()),
            playback_mode: Some(self.playback_mode.clone()),
            tags: Some(tags),
            tier: Some(self.tier.clone()),
            time_shift_configuration: self.time_shift_configuration.clone(),
            audiences: Some(self.audiences.clone()),
        }
    }

    /// The stored channel as the read reports it: the create view's members,
    /// plus the log settings `ConfigureLogsForChannel` owns — the one member
    /// `DescribeChannelResponse` adds, and a required one, so a channel with no
    /// log types enabled reports an empty list rather than nothing.
    pub fn describe_output(&self, tags: HashMap<String, String>) -> DescribeChannelOutput {
        let CreateChannelOutput {
            arn,
            channel_name,
            channel_state,
            creation_time,
            filler_slate,
            last_modified_time,
            outputs,
            playback_mode,
            tags,
            tier,
            time_shift_configuration,
            audiences,
        } = self.create_output(tags);
        DescribeChannelOutput {
            arn,
            channel_name,
            channel_state,
            creation_time,
            filler_slate,
            last_modified_time,
            outputs,
            playback_mode,
            tags,
            tier,
            log_configuration: LogConfigurationForChannel {
                log_types: Some(self.log_types.clone()),
            },
            time_shift_configuration,
            audiences,
        }
    }

    /// The stored channel as a LISTING reports it.
    ///
    /// `Channel` — the item `ListChannelsResponse$Items` carries — declares the
    /// read's member set apart from `TimeShiftConfiguration`, which it does not
    /// declare at all, and declares `Arn`, `ChannelName`, `ChannelState`,
    /// `Outputs`, `PlaybackMode`, `Tier` and `LogConfiguration` REQUIRED
    /// (`smithy_query(query="shape",shape="Channel")`). Every stored channel has
    /// all seven, so they are rendered from the same record unwrapped, and the
    /// rest is the read's rendering member for member — so what a listing
    /// reports about a channel is what the read of that channel reports.
    pub fn list_item(&self, stored_tags: HashMap<String, String>) -> Channel {
        let DescribeChannelOutput {
            arn,
            channel_name,
            channel_state,
            creation_time,
            filler_slate,
            last_modified_time,
            outputs,
            playback_mode,
            tags,
            tier,
            log_configuration,
            // `Channel` declares no time-shift member, so the listing reports
            // none: a caller reads a channel's time-shift configuration from
            // the channel's own read.
            time_shift_configuration: _,
            audiences,
        } = self.describe_output(stored_tags);
        Channel {
            arn: arn.unwrap_or_else(|| self.arn.clone()),
            channel_name: channel_name.unwrap_or_else(|| self.name.clone()),
            channel_state: channel_state.unwrap_or_else(|| self.channel_state.clone()),
            creation_time,
            filler_slate,
            last_modified_time,
            outputs: outputs.unwrap_or_default(),
            playback_mode: playback_mode.unwrap_or_else(|| self.playback_mode.clone()),
            tags,
            tier: tier.unwrap_or_else(|| self.tier.clone()),
            log_configuration,
            audiences,
        }
    }

    /// The stored channel as the update reports it.
    ///
    /// `UpdateChannelResponse` declares the create response's member set, so the
    /// update answers with the same rendering of the stored record: what a caller
    /// reads back from the update is what the following read reports.
    pub fn update_output(&self, tags: HashMap<String, String>) -> UpdateChannelOutput {
        let CreateChannelOutput {
            arn,
            channel_name,
            channel_state,
            creation_time,
            filler_slate,
            last_modified_time,
            outputs,
            playback_mode,
            tags,
            tier,
            time_shift_configuration,
            audiences,
        } = self.create_output(tags);
        UpdateChannelOutput {
            arn,
            channel_name,
            channel_state,
            creation_time,
            filler_slate,
            last_modified_time,
            outputs,
            playback_mode,
            tags,
            tier,
            time_shift_configuration,
            audiences,
        }
    }
}

/// Each request output as the channel STORES it: the members the request carried,
/// plus the playback URLs this service derives for that output on the hosts the
/// channel is announced on.
///
/// The create and the update both store the outputs a request carried, so both
/// derive them here: an output's reported playback URLs are a function of the
/// channel's announced hosts, its name and the output's own manifest, never of
/// which call stored it.
pub fn stored_channel_outputs(
    hosts: &PlaybackHosts,
    channel_name: &str,
    outputs: &[RequestOutputItem],
) -> Vec<ResponseOutputItem> {
    outputs
        .iter()
        .map(|output| {
            let (playback_url, dual_stack_playback_url) = hosts.output_urls(channel_name, output);
            ResponseOutputItem {
                dash_playlist_settings: output.dash_playlist_settings.clone(),
                // An HLS output advertises an ad-markup type whether or not the
                // request named one.
                hls_playlist_settings: stored_hls_playlist_settings(
                    output.hls_playlist_settings.as_ref(),
                ),
                manifest_name: output.manifest_name.clone(),
                playback_url,
                dual_stack_playback_url: Some(dual_stack_playback_url),
                source_group: output.source_group.clone(),
            }
        })
        .collect()
}

/// Why the channel a request would store cannot be held, or `None` when it can.
///
/// One stored channel must not be unbounded in the size a caller chooses for it,
/// so the caller-sized lists are held to the bounds in this module; the member
/// that carries documented bounds is held to those; and a manifest name, which is
/// bound into every playback URL the channel reports, has to address one output
/// of one channel. Members the model constrains itself (the `PlaybackMode` and
/// `Tier` enums, the required members) are already refused by the boundary
/// validator before a handler runs.
///
/// Both channel writes are held to it: `CreateChannel` checks the channel it
/// would mint and `UpdateChannel` the channel it would leave behind — the same
/// rule, since what either one stores is one channel record. `playback_mode` is
/// the mode that channel plays in: the request's on the create path, the stored
/// channel's on the update path, which carries no such member.
pub fn stored_channel_violation(
    outputs: &[RequestOutputItem],
    audiences: Option<&Vec<String>>,
    time_shift_configuration: Option<&TimeShiftConfiguration>,
    playback_mode: &str,
    filler_slate: Option<&SlateSource>,
) -> Option<String> {
    if outputs.len() > MAX_OUTPUTS_PER_CHANNEL {
        return Some(format!(
            "a channel carries at most {MAX_OUTPUTS_PER_CHANNEL} outputs, and this request \
             carries {}",
            outputs.len()
        ));
    }
    let mut manifest_names: BTreeSet<&str> = BTreeSet::new();
    for output in outputs {
        if output.manifest_name.is_empty() || output.manifest_name.contains('/') {
            return Some(format!(
                "ManifestName must be a non-empty name that contains no '/': {}",
                output.manifest_name
            ));
        }
        if !manifest_names.insert(output.manifest_name.as_str()) {
            return Some(format!(
                "each output of a channel has its own ManifestName, and {} names more than one",
                output.manifest_name
            ));
        }
        let markup_types = output
            .hls_playlist_settings
            .as_ref()
            .and_then(|settings| settings.ad_markup_type.as_ref())
            .map_or(0, Vec::len);
        if markup_types > MAX_AD_MARKUP_TYPES_PER_PLAYLIST {
            return Some(format!(
                "an HLS playlist names at most {MAX_AD_MARKUP_TYPES_PER_PLAYLIST} ad-markup \
                 types, and the one of output {} names {markup_types}",
                output.manifest_name
            ));
        }
    }
    if let Some(audiences) = audiences {
        if audiences.len() > MAX_AUDIENCES_PER_CHANNEL {
            return Some(format!(
                "a channel carries at most {MAX_AUDIENCES_PER_CHANNEL} audiences, and this \
                 request carries {}",
                audiences.len()
            ));
        }
    }
    if let Some(time_shift) = time_shift_configuration {
        let delay = time_shift.max_time_delay_seconds;
        if !(MIN_TIME_SHIFT_DELAY_SECONDS..=MAX_TIME_SHIFT_DELAY_SECONDS).contains(&delay) {
            return Some(format!(
                "MaxTimeDelaySeconds is between {MIN_TIME_SHIFT_DELAY_SECONDS} and \
                 {MAX_TIME_SHIFT_DELAY_SECONDS} seconds: {delay}"
            ));
        }
    }
    if playback_mode == PLAYBACK_MODE_LINEAR && filler_slate.is_none() {
        return Some(format!(
            "FillerSlate is required for a channel using the {PLAYBACK_MODE_LINEAR} PlaybackMode"
        ));
    }
    None
}

/// The playback mode whose schedule plays its programs once, back to back.
///
/// `FillerSlate` is the slate that fills the gaps between those programs, and
/// both channel writes document it as required for this mode: "You must configure
/// filler slate if your channel uses the LINEAR PlaybackMode."
pub const PLAYBACK_MODE_LINEAR: &str = "LINEAR";

/// One program scheduled on a channel: the resource a program write mints, and
/// what a read of that channel's schedule reports an entry from.
///
/// A program's position in the schedule is the instant it is scheduled to start,
/// held here in epoch milliseconds the way `Transition$ScheduledStartTimeMillis`
/// carries it ("The date and time that the program is scheduled to start, in
/// epoch milliseconds"), so the stored value both orders the schedule and
/// derives the instant the wire reports.
///
/// `Tags` is deliberately NOT here: tags live once, in
/// [`ComAmazonawsMediatailorMediatailorState::tags_by_arn`], keyed by this
/// record's `arn`.
#[derive(Debug, Clone)]
pub struct ProgramRecord {
    pub name: String,
    pub channel_name: String,
    pub arn: String,
    /// The source location the program's media plays from, and the live or VOD
    /// source within it: `SourceLocationName` is required of every program, and
    /// a program plays one of the two source kinds.
    pub source_location_name: String,
    pub live_source_name: Option<String>,
    pub vod_source_name: Option<String>,
    /// Where the program sits in the schedule, in epoch milliseconds.
    pub scheduled_start_time_millis: i64,
    /// How long the program runs, in milliseconds; none when its duration is
    /// not known (a live program whose transition named none).
    pub duration_millis: Option<i64>,
    /// The ad breaks programmed into it, each at its own offset from the
    /// program's start.
    pub ad_breaks: Vec<AdBreak>,
    /// The media an audience sees INSTEAD of the program's default media, one
    /// entry per audience the program defines media for; empty when every
    /// audience sees the default media.
    pub audience_media: Vec<AudienceMedia>,
    /// The SCTE-35 marker configuration the program carries, and none when it
    /// carries none: "Markers are emitted only when `ProgramStartEndMarkers` is
    /// specified" (`Scte35Markers`), so a program configured without markers is
    /// reported without the member rather than with an empty container. An
    /// audience's alternate media carries its OWN configuration, held on the
    /// `AlternateMedia` in [`Self::audience_media`] and "configured
    /// independently of the parent program's markers".
    pub scte35_markers: Option<Scte35Markers>,
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsMediatailorMediatailorState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsMediatailorMediatailorState>)
}
