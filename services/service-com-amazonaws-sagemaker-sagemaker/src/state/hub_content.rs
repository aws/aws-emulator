// SPDX-License-Identifier: CC0-1.0

//! The hub-CONTENT slice of this service's state: one stored version of one hub content,
//! the document an import writes into it, the dependencies that document declares, the
//! version an import that names none takes, and the import the clock finishes.
//!
//! The record and [`version_key`] moved out of [`super`] unchanged, so the parent module
//! stays inside the project's file-length limit. Every name is re-exported from [`super`],
//! so a handler keeps naming `crate::state::…`.

use super::*;

use crate::ops::types::HubContentDependency;

/// The identity of ONE stored hub content version.
///
/// A hub content is identified by its hub, its `HubContentType` and its
/// `HubContentName` — the three members every hub-content operation requires — and
/// versioned by `HubContentVersion`. The version is held BOTH as its three parsed dotted
/// components (see [`version_key`]), so the map orders `1.10.0` AFTER `1.9.0`, and
/// verbatim, so two versions whose components parse the same are still two records rather
/// than one overwriting the other.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct HubContentKey {
    pub hub_name: String,
    pub hub_content_type: String,
    pub hub_content_name: String,
    pub version: (u32, u32, u32),
    /// `HubContentVersion` verbatim — the tie-break that keeps the identity total.
    pub version_text: String,
}

/// One version of a hub content, as `ImportHubContent` stores it, `DescribeHubContent`
/// replays it and `ListHubContents` summarises it.
///
/// The members are `DescribeHubContent`'s, so one record answers the describe without a
/// reader composing anything: the document the import carried, the markdown beside it, the
/// dependencies that document declares, and the metadata the summary shape reports.
#[derive(Debug, Clone)]
pub struct HubContent {
    pub name: String,
    pub arn: String,
    /// A `HubContentType` member: `Model`, `Notebook`, `ModelReference`, `DataSet` or
    /// `JsonDoc`.
    pub content_type: String,
    /// `HubContentVersion`, verbatim as stored, e.g. `1.0.0`.
    pub version: String,
    pub document_schema_version: String,
    pub display_name: Option<String>,
    pub description: Option<String>,
    /// `HubContentDocument` as the import carried it — "the hub content document that
    /// describes information about the hub content such as type, associated containers,
    /// scripts, and more" — which `DescribeHubContent` reports verbatim. A content that
    /// REFERENCES another carries the referenced content's document, because a reference
    /// reports the content it points at.
    pub document: String,
    /// `HubContentMarkdown` as the import carried it, and absent when it carried none.
    pub markdown: Option<String>,
    /// The dependencies the stored document declares ([`hub_content_dependencies`]),
    /// resolved ONCE where the record is written so every reader reports the same list.
    pub dependencies: Vec<HubContentDependency>,
    /// A `HubContentSupportStatus` member: `Supported`, `Deprecated` or `Restricted`.
    pub support_status: Option<String>,
    pub search_keywords: Option<Vec<String>>,
    /// A `HubContentStatus` member: `Available`, `Importing`, `Deleting`,
    /// `ImportFailed`, `DeleteFailed`, `PendingImport` or `PendingDelete`.
    pub status: String,
    /// When THIS version was created.
    pub creation_time: SystemTime,
    /// When the CONTENT was originally created, before any later version revised it:
    /// the creation instant of its first version, which for a content held at one version
    /// is that version's own creation. Every content has one — `OriginalCreationTime` is
    /// "when the hub content was originally created, before any updates or revisions", and
    /// a content nothing has revised was originally created when it was created.
    pub original_creation_time: SystemTime,
    /// When this version last changed — the instant it was written, then the instant the
    /// clock's own import transition was due.
    pub last_modified_time: SystemTime,
    /// The instant the clock owes this version its `Importing` -> `Available` transition
    /// ([`HubContent::settle_status`]). A record that is born in a terminal status carries
    /// its own creation instant here, which owes nothing.
    pub available_at: SystemTime,
    /// The public hub content this one references, for a `ModelReference`.
    pub sage_maker_public_hub_content_arn: Option<String>,
    /// The lowest version of the referenced public content this reference accepts
    /// (`ReferenceMinVersion`), as the request that created the reference named it, and
    /// absent on a content that references nothing.
    pub reference_min_version: Option<String>,
    /// The tags attached to this content version — `ImportHubContent$Tags` or
    /// `CreateHubContentReference$Tags` as sent, then whatever the tag operations added or
    /// removed. See [`tag_accessors`].
    pub tags: Vec<Tag>,
    /// The identity that created this content version, and the identity of the last call
    /// that modified it — recorded when each call happens, as [`caller_user_context`]
    /// builds it, and replayed unchanged, exactly as the hub holding it records its own
    /// creator. The modifying identity is the creating one until a call that modifies the
    /// stored version (`UpdateHubContent`) records its own.
    pub created_by: UserContext,
    pub last_modified_by: UserContext,
}

