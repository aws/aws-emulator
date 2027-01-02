// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-sqs-amazonsqs service.
//!
//! The queue is this service's primary resource: `CreateQueue` allocates one,
//! `GetQueueUrl` resolves it by name, `GetQueueAttributes` reports it,
//! `SetQueueAttributes` changes it and `DeleteQueue` removes it, all against the SAME
//! [`Queue`] record in [`ComAmazonawsSqsAmazonsqsState::queues`], so a create is
//! observable by every later read and an attribute change by every later report.
//!
//! # One namespace per region
//!
//! A queue belongs to the region the call that created it addressed ([`Queue::region`],
//! taken from the request's SigV4 credential scope by [`request_region`]), and the store
//! is keyed by that region together with the queue's name: a queue name "is unique within
//! the scope of your queues" of one region, so the same name created against a second
//! region is a second, independent queue and each delivers only its own messages.
//! Everything that resolves a queue takes that region —
//! [`ComAmazonawsSqsAmazonsqsState::queue`], [`ComAmazonawsSqsAmazonsqsState::queue_mut`],
//! [`ComAmazonawsSqsAmazonsqsState::queue_by_url`] and
//! [`ComAmazonawsSqsAmazonsqsState::queues_in`] — so a call signed for one region resolves
//! nothing another region holds, and the region the queue lives in is the one its ARN
//! carries ([`queue_arn`]). An ARN a request supplies is read the same way
//! ([`parse_queue_arn`]): one naming another region names no queue here, and one naming no
//! region at all is read in the region the call addressed — which is why neither a
//! dead-letter target nor a message movement task can span two regions.
//!
//! The record is the stored half; the wire half (the `Attributes` map
//! `GetQueueAttributes` returns) is PROJECTED from it by
//! [`Queue::reported_attributes`], so no handler assembles a response member by hand.
//! Server-side encryption is part of that projection: which of the two mutually
//! exclusive options a queue is on, and what it therefore reports, lives in
//! [`encryption`], as does the KMS permission a call that uses the queue's key needs.
//!
//! # The message plane
//!
//! A queue also HOLDS its messages: [`Queue::messages`] is the arrival-order deque
//! `SendMessage` appends to and `ReceiveMessage` hands out of, and [`Queue::handles`]
//! maps the receipt handle a receive minted to the message it names, which is what
//! `DeleteMessage` resolves — and [`Queue::deleted_handles`] remembers the handles a
//! delete has already consumed, so repeating a delete that succeeded is idempotent
//! rather than refused. HANDING a message over is [`Queue::hand_over`], the one path
//! every consumer of a queue takes — this service's own `ReceiveMessage` and a poller
//! another service runs over the same queue — so what one delivery does to a message's
//! counts, its visibility and its receipt handle is stated once. A handle is not an opaque
//! value with no provenance: it carries
//! the queue incarnation that minted it ([`Queue::mint_receipt_handle`]), so
//! [`ComAmazonawsSqsAmazonsqsState::receipt_handle_origin`] can tell this queue's own
//! handle from one another queue issued and from one a deleted incarnation issued, which
//! are three refusals a caller recovers from differently. Visibility and retention are
//! evaluated against the clock
//! by [`Queue::materialise_due`], so the three `ApproximateNumberOfMessages*`
//! attributes are counts over real state rather than made-up values. A message carries
//! the visibility timeout it was RECEIVED under, so a later change to the queue's
//! attribute spares it, while a FIFO queue's delay is re-derived from the queue's
//! current value by [`Queue::reapply_delay_seconds`], which is where the
//! FIFO-versus-standard retroactivity of `DelaySeconds` lives.
//!
//! Which of those messages a receive may hand over is [`Queue::delivery_order`]: on a
//! standard queue whatever is visible, and on a FIFO queue each message group in strict
//! send order, with a group held while any of its messages is in flight. A FIFO send also
//! remembers the
//! deduplication token it accepted a message under, in [`Queue::deduplication`], so a
//! resend inside the interval is accepted without delivering a second copy, and
//! sequences the message from [`Queue::sequenced`].
//!
//! A FIFO RECEIVE is idempotent the same way: the batch it handed over under a
//! `ReceiveRequestAttemptId` is remembered in [`Queue::receive_attempts`], so a retry
//! carrying that same token hands the identical messages and receipt handles back
//! instead of a second, different batch.
//!
//! `PurgeQueue` empties that plane through [`Queue::purge`]: the messages, the receipt
//! handles naming them, the remembered receive attempts that named them and the
//! deduplication tokens that would suppress a resend all go, and the instant of the
//! purge is remembered, so a further purge inside [`PURGE_QUEUE_INTERVAL`] of it is
//! refused ([`Queue::purge_in_progress`]).
//!
//! # Dead-letter redrive
//!
//! A queue whose `RedrivePolicy` names a dead-letter target only lets a message be
//! delivered as many times as that policy's count allows: once a message has had them
//! all, the next receive on that queue moves it to the target queue instead of handing it
//! over again ([`ComAmazonawsSqsAmazonsqsState::dead_letter_due`], over
//! [`Queue::dead_letter_target`]). The message keeps its identity and its receive count —
//! it is the same message in another queue — and is visible there at once, so the source
//! queue's `ApproximateNumberOfMessages` falls as the target's rises and the move task
//! below has something to drive back.
//!
//! That configuration is judged when it is WRITTEN, so no queue is left carrying one no
//! redrive could ever act on: the document itself against what the attribute documents —
//! both of its members, a count inside the range that member publishes and a target of this
//! account and region ([`redrive_policy_refusal`]) — and the PAIR it links against the
//! queue the target names and its type
//! ([`ComAmazonawsSqsAmazonsqsState::dead_letter_target_refusal`]). What
//! is stored and reported is the canonical rendering of the document
//! ([`canonical_redrive_document`]), not the caller's own spelling of it.
//!
//! # Dead-letter redrive permission
//!
//! WHICH queues may drive their messages to a dead-letter queue is that queue's own
//! `RedriveAllowPolicy` to say ([`Queue::admits_dead_letter_source`]), and both paths that
//! would make a queue a source of it ask: the write that associates the pair
//! ([`ComAmazonawsSqsAmazonsqsState::redrive_allow_policy_refusal`], from `CreateQueue` and
//! `SetQueueAttributes`) and every automatic move out of an already associated source queue
//! ([`ComAmazonawsSqsAmazonsqsState::dead_letter_due`]) — so a permission tightened after
//! the wiring was made governs the next move as well. The permission DOCUMENT is judged when
//! it is written, like the redrive document above: a `sourceQueueArns` entry naming another
//! region's queue names a source this queue could never have, so it is refused rather than
//! stored ([`redrive_allow_policy_document_refusal`]).
//!
//! # Message movement tasks
//!
//! `StartMessageMoveTask` records a [`MessageMoveTask`] in
//! [`ComAmazonawsSqsAmazonsqsState::message_move_tasks`] and the TASK does the moving, over
//! its own schedule: [`ComAmazonawsSqsAmazonsqsState::advance_message_move_tasks`] takes
//! what the source queue can hand out as each message's slot comes round, counts it on the
//! record and marks the task completed once that queue holds nothing more. Every reader
//! applies what was already due before it reports, so a `COMPLETED` status is only ever
//! reported over a drain that really happened and no two readers disagree about a task's
//! progress. `ListMessageMoveTasks` reports those records through
//! [`ComAmazonawsSqsAmazonsqsState::reported_message_move_tasks`], which projects the
//! wire entry from the record exactly as
//! [`Queue::reported_attributes`] projects a queue's attributes — including which of that
//! entry's members are populated at all, each one only in the condition the member is
//! documented for.
//!
//! `CancelMessageMoveTask` stops such a task through
//! [`ComAmazonawsSqsAmazonsqsState::cancel_message_move_task`]: what the task has not moved
//! is still the source queue's own, so the cancellation instant recorded on the task is all
//! every later reader needs to report its status and its progress.
//!
//! # Queue permissions
//!
//! A permission is a statement of the queue's own `Policy` attribute rather than a
//! record beside it: `AddPermission` "generates a policy", so
//! [`Queue::granted_policy`] assembles the document the grant leaves the queue
//! carrying and [`Queue::revoke_permission`] takes the statement a label identifies
//! back out of it. Every grant is therefore reported by `GetQueueAttributes` and
//! replaced by an uploaded `SetQueueAttributes` policy, because there is only ever one
//! policy. The document either of them assembles carries the ENVELOPE this service writes
//! around the statements it holds, in the one rendering a queue policy is written out in
//! ([`policy_document`]).
//!
//! # The backlog a client watches
//!
//! Those same three counts are also a published measurement: [`queue_depth_metrics`] samples
//! each queue's `(visible, in flight, delayed)` split, and the age of the oldest message it
//! can deliver, into the CloudWatch metric store as the `AWS/SQS` series dimensioned by the
//! queue's name, so a queue-depth dashboard and a backlog alarm read the depth this store
//! really holds. Beside them it counts what the data plane DID — the messages sent, received
//! and deleted, and the polls that got nothing ([`Queue::count_traffic`]). Both are published
//! off the answer by the one seam every request passes through, and the readings are taken by
//! the clock as well, because a delay or a visibility timeout lapsing moves a message between
//! two of those series with nobody calling.
//!
//! Everything a caller can make this in-memory store hold is bounded — see the
//! "Store bounds" section — and a bound is REFUSED rather than enforced by eviction,
//! because dropping a message a client was told had been accepted would lose it.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::time::{Duration, SystemTime};

use md5::{Digest, Md5};
use sha2::Sha256;

pub mod encryption;
/// The data key a queue on a customer managed KMS key seals its messages under: where it
/// comes from, how long it is reused before this service calls KMS again, and what the
/// account's audit record says about each of those calls.
pub mod data_keys;
pub use data_keys::{MessageDataKey, QueueDataKey};

use crate::ops::types::{
    InvalidAttributeName, InvalidAttributeValue, ListMessageMoveTasksResultEntry,
    MessageAttributeValue, MessageSystemAttributeValue, QueueDoesNotExist, ReceiptHandleIsInvalid,
    ResourceNotFoundException, UnsupportedOperation,
    MESSAGE_SYSTEM_ATTRIBUTE_NAME_FOR_SENDS_VALUES, QUEUE_ATTRIBUTE_NAME_VALUES,
};

/// The `Attributes` map a call hands this store, as the two calls that take one carry it:
/// entries in the order the REQUEST wrote them, which is part of what decides which of several
/// faulty attributes such a call is refused for ([`validate_attributes`]).
pub type AttributeMap = crate::ops::types::insertion_ordered::HashMap<String, String>;

/// Whether the policies in force let a request act on the queue it addresses — the gate
/// every operation that acts on a queue runs before it reports or changes anything — and
/// what a `Policy` attribute value has to look like to be stored at all.
pub mod authorization;
/// What a message attribute a send supplies has to look like, name and typed value alike.
mod message_attributes;
/// When a consumer waiting for this store's next message is told that one is there.
pub mod message_arrivals;
/// When a queue next owes a consumer a message the clock has not made available yet: the
/// nearest delay or visibility hold a long poll has to be answered at.
pub mod message_availability;
/// The bounds a queue policy is held to, and the wording of every refusal a grant or a
/// revoke answers with.
mod permissions;
/// How a queue's access policy is written out: the one rendering of a policy document this
/// service stores, and therefore the one every read of the attribute reports.
pub mod policy_document;
/// The published counts a submitted `Policy` document is held to — statements, and the
/// principals, actions and conditions of each statement — and the wording of the refusal each
/// one answers with.
pub mod policy_limits;
/// The url this service reports for a queue, and what a value supplied where a `QueueUrl`
/// is expected addresses.
pub mod queue_addressing;
/// The `AWS/SQS` series a queue publishes about itself: the backlog gauges it is sampled into
/// and the counters its data-plane calls are counted into, with the clock that keeps taking
/// those readings.
pub mod queue_depth_metrics;
/// Whether the regional endpoint a request reached serves this account at all: the Region
/// opt-in the Account API owns, read ahead of every operation.
pub mod region_opt_in;
/// The two redrive attributes a queue carries, and what each document has to look like to
/// be stored at all.
mod redrive;
/// Whether a send is a delivery another service is handing the queue as its own service
/// principal, on behalf of one of its own resources, rather than a client's own request.
pub mod service_delivery;
/// What a stored queue `Policy` naming an IAM entity of this account reads back as once that
/// entity is no longer held at the ARN the statement was written with.
pub mod stored_policy_principals;
/// How this endpoint names a credential that resolves to no principal of this account, for
/// every front-door refusal that states one.
pub mod unresolved_credential;
/// The wording of every parameter-level and attribute-level refusal this service answers,
/// and the checks that raise them.
mod refusals;
mod message_move_tasks;
pub use message_move_tasks::*;
pub use refusals::*;
pub use message_arrivals::*;
pub use message_attributes::*;
pub use permissions::*;
pub use policy_document::*;
pub use policy_limits::*;
pub use queue_addressing::*;
pub use queue_depth_metrics::*;
pub use redrive::*;

/// The region an ARN carries when the request names none (an unsigned call, which
/// carries no SigV4 credential scope). Matches the region the emulator's own
/// generated config defaults to.
pub const DEFAULT_REGION: &str = "us-east-1";

/// This service's ARN namespace / SigV4 signing name, as `smithy_query(query =
/// "service_info")` reports it (`arnNamespace: sqs`, `sigv4Name: sqs`) — the
/// `service` segment of every queue ARN.
pub const ARN_SERVICE: &str = "sqs";

/// The longest queue name `CreateQueue` accepts: "A queue name can have up to 80
/// characters" (`CreateQueueRequest$QueueName` docs).
pub const MAX_QUEUE_NAME_LENGTH: usize = 80;

/// The first character of `body` that a message body may not hold, if any.
///
/// The accepted set is `SendMessage`'s own: "The following Unicode characters are
/// allowed ... #x9 | #xA | #xD | #x20 to #xD7FF | #xE000 to #xFFFD | #x10000 to
/// #x10FFFF". A Rust `char` can never be a surrogate, so the #xD800–#xDFFF gap between
/// the third and fourth range needs no arm of its own. A body holding anything else is
/// what `SendMessage` answers with the modelled `InvalidMessageContents`.
pub fn invalid_body_character(body: &str) -> Option<char> {
    body.chars().find(|character| {
        !matches!(*character,
            '\u{9}' | '\u{A}' | '\u{D}'
            | '\u{20}'..='\u{D7FF}'
            | '\u{E000}'..='\u{FFFD}'
            | '\u{10000}'..='\u{10FFFF}')
    })
}

/// How a refusal states that the body holds `character`, which is outside the allowed
/// set: the character that was found, as the code point the published set is written
/// in, and that set.
///
/// One wording for every call that takes a message body, so `SendMessage` and a
/// `SendMessageBatch` entry cannot drift on how they state the same defect.
pub fn invalid_body_character_message(character: char) -> String {
    format!(
        "Invalid binary character '#x{:X}' was found in the message body, the set of allowed \
         characters is #x9 | #xA | #xD | [#x20-#xD7FF] | [#xE000-#xFFFD] | [#x10000-#x10FFFF].",
        character as u32
    )
}

/// The suffix a FIFO queue's name must carry: "A FIFO queue name must end with the
/// .fifo suffix" (`CreateQueueRequest$QueueName` docs).
pub const FIFO_QUEUE_NAME_SUFFIX: &str = ".fifo";

/// The attribute that designates a queue as FIFO.
pub const FIFO_QUEUE_ATTRIBUTE: &str = "FifoQueue";

/// The one value [`FIFO_QUEUE_ATTRIBUTE`] designates a queue with: "Designates a queue
/// as FIFO" is all the attribute does, and this service publishes no attribute that
/// designates a queue as a standard one — a create that names none makes one. A value
/// that designates nothing is therefore not this attribute at all; see
/// [`AttributeKind::Designator`].
pub const DESIGNATES_FIFO_QUEUE: &str = "true";

/// The attribute that makes a FIFO queue derive a message's deduplication token from
/// its body: "Enables content-based deduplication."
pub const CONTENT_BASED_DEDUPLICATION: &str = "ContentBasedDeduplication";

/// The attribute that says whether deduplication is per message group or per queue:
/// "Specifies whether message deduplication occurs at the message group or queue
/// level. Valid values are messageGroup and queue."
pub const DEDUPLICATION_SCOPE: &str = "DeduplicationScope";

/// The [`DEDUPLICATION_SCOPE`] value that scopes a deduplication token to its message
/// group; any other value (including none) scopes it to the whole queue, which is the
/// level the attribute's own documentation names as the alternative.
pub const DEDUPLICATION_SCOPE_MESSAGE_GROUP: &str = "messageGroup";

/// The [`DEDUPLICATION_SCOPE`] value that scopes a deduplication token to the whole
/// queue, which is the level a FIFO queue is on when nothing named the other one — the
/// value such a queue reports.
pub const DEDUPLICATION_SCOPE_QUEUE: &str = "queue";

/// The attribute that says whether the FIFO throughput quota "applies to the entire
/// queue or per message group": "Valid values are perQueue and perMessageGroupId."
pub const FIFO_THROUGHPUT_LIMIT: &str = "FifoThroughputLimit";

/// The [`FIFO_THROUGHPUT_LIMIT`] value that scopes the quota to each message group. It
/// "is allowed only when the value for DeduplicationScope is messageGroup", which is
/// what [`attribute_combination_refusal`] enforces.
pub const FIFO_THROUGHPUT_LIMIT_PER_MESSAGE_GROUP: &str = "perMessageGroupId";

/// The [`FIFO_THROUGHPUT_LIMIT`] value that scopes the quota to the entire queue, which is
/// where a FIFO queue's throughput is counted when nothing named the other value — the
/// value such a queue reports.
pub const FIFO_THROUGHPUT_LIMIT_PER_QUEUE: &str = "perQueue";

/// How long a deduplication token suppresses a resend: a message carrying a
/// `MessageDeduplicationId` already seen is "accepted successfully but aren't delivered
/// during the 5-minute deduplication interval"
/// (`SendMessageRequest$MessageDeduplicationId`).
pub const DEDUPLICATION_INTERVAL: Duration = Duration::from_secs(300);

/// How long a `ReceiveRequestAttemptId` can be retried under: "You can use
/// ReceiveRequestAttemptId only for 5 minutes after a ReceiveMessage action"
/// (`ReceiveMessageRequest$ReceiveRequestAttemptId`).
pub const RECEIVE_REQUEST_ATTEMPT_INTERVAL: Duration = Duration::from_secs(300);

/// The wait the `QueueDeletedRecently` refusal STATES, which is Amazon SQS's own figure:
/// "If you delete a queue, you must wait at least 60 seconds before creating a queue with
/// the same name" (`CreateQueue`'s own documentation), worded in the refusal as "You must
/// wait 60 seconds after deleting a queue before you can create another with the same
/// name." — the model's documentation of that error shape with its second "queue"
/// dropped, as the recorded refusal words it. It is part of the fixed text of the class
/// through [`queue_deleted_recently_message`], so the sentence says what AWS says however
/// long this emulator actually defers the name.
pub const QUEUE_DELETED_RECENTLY_DOCUMENTED_WAIT: Duration = Duration::from_secs(60);

/// How long a deleted queue's NAME actually stays unavailable here: the delete makes the
/// name available again only once the deletion has propagated, so a re-create straight
/// after a delete is refused and one a moment later is served. The span is this
/// emulator's own — long enough that a caller re-creating a name it has just deleted sees
/// the refusal, short enough that a caller backing off and retrying gets its queue — and
/// is not the figure AWS's sentence quotes
/// ([`QUEUE_DELETED_RECENTLY_DOCUMENTED_WAIT`]).
pub const QUEUE_DELETED_RECENTLY_INTERVAL: Duration = Duration::from_millis(500);

/// How long an accepted `PurgeQueue` keeps the next one on the same queue refused:
/// "the specified queue previously received a PurgeQueue request within the last 60
/// seconds (the time it can take to delete the messages in the queue)"
/// (`PurgeQueueInProgress`), while "the message deletion process takes up to 60 seconds"
/// (`PurgeQueue`). The interval is part of the fixed text of that refusal too, through
/// [`purge_queue_in_progress_message`].
pub const PURGE_QUEUE_INTERVAL: Duration = Duration::from_secs(60);

/// The longest `MessageGroupId` / `MessageDeduplicationId` a message may carry: "The
/// length of MessageGroupId is 128 characters" and "The maximum length of
/// MessageDeduplicationId is 128 characters" (their own member documentation), which is
/// also "the maximum length of ReceiveRequestAttemptId".
pub const MAX_MESSAGE_TOKEN_LENGTH: usize = 128;

/// The value the first sequence number a FIFO queue assigns counts up from.
///
/// `SendMessageResult$SequenceNumber` documents the value as "the large,
/// non-consecutive number that Amazon SQS assigns to each message. The length of
/// SequenceNumber is 128 bits. SequenceNumber continues to increase for a particular
/// MessageGroupId" — so what a client may rely on is a decimal integer inside 128 bits
/// that increases. Counting up from here makes them all the same width, which is what a
/// client comparing them as text needs.
pub const SEQUENCE_NUMBER_BASE: u128 = 10_u128.pow(19);

/// Why the FIFO token called `member` — a `MessageGroupId`, a `MessageDeduplicationId`
/// or a `ReceiveRequestAttemptId` — cannot be accepted, as the text of the refusal a
/// caller has to fix the request from, or `None` when it can.
///
/// The rule is the one all three members publish: at most [`MAX_MESSAGE_TOKEN_LENGTH`]
/// characters, "alphanumeric characters and punctuation
/// (!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~)" — which is exactly the ASCII punctuation set.
/// An empty token names no group, no send and no receive attempt, so it is not one
/// either.
pub fn message_token_refusal(member: &str, token: &str) -> Option<String> {
    message_token_reason(member, token)
        .map(|reason| invalid_parameter_message(token, member, &reason))
}

/// The same rule as the SENTENCE stating it, which is what a batch result entry carries
/// ([`batch_entry_reason`]) and what the single-send refusal above wraps in its own
/// template: one wording of the rule for both forms of the refusal.
pub fn message_token_reason(member: &str, token: &str) -> Option<String> {
    let length = token.chars().count();
    let within_length = (1..=MAX_MESSAGE_TOKEN_LENGTH).contains(&length);
    let printable = token
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c.is_ascii_punctuation());
    if within_length && printable {
        return None;
    }
    // One wording for both halves of the one rule the member publishes, because that is
    // how the rule is published: the accepted characters and the accepted length in a
    // single sentence naming the member.
    Some(format!(
        "{member} can only include alphanumeric and punctuation characters. 1 to \
         {MAX_MESSAGE_TOKEN_LENGTH} in length."
    ))
}

/// How many cost allocation tags one queue may carry.
///
/// The `TagQueue`/`CreateQueueRequest$tags` documentation makes 50 the guideline
/// ("Adding more than 50 tags to a queue isn't recommended") and points at "Quotas
/// related to queues" for "a full list of tag restrictions", which publishes 50 tags
/// per queue. It is enforced here as a bound, over the tag set a call would LEAVE the
/// queue with, so no sequence of tagging calls grows one queue's map without limit.
pub const MAX_TAGS_PER_QUEUE: usize = 50;

/// The longest tag key a queue accepts: 128 characters, per the same "Quotas related
/// to queues" tag restrictions.
pub const MAX_TAG_KEY_LENGTH: usize = 128;

/// The longest tag value a queue accepts: 256 characters, per the same "Quotas related
/// to queues" tag restrictions.
pub const MAX_TAG_VALUE_LENGTH: usize = 256;

/// The tag-key prefix reserved for the provider's own tags, which a caller may not
/// supply: the same "Quotas related to queues" tag restrictions state "Do not use the
/// `aws:` prefix in your tag names or values because it is reserved for Amazon Web
/// Services use", and a reserved key cannot be created, edited or deleted by a caller.
///
/// Matched case-insensitively, because the reservation is on the prefix itself rather
/// than on one spelling of it.
pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// Whether `key` is in the reserved [`RESERVED_TAG_KEY_PREFIX`] namespace, compared
/// without allocating and without assuming a spelling: the bytes of an ASCII prefix are
/// a char boundary of whatever follows them, so the comparison is safe on any key.
pub fn is_reserved_tag_key(key: &str) -> bool {
    key.as_bytes()
        .get(..RESERVED_TAG_KEY_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(RESERVED_TAG_KEY_PREFIX.as_bytes()))
}

/// Attributes `GetQueueAttributes` reports but no caller sets: they are properties of
/// the queue record itself, so [`Queue::reported_attributes`] derives each one.
pub const DERIVED_ATTRIBUTES: &[&str] = &["QueueArn", "CreatedTimestamp", "LastModifiedTimestamp"];

/// Attributes that count MESSAGES ("the approximate number of messages available for
/// retrieval", "... that are delayed", "... that are in flight").
///
/// [`Queue::reported_attributes`] derives each from the queue's own message deque, so
/// they are reported but never settable — which is why they appear here and not in
/// [`SETTABLE_ATTRIBUTES`].
pub const MESSAGE_PLANE_ATTRIBUTES: &[&str] = &[
    "ApproximateNumberOfMessages",
    "ApproximateNumberOfMessagesDelayed",
    "ApproximateNumberOfMessagesNotVisible",
];

/// The `AttributeNames` value that asks for every attribute the queue has.
pub const ALL_ATTRIBUTES: &str = "All";

/// What values a queue attribute accepts, from that attribute's own entry in the
/// `CreateQueue`/`SetQueueAttributes` `Attributes` documentation.
#[derive(Debug, Clone, Copy)]
pub enum AttributeKind {
    /// "An integer from <min> to <max>", inclusive on both bounds.
    Integer { min: i64, max: i64 },
    /// "Valid values are `true` and `false`."
    Boolean,
    /// A documented value set.
    OneOf(&'static [&'static str]),
    /// A JSON document ("a valid Amazon Web Services policy", "... as a JSON object").
    Json,
    /// An opaque string the service does not constrain.
    Text,
    /// An attribute that exists only to DESIGNATE what the queue is, carrying the one
    /// value that designates it. The service publishes no attribute designating the
    /// opposite, so a request supplying any other value asks for an attribute that does
    /// not exist rather than for a value outside a published set — which is why such a
    /// value is refused as an UNKNOWN NAME ([`unknown_attribute_name`]) and not as a bad
    /// value.
    Designator(&'static str),
}

