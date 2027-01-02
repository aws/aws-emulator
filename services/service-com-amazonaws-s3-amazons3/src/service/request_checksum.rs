// SPDX-License-Identifier: CC0-1.0

//! The integrity value a request declares over ITS OWN PAYLOAD, and what a value that does
//! not describe that payload earns.
//!
//! # The rule
//!
//! An operation whose model carries `httpChecksum { requestAlgorithmMember }`
//! (`smithy_query(query="operation",operation="DeleteObjects")` reports it, and so does every
//! operation of [`REQUEST_CHECKSUM_OPERATIONS`]) takes the client's digest OF THE REQUEST
//! PAYLOAD: `x-amz-sdk-checksum-algorithm` names the algorithm, the value arrives in that
//! algorithm's own `x-amz-checksum-*` header or in the trailer a framed body declares, and
//! `Content-MD5` carries the same statement as the integrity check HTTP itself defines over a
//! body. So, for exactly those operations:
//!
//! * a declared value that is not the digest of the payload received says the bytes are not
//!   the bytes the client hashed, which is the `BadDigest` every declared checksum of this
//!   service that does not describe its bytes earns
//!   ([`crate::state::verify_declared_integrity`] holds that one comparison), and
//! * a request that NAMES an algorithm and supplies no value for it declares a check it
//!   never sent — "when you send this header, there must be a corresponding
//!   `x-amz-checksum` or `x-amz-trailer` header sent. Otherwise, Amazon S3 fails the request
//!   with the HTTP status code 400 Bad Request" (`PutObjectRequest$ChecksumAlgorithm`, and
//!   the same sentence on every operation that binds the member), where the CORRESPONDING
//!   value is the one computed under the algorithm the header names, so a request that sent
//!   another algorithm's checksum instead names an algorithm no value of it was computed under
//!   and is refused for that value of the header
//!   ([`crate::state::IntegrityRejection::ChecksumAlgorithmUnmatchedByValue`]).
//!
//! and, ahead of both, on the operations that judge the hint at all
//! ([`hint_is_judged_by_its_value`]),
//!
//! * a request whose `x-amz-sdk-checksum-algorithm` names a value the member's enum does not
//!   publish names no algorithm any checksum could be computed under, so the check it asked
//!   for is one S3 cannot perform at all ([`names_an_unpublished_algorithm`]).
//!
//! Either way the request is refused before any handler runs, so nothing is deleted, stored,
//! restored or configured: a checksum is the only corruption signal a request body has, and a
//! batch delete or a restore carried out on bytes the client did not hash is exactly the
//! silent loss it exists to prevent.
//!
//! Those three are the ONLY refusals this path raises. The value is judged against the
//! member's own enum and nothing more: the header "indicates the algorithm used to create the
//! checksum for the object when you use the SDK" and "will not provide any additional
//! functionality if you don't use the SDK" (`PutObjectRequest$ChecksumAlgorithm`), so WHICH
//! published algorithm it names selects which `x-amz-checksum-*` header the client computes
//! and S3 then recomputes, and is no refusal of its own — it is the value being outside the
//! published set that is, on the operations that judge it ([`super::wire`] withholds such a
//! value from the codec whichever operation it reached, so the refusal carries this service's
//! own envelope rather than the boundary's, and an operation that judges the value not at all
//! is handed the request with the member unset, which is what an ignored hint amounts to).
//!
//! # Which operations judge the hint's value
//!
//! Not every one of them, and that is a property of the OPERATION rather than of the header:
//! the hint names which `x-amz-checksum-*` header a client computed, and what S3 verifies is
//! the checksum the request actually carried — "if you provide an individual checksum, Amazon
//! S3 ignores any provided ChecksumAlgorithm parameter" (`PutObjectRequest$ChecksumAlgorithm`).
//! So an operation whose front end does not read the hint at all serves a request naming an
//! algorithm the enum does not publish exactly as it serves one naming nothing, and judges it
//! by the digest it declared: the value beside the hint decides the answer, and a digest that
//! does not describe the payload earns `BadDigest` for the algorithm whose header carried it.
//! [`hint_is_judged_by_its_value`] holds that condition, over the
//! [`HINT_UNJUDGED_OPERATIONS`] it leaves out.
//!
//! # Why a service seam
//!
//! Three of those operations bind the ten `Checksum*` members themselves — `PutObject`,
//! `UploadPart` and `PutObjectAnnotation` ([`CHECKSUM_VALUES_BOUND_TO_MEMBERS`]) — so their
//! handlers are handed the declared value beside the payload and compare the two there. For
//! every OTHER operation the model binds no such member: the value arrives on a header no
//! input carries, and the payload is a document the codec has already turned into a
//! structure by the time a handler runs. The one seam this service is handed the whole
//! request — headers and body together — is its routing seam
//! ([`super::EmulatedService::override_operation`]), which is where the request is judged and
//! the refusal below routed in place of the operation the address names, exactly as the
//! framing and trailer refusals of a streamed body are ([`super::chunked_upload`]).
//!
//! The framing is already decoded by then (the core strips `aws-chunked` before any operation
//! is reached), so the body this reads is the PAYLOAD the client hashed, whichever way it was
//! transferred.
//!
//! # The scope of this module
//!
//! What a request DECLARED, and nothing else. Whether an operation the model also marks
//! `requestChecksumRequired` may be served having declared NO integrity value at all is a
//! different question about a request that carries none of these headers, and no rule here
//! answers it: a request that declares nothing is handed to the operation it addressed exactly
//! as before.

