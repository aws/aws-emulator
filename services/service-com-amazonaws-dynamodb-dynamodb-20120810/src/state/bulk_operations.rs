// SPDX-License-Identifier: CC0-1.0

//! The bulk-operation catalogue: the records `StartBulkPutItems` writes and the
//! bulk-operation readers report.
//!
//! A bulk operation is a RESOURCE OF ITS OWN rather than part of a table — it is addressed
//! by its own ARN and it outlives the writes it performed — so it lives beside [`super`]
//! rather than inside it, like the import and export catalogues next door; `super`
//! re-exports everything here, so every caller still names it `crate::state::…`.
//!
//! WHERE THE SHAPE OF THIS COMES FROM. The model this crate is built from declares the
//! bulk-operation shapes (`smithy_query(query="closure",
//! operation="StartBulkPutItems")`), so a record holds exactly what the two readers report:
//! the operation's own ARN, its status, the table it acted on and that table's id, the source
//! it read and the location it reports into, the instants it began and ended, and the figures
//! its task settled on — the items it processed, the ones it could not write, the source bytes
//! it read and the item bytes it wrote.

use super::*;

/// The `BulkOperationStatus` a bulk operation is in while it is still running: a bulk put
/// is asynchronous — the call answers an operation to watch rather than a result — so a
/// caller that reads straight after the request still sees it running.
pub const BULK_OPERATION_STATUS_IN_PROGRESS: &str = "IN_PROGRESS";

/// The `BulkOperationStatus` a bulk operation reports once its span has elapsed.
pub const BULK_OPERATION_STATUS_COMPLETED: &str = "COMPLETED";

/// The `BulkOperationStatus` of a bulk operation that read its source and could not write
/// every record it read: the status says exactly that — the work ran to the end of the
/// source and some of its items did not land, which is what `FailedItemCount` counts beside
/// it (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#BulkOperationStatus")` declares it).
pub const BULK_OPERATION_STATUS_COMPLETED_WITH_ERRORS: &str = "COMPLETED_WITH_ERRORS";

/// The `BulkOperationStatus` of a bulk operation whose source could not be read at all,
/// which it reports once its span has elapsed rather than a completion it did not achieve.
pub const BULK_OPERATION_STATUS_FAILED: &str = "FAILED";

/// The `BulkOperationStatus` a bulk operation reports while a cancel of it is being carried
/// out: stopping work takes a span exactly as doing it does, so a caller that reads straight
/// after asking for the cancel still sees it stopping rather than stopped.
pub const BULK_OPERATION_STATUS_CANCELLING: &str = "CANCELLING";

/// The `BulkOperationStatus` such an operation settles into once that span has elapsed.
pub const BULK_OPERATION_STATUS_CANCELLED: &str = "CANCELLED";

/// The `FailureCode` a bulk operation reports once a caller's cancel has stopped it: "a code
/// that identifies why the bulk operation failed or was cancelled" (`$FailureCode`), and what
/// stopped this one is the request that asked for it — which is what tells an operation the
/// caller cancelled itself from one DynamoDB stopped for reasons of its own.
pub const BULK_OPERATION_FAILURE_REQUEST_CANCELLED: &str = "RequestCancelled";

/// How a `StartBulkPutItems` naming a table that a bulk operation is already RUNNING on is
/// refused.
///
/// A table takes one bulk operation at a time — "You tried to update a resource that was
/// already being updated" is the class of the modelled `ResourceInUseException` — so a second
/// load of the same table is refused rather than run beside the first, and the caller is told
/// to wait for the one in flight. FIXED text: neither the table the request named nor the
/// operation already running on it is part of the sentence.
pub const BULK_OPERATION_TABLE_IN_USE_MESSAGE: &str =
    "Table has ongoing bulk operations, please wait and try again";

/// The `FailureMessage` reported beside that code: FIXED text saying what stopped the work,
/// naming neither the operation nor the caller — which operation was stopped is the record the
/// reason is reported on.
pub const BULK_OPERATION_CANCELLED_MESSAGE: &str =
    "The bulk operation was stopped by a CancelBulkOperation request";

/// The `FailureCode` a bulk operation reports when its INPUT defeated the run: "a code that
/// identifies why the bulk operation failed or was cancelled" (`$FailureCode`), and what
/// defeated this one is an input object the service could not read at all — the validation
/// error class, which is the same class the wire reports a request's own invalid input under.
///
/// It belongs to a failure at the OBJECT's level and not at a record's: a record the service
/// could not process is counted by `FailedItemCount` and leaves the run
/// [`BULK_OPERATION_STATUS_COMPLETED_WITH_ERRORS`] — "the bulk operation finished, but
/// DynamoDB couldn't process at least one input item" — while an object nothing could be read
/// out of is a source the run never read, which is
/// [`BULK_OPERATION_STATUS_FAILED`] with this code beside it.
pub const BULK_OPERATION_FAILURE_INPUT_VALIDATION: &str = "ValidationException";

/// The resource type a bulk operation's ARN names, which is the one type a member that
/// addresses a bulk operation accepts ([`new_bulk_operation_arn`] mints it, and
/// [`check_bulk_operation_arn`] is what admits it).
pub const BULK_OPERATION_RESOURCE_TYPE: &str = "bulk-operation";

