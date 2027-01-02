// SPDX-License-Identifier: CC0-1.0

//! How this control plane WORDS a refused request, over HTTP through the same router the
//! emulator serves with.
//!
//! Two rules, both about the code and the message a refusal carries rather than about
//! which requests are refused:
//!
//! 1. A value outside a bound the MODEL declares is refused with the one client-input
//!    error this service models — `BadRequestException` (400) — carrying AWS's constraint
//!    envelope: `1 validation error detected: Value '<value>' at '<member path>' failed to
//!    satisfy constraint: <requirement>`. The model declares no `ValidationException`, so
//!    no refusal of this service may name one: a client catching the modelled error would
//!    not catch it.
//! 2. A rule the model states in PROSE — `ruleFilters` "required for RULE_BASED, rejected
//!    for CUSTOM", and a selection mode that "can't be changed after the product is
//!    created" — is refused with that rule as one fixed sentence. The whole message is
//!    fixed text: no member-path template wrapped around it, and nothing taken from the
//!    request or from the stored record, so the same broken rule reads identically
//!    whatever product or value it was broken on.
//!
//! Each table spans the class the rule generalises over rather than the one request a
//! recording carried: the constraint rows differ in constraint class (absent required
//! member, string length floor and ceiling, numeric ceiling, enum set, pattern,
//! collection length), in operation and in where the member is bound (body, nested
//! structure, URI label, query string); the prose rows differ in mode, in the shape of
//! the `ruleFilters` list, and in which operation raises them.

use serde_json::{json, Value};
use service_com_amazonaws_apiportal_apiportalcontrolservice::state::{
    API_SELECTION_MODE_CUSTOM, API_SELECTION_MODE_IMMUTABLE_MESSAGE, API_SELECTION_MODE_RULE_BASED,
    RULE_FILTERS_ONLY_RULE_BASED_MESSAGE, RULE_FILTERS_REQUIRED_MESSAGE,
};

use crate::product_harness::{encode, Answer, Emulator, DESCRIPTION_MAX, DISPLAY_NAME_MAX};

/// The error code this service's model declares for an invalid request
/// (`smithy_query(query="shape", shape="BadRequestException")`, `@httpError 400`).
const BAD_REQUEST: &str = "BadRequestException";

/// The error code the apiportal model declares NOWHERE, and which therefore may not
/// appear on the wire: `smithy_query(query="shape", shape="ValidationException")` answers
/// "shape not found" for this service.
const UNMODELLED_CODE: &str = "ValidationException";

/// `PolicyDocument`'s modelled `@length`, from
/// `smithy_query(query="shape", shape="PolicyDocument")`.
const POLICY_DOCUMENT_MIN: usize = 1;
const POLICY_DOCUMENT_MAX: usize = 307_200;

/// `RuleFilterList`'s modelled `@length` ceiling, from
/// `smithy_query(query="shape", shape="ApiSelectionConfiguration")`.
const RULE_FILTERS_MAX: usize = 6;

/// `MaxResults`' modelled `@range` ceiling for `ListProducts`, from
/// `smithy_query(query="operation", operation="ListProducts")`.
const MAX_RESULTS_CEILING: i64 = 100;

/// `ApiSelectionMode`'s values in the order a refusal LISTS them, which is the order the
/// front door's table of the admissible values is walked and not the order the model declares
/// them in (`smithy_query(query="shape", shape="ApiSelectionMode")` declares `CUSTOM`,
/// `RULE_BASED`; see `enum_value_set_order` for that rule).
const LISTED_API_SELECTION_MODES: &[&str] = &["RULE_BASED", "CUSTOM"];

/// `ResourceOwner`'s values in that same listed order, which for this type agrees with the
/// order the model declares them in
/// (`smithy_query(query="shape", shape="ResourceOwner")`).
const LISTED_RESOURCE_OWNERS: &[&str] = &["ALL", "SELF", "OTHER_ACCOUNTS"];

/// The opening AWS puts on a refusal carrying one broken constraint — fixed text, and
/// the framework's own spelling of it.
const ONE_ERROR: &str = "1 validation error detected: ";

/// A `ruleFilters` list of `count` filters, each selecting one host.
fn host_filters(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| json!({"key": "HOST", "values": [format!("api{index}.example.com")]}))
            .collect(),
    )
}

