// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of an ingestion job that reads its entities out of an Amazon S3
//! OBJECT rather than out of an inline payload.
//!
//! RULE. An ingestion job ingests what its `inputConfiguration` describes, whichever of the
//! member's two arms carried it: the `inlinePayload` union in the request, or the
//! `s3Object` the job reads that same payload out of. So once an S3-sourced `UPSERT` job has
//! completed, every entity its document describes is resolvable through
//! `GetDataAutomationLibraryEntity` and enumerated by `ListDataAutomationLibraryEntities`, an
//! S3-sourced `DELETE` takes the ids its document names out, and the library reports the
//! entity type such a job populated. A job whose source this service could NOT read as that
//! payload ingests nothing: it reaches `FAILED` carrying the `errorType` and `errorMessage`
//! saying why, rather than reporting a success that left the library unchanged, and gives the
//! library no entity type either.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed-looking request — against this service and Amazon S3 mounted on ONE shared engine,
//! the way the assembled emulator runs them, so routing, HTTP binding, the constraint walk,
//! the handler, its in-process read of the object and response serialization are all
//! exercised, exactly as an AWS SDK `bedrock-data-automation` client would. The source
//! objects are staged through S3's own front door, so what a job reads is what the object
//! store really holds.
//!
//! The suites are TABLE-driven along what the rule generalises over: how many entries the
//! document carries (one, several, the ceiling the modelled `UpsertEntitiesInfo` states),
//! whether an entry names an `entityId` or leaves the service to mint one, the language, the
//! description, how many phrases and whether a phrase carries a display form, the arm the
//! document carries, and the ways a document can fail to describe a payload at all.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::state;
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{encode_label, error_code, string_at};

/// The Region every case signs for, and the Region the staged bucket is created in.
const REGION: &str = "us-east-1";

/// The bucket every source object and output prefix of this suite lives in.
const BUCKET: &str = "bda-ingestion-source";

/// How long a case waits for the condition it polls for: the ingestion a submission owes
/// falls due a span after the call, and this budget is deliberately far wider than that span,
/// so a loaded host only makes the loop go round more often.
const POLL_DEADLINE: Duration = Duration::from_secs(120);

/// How long the poll loop parks between looks. The runtime this workspace enables carries no
/// timer, so the test thread parks; a test may wait for a due instant, a handler may not.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// This service AND Amazon S3 over one shared engine, with the bucket every location names
/// created through S3's own front door.
async fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    let status = s3_put(&router, BUCKET.to_string(), Bytes::new()).await;
    assert_eq!(
        status, 200,
        "creating the bucket {BUCKET:?}: expected CreateBucket 200, got {status}"
    );
    router
}

/// One `PUT` against the emulator's S3 front door at the path `path` addresses: the bucket
/// alone is `CreateBucket`, a key under it is `PutObject`.
async fn s3_put(router: &MultiServiceRouter, path: String, body: Bytes) -> u16 {
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("https://s3.{REGION}.amazonaws.com/{path}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTKEY/20240101/{REGION}/s3/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(body)
        .expect("a valid S3 request");
    router.dispatch(request).await.status().as_u16()
}

/// Stage `bytes` as the object `key` of [`BUCKET`] and answer the `s3://` URI naming it.
async fn stage(router: &MultiServiceRouter, key: &str, bytes: Vec<u8>) -> String {
    let status = s3_put(router, format!("{BUCKET}/{key}"), Bytes::from(bytes)).await;
    assert_eq!(
        status, 200,
        "staging {key:?} in {BUCKET:?}: expected PutObject 200, got {status}"
    );
    format!("s3://{BUCKET}/{key}")
}

/// One request against this service's `restJson1` wire.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "bedrock-data-automation.amazonaws.com")
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTKEY/20240101/{REGION}/bedrock/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(body).expect("serializable body"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let decoded = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, decoded)
}

/// `CreateDataAutomationLibrary`; returns the `libraryArn` it minted.
async fn create_library(router: &MultiServiceRouter, name: &str) -> String {
    let (status, payload) = call(
        router,
        "PUT",
        "/data-automation-libraries/",
        &json!({ "libraryName": name }),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {name:?}: expected CreateDataAutomationLibrary 201, got {status} with {payload:?}"
    );
    string_at(&payload, "libraryArn", name)
}

/// The ingestion-job collection path of one library.
fn jobs_uri(library_arn: &str) -> String {
    format!(
        "/data-automation-libraries/{}/library-ingestion-jobs/",
        encode_label(library_arn)
    )
}

