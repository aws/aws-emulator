// SPDX-License-Identifier: CC0-1.0

//! The OUTPUT objects one bulk operation writes into the destination its request named, and
//! the write of them into Amazon S3's own store.
//!
//! "The name of the Amazon S3 bucket where DynamoDB writes output records"
//! (`OutputS3Configuration$S3Bucket`), under "an optional key prefix under which DynamoDB
//! writes the output records" (`$S3KeyPrefix`): a bulk operation REPORTS what its task made
//! of each input record into that location, so a client that drives a load and then reads
//! its result — list the operation's output prefix, read the manifest, read the records the
//! task could not apply — finds the objects there. They are Amazon S3's resources, so they
//! exist only if that service really holds them, which is why they are recorded through its
//! own store on this same engine, exactly as a table export's objects are
//! ([`write_exported_objects`]).
//!
//! WHAT IS WRITTEN. One manifest per operation ([`BULK_OPERATION_MANIFEST_NAME`]), carrying
//! ONE entry per INPUT object the task read and how far it got through it
//! ([`manifest_line`]), and one data file per kind of output the request ASKED for
//! ([`OutputS3Configuration$OutputType`], "include one or both values") that the task has
//! records of. An operation whose every record landed therefore writes the manifest alone,
//! with no data file beside it: that is what says the task produced no per-record output.
//! Nothing is synthesised — the manifest's entries are the objects the task really read, and
//! each output record is one input record it really could not apply, located by the source
//! object and the ordinal inside it the task read it from ([`ImportItemError`]), beside the
//! sentences this service states for the defect.
//!
//! WHERE THEY GO: `<S3KeyPrefix>/AWSDynamoDB/BulkOperation/<account>:<operationId>/`
//! ([`bulk_operation_output_prefix`]) — the folder DynamoDB writes its bulk-operation output
//! under, with the operation's own id below it, which is what keeps two operations reporting
//! into one bucket apart. Each KIND of output lies under a segment of its own below that
//! folder ([`output_folder`]), because the two kinds report two distinct classes of outcome:
//! the records the service could not process, and the writes a condition turned down.

use super::*;

/// The folder a bulk operation's output objects live under, below the one every DynamoDB
/// task writes into ([`EXPORT_OBJECT_FOLDER`]): the operations of this surface report
/// together, under a folder of their own.
pub const BULK_OPERATION_OBJECT_FOLDER: &str = "BulkOperation";

/// The manifest every bulk operation that RAN leaves in its output location: the object a
/// consumer reads to find which input objects the task consumed and how far through each it
/// got, named the way every DynamoDB task's manifest of files is.
pub const BULK_OPERATION_MANIFEST_NAME: &str = "manifest-files.json";

/// What the manifest reports for an input object the task read THROUGH: every record the
/// object carried was read.
///
/// Recorded behavior: the manifest's entry per input object carries the object's own ARN, this
/// token, the record-index ranges the task covered inside it and the object's entity tag.
pub const FILE_PROCESSING_STATUS_FULLY_PROCESSED: &str = "FULLY_PROCESSED";

/// What it reports for an object the task got only PART of the way through: the read ended at
/// a record it could not go past, so the records staged after that one were never read
/// ([`RecordReading::BulkPut`]).
///
/// Recorded behavior: an object whose read ended at an unrecognised top-level field is marked
/// with this token while a clean object beside it is `FULLY_PROCESSED`.
pub const FILE_PROCESSING_STATUS_PARTIALLY_PROCESSED: &str = "PARTIALLY_PROCESSED";

/// The `OutputType` under which a bulk operation reports the input records its task could
/// not apply: "reports input records or input objects that DynamoDB couldn't process. This
/// includes malformed input and item validation failures"
/// (`OutputS3Configuration$OutputType`).
pub const OUTPUT_TYPE_ERROR: &str = "ERROR";

