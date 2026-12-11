// SPDX-License-Identifier: CC0-1.0

//! The append-only operation log every mutating call writes: the kind of call
//! each entry records, the status it carries, and what one entry reports.

use super::*;

/// One entry of the operation log: what a mutating call did, and when.
#[derive(Debug, Clone)]
pub struct StoredOperation {
    pub id: String,
    pub resource_name: String,
    pub resource_type: String,
    pub created_at_ms: i64,
    pub location: StoredLocation,
    pub is_terminal: bool,
    /// What this entry details BESIDE the resource it names — the other party of
    /// the work it records — and the empty string when the call had none (see
    /// [`OPERATION_DETAILS_NONE`]). Never nothing: every entry reports the
    /// member, so a caller reads a value rather than a null.
    pub operation_details: String,
    /// The kind of call this entry records: a value of the modelled
    /// `OperationType` enum where it declares one, and otherwise the name of the
    /// call itself (see [`OPERATION_TYPE_COPY_SNAPSHOT`]) — never nothing, so an
    /// entry always says what ran.
    pub operation_type: String,
    pub status: String,
    pub status_changed_at_ms: i64,
    pub error_code: Option<String>,
    pub error_details: Option<String>,
    /// When the clock owes this operation its terminal `Succeeded` status, while
    /// one is outstanding.
    pub settles_at_ms: Option<i64>,
}

impl StoredOperation {
    /// This record as the modelled `Operation`.
    pub fn view(&self) -> Operation {
        Operation {
            id: Some(self.id.clone()),
            resource_name: Some(self.resource_name.clone()),
            resource_type: Some(self.resource_type.clone()),
            created_at: Some(timestamp(self.created_at_ms)),
            location: Some(self.location.view()),
            is_terminal: Some(self.is_terminal),
            operation_details: Some(self.operation_details.clone()),
            operation_type: Some(self.operation_type.clone()),
            status: Some(self.status.clone()),
            status_changed_at: Some(timestamp(self.status_changed_at_ms)),
            error_code: self.error_code.clone(),
            error_details: self.error_details.clone(),
        }
    }
}

/// The `operationDetails` an entry reports when the call it records had no
/// second party to detail: the empty string.
///
/// `Operation$operationDetails` is "details about the operation", a member
/// BESIDE the `resourceName` that already names what the call acted on. Every
/// entry REPORTS it: a call that acted with nothing else — stopping an instance,
/// forgetting its recorded host keys, changing a resource's tags — has no
/// further detail to give, and reports that as the empty string rather than
/// leaving the member out, so a caller reading the detail of any entry gets a
/// value to compare instead of a null.
pub const OPERATION_DETAILS_NONE: &str = "";

/// The detail the entry of a call of `operation_type` against `resource_name`
/// reports when the handler that wrote it states none of its own.
///
/// The object-storage calls ([`operation_is_object_storage`]) detail what they
/// acted on in the bucket plane: the BUCKET by name for a call that acts on the
/// bucket, its plan or the access another resource has to it, and the CALL by
/// name for a call that acts on one of the bucket's access keys, which is not a
/// resource of the modelled `ResourceType` enum and so has no name of its own to
/// give. Every other call that acted on the one resource its entry names has
/// nothing to detail, so its entry reports [`OPERATION_DETAILS_NONE`]. A call
/// that acted WITH a second party — an attach, a detach, a snapshot of a
/// resource, a firewall rule, an add-on — details it from the call that knows
/// it, through
/// [`ComAmazonawsLightsailLightsail20161128State::start_detailed_operation`].
///
/// The bucket's own name is what this service has to detail a bucket-plane call
/// with: the recorded entry of a call on the bucket itself carries a detail the
/// corpus withholds and no request or state value reproduces, so the member is
/// served from the record rather than derived from an opaque code.
pub fn operation_details_of_call<'a>(operation_type: &'a str, resource_name: &'a str) -> &'a str {
    if operation_acts_on_a_bucket_access_key(operation_type) {
        operation_type
    } else if operation_is_object_storage(operation_type) {
        resource_name
    } else {
        OPERATION_DETAILS_NONE
    }
}

