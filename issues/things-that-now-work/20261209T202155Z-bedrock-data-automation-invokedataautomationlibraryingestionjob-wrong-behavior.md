Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# An S3-sourced UPSERT ingestion job reports COMPLETED with no error although the library gains no entity

_Filed: 2026-12-09T20:21:55Z_
_Operation: InvokeDataAutomationLibraryIngestionJob | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`InvokeDataAutomationLibraryIngestionJob` accepts a submission whose `inputConfiguration` names an `s3Object`, mints a job, and that job transitions to `COMPLETED` with no `errorType`/`errorMessage` — but the entity fold that backs `GetDataAutomationLibraryEntity` and `ListDataAutomationLibraryEntities` only ever applies a job's INLINE payload, so the library holds nothing at all afterwards. The gap is admitted in the fold's own doc comment. The job therefore claims success for work that produced nothing observable: a caller that ingests from S3 and then reads an entity back is answered 404 for every id it submitted, with no indication in the job's own status that nothing was ingested.

The same submission still RECORDS the entity type on the library, so `GetDataAutomationLibrary` reports that type among `entityTypes` with `ingestionJobCount` counting the job — although the crate's own rule for that list is that a library holds a type "from the moment the service has somewhere to resolve entities of that type in it", and after an S3-sourced job there is nowhere.

Related, in the same input member: the submission's `s3Object` — a location the job READS — is resolved only to the BUCKET level (`HeadBucket`), while the crate's single-homed S3 rule says a read member, naming "an object to ingest" among them, has to name an object the store holds, and the crate already has that helper (`s3_location::object_is_absent`, used by `InvokeBlueprintOptimizationAsync` for its sample assets). So an `s3Object` pointing at a key nothing holds is accepted too, which is how a job with no readable source gets as far as reporting COMPLETED.

## Evidence

The fold applies only inline payloads, and says so — `src/state/library_entities.rs:199-211`:
```
/// Apply one COMPLETED job's inline payload to the entities `held` so far.
///
/// A job whose source is an `s3Object` applies nothing here: its entities live in an object
/// whose content schema the model does not state, so this store has no reading of it to fold.
...
    let Some(payload) = job.input_configuration.inline_payload.as_ref() else {
        return;
    };
```
Yet such a job reaches the terminal success status and carries no error — `src/state/library_ingestion.rs:43-47` and `185-221`:
```
/// The two error statuses of that set (`COMPLETED_WITH_ERRORS`, `FAILED`) are reached by
/// no path here: nothing in this emulator fails an ingestion job it has accepted...
    pub fn status_at(&self, now: SystemTime) -> &'static str {
        if now >= self.completes_at { INGESTION_JOB_COMPLETED } else { INGESTION_JOB_IN_PROGRESS }
...
            error_message: None,
            error_type: None,
```
and the library is still given the entity type — `src/ops/invoke_data_automation_library_ingestion_job.rs:352-362`:
```
        let populates = record.operation_type == crate::state::library_entity_types::UPSERT_OPERATION;
...
        if populates {
            store.record_library_entity_type(&ingested_library, &ingested_type);
        }
```
against that list's stated rule — `src/state/library_entity_types.rs:6-9`:
```
//! RULE. A library holds an entity type from the moment the service has somewhere to resolve
//! entities of that type in it: the type [`PROVISIONED_ENTITY_TYPE`] the create stands every
//! library up with, plus every type an accepted `UPSERT` ingestion job has populated
```
The read-member rule the ingestion path does not take — `src/state/s3_location.rs:25-32`:
```
//! This module is only which QUESTION each member of this service's submissions asks, and
//! what the job DOES with the location decides that: a member the job READS — a sample asset,
//! its ground truth, an object to ingest — has to name an object the store holds
//! ([`object_is_absent`]), while a member the job WRITES — an output location — has to name a
//! bucket it holds
```
while the ingestion handler asks only `HeadBucket` for both of its locations — `src/state/ingestion_locations.rs:44-53` + `98-108` and `src/ops/invoke_data_automation_library_ingestion_job.rs:257-264`.
Test coverage: `tests/all/library_entity_retrieval.rs` and `tests/all/library_entity_listing_order.rs` exercise the entity surface through INLINE payloads only (no `s3Object` anywhere in `tests/all/library_entity*.rs`), so no test pins the S3-sourced outcome.

## Steps to Reproduce

1. Boot the emulator with Amazon S3 mounted on the same engine; `CreateDataAutomationLibrary` to mint a `libraryArn`.
2. Create the buckets the submission names through S3's front door, and put an entity document object in the input bucket.
3. `PUT /data-automation-libraries/{libraryArn}/library-ingestion-jobs/` with `operationType=UPSERT`, `entityType=VOCABULARY`, `inputConfiguration={"s3Object":{"s3Uri":"s3://<input-bucket>/entities.json"}}` and a valid `outputConfiguration` — observe 201 with a `jobArn`.
4. Wait out the job span and `POST /data-automation-libraries/{libraryArn}/library-ingestion-jobs/{jobArn}`: `jobStatus` is `COMPLETED`, with no `errorType`/`errorMessage`.
5. `POST /data-automation-libraries/{libraryArn}/entityType/VOCABULARY/entities/` — the page is empty, and `GetDataAutomationLibraryEntity` for any id in the ingested document answers 404 'The specified entity ID and entity type is not found.'
6. `POST /data-automation-libraries/{libraryArn}/` — `entityTypes` reports the ingested type with `ingestionJobCount` 1, although no entity of that type can be resolved.
7. Repeat step 3 with `s3Uri` pointing at a key the bucket does NOT hold: still 201, where the same situation in `InvokeBlueprintOptimizationAsync`'s `samples[].assetS3Object` is refused 400 'Request has invalid S3 URI'.