/// The service field a bulk operation's ARN carries: a bulk operation is a resource of THIS
/// service, so an ARN of any other service names none of them.
const BULK_OPERATION_ARN_SERVICE: &str = "dynamodb";

/// How AWS's refusals name the member a bulk-operation ARN arrives in: the lowerCamel path
/// its own request validator reports a violation of that member against.
pub const BULK_OPERATION_ARN_MEMBER_PATH: &str = "bulkOperationArn";

/// How a value that CANNOT BE READ as a bulk operation's ARN is refused: FIXED text, naming
/// neither the member it arrived in nor the value it held — the whole message is this
/// sentence, because what is wrong is that the value is no bulk-operation ARN at all and no
/// one field of it can be pointed at.
pub const INVALID_BULK_OPERATION_ARN: &str = "Invalid Bulk operation ARN";

/// How an ARN that READS as a bulk operation's and still addresses none of this endpoint's is
/// refused: the sentence this surface states its own request refusals with
/// ([`INVALID_REQUEST_PREFIX`]) and the fault it found, naming neither the member nor the
/// value either.
///
/// A DIFFERENT sentence from [`INVALID_BULK_OPERATION_ARN`] because a different check found
/// it: that one is what READING the value answers when there is no bulk-operation ARN there to
/// read, and this one is what the surface answers for an ARN it did read — every field of it
/// in hand — and could place no operation under. Which ids an operation can carry and which
/// scope this endpoint serves are what the request is held to here, so the fault stated is the
/// request's.
pub fn bulk_operation_arn_names_no_operation() -> RequestError {
    RequestError::Validation(format!(
        "{INVALID_REQUEST_PREFIX}Bulk operation ARN is invalid."
    ))
}

/// Hold a bulk-operation-addressed operation's `BulkOperationArn` to the form such an ARN
/// takes in the scope the request itself was made in.
///
/// The same two-part rule the sibling catalogues state for the ARN they are addressed by
/// ([`check_import_arn`], [`check_export_arn`]), over the form a bulk operation carries
/// (`arn:<partition>:dynamodb:<region>:<account>:bulk-operation/<id>`): the value must be an
/// ARN of this service naming a bulk operation, with a resource id of the form such an
/// operation carries ([`is_bulk_operation_id`]), and it must address the partition, account
/// and REGION this request reached — which is exactly the prefix [`bulk_operation_arn`]
/// mints for an operation of this region. Anything else names no bulk operation whose
/// existence could be looked up, so it is an INPUT failure ([`RequestError::Validation`])
/// rather than a missing resource, and only a well-formed, in-scope ARN reaches the
/// catalogue.
///
/// The two halves are refused in their OWN words, because two checks find them:
///
/// * what cannot be READ as such an ARN at all — a value that is no ARN, an ARN of another
///   service, one naming another resource of this service, and one whose resource id is
///   longer than a resource id of this service can be ([`MAX_RESOURCE_ID_LENGTH`]) — earns
///   the fixed sentence of the member's own resolution ([`INVALID_BULK_OPERATION_ARN`]).
///   The member's declared `@length` is read the same way (`smithy_query(query="shape",
///   shape="com.amazonaws.dynamodb#BulkOperationArn")` gives `@length` 37..1024): a value
///   outside it fails as a bulk-operation ARN however long it is, so `crate::service`
///   restates the validating walk's clause about that bound as this sentence rather than
///   letting it stand, exactly as it does for the three ARNs next door;
/// * an ARN this reads field by field and can still place NO OPERATION under — a resource id
///   that takes no form an operation of this service carries, or a partition, account or
///   region this endpoint does not serve — earns the surface's own request-refusal sentence
///   ([`bulk_operation_arn_names_no_operation`]).
///
/// WHICH bulk operation an in-scope ARN addresses is a question for the catalogue
/// ([`ComAmazonawsDynamodbDynamodb20120810State::bulk_operation_in`]), not for this: an ARN
/// of this endpoint's own scope that the catalogue holds no operation under is a resource
/// that is not there rather than a request that is malformed.
pub fn check_bulk_operation_arn(arn: &str, request_region: &str) -> Result<(), RequestError> {
    let invalid = || RequestError::Validation(INVALID_BULK_OPERATION_ARN.to_string());
    // `arn`, partition, service, region, account, resource — the resource field is the
    // last one and carries `/`, so the split stops at six.
    let fields: Vec<&str> = arn.splitn(6, ':').collect();
    let ["arn", _partition, service, _region, _account, resource] = fields.as_slice() else {
        return Err(invalid());
    };
    // WHICH RESOURCE the ARN names: a resource of another service, or another resource of
    // this one, is no bulk operation's ARN to read.
    let Some(id) = resource
        .strip_prefix(BULK_OPERATION_RESOURCE_TYPE)
        .and_then(|path| path.strip_prefix('/'))
        .filter(|_| *service == BULK_OPERATION_ARN_SERVICE)
    else {
        return Err(invalid());
    };
    if id.chars().count() > MAX_RESOURCE_ID_LENGTH {
        return Err(invalid());
    }
    // READ, and still no operation of this endpoint: an id of another form, or a scope this
    // endpoint does not serve.
    if !is_bulk_operation_id(id) || arn != bulk_operation_arn(request_region, id) {
        return Err(bulk_operation_arn_names_no_operation());
    }
    Ok(())
}

