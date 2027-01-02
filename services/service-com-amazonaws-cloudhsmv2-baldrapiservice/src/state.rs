// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-cloudhsmv2-baldrapiservice service.
//!
//! This module owns the cluster/HSM records the implemented operations read and
//! write, the id minting that issues identifiers in the form CloudHSM issues them in,
//! and the single place where a clock-owed status transition is materialised
//! ([`settle`]).
//!
//! The network a cluster is placed in is NOT held here: a subnet is Amazon EC2's
//! resource, so [`ec2_subnets`] resolves what a request names against the service
//! that owns subnets and this module stores only what that answer said. A security group
//! is EC2's resource too, so [`ec2_security_group`] creates the one a cluster reports in
//! that same owner and this module stores only the id it answered with.
//!
//! [`settle`]: ComAmazonawsCloudhsmv2BaldrapiserviceState::settle

mod ec2_security_group;
mod ec2_subnets;

pub use ec2_security_group::{
    cluster_security_group_description, cluster_security_group_name,
    provision_cluster_security_group, release_cluster_security_group, HSM_CLIENT_FIRST_PORT,
    HSM_CLIENT_LAST_PORT,
};
pub use ec2_subnets::{
    common_vpc, resolve_requested_subnets, subnet_mapping_of, zone_named_twice, SubnetRecord,
};

use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::ops::types::{BackupRetentionPolicy, Certificates, Cluster, Hsm, Tag};

/// The only value `BackupPolicy` models (`smithy_query(query="shape",shape="BackupPolicy")`
/// lists exactly `DEFAULT`), so every cluster reports it.
pub const BACKUP_POLICY_DEFAULT: &str = "DEFAULT";

/// The only value `BackupRetentionType` models
/// (`smithy_query(query="shape",shape="BackupRetentionPolicy")`).
pub const BACKUP_RETENTION_TYPE_DAYS: &str = "DAYS";

/// The retention window a cluster gets when the request names no
/// `BackupRetentionPolicy`: CloudHSM retains cluster backups for 90 days by
/// default.
pub const DEFAULT_BACKUP_RETENTION_DAYS: &str = "90";

/// The bounds the `BackupRetentionPolicy$Value` doc publishes for the `DAYS`
/// type: "Use a value between 7 - 379."
pub const BACKUP_RETENTION_DAYS_MIN: u32 = 7;
/// Upper bound of the published `BackupRetentionPolicy$Value` range.
pub const BACKUP_RETENTION_DAYS_MAX: u32 = 379;

/// Why a requested `BackupRetentionPolicy` is not one this service accepts.
///
/// The refusal belongs to the policy rather than to the operation that carries it, so
/// `CreateCluster` and `ModifyCluster` refuse the same policy for the same reason and in
/// the same words; each lifts the sentence into the error its own model declares for a
/// request that is not valid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RetentionRefusal {
    /// The policy names only one of its two members.
    Incomplete,
    /// A `DAYS` policy whose value is not a number of days.
    NotANumber(String),
    /// A `DAYS` policy outside the published range.
    OutOfRange(u32),
}

impl RetentionRefusal {
    /// The sentence a refusal of this kind carries.
    pub fn message(&self) -> String {
        match self {
            Self::Incomplete => "BackupRetentionPolicy must carry both Type and Value".to_string(),
            Self::NotANumber(value) => {
                format!("BackupRetentionPolicy Value {value} is not a number of days")
            }
            Self::OutOfRange(days) => format!(
                "BackupRetentionPolicy Value {days} is outside the supported range {}-{}",
                BACKUP_RETENTION_DAYS_MIN, BACKUP_RETENTION_DAYS_MAX
            ),
        }
    }
}

/// Whether `requested` is a backup retention policy this service accepts.
///
/// A policy must carry both members, and a `DAYS` value must lie inside the range the
/// `BackupRetentionPolicy$Value` doc publishes ("Use a value between 7 - 379."), which
/// the modelled `len 1..3` + `^[0-9]+$` constraints do not express.
pub fn validate_backup_retention_policy(
    requested: &BackupRetentionPolicy,
) -> Result<(), RetentionRefusal> {
    let (Some(retention_type), Some(value)) = (&requested.r#type, &requested.value) else {
        return Err(RetentionRefusal::Incomplete);
    };

    if retention_type == BACKUP_RETENTION_TYPE_DAYS {
        let days: u32 = value
            .parse()
            .map_err(|_| RetentionRefusal::NotANumber(value.clone()))?;
        if !(BACKUP_RETENTION_DAYS_MIN..=BACKUP_RETENTION_DAYS_MAX).contains(&days) {
            return Err(RetentionRefusal::OutOfRange(days));
        }
    }

    Ok(())
}

/// The backup retention policy a cluster gets when the request names none:
/// [`DEFAULT_BACKUP_RETENTION_DAYS`] days.
pub fn default_backup_retention_policy() -> BackupRetentionPolicy {
    BackupRetentionPolicy {
        r#type: Some(BACKUP_RETENTION_TYPE_DAYS.to_string()),
        value: Some(DEFAULT_BACKUP_RETENTION_DAYS.to_string()),
    }
}

/// The HSM types this service provisions a cluster with.
///
/// The `HsmType` member doc publishes two ("The allowed values are hsm1.medium and
/// hsm2m.medium"), but `hsm1.medium` is retired: CloudHSM no longer provisions a cluster
/// of that type, so `CreateCluster` refuses one naming it instead of serving it, and
/// `ModifyCluster` refuses to move a cluster to one. Only a type in this catalog is
/// accepted.
pub const HSM_TYPES: &[&str] = &["hsm2m.medium"];

/// The sentence this service refuses a request naming an `HsmType` outside
/// [`HSM_TYPES`] with, as CloudHSM states it. One sentence for the class, with no part
/// of the request in it, shared by every operation that takes an `HsmType`.
pub const HSM_TYPE_UNSUPPORTED_TEXT: &str = "Provided HsmType is not supported.";

/// The `NetworkType` a cluster gets when the request names none: the
/// `Cluster$NetworkType` doc says "The cluster's NetworkType can be IPv4 (the
/// default) or DUALSTACK".
pub const DEFAULT_NETWORK_TYPE: &str = "IPV4";

/// The `NetworkType` whose HSMs also carry an IPv6 ENI address.
pub const NETWORK_TYPE_DUALSTACK: &str = "DUALSTACK";

/// The `ClusterMode` a cluster gets when the request names none. CloudHSM
/// clusters are FIPS-mode unless the caller asks for `NON_FIPS`.
pub const DEFAULT_CLUSTER_MODE: &str = "FIPS";

/// The region used to name a cluster's Availability Zones when the request
/// carries no SigV4 credential scope to read one from.
pub const DEFAULT_REGION: &str = "us-east-1";

