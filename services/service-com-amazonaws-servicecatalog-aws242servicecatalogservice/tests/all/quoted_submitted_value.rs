// SPDX-License-Identifier: CC0-1.0

//! The VALUE half of a constraint clause of this service, driven as awsJson1_1 requests through
//! the same `MultiServiceRouter` the production emulator mounts.
//!
//! The rule under test: a clause quotes the value the request carried, WHOLE, however long the
//! member's declared maximum — the echo is the only place a refusal reports the caller's own
//! input back, and the framework's own walk renders a long value as a byte-bounded prefix plus
//! `... [<n> bytes]`, which is wire text no service emits.
//!
//! The rows differ along what the rule generalises over: the declared maximum of the member
//! that carries the value — this model's largest (the engine workflow token, far above the
//! shared walk's own echo ceiling), a middling one nested in a list element, and a short one —
//! and so the LAYER of bound each value passes.

use serde_json::{json, Value};

use crate::harness::{call, emulator, error_code, message};

/// The error code every constraint refusal of this service carries.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// One row: the operation called, the value the request carries past a bound, and the clause
/// its refusal must carry.
struct QuotedRow {
    case: &'static str,
    operation: &'static str,
    request: Value,
    /// The member path the clause is stated at, as a violation spells one.
    member: &'static str,
    /// The value the clause must echo back, whole.
    value: String,
    /// The maximum the value broke.
    maximum: usize,
}

/// A value past its member's `@length` maximum is refused with the clause quoting the value the
/// request carried, whole.
#[tokio::test]
async fn a_clause_quotes_the_whole_submitted_value() {
    let router = emulator();
    // One character past `EngineWorkflowToken`'s declared maximum
    // (`smithy_query query="shape" shape="EngineWorkflowToken"`: `@length` 1..20000), inside its
    // character class so the maximum is the only constraint the value breaks.
    let over_long_token = "A".repeat(20_001);
    // One character past `ParameterValue`'s declared maximum
    // (`smithy_query query="shape" shape="ParameterValue"`: `@length` 0..4096).
    let over_long_parameter = "v".repeat(4_097);
    // One character past the identifier grammar's ceiling
    // (`smithy_query query="shape" shape="Id"`: `@length` 1..100).
    let over_long_id = "p".repeat(101);
    let rows = vec![
        QuotedRow {
            case: "the engine workflow token, this model's largest declared maximum",
            operation: "NotifyProvisionProductEngineWorkflowResult",
            request: json!({
                "WorkflowToken": over_long_token,
                "RecordId": "rec-quoted",
                "Status": "SUCCEEDED",
                "IdempotencyToken": "quoted-notify-token",
            }),
            member: "workflowToken",
            value: over_long_token.clone(),
            maximum: 20_000,
        },
        QuotedRow {
            case: "a provisioning parameter's value, nested in a list element",
            operation: "CreateProvisionedProductPlan",
            request: json!({
                "PlanName": "quoted-plan",
                "PlanType": "CLOUDFORMATION",
                "ProductId": "prod-quoted",
                "ProvisionedProductName": "quoted-pp",
                "ProvisioningArtifactId": "pa-quoted",
                "IdempotencyToken": "quoted-plan-token",
                "ProvisioningParameters": [{"Key": "K", "Value": over_long_parameter}],
            }),
            member: "provisioningParameters.1.member.value",
            value: over_long_parameter.clone(),
            maximum: 4_096,
        },
        QuotedRow {
            case: "a portfolio id, a value the framework renders unelided anyway",
            operation: "DescribePortfolio",
            request: json!({"Id": over_long_id}),
            member: "id",
            value: over_long_id.clone(),
            maximum: 100,
        },
    ];

    for row in &rows {
        let (status, refused) = call(&router, row.operation, &row.request).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected the request to be refused, got {status}",
            row.case
        );
        assert_eq!(
            error_code(&refused),
            VALIDATION_EXCEPTION,
            "case {:?}: expected {VALIDATION_EXCEPTION}, got {}",
            row.case,
            error_code(&refused)
        );
        let stated = message(&refused);
        let expected = format!(
            "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: \
             Member must have length less than or equal to {}",
            row.value, row.member, row.maximum
        );
        assert_eq!(
            stated.len(),
            expected.len(),
            "case {:?}: expected a clause of {} characters quoting the whole value, got {} \
             characters ending {:?}",
            row.case,
            expected.len(),
            stated.len(),
            &stated[stated.len().saturating_sub(80)..]
        );
        assert_eq!(
            stated, expected,
            "case {:?}: the clause does not quote the submitted value",
            row.case
        );
    }
}
