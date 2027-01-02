// SPDX-License-Identifier: CC0-1.0

//! @op ScanSbom
//!
//! Scans a submitted CycloneDX 1.5 SBOM against the advisory data held in
//! [`crate::state`] and answers the vulnerability report for it.
//!
//! The whole operation is: parse the document, refuse anything that is not a
//! CycloneDX 1.5 BOM, resolve each `components[]` entry to a package coordinate
//! (purl ecosystem + the distribution that ecosystem scopes its packages by,
//! where it scopes them by one + ecosystem-canonical name + version), look that
//! coordinate up in the state's advisory index, and render the matched
//! advisories — plus
//! the scan summary and the components nothing could be concluded about — in
//! the requested `outputFormat`. Nothing in the report is a literal: every
//! rating, CWE and fixed-in version is a field of the matched
//! [`crate::state::VulnRecord`], every count is a total over the matched set,
//! and every `affects[].ref` is a `bom-ref` this scan assigned to a component
//! of the report.
//!
//! The request's other members are read as the statements about the REPORT they
//! are, each in both of its states: `truncated` answers every vulnerability as
//! its own id and the components it affects ALONE
//! ([`VulnerabilityDetail`]), `scanDuplicates` decides whether an entry the
//! submitted document identifies as a duplicate of an earlier one — one that
//! resolves to the same package coordinate — is scanned at all
//! ([`duplicate_component_refs`]), and `useVendorAdvisories` decides which of a
//! vulnerability's publications the report NAMES it by, the vendor advisory the
//! package's own distribution published for it where it published one or the
//! vulnerability-database id otherwise ([`AdvisoryIdentity`]). Each defaults to
//! the value its own
//! documentation states, and all are part of the identity a repeat of this
//! `@idempotent` scan resolves against ([`crate::state::ScanOptions`]), because
//! a request that would be answered a different report is not a repeat of this
//! one.
//!
//! Those assigned refs hold the uniqueness rule CycloneDX states for the
//! member, on the ANSWER as well as on the input: a document is refused for
//! naming two components by one ref ([`collect_component_refs`]) and for naming
//! two of the elements the report KEEPS by one ref ([`ReportRefs::carried_over`],
//! which the report cannot rename), and the report in turn names every ref it
//! mints past the refs it carries over from the submitted document
//! ([`ReportRefs`]), so one ref of the answered document names exactly one
//! element of it.
//!
//! The report ADDS to the submitted document rather than restating it, so a
//! member it is built from that carries a JSON type CycloneDX does not allow
//! there is refused with the same `ValidationException` a mistyped `components`
//! gets ([`validate_report_members`]) — a value of the wrong type cannot carry
//! the scan's own data beside it, and a report that wrote the scan's data in its
//! place would state the caller sent something it did not. The members the scan
//! reads a VALUE off are refused by the same rule ([`submitted_string`]): one of
//! the wrong type is not a value that member can hold, and reading it as absent
//! would resolve a component on a coordinate the caller never submitted.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request.
//! Reach the store through [`crate::state::service_state`] and read and write it
//! through the guard it hands back.
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata
//! only; this handler reads it for the presented access key id it stamps on the
//! audit record a completed scan emits.
//!
//! ## Authorization
//!
//! AWS decides a signed call against the CALLING principal's identity-based IAM
//! policies before the service acts on the request, so this handler asks
//! [`crate::service::authorization`] FIRST — before the submitted document is
//! read, and with the resource built from the request alone — and answers the
//! modeled `AccessDeniedException` (HTTP 403) with IAM's own sentence when no
//! readable policy grants `inspector-scan:ScanSbom`. A refused call carries no
//! `sbom` member and leaves no scan behind. The decision, the documents it is
//! taken from and the wording all live in that module and the shared evaluator
//! behind it; nothing of either is spelled here.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `ScanSbom`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-inspectorscan-inspectorscan/smithy-model/com-amazonaws-inspectorscan-inspectorscan.json")
//! ```
//!
//! Scans a provided CycloneDX 1.5 SBOM and reports on any vulnerabilities discovered in
//! that SBOM. You can generate compatible SBOMs for your resources using the Amazon
//! Inspector SBOM generator. The output of this action reports NVD and CVSS scores when NVD
//! and CVSS scores are available. Because the output reports both scores, you might notice
//! a discrepency between them. However, you can triage the severity of either score
//! depending on the vendor of your choosing.
//!
//! ## Input
//!
//! * `outputFormat` (OutputFormat, one of: CYCLONE_DX_1_5 | INSPECTOR | INSPECTOR_ALT) — The
//!   output format for the vulnerability report.
//! * `sbom` (Sbom) **required** — The JSON file for the SBOM you want to scan. The SBOM must
//!   be in CycloneDX 1.5 format. This format limits you to passing 5000 components before
//!   throwing a ValidException error.
//! * `truncated` (Truncated) — Specifies whether to return only the ID and affected
//!   components for each vulnerability. The default is false.
//! * `scanDuplicates` (ScanDuplicates) — Specifies whether to scan components that the SBOM
//!   identifies as duplicates. If true, the scan includes them. If false or not set, the scan
//!   skips them.
//! * `useVendorAdvisories` (UseVendorAdvisories) — Specifies whether to return vendor advisory
//!   IDs as vulnerabilities when available. Currently supported for Amazon Linux 2023 only.
//!   The default is false.
//!
//! ## Output
//!
//! * `sbom` (Sbom) — The vulnerability report for the scanned SBOM.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You do not have sufficient access to perform this
//!   action.
//! * `InternalServerException` (HTTP 500) — The request processing has failed because of an
//!   unknown error, exception or failure.
//! * `ThrottlingException` (HTTP 429) — The request was denied due to request throttling.
//! * `ValidationException` (HTTP 400) — The request has failed validation due to missing
//!   required fields or having invalid inputs.

#[allow(unused_imports)]
use super::types::*;

// The refusal body this operation answers an unscannable document with. The glob above
// also carries a `ValidationException`, rendered from the model with every member the
// model declares; this explicit import shadows it with the one declared as the service
// puts the shape on the wire — `message` and nothing else — in a module no model update
// rewrites. See [`crate::service::types_local::validation_exception_wire`].
use crate::service::types_local::validation_exception_wire::{
    ValidationException, SCHEMA_VALIDATION_EXCEPTION,
};

use crate::state::{OutputFormat, ScanOptions, ScanRecord, VulnRecord};
use aws_smithy_types::{Document, Number};
use serde_json::{json, Map, Value};
use sha2::Digest;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ScanSbomError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-inspectorscan-inspectorscan.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ScanSbomError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.inspectorscan#ScanSbom")]
#[derive(Debug)]
pub enum ScanSbomErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::scan_sbom::ScanSbomError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ScanSbomError = crate::scaffolded::Scaffolded<ScanSbomErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ScanSbomErrorModeled> for ScanSbomError {
    fn from(modeled: ScanSbomErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

// ---------------------------------------------------------------------------
// Documented limits and constants
// ---------------------------------------------------------------------------

/// The maximum number of components one scan may carry, counting EVERY entry
/// of the component tree (a CycloneDX assembly may nest `components[]`), not
/// just the top level.
///
/// 5000 is what the service ENFORCES: a document of exactly this many components
/// is scanned and one more is refused. It is also what the `sbom` member's own
/// modeled documentation now states ("This format limits you to passing 5000
/// components before throwing a ValidException error",
/// `smithy_query(query="shape",shape="ScanSbomRequest")`), so the limit stated in
/// the refusal, the limit checked here and the model all name one number.
const MAX_COMPONENTS: usize = 5000;

/// The deepest `components[]` nesting one scan resolves. A CycloneDX assembly
/// tree is shallow; this bounds the recursive walk over caller-chosen input.
const MAX_COMPONENT_NESTING: usize = 16;

/// The longest `bom-ref` a component may carry.
///
/// CHOSEN, not documented: CycloneDX states no length for `bom-ref` (it is a
/// document-local identifier, and a `urn:uuid:` one is 45 characters), so this
/// is an emulator bound, set well above any identifier a generator emits. It is
/// what keeps one request's allocation bounded: see [`submitted_bom_ref`].
const MAX_BOM_REF_LEN: usize = 512;

/// The deepest JSON nesting a submitted `sbom` document may carry.
///
/// `sbom` is a Smithy `document` — arbitrary caller-supplied JSON — and both
/// conversions below walk it recursively, so the depth is bounded and a deeper
/// document is refused with a `ValidationException` rather than risking the
/// thread stack. A CycloneDX 1.5 BOM needs only a handful of levels.
const MAX_SBOM_DEPTH: usize = 64;

/// Extra depth the rendered report may add over the document it was built from
/// (the `vulnerabilities[]` subtree this operation appends is a fixed four
/// levels deep).
const REPORT_DEPTH_HEADROOM: usize = 8;

/// The only `bomFormat` this operation accepts, per the `sbom` member's docs
/// ("The SBOM must be in CycloneDX 1.5 format") and the CycloneDX specification,
/// which fixes `bomFormat` to this literal.
const CYCLONEDX_BOM_FORMAT: &str = "CycloneDX";

/// The only CycloneDX `specVersion` this operation accepts, per the same doc
/// sentence.
const CYCLONEDX_SPEC_VERSION: &str = "1.5";

/// The values CycloneDX 1.5 allows for a component's required `type` member —
/// the specification's `classification` enumeration, in its own order.
///
/// A `components[]` entry whose `type` is absent or outside this list is not a
/// CycloneDX 1.5 component, so the document is refused rather than scanned.
///
/// ONE table, read by every component form through
/// [`submitted_component_type`], so a classification added here reaches a
/// `components[]` entry and a carried-over tool entry together instead of one
/// of them still deciding the same member by the old list.
const CYCLONEDX_COMPONENT_TYPES: &[&str] = &[
    "application",
    "framework",
    "library",
    "container",
    "platform",
    "operating-system",
    "device",
    "device-driver",
    "firmware",
    "file",
    "machine-learning-model",
    "data",
];

/// How a CVSS vector states the specification version it is written in: the
/// version follows this literal and is terminated by [`CVSS_VECTOR_SEPARATOR`],
/// per the CVSS specification's own vector-string grammar.
const CVSS_VECTOR_PREFIX: &str = "CVSS:";

/// The character separating a CVSS vector string's fields, and so the one
/// terminating the version its prefix states.
const CVSS_VECTOR_SEPARATOR: char = '/';

/// The CVSS notations a vector's version prefix can state: each specification
/// version as the vector spells it, paired with the method value the CycloneDX
/// 1.5 schema enumerates for that version.
///
/// ONE table, read by both report forms through [`cvss_notation`], so a notation
/// added here reaches the CycloneDX `ratings[].method` and the Inspector-native
/// `version` together instead of one form rating a vector the other drops.
const CVSS_NOTATIONS: &[(&str, &str)] = &[("4.0", "CVSSv4"), ("3.1", "CVSSv31"), ("3.0", "CVSSv3")];

/// The notation a CVSS vector is written in — its specification version and the
/// CycloneDX method spelling of that version — or `None` when the vector states
/// no version this recognises.
fn cvss_notation(vector: &str) -> Option<(&'static str, &'static str)> {
    let stated = vector.strip_prefix(CVSS_VECTOR_PREFIX)?;
    CVSS_NOTATIONS.iter().copied().find(|(version, _)| {
        stated
            .strip_prefix(version)
            .is_some_and(|rest| rest.starts_with(CVSS_VECTOR_SEPARATOR))
    })
}

/// The CycloneDX `vulnerability.ratings[].method` for a CVSS vector, read from
/// the vector's own version prefix. The returned values are the method values
/// the CycloneDX 1.5 schema enumerates; a vector in a notation this does not
/// recognise is reported as `other` rather than mislabelled.
fn cvss_method(vector: &str) -> &'static str {
    cvss_notation(vector).map_or("other", |(_, method)| method)
}

/// The CVSS specification version a vector is written in, or `None` when the
/// vector names none.
fn cvss_version(vector: &str) -> Option<&'static str> {
    cvss_notation(vector).map(|(version, _)| version)
}

/// The namespace Amazon Inspector uses for the CycloneDX `properties` it adds to
/// a scanned BOM.
const INSPECTOR_PROPERTY_NAMESPACE: &str = "amazon:inspector:sbom_scanner";

/// The rating source Amazon Inspector reports its own adjusted score under.
const INSPECTOR_RATING_SOURCE: &str = "Amazon Inspector";

/// The scoring vendor an exploit-probability rating is reported under: the
/// Exploit Prediction Scoring System, whose score is a probability in `0.0..=1.0`
/// rather than a 0-10 severity.
const EPSS_RATING_SOURCE: &str = "EPSS";

/// The CycloneDX `ratings[].method` an EPSS rating is reported under.
///
/// The CycloneDX 1.5 schema enumerates the scoring methods it names
/// (`CVSSv2`, `CVSSv3`, `CVSSv31`, `CVSSv4`, `OWASP`, `SSVC`, `other`); EPSS is
/// not among them, so the schema's own catch-all is what the method is, rather
/// than a value the schema does not allow there.
const EPSS_RATING_METHOD: &str = "other";

/// The `name` the scanning service reports itself under in the CycloneDX
/// report's `metadata.tools.services`.
const SCANNER_SERVICE_NAME: &str = "Amazon Inspector Scan SBOM API";

/// WHY a scan drew no conclusion about a component: the skip condition that
/// fired for it, which is what the report tells the caller so it can act on the
/// difference.
///
/// The two conditions are not interchangeable. A purl that names no package the
/// scanner looks up is a permanent gap — nothing in that ecosystem, or under
/// that half-stated coordinate, can ever be ruled on, so the caller must state
/// the coordinate differently or scan it elsewhere — while a package the
/// advisory data holds no rule for is in scope and simply matched nothing. The
/// condition is decided per component, from the component's own resolved
/// coordinate, so one scan reports both where a document carries both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SkipReason {
    /// The component's purl does not name a package the scanner can look up:
    /// its ecosystem is outside [`SCANNED_ECOSYSTEMS`], or the coordinate
    /// carries no `namespace` where that ecosystem's packages are named with
    /// one ([`Namespace::Required`]).
    UnsupportedPurlNamespace,
    /// The purl names a package the scanner scans for, but the advisory data
    /// holds no rule for this package coordinate.
    NoSupportedRules,
}

impl SkipReason {
    /// The sentence this condition is reported as — fixed text, with no part
    /// taken from the component: the entry's `purl` is what names the component
    /// the sentence is about.
    ///
    /// One source for both renderings of one decision: the Inspector report's
    /// `messages[].info_message` and the component's CycloneDX
    /// `…:info` property, which therefore cannot disagree.
    fn info_message(self) -> &'static str {
        match self {
            Self::UnsupportedPurlNamespace => "Component skipped: unsupported purl namespace.",
            Self::NoSupportedRules => "Component skipped: no supported rules found.",
        }
    }
}

/// Why the scan drew no conclusion about `component`, or `None` when it was
/// ruled on (the advisory data holds rules for its package, whether or not this
/// release fell inside an affected range).
fn skip_reason(
    store: &crate::state::ComAmazonawsInspectorscanInspectorscanState,
    component: &ScannedComponent,
) -> Option<SkipReason> {
    // Whether the purl names a package the scanner looks up AT ALL is settled
    // first, and against the scanner's own coverage rather than against what the
    // advisory data happens to hold: a coordinate the scanner cannot resolve
    // holds no rules for exactly that reason, and reporting it as merely
    // rule-less would tell the caller to look for a rule that can never exist.
    // A component carrying no `purl` names no coordinate at all — there is no
    // ecosystem or namespace to judge — so it falls through to the lookup below.
    if component.purl.is_some() && !resolves_to_a_scanned_package(component) {
        return Some(SkipReason::UnsupportedPurlNamespace);
    }
    if !store.has_supported_rules(
        &component.package_type,
        component.distribution(),
        &component.package_name,
    ) {
        return Some(SkipReason::NoSupportedRules);
    }
    None
}

/// Does `component`'s purl name a package in an ecosystem this scanner scans?
///
/// Two conditions, both about the coordinate rather than about the advisory
/// data: the ecosystem is one of [`SCANNED_ECOSYSTEMS`], and the coordinate
/// carries the `namespace` that ecosystem names its packages with (see
/// [`Namespace`]).
fn resolves_to_a_scanned_package(component: &ScannedComponent) -> bool {
    match scanned_ecosystem(&component.package_type) {
        None => false,
        Some((_, Namespace::Required)) => component.purl_namespace.is_some(),
        Some((_, Namespace::Optional)) => true,
    }
}

/// Which components of the submitted document are DUPLICATES of an earlier one
/// — the entries a scan looks at only when the request asks it to
/// (`scanDuplicates`).
///
/// What a CycloneDX document identifies two of its entries as the same package
/// BY is the package coordinate they resolve to: `bom-ref` is required to be
/// unique within a document, so it identifies nothing across entries, while the
/// coordinate — the purl ecosystem, the distribution that ecosystem scopes its
/// packages by, the ecosystem-canonical name and the resolved release — is what
/// a component is looked up and ruled on by. Every entry past the FIRST that
/// resolves to a coordinate an earlier entry already resolved to is therefore a
/// duplicate of that entry, and a first occurrence never is one, so skipping
/// the duplicates still rules on every distinct package the document carries.
///
/// The coordinate is folded exactly as the advisory lookup folds it — its
/// ecosystem, distribution and name through [`crate::state::lookup_key`] and
/// its release through [`crate::state::release_key`], the same reduction
/// [`crate::state::version_in_range`] matches an advisory's bounds against — so
/// two entries are one package here exactly when the lookup would read them as
/// one. A release an SBOM spells with a `v` prefix, a Debian epoch or a
/// distribution release suffix is therefore the release it decorates, since the
/// lookup matches it against the identical advisory set.
/// The returned refs are the ones this scan ASSIGNED
/// ([`ScannedComponent::bom_ref`]), which is how every other per-component
/// decision of the report names a component.
fn duplicate_component_refs(components: &[ScannedComponent]) -> BTreeSet<String> {
    let mut seen: BTreeSet<(String, String, String, crate::state::ResolvedRelease)> =
        BTreeSet::new();
    let mut duplicates: BTreeSet<String> = BTreeSet::new();
    for component in components {
        let (package_type, distribution, package_name) = crate::state::lookup_key(
            &component.package_type,
            component.distribution(),
            &component.package_name,
        );
        let coordinate = (
            package_type,
            distribution,
            package_name,
            crate::state::release_key(&component.version),
        );
        if !seen.insert(coordinate) {
            duplicates.insert(component.bom_ref.clone());
        }
    }
    duplicates
}

/// How much a report says about each vulnerability it reports — the request's
/// `truncated` member.
///
/// The choice is per REQUEST and applies to every vulnerability node of every
/// report form, because it is a statement about what the caller wants back
/// rather than about any one match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VulnerabilityDetail {
    /// The whole projection of the matched advisory onto the component it was
    /// matched against — what a request that asks for no truncation is
    /// answered, and so the default.
    Full,
    /// Only the vulnerability's own id and the components of the report it
    /// affects; everything the node otherwise says ABOUT the vulnerability (its
    /// title, description, publisher, CWEs, ratings, scores, vendor data and
    /// remediation) is left out.
    IdAndAffectedComponents,
}