/// Whether `operation_type` is one of the two calls that act on a bucket's
/// ACCESS KEYS rather than on the bucket itself.
pub fn operation_acts_on_a_bucket_access_key(operation_type: &str) -> bool {
    matches!(
        operation_type,
        OPERATION_TYPE_CREATE_BUCKET_ACCESS_KEY | OPERATION_TYPE_DELETE_BUCKET_ACCESS_KEY
    )
}

/// The detail the entry of a call that ENABLED or DISABLED an add-on reports:
/// the call and the add-on it acted on, in the form `EnableAddOn - AutoSnapshot`.
///
/// An add-on call acts on the resource its entry names WITH one add-on — the
/// modelled `AddOnType` value the request named — so that add-on is the detail
/// the entry has to give: a caller reading the log learns WHICH add-on of the
/// resource the call changed.
pub fn add_on_operation_details(operation_type: &str, add_on_type: &str) -> String {
    format!("{operation_type} - {add_on_type}")
}

/// Whether `operation_type` is one of the object-storage calls: the calls that
/// act on a bucket, its plan, its access keys or the access another resource of
/// the account is granted to it.
///
/// Those calls are served by Lightsail's object-storage plane, and their
/// recorded entries carry MORE members than the rest of this log's do: the
/// error channel ([`operation_reports_its_error_members`]) and a detail naming
/// the call itself ([`operation_details_of_call`]).
pub fn operation_is_object_storage(operation_type: &str) -> bool {
    matches!(
        operation_type,
        OPERATION_TYPE_CREATE_BUCKET
            | OPERATION_TYPE_UPDATE_BUCKET
            | OPERATION_TYPE_UPDATE_BUCKET_BUNDLE
            | OPERATION_TYPE_DELETE_BUCKET
            | OPERATION_TYPE_CREATE_BUCKET_ACCESS_KEY
            | OPERATION_TYPE_DELETE_BUCKET_ACCESS_KEY
            | OPERATION_TYPE_SET_RESOURCE_ACCESS_FOR_BUCKET
    )
}

/// The `errorCode` and `errorDetails` an entry reports while the work it records
/// has failed in no way: the empty string.
///
/// An entry that reports those members at all reports them EMPTY until something
/// fails, rather than leaving them out: a caller polling the entry for a failure
/// reads the member and compares it, and an absent member hands it a null to
/// branch on instead of the "nothing failed" value.
pub const OPERATION_ERROR_NONE: &str = "";

/// Whether an entry of `operation_type` reports the error members at all.
///
/// The GUI (Amazon DCV) session calls record work that runs ON the virtual
/// computer after the call returns and can fail there, so their entries are what a
/// caller watches for that failure: their recorded entries carry `errorCode` and
/// `errorDetails`, empty for a session start or stop nothing has failed
/// ([`OPERATION_ERROR_NONE`]). The object-storage calls
/// ([`operation_is_object_storage`]) are recorded with the same channel, for the
/// same reason: the plane that serves a bucket reports what it did to one
/// through the entry. The service's other calls are recorded without the two
/// members, so an entry of one reports neither rather than an empty value
/// standing for a failure channel that entry does not have.
pub fn operation_reports_its_error_members(operation_type: &str) -> bool {
    matches!(
        operation_type,
        OPERATION_TYPE_START_GUI_SESSION | OPERATION_TYPE_STOP_GUI_SESSION
    ) || operation_is_object_storage(operation_type)
}

/// `Operation$status` values this slice uses, from the modelled `OperationStatus`
/// enum: a mutating call is answered `Started` and settles into `Succeeded` when
/// the work it began is done.
pub const OPERATION_STATUS_STARTED: &str = "Started";
/// See [`OPERATION_STATUS_STARTED`].
pub const OPERATION_STATUS_SUCCEEDED: &str = "Succeeded";