use ::std::cell::RefCell;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::protocol::ServerProtocol;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

use super::wire::UnwrappedXmlRestXml;

/// The routing key the refusal below is held in the service's own table under — a key the
/// model's protocol never resolves, so no modelled request can reach it by name.
pub const REFUSE_REQUEST_CHECKSUM: &str = "@refuse-request-checksum";

/// The header a request names the algorithm of its request checksum in: the one every
/// `ChecksumAlgorithm` member that is an `httpChecksum` request-algorithm member binds
/// (`smithy_query(query="operation",operation="DeleteObjects,RestoreObject,PutObjectRetention")`
/// reports `ChecksumAlgorithm: {httpHeader: "x-amz-sdk-checksum-algorithm"}` on each).
///
/// Not the `x-amz-checksum-algorithm` the two copies and the multipart initiation bind: those
/// name the algorithm of an OBJECT's checksum and carry no request-payload checksum at all,
/// which is why neither operation is in [`REQUEST_CHECKSUM_OPERATIONS`].
///
/// `pub(super)` for the one other reading of it: the boundary withholds a value of it the
/// model's enum does not publish from the codec ([`super::wire`]), so the refusal such a
/// value earns is this module's own ([`names_an_unpublished_algorithm`]) in this service's
/// envelope rather than the codec's enum-constraint answer.
pub(super) const SDK_CHECKSUM_ALGORITHM_HEADER: &str = "x-amz-sdk-checksum-algorithm";

/// The header the integrity check HTTP itself defines over a body arrives on.
const CONTENT_MD5_HEADER: &str = "content-md5";

/// Every operation of this model whose `x-amz-checksum-*` / `Content-MD5` value describes the
/// REQUEST PAYLOAD — the ones the model marks `httpChecksum { requestAlgorithmMember:
/// ChecksumAlgorithm }`, whether or not it also marks `requestChecksumRequired` (which says a
/// value has to be THERE, a condition this module does not judge — see its header).
///
/// Read off the model operation by operation
/// (`smithy_query(query="operation",operation="<Operation>",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`
/// reports the trait for each of these and for no other operation of the service): a
/// catalogue rather than a reading of the request, because the SAME header means something
/// else on an operation the trait does not mark — `CompleteMultipartUpload` carries the
/// completed OBJECT's checksum in `x-amz-checksum-*` and the two copies the algorithm an
/// object is to be stored under, neither of which is a digest of the request body.
pub const REQUEST_CHECKSUM_OPERATIONS: [&str; 32] = [
    "CreateBucketMetadataConfiguration",
    "CreateBucketMetadataTableConfiguration",
    "DeleteObjects",
    "PutBucketAbac",
    "PutBucketAccelerateConfiguration",
    "PutBucketAcl",
    "PutBucketCors",
    "PutBucketDefaultStorageClass",
    "PutBucketEncryption",
    "PutBucketLifecycleConfiguration",
    "PutBucketLogging",
    "PutBucketOwnershipControls",
    "PutBucketPolicy",
    "PutBucketReplication",
    "PutBucketRequestPayment",
    "PutBucketTagging",
    "PutBucketVersioning",
    "PutBucketWebsite",
    "PutObject",
    "PutObjectAcl",
    "PutObjectAnnotation",
    "PutObjectLegalHold",
    "PutObjectLockConfiguration",
    "PutObjectRetention",
    "PutObjectTagging",
    "PutPublicAccessBlock",
    "RestoreObject",
    "UpdateBucketMetadataAnnotationTableConfiguration",
    "UpdateBucketMetadataInventoryTableConfiguration",
    "UpdateBucketMetadataJournalTableConfiguration",
    "UpdateObjectEncryption",
    "UploadPart",
];

