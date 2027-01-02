// SPDX-License-Identifier: CC0-1.0

//! The sources this service holds INSIDE a source location — the VOD sources and
//! the live sources its content is played from — and the one rendering every read
//! of one reports.
//!
//! A source location "is a container for sources"
//! (`smithy_query(query="shape",shape="SourceLocation",model_path="services/service-com-amazonaws-mediatailor-mediatailor/smithy-model/com-amazonaws-mediatailor-mediatailor.json")`)
//! and every source route addresses a source THROUGH the location that contains
//! it (`/sourceLocation/{SourceLocationName}/vodSource/{VodSourceName}`,
//! `/sourceLocation/{SourceLocationName}/liveSource/{LiveSourceName}`), so a
//! source is persisted under the pair of identifiers that addresses it: the
//! container's name, then its own.
//!
//! The two source kinds carry the SAME members — the HTTP package
//! configurations the content is fetched through, the ARN the service derives and
//! the two instants — and differ only in the member each wire shape names the
//! source by, so one stored record ([`SourceRecord`]) serves both and the
//! rendering differs only in that member.
//!
//! `Tags` is deliberately NOT held here: tags live once, in
//! [`ComAmazonawsMediatailorMediatailorState::tags_by_arn`], keyed by the
//! record's `arn`.

use super::*;

/// The number of sources of one kind this emulator holds in one source location.
///
/// As with [`MAX_SOURCE_LOCATIONS`] this figure is CHOSEN, not AWS's: its purpose
/// is that the store cannot grow without bound on request-chosen names, and that
/// the ceiling is reached through the service's modelled client error rather than
/// by exhausting memory. The delete of a source releases capacity.
pub const MAX_SOURCES_PER_SOURCE_LOCATION: usize = 500;

/// The number of HTTP package configurations one source carries.
///
/// `HttpPackageConfigurations` is a caller-sized list and the model declares no
/// `length` constraint on it, so this figure is CHOSEN too: its purpose is that
/// one stored source cannot grow without bound. It is far above any real source's
/// set, which carries one configuration per streaming protocol.
pub const MAX_HTTP_PACKAGE_CONFIGURATIONS: usize = 20;

/// The two kinds of source a source location contains, each naming itself the way
/// the model does: the ARN segment its resources are minted under, and the word
/// this service's sentences call one.
///
/// The kind is a property of the ROUTE — `vodSource` and `liveSource` are
/// separate path segments and separate stores — so every place that differs
/// between the two reads it from here rather than spelling one kind twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    /// A source of video-on-demand content, addressed under `vodSource/`.
    Vod,
    /// A source of live content, addressed under `liveSource/`.
    Live,
}

impl SourceKind {
    /// The resource-type segment this kind's ARN carries, which is also the path
    /// segment its routes address it under.
    pub const fn arn_segment(self) -> &'static str {
        match self {
            Self::Vod => "vodSource",
            Self::Live => "liveSource",
        }
    }

    /// How this service names one source of this kind when it states that a
    /// request addressed nothing: the shape name the model gives it.
    pub const fn shape_name(self) -> &'static str {
        match self {
            Self::Vod => "VodSource",
            Self::Live => "LiveSource",
        }
    }

    /// The kind whose [`Self::shape_name`] is `shape`, or `None` for a name no
    /// kind of this service carries — so a caller that reads a kind back out of a
    /// shape name cannot silently take the other one.
    pub fn from_shape_name(shape: &str) -> Option<Self> {
        [Self::Vod, Self::Live]
            .into_iter()
            .find(|kind| kind.shape_name() == shape)
    }

    /// How [`source_location_in_use_message`] names one source of this kind: the
    /// hyphenated form MediaTailor states it in, singular — the sentence
    /// pluralises it itself.
    pub const fn referring_source(self) -> &'static str {
        match self {
            Self::Vod => "Vod-source",
            Self::Live => "Live-source",
        }
    }

    /// What [`source_not_found_message`] puts between `SourceLocation` and the
    /// name of the source location, for this kind: the recorded sentence of the
    /// VOD source takes a colon there and the recorded sentence of the live
    /// source takes none, so the two cannot share one template.
    pub const fn source_location_separator(self) -> &'static str {
        match self {
            Self::Vod => ":",
            Self::Live => "",
        }
    }
}

