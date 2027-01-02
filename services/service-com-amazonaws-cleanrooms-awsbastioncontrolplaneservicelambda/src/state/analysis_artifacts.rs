// SPDX-License-Identifier: CC0-1.0

//! The ARTIFACTS an analysis template's source points at: the objects an
//! `AnalysisTemplateArtifacts` source names, and what the service reports about them.
//!
//! An analysis is given either as query text or as artifacts in Amazon S3
//! (`AnalysisSource`), and an artifact source is a reference: the analysis itself lives in
//! the objects it names. Two members of the created template are therefore about those
//! objects rather than about the request:
//!
//! * `AnalysisTemplate$sourceMetadata` — "the analysis source metadata", whose one member
//!   is the artifact metadata, which is the `sha256` of the ENTRY POINT object and one hash
//!   per ADDITIONAL artifact (`AnalysisTemplateArtifactMetadata`). A digest is a property of
//!   the bytes, so it is taken by reading each object out of this emulator's own object
//!   store — the same store a protected job reads an artifact analysis from
//!   ([`super::protected_job_run`]), through that store's own whole-object checksum, so an
//!   artifact has ONE digest in this workspace — and never derived from the address the
//!   object sits at. Nothing is reported for an object the store does not hold: no digest
//!   exists until bytes are read;
//! * `AnalysisTemplateArtifacts$additionalArtifacts` — the optional list of further
//!   artifacts, reported as the EMPTY list for a source that named none, because the service
//!   substitutes the empty collection rather than leaving the member absent (absent and
//!   empty are different values in every SDK).
//!
//! Both are settled when the template is CREATED and stored with it: an analysis template is
//! immutable by design, so every later read reports the artifacts as they were when the
//! template was made rather than re-reading objects that may since have changed.

use super::*;

use crate::ops::types::{
    AnalysisSourceMetadata, AnalysisTemplateArtifact, AnalysisTemplateArtifactMetadata,
    AnalysisTemplateArtifacts, Hash,
};

/// The `sourceMetadata` a created analysis template carries for `source`: the hashes of the
/// artifacts it points at, or `None` for an analysis that points at no artifact at all.
///
/// `AnalysisSourceMetadata` declares exactly one member, `artifacts`, so there is no
/// metadata to report for an analysis held as text. For an artifact source, the metadata is
/// reported once the ENTRY POINT object has been read and hashed — that object is the
/// analysis, and its digest is "the hash of the entry point for the analysis template
/// artifact metadata" — and each additional artifact contributes one hash in the order the
/// source names them, so the empty list of additional artifacts yields the empty list of
/// hashes.
///
/// The work is bounded on both halves, because the addresses come from the request and the
/// bytes behind them are a size the caller chose:
///
/// * what is hashed at all is capped at [`MAX_ANALYSIS_ARTIFACT_BYTES`], the same ceiling
///   this service already holds an artifact to when it RUNS it, judged under the object
///   store's guard before any byte is read — an artifact past it reports no digest, since
///   nothing here reads that many bytes of one;
/// * how many objects are hashed is capped by the source itself: one entry point and at
///   most the one additional artifact `AnalysisTemplateArtifactList` admits;
/// * the guard is held only long enough to take a HANDLE to each artifact's bytes (a stored
///   body shares its arrivals, so this copies none of them), and the digest runs on the
///   blocking pool afterwards, so neither the object store's lock nor the async worker
///   serving this request is held while bytes are hashed.
pub async fn analysis_source_metadata<Eng: Send + Sync + 'static>(
    engine: &Eng,
    source: &AnalysisSource,
) -> Option<AnalysisSourceMetadata> {
    let AnalysisSource::Artifacts(artifacts) = source else {
        return None;
    };
    let bodies = artifact_bodies(engine, artifacts)?;
    // Hashing is CPU work over bytes the caller chose the size of, so it runs OFF the async
    // workers; the handles it hashes borrow nothing of either store.
    let hashed = ::tokio::task::spawn_blocking(move || {
        bodies
            .into_iter()
            .map(|body| body.as_ref().and_then(artifact_checksum))
            .collect::<Vec<Option<String>>>()
    })
    .await;
    let digests = match hashed {
        Ok(digests) => digests,
        // Nothing was hashed and the reason is not the caller's: say so, rather than letting
        // a failed digest read as an artifact the store does not hold.
        Err(error) => {
            ::tracing::warn!(error = %error, "an analysis template's artifacts were not hashed");
            return None;
        }
    };
    let mut digests = digests.into_iter();
    // The entry point is the analysis: with nothing hashed for it, there is no artifact
    // metadata to report at all.
    let entry_point_hash = Hash {
        sha256: Some(digests.next().flatten()?),
    };
    Some(AnalysisSourceMetadata::Artifacts(
        AnalysisTemplateArtifactMetadata {
            entry_point_hash,
            additional_artifact_hashes: Some(digests.map(|sha256| Hash { sha256 }).collect()),
        },
    ))
}

