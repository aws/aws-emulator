// SPDX-License-Identifier: CC0-1.0

//! The wording of every parameter-level and attribute-level refusal this service answers,
//! and the checks that raise them.
//!
//! This service's model shapes an error for an ATTRIBUTE fault — `InvalidAttributeName`,
//! `InvalidAttributeValue` — and one for each batch fault, but a fault in a PARAMETER is
//! carried by two codes it documents without shaping: one for a parameter the call
//! requires and did not get, one for a parameter whose value it does not accept. The
//! error channel owns those two codes and their variants
//! ([`crate::scaffolded::Scaffolded::missing_parameter`] and
//! [`crate::scaffolded::Scaffolded::invalid_parameter_value`]); the TEXT they carry is
//! worded HERE, once, in the templates the service builds from the request, so no handler
//! and no batch entry invents a second wording for the same class of refusal.

use super::*;

/// How a refusal states that `parameter` was absent. The one wording for that class:
/// [`crate::scaffolded::MissingParameter`] builds its payload from it, and a batch entry
/// reporting the condition per entry uses it too.
pub fn missing_parameter_message(parameter: &str) -> String {
    format!("The request must contain the parameter {parameter}.")
}

/// The first member of `required` the request supplied NO VALUE for, or `None` when every
/// one of them carries a value.
///
/// A member the operation requires is a value the call cannot be served without, so a
/// request carrying no text for one supplied that parameter no more than a request leaving
/// it out did: the refusal for it is the absent-parameter one
/// ([`missing_parameter_message`]), answered BEFORE anything the member names is looked up
/// — there is nothing to resolve, so an unresolvable-value refusal would state the wrong
/// fault. The members are given in the order the model declares them, so a request missing
/// two of them is always refused for the same one.
pub fn absent_required_parameter<'a>(required: &[(&'a str, &str)]) -> Option<&'a str> {
    required
        .iter()
        .find(|(_, supplied)| supplied.is_empty())
        .map(|(member, _)| *member)
}

/// How a refusal states that `value`, supplied for `parameter`, is not one this service
/// accepts: the offending value, the parameter it was supplied for, and the rule it
/// broke. `reason` is a whole sentence and carries its own terminal period.
pub fn invalid_parameter_message(value: &str, parameter: &str, reason: &str) -> String {
    format!("Value {value} for parameter {parameter} is invalid. Reason: {reason}")
}

/// The same template with the offending value in SQUARE BRACKETS: the form Amazon SQS words
/// a refusal in where the value it names is one it looked up rather than one it parsed, so a
/// value holding spaces or punctuation is still legible as one value.
///
/// RECORDED: a grant whose principal is no account number is refused "Value [<the principal>]
/// for parameter PrincipalId is invalid. Reason: Unable to verify." The value is always
/// interpolated here, so a refusal of one value among several still says which one
/// ([`super::unverifiable_principal_message`]).
///
/// `reason` is a whole sentence and carries its own terminal period.
pub fn bracketed_invalid_parameter_message(value: &str, parameter: &str, reason: &str) -> String {
    format!("Value [{value}] for parameter {parameter} is invalid. Reason: {reason}")
}

/// The same fault as one ENTRY of a batch states it: the rule the entry's value broke,
/// and nothing else.
///
/// A batch answers 200 and reports each entry's outcome in its own result entry, whose
/// `Message` is "a message explaining why the action failed on this entry"
/// (`BatchResultErrorEntry$Message`) — the rule alone, without the clause naming the value
/// and the parameter that [`invalid_parameter_message`] wraps a single call's refusal in,
/// and without the sentence's terminal period. RECORDED: the entry reporting a
/// `MessageGroupId` outside its published form carries the bare rule, where the same fault
/// on a single send carries the wrapped sentence. So an entry never hands the caller's own
/// submitted value back, which is what makes the two forms differ.
///
/// `reason` is the rule as the single-send refusal states it, so the one wording of a rule
/// serves both forms.
pub fn batch_entry_reason(reason: &str) -> String {
    reason.strip_suffix('.').unwrap_or(reason).to_string()
}

/// The value a request supplied for a member the call cannot be served without, or `None`
/// when it supplied none: text holding no character carries such a member no more than a
/// request leaving it out did ([`absent_required_parameter`] states the same rule for a
/// member the call requires outright), so the call takes the branch it takes for an ABSENT
/// member — the absent-parameter refusal. RECORDED: a FIFO send whose `MessageGroupId`
/// holds no character is refused for the parameter it did not carry.
///
/// This is the rule for a member whose empty form names NOTHING the call could act on: one
/// the call requires, or one naming a thing to look up (a receive to retry). It is NOT the
/// rule for a member that is merely optional and publishes a form of its own: there the
/// empty string is a value the request SUPPLIED, judged by that published form
/// ([`message_token_refusal`]), because the branch for an absent member — a token the queue
/// derives, a tag that orders nothing — belongs to a request that OMITTED the member.
pub fn supplied_value(given: Option<String>) -> Option<String> {
    given.filter(|value| !value.is_empty())
}

/// The same template for a refusal that does NOT name the value: the one to use where
/// the value is a string whose length is the very thing being refused, so echoing it
/// would hand an unbounded value back to the caller.
pub fn invalid_parameter_message_without_value(parameter: &str, reason: &str) -> String {
    format!(
        "{} Reason: {reason}",
        invalid_parameter_value_message(parameter)
    )
}

/// The same template with no rule stated after it: the refusal of a value this service
/// cannot read as anything at all, where naming the parameter is the whole diagnosis — an
/// identifier it minted and does not recognise, which neither echoes the value back nor has
/// a published value set the caller could repair it against.
pub fn invalid_parameter_value_message(parameter: &str) -> String {
    format!("Value for parameter {parameter} is invalid.")
}

/// The reason a refusal gives for a value outside the range its parameter publishes, as a
/// RANGE: the two bounds the value has to lie between, which is the one thing the caller has
/// to change the request by.
///
/// Amazon SQS words a range refusal in one of two sentences, and which one a parameter is
/// refused with belongs to that parameter: this is the sentence `VisibilityTimeout` and
/// `MaxNumberOfMessages` carry (recorded behaviour — neither member carries a modelled
/// `@range`, so neither the bounds nor the wording come from the model), and the other is
/// [`bounded_parameter_inequality_reason`]. Each caller names the one its own parameter is
/// refused with, so the wording cannot drift from what that parameter answers.
pub fn bounded_parameter_reason(minimum: i64, maximum: i64) -> String {
    format!("Must be between {minimum} and {maximum}, if provided.")
}

/// The same rule stated as the pair of INEQUALITIES the value has to satisfy, which is the
/// sentence `WaitTimeSeconds` is refused with (recorded behaviour, as above).
pub fn bounded_parameter_inequality_reason(minimum: i64, maximum: i64) -> String {
    format!("Must be >= {minimum} and <= {maximum}, if provided.")
}

