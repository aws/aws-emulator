// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-s3-amazons3` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Six opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. The default returns `None`, so every request resolves through the
//!   generated routing table. Return `Some(op)` to route one yourself.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. S3 answers every one of them with one of its OWN
//!   error codes (see `s3_refusal`), never the framework's generic
//!   `ValidationException`, because a client branches on the S3 code.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. Every one of them keeps the framework's default: the
//!   requests this service serves that no routing-table entry claims are resolved to
//!   operations of their own at `override_operation` instead (the browser-form upload, the
//!   website endpoint and the SELECT data plane, [`select_object_content`]), which is the one
//!   seam that can answer them from the store and from the calling principal.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//! - `override_protocol` — the codec the modeled sequence reads and answers in.
//!   The default returns `None`, serving the model-derived protocol; THIS service
//!   returns [`wire::UnwrappedXmlRestXml`], the model's own restXml with the
//!   envelope-free output document the model marks `s3UnwrappedXmlOutput`.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.
//!
//! ## The one refusal this service answers in its OWN envelope
//!
//! An AUTHENTICATION refusal is the exception, and it is why this file implements
//! [`smithy_server_runtime::ErasedServiceDefinition`] over the generated entry rather than
//! handing the entry back bare: every model-derived datum is delegated to the entry
//! unchanged, and the one method that is not is `refusal_response`, the renderer the
//! framework calls for a caller authentication refused. The `override_refusal` seam cannot
//! word that one, because the answer it returns is a code and a sentence — and S3's
//! authentication refusals differ from the framework's rendering in two further ways that a
//! client reads: the STATUS (a presigned URL whose query string cannot be used is a `400`,
//! not a `403`) and the ELEMENTS (a signature mismatch carries the SigV4 signing
//! diagnostics beside its code and message). [`sigv4`] holds that rule; a refusal it
//! declines to word still renders through the entry's own protocol-correct default.

// The absolute URL this service ANNOUNCES for a bucket or an object a caller addresses next —
// rooted on the endpoint serving the request rather than on one of AWS's own hosts — see
// `service/announced_url.rs`.
pub mod announced_url;
// What AUTHORIZES one request: the bucket's own policy, evaluated with the condition keys
// the request carries, and the account the request says owns the bucket — see
// `service/authorization.rs`.
pub mod authorization;
// What this service answers the CORS PREFLIGHT — the `OPTIONS` a browser sends before a
// cross-origin call — from the bucket's own cors configuration; see
// `service/cors_preflight.rs`.
pub mod cors_preflight;
// The refusal a request earns for naming MORE THAN ONE sub-resource of the resource it
// addressed, which names no single operation — see `service/conflicting_subresources.rs`.
pub mod conflicting_subresources;
// The refusal a call that REMOVES a bucket configuration addressed by an id answers an id that
// is not one with — see `service/configuration_id.rs`.
pub mod configuration_id;
// What the SUB-RESOURCE a request selects says about its own address: the METHOD it was used
// with, and whether that resource is addressed by a version id at all — see
// `service/subresource_addressing.rs`.
pub mod subresource_addressing;
// The refusal a request earns for the REGION its SigV4 credential scope names, when that is
// not the Region whose endpoint the request reached — see
// `service/credential_scope_region.rs`.
pub mod credential_scope_region;
// The redirect a request earns for addressing a bucket that ANOTHER Region's endpoint serves —
// see `service/bucket_region_redirect.rs`.
pub mod bucket_region_redirect;
// How the body of a write ARRIVED — the `aws-chunked` framing an SDK streams an object's
// bytes in, and the checksum trailer it declares — see `service/chunked_upload.rs`.
pub mod chunked_upload;
// The calls on the CONTENTS of an object, which CloudTrail delivers as DATA events into the
// bucket of every trail whose event selectors admit them — see `service/data_events.rs`.
pub mod data_events;
// Where a long digest over an object's bytes runs, which is not the thread the runtime serves
// other requests on — see `service/digest_work.rs`.
pub mod digest_work;
// The calls that ADMINISTER a bucket, which CloudTrail records in the account's event history
// where `LookupEvents` reports them — see `service/management_events.rs`.
pub mod management_events;
// The operations a DIRECTORY bucket does not serve, and the refusal a request addressing one
// of them earns — see `service/directory_bucket.rs`.
pub mod directory_bucket;
// The S3 Express session token a Zonal endpoint request presents, and what it authorizes —
// see `service/express_session.rs`.
pub mod express_session;
// The refusal a request naming an EXPECTED BUCKET OWNER that is no account id at all earns,
// for every operation of this service that carries the header — see
// `service/expected_bucket_owner.rs`.
pub mod expected_bucket_owner;
// The refusal a request addressing a bucket by a name S3 can address no bucket by earns, for
// every operation of this service but the create — see `service/invalid_bucket_name.rs`.
pub mod invalid_bucket_name;
// How a request whose credential travels among its OWN query parameters — the
// `AWSAccessKeyId` / `Signature` / `Expires` presentation of a presigned URL, which no
// authenticator registered with the framework can read — is authenticated by this service
// itself; see `service/legacy_query_credential.rs`.
pub mod legacy_query_credential;
// What an update of one of an S3 Metadata configuration's tables must satisfy about the
// configuration's journal table — see `service/metadata_tables.rs`.
pub mod metadata_tables;
// What an object WRITE must satisfy about the key it names and the class it asks for, before
// anything is stored — see `service/object_write.rs`.
pub mod object_write;
// The one thing a request's URI PATH must satisfy before it addresses anything: its relative
// segments may not climb above the root — see `service/path_above_root.rs`.
pub mod path_above_root;
// Whether every identity a bucket policy grants to is one this account's IAM can resolve —
// see `service/policy_principals.rs`.
pub mod policy_principals;
// The refusal a call on one MULTIPART UPLOAD earns for stating no object key at all, which
// the model's routing table would otherwise resolve to the bucket-level operation bound to
// the same method and bare path — see `service/upload_without_a_key.rs`.
pub mod upload_without_a_key;
// What the BROWSER-FORM upload of an object is — the `POST` of a `multipart/form-data`
// document to a bucket, which no modelled operation is bound to — see
// `service/post_object.rs`.
pub mod post_object;
// WHO a signed request speaks for, and whether the identity-based documents in force on that
// principal and the bucket's own policy let it perform the action it asks for — see
// `service/request_authorization.rs`.
pub mod request_authorization;
// The integrity value a request declares over its own PAYLOAD, and the refusal a value that
// does not describe that payload earns — see `service/request_checksum.rs`.
pub mod request_checksum;
// What a call is refused for AHEAD of its request document, for the operations that publish
// such a refusal — see `service/ahead_of_the_document.rs`.
pub mod ahead_of_the_document;
// The refusal a request DOCUMENT this service's published schema cannot READ earns, ahead of
// the framework's own sequence — see `service/readable_document.rs`.
pub mod readable_document;
// The `AWS/S3` request metrics a bucket's own metrics configurations publish about the
// requests this service serves on its objects — see `service/request_metrics.rs`.
pub mod request_metrics;
// What this service answers a request addressed to the S3 SELECT data plane, which no
// modelled operation is bound to — see `service/select_object_content.rs`.
pub mod select_object_content;
// The header values the request being served SENT, as the bytes it sent them, for the ones its
// routing copy cannot carry as text — see `service/sent_header_bytes.rs`.
mod sent_header_bytes;
// WHO produced an answer of this service, which every answer of it names in its `Server` — see
// `service/server_header.rs`.
pub mod server_header;
pub mod sigv4;
// What this service checks about a SigV4-SIGNED request beyond comparing its signature — the
// coverage of its `x-amz-` headers by the signed-header list, the digest its payload declared,
// and the canonical form of a signed header's value — see `service/sigv4_verification.rs`.
pub mod sigv4_verification;
// Whether a request that names NO service at all is one only this API could have addressed,
// which is what an UNSIGNED caller of this service presents — see
// `service/unattributed_claim.rs`.
pub mod unattributed_claim;
// How a request presenting NO credential — the ANONYMOUS caller, which Amazon S3 serves what a
// bucket grants to everyone — is ADMITTED and then authorized, rather than refused for a
// signature it never carried; see `service/unsigned_request.rs`.
pub mod unsigned_request;
// The WEBSITE ENDPOINT a bucket configured for static website hosting is served on, which is
// a different endpoint from the REST API's — see `service/website_endpoint.rs`.
pub mod website_endpoint;
// The refusal a request presenting a session credential whose PRINCIPAL is gone earns, at
// credential resolution and before any policy is read — see
// `service/withdrawn_credential.rs`.
pub mod withdrawn_credential;
pub mod wire;

use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, OperationRoutingTable,
    Refusal, Refused, ServerHttpProtocol, Service, ServiceIdentity,
};
use std::borrow::Cow;
use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use aws_smithy_schema_server::protocol::ServerProtocol;
use aws_smithy_schema_server::ProtocolError;

use wire::UnwrappedXmlRestXml;

/// The first URI path segments another emulated service that SHARES S3's `s3` SigV4
/// signing name owns, and which S3 must therefore not claim.
///
/// S3's own modeled path space cannot discriminate: every bucket/object operation binds
/// `/{Bucket}` or `/{Bucket}/{Key+}`, a path LABEL that matches ANY first segment, which
/// is why the generated `crate::ROUTE_PATH_SEGMENTS` is EMPTY ("no constraint") for this
/// service. S3 Control
/// (`services/service-com-amazonaws-s3control-awss3controlservicev20180820`) signs as
/// `s3` too — `smithy_query(query="service_info")` on its model reports sigv4Name `s3`
/// with endpointPrefix `s3-control` — and binds EVERY one of its operations under the
/// single literal first segment below (`/v20180820/bucket/{Bucket}`, `/v20180820/jobs`,
/// `/v20180820/accesspoint`, …). Excluding that one segment is what leaves exactly one
/// claimant for every request signed for `s3`, instead of two and a
/// `500 AmbiguousService` for both.
///
/// AWS itself separates the two by endpoint host, which an emulator cannot use: a client
/// configured with one local endpoint URL sends the same `Host` for both services. The
/// one request this costs is a bucket literally NAMED `v20180820`, which is the narrowest
/// possible loss and strictly better than refusing every `s3` request.
const PEER_PATH_SEGMENTS: &[&str] = &["v20180820"];

/// The SigV4 signing name the S3 Express One Zone surface of this model is signed for.
///
/// A client that has taken a session on a directory bucket signs its Zonal endpoint calls
/// for `s3express` (the endpoint ruleset's signing name for a directory bucket), not for
/// `s3` — the emulator's own signature verification already treats the two as one family —
/// so a request carrying that scope is this service's, and is claimed as such.
pub(crate) const S3_EXPRESS_SIGNING_NAME: &str = "s3express";

/// The SigV4 signing name the GENERAL PURPOSE surface of this model is signed for: this
/// service's own, as the generated identity carries it from the model's `sigv4Name`
/// (`smithy_query(query="service_info")`). Pinned against that identity by this file's own
/// test, so the two cannot drift.
pub(crate) const S3_SIGNING_NAME: &str = "s3";

/// The signing names a session vended on a directory bucket authenticates requests for: both
/// names this service claims a request under ([`EmulatedService::can_handle`]), because an
/// SDK signs a Zonal endpoint call for `s3express` while the general purpose surface of the
/// same model is signed for `s3`.
///
/// Recorded with every vended session in the register every service reads to resolve a
/// presented credential
/// ([`::service_common::data_plane_session_credentials`]), which is what makes such a
/// credential resolve to nothing at the endpoint of any OTHER service while this service goes
/// on accepting it and narrows it to the one bucket itself ([`express_session`]).
pub(crate) const ZONAL_SESSION_SIGNING_NAMES: [&str; 2] =
    [S3_SIGNING_NAME, S3_EXPRESS_SIGNING_NAME];

/// Whether `req`'s SigV4 credential scope names the S3 EXPRESS signing name
/// ([`S3_EXPRESS_SIGNING_NAME`]).
///
/// The scope is read through [`sigv4::request_credential_scope`], which reads it with the one parser
/// this whole emulator reads a credential scope with, so a truncated or malformed scope names
/// no endpoint at all. The signing name it carries is compared the way the framework's own
/// routing key compares one — trimmed and case-insensitively, so `S3Express` and `s3express`
/// name the same endpoint here and there.
///
/// It is what tells one endpoint of this model from another where the address cannot: a
/// client of this emulator reaches every endpoint under one host, and the S3 Express control
/// endpoint (`s3express-control.<region>.amazonaws.com`) and the general purpose one bind the
/// same method and path for two different operations.
fn signed_for_s3_express(req: &RtRequest) -> bool {
    sigv4::request_credential_scope(req).is_some_and(|scope| {
        scope
            .service
            .trim()
            .eq_ignore_ascii_case(S3_EXPRESS_SIGNING_NAME)
    })
}

/// The header a request announces the media type of its payload in.
const CONTENT_TYPE_HEADER: &str = "content-type";

/// Whether `parts` addresses its operation by RPC TARGET, which no operation of this service
/// is addressed by.
///
/// This model's protocol is `restXml` (`smithy_query(query="service_info")`), which addresses
/// every operation by a method and a path, so a request carrying an RPC target names an
/// operation of another service's protocol — whatever its host or its credential reads as to
/// the rule that claims a virtual-hosted address ([`EmulatedService::can_handle`]).
fn names_an_rpc_operation(parts: &http::request::Parts) -> bool {
    parts.headers.contains_key(RPC_TARGET_HEADER)
}

/// The header an RPC protocol of this SDK names the operation a request addresses in.
const RPC_TARGET_HEADER: &str = "x-amz-target";

/// The first `/`-separated segment of `path`, or `None` for a path with no non-empty
/// first segment (`"/"`, `""`).
fn first_path_segment(path: &str) -> Option<&str> {
    let segment = path.trim_start_matches('/').split('/').next()?;
    (!segment.is_empty()).then_some(segment)
}

/// Whether `parts` is a PRESIGNED address ANOTHER data plane of this emulator published: its
/// SigV4 credential travels in the QUERY STRING, the form a presigned address carries it in
/// (`emulator_server::service_from_sigv4_query`, the same reading the front door resolves such
/// a request's routing key by), and its path is under the namespace this emulator addresses
/// its own data planes at ([`addresses_this_emulators_own_namespace`]).
///
/// Several services of this emulator hand a caller a presigned address to fetch an OBJECT from
/// later, and such an address states THIS store's signing name in its credential scope,
/// because that is what a presigned object address is. The routing key the front door resolves
/// for a fetch of one is therefore `s3`, and claiming it here would leave TWO claimants for an
/// address only the publishing plane serves — which the router answers `500 AmbiguousService`
/// for. The reserved namespace is what tells the two apart: no bucket of any account is
/// addressed under it, so a path under it belongs to the plane it names, exactly as it does
/// for the unsigned claim below.
fn addresses_another_planes_presigned_object(parts: &http::request::Parts) -> bool {
    ::emulator_server::service_from_sigv4_query(&parts.uri).is_some()
        && first_path_segment(parts.uri.path())
            .is_some_and(|segment| addresses_this_emulators_own_namespace(&sigv4::percent_decoded(segment)))
}

/// Whether `parts` addresses the path space of a peer service listed in
/// `peer_segments`. Matching is EXACT segment equality, deliberately never a prefix test:
/// a bucket named `v20180820-logs` is S3's, not the peer's.
fn addresses_peer_path(parts: &http::request::Parts, peer_segments: &[&str]) -> bool {
    match first_path_segment(parts.uri.path()) {
        Some(segment) => peer_segments.contains(&segment),
        // The ROOT path (`GET /?x-id=ListBuckets`) is S3's own; no peer claims it.
        None => false,
    }
}

/// The shortest and longest a general purpose bucket's name may be: "Bucket names must be
/// between 3 (min) and 63 (max) characters long" (Amazon S3 User Guide, *Bucket naming
/// rules*).
const BUCKET_NAME_CHARS: ::std::ops::RangeInclusive<usize> = 3..=63;

/// Whether `label` is SHAPED like a bucket name: "Bucket names can consist only of
/// lowercase letters, numbers, dots (.), and hyphens (-)", between 3 and 63 characters, and
/// must "begin and end with a letter or number" (same rules).
///
/// A shape test, not a claim that any such bucket exists: it is what tells a host whose
/// first label could be a bucket from one whose first label is an endpoint's own
/// (`s3.us-east-1.amazonaws.com`, whose `s3` is two characters).
///
/// `pub(crate)`: the copy-source reader asks the same question of the bucket half of an
/// `x-amz-copy-source` ([`crate::state::parse_copy_source`]), so one rule decides which
/// text can be a bucket name wherever this service reads one out of a request.
pub(crate) fn bucket_name_shaped(label: &str) -> bool {
    let allowed = |character: char| {
        character.is_ascii_lowercase() || character.is_ascii_digit() || matches!(character, '.' | '-')
    };
    let alphanumeric = |character: char| character.is_ascii_lowercase() || character.is_ascii_digit();
    BUCKET_NAME_CHARS.contains(&label.len())
        && label.chars().all(allowed)
        && label.chars().next().is_some_and(alphanumeric)
        && label.chars().next_back().is_some_and(alphanumeric)
}

/// The shortest and longest a bucket name may be for S3 to ADDRESS a bucket by it: "bucket
/// names must be between 3 and 255 characters long" (Amazon S3 User Guide, *Bucket naming
/// rules*, the legacy US East (N. Virginia) rules).
const ADDRESSABLE_BUCKET_NAME_CHARS: ::std::ops::RangeInclusive<usize> = 3..=255;

/// Whether `name` is a name Amazon S3 can ADDRESS a bucket by at all.
///
/// The syntax a bucket name has to have for a request to be ABOUT a bucket — the two sentences
/// of the legacy US East (N. Virginia) naming rules that are about the TEXT of a name: between
/// [`ADDRESSABLE_BUCKET_NAME_CHARS`] characters and made of "uppercase letters, lowercase
/// letters, numbers, periods (.), hyphens (-), and underscores (_)". Those rules are the WIDER
/// set: a bucket created under them still exists and only a path-style request can address it,
/// so S3 cannot refuse the name a request addresses it by. A name outside that set names no
/// bucket in any account, so a request carrying one is refused for the NAME
/// ([`wire::UnwrappedXmlRestXml::invalid_bucket_name_violation`]) rather than answered about
/// a bucket that is merely absent.
///
/// Every OTHER sentence of the naming rules is about the name a bucket may be CREATED under and
/// is NOT read here — which character a name may begin and end with, two adjacent periods, a
/// name formatted as an IP address, the reserved prefixes and suffixes: recorded behaviour
/// answers a configuration read of such a name about the BUCKET, which is not there, and only a
/// name outside the two sentences above about the NAME. A name is addressed as a host name only
/// where it is DNS-compliant, and the path-style form addresses the rest.
///
/// The rules a bucket may be CREATED under today are narrower in every direction — lowercase
/// only, between 3 and 63 characters, no underscore, each label beginning and ending with a
/// letter or a number, no IP-address form, no reserved prefix or suffix: `CreateBucket` applies
/// those to the name it is asked to mint, through the one reading every service in this
/// workspace judges a caller-supplied bucket name by
/// (`service_common::s3_bucket_name::is_well_formed`). A name no new bucket may carry is
/// still a name an existing bucket can be addressed by, so a read of it is answered about
/// the bucket rather than about the name.
///
/// `pub`: this is the question the wire layer asks of the bucket EVERY request addresses, and
/// `tests/all/general_purpose_bucket_names.rs` asks it to tell which of the two answers a
/// name earns.
pub fn names_a_bucket(name: &str) -> bool {
    name.bytes().all(|byte| {
        byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-' || byte == b'_'
    }) && ADDRESSABLE_BUCKET_NAME_CHARS.contains(&name.len())
}

/// Whether `segment` is the namespace THIS EMULATOR addresses its own data planes under rather
/// than a bucket of this service (`service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE`,
/// which is the marker a bucket's website surface is served behind on this emulator's own
/// endpoint — see [`website_endpoint::website_plane_prefix`]).
///
/// The syntax S3 can address a bucket by admits the segment ([`names_a_bucket`]), because a
/// bucket name may carry an underscore; what it does not admit is this emulator's own reserved
/// namespace, which no bucket of any account is reached under. It is read wherever an ADDRESS
/// alone says whose request it is — an UNSIGNED request's claim below, and a PRESIGNED object
/// address another plane of this emulator published
/// ([`addresses_another_planes_presigned_object`]): everything under that namespace belongs to
/// the plane it names.
fn addresses_this_emulators_own_namespace(segment: &str) -> bool {
    segment == ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE
}

/// The bucket a request names in the `{Bucket}` label of `path`, as the request spelled it —
/// decoded the way the codec decodes a path label.
///
/// `path` is the request's address in the PATH-STYLE form every route of this service is
/// bound in ([`EmulatedService::path_style_path`]), so a virtual-hosted-style request — whose
/// bucket is the first label of its host and whose path is the KEY alone — names the same
/// bucket a path-style one does. `None` for a path that carries no such segment, which is the
/// service root (`GET /?x-id=ListBuckets`).
///
/// The one reading the name-refusal seam and the operation that answers it share
/// ([`invalid_bucket_name`]), so the name judged and the name the envelope reports cannot
/// differ.
pub(crate) fn addressed_bucket_name(path: &str) -> Option<String> {
    first_path_segment(path).map(sigv4::percent_decoded)
}

/// Whether the store in `engine` holds a bucket named `name`.
///
/// One reader for the two places that ask — this service's own seams and the wire layer's
/// address normalization — so they cannot disagree about which names are buckets.
fn holds_bucket_in<Eng: Send + Sync + 'static>(engine: &Eng, name: &str) -> bool {
    crate::state::service_state(engine)
        .is_some_and(|state| state.lock().bucket(name).is_some())
}

/// The bucket an ADDRESS reaches: the bucket itself when this emulator holds one under that
/// name, else the bucket the ACCESS POINT that address reaches fronts — "Amazon S3 access
/// points are named network endpoints that are attached to buckets that you can use to
/// perform S3 object operations" (Amazon S3 User Guide, *Managing data access with Amazon S3
/// access points*), so an address that names an access point addresses the bucket behind it.
/// `None` for an address that reaches neither.
///
/// [`crate::state::access_points`] carries WHICH addresses reach one access point. One
/// reader for every seam that resolves an address — this service's own seams and the wire
/// layer's — so they cannot disagree about which bucket a request reaches. Read-only, and
/// it holds no guard when it answers.
fn addressed_bucket_in<Eng: Send + Sync + 'static>(engine: &Eng, address: &str) -> Option<String> {
    if holds_bucket_in(engine, address) {
        return Some(address.to_string());
    }
    crate::state::access_points::addressed_access_point_in(engine, address)
        .map(|route| route.bucket)
}

/// Whether the address `address` reaches a bucket this emulator holds at all — the question
/// above, asked for the ANSWER rather than for the bucket's name.
///
/// `pub(crate)`: this is the question the EXPECTED BUCKET OWNER guard of every operation is
/// judged against ([`authorization::expected_bucket_owner_refusal`] and
/// [`authorization::names_another_bucket_owner`] take the answer as their first argument,
/// because a bucket has an owner once it exists). A handler asks it through this one reader —
/// with no guard of the store held, and holding none when it answers — so the seams of this
/// service and its handlers cannot disagree about which addresses reach a bucket.
pub(crate) fn holds_addressed_bucket<Eng: Send + Sync + 'static>(
    engine: &Eng,
    address: &str,
) -> bool {
    addressed_bucket_in(engine, address).is_some()
}

/// Whether `host` carries a BUCKET as its first label, by shape alone: the label and what
/// REMAINS of the host behind it, for a host of at least two labels whose first could be a
/// bucket name.
///
/// Shape is not enough to decide the address — an endpoint's own first label can be
/// bucket-shaped (`s3-us-east-1.amazonaws.com`, `my-emulator.example.com`) — so
/// [`addressed_in_host`] is what resolves it, against the buckets this emulator holds and
/// against the endpoint the remainder names.
fn host_style_label(host: &str) -> Option<(&str, &str)> {
    let host = host.rsplit('@').next().unwrap_or(host);
    let (label, rest) = host.split_once('.')?;
    (!rest.is_empty() && bucket_name_shaped(label)).then_some((label, rest))
}

/// Whether `host` is an endpoint THIS EMULATOR is reached at: the LOOPBACK interface its
/// listeners are bound on — which is what a client configured with one local endpoint URL
/// dials, in any of that interface's spellings — or a host AWS itself publishes an endpoint
/// at.
///
/// What tells a virtual-hosted address from an endpoint whose own first label happens to
/// name a bucket: a virtual-hosted host is the bucket's label put IN FRONT of the endpoint
/// the client dials ([`addressed_in_host`]), so a remainder that is itself such an endpoint
/// is the mark of that form. Both readings are the tree's shared ones
/// (`service_common::data_plane_addressing::names_the_loopback_interface`, which takes the
/// loopback zone RFC 6761 reserves and a trailing root dot with it, and
/// `addresses_an_aws_endpoint`), so this service writes no second rule for which host is an
/// endpoint; neither reads the environment, so one address resolves one way wherever this
/// emulator runs.
fn names_a_served_endpoint(host: &str) -> bool {
    ::service_common::data_plane_addressing::names_the_loopback_interface(host)
        || ::service_common::data_plane_addressing::addresses_an_aws_endpoint(host)
}

/// The ADDRESS a VIRTUAL-HOSTED-STYLE request carries in the first label of `host`, when it
/// carries one — `addresses_a_bucket` answering whether a name is an address this emulator
/// serves a bucket's objects at (a bucket it holds, or an access point that fronts one; see
/// [`addressed_bucket_in`]).
///
/// "Both the virtual-hosted-style requests and the path-style requests are supported"
/// (`GetObject`'s own documentation): a path-style request carries the bucket as the first
/// segment of its path, and a virtual-hosted-style request carries it as the first label of
/// its host — `https://bucket-name.s3.region-code.amazonaws.com/key-name` — leaving the path
/// to be the key alone. Every AWS SDK's URL presigner writes the second form for an endpoint
/// addressed by name, so a client that reads an object through a presigned URL addresses it
/// that way.
///
/// WHICH form a request is in cannot be read off the host's shape alone, because an
/// endpoint's own first label may be bucket-shaped and an emulator's endpoint is reached
/// under a name nothing here knows. So it is resolved against the buckets this emulator
/// HOLDS: the first host label addresses a bucket when it names one of them.
///
/// A request names its bucket ONCE, so where the HOST names it the whole path is the KEY and
/// no segment of that path is read as a bucket — "the bucket name is part of the domain name"
/// in that form. Two things say the host names it:
///
/// * what REMAINS of the host behind the label is itself an endpoint this emulator is reached
///   at ([`names_a_served_endpoint`]), so the label was put in front of that endpoint; or
/// * the path's first segment addresses no bucket OTHER than the label's — a segment
///   addressing another bucket is the one reading under which the two halves of the address
///   contradict each other, and the path is where a path-style request names its bucket, so
///   such a host is read as an endpoint of its own whose first label happens to be a bucket's
///   name.
///
/// A path segment that is NOT read as the bucket is the first segment of the KEY, whatever
/// text it carries: reading it as the bucket a second time would consume one segment twice
/// and drop it from the key the request addressed — which is exactly what a key written under
/// a prefix named after a bucket carries, the convention a report or an export written back
/// into its own bucket is named by.
///
/// What a bucket-shaped host label naming a bucket this emulator does NOT hold resolves to
/// is not decided here: this answers `None` for it, and the seams that read an address
/// decide it between them — `tests/all/presigned_object_reads.rs` pins what a read of such
/// an address is answered (`NoSuchBucket`, the code Amazon S3 answers a bucket that does not
/// exist with, about the bucket the HOST named).
///
/// A bucket whose own name carries DOTS is addressed the same way, and its name is then several
/// labels of the host rather than one ([`dotted_address_in_host`]): "a bucket name can consist
/// of … lowercase letters, numbers, dots (.), and hyphens" (Amazon S3 User Guide, *Bucket naming
/// rules*), and such a bucket is served at `<bucket>.s3.<Region>.amazonaws.com` like any other,
/// so the whole of the name in front of the endpoint is the address.
///
/// The ONE-LABEL reading above LEADS, and the dotted one answers only for a host whose first
/// label addresses no bucket this emulator holds: the first label is what the framework resolves
/// a routing key from and what every other seam of this service reads, so a host whose first
/// label IS a bucket it holds is read as that bucket. Where the emulator holds both `a` and
/// `a.b`, `a.b.s3.<Region>.amazonaws.com` is therefore read as `a` with `b` as the first segment
/// of the key — the one place this reading is narrower than Amazon S3's, which resolves the
/// whole name in front of its endpoint label.
pub(crate) fn addressed_in_host<'h>(
    host: &'h str,
    path: &str,
    addresses_a_bucket: &dyn Fn(&str) -> bool,
) -> Option<&'h str> {
    if let Some((label, endpoint)) = host_style_label(host) {
        if addresses_a_bucket(label) {
            // The host IS the label put in front of an endpoint this emulator is reached at,
            // so the label is the bucket and the whole path is the key — whatever its first
            // segment names.
            if names_a_served_endpoint(endpoint) {
                return Some(label);
            }
            // Otherwise what the PATH addresses decides, and only a first segment reaching
            // ANOTHER bucket than the label does is read as the bucket. Compared as the request
            // spelled each: a bucket name needs no escaping in a host label or in a path
            // segment, so the two texts are comparable as they stand.
            let contradicts_the_host =
                |segment: &str| segment != label && addresses_a_bucket(segment);
            if first_path_segment(path).is_some_and(contradicts_the_host) {
                return None;
            }
            return Some(label);
        }
    }
    // The first label alone reaches no bucket, so what the host carries in front of an endpoint
    // may be a DOTTED bucket name rather than a label and a host behind it.
    dotted_address_in_host(host, addresses_a_bucket)
}