/// The operations of [`REQUEST_CHECKSUM_OPERATIONS`] whose model binds the ten `Checksum*`
/// members and the `Content-MD5` of the payload as INPUT MEMBERS, so the handler that stores
/// the payload is handed the declared value and compares it there
/// (`crate::state::verify_declared_integrity`, the same comparison this module makes).
///
/// Their VALUES are therefore not compared here — one request is judged once — while the
/// algorithm they declare is, because that condition is a property of the request's headers
/// alone; all three are operations that judge the hint's value
/// ([`hint_is_judged_by_its_value`]).
pub const CHECKSUM_VALUES_BOUND_TO_MEMBERS: [&str; 3] =
    ["PutObject", "PutObjectAnnotation", "UploadPart"];

/// The operations of [`REQUEST_CHECKSUM_OPERATIONS`] whose front end does not read the
/// algorithm hint at all, so the value it carries is judged NOWHERE: the S3 Metadata V2
/// configuration writes — the create of a general purpose bucket's metadata configuration and
/// the three updates of that configuration's tables
/// (`smithy_query(query="operation",operation="CreateBucketMetadataConfiguration,UpdateBucketMetadataJournalTableConfiguration,UpdateBucketMetadataInventoryTableConfiguration,UpdateBucketMetadataAnnotationTableConfiguration")`
/// reports each at its own `?metadata…` subresource of one bucket).
///
/// What such a request is judged by instead is the checksum it actually CARRIED, which is
/// where the integrity statement lives — "if you provide an individual checksum, Amazon S3
/// ignores any provided ChecksumAlgorithm parameter" (`PutObjectRequest$ChecksumAlgorithm`):
/// the hint names the `x-amz-checksum-*` header a client computed and nothing more, so one
/// naming an algorithm the enum does not publish names a header the request may still have
/// sent a correct digest in. A configuration write whose digest describes its payload is
/// therefore served and applied, and one whose digest does not is refused for THAT, with the
/// `BadDigest` every declared checksum of this service that does not describe its bytes earns
/// ([`crate::state::IntegrityRejection::ChecksumMismatch`], named for the algorithm whose
/// header carried the value).
///
/// A catalogue, because which front end serves an operation is not a property of the request:
/// the superseded V1 metadata-table surface and every other operation the trait marks judge
/// the value ([`hint_is_judged_by_its_value`] asks this list and nothing else), so the two
/// behaviours stand side by side rather than one rule replacing the other.
pub const HINT_UNJUDGED_OPERATIONS: [&str; 4] = [
    "CreateBucketMetadataConfiguration",
    "UpdateBucketMetadataAnnotationTableConfiguration",
    "UpdateBucketMetadataInventoryTableConfiguration",
    "UpdateBucketMetadataJournalTableConfiguration",
];

/// Whether `operation` judges the VALUE of the algorithm hint against the enum its member
/// publishes — true for every operation the model marks with the request-checksum trait
/// except the ones [`HINT_UNJUDGED_OPERATIONS`] catalogues.
pub fn hint_is_judged_by_its_value(operation: &str) -> bool {
    !HINT_UNJUDGED_OPERATIONS.contains(&operation)
}

/// Whether `req` declares any request-payload integrity value at all — a `Content-MD5`, an
/// `x-amz-checksum-*` digest, or the algorithm of one.
///
/// The cheap question, asked first for every request this service serves: a request that
/// declares none has nothing to be held to, so neither the operation it addresses nor its
/// body is read ([`super::EmulatedService::override_operation`] asks this before resolving
/// either).
pub(super) fn declares_an_integrity_value(req: &RtRequest) -> bool {
    let prefix = crate::state::CHECKSUM_HEADER_PREFIX;
    req.headers().iter().any(|(name, _)| {
        name.eq_ignore_ascii_case(CONTENT_MD5_HEADER)
            || name.eq_ignore_ascii_case(SDK_CHECKSUM_ALGORITHM_HEADER)
            // `get` rather than a slice: the name is caller text, and a prefix taken by
            // index would be a panic on any value that is not the ASCII it is expected to
            // be. The family's other two headers (`-mode`, `-type`) match it too, which
            // costs one operation lookup and no judgement: neither carries a value this
            // module reads.
            || name
                .get(..prefix.len())
                .is_some_and(|candidate| candidate.eq_ignore_ascii_case(prefix))
    })
}

