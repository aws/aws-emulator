// SPDX-License-Identifier: CC0-1.0

//! How this service's `restXml` responses serialize an UNWRAPPED output document.
//!
//! One S3 operation answers a document with no envelope at all: `GetBucketLocation`
//! sends `<LocationConstraint>us-west-2</LocationConstraint>` as the whole body, the
//! single output member promoted to the response root. The model says so twice — the
//! output shape carries `@xmlName("LocationConstraint")` and the operation carries
//! `aws.customizations#s3UnwrappedXmlOutput`
//! (`smithy_query(query="operation",operation="GetBucketLocation",
//! model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`
//! reports `s3UnwrappedXmlOutput: true`) — and every SDK reads the Region off that
//! root's own text: botocore's `parse_get_bucket_location` takes `root.text` and reports
//! `None` for anything nested.
//!
//! The framework's generic restXml serializer opens the output shape's element and then
//! writes each member inside it, which for this one operation produces the member nested
//! under an identically-named root — a document whose root carries no text, so the Region
//! is lost. [`UnwrappedXmlRestXml`] is the protocol `service.rs` hands the dispatch
//! sequence through `Service::override_protocol`: every operation but the unwrapped ones
//! is the framework's own restXml protocol, delegated to unchanged, and an operation named
//! by [`UNWRAPPED_XML_OUTPUT_OPERATIONS`] has its single member written AS the root.
//!
//! This is the one place that rule lives, so no handler and no shape declaration mentions
//! the envelope at all.
//!
//! ## `@xmlAttribute`: a member that is an ATTRIBUTE, not an element
//!
//! The same protocol carries the second thing the framework's generic XML codec cannot
//! express. An ACL grantee's `Type` is an XML ATTRIBUTE of its own element:
//! `smithy_query(query="shape",shape="Grantee")` reports
//! `Type: {xmlName: "xsi:type", xmlAttribute: true, required: true}`, and the `xsi` prefix
//! stands for the namespace `Grant$Grantee` declares
//! (`smithy_query(query="shape",shape="Grant")` reports
//! `xmlNamespace {uri: "http://www.w3.org/2001/XMLSchema-instance", prefix: "xsi"}`), so
//! every S3 client sends and reads
//! `<Grantee xmlns:xsi="…" xsi:type="Group"><URI>…</URI></Grantee>`.
//!
//! The framework's codec reads a structure's members from its CHILD ELEMENTS and writes
//! them the same way, with no notion of an attribute, so unaided it refuses every real
//! `AccessControlPolicy` for the missing required member and answers an `<xsi:type>`
//! element whose prefix nothing declares — a document a namespace-aware SDK parser cannot
//! read at all. [`XML_ATTRIBUTE_MEMBERS`] is the one place that mapping lives:
//! [`attributes_as_elements`] normalizes an incoming attribute into the element the codec
//! binds, and [`elements_as_attributes`] puts the outgoing element back where the API
//! publishes it. Both are applied ONLY to a document that carries one, so every other
//! request and response goes through the framework's own path untouched.
//!
//! A `Grantee` is not the ACL's alone: `LoggingEnabled$TargetGrants` reaches one too
//! (`smithy_query(query="shape",shape="TargetGrant")`), so both normalizations are keyed on
//! the DOCUMENT — a request whose body is an XML document, a response whose body spells the
//! attribute — and not on which operation is being served. (The one normalization that IS
//! keyed on an operation's payload member is the website document below, which exists
//! BECAUSE one operation owns that document's refusals.)
//!
//! ## `@xmlName` on a UNION member: an element the codec does not match
//!
//! The same protocol carries one more thing the framework's generic XML codec cannot
//! express. A union's set member is read from the child element whose local name is the
//! member's own SMITHY name, so a union member carrying an `@xmlName` arrives under a name
//! that matches nothing and the union deserializes as "no member set" — a request every S3
//! client sends correctly, refused for a member it did set.
//! `UpdateObjectEncryption`'s payload is the one such document in this service:
//! `smithy_query(query="shape",shape="ObjectEncryption")` reports its single member
//! `SSEKMS` with `xmlName: "SSE-KMS"`. [`XML_NAMED_UNION_MEMBERS`] is the one place that
//! mapping lives, and [`published_names_as_members`] normalizes an incoming document onto
//! the member name the codec binds. Nothing is normalized on the way OUT: no operation in
//! this service answers a union.
//!
//! ## A document the OPERATION, not the boundary, refuses
//! One normalization IS keyed on the operation, and on purpose. S3 publishes a refusal of
//! its own for several members of a `WebsiteConfiguration` — one that names the member in
//! `<ArgumentName>` and echoes what it held in `<ArgumentValue>` — and two of those members
//! carry a MODELLED constraint as well (`ErrorDocument$Key`'s minimum length and
//! `Protocol`'s value set), so the request boundary would refuse them before
//! `PutBucketWebsite` ran, in a [`smithy_server_runtime::Refused`] that carries a code and a
//! sentence and has no room for either element. The same goes for a document the published
//! schema rejects: the codec reads an element it does not know by IGNORING it, so what
//! reaches a handler no longer says whether the caller spelled one.
//!
//! So a website document `crate::state::website_document_rejection` reports a rejection for
//! is withheld from the codec in full — the codec is handed
//! [`EMPTY_WEBSITE_CONFIGURATION`], a container with no member in it — and that operation
//! answers the refusal from the bytes the request carried, which [`request_document`] keeps
//! verbatim. It is keyed on the payload MEMBER ([`carries_website_document`]) rather than on
//! anything the document spells, and it changes what the codec reads only for a
//! configuration that is refused, so no accepted request is affected by it.
//!
//! The NOTIFICATION document is withheld the same way and for the same reason
//! (`crate::state::notification_document_rejection`): the two values Amazon S3 judges in it
//! itself — an `Events` entry and a key-name filter rule's `Name` — are refused as the
//! ARGUMENT they are, in a document that names the field and echoes the value, which only the
//! operation's envelope can carry. And a rule name spelled in another CASE is folded onto the
//! published spelling ([`filter_rule_names_folded`]) rather than withheld, because S3 accepts
//! it: it is the spelling a reader of a stored configuration gets back.
//!
//! So is the BLOCK PUBLIC ACCESS document
//! (`crate::state::public_access_block_document_is_malformed`), whose every member is optional:
//! a document that misspells, misnests or invents an element would otherwise be served as the
//! weaker posture the codec salvaged from it, so `PutPublicAccessBlock` is handed
//! [`EMPTY_PUBLIC_ACCESS_BLOCK_CONFIGURATION`] and answers S3's own code for a document that
//! does not validate.
//!
//! ## The TEXT of an element: what the codec trims, and what a boolean may be spelled
//!
//! Two more things the codec reads differently from the schema S3 publishes, both about an
//! element's TEXT rather than about a member the protocol cannot express.
//!
//! A request document is validated against that schema, where a boolean element is an
//! `xsd:boolean`, whose lexical space is `true`, `false`, `1` and `0` (W3C XML Schema Part 2,
//! §3.2.2) — the codec reads the two words only, so a document spelling one the numeric way is
//! refused where the published schema admits it. [`XML_BOOLEAN_DOCUMENT_ELEMENTS`] is the
//! catalog of the elements a request document binds a boolean from and
//! [`document_booleans_folded`] re-spells those two values onto the words; text in neither
//! spelling is left exactly as it arrived, for the codec to refuse.
//!
//! A boolean element whose published rule is that ADDING it with the value `true` turns a
//! SWITCH on is not refused for such text, because it states nothing beyond whether that switch
//! is on ([`XML_MODE_SWITCH_DOCUMENT_ELEMENTS`]): text stating no `true` — which is read in any
//! case, the spelling the published documentation of such a member uses — leaves it off, the
//! reading the element's own absence has, and [`mode_switch_booleans_folded`] re-spells it onto
//! the word that says so.
//!
//! And the codec reads every element's text TRIMMED, which is right for a value whose own
//! lexical space ignores surrounding whitespace and wrong for one the caller CHOSE: an object
//! key may be composed of whitespace (`DeleteObjects` names such a key in its own
//! documentation) or begin with it, and trimming makes the first the empty string its modelled
//! minimum length then refuses and the second another key altogether.
//! [`XML_OBJECT_KEY_DOCUMENT_ELEMENTS`] is the catalog of the elements a request document
//! carries a key in and [`verbatim_text_folded`] re-spells the whitespace at either end as the
//! character references that state it, which the codec then decodes back to the same text.
//!
//! Both catalogs are DERIVED from the model — the first from the members whose target is a
//! boolean shape, the second from those targeting `ObjectKey` — and
//! `tests/all/zzz_batch_probe.rs` re-derives each so a model update cannot leave one behind.
//! Neither reaches the framework's own codec, which is vendored and read-only here: what they
//! change is the document THIS service hands it.
//!
//! ## A MODE header, whose value S3 reads case-insensitively
//!
//! The last thing this protocol normalizes is in a HEADER rather than in a document. S3 reads
//! the value of `x-amz-checksum-mode` as the NAME OF A MODE, not as a case-sensitive
//! identifier: the AWS CLI's own `s3 cp` download path sends it lowercase and AWS serves the
//! read, while the member's target enum lists the one value `ENABLED`, so matching the value
//! verbatim refuses `InvalidArgument` for a request every such client sends.
//! [`MODE_HEADER_VALUES`] is the one place that rule lives, and [`mode_headers_folded`] folds
//! an incoming value onto the model's spelling — only its CASE, so a mode the model does not
//! list is still refused, and only for an operation whose own input binds that header.
//!
//! ## An ACKNOWLEDGEMENT header, whose value refuses nothing
//!
//! One header of this API states no instruction at all: `x-amz-request-payer` "confirms that
//! the requester knows that they will be charged for the request", and "bucket owners need
//! not specify this parameter in their requests" (`RequestPayer`). It selects no behaviour,
//! so no value of it can name one S3 cannot carry out — and S3 serves the call whatever the
//! header says, where matching its value against the member's one-value enum refuses the
//! whole request `InvalidArgument` for a misspelling, which on a cleanup call such as
//! `AbortMultipartUpload` leaves the upload and its parts behind.
//! [`ACKNOWLEDGEMENT_HEADERS`] is the one place that rule lives: a value outside the member's
//! own value set is WITHHELD from the codec, which leaves the member unset — the reading the
//! header's absence has, and the one an acknowledgement that selects nothing deserves.
//!
//! ## An output that binds NOTHING to the body: a response with no document
//!
//! The framework's generic serializer always opens the output shape's element, so an
//! operation whose every output member is bound to a response HEADER still answers an empty
//! envelope — `<PutObjectOutput></PutObjectOutput>` for a write whose whole result is its
//! `ETag` and `x-amz-version-id`. S3 sends no body there at all, and a client that reads the
//! response DOCUMENT for the write's result finds a document carrying none of it.
//! [`without_unbound_body`] is the one place that rule lives, keyed on the output SCHEMA so
//! every such operation answers the same way; an output with a payload member or a member
//! written into the envelope keeps the document that IS its response. A response that sends
//! no document describes none either: the `content-type` the serializer derived for the
//! envelope goes with the envelope, leaving the header to an output that BINDS one — except on
//! the one request that answers no body and still describes one, a `HEAD`, whose headers are
//! the headers a `GET` of the same target would have carried.
//!
//! ## A BODY that is not XML: the media type it is described by
//!
//! One response of this service carries a document in another language. `GetBucketPolicy`'s
//! payload is "the bucket policy as a JSON document" (`GetBucketPolicyOutput$Policy`), and a
//! payload targeting a plain string gets Smithy's default `text/plain`, so a client or a
//! proxy that dispatches on `content-type` will not parse the body it was handed.
//! [`JSON_PAYLOAD_OUTPUT_OPERATIONS`] is the one place that fact lives, and
//! [`with_json_payload_content_type`] is what applies it; nothing about the body changes.
//!
//! ## A HEADER the API reports and the model declares no member for
//!
//! The last thing this module carries is a response header an output shape has nowhere to
//! put. S3 reports the object version every object sub-resource call acted on in
//! `x-amz-version-id`, and this model binds a member for it on the three tagging operations
//! alone — the ACL and Object Lock sub-resources model only `RequestCharged`, so their
//! generated output shapes cannot carry the version. [`ActedOnVersion`] is the one place
//! that binding lives: it wraps a modelled output, writes it unchanged, and reports the
//! version beside it through [`ACTED_ON_VERSION_ID_MEMBER`].
//!
//! ## An INSTANT, at the resolution S3 reports one
//!
//! Every instant S3 writes into a document is in one fixed-width form —
//! `2026-11-02T10:44:23.000Z`, whole seconds and a three-digit fraction — whichever
//! operation reports it, because the instants it records have one-second resolution. The
//! framework's serializer renders a timestamp at whatever resolution the value carries and
//! drops trailing zeros from its fraction, so an instant taken from the clock goes out in a
//! width no S3 response has. [`with_second_resolution_timestamps`] is the one place that
//! rule lives, scoped to the elements the model reports a timestamp in
//! ([`DOCUMENT_TIMESTAMP_ELEMENTS`]).
//!
//! ## A BUCKET NAME S3 holds no bucket under
//!
//! The one refusal this protocol makes that is not about a document: a request addressing a
//! bucket whose name is outside the published naming rules names no bucket in any account,
//! and S3 refuses it for the name rather than reporting the bucket as absent. Every
//! operation bound under the `{Bucket}` label is refused the same way, so the rule lives
//! here, at the point every such request passes through — see
//! [`UnwrappedXmlRestXml::invalid_bucket_name_violation`].
//!
//! ## Where the walk itself lives
//!
//! The rules above are stated here; the `ServerProtocol` walk that APPLIES them — routing, the
//! request read and the answer written — is [`protocol`], a module of this one, so this file
//! holds the rules and that file holds their one point of use.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request, Response, StatusCode};
use aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeDeserializer, ShapeSerializer};
use aws_smithy_schema::{Schema, ShapeId, ShapeType};
use aws_smithy_schema_server::constraints::{path, EnumTrait, Violation, ViolationKind};
use aws_smithy_schema_server::protocol::{ProtocolError, ServerProtocol};
use aws_smithy_schema_server::xml::XmlShapeDeserializer;
use aws_smithy_schema_server::{xml_escape, HttpBindingDeserializer, RestXmlServerProtocol};
use aws_smithy_types::body::SdkBody;
use aws_smithy_types::{BigDecimal, BigInteger, Blob, DateTime, Document};
use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};

/// The REQUEST DOCUMENT's own folds and judgements, which this module hands the codec — see
/// the file's header.
mod request_document;
pub use request_document::*;

/// The headers that QUALIFY a COPY SOURCE, and which of them the operation being served takes
/// — see the file's header.
mod copy_source_headers;
pub(crate) use copy_source_headers::*;

/// The `xmlns` every S3 response document carries, from the model's own
/// `@xmlNamespace` (`smithy_query(query="service_info")` reports
/// `xmlNamespace.uri`). The framework stamps it on an enveloped response's root; an
/// unwrapped one gets it here, on the root this module writes.
pub const S3_XML_NAMESPACE: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// Whether this service's model declares `restXml`'s `noErrorWrapping`
/// (`smithy_query(query="service_info")` reports `protocol_config.restXml.noErrorWrapping:
/// true`), which is what makes an S3 error document a bare `<Error>` root. The generated
/// protocol is built with the same flag; this protocol replaces it, so it must carry it
/// too or every error would go out in an envelope no S3 client reads.
const NO_ERROR_WRAPPING: bool = true;

/// The operations whose output document carries NO envelope: the single output member's
/// element is the response root.
///
/// Source: the operations this service's model marks
/// `aws.customizations#s3UnwrappedXmlOutput`, re-derived from the model by
/// `tests/all/bucket_location.rs` so a model update that marks another operation cannot
/// quietly keep the envelope.
pub const UNWRAPPED_XML_OUTPUT_OPERATIONS: &[&str] = &["GetBucketLocation"];

/// The operations whose response body is a JSON DOCUMENT, and so is described as one.
///
/// An `@httpPayload` member IS the body, and Smithy's default media type for a payload
/// targeting a plain string is `text/plain` — correct for a payload that is text, wrong for
/// one that is a document in another language, which a client or a proxy dispatching on
/// `content-type` will then not parse. S3 has exactly one such response: the bucket policy,
/// "the bucket policy as a JSON document" (`GetBucketPolicyOutput$Policy`, the operation's
/// only output member and its payload), which AWS serves as
/// [`JSON_PAYLOAD_CONTENT_TYPE`]. The model carries no `@mediaType` for it
/// (`smithy_query(query="shape",shape="Policy")` reports a bare string), so the fact lives
/// here, keyed on the operation, beside the other thing the generic serializer cannot know.
pub const JSON_PAYLOAD_OUTPUT_OPERATIONS: &[&str] = &["GetBucketPolicy"];

/// The operations whose response document names its ROOT element something other than the
/// name the model resolves for the output shape, as `(operation, modelled, served)`.
///
/// The root element of a restXml response is the output shape's `xmlName`, else the shape's
/// own name ([`root_element_name`]) — and for two of the four bucket-configuration listings
/// neither is the element the service sends. A client reads the result out of the element the
/// service SENDS, so the served name is the contract and the resolved one is what this table
/// corrects; nothing else about the document changes.
///
/// The two rows, and why the other two listings need none:
///
/// * the analytics listing's output shape declares `ListBucketAnalyticsConfigurationResult`
///   (`smithy_query(query="shape",shape="ListBucketAnalyticsConfigurationsOutput")`) where
///   the service answers the PLURAL `ListBucketAnalyticsConfigurationsResult`;
/// * the S3 Intelligent-Tiering listing's output shape declares NO `xmlName`
///   (`smithy_query(query="shape",shape="ListBucketIntelligentTieringConfigurationsOutput")`),
///   so the resolved name is the shape's own —
///   `ListBucketIntelligentTieringConfigurationsOutput`, which is no element S3 sends — where
///   the service answers `ListIntelligentTieringConfigurationsResult`, the `List…Result` form
///   its sibling listings' output shapes declare for themselves;
/// * the metrics and S3 Inventory listings declare `ListMetricsConfigurationsResult` and
///   `ListInventoryConfigurationsResult`, which ARE the elements the service sends, so their
///   documents go out as the model resolves them.
const SERVED_OUTPUT_ROOT_ELEMENTS: &[(&str, &str, &str)] = &[
    (
        "ListBucketAnalyticsConfigurations",
        "ListBucketAnalyticsConfigurationResult",
        "ListBucketAnalyticsConfigurationsResult",
    ),
    (
        "ListBucketIntelligentTieringConfigurations",
        "ListBucketIntelligentTieringConfigurationsOutput",
        "ListIntelligentTieringConfigurationsResult",
    ),
];

/// The `content-type` a response whose body is a JSON document carries — see
/// [`JSON_PAYLOAD_OUTPUT_OPERATIONS`].
pub const JSON_PAYLOAD_CONTENT_TYPE: &str = "application/json";

/// The response header a media type travels in — the one every answer of this service that
/// sends a document describes it by, and the one an answer that sends none carries at all
/// ([`without_unbound_body`]).
const CONTENT_TYPE_HEADER: &str = "content-type";

/// The media type S3's error document is written in, which every refusal of this service
/// describes itself by — the type the restXml envelope serializes an `<Error>` as, and the one
/// a metadata read's refusal still names for the document the matching GET would have carried
/// ([`METADATA_REQUEST_REFUSAL_STATUS`]).
const ERROR_DOCUMENT_MEDIA_TYPE: &str = "application/xml";

/// Whether a name is an address this emulator serves a bucket's objects at — the one
/// question an ADDRESS cannot answer from its own shape (see [`super::addressed_in_host`]).
///
/// A closure rather than an engine, so this file names no engine type and holds no store of
/// its own: `super`'s constructor captures the one shared engine it was handed.
pub type BucketLookup = Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// Which ACCESS POINT an address reaches, when it reaches one — the other thing an address
/// cannot answer from its own shape (see [`crate::state::access_points`]).
///
/// A closure for the same reason as [`BucketLookup`], over the same shared engine.
pub type AccessPointLookup =
    Arc<dyn Fn(&str) -> Option<crate::state::access_points::AccessPointRoute> + Send + Sync>;

/// This service's wire protocol: `restXml` exactly as the model declares it, with an
/// unwrapped output document for the operations the model marks as carrying one.
///
/// Everything but those outputs is the framework's own restXml protocol, delegated to
/// unchanged — request deserialization and the bare `<Error>` envelope included.
pub struct UnwrappedXmlRestXml {
    inner: RestXmlServerProtocol,
    /// Whether a name is a bucket this emulator holds, for the one question an ADDRESS
    /// cannot answer from its own shape: whether a request's first HOST label is the bucket
    /// (virtual-hosted style) or part of the endpoint's name (path style). See
    /// [`super::addressed_in_host`] for the rule and [`Self::with_buckets`] for where the
    /// answer comes from.
    holds_bucket: Option<BucketLookup>,
    /// Which access point an address reaches, for the request-scoped note the decision on
    /// an access point path is taken from. See [`Self::with_access_points`].
    addressed_access_point: Option<AccessPointLookup>,
}

/// Hand-written because the bucket lookup is a closure, which carries no `Debug` of its own;
/// the protocol is otherwise its inner one plus that one function.
impl ::std::fmt::Debug for UnwrappedXmlRestXml {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        f.debug_struct("UnwrappedXmlRestXml")
            .field("inner", &self.inner)
            .field("holds_bucket", &self.holds_bucket.is_some())
            .field(
                "addressed_access_point",
                &self.addressed_access_point.is_some(),
            )
            .finish()
    }
}

impl UnwrappedXmlRestXml {
    /// Build the protocol once, at service construction: `override_protocol` borrows it
    /// from `&self` and must never build one per request.
    ///
    /// The route table is EMPTY by design. A protocol's routes are read by
    /// [`ServerProtocol::routing_key`] alone, and the router resolves a request's
    /// operation through the generated `ServiceDefinition`'s own protocol (whose table is
    /// the model's); an author-overridden protocol drives only the modeled sequence —
    /// `deserialize_input`, `serialize_output`, `serialize_error` — none of which consults
    /// routes.
    pub fn new() -> Self {
        Self {
            inner: RestXmlServerProtocol::new(&[])
                .with_namespace(S3_XML_NAMESPACE)
                .with_no_error_wrapping(NO_ERROR_WRAPPING),
            holds_bucket: None,
            addressed_access_point: None,
        }
    }

    /// The same protocol, able to ask whether a name is a bucket this emulator holds.
    ///
    /// Taken as a [`BucketLookup`] rather than as an engine, so this file names no engine
    /// type and holds no store of its own. A protocol built WITHOUT it reads every request
    /// as path-style, which is what a protocol constructed outside a service (a unit test of
    /// the codec) has.
    pub fn with_buckets(mut self, holds_bucket: BucketLookup) -> Self {
        self.holds_bucket = Some(holds_bucket);
        self
    }

    /// The bucket a virtual-hosted-style `request` addresses in its host, when it is one —
    /// see [`super::addressed_in_host`]. The LABEL as the host spelled it, which is an
    /// access point's address when the request was addressed to one.
    fn addressed_in_host(&self, request: &Request) -> Option<String> {
        let holds_bucket = self.holds_bucket.as_ref()?;
        let host = super::request_host_of(request)?;
        super::addressed_in_host(host, request_path(request.uri()), &**holds_bucket)
            .map(str::to_string)
    }

    /// The same protocol, able to resolve the ACCESS POINT an address reaches.
    ///
    /// Taken as an [`AccessPointLookup`] for the same reason as [`Self::with_buckets`]'s
    /// closure. A protocol built WITHOUT it resolves no access point, which is what a
    /// protocol constructed outside a service (a unit test of the codec) has.
    pub fn with_access_points(mut self, addressed_access_point: AccessPointLookup) -> Self {
        self.addressed_access_point = Some(addressed_access_point);
        self
    }

    /// The access point `request` was addressed THROUGH, when its address reaches one: the
    /// first label of its host for a virtual-hosted-style request — the form every AWS SDK
    /// rewrites an access point ARN into — else the first segment of its path, which is
    /// where an access point's ARN or alias arrives when a client sends one.
    fn addressed_access_point(
        &self,
        request: &Request,
    ) -> Option<crate::state::access_points::AccessPointRoute> {
        let addressed_access_point = self.addressed_access_point.as_ref()?;
        let address = self.addressed_in_host(request).or_else(|| {
            super::first_path_segment(request_path(request.uri()))
                .map(super::sigv4::percent_decoded)
        })?;
        addressed_access_point(&address)
    }

    /// The request's address in the PATH-STYLE form every route of this service is bound in
    /// (`/{Bucket}`, `/{Bucket}/{Key+}`), when that is not the path the request arrived
    /// with — `None` when it already is.
    ///
    /// Two forms are not. A VIRTUAL-HOSTED-STYLE request names the address in its host and
    /// leaves its path as the key alone, so the bucket that address reaches goes back in
    /// front of it ([`super::path_with_bucket`]). And a request whose first path segment is
    /// an ACCESS POINT's address addresses the bucket that access point fronts, so that
    /// bucket replaces the segment ([`super::access_point_addressed_path`], the one reading
    /// of that rewrite, which also decides which requests an access point serves at all).
    fn path_style_path(&self, request: &Request) -> Option<String> {
        let path = request_path(request.uri());
        if let Some(label) = self.addressed_in_host(request) {
            // An access point's endpoint label addresses the bucket it fronts, for a request
            // that access point's data plane serves; a request it does not serve addresses
            // no object of it, so it is not resolved to that bucket at all.
            let bucket = match self.addressed_access_point(request) {
                Some(route) => {
                    if !super::access_point_serves(request.method(), path) {
                        return None;
                    }
                    route.bucket
                }
                None => label,
            };
            return Some(super::path_with_bucket(&bucket, path));
        }
        let addressed_access_point = self.addressed_access_point.as_ref()?;
        super::access_point_addressed_path(request.method(), path, &**addressed_access_point)
    }

    /// The access point this request is SERVED through: the one its address reaches, when
    /// the access point's data plane serves the request at all.
    ///
    /// Read off the REWRITE rather than deciding again: the bucket the labels bind from is
    /// the fronted bucket exactly for a request the access point serves
    /// ([`Self::path_style_path`]), so a request whose address reaches one and whose bound
    /// path still names that address is not one it serves — and the decision taken on such a
    /// request is not taken over the access point's resources either.
    fn served_access_point(
        &self,
        request: &Request,
    ) -> Option<crate::state::access_points::AccessPointRoute> {
        let route = self.addressed_access_point(request)?;
        let path_style = self.path_style_path(request)?;
        super::first_path_segment(&path_style)
            .is_some_and(|segment| segment == route.bucket)
            .then_some(route)
    }
}

impl Default for UnwrappedXmlRestXml {
    fn default() -> Self {
        Self::new()
    }
}

/// The XML element an output shape occupies: its `@xmlName` when the model renames it
/// (`GetBucketLocationOutput` is `LocationConstraint`), else the shape's own name — the
/// same resolution the framework's XML codec performs.
fn root_element_name(schema: &Schema) -> &str {
    match schema.xml_name() {
        Some(name) => name.value(),
        None => schema.shape_id().shape_name(),
    }
}

