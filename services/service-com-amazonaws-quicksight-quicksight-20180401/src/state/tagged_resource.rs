// SPDX-License-Identifier: CC0-1.0

//! The resource a caller-supplied `ResourceArn` names, and the tags stored on it.
//!
//! A tag operation addresses its target by ARN rather than by the `AwsAccountId` and
//! typed-id path labels every other operation of this service takes
//! (`smithy_query(query="operation", operation="ListTagsForResource")`: `ResourceArn` is
//! the one `@httpLabel` of `/resources/{ResourceArn}/tags`), so reading an ARN into the
//! record it names lives here, in one place every tag operation shares: the same string
//! has to resolve to the same record, and be refused the same way, whichever of them
//! took it.
//!
//! Because no tag operation carries an account label, it is the ARN itself that says
//! which account's resource is addressed — the account and the Region it names. So the
//! record is selected by the account field, and the candidate's own stored ARN is then
//! compared in full, the way every other ARN-resolving read of this store works
//! ([`ComAmazonawsQuicksightQuicksight20180401State::data_set_by_arn`]): an ARN that
//! differs anywhere else — another partition, another Region, another service — addresses
//! nothing here.
//!
//! WHICH resources carry tags is what the creates of this service persist: a create whose
//! input has a `Tags` member stores that list on the record it writes, and the tag read
//! reports that very list, so a resource's tags cannot disagree with the tags its create
//! was given. An ARN of this service naming a kind this store holds no record of
//! ([`TaggedResourceKind::Other`]) resolves to no resource at all.

use super::*;

/// The vendor field of this service's own ARNs: the service namespace
/// [`quicksight_arn`] writes into every ARN this store mints.
pub const ARN_SERVICE: &str = "quicksight";

/// The ARN segment of a Q topic, as [`topic_arn`] writes it.
const TOPIC_ARN_SEGMENT: &str = "topic";

/// The ARN segment of a namespace, as [`namespace_arn`] writes it.
const NAMESPACE_ARN_SEGMENT: &str = "namespace";

/// The ARN segment of a user, as [`user_arn`] writes it.
const USER_ARN_SEGMENT: &str = "user";

/// The resource one `ResourceArn` names, as [`parse_tagged_resource`] read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaggedResource<'a> {
    /// The ARN exactly as the caller wrote it: what a refusal names the resource by, and
    /// what a candidate record's own ARN is compared against.
    pub arn: &'a str,
    /// The account the ARN names, which is the account that owns the resource.
    pub aws_account_id: &'a str,
    /// Which kind of resource the ARN's resource portion addresses, and the identifiers
    /// that name it inside the account.
    pub kind: TaggedResourceKind<'a>,
}

/// The kind of resource an ARN's resource portion addresses, with the identifiers that
/// name it inside its account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaggedResourceKind<'a> {
    /// `datasource/<DataSourceId>` — a [`DataSourceRecord`]'s tags.
    DataSource(&'a str),
    /// `dataset/<DataSetId>` — a [`DataSetRecord`]'s tags.
    DataSet(&'a str),
    /// `dashboard/<DashboardId>` — a [`DashboardRecord`]'s tags.
    Dashboard(&'a str),
    /// `theme/<ThemeId>` — a [`ThemeRecord`]'s tags.
    Theme(&'a str),
    /// `folder/<FolderId>` — a [`FolderRecord`]'s tags.
    Folder(&'a str),
    /// `topic/<TopicId>` — a [`TopicRecord`]'s tags.
    Topic(&'a str),
    /// `namespace/<Namespace>` — a [`NamespaceRecord`]'s tags.
    Namespace(&'a str),
    /// `user/<Namespace>/<UserName>` — a [`UserRecord`]'s tags. A user is addressed by
    /// the namespace it lives in and its name there, and that name may itself carry a
    /// `/` (the session name a federated registration adds), so everything after the
    /// namespace is the name.
    User {
        namespace: &'a str,
        user_name: &'a str,
    },
    /// An ARN of this service whose resource portion names something this store holds no
    /// record of — a kind no create of this crate persists yet, or no kind of QuickSight
    /// resource at all. There is nothing to read, so such an ARN addresses no resource.
    Other,
}

/// Read `resource_arn` as the ARN of a resource of this service.
///
/// The six ARN fields come from [`::service_common::arn::parse_of`], the one parse of a
/// caller-supplied ARN, narrowed to this service's vendor namespace — so what counts as
/// an ARN, and whose resource it names, is what every other service of this emulator
/// says. Only the resource PORTION is read here, because its shape is this service's own.
///
/// `None` for a value that is not an ARN of this service at all: a string that is no ARN,
/// or an ARN of another vendor. Such a value names nothing in this service's namespace
/// whatever this store holds, so a caller is told it sent a bad parameter rather than
/// that a resource is missing.
#[must_use]
pub fn parse_tagged_resource(resource_arn: &str) -> Option<TaggedResource<'_>> {
    let arn = ::service_common::arn::parse_of(resource_arn, ARN_SERVICE)?;
    Some(TaggedResource {
        arn: resource_arn,
        aws_account_id: arn.account,
        kind: tagged_resource_kind(arn.resource),
    })
}

/// The kind of resource the resource portion `resource` of an ARN of this service
/// addresses — [`TaggedResourceKind::Other`] when it names none this store holds.
fn tagged_resource_kind(resource: &str) -> TaggedResourceKind<'_> {
    let Some((segment, rest)) = resource.split_once('/') else {
        return TaggedResourceKind::Other;
    };
    match segment {
        DATA_SOURCE_ARN_SEGMENT => TaggedResourceKind::DataSource(rest),
        DATA_SET_ARN_SEGMENT => TaggedResourceKind::DataSet(rest),
        DASHBOARD_ARN_SEGMENT => TaggedResourceKind::Dashboard(rest),
        THEME_ARN_SEGMENT => TaggedResourceKind::Theme(rest),
        FOLDER_ARN_SEGMENT => TaggedResourceKind::Folder(rest),
        TOPIC_ARN_SEGMENT => TaggedResourceKind::Topic(rest),
        NAMESPACE_ARN_SEGMENT => TaggedResourceKind::Namespace(rest),
        USER_ARN_SEGMENT => match rest.split_once('/') {
            Some((namespace, user_name)) => TaggedResourceKind::User {
                namespace,
                user_name,
            },
            // A user is addressed by its namespace AND its name, so a resource portion
            // carrying only one of them names no user.
            None => TaggedResourceKind::Other,
        },
        _ => TaggedResourceKind::Other,
    }
}

impl TaggedResource<'_> {
    /// The resource kind a refusal about this resource names, spelled as this service's
    /// own shape for it is — the same words every other refusal of this crate uses for a
    /// resource of that kind.
    ///
    /// An ARN that addresses no kind this store holds is named by the bare resource kind
    /// ([`RESOURCE`]), as an unresolvable ARN is wherever this service reports one.
    #[must_use]
    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            TaggedResourceKind::DataSource(_) => "DataSource",
            TaggedResourceKind::DataSet(_) => "DataSet",
            TaggedResourceKind::Dashboard(_) => "Dashboard",
            TaggedResourceKind::Theme(_) => "Theme",
            TaggedResourceKind::Folder(_) => "Folder",
            TaggedResourceKind::Topic(_) => "Topic",
            TaggedResourceKind::Namespace(_) => "Namespace",
            TaggedResourceKind::User { .. } => "User",
            TaggedResourceKind::Other => RESOURCE,
        }
    }

    /// The `ExceptionResourceType` a refusal about this resource reports, and `None` for
    /// a kind the model's enum has no member for — a dashboard, a theme, a folder and a
    /// topic among them, so nothing is reported that the enum does not declare.
    /// Source: smithy_query(query="shape", shape="ExceptionResourceType").
    #[must_use]
    pub fn exception_resource_type(&self) -> Option<&'static str> {
        match self.kind {
            TaggedResourceKind::DataSource(_) => Some("DATA_SOURCE"),
            TaggedResourceKind::DataSet(_) => Some("DATA_SET"),
            TaggedResourceKind::Namespace(_) => Some(EXCEPTION_RESOURCE_TYPE_NAMESPACE),
            TaggedResourceKind::User { .. } => Some(EXCEPTION_RESOURCE_TYPE_USER),
            TaggedResourceKind::Dashboard(_)
            | TaggedResourceKind::Theme(_)
            | TaggedResourceKind::Folder(_)
            | TaggedResourceKind::Topic(_)
            | TaggedResourceKind::Other => None,
        }
    }
}