/// How long after the call that starts it a status transition this emulator owes
/// becomes due (`CREATE_IN_PROGRESS` -> `UNINITIALIZED`, `CREATE_IN_PROGRESS` ->
/// `ACTIVE`, `DELETE_IN_PROGRESS` -> gone). A chosen span, not an AWS-documented
/// duration: it only has to be non-zero, so a caller that acts straight after a
/// create or delete still observes the transient state.
pub const TRANSITION_DELAY: Duration = Duration::from_millis(400);

/// The most LIVE clusters this emulator's store holds — the ones that have not been
/// taken into deletion.
///
/// A generated emulator keeps its resources in memory for the life of the process
/// and `CreateCluster` is the only thing that adds one, so the store needs a
/// maximum entry count: this is the emulator's OWN ceiling, well above AWS's own
/// per-region cluster quota, not a modelled limit. A cluster whose deletion has been
/// accepted is no longer one of them; the records those leave behind are bounded
/// separately, by [`MAX_DELETED_CLUSTERS`].
pub const MAX_CLUSTERS: usize = 100;

/// The most HSMs one cluster holds — again the emulator's own ceiling, at AWS's
/// published maximum number of HSMs in a CloudHSM cluster. Without it a caller
/// that supplies its own `IpAddress` grows a cluster's HSM list without limit.
pub const MAX_HSMS_PER_CLUSTER: usize = 28;

/// The most deleted clusters the store keeps as the describable records their
/// deletion leaves behind.
///
/// A cluster that has finished deleting keeps REPORTING its terminal state for the
/// life of the process, so nothing in the lifecycle takes its record out again and
/// repeated create/delete cycles would grow the store without bound. This is the
/// emulator's own ceiling on that growth, not an AWS-documented retention window:
/// once the store holds more such records than this, the ones deleted LONGEST ago
/// are reclaimed first ([`ComAmazonawsCloudhsmv2BaldrapiserviceState::reclaim_excess_deleted_clusters`]),
/// so a caller reading back a cluster it has just deleted always finds it.
pub const MAX_DELETED_CLUSTERS: usize = 100;

/// Cluster states this service reports. Spelled exactly as `ClusterState` models
/// them (`smithy_query(query="shape",shape="ClusterState")`).
pub const CLUSTER_CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";
/// A cluster that finished creating and is waiting for `InitializeCluster`.
pub const CLUSTER_UNINITIALIZED: &str = "UNINITIALIZED";
/// A cluster `InitializeCluster` has accepted a cluster certificate for.
pub const CLUSTER_INITIALIZE_IN_PROGRESS: &str = "INITIALIZE_IN_PROGRESS";
/// A cluster whose certificate has been installed: the cluster is claimed.
pub const CLUSTER_INITIALIZED: &str = "INITIALIZED";
/// A claimed cluster whose HSMs serve cryptographic requests.
pub const CLUSTER_ACTIVE: &str = "ACTIVE";
/// A cluster `DeleteCluster` has accepted.
pub const CLUSTER_DELETE_IN_PROGRESS: &str = "DELETE_IN_PROGRESS";
/// A deleted cluster.
pub const CLUSTER_DELETED: &str = "DELETED";

/// The cluster states in which CloudHSM serves a move of a cluster's HSM type.
///
/// Moving the type is a migration of the HSMs a claimed cluster holds key material in, so
/// it is gated on the cluster having been claimed — its certificate installed. Every other
/// state of `ClusterState` (`smithy_query(query="shape",shape="ClusterState")`) is either
/// on the way to one of these (`CREATE_IN_PROGRESS`, `UNINITIALIZED`,
/// `INITIALIZE_IN_PROGRESS`), mid-change (`UPDATE_IN_PROGRESS`, `MODIFY_IN_PROGRESS`,
/// `ROLLBACK_IN_PROGRESS`, `PENDING_ROLLBACK`, `DEGRADED`) or on the way out
/// (`DELETE_IN_PROGRESS`, `DELETED`), and a cluster in one of those holds nothing a
/// migration could move.
///
/// A cluster's backup retention window is NOT gated this way, and no state of a cluster
/// this service holds refuses one: the window is how long the service keeps that cluster's
/// backups, which needs neither an HSM nor a cluster certificate, and neither the
/// operation's documentation nor `BackupRetentionPolicy`'s states a lifecycle
/// precondition for changing it.
pub const HSM_TYPE_MIGRATION_CLUSTER_STATES: &[&str] = &[CLUSTER_INITIALIZED, CLUSTER_ACTIVE];

/// HSM states this service reports, spelled as `HsmState` models them.
pub const HSM_CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";
/// An HSM that finished creating.
pub const HSM_ACTIVE: &str = "ACTIVE";
/// An HSM `DeleteHsm` has accepted.
pub const HSM_DELETE_IN_PROGRESS: &str = "DELETE_IN_PROGRESS";

/// The prefix a backup's identifier carries, from the modelled `ResourceId` pattern
/// `^(?:cluster|backup)-[2-7a-zA-Z]{11,16}$` that names a tagged resource.
pub const BACKUP_ID_PREFIX: &str = "backup-";

/// The most tags one resource carries: `TagList` is modelled `len 1..50`
/// (`smithy_query(query="shape",shape="TagList")`) both for the tags a request carries
/// and for the tags a resource reports, so a resource holds at most that many.
pub const MAX_TAGS_PER_RESOURCE: usize = 50;

/// The tag-key namespace AWS keeps for the tags it sets itself, which a caller cannot
/// write: AWS's tagging requirements reserve keys beginning with this prefix for Amazon
/// Web Services, and the modelled `Tag$Key` pattern
/// `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$` admits `:` — so a key in that namespace satisfies
/// every modelled constraint and the reservation has to be applied by the operations that
/// write tags. Matched whatever case the key spells it in, since the namespace is reserved
/// rather than the spelling.
pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// The sentence this service refuses a tag write naming a key or a value it does not
/// accept with. One sentence for the class, as CloudHSM states it, with no part of the
/// request in it.
pub const MALFORMED_TAG_TEXT: &str =
    "The request is malformed because of invalid patterns in tag keys or values.";

/// Whether `key` sits in the namespace [`RESERVED_TAG_KEY_PREFIX`] names.
pub fn is_reserved_tag_key(key: &str) -> bool {
    key.to_lowercase().starts_with(RESERVED_TAG_KEY_PREFIX)
}

/// Whether any tag of `tags` is one a caller cannot write, so the whole request is
/// refused and NOTHING of it is stored.
pub fn names_unwritable_tag(tags: &[Tag]) -> bool {
    tags.iter().any(|tag| is_reserved_tag_key(&tag.key))
}

