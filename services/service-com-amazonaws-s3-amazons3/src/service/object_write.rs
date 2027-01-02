// SPDX-License-Identifier: CC0-1.0

//! What an object WRITE must satisfy about the name and the class it names, before anything
//! is stored: the bytes an object key may carry, the storage classes the bucket it is
//! written into can host, and the query parameters that bucket's endpoint serves at all.
//!
//! Every rule here is the bucket's and the key's rather than one operation's, so every write
//! that names a key or a class — `PutObject`, `CopyObject`, `CreateMultipartUpload` — is
//! judged by the same functions here and answers the same code for the same value.
//!
//! # The order a write's request headers are judged in
//!
//! A write that carries two headers S3 would each refuse earns exactly ONE refusal, and which
//! of them it names is a fixed property of the operation rather than of the request. Recorded
//! behaviour across `PutObject`, `CopyObject`, `CreateMultipartUpload` and `UploadPart` puts
//! the ARGUMENTS the request states in this order:
//!
//! 1. the WEBSITE REDIRECT LOCATION
//!    (`crate::state::website_redirect_location_is_addressable`), then
//! 2. the DIRECTIVES a copy states about what it carries over from the source
//!    (`crate::service::METADATA_DIRECTIVE_HEADER` and its two siblings), then
//! 3. the STORAGE CLASS it names ([`rejected_storage_class`] for a value the member does not
//!    publish, [`storage_class_refusal`] for a published one the bucket cannot host), then
//! 4. the VALUES its CHECKSUM headers carry — the algorithm named for the object
//!    ([`rejected_checksum_algorithm_header`] for a value outside the published set) and the
//!    shape of a declared digest (`crate::state::declared_integrity_shape`) — then
//! 5. the TAG SET it states (`crate::state::inline_tagging_header_is_well_formed`, and the
//!    limits `crate::state::tag_set_from_header` judges the set against), then
//! 6. the canned ACL it asks the object to be stored with
//!    (`crate::service::wire::rejected_canned_acl`), then
//! 7. the ENCRYPTION it asks for ([`asked_encryption`], which judges the method, the members
//!    that qualify an SSE-KMS write and the customer-provided key the request supplies in the
//!    order S3 answers them in), then
//! 8. the checksum TYPE that arrived with no algorithm beside it, which states the
//!    composition of a checksum the write named nothing to compute — the one checksum
//!    statement judged after the encryption rather than with the values above (recorded
//!    response), and one only `CreateMultipartUpload` can make, then
//! 9. the OBJECT LOCK it asks for ([`rejected_object_lock_header`] for a value outside a
//!    published set, `crate::state::requested_object_lock` for the period the members
//!    describe).
//!
//! A multipart INITIATION is the one write that judges the ENCRYPTION (7) ahead of its tag set
//! and canned ACL (5 and 6), with what it states about the VALUE of its checksum TYPE — a
//! value outside the published set ([`rejected_checksum_type_header`]) and a type the algorithm
//! beside it does not admit (`crate::state::settle_multipart_checksum_type`) — between the two:
//! that is what the recorded responses pairing a tag-set header outside its grammar with either
//! of them answer. It judges the ALGORITHM its checksum is computed under (the other half of 4)
//! after that encryption too, because the ownership gate below sits between them. Its statement
//! 8 stays where it is, after both, because what that one reports is a header MISSING rather
//! than a value the request got wrong.
//!
//! Beside the ARGUMENTS comes the one question a write asks of the BUCKET it is addressed to
//! about the ACL it names: whether that bucket's Object Ownership setting admits it
//! ([`disabled_acl_refusal`]). Every write asks it AFTER the encryption it asked for, and all
//! three before anything is stored; where it falls among the statements around that is each
//! write's own, as the rest of this order is — a copy and an initiation ask it before what they
//! say about the object lock (9), an initiation before its checksum ALGORITHM as well (which is
//! what a recorded initiation carrying both answers), and a one-shot write with the rest of what
//! it settles about the ACL it stores.
//!
//! Only after all of them come the statements a write makes about its PAYLOAD and about the
//! state it writes into: the comparison of a declared digest against the bytes received
//! (`crate::state::declared_integrity_digests`) and the evaluation of the preconditions the
//! request carries (`crate::state::unmet_copy_source_precondition`,
//! `crate::state::unmet_write_precondition`) — and, for a copy, the resolution against KMS of
//! the key its destination would be encrypted under (`crate::state::sse_kms::write_key`),
//! which is a fault of the REQUEST and so comes before those preconditions are evaluated
//! (recorded response).
//!
//! Stated here once and followed by each handler in that order, so a client repairing one
//! header at a time is told about the header S3 would name.

use crate::state::{self, Bucket};

/// The code S3 answers a key outside the published byte rules with, and the status it carries
/// (Amazon S3 "Error responses", list of error codes: "KeyTooLongError — Your key is too
/// long", HTTP 400).
pub const KEY_TOO_LONG_CODE: &str = "KeyTooLongError";

/// The code naming the refusal that carries NO error document at all: HTTP 400 with an empty
/// body, which is what S3 answers a request whose URI could not be read as a request in the
/// first place — the rejection happens before the S3 API layer, so there is no `<Code>` for a
/// client to branch on and an SDK reports the STATUS as the code it saw.
///
/// A key carrying a NUL (0x00) byte is that request: no URI can convey the byte, so there is
/// no addressable object for the API to refuse. [`crate::service::wire`] renders a refusal
/// naming this code as the bare status it is.
pub const ERRORLESS_REFUSAL_CODE: &str = "";

/// The status both refusals are answered with.
pub const KEY_REFUSAL_STATUS: u16 = 400;

/// The code S3 answers a storage class the addressed bucket cannot host with, and the
/// sentence that code carries (same published list: "InvalidStorageClass — The storage class
/// you specified is not valid", HTTP 400).
pub const INVALID_STORAGE_CLASS_CODE: &str = "InvalidStorageClass";
/// See [`INVALID_STORAGE_CLASS_CODE`].
pub const INVALID_STORAGE_CLASS_MESSAGE: &str = "The storage class you specified is not valid";
/// See [`INVALID_STORAGE_CLASS_CODE`].
pub const INVALID_STORAGE_CLASS_STATUS: u16 = 400;

/// The `StorageClass` values a GENERAL PURPOSE bucket hosts.
///
/// The model's `StorageClass` enum publishes fifteen values
/// (`smithy_query(query="shape",shape="StorageClass")`), and `PutObjectRequest$StorageClass`
/// states which of them belong to another kind of bucket: "Directory buckets only support
/// `EXPRESS_ONEZONE` (the S3 Express One Zone storage class) in Availability Zones and
/// `ONEZONE_IA` (the S3 One Zone-Infrequent Access storage class) in Dedicated Local Zones"
/// and "Amazon S3 on Outposts only uses the OUTPOSTS Storage Class". So a general purpose
/// bucket hosts every published class but those two — `EXPRESS_ONEZONE`, which is a directory
/// bucket's, and `OUTPOSTS`, which is an S3 on Outposts bucket's.
///
/// HOSTING a class is not permission to WRITE one: a general purpose bucket holds objects in
/// every class here, including the ones only another AWS service places there
/// ([`SERVICE_PLACED_STORAGE_CLASSES`]), which a write may not name.
pub const GENERAL_PURPOSE_STORAGE_CLASSES: &[&str] = &[
    "STANDARD",
    "REDUCED_REDUNDANCY",
    "STANDARD_IA",
    "ONEZONE_IA",
    "INTELLIGENT_TIERING",
    "GLACIER",
    "DEEP_ARCHIVE",
    "GLACIER_IR",
    "SNOW",
    "FSX_OPENZFS",
    "FSX_ONTAP",
    "AWS_BACKUP_WARM",
    "AWS_BACKUP_LOW_COST_WARM",
];

/// The `StorageClass` values a DIRECTORY bucket hosts — the two that same member names for
/// one: `EXPRESS_ONEZONE` in an Availability Zone and `ONEZONE_IA` in a Dedicated Local Zone.
pub const DIRECTORY_BUCKET_STORAGE_CLASSES: &[&str] =
    &[state::EXPRESS_ONEZONE_STORAGE_CLASS, "ONEZONE_IA"];

/// The classes `bucket` can host, by the kind of bucket it is.
pub fn hosted_storage_classes(bucket: &Bucket) -> &'static [&'static str] {
    if bucket.is_directory() {
        DIRECTORY_BUCKET_STORAGE_CLASSES
    } else {
        GENERAL_PURPOSE_STORAGE_CLASSES
    }
}

/// The header a write names the class it asks for in, as `PutObjectRequest$StorageClass`,
/// `CopyObjectRequest$StorageClass` and `CreateMultipartUploadRequest$StorageClass` are each
/// bound (`smithy_query(query="operation",operation="PutObject")` reports
/// `httpHeader: "x-amz-storage-class"`) — the argument a refusal over its value names.
pub const STORAGE_CLASS_HEADER: &str = "x-amz-storage-class";

/// The `StorageClass` values a bucket HOLDS objects in but no client write may NAME: the
/// class is the one the AWS service that owns those objects stores them under, and nothing
/// else puts an object there.
///
/// Each is a published `StorageClass` value (`smithy_query(query="shape",shape="StorageClass")`)
/// whose own storage class description names the service that places it: `SNOW` is the class
/// of objects on a Snow Family device, `FSX_OPENZFS` and `FSX_ONTAP` of objects an Amazon FSx
/// file system holds, and the two `AWS_BACKUP_*` classes of objects AWS Backup wrote into a
/// vault. Membership in the enum is what the output of a read reports, not permission to ask
/// a write for it: S3 refuses a write naming one of these, whatever bucket it addresses, with
/// the argument refusal [`storage_class_refusal`] words.
pub const SERVICE_PLACED_STORAGE_CLASSES: &[&str] = &[
    "SNOW",
    "FSX_OPENZFS",
    "FSX_ONTAP",
    "AWS_BACKUP_WARM",
    "AWS_BACKUP_LOW_COST_WARM",
];

/// The fixed part of the sentence S3 answers a class a write may not name with: the class the
/// request named, then this text (recorded behaviour; the class is the request's own value).
pub const STORAGE_CLASS_NOT_ALLOWED: &str = " is not allowed.";