impl VulnerabilityDetail {
    /// The detail a request carrying `truncated` asks for. The member is
    /// optional and documented to default to false, so a request that states
    /// nothing is answered the untruncated report.
    fn of(truncated: bool) -> Self {
        if truncated {
            Self::IdAndAffectedComponents
        } else {
            Self::Full
        }
    }
}

/// The prefix of the document-local `bom-ref` a scan assigns every component of
/// the report (`comp-1`, `comp-2`, …).
const COMPONENT_REF_PREFIX: &str = "comp-";

/// What separates the spelling a ref the scan mints prefers from the ordinal
/// that distinguishes it, where the report already names something by that
/// spelling ([`ReportRefs::vulnerability`]).
const REF_ORDINAL_SEPARATOR: char = '-';

/// The CWE a malicious-package detection is classified under: CWE-506,
/// "Embedded Malicious Code". A matched advisory carrying it reports a package
/// that is itself malicious rather than a defect in an otherwise legitimate
/// release, and a scan summarises the two separately.
const CWE_EMBEDDED_MALICIOUS_CODE: u32 = 506;

// ---------------------------------------------------------------------------
// Modeled failures
// ---------------------------------------------------------------------------

/// The fixed text an input-SBOM refusal's `message` opens with. What follows it
/// is the condition that failed, one clause per [`SbomDefect`].
const SBOM_VALIDATION_PREFIX: &str = "Input SBOM failed validation: ";

/// The request's own member naming the format a report is asked in.
const OUTPUT_FORMAT_MEMBER: &str = "outputFormat";

/// What an input SBOM was refused FOR: the class of defect, never an instance
/// of it.
///
/// The refusal text is a statement about the class alone — no index, no member
/// path and no value read back out of the submitted document — so two documents
/// defective the same way are refused with the same sentence.
#[derive(Debug, Clone, Copy)]
enum SbomDefect<'m> {
    /// `sbom` is not a document a scan can read at all: not a JSON object, or
    /// JSON this operation cannot take in (see [`MAX_SBOM_DEPTH`]).
    CannotParse,
    /// The document READS as a BOM but states, at member `m`, a BOM format or
    /// revision this operation does not scan — `bomFormat` naming a format
    /// other than CycloneDX, or `specVersion` naming another CycloneDX
    /// revision. `m` is the member's name as CycloneDX spells it.
    UnsupportedFormat(&'m str),
    /// The CycloneDX member `m` is absent where the specification requires it,
    /// or carries a value the specification does not allow there. `m` is the
    /// member's name as CycloneDX spells it (`bomFormat`, `components`,
    /// `bom-ref`, …), not a path into the submitted document.
    InvalidValue(&'m str),
    /// The document carries more components than one scan accepts; the limit is
    /// the clause's only variable part.
    TooManyComponents(usize),
}

impl SbomDefect<'_> {
    /// The condition that failed: the clause [`SBOM_VALIDATION_PREFIX`] is
    /// followed by in the refusal `message`.
    fn condition(self) -> String {
        match self {
            Self::CannotParse => "Invalid json".to_string(),
            Self::UnsupportedFormat(member) | Self::InvalidValue(member) => {
                format!("Invalid value for \"{member}\"")
            }
            Self::TooManyComponents(limit) => {
                format!("Max number of components exceeded ({limit})")
            }
        }
    }

    /// The refusal `message` for this class of defect.
    fn message(self) -> String {
        format!("{SBOM_VALIDATION_PREFIX}{}", self.condition())
    }
}

/// Refuse the submitted SBOM with `ValidationException` (HTTP 400), the status
/// and error code the model gives that failure, stating the class of defect
/// alone.
fn invalid(defect: SbomDefect<'_>) -> ScanSbomError {
    refused(defect.message())
}

/// Refuse the request with this service's OWN modeled `ValidationException`
/// (HTTP 400, error code `ValidationException`).
///
/// The refusal carries `message` and NOTHING else: this operation answers a
/// refused request through the service's message-only error channel, so the
/// sentence the caller fixes the request from is the whole body. The classifying
/// and member-locating members the shape also declares are kept out of its schema
/// ([`crate::service::types_local::validation_exception_wire`]) rather than
/// filled with a classification the response does not carry — a client branching
/// on their presence must take the same branch here as it does against the
/// service.
fn refused(message: impl Into<String>) -> ScanSbomError {
    ScanSbomErrorModeled::ValidationException(ValidationException {
        message: message.into(),
    })
    .into()
}

/// The operation's own modeled HTTP path (`POST /scan/sbom`,
/// `smithy_query(query="operation", operation="ScanSbom")`), which is what a
/// call on it ADDRESSES: this service models no resource shape and mints no
/// resource ARN, so the resource an authorization decision is taken against is
/// this path under the service's namespace.
const SCAN_SBOM_PATH: &str = "/scan/sbom";

/// A modeled `AccessDeniedException` (HTTP 403), carrying the sentence IAM
/// refuses an unauthorized request with.
///
/// The modeled shape declares `message` alone, so the refusal carries nothing
/// else — in particular no part of the report the call asked for.
fn denied(message: String) -> ScanSbomError {
    ScanSbomErrorModeled::AccessDeniedException(AccessDeniedException { message }).into()
}

/// A modeled `InternalServerException` (HTTP 500).
fn internal(message: impl Into<String>) -> ScanSbomError {
    ScanSbomErrorModeled::InternalServerException(InternalServerException {
        message: message.into(),
        // From the model's `InternalServerExceptionReason` enum
        // (`super::types::INTERNAL_SERVER_EXCEPTION_REASON_VALUES`).
        reason: "OTHER".to_string(),
        retry_after_seconds: None,
    })
    .into()
}

// ---------------------------------------------------------------------------
// `aws_smithy_types::Document` <-> `serde_json::Value`
// ---------------------------------------------------------------------------

/// The modeled `Sbom` document as a `serde_json::Value`.
///
/// `Sbom` is a Smithy `document`, i.e. arbitrary JSON, and the whole operation is
/// JSON document surgery, so it is converted once on the way in and once on the
/// way out rather than walked as a `Document` tree.
///
/// `None` once `depth` passes [`MAX_SBOM_DEPTH`]: the input is caller-chosen, so
/// the recursion is bounded and the handler refuses a deeper document instead of
/// walking it.
///
/// `None` as well for a non-finite number, which JSON cannot express at all: the
/// document is REFUSED rather than silently rewritten to `null`, so the report
/// never restates a member the caller did not send, and two documents differing
/// only at such a member cannot collapse onto one digest below.
fn document_to_json(doc: &Document, depth: usize) -> Option<Value> {
    if depth > MAX_SBOM_DEPTH {
        return None;
    }
    Some(match doc {
        Document::Null => Value::Null,
        Document::Bool(b) => Value::Bool(*b),
        Document::String(s) => Value::String(s.clone()),
        Document::Number(n) => match *n {
            Number::PosInt(v) => Value::Number(v.into()),
            Number::NegInt(v) => Value::Number(v.into()),
            Number::Float(v) => Value::Number(serde_json::Number::from_f64(v)?),
        },
        Document::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| document_to_json(item, depth + 1))
                .collect::<Option<Vec<Value>>>()?,
        ),
        Document::Object(members) => Value::Object(
            members
                .iter()
                .map(|(k, v)| document_to_json(v, depth + 1).map(|v| (k.clone(), v)))
                .collect::<Option<Map<String, Value>>>()?,
        ),
    })
}

/// The report as a modeled `Sbom` document.
///
/// Bounded for the same reason as [`document_to_json`], at the input limit plus
/// [`REPORT_DEPTH_HEADROOM`]: the report is the (already bounded) submitted
/// document plus a fixed-depth `vulnerabilities[]` subtree, so `None` here is
/// unreachable in practice and is answered as a server error rather than a
/// silently truncated document.
fn json_to_document(value: &Value, depth: usize) -> Option<Document> {
    if depth > MAX_SBOM_DEPTH + REPORT_DEPTH_HEADROOM {
        return None;
    }
    Some(match value {
        Value::Null => Document::Null,
        Value::Bool(b) => Document::Bool(*b),
        Value::String(s) => Document::String(s.clone()),
        Value::Number(n) => {
            if let Some(v) = n.as_u64() {
                Document::Number(Number::PosInt(v))
            } else if let Some(v) = n.as_i64() {
                Document::Number(Number::NegInt(v))
            } else if let Some(v) = n.as_f64() {
                Document::Number(Number::Float(v))
            } else {
                Document::Null
            }
        }
        Value::Array(items) => Document::Array(
            items
                .iter()
                .map(|item| json_to_document(item, depth + 1))
                .collect::<Option<Vec<Document>>>()?,
        ),
        Value::Object(members) => Document::Object(
            members
                .iter()
                .map(|(k, v)| json_to_document(v, depth + 1).map(|v| (k.clone(), v)))
                .collect::<Option<HashMap<String, Document>>>()?,
        ),
    })
}

// ---------------------------------------------------------------------------
// The submitted document
// ---------------------------------------------------------------------------

/// One `components[]` entry resolved to the coordinate the advisory index is
/// keyed by.
#[derive(Debug, Clone)]
struct ScannedComponent {
    /// The document-local `bom-ref` this scan assigns the entry, which is the
    /// ref the report carries for it and the one every `affects[].ref` naming
    /// it resolves to.
    bom_ref: String,
    /// The entry's 1-based position in the walk of the submitted component
    /// tree. Kept as the NUMBER it is so every per-component list of one report
    /// is sequenced by the report's own component order: comparing the refs as
    /// strings would order the tenth component before the second, since a
    /// decimal ordinal carried in a string sorts byte-lexicographically — and
    /// the ordinal [`Self::bom_ref`] spells is the first one free
    /// ([`ReportRefs::component`]), not the position, so the position is the
    /// one sequence every list can be ordered by.
    position: usize,
    /// The purl ecosystem (`npm`, `maven`, …), empty when the entry carries no
    /// `purl` and so names no ecosystem.
    package_type: String,
    /// The ecosystem-canonical package name: `group:artifact` for maven, the
    /// full module path for golang, the plain name elsewhere.
    package_name: String,
    /// The resolved version — the purl's when it carries one, else the
    /// component's `version`.
    version: String,
    /// The submitted `purl`, when present.
    purl: Option<String>,
    /// The `namespace` of the submitted purl, `None` when the coordinate
    /// carries none. Kept beside the resolved name because whether the
    /// coordinate names a package at all depends on it (see [`Namespace`]),
    /// while the name itself may not include it (an OS package's namespace is
    /// the distribution, not part of the package name).
    purl_namespace: Option<String>,
}

impl ScannedComponent {
    /// The DISTRIBUTION part of this component's coordinate: the purl
    /// `namespace` where the ecosystem scopes its packages by one
    /// ([`namespace_is_distribution`]), and `None` everywhere else — either
    /// because the ecosystem does not scope its packages that way (there the
    /// namespace is already part of [`Self::package_name`]) or because the
    /// coordinate carries no namespace at all.
    ///
    /// Derived from the resolved coordinate rather than stored beside it, so the
    /// part of the namespace the NAME leaves out and the part the LOOKUP keys on
    /// cannot fall out of step.
    fn distribution(&self) -> Option<&str> {
        if namespace_is_distribution(&self.package_type) {
            self.purl_namespace.as_deref()
        } else {
            None
        }
    }
}

/// One `pkg:` coordinate, decomposed into the parts the purl specification
/// names.
///
/// Only the four parts a scan matches on are kept: the qualifiers and the
/// subpath are positional syntax this operation does not look up by, so they
/// are split off and dropped rather than retained.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedPurl {
    /// The purl `type`, lowercased — the specification states the type is
    /// case-insensitive and canonically lowercase.
    ty: String,
    /// The `namespace`, percent-decoded, `None` when the coordinate carries
    /// none. Several path segments stay joined by `/`, as the specification
    /// writes them.
    namespace: Option<String>,
    /// The `name`, percent-decoded.
    name: String,
    /// The `version`, percent-decoded, `None` when the coordinate states none —
    /// an `@` with nothing after it among them, so this member is never an
    /// empty string and the sites that resolve a coordinate
    /// ([`resolve_component_tree`]) do not re-decide that reading.
    version: Option<String>,
}

/// Decode the `%XX` escapes of one purl component.
///
/// purl percent-encodes the segments of `namespace`, `name` and `version`, so a
/// coordinate's parts are decoded before they are matched or reported.
///
/// The escape handling is [`smithy_server_runtime::percent_decode`], this
/// crate's existing dependency, rather than a second copy of it. That helper
/// also folds `+` to a space, which is the FORM-encoding rule and not purl's:
/// `+` is a literal in a package version (`1.0+dfsg-1`) and in a type (`c++`).
/// Because a `+` can never occur inside an escape, splitting the component on
/// it, decoding each piece and rejoining with `+` keeps the literal while
/// leaving every escape to the helper.
fn percent_decode(component: &str) -> String {
    if !component.contains('%') && !component.contains('+') {
        return component.to_string();
    }
    component
        .split('+')
        .map(smithy_server_runtime::percent_decode)
        .collect::<Vec<String>>()
        .join("+")
}

/// Is `ty` a purl `type` at all?
///
/// The purl specification constrains the type to ASCII letters, digits, `.`,
/// `+` and `-`, and requires it to start with a letter. A string outside that
/// grammar names no ecosystem this scan can resolve.
fn is_purl_type(ty: &str) -> bool {
    ty.starts_with(|c: char| c.is_ascii_alphabetic())
        && ty
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-'))
}

/// Decompose a `pkg:` coordinate, or say what is wrong with it.
///
/// The specification states the layout as
/// `pkg:<type>/<namespace...>/<name>@<version>?<qualifiers>#<subpath>`, and
/// decomposing it is the order the specification itself gives: the scheme is the
/// lowercase literal `pkg` (the slashes some generators write after it are not
/// part of the path), the subpath is what follows the first `#`, the qualifiers
/// what follow the first `?`, the version what follows the LAST `@` of the
/// remainder, and the rest is a path read right-to-left as name, then namespace,
/// with its first segment the type.
///
/// `None` when `raw` is not a package URL at all: the caller refuses the whole
/// document for the CLASS of defect (a `purl` member it cannot read), so there
/// is no per-defect sentence for this to carry.
fn parse_purl(raw: &str) -> Option<ParsedPurl> {
    // The specification fixes the scheme to the lowercase literal `pkg`.
    let rest = raw.strip_prefix("pkg:")?;
    let rest = rest.trim_start_matches('/');

    // Subpath, then qualifiers: both are suffixes of the coordinate, and
    // neither takes part in the lookup.
    let rest = rest.split_once('#').map_or(rest, |(before, _)| before);
    let rest = rest.split_once('?').map_or(rest, |(before, _)| before);

    // The version is what follows the LAST `@`: a namespace may contain none,
    // but a version contains no `@` at all. An `@` with nothing after it states
    // no version, exactly as a coordinate carrying no `@` does.
    let (path, version) = match rest.rsplit_once('@') {
        Some((path, version)) if !version.is_empty() => (path, Some(version)),
        Some((path, _)) => (path, None),
        None => (rest, None),
    };

    let mut segments = path.split('/').filter(|segment| !segment.is_empty());
    // A package URL names a type after the scheme, and the specification
    // constrains that type to its own grammar.
    let ty = segments.next()?;
    if !is_purl_type(ty) {
        return None;
    }
    let mut remaining: Vec<&str> = segments.collect();
    // A package URL names a package, as the last segment of its path.
    let name = percent_decode(remaining.pop()?);
    if name.is_empty() {
        return None;
    }

    let namespace = if remaining.is_empty() {
        None
    } else {
        let decoded: Vec<String> = remaining
            .iter()
            .map(|segment| percent_decode(segment))
            .collect();
        Some(decoded.join("/"))
    };

    let version = version.map(percent_decode);

    Some(ParsedPurl {
        ty: ty.to_ascii_lowercase(),
        namespace,
        name,
        version,
    })
}

/// The canonical package name for a purl's `namespace` + `name`.
///
/// purl specifies the namespace per type: for `maven` it is the groupId (joined
/// to the artifactId by `:`, the maven coordinate convention), for `npm` a scope
/// and for `golang` the module path prefix (both joined by `/`, the path
/// convention of each), and for the OS types (`deb`, `rpm`, `apk`) it is the
/// distribution VENDOR — `debian`, `redhat`, `alpine` — which is not part of the
/// package's name at all.
///
/// A namespace left out of the NAME is not left out of the COORDINATE: it is the
/// component's distribution ([`ScannedComponent::distribution`]), which the
/// advisory lookup is keyed by beside the type and the name.
fn canonical_package_name(package_type: &str, namespace: Option<&str>, name: &str) -> String {
    let lowered = package_type.to_ascii_lowercase();
    match namespace {
        None => name.to_string(),
        // The vendor namespace names the distribution, not the package.
        Some(_) if namespace_is_distribution(&lowered) => name.to_string(),
        Some(ns) if lowered == "maven" => format!("{ns}:{name}"),
        Some(ns) => format!("{ns}/{name}"),
    }
}

/// The component object of a `components[]` entry, or a refusal: an entry that
/// is not an object is not a CycloneDX component.
fn component_object(entry: &Value) -> Result<&Map<String, Value>, ScanSbomError> {
    entry
        .as_object()
        .ok_or_else(|| invalid(SbomDefect::InvalidValue("components")))
}

/// FIRST PASS over the component tree: count every entry and collect every
/// submitted `bom-ref`.
///
/// CycloneDX requires `bom-ref` to be unique within a document, so a repeat is
/// refused — left alone a submitted document could name two different
/// components by one ref, which is ambiguous however the report re-identifies
/// them.
///
/// The documented [`MAX_COMPONENTS`] limit is enforced HERE, as the count passes
/// it, rather than on the total afterwards: the refusal then costs what the
/// limit allows instead of what the caller submitted, so a document declaring
/// far more components than a scan accepts is not walked (and its refs not
/// retained) before it is refused. That guarantee is about the WHOLE operation,
/// not just this pass, so [`parse_sbom`] runs this pass ahead of every other
/// walk over the submitted component tree: a pass running earlier would walk
/// and retain what the ceiling is there to refuse, and would answer its own
/// defect for a document the ceiling has already settled.
fn collect_component_refs(
    entries: &[Value],
    depth: usize,
    submitted_refs: &mut BTreeSet<String>,
    counted: &mut usize,
) -> Result<(), ScanSbomError> {
    if depth > MAX_COMPONENT_NESTING {
        return Err(invalid(SbomDefect::InvalidValue("components")));
    }
    for entry in entries {
        let object = component_object(entry)?;
        *counted += 1;
        if *counted > MAX_COMPONENTS {
            return Err(invalid(SbomDefect::TooManyComponents(MAX_COMPONENTS)));
        }
        if let Some(submitted) = submitted_bom_ref(object)? {
            if !submitted_refs.insert(submitted.to_string()) {
                // CycloneDX requires `bom-ref` to be unique within a document,
                // so a repeat is not a value that member can hold.
                return Err(invalid(SbomDefect::InvalidValue("bom-ref")));
            }
        }
        if let Some(children) = submitted_components(object)? {
            collect_component_refs(children, depth + 1, submitted_refs, counted)?;
        }
    }
    Ok(())
}

