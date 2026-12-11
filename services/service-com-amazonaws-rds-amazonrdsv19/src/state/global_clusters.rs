// SPDX-License-Identifier: CC0-1.0

//! The GLOBAL DATABASE a DB cluster joins: the record this store keeps of one, the endpoint
//! and status it publishes, and the sentences the faults about it are worded as.
//!
//! An Amazon Aurora global database is "a single database that spans multiple Amazon Web
//! Services Regions" with one primary cluster and its secondaries, so it is a resource of its
//! own rather than a member of any one cluster's record — which is why it is held and settled
//! here, beside the clusters that are its members
//! ([`ComAmazonawsRdsAmazonrdsv19State::global_clusters`]).

use super::*;

/// The message a `GlobalClusterAlreadyExistsFault` carries for `identifier`.
///
/// Amazon RDS words this one as a sentence ABOUT the global cluster the request named: the
/// resource type, then the requested identifier unquoted, then "already exists" with no
/// terminal period — so the identifier sits INSIDE the sentence rather than after a colon.
/// The identifier is the only variable part, and it is the one the request carried.
pub fn global_cluster_already_exists_message(identifier: &str) -> String {
    format!("Global cluster {identifier} already exists")
}

/// The message an `InvalidGlobalClusterStateFault` carries for a global database that still
/// holds member clusters.
///
/// Amazon RDS words this family's state refusals as a sentence about the global cluster,
/// naming it by its ARN: the fixed text is "Global Cluster " and " is not empty", and the
/// ARN of the global database the request named is the only variable part. Its primary and
/// secondary clusters have to be detached or deleted first.
pub fn global_cluster_not_empty_message(arn: &str) -> String {
    format!("Global Cluster {arn} is not empty")
}

/// The message an `InvalidGlobalClusterStateFault` carries for a global database whose
/// current status is not one the requested operation can be performed in.
///
/// The same sentence shape as [`global_cluster_not_empty_message`] — the global cluster
/// named by its ARN — carrying the status it is in, which is what the DB cluster and DB
/// instance state faults of this service name as the reason too. Both parts come from the
/// stored record.
pub fn global_cluster_not_available_message(arn: &str, status: &str) -> String {
    format!("Global Cluster {arn} isn't available for the requested operation with status {status}")
}

/// The message a request naming a DB cluster the global database does not hold as a member is
/// refused with.
///
/// Membership is the global database's OWN list of member clusters, so a value that is not
/// among them is a value the call cannot be made with, whatever else is true of it: a cluster
/// of the account that was never attached and a reference that resolves to no cluster at all
/// are both reported as "not found in" the global database rather than as a resource that is
/// not there. The fixed text is "Cluster " and " is not found in global cluster ".
///
/// `named` is the DB cluster the REQUEST carried, in the spelling it wrote — the member that
/// names a cluster here takes "the Amazon Resource Name (ARN) identifying the cluster", so a
/// caller matching the message against what it sent finds it there — and
/// `global_cluster_identifier` is likewise the identifier the request carried.
pub fn cluster_not_in_global_cluster_message(
    named: &str,
    global_cluster_identifier: &str,
) -> String {
    format!("Cluster {named} is not found in global cluster {global_cluster_identifier}")
}

/// A stored Aurora global database cluster: the record `DescribeGlobalClusters` reports.
///
/// Account-scoped rather than regional — see
/// [`ComAmazonawsRdsAmazonrdsv19State::global_clusters`].
#[derive(Debug, Clone)]
pub struct GlobalClusterRecord {
    /// The caller's `GlobalClusterIdentifier`, and this record's key.
    pub identifier: String,
    /// `GlobalClusterResourceId`: the immutable, server-minted id.
    pub resource_id: String,
    /// `Status`.
    pub status: String,
    /// `Engine`.
    pub engine: Option<String>,
    /// `EngineVersion`.
    pub engine_version: Option<String>,
    /// `EngineLifecycleSupport`: the lifecycle type the global cluster is enrolled in —
    /// the value the request named, or [`DEFAULT_ENGINE_LIFECYCLE_SUPPORT`].
    pub engine_lifecycle_support: String,
    /// `DatabaseName`.
    pub database_name: Option<String>,
    /// `StorageEncrypted`.
    pub storage_encrypted: bool,
    /// `DeletionProtection`.
    pub deletion_protection: bool,
    /// The ARNs of the member DB clusters, the PRIMARY (writer) first: that order is what
    /// [`Self::to_wire`] reports as `GlobalClusterMember$IsWriter`, and the regions in
    /// these ARNs are what the documented `region` filter of `DescribeGlobalClusters`
    /// matches on.
    pub member_cluster_arns: Vec<String>,
    /// The HOST this emulator was reached at when the global database was created
    /// ([`reached_emulator_host`]), and `None` where that call reached it at no address of
    /// its own — an in-process call with no socket behind it, or one addressed to a host AWS
    /// itself publishes.
    ///
    /// It is the writer endpoint a global database holding no primary cluster of this store
    /// publishes ([`Self::writer_endpoint`]): the global database is served HERE, so what it
    /// publishes has to be an address this process answers on. Stored at the create rather
    /// than read per response, so every later read of one global database publishes the one
    /// address.
    pub served_host: Option<String>,
    /// The status this record owes, and when; see [`PendingStatus`]. A global cluster is
    /// `available` from its create onwards and only a modify puts it in a transient status,
    /// so this is `None` for a global cluster nothing has changed.
    pub pending_status: Option<PendingStatus>,
    /// `TagList`: the tags `CreateGlobalCluster$Tags` assigned to the global cluster.
    pub tags: Vec<Tag>,
}