/// The refusal a write naming `storage_class` into `bucket` is answered with, or `None` for a
/// class that write may ask for (and for a write that names none, which is stored in the
/// bucket's own default).
///
/// Two separate rules, both judged before anything is written, so a refused write leaves
/// whatever the key held exactly as it was:
///
/// * a class no client write may name at all ([`SERVICE_PLACED_STORAGE_CLASSES`]) is a bad
///   ARGUMENT: HTTP 400 `InvalidArgument` whose message is that class followed by
///   [`STORAGE_CLASS_NOT_ALLOWED`], naming the header it arrived in and echoing the value, so
///   a caller reads which class it must stop asking for;
/// * a class that belongs to another KIND of bucket than the one addressed — `EXPRESS_ONEZONE`
///   and `OUTPOSTS` against a general purpose bucket, and everything but a directory bucket's
///   two against one of those — would store the object under a class the bucket cannot host,
///   which every later read, lifecycle transition and restore of it would then report. That
///   value is not valid for the request, which is what `InvalidStorageClass` reports
///   ([`invalid_storage_class`], the one envelope that class is answered with).
pub fn storage_class_refusal<E>(
    bucket: &Bucket,
    storage_class: Option<&str>,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    let named = storage_class?;
    if SERVICE_PLACED_STORAGE_CLASSES.contains(&named) {
        return Some(crate::scaffolded::Scaffolded::invalid_argument(
            STORAGE_CLASS_HEADER,
            Some(named),
            format!("{named}{STORAGE_CLASS_NOT_ALLOWED}"),
        ));
    }
    (!hosted_storage_classes(bucket).contains(&named)).then(|| invalid_storage_class(named))
}

/// The refusal S3 answers a write whose `x-amz-storage-class` names a class the request cannot
/// be served under with: [`INVALID_STORAGE_CLASS_CODE`] at [`INVALID_STORAGE_CLASS_STATUS`]
/// with that code's fixed sentence, plus `<StorageClassRequested>` echoing the class the
/// request asked for.
///
/// The member is the only place this class of refusal says WHICH class was rejected, since the
/// sentence names none (recorded response), so it travels with every such refusal: a value
/// outside the set the model publishes for the member ([`rejected_storage_class`] reads it
/// straight from the request's header, because such a value never reaches a deserialized
/// input) and a published value the addressed bucket cannot host are the same answer to the
/// caller — the class it named is not one this request can be served under.
///
/// The ONE place that envelope is built, so every write that names a class refuses it
/// identically.
pub fn invalid_storage_class<E>(requested: &str) -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::unmodeled(
        INVALID_STORAGE_CLASS_CODE,
        INVALID_STORAGE_CLASS_STATUS,
        INVALID_STORAGE_CLASS_MESSAGE,
    )
    .naming(crate::scaffolded::ErrorDetail::StorageClassRequested(
        requested.to_string(),
    ))
}

/// The refusal every write that may encrypt what it stores answers an
/// `x-amz-server-side-encryption` naming a method S3 does not implement with:
/// `InvalidArgument` (400) with the sentence S3 publishes for an unsupported encryption
/// method ([`state::UNSUPPORTED_ENCRYPTION_METHOD_MESSAGE`]), plus the `<ArgumentName>` /
/// `<ArgumentValue>` pair naming the header and the method asked for.
///
/// "Unrecognized or unsupported values won't write a destination object and will receive a
/// 400 Bad Request response" (`CopyObjectRequest$ServerSideEncryption`), so the refusal is
/// made before anything is stored.
///
/// The ONE place that envelope is built, so the three writes that bind the header and the
/// BOUNDARY's own refusal of a value outside the member's published set
/// (`crate::service::published_refusal`) cannot word one refusal two ways.
pub fn unsupported_encryption_method<E>(requested: &str) -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::invalid_argument(
        state::SERVER_SIDE_ENCRYPTION_HEADER,
        Some(requested),
        state::UNSUPPORTED_ENCRYPTION_METHOD_MESSAGE,
    )
}

/// The wire codes S3 answers a request for what IT STATES about an ACL with, as against the
/// ACL that statement names.
///
/// Each of these is about the payload and the headers of the request itself — its document
/// does not validate against the schema the API publishes for an access control policy
/// ("The XML you provided was not well-formed or did not validate against our published
/// schema", `MalformedACLError`), there is no document where one is required ("Request Body is
/// empty", `MissingRequestBodyError`), the request names one ACL in both header forms at once
/// ([`state::BOTH_ACL_FORMS_MESSAGE`]) or carries a body beside an ACL its headers already
/// name ([`state::UNEXPECTED_CONTENT_CODE`]) — so S3 answers it as it reads the request, before
/// it reads anything about the bucket that request addressed. Every other refusal an ACL earns
/// is about WHO it names or what it grants, which is judged against the bucket and so comes
/// after the gate its Object Ownership setting puts on the call ([`is_acl_statement_refusal`]
/// is what the two ACL writes order by).
pub const ACL_STATEMENT_REFUSAL_CODES: &[&str] = &[
    state::MALFORMED_ACL_CODE,
    state::MISSING_REQUEST_BODY_CODE,
    state::INVALID_REQUEST_CODE,
    state::UNEXPECTED_CONTENT_CODE,
];

/// Whether `refusal` is one of [`ACL_STATEMENT_REFUSAL_CODES`] — a statement about what the
/// request itself says, which is answered before the bucket's Object Ownership setting is read.
///
/// ONE reading, so `PutBucketAcl` and `PutObjectAcl` order their refusals identically.
pub fn is_acl_statement_refusal<E: ::smithy_server_runtime::OperationError>(
    refusal: &crate::scaffolded::Scaffolded<E>,
) -> bool {
    use ::smithy_server_runtime::OperationError as _;

    ACL_STATEMENT_REFUSAL_CODES.contains(&refusal.shape_name())
}

/// The refusal the CHECKSUM headers of an object write earn, or `None` when each names a
/// value the operation's own member publishes — step 4 of the order this module's header
/// states, for the two headers whose VALUE SET the model states: the algorithm an object's
/// checksum is to be computed under and the type it is to be composed as.
///
/// The envelope is the boundary's own ([`crate::service::withheld_header_refusal`] builds it
/// from the published table), so only the moment the refusal is made is the handler's.
///
/// A write that judges the two at DIFFERENT moments asks for each half on its own
/// ([`rejected_checksum_algorithm_header`] and [`rejected_checksum_type_header`]).
pub fn rejected_checksum_header<E>(
    parts: &::http::request::Parts,
    input_schema: &::aws_smithy_schema::Schema,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    rejected_checksum_algorithm_header(parts, input_schema)
        .or_else(|| rejected_checksum_type_header(parts, input_schema))
}

/// The refusal the checksum ALGORITHM header of an object write earns for naming a value
/// outside the set its own member publishes, or `None` for a published one — the half of step
/// 4 that is about the algorithm the object's checksum is computed under.
pub fn rejected_checksum_algorithm_header<E>(
    parts: &::http::request::Parts,
    input_schema: &::aws_smithy_schema::Schema,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    crate::service::withheld_header_refusal(
        parts,
        input_schema,
        crate::service::wire::OBJECT_CHECKSUM_ALGORITHM_HEADER,
    )
}

/// The refusal the checksum TYPE header of an object write earns for naming a value outside
/// the set its own member publishes, or `None` for a published one.
///
/// Asked beside the other statement about that VALUE — a type the algorithm beside it does not
/// admit (`crate::state::settle_multipart_checksum_type`) — where the write that binds the
/// member judges them: a multipart initiation answers both after the ENCRYPTION it asks for
/// and before its tag set (recorded responses), while the statement that the ALGORITHM header
/// is missing altogether stays at step 8 of the order this module's header states.
pub fn rejected_checksum_type_header<E>(
    parts: &::http::request::Parts,
    input_schema: &::aws_smithy_schema::Schema,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    crate::service::withheld_header_refusal(
        parts,
        input_schema,
        crate::service::wire::CHECKSUM_TYPE_HEADER,
    )
}

/// The refusal the ENCRYPTION a write asks for earns for naming a method S3 does not
/// implement, or `None` for a published one — step 7 of the order this module's header states.
///
/// "Unrecognized or unsupported values won't write a destination object and will receive a 400
/// Bad Request response" (`CopyObjectRequest$ServerSideEncryption`), in the envelope
/// [`unsupported_encryption_method`] builds — the one the boundary words such a value with too
/// (`crate::service::published_refusal`), so the two cannot disagree. What the handler adds is
/// WHEN: the value is withheld from the codec (`crate::service::wire`) so that a write naming
/// an earlier argument wrong as well is told about that one instead.
pub fn rejected_encryption_method<E>(
    parts: &::http::request::Parts,
    input_schema: &::aws_smithy_schema::Schema,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    let violation = crate::service::wire::unpublished_header_violation(
        parts,
        input_schema,
        state::SERVER_SIDE_ENCRYPTION_HEADER,
    )?;
    Some(unsupported_encryption_method(
        violation.value.as_deref().unwrap_or_default(),
    ))
}

/// The refusal the OBJECT LOCK headers of a write earn for naming a mode or a hold S3 does not
/// publish, or for carrying a retain-until date that is no date at all
/// ([`unreadable_retain_until_date`]) — `None` when each states a value its own member can
/// carry. The first half of step 8 of the order this module's header states: the half that is
/// about the VALUE a header carries rather than about the period the pair describes
/// (`crate::state::requested_object_lock` judges that).
pub fn rejected_object_lock_header<E>(
    parts: &::http::request::Parts,
    input_schema: &::aws_smithy_schema::Schema,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    [
        state::OBJECT_LOCK_MODE_HEADER,
        crate::service::wire::OBJECT_LOCK_LEGAL_HOLD_HEADER,
        crate::service::wire::OBJECT_LOCK_EVENT_HOLD_HEADER,
    ]
    .into_iter()
    .find_map(|header| crate::service::withheld_header_refusal(parts, input_schema, header))
    .or_else(|| unreadable_retain_until_date(parts, input_schema))
}