/// The `components` array a submitted object carries — the document's or an
/// assembly entry's — `None` when it carries none, or a refusal when the member
/// is present and is not an array.
///
/// The array rule itself lives in [`submitted_array`], which this accessor
/// delegates to, so `components` is read by the one rule every other array
/// member of a submitted document is read by and the two cannot drift apart.
/// What is stated HERE is why the member is read through an accessor at all: a
/// `components` member that is not an array is not a CycloneDX component list,
/// and left to fall through it would drop the whole subtree silently — neither
/// counted against the documented limit, nor matched, nor reported. The
/// document level ([`parse_sbom`]) and every assembly level
/// ([`collect_component_refs`], [`resolve_component_tree`]) read the member
/// through this accessor, so they cannot disagree about what it may hold or
/// about the member name the refusal states.
fn submitted_components(
    object: &Map<String, Value>,
) -> Result<Option<&Vec<Value>>, ScanSbomError> {
    submitted_array(object, "components")
}

/// The member a CycloneDX object carries its name/value properties at, named
/// ONCE for the accessor that reads it ([`submitted_properties`]) and the writer
/// that appends to it ([`append_array`]), so the member a value is refused for
/// is the member the report writes at.
const PROPERTIES_MEMBER: &str = "properties";

/// The member a CycloneDX 1.5 `metadata.tools` carries its services at, named
/// once for the same two sites as [`PROPERTIES_MEMBER`].
const SERVICES_MEMBER: &str = "services";

/// The member a CycloneDX document carries its vulnerability nodes at, named
/// once for the same two sites as [`PROPERTIES_MEMBER`].
const VULNERABILITIES_MEMBER: &str = "vulnerabilities";

/// The `properties` array of a submitted object — a `components[]` entry's or
/// the document's `metadata` — `None` when it carries none, or a refusal when
/// the member is present and is not an array.
///
/// CycloneDX declares `properties` an array of name/value pairs at BOTH sites,
/// and the report APPENDS the scan's own entries to it ([`annotate_skipped_components`]
/// and the summary in [`cyclonedx_report`]), so one rule reads it for both: a
/// value of another type cannot carry the scan's entries beside what the caller
/// submitted, and left to fall through it would be REPLACED by an array holding
/// the scan's own entries alone — a 200 response stating the caller sent
/// something it did not. Both appending sites reach this rule through
/// [`append_array`], the one writer of every member the report appends at, so
/// neither restates what the member may hold.
fn submitted_properties(
    object: &Map<String, Value>,
) -> Result<Option<&Vec<Value>>, ScanSbomError> {
    submitted_array(object, PROPERTIES_MEMBER)
}

/// APPEND `entries` to the array a submitted object carries at `member`,
/// keeping whatever the caller submitted there ahead of them.
///
/// The one place the report WRITES an array member, for every site it appends
/// at — a skipped component's own annotation
/// ([`annotate_skipped_components`]), and, on the document the scan answers
/// ([`cyclonedx_report`]), the scan summary at the `metadata`'s `properties`,
/// the scanning service at `metadata.tools.services` and the scan's findings at
/// the document's own `vulnerabilities`. The type decision is taken from
/// [`submitted_array`] — the accessor the sites that CHECK a submitted document
/// read these very members through ([`submitted_properties`],
/// [`submitted_services`], [`submitted_vulnerabilities`]) — so what a member
/// may hold, and the refusal class and member name a value of another type is
/// refused with, is stated ONCE for the sites that CHECK a submitted document
/// and the sites that WRITE the report: an object stating no value — the member
/// absent, or present as `null` — takes the appended entries as its first ones,
/// and a value of another JSON type is refused rather than overwritten.
///
/// The written-back value is stated once too: the submitted entries first, in
/// submitted order and unchanged, then the appended ones, as a JSON array.
/// Every member the report appends at goes through HERE, so no sibling member
/// can be seeded, ordered or written back by a rule of its own.
fn append_array(
    object: &mut Map<String, Value>,
    member: &'static str,
    entries: Vec<Value>,
) -> Result<(), ScanSbomError> {
    let mut values = match submitted_array(object, member)? {
        Some(existing) => existing.clone(),
        None => Vec::new(),
    };
    values.extend(entries);
    object.insert(member.to_string(), Value::Array(values));
    Ok(())
}

/// The value a submitted member carries, read as the type that member may
/// hold: `None` when the object states no value there, `Some` when `read`
/// yields a value off what it carries, and a refusal naming the member when it
/// carries a value of another JSON type.
///
/// The ONE place the decision every `submitted_*` accessor takes BEFORE it
/// looks at the type it accepts is stated: a member that is absent, or present
/// as the JSON literal `null`, states NO VALUE and is read exactly as an absent
/// member is; a value of any JSON type other than the one that member may hold
/// is refused [`SbomDefect::InvalidValue`], naming the member it was found at.
/// The accessors differ only in which value `read` accepts — an array
/// ([`submitted_array`]), an object ([`submitted_object`]), a string
/// ([`submitted_string`]), an integral number ([`submitted_bom_version`]) or
/// either of the two forms CycloneDX allows a `metadata.tools`
/// ([`submitted_tools`]) — so no two of them can disagree about what states no
/// value, or about which member a refusal names.
fn submitted_member<'o, T>(
    object: &'o Map<String, Value>,
    member: &'static str,
    read: impl FnOnce(&'o Value) -> Option<T>,
) -> Result<Option<T>, ScanSbomError> {
    match object.get(member) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => read(value)
            .map(Some)
            .ok_or_else(|| invalid(SbomDefect::InvalidValue(member))),
    }
}

/// The array a submitted member carries, `None` when the object states none,
/// or a refusal when the member is present and is not an array.
///
/// The array counterpart of [`submitted_string`], for the members CycloneDX
/// types an array of its own objects — `components` ([`submitted_components`]),
/// `properties`, `services` and `vulnerabilities`
/// ([`submitted_vulnerabilities`]), and the `hashes` and `externalReferences`
/// of a tool ([`tool_component`]): a value of
/// another JSON type is not a value that member can hold, so the document is
/// refused for the member it is rather than reported with a member of a type no
/// consumer of a CycloneDX document can read.
///
/// What states no value, and how a value of another type is refused, is
/// [`submitted_member`]'s decision; this accessor states only that an array is
/// the value.
fn submitted_array<'o>(
    object: &'o Map<String, Value>,
    member: &'static str,
) -> Result<Option<&'o Vec<Value>>, ScanSbomError> {
    submitted_member(object, member, Value::as_array)
}

/// The object a submitted member carries, `None` when the object states none,
/// or a refusal when the member is present and is not an object.
///
/// The object counterpart of [`submitted_array`] and [`submitted_string`], for
/// the members CycloneDX types a single object of its own — the document's
/// `metadata` ([`submitted_metadata`]) and the component that metadata
/// describes ([`submitted_metadata_component`]): a value of another JSON type
/// is not a value that member can hold, so the document is refused for the
/// member it is rather than reported with a member of a type no consumer of a
/// CycloneDX document can read.
///
/// What states no value, and how a value of another type is refused, is
/// [`submitted_member`]'s decision; this accessor states only that an object is
/// the value.
fn submitted_object<'o>(
    object: &'o Map<String, Value>,
    member: &'static str,
) -> Result<Option<&'o Map<String, Value>>, ScanSbomError> {
    submitted_member(object, member, Value::as_object)
}

/// The submitted `metadata`, `None` when the document carries none, or a
/// refusal when the member is present and is not an object.
///
/// The object rule itself lives in [`submitted_object`], which this accessor
/// delegates to, so `metadata` is read by the one rule every other object
/// member of a submitted document is read by and the two cannot drift apart.
/// What is stated HERE is why the member is read through an accessor at all:
/// the report is the submitted document with the scan's own data added to it,
/// so a `metadata` of another type left to fall through would be REPLACED by
/// the object the scan builds.
fn submitted_metadata(
    document: &Map<String, Value>,
) -> Result<Option<&Map<String, Value>>, ScanSbomError> {
    submitted_object(document, "metadata")
}

/// The component the submitted document DESCRIBES — CycloneDX's
/// `metadata.component` — `None` when the metadata names none, or a refusal
/// when the member is present and is not an object.
///
/// The object rule itself lives in [`submitted_object`], which this accessor
/// delegates to, so the described component is read by the one rule the
/// enclosing `metadata` ([`submitted_metadata`]) is read by. What is stated
/// HERE is why the member is read through an accessor at all: the report clones
/// the submitted `metadata` and writes it back into the answered document
/// ([`cyclonedx_report`]), so whatever this member carries is part of the
/// document the response presents as a CycloneDX 1.5 BOM, and a value of
/// another JSON type is not a component any consumer of that document can read.
fn submitted_metadata_component(
    metadata: &Map<String, Value>,
) -> Result<Option<&Map<String, Value>>, ScanSbomError> {
    submitted_object(metadata, "component")
}

/// What CycloneDX allows a submitted `metadata.tools` to be: the 1.5 object
/// form, or the array of tool objects 1.5 deprecated but still reads.
#[derive(Debug, Clone)]
enum SubmittedTools<'d> {
    /// The document says nothing about the tools that produced it.
    Absent,
    /// The 1.5 object form, carrying `components` and `services`.
    Object(&'d Map<String, Value>),
    /// The deprecated 1.4 array of `{vendor, name, version}` tool objects,
    /// already typed as the objects the entry rule allows them to be, so the
    /// sites that read them cannot decide that rule a second time.
    Entries(Vec<&'d Map<String, Value>>),
}

/// Which form the submitted `metadata.tools` is in, or a refusal when the
/// member is present in neither.
///
/// An ENTRY of the array form is a tool object; one of another type names no
/// tool, and [`tool_component`] would have a member to read off it with none to
/// read, so it would be reported as a tool component carrying nothing the
/// caller sent. This is the ONE site that rule is decided at: an accepted array
/// is handed back as the entry OBJECTS themselves, so neither site that reads
/// them holds a copy of it. The MEMBERS of an accepted entry are read by the
/// same rule one level down, where [`tool_component`] reads them through the
/// accessors that state the types CycloneDX allows them.
///
/// What states no value — here [`SubmittedTools::Absent`] — and how a value of
/// another type is refused, is [`submitted_member`]'s decision; this accessor
/// states only that either of the two forms is the value, and an array ENTRY
/// that is not a tool object is a value the member cannot hold.
fn submitted_tools(metadata: &Map<String, Value>) -> Result<SubmittedTools<'_>, ScanSbomError> {
    let submitted = submitted_member(metadata, "tools", |value| match value {
        Value::Object(tools) => Some(SubmittedTools::Object(tools)),
        Value::Array(entries) => entries
            .iter()
            .map(Value::as_object)
            .collect::<Option<Vec<&Map<String, Value>>>>()
            .map(SubmittedTools::Entries),
        _ => None,
    })?;
    Ok(submitted.unwrap_or(SubmittedTools::Absent))
}

/// The `services` array of a submitted 1.5 `metadata.tools`, `None` when it
/// names none, or a refusal when the member is present and is not an array.
///
/// The scan appends ITSELF to this array, so the same rule as
/// [`submitted_properties`] holds for it, and the scan's own entry is appended
/// through the one writer of every such member ([`append_array`]).
fn submitted_services(tools: &Map<String, Value>) -> Result<Option<&Vec<Value>>, ScanSbomError> {
    submitted_array(tools, SERVICES_MEMBER)
}

/// The document-level `vulnerabilities` array a submitted document carries —
/// the vulnerability nodes it already stated — `None` when it carries none, or
/// a refusal when the member is present and is not an array.
///
/// CycloneDX declares `vulnerabilities` an array of vulnerability objects, and
/// the scan appends its OWN findings to it ([`cyclonedx_report`]), so the same
/// rule as [`submitted_properties`] holds for it: a value of another type
/// cannot carry this scan's findings beside the nodes the caller submitted, and
/// left to fall through it would be REPLACED by an array holding the scan's own
/// findings alone — a 200 response discarding what the caller sent at the very
/// member the report writes its result at.
fn submitted_vulnerabilities(
    document: &Map<String, Value>,
) -> Result<Option<&Vec<Value>>, ScanSbomError> {
    submitted_array(document, VULNERABILITIES_MEMBER)
}

/// The string a submitted member carries, `None` when the object states none,
/// or a refusal when the member is present and is not a string.
///
/// CycloneDX types every member this scan reads a VALUE off a string —
/// `bomFormat`, `specVersion` and `serialNumber` on the document, and `type`,
/// `name`, `version`, `purl` and `bom-ref` on a component — so a value of
/// another JSON type is not a value that member can hold, and the document is
/// refused for the member it is, exactly as a mistyped `components` already is
/// ([`submitted_components`]). Read as ABSENT instead, such a member would decide
/// the scan on a coordinate the caller never submitted: an unreadable `purl`
/// would resolve the component under no ecosystem and an unreadable `version`
/// under no release, so a package the advisory data does hold a rule for would
/// be answered 200 — reported clean, or annotated as having no supported rules —
/// and an unreadable `bom-ref` would escape the uniqueness rule the
/// specification states for it.
///
/// What states no value, and how a value of another type is refused, is
/// [`submitted_member`]'s decision; this accessor states only that a string is
/// the value.
fn submitted_string<'o>(
    object: &'o Map<String, Value>,
    member: &'static str,
) -> Result<Option<&'o str>, ScanSbomError> {
    submitted_member(object, member, Value::as_str)
}

/// The value a submitted member STATES, read as the string that member may
/// hold: [`submitted_string`]'s reading with the EMPTY half of "states no
/// value" applied — a member present as the empty string states NO VALUE and is
/// read exactly as an absent member is.
///
/// The ONE place that half of the decision is stated, beside the absent-or-
/// `null` half [`submitted_member`] states, for every member the empty string
/// states no value of: it identifies no element of the document
/// ([`submitted_bom_ref`]), no component ([`required_component_name`]) and no
/// BOM instance ([`stated_serial_number`]). A site that keeps what the caller
/// sent VERBATIM instead of reading a value off it — the refs a carried-over
/// subtree holds ([`collect_carried_refs`]), the serial the recorded scan
/// copies ([`submitted_serial_number`]) — reads the member through
/// [`submitted_string`], so which of the two readings a site takes is said by
/// the accessor it calls rather than by a predicate of its own.
fn stated_string<'o>(
    object: &'o Map<String, Value>,
    member: &'static str,
) -> Result<Option<&'o str>, ScanSbomError> {
    Ok(submitted_string(object, member)?.filter(|value| !value.is_empty()))
}

/// The submitted `serialNumber`, `None` when the document carries none, or a
/// refusal when the member is present and is not a string.
///
/// CycloneDX declares `serialNumber` a string identifying the BOM instance, and
/// the report stamps its own only on a document that names none, so a value of
/// another type left to fall through would be replaced by the scan's URN.
fn submitted_serial_number(document: &Map<String, Value>) -> Result<Option<&str>, ScanSbomError> {
    submitted_string(document, "serialNumber")
}

/// The BOM instance the submitted `serialNumber` NAMES — the reading the report
/// decides its own stamp by — `None` when the document names none, or a refusal
/// when the member is present and is not a string.
///
/// The member of [`submitted_serial_number`] read through [`stated_string`]: a
/// serial present as the empty string identifies no instance, so it names none
/// exactly as an absent member does and the content-derived URN is stamped over
/// it ([`cyclonedx_report`]). The recorded scan carries what the caller sent
/// instead, so the two readings of this member are told apart by the accessor
/// each site calls.
fn stated_serial_number(document: &Map<String, Value>) -> Result<Option<&str>, ScanSbomError> {
    stated_string(document, "serialNumber")
}

/// The submitted document-level `version` — the BOM's own revision number —
/// `None` when the document states none, or a refusal when the one it carries
/// is not an integer.
///
/// CycloneDX types the document's `version` an integer, so a value of another
/// JSON type is not a value that member can hold and the document is refused
/// for the member it is, exactly as the `serialNumber` beside it already is
/// ([`submitted_serial_number`]). Left to fall through it would be ECHOED into
/// a report the response declares to be a CycloneDX 1.5 document, stating a
/// revision number no consumer of that document can read.
///
/// A number WRITTEN as a floating-point literal is refused with the rest: the
/// report preserves what the caller sent rather than rewriting it, so a value
/// the report cannot carry as the integer the schema declares is not one this
/// member can hold either — `1.0` and `1e3` are refused beside `1.5`.
///
/// What states no value, and how a value of another type is refused, is
/// [`submitted_member`]'s decision; this accessor states only that an integral
/// number is the value — so a document stating none has the schema's own
/// default stamped over it rather than carrying a revision number the caller
/// never asked for.
fn submitted_bom_version(
    document: &Map<String, Value>,
) -> Result<Option<&serde_json::Number>, ScanSbomError> {
    submitted_member(document, "version", |value| match value {
        Value::Number(number) if number.is_i64() || number.is_u64() => Some(number),
        _ => None,
    })
}

/// Refuse a submitted document that carries one of the members the report is
/// built from with a JSON type CycloneDX does not allow there, or that states
/// none of a member the form it is built into requires.
///
/// Every member is read through the accessor [`cyclonedx_report`] reads it
/// with, so ONE rule decides both what is refused and what a report carries,
/// and the check runs for every `outputFormat`: whether a submitted document is
/// a CycloneDX 1.5 BOM is a property of the document, not of the form the
/// answer is rendered in. A member present as `null` states no value, which is
/// read as absent exactly as `components` already is.
fn validate_report_members(document: &Map<String, Value>) -> Result<(), ScanSbomError> {
    // Each accessor is called for its type check; the values themselves are
    // read again where the report is built.
    let _serial_number = submitted_serial_number(document)?;
    let _version = submitted_bom_version(document)?;
    let _vulnerabilities = submitted_vulnerabilities(document)?;
    let Some(metadata) = submitted_metadata(document)? else {
        return Ok(());
    };
    let _properties = submitted_properties(metadata)?;
    // The BOM's OWN describing component, carried over into the answered
    // document with the rest of `metadata`, so it is read by the one rule every
    // carried-over component object is read by — the same rule the tool
    // components beside it are read by, and the same refusal for the same
    // defect, wherever in the document the object was submitted.
    if let Some(component) = submitted_metadata_component(metadata)? {
        let _name = required_component_object(component, ComponentSite::Single)?;
        // Its own assembly is carried over too, so the rule holds at every
        // depth under it exactly as it does under a tool component.
        if let Some(children) = submitted_components(component)? {
            validate_component_subtree(children, 0)?;
        }
    }
    match submitted_tools(metadata)? {
        SubmittedTools::Absent => {}
        // The 1.5 object form states the tools as COMPONENTS of the report, at
        // the very member the deprecated array form below is carried over into,
        // and the report keeps that array verbatim — so its entries, and
        // everything nested under them, are read by the rule every carried-over
        // component subtree is read by, exactly as the array beside them
        // (`services`) is read by the rule its own member type states. Both
        // array members of the object are read here, so two siblings of one
        // object are not decided by different rules.
        SubmittedTools::Object(tools) => {
            let _services = submitted_services(tools)?;
            if let Some(components) = submitted_components(tools)? {
                validate_component_subtree(components, 0)?;
            }
        }
        // Each entry of the deprecated 1.4 array form is carried over into the
        // report as a tool component, so its own members are read through the
        // accessors that build that component, and an entry that component
        // cannot be built from — a mistyped member, or none at the `name` the
        // component form requires — is refused here rather than written into
        // the report.
        SubmittedTools::Entries(entries) => {
            for entry in entries {
                let _component = tool_component(entry)?;
            }
        }
    }
    Ok(())
}

