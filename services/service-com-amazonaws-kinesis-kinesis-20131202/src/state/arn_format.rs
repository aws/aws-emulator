// SPDX-License-Identifier: CC0-1.0

//! The ARN GRAMMAR this service resolves an identifier against, and how an identifier that
//! is no ARN of the kind the member addresses is refused.
//!
//! The modelled `@pattern` of an ARN member is not the grammar: `ChannelARN` is
//! `^arn:aws.*:kinesis:.*:\d{12}:channel/\S+$` and `ConsumerARN` is
//! `^(arn):aws.*:kinesis:.*:\d{12}:.*stream\/[a-zA-Z0-9_.-]+\/consumer\/[a-zA-Z0-9_.-]+:[0-9]+$`
//! (`smithy_query(query="shape",shape="ChannelARN,ConsumerARN")`), and both admit strings
//! that address no resource at all — a `\S+` tail carries further `/` separators, and a
//! leading `.*` carries anything at all ahead of the resource type. So a member whose model
//! fixes the resource KIND it addresses is resolved only once the value is a well-formed
//! Kinesis ARN of that kind: `arn`, a partition, this service, a region token, a 12-digit
//! account, and a resource segment that is exactly that kind's resource
//! (`channel/<channel name>`, `stream/<stream name>/consumer/<consumer name>:<registration
//! instant>`), with the names inside the charset their own members are modelled with
//! (`^[a-zA-Z0-9_.-]+$`).
//!
//! Anything else is refused by its FORMAT, ahead of every lookup: the caller built a bad
//! ARN, which is a different answer from "no such resource" — an idempotent deleter treats a
//! lookup miss as success and stops retrying — and the sentence that states it names no
//! resource, no account and nothing from the request, so no slice of a submitted value is
//! reflected back and no stored state is leaked.
//!
//! The queue record surface states that same grammar in the OTHER rendering its recordings show,
//! naming the parameter the value arrived in and the clause of the grammar it broke
//! ([`queue_arn_form_refusal`]); there, whether the sentence reproduces the submitted value is a
//! fact of the CLAUSE ([`QueueArnDefect`]) rather than of the layer that states it.

use super::is_region_name;

/// The resource type a channel's ARN carries, which is also how a sentence spells the kind.
const CHANNEL_RESOURCE_TYPE: &str = "channel";

/// The resource type a stream's ARN carries, which a consumer's ARN extends.
const STREAM_RESOURCE_TYPE: &str = "stream";

/// The resource type the segment a consumer's ARN extends its stream's with carries.
const CONSUMER_RESOURCE_TYPE: &str = "consumer";

/// The resource type a queue's ARN carries, which is also how a sentence spells the kind.
const QUEUE_RESOURCE_TYPE: &str = "queue";

/// How a sentence spells the kind a `ResourceARN` addresses: "the Kinesis resource" rather
/// than one kind of it.
const ANY_RESOURCE_TYPE: &str = "resource";

/// How many characters an AWS account id carries: `\d{12}`, as every ARN member's modelled
/// pattern spells the account segment.
const ACCOUNT_ID_DIGITS: usize = 12;

/// The partition every ARN this service serves belongs to begins with (`arn:aws.*`, as the
/// modelled patterns spell it).
const PARTITION_PREFIX: &str = "aws";

/// The most characters the NAME inside a resource segment carries: the `@length` maximum of
/// every name a resource of this service is addressed by — `ChannelName`, `StreamName`,
/// `ConsumerName` and `QueueName` are each `@length 1..128`
/// (`smithy_query(query="shape",shape="ChannelName,StreamName,ConsumerName,QueueName")`) — so an
/// ARN whose resource segment carries a longer one names no resource this service can hold.
const MAX_RESOURCE_NAME_LENGTH: usize = 128;

/// How a refusal states that the ARN a request named is no ARN of the kind the member it
/// arrived in addresses. FIXED text apart from the resource kind the member addresses: the
/// submitted value, the resource it was taken to name, and the account are all absent, since
/// the fault is the format of the identifier and nothing was looked up under it.
fn arn_format_invalid_message(resource_type: &str) -> String {
    format!("The format of the {resource_type} ARN is invalid.")
}

/// Whether `arn` is a well-formed ARN of a resource of this service whose resource segment is
/// the single segment `<resource type>/<name>` — the shape every kind but a consumer is
/// addressed by.
///
/// The one reading of that grammar, so the kinds that share it cannot drift apart: the five
/// segments ahead of the resource ([`kinesis_arn_resource`]), the resource type the member's
/// own model fixes, and a name inside the charset and the length the resource's own name member
/// is modelled with ([`is_resource_name`]).
fn names_single_segment_resource(arn: &str, resource_type: &str) -> bool {
    kinesis_arn_resource(arn).is_some_and(|resource| {
        resource
            .split_once('/')
            .is_some_and(|(segment_type, name)| {
                segment_type == resource_type && is_resource_name(name)
            })
    })
}

/// The sentence a `ChannelARN` is refused with when it is no channel ARN, or `None` when it
/// is one this service resolves a channel by.
pub fn channel_arn_format_refusal(arn: &str) -> Option<String> {
    let well_formed = names_single_segment_resource(arn, CHANNEL_RESOURCE_TYPE);
    (!well_formed).then(|| arn_format_invalid_message(CHANNEL_RESOURCE_TYPE))
}

/// The sentence a `StreamARN` is refused with when it is no stream ARN, or `None` when it is
/// one this service resolves a stream by.
///
/// `StreamARN` fixes the resource KIND it addresses — it is modelled
/// `^arn:aws.*:kinesis:.*:\d{12}:stream/\S+$` — so the grammar admitted here is a stream's own
/// resource segment, `stream/<stream name>`, with the name inside the charset and the length
/// `StreamName` is modelled with. A value that passes the member's own `@length` and
/// `@pattern` and still addresses no stream — a name longer than a stream name may be, an
/// extra path segment, a name carrying a separator — is a malformed identifier rather than a
/// lookup miss.
pub fn stream_arn_format_refusal(arn: &str) -> Option<String> {
    let well_formed = names_single_segment_resource(arn, STREAM_RESOURCE_TYPE);
    (!well_formed).then(|| arn_format_invalid_message(STREAM_RESOURCE_TYPE))
}

