// SPDX-License-Identifier: CC0-1.0

//! The network-migration MAPPER SEGMENT concern of this service's state: the segments the
//! mapping stage translates a definition's sources into, which
//! `ListNetworkMigrationMapperSegments` reports.
//!
//! A mapper segment is ONE logical grouping of the network resources that migrate together
//! ("A segment groups the network constructs (such as VPCs, subnets, and security groups)
//! that are migrated together", the model's `segmentType` doc): the mapping run translates
//! one segment per network construct it maps, which is exactly the work the run's
//! translating step reports the segment counts of
//! ([`NetworkMigrationMappingJob::progress`]). What kind of grouping it is follows from the
//! source environment it was translated from — a network appliance, or an inventory of
//! workloads.
//!
//! A segment is translated FROM a network construct of the source network, and it is that
//! construct it is reported by: its `name` is the construct's name joined to the network
//! block the construct covers, and its `description` says which construct it was generated
//! using. The constructs are read out of the source network EXPORT the definition points the
//! run at (`super::network_migration_source_export`), and a source whose export described
//! none is translated as the one grouping the definition's own stored plan describes for it
//! — so a client can correlate the segment back to the network it came from rather than to a
//! number.
//!
//! The artifact a run writes for a segment goes to the S3 location the definition names for
//! the migration's output ([`mapper_segment_artifact_location`]), under the key the mapping
//! STAGE of that run holds it at ([`mapper_segment_artifact_key`]), which is the location the
//! segment reports it at. The checksum reported beside that location is the WHOLE digest of
//! the bytes stored there ([`mapper_segment_artifact_hash`]), which is 44 characters of the
//! base64 alphabet and therefore wider than the model's `Hash` (@length 32) states: the
//! recorded service reports the whole digest — the same value the object store itself reports
//! for those bytes — and a slice of a digest verifies nothing, so the width the model states
//! is understated rather than the value being wrong. Leave it whole.
//!
//! The segments are recorded WITH the run that translates them (on
//! [`NetworkMigrationMappingJob`]), so their ids and composition are stored once and every
//! read answers the same records. What follows the clock is only whether the run has
//! translated them yet: a run still in flight has translated nothing, and from the instant
//! its completion is owed its segments are what it translated — read from the run's stored
//! instants exactly as its status is, so no read has to move anything on. What a CALLER
//! changes on a translated segment is stored there too
//! ([`ComAmazonawsMgnApplicationmigrationserviceState::update_network_migration_mapper_segment`]),
//! so the scope tags an update sets are the ones every later read of that segment reports.

use std::collections::HashSet;
use std::time::SystemTime;

use super::*;
use crate::ops::types::UpdateNetworkMigrationMapperSegmentOutput as NetworkMigrationMapperSegmentShape;
use crate::ops::types::{Checksum, S3Configuration};

/// One stored mapper segment: one grouping of the network resources a mapping run
/// translated out of the definition's sources.
///
/// The run it belongs to carries which execution, definition and account it is of and the
/// instant it was translated at, so the record holds what is the SEGMENT's own: its id, what
/// kind of grouping it is, the name and description the construct it was translated from
/// give it, the name the generated code gives it, the artifact the run wrote for it, the
/// account it is to be deployed into and the scope tags a caller set on it.
#[derive(Debug, Clone)]
pub struct NetworkMigrationMapperSegmentRecord {
    /// The segment's own id, in the model's `SegmentID` form.
    pub segment_id: String,
    /// One of the model's `NetworkMigrationMapperSegmentType` values
    /// ([`MAPPER_SEGMENT_TYPE_WORKLOAD`], [`MAPPER_SEGMENT_TYPE_APPLIANCE`]).
    pub segment_type: String,
    /// The segment's name, in the model's `SegmentName` form: the construct it was
    /// translated from, joined to the block that construct covers
    /// ([`mapper_segment_name`]).
    pub name: String,
    /// What this segment was generated using, in the model's `SegmentDescription` form
    /// ([`mapper_segment_description`]).
    pub description: String,
    /// The name the infrastructure code gives this grouping, in the model's `LogicalID`
    /// form: the identifier the run that translated it MINTED for it
    /// ([`mint_mapper_segment_logical_id`]).
    pub logical_id: String,
    /// The artifact the run WROTE for this segment, or `None` while nothing holds one: a
    /// location no object store took an object into, or a hash of bytes nothing holds,
    /// would be a claim about another component's state ([`MapperSegmentArtifact`]).
    pub artifact: Option<MapperSegmentArtifact>,
    /// The account this segment is to be DEPLOYED into when the run was asked to target
    /// one other than the account it ran in, and `None` when it was not: a segment of a
    /// plan with no cross-account target names no target account at all, rather than
    /// looking cross-account-targeted at the account that holds it.
    pub target_account: Option<String>,
    /// The scope tags a caller SET on this segment (`UpdateNetworkMigrationMapperSegment`),
    /// and empty while none were set: a setting of the segment, so every read of the
    /// segment reports what was last written here.
    pub scope_tags: BTreeMap<String, String>,
    /// The instant something last CHANGED this segment, and `None` while nothing has: a
    /// segment nobody has updated was last changed when the run translated it, which is the
    /// instant it was created at.
    pub updated_at: Option<SystemTime>,
}