impl GlobalClusterRecord {
    /// `arn:aws:rds::<account>:global-cluster:<identifier>`. A global cluster spans
    /// regions, so — as AWS does — the ARN's region segment is EMPTY.
    pub fn arn(&self) -> String {
        emulator_server::emulator_arn(
            ARN_NAMESPACE,
            "",
            &format!("global-cluster:{}", self.identifier),
        )
    }

    /// Whether any member cluster of this global cluster lives in `region`, which is what
    /// the one documented filter of `DescribeGlobalClusters` selects on: "the only
    /// supported filter is `region` … any global cluster with at least one member (primary
    /// or secondary) in the specified Amazon Web Services Regions".
    pub fn has_member_in(&self, region: &str) -> bool {
        self.member_cluster_arns
            .iter()
            .any(|arn| arn_region(arn) == Some(region))
    }

    /// Whether any member cluster of this global cluster is the DB cluster `named`, which is
    /// what the `db-cluster-id` filter of `DescribeGlobalClusters` selects on: the member
    /// clusters are held by ARN, and such a value "accepts DB cluster identifiers and DB
    /// cluster Amazon Resource Names (ARNs)", so both forms are folded to the identifier a DB
    /// cluster is keyed by ([`db_cluster_identifier_of`]).
    ///
    /// A `DBClusterIdentifier` "isn't case-sensitive", so the comparison is not either.
    pub fn has_member_cluster(&self, named: &str) -> bool {
        let wanted = db_cluster_identifier_of(named);
        self.member_cluster_arns
            .iter()
            .any(|arn| db_cluster_identifier_of(arn).eq_ignore_ascii_case(wanted))
    }