/// The folder, below the operation's own one, that the records of the `ERROR` output are
/// reported in, and the extension that object carries: the output DynamoDB writes per record
/// is GZIP-compressed JSON Lines, so a consumer inflates it and reads one JSON record per
/// line — which is what the manifest beside it is NOT, being read as it stands.
///
/// Recorded behavior: the one object a run with rejected records leaves beside its manifest
/// lies under this path of the operation's own folder.
pub const BULK_OPERATION_ERROR_OUTPUT_FOLDER: &str = "output/errors/";

/// The folder the records of the `CONDITION_CHECK_FAILURE` output are reported in, beside
/// the one the `ERROR` records lie under.
///
/// The two output types are DISTINCT classes of outcome — "input records or input objects
/// that DynamoDB couldn't process" against "the attempted item and, when present, the
/// existing item for a write whose condition expression evaluates to false"
/// (`OutputS3Configuration$OutputType`) — so each is reported under a segment of its own, and
/// a run whose only refusals were unmet conditions leaves NOTHING under the error segment. A
/// consumer that reads the error segment to decide whether a load needs repair therefore
/// reads only records the service could not process.
///
/// Recorded behavior: the condition-check rows of a run lie under this path of the
/// operation's own folder.
pub const BULK_OPERATION_CONDITION_CHECK_OUTPUT_FOLDER: &str = "output/condition-check-failures/";

/// The `OutputType` under which it reports "the attempted item and, when present, the
/// existing item for a write whose condition expression evaluates to false" (the same
/// member): the records a run SKIPPED because the condition each states was not met by the
/// item its key holds ([`ConditionCheckFailure`]) — which is how a skipped record is reported,
/// rather than as one of the run's failed items. A run that skipped none has no record of
/// this kind, and a request that asks for it then gets the manifest and no data file for it.
pub const OUTPUT_TYPE_CONDITION_CHECK_FAILURE: &str = "CONDITION_CHECK_FAILURE";

/// The `FailureCode` of a bulk operation whose output the object store could not hold —
/// this emulator's own store running out rather than anything the request got wrong, so the
/// message says so, the way the export surface words the same exhaustion
/// ([`EXPORT_FAILURE_WRITE_REFUSED`]).
pub const BULK_OPERATION_OUTPUT_REFUSED_MESSAGE: &str =
    "This emulator's object store could not hold the bulk operation's output objects";

/// One bulk operation's own id: the last segment of its ARN
/// ([`new_bulk_operation_arn`]), which is what names the folder its output is written under.
pub fn bulk_operation_id(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or(arn)
}

/// The path every output object of one bulk operation is written under:
/// `<S3KeyPrefix>/AWSDynamoDB/BulkOperation/<account>:<operationId>/`, and the same path
/// without a leading prefix for a request that named none — "an optional key prefix under
/// which DynamoDB writes the output records" (`OutputS3Configuration$S3KeyPrefix`), with the
/// account the operation belongs to and the operation's own id below it.
pub fn bulk_operation_output_prefix(s3_key_prefix: Option<&str>, operation_id: &str) -> String {
    let folder = format!(
        "{EXPORT_OBJECT_FOLDER}/{BULK_OPERATION_OBJECT_FOLDER}/{}:{operation_id}/",
        ::engine::emulator_account_id()
    );
    match s3_key_prefix.map(|prefix| prefix.trim_matches('/')) {
        Some(prefix) if !prefix.is_empty() => format!("{prefix}/{folder}"),
        _ => folder,
    }
}