/// `x-amz-version-id`, as an object sub-resource response reports the version it acted on.
///
/// S3 answers an object sub-resource call — the tag set, the ACL, the Object Lock legal hold
/// or retention of one object version — with the id of the version it read or wrote in this
/// header, and this model binds an output member for it on only three of them
/// (`smithy_query(query="operation",operation="PutObjectAcl",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`
/// reports an output of `RequestCharged` alone, and `GetObjectAcl`, `PutObjectLegalHold` and
/// `PutObjectRetention` the same). The operations whose output shape has nowhere to carry it
/// bind it HERE instead, through [`ActedOnVersion`]: one member declaration, carrying the
/// member name and the header every one of them reports the version under.
///
/// A member schema is all the HTTP binder needs — it routes a member carrying `@httpHeader`
/// into the response headers and never into the body — so each of those operations keeps its
/// modelled output schema, and therefore the body and the status it already answered with.
/// The member targets `ObjectVersionId`, the shape every modelled `VersionId` member of this
/// service targets.
pub static ACTED_ON_VERSION_ID_MEMBER: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.s3#ObjectVersionId",
        "com.amazonaws.s3",
        "ObjectVersionId",
    ),
    ShapeType::String,
    "VersionId",
    0,
)
.with_http_header("x-amz-version-id");

/// A modelled output, answered with the id of the object version the call acted on.
///
/// The wrapped `output` writes its own members exactly as it does unwrapped — body document,
/// bound headers and status alike — and the version id goes out in
/// `x-amz-version-id` beside them ([`ACTED_ON_VERSION_ID_MEMBER`]).
///
/// `version_id` is the id the store holds for the version the request addressed, and `None`
/// for a version that has none: a bucket whose versioning was never enabled, and the null
/// version of a suspended one. S3 reports no version id for those, so the header is then
/// absent rather than carrying an id nothing minted.
#[derive(Debug, Clone)]
pub struct ActedOnVersion<O> {
    /// The operation's modelled output, serialized first and unchanged.
    pub output: O,
    /// The id of the object version this call read or wrote, when that version has one.
    pub version_id: Option<String>,
}

impl<O: SerializableStruct> SerializableStruct for ActedOnVersion<O> {
    fn serialize_members(&self, serializer: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        self.output.serialize_members(serializer)?;
        if let Some(version_id) = self.version_id.as_deref() {
            serializer.write_string(&ACTED_ON_VERSION_ID_MEMBER, version_id)?;
        }
        Ok(())
    }
}

/// The ONE string an unwrapped output's single member carries, or `None` for an output
/// that wrote no string at all (an absent member — `us-east-1`'s null location
/// constraint) or wrote anything else.
///
/// An unwrapped output document is a root element holding text, so the only member shape
/// it can express is one string. Every other write is recorded as "not a shape this
/// document can carry" and makes the caller fall back to the enveloped form rather than
/// emit a document that drops a value.
#[derive(Default)]
struct SingleString {
    value: Option<String>,
    unsupported: bool,
}

impl SingleString {
    /// Note a write this document cannot carry.
    fn refuse(&mut self) -> Result<(), SerdeError> {
        self.unsupported = true;
        Ok(())
    }
}

impl ShapeSerializer for SingleString {
    fn write_string(&mut self, _schema: &Schema, value: &str) -> Result<(), SerdeError> {
        if self.value.is_some() {
            // A second member: more than a root's text, so not an unwrapped document.
            return self.refuse();
        }
        self.value = Some(value.to_string());
        Ok(())
    }

    fn write_struct(
        &mut self,
        _schema: &Schema,
        _value: &dyn SerializableStruct,
    ) -> Result<(), SerdeError> {
        self.refuse()
    }

    fn write_list(
        &mut self,
        _schema: &Schema,
        _write_elements: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.refuse()
    }

    fn write_map(
        &mut self,
        _schema: &Schema,
        _write_entries: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.refuse()
    }

    fn write_boolean(&mut self, _schema: &Schema, _value: bool) -> Result<(), SerdeError> {
        self.refuse()
    }

    fn write_byte(&mut self, _schema: &Schema, _value: i8) -> Result<(), SerdeError> {
        self.refuse()
    }

    fn write_short(&mut self, _schema: &Schema, _value: i16) -> Result<(), SerdeError> {
        self.refuse()
    }

    fn write_integer(&mut self, _schema: &Schema, _value: i32) -> Result<(), SerdeError> {
        self.refuse()
    }

    fn write_long(&mut self, _schema: &Schema, _value: i64) -> Result<(), SerdeError> {
        self.refuse()
    }

    fn write_float(&mut self, _schema: &Schema, _value: f32) -> Result<(), SerdeError> {
        self.refuse()
    }

    fn write_double(&mut self, _schema: &Schema, _value: f64) -> Result<(), SerdeError> {
        self.refuse()
    }

    fn write_big_integer(
        &mut self,
        _schema: &Schema,
        _value: &BigInteger,
    ) -> Result<(), SerdeError> {
        self.refuse()
    }

    fn write_big_decimal(
        &mut self,
        _schema: &Schema,
        _value: &BigDecimal,
    ) -> Result<(), SerdeError> {
        self.refuse()
    }

    fn write_blob(&mut self, _schema: &Schema, _value: &[u8]) -> Result<(), SerdeError> {
        self.refuse()
    }

    fn write_timestamp(&mut self, _schema: &Schema, _value: &DateTime) -> Result<(), SerdeError> {
        self.refuse()
    }

    fn write_document(&mut self, _schema: &Schema, _value: &Document) -> Result<(), SerdeError> {
        self.refuse()
    }

    fn write_null(&mut self, _schema: &Schema) -> Result<(), SerdeError> {
        // An absent member writes nothing on the wire either way.
        Ok(())
    }
}

/// The unwrapped document for `output`, or `None` when its members are not one string —
/// in which case the caller serializes it in the framework's enveloped form rather than
/// inventing a document for it.
///
/// An absent member (`us-east-1`'s null location constraint) is the empty root, which is
/// exactly what AWS sends and what every SDK reads back as "no constraint".
fn unwrapped_document(
    output: &dyn SerializableStruct,
    output_schema: &Schema,
) -> Result<Option<String>, SerdeError> {
    let mut members = SingleString::default();
    output.serialize_members(&mut members)?;
    if members.unsupported {
        return Ok(None);
    }
    let root = root_element_name(output_schema);
    Ok(Some(match members.value {
        Some(value) => format!(
            "<{root} xmlns=\"{S3_XML_NAMESPACE}\">{}</{root}>",
            xml_escape(&value)
        ),
        None => format!("<{root} xmlns=\"{S3_XML_NAMESPACE}\"/>"),
    }))
}

/// One member this service's model marks `@xmlAttribute`: how the API spells it, which
/// element the framework's codec binds it from, and what its prefix stands for.
///
/// `Grantee$Type` is the member this exists for; see the module docs for the
/// `smithy_query` that reports its three traits. The `element` is the member's own Smithy
/// name, which is what the codec's struct reader matches a child element's LOCAL name
/// against — the `@xmlName` (`xsi:type`) would reach it as the local name `type`, which
/// matches nothing.
#[derive(Debug, Clone, Copy)]
pub struct XmlAttributeMember {
    /// The attribute the API publishes, prefix included (`xsi:type`).
    pub attribute: &'static str,
    /// The element the framework's XML codec binds the member from (`Type`).
    pub element: &'static str,
    /// The namespace the attribute's prefix stands for, declared on the element the
    /// attribute is written back onto so the document stays namespace-well-formed.
    pub namespace: &'static str,
}

/// Every member of this service's model that travels as an XML ATTRIBUTE rather than as a
/// child element.
///
/// One row today — the ACL grantee's `Type` — and the two normalizations below are written
/// over the TABLE rather than over that one row, so a model update that marks another
/// member needs a row here and nothing else.
pub const XML_ATTRIBUTE_MEMBERS: &[XmlAttributeMember] = &[XmlAttributeMember {
    attribute: "xsi:type",
    element: "Type",
    namespace: "http://www.w3.org/2001/XMLSchema-instance",
}];

/// The member spelled by the attribute named `attribute`, if any.
fn member_by_attribute(attribute: &[u8]) -> Option<&'static XmlAttributeMember> {
    XML_ATTRIBUTE_MEMBERS
        .iter()
        .find(|member| member.attribute.as_bytes() == attribute)
}

/// The member the codec writes as the element named `element`, if any.
///
/// The WRITE path names the element by the member's `@xmlName` — the attribute spelling —
/// so that is what an outgoing document carries and what is matched here.
fn member_by_element(element: &[u8]) -> Option<&'static XmlAttributeMember> {
    XML_ATTRIBUTE_MEMBERS
        .iter()
        .find(|member| member.attribute.as_bytes() == element)
}

/// Whether `haystack` holds `needle` anywhere.
///
/// A byte scan rather than a decode: the documents this is asked about are ACL payloads,
/// but the question is asked before anything parses them.
fn holds(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.len() >= needle.len() && haystack.windows(needle.len()).any(|slice| slice == needle)
}

/// Whether the input shape binds a member as the request's XML DOCUMENT: an `@httpPayload`
/// member whose target is a structured shape (a structure, union, list or map).
///
/// What tells a request whose BODY IS A DOCUMENT from one whose body is arbitrary bytes (an
/// object's payload) or has no body at all. Only such a document can carry a member that
/// travels as an XML attribute, and only such a document may be scanned for one: an
/// object's bytes are not XML and must never be rewritten.
fn is_xml_document_payload(member: &Schema) -> bool {
    member.http_payload().is_some()
        && matches!(
            member.shape_type(),
            ShapeType::Structure
                | ShapeType::Union
                | ShapeType::List
                | ShapeType::Map
                | ShapeType::Document
        )
}

/// Whether the input shape's body is an XML document, i.e. whether this request can carry a
/// member that travels as an XML attribute.
///
/// The gate on the request side. A `Grantee` is reached by MORE than the two ACL writes —
/// `BucketLoggingStatus` reaches one through `LoggingEnabled$TargetGrants`
/// (`smithy_query(query="shape",shape="TargetGrant")`) — so the gate is the SHAPE OF THE
/// BODY rather than the name of one payload member: every operation whose body is a
/// document is normalized when that document actually spells an attribute, and every
/// operation whose body is not is left to the framework's own path without even being
/// scanned.
fn carries_xml_document_payload(input_schema: &Schema) -> bool {
    input_schema
        .members()
        .iter()
        .any(|member| is_xml_document_payload(member))
}

/// The violation to refuse `request` with when its body is an XML DOCUMENT carrying a
/// character the XML character set does not allow, or `None` when it is not or does not.
///
/// XML 1.0 defines which characters a document may contain (see
/// [`crate::state::first_forbidden_xml_char`]); a body carrying any other one is not
/// well-formed XML, whatever it otherwise says, so no codec can read it and no handler can
/// act on it. Refusing it as a violation of the member the document is BOUND to is what
/// makes it carry S3's own `MalformedXML` (`crate::service::s3_refusal` chooses the code
/// from the member), rather than reaching the body codec and surfacing as whatever that
/// codec, or the response serializer echoing the character back, happens to produce.
///
/// Scoped to a STRUCTURED `@httpPayload` member, so the bytes of an object's body — which
/// are not a document and may legitimately hold any byte at all — are never scanned.
fn xml_charset_violation(request: &Request, input_schema: &Schema) -> Option<Violation> {
    let payload = input_schema
        .members()
        .iter()
        .find(|member| is_xml_document_payload(member))?;
    let body = std::str::from_utf8(request.body().bytes()?).ok()?;
    let forbidden = crate::state::first_forbidden_xml_char(body)?;
    Some(Violation {
        path: path::member(payload.member_name()?),
        kind: ViolationKind::Pattern(XML_CHARACTER_SET.to_string()),
        value: Some(format!("{forbidden:?}")),
        sensitive: false,
    })
}

/// The XML 1.0 `Char` production, as the refusal above names the rule a body broke (W3C
/// XML 1.0, §2.2 "Characters").
///
/// `pub(crate)`: it is also what tells `crate::service::violation_is_in_request_document`
/// that a violation naming the payload member ALONE is about the DOCUMENT rather than
/// about a scalar binding of a member of the same name.
pub(crate) const XML_CHARACTER_SET: &str =
    "#x9 | #xA | #xD | [#x20-#xD7FF] | [#xE000-#xFFFD] | [#x10000-#x10FFFF]";

/// The violation to refuse `request` with when its body is an XML DOCUMENT that is not
/// WELL-FORMED, or `None` for a request whose body is not a document, one that carries none,
/// and one whose document is well-formed.
///
/// A document that does not match XML 1.0's `document` production ([`XML_WELL_FORMED_DOCUMENT`])
/// is not an XML document at all — a start tag nothing closes, an end tag naming another
/// element, a reference that never ends, anything but layout outside the single root element —
/// so nothing it appears to say about the resource it was sent for was really said. S3 answers
/// such a body with the one refusal it publishes for a payload it cannot take
/// ([`crate::state::MALFORMED_XML_CODE`], whose sentence states exactly "not well-formed or did
/// not validate against our published schema"), and the request changes nothing.
///
/// Refused HERE, before the codec reads the body, for two reasons the codec cannot serve:
/// it reads a document only as far as the members it is looking for, so a document that stops
/// or continues outside them is READ AS IF it had been well-formed and the request is then
/// SERVED — the state change applied from a document the service never read whole — and the
/// failures it does report carry the parser's own diagnostic under the framework's generic code,
/// which is no S3 error code at all.
///
/// Scoped to a STRUCTURED `@httpPayload` member, exactly as [`xml_charset_violation`] is: the
/// bytes of an object's body are not a document and must never be judged as one.
fn xml_well_formedness_violation(request: &Request, input_schema: &Schema) -> Option<Violation> {
    let payload = input_schema
        .members()
        .iter()
        .find(|member| is_xml_document_payload(member))?;
    let body = request.body().bytes()?;
    // A body carrying no document says nothing about one ([`carries_no_document`]): where the
    // operation REQUIRES a document that is the refusal above
    // ([`missing_request_body_violation`]), and where the model leaves it optional the request
    // sent none, which is the request its own handler reads.
    if carries_no_document(body) {
        return None;
    }
    if well_formed_xml_document(body) {
        return None;
    }
    Some(Violation {
        path: path::member(payload.member_name()?),
        kind: ViolationKind::Pattern(XML_WELL_FORMED_DOCUMENT.to_string()),
        // No value to echo: what the request has to replace is the document, not a value in
        // it, and the sentence this refusal carries has no variable part.
        value: None,
        sensitive: false,
    })
}

/// The XML 1.0 `document` production, as the refusal above names the rule a body broke (W3C
/// XML 1.0, §2.1 "Well-Formed XML Documents": a textual object is a well-formed XML document
/// if, taken as a whole, it matches the production labeled `document`).
///
/// `pub(crate)` for the same reason [`XML_CHARACTER_SET`] is: it is what tells
/// `crate::service::violation_is_in_request_document` that a violation naming the payload
/// member ALONE is about the DOCUMENT rather than about a scalar binding of a member of the
/// same name.
pub(crate) const XML_WELL_FORMED_DOCUMENT: &str = "document ::= prolog element Misc*";

/// Whether `document` matches XML 1.0's `document` production ([`XML_WELL_FORMED_DOCUMENT`]).
///
/// The whole of it is read by the XML crate this module normalizes a document with (`quick-xml`,
/// which is also what the framework's own codec reads a request document with), so nothing here
/// parses XML itself and what is judged is what the codec behind this will read. The two things
/// that reader reports as it goes are both answered: a parse failure (a tag, an attribute or a
/// reference the grammar
/// does not admit, an end tag naming another element, an element nothing closes) is not a
/// document, and so is a document that does not hold EXACTLY ONE root element with nothing but
/// layout and the prolog's own markup outside it.
///
/// A leading byte-order mark is a document's own encoding signature rather than content, so it
/// is taken off before the read ([`without_byte_order_mark`]).
fn well_formed_xml_document(document: &[u8]) -> bool {
    let mut reader = Reader::from_reader(without_byte_order_mark(document));
    reader.config_mut().trim_text(false);
    // How many elements are open, and how many ROOT elements the document has held so far.
    let mut open = 0usize;
    let mut roots = 0usize;
    loop {
        match reader.read_event() {
            Ok(Event::Start(_)) => {
                roots += usize::from(open == 0);
                open += 1;
            }
            Ok(Event::Empty(_)) => roots += usize::from(open == 0),
            Ok(Event::End(_)) => match open {
                // An end tag outside every element closes nothing. The reader reports most
                // such documents itself; this is what makes the count below reachable only
                // from a document that really is balanced.
                0 => return false,
                _ => open -= 1,
            },
            // Content OUTSIDE the root element: only layout whitespace may appear there
            // (`Misc` admits comments, processing instructions and white space alone), and
            // text, character data and a reference are all content.
            Ok(Event::Text(text)) if open == 0 => {
                if !text.iter().all(u8::is_ascii_whitespace) {
                    return false;
                }
            }
            Ok(Event::CData(_) | Event::GeneralRef(_)) if open == 0 => return false,
            // The document ends well-formed only with its one root element closed.
            Ok(Event::Eof) => return open == 0 && roots == 1,
            // The prolog's own markup, a comment and a processing instruction: the reader has
            // already judged each against the grammar.
            Ok(_) => {}
            Err(_) => return false,
        }
    }
}

/// `document` without the UTF-8 byte-order mark it may open with.
///
/// The mark is an encoding signature, not content — XML 1.0 Appendix F — so a document
/// carrying one is well-formed and the bytes to read are the ones after it.
fn without_byte_order_mark(document: &[u8]) -> &[u8] {
    document.strip_prefix(UTF8_BYTE_ORDER_MARK).unwrap_or(document)
}

/// The UTF-8 encoding of U+FEFF, the byte-order mark a document may open with.
const UTF8_BYTE_ORDER_MARK: &[u8] = &[0xEF, 0xBB, 0xBF];

/// The violation to refuse `request` with when the DOCUMENT its operation requires in the
/// body did not arrive at all — the body carries no bytes — or `None` for a request whose
/// body is not a required document, or one that carries something.
///
/// A request whose body is empty sent no document, which S3 answers with the code its
/// error-responses list publishes for a request carrying none where one is required
/// (`crate::state::MISSING_REQUEST_BODY_CODE`), and not with the schema refusal a document
/// that DID arrive and did not validate earns. Refusing it here, before the codec reads the
/// body, is what keeps the two apart: the codec reads an empty body as a container with no
/// members in it, so every such request would otherwise be answered about a member of a
/// document nobody sent — and for the few containers whose members are all optional it would
/// be SERVED as if the caller had sent an empty one.
///
/// Scoped by the member the codec would bind: only a STRUCTURED `@httpPayload` the model
/// marks `@required` (`crate::service::REQUIRED_XML_DOCUMENT_PAYLOAD_MEMBERS`), so an
/// operation whose document is optional, one whose body is an object's bytes, and one that
/// binds no body at all are all left exactly as they were.
///
/// A body this service is handed is always available AS BYTES — the framework buffers a
/// request before any operation is reached, which is what lets the document normalization
/// below read and rewrite it — so an empty one is `Some` of no bytes rather than `None`; a
/// body that somehow is not readable is left to that normalization, which reports it as the
/// body it could not read.
fn missing_request_body_violation(request: &Request, input_schema: &Schema) -> Option<Violation> {
    let payload = input_schema
        .members()
        .iter()
        .find(|member| is_xml_document_payload(member))?;
    let member = path::member(payload.member_name()?);
    if !crate::service::REQUIRED_XML_DOCUMENT_PAYLOAD_MEMBERS.contains(&member.as_str()) {
        return None;
    }
    if !request.body().bytes().is_some_and(<[u8]>::is_empty) {
        return None;
    }
    Some(Violation {
        path: member,
        kind: ViolationKind::MissingRequiredMember,
        value: None,
        sensitive: false,
    })
}

/// Whether the input's XML document payload is a `Tagging` container — the one payload of this
/// service whose REQUIRED member is a list restXml spells with a container of its own, so the
/// rewrite that writes that container in is scoped to it by the member the codec would bind
/// rather than by anything the document happens to spell.
fn carries_tagging_document(input_schema: &Schema) -> bool {
    input_schema
        .members()
        .iter()
        .find(|member| is_xml_document_payload(member))
        .and_then(|payload| payload.member_name())
        == Some(TAGGING_MEMBER)
}

/// The input member the two TAG-SET writes bind their document as
/// (`smithy_query(query="operation",operation="PutBucketTagging,PutObjectTagging")` reports
/// `Tagging` as the `@httpPayload` of each).
const TAGGING_MEMBER: &str = "Tagging";

/// The element a tag set arrives in, as restXml spells the member carrying it
/// (`smithy_query(query="shape",shape="Tagging")` reports `TagSet` as a list member with
/// neither `@xmlFlattened` nor an `@xmlName`, so the list is written as that container with one
/// `Tag` element per entry).
const TAG_SET_CONTAINER: &str = "TagSet";

/// The bytes that OPEN the tag-set container, which is what tells a document that names one from
/// a document that names none — the opening angle bracket and the element's name, with no closing
/// bracket, so the container is found whether it is spelled with attributes, closed on itself or
/// closed by an end tag.
const TAG_SET_CONTAINER_OPENING: &[u8] = b"<TagSet";

/// `document` with an EMPTY tag-set container written into its root element, or `None` for bytes
/// whose root element cannot be found at all.
///
/// The container is written as the pair of tags that state a list with no entries, in the one
/// place a child of the payload belongs: inside the root element, which is the container the
/// payload IS. A root element closed ON ITSELF (`<Tagging/>`) states the same empty tag set, and
/// is opened out into the pair of tags around that container.
///
/// Only a WELL-FORMED document reaches here — the body is judged against XML 1.0's own
/// `document` production before any of these rewrites run
/// ([`xml_well_formedness_violation`]) — so the document holds exactly one root element, and
/// the end tag that closes it is the last one the bytes carry.
fn with_stated_empty_tag_set(document: &[u8]) -> Option<Vec<u8>> {
    let root = crate::state::document_root_element(document)?;
    let text = ::std::str::from_utf8(document).ok()?;
    let container = format!("<{TAG_SET_CONTAINER}></{TAG_SET_CONTAINER}>");
    let closing = format!("</{root}>");
    if let Some(at) = text.rfind(&closing) {
        let mut written = String::with_capacity(text.len() + container.len());
        written.push_str(&text[..at]);
        written.push_str(&container);
        written.push_str(&text[at..]);
        return Some(written.into_bytes());
    }
    // The root element is closed on itself, so the pair of tags that would have held the
    // container is written around it.
    let closed_on_itself = text.find("/>")?;
    let mut written = String::with_capacity(text.len() + container.len() + closing.len());
    written.push_str(&text[..closed_on_itself]);
    written.push('>');
    written.push_str(&container);
    written.push_str(&closing);
    written.push_str(&text[closed_on_itself + "/>".len()..]);
    Some(written.into_bytes())
}

/// Whether the input's XML document payload is a `WebsiteConfiguration` — the one document
/// whose own refusals `PutBucketWebsite` is the place that states them, so the rewrite above
/// is scoped to it by the member the codec would bind rather than by anything the
/// document happens to spell.
fn carries_website_document(input_schema: &Schema) -> bool {
    input_schema
        .members()
        .iter()
        .find(|member| is_xml_document_payload(member))
        .and_then(|payload| payload.member_name())
        == Some(WEBSITE_CONFIGURATION_MEMBER)
}

/// The input member `PutBucketWebsite` binds its document as
/// (`smithy_query(query="operation",operation="PutBucketWebsite")` reports
/// `WebsiteConfiguration` as the `@httpPayload`).
const WEBSITE_CONFIGURATION_MEMBER: &str = "WebsiteConfiguration";

/// The website document handed to the codec in place of one the published schema rejects: the
/// container with no member in it, which parses to the configuration a refused request never
/// stores anything from. `PutBucketWebsite` reads the document the request actually carried
/// (`request_document`) and refuses it from that, so nothing is read from this stand-in.
const EMPTY_WEBSITE_CONFIGURATION: &[u8] = b"<WebsiteConfiguration></WebsiteConfiguration>";

/// Whether the input's XML document payload is an `AnalyticsConfiguration` — the one
/// configuration document whose own refusals `PutBucketAnalyticsConfiguration` is the place
/// that states them, so the withholding below is scoped to it by the member the codec would
/// bind rather than by anything the document happens to spell.
fn carries_analytics_document(input_schema: &Schema) -> bool {
    input_schema
        .members()
        .iter()
        .find(|member| is_xml_document_payload(member))
        .and_then(|payload| payload.member_name())
        == Some(ANALYTICS_CONFIGURATION_MEMBER)
}

/// The input member `PutBucketAnalyticsConfiguration` binds its document as
/// (`smithy_query(query="operation",operation="PutBucketAnalyticsConfiguration")` reports
/// `AnalyticsConfiguration` as the `@httpPayload`).
const ANALYTICS_CONFIGURATION_MEMBER: &str = "AnalyticsConfiguration";

/// The analytics document handed to the codec in place of one the published schema rejects:
/// the container with each member the model REQUIRES and nothing in them, so the codec binds
/// a configuration rather than refusing the request for a member the rejected document is not
/// read for. `PutBucketAnalyticsConfiguration` reads the document the request actually
/// carried ([`request_document`]) and refuses it from that before it reads the configuration
/// at all, so nothing is read from this stand-in.
const EMPTY_ANALYTICS_CONFIGURATION: &[u8] =
    b"<AnalyticsConfiguration><Id></Id><StorageClassAnalysis></StorageClassAnalysis>\
      </AnalyticsConfiguration>";

/// Whether the input's XML document payload is a `PublicAccessBlockConfiguration` — the one
/// document whose published schema `PutPublicAccessBlock` is the place that states the refusal
/// for, so the withholding below is scoped to it by the member the codec would bind rather than
/// by anything the document happens to spell.
fn carries_public_access_block_document(input_schema: &Schema) -> bool {
    input_schema
        .members()
        .iter()
        .find(|member| is_xml_document_payload(member))
        .and_then(|payload| payload.member_name())
        == Some(PUBLIC_ACCESS_BLOCK_CONFIGURATION_MEMBER)
}

/// The input member `PutPublicAccessBlock` binds its document as
/// (`smithy_query(query="operation",operation="PutPublicAccessBlock")` reports
/// `PublicAccessBlockConfiguration` as the `@httpPayload`).
const PUBLIC_ACCESS_BLOCK_CONFIGURATION_MEMBER: &str = "PublicAccessBlockConfiguration";

/// The Block Public Access document handed to the codec in place of one the published schema
/// rejects: the container with no switch in it, which parses to a configuration a refused
/// request never records anything from. `PutPublicAccessBlock` reads the document the request
/// actually carried ([`request_document`]) and refuses it from that, so nothing is read from
/// this stand-in.
const EMPTY_PUBLIC_ACCESS_BLOCK_CONFIGURATION: &[u8] =
    b"<PublicAccessBlockConfiguration></PublicAccessBlockConfiguration>";

/// Whether the input's XML document payload is a `NotificationConfiguration` — the one
/// document whose events and filter rule names Amazon S3 judges itself, so the two rewrites
/// below are scoped to it by the member the codec would bind rather than by anything the
/// document happens to spell.
fn carries_notification_document(input_schema: &Schema) -> bool {
    input_schema
        .members()
        .iter()
        .find(|member| is_xml_document_payload(member))
        .and_then(|payload| payload.member_name())
        == Some(NOTIFICATION_CONFIGURATION_MEMBER)
}

/// Whether the input's XML document payload is an `ObjectLockConfiguration` — the one document
/// whose RETENTION PERIODS `PutObjectLockConfiguration` is the place that refuses, so the
/// rewrite of a period stating no number is scoped to it by the member the codec would bind
/// rather than by anything the document happens to spell (every other document of this service
/// that carries a `Days` element means something else by it).
fn carries_object_lock_document(input_schema: &Schema) -> bool {
    input_schema
        .members()
        .iter()
        .find(|member| is_xml_document_payload(member))
        .and_then(|payload| payload.member_name())
        == Some(OBJECT_LOCK_CONFIGURATION_MEMBER)
}