/// The longest a RESOURCE ID of this service is: 255 characters, the ceiling every name this
/// service admits carries (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#TableName")` and `#S3Bucket` both give `@length` max 255).
///
/// A value carrying a longer one is past the width any resource of this service is addressed
/// by, so there is no resource id there to read and no operation it could be placed against —
/// which is why such a value is refused as no bulk-operation ARN at all rather than as an ARN
/// naming nothing.
const MAX_RESOURCE_ID_LENGTH: usize = 255;

/// Whether `id` takes the form a bulk operation's resource id has: the instant the operation
/// was requested in zero-padded epoch milliseconds, a hyphen, and the unique suffix that
/// tells two operations of one millisecond apart ([`new_bulk_operation_arn`] mints it).
///
/// Read as the FORM rather than as a lookup, so a value shaped like no id of this service
/// addresses no bulk operation whatever the catalogue holds: the two fields are fixed-width,
/// the first all digits and the second hexadecimal, which is what makes ascending ARN order
/// ascending request-instant order.
fn is_bulk_operation_id(id: &str) -> bool {
    let Some((requested_at, unique)) = id.split_once('-') else {
        return false;
    };
    requested_at.len() == BULK_OPERATION_ID_INSTANT_DIGITS
        && requested_at.bytes().all(|digit| digit.is_ascii_digit())
        && unique.len() == BULK_OPERATION_ID_UNIQUE_DIGITS
        && unique.bytes().all(|digit| digit.is_ascii_hexdigit())
}

/// How many digits the instant inside a bulk operation's resource id carries: epoch
/// milliseconds, zero-padded to a fixed width so the ids of one region sort by that instant
/// ([`new_bulk_operation_arn`] pads to it).
const BULK_OPERATION_ID_INSTANT_DIGITS: usize = 14;

/// How many digits its unique suffix carries.
const BULK_OPERATION_ID_UNIQUE_DIGITS: usize = 8;

/// How an in-scope bulk-operation ARN the catalogue holds no operation under is refused: the
/// `ResourceNotFoundException` sentence DynamoDB states for a bulk operation that is not
/// there, naming the kind of resource and the ARN the request addressed — the form its
/// sibling catalogue states for the same class (`Import not found: Import with arn: <arn>
/// doesn't exist`, [`import_not_found`]).
pub fn bulk_operation_not_found(arn: &str) -> RequestError {
    RequestError::NotFound(format!("Bulk operation with arn: {arn} does not exist"))
}

/// How a cancel of a bulk operation that has already finished is refused: stopping work
/// that is over changes nothing, so the request is refused rather than answered with a
/// cancellation that did not happen.
///
/// AWS's fixed sentence for that refusal, over the terminal `BulkOperationStatus` the
/// operation had already reached — the one variable part, read from the operation's own
/// state. It names no ARN: which operation was addressed is in the request the caller sent,
/// while what the message states is why the cancel could not be carried out.
pub fn bulk_operation_not_cancellable(status: &str) -> RequestError {
    RequestError::Validation(format!(
        "Invalid Request: Operation already in terminal state: {status}"
    ))
}

/// How long a `ClientToken` stands for the bulk operation it first started.
///
/// The window every other idempotent start of this service measures a repeated token over
/// ([`IMPORT_CLIENT_TOKEN_WINDOW`]): a token is "valid for 8 hours after the first request
/// that uses it is completed. After 8 hours, any request with the same client token is
/// treated as a new request" (`ImportTable$ClientToken`, the one window this service's
/// model states for a client token). Measured on every read from the instant the operation
/// was requested, so nothing sleeps and no read writes.
pub const BULK_OPERATION_CLIENT_TOKEN_WINDOW: Duration = IMPORT_CLIENT_TOKEN_WINDOW;

/// The most bulk operations this emulator will hold IN ONE REGION.
///
/// This emulator's own ceiling, like the import catalogue's
/// ([`MAX_IMPORTS_PER_REGION`]): it keeps the catalogue of one region bounded by the number
/// of tables that region may hold, so a client cannot grow it without end. Reaching it
/// answers the modelled `LimitExceededException`.
pub const MAX_BULK_OPERATIONS_PER_REGION: usize = MAX_IMPORTS_PER_REGION;

/// A new bulk operation's ARN:
/// `arn:aws:dynamodb:<region>:<account>:bulkoperation/<millis>-<id>`, built through the
/// same core ARN helper every other identifier here is minted with.
///
/// ACCOUNT-SCOPED rather than nested under the table it acts on: a bulk operation is a
/// resource of the account's own bulk-operation namespace — the listing that reports them
/// reaches every table's, and the table each one acts on is a member of the record rather
/// than a segment of its name.
///
/// The last segment is the instant the operation was requested, in zero-padded epoch
/// milliseconds, followed by a unique suffix: the instant alone does not identify an
/// operation, because two calls can land in the same millisecond. Minted ONCE, when the
/// operation is recorded, and stored on it — and because the fixed-width instant sits
/// inside it, ascending ARN order IS ascending request-instant order, which is the order a
/// listing pages through.
pub fn new_bulk_operation_arn(region: &str, requested_at: SystemTime) -> String {
    let millis = requested_at
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let unique = ::uuid::Uuid::new_v4().simple().to_string();
    bulk_operation_arn(
        region,
        &format!(
            "{millis:014}-{}",
            unique.get(..8).unwrap_or(unique.as_str())
        ),
    )
}