/// A dotted `<major>.<minor>.<patch>` version (`HubContentVersion`,
/// `DocumentSchemaVersion`, both `^\d{1,4}.\d{1,4}.\d{1,4}$`) as a comparable key, so
/// `1.10.0` orders ABOVE `1.9.0` rather than below it as the strings would.
///
/// A component that is not a number counts as 0: the model refuses a malformed version
/// before a handler sees it, so this only keeps the ordering total.
pub fn version_key(version: &str) -> (u32, u32, u32) {
    let mut components = version.split('.').map(|part| part.parse::<u32>().unwrap_or(0));
    (
        components.next().unwrap_or(0),
        components.next().unwrap_or(0),
        components.next().unwrap_or(0),
    )
}

/// How long after `ImportHubContent` the clock owes the imported version its
/// `Importing` -> `Available` transition.
///
/// `HubContentStatus` models `Importing` as well as `Available`, so an import is not
/// complete at the call that starts it: a caller that describes the version straight away
/// still observes `Importing`, and one that looks again observes `Available`. The span is
/// the emulator's own compressed one — the same one the hub it is imported into takes to
/// come into service ([`HUB_IN_SERVICE_AFTER`]) — and it is never zero.
pub const HUB_CONTENT_AVAILABLE_AFTER: Duration = HUB_IN_SERVICE_AFTER;

/// The `HubContentStatus` member an import is in while the clock has not finished it.
pub const HUB_CONTENT_STATUS_IMPORTING: &str = "Importing";

/// The `HubContentStatus` member a stored content version settles in: the terminal status
/// of a version whose import is done, and the status a version that imports nothing (a
/// reference to content another hub holds) is written in.
pub const HUB_CONTENT_STATUS_AVAILABLE: &str = "Available";

/// The `HubContentVersion` the FIRST version of a content takes when the import names
/// none: the lowest version the modelled `^\d{1,4}.\d{1,4}.\d{1,4}$` form spells for a
/// released revision.
pub const HUB_CONTENT_FIRST_VERSION: &str = "1.0.0";

/// The `HubContentType` member a MODEL carries
/// (`smithy_query(query="shape",shape="HubContentType")`), which is the one content type
/// `SageMakerPublicHubContentArn`'s pattern spells and so the only kind of content a
/// reference can point at.
pub const HUB_CONTENT_TYPE_MODEL: &str = "Model";

/// The `HubContentType` member a content REFERENCING a model in another hub carries — what
/// `CreateHubContentReference` records and `DeleteHubContentReference` releases, that
/// member's own doc naming it "the only supported type of hub content reference".
pub const HUB_CONTENT_TYPE_MODEL_REFERENCE: &str = "ModelReference";

/// The `HubContentSupportStatus` member content the service still serves carries
/// (`smithy_query(query="shape",shape="HubContentSupportStatus")`: `Deprecated`,
/// `Restricted`, `Supported`).
pub const HUB_CONTENT_SUPPORT_STATUS_SUPPORTED: &str = "Supported";

/// The MAJOR revision a content type's hub content DOCUMENT schema has reached, for the
/// content types whose schema has not moved past it.
///
/// `DocumentSchemaVersion` is "the version of the hub content schema to import", and the only
/// bound this service publishes on it is the modelled dotted form (`@length 5..14`,
/// `^\d{1,4}.\d{1,4}.\d{1,4}$`): a document declaring a revision of a schema the service has
/// is validated against it, so a version within the form is accepted for a content type whose
/// document schema has reached that major revision, however far the minor and patch
/// components have moved. A content type whose schema has NOT reached the major revision a
/// request declares has no validator for it, which is the refusal
/// ([`document_validator_missing`]) and why that refusal names BOTH the content type and the
/// version. Recorded wire behaviour shows one such type — a notebook document declaring a
/// second major revision is refused while the same content at the first is accepted — while a
/// JSON document at a second major revision and a dataset document at the dataset schema's own
/// (fifth) major revision are both accepted, so a type this table does not name has a schema
/// at every revision the modelled form spells.
const HUB_CONTENT_DOCUMENT_SCHEMA_REVISION: &[(&str, u32)] = &[("Notebook", 1)];

