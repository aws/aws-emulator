// SPDX-License-Identifier: CC0-1.0

//! WHICH members a constraint-refusal clause can quote a value of, and the bound that
//! follows from it.
//!
//! A `ValidationException` clause echoes the bytes the caller submitted, which means a
//! refusal body carries request text — so the crate bounds the echo. The bound is stated
//! over the members a clause can be about, and that set is not every input member of the
//! model:
//!
//! > only a member carrying a CONSTRAINT TRAIT can fail one, so only such a member's value
//! > is ever quoted; every value the model admits on one of them is inside the echo
//! > ceiling and is quoted whole, while a member declaring no constraint fails nothing,
//! > reaches no clause, and is answered by the operation however long its value is.
//!
//! Source for the catalog each table below is written from
//! (`smithy_query(query="shape", shape="ListRecommendationResourcesRequest,\
//! ListOrganizationRecommendationResourcesRequest,ListRecommendationsRequest,\
//! ListOrganizationRecommendationAccountsRequest,GetRecommendationRequest,\
//! GetOrganizationRecommendationRequest",
//! model_path="services/service-com-amazonaws-trustedadvisor-trustedadvisor/smithy-model/com-amazonaws-trustedadvisor-trustedadvisor.json")`):
//! the constrained members declare `@length` maxima of 10000 (`nextToken`, the largest),
//! 2048 (`awsResourceArn`, `checkArn`, an exclusion entry's `arn`), 4096 (`updateReason`,
//! the one `@sensitive` member, never quoted at any size), 200 (both recommendation
//! identifiers), 64 (`checkIdentifier`), 30 (`awsService`) and 12 (`affectedAccountId`),
//! while `regionCode` — which both resource lists filter on — is a plain `String` with no
//! `length` and no `pattern` at all, as are the timestamp and boolean members
//! (`afterLastUpdatedAt`, `beforeLastUpdatedAt`, `isExcluded`).
//!
//! The sizes at and past the echo cap on the ARN-shaped members are pinned by
//! `tests/all/rejected_value_echo.rs`; the rows here are the members that suite does not
//! cite, each at its OWN modelled maximum, plus the unconstrained member at sizes past
//! every maximum the model declares.

use serde_json::Value;
use service_com_amazonaws_trustedadvisor_trustedadvisor::state::SupportPlan;
use smithy_server_runtime::MultiServiceRouter;

use crate::organization_recommendation_lifecycle::organization_recommendation_arn;
use crate::recommendation_loop::{
    call, dispatch, emulator_on_plan, error_code, label, recommendation_arn, PRIORITIZED_CHECK_IDS,
};
use crate::validation_message_rendering::message_of;

/// The largest single value the shared restoring walk puts back into one clause
/// (`service_common::validation::MAX_RESTORED_ECHO`). Every modelled maximum of this
/// service is below it, which is what the echo bound says.
const RESTORED_ECHO_CEILING: usize = 16 * 1024;

/// An emulator whose account's support plan includes this API, so a row is answered for
/// the reason it is about rather than by the support-level gate.
fn emulator() -> MultiServiceRouter {
    emulator_on_plan(SupportPlan::Business).0
}

/// `len` bytes of ASCII no pattern of this service admits, carrying its own position so an
/// echo asserted whole could not be matched by a prefix alone.
fn padded(len: usize) -> String {
    let mut value = String::with_capacity(len);
    while value.len() < len {
        value.push_str(&format!("{:02x}-not-an-arn-", value.len() % 251));
    }
    value.truncate(len);
    value
}

/// The list member each resource read reports its page under, and the path it is read at,
/// for the account-level read and the organization-level one — the two reads whose filters
/// include the unconstrained `regionCode`.
fn resource_reads() -> Vec<(&'static str, String, &'static str)> {
    let check = PRIORITIZED_CHECK_IDS[0];
    let own = engine::EMULATOR_ACCOUNT_ID;
    vec![
        (
            "ListRecommendationResources",
            format!(
                "/v1/recommendations/{}/resources?",
                label(&recommendation_arn(check))
            ),
            "recommendationResourceSummaries",
        ),
        (
            "ListOrganizationRecommendationResources",
            format!(
                "/v1/organization-recommendations/{}/resources?affectedAccountId={own}&",
                label(&organization_recommendation_arn(check))
            ),
            "organizationRecommendationResourceSummaries",
        ),
    ]
}

