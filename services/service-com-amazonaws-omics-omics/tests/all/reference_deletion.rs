// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `DeleteReference`.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes. A reference exists only because an import put it
//! there, so this suite mounts Amazon S3 beside this service on ONE engine (the harness
//! `run_output_objects` owns), stages each genome through Amazon S3's own `PutObject` and
//! imports it with `StartReferenceImportJob`.
//!
//! The rules under test:
//!
//! * deleting a resource RETIRES it: the record and everything held ON it — here a
//!   reference's file bytes and the tags its import source carried — leave the service's
//!   state, so every later call that resolves it answers the refusal its absence calls for
//!   (the modelled `ResourceNotFoundException`, HTTP 404, with the wording this service
//!   states for a reference) instead of reporting a resource the caller has already
//!   deleted, and no other record is touched. An id the registry does not hold is that same
//!   404, however the id is shaped;
//! * a delete is REFUSED (the modelled `ConflictException`, HTTP 409) while another
//!   resource still hangs off the one it names — a read set aligned against the genome,
//!   which this operation documents must be deleted first — and a refused delete retires
//!   nothing, so the reference is still there and goes once that read set is gone.
//!
//! The rows differ along what the rules generalise over: how many records the imported
//! genome holds, how wide its lines are, whether any index can address it, how large the
//! file is, and which optional members the import's source carried.

use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_omics_omics::state::{
    REFERENCE_NOT_FOUND_MESSAGE, REFERENCE_STORE_NOT_FOUND_MESSAGE, RESOURCE_HAS_DEPENDENTS_MESSAGE,
};

use crate::multipart_read_set_uploads::{create_store as create_sequence_store, create_upload, created_upload_id};
use crate::private_workflow_runs::{error_code, tag_map};
use crate::read_set_upload_parts::{complete_upload, parts_list, upload_all};
use crate::run_output_objects::{Emulator, POLL_DEADLINE, POLL_PAUSE, REGION};

/// The bucket every genome of this suite is staged in.
const BUCKET: &str = "omics-reference-deletes";

/// A service role ARN satisfying the modelled `RoleArn` (len 20..2048, `^arn:.*`).
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/OmicsReferenceDeleteRole";

/// Every terminal value of the modelled `ReferenceImportJobStatus`: what a poll waits for.
/// Source: `smithy_query(query="shape",shape="ReferenceImportJobStatus")` -> SUBMITTED |
/// IN_PROGRESS | CANCELLING | CANCELLED | FAILED | COMPLETED | COMPLETED_WITH_FAILURES.
const TERMINAL_JOB_STATUSES: &[&str] = &[
    "CANCELLED",
    "FAILED",
    "COMPLETED",
    "COMPLETED_WITH_FAILURES",
];

/// The published bounds of the modelled `ReferenceId` / `ReferenceStoreId` length (10..36).
/// Source: the `id` and `referenceStoreId` members of `DeleteReferenceRequest`.
const ID_WIDTH: (usize, usize) = (10, 36);

/// One genome to import, and how its import's source is described.
struct Row {
    /// How the row is reported in a failure, and what its reference is named after.
    case: &'static str,
    /// The object key the genome is staged at.
    key: &'static str,
    /// The FASTA staged there: the bytes the reference's `SOURCE` file holds.
    fasta: String,
    /// The source's optional `description`.
    description: Option<&'static str>,
    /// How many tags the import's source carries, so the reclamation is asserted over a
    /// reference that carries some and one that carries none.
    tags: usize,
}

impl Row {
    /// The reference name this row imports under, inside the modelled `ReferenceName`
    /// length (3..255).
    fn name(&self) -> String {
        format!("ref-{}", self.case)
    }

    /// The `s3://` URI the import's source names for this row.
    fn source_file(&self) -> String {
        format!("s3://{BUCKET}/{}", self.key)
    }

    /// The source entry of the start request.
    fn source(&self) -> Value {
        let mut source = json!({ "sourceFile": self.source_file(), "name": self.name() });
        if let Some(description) = self.description {
            source["description"] = json!(description);
        }
        if self.tags > 0 {
            source["tags"] = tag_map(self.tags);
        }
        source
    }
}