/// The input member `PutObjectLockConfiguration` binds its document as
/// (`smithy_query(query="operation",operation="PutObjectLockConfiguration")` reports
/// `ObjectLockConfiguration` as the `@httpPayload`).
const OBJECT_LOCK_CONFIGURATION_MEMBER: &str = "ObjectLockConfiguration";

/// The input member `PutBucketNotificationConfiguration` binds its document as
/// (`smithy_query(query="operation",operation="PutBucketNotificationConfiguration")` reports
/// `NotificationConfiguration` as the `@httpPayload`).
const NOTIFICATION_CONFIGURATION_MEMBER: &str = "NotificationConfiguration";

/// The notification document handed to the codec in place of one whose vocabulary Amazon S3
/// refuses: the container with no member in it, which is also the document that turns
/// notifications off — and nothing is read from it, because
/// `PutBucketNotificationConfiguration` refuses such a request from the bytes it actually
/// carried ([`request_document`]) before it reads the configuration at all.
const EMPTY_NOTIFICATION_CONFIGURATION: &[u8] =
    b"<NotificationConfiguration></NotificationConfiguration>";

/// The element a key-name filter rule's name is carried in — the member's own declared name,
/// which restXml writes it under — as the fold below matches it.
///
/// Matching by name is safe here because the fold runs only for the NOTIFICATION document
/// ([`carries_notification_document`]), whose only `<Name>` is a filter rule's.
const FILTER_RULE_NAME_ELEMENT: &str = "Name";

/// `document` with every key-name filter rule `Name` folded onto the spelling
/// `FilterRuleName` publishes, or `None` when every rule already names one (in which case
/// nothing is rewritten and the original bytes are used).
///
/// Only the CASE of a name changes, and only for a name that IS a published one in some case
/// ([`crate::state::published_filter_rule_name`]): S3 reads the rule name case-insensitively —
/// a stored rule is reported under the capitalised spelling, so a client that reads a
/// configuration back and puts it again sends that one — while the model's enum lists the
/// lower-case wire tokens alone. A name published in no case at all is left exactly as it
/// arrived; such a document is withheld from the codec whole, for the operation to refuse.
fn filter_rule_names_folded(document: &[u8]) -> Option<Vec<u8>> {
    fold_element_text(document, &[FILTER_RULE_NAME_ELEMENT], &|raw| {
        let spelled = ::std::str::from_utf8(raw).ok()?;
        let published = crate::state::published_filter_rule_name(spelled.trim())?;
        (published != spelled).then(|| published.to_string())
    })
}

/// The violation to refuse `request` with when its body is an XML DOCUMENT in which a member
/// the model declares a UNION does not carry EXACTLY ONE member, or `None` when every union
/// the document spells carries one (and for every request whose body is not a document).
///
/// A union is a choice: "a filter must have exactly one prefix, one tag, or one conjunction
/// (AnalyticsAndOperator)" (`AnalyticsFilter`'s own documentation). A document naming two of
/// such a union's members, or none, is therefore not a document of that shape — it is one the
/// published schema does not validate, which is S3's `MalformedXML`
/// (`crate::service::s3_refusal` chooses the code from the member the violation names).
/// Refused HERE, before the codec reads the body, because the codec reports the same document
/// as a failure it has no S3 code for and a client would then read the framework's own
/// generic one instead.
fn union_arity_violation(request: &Request, input_schema: &Schema) -> Option<Violation> {
    let payload = input_schema
        .members()
        .iter()
        .find(|member| is_xml_document_payload(member))?;
    let payload_member = path::member(payload.member_name()?);
    let unions: Vec<&(&str, &str, &[&str])> = EXACTLY_ONE_MEMBER_UNIONS
        .iter()
        .filter(|(document, _, _)| *document == payload_member)
        .collect();
    if unions.is_empty() {
        return None;
    }
    let document = request.body().bytes()?;
    let index = union_without_exactly_one_member(document, &unions)?;
    let (_, _, members) = unions[index];
    Some(Violation {
        path: ::aws_smithy_schema_server::constraints::path::join(&[
            payload_member,
            path::member(unions[index].1),
        ]),
        kind: ViolationKind::EnumValue(members.iter().map(|name| (*name).to_string()).collect()),
        value: None,
        sensitive: false,
    })
}

/// The UNION members of this service's request documents whose own documentation states that
/// the choice is EXACTLY ONE, as `(payload member, element, the members it chooses between)`.
///
/// `AnalyticsFilter` is one: "a filter must have exactly one prefix, one tag, or one
/// conjunction (AnalyticsAndOperator)", and its members are the ones
/// `smithy_query(query="shape",shape="AnalyticsFilter")` declares. `MetricsFilter` is the
/// other: "a filter must be a prefix, an object tag, an access point ARN, or a conjunction
/// (MetricsAndOperator)" (`smithy_query(query="doc",shape="MetricsFilter")`), over the four
/// members that shape declares. The lifecycle and replication rule filters are deliberately
/// NOT here: S3 documents an EMPTY `<Filter>` on a lifecycle rule as the way to apply the
/// rule to every object in the bucket, so the choice there may be none and a document naming
/// none still validates.
const EXACTLY_ONE_MEMBER_UNIONS: &[(&str, &str, &[&str])] = &[
    ("analyticsConfiguration", "Filter", &["Prefix", "Tag", "And"]),
    (
        "metricsConfiguration",
        "Filter",
        &["Prefix", "Tag", "AccessPointArn", "And"],
    ),
];

/// The index in `unions` of the first union element of `document` that does not carry exactly
/// one child element, or `None` when every one of them carries one.
///
/// A union's element is matched by NAME, which is what the codec matches it by too; its
/// children are counted at the one level below it, so a predicate's own children (a tag's
/// `Key` and `Value`) are not counted as members of the choice.
fn union_without_exactly_one_member(
    document: &[u8],
    unions: &[&(&str, &str, &[&str])],
) -> Option<usize> {
    let mut reader = Reader::from_reader(document);
    let mut depth = 0usize;
    // The union being counted: its index in `unions`, the depth its element opened at, and
    // how many child elements have been seen inside it so far.
    let mut counting: Option<(usize, usize, usize)> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) => {
                let local = String::from_utf8_lossy(start.name().as_ref()).into_owned();
                depth += 1;
                match counting.as_mut() {
                    Some((_, opened_at, children)) if depth == *opened_at + 1 => *children += 1,
                    Some(_) => {}
                    None => {
                        if let Some(index) =
                            unions.iter().position(|(_, element, _)| *element == local)
                        {
                            counting = Some((index, depth, 0));
                        }
                    }
                }
            }
            Ok(Event::Empty(empty)) => {
                let local = String::from_utf8_lossy(empty.name().as_ref()).into_owned();
                match counting.as_mut() {
                    Some((_, opened_at, children)) if depth == *opened_at => *children += 1,
                    Some(_) => {}
                    None => {
                        // A self-closing union element carries no member at all.
                        if let Some(index) =
                            unions.iter().position(|(_, element, _)| *element == local)
                        {
                            return Some(index);
                        }
                    }
                }
            }
            Ok(Event::End(_)) => {
                if let Some((index, opened_at, children)) = counting {
                    if depth == opened_at {
                        if children != 1 {
                            return Some(index);
                        }
                        counting = None;
                    }
                }
                depth = depth.saturating_sub(1);
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}


/// `document` with every `@xmlAttribute` member moved out of its own element and onto its
/// parent's start tag, with the namespace its prefix needs declared there, or `None` when
/// it carries none.
fn elements_as_attributes(document: &[u8]) -> Option<Vec<u8>> {
    let mut reader = Reader::from_reader(document);
    reader.config_mut().trim_text(false);

    // The document's events, with the attribute members' own elements left out, and for
    // each event that opened an element the members that belong on its start tag.
    //
    // Keyed BY THAT EVENT's index rather than held as one flat list, so the write pass
    // below is one lookup per start tag: a document carrying many promoted members (an
    // ACL's grants, a logging status's target grants) costs time linear in its events
    // rather than in events times members.
    let mut events: Vec<Event<'static>> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut promoted: BTreeMap<usize, Vec<(&'static XmlAttributeMember, String)>> =
        BTreeMap::new();
    let mut reading: Option<(usize, &'static XmlAttributeMember, String)> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(start)) => {
                match (
                    open.last().copied(),
                    member_by_element(start.name().as_ref()),
                ) {
                    (Some(parent), Some(member)) => {
                        reading = Some((parent, member, String::new()));
                    }
                    _ => {
                        open.push(events.len());
                        events.push(Event::Start(start.into_owned()));
                    }
                }
            }
            Ok(Event::Empty(empty)) => {
                match (
                    open.last().copied(),
                    member_by_element(empty.name().as_ref()),
                ) {
                    // An empty element is the empty value of its member.
                    (Some(parent), Some(member)) => promoted
                        .entry(parent)
                        .or_default()
                        .push((member, String::new())),
                    _ => events.push(Event::Empty(empty.into_owned())),
                }
            }
            Ok(Event::Text(text)) => match reading.as_mut() {
                Some((_, _, value)) => {
                    value.push_str(&text.xml10_content().unwrap_or_default());
                }
                None => events.push(Event::Text(text.into_owned())),
            },
            Ok(Event::End(end)) => match reading.take() {
                Some((parent, member, value)) => {
                    promoted.entry(parent).or_default().push((member, value));
                }
                None => {
                    open.pop();
                    events.push(Event::End(end.into_owned()));
                }
            },
            Ok(other) => events.push(other.into_owned()),
            // A document this reader cannot walk is answered as the framework wrote it,
            // rather than being dropped.
            Err(_) => return None,
        }
    }
    if promoted.is_empty() {
        return None;
    }

    let mut writer = Writer::new(Vec::new());
    for (index, event) in events.into_iter().enumerate() {
        match event {
            Event::Start(mut start) => {
                for (member, value) in promoted.get(&index).into_iter().flatten() {
                    if let Some((prefix, _)) = member.attribute.split_once(':') {
                        let declaration = format!("xmlns:{prefix}");
                        start.push_attribute((declaration.as_str(), member.namespace));
                    }
                    start.push_attribute((member.attribute, value.as_str()));
                }
                writer.write_event(Event::Start(start)).ok()?;
            }
            other => writer.write_event(other).ok()?,
        }
    }
    Some(writer.into_inner())
}

/// The path component of a request URI, without the scheme, the authority or the query.
///
/// `pub(super)`, with [`request_query`] below it: [`super`]'s routing seam reads the same
/// two components off a request URI, and one reader for both keeps the request this
/// service ROUTES and the request it DESERIALIZES from disagreeing about which path and
/// which query string arrived.
///
/// The QUERY is split off FIRST, and only then is an authority looked for: a server request
/// arrives in origin form (`/<bucket>/<key>?<query>`), so a `://` anywhere in such a URI is
/// part of the query or of an object key rather than a scheme separator — and a path read
/// from after it would be one the request never addressed, while every address decision of
/// this module (which bucket, which access point, which labels) is taken from this one value.
/// An absolute-form URI is still read as one, because what precedes its separator is a SCHEME:
/// the characters a scheme is spelled in ("ALPHA *( ALPHA / DIGIT / "+" / "-" / "." )",
/// RFC 3986 §3.1), starting at the very beginning of the URI.
pub(super) fn request_path(uri: &str) -> &str {
    let path_and_authority = uri.split('?').next().unwrap_or(uri);
    match authority_separator(path_and_authority) {
        None => path_and_authority,
        Some(scheme_end) => match path_and_authority[scheme_end + 3..].find('/') {
            None => "/",
            Some(path_start) => &path_and_authority[scheme_end + 3 + path_start..],
        },
    }
}

/// Where the `://` that separates a SCHEME from an authority sits in `uri`, or `None` for a
/// URI in the origin form a server request arrives in.
///
/// It is a separator only when everything in front of it is a scheme and the scheme opens the
/// URI: "scheme = ALPHA *( ALPHA / DIGIT / "+" / "-" / "." )" (RFC 3986 §3.1). So a `://` that
/// a path or a key happens to carry separates nothing.
fn authority_separator(uri: &str) -> Option<usize> {
    let separator = uri.find("://")?;
    let scheme = uri.get(..separator)?;
    let mut characters = scheme.chars();
    let opens = characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic());
    let spelled = characters
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '+' | '-' | '.'));
    (opens && spelled).then_some(separator)
}

/// The query component of a request URI (everything after the first `?`), or the empty
/// string when it has none.
pub(super) fn request_query(uri: &str) -> &str {
    match uri.find('?') {
        Some(mark) => &uri[mark + 1..],
        None => "",
    }
}

/// The request headers whose VALUE S3 reads as a MODE NAME rather than as a case-sensitive
/// identifier, each with the spelling the model gives that mode.
///
/// `x-amz-checksum-mode` asks for the checksum the object was stored with ("to retrieve the
/// checksum, this parameter must be enabled", `ChecksumMode`'s own documentation) and its
/// target enum has exactly ONE permitted value, so a case-insensitive match cannot be
/// ambiguous. S3 serves the header however a client spells it — the AWS CLI's own `s3 cp`
/// download path sends `enabled` and AWS answers 200 with the object's checksum, where
/// refusing it answers `InvalidArgument` for a request AWS accepts.
///
/// `x-amz-transition-default-minimum-object-size` names which of two BEHAVIOURS a lifecycle
/// configuration is applied under ("indicates which default minimum object size behavior is
/// applied to the lifecycle configuration",
/// `PutBucketLifecycleConfigurationRequest$TransitionDefaultMinimumObjectSize`), and the two
/// spellings that member publishes differ in more than case, so folding the case cannot turn
/// one behaviour into the other. S3 applies the behaviour its own documentation names however a
/// client cases it, where refusing the cased spelling answers `InvalidRequest` for a documented
/// value.
///
/// `x-amz-sdk-checksum-algorithm` names WHICH DIGEST of the request payload the client computed
/// ("indicates the algorithm used to create the checksum for the object",
/// `PutObjectRequest$ChecksumAlgorithm`), and the ten spellings that member publishes differ in
/// more than case, so folding the case cannot turn one algorithm into another. S3 computes the
/// digest the client named however the client cased it, where refusing the cased spelling
/// answers `InvalidRequest` for a request AWS serves (recorded behaviour).
///
/// `x-amz-create-session-mode` names which MODE a session is established in ("specifies the mode
/// of the session that will be created, either `ReadWrite` or `ReadOnly`",
/// `CreateSessionRequest$SessionMode`), and the two spellings that member publishes differ in
/// more than case, so folding the case cannot turn one mode into the other. S3 establishes the
/// session in the mode the client named however it cased it (recorded behaviour), where refusing
/// the cased spelling answers `InvalidRequest` for a request AWS serves — and a value that is no
/// mode at all is still refused, because only the CASE is folded here.
///
/// `x-amz-checksum-type` names which of two COMPOSITIONS the checksum of a multipart object is
/// ("determines how part-level checksums are combined to create an object-level checksum",
/// `CreateMultipartUploadRequest$ChecksumType`), and the two spellings that member publishes
/// differ in more than case, so folding the case cannot turn one composition into the other. S3
/// settles the composition the client named however it cased it (recorded behaviour: an initiation
/// whose `x-amz-checksum-type` arrives lower case is served 200 and reports the composition it
/// named), where refusing the cased spelling answers `InvalidRequest` for a request AWS serves —
/// and a value naming NEITHER composition is still refused, because only the CASE is folded here.
///
/// NOT its sibling `x-amz-checksum-algorithm`, the algorithm a copy or an initiation asks S3 to
/// COMPUTE a checksum under: no recorded response shows how S3 reads a cased value there, so that
/// header keeps the reading the model's own value set gives it.
///
/// No other value is accepted either way: a mode the model does not list is still refused,
/// because only the CASE is folded here.
///
/// Source: the permitted spellings are the GENERATED value sets the model's own enums produced
/// ([`crate::ops::types::CHECKSUM_MODE_VALUES`], `["ENABLED"]`,
/// [`crate::ops::types::TRANSITION_DEFAULT_MINIMUM_OBJECT_SIZE_VALUES`],
/// [`crate::ops::types::CHECKSUM_ALGORITHM_VALUES`],
/// [`crate::ops::types::SESSION_MODE_VALUES`] and
/// [`crate::ops::types::CHECKSUM_TYPE_VALUES`]), so a value an enum gains cannot drift from
/// this fold; each header name is the `@httpHeader` the operations that bind the member carry
/// (`GetObject`, `HeadObject` and `GetObjectAnnotation` for the first,
/// `PutBucketLifecycleConfiguration` for the second, every operation the model marks
/// `httpChecksum {requestAlgorithmMember: ChecksumAlgorithm}` for the third, `CreateSession`
/// for the fourth, and `CreateMultipartUpload` and `CompleteMultipartUpload` for the last), and
/// the fold below is applied only where the operation's own input binds it.
const MODE_HEADER_VALUES: &[(&str, &[&str])] = &[
    (
        CHECKSUM_MODE_HEADER,
        crate::ops::types::CHECKSUM_MODE_VALUES,
    ),
    (
        "x-amz-transition-default-minimum-object-size",
        crate::ops::types::TRANSITION_DEFAULT_MINIMUM_OBJECT_SIZE_VALUES,
    ),
    (
        crate::service::request_checksum::SDK_CHECKSUM_ALGORITHM_HEADER,
        crate::ops::types::CHECKSUM_ALGORITHM_VALUES,
    ),
    (
        crate::state::SESSION_MODE_HEADER,
        crate::ops::types::SESSION_MODE_VALUES,
    ),
    (
        CHECKSUM_TYPE_HEADER,
        crate::ops::types::CHECKSUM_TYPE_VALUES,
    ),
];

/// The header a read asks for the checksum the object was STORED with in: the `@httpHeader`
/// every operation that binds `ChecksumMode` carries it on
/// (`smithy_query(query="operation",operation="GetObject,HeadObject,GetObjectAnnotation,GetPart")`
/// reports `ChecksumMode: {httpHeader: "x-amz-checksum-mode"}` on each).
pub(crate) const CHECKSUM_MODE_HEADER: &str = "x-amz-checksum-mode";

/// `request`'s headers with every [`MODE_HEADER_VALUES`] value the request spells in another
/// case folded to the model's spelling — or `None` when there is nothing to fold, which is
/// every request that spells them as the model does and every operation whose input binds no
/// such header.
///
/// Driven off `input_schema`: the fold applies to a header the operation being served really
/// binds, so a header of that name on an operation that binds no such member is left exactly
/// as it arrived.
fn mode_headers_folded(request: &Request, input_schema: &Schema) -> Option<Vec<(String, String)>> {
    let bound = |name: &str| {
        input_schema.members().iter().any(|member| {
            member
                .http_header()
                .is_some_and(|header| header.value().eq_ignore_ascii_case(name))
        })
    };
    let mut headers = request_headers(request);
    let mut changed = false;
    for (name, value) in &mut headers {
        if !bound(name) {
            continue;
        }
        if let Some(modelled) = folded_mode_value(name, value) {
            *value = modelled.to_string();
            changed = true;
        }
    }
    changed.then_some(headers)
}

/// The spelling [`MODE_HEADER_VALUES`] gives the value `value` of the header `name`, when the
/// request spells that value in ANOTHER case — `None` for a value spelled as the model spells
/// it, a value naming none of the published ones, and a header the fold does not cover.
///
/// The one reading of a cased mode value, so the fold applied to the headers the codec is
/// handed ([`mode_headers_folded`]) and the judgement a HANDLER makes of the same header
/// ([`unpublished_header_violation`]) cannot disagree about which values a request may carry.
pub(crate) fn folded_mode_value(name: &str, value: &str) -> Option<&'static str> {
    MODE_HEADER_VALUES
        .iter()
        .filter(|(header, _)| header.eq_ignore_ascii_case(name))
        .flat_map(|(_, modelled)| modelled.iter())
        .find(|modelled| **modelled != value && modelled.eq_ignore_ascii_case(value))
        .copied()
}

/// The INPUT member `input_schema` binds to the request header `name`, or `None` for a
/// header this operation binds nothing from.
///
/// One lookup for every header rule below, so each is applied to a header the operation
/// being served really binds — a header of that name on an operation that binds no such
/// member is left exactly as it arrived.
fn header_member<'s>(input_schema: &'s Schema, name: &str) -> Option<&'s Schema> {
    input_schema
        .members()
        .iter()
        .find(|member| {
            member
                .http_header()
                .is_some_and(|header| header.value().eq_ignore_ascii_case(name))
        })
        .copied()
}

/// The value set `member` publishes, for a member the model constrains to one.
///
/// Read off the member's own trait map the way the validating walk reads it, so the set this
/// module judges a header by is the very set the boundary would refuse it against — there is
/// no second copy of it here.
fn permitted_values(member: &Schema) -> Option<&'static [&'static str]> {
    let published = member.traits()?.get(&EnumTrait::TRAIT_ID)?;
    Some(published.as_any().downcast_ref::<EnumTrait>()?.values)
}

/// The TIMESTAMP format the framework's binding deserializer reads a value bound to a
/// request header with: the one the member's own `@timestampFormat` names, and `date-time`
/// for a member that names none.
///
/// Mirrors that reader exactly, because the rule below is about the values it would REFUSE:
/// what this returns is the format the value has to be in by the time the codec sees it.
fn bound_timestamp_format(member: &Schema) -> ::aws_smithy_types::date_time::Format {
    match member.timestamp_format().map(|format| format.format()) {
        Some(::aws_smithy_schema::traits::TimestampFormat::EpochSeconds) => {
            ::aws_smithy_types::date_time::Format::EpochSeconds
        }
        Some(::aws_smithy_schema::traits::TimestampFormat::HttpDate) => {
            ::aws_smithy_types::date_time::Format::HttpDate
        }
        Some(::aws_smithy_schema::traits::TimestampFormat::DateTime) | None => {
            ::aws_smithy_types::date_time::Format::DateTime
        }
    }
}

/// `value` re-spelled in `format`, for a request header that carries an HTTP-date — or
/// `None` when it is already a value that format reads, and when it is no HTTP-date either.
///
/// "An HTTP-date value represents time as an instance of Coordinated Universal Time (UTC)"
/// and is the `IMF-fixdate` of RFC 9110, which is the format Smithy's HTTP bindings give a
/// `timestamp` bound to a HEADER: every conditional header an SDK sends
/// (`If-Unmodified-Since` and the `x-amz-copy-source-if-*` dates among them) is spelled that
/// way, and the model's own members carry no `@timestampFormat` to say otherwise. Read
/// through the ISO 8601 `date-time` parser instead, such a header is not a date at all and
/// the whole request is refused for it — so a conditional read can never be evaluated.
///
/// The instant is what is preserved: the HTTP date is parsed and written back in the format
/// the codec reads, which is the same instant to the second the header carries. A value that
/// format already reads is left alone, so a member whose own format IS `http-date`, and a
/// client that sends the format the member declares, are untouched.
fn as_bound_timestamp(value: &str, format: ::aws_smithy_types::date_time::Format) -> Option<String> {
    if DateTime::from_str(value, format).is_ok() {
        return None;
    }
    let instant =
        DateTime::from_str(value, ::aws_smithy_types::date_time::Format::HttpDate).ok()?;
    instant.fmt(format).ok()
}

/// The request headers whose value the OPERATION judges rather than the boundary, each
/// WITHHELD from the codec when it is outside the value set the model publishes for it.
///
/// `x-amz-acl`, `x-amz-object-ownership`, `x-amz-storage-class` and
/// `x-amz-bucket-namespace` are the four. A value
/// outside the published set is refused by S3 with its own envelope — the `<ArgumentName>` /
/// `<ArgumentValue>` pair naming the header and the value as sent, beside a sentence that is
/// empty for the first ([`crate::scaffolded::Scaffolded::invalid_canned_acl`]) and names the
/// header for the second ([`crate::state::invalid_header_message`]), the
/// `InvalidStorageClass` document naming the class asked for for the third
/// ([`crate::service::object_write::invalid_storage_class`]), and the
/// `InvalidNamespaceHeader` document listing the namespaces a create may ask for for the
/// fourth ([`crate::state::invalid_namespace_header_message`]) — and an envelope with members
/// of its own is something only a handler can answer: the boundary's refusal carries the
/// constraint clause the validating walk wrote, which names the Smithy member path and the
/// model's value list instead.
///
/// So the value is kept from the codec, exactly as a website document the owning operation
/// is the one to refuse is ([`crate::state::website_document_rejection`]), and every
/// operation that binds the header answers the refusal itself from the request's own
/// headers ([`rejected_canned_acl`], [`rejected_object_ownership`],
/// [`rejected_storage_class`], [`rejected_bucket_namespace`]). The set is still enforced, in
/// that one place: nothing outside it is ever stored.
///
/// `x-amz-checksum-mode` is the fifth, and it is here for a different half of the same
/// reason: what S3 answers a mode it cannot read is decided by the REQUEST'S METHOD, which the
/// boundary's one rendering of a refused value cannot express. A read answers the sentence S3
/// publishes for a checksum header whose value it cannot use
/// ([`crate::state::invalid_header_value_message`]), while a metadata read answers a status
/// and nothing else, because its response carries no error document at all
/// ([`METADATA_REQUEST_REFUSAL_STATUS`] states which status and why) — so the two are answered
/// by the operations that know which they are ([`rejected_checksum_mode`]).
const HEADERS_JUDGED_BY_THE_HANDLER: [&str; 5] = [
    crate::state::CANNED_ACL_ARGUMENT,
    crate::state::OBJECT_OWNERSHIP_ARGUMENT,
    crate::service::object_write::STORAGE_CLASS_HEADER,
    crate::state::BUCKET_NAMESPACE_ARGUMENT,
    CHECKSUM_MODE_HEADER,
];

/// The request headers that carry an ACKNOWLEDGEMENT rather than an instruction, each
/// WITHHELD from the codec when its value is outside the value set the model publishes for
/// it.
///
/// `x-amz-request-payer` is the one. It "confirms that the requester knows that they will be
/// charged for the request", and "bucket owners need not specify this parameter in their
/// requests" (`RequestPayer`): the header selects no behaviour of the operation, so a value
/// outside the published set names nothing S3 would have to carry out, and S3 serves the call
/// — refusing it would turn a misspelled confirmation into a failed call, and on a cleanup
/// path such as `AbortMultipartUpload` leave the upload and its parts behind for good.
///
/// Withheld rather than folded onto a published value, because the member states nothing
/// worth recovering: every operation that binds it answers the same way whether it was sent
/// or not, which is also why no `x-amz-request-charged` is reported for it (the one account
/// this emulator serves owns every bucket in it, so the requester is the owner and the owner
/// is never charged).
///
/// One operation does refuse such a value, which is the other half of why it is withheld here
/// rather than refused by the boundary: the PART-SCOPED read judges every enumerated header of
/// its own request itself, this one beside `x-amz-checksum-mode`
/// ([`rejected_request_payer`], read by `crate::ops::get_part`) — recorded behaviour of that
/// one read. A withheld value binds no member, so only the request's own headers can say what
/// was sent.
const ACKNOWLEDGEMENT_HEADERS: [&str; 1] = [REQUEST_PAYER_HEADER];