    /// `StorageEncryptionType`: "the type of encryption used to protect data at rest IN
    /// the global database cluster".
    ///
    /// Aurora storage is encrypted at rest either way, so the member reports WHICH key
    /// class protects it rather than whether anything does: `sse-kms` — "encrypted using a
    /// customer managed KMS key or Amazon Web Services managed KMS key" — when
    /// `StorageEncrypted` asked for KMS encryption (`CreateGlobalCluster` names no key of
    /// its own, so the key is the Amazon Web Services managed one RDS encrypts with by
    /// default), and otherwise `sse-rds`, "encrypted using an Amazon Web Services owned
    /// KMS key", the key the service applies itself. The third published value, `none`, is
    /// for a global database whose data is not encrypted at all, which this service
    /// creates none of.
    pub fn storage_encryption_type(&self) -> &'static str {
        if self.storage_encrypted {
            STORAGE_ENCRYPTION_TYPE_SSE_KMS
        } else {
            STORAGE_ENCRYPTION_TYPE_SSE_RDS
        }
    }

    /// Accept a modify: the global cluster reports [`GLOBAL_CLUSTER_STATUS_MODIFYING`]
    /// while the change is applied, and the clock owes it
    /// [`GLOBAL_CLUSTER_STATUS_AVAILABLE`] [`STATUS_TRANSITION_DELAY`] later — so a caller
    /// reading straight after the modify sees the transient status the real service
    /// reports, and the requests that status refuses are refused.
    pub fn begin_modifying(&mut self) {
        self.status = GLOBAL_CLUSTER_STATUS_MODIFYING.to_string();
        self.pending_status = Some(PendingStatus::in_a_moment(GLOBAL_CLUSTER_STATUS_AVAILABLE));
    }

    /// Whether this global cluster is in the one status another request can be taken in.
    ///
    /// `InvalidGlobalClusterStateFault` is "the global cluster is in an invalid state and
    /// can't perform the requested operation": a global database with a change still being
    /// applied is in exactly that state, which is what makes two modifies of one global
    /// database serialise and a delete during one refused.
    pub fn is_available(&self) -> bool {
        self.status == GLOBAL_CLUSTER_STATUS_AVAILABLE
    }

    /// Apply a change whose due instant has passed. Returns whether the record is now
    /// gone, exactly as [`DbInstanceRecord::settle`] does.
    ///
    /// `pub(super)` because the store that holds these records settles them
    /// ([`ComAmazonawsRdsAmazonrdsv19State::settle_due_transitions`]), and it lives in the
    /// module above this one.
    pub(super) fn settle(&mut self, now: Instant) -> bool {
        let due = self
            .pending_status
            .as_ref()
            .is_some_and(|pending| now >= pending.due_at);
        if !due {
            return false;
        }
        match self.pending_status.take().map(|pending| pending.change) {
            Some(PendingChange::Status(status)) => self.status = status,
            Some(PendingChange::Removal) => return true,
            // Unreachable: the change was there a line ago, under this one `&mut self`.
            // Answered as "nothing was due" rather than with a panic in a request path.
            None => {}
        }
        false
    }

    /// The writer endpoint this global database publishes: `GlobalCluster$Endpoint`, "the
    /// writer endpoint for the new global database cluster. This endpoint always points to
    /// the writer DB instance in the current primary cluster".
    ///
    /// The ADDRESS this emulator answers those writer sessions at, and never a name of this
    /// process's own composing: `primary_writer_host` is the writer address the global
    /// database's current primary member cluster publishes
    /// ([`ComAmazonawsRdsAmazonrdsv19State::global_cluster_primary_writer_host`]), and
    /// [`Self::served_host`] the address this emulator was reached at behind it, for a global
    /// database holding no primary cluster here — "you can create a global database that is
    /// initially empty" and it still publishes the endpoint its writer is reached at. The whole
    /// derivation, and why an address rather than a name, is [`global_cluster_endpoint_host`].
    ///
    /// A HOST and nothing else: the port a client composes it with is the primary member
    /// cluster's own `Port` — this shape carries none — which is the port that cluster's engine
    /// answers on ([`DbClusterRecord::published_port`]).
    ///
    /// A global database of a sibling control plane's engine publishes no `Endpoint` at all
    /// ([`Self::to_wire`]).
    pub fn writer_endpoint(&self, primary_writer_host: Option<&str>) -> String {
        global_cluster_endpoint_host(primary_writer_host, self.served_host.as_deref())
    }

    /// Project the stored record onto the modelled `GlobalCluster` output shape.
    ///
    /// Three of this model's members belong to this model ALONE: neither sibling control
    /// plane's `GlobalCluster` publishes an `Endpoint`, an `EngineLifecycleSupport` or a
    /// `StorageEncryptionType` (`com.amazonaws.neptune#GlobalCluster` and
    /// `com.amazonaws.docdb#GlobalCluster` both carry the identifier, the resource id, the
    /// ARN, the status, the engine and its version, the database name, the two booleans,
    /// the member list, the failover state and the tags, and nothing else). A global
    /// database of one of their engines is a resource of THAT control plane, so it reports
    /// the members its own API has and not this model's extra three.
    pub fn to_wire(&self, primary_writer_host: Option<&str>) -> GlobalCluster {
        let own_control_plane =
            !is_sibling_control_plane_engine(self.engine.as_deref().unwrap_or_default());
        GlobalCluster {
            global_cluster_identifier: Some(self.identifier.clone()),
            global_cluster_resource_id: Some(self.resource_id.clone()),
            global_cluster_arn: Some(self.arn()),
            status: Some(self.status.clone()),
            engine: self.engine.clone(),
            engine_version: self.engine_version.clone(),
            engine_lifecycle_support: own_control_plane
                .then(|| self.engine_lifecycle_support.clone()),
            database_name: self.database_name.clone(),
            storage_encrypted: Some(self.storage_encrypted),
            // "The type of encryption used to protect data at rest in the global database
            // cluster" — see [`Self::storage_encryption_type`].
            storage_encryption_type: own_control_plane
                .then(|| self.storage_encryption_type().to_string()),
            // The global database's writer endpoint: the address this emulator answers the
            // writer in its current primary cluster at ([`Self::writer_endpoint`]).
            endpoint: own_control_plane.then(|| self.writer_endpoint(primary_writer_host)),
            deletion_protection: Some(self.deletion_protection),
            global_cluster_members: Some(
                self.member_cluster_arns
                    .iter()
                    .enumerate()
                    .map(|(position, arn)| GlobalClusterMember {
                        db_cluster_arn: Some(arn.clone()),
                        // The primary is stored first; every other member is a secondary.
                        is_writer: Some(position == 0),
                        readers: Some(Vec::new()),
                        ..GlobalClusterMember::default()
                    })
                    .collect(),
            ),
            tag_list: Some(self.tags.clone()),
            // `FailoverState` "is empty unless the SwitchoverGlobalCluster or
            // FailoverGlobalCluster operation was called on this global cluster", and
            // neither is implemented in this crate, so nothing can have set one.
            ..GlobalCluster::default()
        }
    }
}

