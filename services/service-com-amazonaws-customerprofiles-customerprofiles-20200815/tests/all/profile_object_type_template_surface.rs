// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the profile object type TEMPLATE surface: the two routes this
//! service's Smithy model binds for it — `GET /templates`
//! (`ListProfileObjectTypeTemplates`) and `GET /templates/{TemplateId}`
//! (`GetProfileObjectTypeTemplate`), per `smithy_query(query="operation",
//! operation="GetProfileObjectTypeTemplate,ListProfileObjectTypeTemplates")`.
//!
//! The rules under test:
//!
//! * an input outside the modelled constraints of the operation behind a route is refused
//!   as `BadRequestException` (400) in AWS's validation envelope BEFORE any handler runs —
//!   `GetProfileObjectTypeTemplateRequest$TemplateId` is `name` (len 1..64, pattern
//!   `^[a-zA-Z0-9_-]+$`), and `ListProfileObjectTypeTemplatesRequest` carries `MaxResults`
//!   (`maxSize100`, 1..100) and `NextToken` (`token`, len 1..1024); each bound is driven AT
//!   its published value and one past it;
//! * a template is PREDEFINED by the service — "a predefined ProfileObjectType, such as
//!   'Salesforce-Account' or 'Salesforce-Contact'" — so the listing reports the published
//!   catalogue, one page at a time in `TemplateId` order, and an identifier the catalogue
//!   lists is served with the template's own mapping while one it does not list is
//!   `ResourceNotFoundException` (404). Neither answer depends on any stored state: the
//!   catalogue is the same for every caller.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees — the body AND the `x-amzn-errortype` header an SDK keys its error classes
//! off. The HTTP plumbing is this crate's one test harness, in
//! `tests/all/domain_profile_lifecycle.rs`.

use serde_json::Value;

use crate::domain_profile_lifecycle::{error_code, Emulator};
use crate::profile_object_types::error_message;

/// The shape every refusal of an input is answered as.
const BAD_REQUEST: &str = "BadRequestException";