/// A member the model puts NO constraint trait on fails none, so it reaches no clause and
/// no value of it is ever quoted — whatever its length.
///
/// The rows span both reads that filter on `regionCode` and sizes from one byte up past
/// every `@length` maximum this service's model declares (10000) and past the echo ceiling
/// itself, so a size that would have to be bounded if such a member COULD be quoted is in
/// the table.
#[tokio::test]
async fn a_member_with_no_modelled_constraint_reaches_no_clause() {
    let router = emulator();
    let sizes = [1_usize, 257, 10_001, RESTORED_ECHO_CEILING + 1, 20 * 1024];

    for (read, path, list) in resource_reads() {
        for len in sizes {
            let case = format!("{read} under a {len}-byte regionCode");
            let value = "a".repeat(len);
            let (status, body) =
                call(&router, "GET", &format!("{path}regionCode={value}"), None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the read to be answered with 200, got {status} with a \
                 body of {} bytes",
                body.to_string().len()
            );
            let page = body[list].as_array().map(Vec::len);
            assert_eq!(
                page,
                Some(0),
                "case {case:?}: expected an empty {list} for a Region holding no resource, got \
                 {page:?}"
            );
        }
    }
}

/// One row of the echoing-member table: what it is about, the request, the member path the
/// clause names and the value it must quote whole.
type EchoRow = (String, &'static str, String, &'static str, String);

/// Every member whose value a clause CAN quote is quoted whole at the largest value its own
/// constraint admits — which is what makes the ceiling safe.
///
/// One row per such member this service models that `tests/all/rejected_value_echo.rs` does
/// not already cover, each at its own `@length` maximum (`nextToken` 10000 — the largest of
/// them — both recommendation identifiers 200, `checkIdentifier` 64, `affectedAccountId`
/// 12), in the position the member rides (a path label, a query parameter) and across the
/// requirement classes such a value reaches (a `@pattern`, and this service's own page-token
/// refusal).
#[tokio::test]
async fn every_value_an_echoing_member_admits_is_quoted_whole() {
    let router = emulator();
    let check = PRIORITIZED_CHECK_IDS[0];
    let identifier = padded(200);
    let organization_identifier = padded(200);
    let check_identifier = padded(64);
    let account = padded(12);
    // Inside `@length(4, 10000)`, so the framework's walk passes it and the handler's own
    // page-token refusal is what quotes it.
    let token = padded(10_000);

    let rows: Vec<EchoRow> = vec![
        (
            "a 200-byte recommendationIdentifier, at @length(20, 200)".to_string(),
            "GET",
            format!("/v1/recommendations/{}", label(&identifier)),
            "recommendationIdentifier",
            identifier.clone(),
        ),
        (
            "a 200-byte recommendationIdentifier on the resource list".to_string(),
            "GET",
            format!("/v1/recommendations/{}/resources", label(&identifier)),
            "recommendationIdentifier",
            identifier.clone(),
        ),
        (
            "a 200-byte organizationRecommendationIdentifier, at @length(20, 200)".to_string(),
            "GET",
            format!(
                "/v1/organization-recommendations/{}",
                label(&organization_identifier)
            ),
            "organizationRecommendationIdentifier",
            organization_identifier.clone(),
        ),
        (
            "a 64-byte checkIdentifier, at @length(20, 64)".to_string(),
            "GET",
            format!(
                "/v1/recommendations?checkIdentifier={}",
                label(&check_identifier)
            ),
            "checkIdentifier",
            check_identifier.clone(),
        ),
        (
            "a 12-byte affectedAccountId, at @length(12, 12)".to_string(),
            "GET",
            format!(
                "/v1/organization-recommendations/{}/accounts?affectedAccountId={}",
                label(&organization_recommendation_arn(check)),
                label(&account),
            ),
            "affectedAccountId",
            account.clone(),
        ),
        (
            "a nextToken at @length(4, 10000), the largest maximum the model declares"
                .to_string(),
            "GET",
            format!("/v1/checks?nextToken={}", label(&token)),
            "nextToken",
            token.clone(),
        ),
    ];

    for (case, method, path, member, value) in rows {
        let (status, _errortype, response) = dispatch(&router, method, &path, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {response}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected __type ValidationException, got {response}"
        );
        let message = message_of(&response);
        let quoted = format!("Value '{value}' at '{member}' failed to satisfy constraint: ");
        assert!(
            message.contains(quoted.as_str()),
            "case {case:?}: expected the clause to quote the whole {}-byte value at {member}, \
             got a message of {} bytes starting {:?}",
            value.len(),
            message.len(),
            &message[..message.len().min(120)]
        );
    }
}

