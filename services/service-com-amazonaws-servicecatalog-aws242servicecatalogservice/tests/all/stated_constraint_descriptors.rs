// SPDX-License-Identifier: CC0-1.0

//! The constraint DESCRIPTOR a clause of this service states, driven as awsJson1_1 requests
//! through the same `MultiServiceRouter` the production emulator mounts.
//!
//! Two rules under test, each about what a `ValidationException` clause PRINTS rather than
//! about which values are refused:
//!
//! * a value outside an enumerated member's set is refused with HTTP 400 whose clause lists
//!   that set in the order this service lists it — the order the layer in front of it walks
//!   its own table of the admissible values — which is neither the model's declaration order
//!   nor a sort of it, and which lists every value the model declares exactly once. The set
//!   belongs to the enumerated TYPE, so every member targeting one enum is listed alike.
//! * a clause names its member at the path this service states it at: the lowerCamel input
//!   member for almost every clause, and the name the service validates the value under for
//!   the one clause whose own request model names it differently.
//!
//! The rows differ along what each rule generalises over: for the value set, WHICH enum (two
//! whose listings differ from each other's and from their declaration order, so no single sort
//! produces both), which operation carries it and how deeply it is nested; for the member path,
//! which CONSTRAINT CLASS the clause is about (a `@length` floor against the same member's
//! ceiling and character grammar), the other member of the same operation, and the same member
//! name on another operation.

use serde_json::{json, Value};

use crate::harness::{call, emulator, error_code, message};

/// The error code every constraint refusal of this service carries.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The whole message a single-violation refusal carries.
fn one_violation(value: &str, member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// The requirement a value outside an enumerated member's set fails, listing the set.
fn enum_value_set(listed: &str) -> String {
    format!("Member must satisfy enum value set: [{listed}]")
}

/// One row of [`a_clause_lists_the_value_set_this_service_lists`].
struct ValueSetRow {
    case: &'static str,
    operation: &'static str,
    request: Value,
    /// The member path the clause is stated at, as a violation spells one.
    member: &'static str,
    /// The value the request submitted outside the set.
    value: &'static str,
    /// The values the clause must list, in the order it must list them.
    listed: &'static str,
}

/// A value outside an enumerated member's set is refused with the clause listing that set in
/// the order this service lists it.
#[tokio::test]
async fn a_clause_lists_the_value_set_this_service_lists() {
    let router = emulator();
    let rows = vec![
        ValueSetRow {
            case: "the access level a scan filters by",
            operation: "ScanProvisionedProducts",
            request: json!({"AccessLevelFilter": {"Key": "Organization", "Value": "self"}}),
            member: "accessLevelFilter.key",
            value: "Organization",
            listed: "User, Account, Role",
        },
        ValueSetRow {
            case: "the same enum on another operation, listed alike",
            operation: "SearchProvisionedProducts",
            request: json!({"AccessLevelFilter": {"Key": "Organization", "Value": "self"}}),
            member: "accessLevelFilter.key",
            value: "Organization",
            listed: "User, Account, Role",
        },
        ValueSetRow {
            case: "the stack-set action an update performs",
            operation: "UpdateProvisionedProduct",
            request: json!({
                "ProvisionedProductId": "pp-descriptors",
                "UpdateToken": "descriptors-update-token",
                "ProvisioningPreferences": {"StackSetOperationType": "MERGE"},
            }),
            member: "provisioningPreferences.stackSetOperationType",
            value: "MERGE",
            listed: "UPDATE, DELETE, CREATE",
        },
    ];

    for row in &rows {
        let (status, refused) = call(&router, row.operation, &row.request).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected the request to be refused, got {status} with {refused}",
            row.case
        );
        assert_eq!(
            error_code(&refused),
            VALIDATION_EXCEPTION,
            "case {:?}: expected {VALIDATION_EXCEPTION}, got {refused}",
            row.case
        );
        let stated = message(&refused);
        let expected = one_violation(row.value, row.member, &enum_value_set(row.listed));
        assert_eq!(
            stated, expected,
            "case {:?}: expected {expected:?}, got {stated:?}",
            row.case
        );
    }
}

/// An enum no recording of this service lists is held to the part of the rule that holds for
/// every set: the clause lists every value the model declares, exactly once.
///
/// `PortfolioShareType` is the one driven here
/// (`smithy_query query="shape" shape="PortfolioShareType"`: `IMPORTED`,
/// `AWS_SERVICECATALOG`, `AWS_ORGANIZATIONS`).
#[tokio::test]
async fn a_value_set_no_recording_lists_still_lists_every_declared_value() {
    let router = emulator();
    let declared = ["AWS_ORGANIZATIONS", "AWS_SERVICECATALOG", "IMPORTED"];
    let (status, refused) = call(
        &router,
        "ListAcceptedPortfolioShares",
        &json!({"PortfolioShareType": "NOT_A_SHARE_TYPE"}),
    )
    .await;
    assert_eq!(
        status, 400,
        "expected the request to be refused, got {status} with {refused}"
    );
    let stated = message(&refused);
    let listed = listed_values(&stated);
    let mut sorted = listed.clone();
    sorted.sort_unstable();
    assert_eq!(
        sorted, declared,
        "expected the clause to list every declared value once, got {listed:?} out of {stated:?}"
    );
}