/// A policy document in the IAM JSON policy language, padded with `Sid` to exactly
/// `length` characters — so the only thing a row varies is its SIZE.
fn policy_document_of_length(length: usize) -> String {
    let skeleton = json!({
        "Statement": [{
            "Sid": "",
            "Effect": "Allow",
            "Principal": {"AWS": "arn:aws:iam::111122223333:root"},
            "Action": "apiportal:GetProduct",
        }],
    })
    .to_string();
    assert!(
        length > skeleton.len(),
        "the padded document must be longer than the skeleton ({} characters)",
        skeleton.len()
    );
    let padding = "a".repeat(length - skeleton.len());
    let padded = skeleton.replacen("\"Sid\":\"\"", &format!("\"Sid\":\"{padding}\""), 1);
    assert_eq!(
        padded.len(),
        length,
        "the padded document must be exactly {length} characters"
    );
    padded
}

/// One request whose value breaks a constraint the MODEL declares.
struct ConstraintCase {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Value,
    /// The dotted member path AWS states the clause at.
    member: &'static str,
    /// The requirement half of the clause, as the framework spells it for that class.
    requirement: String,
}

fn constraint_cases() -> Vec<ConstraintCase> {
    let long_document = policy_document_of_length(POLICY_DOCUMENT_MAX + 1);
    vec![
        ConstraintCase {
            case: "a sharing policy one character over the document ceiling",
            method: "PUT",
            uri: "/products/aaaaaaaaaa/sharingpolicy".to_string(),
            body: json!({"policyDocument": long_document}),
            member: "policyDocument",
            requirement: format!(
                "Member must have length less than or equal to {POLICY_DOCUMENT_MAX}"
            ),
        },
        ConstraintCase {
            case: "a sharing policy document below the length floor",
            method: "PUT",
            uri: "/products/aaaaaaaaaa/sharingpolicy".to_string(),
            body: json!({"policyDocument": ""}),
            member: "policyDocument",
            requirement: format!(
                "Member must have length greater than or equal to {POLICY_DOCUMENT_MIN}"
            ),
        },
        ConstraintCase {
            case: "a create naming no displayName, which the shape requires",
            method: "POST",
            uri: "/products".to_string(),
            body: json!({"description": "no name"}),
            member: "displayName",
            requirement: "Member must not be null".to_string(),
        },
        ConstraintCase {
            case: "a displayName one character over its ceiling",
            method: "POST",
            uri: "/products".to_string(),
            body: json!({"displayName": "n".repeat(DISPLAY_NAME_MAX + 1)}),
            member: "displayName",
            requirement: format!("Member must have length less than or equal to {DISPLAY_NAME_MAX}"),
        },
        ConstraintCase {
            case: "a description one character over its ceiling",
            method: "POST",
            uri: "/products".to_string(),
            body: json!({
                "displayName": "Payments API",
                "description": "d".repeat(DESCRIPTION_MAX + 1),
            }),
            member: "description",
            requirement: format!("Member must have length less than or equal to {DESCRIPTION_MAX}"),
        },
        ConstraintCase {
            case: "a selection mode outside the enum, nested in a structure member",
            method: "POST",
            uri: "/products".to_string(),
            body: json!({
                "displayName": "Payments API",
                "apiSelectionConfiguration": {"apiSelectionMode": "EVERYTHING"},
            }),
            member: "apiSelectionConfiguration.apiSelectionMode",
            requirement: format!(
                "Member must satisfy enum value set: [{}]",
                LISTED_API_SELECTION_MODES.join(", ")
            ),
        },
        ConstraintCase {
            case: "one ruleFilter past the list's ceiling",
            method: "POST",
            uri: "/products".to_string(),
            body: json!({
                "displayName": "Payments API",
                "apiSelectionConfiguration": {
                    "apiSelectionMode": API_SELECTION_MODE_RULE_BASED,
                    "ruleFilters": host_filters(RULE_FILTERS_MAX + 1),
                },
            }),
            member: "apiSelectionConfiguration.ruleFilters",
            requirement: format!("Member must have length less than or equal to {RULE_FILTERS_MAX}"),
        },        ConstraintCase {
            case: "maxResults one past its range ceiling, bound to the query string",
            method: "GET",
            uri: format!("/products?maxResults={}", MAX_RESULTS_CEILING + 1),
            body: Value::Null,
            member: "maxResults",
            requirement: format!(
                "Member must have value less than or equal to {MAX_RESULTS_CEILING}"
            ),
        },
        ConstraintCase {
            case: "a resourceOwner outside the enum, bound to the query string",
            method: "GET",
            uri: "/products?resourceOwner=SOMEONE_ELSE".to_string(),
            body: Value::Null,
            member: "resourceOwner",
            requirement: format!(
                "Member must satisfy enum value set: [{}]",
                LISTED_RESOURCE_OWNERS.join(", ")
            ),
        },
        ConstraintCase {
            case: "a productId outside its pattern, bound to a URI label",
            method: "GET",
            uri: format!("/products/{}", encode("ABCDEFGHIJ")),
            body: Value::Null,
            member: "productId",
            // The expression is quoted WITHOUT the `^`/`$` pair the model writes around it:
            // that pair is how a model demands a whole-string match, and what this service
            // publishes is the character grammar itself.
            requirement: "Member must satisfy regular expression pattern: [a-z0-9]+"
                .to_string(),
        },
        ConstraintCase {
            case: "a productId below its length floor, bound to a URI label",
            method: "GET",
            uri: format!("/products/{}", encode("abc")),
            body: Value::Null,
            member: "productId",
            requirement: "Member must have length greater than or equal to 10".to_string(),
        },
    ]
}