/// One settable queue attribute: what it accepts, when it may be supplied, and the
/// value a queue carries when a create names none.
#[derive(Debug)]
pub struct AttributeSpec {
    /// The attribute name, as the model's `QueueAttributeName` enum spells it.
    pub name: &'static str,
    /// The values it accepts.
    pub kind: AttributeKind,
    /// True when only `CreateQueue` may supply it: "You can provide this attribute
    /// only during queue creation. You can't change it for an existing queue."
    pub create_only: bool,
    /// True when it "applies only to FIFO (first-in-first-out) queues".
    pub fifo_only: bool,
    /// The documented default ("Default: 30."), applied by `CreateQueue` when the
    /// request names no value, and only where the attribute APPLIES to the queue being
    /// created: a `fifo_only` default is materialised for a FIFO queue and for no other,
    /// since a standard queue has no such attribute at all. `None` for an attribute the
    /// docs give no default.
    pub default: Option<&'static str>,
}

/// Every attribute a caller may supply, with the bounds, value sets and defaults the
/// `Attributes` member of `CreateQueue`/`SetQueueAttributes` documents for it.
///
/// `SetQueueAttributes` lists exactly these minus `FifoQueue`, which is why that one
/// entry carries `create_only`. Name order, so a request carrying two bad attributes
/// is always refused for the same one.
pub const SETTABLE_ATTRIBUTES: &[AttributeSpec] = &[
    AttributeSpec {
        // "Enables content-based deduplication. Valid values are true and false." A FIFO
        // queue always carries the attribute: one whose create enabled nothing reads back
        // as deduplication that is not content-based, which is `false` — "absent" is not a
        // value this attribute has.
        name: CONTENT_BASED_DEDUPLICATION,
        kind: AttributeKind::Boolean,
        create_only: false,
        fifo_only: true,
        default: Some("false"),
    },
    AttributeSpec {
        // "Specifies whether message deduplication occurs at the message group or
        // queue level. Valid values are messageGroup and queue." A FIFO queue always
        // carries the attribute: one whose create named no level reads back as the
        // queue-level deduplication it is on, which is the documented default — a client
        // reading the pair back to decide whether high-throughput mode is on cannot tell
        // "absent" from "unsupported".
        name: DEDUPLICATION_SCOPE,
        kind: AttributeKind::OneOf(&[DEDUPLICATION_SCOPE_MESSAGE_GROUP, DEDUPLICATION_SCOPE_QUEUE]),
        create_only: false,
        fifo_only: true,
        default: Some(DEDUPLICATION_SCOPE_QUEUE),
    },
    AttributeSpec {
        // "Valid values: An integer from 0 to 900 seconds (15 minutes). Default: 0."
        name: DELAY_SECONDS,
        kind: AttributeKind::Integer { min: 0, max: 900 },
        create_only: false,
        fifo_only: false,
        default: Some("0"),
    },
    AttributeSpec {
        // "Designates a queue as FIFO. ... You can provide this attribute only during
        // queue creation." Designating is all it does, so the only value it carries is
        // the one that designates — see [`AttributeKind::Designator`].
        name: FIFO_QUEUE_ATTRIBUTE,
        kind: AttributeKind::Designator(DESIGNATES_FIFO_QUEUE),
        create_only: true,
        fifo_only: false,
        default: None,
    },
    AttributeSpec {
        // "Valid values are perQueue and perMessageGroupId." Carried by every FIFO queue
        // for the same reason as the deduplication scope it is read with: a queue whose
        // create named no limit reads back as the per-queue throughput it is on, the
        // documented default.
        name: FIFO_THROUGHPUT_LIMIT,
        kind: AttributeKind::OneOf(&[
            FIFO_THROUGHPUT_LIMIT_PER_QUEUE,
            FIFO_THROUGHPUT_LIMIT_PER_MESSAGE_GROUP,
        ]),
        create_only: false,
        fifo_only: true,
        default: Some(FIFO_THROUGHPUT_LIMIT_PER_QUEUE),
    },
    AttributeSpec {
        // "An integer representing seconds, between 60 seconds (1 minute) and 86,400
        // seconds (24 hours). Default: 300 (5 minutes)." The default is NOT stored at
        // create: it is the period a KMS key is used under, so it is reported for a
        // queue that is ON a KMS key — see [`encryption::report`].
        name: encryption::KMS_DATA_KEY_REUSE_PERIOD_SECONDS,
        kind: AttributeKind::Integer {
            min: 60,
            max: 86_400,
        },
        create_only: false,
        fifo_only: false,
        default: None,
    },
    AttributeSpec {
        // "The ID of an Amazon Web Services managed customer master key (CMK) for
        // Amazon SQS or a custom CMK" — an opaque key id, alias or ARN. An EMPTY value
        // takes the queue off its key, which is why the form accepts any text; which
        // option the queue is then on is [`encryption::apply_encryption_choice`].
        name: encryption::KMS_MASTER_KEY_ID,
        kind: AttributeKind::Text,
        create_only: false,
        fifo_only: false,
        default: None,
    },
    AttributeSpec {
        // "Valid values: An integer from 1,024 bytes (1 KiB) to 1,048,576 bytes
        // (1 MiB). Default: 1,048,576 bytes (1 MiB)."
        name: MAXIMUM_MESSAGE_SIZE,
        kind: AttributeKind::Integer {
            min: 1_024,
            max: 1_048_576,
        },
        create_only: false,
        fifo_only: false,
        default: Some("1048576"),
    },
    AttributeSpec {
        // "Valid values: An integer from 60 seconds (1 minute) to 1,209,600 seconds
        // (14 days). Default: 345,600 (4 days)."
        name: MESSAGE_RETENTION_PERIOD,
        kind: AttributeKind::Integer {
            min: 60,
            max: 1_209_600,
        },
        create_only: false,
        fifo_only: false,
        default: Some("345600"),
    },
    AttributeSpec {
        // "The queue's policy. A valid Amazon Web Services policy."
        name: POLICY,
        kind: AttributeKind::Json,
        create_only: false,
        fifo_only: false,
        default: None,
    },
    AttributeSpec {
        // "Valid values: An integer from 0 to 20 (seconds). Default: 0."
        name: RECEIVE_MESSAGE_WAIT_TIME_SECONDS,
        kind: AttributeKind::Integer { min: 0, max: 20 },
        create_only: false,
        fifo_only: false,
        default: Some("0"),
    },
    AttributeSpec {
        // "The string that includes the parameters for the permissions for the
        // dead-letter queue redrive permission ... as a JSON object."
        name: REDRIVE_ALLOW_POLICY,
        kind: AttributeKind::Json,
        create_only: false,
        fifo_only: false,
        default: None,
    },
    AttributeSpec {
        // "The string that includes the parameters for the dead-letter queue
        // functionality of the source queue as a JSON object."
        name: REDRIVE_POLICY,
        kind: AttributeKind::Json,
        create_only: false,
        fifo_only: false,
        default: None,
    },
    AttributeSpec {
        // "Enables server-side queue encryption using SQS owned encryption keys."
        // No value is STORED for a create that names none — a queue carries only what
        // its create supplied — and which option the queue is on, SQS-owned key or KMS
        // key, is what [`encryption::report`] answers from.
        name: encryption::SQS_MANAGED_SSE_ENABLED,
        kind: AttributeKind::Boolean,
        create_only: false,
        fifo_only: false,
        default: None,
    },
    AttributeSpec {
        // "Valid values: An integer from 0 to 43,200 (12 hours). Default: 30."
        name: VISIBILITY_TIMEOUT,
        kind: AttributeKind::Integer { min: 0, max: 43_200 },
        create_only: false,
        fifo_only: false,
        default: Some("30"),
    },
];

/// The spec for `name`, if a caller may supply that attribute at all.
pub fn settable_attribute(name: &str) -> Option<&'static AttributeSpec> {
    SETTABLE_ATTRIBUTES.iter().find(|spec| spec.name == name)
}

/// Whether `spec` is an attribute a queue of this kind HAS at all — `fifo` says whether that
/// queue is a FIFO queue.
///
/// Two ways of belonging to the FIFO kind of queue and to no other: an attribute that
/// "applies only to FIFO (first-in-first-out) queues" (`fifo_only`), and the attribute that
/// DESIGNATES a queue as FIFO ([`AttributeKind::Designator`]) — a standard queue carries no
/// attribute saying it is FIFO, which is why a read of one reports none. Stated once, because
/// it decides both which defaults a create materialises and whether a call naming the
/// attribute named one the queue it addresses does not have
/// ([`validate_attributes`]).
pub fn applies_to_queue(spec: &AttributeSpec, fifo: bool) -> bool {
    let designates_the_fifo_kind =
        matches!(spec.kind, AttributeKind::Designator(designating) if designating == DESIGNATES_FIFO_QUEUE);
    fifo || !(spec.fifo_only || designates_the_fifo_kind)
}

// The message-plane attributes the message handlers read, named once so a handler
// never spells one as a literal.
pub const DELAY_SECONDS: &str = "DelaySeconds";
pub const MAXIMUM_MESSAGE_SIZE: &str = "MaximumMessageSize";
pub const MESSAGE_RETENTION_PERIOD: &str = "MessageRetentionPeriod";
pub const RECEIVE_MESSAGE_WAIT_TIME_SECONDS: &str = "ReceiveMessageWaitTimeSeconds";
pub const VISIBILITY_TIMEOUT: &str = "VisibilityTimeout";
/// The attribute carrying the queue's access policy ("The queue's policy. A valid
/// Amazon Web Services policy.").
pub const POLICY: &str = "Policy";

/// The attribute that makes a queue a dead-letter SOURCE queue: it names the queue its
/// messages are driven to.
pub const REDRIVE_POLICY: &str = "RedrivePolicy";

/// The member of a `RedrivePolicy` naming the queue the messages go to: "the Amazon
/// Resource Name (ARN) of the dead-letter queue to which Amazon SQS moves messages after
/// the value of `maxReceiveCount` is exceeded" (the attribute's own documentation). One of
/// the two the attribute documents, and one a policy has to carry.
pub const DEAD_LETTER_TARGET_ARN_MEMBER: &str = "deadLetterTargetArn";

/// The member of a `RedrivePolicy` bounding the deliveries: "the number of times a message
/// is delivered to the source queue before being moved to the dead-letter queue" (the
/// attribute's own documentation). The other member a policy has to carry, and the one
/// documented as a NUMBER.
pub const MAX_RECEIVE_COUNT_MEMBER: &str = "maxReceiveCount";

/// The inclusive range a `maxReceiveCount` may carry, as Amazon SQS publishes it for that
/// member: a count below the lower bound admits no delivery for the queue to make, and the
/// upper bound is the most deliveries a dead-letter configuration can ask for. The refusal
/// of a count outside it states these bounds ([`max_receive_count_reason`]).
pub const MAX_RECEIVE_COUNT_RANGE: (i64, i64) = (1, 1_000);

/// The attribute a dead-letter queue carries to say WHICH queues may drive their messages
/// to it: "the parameters for the permissions for the dead-letter queue redrive permission
/// and which source queues can specify dead-letter queues as a JSON object" (the
/// `Attributes` member's own documentation).
pub const REDRIVE_ALLOW_POLICY: &str = "RedriveAllowPolicy";

/// The member of a `RedriveAllowPolicy` carrying its permission type: "the permission type
/// that defines which source queues can specify the current queue as the dead-letter
/// queue".
const REDRIVE_PERMISSION_MEMBER: &str = "redrivePermission";

/// The member of a `RedriveAllowPolicy` listing the queues `byQueue` admits: "the Amazon
/// Resource Names (ARN)s of the source queues that can specify this queue as the
/// dead-letter queue and redrive messages".
const SOURCE_QUEUE_ARNS_MEMBER: &str = "sourceQueueArns";

/// "`allowAll` – (Default) Any source queues in this Amazon Web Services account in the
/// same Region can specify this queue as the dead-letter queue."
pub const REDRIVE_PERMISSION_ALLOW_ALL: &str = "allowAll";

/// "`denyAll` – No source queues can specify this queue as the dead-letter queue."
pub const REDRIVE_PERMISSION_DENY_ALL: &str = "denyAll";

/// "`byQueue` – Only queues specified by the `sourceQueueArns` parameter can specify this
/// queue as the dead-letter queue."
pub const REDRIVE_PERMISSION_BY_QUEUE: &str = "byQueue";

/// The inclusive `(min, max)` the documentation gives integer attribute `name`, from
/// [`SETTABLE_ATTRIBUTES`] — the one place those bounds are written.
///
/// A name that is not an integer attribute is unbounded, so no caller has to unwrap.
pub fn integer_bounds(name: &str) -> (i64, i64) {
    match settable_attribute(name).map(|spec| spec.kind) {
        Some(AttributeKind::Integer { min, max }) => (min, max),
        _ => (0, i64::MAX),
    }
}

// ---------------------------------------------------------------------------
// Store bounds
// ---------------------------------------------------------------------------
//
// The store is in-memory and the emulator authenticates nobody, so everything a
// caller can make it hold is bounded. NOT fidelity claims about any published quota:
// each is the emulator's own ceiling, generous enough that no realistic workflow meets
// it, so a caller looping on a request cannot grow this process's memory without
// bound.

/// How many queues this emulator will hold; `CreateQueue` refuses past it.
pub const MAX_QUEUES: usize = 1_000;

/// How this store states that it holds as many queues as it will, naming the queue that
/// could not be made.
///
/// The emulator's own ceiling rather than a published Amazon SQS quota, so the sentence
/// says what it is. One wording for every API that provisions a queue — `CreateQueue`, and
/// the Cloud Control API resource handler that stands behind `AWS::SQS::Queue` — so two
/// paths cannot drift on how they state the same ceiling.
pub fn queues_quota_message(name: &str) -> String {
    format!("Cannot create queue {name}: this emulator already holds {MAX_QUEUES} queues.")
}

/// How many recently-deleted queue names the store remembers (see
/// [`ComAmazonawsSqsAmazonsqsState::recently_deleted`]).
///
/// An entry lapses with [`QUEUE_DELETED_RECENTLY_INTERVAL`] and is forgotten as soon as
/// anything touches the ledger, so this bound is only reached by a caller deleting
/// names faster than they lapse. Past it the oldest records are forgotten first: unlike
/// a message, a deletion record is derived data whose only effect is deferring a
/// re-create for a minute, so forgetting one loses nothing a client was told had been
/// accepted.
pub const MAX_RECENTLY_DELETED_NAMES: usize = MAX_QUEUES;

/// How many messages one queue holds — this emulator's own ceiling, kept CLEAR of the
/// depth a client's workload reaches.
///
/// Amazon SQS bounds nothing by how many messages a queue has ALREADY accepted — a queue
/// holds as many as a producer sends it — and the one depth quota it publishes is on
/// messages IN FLIGHT, "approximately 120,000" for a standard queue, which a RECEIVE is
/// answered `OverLimit` past. So a send is never refused because the queue a consumer has
/// not drained yet is deep: a producer running ahead of its consumer is the ordinary use
/// of a queue, and a fan-out subscriber's queue holds one message per published event
/// until something drains it.
///
/// This figure is therefore a memory guard and nothing a client can read off the API, and
/// it sits an order of magnitude above the depth those workloads reach — a batch
/// publication of a thousand events, plus whatever its queue was already holding — rather
/// than at the round number such a workload is built from, where it would refuse exactly
/// the sends that workload makes. `MessageRetentionPeriod` is an AWS duration (4 days by
/// default, up to 14), far longer than an emulator session, so it does not bound memory on
/// its own, and the BYTE budgets below ([`MAX_RETAINED_MESSAGE_BYTES_PER_QUEUE`] per queue
/// and [`MAX_RETAINED_MESSAGE_BYTES`] across every queue) bound what the store holds
/// whatever the depth.
pub const MAX_MESSAGES_PER_QUEUE: usize = 10_000;

/// How many message bytes one queue holds, so a few large messages are bounded as well
/// as many small ones.
pub const MAX_RETAINED_MESSAGE_BYTES_PER_QUEUE: usize = 8 * 1024 * 1024;

/// How many message bytes the whole store holds, across every queue: the per-queue
/// caps alone would still scale with the number of queues.
pub const MAX_RETAINED_MESSAGE_BYTES: usize = 32 * 1024 * 1024;

/// How many bytes one attribute VALUE whose form admits text of any length may carry:
/// the `Json` attributes (`Policy`, `RedrivePolicy`, `RedriveAllowPolicy`) and the
/// `Text` ones (`KmsMasterKeyId`).
///
/// Every other kind is bounded by its own form (an integer, a boolean, one of a list).
/// These are not, and a queue keeps its attributes for as long as it exists, so without
/// this a caller looping on `CreateQueue`/`SetQueueAttributes` could grow the store
/// without end — the one thing the bounds above exist to prevent. The figure is the
/// ceiling AWS publishes for the largest of them: "The policy size is limited to 8,192
/// bytes" (the `Policy` attribute's own documentation).
pub const MAX_ATTRIBUTE_VALUE_BYTES: usize = 8 * 1024;

/// The page size `ListQueues` uses when the caller gives no `MaxResults`, so one
/// unparameterised request cannot materialise a response that grows with the stored
/// queue count. A client walks past it with `NextToken`.
pub const DEFAULT_LIST_PAGE_SIZE: usize = 100;

/// The inclusive range `ListQueues` accepts for `MaxResults`: "Maximum number of results
/// to include in the response. Value range is 1 to 1000"
/// (`ListQueuesRequest$MaxResults`). A value outside it is refused rather than clamped,
/// so a paginating client is told its request was wrong.
pub const LIST_QUEUES_MAX_RESULTS_RANGE: (i32, i32) = (1, 1_000);

/// The inclusive range `ListDeadLetterSourceQueues` accepts for `MaxResults`: "Maximum
/// number of results to include in the response. Value range is 1 to 1000"
/// (`ListDeadLetterSourceQueuesRequest$MaxResults`) — the same range `ListQueues`
/// publishes for its own page size, so the two name ONE value rather than two that have
/// to be kept equal. A value outside it is refused rather than clamped, as every page size
/// this service takes is.
///
/// ZERO is not a value outside it but a request that names no page size at all, which is
/// served rather than refused ([`supplied_page_size`]); the upper end is also the page such
/// a request is served here ([`LIST_DEAD_LETTER_SOURCE_QUEUES_DEFAULT_RESULTS`]).
pub const LIST_DEAD_LETTER_SOURCE_QUEUES_MAX_RESULTS_RANGE: (i32, i32) =
    LIST_QUEUES_MAX_RESULTS_RANGE;

/// How many source queues `ListDeadLetterSourceQueues` reports when the caller names no
/// `MaxResults`: "If you do not set MaxResults, the response includes a maximum of 1,000
/// results" (`ListDeadLetterSourceQueues`), which is the upper end of the range that
/// parameter publishes. It is at least [`MAX_QUEUES`], so an unparameterised request
/// cannot leave a source queue behind.
pub const LIST_DEAD_LETTER_SOURCE_QUEUES_DEFAULT_RESULTS: usize =
    LIST_DEAD_LETTER_SOURCE_QUEUES_MAX_RESULTS_RANGE.1 as usize;

/// How every paged listing of this service refuses a pagination token it did not issue,
/// or one that no longer continues anything.
///
/// Amazon SQS states this refusal as WHOLLY FIXED text: it names neither the parameter
/// that carried the token nor the token itself, so a client (or an SDK paginator) that
/// recognises the sentence to restart a listing from its first page matches it exactly,
/// and nothing a caller supplied comes back in the message. It is therefore a constant
/// rather than one of the `Value … for parameter …` templates below, which exist for the
/// refusals that DO report the value they rejected.
pub const INVALID_NEXT_TOKEN_MESSAGE: &str = "Invalid or expired next token.";

/// The `NextToken` a page that began at `start` and handed over `handed` of `total`
/// entries answers with: the count the NEXT page continues from, and nothing at all for a
/// page that reached the end of the listing, which is how a paging client stops.
pub fn next_count_cursor(start: usize, handed: usize, total: usize) -> Option<String> {
    let next = start + handed;
    (next < total).then(|| next.to_string())
}

/// How every paged listing of this service refuses a pagination token presented with the
/// REQUEST PARAMETERS it was issued under changed.
///
/// A cursor names a position in ONE listing — the listing the parameters of the call that
/// issued it select — so the same position in a listing selected by other parameters names
/// nothing a client asked to continue. Amazon SQS states that as wholly fixed text naming
/// neither the parameter nor the token, and states the rule the caller has to follow: hand the
/// token back beside the request that issued it, or start the listing again.
pub const CHANGED_PAGINATION_PARAMETERS_MESSAGE: &str =
    "Invalid NextToken value. If you are passing in NextToken, you must not change the other \
     request parameters.";

/// Where in a listing SELECTED BY `scope` the `NextToken` a request carried continues it, or
/// the text of the refusal that token is answered with.
///
/// Every paged listing of this service carries its cursor the same way: the COUNT of entries
/// already handed over, bound to the listing it was issued for. `total` is how many entries
/// the listing holds now, and a token that is not such a cursor — unparseable, or past the end
/// of the listing it claims to continue — is refused with [`INVALID_NEXT_TOKEN_MESSAGE`]
/// rather than silently treated as "start again", which would loop a paging client forever. A
/// request carrying no token starts at the beginning.
///
/// `scope` is the request parameters that SELECT WHICH ENTRIES the listing holds — the prefix
/// a queue listing filters by, the queue a source listing is addressed at — so a token
/// presented beside other parameters is refused
/// ([`CHANGED_PAGINATION_PARAMETERS_MESSAGE`]) rather than seeking into a listing the position
/// means nothing in. The page SIZE is not one of them: it says how many entries one answer
/// hands over, not which entries the listing holds, so the same position means the same thing
/// whatever page size asks for it. A token this service never issued, and one that no longer
/// continues anything, keep [`INVALID_NEXT_TOKEN_MESSAGE`]: the caller has nothing to hand back
/// differently, it has to start again.
///
/// The scope travels inside the token as the fixed-width stand-in the shared reading of a
/// paging scope gives it ([`::service_common::page_tokens::scope_digest`]), so the token a
/// listing hands out stays the same size whatever the request asked for.
///
/// One place for the rule and its wording, so two listings cannot drift on either.
pub fn scoped_count_cursor(
    token: Option<&str>,
    scope: &str,
    total: usize,
) -> Result<usize, String> {
    let Some(token) = token else {
        return Ok(0);
    };
    let unissued = || Err(INVALID_NEXT_TOKEN_MESSAGE.to_string());
    let Some((count, carried)) = token.split_once(PAGE_SCOPE_SEPARATOR) else {
        return unissued();
    };
    let Ok(start) = count.parse::<usize>() else {
        return unissued();
    };
    // The scope part of a token this service issued is the fixed-width digest of the listing
    // it names ([`::service_common::page_tokens::scope_digest`]); a value of any other shape
    // is no token of this listing at all, whatever it carries before the separator.
    if carried.len() != ::service_common::page_tokens::SCOPE_DIGEST_BYTES * 2
        || !carried.bytes().all(|written| written.is_ascii_hexdigit())
    {
        return unissued();
    }
    if carried != ::service_common::page_tokens::scope_digest(scope) {
        return Err(CHANGED_PAGINATION_PARAMETERS_MESSAGE.to_string());
    }
    match start <= total {
        true => Ok(start),
        false => unissued(),
    }
}

/// The `NextToken` a page of the listing selected by `scope` answers with: the cursor
/// [`next_count_cursor`] names, bound to that scope — and nothing at all for a page that
/// reached the end of the listing, which is how a paging client stops.
pub fn next_scoped_count_cursor(
    start: usize,
    handed: usize,
    total: usize,
    scope: &str,
) -> Option<String> {
    next_count_cursor(start, handed, total).map(|next| {
        format!(
            "{next}{PAGE_SCOPE_SEPARATOR}{}",
            ::service_common::page_tokens::scope_digest(scope)
        )
    })
}

/// What a pagination token writes between the position it names and the listing that
/// position belongs to. A character no digit and no hexadecimal rendering carries, so the
/// two parts of a token cannot run together.
const PAGE_SCOPE_SEPARATOR: char = '.';

/// The scope of one listing, written from the request parameters that select it: each
/// parameter's value, separated so no two different requests write one scope.
///
/// A listing's scope is what a cursor is bound to ([`scoped_count_cursor`]), so every paged
/// listing of this service composes it here rather than writing a spelling of its own. The
/// separator is a byte no `QueueName`, prefix or queue address carries, which is
/// what keeps two parameters from running together into the scope of a third request.
pub fn listing_scope(parameters: &[&str]) -> String {
    parameters.join("\u{1f}")
}

/// How one listing states the reason it will not take the page size it was given.
///
/// The sentence is the listing's OWN: Amazon SQS words the same refusal differently per
/// operation, so the call site names the wording it answers with rather than every
/// listing sharing one. Neither form carries the rejected value — only the bounds that
/// listing's `MaxResults` member publishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaxResultsWording {
    /// "MaxResults must be an integer between <min> and <max>." — how the queue listings
    /// state the range their `MaxResults` publishes ("Value range is 1 to 1000").
    IntegerBetween,
    /// "You must enter a number that's between <min> and <max>." — how the message-move
    /// task listing states its own ("The upper limit is 10").
    NumberBetween,
}

/// Why the value a listing's page-size parameter carried was refused, as the text of the
/// refusal a caller has to fix the request from, or `None` when `requested` is inside the
/// inclusive `(min, max)` that parameter publishes.
///
/// One place for the RULE — a page size outside the range its member publishes is refused
/// rather than clamped — with `wording` choosing the sentence the listing answers with
/// (see [`MaxResultsWording`]). The bounds in that sentence are the ones passed in, which
/// are each parameter's documented range.
pub fn max_results_refusal(
    parameter: &str,
    (min, max): (i32, i32),
    requested: i32,
    wording: MaxResultsWording,
) -> Option<String> {
    (requested < min || requested > max).then(|| {
        let reason = match wording {
            MaxResultsWording::IntegerBetween => {
                format!("{parameter} must be an integer between {min} and {max}.")
            }
            MaxResultsWording::NumberBetween => {
                format!("You must enter a number that's between {min} and {max}.")
            }
        };
        invalid_parameter_message_without_value(parameter, &reason)
    })
}

// The per-queue tag bounds live with the other tag quotas above:
// [`MAX_TAGS_PER_QUEUE`], [`MAX_TAG_KEY_LENGTH`] and [`MAX_TAG_VALUE_LENGTH`].

/// How many attributes one message may carry. Amazon SQS Developer Guide: "Each message
/// can have up to 10 attributes."
pub const MAX_MESSAGE_ATTRIBUTES: usize = 10;

/// How many superseded receipt handles one queue remembers (see
/// [`Queue::superseded_handles`]).
///
/// One message can be received any number of times, so the handles a queue has superseded
/// are bounded by this emulator rather than by what it holds, exactly as the deleted ones
/// are: past the bound the handles superseded earliest are forgotten, and a caller
/// presenting one of those is answered for a handle this queue no longer recognises.
///
/// A figure of its own rather than the queue's depth ceiling
/// ([`MAX_MESSAGES_PER_QUEUE`]), and the same one the deduplication tokens carry: a
/// superseded handle is DERIVED data bounded by EVICTION, so what the store may hold of it
/// is a choice about memory on its own, and it is not covered by the message BYTE budgets
/// below, which count what a message carries.
pub const MAX_SUPERSEDED_HANDLES_PER_QUEUE: usize = 1_000;

