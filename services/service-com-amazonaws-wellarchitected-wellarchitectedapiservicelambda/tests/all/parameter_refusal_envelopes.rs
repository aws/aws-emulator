// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for how this service refuses a value bound OUTSIDE the request
//! body — a query parameter — as opposed to one the body carried.
//!
//! Such a value is parsed by the service's own parameter layer rather than read through the
//! schema layer that measures a body, and each class of value has its own refusal. The
//! rules pinned here, each over a TABLE of inputs rather than one recorded request:
//!
//! 1. A member the model REQUIRES whose type enumerates its values states that member's
//!    whole requirement — it has to be present and it has to be one of the published values
//!    — in its `Fields` entry, naming the MEMBER a caller sent, while `Message` states only
//!    the class of the failure. (A member the model leaves optional names the TYPE it was
//!    parsed into instead; `super::schema_finding_wording` pins that form.)
//! 2. A page size outside the bounds the operation serves is refused naming the member and
//!    those bounds, in the envelope the LAYER that measured it answers: the share plane's
//!    own refusal, nested whole inside `Message` with no classification of the exception's
//!    own, for a read of one resource's shares; that layer's sentence, unclassified, for
//!    the read of the share invitations offered to the caller; and this service's own
//!    classified field validation for every other read.
//! 3. The bounds that refusal states are the ones the OPERATION serves: `ListLensShares`
//!    serves a smaller page than its `MaxResults` member publishes, and every value outside
//!    the page it serves is refused against the bounds it serves.
//! 4. A value for a member whose `@pattern` admits the characters of a NAME, and that is
//!    not one, is refused with that member's own requirement — the length it accepts and the
//!    characters it admits — and the rejected value is not echoed back.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization and the boundary walk all run as they do in production. The HTTP
//! client and the resource builders are the shared `super::workload_harness`.

use serde_json::{json, Value};

use super::workload_harness::{encode_path_segment, Answer, Client};

/// The wire error code every refusal in this file carries.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `Message` of a refusal whose findings are all in `Fields`: the class of the failure,
/// with no variable part.
const FIELDS_FAILED: &str = "[Validation] The validation of one or more fields has failed.";

/// The `ValidationExceptionReason` a field validation is classified under, from
/// `smithy_query(query="shape", shape="ValidationExceptionReason")`.
const REASON_FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";

/// The values `ReportFormat` publishes —
/// `smithy_query(query="shape", shape="ReportFormat")` reports `PDF` and `JSON`. Spelled
/// out here rather than read back out of the code under test.
const REPORT_FORMATS: [&str; 2] = ["PDF", "JSON"];

/// The alias of the AWS Well-Architected Framework lens, which `ListLensShares` names its
/// lens by. The refusals here are answered before the lens is resolved, so what the alias
/// names does not decide them.
const FRAMEWORK_LENS: &str = "wellarchitected";

/// The whole `Message` the recorded service answers an out-of-range `ListProfileShares`
/// page size with: the parameter layer's own refusal — its tagged message, its `Fields` as
/// the JSON text they travel in, and its classification — inside this service's tagged
/// message. [`nested_page_size_message`] has to reproduce exactly this for those bounds.
const RECORDED_PAGE_SIZE_MESSAGE: &str = "[Validation] {\"message\":\"[Validation] MaxResults \
     must be between 1 and 50.\",\"fields\":\"[{\\\"Name\\\":\\\"MaxResults\\\",\\\"Message\\\
     \":\\\"MaxResults must be between 1 and 50.\\\"}]\",\"reason\":\"FIELD_VALIDATION_FAILED\"}";

/// A well-formed `ProfileArn` (`^arn:aws[-a-z]*:wellarchitected:…:profile/[a-z0-9]+$`) that
/// names no stored profile: a page size is judged before the path's resource is resolved,
/// so a row about the page size needs no profile of its own.
fn profile_arn() -> String {
    format!(
        "arn:aws:wellarchitected:us-west-2:{}:profile/0123456789abcdef",
        engine::emulator_account_id()
    )
}

