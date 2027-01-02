// SPDX-License-Identifier: CC0-1.0

//! What `InvokeDataAutomationLibraryIngestionJob` ADMITS, before it mints anything: the two
//! pre-conditions a submission has to satisfy beyond being well formed.
//!
//! RULE. An `@idempotencyToken` is scoped to the REQUEST it was first spent on. Repeated with
//! the same parameters it answers about the job the first call accepted; repeated with
//! DIFFERENT parameters — in any member of the submission, the library it addresses included —
//! it is an input fault, refused `400` `ValidationException` with this service's fixed
//! sentence for it, and nothing of the refused submission is stored: the library keeps listing
//! only the jobs it accepted and the entities the refused payload named stay unresolvable.
//!
//! RULE. Ingestion is admitted only INTO a library that reads back `ACTIVE`. While a library's
//! accepted delete is still settling it reports the non-terminal status, and a new submission
//! against it is refused `409` `ConflictException` with the fixed sentence for that class,
//! again minting nothing; once the removal has settled the same submission resolves no library
//! at all, which is this service's `404` instead.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed-looking request — so routing, HTTP binding, constraint validation, the handler and
//! response serialization are all exercised, exactly as an AWS SDK `bedrock-data-automation`
//! client would. The tables' rows differ along WHICH member of the submission the second call
//! changed (the entity it upserts, the entity and operation types, the input's spelling, the
//! output location, the notification, the tags, the library addressed) and along the status the
//! library reads back — never over one recorded request.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::state;
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::state::ComAmazonawsBedrockdataautomationAmazonbedrockkeystonebuildtimeserviceState as ServiceState;
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{encode_label, error_code, string_at};

/// The region every case signs for.
const REGION: &str = "us-east-1";

/// How long a case is willing to wait for a transition the clock owes, looking again until the
/// condition holds. Generous, and asserted on the CONDITION rather than on the time taken.
const SETTLING_DEADLINE: Duration = Duration::from_secs(60);

/// How long to wait before looking again inside that deadline.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// A `clientToken` of the modelled form: `ClientToken` is `@length(33..256)` with
/// `@pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}$`.
const TOKEN: &str = "ingestionadmissiontoken0000000001";

/// The emulator under test, with a handle on the shared engine so a case can stage the
/// in-flight state a delete leaves and assert what the store HOLDS.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Dispatch one request and return its status and decoded JSON body.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "bedrock-data-automation.amazonaws.com")
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTKEY/20240101/{REGION}/bedrock/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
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

/// One library's own path, as every operation addressing a library binds it.
fn library_uri(library_arn: &str) -> String {
    format!(
        "/data-automation-libraries/{}/",
        encode_label(library_arn)
    )
}

/// The ingestion-job collection path of one library.
fn jobs_uri(library_arn: &str) -> String {
    format!(
        "/data-automation-libraries/{}/library-ingestion-jobs/",
        encode_label(library_arn)
    )
}

/// The entity path, per `GetDataAutomationLibraryEntity`'s modelled `@http`.
fn entity_uri(library_arn: &str, entity_type: &str, entity_id: &str) -> String {
    format!(
        "/data-automation-libraries/{}/entityType/{}/entities/{}",
        encode_label(library_arn),
        encode_label(entity_type),
        encode_label(entity_id)
    )
}

/// An `inputConfiguration` carrying the modelled `InlinePayload` union's upsert arm with one
/// vocabulary entity.
fn inline_upsert(entity_id: &str, phrase: &str) -> Value {
    json!({
        "inlinePayload": {
            "upsertEntitiesInfo": [{
                "vocabulary": {
                    "entityId": entity_id,
                    "language": "EN",
                    "phrases": [{ "text": phrase }],
                },
            }],
        },
    })
}

/// The submission every case starts from: the four required members, carrying the token.
fn accepted_submission() -> Value {
    json!({
        "clientToken": TOKEN,
        "entityType": "VOCABULARY",
        "operationType": "UPSERT",
        "inputConfiguration": inline_upsert("thermocouple", "thermocouple"),
        "outputConfiguration": { "s3Uri": "s3://bda-ingestion/output/" },
    })
}

/// `InvokeDataAutomationLibraryIngestionJob`.
async fn invoke(router: &MultiServiceRouter, library_arn: &str, body: &Value) -> (u16, Value) {
    call(router, "PUT", &jobs_uri(library_arn), body).await
}