/// How many receipt handles one queue remembers as deleted (see
/// [`Queue::deleted_handles`]).
///
/// A delete is idempotent, so the handle a delete consumed outlives the message it named;
/// past this bound the queue forgets the handles it retired first. Like a deduplication
/// token, a retired handle is derived data whose only effect is answering a repeat of a
/// delete that already succeeded, so forgetting one loses nothing a client was told had
/// been accepted — which is why this is a figure of its own and not the queue's depth
/// ceiling ([`MAX_MESSAGES_PER_QUEUE`]), bounded by eviction and not by the message BYTE
/// budgets below.
pub const MAX_DELETED_HANDLES_PER_QUEUE: usize = 1_000;

/// How many deduplication tokens one queue remembers. A token outlives the message it
/// suppressed ("Amazon SQS continues to keep track of the message deduplication ID even
/// after the message is received and deleted"), so the message count does not bound it:
/// past this, the queue forgets the oldest tokens first. Unlike a message, a token is
/// derived data whose only effect is suppressing a resend inside
/// [`DEDUPLICATION_INTERVAL`], so forgetting one loses nothing a client was told had
/// been accepted — which is why this bound is enforced by eviction and the message
/// bounds are not.
pub const MAX_DEDUPLICATION_TOKENS_PER_QUEUE: usize = 1_000;

/// How many message groups one queue remembers having held a message in (see
/// [`Queue::message_groups`]).
///
/// A group outlives the messages it held, because the reading of a group that has gone quiet
/// is what tells a tenant whose messages are all worked off from one this queue has never
/// held a message for. Past this bound the queue forgets the groups whose last message is
/// oldest: like a deduplication token, a remembered group is derived data bounded by
/// EVICTION, and forgetting one loses nothing a client was told had been accepted — the
/// messages themselves are bounded by the message budgets below.
pub const MAX_MESSAGE_GROUPS_PER_QUEUE: usize = 100;

/// How many `ReceiveRequestAttemptId` batches one queue remembers. Each one lapses with
/// [`RECEIVE_REQUEST_ATTEMPT_INTERVAL`] and names at most the messages one receive can
/// hand over, and its only effect is replaying that batch to a retry — derived data, so
/// past this bound the queue forgets the oldest attempts first rather than refusing the
/// receive, exactly as it forgets the oldest deduplication tokens.
pub const MAX_RECEIVE_ATTEMPTS_PER_QUEUE: usize = 1_000;

// ---------------------------------------------------------------------------
// Messages
// ---------------------------------------------------------------------------

/// Where a stored message stands relative to the clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    /// Its delay has not elapsed yet, so it is not available for retrieval.
    Delayed,
    /// It was handed to a consumer and its visibility timeout has not lapsed.
    InFlight,
    /// It is available for retrieval now.
    Visible,
}

/// Why a visibility change was refused. Each handler renders it as its own modelled error,
/// so the wire code is the one that operation declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisibilityRefusal {
    /// The value is not formed as a receipt handle at all, so no receive can have minted
    /// it and it names no message of any queue.
    MalformedHandle,
    /// It IS a receipt handle, but this queue holds no message under it: the message was
    /// deleted, purged or expired, or the handle is one this queue never minted.
    NoSuchMessage,
    /// This queue minted it for a message it still holds, and a later receive of that
    /// message took the lease it carried (FIFO only).
    ExpiredHandle,
    /// The span asked for reaches past what ONE receive may hide the message for, counted
    /// from that receive.
    BeyondLimit,
}

/// One message a queue holds.
#[derive(Debug, Clone)]
pub struct StoredMessage {
    /// The identifier minted when the message was sent.
    pub message_id: String,
    /// The body exactly as sent.
    pub body: String,
    /// MD5 hex digest of [`body`](Self::body).
    pub md5_of_body: String,
    /// The message attributes the sender supplied.
    pub message_attributes: BTreeMap<String, MessageAttributeValue>,
    /// The message system attributes the sender supplied — "currently, the only
    /// supported message system attribute is AWSTraceHeader", which a receive reports
    /// under that name when the request selects it.
    pub message_system_attributes: BTreeMap<String, MessageSystemAttributeValue>,
    /// The `MessageGroupId` the send carried, if any: the group whose messages a FIFO
    /// queue hands over "one at a time, in strict order". A standard queue stores it
    /// too — the send may carry it there — but does not order by it.
    pub message_group_id: Option<String>,
    /// The `MessageDeduplicationId` this message is HELD under — the token its send resolved
    /// to — which is what a receive reports under that name: the value the producer provided,
    /// or, where the producer provided none and the queue has `ContentBasedDeduplication`
    /// enabled, the token the queue DERIVED from the body
    /// ([`content_deduplication_token`]). Either way it "is available to the consumer of the
    /// message" unchanged for as long as the message exists, whichever queue holds it, because
    /// it is the identity the send was deduplicated under.
    ///
    /// `None` only for a message that was never deduplicated under a token at all: a standard
    /// queue's message, which takes no such parameter and derives none. A FIFO queue that
    /// ENQUEUES such a message — a dead-letter target taking in a message whose sender named no
    /// id — records the identity it took the message in under instead, since no message of a
    /// FIFO queue is held without a deduplication id
    /// ([`ComAmazonawsSqsAmazonsqsState::dead_letter_due`]).
    pub message_deduplication_id: Option<String>,
    /// The sequence number a FIFO queue assigned this message; `None` on a standard
    /// queue, which assigns none.
    pub sequence_number: Option<String>,
    /// When the queue holding this message was SENT it. What a receive reports under
    /// `SentTimestamp`: "the time the message was sent to the queue" a receive reads it
    /// from (`ReceiveMessage`'s `MessageSystemAttributeNames`).
    ///
    /// A `RedrivePolicy` moving a message to a dead-letter queue does not re-send it — the
    /// enqueue instant a dead-lettered message carries is unchanged by the move, so the
    /// copy keeps both this instant and its id — while a message movement task DELIVERS
    /// each message it takes to its destination queue, which is a send of that queue: the
    /// copy that arrives there carries a fresh id and this instant stamped at the move
    /// (see [`ComAmazonawsSqsAmazonsqsState::advance_message_move_tasks`]).
    pub sent_at: SystemTime,
    /// When the queue holding this message ENQUEUED it, which is where its
    /// `MessageRetentionPeriod` is counted from.
    ///
    /// The same instant as [`sent_at`](Self::sent_at) for a message in the queue it was
    /// sent to, where "the expiration of a message is always based on its original
    /// enqueue timestamp" — and the two part company only where a queue enqueues a
    /// message it was handed rather than one a sender gave it (see
    /// [`ComAmazonawsSqsAmazonsqsState::dead_letter_due`]).
    pub retention_from: SystemTime,
    /// When the queue HOLDING this message took it in: the instant a send enqueued it, or
    /// the instant a redrive or a movement task moved it into this queue.
    ///
    /// What the age of the oldest message of that queue is counted from, which is why it
    /// parts company with [`retention_from`](Self::retention_from). A standard queue keeps a
    /// moved message's original retention — "the expiration of a message is always based on
    /// its original enqueue timestamp" — while the age of the oldest message of a queue a
    /// message was MOVED into is counted from that move whatever the queue's type, so a
    /// dead-letter queue's age gauge reports how long the message has been dead-lettered
    /// rather than how long ago it was sent.
    pub arrived_at: SystemTime,
    /// The principal id of the caller whose send this message arrived on — what
    /// `ReceiveMessage` reports under `SenderId`: "the Amazon Web Services account number
    /// (or the IP address, if anonymous access is allowed) of the sender", which for an
    /// IAM identity is the id that identifies it (an IAM user's `UserId`, or
    /// `<role id>:<session name>` for an assumed-role session — the same value
    /// `sts:GetCallerIdentity` answers that credential with). Stamped at enqueue time, so
    /// every later read reports the sender the message really arrived from, and it travels
    /// with the message when it changes queue.
    pub sender_id: String,
    /// `sent_at` + the effective `DelaySeconds`: before this instant the message is
    /// [`Visibility::Delayed`].
    pub available_at: SystemTime,
    /// Set by a receive to `now + effective visibility timeout`; cleared once the clock
    /// passes it.
    pub invisible_until: Option<SystemTime>,
    /// When the hold a delivery of this message took LAPSED, for a message that has had one
    /// and is visible again: the instant that delivery hid it until, kept when the clock's own
    /// bookkeeping clears the hold ([`ComAmazonawsSqsAmazonsqsState::materialise_due`]) so the
    /// instant the message became available again outlives it. `None` for a message no
    /// delivery has hidden and come back from.
    ///
    /// Every message of one delivery shares it, because one delivery hides its whole batch
    /// until the same instant — which is what makes a batch that came back available
    /// together. See [`StoredMessage::available_since`].
    pub visible_again_at: Option<SystemTime>,
    /// How many times the message has been handed to a consumer without being deleted.
    /// Counted across every queue that has held it — "the number of times a message has
    /// been received across all queues but not deleted" (`ApproximateReceiveCount`) — so
    /// a message that changes queue keeps it.
    pub receive_count: u32,
    /// How many times the queue HOLDING this message has handed it to a consumer, which
    /// is what its `RedrivePolicy` bounds: `maxReceiveCount` is "the number of times a
    /// message is delivered to the source queue before being moved to the dead-letter
    /// queue". A message that enters another queue starts that queue's count afresh,
    /// because the deliveries it had elsewhere were not deliveries of this queue — which
    /// is what lets a message driven back out of a dead-letter queue be processed again
    /// rather than dead-lettered on sight.
    pub queue_receive_count: u32,
    /// When it was first handed to a consumer.
    pub first_received_at: Option<SystemTime>,
    /// When it was LAST handed to a consumer, which is the instant the receipt handle
    /// that receive minted was minted at. The visibility a caller may still ask for is
    /// counted from here, so a change of this message's visibility timeout cannot keep
    /// it hidden for longer than the span one receive may hide it for.
    pub last_received_at: Option<SystemTime>,
    /// The ARN of the queue this message was MOVED OUT OF when a `RedrivePolicy` drove it
    /// to a dead-letter queue — what a receive reports under `DeadLetterQueueSourceArn`,
    /// and `None` for a message no redrive has moved. Stamped at the move
    /// ([`ComAmazonawsSqsAmazonsqsState::dead_letter_due`]) and kept with the message
    /// afterwards, so a dead-letter queue several queues redrive into can still be
    /// triaged by where each message came from; a later redrive re-stamps it with the
    /// queue that one moved the message out of.
    pub dead_letter_source_arn: Option<String>,
    /// The data key this message was sealed under, for a message sent to a queue on a
    /// customer managed KMS key — the sealed copy KMS answered with, naming the key and the
    /// queue the data key was obtained for ([`MessageDataKey`]). `None` for a message of a
    /// queue on the Amazon SQS owned key, which needs no data key of the account's.
    ///
    /// It travels with the message, so a message a redrive or a movement task moves into
    /// another queue is still opened under the data key it was sealed under.
    pub data_key: Option<MessageDataKey>,
}

impl StoredMessage {
    /// Everything this message retains, in bytes: the body plus both attribute maps,
    /// which hold caller-supplied names, data types, strings and blobs. Amazon SQS
    /// counts message attributes toward a message's size and system attributes not at
    /// all, but this emulator's byte budgets exist to bound the store, so they count
    /// every byte a sender can make it hold.
    pub fn retained_bytes(&self) -> usize {
        self.body
            .len()
            .saturating_add(message_attribute_bytes(&self.message_attributes))
            .saturating_add(message_system_attribute_bytes(&self.message_system_attributes))
    }

    /// When this message became AVAILABLE to a consumer: the instant from which a receive
    /// may hand it over.
    ///
    /// Its delay elapsing makes it available ([`available_at`](Self::available_at)), and a
    /// delivery that hid it makes it available again when the hold that delivery took lapses —
    /// the instant that hold was set to, whether the clock's bookkeeping has cleared it yet
    /// ([`invisible_until`](Self::invisible_until)) or already has
    /// ([`visible_again_at`](Self::visible_again_at)). So the latest of the three is the
    /// instant from which this message has been continuously available, which is what a
    /// consumer deciding which messages were available TOGETHER compares.
    ///
    /// For a message in flight the hold has not lapsed, so this answers the instant it is held
    /// until: a message no receive may hand over yet.
    pub fn available_since(&self) -> SystemTime {
        let mut since = self.available_at;
        if let Some(until) = self.invisible_until {
            since = since.max(until);
        }
        if let Some(again) = self.visible_again_at {
            since = since.max(again);
        }
        since
    }

    /// Where this message stands at `now`.
    pub fn visibility(&self, now: SystemTime) -> Visibility {
        if now < self.available_at {
            return Visibility::Delayed;
        }
        match self.invisible_until {
            Some(until) if now < until => Visibility::InFlight,
            _ => Visibility::Visible,
        }
    }

    /// The message group this message belongs to, as the empty group when it carries no
    /// `MessageGroupId` — which is every message of a standard queue that named none.
    pub fn group(&self) -> &str {
        self.message_group_id.as_deref().unwrap_or_default()
    }
}

/// What a queue remembers about a deduplication token it has already accepted: the
/// message that token admitted, so a resend inside [`DEDUPLICATION_INTERVAL`] is
/// "accepted successfully but aren't delivered" and still answers for that message.
#[derive(Debug, Clone)]
pub struct Deduplication {
    /// The `MessageId` of the message the token first admitted.
    pub message_id: String,
    /// The sequence number that message was assigned.
    pub sequence_number: String,
    /// When the token was accepted; the interval runs from here.
    pub accepted_at: SystemTime,
}

/// One message a receive handed over under a `ReceiveRequestAttemptId`, as the retry
/// carrying that token has to see it again.
#[derive(Debug, Clone)]
pub struct DeliveredMessage {
    /// The `MessageId` handed over.
    pub message_id: String,
    /// The receipt handle minted for it: "subsequent calls with the same
    /// ReceiveRequestAttemptId return the same messages and receipt handles".
    pub receipt_handle: String,
    /// The instant that receive made the message invisible until. The clock may lapse
    /// it, but only a caller can move it elsewhere, which is what makes a visibility
    /// change recognisable — see [`Queue::receive_attempt_was_modified`].
    pub invisible_until: SystemTime,
}

/// The batch one `ReceiveRequestAttemptId` handed over, so a retry carrying that token
/// "retrieve[s] the same set of messages, even if their visibility timeout has not yet
/// expired".
#[derive(Debug, Clone)]
pub struct ReceiveAttempt {
    /// The messages handed over, in the order they were handed over.
    pub delivered: Vec<DeliveredMessage>,
    /// When the receive was served; [`RECEIVE_REQUEST_ATTEMPT_INTERVAL`] runs from here.
    pub served_at: SystemTime,
    /// The receive parameters the call that minted the token asked for, as it supplied
    /// them: its `MaxNumberOfMessages` and its `VisibilityTimeout`, each `None` where the
    /// request named none.
    ///
    /// "It is possible to retry the same action with an identical
    /// ReceiveRequestAttemptId": a retry is the SAME action, so a call asking for a
    /// different batch size or a different hold is a different receive carrying a token
    /// that already named one ([`receive_attempt_retry_refused`]).
    pub asked_for: ReceiveParameters,
}

/// The parameters of a `ReceiveMessage` that shape the batch it hands over, exactly as the
/// request supplied them.
///
/// A member a request does not carry asks for nothing of its own — the queue's own attribute
/// decides it — so "the same action" is the same SUPPLIED parameters and not the same values
/// they happened to resolve to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReceiveParameters {
    /// `MaxNumberOfMessages`, "the maximum number of messages to return".
    pub max_messages: Option<i32>,
    /// `VisibilityTimeout`, "the duration (in seconds) that the received messages are
    /// hidden from subsequent retrieve requests".
    pub visibility_timeout: Option<i32>,
}

/// Whether a retry of the receive `attempt` remembers can no longer be served at `now`.
///
/// A `ReceiveRequestAttemptId` replays the receive it was minted for, and that receive is
/// replayable only while it is still THE delivery of its batch:
///
/// * the retry has to be "the same action" — "it is possible to retry the same action with an
///   identical ReceiveRequestAttemptId" — so a call asking for a different
///   `MaxNumberOfMessages` or `VisibilityTimeout` is a different receive, and the token it
///   carries names a receive it is not a retry of;
/// * the batch has to be still HELD by that receive: the token retrieves "the same set of
///   messages, even if their visibility timeout has not yet expired", and once the hold that
///   receive took has lapsed the messages are the queue's to hand over again, so there is no
///   delivery left for the token to replay.
///
/// Either way the token is no longer a value this call can act on, which is what the refusal
/// states ([`receive_attempt_id_invalid_reason`]). A batch another caller MODIFIED is a
/// different fault with its own sentence ([`Queue::receive_attempt_was_modified`]).
pub fn receive_attempt_retry_refused(
    attempt: &ReceiveAttempt,
    asked_for: ReceiveParameters,
    now: SystemTime,
) -> bool {
    attempt.asked_for != asked_for
        || attempt
            .delivered
            .iter()
            .any(|delivered| delivered.invisible_until <= now)
}

/// Per-service state for com-amazonaws-sqs-amazonsqs. A handler reaches it through [`service_state`].
///
/// Every resource here belongs to ONE region — see "One namespace per region" in this
/// module's documentation — so each map is keyed by that region and every read takes it.
#[derive(Debug, Default)]
pub struct ComAmazonawsSqsAmazonsqsState {
    /// Every queue that exists, keyed by the `(region, QueueName)` pair that identifies
    /// one: a name is unique within one region's queues, so the same name in a second
    /// region is a second queue and both coexist here. Reached through
    /// [`Self::queue`] / [`Self::queue_mut`] / [`Self::queues_in`] rather than by
    /// indexing, so no caller can read one region's queue for another's.
    ///
    /// A `BTreeMap` rather than a `HashMap` so iteration is in region-and-name order:
    /// the order a listing pages over has to be the same on every call.
    pub queues: BTreeMap<(String, String), Queue>,
    /// The message movement tasks `StartMessageMoveTask` has started, oldest first.
    /// Bounded per source queue by [`MAX_MESSAGE_MOVE_TASKS_PER_QUEUE`].
    pub message_move_tasks: Vec<MessageMoveTask>,
    /// The queues `DeleteQueue` has removed, each keyed by the `(region, QueueName)` pair
    /// it was held under and carrying the instant it was removed: a name stays unavailable
    /// to `CreateQueue` in THAT region for [`QUEUE_DELETED_RECENTLY_INTERVAL`] after its
    /// queue was deleted. Entries lapse with that interval and are bounded by
    /// [`MAX_RECENTLY_DELETED_NAMES`].
    pub recently_deleted: BTreeMap<(String, String), SystemTime>,
    /// When each queue was last READ for its gauges, keyed by the same `(region, QueueName)`
    /// pair the queue itself is held under: one reading per queue per minute, which is what
    /// decides whether it owes another ([`queue_depth_metrics::publish_queue_metrics`]). An
    /// entry goes with its queue, so this map never holds more than [`queues`](Self::queues)
    /// does.
    pub last_sampled_at: BTreeMap<(String, String), SystemTime>,
    /// Until when the one queue-depth clock running over this store holds its claim, or `None`
    /// when no clock holds one — see [`queue_depth_metrics::drive_queue_metric_clock`].
    pub depth_clock_until: Option<SystemTime>,
    /// The task of that clock, so it can be stopped: a clock that outlives its claim is
    /// aborted when the next one takes it over.
    pub depth_clock: Option<::tokio::task::JoinHandle<()>>,
    /// The data key each queue on a customer managed KMS key is sealing its messages under,
    /// keyed by the same `(region, QueueName)` pair the queue itself is held under — at most
    /// one entry per queue, so the map never holds more than [`queues`](Self::queues) does.
    /// Read through [`Self::live_data_key`], which answers only a key that may still be
    /// reused; see [`data_keys`] for the window.
    pub data_keys: BTreeMap<(String, String), data_keys::QueueDataKey>,
    /// What a consumer waiting for this store's next message waits on: every send signals it,
    /// so an in-process consumer is handed the message as soon as it is enqueued rather than
    /// on the next tick of a cadence of its own. A wake-up and not state — see
    /// [`message_arrivals`].
    pub arrivals: message_arrivals::MessageArrivals,
}

/// A stored queue: the state the reported `Attributes` map is rebuilt from, plus the
/// messages it holds.
#[derive(Debug, Clone)]
pub struct Queue {
    pub name: String,
    /// The region the `CreateQueue` call that made this queue addressed, as its SigV4
    /// credential scope named it: the region whose namespace holds the queue, the one its
    /// [`arn`](Self::arn) carries, and the only one a later call can reach it through.
    pub region: String,
    /// What identifies THIS incarnation of the queue: minted when the queue was created,
    /// so a queue created again under a name a delete removed is a different incarnation
    /// of that name. Every receipt handle this queue mints carries it
    /// ([`mint_receipt_handle`](Self::mint_receipt_handle)), which is what lets a handle
    /// be traced back to the queue that issued it after the queue is gone.
    pub incarnation: String,
    pub arn: String,
    /// The configuration attributes the queue carries: what the create supplied,
    /// overlaid on the documented defaults, plus whatever a later
    /// `SetQueueAttributes` changed. Name-ordered so the reported map is stable.
    pub attributes: BTreeMap<String, String>,
    /// WHICH IDENTITY each account-principal value of the stored `Policy` named when that
    /// document was written, held as that entity's own unique id and keyed by the value the
    /// caller wrote — the binding a save of a resource policy takes, and what tells a grant
    /// saved for an entity from one saved for whatever stands at its ARN now (see
    /// [`stored_policy_principals`]).
    ///
    /// Empty for a queue carrying no document, and for one whose document names only
    /// principals this account is not the authority on, so it never holds more entries than
    /// the document has distinct identity principals — itself bounded by the published
    /// per-document principal count ([`policy_limits`]).
    pub policy_principal_ids: BTreeMap<String, String>,
    /// The queue's cost allocation tags: what the create carried, plus every tag a
    /// later `TagQueue` added or overwrote, bounded by [`MAX_TAGS_PER_QUEUE`].
    /// Key-ordered so the map `ListQueueTags` reports is stable, and case-sensitive
    /// (keys differing only in case are different tags), as the `TagQueue`
    /// documentation states.
    pub tags: BTreeMap<String, String>,
    /// The messages this queue holds, in arrival order. Bounded: at most
    /// [`MAX_MESSAGES_PER_QUEUE`] messages and [`MAX_RETAINED_MESSAGE_BYTES_PER_QUEUE`]
    /// bytes, with the store-wide [`MAX_RETAINED_MESSAGE_BYTES`] budget bounding every
    /// queue together.
    pub messages: VecDeque<StoredMessage>,
    /// Receipt handle -> message id, written only through
    /// [`record_receipt_handle`](Self::record_receipt_handle). At most ONE live handle
    /// per message: a later receive replaces the handle an earlier one minted, and a
    /// handle is dropped with its message — so this map never holds more entries than
    /// [`messages`](Self::messages), whatever the receive count.
    pub handles: HashMap<String, String>,
    /// The receipt handles this queue minted and a delete has since CONSUMED, in the
    /// order they were retired. A delete is idempotent — "the request succeeds, but the
    /// message might not be deleted" — so a handle whose message a delete already removed
    /// still names a deletion this queue has performed, which is what makes a repeat of
    /// that delete succeed instead of being refused. Bounded by
    /// [`MAX_DELETED_HANDLES_PER_QUEUE`]; a purge empties it with the message plane.
    pub deleted_handles: VecDeque<String>,
    /// The receipt handles this queue minted that a PURGE discarded the message of, in the
    /// order the purge retired them. "`PurgeQueue` deletes available messages in a queue
    /// (including in-flight messages)", so the purge — and not the consumer holding the
    /// handle — is what ended the delivery each of them names: a consumer RELEASING such a
    /// message afterwards (`ChangeMessageVisibility`) asks for the message to go back on a
    /// queue the purge already emptied, which is a request there is nothing left to do for
    /// rather than one to refuse ([`Queue::change_visibility`]). Bounded by
    /// [`MAX_DELETED_HANDLES_PER_QUEUE`], as every other ledger of retired handles is.
    pub purged_handles: VecDeque<String>,
    /// The receipt handles this queue minted that a LATER receive of the same message
    /// superseded, as `(receipt handle, message id)` in the order they were superseded —
    /// "if you receive a message more than once, each time you receive it, you get a
    /// different receipt handle". The message is still here, under the newer handle, so
    /// what a caller presenting the older one holds is a lease that has run out rather
    /// than a value that names nothing ([`ReceiptHandleRefusal::Expired`]). An entry goes
    /// when its message does, and the whole deque is bounded by
    /// [`MAX_SUPERSEDED_HANDLES_PER_QUEUE`]: past the bound the handles superseded
    /// earliest are forgotten first.
    pub superseded_handles: VecDeque<(String, String)>,
    /// The deduplication tokens this queue has accepted, keyed by
    /// `(deduplication scope, token)` — see [`Queue::deduplication_key`]. Only a FIFO
    /// queue writes here; entries lapse with [`DEDUPLICATION_INTERVAL`] and are bounded
    /// by [`MAX_DEDUPLICATION_TOKENS_PER_QUEUE`].
    pub deduplication: BTreeMap<(String, String), Deduplication>,
    /// The batch each `ReceiveRequestAttemptId` this queue has served handed over, keyed
    /// by that token. Only a FIFO receive writes here, and only when it handed something
    /// over; entries lapse with [`RECEIVE_REQUEST_ATTEMPT_INTERVAL`] and are bounded by
    /// [`MAX_RECEIVE_ATTEMPTS_PER_QUEUE`].
    pub receive_attempts: BTreeMap<String, ReceiveAttempt>,
    /// How many messages this queue has sequenced. The sequence number of the next one
    /// is derived from it, so "SequenceNumber continues to increase" across the queue
    /// and therefore across each of its message groups.
    pub sequenced: u128,
    pub created_at: SystemTime,
    /// When an attribute of this queue last changed; equals `created_at` until a
    /// `SetQueueAttributes` changes something.
    pub last_modified_at: SystemTime,
    /// When this queue last had a `PurgeQueue` accepted, if it ever has: a further
    /// purge inside [`PURGE_QUEUE_INTERVAL`] of that instant is what
    /// `PurgeQueueInProgress` reports.
    pub purged_at: Option<SystemTime>,
    /// The message this queue last handed over, on a standard queue: where the next
    /// receive's sample of the visible messages ENTERS their arrival order, so a backlog
    /// larger than one receive may carry does not withhold the messages behind it (see
    /// [`Queue::delivery_order`]). Held as the `MessageId`, because the positions of a
    /// queue's messages move as messages are deleted out of it. `None` until a receive has
    /// handed anything over.
    pub delivery_cursor: Option<String>,
    /// What this queue's data-plane calls have contributed to the `AWS/SQS` counters and
    /// this service has not published yet — see [`Queue::count_traffic`]. Drained by the
    /// seam every request passes through, and bounded there.
    pub counted_traffic: Vec<CountedTraffic>,
    /// Which publishing period each of this queue's counters last counted an event in,
    /// keyed by that counter and held as the minute that period is — what tells a period
    /// whose own observations report it from one that carried nothing and so owes an
    /// explicit zero ([`Queue::counter_zeroes`]). At most one entry per counter, so this
    /// never holds more than [`QueueTraffic`] has variants.
    pub counted_minutes: BTreeMap<QueueTraffic, u64>,
    /// The message groups this queue has taken a message into, and when it last took one,
    /// keyed by `MessageGroupId`.
    ///
    /// A group this queue has held a message in has a reading of its own published for as
    /// long as the queue remembers it ([`queue_depth_metrics::group_readings`]), so a group
    /// that has gone QUIET reports the empty backlog it stands at rather than losing its
    /// series: a reader has to be able to tell a tenant whose messages are all worked off
    /// from a tenant the queue has never held one for. Bounded by
    /// [`MAX_MESSAGE_GROUPS_PER_QUEUE`]: past it the groups whose last message is oldest are
    /// forgotten first, exactly as the deduplication tokens are.
    pub message_groups: BTreeMap<String, SystemTime>,
}