/// How this service states that `name` addresses no source of this kind in the
/// source location `source_location_name`.
///
/// The sentence is the recorded service's own: it states that the request cannot
/// be completed because the source the request named does not exist in the source
/// location it was addressed through, and tells the caller to create one under
/// that name or correct the name and resubmit. Its variable parts are the kind's
/// own shape name and the source location the request addressed; the source's own
/// name is not part of it. The two kinds are punctuated DIFFERENTLY where the
/// sentence names the source location — the VOD sentence takes a colon after
/// `SourceLocation` and the live one does not — which is the recorded wording of
/// each, so the separator travels with the kind ([`SourceKind::source_location_separator`]).
/// Returned through [`crate::scaffolded::Scaffolded::not_found`], the service's
/// HTTP 404.
pub fn source_not_found_message(kind: SourceKind, source_location_name: &str) -> String {
    let shape = kind.shape_name();
    let separator = kind.source_location_separator();
    format!(
        "Your request can't be completed because the specified {shape} does not exist for \
         SourceLocation{separator} {source_location_name}. Create a {shape} with this name or \
         correct the name and resubmit your request."
    )
}

/// One persisted source: the members the request carried, plus the fields the
/// service derives when it mints it (its ARN and its two instants).
#[derive(Debug, Clone)]
pub struct SourceRecord {
    pub name: String,
    /// The source location that CONTAINS this source: a source is addressed
    /// through it, and it is the first identifier of the ARN's resource path.
    pub source_location_name: String,
    pub arn: String,
    pub creation_time: ::aws_smithy_types::DateTime,
    pub last_modified_time: ::aws_smithy_types::DateTime,
    /// Required of every source: "The source's HTTP package configurations",
    /// each the relative path and streaming protocol one package is fetched
    /// through.
    pub http_package_configurations: Vec<HttpPackageConfiguration>,
}

/// Renders a stored VOD source into one of the wire shapes the model declares for
/// it.
///
/// `CreateVodSourceResponse` and `DescribeVodSourceResponse` carry the same
/// members for everything the source stores, so each is the stored record viewed
/// through a different generated struct — one rendering for both is what keeps
/// the create response and the read response from drifting apart. A shape that
/// declares a member the other does not fills it beside the shared set.
pub trait VodSourceView: Sized {
    fn from_record(record: &SourceRecord, tags: HashMap<String, String>) -> Self;
}

macro_rules! impl_vod_source_view {
    ($($shape:ty $(=> { $($extra:ident : $value:expr),* $(,)? })?),+ $(,)?) => {
        $(impl VodSourceView for $shape {
            fn from_record(
                record: &SourceRecord,
                tags: HashMap<String, String>,
            ) -> Self {
                Self {
                    vod_source_name: Some(record.name.clone()),
                    source_location_name: Some(record.source_location_name.clone()),
                    arn: Some(record.arn.clone()),
                    creation_time: Some(record.creation_time),
                    last_modified_time: Some(record.last_modified_time),
                    http_package_configurations: Some(
                        record.http_package_configurations.clone(),
                    ),
                    // Always present: the tag map, empty for an untagged source.
                    tags: Some(tags),
                    $($($extra: $value,)*)?
                }
            }
        })+
    };
}

