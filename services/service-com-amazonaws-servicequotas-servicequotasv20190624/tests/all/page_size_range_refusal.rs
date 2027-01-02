// SPDX-License-Identifier: CC0-1.0

//! How Service Quotas refuses a `MaxResults` outside the range its model declares.
//!
//! Every call here is a real `POST /` with `X-Amz-Target:
//! ServiceQuotasV20190624.<Op>` dispatched through the same `MultiServiceRouter` the
//! emulator serves with, over ONE shared engine, so what is exercised is the wire
//! behaviour.
//!
//! THE RULE: a page size outside the `@range` its member declares is refused by the
//! request-validation FRONT END — HTTP 400, error code `ValidationException`, and AWS's
//! count envelope around the clause `Value at '<wire member>' failed to satisfy
//! constraint: Member must have value greater than or equal to <min>` (and `... less
//! than or equal to <max>` for the upper bound). The member is named as the WIRE spells
//! it and the bound comes from the MODEL, so the rule holds for every operation that
//! declares the member, at whichever bound that operation's target declares.
//!
//! The rows differ along what the rule generalises over: the operation (every paginated
//! listing plus the report read, whose page-size member targets a DIFFERENT range), the
//! bound that was broken, and how far outside it the value was. Each bound is asserted
//! twice: the published bound itself is accepted, and the first value past it is
//! refused.
//!
//! The ranges are the model's (`smithy_query(query="operation",
//! operation="ListServices,ListAWSDefaultServiceQuotas,ListServiceQuotas,\
//! ListRequestedServiceQuotaChangeHistory,ListRequestedServiceQuotaChangeHistoryByQuota,\
//! ListServiceQuotaIncreaseRequestsInTemplate,GetQuotaUtilizationReport")`): `MaxResults`
//! is `@range 1..100` on every listing, and `MaxResultsUtilization` is `@range 1..1000`
//! on `GetQuotaUtilizationReport`.

use serde_json::{json, Value};

use crate::error_envelope::error_of;
use crate::quota_workflow::{client, emulator, Client};

/// The status this awsJson front end serves every client fault on.
const CLIENT_FAULT: u16 = 400;

/// The error code the request-validation front end answers with. It is NOT one this
/// service's model declares — recorded behaviour, see `src/service.rs`.
const VALIDATION: &str = "ValidationException";

/// The wire spelling of the page-size member: the lowerCamel form of the model's
/// `MaxResults`, which is how the validating walk names a member.
const WIRE_MEMBER: &str = "maxResults";