/// `arn:aws:dynamodb:<region>:<account>:bulk-operation/<id>`, built through the core's ARN
/// helper so the account segment is the canonical emulator account — the one form a bulk
/// operation of this endpoint is addressed by, which is both what [`new_bulk_operation_arn`]
/// mints and what [`check_bulk_operation_arn`] admits.
pub fn bulk_operation_arn(region: &str, id: &str) -> String {
    ::engine::emulator_arn(
        "dynamodb",
        region,
        &format!("{BULK_OPERATION_RESOURCE_TYPE}/{id}"),
    )
}

/// The SOURCE one bulk operation reads, with the members that RESOLVE settled: the bucket
/// owner, and the compression the objects are staged with.
///
/// A request that names no owner is reading a bucket of its OWN account — "if you omit this
/// value, DynamoDB uses the Amazon Web Services account ID of the requester"
/// (`InputS3Configuration$S3BucketOwner`) — and one that names no compression is reading
/// uncompressed objects — "if you don't specify a value, DynamoDB uses `NONE`"
/// (`$InputCompressionType`). Both members are optional in the REQUEST, not absent from the
/// resource, so each reader of the operation reports the value the task actually used. One
/// resolution, applied where the operation is recorded, exactly as the sibling import
/// resolves its own source ([`resolved_bucket_source`]), so every reader reports the same
/// source.
pub fn resolved_input_s3_configuration(requested: &InputS3Configuration) -> InputS3Configuration {
    InputS3Configuration {
        s3_bucket_owner: Some(resolved_bucket_owner(requested.s3_bucket_owner.as_deref())),
        input_compression_type: Some(
            requested
                .input_compression_type
                .clone()
                .unwrap_or_else(|| DEFAULT_INPUT_COMPRESSION_TYPE.to_string()),
        ),
        ..requested.clone()
    }
}

/// The DESTINATION it reports its outcomes into, with its bucket owner resolved the same way:
/// a request that names none is writing into a bucket of its own account
/// (`OutputS3Configuration$S3BucketOwner`).
pub fn resolved_output_s3_configuration(
    requested: &OutputS3Configuration,
) -> OutputS3Configuration {
    OutputS3Configuration {
        s3_bucket_owner: Some(resolved_bucket_owner(requested.s3_bucket_owner.as_deref())),
        ..requested.clone()
    }
}

/// The account a bucket is read from or written to: the one the request named, or the
/// requester's own where it named none.
fn resolved_bucket_owner(requested: Option<&str>) -> String {
    requested.map_or_else(
        || ::engine::emulator_account_id().to_string(),
        ToString::to_string,
    )
}

/// The `BulkOperationPerformanceTier` a bulk operation RUNS IN: the one the request asked
/// for, or the tier it defaults to where it asked for none — "if the start request omitted
/// this value, DynamoDB uses `STANDARD`" (`BulkOperationDescription$PerformanceTier`).
///
/// Resolved where the operation is REPORTED ([`BulkOperation::describe`]), so every reader
/// reports the tier the operation ran in rather than the absence of a request member, while
/// the record keeps what the request asked for — which is what a replayed `ClientToken` is
/// compared against ([`bulk_put_request_signature`]).
pub fn resolved_performance_tier(requested: Option<&str>) -> String {
    requested
        .unwrap_or(DEFAULT_BULK_OPERATION_PERFORMANCE_TIER)
        .to_string()
}

/// The tier a bulk operation runs in when the request names none
/// (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#BulkOperationPerformanceTier")` declares the two values, and
/// `BulkOperationDescription$PerformanceTier` states which one a request that omits it gets).
pub const DEFAULT_BULK_OPERATION_PERFORMANCE_TIER: &str = "STANDARD";

/// What two `StartBulkPutItems` requests have to agree on for a replayed `ClientToken` to
/// answer the operation it already started: EVERY member the request carries except the
/// token itself — the table, the source it reads, the location it reports into, the
/// write-unit ceiling and the performance tier.
///
/// One rendering of those members, so the comparison is member for member however deeply a
/// member nests, and a request that changes any of them is a conflicting replay rather than
/// a second operation. The members are compared as the request STATED them, except the one
/// that RESOLVES — the source's compression, resolved to the value its member defaults to,
/// so a request naming `NONE` and one naming no compression ask for the same operation.
pub fn bulk_put_request_signature(
    table_name: &str,
    input: &InputS3Configuration,
    output: &OutputS3Configuration,
    max_write_request_units: Option<i64>,
    performance_tier: Option<&str>,
) -> String {
    format!(
        "{:?}",
        (
            table_name,
            &input.s3_bucket,
            &input.s3_bucket_owner,
            &input.s3_key_prefix,
            &input.input_format,
            input
                .input_compression_type
                .as_deref()
                .unwrap_or(DEFAULT_INPUT_COMPRESSION_TYPE),
            (
                &output.s3_bucket,
                &output.s3_bucket_owner,
                &output.s3_key_prefix,
                &output.s3_sse_algorithm,
                &output.s3_sse_kms_key_id,
                &output.output_type,
            ),
            max_write_request_units,
            performance_tier,
        )
    )
}