/// The `bom-ref` a component submitted, `None` when it carries none, or a
/// refusal when the one it carries is not a string ([`submitted_string`]) or is
/// longer than [`MAX_BOM_REF_LEN`].
///
/// The LENGTH bound is what keeps the ref a bounded cost: every submitted ref
/// is retained for the uniqueness check above, once per component of the
/// submitted tree, so an unbounded ref would be retained a bounded NUMBER of
/// times but at an unbounded SIZE. Bounding it here, at the one site that reads
/// it, is what makes neither the component count nor the nesting depth the only
/// limit on what one request can allocate.
fn submitted_bom_ref(object: &Map<String, Value>) -> Result<Option<&str>, ScanSbomError> {
    let Some(submitted) = stated_string(object, "bom-ref")? else {
        return Ok(None);
    };
    if submitted.chars().count() > MAX_BOM_REF_LEN {
        return Err(invalid(SbomDefect::InvalidValue("bom-ref")));
    }
    Ok(Some(submitted))
}

/// The package URL a submitted object states, decomposed, `None` when it states
/// none, or a refusal when the one it states is not a string
/// ([`submitted_string`]) or is not a package URL at all ([`parse_purl`]).
///
/// ONE accessor for the ONE rule this member is read by, at both sites a
/// component of the report is built: a `components[]` entry, whose coordinate
/// the scan resolves from it ([`resolve_component_tree`]), and a deprecated 1.4
/// `metadata.tools[]` entry, which carries it over into the tool component
/// ([`tool_component`]). The purl specification states the member's grammar, so
/// a value that grammar does not accept is not a value the member can hold, and
/// a report carrying one would state the caller sent a coordinate no consumer
/// of the document can resolve.
fn submitted_purl(object: &Map<String, Value>) -> Result<Option<(&str, ParsedPurl)>, ScanSbomError> {
    let Some(raw) = submitted_string(object, "purl")? else {
        return Ok(None);
    };
    let parsed = parse_purl(raw).ok_or_else(|| invalid(SbomDefect::InvalidValue("purl")))?;
    Ok(Some((raw, parsed)))
}

/// The component classification a submitted object states, `None` when it
/// states none, or a refusal when the one it states is not a string
/// ([`submitted_string`]) or names no value of the specification's
/// classification enumeration ([`CYCLONEDX_COMPONENT_TYPES`]).
///
/// ONE accessor for the ONE rule this member is read by, at both sites a
/// component of the report is built: a `components[]` entry, which must STATE a
/// classification and so requires `Some` on top ([`resolve_component_tree`]),
/// and a deprecated 1.4 `metadata.tools[]` entry, which may state none and gets
/// [`TOOL_COMPONENT_TYPE`] stamped then ([`tool_component`]). Whether an ABSENT
/// value is accepted is all the two differ in, so the membership test and the
/// refusal clause live here rather than once per site, and a change to either —
/// a classification the enumeration gains, a different refusal class — decides
/// both forms of component the same way.
fn submitted_component_type(object: &Map<String, Value>) -> Result<Option<&str>, ScanSbomError> {
    let declared = submitted_string(object, "type")?;
    if declared.is_some_and(|declared| !CYCLONEDX_COMPONENT_TYPES.contains(&declared)) {
        return Err(invalid(SbomDefect::InvalidValue("type")));
    }
    Ok(declared)
}

/// The component name a submitted object states, or a refusal when it states
/// none ([`submitted_string`] gives the type check) or states an empty one.
///
/// ONE accessor for the ONE rule this member is read by, at every site a
/// component of the report is built from a submitted object — a `components[]`
/// entry ([`resolve_component_tree`]) and a deprecated 1.4 `metadata.tools[]`
/// entry ([`tool_component`]) alike. CycloneDX 1.5 makes `name` REQUIRED on a
/// component, with no value the scan could state on the object's behalf (unlike
/// the `type` beside it, whose classification for a tool the specification
/// fixes), so an object naming nothing is refused for that member rather than
/// reported as a component of a document the response declares to be a
/// CycloneDX 1.5 BOM: a consumer reading it would find a component it cannot
/// identify. An EMPTY name states no name, exactly as an absent member does —
/// the reading [`stated_string`] states for every such member.
fn required_component_name(object: &Map<String, Value>) -> Result<&str, ScanSbomError> {
    stated_string(object, "name")?.ok_or_else(|| invalid(SbomDefect::InvalidValue("name")))
}

/// The members CycloneDX types a plain STRING on a component object: its name,
/// its version and the publisher of its distribution, read through
/// [`submitted_string`] wherever a component of the report is built from a
/// submitted object ([`validate_component_members`]).
const COMPONENT_STRING_MEMBERS: &[&str] = &["name", "version", "publisher"];

/// The members the same component object types an ARRAY of its own objects: the
/// hashes of the component's distribution and its external references.
const COMPONENT_ARRAY_MEMBERS: &[&str] = &["hashes", "externalReferences"];

/// How many components the site being read can hold — the ONE thing a component
/// object is read differently by, and the only reason this rule takes a
/// parameter at all.
///
/// Every member CycloneDX types on a component is typed the same wherever the
/// report carries the object over from, and the classification and name it
/// requires are required of each; what differs is the LENGTH bound on the
/// identifier ([`submitted_bom_ref`]), which exists because one ref per entry of
/// a `components[]` array of caller-chosen size is retained for the uniqueness
/// check. A site the document carries exactly ONE component at retains one ref,
/// which the submitted document's own size already bounds, and every other
/// once-carried site the report keeps verbatim (a service, a `pedigree`
/// ancestor, a submitted vulnerability node) carries its ref over unbounded
/// ([`collect_carried_refs`]) — so the bound belongs to the array sites alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ComponentSite {
    /// An entry of a `components[]` array, at any depth: one of a number only
    /// the caller decides.
    ArrayEntry,
    /// A member CycloneDX declares a single component object, which the document
    /// therefore carries exactly once.
    Single,
}

/// Read every member of a submitted object that the report's COMPONENT form is
/// built from through the accessor that states what CycloneDX allows it to
/// hold, refusing the document for the first member that carries another JSON
/// type.
///
/// ONE rule for every site that builds a component of the report — a
/// `components[]` entry ([`resolve_component_tree`]), the BOM's own describing
/// component ([`submitted_metadata_component`]) and a deprecated 1.4
/// `metadata.tools[]` entry ([`tool_component`]) alike — because the report is
/// the submitted document with the scan's data ADDED to it: the member is
/// carried over into a document the response presents as a CycloneDX 1.5 BOM,
/// so a value the specification does not allow there cannot be copied into it
/// whichever of those sites submitted it, and the refusal names the same member
/// with the same sentence at both. Reading the members off ONE list, rather
/// than off a list per site, is what keeps the two sites from disagreeing: a
/// member this crate owns an accessor for is checked wherever the report would
/// carry it instead of only where a per-site list happens to name it.
///
/// Requiredness is NOT decided here: a `components[]` entry must STATE a
/// classification where a tool entry may leave it to the scan, so the two forms
/// add it on top — a `components[]` entry through the one rule for that form
/// ([`required_component_members`]), a tool entry through the looser one of its
/// own ([`tool_component`]).
fn validate_component_members(
    object: &Map<String, Value>,
    site: ComponentSite,
) -> Result<(), ScanSbomError> {
    // Each accessor is called for its type check; the values themselves are
    // read again where the report is built.
    for member in COMPONENT_STRING_MEMBERS {
        let _string = submitted_string(object, member)?;
    }
    for member in COMPONENT_ARRAY_MEMBERS {
        let _array = submitted_array(object, member)?;
    }
    let _declared_type = submitted_component_type(object)?;
    // The identifier the document names this element by, typed by the rule the
    // specification states for it, and bounded in length where the site holds
    // as many refs as the caller submitted components ([`ComponentSite`]).
    let _bom_ref = match site {
        ComponentSite::ArrayEntry => submitted_bom_ref(object)?,
        ComponentSite::Single => submitted_string(object, "bom-ref")?,
    };
    // The coordinate the scan resolves the component by, read by the purl
    // grammar.
    let _purl = submitted_purl(object)?;
    // The array the report appends the scanner's own entries to: its type is
    // checked for every object a component is built from, so whether a document
    // is accepted does not depend on which of its components the advisory data
    // happens to rule on.
    let _properties = submitted_properties(object)?;
    // An assembly's own children, which the report carries over as the
    // component list they are.
    let _components = submitted_components(object)?;
    Ok(())
}

/// Read one entry of a `components[]` array as a component of the report: the
/// entry is a component object ([`component_object`]), its members hold only
/// what CycloneDX allows them to ([`validate_component_members`]), and it STATES
/// both members CycloneDX 1.5 makes required on a component — a classification
/// of the specification's enumeration ([`submitted_component_type`], where
/// `None` is a member stating nothing) and a name ([`required_component_name`]).
/// The object and that name, the two values the callers go on to read the entry
/// by, are returned.
///
/// ONE rule for the ONE kind of object it decides, at every site that reads a
/// plain `components[]` entry: the tree the scan re-identifies
/// ([`resolve_component_tree`]) and a subtree the report keeps verbatim
/// ([`validate_component_subtree`]) alike. A member the specification requires
/// on a component, the refusal class an unstated classification is refused
/// with, and the order the per-entry checks fire in are therefore decided once,
/// so the same member cannot be decided differently depending on where in the
/// document the component was submitted.
///
/// The looser rule a deprecated 1.4 `metadata.tools[]` entry is read by is NOT
/// this rule and stays with [`tool_component`]: such an entry may state no
/// classification, because the specification fixes the one a TOOL is reported
/// under ([`TOOL_COMPONENT_TYPE`]) and the scan stamps it.
fn required_component_members(
    entry: &Value,
) -> Result<(&Map<String, Value>, &str), ScanSbomError> {
    let object = component_object(entry)?;
    let name = required_component_object(object, ComponentSite::ArrayEntry)?;
    Ok((object, name))
}

/// The same rule for an object the report carries over as a component where no
/// `components[]` array put it there: the BOM's own describing component
/// ([`submitted_metadata_component`]).
///
/// What a component object itself must satisfy lives HERE, with the array-entry
/// rule ([`required_component_members`]) reading it after it has decided that
/// the entry is an object at all: a site the report carries a component over
/// from is read by this one rule whether the specification declares it an array
/// of components or a single one, so the member a defect names and the class it
/// is refused with do not depend on which site submitted the object. The name
/// is returned, the value the callers go on to read the component by.
fn required_component_object(
    object: &Map<String, Value>,
    site: ComponentSite,
) -> Result<&str, ScanSbomError> {
    validate_component_members(object, site)?;
    if submitted_component_type(object)?.is_none() {
        return Err(invalid(SbomDefect::InvalidValue("type")));
    }
    required_component_name(object)
}

/// Read every entry of a `components[]` array the report CARRIES OVER as
/// submitted, and everything nested under it, by the one rule a `components[]`
/// entry is read by ([`required_component_members`]).
///
/// An entry here is an ordinary component object rather than the tool object
/// [`tool_component`] reads, so BOTH members CycloneDX 1.5 makes required on a
/// component are required of it, exactly as they are of an entry the scan
/// re-identifies ([`resolve_component_tree`]) — which is why both walks read an
/// entry through that one helper rather than each restating the pair: a
/// classification, which the scan can state nothing for at this site (the
/// [`TOOL_COMPONENT_TYPE`] a tool is reported under is the specification's for a
/// TOOL, and the carry-over stamps nothing on a child), and a name.
///
/// The rule holds at every DEPTH, not only at the top of an array: CycloneDX
/// 1.5 lets a component carry its own `components[]` (an assembly), and a
/// carried-over subtree is part of the document the response presents as a
/// CycloneDX 1.5 BOM, so a member the specification does not allow is refused
/// wherever in that subtree it was submitted. The site that RESOLVES a
/// `components[]` subtree walks it itself ([`resolve_component_tree`], which
/// re-identifies every entry as it goes); this is the walk for a subtree the
/// report keeps verbatim, where nothing else descends.
///
/// `depth` is bounded by [`MAX_COMPONENT_NESTING`], as every walk over
/// caller-chosen input is, and a deeper tree is refused for the member it is
/// nested under.
fn validate_component_subtree(entries: &[Value], depth: usize) -> Result<(), ScanSbomError> {
    if depth > MAX_COMPONENT_NESTING {
        return Err(invalid(SbomDefect::InvalidValue("components")));
    }
    for entry in entries {
        let (object, _name) = required_component_members(entry)?;
        if let Some(children) = submitted_components(object)? {
            validate_component_subtree(children, depth + 1)?;
        }
    }
    Ok(())
}

/// The `bom-ref` values the report NAMES something by, and the mint that keeps
/// every ref this scan assigns distinct from all of them.
///
/// CycloneDX requires `bom-ref` to be unique within a document — the rule a
/// submitted document is refused for breaking ([`collect_component_refs`]) — and
/// the document this operation ANSWERS is a CycloneDX BOM too, built by adding
/// the scan's own data to the submitted one. So a ref the scan assigns clears
/// every ref the report already carries as well as every ref the scan has
/// already assigned: minting from a counter alone answers a report naming two
/// elements by one ref, which is the very ambiguity the input rule exists to
/// prevent.
#[derive(Debug, Clone, Default)]
struct ReportRefs {
    /// Every ref the report names an element by: carried over from the
    /// submitted document, or assigned by this scan.
    used: BTreeSet<String>,
    /// The last `comp-N` ordinal OFFERED for a component ref — the one minted
    /// from, or the one a carried-over ref already held and the mint moved past.
    /// It only ever rises, so the sequence counts across the whole component
    /// tree and no ordinal is offered twice.
    minted_component_ordinal: usize,
}

impl ReportRefs {
    /// The refs `document` carries at the sites the report keeps VERBATIM, or a
    /// refusal when two of those sites are named by one ref.
    ///
    /// Everything except the component tree's own refs: the scan re-identifies
    /// every `components[]` entry it reports ([`resolve_component_tree`]), so
    /// the ref such an entry submitted does not appear in the answered document
    /// and reserves nothing — while every OTHER ref the document carries
    /// (`metadata.component`, a tool component, a submitted `vulnerabilities[]`
    /// node, a component's `pedigree`, a service, …) is carried over into the
    /// report and therefore does. The walk is over MEMBER NAMES rather than over
    /// a list of the sites CycloneDX puts a ref at, so a ref the specification
    /// allows somewhere this operation does not read reserves its spelling just
    /// the same.
    ///
    /// Those sites are copied into the report as submitted, so a ref repeated
    /// across two of them would make the answered document name two elements by
    /// one ref — the ambiguity CycloneDX's uniqueness rule forbids, and the one
    /// a submitted document is refused for at the component tree
    /// ([`collect_component_refs`]). The collection therefore REFUSES a repeat
    /// instead of collapsing it to one set entry, and refuses a `bom-ref`
    /// carrying a JSON type the member cannot hold ([`collect_carried_refs`]),
    /// which is a ref the repeat test could not be applied to at all.
    fn carried_over(document: &Map<String, Value>) -> Result<Self, ScanSbomError> {
        let mut used = BTreeSet::new();
        for (member, value) in document {
            if member.as_str() == "components" {
                collect_carried_tree_refs(value, 0, &mut used)?;
            } else {
                collect_carried_refs(value, 0, &mut used)?;
            }
        }
        Ok(Self {
            used,
            minted_component_ordinal: 0,
        })
    }

    /// The `bom-ref` for the next component of the report: the first `comp-N`,
    /// counting across the whole component tree, that nothing in the report is
    /// named by already.
    fn component(&mut self) -> String {
        loop {
            self.minted_component_ordinal += 1;
            let candidate = format!("{COMPONENT_REF_PREFIX}{}", self.minted_component_ordinal);
            if self.claim(&candidate) {
                return candidate;
            }
        }
    }

    /// The `bom-ref` for a vulnerability node the scan appends: the spelling the
    /// node names itself by ([`vulnerability_ref`]) where the report does not
    /// name anything by it yet, else that spelling with the lowest ordinal that
    /// is free.
    ///
    /// A document already carrying a node under the ref this scan would assign —
    /// a previous report fed back in, which an `@idempotent` operation invites —
    /// keeps that node, exactly as every other submitted member is kept, and the
    /// finding is reported beside it under a ref of its own rather than as a
    /// second node named the same.
    fn vulnerability(&mut self, preferred: String) -> String {
        if self.claim(&preferred) {
            return preferred;
        }
        let mut ordinal = 2usize;
        loop {
            let candidate = format!("{preferred}{REF_ORDINAL_SEPARATOR}{ordinal}");
            if self.claim(&candidate) {
                return candidate;
            }
            ordinal += 1;
        }
    }

    /// Take `candidate` for the report, reporting whether it was free. Every
    /// mint above goes through this, so a ref handed out is a ref recorded and
    /// the next mint cannot hand it out again.
    fn claim(&mut self, candidate: &str) -> bool {
        self.used.insert(candidate.to_string())
    }
}