/// The refusal the RETAIN-UNTIL DATE header of a write earns for carrying text that names no
/// instant at all, or `None` for a date the member can read — the other half of the same step,
/// asked after the three headers above because a value outside a published SET is answered
/// before one nothing can read at all (the order the directives and the boolean headers of a
/// write are judged in).
///
/// The member is "the date and time when you want this object's Object Lock to expire"
/// (`PutObjectRequest$ObjectLockRetainUntilDate`), so text that is no date states no expiry:
/// S3 reports it against the HEADER, echoing the text as sent and stating the FORM such a date
/// is written in ([`state::RETAIN_UNTIL_DATE_NOT_ISO_8601_MESSAGE`]). The value is withheld
/// from the codec, whose own report of it names a Rust type under a code no S3 client models
/// (`crate::service::wire::HEADER_VALUES_READ_BY_THE_HANDLER`), and read back here through the
/// very reading that withheld it (`crate::service::wire::unreadable_timestamp_header`), so the
/// three writes that bind the member cannot word one refusal three ways.
pub fn unreadable_retain_until_date<E>(
    parts: &::http::request::Parts,
    input_schema: &::aws_smithy_schema::Schema,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    let value = crate::service::wire::unreadable_timestamp_header(
        parts,
        input_schema,
        state::OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER,
    )?;
    Some(crate::scaffolded::Scaffolded::invalid_argument(
        state::OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER,
        Some(value),
        state::RETAIN_UNTIL_DATE_NOT_ISO_8601_MESSAGE,
    ))
}

/// The refusal a write that names an SSE-KMS-only member beside no SSE-KMS algorithm earns,
/// or `None` for a write whose encryption members belong together.
///
/// "This parameter is allowed if and only if `SSEAlgorithm` is set to `aws:kms` or
/// `aws:kms:dsse`" (`ApplyServerSideEncryptionByDefault$KMSMasterKeyID`): a KMS key id and an
/// encryption context each name a VALUE only SSE-KMS has
/// ([`state::ObjectEncryption::kms_only_member`], which carries why the S3 Bucket Key beside
/// them is IGNORED rather than refused), so one of them without SSE-KMS is a
/// parameter that is not valid for the request — `InvalidArgument` (400), in ONE class
/// whichever member asked for it and whether the write named a non-SSE-KMS algorithm or named
/// none at all: what the caller has to do either way is make `x-amz-server-side-encryption`
/// carry an SSE-KMS value, which is what that class's own fixed sentence states
/// ([`state::KMS_KEY_WITHOUT_ENCRYPTION_HEADER_MESSAGE`], recorded response). The sentence
/// states no value, so the `<ArgumentName>` / `<ArgumentValue>` pair beside it names that
/// header and the algorithm the request supplied for it — nothing for a write that supplied
/// none, there being no value at fault then.
///
/// Judged before anything is stored, and in ONE place, so the three writes that bind those
/// members — `PutObject`, `CopyObject` and `CreateMultipartUpload` — cannot word one refusal
/// three ways.
pub fn kms_only_member_refusal<E>(
    requested: &state::ObjectEncryption,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    if requested.uses_kms() {
        return None;
    }
    requested.kms_only_member()?;
    Some(crate::scaffolded::Scaffolded::invalid_argument(
        state::SERVER_SIDE_ENCRYPTION_HEADER,
        requested.sse_algorithm.as_deref(),
        state::KMS_KEY_WITHOUT_ENCRYPTION_HEADER_MESSAGE,
    ))
}

/// The refusal a request that STATES `x-amz-bypass-governance-retention` on a bucket that has no
/// Object Lock earns, or `None` for a request that states the field nowhere or addresses a bucket
/// that does have Object Lock.
///
/// The field asks the service to lift "governance-mode retention settings" (Amazon S3 User
/// Guide, *S3 Object Lock*) — a retention only a bucket with Object Lock enabled can hold — so on
/// a bucket without it the field names behaviour that bucket has none of. S3 refuses such a
/// request rather than carrying it out with the field ignored: `InvalidArgument` (400) with that
/// condition's own fixed sentence
/// ([`state::BYPASS_GOVERNANCE_RETENTION_WITHOUT_LOCK_MESSAGE`]) and the `<ArgumentName>`
/// naming the field the caller has to drop (recorded response), taken before anything is
/// removed so a refused call leaves every version it named exactly as it was.
///
/// The refusal is about the field being STATED, not about the state it names: the sentence says
/// the field "is only applicable to Object Lock enabled buckets", so what a bucket without Object
/// Lock has no use for is the field itself — and a request stating `false` has the same answer as
/// one stating `true`, while one that states it NOWHERE asks for nothing and is served. (A
/// request whose field is present under a spelling S3 cannot read is refused for that value
/// first, wherever the call binds its boolean headers.)
///
/// ONE place, so every call that binds the field refuses it alike.
pub fn governance_bypass_refusal<E>(
    bucket: &state::Bucket,
    requested: Option<bool>,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    (requested.is_some() && !bucket.object_lock_enabled()).then(|| {
        crate::scaffolded::Scaffolded::invalid_argument(
            state::BYPASS_GOVERNANCE_RETENTION_HEADER,
            None,
            state::BYPASS_GOVERNANCE_RETENTION_WITHOUT_LOCK_MESSAGE,
        )
    })
}

/// What a write STATES about the SERVER-SIDE ENCRYPTION of the object it stores: the members as
/// the request sent them, which [`asked_encryption`] judges whole.
///
/// The four S3-MANAGED members are `PutObject`'s own `ServerSideEncryption`, `SSEKMSKeyId`,
/// `SSEKMSEncryptionContext` and `BucketKeyEnabled`, and the three beside them are the
/// CUSTOMER-provided key's `SSECustomerAlgorithm`, `SSECustomerKey` and `SSECustomerKeyMD5`
/// (`smithy_query(query="operation",operation="PutObject")` reports all seven as `@httpHeader`
/// members of its input, and `CopyObject` and `CreateMultipartUpload` bind the same set).
#[derive(Debug, Clone, Copy, Default)]
pub struct StatedEncryption<'a> {
    /// The algorithm the write asks the object to be encrypted under, as the codec took it — a
    /// value the member does not publish is withheld from the codec and read back off the request
    /// instead ([`stated_encryption_method`], which [`asked_encryption`] asks for both).
    pub algorithm: Option<&'a str>,
    /// The KMS key an SSE-KMS write names.
    pub kms_key_id: Option<&'a str>,
    /// The additional encryption context that key's data key is to be bound to.
    pub encryption_context: Option<&'a str>,
    /// Whether the write asks for an S3 Bucket Key.
    pub bucket_key_enabled: Option<bool>,
    /// The algorithm a write supplying its OWN key names it for.
    pub customer_algorithm: Option<&'a str>,
    /// That key itself.
    pub customer_key: Option<&'a str>,
    /// The client's own digest of it.
    pub customer_key_md5: Option<&'a str>,
}

impl<'a> StatedEncryption<'a> {
    /// These members as the request STATED them: one sent with NO VALUE states nothing at all,
    /// so it is neither stored nor refused — the reading every encryption header of this service
    /// is given (`state::unsupported_read_encryption_header` gives a read's the same one, and
    /// `state::requested_customer_key` the three SSE-C members), and the one that keeps a write
    /// naming an empty key id from being refused for a key it never asked for (recorded
    /// behaviour: such a write is SERVED, under the encryption its bucket settles).
    #[must_use]
    fn stated(self) -> Self {
        fn stated(member: Option<&str>) -> Option<&str> {
            member.map(str::trim).filter(|value| !value.is_empty())
        }
        Self {
            algorithm: stated(self.algorithm),
            kms_key_id: stated(self.kms_key_id),
            encryption_context: stated(self.encryption_context),
            ..self
        }
    }

    /// What the request asks of S3's OWN encryption — the four managed members, read as the
    /// configuration an object stored under them records.
    ///
    /// An S3 Bucket Key asked for beside an algorithm that is not an SSE-KMS one — or beside no
    /// algorithm at all — qualifies nothing the request named, so it is not part of what the
    /// write asked for (`state::ObjectEncryption::ignoring_an_unqualified_bucket_key`): such a
    /// write is served under the encryption it did name, or under the bucket's default where it
    /// named none, and records no bucket key of its own.
    #[must_use]
    pub fn managed_encryption(self) -> state::ObjectEncryption {
        let stated = self.stated();
        state::ObjectEncryption {
            sse_algorithm: stated.algorithm.map(str::to_string),
            kms_key_id: stated.kms_key_id.map(str::to_string),
            kms_encryption_context: stated.encryption_context.map(str::to_string),
            bucket_key_enabled: stated.bucket_key_enabled,
            ..state::ObjectEncryption::default()
        }
        .ignoring_an_unqualified_bucket_key()
    }
}

/// What a write's encryption members settle once every rule above has held: the
/// customer-provided key it supplied, and the configuration the object would be stored under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskedEncryption {
    /// The key the write supplied itself, `None` for a write that supplied none.
    pub customer_key: Option<state::CustomerKey>,
    /// The encryption the write ASKED for — that key's algorithm and digest for a write
    /// supplying its own, else the S3-managed members it named. A record naming no member at
    /// all is a write that asked for the encryption its bucket's default settles
    /// (`state::ObjectEncryption::names_no_member`).
    pub requested: state::ObjectEncryption,
}