/// Assert `answer` is the modelled refusal of `member` for `requirement`.
fn assert_constraint_refusal(case: &str, answer: &Answer, member: &str, requirement: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: a broken constraint must answer 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert_ne!(
        answer.error_code(),
        UNMODELLED_CODE,
        "case {case:?}: {UNMODELLED_CODE} is not a shape this service models, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.error_code(),
        BAD_REQUEST,
        "case {case:?}: expected {BAD_REQUEST}, got {:?}",
        answer.body
    );
    let message = answer.message();
    assert!(
        message.starts_with(ONE_ERROR),
        "case {case:?}: expected the message to open {ONE_ERROR:?}, got {message:?}"
    );
    let tail = format!("at '{member}' failed to satisfy constraint: {requirement}");
    assert!(
        message.ends_with(&tail),
        "case {case:?}: expected the message to close {tail:?}, got {message:?}"
    );
}

/// Every value outside a modelled bound is the modelled `BadRequestException` carrying
/// AWS's constraint envelope — never an error code this service's model does not declare.
#[tokio::test]
async fn a_broken_constraint_is_the_modelled_bad_request() {
    let emulator = Emulator::new();
    for ConstraintCase {
        case,
        method,
        uri,
        body,
        member,
        requirement,
    } in constraint_cases()
    {
        let answer = emulator.call(method, &uri, &body).await;
        assert_constraint_refusal(case, &answer, member, &requirement);
    }
}

/// The document ceiling's own clause, spelled out: the value half quotes the caller's own
/// `policyDocument` and the requirement names the limit the MODEL declares.
#[tokio::test]
async fn the_sharing_policy_ceiling_quotes_the_document_and_the_modelled_limit() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Over-long policy").await;
    let document = policy_document_of_length(POLICY_DOCUMENT_MAX + 1);

    let answer = emulator
        .put_sharing_policy_document(&product_id, &document)
        .await;
    assert_constraint_refusal(
        "one character past the ceiling",
        &answer,
        "policyDocument",
        &format!("Member must have length less than or equal to {POLICY_DOCUMENT_MAX}"),
    );
    let message = answer.message();
    assert!(
        message.starts_with(&format!("{ONE_ERROR}Value '")),
        "the clause must quote the submitted value, got {message:?}"
    );
    let quoted = message
        .strip_prefix(&format!("{ONE_ERROR}Value '"))
        .and_then(|rest| rest.split_once("' at 'policyDocument'"))
        .map(|(quoted, _)| quoted)
        .unwrap_or_default();
    assert!(
        document.starts_with(&quoted[..quoted.len().min(32)]),
        "the quoted value must be the caller's own document, got {quoted:?}"
    );

    // A document exactly ON the ceiling is accepted, so the refusal is the bound and not
    // the size class.
    let on_the_bound = policy_document_of_length(POLICY_DOCUMENT_MAX);
    let accepted = emulator
        .put_sharing_policy_document(&product_id, &on_the_bound)
        .await;
    assert_eq!(
        accepted.status, 200,
        "a document exactly on the ceiling must be accepted, got {} with {:?}",
        accepted.status, accepted.body
    );
}