/// The segment artifact a mapping run wrote: WHERE the object store took it, and the hash
/// of the bytes that were stored there.
///
/// Recorded only once the store ANSWERED that it took the object, so a client that follows
/// the documented flow — fetch the artifact from `outputS3Configuration`, verify it against
/// `checksum` — finds an object at that location and bytes that hash to that value.
#[derive(Debug, Clone)]
pub struct MapperSegmentArtifact {
    /// The bucket the artifact was stored in: the one the definition names for the
    /// migration's output ([`mapper_segment_artifact_location`]).
    pub s3_bucket: String,
    /// The account that bucket belongs to.
    pub s3_bucket_owner: String,
    /// The key the artifact was stored under ([`mapper_segment_artifact_key`]).
    pub s3_key: String,
    /// The hash of the stored bytes, in the model's `Hash` form
    /// ([`mapper_segment_artifact_hash`]).
    pub hash: String,
}

/// One segment a mapping run HAS translated, together with the run that translated it: the
/// run carries the execution, the definition, the account and the instant the segment was
/// translated at, which the segment's own record does not repeat.
#[derive(Debug, Clone, Copy)]
pub struct TranslatedMapperSegment<'a> {
    pub job: &'a NetworkMigrationMappingJob,
    pub segment: &'a NetworkMigrationMapperSegmentRecord,
}

impl TranslatedMapperSegment<'_> {
    /// The segment's id: what a `segmentIDs` filter selects on and what a page's cursor
    /// resumes after.
    pub fn segment_id(&self) -> &str {
        &self.segment.segment_id
    }

    /// This segment as the model's `NetworkMigrationMapperSegment` structure — the shape
    /// `ListNetworkMigrationMapperSegments` lists.
    ///
    /// `createdAt` is the instant the run that translated it completed, which is also the
    /// instant from which it is reported at all, and `updatedAt` is the instant something
    /// last changed the segment — that same instant while nothing has changed it since.
    ///
    /// `checksum` and `outputS3Configuration` are the artifact the run wrote
    /// ([`MapperSegmentArtifact`]) and are absent together while nothing holds one, because
    /// a hash without a location to verify, or a location without the hash of what is
    /// there, is half an answer.
    ///
    /// `scopeTags` is the map a caller set on the segment, and absent while none was set;
    /// `referencedSegments` is absent because nothing links one grouping to another, and an
    /// empty claim is worse than no claim.
    pub fn to_shape(&self) -> NetworkMigrationMapperSegmentShape {
        let translated_at = self.job.completes_at;
        let artifact = self.segment.artifact.as_ref();
        NetworkMigrationMapperSegmentShape {
            job_id: Some(self.job.job_id.clone()),
            network_migration_execution_id: Some(self.job.network_migration_execution_id.clone()),
            network_migration_definition_id: Some(self.job.network_migration_definition_id.clone()),
            segment_id: Some(self.segment.segment_id.clone()),
            segment_type: Some(self.segment.segment_type.clone()),
            name: Some(self.segment.name.clone()),
            description: Some(self.segment.description.clone()),
            logical_id: Some(self.segment.logical_id.clone()),
            checksum: artifact.map(|artifact| Checksum {
                encryption_algorithm: Some(MAPPER_SEGMENT_CHECKSUM_ALGORITHM.to_string()),
                hash: Some(artifact.hash.clone()),
            }),
            output_s3_configuration: artifact.map(|artifact| S3Configuration {
                s3_bucket: Some(artifact.s3_bucket.clone()),
                s3_bucket_owner: Some(artifact.s3_bucket_owner.clone()),
                s3_key: Some(artifact.s3_key.clone()),
            }),
            created_at: Some(to_date_time(translated_at)),
            updated_at: Some(to_date_time(
                self.segment.updated_at.unwrap_or(translated_at),
            )),
            scope_tags: map_shape(&self.segment.scope_tags),
            target_account: self.segment.target_account.clone(),
            referenced_segments: None,
        }
    }
}

/// The `NetworkMigrationMapperSegmentType` of a grouping that carries workloads.
pub const MAPPER_SEGMENT_TYPE_WORKLOAD: &str = mapper_segment_type("WORKLOAD");

/// The `NetworkMigrationMapperSegmentType` of a network appliance grouping.
pub const MAPPER_SEGMENT_TYPE_APPLIANCE: &str = mapper_segment_type("APPLIANCE");

/// The `EncryptionAlgorithm` a segment's artifact is hashed under: the model declares
/// exactly one (`smithy_query(query="shape",shape="EncryptionAlgorithm")` → `SHA256`), so
/// the digest taken of the stored bytes is that one and every checksum names it.
pub const MAPPER_SEGMENT_CHECKSUM_ALGORITHM: &str = encryption_algorithm("SHA256");

/// The `NetworkMigrationMapperSegmentType` value the model spells `wanted`, resolved at
/// compile time exactly as a job status is: a name the model does not declare is a compile
/// error, not a wire value no client would recognise.
const fn mapper_segment_type(wanted: &str) -> &str {
    declared(
        crate::ops::types::NETWORK_MIGRATION_MAPPER_SEGMENT_TYPE_VALUES,
        wanted,
    )
}

/// The `EncryptionAlgorithm` value the model spells `wanted`, likewise.
const fn encryption_algorithm(wanted: &str) -> &str {
    declared(crate::ops::types::ENCRYPTION_ALGORITHM_VALUES, wanted)
}

/// The `SourceEnvironment` value the model spells `wanted`, likewise.
const fn source_environment(wanted: &str) -> &str {
    declared(crate::ops::types::SOURCE_ENVIRONMENT_VALUES, wanted)
}

