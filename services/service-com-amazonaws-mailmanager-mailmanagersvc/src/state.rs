// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-mailmanager-mailmanagersvc service.
//!
//! Timestamps are stored as epoch MILLISECONDS (`i64`) and rendered into the modelled
//! `Timestamp` members with [`::aws_smithy_types::DateTime::from_millis`] on the way
//! out. Keeping an integer in the store (rather than a `DateTime`) is what lets
//! [`bump_millis`] guarantee that an update is *observably* later than the create that
//! preceded it even when both land inside one clock tick.

/// Whether the customer managed KMS key a `CreateArchive` names is one this service may
/// encrypt an archive's mail under — the question KMS, which owns keys, answers.
pub mod archive_encryption_key;

/// The value sets an archive filter's enum members are drawn from, and how a filter naming a
/// value outside one is refused.
pub mod archive_filter_values;

/// What a read of ONE archived message reports of it: the `Metadata` of how it reached the
/// archive, and the `Thread` of the conversation it belongs to.
pub mod archived_message;

/// Where the document of one archived message is downloaded from, and what the locator a read
/// publishes for it carries.
pub mod archived_message_download;

/// Mail an Amazon SES surface SENT through a configuration set that archives into one of this
/// account's archives, and the one writer every archived copy is stored through.
pub mod configuration_set_archiving;

/// The SMTP socket an ingress endpoint receives mail on, and the address it publishes as its
/// `ARecord`.
pub mod ingress_plane;

/// The SMTP conversation that socket serves: the wire a sender delivers over.
pub mod ingress_smtp;

/// What one delivered message carries, and the metadata an archived copy of it reports.
pub mod received_message;

/// Which stored resource still names the resource a delete was asked to remove, and how that
/// delete words its refusal.
pub mod resource_references;

/// The role a rule's action assumes: which value is one, and how a value that is not is
/// refused.
pub mod rule_action_role;

/// What the rule set attached to an ingress endpoint does with a message it accepted.
pub mod rule_set_execution;

/// Whether the traffic policy attached to an ingress endpoint admits one recipient.
pub mod traffic_policy_decision;

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ops::types::{
    ArchiveBooleanToEvaluate, ArchiveFilterCondition, ArchiveFilters, ArchiveRetention,
    ArchiveStringToEvaluate, CreateIngressPointInput, ExportStatus, IngressPointAuthConfiguration,
    IngressPointConfiguration, IngressPointPasswordConfiguration, NetworkConfiguration,
    PolicyStatement, PublicNetworkConfiguration, RelayAuthentication, Row, Rule, SearchStatus,
    Tag, TlsAuthConfiguration,
};

/// The two `ArchiveState` values this service's model declares; see
/// `crate::ops::types::ARCHIVE_STATE_VALUES`, which is generated from the model's
/// `ArchiveState` enum.
pub const ARCHIVE_STATE_ACTIVE: &str = "ACTIVE";
/// See [`ARCHIVE_STATE_ACTIVE`]. The model documents it as "The archive has been marked
/// for deletion and will be permanently deleted in 30 days. No further modifications can
/// be made in this state."
pub const ARCHIVE_STATE_PENDING_DELETION: &str = "PENDING_DELETION";

/// How long an archive stays in `PENDING_DELETION` before it is permanently removed.
///
/// This duration is DOCUMENTED, not chosen: the model's `DeleteArchive` documentation
/// states "The archive and all of its contents will be permanently deleted 30 days after
/// entering the pending deletion state, regardless of the configured retention period",
/// and `Archive$ArchiveState` repeats "will be permanently deleted in 30 days".
pub const PENDING_DELETION_WINDOW_MILLIS: i64 = 30 * 24 * 60 * 60 * 1000;

/// The prefix every `ArchiveId` this service mints carries.
///
/// The identifier an archive is created as is modelled by TWO shapes: `ArchiveIdString`
/// (`@length 1..66`, no pattern), which `CreateArchive` returns it through, and the
/// tighter `ArchiveId` (`@length 3..66`, `@pattern ^a-[\w]{1,64}$`), which every
/// archive-scoped job operation accepts it through. The constrained one is authoritative
/// about the lexical form of the identifier space, so a minted id carries this prefix and
/// a body of word characters: the value handed out is then accepted by every operation
/// that takes it back.
pub const ARCHIVE_ID_PREFIX: &str = "a-";

/// The prefix every `RuleSetId` this service mints carries.
///
/// RECORDED behaviour, not modelled: `RuleSetId` is constrained only by `@length 1..100`
/// (`smithy_query(query="shape",shape="RuleSetId")` declares no `@pattern`), so the form is the
/// service's rather than the model's — and every recording of the real service returns a rule-set
/// id as this resource kind's own type prefix followed by freshly generated lower-case
/// alphanumerics (behavioral corpus `simparity-behavioral-aws-v1`, e.g. check
/// `mailmanager.closed-ingress-point-refuses-smtp-until-reopened`, which takes the id back as
/// `rs-[a-z0-9]+`). The prefix is fixed text decided by the resource KIND; the body after it is
/// minted per resource ([`mint_id`]).
pub const RULE_SET_ID_PREFIX: &str = "rs-";

/// The prefix every `TrafficPolicyId` this service mints carries; see [`RULE_SET_ID_PREFIX`] for
/// where the form comes from (`TrafficPolicyId` is likewise `@length 1..100` with no `@pattern`).
pub const TRAFFIC_POLICY_ID_PREFIX: &str = "tp-";

/// The prefix every `IngressPointId` this service mints carries; see [`RULE_SET_ID_PREFIX`] for
/// where the form comes from (`IngressPointId` is likewise `@length 1..100` with no `@pattern`).
pub const INGRESS_POINT_ID_PREFIX: &str = "inp-";

/// The `RetentionPeriod` an archive created without a `Retention` is retained for.
///
/// The model declares no `@default` for `CreateArchiveRequest$Retention` yet makes
/// `GetArchiveResponse$Retention` **required**, so the service applies one: `SIX_MONTHS`,
/// which is the period a read reports for an archive whose create named none — recorded
/// behaviour, read from the `GetArchive` answer for such an archive in the wire corpus
/// `simparity-wire-aws-v1`. An explicit `Retention` is stored as submitted and this value is
/// never substituted for it.
pub const DEFAULT_RETENTION_PERIOD: &str = "SIX_MONTHS";

/// The region an ARN carries when the request names none; `::engine::emulator_arn`
/// documents `us-east-1` as the emulator default.
pub const DEFAULT_REGION: &str = "us-east-1";

/// The most address lists this emulator keeps, i.e. its per-account address-list quota.
///
/// `CreateAddressList` models `ServiceQuotaExceededException` ("Occurs when an operation
/// exceeds a predefined service quota or limit") precisely because the real service caps
/// the resource. The model does not state the number, so this value is CHOSEN on the same
/// reasoning as [`MAX_ARCHIVES`]: large enough that ordinary use never reaches it, small
/// enough that a caller cannot grow the process's memory without limit. It bounds the
/// whole address-list side of the store: `address_list_names` holds one entry per live
/// address list, and `address_list_idempotency` is only written on a create that
/// succeeded.
pub const MAX_ADDRESS_LISTS: usize = 100;

/// The most archives this emulator keeps, i.e. its per-account archive quota.
///
/// `CreateArchive` is the only operation that grows this service's store, and it models
/// `ServiceQuotaExceededException` ("Occurs when an operation exceeds a predefined service
/// quota or limit") precisely because the real service caps the resource. The model does
/// not state the number, so this value is CHOSEN: it is large enough that ordinary use
/// never reaches it and small enough that a caller cannot grow the process's memory
/// without limit. It bounds the whole store, not just `archives`: `archive_names` holds
/// one entry per live archive, and `idempotency` is only written on a create that
/// succeeded, so neither can exceed this count, and `purge_permanently_deleted`'s walk is
/// bounded by it too.
pub const MAX_ARCHIVES: usize = 100;

/// The most tags one taggable resource of this service carries.
///
/// This number is MODELLED, not chosen: the tag set of a resource is reported through
/// `ListTagsForResourceResponse$Tags`, a **required** `TagList` of `@length 0..200`
/// (`smithy_query(query="shape",shape="TagList")`), so a resource that held more tags than
/// that could not be described by the read at all. A tag write that would take a resource past
/// it is refused with the modelled `ServiceQuotaExceededException` ("Occurs when an operation
/// exceeds a predefined service quota or limit"), which `TagResource` declares.
pub const MAX_TAGS_PER_RESOURCE: usize = 200;

/// One stored email archive. The single source of truth for every archive operation:
/// `CreateArchive` writes it, `GetArchive`/`ListArchives` read it back, and
/// `UpdateArchive`/`DeleteArchive` mutate it in place.
#[derive(Debug, Clone)]
pub struct ArchiveRecord {
    pub archive_id: String,
    pub archive_name: String,
    pub archive_arn: String,
    /// `ARCHIVE_STATE_ACTIVE` or `ARCHIVE_STATE_PENDING_DELETION`.
    pub archive_state: String,
    pub retention: ArchiveRetention,
    pub kms_key_arn: Option<String>,
    pub created_at_millis: i64,
    pub last_updated_at_millis: i64,
    pub tags: Vec<Tag>,
    /// When the archive becomes permanently deleted, set by `DeleteArchive` to
    /// [`PENDING_DELETION_WINDOW_MILLIS`] after the call. `None` while the archive is
    /// `ACTIVE`.
    pub pending_deletion_at_millis: Option<i64>,
}

/// How an archive-scoped job operation (an archive search, an archive export) words the
/// refusal of an `ArchiveId` that resolves to no stored archive.
///
/// The text is entirely fixed and echoes no id back — a job operation states that the
/// archive it was asked about is not there, not which value it was handed. Carried by the
/// modelled `ResourceNotFoundException` ("Occurs when a requested resource is not found")
/// at [`ARCHIVE_JOB_LOOKUP_STATUS`].
pub const ARCHIVE_NOT_FOUND: &str = "Archive not found.";

/// The HTTP status an archive-scoped job operation answers an `ArchiveId` it cannot resolve
/// with.
///
/// These operations classify an archive that is not there as a fault in the REQUEST, so the
/// status line is the one a caller-input failure carries even though the error shape it
/// carries is modelled `@httpError 404`: the error code names the condition, the status says
/// whose fault it is — the same reading this service applies to an address-list lookup (see
/// [`ADDRESS_LIST_LOOKUP_STATUS`]). Returned through
/// `crate::scaffolded::Scaffolded::modeled_with_status`, which keeps the modelled shape, its
/// `Message` member and its wire error code and changes only the status.
pub const ARCHIVE_JOB_LOOKUP_STATUS: u16 = 400;

/// How an archive RESOURCE operation (`GetArchive`, `UpdateArchive`, `DeleteArchive`)
/// words the refusal of an `ArchiveId` that resolves to no stored archive.
///
/// The fixed text is "Archive " followed by " not found." and the one variable part is the
/// id the request named, copied verbatim — the same answer whichever of the three did the
/// resolving. A job operation states the condition without the id instead; see
/// [`ARCHIVE_NOT_FOUND`].
pub fn archive_not_found_message(archive_id: &str) -> String {
    format!("Archive {archive_id} not found.")
}

/// How an archive RESOURCE operation (`UpdateArchive`) words the refusal of an archive that
/// is stored but is not [`ARCHIVE_STATE_ACTIVE`].
///
/// An archive in `PENDING_DELETION` is "marked for deletion ... No further modifications can
/// be made in this state" (the model's `Archive$ArchiveState`), so it takes no change to its
/// attributes. The text is entirely fixed and names neither the id the request carried nor the
/// state the archive is in, and it is carried by the modelled `ValidationException`
/// (`@httpError 400`) — the recorded wire answer for this refusal.
///
/// The archive-scoped JOB operations state the same condition in their own words
/// ([`ARCHIVE_JOB_NOT_ACTIVE`]), the way the two families word the LOOKUP miss differently
/// too ([`archive_not_found_message`] against [`ARCHIVE_NOT_FOUND`]): one sentence per
/// surface, each as that surface states it.
pub const ARCHIVE_NOT_ACTIVE: &str = "Archive is not Active";

/// How an archive-scoped JOB operation (an archive search, an archive export) words the
/// refusal of an archive that is stored but is not [`ARCHIVE_STATE_ACTIVE`].
///
/// One condition, one sentence per surface: an archive in `PENDING_DELETION` neither starts
/// nor reports an archive-scoped job, and the job surface states that as a complete sentence
/// — the same surface that states the lookup miss as [`ARCHIVE_NOT_FOUND`] where the resource
/// operations spell the id out. The text is entirely fixed and names neither the id the
/// request carried nor the state the archive is in, and it is carried by the modelled
/// `ValidationException` (`@httpError 400`).
pub const ARCHIVE_JOB_NOT_ACTIVE: &str = "Archive is not active.";

/// Why an archive-scoped job operation (an archive search or an archive export) refuses
/// the `ArchiveId` it was handed; see
/// [`ComAmazonawsMailmanagerMailmanagersvcState::check_archive_for_job`]. Each operation
/// models its own error enum, so the resolution is shared here and the wording of the
/// refusal is built by the handler out of [`ARCHIVE_NOT_FOUND`] and
/// [`ARCHIVE_JOB_NOT_ACTIVE`], the job surface's own two sentences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveJobRefusal {
    /// No archive of that id is stored.
    NotFound,
    /// An archive of that id is stored, but it is not [`ARCHIVE_STATE_ACTIVE`].
    NotActive,
}

/// One stored address list: "a list of emails and domains that are used in MailManager
/// Ingress endpoints and Rules for email management" (the model's `AddressList` doc).
///
/// The single source of truth for every address-list operation: `CreateAddressList` writes
/// it and `GetAddressList` reads it back, and the member operations
/// (`RegisterMemberToAddressList`, `GetMemberOfAddressList`, `ListMembersOfAddressList`)
/// read and write [`Self::members`]. The model declares no status member for an address
/// list, so a created one is immediately usable — there is no transition for the clock to
/// owe.
#[derive(Debug, Clone)]
pub struct AddressListRecord {
    pub address_list_id: String,
    pub address_list_name: String,
    pub address_list_arn: String,
    pub created_at_millis: i64,
    pub last_updated_at_millis: i64,
    pub tags: Vec<Tag>,
    /// The addresses that are members of this list: each stored address
    /// ([`member_address_key`]) against the instant it was added, which is the
    /// `CreatedTimestamp` a member read reports.
    ///
    /// A `BTreeMap`, so one address is one member however often it is registered,
    /// `ListMembersOfAddressList` walks the members in one stable order, and a continuation
    /// token can name the address to resume at. Bounded by [`MAX_ADDRESS_LIST_MEMBERS`].
    /// The membership lives INSIDE the list record, so deleting the list takes it along.
    pub members: BTreeMap<String, i64>,
}

/// The most members this emulator keeps in one address list, i.e. its per-list membership
/// quota.
///
/// `RegisterMemberToAddressList` models `ServiceQuotaExceededException` ("Occurs when an
/// operation exceeds a predefined service quota or limit") precisely because the real
/// service caps a list's membership. The model does not state the number, so this value is
/// CHOSEN on the same reasoning as [`MAX_ADDRESS_LISTS`]: an `Address` is at most 320
/// bytes, so [`MAX_ADDRESS_LISTS`] lists of this many members bound the addresses this
/// process holds to tens of megabytes, while leaving ordinary use far from the ceiling.
pub const MAX_ADDRESS_LIST_MEMBERS: usize = 1_000;

/// The key an address-list member is stored and looked up under: the address with its
/// DOMAIN folded to lower case and its local part left exactly as the caller spelled it.
///
/// A domain is a DNS name, which is compared without regard to case, while the local part
/// of an address is not — so `user@Example.COM` and `user@example.com` name ONE member,
/// while `User@example.com` and `user@example.com` name two. A value that is a bare domain
/// has no local part at all, so it folds whole.
///
/// The reading is the workspace's one (`::service_common::ses_identities::identity_key`),
/// which the SES surfaces key their email identities by: these are the same mail addresses
/// under the same rule, so there is one answer here to what folds and what does not.
pub fn member_address_key(address: &str) -> String {
    ::service_common::ses_identities::identity_key(address)
}

/// Whether `address` is a value an address list can hold.
///
/// `SavedAddress$Address` is "The email or domain that constitutes the address", so either
/// an email address or a bare domain name; the form of each is the workspace's one reading
/// (`::service_common::email_address`). `Address` is modelled only as a 3..320 string, so
/// the boundary validator admits any text of that length and reading the form is the
/// handler's job: a value that is neither names no mailbox and no domain.
pub fn is_registrable_address(address: &str) -> bool {
    ::service_common::email_address::is_email_address(address)
        || ::service_common::email_address::is_domain_name(address)
}

/// What a member operation reports for an `Address` that is neither an email address nor a
/// domain name ([`is_registrable_address`]).
///
/// `Address` is `@sensitive`, so the refusal names the member and the requirement and
/// states no value — the same half a boundary refusal drops for such a member.
pub const ADDRESS_NOT_AN_ADDRESS: &str = "Address must be an email address or a domain name.";

/// How every address-list operation words the refusal of an `AddressListId` that resolves
/// to no stored address list.
///
/// The fixed text is "Could not find AddressList with id " and the one variable part is the
/// id the request named, copied verbatim — the same answer whichever address-list operation
/// did the resolving. See [`ADDRESS_LIST_LOOKUP_STATUS`] for the status it is answered
/// with.
pub fn address_list_not_found_message(address_list_id: &str) -> String {
    format!("Could not find AddressList with id {address_list_id}")
}