/// A submission that must be accepted; returns the `jobArn` it answered.
async fn submit(router: &MultiServiceRouter, library_arn: &str, case: &str, body: &Value) -> String {
    let (status, payload) = invoke(router, library_arn, body).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected InvokeDataAutomationLibraryIngestionJob 201, got {status} with \
         {payload:?}"
    );
    string_at(&payload, "jobArn", case)
}

/// The `jobArn`s `ListDataAutomationLibraryIngestionJobs` enumerates for one library.
async fn listed_jobs(router: &MultiServiceRouter, library_arn: &str, case: &str) -> Vec<String> {
    let (status, payload) = call(router, "POST", &jobs_uri(library_arn), &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListDataAutomationLibraryIngestionJobs 200, got {status} with \
         {payload:?}"
    );
    payload
        .get("jobs")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no jobs list in {payload:?}"))
        .iter()
        .map(|item| string_at(item, "jobArn", case))
        .collect()
}

/// Require one answer to be the refusal `(status, code, message)` names.
fn assert_refused(case: &str, answer: &(u16, Value), status: u16, code: &str, message: &str) {
    assert_eq!(
        answer.0, status,
        "case {case:?}: expected HTTP {status}, got {} with {:?}",
        answer.0, answer.1
    );
    assert_eq!(
        error_code(&answer.1),
        code,
        "case {case:?}: expected a {code}, got {:?}",
        answer.1
    );
    assert_eq!(
        answer.1.get("message").and_then(Value::as_str),
        Some(message),
        "case {case:?}: expected {message:?}, got {:?}",
        answer.1
    );
}