/// Collect every `bom-ref` `value` carries, at any depth and under any member,
/// refusing the document for the first ref that names a second element of it.
///
/// Every ref reaching this walk sits at a site the report keeps verbatim
/// ([`ReportRefs::carried_over`]), so a repeat is a document naming two elements
/// of the ANSWER by one ref: it is refused for that member, with the sentence
/// the component tree's own repeat is refused with ([`collect_component_refs`]),
/// rather than collapsed into the one set entry a `BTreeSet` keeps. The length
/// of the ref does not decide this: a ref too long for the mint to ever collide
/// with is still a ref the report carries, so it is retained and compared like
/// any other — what bounds the retained set is the number of refs the document
/// carries, which its own size and [`MAX_SBOM_DEPTH`] already bound.
///
/// Every STRING the member carries is compared, whatever it spells: the report
/// copies the site over as submitted, so a consumer of the answered document
/// reads the two sites as named the same whether or not the spelling is one a
/// generator would choose. The member is read through [`submitted_string`], the
/// accessor that states the type CycloneDX gives it, so a value of ANOTHER JSON
/// type is refused here exactly as it is at the sites the scan reads a component
/// off ([`validate_component_members`]): the walk could not compare a ref it
/// cannot read, so a non-string left to fall through would be copied into the
/// answered document and let one ref name two of its elements — the very
/// ambiguity this collection exists to refuse. A member present as `null`
/// states no ref, read as absent exactly as an absent member is.
///
/// Bounded by [`MAX_SBOM_DEPTH`], which the submitted document was already
/// refused for exceeding ([`document_to_json`]): the bound belongs at every site
/// that recurses over caller-chosen input.
fn collect_carried_refs(
    value: &Value,
    depth: usize,
    into: &mut BTreeSet<String>,
) -> Result<(), ScanSbomError> {
    if depth > MAX_SBOM_DEPTH {
        return Ok(());
    }
    match value {
        Value::Array(entries) => {
            for entry in entries {
                collect_carried_refs(entry, depth + 1, into)?;
            }
        }
        Value::Object(members) => {
            if let Some(carried) = submitted_string(members, "bom-ref")? {
                claim_carried_ref(carried, into)?;
            }
            for member_value in members.values() {
                collect_carried_refs(member_value, depth + 1, into)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Record `carried` as naming an element of the report, or refuse the document
/// because something else is named by it already.
///
/// The carried-over counterpart of [`ReportRefs::claim`]: both keep
/// [`BTreeSet::insert`]'s answer, so that a ref already naming an element is
/// never given to a second one — the mint moves on to the next spelling, while a
/// submitted document, whose sites the report cannot rename, is refused.
fn claim_carried_ref(carried: &str, into: &mut BTreeSet<String>) -> Result<(), ScanSbomError> {
    if into.insert(carried.to_string()) {
        return Ok(());
    }
    // CycloneDX requires `bom-ref` to be unique within a document, so a repeat
    // is not a value that member can hold.
    Err(invalid(SbomDefect::InvalidValue("bom-ref")))
}

/// Collect the refs a `components[]` subtree carries that the report keeps: the
/// entries' OWN refs are re-assigned by the scan, so they reserve nothing, while
/// anything else they carry a ref at is carried over verbatim and does — and a
/// ref repeated across two of those carried sites is refused, wherever in the
/// tree the two sit ([`collect_carried_refs`]).
///
/// A nested assembly is the same rule one level down, because the scan
/// re-identifies the whole tree; a `components` member that is not an array is
/// no component list at all (refused by [`submitted_components`]) and is read as
/// an ordinary carried-over value.
///
/// The tree reaching this walk has already passed the component ceiling
/// ([`collect_component_refs`], which [`parse_sbom`] runs first), so what it
/// walks and retains is bounded by [`MAX_COMPONENTS`] rather than by the number
/// of entries the caller declared.
fn collect_carried_tree_refs(
    entries: &Value,
    depth: usize,
    into: &mut BTreeSet<String>,
) -> Result<(), ScanSbomError> {
    if depth > MAX_SBOM_DEPTH {
        return Ok(());
    }
    let Some(entries) = entries.as_array() else {
        return collect_carried_refs(entries, depth, into);
    };
    for entry in entries {
        let Some(object) = entry.as_object() else {
            collect_carried_refs(entry, depth + 1, into)?;
            continue;
        };
        for (member, value) in object {
            match member.as_str() {
                // Re-assigned by this scan, so it reserves nothing.
                "bom-ref" => {}
                "components" => collect_carried_tree_refs(value, depth + 1, into)?,
                _ => collect_carried_refs(value, depth + 1, into)?,
            }
        }
    }
    Ok(())
}

/// STATE the component tree a scan resolved at the `components` member of a
/// report object: the resolved tree where the object stated a component list,
/// and NO SUCH MEMBER where it stated none.
///
/// The one writer of that member, for both the levels the report writes it at —
/// the document itself ([`cyclonedx_report`]) and every assembly entry of the
/// resolved tree ([`resolve_component_tree`]) — so the two cannot drift about
/// what the member says.
///
/// The object written into is the SUBMITTED one, so the member may already be
/// there: a submitted member present as the JSON literal `null` states no
/// component list and is read as absent exactly as an absent member is
/// ([`submitted_array`]), and what the report writes over it is therefore what
/// it writes for an absent one. Hence the removal: this member carries the tree
/// the scan RESOLVED — the `bom-ref` this scan assigned on every entry, the ref
/// each `affects[].ref` resolves to — so a document the scan resolved no tree
/// from gets no member rather than a value the scan never resolved, which is
/// the rule every report form of this handler states "no such value" by
/// ([`insert_reported`]).
fn state_resolved_components(object: &mut Map<String, Value>, resolved: Option<Value>) {
    match resolved {
        Some(components) => {
            object.insert("components".to_string(), components);
        }
        None => {
            object.remove("components");
        }
    }
}

/// SECOND PASS over the component tree: resolve every entry to a scannable
/// coordinate, and return the entries with the `bom-ref` this scan assigns
/// stamped on each.
///
/// The scan IDENTIFIES the components of the report itself, by a sequential
/// document-local ref ([`COMPONENT_REF_PREFIX`] plus an ordinal), rather than
/// re-using whatever identifier the submitted document happened to carry: the
/// ref a report hands a consumer is the scanner's, so a finding's
/// `affects[].ref` names a component of THAT document and does not depend on a
/// submitted ref being present, unique or usable as a key (generators commonly
/// set it to the component's purl, which repeats across two entries of one
/// package at two versions).
///
/// CycloneDX 1.5 lets a component carry its own `components[]` (an assembly),
/// and the scanner resolves the whole tree, so a vulnerable package below the
/// first level is matched like any other. `out` is filled in document order,
/// parents before children, and every ref comes from `refs` — one mint for the
/// whole report, counting across the whole tree and past every ref the report
/// carries over from the submitted document ([`ReportRefs`]) — so one ref names
/// exactly one component of the report.
///
/// `depth` is carried here as well as in [`collect_component_refs`], rather than
/// relying on that pass having already refused a deeper tree: the bound belongs
/// at every site that recurses over caller-chosen input, so reordering the two
/// passes cannot reintroduce an unbounded recursion.
fn resolve_component_tree(
    entries: &[Value],
    depth: usize,
    refs: &mut ReportRefs,
    out: &mut Vec<ScannedComponent>,
) -> Result<Vec<Value>, ScanSbomError> {
    if depth > MAX_COMPONENT_NESTING {
        return Err(invalid(SbomDefect::InvalidValue("components")));
    }
    let mut normalized: Vec<Value> = Vec::with_capacity(entries.len());
    for entry in entries {
        // The entry read as a component of the report: an object whose members
        // hold what CycloneDX allows them to, stating both members CycloneDX
        // 1.5 makes required on a component. That is the one rule for a
        // `components[]` entry, so the subtree walk that keeps a tree verbatim
        // reads an entry by the very same helper
        // ([`required_component_members`]) and the two cannot drift. `version`
        // is NOT among the required members (it stopped being so after 1.3), so
        // an entry without one is resolved and simply matches no advisory — see
        // below.
        let (object, name) = required_component_members(entry)?;

        let declared_version = submitted_string(object, "version")?.unwrap_or_default();
        let purl = submitted_purl(object)?;

        let (package_type, package_name, version, purl_namespace) = match &purl {
            Some((_, parsed)) => {
                // A coordinate stating no version — carrying none, or an `@`
                // with nothing after it, which states none by the same rule
                // ([`parse_purl`]) — leaves the component's own `version` the
                // release the scan resolves it at.
                let version = parsed
                    .version
                    .as_deref()
                    .unwrap_or(declared_version)
                    .to_string();
                (
                    parsed.ty.clone(),
                    canonical_package_name(&parsed.ty, parsed.namespace.as_deref(), &parsed.name),
                    version,
                    parsed.namespace.clone(),
                )
            }
            // No purl member at all (or one present as `null`): the entry names
            // no ecosystem, so it is scanned under its own name and matches only
            // an advisory recorded without one.
            None => (
                String::new(),
                name.to_string(),
                declared_version.to_string(),
                None,
            ),
        };

        // A coordinate with no version matches nothing: `version_in_range`
        // reduces the version first, and reduces an absent one to nothing to
        // compare, so an unversioned component is reported clean instead of
        // failing the scan. Only a component that resolves no NAME is refused,
        // because without one there is nothing to look up at all.
        if package_name.is_empty() {
            return Err(invalid(SbomDefect::InvalidValue("name")));
        }

        // The position is the walk's own count, which is what every
        // per-component list of the report is ordered by; the REF is whatever
        // the mint hands out, which may skip an ordinal a carried-over ref
        // already holds.
        let position = out.len() + 1;
        let bom_ref = refs.component();

        out.push(ScannedComponent {
            bom_ref: bom_ref.clone(),
            position,
            package_type,
            package_name,
            version,
            purl: purl.map(|(raw, _)| raw.to_string()),
            purl_namespace,
        });

        // The stamped entry, with its children resolved the same way, so the
        // ref an `affects[].ref` points at appears on its component in the
        // report.
        let mut stamped = object.clone();
        stamped.insert("bom-ref".to_string(), Value::String(bom_ref.clone()));
        let children = match submitted_components(object)? {
            Some(children) => Some(Value::Array(resolve_component_tree(
                children,
                depth + 1,
                refs,
                out,
            )?)),
            None => None,
        };
        // The entry's own `components` is the member this walk RESOLVES, so it
        // is written through the one rule that states a resolved tree — an
        // entry whose member stated no list carries none, exactly as one that
        // never carried the member does.
        state_resolved_components(&mut stamped, children);
        normalized.push(Value::Object(stamped));
    }
    Ok(normalized)
}

/// The submitted document, resolved: every component of the tree as a scannable
/// coordinate, plus the `components` array with a `bom-ref` stamped on each
/// entry.
#[derive(Debug, Default)]
struct ParsedSbom {
    /// The normalized `components` array, absent when the document carries none.
    components_value: Option<Value>,
    /// Every component of the tree, in document order, parents before children.
    components: Vec<ScannedComponent>,
    /// The refs the report names something by: those carried over from the
    /// submitted document plus the one assigned to each component above. The
    /// mint is carried on, rather than dropped once the components have been
    /// identified, so the nodes the report appends are named by the same rule
    /// ([`cyclonedx_report`]).
    refs: ReportRefs,
}

/// Refuse anything that is not a CycloneDX 1.5 BOM, and resolve its components.
fn parse_sbom(sbom: &Value) -> Result<ParsedSbom, ScanSbomError> {
    let object = sbom
        .as_object()
        .ok_or_else(|| invalid(SbomDefect::CannotParse))?;

    match submitted_string(object, "bomFormat")? {
        Some(CYCLONEDX_BOM_FORMAT) => {}
        // Naming a format that is not CycloneDX at all: a BOM type no scan
        // reads, rather than a member carrying something it cannot hold.
        Some(_) => return Err(invalid(SbomDefect::UnsupportedFormat("bomFormat"))),
        // Absent: the member the specification requires states no format.
        None => return Err(invalid(SbomDefect::InvalidValue("bomFormat"))),
    }

    match submitted_string(object, "specVersion")? {
        Some(CYCLONEDX_SPEC_VERSION) => {}
        // A CycloneDX revision other than the one a scan reads: again a BOM
        // type this operation does not scan.
        Some(_) => return Err(invalid(SbomDefect::UnsupportedFormat("specVersion"))),
        // Absent: the member the specification requires states no revision.
        None => return Err(invalid(SbomDefect::InvalidValue("specVersion"))),
    }

    // The document's own members the report is built from, before anything is
    // scanned: a member CycloneDX does not allow this type at is refused here
    // rather than rewritten when the report is rendered.
    validate_report_members(object)?;

    // The same accessor every assembly level reads this member through, so the
    // document level cannot drift from them about what `components` may hold:
    // `None` is the absent-or-`null` document that carries no component list.
    let components = submitted_components(object)?;

    // Count the WHOLE tree against the documented limit, not just the top
    // level: a nested assembly's components are scanned, so they count. The
    // limit is enforced inside the walk, as the count passes it.
    //
    // This runs FIRST, ahead of every other walk over the submitted component
    // tree, because that is the guarantee the pass documents
    // ([`collect_component_refs`]): a document declaring far more components
    // than a scan accepts is refused having walked only what the limit allows,
    // and nothing of the tree past the ceiling is retained — which holds only
    // while no earlier pass has already walked it. Every later walk over the
    // tree (the carried-over refs below, the resolution after them) therefore
    // runs on a tree the ceiling has already bounded, and an over-ceiling
    // document is answered the limit clause rather than whatever defect a
    // later pass would have found in the part of the tree the limit refuses.
    //
    // The refs collected HERE are the submitted tree's own, and decide only
    // whether the submitted document repeats one: they are the refs the report
    // REPLACES, so they reserve nothing in it.
    let mut total = 0usize;
    if let Some(entries) = components {
        let mut submitted_refs = BTreeSet::new();
        collect_component_refs(entries, 0, &mut submitted_refs, &mut total)?;
    }

    // What the report will already name an element by, read off the submitted
    // document BEFORE anything is identified: the refs the scan assigns are
    // minted past these, so the answered document holds the same uniqueness
    // rule it refuses a submitted one for breaking. A document naming two of
    // these kept sites by one ref is refused here, since the report carries
    // both of them over as submitted and could not name either differently.
    let mut refs = ReportRefs::carried_over(object)?;

    let Some(components) = components else {
        return Ok(ParsedSbom {
            components_value: None,
            components: Vec::new(),
            refs,
        });
    };

    let mut resolved = Vec::with_capacity(total);
    let normalized = resolve_component_tree(components, 0, &mut refs, &mut resolved)?;
    Ok(ParsedSbom {
        components_value: Some(Value::Array(normalized)),
        components: resolved,
        refs,
    })
}

// ---------------------------------------------------------------------------
// Findings
// ---------------------------------------------------------------------------

/// Which published advisory a report NAMES a matched vulnerability by.
///
/// A vulnerability in a package built by a distribution that maintains its own
/// security stream is published twice: by the vulnerability database that
/// assigned it an id, and by that distribution's vendor under its own advisory
/// id ([`crate::state::VendorAdvisory`]). The request says which of the two the
/// report names it by (`useVendorAdvisories`), and the vendor's is used only
/// where the matched record holds one — a package whose vendor published no
/// advisory is named by the database id whatever the request asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AdvisoryIdentity {
    /// Name every reported vulnerability by its vulnerability-database id.
    Database,
    /// Name a reported vulnerability by the vendor advisory published for it,
    /// where the vendor published one.
    Vendor,
}

impl AdvisoryIdentity {
    /// The identity a report asked for with `use_vendor_advisories` names its
    /// vulnerabilities by.
    fn of(use_vendor_advisories: bool) -> Self {
        if use_vendor_advisories {
            Self::Vendor
        } else {
            Self::Database
        }
    }
}

/// The publication one reported vulnerability is NAMED by: the id the report
/// states for it, the publisher that issued the advisory under that id, and the
/// page that publisher published it at (where it publishes one).
///
/// Borrowed from the matched record, so a report never holds a second copy of
/// either publication.
#[derive(Debug, Clone, Copy)]
struct ReportedAdvisory<'a> {
    id: &'a str,
    source: &'a str,
    source_url: Option<&'a str>,
}

/// One advisory matched against one component of the submitted document.
#[derive(Debug, Clone)]
struct Finding {
    component: ScannedComponent,
    advisory: VulnRecord,
    /// Which of the advisory's publications the report this finding belongs to
    /// names it by, as the request asked ([`AdvisoryIdentity`]).
    identity: AdvisoryIdentity,
}

impl Finding {
    /// The publication the report names this match's vulnerability by.
    ///
    /// The one place that resolution is taken, so every report form, the node
    /// grouping of the per-advisory form and the audit record all name a
    /// vulnerability by the same publication — and so a request asking for
    /// vendor advisory ids where the matched record holds none is answered the
    /// database id rather than nothing.
    fn reported(&self) -> ReportedAdvisory<'_> {
        match (self.identity, self.advisory.vendor_advisory.as_ref()) {
            (AdvisoryIdentity::Vendor, Some(vendor)) => ReportedAdvisory {
                id: &vendor.id,
                source: &vendor.source,
                source_url: vendor.url.as_deref(),
            },
            _ => ReportedAdvisory {
                id: &self.advisory.cve_id,
                source: &self.advisory.source,
                source_url: self.advisory.source_url.as_deref(),
            },
        }
    }

    /// What identifies this MATCH, so that a scan reports it once.
    ///
    /// A match is one component against one advisory the store holds for that
    /// component's package: the lookup resolved every record matched here by
    /// the component's own coordinate, so at one component a record is
    /// identified by the vulnerability it states. Two records stating one
    /// vulnerability for one component are the same advisory held twice and are
    /// ONE match; records stating DIFFERENT vulnerabilities are different
    /// matches, even where one vendor advisory publishes both of them under a
    /// single id.
    ///
    /// Read off the stored record alone, never off [`Self::reported`]: which
    /// publication a report NAMES a vulnerability by is the request's choice,
    /// and it cannot decide whether two matches are one.
    fn match_identity(&self) -> (usize, &str) {
        (self.component.position, &self.advisory.cve_id)
    }
}

/// Reduce `findings` to the scan's distinct matches and put them in the order
/// the report lists them.
///
/// The collapse is taken over the WHOLE set, by [`Finding::match_identity`], and
/// before any order is imposed — not over the neighbours of an ordered set — so
/// how many findings a report carries is decided by the submitted document and
/// the advisory data alone and cannot depend on the sequence they are listed in.
/// The first match the walk found survives, which is the advisory the store
/// holds first for the component, so a repeat of this `@idempotent` scan keeps
/// the same one.
///
/// The order is the report's own, and deterministic for the same reason: by the
/// affected component's POSITION in the document walk — the sequence every other
/// per-component list of the same report is in — then by the id the
/// vulnerability is REPORTED under, so the sequence is the one a reader of the
/// answered report sees, and last by the vulnerability-database id, which
/// separates two vulnerabilities reported under one vendor advisory id. The
/// position is compared as the number it is, not as the decimal spelled in the
/// component's ref, so the tenth component's finding follows the second's.
fn settle_report_findings(findings: &mut Vec<Finding>) {
    let mut matched: HashSet<(usize, String)> = HashSet::new();
    findings.retain(|finding| {
        let (position, cve_id) = finding.match_identity();
        matched.insert((position, cve_id.to_string()))
    });
    findings.sort_by(|a, b| {
        (a.component.position, a.reported().id, &a.advisory.cve_id)
            .cmp(&(b.component.position, b.reported().id, &b.advisory.cve_id))
    });
}

/// Write `value` into `out` in a canonical form: every object's members in
/// ascending key order, no insignificant whitespace.
///
/// The ordering is done HERE rather than left to `serde_json`'s own
/// serialization, which is only key-ordered while the crate is built without
/// its `preserve_order` feature — a feature any crate in the workspace graph
/// can turn on, since cargo features are additive. The document being hashed
/// came from `aws_smithy_types::Document::Object`, i.e. a `HashMap` whose
/// iteration order differs per instance, so under `preserve_order` an
/// insertion-ordered map would give the SAME document two different
/// serializations and break the digest below. Sorting at this site makes the
/// canonical form independent of how any map iterates.
///
/// `None` when a value cannot be rendered at all (a non-finite number), which
/// the caller answers rather than hashing a form that drops it, and once `depth`
/// passes the bound the submitted document was parsed under: the bound belongs at
/// every site that recurses over caller-chosen input, so a future caller hashing
/// a document [`document_to_json`] did not already bound cannot reintroduce an
/// unbounded recursion here.
fn write_canonical_json(value: &Value, out: &mut String, depth: usize) -> Option<()> {
    if depth > MAX_SBOM_DEPTH {
        return None;
    }
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(n) => out.push_str(&n.to_string()),
        // `to_string` of a `Value::String` is the JSON-escaped literal, so two
        // documents differing only inside a string stay distinguishable.
        Value::String(_) => out.push_str(&serde_json::to_string(value).ok()?),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_canonical_json(item, out, depth + 1)?;
            }
            out.push(']');
        }
        Value::Object(members) => {
            let mut keys: Vec<&String> = members.keys().collect();
            keys.sort();
            out.push('{');
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).ok()?);
                out.push(':');
                write_canonical_json(members.get(key)?, out, depth + 1)?;
            }
            out.push('}');
        }
    }
    Some(())
}