/// How a refusal states a rule the request broke as a whole rather than through one
/// named parameter. `reason` is a whole sentence and carries its own terminal period.
pub fn invalid_parameters_message(reason: &str) -> String {
    format!("One or more parameters are invalid. Reason: {reason}")
}

/// The same class of fault as [`invalid_parameters_message`], as a batch RESULT ENTRY
/// states it: the entry's own members could not be validated, so the sentence is about
/// the entry rather than about the request.
pub fn unvalidated_parameters_message(reason: &str) -> String {
    format!("One or more parameters cannot be validated. Reason: {reason}")
}

/// Why a message is larger than the queue will carry, as the reason of either sentence
/// above: the bound is the queue's own `MaximumMessageSize`, which applies to ONE message
/// whether it was sent on its own or as one entry of a batch.
pub fn message_too_long_reason(maximum: i64) -> String {
    format!("Message must be shorter than {maximum} bytes.")
}

/// The message system attribute names in the order the model DECLARES them, which is the
/// order a refusal lists the accepted set in.
///
/// Source: `smithy_query(query="shape", shape="MessageSystemAttributeName",
/// model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`.
/// It holds exactly the values the generated
/// `MESSAGE_SYSTEM_ATTRIBUTE_NAME_VALUES` carries — membership is still checked against
/// that generated set — but the generated one is sorted, and a published value set is
/// stated in the order it is published.
pub const MESSAGE_SYSTEM_ATTRIBUTE_NAMES: &[&str] = &[
    "All",
    "SenderId",
    "SentTimestamp",
    "ApproximateReceiveCount",
    "ApproximateFirstReceiveTimestamp",
    "SequenceNumber",
    "MessageDeduplicationId",
    "MessageGroupId",
    "AWSTraceHeader",
    "DeadLetterQueueSourceArn",
];

/// How a refusal states that the queue a message movement task names as its source is
/// not one it can move messages out of.
///
/// The sentence states the pre-condition the named source does not meet — the queue has
/// to be the dead-letter queue of another queue — and nothing else: the whole message is
/// fixed text, because the parameter whose value is refused is already named by the
/// parameter-refusal class this is answered as. The documentation sentence of the
/// service's `UnsupportedOperation` class ("This action is currently limited to
/// supporting message redrive from queues that are configured as dead-letter queues
/// (DLQs) ... only") belongs to that OTHER class and is not reused here.
pub const DEAD_LETTER_SOURCE_REQUIRED: &str =
    "Source queue must be configured as a Dead Letter Queue.";

/// How a refusal states that the source queue a message movement task names already has
/// one running: "only one active message movement task is supported per queue at any
/// given time", so the request is refused for the source arn it named rather than for the
/// kind of queue that arn is. Fixed text — the condition clears on its own, and nothing of
/// the request tells the caller anything the sentence does not.
pub const TASK_ALREADY_RUNNING: &str =
    "There is already a task running. Only one active task is allowed for a source queue \
     arn at a given time.";

/// How a refusal states that the message movement task a cancellation named is not one a
/// cancellation can act on: "a message movement can only be cancelled when the current
/// status is RUNNING" (`CancelMessageMoveTask`'s own documentation).
///
/// Fixed text, stating the whole rule: the task's status and its handle are the caller's own
/// and the sentence tells it the one thing it has to know — only a task that is still
/// running can be stopped. A task that has delivered everything it took and one an earlier
/// call already cancelled are refused alike, because the rule is the same for both.
pub const ONLY_ACTIVE_TASKS_CANCELLABLE: &str = "Only active tasks can be cancelled.";

/// How a refusal states that the message movement task a handle NAMES is not one this
/// service holds: the handle reads as naming a task ([`message_move_task_handle_source_arn`])
/// and no
/// record answers to it, so what the request asked about is a resource that does not exist.
///
/// Fixed text, with no variable part: the task is the one resource the refusal is about, and
/// the handle is the caller's own — echoing it back would tell the caller nothing it did not
/// send.
pub const MESSAGE_MOVE_TASK_DOES_NOT_EXIST: &str = "Task does not exist.";

/// The modelled refusal for a handle that names a message movement task no record answers
/// to (`ResourceNotFoundException`, "One or more specified resources don't exist"): the
/// missing resource is the task itself, so the payload is
/// [`MESSAGE_MOVE_TASK_DOES_NOT_EXIST`] and nothing of the request reaches it.
pub fn message_move_task_not_found() -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(MESSAGE_MOVE_TASK_DOES_NOT_EXIST.to_string()),
    }
}

/// How a refusal states that a message movement task was asked to move a queue's messages
/// onto the queue they are already in.
///
/// Fixed text: the two parameters that cannot be equal are the only thing the sentence is
/// about, and the ARN they both carry is the caller's own and tells it nothing it did not
/// send. The rule is a cross-member one the model does not carry — `SourceArn` and
/// `DestinationArn` are plain strings with no modelled relationship — so it is stated here
/// once, where every refusal wording of this service lives.
pub const SAME_SOURCE_AND_DESTINATION: &str =
    "Source queue arn and destination queue arn cannot be the same.";

/// How a refusal states that the value supplied for `parameter` is not written as an ARN at
/// all: the FORMAT an ARN has, so the caller can repair what it sent.
///
/// RECORDED: a `StartMessageMoveTask` whose `SourceArn` is not ARN-shaped is refused with
/// this sentence. The angle-bracketed parts are Amazon SQS's own literal placeholders for
/// the fields of an ARN and carry nothing of the request, so the only variable part is the
/// PARAMETER the value was supplied for; the value itself is not echoed, because what the
/// caller has to act on is the format it did not follow.
///
/// It is a fault in a parameter's VALUE and not an address fault: the value names no
/// resource of any endpoint, so there is no address to re-point.
pub fn arn_format_message(parameter: &str) -> String {
    format!(
        "You must use this format to specify the {parameter}: \
         arn:<partition>:<service>:<region>:<account-id>:<resource-id>"
    )
}

/// How a refusal states that a message movement task was asked to move the messages of one
/// kind of queue onto the other kind.
///
/// A move carries a queue's messages across unchanged, so the destination has to be able to
/// hold them: only a FIFO queue carries the group and deduplication members a FIFO queue's
/// messages have, and only a standard queue takes a message carrying none. It is the same
/// rule a dead-letter association is held to — "the dead-letter queue of a FIFO queue must
/// also be a FIFO queue. Similarly, the dead-letter queue of a standard queue must also be a
/// standard queue" ([`DEAD_LETTER_TARGET_TYPE_REASON`]) — stated for the pair of queues this
/// call names. Fixed text: the rule is about the two KINDS and the ARNs the caller sent tell
/// it nothing it did not send.
pub const SAME_QUEUE_TYPE_REQUIRED: &str =
    "The source queue and destination queue must be of the same queue type.";

/// The reason a refusal gives for a parameter that does not apply to the KIND of queue
/// the call addresses: a FIFO-only member supplied to a standard queue, or a
/// per-message member a FIFO queue accepts only as a queue attribute.
pub const QUEUE_TYPE_PARAMETER_REASON: &str =
    "The request include parameter that is not valid for this queue type.";