/// The table: one row per way the reference a delete retires can differ. The rows vary in
/// how many records the genome holds, how wide its lines are, whether an index can address
/// it at all, how many bytes it holds, and which optional members its source carried.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one record on a single line",
            key: "genomes/single-line.fasta",
            fasta: ">chr1\nACGTACGTAC\n".to_string(),
            description: None,
            tags: 0,
        },
        Row {
            case: "two records, described and tagged",
            key: "genomes/two-records.fasta",
            fasta: ">chr1\nACGT\n>chr2 second\nTTTTTTTT\nTT\n".to_string(),
            description: Some("the autumn cohort's genome"),
            tags: 3,
        },
        Row {
            case: "lines no index can address",
            // A record whose lines are of uneven width is still a FASTA and is still
            // imported, but no `.fai` can address it — so this reference holds no index
            // file, and the delete must reclaim it just the same.
            key: "genomes/uneven.fasta",
            fasta: ">chr1\nACGTACGTAC\nACG\nACGTACGTAC\n".to_string(),
            description: Some("uneven lines"),
            tags: 1,
        },
        Row {
            case: "a genome of many records",
            key: "genomes/many-records.fasta",
            fasta: (0..64)
                .map(|n| format!(">contig_{n}\n{}\n", "ACGT".repeat(15)))
                .collect::<String>(),
            description: None,
            tags: 2,
        },
    ]
}

/// One emulator with this service and the object store mounted on one engine, holding the
/// bucket the genomes below are staged in.
async fn emulator_with_bucket() -> Emulator {
    let emulator = Emulator::new();
    emulator
        .s3()
        .create_bucket()
        .bucket(BUCKET)
        .send()
        .await
        .expect("the object store takes the bucket");
    emulator
}

/// Stage one genome at `key`, through Amazon S3's own API.
async fn stage(emulator: &Emulator, key: &str, content: &[u8]) {
    emulator
        .s3()
        .put_object()
        .bucket(BUCKET)
        .key(key)
        .body(content.to_vec().into())
        .send()
        .await
        .expect("the object store takes the object");
}

/// `POST /referencestore` — `CreateReferenceStore`, answering the store's id.
async fn create_reference_store(emulator: &Emulator, name: &str) -> String {
    let (status, body) = emulator
        .call("POST", "/referencestore", Some(&json!({ "name": name })))
        .await;
    assert_eq!(
        status, 200,
        "case {name:?}: expected 200 from CreateReferenceStore, got {body:?}"
    );
    body.get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {name:?}: the create reported no id, got {body:?}"))
        .to_string()
}

/// `GET /referencestore/{store}/reference/{id}/metadata` — `GetReferenceMetadata`.
async fn reference_metadata(emulator: &Emulator, store: &str, id: &str) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!("/referencestore/{store}/reference/{id}/metadata"),
            None,
        )
        .await
}

/// `DELETE /referencestore/{store}/reference/{id}` — `DeleteReference`.
async fn delete_reference(emulator: &Emulator, store: &str, id: &str) -> (u16, Value) {
    emulator
        .call(
            "DELETE",
            &format!("/referencestore/{store}/reference/{id}"),
            None,
        )
        .await
}

/// `GET /referencestore/{store}/reference/{id}?partNumber=1` — `GetReference`, the DATA
/// read of the reference's default file.
///
/// Its success carries the file's bytes as an `@httpPayload` blob rather than a document,
/// which the harness's JSON `call` cannot express, so the raw body is read off the router
/// and only a refusal is parsed — with `x-amzn-errortype` folded in the way `call` does.
async fn get_reference_part(emulator: &Emulator, store: &str, id: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!(
            "/referencestore/{store}/reference/{id}?partNumber=1"
        ))
        .header("host", format!("omics.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDOMICSTEST/20260101/{REGION}/omics/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed test request");
    let response = emulator.router().dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body().to_vec();
    let mut parsed: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
    if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
        map.entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    (status, parsed)
}