/// The alphabet every cloudhsm identifier this service ISSUES draws its body from: the
/// lowercase base32 alphabet `[a-z2-7]`.
///
/// The modelled patterns (`^cluster-[2-7a-zA-Z]{11,16}$`, `^hsm-[2-7a-zA-Z]{11,16}$`,
/// `^backup-[2-7a-zA-Z]{11,16}$`) are wider ACCEPTANCE patterns: they also admit
/// uppercase letters and bodies of up to 16 characters, because a pattern says what a
/// request may carry, not what the service hands back. An identifier CloudHSM issues is
/// lowercase base32, so nothing minted here carries a character outside this alphabet.
const ID_ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz234567";

/// How many alphabet characters a minted `cluster-`/`hsm-` id carries: the length of an
/// issued body, inside the modelled 11..16 acceptance window.
const ID_BODY_LEN: usize = 11;

/// The direction tokens an Availability Zone name may carry, per the
/// `ExternalAz` pattern `^[a-z]{2}(-(gov))?-(east|west|north|south|central){1,2}-\d[a-z]$`.
const AZ_DIRECTIONS: &[&str] = &["east", "west", "north", "south", "central"];

/// What the clock owes a record once [`Pending::due`] passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owed {
    /// Move the record to this state.
    ToState(&'static str),
    /// Drop the record (a deleted HSM leaves its cluster's `Hsms` list).
    Removal,
}

/// A transition this emulator owes a record, and the instant it comes due. The
/// instant is stored, never slept on.
#[derive(Debug, Clone, Copy)]
pub struct Pending {
    /// When the transition is due.
    pub due: SystemTime,
    /// What is owed.
    pub owed: Owed,
}

impl Pending {
    /// A transition due [`TRANSITION_DELAY`] after `now`.
    pub fn after(now: SystemTime, owed: Owed) -> Self {
        Self {
            due: now + TRANSITION_DELAY,
            owed,
        }
    }
}

/// One HSM inside a cluster.
#[derive(Debug, Clone)]
pub struct HsmRecord {
    /// The HSM's id, of the issued form `^hsm-[a-z2-7]{11}$` — inside the modelled
    /// acceptance pattern `^hsm-[2-7a-zA-Z]{11,16}$`.
    pub hsm_id: String,
    /// The cluster that contains it.
    pub cluster_id: String,
    /// The AZ it was created in.
    pub availability_zone: String,
    /// The cluster subnet that maps to that AZ.
    pub subnet_id: String,
    /// The HSM's elastic network interface id.
    pub eni_id: String,
    /// The ENI's IPv4 address.
    pub eni_ip: String,
    /// The ENI's IPv6 address, for a `DUALSTACK` cluster only.
    pub eni_ip_v6: Option<String>,
    /// The cluster's HSM type, which every HSM in it shares.
    pub hsm_type: String,
    /// The HSM's state, one of `HsmState`.
    pub state: String,
    /// A description of that state.
    pub state_message: Option<String>,
    /// The transition the clock owes this HSM, if any.
    pub pending: Option<Pending>,
}

impl HsmRecord {
    /// This record as the modelled `Hsm` shape.
    pub fn to_shape(&self) -> Hsm {
        Hsm {
            availability_zone: Some(self.availability_zone.clone()),
            cluster_id: Some(self.cluster_id.clone()),
            subnet_id: Some(self.subnet_id.clone()),
            eni_id: Some(self.eni_id.clone()),
            eni_ip: Some(self.eni_ip.clone()),
            eni_ip_v6: self.eni_ip_v6.clone(),
            hsm_id: self.hsm_id.clone(),
            hsm_type: Some(self.hsm_type.clone()),
            state: Some(self.state.clone()),
            state_message: self.state_message.clone(),
        }
    }

    /// Whether this HSM is on its way out, so it can no longer be selected for
    /// deletion.
    pub fn is_deleting(&self) -> bool {
        self.state == HSM_DELETE_IN_PROGRESS
    }
}

/// One CloudHSM cluster.
#[derive(Debug, Clone)]
pub struct ClusterRecord {
    /// The cluster's id, of the issued form `^cluster-[a-z2-7]{11}$` — inside the
    /// modelled acceptance pattern `^cluster-[2-7a-zA-Z]{11,16}$`.
    pub cluster_id: String,
    /// The HSM type every HSM in the cluster has.
    pub hsm_type: String,
    /// The cluster's state, one of `ClusterState`.
    pub state: String,
    /// A description of that state.
    pub state_message: Option<String>,
    /// When `CreateCluster` minted it.
    pub create_timestamp: SystemTime,
    /// AZ -> subnet, one subnet per AZ.
    pub subnet_mapping: HashMap<String, String>,
    /// The VPC the subnets live in.
    pub vpc_id: String,
    /// The security group the cluster's HSMs sit behind, as the service that OWNS security
    /// groups minted it ([`ec2_security_group`]) — `None` for a cluster no group could be
    /// created for, which reports none rather than an id EC2 never issued.
    pub security_group: Option<String>,
    /// The cluster's backup policy.
    pub backup_policy: String,
    /// How long backups are retained.
    pub backup_retention_policy: BackupRetentionPolicy,
    /// `FIPS` or `NON_FIPS`.
    pub mode: String,
    /// `IPV4` or `DUALSTACK`.
    pub network_type: String,
    /// The backup the cluster was restored from, when it was.
    pub source_backup_id: Option<String>,
    /// The PRECO password a claimed cluster reports once its HSMs have produced one.
    /// Nothing in this emulator can: `InitializeCluster` installs the certificate a claim
    /// submits and leaves this absent rather than inventing a credential.
    pub pre_co_password: Option<String>,
    /// The cluster's certificates, which only an initialized cluster has. A cluster
    /// without them still REPORTS the member, as the empty structure
    /// ([`ClusterRecord::to_shape`]).
    pub certificates: Option<Certificates>,
    /// The HSMs in the cluster.
    pub hsms: Vec<HsmRecord>,
    /// The cluster's tags.
    pub tags: Vec<Tag>,
    /// The transition the clock owes this cluster, if any.
    pub pending: Option<Pending>,
    /// When `DeleteCluster` accepted this cluster's deletion, if it has. The record
    /// stays describable in its terminal state from then on; this is only the order
    /// in which the store reclaims the records it holds beyond
    /// [`MAX_DELETED_CLUSTERS`].
    pub deleted_at: Option<SystemTime>,
}