/// How a bulk operation's `ClientToken`, re-used with a request the token does not stand
/// for ([`bulk_put_request_signature`]), is refused.
///
/// The modelled error says what happened — "DynamoDB rejected the request because you
/// retried a request with a different payload but with an idempotent token that was already
/// used" (`IdempotentParameterMismatchException`) — and the bulk-operation surface states it
/// in this one fixed sentence, which names the token's window and nothing of the request
/// that was sent or of the operation the token stands for. The sentence belongs to THIS
/// surface: the transactional operations state their own
/// ([`super::IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE`]) for the same modelled error.
pub const BULK_OPERATION_IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE: &str =
    "Specified idempotent token was already used with different request parameters within the \
     idempotency window";

/// What one bulk operation's writes added to one KIND of secondary index, as the usage
/// reports it: one entry per index the operation really wrote into, and NO map at all where
/// it wrote into none — "the bulk put bytes used on each global secondary index affected by
/// the operation" (`BulkOperationUsage$GlobalSecondaryIndexes`), so an index the operation did
/// not affect is not an entry reporting zero.
fn reported_index_bytes(
    metered: &BTreeMap<String, i64>,
) -> Option<::std::collections::HashMap<String, BulkOperationBytes>> {
    if metered.is_empty() {
        return None;
    }
    Some(
        metered
            .iter()
            .map(|(name, bytes)| {
                (
                    name.clone(),
                    BulkOperationBytes {
                        bulk_put_bytes: Some(*bytes),
                    },
                )
            })
            .collect(),
    )
}

/// One recorded bulk operation: what it wrote, into which table, and how far it got.
///
/// The status a reader REPORTS is derived at every read from the stored instants
/// ([`Self::status`]), the way an import's and a table's are, so the `IN_PROGRESS` ->
/// terminal transition the clock owes needs no write.
#[derive(Debug, Clone)]
pub struct BulkOperation {
    /// The ARN minted for this operation when it was recorded
    /// ([`new_bulk_operation_arn`]), which is also the key the store holds it under.
    pub arn: String,
    /// The region this operation lives in — the one the table it wrote into lives in,
    /// which is the scope every bulk-operation call resolves inside.
    pub region: String,
    /// The name of the table this operation wrote into, which a reader reports as the one
    /// entry of its `TableDetails` beside that table's own id.
    pub table_name: String,
    /// The `TableId` of that table, as the table was minted with it ([`Table`]'s `id`): "the
    /// name or ARN of the table associated with the bulk operation" and its id are what one
    /// `BulkOperationTableDetail` carries.
    pub table_id: String,
    /// The `ClientToken` the call that started it carried, or `None` where it carried
    /// none: what makes a repeated call answer this operation instead of starting a second
    /// one ([`BULK_OPERATION_CLIENT_TOKEN_WINDOW`]).
    pub client_token: Option<String>,
    /// The S3 location the call named as the source of its items, as it named it.
    pub input_s3_configuration: InputS3Configuration,
    /// The S3 location the call named for the operation's own outcome report — a member
    /// every request states (`StartBulkPutItems$OutputS3Configuration` is `@required`).
    pub output_s3_configuration: OutputS3Configuration,
    /// The write-unit ceiling the call asked the operation to run under, where it asked for
    /// one.
    pub max_write_request_units: Option<i64>,
    /// The performance tier the call asked the operation to run in, where it asked for one.
    pub performance_tier: Option<String>,
    /// "The number of input items that DynamoDB has processed"
    /// (`BulkOperationDescription$ProcessedItemCount`): every record the task READ, the ones
    /// it could not decode included.
    pub processed_item_count: i64,
    /// How many items LANDED in the table.
    pub written_item_count: i64,
    /// "The number of processed input items that failed because of parsing or validation
    /// errors" (`$FailedItemCount`): the records the task read and could not write.
    pub failed_item_count: i64,
    /// "The number of bytes that DynamoDB has read from the Amazon S3 input objects"
    /// (`$ProcessedInputBytes`): as far through the source as the records the task has
    /// processed carry it, which reaches the whole of it once the task is done
    /// ([`PendingBulkPut::processed_input_bytes`] is what advances it).
    pub processed_input_bytes: i64,
    /// "The total size of the data to be processed" (`$TotalInputBytes`): the bytes of the
    /// source objects the task read, which is known once the source has been read and is
    /// what [`Self::processed_input_bytes`] climbs towards. Zero for a source that could not
    /// be read at all, out of which no byte was ever read.
    pub total_input_bytes: i64,
    /// "The total number of bulk put bytes used by the operation"
    /// (`BulkOperationUsage$BulkPutBytes`): the item bytes the writes this operation made
    /// added to the table, as that table meters what it stores.
    pub bulk_put_bytes: i64,
    /// What those writes added to each GLOBAL secondary index of the table, keyed by index
    /// name — "the bulk put bytes used on each global secondary index affected by the
    /// operation" (`BulkOperationUsage$GlobalSecondaryIndexes`), metered where the writes were
    /// made ([`AppliedBulkPut::global_index_bytes`]).
    pub global_index_bytes: BTreeMap<String, i64>,
    /// The same, per LOCAL secondary index (`$LocalSecondaryIndexes`).
    pub local_index_bytes: BTreeMap<String, i64>,
    /// Why the task could not read its source at all, where it could not: the `FailureCode`
    /// and `FailureMessage` a FAILED operation reports, recorded on it so that every reader
    /// reports the same reason — in the one form this service records a staged source's
    /// failure in ([`ImportFailure`], which the import surface next door reports from).
    pub failure: Option<ImportFailure>,
    /// The instant the operation began, which a reader reports as its `StartTime`.
    pub started_at: SystemTime,
    /// The instant it is due to end: one load span after its task started work
    /// ([`bulk_put_load_span`]), which for a load no configured rate bounds is the span every
    /// clock-owed transition of this emulator takes ([`STATUS_TRANSITION`]). Before it the
    /// operation reports `IN_PROGRESS` and no end time; from it the status it settled into,
    /// and this instant as its end. A cancel moves it to one span after the cancel was asked
    /// for ([`Self::cancel`]).
    pub ended_at: SystemTime,
    /// The instant a CANCEL of this operation was asked for, or `None` where none was: what
    /// makes the span before [`Self::ended_at`] report `CANCELLING` rather than the
    /// `IN_PROGRESS` of an operation still doing its work.
    pub cancelled_at: Option<SystemTime>,
    /// The status it SETTLES INTO once that instant has passed: one of the
    /// `BulkOperationStatus` values the model declares.
    pub status: String,
}