/// The encryption a write asks for, or the refusal S3 answers it with — step 7 of the order
/// this module's header states, judged whole and in ONE place so the three writes that bind
/// these members (`PutObject`, `CopyObject` and `CreateMultipartUpload`) answer the same request
/// alike.
///
/// A request that breaks several of these rules at once earns exactly one refusal, and WHICH is
/// fixed (recorded responses):
///
/// 1. the FORM of the CUSTOMER-PROVIDED key it supplied (`state::supplied_customer_key` holds
///    the order its own three members are judged in) — the secret S3 is asked to encrypt with is
///    answered for before anything the S3-managed members say, so a set supplying no usable key
///    is told so whatever else the request carried;
/// 2. the encryption CONTEXT's own encoding: "a Base64-encoded string holding a UTF-8 encoded
///    JSON of additional encryption context key-value pairs"
///    (`PutObjectRequest$SSEKMSEncryptionContext`) — anything else is a value KMS could never be
///    handed, which is answered for the VALUE before the combination it was sent in;
/// 3. a member only SSE-KMS has, stated without an SSE-KMS algorithm ([`kms_only_member_refusal`]);
/// 4. the VALUES that key's members carry — the integrity check its digest exists for and whether
///    its algorithm is one S3 serves (`state::SuppliedCustomerKey::checked`) — after 3, because a
///    write whose key is missing its digest BESIDE a KMS-only member is told to make the header
///    carry an SSE-KMS value rather than about a digest of its own key (recorded response);
/// 5. and last the algorithm itself, where it names a method S3 does not implement
///    ([`unsupported_encryption_method`]) — after 3, because a request naming such a value
///    BESIDE a KMS-only member is told to make the header carry an SSE-KMS value rather than
///    that the value it sent is unsupported (recorded response).
///
/// What is NOT here is the S3 Bucket Key header carrying a text no BOOLEAN can read: the member
/// is one of these, but WHEN a write that got it wrong is answered for it differs by operation
/// (recorded responses), so each handler asks for that one where its own order puts it
/// (`crate::service::wire::rejected_boolean_header`).
///
/// `parts` and `input_schema` are the request and the operation's own input, from which the
/// value the codec never took is read back: the method as the request SENT it
/// ([`stated_encryption_method`]).
pub fn asked_encryption<E>(
    stated: StatedEncryption<'_>,
    parts: &::http::request::Parts,
    input_schema: &::aws_smithy_schema::Schema,
) -> Result<AskedEncryption, crate::scaffolded::Scaffolded<E>> {
    let method = stated_encryption_method(stated.algorithm, parts, input_schema);
    let stated = StatedEncryption {
        algorithm: method.as_deref(),
        ..stated
    }
    .stated();
    let supplied = state::supplied_customer_key(
        stated.customer_algorithm,
        stated.customer_key,
        stated.customer_key_md5,
        state::ManagedEncryptionAsk {
            algorithm: stated.algorithm,
            kms_key_id: stated.kms_key_id,
        },
    )
    .map_err(crate::scaffolded::Scaffolded::customer_key)?;
    if let Some(value) = state::sse_kms::malformed_encryption_context(stated.encryption_context) {
        return Err(crate::scaffolded::Scaffolded::invalid_argument(
            state::sse_kms::ENCRYPTION_CONTEXT_HEADER,
            Some(value),
            state::sse_kms::ENCRYPTION_CONTEXT_MESSAGE,
        ));
    }
    let managed = stated.managed_encryption();
    if let Some(refusal) = kms_only_member_refusal(&managed) {
        return Err(refusal);
    }
    let customer_key = supplied
        .map(state::SuppliedCustomerKey::checked)
        .transpose()
        .map_err(crate::scaffolded::Scaffolded::customer_key)?;
    if let Some(algorithm) = stated
        .algorithm
        .filter(|algorithm| !crate::ops::types::SERVER_SIDE_ENCRYPTION_VALUES.contains(algorithm))
    {
        return Err(unsupported_encryption_method(algorithm));
    }
    let requested = match &customer_key {
        Some(key) => state::customer_key_encryption(key),
        None => managed,
    };
    Ok(AskedEncryption {
        customer_key,
        requested,
    })
}

/// The encryption method a write STATED, as it sent it: the member the codec took, and the text
/// of the header itself for a value withheld from the codec because the member does not publish
/// it (`crate::service::wire::unpublished_header_violation` is the one place such a value is read
/// back).
///
/// One reading, so the rules above are judged against the value the request sent whether or not
/// it is one the member publishes — and so a write filling the member by no header at all (the
/// browser-form upload, `crate::service::post_object`) states it the same way.
pub fn stated_encryption_method(
    member: Option<&str>,
    parts: &::http::request::Parts,
    input_schema: &::aws_smithy_schema::Schema,
) -> Option<String> {
    member.map(str::to_string).or_else(|| {
        crate::service::wire::unpublished_header_violation(
            parts,
            input_schema,
            state::SERVER_SIDE_ENCRYPTION_HEADER,
        )
        .and_then(|violation| violation.value)
    })
}

/// The refusal a write whose `x-amz-storage-class` is outside the set the model publishes for
/// the member it binds earns, or `None` for a request carrying a published value or no such
/// header at all.
///
/// The judgement the BOUNDARY would otherwise make, made where the refusal can carry S3's own
/// envelope: the boundary's refusal words the constraint the validating walk checked, naming
/// the Smithy member path and the model's value list, where S3 answers its own
/// `InvalidStorageClass` ([`invalid_storage_class`]) naming the class the request asked for —
/// so the value is withheld from the codec and read here from the request's own headers,
/// exactly as the two canned-ACL-shaped headers judged that way are
/// (`crate::service::wire::rejected_canned_acl`). The set comes from the OPERATION's own
/// member, so nothing outside it is ever stored.
pub fn rejected_storage_class<E>(
    parts: &::http::request::Parts,
    input_schema: &::aws_smithy_schema::Schema,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    crate::service::wire::rejected_storage_class(parts, input_schema).map(invalid_storage_class)
}

/// Why the object key `key` is refused, or `None` for a key S3 stores.
///
/// Two published rules about the NAME, both of them about the bytes it is made of:
///
/// * "The name for a key is a sequence of Unicode characters whose UTF-8 encoding is at most
///   1,024 bytes long" (Amazon S3 User Guide, *Creating object key names*) — a longer name is
///   `KeyTooLongError`, the code a client branching on the limit reads;
/// * a NUL (0x00) byte can be conveyed by no request URI, so a key carrying one is not a
///   request the API gets to refuse at all: it is answered with the bare 400 that carries no
///   error document ([`ERRORLESS_REFUSAL_CODE`]).
///
/// Judged before anything is stored, so a refused write leaves whatever the key held exactly
/// as it was.
pub fn key_refusal(key: &str) -> Option<KeyRefusal> {
    if key.contains('\0') {
        return Some(KeyRefusal::Unconveyable);
    }
    (key.len() > state::MAX_OBJECT_KEY_BYTES).then_some(KeyRefusal::TooLong { bytes: key.len() })
}

/// Why a key is refused — and therefore the whole envelope S3 answers it with, since what the
/// document carries differs by the class the refusal belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRefusal {
    /// A key no request URI can convey, which is refused before the API layer and so carries
    /// no error document at all ([`ERRORLESS_REFUSAL_CODE`]).
    Unconveyable,
    /// A key past the published ceiling: [`KEY_TOO_LONG_CODE`], whose document also states the
    /// two numbers its sentence does not — see [`KeyRefusal::detail`].
    TooLong {
        /// How many bytes the key the request named is made of.
        bytes: usize,
    },
}

impl KeyRefusal {
    /// The wire `<Code>` this refusal carries.
    pub fn code(self) -> &'static str {
        match self {
            Self::Unconveyable => ERRORLESS_REFUSAL_CODE,
            Self::TooLong { .. } => KEY_TOO_LONG_CODE,
        }
    }

    /// Its `<Message>`.
    pub fn message(self) -> &'static str {
        match self {
            Self::Unconveyable => "",
            Self::TooLong { .. } => KEY_TOO_LONG_MESSAGE,
        }
    }

    /// The members this class's error document carries BESIDE the sentence, or `None` for a
    /// class whose document carries none.
    ///
    /// A key past the ceiling is refused on its SIZE, and S3's document for that class carries
    /// the `<Size>` / `<MaxSizeAllowed>` pair — the key's own byte count and the ceiling it was
    /// judged against — because the sentence names neither, so the pair is the only place the
    /// refusal says by how much the caller has to shorten the name (recorded response; the same
    /// pair every size-refused value of this service carries,
    /// [`crate::scaffolded::ErrorDetail::Size`]).
    pub fn detail(self) -> Option<crate::scaffolded::ErrorDetail> {
        match self {
            Self::Unconveyable => None,
            Self::TooLong { bytes } => Some(crate::scaffolded::ErrorDetail::Size {
                size: i64::try_from(bytes).unwrap_or(i64::MAX),
                max_size_allowed: i64::try_from(state::MAX_OBJECT_KEY_BYTES).unwrap_or(i64::MAX),
            }),
        }
    }

    /// This refusal on the error channel every object write answers on, whole: the code, the
    /// status and the sentence, plus the members its document carries.
    ///
    /// The ONE place that envelope is built, so every write that names a key — the put, the
    /// copy, the upload initiation and completion, the rename and the browser form — refuses an
    /// unstorable name identically.
    pub fn scaffolded<E>(self) -> crate::scaffolded::Scaffolded<E> {
        let refusal = crate::scaffolded::Scaffolded::unmodeled(
            self.code(),
            KEY_REFUSAL_STATUS,
            self.message(),
        );
        match self.detail() {
            Some(detail) => refusal.naming(detail),
            None => refusal,
        }
    }
}

/// The sentence S3 answers a key past the published ceiling with: fixed text, naming neither
/// the key nor the ceiling (Amazon S3 "Error responses": "KeyTooLongError — Your key is too
/// long").
pub const KEY_TOO_LONG_MESSAGE: &str = "Your key is too long";

/// The refusal a write this emulator can no longer HOLD is answered with: the code S3
/// publishes for a request it is unable to handle ([`state::SERVICE_UNAVAILABLE_CODE`], HTTP
/// 503) carrying that code's own fixed sentence.
///
/// It is NOT a quota refusal, because S3 announces no quota over what is stored: a bucket
/// holds any number of objects, a key any number of versions, and `PutObject` and
/// `UploadPart` model no capacity error at all
/// (`smithy_query(query="operation",operation="PutObject,UploadPart")`). The condition is
/// this PROCESS having no more room for its object store
/// ([`state::MAX_STORED_VERSIONS_TOTAL`], [`state::MAX_RETAINED_BYTES_TOTAL`] — sized far
/// above the traffic the API admits, so no ordinary session meets them), which is a state of
/// the server rather than a fault in the request, and the code S3 publishes for that is the
/// one a client already retries.
///
/// The ONE place that envelope is built, so every write that can meet the guard — a put, a
/// copy, a part upload, a completion, a subresource write and the delete marker of a delete
/// — refuses identically, and nothing is stored when it does.
pub fn store_full<E>() -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::unmodeled(
        state::SERVICE_UNAVAILABLE_CODE,
        state::SERVICE_UNAVAILABLE_STATUS,
        state::SERVICE_UNAVAILABLE_MESSAGE,
    )
}

/// The refusal a READ whose body this process cannot carry is answered with: the same envelope
/// a write it can no longer hold earns ([`store_full`]), for the same reason.
///
/// A stored object is as large as the copies that assembled it say it is — a server-side copy
/// shares the bytes it copies, so what one object REPORTS is bounded by nothing this emulator
/// holds ([`state::StoredBytes`]) — while a response carries its bytes as one buffer in this
/// process's memory. So the bytes one response may carry are bounded by what the whole store
/// may hold ([`state::MAX_RETAINED_BYTES_TOTAL`]), and a read asking for more is answered with
/// the code S3 publishes for a request it is unable to handle rather than by an allocation this
/// process cannot make. It is no quota of the API: S3 serves an object of any size, in as many
/// ranged reads as the client asks for, and so does this — each of them inside the bound.
///
/// The ONE place that envelope is built for a read, so every operation that serves an object's
/// or a part's bytes refuses identically.
pub fn body_too_large_to_serve<E>() -> crate::scaffolded::Scaffolded<E> {
    store_full()
}