/// `source` as the service STORES it: an artifact source whose optional additional-artifact
/// list the request left out carries the empty list, which is what every read of the
/// template then reports.
///
/// Query text carries nothing optional of its own, so it is stored as it arrived.
pub fn stored_analysis_source(source: AnalysisSource) -> AnalysisSource {
    match source {
        AnalysisSource::Artifacts(artifacts) => {
            AnalysisSource::Artifacts(AnalysisTemplateArtifacts {
                additional_artifacts: Some(artifacts.additional_artifacts.unwrap_or_default()),
                ..artifacts
            })
        }
        text @ AnalysisSource::Text(_) => text,
    }
}

/// How many bytes of one artifact this service hashes: the same ceiling it holds an
/// artifact to when it RUNS the program that artifact holds
/// ([`super::protected_job_run::MAX_ANALYSIS_SOURCE_BYTES`]), because it is the same object.
/// CHOSEN, like every other bound here.
pub const MAX_ANALYSIS_ARTIFACT_BYTES: usize = super::protected_job_run::MAX_ANALYSIS_SOURCE_BYTES;

/// A handle to the bytes of each object `artifacts` points at — the entry point first, then
/// the additional artifacts in the order the source names them — and `None` in place of one
/// the object store holds nothing at, or holds more than
/// [`MAX_ANALYSIS_ARTIFACT_BYTES`] of. `None` overall when there is no object store to read.
///
/// The object store's guard is taken HERE and released with the handles: a stored body
/// shares the arrivals that assembled it, so cloning one copies no bytes, and nothing of
/// this service's store is touched while that guard is held.
fn artifact_bodies<Eng: Send + Sync + 'static>(
    engine: &Eng,
    artifacts: &AnalysisTemplateArtifacts,
) -> Option<Vec<Option<::service_com_amazonaws_s3_amazons3::state::StoredBytes>>> {
    let objects = ::service_com_amazonaws_s3_amazons3::state::service_state(engine)?;
    let store = objects.lock();
    Some(
        ::std::iter::once(&artifacts.entry_point)
            .chain(artifacts.additional_artifacts.iter().flatten())
            .map(|artifact: &AnalysisTemplateArtifact| {
                store
                    .bucket(&artifact.location.bucket)
                    .and_then(|bucket| bucket.object(&artifact.location.key))
                    .filter(|object| object.body.len() <= MAX_ANALYSIS_ARTIFACT_BYTES)
                    .map(|object| object.body.clone())
            })
            .collect(),
    )
}

/// The algorithm an artifact's hash is taken under: `Hash$sha256` is "the SHA-256 hash
/// value", which is one of the checksum algorithms the object store itself computes over an
/// object's bytes (`ChecksumAlgorithm`).
const ARTIFACT_CHECKSUM_ALGORITHM: &str = "SHA256";