/// The HTTP status this service answers a request naming an address-list resource it cannot
/// resolve with — an `AddressListId` that names no stored list, and equally an `Address`
/// that names no member of a list that does resolve.
///
/// This service classifies a lookup that resolves to nothing as a fault in the REQUEST, so
/// the status line is the one a caller-input failure carries even where the error shape it
/// carries is modelled `@httpError 404`: the error code names the condition, the status says
/// whose fault it is. Returned through `crate::scaffolded::Scaffolded::modeled_with_status`,
/// which keeps the modelled shape, its `Message` member and its wire error code and changes
/// only the status.
pub const ADDRESS_LIST_LOOKUP_STATUS: u16 = 400;

/// How a member read words the refusal of an `Address` that is no member of an address list
/// that DOES resolve.
///
/// The fixed text is "Could not find Address in AddressList " followed by " of AWS account ",
/// and the two variable parts are the list id the request named, copied verbatim, and the
/// account that OWNS that list — the one account this emulator presents
/// ([`::engine::emulator_account_id`]), which is also the account segment of every
/// [`address_list_arn`] it mints, so the clause is read off the emulator's own identity
/// rather than written as a literal. `Address` is `@sensitive`, so the refusal states no
/// address at all: neither the value it was handed nor the key that value folds to. See
/// [`ADDRESS_LIST_LOOKUP_STATUS`] for the status it is answered with — a member that is not
/// there is an unresolvable address-list resource like any other.
pub fn member_of_address_list_not_found_message(address_list_id: &str) -> String {
    format!(
        "Could not find Address in AddressList {address_list_id} of AWS account {}",
        ::engine::emulator_account_id()
    )
}

/// How this service words the refusal of a value it will not take an IDENTIFIER member's
/// resource by: "Invalid " followed by the member's name as the MODEL spells it.
///
/// The one wording behind [`SEARCH_ID_INVALID`] and [`IMPORT_JOB_ID_INVALID`], and the one
/// the boundary refusal of such a member is restated in
/// (`crate::service::identifier_refusal`):
/// a value outside the member's modelled constraint and a value that names no resource are
/// the same answer — this service has no resource to speak about, so what it refuses is the
/// MEMBER. The text is entirely fixed apart from that name: it echoes neither the value it
/// was handed nor anything from the store, so a refusal reveals nothing about either.
///
/// The two constants above are the same sentence for the two members a handler refuses
/// through a `&'static str`; every other caller builds it here.
#[must_use]
pub fn invalid_identifier_message(member: &str) -> String {
    format!("Invalid {member}")
}

/// How this service refuses a request that provides NO value for the member the job it acts
/// on is identified by.
///
/// The recorded wire answer, and entirely fixed text: it names neither the member nor the
/// operation, because what it states is that the request identified no resource at all —
/// a different statement from [`invalid_identifier_message`], which is about a value the
/// service will not take. Carried by the modelled `ValidationException` (`@httpError 400`),
/// and so by its `Message` member, exactly as the other half is
/// (`crate::service::identifier_refusal`).
pub const NO_RESOURCE_IDENTIFIER: &str = "No resource identifier provided";

/// How this service refuses a value it will not take an ADD ON resource by.
///
/// The recorded wire answer for an `AddonInstanceId` that is not a well-formed Add On instance
/// id, and entirely fixed text: it names neither the member nor the value it was handed, so a
/// refusal echoes nothing of the request back. This surface reads the id ITSELF, ahead of the
/// member's modelled bounds, which is why a value outside them is answered with this sentence
/// rather than with the request-validation layer's counted report
/// (`crate::service::identifier_refusal`). Carried by the modelled `ValidationException`
/// (`@httpError 400`), and so by its `Message` member.
pub const INVALID_RESOURCE_ID: &str = "Invalid resource id";

/// How this service refuses an ARN-valued member whose value is longer than any ARN it reads.
///
/// The recorded wire answer for a rule action's role ARN past the 2048 characters the member
/// admits, and entirely fixed text: it states neither the member nor the value, because what
/// failed is that the value is not something the service's resource-ARN reader can read at all
/// — a longer value is no more an ARN for being longer. A value the reader DOES read is
/// answered by the role reading instead (`crate::state::rule_action_role`). Carried by the
/// modelled `ValidationException` (`@httpError 400`), and so by its `Message` member.
pub const INVALID_RESOURCE_ARN: &str = "Invalid resource arn";

/// How every address-list import-job operation words the refusal of a `JobId` that
/// resolves to no stored import job.
///
/// The text is entirely fixed: it states that the `JobId` member is not acceptable and
/// echoes no id back, which is why this is the modelled `ValidationException` (already
/// `@httpError 400`) rather than the address-list answer above. The wording a refusal of an
/// identifier this service holds no resource for carries — "Invalid " followed by the input
/// member's name (see [`SEARCH_ID_INVALID`]).
pub const IMPORT_JOB_ID_INVALID: &str = "Invalid JobId";

/// The `ImportJobStatus` a created address-list import job carries.
///
/// `CreateAddressListImportJob` creates the job and hands back the URL its input file is
/// uploaded to, so nothing has been imported when the call returns; `CREATED` is the one
/// `ImportJobStatus` (see `crate::ops::types::IMPORT_JOB_STATUS_VALUES`, generated from
/// the model's enum) that says exactly that, and the model's `ImportJob$Status` leaves
/// `StartTimestamp`, `CompletedTimestamp` and both item counts optional precisely because
/// a job in it has none of them yet.
pub const IMPORT_JOB_STATUS_CREATED: &str = "CREATED";

/// The most address-list import jobs this emulator keeps.
///
/// A resource guard this emulator OWNS, not an AWS-published quota:
/// `CreateAddressListImportJob` models no quota error at all, so a create past this
/// ceiling is refused with the modelled `ValidationException`. It bounds both the job
/// records and the input files uploaded against them, so the store holds at most this
/// many times [`MAX_IMPORT_FILE_BYTES`] of caller-supplied bytes.
pub const MAX_IMPORT_JOBS: usize = 100;

/// The most bytes one import job's uploaded input file is retained as.
///
/// The bytes live in this process's heap for as long as the job record does, so the upload
/// plane bounds them: a larger body is refused there rather than stored. A resource guard
/// this emulator owns, not an AWS-published limit; an import file is a list of addresses,
/// so this holds tens of thousands of them.
pub const MAX_IMPORT_FILE_BYTES: usize = 1024 * 1024;

/// The input file that was uploaded to one import job's pre-signed URL: the bytes, and
/// when they arrived.
#[derive(Debug, Clone)]
pub struct UploadedImportFile {
    pub content: Vec<u8>,
    pub uploaded_at_millis: i64,
}

/// One stored address-list import job: "an import job for an address list" (the model's
/// `CreateAddressListImportJob` doc).
///
/// The single source of truth for every import-job operation:
/// `CreateAddressListImportJob` writes it and `GetAddressListImportJob` reads it back. The
/// members the model leaves optional are the ones only a RUNNING import fills
/// ([`Self::started_at_millis`] and below), so a created job carries none of them.
#[derive(Debug, Clone)]
pub struct ImportJobRecord {
    pub job_id: String,
    pub address_list_id: String,
    pub name: String,
    /// One of `crate::ops::types::IMPORT_JOB_STATUS_VALUES`;
    /// [`IMPORT_JOB_STATUS_CREATED`] until an import runs.
    pub status: String,
    /// The `ImportDataFormat$ImportDataType` the job was created for, one of
    /// `crate::ops::types::IMPORT_DATA_TYPE_VALUES`.
    pub import_data_type: String,
    /// The URL the input file is uploaded to, minted once when the job was created: a
    /// caller that reads the job back gets the same target it was first handed.
    pub pre_signed_url: String,
    pub created_at_millis: i64,
    /// What the upload plane received at [`Self::pre_signed_url`], if anything yet.
    pub uploaded_file: Option<UploadedImportFile>,
    pub started_at_millis: Option<i64>,
    pub completed_at_millis: Option<i64>,
    pub imported_items_count: Option<i32>,
    pub failed_items_count: Option<i32>,
    pub error: Option<String>,
}

/// The `SearchState` values an archive search job of this emulator reports; see
/// `crate::ops::types::SEARCH_STATE_VALUES`, generated from the model's `SearchState`
/// enum.
///
/// A job starts `QUEUED`: `StartArchiveSearch` only SUBMITS the search — its output is a
/// `SearchId` and nothing else — and the model's `SearchStatus$CompletionTimestamp` is
/// "the timestamp of when the search completed (if finished)", so a job that has just been
/// submitted is not finished.
pub const SEARCH_STATE_QUEUED: &str = "QUEUED";
/// See [`SEARCH_STATE_QUEUED`]: the state a search job reaches once its completion is due.
pub const SEARCH_STATE_COMPLETED: &str = "COMPLETED";

/// The `ExportState` values an archive export job of this emulator reports; see
/// `crate::ops::types::EXPORT_STATE_VALUES`, generated from the model's `ExportState`
/// enum. The reasoning is [`SEARCH_STATE_QUEUED`]'s: a submitted job is not a finished
/// one.
pub const EXPORT_STATE_QUEUED: &str = "QUEUED";
/// See [`EXPORT_STATE_QUEUED`]: the state an export job reaches once its completion is
/// due.
pub const EXPORT_STATE_COMPLETED: &str = "COMPLETED";

/// How long after it is submitted an archive job (a search, an export) completes.
///
/// CHOSEN, not documented: the model publishes no duration for either job, and the
/// non-terminal `QUEUED` state together with the optional `CompletionTimestamp` is what
/// says a submitted job is still running. The span is never zero, so a caller that reads
/// the job straight back still observes the state a real client polls through, and it is
/// never slept for: the instant it falls due is stored on the record
/// ([`SearchJobRecord::completes_at_millis`]) and the state is read off the clock.
pub const ARCHIVE_JOB_COMPLETION_MILLIS: i64 = 3_000;

/// The most archive search jobs this emulator keeps, i.e. its per-account search-job
/// quota.
///
/// `StartArchiveSearch` models `ServiceQuotaExceededException` ("Occurs when an operation
/// exceeds a predefined service quota or limit") precisely because the real service caps
/// concurrent searches. The model does not state the number, so this value is CHOSEN on
/// the same reasoning as [`MAX_ARCHIVES`]: a search record is a handful of fields and its
/// filters, so this many bound the store to a trivial amount of memory while leaving
/// ordinary use far from the ceiling.
pub const MAX_ARCHIVE_SEARCHES: usize = 1_000;

/// One stored archive search job: "a search job for an archive" — what
/// `StartArchiveSearch` submits, `GetArchiveSearch` reads back and `ListArchiveSearches`
/// projects into a `SearchSummary`.
///
/// The two timestamp BOUNDS are kept as the modelled `Timestamp` the caller supplied
/// rather than as epoch milliseconds (what this module keeps every instant it mints
/// itself in): they are echoed back verbatim by `GetArchiveSearch`, so storing them as
/// handed over is what keeps the value a caller reads identical to the one it sent.
#[derive(Debug, Clone)]
pub struct SearchJobRecord {
    pub search_id: String,
    /// The archive this job searches. The job is bound to it: the archive going away takes
    /// its searches with it (see
    /// [`ComAmazonawsMailmanagerMailmanagersvcState::purge_permanently_deleted`]).
    pub archive_id: String,
    pub filters: Option<ArchiveFilters>,
    pub from_timestamp: ::aws_smithy_types::DateTime,
    pub to_timestamp: ::aws_smithy_types::DateTime,
    pub max_results: i32,
    pub submitted_at_millis: i64,
    /// When this job's completion falls due: [`ARCHIVE_JOB_COMPLETION_MILLIS`] after it
    /// was submitted.
    pub completes_at_millis: i64,
}

impl SearchJobRecord {
    /// This job's `SearchState` at `now_millis`.
    pub fn state(&self, now_millis: i64) -> &'static str {
        if now_millis >= self.completes_at_millis {
            SEARCH_STATE_COMPLETED
        } else {
            SEARCH_STATE_QUEUED
        }
    }

    /// This job's modelled `SearchStatus` at `now_millis`.
    ///
    /// `CompletionTimestamp` is the instant the completion fell due, not the instant it
    /// was first read: the job completed when the clock said so whether or not anybody
    /// was looking, so two reads of a finished job report the same timestamp.
    pub fn status(&self, now_millis: i64) -> SearchStatus {
        SearchStatus {
            submission_timestamp: Some(timestamp(self.submitted_at_millis)),
            completion_timestamp: (now_millis >= self.completes_at_millis)
                .then(|| timestamp(self.completes_at_millis)),
            state: Some(self.state(now_millis).to_string()),
            // "An error message if the search failed": nothing fails a search here, so no
            // job carries one.
            error_message: None,
        }
    }
}

/// One stored archive export job: what `StartArchiveExport` submits and
/// `ListArchiveExports` projects into an `ExportSummary` (`ExportId` and `Status`).
///
/// It holds what the identity and the status of a job are read off — the job's own id, the
/// archive it belongs to, and the two instants its state is computed from. The members
/// only an export's DESTINATION read needs (`GetArchiveExport` reports the filters, the
/// bounds and the `ExportDestinationConfiguration` too) belong to the operation that
/// writes them.
#[derive(Debug, Clone)]
pub struct ExportJobRecord {
    pub export_id: String,
    /// The archive this job exports from; bound to it exactly as
    /// [`SearchJobRecord::archive_id`] is.
    pub archive_id: String,
    pub submitted_at_millis: i64,
    /// When this job's completion falls due; see [`SearchJobRecord::completes_at_millis`].
    pub completes_at_millis: i64,
}

impl ExportJobRecord {
    /// This job's `ExportState` at `now_millis`.
    pub fn state(&self, now_millis: i64) -> &'static str {
        if now_millis >= self.completes_at_millis {
            EXPORT_STATE_COMPLETED
        } else {
            EXPORT_STATE_QUEUED
        }
    }

    /// This job's modelled `ExportStatus` at `now_millis`; see
    /// [`SearchJobRecord::status`].
    pub fn status(&self, now_millis: i64) -> ExportStatus {
        ExportStatus {
            submission_timestamp: Some(timestamp(self.submitted_at_millis)),
            completion_timestamp: (now_millis >= self.completes_at_millis)
                .then(|| timestamp(self.completes_at_millis)),
            state: Some(self.state(now_millis).to_string()),
            error_message: None,
        }
    }
}

/// The one `ArchiveStringOperator` value the model declares; see
/// `crate::ops::types::ARCHIVE_STRING_OPERATOR_VALUES`, generated from that enum.
pub const ARCHIVE_STRING_OPERATOR_CONTAINS: &str = "CONTAINS";

/// One of the ten `ArchiveStringEmailAttribute` values the model declares; see
/// `crate::ops::types::ARCHIVE_STRING_EMAIL_ATTRIBUTE_VALUES`, generated from that enum.
/// The ten of them are what a string filter condition can be evaluated over.
pub const ARCHIVE_STRING_ATTRIBUTE_TO: &str = "TO";
/// See [`ARCHIVE_STRING_ATTRIBUTE_TO`].
pub const ARCHIVE_STRING_ATTRIBUTE_FROM: &str = "FROM";
/// See [`ARCHIVE_STRING_ATTRIBUTE_TO`].
pub const ARCHIVE_STRING_ATTRIBUTE_CC: &str = "CC";
/// See [`ARCHIVE_STRING_ATTRIBUTE_TO`].
pub const ARCHIVE_STRING_ATTRIBUTE_SUBJECT: &str = "SUBJECT";
/// See [`ARCHIVE_STRING_ATTRIBUTE_TO`].
pub const ARCHIVE_STRING_ATTRIBUTE_MESSAGE_ID: &str = "MESSAGE_ID";
/// See [`ARCHIVE_STRING_ATTRIBUTE_TO`].
pub const ARCHIVE_STRING_ATTRIBUTE_IN_REPLY_TO: &str = "IN_REPLY_TO";
/// See [`ARCHIVE_STRING_ATTRIBUTE_TO`]: the message ids of `Row$References`, each of which is
/// evaluated.
pub const ARCHIVE_STRING_ATTRIBUTE_REFERENCES: &str = "REFERENCES";
/// See [`ARCHIVE_STRING_ATTRIBUTE_TO`]: the addresses of `Row$ReplyTo`, each of which is
/// evaluated.
pub const ARCHIVE_STRING_ATTRIBUTE_REPLY_TO: &str = "REPLY_TO";
/// See [`ARCHIVE_STRING_ATTRIBUTE_TO`]: read off the SMTP envelope rather than a header.
pub const ARCHIVE_STRING_ATTRIBUTE_ENVELOPE_FROM: &str = "ENVELOPE_FROM";
/// See [`ARCHIVE_STRING_ATTRIBUTE_ENVELOPE_FROM`].
pub const ARCHIVE_STRING_ATTRIBUTE_ENVELOPE_TO: &str = "ENVELOPE_TO";

/// The one `ArchiveBooleanEmailAttribute` value the model declares; see
/// `crate::ops::types::ARCHIVE_BOOLEAN_EMAIL_ATTRIBUTE_VALUES`.
pub const ARCHIVE_BOOLEAN_ATTRIBUTE_HAS_ATTACHMENTS: &str = "HAS_ATTACHMENTS";

/// One of the two `ArchiveBooleanOperator` values; see
/// `crate::ops::types::ARCHIVE_BOOLEAN_OPERATOR_VALUES`.
pub const ARCHIVE_BOOLEAN_OPERATOR_IS_TRUE: &str = "IS_TRUE";
/// See [`ARCHIVE_BOOLEAN_OPERATOR_IS_TRUE`]: the other `ArchiveBooleanOperator` value.
pub const ARCHIVE_BOOLEAN_OPERATOR_IS_FALSE: &str = "IS_FALSE";