/// The bound holds the other way too: a value past the ceiling is still REFUSED, with a
/// message that is not sized by the request.
///
/// The rows are the two shapes of constraint a value past the ceiling can break — a
/// `@length` maximum (which such a value breaks by definition) and an enum value set, whose
/// member the model puts no length on at all — so neither class can draw a message longer
/// than the ceiling out of the service.
#[tokio::test]
async fn a_value_past_the_ceiling_is_refused_without_being_quoted() {
    let router = emulator();
    let value = padded(RESTORED_ECHO_CEILING + 1);
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a nextToken past the ceiling, breaking @length(4, 10000)",
            format!("/v1/checks?nextToken={}", label(&value)),
            "nextToken",
        ),
        (
            "a status past the ceiling, breaking the enum value set",
            format!("/v1/recommendations?status={}", label(&value)),
            "status",
        ),
    ];

    for (case, path, member) in rows {
        let (status, _errortype, response) = dispatch(&router, "GET", &path, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with a body of {} bytes",
            response.to_string().len()
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected __type ValidationException, got {}",
            error_code(&response)
        );
        let message = message_of(&response);
        assert!(
            !message.contains(value.as_str()),
            "case {case:?}: expected the value NOT to be quoted whole, got a message of {} bytes",
            message.len()
        );
        assert!(
            message.len() < value.len(),
            "case {case:?}: expected a message shorter than the {}-byte value, got {} bytes",
            value.len(),
            message.len()
        );
        assert!(
            message.contains(&format!("at '{member}' failed to satisfy constraint: ")),
            "case {case:?}: expected the clause to name {member}, got a message of {} bytes \
             starting {:?}",
            message.len(),
            &message[..message.len().min(120)]
        );
    }
}

/// A read taken under a value of an unconstrained member still pages: the member reaches no
/// clause, so nothing about its size changes the answer a caller gets.
///
/// Read back through the operation itself rather than asserted on the refusal path: the
/// value that reaches no clause is the one the handler filters on.
#[tokio::test]
async fn an_unconstrained_filter_value_is_answered_by_the_operation() {
    let router = emulator();
    let check = PRIORITIZED_CHECK_IDS[0];
    // The Region of a seeded resource of this check (`SEED` in `src/state.rs`), and the
    // same code with an over-ceiling tail, which matches no resource.
    let rows: Vec<(&str, String, usize)> = vec![
        ("the seeded Region code", "us-east-1".to_string(), 1),
        (
            "that code with an over-ceiling tail",
            format!("us-east-1{}", "a".repeat(RESTORED_ECHO_CEILING)),
            0,
        ),
    ];

    for (case, region, expected) in rows {
        let (status, body) = call(
            &router,
            "GET",
            &format!(
                "/v1/recommendations/{}/resources?regionCode={region}",
                label(&recommendation_arn(check))
            ),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} with {body}"
        );
        let reported = reported_regions(&body, "recommendationResourceSummaries");
        assert_eq!(
            reported.len(),
            expected,
            "case {case:?}: expected {expected} resource(s) of that Region, got {reported:?}"
        );
        assert!(
            reported.iter().all(|code| code == &region),
            "case {case:?}: expected every reported resource to sit in {region:?}, got \
             {reported:?}"
        );
    }
}

/// The `regionCode` of every entry of one page.
fn reported_regions(body: &Value, list: &str) -> Vec<String> {
    body[list]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry["regionCode"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}