/// The request header naming the algorithm of a REQUEST-PAYLOAD checksum, WITHHELD from the
/// codec when its value is outside the value set the model publishes for it, because the
/// service seam ahead of every handler judges that value itself.
///
/// `x-amz-sdk-checksum-algorithm` is the one: the header every operation the model marks
/// `httpChecksum {requestAlgorithmMember: ChecksumAlgorithm}` binds that member from
/// ([`crate::service::request_checksum::REQUEST_CHECKSUM_OPERATIONS`] catalogues them). The
/// member is an enum, so a value outside it names no algorithm a checksum of the payload
/// could be computed under, and such a request is refused with S3's own code and sentence
/// before any state is touched on every operation that judges that value
/// ([`crate::state::IntegrityRejection::UnpublishedChecksumAlgorithm`], raised where the
/// whole request is in hand, `crate::service::request_checksum`) — the reason the value is
/// withheld here rather than left for the codec to answer with its generic
/// enum-constraint error, exactly as the headers the OPERATION judges are
/// ([`HEADERS_JUDGED_BY_THE_HANDLER`]). It is withheld whichever operation the request
/// addressed, because an operation that judges the value NOT AT ALL
/// (`crate::service::request_checksum::HINT_UNJUDGED_OPERATIONS`) serves the request with the
/// member unset, which is what ignoring the hint amounts to: the digest the request carried is
/// what such a call is judged by.
///
/// NOT the `x-amz-checksum-algorithm` the copy and the multipart initiation bind: that member
/// names the algorithm S3 is to COMPUTE and store for the OBJECT, a parameter of the
/// operation, which the operation itself judges ([`HEADERS_JUDGED_IN_THE_WRITE_ORDER`]).
const REQUEST_CHECKSUM_ALGORITHM_HEADERS: [&str; 1] =
    [crate::service::request_checksum::SDK_CHECKSUM_ALGORITHM_HEADER];

/// The request header naming the algorithm an OBJECT's own checksum is to be computed and
/// stored under, and the three that follow it, WITHHELD from the codec when the value is
/// outside the value set the model publishes for it, because the OPERATION judges that value
/// itself — not for a WORDING of its own, but for its PLACE in the order a write judges its
/// request headers in (`crate::service::object_write`'s own header states that order).
///
/// Each of them is refused with the code and the sentence [`super::published_refusal`] words
/// such a value with, which is the boundary's own table — the handler answers THE SAME
/// envelope, built from that table through
/// [`super::withheld_header_refusal`], so nothing is worded twice and only
/// the moment the refusal is made differs:
///
/// * `x-amz-checksum-algorithm` and `x-amz-checksum-type` — the algorithm `CopyObject` and
///   `CreateMultipartUpload` ask S3 to compute an object's checksum under and the type
///   `CreateMultipartUpload` and `CompleteMultipartUpload` ask it to be composed as
///   (`smithy_query(query="operation",operation="CopyObject,CreateMultipartUpload,CompleteMultipartUpload")`
///   reports the bindings);
/// * `x-amz-metadata-directive`, `x-amz-tagging-directive` and
///   `x-amz-object-annotation-directive` — the three directives a `CopyObject` states about
///   what it carries over from the source;
/// * `x-amz-server-side-encryption` — the method `PutObject`, `CopyObject`,
///   `CreateMultipartUpload` and `CreateSession` ask the object to be protected under:
///   "unrecognized or unsupported values won't write a destination object and will receive a
///   400 Bad Request response" (`CopyObjectRequest$ServerSideEncryption`);
/// * `x-amz-object-lock-mode`, `x-amz-object-lock-legal-hold` and
///   `x-amz-object-lock-event-hold` — the lock the three object writes ask the version they
///   store to be stored with, which is the LAST argument of a write S3 judges.
///
/// NOT the `x-amz-sdk-checksum-algorithm` of the request-checksum writes: that value is the
/// CLIENT's choice of which checksum to compute rather than a parameter of the operation, and
/// it is withheld for a reason of its own ([`REQUEST_CHECKSUM_ALGORITHM_HEADERS`]).
const HEADERS_JUDGED_IN_THE_WRITE_ORDER: [&str; 9] = [
    OBJECT_CHECKSUM_ALGORITHM_HEADER,
    CHECKSUM_TYPE_HEADER,
    super::METADATA_DIRECTIVE_HEADER,
    super::TAGGING_DIRECTIVE_HEADER,
    super::ANNOTATION_DIRECTIVE_HEADER,
    crate::state::SERVER_SIDE_ENCRYPTION_HEADER,
    crate::state::OBJECT_LOCK_MODE_HEADER,
    OBJECT_LOCK_LEGAL_HOLD_HEADER,
    OBJECT_LOCK_EVENT_HOLD_HEADER,
];

/// The header the algorithm an OBJECT's checksum is computed under arrives on — see
/// [`HEADERS_JUDGED_IN_THE_WRITE_ORDER`].
pub(crate) const OBJECT_CHECKSUM_ALGORITHM_HEADER: &str = "x-amz-checksum-algorithm";

/// The header the TYPE that checksum is composed as arrives on
/// (`smithy_query(query="operation",operation="CreateMultipartUpload")` reports
/// `ChecksumType: {httpHeader: "x-amz-checksum-type"}`).
pub(crate) const CHECKSUM_TYPE_HEADER: &str = "x-amz-checksum-type";

/// The header a write asks for a LEGAL HOLD on the version it stores in
/// (`smithy_query(query="operation",operation="PutObject")` reports
/// `ObjectLockLegalHoldStatus: {httpHeader: "x-amz-object-lock-legal-hold"}`).
pub(crate) const OBJECT_LOCK_LEGAL_HOLD_HEADER: &str = "x-amz-object-lock-legal-hold";

/// The header a write asks for an EVENT HOLD on it in
/// (`smithy_query(query="operation",operation="PutObject")` reports
/// `ObjectLockEventHold: {httpHeader: "x-amz-object-lock-event-hold"}`).
pub(crate) const OBJECT_LOCK_EVENT_HOLD_HEADER: &str = "x-amz-object-lock-event-hold";

/// The [`Violation`] the validating walk would have recorded for the value `parts` carried in
/// `header`, or `None` for a value the operation's own member publishes, a header the request
/// did not send, and a header `input_schema` binds no value-bounded member from.
///
/// The one place a WITHHELD header value is turned back into the fact the boundary would have
/// reported ([`HEADERS_JUDGED_IN_THE_WRITE_ORDER`] is what withholds it), so the refusal a
/// handler answers it with is worded by the boundary's own table rather than by a second copy
/// of it (`crate::service::withheld_header_refusal` is what words it).
///
/// A value a MODE-valued header states in another case NAMES a published value
/// ([`folded_mode_value`], the fold the codec's own headers go through), so it is no violation:
/// the request stated that value, however it cased it.
pub(crate) fn unpublished_header_violation(
    parts: &::http::request::Parts,
    input_schema: &Schema,
    header: &str,
) -> Option<Violation> {
    let value = parts
        .headers
        .get(header)
        .and_then(|value| value.to_str().ok())?;
    let member = header_member(input_schema, header)?;
    let permitted = permitted_values(member)?;
    if permitted.contains(&value) || folded_mode_value(header, value).is_some() {
        return None;
    }
    Some(Violation {
        path: path::member(member.member_name()?),
        kind: ViolationKind::EnumValue(permitted.iter().map(|value| value.to_string()).collect()),
        value: Some(value.to_string()),
        sensitive: false,
    })
}

/// The header a requester confirms it accepts the charges for the request in — the
/// `@httpHeader` every operation that binds `RequestPayer` carries it on
/// (`smithy_query(query="operation",operation="AbortMultipartUpload,HeadObject,GetObject")`
/// reports `RequestPayer: {httpHeader: "x-amz-request-payer"}`).
pub(crate) const REQUEST_PAYER_HEADER: &str = "x-amz-request-payer";

/// The `x-amz-acl` value `parts` carried that is outside the set this operation accepts, or
/// `None` for a request carrying an accepted value or no such header at all.
///
/// The judgement the boundary would have made, made where the refusal can carry S3's own
/// envelope — see [`HEADERS_JUDGED_BY_THE_HANDLER`], which is what withholds the value from
/// the codec, and note that the set comes from the operation's OWN member
/// ([`accepted_header_value`]), so a bucket's canned ACLs and an object's are each judged
/// against their own values.
pub(crate) fn rejected_canned_acl<'p>(
    parts: &'p ::http::request::Parts,
    input_schema: &Schema,
) -> Option<&'p str> {
    let value = parts
        .headers
        .get(crate::state::CANNED_ACL_ARGUMENT)
        .and_then(|value| value.to_str().ok())?;
    let member = header_member(input_schema, crate::state::CANNED_ACL_ARGUMENT)?;
    (!accepted_header_value(
        crate::state::CANNED_ACL_ARGUMENT,
        member,
        value,
    ))
    .then_some(value)
}

/// Whether `value` is one the header `name` of this operation accepts: a value the
/// member's own enum publishes, plus — for a BUCKET's `x-amz-acl` — the canned ACL the
/// published *Canned ACL* table lists for a bucket and the enum omits
/// ([`crate::state::is_bucket_canned_acl`]).
///
/// The ONE reading of an accepted value for the headers the OPERATION judges, so the
/// refusal of an unaccepted value ([`rejected_canned_acl`]) and the handing of an accepted
/// one the codec did not bind ([`withheld_canned_acl`]) never disagree about which values a
/// request may carry. A member whose target publishes no value set bounds nothing here, so
/// every value of it is accepted.
fn accepted_header_value(name: &str, member: &Schema, value: &str) -> bool {
    let Some(permitted) = permitted_values(member) else {
        return true;
    };
    if permitted.contains(&value) {
        return true;
    }
    // The bucket canned ACLs are the set `BucketCannedACL` publishes and the table's own
    // bucket row the enum leaves out; an OBJECT's `x-amz-acl`, whose member publishes the
    // object rows, accepts only what that member publishes. WHICH of the two sets the member
    // publishes is read as a set, because the order a schema lists its values in is the
    // model's, not this module's.
    name.eq_ignore_ascii_case(crate::state::CANNED_ACL_ARGUMENT)
        && permitted.len() == crate::state::BUCKET_CANNED_A_C_L_VALUES.len()
        && crate::state::BUCKET_CANNED_A_C_L_VALUES
            .iter()
            .all(|published| permitted.contains(published))
        && crate::state::is_bucket_canned_acl(value)
}

/// The `x-amz-acl` value this request carries that the CODEC did not bind, and the operation
/// accepts: the canned ACL the published table lists for a BUCKET that `BucketCannedACL`
/// omits ([`crate::state::LOG_DELIVERY_WRITE_ACL`]).
///
/// A value outside the member's own enum is withheld from the codec
/// ([`HEADERS_JUDGED_BY_THE_HANDLER`]) and the validating walk never sees it, which is what
/// lets the operation answer for it — so an operation that accepts a value the enum does not
/// publish puts it back on the member it belongs to and goes on reading its input as the
/// framework filled it. `None` for a request whose header the codec DID bind, for one
/// carrying no such header, and for an operation that accepts only what its member publishes.
pub(crate) fn withheld_canned_acl<'p>(
    parts: &'p ::http::request::Parts,
    input_schema: &Schema,
) -> Option<&'p str> {
    let value = parts
        .headers
        .get(crate::state::CANNED_ACL_ARGUMENT)
        .and_then(|value| value.to_str().ok())?;
    let member = header_member(input_schema, crate::state::CANNED_ACL_ARGUMENT)?;
    let withheld = permitted_values(member).is_some_and(|permitted| !permitted.contains(&value));
    (withheld && accepted_header_value(crate::state::CANNED_ACL_ARGUMENT, member, value))
        .then_some(value)
}

/// The `x-amz-object-ownership` value `parts` carried that is outside the set
/// `input_schema`'s own `ObjectOwnership` member publishes, or `None` for a request carrying
/// a published value or no such header at all.
///
/// The judgement the boundary would have made, made where the refusal can carry S3's own
/// envelope — see [`HEADERS_JUDGED_BY_THE_HANDLER`], which is what withholds the value from
/// the codec, and [`rejected_canned_acl`], the same reading for the other header judged that
/// way. The set comes from the operation's OWN member, so nothing outside it is ever stored.
pub(crate) fn rejected_object_ownership<'p>(
    parts: &'p ::http::request::Parts,
    input_schema: &Schema,
) -> Option<&'p str> {
    let value = parts
        .headers
        .get(crate::state::OBJECT_OWNERSHIP_ARGUMENT)
        .and_then(|value| value.to_str().ok())?;
    let permitted = permitted_values(header_member(
        input_schema,
        crate::state::OBJECT_OWNERSHIP_ARGUMENT,
    )?)?;
    (!permitted.contains(&value)).then_some(value)
}

/// The `x-amz-storage-class` value `parts` carried that is outside the set `input_schema`'s
/// own `StorageClass` member publishes, or `None` for a request carrying a published value or
/// no such header at all.
///
/// The judgement the boundary would have made, made where the refusal can carry S3's own
/// envelope — see [`HEADERS_JUDGED_BY_THE_HANDLER`], which is what withholds the value from
/// the codec, and [`rejected_canned_acl`], the same reading for another header judged that
/// way. The envelope itself is the object-write path's
/// ([`crate::service::object_write::rejected_storage_class`], which is what a handler calls).
pub(crate) fn rejected_storage_class<'p>(
    parts: &'p ::http::request::Parts,
    input_schema: &Schema,
) -> Option<&'p str> {
    let value = parts
        .headers
        .get(crate::service::object_write::STORAGE_CLASS_HEADER)
        .and_then(|value| value.to_str().ok())?;
    let permitted = permitted_values(header_member(
        input_schema,
        crate::service::object_write::STORAGE_CLASS_HEADER,
    )?)?;
    (!permitted.contains(&value)).then_some(value)
}

/// The `x-amz-bucket-namespace` value `parts` carried that is outside the set
/// `input_schema`'s own `BucketNamespace` member publishes, or `None` for a request carrying a
/// published value or no such header at all.
///
/// The judgement the boundary would have made, made where the refusal can carry S3's own
/// envelope — see [`HEADERS_JUDGED_BY_THE_HANDLER`], which is what withholds the value from
/// the codec, and [`rejected_canned_acl`], the same reading for another header judged that
/// way. The envelope is the one S3 publishes for THIS header: the `InvalidNamespaceHeader`
/// refusal, whose sentence names the header, echoes the value as sent and lists the
/// namespaces a create may ask for (`crate::ops::create_bucket`).
pub(crate) fn rejected_bucket_namespace<'p>(
    parts: &'p ::http::request::Parts,
    input_schema: &Schema,
) -> Option<&'p str> {
    let value = parts
        .headers
        .get(crate::state::BUCKET_NAMESPACE_ARGUMENT)
        .and_then(|value| value.to_str().ok())?;
    let permitted = permitted_values(header_member(
        input_schema,
        crate::state::BUCKET_NAMESPACE_ARGUMENT,
    )?)?;
    (!permitted.contains(&value)).then_some(value)
}

/// The `x-amz-checksum-mode` value `parts` carried that names no mode `input_schema`'s own
/// `ChecksumMode` member publishes, or `None` for a request naming a published mode — in any
/// case ([`MODE_HEADER_VALUES`]: the value is the NAME OF A MODE, which S3 reads
/// case-insensitively) — or carrying no such header at all.
///
/// The judgement the boundary would have made, made where the refusal can be answered by the
/// operation that knows WHICH KIND of read it is — see [`HEADERS_JUDGED_BY_THE_HANDLER`],
/// which is what withholds the value from the codec, and [`rejected_canned_acl`], the same
/// reading for another header judged that way. The case is folded exactly as the fold that
/// decides whether the value reaches the codec at all folds it, so the value this reports
/// refused is the value that was withheld and no other.
pub(crate) fn rejected_checksum_mode<'p>(
    parts: &'p ::http::request::Parts,
    input_schema: &Schema,
) -> Option<&'p str> {
    let value = parts
        .headers
        .get(CHECKSUM_MODE_HEADER)
        .and_then(|value| value.to_str().ok())?;
    let permitted = permitted_values(header_member(input_schema, CHECKSUM_MODE_HEADER)?)?;
    (!permitted
        .iter()
        .any(|mode| mode.eq_ignore_ascii_case(value)))
    .then_some(value)
}

/// The `x-amz-request-payer` value `parts` carried that names no confirmation
/// `input_schema`'s own `RequestPayer` member publishes, or `None` for a request naming a
/// published one, carrying the header with no value at all — which names nothing, exactly as
/// the fold that decides what reaches the codec reads it
/// ([`states_no_value_of_its_member`]) — or carrying no such header.
///
/// The judgement the boundary would have made, made where the refusal can be answered by the
/// operation that knows whether it refuses such a value at all: the confirmation is WITHHELD
/// from the codec whatever the operation ([`ACKNOWLEDGEMENT_HEADERS`]), so an operation that
/// serves the call regardless sees the member unset and one that refuses the value reads it
/// here, from the request's own headers. The set comes from the operation's OWN member and is
/// matched exactly, as the withholding matches it, so the value this reports refused is the
/// value that was withheld and no other.
pub(crate) fn rejected_request_payer<'p>(
    parts: &'p ::http::request::Parts,
    input_schema: &Schema,
) -> Option<&'p str> {
    let value = parts
        .headers
        .get(REQUEST_PAYER_HEADER)
        .and_then(|value| value.to_str().ok())?;
    let member = header_member(input_schema, REQUEST_PAYER_HEADER)?;
    if states_no_value_of_its_member(REQUEST_PAYER_HEADER, member, value) {
        return None;
    }
    let permitted = permitted_values(member)?;
    (!permitted.contains(&value)).then_some(value)
}

/// The request headers whose value the OPERATION judges when the member's own TYPE cannot READ
/// it — each WITHHELD from the codec in that case, exactly as a value outside a published value
/// set is ([`HEADERS_JUDGED_BY_THE_HANDLER`]).
///
/// The two conditional members S3 serves for DIRECTORY buckets alone are the ones
/// (`DeleteObjectRequest$IfMatchSize` and `$IfMatchLastModifiedTime`, "only supported for
/// directory buckets"): what S3 answers a request carrying one against a general purpose bucket
/// is the 501 naming that header, whatever its value says — the header asks for functionality
/// that endpoint does not implement, so a value the codec cannot read must not turn that answer
/// into a report about Rust types. The operation reads which one the request carried off the
/// request's own headers ([`unreadable_bound_header`] and `crate::ops::delete_object`), because
/// a withheld value binds no member to tell it by.
///
/// A header bound to a BOOLEAN member is not listed: EVERY one of them is judged this way
/// ([`unreadable_header_value`] reads the type, not a catalog), because the two lexical forms
/// are all such a member can hold and S3 publishes one refusal for every header that holds
/// neither ([`crate::scaffolded::Scaffolded::invalid_boolean_header`]).
///
/// The SIZE a completion declares the assembled object with is the third
/// (`CompleteMultipartUploadRequest$MpuObjectSize`, "the expected total object size of the
/// multipart upload request"): text that is no count at all is a header S3 refuses by naming
/// it and the text it carried ([`crate::state::unreadable_size_header_message`]), where the
/// codec could only report that the text is not an `i64`.
/// The DATE an object write locks the version it stores until is the fourth
/// (`PutObjectRequest$ObjectLockRetainUntilDate`, a `date-time` timestamp): text that names no
/// instant is a header S3 refuses by naming it, the value it carried and the FORM such a date
/// has to be written in ([`crate::state::RETAIN_UNTIL_DATE_NOT_ISO_8601_MESSAGE`]), where the
/// codec could only report that the text is no RFC 3339 date-time. The three writes that bind
/// it read it off the request's own headers
/// (`crate::service::object_write::rejected_object_lock_header`), because a withheld value
/// binds no member to tell it by.
const HEADER_VALUES_READ_BY_THE_HANDLER: [&str; 4] = [
    crate::state::IF_MATCH_SIZE_CONDITION,
    crate::state::IF_MATCH_LAST_MODIFIED_TIME_CONDITION,
    crate::state::MP_OBJECT_SIZE_HEADER,
    crate::state::OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER,
];

/// Whether `name` is one of [`HEADER_VALUES_READ_BY_THE_HANDLER`].
fn read_by_the_handler(name: &str) -> bool {
    HEADER_VALUES_READ_BY_THE_HANDLER
        .iter()
        .any(|judged| judged.eq_ignore_ascii_case(name))
}

/// The request headers that BOUND A PAGE of a collection: the value is the most the answer may
/// carry, which is what makes a figure past the member's own type a bound the operation serves
/// at its own ceiling rather than a value it refuses (see
/// [`crate::state::states_a_page_bound_past_the_type`]).
///
/// One entry, the only page bound this service takes in a HEADER:
/// `GetObjectAttributes` reads "the maximum number of parts to return"
/// (`GetObjectAttributesRequest$MaxParts`) from `x-amz-max-parts`, where every other listing
/// of this service takes its own bound as a query parameter and judges the text itself
/// ([`QUERY_PARAMETERS_JUDGED_BY_THE_HANDLER`]).
const PAGE_BOUND_HEADERS: [&str; 1] = ["x-amz-max-parts"];

/// Whether `name` is one of [`PAGE_BOUND_HEADERS`].
fn bounds_a_page(name: &str) -> bool {
    PAGE_BOUND_HEADERS
        .iter()
        .any(|bound| bound.eq_ignore_ascii_case(name))
}

/// Whether the codec must not be handed the value `value` a request stated the header `name`
/// with, `member` being the input member that header binds: a value the member's own TYPE
/// cannot read at all.
///
/// Such a value is one the boundary can only report as a parse failure, in a sentence about
/// Rust types under a code no S3 client models, where S3 answers its own refusal of that
/// header — so it is withheld from the codec and the operation that binds the header answers
/// it ([`rejected_boolean_header`], [`unreadable_bound_header`]), exactly as a value the codec
/// CAN read but a published rule rejects is ([`HEADERS_JUDGED_BY_THE_HANDLER`]).
fn unreadable_header_value(member: &Schema, name: &str, value: &str) -> bool {
    match member.shape_type() {
        ShapeType::Boolean => !crate::state::states_a_boolean(value),
        ShapeType::Long => read_by_the_handler(name) && !crate::state::states_an_object_size(value),
        // A PAGE BOUND past what its member holds is not a value the request got wrong: it
        // asks for more than the operation pages at, which is the ceiling it answers under
        // ([`PAGE_BOUND_HEADERS`]), so the codec is not handed a figure it could only report
        // as a number that does not fit a Rust type and the operation serves the request at
        // that ceiling, exactly as it serves any larger bound.
        ShapeType::Integer => {
            bounds_a_page(name) && crate::state::states_a_page_bound_past_the_type(value)
        }
        _ => false,
    }
}

/// The header `parts` carried for a BOOLEAN member of `input_schema` whose value is neither of
/// the two forms a boolean takes — the header as the MODEL binds it — or `None` for a request
/// carrying a boolean in every one of them, and for an operation that binds none.
///
/// The judgement the boundary would have made, made where the refusal can carry S3's own
/// envelope: the `<ArgumentName>` naming the header, which only a handler's envelope can carry,
/// beside the sentence that states the two forms
/// ([`crate::scaffolded::Scaffolded::invalid_boolean_header`]). The value is withheld from the
/// codec ([`unreadable_header_value`]) through the same reading this asks
/// ([`crate::state::states_a_boolean`]), so the boundary that withholds a value and the handler
/// that refuses it cannot disagree about which values are readable.
///
/// Driven off the OPERATION's own input schema, so a header of that name on an operation that
/// binds no boolean member for it is left exactly as it arrived, and the headers judged are the
/// ones the model really declares as booleans. The model's own member order decides which of
/// several the refusal names, which is the order a request carrying more than one is reported
/// by.
pub(crate) fn rejected_boolean_header(
    parts: &::http::request::Parts,
    input_schema: &Schema,
) -> Option<String> {
    input_schema.members().iter().find_map(|member| {
        if !matches!(member.shape_type(), ShapeType::Boolean) {
            return None;
        }
        let header = member.http_header()?.value();
        if reads_a_boolean_as_an_ask(header) {
            return None;
        }
        let value = parts.headers.get(header).and_then(|sent| sent.to_str().ok())?;
        (!crate::state::states_a_boolean(value)).then(|| header.to_string())
    })
}

/// The request headers bound to a BOOLEAN member that only ASK S3 to do something for this one
/// request, whose value naming NEITHER state asks for nothing rather than refusing the call.
///
/// One entry. `x-amz-skip-destination-validation` asks a notification write to skip the check
/// S3 otherwise makes on the destinations the configuration names
/// (`smithy_query(query="operation",operation="PutBucketNotificationConfiguration")` reports
/// `SkipDestinationValidation: {httpHeader: "x-amz-skip-destination-validation",
/// type: boolean}`): recorded behaviour is that S3 stores the configuration and answers the
/// write whatever text the header carried, so text naming no state leaves the check made —
/// the reading the header's own absence has — where refusing it would leave a bucket AWS
/// configures unconfigured.
///
/// Every OTHER boolean header keeps the refusal that states the two forms a boolean takes
/// ([`crate::scaffolded::Scaffolded::invalid_boolean_header`]), recorded for the SSE bucket-key
/// header of the object writes: those values are SETTINGS the answer reports back, so a value
/// S3 cannot read is one the caller has to re-spell.
const BOOLEAN_HEADERS_READ_AS_AN_ASK: [&str; 1] = ["x-amz-skip-destination-validation"];

/// Whether `name` is one of [`BOOLEAN_HEADERS_READ_AS_AN_ASK`].
fn reads_a_boolean_as_an_ask(name: &str) -> bool {
    BOOLEAN_HEADERS_READ_AS_AN_ASK
        .iter()
        .any(|ask| ask.eq_ignore_ascii_case(name))
}

/// The header of [`HEADER_VALUES_READ_BY_THE_HANDLER`] `parts` carried with a value the member
/// `input_schema` binds it to cannot read — the header as the model binds it — or `None` for a
/// request whose values all read, and for an operation that binds none of those headers.
///
/// Read off the request's own headers for the reason the catalog states: a withheld value binds
/// no member, so this is the only place a request that stated one can be told from one that
/// stated nothing.
pub(crate) fn unreadable_bound_header(
    parts: &::http::request::Parts,
    input_schema: &Schema,
) -> Option<&'static str> {
    HEADER_VALUES_READ_BY_THE_HANDLER
        .into_iter()
        .find(|header| {
            let Some(member) = header_member(input_schema, header) else {
                return false;
            };
            parts
                .headers
                .get(*header)
                .and_then(|sent| sent.to_str().ok())
                .is_some_and(|value| unreadable_bound_value(member, header, value))
        })
}

/// Whether `value` is one the member `member` binds the header `name` to cannot read — the
/// reading [`unreadable_header_value`] makes for the types it withholds, plus the TIMESTAMP one
/// the header pass makes in its own branch (a value that is neither the format the codec reads
/// nor an HTTP-date is no instant at all).
fn unreadable_bound_value(member: &Schema, name: &str, value: &str) -> bool {
    if matches!(member.shape_type(), ShapeType::Timestamp) {
        let format = bound_timestamp_format(member);
        return DateTime::from_str(value, format).is_err()
            && as_bound_timestamp(value, format).is_none();
    }
    unreadable_header_value(member, name, value)
}