/// The major revision `content_type`'s document schema has reached, or `None` for a content
/// type whose schema this service has at every revision the modelled form spells
/// ([`HUB_CONTENT_DOCUMENT_SCHEMA_REVISION`]).
#[must_use]
pub fn hub_content_document_schema_revision(content_type: &str) -> Option<u32> {
    HUB_CONTENT_DOCUMENT_SCHEMA_REVISION
        .iter()
        .find(|(named_type, _)| *named_type == content_type)
        .map(|(_, revision)| *revision)
}

/// Whether this service has a document validator for `content_type` at `schema_version` —
/// i.e. whether that content type's document schema has reached the major revision the
/// version names ([`HUB_CONTENT_DOCUMENT_SCHEMA_REVISION`]).
#[must_use]
pub fn hub_content_document_validator(content_type: &str, schema_version: &str) -> bool {
    let (major, _, _) = version_key(schema_version);
    hub_content_document_schema_revision(content_type).is_none_or(|reached| major <= reached)
}

/// How an import naming a (`HubContentType`, `DocumentSchemaVersion`) pair with no
/// registered validator is refused: the entity that is missing, then the pair the request
/// named, both verbatim as sent.
pub fn document_validator_missing(content_type: &str, schema_version: &str) -> String {
    format!(
        "Document validator does not exist for content type {content_type} with version \
         {schema_version}."
    )
}

/// The largest value one dotted component of a `HubContentVersion` can hold, from the
/// member's own `^\d{1,4}.\d{1,4}.\d{1,4}$` pattern: four digits.
const HUB_CONTENT_VERSION_COMPONENT_MAX: u32 = 9_999;

/// The most dependencies one content version reports, i.e. the modelled
/// `HubContentDependencyList`'s own `@length` ceiling (`len 0..50`).
pub const HUB_CONTENT_DEPENDENCY_MAX: usize = 50;

/// The `HubContentVersion` an import that names none takes when the hub already holds
/// `greatest`, the greatest version of that content: the next revision above it.
///
/// AWS documents no default for the member, so the emulator mints the next version in the
/// modelled dotted form, carrying into the component above when one is at its four-digit
/// ceiling, so every import of the same content is ordered above the versions before it.
/// A content whose every component is already at that ceiling has no next version and
/// keeps `greatest`, which the writer then refuses as the version already held.
pub fn next_hub_content_version(greatest: &str) -> String {
    let (major, minor, patch) = version_key(greatest);
    let (major, minor, patch) = if patch < HUB_CONTENT_VERSION_COMPONENT_MAX {
        (major, minor, patch + 1)
    } else if minor < HUB_CONTENT_VERSION_COMPONENT_MAX {
        (major, minor + 1, 0)
    } else if major < HUB_CONTENT_VERSION_COMPONENT_MAX {
        (major + 1, 0, 0)
    } else {
        (major, minor, patch)
    };
    format!("{major}.{minor}.{patch}")
}

/// The member of a hub content document that declares the content's dependencies.
///
/// The document "describes information about the hub content such as type, associated
/// containers, scripts, and more" (`HubContentDocument`), and the dependencies a reader
/// reports are "the location of any dependencies that the hub content has, such as
/// scripts, model artifacts, datasets, or notebooks"
/// (`DescribeHubContent$HubContentDependencies`) — i.e. what the document declares under
/// this member, each entry carrying the two members the modelled `HubContentDependency`
/// has.
pub const DOCUMENT_DEPENDENCIES: &str = "Dependencies";

/// The dependencies `document` declares, as `DescribeHubContent` reports them.
///
/// Read out of the stored document rather than from anything the request said separately:
/// the document is the one place the content's dependencies are stated, so a reader cannot
/// report a location the imported document does not carry. A document that is not an
/// object, or that declares no [`DOCUMENT_DEPENDENCIES`] list, has none; an entry that
/// names neither path is not a location and is left out; and no more than the modelled
/// [`HUB_CONTENT_DEPENDENCY_MAX`] are reported.
pub fn hub_content_dependencies(document: &str) -> Vec<HubContentDependency> {
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(document) else {
        return Vec::new();
    };
    let Some(declared) = parsed.get(DOCUMENT_DEPENDENCIES).and_then(|member| member.as_array())
    else {
        return Vec::new();
    };
    declared
        .iter()
        .map(|entry| HubContentDependency {
            dependency_origin_path: entry
                .get("DependencyOriginPath")
                .and_then(|path| path.as_str())
                .map(str::to_string),
            dependency_copy_path: entry
                .get("DependencyCopyPath")
                .and_then(|path| path.as_str())
                .map(str::to_string),
        })
        .filter(|dependency| {
            dependency.dependency_origin_path.is_some() || dependency.dependency_copy_path.is_some()
        })
        .take(HUB_CONTENT_DEPENDENCY_MAX)
        .collect()
}