/// Why the integrity value `req` declared cannot be accepted when it addressed `operation`,
/// or `None` when the request may be served.
///
/// `None` for every operation the model does not mark with the request-checksum trait
/// ([`REQUEST_CHECKSUM_OPERATIONS`]): on such an operation these headers say nothing about
/// the request body, so no judgement of them would be a true statement.
///
/// The one reading of a request this module makes: a rejection it answers is REMEMBERED for
/// the length of that request ([`remember`]) and rendered from the note
/// ([`RefuseRequestChecksum`]), so the answer a caller gets is the verdict this reading
/// reached and the payload is digested once.
pub(super) fn refusal_of(
    operation: &str,
    req: &RtRequest,
) -> Option<crate::state::IntegrityRejection> {
    if !REQUEST_CHECKSUM_OPERATIONS.contains(&operation) {
        return None;
    }
    let rejection = rejection(operation, req);
    remember(operation, rejection.clone());
    rejection
}

thread_local! {
    /// Why the integrity value of the request this thread is serving cannot be accepted, and
    /// the operation it addressed, or `None` for a request whose declared value describes its
    /// payload — which is every request that declares none.
    ///
    /// The operation travels with the verdict because the document a refusal is rendered as
    /// spells its digests in the notation of the operation addressed
    /// (`crate::scaffolded::DECLARED_DIGEST_IN_HEX_OPERATIONS`), and the renderer below is
    /// handed the request rather than the route it was resolved from.
    ///
    /// Not state: a request-scoped note under the discipline its sibling keeps
    /// (`super::chunked_upload`), and here it is written in the one place that routes the
    /// refusal below ([`refusal_of`]) and read in the one place that renders it, within the
    /// same dispatch and on the thread that dispatch is running on. A request the routing seam
    /// does not refuse never reaches the reader, so it can never be answered another request's
    /// verdict.
    static VERDICT: RefCell<Option<(String, crate::state::IntegrityRejection)>> =
        const { RefCell::new(None) };
}

/// Record `rejection` as the verdict the request this thread is serving, addressed at
/// `operation`, earned.
fn remember(operation: &str, rejection: Option<crate::state::IntegrityRejection>) {
    let note = rejection.map(|rejection| (operation.to_string(), rejection));
    VERDICT.with(|verdict| *verdict.borrow_mut() = note);
}

/// The verdict the request this thread is serving earned, with the operation it addressed, or
/// `None` when it earned none.
fn verdict() -> Option<(String, crate::state::IntegrityRejection)> {
    VERDICT.with(|verdict| verdict.borrow().clone())
}

