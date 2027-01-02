// SPDX-License-Identifier: CC0-1.0

//! How every refusal a queue operation states is WORDED, and the values a queue is addressed
//! and identified by: one sentence per rule, built from the request and this account, so two
//! operations never word one refusal differently.

use super::*;

/// How long a record is in flight for a queue whose visibility timeout is
/// `visibility_timeout_seconds`.
pub fn visibility_timeout(visibility_timeout_seconds: i32) -> Duration {
    Duration::from_secs(u64::try_from(visibility_timeout_seconds).unwrap_or_default())
}

/// How an operation of the queue RECORD surface — the five batch operations and the two
/// receives, the ones that act on a queue's records — states that this account and region hold
/// no queue under the ARN the request named.
///
/// FIXED text: the sentence carries no part of the request and no part of this emulator's state
/// — neither the resource identifier the `QueueARN` named nor the account serving it — so a
/// queue that was never created, one whose removal has fallen due and one addressed in another
/// region, under another account or in another partition are all refused in the same words, and
/// the answer tells a caller nothing about what this account holds.
///
/// The queue CONTROL plane states the same miss in the sentence this service words a missing
/// resource of its own with ([`queue_not_found_message`]): what a refusal says is the recorded
/// answer of the operation it reached, and the two families answer differently.
pub const QUEUE_NOT_FOUND_MESSAGE: &str = "The specified queue does not exist.";

/// The resource identifier the `QueueARN` `identifier` carries — the segment after
/// `queue/`, which is what names the queue in a refusal that names one, since "the resource
/// identifier in the ARN is generated when the queue is created and is not derived from
/// QueueName" (`QueueDescription$QueueARN`) and the ARN is the only identifier a request
/// addresses a queue by.
pub fn queue_resource_in(identifier: &str) -> &str {
    identifier
        .rsplit_once('/')
        .map_or(identifier, |(_, resource)| resource)
}

/// How an operation of the queue CONTROL plane — the create, the reads, the update and the
/// delete — states that this account and region hold no queue under the ARN the request named,
/// worded the way this service words that error class for the other kinds of resource it holds
/// ([`channel_not_found_message`]). Built FROM the request and the account serving it.
///
/// The record surface answers its own, fixed sentence for the same miss
/// ([`QUEUE_NOT_FOUND_MESSAGE`]).
pub fn queue_not_found_message(identifier: &str) -> String {
    format!(
        "Queue {} under account {} not found.",
        queue_resource_in(identifier),
        ::engine::emulator_account_id()
    )
}

/// How a create refuses a name this account and region already hold a queue under: "The name
/// is scoped to the Amazon Web Services account and Region used by the request"
/// (`CreateQueueInput$QueueName`), which is the modelled "resource is not available for this
/// operation" refusal. Built FROM the request and this account.
pub fn queue_already_exists_message(queue_name: &str) -> String {
    format!(
        "Queue {queue_name} under account {} already exists.",
        ::engine::emulator_account_id()
    )
}

/// How an operation that needs a ready queue refuses one that is not ready yet: the rule
/// `ResourceInUseException` publishes ("The resource is not available for this operation. For
/// successful operation, the resource must be in the ACTIVE state"), worded the way this
/// service words that refusal for its other resources ([`channel_not_active_message`]) —
/// the queue named by the `QueueName` it is stored under, the account that holds it, and the
/// state it is in INSTEAD of `ACTIVE`.
pub fn queue_not_active_message(queue_name: &str, status: &str) -> String {
    format!(
        "Queue {queue_name} under account {} not {QUEUE_ACTIVE}, instead in state {status}.",
        ::engine::emulator_account_id()
    )
}

/// How a receive refuses a queue that is not delivering records: "A queue delivers records
/// while it is in the ACTIVE state" (`ReceiveQueueRecords`), and "A queue in the DELETING
/// state does not deliver records" (`DeleteQueue`). Built FROM the stored record, so the queue
/// and the state it is in name it.
pub fn queue_not_delivering_message(queue_name: &str, status: &str) -> String {
    format!(
        "Queue {queue_name} under account {} delivers records in state {QUEUE_ACTIVE}, \
         instead in state {status}.",
        ::engine::emulator_account_id()
    )
}