/// The value `parts` carried in `header` when the TIMESTAMP member that header binds cannot
/// read it as an instant at all — or `None` for a value it can read, for a request that sent
/// no such header, and for an operation binding no timestamp member from it.
///
/// The one place a WITHHELD timestamp header is recovered for the operation that answers S3's
/// own refusal of it ([`HEADER_VALUES_READ_BY_THE_HANDLER`] is what withholds it), through the
/// very reading that withheld it ([`unreadable_bound_value`]) — so the boundary that drops a
/// value and the handler that refuses it cannot disagree about which texts are instants.
pub(crate) fn unreadable_timestamp_header<'p>(
    parts: &'p ::http::request::Parts,
    input_schema: &Schema,
    header: &str,
) -> Option<&'p str> {
    let value = parts
        .headers
        .get(header)
        .and_then(|value| value.to_str().ok())?;
    let member = header_member(input_schema, header)?;
    if !matches!(member.shape_type(), ShapeType::Timestamp) {
        return None;
    }
    unreadable_bound_value(member, header, value).then_some(value)
}

/// The text `parts` carried in `header`, exactly as the request spelled it, or `None` for a
/// request that sent none.
///
/// What an `<ArgumentValue>` echoes for a value refused in a HEADER, the way
/// [`spelled_in_request`] is what it echoes for one refused inside a request DOCUMENT: the
/// parsed input has lost the caller's spelling — a timestamp parses to an instant, which can
/// be written several ways and is no longer the text that arrived — and a client matching the
/// envelope against what it sent reads that text.
pub(crate) fn header_as_sent(parts: &::http::request::Parts, header: &str) -> Option<String> {
    parts
        .headers
        .get(header)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

/// The `max-buckets` value `parts` carried that bounds no page of buckets, with the fault it
/// carries — or `None` for a request bounding one, and for an operation that binds no such
/// parameter.
///
/// The judgement the boundary would have made, made where the refusal can carry S3's own
/// envelope: the `<ArgumentName>` / `<ArgumentValue>` pair naming the parameter and the value
/// as sent, which only a handler's envelope can carry. A value that is no INTEGER the
/// boundary cannot word at all — its codec reports a parse failure, in a sentence about Rust
/// types — so such a value is withheld from the codec
/// ([`without_withheld_parameters`]) and the operation answers both faults, through the one
/// reading of them ([`crate::state::max_buckets_fault`]).
pub(crate) fn rejected_max_buckets(
    parts: &::http::request::Parts,
    input_schema: &Schema,
) -> Option<(String, crate::state::MaxBucketsFault)> {
    rejected_max_buckets_in(parts.uri.query().unwrap_or_default(), input_schema)
}

/// [`rejected_max_buckets`] over a request's QUERY STRING, which is what the protocol reads
/// it from on the way in (where a request is a runtime-API one rather than its parts).
fn rejected_max_buckets_in(
    query: &str,
    input_schema: &Schema,
) -> Option<(String, crate::state::MaxBucketsFault)> {
    let value = bound_query_value(query, input_schema, crate::state::MAX_BUCKETS_ARGUMENT)?;
    crate::state::max_buckets_fault(&value).map(|fault| (value, fault))
}

/// The `max-directory-buckets` value `parts` carried that bounds no page of directory buckets,
/// with the fault it carries — or `None` for a request bounding one, and for an operation that
/// binds no such parameter.
///
/// The page bound of the DIRECTORY-bucket listing, read the way the page bound of the general
/// purpose one is ([`rejected_max_buckets`]) and for the same reason: S3's refusal of it names
/// the parameter and echoes the value in members only a handler's envelope can carry, where the
/// boundary's own refusal of a value outside the member's published range words the constraint
/// clause the validating walk wrote. So the value is withheld from the codec
/// ([`without_withheld_parameters`]) and the operation answers both faults, through the one
/// reading of them ([`crate::state::max_directory_buckets_fault`]).
pub(crate) fn rejected_max_directory_buckets(
    parts: &::http::request::Parts,
    input_schema: &Schema,
) -> Option<(String, crate::state::IntegerArgumentFault)> {
    let value = bound_query_value(
        parts.uri.query().unwrap_or_default(),
        input_schema,
        crate::state::MAX_DIRECTORY_BUCKETS_ARGUMENT,
    )?;
    crate::state::max_directory_buckets_fault(&value).map(|fault| (value, fault))
}

/// The `max-keys` value `parts` carried that bounds no page of objects, with the fault it
/// carries — or `None` for a request bounding one, and for an operation that binds no such
/// parameter.
///
/// The page bound of the OBJECT listings, read the way the page bound of the bucket listing
/// is ([`rejected_max_buckets`]) and for the same reason: S3's refusal of it names the
/// parameter and echoes the value in members only a handler's envelope can carry, and a value
/// that is no integer of the member's type is one the boundary can only word as a parse
/// failure, so it is withheld from the codec ([`without_withheld_parameters`]).
pub(crate) fn rejected_max_keys(
    parts: &::http::request::Parts,
    input_schema: &Schema,
) -> Option<(String, crate::state::IntegerArgumentFault)> {
    let value = bound_query_value(
        parts.uri.query().unwrap_or_default(),
        input_schema,
        crate::state::MAX_KEYS_ARGUMENT,
    )?;
    crate::state::max_keys_fault(&value).map(|fault| (value, fault))
}

/// The `max-annotation-results` text `parts` carried that is no INTEGER at all, as the request
/// spelled it — or `None` for a request whose text is one, carrying none, and for an operation
/// that binds no such parameter.
///
/// The page bound of the ANNOTATION listing, read the way the page bounds above are and for the
/// same reason: S3's refusal of such text names the parameter and echoes it as sent in members
/// only a handler's envelope can carry, and text the codec cannot read as the member's type is
/// text it can only report as a parse failure, so it is withheld from the codec
/// ([`without_withheld_parameters`]) through the one reading of which text that is
/// ([`crate::state::withholds_max_annotation_results`]) — the same reading this asks, so the
/// boundary that withholds a value and the handler that refuses it cannot disagree about which
/// text is one. The parameter stated with NO text bounds no page and is served, which is why it
/// is withheld and NOT refused; an integer binds, and the range the member publishes is what
/// judges it.
pub(crate) fn rejected_max_annotation_results(
    parts: &::http::request::Parts,
    input_schema: &Schema,
) -> Option<String> {
    rejected_integer_argument(
        parts,
        input_schema,
        crate::state::MAX_ANNOTATION_RESULTS_ARGUMENT,
    )
}

/// The text `parts` stated the INTEGER ARGUMENT `argument` with that states no integer at all,
/// as the request spelled it — or `None` for a request whose text states one, for one carrying
/// none, for one stating the parameter with no text at all, and for an operation that binds no
/// such parameter.
///
/// The ONE reader every count and position this service takes as an integer argument is read
/// through, for the reason the page bounds above are read from the request's own query: S3's
/// refusal of such text names the parameter and echoes it as sent in members only a handler's
/// envelope can carry, and text the codec cannot read as the member's type is text it can only
/// report as a parse failure, so it is withheld from the codec
/// ([`QUERY_PARAMETERS_JUDGED_BY_THE_HANDLER`]) through the one reading of which text that is
/// ([`crate::state::withholds_integer_argument`]) — the same reading this asks, so the
/// boundary that withholds a value and the handler that refuses it cannot disagree. The
/// parameter stated with NO text bounds no page and names no position, so it is served, which
/// is why it is withheld and NOT refused; an integer binds, and the bounds the argument is
/// taken within are what the operation judges it by.
pub(crate) fn rejected_integer_argument(
    parts: &::http::request::Parts,
    input_schema: &Schema,
    argument: &str,
) -> Option<String> {
    let value = bound_query_value(parts.uri.query().unwrap_or_default(), input_schema, argument)?;
    (!value.is_empty() && crate::state::withholds_integer_argument(&value)).then_some(value)
}

/// The `bucket-region` value `parts` carried that names no AWS Region, or `None` for a
/// request naming one, carrying none, and for an operation that binds no such parameter.
///
/// Read from the request's own query rather than from the bound member for the same reason
/// the page bounds above are: the filter stated with an EMPTY value is a value the request
/// SENT, and S3's refusal of it echoes it in an `<ArgumentValue>` of its own, so what the
/// refusal names has to be the text the query carried.
pub(crate) fn rejected_bucket_region(
    parts: &::http::request::Parts,
    input_schema: &Schema,
) -> Option<String> {
    let value = bound_query_value(
        parts.uri.query().unwrap_or_default(),
        input_schema,
        crate::state::BUCKET_REGION_ARGUMENT,
    )?;
    (!crate::state::names_an_aws_region(&value)).then_some(value)
}

/// The request header a read binds the byte range it asks for from
/// (`smithy_query(query="operation",operation="GetObject")` reports
/// `Range: {httpHeader: "Range"}`), which is the other way one selects a span of the object
/// — see [`selects_both_range_and_part_number`].
const RANGE_HEADER: &str = "Range";

/// The `partNumber` value `parts` carried that addresses no part of any object, as the
/// request spelled it — or `None` for a request addressing one, carrying none, and for an
/// operation that binds no such parameter.
///
/// The judgement is made over the request's own QUERY TEXT, for the reason the page bounds
/// above are: S3's refusal of such a value names the parameter and echoes the value as sent in
/// members only a handler's envelope can carry, and a value that is no integer the codec
/// cannot word at all — its sentence is about Rust types — so that text is withheld from the
/// codec ([`without_withheld_parameters`]) and both faults are answered through the one
/// reading of them ([`crate::state::part_number_addresses_a_part`]).
pub(crate) fn rejected_part_number(
    parts: &::http::request::Parts,
    input_schema: &Schema,
) -> Option<String> {
    let value = bound_query_value(
        parts.uri.query().unwrap_or_default(),
        input_schema,
        crate::state::PART_NUMBER_ARGUMENT,
    )?;
    (!crate::state::part_number_addresses_a_part(&value)).then_some(value)
}

/// Whether `parts` selects a span of the object BOTH ways at once — a `Range` header beside a
/// `partNumber` query parameter — for an operation whose input binds both.
///
/// The `partNumber` is read from the query TEXT rather than from the bound member, so a
/// request stating it in a value the codec was not handed is still a request that stated it.
pub(crate) fn selects_both_range_and_part_number(
    parts: &::http::request::Parts,
    input_schema: &Schema,
) -> bool {
    let states_part_number = bound_query_value(
        parts.uri.query().unwrap_or_default(),
        input_schema,
        crate::state::PART_NUMBER_ARGUMENT,
    )
    .is_some();
    states_part_number
        && header_member(input_schema, RANGE_HEADER).is_some()
        && parts.headers.contains_key(RANGE_HEADER)
}

/// The header `header` `parts` carried for an operation whose input binds NO member to it —
/// the value as the request spelled it — or `None` for a request carrying none and for an
/// operation that really does take that header as input.
///
/// WHICH operations those are is the MODEL's answer: an object read binds `Range`
/// (`smithy_query(query="operation",operation="GetObject,HeadObject")` reports
/// `Range: {httpHeader: "Range"}`) and a part copy binds `x-amz-copy-source-range`
/// (`CopySourceRange` on `UploadPartCopy`), while a whole-object copy binds neither — so each
/// of those headers asks a copy for a byte range it has no form for. Read here, over the
/// request's own headers, because the codec drops a header no member binds — the copy would be
/// performed WHOLE under a destination the caller believes holds a slice — and because the
/// refusal echoes the value in its envelope (`crate::state::RANGE_IN_COPY_MESSAGE` and
/// [`crate::state::ILLEGAL_COPY_HEADER_MESSAGE`] are the sentences S3 words them with).
pub(crate) fn unbound_header(
    parts: &::http::request::Parts,
    input_schema: &Schema,
    header: &str,
) -> Option<String> {
    if header_member(input_schema, header).is_some() {
        return None;
    }
    parts
        .headers
        .get(header)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

/// Whether `parts` states a `partNumber` an operation that binds no member for it must refuse
/// — `false` for every operation whose input really does bind that query parameter, which are
/// the reads a part number selects a span of.
///
/// WHICH operations those are is the MODEL's answer, exactly as it is for [`unbound_header`]:
/// an object read binds `PartNumber` (`smithy_query(query="operation",operation="GetObject")`
/// reports `PartNumber: {httpQuery: "partNumber"}`) and judges the value it carried
/// ([`rejected_part_number`]), while `GetObjectAttributes` binds nothing to it.
///
/// For an operation that binds none, the parameter is read off the request's own QUERY TEXT: a
/// parameter no member binds never reaches the codec, so this is the only place a request that
/// states one can be told from one that does not. STATED is what counts, however its value is
/// spelled — with a value, with an empty value, or as a bare flag with no `=` at all: the
/// parameter is there, and no value of it is one such an operation can scope its answer to. The
/// NAME is compared exactly, because a query parameter's name is signed and matched verbatim,
/// so a differently-cased one is a parameter S3 knows nothing about.
pub(crate) fn unaccepted_part_number(
    parts: &::http::request::Parts,
    input_schema: &Schema,
) -> bool {
    if query_member(input_schema, crate::state::PART_NUMBER_ARGUMENT).is_some() {
        return false;
    }
    parts
        .uri
        .query()
        .unwrap_or_default()
        .split('&')
        .map(|pair| pair.split('=').next().unwrap_or(pair))
        .any(|name| super::sigv4::percent_decoded(name) == crate::state::PART_NUMBER_ARGUMENT)
}

/// The `response-`-prefixed query parameter `parts` carried that overrides no response header
/// — the parameter name as the request spelled it — or `None` for a request whose overrides
/// are all in the set.
///
/// WHICH overrides are in the set is the MODEL's answer: the operation's input binds one
/// member per overridable response header, each under its own `response-`-prefixed query
/// parameter, so a parameter under that prefix the input binds no member for names no
/// overridable header. Read here, over the request's own query, because the codec ignores a
/// parameter no member binds — the read would be served with the override silently dropped —
/// and because the refusal names the parameter in its sentence and in its envelope.
///
/// An operation that binds no such member at all (one with no overrides to ask for) is left
/// alone: the prefix means nothing on it.
pub(crate) fn unoverridable_response_header(
    parts: &::http::request::Parts,
    input_schema: &Schema,
) -> Option<(String, String)> {
    let query = parts.uri.query().unwrap_or_default();
    if !binds_a_response_header_override(input_schema) {
        return None;
    }
    query.split('&').find_map(|parameter| {
        let (name, value) = match parameter.split_once('=') {
            Some((name, value)) => (name, super::sigv4::percent_decoded(value)),
            None => (parameter, String::new()),
        };
        let name = super::sigv4::percent_decoded(name);
        let overrides_a_header = name.starts_with(crate::state::RESPONSE_HEADER_OVERRIDE_PREFIX);
        (overrides_a_header && query_member(input_schema, &name).is_none())
            .then_some((name, value))
    })
}

/// Whether `input_schema` binds any OVERRIDE of a response header at all — see
/// [`unoverridable_response_header`].
fn binds_a_response_header_override(input_schema: &Schema) -> bool {
    input_schema.members().iter().any(|member| {
        member.http_query().is_some_and(|query| {
            query
                .value()
                .starts_with(crate::state::RESPONSE_HEADER_OVERRIDE_PREFIX)
        })
    })
}

/// The `encoding-type` text `parts` carried, or `None` for a listing that carried none.
///
/// What a listing ECHOES in its `<EncodingType>`: S3 reads the value as a MODE NAME, so it
/// serves a listing that spells it in another case ([`MODE_QUERY_VALUES`] is the fold the
/// codec is given) and reports it back as the REQUEST spelled it — recorded behavior. The
/// bound member carries the model's spelling, which is what decides whether the key-name
/// elements are encoded; this is the text that says what was asked for.
///
/// A parameter STATED with no value names no encoding method, so the whole listing is refused
/// ([`crate::state::INVALID_ENCODING_METHOD_MESSAGE`]) and no answer of this is ever echoed:
/// the value reaches the codec like any other, which is what makes that refusal the boundary's.
pub(crate) fn encoding_type_as_sent(parts: &::http::request::Parts) -> Option<String> {
    super::sigv4::query_parameter(
        parts.uri.query().unwrap_or_default(),
        crate::state::ENCODING_TYPE_PARAMETER,
    )
}

/// The `response-expires` text `parts` carried, or `None` for a read that carried none and
/// for one that carried it with no value at all, which overrides nothing.
///
/// The one reading of that parameter: it is text the answer ECHOES rather than an instant
/// anything is computed from, so it never goes through the codec at all
/// ([`crate::state::withholds_response_expires`] is what keeps it from one).
pub(crate) fn response_expires_as_sent(parts: &::http::request::Parts) -> Option<String> {
    super::sigv4::query_parameter(
        parts.uri.query().unwrap_or_default(),
        crate::state::RESPONSE_EXPIRES_ARGUMENT,
    )
    .filter(|value| !value.is_empty())
}

/// The `If-Range` validator `parts` carried, or `None` for a read that carried none — and for
/// one that carried it empty, which states no validator at all.
///
/// No operation of this model binds a member to that header
/// (`smithy_query(query="operation",operation="GetObject")` lists `IfMatch`,
/// `IfNoneMatch`, `IfModifiedSince` and `IfUnmodifiedSince` and no `If-Range`), so the one
/// place it is read is here, off the request itself — and what it DECIDES is whether the
/// request's `Range` applies to the version the read resolved
/// ([`crate::state::range_applies`] carries that rule).
pub(crate) fn if_range_as_sent(parts: &::http::request::Parts) -> Option<String> {
    parts
        .headers
        .get(IF_RANGE_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
        .filter(|value| !value.trim().is_empty())
}

/// The header a conditional ranged read states its validator in (RFC 9110 §13.1.5).
const IF_RANGE_HEADER: &str = "if-range";

/// The value `query` states for the parameter `name`, for an operation whose input really
/// binds that parameter — `None` for one that binds nothing from it, so no reading is ever
/// made of a parameter another operation's query happens to carry under the same name.
///
/// The value is read the way the HTTP BINDING reads one ([`bound_query_spelling`]), because
/// that is the text the member would have been bound to: a parameter this layer judges is
/// judged in place of the codec, so the two have to read one query string one way or a value
/// the codec cannot read reaches it anyway.
fn bound_query_value(query: &str, input_schema: &Schema, name: &str) -> Option<String> {
    query_member(input_schema, name)?;
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(parameter, _)| bound_query_spelling(parameter) == name)
        .map(|(_, value)| bound_query_spelling(value))
}

/// `text` as the HTTP query binding reads it: percent-decoded, with `+` standing for the SPACE
/// it encodes.
///
/// A query component is `application/x-www-form-urlencoded`, where "the plus sign is
/// interpreted as a space" — which is how the framework's own query binding reads a name and a
/// value, so a parameter whose value this layer withholds from that binding has to be read the
/// same way: `+1` is the text ` 1`, which is no integer, and judging it as the two characters
/// `+1` would hand the codec a value it can only report as a parse failure of a Rust type.
/// The plus goes back to a space BEFORE the escapes are decoded, so `%2B` stays the plus it
/// encodes (the one reading `crate::state::url_decoded` makes of an encoded copy source).
fn bound_query_spelling(text: &str) -> String {
    match text.contains('+') {
        true => super::sigv4::percent_decoded(&text.replace('+', " ")),
        false => super::sigv4::percent_decoded(text),
    }
}

/// The INPUT member `input_schema` binds to the request query parameter `name`, or `None` for
/// a parameter this operation binds nothing from — the query half of [`header_member`].
fn query_member<'s>(input_schema: &'s Schema, name: &str) -> Option<&'s Schema> {
    input_schema
        .members()
        .iter()
        .find(|member| {
            member
                .http_query()
                .is_some_and(|query| query.value() == name)
        })
        .copied()
}

/// Whether the codec must not be handed the value a request stated a judged parameter with —
/// the reading [`QUERY_PARAMETERS_JUDGED_BY_THE_HANDLER`] pairs with each parameter's name.
type WithholdsValue = fn(&str) -> bool;

/// The request QUERY PARAMETERS whose value the OPERATION judges rather than the boundary,
/// each WITHHELD from the codec when its text is one the codec must not be handed.
///
/// Each is a SCALAR the model binds to a query parameter and whose text S3 answers for
/// itself: a page bound S3 refuses in an envelope with members of its own — the
/// `<ArgumentName>` / `<ArgumentValue>` pair naming the parameter and the value as sent,
/// which only a handler can answer, where the codec can only report a parse failure in a
/// sentence about Rust types; the PART NUMBER a read addresses a part by, refused in that same
/// envelope and against the published range ([`rejected_part_number`]); the `delimiter` a
/// listing rolls its keys up at stated with NO value, which rolls nothing up
/// ([`crate::state::withholds_empty_listing_value`]); and a response override
/// S3 ECHOES as the text it arrived as, which the codec would refuse the whole read for.
///
/// So the value is kept from the codec, exactly as the two headers an operation judges are
/// ([`HEADERS_JUDGED_BY_THE_HANDLER`]), and the operation reads it from the request's own
/// query ([`rejected_max_buckets`], [`rejected_max_keys`], [`rejected_integer_argument`],
/// [`response_expires_as_sent`]).
/// Each rule is still enforced, in that one place.
const QUERY_PARAMETERS_JUDGED_BY_THE_HANDLER: [(&str, WithholdsValue); 9] = [
    (
        crate::state::MAX_BUCKETS_ARGUMENT,
        crate::state::withholds_max_buckets,
    ),
    (
        crate::state::MAX_PARTS_ARGUMENT,
        crate::state::withholds_integer_argument,
    ),
    (
        crate::state::MAX_UPLOADS_ARGUMENT,
        crate::state::withholds_integer_argument,
    ),
    (
        crate::state::MAX_DIRECTORY_BUCKETS_ARGUMENT,
        crate::state::withholds_max_directory_buckets,
    ),
    (
        crate::state::MAX_ANNOTATION_RESULTS_ARGUMENT,
        crate::state::withholds_max_annotation_results,
    ),
    (
        crate::state::PART_NUMBER_ARGUMENT,
        crate::state::withholds_part_number,
    ),
    (
        crate::state::MAX_KEYS_ARGUMENT,
        crate::state::withholds_max_keys,
    ),
    (
        crate::state::DELIMITER_PARAMETER,
        crate::state::withholds_empty_listing_value,
    ),
    (
        crate::state::RESPONSE_EXPIRES_ARGUMENT,
        crate::state::withholds_response_expires,
    ),
];

/// The request QUERY PARAMETERS whose VALUE S3 reads as a MODE NAME rather than as a
/// case-sensitive identifier, each with the spellings the model gives that mode.
///
/// `encoding-type` is the one such parameter this service binds: it asks for the encoding the
/// key-name elements of a listing are written in, and its target enum has exactly ONE
/// permitted value ([`crate::ops::types::ENCODING_TYPE_VALUES`], `["url"]`), so a
/// case-insensitive match cannot be ambiguous. S3 serves the listing however a client spells
/// it, where refusing it answers `InvalidArgument` for a request AWS serves 200. No other
/// value is accepted: an encoding the model does not list is still refused
/// ([`crate::state::INVALID_ENCODING_METHOD_MESSAGE`]), because only the CASE is folded here.
///
/// The same rule the headers carry ([`MODE_HEADER_VALUES`]), over the query half, and from
/// the same source: the GENERATED value set the model's own enum produced, so a value the
/// enum gains cannot drift from this fold.
const MODE_QUERY_VALUES: &[(&str, &[&str])] = &[(
    crate::state::ENCODING_TYPE_PARAMETER,
    crate::ops::types::ENCODING_TYPE_VALUES,
)];

/// One `name=value` pair of a query string re-spelled with its value in the spelling the
/// model gives that value — `None` when `parameter` carries no value, when the operation binds
/// no member to it, when nothing about its value is re-spelled, and when the value is already
/// spelled the way the model spells it.
///
/// Two kinds of value are folded, both of them the NAME OF A STATE rather than a
/// case-sensitive identifier: a parameter bound to a BOOLEAN member, read the one way this
/// service reads a boolean ([`crate::state::boolean_spelling`]), and a MODE value
/// ([`MODE_QUERY_VALUES`]).
fn folded_query_parameter(parameter: &str, input_schema: &Schema) -> Option<String> {
    let (name, value) = parameter.split_once('=')?;
    let spelled = super::sigv4::percent_decoded(value);
    if query_member(input_schema, name)
        .is_some_and(|member| matches!(member.shape_type(), ShapeType::Boolean))
    {
        let form = crate::state::boolean_spelling(&spelled)?;
        return (form != spelled).then(|| format!("{name}={form}"));
    }
    let modelled = MODE_QUERY_VALUES
        .iter()
        .filter(|(published, _)| *published == name)
        .flat_map(|(_, modelled)| modelled.iter())
        .find(|modelled| **modelled != spelled && modelled.eq_ignore_ascii_case(&spelled))
        .copied()?;
    query_member(input_schema, name)?;
    Some(format!("{name}={modelled}"))
}

/// `query` as the codec behind this protocol is given it, or `None` when nothing about it
/// changes — which is every request that needs none of the rules below.
///
/// Both rules are driven off `input_schema`, so each applies only to a parameter the operation
/// being served really binds, and each is about a value the framework's own codec would
/// otherwise read as something the request did not say:
///
/// * a value the OPERATION judges is withheld
///   ([`QUERY_PARAMETERS_JUDGED_BY_THE_HANDLER`]);
/// * a BOOLEAN parameter whose text names NEITHER state is withheld, which asks for nothing
///   ([`unreadable_boolean_parameters`]);
/// * a MODE value, and a boolean spelled in another case, are folded to the model's spelling
///   ([`folded_query_parameter`]).
///
/// Whichever values were withheld are recorded for this request
/// ([`remember_withheld_query_values`]), so a refusal of a parameter the model makes REQUIRED
/// can still echo the text the caller sent for it.
fn normalized_query(query: &str, input_schema: &Schema) -> Option<String> {
    let judged: Vec<(String, String)> = QUERY_PARAMETERS_JUDGED_BY_THE_HANDLER
        .iter()
        .filter_map(|(name, withholds)| {
            let value = bound_query_value(query, input_schema, name)?;
            withholds(&value).then(|| ((*name).to_string(), value))
        })
        .collect();
    remember_withheld_query_values(judged.clone());
    if query.is_empty() {
        return None;
    }
    let mut withheld: Vec<String> = judged.into_iter().map(|(name, _)| name).collect();
    withheld.extend(unreadable_boolean_parameters(query, input_schema));
    let mut changed = !withheld.is_empty();
    let mut kept: Vec<String> = Vec::new();
    for parameter in query.split('&') {
        if withheld
            .iter()
            .any(|dropped| dropped == parameter.split('=').next().unwrap_or(parameter))
        {
            continue;
        }
        match folded_query_parameter(parameter, input_schema) {
            Some(folded) => {
                kept.push(folded);
                changed = true;
            }
            None => kept.push(parameter.to_string()),
        }
    }
    changed.then(|| kept.join("&"))
}

/// The QUERY PARAMETERS of `input_schema` bound to a BOOLEAN member that `query` states with
/// text naming NEITHER state — the parameters as the model binds them.
///
/// Such a parameter only ASKS S3 for something: "if you want to return the owner field with
/// each key in the result, then set the `FetchOwner` field to `true`"
/// (`ListObjectsV2Request$FetchOwner`, the one boolean parameter this service binds), so text
/// that names no state asks for nothing — the reading the parameter's own absence has — and
/// S3 serves the request rather than refusing it (recorded behaviour). It is withheld from the
/// codec because the codec reads only the two lexical forms and could report such text no
/// other way than as a parse failure, in a sentence about Rust types under a code no S3 client
/// models. Text that names a state in ANOTHER CASE is not withheld: it is folded onto the
/// spelling the codec reads ([`folded_query_parameter`]), so the ask the request made is the
/// ask that is served.
fn unreadable_boolean_parameters(query: &str, input_schema: &Schema) -> Vec<String> {
    input_schema
        .members()
        .iter()
        .filter_map(|member| {
            if !matches!(member.shape_type(), ShapeType::Boolean) {
                return None;
            }
            let name = member.http_query()?.value();
            let value = super::sigv4::query_parameter(query, name)?;
            (!crate::state::states_a_boolean(&value)).then(|| name.to_string())
        })
        .collect()
}