/// RULE: a `clientToken` already spent on one submission answers about THAT submission's job
/// when it is repeated with the same parameters, and is refused when it is repeated with
/// different ones — whichever member of the request differs — storing nothing.
#[tokio::test]
async fn a_token_spent_on_one_submission_refuses_a_different_one() {
    let (router, _engine) = emulator();
    let library = create_library(&router, "ingestion-admission-library").await;
    let elsewhere = create_library(&router, "ingestion-admission-elsewhere").await;
    let accepted = accepted_submission();
    let first = submit(&router, &library, "the accepted submission", &accepted).await;

    // The identical request under the identical token is the retry the token exists for.
    let replay = submit(&router, &library, "an identical retry", &accepted).await;
    assert_eq!(
        replay, first,
        "case \"an identical retry\": expected the ARN the first call minted, got {replay:?}"
    );

    // (case, the submission the second call states) — each row repeats the spent token and
    // differs from the accepted submission in exactly ONE member of the request.
    let mut rows: Vec<(&str, Value)> = Vec::new();

    let mut other_entity = accepted.clone();
    other_entity["inputConfiguration"] = inline_upsert("pyrometer", "pyrometer");
    rows.push(("another entityId and phrases", other_entity));

    let mut more_phrases = accepted.clone();
    more_phrases["inputConfiguration"]["inlinePayload"]["upsertEntitiesInfo"][0]["vocabulary"]
        ["phrases"] = json!([{ "text": "thermocouple" }, { "text": "thermocouples" }]);
    rows.push(("one more phrase for the same entity", more_phrases));

    let mut described = accepted.clone();
    described["inputConfiguration"]["inlinePayload"]["upsertEntitiesInfo"][0]["vocabulary"]
        ["description"] = json!("a temperature probe");
    rows.push(("a description the accepted call omitted", described));

    // `EntityType` admits RECOGNIZED_PERSON beside VOCABULARY (`smithy-model/LOCAL-ADDITIONS.md`).
    let mut other_type = accepted.clone();
    other_type["entityType"] = json!("RECOGNIZED_PERSON");
    rows.push(("another entityType", other_type));

    // `LibraryIngestionJobOperationType` is `["DELETE", "UPSERT"]`, and the payload has to be
    // the arm the operation performs, so this row carries the delete arm with it.
    let mut other_operation = accepted.clone();
    other_operation["operationType"] = json!("DELETE");
    other_operation["inputConfiguration"] =
        json!({ "inlinePayload": { "deleteEntitiesInfo": { "entityIds": ["thermocouple"] } } });
    rows.push(("another operationType and its payload arm", other_operation));

    let mut from_object = accepted.clone();
    from_object["inputConfiguration"] =
        json!({ "s3Object": { "s3Uri": "s3://bda-ingestion/source.json" } });
    rows.push(("the object spelling of the input", from_object));

    let mut other_output = accepted.clone();
    other_output["outputConfiguration"] = json!({ "s3Uri": "s3://bda-ingestion/elsewhere/" });
    rows.push(("another outputConfiguration", other_output));

    let mut notified = accepted.clone();
    notified["notificationConfiguration"] =
        json!({ "eventBridgeConfiguration": { "eventBridgeEnabled": true } });
    rows.push(("a notificationConfiguration the accepted call omitted", notified));

    let mut tagged = accepted.clone();
    tagged["tags"] = json!([{ "key": "owner", "value": "metrology" }]);
    rows.push(("a tag the accepted call did not carry", tagged));

    for (case, body) in rows {
        let answer = invoke(&router, &library, &body).await;
        assert_refused(
            case,
            &answer,
            400,
            "ValidationException",
            state::ingestion_idempotency::CLIENT_TOKEN_MISMATCH_MESSAGE,
        );
        let listed = listed_jobs(&router, &library, case).await;
        assert_eq!(
            listed,
            vec![first.clone()],
            "case {case:?}: the refused submission must mint nothing, got {listed:?}"
        );
    }

    // The library addressed is a parameter of the request too: the same token against another
    // library states other work, not a retry of this submission.
    let case = "the same token against another library";
    let answer = invoke(&router, &elsewhere, &accepted).await;
    assert_refused(
        case,
        &answer,
        400,
        "ValidationException",
        state::ingestion_idempotency::CLIENT_TOKEN_MISMATCH_MESSAGE,
    );
    assert!(
        listed_jobs(&router, &elsewhere, case).await.is_empty(),
        "case {case:?}: the refused submission must mint nothing there either"
    );

    // Nothing of a refused submission is stored, so the entity its payload named is not
    // resolvable — while the one the ACCEPTED submission upserted becomes resolvable once the
    // ingestion the clock owes it has completed.
    let case = "the entity the refused payload named";
    let (status, refused) = call(
        &router,
        "POST",
        &entity_uri(&library, "VOCABULARY", "pyrometer"),
        &json!({}),
    )
    .await;
    assert_refused(
        case,
        &(status, refused),
        404,
        "ResourceNotFoundException",
        state::library_entities::ENTITY_NOT_FOUND_MESSAGE,
    );

    let case = "the entity the accepted submission upserted";
    let started = Instant::now();
    loop {
        let (status, _) = call(
            &router,
            "POST",
            &entity_uri(&library, "VOCABULARY", "thermocouple"),
            &json!({}),
        )
        .await;
        if status == 200 {
            break;
        }
        assert!(
            started.elapsed() < SETTLING_DEADLINE,
            "case {case:?}: the accepted submission's entity never became resolvable; the last \
             read answered {status}"
        );
        std::thread::sleep(LOOK_AGAIN_AFTER);
    }

    // And the token still replays the submission it was spent on: none of the refusals above
    // moved it onto another request.
    let again = submit(&router, &library, "a retry after the refusals", &accepted).await;
    assert_eq!(
        again, first,
        "case \"a retry after the refusals\": expected the ARN the first call minted, got \
         {again:?}"
    );
}