/// How a refusal states that a FIFO send carried no deduplication token and the queue it
/// addresses derives none: "If you don't provide a MessageDeduplicationId and the queue
/// doesn't have ContentBasedDeduplication set, the action fails with an error"
/// (`SendMessageRequest$MessageDeduplicationId`).
pub const NO_DEDUPLICATION_ID: &str = "The queue should either have ContentBasedDeduplication \
                                       enabled or MessageDeduplicationId provided explicitly";

/// How a refusal states that a parameter's value is not one this service accepts, where
/// it names the parameter and nothing else: what that parameter accepts is published
/// with the parameter, not restated per call.
pub fn invalid_value_message(parameter: &str) -> String {
    format!("Invalid value for the parameter {parameter}.")
}

/// The same template with the rule the value broke stated after it, in the `Reason:`
/// clause every refusal of this service that HAS a rule to state carries.
///
/// A value refused for what ANOTHER attribute holds cannot be repaired from the refused
/// attribute's own published value set, so the rule that rejected the pair is the only
/// thing that tells the caller what to change. `reason` is a whole sentence and carries
/// its own terminal period.
pub fn invalid_value_message_with_reason(parameter: &str, reason: &str) -> String {
    format!("{} Reason: {reason}", invalid_value_message(parameter))
}

/// The reason a refusal gives for a value that is not one of the values its attribute
/// PUBLISHES — an attribute whose own documentation lists the values it takes ("Valid values
/// are messageGroup and queue", "Valid values are perQueue and perMessageGroupId").
///
/// RECORDED: a queue attribute given a value outside the set its documentation lists is
/// refused `InvalidAttributeValue` with this clause after the sentence naming the attribute,
/// where a value failing a different rule of the same attribute class — a number outside the
/// range the attribute publishes, text that is not a number or not a document at all — carries
/// the sentence alone. The clause is what tells those classes apart: they share the status,
/// the error code and the leading sentence, so without it a caller cannot tell a value it has
/// to CHOOSE from a published set from one it has to re-form or bring into range.
pub const ATTRIBUTE_VALUE_NOT_SUPPORTED: &str = "not a supported value.";

/// The rule the FIFO throughput limit and the deduplication scope have to satisfy
/// TOGETHER, as the reason a refusal of either half states: "The perMessageGroupId value
/// is allowed only when the value for DeduplicationScope is messageGroup"
/// ([`FIFO_THROUGHPUT_LIMIT`]'s own documentation), stated as the change the caller has
/// to make.
pub fn fifo_throughput_pair_reason() -> String {
    format!(
        "To set {FIFO_THROUGHPUT_LIMIT} to {FIFO_THROUGHPUT_LIMIT_PER_MESSAGE_GROUP}, the \
         {DEDUPLICATION_SCOPE} must be {DEDUPLICATION_SCOPE_MESSAGE_GROUP}."
    )
}

/// Why a retry under a `ReceiveRequestAttemptId` can no longer be served, as the reason
/// of the refusal that turns it away: the token replays its batch only "if none of the
/// messages have been modified (deleted or had their visibility changes)"
/// (`ReceiveMessageRequest$ReceiveRequestAttemptId`), so once one of them was, the
/// receive that token names is not a retryable call any more.
pub const RECEIVE_ATTEMPT_NOT_RETRYABLE: &str = "The receiveRequestAttemptId is not valid \
                                                 anymore since the receive call is not \
                                                 retryable.";

/// The parameter a refusal of a receive-attempt token names, as Amazon SQS names it: the
/// receive request's own deduplication id, which is what the token IS — "it is possible to
/// retry the same action with an identical ReceiveRequestAttemptId", so the token
/// deduplicates the receive request.
pub const RECEIVE_REQUEST_DEDUPLICATION_ID_PARAMETER: &str = "receiveRequestDeduplicationId";

/// Why a `ReceiveRequestAttemptId` is no longer a value a receive can act on, as the reason
/// of the refusal that turns the retry away: the token named a receive this call is not a
/// retry of ([`receive_attempt_retry_refused`]), so there is nothing about the token itself to
/// repair and the caller has to receive afresh.
pub fn receive_attempt_id_invalid_reason() -> String {
    format!("{RECEIVE_REQUEST_DEDUPLICATION_ID_PARAMETER} is invalid.")
}

/// The modelled refusal for an attribute value the call does not accept: it names the
/// attribute whose value was refused, which is all this refusal states.
pub fn invalid_attribute_value(attribute: &str) -> InvalidAttributeValue {
    InvalidAttributeValue {
        message: Some(invalid_value_message(attribute)),
    }
}

/// The modelled refusal for an attribute name the call does not accept: it names no
/// attribute of the value set that member carries, or none this call can set on the queue
/// it addresses.
///
/// One wording for every call that takes attribute names — a queue attribute map, a
/// queue attribute name list, or a message system attribute name list — so two
/// operations cannot drift on how they word the same defect. Amazon SQS reports every name
/// it does not HAVE for the call as an UNKNOWN one, whatever made it unacceptable: a name
/// outside the value set, one the service only ever reports, one the queue the call
/// addresses does not have at all — a FIFO-only attribute, or the designator of the FIFO
/// kind, on a standard queue — and one the CALL does not take are all refused in this
/// single sentence, with the name exactly as the request spelled it.
///
/// The one name that is NOT refused this way is the kind designator on a queue that carries
/// it: a FIFO queue reports that attribute, so a later call naming it supplied a name that
/// queue has, and what it asked for is refused as a VALUE
/// ([`QUEUE_TYPE_NOT_MODIFIABLE`], [`validate_attributes`]).
pub fn unknown_attribute_name(name: &str) -> InvalidAttributeName {
    InvalidAttributeName {
        message: Some(format!("Unknown Attribute {name}.")),
    }
}

/// The rule a refusal states for a write that would change what KIND of queue an existing
/// queue is: "You can provide this attribute only during queue creation. You can't change
/// it for an existing queue" ([`FIFO_QUEUE_ATTRIBUTE`]'s own documentation), stated as the
/// change that is not supported, because that is what such a call asked for.
///
/// It is the reason a write of an EXISTING queue that CARRIES the designator gives for an
/// attribute map naming it — this service's own attribute write ([`validate_attributes`]) and
/// a resource-model write alike: the kind is fixed when the queue is made, so the one thing
/// such a call asked for is the one thing no queue admits. A queue that carries no such
/// attribute at all (a standard queue) is answered for the NAME instead, because for that
/// queue the attribute is not one the service has.
pub const QUEUE_TYPE_NOT_MODIFIABLE: &str = "Modifying queue type is not supported.";

/// Why an `Attributes` map was refused. Each handler renders it as its own modelled
/// error variant, so the wire code is the one that operation declares.
#[derive(Debug)]
pub enum AttributeRefusal {
    /// The map named an attribute the call does not have for the queue it addresses: one
    /// that does not exist, one no call sets, one that queue does not carry at all, or one
    /// this call does not take.
    Name(InvalidAttributeName),
    /// The map gave an attribute the call DOES take on that queue a value outside what the
    /// attribute accepts.
    Value(InvalidAttributeValue),
}