/// The entry of `declared` that spells `wanted`, resolved at compile time: the one place the
/// catalogues above check a name against the model's own generated value list.
const fn declared(declared: &[&'static str], wanted: &str) -> &'static str {
    let mut index = 0;
    while index < declared.len() {
        if same_ascii(declared[index], wanted) {
            return declared[index];
        }
        index += 1;
    }
    panic!("the model declares no such value")
}

/// The `SourceEnvironment` values that describe a network APPLIANCE — a firewall or a
/// traffic manager — rather than an inventory of workloads, so the grouping translated out
/// of such a source is an appliance.
///
/// Source of the value list: the model's `sourceEnvironment` member of `SourceConfiguration`
/// (`smithy_query(query="shape",shape="SourceEnvironment")`), every name below checked
/// against it at compile time. The split is the one the model itself draws for the segments
/// this stage produces, whose `NetworkMigrationMapperSegmentType` is `APPLIANCE` or
/// `WORKLOAD` and nothing else.
const APPLIANCE_SOURCE_ENVIRONMENTS: [&str; 3] = [
    source_environment("FORTIGATE_FIREWALL"),
    source_environment("PALO_ALTO_FIREWALL"),
    source_environment("F5_BIGIP"),
];

/// Whether a source configuration naming `environment` describes a network appliance
/// ([`APPLIANCE_SOURCE_ENVIRONMENTS`]) rather than an inventory of workloads.
///
/// The one split of the source environments the pipeline draws: the mapping stage's segment
/// type and the kind of component the code-generation stage then generates for it are both
/// this answer.
pub fn source_environment_is_appliance(environment: &str) -> bool {
    APPLIANCE_SOURCE_ENVIRONMENTS.contains(&environment)
}

/// What kind of grouping the mapping run translates a source configuration naming
/// `environment` into: an appliance for a source that IS one, a workload grouping for every
/// other.
pub fn mapper_segment_type_of(environment: &str) -> &'static str {
    if source_environment_is_appliance(environment) {
        MAPPER_SEGMENT_TYPE_APPLIANCE
    } else {
        MAPPER_SEGMENT_TYPE_WORKLOAD
    }
}

/// The stem of the name of a grouping the definition itself describes, followed by that
/// source configuration's 1-based place among the definition's — the construct name a source
/// whose export described none is read as.
const WORKLOAD_SEGMENT_STEM: &str = "Workload";
const APPLIANCE_SEGMENT_STEM: &str = "Appliance";

/// The longest a logical name is, from the model's `LogicalID` (@length 1..255).
const LOGICAL_ID_LIMIT: usize = 255;

/// The one separator the model's `LogicalID` admits beside letters and digits.
const LOGICAL_ID_SEPARATOR: char = '-';

/// The stem every minted logical name opens with, and how many characters of minted body
/// follows it: a name of the model's `LogicalID` (@length 1..255, @pattern
/// `^[a-zA-Z][a-zA-Z0-9-]*$`) form by construction — it opens on a letter and carries
/// nothing but letters, digits and the one separator that form admits.
const MAPPER_SEGMENT_LOGICAL_ID_STEM: &str = "segment";
const MAPPER_SEGMENT_LOGICAL_ID_BODY: usize = 17;

/// The logical name the infrastructure code gives a translated segment: an identifier this
/// service MINTS for the segment, in the model's `LogicalID` form (@length 1..255, @pattern
/// `^[a-zA-Z][a-zA-Z0-9-]*$`, "The logical identifier for the segment in the infrastructure
/// code").
///
/// Minted rather than folded out of the name of the construct the segment was translated
/// from: the service assigns this identifier, nothing a caller supplies determines it, and
/// two runs over identically named constructs therefore carry identifiers of their own. The
/// name of the construct is what a segment's `name` and `description` report
/// ([`mapper_segment_name`], [`mapper_segment_description`]); the logical name is the
/// service's own handle on the grouping, and the artifact key composed from it
/// ([`mapper_segment_artifact_key`]) is composed of minted values alone.
pub fn mint_mapper_segment_logical_id() -> String {
    let body = mint_id("", MAPPER_SEGMENT_LOGICAL_ID_BODY);
    let minted = format!("{MAPPER_SEGMENT_LOGICAL_ID_STEM}{LOGICAL_ID_SEPARATOR}{body}");
    // Bounded by the model's `LogicalID` (@length 1..255), as every name of that form is.
    minted.chars().take(LOGICAL_ID_LIMIT).collect()
}

/// The fixed text a segment's description opens with, followed by the construct the segment
/// was generated from: what the service says a segment was generated using.
const GENERATED_USING: &str = "Generated using: ";

/// The longest a segment name may be, from the model's `SegmentName` (@length 1..256), and
/// the longest a description may be, from `SegmentDescription` (@length 0..600).
const SEGMENT_NAME_LIMIT: usize = 256;
const SEGMENT_DESCRIPTION_LIMIT: usize = 600;

/// The longest construct name either of those limits admits: the name joins the construct to
/// a `Cidr`, which the model bounds at 18 characters (@length 9..18), with one separator
/// between them.
const CONSTRUCT_NAME_LIMIT: usize = SEGMENT_NAME_LIMIT - CIDR_LIMIT - 1;

/// The longest a `Cidr` is, from the model's `Cidr` (@length 9..18).
const CIDR_LIMIT: usize = 18;

/// One network construct of the source network a mapping run translates a segment from: how
/// the definition names it, and the block it covers.
///
/// The emulator reads both off the definition's own stored plan: the construct a segment is
/// translated from is the source the definition exported it from, and the block it covers is
/// the source-network block the definition maps for that source
/// (`CidrMapping$originalCidr`, "The original CIDR range in the source network") or, for a
/// plan that maps none for it, the source network's own inbound block.
#[derive(Debug, Clone)]
pub struct MappedNetworkConstruct {
    /// The construct's name, as the definition names the source it was exported from.
    pub name: String,
    /// The block it covers, or `None` for a plan that names no block for it.
    pub cidr: Option<String>,
}

/// The name a segment translated from `construct` carries: the construct's name joined to
/// the block it covers, and the construct's name alone for a construct the definition names
/// no block for.
///
/// Bounded by the model's `SegmentName` (@length 1..256): a construct name longer than the
/// join admits is cut to what fits, at a character boundary, and never left ending in the
/// space the pattern (`^[^\s\x00]( *[^\s\x00])*$`) forbids there.
pub fn mapper_segment_name(construct: &MappedNetworkConstruct) -> String {
    let name = bounded(&construct.name, CONSTRUCT_NAME_LIMIT);
    match construct.cidr.as_deref() {
        Some(cidr) if !cidr.is_empty() => bounded(&format!("{name}-{cidr}"), SEGMENT_NAME_LIMIT),
        _ => name,
    }
}

/// What a segment translated from `construct` was generated using: the fixed text
/// [`GENERATED_USING`] followed by the construct's name, bounded by the model's
/// `SegmentDescription` (@length 0..600).
pub fn mapper_segment_description(construct: &MappedNetworkConstruct) -> String {
    bounded(
        &format!("{GENERATED_USING}{}", construct.name),
        SEGMENT_DESCRIPTION_LIMIT,
    )
}

/// `text` cut to at most `limit` characters, at a character boundary, with the whitespace
/// the modelled patterns do not admit at either end taken off.
fn bounded(text: &str, limit: usize) -> String {
    let cut: String = text.chars().take(limit).collect();
    cut.trim().to_string()
}

/// How the definition NAMES the source network a segment is translated from: the source
/// export object's own name — the last path segment of its key, without the extension it
/// carries — with the whitespace the modelled `SegmentName` pattern does not admit folded to
/// the space it does, and `None` for a key that leaves no name at all.
///
/// The key is what the definition records about that source network
/// (`SourceConfiguration$sourceS3Configuration`), so the construct a segment reports is the
/// one the definition points the mapping at rather than a number.
fn source_construct_name(s3_key: &str) -> Option<String> {
    let last = s3_key.rsplit('/').next().unwrap_or(s3_key);
    let stem = match last.rsplit_once('.') {
        Some((stem, _extension)) if !stem.is_empty() => stem,
        _ => last,
    };
    let folded: String = stem
        .chars()
        .map(|character| {
            if character.is_whitespace() {
                ' '
            } else {
                character
            }
        })
        // Whatever is left that the pattern (`^[^\s\x00]( *[^\s\x00])*$`) does not admit at
        // all — a NUL, a control character — is no part of a name.
        .filter(|character| !character.is_control())
        .collect();
    let name = folded.trim().to_string();
    (!name.is_empty()).then_some(name)
}

/// The key a mapping run stores the artifact of one segment under, within the bucket the
/// definition names for the migration's output: the definition, the execution, the STAGE
/// that wrote it ([`MAPPER_STAGE_KEY_COMPONENT`]) and the job the segment was translated by,
/// and then the segment's own logical name, so no two stages, no two runs and no two
/// segments write over one another's artifact, and nothing else the caller holds in that
/// bucket is written over either.
///
/// The object is named after the segment's `logicalID` rather than its id, so a client that
/// reads a segment out of the listing composes the location of its artifact from the names
/// the listing reports; the logical names one run translates are distinct
/// ([`mint_mapper_segment_logical_id`]), so one run's segments never share a key.
///
/// Every component is a value this service MINTED — the definition, the execution and the
/// job by their ids, the segment by its logical name — so nothing a caller supplied composes
/// the key. In the model's `S3KeyName` form (`^[^\x00]{1,1024}$`): the ids are minted and the
/// logical name is in the modelled `LogicalID` form, which carries no separator of its own.
pub fn mapper_segment_artifact_key(
    definition_id: &str,
    execution_id: &str,
    job_id: &str,
    logical_id: &str,
) -> String {
    format!(
        "{definition_id}/{execution_id}/{MAPPER_STAGE_KEY_COMPONENT}/{job_id}/{logical_id}.json"
    )
}

/// The path component naming the pipeline STAGE a mapper-segment artifact is the product of:
/// the artifacts of one execution are grouped per stage under the execution's own prefix, so
/// the mapping stage's product is told apart from the product of the stages that follow it.
const MAPPER_STAGE_KEY_COMPONENT: &str = "mapper";

/// WHERE a mapping run stores the artifacts of the segments it translates: the S3 location
/// the definition the run is of names for the migration's output
/// (`NetworkMigrationDefinition$targetS3Configuration`, "S3 configuration for storing target
/// network artifacts"), which is the bucket and the owning account a segment's
/// `outputS3Configuration` then reports.
///
/// Read off the definition's own stored plan rather than composed out of the account and the
/// Region: the segment artifacts are the migration's output, so they are written where the
/// caller configured that output to go, and a client that fetches a segment's artifact from
/// the location the listing reports reads it out of the bucket it configured.
pub fn mapper_segment_artifact_location(
    configuration: &NetworkMigrationDefinitionConfiguration,
) -> TargetS3Configuration {
    configuration.target_s3_configuration.clone()
}

/// The media type the artifact of a segment is stored under: it is a JSON document.
pub const MAPPER_SEGMENT_ARTIFACT_MEDIA_TYPE: &str = "application/json";

/// The artifact document a mapping run writes for `segment`: what the run translated, as the
/// JSON document the artifact IS — the segment's own identity, the grouping it is, the names
/// it carries and the run it was translated by.
///
/// Every value is read off the stored record, so the bytes the store takes are the segment
/// the listing reports and the hash of them is a hash of that.
pub fn mapper_segment_artifact_document(
    definition_id: &str,
    execution_id: &str,
    job_id: &str,
    segment: &NetworkMigrationMapperSegmentRecord,
) -> String {
    ::serde_json::json!({
        "networkMigrationDefinitionID": definition_id,
        "networkMigrationExecutionID": execution_id,
        "jobID": job_id,
        "segmentID": segment.segment_id,
        "segmentType": segment.segment_type,
        "name": segment.name,
        "description": segment.description,
        "logicalID": segment.logical_id,
    })
    .to_string()
}

/// The `Hash` of the artifact bytes `stored`: their SHA-256 digest
/// ([`MAPPER_SEGMENT_CHECKSUM_ALGORITHM`]), base64-encoded whole — the same value the object
/// store itself reports for those bytes, so a client that fetches the artifact and takes the
/// digest of what it fetched compares two identical strings.
///
/// The whole digest, not a slice of it: the model's `Hash` (@length 32, @pattern
/// `^[A-Za-z0-9+/=]{32}$`) understates the width a SHA-256 digest needs in that alphabet (44
/// characters), and a hash a client cannot compare against the bytes it holds verifies
/// nothing.
pub fn mapper_segment_artifact_hash(stored: &[u8]) -> String {
    use ::sha2::Digest as _;
    let digest = ::sha2::Sha256::digest(stored);
    ::aws_smithy_types::base64::encode(digest.as_slice())
}

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// WHERE every artifact the mapping runs of the definition `definition_id` names within
    /// `account_id` wrote is held: one `(bucket, key)` per segment that carries one, in the
    /// order the runs translated them.
    ///
    /// Read where the definition is REMOVED, so the objects those runs wrote under their own
    /// prefix go with the definition they are the product of: a segment's reported location
    /// then resolves to an object exactly while the definition it belongs to is held.
    pub fn network_migration_mapper_segment_artifacts_of(
        &self,
        account_id: &str,
        definition_id: &str,
    ) -> Vec<(String, String)> {
        self.network_migration_mapping_job_order
            .iter()
            .filter_map(|id| self.network_migration_mapping_jobs.get(id))
            .filter(|job| {
                job.account_id == account_id
                    && job.network_migration_definition_id == definition_id
            })
            .flat_map(|job| job.segments.iter())
            .filter_map(|segment| segment.artifact.as_ref())
            .map(|artifact| (artifact.s3_bucket.clone(), artifact.s3_key.clone()))
            .collect()
    }

    /// Every segment the mapping runs of the execution `execution_id` names under
    /// `definition_id` within `account_id` HAVE translated by `now`, in the order the runs
    /// translated them.
    ///
    /// A run still in flight at `now` has translated nothing, so its segments are not part
    /// of this selection: the groupings it is translating do not exist yet. A run of another
    /// account, of another definition or of another execution is not either.
    pub fn network_migration_mapper_segments_of(
        &self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
        now: SystemTime,
    ) -> Vec<TranslatedMapperSegment<'_>> {
        self.network_migration_mapping_jobs_of(account_id, definition_id, execution_id)
            .into_iter()
            .filter(|job| !job.is_running(now))
            .flat_map(|job| {
                job.segments
                    .iter()
                    .map(move |segment| TranslatedMapperSegment { job, segment })
            })
            .collect()
    }

    /// Set what a caller asked `UpdateNetworkMigrationMapperSegment` to leave on the segment
    /// `segment_id` of the execution `execution_id` names under `definition_id` within
    /// `account_id`, as of `now`: the segment as it stands afterwards, and whether this
    /// changed anything — and `None` when no run of that execution has translated such a
    /// segment, which is a segment the account holds no record of.
    ///
    /// `scope_tags` is the map the request CARRIED and `None` when it carried none: a member
    /// a request omits leaves the stored value as it was, exactly as an update of the
    /// definition does, and a map it carries replaces the stored one whole — the model's
    /// `scopeTags` is one map rather than a set of pairs to merge, so a caller clears the
    /// scope tags by sending an empty one.
    ///
    /// `updatedAt` moves only for a call that CHANGED the segment: the operation is
    /// `@idempotent`, so a call leaving every member as it already was has the same effect as
    /// never having been made.
    pub fn update_network_migration_mapper_segment(
        &mut self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
        segment_id: &str,
        scope_tags: Option<BTreeMap<String, String>>,
        now: SystemTime,
    ) -> Option<(NetworkMigrationMapperSegmentShape, bool)> {
        // Which run translated it, read through the one selection every read of this
        // execution's segments is taken through, so a segment no run has translated yet is no
        // segment to update either.
        let job_id = self
            .network_migration_mapper_segments_of(account_id, definition_id, execution_id, now)
            .into_iter()
            .find(|translated| translated.segment_id() == segment_id)
            .map(|translated| translated.job.job_id.clone())?;
        let job = self.network_migration_mapping_jobs.get_mut(&job_id)?;
        let place = job
            .segments
            .iter()
            .position(|segment| segment.segment_id == segment_id)?;
        let mut changed = false;
        if let Some(wanted) = scope_tags {
            let segment = job.segments.get_mut(place)?;
            if segment.scope_tags != wanted {
                segment.scope_tags = wanted;
                segment.updated_at = Some(now);
                changed = true;
            }
        }
        let job: &NetworkMigrationMappingJob = job;
        let translated = TranslatedMapperSegment {
            job,
            segment: job.segments.get(place)?,
        };
        Some((translated.to_shape(), changed))
    }

    /// The segments a mapping run translates for the definition `configuration` is the plan
    /// of: one grouping per network construct it maps, of the kind the source environment
    /// that construct came from gives it, each named after that construct
    /// ([`MappedNetworkConstruct`]).
    ///
    /// `exported` is what the run READ out of each source configuration's own export object,
    /// in the order the definition names those configurations
    /// (`super::network_migration_source_export`): the source network is what the stage maps,
    /// so the constructs a run translates are the ones those exports describe. A source
    /// configuration whose export described none — an object no store served, a document
    /// that is no such export — is translated as the ONE grouping the definition itself
    /// describes for it, named after the export object the definition points at.
    ///
    /// Called where the run is RECORDED, so the ids and the composition are stored with it:
    /// every later read of the run's segments answers the same records, and nothing is
    /// computed per read. The artifact each one carries is set by the run that WRITES it, so
    /// a segment here holds none yet.
    pub fn translated_mapper_segments(
        &self,
        configuration: &NetworkMigrationDefinitionConfiguration,
        exported: &[Vec<MappedNetworkConstruct>],
    ) -> Vec<NetworkMigrationMapperSegmentRecord> {
        // Every segment id and every logical name the store already holds, read ONCE: a
        // fresh one is checked against these sets rather than against a walk of every stored
        // run per candidate, so minting the groupings of one run costs one pass over the
        // store however many it mints.
        let mut minted: HashSet<String> = HashSet::new();
        let mut named: HashSet<String> = HashSet::new();
        for segment in self
            .network_migration_mapping_jobs
            .values()
            .flat_map(|job| job.segments.iter())
        {
            minted.insert(segment.segment_id.clone());
            named.insert(segment.logical_id.clone());
        }
        let mut records: Vec<NetworkMigrationMapperSegmentRecord> = Vec::new();
        for (index, source) in configuration.source_configurations.iter().enumerate() {
            let segment_type = mapper_segment_type_of(&source.source_environment);
            let stem = if segment_type == MAPPER_SEGMENT_TYPE_APPLIANCE {
                APPLIANCE_SEGMENT_STEM
            } else {
                WORKLOAD_SEGMENT_STEM
            };
            let read = exported.get(index).cloned().unwrap_or_default();
            let constructs = if read.is_empty() {
                vec![mapped_network_construct(
                    configuration,
                    index,
                    stem,
                    index.saturating_add(1),
                )]
            } else {
                read
            };
            for construct in constructs {
                records.push(NetworkMigrationMapperSegmentRecord {
                    segment_id: self.fresh_mapper_segment_id(&mut minted),
                    segment_type: segment_type.to_string(),
                    name: mapper_segment_name(&construct),
                    description: mapper_segment_description(&construct),
                    logical_id: self.fresh_mapper_segment_logical_id(&mut named),
                    // Set by the run that writes the artifact, and only for an artifact an
                    // object store took.
                    artifact: None,
                    // Nothing in a mapping request names an account to deploy a segment
                    // into, so no segment this run translates is cross-account-targeted.
                    target_account: None,
                    // Nothing in a mapping request scopes a segment either: the scope tags a
                    // segment carries are the ones a caller SET on it.
                    scope_tags: BTreeMap::new(),
                    // Nothing has changed the segment since it was translated.
                    updated_at: None,
                });
            }
        }
        records
    }

    /// A fresh uuid-shaped id for a segment that neither the store nor this run's own
    /// records already hold: the form the model's `SegmentID` pattern requires. `held` is
    /// every id already taken, which this minting adds to.
    fn fresh_mapper_segment_id(&self, held: &mut HashSet<String>) -> String {
        loop {
            let candidate = mint_uuid_shaped_id();
            if held.contains(&candidate) {
                continue;
            }
            held.insert(candidate.clone());
            return candidate;
        }
    }

    /// A fresh logical name for a segment that neither the store nor this run's own records
    /// already hold ([`mint_mapper_segment_logical_id`]), so no two segments of one run — and
    /// no two segments at all — share a logical name, which is what keeps the artifacts the
    /// runs write distinct too. `held` is every logical name already taken, which this
    /// minting adds to.
    fn fresh_mapper_segment_logical_id(&self, held: &mut HashSet<String>) -> String {
        loop {
            let candidate = mint_mapper_segment_logical_id();
            if held.contains(&candidate) {
                continue;
            }
            held.insert(candidate.clone());
            return candidate;
        }
    }
}