/// RULE: a submission is admitted only into a library that reads back ACTIVE — while the
/// library's accepted delete is settling it is a conflict, and once the removal has settled the
/// library resolves to nothing at all.
#[tokio::test]
async fn a_submission_is_admitted_only_into_an_active_library() {
    let (router, engine) = emulator();
    let library = create_library(&router, "ingestion-admission-deleting").await;

    // The positive control: while the library is ACTIVE the submission is accepted.
    let accepted = submit(
        &router,
        &library,
        "while the library is ACTIVE",
        &accepted_submission(),
    )
    .await;

    let (status, deleted) = call(&router, "DELETE", &library_uri(&library), &json!({})).await;
    assert_eq!(
        status, 200,
        "case \"the delete\": expected DeleteDataAutomationLibrary 200, got {status} with \
         {deleted:?}"
    );
    assert_eq!(
        deleted.get("status").and_then(Value::as_str),
        Some(state::library_deletion::LIBRARY_DELETING),
        "case \"the delete\": expected {:?}, got {deleted:?}",
        state::library_deletion::LIBRARY_DELETING
    );

    // The removal that delete owes is pushed far out of reach, so what this case tests is the
    // in-flight state itself rather than how fast the host gets through a request: this is
    // exactly the state the accepted delete left — which the read below confirms, by reporting
    // the non-terminal status for it.
    {
        let store = engine.state::<ServiceState>();
        let mut held = store.lock();
        let record = held
            .libraries
            .get_mut(&library)
            .expect("case \"the settling delete\": the deleted library must still be held");
        record.deletion_due = Some(SystemTime::now() + SETTLING_DEADLINE * 60);
    }
    let (status, read) = call(&router, "POST", &library_uri(&library), &json!({})).await;
    assert_eq!(
        status, 200,
        "case \"the settling delete\": a library whose removal is not due is still read, got \
         {status} with {read:?}"
    );
    let reported = read
        .get("library")
        .map(|library| string_at(library, "status", "the settling delete"));
    assert_eq!(
        reported.as_deref(),
        Some(state::library_deletion::LIBRARY_DELETING),
        "case \"the settling delete\": expected {:?}, got {read:?}",
        state::library_deletion::LIBRARY_DELETING
    );

    // (case, the submission made against the settling library) — the rows differ along the
    // member that varies, so the refusal follows from the library's STATUS and from nothing
    // about the request.
    let mut rows: Vec<(&str, Value)> = Vec::new();
    let mut fresh_entity = accepted_submission();
    fresh_entity["clientToken"] = json!("ingestionadmissiontoken0000000002");
    fresh_entity["inputConfiguration"] = inline_upsert("pyrometer", "pyrometer");
    rows.push(("a new entity under a fresh token", fresh_entity));

    let mut a_delete = accepted_submission();
    a_delete["clientToken"] = json!("ingestionadmissiontoken0000000003");
    a_delete["operationType"] = json!("DELETE");
    a_delete["inputConfiguration"] =
        json!({ "inlinePayload": { "deleteEntitiesInfo": { "entityIds": ["thermocouple"] } } });
    rows.push(("a delete submission under a fresh token", a_delete));

    let mut from_object = accepted_submission();
    from_object["clientToken"] = json!("ingestionadmissiontoken0000000004");
    from_object["inputConfiguration"] =
        json!({ "s3Object": { "s3Uri": "s3://bda-ingestion/source.json" } });
    rows.push(("a submission reading an object", from_object));

    // The submission the library already accepted, repeated under its own token: even the
    // retry is refused, because the library can take no work at all while it is being torn
    // down.
    rows.push(("the accepted submission repeated", accepted_submission()));

    for (case, body) in rows {
        let answer = invoke(&router, &library, &body).await;
        assert_refused(
            case,
            &answer,
            409,
            "ConflictException",
            state::library_ingestion::LIBRARY_NOT_ACTIVE_MESSAGE,
        );
        let listed = listed_jobs(&router, &library, case).await;
        assert_eq!(
            listed,
            vec![accepted.clone()],
            "case {case:?}: the library must still hold only the job it accepted while ACTIVE, \
             got {listed:?}"
        );
    }

    // Nothing of a refused submission is stored: the entity the first refused payload named is
    // not resolvable under the library either.
    let case = "the entity a refused submission named";
    let (status, refused) = call(
        &router,
        "POST",
        &entity_uri(&library, "VOCABULARY", "pyrometer"),
        &json!({}),
    )
    .await;
    assert_refused(
        case,
        &(status, refused),
        404,
        "ResourceNotFoundException",
        state::library_entities::ENTITY_NOT_FOUND_MESSAGE,
    );

    // Let the removal fall due, and look again until it has settled: from that instant the same
    // submission resolves no library at all.
    {
        let store = engine.state::<ServiceState>();
        let mut held = store.lock();
        if let Some(record) = held.libraries.get_mut(&library) {
            record.deletion_due = Some(SystemTime::now());
        }
    }
    let case = "once the removal has settled";
    let started = Instant::now();
    let refusal = loop {
        let answer = invoke(&router, &library, &accepted_submission()).await;
        if answer.0 == 404 {
            break answer;
        }
        assert!(
            started.elapsed() < SETTLING_DEADLINE,
            "case {case:?}: the accepted deletion never settled; the last submission answered \
             {} with {:?}",
            answer.0,
            answer.1
        );
        std::thread::sleep(LOOK_AGAIN_AFTER);
    };
    assert_refused(
        case,
        &refusal,
        404,
        "ResourceNotFoundException",
        state::LIBRARY_ARN_NOT_FOUND_MESSAGE,
    );
}