/// Check an `Attributes` map a caller supplied.
///
/// `on_create` is true for `CreateQueue`, which is the only call that may supply a
/// `create_only` attribute; `fifo` says whether the queue the map applies to is a FIFO
/// queue, which is what makes the FIFO-only attributes applicable.
///
/// A map carrying SEVERAL faulty attributes is refused for ONE of them, and WHICH one follows the
/// WALK each call makes over the map ([`fault_stage`] is the steps of that walk):
///
/// * both calls judge a value the attribute's published value SET does not hold at all first —
///   there is no value of that attribute left to judge — and the one change no queue admits (the
///   queue-type designator on a queue that carries it) last, wherever in the map either stood;
/// * a WRITE judges the entries it is about to STORE in the order the REQUEST wrote them, so a map
///   carrying two faults of the same step is refused for the one written first; a value it read no
///   FLAG in — neither of the two words such an attribute takes — it judges ahead of that walk, and
///   the entries of an attribute that applies only to the FIFO kind of queue after it, then a value
///   it read and found below the attribute's smallest, and then the dead-letter policy, whose
///   document names the queue a link would be made to;
/// * a CREATE judges the attribute set the queue is to be BUILT from in a fixed order and never in
///   the request's: a number it read and found above the attribute's largest beside a name it does
///   not have for the queue — one step, that — then text that is no number of the attribute's form,
///   then the forms it reads no value in at all (a flag that is neither of its two words, a document
///   that is no document), and last a value below the attribute's smallest — and inside one of those
///   steps the attribute whose NAME comes first, as the request spelled it;
/// * inside one step of either walk, an attribute whose admissible values depend on ANOTHER
///   attribute's value is judged after that attribute ([`dependency_rank`]).
///
/// RECORDED: a write pairing an unreadable queue policy with an above-maximum number is answered
/// for whichever of the two the request wrote FIRST, and the same map in the other key order for
/// the other attribute; a write pairing a value outside a published value set with an unreadable
/// queue policy is answered for that value, and one pairing the queue-type designator with an
/// above-maximum number for the number; a write pairing an unreadable flag with a number below its
/// attribute's smallest is answered for the FLAG, one pairing an unreadable flag every queue
/// carries with an above-maximum number for the FLAG wherever the request wrote it, and one
/// pairing the two redrive documents, neither of which reads, for the PERMISSION document; a write
/// giving both halves of the high-throughput pair a value outside the set each publishes is
/// answered for the DEDUPLICATION SCOPE, the half the other depends on; and a create pairing two
/// above-maximum numbers is answered for the delay ahead of the visibility timeout IN EITHER KEY
/// ORDER, where a create pairing an above-maximum number with an unreadable flag answers the
/// NUMBER, one pairing an unrecognised name with an unreadable document answers the NAME, one
/// pairing an unrecognised name whose spelling comes FIRST with an above-maximum number answers the
/// NAME and one whose spelling comes LAST answers the NUMBER.
///
/// The recordings also hold a create pairing two above-maximum numbers whose answer is neither the
/// name that comes first nor the entry written first (the visibility timeout ahead of the receive
/// wait), so one such map is still answered for the other of the two. It is left as it is rather
/// than fitted to one recording.
///
/// The recordings also hold maps this walk does not reproduce: two writes whose entries fall in
/// the same steps are answered for different attributes, and a create naming an above-maximum
/// encryption period beside unreadable text is answered for the text in one map and for the period
/// in another that only adds further entries — so no walk over the classes, the attribute names or
/// the request's sequence answers both. Those are left as they are rather than fitted to one
/// recording.
///
/// A name this call does not TAKE for the queue it addresses is an UNKNOWN attribute whichever
/// rule put it out of reach ([`unknown_attribute_name`]): an attribute only
/// `GetQueueAttributes` reports, one that applies only to the other kind of queue, the
/// designator of a kind the addressed queue is not ([`AttributeKind::Designator`] — a standard
/// queue carries no attribute saying it is FIFO), and a designator given a value that
/// designates nothing are each simply not an attribute THIS call has for that queue.
///
/// The designator on a queue that DOES carry it — a FIFO queue, which reports it — is refused
/// as a VALUE instead, on every call that is not the create: the name is one that queue has,
/// and what such a map asks for is the one change no queue admits, since the kind is settled
/// when the queue is made ("You can't change it for an existing queue"), so the refusal states
/// that rule ([`QUEUE_TYPE_NOT_MODIFIABLE`]). Every other value of an attribute the call does
/// take is refused as a VALUE too.
pub fn validate_attributes(
    supplied: &AttributeMap,
    on_create: bool,
    fifo: bool,
) -> Result<(), AttributeRefusal> {
    let mut choice: Option<(AttributePlace<'_>, AttributeRefusal)> = None;
    for (place, (name, value)) in supplied.iter().enumerate() {
        let Some((fault, refusal)) = attribute_refusal(name, value, on_create, fifo) else {
            continue;
        };
        // Inside one step of the walk, a CREATE answers the attribute whose NAME comes first, as
        // the request spelled it, and a WRITE the entry the request wrote first ([`fault_stage`]
        // is the steps) — after the one thing neither call decides by either, an attribute whose
        // admissible values depend on another attribute's ([`dependency_rank`]).
        let rank = match on_create {
            true => (
                fault_stage(fault, name, on_create),
                dependency_rank(name),
                name.as_str(),
                0,
            ),
            false => (
                fault_stage(fault, name, on_create),
                dependency_rank(name),
                "",
                place,
            ),
        };
        if choice.as_ref().is_none_or(|(held, _)| rank < *held) {
            choice = Some((rank, refusal));
        }
    }
    match choice {
        Some((_, refusal)) => Err(refusal),
        None => Ok(()),
    }
}

/// Where one faulty entry stands in the walk its call makes over the attribute map: the STEP the
/// fault falls in ([`fault_stage`]), then what a step decides by — an attribute whose admissible
/// values depend on another's ([`dependency_rank`]), the NAME as the request spelled it (the
/// create's order inside a step) and the PLACE the request wrote the entry at (the write's).
///
/// The whole of the walk is this ordering: the map is refused for the entry whose place is
/// smallest ([`validate_attributes`]).
type AttributePlace<'a> = (usize, usize, &'a str, usize);

/// Where in ONE step of the walk an attribute stands because of what ANOTHER attribute holds: an
/// attribute whose admissible values are admissible only for certain values of another is read
/// AFTER that other one, whichever order the request wrote the pair in, because its own value
/// cannot be judged until the value it depends on has been.
///
/// One such pair: "The perMessageGroupId value is allowed only when the value for
/// DeduplicationScope is messageGroup" ([`FIFO_THROUGHPUT_LIMIT`]'s own documentation,
/// [`fifo_throughput_pair_reason`]), so the throughput limit is the dependent half and the
/// deduplication scope is read first. RECORDED: a write giving BOTH halves a value outside the
/// set each publishes — faults of the same step of the walk — is answered for the SCOPE, where
/// the request wrote the limit first.
fn dependency_rank(name: &str) -> usize {
    match name == FIFO_THROUGHPUT_LIMIT {
        true => 1,
        false => 0,
    }
}