/// The rejection the integrity values of `req` earn when it addressed `operation`, judging
/// the VALUES against the payload only where no handler of this service already does
/// ([`CHECKSUM_VALUES_BOUND_TO_MEMBERS`]) and the hint's own value only where the operation
/// judges it ([`hint_is_judged_by_its_value`]).
///
/// The three conditions in the order S3 reads them: a value the member's enum does not
/// publish names no algorithm at all, so it is read before anything is asked about the
/// payload; then a request that declares an algorithm and no value for it carries nothing to
/// compare, so it too is refused before the payload is digested.
fn rejection(operation: &str, req: &RtRequest) -> Option<crate::state::IntegrityRejection> {
    // The HEADER before anything it says about the payload: a value the member's enum does not
    // publish names no algorithm, so neither the value it declares nor the one it fails to
    // declare can be judged — there is nothing S3 would compute to compare against. On an
    // operation that does not read the hint at all this condition is not asked: what such a
    // request declared is the digest it carried, judged below, and the hint names the header
    // that digest arrived on and nothing more ([`HINT_UNJUDGED_OPERATIONS`]).
    if hint_is_judged_by_its_value(operation) && names_an_unpublished_algorithm(req) {
        if let Some(rejection) = unreadable_declared_checksum(req) {
            return Some(rejection);
        }
        return Some(crate::state::IntegrityRejection::UnpublishedChecksumAlgorithm);
    }
    let declared = declared_checksums(req);
    // "When you send this header, there must be a corresponding `x-amz-checksum` or
    // `x-amz-trailer` header sent" — and the value that CORRESPONDS to the header is the one
    // computed under the algorithm it names ([`carries_the_named_checksum`]), which is the only
    // value S3 could recompute to make the check the request asked for. So a request naming an
    // algorithm it supplied no value under is refused, and WHICH refusal it earns is what it
    // sent instead:
    //
    // * nothing at all — no `x-amz-checksum-*` value and no trailing one declared — states a
    //   check it never supplied, which is the condition that sentence is about, and
    // * a value under ANOTHER algorithm leaves the header naming an algorithm no value of the
    //   request was computed under, so what cannot be acted on is the header's own value, the
    //   same thing a value outside the published set leaves ([`names_an_unpublished_algorithm`]
    //   answers that one, and both carry one sentence).
    //
    // The second is a statement about the hint, so it is asked only of an operation that judges
    // the hint at all ([`hint_is_judged_by_its_value`]); one that does not read it serves such a
    // request and is judged by the digest it carried, which is recomputed below.
    if names_an_algorithm(req) && !carries_the_named_checksum(req) {
        if declared.declared_count() == 0 && !declares_a_trailing_checksum(req) {
            return Some(crate::state::IntegrityRejection::DeclaredAlgorithmWithoutChecksum);
        }
        if hint_is_judged_by_its_value(operation) {
            if let Some(rejection) = unreadable_declared_checksum(req) {
                return Some(rejection);
            }
            return Some(crate::state::IntegrityRejection::ChecksumAlgorithmUnmatchedByValue);
        }
    }
    if CHECKSUM_VALUES_BOUND_TO_MEMBERS.contains(&operation) {
        return None;
    }
    // The PAYLOAD as it was received, which is what the declared digest is a statement about.
    // A body this process could not buffer is left unjudged: no comparison is possible, so
    // neither answer would be a true statement about the value.
    let body = req.body().bytes()?;
    crate::state::verify_declared_integrity(content_md5(req), &declared, body).err()
}

/// The rejection a value `req` DECLARED earns for not being a digest AT ALL — text that is not
/// Base64 of the width its algorithm's digest has — or `None` when every value it carried could
/// be the digest of something.
///
/// Asked ahead of every refusal this module words about the algorithm HINT, and only there: a
/// value S3 cannot read is a value the request could not state, where the hint naming an
/// algorithm S3 cannot act on is a statement about a value that IS one — so the refusal names
/// the header that carried the unreadable value
/// ([`crate::state::IntegrityRejection::MalformedChecksum`] names it, through
/// `crate::state::checksum_header_name`) rather than the header that named the algorithm. The
/// FIRST such value in the model's own member order answers, the way S3's document reports one
/// fault.
///
/// The shape itself is the one every declared checksum of this service is judged by
/// (`crate::state::verify_declared_checksum_shape`), so this cannot find a different verdict
/// from the handlers that judge their own members. The `Content-MD5` is not among them: it
/// carries no algorithm for the hint to correspond to, and what a request states in it is
/// judged with the payload.
fn unreadable_declared_checksum(req: &RtRequest) -> Option<crate::state::IntegrityRejection> {
    declared_checksums(req)
        .pairs()
        .into_iter()
        .find_map(|(algorithm, declared)| {
            crate::state::verify_declared_checksum_shape(algorithm, declared?).err()
        })
}

/// Whether `req` declared the algorithm its request checksum is computed under at all — that
/// is, whether it sent [`SDK_CHECKSUM_ALGORITHM_HEADER`], whatever algorithm the value names.
///
/// The model states the condition about the header being SENT: "when you send this header,
/// there must be a corresponding `x-amz-checksum` or `x-amz-trailer` header sent"
/// (`PutObjectRequest$ChecksumAlgorithm`) — so a request that sent it owes a value whichever
/// algorithm it named.
///
/// WHICH algorithm it named is judged by [`names_an_unpublished_algorithm`], against the set
/// the member publishes, and by [`carries_the_named_checksum`], against the value the request
/// carried — the value being what S3 recomputes: "if you provide an individual checksum, Amazon
/// S3 ignores any provided ChecksumAlgorithm parameter" (the same member), which is why a
/// request carrying the named algorithm's checksum beside another's is served and judged by the
/// digests it sent.
fn names_an_algorithm(req: &RtRequest) -> bool {
    header(req, SDK_CHECKSUM_ALGORITHM_HEADER).is_some()
}