impl Queue {
    /// A queue as a create makes one: held in `region`'s namespace under `name`, carrying
    /// `attributes` and `tags`, with nothing in its message plane yet.
    ///
    /// The one place a queue record comes into being, so every API that provisions one —
    /// `CreateQueue`, and the Cloud Control API resource handler that stands behind
    /// `AWS::SQS::Queue` — makes the SAME record: the same ARN for the name, a fresh
    /// incarnation, and a queue nothing has sent to, purged or received from.
    ///
    /// No url is stored with it: a queue is addressed by its `(account, QueueName)` pair,
    /// and the url a call REPORTS names the endpoint that call reached
    /// ([`queue_addressing::reported_queue_url`]), so there is no one string to keep here.
    pub fn created(
        region: &str,
        name: &str,
        attributes: BTreeMap<String, String>,
        tags: BTreeMap<String, String>,
        now: SystemTime,
    ) -> Self {
        Self {
            name: name.to_string(),
            region: region.to_string(),
            // A create makes a NEW incarnation of the name, whether or not a queue has
            // carried it before: the handles the previous one minted name that one, so
            // presenting one to this queue is presenting a handle of a queue that is gone.
            incarnation: new_identifier(),
            arn: queue_arn(region, name),
            attributes,
            // A create binds the principals of the document it supplied, which the caller
            // records on the record it just made ([`stored_policy_principals`]): the binding
            // needs the identity store, which this constructor is not handed.
            policy_principal_ids: BTreeMap::new(),
            tags,
            messages: VecDeque::new(),
            handles: HashMap::new(),
            // A queue nobody has deleted a message from yet has retired no receipt handle.
            deleted_handles: VecDeque::new(),
            // And nobody has purged one of its messages either.
            purged_handles: VecDeque::new(),
            // Nor has any receive of it been superseded by a later one.
            superseded_handles: VecDeque::new(),
            deduplication: BTreeMap::new(),
            receive_attempts: BTreeMap::new(),
            // Nothing has been sequenced yet, so the first message this queue sequences
            // gets the first sequence number.
            sequenced: 0,
            created_at: now,
            // Nothing has changed the queue yet, so it was last modified when it was
            // created.
            last_modified_at: now,
            // A queue nobody has purged holds no purge instant, so the first `PurgeQueue`
            // on it is accepted.
            purged_at: None,
            // No receive has handed anything over yet, so the first receive of a standard
            // queue samples from its oldest message.
            delivery_cursor: None,
            // Nothing has been sent to, received from or deleted out of this queue yet, so
            // its counters have nothing to publish.
            counted_traffic: Vec::new(),
            // Nor has any period of this queue counted an event, so the first reading of it
            // owes a zero in every counter.
            counted_minutes: BTreeMap::new(),
            // And nothing has been sent to any message group of it, so it has no group to
            // read either.
            message_groups: BTreeMap::new(),
        }
    }

    /// Every attribute this queue has a value for: its stored configuration, the three
    /// the record itself derives (`QueueArn`, `CreatedTimestamp`,
    /// `LastModifiedTimestamp`), the three that count the messages it holds and the
    /// encryption the queue is under ([`encryption::report`], since a queue is always
    /// on one of the two server-side encryption options whether or not its create named
    /// one).
    ///
    /// The two timestamps are reported "in seconds (epoch time)", per their own
    /// entries in the `AttributeNames` documentation.
    pub fn reported_attributes(&self, now: SystemTime) -> BTreeMap<String, String> {
        let mut reported = self.attributes.clone();
        encryption::report(&self.attributes, &mut reported);
        reported.insert("QueueArn".to_string(), self.arn.clone());
        reported.insert(
            "CreatedTimestamp".to_string(),
            epoch_seconds(self.created_at),
        );
        reported.insert(
            "LastModifiedTimestamp".to_string(),
            epoch_seconds(self.last_modified_at),
        );
        let (visible, in_flight, delayed) = self.counts(now);
        reported.insert(
            "ApproximateNumberOfMessages".to_string(),
            visible.to_string(),
        );
        reported.insert(
            "ApproximateNumberOfMessagesNotVisible".to_string(),
            in_flight.to_string(),
        );
        reported.insert(
            "ApproximateNumberOfMessagesDelayed".to_string(),
            delayed.to_string(),
        );
        reported
    }

    /// Whether this queue is a FIFO queue, which is what makes the FIFO-only
    /// attributes applicable to it.
    pub fn is_fifo(&self) -> bool {
        self.boolean(FIFO_QUEUE_ATTRIBUTE)
    }

    /// This queue's access policy — the document its `Policy` attribute carries — or
    /// `None` when it carries none, which is a queue no resource-based statement is in
    /// force for.
    pub fn policy(&self) -> Option<&str> {
        self.attributes.get(POLICY).map(String::as_str)
    }

    /// Where this queue's messages are dead-lettered and after how many deliveries: the
    /// `QueueName` its `RedrivePolicy` names in `deadLetterTargetArn` and that policy's
    /// `maxReceiveCount`, or `None` for a queue carrying no such policy.
    ///
    /// The count is "the number of times a message is delivered to the source queue
    /// before being moved to the dead-letter queue", so a policy that names a target but
    /// no count configures no dead-lettering: there is no number of deliveries to pass.
    /// The policy is parsed once for both members, because a receive asks this of its
    /// queue on every poll.
    ///
    /// The target ARN is read in THIS queue's own region, exactly as
    /// [`ComAmazonawsSqsAmazonsqsState::dead_letter_source_queue_names`] reads it: a
    /// redrive link never crosses a region, so an ARN naming another region's queue names
    /// no dead-letter target of this one.
    pub fn dead_letter_target(&self) -> Option<(String, u32)> {
        let policy = parsed_redrive_policy(self.attributes.get(REDRIVE_POLICY)?)?;
        let target = queue_name_from_arn(redrive_target_arn(&policy)?, &self.region)?.to_string();
        Some((target, redrive_max_receive_count(&policy)?))
    }

    /// Whether this queue, AS A DEAD-LETTER TARGET, admits the queue whose ARN is
    /// `source_arn` as one of its dead-letter source queues.
    ///
    /// The decision is this queue's own `RedriveAllowPolicy`, whose `redrivePermission`
    /// "defines which source queues can specify the current queue as the dead-letter
    /// queue": `allowAll` — the documented DEFAULT, which is what a queue carrying no such
    /// policy is on — admits every source queue of the account and region, `denyAll` admits
    /// none, and `byQueue` admits "only queues specified by the `sourceQueueArns`
    /// parameter". A value that is not a JSON object, or that names a permission outside
    /// that published set, restricts nothing: it leaves the queue on the documented
    /// default rather than inventing a fourth permission type.
    ///
    /// Every path that would make this queue the dead-letter target of another asks this:
    /// the association a `RedrivePolicy` write creates, and each automatic redrive of a
    /// message out of a queue already associated — the permission is the dead-letter
    /// queue's current one, so one tightened after the wiring was made governs the next
    /// move as well.
    pub fn admits_dead_letter_source(&self, source_arn: &str) -> bool {
        let Some(policy) = self.attributes.get(REDRIVE_ALLOW_POLICY) else {
            return true;
        };
        let Ok(document) = ::serde_json::from_str::<::serde_json::Value>(policy) else {
            return true;
        };
        match document
            .get(REDRIVE_PERMISSION_MEMBER)
            .and_then(::serde_json::Value::as_str)
            .map(str::trim)
        {
            Some(REDRIVE_PERMISSION_DENY_ALL) => false,
            Some(REDRIVE_PERMISSION_BY_QUEUE) => document
                .get(SOURCE_QUEUE_ARNS_MEMBER)
                .and_then(::serde_json::Value::as_array)
                .is_some_and(|listed| {
                    listed
                        .iter()
                        .filter_map(::serde_json::Value::as_str)
                        .any(|arn| arn.trim() == source_arn)
                }),
            _ => true,
        }
    }

    /// The customer master key this queue's messages are encrypted under, or `None` for
    /// a queue on the Amazon SQS owned key — see
    /// [`encryption::configured_master_key`]. A call that has to use the key asks
    /// [`encryption::authorize_master_key`] about it first.
    pub fn master_key_id(&self) -> Option<&str> {
        encryption::configured_master_key(&self.attributes)
    }

    /// Whether boolean attribute `name` is set on this queue. "Valid values are true
    /// and false", so anything else — including no value at all — is false. The value set
    /// is the boolean itself, so the word is read without regard to case
    /// ([`reads_as_true`]).
    pub fn boolean(&self, name: &str) -> bool {
        self.attributes.get(name).is_some_and(|value| reads_as_true(value))
    }

    /// The configured value of integer attribute `name`, falling back to the
    /// documented default when the queue carries no value (or an unparseable one).
    pub fn integer(&self, name: &str) -> i64 {
        let default = settable_attribute(name)
            .and_then(|spec| spec.default)
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or(0);
        self.attributes
            .get(name)
            .and_then(|raw| raw.trim().parse::<i64>().ok())
            .unwrap_or(default)
    }

    /// (visible, in flight, delayed) message counts at `now`.
    pub fn counts(&self, now: SystemTime) -> (usize, usize, usize) {
        let mut counts = (0usize, 0usize, 0usize);
        for message in &self.messages {
            match message.visibility(now) {
                Visibility::Visible => counts.0 += 1,
                Visibility::InFlight => counts.1 += 1,
                Visibility::Delayed => counts.2 += 1,
            }
        }
        counts
    }

    /// Whether this queue derives a message's deduplication token from its body rather
    /// than requiring the sender to supply one.
    pub fn content_based_deduplication(&self) -> bool {
        self.boolean(CONTENT_BASED_DEDUPLICATION)
    }

    /// The key the deduplication token `token` of a message in group `group` is
    /// remembered under.
    ///
    /// `DeduplicationScope` "specifies whether message deduplication occurs at the
    /// message group or queue level": under `messageGroup` the same token in two groups
    /// is two tokens, so the group is part of the key; at queue level — the default —
    /// the token alone is the key, whatever group it arrived in.
    pub fn deduplication_key(&self, group: &str, token: &str) -> (String, String) {
        let per_group = self
            .attributes
            .get(DEDUPLICATION_SCOPE)
            .is_some_and(|value| value == DEDUPLICATION_SCOPE_MESSAGE_GROUP);
        let scope = if per_group {
            group.to_string()
        } else {
            String::new()
        };
        (scope, token.to_string())
    }

    /// Remember that `key` admitted the message `record` names, forgetting the oldest
    /// tokens if that takes the queue past
    /// [`MAX_DEDUPLICATION_TOKENS_PER_QUEUE`](crate::state::MAX_DEDUPLICATION_TOKENS_PER_QUEUE).
    pub fn record_deduplication(&mut self, key: (String, String), record: Deduplication) {
        self.deduplication.insert(key, record);
        while self.deduplication.len() > MAX_DEDUPLICATION_TOKENS_PER_QUEUE {
            let Some(oldest) = self
                .deduplication
                .iter()
                .min_by_key(|(_, remembered)| remembered.accepted_at)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.deduplication.remove(&oldest);
        }
    }

    /// Remember that the receive served under `attempt_id` handed `attempt` over,
    /// forgetting the oldest attempts if that takes the queue past
    /// [`MAX_RECEIVE_ATTEMPTS_PER_QUEUE`](crate::state::MAX_RECEIVE_ATTEMPTS_PER_QUEUE).
    pub fn record_receive_attempt(&mut self, attempt_id: String, attempt: ReceiveAttempt) {
        self.receive_attempts.insert(attempt_id, attempt);
        while self.receive_attempts.len() > MAX_RECEIVE_ATTEMPTS_PER_QUEUE {
            let Some(oldest) = self
                .receive_attempts
                .iter()
                .min_by_key(|(_, remembered)| remembered.served_at)
                .map(|(attempt_id, _)| attempt_id.clone())
            else {
                break;
            };
            self.receive_attempts.remove(&oldest);
        }
    }

    /// Whether the batch `attempt` handed over has been modified since, so it can no
    /// longer be handed over again.
    ///
    /// A retry works "if none of the messages have been modified (deleted or had their
    /// visibility changes)": a message the queue no longer holds was deleted, and one
    /// whose receipt handle names another message, or whose invisible-until instant is no
    /// longer the one the receive left, had its visibility changed. An instant the CLOCK
    /// lapsed is not a modification — nobody touched the message, so the retry still owes the
    /// same batch, and neither is the LEASE that lapse ended on a FIFO queue
    /// ([`end_handle_lease`](Self::end_handle_lease)): the handle still names the message it
    /// was minted for, and the retry is what hands it back and hides the batch again.
    pub fn receive_attempt_was_modified(&self, attempt: &ReceiveAttempt) -> bool {
        attempt.delivered.iter().any(|delivered| {
            let held = self
                .messages
                .iter()
                .find(|message| message.message_id == delivered.message_id);
            let Some(message) = held else {
                return true;
            };
            let names_the_message = self.handles.get(&delivered.receipt_handle)
                == Some(&delivered.message_id)
                || self.superseded_message_id(&delivered.receipt_handle)
                    == Some(delivered.message_id.as_str());
            !names_the_message
                || message
                    .invisible_until
                    .is_some_and(|until| until != delivered.invisible_until)
        })
    }

    /// Give `receipt_handle` the lease on `message_id` again.
    ///
    /// The retry of a receive under a `ReceiveRequestAttemptId` hands "the same messages and
    /// receipt handles" back and resets their visibility timeout, so the lease those handles
    /// carry runs again from that retry — whether it had ended with the window
    /// ([`end_handle_lease`](Self::end_handle_lease)) or was still running.
    pub fn renew_handle_lease(&mut self, receipt_handle: &str, message_id: &str) {
        self.superseded_handles
            .retain(|(handle, _)| handle != receipt_handle);
        self.record_receipt_handle(receipt_handle.to_string(), message_id);
    }

    /// Mint the next sequence number for this queue: a decimal integer inside 128 bits
    /// that is larger than every one it has already assigned.
    pub fn next_sequence_number(&mut self) -> String {
        self.sequenced = self.sequenced.saturating_add(1);
        SEQUENCE_NUMBER_BASE
            .saturating_add(self.sequenced)
            .to_string()
    }

    /// The indexes, in the order they are to be handed over, of at most `max` messages
    /// this queue may deliver at `now`.
    ///
    /// A standard queue hands over a SAMPLE of what is visible, in arrival order. One
    /// receive of such a queue "is the default behavior where a weighted random set of
    /// machines is sampled on a `ReceiveMessage` call. Therefore, only the messages on the
    /// sampled machines are returned ... If this happens, repeat the request" — so which
    /// visible messages one call carries is the queue's to choose, and what the caller is
    /// promised is that REPEATING the request reaches the others. A queue with no more
    /// visible messages than one receive may carry hands over all of them, which is every
    /// visible message in arrival order; past that bound the walk ENTERS that order after
    /// the message the last delivery came from
    /// ([`delivery_cursor`](Self::delivery_cursor)), wrapping around, so a backlog of
    /// visible messages cannot withhold the ones behind it: a consumer that keeps polling a
    /// queue it never deletes from is handed every message it holds, the ones that arrived
    /// since included, instead of the same oldest `max` for ever.
    ///
    /// A FIFO queue
    /// hands over each message group's messages "one at a time, in strict order,
    /// ensuring that no two messages from the same group are processed simultaneously":
    /// a group holding a message in flight with a consumer hands over nothing more until
    /// that message is deleted or comes back, so one group is worked on at a time.
    /// Other groups are unaffected, which is what lets several ordered streams share
    /// one queue.
    ///
    /// INSIDE a group the order is the SEND order, always: a group is handed over "in strict
    /// order", so a message a delivery hid and that came BACK — its visibility window lapsed,
    /// or a consumer handed it back by changing that window to zero, or the receive took it
    /// under a zero-length window — is handed over again at the position it was sent in, ahead
    /// of every member of its group sent after it, and not behind them. A consumer that lets a
    /// delivery lapse therefore retries the SAME message, with one more delivery counted
    /// against it, rather than seeing the group move on past a message it has not finished.
    ///
    /// A batch is filled group by group: the whole run one group has available goes in before
    /// the next group is reached, so one receive spanning several groups carries each of them
    /// as one contiguous run in send order rather than alternating between them.
    ///
    /// Order is defined WITHIN a message group only, so which group a receive reaches first is
    /// the queue's to choose: the groups are taken in the order their own heads became
    /// available ([`StoredMessage::available_since`]), which keeps every eligible group
    /// reachable — a group whose head a consumer just handed back became available now and so
    /// goes behind the groups that have been waiting, instead of being served for ever.
    pub fn delivery_order(&self, now: SystemTime, max: usize) -> Vec<usize> {
        if !self.is_fifo() {
            let visible: Vec<usize> = self
                .messages
                .iter()
                .enumerate()
                .filter(|(_, message)| message.visibility(now) == Visibility::Visible)
                .map(|(index, _)| index)
                .collect();
            // Everything visible fits in one hand-over, so the sample is all of it and
            // there is nothing to rotate over.
            if visible.len() <= max {
                return visible;
            }
            // Where this walk enters the arrival order: after the message the last
            // delivery came from, which is the first visible message that arrived after
            // it, and the oldest visible message once the walk has wrapped past the
            // newest.
            let entering = self
                .delivery_cursor
                .as_deref()
                .and_then(|served| {
                    let served = self
                        .messages
                        .iter()
                        .position(|message| message.message_id == served)?;
                    visible.iter().position(|index| *index > served)
                })
                .unwrap_or(0);
            // At most `max` of them, and never one twice: the walk is bounded by how many
            // visible messages there are, whatever a caller asks for.
            let mut taking: Vec<usize> = (0..max.min(visible.len()))
                .filter_map(|offset| visible.get((entering + offset) % visible.len()))
                .copied()
                .collect();
            // Handed over in arrival order, as a queue whose whole backlog fits in one
            // receive hands its messages over: the rotation decides WHICH of the visible
            // messages this receive carries, not the order they reach the consumer in.
            taking.sort_unstable();
            return taking;
        }

        // A group one of whose messages is IN FLIGHT with a consumer is blocked: one message
        // of a group is processed at a time, so nothing more of that group is handed over
        // until the message in flight is deleted or comes back.
        let blocked: BTreeSet<&str> = self
            .messages
            .iter()
            .filter(|message| message.visibility(now) == Visibility::InFlight)
            .map(StoredMessage::group)
            .collect();
        // What is left is deliverable, collected per message group: a group's run is read off
        // the queue in arrival order, which is the SEND order of that group's members — the
        // order "in strict order" names, whether a member is waiting for its first delivery or
        // came back from one, so a released message is handed over at the position it was sent
        // in rather than behind the members sent after it.
        let mut runs: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (index, message) in self.messages.iter().enumerate() {
            if message.visibility(now) != Visibility::Visible || blocked.contains(message.group()) {
                continue;
            }
            runs.entry(message.group()).or_default().push(index);
        }
        // Which group this receive reaches first: the one whose own head has been available
        // longest, so a group whose head a consumer handed back goes behind the groups still
        // waiting and every eligible group is reached.
        let mut groups: Vec<Vec<usize>> = runs.into_values().collect();
        groups.sort_by_key(|run| {
            let head = run.first().copied();
            (
                head.and_then(|index| self.messages.get(index))
                    .map(StoredMessage::available_since),
                head,
            )
        });
        // Filled group by group, so each group this batch carries is one contiguous run.
        let mut taking: Vec<usize> = Vec::with_capacity(max.min(self.messages.len()));
        for run in groups {
            let Some(room) = max.checked_sub(taking.len()).filter(|room| *room > 0) else {
                break;
            };
            taking.extend(run.into_iter().take(room));
        }
        taking
    }

    /// Remember which message the delivery this receive is making came from, so the next
    /// one samples the visible messages that arrived after it
    /// ([`delivery_order`](Self::delivery_order)).
    ///
    /// Only a standard queue samples over messages: a FIFO queue hands each group over in send
    /// order and reaches the groups in the order their own heads became available, both read
    /// off the messages themselves, so there is no cursor of its own to keep.
    pub fn record_delivered_message(&mut self, message_id: &str) {
        if !self.is_fifo() {
            self.delivery_cursor = Some(message_id.to_string());
        }
    }

    /// Hand the next batch this queue may deliver at `now` — at most `max` messages, in
    /// [`delivery_order`](Self::delivery_order) — to a consumer, and answer what was handed
    /// over.
    ///
    /// This is the ONE place a delivery is recorded, for every consumer of a queue: the
    /// caller's own `ReceiveMessage` and a poller another service runs over the same queue
    /// both count a delivery the same way, because `maxReceiveCount` is "the number of
    /// times a message is delivered to the source queue before being moved to the
    /// dead-letter queue" whoever the consumer was. Each message handed over has both its
    /// delivery counts raised, is hidden until `invisible_until` ("The parameter is applied
    /// to the messages that Amazon SQS returns in the response"), carries the instant it
    /// was handed over, and gets a freshly minted receipt handle — "if you receive a
    /// message more than once, each time you receive it, you get a different receipt
    /// handle" — which supersedes the handle an earlier delivery of it minted.
    ///
    /// The messages are left IN the queue: only a delete removes one, and a delivery whose
    /// consumer never deletes it is exactly the case the queue's `RedrivePolicy` bounds. Each
    /// entry answered therefore carries the POSITION in [`messages`](Self::messages) the
    /// message was handed over from, so a caller that has to read the stored message again —
    /// to project the wire message a receive answers with — walks to it instead of searching
    /// the queue for it. The position is this hand-over's: nothing here removes or reorders a
    /// message, so it holds until something else does.
    pub fn hand_over(
        &mut self,
        now: SystemTime,
        max: usize,
        invisible_until: SystemTime,
    ) -> Vec<(usize, DeliveredMessage)> {
        let taking = self.delivery_order(now, max);
        let mut handed: Vec<(usize, DeliveredMessage)> = Vec::with_capacity(taking.len());
        // The message the last of these deliveries came from, which is where the next receive
        // of a standard queue enters the arrival order of what is visible then.
        let mut served_message: Option<String> = None;
        for index in taking {
            // The handle is minted for a message this queue really holds, so an index it does
            // not hold costs nothing.
            if self.messages.get(index).is_none() {
                continue;
            }
            let receipt_handle = self.mint_receipt_handle();
            let Some(message) = self.messages.get_mut(index) else {
                continue;
            };
            message.receive_count = message.receive_count.saturating_add(1);
            // This queue's own count of the deliveries it has made, which is what its
            // `RedrivePolicy` bounds: this delivery is one of them.
            message.queue_receive_count = message.queue_receive_count.saturating_add(1);
            if message.first_received_at.is_none() {
                message.first_received_at = Some(now);
            }
            // The instant this handle was minted at, which is where the span a later
            // visibility change may still ask for is counted from.
            message.last_received_at = Some(now);
            message.invisible_until = Some(invisible_until);
            served_message = Some(message.message_id.clone());
            handed.push((
                index,
                DeliveredMessage {
                    message_id: message.message_id.clone(),
                    receipt_handle,
                    invisible_until,
                },
            ));
        }
        if let Some(message_id) = served_message {
            self.record_delivered_message(&message_id);
        }
        for (_, delivered) in &handed {
            // Replaces the handle an earlier delivery minted for this message, so
            // re-receiving cannot accumulate handles.
            self.record_receipt_handle(delivered.receipt_handle.clone(), &delivered.message_id);
        }
        // Every one of them is a message this queue's consumers were handed, which is what the
        // `AWS/SQS` received counter counts. Counted HERE, the one path every delivery takes,
        // so a poller another service runs over this queue is counted like this service's own
        // receive.
        let delivered = handed.len();
        self.count_traffic(QueueTraffic::MessagesReceived, count_as_f64(delivered), now);
        handed
    }

    /// Count, against the messages this queue was about to hand over at `now`, a delivery
    /// it could not make.
    ///
    /// A receive that found messages to hand over and was then refused the data key they
    /// are sealed under made a delivery ATTEMPT: the queue took the messages out to hand
    /// them over and the hand-over failed. `maxReceiveCount` is "the number of times a
    /// message is delivered to the source queue before being moved to the dead-letter
    /// queue", and it counts that attempt — which is why a consumer that cannot decrypt a
    /// queue's messages drives them to the queue's dead-letter target instead of being
    /// handed the same undecryptable message forever.
    ///
    /// Nothing is handed over, so no receipt handle is minted and no message is hidden: a
    /// message no consumer received is in flight with nobody, and the next receive sees it
    /// at once.
    pub fn count_refused_delivery(&mut self, now: SystemTime, max: usize) {
        for index in self.delivery_order(now, max) {
            let Some(message) = self.messages.get_mut(index) else {
                continue;
            };
            message.receive_count = message.receive_count.saturating_add(1);
            message.queue_receive_count = message.queue_receive_count.saturating_add(1);
        }
    }