/// `Operation$operationType` values this slice writes, from the modelled
/// `OperationType` enum.
pub const OPERATION_TYPE_CREATE_INSTANCE: &str = "CreateInstance";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_START_INSTANCE: &str = "StartInstance";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_STOP_INSTANCE: &str = "StopInstance";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_REBOOT_INSTANCE: &str = "RebootInstance";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DELETE_INSTANCE: &str = "DeleteInstance";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DELETE_KNOWN_HOST_KEYS: &str = "DeleteKnownHostKeys";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_CREATE_DOMAIN: &str = "CreateDomain";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_CREATE_BUCKET: &str = "CreateBucket";

/// The `Operation$operationType` a `DeleteBucket` call logs, from the modelled
/// `OperationType` enum.
pub const OPERATION_TYPE_DELETE_BUCKET: &str = "DeleteBucket";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_UPDATE_BUCKET: &str = "UpdateBucket";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_UPDATE_BUCKET_BUNDLE: &str = "UpdateBucketBundle";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_CREATE_DISK: &str = "CreateDisk";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_ATTACH_DISK: &str = "AttachDisk";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DETACH_DISK: &str = "DetachDisk";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DELETE_DISK: &str = "DeleteDisk";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_ATTACH_STATIC_IP: &str = "AttachStaticIp";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DETACH_STATIC_IP: &str = "DetachStaticIp";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DETACH_INSTANCES_FROM_LOAD_BALANCER: &str =
    "DetachInstancesFromLoadBalancer";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_CREATE_RELATIONAL_DATABASE: &str = "CreateRelationalDatabase";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_CREATE_RELATIONAL_DATABASE_SNAPSHOT: &str =
    "CreateRelationalDatabaseSnapshot";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DELETE_RELATIONAL_DATABASE: &str = "DeleteRelationalDatabase";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DELETE_RELATIONAL_DATABASE_SNAPSHOT: &str =
    "DeleteRelationalDatabaseSnapshot";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_CREATE_RELATIONAL_DATABASE_FROM_SNAPSHOT: &str =
    "CreateRelationalDatabaseFromSnapshot";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_UPDATE_RELATIONAL_DATABASE_PARAMETERS: &str =
    "UpdateRelationalDatabaseParameters";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_REBOOT_RELATIONAL_DATABASE: &str = "RebootRelationalDatabase";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_UPDATE_RELATIONAL_DATABASE: &str = "UpdateRelationalDatabase";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_START_RELATIONAL_DATABASE: &str = "StartRelationalDatabase";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_STOP_RELATIONAL_DATABASE: &str = "StopRelationalDatabase";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_CREATE_LOAD_BALANCER: &str = "CreateLoadBalancer";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DELETE_LOAD_BALANCER: &str = "DeleteLoadBalancer";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_ATTACH_INSTANCES_TO_LOAD_BALANCER: &str =
    "AttachInstancesToLoadBalancer";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_UPDATE_LOAD_BALANCER_ATTRIBUTE: &str = "UpdateLoadBalancerAttribute";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_CREATE_LOAD_BALANCER_TLS_CERTIFICATE: &str =
    "CreateLoadBalancerTlsCertificate";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DELETE_LOAD_BALANCER_TLS_CERTIFICATE: &str =
    "DeleteLoadBalancerTlsCertificate";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_ATTACH_LOAD_BALANCER_TLS_CERTIFICATE: &str =
    "AttachLoadBalancerTlsCertificate";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_CREATE_DISK_SNAPSHOT: &str = "CreateDiskSnapshot";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DELETE_DISK_SNAPSHOT: &str = "DeleteDiskSnapshot";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_CREATE_INSTANCE_SNAPSHOT: &str = "CreateInstanceSnapshot";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DELETE_INSTANCE_SNAPSHOT: &str = "DeleteInstanceSnapshot";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_CREATE_DISK_FROM_SNAPSHOT: &str = "CreateDiskFromSnapshot";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_CREATE_INSTANCES_FROM_SNAPSHOT: &str = "CreateInstancesFromSnapshot";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_CREATE_BUCKET_ACCESS_KEY: &str = "CreateBucketAccessKey";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DELETE_BUCKET_ACCESS_KEY: &str = "DeleteBucketAccessKey";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_CREATE_DISTRIBUTION: &str = "CreateDistribution";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DELETE_DISTRIBUTION: &str = "DeleteDistribution";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_ALLOCATE_STATIC_IP: &str = "AllocateStaticIp";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_RELEASE_STATIC_IP: &str = "ReleaseStaticIp";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_PUT_ALARM: &str = "PutAlarm";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DELETE_ALARM: &str = "DeleteAlarm";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_TEST_ALARM: &str = "TestAlarm";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_CREATE_CERTIFICATE: &str = "CreateCertificate";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DELETE_CERTIFICATE: &str = "DeleteCertificate";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_ATTACH_CERTIFICATE_TO_DISTRIBUTION: &str =
    "AttachCertificateToDistribution";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DETACH_CERTIFICATE_FROM_DISTRIBUTION: &str =
    "DetachCertificateFromDistribution";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_RESET_DISTRIBUTION_CACHE: &str = "ResetDistributionCache";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_UPDATE_DISTRIBUTION: &str = "UpdateDistribution";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_UPDATE_DISTRIBUTION_BUNDLE: &str = "UpdateDistributionBundle";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_CREATE_CONTACT_METHOD: &str = "CreateContactMethod";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DELETE_CONTACT_METHOD: &str = "DeleteContactMethod";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_SEND_CONTACT_METHOD_VERIFICATION: &str = "SendContactMethodVerification";