/// The most archived messages this emulator keeps in one archive.
///
/// A resource guard this emulator OWNS, not an AWS-published quota: an archive's size is
/// bounded by its retention period on AWS, and mail ARRIVES on a socket rather than through an
/// operation that could refuse it, so the bound is applied where the mail is stored. An
/// archive at this many messages drops its OLDEST message to make room for the one that has
/// just arrived — the same live-window reading this workspace applies to other media a plane
/// retains — so one sender can never grow this process's memory without limit, and what an
/// archive holds is the most recent mail delivered to it. With
/// [`received_message::MAX_ARCHIVED_BODY_BYTES`] per message and [`MAX_ARCHIVES`] archives,
/// the mail this store retains is bounded in the tens of megabytes.
pub const MAX_ARCHIVED_MESSAGES_PER_ARCHIVE: usize = 200;

/// One stored archived email message: what an archive holds, and what an archive search
/// over that archive reports one `Row` of.
///
/// The two values a search RESOLVES a message by — the archive it was archived into and
/// the instant it was received — are held beside the metadata rather than read back out of
/// it, so neither the range match nor the ordering depends on a rendered timestamp. The
/// rest of the modelled `Row` is carried exactly as it was archived.
#[derive(Debug, Clone)]
pub struct ArchivedMessageRecord {
    pub archived_message_id: String,
    /// The archive this message lives in. The message is bound to it exactly as a job is
    /// (see [`SearchJobRecord::archive_id`]): the archive going away takes its messages
    /// with it.
    pub archive_id: String,
    /// When this message was received, in epoch milliseconds: what `Row$ReceivedTimestamp`
    /// reports, and what a search's `FromTimestamp`..`ToTimestamp` range is matched
    /// against.
    pub received_at_millis: i64,
    /// The message's remaining metadata, as the search reports it. `ArchivedMessageId` and
    /// `ReceivedTimestamp` are filled from the two members above on the way out, so the
    /// identity and the instant a reader sees are the ones this record is keyed and
    /// ordered by.
    pub metadata: Row,
    /// The textual body `GetArchiveMessageContent` reports for this message ("the textual
    /// content of a specific email message stored in the archive. Attachments are not
    /// included"), read off the message when it was archived and bounded there
    /// ([`received_message::ArchivedMessageContent`]).
    ///
    /// `None` for a message archived with no body kept, which is a read that reports no body
    /// rather than an empty one.
    pub content: Option<received_message::ArchivedMessageContent>,
    /// The RFC 5322 document itself, as it reached the archive and bounded there
    /// ([`received_message::MAX_ARCHIVED_DOCUMENT_BYTES`]) — the bytes the locator
    /// `GetArchiveMessage` publishes serves
    /// ([`archived_message_download`]).
    ///
    /// Empty for a message archived with no document kept, which is a read that publishes no
    /// download link rather than a link to nothing.
    pub document: Vec<u8>,
    /// How this copy REACHED the archive, as the `Metadata` of a read of it reports; see
    /// [`archived_message::ArchivedMessageDelivery`].
    pub delivery: archived_message::ArchivedMessageDelivery,
}

impl ArchivedMessageRecord {
    /// This message as the modelled `Row` an archive search reports.
    pub fn row(&self) -> Row {
        Row {
            archived_message_id: Some(self.archived_message_id.clone()),
            received_timestamp: Some(timestamp(self.received_at_millis)),
            ..self.metadata.clone()
        }
    }

    /// Whether `filters` admit this message.
    ///
    /// `ArchiveFilters` carries "the filter conditions for emails to include" and "the
    /// filter conditions for emails to exclude", so a message is admitted when EVERY
    /// `Include` condition holds for it and NO `Unless` condition does. Filters a search
    /// was started without admit every message of the archive.
    pub fn admitted_by(&self, filters: Option<&ArchiveFilters>) -> bool {
        let Some(filters) = filters else {
            return true;
        };
        let included = filters
            .include
            .as_deref()
            .unwrap_or_default()
            .iter()
            .all(|condition| self.matches(condition));
        let excluded = filters
            .unless
            .as_deref()
            .unwrap_or_default()
            .iter()
            .any(|condition| self.matches(condition));
        included && !excluded
    }

    /// Whether one filter condition holds for this message.
    ///
    /// A string condition holds when one of the attribute's values CONTAINS one of the
    /// strings the condition lists, compared without regard to case: an address's domain is
    /// a DNS name, which is case-insensitive, and a header's text is matched the way a mail
    /// client searches it — the same case-folding this store applies to an address-list
    /// member (see [`member_address_key`]). A boolean condition holds when the attribute's
    /// flag has the asserted value. An operator or attribute outside what the model declares
    /// holds for no message, so a condition this service cannot evaluate admits nothing
    /// rather than everything.
    fn matches(&self, condition: &ArchiveFilterCondition) -> bool {
        match condition {
            ArchiveFilterCondition::StringExpression(expression) => {
                if expression.operator != ARCHIVE_STRING_OPERATOR_CONTAINS {
                    return false;
                }
                let ArchiveStringToEvaluate::Attribute(attribute) = &expression.evaluate;
                let evaluated = self.string_values(attribute);
                expression.values.iter().any(|wanted| {
                    let wanted = wanted.to_lowercase();
                    evaluated
                        .iter()
                        .any(|value| value.to_lowercase().contains(&wanted))
                })
            }
            ArchiveFilterCondition::BooleanExpression(expression) => {
                let ArchiveBooleanToEvaluate::Attribute(attribute) = &expression.evaluate;
                if attribute != ARCHIVE_BOOLEAN_ATTRIBUTE_HAS_ATTACHMENTS {
                    return false;
                }
                // "A flag indicating if the email has attachments": a message archived
                // without the flag carries none.
                let has_attachments = self.metadata.has_attachments.unwrap_or(false);
                match expression.operator.as_str() {
                    ARCHIVE_BOOLEAN_OPERATOR_IS_TRUE => has_attachments,
                    ARCHIVE_BOOLEAN_OPERATOR_IS_FALSE => !has_attachments,
                    _ => false,
                }
            }
        }
    }

    /// The values a string condition over `attribute` evaluates, where `attribute` is one of
    /// `crate::ops::types::ARCHIVE_STRING_EMAIL_ATTRIBUTE_VALUES` (generated from the
    /// model's `ArchiveStringEmailAttribute` enum).
    ///
    /// The envelope attributes read the SMTP envelope rather than the headers, and the
    /// envelope carries every recipient, so `ENVELOPE_TO` evaluates each of them. An
    /// attribute whose field carries a LIST of values (`REPLY_TO`, `REFERENCES`) evaluates
    /// each entry of it, the same way. An attribute this message does not carry evaluates
    /// nothing, so no condition over it holds.
    fn string_values(&self, attribute: &str) -> Vec<&str> {
        let envelope = self.metadata.envelope.as_ref();
        let header = match attribute {
            ARCHIVE_STRING_ATTRIBUTE_TO => self.metadata.to.as_deref(),
            ARCHIVE_STRING_ATTRIBUTE_FROM => self.metadata.from.as_deref(),
            ARCHIVE_STRING_ATTRIBUTE_CC => self.metadata.cc.as_deref(),
            ARCHIVE_STRING_ATTRIBUTE_SUBJECT => self.metadata.subject.as_deref(),
            ARCHIVE_STRING_ATTRIBUTE_MESSAGE_ID => self.metadata.message_id.as_deref(),
            ARCHIVE_STRING_ATTRIBUTE_IN_REPLY_TO => self.metadata.in_reply_to.as_deref(),
            ARCHIVE_STRING_ATTRIBUTE_REFERENCES => {
                return string_list(self.metadata.references.as_deref())
            }
            ARCHIVE_STRING_ATTRIBUTE_REPLY_TO => {
                return string_list(self.metadata.reply_to.as_deref())
            }
            ARCHIVE_STRING_ATTRIBUTE_ENVELOPE_FROM => {
                envelope.and_then(|envelope| envelope.from.as_deref())
            }
            ARCHIVE_STRING_ATTRIBUTE_ENVELOPE_TO => {
                return string_list(envelope.and_then(|envelope| envelope.to.as_deref()))
            }
            _ => None,
        };
        header.into_iter().collect()
    }
}

/// Every entry of one list-valued attribute, for the condition evaluated over it; a member the
/// message does not carry evaluates nothing.
fn string_list(entries: Option<&[String]>) -> Vec<&str> {
    entries
        .unwrap_or_default()
        .iter()
        .map(String::as_str)
        .collect()
}

/// How `GetArchiveSearchResults` words the refusal of a search job that has not completed.
///
/// The operation "returns the results of a COMPLETED email archive search job", so a job
/// still on its way to [`SEARCH_STATE_COMPLETED`] has no results to report and the request
/// conflicts with the state the job is in — the modelled `ConflictException` ("The request
/// configuration has conflicts", `@httpError 409`). The text is entirely fixed and echoes
/// no id back.
pub const SEARCH_NOT_COMPLETED: &str = "Search is not completed yet.";

/// How the search reads word the refusal of a `SearchId` this store holds no search job
/// for: nothing it ever minted, and nothing left of a job whose archive is permanently
/// gone.
///
/// The service has no search to speak about, so what it refuses is the input MEMBER: the
/// text is "Invalid " followed by the member's name as the model spells it, entirely fixed
/// and echoing neither the id it was handed nor anything from the store. A `SearchId` that
/// does name a search this store holds is refused as the SEARCH's own condition instead
/// (see [`SEARCH_NOT_FOUND`]).
pub const SEARCH_ID_INVALID: &str = "Invalid SearchId";

/// How the search reads word the refusal of a `SearchId` whose search job this store holds
/// but no longer serves, because the archive it searched is gone or no longer
/// [`ARCHIVE_STATE_ACTIVE`].
///
/// The search exists as far as the service is concerned, and what is not there is the
/// SEARCH, so the text states that condition in one fixed sentence that echoes neither the
/// `SearchId` nor the `ArchiveId` — the shape this service's job operations state a missing
/// resource in (see [`ARCHIVE_NOT_FOUND`]).
pub const SEARCH_NOT_FOUND: &str = "Search not found.";

/// Why a search read refuses the `SearchId` it was handed; see
/// [`ComAmazonawsMailmanagerMailmanagersvcState::resolve_search_job`].
///
/// Neither search read models a `ResourceNotFoundException` at all, so both conditions are
/// a fault in the REQUEST and travel as the modelled `ValidationException` (already
/// `@httpError 400`): the MESSAGE is the only thing that tells a caller which of the two it
/// met, so each carries its own fixed text ([`Self::message`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchReadRefusal {
    /// This store holds no search job of that id at all.
    UnknownSearchId,
    /// A search job of that id is held, but the archive it searched no longer serves job
    /// operations, so the search itself is no longer there.
    SearchGone,
}

impl SearchReadRefusal {
    /// The whole message this refusal carries — fixed text with no variable part, so a
    /// refusal reveals nothing of the request or of the store.
    pub fn message(self) -> &'static str {
        match self {
            Self::UnknownSearchId => SEARCH_ID_INVALID,
            Self::SearchGone => SEARCH_NOT_FOUND,
        }
    }
}

/// The most rule sets this emulator keeps, i.e. its per-account rule-set quota.
///
/// `CreateRuleSet` models `ServiceQuotaExceededException` ("Occurs when an operation exceeds
/// a predefined service quota or limit") precisely because the real service caps the
/// resource. The model does not state the number, so this value is CHOSEN on the same
/// reasoning as [`MAX_ARCHIVES`]: large enough that ordinary use never reaches it, small
/// enough that a caller cannot grow the process's memory without limit. It bounds the whole
/// rule-set side of the store: `rule_sets` holds one entry per live rule set, and
/// `rule_set_idempotency` is only written on a create that succeeded.
pub const MAX_RULE_SETS: usize = 100;

/// One stored rule set: "a list of rules that are evaluated in order. Each rule is evaluated
/// sequentially for each email" (the model's `RuleSet` doc).
///
/// The single source of truth for every rule-set operation: `CreateRuleSet` writes it and
/// `GetRuleSet` reads it back. The model declares no status member for a rule set, so a
/// created one is immediately usable — there is no transition for the clock to owe.
///
/// [`Self::rules`] holds the modelled `Rule` values exactly as they were submitted, in the
/// submitted ORDER, because the rules of a rule set are "evaluated in order": a read that
/// reported them in any other order would describe a different rule set.
#[derive(Debug, Clone)]
pub struct RuleSetRecord {
    pub rule_set_id: String,
    pub rule_set_name: String,
    pub rule_set_arn: String,
    pub created_at_millis: i64,
    /// The instant the rule set was last written, which is its creation instant until an
    /// update rewrites it — what a rule-set read reports as `LastModificationDate`.
    pub last_modified_at_millis: i64,
    pub rules: Vec<Rule>,
    pub tags: Vec<Tag>,
}

impl RuleSetRecord {
    /// Whether `filter` — a `ListRuleSets` request's `RuleSetFilter` — admits this rule set.
    ///
    /// "The filters to apply to the list. Each key is a filter name and each value is a filter
    /// value" (`ListRuleSetsRequest$Filter`), so a rule set is listed only when EVERY entry
    /// admits it, and a request carrying no filter lists every rule set.
    ///
    /// The one filter name the service supports is `CONTAINS_ACTION_TYPE`, which admits a rule
    /// set that "contains at least one" action of the kind its value names — over all the rules
    /// of the set, since an action belongs to a rule and the filter speaks about the set. A
    /// filter name outside the modelled `RuleSetFilterKey` enum admits nothing, the same way a
    /// search condition this service cannot evaluate holds for no message
    /// ([`ArchivedMessageRecord::matches`]), rather than being ignored and reporting rule sets
    /// the caller asked to narrow away.
    pub fn admitted_by(&self, filter: Option<&std::collections::HashMap<String, String>>) -> bool {
        let Some(filter) = filter else {
            return true;
        };
        filter.iter().all(|(name, value)| {
            name == RULE_SET_FILTER_KEY_CONTAINS_ACTION_TYPE && self.contains_action_type(value)
        })
    }

    /// Whether any action of any rule of this set is of the action kind `action_type` names.
    ///
    /// The kind is the modelled `RuleAction` member name
    /// ([`rule_set_execution::action_kind`]), and a filter value names it in the spelling the
    /// filter documents — `REPLY` for a `Reply` action — so the two are compared with the `_`
    /// separators and the case folded away: one action kind, not two.
    fn contains_action_type(&self, action_type: &str) -> bool {
        self.rules.iter().any(|rule| {
            rule.actions.iter().any(|action| {
                folded_enum_value(rule_set_execution::action_kind(action))
                    == folded_enum_value(action_type)
            })
        })
    }
}

/// The one `RuleSetFilterKey` value the model declares: "the only supported key is
/// `CONTAINS_ACTION_TYPE`" (`ListRuleSetsRequest$Filter`).
pub const RULE_SET_FILTER_KEY_CONTAINS_ACTION_TYPE: &str = "CONTAINS_ACTION_TYPE";

/// `value` with the `_` separators and the case folded away, so one name spelled as a modelled
/// member (`WriteToS3`) and as the token a filter states it in (`WRITE_TO_S3`) compare equal.
fn folded_enum_value(value: &str) -> String {
    value
        .chars()
        .filter(|character| *character != '_')
        .flat_map(char::to_lowercase)
        .collect()
}

/// How a rule-set operation words the refusal of a `RuleSetId` that resolves to no stored
/// rule set.
///
/// The fixed text is "Rule set does not exist: " and the one variable part is the id the
/// request named, copied verbatim — recorded behaviour, read from the refusal `GetRuleSet`
/// answers for a rule set that has been deleted (in the behavioral corpus
/// `simparity-behavioral-aws-v1`, check
/// `cloudformation__mailmanager.deploy-mailmanager-ruleset-and-trafficpolicy-functional`) —
/// carried by the modelled `ResourceNotFoundException` ("Occurs when a requested resource is
/// not found"). The wording is per RESOURCE KIND rather than one sentence for the service: an
/// address list that is not there is reported as [`address_list_not_found_message`] words it,
/// which is that resource's own recorded sentence.
pub fn rule_set_not_found_message(rule_set_id: &str) -> String {
    format!("Rule set does not exist: {rule_set_id}")
}

/// How an operation that ATTACHES a rule set to another resource words the refusal of a
/// `RuleSetId` that resolves to no stored rule set.
///
/// A different sentence from [`rule_set_not_found_message`], which is how a rule-set READ
/// reports the rule set it was asked for: the whole message is fixed text and carries no id,
/// because the attaching call names the rule set as one of several members rather than as the
/// resource it addresses. Recorded behaviour, read from the refusal `CreateIngressPoint`
/// answers for a rule set that has been deleted (in the behavioral corpus
/// `simparity-behavioral-aws-v1`, check
/// `mailmanager.create-ingress-point-naming-a-deleted-rule-set-or-traffic-policy-rejected`),
/// carried by the modelled `ValidationException` — the only client-input error such a create
/// models. The companion refusal of an absent traffic policy keeps that resource kind's own
/// sentence ([`traffic_policy_not_found_message`]).
pub const ATTACHED_RULE_SET_NOT_FOUND_MESSAGE: &str = "RuleSet does not exist";

/// The most traffic policies this emulator keeps, i.e. its per-account traffic-policy quota.
///
/// `CreateTrafficPolicy` models `ServiceQuotaExceededException` ("Occurs when an operation
/// exceeds a predefined service quota or limit") precisely because the real service caps the
/// resource. The model does not state the number, so this value is CHOSEN on the same
/// reasoning as [`MAX_ARCHIVES`]: large enough that ordinary use never reaches it, small
/// enough that a caller cannot grow the process's memory without limit. It bounds the whole
/// traffic-policy side of the store: `traffic_policies` holds one entry per live traffic
/// policy, and `traffic_policy_idempotency` is only written on a create that succeeded.
pub const MAX_TRAFFIC_POLICIES: usize = 100;

