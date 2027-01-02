// SPDX-License-Identifier: CC0-1.0

//! The value set Service Quotas states when a quota LEVEL outside `AppliedLevelEnum` is
//! refused.
//!
//! Every call here is a real `POST /` with `X-Amz-Target:
//! ServiceQuotasV20190624.<Op>` dispatched through the same `MultiServiceRouter` the
//! emulator serves with, over ONE shared engine, so what is exercised is the wire
//! behaviour.
//!
//! THE RULE: a value outside an enumerated type's value set is refused with HTTP 400
//! `ValidationException` and AWS's count envelope around `Value at '<wire member>' failed
//! to satisfy constraint: Member must satisfy enum value set: [<values>]`, where the
//! bracketed set is fixed text of the sentence — the values that type admits, in the
//! order THIS SERVICE lists them (`src/service/enum_value_sets.rs`), which for the
//! applied-level type is not the order the model declares them in. A type this service
//! states no order for keeps the model's declaration order.
//!
//! The rows differ along what the rule generalises over: the member carrying the value
//! (every member of this service that targets the applied-level type, in three different
//! operations), the value that was outside the set, and the enumerated TYPE itself — the
//! rule follows the type rather than any one member or operation.
//!
//! The members and their targets are the model's (`smithy_query(query="operation",
//! operation="ListServiceQuotas,ListRequestedServiceQuotaChangeHistory,\
//! ListRequestedServiceQuotaChangeHistoryByQuota")`).

use serde_json::{json, Value};

use crate::error_envelope::error_of;
use crate::quota_workflow::{client, emulator, Client};

/// The status this awsJson front end serves every client fault on.
const CLIENT_FAULT: u16 = 400;

/// The error code the request-validation front end answers a malformed value with.
const VALIDATION: &str = "ValidationException";

/// The applied-level value set as this service STATES it, which is what the clause must
/// list; the model declares the same three values in another order
/// (`smithy_query(query="shape", shape="AppliedLevelEnum")` reports
/// `[ACCOUNT, RESOURCE, ALL]`).
const APPLIED_LEVEL_STATED: &str = "[ALL, ACCOUNT, RESOURCE]";

/// `RequestStatus`' members in the order the MODEL declares them
/// (`smithy_query(query="shape", shape="RequestStatus")`) — a value set this service
/// states no order of its own for.
const REQUEST_STATUS_DECLARED: &str =
    "[PENDING, CASE_OPENED, APPROVED, DENIED, CASE_CLOSED, NOT_APPROVED, INVALID_REQUEST]";

/// Every member of this service that targets the applied-level type: the operation, the
/// member as the MODEL spells it, the member as the WIRE spells it, and the rest of an
/// otherwise valid request.
fn applied_level_members() -> Vec<(&'static str, &'static str, &'static str, Value)> {
    vec![
        (
            "ListServiceQuotas",
            "QuotaAppliedAtLevel",
            "quotaAppliedAtLevel",
            json!({"ServiceCode": "lambda"}),
        ),
        (
            "ListRequestedServiceQuotaChangeHistory",
            "QuotaRequestedAtLevel",
            "quotaRequestedAtLevel",
            json!({"ServiceCode": "vpc"}),
        ),
        (
            "ListRequestedServiceQuotaChangeHistoryByQuota",
            "QuotaRequestedAtLevel",
            "quotaRequestedAtLevel",
            json!({"ServiceCode": "vpc", "QuotaCode": "L-F678F1CE"}),
        ),
    ]
}

/// RULE: a level outside the set is refused with the whole sentence, the value set listed
/// in this service's order.
#[tokio::test]
async fn an_unknown_level_is_refused_with_the_stated_value_set() {
    let engine = emulator();
    let caller: Client = client(&engine, "us-east-1");

    // Values outside the set: one that reads like a level AWS publishes elsewhere, one
    // that differs from an admitted value only in case, one that is a prefix of an
    // admitted value, and one that is empty.
    let outside = ["PER_RESOURCE", "account", "RESOURC", ""];

    for (operation, member, wire_member, base) in applied_level_members() {
        for value in outside {
            let case = format!("{operation} {member}={value:?}");
            let mut body = base.clone();
            body[member] = json!(value);
            let (status, answered) = caller.call(operation, &body).await;
            let (code, message) = error_of(&answered);
            assert_eq!(
                (status, code.as_str()),
                (CLIENT_FAULT, VALIDATION),
                "case {case}: expected HTTP {CLIENT_FAULT} {VALIDATION}, got {status} {code} \
                 with {message:?}"
            );
            let expected = format!(
                "1 validation error detected: Value at '{wire_member}' failed to satisfy \
                 constraint: Member must satisfy enum value set: {APPLIED_LEVEL_STATED}"
            );
            assert_eq!(
                message.as_deref(),
                Some(expected.as_str()),
                "case {case}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// RULE, the other half: every value the type DOES admit is accepted on every member
/// that targets it — restating the set changes which order it is listed in, nothing else.
#[tokio::test]
async fn every_admitted_level_is_still_accepted() {
    let engine = emulator();
    let caller: Client = client(&engine, "us-west-2");

    for (operation, member, _, base) in applied_level_members() {
        for value in ["ACCOUNT", "RESOURCE", "ALL"] {
            let case = format!("{operation} {member}={value}");
            let mut body = base.clone();
            body[member] = json!(value);
            let (status, answered) = caller.call(operation, &body).await;
            assert_eq!(
                status, 200,
                "case {case}: an admitted level must be served, got {status} with {answered}"
            );
        }
    }
}

/// RULE: only the types this service states an order for are restated — another
/// enumerated type's set keeps the order the model declares it in.
#[tokio::test]
async fn an_unstated_value_set_keeps_the_models_order() {
    let engine = emulator();
    let caller: Client = client(&engine, "eu-west-1");

    let (status, answered) = caller
        .call(
            "ListRequestedServiceQuotaChangeHistory",
            &json!({"ServiceCode": "vpc", "Status": "NOT_A_STATUS"}),
        )
        .await;
    let (code, message) = error_of(&answered);
    let case = "ListRequestedServiceQuotaChangeHistory Status=\"NOT_A_STATUS\"";
    assert_eq!(
        (status, code.as_str()),
        (CLIENT_FAULT, VALIDATION),
        "case {case}: expected HTTP {CLIENT_FAULT} {VALIDATION}, got {status} {code} with \
         {message:?}"
    );
    let expected = format!(
        "1 validation error detected: Value at 'status' failed to satisfy constraint: Member \
         must satisfy enum value set: {REQUEST_STATUS_DECLARED}"
    );
    assert_eq!(
        message.as_deref(),
        Some(expected.as_str()),
        "case {case}: expected {expected:?}, got {message:?}"
    );
}