impl ClusterRecord {
    /// This record as the modelled `Cluster` shape, HSMs included.
    pub fn to_shape(&self) -> Cluster {
        Cluster {
            backup_policy: Some(self.backup_policy.clone()),
            backup_retention_policy: Some(self.backup_retention_policy.clone()),
            cluster_id: Some(self.cluster_id.clone()),
            create_timestamp: Some(::aws_smithy_types::DateTime::from(self.create_timestamp)),
            hsms: Some(self.hsms.iter().map(HsmRecord::to_shape).collect()),
            hsm_type: Some(self.hsm_type.clone()),
            // Only a cluster whose HSM type was MOVED to another type can be rolled
            // back to the one it had. Every type this service provisions is in
            // [`HSM_TYPES`], which holds one, so the only type `ModifyCluster` accepts
            // for a cluster is the type that cluster already has: no cluster of this
            // emulator has an original type to roll back to, and none reports a rollback
            // window.
            hsm_type_rollback_expiration: None,
            pre_co_password: self.pre_co_password.clone(),
            security_group: self.security_group.clone(),
            source_backup_id: self.source_backup_id.clone(),
            state: Some(self.state.clone()),
            state_message: self.state_message.clone(),
            subnet_mapping: Some(self.subnet_mapping.clone()),
            vpc_id: Some(self.vpc_id.clone()),
            network_type: Some(self.network_type.clone()),
            // `Certificates` is reported for every cluster, whatever it holds: a cluster
            // that has not been initialized has none of them yet, which is the empty
            // structure rather than an absent member, so the usual "is the CSR available
            // yet?" read finds no CSR instead of finding no `Certificates` at all.
            certificates: Some(self.certificates.clone().unwrap_or_default()),
            // `TagList` is modelled `len 1..50`, so an untagged cluster reports no
            // list rather than an empty one.
            tag_list: (!self.tags.is_empty()).then(|| self.tags.clone()),
            mode: Some(self.mode.clone()),
        }
    }

    /// Whether the cluster has been deleted or is being deleted, so it is no
    /// longer a resource another operation can act on.
    pub fn is_gone(&self) -> bool {
        self.state == CLUSTER_DELETE_IN_PROGRESS || self.state == CLUSTER_DELETED
    }

    /// Whether the cluster's lifecycle state admits a move of its HSM type, by the rule
    /// [`HSM_TYPE_MIGRATION_CLUSTER_STATES`] states: read BEFORE the type the request names
    /// is judged, so a cluster holding nothing to migrate is reported as being in the state
    /// it is in whatever type the request asks for.
    pub fn admits_hsm_type_migration(&self) -> bool {
        HSM_TYPE_MIGRATION_CLUSTER_STATES.contains(&self.state.as_str())
    }

    /// Whether the cluster is waiting to be claimed, which is the only state
    /// `InitializeCluster` installs a cluster certificate from.
    pub fn is_awaiting_claim(&self) -> bool {
        self.state == CLUSTER_UNINITIALIZED
    }

    /// The Region the cluster is placed in, read off the Availability Zones of the subnets
    /// it was created in ([`region_of_zone`]): a cluster lives in the Region whose zones
    /// hold its subnets, and its ARN carries that Region. `None` for a record mapped to no
    /// zone at all.
    pub fn region(&self) -> Option<&str> {
        // The lowest zone name, so the answer does not depend on a hash order; every zone
        // of one cluster is in one Region, because every one of its subnets is in one VPC.
        self.subnet_mapping
            .keys()
            .filter_map(|zone| region_of_zone(zone))
            .min()
    }

    /// The position of `az` among this cluster's mapped Availability Zones, used
    /// to keep each AZ's synthesized addresses in their own /24.
    pub fn az_index(&self, az: &str) -> u8 {
        let mut zones: Vec<&String> = self.subnet_mapping.keys().collect();
        zones.sort();
        zones
            .iter()
            .position(|zone| zone.as_str() == az)
            .unwrap_or(0)
            .min(u8::MAX as usize) as u8
    }

    /// The lowest host number in this AZ's synthesized /24 that no HSM in the
    /// cluster holds, or `None` when every address in it is taken.
    ///
    /// The emulator models no VPC CIDRs, so an HSM the caller gave no address
    /// gets one from `10.0.<az>.0/24` (RFC 1918), skipping `.1`-`.3`, which AWS
    /// reserves in every subnet.
    pub fn free_eni_host(&self, az_index: u8) -> Option<u8> {
        (4u8..=254).find(|host| {
            let ip = format!("10.0.{az_index}.{host}");
            !self.hsms.iter().any(|hsm| hsm.eni_ip == ip)
        })
    }

    /// Whether any HSM in this cluster already holds `ip`.
    pub fn eni_ip_in_use(&self, ip: &str) -> bool {
        self.hsms.iter().any(|hsm| hsm.eni_ip == ip)
    }
}

/// Per-service state for com-amazonaws-cloudhsmv2-baldrapiservice. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsCloudhsmv2BaldrapiserviceState {
    /// Every cluster this emulator holds, keyed by cluster id.
    pub clusters: HashMap<String, ClusterRecord>,
    /// Bumped once per minted id, so two ids minted in the same instant differ.
    pub id_counter: u64,
}

impl ComAmazonawsCloudhsmv2BaldrapiserviceState {
    /// Materialise every status transition the clock has already made due.
    ///
    /// Called at the top of every handler, including the reporting ones: the
    /// change was owed at `now` whether or not anybody called, so applying it
    /// here is what makes a read and a later read agree.
    pub fn settle(&mut self, now: SystemTime) {
        for cluster in self.clusters.values_mut() {
            if let Some(pending) = cluster.pending {
                if now >= pending.due {
                    cluster.pending = None;
                    if let Owed::ToState(next) = pending.owed {
                        cluster.state = next.to_string();
                        cluster.state_message = None;
                    }
                }
            }

            cluster.hsms.retain(|hsm| {
                !hsm.pending
                    .is_some_and(|pending| now >= pending.due && pending.owed == Owed::Removal)
            });

            for hsm in &mut cluster.hsms {
                if let Some(pending) = hsm.pending {
                    if now >= pending.due {
                        hsm.pending = None;
                        if let Owed::ToState(next) = pending.owed {
                            hsm.state = next.to_string();
                            hsm.state_message = None;
                        }
                    }
                }
            }
        }
    }

    /// How many of the clusters this emulator holds are still live — a record a deleted
    /// cluster left behind occupies no room under [`MAX_CLUSTERS`].
    pub fn live_cluster_count(&self) -> usize {
        self.clusters
            .values()
            .filter(|cluster| !cluster.is_gone())
            .count()
    }