/// The objects `operation` writes for what its task made of its input, in the order they are
/// written: a data file per kind of output the request asked for and the task has records of,
/// then the manifest of the input it read.
///
/// `sources` are the input objects the task read, in the order it read them, with how many
/// records it read out of each ([`ImportedSource`]) — which is what the manifest reports, one
/// entry per object, each narrowed to the records of it the task PROCESSED
/// ([`covered_sources`]).
///
/// `dropped` are the input records the task read and could not apply, with the reason each
/// was dropped ([`ImportItemError`]) — empty for a task that applied every record it read,
/// which still writes the manifest, with no data file beside it.
pub fn bulk_operation_output_objects(
    operation: &BulkOperation,
    sources: &[ImportedSource],
    dropped: &[ImportItemError],
    skipped: &[ConditionCheckFailure],
) -> Vec<ExportedObject> {
    let operation_id = bulk_operation_id(&operation.arn);
    let prefix = bulk_operation_output_prefix(
        operation.output_s3_configuration.s3_key_prefix.as_deref(),
        operation_id,
    );
    let bucket = operation.input_s3_configuration.s3_bucket.as_str();
    let mut objects: Vec<ExportedObject> = Vec::new();
    // One data file per kind of output the request asked for, in the order it asked for
    // them, and none for a kind the task has no record of. The records are JSON Lines, one
    // per input record the task could not apply, and the object is GZIP-compressed
    // ([`BULK_OPERATION_ERROR_OUTPUT_FOLDER`]).
    for output_type in &operation.output_s3_configuration.output_type {
        let records = reported_records(bucket, dropped, skipped, output_type);
        if records.is_empty() {
            continue;
        }
        let lines: String = records
            .iter()
            .map(|record| format!("{record}\n"))
            .collect();
        objects.push(ExportedObject {
            key: format!(
                "{prefix}{}{operation_id}-{}.json.gz",
                output_folder(output_type),
                output_type.to_ascii_lowercase()
            ),
            body: gzipped(lines.as_bytes()),
        });
    }
    // ...and the manifest, one entry per input object the task read, each covering the
    // records of that object the task PROCESSED ([`covered_sources`]).
    let manifest: String = covered_sources(sources, operation.processed_item_count)
        .iter()
        .map(|source| manifest_line(bucket, source))
        .collect();
    objects.push(ExportedObject {
        key: format!("{prefix}{BULK_OPERATION_MANIFEST_NAME}"),
        body: manifest.into_bytes(),
    });
    objects
}

/// The input objects the manifest reports, each narrowed to the records of it the task really
/// PROCESSED.
///
/// The manifest states how far the task got through each object, so the coverage it reports is
/// the TASK's rather than the reader's: a task that applied every record it read covers every
/// object whole, while one that stopped part of the way through — a load a cancel stopped
/// ([`ComAmazonawsDynamodbDynamodb20120810State::stop_bulk_put`]) — covers the records it got
/// to and no more, so what the manifest's ranges cover and what the operation reports as
/// processed are one figure. The records are read, and applied, in the order the objects are
/// listed, so `processed` falls on them in that order: each object covers as many of its
/// records as are left of that figure, the object that figure runs out inside is reported as
/// one the task got only part of the way through, and the objects past it carry no range at
/// all.
fn covered_sources(sources: &[ImportedSource], processed: i64) -> Vec<ImportedSource> {
    let mut left = processed.max(0);
    sources
        .iter()
        .map(|source| {
            let covered = source.record_count.min(left);
            left = left.saturating_sub(covered);
            ImportedSource {
                record_count: covered,
                read_through: source.read_through && covered >= source.record_count,
                ..source.clone()
            }
        })
        .collect()
}

/// The SEGMENT one kind of output is reported under, below the operation's own folder: each
/// of the two kinds the model declares has a segment of its own
/// ([`BULK_OPERATION_ERROR_OUTPUT_FOLDER`],
/// [`BULK_OPERATION_CONDITION_CHECK_OUTPUT_FOLDER`]), so what a consumer reads from a segment
/// is one class of outcome rather than two collapsed together. A kind the model does not
/// declare reaches no object at all ([`reported_records`] has no record of it), so the error
/// segment is the unreachable fallback rather than a third rule.
fn output_folder(output_type: &str) -> &'static str {
    if output_type == OUTPUT_TYPE_CONDITION_CHECK_FAILURE {
        BULK_OPERATION_CONDITION_CHECK_OUTPUT_FOLDER
    } else {
        BULK_OPERATION_ERROR_OUTPUT_FOLDER
    }
}