/// The shape a reference to a template the catalogue does not list is refused as.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// AWS's validation envelope over one clause.
fn one_error(value: &str, member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// A `GET` on `path` is refused as `BadRequestException` (400) — in the body's
/// discriminator and in the error-type header — carrying exactly `message`.
async fn refused(emulator: &Emulator, case: &str, path: &str, message: &str) {
    let (status, error_type, body) = emulator.send_parts("GET", path, None).await;
    assert_eq!(
        (status, error_code(&body), error_type.as_str()),
        (400, BAD_REQUEST, BAD_REQUEST),
        "case {case:?}: expected 400 {BAD_REQUEST} in the body and the error-type header, \
         got {status} {error_type:?} {body:?}"
    );
    let stated = error_message(&body);
    assert_eq!(
        stated, message,
        "case {case:?}: expected the Message {message:?}, got {stated:?} \
         (whole body {body:?})"
    );
}

/// `ListProfileObjectTypeTemplates` over the wire, asserting it succeeded, and answering
/// its `Items` and `NextToken`.
pub(crate) async fn listed_templates(
    emulator: &Emulator,
    case: &str,
    query: &str,
) -> (Vec<Value>, Option<String>) {
    let (status, body) = emulator.send("GET", &format!("/templates{query}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the template listing to answer 200, got {status} {body:?}"
    );
    let items = body
        .get("Items")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected Items in {body:?}"))
        .clone();
    let next_token = body
        .get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    (items, next_token)
}

/// The `TemplateId`s of a page of the listing, in the order the page reported them.
fn template_ids(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .map(|item| {
            item.get("TemplateId")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("expected a TemplateId on the listed item {item:?}"))
                .to_string()
        })
        .collect()
}

/// RULE over `TemplateId`'s two modelled constraints: a value breaking either is refused as
/// `BadRequestException` naming the value, the member path and the requirement it broke.
///
/// The rows differ along which constraint broke (the `@length` ceiling, the `@pattern`) and
/// along the character that breaks the pattern, with the length driven one past 64 and far
/// past it.
#[tokio::test]
async fn a_template_id_outside_its_modelled_constraints_is_refused_before_any_handler() {
    let emulator = Emulator::new();

    // The pattern class: one row per character outside `[a-zA-Z0-9_-]`, in a value that is
    // otherwise a well-formed template id.
    for (case, submitted) in [
        ("a template id carrying a dot", "Salesforce.Account"),
        ("a template id carrying a colon", "arn:aws:template"),
        ("a template id carrying a tilde", "Zendesk~User"),
        ("a template id carrying a plus", "Marketo+Lead"),
    ] {
        refused(
            &emulator,
            case,
            &format!("/templates/{submitted}"),
            &one_error(
                submitted,
                "templateId",
                "Member must satisfy regular expression pattern: ^[a-zA-Z0-9_-]+$",
            ),
        )
        .await;
    }

    // The length class: the ceiling is 64, so one past it and far past it are both refused
    // for the length rather than for the charset, which these values satisfy.
    for (case, submitted) in [
        (
            "a template id one character past the ceiling",
            "t".repeat(65),
        ),
        ("a template id far past the ceiling", "t".repeat(255)),
    ] {
        refused(
            &emulator,
            case,
            &format!("/templates/{submitted}"),
            &one_error(
                &submitted,
                "templateId",
                "Member must have length less than or equal to 64",
            ),
        )
        .await;
    }
}

/// RULE: a `TemplateId` the published catalogue LISTS is served with that template's own
/// mapping, and reading it twice answers the same thing — the catalogue is reference data,
/// so a read of it changes nothing.
///
/// The rows are every template the listing reports, so the assertion spans the whole
/// catalogue rather than one entry, and each row's expected identity comes from the LISTING
/// rather than from a literal in this file.
#[tokio::test]
async fn every_listed_template_is_served_with_its_own_mapping() {
    let emulator = Emulator::new();

    let (items, _) = listed_templates(&emulator, "the whole catalogue", "?max-results=100").await;
    assert!(
        !items.is_empty(),
        "expected the published catalogue to list at least one template, got {items:?}"
    );

    for item in &items {
        let template_id = item
            .get("TemplateId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("expected a TemplateId on {item:?}"))
            .to_string();
        let case = template_id.clone();

        let (status, body) = emulator
            .send("GET", &format!("/templates/{template_id}"), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a listed template to be served, got {status} {body:?}"
        );
        // The three members the listing reports are the template's identity, so the read
        // and the listing must agree about all of them.
        for member in ["TemplateId", "SourceName", "SourceObject"] {
            assert_eq!(
                body.get(member),
                item.get(member),
                "case {case:?}: expected the read to report {member} as the listing does \
                 ({:?}), got {:?}",
                item.get(member),
                body.get(member)
            );
        }
        // A template is what supplies the `Fields` and `Keys` a definition built from it
        // leaves unset, so a served template carries both, and every key reads fields the
        // template defines.
        let fields = body
            .get("Fields")
            .and_then(Value::as_object)
            .unwrap_or_else(|| panic!("case {case:?}: expected Fields in {body:?}"));
        let keys = body
            .get("Keys")
            .and_then(Value::as_object)
            .unwrap_or_else(|| panic!("case {case:?}: expected Keys in {body:?}"));
        assert!(
            !fields.is_empty() && !keys.is_empty(),
            "case {case:?}: expected a mapping on the template, got {fields:?} and {keys:?}"
        );
        for (key_name, definitions) in keys {
            for definition in definitions.as_array().into_iter().flatten() {
                for field_name in definition
                    .get("FieldNames")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let field_name = field_name.as_str().unwrap_or_default();
                    assert!(
                        fields.contains_key(field_name),
                        "case {case:?}: key {key_name:?} reads field {field_name:?}, which \
                         the template does not define: {fields:?}"
                    );
                }
            }
        }
        // `AllowProfileCreation` and `StoreOnly` are modelled with defaults, so the served
        // template states both.
        for member in ["AllowProfileCreation", "StoreOnly"] {
            assert!(
                body.get(member).and_then(Value::as_bool).is_some(),
                "case {case:?}: expected {member} on the served template, got {body:?}"
            );
        }

        // The read changed nothing a later caller sees.
        let (status, again) = emulator
            .send("GET", &format!("/templates/{template_id}"), None)
            .await;
        assert_eq!(
            (status, &again),
            (200, &body),
            "case {case:?}: two reads of a published template must be identical, got \
             {body:?} then {again:?}"
        );
    }
}

/// RULE: a `TemplateId` inside every modelled constraint that the catalogue does NOT list
/// is a template that does not exist — `ResourceNotFoundException` (404), naming the shape
/// and the identifier the request carried.
///
/// The rows span the admissible class: both published length bounds, every character group
/// the pattern admits, the two-part form the published template ids take with a source the
/// service has no template for, and the exact-case variants of a published id — a
/// template id is matched as written, so a differently cased one names no template.
#[tokio::test]
async fn a_template_id_the_catalogue_does_not_list_is_not_found() {
    let emulator = Emulator::new();

    for (case, submitted) in [
        ("a template id at the length floor", "t".to_string()),
        ("a template id at the length ceiling", "t".repeat(64)),
        ("digits alone", "0123456789".to_string()),
        (
            "every character group the pattern admits",
            "aZ9_-".to_string(),
        ),
        ("underscores alone", "_".repeat(3)),
        (
            "the two-part form of a source with no template",
            "Workday-Worker".to_string(),
        ),
        (
            "a published id in another case",
            "salesforce-account".to_string(),
        ),
        (
            "a published id with a suffix",
            "Salesforce-Account-2".to_string(),
        ),
    ] {
        let (status, error_type, body) = emulator
            .send_parts("GET", &format!("/templates/{submitted}"), None)
            .await;
        assert_eq!(
            (status, error_code(&body), error_type.as_str()),
            (404, NOT_FOUND, NOT_FOUND),
            "case {case:?}: expected 404 {NOT_FOUND} in the body and the error-type \
             header, got {status} {error_type:?} {body:?}"
        );
        let stated = error_message(&body);
        let expected = format!("ProfileObjectTypeTemplate {submitted} not found.");
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the Message {expected:?}, got {stated:?} \
             (whole body {body:?})"
        );
    }
}