/// The values a clause's `Member must satisfy enum value set: [ … ]` lists, in the order it
/// lists them.
fn listed_values(message: &str) -> Vec<String> {
    let Some((_, listed)) = message.split_once("enum value set: [") else {
        panic!("expected a clause listing an enum value set, got {message:?}");
    };
    let Some((listed, _)) = listed.split_once(']') else {
        panic!("expected the listed set to close, got {message:?}");
    };
    listed.split(", ").map(str::to_string).collect()
}

/// One row of [`a_clause_names_its_member_at_the_published_path`].
struct MemberPathRow {
    case: &'static str,
    operation: &'static str,
    request: Value,
    /// The value the clause must echo back.
    value: String,
    /// The member path the clause must be stated at.
    member: &'static str,
    /// The requirement the value failed.
    requirement: String,
}

/// The identifier grammar's `@length` bounds (`smithy_query query="shape" shape="Id"`:
/// `@length` 1..100), as the framework words each requirement.
fn at_least_one_character() -> String {
    "Member must have length greater than or equal to 1".to_string()
}

/// The ceiling of that same grammar.
fn at_most_a_hundred_characters() -> String {
    "Member must have length less than or equal to 100".to_string()
}

/// The expression a clause quotes for an id-valued member: the identifier grammar anchored at
/// its start alone.
fn id_pattern() -> String {
    r"Member must satisfy regular expression pattern: ^[a-zA-Z0-9_\-]*".to_string()
}

/// A clause names its member at the path this service states it at.
#[tokio::test]
async fn a_clause_names_its_member_at_the_published_path() {
    let router = emulator();
    // One character past the identifier grammar's 1..100 ceiling, inside its character class so
    // the ceiling is the only constraint the value breaks.
    let over_long_id = "pp-".to_string() + &"z".repeat(98);
    let rows = vec![
        MemberPathRow {
            case: "the floor the entity an execution's parameters are resolved for is held to",
            operation: "DescribeServiceActionExecutionParameters",
            request: json!({"ProvisionedProductId": "", "ServiceActionId": "act-descriptors"}),
            value: String::new(),
            member: "entityId",
            requirement: at_least_one_character(),
        },
        MemberPathRow {
            case: "the same member's own ceiling, a refusal of the request member",
            operation: "DescribeServiceActionExecutionParameters",
            request: json!({
                "ProvisionedProductId": over_long_id.clone(),
                "ServiceActionId": "act-descriptors",
            }),
            value: over_long_id.clone(),
            member: "provisionedProductId",
            requirement: at_most_a_hundred_characters(),
        },
        MemberPathRow {
            case: "the same member's character grammar, a refusal of the request member",
            operation: "DescribeServiceActionExecutionParameters",
            request: json!({
                "ProvisionedProductId": "pp-descriptors.1",
                "ServiceActionId": "act-descriptors",
            }),
            value: "pp-descriptors.1".to_string(),
            member: "provisionedProductId",
            requirement: id_pattern(),
        },
        MemberPathRow {
            case: "the other member of that operation, named as the API spells it",
            operation: "DescribeServiceActionExecutionParameters",
            request: json!({"ProvisionedProductId": "pp-descriptors", "ServiceActionId": ""}),
            value: String::new(),
            member: "serviceActionId",
            requirement: at_least_one_character(),
        },
        MemberPathRow {
            case: "the same member name and class on another operation",
            operation: "TerminateProvisionedProduct",
            request: json!({
                "ProvisionedProductId": "",
                "TerminateToken": "descriptors-terminate-token",
            }),
            value: String::new(),
            member: "provisionedProductId",
            requirement: at_least_one_character(),
        },
    ];

    for row in &rows {
        let (status, refused) = call(&router, row.operation, &row.request).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected the request to be refused, got {status} with {refused}",
            row.case
        );
        assert_eq!(
            error_code(&refused),
            VALIDATION_EXCEPTION,
            "case {:?}: expected {VALIDATION_EXCEPTION}, got {refused}",
            row.case
        );
        let stated = message(&refused);
        let expected = one_violation(&row.value, row.member, &row.requirement);
        assert_eq!(
            stated, expected,
            "case {:?}: expected {expected:?}, got {stated:?}",
            row.case
        );
    }
}

/// Neither rendering changes which values are refused: a request whose enumerated member and
/// whose provisioned-product id are both values the model admits is answered by the handler's
/// own modelled failure, never by a constraint clause.
#[tokio::test]
async fn an_admitted_value_earns_no_constraint_clause() {
    let router = emulator();
    for (case, operation, request) in [
        (
            "an access level the enum admits",
            "ScanProvisionedProducts",
            json!({"AccessLevelFilter": {"Key": "Account", "Value": "self"}}),
        ),
        (
            "a provisioned-product id the grammar admits",
            "DescribeServiceActionExecutionParameters",
            json!({
                "ProvisionedProductId": "pp-descriptors",
                "ServiceActionId": "act-descriptors",
            }),
        ),
    ] {
        let (_, answered) = call(&router, operation, &request).await;
        let stated = answered
            .get("message")
            .or_else(|| answered.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            !stated.contains("failed to satisfy constraint"),
            "case {case:?}: expected no constraint clause for a value the model admits, got \
             {stated:?}"
        );
    }
}