/// The ADDRESS a virtual-hosted-style request carries in the labels of `host` in front of an
/// endpoint this emulator is reached at, for an address of MORE THAN ONE label — a bucket whose
/// own name carries dots.
///
/// Read from the RIGHT, so the address is every label in front of the endpoint rather than the
/// first of them: a bucket named `logs.example.com` is served at
/// `logs.example.com.s3.<Region>.amazonaws.com`, and the LONGEST of this reading's candidates —
/// the longest prefix of the host that names an address this emulator serves a bucket at — is
/// the one the request addressed, since a shorter one would answer about a different bucket
/// whose name is a prefix of it. A host whose FIRST LABEL alone addresses a bucket never reaches
/// this reading at all: [`addressed_in_host`] takes that reading first, for the reason its own
/// documentation gives.
///
/// What makes the labels in front of a remainder an ADDRESS, in the order the three questions
/// are asked — each one bounding the work the next may do, because this runs at the ROUTING seam
/// on a `Host` the caller wrote:
///
/// * the whole value is a host at all, no longer than a DNS name may be
///   (`service_common::data_plane_addressing::is_host_shaped`, the tree's one reading of that
///   question), so the number of split points a crafted header can offer is bounded;
/// * the candidate is SHAPED like a bucket name ([`bucket_name_shaped`], which bounds it to the
///   63 characters a name may carry and admits no other character), which is the same bound the
///   one-label reading applies and costs no allocation;
/// * the remainder begins with Amazon S3's OWN endpoint label ([`names_the_s3_endpoint_label`])
///   and is an endpoint this emulator is reached at ([`names_a_served_endpoint`]) — a bucket's
///   dotted name is addressed in front of THIS service's endpoint, so no other host offers a
///   candidate at all, and the store is asked about one only then.
///
/// `None` for a host carrying no such address, which leaves the request addressed the way its
/// PATH names a bucket.
fn dotted_address_in_host<'h>(
    host: &'h str,
    addresses_a_bucket: &dyn Fn(&str) -> bool,
) -> Option<&'h str> {
    // Any userinfo in front of the host is no part of the name, exactly as it is not for the
    // one-label reading ([`host_style_label`]).
    let host = host.rsplit('@').next().unwrap_or(host);
    if !::service_common::data_plane_addressing::is_host_shaped(host) {
        return None;
    }
    let first = host.find('.')?;
    for (at, _) in host.rmatch_indices('.') {
        // An address of ONE label is the reading [`addressed_in_host`] already took.
        if at <= first {
            break;
        }
        let (address, rest) = host.split_at(at);
        if !bucket_name_shaped(address) {
            continue;
        }
        let Some(endpoint) = rest.strip_prefix('.') else {
            continue;
        };
        if names_the_s3_endpoint_label(endpoint)
            && names_a_served_endpoint(endpoint)
            && addresses_a_bucket(address)
        {
            return Some(address);
        }
    }
    None
}

/// Amazon S3's own endpoint LABEL, which every host it serves a bucket's objects under carries
/// in front of the Region and the zone: `<bucket>.s3.<Region>.amazonaws.com`.
const S3_ENDPOINT_LABEL: &str = "s3";

/// Whether the FIRST label of `endpoint` is Amazon S3's own ([`S3_ENDPOINT_LABEL`]): the label
/// itself, or that label carrying the Region or the Zonal surface behind it
/// (`s3-<region>`, `s3express-<zone>`), which are the spellings that service publishes an
/// endpoint host under.
///
/// What tells the labels in FRONT of a remainder — a dotted bucket name — from an ordinary host
/// whose own labels name no bucket, without asking the store about either.
fn names_the_s3_endpoint_label(endpoint: &str) -> bool {
    let label = endpoint.split('.').next().unwrap_or(endpoint);
    label == S3_ENDPOINT_LABEL
        || label
            .strip_prefix(S3_ENDPOINT_LABEL)
            .is_some_and(|rest| rest.starts_with('-') || rest.starts_with("express"))
}

/// Whether the routing key `key` the framework resolved NAMES the address `bucket` that a
/// request's host carries ([`addressed_in_host`]).
///
/// The framework reads that key off the FIRST LABEL of a host naming no service, so the key is
/// the whole address for a bucket whose name is one label and its first label for a bucket whose
/// name carries dots — one bucket's name being several labels of the host it is addressed at.
/// Comparing the key with that first label is therefore the same question for both, and still
/// keeps a request whose credential named ANOTHER service's key out of this reading.
fn key_names_the_addressed_bucket(key: &str, bucket: &str) -> bool {
    bucket.split('.').next() == Some(key)
}

/// `path` with `bucket` put back in front of it, which is the PATH-STYLE address of the same
/// object: a virtual-hosted-style request's path is the key alone, so the labels every
/// operation of this service binds (`/{Bucket}`, `/{Bucket}/{Key+}`) read it from here.
///
/// The one place the two address forms are reduced to one, so the request this service
/// ROUTES and the request it DESERIALIZES cannot disagree about which bucket was named.
pub(crate) fn path_with_bucket(bucket: &str, path: &str) -> String {
    match path {
        // `https://bucket.s3.amazonaws.com/` addresses the BUCKET itself (`HeadBucket`,
        // `ListObjects`), so its path-style form carries no trailing segment at all.
        "" | "/" => format!("/{bucket}"),
        path => format!("/{bucket}{path}"),
    }
}

/// Whether an ACCESS POINT's data plane serves a request of `method` whose path, after the
/// access point's own address, is `rest`.
///
/// An access point is "attached to [a bucket] that you can use to perform S3 object
/// operations" (Amazon S3 User Guide, *Managing data access with Amazon S3 access points*):
/// the objects of the bucket it fronts are its surface. So a request that addresses an OBJECT
/// through the access point reaches that bucket, and so does a GET or a HEAD of the access
/// point itself — the listings of its objects, and the HEAD that reports the bucket behind
/// it. A WRITE or a DELETE that names no object addresses no object of the access point at
/// all — creating a bucket, deleting one and writing its configuration are not an access
/// point's operations — so such a request is NOT resolved to the fronted bucket: it is
/// answered about the address it named, which is what keeps a bucket-level call made to an
/// access point from reaching the bucket behind it.
pub(crate) fn access_point_serves(method: &str, rest: &str) -> bool {
    if !rest.trim_start_matches('/').is_empty() {
        return true;
    }
    method.eq_ignore_ascii_case(http::Method::GET.as_str())
        || method.eq_ignore_ascii_case(http::Method::HEAD.as_str())
}

/// `path` with the bucket an ACCESS POINT fronts in front of the key, for a PATH-STYLE
/// request whose first segment is that access point's address (its ARN or its alias) rather
/// than a bucket's name — `resolve` answering which access point an address reaches.
///
/// `None` for a path whose first segment reaches no access point, and for a request that
/// access point's data plane does not serve ([`access_point_serves`]).
///
/// The ONE reading of that rewrite, so this service's own addressing seam
/// ([`EmulatedService::path_style_path`]) and the wire layer's
/// (`wire::UnwrappedXmlRestXml::path_style_path`) cannot drift on which bucket a request
/// reaches.
pub(crate) fn access_point_addressed_path(
    method: &str,
    path: &str,
    resolve: &dyn Fn(&str) -> Option<crate::state::access_points::AccessPointRoute>,
) -> Option<String> {
    let segment = first_path_segment(path)?;
    let rest = &path[path.find(segment)? + segment.len()..];
    if !access_point_serves(method, rest) {
        return None;
    }
    let route = resolve(&sigv4::percent_decoded(segment))?;
    Some(path_with_bucket(&route.bucket, rest))
}

/// Whether `uri` carries a LEGACY presigned URL's credential: the access key id, the
/// signature and the expiry, all three required — "`AWSAccessKeyId`, `Signature` and
/// `Expires`" (AWS General Reference, *Authenticating requests: using query parameters*) —
/// which is the shape that makes a request a legacy presigned S3 URL rather than any other
/// unroutable request. The signing scope of that form names no service, which is why such a
/// request resolves no routing key at all.
///
/// Asked of the one reading of a presigned URL's own credential this emulator has
/// (`service_common::presigned_url_credential`), which the seam that carries a running
/// function's outbound HTTP into this emulator attributes such a URL by: the form is this
/// service's, so both have to read it the same way.
fn carries_legacy_presigned_credential(uri: &http::Uri) -> bool {
    ::service_common::presigned_url_credential::carries_a_legacy_credential(uri.query())
}

/// The host a request was addressed to: its `Host` header, else the authority its URI
/// carries (which is where HTTP/2 puts it, and where an in-process caller's absolute URI
/// carries it).
fn request_host(parts: &http::request::Parts) -> Option<&str> {
    parts
        .headers
        .get(http::header::HOST)
        .and_then(|value| value.to_str().ok())
        .or_else(|| parts.uri.host())
}

/// [`request_host`] for the runtime-API request the routing seam is handed.
fn request_host_of(req: &aws_smithy_runtime_api::http::Request) -> Option<&str> {
    req.headers()
        .get(http::header::HOST.as_str())
        .or_else(|| authority_of(req.uri()))
}

/// The authority of an absolute request URI (`https://host/path` -> `host`), or `None` for
/// the origin-form URI (`/path`) a request from the wire carries.
fn authority_of(uri: &str) -> Option<&str> {
    let after_scheme = uri.split_once("://")?.1;
    let authority = after_scheme
        .split(['/', '?'])
        .next()
        .unwrap_or(after_scheme);
    (!authority.is_empty()).then_some(authority)
}

/// `req` with the PATH-STYLE address of the same object: the request the model's routing
/// table can name, which is what [`Service::override_operation`] resolves the operation
/// from. Everything else about the request — its method, its query and its headers — is
/// carried through unchanged, because the route is decided by all three.
///
/// `None` when the rewritten URI is not one the HTTP layer can hold, which leaves the
/// request to the generated routing table rather than failing the lookup.
fn with_path_style_address(
    req: &aws_smithy_runtime_api::http::Request,
    bucket: &str,
) -> Option<aws_smithy_runtime_api::http::Request> {
    with_request_path(req, &path_with_bucket(bucket, wire::request_path(req.uri())))
}

/// `req` with `path` as its URI path, keeping the query, the method and the headers the route
/// is decided by — the routable copy a lookup over a NORMALIZED address is made from.
///
/// `None` when the rewritten URI is not one the HTTP layer can hold, which leaves the
/// request to the generated routing table rather than failing the lookup.
fn with_request_path(
    req: &aws_smithy_runtime_api::http::Request,
    path: &str,
) -> Option<aws_smithy_runtime_api::http::Request> {
    let query = wire::request_query(req.uri());
    let rewritten = match query.is_empty() {
        true => path.to_string(),
        false => format!("{path}?{query}"),
    };
    // The body is not read by a route lookup (this service's protocol routes on the method,
    // the path, the query and the presence of bound headers), so an empty one stands in for
    // it rather than copying the payload of every object write.
    let mut routable =
        aws_smithy_runtime_api::http::Request::new(::aws_smithy_types::body::SdkBody::empty());
    routable.set_uri(rewritten.as_str()).ok()?;
    routable.set_method(req.method()).ok()?;
    for (name, value) in req.headers().iter() {
        routable
            .headers_mut()
            .append(name.to_string(), value.to_string());
    }
    Some(routable)
}

/// The INPUT members this service binds as the request's XML DOCUMENT: every `@httpPayload`
/// member of an operation input whose target is a structured shape (a structure, union,
/// list or map), named the way a validation path names it — lowerCamel.
///
/// This is the one thing a refusal needs to know that a [`Violation`] does not carry: a
/// value that failed a constraint INSIDE the request document is a document that does not
/// validate against S3's published schema, and a value that failed in a header, a query
/// parameter or a URI label is a bad argument. The two are different wire codes (see
/// [`s3_refusal`]), and the only thing that tells them apart is whether the violation's
/// path starts at one of these members.
///
/// Source: the `@httpPayload` members of this service's operation inputs, re-derived from
/// the model by `tests/all/refusal_codes.rs` so a model update that binds another document
/// cannot quietly start reporting it as a bad argument.
pub const XML_DOCUMENT_PAYLOAD_MEMBERS: &[&str] = &[
    "abacStatus",
    "accelerateConfiguration",
    "accessControlPolicy",
    "analyticsConfiguration",
    "annotationTableConfiguration",
    "bucketLoggingStatus",
    "cORSConfiguration",
    "createBucketConfiguration",
    "defaultStorageClassConfiguration",
    "delete",
    "intelligentTieringConfiguration",
    "inventoryConfiguration",
    "inventoryTableConfiguration",
    "journalTableConfiguration",
    "legalHold",
    "lifecycleConfiguration",
    "metadataConfiguration",
    "metadataTableConfiguration",
    "metricsConfiguration",
    "multipartUpload",
    "notificationConfiguration",
    "objectEncryption",
    "objectLockConfiguration",
    "ownershipControls",
    "publicAccessBlockConfiguration",
    "replicationConfiguration",
    "requestPaymentConfiguration",
    "restoreRequest",
    "retention",
    "serverSideEncryptionConfiguration",
    "tagging",
    "versioningConfiguration",
    "websiteConfiguration",
];

/// The members of [`XML_DOCUMENT_PAYLOAD_MEMBERS`] the model marks `@required`: the
/// operations whose document is not optional, so a request that carries no body at all
/// carried no document for them.
///
/// What a refusal needs this for: S3 answers a request that sent NO body where the operation
/// requires one with the code its error-responses list publishes for exactly that
/// ([`crate::state::MISSING_REQUEST_BODY_CODE`]), not with the schema refusal a document that
/// did arrive and did not validate earns — the caller has to send a document, not fix the one
/// it sent. An operation whose document the model leaves OPTIONAL is absent from this list and
/// keeps the reading its own handler gives a request that names none (`PutBucketAcl`'s ACL
/// travels in headers instead, and `CreateBucket` with no body creates a bucket).
///
/// Source: the `@required` structured `@httpPayload` members of this service's operation
/// inputs, re-derived from the model by `tests/all/missing_request_body.rs` so a model update
/// that requires another document cannot quietly leave it out. It is a LIST rather than a
/// question asked of the member's schema because the runtime `Schema` a request is read
/// against carries no `@required` trait at all — the macro turns required-ness into a
/// non-`Option` field — so there is nothing to ask; were such an accessor to appear, the
/// predicate would be read off the member and both this list and
/// [`XML_DOCUMENT_PAYLOAD_MEMBERS`] would go.
pub const REQUIRED_XML_DOCUMENT_PAYLOAD_MEMBERS: &[&str] = &[
    "abacStatus",
    "accelerateConfiguration",
    "analyticsConfiguration",
    "annotationTableConfiguration",
    "bucketLoggingStatus",
    "cORSConfiguration",
    "defaultStorageClassConfiguration",
    "delete",
    "intelligentTieringConfiguration",
    "inventoryConfiguration",
    "inventoryTableConfiguration",
    "journalTableConfiguration",
    "metadataConfiguration",
    "metadataTableConfiguration",
    "metricsConfiguration",
    "notificationConfiguration",
    "objectEncryption",
    "ownershipControls",
    "publicAccessBlockConfiguration",
    "replicationConfiguration",
    "requestPaymentConfiguration",
    "serverSideEncryptionConfiguration",
    "tagging",
    "versioningConfiguration",
    "websiteConfiguration",
];

/// Whether `violation` reports that the DOCUMENT an operation requires in its body did not
/// arrive at all — the refusal [`wire::missing_request_body_violation`] mints for a request
/// whose body carries no bytes.
///
/// The document is bound to ONE input member, so the violation names that member and nothing
/// below it; a value refused INSIDE a document always descends past it
/// ([`violation_is_in_request_document`] reads the same shape of path).
fn violation_is_the_absent_request_document(violation: &Violation) -> bool {
    let mut segments = violation.path.split('.');
    let Some(root) = segments.next() else {
        return false;
    };
    violation.kind == ViolationKind::MissingRequiredMember
        && segments.next().is_none()
        && REQUIRED_XML_DOCUMENT_PAYLOAD_MEMBERS.contains(&root)
}

/// Whether `violation` names a value that arrived inside the request's XML document.
///
/// Two things decide it. The path is the trail of member names from the operation input
/// inwards, so its FIRST segment is the input member the value came in on and everything
/// below it travelled INSIDE that member — which is why a value refused in the document
/// always names a member of the container, and so always has a path that descends past
/// it. A path that is the member ALONE is either the DOCUMENT itself, which is what the two
/// refusals this service mints for a body name ([`violation_is_about_the_document_itself`]),
/// or a SCALAR binding of a member whose name another
/// operation uses for its document — `Tagging` is the one such name in this service, the
/// `@httpPayload` of the two tagging writes and the `x-amz-tagging` HEADER of the three
/// object writes — and a header is not a document.
fn violation_is_in_request_document(violation: &Violation) -> bool {
    let mut segments = violation.path.split('.');
    let Some(root) = segments.next() else {
        return false;
    };
    if !XML_DOCUMENT_PAYLOAD_MEMBERS.contains(&root) {
        return false;
    }
    segments.next().is_some() || violation_is_about_the_document_itself(violation)
}

/// Whether `violation` is about the DOCUMENT a request carried rather than about a value
/// inside it: one of the two rules this service judges a body against before any codec reads
/// it — the characters XML admits ([`wire::XML_CHARACTER_SET`]) and the grammar a well-formed
/// document matches ([`wire::XML_WELL_FORMED_DOCUMENT`]).
///
/// Both name a published production of the XML specification as the rule the body broke, which
/// is what tells them from a `@pattern` the MODEL states on a member: a document that is not
/// XML is a document that did not validate against the published schema, whatever member it
/// was bound to.
fn violation_is_about_the_document_itself(violation: &Violation) -> bool {
    matches!(
        &violation.kind,
        ViolationKind::Pattern(production)
            if production == wire::XML_CHARACTER_SET
                || production == wire::XML_WELL_FORMED_DOCUMENT
    )
}

/// The refusal the BOUNDARY would have answered the value of `header` with, made where the
/// handler answers it instead, or `None` for a value the operation's own member publishes and
/// for a header the request did not send.
///
/// The same envelope either way — the code and the sentence [`s3_refusal`] chooses from the
/// published table, and the `<ArgumentName>` / `<ArgumentValue>` pair [`refused_argument`]
/// names the field with — built from the one [`Violation`] the validating walk would have
/// recorded ([`wire::unpublished_header_violation`]). Only the MOMENT differs: such a value is
/// withheld from the codec ([`wire::HEADERS_JUDGED_IN_THE_WRITE_ORDER`]) so that an object
/// write can refuse it in the order S3 judges its request headers in
/// ([`object_write`]'s own header states that order), which the boundary — handed the
/// violations alone, before any handler runs — cannot do.
pub(crate) fn withheld_header_refusal<E>(
    parts: &::http::request::Parts,
    input_schema: &::aws_smithy_schema::Schema,
    header: &str,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    let violation = wire::unpublished_header_violation(parts, input_schema, header)?;
    let refused = s3_refusal(&violation);
    let refusal = crate::scaffolded::Scaffolded::unmodeled(
        header_refusal_code(&refused.code),
        crate::state::INVALID_ARGUMENT_STATUS,
        refused.message,
    );
    Some(match refused_argument(&violation) {
        Some(detail) => refusal.naming(detail),
        None => refusal,
    })
}

/// `code` as the one published constant it is, for the codes a refusal of a request HEADER's
/// value carries.
///
/// Two of them, and they are ALL of them: every arm of [`published_refusal`] that words a value
/// bound to a header of [`wire::HEADERS_JUDGED_IN_THE_WRITE_ORDER`], and the generic clause
/// those fall through to, state either the invalid-ARGUMENT code (a value S3 cannot use) or the
/// invalid-REQUEST one (a value naming something S3 does not implement). The lookup exists
/// because those arms state the code as the TEXT a response carries and the unmodelled channel
/// names it as the constant it came from; a code outside the two keeps the invalid-argument
/// one, which is what the boundary answers a header value with when nothing more specific is
/// published for it.
fn header_refusal_code(code: &str) -> &'static str {
    [
        crate::state::INVALID_ARGUMENT_CODE,
        crate::state::INVALID_REQUEST_CODE,
    ]
    .into_iter()
    .find(|published| *published == code)
    .unwrap_or(crate::state::INVALID_ARGUMENT_CODE)
}

/// The S3 error code and message for one boundary refusal.
///
/// S3 is a restXml service: every refusal it answers carries an S3 error code in an
/// `<Error><Code>` body, and which code depends on WHERE the offending value came from.
/// A value that fails a constraint inside the request's XML document is a document that
/// "did not validate against our published schema", which is `MalformedXML`; a value that
/// fails one in a header, a query parameter or a URI label is `InvalidArgument`, "invalid
/// argument". Both are HTTP 400, the status the protocol already renders a refusal with.
///
/// A request that carried NO BODY where the operation requires a document is refused for
/// the body itself ([`crate::state::MISSING_REQUEST_BODY_CODE`]) ahead of all of these: no
/// member of a document nobody sent can be named, and the caller has to send a document
/// rather than fix the one it sent.
///
/// A field S3 PUBLISHES its own refusal for is answered with that refusal (see
/// [`published_refusal`]) ahead of either, because the published wording is the contract
/// for that field. Otherwise `MalformedXML` carries the fixed text its own error-responses
/// entry publishes, because that is what S3 sends however the document failed to validate,
/// and `InvalidArgument` keeps the clause the validator built from the request — which
/// member, and the constraint it broke — since that is the only thing left that says which
/// argument was rejected.
fn s3_refusal(violation: &Violation) -> Refused {
    // A body that did not arrive at all is reported against the BODY, before anything about
    // the document it would have carried: S3 publishes one code for a request that sends
    // none where the operation requires one, and no member of a document nobody sent can be
    // named. That holds for every operation of this service, the ones whose API family words a
    // document it cannot carry out itself included ([`METADATA_CONFIGURATION_DOCUMENTS`]): the
    // family's refusal is about a DOCUMENT, and this request sent none.
    if violation_is_the_absent_request_document(violation) {
        return Refused {
            code: crate::state::MISSING_REQUEST_BODY_CODE.to_string(),
            message: crate::state::MISSING_REQUEST_BODY_MESSAGE.to_string(),
        };
    }
    // And a body that is no XML DOCUMENT at all — bytes the grammar does not admit, or a
    // character the XML character set does not hold ([`violation_is_about_the_document_itself`])
    // — is reported against the DOCUMENT, ahead of any sentence S3 publishes for one FIELD of
    // it: nothing was read out of such a body, so no field of it was refused and a sentence
    // about one would tell the caller to change a value it never sent. WHICH refusal that is
    // belongs to the API FAMILY the payload is part of, exactly as it does for a document the
    // codec could build nothing from ([`unreadable_body_refusal`]).
    if violation_is_in_request_document(violation) && violation_is_about_the_document_itself(violation)
    {
        return unreadable_body_refusal(violation);
    }
    if let Some(published) = published_refusal(violation) {
        return published;
    }
    if violation_is_in_request_document(violation) {
        return Refused {
            code: crate::state::MALFORMED_XML_CODE.to_string(),
            message: crate::state::MALFORMED_XML_MESSAGE.to_string(),
        };
    }
    Refused {
        code: crate::state::INVALID_ARGUMENT_CODE.to_string(),
        message: violation.message(),
    }
}

/// The refusal the API FAMILY of the document `violation` is about answers a body it could read
/// NOTHING out of with: the code and the fixed sentence that family publishes, chosen from the
/// input member the document arrived on.
///
/// The same three answers the wrapper in front of an operation gives a document its published
/// schema cannot read ([`readable_document::unreadable_document_refusal`], which is the catalog
/// keyed by OPERATION): the two ACL writes answer the ACL that did not validate, the
/// metadata-configuration family answers its own terse `InvalidRequest` for every request it
/// cannot carry out as given, and every other payload answers the schema refusal. Keyed by the
/// MEMBER here because that is what a boundary violation names; the two catalogs are about one
/// document each, so a payload cannot be answered one way by the wrapper and another way here.
fn unreadable_body_refusal(violation: &Violation) -> Refused {
    let member = violation.path.split('.').next().unwrap_or_default();
    let unreadable = if METADATA_CONFIGURATION_DOCUMENTS.contains(&member) {
        readable_document::TERSE_REFUSAL
    } else if ACL_DOCUMENT_MEMBERS.contains(&member) {
        readable_document::ACL_REFUSAL
    } else {
        readable_document::SCHEMA_REFUSAL
    };
    Refused {
        code: unreadable.code.to_string(),
        message: unreadable.message.to_string(),
    }
}

/// The input member that carries an `AccessControlPolicy` document: the payload of the two
/// writes that replace a resource's access control list, which the model binds under one name
/// (`smithy_query(query="operation",operation="PutBucketAcl,PutObjectAcl")` reports
/// `AccessControlPolicy` as the `@httpPayload` of each).
///
/// The member-keyed counterpart of [`readable_document::ACL_DOCUMENT_CALLS`], which names the
/// same two calls.
const ACL_DOCUMENT_MEMBERS: [&str; 1] = ["accessControlPolicy"];

/// The input members that carry a document of the S3 METADATA CONFIGURATION family: the
/// `MetadataConfiguration` a create settles a configuration with and the three table documents
/// the updates of one carry.
///
/// ONE catalog, because the code and the sentence that family answers a document it cannot carry
/// out with belong to the family rather than to one of its calls — see the row
/// [`published_refusal`] words every refusal of those documents by. A request that sent NO
/// document is not one of them: that refusal is about the BODY rather than about a document, and
/// every operation of this service answers it alike
/// ([`violation_is_the_absent_request_document`]).
const METADATA_CONFIGURATION_DOCUMENTS: [&str; 4] = [
    "annotationTableConfiguration",
    "inventoryTableConfiguration",
    "journalTableConfiguration",
    "metadataConfiguration",
];