/// Which STEP of the call's walk over an attribute map a fault is answered in: a map carrying
/// faults in several steps is refused in the earliest step it reaches, and inside one step for the
/// entry the call's own reading of the map reaches first ([`validate_attributes`] states the whole
/// rule, and which of its parts the recordings pin).
///
/// Both calls walk a value outside a published value SET first — it is not a value of that
/// attribute at all, so there is nothing of it left to judge — and the one change no queue admits
/// (the queue-type designator on a queue that carries it) last, wherever in the map either was
/// written.
///
/// A WRITE walks the entries it is about to STORE, in the order the request wrote them: every name
/// it does not have and every value it cannot store is judged as it reaches it. Four steps stand
/// apart from that walk — a value it read no FLAG in, which it judges ahead of the walk; then the
/// entries of an attribute that applies only to the FIFO kind of queue, then a value it read and
/// found below the attribute's smallest, and then the dead-letter policy, which it judges where it
/// judges the dead-letter LINK, after every entry judged on its own text.
///
/// A CREATE walks the attribute set the queue is to be BUILT from, in a fixed order: a number it
/// read and found above an attribute's largest beside a name it does not have for the queue —
/// those two stand in ONE step, answered for the attribute whose name comes first — then text no
/// number of the attribute's form could be read in, then the forms it read no value in at all, and
/// last a number below an attribute's smallest.
fn fault_stage(fault: AttributeFault, name: &str, on_create: bool) -> usize {
    let fifo_only = settable_attribute(name).is_some_and(|spec| spec.fifo_only);
    match on_create {
        true => match fault {
            AttributeFault::UnsupportedValue => 0,
            AttributeFault::AboveMaximumValue | AttributeFault::Name => 1,
            AttributeFault::UnreadableNumber => 2,
            AttributeFault::MalformedValue
            | AttributeFault::MalformedDocument
            | AttributeFault::DeadLetterDocument => 3,
            AttributeFault::BelowMinimumValue => 4,
            AttributeFault::UnchangeableValue => 5,
        },
        false => match fault {
            AttributeFault::UnsupportedValue => 0,
            AttributeFault::BelowMinimumValue => 4,
            AttributeFault::DeadLetterDocument => 5,
            AttributeFault::UnchangeableValue => 6,
            _ if fifo_only => 3,
            // A value the service read no FLAG in — neither of the two words the attribute takes
            // — is judged ahead of the numbers and the documents.
            AttributeFault::MalformedValue => 1,
            _ => 2,
        },
    }
}

/// The classes of attribute fault a map can carry ([`fault_stage`] is the walk they are judged in,
/// and [`validate_attributes`] what records that walk).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AttributeFault {
    /// The map gave an attribute a value its published value SET does not hold at all
    /// ([`ATTRIBUTE_VALUE_NOT_SUPPORTED`]): a value that is not one of the attribute's own, so
    /// there is nothing of it left to judge.
    UnsupportedValue,
    /// The map gave an attribute whose form is NOT a number and NOT a document text the service
    /// could not read as that form: a flag that is neither of its two words.
    MalformedValue,
    /// The map gave an attribute whose form is a DOCUMENT a value the service could not read as
    /// one: text that is no JSON document, or a document that is not the JSON map the attribute's
    /// own documentation defines member by member.
    ///
    /// Its own class rather than [`MalformedValue`]'s, because a CREATE — which reads the
    /// documents after the names it does not have — judges the two apart ([`fault_stage`]).
    MalformedDocument,
    /// The same fault on the DEAD-LETTER policy, whose document names the queue a dead-letter
    /// link is to be made to.
    ///
    /// Its own class rather than [`MalformedDocument`]'s, because a WRITE judges that document
    /// where it judges the LINK — after every entry it judges on the entry's own text
    /// ([`fault_stage`]).
    DeadLetterDocument,
    /// The map gave an attribute whose form IS a number text the service could not read as one: a
    /// number that is no number, or one carrying a sign where the attribute counts from zero up.
    UnreadableNumber,
    /// The map named an attribute this call does not have for the queue it addresses.
    Name,
    /// The map gave an attribute a value the service DID read, standing ABOVE the largest that
    /// attribute takes — past the top of a published range, or past the size an attribute
    /// carrying text of any length is held to.
    AboveMaximumValue,
    /// The map gave an attribute a value the service DID read, standing BELOW the smallest that
    /// attribute takes.
    BelowMinimumValue,
    /// The map gave an attribute a value asking for a change the queue does not admit at all,
    /// whatever the value ([`QUEUE_TYPE_NOT_MODIFIABLE`]): the designator of the queue's KIND,
    /// on a queue that carries it. The name is one that queue has and the value is
    /// unexceptionable in itself, so the change it asks for is judged once everything else the
    /// map carried has been.
    UnchangeableValue,
}

/// Why ONE entry of an `Attributes` map is refused and in which class the fault falls, or `None`
/// when the call takes that attribute with that value. The per-entry half of
/// [`validate_attributes`], which decides nothing about WHICH entry's fault a request carrying
/// several is refused for.
fn attribute_refusal(
    name: &str,
    value: &str,
    on_create: bool,
    fifo: bool,
) -> Option<(AttributeFault, AttributeRefusal)> {
    let unknown_name = |name: &str| {
        Some((
            AttributeFault::Name,
            AttributeRefusal::Name(unknown_attribute_name(name)),
        ))
    };
    if !QUEUE_ATTRIBUTE_NAME_VALUES.contains(&name) {
        return unknown_name(name);
    }
    // Reported-but-not-settable: an attribute the queue record derives is one no call
    // has as a settable attribute at all.
    let Some(spec) = settable_attribute(name) else {
        return unknown_name(name);
    };
    // An attribute of the FIFO kind of queue on a queue that is not of that kind: a
    // modelled name the queue this call addresses does not have, whether it applies
    // only to FIFO queues or DESIGNATES one — a standard queue carries no attribute
    // saying it is FIFO, which is why a read of one reports none.
    if !applies_to_queue(spec, fifo) {
        return unknown_name(name);
    }
    // The attribute that designates the kind of queue, on a call that is not the create
    // and a queue that HAS that attribute: the name is one this queue carries and
    // reports, so what the map got wrong is not the name but the change its value asks
    // for — and the kind of queue is settled when the queue is made. Refused as the
    // VALUE it supplied, with the rule it broke, whatever value that is.
    if !on_create && matches!(spec.kind, AttributeKind::Designator(_)) {
        return Some((
            AttributeFault::UnchangeableValue,
            AttributeRefusal::Value(InvalidAttributeValue {
                message: Some(invalid_value_message_with_reason(
                    spec.name,
                    QUEUE_TYPE_NOT_MODIFIABLE,
                )),
            }),
        ));
    }
    // Create-only on a later call, for an attribute that does not designate the kind of
    // queue: the set of attributes an operation takes is published with that operation,
    // and the attribute map of a call that is not the create lists exactly the settable
    // attributes minus those — so for THIS call the name is not an attribute it has,
    // however the queue it addresses answers a read of it.
    if spec.create_only && !on_create {
        return unknown_name(name);
    }
    check_attribute_value(spec, value)
}