    /// Reclaim the records of the clusters deleted longest ago, until the store holds no
    /// more than [`MAX_DELETED_CLUSTERS`] of them.
    ///
    /// Called by the operation that ADDS one, never by a read: a cluster that has been
    /// deleted stays describable in its terminal state, and only another deletion past
    /// the store's own ceiling takes the oldest ones out.
    pub fn reclaim_excess_deleted_clusters(&mut self) {
        let mut deleted: Vec<(SystemTime, String)> = self
            .clusters
            .values()
            .filter_map(|cluster| {
                cluster
                    .deleted_at
                    .map(|at| (at, cluster.cluster_id.clone()))
            })
            .collect();
        let Some(excess) = deleted.len().checked_sub(MAX_DELETED_CLUSTERS) else {
            return;
        };
        // Oldest deletion first, ties broken by id so the eviction order is total.
        deleted.sort();
        for (_, cluster_id) in deleted.into_iter().take(excess) {
            self.clusters.remove(&cluster_id);
        }
    }

    /// The clusters this emulator holds, oldest first and ties broken by id, so
    /// paging over them is stable.
    pub fn ordered_clusters(&self) -> Vec<&ClusterRecord> {
        let mut clusters: Vec<&ClusterRecord> = self.clusters.values().collect();
        clusters.sort_by(|a, b| {
            a.create_timestamp
                .cmp(&b.create_timestamp)
                .then_with(|| a.cluster_id.cmp(&b.cluster_id))
        });
        clusters
    }

    /// The cluster `cluster_id` names, if this emulator holds it.
    pub fn cluster(&self, cluster_id: &str) -> Option<&ClusterRecord> {
        self.clusters.get(cluster_id)
    }

    /// The resource the identifier `resource_id` names, or `None` when this service holds
    /// no such resource any more.
    ///
    /// A tagged resource is identified by the modelled `ResourceId` pattern
    /// `^(?:cluster|backup)-[2-7a-zA-Z]{11,16}$`, so an identifier can name a cluster or
    /// a backup. This emulator holds no backups — every backup operation
    /// (`DescribeBackups` through `RestoreBackup`) is still scaffolded, and nothing mints
    /// one — so only a cluster identifier resolves.
    ///
    /// A cluster `DeleteCluster` has accepted is NOT one of them: the record it leaves
    /// behind keeps reporting its terminal state to the describe that reports records
    /// ([`Self::ordered_clusters`]), but every operation KEYED by a resource identifier
    /// resolves against the resources this service still has, so a deleted cluster
    /// resolves to nothing from the instant its deletion was accepted.
    pub fn live_resource(&self, resource_id: &str) -> Option<&ClusterRecord> {
        self.cluster(resource_id)
            .filter(|cluster| !cluster.is_gone())
    }

    /// The tags held for the resource `resource_id` names, or `None` when this emulator
    /// holds no such resource.
    ///
    /// Resolved through [`Self::live_resource`], so a tag set does not outlive the
    /// resource that carries it: the same identifiers a tag WRITE resolves
    /// ([`Self::resource_tags_mut`]), no more.
    pub fn resource_tags(&self, resource_id: &str) -> Option<&[Tag]> {
        self.live_resource(resource_id)
            .map(|cluster| cluster.tags.as_slice())
    }

    /// The resource the identifier `resource_id` names, for an operation that WRITES it:
    /// [`Self::live_resource`]'s rule, read for writing.
    pub fn live_resource_mut(&mut self, resource_id: &str) -> Option<&mut ClusterRecord> {
        self.clusters
            .get_mut(resource_id)
            .filter(|cluster| !cluster.is_gone())
    }

    /// The tags held for the resource `resource_id` names, for an operation that WRITES
    /// them, or `None` when this emulator holds no such resource.
    ///
    /// The identifiers [`Self::live_resource`] resolves, read for writing.
    pub fn resource_tags_mut(&mut self, resource_id: &str) -> Option<&mut Vec<Tag>> {
        self.live_resource_mut(resource_id)
            .map(|cluster| &mut cluster.tags)
    }

    /// 32 bytes derived from `domain`, a per-state counter and the wall clock, so
    /// every minted id is distinct from every other.
    fn digest(&mut self, domain: &str) -> [u8; 32] {
        self.id_counter = self.id_counter.wrapping_add(1);
        let mut hasher = Sha256::new();
        hasher.update(domain.as_bytes());
        hasher.update(self.id_counter.to_be_bytes());
        hasher.update(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
                .to_be_bytes(),
        );
        hasher.finalize().into()
    }

    /// A fresh cluster id of the form CloudHSM issues one in, `^cluster-[a-z2-7]{11}$`.
    pub fn mint_cluster_id(&mut self) -> String {
        loop {
            let body = encode_in_id_alphabet(&self.digest("cluster"), ID_BODY_LEN);
            let id = format!("cluster-{body}");
            if !self.clusters.contains_key(&id) {
                return id;
            }
        }
    }

    /// A fresh HSM id of the form CloudHSM issues one in, `^hsm-[a-z2-7]{11}$`, unique
    /// across every cluster this emulator holds.
    pub fn mint_hsm_id(&mut self) -> String {
        loop {
            let body = encode_in_id_alphabet(&self.digest("hsm"), ID_BODY_LEN);
            let id = format!("hsm-{body}");
            let taken = self
                .clusters
                .values()
                .any(|cluster| cluster.hsms.iter().any(|hsm| hsm.hsm_id == id));
            if !taken {
                return id;
            }
        }
    }

    /// A fresh ENI id matching `^eni-[0-9a-fA-F]{8,17}$`.
    pub fn mint_eni_id(&mut self) -> String {
        let digest = self.digest("eni");
        format!("eni-{}", hex_body(&digest, 17))
    }
}

/// The sentence CloudHSM refuses a request naming a resource it cannot find with.
///
/// AWS answers `CloudHsmResourceNotFoundException` with one fixed text for the class and
/// the identifier the request named in it, whatever kind of resource that identifier
/// names, so every operation that cannot resolve one refuses it in these words.
pub fn resource_not_found_text(resource_id: &str) -> String {
    format!("The resource '{resource_id}' was not found.")
}

/// The sentence CloudHSM refuses a modification of a cluster whose lifecycle state does
/// not admit that modification with.
///
/// The fixed text is the service's; the two variable parts are the identifier the request
/// named and the state the store holds for that cluster, so the client reads which state
/// blocked the call and can retry the same request once the cluster leaves it.
pub fn cluster_not_modifiable_text(cluster_id: &str, state: &str) -> String {
    format!("Cluster {cluster_id} is in state {state} and cannot be modified.")
}

/// The sentence CloudHSM refuses a claim of a cluster whose lifecycle state does not admit
/// one with — a cluster that has already been claimed, or that is not finished creating.
///
/// Formed as [`cluster_not_modifiable_text`] is, over the operation being refused: the same
/// two variable parts, the identifier the request named and the state the store holds.
pub fn cluster_not_initializable_text(cluster_id: &str, state: &str) -> String {
    format!("Cluster {cluster_id} is in state {state} and cannot be initialized.")
}