/// Stage and import `rows` into `store` with ONE import job, answering the reference id each
/// row became in the order the rows were given.
///
/// The job's terminal status is owed to the clock, so the CONDITION is polled: a fast
/// machine never waits and a loaded one still settles.
async fn imported_references(emulator: &Emulator, store: &str, rows: &[Row]) -> Vec<String> {
    for row in rows {
        stage(emulator, row.key, row.fasta.as_bytes()).await;
    }
    let sources: Vec<Value> = rows.iter().map(Row::source).collect();
    let (status, body) = emulator
        .call(
            "POST",
            &format!("/referencestore/{store}/importjob"),
            Some(&json!({ "roleArn": ROLE_ARN, "sources": sources })),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected 200 from StartReferenceImportJob, got {body:?}"
    );
    let job = body
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the start reported no job id, got {body:?}"))
        .to_string();

    let deadline = Instant::now() + POLL_DEADLINE;
    let settled = loop {
        let (status, body) = emulator
            .call(
                "GET",
                &format!("/referencestore/{store}/importjob/{job}"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "expected 200 from GetReferenceImportJob, got {body:?}"
        );
        let reported = body.get("status").and_then(Value::as_str).unwrap_or_default();
        if TERMINAL_JOB_STATUSES.contains(&reported) {
            break body;
        }
        assert!(
            Instant::now() < deadline,
            "expected the import job to reach a terminal status within {POLL_DEADLINE:?}, \
             last read {body:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    };
    assert_eq!(
        settled.get("status").and_then(Value::as_str),
        Some("COMPLETED"),
        "expected every staged genome to import, got {settled:?}"
    );

    let entries = settled
        .get("sources")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("the job reported no sources, got {settled:?}"))
        .clone();
    assert_eq!(
        entries.len(),
        rows.len(),
        "expected one source entry per row, got {entries:?}"
    );
    rows.iter()
        .zip(&entries)
        .map(|(row, entry)| {
            entry
                .get("referenceId")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: an imported source must name the reference it became, got \
                         {entry:?}",
                        row.case
                    )
                })
                .to_string()
        })
        .collect()
}

/// The ARN the service reports for a reference, read back through its own metadata.
async fn reference_arn(emulator: &Emulator, case: &str, store: &str, id: &str) -> String {
    let (status, body) = reference_metadata(emulator, store, id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetReferenceMetadata, got {body:?}"
    );
    body.get("arn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the metadata reported no arn, got {body:?}"))
        .to_string()
}

/// Assert a refusal is the modelled reference 404, carrying the service's own wording for
/// it.
fn assert_reference_not_found(case: &str, operation: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 404,
        "case {case:?}: expected 404 from {operation}, got {body:?}"
    );
    assert_eq!(
        error_code(body),
        "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException from {operation}, got {body:?}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(REFERENCE_NOT_FOUND_MESSAGE),
        "case {case:?}: expected the service's own wording from {operation}, got {body:?}"
    );
}

/// Form one read set in `sequence_store` aligned against `reference_arn`, and answer its id.
///
/// An aligned source format is the one HealthOmics needs a reference genome for, so the
/// upload that forms this read set is the one that names a reference.
async fn form_aligned_read_set(
    emulator: &Emulator,
    case: &str,
    sequence_store: &str,
    reference_arn: &str,
) -> String {
    let request = json!({
        "name": format!("readset-{case}"),
        "sourceFileType": "CRAM",
        "subjectId": "subject-aligned",
        "sampleId": "sample-aligned",
        "referenceArn": reference_arn,
    });
    let (status, body) = create_upload(emulator.router(), sequence_store, &request).await;
    let upload = created_upload_id(case, status, &body);
    let listed = upload_all(
        emulator.router(),
        case,
        sequence_store,
        &upload,
        &[("SOURCE1", 1, b"CRAM\x03\x00aligned-reads".to_vec())],
    )
    .await;
    let (status, body) = complete_upload(
        emulator.router(),
        sequence_store,
        &upload,
        &parts_list(&listed),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from CompleteMultipartReadSetUpload, got {body:?}"
    );
    body.get("readSetId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the completion reported no readSetId, got {body:?}"))
        .to_string()
}