/// One stored traffic policy: "a container for policy statements" (the model's
/// `TrafficPolicy` doc), each statement filtering the email traffic that reaches an ingress
/// point.
///
/// The single source of truth for every traffic-policy operation: `CreateTrafficPolicy`
/// writes it and `GetTrafficPolicy` reads it back. The model declares no status member for a
/// traffic policy, so a created one is immediately usable — there is no transition for the
/// clock to owe.
///
/// [`Self::policy_statements`] holds the modelled `PolicyStatement` values exactly as they
/// were submitted, in the submitted ORDER: a statement matches or it does not, and the
/// order the statements are evaluated in is part of what was created, so a read reporting
/// them in another order would describe a different policy.
#[derive(Debug, Clone)]
pub struct TrafficPolicyRecord {
    pub traffic_policy_id: String,
    pub traffic_policy_name: String,
    pub traffic_policy_arn: String,
    pub policy_statements: Vec<PolicyStatement>,
    /// `DefaultAction`, one of `AcceptAction`'s values (`ALLOW` | `DENY`): what the policy
    /// does with a message no statement addresses. The model makes it **required** on the
    /// create, so a record always carries one.
    pub default_action: String,
    /// `MaxMessageSizeBytes`, which the model leaves optional and declares no `@default`
    /// for: a policy created without one has no size ceiling of its own, and the read
    /// reports the member as absent rather than inventing a limit.
    pub max_message_size_bytes: Option<i32>,
    pub created_at_millis: i64,
    /// The instant the traffic policy was last written, which is its creation instant until
    /// an update rewrites it — what a traffic-policy read reports as
    /// `LastUpdatedTimestamp`.
    pub last_updated_at_millis: i64,
    pub tags: Vec<Tag>,
}

/// How a traffic-policy operation words the refusal of a `TrafficPolicyId` that resolves to
/// no stored traffic policy.
///
/// The fixed text is "TrafficPolicy <" followed by "> does not exist" — the angle brackets
/// included — and the one variable part is the id the request named, copied verbatim between
/// them: recorded behaviour, read from the refusal `GetTrafficPolicy` answers for a policy
/// that has been deleted (in the behavioral corpus `simparity-behavioral-aws-v1`, check
/// `cloudformation__mailmanager.deploy-mailmanager-ruleset-and-trafficpolicy-functional`),
/// carried by the modelled `ResourceNotFoundException` ("Occurs when a requested resource is
/// not found"). The wording is per RESOURCE KIND rather than one sentence for the service,
/// exactly as [`rule_set_not_found_message`]'s and [`relay_not_found_message`]'s are.
pub fn traffic_policy_not_found_message(traffic_policy_id: &str) -> String {
    format!("TrafficPolicy <{traffic_policy_id}> does not exist")
}

/// The most ingress endpoints this emulator keeps, i.e. its per-account ingress-endpoint
/// quota.
///
/// `CreateIngressPoint` models `ServiceQuotaExceededException` ("Occurs when an operation
/// exceeds a predefined service quota or limit") precisely because the real service caps the
/// resource. The model does not state the number, so this value is CHOSEN on the same
/// reasoning as [`MAX_ARCHIVES`]: large enough that ordinary use never reaches it, small
/// enough that a caller cannot grow the process's memory without limit. It bounds the whole
/// ingress-endpoint side of the store: `ingress_points` holds one entry per live endpoint,
/// and `ingress_point_idempotency` is only written on a create that succeeded.
pub const MAX_INGRESS_POINTS: usize = 100;

/// The `IngressPointStatus` a freshly created ingress endpoint reports: provisioning is
/// under way and the endpoint is not ready yet. One of
/// `crate::ops::types::INGRESS_POINT_STATUS_VALUES`, which is generated from the model's
/// `IngressPointStatus` enum.
pub const INGRESS_POINT_STATUS_PROVISIONING: &str = "PROVISIONING";

/// The `IngressPointStatus` an ingress endpoint reports once its provisioning has fallen
/// due; see [`INGRESS_POINT_STATUS_PROVISIONING`].
pub const INGRESS_POINT_STATUS_ACTIVE: &str = "ACTIVE";

/// The `IngressPointStatus` an ingress endpoint reports once it has been CLOSED, which is one
/// of the two statuses `UpdateIngressPoint` can put an endpoint into
/// (`IngressPointStatusToUpdate`: `ACTIVE | CLOSED`).
///
/// One of `crate::ops::types::INGRESS_POINT_STATUS_VALUES`. A closed endpoint still exists and
/// is still read back, and it takes no mail: see [`IngressPointRecord::receives_mail`].
pub const INGRESS_POINT_STATUS_CLOSED: &str = "CLOSED";

/// The `IngressPointStatus` an ingress endpoint reports when its provisioning did NOT
/// succeed: no address was assigned to it, so nothing can deliver mail to it.
///
/// One of `crate::ops::types::INGRESS_POINT_STATUS_VALUES`. An endpoint only ever reports it
/// where this emulator could not open the socket the endpoint receives on
/// ([`ingress_plane::ensure_ingress_plane`]): an endpoint with no address is not ready to
/// receive mail, and `ACTIVE` would claim it is.
pub const INGRESS_POINT_STATUS_FAILED: &str = "FAILED";

/// How long after its create an ingress endpoint's `ACTIVE` status falls due.
///
/// `IngressPointStatus` declares `PROVISIONING` ahead of `ACTIVE`, so an endpoint is not
/// ready at the instant it is created and a caller reading it straight away still sees the
/// transient status. AWS states no provisioning time, so the span is CHOSEN — the same one
/// this service gives an archive job's completion ([`ARCHIVE_JOB_COMPLETION_MILLIS`]) — and
/// nothing waits for it: the instant it falls due is stored on the record and a read compares
/// the clock against it ([`IngressPointRecord::status`]).
pub const INGRESS_POINT_PROVISIONING_MILLIS: i64 = 3_000;

/// The `TlsPolicy` an ingress endpoint created without one carries, where the endpoint is not one
/// that answers authenticated senders on a public network ([`default_tls_policy`], which decides
/// between this and [`TLS_POLICY_REQUIRED`]).
///
/// The model declares no `@default` for `CreateIngressPointRequest$TlsPolicy` yet an endpoint
/// always answers connections under some policy, so a record must carry one. `OPTIONAL` is
/// the one `TlsPolicy` value (see `crate::ops::types::TLS_POLICY_VALUES`) under which no
/// sender is refused for the TLS it offers, so it is the only default that cannot reject
/// traffic the caller never asked to have rejected.
pub const DEFAULT_TLS_POLICY: &str = TLS_POLICY_OPTIONAL;

/// The `TlsPolicy` value under which a sender that offers no TLS is refused; one of
/// `crate::ops::types::TLS_POLICY_VALUES`.
pub const TLS_POLICY_REQUIRED: &str = "REQUIRED";

/// The `TlsPolicy` an ingress endpoint of `ingress_point_type` on `network_configuration` is
/// created under when the request states none.
///
/// RECORDED behaviour decides this, because the model declares no `@default`: a create that STATES
/// [`TLS_POLICY_OPTIONAL`] for an endpoint which authenticates its senders on a public network is
/// REFUSED ([`PUBLIC_AUTH_INGRESS_POINT_TLS_POLICY`]), while a create of exactly such an endpoint
/// that states no policy at all is SERVED — so the policy such an endpoint is created under is not
/// the optional one. It is [`TLS_POLICY_REQUIRED`], the policy under which the credential a sender
/// presents is never carried in the clear, which is the reason the stated-optional combination is
/// refused at all. Every other endpoint carries [`DEFAULT_TLS_POLICY`], the policy that refuses no
/// sender for the TLS it offers.
#[must_use]
pub fn default_tls_policy(
    ingress_point_type: &str,
    network_configuration: &NetworkConfiguration,
) -> &'static str {
    if refuses_public_auth_tls_policy(ingress_point_type, network_configuration, TLS_POLICY_OPTIONAL)
    {
        return TLS_POLICY_REQUIRED;
    }
    DEFAULT_TLS_POLICY
}

/// The `TlsPolicy` value under which a sender is not refused for the TLS it offers, so a
/// session may be carried in the clear; one of `crate::ops::types::TLS_POLICY_VALUES`.
pub const TLS_POLICY_OPTIONAL: &str = "OPTIONAL";

/// The `TlsPolicy` value the model documents as regional: "The FIPS value is only valid in US
/// and Canada regions" (`CreateIngressPointRequest$TlsPolicy`).
pub const TLS_POLICY_FIPS: &str = "FIPS";

/// The `IpType` of a public ingress endpoint reached over IPv4 only — the modelled `@default`
/// of `PublicNetworkConfiguration$IpType`, and one of
/// `crate::ops::types::IP_TYPE_VALUES`.
pub const IP_TYPE_IPV4: &str = "IPV4";

/// The `IngressPointType` whose doc requires an authentication configuration: "If you choose
/// an Authenticated ingress endpoint, you must configure either an SMTP password or a secret
/// ARN" (`CreateIngressPointRequest$IngressPointConfiguration`). One of
/// `crate::ops::types::INGRESS_POINT_TYPE_VALUES`.
pub const INGRESS_POINT_TYPE_AUTH: &str = "AUTH";

/// The `NetworkConfiguration` an ingress endpoint created without one carries.
///
/// DOCUMENTED, not chosen: `CreateIngressPointRequest$NetworkConfiguration` states "If not
/// specified, the default network type is IPv4-only", and `PublicNetworkConfiguration$IpType`
/// carries the modelled `@default` `IPV4`
/// (`smithy_query(query="shape",shape="PublicNetworkConfiguration")`) — so the endpoint a
/// create names no network configuration for is the public, IPv4-only one, and a read reports
/// that rather than inventing a network type or reporting none.
pub fn default_network_configuration() -> NetworkConfiguration {
    NetworkConfiguration::PublicNetworkConfiguration(PublicNetworkConfiguration {
        ip_type: IP_TYPE_IPV4.to_string(),
    })
}

/// How this service words the refusal of a PUBLIC ingress endpoint that authenticates its
/// senders and would answer them under an optional TLS policy.
///
/// The whole text is fixed: it names neither the id, the name nor the values the request
/// carried — recorded behaviour, read from the refusal `CreateIngressPoint` answers for
/// `Type` `AUTH` with `TlsPolicy` `OPTIONAL` on a public network. It is carried by the
/// modelled `ValidationException`, the client-input error such a create models.
pub const PUBLIC_AUTH_INGRESS_POINT_TLS_POLICY: &str =
    "Public Auth IngressPoint is not compatible with TlsPolicy Optional";

/// How this service words the refusal of an `UpdateIngressPoint` that asks an endpoint for a
/// `TlsPolicy` outside the two an update may ask for.
///
/// MODELLED: `UpdateIngressPointRequest$TlsPolicy` states the rule on the member itself —
/// "Valid values are REQUIRED, OPTIONAL" — so the sentence a request that broke it is refused
/// with is that rule, which leaves `TLS_POLICY_FIPS` (a policy an endpoint is CREATED under, in
/// the regions that serve it) outside what an update may name. Entirely fixed text: it quotes
/// neither the value the request carried nor the one the endpoint holds. Carried by the
/// modelled `ValidationException`, the client-input error such an update models.
pub const UPDATABLE_TLS_POLICY_VALUES: &str = "Valid values are REQUIRED, OPTIONAL.";

/// How this service words the refusal of an `UpdateIngressPoint` that asks to change the
/// `TlsPolicy` of an endpoint which is not ON one of the two policies an update may change.
///
/// MODELLED beside [`UPDATABLE_TLS_POLICY_VALUES`], from the second sentence of the same member
/// documentation: "Only ingress endpoints using REQUIRED or OPTIONAL as TlsPolicy can be
/// updated". The two are distinct refusals — one is about the value the request NAMES, this one
/// about the policy the endpoint already CARRIES — so each states its own rule, and this text is
/// fixed for the same reason the other one is.
pub const TLS_POLICY_NOT_UPDATABLE: &str =
    "Only ingress endpoints using REQUIRED or OPTIONAL as TlsPolicy can be updated.";

/// Whether an ingress endpoint of `ingress_point_type`, on `network_configuration`, answering
/// senders under `tls_policy`, is the combination this service refuses
/// ([`PUBLIC_AUTH_INGRESS_POINT_TLS_POLICY`]).
///
/// An endpoint that authenticates its senders ([`INGRESS_POINT_TYPE_AUTH`]) carries the
/// credential of the account that owns it, so where that endpoint is reachable from the
/// internet — a `PublicNetworkConfiguration`, which is also what an endpoint created without
/// a network configuration carries ([`default_network_configuration`]) — the session it is
/// authenticated over is TLS-REQUIRED: under [`TLS_POLICY_OPTIONAL`] a sender may present that
/// credential in the clear. An endpoint reached only through a VPC endpoint is not open to the
/// internet, so the combination is not refused there.
///
/// Both values are the EFFECTIVE ones — the member the request carried, or the value this
/// service records for a request that carried none — so a create that states no TLS policy at
/// all is read as the policy its endpoint would answer under rather than as no policy.
#[must_use]
pub fn refuses_public_auth_tls_policy(
    ingress_point_type: &str,
    network_configuration: &NetworkConfiguration,
    tls_policy: &str,
) -> bool {
    ingress_point_type == INGRESS_POINT_TYPE_AUTH
        && tls_policy == TLS_POLICY_OPTIONAL
        && matches!(
            network_configuration,
            NetworkConfiguration::PublicNetworkConfiguration(_)
        )
}

/// What an ingress endpoint authenticates a sender with, as this store keeps it: the
/// `IngressPointConfiguration` variant the create named.
///
/// A record holds this rather than the submitted union because the SMTP password a create may
/// carry is `@sensitive` and no operation of this service reports it back: what a read does
/// report is the VERSION the password is recorded under
/// (`IngressPointPasswordConfiguration$SmtpPasswordVersion`), so the version is what the store
/// keeps and the secret itself is not retained.
#[derive(Debug, Clone)]
pub enum IngressPointAuthRecord {
    /// An endpoint authenticated by an SMTP password, held as the instant that password was
    /// recorded — the generation marker a read reports for it; see [`smtp_password_version`].
    SmtpPassword {
        recorded_at_millis: i64,
        /// The instant the generation BEFORE the current one was recorded, for an endpoint whose
        /// password an update has replaced, and `None` for one nothing has rotated — which is
        /// what `IngressPointPasswordConfiguration$PreviousSmtpPasswordVersion` reports. The
        /// generation it marks stopped being accepted the instant the current one was recorded,
        /// so that instant is the previous generation's expiry
        /// ([`IngressPointRecord::auth_configuration`]).
        previous_recorded_at_millis: Option<i64>,
    },
    /// An endpoint whose SMTP credentials live in the Secrets Manager secret this ARN names,
    /// reported back as `IngressPointAuthConfiguration$SecretArn`.
    SecretArn(String),
    /// An endpoint authenticated by mutual TLS against the submitted trust store, reported
    /// back as `IngressPointAuthConfiguration$TlsAuthConfiguration`.
    TlsAuthConfiguration(TlsAuthConfiguration),
}

/// `IngressPointPasswordConfiguration$SmtpPasswordVersion` for the SMTP password an ingress
/// endpoint recorded at `recorded_at_millis`: that instant, in the RFC 3339 form every
/// modelled timestamp of this service travels in ([`timestamp`]).
///
/// The model types the member as a plain `String`, names it a VERSION and documents it as "The
/// current password expiry timestamp of the ingress endpoint resource", so the value a read
/// reports is a marker of the password GENERATION behind the endpoint, generated when that
/// generation is recorded: it is not the password, which is `@sensitive` and is reported by
/// nothing, it orders the way the generations do, and a caller comparing the version it last
/// saw with the one a read reports sees it change as soon as the password behind the endpoint
/// is replaced. Deriving it from the recorded instant is what makes it generated PER password
/// rather than fixed text, which would report one version for every endpoint and every
/// generation and so let no rotation be observed.
pub fn smtp_password_version(recorded_at_millis: i64) -> String {
    timestamp(recorded_at_millis)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        // Unreachable for an instant this store recorded from its own clock: the rendering
        // fails only for one outside the representable calendar range. Such an instant is
        // reported as the epoch-millisecond count itself rather than as no version at all,
        // which would claim the endpoint has no current password.
        .unwrap_or_else(|_| recorded_at_millis.to_string())
}