/// The `operationType` the log entry of a change to a zone's recordsets carries.
///
/// The modelled `OperationType` enum has `UpdateDomainEntry` and
/// `DeleteDomainEntry` but NO `CreateDomainEntry` member, and
/// `Operation$operationType` targets that enum — so adding an entry to a zone is
/// logged as the modelled recordset update, not as an unmodelled value.
pub const OPERATION_TYPE_UPDATE_DOMAIN_ENTRY: &str = "UpdateDomainEntry";
/// The `operationType` the log entry of an entry's removal from a zone carries,
/// the modelled `OperationType` enum's own `DeleteDomainEntry` member.
pub const OPERATION_TYPE_DELETE_DOMAIN_ENTRY: &str = "DeleteDomainEntry";
/// The `operationType` the log entry of a whole zone's removal carries, the
/// modelled `OperationType` enum's own `DeleteDomain` member.
pub const OPERATION_TYPE_DELETE_DOMAIN: &str = "DeleteDomain";
/// The `operationType` the log entry of a `CopySnapshot` call carries — and the
/// ONE statement of the rule every call the modelled `OperationType` enum
/// declares no member for follows.
///
/// `Operation$operationType` targets that enum, whose own members this module
/// reports wherever one of them states what the call did (see
/// [`OPERATION_TYPE_UPDATE_DOMAIN_ENTRY`]). The enum LAGS this API: it declares
/// no member for copying a snapshot, for a change to a resource's tags, for the
/// deletion of one automatic snapshot, for a key pair's deletion, for either VPC
/// peering call, for the Amazon EC2 export family or for the stack an export is
/// turned into — and no member it does carry states what one of those calls did,
/// so reporting a copy or an export as a snapshot CREATE would misreport it. The
/// member is a string on the wire and a Smithy enum is open there (a client has
/// to tolerate a value it does not know), so EVERY entry this log holds names the
/// call that wrote it, whether or not the enum declares that name: one rule for
/// the whole log `GetOperations` and `GetOperationsForResource` report, rather
/// than entries that say nothing about what ran.
pub const OPERATION_TYPE_COPY_SNAPSHOT: &str = "CopySnapshot";
/// See [`OPERATION_TYPE_COPY_SNAPSHOT`], the one rule for the `operationType` of
/// a call the modelled `OperationType` enum declares no member for.
pub const OPERATION_TYPE_TAG_RESOURCE: &str = "TagResource";
/// See [`OPERATION_TYPE_COPY_SNAPSHOT`].
pub const OPERATION_TYPE_UNTAG_RESOURCE: &str = "UntagResource";
/// See [`OPERATION_TYPE_COPY_SNAPSHOT`].
pub const OPERATION_TYPE_DELETE_AUTO_SNAPSHOT: &str = "DeleteAutoSnapshot";
/// See [`OPERATION_TYPE_COPY_SNAPSHOT`].
pub const OPERATION_TYPE_EXPORT_SNAPSHOT: &str = "ExportSnapshot";
/// See [`OPERATION_TYPE_COPY_SNAPSHOT`].
pub const OPERATION_TYPE_CREATE_KEY_PAIR: &str = "CreateKeyPair";
/// See [`OPERATION_TYPE_COPY_SNAPSHOT`].
pub const OPERATION_TYPE_DELETE_KEY_PAIR: &str = "DeleteKeyPair";
/// See [`OPERATION_TYPE_COPY_SNAPSHOT`]: the entry an import of a caller's
/// public key writes names that call, because the modelled `OperationType` enum
/// declares no member for it and no member it carries says a key pair was
/// imported.
pub const OPERATION_TYPE_IMPORT_KEY_PAIR: &str = "ImportKeyPair";
/// See [`OPERATION_TYPE_COPY_SNAPSHOT`]: the entry the call that CREATES the
/// account's default key pair writes names that call, because the modelled
/// `OperationType` enum declares no member for it and no member it carries says
/// a default key pair was created.
pub const OPERATION_TYPE_DOWNLOAD_DEFAULT_KEY_PAIR: &str = "DownloadDefaultKeyPair";
/// See [`OPERATION_TYPE_COPY_SNAPSHOT`].
pub const OPERATION_TYPE_PEER_VPC: &str = "PeerVpc";
/// See [`OPERATION_TYPE_COPY_SNAPSHOT`].
pub const OPERATION_TYPE_UNPEER_VPC: &str = "UnpeerVpc";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_DISABLE_ADD_ON: &str = "DisableAddOn";
/// See [`OPERATION_TYPE_CREATE_INSTANCE`].
pub const OPERATION_TYPE_ENABLE_ADD_ON: &str = "EnableAddOn";
/// The `operationType` the log entry of a `SetIpAddressType` call carries, the
/// modelled `OperationType` enum's own `SetIpAddressType` member.
pub const OPERATION_TYPE_SET_IP_ADDRESS_TYPE: &str = "SetIpAddressType";
/// The `operationType` the log entry of a `SetResourceAccessForBucket` call
/// carries, the modelled `OperationType` enum's own `SetResourceAccessForBucket`
/// member.
pub const OPERATION_TYPE_SET_RESOURCE_ACCESS_FOR_BUCKET: &str = "SetResourceAccessForBucket";
/// The `operationType` the log entry of an `UpdateInstanceMetadataOptions` call
/// carries, the modelled `OperationType` enum's own
/// `UpdateInstanceMetadataOptions` member.
pub const OPERATION_TYPE_UPDATE_INSTANCE_METADATA_OPTIONS: &str = "UpdateInstanceMetadataOptions";
/// The `operationType` the log entry of a `StartGUISession` call carries, the
/// modelled `OperationType` enum's own `StartGUISession` member.
pub const OPERATION_TYPE_START_GUI_SESSION: &str = "StartGUISession";
/// The `operationType` the log entry of a `StopGUISession` call carries, the
/// modelled `OperationType` enum's own `StopGUISession` member.
pub const OPERATION_TYPE_STOP_GUI_SESSION: &str = "StopGUISession";