    /// Materialise everything the CLOCK already made due on this queue: drop messages
    /// whose retention period has elapsed, return messages whose visibility timeout has
    /// lapsed to the visible set, and forget deduplication tokens whose interval has
    /// run out. All three were owed at `now` whether or not anybody called, which is
    /// why a reporting operation may apply them.
    pub fn materialise_due(&mut self, now: SystemTime) {
        let retention = seconds(self.integer(MESSAGE_RETENTION_PERIOD));
        let mut expired: Vec<String> = Vec::new();
        self.messages.retain(|message| {
            let due = lapsed(message.retention_from, retention, now);
            if due {
                expired.push(message.message_id.clone());
            }
            !due
        });
        if !expired.is_empty() {
            self.handles.retain(|_, id| !expired.contains(id));
            self.forget_superseded_handles(&expired);
        }
        // Only a FIFO queue ends a handle's lease with the window: read once, because the
        // loop below borrows this queue's messages.
        let fifo = self.is_fifo();
        let mut released: Vec<String> = Vec::new();
        for message in &mut self.messages {
            if message.invisible_until.is_some_and(|until| now >= until) {
                // The hold lapsed AT the instant it was set to, which is when the message
                // became available again: kept so clearing the hold does not lose it
                // ([`StoredMessage::available_since`]).
                message.visible_again_at = message.invisible_until;
                message.invisible_until = None;
                if fifo {
                    released.push(message.message_id.clone());
                }
            }
        }
        // On a FIFO queue the lease a receive handed over ends WITH the window it was handed
        // under: the message has been released back to the queue for the next consumer of
        // its group, so the handle that receive minted no longer acts on it and is
        // [`Expired`](ReceiptHandleRefusal::Expired) \u2014 exactly as a later receive of the
        // message makes it. A standard queue's handle keeps naming its message, which is why
        // this is the FIFO queue's own rule
        // ([`message_id_for_handle`](Self::message_id_for_handle)).
        for message_id in released {
            self.end_handle_lease(&message_id);
        }
        // A token suppresses a resend only "during the 5-minute deduplication
        // interval"; past it, "Amazon SQS can't detect duplicate messages".
        self.deduplication.retain(|_, remembered| {
            !lapsed(remembered.accepted_at, DEDUPLICATION_INTERVAL, now)
        });
        // "You can use ReceiveRequestAttemptId only for 5 minutes after a ReceiveMessage
        // action", so past that a token names no batch and a receive carrying it is a
        // fresh one.
        self.receive_attempts.retain(|_, remembered| {
            remembered
                .served_at
                .checked_add(RECEIVE_REQUEST_ATTEMPT_INTERVAL)
                .is_none_or(|lapses| now < lapses)
        });
    }

    /// Re-derive, from this queue's CURRENT `DelaySeconds`, when each message it
    /// already holds becomes available — which is what a `DelaySeconds` change does to
    /// a FIFO queue and does not do to a standard one.
    ///
    /// "For standard queues, the per-queue delay setting is not retroactive — changing
    /// the setting doesn't affect the delay of messages already in the queue. For FIFO
    /// queues, the per-queue delay setting is retroactive — changing the setting affects
    /// the delay of messages already in the queue" (the `DelaySeconds` attribute's own
    /// documentation). A FIFO send carries no per-message delay either ("you can't set
    /// DelaySeconds per message ... only on a queue level"), so the queue's value is the
    /// only delay a stored FIFO message has and re-deriving it from the instant the
    /// message was sent loses nothing.
    ///
    /// A delay governs a message's FIRST delivery, so a message already handed to a
    /// consumer keeps the availability it was delivered under.
    pub fn reapply_delay_seconds(&mut self) {
        if !self.is_fifo() {
            return;
        }
        let delay = self.integer(DELAY_SECONDS);
        for message in &mut self.messages {
            if message.first_received_at.is_some() {
                continue;
            }
            message.available_at = after(message.sent_at, delay);
        }
    }

    /// Mint a receipt handle for a receive of one of this queue's messages: one opaque
    /// token, encoding this queue's incarnation, a fresh token identifying the receive and
    /// the queue's ARN, so the handle names the queue that issued it.
    ///
    /// A handle is "associated with a specific instance of receiving a message" and Amazon
    /// SQS hands it over as a single long encoded token, so what this service puts in a
    /// handle travels INSIDE the encoding ([`encoded_opaque_token`]) rather than in the
    /// token's own text: a consumer reads the value as opaque, which is what it is.
    ///
    /// The handle a consumer holds therefore carries its own provenance: a later call that
    /// presents it to another queue, or to a queue created again under the same name, is
    /// answered for what the handle IS rather than for what some live table happens to
    /// hold ([`receipt_handle_incarnation`]).
    pub fn mint_receipt_handle(&self) -> String {
        encoded_opaque_token(&format!(
            "{}{RECEIPT_HANDLE_FIELD_SEPARATOR}{}{RECEIPT_HANDLE_FIELD_SEPARATOR}{}",
            self.incarnation,
            new_identifier(),
            self.arn,
        ))
    }

    /// Record the receipt handle a receive just minted for `message_id`, remembering the
    /// handle an earlier receive minted for it as superseded.
    ///
    /// Amazon SQS documents exactly this behaviour: "If you receive a message more than
    /// once, each time you receive it, you get a different receipt handle. You must
    /// provide the most recently received receipt handle when you request to delete the
    /// message." Holding one live handle per message rather than accumulating them is also
    /// what bounds [`handles`](Self::handles) by the message count.
    pub fn record_receipt_handle(&mut self, receipt_handle: String, message_id: &str) {
        let superseded: Vec<String> = self
            .handles
            .iter()
            .filter(|(handle, id)| id.as_str() == message_id && *handle != &receipt_handle)
            .map(|(handle, _)| handle.clone())
            .collect();
        self.handles.retain(|_, id| id != message_id);
        for handle in superseded {
            self.remember_superseded_handle(handle, message_id);
        }
        self.handles.insert(receipt_handle, message_id.to_string());
    }

    /// End the lease the live receipt handle of `message_id` carries: the handle stops
    /// acting on the message and becomes one a later call is refused for as expired, while
    /// the message itself stays in this queue.
    ///
    /// The one way a lease ends other than by being replaced: a FIFO queue's visibility
    /// window lapsing ([`materialise_due`](Self::materialise_due)). It is recorded in the
    /// same place a replaced handle is, so every caller that resolves a handle tells the two
    /// apart the same way.
    fn end_handle_lease(&mut self, message_id: &str) {
        let leased: Vec<String> = self
            .handles
            .iter()
            .filter(|(_, id)| id.as_str() == message_id)
            .map(|(handle, _)| handle.clone())
            .collect();
        self.handles.retain(|_, id| id != message_id);
        for handle in leased {
            self.remember_superseded_handle(handle, message_id);
        }
    }

    /// Remember `receipt_handle` as one a later receive of `message_id` replaced, bounded
    /// by [`MAX_SUPERSEDED_HANDLES_PER_QUEUE`].
    fn remember_superseded_handle(&mut self, receipt_handle: String, message_id: &str) {
        if self
            .superseded_handles
            .iter()
            .any(|(handle, _)| *handle == receipt_handle)
        {
            return;
        }
        self.superseded_handles
            .push_back((receipt_handle, message_id.to_string()));
        while self.superseded_handles.len() > MAX_SUPERSEDED_HANDLES_PER_QUEUE {
            self.superseded_handles.pop_front();
        }
    }

    /// The message `receipt_handle` was minted for, where a LATER receive of that message
    /// has since replaced it — or `None` for any other value.
    ///
    /// An entry is dropped with its message, so one that is here names a message this
    /// queue still holds.
    fn superseded_message_id(&self, receipt_handle: &str) -> Option<&str> {
        self.superseded_handles
            .iter()
            .find(|(handle, _)| names_the_handle(handle, receipt_handle))
            .map(|(_, message_id)| message_id.as_str())
    }

    /// Whether `receipt_handle` is one this queue minted whose LEASE has ended and that no
    /// longer acts on its message: a later receive took the lease, or the visibility window
    /// the handle was minted under lapsed. The handle's lease is over, the message is not.
    /// Only a FIFO queue has such handles — see
    /// [`message_id_for_handle`](Self::message_id_for_handle).
    pub fn expired_handle(&self, receipt_handle: &str) -> bool {
        self.is_fifo() && self.superseded_message_id(receipt_handle).is_some()
    }

    /// Forget every superseded handle of the messages `message_ids` names: a handle lives
    /// no longer than the message it was minted for.
    fn forget_superseded_handles(&mut self, message_ids: &[String]) {
        self.superseded_handles
            .retain(|(_, id)| !message_ids.contains(id));
    }

    /// The id of the message `receipt_handle` names, or why it names none.
    ///
    /// A handle this queue holds today names its message, and so does one a later receive
    /// of that message superseded: "the receipt handle is associated with a specific
    /// instance of receiving a message" and the message is still here, so a consumer that
    /// kept the handle it was first handed still acts on it.
    ///
    /// A FIFO queue is the exception. There a message is "processed one at a time, in
    /// strict order", so the receive that takes a message takes the LEASE on it with it:
    /// once that lease has ended — a later receive has handed the message to a consumer, or
    /// the visibility window the handle was minted under has lapsed and released the message
    /// back to the queue — the handle no longer acts on it and is
    /// [`Expired`](ReceiptHandleRefusal::Expired) — otherwise two consumers of one message
    /// group could both act on the one message either of them is meant to be processing
    /// alone.
    ///
    /// A handle whose message has been deleted, purged or expired names nothing, and a
    /// value that is not formed as a handle at all names nothing either — which is the
    /// distinction a caller recovers from differently.
    ///
    /// A value is matched against the handles this queue holds by its LEADING content
    /// ([`names_the_handle`]), so characters appended after a handle are ignored and
    /// characters placed before one leave the value naming no handle.
    pub fn message_id_for_handle(
        &self,
        receipt_handle: &str,
    ) -> Result<String, ReceiptHandleRefusal> {
        if let Some(message_id) = self.minted_handle_message_id(receipt_handle) {
            return Ok(message_id);
        }
        if let Some(message_id) = self.superseded_message_id(receipt_handle) {
            if self.is_fifo() {
                return Err(ReceiptHandleRefusal::Expired);
            }
            return Ok(message_id.to_string());
        }
        Err(if is_receipt_handle(receipt_handle) {
            ReceiptHandleRefusal::NoSuchMessage
        } else {
            ReceiptHandleRefusal::Malformed
        })
    }

    /// The message a handle this queue HOLDS today names, read the way Amazon SQS reads a
    /// handle a request carries: by its leading content ([`names_the_handle`]).
    ///
    /// The longest handle the value leads with wins, so a value that leads with two of them
    /// names the message of the one it carries whole rather than of a shorter prefix.
    fn minted_handle_message_id(&self, receipt_handle: &str) -> Option<String> {
        if let Some(message_id) = self.handles.get(receipt_handle) {
            return Some(message_id.clone());
        }
        self.handles
            .iter()
            .filter(|(handle, _)| names_the_handle(handle, receipt_handle))
            .max_by_key(|(handle, _)| handle.len())
            .map(|(_, message_id)| message_id.clone())
    }

    /// The message `receipt_handle` names, to be changed in place, or why it names none.
    pub fn message_for_handle_mut(
        &mut self,
        receipt_handle: &str,
    ) -> Result<&mut StoredMessage, ReceiptHandleRefusal> {
        let message_id = self.message_id_for_handle(receipt_handle)?;
        self.messages
            .iter_mut()
            .find(|message| message.message_id == message_id)
            // A handle is dropped with its message, so a handle this queue holds always
            // names a message it holds; this arm is the same answer either way.
            .ok_or(ReceiptHandleRefusal::NoSuchMessage)
    }

    /// Discard everything this queue holds, and remember that it was purged at `at`.
    ///
    /// `PurgeQueue` "deletes available messages in a queue (including in-flight
    /// messages)", so no message survives whatever its visibility, and every receipt
    /// handle an earlier receive minted names a message that is gone — as does every
    /// batch a `ReceiveRequestAttemptId` remembers, so neither can be replayed against
    /// messages the purge discarded. The deduplication tokens go with them: a token's
    /// only effect is suppressing a resend of a message this queue holds, and "you
    /// can't retrieve any messages deleted from a queue", so a resend after a purge is a
    /// message the queue never accepted and is delivered rather than suppressed.
    ///
    /// The queue's configuration — its attributes, its tags and the sequence counter
    /// whose numbers "continue to increase" — is untouched: a purge empties a queue, it
    /// does not re-create it.
    ///
    /// What the purge DOES remember is which handles it retired
    /// ([`purged_handles`](Self::purged_handles)): the purge ended those deliveries, so a
    /// consumer releasing one of them afterwards is asking for a message the purge already
    /// took away.
    pub fn purge(&mut self, at: SystemTime) {
        let retired: Vec<String> = self
            .handles
            .keys()
            .cloned()
            .chain(self.superseded_handles.iter().map(|(handle, _)| handle.clone()))
            .collect();
        self.messages.clear();
        self.handles.clear();
        self.deleted_handles.clear();
        self.superseded_handles.clear();
        self.receive_attempts.clear();
        self.deduplication.clear();
        for handle in retired {
            self.remember_purged_handle(handle);
        }
        self.purged_at = Some(at);
    }

    /// Remember `receipt_handle` as one a purge retired, bounded by
    /// [`MAX_DELETED_HANDLES_PER_QUEUE`]: past the bound the handles retired earliest are
    /// forgotten first, exactly as the deleted ones are.
    fn remember_purged_handle(&mut self, receipt_handle: String) {
        if self.purged_handle(&receipt_handle) {
            return;
        }
        self.purged_handles.push_back(receipt_handle);
        while self.purged_handles.len() > MAX_DELETED_HANDLES_PER_QUEUE {
            self.purged_handles.pop_front();
        }
    }

    /// Whether `receipt_handle` is one this queue minted whose message a PURGE discarded:
    /// the delivery it names was ended by the purge, so there is nothing left on this queue
    /// for a release of it to do.
    pub fn purged_handle(&self, receipt_handle: &str) -> bool {
        self.purged_handles
            .iter()
            .any(|handle| names_the_handle(handle, receipt_handle))
    }

    /// Whether a `PurgeQueue` on this queue is refused at `now` because the purge it
    /// accepted inside [`PURGE_QUEUE_INTERVAL`] is still deleting.
    pub fn purge_in_progress(&self, now: SystemTime) -> bool {
        self.purged_at
            .is_some_and(|at| !lapsed(at, PURGE_QUEUE_INTERVAL, now))
    }

    /// Drop a message and every receipt handle that referred to it — the live one and
    /// every one a later receive superseded — remembering those handles as handles this
    /// queue has already deleted under, which is what makes a repeat of the same delete
    /// idempotent whichever of them it carries.
    pub fn remove_message(&mut self, message_id: &str) {
        self.messages
            .retain(|message| message.message_id != message_id);
        let mut retired: Vec<String> = self
            .handles
            .iter()
            .filter(|(_, id)| id.as_str() == message_id)
            .map(|(handle, _)| handle.clone())
            .collect();
        retired.extend(
            self.superseded_handles
                .iter()
                .filter(|(_, id)| id.as_str() == message_id)
                .map(|(handle, _)| handle.clone()),
        );
        self.handles.retain(|_, id| id != message_id);
        self.forget_superseded_handles(&[message_id.to_string()]);
        for handle in retired {
            self.remember_deleted_handle(handle);
        }
    }

    /// Remember `receipt_handle` as one whose message is gone, bounded by
    /// [`MAX_DELETED_HANDLES_PER_QUEUE`]: past the bound the handles retired earliest are
    /// forgotten first.
    fn remember_deleted_handle(&mut self, receipt_handle: String) {
        if self.deleted_handle(&receipt_handle) {
            return;
        }
        self.deleted_handles.push_back(receipt_handle);
        while self.deleted_handles.len() > MAX_DELETED_HANDLES_PER_QUEUE {
            self.deleted_handles.pop_front();
        }
    }

    /// Whether `receipt_handle` is one this queue minted and a delete has already
    /// consumed: it names a message this queue no longer holds, so there is nothing left
    /// for a further delete to do.
    pub fn deleted_handle(&self, receipt_handle: &str) -> bool {
        self.deleted_handles
            .iter()
            .any(|handle| names_the_handle(handle, receipt_handle))
    }

    /// Give the message a receipt handle names a new visibility timeout, counted from `now`:
    /// "if you send a ChangeMessageVisibility call with VisibilityTimeout set to 10 seconds,
    /// the 10 seconds begin to count from the time that you make the
    /// ChangeMessageVisibility call."
    ///
    /// `Err` is why the change was refused, which each handler renders as its own modelled
    /// error (or, in a batch, as that entry's own result). The handle decides the first two:
    /// a value that is not a receipt handle at all is a different fault from one that is,
    /// but names no message this queue still holds — see
    /// [`message_for_handle_mut`](Self::message_for_handle_mut). That is the whole of the
    /// resolution: a handle names its message for as long as the queue HOLDS that message,
    /// not only while the message is hidden, so a consumer whose visibility window has
    /// already lapsed re-hides the message it is still working on rather than being
    /// refused. Past the handle, the span is bounded by what ONE receive may hide a message
    /// for, since "if you attempt to set the VisibilityTimeout to a value greater than the
    /// maximum time left, Amazon SQS returns an error. Amazon SQS doesn't automatically
    /// recalculate and increase the timeout to the maximum remaining time."
    ///
    /// A handle a PURGE retired ([`purged_handle`](Self::purged_handle)) is the one handle
    /// naming no message that is ACCEPTED: the release asks for a message to go back on a
    /// queue the purge already emptied, so the change has nothing left to do and nothing to
    /// tell the caller to repair — "you can't retrieve any messages deleted from a queue", and
    /// the consumer releasing its in-flight work after a purge is doing exactly what it should.
    pub fn change_visibility(
        &mut self,
        receipt_handle: &str,
        timeout: i64,
        now: SystemTime,
    ) -> Result<(), VisibilityRefusal> {
        if self.purged_handle(receipt_handle) {
            return Ok(());
        }
        let message = self
            .message_for_handle_mut(receipt_handle)
            .map_err(|refusal| match refusal {
                ReceiptHandleRefusal::Malformed => VisibilityRefusal::MalformedHandle,
                ReceiptHandleRefusal::NoSuchMessage => VisibilityRefusal::NoSuchMessage,
                ReceiptHandleRefusal::Expired => VisibilityRefusal::ExpiredHandle,
            })?;
        // The ceiling of the span one receive may hide a message for is the ceiling of the
        // range the timeout itself takes, and it is counted from the receipt handle's own
        // receive — the LAST one, since that is the receive whose handle this call carries
        // and an earlier handle names no message any more, so counting from the first
        // receive would charge this consumer for a delivery it does not hold. Counted in
        // whole seconds, the unit the timeout is in.
        let (_, limit) = integer_bounds(VISIBILITY_TIMEOUT);
        let held = message.last_received_at.map_or(0, |received_at| {
            now.duration_since(received_at)
                .map_or(0, |since| i64::try_from(since.as_secs()).unwrap_or(i64::MAX))
        });
        if held.saturating_add(timeout) > limit {
            return Err(VisibilityRefusal::BeyondLimit);
        }
        // A timeout of zero makes the message visible at once, which is how a consumer hands
        // one back; anything else holds it for that long from now.
        message.invisible_until = Some(after(now, timeout));
        Ok(())
    }

    /// Total bytes this queue holds, counting everything each message retains.
    pub fn retained_message_bytes(&self) -> usize {
        self.messages
            .iter()
            .map(StoredMessage::retained_bytes)
            .sum()
    }

    /// Why this queue cannot take one more message retaining `message_bytes`, given the
    /// store already holds `store_bytes` — or `None` when it can.
    ///
    /// The bounds are refused rather than enforced by eviction: silently dropping the
    /// oldest message would lose a message a client was told had been accepted.
    pub fn message_rejection(&self, message_bytes: usize, store_bytes: usize) -> Option<String> {
        self.batch_rejection(1, message_bytes, store_bytes)
    }

    /// Why this queue cannot take `count` more messages retaining `message_bytes`
    /// together, given the store already holds `store_bytes` — or `None` when it can.
    ///
    /// The whole batch is judged at once, so a call that adds several messages (a
    /// batch send, or the messages a message movement task hands over) is either
    /// accepted entirely or refused entirely, never half-applied.
    pub fn batch_rejection(
        &self,
        count: usize,
        message_bytes: usize,
        store_bytes: usize,
    ) -> Option<String> {
        if self.messages.len().saturating_add(count) > MAX_MESSAGES_PER_QUEUE {
            return Some(format!(
                "This emulator holds at most {MAX_MESSAGES_PER_QUEUE} messages per queue; \
                 queue {} cannot take {count} more. Delete messages from it first.",
                self.name
            ));
        }
        if self.retained_message_bytes().saturating_add(message_bytes)
            > MAX_RETAINED_MESSAGE_BYTES_PER_QUEUE
        {
            return Some(format!(
                "This emulator holds at most {MAX_RETAINED_MESSAGE_BYTES_PER_QUEUE} message \
                 bytes per queue; queue {} cannot take {message_bytes} more.",
                self.name
            ));
        }
        if store_bytes.saturating_add(message_bytes) > MAX_RETAINED_MESSAGE_BYTES {
            return Some(format!(
                "This emulator holds at most {MAX_RETAINED_MESSAGE_BYTES} message bytes in \
                 total; it cannot take {message_bytes} more."
            ));
        }
        None
    }

    // -----------------------------------------------------------------------
    // The queue's access policy
    // -----------------------------------------------------------------------

    /// The access policy document this queue carries, as the JSON object a policy is, with the
    /// envelope this service writes around the statements it holds.
    ///
    /// A queue that carries no `Policy` attribute, or one whose value is not a JSON object,
    /// grants nothing: the document a grant is added to is then the one this service
    /// SYNTHESISES for it, whose `Id` is this queue's ARN and the suffix a generated queue
    /// policy carries.
    ///
    /// Otherwise the STATEMENTS are the document's own and the ENVELOPE is this service's: the
    /// policy language version it synthesises a queue policy in ([`POLICY_VERSION`]), and its
    /// own id for the document it synthesises — the queue's default policy, which is the
    /// document whose id that already is — and no id at all for a document it did not
    /// synthesise ([`UNSTATED_POLICY_ID`]). What a caller uploaded states for either member is
    /// the uploaded document's, and a read of the attribute reports it; it is not what the
    /// service re-states for a document IT assembles.
    fn policy_document(&self) -> ::serde_json::Map<String, ::serde_json::Value> {
        let default_policy_id = format!("{}{DEFAULT_POLICY_ID_SUFFIX}", self.arn);
        let stored = self
            .attributes
            .get(POLICY)
            .and_then(|policy| ::serde_json::from_str::<::serde_json::Value>(policy).ok());
        let Some(::serde_json::Value::Object(mut members)) = stored else {
            let mut synthesised = ::serde_json::Map::new();
            synthesised.insert(POLICY_VERSION_MEMBER.to_string(), POLICY_VERSION.into());
            synthesised.insert(POLICY_ID_MEMBER.to_string(), default_policy_id.into());
            return synthesised;
        };
        let synthesised = members
            .get(POLICY_ID_MEMBER)
            .and_then(::serde_json::Value::as_str)
            == Some(default_policy_id.as_str());
        members.insert(POLICY_VERSION_MEMBER.to_string(), POLICY_VERSION.into());
        members.insert(
            POLICY_ID_MEMBER.to_string(),
            match synthesised {
                true => default_policy_id.into(),
                false => UNSTATED_POLICY_ID.into(),
            },
        );
        members
    }

    /// The statements this queue's policy carries, in policy order.
    ///
    /// `Statement` is "an array of individual statements", and the policy language also
    /// takes a lone statement object, so both forms answer the same list here and
    /// neither is lost by a grant that appends to it.
    fn policy_statements(&self) -> Vec<::serde_json::Value> {
        match self.policy_document().get(POLICY_STATEMENT_MEMBER) {
            Some(::serde_json::Value::Array(statements)) => statements.clone(),
            Some(statement @ ::serde_json::Value::Object(_)) => vec![statement.clone()],
            _ => Vec::new(),
        }
    }

    /// The label of every permission this queue's policy grants, in policy order: a
    /// permission's label is the `Sid` of the statement that carries it, which is what
    /// makes a label the handle `RemovePermission` revokes one by.
    pub fn permission_labels(&self) -> Vec<String> {
        self.policy_statements()
            .iter()
            .filter_map(|statement| {
                statement
                    .get(POLICY_SID_MEMBER)
                    .and_then(::serde_json::Value::as_str)
                    .map(ToString::to_string)
            })
            .collect()
    }

    /// The policy document this queue would carry once `label` granted `actions` on it
    /// to each account in `account_numbers`, or why that grant cannot be served.
    ///
    /// The statement is added to whatever the queue's policy already carries, so a
    /// policy a caller uploaded keeps every statement it had and a second grant does not
    /// displace the first. `label` becomes that statement's `Sid` exactly as the request
    /// wrote it — the member publishes a documented form and carries no constraint, so a
    /// label outside that form is stored rather than refused
    /// ([`MAX_PERMISSION_LABEL_LENGTH`]) and `RemovePermission` matches it byte for byte.
    pub fn granted_policy(
        &self,
        label: &str,
        account_numbers: &[String],
        actions: &[String],
    ) -> Result<String, PermissionRefusal> {
        if let Some(reason) = principals_refusal(account_numbers) {
            return Err(reason);
        }
        if let Some(reason) = actions_refusal(actions) {
            return Err(reason);
        }
        let labels = self.permission_labels();
        if labels.iter().any(|existing| existing == label) {
            return Err(PermissionRefusal::Parameter(permission_label_message(
                label,
                LABEL_ALREADY_EXISTS,
            )));
        }
        let mut statements = self.policy_statements();
        if statements.len() >= MAX_POLICY_STATEMENTS {
            // The count the refusal reports is the one the REQUEST asked for — the
            // statements the policy already holds plus the one this grant would add —
            // measured against the published ceiling.
            return Err(PermissionRefusal::Limit(policy_statement_limit_message(
                statements.len().saturating_add(1),
            )));
        }
        statements.push(permission_statement(
            label,
            account_numbers,
            actions,
            &self.arn,
        ));
        let document = self.policy_with_statements(statements);
        // The policy is stored for the queue's lifetime, so the document a grant leaves
        // behind is held to the ceiling AWS publishes for it — "The policy size is
        // limited to 8,192 bytes" (the `Policy` attribute's own documentation) — which
        // is the same bound an uploaded policy is held to.
        if document.len() > MAX_ATTRIBUTE_VALUE_BYTES {
            return Err(PermissionRefusal::Limit(format!(
                "The policy size is limited to {MAX_ATTRIBUTE_VALUE_BYTES} bytes, and the policy \
                 of queue {} would be {} bytes.",
                self.name,
                document.len()
            )));
        }
        Ok(document)
    }

    /// This queue's policy document carrying `statements`, as the string the `Policy`
    /// attribute holds — or no document at all when nothing is left to grant, which is
    /// what makes a queue whose last permission was revoked carry no policy again.
    ///
    /// Written out the way every policy this service stores is
    /// ([`policy_document::rendered_policy_document`]), so a document a grant changed reads
    /// back in the same rendering as one a caller uploaded.
    fn policy_with_statements(&self, statements: Vec<::serde_json::Value>) -> String {
        let mut document = self.policy_document();
        document.insert(
            POLICY_STATEMENT_MEMBER.to_string(),
            ::serde_json::Value::Array(statements),
        );
        policy_document::rendered_policy_document(&::serde_json::Value::Object(document))
    }