/// The XML element a member of a request DOCUMENT is spelled with: the member's own
/// declared name, which a violation path carries with its first character lower-cased (the
/// constraint walk's spelling of a member), so it is recovered by upper-casing that
/// character back. restXml writes a member under its declared name, and no member read
/// through here is renamed by the model.
fn element_of(member_path_segment: &str) -> String {
    let mut characters = member_path_segment.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// The violation PATH of the `Type` a create's `CreateBucketConfiguration$Bucket` states, as the
/// constraint walk spells a member path: the member names of the containers it travelled
/// through, each with its first character lower-cased ([`element_of`] recovers the element from
/// one). It is the SUFFIX of that path, so the input member the value arrived on is matched
/// separately, the way every other row of [`published_refusal`] matches one.
const CREATE_BUCKET_CONFIGURATION_BUCKET_TYPE_PATH: &str = "bucket.type";

/// The refusal S3 publishes for the request field `violation` names, or `None` for a field
/// it publishes none for.
///
/// S3 does not report a refused value by naming the Smithy member path it travelled on: for
/// each of these fields it publishes ONE sentence of its own, which a runbook and a
/// message-matching client key on. The path's FIRST segment is the input member the value
/// arrived on, so that is what the sentence is chosen by; everything the sentence does
/// interpolate comes from the request.
///
/// A value inside a request DOCUMENT is here for a second reason: `MalformedXML` says a
/// document is not well-formed or does not match the published schema, so a value the schema
/// ADMITS that breaks a rule about the value itself — a closed enum's vocabulary, a key's
/// length floor, a key an entry requires — is refused with the code and the fixed sentence S3
/// publishes for THAT rule on the API family the document belongs to, and the schema refusal
/// [`s3_refusal`] falls through to is left for a document that really does not validate.
///
/// Each row's source is the AWS S3 API reference for the operation that binds the field —
/// `CopyObject`'s two directive headers, `GetObjectAttributes`'
/// `x-amz-object-attributes`, the `encoding-type` the four listings share
/// ([`crate::state::ENCODING_TYPE_PARAMETER`]), `CreateBucket`'s `x-amz-object-ownership`,
/// `ListBuckets`'
/// `max-buckets`, `ListObjectAnnotations`' `max-annotation-results`, the `id` query parameter
/// the id-addressed bucket configuration operations
/// share ([`CONFIGURATION_ID_PARAMETER`]), and `UpdateObjectEncryption`'s `ObjectEncryption`
/// payload, whose `InvalidRequest` messages that operation's own `@documentation` lists
/// (`smithy_query(query="doc",shape="UpdateObjectEncryption")`).
///
/// Every OTHER value the model confines to a published set and the request carried in a
/// HEADER is worded by the last arm, from the header the operation binds it from: S3 reports a
/// header value it cannot use against that header — the CHECKSUM family naming the header
/// alone ([`crate::state::invalid_header_value_message`]) and every other header naming it
/// with the value as sent ([`crate::state::invalid_header_message`]).
fn published_refusal(violation: &Violation) -> Option<Refused> {
    let mut segments = violation.path.split('.');
    let member = segments.next()?;
    // The validating walk WITHHOLDS the value of a `@sensitive` member as it records the
    // violation (`KMSKeyArn` is one), leaving the clause no value half at all, so a
    // sentence that quotes the value reads it from the request's own XML document instead
    // — the same reading an `<ArgumentValue>` echo makes, and the one place this service
    // recovers the TEXT a caller sent.
    let withheld = violation
        .sensitive
        .then(|| {
            violation
                .path
                .rsplit('.')
                .next()
                .map(element_of)
                .and_then(|element| wire::spelled_in_request(&element))
        })
        .flatten();
    let rejected = withheld
        .as_deref()
        .or(violation.value.as_deref())
        .unwrap_or_default();
    let (code, message) = match member {
        // The BUCKET every bucket-addressed route binds from its `{Bucket}` label: a name
        // outside the syntax S3 can address a bucket by names no bucket in any account,
        // which S3's published error list states one code and one sentence for, whichever
        // rule the name broke. The refusal is made where it can carry the name
        // (`service::invalid_bucket_name`) and by `CreateBucket` for the name it is asked to
        // mint; this words the one such value the model itself can refuse — a `{Bucket}`
        // label the request leaves empty — in the same class.
        "bucket" => (
            crate::state::INVALID_BUCKET_NAME_CODE,
            crate::state::INVALID_BUCKET_NAME_MESSAGE.to_string(),
        ),
        // The `ChecksumAlgorithm` an operation binds as a PARAMETER of its own — the
        // `x-amz-checksum-algorithm` of the copy and the multipart initiation, which
        // names the algorithm S3 is to compute and store for the OBJECT: S3 publishes its
        // OWN refusal for a value outside the set it implements, naming every algorithm it
        // does ([`crate::state::unsupported_checksum_algorithm_message`]), which is the only
        // thing that tells a caller which value to send instead — where the generic enum
        // clause names the member path the value travelled on and no set to choose from. The
        // CODE is its own too: the request names a parameter S3 cannot carry out
        // ([`crate::state::INVALID_REQUEST_CODE`]), which a client branches on separately
        // from a bad argument.
        //
        // Both operations that bind the member judge the value THEMSELVES, in the order a write
        // judges its request headers in
        // (`crate::service::object_write::rejected_object_checksum_algorithm`), so such a value
        // is withheld from the codec ([`wire::OBJECT_CHECKSUM_ALGORITHM_HEADER`]) and reaches
        // this clause only through a request document; it is worded here so the boundary and
        // those handlers cannot word one refusal two ways.
        //
        // The `x-amz-sdk-checksum-algorithm` of the request-checksum writes never reaches
        // here either: that value is the CLIENT's choice of which checksum to compute rather
        // than a parameter of the operation, so a value outside the set is withheld from the
        // codec ([`wire::CLIENT_CHOSEN_CHECKSUM_HEADERS`]) and the request is judged on the
        // checksum it actually carried.
        "checksumAlgorithm" if matches!(violation.kind, ViolationKind::EnumValue(_)) => (
            crate::state::INVALID_REQUEST_CODE,
            crate::state::unsupported_checksum_algorithm_message(),
        ),
        // The `ServerSideEncryption` every write that may encrypt what it stores binds — the
        // `x-amz-server-side-encryption` of the object writes and the two copies: the value
        // names the method S3 is to encrypt the object under, so a value outside the set the
        // member publishes names no method S3 implements — "unrecognized or unsupported values
        // won't write a destination object and will receive a 400 Bad Request response"
        // (`CopyObjectRequest$ServerSideEncryption`). S3 reports that against the METHOD asked
        // for, in the sentence it publishes for one it does not support
        // ([`crate::state::UNSUPPORTED_ENCRYPTION_METHOD_MESSAGE`]) — the same sentence the
        // handlers' own guards answer such a value with
        // (`crate::service::object_write::unsupported_encryption_method`), so the boundary and
        // a handler cannot word one refusal two ways — rather than in the generic enum clause,
        // which names the modelled member path and the model's value list. Every operation
        // binding the header judges the value itself, in the order a write judges its request
        // headers in (`crate::service::object_write`'s own header), so such a value is withheld
        // from the codec and reaches this clause only through a request document.
        "serverSideEncryption" if matches!(violation.kind, ViolationKind::EnumValue(_)) => (
            crate::state::INVALID_ARGUMENT_CODE,
            crate::state::UNSUPPORTED_ENCRYPTION_METHOD_MESSAGE.to_string(),
        ),
        // The two `CopyObject` directives, each an enum over [COPY, REPLACE].
        "taggingDirective" => (
            crate::state::INVALID_ARGUMENT_CODE,
            "Unknown tagging directive.".to_string(),
        ),
        "metadataDirective" => (
            crate::state::INVALID_ARGUMENT_CODE,
            "Unknown metadata directive.".to_string(),
        ),
        // And its third: the ANNOTATION directive, which "specifies whether the object
        // annotations are copied from the source object or excluded"
        // (`CopyObjectRequest$AnnotationDirective`, an enum over
        // [`crate::ops::types::ANNOTATION_DIRECTIVE_VALUES`]), so a value outside that set
        // names no directive a copy could follow. S3 reports it against the DIRECTIVE, in
        // that refusal's own fixed sentence — which states the directive and the values a
        // caller may send ([`crate::state::invalid_annotation_directive_message`]), where the
        // generic enum clause names the internal member path the value travelled on — with
        // the header and the value as sent in the `<ArgumentName>` / `<ArgumentValue>` pair
        // beside it ([`refused_argument`]).
        "annotationDirective" => (
            crate::state::INVALID_ARGUMENT_CODE,
            crate::state::invalid_annotation_directive_message(),
        ),
        // `CreateSession`'s `x-amz-create-session-mode`: the header "specifies the mode of
        // the session that will be created, either ReadWrite or ReadOnly"
        // (`CreateSessionRequest$SessionMode`, an enum over
        // [`crate::ops::types::SESSION_MODE_VALUES`]), so a value outside that set names no
        // session S3 could create. The Zonal surface reports it as a request it cannot carry
        // out, naming the HEADER alone
        // ([`crate::state::invalid_zonal_header_message`]) — recorded behaviour, and a terser
        // sentence than the one the last arm words a general purpose surface's header with.
        "sessionMode" => (
            crate::state::INVALID_REQUEST_CODE,
            crate::state::invalid_zonal_header_message(crate::state::SESSION_MODE_HEADER),
        ),
        // The Object Lock MODE an object write asks for: "the Object Lock mode that you want
        // to apply to the copied object" (`CopyObjectRequest$ObjectLockMode`, an enum over
        // the two retention modes), so a value outside that set names no mode S3 could
        // apply — which S3 reports as a directive of the write it does not recognise, in the
        // fixed sentence it words that for ([`crate::state::UNKNOWN_OBJECT_LOCK_MODE_MESSAGE`],
        // the wording the metadata and tagging directives above are refused with), with the
        // header and the value as sent in the pair beside it.
        "objectLockMode" => (
            crate::state::INVALID_ARGUMENT_CODE,
            crate::state::UNKNOWN_OBJECT_LOCK_MODE_MESSAGE.to_string(),
        ),
        // The LEGAL HOLD status an object write asks for: "specifies whether you want to
        // apply a legal hold to the object"
        // (`CopyObjectRequest$ObjectLockLegalHoldStatus`, an enum over
        // [`crate::ops::types::OBJECT_LOCK_LEGAL_HOLD_STATUS_VALUES`]), so a value outside
        // that set names no hold S3 could apply. S3 reports it against the HOLD, in that
        // refusal's own fixed sentence stating the two statuses a caller may ask for
        // ([`crate::state::INVALID_LEGAL_HOLD_STATUS_MESSAGE`]), with the header and the
        // value as sent in the `<ArgumentName>` / `<ArgumentValue>` pair beside it.
        "objectLockLegalHoldStatus" => (
            crate::state::INVALID_ARGUMENT_CODE,
            crate::state::INVALID_LEGAL_HOLD_STATUS_MESSAGE.to_string(),
        ),
        // The `Type` a create's `CreateBucketConfiguration$Bucket` states — "the type of bucket
        // that will be created" (`BucketInfo$Type`, an enum publishing the one value
        // `Directory`): a value outside that set names no kind of bucket S3 can create, which S3
        // reports against that member in the fixed sentence it publishes for it rather than as a
        // document that does not validate — a caller told its XML is malformed re-sends the same
        // value forever, where this sentence names the element to change. Recorded behaviour, and
        // the sentence is fixed text with nothing of the request in it.
        //
        // Matched on the whole PATH rather than on the input member alone, because the create's
        // configuration carries a `Type` in each of its two placement containers and this is the
        // one S3 words this way; the `Location` container's own is judged beside the zone it
        // names, where what it disagrees with is known (`crate::ops::create_bucket`).
        "createBucketConfiguration"
            if violation
                .path
                .ends_with(CREATE_BUCKET_CONFIGURATION_BUCKET_TYPE_PATH) =>
        {
            (
                crate::state::INVALID_REQUEST_CODE,
                "Invalid Bucket Type value for Bucket configuration.".to_string(),
            )
        }
        // The CONTINUATION TOKEN a paged listing resumes at, refused for its LENGTH: the one
        // token shape of this model that publishes bounds on one is the DIRECTORY-BUCKET
        // listing's (`smithy_query(query="shape",shape="Token,DirectoryBucketToken")` reports
        // `length {min 0, max 1024}` for `DirectoryBucketToken` and no constraint at all for
        // the `Token` every general purpose listing binds), so a token outside the published
        // bounds is one that listing was handed. A token that long is no cursor that listing
        // could have issued, which the Zonal surface reports as a request it cannot carry out
        // under that code's own terse sentence
        // ([`crate::state::TERSE_INVALID_REQUEST_MESSAGE`]) — where the
        // generic clause would quote the modelled member and the bound. A token the bounds
        // ADMIT that names no page is the listing's own refusal, worded by the operation
        // ([`crate::state::INVALID_DIRECTORY_BUCKET_TOKEN_MESSAGE`]).
        "continuationToken"
            if matches!(
                violation.kind,
                ViolationKind::MaxLength(_) | ViolationKind::MinLength(_)
            ) =>
        {
            (
                crate::state::INVALID_REQUEST_CODE,
                crate::state::TERSE_INVALID_REQUEST_MESSAGE.to_string(),
            )
        }
        // The `x-amz-optional-object-attributes` of the object listings: the header names the
        // "optional fields that you want returned in the response"
        // (`ListObjectVersionsRequest$OptionalObjectAttributes`, a list over the enum
        // [`crate::ops::types::OPTIONAL_OBJECT_ATTRIBUTES_VALUES`]), so an entry outside that
        // set names no field S3 could report — which S3 reports as an attribute NAME that is
        // not one, in the same fixed sentence it refuses an unpublished
        // `x-amz-object-attributes` entry with
        // ([`crate::state::INVALID_OBJECT_ATTRIBUTE_MESSAGE`]), rather than by quoting the
        // list INDEX the entry travelled on. The header and the entry as sent travel in the
        // `<ArgumentName>` / `<ArgumentValue>` pair beside it ([`refused_argument`]).
        "optionalObjectAttributes" => (
            crate::state::INVALID_ARGUMENT_CODE,
            crate::state::INVALID_OBJECT_ATTRIBUTE_MESSAGE.to_string(),
        ),
        // The `partNumber` a part-scoped call addresses a part by: "a positive integer
        // between 1 and 10,000" (`UploadPartRequest$PartNumber`), so text that is no integer
        // at all addresses no part — which S3 reports against the published RANGE, in the
        // sentence that range publishes, rather than as a value the codec could not read.
        // Such text is withheld from the codec
        // (`wire::QUERY_PARAMETERS_JUDGED_BY_THE_HANDLER`), which leaves the operations that
        // REQUIRE the parameter with none; the reads, whose member is optional, answer it
        // themselves and name the value as sent beside the sentence
        // (`crate::scaffolded::Scaffolded::invalid_part_number_argument`).
        "partNumber" => (
            crate::state::INVALID_ARGUMENT_CODE,
            crate::state::invalid_part_number_message(),
        ),
        // The `encoding-type` every listing binds: the value names the encoding S3 is to
        // write the response's key-name elements in, so a value outside the one the model
        // declares names no encoding method at all — which S3 reports against the METHOD
        // asked for rather than by quoting the member path the value travelled on. The
        // sentence is the one the listings themselves answer such a value with
        // ([`crate::state::INVALID_ENCODING_METHOD_MESSAGE`]), so the refusal reads the same
        // whichever layer makes it.
        "encodingType" => (
            crate::state::INVALID_ARGUMENT_CODE,
            crate::state::INVALID_ENCODING_METHOD_MESSAGE.to_string(),
        ),
        // `GetObjectAttributes`' `x-amz-object-attributes`: the header "specifies the fields
        // at the root level that you want returned in the response"
        // (`GetObjectAttributesRequest$ObjectAttributes`, a REQUIRED `@httpHeader` member), so
        // a request that SENT no such header asks for no attributes at all — which S3 reports
        // against the REQUEST, naming the header and that it was either missing or empty,
        // rather than as an attribute name that is not one. A header the request DID send
        // names attributes, and one of them being outside the published set is that second
        // refusal — including the header sent EMPTY, which names an attribute that is not one
        // ([`wire::object_attributes_header_as_sent`] is what tells the two apart, the parsed
        // input having bound both to an empty list).
        "objectAttributes" => match violation.kind {
            ViolationKind::MissingRequiredMember
                if wire::object_attributes_header_as_sent().is_none() =>
            {
                (
                    crate::state::INVALID_REQUEST_CODE,
                    crate::state::OBJECT_ATTRIBUTES_UNSTATED_MESSAGE.to_string(),
                )
            }
            _ => (
                crate::state::INVALID_ARGUMENT_CODE,
                crate::state::INVALID_OBJECT_ATTRIBUTE_MESSAGE.to_string(),
            ),
        },
        // The `x-amz-copy-source` of the two copies. The value is put into the form the
        // member's pattern is applied to before it is judged
        // ([`crate::state::canonical_copy_source`]), so what is left for the pattern to
        // refuse is a value naming no key at all — which is the same thing the operation's
        // own reader refuses a value it cannot resolve for, so the sentence is the one that
        // reader's fault publishes ([`crate::state::copy_source_fault`]) and the document
        // carries the same argument pair beside it ([`refused_argument`]).
        "copySource" => (
            crate::state::INVALID_ARGUMENT_CODE,
            crate::state::copy_source_fault(rejected)
                .unwrap_or(crate::state::CopySourceFault::Uri)
                .message()
                .to_string(),
        ),
        // `CreateBucket`'s document carries two members S3 publishes a refusal of its own
        // for. The location constraint is one: the value "specifies the Region where the
        // bucket will be created" (`CreateBucketConfiguration$LocationConstraint`), so a value
        // outside the Regions that member publishes names no location a bucket can be created
        // in — which S3 reports against the CONSTRAINT rather than as a document that does not
        // validate against its schema: the document is well formed and it is the Region that
        // is not one.
        //
        // A value the request SPELLED is withheld from the codec and answered by the
        // operation, whose envelope also names the rejected value
        // (`wire::rejected_location_constraint` and `ops::create_bucket`); this is what
        // words the one such value a document can carry without spelling any text — an
        // empty `<LocationConstraint></LocationConstraint>` — in the same class rather than
        // as a malformed document.
        //
        // The other is the `Tags` the create asks the bucket to come into being with: the one
        // `key` inside this document is a `Tag$Key`, which targets `ObjectKey`,
        // `length {min 1}` — the very member the `Tagging` row below reads — so a key spelled
        // with no characters names no tag the bucket could carry and is reported the same way:
        // against the TAG, under the code S3 answers a tag that does not pass input validation
        // with and that refusal's own fixed sentence, with the key as sent in a member of its
        // own. ONE sentence for an empty tag key however the tag set arrives, so the create and
        // the tagging write cannot word it two ways.
        "createBucketConfiguration" => {
            if key_states_nothing(violation) {
                (
                    crate::state::INVALID_TAG_CODE,
                    crate::state::INVALID_TAG_KEY_MESSAGE.to_string(),
                )
            } else if segments.any(|segment| segment == "locationConstraint") {
                (
                    crate::state::INVALID_LOCATION_CONSTRAINT_CODE,
                    crate::state::INVALID_LOCATION_CONSTRAINT_MESSAGE.to_string(),
                )
            } else {
                return None;
            }
        }
        // The id a bucket configuration is addressed by ([`CONFIGURATION_ID_PARAMETER`]): a
        // call that states none names no configuration at all, which S3 reports against the
        // id itself rather than as a bare bad argument — the same refusal a handler answers
        // an id it was handed empty with
        // (`crate::state::ConfigurationIdFault::Unstated`), so the two cannot disagree about
        // a call that identifies nothing.
        "id" => (
            crate::state::INVALID_CONFIGURATION_ID_CODE,
            crate::state::INVALID_CONFIGURATION_ID_MESSAGE.to_string(),
        ),
        // `UpdateObjectEncryption`'s payload: the target key is named by a full KMS key ARN
        // and nothing else ("you must specify the full Amazon Web Services KMS key ARN. The
        // KMS key ID and KMS key alias aren't supported", `SSEKMSEncryption$KMSKeyArn`), so a
        // value outside the form that member publishes is an `InvalidRequest` — worded by the
        // one place that judges such a value
        // ([`crate::state::invalid_target_kms_key_arn_message`]): ARN SYNTAX first, relaying
        // what the ARN parse complained about for a value that is no ARN at all, and then the
        // sentence naming the FORM for an ARN that names no full KMS key. Anything else about
        // the container is the `InvalidRequest` that operation publishes for a payload that
        // names no usable encryption type.
        "objectEncryption" => {
            let message = if segments.any(|segment| segment == "kMSKeyArn") {
                crate::state::invalid_target_kms_key_arn_message(rejected)
            } else {
                "Requests that modify an object encryption configuration require a valid \
                 new encryption type. Valid values are SSEKMS. Modify the request to \
                 specify SSE-KMS for the updated encryption type, and then try again."
                    .to_string()
            };
            (crate::state::INVALID_REQUEST_CODE, message)
        }
        // `PutBucketNotificationConfiguration`'s container: S3 refuses every notification
        // validation failure with the one generic code, so the MESSAGE is what says which
        // rule was broken — and an `Events` entry outside the published `Event` set is the
        // one such value the model can refuse by itself, which would otherwise go out as the
        // generic schema refusal and blame the document's shape instead of the event name.
        // The sentence is FIXED text, and it is the same one the handler's own check of a
        // stored container answers with
        // (`crate::state::NotificationConfigurationRejection::UnsupportedEvent`).
        //
        // Nothing else in the container is refused here: every other rule it breaks is one
        // the model cannot state, which the handler refuses itself.
        "notificationConfiguration" => {
            let unsupported_event = matches!(violation.kind, ViolationKind::EnumValue(_))
                && segments.any(|segment| segment == "events");
            if !unsupported_event {
                return None;
            }
            (
                crate::state::INVALID_ARGUMENT_CODE,
                crate::state::UNSUPPORTED_EVENT_MESSAGE.to_string(),
            )
        }
        // `PutBucketLifecycleConfiguration`'s container: the target of a transition is the
        // one member of it the model can refuse by itself, because `TransitionStorageClass`
        // names the six classes a rule may move an object INTO
        // (`smithy_query(query="shape",shape="TransitionStorageClass")`) and `STANDARD` is
        // not among them — an object is already in it. S3 reports a value that IS one of its
        // storage classes (`smithy_query(query="shape",shape="StorageClass")`) but not a
        // transition target as a target class that is not valid for the action naming it,
        // which is an `InvalidArgument` about the VALUE rather than the generic schema
        // refusal: the caller has to change the class, not the shape of its document. A value
        // that names no storage class of this service AT ALL is a different fault — the
        // element's text is outside the vocabulary the published schema declares for it, so
        // the DOCUMENT is what did not validate, which is the refusal this function falls
        // through to.
        //
        // Nothing else in the container is refused here: every other rule it breaks is one
        // the model cannot state, which the handler's own validator refuses
        // ([`crate::state::validate_lifecycle_configuration`]).
        "lifecycleConfiguration" => {
            // A tag predicate's KEY, which the model constrains at one end (`Tag$Key` targets
            // `ObjectKey`, `length {min 1}`, and is itself `@required`): a key of no
            // characters — the element spelled empty, or left out of a predicate that names
            // its value — is a key outside the published bounds on one, which S3 reports with
            // the sentence those bounds publish rather than as a document whose shape is
            // wrong. The same refusal the handler's own validator answers a key it was handed
            // empty with ([`crate::state::tag_key_bounds_message`]), so the two layers cannot
            // word one refusal two ways.
            //
            // Only for a document the published schema otherwise ADMITS, judged by the one
            // reading of that question ([`crate::state::lifecycle_document_rejection`], which
            // the operation itself judges every document by): a predicate whose key element
            // is misspelled or misnested reaches here as a predicate naming no key, and what
            // is wrong with that document is its SHAPE, which is the refusal below.
            if absent_or_empty_key(violation)
                && wire::request_document()
                    .as_deref()
                    .and_then(crate::state::lifecycle_document_rejection)
                    .is_none()
            {
                return Some(Refused {
                    code: crate::state::INVALID_REQUEST_CODE.to_string(),
                    message: crate::state::tag_key_bounds_message(),
                });
            }
            let invalid_target = matches!(violation.kind, ViolationKind::EnumValue(_))
                && segments.any(|segment| segment == "storageClass")
                && crate::ops::types::STORAGE_CLASS_VALUES.contains(&rejected);
            if !invalid_target {
                return None;
            }
            // Which ACTION named it: the two transition actions carry the same target
            // member, and S3's sentence names the action the caller has to fix.
            let action = match violation.path.contains("noncurrentVersionTransitions") {
                true => crate::state::NONCURRENT_VERSION_TRANSITION_ACTION.0,
                false => crate::state::TRANSITION_ACTION.0,
            };
            (
                crate::state::INVALID_ARGUMENT_CODE,
                format!("Invalid target Storage class for {action} action"),
            )
        }
        // `PutBucketIntelligentTieringConfiguration`'s container: a tag predicate's KEY is the
        // one member of it the model can refuse by itself (`Tag$Key` targets `ObjectKey`,
        // `length {min 1}`, and is itself `@required`), and a key of no characters — the
        // element spelled empty, or left out of a predicate that names its value — names no
        // tag an object could carry. S3 reports it against the TAG, under the code it answers
        // a tag that does not pass input validation with
        // ([`crate::state::INVALID_TAG_CODE`]) and this family's own sentence for a key that
        // states nothing ([`crate::state::NULL_OR_EMPTY_TAG_KEY_MESSAGE`]), rather than as a
        // document whose shape is wrong: the document validates as a document and it is the key
        // that is not one.
        //
        // Nothing else in the container is refused here: every other rule it breaks is one the
        // model cannot state, which the handler refuses itself (the tiering day ranges, the id,
        // and the filter's own shape).
        "intelligentTieringConfiguration" if absent_or_empty_key(violation) => (
            crate::state::INVALID_TAG_CODE,
            crate::state::NULL_OR_EMPTY_TAG_KEY_MESSAGE.to_string(),
        ),
        // `PutBucketReplication`'s container: a tag predicate's KEY is the one member of it
        // the model can refuse by itself (`Tag$Key` targets `ObjectKey`, `length {min 1}`, and
        // is itself `@required`), and a key of no characters is a key the predicate cannot
        // select by rather than a document whose shape is wrong — which S3 reports against the
        // KEY, in this family's own sentence for it
        // ([`crate::state::EMPTY_TAG_KEY_MESSAGE`]), under the code it answers a
        // configuration it cannot apply with.
        //
        // Nothing else in the container is refused here: every other rule it breaks is one the
        // model cannot state, which the handler's own validator refuses
        // ([`crate::state::replication_configuration_refusal`]).
        "replicationConfiguration" if absent_or_empty_key(violation) => (
            crate::state::INVALID_REQUEST_CODE,
            crate::state::EMPTY_TAG_KEY_MESSAGE.to_string(),
        ),
        // `PutBucketLifecycleConfiguration`'s
        // `x-amz-transition-default-minimum-object-size` header: the value "indicates which
        // default minimum object size behavior is applied" (that member's own
        // documentation), and the member is an enum over two behaviours, so a value outside
        // it names none the service could apply. S3 reports it as an `InvalidRequest` that
        // ECHOES the value — the caller has to replace that value, and the sentence is what
        // says which one was not a behaviour — rather than as a constraint clause naming the
        // member's path.
        "transitionDefaultMinimumObjectSize" => (
            crate::state::INVALID_REQUEST_CODE,
            format!("Invalid TransitionDefaultMinimumObjectSize found: {rejected}"),
        ),
        // `ListObjectAnnotations`' `max-annotation-results`: the value bounds the page the
        // listing answers, and the member publishes the range it may be asked for within
        // (`range {min 1, max 1000}`), so a value outside it bounds no page S3 would serve —
        // which S3 reports against the published BOUNDS, naming the query parameter the value
        // arrived on, rather than by quoting the modelled member and the constraint clause
        // the generic walk builds. The sentence is the one this service states for every
        // integer argument outside its published range
        // ([`crate::state::integer_argument_bounds_message`], which the `max-buckets` page
        // bound is answered through as well), so the two cannot word that refusal two ways.
        "maxAnnotationResults" => (
            crate::state::INVALID_ARGUMENT_CODE,
            crate::state::integer_argument_bounds_message(
                crate::state::MAX_ANNOTATION_RESULTS_ARGUMENT,
                &crate::state::MAX_ANNOTATION_RESULTS_BOUNDS,
            ),
        ),
        // `PutBucketAcl`'s and `PutObjectAcl`'s `AccessControlPolicy` document: a document S3
        // cannot hold as an access control list is refused against the ACL rather than against
        // the shape of the document — the code is the one S3 publishes for an ACL that does not
        // validate ([`crate::state::MALFORMED_ACL_CODE`]) rather than the schema refusal below,
        // under that code's own FIXED published sentence, which is the same sentence the schema
        // refusal carries. That covers every rule of this document the model can state: the two
        // members it confines to a published set — `Grant$Permission` names the permission
        // granted (`Permission` publishes the five S3 grants) and `Grantee$Type` the kind of
        // grantee it is granted to (`Type` publishes the three), so a value outside either is no
        // grant S3 can hold — and a member the published schema REQUIRES that the document
        // leaves out, `Grantee$Type` above all, which leaves a grantee whose kind nothing
        // states. It is the same refusal the handler's own validator answers these faults with
        // for a grant named in the `x-amz-grant-*` headers
        // ([`crate::state::AclRejection::message`]), and the same one the wrapper in front of
        // these two calls answers a document the codec could build nothing from
        // ([`readable_document::unreadable_document_refusal`]), so no layer words one refusal
        // two ways.
        //
        // Every other rule this document breaks is one the model cannot state, which the
        // handler refuses itself (the grant count, a grantee whose `Type` and members disagree,
        // a group URI that is not predefined, and an owner that does not own the resource).
        "accessControlPolicy" => (
            crate::state::MALFORMED_ACL_CODE,
            crate::state::MALFORMED_ACL_MESSAGE.to_string(),
        ),
        // `PutBucketDefaultStorageClass`'s `DefaultStorageClassConfiguration` document: the one
        // member of it the model confines to a published set is the class the bucket is to write
        // new objects into, and `BucketDefaultStorageClass` publishes exactly two of them
        // ("valid values are STANDARD and INTELLIGENT_TIERING",
        // `DefaultStorageClassConfiguration$DefaultStorageClass`) — a narrower set than the
        // `StorageClass` vocabulary a write may name. A value that IS one of this service's
        // storage classes and is not one of those two names a class this configuration cannot
        // carry: S3 reports it against the CLASS, in the fixed sentence it publishes for one
        // that is not valid for this configuration
        // ([`crate::state::INVALID_DEFAULT_STORAGE_CLASS_MESSAGE`]), with the member and the
        // value as sent in the `<ArgumentName>` / `<ArgumentValue>` pair beside it
        // ([`refused_argument`]), because what the caller has to change is the class. Text
        // naming no storage class of this service at all is the other fault — the element's text
        // is outside the vocabulary the published schema declares for it, so the DOCUMENT is
        // what did not validate, which is the refusal this function falls through to
        // ([`crate::state::default_storage_class_is_unaccepted`] tells the two apart, and the
        // lifecycle transition's own target class is split the same way above).
        "defaultStorageClassConfiguration"
            if matches!(violation.kind, ViolationKind::EnumValue(_))
                && crate::state::default_storage_class_is_unaccepted(rejected) =>
        {
            (
                crate::state::INVALID_ARGUMENT_CODE,
                crate::state::INVALID_DEFAULT_STORAGE_CLASS_MESSAGE.to_string(),
            )
        }
        // `PutBucketAccelerateConfiguration`'s `AccelerateConfiguration` document: its one member
        // is the transfer-acceleration STATE the bucket is to be set to, and an element the
        // document OPENED AND CLOSED around nothing states no state at all — the same thing a
        // container that names no `Status` states, which S3 reports by naming the element that
        // must be specified ([`crate::state::ILLEGAL_ACCELERATE_CONFIGURATION_CODE`], under that
        // code's own fixed sentence) rather than as a document that did not validate. That is
        // the refusal this operation's own handler answers an absent element with, so the
        // boundary and the handler cannot word one refusal two ways. A value the element DOES
        // state that is outside the two `BucketAccelerateStatus` publishes is the other fault:
        // the element's text is outside the vocabulary the published schema declares for it, so
        // what did not validate is the DOCUMENT, which is the refusal this function falls
        // through to.
        "accelerateConfiguration"
            if matches!(violation.kind, ViolationKind::EnumValue(_)) && rejected.is_empty() =>
        {
            (
                crate::state::ILLEGAL_ACCELERATE_CONFIGURATION_CODE,
                crate::state::ILLEGAL_ACCELERATE_CONFIGURATION_MESSAGE.to_string(),
            )
        }
        // The `Tagging` document the two TAG-SET writes carry: `Tag$Key` targets `ObjectKey`,
        // `length {min 1}`, so a key spelled with no characters names no tag the resource could
        // carry. S3 reports it against the TAG, under the code it answers a tag that does not
        // pass input validation with ([`crate::state::INVALID_TAG_CODE`]) and that refusal's own
        // fixed sentence ([`crate::state::INVALID_TAG_KEY_MESSAGE`]), with the key as sent in a
        // member of its own ([`refused_argument`]) — the same refusal the handler's own
        // validator answers every other key that sentence covers with
        // ([`crate::state::TagSetRejection`]) — rather than as a document whose shape is wrong:
        // the document validates as a document and it is the key that is not one. A tag that
        // LEAVES the element out is the other refusal, for the reason
        // [`key_states_nothing`] gives.
        //
        // Only a violation INSIDE the document, which is what [`key_states_nothing`] reads:
        // the same input member binds the `x-amz-tagging` HEADER of the three object writes,
        // and a header is not a document (see [`violation_is_in_request_document`]).
        "tagging" if key_states_nothing(violation) => (
            crate::state::INVALID_TAG_CODE,
            crate::state::INVALID_TAG_KEY_MESSAGE.to_string(),
        ),
        // `PutBucketAnalyticsConfiguration`'s container: a tag predicate's KEY is the one member
        // of it the model can refuse by itself, and a key of no characters names no tag an
        // object could carry — which S3 reports against the TAG, under the same
        // [`crate::state::INVALID_TAG_CODE`] and this family's own sentence for a key outside
        // the published bounds on one ([`crate::state::analytics_tag_key_bounds_message`]),
        // rather than as a document whose shape is wrong.
        //
        // Nothing else in the container is refused here: a document the published schema does
        // not admit never reaches the boundary at all — it is withheld from the codec for that
        // operation to refuse ([`crate::state::analytics_document_rejection`]) — and every other
        // rule the container breaks is one the handler refuses itself (the conjunction's own
        // arity, the id, and the destination account).
        "analyticsConfiguration" if key_states_nothing(violation) => (
            crate::state::INVALID_TAG_CODE,
            crate::state::analytics_tag_key_bounds_message(),
        ),
        // `DeleteObjects`' `Delete` document: `ObjectIdentifier$Key` carries the same
        // `length {min 1}` and is `@required`, so an entry whose key states nothing identifies
        // no object for the batch to delete. S3 reports it against the KEY the entry does not
        // state ([`crate::state::USER_KEY_MUST_BE_SPECIFIED_CODE`]) rather than as a document
        // that does not validate: the document validates as a document, and a batch-delete
        // client reads the difference to decide whether to resend a repaired subset.
        //
        // Nothing else in the document is refused here: how many entries one `Delete` may carry
        // is a bound the model does not state, which the operation refuses itself.
        "delete" if key_states_nothing(violation) => (
            crate::state::USER_KEY_MUST_BE_SPECIFIED_CODE,
            crate::state::USER_KEY_MUST_BE_SPECIFIED_MESSAGE.to_string(),
        ),
        // `CreateBucketMetadataConfiguration`'s `MetadataConfiguration` document and the three
        // table documents the updates of one carry
        // (`AnnotationTableConfigurationUpdates`, `InventoryTableConfigurationUpdates`,
        // `JournalTableConfigurationUpdates`): recorded behaviour for every one of those calls
        // is the code of a request S3 cannot carry out ([`crate::state::INVALID_REQUEST_CODE`])
        // under that refusal's own terse fixed sentence, however the document failed — a value
        // outside the set a member publishes, a required element the document leaves out, a
        // value of the wrong shape for the element carrying it, and bytes no XML reader can
        // walk. The family publishes no schema refusal at all, so the generic schema code would
        // blame the document's shape where S3 states that the REQUEST, as given, is not one it
        // can carry out, and the generic enum clause would quote the modelled member path. ONE
        // row for the create and the three updates, because the code
        // and the sentence belong to the metadata-configuration family rather than to one of
        // its calls — the same refusal the wrapper in front of those calls answers a document
        // the codec could build nothing from
        // ([`readable_document::unreadable_document_refusal`]), so one family answers one way.
        //
        // Nothing else about those containers is refused here: every other rule they break is
        // one the model cannot state, which the handlers refuse themselves — each with
        // [`crate::state::INVALID_REQUEST_CODE`] and that rule's own sentence (the
        // record-expiration range, the KMS key a KMS algorithm needs, and the role an enabled
        // annotation table is filled through).
        member if METADATA_CONFIGURATION_DOCUMENTS.contains(&member) => (
            crate::state::INVALID_REQUEST_CODE,
            crate::state::METADATA_CONFIGURATION_INVALID_REQUEST_MESSAGE.to_string(),
        ),
        _ => {
            // EVERY OTHER member that binds a request HEADER, when the value it carried is
            // outside the set the model publishes for it: S3 reads such a header as naming
            // something it is to do, so a value outside that set names nothing S3 can carry
            // out — which it reports against the HEADER, in the one sentence it publishes for
            // a header value it cannot use ([`crate::state::invalid_header_value_message`]).
            // The generic enum clause would name the modelled member path and the model's own
            // value list instead, which is this emulator's internal spelling and no sentence
            // S3 ever sends.
            //
            // WHICH header the member binds is the operation's own ([`wire::bound_header`]), so
            // ONE rule words that refusal for every enum-valued header of this service rather
            // than a row per operation: a member whose own refusal S3 publishes is worded
            // above, and a member of a request DOCUMENT binds no header, so it is left to the
            // schema refusal [`s3_refusal`] falls through to.
            //
            // The CODE and the SENTENCE are the ones that class of fault carries: a value the
            // CHECKSUM family's headers cannot be used with is a parameter S3 cannot carry out
            // ([`crate::state::INVALID_REQUEST_CODE`], the code an unreadable
            // `x-amz-checksum-*` digest earns too — `crate::state::IntegrityRejection::code`)
            // and names the header alone
            // ([`crate::state::invalid_header_value_message`]); every other such header is a
            // bad ARGUMENT, named with the value the request sent it
            // ([`crate::state::invalid_header_message`], recorded for `CreateBucket`'s own
            // `x-amz-object-ownership`).
            if !matches!(violation.kind, ViolationKind::EnumValue(_)) {
                return None;
            }
            let header = wire::bound_header(member)?;
            return Some(match header.starts_with(crate::state::CHECKSUM_HEADER_PREFIX) {
                true => Refused {
                    code: crate::state::INVALID_REQUEST_CODE.to_string(),
                    message: crate::state::invalid_header_value_message(&header),
                },
                false => Refused {
                    code: crate::state::INVALID_ARGUMENT_CODE.to_string(),
                    message: crate::state::invalid_header_message(&header, rejected),
                },
            });
        }
    };
    Some(Refused {
        code: code.to_string(),
        message,
    })
}

/// Whether `violation` reports a KEY inside the request's DOCUMENT that STATES NOTHING: the
/// element spelled empty, which the `length {min 1}` its shape publishes refuses.
///
/// Two shapes of this service carry such a key — a tag predicate's `Tag$Key` and a batch
/// delete's `ObjectIdentifier$Key`, both targeting `ObjectKey` — and several containers reach
/// them, so the question is asked of the PATH rather than of one container
/// ([`names_a_document_key`]): the path's FIRST segment is the input member the document
/// arrived on, which is what chooses that family's own sentence in [`published_refusal`].
///
/// An element the container LEAVES OUT is a different fault and not this one: a `Tag` or an
/// `Object` entry that omits the element the published schema declares required is a document
/// that does not validate against that schema at all, which is the refusal [`s3_refusal`]
/// falls through to. The CONFIGURATION families whose filters word both the same way say so at
/// their own rows ([`absent_or_empty_key`]).
fn key_states_nothing(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::MinLength(_)) && names_a_document_key(violation)
}