/// The `operationType` the log entry of a `CreateSubdomain` call carries, the
/// modelled `OperationType` enum's own `CreateSubdomain` member.
pub const OPERATION_TYPE_CREATE_SUBDOMAIN: &str = "CreateSubdomain";
/// The `operationType` the log entry of an `UpdateSubdomainAssociation` call
/// carries, the modelled `OperationType` enum's own
/// `UpdateSubdomainAssociation` member.
pub const OPERATION_TYPE_UPDATE_SUBDOMAIN_ASSOCIATION: &str = "UpdateSubdomainAssociation";
/// The `operationType` the log entry of a `DeleteSubdomain` call carries, the
/// modelled `OperationType` enum's own `DeleteSubdomain` member.
pub const OPERATION_TYPE_DELETE_SUBDOMAIN: &str = "DeleteSubdomain";

impl ComAmazonawsLightsailLightsail20161128State {
    /// Append `operation` to the log, dropping the oldest entries past
    /// [`MAX_OPERATION_HISTORY`] so the log stays bounded however many calls a
    /// caller makes.
    pub fn record_operation(&mut self, operation: StoredOperation) -> StoredOperation {
        self.operations.push(operation.clone());
        if let Some(excess) = self.operations.len().checked_sub(MAX_OPERATION_HISTORY) {
            self.operations.drain(..excess);
        }
        operation
    }