/// The output records of ONE kind, each rendered as the data file carries it.
///
/// The `ERROR` kind reports the input records the task could not apply, and the
/// `CONDITION_CHECK_FAILURE` kind the writes it SKIPPED because the condition each stated was
/// not met ([`skipped_records`]) — the two kinds the model declares
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#OutputTypeEnum")`). A kind the
/// model does not declare has no record either, `OutputType` being a modelled enum, so no
/// other value reaches here.
fn reported_records(
    bucket: &str,
    dropped: &[ImportItemError],
    skipped: &[ConditionCheckFailure],
    output_type: &str,
) -> Vec<String> {
    if output_type == OUTPUT_TYPE_CONDITION_CHECK_FAILURE {
        return skipped_records(bucket, skipped);
    }
    if output_type != OUTPUT_TYPE_ERROR {
        return Vec::new();
    }
    // ONE record per input record the task could not apply, in the order it read them, with
    // every message that record earned under it: a record can be turned down for more than
    // one reason, and the reasons are reported against the record they are about rather than
    // as records of their own ([`output_record`]).
    //
    // Grouped through an index of the records already seen, so the work is one step per
    // dropped record whatever the task dropped: a task may hold as many of them as
    // [`MAX_LOGGED_IMPORT_ERRORS`] allows, and a walk of the groups per record would be the
    // square of that.
    let mut at: ::std::collections::HashMap<(&str, Option<i64>), usize> =
        ::std::collections::HashMap::new();
    let mut located: Vec<(&ImportRecordLocation, Vec<&str>)> = Vec::new();
    for record in dropped {
        let group = (&*record.location.s3_key, record.location.record_index);
        match at.get(&group) {
            Some(index) => {
                if let Some((_, messages)) = located.get_mut(*index) {
                    messages.push(record.reason.as_str());
                }
            }
            None => {
                at.insert(group, located.len());
                located.push((&record.location, vec![record.reason.as_str()]));
            }
        }
    }
    located
        .into_iter()
        .map(|(location, messages)| output_record(bucket, location, &messages))
        .collect()
}

/// The records of the `CONDITION_CHECK_FAILURE` kind, in the order the task read them: "the
/// attempted item and, when present, the existing item for a write whose condition expression
/// evaluates to false" (`OutputS3Configuration$OutputType`), beside where the record was read
/// from — the same location every per-record output of a bulk operation names itself by.
///
/// The two items are the row's IMAGES: the attempted item as `newImage` and the item the key
/// holds as `oldImage`, each carrying its item under the `Item` member a staged record and a
/// table export carry one under, so a consumer reads one row's images with the reader it
/// reads the input with. Each is rendered as DynamoDB JSON, the form every object this
/// service writes an item into Amazon S3 as carries it ([`item_json`]).
///
/// Beside them the row states WHY the write was not made, in the sentence this service states
/// for a condition that evaluated false whichever surface the write came in on
/// ([`CONDITION_FAILED_MESSAGE`]) — one fixed sentence for that class, so a consumer keying
/// rows by their message reads the same text for every skipped record.
fn skipped_records(bucket: &str, skipped: &[ConditionCheckFailure]) -> Vec<String> {
    skipped
        .iter()
        .map(|failure| {
            let mut record = ::serde_json::Map::new();
            record.insert(
                "itemLocation".to_string(),
                ::serde_json::Value::Object(record_location(bucket, &failure.location)),
            );
            record.insert(
                "errorMessages".to_string(),
                ::serde_json::Value::Array(vec![CONDITION_FAILED_MESSAGE.into()]),
            );
            record.insert("newImage".to_string(), image_json(&failure.attempted));
            if let Some(existing) = failure.existing.as_ref() {
                record.insert("oldImage".to_string(), image_json(existing));
            }
            ::serde_json::Value::Object(record).to_string()
        })
        .collect()
}