impl BulkOperation {
    /// The `BulkOperationStatus` at `now`: a bulk operation runs for a span, so a caller
    /// that reads straight after the request still sees it running, and only then the
    /// status it settled into. An operation a cancel has been asked for reports `CANCELLING`
    /// over that span instead, because what it is doing until it stops is stopping.
    pub fn status(&self, now: SystemTime) -> &str {
        if now >= self.ended_at {
            self.status.as_str()
        } else if self.cancelled_at.is_some() {
            BULK_OPERATION_STATUS_CANCELLING
        } else {
            BULK_OPERATION_STATUS_IN_PROGRESS
        }
    }

    /// Whether this operation is still RUNNING at `now` — the one state a cancel can act on,
    /// since an operation whose span has elapsed has already reached its terminal status.
    pub fn is_running(&self, now: SystemTime) -> bool {
        now < self.ended_at
    }

    /// Stop this operation: from `now` it reports `CANCELLING`, and one transition span
    /// later the `CANCELLED` it settles into ([`STATUS_TRANSITION`]).
    ///
    /// The REASON it stopped is recorded with it, because "DynamoDB returns this value only
    /// when `BulkOperationStatus` is `FAILED` or `CANCELLED`" (`$FailureCode`): the work was
    /// stopped by the request that asked for it ([`BULK_OPERATION_FAILURE_REQUEST_CANCELLED`]),
    /// which is what every reader of the record reports from then on.
    ///
    /// IDEMPOTENT — an operation a cancel has already been asked for keeps the instant that
    /// cancel was asked at, so a repeated cancel does not push the instant it stops further
    /// out and two callers asking for one cancellation observe one.
    pub fn cancel(&mut self, now: SystemTime) {
        if self.cancelled_at.is_some() {
            return;
        }
        self.cancelled_at = Some(now);
        self.ended_at = now + STATUS_TRANSITION;
        self.status = BULK_OPERATION_STATUS_CANCELLED.to_string();
        self.failure = Some(ImportFailure {
            code: BULK_OPERATION_FAILURE_REQUEST_CANCELLED.to_string(),
            message: BULK_OPERATION_CANCELLED_MESSAGE.to_string(),
        });
    }

    /// Count one batch of applied records into this record's figures, and settle the status
    /// they decide ([`Self::settled_status`]).
    ///
    /// Every figure a reader reports of a RUNNING operation is what its task has counted so
    /// far — "the number of input items that DynamoDB has processed"
    /// (`$ProcessedItemCount`) — so the figures climb towards the staged total as the records
    /// are applied rather than appearing with the terminal status
    /// ([`ComAmazonawsDynamodbDynamodb20120810State::apply_due_bulk_put_records`] applies
    /// them).
    pub fn counted(&mut self, processed: i64, processed_input_bytes: i64, applied: &AppliedBulkPut) {
        self.processed_item_count = self.processed_item_count.saturating_add(processed);
        self.written_item_count = self
            .written_item_count
            .saturating_add(applied.written_item_count);
        self.failed_item_count = self
            .failed_item_count
            .saturating_add(applied.failed_item_count);
        self.bulk_put_bytes = self.bulk_put_bytes.saturating_add(applied.stored_bytes);
        for (name, bytes) in &applied.global_index_bytes {
            let held = self.global_index_bytes.entry(name.clone()).or_insert(0);
            *held = held.saturating_add(*bytes);
        }
        for (name, bytes) in &applied.local_index_bytes {
            let held = self.local_index_bytes.entry(name.clone()).or_insert(0);
            *held = held.saturating_add(*bytes);
        }
        self.processed_input_bytes = processed_input_bytes;
        self.status = self.settled_status().to_string();
    }