/// RULE over the listing's two pagination arguments: a page size outside `1..100` or a
/// token longer than 1024 is refused as `BadRequestException` naming the bound it broke.
///
/// Both bounds are driven AT their published value and one past it.
#[tokio::test]
async fn the_template_listing_refuses_a_page_size_or_token_outside_its_modelled_bounds() {
    let emulator = Emulator::new();

    // (case, the submitted page size, the bound it broke)
    for (case, submitted, requirement) in [
        (
            "a page size below the floor",
            "0",
            "Member must have value greater than or equal to 1",
        ),
        (
            "a negative page size",
            "-1",
            "Member must have value greater than or equal to 1",
        ),
        (
            "a page size one past the ceiling",
            "101",
            "Member must have value less than or equal to 100",
        ),
    ] {
        refused(
            &emulator,
            case,
            &format!("/templates?max-results={submitted}"),
            &one_error(submitted, "maxResults", requirement),
        )
        .await;
    }

    // A token one past the modelled ceiling is refused for its length.
    let past_ceiling = "t".repeat(1025);
    refused(
        &emulator,
        "a next token one character past the ceiling",
        &format!("/templates?next-token={past_ceiling}"),
        &one_error(
            &past_ceiling,
            "nextToken",
            "Member must have length less than or equal to 1024",
        ),
    )
    .await;
}

/// RULE: the listing reports the published catalogue in `TemplateId` order, one page of at
/// most `MaxResults` entries at a time, and the token a page hands back resumes at the
/// entry that did not fit — so walking the pages reports every template exactly once,
/// whatever the page size.
///
/// The rows differ along the page size: the floor, a size in between, the modelled ceiling,
/// and no `MaxResults` at all. The route is asked for with its trailing separator too, so
/// both forms resolve to the listing rather than to the single-template read.
#[tokio::test]
async fn the_template_listing_pages_through_the_catalogue_in_template_id_order() {
    let emulator = Emulator::new();

    let (whole, next_token) =
        listed_templates(&emulator, "the whole catalogue", "?max-results=100").await;
    let published = template_ids(&whole);
    let mut ordered = published.clone();
    ordered.sort();
    assert_eq!(
        published, ordered,
        "expected the catalogue in TemplateId order, got {published:?}"
    );
    assert_eq!(
        next_token, None,
        "a page carrying the whole catalogue is the last one, so it hands back no token, \
         got {next_token:?}"
    );

    // Every entry carries the three members that identify a template.
    for item in &whole {
        for member in ["TemplateId", "SourceName", "SourceObject"] {
            assert!(
                item.get(member).and_then(Value::as_str).is_some(),
                "expected {member} on the listed item {item:?}"
            );
        }
    }

    for (case, path) in [
        ("no pagination arguments at all", "".to_string()),
        ("the route's trailing separator", "/".to_string()),
    ] {
        let (items, _) = listed_templates(&emulator, case, &path).await;
        assert!(
            !items.is_empty(),
            "case {case:?}: expected the listing to report the catalogue, got {items:?}"
        );
    }

    for (case, page_size) in [
        ("a page size at the floor", 1usize),
        ("a page size between the bounds", 5),
        ("a page size at the ceiling", 100),
    ] {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // One page more than the catalogue needs would still terminate: the loop stops on
        // the page that hands back no token.
        for _ in 0..=published.len() {
            let query = match &token {
                Some(token) => format!("?max-results={page_size}&next-token={token}"),
                None => format!("?max-results={page_size}"),
            };
            let (items, next) = listed_templates(&emulator, case, &query).await;
            assert!(
                items.len() <= page_size,
                "case {case:?}: expected at most {page_size} entries on a page, got {items:?}"
            );
            walked.extend(template_ids(&items));
            token = next;
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            token, None,
            "case {case:?}: expected the walk to reach the last page, stopped at {token:?}"
        );
        assert_eq!(
            walked, published,
            "case {case:?}: expected the pages to report every template once, in order, \
             got {walked:?}"
        );
    }
}