/// The sentence a `QueueARN` is refused with when it is no queue ARN, or `None` when it is one
/// this service resolves a queue by.
///
/// `QueueARN` fixes the resource KIND it addresses — it is modelled
/// `^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$` — so the grammar admitted here is a queue's own
/// resource segment, `queue/<queue id>`, with the identifier inside the charset and the length
/// `QueueName` is modelled with. A value that passes the member's own `@length` and `@pattern`
/// and still addresses no queue — an identifier longer than a name of this service may be, an
/// extra path segment, one carrying a separator — is a malformed identifier rather than a lookup
/// miss, exactly as it is for the other kinds this service addresses by ARN.
///
/// The OTHER rendering of that same grammar is [`queue_arn_form_refusal`]: which of the two an
/// operation states follows the error its own model declares for a value it cannot use, so the
/// operations that declare a validation error state the FORMAT sentence here and the queue record
/// surface, whose model declares none, names the parameter and the part of the grammar broken.
pub fn queue_arn_format_refusal(arn: &str) -> Option<String> {
    let well_formed = names_single_segment_resource(arn, QUEUE_RESOURCE_TYPE);
    (!well_formed).then(|| arn_format_invalid_message(QUEUE_RESOURCE_TYPE))
}

/// The sentence a `ConsumerARN` is refused with when it is no consumer ARN, or `None` when it
/// is one this service resolves a consumer by.
pub fn consumer_arn_format_refusal(arn: &str) -> Option<String> {
    let well_formed = kinesis_arn_resource(arn).is_some_and(consumer_resource_is_well_formed);
    (!well_formed).then(|| arn_format_invalid_message(CONSUMER_RESOURCE_TYPE))
}

/// The sentence a `ResourceARN` is refused with when it is no ARN of any resource this
/// service holds, or `None` when it is one a tagging call resolves a resource by.
///
/// A `ResourceARN` fixes no single KIND — it is modelled
/// `^arn:aws.*:kinesis:.*:\d{12}:.*(stream|channel|queue)/\S+$`, and the ARN of a consumer
/// registered with a stream satisfies it too — so the grammar admitted here is the UNION of
/// the kinds this service holds, each with the resource segment that kind is addressed by and
/// the name inside the charset and the length its own member is modelled with. An identifier
/// that passes the member's own `@length` and `@pattern` and still names no resource of any
/// kind (a stream segment longer than a stream name may be, an extra path segment, a name
/// carrying a separator) is a malformed identifier rather than a lookup miss, so it is refused
/// by its FORMAT ahead of every lookup: a client branches on that difference, since only a
/// well-formed ARN naming nothing becomes a resource once that resource is created.
pub fn resource_arn_format_refusal(arn: &str) -> Option<String> {
    let well_formed = [
        STREAM_RESOURCE_TYPE,
        CHANNEL_RESOURCE_TYPE,
        QUEUE_RESOURCE_TYPE,
    ]
    .iter()
    .any(|resource_type| names_single_segment_resource(arn, resource_type))
        || kinesis_arn_resource(arn).is_some_and(consumer_resource_is_well_formed);
    (!well_formed).then(|| arn_format_invalid_message(ANY_RESOURCE_TYPE))
}

/// How a refusal states that the ARN a request named belongs to another Region than the
/// endpoint the request reached. FIXED text apart from the ARN, copied from the request: the
/// caller addressed a resource of one Region at another Region's endpoint, and the ARN it sent
/// is what says so — nothing of this service's state is named, because nothing was looked up.
fn arn_region_mismatch_message(arn: &str) -> String {
    format!("The region specified in the ARN '{arn}' does not match the endpoint region")
}

/// The sentence an ARN naming a Region other than the one the request reached is refused with,
/// and `None` for one this request can address a resource by.
///
/// A Kinesis resource "is also scoped by Amazon Web Services Region", and an endpoint serves
/// ONE Region, so an ARN whose region segment is not the endpoint's addresses a resource this
/// request cannot reach at all. That is a fact about the REQUEST rather than about the value, so
/// it is read where the request's own region is known, and it is read BEFORE the resource is
/// looked up: a caller that mis-targeted a Region is told its ARN and its endpoint disagree
/// rather than that the resource does not exist, which is the answer it would otherwise retry or
/// recreate against.
///
/// `None` for a value whose region segment cannot be read at all — such a value is no ARN of this
/// service, which the FORMAT refusals above state — so one grammar answers one defect.
///
/// The queue surface states this same requirement in its own wording
/// ([`queue_arn_form_refusal`]), which names the parameter and the part of the grammar broken,
/// because the operations that carry a `QueueARN` declare no validation error of their own.
pub fn arn_region_refusal(request_region: &str, arn: &str) -> Option<String> {
    arn_region(arn)
        .filter(|region| *region != request_region)
        .map(|_| arn_region_mismatch_message(arn))
}

/// The REGION segment of `arn`, when the segments ahead of it are the ones every ARN of this
/// service carries (`arn`, a partition of the AWS partitions, this service) and the segment is
/// a region token at all ([`is_region_name`]). `None` for anything else, which names no Region.
fn arn_region(arn: &str) -> Option<&str> {
    let mut segments = arn.splitn(6, ':');
    let scheme = segments.next()?;
    let partition = segments.next()?;
    let service = segments.next()?;
    let region = segments.next()?;
    (scheme == ARN_SCHEME
        && is_partition(partition)
        && service == super::SERVICE_ARN_NAMESPACE
        && is_region_name(region))
    .then_some(region)
}

/// The RESOURCE segment of `arn` — everything after the account — when the five segments
/// ahead of it are the ones every ARN of this service carries: `arn`, a partition of the AWS
/// partitions, this service, a region token ([`is_region_name`]) and a 12-digit account.
/// `None` for anything else, whose resource segment names nothing.
///
/// Split into exactly six, so a resource segment that carries `:` of its own — a consumer's
/// ARN ends in `:<registration instant>` — keeps it.
fn kinesis_arn_resource(arn: &str) -> Option<&str> {
    let mut segments = arn.splitn(ARN_COMPONENTS, ':');
    let scheme = segments.next()?;
    let partition = segments.next()?;
    let service = segments.next()?;
    let region = segments.next()?;
    let account = segments.next()?;
    let resource = segments.next()?;
    (scheme == ARN_SCHEME
        && is_partition(partition)
        && service == super::SERVICE_ARN_NAMESPACE
        && is_region_name(region)
        && is_account_id(account))
        .then_some(resource)
}