/// The network construct the segment at `index` of `configuration`'s source configurations
/// is translated from: the source network that configuration exports, as the definition
/// names it, and the block the definition maps for it.
///
/// A source the definition names no name for at all — a key that is all separators and
/// extension — leaves the grouping's own stem and place as the construct's name, which is
/// what the code generated for it is called too, so a segment always carries a name in the
/// modelled `SegmentName` form.
fn mapped_network_construct(
    configuration: &NetworkMigrationDefinitionConfiguration,
    index: usize,
    stem: &str,
    place: usize,
) -> MappedNetworkConstruct {
    let name = configuration
        .source_configurations
        .get(index)
        .and_then(|source| source_construct_name(&source.source_s3_configuration.s3_key))
        .unwrap_or_else(|| format!("{stem} {place}"));
    let cidr = configuration
        .cidr_mappings
        .get(index)
        .map(|mapping| mapping.original_cidr.clone())
        .or_else(|| configuration.target_network.inbound_cidr.clone());
    MappedNetworkConstruct { name, cidr }
}

/// The modelled refusal for a `segmentID` no run of the named execution has translated: the
/// kind spelled as the API spells it, which for this kind is the modelled structure's own
/// name, and the id the request asked for.
pub fn network_migration_mapper_segment_not_found(segment_id: &str) -> ResourceNotFoundException {
    resource_not_found(MAPPER_SEGMENT_RESOURCE_TYPE, segment_id)
}

