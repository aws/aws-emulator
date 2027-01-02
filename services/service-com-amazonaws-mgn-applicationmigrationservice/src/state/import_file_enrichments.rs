// SPDX-License-Identifier: CC0-1.0

//! The IMPORT FILE ENRICHMENT concern of this service's state: the job
//! `StartImportFileEnrichment` records, what it wrote into the target object, and the
//! refusals the operation that starts it words.
//!
//! An enrichment is a READ of one comma-separated network import file and a WRITE of the
//! enriched copy of it ([`super::import_file_enrichment_sheet`]): the job resolves, per server
//! row, the subnet of the account the private address that row asks for falls inside
//! ([`super::ec2_subnets`]), and writes that placement — or the remark that no subnet covers
//! it — beside the row.
//!
//! The enriched file is written when the job STARTS, so what a read of the job reports is
//! what it wrote at that moment and no read has to make the enrichment happen. What the clock
//! owes is the job's own settlement: the status is not stored but read from
//! [`IMPORT_FILE_ENRICHMENT_SETTLES_AFTER`], so two reads at the same instant answer the same
//! status and a caller that reads the job straight after starting it still sees it running.

use std::time::{Duration, SystemTime};

use super::*;
use crate::ops::types::{
    AccessDeniedException, Checksum, EnrichmentSourceS3Configuration,
    EnrichmentTargetS3Configuration, ImportFileEnrichment,
};

/// The most enrichment jobs this store holds at a time — per account AND in total.
///
/// The emulator's own bound on a caller-driven growth site, not a claim about any AWS quota:
/// the same reasoning as [`IMPORT_QUOTA`]. `StartImportFileEnrichment` reads
/// [`ComAmazonawsMgnApplicationmigrationserviceState::import_file_enrichment_store_is_full`]
/// before it mints anything and refuses past it with the modelled
/// `ServiceQuotaExceededException`.
pub const IMPORT_FILE_ENRICHMENT_QUOTA: usize = 1_000;

/// How long an enrichment takes before the clock owes its settlement.
///
/// The emulator's own span for a transition it owes rather than a figure AWS documents: a real
/// enrichment takes as long as the rows it places take. It is never zero, so a caller that
/// reads the job straight after starting it still sees it running.
pub const IMPORT_FILE_ENRICHMENT_SETTLES_AFTER: Duration = Duration::from_secs(3);

/// The most bytes of a network import file one enrichment reads, and the most rows it places:
/// the same bounds an import reads its inventory sheet under
/// ([`MAX_IMPORT_SHEET_BYTES`], [`MAX_IMPORT_SHEET_ROWS`]), because both read one
/// caller-named object into this process.
pub const MAX_ENRICHMENT_SOURCE_BYTES: usize = MAX_IMPORT_SHEET_BYTES;
pub const MAX_ENRICHMENT_SOURCE_ROWS: usize = MAX_IMPORT_SHEET_ROWS;

/// The `resourceType` an enrichment refusal names: the kind the API spells with the
/// `ImportFileEnrichment` shape.
const IMPORT_FILE_ENRICHMENT_RESOURCE_TYPE: &str = "ImportFileEnrichment";

/// The `ImportFileEnrichmentStatus` a job carries while its enriched file is still being
/// written, taken from the model's own generated value list.
pub const ENRICHMENT_STATUS_STARTED: &str = enrichment_status("STARTED");

/// The status a job that wrote its enriched file carries, whether or not some row of that
/// file carries a remark.
///
/// What the enrichment resolved for a row is reported IN the file, row by row, so a row whose
/// address no subnet covers is a finding of that row rather than something about the job: the
/// job did what it was started to do, which is why it reports NO finding of its own beside the
/// file ([`ImportFileEnrichmentRecord::status_details`]).
pub const ENRICHMENT_STATUS_SUCCEEDED: &str = enrichment_status("SUCCEEDED");

/// The status a job that wrote no enriched file at all carries.
pub const ENRICHMENT_STATUS_FAILED: &str = enrichment_status("FAILED");