/// One row of the prose-rule table: a request, and the ONE fixed sentence it is refused
/// with.
struct ProseCase {
    case: &'static str,
    /// The create this row starts from, or `Value::Null` for a create-only row.
    create: Value,
    /// The configuration the refused call carries.
    configuration: Value,
    /// Whether the refused call is the update rather than the create.
    on_update: bool,
    message: &'static str,
}

fn prose_cases() -> Vec<ProseCase> {
    vec![
        ProseCase {
            case: "a create naming the mode that takes no ruleFilters, with one filter",
            create: Value::Null,
            configuration: json!({
                "apiSelectionMode": API_SELECTION_MODE_CUSTOM,
                "ruleFilters": host_filters(1),
            }),
            on_update: false,
            message: RULE_FILTERS_ONLY_RULE_BASED_MESSAGE,
        },
        ProseCase {
            case: "a create with the most filters the list admits, in that same mode",
            create: Value::Null,
            configuration: json!({
                "apiSelectionMode": API_SELECTION_MODE_CUSTOM,
                "ruleFilters": host_filters(RULE_FILTERS_MAX),
            }),
            on_update: false,
            message: RULE_FILTERS_ONLY_RULE_BASED_MESSAGE,
        },
        ProseCase {
            case: "a create naming the rule-based mode and no ruleFilters at all",
            create: Value::Null,
            configuration: json!({"apiSelectionMode": API_SELECTION_MODE_RULE_BASED}),
            on_update: false,
            message: RULE_FILTERS_REQUIRED_MESSAGE,
        },
        ProseCase {
            case: "an update of a hand-selected product restating it with filters",
            create: json!({"apiSelectionMode": API_SELECTION_MODE_CUSTOM}),
            configuration: json!({
                "apiSelectionMode": API_SELECTION_MODE_CUSTOM,
                "ruleFilters": host_filters(2),
            }),
            on_update: true,
            message: RULE_FILTERS_ONLY_RULE_BASED_MESSAGE,
        },
        ProseCase {
            case: "an update of a rule-based product dropping its filters",
            create: json!({
                "apiSelectionMode": API_SELECTION_MODE_RULE_BASED,
                "ruleFilters": host_filters(1),
            }),
            configuration: json!({"apiSelectionMode": API_SELECTION_MODE_RULE_BASED}),
            on_update: true,
            message: RULE_FILTERS_REQUIRED_MESSAGE,
        },
        ProseCase {
            case: "an update turning a hand-selected product into a rule-based one",
            create: json!({"apiSelectionMode": API_SELECTION_MODE_CUSTOM}),
            configuration: json!({
                "apiSelectionMode": API_SELECTION_MODE_RULE_BASED,
                "ruleFilters": host_filters(1),
            }),
            on_update: true,
            message: API_SELECTION_MODE_IMMUTABLE_MESSAGE,
        },
        ProseCase {
            case: "an update turning a rule-based product into a hand-selected one",
            create: json!({
                "apiSelectionMode": API_SELECTION_MODE_RULE_BASED,
                "ruleFilters": host_filters(3),
            }),
            configuration: json!({"apiSelectionMode": API_SELECTION_MODE_CUSTOM}),
            on_update: true,
            message: API_SELECTION_MODE_IMMUTABLE_MESSAGE,
        },
        ProseCase {
            case: "an update of a product created with no configuration at all",
            create: Value::Null,
            configuration: json!({
                "apiSelectionMode": API_SELECTION_MODE_RULE_BASED,
                "ruleFilters": host_filters(RULE_FILTERS_MAX),
            }),
            on_update: true,
            message: API_SELECTION_MODE_IMMUTABLE_MESSAGE,
        },
    ]
}