/// The member a create's configuration names the Region the bucket is to be created in, as
/// the model declares it and as restXml spells its element
/// (`smithy_query(query="shape",shape="CreateBucketConfiguration")` reports
/// `LocationConstraint`).
const LOCATION_CONSTRAINT_MEMBER: &str = "LocationConstraint";

/// The `<LocationConstraint>` the request's own document spelled that is outside the set the
/// model publishes for it, or `None` for a request that spelled a published value, none at
/// all, or no document.
///
/// The judgement the boundary would have made, made where the refusal can carry S3's own
/// envelope — the same seam the canned ACL is judged through
/// ([`HEADERS_JUDGED_BY_THE_HANDLER`] and [`rejected_canned_acl`]): the refusal of a value
/// that names no location names the VALUE in a member of its own, which only a handler's
/// envelope can carry, and the value is withheld from the codec
/// ([`without_rejected_location_constraint`]) so the boundary does not refuse the document
/// first. The set is the GENERATED one the model's own enum produced
/// ([`crate::ops::types::BUCKET_LOCATION_CONSTRAINT_VALUES`]), the same set the validating
/// walk judges the member by, so the two cannot drift and nothing outside it is ever stored.
///
/// `input_schema` is the operation's own, so the judgement is made only for an operation
/// whose document declares that member — every other operation's request is untouched.
pub(crate) fn rejected_location_constraint(input_schema: &Schema) -> Option<String> {
    if !carries_xml_document_payload(input_schema)
        || !input_schema
            .members()
            .iter()
            .any(|member| member.member_name() == Some(CREATE_BUCKET_CONFIGURATION_MEMBER))
    {
        return None;
    }
    let spelled = spelled_in_request(LOCATION_CONSTRAINT_MEMBER)?;
    (!crate::ops::types::BUCKET_LOCATION_CONSTRAINT_VALUES.contains(&spelled.as_str()))
        .then_some(spelled)
}

/// The input member `CreateBucket` binds its configuration document as
/// (`smithy_query(query="operation",operation="CreateBucket")` reports
/// `CreateBucketConfiguration` as the `@httpPayload`) — the one document that carries a
/// location constraint.
const CREATE_BUCKET_CONFIGURATION_MEMBER: &str = "CreateBucketConfiguration";

/// The member a create's configuration states the redundancy the bucket is kept with in, as the
/// model declares it and as restXml spells its element
/// (`smithy_query(query="shape",shape="BucketInfo")` reports `DataRedundancy`).
pub(crate) const DATA_REDUNDANCY_MEMBER: &str = "DataRedundancy";

/// The `<DataRedundancy>` the request's own document stated that is outside the set the model
/// publishes for it, or `None` for a request that stated a published value, none at all, or no
/// document.
///
/// The judgement the boundary would have made, made where the operation makes every other
/// judgement about the bucket it is asked to create — the same seam the location constraint is
/// judged through ([`rejected_location_constraint`]): the NAME a create asks for is judged
/// before the document it carries (`crate::ops::create_bucket`), and a value the boundary
/// refuses is refused before any handler runs, so a create whose name S3 can hold no bucket
/// under would be answered about its document instead of about its name. The value is withheld
/// from the codec ([`without_element`] drops the element and leaves the rest
/// of the configuration for the codec to read), and the handler answers such a document the
/// schema refusal the boundary would have answered it with.
///
/// An element the document states with NO TEXT in it names no redundancy either, and is read
/// here as the empty value it states: the text reading cannot report one (an element with no
/// text has no text event to read), so the document is walked for the element itself
/// ([`states_element`], the same XML reader the codec reads it with).
///
/// The set is the GENERATED one the model's own enum produced
/// ([`crate::ops::types::DATA_REDUNDANCY_VALUES`]), the same set the validating walk judges the
/// member by, so the two cannot drift and nothing outside it is ever stored.
///
/// `input_schema` is the operation's own, so the judgement is made only for an operation whose
/// document declares that member — every other operation's request is untouched.
pub(crate) fn rejected_data_redundancy(input_schema: &Schema) -> Option<String> {
    if !carries_xml_document_payload(input_schema)
        || !input_schema
            .members()
            .iter()
            .any(|member| member.member_name() == Some(CREATE_BUCKET_CONFIGURATION_MEMBER))
    {
        return None;
    }
    let spelled = spelled_in_request(DATA_REDUNDANCY_MEMBER).or_else(|| {
        request_document()
            .filter(|document| states_element(document, DATA_REDUNDANCY_MEMBER))
            .map(|_| String::new())
    })?;
    (!crate::ops::types::DATA_REDUNDANCY_VALUES.contains(&spelled.as_str())).then_some(spelled)
}

/// The document the codec is handed in place of a create configuration naming a location S3
/// cannot create a bucket in: the container with no member in it, exactly as a website
/// document the owning operation refuses is replaced by [`EMPTY_WEBSITE_CONFIGURATION`].
///
/// Nothing is read from it: `CreateBucket` refuses such a request from the text the document
/// actually carried ([`spelled_in_request`]) before it reads the configuration at all, so the
/// stand-in only has to be a document the codec can build — and replacing the whole container
/// rather than cutting one element out of it keeps the one reading of what the document SPELLS
/// (the module's XML reader, through [`rejected_location_constraint`]) the only reading there
/// is.
const EMPTY_CREATE_BUCKET_CONFIGURATION: &[u8] =
    b"<CreateBucketConfiguration></CreateBucketConfiguration>";

/// The request headers a CONDITION arrives in as a date, and whose value a recipient is to
/// IGNORE when it is not one.
///
/// "A recipient MUST ignore the If-Unmodified-Since header field if the received field value
/// is not a valid HTTP-date" (RFC 9110, *If-Unmodified-Since*, and the same sentence for
/// *If-Modified-Since*): a conditional date a server cannot read states no condition, so the
/// request is served as if it carried none — refusing the whole request for it would make a
/// header a client may send unparseable text in fatal, which HTTP says it is not.
///
/// The four are the conditional DATE members of this service's object reads and copies, as
/// the model binds them (`smithy_query(query="operation",operation="GetObject,CopyObject")`
/// reports `IfModifiedSince: {httpHeader: "If-Modified-Since"}`,
/// `IfUnmodifiedSince: {httpHeader: "If-Unmodified-Since"}` and the two
/// `x-amz-copy-source-if-*-since` headers, which are S3's prefixed spellings of the same two
/// HTTP conditions). A timestamp header that is NOT a condition — the Object Lock
/// retain-until date — is not here: it is a value the write stores rather than a condition it
/// is judged by, so a value that is no date is refused rather than dropped.
const CONDITIONAL_DATE_HEADERS: [&str; 4] = [
    "If-Modified-Since",
    "If-Unmodified-Since",
    "x-amz-copy-source-if-modified-since",
    "x-amz-copy-source-if-unmodified-since",
];

/// Whether `name` is one of [`CONDITIONAL_DATE_HEADERS`].
fn states_a_date_condition(name: &str) -> bool {
    CONDITIONAL_DATE_HEADERS
        .iter()
        .any(|header| header.eq_ignore_ascii_case(name))
}

/// `request`'s headers as the codec behind this protocol is given them, or `None` when
/// nothing about them changes — which is every request that needs none of the rules below.
///
/// Each rule is driven off `input_schema`, so it applies only to a header the operation being
/// served really binds, and each is about a value the framework's own codec would otherwise
/// read as something the request did not say:
///
/// * a MODE value spelled in another case is folded to the model's spelling
///   ([`mode_headers_folded`]);
/// * an `x-amz-copy-source` is put into the form the member's pattern is applied to, its
///   percent escapes decoded ([`crate::state::canonical_copy_source`]);
/// * a timestamp bound to a header is re-spelled from the HTTP-date a client sends into the
///   format the codec reads ([`as_bound_timestamp`]);
/// * a CONDITION whose date is no date at all is dropped, the way HTTP says a recipient
///   treats one ([`CONDITIONAL_DATE_HEADERS`]);
/// * a value the OPERATION judges is withheld ([`HEADERS_JUDGED_BY_THE_HANDLER`]), as is one
///   that only ACKNOWLEDGES something ([`ACKNOWLEDGEMENT_HEADERS`]), the one naming the
///   algorithm of a REQUEST-PAYLOAD checksum ([`REQUEST_CHECKSUM_ALGORITHM_HEADERS`]) and the
///   ones a write judges in an order of its own
///   ([`HEADERS_JUDGED_IN_THE_WRITE_ORDER`]).
///
/// The rules are applied over ONE pass of the headers, in place, in that order, so a request
/// that needs several is served and one that needs none allocates nothing beyond the pairs
/// [`mode_headers_folded`] already reads.
fn normalized_headers(request: &Request, input_schema: &Schema) -> Option<Vec<(String, String)>> {
    let folded = mode_headers_folded(request, input_schema);
    let mut changed = folded.is_some();
    let mut headers = folded.unwrap_or_else(|| request_headers(request));
    headers.retain_mut(|(name, value)| {
        let Some(member) = header_member(input_schema, name) else {
            return true;
        };
        if states_no_value_of_its_member(name, member, value) {
            changed = true;
            return false;
        }
        if matches!(member.shape_type(), ShapeType::List) {
            // A header bound to a LIST member carries its values comma-delimited, and HTTP
            // says what an EMPTY element of such a list means: "a recipient MUST parse and
            // ignore a reasonable number of empty list elements" (RFC 9110 §5.6.1) — so a
            // value with a doubled or a trailing comma names exactly the entries it spelled,
            // and the request is served rather than refused for an entry that is no value at
            // all. Dropped here, where the codec is handed the request's headers, so the
            // entries the boundary validates are the ones the caller named
            // ([`without_empty_list_elements`] holds the reading).
            if let Some(listed) = without_empty_list_elements(value) {
                *value = listed;
                changed = true;
            }
        }
        if name.eq_ignore_ascii_case(crate::state::COPY_SOURCE_ARGUMENT) {
            if let Some(canonical) = crate::state::canonical_copy_source(value) {
                if canonical != *value {
                    *value = canonical;
                    changed = true;
                }
            }
        } else if matches!(member.shape_type(), ShapeType::Timestamp) {
            let format = bound_timestamp_format(member);
            match as_bound_timestamp(value, format) {
                Some(respelled) => {
                    *value = respelled;
                    changed = true;
                }
                // Neither the format the codec reads nor an HTTP-date: a condition stated in
                // a value that is no date states no condition at all, so the header is
                // dropped — and so is one the OPERATION judges
                // ([`HEADER_VALUES_READ_BY_THE_HANDLER`]), which answers S3's own refusal of
                // a value it cannot read itself.
                None if DateTime::from_str(value, format).is_err()
                    && (states_a_date_condition(name) || read_by_the_handler(name)) =>
                {
                    changed = true;
                    return false;
                }
                None => {}
            }
        } else if matches!(member.shape_type(), ShapeType::Boolean) {
            // A header bound to a BOOLEAN member carries the NAME OF A STATE, which S3 reads
            // case-insensitively: the form the value states is folded onto the spelling the
            // codec reads ([`crate::state::boolean_header_spelling`]), so a request that
            // spelled a state in another case is served rather than refused for a value it
            // did state. Text naming NEITHER state is withheld from the codec, whose own
            // report of it is a sentence about Rust types, and the operation that binds the
            // header answers S3's own refusal of it ([`rejected_boolean_header`]) — except
            // where the header only ASKS S3 for something, in which case text naming no state
            // asks for nothing ([`BOOLEAN_HEADERS_READ_AS_AN_ASK`]) and is dropped the same
            // way, leaving the request served with the ask unmade.
            match crate::state::boolean_spelling(value) {
                Some(spelled) => {
                    if spelled != value.as_str() {
                        *value = spelled.to_string();
                        changed = true;
                    }
                }
                None => {
                    changed = true;
                    return false;
                }
            }
        } else if ((HEADERS_JUDGED_BY_THE_HANDLER
            .iter()
            .chain(ACKNOWLEDGEMENT_HEADERS.iter())
            .chain(REQUEST_CHECKSUM_ALGORITHM_HEADERS.iter())
            .chain(HEADERS_JUDGED_IN_THE_WRITE_ORDER.iter()))
        .any(|judged| judged.eq_ignore_ascii_case(name))
            && permitted_values(member).is_some_and(|permitted| !permitted.contains(&value.as_str())))
            || unreadable_header_value(member, name, value)
        {
            changed = true;
            return false;
        }
        true
    });
    changed.then_some(headers)
}


/// Whether the value `value` a request stated the header `name` with states NO VALUE of the
/// member `member` it binds, so that the header is read as one the request did not send.
///
/// A field value may be empty — "a field value does not include leading or trailing whitespace"
/// and may be "the empty string" (RFC 9110 §5.5) — and an empty one names nothing: for a member
/// the model constrains to a published SET of values ([`permitted_values`]), text that is no
/// text at all states none of them rather than one outside them, which is the reading the
/// member's own ABSENCE has. S3 serves such a request as one that named nothing there (recorded
/// behaviour: a session whose `x-amz-create-session-mode` arrives empty is established under the
/// mode a request naming no mode takes), where refusing it answers a refusal for a value no
/// client ever stated.
///
/// NOT for a header S3 is recorded REFUSING an empty value of
/// ([`HEADERS_WHOSE_EMPTY_VALUE_IS_A_VALUE`]): such a value reaches the codec as the text it
/// arrived as, so the boundary refuses it as the value that names no behaviour and the refusal
/// echoes exactly what the request sent.
///
/// Only a value-bounded member is read this way: the text a plain string member carries IS its
/// value, empty or not, and a member the request has to state is missing rather than empty —
/// both of which the boundary judges from what the member itself requires.
fn states_no_value_of_its_member(name: &str, member: &Schema, value: &str) -> bool {
    !HEADERS_WHOSE_EMPTY_VALUE_IS_A_VALUE
        .iter()
        .any(|refused| name.eq_ignore_ascii_case(refused))
        && permitted_values(member).is_some()
        && value.trim().is_empty()
}

/// The request headers S3 reads an EMPTY value of as a value it cannot use rather than as a
/// header the request did not send.
///
/// `x-amz-transition-default-minimum-object-size` is the one: recorded behaviour refuses a put
/// whose header arrives empty with the sentence that names the behaviour asked for
/// (`crate::service::published_refusal`'s row for the member), echoing the value as sent — so
/// the empty text is the value the caller stated there, not the absence of one, and the
/// configuration is not applied under the behaviour a request naming none takes.
const HEADERS_WHOSE_EMPTY_VALUE_IS_A_VALUE: &[&str] =
    &["x-amz-transition-default-minimum-object-size"];

/// `value` with the EMPTY elements of its comma-delimited list dropped, or `None` when it
/// carries none to drop — which is every value that spells each of its entries.
///
/// What such an element means is HTTP's own rule for a list-valued field: "a recipient MUST
/// parse and ignore a reasonable number of empty list elements" (RFC 9110 §5.6.1), so a
/// doubled comma, a leading one and a trailing one each name no value and leave the entries
/// around them exactly as they were. The entries are rejoined in the one form the codec
/// splits them back out of, each separated by a comma.
///
/// A value whose elements are ALL empty is left as it arrived: it names no entry at all,
/// which is a different thing from naming entries with a stray comma among them, and is what
/// the operation binding the header answers for itself (a request that sent the header empty
/// is not one that sent no header — see [`object_attributes_header_as_sent`]).
fn without_empty_list_elements(value: &str) -> Option<String> {
    if !value.contains(',') {
        return None;
    }
    let named: Vec<&str> = value
        .split(',')
        .map(str::trim)
        .filter(|element| !element.is_empty())
        .collect();
    (named.len() != value.split(',').count() && !named.is_empty()).then(|| named.join(", "))
}

/// A request's headers as `(name, value)` pairs, original case preserved and every value
/// of a repeated header kept, which is what the binding deserializer needs to bind a
/// list-typed or prefixed header.
fn request_headers(request: &Request) -> Vec<(String, String)> {
    let headers = request.headers();
    let names: BTreeSet<&str> = headers.iter().map(|(name, _)| name).collect();
    let mut pairs: Vec<(String, String)> = Vec::new();
    for name in names {
        for value in headers.get_all(name) {
            pairs.push((name.to_string(), value.to_string()));
        }
    }
    pairs
}

/// A body deserializer that OWNS its XML document, so a NORMALIZED body can be read
/// without borrowing from the request the original arrived in.
///
/// The framework's own body deserializer borrows the request's bytes, which a rewritten
/// document is not; this holds the rewritten document and builds the framework's reader
/// over it per read. Each read starts at the document's root, which is exactly how the
/// binding deserializer uses a body: once, for the payload member.
struct OwnedXmlBody {
    document: Vec<u8>,
}

/// Read one scalar from the owned document through the framework's own XML reader.
macro_rules! owned_xml_scalar {
    ($name:ident -> $value:ty) => {
        fn $name(&mut self, schema: &Schema) -> Result<$value, SerdeError> {
            XmlShapeDeserializer::new(&self.document).$name(schema)
        }
    };
}

impl ShapeDeserializer for OwnedXmlBody {
    fn read_struct(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&Schema, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        XmlShapeDeserializer::new(&self.document).read_struct(schema, consumer)
    }

    fn read_list(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        XmlShapeDeserializer::new(&self.document).read_list(schema, consumer)
    }