/// `InvokeDataAutomationLibraryIngestionJob` reading the object `s3_uri` names; returns the
/// `jobArn` it minted.
async fn submit(
    router: &MultiServiceRouter,
    library_arn: &str,
    entity_type: &str,
    operation_type: &str,
    s3_uri: &str,
    case: &str,
) -> String {
    let body = json!({
        "entityType": entity_type,
        "operationType": operation_type,
        "inputConfiguration": { "s3Object": { "s3Uri": s3_uri } },
        "outputConfiguration": { "s3Uri": format!("s3://{BUCKET}/output/") },
    });
    let (status, payload) = call(router, "PUT", &jobs_uri(library_arn), &body).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected InvokeDataAutomationLibraryIngestionJob 201, got {status} with \
         {payload:?}"
    );
    string_at(&payload, "jobArn", case)
}

/// `GetDataAutomationLibraryEntity`.
async fn get_entity(
    router: &MultiServiceRouter,
    library_arn: &str,
    entity_type: &str,
    entity_id: &str,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!(
            "/data-automation-libraries/{}/entityType/{}/entities/{}",
            encode_label(library_arn),
            encode_label(entity_type),
            encode_label(entity_id)
        ),
        &json!({}),
    )
    .await
}

/// `ListDataAutomationLibraryEntities`, whole page.
async fn list_entities(
    router: &MultiServiceRouter,
    library_arn: &str,
    entity_type: &str,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!(
            "/data-automation-libraries/{}/entityType/{}/entities/",
            encode_label(library_arn),
            encode_label(entity_type)
        ),
        &json!({}),
    )
    .await
}

/// The `entityId`s a listing served, in the order it served them.
fn listed_ids(payload: &Value, case: &str) -> Vec<String> {
    payload
        .get("entities")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no entities array in {payload:?}"))
        .iter()
        .map(|item| {
            let summary = item
                .get("vocabulary")
                .unwrap_or_else(|| panic!("case {case:?}: no vocabulary summary in {item:?}"));
            string_at(summary, "entityId", case)
        })
        .collect()
}

/// Look at the whole listing until it holds exactly `want` entities, or the generous
/// [`POLL_DEADLINE`] passes.
///
/// The ingestion a submission owes falls due a span after the call, so what a case waits for
/// is the CONDITION (the listing holds what the ingestion left) rather than a length of time.
async fn poll_listing(
    router: &MultiServiceRouter,
    library_arn: &str,
    entity_type: &str,
    want: usize,
    case: &str,
) -> Vec<String> {
    let started = Instant::now();
    let mut last = (0u16, Value::Null);
    while started.elapsed() < POLL_DEADLINE {
        let answer = list_entities(router, library_arn, entity_type).await;
        if answer.0 == 200 && listed_ids(&answer.1, case).len() == want {
            return listed_ids(&answer.1, case);
        }
        last = answer;
        std::thread::sleep(POLL_INTERVAL);
    }
    panic!("case {case:?}: the listing never held {want} entity/entities; last was {last:?}")
}

/// Read one ingestion job until it has left `IN_PROGRESS`, or the generous [`POLL_DEADLINE`]
/// passes; answers the `job` the read reported.
async fn poll_job(
    router: &MultiServiceRouter,
    library_arn: &str,
    job_arn: &str,
    case: &str,
) -> Value {
    let uri = format!(
        "/data-automation-libraries/{}/library-ingestion-jobs/{}",
        encode_label(library_arn),
        encode_label(job_arn)
    );
    let started = Instant::now();
    let mut last = (0u16, Value::Null);
    while started.elapsed() < POLL_DEADLINE {
        let (status, payload) = call(router, "POST", &uri, &json!({})).await;
        if let Some(job) = payload.get("job") {
            if status == 200
                && string_at(job, "jobStatus", case)
                    != state::library_ingestion::INGESTION_JOB_IN_PROGRESS
            {
                return job.clone();
            }
        }
        last = (status, payload);
        std::thread::sleep(POLL_INTERVAL);
    }
    panic!("case {case:?}: the job never settled; last answer was {last:?}")
}

/// One upsert entry, as a source document spells it.
fn entry(
    entity_id: Option<&str>,
    language: &str,
    description: Option<&str>,
    phrases: &[(&str, Option<&str>)],
) -> Value {
    let spelled: Vec<Value> = phrases
        .iter()
        .map(|(text, display)| match display {
            Some(display) => json!({ "text": text, "displayAsText": display }),
            None => json!({ "text": text }),
        })
        .collect();
    let mut info = json!({ "language": language, "phrases": spelled });
    if let Some(entity_id) = entity_id {
        info["entityId"] = json!(entity_id);
    }
    if let Some(description) = description {
        info["description"] = json!(description);
    }
    json!({ "vocabulary": info })
}