    /// Build and record ONE operation of `operation_type` against
    /// `resource_name`, for a call that acts on that one resource — a call that
    /// acts on two at once appends an entry for each through
    /// [`Self::start_operation_pair`]. Both go through
    /// [`Self::start_detailed_operation`], so every entry this service writes
    /// carries the same members and names the call that wrote it whether or not
    /// the modelled `OperationType` enum declares a member for that call (see
    /// [`OPERATION_TYPE_COPY_SNAPSHOT`]).
    ///
    /// The growth of the log is bounded wherever an entry is appended: the entry
    /// is appended through [`Self::record_operation`],
    /// which keeps at most [`MAX_OPERATION_HISTORY`] entries and drops the
    /// oldest, so however many calls a caller makes the log holds no more than
    /// that.
    ///
    /// `resource_type` is the kind of resource the operation acted on, from the
    /// modelled `ResourceType` enum, so the log says what each entry is about.
    ///
    /// `settles_at_ms` is the instant the clock owes the operation its terminal
    /// status — `None` for work that was already finished when the call
    /// returned, in which case the operation is answered terminal.
    ///
    /// `operationDetails` is "details about the operation": a member BESIDE the
    /// `resourceName` the entry already carries. EVERY entry reports it. A call
    /// that acted on the one resource its entry names has nothing further to
    /// detail, so its entry details nothing ([`OPERATION_DETAILS_NONE`]); an
    /// object-storage call details what it acted on in the bucket plane; both
    /// come from [`operation_details_of_call`]. A call that acted WITH a second
    /// party — an attach, a detach, a snapshot of a resource, a firewall rule, an
    /// add-on, an alarm — states that detail itself, through
    /// [`Self::start_detailed_operation`] or [`Self::start_operation_pair`].
    ///
    /// The detail is not required to differ from the entry's own `resourceName`:
    /// the recorded entries of the calls whose work is ABOUT the record they name
    /// — deleting an alarm, requesting or deleting a certificate — carry that
    /// name as the detail, so what the member reports is decided by the call
    /// rather than by a rule against repetition.
    ///
    /// `errorCode` and `errorDetails` are reported by the entries whose recorded
    /// form carries them ([`operation_reports_its_error_members`]), empty while
    /// nothing has failed.
    pub fn start_operation(
        &mut self,
        now_ms: i64,
        operation_type: &str,
        resource_type: &str,
        resource_name: &str,
        location: &StoredLocation,
        settles_at_ms: Option<i64>,
    ) -> StoredOperation {
        self.start_detailed_operation(
            now_ms,
            operation_type,
            OperationSubject {
                resource_type,
                resource_name,
                location,
            },
            operation_details_of_call(operation_type, resource_name),
            settles_at_ms,
        )
    }