/// The `ImportFileEnrichmentStatus` value the model spells `wanted`, resolved at compile time
/// against `ops::types::IMPORT_FILE_ENRICHMENT_STATUS_VALUES` (generated from the Smithy
/// model), exactly as an export status is: a name the model does not declare is a compile
/// error, not a wire value no client would recognise.
const fn enrichment_status(wanted: &str) -> &str {
    let declared = crate::ops::types::IMPORT_FILE_ENRICHMENT_STATUS_VALUES;
    let mut index = 0;
    while index < declared.len() {
        if same_ascii(declared[index], wanted) {
            return declared[index];
        }
        index += 1;
    }
    panic!("the model declares no such ImportFileEnrichmentStatus")
}

/// The `EncryptionAlgorithm` the enriched file is hashed under, and the `Hash` of the bytes
/// that were stored: the model declares exactly one algorithm and one hash form, so the
/// digest an enrichment reports is taken exactly where a mapper segment artifact's is
/// ([`MAPPER_SEGMENT_CHECKSUM_ALGORITHM`], [`mapper_segment_artifact_hash`]) rather than by a
/// second reading of the same two constraints.
pub const ENRICHED_FILE_CHECKSUM_ALGORITHM: &str = MAPPER_SEGMENT_CHECKSUM_ALGORITHM;

/// The `Hash` of the enriched file bytes `stored`: the WHOLE digest of what the object store
/// took, as a segment artifact's is ([`mapper_segment_artifact_hash`], whose header says why
/// it is wider than the model's `Hash` length states) — the same value that store reports for
/// those bytes, so a client that downloads the enriched file and hashes it compares two equal
/// strings.
pub fn enriched_file_hash(stored: &[u8]) -> String {
    mapper_segment_artifact_hash(stored)
}

/// The findings of a terminal job as its `statusDetails` carries them: the list, serialized.
///
/// A job's `statusDetails` is free text as far as the model goes (`LargeBoundedString`, @length
/// 0..65536), and what the service puts in it is the list of findings the job has to report
/// about itself — serialized, so a client parses one form whether the job found anything or
/// not. A job with nothing to report therefore carries the serialized EMPTY list rather than no
/// member at all, which is what lets a client tell "ran clean" from "not reported".
pub fn serialized_findings(findings: &[&str]) -> String {
    ::serde_json::json!(findings).to_string()
}

/// What one enrichment DID: the file it stored, or the reason it stored none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnrichmentOutcome {
    /// The object store took the enriched file: the hash of the bytes it took.
    Enriched { hash: String },
    /// Nothing was stored, and this is what the job ran into.
    Unstored { detail: String },
}

/// One stored enrichment job: where `StartImportFileEnrichment` was pointed, how it was asked
/// to assign addresses, and what it did.
///
/// The status is NOT stored: it follows from [`Self::settles_at`] and from the outcome, so no
/// read has to move it on and two reads at the same instant answer the same job.
#[derive(Debug, Clone)]
pub struct ImportFileEnrichmentRecord {
    /// The `jobID` this job is read back by, in the model's uuid-shaped form.
    pub job_id: String,
    /// The account the job ran for, so one account's jobs are never another's to read.
    pub account_id: String,
    /// The object the import file was read from, as the request named it.
    pub s3_bucket_source: EnrichmentSourceS3Configuration,
    /// The object the enriched file was written to, as the request named it — echoed back by
    /// every read of the job.
    pub s3_bucket_target: EnrichmentTargetS3Configuration,
    /// The `IpAssignmentStrategy` the request asked for, and `None` for a request that named
    /// none.
    pub ip_assignment_strategy: Option<String>,
    /// The `@idempotencyToken` the job was started under, when the request carried one.
    pub client_token: Option<String>,
    pub started_at: SystemTime,
    /// The instant this job is due to have settled: until then it is running, from then on it
    /// has succeeded or failed.
    pub settles_at: SystemTime,
    /// What it did ([`EnrichmentOutcome`]).
    pub outcome: EnrichmentOutcome,
}

impl ImportFileEnrichmentRecord {
    /// Whether this job is still running at `now`: the clock has not reached the instant its
    /// settlement is owed at.
    pub fn is_running(&self, now: SystemTime) -> bool {
        now < self.settles_at
    }