/// A well-formed `TemplateArn` (`@length(50, 250)` plus the modelled
/// `…:review-template/[a-f0-9]{32}$`) that names no stored review template, for the same
/// reason.
fn template_arn() -> String {
    format!(
        "arn:aws:wellarchitected:us-west-2:{}:review-template/{}",
        engine::emulator_account_id(),
        "0".repeat(32)
    )
}

/// The whole `Message` a page size outside `min..=max` is refused with.
fn nested_page_size_message(member: &str, min: i64, max: i64) -> String {
    let sentence = format!("{member} must be between {min} and {max}.");
    let fields = format!("[{{\"Name\":\"{member}\",\"Message\":\"{sentence}\"}}]");
    format!(
        "[Validation] {{\"message\":\"[Validation] {sentence}\",\"fields\":{},\"reason\":\"{}\"}}",
        Value::String(fields),
        REASON_FIELD_VALIDATION_FAILED
    )
}

/// Assert the shared facts of a refusal and hand back its body.
fn refused(answer: &Answer, case: &str) -> Value {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {answer:?}"
    );
    assert_eq!(
        answer.error_code, VALIDATION_EXCEPTION,
        "case {case:?}: expected {VALIDATION_EXCEPTION}, got {answer:?}"
    );
    answer.body.clone()
}

/// Rule 1: `GetConsolidatedReport$Format` is `@httpQuery("Format")`, `@required` and
/// targets `ReportFormat` (`smithy_query(query="operation",
/// operation="GetConsolidatedReport")`), so a value outside that set is refused naming the
/// MEMBER and stating both halves of its requirement, with the class sentence in `Message`.
///
/// Rows differ along the value sent: a lowercased published member, a value no enumerated
/// type of this service publishes, a value of another enumerated type, and the empty
/// string.
#[tokio::test]
async fn a_required_query_enum_states_the_members_whole_requirement() {
    let client = Client::new();
    // The values a caller may send, as the sentence lists them: sorted, the last joined by
    // "or", so the list is stable whatever order the model declares them in.
    let mut admitted = REPORT_FORMATS;
    admitted.sort_unstable();
    let listed = format!("{} or {}", admitted[0], admitted[1]);
    let sentence = format!("Format must be present in request and it's value must be {listed}.");

    for sent in ["json", "CSV", "PENDING", ""] {
        let case = format!("Format={sent}");
        let answer = client
            .send("GET", &format!("/consolidatedReport?Format={sent}"), None)
            .await;
        let body = refused(&answer, &case);
        assert_eq!(
            body.get("Message").and_then(Value::as_str),
            Some(FIELDS_FAILED),
            "case {case:?}: Message states the class of the failure, got {body:?}"
        );
        assert_eq!(
            body.get("Reason").and_then(Value::as_str),
            Some(REASON_FIELD_VALIDATION_FAILED),
            "case {case:?}: a refused member value is a field validation, got {body:?}"
        );
        assert_eq!(
            body.get("Fields"),
            Some(&json!([{ "Name": "Format", "Message": sentence }])),
            "case {case:?}: Fields must name the member and its requirement, got {body:?}"
        );
    }

    // Every value the type publishes is served, so the refusals above are about the value.
    for sent in REPORT_FORMATS {
        let answer = client
            .send("GET", &format!("/consolidatedReport?Format={sent}"), None)
            .await;
        assert_eq!(
            answer.status, 200,
            "case {sent:?}: a published ReportFormat must be served, got {answer:?}"
        );
    }
}

/// How a read answers a page size outside the page it serves. Which form a read answers is
/// a property of the LAYER that measured the value, not of the request.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PageSizeForm {
    /// The share plane's refusal, nested whole inside `Message`, with no classification of
    /// the exception's own: the reads of ONE resource's shares.
    Nested,
    /// The share plane's sentence, stated directly, with no classification: the read of the
    /// share invitations offered to the caller.
    DirectUnclassified,
    /// This service's own field validation: the sentence in `Message` and the modelled
    /// classification. Every other paginated read.
    DirectClassified,
}