    /// Append the PAIR of entries a call that acts on TWO resources at once
    /// reports: one entry per resource, each located where ITS OWN resource is
    /// and detailing the counterpart resource by name.
    ///
    /// `Operation$operationDetails` is "details about the operation", a member
    /// BESIDE the `resourceName` the entry already carries. A call whose work
    /// joins two resources — taking a snapshot of an instance joins the snapshot
    /// it creates to the instance it was taken of — has exactly that detail to
    /// give, and it is what links the two entries: a caller reading either entry
    /// learns the other resource the call acted on, and a caller tracking the
    /// call polls both sides of it. The entries carry the same
    /// `operationType` and the same owed settle instant, because one call and
    /// one clock-owed transition produced both.
    pub fn start_operation_pair(
        &mut self,
        now_ms: i64,
        operation_type: &str,
        first: OperationSubject<'_>,
        second: OperationSubject<'_>,
        settles_at_ms: Option<i64>,
    ) -> Vec<StoredOperation> {
        let first_entry = self.start_detailed_operation(
            now_ms,
            operation_type,
            first,
            second.resource_name,
            settles_at_ms,
        );
        let second_entry = self.start_detailed_operation(
            now_ms,
            operation_type,
            second,
            first.resource_name,
            settles_at_ms,
        );
        vec![first_entry, second_entry]
    }

    /// Build and record ONE entry, carrying the detail its caller states — the
    /// one place an entry of this log is constructed, so every entry carries the
    /// same members however many resources the call that wrote it acted on.
    ///
    /// `operation_details` is what the call acted WITH, as that call knows it:
    /// the counterpart resource's name for a call that joins or separates two
    /// resources, the rule a public-ports call applied, the add-on a call
    /// enabled or disabled, and [`OPERATION_DETAILS_NONE`] for a call with no
    /// second party.
    pub fn start_detailed_operation(
        &mut self,
        now_ms: i64,
        operation_type: &str,
        subject: OperationSubject<'_>,
        operation_details: &str,
        settles_at_ms: Option<i64>,
    ) -> StoredOperation {
        let id = self.mint_uuid();
        let terminal = settles_at_ms.is_none();
        let operation = StoredOperation {
            id,
            resource_name: subject.resource_name.to_string(),
            resource_type: subject.resource_type.to_string(),
            created_at_ms: now_ms,
            location: subject.location.clone(),
            is_terminal: terminal,
            operation_details: operation_details.to_string(),
            operation_type: operation_type.to_string(),
            status: if terminal {
                OPERATION_STATUS_SUCCEEDED.to_string()
            } else {
                OPERATION_STATUS_STARTED.to_string()
            },
            status_changed_at_ms: now_ms,
            // The error members are reported only by the entries whose recorded
            // form carries them ([`operation_reports_its_error_members`]), and a
            // new entry has failed in no way, so they open empty.
            error_code: operation_reports_its_error_members(operation_type)
                .then(|| OPERATION_ERROR_NONE.to_string()),
            error_details: operation_reports_its_error_members(operation_type)
                .then(|| OPERATION_ERROR_NONE.to_string()),
            settles_at_ms,
        };
        self.record_operation(operation)
    }
}

/// ONE resource an operation-log entry is about: the kind of resource (a value of
/// the modelled `ResourceType` enum), the name it is addressed by, and where it
/// lives.
///
/// Carried as a unit because an entry reports the three together: a call that
/// acts on two resources appends one entry per resource, and each of those
/// entries names ITS OWN resource's type and location rather than the other's
/// (see [`ComAmazonawsLightsailLightsail20161128State::start_operation_pair`]).
#[derive(Debug, Clone, Copy)]
pub struct OperationSubject<'a> {
    pub resource_type: &'a str,
    pub resource_name: &'a str,
    pub location: &'a StoredLocation,
}