/// Whether a response carrying `bytes` is one this process can carry ([`body_too_large_to_serve`]).
pub fn serves_body_of(bytes: usize) -> bool {
    bytes <= state::MAX_RETAINED_BYTES_TOTAL
}

/// The query parameter that addresses the RENAME of an object: `?renameObject`, as the model
/// pins it on the operation's URI (`smithy_query(query="operation",operation="RenameObject")`
/// reports `http {method: "PUT", uri: "/{Bucket}/{Key+}?renameObject"}`).
pub const RENAME_OBJECT_PARAMETER: &str = "renameObject";

/// The query parameters of an object WRITE that S3 serves for DIRECTORY buckets alone.
///
/// `RenameObject` "renames an existing object in a directory bucket that uses the S3 Express
/// One Zone storage class" (its own documentation) and is addressed by the one parameter
/// above, so a general purpose bucket's endpoint implements no functionality for it: where the
/// parameter is all the request carries to ask for the rename, the PARAMETER, not the value in
/// it, is what cannot be served there — which is the 501 `NotImplemented` S3 answers a query
/// parameter it cannot honour with
/// ([`crate::scaffolded::Scaffolded::not_implemented_query_parameter`]), the query-parameter
/// sibling of the refusal a directory-bucket-only HEADER earns
/// ([`DIRECTORY_BUCKET_ONLY_HEADERS`], which is what a request carrying one is refused by
/// instead).
pub const DIRECTORY_BUCKET_ONLY_QUERY_PARAMETERS: [&str; 1] = [RENAME_OBJECT_PARAMETER];

/// The header a rename names its SOURCE in: `x-amz-rename-source`, as the model binds the one
/// member a request has to carry to ask for a rename at all
/// (`smithy_query(query="operation",operation="RenameObject")` reports
/// `RenameSource: {httpHeader: "x-amz-rename-source", required: true}`).
pub const RENAME_SOURCE_HEADER: &str = "x-amz-rename-source";

/// The headers of an object WRITE that S3 serves for DIRECTORY buckets alone.
///
/// A rename is asked for by `x-amz-rename-source`: the `@required` member above is the only
/// one a request cannot leave out and still name a rename, and S3 renames "an existing object
/// in a directory bucket that uses the S3 Express One Zone storage class" (`RenameObject`'s own
/// documentation) — so a general purpose bucket's endpoint implements nothing for that header,
/// whatever else the request carries.
pub const DIRECTORY_BUCKET_ONLY_HEADERS: [&str; 1] = [RENAME_SOURCE_HEADER];

/// The directory-bucket-only header `headers` carries, or `None` when it carries none.
pub fn directory_bucket_only_header(headers: &::http::HeaderMap) -> Option<&'static str> {
    DIRECTORY_BUCKET_ONLY_HEADERS
        .into_iter()
        .find(|header| headers.contains_key(*header))
}

/// The directory-bucket-only query parameter `query` carries, or `None` when it carries none
/// — the one rule every object write addressed to a general purpose bucket is judged by,
/// whichever operation the request's shape routes it to.
///
/// `query` is the raw query string of the request (`ctx.parts().uri.query()`), because the
/// parameter is a discriminator the matched operation's own members do not carry: a write
/// that names it reaches `PutObject` when it is shaped like one, and `RenameObject` when it
/// carries that operation's required members. Each name is looked for through the one reader
/// this crate asks a query string for a parameter with ([`crate::service::query_carries`]),
/// so a parameter arriving as a bare flag is found here exactly as it is everywhere else.
pub fn directory_bucket_only_query_parameter(query: &str) -> Option<&'static str> {
    DIRECTORY_BUCKET_ONLY_QUERY_PARAMETERS
        .into_iter()
        .find(|parameter| crate::service::query_carries(query, parameter))
}

/// The refusal an object write addressed to a GENERAL PURPOSE bucket earns for asking, through
/// a member S3 serves for directory buckets alone, for functionality that bucket's endpoint
/// does not implement — or `None` for a request that asks for none of it.
///
/// Either way the answer is the 501 `NotImplemented` S3 publishes for functionality it does not
/// implement for the resource addressed; what differs is the element the document names,
/// because the sentence names only the CLASS of request element and the element is the only
/// part of the refusal that says which one the caller must drop. So the refusal names what
/// ASKED:
///
/// * the HEADER, when the request carries one S3 serves for directory buckets alone
///   ([`DIRECTORY_BUCKET_ONLY_HEADERS`]) — a header is a member of the request, so it is what
///   the caller has to stop sending, and it is what S3's own answer to a rename addressed to a
///   general purpose bucket names even though the `?renameObject` parameter travels beside it;
/// * otherwise the QUERY PARAMETER ([`DIRECTORY_BUCKET_ONLY_QUERY_PARAMETERS`]), which is then
///   all that asks.
///
/// The ONE place that refusal is built for an object write, so a request carrying the same
/// member is refused identically whichever operation its shape routes it to, and before
/// anything is stored.
pub fn directory_bucket_only_refusal<E>(
    headers: &::http::HeaderMap,
    query: &str,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    if let Some(header) = directory_bucket_only_header(headers) {
        return Some(crate::scaffolded::Scaffolded::not_implemented_header(header));
    }
    directory_bucket_only_query_parameter(query)
        .map(crate::scaffolded::Scaffolded::not_implemented_query_parameter)
}

/// The sentence S3 refuses a request that asks for a RENAME and states no source with: fixed
/// text naming the header the source is missing from.
///
/// Recorded behaviour, and nothing of the request is interpolated into it — the header it names
/// is the one such a request can be missing.
pub const MISSING_RENAME_SOURCE_MESSAGE: &str =
    "The request is missing the x-amz-rename-source header.";

/// The refusal a request that asks for a RENAME through the `?renameObject` parameter and
/// carries no `x-amz-rename-source` at all earns, or `None` for a request that does not ask for
/// one or that states its source.
///
/// The parameter is how a rename is ADDRESSED (`RenameObject`'s `http {uri:
/// "/{Bucket}/{Key+}?renameObject"}`) and the source is the one member such a request cannot
/// leave out (`RenameSource` is `@required`), so a request that names the parameter and no
/// source asks for a rename it did not say what to rename — 400 `InvalidRequest` naming the
/// header it is missing ([`MISSING_RENAME_SOURCE_MESSAGE`]). Without that member the request
/// matches the shape of an ordinary write, so it is the WRITE path that has to answer it: a
/// rename with nothing to rename must not land as a put of the bytes it carried.
///
/// Both are read off the request itself, because the parameter is a discriminator no member of
/// the matched operation carries.
pub fn missing_rename_source_refusal<E>(
    headers: &::http::HeaderMap,
    query: &str,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    let asks_for_a_rename = crate::service::query_carries(query, RENAME_OBJECT_PARAMETER);
    (asks_for_a_rename && !headers.contains_key(RENAME_SOURCE_HEADER)).then(|| {
        crate::scaffolded::Scaffolded::unmodeled(
            state::INVALID_REQUEST_CODE,
            state::INVALID_REQUEST_STATUS,
            MISSING_RENAME_SOURCE_MESSAGE,
        )
    })
}

/// The server-side encryption settings a Zonal endpoint write into the directory bucket
/// `bucket` is governed by — the settings the write's own `x-amz-server-side-encryption` has
/// to match ([`session_encryption_refusal`]) and the ones it is STORED under when it names no
/// encryption member of its own — or `None` for a request that presents no live session of
/// that bucket, or a session that settled no encryption settings at all: neither commits
/// anything for a write to differ from or to be stored under.
///
/// "In the Zonal endpoint API calls … the encryption request headers must match the encryption
/// settings that are specified in the `CreateSession` request. … You don't need to explicitly
/// specify these encryption settings values in Zonal endpoint API calls, and Amazon S3 will
/// use the encryption settings values from the `CreateSession` request to protect new objects
/// in the directory bucket" (`PutObjectRequest$ServerSideEncryption`, of a directory bucket),
/// so it is the settings the SESSION the request presents was established with: a session that
/// named any were established under those, and one that named none under the bucket's own
/// default encryption configuration (`CreateSession` settles that, which is why this reads the
/// session rather than the bucket).
///
/// Read-only: the session is read, and nothing is written.
pub fn committed_encryption(
    store: &state::ComAmazonawsS3Amazons3State,
    bucket: &str,
    parts: &::http::request::Parts,
    now: ::std::time::SystemTime,
) -> Option<state::ObjectEncryption> {
    let presented = state::presented_session(parts)?;
    let scope = store.presented_session_scope(&presented, now)?;
    if scope.bucket != bucket {
        return None;
    }
    (!scope.encryption.names_no_member()).then(|| scope.encryption.clone())
}

/// The sentence S3 refuses a write that asks the DIRECTORY bucket `bucket` to store an object
/// under a CUSTOMER-PROVIDED key with, or `None` for a write that names no such key or one into
/// a general purpose bucket, which serves them.
///
/// "This functionality is not supported for directory buckets"
/// (`PutObjectRequest$SSECustomerAlgorithm`), and "not supported when the destination bucket is
/// a directory bucket" (`CopyObjectRequest$SSECustomerAlgorithm`) — a directory bucket serves
/// SSE-S3 and SSE-KMS and no customer-provided key at all, so what refused the write is that
/// kind of bucket's own restriction, which is the sentence a directory bucket names a feature it
/// does not have in (`crate::service::directory_bucket::unsupported_message`) rather than a
/// member this emulator has not written.
///
/// Read off the three members that carry such a key, as every call of this service reads them
/// ([`state::requested_customer_key`] takes the same three): any of them names one, and it is
/// the ASK that is refused rather than whether the key is usable.
///
/// The ONE place that refusal is built, so a write carrying the same member is refused
/// identically whichever operation stores the object — and before anything is stored.
pub fn directory_bucket_customer_key_refusal(
    bucket: &Bucket,
    algorithm: Option<&str>,
    key: Option<&str>,
    key_md5: Option<&str>,
) -> Option<String> {
    let names_a_key = [algorithm, key, key_md5]
        .into_iter()
        .any(|member| member.is_some_and(|value| !value.is_empty()));
    (bucket.is_directory() && names_a_key).then(|| {
        crate::service::directory_bucket::unsupported_message(
            crate::service::directory_bucket::SSE_CUSTOMER_KEY,
        )
    })
}