/// ONE image of a condition-check row: the item under the `Item` member, which is how a
/// staged input record carries an item and how a table export's objects carry one — so the
/// images a run REPORTS read back with the reader that reads its input.
fn image_json(item: &Item) -> ::serde_json::Value {
    ::serde_json::json!({ "Item": item_json(item) })
}

/// One output record as the data file carries it: the JSON object on a single line, which is
/// how a consumer reads one record of the file.
///
/// What it names is WHERE the input record came from — `itemLocation`, the ARN of the source
/// object and the record's own index inside it — and `errorMessages`, the sentences this
/// service states for the defects it was dropped for. Rendered by the JSON writer, so a value
/// the REQUEST supplied — a source object's key, an attribute name inside a reason — is
/// escaped and cannot shape the record it sits in.
fn output_record(bucket: &str, location: &ImportRecordLocation, messages: &[&str]) -> String {
    let mut record = ::serde_json::Map::new();
    record.insert(
        "itemLocation".to_string(),
        ::serde_json::Value::Object(record_location(bucket, location)),
    );
    record.insert(
        "errorMessages".to_string(),
        ::serde_json::Value::Array(messages.iter().map(|message| (*message).into()).collect()),
    );
    ::serde_json::Value::Object(record).to_string()
}

/// WHERE one input record came from, as every per-record output names it: the ARN of the
/// source object and the record's own index inside it, so the two kinds of output locate a
/// record the same way.
fn record_location(
    bucket: &str,
    location: &ImportRecordLocation,
) -> ::serde_json::Map<String, ::serde_json::Value> {
    let mut pointer = ::serde_json::Map::new();
    pointer.insert(
        "inputSourceArn".to_string(),
        input_source_arn(bucket, &location.s3_key).into(),
    );
    if let Some(index) = item_index(location) {
        pointer.insert("itemIndex".to_string(), index.into());
    }
    pointer
}

/// How an output record and a manifest entry name one INPUT object: by its own ARN in Amazon
/// S3, `arn:aws:s3:::<bucket>/<key>` — spelled by that service, so the two surfaces cannot
/// disagree about how an object of it is named.
fn input_source_arn(bucket: &str, s3_key: &str) -> String {
    ::service_com_amazonaws_s3_amazons3::state::object_arn(bucket, s3_key)
}

/// The INDEX a record of one input object is reported under, counting from 0.
///
/// The reader ordinals its records from 1 ([`ImportRecordLocation`]), which is the line of a
/// DynamoDB JSON object and the row of a CSV one; what a bulk operation reports is the
/// record's index inside that object, so the first record is index 0. `None` where the
/// failure is the OBJECT's own rather than one record's, so nothing names a record that was
/// never read.
fn item_index(location: &ImportRecordLocation) -> Option<i64> {
    location
        .record_index
        .map(|ordinal| ordinal.saturating_sub(1))
}

/// The manifest's line for ONE input object the task read: the object's own ARN, how far the
/// task got through it, which of its records it covered and the entity tag of the object those
/// records came from.
///
/// `processedRanges` are the record-index ranges the task read, counting from 0 — one range
/// `[0, <last index>]` for an object it read records out of, and no range at all for an object
/// that carried no record to cover.
///
/// `fileProcessingStatus` says whether the task read the object THROUGH
/// ([`FILE_PROCESSING_STATUS_FULLY_PROCESSED`]) or stopped inside it
/// ([`FILE_PROCESSING_STATUS_PARTIALLY_PROCESSED`]), and `etag` is the tag the object store
/// holds for the object ([`ImportObject::etag`]) — what a consumer reconciles a re-load
/// against, since it names the VERSION of the input the entry describes. It is reported
/// without the double quotes the object store holds a tag in, as the manifest of a table
/// export reports the tag of its own data file ([`exported_objects`]).
fn manifest_line(bucket: &str, source: &ImportedSource) -> String {
    let ranges: Vec<[i64; 2]> = match source.record_count {
        0 => Vec::new(),
        counted => vec![[0, counted.saturating_sub(1)]],
    };
    let status = if source.read_through {
        FILE_PROCESSING_STATUS_FULLY_PROCESSED
    } else {
        FILE_PROCESSING_STATUS_PARTIALLY_PROCESSED
    };
    format!(
        "{}\n",
        ::serde_json::json!({
            "inputSourceArn": input_source_arn(bucket, &source.s3_key),
            "fileProcessingStatus": status,
            "processedRanges": ranges,
            "etag": ::service_com_amazonaws_s3_amazons3::state::unquoted_etag(&source.etag),
        })
    )
}