    /// This job's `status` at `now`: one of the model's `ImportFileEnrichmentStatus` values,
    /// read from the stored instants and from what the job did.
    pub fn status(&self, now: SystemTime) -> &'static str {
        if self.is_running(now) {
            return ENRICHMENT_STATUS_STARTED;
        }
        match &self.outcome {
            EnrichmentOutcome::Unstored { .. } => ENRICHMENT_STATUS_FAILED,
            EnrichmentOutcome::Enriched { .. } => ENRICHMENT_STATUS_SUCCEEDED,
        }
    }

    /// The instant this job settled, or `None` while it is still running.
    pub fn ended_at(&self, now: SystemTime) -> Option<SystemTime> {
        if self.is_running(now) {
            None
        } else {
            Some(self.settles_at)
        }
    }

    /// What the job has to say about what it did at `now` — its findings, serialized
    /// ([`serialized_findings`]) — and `None` only while it is still running, since a job that
    /// has not settled has not finished finding anything.
    ///
    /// A terminal job ALWAYS reports this, whether or not it found anything, so a client that
    /// reads it can tell a job that found nothing from one that reported nothing.
    ///
    /// A job that WROTE its enriched file finds nothing about itself, whether or not some row
    /// of it carries a remark: what the enrichment found about each row is in the file itself,
    /// row by row, so a second summary of it would be this emulator's own wording rather than
    /// anything the file does not already carry. A job that stored NO file reports the one
    /// finding that says why.
    pub fn status_details(&self, now: SystemTime) -> Option<String> {
        self.ended_at(now)?;
        Some(serialized_findings(&self.findings()))
    }

    /// What a terminal job found about ITSELF: nothing for a job that stored its enriched
    /// file, and the reason nothing was stored for a job that stored none.
    fn findings(&self) -> Vec<&str> {
        match &self.outcome {
            EnrichmentOutcome::Enriched { .. } => Vec::new(),
            EnrichmentOutcome::Unstored { detail } => vec![detail.as_str()],
        }
    }

    /// The hash of the enriched file this job stored, or `None` while it is still running or
    /// stored none: a hash without an object to verify it against is half an answer.
    pub fn checksum(&self, now: SystemTime) -> Option<Checksum> {
        self.ended_at(now)?;
        match &self.outcome {
            EnrichmentOutcome::Enriched { hash, .. } => Some(Checksum {
                encryption_algorithm: Some(ENRICHED_FILE_CHECKSUM_ALGORITHM.to_string()),
                hash: Some(hash.clone()),
            }),
            EnrichmentOutcome::Unstored { .. } => None,
        }
    }

    /// Whether this job was started by the same request as the one that named these
    /// arguments: what an `@idempotencyToken` replay must carry for the repeat to BE a replay
    /// of this job rather than a different request reusing its token.
    pub fn was_started_by(
        &self,
        source: &EnrichmentSourceS3Configuration,
        target: &EnrichmentTargetS3Configuration,
        ip_assignment_strategy: Option<&str>,
    ) -> bool {
        self.s3_bucket_source.s3_bucket == source.s3_bucket
            && self.s3_bucket_source.s3_key == source.s3_key
            && self.s3_bucket_source.s3_bucket_owner == source.s3_bucket_owner
            && self.s3_bucket_target.s3_bucket == target.s3_bucket
            && self.s3_bucket_target.s3_key == target.s3_key
            && self.s3_bucket_target.s3_bucket_owner == target.s3_bucket_owner
            && self.ip_assignment_strategy.as_deref() == ip_assignment_strategy
    }

    /// This job as the model's `ImportFileEnrichment` structure — the shape
    /// `ListImportFileEnrichments` lists — as of `now`.
    pub fn to_shape(&self, now: SystemTime) -> ImportFileEnrichment {
        ImportFileEnrichment {
            job_id: Some(self.job_id.clone()),
            created_at: Some(to_date_time(self.started_at)),
            ended_at: self.ended_at(now).map(to_date_time),
            status: Some(self.status(now).to_string()),
            status_details: self.status_details(now),
            checksum: self.checksum(now),
            s3_bucket_target: Some(self.s3_bucket_target.clone()),
        }
    }
}