/// Whether the algorithm `req` named in [`SDK_CHECKSUM_ALGORITHM_HEADER`] is outside the set
/// the member's own enum publishes — the one thing about that value this service judges.
///
/// The header binds a `ChecksumAlgorithm` member on every operation the model marks with the
/// request-checksum trait ([`REQUEST_CHECKSUM_OPERATIONS`]), and that member is an enum, so
/// the values it may carry are exactly the ones the enum declares
/// ([`crate::ops::types::CHECKSUM_ALGORITHM_VALUES`], which
/// `smithy_query(query="shape",shape="ChecksumAlgorithm")` publishes). A value outside them
/// names no algorithm a digest of the payload could be computed under, so the integrity check
/// the request declared is one no service could perform and the request is refused
/// ([`crate::state::IntegrityRejection::UnpublishedChecksumAlgorithm`]) whatever else it
/// carries — a correct checksum under a published algorithm included, because the header still
/// asks for a check that cannot be made.
///
/// Read against the enum as the model spells it, value for value: these headers carry a
/// modelled enum value rather than free text, exactly as the other value-bounded headers of
/// this service do (`crate::service::wire` judges `x-amz-storage-class` and `x-amz-acl` the
/// same way). Asked only of an operation that judges the value at all
/// ([`hint_is_judged_by_its_value`]); where it is not asked, the digest the request carried is
/// what decides the answer.
///
/// A header the request sent EMPTY declares no value at all ([`header`] reads it as absent),
/// so it names no unpublished algorithm here any more than it names a published one above.
///
/// The value is read against the enum CASE-INSENSITIVELY, for the reason the fold ahead of the
/// codec states (`crate::service::wire`'s `MODE_HEADER_VALUES`): the header names which digest
/// the client computed rather than a case-sensitive identifier, the ten spellings the enum
/// publishes differ in more than case, and S3 serves the algorithm the client named however it
/// cased it — so the value the codec is handed and the value judged here are read one way.
fn names_an_unpublished_algorithm(req: &RtRequest) -> bool {
    header(req, SDK_CHECKSUM_ALGORITHM_HEADER).is_some_and(|named| {
        !crate::ops::types::CHECKSUM_ALGORITHM_VALUES
            .iter()
            .any(|published| published.eq_ignore_ascii_case(named))
    })
}

/// Whether `req` carries the checksum of the algorithm its [`SDK_CHECKSUM_ALGORITHM_HEADER`]
/// NAMES — the value the model calls the corresponding one: "when you send this header, there
/// must be a corresponding `x-amz-checksum` or `x-amz-trailer` header sent"
/// (`PutObjectRequest$ChecksumAlgorithm`).
///
/// Two ways to carry it, the two that sentence names: the algorithm's own
/// `x-amz-checksum-<algorithm>` header ([`crate::state::checksum_header_name`] spells it), or a
/// framed body whose `x-amz-trailer` declares that very header as the trailing one — the value
/// then arrives after the payload and is judged where the body is still framed
/// ([`super::chunked_upload`]).
///
/// The algorithm is read case-insensitively, as the hint's value is everywhere in this module,
/// and a request that named no algorithm at all carries nothing to correspond to it, which is
/// what the `None` answers.
fn carries_the_named_checksum(req: &RtRequest) -> bool {
    let Some(named) = header(req, SDK_CHECKSUM_ALGORITHM_HEADER) else {
        return false;
    };
    let corresponding = crate::state::checksum_header_name(named);
    if header(req, &corresponding).is_some() {
        return true;
    }
    header(req, super::chunked_upload::TRAILER_HEADER)
        .is_some_and(|trailing| trailing.eq_ignore_ascii_case(&corresponding))
}

/// Whether `req` declares that its checksum travels in the TRAILER of a framed body, which
/// satisfies the model's "there must be a corresponding `x-amz-checksum` or `x-amz-trailer`
/// header sent" exactly as an up-front value does — the trailing value is judged where the
/// body is still framed ([`super::chunked_upload`]).
fn declares_a_trailing_checksum(req: &RtRequest) -> bool {
    header(req, super::chunked_upload::TRAILER_HEADER).is_some()
}