/// The sentence S3 refuses a write that asks `bucket` to store the object `key` under the
/// CUSTOMER-PROVIDED key `presented` with when that bucket BLOCKS that encryption type, or
/// `None` for a write presenting no such key or into a bucket that serves it.
///
/// `BlockedEncryptionTypes` "prevent[s] the upload of new objects encrypted with the specified
/// server-side encryption type" (`ServerSideEncryptionRule$BlockedEncryptionTypes`), so what
/// refuses the write is the bucket's own setting rather than a missing grant: S3 answers the
/// authorization refusal (`AccessDenied`, HTTP 403) naming the principal, the write action, the
/// object it addressed and that setting as the reason
/// ([`state::SSE_C_BLOCKED_REASON`]). Whether the bucket blocks it is read off the rules in
/// force ([`Bucket::blocks_customer_key_encryption`]), the same ones `GetBucketEncryption`
/// reports.
///
/// Judged on the key the request's three SSE-C members really name, so a write whose members do
/// not name one usable key is refused for the member that does not hold
/// ([`state::requested_customer_key`]) and only a write that asks for this encryption type
/// reaches the setting at all.
///
/// The ONE place that refusal is built, so every write that reaches it is refused identically,
/// and before anything is stored: `PutObject`, `CopyObject` and `CreateMultipartUpload`, the
/// three writes that can ask for this encryption type today — a copy asks for it for the
/// DESTINATION object it writes, which is an upload of a new object exactly as the other two
/// are. The calls of an upload already initiated (`UploadPart`, `UploadPartCopy`,
/// `CompleteMultipartUpload`) do not ask for the type at all: they present the key the
/// INITIATION recorded, and an initiation into a bucket that blocks it is refused here, so no
/// part of such an upload can exist.
pub fn blocked_customer_key_denial(
    bucket: &Bucket,
    principal: &str,
    action: &str,
    bucket_name: &str,
    key: &str,
    presented: Option<&state::CustomerKey>,
) -> Option<String> {
    (presented.is_some() && bucket.blocks_customer_key_encryption()).then(|| {
        state::authorization_denial(
            principal,
            action,
            &state::object_arn(bucket_name, key),
            state::SSE_C_BLOCKED_REASON,
        )
    })
}

/// The sentence S3 refuses a Zonal endpoint write naming `requested` under a session
/// established with `committed` with, or `None` when the two name one encryption.
///
/// "You can't override the values of the encryption settings … that are specified in the
/// `CreateSession` request. You don't need to explicitly specify these encryption settings
/// values in Zonal endpoint API calls, and Amazon S3 will use the encryption settings values
/// from the `CreateSession` request to protect new objects in the directory bucket"
/// (`PutObjectRequest$ServerSideEncryption`) — so a write that names NO algorithm is stored
/// under the session's own and matches it, and a write that names ANOTHER one names an
/// encryption the object cannot be stored under, which is a request S3 cannot serve
/// ([`state::INVALID_REQUEST_CODE`], HTTP 400).
///
/// The sentence is that class's fixed text with the two algorithms substituted, each named the
/// way S3 names an encryption type in it ([`encryption_type_name`]).
pub fn session_encryption_refusal(
    committed: Option<&str>,
    requested: Option<&str>,
) -> Option<String> {
    let requested = requested.filter(|algorithm| !algorithm.is_empty())?;
    let committed = committed.filter(|algorithm| !algorithm.is_empty())?;
    (committed != requested).then(|| {
        format!(
            "Session was created with ServerSideEncryption as {} but request header specifies \
             {}.",
            encryption_type_name(committed),
            encryption_type_name(requested)
        )
    })
}

/// Whether an APPENDING write (`PutObjectRequest$WriteOffsetBytes`) settling on the encryption
/// `writing` may extend an object `stored` under the encryption it carries.
///
/// An append EXTENDS the object that is already there — "the offset must be equal to the size
/// of the existing object being appended to" (that member's own documentation) — and an object
/// is stored under ONE server-side encryption: "the server-side encryption algorithm that was
/// used when you store this object" (`PutObjectOutput$ServerSideEncryption`), which every
/// later reader of the object reports. So the bytes an append adds are only stored where the
/// encryption the write settles on is the object's own; nothing here re-encrypts what is
/// already stored. A write naming no encryption member takes the bucket's DEFAULT
/// configuration, so an append made after that default changed — or one made under a session
/// established with another encryption — asks for an object encrypted one way to be extended
/// under another, which is the condition the modelled `EncryptionTypeMismatch` (HTTP 400)
/// names: "the existing object was created with a different encryption type. Subsequent write
/// requests must include the appropriate encryption parameters in the request or while
/// creating the session" (that shape's own documentation).
///
/// What is compared is the ALGORITHM each names, which is what the encryption of a stored
/// object IS on the wire: an object whose record names none at all is stored under the base
/// default every bucket starts on ([`state::DEFAULT_SSE_ALGORITHM`]), so a write that settles
/// on that same algorithm extends it.
pub fn append_extends_its_encryption(
    stored: &state::ObjectEncryption,
    writing: &state::ObjectEncryption,
) -> bool {
    fn algorithm(encryption: &state::ObjectEncryption) -> &str {
        encryption
            .sse_algorithm
            .as_deref()
            .unwrap_or(state::DEFAULT_SSE_ALGORITHM)
    }
    algorithm(stored) == algorithm(writing)
}

/// Whether the access control list `grants` describes is a BUCKET OWNER FULL CONTROL ACL as the
/// explicit `x-amz-grant-*` headers can state one: exactly that owner's `FULL_CONTROL`, and
/// nothing for anybody else.
///
/// The ACL a bucket whose Object Ownership setting disables ACLs still takes — "buckets that use
/// this setting only accept PUT requests that don't specify an ACL or PUT requests that specify
/// bucket owner full control ACLs, such as the `bucket-owner-full-control` canned ACL or an
/// equivalent form of this ACL" (`PutObjectRequest$ACL`) — so both halves are asked:
///
/// * every grant names the bucket owner. This emulator serves ONE account
///   ([`state::canonical_user_id`]), which owns every bucket in it and every object of them, so a
///   grant to that canonical user grants to the bucket owner and a grant to any other grantee —
///   another account's canonical user, a predefined group, an account named by email address —
///   reaches past it;
/// * and every grant carries that owner's `FULL_CONTROL`, the permission the admitted ACL is
///   named for. These headers state the grants they name LITERALLY — they "grant access
///   permissions to specific Amazon Web Services accounts or groups"
///   (`PutObjectRequest$GrantRead`), with no canned row behind them — so a header set leaving
///   the owner anything less than full control (the owner's `READ` alone, a lesser grant beside
///   the owner's `FULL_CONTROL`, or no grantee at all) states one of the "other ACLs (for
///   example, custom grants to certain Amazon Web Services accounts)" the same member says such a
///   bucket refuses.
///
/// One of the two readings [`disabled_acl_refusal`] judges by; a CANNED value names a row of the
/// published *Canned ACL* table instead of stating grants, and is read through that row
/// ([`canned_acl_reaches_only_the_bucket_owner`]).
#[must_use]
pub fn acl_is_the_bucket_owners_full_control(grants: &[state::AclGrant]) -> bool {
    let owner = state::canonical_user_id();
    !grants.is_empty()
        && grants.iter().all(|grant| {
            grant.grantee.id.as_deref() == Some(owner.as_str())
                && grant.permission == state::PERMISSION_FULL_CONTROL
        })
}

/// Whether the grants a CANNED ACL stands for reach nobody but the bucket owner — every grant of
/// the published row names that one account, whichever permission it carries.
///
/// The other reading [`disabled_acl_refusal`] judges by. A canned value does not STATE grants: it
/// names a row of the published *Canned ACL* table, which S3 composes around the object's own
/// owner — and disabling ACLs is exactly what makes the BUCKET owner that object owner, so a row
/// naming nobody else leaves that owner in control of the object and permissions exactly as the
/// setting already has them, which is the bucket owner full control ACL such a bucket accepts
/// ("such as the `bucket-owner-full-control` canned ACL or an equivalent form of this ACL",
/// `PutObjectRequest$ACL`). A row naming anyone else — a predefined group, another account —
/// grants past that owner, which is the ACL it refuses.
#[must_use]
pub fn canned_acl_reaches_only_the_bucket_owner(grants: &[state::AclGrant]) -> bool {
    let owner = state::canonical_user_id();
    grants
        .iter()
        .all(|grant| grant.grantee.id.as_deref() == Some(owner.as_str()))
}

/// The grants the four explicit `x-amz-grant-*` headers of an object write describe, or `None`
/// when the write carries none of them.
///
/// Each header "specif[ies] access permissions explicitly" for one permission
/// (`PutObjectRequest$GrantRead` and its three siblings) and names its grantees as the
/// `type=value` pairs the one parse every grant header of this service is read by takes
/// ([`state::acl_grants_from_header`]). A header whose value names no grantee still NAMES an
/// ACL — the empty one, which leaves nobody in control of the object, so a bucket that admits
/// only a bucket owner full control ACL refuses it too.
///
/// The ACL these headers describe lists its grants in the order S3 states the permissions they
/// stand for: the read, the write, the read ACP and the write ACP grant — the order
/// `PutObjectRequest$GrantFullControl` enumerates them in ("Allows grantee the read, write,
/// read ACP, and write ACP permissions on the object") — and the FULL_CONTROL grant last, where
/// the operation's own list of the headers names it ("the `x-amz-grant-read`,
/// `x-amz-grant-read-acp`, `x-amz-grant-write-acp`, and `x-amz-grant-full-control` headers",
/// `PutObject`'s and `PutObjectAcl`'s own documentation). That is the order an ACL READ reports
/// the grants in afterwards, since a read reports them in the order the ACL names them.
///
/// `PutObject` and `PutObjectAcl` build their OWN header tables, because each pairs every header
/// with the name it is refused under ("<header> names the grantee …"), which this parse has no
/// use for — they state the same order as this one, and the suite
/// `tests/all/object_acl_grant_header_order.rs` drives both of those operations and this parse's
/// callers over one table, so an order that drifted in any of them fails.
pub fn grants_from_headers(
    full_control: Option<&str>,
    read: Option<&str>,
    read_acp: Option<&str>,
    write_acp: Option<&str>,
) -> Option<Vec<state::AclGrant>> {
    let mut grants: Vec<state::AclGrant> = Vec::new();
    let mut named = false;
    for (value, permission) in [
        (read, state::PERMISSION_READ),
        (read_acp, state::PERMISSION_READ_ACP),
        (write_acp, state::PERMISSION_WRITE_ACP),
        (full_control, state::PERMISSION_FULL_CONTROL),
    ] {
        let Some(value) = value else { continue };
        named = true;
        grants.extend(state::acl_grants_from_header(value, permission).unwrap_or_default());
    }
    named.then_some(grants)
}