/// How a write that would add a content version a hub already holds is refused, carried
/// on the modelled `ResourceInUse`: the version that collided, which is what identifies
/// the record already there once the hub, the type and the name are the request's own.
pub fn hub_content_version_in_use(version: &str) -> String {
    format!("Hub content with version {version} already exists.")
}

/// How a write that names a `HubContentVersion` ordering BELOW the greatest version the
/// hub already holds of that content is refused.
///
/// A content's versions only move forward: `HubContentVersion` is "the version of the hub
/// content to import", and an import that names a version below the content's current
/// revision would insert a revision behind the one the hub already serves. Recorded wire
/// behaviour refuses it as a `ValidationException`, and the sentence is fixed text that
/// carries nothing from the request.
pub const HUB_CONTENT_VERSION_BELOW_LATEST: &str =
    "You cannot import hub content with a version smaller than the latest version.";

/// The members `UpdateHubContent` changes, in the order the service lists them when a
/// request carries none of them ([`hub_content_update_incomplete`]).
///
/// The operation's own doc says "in addition to the required request fields, specify at
/// least one of the following fields to update", and these are those fields
/// (`smithy_query(query="operation",operation="UpdateHubContent")`): everything in the
/// input beside the four members that NAME the version.
pub const HUB_CONTENT_UPDATABLE_MEMBERS: [&str; 5] = [
    "HubContentDisplayName",
    "HubContentDescription",
    "HubContentMarkdown",
    "HubContentSearchKeywords",
    "SupportStatus",
];

/// How an update that carries none of the members it could change is refused: the request
/// is incomplete, and the fields one of which it must carry are
/// [`HUB_CONTENT_UPDATABLE_MEMBERS`]. Fixed text, carrying nothing from the request.
pub fn hub_content_update_incomplete() -> String {
    let (last, leading) = HUB_CONTENT_UPDATABLE_MEMBERS
        .split_last()
        .expect("the updatable members are a non-empty list");
    format!(
        "Update request is incomplete. You must provide a value for at least one of the \
         following fields: {}, or {last}.",
        leading.join(", ")
    )
}

/// How an operation that works on a REFERENCE refuses a `HubContentType` that is not one:
/// the fact is about the value the request PROVIDED, so the sentence states that value's
/// kind rather than anything about what the hub holds.
///
/// `HubContentType`'s own doc on `DeleteHubContentReference` says "the only supported type
/// of hub content reference to delete is ModelReference"
/// ([`HUB_CONTENT_TYPE_MODEL_REFERENCE`]), so a request naming any other member addresses
/// content the reference operations do not work on — the content family's own operations
/// (`DeleteHubContent`) are the ones that address it — whatever the hub holds under the name
/// beside it. Fixed text, carrying nothing from the request.
pub const HUB_CONTENT_TYPE_NOT_A_REFERENCE: &str =
    "Provided HubContentType is not a Reference type.";

/// How the tag operations refuse a `ResourceArn` that names hub content in a form they do
/// not address — an ARN of one VERSION of a content ([`hub_content_arn`]) rather than of
/// the content itself ([`hub_content_arn_of_name`]).
///
/// Tags belong to the hub CONTENT, so the ARN a tag operation takes is the content's own,
/// the one `CreateHubContentReference` answers; recorded wire behaviour refuses an ARN that
/// carries a version segment as a malformed hub-content ARN rather than answering the
/// version's tags. Fixed text, carrying nothing from the request.
pub const INVALID_HUB_CONTENT_ARN: &str = "Invalid SageMaker Hub Content ARN provided";

/// Whether `resource_path` — the part of a hub-content ARN after its `hub-content/` kind
/// segment — names one CONTENT, i.e. carries exactly `<hub>/<type>/<name>` and no version.
#[must_use]
pub fn hub_content_arn_names_a_content(resource_path: &str) -> bool {
    resource_path.split('/').count() == 3
}