/// The `Content-MD5` `req` declared, when it declared one.
fn content_md5(req: &RtRequest) -> Option<&str> {
    header(req, CONTENT_MD5_HEADER)
}

/// The ten `x-amz-checksum-*` values `req` declared, as the store's one mapping from
/// algorithm to member reads them ([`crate::state::DeclaredChecksums`]) — the same structure
/// the three operations that bind those members hand over, so one request is judged by one
/// rule whether the value arrived on a bound member or on a bare header.
fn declared_checksums(req: &RtRequest) -> crate::state::DeclaredChecksums<'_> {
    let value = |algorithm: &str| header(req, &crate::state::checksum_header_name(algorithm));
    crate::state::DeclaredChecksums {
        crc32: value("CRC32"),
        crc32c: value("CRC32C"),
        crc64nvme: value("CRC64NVME"),
        sha1: value("SHA1"),
        sha256: value("SHA256"),
        sha512: value("SHA512"),
        md5: value("MD5"),
        xxhash64: value("XXHASH64"),
        xxhash3: value("XXHASH3"),
        xxhash128: value("XXHASH128"),
    }
}

/// The value of one header of `req`, trimmed, and `None` for a header the request did not
/// send or sent empty — an empty header declares no value at all.
fn header<'r>(req: &'r RtRequest, name: &str) -> Option<&'r str> {
    req.headers()
        .get(name)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// The operation that answers the refusal: the code, status and sentence the integrity values
/// of the request being served earned, rendered in this service's own envelope exactly as the
/// framing and trailer refusals of a streamed body are
/// ([`super::chunked_upload::RefuseMalformedTrailer`]).
pub struct RefuseRequestChecksum {
    /// This service's own protocol: the envelope every refusal of this service goes out in.
    protocol: UnwrappedXmlRestXml,
}

impl RefuseRequestChecksum {
    /// Build the refusal operation. INFALLIBLE, and it holds no state: WHAT it answers is the
    /// request-scoped verdict the request being served earned ([`refusal_of`]).
    pub fn new() -> Self {
        Self {
            protocol: UnwrappedXmlRestXml::new(),
        }
    }

    /// The envelope for `rejection`: the code, the status and the sentence it publishes, plus
    /// the members S3's document carries for that condition — written through the one renderer
    /// that can carry them ([`crate::scaffolded::UnmodeledWithDetail`]), so this seam and the
    /// handlers that compare their own values answer one condition with one document
    /// ([`crate::scaffolded::ErrorDetail::of_integrity`] decides which members).
    fn refusal(
        &self,
        operation: &str,
        rejection: &crate::state::IntegrityRejection,
    ) -> Option<RtResponse> {
        let message = rejection.to_string();
        match crate::scaffolded::ErrorDetail::of_integrity(operation, rejection) {
            Some(detail) => self
                .protocol
                .serialize_error(
                    &crate::scaffolded::UnmodeledWithDetail { message, detail },
                    &crate::scaffolded::UNMODELED_SCHEMA,
                    rejection.code(),
                    rejection.status(),
                )
                .ok(),
            None => self
                .protocol
                .serialize_error(
                    &crate::scaffolded::Unmodeled {
                        code: rejection.code(),
                        status: rejection.status(),
                        message,
                    },
                    &crate::scaffolded::UNMODELED_SCHEMA,
                    rejection.code(),
                    rejection.status(),
                )
                .ok(),
        }
    }
}

impl Default for RefuseRequestChecksum {
    fn default() -> Self {
        Self::new()
    }
}

impl ErasedOperation for RefuseRequestChecksum {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let _ = ctx;
            // The verdict the routing seam reached for THIS request ([`refusal_of`]), rather
            // than a second reading of the same bytes: one request is judged once, so what is
            // answered cannot differ from what routed it here and the payload is digested once.
            let rendered =
                verdict().and_then(|(operation, rejection)| self.refusal(&operation, &rejection));
            match rendered {
                Some(response) => response,
                // Reached only if the note is gone or the serializer failed on a published code
                // and a published sentence; the request keeps the framework's own answer rather
                // than panicking in the request path.
                None => svc.definition().routing_error_response(req),
            }
        })
    }
}
