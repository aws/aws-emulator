// SPDX-License-Identifier: CC0-1.0

//! The EXPRESSION a constraint clause of this service quotes for a `@pattern`, driven as
//! awsJson1_1 requests through the same `MultiServiceRouter` the production emulator mounts.
//!
//! The rule under test: a value outside its member's `@pattern` is refused with HTTP 400
//! `ValidationException` whose clause quotes the expression this service PUBLISHES for that
//! member's shape — the model's own text for almost every shape of this model, that text less
//! the `$` that closes it for the identifier grammar every id-valued member targets, and that
//! text less BOTH anchors for the idempotency-token grammar every token-valued member targets —
//! so a
//! client that lifts the expression out of the message and re-validates locally gets the one
//! the API publishes. The CHECK is the model's expression as written: this is the rendering
//! alone, and a value the model admits is still admitted.
//!
//! The rows differ along what the rule generalises over: WHICH shape's grammar the member
//! targets (the identifier grammar and the token grammar against the name, tag and ARN grammars
//! published as declared), which OPERATION and which member carries it (an id named `Id`, one
//! named for the
//! resource, one nested in a list element, and one on a read as well as on a write), and the
//! LAYER that words the refusal — the framework's own channel for a request refused by that
//! pattern alone, and this service's collection pass for one refused by it BESIDE a value long
//! enough that the pass restates the clause quoting it.

use serde_json::{json, Value};

use crate::harness::{call, emulator, error_code, message};

/// The error code every constraint refusal of this service carries.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The identifier grammar every id-valued member of this model targets
/// (`smithy_query query="shape" shape="Id"`: `@length` 1..100, `@pattern`
/// `^[a-zA-Z0-9_\-]*$`), and the expression a clause QUOTES for it: the same text anchored at
/// its start alone.
const ID_PATTERN_PUBLISHED: &str = r"^[a-zA-Z0-9_\-]*";

/// `ProvisionedProductName`'s grammar, published as the model declares it
/// (`smithy_query query="shape" shape="ProvisionedProductName"`: `@length` 1..128, `@pattern`
/// `^[a-zA-Z0-9][a-zA-Z0-9._-]*$`).
const PROVISIONED_PRODUCT_NAME_PUBLISHED: &str = r"^[a-zA-Z0-9][a-zA-Z0-9._-]*$";

/// `IdempotencyToken`'s grammar, published with NEITHER of the anchors the model writes around
/// it (`smithy_query query="shape" shape="IdempotencyToken"`: `@length` 1..128, `@pattern`
/// `^[a-zA-Z0-9][a-zA-Z0-9_-]*$`).
const IDEMPOTENCY_TOKEN_PUBLISHED: &str = r"[a-zA-Z0-9][a-zA-Z0-9_-]*";

/// `TagKey`'s and `TagValue`'s grammar, published as the model declares it
/// (`smithy_query query="shape" shape="TagValue"`: `@length` 1..256, `@pattern`
/// `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`).
const TAG_PUBLISHED: &str = r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$";

/// `NotificationArn`'s grammar, published as the model declares it
/// (`smithy_query query="shape" shape="NotificationArn"`: `@length` 1..1224).
const NOTIFICATION_ARN_PUBLISHED: &str = r"^arn:[a-z0-9-\.]{1,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[^/].{0,1023}$";

/// `ParameterValue`'s declared maximum
/// (`smithy_query query="shape" shape="ParameterValue"`: `@length` 0..4096), which the mixed
/// refusal below breaks beside a malformed identifier.
const MAX_PARAMETER_VALUE: usize = 4096;

/// One row: the operation called, the request body, and the clause its refusal must carry.
struct PatternRow {
    case: &'static str,
    operation: &'static str,
    request: Value,
    /// The member path the clause is stated at, as a violation spells one.
    member: &'static str,
    /// The value the clause must echo back.
    value: String,
    /// The expression the clause must quote.
    published: &'static str,
}