/// The word a refusal names the resource `resource_id` identifies by.
///
/// A tagged resource is identified by the modelled `ResourceId` pattern
/// `^(?:cluster|backup)-[2-7a-zA-Z]{11,16}$`, so the identifier itself names the kind.
pub fn resource_kind(resource_id: &str) -> &'static str {
    if resource_id.starts_with(BACKUP_ID_PREFIX) {
        "backup"
    } else {
        "cluster"
    }
}

/// `len` characters of `digest`, each byte folded into [`ID_ALPHABET`] — so every
/// character of a minted id body is one that alphabet holds.
fn encode_in_id_alphabet(digest: &[u8], len: usize) -> String {
    digest
        .iter()
        .take(len)
        .map(|byte| char::from(ID_ALPHABET[usize::from(*byte) % ID_ALPHABET.len()]))
        .collect()
}

/// `len` lowercase hex characters of `digest`.
fn hex_body(digest: &[u8], len: usize) -> String {
    let mut encoded = hex::encode(digest);
    encoded.truncate(len);
    encoded
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsCloudhsmv2BaldrapiserviceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsCloudhsmv2BaldrapiserviceState>)
}

/// The region a request was signed for, or [`DEFAULT_REGION`] when it carries no
/// SigV4 credential scope or one whose region cannot name an Availability Zone
/// the `ExternalAz` pattern accepts.
pub fn request_region(ctx: &smithy_server_runtime::OperationContext<'_>) -> String {
    emulator_server::sigv4_credential_scope(&ctx.parts().headers)
        .map(|scope| scope.region)
        .filter(|region| region_names_modelled_azs(region))
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// The ARN CloudHSM addresses the resource `resource_id` names by, in `region`.
///
/// The modelled `CloudHsmArn`
/// (`^arn:aws(-(us-gov))?:cloudhsm:<region>:<account>:(backup/backup|cluster/cluster|hsm/hsm)-[2-7a-zA-Z]{11,16}$`)
/// writes the resource field as `<kind>/<identifier>`, and the identifier itself names the
/// kind ([`resource_kind`]), so one function serves every kind of resource this service
/// addresses. Built through the one builder every ARN of this emulator comes from, so the
/// partition, the account and the field order are not spelled here.
pub fn resource_arn(region: &str, resource_id: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("{}/{resource_id}", resource_kind(resource_id)),
    )
}

/// The vendor namespace a CloudHSM ARN carries — the service's own, shared with CloudHSM
/// Classic, as the modelled `CloudHsmArn` pattern spells it.
pub const ARN_NAMESPACE: &str = "cloudhsm";

/// The Region an Availability Zone name belongs to: the zone's trailing letter dropped.
///
/// An AZ name is its Region followed by one letter (the modelled `ExternalAz` pattern
/// `^[a-z]{2}(-(gov))?-(east|west|north|south|central){1,2}-\d[a-z]$`), so a zone name
/// carries the Region it is in. `None` for a value that is no such zone name.
pub fn region_of_zone(zone: &str) -> Option<&str> {
    // Read back to front: the zone letter is one ASCII character, so what precedes it is
    // the Region label, which has to be one this service's zones are named from.
    let letter = zone.chars().next_back()?;
    if !letter.is_ascii_lowercase() {
        return None;
    }
    let region = &zone[..zone.len() - 1];
    region_names_modelled_azs(region).then_some(region)
}

/// Whether `<region><letter>` can satisfy the modelled `ExternalAz` pattern
/// `^[a-z]{2}(-(gov))?-(east|west|north|south|central){1,2}-\d[a-z]$`.
pub fn region_names_modelled_azs(region: &str) -> bool {
    let mut fields = region.split('-').peekable();
    let Some(country) = fields.next() else {
        return false;
    };
    if country.len() != 2 || !country.bytes().all(|b| b.is_ascii_lowercase()) {
        return false;
    }
    if fields.peek().is_some_and(|field| *field == "gov") {
        fields.next();
    }
    let mut directions = 0;
    while fields
        .peek()
        .is_some_and(|field| AZ_DIRECTIONS.contains(field))
    {
        fields.next();
        directions += 1;
    }
    if !(1..=2).contains(&directions) {
        return false;
    }
    let Some(number) = fields.next() else {
        return false;
    };
    number.len() == 1 && number.as_bytes()[0].is_ascii_digit() && fields.next().is_none()
}

/// The IPv6 address an HSM's ENI carries in a `DUALSTACK` cluster.
///
/// The emulator models no VPC CIDRs, so the address is synthesized from the same
/// two values the IPv4 one is — the Availability Zone's position in the cluster's
/// subnet mapping and the ENI's host number — inside `2001:db8::/32`, the prefix
/// RFC 3849 reserves for documentation, so it can never name real infrastructure.
pub fn synthesized_eni_ip_v6(az_index: u8, eni_ip: &str) -> String {
    let host: u32 = eni_ip
        .rsplit('.')
        .next()
        .and_then(|octet| octet.parse().ok())
        .unwrap_or_else(|| u32::from(az_index));
    format!("2001:db8:0:{az_index:x}::{host:x}")
}

/// A `NextToken` that resumes a paged listing at `resume_at` — the id of the cluster
/// a `DescribeClusters` page continues at, or the key of the tag a `ListTags` page
/// does.
///
/// Hex-encoded rather than returned raw so a client cannot read a resource id or a
/// tag key out of a pagination token, and so a token this emulator did not mint is
/// refused rather than silently treated as one. `NextToken` is modelled
/// `len 0..256`, which a hex-encoded cluster id or tag key stays well inside.
pub fn encode_next_token(resume_at: &str) -> String {
    hex::encode(resume_at)
}

/// The value a `NextToken` resumes at, or `None` when the token was not
/// minted by [`encode_next_token`].
pub fn decode_next_token(token: &str) -> Option<String> {
    let bytes = hex::decode(token).ok()?;
    let resume_at = String::from_utf8(bytes).ok()?;
    (!resume_at.is_empty()).then_some(resume_at)
}

#[cfg(test)]
mod deleted_clusters {
    //! What the store does with a cluster whose deletion has come due: it keeps
    //! reporting it. The clock is supplied to [`settle`] rather than waited for, so a
    //! case names the instant it reads the store at.
    //!
    //! [`settle`]: ComAmazonawsCloudhsmv2BaldrapiserviceState::settle

    use super::*;

    /// An identifier inside the modelled `^cluster-[2-7a-zA-Z]{11,16}$` pattern, distinct
    /// per `index`.
    fn cluster_id(index: usize) -> String {
        let letter = |value: usize| char::from(b'a' + (value % 26) as u8);
        format!(
            "cluster-aabbccdde{}{}",
            letter(index / 26),
            letter(index)
        )
    }