impl ComAmazonawsRdsAmazonrdsv19State {
    /// `record` projected onto the modelled `GlobalCluster`, with the writer endpoint the
    /// global database publishes ([`GlobalClusterRecord::writer_endpoint`]).
    ///
    /// The ONE projection every operation of this service answers a global database with, so
    /// a create, a modify, a promotion and a read cannot disagree about what it publishes.
    pub fn global_cluster_to_wire(&self, record: &GlobalClusterRecord) -> GlobalCluster {
        record.to_wire(self.global_cluster_primary_writer_host(record).as_deref())
    }

    /// The host this emulator answers the WRITER sessions of `record`'s current primary member
    /// cluster at — what `GlobalCluster$Endpoint` "always points to the writer DB instance in
    /// the current primary cluster" means for a global database of this process
    /// ([`global_cluster_endpoint_host`]).
    ///
    /// The primary is the member stored FIRST, the one `GlobalClusterMember$IsWriter` marks
    /// ([`GlobalClusterRecord::member_cluster_arns`]), so a promotion that moves the primary
    /// moves this address with it. It is read off that cluster's OWN published writer endpoint
    /// ([`DbClusterRecord::endpoint`]), so the global database and its primary cannot publish
    /// two different addresses for one writer, and the member ARN carries the Region that
    /// cluster is keyed in.
    ///
    /// `None` for a global database holding no member at all, for one whose primary this store
    /// does not hold, and for one whose primary this emulator answers no plane for, which
    /// publishes the name AWS publishes for it rather than an address of this process
    /// ([`DbClusterRecord::publishes_minted_endpoint_names`]): such a global database publishes
    /// the address this emulator was reached at instead ([`GlobalClusterRecord::served_host`]).
    fn global_cluster_primary_writer_host(&self, record: &GlobalClusterRecord) -> Option<String> {
        let primary = record.member_cluster_arns.first()?;
        let cluster = self.resolve_db_cluster(arn_region(primary)?, primary)?;
        (!cluster.publishes_minted_endpoint_names()).then(|| cluster.endpoint())
    }

    /// The immutable resource id the global database `named` publishes for itself
    /// ([`GlobalClusterRecord::resource_id`]), for a caller reading the record of the DB cluster
    /// `owner_arn` names — `None` for an identifier this store keeps no global database for, for
    /// an `owner_arn` that is not an ARN of this service, and for a global database the account
    /// that cluster belongs to does not own.
    ///
    /// A `GlobalClusterIdentifier` is a name the CALLER chose and identifies a global database
    /// only within one account, so it is resolved INSIDE the scope of the cluster whose record is
    /// being answered: the cluster's ARN names the account that owns that cluster, the global
    /// database's own ARN names the account that owns it, and the id is answered only where the
    /// two are the same account. A name of another account's global database resolves to nothing
    /// rather than to that account's id.
    ///
    /// Read back rather than minted here: the id is the one the create minted and nothing
    /// changes it, so every answer that reports the global database — its own record, and the
    /// record of each cluster that belongs to it — reports one value. It is what the front door
    /// publishes as `GlobalClusterResourceId` on a DB CLUSTER record, a name no view of this
    /// door models, so the element is written at the shared serialize seam, which addresses the
    /// global database by the identifier and the owning cluster's ARN the record itself carries
    /// (`::service_common::rds_front_door_catalog_elements::DoorRecordState`).
    ///
    /// A `GlobalClusterIdentifier` is resolved case-insensitively, the way every request that
    /// names one is, so the key is folded before the lookup.
    pub fn global_cluster_resource_id(&self, owner_arn: &str, named: &str) -> Option<String> {
        let owner = parse_rds_resource_arn(owner_arn)?;
        let record = self.global_clusters.get(&named.to_ascii_lowercase())?;
        let global_arn = record.arn();
        let global = parse_rds_resource_arn(&global_arn)?;
        (global.account == owner.account).then(|| record.resource_id.clone())
    }
}