/// Hex sha-256 over the canonical JSON form of the submitted document.
///
/// Two requests carrying the same SBOM with different member order or
/// whitespace share a digest, because [`write_canonical_json`] renders both the
/// same way. That is what makes a repeat of this `@idempotent` operation
/// recognisable, and what keeps the derived `serialNumber` stable for one
/// document across runs and toolchains.
///
/// `None` when the document cannot be rendered canonically: a degenerate digest
/// would be shared by every such document, which would make two different
/// documents look like a repeat of one another, so the failure is reported
/// instead.
fn sbom_digest(sbom: &Value) -> Option<String> {
    let mut canonical = String::new();
    write_canonical_json(sbom, &mut canonical, 0)?;
    Some(hex::encode(sha2::Sha256::digest(canonical.as_bytes())))
}

/// A UUID URN for the report's CycloneDX `serialNumber`, derived from the
/// document digest.
///
/// Content-derived rather than random so that a repeat of this `@idempotent`
/// scan answers with the identical report. The version nibble is 8 (RFC 9562
/// "custom" UUID) and the variant nibble is `a` (`0b10`), so the value is a
/// well-formed UUID in the `urn:uuid:` form CycloneDX requires.
///
/// The 32 nibbles are grouped from the character vector itself rather than by
/// slicing the joined string, so the grouping cannot depend on each character
/// being one byte wide.
fn serial_number_from_digest(digest: &str) -> String {
    let mut nibbles: Vec<char> = digest.chars().take(32).collect();
    if nibbles.len() < 32 {
        nibbles.resize(32, '0');
    }
    nibbles[12] = '8';
    nibbles[16] = 'a';
    let group = |range: std::ops::Range<usize>| -> String { nibbles[range].iter().collect() };
    format!(
        "urn:uuid:{}-{}-{}-{}-{}",
        group(0..8),
        group(8..12),
        group(12..16),
        group(16..20),
        group(20..32)
    )
}

/// `instant` as an RFC 3339 timestamp, the form CycloneDX `metadata.timestamp`
/// takes.
fn rfc3339(instant: SystemTime) -> String {
    let since_epoch = instant.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = i64::try_from(since_epoch.as_secs()).unwrap_or(i64::MAX);
    aws_smithy_types::DateTime::from_secs_and_nanos(seconds, since_epoch.subsec_nanos())
        .fmt(aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_default()
}

/// The stored severity spellings that name one of the four rated severities,
/// each paired with the bucket a finding rated at it is summarised under.
///
/// ONE table, read by both report forms through [`SeverityBucket::of`], so a
/// spelling added here reaches the CycloneDX `ratings[].severity` and the
/// Inspector-native `severity` — and the per-bucket totals beside it — together
/// instead of one form rating an advisory the other rates differently. A
/// spelling is matched case-folded: the store keeps Inspector's uppercase
/// spelling and every report form spells a severity in lowercase, which is also
/// why the table's own spelling is the reported one.
const NAMED_SEVERITIES: &[(&str, SeverityBucket)] = &[
    ("critical", SeverityBucket::Critical),
    ("high", SeverityBucket::High),
    ("medium", SeverityBucket::Medium),
    ("low", SeverityBucket::Low),
];

/// What a scan summary counts a finding rated outside [`NAMED_SEVERITIES`]
/// under, and the spelling the Inspector forms report such a rating as.
const OTHER_SEVERITY: &str = "other";

/// The CycloneDX `ratings[].severity` spellings for a stored severity that is
/// none of [`NAMED_SEVERITIES`]: the remaining rated values the CycloneDX 1.5
/// schema enumerates (`info`, `none`), each with the stored spellings that state
/// it.
const CYCLONEDX_UNRATED_SEVERITIES: &[(&str, &str)] =
    &[("info", "info"), ("informational", "info"), ("none", "none")];

/// What the CycloneDX form rates a stored severity it recognises no spelling of:
/// the schema's own catch-all, rather than a value the schema does not allow
/// there.
const CYCLONEDX_UNKNOWN_SEVERITY: &str = "unknown";

/// The CycloneDX `ratings[].severity` spelling of a stored severity.
///
/// The CycloneDX 1.5 schema enumerates the severity values in lowercase
/// (`critical`, `high`, `medium`, `low`, `info`, `none`, `unknown`). The four
/// rated ones are spelled by [`NAMED_SEVERITIES`], the table the Inspector forms
/// read as well; only the values that exist in this schema alone
/// ([`CYCLONEDX_UNRATED_SEVERITIES`]) and this form's own fallback are decided
/// here.
fn cyclonedx_severity(stored: &str) -> String {
    match SeverityBucket::of(stored) {
        // The spellings only this schema rates, folded once for the lookup.
        SeverityBucket::Other => {
            let lowered = stored.to_ascii_lowercase();
            CYCLONEDX_UNRATED_SEVERITIES
                .iter()
                .find(|(spelling, _)| *spelling == lowered)
                .map_or(CYCLONEDX_UNKNOWN_SEVERITY, |(_, severity)| *severity)
                .to_string()
        }
        named => named.as_str().to_string(),
    }
}

/// The buckets a scan's findings are summarised over.
///
/// A scan summary reports a total per rated severity plus one `other` total,
/// which is what a finding rated outside the four named severities (or not
/// rated at all) is counted under — so every finding is counted exactly once,
/// however it is rated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SeverityBucket {
    Critical,
    High,
    Medium,
    Low,
    Other,
}

impl SeverityBucket {
    /// The bucket a stored severity falls in, read from [`NAMED_SEVERITIES`]:
    /// a spelling that table does not carry is rated at none of the four named
    /// severities, so it falls in [`Self::Other`].
    fn of(stored: &str) -> Self {
        let lowered = stored.to_ascii_lowercase();
        NAMED_SEVERITIES
            .iter()
            .find(|(spelling, _)| *spelling == lowered)
            .map_or(Self::Other, |(_, bucket)| *bucket)
    }

    /// The bucket's reported spelling — the same table's spelling the CycloneDX
    /// rating is rendered from, so the two forms spell one rating alike. Only
    /// the catch-all bucket, which no stored spelling names, is spelled here:
    /// every other variant is spelled by [`NAMED_SEVERITIES`], which must carry
    /// one spelling for each of them.
    fn as_str(self) -> &'static str {
        match self {
            Self::Other => OTHER_SEVERITY,
            named => NAMED_SEVERITIES
                .iter()
                .find(|(_, bucket)| *bucket == named)
                .map_or(OTHER_SEVERITY, |(spelling, _)| *spelling),
        }
    }
}

/// What a scan found, counted: how many findings fell in each severity bucket,
/// and how many of them report a malicious package.
///
/// Every total is a count over the matched [`Finding`] set, so a scan that
/// matched nothing summarises as zeros rather than as nothing: the report says
/// "scanned, nothing found", which is a different answer from "no counts
/// reported".
#[derive(Debug, Default, Clone, Copy)]
struct ScanSummary {
    critical: usize,
    high: usize,
    medium: usize,
    low: usize,
    other: usize,
    malicious_packages: usize,
}

impl ScanSummary {
    /// Summarise `findings`: each counts once in the bucket its reported
    /// severity falls in, and again under `malicious_packages` when the
    /// advisory it matched is a malicious-package detection
    /// ([`CWE_EMBEDDED_MALICIOUS_CODE`]).
    fn of(findings: &[Finding]) -> Self {
        let mut summary = Self::default();
        for finding in findings {
            let counter = match SeverityBucket::of(&finding.advisory.inspector_severity) {
                SeverityBucket::Critical => &mut summary.critical,
                SeverityBucket::High => &mut summary.high,
                SeverityBucket::Medium => &mut summary.medium,
                SeverityBucket::Low => &mut summary.low,
                SeverityBucket::Other => &mut summary.other,
            };
            *counter += 1;
            if finding
                .advisory
                .cwes
                .contains(&CWE_EMBEDDED_MALICIOUS_CODE)
            {
                summary.malicious_packages += 1;
            }
        }
        summary
    }

    /// The Inspector report's per-severity count object: one member per bucket,
    /// always present.
    fn vulnerability_count(&self) -> Value {
        json!({
            "critical": self.critical,
            "high": self.high,
            "medium": self.medium,
            "low": self.low,
            "other": self.other,
        })
    }

    /// The same summary as the CycloneDX report carries it: namespaced
    /// `metadata.properties` entries, each value the decimal count (CycloneDX
    /// types a `properties[].value` as a string).
    fn cyclonedx_properties(&self) -> Vec<Value> {
        [
            ("critical_vulnerabilities", self.critical),
            ("high_vulnerabilities", self.high),
            ("medium_vulnerabilities", self.medium),
            ("low_vulnerabilities", self.low),
            ("other_vulnerabilities", self.other),
            ("malicious_packages", self.malicious_packages),
        ]
        .into_iter()
        .map(|(name, count)| {
            json!({
                "name": format!("{INSPECTOR_PROPERTY_NAMESPACE}:{name}"),
                "value": count.to_string(),
            })
        })
        .collect()
    }
}

/// Whether a purl in one ecosystem NAMES its packages with a `namespace`.
///
/// purl defines the namespace per type, and in most ecosystems it is what
/// qualifies the name into a package: the maven groupId, the module path of a
/// Go module, a composer vendor, the distribution an OS package was built by.
/// A coordinate in such an ecosystem carrying no namespace identifies no
/// package at all — which is a different answer from the scanner holding no
/// rule for the package a coordinate does identify. Where the namespace is
/// optional (an npm scope) or the ecosystem has none (PyPI, RubyGems,
/// crates.io, NuGet), the `name` alone identifies the package.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Namespace {
    /// The coordinate names a package only together with its namespace.
    Required,
    /// The `name` alone names the package.
    Optional,
}

/// The purl ecosystems this scanner scans, each with the Amazon Inspector
/// `packageManager` it reports a finding in that ecosystem under and whether a
/// purl names a package in it with a `namespace`.
///
/// This is the scanner's COVERAGE, and it answers two questions at once: which
/// package-manager vocabulary a finding is reported in, and whether a component
/// could be ruled on at all (see [`SkipReason`]). Keeping it as one table is
/// what keeps those two answers from disagreeing — an ecosystem reported as
/// `OTHER` is precisely one the scan draws no conclusions in.
///
/// The purl `type` keys are the specification's own (lowercase) type names.
const SCANNED_ECOSYSTEMS: &[(&str, &str, Namespace)] = &[
    // An npm scope is optional, and PyPI, crates.io, RubyGems and NuGet have no
    // namespace at all: the name alone is the package.
    ("npm", "NPM", Namespace::Optional),
    ("pypi", "PIP", Namespace::Optional),
    ("cargo", "CARGO", Namespace::Optional),
    ("gem", "BUNDLER", Namespace::Optional),
    ("nuget", "NUGET", Namespace::Optional),
    // A maven artifact is named by its group, a Go module by its path and a
    // composer package by its vendor.
    ("maven", "POM", Namespace::Required),
    ("golang", "GOMOD", Namespace::Required),
    ("composer", "COMPOSER", Namespace::Required),
    // The OS package ecosystems are all reported under one package manager, and
    // each names the DISTRIBUTION its packages were built by: `debian`,
    // `redhat`, `alpine`. The same package name is a different package, with
    // different advisories, in each of them, so a coordinate naming none of
    // them identifies no OS package.
    ("deb", "OS", Namespace::Required),
    ("rpm", "OS", Namespace::Required),
    ("apk", "OS", Namespace::Required),
];

/// The Amazon Inspector `packageManager` the OS package ecosystems are reported
/// under, and so the entry of [`SCANNED_ECOSYSTEMS`] that says an ecosystem's
/// purl `namespace` names the DISTRIBUTION its packages were built by.
const OS_PACKAGE_MANAGER: &str = "OS";

/// Does a purl in this ecosystem name the DISTRIBUTION its packages were built
/// by in its `namespace`, rather than a part of the package's own name?
///
/// Read off [`SCANNED_ECOSYSTEMS`] — the OS package ecosystems are exactly the
/// ones reported under [`OS_PACKAGE_MANAGER`] — so the table that says WHICH
/// ecosystems those are is the one that says what their namespace means.
fn namespace_is_distribution(package_type: &str) -> bool {
    scanned_ecosystem(package_type)
        .is_some_and(|(package_manager, _)| package_manager == OS_PACKAGE_MANAGER)
}

/// The Inspector `packageManager` and namespace rule for a purl ecosystem this
/// scanner scans, and `None` for an ecosystem outside [`SCANNED_ECOSYSTEMS`].
///
/// The purl specification makes the `type` case-insensitive and canonically
/// lowercase, so the lookup folds it.
fn scanned_ecosystem(package_type: &str) -> Option<(&'static str, Namespace)> {
    let lowered = package_type.to_ascii_lowercase();
    SCANNED_ECOSYSTEMS
        .iter()
        .find(|(ty, _, _)| *ty == lowered)
        .map(|(_, package_manager, namespace)| (*package_manager, *namespace))
}

/// The Amazon Inspector `packageManager` name for a purl ecosystem.
///
/// Maps the purl `type` the SBOM states onto the package-manager vocabulary
/// Inspector reports findings under; an ecosystem outside that vocabulary is
/// reported as `OTHER` rather than invented.
fn inspector_package_manager(package_type: &str) -> &'static str {
    scanned_ecosystem(package_type).map_or("OTHER", |(package_manager, _)| package_manager)
}

/// The `bom-ref` a vulnerability node the scan appends names ITSELF by: the
/// advisory the node reports and the component of the report it affects — the
/// pair the node is, so two nodes of one report never prefer one spelling.
///
/// What the report ANSWERS under is decided by the mint
/// ([`ReportRefs::vulnerability`]), which is what keeps the spelling clear of
/// the refs the submitted document already carries.
fn vulnerability_ref(finding: &Finding) -> String {
    format!(
        "vuln:{}:{}",
        finding.reported().id,
        finding.component.bom_ref
    )
}

/// The CycloneDX `vulnerability` object for one finding, named by `bom_ref`.
///
/// `detail` decides how much the node says about the vulnerability: a truncated
/// report carries the vulnerability's own `id` and the components it `affects`
/// and nothing else, so everything below the early return is what an
/// untruncated one adds. The node's `bom-ref` is kept either way — it names the
/// NODE rather than saying anything about the vulnerability, and it is what
/// keeps one ref of the answered document naming exactly one element of it.
///
/// The node names the advisory's publisher once, with the page that publisher
/// published the advisory at beside it (`VulnRecord::source_url`) — the one link
/// a report carries. Everything else that could carry an address does not: a
/// RATING names only the scoring vendor that produced it, since the rating is
/// not a publication to dereference, and the node carries no `advisories`
/// member, because CycloneDX types each entry of that member as a reference URL
/// and this service publishes no reference pages.
fn cyclonedx_vulnerability(
    finding: &Finding,
    bom_ref: &str,
    detail: VulnerabilityDetail,
) -> Value {
    let advisory = &finding.advisory;
    // The publication the report names this vulnerability by: the advisory id
    // and the publisher that issued it, which the request chooses between where
    // the package's vendor published one of its own ([`Finding::reported`]).
    let reported = finding.reported();
    // The components of the report this node affects: in this form one node is
    // one match, so it affects the component that was matched.
    let affects = json!([ { "ref": finding.component.bom_ref } ]);
    if detail == VulnerabilityDetail::IdAndAffectedComponents {
        return json!({
            "bom-ref": bom_ref,
            "id": reported.id,
            "affects": affects,
        });
    }
    // Every rating is scored BY a vendor, so its source names that vendor and
    // nothing more. Which publication NAMES the vulnerability does not change
    // who SCORED it: the scores below are the vulnerability database's and
    // Inspector's own, whichever advisory id the node is reported under.
    let rating_source = json!({ "name": advisory.source });
    let mut source = Map::new();
    source.insert("name".to_string(), json!(reported.source));
    insert_reported(
        &mut source,
        "url",
        reported
            .source_url
            .map(|page| Value::String(page.to_string())),
    );
    let source = Value::Object(source);

    // The operation's documentation states the output "reports NVD and CVSS
    // scores when NVD and CVSS scores are available" and warns that the two can
    // disagree, so each is reported under the source that produced it — and a
    // rating whose vector the advisory does not carry is OMITTED rather than
    // claimed. `method` is read from the vector's own version prefix.
    let mut ratings: Vec<Value> = Vec::with_capacity(3);
    if !advisory.cvss_v3_vector.is_empty() {
        ratings.push(json!({
            // The advisory's own publisher is what scored it.
            "source": rating_source,
            "score": advisory.cvss_v3_score,
            "severity": cyclonedx_severity(&advisory.nvd_severity),
            "method": cvss_method(&advisory.cvss_v3_vector),
            "vector": advisory.cvss_v3_vector,
        }));
    }
    if !advisory.inspector_cvss_vector.is_empty() {
        ratings.push(json!({
            "source": { "name": INSPECTOR_RATING_SOURCE },
            "score": advisory.inspector_score,
            "severity": cyclonedx_severity(&advisory.inspector_severity),
            "method": cvss_method(&advisory.inspector_cvss_vector),
            "vector": advisory.inspector_cvss_vector,
        }));
    }
    // The exploit-probability rating, reported under its own scoring vendor
    // beside the severity ones: it answers a different question (how likely is
    // this to be exploited) on a different scale (a probability), so it is one
    // more entry of the per-vendor set and not a restatement of a CVSS score. An
    // advisory the scoring system has published no estimate for carries no such
    // entry rather than a claimed zero.
    if let Some(probability) = advisory.epss_score {
        ratings.push(json!({
            "source": { "name": EPSS_RATING_SOURCE },
            "score": probability,
            "method": EPSS_RATING_METHOD,
        }));
    }

    let mut properties = vec![json!({
        "name": format!("{INSPECTOR_PROPERTY_NAMESPACE}:package_type"),
        "value": inspector_package_manager(&finding.component.package_type),
    })];
    if let Some(fixed) = &advisory.fixed_in_version {
        properties.push(json!({
            "name": format!("{INSPECTOR_PROPERTY_NAMESPACE}:fixed_in_version"),
            "value": fixed,
        }));
    }

    json!({
        "bom-ref": bom_ref,
        "id": reported.id,
        "source": source,
        "ratings": ratings,
        // CycloneDX 1.5 types `vulnerability.cwes` as an array of CWE integers.
        "cwes": advisory.cwes,
        "description": advisory.description,
        "published": advisory.published,
        "updated": advisory.modified,
        "affects": affects,
        "properties": properties,
    })
}

/// The CycloneDX `metadata.tools.services` entry the scanning service reports
/// itself under.
///
/// `version` is the BUILD IDENTITY of the scanner that answered the request,
/// read from the service's own state ([`crate::state::ScannerBuild`]) — it
/// describes the scanner, so it is never taken from the packaging of whatever
/// is serving it.
fn scanner_service(scanner_version: &str) -> Value {
    json!({
        "name": SCANNER_SERVICE_NAME,
        "version": scanner_version,
    })
}

/// The one member a deprecated 1.4 `metadata.tools[]` entry — the CycloneDX
/// tool object — declares that the component form it is reported as has no
/// member of that name for: the tool's vendor, which the mapping reports at the
/// component `publisher` ([`tool_component`]) and which is therefore read by
/// the rule that member is read by.
const TOOL_VENDOR_MEMBER: &str = "vendor";

/// The component `type` a tool is reported under when the entry states none.
///
/// The tool object declares no `type` and the component form requires one of
/// the specification's classification enumeration
/// ([`CYCLONEDX_COMPONENT_TYPES`]), under which a tool is an application.
const TOOL_COMPONENT_TYPE: &str = "application";