/// Whether `partition` names an AWS partition: `aws`, and the partitions whose names extend
/// it (`aws-cn`, `aws-us-gov`), which is the `aws.*` the modelled patterns admit — read as a
/// token, so a partition segment carrying a separator of another segment names none.
fn is_partition(partition: &str) -> bool {
    partition.starts_with(PARTITION_PREFIX)
        && partition
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// Whether `account` is shaped like an AWS account id: the `\d{12}` every ARN member's
/// modelled pattern carries in that position. The id's VALUE is not judged here — an ARN of
/// another account is a resource this account does not hold, which is a lookup miss and not a
/// malformed identifier.
fn is_account_id(account: &str) -> bool {
    account.len() == ACCOUNT_ID_DIGITS && account.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether `name` is shaped like the name of a resource of this service: the charset
/// `^[a-zA-Z0-9_.-]+$` that `ChannelName`, `StreamName`, `ConsumerName` and `QueueName` are all
/// modelled with ([`is_resource_name_character`]), which admits no separator of an ARN — so a
/// resource segment carrying an extra path segment, a `:` or a space is no resource of this
/// service — inside the length those members are modelled with ([`MAX_RESOURCE_NAME_LENGTH`]),
/// which an ARN padded out to the ARN member's own far larger `@length` breaks.
fn is_resource_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_RESOURCE_NAME_LENGTH
        && name.chars().all(is_resource_name_character)
}

/// Whether `character` is one the NAME of a resource of this service is written with: the
/// charset `[a-zA-Z0-9_.-]` every name member of this model declares
/// (`smithy_query(query="shape",shape="ChannelName,StreamName,ConsumerName,QueueName")`).
///
/// `pub` because the CHARSET and the LENGTH are separate requirements on a name, and the layer
/// that holds a submitted ARN to the charset alone reads it here
/// ([`crate::service`]) rather than spelling the same class again.
pub fn is_resource_name_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | '-')
}

/// How a HANDLER of the queue record surface refuses a `QueueARN` it cannot address a queue of
/// this request by: the parameter the value arrived in and the part of the queue ARN grammar it
/// breaks ([`queue_arn_reason`]) — and `None` for an ARN this request can resolve a queue
/// by, which is resolved against the store instead.
///
/// A handler knows the region the request was signed for, so it states the one part of the
/// grammar that is about the REQUEST rather than about the value alone: the ARN has to name the
/// region the request reached.
///
/// Whether the sentence reproduces the submitted ARN is the CLAUSE's and not the layer's
/// ([`QueueArnDefect`]), so one defect reads alike whichever layer states it
/// ([`queue_arn_value_refusal`]).
pub fn queue_arn_form_refusal(request_region: &str, arn: &str) -> Option<String> {
    Some(queue_arn_reason(Some(request_region), arn)?.refusal(arn))
}

/// How the request BOUNDARY refuses a `QueueARN` the member's own `@pattern` excludes, on an
/// operation whose own layer names this grammar: the parameter the value arrived in and the
/// FIRST part of the queue ARN grammar it breaks ([`queue_arn_reason`]).
///
/// `None` only for a value that breaks no part of the grammar at all, which is one a queue can be
/// resolved by somewhere and is left to the handler that knows the region the request reached.
///
/// The same grammar the HANDLER reads ([`queue_arn_form_refusal`]), less the one requirement that
/// is about the REQUEST rather than the value alone: this layer holds the violations the
/// framework's walk found and not the region the request was signed for, so an ARN naming another
/// region is left to the handler, which knows it. The sentence a clause earns is that clause's own
/// ([`QueueArnDefect`]) and not this layer's, so one defect reads alike whichever of the two layers
/// the member's published expression happens to send it to.
pub fn queue_arn_value_refusal(arn: &str) -> Option<String> {
    Some(queue_arn_reason(None, arn)?.refusal(arn))
}

/// A part of the queue ARN grammar a submitted `QueueARN` breaks, and the form the sentence
/// stating it takes.
///
/// A refusal of this parameter is recorded in TWO forms — one reproducing the submitted value
/// between "Value" and "for parameter"
/// (`service_common::validation_message::parameter_value_refusal`), one stating the same sentence
/// without it (`…::withheld_parameter_value_refusal`) — and which form a refusal takes is a fact
/// of the VALUE rather than of the operation, the layer or the request: a clause faulting the
/// queue NAME the ARN carries, the one part of the value the caller supplied as a name of a
/// resource, reproduces the ARN as submitted, so a caller that sent several identifiers reads
/// which one it was; a clause faulting the ARN's STRUCTURE — a segment of the grammar that is
/// absent, or that carries something no queue ARN of this service carries — names the parameter
/// and the requirement alone, because the fault is that the value could not be read as an
/// identifier at all and no segment of it is the thing to quote. A name PAST the length a name
/// of this service may be ([`MAX_RESOURCE_NAME_LENGTH`]) is the second case rather than the
/// first: the value is longer than any identifier this service could hold, so there is no name
/// in it to quote back, and the recorded refusals of such a value state the sentence without
/// one — exactly as the sibling clause for a value past the member's own `@length` does.
struct QueueArnDefect {
    /// The clause naming the part of the grammar the value broke.
    clause: String,
    /// Whether the sentence reproduces the submitted value.
    quotes_value: bool,
}

impl QueueArnDefect {
    /// A defect of the ARN's STRUCTURE: the sentence names the parameter and the requirement,
    /// with the submitted value withheld.
    fn structural(clause: impl Into<String>) -> Self {
        Self {
            clause: clause.into(),
            quotes_value: false,
        }
    }

    /// A defect of the queue NAME the ARN carries: the sentence reproduces the submitted value.
    fn in_the_queue_name(clause: impl Into<String>) -> Self {
        Self {
            clause: clause.into(),
            quotes_value: true,
        }
    }