/// The refusal an object write that NAMES an access control list earns on a bucket whose
/// Object Ownership setting disables ACLs, or `None` when that bucket still accepts the ACL —
/// and `None` for every bucket whose ACLs are enabled, which accepts any of them.
///
/// "Buckets that use this setting only accept PUT requests that don't specify an ACL or PUT
/// requests that specify bucket owner full control ACLs, such as the bucket-owner-full-control
/// canned ACL or an equivalent form of this ACL expressed in the XML format … PUT requests that
/// contain other ACLs … fail and return a 400 error with the error code
/// `AccessControlListNotSupported`" (`PutObjectRequest$ACL`, and `CopyObjectRequest$ACL` says
/// the same of a copy). Disabling ACLs is what makes the bucket owner the owner of every object
/// written into the bucket, so what such a bucket still takes is the ACL that leaves permissions
/// exactly as the setting already has them — that owner's `FULL_CONTROL` and nothing for anybody
/// else — and the write is served and stored with it, which is what a read of such an object
/// reports whatever the version holds ([`state::Bucket::object_acl_grants`]).
///
/// So the ACL the request DESCRIBES decides it, read as the form it arrived in describes one
/// (the two readings are [`canned_acl_reaches_only_the_bucket_owner`] and
/// [`acl_is_the_bucket_owners_full_control`]): a CANNED value through the published *Canned ACL*
/// row it NAMES, which admits `private` ("owner gets FULL_CONTROL. No one else has access
/// rights"), `bucket-owner-read` and `bucket-owner-full-control`, whose rows name nobody but that
/// owner — on a bucket where that owner owns every object, each leaves it in control and
/// permissions as the setting already has them — and refuses `public-read`, `public-read-write`,
/// `authenticated-read` (a predefined group) and `aws-exec-read` (another account); and the
/// explicit `x-amz-grant-*` headers by the grants they STATE, which are that ACL only when they
/// are exactly the owner's `FULL_CONTROL`, since those headers carry no canned row behind them.
/// A canned value the member does not publish describes no ACL at all and is refused for being
/// outside that set, by the one place every write judges the value itself
/// ([`crate::service::wire::rejected_canned_acl`]).
///
/// The ONE place that gate lives for every write that can carry the member, so `PutObject`,
/// `CopyObject` and `CreateMultipartUpload` admit and refuse exactly the same ACLs, and each
/// asks it before anything is stored, so a write S3 would not serve leaves behind neither an
/// object nor an upload. The calls whose PURPOSE is to set an ACL (`PutObjectAcl`,
/// `PutBucketAcl`) are refused by such a bucket whatever ACL they name — "requests to set ACLs
/// or update ACLs fail and return the AccessControlListNotSupported error code"
/// (`PutBucketAcl`'s own documentation) — which each of those operations answers itself.
///
/// WHERE in a write's order it is asked is that write's own, as every other header judgement is:
/// a handler whose recorded responses answer the two FORMS at different points asks it twice,
/// once with the canned value and once with the grants (`crate::ops::copy_object`).
pub fn disabled_acl_refusal<E>(
    bucket: &Bucket,
    canned: Option<&str>,
    grants: Option<&[state::AclGrant]>,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    if !bucket.acls_disabled() {
        return None;
    }
    let admitted = match (canned, grants) {
            // A request naming no ACL at all is admitted …
            (None, None) => true,
            // A canned value is judged by the grants its published row stands for, so every
            // value whose row reaches nobody but the bucket owner is admitted and every other
            // refused.
            (Some(canned), _) => state::object_canned_acl_grants(canned)
                .as_deref()
                .is_some_and(canned_acl_reaches_only_the_bucket_owner),
            // … and one naming an ACL through the explicit grant headers is judged by the grants
            // those headers state LITERALLY, so the owner's own full control is admitted and
            // every other set they can describe is one of the "other ACLs (for example, custom
            // grants to certain Amazon Web Services accounts)" the member says such a bucket
            // refuses.
            (None, Some(grants)) => acl_is_the_bucket_owners_full_control(grants),
        };
    (!admitted).then(|| {
        crate::scaffolded::Scaffolded::unmodeled(
            state::ACL_NOT_SUPPORTED_CODE,
            state::ACL_REFUSAL_STATUS,
            state::ACL_NOT_SUPPORTED_MESSAGE,
        )
    })
}

/// The refusal an object write that names a PUBLIC access control list earns where the Block
/// Public Access setting that prevents one is in force, or `None` when the ACL it names reaches
/// nobody outside the bucket owner's account — and `None` for every write that names no ACL at
/// all.
///
/// "With `BlockPublicAcls` on, PUT Object calls fail if the request includes a public ACL"
/// (Amazon S3 User Guide, *Blocking public access to your Amazon S3 storage*): a request
/// describing an ACL that grants to one of the predefined groups standing for people outside
/// the account ([`state::acl_grants_public_access`]) is refused `AccessDenied`. `in_force` is
/// the setting in force on the bucket the write is addressed to, which is the union of the
/// bucket's own configuration and its account's ([`state::settings_in_force`]).
///
/// `message` is the SENTENCE the calling operation is refused with, built only when the
/// guardrail refuses: S3 words this refusal per operation — the writes into an existing bucket
/// carry the IAM-shaped sentence naming the caller, the action and the resource
/// ([`state::block_public_acls_denial`]) and a multipart initiation the guardrail's own clause —
/// so the WORDING stays with the operation while the DECISION lives here. An operation S3
/// refuses under a code of its OWN rather than this `AccessDenied` asks
/// [`public_acl_prevented`], the decision without the envelope, and words the whole refusal
/// itself (`CreateBucket`, which answers for the ACL the bucket could not be created with).
///
/// The ACL the request DESCRIBES decides it, whichever of the member's two forms it was spelled
/// in — a canned value, expanded through the same table a write stores its grants from
/// ([`state::object_canned_acl_grants`]), or the explicit grant headers — so the ONE place this
/// gate lives serves every write that can carry the member, and `PutObject`, `CopyObject`,
/// `CreateMultipartUpload` and `CreateBucket` admit and refuse exactly the same ACLs. Each asks
/// it before anything is stored, so a write S3 would not serve leaves behind neither an object
/// nor an upload nor a bucket.
///
/// It is asked AFTER [`disabled_acl_refusal`], because the bucket's Object Ownership setting
/// outranks this guardrail: a bucket that admits no ACL at all answers for the ACL it does not
/// take rather than for the public access that ACL would have granted.
pub fn public_acl_refusal<E>(
    in_force: state::BucketPublicAccessBlock,
    canned: Option<&str>,
    grants: Option<&[state::AclGrant]>,
    message: impl FnOnce() -> String,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    if !public_acl_prevented(in_force, canned, grants) {
        return None;
    }
    Some(crate::scaffolded::Scaffolded::unmodeled(
        state::ACCESS_DENIED_CODE,
        state::ACCESS_DENIED_STATUS,
        message(),
    ))
}

/// Whether the Block Public Access setting `in_force` PREVENTS the access control list the
/// request describes — the guardrail's DECISION with no refusal envelope around it, for the
/// operation that words its own refusal rather than the shared `AccessDenied`
/// ([`public_acl_refusal`], which is this same predicate under that envelope).
///
/// `in_force` is the setting in force where the ACL would take effect ([`state::settings_in_force`]
/// joins the bucket's own configuration with its account's), and the ACL is judged in whichever
/// form it arrived ([`describes_a_public_acl`]) — so every operation that can carry the member
/// admits and refuses exactly the same ACLs however it words the refusal.
#[must_use]
pub fn public_acl_prevented(
    in_force: state::BucketPublicAccessBlock,
    canned: Option<&str>,
    grants: Option<&[state::AclGrant]>,
) -> bool {
    in_force.block_public_acls && describes_a_public_acl(canned, grants)
}

/// Whether the ACL a request describes — a canned value, the explicit grants, or neither —
/// grants to anyone outside the bucket owner's account; see [`public_acl_refusal`].
#[must_use]
pub fn describes_a_public_acl(canned: Option<&str>, grants: Option<&[state::AclGrant]>) -> bool {
    let canned_is_public = canned.is_some_and(|canned| {
        state::object_canned_acl_grants(canned)
            .is_some_and(|expanded| state::acl_grants_public_access(&expanded))
    });
    canned_is_public || grants.is_some_and(state::acl_grants_public_access)
}