/// A deprecated 1.4-style `metadata.tools[]` entry as the tool COMPONENT the
/// 1.5 object form holds, or a refusal when a member of the entry carries a
/// JSON type CycloneDX does not allow there, or when the entry states none of
/// the members the component form requires.
///
/// CycloneDX 1.5 replaces the array of `{vendor, name, version}` tool objects
/// with an object carrying `components` and `services`, and the scan reports
/// itself under the latter — so a submitted array is carried over into
/// `components` rather than dropped, mapping `vendor` onto the component
/// `publisher` the specification names.
///
/// The entry's own members are read through the same accessors every other
/// member of the report is ([`validate_component_members`], which is the one
/// list of them): what this builds is a COMPONENT of a report the response
/// presents as a CycloneDX 1.5 BOM, so a member of a type the specification
/// does not allow cannot be copied into it — the identically named member of a
/// `components[]` entry is refused by that same rule
/// ([`resolve_component_tree`] calls the same function), and a report carrying
/// it here would state the caller sent a tool component no consumer of that
/// document can read. `vendor` is the only member read on its own
/// ([`TOOL_VENDOR_MEMBER`]), because it is the only one the component form
/// names nothing of.
///
/// Everything else the entry carries is carried over AS SUBMITTED, for the
/// reason the whole report is: it ADDS to the submitted document rather than
/// restating a fixed list of members, so a member beside the ones the tool
/// object declares is preserved rather than dropped. `vendor` is reported at
/// the `publisher` the mapping names rather than beside it, which is also the
/// member an entry naming `publisher` itself is carried over at. `type` is the
/// one member the scan STATES where the entry does not: the tool object
/// declares none, and the component form requires one of the specification's
/// classification enumeration, under which a tool is a
/// [`TOOL_COMPONENT_TYPE`] — and an entry that does carry one is read through
/// the accessor a `components[]` entry's `type` is read through
/// ([`submitted_component_type`]), so it is carried over and one outside that
/// enumeration is refused rather than replaced.
///
/// Both mappings read the entry's member through its ACCESSOR, so a member
/// present as `null` states no value and is read exactly as an absent member is
/// ([`submitted_string`]): an entry stating no vendor leaves `publisher` to what
/// it submitted there — the member is not written at all when it submitted
/// neither — exactly as an entry stating no classification gets the scan's own.
///
/// `name` is the OTHER member the component form requires, and the one the scan
/// can state nothing for, so an entry naming none is refused through the
/// accessor that decides it for every component of the report
/// ([`required_component_name`]) rather than carried over as a component with no
/// name at all.
///
/// The entry is taken as the MAP every other member accessor of this file takes,
/// because whether an entry is an object at all is the rule
/// [`submitted_tools`] owns, and the entries this is called on come only from
/// the variant that rule constructs.
fn tool_component(object: &Map<String, Value>) -> Result<Value, ScanSbomError> {
    // The one member read for its VALUE here: the component form names nothing
    // of it, so the mapping below reports it at `publisher`.
    let vendor = submitted_string(object, TOOL_VENDOR_MEMBER)?;
    // An entry of the deprecated array form is one of as many as the caller
    // submitted, so its ref is read by the bounded rule an array entry's is.
    validate_component_members(object, ComponentSite::ArrayEntry)?;
    let declared_type = submitted_component_type(object)?;
    // The component form's required members, decided by the rule every
    // component of the report is built by: a classification, which the scan
    // states below where the entry does not, and a name, which it cannot.
    let _name = required_component_name(object)?;
    // An assembly's children are carried over with it, so they are components
    // of the report too and the same rule reads them.
    if let Some(children) = submitted_components(object)? {
        validate_component_subtree(children, 1)?;
    }

    let mut component = Map::new();
    for (member, value) in object {
        if member.as_str() == TOOL_VENDOR_MEMBER {
            continue;
        }
        component.insert(member.clone(), value.clone());
    }
    // Written AFTER the carry-over, so the mapping decides `publisher` for an
    // entry carrying both members whatever order the submitted object is read
    // in — and only where the entry states a vendor VALUE, so an entry stating
    // none keeps the `publisher` it submitted instead of having it overwritten.
    if let Some(vendor) = vendor {
        component.insert("publisher".to_string(), json!(vendor));
    }
    if declared_type.is_none() {
        component.insert("type".to_string(), json!(TOOL_COMPONENT_TYPE));
    }
    Ok(Value::Object(component))
}

/// Report, on every component of `components` the scan drew no conclusion
/// about, WHY it was skipped.
///
/// The annotation is appended to the component's own `properties`, so what the
/// caller submitted there is preserved beside it — never replaced: a
/// `properties` of any other type was refused when the document was validated
/// ([`submitted_properties`]), and is refused here too rather than overwritten,
/// so the rule holds at the site that writes as well as at the site that
/// checks. It holds here by DELEGATION rather than by restatement: the append
/// goes through [`append_array`], which takes the member's type decision from
/// that same accessor. The walk is bounded exactly as the two resolution
/// passes are: the tree it walks came from [`resolve_component_tree`], which
/// refuses anything deeper.
fn annotate_skipped_components(
    components: &mut Value,
    skipped: &HashMap<String, SkipReason>,
    depth: usize,
) -> Result<(), ScanSbomError> {
    if depth > MAX_COMPONENT_NESTING {
        return Ok(());
    }
    let Some(entries) = components.as_array_mut() else {
        return Ok(());
    };
    for entry in entries {
        let Some(object) = entry.as_object_mut() else {
            continue;
        };
        let was_skipped = object
            .get("bom-ref")
            .and_then(Value::as_str)
            .and_then(|bom_ref| skipped.get(bom_ref))
            .copied();
        if let Some(reason) = was_skipped {
            let property = json!({
                "name": format!("{INSPECTOR_PROPERTY_NAMESPACE}:info"),
                "value": reason.info_message(),
            });
            // A component stating no `properties` takes the annotation as its
            // first one, and one carrying a value of another JSON type is
            // refused — both decided by the one rule that reads this member.
            append_array(object, PROPERTIES_MEMBER, vec![property])?;
        }
        if let Some(children) = object.get_mut("components") {
            annotate_skipped_components(children, skipped, depth + 1)?;
        }
    }
    Ok(())
}

/// What the SCAN stamps on a CycloneDX report, beside the findings: the instant
/// it answered at, the serial number it derived for a document that names none,
/// and the build identity of the scanner that answered it.
#[derive(Debug, Clone, Copy)]
struct ReportStamp<'s> {
    /// The content-derived `urn:uuid:` serial number, used only when the
    /// submitted document names none.
    serial_number: &'s str,
    /// The scan's instant, as `metadata.timestamp`.
    timestamp: &'s str,
    /// The scanning service's own build identity, as
    /// `metadata.tools.services[].version`.
    scanner_version: &'s str,
}

/// The input BOM augmented with the scan's results — the `CYCLONE_DX_1_5` form.
///
/// `detail` is carried through to every appended vulnerability node, so this
/// form truncates with the Inspector-native ones rather than answering a
/// truncated request the full report in one format and not the other.
///
/// Every submitted member the report reads is read through the accessor that
/// states the type CycloneDX allows it, so a member this form would otherwise
/// have to replace is REFUSED (the document was already validated against the
/// same accessors, so this is the floor under that check, not a second rule).
fn cyclonedx_report(
    submitted: &Map<String, Value>,
    parsed: &ParsedSbom,
    findings: &[Finding],
    skipped: &HashMap<String, SkipReason>,
    summary: &ScanSummary,
    stamp: ReportStamp<'_>,
    detail: VulnerabilityDetail,
) -> Result<Value, ScanSbomError> {
    let mut report = submitted.clone();

    // `bomFormat`/`specVersion` are preserved: both were checked above, so they
    // already hold the only values this operation accepts.
    report.insert(
        "bomFormat".to_string(),
        Value::String(CYCLONEDX_BOM_FORMAT.to_string()),
    );
    report.insert(
        "specVersion".to_string(),
        Value::String(CYCLONEDX_SPEC_VERSION.to_string()),
    );
    // `serialNumber` identifies the BOM INSTANCE, so a submitted one is
    // PRESERVED for the same reason `version` is below — the report must not
    // misreport what the caller sent — and the content-derived URN is stamped
    // only when the submitted document names none (or names an empty one,
    // which identifies nothing). Either way the value is a function of the
    // submitted document, so a repeat of this `@idempotent` scan answers the
    // identical report.
    let submitted_serial = stated_serial_number(&report)?.is_some();
    if !submitted_serial {
        report.insert(
            "serialNumber".to_string(),
            Value::String(stamp.serial_number.to_string()),
        );
    }
    // `version` is the BOM's own revision number. It is PRESERVED as submitted —
    // the report must not misreport what the caller sent — and only defaulted
    // when the document states none, to the `1` the CycloneDX 1.5 schema
    // defaults it to. A member present as `null` states no value, so it is read
    // as absent and the default is stamped over it
    // ([`submitted_bom_version`]).
    if submitted_bom_version(&report)?.is_none() {
        report.insert("version".to_string(), json!(1));
    }

    // The resolved component tree, with the `bom-ref` this scan assigned on
    // every entry — the ref each `affects[].ref` resolves to — and the
    // scanner's own annotation on every component it drew no conclusion about.
    // A document that stated no component list resolved no tree, so the report
    // states no such member ([`state_resolved_components`]).
    let components = match &parsed.components_value {
        Some(components) => {
            let mut components = components.clone();
            annotate_skipped_components(&mut components, skipped, 0)?;
            Some(components)
        }
        None => None,
    };
    state_resolved_components(&mut report, components);

    // The submitted `metadata` is the object the scan ADDS to: its own members
    // are carried over and the scan's are written beside them.
    let mut metadata = match submitted_metadata(&report)? {
        Some(existing) => existing.clone(),
        None => Map::new(),
    };
    metadata.insert(
        "timestamp".to_string(),
        Value::String(stamp.timestamp.to_string()),
    );

    // The scan reports WHO scanned the document: the scanning service, under
    // `metadata.tools.services`, beside whatever the submitted document already
    // said about the tools that produced it.
    let mut tools = match submitted_tools(&metadata)? {
        SubmittedTools::Absent => Map::new(),
        SubmittedTools::Object(existing) => existing.clone(),
        SubmittedTools::Entries(entries) => {
            let mut object = Map::new();
            object.insert(
                "components".to_string(),
                Value::Array(
                    entries
                        .into_iter()
                        .map(tool_component)
                        .collect::<Result<Vec<Value>, ScanSbomError>>()?,
                ),
            );
            object
        }
    };
    // The scanning service is APPENDED to whatever services the submitted
    // `tools` already named, by the one writer every member the report appends
    // at goes through.
    append_array(
        &mut tools,
        SERVICES_MEMBER,
        vec![scanner_service(stamp.scanner_version)],
    )?;
    metadata.insert("tools".to_string(), Value::Object(tools));

    // And WHAT it found, as the namespaced scan summary, appended to the
    // document's own `metadata.properties` rather than replacing them.
    append_array(
        &mut metadata,
        PROPERTIES_MEMBER,
        summary.cyclonedx_properties(),
    )?;

    report.insert("metadata".to_string(), Value::Object(metadata));

    // The scan's findings are APPENDED to whatever vulnerability nodes the
    // submitted document already carried, through the same writer the arrays
    // above are appended by: this is the member the report writes its own result
    // at, and a report that replaced it would answer 200 while discarding every
    // node the caller sent.
    //
    // Each appended node is named by the same mint the components were
    // ([`ReportRefs`]), so a node the submitted document already carries under
    // the ref this scan prefers keeps that ref and the appended one gets a ref
    // of its own: one ref names one element of the answered document.
    let mut refs = parsed.refs.clone();
    let found: Vec<Value> = findings
        .iter()
        .map(|finding| {
            let bom_ref = refs.vulnerability(vulnerability_ref(finding));
            cyclonedx_vulnerability(finding, &bom_ref, detail)
        })
        .collect();
    append_array(&mut report, VULNERABILITIES_MEMBER, found)?;

    Ok(Value::Object(report))
}

/// Which of the two Inspector-native forms a report is rendered in.
///
/// Both carry the same envelope and report the same matches; the form decides
/// how a `vulnerabilities` node is built. Either way that member is a LIST of
/// vulnerability nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InspectorForm {
    /// `INSPECTOR`: one node per match — one component against one advisory —
    /// carrying no vendor-advisory data.
    PerMatch,
    /// `INSPECTOR_ALT`: one node per matched advisory, carrying every component
    /// of this scan that advisory affects plus the vendor advisories published
    /// for it.
    PerAdvisory,
}

impl InspectorForm {
    /// How the report for `output_format` lists its vulnerability nodes.
    ///
    /// The grouping belongs to the FORMAT, not to the Inspector-native
    /// envelope: the CycloneDX document lists one `vulnerabilities[]` node per
    /// MATCH exactly as the `INSPECTOR` form does ([`cyclonedx_report`]), so
    /// both read as [`Self::PerMatch`], and only `INSPECTOR_ALT` collapses the
    /// matches of one advisory into one node. One mapping, so what the audit
    /// record says a scan reported ([`reported_finding_ids`]) is read off the
    /// same grouping the report the caller was answered is rendered from.
    fn of(output_format: OutputFormat) -> Self {
        match output_format {
            OutputFormat::CycloneDx15 | OutputFormat::Inspector => Self::PerMatch,
            OutputFormat::InspectorAlt => Self::PerAdvisory,
        }
    }
}

/// The vulnerability NODES a report rendered under `form` lists, each as the
/// matches that one node carries, in the order the report lists them.
///
/// This is the one place a report's node list is decided, for every
/// `outputFormat`: a form that reports one node per match yields one
/// single-match group per finding, in the findings' own report order, and the
/// per-advisory form yields one group per matched advisory.
///
/// The per-advisory groups are keyed by the matched ADVISORY — a vulnerability
/// as it applies to one package, which is what one stored record is — so every
/// match in a group shares the package the node names, and a vulnerability
/// affecting two packages reports one node per package rather than one node
/// naming whichever came first. The package is the advisory's whole coordinate,
/// distribution included, so one vulnerability published for two distributions'
/// builds of one name reports a node per distribution. The key also orders the
/// nodes (by id, then by the package), so a repeat of this `@idempotent` scan
/// answers the identical list.
fn report_nodes(findings: &[Finding], form: InspectorForm) -> Vec<Vec<&Finding>> {
    match form {
        InspectorForm::PerMatch => findings.iter().map(|finding| vec![finding]).collect(),
        InspectorForm::PerAdvisory => {
            let mut by_advisory: BTreeMap<(&str, &str, &str, &str), Vec<&Finding>> =
                BTreeMap::new();
            for finding in findings {
                let advisory = &finding.advisory;
                by_advisory
                    .entry((
                        finding.reported().id,
                        advisory.package_type.as_str(),
                        advisory.distribution.as_deref().unwrap_or_default(),
                        advisory.package_name.as_str(),
                    ))
                    .or_default()
                    .push(finding);
            }
            by_advisory.into_values().collect()
        }
    }
}

/// The vulnerability ids the report for `output_format` LISTS, in the order it
/// lists them — what [`crate::state::ScanRecord::finding_ids`] states.
///
/// Read off the same node grouping the report is rendered from
/// ([`report_nodes`]), so the record describes the list the caller was actually
/// answered for every modeled format rather than the match set behind it: one
/// entry per reported node, naming the advisory that node reports. A form that
/// reports one node per match therefore records one id per match, and the
/// per-advisory form records one id per node — so the matches of one advisory,
/// which share a node, are recorded once, and the node order the response
/// enumerates is the order the record is in.
fn reported_finding_ids(findings: &[Finding], output_format: OutputFormat) -> Vec<String> {
    report_nodes(findings, InspectorForm::of(output_format))
        .iter()
        .filter_map(|matches| {
            matches
                .first()
                .map(|finding| finding.reported().id.to_string())
        })
        .collect()
}

/// Write one member of a report object, and only where there is a value to
/// write there.
///
/// A report states what the scan KNOWS about a match, so a member the matched
/// record (or the submitted component) holds no value at is LEFT OUT of the
/// object rather than written as the JSON literal `null`, which states the
/// member is there and valued at nothing. This is the rule every report form of
/// this handler expresses "no such value" by — a rating whose vector the
/// advisory does not carry is not in `ratings`, a fix that has not shipped is
/// not among the `properties` ([`cyclonedx_vulnerability`]), and a component
/// with no coordinate names none in its `messages[]` entry — so the forms, all
/// projections of one record, can never disagree about it.
///
/// An object that exists only to carry such a value carries nothing when the
/// value is absent, so it is written through this same rule rather than as an
/// empty wrapper.
fn insert_reported(object: &mut Map<String, Value>, name: &str, value: Option<Value>) {
    if let Some(value) = value {
        object.insert(name.to_string(), value);
    }
}

/// The `vulnerablePackages[]` entry for one matched component.
///
/// The version the fix shipped in and the component's `purl` are reported only
/// where they are held: an advisory with no shipped fix and a component the
/// submitted document gave no coordinate for each carry no such member
/// ([`insert_reported`]).
fn inspector_vulnerable_package(finding: &Finding) -> Value {
    let component = &finding.component;
    let mut entry = Map::new();
    entry.insert(
        "name".to_string(),
        Value::String(component.package_name.clone()),
    );
    entry.insert(
        "version".to_string(),
        Value::String(component.version.clone()),
    );
    entry.insert(
        "packageManager".to_string(),
        Value::String(inspector_package_manager(&component.package_type).to_string()),
    );
    insert_reported(
        &mut entry,
        "fixedInVersion",
        finding
            .advisory
            .fixed_in_version
            .as_ref()
            .map(|fixed| Value::String(fixed.clone())),
    );
    insert_reported(
        &mut entry,
        "purl",
        component.purl.as_ref().map(|purl| Value::String(purl.clone())),
    );
    entry.insert(
        "bomRef".to_string(),
        Value::String(component.bom_ref.clone()),
    );
    Value::Object(entry)
}

/// The vendor advisories published for one matched advisory — the `INSPECTOR_ALT`
/// form's per-node vendor data.
///
/// One entry per matched advisory, every member of it a projection of the matched
/// [`VulnRecord`]: the publication the report names the vulnerability by (its id
/// and the publisher that issued it, which is the package vendor's own advisory
/// where the request asked for one and the record holds it —
/// [`Finding::reported`]), the BASE
/// (NVD) severity the record holds — reported here beside the Inspector-adjusted
/// `severity` on the node rather than instead of it, which is exactly the
/// discrepancy the operation's documentation warns of — and the instants the
/// advisory was published and last revised. The entry names the advisory by
/// identifier and publisher and carries no link, for the reason
/// [`inspector_finding`] gives.
///
/// The member is modelled as a LIST of vendor advisories, so the single
/// projection is returned as a one-element list rather than as a bare object.
fn vendor_advisories(finding: &Finding) -> Vec<Value> {
    let advisory = &finding.advisory;
    let reported = finding.reported();
    vec![json!({
        "id": reported.id,
        "source": reported.source,
        "severity": SeverityBucket::of(&advisory.nvd_severity).as_str(),
        "vendorCreatedAt": advisory.published,
        "vendorUpdatedAt": advisory.modified,
    })]
}