/// The SHA-256 of `body`, in base64.
///
/// Taken through the object store's OWN whole-object checksum
/// (`service_com_amazonaws_s3_amazons3::state::full_object_checksum`, "the Base64 encoded …
/// checksum of the object"), so these bytes have ONE digest in this workspace however it is
/// asked for: the value a caller reads back here is the value that store reports for the
/// same object. That walk reads the arrivals the stored body shares, so hashing an artifact
/// copies none of it.
fn artifact_checksum(
    body: &::service_com_amazonaws_s3_amazons3::state::StoredBytes,
) -> Option<String> {
    ::service_com_amazonaws_s3_amazons3::state::full_object_checksum(
        ARTIFACT_CHECKSUM_ALGORITHM,
        body,
    )
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use crate::state::test_emulator::{at, Emulator};

    /// The bucket the artifacts below are staged in.
    const BUCKET: &str = "analysis-artifacts";

    /// The role an artifact source names. Nothing here reads it: the member is modelled as
    /// an ARN and echoed.
    fn role_arn() -> String {
        format!(
            "arn:aws:iam::{}:role/clean-rooms-pyspark",
            ::engine::emulator_account_id()
        )
    }

    /// The base64 SHA-256 of `bytes`, computed here from the same bytes the test staged, so
    /// the expectation cannot drift from the object.
    fn expected_sha256(bytes: &[u8]) -> String {
        use ::base64::Engine as _;
        use ::sha2::Digest;

        ::base64::engine::general_purpose::STANDARD.encode(::sha2::Sha256::digest(bytes))
    }

    /// A membership of a fresh collaboration, and the bucket the artifacts live in.
    async fn membership_with_bucket(emulator: &Emulator, name: &str) -> String {
        let (status, answered) = emulator.s3("PUT", &format!("/{BUCKET}"), b"").await;
        assert!(
            status == 200 || status == 409,
            "setup {name:?}: the artifact bucket must exist, got {status} with {}",
            String::from_utf8_lossy(&answered)
        );

        let (status, collaboration) = emulator
            .cleanrooms(
                "POST",
                "/collaborations",
                Some(json!({
                    "name": name,
                    "creatorDisplayName": "artifact-owner",
                    "creatorMemberAbilities": ["CAN_QUERY", "CAN_RECEIVE_RESULTS"],
                    "members": [],
                    "queryLogStatus": "DISABLED",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateCollaboration answered {collaboration}"
        );

        let (status, membership) = emulator
            .cleanrooms(
                "POST",
                "/memberships",
                Some(json!({
                    "collaborationIdentifier": at(&collaboration, "/collaboration/id"),
                    "queryLogStatus": "DISABLED",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateMembership answered {membership}"
        );
        at(&membership, "/membership/id").to_string()
    }

    /// Stage `body` at `key` of [`BUCKET`], through the object store's own write.
    async fn given_object(emulator: &Emulator, case: &str, key: &str, body: &[u8]) {
        let (status, answered) = emulator.s3("PUT", &format!("/{BUCKET}/{key}"), body).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the write of {key:?} must be accepted, got {status} with {}",
            String::from_utf8_lossy(&answered)
        );
    }

    /// One row: the artifacts an analysis template points at.
    struct Row {
        case: &'static str,
        /// The bytes staged as the ENTRY POINT object, or `None` to stage nothing at all —
        /// the address then names no object.
        entry_point: Option<&'static [u8]>,
        /// The bytes staged as the one additional artifact the source may name
        /// (`AnalysisTemplateArtifactList`, len 1..1), or `None` for a source that names
        /// none.
        additional: Option<&'static [u8]>,
    }

    /// RULE: an artifact-sourced analysis template reports, on the create and on every later
    /// read, the SHA-256 of the BYTES of each artifact object its source points at — the
    /// entry point's digest in `sourceMetadata.artifacts.entryPointHash` and one digest per
    /// additional artifact beside it — with the empty hash list for a source naming no
    /// additional artifact, and no metadata at all where no artifact could be read.
    ///
    /// The rows differ along what the rule generalises over: the CONTENT of the artifact
    /// (program text, bytes that are not text, the empty object — a digest is a property of
    /// the bytes, so each must report its own), how many additional artifacts the source
    /// names, and whether the object store holds the artifact at all.
    #[tokio::test]
    async fn an_artifact_source_reports_the_digest_of_each_object_it_points_at() {
        let emulator = Emulator::new();
        let membership_id = membership_with_bucket(&emulator, "artifact-digests").await;

        let rows: [Row; 5] = [
            Row {
                case: "a program with no additional artifact",
                entry_point: Some(b"def entry_point(session):\n    return None\n"),
                additional: None,
            },
            Row {
                case: "a different program, so a different digest",
                entry_point: Some(b"def entry_point(session):\n    return session\n"),
                additional: None,
            },
            Row {
                case: "a program and the one additional artifact a source may name",
                entry_point: Some(b"from helpers import run\n"),
                additional: Some(b"def run(session):\n    return 1\n"),
            },
            Row {
                case: "artifacts whose bytes are not text",
                entry_point: Some(&[0x50, 0x4b, 0x03, 0x04, 0x00, 0xff, 0xfe, 0x7f]),
                additional: Some(&[0x00]),
            },
            Row {
                case: "an entry point the object store holds nothing at",
                entry_point: None,
                additional: None,
            },
        ];

        for (index, row) in rows.iter().enumerate() {
            let case = row.case;
            let entry_key = format!("jobs/{index}/main.py");
            let additional_key = format!("jobs/{index}/helpers.py");
            if let Some(bytes) = row.entry_point {
                given_object(&emulator, case, &entry_key, bytes).await;
            }
            if let Some(bytes) = row.additional {
                given_object(&emulator, case, &additional_key, bytes).await;
            }

            let mut artifacts = json!({
                "entryPoint": { "location": { "bucket": BUCKET, "key": entry_key } },
                "roleArn": role_arn(),
            });
            if row.additional.is_some() {
                artifacts["additionalArtifacts"] = json!([
                    { "location": { "bucket": BUCKET, "key": additional_key } },
                ]);
            }
            let (status, created) = emulator
                .cleanrooms(
                    "POST",
                    &format!("/memberships/{membership_id}/analysistemplates"),
                    Some(json!({
                        "name": format!("artifact_template_{index}"),
                        "format": "PYSPARK_1_0",
                        "source": { "artifacts": artifacts },
                    })),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected CreateAnalysisTemplate 200, got {status} with {created}"
            );
            let template = created["analysisTemplate"].clone();

            // What the metadata must report: a digest per artifact the store holds, and
            // nothing at all when the entry point names no object.
            let expected = match row.entry_point {
                Some(bytes) => json!({
                    "artifacts": {
                        "entryPointHash": { "sha256": expected_sha256(bytes) },
                        "additionalArtifactHashes": row
                            .additional
                            .map(|bytes| vec![json!({ "sha256": expected_sha256(bytes) })])
                            .unwrap_or_default(),
                    }
                }),
                None => Value::Null,
            };
            assert_eq!(
                template["sourceMetadata"], expected,
                "case {case:?}: expected sourceMetadata {expected}, got {template}"
            );

            // The optional additional-artifact list is reported as the empty list for a
            // source that named none, and as the list it named otherwise.
            assert_eq!(
                template["source"]["artifacts"]["additionalArtifacts"],
                artifacts
                    .get("additionalArtifacts")
                    .cloned()
                    .unwrap_or_else(|| json!([])),
                "case {case:?}: expected the artifact list the source states, got {template}"
            );
            // And the description the service substitutes for a create that named none.
            assert_eq!(
                template["description"].as_str(),
                Some(""),
                "case {case:?}: expected the empty description, got {template}"
            );

            // An analysis template is immutable, so the read reports the metadata the
            // create settled — in every member but one: the reason an analysis that is not
            // a text-based SQL query earns is stated of the stored template's format on a
            // read and of the analysis the create was handed in the create's own answer
            // (`super::ValidationStatedBy`), so the expectation is the created template
            // with that one sentence as a read states it.
            let id = template["id"].as_str().unwrap_or_default().to_string();
            let (status, read) = emulator
                .cleanrooms(
                    "GET",
                    &format!("/memberships/{membership_id}/analysistemplates/{id}"),
                    None,
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetAnalysisTemplate 200, got {status} with {read}"
            );
            let mut as_a_read_states_it = template.clone();
            as_a_read_states_it["validations"][0]["reasons"][0]["message"] = json!(
                crate::state::ANALYSIS_TEMPLATE_VALIDATION_UNSUPPORTED_QUERY_FORMAT_MESSAGE
            );
            assert_eq!(
                read["analysisTemplate"], as_a_read_states_it,
                "case {case:?}: expected the read to report the created template, got {read}"
            );
        }
    }

    /// RULE: the digest is a property of the artifact's BYTES, so two templates over the
    /// same object report the same digest and a template over an object of different bytes
    /// reports a different one — nothing about the address the object sits at enters it.
    #[tokio::test]
    async fn the_digest_follows_the_bytes_rather_than_the_address() {
        let emulator = Emulator::new();
        let membership_id = membership_with_bucket(&emulator, "artifact-digest-identity").await;
        let case = "one program staged at two addresses";
        let program: &[u8] = b"def entry_point(session):\n    return 42\n";
        given_object(&emulator, case, "first/main.py", program).await;
        given_object(&emulator, case, "second/main.py", program).await;
        given_object(&emulator, case, "third/main.py", b"def entry_point(session):\n").await;

        let digest_of = |template: &Value| -> String {
            at(template, "/sourceMetadata/artifacts/entryPointHash/sha256").to_string()
        };
        let mut digests = Vec::new();
        for (index, key) in ["first/main.py", "second/main.py", "third/main.py"]
            .iter()
            .enumerate()
        {
            let (status, created) = emulator
                .cleanrooms(
                    "POST",
                    &format!("/memberships/{membership_id}/analysistemplates"),
                    Some(json!({
                        "name": format!("same_bytes_{index}"),
                        "format": "PYSPARK_1_0",
                        "source": {
                            "artifacts": {
                                "entryPoint": { "location": { "bucket": BUCKET, "key": key } },
                                "roleArn": role_arn(),
                            }
                        },
                    })),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected CreateAnalysisTemplate 200, got {status} with {created}"
            );
            digests.push(digest_of(&created["analysisTemplate"]));
        }

        assert_eq!(
            digests[0], digests[1],
            "case {case:?}: expected one digest for one program, got {digests:?}"
        );
        assert_eq!(
            digests[0],
            expected_sha256(program),
            "case {case:?}: expected the digest of the staged bytes, got {digests:?}"
        );
        assert_ne!(
            digests[0], digests[2],
            "case {case:?}: expected a different program to report a different digest, got \
             {digests:?}"
        );
    }
}