    /// A cluster record as `CreateCluster` mints one, minus the transition it owes.
    fn cluster(cluster_id: &str, created: SystemTime) -> ClusterRecord {
        ClusterRecord {
            cluster_id: cluster_id.to_string(),
            hsm_type: HSM_TYPES[0].to_string(),
            state: CLUSTER_UNINITIALIZED.to_string(),
            state_message: None,
            create_timestamp: created,
            subnet_mapping: HashMap::new(),
            vpc_id: "vpc-0123456789abcdef0".to_string(),
            security_group: Some("sg-0123456789abcdef0".to_string()),
            backup_policy: BACKUP_POLICY_DEFAULT.to_string(),
            backup_retention_policy: default_backup_retention_policy(),
            mode: DEFAULT_CLUSTER_MODE.to_string(),
            network_type: DEFAULT_NETWORK_TYPE.to_string(),
            source_backup_id: None,
            pre_co_password: None,
            certificates: None,
            hsms: Vec::new(),
            tags: Vec::new(),
            pending: None,
            deleted_at: None,
        }
    }

    /// A store holding one cluster that `DeleteCluster` has just accepted at `now`, as
    /// that operation leaves it: deleting, owed its terminal state, stamped with when
    /// the deletion was accepted.
    fn store_with_a_deleting_cluster(
        now: SystemTime,
    ) -> ComAmazonawsCloudhsmv2BaldrapiserviceState {
        let mut store = ComAmazonawsCloudhsmv2BaldrapiserviceState::default();
        let mut record = cluster(&cluster_id(0), now);
        record.state = CLUSTER_DELETE_IN_PROGRESS.to_string();
        record.pending = Some(Pending::after(now, Owed::ToState(CLUSTER_DELETED)));
        record.deleted_at = Some(now);
        store.clusters.insert(record.cluster_id.clone(), record);
        store
    }

    #[test]
    fn a_deleted_cluster_is_still_held_however_far_the_clock_has_moved_on() {
        // Each case is how long after the delete the store is read at: the span the
        // terminal transition itself is owed in, and spans far past any window.
        let cases: &[(&str, Duration)] = &[
            ("the instant the terminal state comes due", TRANSITION_DELAY),
            ("a second after the delete", Duration::from_secs(1)),
            ("a minute after the delete", Duration::from_secs(60)),
            ("an hour after the delete", Duration::from_secs(60 * 60)),
            ("a day after the delete", Duration::from_secs(24 * 60 * 60)),
            (
                "a year after the delete",
                Duration::from_secs(365 * 24 * 60 * 60),
            ),
        ];

        for (case, elapsed) in cases {
            let accepted = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
            let mut store = store_with_a_deleting_cluster(accepted);
            store.settle(accepted + *elapsed);

            let held: Vec<(&str, &str)> = store
                .clusters
                .values()
                .map(|cluster| (cluster.cluster_id.as_str(), cluster.state.as_str()))
                .collect();
            let only = cluster_id(0);
            assert_eq!(
                held,
                vec![(only.as_str(), CLUSTER_DELETED)],
                "case {case:?}: expected the deleted cluster to stay held in \
                 {CLUSTER_DELETED}, got {held:?}"
            );
            // And it is no longer a cluster another operation can act on, nor one that
            // occupies room under the live ceiling.
            assert_eq!(
                (store.live_cluster_count(), store.clusters.len()),
                (0, 1),
                "case {case:?}: expected the deleted cluster to be held but not live, \
                 got {} live of {} held",
                store.live_cluster_count(),
                store.clusters.len()
            );
        }
    }

    /// Every state `ClusterState` models, spelled as the model lists them
    /// (`smithy_query(query="shape",shape="ClusterState")`), beside whether a cluster the
    /// store holds in that state is still a resource an operation keyed by a resource
    /// identifier resolves.
    const STATE_RESOLUTION: &[(&str, bool)] = &[
        ("CREATE_IN_PROGRESS", true),
        ("UNINITIALIZED", true),
        ("INITIALIZE_IN_PROGRESS", true),
        ("INITIALIZED", true),
        ("ACTIVE", true),
        ("UPDATE_IN_PROGRESS", true),
        ("MODIFY_IN_PROGRESS", true),
        ("ROLLBACK_IN_PROGRESS", true),
        ("PENDING_ROLLBACK", true),
        ("DELETE_IN_PROGRESS", false),
        ("DELETED", false),
        ("DEGRADED", true),
    ];

    #[test]
    fn a_tag_set_does_not_outlive_the_resource_that_carries_it() {
        let accepted = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let only = cluster_id(0);

        for (state, resolves) in STATE_RESOLUTION {
            let mut store = ComAmazonawsCloudhsmv2BaldrapiserviceState::default();
            let mut record = cluster(&only, accepted);
            record.state = (*state).to_string();
            record.tags = vec![Tag {
                key: "Team".to_string(),
                value: "crypto".to_string(),
            }];
            store.clusters.insert(record.cluster_id.clone(), record);

            // The tags a READ of the resource reports, and the tags a WRITE of them
            // reaches, resolve the identifier the same way: one set of resources.
            let read = store.resource_tags(&only).is_some();
            assert_eq!(
                read, *resolves,
                "case {state:?}: expected the identifier to resolve for a tag read: \
                 {resolves}, got {read}"
            );
            let written = store.resource_tags_mut(&only).is_some();
            assert_eq!(
                written, *resolves,
                "case {state:?}: expected the identifier to resolve for a tag write: \
                 {resolves}, got {written}"
            );
            // Whatever the resolution says, the record itself stays in the store: it is
            // the describe that reports records, and the resolution that selects
            // resources, and the two are not the same question.
            assert!(
                store.cluster(&only).is_some(),
                "case {state:?}: expected the record to stay held, got none"
            );
        }

        // An identifier of a resource the store never held resolves to nothing either —
        // a cluster id and, since `ResourceId` admits one, a backup id.
        let store = ComAmazonawsCloudhsmv2BaldrapiserviceState::default();
        for unheld in [cluster_id(1), format!("{BACKUP_ID_PREFIX}aabbccddeff")] {
            assert!(
                store.resource_tags(&unheld).is_none(),
                "case {unheld:?}: expected an identifier of no held resource to resolve \
                 to nothing, got {:?}",
                store.resource_tags(&unheld)
            );
        }
    }