/// How a create refuses a queue this emulator has no room for: the ceilings
/// ([`MAX_QUEUES_PER_REGION`], [`MAX_QUEUES_TOTAL`]) are on what the store holds once the
/// request is served, so the refusal states what it already holds — the same sentence shape
/// the channel ceiling states ([`channel_ceiling_exceeded_message`]).
pub fn queue_ceiling_exceeded_message(held_in_region: usize, held: usize) -> String {
    format!(
        "this region holds {held_in_region} queues and this emulator {held}, and another \
         would exceed the {MAX_QUEUES_PER_REGION} queues one region and the \
         {MAX_QUEUES_TOTAL} queues this emulator may hold; delete one before creating another"
    )
}

/// How many data streams one queue delivers records from: "The list must contain exactly one
/// entry, because a queue delivers records from a single data stream"
/// (`CreateQueueInput$StreamConfigurationList`), which is the count the refusal below names.
pub const STREAMS_PER_QUEUE: usize = 1;

/// How a create refuses a `StreamConfigurationList` that does not name exactly one data stream.
///
/// FIXED text apart from that count: the sentence names the list in prose and the thing one
/// entry of it is, and carries no count and no value from the REQUEST, so a request naming two
/// entries and one naming ten are refused identically.
pub fn one_stream_per_queue_message() -> String {
    format!("The stream configuration list should contain exactly {STREAMS_PER_QUEUE} stream.")
}

/// How a create refuses an `AT_TIMESTAMP` starting position carrying no instant: the instant
/// "is required in that case" (`QueueStartingPosition$Timestamp`). FIXED text — it carries no
/// request- or state-derived value beyond the position type the rule is about.
pub const STARTING_POSITION_TIMESTAMP_REQUIRED_MESSAGE: &str =
    "StartingPosition.Timestamp is required with the AT_TIMESTAMP starting position type";

/// How a create refuses an instant on a starting position that takes none: "specifying it for
/// any other type returns a ValidationException" (`QueueStartingPosition$Timestamp`). Built
/// FROM the request, so the type at fault names it — the same sentence shape the other reader
/// of a position states ([`super::shard_reading`]).
pub fn starting_position_timestamp_unsupported_message(position_type: &str) -> String {
    format!(
        "StartingPosition.Timestamp can only be used with the \
         {QUEUE_STARTING_POSITION_AT_TIMESTAMP} starting position type, not with \
         {position_type}"
    )
}

/// How a create or an update refuses built-in dead-letter handling that names no receive
/// count: "If you specify it with a TargetType of BUILT_IN, you must also specify
/// MaxReceiveCount" (`QueueAttributes$DeadLetterConfiguration`), and "Required when TargetType
/// is BUILT_IN" (`DeadLetterConfiguration$MaxReceiveCount`).
///
/// RECORDED: entirely FIXED text — the member that is missing, the member whose value makes it
/// required, and that value, in the order AWS states them; it carries nothing of the request,
/// so a create and an update naming any other attributes beside it are refused in the same
/// words.
pub const MAX_RECEIVE_COUNT_REQUIRED_MESSAGE: &str =
    "MaxReceiveCount is required when DeadLetterConfiguration TargetType is BUILT_IN.";

/// How a delete of a STREAM refuses one that still carries queues: "You must delete every
/// queue on a data stream before you can delete the stream, or switch it from on-demand to
/// provisioned capacity mode" (`DeleteQueue`) — a queue on a stream is a dependency of that
/// stream, so the queues have to go first. Built FROM the stored record and this account, the
/// same way the channel dependency is worded ([`stream_has_channels_message`]).
pub fn stream_has_queues_message(stream_name: &str) -> String {
    format!(
        "Stream {stream_name} under account {} cannot be deleted because it is associated \
         with one or more queues. Delete all associated queues before deleting the stream.",
        ::engine::emulator_account_id()
    )
}

/// How a capacity-mode change refuses a stream that still carries queues, which is the other
/// half of the same documented rule: queues are "supported only on data streams in on-demand
/// capacity mode" (`CreateQueue`), so a stream carrying one cannot be switched to the
/// provisioned mode until they are deleted.
pub fn stream_has_queues_for_mode_change_message(stream_name: &str) -> String {
    format!(
        "Stream {stream_name} under account {} cannot be switched to {} capacity mode \
         because it is associated with one or more queues. Delete all associated queues \
         before switching the capacity mode of the stream.",
        ::engine::emulator_account_id(),
        capacity_mode_prose(STREAM_MODE_PROVISIONED),
    )
}