    /// Record that the task FAILED, with the reason it failed for: the status it settles into
    /// is that failure from then on, and every reader reports the reason beside it.
    ///
    /// An operation a caller already stopped keeps what stopped it: the cancel is the reason
    /// its work ended ([`Self::cancel`]), whatever the task ran into afterwards.
    pub fn failed_by(&mut self, failure: ImportFailure) {
        if self.cancelled_at.is_some() {
            return;
        }
        self.failure = Some(failure);
        self.status = BULK_OPERATION_STATUS_FAILED.to_string();
    }

    /// The terminal `BulkOperationStatus` this record's figures decide: a run a caller
    /// stopped is `CANCELLED`, one whose SOURCE or destination defeated it is `FAILED` with
    /// the reason beside it, and otherwise the status is decided by the records it could not
    /// PARSE OR VALIDATE and by nothing else — "the bulk operation finished without parsing
    /// or validation errors. Condition-check failures do not cause the operation to complete
    /// with errors" (`BulkOperationStatus`, COMPLETED), against "the bulk operation finished,
    /// but DynamoDB couldn't process at least one input item because of a parsing or
    /// validation error" (the same enum, COMPLETED_WITH_ERRORS).
    pub fn settled_status(&self) -> &'static str {
        if self.cancelled_at.is_some() {
            BULK_OPERATION_STATUS_CANCELLED
        } else if self.failure.is_some() {
            BULK_OPERATION_STATUS_FAILED
        } else if self.failed_item_count > 0 {
            BULK_OPERATION_STATUS_COMPLETED_WITH_ERRORS
        } else {
            BULK_OPERATION_STATUS_COMPLETED
        }
    }

    /// The instant this operation ENDED, or `None` while it is still running: no reader
    /// reports an end for work that has not finished.
    pub fn ended_at(&self, now: SystemTime) -> Option<SystemTime> {
        Some(self.ended_at).filter(|end| now >= *end)
    }

    /// Whether a repeated `ClientToken` still stands for this operation at `now`
    /// ([`BULK_OPERATION_CLIENT_TOKEN_WINDOW`]), measured from the instant it was
    /// requested.
    pub fn within_idempotency_window(&self, now: SystemTime) -> bool {
        now.duration_since(self.started_at)
            .is_ok_and(|elapsed| elapsed <= BULK_OPERATION_CLIENT_TOKEN_WINDOW)
    }

    /// What this operation was REQUESTED with, in the one form two requests are compared in
    /// ([`bulk_put_request_signature`]).
    pub fn request_signature(&self) -> String {
        bulk_put_request_signature(
            &self.table_name,
            &self.input_s3_configuration,
            &self.output_s3_configuration,
            self.max_write_request_units,
            self.performance_tier.as_deref(),
        )
    }

    /// This operation as `ListBulkOperations` reports it, as it stands at `now`: every
    /// member read from the record.
    pub fn summary(&self, now: SystemTime) -> BulkOperationSummary {
        BulkOperationSummary {
            bulk_operation_arn: self.arn.clone(),
            bulk_operation_status: self.status(now).to_string(),
            start_time: super::reported_date(self.started_at),
            end_time: self.ended_at(now).map(super::reported_date),
        }
    }

    /// This operation as the call that started it — and every call that replays its token, and
    /// its own describe — reports it, as it stands at `now`.
    ///
    /// The figures are what its task has COUNTED so far: they climb towards the staged total
    /// as the records are applied ([`Self::counted`]), and the source's total size is
    /// reported from the instant the source has been read, which is before the call that
    /// started the operation is answered — "DynamoDB omits this value until the initial
    /// input-size calculation completes" (`BulkOperationDescription$TotalInputBytes`). What a
    /// FINISHED task reports is reported only once it has finished: the usage of the writes
    /// it made, and the instant it ended.
    ///
    /// The failure is reported for the two statuses it belongs to: "DynamoDB returns this
    /// value only when `BulkOperationStatus` is `FAILED` or `CANCELLED`" (`$FailureCode`) —
    /// the recorded reason of an operation whose source or destination defeated it, and of
    /// one a caller stopped ([`Self::cancel`]). Every other status reports neither member,
    /// because nothing has stopped the work.
    pub fn describe(&self, now: SystemTime) -> BulkOperationDescription {
        let finished = self.ended_at(now).is_some();
        let status = self.status(now).to_string();
        let failed = self.failure.as_ref().filter(|_| {
            status == BULK_OPERATION_STATUS_FAILED || status == BULK_OPERATION_STATUS_CANCELLED
        });
        BulkOperationDescription {
            bulk_operation_arn: Some(self.arn.clone()),
            bulk_operation_status: Some(status),
            table_details: Some(vec![BulkOperationTableDetail {
                table_name: Some(self.table_name.clone()),
                table_id: Some(self.table_id.clone()),
            }]),
            client_token: self.client_token.clone(),
            input_s3_configuration: Some(self.input_s3_configuration.clone()),
            output_s3_configuration: Some(self.output_s3_configuration.clone()),
            start_time: Some(super::reported_date(self.started_at)),
            end_time: self.ended_at(now).map(super::reported_date),
            processed_item_count: self.processed_item_count,
            processed_input_bytes: Some(self.processed_input_bytes),
            total_input_bytes: Some(self.total_input_bytes),
            bulk_operation_usage: finished.then(|| vec![self.usage()]),
            failed_item_count: self.failed_item_count,
            failure_code: failed.map(|failure| failure.code.clone()),
            failure_message: failed.map(|failure| failure.message.clone()),
            max_write_request_units: self.max_write_request_units,
            performance_tier: Some(resolved_performance_tier(
                self.performance_tier.as_deref(),
            )),
        }
    }

    /// What this operation's writes USED, which a finished operation reports one entry of per
    /// table it wrote into — one, since a bulk put addresses one table.
    ///
    /// "The number of bulk put bytes for the table, excluding its indexes"
    /// (`BulkOperationUsage$Table`) is what the writes metered on the table itself, and
    /// "the total number of bulk put bytes used by the operation" (`$BulkPutBytes`) is that
    /// figure PLUS what they metered on its indexes — the two agree for a table that declares
    /// none.
    ///
    /// Beside them it reports what those same writes added to each secondary index the
    /// operation AFFECTED — "the bulk put bytes used on each global secondary index affected
    /// by the operation, keyed by index name" (`$GlobalSecondaryIndexes`, and
    /// `$LocalSecondaryIndexes` for the other kind) — which is the entry each index holds for
    /// the items that reached it ([`AppliedBulkPut::global_index_bytes`]). An index no written
    /// record reached is named by neither map, and a table with no secondary index reports
    /// neither map at all.
    fn usage(&self) -> BulkOperationUsage {
        let table_bytes = self.bulk_put_bytes;
        let index_bytes: i64 = self
            .global_index_bytes
            .values()
            .chain(self.local_index_bytes.values())
            .fold(0, |total, bytes| total.saturating_add(*bytes));
        BulkOperationUsage {
            table_name: Some(self.table_name.clone()),
            // "The total number of bulk put bytes used by the operation" (`$BulkPutBytes`) is
            // what the whole write cost — the table's own bytes AND the bytes its indexes
            // took, since "the number of bulk put bytes for the table" beside it is stated
            // "excluding its indexes" (`$Table`). So the total is the sum of the breakdown
            // reported under it, and the two figures agree for a table with no index.
            bulk_put_bytes: Some(table_bytes.saturating_add(index_bytes)),
            table: Some(BulkOperationBytes {
                bulk_put_bytes: Some(table_bytes),
            }),
            global_secondary_indexes: reported_index_bytes(&self.global_index_bytes),
            local_secondary_indexes: reported_index_bytes(&self.local_index_bytes),
            ..BulkOperationUsage::default()
        }
    }
}