/// What a job that stored no enriched file says about it: the object it could not read, or
/// the object it could not write.
///
/// Each names the address the REQUEST pointed at and nothing of the file's own bytes: what is
/// wrong is which object the request named, and the file is the caller's data rather than
/// something to quote back.
pub fn unreadable_source_detail(source: &EnrichmentSourceS3Configuration) -> String {
    format!(
        "The import file at s3://{}/{} could not be read.",
        source.s3_bucket, source.s3_key
    )
}

/// The same, for a source object the store answered it holds nothing at.
pub fn absent_source_detail(source: &EnrichmentSourceS3Configuration) -> String {
    format!(
        "The import file at s3://{}/{} does not exist.",
        source.s3_bucket, source.s3_key
    )
}

/// The same, for a source object the store would not serve.
pub fn denied_source_detail(source: &EnrichmentSourceS3Configuration) -> String {
    format!(
        "The import file at s3://{}/{} may not be read.",
        source.s3_bucket, source.s3_key
    )
}

/// The same, for a source object that is no network import file: what is wrong with its SHAPE
/// ([`super::import_sheet::SheetFault`]), which the reader settles.
pub fn unparsable_source_detail(
    source: &EnrichmentSourceS3Configuration,
    fault: &SheetFault,
) -> String {
    format!(
        "The import file at s3://{}/{} could not be enriched: {}",
        source.s3_bucket,
        source.s3_key,
        fault.raw_error()
    )
}

/// The same, for a target object the store would not take the enriched file into.
pub fn unwritable_target_detail(target: &EnrichmentTargetS3Configuration) -> String {
    format!(
        "The enriched file could not be stored at s3://{}/{}.",
        target.s3_bucket, target.s3_key
    )
}

/// The modelled refusal for a request naming an account other than the one it is signed for as
/// the owner of a bucket it points the enrichment at.
///
/// The sentence names the member the value came from and the account that value named — both
/// taken from the request — and nothing else: what is refused is the access this job would
/// need, and the bucket's own owner is not the caller's to be told.
pub fn bucket_owner_denied(member: &str, named_owner: &str) -> AccessDeniedException {
    AccessDeniedException {
        message: Some(format!(
            "Access denied to the bucket {member} names account {named_owner} as the owner of."
        )),
        code: None,
    }
}

/// The modelled refusal for an account already holding [`IMPORT_FILE_ENRICHMENT_QUOTA`]
/// enrichment jobs, so no further one can be recorded.
pub fn import_file_enrichment_quota_exceeded(account_id: &str) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: Some(format!(
            "Account {account_id} already holds the maximum of \
             {IMPORT_FILE_ENRICHMENT_QUOTA} import file enrichment jobs."
        )),
        code: None,
        resource_id: None,
        resource_type: Some(IMPORT_FILE_ENRICHMENT_RESOURCE_TYPE.to_string()),
        service_code: Some(ARN_NAMESPACE.to_string()),
        quota_code: None,
        quota_value: i32::try_from(IMPORT_FILE_ENRICHMENT_QUOTA).ok(),
    }
}