/// The sentence a queue record operation states for a receipt handle the addressed queue holds no
/// record under — one the service never minted, one a caller mangled, one whose delivery is over
/// and one another queue minted, a sibling queue of the same stream included, since a handle is
/// issued per delivery out of the queue that delivered — whose value is written as no handle a
/// receive hands out ([`written_as_a_receipt_handle_token`]).
///
/// RECORDED: entirely FIXED text — a value that is no such token is not quoted back, since there
/// is no handle in it to quote; the entry's own `ReceiptHandle` member is where a batching client
/// reads which entry was refused, and the `ErrorCode` beside it
/// ([`ENTRY_ERROR_CODE_INVALID_ARGUMENT`]) is what a client reads the class off.
pub const INPUT_RECEIPT_HANDLE_INVALID_MESSAGE: &str = "The input receipt handle is invalid.";

/// The sentence a queue record operation states for a value written AS one of the
/// opaque tokens a receive hands a handle out as ([`receipt_handle`]) that the addressed queue
/// holds no record under: it reads as a handle, so the answer quotes it back.
///
/// RECORDED: fixed text around ONE variable part, the value the entry carried spelled exactly as
/// the request wrote it — taken from the request and from nothing else. Recorded on both record
/// paths of every batch of the surface.
pub fn receipt_handle_is_not_a_valid_handle_message(handle: &str) -> String {
    format!("The input receipt handle \"{handle}\" is not a valid receipt handle.")
}

/// Whether `value` is written AS one of the opaque tokens a receive hands a receipt handle out as
/// — the base64 encoding of a derived identifier ([`receipt_handle`]), so a non-empty value drawn
/// entirely from that codec's alphabet: the ASCII alphanumerics and the three symbols base64 adds
/// to them.
///
/// A test of the value's FORM alone, which is all the two sentences of the surface are selected
/// on: whether this queue ever ISSUED the value is a different question, answered by the records
/// it holds, and no operation reads that question into its own sentence.
pub fn written_as_a_receipt_handle_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '+' | '/' | '='))
}

/// The sentence a queue record operation states for a receipt handle the addressed queue
/// holds no record under, selected on the FORM of the value the entry carried and on nothing else:
/// a value written as one of the tokens a receive hands out earns the quoted-handle sentence
/// ([`receipt_handle_is_not_a_valid_handle_message`]), and every other value the fixed
/// invalid-input sentence ([`INPUT_RECEIPT_HANDLE_INVALID_MESSAGE`]).
///
/// RECORDED on the visibility-update and RESTORE family with the same two templates, so which path
/// the operation addresses is not an input to the choice, and neither is how many entries the batch
/// carried — the choice is made per entry, from the entry's own value. The dead-letter
/// acknowledgement words that fault as a CLASS instead
/// ([`dead_letter_acknowledgement_entry_message`]).
pub fn unresolvable_receipt_handle_message(handle: &str) -> String {
    if written_as_a_receipt_handle_token(handle) {
        receipt_handle_is_not_a_valid_handle_message(handle)
    } else {
        INPUT_RECEIPT_HANDLE_INVALID_MESSAGE.to_string()
    }
}

/// How a visibility update states the OTHER fault a receipt handle can carry: the handle is one
/// this queue issued ([`Queue::issued_handle`]) and the record it named is no longer one a
/// visibility change can reach — it has been acknowledged, or the delivery the handle was issued
/// for is over and a later delivery has its own handle.
///
/// A different fact from [`unresolvable_receipt_handle_message`], and the two mean opposite things
/// to a consumer: an invalid handle says the value never addressed a record of this queue, while
/// this one says it did and the record has since left flight — the benign race of a worker
/// extending a lease a sibling has already ended. FIXED text as well: the entry reports the
/// handle it carried in its own member, so the sentence quotes nothing.
pub const RECORD_NOT_AVAILABLE_FOR_VISIBILITY_MESSAGE: &str =
    "The record does not exist or is not available for visibility timeout update.";