#[tokio::test]
async fn a_deleted_reference_and_the_files_it_held_are_reclaimed() {
    let emulator = emulator_with_bucket().await;
    let table = rows();
    let store = create_reference_store(&emulator, "the store under test").await;
    let ids = imported_references(&emulator, &store, &table).await;

    // A bystander reference in ANOTHER store, imported from a genome of its own: every row
    // below must leave it exactly as it was — a delete retires ONE reference.
    let elsewhere = create_reference_store(&emulator, "the bystander store").await;
    let bystander_rows = vec![Row {
        case: "the bystander",
        key: "genomes/bystander.fasta",
        fasta: ">chrB\nACGTACGTAC\n".to_string(),
        description: None,
        tags: 1,
    }];
    let bystander = imported_references(&emulator, &elsewhere, &bystander_rows)
        .await
        .remove(0);

    for (index, row) in table.iter().enumerate() {
        let case = row.case;
        let id = &ids[index];

        // Before the delete the reference is there, files and all.
        let (status, body) = reference_metadata(&emulator, &store, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the reference must read back before the delete, got {body:?}"
        );
        let (status, body) = get_reference_part(&emulator, &store, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the reference's file must read before the delete, got {status} \
             {body:?}"
        );

        let (status, body) = delete_reference(&emulator, &store, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from DeleteReference, got {body:?}"
        );
        assert_eq!(
            body,
            json!({}),
            "case {case:?}: DeleteReference models no response members, got {body:?}"
        );

        // Every implemented reader of the pair now answers the refusal the reference's
        // absence calls for: the metadata and the bytes went with the record.
        let (status, body) = reference_metadata(&emulator, &store, id).await;
        assert_reference_not_found(case, "GetReferenceMetadata", status, &body);
        let (status, body) = get_reference_part(&emulator, &store, id).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404 from GetReference after the delete, got {status} \
             {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException from GetReference, got {body:?}"
        );

        // Deleting it again names a pair the registry no longer holds: the same 404.
        let (status, body) = delete_reference(&emulator, &store, id).await;
        assert_reference_not_found(
            &format!("{case}, deleted twice"),
            "DeleteReference",
            status,
            &body,
        );

        // The rows this loop has not reached yet, and the bystander in the other store, are
        // untouched.
        for (other, other_id) in table.iter().zip(&ids).skip(index + 1) {
            let (status, body) = reference_metadata(&emulator, &store, other_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the delete must leave {:?} alone, got {body:?}",
                other.case
            );
        }
        let (status, body) = reference_metadata(&emulator, &elsewhere, &bystander).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the bystander reference must still read back, got {body:?}"
        );
    }
}

#[tokio::test]
async fn deleting_a_reference_the_registry_does_not_hold_is_not_found() {
    let emulator = emulator_with_bucket().await;
    let store = create_reference_store(&emulator, "the only store").await;
    let table = vec![Row {
        case: "the one real reference",
        key: "genomes/real.fasta",
        fasta: ">chr1\nACGTACGT\n".to_string(),
        description: None,
        tags: 0,
    }];
    let held = imported_references(&emulator, &store, &table).await.remove(0);

    // A reference of the same shape held by ANOTHER store: a reference belongs to the store
    // that holds it, so its id names nothing under this one.
    let elsewhere = create_reference_store(&emulator, "another store").await;
    let other_table = vec![Row {
        case: "a reference of another store",
        key: "genomes/other.fasta",
        fasta: ">chrO\nACGTACGT\n".to_string(),
        description: None,
        tags: 0,
    }];
    let held_elsewhere = imported_references(&emulator, &elsewhere, &other_table)
        .await
        .remove(0);

    // The rule generalises over the id's width and value, across the whole modelled
    // `ReferenceId` length (10..36): anything the named store holds no reference under is
    // not found, however it is shaped — including an id another kind of record really
    // carries, and one a different store's reference carries.
    let (min, max) = ID_WIDTH;
    let unheld = [
        "0".repeat(min),
        "9".repeat(min),
        "1234567890".to_string(),
        "1".repeat(max),
        "9".repeat(max),
        store.clone(),
        held_elsewhere.clone(),
    ];
    for id in &unheld {
        assert_ne!(
            id, &held,
            "the fixture must not collide with the real reference id"
        );
        let (status, body) = delete_reference(&emulator, &store, id).await;
        assert_reference_not_found(id, "DeleteReference", status, &body);
    }

    // A store the registry does not hold is refused for the store it names, before any
    // reference of it is resolved — the reference id below is a real one.
    for unheld_store in ["0".repeat(min), "9".repeat(max), "1234512345".to_string()] {
        assert_ne!(
            unheld_store, store,
            "the fixture must not collide with the real store id"
        );
        let (status, body) = delete_reference(&emulator, &unheld_store, &held).await;
        assert_eq!(
            status, 404,
            "case {unheld_store:?}: expected 404 from DeleteReference, got {body:?}"
        );
        assert_eq!(
            body.get("message").and_then(Value::as_str),
            Some(REFERENCE_STORE_NOT_FOUND_MESSAGE),
            "case {unheld_store:?}: expected the store's own wording, got {body:?}"
        );
    }

    // A refused delete retired nothing: both real references are still there.
    let (status, body) = reference_metadata(&emulator, &store, &held).await;
    assert_eq!(
        status, 200,
        "a refused delete must leave the reference it did not name, got {body:?}"
    );
    let (status, body) = reference_metadata(&emulator, &elsewhere, &held_elsewhere).await;
    assert_eq!(
        status, 200,
        "a refused delete must leave another store's reference, got {body:?}"
    );
}