/// One `INSPECTOR_ALT` vulnerability node: the advisory `matches` all share,
/// every component of this scan it affects, and the vendor advisories for it.
///
/// The node is the same projection of the advisory the `INSPECTOR` form reports,
/// so the two forms can never disagree about a match; it differs only in listing
/// one `vulnerablePackages[]` entry per affected component and in carrying
/// `vendorAdvisories`. `None` for an empty group, which names no advisory.
///
/// `detail` decides how much the node says about the vulnerability, exactly as
/// it does for the per-match form: the affected components are what a truncated
/// node lists beside the advisory id, while `vendorAdvisories` says what the
/// advisory's publisher published about the vulnerability and so is one of the
/// members truncation leaves out.
fn inspector_alt_vulnerability(
    matches: &[&Finding],
    detail: VulnerabilityDetail,
) -> Option<Value> {
    let primary = matches.first()?;
    let mut node = inspector_finding(primary, detail);
    if let Value::Object(members) = &mut node {
        members.insert(
            "vulnerablePackages".to_string(),
            Value::Array(
                matches
                    .iter()
                    .map(|finding| inspector_vulnerable_package(finding))
                    .collect(),
            ),
        );
        if detail == VulnerabilityDetail::Full {
            members.insert(
                "vendorAdvisories".to_string(),
                Value::Array(vendor_advisories(primary)),
            );
        }
    }
    Some(node)
}

/// The Inspector-native finding for one match.
///
/// `detail` decides how much the node says about the vulnerability: a truncated
/// report carries only the advisory `id` and the `vulnerablePackages` the
/// vulnerability affects, so everything below the early return is what an
/// untruncated one adds.
///
/// The advisory is named by its `source` and `id` alone: this form carries
/// neither `sourceUrl` nor `referenceUrls`, so the only address any report form
/// publishes is the publisher's page the CycloneDX node names on its own
/// `source` (see [`cyclonedx_vulnerability`]).
///
/// Every member the matched record holds no value at is reported the way the
/// CycloneDX node reports one — by not being there at all
/// ([`insert_reported`]) — so the two forms say "no such value" the same way.
fn inspector_finding(finding: &Finding, detail: VulnerabilityDetail) -> Value {
    let advisory = &finding.advisory;
    let component = &finding.component;
    // The publication this report names the vulnerability by, exactly as the
    // CycloneDX node resolves it ([`Finding::reported`]).
    let reported = finding.reported();
    if detail == VulnerabilityDetail::IdAndAffectedComponents {
        return json!({
            "id": reported.id,
            "vulnerablePackages": [ inspector_vulnerable_package(finding) ],
        });
    }
    let remediation = advisory
        .fixed_in_version
        .as_ref()
        .map(|fixed| format!("Update {} to {fixed} or later.", component.package_name));

    // The adjusted (Inspector) and base (advisory) scores are each reported
    // only when the advisory carries the vector they were computed from, and
    // with the CVSS version that vector names rather than an assumed one.
    let adjusted = cvss_version(&advisory.inspector_cvss_vector).map(|version| {
        json!({
            "score": advisory.inspector_score,
            "scoringVector": advisory.inspector_cvss_vector,
            "version": version,
            "scoreSource": INSPECTOR_RATING_SOURCE,
        })
    });
    let base: Vec<Value> = cvss_version(&advisory.cvss_v3_vector)
        .map(|version| {
            json!({
                "source": advisory.source,
                "version": version,
                "baseScore": advisory.cvss_v3_score,
                "scoringVector": advisory.cvss_v3_vector,
            })
        })
        .into_iter()
        .collect();

    let mut node = Map::new();
    node.insert("id".to_string(), json!(reported.id));
    node.insert(
        "title".to_string(),
        json!(format!("{} - {}", reported.id, component.package_name)),
    );
    // The report spells a severity the way it spells the per-severity counts
    // beside it, so a reader keying on one can read the other.
    node.insert(
        "severity".to_string(),
        json!(SeverityBucket::of(&advisory.inspector_severity).as_str()),
    );
    node.insert("description".to_string(), json!(advisory.description));
    node.insert("source".to_string(), json!(reported.source));
    node.insert(
        "cwes".to_string(),
        json!(advisory
            .cwes
            .iter()
            .map(|cwe| format!("CWE-{cwe}"))
            .collect::<Vec<String>>()),
    );
    node.insert("vendorCreatedAt".to_string(), json!(advisory.published));
    node.insert("vendorUpdatedAt".to_string(), json!(advisory.modified));
    node.insert("inspectorScore".to_string(), json!(advisory.inspector_score));
    // The exploit-probability estimate, reported beside the severity scores
    // for the same reason the CycloneDX form reports it beside its CVSS
    // ratings: it is a different quantity on a different scale. Absent for
    // an advisory the scoring system has published no estimate for.
    insert_reported(
        &mut node,
        "epss",
        advisory
            .epss_score
            .map(|probability| json!({ "score": probability })),
    );
    // The adjusted score and the remediation text are each the only thing the
    // object around them carries, so an advisory holding neither reports
    // neither the value nor the wrapper that would be empty without it.
    insert_reported(
        &mut node,
        "inspectorScoreDetails",
        adjusted.map(|adjusted| json!({ "adjustedCvss": adjusted })),
    );
    node.insert("cvss".to_string(), Value::Array(base));
    node.insert(
        "vulnerablePackages".to_string(),
        Value::Array(vec![inspector_vulnerable_package(finding)]),
    );
    insert_reported(
        &mut node,
        "remediation",
        remediation.map(|text| json!({ "recommendation": { "text": text } })),
    );
    Value::Object(node)
}

/// How an Inspector-native report presents the vulnerabilities it reports: the
/// node grouping the requested `outputFormat` lists them in, and how much each
/// node says about the vulnerability it reports.
///
/// The two travel together because every node of one report is built by both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ReportShape {
    /// The node grouping the format lists its vulnerabilities in.
    form: InspectorForm,
    /// How much each node says about its vulnerability (`truncated`).
    detail: VulnerabilityDetail,
}

/// The Inspector-native report — the `INSPECTOR` and `INSPECTOR_ALT` forms.
///
/// Both carry the same envelope and the same matches, computed from the same
/// findings as the CycloneDX form, so the formats can never disagree. In BOTH,
/// `vulnerabilities` is a LIST of vulnerability nodes, each an object naming at
/// least the advisory `id` and the `severity` it was rated at: a client reads a
/// report's collection member by indexing and iterating the entities in it, so
/// an entity collection is never presented as a map keyed by one of the
/// entities' own fields. The forms differ in how a node is built
/// ([`InspectorForm`]): `INSPECTOR` reports one node per match, in the report's
/// order, with no vendor-advisory data; `INSPECTOR_ALT` reports one node per
/// matched advisory, listing every component that advisory affects, and carries
/// `vendorAdvisories` on each node — the data a caller selects that form in
/// order to read.
///
/// What the report says about the scan as a whole is NOT chosen either: beside
/// `vulnerabilities` it carries the unconditional per-severity
/// `vulnerability_count`, and `messages`, one entry per component the scan drew
/// no conclusion about — each carrying the condition that fired for it — so a
/// reader can tell a clean scan from an uncovered one, and an uncovered
/// ecosystem from an uncovered package, instead of reading an empty report as
/// any of them.
///
/// The rest of the ENVELOPE IS CHOSEN, NOT MODELLED. `sbom` is a Smithy
/// `document`, so the wrapper members (`scanId`, `scanTimestamp`, `sbomFormat`,
/// `sbomSpecVersion`, `componentCount`, `findingCount`) are this emulator's
/// choice. `findingCount` counts MATCHES — one component against one advisory —
/// which is the `vulnerabilities` length in the `INSPECTOR` form and at least it
/// in `INSPECTOR_ALT`, where the matches of one advisory share a node. What is
/// NOT chosen is the content of a match: every field of it is a projection of a
/// matched [`crate::state::VulnRecord`] onto the component it was matched
/// against, the same records the CycloneDX form reports — and how much of that
/// projection a node carries is the request's own `detail`
/// ([`VulnerabilityDetail`]), which every form honours.
fn inspector_report(
    scan_id: &str,
    timestamp: &str,
    component_count: usize,
    findings: &[Finding],
    messages: Vec<Value>,
    summary: &ScanSummary,
    shape: ReportShape,
) -> Value {
    let ReportShape { form, detail } = shape;
    // The node list is decided once, by the form, in [`report_nodes`] — the
    // same grouping the recorded scan reads the ids it reports off — and this
    // renders a node from each group.
    let nodes = report_nodes(findings, form);
    let vulnerabilities: Vec<Value> = match form {
        InspectorForm::PerMatch => nodes
            .iter()
            .filter_map(|matches| {
                matches
                    .first()
                    .map(|finding| inspector_finding(finding, detail))
            })
            .collect(),
        InspectorForm::PerAdvisory => nodes
            .iter()
            .filter_map(|matches| inspector_alt_vulnerability(matches, detail))
            .collect(),
    };

    json!({
        "scanId": scan_id,
        "scanTimestamp": timestamp,
        "sbomFormat": CYCLONEDX_BOM_FORMAT,
        "sbomSpecVersion": CYCLONEDX_SPEC_VERSION,
        "componentCount": component_count,
        "findingCount": findings.len(),
        "vulnerabilities": vulnerabilities,
        "vulnerability_count": summary.vulnerability_count(),
        "messages": messages,
    })
}

// ---------------------------------------------------------------------------
// The operation
// ---------------------------------------------------------------------------

/// The `ScanSbom` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ScanSbom<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ScanSbom<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ScanSbom<Eng>
{
    type Input = ScanSbomInput;
    type Output = ScanSbomOutput;
    type Error = ScanSbomError;

    const NAME: &'static str = "ScanSbom";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::SCAN_SBOM_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::SCAN_SBOM_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // IAM decides a signed call before the service acts on the request, so
        // the gate is asked FIRST: with no store guard held, against the
        // resource this operation's own modeled path addresses, and before the
        // submitted document is read. A refused caller is told nothing the scan
        // would have computed and leaves no record behind.
        if let Some(message) = crate::service::authorization::refusal(
            &*self.engine,
            ctx,
            Self::NAME,
            &crate::service::authorization::resource_addressed(ctx.parts(), SCAN_SBOM_PATH),
        ) {
            return Err(denied(message));
        }

        let state = crate::state::service_state(&*self.engine)
            .ok_or_else(|| internal("the inspector-scan vulnerability database is unavailable"))?;

        // `outputFormat` is OPTIONAL, and a request that names none is answered
        // the Inspector-native report: the format a scan reports in by default
        // is the service's own, not the CycloneDX document the request carried.
        //
        // An `outputFormat` outside the modeled enum never reaches here — the
        // boundary refuses it against the model's own value set, before any
        // handler runs — so this arm is the defensive floor under that check,
        // and it names the member and the values it accepts.
        let output_format = match input.output_format.as_deref() {
            None => OutputFormat::Inspector,
            Some(requested) => OutputFormat::from_wire(requested).ok_or_else(|| {
                // The member that failed is the request's own `outputFormat`,
                // not one of the submitted document's, so the refusal names
                // that member and states the same class of failure a
                // member-level defect of the document does.
                let condition = format!(
                    "{OUTPUT_FORMAT_MEMBER} must be one of {}, got \"{requested}\"",
                    super::types::OUTPUT_FORMAT_VALUES.join(", ")
                );
                refused(condition)
            })?,
        };

        // The flags the request states about the REPORT itself, each
        // documented with the value a request that states nothing is answered
        // under: `truncated` defaults to false (each vulnerability reported as
        // the whole projection of the advisory), `scanDuplicates` to false
        // (the entries the document identifies as duplicates of an earlier one
        // are skipped), and `useVendorAdvisories` to false (a vulnerability is
        // named by its vulnerability-database id even where the package's
        // vendor published an advisory of its own). Held beside the format as
        // the options this report was asked with, because together they are
        // what decides whether a second request for one document is a repeat of
        // this one.
        let options = ScanOptions {
            output_format,
            truncated: input.truncated.unwrap_or(false),
            scan_duplicates: input.scan_duplicates.unwrap_or(false),
            use_vendor_advisories: input.use_vendor_advisories.unwrap_or(false),
        };
        let detail = VulnerabilityDetail::of(options.truncated);
        let identity = AdvisoryIdentity::of(options.use_vendor_advisories);

        // A document this operation cannot take in at all (too deeply nested,
        // or carrying a number JSON cannot express) is refused for the same
        // class as one that is not a JSON object: it does not parse.
        let submitted =
            document_to_json(&input.sbom, 0).ok_or_else(|| invalid(SbomDefect::CannotParse))?;
        let parsed = parse_sbom(&submitted)?;
        // The submitted document as the object every member is read off.
        // `parse_sbom` has already refused anything that is not one, so this
        // arm is the defensive floor under that check.
        let document = submitted
            .as_object()
            .ok_or_else(|| internal("the submitted document is not an object"))?;
        let digest = sbom_digest(&submitted)
            .ok_or_else(|| internal("the submitted document could not be canonicalized"))?;
        // What the caller SENT at this member, read through the accessor the
        // validation pass reads it with ([`submitted_serial_number`]), so one
        // rule decides what the member may hold and which member a refusal
        // names. The record states the submitted value VERBATIM — an empty one
        // included — where the report decides its own stamp by whether that
        // value NAMES an instance ([`stated_serial_number`]), the two readings
        // of the member this crate states once each.
        let serial_number = submitted_serial_number(document)?.map(str::to_string);

        // Match every component against the stored advisories, note WHY the
        // scan drew no conclusion about the ones it could not rule on, read the
        // scanner's build identity, then settle this scan's identity, all under
        // one lock.
        //
        // The entries the document identifies as duplicates of an earlier one
        // are resolved first, from the document alone
        // ([`duplicate_component_refs`]): a request that did not ask for them
        // SKIPS them, so one package carried twice is ruled on once, and a
        // request that did asks every entry to be scanned.
        let duplicates = duplicate_component_refs(&parsed.components);
        let (scan_id, received_at, findings, skipped, scanner_version) = {
            let mut store = state.lock();

            let mut findings: Vec<Finding> = Vec::new();
            // The components the scan could not rule on, each with the skip
            // condition that fired for it: the ecosystem is one the scanner
            // does not scan, or the store holds no advisory for the package at
            // all. Either is a different answer from "a rule applied and
            // cleared this version".
            let mut skipped: HashMap<String, SkipReason> = HashMap::new();
            for component in &parsed.components {
                // A duplicate of an entry already scanned: skipped unless the
                // request asked for duplicates, so neither a finding nor a skip
                // report is drawn for it — the entry it duplicates is what the
                // report rules on.
                if !options.scan_duplicates && duplicates.contains(&component.bom_ref) {
                    continue;
                }
                if let Some(reason) = skip_reason(&store, component) {
                    skipped.insert(component.bom_ref.clone(), reason);
                    // A component the scan drew no conclusion about reports no
                    // finding: one report cannot both rule on a component and
                    // declare that it was not ruled on. The lookup is skipped
                    // rather than run and discarded, so one condition decides
                    // both halves of the report.
                    continue;
                }
                for index in store.matching_advisories(
                    &component.package_type,
                    component.distribution(),
                    &component.package_name,
                    &component.version,
                ) {
                    if let Some(advisory) = store.vulnerability_db.get(index) {
                        findings.push(Finding {
                            component: component.clone(),
                            advisory: advisory.clone(),
                            identity,
                        });
                    }
                }
            }
            // The distinct matches, in the report's own order: one finding per
            // (component, advisory) match, then the sequence a reader of the
            // answered report sees. Both are settled in one place
            // ([`settle_report_findings`]), against the stored records, so a
            // request member that chooses which publication names a
            // vulnerability cannot change how many findings the report carries.
            settle_report_findings(&mut findings);

            // A repeat of an identical scan keeps the IDENTITY the first one
            // minted — same scan id, same instant. The findings themselves are
            // recomputed against the advisory data as it stands now, so a
            // repeat answers the identical report for an unchanged store and
            // reports the current advisories for a changed one, rather than
            // replaying a stale finding set under a fresh identity.
            let already_scanned = store
                .scan_for(&digest, options)
                .map(|record| (record.scan_id.clone(), record.received_at));
            let (scan_id, received_at) = match already_scanned {
                Some(identity) => identity,
                None => (store.next_scan_id(), SystemTime::now()),
            };
            // Recorded either way, so the stored record always describes the
            // report that was just answered. `record_scan` replaces the record
            // for a repeat and bounds the store.
            store.record_scan(ScanRecord {
                scan_id: scan_id.clone(),
                received_at,
                options,
                component_count: parsed.components.len(),
                sbom_serial_number: serial_number,
                // What the RESPONSE lists, which is what this member states:
                // read off the node grouping the requested format's report is
                // rendered from, so the record can never describe a different
                // list from the one the caller was answered.
                finding_ids: reported_finding_ids(&findings, output_format),
                sbom_digest: digest.clone(),
            });
            (
                scan_id,
                received_at,
                findings,
                skipped,
                store.scanner_build().version(),
            )
        };

        let timestamp = rfc3339(received_at);
        let component_count = parsed.components.len();
        let summary = ScanSummary::of(&findings);
        // One message per component the scan drew no conclusion about, carrying
        // the condition that fired for THAT component and naming it by the purl
        // the submitted document states for it — a component the document gives
        // no purl for has no coordinate to name it by, so the entry carries the
        // reason alone.
        let messages: Vec<Value> = parsed
            .components
            .iter()
            .filter_map(|component| {
                skipped
                    .get(&component.bom_ref)
                    .map(|reason| (component, *reason))
            })
            .map(|(component, reason)| {
                let mut message = Map::new();
                insert_reported(
                    &mut message,
                    "purl",
                    component
                        .purl
                        .as_ref()
                        .map(|purl| Value::String(purl.clone())),
                );
                message.insert(
                    "info_message".to_string(),
                    Value::String(reason.info_message().to_string()),
                );
                Value::Object(message)
            })
            .collect();

        let report = match output_format {
            OutputFormat::CycloneDx15 => cyclonedx_report(
                document,
                &parsed,
                &findings,
                &skipped,
                &summary,
                ReportStamp {
                    serial_number: &serial_number_from_digest(&digest),
                    timestamp: &timestamp,
                    scanner_version: &scanner_version,
                },
                detail,
            )?,
            OutputFormat::Inspector | OutputFormat::InspectorAlt => inspector_report(
                &scan_id,
                &timestamp,
                component_count,
                &findings,
                messages,
                &summary,
                ReportShape {
                    form: InspectorForm::of(output_format),
                    detail,
                },
            ),
        };

        let rendered = json_to_document(&report, 0).ok_or_else(|| {
            internal("the vulnerability report nests deeper than it can be serialized")
        })?;

        // Audit record for an operation that WRITES to state (the scan is
        // recorded in the audit store above): who asked, what was scanned, how
        // it ended. Emitted only once the report this reports on has been
        // rendered, so the audit trail never claims a scan the caller was
        // answered an error for. Wire metadata and server-minted identifiers
        // only — never the submitted document, a component coordinate or any
        // part of either.
        ::tracing::info!(
            audit = true,
            operation = "ScanSbom",
            outcome = "scanned",
            caller_akid = %::engine::extract_akid(&ctx.parts().headers),
            scan_id = %scan_id,
            output_format = output_format.as_wire(),
            truncated = options.truncated,
            scan_duplicates = options.scan_duplicates,
            use_vendor_advisories = options.use_vendor_advisories,
            component_count,
            finding_count = findings.len(),
            "sbom scanned"
        );

        Ok(ScanSbomOutput {
            sbom: Some(rendered),
        })
    }
}