/// The modelled server fault for an enrichment job the store would not take, though the bound
/// was read and the id minted unheld under the same lock.
pub fn import_file_enrichment_not_stored() -> InternalServerException {
    InternalServerException {
        message: "the import file enrichment job could not be stored".to_string(),
        retry_after_seconds: 0,
    }
}

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// Every enrichment job of `account_id`, in the order they were started.
    pub fn import_file_enrichments_of(
        &self,
        account_id: &str,
    ) -> Vec<&ImportFileEnrichmentRecord> {
        self.import_file_enrichment_order
            .iter()
            .filter_map(|id| self.import_file_enrichments.get(id))
            .filter(|job| job.account_id == account_id)
            .collect()
    }

    /// The enrichment job of `account_id` recorded under the idempotency token `client_token`,
    /// or `None`: `StartImportFileEnrichment` carries an `@idempotencyToken`, so a repeat under
    /// a token a job was already started with is about that job rather than a second one.
    pub fn import_file_enrichment_with_token(
        &self,
        account_id: &str,
        client_token: &str,
    ) -> Option<&ImportFileEnrichmentRecord> {
        self.import_file_enrichments_of(account_id)
            .into_iter()
            .find(|job| job.client_token.as_deref() == Some(client_token))
    }

    /// A fresh `jobID` no stored enrichment job holds, in the model's uuid-shaped form
    /// (`ImportFileEnrichmentJobID`, `^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`).
    pub fn mint_import_file_enrichment_job_id(&self) -> String {
        loop {
            let candidate = mint_uuid_shaped_id();
            if !self.import_file_enrichments.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// Whether the enrichment store is full: either the account already holds
    /// [`IMPORT_FILE_ENRICHMENT_QUOTA`] jobs, or the whole store does. Read before a start
    /// mints anything, so neither count can be grown past the bound.
    pub fn import_file_enrichment_store_is_full(&self, account_id: &str) -> bool {
        self.import_file_enrichments.len() >= IMPORT_FILE_ENRICHMENT_QUOTA
            || self.import_file_enrichments_of(account_id).len() >= IMPORT_FILE_ENRICHMENT_QUOTA
    }

    /// Store a started enrichment job, remembering its place in the order jobs were started.
    ///
    /// Answers whether it was stored, exactly as [`Self::insert_import`] does: a store already
    /// at [`IMPORT_FILE_ENRICHMENT_QUOTA`] refuses rather than growing past the bound, and an
    /// insert under an id another account already holds is refused rather than replacing that
    /// account's record.
    pub fn insert_import_file_enrichment(&mut self, job: ImportFileEnrichmentRecord) -> bool {
        let id = job.job_id.clone();
        let held = self.import_file_enrichments.get(&id);
        if held.is_some_and(|held| held.account_id != job.account_id) {
            return false;
        }
        let known = held.is_some();
        if !known && self.import_file_enrichments.len() >= IMPORT_FILE_ENRICHMENT_QUOTA {
            return false;
        }
        if !known {
            self.import_file_enrichment_order.push(id.clone());
        }
        self.import_file_enrichments.insert(id, job);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stored job of `account` with `outcome`, started now and settling after the span the
    /// clock owes.
    fn job(account: &str, outcome: EnrichmentOutcome) -> ImportFileEnrichmentRecord {
        let started_at = SystemTime::now();
        ImportFileEnrichmentRecord {
            job_id: "00000000-0000-0000-0000-000000000001".to_string(),
            account_id: account.to_string(),
            s3_bucket_source: EnrichmentSourceS3Configuration {
                s3_bucket: "migration-inventory".to_string(),
                s3_bucket_owner: account.to_string(),
                s3_key: "network/servers.csv".to_string(),
            },
            s3_bucket_target: EnrichmentTargetS3Configuration {
                s3_bucket: "migration-inventory".to_string(),
                s3_bucket_owner: account.to_string(),
                s3_key: "network/static.csv".to_string(),
            },
            ip_assignment_strategy: Some("STATIC".to_string()),
            client_token: None,
            started_at,
            settles_at: started_at + IMPORT_FILE_ENRICHMENT_SETTLES_AFTER,
            outcome,
        }
    }

    /// RULE: a job is running until the clock reaches the instant its settlement is owed at,
    /// and from then on its status is what it DID — succeeded for a file that was stored,
    /// failed for one that was never stored — with the checksum reported exactly for a file
    /// that is there.
    #[test]
    fn the_status_follows_the_clock_and_the_outcome() {
        let cases: &[(&str, EnrichmentOutcome, &str, bool)] = &[
            (
                "a stored file",
                EnrichmentOutcome::Enriched {
                    hash: "0123456789abcdefghijklmnopqrstuv".to_string(),
                },
                ENRICHMENT_STATUS_SUCCEEDED,
                true,
            ),
            (
                "nothing stored",
                EnrichmentOutcome::Unstored {
                    detail: "The import file does not exist.".to_string(),
                },
                ENRICHMENT_STATUS_FAILED,
                false,
            ),
        ];
        for (case, outcome, settled_status, carries_checksum) in cases {
            let job = job("000000000000", outcome.clone());
            let running = job.to_shape(job.started_at);
            assert_eq!(
                running.status.as_deref(),
                Some(ENRICHMENT_STATUS_STARTED),
                "case {case:?}: a job read at the instant it started is running, got {running:?}"
            );
            assert!(
                running.ended_at.is_none() && running.checksum.is_none(),
                "case {case:?}: a running job has not ended and hashes nothing, got {running:?}"
            );
            let settled = job.to_shape(job.settles_at);
            assert_eq!(
                settled.status.as_deref(),
                Some(*settled_status),
                "case {case:?}: expected {settled_status}, got {settled:?}"
            );
            assert!(
                settled.ended_at.is_some(),
                "case {case:?}: a settled job ended, got {settled:?}"
            );
            assert_eq!(
                settled.checksum.is_some(),
                *carries_checksum,
                "case {case:?}: expected a checksum only for a stored file, got {settled:?}"
            );
            assert_eq!(
                settled.s3_bucket_target.as_ref().map(|target| target.s3_key.clone()),
                Some("network/static.csv".to_string()),
                "case {case:?}: the job reports the target it was pointed at, got {settled:?}"
            );
        }
    }

    /// RULE: a TERMINAL job always reports `statusDetails`, and what it reports is its own
    /// findings serialized as a list — the empty list for a job that found nothing about
    /// itself, and the one finding that says why nothing was stored for a job that stored no
    /// file. A job that has not settled reports none, because it has not finished finding
    /// anything.
    #[test]
    fn a_terminal_job_reports_its_findings_as_a_serialized_list() {
        // (the case, what the job did, the findings its statusDetails carries)
        let cases: &[(&str, EnrichmentOutcome, Vec<String>)] = &[
            (
                "a stored file, no row placed",
                EnrichmentOutcome::Enriched {
                    hash: enriched_file_hash(b"\"a\",\"\",\"\",\"\"\n"),
                },
                Vec::new(),
            ),
            (
                "a stored file whose rows carry remarks of their own",
                EnrichmentOutcome::Enriched {
                    hash: enriched_file_hash(
                        "\"app-01\",\"192.0.2.30\",\"Unable to find a subnet.\n\",\"\"\n"
                            .as_bytes(),
                    ),
                },
                Vec::new(),
            ),
            (
                "a source object nothing holds",
                EnrichmentOutcome::Unstored {
                    detail: absent_source_detail(&EnrichmentSourceS3Configuration {
                        s3_bucket: "migration-inventory".to_string(),
                        s3_bucket_owner: "000000000000".to_string(),
                        s3_key: "network/absent.csv".to_string(),
                    }),
                },
                vec!["The import file at s3://migration-inventory/network/absent.csv does not \
                      exist."
                    .to_string()],
            ),
            (
                "a target the store would not take the file into",
                EnrichmentOutcome::Unstored {
                    detail: unwritable_target_detail(&EnrichmentTargetS3Configuration {
                        s3_bucket: "migration-inventory".to_string(),
                        s3_bucket_owner: "000000000000".to_string(),
                        s3_key: "network/static.csv".to_string(),
                    }),
                },
                vec!["The enriched file could not be stored at \
                      s3://migration-inventory/network/static.csv."
                    .to_string()],
            ),
        ];
        for (case, outcome, findings) in cases {
            let job = job("000000000000", outcome.clone());
            let running = job.to_shape(job.started_at);
            assert!(
                running.status_details.is_none(),
                "case {case:?}: a job that has not settled reports no statusDetails, got \
                 {running:?}"
            );
            let settled = job.to_shape(job.settles_at);
            let Some(details) = settled.status_details.clone() else {
                panic!("case {case:?}: a terminal job always reports statusDetails, got {settled:?}")
            };
            let parsed: Result<Vec<String>, _> = ::serde_json::from_str(&details);
            assert_eq!(
                parsed.as_ref().ok(),
                Some(findings),
                "case {case:?}: expected the findings {findings:?} serialized as a list, got \
                 {details:?}"
            );
            assert!(
                !details.is_empty(),
                "case {case:?}: the serialized list is never the empty string, got {details:?}"
            );
            assert!(
                details.len() <= 65_536,
                "case {case:?}: statusDetails stays inside the modelled bound, got {} characters",
                details.len()
            );
        }
        assert_eq!(
            serialized_findings(&[]),
            "[]",
            "a job that found nothing carries the serialized empty list"
        );
    }

    /// RULE: the hash a job reports for the file it stored is the WHOLE base64 SHA-256 digest
    /// of those bytes — the same value the object store reports for them — whatever the file's
    /// size, and never a slice of it.
    #[test]
    fn the_reported_hash_is_the_whole_digest_of_the_stored_file() {
        // (the case, the bytes the store took)
        let cases: &[(&str, Vec<u8>)] = &[
            ("an empty file", Vec::new()),
            ("a header row alone", b"\"a\",\"b\",\"c\",\"d\"\n".to_vec()),
            (
                "a file whose remark carries line breaks",
                "\"app-01\",\"192.0.2.30\",\"Unable to find a subnet that matches the private \
                 IP 192.0.2.30.\nCheck your subnet CIDR reservations.\n\",\"\"\n"
                    .as_bytes()
                    .to_vec(),
            ),
            ("a file larger than one digest", vec![b'x'; 100_000]),
        ];
        for (case, stored) in cases {
            let hash = enriched_file_hash(stored);
            let expected = {
                use ::sha2::Digest as _;
                ::aws_smithy_types::base64::encode(::sha2::Sha256::digest(stored).as_slice())
            };
            assert_eq!(
                hash, expected,
                "case {case:?}: expected the base64 of the whole SHA-256 digest, got {hash:?}"
            );
            // A SHA-256 digest is 32 bytes, which is 44 characters of base64 — the width a
            // client compares against the object's own checksum.
            assert_eq!(
                hash.len(),
                44,
                "case {case:?}: expected the whole 44-character digest, got {hash:?}"
            );
            let job = job(
                "000000000000",
                EnrichmentOutcome::Enriched { hash: hash.clone() },
            );
            let reported = job.to_shape(job.settles_at);
            assert_eq!(
                reported.checksum.as_ref().and_then(|sum| sum.hash.clone()),
                Some(hash.clone()),
                "case {case:?}: the job reports the digest unmodified, got {reported:?}"
            );
            assert_eq!(
                reported
                    .checksum
                    .as_ref()
                    .and_then(|sum| sum.encryption_algorithm.clone()),
                Some("SHA256".to_string()),
                "case {case:?}: the checksum names the algorithm the model declares, got \
                 {reported:?}"
            );
        }
    }

    /// RULE: a job is held for the account it ran for and read back under the token it was
    /// started with, and the store is bounded.
    #[test]
    fn a_job_is_held_for_its_own_account() {
        let mut store = ComAmazonawsMgnApplicationmigrationserviceState::default();
        let mut first = job(
            "000000000000",
            EnrichmentOutcome::Enriched {
                hash: "0123456789abcdefghijklmnopqrstuv".to_string(),
            },
        );
        first.client_token = Some("token-one".to_string());
        assert!(
            store.insert_import_file_enrichment(first.clone()),
            "the store must take a started job"
        );
        assert_eq!(
            store.import_file_enrichments_of("000000000000").len(),
            1,
            "the account holds the job it started"
        );
        assert!(
            store.import_file_enrichments_of("123456789012").is_empty(),
            "another account holds none of it"
        );
        assert!(
            store
                .import_file_enrichment_with_token("000000000000", "token-one")
                .is_some(),
            "the job reads back under the token it was started with"
        );
        assert!(
            store
                .import_file_enrichment_with_token("000000000000", "token-two")
                .is_none(),
            "a token no job was started with reads back nothing"
        );
        assert!(
            first.was_started_by(
                &first.s3_bucket_source.clone(),
                &first.s3_bucket_target.clone(),
                Some("STATIC")
            ),
            "the same arguments are the arguments the job was started by"
        );
        assert!(
            !first.was_started_by(
                &first.s3_bucket_source.clone(),
                &first.s3_bucket_target.clone(),
                Some("DYNAMIC")
            ),
            "another strategy is another request"
        );
    }
}