/// Write `operation`'s output objects into the destination it names, or answer WHY its task
/// could not: the failure such an operation reports as its own.
///
/// The three refusals are the ones an export's write into the same store reports, because
/// they are the same write: a destination the request named no bucket for has nowhere to
/// report into (`None` — the operation reports no failure for a location it was not given);
/// one the object store holds no bucket under cannot be written to at all
/// ([`IMPORT_FAILURE_NO_SUCH_BUCKET`]); a write the policies in force refuse is one the task
/// does not make ([`export_write_denial`], decided with the CALLER's own permissions, since
/// the task writes with them); and a store that would not hold the objects is this emulator's
/// own exhaustion ([`BULK_OPERATION_OUTPUT_REFUSED_MESSAGE`]).
///
/// LOCKING: call it with NO store guard held — it takes the object store's own guard, and
/// asks KMS for the key an SSE-KMS destination seals with.
pub fn write_bulk_operation_output<Eng: Send + Sync + 'static>(
    engine: &Eng,
    caller: &authorization::Caller,
    operation: &BulkOperation,
    sources: &[ImportedSource],
    dropped: &[ImportItemError],
    skipped: &[ConditionCheckFailure],
) -> Option<ImportFailure> {
    let destination = &operation.output_s3_configuration;
    let bucket = destination.s3_bucket.clone()?;
    // WHAT THE DESTINATION SEALS these objects with: "the server-side encryption algorithm
    // for the output objects" (`$S3SseAlgorithm`) and the key named beside it
    // (`$S3SseKmsKeyId`), resolved against that bucket's own default encryption configuration
    // and against KMS — the one resolution every write this service makes into that store
    // settles by.
    let encryption = match destination_object_encryption(
        engine,
        &operation.region,
        &bucket,
        destination.s3_sse_algorithm.as_deref(),
        destination.s3_sse_kms_key_id.as_deref(),
    ) {
        Ok(encryption) => encryption,
        Err(refused) => return Some(reported_failure(refused)),
    };
    let objects = bulk_operation_output_objects(operation, sources, dropped, skipped);
    if let Some(denied) = export_write_denial(engine, caller, &bucket, &objects) {
        return Some(reported_failure(denied));
    }
    match write_exported_objects(engine, &bucket, &objects, &encryption) {
        Some(written) if written.objects == objects.len() => None,
        Some(_) => Some(ImportFailure {
            code: EXPORT_FAILURE_WRITE_REFUSED.to_string(),
            message: BULK_OPERATION_OUTPUT_REFUSED_MESSAGE.to_string(),
        }),
        None => Some(ImportFailure {
            code: IMPORT_FAILURE_NO_SUCH_BUCKET.to_string(),
            message: IMPORT_FAILURE_NO_SUCH_BUCKET_MESSAGE.to_string(),
        }),
    }
}

/// One S3-side failure as a BULK OPERATION reports it: the two surfaces record the same
/// `FailureCode` and `FailureMessage` pair, so the reason the object store or the policies in
/// force gave is carried across unchanged rather than re-worded.
fn reported_failure(failure: ExportFailure) -> ImportFailure {
    ImportFailure {
        code: failure.code,
        message: failure.message,
    }
}