/// As [`key_states_nothing`], widened by the key a predicate LEAVES OUT: the reading the three
/// CONFIGURATION families word the same refusal for, each of whose filters the published schema
/// admits without that element — a predicate naming no key at all is a predicate that selects
/// nothing, which those families report against the key rather than against the document.
fn absent_or_empty_key(violation: &Violation) -> bool {
    key_states_nothing(violation)
        || (matches!(violation.kind, ViolationKind::MissingRequiredMember)
            && names_a_document_key(violation))
}

/// Whether `violation`'s path names a key that travelled INSIDE the request's document.
///
/// Descending past the first segment is the whole of it, for the reason
/// [`violation_is_in_request_document`] gives: a path that is the member ALONE is a SCALAR
/// binding of a member whose name another operation uses for its document — `Tagging`, the
/// `x-amz-tagging` header of the three object writes — and a header carries no key of its own.
fn names_a_document_key(violation: &Violation) -> bool {
    violation
        .path
        .split('.')
        .skip(1)
        .any(|segment| segment == KEY_MEMBER)
}

/// The member a tag predicate's and a delete entry's key arrive on, as a violation path spells
/// it (lowerCamel): `Tag$Key` and `ObjectIdentifier$Key`.
const KEY_MEMBER: &str = "key";

/// The query parameter that addresses S3's Select data plane.
///
/// `SelectObjectContent` is bound at `POST /{Bucket}/{Key+}?select&select-type=2`
/// (`smithy_query(query="operation",operation="SelectObjectContent",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`
/// reports that `@http` uri; `OPERATIONS.md` restates it), so the `select` SUBRESOURCE is
/// what names the feature — `select-type` only says which generation of it the client
/// speaks, and the refusal below is the same for every value of it.
const SELECT_SUBRESOURCE: &str = "select";

/// The query parameter the model's own URI patterns disambiguate two operations bound to one
/// method and path by (`/?x-id=ListBuckets` against `/?x-id=ListDirectoryBuckets`).
const DISCRIMINATOR_PARAMETER: &str = "x-id";

/// The operation a root-path `GET` on the S3 EXPRESS control endpoint names, as the model's
/// routing table keys it.
const LIST_DIRECTORY_BUCKETS: &str = "ListDirectoryBuckets";

/// Every query parameter the DIRECTORY bucket listing itself binds, plus the model's own
/// discriminator: `ContinuationToken` `@httpQuery("continuation-token")` and
/// `MaxDirectoryBuckets` `@httpQuery("max-directory-buckets")`
/// (`smithy_query(query="operation",operation="ListDirectoryBuckets")`).
///
/// What tells that listing from a request that merely LOOKS root-path at this seam: a query
/// naming anything else names another operation of this service.
const DIRECTORY_BUCKET_LISTING_PARAMETERS: &[&str] = &[
    DISCRIMINATOR_PARAMETER,
    "continuation-token",
    "max-directory-buckets",
];

/// Whether `query` — a request URI's query string — carries the parameter `name`, with or
/// without a value. A subresource arrives as a bare flag (`?select`), so a reader that
/// insisted on `=` would miss it.
///
/// This is the reading for a parameter whose PRESENCE is what it states — a subresource, a
/// discriminator. A parameter that states a VALUE is read by [`query_states_a_value`] instead,
/// which is what the credential a presigned request carries is read with
/// ([`crate::state::presents_no_credential`]): a credential is material to resolve, so naming
/// the field without filling it states no credential at all.
pub(crate) fn query_carries(query: &str, name: &str) -> bool {
    query
        .split('&')
        .any(|parameter| parameter.split('=').next().unwrap_or(parameter) == name)
}

/// Whether `query` gives the parameter `name` a value with something IN it.
///
/// The reading for a parameter whose value is what it states rather than its presence: a
/// credential travelling in a presigned request's query is material a signature is resolved
/// and verified against, so a field spelled as a bare flag (`?X-Amz-Credential`) or given an
/// empty value states nothing to resolve and is no presentation of one. Which is why the
/// credential reading does not share [`query_carries`], whose subresource flags carry no value
/// by design.
///
/// `pub(crate)`: the store asks exactly this of a request's query string when it reads whether
/// the request presented a credential there ([`crate::state::presents_no_credential`]), so both
/// read a parameter list the one way.
pub(crate) fn query_states_a_value(query: &str, name: &str) -> bool {
    query_value(query, name).is_some_and(|value| !value.trim().is_empty())
}

/// The VALUE a request URI's query string gives the parameter `name`, or `None` when it
/// carries no such parameter. A parameter spelled as a bare flag (`?id`) states the empty
/// value, which is what it names.
///
/// The first occurrence is what answers, the way a query reader takes one value for one
/// parameter; nothing here decodes, because the callers ask only whether a value is empty.
fn query_value<'q>(query: &'q str, name: &str) -> Option<&'q str> {
    query.split('&').find_map(|parameter| {
        match parameter.split_once('=') {
            Some((key, value)) if key == name => Some(value),
            // A bare flag: the parameter is there and names the empty value.
            None if parameter == name => Some(""),
            _ => None,
        }
    })
}

/// Whether `path` addresses an OBJECT — S3's `/{Bucket}/{Key+}`, a non-empty bucket
/// segment with a non-empty key below it — rather than a bucket or the service root.
fn addresses_object(path: &str) -> bool {
    match path.trim_start_matches('/').split_once('/') {
        Some((bucket, key)) => !bucket.is_empty() && !key.is_empty(),
        None => false,
    }
}

/// The suffix an ACCESS POINT's ALIAS ends in: "bucket names must not end with the suffix
/// `-s3alias`. This suffix is reserved for access point alias names" (Amazon S3 User Guide,
/// *General purpose bucket naming rules*).
///
/// It is the one reserved suffix the API documents as standing IN PLACE OF a bucket name:
/// "access points - when you use this action with an access point for general purpose buckets,
/// you must provide the alias of the access point in place of the bucket name"
/// (`HeadBucketRequest$Bucket`, and the same sentence on every bucket-scoped request of this
/// model). So S3 reads a name of this form as the ADDRESS of an access point rather than as a
/// bucket's name, which is what [`crate::ops::head_bucket`] answers such a request about.
///
/// Held against the published catalog it belongs to
/// (`service_common::s3_bucket_name::RESERVED_SUFFIXES`) by
/// `tests/all/bucket_scoped_refusal_verdicts.rs`, so the two cannot drift.
pub(crate) const ACCESS_POINT_ALIAS_SUFFIX: &str = "-s3alias";

/// Whether `name` is spelled as an ACCESS POINT's ALIAS ([`ACCESS_POINT_ALIAS_SUFFIX`]).
///
/// `pub(crate)`: `HeadBucket` answers a request naming one that reaches no access point about
/// the address rather than about a bucket, and the access-point addresses this emulator DOES
/// hold are resolved before any seam asks this ([`addressed_bucket_in`]), so a name reaching
/// this reached no access point.
pub(crate) fn names_an_access_point_alias(name: &str) -> bool {
    name.ends_with(ACCESS_POINT_ALIAS_SUFFIX)
}

/// Whether `name` is a name the published naming rules RESERVE to another S3 resource kind: an
/// access point alias, an Object Lambda Access Point alias or a Multi-Region Access Point alias.
///
/// Each of those kinds is addressed by a name ending in the suffix reserved to it
/// (`service_common::s3_bucket_name::RESERVED_SUFFIXES` is the published catalog, which is also
/// what `CreateBucket` refuses such a name by), so an address carrying one names that kind of
/// resource and not a general purpose bucket. None of them carries a general purpose bucket's
/// SUB-RESOURCES, which is what the seam that reads this answers such a request about
/// ([`subresource_addressing::unserved_subresource_fault`]); the bucket-scoped calls that are
/// NOT sub-resource calls are answered about the address as before.
///
/// The two reserved suffixes this does NOT read are the ones that name a BUCKET this emulator
/// serves rather than another kind of resource: the DIRECTORY bucket's
/// ([`crate::state::DIRECTORY_BUCKET_SUFFIX`]), created by this model's own `CreateBucket` and
/// addressed by its own sub-resources — the session among them — and the TABLE bucket's, whose
/// warehouse this service serves objects out of
/// (`tests/all/table_bucket_object_writes.rs`). WHICH sub-resources a directory bucket serves is
/// the catalog [`directory_bucket`] holds, judged against the bucket this emulator actually
/// holds.
pub(crate) fn names_another_resource_kind(name: &str) -> bool {
    ::service_common::s3_bucket_name::RESERVED_SUFFIXES
        .iter()
        .filter(|suffix| !SUFFIXES_OF_A_BUCKET_THIS_SERVICE_SERVES.contains(*suffix))
        .any(|suffix| name.ends_with(suffix))
}

/// The reserved suffixes that name a BUCKET this service serves rather than a resource of
/// another kind — see [`names_another_resource_kind`].
const SUFFIXES_OF_A_BUCKET_THIS_SERVICE_SERVES: [&str; 2] = [
    crate::state::DIRECTORY_BUCKET_SUFFIX,
    TABLE_BUCKET_SUFFIX,
];

/// The suffix a TABLE bucket's name ends in: "bucket names must not end with the suffix
/// `--table-s3`" (Amazon S3 User Guide, *General purpose bucket naming rules*), the namespace
/// reserved to the table buckets this emulator serves a warehouse of.
const TABLE_BUCKET_SUFFIX: &str = "--table-s3";

/// Whether the `{Key+}` `path` carries below its bucket segment is made ONLY of path
/// separators (`/`, `//`, …) — a key that is nothing but slashes.
///
/// An object key is "a sequence of Unicode characters whose UTF-8 encoding is at most 1,024
/// bytes long" (`smithy_query(query="doc",shape="ObjectKey")`) and `/` is one of them, so
/// such a suffix addresses an OBJECT of that name exactly as any other suffix does. It needs
/// naming because it is the one key shape whose SEGMENTS are all empty: a route lookup that
/// matches a greedy label by segments finds nothing to bind it to and falls back to the
/// bucket-level operation bound to the same method and the bare path — which would answer a
/// read of an object with a bucket's metadata and a delete of an object as a delete of the
/// BUCKET. See [`wire::key_trailing_slashes_escaped`] for the address such a request is
/// resolved and bound from.
fn addresses_separator_only_key(path: &str) -> bool {
    match path.strip_prefix('/').and_then(|rest| rest.split_once('/')) {
        Some((bucket, key)) => {
            !bucket.is_empty() && !key.is_empty() && key.bytes().all(|byte| byte == b'/')
        }
        None => false,
    }
}

/// Whether a request addresses the S3 Select data plane: the `select` subresource of an
/// object, read from `query` and from `path` — the request's address in PATH-STYLE form
/// ([`EmulatedService::path_style_path`]), so a Select request resolves the same whether
/// its bucket arrived in the path or in the host.
///
/// The method is deliberately not part of this predicate, and costs nothing: it is
/// consulted ONLY for a request no modeled operation claimed, and every other method on an
/// object path (`GET`/`HEAD`/`PUT`/`DELETE`) resolves to its own modeled operation before
/// ever reaching here. What is left is a request that asked S3 for Select and nothing else.
fn addresses_s3_select(path: &str, query: &str) -> bool {
    query_carries(query, SELECT_SUBRESOURCE) && addresses_object(path)
}

/// The query parameter that addresses an object's ATTRIBUTES.
///
/// `GetObjectAttributes` is bound at `GET /{Bucket}/{Key+}?attributes`
/// (`smithy_query(query="operation",operation="GetObjectAttributes")` reports that `@http`
/// uri), so the `attributes` SUBRESOURCE is what names the call.
const ATTRIBUTES_SUBRESOURCE: &str = "attributes";

/// The operation a read of an object's attributes names, as the model's routing table keys
/// it.
const GET_OBJECT_ATTRIBUTES: &str = "GetObjectAttributes";

/// The query parameter that addresses a DIRECTORY bucket's session.
///
/// `CreateSession` is bound at `GET /{Bucket}?session`
/// (`smithy_query(query="operation",operation="CreateSession",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`
/// reports that `@http` uri), so the `session` SUBRESOURCE is what names the feature.
const SESSION_SUBRESOURCE: &str = "session";

/// The operation a `GET /{Bucket}?session` against a GENERAL PURPOSE bucket names.
///
/// A session is a DIRECTORY bucket's subresource: `CreateSession` "creates a session that
/// establishes temporary security credentials to support fast authentication and
/// authorization for the Zonal endpoint API operations on directory buckets" (its own
/// documentation), and a general purpose bucket has no such subresource at all. S3 does not
/// refuse a query parameter that names no subresource of the bucket it was addressed to — it
/// ignores it — so what is left of the request is `GET /{Bucket}`, the bucket's own listing,
/// which is the operation bound to that method and path with no subresource.
const LISTING_WITHOUT_SUBRESOURCE: &str = "ListObjects";

/// The query parameter a bucket configuration's id arrives in.
///
/// Every one of the twelve id-addressed bucket configuration operations binds its id as
/// `Id` `@httpQuery("id")` (`smithy_query(query="operation",
/// operation="PutBucketAnalyticsConfiguration")`; `OPERATIONS.md` restates the same binding
/// for the metrics, S3 Inventory and S3 Intelligent-Tiering families), so ONE parameter
/// name names the id of all of them.
const CONFIGURATION_ID_PARAMETER: &str = "id";

/// The bucket subresources whose READ, WRITE and DELETE are addressed by a configuration
/// id, as `(subresource, method, operation)`.
///
/// Each row is one `@http` uri the model binds — `GET`/`PUT`/`DELETE`
/// `/{Bucket}?<subresource>` with `Id` required — for the four families a bucket holds
/// per-id configurations of: analytics, metrics, S3 Inventory and S3 Intelligent-Tiering.
/// The `GET` row names the family's LISTING, which is the operation the model binds at that
/// same method and path with NO id and so the one a read that identifies no configuration
/// asks for.
///
/// Read by [`EmulatedService::configuration_subresource_operation`], the one place a
/// subresource call that states no id is kept off the bucket-level route.
const ID_ADDRESSED_CONFIGURATION_ROUTES: &[(&str, &str, &str)] = &[
    ("analytics", "GET", "ListBucketAnalyticsConfigurations"),
    ("analytics", "PUT", "PutBucketAnalyticsConfiguration"),
    ("analytics", "DELETE", "DeleteBucketAnalyticsConfiguration"),
    ("metrics", "GET", "ListBucketMetricsConfigurations"),
    ("metrics", "PUT", "PutBucketMetricsConfiguration"),
    ("metrics", "DELETE", "DeleteBucketMetricsConfiguration"),
    ("inventory", "GET", "ListBucketInventoryConfigurations"),
    ("inventory", "PUT", "PutBucketInventoryConfiguration"),
    ("inventory", "DELETE", "DeleteBucketInventoryConfiguration"),
    (
        "intelligent-tiering",
        "GET",
        "ListBucketIntelligentTieringConfigurations",
    ),
    (
        "intelligent-tiering",
        "PUT",
        "PutBucketIntelligentTieringConfiguration",
    ),
    (
        "intelligent-tiering",
        "DELETE",
        "DeleteBucketIntelligentTieringConfiguration",
    ),
];

/// The refusal S3 publishes for a body member whose value the validating walk WITHHELD.
///
/// The walk drops the value of a member the model marks `@sensitive`
/// (`SSEKMSEncryption$KMSKeyArn` is one), so a refusal it words for such a member quotes a
/// value that is no longer there. The value half is restored from the door's own echo of the
/// request and the clause is then worded by [`s3_refusal`], the one place S3's refusal rules
/// live: a value this service publishes a refusal for keeps that refusal — which for the KMS
/// key ARN is the pair of sentences that judgement is worded in
/// ([`crate::state::invalid_target_kms_key_arn_message`]), neither of which echoes the
/// submitted ARN — and everything else keeps exactly the wording the walk behind the
/// door would have given it.
fn submitted_value_wording(
    refused: &[(Violation, ::service_common::validation::SubmittedEcho)],
) -> Option<Refused> {
    let (violation, echo) = refused.first()?;
    let restored =
        ::service_common::validation_message::quoting_the_whole_submitted_value(violation.clone(), echo);
    Some(s3_refusal(&restored))
}

/// The refusal this service words for a value the boundary rejected OUTSIDE the request
/// document, or `None` for one it leaves to the layers behind the door.
///
/// Only a value whose document carries MEMBERS of its own is worded here
/// ([`refused_argument`] decides which): those members can be written only by the renderer
/// below ([`EmulatedService::detailed_refusal`]), which the front door is what routes such a
/// refusal through — every other refused value keeps exactly the wording the walk behind the
/// door gives it, through [`Service::override_refusal`].
///
/// The value half is restored from the door's own echo of the request first, because the
/// sentence depends on it: which of the two copy-source faults a value carries is read off
/// the value ([`crate::state::copy_source_fault`]).
fn uri_value_wording(
    refused: &[(Violation, ::service_common::validation::SubmittedEcho)],
) -> Option<Refused> {
    let (violation, echo) = refused.first()?;
    let restored = ::service_common::validation_message::quoting_the_whole_submitted_value(
        violation.clone(),
        echo,
    );
    refused_argument(&restored).map(|_| s3_refusal(&restored))
}

/// The refusal an ID-ADDRESSED bucket configuration call words for a value the boundary
/// rejected outside its document — the `id` that addresses the configuration above all.
///
/// Worded through [`s3_refusal`], the one place this service's refusal rules live, so the
/// code and the sentence are the ones that seam already chooses for such a value (an `id`
/// the request states none of is [`crate::state::INVALID_CONFIGURATION_ID_CODE`], the same
/// refusal a handler answers an id it was handed empty with). What attaching it to the
/// operation BUYS is the renderer: a wording routes the refusal through
/// [`EmulatedService::worded_refusal`], so the answer carries this service's own
/// request-correlation ids rather than the framework renderer's.
fn configuration_id_wording(
    refused: &[(Violation, ::service_common::validation::SubmittedEcho)],
) -> Option<Refused> {
    let (violation, echo) = refused.first()?;
    let restored = ::service_common::validation_message::quoting_the_whole_submitted_value(
        violation.clone(),
        echo,
    );
    Some(s3_refusal(&restored))
}

/// The refusal the S3 INVENTORY write words for an `id` argument the boundary rejected —
/// the one it rejects being an `id` the request states none of, which the model makes a
/// required `@httpQuery` member.
///
/// The inventory write does not report that as an argument refusal: the `id` argument and
/// the document's own `Id` name ONE configuration, so a request that states no id addresses
/// no configuration the payload describes, and recorded behaviour of that disagreement is
/// the code S3 answers a request it could not carry out with
/// ([`crate::state::INTERNAL_ERROR_CODE`], HTTP 500) — the same answer the handler gives an
/// `id` that states ANOTHER configuration's id
/// (`crate::ops::put_bucket_inventory_configuration`), so the two cannot disagree about one
/// rule. Every other value this operation carries outside its document keeps the wording
/// [`s3_refusal`] gives it.
fn inventory_configuration_id_wording(
    refused: &[(Violation, ::service_common::validation::SubmittedEcho)],
) -> Option<Refused> {
    let (violation, echo) = refused.first()?;
    // The violation path names the INPUT MEMBER the value arrived on, lowerCamel — which for
    // `Id` is the parameter's own name ([`CONFIGURATION_ID_PARAMETER`]), the spelling
    // [`published_refusal`] reads it under as well.
    if violation.path.split('.').next() == Some(CONFIGURATION_ID_PARAMETER) {
        return Some(Refused {
            code: crate::state::INTERNAL_ERROR_CODE.to_string(),
            message: crate::state::INTERNAL_ERROR_MESSAGE.to_string(),
        });
    }
    let restored = ::service_common::validation_message::quoting_the_whole_submitted_value(
        violation.clone(),
        echo,
    );
    Some(s3_refusal(&restored))
}