/// How S3 names a server-side encryption type in that sentence: the published SHORT NAME of
/// each KMS form — "server-side encryption with KMS keys (SSE-KMS) (`aws:kms`)" and its
/// dual-layer sibling (`PutObjectRequest$ServerSideEncryption`) — and the model's own
/// `ServerSideEncryption` value for every other, which for SSE-S3 is the algorithm name
/// `AES256` itself.
fn encryption_type_name(algorithm: &str) -> &str {
    match algorithm {
        kms if kms == state::KMS_SSE_ALGORITHMS[0] => "SSE-KMS",
        dsse if dsse == state::KMS_SSE_ALGORITHMS[1] => "DSSE-KMS",
        named => named,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The catalogs this module divides the model's enum into, so neither can drift from it:
    /// every class a general purpose bucket hosts and every class no write may name is a
    /// published `StorageClass` value, the service-placed ones are a strict subset of the
    /// hosted ones (a bucket HOLDS them, a write just cannot ask for them), and the two
    /// bucket-kind catalogs leave no published value unclassified.
    #[test]
    fn every_classified_storage_class_is_one_the_model_publishes() {
        let published = crate::ops::types::STORAGE_CLASS_VALUES;
        for class in GENERAL_PURPOSE_STORAGE_CLASSES
            .iter()
            .chain(DIRECTORY_BUCKET_STORAGE_CLASSES)
            .chain(SERVICE_PLACED_STORAGE_CLASSES)
        {
            assert!(
                published.contains(class),
                "case {class:?}: every classified class must be a published StorageClass \
                 value, which {published:?} does not hold"
            );
        }
        for class in SERVICE_PLACED_STORAGE_CLASSES {
            assert!(
                GENERAL_PURPOSE_STORAGE_CLASSES.contains(class),
                "case {class:?}: a service-placed class is still one a general purpose bucket \
                 HOLDS objects in, got {GENERAL_PURPOSE_STORAGE_CLASSES:?}"
            );
        }
        assert!(
            GENERAL_PURPOSE_STORAGE_CLASSES.len() > SERVICE_PLACED_STORAGE_CLASSES.len(),
            "a write must be left some class it may name, got {SERVICE_PLACED_STORAGE_CLASSES:?} \
             of {GENERAL_PURPOSE_STORAGE_CLASSES:?}"
        );
        for class in published {
            assert!(
                GENERAL_PURPOSE_STORAGE_CLASSES.contains(class)
                    || DIRECTORY_BUCKET_STORAGE_CLASSES.contains(class)
                    || *class == "OUTPOSTS",
                "case {class:?}: every published class belongs to a kind of bucket — the \
                 Outposts one is served by no bucket this emulator holds"
            );
        }
    }

    /// The canned-ACL classification this module judges by, over the model's own enum: which
    /// published `ObjectCannedACL` values stand for a row reaching nobody but the bucket owner —
    /// the ones a bucket that allows no ACLs still takes — and which reach past it.
    ///
    /// The expectations are the published *Canned ACL* table's own rows
    /// (`smithy_query(query="shape",shape="ObjectCannedACL")` for the value set): `private`
    /// ("owner gets FULL_CONTROL. No one else has access rights"), `bucket-owner-read` and
    /// `bucket-owner-full-control` name nobody but that owner, while `public-read`,
    /// `public-read-write` and `authenticated-read` name a predefined group and `aws-exec-read`
    /// names the Amazon EC2 account.
    #[test]
    fn a_canned_acl_reaches_only_the_owner_exactly_where_its_published_row_does() {
        let rows: [(&str, bool); 7] = [
            ("private", true),
            ("bucket-owner-read", true),
            ("bucket-owner-full-control", true),
            ("public-read", false),
            ("public-read-write", false),
            ("authenticated-read", false),
            ("aws-exec-read", false),
        ];
        for (canned, owner_only) in rows {
            let expanded = state::object_canned_acl_grants(canned)
                .unwrap_or_else(|| panic!("case {canned:?}: the published row must expand"));
            let actual = canned_acl_reaches_only_the_bucket_owner(&expanded);
            assert_eq!(
                actual, owner_only,
                "case {canned:?}: expected reaching only the owner to be {owner_only}, got \
                 {actual} for {expanded:?}"
            );
        }
        for canned in crate::ops::types::OBJECT_CANNED_A_C_L_VALUES {
            assert!(
                rows.iter().any(|(named, _)| named == canned),
                "case {canned:?}: every published ObjectCannedACL value needs a row saying \
                 whether it reaches past the bucket owner, and {rows:?} has none"
            );
        }
        // And the canned row the member names as the ACL such a bucket takes is a value that enum
        // publishes, so the expansion table's arm for it cannot name a token no write could send.
        assert!(
            crate::ops::types::OBJECT_CANNED_A_C_L_VALUES
                .contains(&state::BUCKET_OWNER_FULL_CONTROL_ACL),
            "the canned ACL the member names as the one an ACL-disabled bucket takes must be a \
             published ObjectCannedACL value, and {:?} does not hold {:?}",
            crate::ops::types::OBJECT_CANNED_A_C_L_VALUES,
            state::BUCKET_OWNER_FULL_CONTROL_ACL
        );
        // And an ACL named through the grant headers is judged by the grants it states
        // LITERALLY: the owner's own `FULL_CONTROL` is the one such a bucket takes, while a set
        // leaving that owner anything less and a set naming anybody else are both ACLs it does
        // not take.
        let owner = state::canonical_user_id();
        let foreign = "f".repeat(state::CANONICAL_USER_ID_DIGITS);
        let reaching: [(&str, Vec<state::AclGrant>, bool); 7] = [
            (
                "the owner's FULL_CONTROL alone",
                vec![state::AclGrant::to_canonical_user(
                    owner.clone(),
                    state::PERMISSION_FULL_CONTROL,
                )],
                true,
            ),
            (
                "the owner's FULL_CONTROL beside the owner's READ",
                vec![
                    state::AclGrant::to_canonical_user(
                        owner.clone(),
                        state::PERMISSION_FULL_CONTROL,
                    ),
                    state::AclGrant::to_canonical_user(owner.clone(), state::PERMISSION_READ),
                ],
                false,
            ),
            (
                "the owner's READ alone",
                vec![state::AclGrant::to_canonical_user(
                    owner.clone(),
                    state::PERMISSION_READ,
                )],
                false,
            ),
            ("no grant at all", Vec::new(), false),
            (
                "another account's READ",
                vec![state::AclGrant::to_canonical_user(
                    foreign,
                    state::PERMISSION_READ,
                )],
                false,
            ),
            (
                "a predefined group's READ",
                vec![state::AclGrant::to_group(
                    state::ALL_USERS_GROUP_URI,
                    state::PERMISSION_READ,
                )],
                false,
            ),
            (
                "the owner's FULL_CONTROL beside a group's READ",
                vec![
                    state::AclGrant::to_canonical_user(
                        owner.clone(),
                        state::PERMISSION_FULL_CONTROL,
                    ),
                    state::AclGrant::to_group(state::ALL_USERS_GROUP_URI, state::PERMISSION_READ),
                ],
                false,
            ),
        ];
        for (case, grants, owner_only) in reaching {
            let actual = acl_is_the_bucket_owners_full_control(&grants);
            assert_eq!(
                actual, owner_only,
                "case {case:?}: expected being the owner's full control ACL to be {owner_only}, \
                 got {actual}"
            );
        }
    }

    /// The gate keys on whether the request NAMES an ACL through the explicit grant headers,
    /// so every one of the four headers has to be read as naming one — whichever permission it
    /// carries and whichever grantee it names — while a write carrying none of them names no
    /// ACL at all.
    #[test]
    fn every_grant_header_names_an_acl_of_its_own() {
        let owner = state::canonical_user_id();
        // (case, the four headers the write carries: full control, read, read ACP, write ACP)
        let rows: [(&str, [Option<&str>; 4]); 6] = [
            ("the owner's FULL_CONTROL alone", [Some("id=PLACEHOLDER"), None, None, None]),
            ("the owner's READ alone", [None, Some("id=PLACEHOLDER"), None, None]),
            (
                "the owner's FULL_CONTROL beside a group's READ",
                [Some("id=PLACEHOLDER"), Some("uri=GROUP"), None, None],
            ),
            ("a group's READ alone", [None, Some("uri=GROUP"), None, None]),
            ("a group's READ_ACP alone", [None, None, Some("uri=GROUP"), None]),
            (
                "the owner's WRITE_ACP beside its FULL_CONTROL",
                [Some("id=PLACEHOLDER"), None, None, Some("id=PLACEHOLDER")],
            ),
        ];

        for (case, headers) in rows {
            let filled: Vec<Option<String>> = headers
                .iter()
                .map(|value| {
                    value.map(|value| {
                        value
                            .replace("PLACEHOLDER", &owner)
                            .replace("GROUP", state::ALL_USERS_GROUP_URI)
                    })
                })
                .collect();
            let named = grants_from_headers(
                filled[0].as_deref(),
                filled[1].as_deref(),
                filled[2].as_deref(),
                filled[3].as_deref(),
            );
            assert!(
                named.is_some(),
                "case {case:?}: the headers {filled:?} must be read as naming an ACL, got nothing"
            );
        }
        assert!(
            grants_from_headers(None, None, None, None).is_none(),
            "case \"no grant header at all\": a write carrying none of the headers names no ACL"
        );
    }

    /// The key rules, at the ceiling and one byte past it, and over a key carrying the one
    /// byte no URI conveys — with the members each class's error document carries.
    #[test]
    fn a_key_is_refused_for_its_bytes_alone() {
        let rows: [(&str, String, Option<&'static str>); 6] = [
            ("a short key", "reports/held.csv".to_string(), None),
            ("a one-byte key", "k".to_string(), None),
            (
                "a key of exactly the published maximum",
                "k".repeat(state::MAX_OBJECT_KEY_BYTES),
                None,
            ),
            (
                "a key one byte past the maximum",
                "k".repeat(state::MAX_OBJECT_KEY_BYTES + 1),
                Some(KEY_TOO_LONG_CODE),
            ),
            (
                "a multi-byte key of exactly the published maximum in BYTES",
                "é".repeat(state::MAX_OBJECT_KEY_BYTES / 2),
                None,
            ),
            (
                "a key carrying a NUL byte",
                "nul/a\0b.txt".to_string(),
                Some(ERRORLESS_REFUSAL_CODE),
            ),
        ];
        for (case, key, expected) in rows {
            let refusal = key_refusal(&key);
            assert_eq!(
                refusal.map(KeyRefusal::code),
                expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
            // A key refused for its LENGTH states the two numbers its sentence does not: its
            // own byte count and the published ceiling. Nothing else carries them.
            let stated = refusal.and_then(KeyRefusal::detail).map(|detail| match detail {
                crate::scaffolded::ErrorDetail::Size {
                    size,
                    max_size_allowed,
                } => (size, max_size_allowed),
                other => panic!("case {case:?}: a key refusal states a size, got {other:?}"),
            });
            let owed = (expected == Some(KEY_TOO_LONG_CODE)).then(|| {
                (
                    i64::try_from(key.len()).expect("a test key fits an i64"),
                    i64::try_from(state::MAX_OBJECT_KEY_BYTES).expect("the ceiling fits an i64"),
                )
            });
            assert_eq!(
                stated, owed,
                "case {case:?}: expected the <Size>/<MaxSizeAllowed> pair {owed:?}, got \
                 {stated:?}"
            );
        }
    }
}