impl ComAmazonawsQuicksightQuicksight20180401State {
    /// The tags stored on the resource a `ResourceArn` named, as
    /// [`parse_tagged_resource`] read it, or `None` when this store holds no such
    /// resource as of `now`.
    ///
    /// One lookup per kind, through the same records every other read of that kind
    /// answers from, so what a tag read reports is the very list the resource's own
    /// create persisted. A resource carrying no tags answers with an EMPTY list — it
    /// exists and has none — which is what separates it from the `None` a resource this
    /// store does not hold earns.
    pub fn tags_of(&self, resource: &TaggedResource<'_>, now: SystemTime) -> Option<&[Tag]> {
        let account = resource.aws_account_id;
        let key = |id: &str| (account.to_string(), id.to_string());
        let names = |candidate: &str| candidate == resource.arn;
        match resource.kind {
            TaggedResourceKind::DataSource(id) => self
                .data_sources
                .get(&key(id))
                .filter(|record| names(&record.arn))
                .map(|record| record.tags.as_slice()),
            TaggedResourceKind::DataSet(id) => self
                .data_sets
                .get(&key(id))
                .filter(|record| names(&record.arn))
                .map(|record| record.tags.as_slice()),
            TaggedResourceKind::Dashboard(id) => self
                .dashboard(account, id)
                .filter(|record| names(&record.arn))
                .map(|record| record.tags.as_slice()),
            TaggedResourceKind::Theme(id) => self
                .themes
                .get(&key(id))
                .filter(|record| names(&record.arn))
                .map(|record| record.tags.as_slice()),
            TaggedResourceKind::Folder(id) => self
                .folder(account, id)
                .filter(|record| names(&record.arn))
                .map(|record| record.tags.as_slice()),
            TaggedResourceKind::Topic(id) => self
                .topics
                .get(&key(id))
                .filter(|record| names(&record.arn))
                .map(|record| record.tags.as_slice()),
            // A namespace is read the way every namespace read of this store reads one:
            // the stored record only until the deletion the clock owes it falls due, and
            // the namespace every account already has even though no create minted it —
            // which nothing ever tagged, so it answers with no tags rather than with a
            // miss.
            TaggedResourceKind::Namespace(name) => self
                .namespace_at(account, name, now)
                .filter(|record| names(&record.arn))
                .map(|record| record.tags.as_slice())
                .or_else(|| (name == DEFAULT_NAMESPACE).then_some(&[][..])),
            TaggedResourceKind::User {
                namespace,
                user_name,
            } => self
                .user(account, namespace, user_name)
                .filter(|record| names(&record.arn))
                .map(|record| record.tags.as_slice()),
            TaggedResourceKind::Other => None,
        }
    }
}