/// The refusal a listing earns for a PAGE BOUND whose text states no count at all, with the
/// members S3's document names it by — or `None` for a request that stated none.
///
/// The page bound is judged BEFORE every other parameter of the same request
/// (`crate::ops::list_objects_v2` states that order, and the listings judge it for themselves
/// through [`wire::rejected_max_keys`] and its siblings), so this is answered ahead of the
/// wording the boundary chose for another value of the same listing — a listing carrying an
/// unusable page bound beside an unusable `encoding-type` is refused for the bound.
///
/// Worded from the one sentence this service states for an integer argument that is no integer
/// ([`crate::state::not_an_integer_argument_message`]) and named by the pair every refused
/// argument carries, so the answer is the same one the handler gives when the boundary has
/// nothing to say.
fn unreadable_page_bound_refusal() -> Option<(Refused, crate::scaffolded::ErrorDetail)> {
    let (parameter, value) = wire::unreadable_page_bound()?;
    Some((
        Refused {
            code: crate::state::INVALID_ARGUMENT_CODE.to_string(),
            message: crate::state::not_an_integer_argument_message(parameter),
        },
        crate::scaffolded::ErrorDetail::Argument {
            name: parameter.to_string(),
            value: Some(value),
        },
    ))
}

/// The DETAIL members S3's document carries for the request field `violation` names, or `None`
/// for a field whose refusal carries no member of its own.
///
/// Two shapes of detail: the `<ArgumentName>` / `<ArgumentValue>` pair that names a refused
/// ARGUMENT, and the `<TagKey>` that names the refused TAG of a tag set.
///
/// S3's `InvalidArgument` document names the field it rejected and the value that field
/// carried (Amazon S3 API Reference, *Error responses*), which for a HEADER is the header as
/// the API publishes it, for a QUERY PARAMETER the parameter as it publishes that, and the
/// value as the request sent it. The two copy DIRECTIVES, the listings' `encoding-type` and
/// the annotation listing's `max-annotation-results` are that case; `x-amz-copy-source` is the
/// one where the refusal is about the value being unreadable AS a reference, so the document
/// names the FIELD in both halves — there is no text to echo that is not the caller's own.
///
/// The rows are the fields whose value the BOUNDARY itself can reject — the value is put into
/// the form the member's pattern is applied to before the pattern sees it
/// ([`crate::state::canonical_copy_source`]), so what is left for the boundary to reject on
/// the copies is one of these three headers, and a page bound is rejected by the range its own
/// member publishes. The pair can only be WRITTEN by this service's own renderer
/// ([`ErasedServiceDefinition::refusal_response`] is where it is attached), which a boundary
/// refusal reaches through the FRONT DOOR, so every operation binding a field named here is
/// served behind that door ([`front_door`]).
fn refused_argument(violation: &Violation) -> Option<crate::scaffolded::ErrorDetail> {
    let member = violation.path.split('.').next()?;
    let (name, value) = match member {
        // The `Tagging` document the two TAG-SET writes carry: a refusal about one TAG of a tag
        // set is named by the TAG rather than by an argument — S3's document carries the
        // `<TagKey>` the caller has to fix, which is the only thing that says WHICH tag of the
        // set was refused, since the sentence [`published_refusal`] states for it is fixed text
        // naming none. The same member a handler's own tag-set refusal carries
        // ([`crate::scaffolded::Scaffolded::tag_set`]), so one refusal is named one way
        // whichever layer makes it. The key is echoed AS SENT, which for the key the model's
        // own floor refuses is the empty string.
        //
        // Only a violation INSIDE the document, for the reason [`key_states_nothing`] gives:
        // the same input member binds the `x-amz-tagging` header of the three object writes.
        //
        // The `Tags` a CREATE asks its bucket to come into being with carry the very same
        // `Tag$Key`, one container deeper ("an array of tags that you can apply to the bucket
        // that you're creating", `CreateBucketConfiguration$Tags`), so the key the model's own
        // floor refuses there is named by the same member of the same document: WHICH tag of
        // the set the caller must change is a property of the TAG, not of the operation that
        // carried it, and the sentence [`published_refusal`] states for it is one fixed text
        // for every path a tag set arrives on.
        "tagging" | "createBucketConfiguration" if key_states_nothing(violation) => {
            return Some(crate::scaffolded::ErrorDetail::Tag {
                key: violation.value.clone().unwrap_or_default(),
                value: None,
            })
        }
        COPY_SOURCE_MEMBER => (
            crate::state::COPY_SOURCE_ARGUMENT,
            crate::state::COPY_SOURCE_ARGUMENT.to_string(),
        ),
        "metadataDirective" => (
            METADATA_DIRECTIVE_HEADER,
            violation.value.clone().unwrap_or_default(),
        ),
        "taggingDirective" => (
            TAGGING_DIRECTIVE_HEADER,
            violation.value.clone().unwrap_or_default(),
        ),
        // The third copy directive, the three other write headers whose value the model
        // confines to a published set, and the two attribute headers — the listings' optional
        // fields and `GetObjectAttributes`' own required ones: the document names the HEADER the
        // caller has to fix — read off the OPERATION's own
        // binding ([`wire::bound_header`], the same reading [`published_refusal`]'s last arm
        // words a refused header by, so neither can drift from the model) — and echoes the
        // value as the request sent it, exactly as it does for the two directives above. For
        // the listings' header the value is bound to one ENTRY of a list, so the violation's
        // path names the entry's position, which is no part of the request a caller wrote:
        // the entry it carried is the whole of what says which of the names it listed was
        // refused; `x-amz-object-attributes` echoes the HEADER as sent for the same reason it
        // does where the member is reported missing ([`attributes_header_argument`]), the
        // entries being what the caller wrote and the position no part of it.
        "annotationDirective"
        | "objectLockMode"
        | "objectLockLegalHoldStatus"
        | "serverSideEncryption"
        | "optionalObjectAttributes" => {
            return Some(crate::scaffolded::ErrorDetail::Argument {
                name: wire::bound_header(member)?,
                value: Some(violation.value.clone().unwrap_or_default()),
            })
        }
        OBJECT_ATTRIBUTES_MEMBER => return attributes_header_argument(member),
        "encodingType" => (
            crate::state::ENCODING_TYPE_PARAMETER,
            violation.value.clone().unwrap_or_default(),
        ),
        // The CLASS a bucket's default storage class configuration states, for the half of that
        // refusal that is about the class rather than about the document
        // ([`crate::state::default_storage_class_is_unaccepted`]): the document names the member
        // the class arrived in ([`crate::state::DEFAULT_STORAGE_CLASS_ARGUMENT`]) and echoes the
        // class as the document spelled it, exactly as it does for the fields above — the fixed
        // sentence beside it names neither.
        "defaultStorageClassConfiguration"
            if violation
                .value
                .as_deref()
                .is_some_and(crate::state::default_storage_class_is_unaccepted) =>
        {
            (
                crate::state::DEFAULT_STORAGE_CLASS_ARGUMENT,
                violation.value.clone().unwrap_or_default(),
            )
        }
        // `ListObjectAnnotations`' page bound, which the model binds to the query parameter
        // [`crate::state::MAX_ANNOTATION_RESULTS_ARGUMENT`] and bounds with a range of its own,
        // so a value outside that range is refused by the boundary: the document names the
        // PARAMETER a caller has to fix — not the modelled member the value was bound to — and
        // echoes the bound it asked for, exactly as it does for the three fields above.
        "maxAnnotationResults" => (
            crate::state::MAX_ANNOTATION_RESULTS_ARGUMENT,
            violation.value.clone().unwrap_or_default(),
        ),
        // A REQUIRED query parameter whose text the boundary WITHHELD from the codec, which is
        // reported as the member being missing: the parameter and the text it carried, read
        // through the one place that pair is built ([`withheld_parameter_argument`]), so the
        // refusal names the same parameter whichever layer reports it.
        member if withheld_parameter_argument(member).is_some() => {
            return withheld_parameter_argument(member)
        }
        _ => return None,
    };
    Some(crate::scaffolded::ErrorDetail::Argument {
        name: name.to_string(),
        value: Some(value),
    })
}

/// The REQUIRED query parameters of this service whose text the boundary may WITHHOLD from the
/// codec, as `(the input member a violation path names, the parameter S3's document names it
/// by)`.
///
/// One row. `partNumber` is the only parameter this service withholds text for that the model
/// also makes `@required` — on the part WRITE and the part READ
/// (`smithy_query(query="operation",operation="UploadPart,GetPart")` reports
/// `PartNumber: {httpQuery: "partNumber", required: true}`) — so it is the only one whose
/// refusal reaches a client as a member that is MISSING rather than as a value that was
/// refused. Every other withheld parameter is optional, and the operation that binds it answers
/// the refusal itself with the text in hand.
const WITHHELD_REQUIRED_PARAMETERS: [(&str, &str); 1] =
    [("partNumber", crate::state::PART_NUMBER_ARGUMENT)];

/// The `<ArgumentName>` / `<ArgumentValue>` pair S3's document names a REQUIRED query parameter
/// the boundary WITHHELD from the codec by, or `None` for a member that really was absent.
///
/// A parameter whose text the boundary kept from the codec
/// ([`wire::QUERY_PARAMETERS_JUDGED_BY_THE_HANDLER`] states which and why) binds no member at
/// all, so an operation the model makes it `@required` on is refused for a member that is
/// missing — and a missing member carries no value for the document to echo. The text survives
/// on the request's own query, recorded as it was withheld
/// ([`wire::withheld_query_value`]), which is what the `<ArgumentValue>` carries beside the
/// `<ArgumentName>` naming the parameter: the same pair the handler's own refusal of such a
/// value names it by ([`crate::scaffolded::Scaffolded::invalid_part_number_argument`]), so one
/// refused value is named one way whichever layer refused it.
///
/// `member` is the input member as a violation path spells it (lowerCamel).
fn withheld_parameter_argument(member: &str) -> Option<crate::scaffolded::ErrorDetail> {
    let parameter = WITHHELD_REQUIRED_PARAMETERS
        .into_iter()
        .find(|(bound, _)| *bound == member)
        .map(|(_, parameter)| parameter)?;
    let value = wire::withheld_query_value(parameter)?;
    Some(crate::scaffolded::ErrorDetail::Argument {
        name: parameter.to_string(),
        value: Some(value),
    })
}

/// The input member `GetObjectAttributes` binds `x-amz-object-attributes` from, as a violation
/// path spells it (lowerCamel): `ObjectAttributes`
/// (`smithy_query(query="operation",operation="GetObjectAttributes")`).
const OBJECT_ATTRIBUTES_MEMBER: &str = "objectAttributes";

/// The `<ArgumentName>` / `<ArgumentValue>` pair S3's document names a refused
/// `x-amz-object-attributes` by, or `None` for another member — and for a request that sent no
/// such header at all, which is refused about the header itself rather than about a value.
///
/// The member is a REQUIRED `@httpHeader` bound to a LIST, so a header naming no field at all
/// binds nothing and is reported as that member being MISSING — and a missing member carries no
/// value for the document to echo. The text survives on the request's own header, recorded as it
/// arrived ([`wire::object_attributes_header_as_sent`]), which is what the `<ArgumentValue>`
/// carries beside the `<ArgumentName>` naming the header: the same pair the handler's own
/// refusal of such a value names it by (`crate::ops::get_object_attributes`), so one refused
/// value is named one way whichever layer refused it.
///
/// `member` is the input member as a violation path spells it (lowerCamel).
fn attributes_header_argument(member: &str) -> Option<crate::scaffolded::ErrorDetail> {
    if member != OBJECT_ATTRIBUTES_MEMBER {
        return None;
    }
    let value = wire::object_attributes_header_as_sent()?;
    Some(crate::scaffolded::ErrorDetail::Argument {
        name: crate::state::OBJECT_ATTRIBUTES_HEADER.to_string(),
        value: Some(value),
    })
}

/// The input member the two copies bind `x-amz-copy-source` from, as a violation path spells
/// it (lowerCamel): `CopySource`
/// (`smithy_query(query="operation",operation="CopyObject,UploadPartCopy")`).
const COPY_SOURCE_MEMBER: &str = "copySource";

/// The headers `CopyObject` binds its three directives from
/// (`smithy_query(query="operation",operation="CopyObject")` reports
/// `MetadataDirective: {httpHeader: "x-amz-metadata-directive"}`,
/// `TaggingDirective: {httpHeader: "x-amz-tagging-directive"}` and
/// `AnnotationDirective: {httpHeader: "x-amz-object-annotation-directive"}`) — the names S3's
/// document reports as the argument it rejected.
///
/// `pub(crate)` for the copy itself: the directives are ARGUMENTS the copy states, so a value
/// outside a directive's published set is refused in the order a write judges its request
/// headers in ([`object_write`]'s own header) and therefore by the operation
/// ([`wire::HEADERS_JUDGED_IN_THE_WRITE_ORDER`] is what withholds such a value from the codec).
pub(crate) const METADATA_DIRECTIVE_HEADER: &str = "x-amz-metadata-directive";
/// See [`METADATA_DIRECTIVE_HEADER`].
pub(crate) const TAGGING_DIRECTIVE_HEADER: &str = "x-amz-tagging-directive";
/// See [`METADATA_DIRECTIVE_HEADER`].
pub(crate) const ANNOTATION_DIRECTIVE_HEADER: &str = "x-amz-object-annotation-directive";

/// The operations this service serves from a table of its OWN — the AUDITED ones, and the
/// ones behind a FRONT DOOR — and why each is.
///
/// Every call that ADMINISTERS a bucket is a management event of the account, so every one of
/// those operations is here behind the recorder that writes its record
/// ([`management_events::audited_table`]): this is the one table `override_operation`
/// resolves an operation out of before the generated one, which is what makes the record a
/// property of serving the call rather than of the route it arrived on.
///
/// A door re-reads the request it is handed, finds the modelled constraints it breaks, and
/// words the refusal through the service's own renderer — which is the only way a refusal
/// the BOUNDARY makes can carry the members S3's document carries for it (the walk the
/// framework runs behind the door renders its own refusal directly). Everything a door does
/// not refuse is handed to the operation, which owns deserialize -> validate -> handle ->
/// serialize exactly as before.
///
/// * `UpdateObjectEncryption` — its payload's KMS key ARN is `@sensitive`, so the validating
///   walk withholds the value its refusal would otherwise quote; the door restores it and
///   this service words the refusal of that member itself ([`submitted_value_wording`]).
/// * `CopyObject` and `UploadPartCopy` — the refusal of an `x-amz-copy-source` the modelled
///   pattern rejects carries the sentence its fault publishes and the argument pair naming
///   the header ([`uri_value_wording`]).
/// * `PutBucketMetricsConfiguration` and `DeleteBucketMetricsConfiguration` — the two calls
///   of the metrics plane whose refusal the BOUNDARY makes: a `MetricsConfiguration`
///   document whose `Filter` is not exactly one member (refused by this service's own codec
///   before a member is built, see [`wire::union_arity_violation`]) and a call that states
///   no configuration id at all. Behind the door those answer in the envelope every other
///   answer of this service carries, named by the pair of ids S3 mints
///   ([`EmulatedService::worded_refusal`]); the framework's own renderer mints ids of a
///   different shape, which a client, a log correlator and a support request all read.
/// * `PutBucketInventoryConfiguration` — the one call whose refusal of a value outside its
///   document S3 answers at another STATUS: a put that states no configuration id addresses
///   no configuration its document describes, which S3 reports as a request it could not
///   carry out ([`inventory_configuration_id_wording`]). A service-level seam is handed the
///   violations alone, so only a door can place that refusal on this one operation. It is
///   also served behind [`readable_document::ReadableDocument`], so an inventory document
///   this service's published schema cannot READ answers the same refusal as one it reads and
///   does not validate.
/// * The four listings of what a bucket holds — `ListObjects`, `ListObjectsV2`,
///   `ListObjectVersions` and `ListMultipartUploads` — each of which binds the
///   `encoding-type` whose refusal names the parameter and echoes its value
///   ([`uri_value_wording`]).
/// * `ListObjectAnnotations` — the listing of one object's annotations, whose page bound the
///   model bounds with a range of its own, so the BOUNDARY refuses a value outside it and
///   S3's document for that refusal names the query parameter and echoes the bound asked for
///   ([`uri_value_wording`] again).
///
/// Those last three groups are bucket-level calls, so they are served where their RECORD is
/// built ([`management_events::audited_table`]), each with its door — and the listings with
/// the counting as well — INSIDE the recorder: one entry per operation, so an operation that
/// is wrapped for its refusal, counted and recorded is still served once.
///
/// The table also holds the one operation this service serves that the model does not
/// declare at all — the BROWSER-FORM upload ([`post_object`]) — because this is where the
/// operations this service resolves itself are kept.
///
/// And it is where the operations whose answers are COUNTED into the addressed bucket's
/// `AWS/S3` request metrics are served from, each wrapped in
/// [`request_metrics::Metered`], so a wrapped operation is reached by both address forms and
/// by nothing else. An operation that is both wrapped here for its refusal and counted is
/// served as ONE entry, the door inside the counting.
fn front_door<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> smithy_server_runtime::OperationRoutingTable {
    use ::service_common::front_door::FrontDoor;
    use smithy_server_runtime::Operation;

    // Every call that ADMINISTERS a bucket is a management event of this service, recorded in
    // the account's event history where CloudTrail's `LookupEvents` reads it — so this table
    // starts as the AUDIT table ([`management_events::audited_table`]), which holds every one
    // of those operations behind the recorder, the three configuration calls served behind a
    // door and the four listings served counted behind one among them. Everything below is
    // added to it, so one table answers `override_operation` for every request this service
    // resolves itself.
    let mut table = management_events::audited_table(engine);
    // The one object-plane call this service serves behind a door and records as neither
    // class: its payload's KMS key ARN is `@sensitive`, so the refusal of that member is
    // worded by this service rather than by the walk that withheld the value
    // ([`submitted_value_wording`]). It acts on one object's contents, so no
    // management record may hold it (see [`management_events`] for which calls are in neither
    // catalog).
    //
    // It is also served behind [`readable_document::ReadableDocument`]: its payload is a
    // UNION, and a document that names none of its members — `<ObjectEncryption/>` — is one
    // the published schema cannot read at all, which S3 answers with the same refusal as a
    // document it reads and does not validate rather than with the codec's own report of a
    // union with nothing set. What the call is refused for AHEAD of that document — a target
    // key stated outside the form its member publishes, and the OBJECT the call addresses —
    // answers first ([`ahead_of_the_document::object_encryption_target`] holds both, and
    // [`readable_document`] says why a schema refusal never speaks first).
    table.add_operation(
        crate::ops::update_object_encryption::UpdateObjectEncryption::<Eng>::NAME,
        Box::new(readable_document::ReadableDocument::in_front_of::<
            crate::ops::update_object_encryption::UpdateObjectEncryption<Eng>,
            _,
            _,
        >(
            FrontDoor::worded(
                crate::ops::update_object_encryption::UpdateObjectEncryption::new(Arc::clone(
                    engine,
                )),
                submitted_value_wording,
            ),
            crate::ops::update_object_encryption::UpdateObjectEncryption::<Eng>::NAME,
            engine,
        )),
    );
    // The listing of one object's ANNOTATIONS, served behind a door for the same reason the
    // four listings of what a bucket holds are: its page bound is refused by the range the
    // model publishes for it, and S3's document for that refusal names the query parameter and
    // echoes the bound asked for ([`uri_value_wording`] words it, [`refused_argument`] names
    // the pair). It is a call on one object, so no management record may hold it either
    // (see [`management_events`]).
    table.add_operation(
        crate::ops::list_object_annotations::ListObjectAnnotations::<Eng>::NAME,
        Box::new(
            FrontDoor::worded(
                crate::ops::list_object_annotations::ListObjectAnnotations::new(Arc::clone(engine)),
                submitted_value_wording,
            )
            .wording_uri(uri_value_wording),
        ),
    );
    // What the account's CloudTrail delivers for the calls on an object's CONTENTS: one
    // recorder for every data-event row below and in [`request_metrics::serve_metered`], so
    // two of them cannot report one call differently ([`data_events`]).
    let data_events = Arc::new(data_events::ObjectDataEvents::new(Arc::clone(engine)));
    // The two copies are the operations this service serves BOTH behind a door and with
    // their answers counted into the addressed bucket's request metrics: a copy writes the
    // destination object, so it is a `PUT` request of that object's bucket
    // ([`request_metrics`]). One entry per operation, so the door and the counting are the
    // same served operation rather than two — and each is a DATA event of the object it
    // writes, which that same entry records inside both wrappers and delivers outside them
    // ([`data_events`]).
    request_metrics::meter_behind_door(
        &mut table,
        engine,
        &data_events,
        crate::ops::copy_object::CopyObject::new(Arc::clone(engine)),
        request_metrics::RequestKind::Put,
    );
    request_metrics::meter_behind_door(
        &mut table,
        engine,
        &data_events,
        crate::ops::upload_part_copy::UploadPartCopy::new(Arc::clone(engine)),
        request_metrics::RequestKind::Put,
    );
    // And the operations whose answers are counted and nothing else: the object data plane
    // and the listings of what a bucket holds.
    request_metrics::serve_metered(&mut table, engine, &data_events);
    // And the object operations this service wraps in nothing else, each the data event of
    // the object it acts on ([`data_events::serve_object_data_events`]).
    data_events::serve_object_data_events(&mut table, engine, &data_events);
    // The BROWSER-FORM upload, which is not a modelled operation at all: no routing-table
    // entry is bound to `POST /{Bucket}`, so such a request resolved to nothing and the
    // framework answered it as unwritten. It is held in this table because that is where
    // this service keeps the operations it resolves itself, under a key the model's own
    // protocol never produces ([`post_object::POST_OBJECT`]).
    //
    // Its answers are COUNTED into the addressed bucket's request metrics like every other
    // request this service serves on a bucket: one `POST` request of that bucket
    // ([`request_metrics::RequestKind::Post`]), counted around the operation so that the
    // status, the bytes and the two latencies counted are the ones the caller really got —
    // a refused upload included — and judged against the key the submitted form named
    // ([`request_metrics::form_upload_keys`]), because a form carries its key in its document
    // rather than in its address.
    table.add_operation(
        post_object::POST_OBJECT,
        Box::new(request_metrics::Metered::naming_in_document(
            post_object::PostObject::new(Arc::clone(engine)),
            Arc::clone(engine),
            request_metrics::RequestKind::Post,
            request_metrics::form_upload_keys,
        )),
    );
    // The refusal of a Zonal endpoint request whose S3 EXPRESS SESSION TOKEN authorizes
    // nothing on the bucket it addressed, one entry per condition: the seam that decides
    // which condition it is hands back a borrow of an operation this service already holds,
    // so the three answers are built here rather than per request. See
    // [`express_session`] for the rule and for why it is answered as an operation.
    for (key, refusal) in express_session::SESSION_DENIED_KEYS {
        table.add_operation(key, Box::new(express_session::SessionDenied::new(refusal)));
    }
    // And the refusal a request addressing a DIRECTORY bucket earns for naming an operation
    // that kind of bucket does not serve, one entry per operation of the catalog: the sentence
    // names the operation, so the answer is built here rather than per request. See
    // [`directory_bucket`] for the rule and for why it is answered as an operation.
    for (operation, key, feature) in directory_bucket::UNSUPPORTED_BY_A_DIRECTORY_BUCKET {
        table.add_operation(
            key,
            Box::new(directory_bucket::RefuseUnsupportedOperation::new(
                operation, feature,
            )),
        );
    }
    // And the refusal a request earns for the bucket NAME it addresses, held here for the
    // same reason and under a key of the same kind
    // ([`invalid_bucket_name::REFUSE_INVALID_BUCKET_NAME`]): it stands in front of every
    // operation of this service that addresses a bucket, which no routing key can name.
    table.add_operation(
        invalid_bucket_name::REFUSE_INVALID_BUCKET_NAME,
        Box::new(invalid_bucket_name::RefuseInvalidBucketName::new()),
    );
    // And the refusal a request earns for naming MORE THAN ONE sub-resource of the resource it
    // addressed, held here for the same reason and under a key of the same kind
    // ([`conflicting_subresources`]): it stands in front of every operation of this service that
    // binds a sub-resource, which no routing key can name.
    table.add_operation(
        conflicting_subresources::REFUSE_CONFLICTING_SUBRESOURCES,
        Box::new(conflicting_subresources::RefuseConflictingSubresources::new()),
    );
    // And the refusal a request earns for the ADDRESS its sub-resource selector names: a method
    // that sub-resource serves no operation on, and a `versionId` stated against one no
    // operation of this model addresses by a version ([`subresource_addressing`]). Held here for
    // the same reason and under a key of the same kind: it stands in front of every operation of
    // this service that binds a sub-resource, which no routing key can name.
    table.add_operation(
        subresource_addressing::REFUSE_SUBRESOURCE_ADDRESSING,
        Box::new(subresource_addressing::RefuseSubresourceAddressing::new()),
    );
    // And the refusal a call on one MULTIPART UPLOAD earns for stating no object key at all,
    // held here for the same reason and under a key of the same kind
    // ([`upload_without_a_key`]): it stands in front of every operation of the multipart
    // loop, which no routing key can name.
    table.add_operation(
        upload_without_a_key::REFUSE_UPLOAD_WITHOUT_A_KEY,
        Box::new(upload_without_a_key::RefuseUploadWithoutAKey::new()),
    );
    // And the refusal a write earns for the FRAMING of its body: a body sent in the
    // `aws-chunked` transfer encoding that states no payload length says nothing about how
    // long the object it carries is ([`chunked_upload`]). Held here for the same reason and
    // under a key of the same kind: it stands in front of every write of this service.
    table.add_operation(
        chunked_upload::REFUSE_UNFRAMED_CHUNKED_BODY,
        Box::new(chunked_upload::RefuseUnframedChunkedBody::new()),
    );
    // And the refusal a framed write earns for the TRAILING DATA its body carried: trailing
    // headers that are not the ones `x-amz-trailer` declared, or a trailing checksum that is
    // not a digest of the payload received ([`chunked_upload`]). Held here for the same reason
    // and under a key of the same kind: it stands in front of every write of this service.
    table.add_operation(
        chunked_upload::REFUSE_MALFORMED_TRAILER,
        Box::new(chunked_upload::RefuseMalformedTrailer::new()),
    );
    // And the refusal a request earns for the integrity value it declared over its own
    // PAYLOAD: a digest that is not the payload's, or an algorithm named with no digest under
    // it ([`request_checksum`]). Held here for the same reason and under a key of the same
    // kind: it stands in front of every operation whose model says that value describes the
    // request body, which no routing key can name.
    table.add_operation(
        request_checksum::REFUSE_REQUEST_CHECKSUM,
        Box::new(request_checksum::RefuseRequestChecksum::new()),
    );
    // And the refusals a request presenting its own QUERY CREDENTIAL earns, one entry per
    // condition: the credential travels in a presentation no authenticator registered with
    // the framework can read, so this service recomputes its signature itself and answers the
    // request from here ([`legacy_query_credential`]). Held in this table for the same reason
    // the refusals above are, and under keys of the same kind.
    for (key, refusal) in legacy_query_credential::QUERY_CREDENTIAL_DENIED_KEYS {
        table.add_operation(
            key,
            Box::new(legacy_query_credential::QueryCredentialDenied::new(refusal)),
        );
    }
    // And the refusals a SigV4-SIGNED request earns for what this service checks about it
    // beyond comparing its signature — an `x-amz-` header its signed-header list does not
    // name, a payload that does not hash to the digest it declared, and a signature taken
    // over a header value SigV4 states folded ([`sigv4_verification`]). Held here for the
    // same reason the refusals above are, and under keys of the same kind: each stands in
    // front of every operation of this service, which no routing key can name.
    for (key, refusal) in sigv4_verification::SIGV4_VERIFICATION_DENIED_KEYS {
        table.add_operation(
            key,
            Box::new(sigv4_verification::SigV4VerificationDenied::new(refusal)),
        );
    }
    // And the refusal a request earns for an ADDRESS whose relative segments climb above the
    // root, which names no resource under the root it was sent to ([`path_above_root`]):
    // held here for the same reason, and refused before anything about a bucket, a key or a
    // credential is read.
    table.add_operation(
        path_above_root::REFUSE_PATH_ABOVE_ROOT,
        Box::new(path_above_root::RefusePathAboveRoot::new()),
    );
    // And the refusal a request earns for the CREDENTIAL it presents — a session whose
    // principal no longer exists — held here for the same reason and under a key of the same
    // kind ([`withdrawn_credential`]): it stands in front of every operation of this service,
    // which no routing key can name.
    table.add_operation(
        withdrawn_credential::REFUSE_WITHDRAWN_CREDENTIAL,
        Box::new(withdrawn_credential::RefuseWithdrawnCredential::new()),
    );
    // And the refusal a request earns for the EXPECTED BUCKET OWNER it names, when that value
    // is no account id at all ([`expected_bucket_owner`]): held here for the same reason and
    // under a key of the same kind, because it stands in front of every operation of this
    // service that carries the header.
    table.add_operation(
        expected_bucket_owner::REFUSE_EXPECTED_BUCKET_OWNER,
        Box::new(expected_bucket_owner::RefuseExpectedBucketOwner::new()),
    );
    // And the refusal a request earns for the REGION its credential scope names, when that is
    // not the Region whose endpoint it reached ([`credential_scope_region`]): held here for the
    // same reason and under a key of the same kind, because the scope stands in front of every
    // operation of this service that addresses a bucket.
    table.add_operation(
        credential_scope_region::REFUSE_CREDENTIAL_SCOPE_REGION,
        Box::new(credential_scope_region::RefuseCredentialScopeRegion::new()),
    );
    // And the REDIRECT it earns for addressing a bucket that another Region's endpoint serves
    // ([`bucket_region_redirect`]): held here for the same reason and under a key of the same
    // kind, because where a bucket is served stands in front of every operation of this service
    // that addresses one.
    table.add_operation(
        bucket_region_redirect::REDIRECT_TO_BUCKET_REGION,
        Box::new(bucket_region_redirect::RedirectToBucketRegion::new()),
    );
    // And the refusal it earns when that value is a well-formed account id that is not the
    // owner of the bucket it addressed ([`expected_bucket_owner::RefuseForeignBucketOwner`]):
    // held here for the same reason and under a key of the same kind, because the guard stands
    // in front of every operation that carries the header and is judged before the request's
    // own document.
    table.add_operation(
        expected_bucket_owner::REFUSE_FOREIGN_BUCKET_OWNER,
        Box::new(expected_bucket_owner::RefuseForeignBucketOwner::new()),
    );
    // And the WEBSITE ENDPOINT, the one surface of this service that is not the REST API at
    // all: a request addressed to a bucket's website host is served from here
    // ([`website_endpoint`]), under a key of the same kind as the refusals above, because no
    // modelled route can name an endpoint.
    table.add_operation(
        website_endpoint::WEBSITE_ENDPOINT,
        Box::new(website_endpoint::WebsiteEndpoint::new(Arc::clone(engine))),
    );
    // And the SELECT data plane, which no routing-table entry claims either: the one operation
    // of this model whose output is a `@streaming` event-stream union, so the scaffold
    // generator typed none of it. What this service answers such a request — the
    // authorization refusal its caller earns, else the refusal of the withdrawn feature — is
    // [`select_object_content`], served from here because the first half needs the store and
    // the calling principal, which only an operation is given.
    table.add_operation(
        select_object_content::SELECT_OBJECT_CONTENT,
        Box::new(select_object_content::SelectObjectContent::new(Arc::clone(
            engine,
        ))),
    );
    table
}