/// How a batch entry of the queue record surface states that the handle it carried names a record
/// this queue holds on its OTHER record path — the handle is live, and it is the other operation of
/// the pair that addresses the record it names.
///
/// RECORDED on the dead-letter acknowledgement of a record the queue is still delivering on its
/// receive path: fixed text naming the receive that serves the path the record is on, which is
/// where its handle came from. The entry is reported under
/// [`ENTRY_ERROR_CODE_INVALID_ARGUMENT`] like every other fault about the VALUE an entry carried,
/// and the record it names is left exactly as it was, so the same handle still works through the
/// operation that addresses that path.
///
/// THE one owner of it for both directions and for every batch operation of the surface, so the
/// live and the dead-letter batch cannot word one entry failure differently.
pub fn receipt_handle_of_the_other_path_message(path: QueueRecordPath) -> String {
    format!(
        "The receipt handle was returned by {}.",
        path.receive_operation()
    )
}

/// The sentence ANY queue record operation reports for a receipt handle the operation could not
/// act on: the sentence the value's own FORM earns for a handle the addressed queue
/// holds no record under ([`unresolvable_receipt_handle_message`]), and the other-path sentence
/// for one whose record the other operation of the pair addresses.
///
/// `failure` is how the entry ended and `handle` the value it carried; the record path the
/// operation addresses reaches the wording only through `failure`, and the value only through the
/// unresolvable-handle choice, which is read off its form alone.
///
/// THE one owner of the entry message for the batches that word this fault PER VALUE — the
/// live-path acknowledgement, the two visibility updates and the restore — so no two of them word
/// one entry failure differently. The DEAD-LETTER acknowledgement words that fault as a CLASS
/// instead and has its own owner ([`dead_letter_acknowledgement_entry_message`]).
pub fn record_entry_failure_message(failure: RecordEntry, handle: &str) -> String {
    match failure {
        RecordEntry::OnTheOtherPath(on) => receipt_handle_of_the_other_path_message(on),
        RecordEntry::Done | RecordEntry::HandleNotValid => {
            unresolvable_receipt_handle_message(handle)
        }
    }
}

/// The sentence the DEAD-LETTER acknowledgement states for a receipt handle it could not act on
/// — one the service never minted, one a caller mangled, one whose delivery is over, one another
/// queue minted, and one the addressed queue holds no dead-letter record under at all.
///
/// RECORDED: entirely FIXED text, quoting no value back, whatever the handle an entry carried is
/// written like — a value drawn from the token alphabet a receive hands a handle out in earns this
/// same sentence as one that is not, so the value's FORM selects nothing here. The entry's own
/// `ReceiptHandle` member is where a batching client reads WHICH entry was refused, and the
/// `ErrorCode` beside it ([`ENTRY_ERROR_CODE_INVALID_ARGUMENT`]) is what it reads the class off, so
/// the sentence states the class alone.
pub const DEAD_LETTER_RECEIPT_HANDLE_NOT_VALID_MESSAGE: &str = "The receipt handle is not valid.";

/// The sentence ONE entry of the DEAD-LETTER acknowledgement carries for a record it could not
/// acknowledge: the other-path sentence for a handle whose record the queue is still delivering on
/// its receive path ([`receipt_handle_of_the_other_path_message`]), and the one fixed sentence that
/// operation states for every handle it holds no dead-letter record under
/// ([`DEAD_LETTER_RECEIPT_HANDLE_NOT_VALID_MESSAGE`]).
///
/// Kept apart from [`record_entry_failure_message`], which the live-path acknowledgement, the
/// visibility updates and the restore state, because the two families do not word that fault alike:
/// this one states the class in one sentence, while those select a sentence on the FORM of the value
/// the entry carried ([`unresolvable_receipt_handle_message`]). Which sentence an entry earns is
/// decided per entry and in neither family by how many entries the batch carried or where in it the
/// entry sat. The two owners differ in that one arm alone, so they collapse into one the moment the
/// other four batches are recorded stating this same sentence.
pub fn dead_letter_acknowledgement_entry_message(failure: RecordEntry) -> String {
    match failure {
        RecordEntry::OnTheOtherPath(on) => receipt_handle_of_the_other_path_message(on),
        RecordEntry::Done | RecordEntry::HandleNotValid => {
            DEAD_LETTER_RECEIPT_HANDLE_NOT_VALID_MESSAGE.to_string()
        }
    }
}

/// The member a queue listing resumes a page at, as the model names it
/// (`ListQueuesInput$NextToken`): "The NextToken returned by a previous ListQueues request. Use
/// it to retrieve the next page of queue summaries."
pub const LIST_QUEUES_NEXT_TOKEN_PARAMETER: &str = "NextToken";