/// The stored hub content version the CONTENT ARN `arn` addresses
/// ([`hub_content_arn_of_name`]): the content's current revision, since the store is keyed
/// by the parsed version ascending and a tag set belongs to the content rather than to one
/// revision of it.
///
/// Takes the store's map rather than the state struct, so the tag accessors reach it beside
/// their own borrows of the other stores.
pub fn hub_content_of_arn<'contents>(
    contents: &'contents BTreeMap<HubContentKey, HubContent>,
    arn: &str,
) -> Option<&'contents HubContent> {
    contents
        .values()
        .rfind(|content| unversioned_hub_content_arn(content) == Some(arn))
}

/// The KEY of the stored hub content version the ARN `arn` addresses, in EITHER form a caller
/// holds one in: the CONTENT's own ARN ([`hub_content_arn_of_name`], which a reference answers
/// and the tag operations address) and the VERSIONED ARN an import answered
/// ([`hub_content_arn`]) alike.
///
/// A caller that holds an ARN of one of its contents holds one of those two spellings and
/// addresses the same content with it, so a reference to a hub content — a job's own
/// `DatasetArn`, say — resolves whichever it was given. The content's CURRENT revision is the
/// one addressed by the unversioned form, since the store is keyed by the parsed version
/// ascending.
///
/// The key rather than the record, so one lookup serves a reader and a writer alike.
#[must_use]
pub fn hub_content_key_of_arn(
    contents: &BTreeMap<HubContentKey, HubContent>,
    arn: &str,
) -> Option<HubContentKey> {
    contents
        .iter()
        .rfind(|(_, content)| {
            content.arn == arn || unversioned_hub_content_arn(content) == Some(arn)
        })
        .map(|(key, _)| key.clone())
}

/// The tag list of the hub content [`hub_content_of_arn`] resolves, to add to or remove
/// from.
///
/// Resolves the record's KEY first and reaches for the record itself after, so one mutable
/// borrow of the store answers the lookup.
pub fn hub_content_tags_mut<'contents>(
    contents: &'contents mut BTreeMap<HubContentKey, HubContent>,
    arn: &str,
) -> Option<&'contents mut Vec<Tag>> {
    let key = contents
        .iter()
        .rfind(|(_, content)| unversioned_hub_content_arn(content) == Some(arn))
        .map(|(key, _)| key.clone())?;
    contents.get_mut(&key).map(|content| &mut content.tags)
}

/// Every hub content that carries at least one tag, as `(CONTENT ARN, tags)`.
///
/// Keyed by the ARN a tag operation addresses the content by
/// ([`hub_content_arn_of_name`]) rather than by one version's, and carrying the tag set of
/// the revision [`hub_content_of_arn`] resolves — the content's current one — so the tags
/// this answers for an ARN are the tags `ListTags` reports for it.
///
/// Takes the store's map rather than the state struct, for the reason
/// [`hub_content_of_arn`] does.
pub fn tagged_hub_contents(
    contents: &BTreeMap<HubContentKey, HubContent>,
) -> Vec<(String, Vec<Tag>)> {
    // Keyed by the content's ARN and written in the store's own ascending order, so the
    // CURRENT revision's tag set is the one each ARN ends up carrying.
    let mut held: BTreeMap<String, Vec<Tag>> = BTreeMap::new();
    for content in contents.values() {
        if let Some(arn) = unversioned_hub_content_arn(content) {
            held.insert(arn.to_string(), content.tags.clone());
        }
    }
    held.into_iter().filter(|(_, tags)| !tags.is_empty()).collect()
}

/// `content`'s own ARN with its version segment cut off — the ARN of the CONTENT rather
/// than of this one version of it ([`hub_content_arn_of_name`]) — or `None` when the
/// record's ARN does not end in this version.
fn unversioned_hub_content_arn(content: &HubContent) -> Option<&str> {
    content
        .arn
        .strip_suffix(&content.version)?
        .strip_suffix('/')
}

/// How an operation that cannot resolve the hub content a request names states it: the
/// entity, what the request named it by, and `does not exist.` — the sentence the hub
/// family words its own missing resource with ([`hub_not_found`]), over the content.
///
/// The sentence names the CONTENT, never the version, even where the request pinned one:
/// recorded wire behaviour words the fact over one name of the content alone, so a reader
/// and a delete of one version answer the same sentence a reader of the content answers.
///
/// `content_name` is what the answering operation is recorded naming the content BY: its
/// `HubContentName` for the operations of the content family, and the content's fully
/// qualified ARN ([`addressed_hub_content_arn`]) where the recorded refusal carries that
/// instead.
pub fn hub_content_not_found(content_name: &str) -> String {
    format!("Hub content with name {content_name} does not exist.")
}