/// The `com-amazonaws-s3-amazons3` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The SAME shared engine the generated entry threaded into every operation, kept here
    /// too because several seams of this file read this service's own store — the bucket a
    /// refused anonymous request addressed ([`Self::anonymous_refusal_message`]) among them.
    /// Never a store of its own: it is the `Arc` the router handed to `new`.
    engine: Arc<Eng>,
    /// This service's wire protocol, built ONCE here because
    /// [`Service::override_protocol`] hands back a borrow of it. See [`wire`] for what it
    /// changes about the generated one: the output document of the operations the model
    /// marks `s3UnwrappedXmlOutput` carries no envelope.
    protocol: UnwrappedXmlRestXml,
    /// The operations served behind this service's front door, each for the refusal only a
    /// door can word — see [`front_door`] for the list and the reason. Built from the SAME
    /// shared engine, so a wrapped operation reads and writes the one store.
    door: smithy_server_runtime::OperationRoutingTable,
    /// The EMPTY table, which is the model's own answer for a request on a surface the model
    /// declares no operation on at all: the WEBSITE ENDPOINT. Handed to the framework in place
    /// of the generated routing table while such a request is being served
    /// ([`ErasedServiceDefinition::routing_table`]), so the endpoint's own operation — and not
    /// the REST route that happens to share the request's method and path — is what states how
    /// such a request is authenticated.
    unmodelled_surface: smithy_server_runtime::OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // What the wire layer asks when it has to tell a virtual-hosted-style address from a
        // path-style one ([`addressed_in_host`]): whether a name is an address this emulator
        // serves a bucket's objects at. The closure captures the SAME shared engine every
        // operation reads, so the answer is the store's rather than a copy of it; it is
        // read-only.
        let buckets = Arc::clone(&engine);
        let addresses_a_bucket: wire::BucketLookup =
            Arc::new(move |name: &str| addressed_bucket_in(&*buckets, name).is_some());
        // And which ACCESS POINT an address reaches, when it reaches one: the wire layer
        // resolves the address ONCE per request, so every `{Bucket}` label binds the bucket
        // the request reaches and the decision taken on it knows the access point it came
        // through ([`crate::state::access_points`]). Read-only, over the same engine.
        let access_points = Arc::clone(&engine);
        let addressed_access_point: wire::AccessPointLookup = Arc::new(move |name: &str| {
            crate::state::access_points::addressed_access_point_in(&*access_points, name)
        });
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            door: front_door(&engine),
            unmodelled_surface: OperationRoutingTable::new(),
            engine,
            protocol: UnwrappedXmlRestXml::new()
                .with_buckets(addresses_a_bucket)
                .with_access_points(addressed_access_point),
        }
    }

    /// The operation a READ of an object's ATTRIBUTES names when it states no attribute at
    /// all — no `x-amz-object-attributes` header, or one carrying no field name — or `None`
    /// for every other request, which keeps the route the generated table gives it.
    ///
    /// The model binds `GetObjectAttributes` at `GET /{Bucket}/{Key+}?attributes` with
    /// `ObjectAttributes` as a REQUIRED `@httpHeader` member
    /// (`smithy_query(query="operation",operation="GetObjectAttributes")`), and the generated
    /// table drops a route whose required bindings the request does not carry — so such a call
    /// fell through to the route bound to the same method and path with no subresource, which
    /// is `GetObject`, and was answered with the object's BODY. The `attributes` subresource is
    /// not the object: S3 serves such a request as the attributes call it addressed, refused
    /// for the header it did not state ([`published_refusal`] words that refusal from the
    /// member the boundary reports absent), so it is resolved here rather than becoming a read
    /// of the object itself.
    ///
    /// The address is read in the PATH-STYLE form every route of this service is bound in
    /// ([`Self::path_style_path`]), so the two address forms resolve alike, and only an OBJECT
    /// path resolves: `?attributes` on a bucket addresses no object for attributes to be read
    /// off.
    fn object_attributes_without_the_header(&self, req: &RtRequest) -> Option<&dyn ErasedOperation> {
        if req.method() != http::Method::GET {
            return None;
        }
        if !query_carries(wire::request_query(req.uri()), ATTRIBUTES_SUBRESOURCE) {
            return None;
        }
        if !addresses_object(&self.path_style_path(req)) {
            return None;
        }
        // A header the request DID send leaves the generated table's own lookup to resolve
        // the call, and the boundary and the handler to judge the fields it names.
        if req
            .headers()
            .get(crate::state::OBJECT_ATTRIBUTES_HEADER)
            .is_some()
        {
            return None;
        }
        // Served behind this service's FRONT DOOR where that operation is one of the door's
        // ([`front_door`]), exactly as a request the generated table resolves is, and from the
        // generated table otherwise.
        self.door
            .get(GET_OBJECT_ATTRIBUTES)
            .or_else(|| self.entry.routing_table().get(GET_OBJECT_ATTRIBUTES))
    }

    /// The front-door entry for `req`, when the operation its address names is one served
    /// behind the door ([`front_door`]), else `None` so the generated routing table resolves
    /// the request exactly as it always did.
    ///
    /// The key is the one the ENTRY's protocol resolves — the same key the generated table
    /// is read by — so this names no route of its own.
    fn front_door_operation(&self, req: &RtRequest) -> Option<&dyn ErasedOperation> {
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.door.get(key)
    }

    /// The operation the MODEL's own routing table names for `req`, read by the key the
    /// entry's protocol resolves — the lookup the framework itself would perform if this
    /// service's routing seam resolved nothing.
    ///
    /// Performed HERE, as the last step of that seam, so every request this service serves is
    /// resolved by the seam rather than by the framework's fallback: a request whose address
    /// the seam had to rewrite (a virtual-hosted one) resolves the same route a path-style
    /// request does, and one the seam has nothing of its own for keeps the route it always had.
    ///
    /// Resolving a route is NOT admitting a caller, and this step cannot become one: the
    /// operation handed back is the model's own, which declares the model's own
    /// `@auth` schemes, and those are what the framework verifies the request under before the
    /// operation runs — so an unsigned request resolved here is refused for its signature
    /// exactly as it would have been had the framework resolved it. What the SURFACE table
    /// decides ([`ErasedServiceDefinition::routing_table`]) is which keys state NO scheme for
    /// the surface the request reached: the operations this service serves unsigned, which
    /// judge the ANONYMOUS principal against the bucket's own ACL, policy and Block Public
    /// Access settings, as S3 does for public content. Every other key leaves the model's
    /// SigV4 in force for that caller. `tests/all/unsigned_modelled_route_authentication.rs`
    /// pins that over the kinds of modelled route, and
    /// `tests/all/anonymous_object_reads.rs` pins the one case an unsigned caller IS served.
    fn modelled_operation(&self, req: &RtRequest) -> Option<&dyn ErasedOperation> {
        let key = self.entry.protocol().routing_key(req).ok()?.to_string();
        self.entry.routing_table().get(&key)
    }

    /// Whether `name` is an address this emulator serves a bucket's objects at — a bucket it
    /// holds, or an access point that fronts one — the question an ADDRESS resolves against
    /// (see [`addressed_in_host`] and [`addressed_bucket_in`]). Read-only: the guard is
    /// taken, the answer is read, and nothing is written.
    fn addresses_a_bucket(&self, name: &str) -> bool {
        addressed_bucket_in(&*self.engine, name).is_some()
    }

    /// The WEBSITE surface `req` addresses ([`website_endpoint::addressed_website_of`]), or
    /// `None` for a request addressed to anything else.
    ///
    /// The one place this service's routing seam asks that question, so the surface a request
    /// is admitted on and the operation it is served by cannot disagree. Which bare-domain
    /// hosts reach the Region's own website endpoint is read off this account's own buckets
    /// ([`website_endpoint::reaches_the_endpoint_in`]). Read-only: the guard is taken, the
    /// answer is read, and nothing is written.
    fn addressed_website<'r>(
        &self,
        req: &'r RtRequest,
    ) -> Option<website_endpoint::AddressedWebsite<'r>> {
        website_endpoint::addressed_website_of(req, &|host| {
            website_endpoint::reaches_the_endpoint_in(&*self.engine, host)
        })
    }

    /// The bucket a VIRTUAL-HOSTED-STYLE request REACHES through the first label of its host,
    /// when that label is an address of one ([`addressed_in_host`]) — the one place both
    /// routing seams below ask that question, so the route a request resolves and the address
    /// its refusal is judged against cannot disagree about which bucket was named. `path` is
    /// the request's own path, which the caller has already read and which the answer depends
    /// on (a path-style request names its bucket there, and is never read out of the host).
    ///
    /// The bucket, not the label: an access point's endpoint label addresses the bucket that
    /// access point fronts, so what goes back in front of the key is the bucket every route
    /// of this service binds its `{Bucket}` label from.
    fn host_addressed_bucket(&self, req: &RtRequest, path: &str) -> Option<String> {
        let host = request_host_of(req)?;
        let label = addressed_in_host(host, path, &|name| self.addresses_a_bucket(name))?;
        if holds_bucket_in(&*self.engine, label) {
            return Some(label.to_string());
        }
        // An ACCESS POINT's endpoint label: the bucket it fronts is reached only by a request
        // that access point's data plane serves ([`access_point_serves`]); the whole path is
        // the key for this address form, so that is what decides it.
        let route = crate::state::access_points::addressed_access_point_in(&*self.engine, label)?;
        access_point_serves(req.method(), path).then_some(route.bucket)
    }

    /// `path` with the bucket its own first segment REACHES in front of it, for a PATH-STYLE
    /// request whose first segment is an access point's address rather than a bucket's name —
    /// `None` for every other request, whose path already names the bucket it reaches.
    fn access_point_addressed_path(&self, method: &str, path: &str) -> Option<String> {
        access_point_addressed_path(method, path, &|address| {
            crate::state::access_points::addressed_access_point_in(&*self.engine, address)
        })
    }

    /// What `req` earns for the REGION it names against the Region whose endpoint it reached
    /// and the Region of the bucket it addressed, served as the operation that answers it, or
    /// `None` for a request this rule has nothing to say about.
    ///
    /// Two different answers, because two different things can be wrong with where a call was
    /// made, and a client acts on each differently:
    ///
    /// * its credential scope names another Region than the endpoint it REACHED — the scope is
    ///   part of the signing key, so such a request was built for another endpoint and S3
    ///   refuses it for the authorization header ([`credential_scope_region`]). Judged first,
    ///   because a request S3 cannot have signed at this endpoint is answered about its head
    ///   before anything it addressed;
    /// * the endpoint it reached is not the one that serves the bucket it addressed — a bucket
    ///   is served only at the endpoint of the Region it was created in, so such a request is
    ///   REDIRECTED to that Region ([`bucket_region_redirect`]), with nothing wrong about its
    ///   authorization header at all.
    ///
    /// WHICH Region's endpoint the request reached is its host's, where that host names one
    /// ([`bucket_region_redirect::endpoint_region`]). A host that names NO endpoint of this
    /// service — the local name this emulator is reached under — states no endpoint Region at
    /// all: the only Region such a request states is its credential scope, and the Region the
    /// call had to be signed for is the Region of the BUCKET it addressed, which is the one
    /// Amazon S3 serves that bucket at. So such a request's scope is held against the bucket's
    /// own Region and earns the header refusal when the two differ, and nothing is redirected,
    /// because no endpoint was named to redirect away from.
    ///
    /// The bucket is read in the PATH-STYLE form every route of this service is bound in
    /// ([`Self::path_style_path`]), so a virtual-hosted-style request and an access point's
    /// address are judged about the bucket they reach.
    ///
    /// Four requests are not judged: one presenting no credential scope this emulator can read
    /// (the ANONYMOUS caller, which names no Region at all), one addressing no bucket this
    /// emulator holds (there is no Region to compare, and the operation's own bucket-absent
    /// refusal answers it), one addressed to the GLOBAL endpoint, which is "not an endpoint
    /// for any one Region" ([`crate::state::host_addresses_global_endpoint`]) and so expects no
    /// Region of its own, and one whose credential travels in its QUERY rather than in an
    /// `Authorization` header. Nor is any request whose signature this process cannot
    /// reproduce, for the reason the body states.
    ///
    /// Read-only: the guard is taken, the bucket's Region is read, and nothing is written.
    fn refuses_the_addressed_region(&self, req: &RtRequest) -> Option<&dyn ErasedOperation> {
        // A credential that travels in the QUERY is a PRESIGNED URL, which is handed to a
        // caller already built and which that caller cannot re-sign: the Region in it is the
        // Region of the call that MINTED it, and the holder of the URL has no scope of its own
        // to correct. Refusing such a URL would refuse a caller for a choice it never made —
        // and, for a URL this emulator itself published for a later fetch, would make the
        // announced address unfetchable. So the Region is held against the one presentation a
        // client composes per request.
        req.headers().get(http::header::AUTHORIZATION.as_str())?;
        // The Region a scope names is part of the SIGNING KEY the signature was derived under,
        // so holding a request to it is a judgement about that request's SIGNATURE — and this
        // service takes such a judgement only for a credential whose secret this process can
        // READ, which is the same narrowing the other signature judgement of this service is
        // under (`sigv4_verification`'s own module docs state the rule): a signature this
        // process cannot reproduce is one it cannot establish is the sender's, and with request
        // authentication off no key pair is published at all, so no request is judged here and
        // this rule never demands of a request a signature the rest of the emulator does not
        // verify. The scope is what BOTH answers below rest on — it decides the header refusal,
        // and it names the endpoint of the redirect for a request whose host names no Region —
        // so the whole seam is behind that one narrowing rather than half of it.
        let scope = sigv4::request_credential_scope(req)?;
        ::service_common::sigv4_sent_bytes::published_secret(&scope.access_key_id)?;
        let signed_for = scope.region;
        if signed_for.is_empty() {
            return None;
        }
        // The GLOBAL endpoint is "not an endpoint for any one Region", so it expects no Region
        // of its own and a request addressed to it is left alone.
        let host = request_host_of(req).unwrap_or_default();
        if crate::state::host_addresses_global_endpoint(host) {
            return None;
        }
        let path = self.path_style_path(req);
        let bucket = first_path_segment(&path)?;
        let held = self.addressed_bucket_region(bucket)?;
        // WHICH Region's endpoint this request reached, for the one address form that states
        // it: a host naming one of this service's own Regional endpoints.
        let reached = bucket_region_redirect::endpoint_region(host);
        // The Region this request had to be SIGNED for. The endpoint it reached, where its
        // address names one; otherwise the Region of the bucket it addressed, because a host
        // naming no endpoint of this service states no endpoint Region and the only Region
        // whose endpoint serves that bucket is the bucket's own.
        let expected = reached.unwrap_or(held.as_str());
        if signed_for != expected {
            credential_scope_region::remember(&signed_for, expected);
            return self
                .door
                .get(credential_scope_region::REFUSE_CREDENTIAL_SCOPE_REGION);
        }
        // And the bucket is served at its OWN Region's endpoint alone, so a request whose
        // address names another Region's is redirected there. Only an address that names a
        // Region can be wrong about one: a request that named no endpoint has none to be
        // redirected away from.
        if reached.is_none_or(|reached| reached == held) {
            return None;
        }
        bucket_region_redirect::remember(&held);
        self.door
            .get(bucket_region_redirect::REDIRECT_TO_BUCKET_REGION)
    }

    /// The Region the bucket `name` was created in, as this store holds it, or `None` for a
    /// name this emulator holds no bucket under. Read-only: the guard is taken, the Region is
    /// read, and nothing is written.
    fn addressed_bucket_region(&self, name: &str) -> Option<String> {
        let state = crate::state::service_state(&*self.engine)?;
        let region = state.lock().bucket(name).map(|bucket| bucket.region.clone());
        region
    }

    /// The address `req` names, in the PATH-STYLE form every route of this service is bound
    /// in (`/{Bucket}`, `/{Bucket}/{Key+}`): a virtual-hosted-style request carries its
    /// bucket in the host and the key alone in the path, so the bucket is put back in front
    /// of it ([`path_with_bucket`], the same normalization [`Service::override_operation`]
    /// routes from); a path-style request's path already is that form and is borrowed
    /// unchanged.
    ///
    /// An ACCESS POINT's address names the bucket it fronts, in either form: the host label
    /// of its endpoint resolves through [`Self::host_addressed_bucket`], and its ARN or its
    /// alias in the first path segment through [`Self::access_point_addressed_path`] — so
    /// every seam of this service reads the bucket the request REACHES.
    fn path_style_path<'r>(&self, req: &'r RtRequest) -> Cow<'r, str> {
        let path = wire::request_path(req.uri());
        match self.host_addressed_bucket(req, path) {
            Some(bucket) => Cow::Owned(path_with_bucket(&bucket, path)),
            None => match self.access_point_addressed_path(req.method(), path) {
                Some(addressed) => Cow::Owned(addressed),
                None => Cow::Borrowed(path),
            },
        }
    }

    /// Whether `req` presents a credential this account will not accept: a long-term access
    /// key the account holds and has DEACTIVATED, or a session credential whose PRINCIPAL is
    /// gone, so its access key id resolves to nobody — a session of a role the account no
    /// longer holds, or holds under another id than the mint read (see
    /// [`withdrawn_credential`]).
    ///
    /// The key is read from the request's own credential scope, which is the one thing about a
    /// request a client cannot choose for itself once the signature is verified; a request
    /// presenting none — the anonymous caller — presents no credential of either kind.
    /// Read-only in the stores it asks, and it answers `false` for every credential the
    /// account still accepts.
    fn presents_a_withdrawn_credential(&self, req: &RtRequest) -> bool {
        let Some(scope) = sigv4::request_credential_scope(req) else {
            return false;
        };
        withdrawn_credential::presents_a_withdrawn_credential(
            &*self.engine,
            &scope.access_key_id,
        )
    }

    /// Whether `req` asks for the `session` subresource of a bucket that has none: a
    /// GENERAL PURPOSE bucket this emulator holds, addressed in either form (the address is
    /// read in the PATH-STYLE form every route of this service is bound in, so a
    /// virtual-hosted-style request resolves the same way).
    ///
    /// Read-only: the guard is taken, the bucket's kind is read, and nothing is written. A
    /// name this emulator holds no bucket for answers `false` — there is no bucket whose kind
    /// says the subresource is not its, so the request keeps the route the model gives it and
    /// is answered about the address it named.
    fn addresses_session_of_general_purpose_bucket(&self, req: &RtRequest) -> bool {
        if !query_carries(wire::request_query(req.uri()), SESSION_SUBRESOURCE) {
            return false;
        }
        let path = self.path_style_path(req);
        let Some(name) = first_path_segment(&path) else {
            return false;
        };
        if addresses_object(&path) {
            return false;
        }
        crate::state::service_state(&*self.engine).is_some_and(|state| {
            state
                .lock()
                .bucket(name)
                .is_some_and(|bucket| !bucket.is_directory())
        })
    }

    /// Whether `req` is the listing of this account's DIRECTORY buckets rather than of its
    /// general purpose ones.
    ///
    /// Two operations of this model are bound to `GET /` — `ListBuckets` at
    /// `/?x-id=ListBuckets` and `ListDirectoryBuckets` at `/?x-id=ListDirectoryBuckets`
    /// (`smithy_query(query="operation",operation="ListBuckets,ListDirectoryBuckets")`) —
    /// and AWS tells them apart by the ENDPOINT the request reached: the directory-bucket
    /// listing is served by `s3express-control.<region>.amazonaws.com` and the general
    /// purpose one by `s3.<region>.amazonaws.com`. A client of this emulator reaches both
    /// under one host, so the address cannot decide it and the `x-id` discriminator is one
    /// AWS SDKs do not reliably put on the wire. What the request does carry is the SCOPE it
    /// was signed for: the control endpoint's signing name is `s3express`
    /// ([`signed_for_s3_express`]), and no other operation of this model is bound to the
    /// root path, so a root-path request signed for it is this listing. The `x-id` the model
    /// publishes is honoured too, for a client that does send it.
    ///
    /// The QUERY has to be this listing's own as well ([`DIRECTORY_BUCKET_LISTING_PARAMETERS`]):
    /// a request addressing a bucket this emulator does NOT hold carries that bucket in its
    /// host and nothing in its path-style address, so a Zonal `GET /{Bucket}?list-type=2`
    /// against an absent directory bucket reaches this seam looking like a root-path request —
    /// and a query naming another operation's subresource is that operation's request,
    /// answered about the address it named, never this listing.
    fn addresses_directory_bucket_listing(&self, req: &RtRequest) -> bool {
        if req.method() != http::Method::GET {
            return false;
        }
        if first_path_segment(&self.path_style_path(req)).is_some() {
            return false;
        }
        let query = wire::request_query(req.uri());
        let names_another_request = query
            .split('&')
            .filter(|parameter| !parameter.is_empty())
            .map(|parameter| parameter.split('=').next().unwrap_or(parameter))
            .any(|name| !DIRECTORY_BUCKET_LISTING_PARAMETERS.contains(&name));
        if names_another_request {
            return false;
        }
        signed_for_s3_express(req)
            || query_value(query, DISCRIMINATOR_PARAMETER) == Some(LIST_DIRECTORY_BUCKETS)
    }

    /// The refusal `req`'s S3 EXPRESS SESSION earns, served as the operation that answers it,
    /// or `None` for a request this rule has nothing to say about.
    ///
    /// A request addressing no bucket names nothing for a session to be scoped to, and one
    /// that neither presents a session token nor is signed with a session's own key pair
    /// presents no session at all. Everything else is judged against the sessions
    /// `CreateSession` vended — "temporary security credentials are scoped to the bucket and
    /// expire after 5 minutes" — on the request's address read in the PATH-STYLE form every
    /// route of this service is bound in, so a virtual-hosted-style Zonal request (the form a
    /// client addresses a directory bucket in) is judged about the bucket its host named.
    ///
    /// Read-only: the guard is taken, the verdict is read, and nothing is written.
    fn refused_session_token(&self, req: &RtRequest) -> Option<&dyn ErasedOperation> {
        let path = self.path_style_path(req);
        let bucket = first_path_segment(&path)?;
        let state = crate::state::service_state(&*self.engine)?;
        let now = ::std::time::SystemTime::now();
        // WHICH session the request presents: the TOKEN it carries, else the key pair it is
        // SIGNED with — a request that presents no token may still be signed with a session's
        // own key pair, which carries the same scope and the same expiry: "temporary security
        // credentials are scoped to the bucket and expire after 5 minutes", so such a request
        // reaches the bucket its session was created for while that session lives. A
        // credential that is not a session's says nothing, which leaves every other request
        // of this service exactly as it was.
        let presented = match express_session::presented_token(req) {
            Some(token) => crate::state::PresentedSession::Token(token.to_string()),
            None => crate::state::PresentedSession::Credential(
                sigv4::request_credential_scope(req)?.access_key_id,
            ),
        };
        let (verdict, read_only) = {
            let store = state.lock();
            (
                store.presented_session_verdict(&presented, bucket, now)?,
                store
                    .presented_session_scope(&presented, now)
                    .is_some_and(|scope| scope.mode == crate::state::SessionMode::ReadOnly),
            )
        };
        if let Some(key) = express_session::denial_key(verdict) {
            return self.door.get(key);
        }
        // A session that covers the bucket still grants only what its MODE does: "a ReadOnly
        // session is constrained to execute the following Zonal endpoint API operations"
        // (`CreateSessionRequest$SessionMode`), so a request under one that names any other
        // operation of this model is refused here — whichever operation it addressed, and
        // before that operation runs. See [`express_session::READ_ONLY_SESSION_OPERATIONS`].
        if read_only
            && !express_session::read_only_session_serves(
                self.addressed_operation(req).as_deref(),
            )
        {
            return self.door.get(express_session::REFUSE_READ_ONLY_SESSION);
        }
        None
    }

    /// The operation that answers `req` for the OPERATION it names, when the bucket it
    /// addresses is a DIRECTORY bucket and that operation is one such a bucket does not serve
    /// ([`directory_bucket::UNSUPPORTED_BY_A_DIRECTORY_BUCKET`]) — else `None`, which is every
    /// request addressing a general purpose bucket, every request addressing no bucket this
    /// emulator holds, and every operation S3 Express does serve.
    ///
    /// The bucket is read in the PATH-STYLE form every route of this service is bound in
    /// ([`Self::path_style_path`]), so a virtual-hosted-style Zonal request — the form a client
    /// addresses a directory bucket in — is judged about the bucket its host named; and it is
    /// resolved against the STORE rather than off the name, so only a bucket this emulator
    /// really holds as a directory bucket narrows the surface. A name nothing holds keeps the
    /// answer it would otherwise get, which is the bucket-absent refusal the addressed
    /// operation itself answers.
    ///
    /// Read-only: the guard is taken, the addressed bucket's kind is read, and nothing is
    /// written.
    fn refuses_the_addressed_operation(&self, req: &RtRequest) -> Option<&dyn ErasedOperation> {
        let path = self.path_style_path(req);
        let addressed = first_path_segment(&path)?;
        let state = crate::state::service_state(&*self.engine)?;
        let directory = {
            let store = state.lock();
            store
                .bucket(addressed)
                .is_some_and(crate::state::Bucket::is_directory)
        };
        if !directory {
            return None;
        }
        let operation = self.addressed_operation(req)?;
        self.door.get(directory_bucket::refusal_key(&operation)?)
    }

    /// Why the integrity value `req` declared over its own PAYLOAD cannot be accepted, as the
    /// operation that answers that refusal — `None` for a request that declared none, for one
    /// addressing an operation whose model says no such value describes its body, and for one
    /// whose declared value IS the digest of the body received ([`request_checksum`] holds the
    /// rule and the catalogue).
    ///
    /// The cheap half comes first: a request carrying none of those headers — the
    /// overwhelmingly common case — is answered without resolving the operation it addressed
    /// or reading its body.
    fn refuses_the_request_checksum(&self, req: &RtRequest) -> Option<&dyn ErasedOperation> {
        if !request_checksum::declares_an_integrity_value(req) {
            return None;
        }
        let operation = self.addressed_operation(req)?;
        request_checksum::refusal_of(&operation, req)?;
        self.door.get(request_checksum::REFUSE_REQUEST_CHECKSUM)
    }

    /// The operation of this model `req`'s address names, or `None` for a request whose
    /// address resolves to none.
    ///
    /// Resolved through the ENTRY's own protocol — the one carrying this service's
    /// model-derived routes — over the request's PATH-STYLE address
    /// ([`with_path_style_address`]), so a virtual-hosted-style Zonal request (the form a
    /// client addresses a directory bucket in) names the same operation a path-style one does.
    /// Nothing of the store is read and nothing is written: this is the route lookup the
    /// routing seam itself makes, asked for the NAME alone.
    fn addressed_operation(&self, req: &RtRequest) -> Option<String> {
        let routable = match self.host_addressed_bucket(req, wire::request_path(req.uri())) {
            Some(bucket) => Some(with_path_style_address(req, &bucket)?),
            None => None,
        };
        let asked = routable.as_ref().unwrap_or(req);
        self.entry
            .protocol()
            .routing_key(asked)
            .ok()
            .map(|key| key.to_string())
    }

    /// Whether `req` is a `POST` addressed to a BUCKET itself, which is the browser-form
    /// upload of an object: "the POST operation adds an object to a specified bucket by using
    /// HTML forms" (Amazon S3 API Reference, *POST Object*).
    ///
    /// Three things make it that request, and the model can express none of them: the METHOD,
    /// an address naming the BUCKET rather than an object (read in the PATH-STYLE form every
    /// route of this service is bound in, so a virtual-hosted-style form POST — which carries
    /// its bucket in the host and `/` as its whole path — resolves the same way), and a query
    /// naming NO subresource (`POST /{Bucket}?delete` is `DeleteObjects`, a modelled
    /// operation).
    ///
    /// The PAYLOAD is deliberately not among them: the form submission is the only thing this
    /// endpoint serves, so a `POST` announcing any other media type is refused the method by
    /// the operation itself ([`post_object::PostObject`]) rather than answered as an operation
    /// nobody wrote.
    ///
    /// Nothing is read out of the store here, so this costs one method comparison for every
    /// request that is not a `POST`.
    fn addresses_bucket_post(&self, req: &RtRequest) -> bool {
        if req.method() != http::Method::POST {
            return false;
        }
        if !wire::request_query(req.uri()).is_empty() {
            return false;
        }
        let path = self.path_style_path(req);
        first_path_segment(&path).is_some() && !addresses_object(&path)
    }

    /// The operation a request on an ID-ADDRESSED bucket configuration subresource names
    /// when it states no configuration id — none at all, or an empty one — or `None` for
    /// every other request, which keeps the route the generated table gives it.
    ///
    /// The model binds each of those reads, writes and deletes at `/{Bucket}?<subresource>`
    /// with `Id` as a REQUIRED `@httpQuery` member
    /// ([`ID_ADDRESSED_CONFIGURATION_ROUTES`]), and the generated table drops a route whose
    /// required bindings the request does not carry — so a call that names the subresource
    /// but no id falls through to the route bound to the BARE path, which for `PUT` is
    /// `CreateBucket` and for `DELETE` is `DeleteBucket`. A bucket subresource is not the
    /// bucket: S3 serves such a request as the subresource call it addressed — the LISTING of
    /// that subresource for a `GET`, which is the operation the model binds there with no id,
    /// and the write or the delete it addressed for the other two, refused for the id it did
    /// not state — so it is resolved here rather than becoming a create or a delete of the
    /// bucket itself.
    ///
    /// An id the request states EMPTY identifies no configuration either, so it resolves the
    /// same way: a `GET` of the subresource with an empty id is that subresource's listing.
    ///
    /// The address is read in the PATH-STYLE form every route of this service is bound in
    /// ([`Self::path_style_path`]), so the two address forms resolve alike, and an OBJECT
    /// path is left alone: these subresources are a bucket's.
    fn configuration_subresource_operation(&self, req: &RtRequest) -> Option<&dyn ErasedOperation> {
        let query = wire::request_query(req.uri());
        // An id the request states non-empty leaves the generated table's own lookup to
        // resolve the call, and the handler to judge the value.
        if query_value(query, CONFIGURATION_ID_PARAMETER).is_some_and(|id| !id.is_empty()) {
            return None;
        }
        let path = self.path_style_path(req);
        if first_path_segment(&path).is_none() || addresses_object(&path) {
            return None;
        }
        let operation = ID_ADDRESSED_CONFIGURATION_ROUTES
            .iter()
            .find_map(|(subresource, method, operation)| {
                (*method == req.method() && query_carries(query, subresource)).then_some(*operation)
            })?;
        // Served behind this service's FRONT DOOR where that operation is one of the door's
        // ([`front_door`]), exactly as a request the generated table resolves is: a call
        // resolved here is the same call, and the door is what words the refusal of the id
        // it did not state in this service's own envelope.
        self.door
            .get(operation)
            .or_else(|| self.entry.routing_table().get(operation))
    }

    /// Whether `req` addresses one MULTIPART UPLOAD and states no object KEY.
    ///
    /// Two things make it that request: the `uploadId` query parameter, which every operation
    /// of the multipart loop addresses its upload by and no bucket-level operation of this
    /// model binds at all ([`upload_without_a_key::UPLOAD_ID_PARAMETER`]), and an address
    /// naming a BUCKET rather than an object — read in the PATH-STYLE form every route of this
    /// service is bound in ([`Self::path_style_path`]), so the two address forms are judged
    /// alike. A request whose key states nothing addresses no object, and therefore no upload
    /// of one; see [`upload_without_a_key`] for the refusal and the route it stands in front
    /// of.
    ///
    /// Nothing is read out of the store here, so this costs one query-string scan for every
    /// request that carries no `uploadId`.
    fn addresses_an_upload_without_a_key(&self, req: &RtRequest) -> bool {
        if !query_carries(
            wire::request_query(req.uri()),
            upload_without_a_key::UPLOAD_ID_PARAMETER,
        ) {
            return false;
        }
        let path = self.path_style_path(req);
        first_path_segment(&path).is_some() && !addresses_object(&path)
    }

    /// How this service answers the AUTHENTICATION refusal of the request it is serving,
    /// `reported` carrying the verdict the emulator's authentication layer reached, or `None`
    /// for a refusal this service does not word — which keeps the framework's own.
    ///
    /// The framework's structural refusal says only that authentication refused the caller,
    /// so which refusal it is follows from what the REQUEST presented, which [`sigv4`] read
    /// once for this request and answers from, together with that verdict — the one bit the
    /// request itself cannot tell, since a key id that resolves to nothing and one whose
    /// signature does not verify present alike. Rendered through THIS service's own protocol,
    /// in the same channel every other refusal of this service goes out in, so the envelope
    /// a client parses — the bare `<Error>` root with its `<Code>`, `<Message>` and
    /// request-correlation elements, and the matching `x-amz-request-id` / `x-amz-id-2`
    /// headers — is the one it already reads; the one difference is the elements S3 carries
    /// INSIDE it for a signature mismatch, and the status it answers an unusable
    /// query string with.
    ///
    /// `None` also on the serializer failure fixed text cannot actually provoke, which
    /// leaves the framework's own refusal to answer rather than panicking in the request
    /// path.
    fn authentication_refusal_response(&self, reported: &str) -> Option<RtResponse> {
        let presented = sigv4::presented()?;
        let refusal = sigv4::refusal_for(&presented, reported, &|bucket| {
            self.anonymous_refusal_message(bucket)
        })?;
        self.protocol
            .serialize_error(
                &refusal,
                &sigv4::REFUSAL_SCHEMA,
                refusal.code,
                refusal.status,
            )
            .ok()
    }

    /// Whether the data `req` addresses is encrypted with AWS KMS: the object its address
    /// names is stored under one of the KMS algorithms, or the request itself asks for one.
    ///
    /// Read in the PATH-STYLE form every route of this service is bound in
    /// ([`Self::path_style_path`]), so the two address forms resolve the same object, and
    /// through the one reading of an addressed object this service has
    /// ([`wire::addressed_object`]) — the version the address names included, because one
    /// version of an object may be KMS-encrypted where another is not.
    ///
    /// Read-only: the guard is taken, the object's recorded encryption is read, and nothing
    /// is written. `false` for an address that names no object and for an object this store
    /// does not hold, which is a request this rule says nothing about.
    fn addresses_kms_encrypted_data(&self, req: &RtRequest) -> bool {
        // What the request itself asks to be stored under, which is the write half of the
        // same rule: the header `ServerSideEncryption` is bound from on every write
        // (`smithy_query(query="operation",operation="PutObject")`).
        let requested = req
            .headers()
            .get(crate::state::SERVER_SIDE_ENCRYPTION_HEADER)
            .is_some_and(|algorithm| {
                crate::state::KMS_SSE_ALGORITHMS.contains(&algorithm.trim())
            });
        if requested {
            return true;
        }
        let path = self.path_style_path(req);
        let Some(bucket) = first_path_segment(&path) else {
            return false;
        };
        let Some(addressed) = wire::addressed_object(&path, wire::request_query(req.uri())) else {
            return false;
        };
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return false;
        };
        let store = state.lock();
        store
            .bucket(bucket)
            .and_then(|held| {
                held.addressed_object(&addressed.key, addressed.version_id.as_deref())
            })
            .is_some_and(|object| object.encryption.uses_kms())
    }

    /// The sentence S3 refuses a request carrying NO credential with, for a request whose
    /// address resolves to `bucket` (`None` for one that addresses no bucket).
    ///
    /// The code is `AccessDenied` for every such refusal, so the sentence is the only thing
    /// telling a caller WHICH refusal it is — and which one that is turns on the bucket the
    /// request addresses, read from the store rather than from the request: a bucket that
    /// makes the REQUESTER pay cannot bill a caller that names no account, whatever it
    /// grants to everyone ([`crate::state::Bucket::requester_pays_anonymous_refusal`] holds
    /// that rule, the same one an operation's own authorization answers with), and anything
    /// else is the authorization refusal S3 answers a caller a bucket grants nothing to.
    ///
    /// Read-only: the guard is taken, the bucket's configuration is read, and nothing is
    /// written — including for a name the store holds no bucket for, which is the generic
    /// refusal because no bucket's configuration says otherwise.
    fn anonymous_refusal_message(&self, bucket: Option<&str>) -> &'static str {
        bucket
            .and_then(|name| {
                let state = crate::state::service_state(&*self.engine)?;
                let store = state.lock();
                store.bucket(name)?.requester_pays_anonymous_refusal()
            })
            .unwrap_or(crate::state::ACCESS_DENIED_MESSAGE)
    }

    /// The operation that answers `req` for the bucket NAME it addresses, when that name is
    /// one Amazon S3 can address no bucket by ([`names_a_bucket`]) — else `None`, which is
    /// every request that addresses a bucket by an addressable name and every request that
    /// addresses no bucket at all.
    ///
    /// Two requests keep the answer they would otherwise get. One whose address names no
    /// MODELLED operation of this service keeps the failure it earns — a routing error, or
    /// the answer one of the operations this service resolves itself gives it (the
    /// browser-form upload, [`post_object`], which judges the bucket it is POSTed to in that
    /// operation) — because a name refusal here would claim a route that is not there. And a
    /// `CreateBucket` judges the name itself: it is the call that MINTS one, against the
    /// narrower rules a bucket may be created under today (`crate::ops::create_bucket`), and
    /// its refusal names the rejected name the same way — so the two cannot disagree about a
    /// name, and the create's own rule is not weakened to the addressing one.
    ///
    /// And a VIRTUAL-HOSTED-STYLE request to a bucket this emulator HOLDS is judged by that
    /// bucket rather than by its key: the address is read in the PATH-STYLE form every route
    /// of this service is bound in ([`EmulatedService::path_style_path`]), which puts the
    /// host's bucket back in front of the key. A host-style request naming a bucket this
    /// emulator does NOT hold resolves no bucket out of its host at all ([`addressed_in_host`]
    /// answers only for one it holds), so the whole service — this seam and every route's own
    /// `{Bucket}` label alike — reads its first path segment as the bucket it addresses, and
    /// this refusal is about the same text that segment binds.
    ///
    /// See [`invalid_bucket_name`] for what the refusal is and why it is an OPERATION.
    fn refuses_the_bucket_name(&self, req: &RtRequest) -> Option<&dyn ErasedOperation> {
        use smithy_server_runtime::Operation;

        // The address in the PATH-STYLE form every route of this service is bound in, so a
        // virtual-hosted-style request to a bucket this emulator holds is judged by the
        // bucket its host named and not by the first segment of its key.
        let addressed = addressed_bucket_name(&self.path_style_path(req))?;
        if names_a_bucket(&addressed) {
            return None;
        }
        let operation = self.entry.protocol().routing_key(req).ok()?.to_string();
        if operation == crate::ops::create_bucket::CreateBucket::<::engine::InMemoryEngine>::NAME
            || self.entry.routing_table().get(&operation).is_none()
        {
            return None;
        }
        self.door
            .get(invalid_bucket_name::REFUSE_INVALID_BUCKET_NAME)
    }

    /// The refusal a request earns for naming an EXPECTED BUCKET OWNER that is not the owner
    /// of the bucket it addressed — else `None`, which is every request naming the owner,
    /// naming no owner at all, or addressing a bucket this emulator does not hold.
    ///
    /// The three questions, in the order they are asked: WHICH bucket the request addressed
    /// (read in the PATH-STYLE form every route of this service is bound in, so the two
    /// address forms are judged alike), whether the header names another account
    /// ([`expected_bucket_owner::names_a_foreign_owner`]), and whether this emulator HOLDS
    /// that bucket — a bucket there is none of has no owner, so such a request keeps the
    /// bucket-absent refusal the operation it addressed words.
    ///
    /// Two requests keep the answer they would otherwise get, for the reasons
    /// [`Self::refuses_the_bucket_name`] gives: one whose address names no MODELLED operation
    /// of this service, and a `CreateBucket`, which binds no expected-owner member at all.
    ///
    /// See [`expected_bucket_owner`] for what the refusal is, and why it stands in FRONT of
    /// the operation rather than inside it.
    fn refuses_the_expected_bucket_owner(&self, req: &RtRequest) -> Option<&dyn ErasedOperation> {
        use smithy_server_runtime::Operation;

        if !expected_bucket_owner::names_a_foreign_owner(req) {
            return None;
        }
        let addressed = addressed_bucket_name(&self.path_style_path(req))?;
        if !holds_addressed_bucket(&*self.engine, &addressed) {
            return None;
        }
        let operation = self.entry.protocol().routing_key(req).ok()?.to_string();
        if operation == crate::ops::create_bucket::CreateBucket::<::engine::InMemoryEngine>::NAME
            || self.entry.routing_table().get(&operation).is_none()
        {
            return None;
        }
        self.door
            .get(expected_bucket_owner::REFUSE_FOREIGN_BUCKET_OWNER)
    }

    /// `refused` rendered with the DETAIL members S3's document carries for it
    /// ([`refused_argument`]), in the same envelope as every other answer of this service and
    /// at the status S3 publishes for the chosen code ([`refusal_status`]) — the same reading
    /// [`EmulatedService::worded_refusal`] makes, so the two renderers cannot answer one code
    /// at two statuses.
    ///
    /// This is the one renderer a BOUNDARY refusal can carry members through: the wording
    /// seam ([`Service::override_refusal`]) chooses the code and the message and nothing
    /// else, so a document that also names the argument it rejected has to be written here.
    /// An implemented handler's own refusal carries the same members through the same
    /// serializer ([`crate::scaffolded::Scaffolded::naming`]).
    ///
    /// `None` on the serializer failure a fixed code, a fixed message and one named argument
    /// cannot actually provoke, which leaves the entry's renderer to answer rather than
    /// panicking in the request path.
    fn detailed_refusal(
        &self,
        refused: &Refused,
        detail: crate::scaffolded::ErrorDetail,
    ) -> Option<RtResponse> {
        let refusal = crate::scaffolded::UnmodeledWithDetail {
            message: refused.message.clone(),
            detail,
        };
        self.protocol
            .serialize_error(
                &refusal,
                &crate::scaffolded::UNMODELED_SCHEMA,
                &refused.code,
                refusal_status(&refused.code),
            )
            .ok()
    }

    /// `refused` rendered in the envelope every OTHER answer of this service carries: the
    /// bare `<Error>` root with its `<Code>`, `<Message>` and request-correlation elements,
    /// and the matching `x-amz-request-id` / `x-amz-id-2` headers — named by the pair of ids
    /// S3 mints ([`crate::state::request_ids`]) rather than by whatever a generic renderer
    /// generates.
    ///
    /// Reached for EVERY refusal of a value the model declares a rule for, on every
    /// operation of this service and not only the ones served behind the door: what the ids
    /// are is a property of an S3 response, not of one operation. The code and the message
    /// are the ones the wording seam already chose, and the STATUS is the one S3 publishes
    /// for that code ([`refusal_status`]): the 400 every protocol answers a value outside
    /// its declared rules with for every code [`s3_refusal`] and [`published_refusal`] can
    /// choose, and that code's own status for a wording that names another.
    ///
    /// `None` on the serializer failure a code and a sentence cannot actually provoke, which
    /// leaves the entry's renderer to answer rather than panicking in the request path.
    fn worded_refusal(&self, refused: &Refused) -> Option<RtResponse> {
        let refusal = crate::scaffolded::UnmodeledMessage {
            message: refused.message.clone(),
        };
        self.protocol
            .serialize_error(
                &refusal,
                &crate::scaffolded::UNMODELED_SCHEMA,
                &refused.code,
                refusal_status(&refused.code),
            )
            .ok()
    }
}