    /// Record `policy` as this queue's access policy as of `now`; `None` leaves the
    /// queue carrying no policy at all.
    fn set_policy(&mut self, policy: Option<String>, now: SystemTime) {
        match policy {
            Some(policy) => {
                self.attributes.insert(POLICY.to_string(), policy);
            }
            None => {
                self.attributes.remove(POLICY);
            }
        }
        self.last_modified_at = now;
    }

    /// Grant the permission `policy` describes, as of `now`.
    pub fn grant_permission(&mut self, policy: String, now: SystemTime) {
        self.set_policy(Some(policy), now);
    }

    /// Revoke the permission labelled `label`, as of `now`, answering whether the policy
    /// carried such a permission at all.
    ///
    /// Only the statement that label identifies goes; every other statement stays, and a
    /// policy left with no statement is dropped rather than stored empty, so a queue
    /// whose last permission was revoked reports no `Policy` exactly as one that was
    /// never granted a permission does.
    pub fn revoke_permission(&mut self, label: &str, now: SystemTime) -> bool {
        let statements = self.policy_statements();
        let remaining: Vec<::serde_json::Value> = statements
            .iter()
            .filter(|statement| {
                statement
                    .get(POLICY_SID_MEMBER)
                    .and_then(::serde_json::Value::as_str)
                    != Some(label)
            })
            .cloned()
            .collect();
        if remaining.len() == statements.len() {
            return false;
        }
        let policy = (!remaining.is_empty()).then(|| self.policy_with_statements(remaining));
        self.set_policy(policy, now);
        true
    }
}

impl ComAmazonawsSqsAmazonsqsState {
    /// Total message bytes the whole store holds, across every queue.
    pub fn retained_message_bytes(&self) -> usize {
        self.queues.values().map(Queue::retained_message_bytes).sum()
    }

    /// Materialise everything the CLOCK already made due across every queue, and carry
    /// every message movement task as far as it has made it due; see
    /// [`Queue::materialise_due`] and [`Self::advance_message_move_tasks`].
    pub fn materialise_due(&mut self, now: SystemTime) {
        for queue in self.queues.values_mut() {
            queue.materialise_due(now);
        }
        self.advance_message_move_tasks(now);
    }

    /// The queue called `name` in `region`, for reading: the one record every call signed
    /// for that region resolves, and nothing another region holds.
    pub fn queue(&self, region: &str, name: &str) -> Option<&Queue> {
        self.queues.get(&queue_key(region, name))
    }

    /// The same queue, for writing.
    pub fn queue_mut(&mut self, region: &str, name: &str) -> Option<&mut Queue> {
        self.queues.get_mut(&queue_key(region, name))
    }

    /// Whether `region` holds a queue called `name`.
    pub fn holds_queue(&self, region: &str, name: &str) -> bool {
        self.queues.contains_key(&queue_key(region, name))
    }

    /// Every region whose namespace holds a queue called `name`, in region order.
    ///
    /// For a CALLER that holds a queue url and has to address its call to ONE region: the
    /// url's `/<accountId>/<QueueName>` path names the queue and its authority names the
    /// region, so a url whose authority names NO region leaves the regions this store holds
    /// that name in as the whole of what it addresses
    /// ([`queue_addressing::holding_region`]).
    pub fn regions_holding_queue(&self, name: &str) -> Vec<&str> {
        self.queues
            .keys()
            .filter(|(_, held)| held == name)
            .map(|(region, _)| region.as_str())
            .collect()
    }

    /// Every queue of ONE region, in name order: the set a listing of that region pages
    /// over, since a queue belongs to the region its create addressed and nothing outside
    /// it is addressable.
    pub fn queues_in<'a>(&'a self, region: &'a str) -> impl Iterator<Item = &'a Queue> {
        self.queues
            .range(queue_key(region, "")..)
            .take_while(move |((held, _), _)| held == region)
            .map(|(_, queue)| queue)
    }

    /// Hold `queue` under the region and name it carries.
    pub fn insert_queue(&mut self, queue: Queue) {
        self.queues
            .insert(queue_key(&queue.region, &queue.name), queue);
    }

    /// The queue a queue ARN names, resolved in the region the ARN itself carries.
    ///
    /// For a reader that holds an ARN and no request region of its own — another service
    /// resolving the queue a configuration of its own names. A request-borne reference is
    /// resolved through [`Self::queue`] / [`Self::queue_by_url`] in the region the request
    /// addressed instead.
    pub fn queue_by_arn(&self, arn: &str) -> Option<&Queue> {
        self.queues.get(&queue_key_from_arn(arn)?)
    }

    /// The same queue, for writing: the one reader that CHANGES a queue it holds only an
    /// ARN for (another service's tagging API) resolves it the same way.
    pub fn queue_by_arn_mut(&mut self, arn: &str) -> Option<&mut Queue> {
        let key = queue_key_from_arn(arn)?;
        self.queues.get_mut(&key)
    }

    /// The queue a `QueueUrl` addresses in `region`, for reading.
    ///
    /// The url names the queue, and the account when it carries an account segment
    /// ([`queue_name_from_url`]); which region's queue it resolves is the region the
    /// REQUEST addressed, exactly as the real service serves a url against the endpoint
    /// the call reached — so a url minted in another region resolves only where that
    /// region holds a queue of the same name too.
    pub fn queue_by_url(&self, region: &str, queue_url: &str) -> Option<&Queue> {
        self.queue(region, queue_name_from_url(queue_url)?)
    }

    /// The queue a `QueueUrl` addresses in `region`, for writing.
    pub fn queue_by_url_mut(&mut self, region: &str, queue_url: &str) -> Option<&mut Queue> {
        let name = queue_name_from_url(queue_url)?.to_string();
        self.queue_mut(region, &name)
    }

    /// Which queue minted `receipt_handle`, as the queue at `queue_url` that cannot
    /// resolve it sees it: a handle names the queue INCARNATION that minted it
    /// ([`receipt_handle_incarnation`]), so the three cases a caller recovers from
    /// differently are told apart by that name rather than by searching the live handle
    /// maps.
    ///
    /// A handle a delete has already consumed, or a later receive superseded, still names
    /// the incarnation that issued it, and a value this service never minted names none.
    pub fn receipt_handle_origin<'a>(
        &self,
        region: &str,
        queue_url: &str,
        receipt_handle: &'a str,
    ) -> ReceiptHandleOrigin<'a> {
        let Some(minted_by) = receipt_handle_incarnation(receipt_handle) else {
            return ReceiptHandleOrigin::Unrecognised(receipt_handle);
        };
        if self
            .queue_by_url(region, queue_url)
            .is_some_and(|queue| queue.incarnation == minted_by)
        {
            // The queue addressed is the one that minted it, so what the refusal is about
            // is the handle's MESSAGE rather than which queue it belongs to.
            return ReceiptHandleOrigin::Unrecognised(receipt_handle);
        }
        if self
            .queues
            .values()
            .any(|queue| queue.incarnation == minted_by)
        {
            ReceiptHandleOrigin::AnotherQueue(receipt_handle)
        } else {
            ReceiptHandleOrigin::PreviousIncarnation
        }
    }

    /// Remove the queue a `QueueUrl` addresses in `region`, with every message and handle
    /// it held, and remember that its NAME was deleted at `at` — which is what makes a
    /// re-create of the same name in that region inside
    /// [`QUEUE_DELETED_RECENTLY_INTERVAL`] refusable.
    pub fn remove_queue_by_url(
        &mut self,
        region: &str,
        queue_url: &str,
        at: SystemTime,
    ) -> Option<Queue> {
        let key = queue_key(region, queue_name_from_url(queue_url)?);
        let removed = self.queues.remove(&key)?;
        // The data key the queue was sealing its messages under goes with the queue: a
        // name created again is another incarnation, which seals under its own.
        self.data_keys.remove(&key);
        self.forget_lapsed_deletions(at);
        self.recently_deleted.insert(key, at);
        // The ledger is bounded; the oldest record goes first, so the names deleted most
        // recently — the ones a re-create is most likely to name — are the ones kept.
        while self.recently_deleted.len() > MAX_RECENTLY_DELETED_NAMES {
            if let Some(oldest) = self
                .recently_deleted
                .iter()
                .min_by_key(|(_, deleted_at)| **deleted_at)
                .map(|(key, _)| key.clone())
            {
                self.recently_deleted.remove(&oldest);
            }
        }
        Some(removed)
    }

    /// Forget every deletion record whose [`QUEUE_DELETED_RECENTLY_INTERVAL`] has
    /// elapsed by `now`: the name became available again at that instant whether or not
    /// anybody called, so materialising it is owed by the clock rather than by this call.
    pub fn forget_lapsed_deletions(&mut self, now: SystemTime) {
        self.recently_deleted
            .retain(|_, deleted_at| !lapsed(*deleted_at, QUEUE_DELETED_RECENTLY_INTERVAL, now));
    }

    /// When the name `name` was deleted in `region`, if a delete removed it there inside
    /// [`QUEUE_DELETED_RECENTLY_INTERVAL`] of `now`.
    ///
    /// The ledger is keyed by region and name and says nothing about whether a queue
    /// carries that name again, so a caller that needs both — `CreateQueue` — resolves the
    /// live queue first and reaches here only for a name no queue of that region answers
    /// to.
    pub fn deleted_recently(
        &self,
        region: &str,
        name: &str,
        now: SystemTime,
    ) -> Option<SystemTime> {
        self.recently_deleted
            .get(&queue_key(region, name))
            .copied()
            .filter(|deleted_at| !lapsed(*deleted_at, QUEUE_DELETED_RECENTLY_INTERVAL, now))
    }

    /// The names of the queues of `region` whose `RedrivePolicy` names the queue called
    /// `dead_letter_queue_name` as their dead-letter target, in queue-name order.
    ///
    /// These are that queue's dead-letter SOURCE queues, and having at least one is
    /// what makes it "configured as a dead-letter queue (DLQ) of other Amazon SQS
    /// queues" — the only kind of source `StartMessageMoveTask` supports. A redrive link
    /// never crosses a region: a target ARN is read in the region the policy's own queue
    /// lives in, so only that region's queues can be sources of it.
    pub fn dead_letter_source_queue_names(
        &self,
        region: &str,
        dead_letter_queue_name: &str,
    ) -> Vec<String> {
        self.queues_in(region)
            .filter(|queue| {
                queue
                    .attributes
                    .get(REDRIVE_POLICY)
                    .and_then(|policy| dead_letter_target_arn(policy))
                    .and_then(|arn| queue_name_from_arn(&arn, region).map(str::to_string))
                    .is_some_and(|target| target == dead_letter_queue_name)
            })
            .map(|queue| queue.name.clone())
            .collect()
    }

    /// Why the queue whose ARN is `source_arn` may not take the `RedrivePolicy` value
    /// `policy` — the dead-letter queue it names does not admit it as a source queue — as
    /// the text of the refusal a caller has to fix the request from, or `None` when it may.
    ///
    /// A dead-letter queue decides which queues may drive their messages to it
    /// ([`Queue::admits_dead_letter_source`]), and that decision is taken at the moment a
    /// source queue associates itself with the target: a `RedrivePolicy` the target's
    /// `RedriveAllowPolicy` does not admit is refused rather than stored, so a queue the
    /// permission denies never ends up wired to it. The target is resolved in `region`,
    /// where a redrive link lives (see [`Queue::dead_letter_target`]); a policy naming a
    /// target this region holds no queue for, or carrying no delivery count to pass,
    /// configures no association for any permission to refuse.
    pub fn redrive_allow_policy_refusal(
        &self,
        region: &str,
        source_arn: &str,
        policy: &str,
    ) -> Option<String> {
        let parsed = parsed_redrive_policy(policy)?;
        let target_arn = redrive_target_arn(&parsed)?;
        let count = redrive_max_receive_count_text(&parsed)?;
        redrive_max_receive_count(&parsed)?;
        let target = self.queue(region, queue_name_from_arn(target_arn, region)?)?;
        if target.admits_dead_letter_source(source_arn) {
            return None;
        }
        Some(invalid_parameter_message(
            &refused_redrive_policy_value(&count, target_arn),
            REDRIVE_POLICY,
            REDRIVE_ALLOW_POLICY_REASON,
        ))
    }

    /// Why the queue `policy` would be written on may not drive its messages to the
    /// dead-letter queue that `RedrivePolicy` value names, as the text of the refusal a
    /// caller has to fix the request from, or `None` when it may.
    ///
    /// Two rules about the PAIR of queues, both of which need the store:
    ///
    /// * The target has to be a queue there IS. A redrive moves a message from the source
    ///   queue to the target queue, so a policy naming a queue nothing holds configures a
    ///   move that could never be made, and is refused rather than stored
    ///   ([`DEAD_LETTER_TARGET_MISSING_REASON`]).
    /// * It has to be a queue of the source's own TYPE: "the dead-letter queue of a FIFO
    ///   queue must also be a FIFO queue. Similarly, the dead-letter queue of a standard
    ///   queue must also be a standard queue" ([`DEAD_LETTER_TARGET_TYPE_REASON`]).
    ///
    /// `source_is_fifo` says which type the queue taking the policy is, which at create
    /// time is what the request asks for and afterwards what the queue is. The target is
    /// resolved in `region`, where a redrive link lives (see
    /// [`Queue::dead_letter_target`]); a target of another namespace is refused by the
    /// document's own rules ([`redrive_policy_refusal`]) before this is reached, and a
    /// policy carrying no target at all is refused there too, so there is nothing here to
    /// judge for one.
    pub fn dead_letter_target_refusal(
        &self,
        region: &str,
        source_is_fifo: bool,
        policy: &str,
    ) -> Option<String> {
        let parsed = parsed_redrive_policy(policy)?;
        let target_arn = redrive_target_arn(&parsed)?;
        let refused =
            |reason: &str| Some(invalid_parameter_message(policy, REDRIVE_POLICY, reason));
        let Some(target) = queue_name_from_arn(target_arn, region)
            .and_then(|name| self.queue(region, name))
        else {
            return refused(DEAD_LETTER_TARGET_MISSING_REASON);
        };
        (target.is_fifo() != source_is_fifo).then(|| {
            invalid_parameter_message(policy, REDRIVE_POLICY, DEAD_LETTER_TARGET_TYPE_REASON)
        })
    }

    /// Move every message of the queue called `source_queue_name` that has had all the
    /// deliveries its `RedrivePolicy` allows onto the dead-letter queue that policy
    /// names, and answer how many moved.
    ///
    /// `maxReceiveCount` is "the number of times a message is delivered to the source
    /// queue before being moved to the dead-letter queue" (the `RedrivePolicy`
    /// attribute's own documentation), so a message the source queue has already handed
    /// over that many times is not handed over again: it is moved to
    /// `deadLetterTargetArn` and is visible there at once, which is what makes the source
    /// queue's depth fall as the dead-letter queue's rises. A message currently IN FLIGHT
    /// with a consumer is left alone — its consumer may still delete it, and its delivery
    /// is the one being counted — as is one whose delay has not elapsed, which has never
    /// been delivered at all.
    ///
    /// The message keeps its id, body, attributes and receive count: it is the same
    /// message in another queue, and the count is of receives "across all queues". The
    /// deliveries the queue it LEFT made are not deliveries of the queue it arrives in,
    /// so the per-queue count its new queue's own `RedrivePolicy` bounds starts afresh.
    /// On a STANDARD dead-letter queue its RETENTION keeps running from the instant it was
    /// enqueued originally, because "the expiration of a message is always based on its
    /// original enqueue timestamp" — being dead-lettered does not buy a message a fresh
    /// retention period there. A FIFO queue enqueues what it is handed, so a message
    /// arriving in one is enqueued AT the move and the retention period runs from there.
    /// Neither re-sends it: being dead-lettered leaves the enqueue instant unchanged, so
    /// the copy reports the `SentTimestamp` it was sent to the source queue under — unlike
    /// a message movement task, which DELIVERS the message to its destination queue and so
    /// re-stamps it ([`Self::advance_message_move_tasks`]). The receipt handles the source queue minted
    /// for it go with the message leaving that queue, exactly as they do when a message
    /// movement task takes it: a handle is only ever valid for the queue that minted it.
    ///
    /// Putting messages into the dead-letter queue is bounded like every other path that
    /// adds messages to a queue (see [`Queue::batch_rejection`]); a message the target
    /// queue cannot take stays where it is rather than being dropped, so no message a
    /// client was told had been accepted is lost. Each message is judged on its own here
    /// rather than as the all-or-nothing batch that helper's other callers pass it,
    /// because these messages are moved one delivery at a time and nothing ties them
    /// together: a message the target cannot take is simply handed over again later.
    ///
    /// Both queues are the ones `region` holds: a redrive link never crosses a region
    /// (see [`Queue::dead_letter_target`]).
    ///
    /// The target queue's `RedriveAllowPolicy` is consulted HERE as well as when the
    /// association was made ([`Self::redrive_allow_policy_refusal`]): the permission that
    /// governs a move is the one the dead-letter queue carries at the instant of the move,
    /// so a target that no longer admits this source takes none of its messages and the
    /// message stays visible on the source queue, to be handed over again.
    ///
    /// Each moved message is stamped with the ARN of the queue it was moved out of
    /// ([`StoredMessage::dead_letter_source_arn`]), which a receive on the dead-letter
    /// queue reports under `DeadLetterQueueSourceArn`.
    ///
    /// A queue whose own `RedrivePolicy` names ITSELF is its own dead-letter queue, and the
    /// move is made there too: the message leaves the queue and arrives in it again, stamped
    /// with that queue's ARN and with the arriving queue's own delivery count starting afresh
    /// — which is the only signal a consumer of such a queue has that the message it is being
    /// handed was dead-lettered, since the queue it was dead-lettered to is the one it was
    /// already in.
    pub fn dead_letter_due(
        &mut self,
        region: &str,
        source_queue_name: &str,
        now: SystemTime,
    ) -> usize {
        let source_key = queue_key(region, source_queue_name);
        let Some((target_name, max_receive_count)) = self
            .queues
            .get(&source_key)
            .and_then(Queue::dead_letter_target)
        else {
            return 0;
        };
        let target_key = queue_key(region, &target_name);
        // A queue this store does not hold is nowhere to move a message to.
        if !self.queues.contains_key(&target_key) {
            return 0;
        }
        let Some(source) = self.queues.get(&source_key) else {
            return 0;
        };
        // Whether the dead-letter queue takes this source queue's messages at all is its
        // own permission to give, re-read on every move.
        let source_arn = source.arn.clone();
        if !self
            .queues
            .get(&target_key)
            .is_some_and(|target| target.admits_dead_letter_source(&source_arn))
        {
            return 0;
        }
        let exceeded: Vec<(String, usize)> = source
            .messages
            .iter()
            .filter(|message| {
                message.visibility(now) == Visibility::Visible
                    && message.queue_receive_count >= max_receive_count
            })
            .map(|message| (message.message_id.clone(), message.retained_bytes()))
            .collect();
        if exceeded.is_empty() {
            return 0;
        }

        // The bytes leave the source queue as they reach the dead-letter one, so the
        // store-wide budget is judged on what the move would leave behind.
        let store_bytes = self.retained_message_bytes();
        let mut moving: BTreeSet<String> = BTreeSet::new();
        if let Some(target) = self.queues.get(&target_key) {
            let mut bytes = 0usize;
            for (message_id, message_bytes) in &exceeded {
                let total = bytes.saturating_add(*message_bytes);
                if target
                    .batch_rejection(
                        moving.len().saturating_add(1),
                        total,
                        store_bytes.saturating_sub(total),
                    )
                    .is_none()
                {
                    bytes = total;
                    moving.insert(message_id.clone());
                }
            }
        }

        let mut moved: Vec<StoredMessage> = Vec::with_capacity(moving.len());
        if let Some(source) = self.queues.get_mut(&source_key) {
            let mut staying: VecDeque<StoredMessage> = VecDeque::new();
            for message in std::mem::take(&mut source.messages) {
                if moving.contains(&message.message_id) {
                    source.handles.retain(|_, id| *id != message.message_id);
                    moved.push(message);
                } else {
                    staying.push_back(message);
                }
            }
            source.messages = staying;
        }
        let count = moved.len();
        if let Some(target) = self.queues.get_mut(&target_key) {
            // A FIFO queue ENQUEUES the message it is handed: the arrival is a send into
            // that queue's message group, so the retention period the dead-letter queue
            // keeps the message for runs from the move. A standard queue takes the
            // message as the one it already was, where "the expiration of a message is
            // always based on its original enqueue timestamp", so being dead-lettered
            // buys it no fresh retention there. Neither re-SENDS it: a dead-letter move
            // leaves the enqueue instant unchanged, so the copy keeps the `SentTimestamp`
            // of the send that put the message on the queue it is leaving.
            let enqueued_at = target.is_fifo().then_some(now);
            let groups: Vec<String> = moved
                .iter()
                .map(|message| message.group().to_string())
                .collect();
            for message in moved {
            // What the copy is deduplicated under, on a FIFO target: a FIFO queue ENQUEUES
            // the message it is handed, and no message of such a queue is held without a
            // deduplication id, so a message that was held under none at all — one a
            // standard queue took in, which deduplicates nothing — is taken in under the
            // identity of the message the copy was made from. The token the message is held
            // under is what the copy keeps whenever there is one, whatever the target's
            // type: it "is available to the consumer of the message", and a dead-letter
            // move does not re-write it.
            let deduplication_id = message.message_deduplication_id.clone().or_else(|| {
                target
                    .is_fifo()
                    .then(|| message.message_id.clone())
            });
                target.messages.push_back(StoredMessage {
                    // "SQS moves the message to the dead-letter queue", where a consumer
                    // of that queue can take it: it is deliverable from the move.
                    available_at: now,
                    invisible_until: None,
                    // It is available from the move, so the hold a delivery by the queue it
                    // has left took is no part of when it became available here.
                    visible_again_at: None,
                    // The deliveries it had from the queue it has left are not deliveries
                    // of this one; its cross-queue `receive_count` is untouched.
                    queue_receive_count: 0,
                    retention_from: enqueued_at.unwrap_or(message.retention_from),
                    // Whatever the dead-letter queue's type, it took the message in at the
                    // move: the age of the oldest message it holds is counted from there.
                    arrived_at: now,
                    message_deduplication_id: deduplication_id,
                    // Where the message came FROM: a dead-letter queue is routinely shared
                    // by several source queues, so the moved message carries the ARN of
                    // the queue the move took it out of and a consumer of the dead-letter
                    // queue can tell the two apart.
                    dead_letter_source_arn: Some(source_arn.clone()),
                    ..message
                });
            }
            // The groups the moved messages are in are groups this queue now holds a message
            // in, which is what gives each of them a reading of its own.
            for group in groups {
                target.note_message_group(&group, now);
            }
        }
        count
    }
}

/// A `SystemTime` as the whole seconds since the Unix epoch, which is how SQS reports
/// `CreatedTimestamp`/`LastModifiedTimestamp`.
fn epoch_seconds(at: SystemTime) -> String {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default()
        .to_string()
}

/// A `SystemTime` as whole milliseconds since the Unix epoch, which is how SQS reports
/// the `SentTimestamp`/`ApproximateFirstReceiveTimestamp` message system attributes
/// ("epoch time in milliseconds").
pub fn epoch_millis(at: SystemTime) -> String {
    epoch_millis_number(at).to_string()
}

/// The same instant as a NUMBER of milliseconds since the Unix epoch, for the members a
/// response carries as a `long` rather than as a string (`StartedTimestamp`).
///
/// An instant before the epoch, and one too far past it to count in an `i64`, are both
/// unreachable for a value this store derives from the clock.
pub fn epoch_millis_number(at: SystemTime) -> i64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .map(|since| since.as_millis())
        .unwrap_or_default()
        .try_into()
        .unwrap_or(i64::MAX)
}

/// The key one queue is held under: the region whose namespace holds it and its
/// `QueueName`.
///
/// Every read and every write of [`ComAmazonawsSqsAmazonsqsState::queues`] and
/// [`ComAmazonawsSqsAmazonsqsState::recently_deleted`] goes through this, so no path can
/// key one of those maps by the name alone and reach another region's queue.
pub fn queue_key(region: &str, name: &str) -> (String, String) {
    (region.to_string(), name.to_string())
}

/// The ARN of the queue named `name` in `region`:
/// `arn:aws:sqs:<region>:<account>:<QueueName>`.
///
/// The account segment comes from the core's single source of truth, never a literal.
pub fn queue_arn(region: &str, name: &str) -> String {
    ::engine::emulator_arn(ARN_SERVICE, region, name)
}

/// The url of the queue named `name` in `region` written against Amazon SQS's own REGIONAL
/// endpoint: `https://<endpoint prefix>.<region>.amazonaws.com/<accountId>/<QueueName>`.
///
/// The form AWS publishes a queue url in, for a caller that resolves AWS's own names and
/// for every reference another service of this emulator RECORDS for a queue (a dead-letter
/// destination, an event source, a resource identifier): it names the service, the region
/// and the queue and depends on no request, so it is the same string however the queue is
/// reached.
///
/// It is NOT what this service REPORTS to a client, because a reported url is a string the
/// client sends straight back and so has to name an endpoint this emulator answers on:
/// [`queue_addressing::reported_queue_url`] is that reading, and this authority is its last
/// resort. Which authority a url carries decides nothing about WHICH queue it addresses
/// either way — that is its `/<accountId>/<QueueName>` path alone
/// ([`queue_name_from_url`]) — so a caller holding either form keeps reaching its queue
/// here.
pub fn queue_url(region: &str, name: &str) -> String {
    queue_url_of_account(region, ::engine::emulator_account_id(), name)
}

/// The same address written for the queue called `name` of the account `account` holds in
/// `region`, whichever account that is: the FORM of a queue address, which carries the
/// owning account in its path.
///
/// Every url this service hands out is its own account's ([`queue_url`], which is this with
/// that account filled in). The form is stated separately because an address is also what
/// another account's queue is NAMED by: a caller holding a queue ARN resolves it to the
/// address `/<accountId>/<QueueName>` of the account the ARN carries, and this endpoint
/// answers for exactly one account's addresses ([`queue_name_from_url`]) — so an address of
/// any other account is one whose queue it does not hold.
pub fn queue_url_of_account(region: &str, account: &str, name: &str) -> String {
    queue_addressing::queue_url_at(
        &::service_common::data_plane_addressing::service_endpoint_host(ARN_SERVICE, region),
        account,
        name,
    )
}