impl_vod_source_view!(
    CreateVodSourceOutput,
    // The update answers with the record it left behind: the shape declares the
    // create response's member set, so what a caller reads back from the update
    // is what the following read reports.
    UpdateVodSourceOutput,
    // `AdBreakOpportunities` are "location[s] at which a zero-duration ad marker
    // was detected in a VOD source manifest" — detected by reading the manifest
    // the source points at, which this emulator fetches from no origin, so the
    // read reports the empty set rather than an absent member: the member says
    // which opportunities the source HAS, and for one with none the answer is
    // none.
    DescribeVodSourceOutput => { ad_break_opportunities: Some(Vec::new()) },
);

/// The VOD source LIST item, whose `Arn`, `SourceLocationName`,
/// `HttpPackageConfigurations` and `VodSourceName` the model declares REQUIRED
/// (`smithy_query(query="shape",shape="VodSource",model_path="services/service-com-amazonaws-mediatailor-mediatailor/smithy-model/com-amazonaws-mediatailor-mediatailor.json")`)
/// — every stored source carries all four, so they are rendered from the same
/// record, unwrapped. Going through the same trait as the create and the read is
/// what keeps the listed item and the described item from drifting apart.
impl VodSourceView for VodSource {
    fn from_record(record: &SourceRecord, tags: HashMap<String, String>) -> Self {
        Self {
            vod_source_name: record.name.clone(),
            source_location_name: record.source_location_name.clone(),
            arn: record.arn.clone(),
            creation_time: Some(record.creation_time),
            last_modified_time: Some(record.last_modified_time),
            http_package_configurations: record.http_package_configurations.clone(),
            // Always present: the tag map, empty for an untagged source.
            tags: Some(tags),
        }
    }
}

/// Renders a stored live source into one of the wire shapes the model declares
/// for it, for the same reason [`VodSourceView`] does it for a VOD source.
pub trait LiveSourceView: Sized {
    fn from_record(record: &SourceRecord, tags: HashMap<String, String>) -> Self;
}

macro_rules! impl_live_source_view {
    ($($shape:ty),+ $(,)?) => {
        $(impl LiveSourceView for $shape {
            fn from_record(
                record: &SourceRecord,
                tags: HashMap<String, String>,
            ) -> Self {
                Self {
                    live_source_name: Some(record.name.clone()),
                    source_location_name: Some(record.source_location_name.clone()),
                    arn: Some(record.arn.clone()),
                    creation_time: Some(record.creation_time),
                    last_modified_time: Some(record.last_modified_time),
                    http_package_configurations: Some(
                        record.http_package_configurations.clone(),
                    ),
                    // Always present: the tag map, empty for an untagged source.
                    tags: Some(tags),
                }
            }
        })+
    };
}

impl_live_source_view!(
    CreateLiveSourceOutput,
    DescribeLiveSourceOutput,
    // The update answers with the record it left behind, for the same reason the
    // VOD source's does.
    UpdateLiveSourceOutput,
);

/// The live source LIST item, whose `Arn`, `SourceLocationName`,
/// `HttpPackageConfigurations` and `LiveSourceName` the model declares REQUIRED
/// (`smithy_query(query="shape",shape="LiveSource",model_path="services/service-com-amazonaws-mediatailor-mediatailor/smithy-model/com-amazonaws-mediatailor-mediatailor.json")`)
/// — every stored source carries all four, so they are rendered from the same
/// record, unwrapped, exactly as [`VodSourceView for VodSource`](VodSourceView)
/// does it for the other kind. Going through the same trait as the create and
/// the read is what keeps the listed item and the described item from drifting
/// apart.
impl LiveSourceView for LiveSource {
    fn from_record(record: &SourceRecord, tags: HashMap<String, String>) -> Self {
        Self {
            live_source_name: record.name.clone(),
            source_location_name: record.source_location_name.clone(),
            arn: record.arn.clone(),
            creation_time: Some(record.creation_time),
            last_modified_time: Some(record.last_modified_time),
            http_package_configurations: record.http_package_configurations.clone(),
            // Always present: the tag map, empty for an untagged source.
            tags: Some(tags),
        }
    }
}

