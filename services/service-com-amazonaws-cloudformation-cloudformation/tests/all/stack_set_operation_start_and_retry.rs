// SPDX-License-Identifier: CC0-1.0

//! STARTING a StackSet operation, and RETRYING the call that started it, end to end over the
//! awsQuery wire.
//!
//! Two rules, each asserted over a table of inputs rather than over one reported request:
//!
//! 1. **An `UpdateStackSet` carrying the `OperationId` of an operation the StackSet still has
//!    IN FLIGHT is that operation being retried**: "the operation ID also functions as an
//!    idempotency token, to ensure that CloudFormation performs the StackSet operation only
//!    once, even if you retry the request multiple times" — so the retry is answered with
//!    that operation's own id, the StackSet still holds exactly ONE operation under it, and
//!    nothing is performed a second time. Once that operation has ENDED the token is spent:
//!    the same request is then refused `409 OperationIdAlreadyExistsException`. The rows span
//!    the token forms `ClientRequestToken` admits and both an identical retry and one whose
//!    other members differ.
//! 2. **`DetectStackSetDrift` STARTS a detection whatever it has to cover**: the call is
//!    answered with the `OperationId` of a `DETECT_DRIFT` operation — which
//!    `DescribeStackSetOperation` then monitors — for a StackSet with no stack instance at
//!    all as much as for one with several, and the detection's own details count exactly the
//!    instances it covered. The rows span the instance counts a StackSet can have.
//!
//! Every call goes through the real request path (form-encoded body in, XML envelope out), so
//! what is asserted is what a client sees. The one thing a row reaches into the store for is
//! the instant an operation's conclusion is due: this store concludes one half a second after
//! the call that started it, which is shorter than a row's own wire work, so holding that
//! conclusion open is what makes the in-flight rows deterministic
//! (`stop_stack_set_operation::hold_the_operation_open`).

use service_com_amazonaws_cloudformation_cloudformation::state::stack_sets::{
    operation_action, operation_status,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, member, router_with_engine, xml_blocks, xml_text, REGION, SETTLE_DEADLINE,
    SETTLE_POLL_INTERVAL,
};
use crate::stack_lifecycle::{list_members, ACCOUNT_ID};
use crate::stack_set_operation_tokens_and_outcomes::let_the_operation_conclude;
use crate::stop_stack_set_operation::hold_the_operation_open;

/// The template every StackSet here is created from: one topic, really created in Amazon SNS
/// by each instance's stack.
const TEMPLATE: &str = r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic",
     "Properties":{"DisplayName":"operation-start"}}}}"#;

/// A target Region beside [`REGION`].
const WEST: &str = "us-west-2";

/// The `OperationIdAlreadyExistsException` message, spelled out here rather than read from
/// the crate: the sentence is the requirement, and the id is its only variable part.
fn operation_id_already_exists(operation_id: &str) -> String {
    format!("Operation with Id {operation_id} already exists")
}