/// One row: an operation, the rest of a request that is otherwise valid, the bounds that
/// operation's page-size member declares, and what the operation answers a request whose
/// page size is INSIDE them.
struct Row {
    /// The operation to call.
    operation: &'static str,
    /// Everything but `MaxResults` — enough for the request to be valid without it.
    body: Value,
    /// The `@range` minimum of the member this operation declares.
    min: i64,
    /// The `@range` maximum of the member this operation declares.
    max: i64,
    /// The status an in-range request is answered on, and the error code that answer
    /// carries — `None` for the rows this account's state lets through, which are served.
    accepted: (u16, Option<&'static str>),
}

/// Every operation of this service that carries a page-size member, each with the range
/// its own member target declares.
fn rows() -> Vec<Row> {
    vec![
        Row {
            operation: "ListServices",
            body: json!({}),
            min: 1,
            max: 100,
            accepted: (200, None),
        },
        Row {
            operation: "ListAWSDefaultServiceQuotas",
            body: json!({"ServiceCode": "lambda"}),
            min: 1,
            max: 100,
            accepted: (200, None),
        },
        Row {
            operation: "ListServiceQuotas",
            body: json!({"ServiceCode": "lambda"}),
            min: 1,
            max: 100,
            accepted: (200, None),
        },
        Row {
            operation: "ListRequestedServiceQuotaChangeHistory",
            body: json!({}),
            min: 1,
            max: 100,
            accepted: (200, None),
        },
        Row {
            operation: "ListRequestedServiceQuotaChangeHistoryByQuota",
            body: json!({"ServiceCode": "vpc", "QuotaCode": "L-F678F1CE"}),
            min: 1,
            max: 100,
            accepted: (200, None),
        },
        Row {
            // The template plane is served from this service's template home Region
            // only, and this suite's caller is addressed elsewhere: an in-range page size
            // reaches the handler and is answered by ITS gate, not by the page-size
            // validator.
            operation: "ListServiceQuotaIncreaseRequestsInTemplate",
            body: json!({}),
            min: 1,
            max: 100,
            accepted: (400, Some("TemplatesNotAvailableInRegionException")),
        },
        Row {
            // `MaxResultsUtilization`, a RANGE OF ITS OWN: the clause must state this
            // operation's bound rather than the listings' 100. The `ReportId` is within
            // its own constraints and names no report, which the handler answers only if
            // the page size passes the boundary walk.
            operation: "GetQuotaUtilizationReport",
            body: json!({"ReportId": "0a1b2c3d4e5f60718293a4b5c6d7e8f9"}),
            min: 1,
            max: 1000,
            accepted: (400, Some("NoSuchResourceException")),
        },
    ]
}

/// The request `row` describes with `MaxResults` set to `size`.
fn asked(row: &Row, size: i64) -> Value {
    let mut body = row.body.clone();
    body["MaxResults"] = json!(size);
    body
}

/// RULE: a page size below the declared minimum or above the declared maximum is
/// `ValidationException` on HTTP 400, with AWS's count envelope around the clause naming
/// the wire member and the bound from the model.
#[tokio::test]
async fn a_page_size_outside_the_declared_range_is_a_validation_error() {
    let engine = emulator();
    let caller: Client = client(&engine, "us-east-1");

    for row in rows() {
        // Rows per operation: the first value past each published bound, and values far
        // outside it on both sides — the clause states the BOUND, never the value.
        let cases: Vec<(i64, String)> = vec![
            (
                row.min - 1,
                format!("Member must have value greater than or equal to {}", row.min),
            ),
            (
                -7,
                format!("Member must have value greater than or equal to {}", row.min),
            ),
            (
                row.max + 1,
                format!("Member must have value less than or equal to {}", row.max),
            ),
            (
                row.max * 10_000,
                format!("Member must have value less than or equal to {}", row.max),
            ),
        ];

        for (size, requirement) in cases {
            let case = format!("{} MaxResults={size}", row.operation);
            let (status, body) = caller.call(row.operation, &asked(&row, size)).await;
            let (code, message) = error_of(&body);
            assert_eq!(
                (status, code.as_str()),
                (CLIENT_FAULT, VALIDATION),
                "case {case}: expected HTTP {CLIENT_FAULT} {VALIDATION}, got {status} {code} \
                 with {message:?}"
            );
            let expected = format!(
                "1 validation error detected: Value at '{WIRE_MEMBER}' failed to satisfy \
                 constraint: {requirement}"
            );
            assert_eq!(
                message.as_deref(),
                Some(expected.as_str()),
                "case {case}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// RULE, the other half: both PUBLISHED bounds and a size between them are inside the
/// range, so the request reaches the operation — which answers it on its own terms, never
/// with a page-size refusal.
#[tokio::test]
async fn both_published_bounds_are_inside_the_range() {
    let engine = emulator();
    let caller: Client = client(&engine, "us-west-2");

    for row in rows() {
        for size in [row.min, (row.min + row.max) / 2, row.max] {
            let case = format!("{} MaxResults={size}", row.operation);
            let (status, body) = caller.call(row.operation, &asked(&row, size)).await;
            let (code, message) = error_of(&body);
            let observed: (u16, Option<&str>) = if status == 200 {
                (status, None)
            } else {
                (status, Some(code.as_str()))
            };
            assert_eq!(
                observed,
                row.accepted,
                "case {case}: a size inside the declared range must be answered by the \
                 operation, got {status} {code} with {message:?}"
            );
            let complained = message
                .as_deref()
                .is_some_and(|text| text.contains(WIRE_MEMBER));
            assert!(
                !complained,
                "case {case}: a size inside the declared range must not be refused for the \
                 page size, got {code} with {message:?}"
            );
        }
    }
}