#[tokio::test]
async fn a_reference_a_read_set_is_aligned_against_cannot_be_deleted() {
    let emulator = emulator_with_bucket().await;
    let store = create_reference_store(&emulator, "a store of aligned genomes").await;
    let table = vec![
        Row {
            case: "aligned against",
            key: "genomes/aligned.fasta",
            fasta: ">chr1\nACGTACGTAC\n".to_string(),
            description: None,
            tags: 0,
        },
        Row {
            case: "nothing aligned against",
            key: "genomes/unaligned.fasta",
            fasta: ">chr2\nTTTTTTTT\n".to_string(),
            description: None,
            tags: 0,
        },
    ];
    let ids = imported_references(&emulator, &store, &table).await;
    let (depended_on, free) = (&ids[0], &ids[1]);
    let arn = reference_arn(&emulator, "aligned against", &store, depended_on).await;

    let sequence_store = create_sequence_store(emulator.router(), "aligned read sets").await;
    let read_set = form_aligned_read_set(&emulator, "aligned", &sequence_store, &arn).await;

    // The read set hangs off the genome it was aligned against, so the delete is refused.
    let (status, body) = delete_reference(&emulator, &store, depended_on).await;
    assert_eq!(
        status, 409,
        "case \"aligned against\": expected 409 from DeleteReference, got {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ConflictException",
        "case \"aligned against\": expected ConflictException, got {body:?}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(RESOURCE_HAS_DEPENDENTS_MESSAGE),
        "case \"aligned against\": expected the service's own wording, got {body:?}"
    );

    // A refused delete retired nothing.
    let (status, body) = reference_metadata(&emulator, &store, depended_on).await;
    assert_eq!(
        status, 200,
        "case \"aligned against\": a refused delete must leave the reference, got {body:?}"
    );

    // The refusal is about THAT genome's dependents, not about the existence of read sets:
    // the reference nothing is aligned against goes.
    let (status, body) = delete_reference(&emulator, &store, free).await;
    assert_eq!(
        status, 200,
        "case \"nothing aligned against\": expected 200 from DeleteReference, got {body:?}"
    );

    // Once the read set is deleted the genome has no dependents left, so the very same
    // delete is served.
    let (status, body) = emulator
        .call(
            "POST",
            &format!("/sequencestore/{sequence_store}/readset/batch/delete"),
            Some(&json!({ "ids": [read_set] })),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected 200 from BatchDeleteReadSet, got {body:?}"
    );
    let (status, body) = delete_reference(&emulator, &store, depended_on).await;
    assert_eq!(
        status, 200,
        "case \"aligned against\": expected 200 from DeleteReference once the read set is \
         gone, got {body:?}"
    );
    let (status, body) = reference_metadata(&emulator, &store, depended_on).await;
    assert_reference_not_found("aligned against", "GetReferenceMetadata", status, &body);
}