/// The whole clause a single-violation refusal carries for `row`.
fn expected_message(row: &PatternRow) -> String {
    format!(
        "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: Member \
         must satisfy regular expression pattern: {}",
        row.value, row.member, row.published
    )
}

/// A value outside its member's `@pattern` is refused with the clause quoting the expression
/// this service publishes for that member's shape.
#[tokio::test]
async fn a_pattern_clause_quotes_the_published_expression() {
    let router = emulator();
    // A character outside the identifier grammar, inside its 1..100 length so the pattern is
    // the only constraint the value breaks.
    let malformed_id = "lp-47727f59.b".to_string();
    let rows = vec![
        PatternRow {
            case: "a launch-path id on a plan create",
            operation: "CreateProvisionedProductPlan",
            request: json!({
                "PlanName": "pattern-plan",
                "PlanType": "CLOUDFORMATION",
                "PathId": malformed_id,
                "ProductId": "prod-pattern",
                "ProvisionedProductName": "pattern-pp",
                "ProvisioningArtifactId": "pa-pattern",
                "IdempotencyToken": "pattern-plan-token",
            }),
            member: "pathId",
            value: malformed_id.clone(),
            published: ID_PATTERN_PUBLISHED,
        },
        PatternRow {
            case: "a portfolio id on a read",
            operation: "DescribePortfolio",
            request: json!({"Id": "port-7f59.b"}),
            member: "id",
            value: "port-7f59.b".to_string(),
            published: ID_PATTERN_PUBLISHED,
        },
        PatternRow {
            case: "a product id on an association",
            operation: "AssociateProductWithPortfolio",
            request: json!({
                "PortfolioId": "port-pattern",
                "ProductId": "prod/7f59",
            }),
            member: "productId",
            value: "prod/7f59".to_string(),
            published: ID_PATTERN_PUBLISHED,
        },
        PatternRow {
            case: "a service-action id nested in a batch list element",
            operation: "BatchAssociateServiceActionWithProvisioningArtifact",
            request: json!({
                "ServiceActionAssociations": [{
                    "ServiceActionId": "act pattern",
                    "ProductId": "prod-pattern",
                    "ProvisioningArtifactId": "pa-pattern",
                }],
            }),
            member: "serviceActionAssociations.1.member.serviceActionId",
            value: "act pattern".to_string(),
            published: ID_PATTERN_PUBLISHED,
        },
        PatternRow {
            case: "a provisioned-product name, a grammar published as declared",
            operation: "ProvisionProduct",
            request: json!({
                "ProductId": "prod-pattern",
                "ProvisioningArtifactId": "pa-pattern",
                "ProvisionedProductName": "-pattern-pp",
                "ProvisionToken": "pattern-provision-token",
            }),
            member: "provisionedProductName",
            value: "-pattern-pp".to_string(),
            published: PROVISIONED_PRODUCT_NAME_PUBLISHED,
        },
        PatternRow {
            case: "an idempotency token, a grammar published with neither anchor",
            operation: "CreatePortfolio",
            request: json!({
                "DisplayName": "pattern-portfolio",
                "ProviderName": "acme",
                "IdempotencyToken": "-pattern-token",
            }),
            member: "idempotencyToken",
            value: "-pattern-token".to_string(),
            published: IDEMPOTENCY_TOKEN_PUBLISHED,
        },
        PatternRow {
            case: "a tag value, a grammar published as declared",
            operation: "CreateTagOption",
            request: json!({"Key": "pattern", "Value": "no*star"}),
            member: "value",
            value: "no*star".to_string(),
            published: TAG_PUBLISHED,
        },
        PatternRow {
            case: "a notification ARN, a grammar published as declared",
            operation: "ProvisionProduct",
            request: json!({
                "ProductId": "prod-pattern",
                "ProvisioningArtifactId": "pa-pattern",
                "ProvisionedProductName": "pattern-pp",
                "ProvisionToken": "pattern-arn-token",
                "NotificationArns": ["not-an-arn"],
            }),
            member: "notificationArns.1.member",
            value: "not-an-arn".to_string(),
            published: NOTIFICATION_ARN_PUBLISHED,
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
        let expected = expected_message(row);
        assert_eq!(
            stated, expected,
            "case {:?}: expected {expected:?}, got {stated:?}",
            row.case
        );
    }
}

/// A value the grammar DOES admit is not refused for its pattern: the rendering above changes
/// what a clause quotes and not which values are refused.
///
/// The rows are the published-at-the-close grammar and one published as declared, each with a
/// value its model expression admits; a request naming resources the store does not hold is
/// answered by the handler's own modelled failure, never by a constraint clause.
#[tokio::test]
async fn a_value_the_grammar_admits_earns_no_pattern_clause() {
    let router = emulator();
    for (case, operation, request) in [
        (
            "an identifier the grammar admits",
            "DescribePortfolio",
            json!({"Id": "port-abc_123-XYZ"}),
        ),
        (
            "a provisioned-product name the grammar admits",
            "ProvisionProduct",
            json!({
                "ProductId": "prod-pattern",
                "ProvisioningArtifactId": "pa-pattern",
                "ProvisionedProductName": "pattern.pp-1_0",
                "ProvisionToken": "pattern-admitted-token",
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
            !stated.contains("regular expression pattern"),
            "case {case:?}: expected no pattern clause for a value the grammar admits, got \
             {stated:?}"
        );
    }
}

/// The two layers that word a refusal of this service quote ONE expression: a request refused
/// for a malformed identifier BESIDE a value long enough that the collection pass restates the
/// clause quoting it carries both clauses, the pattern one quoting the published expression and
/// the length one quoting the whole submitted value.
#[tokio::test]
async fn the_collection_pass_quotes_the_same_expression() {
    let router = emulator();
    let malformed_id = "lp-47727f59.b";
    // One character past `ParameterValue`'s declared maximum: long enough that the framework's
    // own walk elides the echo, which is the clause the pass restates.
    let over_long = "v".repeat(MAX_PARAMETER_VALUE + 1);
    let (status, refused) = call(
        &router,
        "CreateProvisionedProductPlan",
        &json!({
            "PlanName": "pattern-mixed-plan",
            "PlanType": "CLOUDFORMATION",
            "PathId": malformed_id,
            "ProductId": "prod-pattern",
            "ProvisionedProductName": "pattern-mixed-pp",
            "ProvisioningArtifactId": "pa-pattern",
            "IdempotencyToken": "pattern-mixed-token",
            "ProvisioningParameters": [{"Key": "K", "Value": over_long}],
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "expected the request to be refused, got {status}"
    );
    assert_eq!(
        error_code(&refused),
        VALIDATION_EXCEPTION,
        "expected {VALIDATION_EXCEPTION}, got {}",
        error_code(&refused)
    );
    let stated = message(&refused);
    let pattern_clause = format!(
        "Value '{malformed_id}' at 'pathId' failed to satisfy constraint: Member must satisfy \
         regular expression pattern: {ID_PATTERN_PUBLISHED}"
    );
    assert!(
        stated.contains(&pattern_clause),
        "expected the clause {pattern_clause:?}, got {stated:?}"
    );
    let length_clause = format!(
        "Value '{over_long}' at 'provisioningParameters.1.member.value' failed to satisfy \
         constraint: Member must have length less than or equal to {MAX_PARAMETER_VALUE}"
    );
    assert!(
        stated.contains(&length_clause),
        "expected the length clause to quote the whole submitted value, got {stated:?}"
    );
    assert!(
        stated.starts_with("2 validation errors detected: "),
        "expected one clause per violation under the framework's envelope, got {stated:?}"
    );
}