    /// The same clause as [`Self::in_the_queue_name`] over a name past the length a name of
    /// this service may be, which the sentence states with the submitted value WITHHELD: a
    /// value that long carries no name this service could hold, so none of it is quoted back.
    fn past_the_queue_name_length(clause: impl Into<String>) -> Self {
        Self::structural(clause)
    }

    /// The sentence this defect is stated in for the submitted `arn`.
    fn refusal(&self, arn: &str) -> String {
        if self.quotes_value {
            ::service_common::validation_message::parameter_value_refusal(
                QUEUE_ARN_PARAMETER,
                arn,
                &self.clause,
            )
        } else {
            ::service_common::validation_message::withheld_parameter_value_refusal(
                QUEUE_ARN_PARAMETER,
                &self.clause,
            )
        }
    }
}

/// The parameter a queue operation addresses its queue by, as the API spells it — the model's
/// own member name (`QueueARN`), which is how a sentence naming a parameter names it rather
/// than the lowerCamel a constraint clause's path carries. `pub` because the layer that states
/// this refusal at the request BOUNDARY recognises the member by it too ([`crate::service`]), so
/// the name lives in one place.
pub const QUEUE_ARN_PARAMETER: &str = "QueueARN";

/// The reason the `QueueARN` `arn` is refused as an identifier this request cannot address a
/// queue by, or `None` when it is one a queue can be resolved by.
///
/// The OTHER rendering of an ARN this service refuses on its form, beside
/// [`arn_format_invalid_message`]: where the operation the ARN arrived at declares no validation
/// error of its own, the refusal names the PARAMETER and the part of the grammar the value broke
/// ([`queue_arn_form_refusal`]).
///
/// The value is read as an IDENTIFIER first and as this request's queue second. Its segments are
/// read from the left and the FIRST part of the grammar that is wrong is the one stated, so one
/// sentence answers one defect however many a value carries; the grammar is the same one
/// [`kinesis_arn_resource`] reads — `arn`, a partition, this service, a region token, a 12-digit
/// account, and `queue/<name>` with the name inside the charset and the length a name of this
/// service is modelled with — so what resolves a queue and what this admits cannot drift apart.
///
/// `request_region` adds the one requirement that is about the REQUEST rather than about the value
/// alone: a queue "is scoped to the Amazon Web Services account and Region used by the request"
/// (`CreateQueueInput$QueueName`), so an ARN naming another region addresses no queue this request
/// could reach, and is refused for that region rather than resolved. It is held to once the value
/// reads as a queue ARN — every structural segment present — and BEFORE the queue NAME that ARN
/// carries is read, because such a value addresses no queue of this request whatever name it
/// carries: a cross-region identifier is answered for its region and not for its name. `None` is
/// the reading of a layer that does not HOLD the region the request was signed for
/// ([`queue_arn_value_refusal`]): every other part of the grammar is about the value alone and is
/// read the same way there.
///
/// Each clause carries the form its sentence takes ([`QueueArnDefect`]): the clause that faults
/// the queue NAME the ARN carries reproduces the submitted value, every clause that faults a
/// segment of the ARN's structure withholds it, and so does that name clause over a value whose
/// name is past the length a name of this service may be.
fn queue_arn_reason(request_region: Option<&str>, arn: &str) -> Option<QueueArnDefect> {
    let mut segments = arn.splitn(ARN_COMPONENTS, ':');
    let (
        Some(scheme),
        Some(partition),
        Some(service),
        Some(region),
        Some(account),
        Some(resource),
    ) = (
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
    )
    else {
        return Some(QueueArnDefect::structural(arn_components_reason()));
    };
    if scheme != ARN_SCHEME || !is_partition(partition) {
        return Some(QueueArnDefect::structural(NOT_A_QUEUE_ARN_REASON));
    }
    if service != super::SERVICE_ARN_NAMESPACE {
        return Some(QueueArnDefect::structural(service_reason()));
    }
    if region.is_empty() {
        return Some(QueueArnDefect::structural(MISSING_REGION_REASON));
    }
    if !is_account_id(account) {
        return Some(QueueArnDefect::structural(ACCOUNT_ID_REASON));
    }
    let Some((resource_type, name)) = resource.split_once('/') else {
        return Some(QueueArnDefect::structural(QUEUE_RESOURCE_REASON));
    };
    if resource_type != QUEUE_RESOURCE_TYPE {
        return Some(QueueArnDefect::structural(QUEUE_RESOURCE_REASON));
    }
    if name.is_empty() {
        return Some(QueueArnDefect::structural(MISSING_QUEUE_NAME_REASON));
    }
    // The one requirement about the REQUEST, held to once the value reads as a queue ARN
    // STRUCTURALLY — `arn`, a partition, this service, a region segment, a 12-digit account and a
    // `queue/<identifier>` resource all present — and BEFORE the identifier that resource carries is
    // judged, which is the order the ARN itself writes the two in: an ARN naming another region
    // addresses no queue this request could reach whatever identifier it carries, so the region is
    // the requirement such a value is answered for and the name's own charset and length are the
    // last requirements read (RECORDED).
    if let Some(request_region) = request_region.filter(|request_region| region != *request_region)
    {
        return Some(QueueArnDefect::structural(region_reason(request_region)));
    }
    // The charset and the length a name is modelled with are ONE requirement on the name, so
    // both are stated in the same clause — but a name past the length is a value too long to
    // carry a name at all, so its sentence withholds it ([`QueueArnDefect`]).
    if name.len() > MAX_RESOURCE_NAME_LENGTH {
        return Some(QueueArnDefect::past_the_queue_name_length(
            QUEUE_NAME_CHARACTERS_REASON,
        ));
    }
    if !is_resource_name(name) {
        return Some(QueueArnDefect::in_the_queue_name(
            QUEUE_NAME_CHARACTERS_REASON,
        ));
    }
    None
}

/// The clause a queue ARN naming a region other than the one the request was signed for is
/// refused with: the region it had to name, which is the one this request reached.
fn region_reason(request_region: &str) -> String {
    format!("region must be '{request_region}'.")
}

/// The clause a queue ARN whose service segment is not this service's is refused with: the service
/// every ARN this service resolves a resource by carries ([`super::SERVICE_ARN_NAMESPACE`], the
/// `kinesis` every ARN member's modelled pattern spells in that position), stated as the
/// requirement it is.
fn service_reason() -> String {
    format!("service must be '{}'.", super::SERVICE_ARN_NAMESPACE)
}