/// One stored ingress endpoint: the SMTP endpoint Mail Manager receives mail on, with the
/// rule set and traffic policy attached to it.
///
/// The single source of truth for every ingress-endpoint operation: `CreateIngressPoint`
/// writes it and `GetIngressPoint` reads it back.
#[derive(Debug, Clone)]
pub struct IngressPointRecord {
    pub ingress_point_id: String,
    pub ingress_point_name: String,
    pub ingress_point_arn: String,
    /// `IngressPointType` (`OPEN` | `AUTH` | `MTLS`), which the model makes **required** on
    /// the create, so a record always carries one.
    pub ingress_point_type: String,
    /// The `RuleSetId` and `TrafficPolicyId` attached to the endpoint. Both are **required**
    /// on the create and both are documented as identifying an EXISTING resource, so a record
    /// only ever names a rule set and a traffic policy this store held when it was written.
    pub rule_set_id: String,
    /// See [`Self::rule_set_id`].
    pub traffic_policy_id: String,
    /// The endpoint's `TlsPolicy`, which is [`default_tls_policy`] when the create named
    /// none.
    pub tls_policy: String,
    /// The endpoint's `NetworkConfiguration`, which is [`default_network_configuration`] when
    /// the create named none.
    pub network_configuration: NetworkConfiguration,
    /// How the endpoint authenticates a sender, or `None` for one created with no
    /// `IngressPointConfiguration` at all — an `OPEN` endpoint, which authenticates nobody, so
    /// a read reports no authentication configuration rather than an empty one.
    pub auth: Option<IngressPointAuthRecord>,
    /// The `ARecord` this endpoint publishes: "The DNS A Record that identifies your ingress
    /// endpoint. Configure your DNS Mail Exchange (MX) record with this value to route emails
    /// to Mail Manager" — the address of the SMTP socket this emulator opened for the endpoint
    /// ([`ingress_plane::ensure_ingress_plane`]), so the value a caller is handed is the
    /// address a sender dials.
    ///
    /// `None` for an endpoint this emulator could open no socket for, which has no address to
    /// publish and reports [`INGRESS_POINT_STATUS_FAILED`] rather than claiming to be ready
    /// to receive mail; see [`Self::status`].
    pub a_record: Option<String>,
    /// What an `AUTH` endpoint holds to check the SMTP `AUTH` of a sender against: the
    /// DIGEST of the `SmtpPassword` the create carried
    /// ([`::service_common::page_tokens::scope_digest`]), never the password itself, which is
    /// `@sensitive` and is reported by nothing.
    ///
    /// `None` for every other endpoint: one whose credentials live in a Secrets Manager
    /// secret, one authenticated by mutual TLS, and an `OPEN` endpoint, which authenticates
    /// nobody.
    pub smtp_password_digest: Option<String>,
    pub created_at_millis: i64,
    /// The instant the endpoint was last written, which is its creation instant until an
    /// update rewrites it — what an ingress-endpoint read reports as `LastUpdatedTimestamp`.
    pub last_updated_at_millis: i64,
    /// The instant the `ACTIVE` status the create owes this endpoint falls due,
    /// [`INGRESS_POINT_PROVISIONING_MILLIS`] after the create; see [`Self::status`].
    pub active_at_millis: i64,
    /// Whether this endpoint has been CLOSED by an update asking for that status
    /// (`UpdateIngressPointRequest$StatusToUpdate`, one of `ACTIVE | CLOSED`).
    ///
    /// A closed endpoint is still held and still read back; what it no longer does is take
    /// mail, which is why the flag is read by [`Self::status`] rather than by the endpoint's
    /// socket: one reading decides both halves of the answer.
    pub closed: bool,
    pub tags: Vec<Tag>,
}

impl IngressPointRecord {
    /// The `IngressPointStatus` this endpoint reports at `now_millis`: `PROVISIONING` until
    /// the instant its provisioning falls due, `ACTIVE` from then on, `CLOSED` for one an
    /// update has closed, and `FAILED` for an endpoint that was never given an address.
    ///
    /// Derived from the stored instant on every read, so no read has to write the transition
    /// and two readers at the same instant always agree about it. An endpoint whose
    /// provisioning assigned no address ([`Self::a_record`]) never reaches `ACTIVE`: nothing
    /// answers SMTP for it, so reporting it ready to receive mail would be a status no
    /// provisioning produced.
    pub fn status(&self, now_millis: i64) -> &'static str {
        if self.a_record.is_none() {
            return INGRESS_POINT_STATUS_FAILED;
        }
        if self.closed {
            return INGRESS_POINT_STATUS_CLOSED;
        }
        if now_millis < self.active_at_millis {
            INGRESS_POINT_STATUS_PROVISIONING
        } else {
            INGRESS_POINT_STATUS_ACTIVE
        }
    }

    /// The `ARecord` a read of this endpoint reports at `now_millis`, or `None` while there is
    /// no address to publish.
    ///
    /// An address is published from the instant the endpoint is `ACTIVE` — the state in which
    /// "AWS expects a caller to take ARecord and point an MX record at it" — and an endpoint
    /// still `PROVISIONING`, or one an update has CLOSED, publishes none, because the socket
    /// behind the name refuses mail until the provisioning it is owed has fallen due and while
    /// the endpoint is closed ([`Self::receives_mail`]).
    pub fn published_a_record(&self, now_millis: i64) -> Option<String> {
        (self.status(now_millis) == INGRESS_POINT_STATUS_ACTIVE)
            .then(|| self.a_record.clone())
            .flatten()
    }

    /// Whether this endpoint receives mail at `now_millis`: only an `ACTIVE` endpoint does.
    ///
    /// The one reading behind both halves of the answer — the address a read publishes and
    /// what the socket behind that address does with a connection — so a sender can never be
    /// served at an address no read has handed out.
    pub fn receives_mail(&self, now_millis: i64) -> bool {
        self.status(now_millis) == INGRESS_POINT_STATUS_ACTIVE
    }

    /// Whether this endpoint requires a sender to authenticate before it may send mail.
    ///
    /// `AUTH` is "an Authenticated ingress endpoint", for which a create "must configure
    /// either an SMTP password or a secret ARN"
    /// (`CreateIngressPointRequest$IngressPointConfiguration`), and `MTLS` authenticates the
    /// sender by its client certificate — so only an `OPEN` endpoint, which carries no
    /// authentication configuration at all, takes mail from an unauthenticated sender.
    pub fn authenticates_senders(&self) -> bool {
        self.auth.is_some()
    }

    /// Whether `password` is the SMTP password this endpoint authenticates a sender with.
    ///
    /// `false` for every endpoint that holds no password digest — one whose credentials live
    /// in a Secrets Manager secret, one authenticated by mutual TLS, and an `OPEN` endpoint —
    /// so an endpoint this emulator cannot check a password for admits nobody by password
    /// rather than admitting everybody. The comparison is between DIGESTS, so the password
    /// itself is not retained anywhere in this store.
    pub fn smtp_password_admits(&self, password: &str) -> bool {
        self.smtp_password_digest
            .as_deref()
            .is_some_and(|digest| digest == ::service_common::page_tokens::scope_digest(password))
    }

    /// The `IngressPointAuthConfiguration` a read reports for this endpoint, or `None` where
    /// it authenticates nobody.
    ///
    /// `include_trust_store_contents` is `GetIngressPointRequest$IncludeTrustStoreContents`
    /// resolved to a decision: "Whether to include the trust store contents in the response.
    /// Use INCLUDE to retrieve trust store certificate and CRL contents" — so the submitted
    /// `TrustStore`, whose `CAContent` and `CrlContent` are both `@sensitive`, travels only on
    /// a read that asks for it, and the mutual-TLS configuration is otherwise reported with no
    /// trust store at all.
    pub fn auth_configuration(
        &self,
        include_trust_store_contents: bool,
    ) -> Option<IngressPointAuthConfiguration> {
        Some(match self.auth.as_ref()? {
            IngressPointAuthRecord::SmtpPassword {
                recorded_at_millis,
                previous_recorded_at_millis,
            } => IngressPointAuthConfiguration {
                ingress_point_password_configuration: Some(IngressPointPasswordConfiguration {
                    smtp_password_version: Some(smtp_password_version(*recorded_at_millis)),
                    // The generation before the current one, for an endpoint whose password an
                    // update replaced; absent until something rotates it. The earlier
                    // generation stopped being accepted the instant the current one was
                    // recorded ([`Self::smtp_password_admits`] only admits the current one), so
                    // that instant is its expiry.
                    previous_smtp_password_version: previous_recorded_at_millis
                        .map(smtp_password_version),
                    previous_smtp_password_expiry_timestamp: previous_recorded_at_millis
                        .map(|_| timestamp(*recorded_at_millis)),
                }),
                ..IngressPointAuthConfiguration::default()
            },
            IngressPointAuthRecord::SecretArn(secret_arn) => IngressPointAuthConfiguration {
                secret_arn: Some(secret_arn.clone()),
                ..IngressPointAuthConfiguration::default()
            },
            IngressPointAuthRecord::TlsAuthConfiguration(configuration) => {
                IngressPointAuthConfiguration {
                    tls_auth_configuration: Some(TlsAuthConfiguration {
                        trust_store: include_trust_store_contents
                            .then(|| configuration.trust_store.clone())
                            .flatten(),
                    }),
                    ..IngressPointAuthConfiguration::default()
                }
            }
        })
    }
}

/// How an ingress-endpoint operation words the refusal of an `IngressPointId` that resolves to
/// no stored ingress endpoint.
///
/// The fixed text is "Resource <" followed by "> does not exist" — the angle brackets
/// included — and the one variable part is the id the request named, copied verbatim between
/// them: recorded behaviour, read from the refusal `GetIngressPoint` answers for an id no
/// endpoint of this account carries. The sentence names the RESOURCE rather than the resource
/// kind, which is how this surface words it; the kinds whose recordings name themselves keep
/// their own sentence ([`rule_set_not_found_message`], [`relay_not_found_message`],
/// [`traffic_policy_not_found_message`]). Carried by the modelled `ResourceNotFoundException`
/// ("Occurs when a requested resource is not found").
pub fn ingress_point_not_found_message(ingress_point_id: &str) -> String {
    format!("Resource <{ingress_point_id}> does not exist")
}

/// The most relays this emulator keeps, i.e. its per-account relay quota.
///
/// `CreateRelay` models `ServiceQuotaExceededException` ("Occurs when an operation exceeds a
/// predefined service quota or limit") precisely because the real service caps the resource.
/// The model does not state the number, so this value is CHOSEN on the same reasoning as
/// [`MAX_ARCHIVES`]: large enough that ordinary use never reaches it, small enough that a
/// caller cannot grow the process's memory without limit. It bounds the whole relay side of
/// the store: `relays` holds one entry per live relay, and `relay_idempotency` is only
/// written on a create that succeeded.
pub const MAX_RELAYS: usize = 100;

/// One stored relay: the SMTP destination Mail Manager hands a message to — "the relay
/// resource … specify the destination server and the credentials it is reached with" (the
/// model's `Relay` doc).
///
/// The single source of truth for every relay operation: `CreateRelay` writes it and
/// `GetRelay` reads it back. The model declares no status member for a relay, so a created
/// one is immediately usable — there is no transition for the clock to owe.
#[derive(Debug, Clone)]
pub struct RelayRecord {
    pub relay_id: String,
    pub relay_name: String,
    pub relay_arn: String,
    /// `ServerName` and `ServerPort`: the destination the relay delivers to, stored exactly
    /// as they were submitted because `GetRelay` reports them back.
    pub server_name: String,
    pub server_port: i32,
    /// `Authentication`, the union naming either the Secrets Manager secret the relay's SMTP
    /// credentials live in or the empty structure that says the destination needs none. The
    /// model makes it **required** on the create, so a record always carries one.
    pub authentication: RelayAuthentication,
    pub created_at_millis: i64,
    /// The instant the relay was last written, which is its creation instant until an update
    /// rewrites it — what a relay read reports as `LastModifiedTimestamp`.
    pub last_modified_at_millis: i64,
    pub tags: Vec<Tag>,
}

/// How a relay operation words the refusal of a `RelayId` that resolves to no stored relay.
///
/// The fixed text is "Relay does not exist: " and the one variable part is the id the request
/// named, copied verbatim — recorded behaviour, read from the refusal `GetRelay` answers for a
/// relay that has been deleted (in the behavioral corpus `simparity-behavioral-aws-v1`, check
/// `cloudformation__mailmanager.deploy-mailmanager-addresslist-archive-relay-functional`) —
/// carried by the modelled `ResourceNotFoundException` ("Occurs when a requested resource is
/// not found"). The wording is per RESOURCE KIND, exactly as
/// [`rule_set_not_found_message`]'s is.
pub fn relay_not_found_message(relay_id: &str) -> String {
    format!("Relay does not exist: {relay_id}")
}

/// How `CreateAddressList` words the refusal of an `AddressListName` another address list of
/// this account already holds.
///
/// The fixed text is "SimpleAddressList name " followed by " already exists in account ", and
/// the two variable parts are the name the request asked for, copied verbatim, and the
/// account that holds the list already using it — the one account this emulator presents
/// ([`::engine::emulator_account_id()`]), which is also the account segment of every
/// [`address_list_arn`] it mints. Carried by the modelled `ConflictException` ("The request
/// configuration has conflicts"), whose `@httpError` is 409.
pub fn address_list_name_in_use_message(address_list_name: &str) -> String {
    format!(
        "SimpleAddressList name {address_list_name} already exists in account {}",
        ::engine::emulator_account_id()
    )
}

/// How a tag read words the refusal of a `ResourceArn` that addresses no resource this
/// service holds.
///
/// The fixed text is "Could not find resource with arn " and the one variable part is the ARN
/// the request named, copied verbatim — the shape every resource lookup of this service
/// states a miss in (see [`address_list_not_found_message`] and
/// [`rule_set_not_found_message`]), carried by the modelled `ResourceNotFoundException`
/// ("Occurs when a requested resource is not found"). The ARN is the handle rather than an id
/// because `TaggableResourceArn` is one member over every taggable resource of this service.
pub fn taggable_resource_not_found_message(resource_arn: &str) -> String {
    format!("Could not find resource with arn {resource_arn}")
}