    #[test]
    fn the_store_reclaims_the_clusters_deleted_longest_ago_first() {
        // Each case: how many deleted clusters the store holds beyond its ceiling.
        for excess in [0usize, 1, 3] {
            let case = format!("{excess} deleted clusters past the ceiling");
            let accepted = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
            let mut store = ComAmazonawsCloudhsmv2BaldrapiserviceState::default();
            let total = MAX_DELETED_CLUSTERS + excess;
            // Deleted one second apart, oldest first, so the eviction order is the
            // order they were deleted in.
            for index in 0..total {
                let mut record = cluster(&cluster_id(index), accepted);
                record.state = CLUSTER_DELETED.to_string();
                record.deleted_at = Some(accepted + Duration::from_secs(index as u64));
                store.clusters.insert(record.cluster_id.clone(), record);
            }
            // One live cluster, which no reclamation may touch.
            let live_id = cluster_id(total);
            let live = cluster(&live_id, accepted);
            store.clusters.insert(live.cluster_id.clone(), live);

            store.reclaim_excess_deleted_clusters();

            let mut held: Vec<String> = store.clusters.keys().cloned().collect();
            held.sort_unstable();
            let mut expected: Vec<String> = (excess..total).map(cluster_id).collect();
            expected.push(live_id.clone());
            expected.sort_unstable();
            assert_eq!(
                held, expected,
                "case {case:?}: expected the {excess} clusters deleted longest ago to be \
                 reclaimed and nothing else, got {held:?}"
            );
        }
    }
}

#[cfg(test)]
mod minted_ids {
    //! The FORM of the identifiers this service issues.
    //!
    //! A modelled id pattern is what a request may CARRY; an identifier this service hands
    //! back is one it ISSUED, and CloudHSM issues `cluster-`, `hsm-` and `backup-` ids as a
    //! fixed-length body of lowercase base32 characters, so every minter draws from that
    //! one alphabet and nothing wider.

    use super::*;

    /// The characters a minted cloudhsm id body may carry: the lowercase base32 alphabet
    /// `[a-z2-7]`, written out rather than read off [`ID_ALPHABET`] so a change to that
    /// constant fails here.
    const ISSUED_ALPHABET: &str = "abcdefghijklmnopqrstuvwxyz234567";

    /// Whether `character` is one the issued alphabet holds.
    fn is_issued_character(character: char) -> bool {
        ISSUED_ALPHABET.contains(character)
    }

    /// Whether `value` satisfies the modelled ACCEPTANCE pattern for an id prefixed
    /// `prefix` — `^<prefix>[2-7a-zA-Z]{11,16}$`
    /// (`smithy_query(query="shape",shape="ClusterId,HsmId,BackupId")`). Every issued id is
    /// inside it, which is the relation between the two classes.
    fn is_modelled_id(value: &str, prefix: &str) -> bool {
        let Some(body) = value.strip_prefix(prefix) else {
            return false;
        };
        (11..=16).contains(&body.chars().count())
            && body
                .chars()
                .all(|c| c.is_ascii_alphabetic() || ('2'..='7').contains(&c))
    }

    /// How many ids a case mints of one kind: enough that a minter folding its digest into
    /// a wider alphabet shows up, since each minted body draws 11 characters.
    const MINTS_PER_KIND: usize = 64;

    /// One kind of identifier this service mints: the prefix AWS gives it and the minter
    /// that issues it.
    type Minter = (
        &'static str,
        fn(&mut ComAmazonawsCloudhsmv2BaldrapiserviceState) -> String,
    );

    /// Every cloudhsm identifier this service mints from the issued alphabet.
    const MINTERS: &[Minter] = &[
        (
            "cluster-",
            ComAmazonawsCloudhsmv2BaldrapiserviceState::mint_cluster_id,
        ),
        (
            "hsm-",
            ComAmazonawsCloudhsmv2BaldrapiserviceState::mint_hsm_id,
        ),
    ];

    #[test]
    fn every_minted_id_is_drawn_from_the_lowercase_base32_alphabet() {
        for (prefix, mint) in MINTERS {
            let mut store = ComAmazonawsCloudhsmv2BaldrapiserviceState::default();
            let mut minted: Vec<String> = Vec::with_capacity(MINTS_PER_KIND);

            for index in 0..MINTS_PER_KIND {
                let case = format!("{prefix} id #{index}");
                let id = mint(&mut store);
                let body = id.strip_prefix(prefix).unwrap_or_default();

                assert!(
                    id.starts_with(prefix),
                    "case {case:?}: expected an id prefixed {prefix:?}, got {id:?}"
                );
                assert_eq!(
                    body.chars().count(),
                    ID_BODY_LEN,
                    "case {case:?}: expected a body of {ID_BODY_LEN} characters, got {id:?}"
                );
                let outside: Vec<char> = body.chars().filter(|c| !is_issued_character(*c)).collect();
                assert!(
                    outside.is_empty(),
                    "case {case:?}: expected every body character to come from \
                     {ISSUED_ALPHABET:?}, got {outside:?} in {id:?}"
                );
                // The issued class sits INSIDE the modelled acceptance pattern, so an id
                // this service hands back is still one a client may send back to it.
                assert!(
                    is_modelled_id(&id, prefix),
                    "case {case:?}: expected the issued id to satisfy the modelled \
                     acceptance pattern, got {id:?}"
                );

                minted.push(id);
            }

            // Distinctness is the other half of the rule: narrowing the alphabet may not
            // make two resources share an identifier.
            let mut distinct = minted.clone();
            distinct.sort_unstable();
            distinct.dedup();
            assert_eq!(
                distinct.len(),
                minted.len(),
                "case {prefix:?}: expected {MINTS_PER_KIND} distinct ids, got {minted:?}"
            );
            // Lowercase ids cannot collide in a case-insensitive store either: folded to
            // one case they are still as many.
            let mut folded: Vec<String> = minted.iter().map(|id| id.to_lowercase()).collect();
            folded.sort_unstable();
            folded.dedup();
            assert_eq!(
                folded.len(),
                minted.len(),
                "case {prefix:?}: expected {MINTS_PER_KIND} ids that stay distinct when \
                 case is folded, got {minted:?}"
            );
        }
    }

    #[test]
    fn a_minted_eni_id_is_lowercase_hex() {
        // The ENI a cluster's HSM reports is Amazon EC2's id class,
        // `^eni-[0-9a-fA-F]{8,17}$`, and EC2 issues it in lowercase hex — a different
        // alphabet from the cloudhsm ids above, pinned here so the two do not drift into
        // each other.
        let mut store = ComAmazonawsCloudhsmv2BaldrapiserviceState::default();
        for index in 0..MINTS_PER_KIND {
            let case = format!("eni id #{index}");
            let id = store.mint_eni_id();
            let body = id.strip_prefix("eni-").unwrap_or_default();
            assert_eq!(
                body.chars().count(),
                17,
                "case {case:?}: expected a 17-character body, got {id:?}"
            );
            assert!(
                body.chars()
                    .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)),
                "case {case:?}: expected a lowercase hex body, got {id:?}"
            );
        }
    }
}