/// A rule the model states in prose is refused with that rule as ONE fixed sentence: the
/// message carries no member-path template, no product id, no mode name and no closing
/// period, so two requests breaking the same rule read identically.
#[tokio::test]
async fn a_documented_rule_is_refused_with_its_own_fixed_sentence() {
    let emulator = Emulator::new();

    for ProseCase {
        case,
        create,
        configuration,
        on_update,
        message,
    } in prose_cases()
    {
        let answer = if on_update {
            let mut request = json!({"displayName": case});
            if !create.is_null() {
                request["apiSelectionConfiguration"] = create;
            }
            let created = emulator.create_product(&request).await;
            assert_eq!(
                created.status, 201,
                "case {case:?}: the fixture create must answer 201, got {} with {:?}",
                created.status, created.body
            );
            let product_id = created.string("productId").to_string();
            let refused = emulator
                .update_product(
                    &product_id,
                    &json!({"apiSelectionConfiguration": configuration}),
                )
                .await;
            // The refusal names no product, so the id it was raised for is not in it.
            assert!(
                !refused.message().contains(&product_id),
                "case {case:?}: the message must not carry the product id, got {:?}",
                refused.message()
            );
            refused
        } else {
            emulator
                .create_product(&json!({
                    "displayName": case,
                    "apiSelectionConfiguration": configuration,
                }))
                .await
        };

        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            BAD_REQUEST,
            "case {case:?}: expected {BAD_REQUEST}, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            message,
            "case {case:?}: expected {message:?}, got {:?}",
            answer.message()
        );
        assert!(
            !answer.message().ends_with('.'),
            "case {case:?}: the sentence carries no closing period, got {:?}",
            answer.message()
        );
    }
}

/// The mode-change refusal is the SAME message whatever mode the product was created
/// with — it states the rule, not the product.
#[tokio::test]
async fn the_mode_change_refusal_does_not_vary_per_product() {
    let emulator = Emulator::new();
    let mut messages: Vec<String> = Vec::new();

    // (the mode the product is created with, the mode the update names)
    let swaps = [
        (API_SELECTION_MODE_CUSTOM, API_SELECTION_MODE_RULE_BASED),
        (API_SELECTION_MODE_RULE_BASED, API_SELECTION_MODE_CUSTOM),
    ];
    for (created_mode, requested_mode) in swaps {
        // Two products per swap, so a message carrying anything of the record would differ.
        for index in 0..2 {
            let mut create = json!({"apiSelectionMode": created_mode});
            if created_mode == API_SELECTION_MODE_RULE_BASED {
                create["ruleFilters"] = host_filters(1);
            }
            let created = emulator
                .create_product(&json!({
                    "displayName": format!("{created_mode} product {index}"),
                    "apiSelectionConfiguration": create,
                }))
                .await;
            assert_eq!(
                created.status, 201,
                "the fixture create must answer 201, got {} with {:?}",
                created.status, created.body
            );
            let product_id = created.string("productId").to_string();

            let mut requested = json!({"apiSelectionMode": requested_mode});
            if requested_mode == API_SELECTION_MODE_RULE_BASED {
                requested["ruleFilters"] = host_filters(1);
            }
            let refused = emulator
                .update_product(
                    &product_id,
                    &json!({"apiSelectionConfiguration": requested}),
                )
                .await;
            assert_eq!(
                refused.status, 400,
                "case {created_mode}->{requested_mode}: expected 400, got {} with {:?}",
                refused.status, refused.body
            );
            assert!(
                !refused.message().contains(created_mode)
                    && !refused.message().contains(requested_mode),
                "case {created_mode}->{requested_mode}: the message names no mode, got {:?}",
                refused.message()
            );
            messages.push(refused.message().to_string());

            // The refusal wrote nothing: the product still reports the mode it was
            // created with.
            let read = emulator.get_product(&product_id).await;
            assert_eq!(
                read.body["apiSelectionConfiguration"]["apiSelectionMode"]
                    .as_str()
                    .unwrap_or_default(),
                created_mode,
                "case {created_mode}->{requested_mode}: the stored mode must stand, got {:?}",
                read.body
            );
        }
    }

    assert!(
        messages
            .iter()
            .all(|message| message == API_SELECTION_MODE_IMMUTABLE_MESSAGE),
        "every mode-change refusal must read {API_SELECTION_MODE_IMMUTABLE_MESSAGE:?}, \
         got {messages:?}"
    );
}