/// `CreateStackSet` from [`TEMPLATE`].
async fn create_stack_set(router: &MultiServiceRouter, stack_set_name: &str) {
    let (status, body) = call(
        router,
        "CreateStackSet",
        &[
            member("StackSetName", stack_set_name),
            member("TemplateBody", TEMPLATE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected CreateStackSet {stack_set_name} to succeed, got {status} {body}"
    );
}

/// `CreateStackInstances` into each of `regions`, waited out so the StackSet is free for the
/// next operation.
async fn deploy_into(router: &MultiServiceRouter, case: &str, stack_set_name: &str, regions: &[&str]) {
    if regions.is_empty() {
        return;
    }
    let mut members = vec![
        member("StackSetName", stack_set_name),
        member("Accounts.member.1", ACCOUNT_ID),
    ];
    for (index, region) in regions.iter().enumerate() {
        members.push(member(&format!("Regions.member.{}", index + 1), region));
    }
    let (status, body) = call(router, "CreateStackInstances", &members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the deployment to be accepted, got {status} {body}"
    );
    let operation_id = xml_text(&body, "OperationId")
        .unwrap_or_else(|| panic!("case {case:?}: no OperationId in {body}"));
    settled_operation(router, case, stack_set_name, &operation_id).await;
}

/// `DescribeStackSetOperation` for one operation, once it has reached a terminal status.
///
/// An operation's conclusion is due at an instant this service records, so what this waits
/// for is that conclusion appearing — never a span of time
/// ([`crate::harness::SETTLE_DEADLINE`] is the generous ceiling that calls it stuck).
async fn settled_operation(
    router: &MultiServiceRouter,
    case: &str,
    stack_set_name: &str,
    operation_id: &str,
) -> String {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = call(
            router,
            "DescribeStackSetOperation",
            &[
                member("StackSetName", stack_set_name),
                member("OperationId", operation_id),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the operation to be described, got {status} {body}"
        );
        let reported = xml_text(&body, "Status").unwrap_or_default();
        if !operation_status::is_in_flight(&reported) {
            return body;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected operation {operation_id} to conclude, it reports \
             {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// The ids of the operations a StackSet holds.
async fn held_operations(router: &MultiServiceRouter, case: &str, stack_set_name: &str) -> Vec<String> {
    let (status, body) = call(
        router,
        "ListStackSetOperations",
        &[member("StackSetName", stack_set_name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the operations to be listed, got {status} {body}"
    );
    list_members(&body, "Summaries")
        .iter()
        .filter_map(|summary| xml_text(summary, "OperationId"))
        .collect()
}

/// One row of the retry table: the token the update runs under, and whether the retry is the
/// SAME request or one that states something else.
struct RetryRow {
    case: &'static str,
    stack_set: &'static str,
    /// `OperationId` is a `ClientRequestToken`: `@length(1..128)`, `@pattern
    /// ^[a-zA-Z0-9][-a-zA-Z0-9]*$`.
    token: String,
    /// The `Description` the first call states, and the one the retry states — equal for an
    /// identical retry.
    first_description: &'static str,
    retried_description: &'static str,
}

fn retry_rows() -> Vec<RetryRow> {
    vec![
        RetryRow {
            case: "an identical retry under a uuid-shaped token a client generated",
            stack_set: "retry-identical",
            token: "7d1f0a2b-4c5d-4e6f-8a90-b1c2d3e4f506".to_string(),
            first_description: "the fleet baseline",
            retried_description: "the fleet baseline",
        },
        RetryRow {
            case: "a retry under the shortest token the member admits",
            stack_set: "retry-shortest-token",
            token: "x".to_string(),
            first_description: "the fleet baseline",
            retried_description: "the fleet baseline",
        },
        RetryRow {
            case: "a retry under a token at the longest the member admits, stating something else",
            stack_set: "retry-longest-token",
            token: format!("o{}", "p".repeat(127)),
            first_description: "the fleet baseline",
            retried_description: "a description of its own",
        },
    ]
}

#[tokio::test]
async fn a_retry_under_an_in_flight_operation_id_is_that_operation() {
    for row in retry_rows() {
        let case = row.case;
        let (router, engine) = router_with_engine();
        create_stack_set(&router, row.stack_set).await;

        let update = |description: &'static str| {
            vec![
                member("StackSetName", row.stack_set),
                member("UsePreviousTemplate", "true"),
                member("Description", description),
                member("OperationId", &row.token),
            ]
        };
        let (status, body) = call(&router, "UpdateStackSet", &update(row.first_description)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the update to be accepted, got {status} {body}"
        );
        assert_eq!(
            xml_text(&body, "OperationId").as_deref(),
            Some(row.token.as_str()),
            "case {case:?}: expected the operation to run as the token named, got {body}"
        );
        // Held open so the retry below lands on an operation that really has not concluded.
        hold_the_operation_open(&engine, row.stack_set, &row.token);

        // RULE 1: the retry is that operation, answered with its own id.
        let (status, body) = call(&router, "UpdateStackSet", &update(row.retried_description)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the retry to be answered, got {status} {body}"
        );
        assert_eq!(
            xml_text(&body, "OperationId").as_deref(),
            Some(row.token.as_str()),
            "case {case:?}: expected the retry to answer the operation it names, got {body}"
        );
        // ...and nothing was performed a second time: the StackSet holds that one operation,
        // and the configuration it carries is the one the FIRST call put in force.
        assert_eq!(
            held_operations(&router, case, row.stack_set).await,
            vec![row.token.clone()],
            "case {case:?}: expected the StackSet to hold exactly one operation"
        );
        let (status, described) = call(
            &router,
            "DescribeStackSet",
            &[member("StackSetName", row.stack_set)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the StackSet to be described, got {status} {described}"
        );
        assert_eq!(
            xml_text(&described, "Description").as_deref(),
            Some(row.first_description),
            "case {case:?}: expected the retry to change nothing, got {described}"
        );

        // A DIFFERENT token while that operation is in flight is the single-flight refusal,
        // which prescribes the opposite client action.
        let mut other = update(row.retried_description);
        other.pop();
        other.push(member("OperationId", "anotherToken-2"));
        let (status, body) = call(&router, "UpdateStackSet", &other).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected a second operation to be refused, got {status} {body}"
        );
        assert_eq!(
            xml_text(&body, "Code").as_deref(),
            Some("OperationInProgressException"),
            "case {case:?}: expected the single-flight refusal, got {body}"
        );

        // Once the operation has ENDED the token is spent: the same request is refused.
        let_the_operation_conclude(&engine, row.stack_set, &row.token);
        settled_operation(&router, case, row.stack_set, &row.token).await;
        let (status, body) = call(&router, "UpdateStackSet", &update(row.first_description)).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected the spent token to be refused, got {status} {body}"
        );
        assert_eq!(
            xml_text(&body, "Code").as_deref(),
            Some("OperationIdAlreadyExistsException"),
            "case {case:?}: expected the idempotency refusal, got {body}"
        );
        let expected = operation_id_already_exists(&row.token);
        assert_eq!(
            xml_text(&body, "Message").as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {body}"
        );
    }
}

#[tokio::test]
async fn a_drift_detection_starts_whatever_it_has_to_cover() {
    // The instance counts a StackSet can have: none at all, one, and one per Region of a
    // two-Region deployment.
    let rows: [(&str, &str, &[&str]); 3] = [
        ("a StackSet with no stack instance", "detect-none", &[]),
        ("a StackSet with one stack instance", "detect-one", &[REGION]),
        (
            "a StackSet deployed in two Regions",
            "detect-two",
            &[REGION, WEST],
        ),
    ];

    for (case, stack_set, regions) in rows {
        let (router, _engine) = router_with_engine();
        create_stack_set(&router, stack_set).await;
        deploy_into(&router, case, stack_set, regions).await;

        let (status, body) = call(
            &router,
            "DetectStackSetDrift",
            &[member("StackSetName", stack_set)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the detection to be started, got {status} {body}"
        );
        let operation_id = xml_text(&body, "OperationId").unwrap_or_else(|| {
            panic!("case {case:?}: expected the detection's OperationId, got {body}")
        });

        // RULE 2: the id addresses a DETECT_DRIFT operation of that StackSet, which is what
        // "use this operation id with DescribeStackSetOperation to monitor the progress of
        // the drift detection operation" means.
        let operation = settled_operation(&router, case, stack_set, &operation_id).await;
        assert_eq!(
            xml_text(&operation, "Action").as_deref(),
            Some(operation_action::DETECT_DRIFT),
            "case {case:?}: expected a DETECT_DRIFT operation, got {operation}"
        );
        let details = xml_blocks(&operation, "StackSetDriftDetectionDetails")
            .into_iter()
            .next()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the detection's own details, got {operation}")
            });
        assert_eq!(
            xml_text(&details, "TotalStackInstancesCount").as_deref(),
            Some(regions.len().to_string().as_str()),
            "case {case:?}: expected the detection to cover {} instance(s), got {operation}",
            regions.len()
        );
        assert_eq!(
            held_operations(&router, case, stack_set)
                .await
                .iter()
                .filter(|held| *held == &operation_id)
                .count(),
            1,
            "case {case:?}: expected the detection to be one operation of the StackSet"
        );
    }
}