/// The HTTP status S3 renders the refusal code `code` with.
///
/// A status travels WITH a code in S3's error-responses list rather than with the layer that
/// raised the refusal, so the status of a worded refusal is read off its code here: a value
/// outside its declared rules is the 400 every protocol answers such a value with
/// ([`crate::state::INVALID_ARGUMENT_STATUS`]), which is what every code [`s3_refusal`] and
/// [`published_refusal`] choose carries, and a wording naming the code S3 answers a request
/// it could not carry out with carries that code's own 500
/// ([`crate::state::INTERNAL_ERROR_STATUS`], which
/// [`inventory_configuration_id_wording`] chooses).
fn refusal_status(code: &str) -> u16 {
    match code {
        crate::state::INTERNAL_ERROR_CODE => crate::state::INTERNAL_ERROR_STATUS,
        _ => crate::state::INVALID_ARGUMENT_STATUS,
    }
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

impl Service for EmulatedService<::engine::InMemoryEngine> {
    fn definition(&self) -> &dyn ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry, which
        // the implementation below delegates every one of them to, UNCHANGED. The one
        // exception is the renderer for an AUTHENTICATION refusal, which S3 answers with
        // its own status and its own elements; see this file's header and [`sigv4`]. Do
        // not edit the entry.
        self
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // How the body of this request was FRAMED, recorded before anything of this service
        // reads it: the `aws-chunked` transfer encoding is stripped from the request before
        // any operation is reached, and this is the one seam handed the request as it arrived
        // (see [`chunked_upload`]). Recorded for EVERY request this service is offered, so
        // the note can never be read as a previous request's.
        chunked_upload::remember(parts);
        // And the header values this request SENT that its routing copy cannot carry as text,
        // recorded at the same seam and for the same reason: a signature covers the bytes a
        // header carried, and a value outside UTF-8 is in no text copy of the request to
        // recompute one over (see [`sent_header_bytes`]).
        sent_header_bytes::remember(parts);
        // The WEBSITE ENDPOINT is this service's before anything about a credential is read:
        // such a request is addressed to a bucket's website host, to the Region's own website
        // endpoint (where the host IS the bucket's name), or to the website path this
        // emulator serves the same surface at on its own endpoint ([`website_endpoint`]),
        // which no other service of this emulator is reached under, and it is ANONYMOUS by
        // design — so no credential scope names a service for the router to resolve it by.
        if website_endpoint::addressed_website(parts, &|host| {
            website_endpoint::reaches_the_endpoint_in(&*self.engine, host)
        })
        .is_some()
        {
            return true;
        }
        // This service signs as `s3` — a signing name it SHARES with S3 Control, whose
        // own endpoint is `s3-control`. The router's routing key comes from the SigV4
        // credential scope first, so both services resolve to `s3`, and matching on the
        // signing name ALONE makes both claim every request — which the router answers
        // `500 AmbiguousService` for, to BOTH services' traffic.
        //
        // S3 cannot narrow itself by its own path space (every operation is bound under
        // the `{Bucket}` label, so its segment list is empty), so it claims every path
        // under the shared signing name EXCEPT the peer's own (see `PEER_PATH_SEGMENTS`)
        // and the PRESIGNED object addresses other data planes of this emulator publish,
        // which state this store's signing name because that is what such an address is
        // (see [`addresses_another_planes_presigned_object`]).
        //
        // It also claims the S3 EXPRESS signing name: the Zonal endpoint surface of this
        // same model — `CreateSession` and the object operations on a directory bucket —
        // is signed for `s3express` rather than for `s3`, and this is the service that
        // serves those operations. No other emulated service signs as `s3express`, so the
        // widened claim leaves exactly one claimant for such a request instead of none.
        let claimed = match smithy_server_runtime::resolve_route_key(parts) {
            Some(key)
                if key == self.entry.identity().signing_name() || key == S3_EXPRESS_SIGNING_NAME =>
            {
                !addresses_peer_path(parts, PEER_PATH_SEGMENTS)
                    && !addresses_another_planes_presigned_object(parts)
            }
            // A VIRTUAL-HOSTED-STYLE request that names no service in a credential: with no
            // `Authorization` header and no presigned credential scope, the only routable
            // signal left is the host — whose first label is the BUCKET, not a service, so
            // the resolved key is that bucket's name and no service would claim the request
            // at all. It is this service's when the labels in front of the endpoint address a
            // bucket this emulator holds ([`addressed_in_host`]); requiring the resolved key to
            // NAME that address ([`key_names_the_addressed_bucket`]) is what keeps a request
            // signed for another service (whose own key the credential named) out of this
            // branch.
            //
            // That reading alone cannot tell this service's address from ANOTHER service's
            // endpoint while a bucket is named after that service — `fsx.<region>` is the
            // FSx endpoint and also reads as the label of a bucket named `fsx` — so an RPC
            // call is excluded by what addresses it ([`names_an_rpc_operation`]): no
            // operation of this model is addressed by an RPC target, so such a request is
            // another service's however its host reads, and claiming it would leave two
            // claimants for every call of that service.
            Some(key) => {
                !names_an_rpc_operation(parts)
                    && request_host(parts)
                        .and_then(|host| {
                            addressed_in_host(host, parts.uri.path(), &|name| {
                                self.addresses_a_bucket(name)
                            })
                        })
                        .is_some_and(|bucket| key_names_the_addressed_bucket(&key, bucket))
            }
            // A request whose ONLY credential is a query-string one the framework's routing
            // key does not read: the legacy presigned form, whose three parameters
            // ([`carries_legacy_presigned_credential`]) are S3's own — "you can use query
            // parameters to … authenticate the request" (AWS General Reference,
            // *Authenticating requests: using query parameters*). It names no service in a
            // scope, so the framework resolves no routing key and no service would claim it;
            // where the credential travels is not part of addressing, so it is this
            // service's request and is claimed as one. Whether it then VERIFIES is the
            // framework's own judgement, exactly as for the SigV4 query form.
            //
            // An ANONYMOUS (unsigned) request names no service either: it carries no
            // credential scope and no `X-Amz-Target`, and the endpoint host a client of this
            // emulator addresses is a loopback name the framework reads no service label out
            // of — so no routing key is resolved and no service would claim it, leaving the
            // router to answer its "no such service" 404. S3 is nonetheless reached
            // anonymously by design ("if you grant READ access to the anonymous user, the
            // GetObject operation returns the object without using an authorization header",
            // `GetObject`'s own documentation), and such a request is this service's when its
            // ADDRESS is one only this API could have named AND the request is the anonymous
            // READ that reason covers — the path names a bucket ([`names_a_bucket`]) and a
            // SAFE method selects one of this model's non-administrative sub-resources
            // ([`unattributed_claim`], which also says why the shared reading of this rule
            // cannot serve a model whose every route is bound under `{Bucket}`, and what this
            // claim does and does not decide). Whether the named bucket EXISTS is no part of
            // it: "the specified bucket does not exist" is an ANSWER of this service —
            // `NoSuchBucket`, 404, in its own XML error document — and the router's
            // `UnknownService` is not.
            //
            // An address carrying no such selector is one no signal in the request tells from
            // another REST service's route — this model binds `/{Bucket}/{Key+}` with no
            // literal segment in front of it — so there the claim is still resolved against
            // the buckets this emulator HOLDS, the path-style half of the host-addressed rule
            // above. What the caller may then do is the operation's own authorization
            // question, which a refusal answers with S3's own code rather than with a routing
            // error.
            None => {
                carries_legacy_presigned_credential(&parts.uri)
                    || (!addresses_peer_path(parts, PEER_PATH_SEGMENTS)
                        && first_path_segment(parts.uri.path()).is_some_and(|segment| {
                            let bucket = sigv4::percent_decoded(segment);
                            names_a_bucket(&bucket)
                                && !addresses_this_emulators_own_namespace(&bucket)
                                && (self.addresses_a_bucket(&bucket)
                                    || unattributed_claim::selects_a_readable_subresource(
                                        parts.method.as_str(),
                                        parts.uri.query().unwrap_or_default(),
                                    ))
                        }))
            }
        };
        claimed
    }

    fn override_operation(
        &self,
        req: &RtRequest,
    ) -> Option<&dyn ErasedOperation> {
        // What this request presented to authentication, kept for the length of the
        // request so a refusal of it can be worded for the condition that refused it (see
        // [`sigv4`]). Recorded HERE because this is the seam the framework reaches with the
        // whole request — its body included, which is what the payload half of a canonical
        // request is built from — and it reaches it BEFORE it authenticates, for the one
        // service that claimed the request.
        //
        // The BUCKET the request addresses travels with it, resolved from the request's
        // PATH-STYLE address ([`Self::path_style_path`]) so a virtual-hosted-style request
        // names the same bucket a path-style one does: a refusal of an anonymous caller is
        // worded from that bucket's own configuration, and the seam that words it is handed
        // no request to read it from.
        sigv4::remember(req, first_path_segment(&self.path_style_path(req)));
        // And the `Referer` it states, read once here for the reason
        // [`crate::state::stated_referer`] gives: a bucket policy may be written over that
        // header — AWS's own guidance for a published site narrows its public read to the
        // requests stating one — and the decision that policy is taken by is reached deep
        // inside the store, which is handed no request to read it from.
        crate::state::stated_referer::remember(
            req.headers()
                .get(crate::state::stated_referer::REFERER_HEADER),
        );
        // And HOW it presented its credential, read once here for the same reason: a bucket
        // policy may restrict the authentication method a request used
        // ([`crate::state::request_auth_type`]), and the decision that policy is taken by is
        // reached from a store that never sees the request. A BROWSER FORM carries its
        // credential in the form rather than in the head of the request, which is what
        // [`Self::addresses_bucket_post`] tells from every other presentation.
        crate::state::request_auth_type::remember(crate::state::request_auth_type::of_request(
            req.headers().get(http::header::AUTHORIZATION.as_str()),
            wire::request_query(req.uri()),
            self.addresses_bucket_post(req),
        ));
        // And WHICH SURFACE it reached, read once here for the same reason: the framework
        // decides whether to authenticate this request before any handler runs, and the seam
        // that states how an operation is authenticated is handed no request to read it from.
        // A request presenting no credential is the ANONYMOUS principal — a caller Amazon S3
        // serves what a bucket grants to everyone, and refuses by that decision rather than by
        // the signature boundary — and a request on a bucket's website endpoint is on a surface
        // the model names no operation on at all. See [`unsigned_request`].
        unsigned_request::remember(match self.addressed_website(req) {
            Some(_) => unsigned_request::Admission::WebsiteEndpoint,
            None if unsigned_request::presents_no_credential(req) => {
                unsigned_request::Admission::Anonymous
            }
            // A credential the framework's own authenticator cannot read, whose signature this
            // service can itself recompute: such a request is this service's to authenticate,
            // so the framework is told no scheme signs the operation it addressed and the
            // signature is recomputed below. One whose secret this process does not hold is
            // NOT claimed here — it keeps the answer the boundary already gives it (see
            // [`legacy_query_credential`]).
            None if legacy_query_credential::authenticates(req) => {
                unsigned_request::Admission::OwnQueryCredential
            }
            None => unsigned_request::Admission::Credentialed,
        });
        // An ADDRESS whose relative segments climb above the root names no resource under
        // the root the request was sent to, so it is refused for the address with a bare 400
        // — before the surface it reached, the operation it names, the bucket it addresses or
        // the credential it presents is read, which is what a front door that never reaches
        // the API does. Read in the PATH-STYLE form every route of this service is bound in
        // ([`Self::path_style_path`]), so the two address forms are judged by the same depth.
        // See [`path_above_root`].
        if path_above_root::climbs_above_root(&self.path_style_path(req)) {
            if let Some(refusal) = self.door.get(path_above_root::REFUSE_PATH_ABOVE_ROOT) {
                // The refusal is this service's answer to the ADDRESS, so the framework must
                // not answer the request for its credential instead: the note that says so
                // is recorded for the operation that is reached, exactly as the refusal of a
                // query credential records it below.
                unsigned_request::remember(unsigned_request::Admission::RefusedByThisService);
                return Some(refusal);
            }
        }
        // The WEBSITE ENDPOINT answers the requests addressed to a bucket's website host and
        // the ones addressed to the website path this emulator serves the same surface at on
        // its own endpoint, and the model's routing table can name neither: the endpoint is
        // not the REST API, so the same method and path mean something else there (`GET /` is
        // the bucket's index
        // document, not a listing). Resolved FIRST, so nothing of the REST surface — the
        // bucket-name refusal, a session token, a subresource — is applied to a request that
        // never addressed it. See [`website_endpoint`].
        if self.addressed_website(req).is_some() {
            return self.door.get(website_endpoint::WEBSITE_ENDPOINT);
        }
        // A request in the SigV2 QUERY presentation may not reach data encrypted with AWS
        // KMS — the scheme AWS requires for it is SigV4 — so such a request is refused for
        // the SCHEME it is signed under, whichever operation its address names and before
        // anything about its signature is judged. See [`legacy_query_credential`] for the
        // rule and [`Self::addresses_kms_encrypted_data`] for what makes a request one.
        if legacy_query_credential::presents_a_query_credential(req)
            && self.addresses_kms_encrypted_data(req)
        {
            if let Some(refusal) = self
                .door
                .get(legacy_query_credential::REFUSE_SIGV2_FOR_KMS_ENCRYPTED_DATA)
            {
                unsigned_request::remember(unsigned_request::Admission::RefusedByThisService);
                return Some(refusal);
            }
        }
        // A request presenting its own QUERY CREDENTIAL is authenticated HERE, because no
        // authenticator registered with the framework can read that presentation: the
        // signature the URL carries is recomputed over the resource it addresses — the
        // PATH-STYLE address of it ([`Self::path_style_path`]), which is the resource such a
        // request signs in either address form — and a request whose window has passed, whose
        // key id this emulator holds no secret for, or whose signature does not verify is
        // refused for its credential, whichever operation its address names and before
        // anything about the resource is read. See [`legacy_query_credential`].
        if let Some(key) = legacy_query_credential::denial_key(
            req,
            &self.path_style_path(req),
            ::std::time::SystemTime::now(),
        ) {
            if let Some(refusal) = self.door.get(key) {
                return Some(refusal);
            }
        }
        // And what this service checks about a SigV4-SIGNED request beyond comparing its
        // signature: the `x-amz-` headers its signed-header list leaves uncovered, the digest
        // its payload declared, and the canonical form of a signed header's value. Each is a
        // statement about the SIGNATURE rather than about any resource, so it is answered
        // here — whichever operation the request addressed, and before anything is stored.
        // Only a request whose signature this service could RECOMPUTE is judged; everything
        // else keeps the answer the signature boundary gives it. See [`sigv4_verification`].
        match sigv4_verification::verdict(req, ::std::time::SystemTime::now()) {
            sigv4_verification::Verdict::Refused(key) => {
                if let Some(refusal) = self.door.get(key) {
                    // As for the query credential above: the refusal is this service's own,
                    // so the framework must not answer the request for the signature it
                    // reads differently.
                    unsigned_request::remember(unsigned_request::Admission::RefusedByThisService);
                    return Some(refusal);
                }
            }
            // The signature VERIFIES as SigV4 canonicalises this request, and the layer
            // underneath compares against values no canonicalisation was applied to — so
            // this service is the one that has authenticated the request, and says so.
            sigv4_verification::Verdict::VerifiedHere => {
                unsigned_request::remember(unsigned_request::Admission::VerifiedHeaderCredential);
            }
            sigv4_verification::Verdict::NotThisService => {}
        }
        // A write whose body arrived in the `aws-chunked` transfer encoding without saying how
        // long its payload is states the length of the object it carries nowhere, so it is
        // refused for the FRAMING, whichever operation its address names and before anything
        // is stored. See [`chunked_upload`].
        if chunked_upload::body_states_no_payload_length() {
            if let Some(refusal) = self
                .door
                .get(chunked_upload::REFUSE_UNFRAMED_CHUNKED_BODY)
            {
                return Some(refusal);
            }
        }
        // And a framed write whose TRAILING DATA is not what it declared is refused below, after
        // the CREDENTIAL the request presents.
        // A request whose CREDENTIAL the account will not accept — a long-term access key it
        // has deactivated, or a session of a role the account no longer holds — is refused for
        // the credential, whichever operation its address names and before any policy is
        // read: resolving the signing key is what stands in front of every authorization
        // decision. See [`withdrawn_credential`].
        if self.presents_a_withdrawn_credential(req) {
            return self.door.get(withdrawn_credential::REFUSE_WITHDRAWN_CREDENTIAL);
        }
        // And a framed write whose TRAILING DATA is not what it declared — a trailing header
        // other than the one `x-amz-trailer` named, or a trailing checksum that is not a
        // digest of the payload those chunks decoded to — is refused for that trailer,
        // whichever operation its address names and before anything is stored: the trailing
        // checksum is the only integrity signal a streamed upload carries, so a value that
        // does not describe the bytes cannot be stored as though it did. AFTER the credential
        // above, because in the signed streaming forms the trailing data is itself covered by
        // the chunk signature chain, so what a badly signed request is told is about its
        // credential. See [`chunked_upload`].
        if chunked_upload::trailer_refusal().is_some() {
            if let Some(refusal) = self.door.get(chunked_upload::REFUSE_MALFORMED_TRAILER) {
                return Some(refusal);
            }
        }
        // And the integrity value the request declared over its own PAYLOAD — an
        // `x-amz-checksum-*` digest or a `Content-MD5` that is not the digest of the body
        // received, or an algorithm named with no digest under it — is refused for that
        // value, before the operation it addressed runs and so before anything is deleted,
        // stored, restored or configured. AFTER the trailing data above, for the same reason
        // that one is judged after the credential: a value in the TRAILER of a signed
        // streaming body is covered by the chunk signature chain. See [`request_checksum`].
        if let Some(refusal) = self.refuses_the_request_checksum(req) {
            return Some(refusal);
        }
        // A request addressing a bucket by a name S3 can address no bucket by is refused for
        // the NAME, whichever operation its address names; see
        // [`Self::refuses_the_bucket_name`] and [`invalid_bucket_name`]. First, because a
        // name no bucket can be addressed by is refused for itself before anything about the
        // caller's session is asked.
        if let Some(refusal) = self.refuses_the_bucket_name(req) {
            return Some(refusal);
        }
        // A request whose QUERY names more than one sub-resource of the resource it addressed
        // asks for two resources at once and names no single operation, so it is refused for
        // those parameters rather than served as whichever of them the routing table matches
        // first. After the bucket NAME, which is part of the address too, and before anything
        // that reads the store: the conflict is a statement about the request alone. See
        // [`conflicting_subresources`].
        if conflicting_subresources::conflicting_subresources(wire::request_query(req.uri()))
            .is_some()
        {
            if let Some(refusal) = self
                .door
                .get(conflicting_subresources::REFUSE_CONFLICTING_SUBRESOURCES)
            {
                return Some(refusal);
            }
        }
        // And what the ONE sub-resource a request selects says about its own address: a METHOD
        // that sub-resource serves no operation on, and a `versionId` stated against one no
        // operation of this model addresses by a version. Both are statements about the request
        // alone, so they are answered before anything that reads the store — and before the
        // model's routing table, which would otherwise match such a request to whichever route
        // shares its method and bare path. After the conflict above, which is what leaves ONE
        // sub-resource to judge. See [`subresource_addressing`].
        //
        // A request that addresses a bucket whose NAME the published rules RESERVE to another
        // S3 resource kind selects a sub-resource of a bucket at an address that names no
        // bucket: an access point alias and the two other alias forms name that kind of
        // resource, and none of them carries a general purpose bucket's sub-resources, so no
        // method serves any operation on one there
        // ([`subresource_addressing::unserved_subresource_fault`], and
        // [`names_another_resource_kind`] carries which names those are). The address is read
        // in the PATH-STYLE form every route of this service is bound in
        // ([`Self::path_style_path`]), so a virtual-hosted-style request — whose bucket is the
        // first label of its host — addresses the same resource a path-style one does.
        let path_style = self.path_style_path(req);
        let addressed_subresource_fault = addressed_bucket_name(&path_style)
            .filter(|name| names_another_resource_kind(name))
            .and_then(|_| {
                subresource_addressing::unserved_subresource_fault(
                    req.method(),
                    wire::request_query(req.uri()),
                )
            });
        if subresource_addressing::addressing_fault(
            req.method(),
            wire::request_query(req.uri()),
        )
        .is_some()
            || addressed_subresource_fault.is_some()
        {
            if let Some(refusal) = self
                .door
                .get(subresource_addressing::REFUSE_SUBRESOURCE_ADDRESSING)
            {
                return Some(refusal);
            }
        }
        // Where a request was MADE, against where the bucket it addressed is served: a request
        // whose credential scope names another Region than the endpoint it reached is refused
        // for its authorization header, and one that reached an endpoint other than the
        // bucket's own is redirected to the Region the bucket is in — whichever operation its
        // address names and before any policy is read. After the bucket NAME, which is part of
        // the address, and before anything about the caller's session. See
        // [`credential_scope_region`] and [`bucket_region_redirect`].
        if let Some(refusal) = self.refuses_the_addressed_region(req) {
            unsigned_request::remember(unsigned_request::Admission::RefusedByThisService);
            return Some(refusal);
        }
        // A request naming an EXPECTED BUCKET OWNER that is no account id at all is refused
        // for that value, whichever operation its address names and before any owner is
        // compared; see [`expected_bucket_owner`]. After the bucket NAME, which is part of
        // the address, and before anything that reads the store: the parameter's FORM is a
        // statement about the request alone.
        if expected_bucket_owner::malformed_value(req).is_some() {
            if let Some(refusal) = self
                .door
                .get(expected_bucket_owner::REFUSE_EXPECTED_BUCKET_OWNER)
            {
                return Some(refusal);
            }
        }
        // A Zonal endpoint request carries the session it acts under in its
        // `x-amz-s3session-token` header, and may equally be signed with that session's own
        // key pair; a session "scoped to the bucket" authorizes nothing on another one — so a
        // session that does not cover the bucket this request addressed is refused here,
        // whichever operation it addressed. The framework has already verified the request's
        // SIGNATURE by the time it reaches this seam, so this refusal is only ever about the
        // session. See [`express_session`].
        if let Some(refusal) = self.refused_session_token(req) {
            return Some(refusal);
        }
        // A request addressing a DIRECTORY bucket and naming an operation that kind of bucket
        // does not serve is refused for the operation, before that operation runs: S3 Express
        // One Zone serves a narrower API, and a call it does not serve must not configure the
        // bucket. See [`directory_bucket`] for the catalog and
        // [`Self::refuses_the_addressed_operation`] for how the bucket and the operation are
        // resolved.
        if let Some(refusal) = self.refuses_the_addressed_operation(req) {
            return Some(refusal);
        }
        // A request naming an EXPECTED BUCKET OWNER that is an account OTHER than the owner of
        // the bucket it addressed is refused for that owner, whichever operation its address
        // names and BEFORE its own document is validated: the confused-deputy guard is a
        // statement about the request's head, so the body a deputy was tricked into sending is
        // never read and the subresource it addressed is left as it was. After the bucket's
        // EXISTENCE is settled ([`holds_addressed_bucket`]), because a bucket there is none of
        // has no owner to compare and the operation's own bucket-absent refusal answers such a
        // request. See [`expected_bucket_owner`].
        if let Some(refusal) = self.refuses_the_expected_bucket_owner(req) {
            return Some(refusal);
        }
        // A `?session` request against a bucket that HAS no session subresource — a general
        // purpose bucket — is the bucket's own listing and not `CreateSession`; see
        // [`LISTING_WITHOUT_SUBRESOURCE`]. Resolved before the model's routing table, which
        // matches the subresource whatever bucket it was addressed to, and from the request's
        // PATH-STYLE address so the two address forms resolve alike.
        if self.addresses_session_of_general_purpose_bucket(req) {
            // Served from this service's own table where that operation is one of its rows
            // ([`front_door`]), exactly as a request the generated table resolves is: a
            // listing resolved here is the same call, and the same management event.
            return self
                .door
                .get(LISTING_WITHOUT_SUBRESOURCE)
                .or_else(|| self.entry.routing_table().get(LISTING_WITHOUT_SUBRESOURCE));
        }
        // The listing of this account's DIRECTORY buckets, which shares its method and path
        // with the listing of its general purpose ones and is told from it by the endpoint
        // the request reached — see [`Self::addresses_directory_bucket_listing`]. Resolved
        // before the model's routing table, which cannot tell two routes apart on a
        // discriminator the request does not carry.
        if self.addresses_directory_bucket_listing(req) {
            // Served from this service's own table for the reason above.
            return self
                .door
                .get(LIST_DIRECTORY_BUCKETS)
                .or_else(|| self.entry.routing_table().get(LIST_DIRECTORY_BUCKETS));
        }
        // The BROWSER-FORM upload of an object, which the model's routing table cannot name
        // at all: no operation is bound at `POST /{Bucket}`, so the request resolved to
        // nothing and was answered as unwritten. See
        // [`Self::addresses_bucket_post`] for what makes a request that one, and
        // [`post_object`] for what serving it is — including the refusal of a payload that is
        // not a form submission, which this endpoint serves nothing else of.
        if self.addresses_bucket_post(req) {
            return self.door.get(post_object::POST_OBJECT);
        }
        // The SELECT data plane, which the model's routing table cannot name either: no entry
        // claims `?select`, so the request resolved to nothing and was answered as unwritten.
        // What this service answers it with is decided from the store and from the calling
        // principal ([`select_object_content`]), which is why it is an operation. Resolved from
        // the request's PATH-STYLE address ([`Self::path_style_path`]), so a
        // virtual-hosted-style Select request — the form every SDK sends for an endpoint
        // addressed by bucket name — resolves the same as a path-style one.
        if addresses_s3_select(&self.path_style_path(req), wire::request_query(req.uri())) {
            return self.door.get(select_object_content::SELECT_OBJECT_CONTENT);
        }
        // A write or a delete addressing an ID-ADDRESSED bucket configuration subresource
        // that states no `id` is that subresource's call with an id missing, never the
        // bucket-level `CreateBucket` or `DeleteBucket` bound to the same method and the bare
        // path; see [`Self::configuration_subresource_operation`]. Resolved before the
        // model's routing table, which drops the subresource route for the required binding
        // the request does not carry.
        if let Some(operation) = self.configuration_subresource_operation(req) {
            return Some(operation);
        }
        // A call on one MULTIPART UPLOAD — a request carrying the `uploadId` every operation
        // of that loop addresses its upload by — that states no object KEY addresses no
        // object, and so no upload of one: it is refused for the key, never served as the
        // bucket-level operation bound to the same method and the bare path (a `DELETE`
        // there is `DeleteBucket`). See [`upload_without_a_key`], and
        // [`Self::addresses_an_upload_without_a_key`] for what makes a request that one.
        if self.addresses_an_upload_without_a_key(req) {
            if let Some(refusal) = self
                .door
                .get(upload_without_a_key::REFUSE_UPLOAD_WITHOUT_A_KEY)
            {
                return Some(refusal);
            }
        }
        // A read of an object's ATTRIBUTES that states no `x-amz-object-attributes` is that
        // read with the header missing, never the `GetObject` bound to the same method and
        // path with no subresource; see [`Self::object_attributes_without_the_header`].
        // Resolved before the model's routing table, which drops the subresource route for
        // the required binding the request does not carry.
        if let Some(operation) = self.object_attributes_without_the_header(req) {
            return Some(operation);
        }
        // An object key made only of path SEPARATORS addresses an object of that name, and a
        // route lookup that matches the greedy key label by segments finds nothing to bind it
        // to — so such a request would resolve to the bucket-level operation bound to the same
        // method and the bare path. It is resolved here instead, from the address whose
        // separators are escaped into the last segment, which is the same address the matched
        // operation binds its key from (`wire::UnwrappedXmlRestXml::deserialize_input`). Read
        // in the PATH-STYLE form every route of this service is bound in, so the two address
        // forms resolve alike. See [`addresses_separator_only_key`].
        if addresses_separator_only_key(&self.path_style_path(req)) {
            if let Some(rewritten) = wire::key_trailing_slashes_escaped(&self.path_style_path(req))
                .and_then(|escaped| with_request_path(req, &escaped))
            {
                return self
                    .front_door_operation(&rewritten)
                    .or_else(|| self.modelled_operation(&rewritten));
            }
        }
        // A VIRTUAL-HOSTED-STYLE request names its bucket in the host, so its path is the
        // key alone — `GET /key-name` — which the model's routing table cannot name: every
        // route of this service begins with the `{Bucket}` label, so the key would be read
        // as the bucket and a read of an object would resolve as a read of a BUCKET that
        // does not exist. The route is resolved from the PATH-STYLE address of the same
        // object instead ([`path_with_bucket`]), through the same routing table and the same
        // protocol the model-derived lookup uses; the matched operation then binds its
        // `{Bucket}` label from that same normalized path (see
        // [`wire::UnwrappedXmlRestXml::deserialize_input`]).
        //
        // For a PATH-STYLE request the generated routing table resolves it exactly as
        // before, except for the one operation served behind the front door below.
        let Some(bucket) = self.host_addressed_bucket(req, wire::request_path(req.uri())) else {
            return self
                .front_door_operation(req)
                .or_else(|| self.modelled_operation(req));
        };
        let rewritten = match with_path_style_address(req, &bucket) {
            Some(rewritten) => rewritten,
            // An address this service cannot put back in path-style form resolves the way a
            // path-style request does, rather than resolving nothing: every request this seam
            // is asked about ends in an operation of this service.
            None => {
                return self
                    .front_door_operation(req)
                    .or_else(|| self.modelled_operation(req))
            }
        };
        // The ENTRY's protocol, which is the one carrying this service's model-derived
        // routes (this file's own `self.protocol` serializes and deserializes; it was built
        // with no route table, because routing is the entry's job).
        self.front_door_operation(&rewritten)
            .or_else(|| self.modelled_operation(&rewritten))
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, a value outside a declared bound, or a caller
        // authentication refused) to let this service word it. S3's refusals carry
        // S3's own error codes, never the framework's generic
        // `ValidationException`: see [`s3_refusal`] for the rule — a value refused
        // inside the request's XML document is `MalformedXML`, one refused in a
        // header, a query parameter or a URI label is `InvalidArgument`. The FIRST
        // violation is what the answer names, the way the protocol's own envelope
        // reports one code.
        match refusal {
            Refusal::Invalid(violations) => violations.first().map(s3_refusal),
            // An AUTHENTICATION refusal is worded in
            // [`Self::authentication_refusal_response`] instead, which this seam cannot
            // reach: S3's answer to one differs from the framework's rendering in its
            // STATUS and in the ELEMENTS it carries, and neither travels on a [`Refused`].
            // Declining here leaves the framework's own code and message for the renderer
            // to fall back on, which is what a refusal this service does not word keeps.
            _ => None,
        }
    }

    fn override_routing_error(&self, req: &RtRequest) -> Option<RtResponse> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it.
        //
        // The CORS PREFLIGHT is one such request, and is this service's to answer: no
        // operation of this model is bound to `OPTIONS`, and what S3 answers one is read off
        // the addressed bucket's own cors configuration rather than from any routing table
        // (see [`cors_preflight`]). It is answered HERE rather than as an operation because a
        // preflight is the one request of this service a browser cannot sign — it carries no
        // credential at all — and this seam is reached before anything about a caller is
        // asked. The address is read in the PATH-STYLE form every route of this service is
        // bound in ([`Self::path_style_path`]), so a virtual-hosted-style preflight is
        // answered from the same bucket's configuration a path-style one is.
        if let Some(answer) = cors_preflight::answer(
            &*self.engine,
            &self.protocol,
            req,
            &self.path_style_path(req),
        ) {
            return Some(answer);
        }
        // Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501), which is what every one of them
        // keeps: an operation that really is merely unwritten answers the 501 that counts it
        // as such.
        //
        // The requests this service serves that no routing-table entry claims — the
        // browser-form upload, the website endpoint and the SELECT data plane — are resolved
        // to operations of their own at [`Self::override_operation`] and never reach here;
        // each needs the store and the calling principal to be answered, which only an
        // operation is given (see [`select_object_content`] for the one this seam used to
        // word).
        None
    }

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // The model's own restXml protocol in every respect but one: an operation the
        // model marks `aws.customizations#s3UnwrappedXmlOutput` answers the document AWS
        // sends for it, its single output member promoted to the response root, which the
        // framework's generic envelope cannot express. See [`wire`].
        Some(&self.protocol)
    }

    fn override_framework_error(
        &self,
        error: &ProtocolError,
    ) -> Option<RtResponse> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}