impl ComAmazonawsDynamodbDynamodb20120810State {
    /// Every bulk operation of one region, in ascending ARN order, which is the scope a
    /// listing reports and the order it pages through.
    pub fn bulk_operations_in<'s>(
        &'s self,
        region: &'s str,
    ) -> impl Iterator<Item = &'s BulkOperation> + 's {
        self.bulk_operations
            .values()
            .filter(move |operation| operation.region == region)
    }

    /// How many bulk operations that region already holds — what
    /// [`MAX_BULK_OPERATIONS_PER_REGION`] is measured against.
    pub fn bulk_operation_count_in(&self, region: &str) -> usize {
        self.bulk_operations_in(region).count()
    }

    /// Record one bulk operation under the ARN minted for it.
    pub fn insert_bulk_operation(&mut self, operation: BulkOperation) {
        self.bulk_operations
            .insert(operation.arn.clone(), operation);
    }

    /// The bulk operation `arn` names in that region, or `None` where the account holds
    /// none under it.
    ///
    /// Scoped to the region the request reached, like every other bulk-operation lookup: an
    /// endpoint serves one region, so an ARN naming another names nothing it can reach.
    pub fn bulk_operation_in(&self, region: &str, arn: &str) -> Option<&BulkOperation> {
        self.bulk_operations
            .get(arn)
            .filter(|operation| operation.region == region)
    }

    /// The same operation, for the one call that CHANGES it ([`BulkOperation::cancel`]).
    pub fn bulk_operation_in_mut(
        &mut self,
        region: &str,
        arn: &str,
    ) -> Option<&mut BulkOperation> {
        self.bulk_operations
            .get_mut(arn)
            .filter(|operation| operation.region == region)
    }

    /// The bulk operation a `ClientToken` still stands for at `now` in that region, if any
    /// — what makes a repeated call idempotent rather than a second operation.
    ///
    /// Scoped to the region the request reached, like every other bulk-operation lookup: a
    /// token names an operation of the endpoint it was first used against.
    pub fn bulk_operation_for_client_token(
        &self,
        region: &str,
        client_token: &str,
        now: SystemTime,
    ) -> Option<&BulkOperation> {
        self.bulk_operations.values().rev().find(|operation| {
            operation.region == region
                && operation.client_token.as_deref() == Some(client_token)
                && operation.within_idempotency_window(now)
        })
    }
}