/// The error code Amazon SQS refuses an address it does not serve under, from the model's
/// `awsQueryError` for `InvalidAddress` ("The specified ID is invalid.").
pub const INVALID_ADDRESS_CODE: &str = "InvalidAddress";

/// How Amazon SQS words the refusal of a value that is no queue address this endpoint
/// serves, for the `address` that value named.
///
/// RECORDED: a `GetQueueAttributes` whose `QueueUrl` names an endpoint with no queue path
/// under it, and a `SetQueueAttributes` whose `QueueUrl` is a queue ARN, are each refused
/// with exactly this sentence
/// ([`queue_addressing::QueueAddress::NotAnAddress`], whose address is
/// [`queue_addressing::refused_address`]), and the same wording is what another service
/// reports when the address a reference of its own resolves to is one nothing here answers
/// for.
///
/// The address is the ONE variable part: the fixed text states that this endpoint is not
/// where that address is served, and the address names which one the caller has to fix or
/// re-address.
pub fn invalid_address_for_endpoint_message(address: &str) -> String {
    format!("The address {address} is not valid for this endpoint.")
}

/// The `QueueName` the value supplied for a `QueueUrl` addresses, or `None` for a value
/// that addresses no queue of this account at all.
///
/// The ONE reading of a queue address is [`queue_addressing::queue_address`] — a queue is
/// named by the `(account, QueueName)` pair an address carries, and a bare `QueueName` is
/// an address like any other — and this is that reading narrowed to the queues this
/// endpoint can resolve: this account's, under a name a queue of it could carry.
///
/// So this answers `None` for an address of another account, for a value that is no queue
/// address of this endpoint at all (which the operations that take a `QueueUrl` tell apart
/// when they refuse it, [`queue_addressing::unresolved_queue_address`]), and for a last
/// segment longer than a queue name can be ([`MAX_QUEUE_NAME_LENGTH`]), which no queue of
/// any account carries.
///
/// WHICH region's queue the name resolves in is the caller's to decide
/// ([`ComAmazonawsSqsAmazonsqsState::queue_by_url`]), because a queue belongs to the region
/// its create addressed.
pub fn queue_name_from_url(queue_url: &str) -> Option<&str> {
    match queue_addressing::queue_address(queue_url) {
        queue_addressing::QueueAddress::OfThisAccount(name)
            if name.chars().count() <= MAX_QUEUE_NAME_LENGTH =>
        {
            Some(name)
        }
        _ => None,
    }
}

/// The modelled refusal for a `SourceArn` or `DestinationArn` no queue of this account
/// answers to, naming the member the caller has to fix.
///
/// Only the member NAME reaches the payload, never the value it carried, so a caller
/// probing for a queue it may not address is never handed its own input back.
pub fn resource_not_found(member: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(format!(
            "The resource that you specified for the {member} parameter doesn't exist."
        )),
    }
}

/// What a `SourceArn` or `DestinationArn` value names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueArn<'a> {
    /// An Amazon SQS queue ARN of this account in the region the request addressed,
    /// naming the queue called this.
    OfThisRegion(&'a str),
    /// An Amazon SQS queue ARN of this account naming ANOTHER region's namespace: a queue
    /// called this may exist there, but no call served in this region can reach it.
    OfAnotherRegion {
        /// The region the ARN names.
        region: &'a str,
        /// The queue name it names in that region.
        name: &'a str,
    },
    /// A well-formed ARN, but not one of this account's Amazon SQS queues: no resource
    /// this emulator holds can answer to it.
    Elsewhere,
    /// Not an ARN that names a queue at all.
    Malformed,
}

/// Classify the ARN a request supplied, as the region the request addressed sees it.
///
/// Two questions in this order, because they are two different faults: is the value WRITTEN
/// as a queue ARN at all ([`queue_arn_fields`]), and — if it is — which queue does it name?
/// A value that is not written as one names no resource of any endpoint, so it is a fault in
/// that parameter's VALUE ([`QueueArn::Malformed`], answered with [`arn_format_message`]);
/// one that IS written as one names a resource, so whether that resource is here is decided
/// by RESOLUTION and a miss is a resource that does not exist.
///
/// The account segment is what singles out this account's queues, and the REGION segment is
/// what says which namespace they are in: a queue belongs to the region its create
/// addressed, so an ARN naming another region names a queue no call served here can resolve
/// — which is what keeps a dead-letter link and a message movement task inside one region.
/// An ARN carrying NO region ("arn:<partition>:sqs::<account-id>:<QueueName>") names no
/// region of its own, so it is read in the region the call addressed, like every other
/// request-borne reference.
pub fn parse_queue_arn<'a>(arn: &'a str, region: &str) -> QueueArn<'a> {
    let Some((named_region, account, name)) = queue_arn_fields(arn) else {
        return QueueArn::Malformed;
    };
    if account != ::engine::emulator_account_id() {
        return QueueArn::Elsewhere;
    }
    if arn_names_another_region(named_region, region) {
        return QueueArn::OfAnotherRegion {
            region: named_region,
            name,
        };
    }
    QueueArn::OfThisRegion(name)
}

/// The `(region, account, resource)` fields of `arn` when it is WRITTEN as an Amazon SQS
/// queue ARN, and `None` when it is not.
///
/// A queue ARN is `arn:<partition>:sqs:<region>:<account-id>:<QueueName>`, so being written
/// as one is a statement about that LAYOUT: the `arn` prefix, the six fields it has, and
/// this service's own ARN namespace in the service field ([`ARN_SERVICE`]) — the parameters
/// this is read for take the ARN of an Amazon SQS queue, so a value naming another service's
/// resource is not one. The resource field is everything after the fifth colon, because the
/// layout ends there.
///
/// What those fields SAY is not part of the layout: whose queue a value names, where it
/// lives, and whether a queue could be there at all under the name it carries (one of a form
/// no queue's name has, [`queue_name_refusal`], or no name at all) are things a value
/// written as a queue ARN says — and a value saying something no queue answers to names a
/// resource that does not exist rather than being written wrongly ([`parse_queue_arn`]).
/// That is why the partition, region and account fields are read as they stand and may be
/// empty: a field carrying nothing names nothing of its own, leaving the namespace of
/// whoever reads the ARN.
///
/// The one place those segments are read, so every reader of a queue ARN agrees on what one
/// is.
fn queue_arn_fields(arn: &str) -> Option<(&str, &str, &str)> {
    let mut fields = arn.splitn(ARN_FIELDS, ':');
    let prefix = fields.next()?;
    // The partition is one of the fields the layout has, and says nothing about which queue
    // is named: it is read to be there, not for what it carries.
    fields.next()?;
    let service = fields.next()?;
    let region = fields.next()?;
    let account = fields.next()?;
    let resource = fields.next()?;
    (prefix == ARN_PREFIX && service == ARN_SERVICE).then_some((region, account, resource))
}

/// The first field of every ARN.
const ARN_PREFIX: &str = "arn";

/// How many colon-separated fields an ARN's layout has — `arn`, partition, service, region,
/// account id and resource id — the last of which runs to the end of the value, colons and
/// all.
const ARN_FIELDS: usize = 6;

/// Whether the region field of a queue ARN names a region OTHER than `region`.
///
/// An ARN carrying no region names no region of its own, so it names the region of the call
/// that reads it rather than another one: the one reading of an empty region field, shared
/// by every reader that scopes a queue ARN to a region.
fn arn_names_another_region(named_region: &str, region: &str) -> bool {
    !named_region.is_empty() && named_region != region
}

/// The key the store holds the queue a queue ARN of this account names under — the
/// `(region, QueueName)` pair the ARN itself carries — or `None` for any other value.
///
/// For a reader holding only an ARN and no request of its own (another service resolving a
/// queue a configuration names): an ARN names the region its queue lives in, so it is
/// resolved THERE rather than in some caller's region — and one carrying no region names no
/// region for such a reader to resolve it in, so it resolves to no key at all. A reader
/// serving a REQUEST reads it in that request's own region instead
/// ([`parse_queue_arn`]).
pub fn queue_key_from_arn(arn: &str) -> Option<(String, String)> {
    let (region, account, name) = queue_arn_fields(arn)?;
    (!region.is_empty() && account == ::engine::emulator_account_id())
        .then(|| queue_key(region, name))
}

/// Whether `arn` is WRITTEN as an Amazon SQS queue ARN ([`queue_arn_fields`]) — whoever
/// owns the queue it names and wherever it lives.
///
/// The line between a value that is a fault in the PARAMETER it was supplied for and one
/// that names a resource, for a reader that only has to tell those two apart (a queue ARN
/// carried inside another value, rather than one a request supplied for a parameter of its
/// own).
pub fn is_queue_arn(arn: &str) -> bool {
    queue_arn_fields(arn).is_some()
}

/// The `QueueName` a queue ARN of this account addresses in `region`, or `None` for any
/// other value — another account's, another service's, another region's, or one that is
/// no queue ARN at all.
pub fn queue_name_from_arn<'a>(arn: &'a str, region: &str) -> Option<&'a str> {
    match parse_queue_arn(arn, region) {
        QueueArn::OfThisRegion(name) => Some(name),
        QueueArn::OfAnotherRegion { .. } | QueueArn::Elsewhere | QueueArn::Malformed => None,
    }
}

/// One sentence per wire protocol, because the two surfaces of this one API word this class
/// differently.
///
/// RECORDED: a request naming a queue this account does not hold — by its `QueueUrl` on every
/// operation that takes one, and by its `QueueName` on the one operation that resolves a name
/// — is refused `AWS.SimpleQueueService.NonExistentQueue` with the sentence of the protocol it
/// arrived in, and nothing further. It is the COMPLETE fixed text of the refusal: the error
/// CODE (`AWS.SimpleQueueService.NonExistentQueue` / `QueueDoesNotExist`, from the model's
/// `awsQueryError`) is what identifies the condition, and the message is a constant a client
/// can match on. Neither sentence names the queue, so a caller probing for a queue it may not
/// address is never handed the url or the name it probed back.
///
/// [`QUEUE_DOES_NOT_EXIST_MESSAGE`] is what the `awsJson1_0` surface answers, and
/// [`QUEUE_DOES_NOT_EXIST_IN_THIS_VERSION`] what the WSDL-versioned AWS Query surface — the
/// one a query request names its `Version` of — has gone on answering for the clients that
/// still read it ([`crate::service::query_protocol`]). One sentence per surface for both
/// addressing forms, because the form the caller used is not part of the condition: the
/// queue is absent either way.
pub const QUEUE_DOES_NOT_EXIST_MESSAGE: &str = "The specified queue does not exist.";
pub const QUEUE_DOES_NOT_EXIST_IN_THIS_VERSION: &str =
    "The specified queue does not exist for this wsdl version.";

/// The sentence a `QueueDoesNotExist` refusal carries for a request that arrived as `parts`:
/// the sentence of the wire protocol that request is answered in.
pub fn queue_does_not_exist_message(parts: &::http::request::Parts) -> &'static str {
    if crate::service::query_protocol::parts_address_the_query_api(parts) {
        QUEUE_DOES_NOT_EXIST_IN_THIS_VERSION
    } else {
        QUEUE_DOES_NOT_EXIST_MESSAGE
    }
}

/// The modelled refusal for a queue this account does not hold — a `QueueUrl` no queue
/// answers to, or a `QueueName` it holds nothing under — carrying the sentence the protocol
/// the request arrived in words it with ([`queue_does_not_exist_message`]).
///
/// Takes the request's PARTS and nothing else on purpose: no value of the request may reach
/// this payload, so no caller can word a message of its own that echoes a url, a name or an
/// owner, and the one thing the request decides is which of this service's two surfaces is
/// answering.
pub fn queue_does_not_exist(parts: &::http::request::Parts) -> QueueDoesNotExist {
    QueueDoesNotExist {
        message: Some(queue_does_not_exist_message(parts).to_string()),
    }
}

/// What Amazon SQS answers a `CreateQueue` for a name whose queue was just deleted: one
/// fixed sentence quoting the wait its own documentation states
/// ([`QUEUE_DELETED_RECENTLY_DOCUMENTED_WAIT`]), with nothing of the request in it.
pub fn queue_deleted_recently_message() -> String {
    format!(
        "You must wait {} seconds after deleting a queue before you can create another with the same name.",
        QUEUE_DELETED_RECENTLY_DOCUMENTED_WAIT.as_secs(),
    )
}

/// What Amazon SQS answers a `PurgeQueue` on the queue called `name` with while the one
/// before it is still deleting: the interval is part of the sentence, so the caller is
/// told how long the deletion can take, and the queue the request named is the only
/// value filled in.
pub fn purge_queue_in_progress_message(name: &str) -> String {
    format!(
        "Only one PurgeQueue operation on {name} is allowed every {} seconds.",
        PURGE_QUEUE_INTERVAL.as_secs(),
    )
}

/// What Amazon SQS answers for a value supplied where a receipt handle was expected that is
/// not written as a receipt handle at all: ONE fixed sentence, with nothing of the request
/// in it, so a client can match on it and no caller is handed back a value this service
/// could not read.
pub const RECEIPT_HANDLE_IS_INVALID_MESSAGE: &str = "The input receipt handle is invalid.";

/// How the same refusal is worded for a value that IS written as a receipt handle and names
/// no receipt of this queue: the rejected handle is quoted, because a consumer presenting
/// several handles (a delete loop, a hand-rolled batch) has nothing else to tell it WHICH
/// one was refused.
///
/// RECORDED: a `DeleteMessage` carrying a well-formed handle no receive ever minted is
/// refused with this sentence. The quoted handle is the only variable part, and it is echoed
/// only once the value is known to be written as a handle ([`is_receipt_handle_token`]), so
/// it is inside the bound a handle has.
pub fn unissued_receipt_handle_message(receipt_handle: &str) -> String {
    format!("The input receipt handle {receipt_handle:?} is not a valid receipt handle.")
}

/// How the same refusal is worded for a handle that IS a receipt handle, minted by
/// another queue: the handle is named, because what the caller has to fix is which queue
/// it sent it to rather than the handle itself.
pub fn receipt_handle_of_another_queue_message(receipt_handle: &str) -> String {
    format!("The receipt handle {receipt_handle:?} is not valid for this queue.")
}

/// Where a receipt handle a queue cannot resolve came from, which is what decides how the
/// refusal is worded — and, for a handle of a queue that is gone, WHICH refusal answers
/// it ([`unresolvable_receipt_handle`]).
#[derive(Debug, Clone, Copy)]
pub enum ReceiptHandleOrigin<'a> {
    /// The queue addressed minted it, or no queue of this store did and it is not a
    /// receipt handle at all: either way the refusal is about the handle itself, so it
    /// names the class of fault and no queue. It carries the value so the refusal can quote
    /// the handle it rejected ([`unissued_receipt_handle_message`]).
    Unrecognised(&'a str),
    /// Another queue that EXISTS minted it: it is a receipt handle, just not one of this
    /// queue's.
    AnotherQueue(&'a str),
    /// An incarnation that no longer exists minted it: the queue the handle names was
    /// deleted, whether or not a queue carries its name again.
    PreviousIncarnation,
}

/// The refusal a receipt handle the queue addressed cannot resolve earns, as the two
/// modelled errors every operation taking a `ReceiptHandle` declares.
///
/// A handle names the queue incarnation that minted it, so a handle of an incarnation that
/// is gone addresses a queue that does not exist — which is a different fault from a
/// handle that is merely not this queue's, and recovered from differently: the caller has
/// to receive again from the queue it has now, not retry or re-address.
#[derive(Debug)]
pub enum UnresolvableReceiptHandle {
    /// The queue the handle names is gone.
    QueueIsGone(QueueDoesNotExist),
    /// The handle is not a valid one for the queue addressed.
    HandleIsInvalid(ReceiptHandleIsInvalid),
}

/// Which refusal answers a receipt handle the queue addressed cannot resolve, so every
/// operation that takes one classifies it the same way.
pub fn unresolvable_receipt_handle(
    origin: ReceiptHandleOrigin<'_>,
    parts: &::http::request::Parts,
) -> UnresolvableReceiptHandle {
    match origin {
        ReceiptHandleOrigin::PreviousIncarnation => {
            UnresolvableReceiptHandle::QueueIsGone(queue_does_not_exist(parts))
        }
        ReceiptHandleOrigin::Unrecognised(_) | ReceiptHandleOrigin::AnotherQueue(_) => {
            UnresolvableReceiptHandle::HandleIsInvalid(receipt_handle_is_invalid(origin))
        }
    }
}

/// The `Code` and `Message` a BATCH entry carrying a handle the queue addressed cannot
/// resolve fails with: a batch judges each entry on its own, so the entry carries the code
/// of the error the single-message operation answers for the same handle — the model's
/// `awsQueryError` code for that error shape.
pub fn unresolvable_receipt_handle_batch_failure(
    origin: ReceiptHandleOrigin<'_>,
    parts: &::http::request::Parts,
) -> (&'static str, Option<String>) {
    match unresolvable_receipt_handle(origin, parts) {
        UnresolvableReceiptHandle::QueueIsGone(error) => (QUEUE_DOES_NOT_EXIST_CODE, error.message),
        UnresolvableReceiptHandle::HandleIsInvalid(error) => {
            (RECEIPT_HANDLE_IS_INVALID_CODE, error.message)
        }
    }
}

/// The error code `QueueDoesNotExist` is reported under, from the model's `awsQueryError`
/// for that shape — which is what a batch result entry's `Code` carries.
pub const QUEUE_DOES_NOT_EXIST_CODE: &str = "AWS.SimpleQueueService.NonExistentQueue";

/// The error code `ReceiptHandleIsInvalid` is reported under, from the model's
/// `awsQueryError` for that shape.
pub const RECEIPT_HANDLE_IS_INVALID_CODE: &str = "ReceiptHandleIsInvalid";

/// The modelled refusal for a receipt handle this queue cannot resolve.
///
/// A handle is replaced by the next receive of the same message, so a superseded one is
/// invalid too: "You must provide the most recently received receipt handle when you
/// request to delete the message."
pub fn receipt_handle_is_invalid(origin: ReceiptHandleOrigin<'_>) -> ReceiptHandleIsInvalid {
    ReceiptHandleIsInvalid {
        message: Some(match origin {
            ReceiptHandleOrigin::AnotherQueue(receipt_handle) => {
                receipt_handle_of_another_queue_message(receipt_handle)
            }
            // A value written as a handle is quoted back, so the caller can tell WHICH of
            // the handles it holds was refused; one this service cannot read as a handle at
            // all is answered the class alone and never echoed.
            ReceiptHandleOrigin::Unrecognised(receipt_handle)
                if is_receipt_handle_token(receipt_handle) =>
            {
                unissued_receipt_handle_message(receipt_handle)
            }
            ReceiptHandleOrigin::Unrecognised(_) | ReceiptHandleOrigin::PreviousIncarnation => {
                RECEIPT_HANDLE_IS_INVALID_MESSAGE.to_string()
            }
        }),
    }
}

/// The parameter a receipt handle is supplied for, as every operation that takes one
/// names it.
pub const RECEIPT_HANDLE_PARAMETER: &str = "ReceiptHandle";

/// Why a receipt handle a request carries names no message of the queue it was sent to.
///
/// The two are told apart because a caller recovers from them differently: a string that
/// is not a receipt handle at all is a request no retry can fix, while a handle this
/// queue no longer holds a message under means the message is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiptHandleRefusal {
    /// The value is not formed as a receipt handle, so no receive can have minted it.
    Malformed,
    /// It is formed as one, but names no message this queue still holds: the message was
    /// deleted, purged or expired, or the handle is one this queue never minted.
    NoSuchMessage,
    /// This queue minted it for a message it STILL holds, and the lease it carried has
    /// ended: a later receive of that message took it, or the visibility window it was
    /// minted under lapsed and released the message (FIFO only — see
    /// [`Queue::message_id_for_handle`]).
    Expired,
}

/// Whether `receipt_handle` is formed as a receipt handle at all — a handle is an opaque
/// token a receive handed a consumer, so what can be judged of a value is its FORM.
///
/// A handle this emulator minted is one [`Queue::mint_receipt_handle`] produced, and
/// another queue service's is a longer opaque token of the same alphabet, so both are
/// handles here: a consumer replaying one is told its MESSAGE is gone rather than that
/// what it holds is not a handle. A value shorter than one minted identifier, one holding
/// a character no opaque token does, or one longer than any handle a consumer can have
/// been handed is not one.
pub fn is_receipt_handle(receipt_handle: &str) -> bool {
    let length = receipt_handle.chars().count();
    (MINTED_IDENTIFIER_LENGTH..=MAX_RECEIPT_HANDLE_LENGTH).contains(&length)
        && receipt_handle
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '/' | '='))
}

/// Whether `supplied` — the value a request carried where a receipt handle was expected —
/// names the handle `minted`, which this queue holds a message under.
///
/// RECORDED: Amazon SQS matches a handle by its LEADING content, so a value that begins with
/// a handle names that handle's message and whatever follows it is ignored: a consumer whose
/// handle was round-tripped through a store or a url that appended padding still acts on its
/// message — even where the padding takes the value past the length a handle itself has.
/// Characters placed BEFORE a handle name no handle at all, because the value no longer
/// begins with one.
pub fn names_the_handle(minted: &str, supplied: &str) -> bool {
    supplied.starts_with(minted)
}

/// Whether `receipt_handle` is WRITTEN as a receipt handle: a token of the alphabet a handle
/// is encoded in ([`encoded_opaque_token`], whose codec is base64).
///
/// It is the narrower reading [`is_receipt_handle`] does not make, and it decides one thing:
/// whether a refusal QUOTES the rejected value. A value in that alphabet is a token the
/// caller was plausibly handed, so naming it tells the caller which of the handles it holds
/// was refused; a value holding a character no encoded token does was never such a token, so
/// the refusal states the class alone ([`receipt_handle_is_invalid`]).
///
/// The LENGTH a handle has is deliberately not part of this reading: RECORDED — a value
/// padded past that length and still written in the alphabet is quoted back all the same, so
/// the length decides which values can NAME a handle this queue holds ([`is_receipt_handle`])
/// rather than which sentence a refusal carries. What bounds the quoted text is the ceiling
/// the transport puts on the whole request.
pub fn is_receipt_handle_token(receipt_handle: &str) -> bool {
    !receipt_handle.is_empty()
        && receipt_handle
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='))
}

/// The queue INCARNATION a receipt handle this service minted names, or `None` for a value
/// this service did not mint.
///
/// A minted handle is the opaque encoding of the incarnation that issued it, the token
/// identifying the receive and the queue's ARN ([`Queue::mint_receipt_handle`]) — the first
/// two both [`new_identifier`] values — so the queue a consumer's handle belongs to is read
/// out of the handle itself, and a value of any other form names no queue.
pub fn receipt_handle_incarnation(receipt_handle: &str) -> Option<String> {
    let decoded = decoded_opaque_token(receipt_handle)?;
    let mut fields = decoded.split(RECEIPT_HANDLE_FIELD_SEPARATOR);
    let incarnation = fields.next()?;
    let receive = fields.next()?;
    (is_minted_identifier(incarnation) && is_minted_identifier(receive))
        .then(|| incarnation.to_string())
}

/// Whether `value` is one of the opaque identifiers this service mints — the form
/// [`new_identifier`] produces, and nothing else.
fn is_minted_identifier(value: &str) -> bool {
    value.chars().count() == MINTED_IDENTIFIER_LENGTH && uuid::Uuid::parse_str(value).is_ok()
}

/// `payload` as one opaque token a caller is handed: the single encoded string Amazon SQS
/// hands out where a token identifies something it minted (a receipt handle, a message
/// movement task handle), rather than that payload in the clear.
///
/// The codec is the workspace's own base64 ([`aws_smithy_types::base64`]), whose alphabet
/// is inside the one [`is_receipt_handle`] accepts.
fn encoded_opaque_token(payload: &str) -> String {
    ::aws_smithy_types::base64::encode(payload)
}

/// The payload [`encoded_opaque_token`] put in `token`, or `None` for a value it did not
/// produce.
///
/// A request supplies the token, so the decode is bounded by the length a handle has
/// ([`MAX_RECEIPT_HANDLE_LENGTH`]) before anything is allocated from it.
fn decoded_opaque_token(token: &str) -> Option<String> {
    if token.len() > MAX_RECEIPT_HANDLE_LENGTH {
        return None;
    }
    String::from_utf8(::aws_smithy_types::base64::decode(token).ok()?).ok()
}

/// What separates the fields a minted receipt handle's payload carries. It appears in none
/// of them, so the split is unambiguous.
const RECEIPT_HANDLE_FIELD_SEPARATOR: char = ' ';

/// The length of one opaque identifier this service mints: [`new_identifier`] produces the
/// hyphenated 36-character form, and nothing shorter is a receipt handle.
const MINTED_IDENTIFIER_LENGTH: usize = 36;

/// The longest value this service treats as a receipt handle. A handle is held by a
/// consumer and handed back, so this bounds what one refusal can be made to echo; it is
/// this emulator's bound, as the other `MAX_*` bounds here are.
const MAX_RECEIPT_HANDLE_LENGTH: usize = 1_024;

/// How a refusal states that the handle names no message whose visibility there is to
/// change. The value is echoed only because it is already known to be a handle, and so
/// bounded by the form one has.
pub fn no_message_for_receipt_handle_message(receipt_handle: &str) -> String {
    invalid_parameter_message(
        receipt_handle,
        RECEIPT_HANDLE_PARAMETER,
        NO_MESSAGE_FOR_VISIBILITY_CHANGE_REASON,
    )
}

/// How a refusal states that the handle was valid and its LEASE has ended: the lease a
/// receive handed over moved on with a later receive of the same message, or ended with the
/// visibility window it was handed under, so the caller has to act under the handle the next
/// receive mints rather than retry or re-address.
///
/// A parameter fault — the value supplied for `ReceiptHandle` is no longer one this queue
/// acts on — so it is worded in the one template this service refuses a parameter value
/// with, and the handle is the only value filled in.
pub fn receipt_handle_expired_message(receipt_handle: &str) -> String {
    invalid_parameter_message(
        receipt_handle,
        RECEIPT_HANDLE_PARAMETER,
        RECEIPT_HANDLE_EXPIRED_REASON,
    )
}

/// The reason clause [`receipt_handle_expired_message`] states.
pub const RECEIPT_HANDLE_EXPIRED_REASON: &str = "The receipt handle has expired.";

/// How a refusal states that the `VisibilityTimeout` a call supplied is outside the range
/// the parameter takes: the value the request carried, and the bounds the parameter
/// publishes ("Values range: 0 to 43200"), which are whole seconds.
///
/// One wording for both ends of the range, and for every operation that takes the
/// parameter as a value to apply to a message — the single-message call and one entry of
/// the batch form state the same fault about the same parameter.
pub fn visibility_timeout_out_of_range_message(requested: i64) -> String {
    let (min, max) = integer_bounds(VISIBILITY_TIMEOUT);
    invalid_parameter_message(
        &requested.to_string(),
        VISIBILITY_TIMEOUT,
        &format!("{VISIBILITY_TIMEOUT} must be an integer between {min} and {max}."),
    )
}