/// The ARN naming the hub content a request addresses, under the account that OWNS the hub
/// it names: [`hub_content_arn_of_name`] for a hub of this account, and the same form under
/// the `aws` account segment ([`PUBLIC_HUB_ACCOUNT`]) for the hub Amazon Web Services
/// publishes, whose content belongs to no account of this emulator
/// ([`public_hub_content_arn`]).
///
/// Composed from the three members that IDENTIFY a hub content — the hub, the
/// `HubContentType` and the `HubContentName` — and the Region the request signed for, so it
/// names the content whether or not the hub holds anything under it. That is what lets a
/// refusal name content that is not there, which a lookup of the stored record cannot: a
/// record that is absent carries no ARN to report.
#[must_use]
pub fn addressed_hub_content_arn(
    region: &str,
    hub_name: &str,
    content_type: &str,
    content_name: &str,
) -> String {
    if is_public_hub(hub_name) {
        return format!(
            "arn:aws:{ARN_SERVICE}:{region}:{PUBLIC_HUB_ACCOUNT}:{HUB_CONTENT_KIND}/\
             {hub_name}/{content_type}/{content_name}"
        );
    }
    hub_content_arn_of_name(region, hub_name, content_type, content_name)
}

impl HubContent {
    /// Materialise the `Importing` -> `Available` transition the clock already owes this
    /// version.
    ///
    /// The one write a reporting operation may make: the transition was due at
    /// [`HubContent::available_at`] whether or not anybody read the version, so the
    /// observer makes no difference to the result. `last_modified_time` moves to the
    /// instant the transition was due, not to "now", so the value is stable across later
    /// reads.
    ///
    /// Answers whether the transition happened on this call, so the caller can record it.
    pub fn settle_status(&mut self, now: SystemTime) -> bool {
        if self.status == HUB_CONTENT_STATUS_IMPORTING && now >= self.available_at {
            self.status = HUB_CONTENT_STATUS_AVAILABLE.to_string();
            self.last_modified_time = self.available_at;
            return true;
        }
        false
    }
}

impl ComAmazonawsSagemakerSagemakerState {
    /// Every stored version of ONE hub content — the hub, the `HubContentType` and the
    /// `HubContentName` that identify it — ordered by version ascending, as the store
    /// keys them.
    ///
    /// The one place the version set of a content is resolved, so the writer that mints the
    /// next version and the readers that report the latest one cannot disagree about which
    /// records belong to one content.
    pub fn hub_content_versions(
        &self,
        hub_name: &str,
        content_type: &str,
        content_name: &str,
    ) -> Vec<&HubContent> {
        self.hub_contents
            .iter()
            .filter(|(key, _)| {
                key.hub_name == hub_name
                    && key.hub_content_type == content_type
                    && key.hub_content_name == content_name
            })
            .map(|(_, content)| content)
            .collect()
    }

    /// ONE stored version of one hub content — the hub, the `HubContentType`, the
    /// `HubContentName` and the `HubContentVersion` that together name it — to modify in
    /// place.
    ///
    /// Resolves the record's KEY first and reaches for the record after, so one mutable
    /// borrow of the store answers the lookup. The four members are the ones every
    /// hub-content operation that addresses a single version requires, so a write and a
    /// read of those members reach the same record.
    pub fn hub_content_version_mut(
        &mut self,
        hub_name: &str,
        content_type: &str,
        content_name: &str,
        version: &str,
    ) -> Option<&mut HubContent> {
        let key = self
            .hub_contents
            .keys()
            .find(|key| {
                key.hub_name == hub_name
                    && key.hub_content_type == content_type
                    && key.hub_content_name == content_name
                    && key.version_text == version
            })
            .cloned()?;
        self.hub_contents.get_mut(&key)
    }