/// One paginated read whose `MaxResults` travels in the query string, and the page it
/// serves.
struct PagedRead {
    case: &'static str,
    uri: String,
    /// The bounds the refusal of an out-of-range page size states for this read.
    served: (i64, i64),
    form: PageSizeForm,
}

/// Every such read of this service, each with the page it serves and the envelope it
/// answers. The modelled range is `@range(min: 1, max: 50)` for all of them but
/// `GetConsolidatedReport`, whose own `MaxResults` is `@range(min: 1, max: 15)`
/// (`smithy_query(query="operation",
/// operation="ListProfileShares,ListTemplateShares,ListShareInvitations,ListLensShares,ListProfiles,GetConsolidatedReport")`);
/// `ListLensShares` serves a page smaller than the one its member publishes, which is what
/// rule 3 is about.
fn paged_reads() -> Vec<PagedRead> {
    vec![
        PagedRead {
            case: "ListProfileShares",
            uri: format!("/profiles/{}/shares", encode_path_segment(&profile_arn())),
            served: (1, 50),
            form: PageSizeForm::Nested,
        },
        PagedRead {
            case: "ListTemplateShares",
            uri: format!("/templates/shares/{}", encode_path_segment(&template_arn())),
            served: (1, 50),
            form: PageSizeForm::Nested,
        },
        PagedRead {
            case: "ListLensShares",
            uri: format!("/lenses/{FRAMEWORK_LENS}/shares"),
            served: (1, 10),
            form: PageSizeForm::Nested,
        },
        PagedRead {
            case: "ListShareInvitations",
            uri: "/shareInvitations".to_string(),
            served: (1, 50),
            form: PageSizeForm::DirectUnclassified,
        },
        PagedRead {
            case: "ListProfiles",
            uri: "/profileSummaries".to_string(),
            served: (1, 50),
            form: PageSizeForm::DirectClassified,
        },
        PagedRead {
            case: "GetConsolidatedReport",
            uri: "/consolidatedReport?Format=JSON".to_string(),
            served: (1, 15),
            form: PageSizeForm::DirectClassified,
        },
    ]
}

/// Rule 2 and rule 3: a page size outside the page a read serves is refused naming the
/// member and the bounds that read SERVES — which for one of them is narrower than the
/// bounds its member publishes — in the envelope the layer that measured it answers: the
/// share plane's refusal nested whole inside `Message` for a read of one resource's shares,
/// that layer's sentence with no classification for the read of the caller's invitations,
/// and this service's own classified field validation for every other read.
///
/// Rows cross every such read of this service with the page sizes outside the range it
/// serves: one below the minimum, zero, one past the maximum and far past it.
#[tokio::test]
async fn an_out_of_range_query_page_size_is_refused_in_the_layers_own_envelope() {
    // The builder reproduces the recorded envelope for the bounds the recorded request
    // broke, so every row below is that same text over its own bounds.
    assert_eq!(
        nested_page_size_message("MaxResults", 1, 50),
        RECORDED_PAGE_SIZE_MESSAGE,
        "the nested envelope must be the one the recorded refusal carries"
    );

    let client = Client::new();
    for read in paged_reads() {
        let (min, max) = read.served;
        let sentence = format!("MaxResults must be between {min} and {max}.");
        let separator = if read.uri.contains('?') { '&' } else { '?' };
        for asked in [min - 2, min - 1, max + 1, max * 20] {
            let case = format!("{} MaxResults {asked}", read.case);
            let answer = client
                .send(
                    "GET",
                    &format!("{}{separator}MaxResults={asked}", read.uri),
                    None,
                )
                .await;
            let body = refused(&answer, &case);
            let (expected_message, expected_reason) = match read.form {
                PageSizeForm::Nested => (nested_page_size_message("MaxResults", min, max), ""),
                PageSizeForm::DirectUnclassified => (format!("[Validation] {sentence}"), ""),
                PageSizeForm::DirectClassified => (
                    format!("[Validation] {sentence}"),
                    REASON_FIELD_VALIDATION_FAILED,
                ),
            };
            assert_eq!(
                body.get("Message").and_then(Value::as_str),
                Some(expected_message.as_str()),
                "case {case:?}: unexpected Message, got {body:?}"
            );
            assert_eq!(
                body.get("Reason").and_then(Value::as_str),
                Some(expected_reason),
                "case {case:?}: unexpected Reason, got {body:?}"
            );
            assert_eq!(
                body.get("Fields"),
                Some(&json!([{ "Name": "MaxResults", "Message": sentence }])),
                "case {case:?}: Fields must name the member and the bounds served, got {body:?}"
            );
        }

        // ON each bound of the page it serves the value is not refused at all, so the rows
        // above are about the page size. What the read then answers is its own suite's to
        // pin: a read whose path names nothing resolves to a 404, which is not this refusal.
        for asked in [min, max] {
            let case = format!("{} MaxResults {asked}", read.case);
            let answer = client
                .send(
                    "GET",
                    &format!("{}{separator}MaxResults={asked}", read.uri),
                    None,
                )
                .await;
            assert_ne!(
                answer.status, 400,
                "case {case:?}: a page size the read serves must not be refused, got {answer:?}"
            );
        }
    }
}