/// An upsert source document carrying `entries`.
fn upsert_document(entries: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({ "upsertEntitiesInfo": entries })).expect("a serializable document")
}

/// A delete source document naming `entity_ids`.
fn delete_document(entity_ids: &[&str]) -> Vec<u8> {
    serde_json::to_vec(&json!({ "deleteEntitiesInfo": { "entityIds": entity_ids } }))
        .expect("a serializable document")
}

/// The `vocabulary` member of an answered `entity` union.
fn vocabulary(answer: &Value, case: &str) -> Value {
    answer
        .get("entity")
        .and_then(|entity| entity.get("vocabulary"))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no entity.vocabulary in {answer:?}"))
}

/// One row of the upsert table: the case, the document's entries, and what each entry it
/// describes must read back as — (entityId or `None` for an id the service mints, language,
/// description, how many phrases).
type UpsertRow = (
    &'static str,
    Vec<Value>,
    Vec<(Option<&'static str>, &'static str, Option<&'static str>, usize)>,
);

/// RULE: once an S3-sourced UPSERT job has completed, every entity the object it read
/// describes is resolvable and enumerated — with the members that document carried.
///
/// The rows differ along how many entries the document carries (one, several, the ceiling the
/// modelled `UpsertEntitiesInfo` states), whether an entry names an `entityId`, the language,
/// the description, how many phrases and whether a phrase carries a display form. Every
/// submission is made FIRST and the cases then wait for the condition each is owed, so the
/// whole suite waits once rather than once per row.
#[tokio::test]
async fn an_s3_sourced_upsert_puts_the_document_s_entities_in_the_library() {
    let router = emulator().await;
    let rows: Vec<UpsertRow> = vec![
        (
            "one entry naming its entityId",
            vec![entry(
                Some("vocab-1"),
                "EN",
                None,
                &[("mockingbird", None)],
            )],
            vec![(Some("vocab-1"), "EN", None, 1)],
        ),
        (
            "several entries, with descriptions, display forms and other languages",
            vec![
                entry(
                    Some("vocab_de"),
                    "DE",
                    Some("ein Vogel"),
                    &[("nachtigall", Some("Nachtigall")), ("amsel", None)],
                ),
                entry(
                    Some("VOCAB-FR-2"),
                    "FR",
                    Some("un oiseau"),
                    &[("rossignol", Some("Rossignol"))],
                ),
                entry(
                    Some("vocab-hk"),
                    "HK",
                    None,
                    &[("a", None), ("b", None), ("c", None)],
                ),
            ],
            vec![
                (Some("vocab_de"), "DE", Some("ein Vogel"), 2),
                (Some("VOCAB-FR-2"), "FR", Some("un oiseau"), 1),
                (Some("vocab-hk"), "HK", None, 3),
            ],
        ),
        (
            "an entry naming no entityId, so the service mints one",
            vec![entry(None, "ES", Some("un pajaro"), &[("ruisenor", None)])],
            vec![(None, "ES", Some("un pajaro"), 1)],
        ),
        (
            "a document at the ceiling of the modelled entry count",
            (0..10)
                .map(|index| {
                    let id: &'static str = ENTRY_IDS[index];
                    entry(Some(id), "IT", None, &[("usignolo", None)])
                })
                .collect(),
            ENTRY_IDS
                .iter()
                .map(|id| (Some(*id), "IT", None, 1))
                .collect(),
        ),
    ];

    // Submit every row's job first: each is owed its completion a span after its own call.
    let mut submitted: Vec<(&str, String, Vec<_>, String)> = Vec::new();
    for (index, (case, entries, expected)) in rows.into_iter().enumerate() {
        let library = create_library(&router, &format!("s3_upsert_library_{index}")).await;
        let s3_uri = stage(
            &router,
            &format!("documents/upsert-{index}.json"),
            upsert_document(entries),
        )
        .await;
        let job_arn = submit(&router, &library, "VOCABULARY", "UPSERT", &s3_uri, case).await;
        submitted.push((case, library, expected, job_arn));
    }

    for (case, library, expected, job_arn) in submitted {
        // The job reports the success it really is: it ingested what its source described.
        let job = poll_job(&router, &library, &job_arn, case).await;
        assert_eq!(
            string_at(&job, "jobStatus", case),
            state::library_ingestion::INGESTION_JOB_COMPLETED,
            "case {case:?}: expected the completed status, got {job:?}"
        );
        assert!(
            job.get("errorType").is_none() && job.get("errorMessage").is_none(),
            "case {case:?}: a job that ingested its payload reports no error, got {job:?}"
        );

        let listed = poll_listing(&router, &library, "VOCABULARY", expected.len(), case).await;
        for (position, (entity_id, language, description, phrases)) in
            expected.iter().enumerate()
        {
            // An entry that named an id is addressed by it; one that named none is addressed
            // by the id the service minted, which the listing is what reports.
            let entity_id = match entity_id {
                Some(named) => {
                    assert!(
                        listed.iter().any(|id| id == named),
                        "case {case:?}: expected {named:?} among the listed ids, got {listed:?}"
                    );
                    (*named).to_string()
                }
                None => {
                    let minted = listed
                        .get(position)
                        .unwrap_or_else(|| panic!("case {case:?}: no id at {position} in {listed:?}"));
                    assert!(
                        !minted.is_empty()
                            && minted.chars().count() <= 128
                            && minted
                                .chars()
                                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
                        "case {case:?}: the minted id {minted:?} must satisfy the modelled \
                         EntityId constraints"
                    );
                    minted.clone()
                }
            };
            let (status, answer) = get_entity(&router, &library, "VOCABULARY", &entity_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the read of {entity_id:?} to answer 200, got {status} \
                 with {answer:?}"
            );
            let reported = vocabulary(&answer, case);
            assert_eq!(
                reported.get("language").and_then(Value::as_str),
                Some(*language),
                "case {case:?}: expected the document's language for {entity_id:?}, got \
                 {reported:?}"
            );
            assert_eq!(
                reported.get("description").and_then(Value::as_str),
                *description,
                "case {case:?}: expected the document's description for {entity_id:?}, got \
                 {reported:?}"
            );
            assert_eq!(
                reported
                    .get("phrases")
                    .and_then(Value::as_array)
                    .map(Vec::len),
                Some(*phrases),
                "case {case:?}: expected {phrases} phrase(s) for {entity_id:?}, got {reported:?}"
            );
        }
    }
}

/// The ids the ceiling-sized document above names, one per entry the modelled
/// `UpsertEntitiesInfo` admits (`@length(min: 1, max: 10)`).
const ENTRY_IDS: [&str; 10] = [
    "bulk-0", "bulk-1", "bulk-2", "bulk-3", "bulk-4", "bulk-5", "bulk-6", "bulk-7", "bulk-8",
    "bulk-9",
];

/// RULE: an S3-sourced DELETE job takes the ids its document names out of the library, and
/// leaves every other entity of the pair alone — the same fold an inline delete applies.
#[tokio::test]
async fn an_s3_sourced_delete_takes_the_document_s_ids_out() {
    let router = emulator().await;
    let library = create_library(&router, "s3_delete_library").await;
    let upsert = stage(
        &router,
        "documents/delete-fixture.json",
        upsert_document(vec![
            entry(Some("kept-1"), "EN", None, &[("kingfisher", None)]),
            entry(Some("removed-1"), "EN", None, &[("mockingbird", None)]),
        ]),
    )
    .await;
    submit(
        &router,
        &library,
        "VOCABULARY",
        "UPSERT",
        &upsert,
        "the upsert the delete acts on",
    )
    .await;
    let held = poll_listing(
        &router,
        &library,
        "VOCABULARY",
        2,
        "the upsert the delete acts on",
    )
    .await;
    assert_eq!(
        held,
        vec!["kept-1".to_string(), "removed-1".to_string()],
        "case \"the upsert the delete acts on\": expected both ingested entities, got {held:?}"
    );

    let delete = stage(
        &router,
        "documents/delete.json",
        delete_document(&["removed-1"]),
    )
    .await;
    let job_arn = submit(
        &router,
        &library,
        "VOCABULARY",
        "DELETE",
        &delete,
        "the delete",
    )
    .await;
    let job = poll_job(&router, &library, &job_arn, "the delete").await;
    assert_eq!(
        string_at(&job, "jobStatus", "the delete"),
        state::library_ingestion::INGESTION_JOB_COMPLETED,
        "case \"the delete\": expected the completed status, got {job:?}"
    );
    let left = poll_listing(&router, &library, "VOCABULARY", 1, "the delete").await;
    assert_eq!(
        left,
        vec!["kept-1".to_string()],
        "case \"the delete\": expected only the entity it did not name, got {left:?}"
    );
    let (status, answer) = get_entity(&router, &library, "VOCABULARY", "removed-1").await;
    assert_eq!(
        status, 404,
        "case \"the delete\": expected the removed entity to resolve to nothing, got {status} \
         with {answer:?}"
    );
    assert_eq!(
        (
            error_code(&answer),
            answer.get("message").and_then(Value::as_str)
        ),
        (
            "ResourceNotFoundException".to_string(),
            Some(state::library_entities::ENTITY_NOT_FOUND_MESSAGE)
        ),
        "case \"the delete\": expected this service's sentence for an unresolved entity, got \
         {answer:?}"
    );
}

/// One row of the failing table: the case, the bytes staged as the source, and the
/// `operationType` the job submits.
type FailingRow = (&'static str, Vec<u8>, &'static str);

/// RULE: a job whose source this service could not read as a payload ingests nothing, so it
/// reaches `FAILED` carrying the `errorType` and `errorMessage` saying why — never the
/// completed status — and gives its library no entity type, there being nowhere to resolve an
/// entity of it.
///
/// The rows differ along HOW the source fails to describe a payload: bytes that are no JSON
/// document, a document carrying neither arm of the modelled union, a document whose entries
/// are outside the constraints their modelled members carry, and a document carrying the arm
/// the job's `operationType` does not perform.
#[tokio::test]
async fn a_job_whose_source_describes_no_payload_fails_and_ingests_nothing() {
    let router = emulator().await;
    let rows: Vec<FailingRow> = vec![
        (
            "bytes that are no JSON document",
            b"these are not entities".to_vec(),
            "UPSERT",
        ),
        (
            "a document carrying neither arm of the modelled union",
            serde_json::to_vec(&json!({ "entities": [] })).expect("a serializable document"),
            "UPSERT",
        ),
        (
            "a document whose entry names a language the model does not admit",
            upsert_document(vec![entry(
                Some("vocab-1"),
                "ZZ",
                None,
                &[("mockingbird", None)],
            )]),
            "UPSERT",
        ),
        (
            "an upsert document read by a delete job",
            upsert_document(vec![entry(
                Some("vocab-1"),
                "EN",
                None,
                &[("mockingbird", None)],
            )]),
            "DELETE",
        ),
    ];

    // Submitted first, for the same reason as the upsert table: one wait, not one per row.
    let mut submitted: Vec<(&str, String, String)> = Vec::new();
    for (index, (case, bytes, operation_type)) in rows.into_iter().enumerate() {
        let library = create_library(&router, &format!("s3_failing_library_{index}")).await;
        let s3_uri = stage(&router, &format!("documents/failing-{index}"), bytes).await;
        // The type is one a created library does NOT already hold, so whether the submission
        // gave the library a type is observable.
        let job_arn = submit(
            &router,
            &library,
            "RECOGNIZED_PERSON",
            operation_type,
            &s3_uri,
            case,
        )
        .await;
        submitted.push((case, library, job_arn));
    }

    for (case, library, job_arn) in submitted {
        let job = poll_job(&router, &library, &job_arn, case).await;
        assert_eq!(
            string_at(&job, "jobStatus", case),
            state::library_ingestion::INGESTION_JOB_FAILED,
            "case {case:?}: expected the failed status, got {job:?}"
        );
        assert_eq!(
            job.get("errorType").and_then(Value::as_str),
            Some(state::ingested_payload::INVALID_SOURCE_ERROR_TYPE),
            "case {case:?}: expected the error type of a source describing no payload, got \
             {job:?}"
        );
        let message = job
            .get("errorMessage")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: no errorMessage in {job:?}"));
        assert!(
            message.starts_with(state::ingested_payload::INVALID_SOURCE_MESSAGE),
            "case {case:?}: expected the sentence for a source describing no payload, got \
             {message:?}"
        );

        // Nothing was ingested: the pair holds no entity, and the library was given no type
        // to resolve one under.
        let (status, listing) = list_entities(&router, &library, "RECOGNIZED_PERSON").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listing to answer 200, got {status} with {listing:?}"
        );
        assert!(
            listed_ids(&listing, case).is_empty(),
            "case {case:?}: expected no entity ingested, got {listing:?}"
        );
        let (status, payload) = call(
            &router,
            "POST",
            &format!("/data-automation-libraries/{}/", encode_label(&library)),
            &json!({}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetDataAutomationLibrary 200, got {status} with {payload:?}"
        );
        let reported: Vec<String> = payload
            .get("library")
            .and_then(|library| library.get("entityTypes"))
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: no entityTypes in {payload:?}"))
            .iter()
            .map(|info| string_at(info, "entityType", case))
            .collect();
        assert_eq!(
            reported,
            vec![state::library_entity_types::PROVISIONED_ENTITY_TYPE.to_string()],
            "case {case:?}: expected only the provisioned type, got {reported:?}"
        );
    }
}
