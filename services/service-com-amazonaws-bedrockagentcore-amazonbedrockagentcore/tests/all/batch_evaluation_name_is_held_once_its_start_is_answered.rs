// SPDX-License-Identifier: CC0-1.0

//! WHEN a `batchEvaluationName` is held against another `StartBatchEvaluation`.
//!
//! The rule under test: **a name is held by a read-then-create registry, so a start is refused
//! `ConflictException` only when a job that ALREADY EXISTS under that name is found — a job
//! exists under its name from the instant the start that created it was answered — and two
//! starts admitted under one name before either of them was answered each mint their own job,
//! with its own `batchEvaluationId` and ARN, both of which read back under the shared name.**
//! `BatchEvaluationName` carries no uniqueness trait of its own (source:
//! `smithy_query(query="operation", operation="StartBatchEvaluation")`, whose `clientToken` is
//! the `@idempotencyToken`), and `ConflictException` is modelled for "trying to create a resource
//! that already exists" (source: `smithy_query(query="shape", shape="ConflictException")`) — a
//! creation still under way is not yet such a resource.
//!
//! Why both halves matter: a client that derives a job name from a workload and fires several
//! starts at once must get a job for each, while a client that starts a job and later starts
//! another under the same established name is told the name is taken. A refusal in the first case
//! silently loses an evaluation nothing will ever run.
//!
//! The rows differ along what the rule generalises over: how many starts are admitted together
//! (two, three), and whether a start follows a name whose job has been answered (refused) or is
//! made beside starts that have not been answered yet (accepted).
//!
//! The concurrency is REAL rather than simulated: the starts are driven as futures of one task,
//! so each of them is admitted before any of them has been answered — the very window a
//! read-then-create registry races in.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::batch_evaluation_score_series_projections::{
    agentcore, build_router, given_source_group, span, text,
};

/// The agent whose sessions every job here evaluates.
const AGENT: &str = "billing-agent";

/// The source group every job here reads, held once per row.
const SOURCE_GROUP: &str = "/acme/billing/traces";

/// The whole `ConflictException` message a start under a held name is refused with: the fixed
/// text with the name the request asked for quoted inside it.
fn name_taken_sentence(name: &str) -> String {
    format!("A batch evaluation with name '{name}' already exists for this account.")
}

/// The wire error code of a refusal (`__type` on `restJson1`).
fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

/// The `StartBatchEvaluation` body every start here sends, which differs only in the name.
fn start_body(name: &str) -> Value {
    json!({
        "batchEvaluationName": name,
        "dataSourceConfig": {"cloudWatchLogs": {
            "serviceNames": [AGENT],
            "logGroupNames": [SOURCE_GROUP],
        }},
        "evaluators": [{"evaluatorId": "Builtin.Helpfulness"}],
    })
}

/// One `StartBatchEvaluation` call, answered with its status and parsed body.
async fn start(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    agentcore(
        router,
        "POST",
        "/evaluations/batch-evaluate",
        Some(&start_body(name)),
    )
    .await
}

/// Hold the source group every row's jobs read, with one session in it.
async fn given_the_source_group(router: &MultiServiceRouter, case: &str) {
    given_source_group(
        router,
        case,
        SOURCE_GROUP,
        &[
            span(AGENT, "sess-billing", "invoke_agent", None),
            span(AGENT, "sess-billing", "execute_tool", Some("issue_invoice")),
        ],
    )
    .await;
}

/// RULE: starts admitted under one name before any of them has been answered each mint their own
/// job, and each job reads back under the shared name.
#[tokio::test]
async fn starts_admitted_together_under_one_name_each_mint_their_own_job() {
    // (case, how many starts are admitted together, the name they share)
    let rows: [(&str, usize, &str); 2] = [
        ("two starts at once", 2, "together_two"),
        ("three starts at once", 3, "together_three"),
    ];

    for (case, at_once, name) in rows {
        let router = build_router();
        given_the_source_group(&router, case).await;

        // Driven as futures of ONE task, so every start is admitted before any of them answers.
        let answers: Vec<(u16, Value)> = if at_once == 2 {
            let (first, second) = tokio::join!(start(&router, name), start(&router, name));
            vec![first, second]
        } else {
            let (first, second, third) = tokio::join!(
                start(&router, name),
                start(&router, name),
                start(&router, name)
            );
            vec![first, second, third]
        };

        let mut minted: Vec<String> = Vec::new();
        for (status, answer) in &answers {
            assert_eq!(
                (*status, text(answer, "batchEvaluationName")),
                (202, name),
                "case {case:?}: expected every start admitted together to be accepted under the \
                 name it asked for, got {status} with {answer}"
            );
            let id = text(answer, "batchEvaluationId").to_string();
            assert!(
                !id.is_empty() && !minted.contains(&id),
                "case {case:?}: expected each accepted start to mint an id of its own, got {id:?} \
                 beside {minted:?}"
            );
            assert!(
                text(answer, "batchEvaluationArn").ends_with(&id),
                "case {case:?}: expected the ARN to address the job the start minted, got {answer}"
            );
            minted.push(id);
        }
        assert_eq!(
            minted.len(),
            at_once,
            "case {case:?}: expected {at_once} jobs, got {minted:?}"
        );

        // Each minted job is a job of its own, and reports the name they share.
        for id in &minted {
            let (status, read) = agentcore(
                &router,
                "GET",
                &format!("/evaluations/batch-evaluate/{id}"),
                None,
            )
            .await;
            assert_eq!(
                (status, text(&read, "batchEvaluationId"), text(&read, "batchEvaluationName")),
                (200, id.as_str(), name),
                "case {case:?}: expected the minted job to read back under the shared name, got \
                 {status} with {read}"
            );
        }
    }
}

/// RULE, the other half: once a start under a name has been ANSWERED, the job it created exists
/// under that name, so a later start under it is refused `ConflictException` with the plane's
/// name-taken sentence and mints nothing.
#[tokio::test]
async fn a_start_under_a_name_an_answered_start_established_is_refused() {
    // (case, the name the established job holds, how many further starts follow it)
    let rows: [(&str, &str, usize); 2] = [
        ("one start after an answered one", "established_once", 1),
        ("two starts after an answered one", "established_twice", 2),
    ];

    for (case, name, following) in rows {
        let router = build_router();
        given_the_source_group(&router, case).await;

        let (status, established) = start(&router, name).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected the first start to be accepted, got {status} with \
             {established}"
        );
        let held_id = text(&established, "batchEvaluationId").to_string();

        for attempt in 1..=following {
            let (status, refused) = start(&router, name).await;
            assert_eq!(
                (status, error_code(&refused)),
                (409, "ConflictException"),
                "case {case:?}: attempt {attempt}: expected a start under the established name to \
                 be refused, got {status} with {refused}"
            );
            assert_eq!(
                text(&refused, "message"),
                name_taken_sentence(name),
                "case {case:?}: attempt {attempt}: expected the plane's name-taken sentence, got \
                 {refused}"
            );
        }

        // Nothing was minted by the refusals: exactly the established job stays listed.
        let (status, listed) = agentcore(
            &router,
            "GET",
            "/evaluations/batch-evaluate?maxResults=100",
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from ListBatchEvaluations, got {status} with {listed}"
        );
        let under_the_name: Vec<&str> = listed["batchEvaluations"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .filter(|summary| text(summary, "batchEvaluationName") == name)
                    .filter_map(|summary| summary["batchEvaluationId"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            under_the_name,
            vec![held_id.as_str()],
            "case {case:?}: expected only the established job to stay listed under the name, got \
             {listed}"
        );
    }
}