/// How many colon-separated components an ARN carries at least:
/// `arn:<partition>:<service>:<region>:<account>:<resource>`, the resource keeping every further
/// separator of its own.
const ARN_COMPONENTS: usize = 6;

/// The clause a value carrying too few colon-separated components to be read as an ARN at all is
/// refused with: how many an ARN carries ([`ARN_COMPONENTS`]), because a value carrying fewer names
/// no segment there is a requirement to state about.
fn arn_components_reason() -> String {
    format!("expected at least {ARN_COMPONENTS} colon-separated components.")
}

/// The clause a queue ARN carrying no region at all is refused with: the segment the grammar
/// requires is simply not there, which is the one thing about a region this refusal states.
const MISSING_REGION_REASON: &str = "missing region.";

/// The clause a queue ARN whose account segment is not an account id is refused with: the
/// `\d{12}` every ARN member's modelled pattern carries in that position
/// ([`ACCOUNT_ID_DIGITS`]), stated as the requirement it is.
const ACCOUNT_ID_REASON: &str = "account ID must be 12 digits.";

/// The clause a queue ARN whose name segment is no name of this service is refused with: the
/// charset and the length a name is modelled with are ONE requirement on the name
/// ([`is_resource_name`]), so a name carrying a character no name may and one padded past the
/// length a name may be are refused alike.
const QUEUE_NAME_CHARACTERS_REASON: &str = "queue name contains invalid characters.";

/// The clause a queue ARN whose resource segment is not a queue's is refused with: a queue is
/// addressed by the resource `queue/<queue id>`, so a resource of another kind and one carrying
/// no type at all break the same requirement.
const QUEUE_RESOURCE_REASON: &str = "resource must start with 'queue/'.";

/// The clause a queue ARN whose resource segment names no queue at all is refused with.
const MISSING_QUEUE_NAME_REASON: &str = "missing queue name.";

/// The clause a value whose scheme or partition is no ARN's is refused with, where no one segment
/// of the grammar is the thing to name.
const NOT_A_QUEUE_ARN_REASON: &str = "invalid ARN.";

/// The scheme every ARN begins with.
const ARN_SCHEME: &str = "arn";