/// The member a queue listing narrows itself by, as the model names it
/// (`ListQueuesInput$StreamFilter`): "Lists only the queues created on the specified data
/// stream."
pub const LIST_QUEUES_STREAM_FILTER_PARAMETER: &str = "StreamFilter";

/// How a queue listing refuses a request carrying BOTH of those members.
///
/// RECORDED: a cursor already names the listing it resumes — the page it was issued for, filter
/// and all — so the two are alternatives rather than a pair, and a request carrying both is
/// refused instead of being served a page under one of them. FIXED text: it names the two
/// members as the API spells them and carries no value from the request, so a token of any
/// shape beside a filter naming any stream is refused in the same words.
pub fn next_token_and_stream_filter_message() -> String {
    format!(
        "{LIST_QUEUES_NEXT_TOKEN_PARAMETER} and {LIST_QUEUES_STREAM_FILTER_PARAMETER} cannot be \
         provided together."
    )
}

/// The longest a receipt handle a request carries may be, as its own member declares
/// (`smithy_query(query="shape",shape="ReceiptHandle")` -> `@length` 1..1024).
pub const MAX_RECEIPT_HANDLE_LENGTH: usize = 1024;

/// The `ErrorCode` a batch entry carries when its receipt handle is not one the queue holds a
/// record under: one of "ResourceNotFoundException, InvalidArgumentException,
/// ThrottlingException, or InternalFailureException"
/// (`AcknowledgeQueueRecordsErrorEntry$ErrorCode`), and the one of them that is about the VALUE
/// the entry carried — the queue the request named was found, so what the entry reports is its
/// own argument and not a missing resource.
pub const ENTRY_ERROR_CODE_INVALID_ARGUMENT: &str = "InvalidArgumentException";

/// The member a batch entry of a visibility update carries its new timeout in, as the API
/// spells it (`UpdateQueueRecordsVisibilityRequestEntry$VisibilityTimeoutSeconds` and its
/// dead-letter sibling).
pub const VISIBILITY_TIMEOUT_SECONDS_PARAMETER: &str = "VisibilityTimeoutSeconds";

/// How a batch entry of a visibility update states that the timeout it carried is outside the
/// range its member admits ([`MIN_VISIBILITY_TIMEOUT_SECONDS`],
/// [`MAX_VISIBILITY_TIMEOUT_SECONDS`]).
///
/// The parameter-value sentence this tree states a refused parameter value in
/// (`service_common::validation_message::parameter_value_refusal`), carrying the value the entry
/// asked for — a caller comparing the echo against what it sent reads its own value — the member
/// as the API spells it, and the interval that member publishes, which comes off the model and
/// never off one request. Reported for the ENTRY beside
/// [`ENTRY_ERROR_CODE_INVALID_ARGUMENT`], because the bound belongs to a member INSIDE an entry
/// and "the result for each entry is reported individually in the response"
/// (`UpdateQueueRecordsVisibility`).
pub fn visibility_timeout_outside_its_range_message(visibility_timeout_seconds: i32) -> String {
    ::service_common::validation_message::parameter_value_refusal(
        VISIBILITY_TIMEOUT_SECONDS_PARAMETER,
        &visibility_timeout_seconds.to_string(),
        &format!(
            "{VISIBILITY_TIMEOUT_SECONDS_PARAMETER} must be an integer between \
             {MIN_VISIBILITY_TIMEOUT_SECONDS} and {MAX_VISIBILITY_TIMEOUT_SECONDS}."
        ),
    )
}

/// How a batch entry of a visibility update states that the timeout it carried, while inside the
/// range its member admits, would take the record's TOTAL time in flight past the longest one
/// delivery may hold it ([`MAX_VISIBILITY_TIMEOUT_SECONDS`]).
///
/// The same parameter-value sentence a value outside the member's range earns
/// ([`visibility_timeout_outside_its_range_message`]) with the other reason: the value the entry
/// asked for, the member as the API spells it, and the limit, which comes off the model and never
/// off one request.
pub fn visibility_timeout_total_beyond_the_limit_message(visibility_timeout_seconds: i32) -> String {
    ::service_common::validation_message::parameter_value_refusal(
        VISIBILITY_TIMEOUT_SECONDS_PARAMETER,
        &visibility_timeout_seconds.to_string(),
        &format!(
            "Total {VISIBILITY_TIMEOUT_SECONDS_PARAMETER} for the record is beyond the limit \
             [{MAX_VISIBILITY_TIMEOUT_SECONDS} seconds]."
        ),
    )
}