/// Per-service state for com-amazonaws-mailmanager-mailmanagersvc. A handler reaches it through [`service_state`].
///
/// Every map is a `BTreeMap`, so `ListArchives` walks the archives in one stable,
/// deterministic order and a pagination token can name the next key to resume from.
///
/// BOUNDED: every create refuses a request that would take its own resource map past that
/// resource's quota — `archives` past [`MAX_ARCHIVES`], `address_lists` past
/// [`MAX_ADDRESS_LISTS`], `import_jobs` past [`MAX_IMPORT_JOBS`], `rule_sets` past
/// [`MAX_RULE_SETS`], `traffic_policies` past [`MAX_TRAFFIC_POLICIES`], `relays` past
/// [`MAX_RELAYS`] and `ingress_points` past [`MAX_INGRESS_POINTS`] — and every other map
/// carries at most one entry per LIVE resource, so no caller can grow this store without
/// limit. The `ClientToken` maps are what make that claim need keeping rather than merely
/// stating: a token is recorded against the resource its create minted, so a delete that frees
/// the resource drops it again ([`ComAmazonawsMailmanagerMailmanagersvcState::prune_idempotency_tokens`],
/// which every delete calls, beside the archive-side pruning
/// [`ComAmazonawsMailmanagerMailmanagersvcState::purge_permanently_deleted`] does when an
/// archive's window elapses). A create/delete cycle therefore leaves nothing resident behind
/// it, whatever token a caller chose.
#[derive(Debug, Default)]
pub struct ComAmazonawsMailmanagerMailmanagersvcState {
    /// Archives by `ArchiveId`.
    pub archives: BTreeMap<String, ArchiveRecord>,
    /// `ArchiveName` -> `ArchiveId`; the index behind the name-uniqueness
    /// `ConflictException`.
    pub archive_names: BTreeMap<String, String>,
    /// `ClientToken` -> the create it completed; what makes a retried `CreateArchive`
    /// return the id the first call minted instead of creating a second archive.
    pub idempotency: BTreeMap<String, IdempotentCreate>,
    /// Monotonic counter feeding [`ComAmazonawsMailmanagerMailmanagersvcState::mint_archive_id`];
    /// it is what makes a minted id unique even within one clock tick.
    pub archive_sequence: u64,
    /// Address lists by `AddressListId`.
    pub address_lists: BTreeMap<String, AddressListRecord>,
    /// `AddressListName` -> `AddressListId`; the index behind the name-uniqueness
    /// `ConflictException`.
    pub address_list_names: BTreeMap<String, String>,
    /// `ClientToken` -> the `CreateAddressList` it completed. Separate from
    /// [`Self::idempotency`] so a token recorded for one resource is never read as a retry
    /// of a create of the other.
    pub address_list_idempotency: BTreeMap<String, IdempotentCreate>,
    /// Monotonic counter feeding
    /// [`ComAmazonawsMailmanagerMailmanagersvcState::mint_address_list_id`]; see
    /// [`Self::archive_sequence`].
    pub address_list_sequence: u64,
    /// Address-list import jobs by `JobId`.
    pub import_jobs: BTreeMap<String, ImportJobRecord>,
    /// `ClientToken` -> the `CreateAddressListImportJob` it completed. Separate from the
    /// other two token maps so a token recorded for one resource is never read as a retry
    /// of a create of another.
    pub import_job_idempotency: BTreeMap<String, IdempotentCreate>,
    /// Monotonic counter feeding
    /// [`ComAmazonawsMailmanagerMailmanagersvcState::mint_import_job_id`]; see
    /// [`Self::archive_sequence`].
    pub import_job_sequence: u64,
    /// The secret the upload token of an import job's published locator is authenticated
    /// under; see [`import_job_upload_token`].
    ///
    /// Its own key, separate from [`Self::page_token_key`], so a value minted for one
    /// purpose is never read as the other.
    pub import_job_upload_key: PageTokenKey,
    /// The secret the download token of an archived message's published locator is
    /// authenticated under; see
    /// [`archived_message_download::download_token`].
    ///
    /// Its own key, for the same reason [`Self::import_job_upload_key`] is its own: a value
    /// minted to address one plane is never read as a value addressing another.
    pub archived_message_download_key: PageTokenKey,
    /// Archive search jobs by `SearchId`, across every archive.
    ///
    /// A `BTreeMap`, so `ListArchiveSearches` walks one archive's jobs in one stable order
    /// and a continuation token can name the `SearchId` to resume at. Bounded by
    /// [`MAX_ARCHIVE_SEARCHES`].
    pub archive_searches: BTreeMap<String, SearchJobRecord>,
    /// Monotonic counter feeding
    /// [`ComAmazonawsMailmanagerMailmanagersvcState::mint_search_id`]; see
    /// [`Self::archive_sequence`].
    pub archive_search_sequence: u64,
    /// Archive export jobs by `ExportId`, across every archive — the jobs
    /// `ListArchiveExports` reports. Ordered and keyed exactly as [`Self::archive_searches`]
    /// is, and written by `StartArchiveExport`, which is still a scaffold: an archive on
    /// which no export has been started has none, which is a listing of zero jobs and not a
    /// failure.
    pub archive_exports: BTreeMap<String, ExportJobRecord>,
    /// Archived email messages by `ArchivedMessageId`, across every archive — what an
    /// archive search searches.
    ///
    /// Ordered and keyed exactly as [`Self::archive_searches`] is, and written by mail
    /// REACHING an archive, through the one writer both ways go through
    /// ([`configuration_set_archiving::deposit`]): the rule set an ingress endpoint accepted a
    /// message through archives it ([`rule_set_execution::deliver_message`]), and a send
    /// through an SES configuration set that archives deposits it
    /// ([`configuration_set_archiving::archive_sent_message`]). An
    /// archive nothing has been archived into holds none, which is a search that matches zero
    /// messages and not a failure. Bounded per archive by
    /// [`MAX_ARCHIVED_MESSAGES_PER_ARCHIVE`], and by the archives it belongs to: a message of
    /// a permanently deleted archive goes with it.
    pub archived_messages: BTreeMap<String, ArchivedMessageRecord>,
    /// Monotonic counter feeding
    /// [`ComAmazonawsMailmanagerMailmanagersvcState::mint_archived_message_id`]; see
    /// [`Self::archive_sequence`].
    pub archived_message_sequence: u64,
    /// The secret THIS store's pagination tokens are authenticated under; see
    /// [`encode_page_token`].
    pub page_token_key: PageTokenKey,
    /// Rule sets by `RuleSetId`.
    ///
    /// A `BTreeMap`, so `ListRuleSets` walks them in one stable, deterministic order and a
    /// continuation token can name the next key to resume from. Bounded by
    /// [`MAX_RULE_SETS`].
    pub rule_sets: BTreeMap<String, RuleSetRecord>,
    /// `ClientToken` -> the `CreateRuleSet` it completed. Separate from the other token maps
    /// so a token recorded for one resource is never read as a retry of a create of another.
    pub rule_set_idempotency: BTreeMap<String, IdempotentCreate>,
    /// Monotonic counter feeding
    /// [`ComAmazonawsMailmanagerMailmanagersvcState::mint_rule_set_id`]; see
    /// [`Self::archive_sequence`].
    pub rule_set_sequence: u64,
    /// Traffic policies by `TrafficPolicyId`.
    ///
    /// A `BTreeMap`, so `ListTrafficPolicies` walks them in one stable, deterministic order
    /// and a continuation token can name the next key to resume from. Bounded by
    /// [`MAX_TRAFFIC_POLICIES`].
    pub traffic_policies: BTreeMap<String, TrafficPolicyRecord>,
    /// `ClientToken` -> the `CreateTrafficPolicy` it completed. Separate from the other token
    /// maps so a token recorded for one resource is never read as a retry of a create of
    /// another.
    pub traffic_policy_idempotency: BTreeMap<String, IdempotentCreate>,
    /// Monotonic counter feeding
    /// [`ComAmazonawsMailmanagerMailmanagersvcState::mint_traffic_policy_id`]; see
    /// [`Self::archive_sequence`].
    pub traffic_policy_sequence: u64,
    /// Relays by `RelayId`.
    ///
    /// A `BTreeMap`, so `ListRelays` walks them in one stable, deterministic order and a
    /// continuation token can name the next key to resume from. Bounded by [`MAX_RELAYS`].
    pub relays: BTreeMap<String, RelayRecord>,
    /// `RelayName` -> `RelayId`; the index behind the name-uniqueness `ConflictException`.
    pub relay_names: BTreeMap<String, String>,
    /// `ClientToken` -> the `CreateRelay` it completed. Separate from the other token maps so
    /// a token recorded for one resource is never read as a retry of a create of another.
    pub relay_idempotency: BTreeMap<String, IdempotentCreate>,
    /// Monotonic counter feeding
    /// [`ComAmazonawsMailmanagerMailmanagersvcState::mint_relay_id`]; see
    /// [`Self::archive_sequence`].
    pub relay_sequence: u64,
    /// Ingress endpoints by `IngressPointId`.
    ///
    /// A `BTreeMap`, so `ListIngressPoints` walks them in one stable, deterministic order and
    /// a continuation token can name the next key to resume from. Bounded by
    /// [`MAX_INGRESS_POINTS`].
    pub ingress_points: BTreeMap<String, IngressPointRecord>,
    /// `ClientToken` -> the `CreateIngressPoint` it completed. Separate from the other token
    /// maps so a token recorded for one resource is never read as a retry of a create of
    /// another.
    pub ingress_point_idempotency: BTreeMap<String, IdempotentCreate>,
    /// Monotonic counter feeding
    /// [`ComAmazonawsMailmanagerMailmanagersvcState::mint_ingress_point_id`]; see
    /// [`Self::archive_sequence`].
    pub ingress_point_sequence: u64,
    /// The SMTP socket each ingress endpoint receives mail on, by `IngressPointId` — one per
    /// endpoint, because the address is what tells one endpoint's mail from another's.
    ///
    /// Opened by `CreateIngressPoint` ([`ingress_plane::ensure_ingress_plane`]) and held here
    /// for exactly as long as the endpoint is: dropping the entry closes the port and severs
    /// every connection on it, so an endpoint this store no longer holds has no address
    /// answering for it. Bounded by [`MAX_INGRESS_POINTS`], the quota on the endpoints
    /// themselves.
    pub ingress_planes: BTreeMap<String, ingress_plane::IngressPlane>,
}

impl ComAmazonawsMailmanagerMailmanagersvcState {
    /// Drop every recorded `ClientToken` whose resource this store no longer holds.
    ///
    /// A token is recorded only against a create that SUCCEEDED, so it names exactly one
    /// resource; once that resource is gone the token names nothing, and answering a later
    /// retry with the id of a resource nothing can resolve is not an outcome the first call
    /// had. Pruning by LIVENESS rather than by the id a caller just deleted is what makes the
    /// store's bound hold as a property of the data rather than of each delete handler
    /// remembering to say it: after this call every token map carries at most one entry per
    /// live resource, and the live maps are themselves capped by the per-resource quotas
    /// ([`MAX_RULE_SETS`] and the rest), so repeated create/delete cycles cannot grow the
    /// process.
    ///
    /// Called by every delete of this service. The archive side is pruned the same way when an
    /// archive's pending-deletion window elapses ([`Self::purge_permanently_deleted`]), and an
    /// import job outlives the address list it was created for by design (the job keeps naming
    /// a list that no longer resolves), so its token is kept for exactly as long as the job is.
    pub fn prune_idempotency_tokens(&mut self) {
        let Self {
            archives,
            idempotency,
            address_lists,
            address_list_idempotency,
            import_jobs,
            import_job_idempotency,
            rule_sets,
            rule_set_idempotency,
            traffic_policies,
            traffic_policy_idempotency,
            relays,
            relay_idempotency,
            ingress_points,
            ingress_point_idempotency,
            ..
        } = self;
        idempotency.retain(|_, create| archives.contains_key(&create.resource_id));
        address_list_idempotency
            .retain(|_, create| address_lists.contains_key(&create.resource_id));
        import_job_idempotency.retain(|_, create| import_jobs.contains_key(&create.resource_id));
        rule_set_idempotency.retain(|_, create| rule_sets.contains_key(&create.resource_id));
        traffic_policy_idempotency
            .retain(|_, create| traffic_policies.contains_key(&create.resource_id));
        relay_idempotency.retain(|_, create| relays.contains_key(&create.resource_id));
        ingress_point_idempotency
            .retain(|_, create| ingress_points.contains_key(&create.resource_id));
    }

    /// Materialise the removals the clock already owes: drop every archive whose
    /// pending-deletion window has elapsed, along with its name and idempotency index
    /// entries.
    ///
    /// Called by the reporting operations too. That is the one write a read is allowed:
    /// the archive was due to be gone at this instant whether or not anybody called, so
    /// applying it here cannot change what a later caller would otherwise have seen.
    pub fn purge_permanently_deleted(&mut self, now_millis: i64) {
        let expired: Vec<String> = self
            .archives
            .values()
            .filter(|record| {
                record
                    .pending_deletion_at_millis
                    .is_some_and(|due| due <= now_millis)
            })
            .map(|record| record.archive_id.clone())
            .collect();
        if expired.is_empty() {
            return;
        }
        for id in &expired {
            if let Some(record) = self.archives.remove(id) {
                // Only drop the name index entry if it still points at THIS archive: a
                // later archive may legitimately have taken the freed name.
                if self.archive_names.get(&record.archive_name) == Some(&record.archive_id) {
                    self.archive_names.remove(&record.archive_name);
                }
            }
        }
        let live: std::collections::BTreeSet<String> = self.archives.keys().cloned().collect();
        self.idempotency
            .retain(|_, create| live.contains(&create.resource_id));
        // A job belongs to its archive: once the archive is permanently gone there is
        // nothing left for a search or an export of it to report on.
        self.archive_searches
            .retain(|_, job| live.contains(&job.archive_id));
        self.archive_exports
            .retain(|_, job| live.contains(&job.archive_id));
        // "The archive and all of its contents will be permanently deleted": the mail the
        // archive held goes with it, so a search can never report a message of an archive
        // that is gone.
        self.archived_messages
            .retain(|_, message| live.contains(&message.archive_id));
    }

    /// Whether this store serves archive-scoped job operations (an archive search, an
    /// archive export) on `archive_id`, and why not when it does not.
    ///
    /// Shared by every operation that names an archive to start or report a job on, so the
    /// four of them resolve one `ArchiveId` the same way: an id that is stored and `ACTIVE`
    /// is served, and the two ways it is not are told apart for the caller.
    pub fn check_archive_for_job(&self, archive_id: &str) -> Result<(), ArchiveJobRefusal> {
        match self.archives.get(archive_id) {
            None => Err(ArchiveJobRefusal::NotFound),
            Some(record) if record.archive_state != ARCHIVE_STATE_ACTIVE => {
                Err(ArchiveJobRefusal::NotActive)
            }
            Some(_) => Ok(()),
        }
    }

    /// Mint a fresh `ArchiveId`: the [`ARCHIVE_ID_PREFIX`] and 32 lowercase hex characters
    /// (see [`mint_id`]).
    ///
    /// 34 characters of `a-` and word characters, which satisfy BOTH shapes the identifier
    /// travels as: `ArchiveIdString`'s modelled 1..66 length, which `CreateArchive` returns
    /// it through, and `ArchiveId`'s 3..66 length and `^a-[\w]{1,64}$` pattern, which every
    /// archive-scoped job operation takes it back through.
    pub fn mint_archive_id(&mut self, now_millis: i64) -> String {
        self.archive_sequence = self.archive_sequence.wrapping_add(1);
        mint_prefixed_id(IdKind::Archive, self.archive_sequence, now_millis)
    }

    /// Mint a fresh `AddressListId`, the same way [`Self::mint_archive_id`] mints an
    /// archive id: 32 lowercase hex characters, which satisfy `AddressListId`'s modelled
    /// 1..255 length and `^[a-zA-Z0-9-]+$` pattern.
    pub fn mint_address_list_id(&mut self, now_millis: i64) -> String {
        self.address_list_sequence = self.address_list_sequence.wrapping_add(1);
        mint_id(IdKind::AddressList, self.address_list_sequence, now_millis)
    }

    /// Mint a fresh import-job `JobId`, the same way [`Self::mint_archive_id`] mints an
    /// archive id: 32 lowercase hex characters, which satisfy `JobId`'s modelled 1..255
    /// length and `^[a-zA-Z0-9-]+$` pattern.
    pub fn mint_import_job_id(&mut self, now_millis: i64) -> String {
        self.import_job_sequence = self.import_job_sequence.wrapping_add(1);
        mint_id(IdKind::ImportJob, self.import_job_sequence, now_millis)
    }

    /// The search job `search_id` names, if this store still serves it, and why it does not
    /// when it does not.
    ///
    /// Shared by the two search reads, so one `SearchId` resolves the same way for both,
    /// and it tells the two refusals apart: an id this store holds no job for is
    /// [`SearchReadRefusal::UnknownSearchId`], while a job whose archive is gone or no
    /// longer [`ARCHIVE_STATE_ACTIVE`] is held but unreachable
    /// ([`SearchReadRefusal::SearchGone`]).
    pub fn resolve_search_job(
        &self,
        search_id: &str,
    ) -> Result<&SearchJobRecord, SearchReadRefusal> {
        let job = self
            .archive_searches
            .get(search_id)
            .ok_or(SearchReadRefusal::UnknownSearchId)?;
        match self.check_archive_for_job(&job.archive_id) {
            Ok(()) => Ok(job),
            Err(_) => Err(SearchReadRefusal::SearchGone),
        }
    }

    /// The rows a COMPLETED archive search reports: the messages of the archive it searched
    /// whose received instant is inside the job's range and which the job's filters admit,
    /// most recently received first, capped at the job's `MaxResults`.
    ///
    /// Computed from the store on every read rather than frozen when the job completed:
    /// the two are the same answer, because a message is archived by mail arriving and the
    /// range a job searches is fixed when it is submitted.
    ///
    /// The ORDER is CHOSEN — the model publishes none — but it is total: two messages
    /// received in the same millisecond are ordered by their id, so one job reports one
    /// stable sequence of rows and the cap always drops the same messages.
    pub fn search_rows(&self, job: &SearchJobRecord) -> Vec<Row> {
        // A bound this emulator cannot represent as an instant cannot exclude anything:
        // such a range is read as open at that end.
        let from = job.from_timestamp.to_millis().unwrap_or(i64::MIN);
        let to = job.to_timestamp.to_millis().unwrap_or(i64::MAX);
        let mut matching: Vec<&ArchivedMessageRecord> = self
            .archived_messages
            .values()
            .filter(|message| {
                message.archive_id == job.archive_id
                    && (from..=to).contains(&message.received_at_millis)
                    && message.admitted_by(job.filters.as_ref())
            })
            .collect();
        matching.sort_by(|left, right| {
            right
                .received_at_millis
                .cmp(&left.received_at_millis)
                .then_with(|| left.archived_message_id.cmp(&right.archived_message_id))
        });
        matching
            .into_iter()
            .take(usize::try_from(job.max_results).unwrap_or(0))
            .map(ArchivedMessageRecord::row)
            .collect()
    }

    /// Mint a fresh `SearchId`, the same way [`Self::mint_archive_id`] mints an archive id:
    /// 32 lowercase hex characters, well inside `SearchId`'s modelled 1..64 length (the
    /// shape declares no pattern).
    pub fn mint_search_id(&mut self, now_millis: i64) -> String {
        self.archive_search_sequence = self.archive_search_sequence.wrapping_add(1);
        mint_id(IdKind::ArchiveSearch, self.archive_search_sequence, now_millis)
    }

    /// Mint a fresh `ArchivedMessageId` for a message arriving in an archive, the same way
    /// [`Self::mint_archive_id`] mints an archive id: 32 lowercase hex characters, which
    /// `ArchivedMessageId` (a plain string with neither a length nor a pattern) accepts and
    /// which every archive read takes a message by.
    pub fn mint_archived_message_id(&mut self, now_millis: i64) -> String {
        self.archived_message_sequence = self.archived_message_sequence.wrapping_add(1);
        mint_id(
            IdKind::ArchivedMessage,
            self.archived_message_sequence,
            now_millis,
        )
    }

    /// Mint a fresh `RuleSetId`: the [`RULE_SET_ID_PREFIX`] this resource kind is identified by
    /// and 32 lowercase hex characters (see [`mint_id`]).
    ///
    /// 35 characters, well inside `RuleSetId`'s modelled 1..100 length (the shape declares no
    /// pattern), and in the form every read takes a rule-set id back by.
    pub fn mint_rule_set_id(&mut self, now_millis: i64) -> String {
        self.rule_set_sequence = self.rule_set_sequence.wrapping_add(1);
        mint_prefixed_id(IdKind::RuleSet, self.rule_set_sequence, now_millis)
    }

    /// Mint a fresh `TrafficPolicyId`, the same way [`Self::mint_rule_set_id`] mints a rule-set
    /// id: the [`TRAFFIC_POLICY_ID_PREFIX`] this resource kind is identified by and 32 lowercase
    /// hex characters, well inside `TrafficPolicyId`'s modelled 1..100 length.
    pub fn mint_traffic_policy_id(&mut self, now_millis: i64) -> String {
        self.traffic_policy_sequence = self.traffic_policy_sequence.wrapping_add(1);
        mint_prefixed_id(
            IdKind::TrafficPolicy,
            self.traffic_policy_sequence,
            now_millis,
        )
    }

    /// Mint a fresh `RelayId`, the same way [`Self::mint_archive_id`] mints an archive id: 32
    /// lowercase hex characters, which satisfy `RelayId`'s modelled 1..100 length and
    /// `^[a-zA-Z0-9-]+$` pattern.
    pub fn mint_relay_id(&mut self, now_millis: i64) -> String {
        self.relay_sequence = self.relay_sequence.wrapping_add(1);
        mint_id(IdKind::Relay, self.relay_sequence, now_millis)
    }

    /// Mint a fresh `IngressPointId`, the same way [`Self::mint_rule_set_id`] mints a rule-set
    /// id: the [`INGRESS_POINT_ID_PREFIX`] this resource kind is identified by and 32 lowercase
    /// hex characters, well inside `IngressPointId`'s modelled 1..100 length.
    pub fn mint_ingress_point_id(&mut self, now_millis: i64) -> String {
        self.ingress_point_sequence = self.ingress_point_sequence.wrapping_add(1);
        mint_prefixed_id(
            IdKind::IngressPoint,
            self.ingress_point_sequence,
            now_millis,
        )
    }