/// Apply the attribute map a call supplied to a queue's stored attributes, with the two
/// rules that are about the VALUE rather than about the attribute.
///
/// * An attribute whose form admits text of any length is REMOVED by a value holding no
///   text ("You can remove the ... attribute by setting it to an empty string"), so a
///   cleared policy leaves the queue carrying no `Policy` at all rather than one that is
///   not a document.
/// * A `Policy` is stored in its normalised form
///   ([`authorization::normalised_policy`]), so every later read reports the principals
///   in the spelling AWS canonicalises them to, and the document in the one rendering
///   this service writes a policy out in ([`policy_document`]).
/// * A redrive policy attribute is stored in its canonical rendering
///   ([`canonical_redrive_document`]), so every later read reports one document whatever
///   spacing, member order or quoting the caller wrote it with.
///
/// Both `CreateQueue` and `SetQueueAttributes` store through this, so the two cannot
/// disagree about what a supplied value means.
pub fn apply_attributes<'a>(
    attributes: &mut BTreeMap<String, String>,
    supplied: impl IntoIterator<Item = (&'a String, &'a String)>,
) {
    for (name, value) in supplied {
        match stored_attribute(name, value) {
            Some(stored) => attributes.insert(name.clone(), stored),
            None => attributes.remove(name),
        };
    }
}

/// One value as an attribute's wire text carries it: a string stays itself, and every other
/// JSON form is its own compact JSON (`30`, `true`, `{"maxReceiveCount":3}`).
///
/// An `Attributes` value is TEXT on this service's wire, while the same value is typed
/// wherever a resource model declares it — an `AWS::SQS::Queue`'s `VisibilityTimeout` is a
/// number and its `RedrivePolicy` an object. Several services need that conversion, so the
/// rule itself is stated once in the shared crate
/// ([`::service_common::json_wire_values::value_text`]) and named here, beside the attribute
/// vocabulary it belongs to, for the callers that hand this service an attribute map.
pub fn attribute_text(value: &::serde_json::Value) -> String {
    ::service_common::json_wire_values::value_text(value)
}

/// The form attribute `name` is STORED in when a call supplies `value` for it, or `None`
/// when that value removes the attribute. See [`apply_attributes`].
pub fn stored_attribute(name: &str, value: &str) -> Option<String> {
    let removable = settable_attribute(name)
        .is_some_and(|spec| matches!(spec.kind, AttributeKind::Json | AttributeKind::Text));
    if value.is_empty() && removable {
        return None;
    }
    if name == POLICY {
        return Some(authorization::normalised_policy(value));
    }
    // A value whose value set is the boolean itself is stored in the boolean's own
    // spelling, so every later read reports one word for it whatever case the call wrote.
    if let Some(canonical) = settable_attribute(name)
        .filter(|spec| matches!(spec.kind, AttributeKind::Boolean | AttributeKind::Designator(_)))
        .and_then(|_| canonical_boolean(value))
    {
        return Some(canonical);
    }
    if let Some((_, numeric_members)) = CANONICAL_JSON_ATTRIBUTES
        .iter()
        .find(|(attribute, _)| *attribute == name)
    {
        return Some(canonical_redrive_document(value, numeric_members));
    }
    Some(value.to_string())
}

/// The two words a boolean attribute value is written with, as Amazon SQS reports them.
///
/// The value set of such an attribute is the boolean itself, so the two words are what a read
/// reports for it and a caller may write either in any case ([`canonical_boolean`]).
pub(super) const BOOLEAN_VALUES: [&str; 2] = ["true", "false"];

/// `value` as the boolean it writes, in the spelling a read reports — or `None` for text that
/// writes neither boolean, which that attribute's own value rule refuses
/// ([`check_attribute_value`]).
fn canonical_boolean(value: &str) -> Option<String> {
    BOOLEAN_VALUES
        .iter()
        .find(|written| value.eq_ignore_ascii_case(written))
        .map(|written| (*written).to_string())
}

/// Whether `value` writes the boolean `true`.
///
/// The ONE reading of a boolean an attribute map carries, for the callers that read a value
/// a request SUPPLIED rather than the canonical spelling it is stored in
/// ([`stored_attribute`]): the value set of such an attribute is the boolean itself, so the
/// case the caller wrote says nothing about it.
#[must_use]
pub fn reads_as_true(value: &str) -> bool {
    value.eq_ignore_ascii_case(TRUE_VALUE)
}

/// The word a boolean attribute carries for `true`, and the one value the FIFO designator
/// takes ([`DESIGNATES_FIFO_QUEUE`]).
pub(super) const TRUE_VALUE: &str = BOOLEAN_VALUES[0];

/// Why the attribute set a call would LEAVE a queue carrying cannot hold together, or
/// `None` when it can.
///
/// Some attributes are each individually valid yet constrain one another, so the pair
/// can only be judged over the resulting set rather than over the map one call supplies:
/// the per-message-group FIFO throughput limit "is allowed only when the value for
/// DeduplicationScope is messageGroup".
pub fn attribute_combination_refusal(
    attributes: &BTreeMap<String, String>,
) -> Option<InvalidAttributeValue> {
    let per_message_group = attributes
        .get(FIFO_THROUGHPUT_LIMIT)
        .is_some_and(|value| value == FIFO_THROUGHPUT_LIMIT_PER_MESSAGE_GROUP);
    let message_group_scope = attributes
        .get(DEDUPLICATION_SCOPE)
        .is_some_and(|value| value == DEDUPLICATION_SCOPE_MESSAGE_GROUP);
    (per_message_group && !message_group_scope).then(|| InvalidAttributeValue {
        // The fixed text Amazon SQS words a refused attribute value in, instantiated with
        // the attribute whose value the pair rule rejects, and carrying the `Reason:`
        // clause stating that rule — without it the refusal names no way to repair the
        // request, because the value is outside nothing the named attribute itself
        // publishes. The attribute named is the one the rule is stated ON, whichever half
        // of the pair the call supplied: it is the value that is only conditionally
        // allowed, and the scope is what has to change for it.
        message: Some(invalid_value_message_with_reason(
            FIFO_THROUGHPUT_LIMIT,
            &fifo_throughput_pair_reason(),
        )),
    })
}