/// The `resourceType` such a refusal names: the modelled shape
/// `com.amazonaws.mgn#NetworkMigrationMapperSegment`, the model binding no segment resource
/// of its own, so the structure's name is how the API names the kind.
const MAPPER_SEGMENT_RESOURCE_TYPE: &str = "NetworkMigrationMapperSegment";

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a segment's name is the construct it was translated from joined to the block
    /// that construct covers, and its description is the fixed text followed by that
    /// construct's name — whatever the construct is called and whether or not the plan names
    /// a block for it.
    #[test]
    fn a_segments_name_and_description_are_of_the_construct_it_was_translated_from() {
        // The rows span what the rule generalises over: a construct with a block, one
        // without, a name the model's own bounds cut, and a name carrying the spaces the
        // `SegmentName` pattern admits.
        for (case, construct, expected_name, expected_description) in [
            (
                "a construct with the block it covers",
                MappedNetworkConstruct {
                    name: "edge-switch".to_string(),
                    cidr: Some("10.52.0.0/18".to_string()),
                },
                "edge-switch-10.52.0.0/18".to_string(),
                "Generated using: edge-switch".to_string(),
            ),
            (
                "a construct the plan names no block for",
                MappedNetworkConstruct {
                    name: "edge-switch".to_string(),
                    cidr: None,
                },
                "edge-switch".to_string(),
                "Generated using: edge-switch".to_string(),
            ),
            (
                "a construct named with the spaces the pattern admits",
                MappedNetworkConstruct {
                    name: "edge switch".to_string(),
                    cidr: Some("192.168.0.0/16".to_string()),
                },
                "edge switch-192.168.0.0/16".to_string(),
                "Generated using: edge switch".to_string(),
            ),
            (
                "a construct named longer than the join admits",
                MappedNetworkConstruct {
                    name: "n".repeat(400),
                    cidr: Some("10.0.0.0/16".to_string()),
                },
                format!("{}-10.0.0.0/16", "n".repeat(CONSTRUCT_NAME_LIMIT)),
                format!("Generated using: {}", "n".repeat(400)),
            ),
        ] {
            let name = mapper_segment_name(&construct);
            assert_eq!(
                name, expected_name,
                "case {case:?}: expected the name {expected_name:?}, got {name:?}"
            );
            assert!(
                (1..=SEGMENT_NAME_LIMIT).contains(&name.chars().count()),
                "case {case:?}: expected a name within the modelled 1..256, got {name:?}"
            );
            let description = mapper_segment_description(&construct);
            assert_eq!(
                description, expected_description,
                "case {case:?}: expected the description {expected_description:?}, got \
                 {description:?}"
            );
            assert!(
                description.chars().count() <= SEGMENT_DESCRIPTION_LIMIT,
                "case {case:?}: expected a description within the modelled 0..600, got \
                 {description:?}"
            );
        }
    }

    /// RULE: the construct a segment is translated from is the source export object the
    /// definition names for it — its own name, without the path it sits under and the
    /// extension it carries.
    #[test]
    fn a_constructs_name_is_the_source_export_the_definition_names() {
        // The rows span what the reading generalises over: a key under a prefix, a bare
        // key, a key with no extension, one with several dots, one whose name is all
        // extension, a key that leaves no name at all, and whitespace the modelled pattern
        // does not admit.
        for (case, key, expected) in [
            ("a key under a prefix", "exports/dvs-edge.json", Some("dvs-edge")),
            ("a bare key", "dvs-edge.json", Some("dvs-edge")),
            ("a key with no extension", "exports/dvs-edge", Some("dvs-edge")),
            ("a key with several dots", "exports/dvs.edge.v2.json", Some("dvs.edge.v2")),
            ("a name that is all extension", "exports/.json", Some(".json")),
            ("a key that is all separators", "exports/", None),
            ("the empty key", "", None),
            ("a name carrying a tab", "exports/dvs\tedge.json", Some("dvs edge")),
            ("a name padded with spaces", "exports/  dvs-edge  .json", Some("dvs-edge")),
        ] {
            let name = source_construct_name(key);
            assert_eq!(
                name.as_deref(),
                expected,
                "case {case:?}: expected the construct name {expected:?} of {key:?}, got \
                 {name:?}"
            );
        }
    }

    /// RULE: the hash of an artifact is the WHOLE SHA-256 digest of the bytes stored,
    /// base64-encoded — the value a client that hashes what it fetched compares against.
    #[test]
    fn an_artifacts_hash_is_of_the_bytes_that_were_stored() {
        use ::sha2::Digest as _;

        // The rows span what the hashing generalises over: no bytes at all, a short
        // document, a long one, and two that differ in one byte.
        let rows: [(&str, Vec<u8>); 4] = [
            ("no bytes at all", Vec::new()),
            ("a short document", b"{}".to_vec()),
            ("a long document", vec![b'a'; 100_000]),
            ("a document differing in one byte", b"{ }".to_vec()),
        ];
        let mut seen: Vec<(String, String)> = Vec::new();
        for (case, bytes) in rows {
            let hash = mapper_segment_artifact_hash(&bytes);
            assert_eq!(
                hash,
                ::aws_smithy_types::base64::encode(::sha2::Sha256::digest(&bytes).as_slice()),
                "case {case:?}: expected the base64 of the whole SHA-256 digest of the stored \
                 bytes, got {hash:?}"
            );
            assert!(
                hash.chars()
                    .all(|character| character.is_ascii_alphanumeric()
                        || character == '+'
                        || character == '/'
                        || character == '='),
                "case {case:?}: expected the modelled hash alphabet, got {hash:?}"
            );
            assert_eq!(
                hash,
                mapper_segment_artifact_hash(&bytes),
                "case {case:?}: expected one hash for one document"
            );
            if let Some((other, _)) = seen.iter().find(|(_, other)| other == &hash) {
                panic!("case {case:?}: expected a hash no other document has, got the one of {other:?}");
            }
            seen.push((case.to_string(), hash));
        }
    }

    /// RULE: a segment's logical name is an identifier the service MINTS for it — a name of
    /// the modelled `LogicalID` form that nothing a caller supplied determines, so no two
    /// mintings answer the same name and the name of the construct a segment was translated
    /// from folds into none of them.
    #[test]
    fn a_segments_logical_name_is_minted_rather_than_folded_out_of_a_name() {
        // The rows span what a construct's name generalises over: a name already of the
        // `LogicalID` form, one carrying the separators a path and an address bring, one
        // carrying characters the form does not admit at all, one opening on digits, one past
        // the modelled bound, and the empty name. Each is minted TWICE, because a minting is
        // the SEGMENT's own rather than the name's.
        let mut seen: Vec<(String, String)> = Vec::new();
        for (case, construct_name) in [
            ("a name of one word", "edge".to_string()),
            ("a name under a path", "/dvs-edge".to_string()),
            ("a name carrying spaces", "edge switch".to_string()),
            ("a name carrying dots", "dvs.edge.v2".to_string()),
            (
                "runs of characters the form rejects",
                "dvs//__edge".to_string(),
            ),
            ("a name opening on digits", "10-net-switch".to_string()),
            (
                "a name longer than the modelled bound",
                // Past the modelled `LogicalID` @length 1..255.
                "transit".repeat(60),
            ),
            ("a name the form admits nothing of", "///".to_string()),
            ("the empty name", String::new()),
        ] {
            for minting in 1..=2 {
                let logical = mint_mapper_segment_logical_id();
                assert!(
                    (1..=LOGICAL_ID_LIMIT).contains(&logical.chars().count())
                        && logical.starts_with(|character: char| character.is_ascii_alphabetic())
                        && logical.chars().all(|character| character.is_ascii_alphanumeric()
                            || character == LOGICAL_ID_SEPARATOR),
                    "case {case:?} minting {minting}: expected a name in the modelled LogicalID \
                     form, got {logical:?}"
                );
                for word in word_of(&construct_name) {
                    assert!(
                        !logical.to_ascii_lowercase().contains(&word),
                        "case {case:?} minting {minting}: expected a minted name carrying \
                         nothing of {construct_name:?}, got {logical:?}"
                    );
                }
                if let Some((other, _)) = seen.iter().find(|(_, other)| other == &logical) {
                    panic!(
                        "case {case:?} minting {minting}: expected a name no other segment \
                         holds, got the one of {other:?}"
                    );
                }
                seen.push((case.to_string(), logical));
            }
        }
    }

    /// The words of `name` a fold of it would have carried and a minted body could not spell
    /// anyway: its runs of two or more letters and digits, in lower case, less those written
    /// in the `[0-9a-f]` alphabet a minted body is written in.
    fn word_of(name: &str) -> Vec<String> {
        name.split(|character: char| !character.is_ascii_alphanumeric())
            .filter(|word| {
                word.chars().count() > 1 && !word.chars().all(|c| c.is_ascii_hexdigit())
            })
            .map(|word| word.to_ascii_lowercase())
            .collect()
    }

    /// RULE: a segment's artifact key is the definition, the execution, the mapping STAGE and
    /// the run that wrote it, and then the segment's own logical name — so a client composes
    /// the location of an artifact out of what the listing reports.
    #[test]
    fn an_artifact_key_names_the_stage_the_run_and_the_segments_logical_name() {
        // The rows span what the composition generalises over: the minted ids and the minted
        // logical name it is given.
        for (case, definition_id, execution_id, job_id, logical_id) in [
            (
                "a workload segment",
                "nmd-123538a386dfe4ab0",
                "17267f74-4335-cc88-0000-000000000001",
                "4767b813-cb9a-d1a3-0000-000000000003",
                "segment-0a1b2c3d4e5f67890",
            ),
            (
                "another run of another definition",
                "nmd-db58a2a3378466c80",
                "367ed181-9c4f-08e3-0000-000000000001",
                "12575f41-d0bb-6558-0000-000000000003",
                "segment-9f8e7d6c5b4a32100",
            ),
        ] {
            let key =
                mapper_segment_artifact_key(definition_id, execution_id, job_id, logical_id);
            assert_eq!(
                key,
                format!("{definition_id}/{execution_id}/mapper/{job_id}/{logical_id}.json"),
                "case {case:?}: expected the stage-scoped key of {logical_id:?}, got {key:?}"
            );
            assert!(
                (1..=1024).contains(&key.chars().count()) && !key.contains('\0'),
                "case {case:?}: expected a key in the modelled S3KeyName form, got {key:?}"
            );
        }
    }
}