    /// The tags of the Mail Manager resource `resource_arn` addresses, or `None` where this
    /// store holds no resource under that ARN.
    ///
    /// `TaggableResourceArn` is one member over every taggable resource of this service, so
    /// one lookup resolves it: the ARN is matched against the one each record carries, which
    /// is the value that resource's own read reports. The ARNs are distinct across the kinds —
    /// each carries its own resource-type segment ([`address_list_arn`], [`archive_arn`],
    /// [`relay_arn`], [`rule_set_arn`], [`traffic_policy_arn`]) — so at most one record can
    /// match.
    pub fn tags_of_resource(&self, resource_arn: &str) -> Option<&[Tag]> {
        if let Some(record) = self
            .address_lists
            .values()
            .find(|record| record.address_list_arn == resource_arn)
        {
            return Some(&record.tags);
        }
        if let Some(record) = self
            .archives
            .values()
            .find(|record| record.archive_arn == resource_arn)
        {
            return Some(&record.tags);
        }
        if let Some(record) = self
            .relays
            .values()
            .find(|record| record.relay_arn == resource_arn)
        {
            return Some(&record.tags);
        }
        if let Some(record) = self
            .rule_sets
            .values()
            .find(|record| record.rule_set_arn == resource_arn)
        {
            return Some(&record.tags);
        }
        if let Some(record) = self
            .traffic_policies
            .values()
            .find(|record| record.traffic_policy_arn == resource_arn)
        {
            return Some(&record.tags);
        }
        self.ingress_points
            .values()
            .find(|record| record.ingress_point_arn == resource_arn)
            .map(|record| record.tags.as_slice())
    }

    /// The tag set of the Mail Manager resource `resource_arn` addresses, to WRITE, or `None`
    /// where this store holds no resource under that ARN.
    ///
    /// The write side of [`Self::tags_of_resource`], resolving the ARN exactly the way the read
    /// does — the same records, in the same order — so a tag write and the tag read that
    /// follows it always reach the one tag set the resource carries. The tags live INSIDE the
    /// resource's own record, so there is no second copy for the two to disagree about and
    /// deleting the resource takes its tags along.
    fn tags_of_resource_mut(&mut self, resource_arn: &str) -> Option<&mut Vec<Tag>> {
        if let Some(record) = self
            .address_lists
            .values_mut()
            .find(|record| record.address_list_arn == resource_arn)
        {
            return Some(&mut record.tags);
        }
        if let Some(record) = self
            .archives
            .values_mut()
            .find(|record| record.archive_arn == resource_arn)
        {
            return Some(&mut record.tags);
        }
        if let Some(record) = self
            .relays
            .values_mut()
            .find(|record| record.relay_arn == resource_arn)
        {
            return Some(&mut record.tags);
        }
        if let Some(record) = self
            .rule_sets
            .values_mut()
            .find(|record| record.rule_set_arn == resource_arn)
        {
            return Some(&mut record.tags);
        }
        if let Some(record) = self
            .traffic_policies
            .values_mut()
            .find(|record| record.traffic_policy_arn == resource_arn)
        {
            return Some(&mut record.tags);
        }
        self.ingress_points
            .values_mut()
            .find(|record| record.ingress_point_arn == resource_arn)
            .map(|record| &mut record.tags)
    }

    /// Set every tag of `tags` on the Mail Manager resource `resource_arn` addresses.
    ///
    /// A tag set is keyed by `TagKey`, so a key the resource already carries has its value
    /// REPLACED where it stands and a key it does not carry is appended: the write adds to the
    /// tag set rather than replacing it, writing one key twice leaves one entry, and the
    /// entries a caller has already read keep the positions it read them in (the modelled
    /// member is a list, so the order is observable).
    ///
    /// `Err(TagWriteRefusal::NotFound)` where this store holds no resource under that ARN, and
    /// `Err(TagWriteRefusal::QuotaExceeded)` where the write would take the resource past
    /// [`MAX_TAGS_PER_RESOURCE`]; a refused write stores nothing.
    pub fn apply_tags(&mut self, resource_arn: &str, tags: &[Tag]) -> Result<(), TagWriteRefusal> {
        let Some(stored) = self.tags_of_resource_mut(resource_arn) else {
            return Err(TagWriteRefusal::NotFound);
        };

        // Merged beside the stored set, so a write this refuses leaves the resource with the
        // tags it had.
        let mut merged = stored.clone();
        for tag in tags {
            match merged.iter_mut().find(|held| held.key == tag.key) {
                Some(held) => held.value = tag.value.clone(),
                None => merged.push(tag.clone()),
            }
        }
        if merged.len() > MAX_TAGS_PER_RESOURCE {
            return Err(TagWriteRefusal::QuotaExceeded);
        }

        *stored = merged;
        Ok(())
    }

    /// Remove every tag whose key is in `tag_keys` from the Mail Manager resource `resource_arn`
    /// addresses.
    ///
    /// A key the resource does not carry is already in the state the caller asks for, so it is
    /// simply not removed — which is what makes the removal `@idempotent`, as the model declares
    /// it. The keys the resource keeps stay in the order they were in, so a removal does not
    /// re-describe the tags a caller has already read.
    ///
    /// `false` where this store holds no resource under that ARN; a removal has no ceiling of
    /// its own to refuse.
    pub fn remove_tags(&mut self, resource_arn: &str, tag_keys: &[String]) -> bool {
        let Some(stored) = self.tags_of_resource_mut(resource_arn) else {
            return false;
        };
        stored.retain(|held| !tag_keys.contains(&held.key));
        true
    }
}

/// Why a tag write refuses the resource it was handed; see
/// [`ComAmazonawsMailmanagerMailmanagersvcState::apply_tags`]. The wording of the refusal is
/// built by the handler, because each tag operation models its own error enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagWriteRefusal {
    /// No taggable resource of this service is stored under that ARN.
    NotFound,
    /// A resource is stored, but the write would take it past [`MAX_TAGS_PER_RESOURCE`].
    QuotaExceeded,
}

/// Which KIND of resource an id is minted for.
///
/// Every kind counts its own sequence, so the first archive, the first rule set and the
/// first ingress point of a store all carry sequence 1: without the kind, two resources of
/// different kinds created in the same millisecond mint the SAME id — which a read that
/// takes an id as its continuation token (`ListIngressPoints`) then answers a page for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IdKind {
    Archive = 1,
    AddressList = 2,
    ImportJob = 3,
    ArchiveSearch = 4,
    ArchivedMessage = 5,
    RuleSet = 6,
    TrafficPolicy = 7,
    Relay = 8,
    IngressPoint = 9,
}

impl IdKind {
    /// The TYPE PREFIX an identifier of this kind carries, and the empty string for a kind whose
    /// identifiers carry none.
    ///
    /// Owned by the kind, so an identifier's prefix is decided in ONE place: a kind added to this
    /// enum cannot be minted with the prefix forgotten. Which kinds carry one is stated beside
    /// each prefix ([`ARCHIVE_ID_PREFIX`], [`RULE_SET_ID_PREFIX`], [`TRAFFIC_POLICY_ID_PREFIX`],
    /// [`INGRESS_POINT_ID_PREFIX`]); a kind no recording and no modelled pattern shows a prefixed
    /// form for carries none rather than an invented one.
    const fn prefix(self) -> &'static str {
        match self {
            Self::Archive => ARCHIVE_ID_PREFIX,
            Self::RuleSet => RULE_SET_ID_PREFIX,
            Self::TrafficPolicy => TRAFFIC_POLICY_ID_PREFIX,
            Self::IngressPoint => INGRESS_POINT_ID_PREFIX,
            Self::AddressList
            | Self::ImportJob
            | Self::ArchiveSearch
            | Self::ArchivedMessage
            | Self::Relay => "",
        }
    }
}

/// The identifier handed out for the `sequence`-th resource of the kind `kind`: that kind's own
/// type prefix ([`IdKind::prefix`]) and the 32 lowercase hex characters [`mint_id`] mints.
fn mint_prefixed_id(kind: IdKind, sequence: u64, now_millis: i64) -> String {
    format!("{}{}", kind.prefix(), mint_id(kind, sequence, now_millis))
}

/// The identifier minted for the `sequence`-th resource of the kind `kind`: 32 lowercase hex
/// characters.
///
/// The low half is a bijection of that kind and its per-kind sequence number — the two are
/// packed into one integer, the kind above the counter, and [`splitmix64`] is injective — so
/// two resources can never share an id, whether or not they are of the same kind; the high
/// half mixes in the creation instant so ids are not consecutive and a caller cannot derive
/// the next one from the last.
fn mint_id(kind: IdKind, sequence: u64, now_millis: i64) -> String {
    // The kind sits in the top sixteen bits, which no per-kind counter of a store this size
    // can reach, so the packing stays injective.
    let counted = sequence ^ ((kind as u64) << 48);
    let high = splitmix64((now_millis as u64) ^ counted.rotate_left(32));
    let low = splitmix64(counted);
    format!("{high:016x}{low:016x}")
}

/// The secret this service's page tokens are authenticated under — the shared one every
/// paginated read of this emulator uses, so no two services disagree about what makes a
/// continuation token one the service ISSUED.
///
/// A continuation token carries the position itself (there is no page kept on the side to
/// look up), so only the authenticator over that position tells a token this store minted
/// from one a caller wrote: a paginated read can then refuse a value it did not issue
/// instead of serving a page from a position the caller chose. A token minted under another
/// store's key — another emulator process, a restarted one — names no position here either.
pub use ::service_common::page_tokens::PageTokenKey;

/// Encode `cursor` as an opaque `NextToken` this store can later recognise as its own: the
/// authenticated bytes of the cursor, hex-encoded.
///
/// Hex is this service's spelling for an opaque token — it is what makes the value one a
/// caller round-trips rather than constructs. The widest cursor is an `Address` (320 bytes
/// at most), so the token is at most 704 characters, inside `PaginationToken`'s modelled
/// 1..2048 length.
pub fn encode_page_token(key: &PageTokenKey, cursor: &str) -> String {
    ::hex::encode(key.mint(cursor))
}

/// The cursor a `NextToken` carries, or `None` for any token THIS store did not mint — one
/// that is not hex, one too short to carry an authenticator, one whose authenticator does
/// not match the cursor it travels with, and one whose cursor is not UTF-8.
pub fn decode_page_token(key: &PageTokenKey, token: &str) -> Option<String> {
    key.cursor_of(&::hex::decode(token).ok()?)
}

/// The walk a continuation token of an archive-scoped job listing (`ListArchiveSearches`,
/// `ListArchiveExports`) belongs to: the archive being listed, ahead of the position
/// itself.
///
/// A token continues ONE walk, so the position it carries travels with the archive it was
/// issued for and a token presented to another archive's listing names no position in it.
/// `ArchiveId` is `@pattern ^a-[\w]{1,64}$`, so an id cannot carry the separator and the
/// boundary between the scope and the position is unambiguous.
pub fn archive_job_page_scope(archive_id: &str) -> String {
    format!("{archive_id}\u{1f}")
}

/// The message a handler reports when the shared store cannot be reached.
///
/// Each handler still builds its own modelled error (the generated error enums are
/// per-operation), so this is the one part of that answer they can share.
pub const STORE_UNAVAILABLE: &str = "service state is unavailable; retry the request";

/// The message `CreateAddressListImportJob` reports when the upload target of the job it
/// would create cannot be signed ([`import_job_upload_url`]).
///
/// `PreSignedUrl` is a REQUIRED output member, so a create that has no locator to report has
/// no answer to give: it is refused as the retryable condition it is, rather than answered
/// with a job whose upload target verifies nowhere.
pub const UPLOAD_TARGET_UNAVAILABLE: &str =
    "the upload target could not be signed; retry the request";

/// What one `ClientToken` recorded: which resource the first call created, and a
/// description of the request it created it from.
#[derive(Debug, Clone)]
pub struct IdempotentCreate {
    pub resource_id: String,
    pub fingerprint: String,
}

/// A stable description of the members an archive is created from.
///
/// An `@idempotencyToken` identifies a RETRY of one request, so a token presented with a
/// different request is not a retry: comparing this description is what lets
/// `CreateArchive` tell the two apart instead of answering the second with the first
/// one's id. `Tags` are part of it too, because the record stores them.
pub fn create_archive_fingerprint(
    archive_name: &str,
    retention: Option<&ArchiveRetention>,
    kms_key_arn: Option<&str>,
    tags: Option<&[Tag]>,
) -> String {
    let retention = match retention {
        Some(ArchiveRetention::RetentionPeriod(period)) => period.as_str(),
        None => "",
    };
    // `\u{1e}` (record separator) cannot appear in any of these members, so the joined
    // description is unambiguous.
    format!(
        "{archive_name}\u{1e}{retention}\u{1e}{}\u{1e}{}",
        kms_key_arn.unwrap_or_default(),
        render_tags(tags)
    )
}

/// A stable description of the members an address list is created from; see
/// [`create_archive_fingerprint`] for what it is compared against and why.
pub fn create_address_list_fingerprint(address_list_name: &str, tags: Option<&[Tag]>) -> String {
    format!("{address_list_name}\u{1e}{}", render_tags(tags))
}

/// A stable description of the members a rule set is created from; see
/// [`create_archive_fingerprint`] for what it is compared against and why.
///
/// The rules are part of it because the record stores them, and they are rendered with the
/// derived `Debug` formatting of the modelled shapes: a `Rule` is a tree of structures and
/// unions over strings, numbers and enums, so that rendering is total, deterministic and
/// injective enough that two different rule lists cannot describe each other.
pub fn create_rule_set_fingerprint(
    rule_set_name: &str,
    rules: &[Rule],
    tags: Option<&[Tag]>,
) -> String {
    format!(
        "{rule_set_name}\u{1e}{rules:?}\u{1e}{}",
        render_tags(tags)
    )
}

/// A stable description of the members a traffic policy is created from; see
/// [`create_archive_fingerprint`] for what it is compared against and why.
///
/// The policy statements are part of it, rendered with the derived `Debug` formatting of the
/// modelled shapes for the same reason [`create_rule_set_fingerprint`] renders rules that
/// way, and so are the default action and the message-size ceiling, because the record
/// stores them all.
pub fn create_traffic_policy_fingerprint(
    traffic_policy_name: &str,
    policy_statements: &[PolicyStatement],
    default_action: &str,
    max_message_size_bytes: Option<i32>,
    tags: Option<&[Tag]>,
) -> String {
    format!(
        "{traffic_policy_name}\u{1e}{policy_statements:?}\u{1e}{default_action}\u{1e}{}\u{1e}{}",
        max_message_size_bytes
            .map(|bytes| bytes.to_string())
            .unwrap_or_default(),
        render_tags(tags)
    )
}

/// A stable description of the members a relay is created from; see
/// [`create_archive_fingerprint`] for what it is compared against and why.
///
/// The authentication is part of it because the record stores it, rendered with the derived
/// `Debug` formatting of the modelled union for the same reason
/// [`create_rule_set_fingerprint`] renders rules that way.
pub fn create_relay_fingerprint(
    relay_name: &str,
    server_name: &str,
    server_port: i32,
    authentication: &RelayAuthentication,
    tags: Option<&[Tag]>,
) -> String {
    format!(
        "{relay_name}\u{1e}{server_name}\u{1e}{server_port}\u{1e}{authentication:?}\u{1e}{}",
        render_tags(tags)
    )
}

/// A stable description of the members an ingress endpoint is created from, over the whole
/// create request; see [`create_archive_fingerprint`] for what it is compared against and why.
///
/// The network configuration is rendered with the derived `Debug` formatting of the modelled
/// union for the same reason [`create_rule_set_fingerprint`] renders rules that way. The
/// authentication configuration is NOT: an `IngressPointConfiguration` may carry an SMTP
/// password or a trust store, both `@sensitive`, so each is described by the workspace's
/// fixed-width stand-in for a string (`::service_common::page_tokens::scope_digest`) and no
/// secret a caller submitted is kept in this store. Two requests that differ in a secret still
/// differ here, which is what tells a retry from a different request under one token.
pub fn create_ingress_point_fingerprint(request: &CreateIngressPointInput) -> String {
    let configuration = match request.ingress_point_configuration.as_ref() {
        Some(IngressPointConfiguration::SmtpPassword(password)) => format!(
            "SmtpPassword\u{1f}{}",
            ::service_common::page_tokens::scope_digest(password)
        ),
        Some(IngressPointConfiguration::SecretArn(secret_arn)) => {
            format!("SecretArn\u{1f}{secret_arn}")
        }
        Some(IngressPointConfiguration::TlsAuthConfiguration(tls)) => {
            format!(
                "TlsAuthConfiguration\u{1f}{}",
                ::service_common::page_tokens::scope_digest(&format!("{tls:?}"))
            )
        }
        None => String::new(),
    };
    format!(
        "{}\u{1e}{}\u{1e}{}\u{1e}{}\u{1e}{configuration}\u{1e}{:?}\u{1e}{}\u{1e}{}",
        request.ingress_point_name,
        request.r#type,
        request.rule_set_id,
        request.traffic_policy_id,
        request.network_configuration,
        request.tls_policy.as_deref().unwrap_or_default(),
        render_tags(request.tags.as_deref())
    )
}

/// A stable description of the members an address-list import job is created from; see
/// [`create_archive_fingerprint`] for what it is compared against and why.
pub fn create_import_job_fingerprint(
    address_list_id: &str,
    name: &str,
    import_data_type: &str,
) -> String {
    format!("{address_list_id}\u{1e}{name}\u{1e}{import_data_type}")
}