/// How a refusal states that the visibility asked for reaches past what the message has
/// left: "if you attempt to set the VisibilityTimeout to a value greater than the maximum
/// time left, Amazon SQS returns an error. Amazon SQS doesn't automatically recalculate
/// and increase the timeout to the maximum remaining time." The limit is the span one
/// receive may hide a message for, counted from that receive.
pub fn visibility_beyond_limit_message(requested: i64, limit: i64) -> String {
    invalid_parameter_message(
        &requested.to_string(),
        VISIBILITY_TIMEOUT,
        &format!("Total VisibilityTimeout for the message is beyond the limit [{limit} seconds]."),
    )
}

/// How many entries one batch request may carry.
///
/// "For Amazon SQS, the maximum number of entries you can include in a single
/// `SendMessageBatch`, `DeleteMessageBatch`, or `ChangeMessageVisibilityBatch` request is
/// 10" (`TooManyEntriesInBatchRequest`'s own documentation). The model puts no `@length`
/// on the entry lists, so every batch operation applies this bound itself.
pub const MAX_BATCH_ENTRIES: usize = 10;

/// How long a batch entry's `Id` may be: "This identifier can have up to 80 characters"
/// (`DeleteMessageBatchRequestEntry$Id`).
pub const MAX_BATCH_ENTRY_ID_LEN: usize = 80;

/// How a refusal of an empty batch states it: the operation's own request-entry shape
/// is what the request should have carried at least one of.
///
/// One wording for every batch operation, so two of them cannot drift on how they state
/// the same defect; `operation` is the operation's name, whose request entry shape is
/// `<operation>RequestEntry`.
pub fn empty_batch_message(operation: &str) -> String {
    format!("There should be at least one {operation}RequestEntry in the request.")
}

/// Whether `id` is a batch entry id the specification admits.
///
/// "The following characters are accepted: alphanumeric characters, hyphens(-), and
/// underscores (_)" and "this identifier can have up to 80 characters"
/// (`DeleteMessageBatchRequestEntry$Id`); an empty id names nothing, so it is not one
/// either. A value outside this is what `InvalidBatchEntryId` refuses.
pub fn is_valid_batch_entry_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= MAX_BATCH_ENTRY_ID_LEN
        && id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-' || character == '_')
}

/// The per-entry error code for a batch entry that carries a required member with no
/// value at all: the member is there, so nothing is missing, but it holds nothing the
/// operation can act on.
pub const EMPTY_VALUE: &str = "EmptyValue";

/// How a batch result entry states that `member` of one entry carried no value: the
/// member is named by its PATH in the request — the operation's request-entry shape, the
/// entry's position in `Entries` counted from one, and the member — because a batch
/// carries several entries and the caller has to know which one to repair.
///
/// One wording for every batch operation, so two of them cannot drift on how they state
/// the same defect; `operation` is the operation's name, whose request entry shape is
/// `<operation>RequestEntry`, and `position` is one-based.
pub fn empty_batch_entry_value_message(operation: &str, position: usize, member: &str) -> String {
    format!("No Value Found for {operation}RequestEntry.{position}.{member}.")
}

/// The largest payload one batch request may carry, in bytes.
///
/// `SendMessageBatch`'s own documentation gives it as a FIXED service limit — "the
/// maximum allowed individual message size and the maximum total payload size (the sum
/// of the individual lengths of all of the batched messages)" — which is the largest
/// value [`MAXIMUM_MESSAGE_SIZE`] admits, so it is read from that attribute's documented
/// range rather than written twice. A queue's own (possibly lowered)
/// `MaximumMessageSize` bounds EACH message, not the sum of a batch's entries.
///
/// It is also the most message content ANY request of this service may legally carry,
/// batch or not, which is what the transport ceiling is built from
/// (`crate::service::max_request_body_bytes`): that ceiling sits above this figure, because
/// a request carrying MORE than it is one the operation measures and refuses with
/// `BatchRequestTooLong` rather than one the transport drops.
pub fn maximum_batch_payload_bytes() -> i64 {
    integer_bounds(MAXIMUM_MESSAGE_SIZE).1
}

/// Why a `QueueName` was refused, as the text of the refusal a caller has to fix the
/// request from, or `None` when the name is one this service accepts.
///
/// The rule is the member's own: "A queue name can have up to 80 characters. Valid
/// values: alphanumeric characters, hyphens (-), and underscores (_). A FIFO queue
/// name must end with the .fifo suffix." `fifo` says whether the request asks for a
/// FIFO queue, which is what makes the suffix part of the rule — and makes the refusal
/// state the whole rule a FIFO name has to satisfy, suffix included.
pub fn queue_name_refusal(name: &str, fifo: bool) -> Option<String> {
    // A name holding no character at all names NOTHING to create, so the refusal states that
    // rather than the form a name has to be written in: there is no name to repair against the
    // rule. RECORDED: a create whose `QueueName` carries no character is refused with this
    // sentence, where a name that is written but breaks the rule draws the rule itself.
    if name.is_empty() {
        return Some(EMPTY_QUEUE_NAME.to_string());
    }
    // The suffix is part of a FIFO queue's name and of nothing else: a standard queue's
    // name may hold only the characters the member lists, so a `.fifo` name is accepted
    // for a FIFO queue and refused for a standard one.
    let body = if fifo {
        name.strip_suffix(FIFO_QUEUE_NAME_SUFFIX).unwrap_or(name)
    } else {
        name
    };
    let well_formed = (1..=MAX_QUEUE_NAME_LENGTH).contains(&name.chars().count())
        && !body.is_empty()
        && body
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    let suffixed = !fifo || name.ends_with(FIFO_QUEUE_NAME_SUFFIX);
    if well_formed && suffixed {
        return None;
    }
    // The refusal states the rule, not which half of it this name broke: a caller fixes
    // the name against the whole rule either way.
    Some(if fifo {
        format!(
            "The name of a FIFO queue can only include alphanumeric characters, hyphens, or \
             underscores, must end with {FIFO_QUEUE_NAME_SUFFIX} suffix and be 1 to \
             {MAX_QUEUE_NAME_LENGTH} in length."
        )
    } else {
        format!(
            "Can only include alphanumeric characters, hyphens, or underscores. 1 to \
             {MAX_QUEUE_NAME_LENGTH} in length"
        )
    })
}

/// How a refusal states that a create carried a `QueueName` holding no character: such a
/// request named no queue to make, so the refusal says the name is empty rather than restating
/// the form a name has to be written in ([`queue_name_refusal`]). Fixed text — nothing of the
/// request is in it, because the request carried nothing to quote back.
pub const EMPTY_QUEUE_NAME: &str = "Queue name cannot be empty";

/// How this service refuses a call that would create, change or remove a tag in the
/// reserved [`RESERVED_TAG_KEY_PREFIX`] namespace, SPELLED AS THE RESERVATION SPELLS IT:
/// those tags belong to the provider, so the refusal is about who the caller is rather
/// than about the key's form, and it names neither the key nor the operation.
///
/// A key that falls in the namespace only once case is ignored is refused for its FORM
/// instead ([`malformed_system_tag_key_message`]).
pub const SYSTEM_TAG_REFUSAL: &str = "Caller is an end user and not allowed to mutate system tags";

/// Why a tag KEY a caller named is not one this service takes, as the text of the refusal
/// a caller has to fix the request from, or `None` when the key is acceptable.
///
/// The rule holds wherever a request NAMES a tag key — the `tags` of a create, the `Tags`
/// of a `TagQueue`, the `TagKeys` of an `UntagQueue` — so all of them refuse the same key
/// the same way: a key of 1 to [`MAX_TAG_KEY_LENGTH`] characters, and no key in the
/// reserved [`RESERVED_TAG_KEY_PREFIX`] namespace, which only the provider writes — in the
/// lower-case form the reservation names, a namespace closed to every caller
/// ([`SYSTEM_TAG_REFUSAL`]), and in any other case a key whose FORM is wrong
/// ([`malformed_system_tag_key_message`]).
///
/// A refusal of the key's LENGTH states the rule and carries nothing of the request: the
/// bounds are the published ones rather than a measurement of what was supplied.
pub fn tag_key_refusal(key: &str) -> Option<String> {
    let length = key.chars().count();
    if length == 0 || length > MAX_TAG_KEY_LENGTH {
        return Some(format!(
            "Tag keys must be between 1 and {MAX_TAG_KEY_LENGTH} characters in length."
        ));
    }
    if is_reserved_tag_key(key) {
        // A key written in the reserved form names a provider tag, which a caller may not
        // mutate whoever it is; one that reaches the namespace only when case is ignored is
        // not written in that form at all, so what the caller has to fix is the KEY, and the
        // refusal states the form a system tag key has and names the key that misses it.
        return Some(match key.starts_with(RESERVED_TAG_KEY_PREFIX) {
            true => SYSTEM_TAG_REFUSAL.to_string(),
            false => malformed_system_tag_key_message(key),
        });
    }
    None
}

/// Why a tag VALUE a caller supplied is not one this service takes, or `None` when the
/// value is acceptable: a value carries up to [`MAX_TAG_VALUE_LENGTH`] characters and may
/// be empty, so the rule the refusal states spans zero to that bound. Like a
/// [`tag_key_refusal`] of a key's length, it carries nothing of the request.
pub fn tag_value_refusal(value: &str) -> Option<String> {
    (value.chars().count() > MAX_TAG_VALUE_LENGTH).then(|| {
        format!("Tag values must be between 0 and {MAX_TAG_VALUE_LENGTH} characters in length.")
    })
}

/// Why a `tags` map a caller supplied was refused, as the text of the refusal a caller
/// has to fix the request from, or `None` when the map is acceptable.
///
/// `existing` is the tag map the queue carries today, so the count is checked against
/// what the call would LEAVE the queue with: a key the request repeats overwrites the
/// existing tag rather than adding one. `queue` names the queue the call addresses, the
/// way a refusal of its tag count states it. Keys are visited in order, so a map with
/// two bad tags is always refused for the same one.
///
/// The rules are the tag restrictions the `tags` member's own documentation points at:
/// at most [`MAX_TAGS_PER_QUEUE`] tags per queue, a key of 1 to
/// [`MAX_TAG_KEY_LENGTH`] characters, a value of up to [`MAX_TAG_VALUE_LENGTH`], and no
/// key in the reserved [`RESERVED_TAG_KEY_PREFIX`] namespace.
pub fn tag_refusal(
    queue: &str,
    existing: &BTreeMap<String, String>,
    supplied: &HashMap<String, String>,
) -> Option<String> {
    let mut keys: Vec<&String> = supplied.keys().collect();
    keys.sort();
    for key in &keys {
        if let Some(why) = tag_key_refusal(key) {
            return Some(why);
        }
        if let Some(why) = tag_value_refusal(&supplied[*key]) {
            return Some(why);
        }
    }
    let merged: BTreeSet<&String> = existing.keys().chain(supplied.keys()).collect();
    if merged.len() > MAX_TAGS_PER_QUEUE {
        return Some(format!("Too many tags added for queue {queue}."));
    }
    None
}

/// Why `CreateQueue` must refuse a request that names an EXISTING queue, as the text of
/// the `QueueNameExists` refusal, or `None` when the request asks for nothing different
/// about that queue and is therefore idempotent.
///
/// "If you specify the name of an existing queue and provide the exact same names and
/// values for all its attributes, the CreateQueue action will return the URL of the
/// existing queue instead of creating a new one. If you attempt to create a queue with a
/// name that already exists but with different attribute names or values, the CreateQueue
/// action will return an error" — and `QueueNameExists` itself: "Amazon SQS returns this
/// error only if the request INCLUDES attributes whose values differ from those of the
/// existing queue."
///
/// `requested` is the attribute map the request would leave the queue carrying: the
/// attributes the queue carries NOW with what the request supplied overlaid, compared
/// attribute by attribute in name order so a request differing in two is always refused
/// for the same one. So the comparison is against the queue's CURRENT configuration, and an
/// attribute the request did not name takes no part in it — a re-create naming the value a
/// `SetQueueAttributes` left in force is idempotent, and one naming no attribute at all
/// always is. EVERY settable attribute the request names is part of the comparison,
/// including the queue's access policy — see [`attribute_value_unchanged`] for how each one
/// is compared. `tags` is the tag map the request supplied, and `None` when it supplied no
/// `tags` member at all: tags carry no default, so a request that supplies none includes
/// nothing about them, while one that supplies them has to name the set the queue already
/// holds.
///
/// The two refusals are worded apart because a tag is not an attribute: an attribute
/// conflict is repaired with `SetQueueAttributes` and a tag conflict with `TagQueue`, so a
/// caller can tell them apart from the sentence alone.
pub fn recreate_refusal(
    existing: &Queue,
    requested: &BTreeMap<String, String>,
    tags: Option<&BTreeMap<String, String>>,
) -> Option<String> {
    let compared: BTreeSet<&String> = existing
        .attributes
        .keys()
        .chain(requested.keys())
        .collect();
    for name in compared {
        if !attribute_value_unchanged(
            name,
            existing.attributes.get(name).map(String::as_str),
            requested.get(name).map(String::as_str),
        ) {
            return Some(format!(
                "A queue already exists with the same name and a different value for attribute {name}"
            ));
        }
    }
    if tags.is_some_and(|supplied| *supplied != existing.tags) {
        return Some(RECREATE_TAGS_CONFLICT_MESSAGE.to_string());
    }
    None
}

/// How `CreateQueue` states that a re-create of an existing name supplied a different TAG
/// SET. Fixed text that names no attribute, because tags are not one, and carries nothing
/// of the request or of the queue.
pub const RECREATE_TAGS_CONFLICT_MESSAGE: &str =
    "A queue already exists with the same name and a different value for tags ";

/// Whether the value a re-create supplies for attribute `name` is the one the queue
/// already carries, each side `None` where that side carries the attribute at all.
///
/// Every attribute is compared on its VALUE, which for all but one of them is the string
/// it is stored as. The access policy is a JSON document, so it is compared on what it
/// GRANTS: two documents saying the same thing about the same principals, actions and
/// resources are the same policy however they are spelled, and a statement's `Sid` is not
/// part of it, since an id names a statement without changing who may do what. A `Policy`
/// value that is not a JSON document at all cannot be read that way and is compared
/// verbatim.
fn attribute_value_unchanged(name: &str, existing: Option<&str>, requested: Option<&str>) -> bool {
    match (name, existing, requested) {
        (POLICY, Some(existing), Some(requested)) => {
            match (comparable_policy(existing), comparable_policy(requested)) {
                (Some(existing), Some(requested)) => existing == requested,
                _ => existing == requested,
            }
        }
        _ => existing == requested,
    }
}

/// A policy document as the content a comparison is about: its members with `Statement`
/// normalised to a list — "an array of individual statements", and the policy language
/// takes a lone statement object too — and each statement's `Sid` dropped. `None` for a
/// value that is not a JSON object, which is not a policy document and carries no
/// statements to compare.
fn comparable_policy(policy: &str) -> Option<::serde_json::Value> {
    let mut document = match ::serde_json::from_str(policy) {
        Ok(::serde_json::Value::Object(members)) => members,
        _ => return None,
    };
    let statements = match document.get(POLICY_STATEMENT_MEMBER) {
        Some(::serde_json::Value::Array(statements)) => statements.clone(),
        Some(statement @ ::serde_json::Value::Object(_)) => vec![statement.clone()],
        _ => Vec::new(),
    };
    let statements: Vec<::serde_json::Value> = statements
        .into_iter()
        .map(|mut statement| {
            if let ::serde_json::Value::Object(members) = &mut statement {
                members.remove(POLICY_SID_MEMBER);
            }
            statement
        })
        .collect();
    document.insert(
        POLICY_STATEMENT_MEMBER.to_string(),
        ::serde_json::Value::Array(statements),
    );
    Some(::serde_json::Value::Object(document))
}

/// The region a request is scoped to: the one its SigV4 credential scope names, or
/// [`DEFAULT_REGION`] when the request carries no scope (an unsigned call).
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .filter(|region| !region.is_empty())
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// The modelled refusal every handler answers with when [`service_state`] finds no
/// store (this service mounted on an engine that holds none).
///
/// `UnsupportedOperation` ("Error code 400. Unsupported operation.") is the only
/// refusal every one of these operations models that says "this emulator will not
/// serve the call" rather than "your request was malformed"; the payload is shared and
/// each operation wraps it in its OWN generated error variant.
pub fn store_unavailable() -> UnsupportedOperation {
    UnsupportedOperation {
        message: Some("the Amazon SQS queue store is unavailable".to_string()),
    }
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsSqsAmazonsqsState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsSqsAmazonsqsState>)
}

// ---------------------------------------------------------------------------
// Message content: digests, sizes and identifiers
// ---------------------------------------------------------------------------

/// A non-negative second count as a [`Duration`]; a negative count is zero.
pub fn seconds(value: i64) -> Duration {
    Duration::from_secs(u64::try_from(value).unwrap_or(0))
}

/// `at` plus `value` seconds. Total: `SystemTime`'s `Add` PANICS on overflow and every
/// instant computed here derives from a request value, so overflow yields `at` (the
/// unreachable case — every span this is called with is a validated attribute bounded
/// at 43 200 seconds).
pub fn after(at: SystemTime, value: i64) -> SystemTime {
    at.checked_add(seconds(value)).unwrap_or(at)
}

/// Whether `interval` has run out, measured from `since`, by `now`.
///
/// An instant so far in the future that adding the interval overflows has not lapsed —
/// the same reading the message and deduplication spans take of an unrepresentable
/// deadline.
pub fn lapsed(since: SystemTime, interval: Duration, now: SystemTime) -> bool {
    since
        .checked_add(interval)
        .is_some_and(|lapses| now >= lapses)
}

/// A fresh opaque identifier: a version-4 UUID, so two calls never collide. Used for a
/// `MessageId` and for the receipt handle each receive mints.
pub fn new_identifier() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// MD5 hex digest of `body` — the value SQS returns as `MD5OfMessageBody`/`MD5OfBody`.
pub fn md5_hex(body: &[u8]) -> String {
    hex::encode(Md5::digest(body))
}

/// The deduplication token a queue with `ContentBasedDeduplication` derives for a
/// message: "Amazon SQS uses a SHA-256 hash to generate the MessageDeduplicationId
/// using the body of the message (but not the attributes of the message)", so two sends
/// of identical content inside the interval are "treated as duplicates and only one
/// copy of the message is delivered".
pub fn content_deduplication_token(body: &str) -> String {
    hex::encode(Sha256::digest(body.as_bytes()))
}

/// The parts of ONE attribute the validation and the digest below read.
///
/// `MessageAttributeValue` (what a sender puts in `MessageAttributes`) and
/// `MessageSystemAttributeValue` (what it puts in `MessageSystemAttributes`) declare
/// exactly the same members, so both are measured, judged and digested through this one
/// borrowed view: the rules are written once and a send cannot apply them to one map and
/// not the other.
#[derive(Debug, Clone, Copy)]
pub struct AttributeParts<'a> {
    /// The attribute's `DataType`, custom label included.
    pub data_type: &'a str,
    /// Its `StringValue`, when it carries one.
    pub string_value: Option<&'a str>,
    /// Its `BinaryValue`, when it carries one.
    pub binary_value: Option<&'a [u8]>,
    /// Which of the two list members it carries, when it carries one.
    pub list_member: Option<&'static str>,
}

/// Which list member an attribute carries, for the two shapes that declare both.
fn list_member(strings: bool, binaries: bool) -> Option<&'static str> {
    [
        strings.then_some("StringListValues"),
        binaries.then_some("BinaryListValues"),
    ]
    .into_iter()
    .flatten()
    .next()
}

impl<'a> From<&'a MessageAttributeValue> for AttributeParts<'a> {
    fn from(value: &'a MessageAttributeValue) -> Self {
        Self {
            data_type: value.data_type.as_str(),
            string_value: value.string_value.as_deref(),
            binary_value: value.binary_value.as_deref(),
            list_member: list_member(
                value.string_list_values.is_some(),
                value.binary_list_values.is_some(),
            ),
        }
    }
}

impl<'a> From<&'a MessageSystemAttributeValue> for AttributeParts<'a> {
    fn from(value: &'a MessageSystemAttributeValue) -> Self {
        Self {
            data_type: value.data_type.as_str(),
            string_value: value.string_value.as_deref(),
            binary_value: value.binary_value.as_deref(),
            list_member: list_member(
                value.string_list_values.is_some(),
                value.binary_list_values.is_some(),
            ),
        }
    }
}

/// MD5 hex digest of the message-attribute encoding SQS defines, or `None` when there
/// are no attributes (SQS omits `MD5OfMessageAttributes` then).
pub fn md5_of_message_attributes(
    attributes: &BTreeMap<String, MessageAttributeValue>,
) -> Option<String> {
    md5_of_attribute_encoding(attributes)
}

/// The same digest over the message SYSTEM attributes, which is what
/// `MD5OfMessageSystemAttributes` reports: the encoding is defined on an attribute's
/// name, type and value, and a system attribute has all three.
pub fn md5_of_message_system_attributes(
    attributes: &BTreeMap<String, MessageSystemAttributeValue>,
) -> Option<String> {
    md5_of_attribute_encoding(attributes)
}

/// MD5 hex digest of the attribute encoding SQS defines, or `None` for an empty map.
///
/// The encoding is Amazon SQS's own, documented as "Calculating the MD5 message digest
/// for message attributes" in the Amazon SQS Developer Guide, and no crate implements
/// it, so it is written here over the `md-5` crate's digest: attributes are taken in
/// name order, and each contributes
///
/// 1. its name, length-prefixed with a 4-byte big-endian length,
/// 2. its `DataType`, length-prefixed the same way,
/// 3. one transport-type byte — `1` for a `StringValue`, `2` for a `BinaryValue`,
/// 4. the value itself, length-prefixed the same way.
///
/// `StringListValues`/`BinaryListValues` contribute NOTHING: the model documents both as
/// "Not implemented. Reserved for future use.", so SQS defines no transport type for
/// them and a send refuses a message that carries one rather than guessing a byte.
fn md5_of_attribute_encoding<'a, V>(attributes: &'a BTreeMap<String, V>) -> Option<String>
where
    AttributeParts<'a>: From<&'a V>,
{
    if attributes.is_empty() {
        return None;
    }
    let mut encoded = Vec::new();
    for (name, value) in attributes {
        let parts = AttributeParts::from(value);
        append_length_prefixed(&mut encoded, name.as_bytes());
        append_length_prefixed(&mut encoded, parts.data_type.as_bytes());
        if let Some(string_value) = parts.string_value {
            encoded.push(1);
            append_length_prefixed(&mut encoded, string_value.as_bytes());
        } else if let Some(binary_value) = parts.binary_value {
            encoded.push(2);
            append_length_prefixed(&mut encoded, binary_value);
        }
    }
    Some(md5_hex(&encoded))
}

/// Append `bytes` preceded by its length as a 4-byte big-endian integer.
fn append_length_prefixed(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&u32::try_from(bytes.len()).unwrap_or(u32::MAX).to_be_bytes());
    out.extend_from_slice(bytes);
}

/// The bytes a message-attribute map holds: each attribute's name, data type and value.
///
/// Amazon SQS counts message attributes toward a message's size ("All parts of the
/// message attribute, including Name, Type, and Value, are part of the message size
/// restriction"), so they are counted here too, both against the queue's
/// `MaximumMessageSize` and against this emulator's retained-byte budgets.
pub fn message_attribute_bytes(attributes: &BTreeMap<String, MessageAttributeValue>) -> usize {
    attribute_bytes(attributes)
}

/// The bytes a message-SYSTEM-attribute map holds, measured the same way.
///
/// These do NOT count toward a message's size — "the size of a message system attribute
/// doesn't count towards the total size of a message"
/// (`SendMessageRequest$MessageSystemAttributes`) — so this is used only for this
/// emulator's retained-byte budgets, which bound every byte a sender can make the store
/// hold.
pub fn message_system_attribute_bytes(
    attributes: &BTreeMap<String, MessageSystemAttributeValue>,
) -> usize {
    attribute_bytes(attributes)
}

/// The bytes an attribute map holds: each attribute's name, data type and value.
fn attribute_bytes<'a, V>(attributes: &'a BTreeMap<String, V>) -> usize
where
    AttributeParts<'a>: From<&'a V>,
{
    attributes
        .iter()
        .map(|(name, value)| {
            let parts = AttributeParts::from(value);
            name.len()
                .saturating_add(parts.data_type.len())
                .saturating_add(parts.string_value.map_or(0, str::len))
                .saturating_add(parts.binary_value.map_or(0, <[u8]>::len))
        })
        .fold(0usize, usize::saturating_add)
}

/// The longest a message attribute name may be. Amazon SQS Developer Guide, message
/// attribute components: the name "can contain up to 256 characters" — so 256 is taken
/// and 257 refused, even though the refusal Amazon SQS words for it says "shorter than
/// 256 bytes".
pub const MAX_MESSAGE_ATTRIBUTE_NAME_LEN: usize = 256;

/// The prefixes a message attribute name may not start with, in any casing: they are
/// "reserved for use by Amazon Web Services" (Amazon SQS Developer Guide, message
/// attribute components). Held lower-cased, because the rule ignores casing.
const RESERVED_MESSAGE_ATTRIBUTE_PREFIXES: [&str; 2] = ["aws.", "amazon."];

/// The logical data types a message attribute may carry: "Amazon SQS supports the
/// following logical data types: String, Number, and Binary"
/// (`MessageAttributeValue$DataType`), each optionally followed by a custom label ("You
/// can also append custom labels").
pub const MESSAGE_ATTRIBUTE_DATA_TYPES: [&str; 3] = ["String", "Number", "Binary"];

/// How many digits of precision the `Number` data type holds: "a number can have up to
/// 38 digits of precision" (Amazon SQS Developer Guide, message attribute data types).
pub const MAX_NUMBER_PRECISION_DIGITS: usize = 38;

/// Which MAGNITUDES a `Number` value may carry, as the power of ten each bound is: the
/// type "must be within the range -10^128 to 10^126" (the same entry), which bounds a
/// value's magnitude to at least 10^-128 and below 10^126.
///
/// A non-zero value's magnitude lies in `[10^(exponent-1), 10^exponent)` for exactly one
/// exponent ([`DecimalNumber::decimal_exponent`]), so the magnitudes the type carries are
/// the values whose exponent is in this range — and that exponent also bounds how many
/// zeros writing the value out plainly can take. Zero carries no magnitude and is a number
/// of the type whatever sign and digits it was written with.
pub const NUMBER_MAGNITUDE_EXPONENT_RANGE: (i64, i64) = (-127, 126);