/// Why one attribute value is not one its own documentation says the attribute accepts, with
/// the class that fault belongs to, or `None` for a value it accepts.
fn check_attribute_value(
    spec: &AttributeSpec,
    value: &str,
) -> Option<(AttributeFault, AttributeRefusal)> {
    // An attribute whose form admits text of any length is also the kind a caller REMOVES
    // by supplying no text for it: "You can remove the ... attribute by setting it to an
    // empty string", so the empty value is accepted and stored as the attribute's absence
    // ([`stored_attribute`]) rather than refused as a malformed document.
    if value.is_empty() && matches!(spec.kind, AttributeKind::Json | AttributeKind::Text) {
        return None;
    }
    // Every attribute value is stored for the queue's lifetime, so the two kinds whose
    // form admits text of any length are bounded FIRST: a caller looping on
    // `CreateQueue`/`SetQueueAttributes` must not be able to grow this store without
    // end (see "Store bounds" above). The ceiling is the one AWS publishes for the
    // largest of them — "The policy size is limited to 8,192 bytes" (the `Policy`
    // attribute's own documentation) — applied to each of them.
    let bounded = match spec.kind {
        AttributeKind::Json | AttributeKind::Text => value.len() <= MAX_ATTRIBUTE_VALUE_BYTES,
        _ => true,
    };
    if !bounded {
        return Some((
            AttributeFault::AboveMaximumValue,
            AttributeRefusal::Value(invalid_attribute_value(spec.name)),
        ));
    }
    let accepted = match spec.kind {
        AttributeKind::Integer { min, max } => match value.parse::<i64>() {
            Ok(parsed) => (min..=max).contains(&parsed),
            Err(_) => false,
        },
        // A boolean attribute's value is one of the two words a boolean is written with,
        // read WITHOUT regard to case: the value set is the boolean itself, and `TRUE` says
        // what `true` says about the queue, so the spelling a templating layer happens to
        // emit is not a different value ([`canonical_boolean`]).
        AttributeKind::Boolean => BOOLEAN_VALUES
            .iter()
            .any(|written| value.eq_ignore_ascii_case(written)),
        AttributeKind::OneOf(allowed) => allowed.contains(&value),
        // A document attribute whose own documentation defines its value MEMBER BY MEMBER takes
        // the JSON MAP those members belong to and nothing else: a document that reads as some
        // other JSON form carries none of them, so it is no more a value of that attribute than
        // text that is no document at all, and it is refused with the same sentence
        // ([`document_form_reason`]). An attribute whose members this service does not define
        // ("a valid Amazon Web Services policy") takes any document that reads.
        AttributeKind::Json => match ::serde_json::from_str::<::serde_json::Value>(value) {
            Ok(document) => document.is_object() || document_form_reason(spec.name).is_none(),
            Err(_) => false,
        },
        AttributeKind::Text => true,
        AttributeKind::Designator(designating) => value.eq_ignore_ascii_case(designating),
    };
    if accepted {
        return None;
    }
    // The refusal names the attribute, and the `Reason:` clause states the rule the value
    // broke wherever that rule is not read off the attribute's own published value set.
    Some(match spec.kind {
        // A designator carries the one value that designates and nothing else, so a value
        // that designates nothing is not a value of this attribute to repair: the
        // attribute the request named is one the service does not have for it, and that is
        // what the refusal states.
        AttributeKind::Designator(_) => (
            AttributeFault::Name,
            AttributeRefusal::Name(unknown_attribute_name(spec.name)),
        ),
        // An attribute that PUBLISHES the values it takes, given one of another: the clause
        // states that the value is not one this attribute supports
        // ([`ATTRIBUTE_VALUE_NOT_SUPPORTED`]), which is what tells this class apart from the
        // other value faults the same code and the same leading sentence carry — a number
        // outside a published range, and text of the wrong form.
        AttributeKind::OneOf(_) => (
            AttributeFault::UnsupportedValue,
            AttributeRefusal::Value(InvalidAttributeValue {
                message: Some(invalid_value_message_with_reason(
                    spec.name,
                    ATTRIBUTE_VALUE_NOT_SUPPORTED,
                )),
            }),
        ),
        // A document attribute whose own documentation defines the document MEMBER BY
        // MEMBER states, in the `Reason:` clause, that the value is not the JSON map that
        // documentation gives it ([`document_form_reason`]): the attribute publishes no
        // value set a caller could repair a malformed document against, so the clause is
        // the only thing that says what was wrong with it. A document this service does
        // not define member by member ("a valid Amazon Web Services policy") has no such
        // sentence and is refused by name alone.
        //
        // An unreadable document is refused as the attribute's VALUE whichever attribute carried
        // it and whichever sentence it carries, and the DEAD-LETTER policy's document is the one
        // a write judges apart from the rest ([`AttributeFault::DeadLetterDocument`]): RECORDED, a
        // write pairing the dead-letter policy with the redrive PERMISSION document, neither of
        // which reads, is answered for the permission document, where a write pairing an
        // unreadable queue policy with another entry is answered by the order the request wrote
        // the two in.
        // An earlier reading of the recordings put the permission document in the
        // unsupported-value class, because the sentence it carries words its fault as an
        // unsupported FORMAT; that reading answered the permission document ahead of the queue
        // policy, which the recordings refuse.
        // The wording of a fault is not its class: the class the service answers ahead of every
        // entry is the one for a value outside a published value SET.
        AttributeKind::Json => (
            match spec.name == REDRIVE_POLICY {
                true => AttributeFault::DeadLetterDocument,
                false => AttributeFault::MalformedDocument,
            },
            AttributeRefusal::Value(match document_form_reason(spec.name) {
                Some(reason) => InvalidAttributeValue {
                    message: Some(invalid_value_message_with_reason(spec.name, reason)),
                },
                None => invalid_attribute_value(spec.name),
            }),
        ),
        // Everything else — text that is no number at all, a value that is neither of a
        // boolean's two, a number outside the range its attribute publishes — is refused by the
        // attribute's name alone: what that attribute accepts is published with the attribute,
        // not restated per call. WHICH class the fault falls in is how far the service got with
        // the text ([`value_form_fault`]).
        _ => (
            value_form_fault(spec, value),
            AttributeRefusal::Value(invalid_attribute_value(spec.name)),
        ),
    })
}