/// The model-derived half of this service, DELEGATED to the generated entry — every datum
/// baked at codegen is read off it, so nothing here can drift from the model — with the one
/// renderer this service owns.
///
/// `refusal_response` is that renderer, and it is the reason this file implements the trait
/// at all rather than handing the entry back bare: it is the only place an AUTHENTICATION
/// refusal's STATUS and ELEMENTS can be chosen, and S3 chooses both (see the file header and
/// [`sigv4`]). Everything else is the entry's.
impl ErasedServiceDefinition for EmulatedService<::engine::InMemoryEngine> {
    fn identity(&self) -> &ServiceIdentity {
        self.entry.identity()
    }

    fn protocol(&self) -> &dyn ServerHttpProtocol {
        self.entry.protocol()
    }

    /// The table the framework resolves the request's modelled operation out of, which is what
    /// it reads that operation's AUTH SCHEMES from — the one model-derived datum whose answer
    /// depends on the SURFACE the request reached, which the generated entry cannot know.
    ///
    /// Three answers, one per surface ([`unsigned_request::Admission`], recorded for every
    /// request by this service's routing seam before the framework authenticates it):
    ///
    /// * a request presenting a CREDENTIAL the framework's own authenticator reads gets the
    ///   generated table, unchanged: it is the caller that credential names, and the operation
    ///   the model's routing key names states the schemes its signature is verified under;
    /// * a request presenting NONE gets this service's own door table, where the operations
    ///   that judge the ANONYMOUS principal themselves are served behind
    ///   [`unsigned_request::ServedUnsigned`] — so those state no scheme and are admitted to be
    ///   authorized by the bucket's own ACL, policy and Block Public Access settings, while
    ///   every other operation still states the model's SigV4 and the unsigned caller is still
    ///   refused before any handler runs;
    /// * a request presenting its own QUERY CREDENTIAL, which that authenticator cannot read,
    ///   gets the EMPTY table: what states how such a request is authenticated is the
    ///   operation this service's routing seam resolved for it, which is either the refusal of
    ///   that credential ([`legacy_query_credential`]) or the operation it addressed behind the
    ///   wrapper that admits the caller whose signature this service recomputed itself;
    /// * a request on the WEBSITE ENDPOINT gets the EMPTY table, because the model declares no
    ///   operation on that surface at all: the same method and path mean something else there,
    ///   so the endpoint's own operation is what states how the request is authenticated
    ///   (nobody — a website endpoint reads no credential);
    /// * a request whose SIGNATURE this service verified or refused ITSELF gets the EMPTY
    ///   table for the same reason the query-credential one does: what states how it is
    ///   authenticated is the operation this service's routing seam resolved for it — the
    ///   refusal it earned ([`sigv4_verification`], [`path_above_root`]) or the operation it
    ///   addressed behind the wrapper that admits the caller whose signature this service
    ///   recomputed.
    ///
    /// The framework's own fallback LOOKUP through this table is never reached: every request
    /// this service serves is resolved by [`Service::override_operation`], which ends in the
    /// generated table itself ([`EmulatedService::modelled_operation`]).
    fn routing_table(&self) -> &OperationRoutingTable {
        match unsigned_request::admission() {
            unsigned_request::Admission::Credentialed => self.entry.routing_table(),
            unsigned_request::Admission::Anonymous => &self.door,
            unsigned_request::Admission::OwnQueryCredential
            | unsigned_request::Admission::VerifiedHeaderCredential
            | unsigned_request::Admission::RefusedByThisService
            | unsigned_request::Admission::WebsiteEndpoint => &self.unmodelled_surface,
        }
    }

    fn routing_error_response(&self, req: &RtRequest) -> RtResponse {
        // Named as this service's own answer, like every other one it sends: the entry's
        // renderer knows nothing of the `Server` S3 states on every REST answer
        // ([`server_header`]).
        server_header::naming_amazon_s3(self.entry.routing_error_response(req))
    }

    fn framework_error_response(&self, error: ProtocolError, req: &RtRequest) -> RtResponse {
        server_header::naming_amazon_s3(self.entry.framework_error_response(error, req))
    }

    fn refusal_response(
        &self,
        error: ProtocolError,
        chosen: Option<Refused>,
        req: &RtRequest,
    ) -> RtResponse {
        // The ONE refusal the framework renders through here is the authentication one: a
        // caller it refused before any handler ran, which this service words itself.
        // Anything else — and an authentication refusal this service declines to word — falls
        // through to the ENTRY's renderer, `chosen` included, so a wording chosen through
        // `override_refusal` is never dropped on the way past.
        if let ProtocolError::Unauthenticated { code, .. } = &error {
            if let Some(response) = self.authentication_refusal_response(code) {
                return response;
            }
        }
        // A refusal of a REQUIRED field whose value the boundary could not bind reaches this
        // renderer as a member that is MISSING — the codec's own report of a field it was
        // handed nothing usable for — so the pair S3's document names that field by is built
        // from the text the request stated it with: a query parameter the boundary WITHHELD
        // from the codec ([`withheld_parameter_argument`]), or the attributes header whose
        // elements named no field at all ([`attributes_header_argument`]). The wording stays
        // exactly the one `override_refusal` already chose for it. Every other missing member
        // keeps the entry's rendering of the code and message alone.
        if let ProtocolError::Serde(::aws_smithy_schema::serde::SerdeError::MissingMember {
            member_name,
        }) = &error
        {
            if let Some(refused) = &chosen {
                if let Some(detail) = withheld_parameter_argument(member_name)
                    .or_else(|| attributes_header_argument(member_name))
                {
                    if let Some(response) = self.detailed_refusal(refused, detail) {
                        return response;
                    }
                }
            }
        }
        // A refusal a FRONT DOOR worded ([`front_door`]) reaches this renderer with the
        // violations it found, which is what lets the document also carry the members S3
        // names the refused argument by ([`refused_argument`]); everything else keeps the
        // entry's rendering of the code and message alone.
        if let ProtocolError::Invalid(violations) = &error {
            // A listing whose PAGE BOUND states no count at all is refused for the page bound,
            // before whatever the boundary found wrong with another parameter of the same
            // request ([`unreadable_page_bound_refusal`] carries that order): the bound was
            // withheld from the codec, so this is the only layer that can still speak for it
            // when another value of the same listing is refused here.
            if let Some((refused, detail)) = unreadable_page_bound_refusal() {
                if let Some(response) = self.detailed_refusal(&refused, detail) {
                    return response;
                }
            }
            // The wording this service chose for the refusal, derived ONCE: both renderers
            // below carry the same code and message, and only the document's members differ.
            // A wording that came with the refusal is what it carries — including one that
            // names no violation at all, which is how a refusal made before any member was
            // built travels (`readable_document`) — and a refusal that came with none is
            // worded from the first violation it did find.
            let refused = match (&chosen, violations.first()) {
                (Some(chosen), _) => Some(chosen.clone()),
                (None, Some(violation)) => Some(s3_refusal(violation)),
                (None, None) => None,
            };
            if let Some(refused) = refused {
                if let Some(detail) = violations.first().and_then(refused_argument) {
                    if let Some(response) = self.detailed_refusal(&refused, detail) {
                        return response;
                    }
                }
                // Every other refusal of a value the model declares a rule for is rendered
                // through THIS service's own error channel too, for the one thing the
                // entry's renderer cannot name: the pair of request-correlation ids an S3
                // response carries. The entry's renderer mints ids of its own shape, where
                // every other answer of this service — a served response and a handler's
                // refusal alike — is named by S3's ([`crate::state::request_ids`]), and
                // the SHAPE is what a client, a log correlator or a support request reads.
                // The status is the one S3 publishes for the chosen code
                // (see [`EmulatedService::worded_refusal`]).
                if let Some(response) = self.worded_refusal(&refused) {
                    return response;
                }
            }
        }
        server_header::naming_amazon_s3(self.entry.refusal_response(error, chosen, req))
    }

    fn wire_protocol(&self, req: &RtRequest) -> smithy_server_runtime::WireProtocol<'_> {
        // This is the FIRST thing the framework asks this service about a request it is about
        // to serve, so it is where the request-scoped notes of the dispatch to come are put
        // back to what they say about no request: the surface a request is admitted on
        // ([`unsigned_request::forget`]) demands the model's own schemes until this service's
        // routing seam records otherwise, so a dispatch that never reaches that seam — or one
        // that unwound before it did — can never be authenticated on a note another request
        // left behind.
        unsigned_request::forget();
        // The TRAILER the body of this request arrived with, read once here for the reason
        // [`chunked_upload`] gives: the framework decides the protocol before it strips the
        // `aws-chunked` framing off the body, so this is the one seam this service is handed
        // the request with its body AS IT ARRIVED, and the trailing headers exist nowhere
        // after it. Recorded as a request-scoped note the routing seam reads
        // ([`EmulatedService::override_operation`]); what it decides is nothing about the
        // protocol, which is the entry's own answer below.
        chunked_upload::remember_framed_body(req);
        self.entry.wire_protocol(req)
    }
}