    /// Materialise the `Importing` -> `Available` transition the clock owes every stored
    /// content version, and answer the ARNs that moved.
    ///
    /// Every reader of the hub-content store settles through this one pass, so a listing
    /// and a describe at the same instant report the same status.
    pub fn settle_hub_contents(&mut self, now: SystemTime) -> Vec<String> {
        let mut settled = Vec::new();
        for content in self.hub_contents.values_mut() {
            if content.settle_status(now) {
                settled.push(content.arn.clone());
            }
        }
        settled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a document validator exists for a content type at every major revision its
    /// document schema has reached, so a version within the modelled dotted form is validated
    /// unless it names a major revision beyond that content type's schema.
    #[test]
    fn a_document_validator_covers_every_revision_a_schema_reached() {
        // Rows differ along the content type (every member of the modelled `HubContentType`
        // enum, `smithy_query(query="shape",shape="HubContentType")`) and along the version
        // asked for: the first revision, later minor and patch revisions, higher major
        // revisions, and both ends of the modelled four-digit range. Only the notebook
        // document schema is one recorded wire behaviour shows a revision for, so only its
        // rows above that revision have no validator.
        let cases: [(&str, &str, bool); 16] = [
            ("Model", "1.0.0", true),
            ("Model", "1.0.1", true),
            ("Model", "2.0.0", true),
            ("Model", "9999.9999.9999", true),
            ("Notebook", "0.0.1", true),
            ("Notebook", "1.0.0", true),
            ("Notebook", "1.9999.9999", true),
            ("Notebook", "2.0.0", false),
            ("Notebook", "9999.0.0", false),
            ("ModelReference", "1.0.0", true),
            ("ModelReference", "3.2.1", true),
            ("DataSet", "1.0.0", true),
            ("DataSet", "5.0.0", true),
            ("DataSet", "6.0.0", true),
            ("JsonDoc", "0.0.1", true),
            ("JsonDoc", "2.0.0", true),
        ];
        for (content_type, version, expected) in cases {
            assert_eq!(
                hub_content_document_validator(content_type, version),
                expected,
                "case {content_type}/{version}: expected a validator to exist = {expected}"
            );
        }
    }

    /// RULE: the next version above one the hub holds is the next revision in the modelled
    /// dotted form, carrying into the component above at the four-digit ceiling.
    #[test]
    fn the_next_version_is_the_next_revision() {
        // Rows differ along WHICH component is at its ceiling: none, the patch, the patch
        // and the minor, and every one of them — the last having no next version at all.
        let cases = [
            ("1.0.0", "1.0.1"),
            ("1.9.0", "1.9.1"),
            ("1.10.0", "1.10.1"),
            ("0.0.0", "0.0.1"),
            ("1.0.9999", "1.1.0"),
            ("1.9999.9999", "2.0.0"),
            ("9999.9999.9999", "9999.9999.9999"),
        ];
        for (held, expected) in cases {
            let minted = next_hub_content_version(held);
            assert_eq!(
                minted, expected,
                "case {held}: expected the next version {expected}, got {minted}"
            );
            assert!(
                version_key(&minted) >= version_key(held),
                "case {held}: the minted version must not order below the held one, \
                 got {minted}"
            );
        }
    }

    /// RULE: the dependencies a content reports are the ones its document declares, and a
    /// document that declares none has none.
    #[test]
    fn dependencies_are_read_out_of_the_document() {
        let one = r#"{"Dependencies":[{"DependencyOriginPath":"s3://bucket/script.py",
            "DependencyCopyPath":"code/script.py"}]}"#;
        let partial = r#"{"Dependencies":[{"DependencyOriginPath":"s3://bucket/model.tar.gz"},
            {"DependencyCopyPath":"artifacts/"},{"DependencyType":"Script"}]}"#;
        // Rows differ along the shape of the document: no dependencies, one, entries
        // carrying one path or neither, a document that is not an object and one that is
        // not JSON at all.
        let cases: [(&str, &str, usize); 7] = [
            ("empty-object", "{}", 0),
            ("empty-list", r#"{"Dependencies":[]}"#, 0),
            ("one-dependency", one, 1),
            ("partial-entries", partial, 2),
            ("not-an-object", "[]", 0),
            ("not-json", "not a document", 0),
            ("notebook-document", r#"{"Notebook":"intro.ipynb"}"#, 0),
        ];
        for (case, document, expected) in cases {
            let read = hub_content_dependencies(document);
            assert_eq!(
                read.len(),
                expected,
                "case {case}: expected {expected} dependencies, got {read:?}"
            );
        }

        let read = hub_content_dependencies(one);
        assert_eq!(
            read[0].dependency_origin_path.as_deref(),
            Some("s3://bucket/script.py"),
            "case one-dependency: the origin path the document declares, got {read:?}"
        );
        assert_eq!(
            read[0].dependency_copy_path.as_deref(),
            Some("code/script.py"),
            "case one-dependency: the copy path the document declares, got {read:?}"
        );
    }

    /// RULE: no more dependencies are reported than the modelled list holds, whatever the
    /// document declares.
    #[test]
    fn the_reported_dependencies_stay_inside_the_modelled_list() {
        // Rows: under the modelled ceiling, exactly at it, and past it.
        for declared in [
            HUB_CONTENT_DEPENDENCY_MAX - 1,
            HUB_CONTENT_DEPENDENCY_MAX,
            HUB_CONTENT_DEPENDENCY_MAX + 1,
        ] {
            let entries: Vec<String> = (0..declared)
                .map(|index| format!(r#"{{"DependencyOriginPath":"s3://bucket/{index}"}}"#))
                .collect();
            let document = format!(r#"{{"Dependencies":[{}]}}"#, entries.join(","));
            let read = hub_content_dependencies(&document);
            assert_eq!(
                read.len(),
                declared.min(HUB_CONTENT_DEPENDENCY_MAX),
                "case {declared} declared: expected at most {HUB_CONTENT_DEPENDENCY_MAX} \
                 reported, got {}",
                read.len()
            );
        }
    }

    /// RULE: the ARN naming the hub content a request addresses carries the Region the
    /// request signed for, the account that OWNS the addressed hub — the literal `aws` for
    /// the hub Amazon Web Services publishes, this account otherwise — and the hub, the
    /// content type and the content name the request named, in that order and with no
    /// version segment.
    #[test]
    fn the_addressed_content_arn_names_the_owner_of_the_hub() {
        let account = ::emulator_server::EMULATOR_ACCOUNT_ID;
        // Rows differ along what the rule generalises over: the owner of the addressed hub
        // (the published catalogue's and this account's), the Region signed for, the
        // `HubContentType` member named (every member of the modelled enum,
        // `smithy_query(query="shape",shape="HubContentType")`) and the content name.
        let cases: [(&str, &str, &str, &str, String); 7] = [
            (
                "the published catalogue, a model",
                "us-west-2",
                PUBLIC_HUB_NAME,
                "Model",
                format!("arn:aws:sagemaker:us-west-2:aws:hub-content/{PUBLIC_HUB_NAME}/Model/probe"),
            ),
            (
                "the published catalogue, another Region",
                "eu-central-1",
                PUBLIC_HUB_NAME,
                "Notebook",
                format!(
                    "arn:aws:sagemaker:eu-central-1:aws:hub-content/{PUBLIC_HUB_NAME}/Notebook/probe"
                ),
            ),
            (
                "a hub of this account",
                "us-west-2",
                "team-hub",
                "Model",
                format!("arn:aws:sagemaker:us-west-2:{account}:hub-content/team-hub/Model/probe"),
            ),
            (
                "a hub of this account, a reference",
                "us-east-1",
                "team-hub",
                "ModelReference",
                format!(
                    "arn:aws:sagemaker:us-east-1:{account}:hub-content/team-hub/ModelReference/probe"
                ),
            ),
            (
                "a hub of this account, a data set",
                "us-east-1",
                "team-hub",
                "DataSet",
                format!("arn:aws:sagemaker:us-east-1:{account}:hub-content/team-hub/DataSet/probe"),
            ),
            (
                "a hub of this account, a document",
                "us-east-1",
                "team-hub",
                "JsonDoc",
                format!("arn:aws:sagemaker:us-east-1:{account}:hub-content/team-hub/JsonDoc/probe"),
            ),
            (
                "a hub named like the published one, in this account's namespace",
                "us-east-1",
                "SageMakerPublicHubCopy",
                "Model",
                format!(
                    "arn:aws:sagemaker:us-east-1:{account}:hub-content/\
                     SageMakerPublicHubCopy/Model/probe"
                ),
            ),
        ];
        for (case, region, hub_name, content_type, expected) in cases {
            let composed = addressed_hub_content_arn(region, hub_name, content_type, "probe");
            assert_eq!(
                composed, expected,
                "case {case:?}: expected {expected}, got {composed}"
            );
            let resource_path = composed
                .split_once(&format!("{HUB_CONTENT_KIND}/"))
                .map_or("", |(_, path)| path);
            assert!(
                hub_content_arn_names_a_content(resource_path),
                "case {case:?}: the ARN names the content itself and no version, \
                 got {composed}"
            );
        }
    }
}