/// Rule 4: `ListShareInvitations$TemplateNamePrefix` is `@httpQuery` with
/// `@pattern("^[A-Za-z0-9-_.,:/()@!&?#+'’\\s]+$")` and `@length(max: 100)`
/// (`smithy_query(query="operation", operation="ListShareInvitations")`), so a value that is
/// not a name is refused with that member's own requirement, in `Message` alone, with
/// `Reason` carried holding no value and nothing of the rejected value echoed back.
///
/// Rows differ along which of the member's two string rules the value breaks and along the
/// character that breaks the pattern.
#[tokio::test]
async fn a_value_that_is_not_a_name_states_the_members_requirement() {
    let client = Client::new();
    let expected = "[Validation] Invalid TemplateNamePrefix given (must be 1-128 characters, \
                    allowed characters are A-Z, 0-9, a-z, - _ . , : / ( ) @ ! & # + ' and \u{2019})";

    for sent in [
        // Characters the expression does not admit.
        "tpl*prefix",
        "tpl%prefix",
        "tpl$prefix",
        "<prefix>",
        // Past the member's published length.
        &"t".repeat(101),
        &"t".repeat(400),
    ] {
        let case = format!("TemplateNamePrefix={sent}");
        let answer = client
            .send(
                "GET",
                &format!(
                    "/shareInvitations?TemplateNamePrefix={}",
                    encode_path_segment(sent)
                ),
                None,
            )
            .await;
        let body = refused(&answer, &case);
        assert_eq!(
            body.get("Message").and_then(Value::as_str),
            Some(expected),
            "case {case:?}: the refusal must state the member's requirement, got {body:?}"
        );
        assert_eq!(
            body.get("Reason").and_then(Value::as_str),
            Some(""),
            "case {case:?}: no modelled reason classifies this refusal, got {body:?}"
        );
        assert_eq!(
            body.get("Fields"),
            None,
            "case {case:?}: no per-member finding was produced, got {body:?}"
        );
        assert!(
            !body
                .get("Message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .contains(sent),
            "case {case:?}: the rejected value must not be echoed, got {body:?}"
        );
    }

    // Values the member DOES admit are served, so the refusals above are about the value:
    // characters from across the expression's own set, and the longest value the member
    // accepts.
    for sent in [
        "a",
        "Template-Name_1",
        "name.with,punctuation:/()@!&#+'\u{2019}",
        &"t".repeat(100),
    ] {
        let answer = client
            .send(
                "GET",
                &format!(
                    "/shareInvitations?TemplateNamePrefix={}",
                    encode_path_segment(sent)
                ),
                None,
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {sent:?}: a value the member admits must be served, got {answer:?}"
        );
    }
}