    fn read_map(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(String, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        XmlShapeDeserializer::new(&self.document).read_map(schema, consumer)
    }

    owned_xml_scalar!(read_boolean -> bool);
    owned_xml_scalar!(read_byte -> i8);
    owned_xml_scalar!(read_short -> i16);
    owned_xml_scalar!(read_integer -> i32);
    owned_xml_scalar!(read_long -> i64);
    owned_xml_scalar!(read_float -> f32);
    owned_xml_scalar!(read_double -> f64);
    owned_xml_scalar!(read_big_integer -> BigInteger);
    owned_xml_scalar!(read_big_decimal -> BigDecimal);
    owned_xml_scalar!(read_string -> String);
    owned_xml_scalar!(read_blob -> Blob);
    owned_xml_scalar!(read_timestamp -> DateTime);
    owned_xml_scalar!(read_document -> Document);

    fn is_null(&self) -> bool {
        XmlShapeDeserializer::new(&self.document).is_null()
    }

    fn container_size(&self) -> Option<usize> {
        XmlShapeDeserializer::new(&self.document).container_size()
    }
}

/// `response` with the status HTTP gives a PARTIAL answer, when it is one.
///
/// "The 206 (Partial Content) status code indicates that the server is successfully
/// fulfilling a range request for the target resource by transferring one or more parts of
/// the selected representation" and such a response "generates a `Content-Range` header
/// field describing what range of the selected representation is enclosed" (RFC 9110, HTTP
/// Semantics, §15.3.7). So the `Content-Range` a handler bound IS the signal: a successful
/// response that reports one carries part of the object rather than the whole of it, and
/// 200 would tell a client it had received everything.
///
/// The rule lives here, once, because an operation's success status is a single modelled
/// constant (`Operation::SUCCESS_STATUS`) and this service's model binds the member rather
/// than the status: two operations answer a `Content-Range` (`GetObject` and `HeadObject`),
/// and neither handler can state a second status of its own. Only a 200 is promoted — an
/// operation whose modelled success status is anything else is answering something this rule
/// is not about.
fn with_partial_content_status(response: Response) -> Response {
    if response.status().as_u16() != 200 || response.headers().get("content-range").is_none() {
        return response;
    }
    with_status(response, PARTIAL_CONTENT_STATUS)
}

/// The status a response carrying part of the selected representation is sent with — see
/// [`with_partial_content_status`].
const PARTIAL_CONTENT_STATUS: u16 = 206;

/// The operation whose success status depends on what the call DID, and the status it
/// answers for a retrieval it newly initiated.
///
/// `RestoreObject`'s own documentation states both: "a successful action returns either the
/// `200 OK` or `202 Accepted` status code … if the object is not previously restored, then
/// Amazon S3 returns `202 Accepted` in the response … if the object is previously restored,
/// Amazon S3 returns `200 OK` in the response." The model declares the one success status an
/// operation may have (`http {code: 200}`,
/// `smithy_query(query="operation",operation="RestoreObject")`), so the handler cannot state
/// the other one itself: it records what its call did ([`note_restore_initiated`]) and the
/// promotion happens here, the way a served byte range is promoted above.
const RESTORE_OBJECT_OPERATION: &str = "RestoreObject";
/// See [`RESTORE_OBJECT_OPERATION`].
const ACCEPTED_STATUS: u16 = 202;

thread_local! {
    /// Whether the restore the operation serving this thread's request took was one the
    /// addressed version had no restored copy for — the `202 Accepted` case.
    ///
    /// A request-scoped note, held for the same reason and under the same discipline as the
    /// request-correlation pair ([`crate::state::request_ids`]): the handler records it as
    /// the last thing it does and the request walk serializes the output in the same poll,
    /// the serializer TAKES it before anything that can fail, and every request this service
    /// deserializes clears whatever this thread may still hold. So the note a response reads
    /// is its own request's or none at all.
    static RESTORE_INITIATED: ::std::cell::Cell<bool> = const { ::std::cell::Cell::new(false) };
}

/// Record that the restore this request took had no restored copy before it, so the response
/// is the `202 Accepted` `RestoreObject` answers for a retrieval it initiated.
pub fn note_restore_initiated() {
    RESTORE_INITIATED.with(|slot| slot.set(true));
}

/// The note for the response now being serialized, TAKEN rather than read, so a note one
/// response left behind can never promote a later one.
fn restore_initiated() -> bool {
    RESTORE_INITIATED.with(|slot| slot.replace(false))
}

/// Drop whatever note this thread may still hold, called at the START of every request this
/// service deserializes — the same discipline
/// [`crate::state::request_ids::forget_any_unanswered`] holds the correlation pair under.
fn forget_any_unanswered_restore() {
    let _ = restore_initiated();
}

/// `response` with the status a retrieval this call INITIATED is answered with, when it is
/// one — see [`RESTORE_OBJECT_OPERATION`]. Only a 200 is promoted, and only for the one
/// operation whose documentation states the pair of statuses.
fn with_accepted_status(response: Response, operation_name: &str, initiated: bool) -> Response {
    if !initiated || operation_name != RESTORE_OBJECT_OPERATION {
        return response;
    }
    with_status(response, ACCEPTED_STATUS)
}

/// The header S3's answer about a key whose CURRENT version is a delete marker carries:
/// "`x-amz-delete-marker`: indicates whether the specified object is (true) or is not (false)
/// a delete marker" (`GetObjectOutput$DeleteMarker`, bound to that header), beside the
/// `x-amz-version-id` of the marker itself (`$VersionId`).
///
/// A read or a copy of such a key answers 404 — "if the current version is a delete marker,
/// Amazon S3 behaves as if the object was deleted" — and a read that names the marker's own
/// version answers 405; either way the headers are what say WHY the object is not there,
/// WHICH version to delete to bring it back and WHEN that version was written ("it has a key
/// name and version ID like any other object", Amazon S3 User Guide, *Working with delete
/// markers*, and when the marker was laid is what a listing reports as its `LastModified`),
/// since the error document carries no member for any of them. An operation that resolved the
/// address to a marker records it ([`note_addressed_delete_marker`]) and the headers are
/// written here, the way the status of an initiated restore is promoted here.
const DELETE_MARKER_HEADER: &str = "x-amz-delete-marker";
/// See [`DELETE_MARKER_HEADER`] — the value that header carries for such an answer.
const DELETE_MARKER_HEADER_VALUE: &str = "true";

::std::thread_local! {
    /// The version id and the modification instant of the delete marker the operation
    /// serving this thread's request resolved the addressed key to, or `None`.
    ///
    /// A request-scoped note, held under the same discipline as the restore note above: the
    /// handler records it as the last thing it does before refusing, the serializer TAKES it
    /// before anything that can fail, and every request this service deserializes clears
    /// whatever this thread may still hold.
    static ADDRESSED_DELETE_MARKER: ::std::cell::RefCell<Option<(String, String)>> =
        const { ::std::cell::RefCell::new(None) };
}

/// Record that the address this request names resolves to a DELETE MARKER, whose version is
/// `version_id` (`None` for the `null` version a bucket that was not versioning-enabled
/// stored) and which was written at `last_modified` — see [`DELETE_MARKER_HEADER`].
pub fn note_addressed_delete_marker(
    version_id: Option<&str>,
    last_modified: ::std::time::SystemTime,
) {
    let recorded = version_id
        .unwrap_or(crate::state::NULL_VERSION_ID)
        .to_string();
    let written = DateTime::from(last_modified)
        .fmt(aws_smithy_types::date_time::Format::HttpDate)
        .unwrap_or_default();
    ADDRESSED_DELETE_MARKER.with(|slot| slot.replace(Some((recorded, written))));
}

/// The note for the response now being serialized, TAKEN rather than read, so a note one
/// response left behind can never name a later one.
fn addressed_delete_marker() -> Option<(String, String)> {
    ADDRESSED_DELETE_MARKER.with(|slot| slot.take())
}

/// Drop whatever note this thread may still hold, called at the START of every request this
/// service deserializes.
fn forget_any_unanswered_delete_marker() {
    let _ = addressed_delete_marker();
}

/// `response` with the two headers S3's answer about a key whose current version is a delete
/// marker carries — see [`DELETE_MARKER_HEADER`] — for a response whose request resolved to
/// one, and unchanged for every other.
fn with_delete_marker_headers(
    mut response: Response,
    marker: Option<(String, String)>,
) -> Response {
    let Some((version_id, last_modified)) = marker else {
        return response;
    };
    // A value a header map refuses is dropped rather than turning a served response into a
    // transport failure; a version id and an HTTP date never are.
    let _ = response
        .headers_mut()
        .try_insert(DELETE_MARKER_HEADER, DELETE_MARKER_HEADER_VALUE);
    let _ = response
        .headers_mut()
        .try_insert(VERSION_ID_RESPONSE_HEADER, version_id);
    let _ = response
        .headers_mut()
        .try_insert(LAST_MODIFIED_HEADER, last_modified);
    response
}

/// The header a response naming the version it acted on in: `x-amz-version-id`, which every
/// object operation's output binds its `VersionId` to
/// (`smithy_query(query="operation",operation="GetObject")`).
const VERSION_ID_RESPONSE_HEADER: &str = "x-amz-version-id";

/// The status a read answers when the caller's cached copy is still current: 304, which
/// `GetObjectRequest$IfNoneMatch` and `$IfModifiedSince` both name ("otherwise, return a 304
/// Not Modified error").
///
/// Such a response carries NO document at all — "the server generating a 304 response MUST
/// NOT generate content" (RFC 9110 §15.4.5) — so this status is what tells [`serialize_error`]
/// to answer the bare status instead of an `<Error>` body, the way the errorless 400 is
/// answered. The two validator headers RFC 9110 requires with it ("MUST generate … ETag,
/// Last-Modified") come off the version the read resolved, which only the handler sees, so it
/// records them ([`note_not_modified`]) and they are written here — together with the
/// `VersionId` that version is addressed by, which the read's output binds to
/// [`VERSION_ID_RESPONSE_HEADER`] and which therefore names the representation this answer is
/// about just as it does on the 200, and the METADATA of that version a cache refreshing its
/// copy reads off this answer ([`crate::state::not_modified_object_headers`]).
pub const NOT_MODIFIED_STATUS: u16 = 304;

/// The header a 304 reports the entity tag of the current representation in.
const ETAG_HEADER: &str = "etag";
/// The header it reports that representation's modification date in, in HTTP's own date
/// format (`GetObjectOutput$LastModified` is bound to it).
const LAST_MODIFIED_HEADER: &str = "last-modified";

/// What a [`NOT_MODIFIED_STATUS`] answer reports about the representation the caller already
/// holds: the two validators of it, the version it is held as, and the metadata of that version
/// a cache refreshes from this answer.
#[derive(Debug, Clone)]
struct NotModifiedRepresentation {
    /// Its entity tag, as the object reports it.
    etag: String,
    /// When it was last modified, in HTTP's own date format.
    last_modified: String,
    /// The id of the version the read resolved, or `None` for an object that carries none —
    /// which is every object of a bucket that mints no version ids.
    version_id: Option<String>,
    /// The headers this answer reports ABOUT that version, as `(name, value)` pairs — see
    /// [`crate::state::not_modified_object_headers`], which decides which they are.
    metadata: Vec<(String, String)>,
}

::std::thread_local! {
    /// What the version a read of this thread's request answered NOT MODIFIED for reports,
    /// or `None`.
    ///
    /// A request-scoped note, held under the same discipline as the delete-marker note: the
    /// handler records it as the last thing it does before refusing, the serializer TAKES it
    /// before anything that can fail, and every request this service deserializes clears
    /// whatever this thread may still hold.
    static NOT_MODIFIED_REPRESENTATION: ::std::cell::RefCell<Option<NotModifiedRepresentation>> =
        const { ::std::cell::RefCell::new(None) };
}

/// Record what the representation a read answers [`NOT_MODIFIED_STATUS`] for reports: its
/// entity tag as the object reports it, its modification instant, the id of the version
/// the read resolved (`None` for an object carrying none), and the headers that answer carries
/// about the version itself.
pub fn note_not_modified(
    etag: &str,
    last_modified: ::std::time::SystemTime,
    version_id: Option<&str>,
    metadata: Vec<(String, String)>,
) {
    let rendered = DateTime::from(last_modified)
        .fmt(aws_smithy_types::date_time::Format::HttpDate)
        .unwrap_or_default();
    let representation = NotModifiedRepresentation {
        etag: etag.to_string(),
        last_modified: rendered,
        version_id: version_id.map(str::to_string),
        metadata,
    };
    NOT_MODIFIED_REPRESENTATION.with(|slot| slot.replace(Some(representation)));
}

/// The note for the response now being serialized, TAKEN rather than read.
fn not_modified_representation() -> Option<NotModifiedRepresentation> {
    NOT_MODIFIED_REPRESENTATION.with(|slot| slot.take())
}

/// Drop whatever note this thread may still hold, called at the START of every request this
/// service deserializes.
fn forget_any_unanswered_representation() {
    let _ = not_modified_representation();
}

/// The header a 405 names the methods the addressed resource DOES allow in: "the origin
/// server MUST generate an `Allow` header field in a 405 response containing a list of the
/// target resource's currently supported methods" (RFC 9110 §15.5.6).
///
/// It is the only thing in such a response that says what a client may do instead — the
/// `MethodNotAllowed` document states the method that was refused and the kind of resource it
/// was refused against, not what would work. The set belongs to the RESOURCE, so the refusal
/// that names the resource type is what records it
/// ([`crate::scaffolded::Scaffolded::method_not_allowed`]) and it is written here, the way the
/// delete-marker headers are.
const ALLOW_HEADER: &str = "allow";

::std::thread_local! {
    /// The methods the resource this thread's request addressed allows, as the `Allow`
    /// header's comma-separated list, or `None`.
    static ALLOWED_METHODS: ::std::cell::RefCell<Option<String>> =
        const { ::std::cell::RefCell::new(None) };
}

/// Record the methods the addressed resource allows — see [`ALLOW_HEADER`].
pub fn note_allowed_methods(methods: &str) {
    ALLOWED_METHODS.with(|slot| slot.replace(Some(methods.to_string())));
}

/// The note for the response now being serialized, TAKEN rather than read.
fn allowed_methods() -> Option<String> {
    ALLOWED_METHODS.with(|slot| slot.take())
}

/// Drop whatever note this thread may still hold, called at the START of every request this
/// service deserializes.
fn forget_any_unanswered_allowed_methods() {
    let _ = allowed_methods();
}

/// `response` with the `Allow` header naming what the addressed resource permits, for a
/// refusal whose handler recorded a set, and unchanged for every other.
fn with_allow_header(mut response: Response, methods: Option<String>) -> Response {
    let Some(methods) = methods else {
        return response;
    };
    // A value a header map refuses is dropped rather than turning a served response into a
    // transport failure; a method list never is.
    let _ = response.headers_mut().try_insert(ALLOW_HEADER, methods);
    response
}

::std::thread_local! {
    /// The SSE-KMS encryption context the answer now being built reports about the object it
    /// is about, or `None`.
    ///
    /// A request-scoped note, held under the same discipline as the notes above: the handler
    /// records it as the last thing it does, the serializer TAKES it before anything that can
    /// fail, and every request this service deserializes clears whatever this thread may
    /// still hold. It exists because the answers that report this context on a STORED object
    /// — a read and a metadata read — bind no member for it: `GetObjectOutput` and
    /// `HeadObjectOutput` declare no `SSEKMSEncryptionContext`
    /// (`smithy_query(query="operation",operation="GetObject,HeadObject")`), while the WRITES
    /// that answer the same value do ([`crate::state::sse_kms::reported_encryption_context`]),
    /// so the handler cannot hand this one to the serializer as output.
    static REPORTED_ENCRYPTION_CONTEXT: ::std::cell::RefCell<Option<String>> =
        const { ::std::cell::RefCell::new(None) };
}

/// Record the encryption context the answer to this request reports about the object it is
/// about — the whole context that object's data key is bound to
/// ([`crate::state::sse_kms::reported_encryption_context`]), or `None` for an object whose
/// write supplied none, which reports no context at all.
pub fn note_reported_encryption_context(context: Option<String>) {
    REPORTED_ENCRYPTION_CONTEXT.with(|slot| slot.replace(context));
}

/// The note for the response now being serialized, TAKEN rather than read, so a note one
/// response left behind can never describe a later one.
fn reported_encryption_context() -> Option<String> {
    REPORTED_ENCRYPTION_CONTEXT.with(|slot| slot.take())
}

/// Drop whatever note this thread may still hold, called at the START of every request this
/// service deserializes.
fn forget_any_unanswered_encryption_context() {
    let _ = reported_encryption_context();
}

::std::thread_local! {
    /// The encoding method the listing now being answered ECHOES, or `None` for one that was
    /// asked for none.
    ///
    /// A request-scoped note, held under the same discipline as
    /// [`REPORTED_ENCRYPTION_CONTEXT`]: the handler records it as the last thing it does, the
    /// serializer TAKES it before anything that can fail, and every request this service
    /// deserializes clears whatever this thread may still hold. It exists because one listing
    /// that reports the encoding it was asked for binds no member to carry it: `ListPartsOutput`
    /// declares no `EncodingType` (`smithy_query(query="operation",operation="ListParts")`),
    /// where the listings of a bucket's contents, its versions and its uploads each declare one
    /// — so that one handler cannot hand the value to the serializer as output.
    static ECHOED_ENCODING_TYPE: ::std::cell::RefCell<Option<String>> =
        const { ::std::cell::RefCell::new(None) };
}

/// Record the encoding method the listing now being answered echoes, as the REQUEST spelled it
/// ([`encoding_type_as_sent`]), or `None` for a listing asked for none — which reports no
/// `<EncodingType>` at all.
pub fn note_echoed_encoding_type(encoding_type: Option<String>) {
    ECHOED_ENCODING_TYPE.with(|slot| slot.replace(encoding_type));
}

/// The note for the response now being serialized, TAKEN rather than read, so a note one
/// response left behind can never describe a later one.
fn echoed_encoding_type() -> Option<String> {
    ECHOED_ENCODING_TYPE.with(|slot| slot.take())
}

/// Drop whatever note this thread may still hold, called at the START of every request this
/// service deserializes.
fn forget_any_unanswered_encoding_type() {
    let _ = echoed_encoding_type();
}

/// `response` with the `<EncodingType>` the answer echoes written as the last element of its
/// document, or `response` unchanged for an answer that echoes none.
///
/// The element goes immediately before the document's own closing tag, which is the last one
/// it carries — the position the listings that DO bind the member write theirs in, since it is
/// the last member of each of those outputs. A `content-length` the serializer set is
/// corrected rather than left stale, the way [`with_served_root_element`] corrects it.
fn with_echoed_encoding_type(mut response: Response, encoding_type: Option<String>) -> Response {
    let Some(encoding_type) = encoding_type else {
        return response;
    };
    let Some(body) = response.body().bytes() else {
        return response;
    };
    let document = String::from_utf8_lossy(body).into_owned();
    let Some(closing) = document.rfind("</") else {
        return response;
    };
    let mut echoed = String::with_capacity(document.len() + encoding_type.len() + 32);
    echoed.push_str(&document[..closing]);
    // The value is written as character data, escaped the way every value this service
    // interpolates into a document is ([`xml_escape`]), so no value can break the envelope.
    echoed.push_str(&format!(
        "<EncodingType>{}</EncodingType>",
        xml_escape(&encoding_type)
    ));
    echoed.push_str(&document[closing..]);
    let length = echoed.len();
    *response.body_mut() = SdkBody::from(echoed);
    if response.headers().get("content-length").is_some() {
        response
            .headers_mut()
            .insert("content-length", length.to_string());
    }
    response
}

/// The HTTP method a request for its target's METADATA ALONE is made with, which this model
/// binds both of its metadata reads to
/// (`smithy_query(query="operation",operation="HeadBucket,HeadObject")` reports
/// `http {method: "HEAD"}` for each).
const HEAD_REQUEST_METHOD: &str = "HEAD";

/// The status S3 answers a metadata read it refuses for a value of the request itself with:
/// 404.
///
/// "If the HEAD request generates an error, it returns a generic code, such as 400 Bad
/// Request, 403 Forbidden, 404 Not Found … It's not possible to retrieve the exact exception
/// of these error codes" (`HeadObject`'s own documentation): the answer to a `HEAD` carries no
/// body, so it carries no `<Code>` and no `<Message>` either and the STATUS is the whole of
/// what the refusal says. The only error either metadata read of this model declares is
/// `NotFound` (`smithy_query(query="operation",operation="HeadObject,HeadBucket")`), whose
/// `@httpError` the model reports as `httpErrorDefaulted` — Smithy's own 400 default for a
/// client error rather than a status S3 states — and the status S3 answers that condition with
/// is HTTP's own for a target it will not describe, 404.
///
/// So a metadata read refused for a value of its own input is answered with this status and an
/// empty body ([`crate::scaffolded::Scaffolded::metadata_read_refusal`]), where the GET of the
/// same address answers that value with S3's published document naming the header and the rule
/// it broke. The refusals HTTP ITSELF defines a status for — an unauthorized or forbidden
/// caller, a method the target does not allow, a precondition that did not hold, a
/// representation the caller already holds, a range nothing can satisfy — keep their own,
/// because each of those statuses states the condition on its own.
pub(crate) const METADATA_REQUEST_REFUSAL_STATUS: u16 = 404;

::std::thread_local! {
    /// Whether the request this thread is answering asked for its target's metadata ALONE.
    ///
    /// A request-scoped note, recorded for EVERY request this service deserializes — a request
    /// that is no `HEAD` records `false` rather than leaving the previous one's note behind —
    /// under the same discipline as the address notes beside it
    /// ([`crate::state::addressed_bucket`]). It exists because the thing this answers
    /// ([`without_unbound_body`]) is handed the OUTPUT and not the request, while whether a
    /// response carries representation metadata for a body it does not send is a fact of the
    /// METHOD.
    static ANSWERING_HEAD_REQUEST: ::std::cell::Cell<bool> = const { ::std::cell::Cell::new(false) };

    /// The HTTP method the request this thread is answering was made with, as it spelled it.
    ///
    /// The same request-scoped note, kept as the VERB rather than as one question about it,
    /// because a refusal of the class HTTP itself defines a status for has to NAME the method
    /// it refused: S3's `MethodNotAllowed` document carries a `<Method>`, and the refusal an
    /// ACL naming an email grantee earns is made where the ACL is judged — a shared validator
    /// handed the grants and not the request (`crate::state::AclRejection`) — so this is where
    /// that answer reads the verb from. Recorded for EVERY request this service deserializes,
    /// so the verb a refusal names is always its own request's.
    static REQUEST_METHOD: ::std::cell::RefCell<Option<String>> =
        const { ::std::cell::RefCell::new(None) };
}

/// The HTTP method the request this thread is answering was made with, or `None` when nothing
/// recorded one — see [`REQUEST_METHOD`].
pub(crate) fn request_method() -> Option<String> {
    REQUEST_METHOD.with(|method| method.borrow().clone())
}

/// Record whether the request now being read asked for its target's metadata alone — see
/// [`ANSWERING_HEAD_REQUEST`] — and the verb it was made with, see [`REQUEST_METHOD`].
fn remember_request_method(method: &str) {
    let head = method.eq_ignore_ascii_case(HEAD_REQUEST_METHOD);
    ANSWERING_HEAD_REQUEST.with(|slot| slot.set(head));
    REQUEST_METHOD.with(|slot| *slot.borrow_mut() = Some(method.to_string()));
}

/// Whether the response now being serialized answers a `HEAD`.
fn answering_head_request() -> bool {
    ANSWERING_HEAD_REQUEST.with(::std::cell::Cell::get)
}

/// `response` with the encryption context the answer reports about its object
/// ([`crate::state::sse_kms::ENCRYPTION_CONTEXT_HEADER`]), for a response whose handler
/// recorded one, and unchanged for every other.
fn with_encryption_context_header(mut response: Response, context: Option<String>) -> Response {
    let Some(context) = context else {
        return response;
    };
    // A value a header map refuses is dropped rather than turning a served response into a
    // transport failure; Base64 text never is.
    let _ = response.headers_mut().try_insert(
        crate::state::sse_kms::ENCRYPTION_CONTEXT_HEADER,
        context,
    );
    response
}

/// `response` re-sent with `status`, keeping every header the serializer wrote, or unchanged
/// for a status no HTTP response can carry (neither of this module's two ever is) or a
/// response whose status is not the 200 the promotion is from.
fn with_status(response: Response, status: u16) -> Response {
    if response.status().as_u16() != 200 {
        return response;
    }
    let Ok(promoted_status) = StatusCode::try_from(status) else {
        return response;
    };
    let headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
    let mut promoted = Response::new(promoted_status, response.into_body());
    for (name, value) in headers {
        // `append`, not `insert`: a header name the serializer wrote twice keeps both of its
        // values, and a value the HTTP layer refuses is dropped rather than turning a served
        // response into a transport failure.
        let _ = promoted.headers_mut().try_append(name, value);
    }
    promoted
}

/// The response headers this model binds to a TIMESTAMP whose `timestampFormat` is
/// `date-time`, which is the format each of them has to go out in.
///
/// `smithy_query(query="shape",shape="ObjectLockRetainUntilDate",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`
/// reports `timestampFormat: date-time` on the shape `GetObject`'s and `HeadObject`'s
/// `x-amz-object-lock-retain-until-date` member targets, and S3 answers that header as an
/// ISO8601 date-time accordingly. Every other timestamp header of this service's responses
/// (`Last-Modified`, `x-amz-abort-date`) targets a shape carrying no such trait, and so goes
/// out in HTTP's own date format.
const DATE_TIME_TIMESTAMP_HEADERS: [&str; 1] = ["x-amz-object-lock-retain-until-date"];

::std::thread_local! {
    /// The instant the answer now being built reports as the end of the addressed version's
    /// retention period, or `None`.
    ///
    /// A request-scoped note, held under the same discipline as the notes above: the handler
    /// records it as the last thing it does, the serializer TAKES it before anything that can
    /// fail, and every request this service deserializes clears whatever this thread may
    /// still hold. It exists because the framework renders that header from a value it has
    /// already reduced to HTTP's own date format, whose resolution is one second — so the
    /// instant has to reach [`with_date_time_timestamp_headers`] from the record itself for
    /// the header to report the date the version is locked to.
    static REPORTED_RETAIN_UNTIL_DATE: ::std::cell::RefCell<Option<::std::time::SystemTime>> =
        const { ::std::cell::RefCell::new(None) };
}

/// Record the instant the answer to this request reports the addressed version's retention
/// period as running to — [`crate::state::ObjectRetention::retain_until`] as the record
/// stands, or `None` for a version carrying no retention, which reports no such header.
pub fn note_reported_retain_until_date(instant: Option<::std::time::SystemTime>) {
    REPORTED_RETAIN_UNTIL_DATE.with(|slot| slot.replace(instant));
}

/// The note for the response now being serialized, TAKEN rather than read, so a note one
/// response left behind can never describe a later one.
fn reported_retain_until_date() -> Option<::std::time::SystemTime> {
    REPORTED_RETAIN_UNTIL_DATE.with(|slot| slot.take())
}

/// Drop whatever note this thread may still hold, called at the START of every request this
/// service deserializes.
fn forget_any_unanswered_retain_until_date() {
    let _ = reported_retain_until_date();
}

/// `response` with every header of [`DATE_TIME_TIMESTAMP_HEADERS`] re-rendered in the
/// `date-time` format the model binds it with, at the WIDTH S3 reports an instant in.
///
/// The rule lives here, once, for the same reason [`with_partial_content_status`] does: the
/// framework's header serializer renders a bound timestamp in HTTP's date format unless the
/// MEMBER itself carries the format trait, and in this model the trait is on the member's
/// TARGET shape — so no handler and no shape declaration can state it, and a header left in
/// the other format is one no client reads as the date the API publishes. Only a header the
/// response actually carries is touched, and a value that does not read back as a date is
/// left exactly as it is rather than dropped.
///
/// `retain_until` is the instant the handler recorded for the retention header
/// ([`note_reported_retain_until_date`]), and that header is rendered from IT rather than
/// from the text the framework wrote: HTTP's date format carries whole seconds, so re-reading
/// that text reports an instant EARLIER than the one the version is locked to whenever that
/// date names a sub-second component. The rendered text is re-read only for a header no
/// handler recorded an instant for.
fn with_date_time_timestamp_headers(
    mut response: Response,
    retain_until: Option<::std::time::SystemTime>,
) -> Response {
    for name in DATE_TIME_TIMESTAMP_HEADERS {
        let Some(rendered) = response.headers().get(name).map(str::to_string) else {
            continue;
        };
        let instant = retain_until
            .filter(|_| name == crate::state::OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER)
            .map(DateTime::from)
            .or_else(|| {
                DateTime::from_str(&rendered, aws_smithy_types::date_time::Format::HttpDate).ok()
            });
        let Some(published) = instant.and_then(as_date_time_header) else {
            continue;
        };
        let _ = response.headers_mut().try_insert(name, published);
    }
    response
}

/// `instant` rendered the way the model's `date-time` format writes one into a HEADER: the RFC
/// 3339 spelling the `date-time` trait names, carrying the instant's OWN sub-second component
/// — `YYYY-MM-DDTHH:MM:SS.mmmZ` for an instant that falls inside a second, and
/// `YYYY-MM-DDTHH:MM:SSZ` for one that falls on a whole second.
///
/// The header REPORTS the instant the record holds, so the resolution it is written at is the
/// record's own rather than a resolution chosen here: an instant a caller stated with a
/// fractional-seconds component names a moment inside a second, and a value re-rendered without
/// that component names an EARLIER moment than the one the version is locked to — which is the
/// one thing a client reading this header to learn when an object becomes deletable must not be
/// told. An instant that falls on a whole second carries no fraction to state, and a
/// fractional-seconds component of zero is not part of the value, so none is written for it.
///
/// The fraction is stated in MILLISECONDS, the resolution S3 writes an instant at
/// ([`as_fixed_width_date_time`] writes those three digits, and is what the instants in a
/// DOCUMENT are written through as well — see [`as_second_resolution_date_time`] for why the
/// two renderings stay separate): anything finer in the stored instant is resolution no answer
/// of this service states.
fn as_date_time_header(instant: DateTime) -> Option<String> {
    match instant.subsec_nanos() / NANOSECONDS_PER_MILLISECOND {
        0 => DateTime::from_secs(instant.secs())
            .fmt(aws_smithy_types::date_time::Format::DateTime)
            .ok(),
        milliseconds => as_fixed_width_date_time(instant, milliseconds),
    }
}

/// How many nanoseconds one millisecond is, for reading the millisecond fraction off an
/// instant's own sub-second component.
const NANOSECONDS_PER_MILLISECOND: u32 = 1_000_000;

/// The instant `instant` names with `milliseconds` as its fraction, in the fixed width S3
/// writes an instant in: the whole seconds the library renders (the calendar is its own) and a
/// three-digit fraction.
fn as_fixed_width_date_time(instant: DateTime, milliseconds: u32) -> Option<String> {
    let whole_seconds = DateTime::from_secs(instant.secs())
        .fmt(aws_smithy_types::date_time::Format::DateTime)
        .ok()?;
    Some(format!(
        "{}.{milliseconds:03}Z",
        whole_seconds.strip_suffix('Z')?
    ))
}

/// The header naming the request a response answers: "`x-amz-request-id`: A value created
/// by Amazon S3 that uniquely identifies the request" (Amazon S3 API Reference, *Common
/// Response Headers*), which every S3 response carries — it is what a client's
/// `ResponseMetadata.RequestId` reports and what an event notification names the call it
/// came of by.
pub(crate) const REQUEST_ID_HEADER: &str = "x-amz-request-id";

/// The second correlation header of that same list: "`x-amz-id-2`: A special token that
/// helps Amazon Web Services troubleshoot problems", reported as
/// `ResponseMetadata.HostId`.
const EXTENDED_REQUEST_ID_HEADER: &str = "x-amz-id-2";
/// The pair a SUCCESS response carries: the one the operation that served the request
/// recorded ([`crate::state::request_ids`]), so an event notification and the response of
/// the call that produced it name the SAME request, or a freshly minted one when nothing
/// recorded any (every operation that publishes no event).
///
/// TAKEN before anything that can fail, so a serializer that errors on its way to a
/// response cannot leave a pair behind for a LATER response on this thread to pick up. An
/// ERROR response's pair is the envelope's own — see `serialize_error`.
fn answering_request() -> crate::state::request_ids::RequestCorrelation {
    crate::state::request_ids::answering()
        .unwrap_or_else(crate::state::request_ids::RequestCorrelation::mint)
}

/// `response` with the two request-correlation headers every S3 response carries, and the
/// `Server` naming the service that produced it — the other header S3 publishes as carried by
/// every response ([`crate::service::server_header`]).
fn with_request_correlation(
    mut response: Response,
    correlation: crate::state::request_ids::RequestCorrelation,
) -> Response {
    // A value a header map refuses is dropped rather than turning a served response into a
    // transport failure; both ids are drawn from characters a header value admits, so
    // neither ever is.
    let _ = response
        .headers_mut()
        .try_insert(REQUEST_ID_HEADER, correlation.request_id);
    let _ = response
        .headers_mut()
        .try_insert(EXTENDED_REQUEST_ID_HEADER, correlation.extended_request_id);
    crate::service::server_header::names_amazon_s3(&mut response);
    response
}

/// `response` — an ERROR envelope — named by a freshly minted correlation pair
/// ([`crate::state::request_ids`]) in both its `<RequestId>` / `<HostId>` elements and its
/// two headers.
///
/// A refusal's envelope carries the same pair of ids a served response does: an
/// `x-amz-request-id` is "a value created by Amazon S3 that uniquely identifies the
/// request" and an `x-amz-id-2` "a special token that helps Amazon Web Services
/// troubleshoot problems" (Amazon S3 API Reference, *Common Response Headers*), and the
/// REST-XML error document mirrors them in `<RequestId>` and `<HostId>`. What a client, a
/// log correlator or a support request reads is the id's SHAPE — the one every S3 response
/// of this emulator is named by, minted in one draw so the two ids name the same request —
/// and not whatever a generic serializer happened to generate, so the ids the inner
/// serializer wrote are replaced wherever it wrote them. The `content-length` it set is
/// corrected rather than left stale, the way [`with_served_root_element`] corrects it.
fn with_envelope_request_correlation(mut response: Response) -> Response {
    let minted = crate::state::request_ids::RequestCorrelation::mint();
    // The ids the inner serializer chose, read back off the headers it wrote them to: they
    // are opaque tokens, so finding them in the document is what locates the two elements
    // carrying them without re-parsing the document.
    let written: Vec<(String, String)> = [
        (REQUEST_ID_HEADER, &minted.request_id),
        (EXTENDED_REQUEST_ID_HEADER, &minted.extended_request_id),
    ]
    .into_iter()
    .filter_map(|(header, replacement)| {
        let written = response.headers().get(header)?;
        // An empty pattern would be found between every pair of characters in the body;
        // the serializer writes neither id empty, and this is what keeps that true.
        (!written.is_empty()).then(|| (written.to_string(), replacement.to_string()))
    })
    .collect();
    if let Some(body) = response.body().bytes() {
        let mut document = String::from_utf8_lossy(body).into_owned();
        for (chosen, minted) in &written {
            document = document.replace(chosen.as_str(), minted.as_str());
        }
        let length = document.len();
        *response.body_mut() = SdkBody::from(document);
        if response.headers().get("content-length").is_some() {
            response
                .headers_mut()
                .insert("content-length", length.to_string());
        }
    }
    with_request_correlation(response, minted)
}

/// `response` with its document's ROOT element named the way the service names it, or
/// `response` unchanged for an operation whose root the model already names correctly (see
/// [`SERVED_OUTPUT_ROOT_ELEMENTS`]).
///
/// The root name appears exactly twice in a document — its start tag and its end tag — and
/// no member of these outputs shares the name, so renaming both occurrences renames the root
/// and nothing else. The `content-length` the serializer set is corrected rather than left
/// stale, the way [`with_attribute_members`] corrects it: a header that disagrees with the
/// body is worse than none.
fn with_served_root_element(mut response: Response, operation_name: &str) -> Response {
    let Some((_, modelled, served)) = SERVED_OUTPUT_ROOT_ELEMENTS
        .iter()
        .find(|(operation, _, _)| *operation == operation_name)
    else {
        return response;
    };
    let Some(body) = response.body().bytes() else {
        return response;
    };
    let document = String::from_utf8_lossy(body)
        .replace(&format!("<{modelled}"), &format!("<{served}"))
        .replace(&format!("</{modelled}>"), &format!("</{served}>"));
    let length = document.len();
    *response.body_mut() = SdkBody::from(document);
    if response.headers().get("content-length").is_some() {
        response
            .headers_mut()
            .insert("content-length", length.to_string());
    }
    response
}

/// `response` with every `@xmlAttribute` member written where the API publishes it, or
/// `response` unchanged when its body carries none.
///
/// A `content-length` the serializer set is corrected rather than left stale: the
/// normalized document is a different length (an element becomes an attribute and a
/// namespace declaration appears), and a header that disagrees with the body is worse
/// than none.
fn with_attribute_members(mut response: Response) -> Response {
    let Some(body) = response.body().bytes() else {
        return response;
    };
    if !XML_ATTRIBUTE_MEMBERS
        .iter()
        .any(|member| holds(body, format!("<{}", member.attribute).as_bytes()))
    {
        return response;
    }
    let Some(document) = elements_as_attributes(body) else {
        return response;
    };
    let length = document.len();
    *response.body_mut() = SdkBody::from(document);
    if response.headers().get("content-length").is_some() {
        response
            .headers_mut()
            .insert("content-length", length.to_string());
    }
    response
}

::std::thread_local! {
    /// The XML DOCUMENT the request this thread is serving carried, for the length of that
    /// one request — see [`spelled_in_request`].
    static REQUEST_DOCUMENT: ::std::cell::RefCell<Option<Vec<u8>>> =
        const { ::std::cell::RefCell::new(None) };
    /// Whether that request carried an `x-amz-object-attributes` header, and with what — see
    /// [`object_attributes_header_as_sent`].
    static OBJECT_ATTRIBUTES_HEADER: ::std::cell::RefCell<Option<String>> =
        const { ::std::cell::RefCell::new(None) };
    /// The HEADER each member of the operation this thread is serving binds its value from —
    /// see [`bound_header`].
    static BOUND_HEADERS: ::std::cell::RefCell<Vec<(String, String)>> =
        const { ::std::cell::RefCell::new(Vec::new()) };
    /// The QUERY PARAMETERS withheld from the codec for the request this thread is serving,
    /// each with the text that request stated it with — see [`withheld_query_value`].
    static WITHHELD_QUERY_VALUES: ::std::cell::RefCell<Vec<(String, String)>> =
        const { ::std::cell::RefCell::new(Vec::new()) };
}

/// Record the query parameters withheld from the codec for the request being read, each with
/// the text it carried.
///
/// Called for EVERY request this service reads, under the same discipline as
/// [`remember_bound_headers`]: the list overwrites whatever the previous request on this
/// thread recorded, so no refusal can read another request's query.
///
/// What a refusal needs it for: a parameter the model makes REQUIRED and the boundary withheld
/// binds no member at all, so the refusal is worded for a member that is MISSING and the
/// violation carries no value to echo — where S3's document for such a parameter names it and
/// echoes the text the caller sent (`crate::service::refused_argument`). The request's own
/// query is the only place that text survives.
fn remember_withheld_query_values(withheld: Vec<(String, String)>) {
    WITHHELD_QUERY_VALUES.with(|note| {
        *note.borrow_mut() = withheld;
    });
}

/// The text the request this thread is serving stated the WITHHELD query parameter
/// `parameter` with, or `None` when that parameter was not withheld from the codec.
///
/// Read under the same discipline as [`spelled_in_request`]: the refusal that reads it is
/// worded in the same stretch of the one dispatch that recorded it.
pub fn withheld_query_value(parameter: &str) -> Option<String> {
    WITHHELD_QUERY_VALUES.with(|note| {
        note.borrow()
            .iter()
            .find(|(withheld, _)| withheld == parameter)
            .map(|(_, value)| value.clone())
    })
}

/// The PAGE BOUNDS this service takes as a QUERY PARAMETER, as S3's refusal of one names the
/// argument it rejected — every count a listing of this service bounds a page by
/// ([`QUERY_PARAMETERS_JUDGED_BY_THE_HANDLER`] is where each is withheld from the codec).
const PAGE_BOUND_PARAMETERS: [&str; 6] = [
    crate::state::MAX_KEYS_ARGUMENT,
    crate::state::MAX_UPLOADS_ARGUMENT,
    crate::state::MAX_PARTS_ARGUMENT,
    crate::state::MAX_BUCKETS_ARGUMENT,
    crate::state::MAX_DIRECTORY_BUCKETS_ARGUMENT,
    crate::state::MAX_ANNOTATION_RESULTS_ARGUMENT,
];

/// The PAGE BOUND the request this thread is serving stated with text that states no count at
/// all, as `(the parameter, the text as sent)` — or `None` for a request stating none, and for
/// one whose bounds are all readable as counts.
///
/// Read off the values WITHHELD from the codec ([`withheld_query_value`]), through the one
/// reading of which text states no integer ([`crate::state::withholds_integer_argument`], with
/// the EMPTY text left out: a bound stated with no text at all bounds no page and such a
/// request is served, which is why it is withheld and not refused).
///
/// What this is for: a listing whose page bound states no count is refused for the PAGE BOUND
/// before any other parameter of the same request — recorded behaviour, and the order the
/// listings themselves judge the pair in (`crate::ops::list_objects_v2`). The handlers answer
/// that refusal for themselves; this is the one place the refusal can also be answered where
/// the BOUNDARY would otherwise speak first about another parameter of the same listing
/// (`crate::service::unreadable_page_bound_refusal` words it).
pub(crate) fn unreadable_page_bound() -> Option<(&'static str, String)> {
    PAGE_BOUND_PARAMETERS.into_iter().find_map(|parameter| {
        let value = withheld_query_value(parameter)?;
        (!value.is_empty() && crate::state::withholds_integer_argument(&value))
            .then_some((parameter, value))
    })
}

/// Record which HEADER each `@httpHeader` member of the operation being served binds its
/// value from, as `(the member as a validation path spells it, the header)`.
///
/// Called for EVERY request this service reads, under the same discipline as
/// [`remember_request_document`]: the list overwrites whatever the previous request on this
/// thread recorded, so no refusal can read another operation's bindings.
///
/// What a refusal needs it for: a [`Violation`] names the MEMBER a value was bound to, and
/// S3 reports a header value it cannot use by naming the HEADER
/// (`crate::service::published_refusal`) — which only the operation's own input schema says,
/// and the service-level refusal seam is handed the violations alone.
fn remember_bound_headers(input_schema: &Schema) {
    let bound: Vec<(String, String)> = input_schema
        .members()
        .iter()
        .filter_map(|member| {
            let header = member.http_header()?;
            Some((
                path::member(member.member_name()?),
                header.value().to_string(),
            ))
        })
        .collect();
    BOUND_HEADERS.with(|note| {
        *note.borrow_mut() = bound;
    });
}

/// The HEADER the member `member` — as a validation path spells it, lowerCamel — binds its
/// value from on the operation this thread is serving, or `None` for a member that binds no
/// header at all (every member of a request document among them).
///
/// Read under the same discipline as [`spelled_in_request`]: the refusal that reads it is
/// worded in the same stretch of the one dispatch that recorded it.
pub fn bound_header(member: &str) -> Option<String> {
    BOUND_HEADERS.with(|note| {
        note.borrow()
            .iter()
            .find(|(bound, _)| bound == member)
            .map(|(_, header)| header.clone())
    })
}

/// Record the `x-amz-object-attributes` header the request this thread is serving carried,
/// `None` for a request that carried none.
///
/// Called for EVERY request this service reads, under the same discipline as
/// [`remember_request_document`]: a `None` overwrites whatever the previous request on this
/// thread recorded, so no refusal can read another request's header.
fn remember_object_attributes_header(header: Option<&str>) {
    let recorded = header.map(str::to_string);
    OBJECT_ATTRIBUTES_HEADER.with(|note| {
        *note.borrow_mut() = recorded;
    });
}

/// The `x-amz-object-attributes` header the request this thread is serving SENT, or `None`
/// when it sent none at all.
///
/// What tells the two requests that state no attribute apart, which is what decides their
/// refusal (`crate::service::published_refusal`): a request that sent NO such header asked for
/// no attributes, and one that sent it EMPTY named an attribute that is not one. The parsed
/// input cannot tell them apart — both bind an empty list — so the request's own headers are
/// what answers it.
///
/// Read under the same discipline as [`spelled_in_request`].
pub fn object_attributes_header_as_sent() -> Option<String> {
    OBJECT_ATTRIBUTES_HEADER.with(|note| note.borrow().clone())
}

/// Record `document` as the XML document the request this thread is serving carried, `None`
/// for a request whose body is not one.
///
/// Called for EVERY request this service reads, under the same discipline as
/// [`crate::state::addressed_bucket`]: a `None` overwrites whatever the previous request on
/// this thread recorded, so no handler can read another request's document.
fn remember_request_document(document: Option<&[u8]>) {
    let recorded = document.map(<[u8]>::to_vec);
    REQUEST_DOCUMENT.with(|note| {
        *note.borrow_mut() = recorded;
    });
}

/// The TEXT the request's own XML document spelled `element` in — the first element of that
/// local name — or `None` for a request that carried no document or no such element.
///
/// What an `<ArgumentValue>` echoes for a value refused inside a request document: S3's
/// `InvalidArgument` names the field it rejected and the value that field CARRIED, and the
/// parsed value has lost its spelling (a timestamp parses to an instant, which can be
/// rendered several ways and is no longer the text the caller sent). A client matching the
/// envelope against what it sent reads the text, so the text is what goes out.
///
/// Read rather than taken: the handler that refuses the value runs in the same stretch of
/// the one dispatch that deserialized the request (`vendor/smithy-server-runtime`'s request
/// walk), and the note is replaced by the next request this thread reads.
pub fn spelled_in_request(element: &str) -> Option<String> {
    REQUEST_DOCUMENT.with(|note| {
        let document = note.borrow();
        element_text(document.as_deref()?, element)
    })
}

/// The WHOLE XML document the request this thread is serving carried, as it arrived, or
/// `None` for a request whose body is not one.
///
/// What a handler judging the DOCUMENT rather than one value in it reads: whether a payload
/// validates against the schema S3 publishes for it is a question about the elements the
/// caller spelled, and the parsed input no longer carries them — a codec reads an element it
/// does not know by ignoring it, so an undeclared one is indistinguishable, after parsing,
/// from a member that was never sent.
///
/// Read under the same discipline as [`spelled_in_request`]: the handler runs in the same
/// stretch of the one dispatch that deserialized the request, and the note is replaced by
/// the next request this thread reads.
pub fn request_document() -> Option<Vec<u8>> {
    REQUEST_DOCUMENT.with(|note| note.borrow().clone())
}

/// Whether `body` carried NO XML document at all: no bytes, or nothing but the layout
/// whitespace that may surround one, which on its own matches no `document` production.
///
/// The ONE reading of that question, so the two places that ask it cannot drift: the
/// well-formedness gate ([`xml_well_formedness_violation`]) leaves such a body to the
/// operation rather than reporting it as a document that is not well-formed, and an operation
/// whose document the model leaves OPTIONAL reads it as a request that sent none.
pub fn carries_no_document(body: &[u8]) -> bool {
    body.iter().all(u8::is_ascii_whitespace)
}

/// Whether the request this thread is serving arrived with a BODY that could be a document:
/// one the request recorded ([`request_document`], which records the body of every request
/// whose operation binds one as its XML payload) carrying anything but layout whitespace.
///
/// `false`, then, for a request that recorded no body at all — one whose operation binds no
/// document, and one whose body did not reach this service as bytes — and for one whose body
/// carries none ([`carries_no_document`]). `true` for every body that DID arrive, whether or
/// not it turns out to be a document the published schema admits: what did not validate is the
/// question its own operation answers, and this one is only whether anything was sent.
///
/// What an operation whose document the model leaves OPTIONAL asks to tell a body that never
/// arrived from one that did: the parsed input cannot, because a codec reads an absent body and
/// an empty container to the same thing.
///
/// Read under the same discipline as [`spelled_in_request`], and so from the stretch of the
/// dispatch that is still on the thread the request was deserialized on — before any `.await`
/// of a handler, which may resume on another worker.
pub fn request_carried_a_document() -> bool {
    request_document()
        .as_deref()
        .is_some_and(|document| !carries_no_document(document))
}

/// The text of the first element of `document` whose name is `element`, read through the
/// same XML reader this module normalizes documents with.
fn element_text(document: &[u8], element: &str) -> Option<String> {
    let mut reader = Reader::from_reader(document);
    let mut inside = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) => {
                inside = start.name().as_ref() == element.as_bytes();
            }
            Ok(Event::Text(text)) if inside => {
                return text.xml10_content().ok().map(|text| text.into_owned())
            }
            Ok(Event::End(_)) => inside = false,
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

/// `path` with every TRAILING slash of the key it addresses written as an escape, or `None`
/// for a path whose key does not end in one — which is every path that needs nothing here.
///
/// An object key is "a sequence of Unicode characters whose UTF-8 encoding is at most 1,024
/// bytes long" (`smithy_query(query="doc",shape="ObjectKey")`), and `/` is one of them: a key
/// may carry slashes anywhere, the trailing position included, which is exactly how the
/// "folder" objects every console and CLI creates are named (`sourc/`). The key is the
/// `{Key+}` greedy label of the request path, so what the client sent after the bucket
/// segment IS the key, decoded once and otherwise verbatim.
///
/// The codec that binds a greedy label matches the path by its SEGMENTS, having trimmed the
/// separators off BOTH ends first, which drops an empty trailing one — so
/// `PUT /<bucket>/sourc/` would bind `sourc` and the write would land on another key, one the
/// client never named. That is a gap in the shared codec, filed as
/// `issues/.../gap-smithy-schema-server-greedy-label-drops-a-trailing-separator.md`; this
/// adapter is what stands in for it until the codec keeps the segment, and should be deleted
/// with it. Escaping the trailing slashes puts them inside the last segment, where the
/// label's own percent-decode turns them back into the slashes the request carried: the key
/// the handler stores is then the key the client addressed, and a read, a listing, a delete
/// and a copy source all name that one key.
///
/// Nothing else about the path changes, and a path whose key carries no trailing slash is
/// left exactly as it arrived.
///
/// `pub(super)`: the ROUTING seam resolves a request whose key is made only of separators from
/// this same escaped address (`super::EmulatedService::override_operation`), so the path a
/// route is matched on and the path its labels bind from cannot disagree.
pub(super) fn key_trailing_slashes_escaped(path: &str) -> Option<String> {
    let (bucket, key) = path.strip_prefix('/')?.split_once('/')?;
    if !key.ends_with('/') {
        return None;
    }
    let kept = key.trim_end_matches('/');
    let escaped = ESCAPED_PATH_SEPARATOR.repeat(key.len() - kept.len());
    Some(format!("/{bucket}/{kept}{escaped}"))
}

/// The separator [`key_trailing_slashes_escaped`] writes as an escape, in the one spelling
/// the codec's percent-decode reads back as a slash: left literal it would be read as the end
/// of the path rather than as part of the key.
const ESCAPED_PATH_SEPARATOR: &str = "%2F";

/// The escape a SPACE travels in a request path as.
const ESCAPED_SPACE: &str = "%20";

/// `path` with every RAW `+` written as the escape of the space it stands for, or `None` for a
/// path carrying none — which is every path that needs nothing here.
///
/// A `+` that arrives unescaped in a request target's path is read by Amazon S3 as a SPACE:
/// the canonical URI its signature is taken over carries that space
/// ([`super::sigv4`] builds it from this same reading), and so does the object key the request
/// addresses — which is why a presigned upload of a key carrying a `+` that a client sent
/// unescaped lands on the key with a space in it. A `+` the client DID escape (`%2B`) is an
/// escape like any other and is left exactly as it arrived, so a key that really carries a `+`
/// round-trips.
///
/// `pub(super)`: the canonical URI and the key the request binds are two readings of one path,
/// so both are taken from here and cannot disagree.
pub(super) fn raw_plus_as_space(path: &str) -> Option<String> {
    path.contains('+')
        .then(|| path.replace('+', ESCAPED_SPACE))
}

/// The OBJECT a request addresses, read off its PATH-STYLE path and its query string: the
/// `{Key+}` label below the bucket segment, decoded the way the codec decodes a path label,
/// and the `versionId` parameter when the request carries one. `None` for a path that
/// addresses a bucket or the service root, which names no object at all.
///
/// What the `<Key>` / `<VersionId>` of an object-scoped error document is written from (see
/// [`crate::scaffolded`]), so one request's address is read once, here, rather than per
/// handler. The decode and the query read are the ones [`super::sigv4`] already owns, so a
/// request's address is read one way wherever it is read.
///
/// `pub(super)`: the request-metric fold reads the object a counted request addressed through
/// this same one ([`super::request_metrics`]), so the key a filter is judged against is the
/// key the request's own answer was named by.
pub(super) fn addressed_object(
    path: &str,
    query: &str,
) -> Option<crate::state::addressed_bucket::AddressedObject> {
    let (_, key) = path.trim_start_matches('/').split_once('/')?;
    if key.is_empty() {
        return None;
    }
    // A raw `+` in the path is the SPACE it stands for, read the one way this service reads it
    // ([`raw_plus_as_space`]).
    let key = raw_plus_as_space(key).unwrap_or_else(|| key.to_string());
    Some(crate::state::addressed_bucket::AddressedObject {
        key: super::sigv4::percent_decoded(&key),
        version_id: super::sigv4::query_parameter(query, VERSION_ID_PARAMETER),
    })
}

/// The query parameter a request names one stored version of an object by — the
/// `@httpQuery` every operation that takes a version binds it from
/// (`smithy_query(query="operation",operation="GetObject")` reports
/// `VersionId: {httpQuery: "versionId"}`).
const VERSION_ID_PARAMETER: &str = "versionId";

/// The query parameter a request names the multipart upload it addresses by — the
/// `@httpQuery` every operation that takes one binds it from
/// (`smithy_query(query="operation",operation="CompleteMultipartUpload")` reports
/// `UploadId: {httpQuery: "uploadId"}`).
const UPLOAD_ID_PARAMETER: &str = "uploadId";

/// `response` describing its body as the JSON document it is — see
/// [`JSON_PAYLOAD_OUTPUT_OPERATIONS`]. Only the header changes; the body the handler
/// answered with is untouched.
fn with_json_payload_content_type(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert("content-type", JSON_PAYLOAD_CONTENT_TYPE);
    response
}

/// `response` with no body at all when the operation's output binds NOTHING to one.///
/// An output every member of which goes out in a response HEADER (or as the response
/// status) leaves no document to send, and S3 sends none: `PutObject` answers 200 with an
/// empty payload and its result — the stored object's `ETag`, the `x-amz-version-id` of
/// the version it created — in those headers (Amazon S3 API Reference, *PutObject* sample
/// response, whose body is `Content-Length: 0`). The framework's generic restXml
/// serializer always opens the output shape's element, so unaided such an operation
/// answers an empty envelope (`<PutObjectOutput></PutObjectOutput>`): a document the API
/// does not send, and one in which a client that reads the response DOCUMENT for the
/// write's result finds none of it.
///
/// The `content-type` goes with the document it described. A media type is a statement
/// ABOUT a body — "any HTTP/1.1 message containing an entity-body SHOULD include a
/// `Content-Type` header field defining the media type of that body" (RFC 2616 §7.2.1) — so a
/// response that sends none carries no such header, and the one the generic serializer
/// derived for the envelope it no longer sends is dropped with it. A client that reads a
/// media type as "there is a document here" otherwise parses an empty body and fails out of a
/// SUCCESS: that is what a write answers 200 with nothing in it.
///
/// A `HEAD` is the one request that answers no body and still DESCRIBES one. "The HEAD method
/// is identical to GET except that the server MUST NOT send content in the response … The
/// server SHOULD send the same header fields in response to a HEAD request as it would have
/// sent if the request method had been GET" (RFC 9110 §9.3.2), so the media type such a
/// response carries is the one the corresponding `GET` would have described its body by — the
/// media type of a representation that exists and was not sent, rather than a statement about
/// this response's absent body. A metadata read of a BUCKET is answered the media type a read
/// of that bucket answers (this service's documents are XML), and a metadata read of an OBJECT
/// the stored object's own, through the `ContentType` member bound to that header
/// (`smithy_query(query="operation",operation="HeadObject")` reports
/// `ContentType: {httpHeader: "Content-Type"}`). A client that treats `content-type` as its
/// dispatch key otherwise sees an untyped answer from a bucket-existence probe and cannot
/// handle it alongside the rest of this surface. Every other header the serializer wrote is
/// left exactly as it wrote it, which is what makes a HEAD's headers worth reading at all.
///
/// Keyed on the output SCHEMA rather than on the operation, so every operation whose
/// result is entirely header-bound answers the same way and no new one has to be added
/// here. An output with a payload member or any member written into the envelope is
/// untouched — its body IS the response.
fn without_unbound_body(
    mut response: Response,
    output_schema: &Schema,
    head_request: bool,
) -> Response {
    let binds_nothing = output_schema.members().iter().all(|member| {
        member.http_header().is_some()
            || member.http_prefix_headers().is_some()
            || member.http_response_code().is_some()
    });
    if !binds_nothing {
        return response;
    }
    *response.body_mut() = SdkBody::empty();
    if !head_request && !binds_content_type(output_schema) {
        response.headers_mut().remove(CONTENT_TYPE_HEADER);
    }
    response
}

/// Whether `output_schema` binds a member to the `content-type` response header — the one
/// thing that makes a media type part of an operation's RESULT rather than a description of
/// the body the serializer wrote. Compared case-insensitively, because a header name is
/// (`HeadObject` spells the binding `Content-Type`).
fn binds_content_type(output_schema: &Schema) -> bool {
    output_schema.members().iter().any(|member| {
        member
            .http_header()
            .is_some_and(|header| header.value().eq_ignore_ascii_case(CONTENT_TYPE_HEADER))
    })
}

/// The fraction every instant S3 writes into a document carries: no milliseconds at all,
/// because the instants it records have one-second resolution (see
/// [`as_second_resolution_date_time`]) and the width is fixed at three digits
/// ([`as_fixed_width_date_time`] writes them).
const SECOND_RESOLUTION_MILLISECONDS: u32 = 0;

/// The elements a response DOCUMENT of this service reports an instant in.
///
/// The generated schemas carry an operation's own members and not the shapes they reach, so
/// which elements a document reports a timestamp in cannot be walked at serialization time;
/// the catalog lives here instead, and `tests/all/bucket_create_list_and_tagging_contracts.rs`
/// re-derives it from the model — every `timestamp` member of an operation OUTPUT and of the
/// shapes those outputs reach, under the element name restXml writes it with — so a model
/// update that reports another instant cannot quietly keep the framework's rendering of it.
///
/// A timestamp the CALLER sent and the service stored is here too, for the reason every other
/// one is: the form is a property of the DOCUMENT S3 writes rather than of where the instant
/// came from, so a lifecycle rule's `Date` reads back in the same fixed-width form a bucket's
/// `CreationDate` does, however the request that stored it happened to spell it.
pub const DOCUMENT_TIMESTAMP_ELEMENTS: &[&str] = &[
    "CreationDate",
    "Date",
    "Expiration",
    "Initiated",
    "LastModified",
    "RestoreExpiryDate",
    "RetainUntilDate",
];

/// Whether `output_schema`'s response body is one of this service's XML DOCUMENTS.
///
/// An output whose `@httpPayload` member is a SCALAR (a blob or a string) IS its body: an
/// object's own bytes, or a bucket policy's JSON, neither of which is a document of this
/// service's and neither of which may be rewritten, whatever text it happens to carry.
fn answers_xml_document(output_schema: &Schema) -> bool {
    !output_schema
        .members()
        .iter()
        .any(|member| member.http_payload().is_some() && !is_structured_shape(member))
}

/// Whether `schema`'s target is a shape a document is written FOR, rather than a scalar
/// bound to the raw body.
fn is_structured_shape(schema: &Schema) -> bool {
    matches!(
        schema.shape_type(),
        ShapeType::Structure | ShapeType::Union | ShapeType::List | ShapeType::Map
    )
}

/// `response` with every instant its document reports rendered the way Amazon S3 renders
/// one: the fixed-width ISO-8601 form `YYYY-MM-DDTHH:MM:SS.000Z` — whole seconds, and the
/// three-digit fraction S3's own values carry.
///
/// S3 records an instant at one-second resolution and reports it at that one width wherever
/// it appears — a bucket's `CreationDate`, an object's `LastModified`, an upload's
/// `Initiated` — so the form is a property of this service's wire rather than of one
/// operation, and a client that reads S3's fixed-width timestamp (or compares one by shape)
/// rejects any other width. The framework's serializer renders a timestamp at whatever
/// resolution the VALUE carries and drops trailing zeros from its fraction, which for an
/// instant taken from the clock is a microsecond form no S3 response has.
///
/// Scoped twice over, so nothing but an instant is ever touched: only a response whose body
/// is one of this service's documents is read at all ([`answers_xml_document`]), only the
/// elements the model reports a timestamp in are looked for
/// ([`DOCUMENT_TIMESTAMP_ELEMENTS`]), and only text that reads back as an instant is
/// rewritten. A `content-length` the serializer set is corrected rather than left
/// stale, the way [`with_served_root_element`] corrects it.
fn with_second_resolution_timestamps(mut response: Response, output_schema: &Schema) -> Response {
    if !answers_xml_document(output_schema) {
        return response;
    }
    let Some(body) = response.body().bytes() else {
        return response;
    };
    let mut document = String::from_utf8_lossy(body).into_owned();
    let mut rewritten = false;
    for element in DOCUMENT_TIMESTAMP_ELEMENTS {
        if let Some(rendered) = with_second_resolution_text(&document, element) {
            document = rendered;
            rewritten = true;
        }
    }
    if !rewritten {
        return response;
    }
    let length = document.len();
    *response.body_mut() = SdkBody::from(document);
    if response.headers().get("content-length").is_some() {
        response
            .headers_mut()
            .insert("content-length", length.to_string());
    }
    response
}

/// `document` with the text of every `element` that reads back as an instant re-rendered by
/// [`as_second_resolution_date_time`], or `None` when nothing changed.
///
/// The text of an element is the run between its start and end tags, and an instant carries
/// no markup, so the run is read without a parser; text that does NOT read back as an
/// instant is left exactly as it is.
fn with_second_resolution_text(document: &str, element: &str) -> Option<String> {
    let open = format!("<{element}>");
    // A document that does not carry the element at all is left alone without copying it:
    // the catalog is walked for every response, and most responses report no instant.
    if !document.contains(&open) {
        return None;
    }
    let close = format!("</{element}>");
    let mut rendered = String::with_capacity(document.len());
    let mut rest = document;
    let mut changed = false;
    while let Some(start) = rest.find(&open) {
        let after_open = start + open.len();
        let Some(text_length) = rest.get(after_open..).and_then(|tail| tail.find(&close)) else {
            break;
        };
        let text = rest.get(after_open..after_open + text_length)?;
        rendered.push_str(rest.get(..after_open)?);
        match as_second_resolution_date_time(text) {
            Some(instant) => {
                changed |= instant != text;
                rendered.push_str(&instant);
            }
            None => rendered.push_str(text),
        }
        rest = rest.get(after_open + text_length..)?;
    }
    rendered.push_str(rest);
    changed.then_some(rendered)
}

/// The instant `text` names, rendered the way S3 writes one into a document, or `None` for
/// text that does not read back as an ISO-8601 instant at all.
///
/// The width is the one [`as_fixed_width_date_time`] writes, and the fraction is the three
/// zero digits S3's own document values carry: S3 records the instants a document reports at
/// ONE-SECOND resolution — a bucket's creation date, an object's last-modified date — so every
/// one of them ends in `.000Z`. Anything finer in the value is resolution the service does not
/// keep, so it is dropped rather than reported.
fn as_second_resolution_date_time(text: &str) -> Option<String> {
    let instant = DateTime::from_str(text, aws_smithy_types::date_time::Format::DateTime).ok()?;
    as_fixed_width_date_time(instant, SECOND_RESOLUTION_MILLISECONDS)
}

/// The `ServerProtocol` walk this module's rules are applied by — the request read and the
/// answer written (see [`protocol`]). Its one implementation is for the type declared here, so
/// nothing of it is re-exported: the seam is reached through that type.
mod protocol;

#[cfg(test)]
mod tests;