/// The stored instant the timestamp `at` a REQUEST carried names, or `None` when that
/// timestamp names no instant this emulator can hold.
///
/// Two rejections, both of a value a caller controls: one too far from the epoch to be a
/// millisecond count at all ([`requested_millis`]), and one so far from it that the instant it
/// names cannot be represented on this host — the add is CHECKED, because a request-controlled
/// addend reaching the panicking operator would unwind the handler.
///
/// ONE rule for every queue member that carries an epoch date, so the create and any later
/// reader read one the same way.
pub fn requested_instant(at: ::aws_smithy_types::DateTime) -> Option<SystemTime> {
    let millis = u64::try_from(requested_millis(at)?).ok()?;
    UNIX_EPOCH.checked_add(Duration::from_millis(millis))
}

/// The ARN a queue created in `region` at `created_at` under `name` is addressed by, inside the
/// `QueueARN` pattern (`^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$`).
///
/// "The resource identifier in the ARN is generated when the queue is created and is not
/// derived from QueueName" (`QueueDescription$QueueARN`), so the resource segment is an
/// identifier DERIVED from what identifies the queue — its region, its name and the instant it
/// was created at — through a digest crate, the same way a channel's id is
/// ([`channel_id`]): two queues differ, a name re-created after a delete differs from the
/// queue it replaces, and the value a read reports never changes. Nothing here authenticates
/// or protects anything; the digest is only how the three parts are folded into one short id.
pub fn queue_arn(region: &str, name: &str, created_at: SystemTime) -> String {
    let seed = format!("queue/{region}/{name}/{}", epoch_millis(created_at));
    let digest = <::sha2::Sha256 as ::sha2::Digest>::digest(seed.as_bytes());
    ::engine::emulator_arn(
        SERVICE_ARN_NAMESPACE,
        region,
        &format!("queue/{}", ::hex::encode(&digest[..RECORD_ID_DIGEST_BYTES])),
    )
}

/// The `RecordId` of the stream record `sequence_number` names on `shard_id` of the stream
/// `stream_arn` names: "This value stays the same across every delivery of the record, and it
/// is the same in every queue on the stream that delivers the record"
/// (`QueueRecord$RecordId`), so it is derived from the record's place in the STREAM and from
/// nothing of the queue. Hex-encoded, which is inside the member's `^[a-z0-9]+$` pattern and
/// its `@length` of 1..64.
pub fn record_id(stream_arn: &str, shard_id: &str, sequence_number: &str) -> String {
    let seed = format!("{stream_arn}/{shard_id}/{sequence_number}");
    let digest = <::sha2::Sha256 as ::sha2::Digest>::digest(seed.as_bytes());
    ::hex::encode(&digest[..RECORD_ID_DIGEST_BYTES])
}

/// The receipt handle the `deliveries`-th delivery of the record `record_id` names out of the
/// queue `queue_arn` names is issued under: "The identifier you use to acknowledge this
/// record, change its visibility, or restore it after it becomes a dead-letter record. A new
/// receipt handle is issued each time the record is received"
/// (`QueueRecord$ReceiptHandle`), inside its modelled `@length` of 1..1024.
///
/// Opaque to a client, and derived from the queue, the record and which delivery it is, so no
/// two deliveries of one record share a handle and a handle of one queue names nothing in
/// another.
///
/// Handed out as ONE encoded token — the base64 encoding of the identifier the digest folds those
/// three into. A value a request carries is matched against the handles the queue holds and
/// against nothing else: how it is WRITTEN selects no record, only which sentence the batch that
/// could not resolve it states ([`unresolvable_receipt_handle_message`],
/// [`written_as_a_receipt_handle_token`]). What the handles this queue ISSUED decide is the other
/// sentence a visibility update states ([`RECORD_NOT_AVAILABLE_FOR_VISIBILITY_MESSAGE`]).
pub fn receipt_handle(queue_arn: &str, record_id: &str, deliveries: u64) -> String {
    let seed = format!("{queue_arn}/{record_id}/{deliveries}");
    let digest = <::sha2::Sha256 as ::sha2::Digest>::digest(seed.as_bytes());
    ::aws_smithy_types::base64::encode(::hex::encode(digest))
}