/// The tags of a create request, rendered into one unambiguous string for a fingerprint.
///
/// Sorted: the same set in a different order is the same request. `\u{1f}` (unit
/// separator) and `\u{1e}` (record separator) cannot appear in a `TagKey` or `TagValue`
/// (both are patterned), so the rendering is injective.
fn render_tags(tags: Option<&[Tag]>) -> String {
    let mut rendered: Vec<String> = tags
        .unwrap_or_default()
        .iter()
        .map(|tag| format!("{}\u{1f}{}", tag.key, tag.value))
        .collect();
    rendered.sort();
    rendered.join("\u{1e}")
}

/// SplitMix64, a standard 64-bit mixing function: a bijection on `u64`, so distinct
/// inputs always give distinct outputs. Used only to scatter minted identifiers.
///
/// Per-service, like [`now_millis`] and [`request_region`], because the framework has no
/// shared home for any of them: `vendor/` is read-only from here, and a shared crate under
/// `services/` would exist for three helpers of a few lines each. Other bootstrapped
/// services carry their own copies for the same reason.
fn splitmix64(input: u64) -> u64 {
    let mut z = input.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The current wall-clock instant as epoch milliseconds. Per-service for the reason given
/// on [`splitmix64`].
pub fn now_millis() -> i64 {
    let since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX)
}

/// The new `LastUpdatedTimestamp` for a record last written at `previous`.
///
/// `now` unless the clock has not advanced since `previous`, in which case one
/// millisecond past `previous` — so an update is always observably later than the write
/// before it, which is what a caller comparing two reads relies on.
pub fn bump_millis(previous: i64, now: i64) -> i64 {
    now.max(previous.saturating_add(1))
}

/// Render a stored epoch-millisecond instant as the modelled `Timestamp`.
pub fn timestamp(millis: i64) -> ::aws_smithy_types::DateTime {
    ::aws_smithy_types::DateTime::from_millis(millis)
}

/// The region this request was signed for, for the ARNs the response carries.
///
/// A signed AWS SDK request names it in the SigV4 credential scope; an unsigned one
/// names no region, so the emulator's default stands in.
///
/// Per-service by necessity: the natural shared home for this is beside
/// `emulator_server::sigv4_credential_scope`, and that crate is vendored and read-only
/// from here, so each bootstrapped service wraps it in its own `state.rs` until the
/// framework grows the accessor. See also the note on [`splitmix64`].
pub fn request_region(ctx: &smithy_server_runtime::OperationContext<'_>) -> String {
    ::emulator_server::sigv4_credential_scope(&ctx.parts().headers)
        .map(|scope| scope.region)
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// The ARN of an archive, in this service's ARN namespace.
///
/// `smithy_query(query="service_info")` reports `arnNamespace: ses` for MailManager, and SES
/// names the Mail Manager archive resource type `mailmanager-archive` in an ARN — the prefix
/// `TaggableResourceArn` requires of every taggable resource of this service
/// (`smithy_query(query="shape",shape="TaggableResourceArn")`:
/// `^arn:aws(|-cn|-us-gov|-eusc):ses:[a-z0-9-]{1,20}:[0-9]{12}:(mailmanager-|addon-).+$`), so
/// an archive's own ARN is one its tag read and its tag writes accept.
pub fn archive_arn(region: &str, archive_id: &str) -> String {
    ::engine::emulator_arn("ses", region, &format!("mailmanager-archive/{archive_id}"))
}

/// The ARN of a relay, in this service's ARN namespace.
///
/// `RelayArn` carries `@arnReference` (`smithy_query(query="shape",shape="RelayArn")`), and
/// SES names the Mail Manager relay resource type `mailmanager-smtp-relay` in an ARN — the
/// resource type of the SMTP relay a rule set forwards mail through, which is what an IAM
/// resource condition and a tag write address a relay by.
pub fn relay_arn(region: &str, relay_id: &str) -> String {
    ::engine::emulator_arn(
        "ses",
        region,
        &format!("mailmanager-smtp-relay/{relay_id}"),
    )
}

/// The ARN of an address list, in this service's ARN namespace.
///
/// `AddressListArn` carries `@arnReference(service: "ses")`
/// (`smithy_query(query="shape",shape="AddressListArn")`), and SES names the Mail Manager
/// address-list resource type `mailmanager-address-list` in an ARN.
pub fn address_list_arn(region: &str, address_list_id: &str) -> String {
    ::engine::emulator_arn(
        "ses",
        region,
        &format!("mailmanager-address-list/{address_list_id}"),
    )
}

/// The ARN of a rule set, in this service's ARN namespace.
///
/// `RuleSetArn` carries `@arnReference`
/// (`smithy_query(query="shape",shape="RuleSetArn")`), and SES names the Mail Manager
/// rule-set resource type `mailmanager-rule-set` in an ARN.
pub fn rule_set_arn(region: &str, rule_set_id: &str) -> String {
    ::engine::emulator_arn(
        "ses",
        region,
        &format!("mailmanager-rule-set/{rule_set_id}"),
    )
}

/// The ARN of a traffic policy, in this service's ARN namespace.
///
/// `TrafficPolicyArn` carries `@arnReference`
/// (`smithy_query(query="shape",shape="TrafficPolicyArn")`), and SES names the Mail Manager
/// traffic-policy resource type `mailmanager-traffic-policy` in an ARN.
pub fn traffic_policy_arn(region: &str, traffic_policy_id: &str) -> String {
    ::engine::emulator_arn(
        "ses",
        region,
        &format!("mailmanager-traffic-policy/{traffic_policy_id}"),
    )
}

/// The ARN of an ingress endpoint, in this service's ARN namespace.
///
/// `IngressPointArn` carries `@arnReference`
/// (`smithy_query(query="shape",shape="IngressPointArn")`), and SES names the Mail Manager
/// ingress-endpoint resource type `mailmanager-ingress-point` in an ARN — which is also the
/// `mailmanager-` prefix `TaggableResourceArn` requires, so an endpoint's own ARN is one its
/// tag read and its tag writes accept.
pub fn ingress_point_arn(region: &str, ingress_point_id: &str) -> String {
    ::engine::emulator_arn(
        "ses",
        region,
        &format!("mailmanager-ingress-point/{ingress_point_id}"),
    )
}

/// The segment that names THIS service's upload plane behind the reserved data-plane path
/// namespace (`::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE`), so the
/// locator [`import_job_upload_url`] hands out and the route that accepts the upload
/// (`crate::service`) cannot drift, and so the path collides with no modelled route of any
/// service.
pub const IMPORT_JOB_UPLOAD_PLANE: &str = "address-list-import-jobs";

/// The capability the published locator of the import job `job_id` carries in its last path
/// segment: the `JobId` AUTHENTICATED under this store's upload key, in this service's
/// opaque spelling ([`encode_page_token`]).
///
/// What makes holding the locator — and not merely knowing a `JobId`, which every job read
/// and listing hands out — the thing that admits a write: no caller can produce the
/// authenticator for a job id of its own, and the token this store minted is reported
/// nowhere but in the locator itself. [`import_job_of_upload_token`] reads it back.
pub fn import_job_upload_token(key: &PageTokenKey, job_id: &str) -> String {
    encode_page_token(key, job_id)
}

/// The `JobId` the upload token `upload_token` carries, or `None` for any value THIS store's
/// upload key did not mint — a token a caller assembled, one whose authenticator does not
/// match the id it travels with, and one minted by another store (another emulator process,
/// a restarted one).
///
/// The comparison is the authenticator's own constant-time one, so a refusal tells a caller
/// nothing about how close its value was.
pub fn import_job_of_upload_token(key: &PageTokenKey, upload_token: &str) -> Option<String> {
    decode_page_token(key, upload_token)
}

/// The path the input file behind the locator `upload_token` is uploaded at; see
/// [`data_plane_path`].
pub fn import_job_upload_path(upload_token: &str) -> String {
    data_plane_path(IMPORT_JOB_UPLOAD_PLANE, upload_token)
}

/// The path the resource `token` of `plane` is addressed at: `/_aws/{plane}/{resource}`, the
/// reserved shape for a data plane this emulator serves on its one endpoint.
///
/// The ONE builder of such a path in this service, so every plane it serves
/// ([`IMPORT_JOB_UPLOAD_PLANE`],
/// [`archived_message_download::ARCHIVED_MESSAGE_DOWNLOAD_PLANE`]) addresses its resources the
/// same way, and so a published locator and [`parse_data_plane_path`] cannot drift.
pub fn data_plane_path(plane: &str, token: &str) -> String {
    format!(
        "/{}/{plane}/{token}",
        ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE
    )
}

/// The upload token `path` presents, or `None` for every other path.
///
/// Reads the same namespace and plane segments the locator is built from. The token has to
/// have the FORM this store mints one in, so neither a path of the same shape addressed to
/// another mounted service nor one built from a job's own `JobId` is mistaken for a locator
/// this service published. WHICH job the token addresses is a question only the store's key
/// answers ([`import_job_of_upload_token`]).
pub fn parse_import_job_upload_path(path: &str) -> Option<&str> {
    parse_data_plane_path(path, IMPORT_JOB_UPLOAD_PLANE)
}

/// The resource token `path` presents to `plane`, or `None` for every other path.
///
/// The ONE reader of a data-plane path of this service, the inverse of [`data_plane_path`]: it
/// reads the same namespace and plane segments the locator was built from, and admits only a
/// token of the FORM this store mints ([`is_authenticated_token_shaped`]) — so neither a path of
/// the same shape addressed to another mounted service nor one built from a resource's own
/// identifier is mistaken for a locator this service published.
pub fn parse_data_plane_path<'path>(path: &'path str, plane: &str) -> Option<&'path str> {
    use ::service_common::data_plane_addressing::{first_segment, EMULATOR_PATH_NAMESPACE};

    let (namespace, rest) = first_segment(path)?;
    if namespace != EMULATOR_PATH_NAMESPACE {
        return None;
    }
    let (named, rest) = first_segment(rest)?;
    if named != plane {
        return None;
    }
    let token = rest.strip_prefix('/')?;
    is_authenticated_token_shaped(token).then_some(token)
}

/// Whether `candidate` has the FORM of a locator token this store mints: the hexadecimal of
/// at least an authenticator and a one-character cursor, and no longer than a token over the
/// longest identifier the model admits in one (`JobId`, length 1..255).
///
/// A shape test only, so a plane answers a well-formed locator rather than appearing
/// absent; whether the token is one this store minted is the store key's answer
/// ([`import_job_of_upload_token`],
/// [`archived_message_download::archived_message_of_download_token`]), and only that admits the
/// request.
fn is_authenticated_token_shaped(candidate: &str) -> bool {
    let authenticated = 2 * ::service_common::page_tokens::AUTHENTICATOR_BYTES;
    (authenticated + 2..=authenticated + 2 * 255).contains(&candidate.len())
        && candidate.len().is_multiple_of(2)
        && candidate
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// How long the upload locator of an import job stays usable.
///
/// CHOSEN, not documented: the model publishes no validity for
/// `CreateAddressListImportJobResponse$PreSignedUrl`. One hour is long enough for a client
/// to read the answer and write the input file it already holds, and short enough that a
/// locator copied out of a log stops working the same working day; it is well inside the
/// seven days a signed URL of this emulator may carry at most.
pub const IMPORT_JOB_UPLOAD_URL_EXPIRY: ::std::time::Duration =
    ::std::time::Duration::from_secs(60 * 60);

/// Where a client uploads the input file of the import job the locator `upload_token`
/// addresses: `CreateAddressListImportJobResponse$PreSignedUrl`, "The pre-signed URL target
/// for uploading the input file".
///
/// AWS answers an Amazon S3 pre-signed URL here: an `https` URL addressing the upload
/// object, carrying the SigV4 presigning query (`X-Amz-Algorithm`, `X-Amz-Credential`,
/// `X-Amz-Date`, `X-Amz-Expires`, `X-Amz-SignedHeaders`, `X-Amz-Signature`). This emulator
/// provisions no object store, so the URL addresses THIS job's input file on the emulator's
/// own base URL, and this service accepts the upload on that path itself (see
/// `crate::service`) — a URL a client can really write the file to, rather than one pointing
/// at the real service — and it is pre-signed by the emulator's OWN signer (`signing_name`
/// is the service the caller addressed), so a client that parses the locator for its
/// signature and expiry, or that checks a URL is pre-signed before using it, reads what it
/// requires. Nothing here writes a signature: the framework computes it
/// ([`smithy_server_runtime::UrlSigner`]), for the `PUT` and the path it is minted for.
///
/// The locator ALSO carries its own capability, which is what authorises the write once it
/// arrives: its last path segment is the `JobId` authenticated under this store's upload key
/// ([`import_job_upload_token`]), the upload plane admits a write only for a token that key
/// minted, and no modelled operation reports it — so a caller holding only the `JobId` every
/// job read and listing hands out addresses no upload target at all.
///
/// `None` for a request that cannot be signed, which leaves the caller a refusal rather than
/// a locator that verifies nowhere.
pub fn import_job_upload_url(
    signer: &smithy_server_runtime::UrlSigner,
    signing_name: &str,
    upload_token: &str,
) -> Option<String> {
    let path = import_job_upload_path(upload_token);
    let request = smithy_server_runtime::SignedUrlRequest::new(
        smithy_server_runtime::http::Method::PUT,
        signing_name,
        &path,
    );
    match signer.sign(request, IMPORT_JOB_UPLOAD_URL_EXPIRY) {
        Ok(signed) => Some(signed.as_str().to_string()),
        Err(error) => {
            ::tracing::warn!(%error, "an import job's upload locator could not be signed");
            None
        }
    }
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsMailmanagerMailmanagersvcState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsMailmanagerMailmanagersvcState>)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No two resources of this store share an id, whichever KINDS they are and however
    /// their creations fall against the clock.
    ///
    /// The case the kind exists for is the one a reader cannot tell apart: every kind counts
    /// its own sequence, so the first resource of each kind carries sequence 1, and two
    /// created in the same millisecond would otherwise mint one id — which
    /// `ListIngressPoints`, whose continuation token IS an endpoint's id, then answers a page
    /// for.
    #[test]
    fn two_resources_never_share_a_minted_id() {
        let kinds = [
            ("Archive", IdKind::Archive),
            ("AddressList", IdKind::AddressList),
            ("ImportJob", IdKind::ImportJob),
            ("ArchiveSearch", IdKind::ArchiveSearch),
            ("ArchivedMessage", IdKind::ArchivedMessage),
            ("RuleSet", IdKind::RuleSet),
            ("TrafficPolicy", IdKind::TrafficPolicy),
            ("Relay", IdKind::Relay),
            ("IngressPoint", IdKind::IngressPoint),
        ];
        // Every kind, the first few resources of each, and several instants — including one
        // instant shared by every kind, which is the collision this guards.
        let mut minted: std::collections::BTreeMap<String, String> =
            std::collections::BTreeMap::new();
        for now_millis in [0_i64, 1, 1_700_000_000_000, 1_700_000_000_001] {
            for (name, kind) in kinds {
                for sequence in 1..=4_u64 {
                    let case = format!("{name}/{sequence} at {now_millis}");
                    let id = mint_id(kind, sequence, now_millis);
                    assert_eq!(
                        id.chars().count(),
                        32,
                        "case {case}: expected 32 characters, got {id:?}"
                    );
                    assert!(
                        id.chars().all(|character| character.is_ascii_hexdigit()
                            && !character.is_ascii_uppercase()),
                        "case {case}: expected lowercase hexadecimal, got {id:?}"
                    );
                    if let Some(already) = minted.insert(id.clone(), case.clone()) {
                        panic!("case {case}: {already} already minted {id:?}");
                    }
                }
            }
        }
    }

    /// RULE: the identifier HANDED OUT for a resource opens with its KIND's own type prefix, and
    /// the rest of it is the body [`mint_id`] mints.
    ///
    /// The prefixes are the recorded forms (see [`ARCHIVE_ID_PREFIX`], [`RULE_SET_ID_PREFIX`],
    /// [`TRAFFIC_POLICY_ID_PREFIX`], [`INGRESS_POINT_ID_PREFIX`]); the kinds no recording and no
    /// modelled pattern shows a prefixed form for carry none. Every kind is a row, so a kind
    /// minted with the wrong prefix — or with none — is caught here.
    #[test]
    fn a_minted_identifier_opens_with_its_kinds_prefix() {
        let rows = [
            ("Archive", IdKind::Archive, "a-"),
            ("AddressList", IdKind::AddressList, ""),
            ("ImportJob", IdKind::ImportJob, ""),
            ("ArchiveSearch", IdKind::ArchiveSearch, ""),
            ("ArchivedMessage", IdKind::ArchivedMessage, ""),
            ("RuleSet", IdKind::RuleSet, "rs-"),
            ("TrafficPolicy", IdKind::TrafficPolicy, "tp-"),
            ("Relay", IdKind::Relay, ""),
            ("IngressPoint", IdKind::IngressPoint, "inp-"),
        ];
        for (name, kind, prefix) in rows {
            for sequence in 1..=3_u64 {
                let case = format!("{name}/{sequence}");
                let id = mint_prefixed_id(kind, sequence, 1_700_000_000_000);
                let Some(body) = id.strip_prefix(prefix) else {
                    panic!("case {case}: expected {id:?} to open with {prefix:?}");
                };
                assert_eq!(
                    body.chars().count(),
                    32,
                    "case {case}: expected 32 characters after {prefix:?}, got {id:?}"
                );
                assert!(
                    body.chars().all(|character| character.is_ascii_hexdigit()
                        && !character.is_ascii_uppercase()),
                    "case {case}: expected a lowercase hexadecimal body, got {id:?}"
                );
            }
        }
    }
}