/// Whether `resource` is the resource segment of a CONSUMER's ARN: its stream's resource
/// segment continued with the consumer's own —
/// `stream/<stream name>/consumer/<consumer name>:<registration instant>`, which
/// [`super::consumer_arn`] builds and which carries the registration instant in whole seconds
/// since the epoch, because "consumer ARNs contain the creation timestamp"
/// (`Consumer$ConsumerARN`).
fn consumer_resource_is_well_formed(resource: &str) -> bool {
    let Some((stream_type, stream_rest)) = resource.split_once('/') else {
        return false;
    };
    let Some((stream_name, consumer_rest)) = stream_rest.split_once('/') else {
        return false;
    };
    let Some((consumer_type, registration)) = consumer_rest.split_once('/') else {
        return false;
    };
    let Some((consumer_name, created_at)) = registration.split_once(':') else {
        return false;
    };
    stream_type == STREAM_RESOURCE_TYPE
        && consumer_type == CONSUMER_RESOURCE_TYPE
        && is_resource_name(stream_name)
        && is_resource_name(consumer_name)
        && !created_at.is_empty()
        && created_at.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A well-formed channel ARN of this emulator's account, which is what every malformed row
    /// below is a variation of.
    fn channel_arn() -> String {
        super::super::channel_arn("us-west-2", "a-channel")
    }

    /// A well-formed consumer ARN of this emulator's account: a stream's ARN continued with
    /// the consumer segment.
    fn consumer_arn() -> String {
        format!(
            "{}/consumer/a-consumer:1700000000",
            super::super::stream_arn("us-west-2", "a-stream")
        )
    }

    #[test]
    fn only_a_well_formed_channel_arn_resolves_a_channel() {
        let held = channel_arn();
        // The rows differ along which part of the grammar the identifier breaks: the resource
        // path, the resource type, the name's charset, each fixed segment, and the account and
        // region tokens — and the first row is the ARN this service itself builds.
        let cases: [(&str, String, bool); 14] = [
            ("the ARN this service builds", held.clone(), true),
            (
                "a name at the modelled maximum",
                super::super::channel_arn("us-west-2", &"a".repeat(128)),
                true,
            ),
            (
                "a name one past the modelled maximum",
                super::super::channel_arn("us-west-2", &"a".repeat(129)),
                false,
            ),
            ("another partition", held.replacen("arn:aws:", "arn:aws-cn:", 1), true),
            ("another account", held.replacen("000000000000", "123456789012", 1), true),
            ("an extra path segment", format!("{held}/x"), false),
            ("an empty name", held.replacen("a-channel", "", 1), false),
            ("a name carrying a separator", held.replacen("a-channel", "a channel", 1), false),
            ("a stream resource", super::super::stream_arn("us-west-2", "a-stream"), false),
            ("no resource type at all", held.replacen("channel/", "", 1), false),
            ("an account that is not 12 digits", held.replacen("000000000000", "0000000000000", 1), false),
            ("an account that is not digits", held.replacen("000000000000", "00000000000x", 1), false),
            ("another service", held.replacen(":kinesis:", ":firehose:", 1), false),
            ("no region token", held.replacen(":us-west-2:", "::", 1), false),
        ];
        for (case, arn, resolves) in cases {
            let refusal = channel_arn_format_refusal(&arn);
            let expected =
                (!resolves).then(|| "The format of the channel ARN is invalid.".to_string());
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }

    #[test]
    fn only_a_well_formed_consumer_arn_resolves_a_consumer() {
        let held = consumer_arn();
        let stream = super::super::stream_arn("us-west-2", "a-stream");
        // The rows differ along which part of the consumer grammar the identifier breaks: the
        // registration instant, each resource segment, the names' charset, and the ARN
        // segments ahead of them.
        let cases: [(&str, String, bool); 12] = [
            ("the ARN this service builds", held.clone(), true),
            (
                "a consumer name one past the modelled maximum",
                format!("{stream}/consumer/{}:1700000000", "a".repeat(129)),
                false,
            ),
            (
                "a consumer name at the modelled maximum",
                format!("{stream}/consumer/{}:1700000000", "a".repeat(128)),
                true,
            ),
            ("no registration instant", format!("{stream}/consumer/a-consumer"), false),
            (
                "a registration instant that is not digits",
                format!("{stream}/consumer/a-consumer:later"),
                false,
            ),
            ("the stream's ARN alone", stream.clone(), false),
            (
                "an extra segment ahead of the stream",
                held.replacen(":stream/", ":x/stream/", 1),
                false,
            ),
            (
                "a consumer name carrying a separator",
                format!("{stream}/consumer/a/consumer:1700000000"),
                false,
            ),
            ("a channel resource", super::super::channel_arn("us-west-2", "a-channel"), false),
            ("no ARN at all", "a".repeat(64), false),
            (
                "an account that is not 12 digits",
                held.replacen("000000000000", "0000000000000", 1),
                false,
            ),
            ("another partition", held.replacen("arn:aws:", "arn:aws-us-gov:", 1), true),
        ];
        for (case, arn, resolves) in cases {
            let refusal = consumer_arn_format_refusal(&arn);
            let expected =
                (!resolves).then(|| "The format of the consumer ARN is invalid.".to_string());
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }

    /// A `StreamARN` resolves a stream only when it is a well-formed ARN of a STREAM, and is
    /// refused by its FORMAT otherwise — whatever the member's own `@length` of 1..2048 and its
    /// `^arn:aws.*:kinesis:.*:\d{12}:stream/\S+$` admit.
    #[test]
    fn only_a_well_formed_stream_arn_resolves_a_stream() {
        let held = super::super::stream_arn("us-west-2", "a-stream");
        // The rows differ along which part of the grammar the identifier breaks: the name's
        // length, its charset, the resource path, the resource type, and each fixed segment
        // ahead of them — and the first row is the ARN this service itself builds.
        let cases: [(&str, String, bool); 13] = [
            ("the ARN this service builds", held.clone(), true),
            ("another partition", held.replacen("arn:aws:", "arn:aws-cn:", 1), true),
            ("another account", held.replacen("000000000000", "123456789012", 1), true),
            (
                "a name at the modelled maximum",
                super::super::stream_arn("us-west-2", &"s".repeat(128)),
                true,
            ),
            (
                "a name one past the modelled maximum",
                super::super::stream_arn("us-west-2", &"s".repeat(129)),
                false,
            ),
            (
                // The recorded case: an ARN padded out to the member's own `@length` of 2048.
                "a name padded to the member's own maximum",
                super::super::stream_arn("us-west-2", &"s".repeat(2048)),
                false,
            ),
            ("an extra path segment", format!("{held}/x"), false),
            ("an empty name", held.replacen("a-stream", "", 1), false),
            ("a name carrying a separator", held.replacen("a-stream", "a stream", 1), false),
            (
                "a consumer of the stream",
                format!("{held}/consumer/a-consumer:1700000000"),
                false,
            ),
            ("a channel resource", super::super::channel_arn("us-west-2", "a-channel"), false),
            ("another service", held.replacen(":kinesis:", ":firehose:", 1), false),
            ("no ARN at all", "a-stream".to_string(), false),
        ];
        for (case, arn, resolves) in cases {
            let refusal = stream_arn_format_refusal(&arn);
            let expected =
                (!resolves).then(|| "The format of the stream ARN is invalid.".to_string());
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }

    /// A `ResourceARN` resolves a resource only when it is a well-formed ARN of one of the
    /// kinds this service holds — a stream, a channel, a queue or a consumer — and is refused
    /// by its FORMAT otherwise, whatever the member's own `@length` and `@pattern` admit.
    #[test]
    fn only_a_well_formed_resource_arn_resolves_a_resource() {
        let stream = super::super::stream_arn("us-west-2", "a-stream");
        let channel = super::super::channel_arn("us-west-2", "a-channel");
        let queue = super::super::queue_arn(
            "us-west-2",
            "a-queue",
            ::std::time::SystemTime::UNIX_EPOCH,
        );
        // The rows differ along which kind the ARN names and which part of the grammar a
        // malformed one breaks: the name's length, its charset, the resource path, the
        // resource type and the segments ahead of them.
        let cases: [(&str, String, bool); 12] = [
            ("a stream", stream.clone(), true),
            ("a channel", channel.clone(), true),
            ("a queue", queue.clone(), true),
            (
                "a consumer of a stream",
                format!("{stream}/consumer/a-consumer:1700000000"),
                true,
            ),
            (
                "a stream name at the modelled maximum",
                super::super::stream_arn("us-west-2", &"q".repeat(128)),
                true,
            ),
            (
                // The recorded case: an ARN padded out to the member's own `@length` of 2048,
                // whose stream segment is longer than a stream name may be.
                "a stream name one past the modelled maximum",
                super::super::stream_arn("us-west-2", &"q".repeat(129)),
                false,
            ),
            (
                "a stream name padded to the member's own maximum",
                super::super::stream_arn("us-west-2", &"q".repeat(2048)),
                false,
            ),
            ("an extra path segment", format!("{stream}/x"), false),
            ("an empty name", stream.replacen("a-stream", "", 1), false),
            (
                "a name carrying a separator",
                stream.replacen("a-stream", "a stream", 1),
                false,
            ),
            (
                "a resource type this service does not hold",
                stream.replacen(":stream/", ":shard/", 1),
                false,
            ),
            ("another service", stream.replacen(":kinesis:", ":firehose:", 1), false),
        ];
        for (case, arn, resolves) in cases {
            let refusal = resource_arn_format_refusal(&arn);
            let expected =
                (!resolves).then(|| "The format of the resource ARN is invalid.".to_string());
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }

    /// A `QueueARN` the member's own expression ADMITS and no queue can be resolved by is refused
    /// by the part of the grammar it breaks: the sentence names the parameter the value arrived in
    /// and the clause it broke, and it reproduces the submitted value for the clause that faults
    /// the queue NAME the ARN carries — the part of the value the caller supplied as a name — and
    /// withholds it for every clause that faults a segment of the ARN's structure, where the value
    /// could not be read as an identifier at all.
    ///
    /// The rows span the grammar rather than the one defect a report cited: the fixed segments
    /// every ARN carries, the service, the account id, the resource type, and the queue name's own
    /// charset and length, with the ARN this service itself builds as the row that breaks nothing.
    #[test]
    fn a_queue_arn_is_refused_by_the_part_of_the_grammar_it_breaks() {
        let held = super::super::queue_arn(
            "us-west-2",
            "a-queue",
            ::std::time::SystemTime::UNIX_EPOCH,
        );
        let cases: [(&str, String, Option<&str>); 17] = [
            ("the ARN this service builds", held.clone(), None),
            (
                "another partition",
                held.replacen("arn:aws:", "arn:aws-cn:", 1),
                None,
            ),
            (
                "another account",
                held.replacen("000000000000", "123456789012", 1),
                None,
            ),
            (
                "no ARN at all",
                "a-queue".to_string(),
                Some("expected at least 6 colon-separated components."),
            ),
            (
                "an ARN missing a component",
                held.replacen(":queue/", "/", 1),
                Some("expected at least 6 colon-separated components."),
            ),
            (
                "a scheme that is no ARN's",
                format!("x{held}"),
                Some("invalid ARN."),
            ),
            (
                "a partition that is no AWS partition",
                held.replacen("arn:aws:", "arn:gcp:", 1),
                Some("invalid ARN."),
            ),
            (
                "another service",
                held.replacen(":kinesis:", ":firehose:", 1),
                Some("service must be 'kinesis'."),
            ),
            (
                "a stream resource",
                super::super::stream_arn("us-west-2", "a-stream"),
                Some("resource must start with 'queue/'."),
            ),
            (
                "no resource type at all",
                held.replacen("queue/", "", 1),
                Some("resource must start with 'queue/'."),
            ),
            (
                "no region at all",
                held.replacen(":us-west-2:", "::", 1),
                Some("missing region."),
            ),
            (
                "an account of thirteen digits",
                held.replacen("000000000000", "0000000000000", 1),
                Some("account ID must be 12 digits."),
            ),
            (
                "an account that is not digits",
                held.replacen("000000000000", "00000000000x", 1),
                Some("account ID must be 12 digits."),
            ),
            (
                "an empty queue name",
                format!(
                    "arn:aws:kinesis:us-west-2:{}:queue/",
                    ::engine::emulator_account_id()
                ),
                Some("missing queue name."),
            ),
            (
                "an extra path segment",
                format!("{held}/extra"),
                Some("queue name contains invalid characters."),
            ),
            (
                "a queue name carrying a separator",
                format!(
                    "arn:aws:kinesis:us-west-2:{}:queue/a queue",
                    ::engine::emulator_account_id()
                ),
                Some("queue name contains invalid characters."),
            ),
            (
                // What an ARN padded out to the member's own `@length` of 2048 carries: a name
                // past the length a name may be, which breaks the same requirement on the name
                // and so earns the same clause — stated without the submitted value, which
                // carries no name of this service to quote back (RECORDED).
                "a queue name padded past the length a name may be",
                format!(
                    "arn:aws:kinesis:us-west-2:{}:queue/{}",
                    ::engine::emulator_account_id(),
                    "q".repeat(2048)
                ),
                Some("queue name contains invalid characters."),
            ),
        ];
        for (case, arn, reason) in cases {
            let refusal = queue_arn_form_refusal("us-west-2", &arn);
            // The queue-name clause reproduces the submitted value, except over a name past the
            // length a name of this service may be, which it withholds.
            let quotes_value = reason == Some("queue name contains invalid characters.")
                && case != "a queue name padded past the length a name may be";
            let expected = reason.map(|reason| {
                if quotes_value {
                    // The clause that faults the queue NAME the ARN carries, which the
                    // sentence reproduces the submitted value for.
                    format!("Value {arn} for parameter QueueARN is invalid. Reason: {reason}")
                } else {
                    format!("Value for parameter QueueARN is invalid. Reason: {reason}")
                }
            });
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
            if let Some(refusal) = refusal.as_deref() {
                // A clause that withholds the value quotes no slice of it at all, not merely
                // not the whole of it.
                assert_eq!(
                    refusal.contains(arn.as_str()),
                    quotes_value,
                    "case {case:?}: expected the submitted value {}, got {refusal:?}",
                    if quotes_value {
                        "reproduced"
                    } else {
                        "withheld"
                    }
                );
            }
        }
    }

    /// A `QueueARN` naming a region other than the one the request was signed for addresses no
    /// queue that request could reach, so it is refused for the region it had to name — over
    /// every region a request may be signed for, and whatever else a WELL-FORMED queue ARN
    /// carries. A value whose ARN structure is wrong is answered for the part of the identifier
    /// that is wrong instead, whatever region it names: the region the request reached is a
    /// requirement on the request, held to once the value reads as a queue ARN at all.
    #[test]
    fn a_queue_arn_of_another_region_is_refused_for_the_region_the_request_reached() {
        for request_region in ["us-east-1", "eu-west-3", "ap-southeast-2"] {
            let held = super::super::queue_arn(
                "us-west-2",
                "a-queue",
                ::std::time::SystemTime::UNIX_EPOCH,
            );
            // Each row: a well-formed queue ARN of `us-west-2`, which is another region for every
            // row above.
            let cases: [(&str, String); 4] = [
                ("the ARN this service builds", held.clone()),
                (
                    "another partition",
                    held.replacen("arn:aws:", "arn:aws-cn:", 1),
                ),
                (
                    "another account",
                    held.replacen("000000000000", "123456789012", 1),
                ),
                (
                    "a name at the length a name may be",
                    format!(
                        "arn:aws:kinesis:us-west-2:{}:queue/{}",
                        ::engine::emulator_account_id(),
                        "q".repeat(MAX_RESOURCE_NAME_LENGTH)
                    ),
                ),
            ];
            for (case, arn) in cases {
                let refusal = queue_arn_form_refusal(request_region, &arn);
                let expected = Some(format!(
                    "Value for parameter QueueARN is invalid. Reason: region must be \
                     '{request_region}'."
                ));
                assert_eq!(
                    refusal, expected,
                    "case {request_region}/{case:?}: expected {expected:?}, got {refusal:?}"
                );
                let in_region = queue_arn_form_refusal("us-west-2", &arn);
                assert_ne!(
                    in_region, expected,
                    "case {request_region}/{case:?}: expected no region refusal for an ARN of \
                     the region the request reached, got {in_region:?}"
                );
            }
        }
    }

    /// RULE, the order the requirements are held to in: the segments of the value are read in the
    /// order the ARN writes them, so a value whose ARN STRUCTURE is wrong — a segment ahead of the
    /// resource, or a resource that is no queue's — is answered for that even when it also names
    /// another region, because such a value reads as no queue ARN at all; and once it does read as
    /// one, the REGION it names is held to BEFORE the requirements on the queue NAME it carries,
    /// which the ARN writes after the region: a cross-region identifier addresses no queue of this
    /// request whatever name it carries.
    ///
    /// The rows differ along which part of the value is wrong — the service, the account, the
    /// resource type, the name's charset and the name's length — each carried by an ARN of a
    /// region no request below was signed for.
    #[test]
    fn a_malformed_queue_arn_of_another_region_is_answered_for_the_identifier() {
        let account = ::engine::emulator_account_id();
        let elsewhere = |resource: &str| format!("arn:aws:kinesis:eu-west-3:{account}:{resource}");
        // (case, the value, the clause it earns, whether the sentence quotes the value): the first
        // three rows fault the STRUCTURE of the identifier the value spells, ahead of the region
        // segment or in the resource the ARN writes after it, and are answered for that rather than
        // for the region of the ARN; the last two carry a well-formed queue resource whose NAME is
        // no name of this service, which the region of the ARN is answered ahead of (RECORDED).
        let cases: [(&str, String, &str, bool); 5] = [
            (
                "another service",
                format!("arn:aws:firehose:eu-west-3:{account}:queue/a-queue"),
                "service must be 'kinesis'.",
                false,
            ),
            (
                "an account that is not 12 digits",
                "arn:aws:kinesis:eu-west-3:12345:queue/a-queue".to_string(),
                "account ID must be 12 digits.",
                false,
            ),
            (
                "a resource that is not a queue's",
                elsewhere("stream/a-stream"),
                "resource must start with 'queue/'.",
                false,
            ),
            (
                "a name carrying a separator",
                elsewhere("queue/a-queue/extra"),
                "region must be 'REQUEST REGION'.",
                false,
            ),
            (
                "a name past the length a name may be",
                elsewhere(&format!("queue/{}", "q".repeat(MAX_RESOURCE_NAME_LENGTH + 1))),
                "region must be 'REQUEST REGION'.",
                false,
            ),
        ];
        for (case, arn, reason, quotes_value) in cases {
            for request_region in ["us-east-1", "us-west-2"] {
                let refusal = queue_arn_form_refusal(request_region, &arn);
                // The clause a row names is the one the request's own region fills for the rows the
                // region is answered for.
                let reason = reason.replace("REQUEST REGION", request_region);
                // Whether the sentence reproduces the submitted value is the CLAUSE's: a clause
                // faulting the queue NAME quotes it, while one faulting the ARN's structure — and
                // one about a value too long to carry a name at all — withholds it.
                let expected = Some(if quotes_value {
                    format!("Value {arn} for parameter QueueARN is invalid. Reason: {reason}")
                } else {
                    format!("Value for parameter QueueARN is invalid. Reason: {reason}")
                });
                assert_eq!(
                    refusal, expected,
                    "case {case:?} signed for {request_region}: expected {expected:?}, got \
                     {refusal:?}"
                );
            }
        }
    }

    /// Only a well-formed queue ARN resolves a queue, and every other identifier the member's own
    /// expression admits is refused by its FORMAT in the one sentence this service states for an
    /// identifier of the wrong form — the same reading the channel, stream and resource ARNs get,
    /// so the kinds cannot drift apart.
    ///
    /// The rows span the grammar rather than one defect: the identifier's charset and its length
    /// at the bound and one past it, an extra path segment, the resource type, and each fixed
    /// segment — and the first row is the ARN this service itself mints.
    #[test]
    fn only_a_well_formed_queue_arn_resolves_a_queue() {
        let held = super::super::queue_arn(
            "us-west-2",
            "a-queue",
            ::std::time::SystemTime::UNIX_EPOCH,
        );
        let queue_arn_of = |name: &str| {
            format!(
                "arn:aws:kinesis:us-west-2:{}:queue/{name}",
                ::engine::emulator_account_id()
            )
        };
        let cases: [(&str, String, bool); 13] = [
            ("the ARN this service builds", held.clone(), true),
            ("another partition", held.replacen("arn:aws:", "arn:aws-cn:", 1), true),
            (
                "another account",
                held.replacen("000000000000", "123456789012", 1),
                true,
            ),
            (
                "an identifier at the modelled maximum",
                queue_arn_of(&"q".repeat(MAX_RESOURCE_NAME_LENGTH)),
                true,
            ),
            (
                // The recorded case: an ARN inside the member's own `@length` of 2048 whose queue
                // segment is longer than a name of this service may be.
                "an identifier one past the modelled maximum",
                queue_arn_of(&"q".repeat(MAX_RESOURCE_NAME_LENGTH + 1)),
                false,
            ),
            (
                "an identifier padded to the member's own maximum",
                queue_arn_of(&"q".repeat(2048)),
                false,
            ),
            ("an extra path segment", format!("{held}/extra"), false),
            ("an empty identifier", queue_arn_of(""), false),
            (
                "an identifier carrying a separator",
                queue_arn_of("a queue"),
                false,
            ),
            (
                "a resource type this service addresses by another member",
                super::super::stream_arn("us-west-2", "a-stream"),
                false,
            ),
            ("no resource path at all", held.replacen("queue/", "queue", 1), false),
            ("another service", held.replacen(":kinesis:", ":firehose:", 1), false),
            ("no ARN at all", "a-queue".to_string(), false),
        ];
        for (case, arn, resolves) in cases {
            let refusal = queue_arn_format_refusal(&arn);
            let expected = (!resolves).then(|| "The format of the queue ARN is invalid.".to_string());
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }
}