/// Which class a value of `spec`'s own numeric form falls in: text the service could not READ as
/// that form ([`AttributeFault::UnreadableNumber`]), or a number it read standing above
/// ([`AttributeFault::AboveMaximumValue`]) or below ([`AttributeFault::BelowMinimumValue`]) the
/// bound the attribute publishes.
///
/// Every numeric attribute of this service publishes a range of counts — of seconds, of bytes —
/// and every one of those ranges counts from zero up, so the form such an attribute's text is read
/// as is a plain sequence of digits: text carrying anything else is no reading of that form at
/// all, a SIGN as much as a letter or a decimal point, and there is no number of that attribute
/// left for a bound to be judged against. RECORDED: a write pairing an unrecognised name with a
/// SIGNED number is answered for the value, where a write pairing an unrecognised name with a
/// number of digits below the smallest the attribute takes is answered for the NAME
/// ([`fault_stage`] is that walk). An attribute whose form is not numeric carries no
/// bound of this kind, so its refused text is simply text that could not be read.
fn value_form_fault(spec: &AttributeSpec, value: &str) -> AttributeFault {
    let AttributeKind::Integer { min, max } = spec.kind else {
        return AttributeFault::MalformedValue;
    };
    // A bound of a range that counts from zero up, as the digits a value of it is read as: a
    // bound below zero is not one of those ranges, and reading it as zero leaves every value of
    // such an attribute inside the range rather than inverting the two bands.
    let (min, max) = (
        u128::try_from(min).unwrap_or(0),
        u128::try_from(max).unwrap_or(0),
    );
    match value.parse::<u128>() {
        Ok(read) if read > max => AttributeFault::AboveMaximumValue,
        Ok(read) if read < min => AttributeFault::BelowMinimumValue,
        // Digits beyond the widest number this reads stand above every published maximum.
        Err(_) if value.bytes().all(|digit| digit.is_ascii_digit()) && !value.is_empty() => {
            AttributeFault::AboveMaximumValue
        }
        // A reading inside the published range is no fault of this class at all: this is only
        // reached for a value some other rule refused, which is text this one did not read.
        Ok(_) | Err(_) => AttributeFault::UnreadableNumber,
    }
}

/// The page size a request SUPPLIED for a listing, or `None` when it named none.
/// A page-size member of this service is boxed — it carries a value only when the caller
/// set one — so a request asking for ZERO results names no page size at all: it is the
/// request that sets none, which every listing answers with its own default page
/// ("If you do not set MaxResults, the response includes a maximum of 1,000 results"). A
/// value the member's published range excludes otherwise is a page size the caller DID ask
/// for, and is refused ([`max_results_refusal`]) rather than replaced.
pub fn supplied_page_size(given: Option<i32>) -> Option<i32> {
    given.filter(|requested| *requested != 0)
}

/// How a refusal states that a tag key the request named reaches the reserved
/// [`RESERVED_TAG_KEY_PREFIX`] namespace without being WRITTEN in it: the reservation is on
/// one spelling of the prefix, so a key that matches it only once case is ignored is a
/// system tag key of the wrong form rather than a namespace a caller may not write.
///
/// RECORDED: Amazon SQS frames this as a key-FORM fault and names the offending key, which
/// is the only thing that says WHICH of a request's tags was refused. The key is taken from
/// the request and bounded by [`MAX_TAG_KEY_LENGTH`], which [`tag_key_refusal`] judges
/// first, and the prefix is the reserved one spelled as the reservation spells it.
pub fn malformed_system_tag_key_message(key: &str) -> String {
    format!(
        "Invalid System Tag: {key} must be prefixed with {RESERVED_TAG_KEY_PREFIX:?} in \
         lowercase."
    )
}

/// The reason a refusal of a `ReceiptHandle` gives when the handle names no message whose
/// visibility there is to change: the message a visibility change acts on is gone, or is not
/// one this queue can hand a new lease on.
///
/// RECORDED: the sentence is Amazon SQS's for this fault wherever it is reported — inside
/// the parameter template a single call is refused with
/// ([`no_message_for_receipt_handle_message`]) and, as the rule alone
/// ([`batch_entry_reason`]), on the entry of a batch that failed on it.
pub const NO_MESSAGE_FOR_VISIBILITY_CHANGE_REASON: &str =
    "Message does not exist or is not available for visibility timeout change.";

/// The `Code` and `Message` a `ChangeMessageVisibilityBatch` entry fails with when its
/// receipt handle names no message this queue can change the visibility of.
///
/// A per-entry failure reports the fault of the ACTION on that entry, so a handle THIS
/// QUEUE issued, under which it no longer holds a message — deleted, purged or expired —
/// fails on the MESSAGE's availability ([`NO_MESSAGE_FOR_VISIBILITY_CHANGE_REASON`]): there
/// was a message, and a visibility change is not something the queue can do to it any more.
///
/// A value that names no message of any queue is reported as the handle it is not, exactly
/// as every operation taking a handle reports it: one no receive of this service minted is
/// refused for its form ([`receipt_handle_is_invalid`]), and one naming another queue, or an
/// incarnation that is gone, for the queue it names
/// ([`unresolvable_receipt_handle_batch_failure`]).
pub fn no_changeable_message_batch_failure(
    origin: ReceiptHandleOrigin<'_>,
    parts: &::http::request::Parts,
) -> (&'static str, Option<String>) {
    match origin {
        // `Unrecognised` is the queue addressed or nobody at all, so a handle naming an
        // incarnation at all here names THIS queue's — a message it issued the handle for.
        ReceiptHandleOrigin::Unrecognised(receipt_handle)
            if receipt_handle_incarnation(receipt_handle).is_some() =>
        {
            (
                RECEIPT_HANDLE_IS_INVALID_CODE,
                Some(batch_entry_reason(NO_MESSAGE_FOR_VISIBILITY_CHANGE_REASON)),
            )
        }
        other => unresolvable_receipt_handle_batch_failure(other, parts),
    }
}

/// The `Code` and `Message` a batch entry fails with when it supplied NO value for the
/// receipt handle it has to name.
///
/// A handle is what the entry had to supply and no handle is what it supplied, so the entry
/// is reported under the class this API words every unusable handle with
/// ([`RECEIPT_HANDLE_IS_INVALID_CODE`]) — the class a consumer branches on to drop or
/// re-receive the message — carrying the sentence that names the parameter the entry did not
/// carry ([`missing_parameter_message`]), which is the same sentence the single-message form
/// of the call is refused with. The entry's place in the request is NOT part of it: the entry
/// names itself by its own `Id`, which is what a batch result reports it under.
pub fn absent_receipt_handle_batch_failure() -> (&'static str, Option<String>) {
    (
        RECEIPT_HANDLE_IS_INVALID_CODE,
        Some(missing_parameter_message(RECEIPT_HANDLE_PARAMETER)),
    )
}

/// The `Code` and `Message` a batch entry fails with when the receipt handle it names is one
/// this queue minted for a message it still holds whose LEASE has ended — a handle a later
/// receive of the same message superseded, or one whose visibility window has run out.
///
/// A handle is what the entry supplied and the handle is what is no longer current, so the
/// fault is reported as the handle class ([`RECEIPT_HANDLE_IS_INVALID_CODE`]) rather than as
/// a parameter value, and the entry carries the rule alone ([`batch_entry_reason`]) — no
/// batch hands the caller's own handle back. RECORDED: a `DeleteMessageBatch` entry naming a
/// superseded handle fails alone with that code and that sentence, where the single-message
/// call refuses the same handle as the parameter value it supplied
/// ([`receipt_handle_expired_message`]).
pub fn expired_receipt_handle_batch_failure() -> (&'static str, Option<String>) {
    (
        RECEIPT_HANDLE_IS_INVALID_CODE,
        Some(batch_entry_reason(RECEIPT_HANDLE_EXPIRED_REASON)),
    )
}