impl ComAmazonawsMediatailorMediatailorState {
    /// The store of sources of `kind`, read-only.
    pub fn sources(
        &self,
        kind: SourceKind,
    ) -> &BTreeMap<String, BTreeMap<String, SourceRecord>> {
        match kind {
            SourceKind::Vod => &self.vod_sources,
            SourceKind::Live => &self.live_sources,
        }
    }

    /// The store of sources of `kind`, for the writes that own it.
    pub fn sources_mut(
        &mut self,
        kind: SourceKind,
    ) -> &mut BTreeMap<String, BTreeMap<String, SourceRecord>> {
        match kind {
            SourceKind::Vod => &mut self.vod_sources,
            SourceKind::Live => &mut self.live_sources,
        }
    }

    /// The source of `kind` named `name` in the source location
    /// `source_location_name`, or `None` when that pair addresses none.
    pub fn source(
        &self,
        kind: SourceKind,
        source_location_name: &str,
        name: &str,
    ) -> Option<&SourceRecord> {
        self.sources(kind).get(source_location_name)?.get(name)
    }

    /// The names of the sources of `kind` the source location
    /// `source_location_name` contains, in one stable order; empty when it
    /// contains none.
    pub fn source_names_in(
        &self,
        kind: SourceKind,
        source_location_name: &str,
    ) -> Vec<String> {
        self.sources(kind)
            .get(source_location_name)
            .map(|sources| sources.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// One page of the sources of `kind` the source location
    /// `source_location_name` contains: the records the page reports, in the one
    /// order they are stored in, and the continuation token the page AFTER it
    /// resumes at — `None` once the page has reported the last of them, so a
    /// caller knows it holds them all.
    ///
    /// Both source listings page this way, because both walk one container's
    /// sources: the container's store is a `BTreeMap` keyed by the name each
    /// source is held under, so the boundary the token carries resumes the walk
    /// directly, at the first stored name AFTER it, rather than re-scanning the
    /// container per page. A name the account holds no container under has no
    /// page of sources at all — the caller of this method decides what that is
    /// answered with.
    pub fn source_page(
        &self,
        kind: SourceKind,
        source_location_name: &str,
        resume_after: Option<&str>,
        page_size: usize,
    ) -> (Vec<&SourceRecord>, Option<String>) {
        let Some(sources) = self.sources(kind).get(source_location_name) else {
            return (Vec::new(), None);
        };
        let start = match resume_after {
            Some(boundary) => ::std::ops::Bound::Excluded(boundary),
            None => ::std::ops::Bound::Unbounded,
        };
        let mut remaining = sources
            .range::<str, _>((start, ::std::ops::Bound::Unbounded))
            .map(|(_, record)| record)
            .peekable();

        let mut page: Vec<&SourceRecord> = Vec::new();
        while page.len() < page_size {
            let Some(record) = remaining.next() else { break };
            page.push(record);
        }

        // A token is issued only when a source is left to report.
        let next_token = if remaining.peek().is_some() {
            page.last().map(|last| encode_page_token(&last.name))
        } else {
            None
        };

        (page, next_token)
    }

    /// Whether one more source of `kind` can be stored in `source_location_name`:
    /// a source location holds at most [`MAX_SOURCES_PER_SOURCE_LOCATION`] of
    /// each kind, and the delete of a source releases capacity.
    pub fn can_hold_source(&self, kind: SourceKind, source_location_name: &str) -> bool {
        self.sources(kind)
            .get(source_location_name)
            .is_none_or(|sources| sources.len() < MAX_SOURCES_PER_SOURCE_LOCATION)
    }

    /// Removes the source of `kind` named `name` from `source_location_name`,
    /// with everything keyed to it, and answers the record that was removed.
    ///
    /// The tags and alerts held against a source are keyed by its ARN, so they go
    /// with it: leaving them behind would hand the next source created under the
    /// same name the removed one's tags and hold an alert against an ARN that
    /// addresses nothing.
    pub fn remove_source(
        &mut self,
        kind: SourceKind,
        source_location_name: &str,
        name: &str,
    ) -> Option<SourceRecord> {
        let sources = self.sources_mut(kind);
        let container = sources.get_mut(source_location_name)?;
        let removed = container.remove(name);
        if container.is_empty() {
            sources.remove(source_location_name);
        }
        if let Some(record) = removed.as_ref() {
            self.tags_by_arn.remove(&record.arn);
            self.alerts.remove(&record.arn);
        }
        removed
    }

    /// Removes every source the source location `source_location_name` contains,
    /// of either kind, with everything keyed to each one.
    ///
    /// Reached only once nothing holds the source location back from being
    /// deleted (see [`Self::source_location_delete_violation`]): a source cannot
    /// outlive the container it is addressed through, so if the container is
    /// released, so is everything under it.
    pub fn remove_sources_in(&mut self, source_location_name: &str) {
        for kind in [SourceKind::Vod, SourceKind::Live] {
            for name in self.source_names_in(kind, source_location_name) {
                self.remove_source(kind, source_location_name, &name);
            }
        }
    }

    /// Why the source location `source_location_name` cannot be deleted, or
    /// `None` when nothing holds it back.
    ///
    /// A source location is the container its sources are addressed through, so
    /// MediaTailor refuses to delete one that still contains a source — deleting
    /// it would leave those sources addressable through nothing. The VOD sources
    /// are reported first because a source location that contains both is held
    /// back by either.
    pub fn source_location_delete_violation(
        &self,
        source_location_name: &str,
    ) -> Option<String> {
        [SourceKind::Vod, SourceKind::Live]
            .into_iter()
            .find(|kind| {
                !self
                    .source_names_in(*kind, source_location_name)
                    .is_empty()
            })
            .map(|kind| source_location_in_use_message(kind, source_location_name))
    }
}

/// How this service states that the source location `source_location_name`
/// cannot be deleted while it still contains a source of `kind`.
///
/// The sentence is the recorded service's own: it names the source location, says
/// the delete failed, states that at least one source of that kind refers to it,
/// and tells the caller to delete those sources first. The one variable part is
/// the source-location name the request addressed; the kind's own word
/// ([`SourceKind::referring_source`]) is what makes the same sentence state
/// either kind.
pub fn source_location_in_use_message(kind: SourceKind, source_location_name: &str) -> String {
    let referring = kind.referring_source();
    format!(
        "SourceLocation: {source_location_name} delete failed. There is at least one \
         {referring} referring this SourceLocation. Please delete any such {referring}s and \
         try again."
    )
}

/// Why the source this request would store cannot be held, or `None` when it can.
///
/// One stored source must not be unbounded in the size a caller chooses for it,
/// so the caller-sized list is held to [`MAX_HTTP_PACKAGE_CONFIGURATIONS`]; a
/// package configuration's `SourceGroup` "has to match one of the
/// `Channel::Outputs::SourceGroup`", which is a name rather than a path, and its
/// `Path` is "[t]he relative path to the URL for this VOD source [..] combined
/// with `SourceLocation::HttpConfiguration::BaseUrl` to form a valid URL", so
/// neither can be empty. The caller words the refusal with its own modelled
/// error.
pub fn stored_source_violation(
    http_package_configurations: &[HttpPackageConfiguration],
) -> Option<String> {
    if http_package_configurations.len() > MAX_HTTP_PACKAGE_CONFIGURATIONS {
        return Some(format!(
            "a source carries at most {MAX_HTTP_PACKAGE_CONFIGURATIONS} HTTP package \
             configurations, and this request carries {}",
            http_package_configurations.len()
        ));
    }
    for configuration in http_package_configurations {
        if configuration.path.is_empty() {
            return Some(
                "HttpPackageConfiguration.Path is the relative path the source's content is \
                 fetched at, so it cannot be empty"
                    .to_string(),
            );
        }
        if configuration.source_group.is_empty() {
            return Some(
                "HttpPackageConfiguration.SourceGroup names the channel output group the \
                 source feeds, so it cannot be empty"
                    .to_string(),
            );
        }
    }
    None
}

/// Why a source write was refused, in the terms the caller answers it in.
///
/// The two cases are answered with different wire failures — a name that
/// addresses no resource is HTTP 404, a request the record cannot be built from
/// is this service's HTTP 400 client error — so the rule states WHICH it is and
/// each handler words it through its own error channel.
#[derive(Debug)]
pub enum SourceWriteRefusal {
    /// A name the request carries addresses no resource this service holds: the
    /// source location the route names, or the source itself.
    NotFound(String),
    /// The request carries data the stored source cannot be built from.
    BadRequest(String),
}

/// Stores the source of `kind` this request describes and answers the record that
/// was stored, or the refusal that holds it back.
///
/// Both source kinds are minted here: a source is a resource persisted under the
/// pair of identifiers that addresses it, with the ARN and the two instants the
/// service derives, and nothing about that differs between a VOD source and a
/// live source — only the route segment the kind names. Every check runs before
/// anything is written, so a refused create stores nothing.
pub fn store_new_source(
    store: &mut ComAmazonawsMediatailorMediatailorState,
    kind: SourceKind,
    region: &str,
    source_location_name: &str,
    name: &str,
    http_package_configurations: &[HttpPackageConfiguration],
    requested_tags: Option<BTreeMap<String, String>>,
) -> Result<SourceRecord, SourceWriteRefusal> {
    // The source's own name is its identifier: it keys the store within the
    // container, it is the last segment of the ARN, and it is the `@httpLabel`
    // of every other route that addresses the source. A value that is empty, or
    // that carries the URI path separator, can therefore address no source.
    if name.is_empty() || name.contains('/') {
        return Err(SourceWriteRefusal::BadRequest(format!(
            "{}Name must be a non-empty identifier that contains no '/': {name}",
            kind.shape_name()
        )));
    }
    if let Some(violation) = stored_source_violation(http_package_configurations) {
        return Err(SourceWriteRefusal::BadRequest(violation));
    }
    if let Some(violation) = requested_tags.as_ref().and_then(tag_set_violation) {
        return Err(SourceWriteRefusal::BadRequest(violation));
    }
    // A source is addressed THROUGH its source location, so a name the account
    // holds no source location under addresses no container to create it in.
    if !store.source_locations.contains_key(source_location_name) {
        return Err(SourceWriteRefusal::NotFound(
            SOURCE_LOCATION_NOT_FOUND_MESSAGE.to_string(),
        ));
    }
    // A source name identifies one source of its kind in its container, so a
    // request naming one the container already holds is unexpected data: it is
    // refused, and the source that is already stored is left exactly as it was.
    if store.source(kind, source_location_name, name).is_some() {
        return Err(SourceWriteRefusal::BadRequest(format!(
            "This {} already exists. Create a unique {} and resubmit your request.",
            kind.shape_name(),
            kind.shape_name()
        )));
    }
    // The store holds a bounded number of sources per container, so a caller
    // cannot grow it without end on request-chosen names; the delete of a source
    // releases capacity.
    if !store.can_hold_source(kind, source_location_name) {
        return Err(SourceWriteRefusal::BadRequest(format!(
            "this emulator holds at most {MAX_SOURCES_PER_SOURCE_LOCATION} sources of one kind \
             in a source location; delete one before creating {name}"
        )));
    }

    let arn = ::engine::emulator_arn(
        "mediatailor",
        region,
        &format!("{}/{source_location_name}/{name}", kind.arn_segment()),
    );
    // A source is created at one instant, and nothing has modified it since, so
    // both of its timestamps are that instant.
    let created_at = now();
    let record = SourceRecord {
        name: name.to_string(),
        source_location_name: source_location_name.to_string(),
        arn: arn.clone(),
        creation_time: created_at,
        last_modified_time: created_at,
        http_package_configurations: http_package_configurations.to_vec(),
    };

    // Tags are stored once, under the resource's ARN, so `TagResource` and the
    // source reads see one tag set. An empty `Tags` map is a tag set with nothing
    // in it, so it leaves the source untagged.
    if let Some(tags) = requested_tags.filter(|tags| !tags.is_empty()) {
        store.tags_by_arn.insert(arn, tags);
    }
    store
        .sources_mut(kind)
        .entry(source_location_name.to_string())
        .or_default()
        .insert(name.to_string(), record.clone());

    Ok(record)
}

/// Replaces the configuration of the source of `kind` this request addresses and
/// answers the record it left behind, or the refusal that holds the write back.
///
/// Both source kinds are updated here, for the same reason both are minted in
/// [`store_new_source`]: the update REPLACES the HTTP package configurations the
/// source is fetched through, which is the one updatable member either kind
/// carries. What the source IS — its name, its container, its ARN and the instant
/// it was created — is not updatable, and `LastModifiedTime` moves to the instant
/// of this write, which is what the member says.
pub fn update_stored_source(
    store: &mut ComAmazonawsMediatailorMediatailorState,
    kind: SourceKind,
    source_location_name: &str,
    name: &str,
    http_package_configurations: &[HttpPackageConfiguration],
) -> Result<SourceRecord, SourceWriteRefusal> {
    if let Some(violation) = stored_source_violation(http_package_configurations) {
        return Err(SourceWriteRefusal::BadRequest(violation));
    }
    let modified_at = modified_now(
        store
            .source(kind, source_location_name, name)
            .map(|record| record.last_modified_time),
    );
    let Some(record) = store
        .sources_mut(kind)
        .get_mut(source_location_name)
        .and_then(|sources| sources.get_mut(name))
    else {
        return Err(SourceWriteRefusal::NotFound(source_not_found_message(
            kind,
            source_location_name,
        )));
    };
    record.http_package_configurations = http_package_configurations.to_vec();
    record.last_modified_time = modified_at;

    Ok(record.clone())
}

#[cfg(test)]
mod tests {
    //! The sentences this module words, stated as the recordings carry them.

    use super::*;

    /// Each kind's miss sentence, written out: the two are punctuated DIFFERENTLY where they
    /// name the source location — the VOD sentence takes a colon after `SourceLocation` and
    /// the live one takes none — so one template cannot serve both, and a swapped or dropped
    /// separator is a changed sentence.
    ///
    /// The rows are the recorded sentence of each kind, with the source location the only
    /// part taken from the request; the name here is the test's own.
    #[test]
    fn each_source_kind_states_its_own_miss_sentence() {
        for (case, kind, expected) in [
            (
                "a VOD source, whose sentence takes a colon",
                SourceKind::Vod,
                "Your request can't be completed because the specified VodSource does not exist \
                 for SourceLocation: a-location. Create a VodSource with this name or correct \
                 the name and resubmit your request.",
            ),
            (
                "a live source, whose sentence takes none",
                SourceKind::Live,
                "Your request can't be completed because the specified LiveSource does not exist \
                 for SourceLocation a-location. Create a LiveSource with this name or correct \
                 the name and resubmit your request.",
            ),
        ] {
            let actual = source_not_found_message(kind, "a-location");
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A kind read back out of its own shape name is that kind, and a name no kind of this
    /// service carries is no kind at all.
    #[test]
    fn a_shape_name_names_the_kind_it_belongs_to() {
        for (case, shape, expected) in [
            ("the VOD shape", "VodSource", Some(SourceKind::Vod)),
            ("the live shape", "LiveSource", Some(SourceKind::Live)),
            ("the route's own segment", "vodSource", None),
            ("a shape of another resource", "SourceLocation", None),
            ("no name at all", "", None),
        ] {
            let actual = SourceKind::from_shape_name(shape);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
