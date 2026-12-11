// SPDX-License-Identifier: CC0-1.0

//! What the CHILD executions of a rate-controlled automation run with.
//!
//! RULE under test: **a start that names a `TargetParameterName` and `Targets` runs the
//! runbook once per resolved target value, and each child execution runs with that parameter
//! bound to ITS value — so the key-value map of execution parameters the child reports
//! (`AutomationExecution$Parameters`, "the key-value map of execution parameters, which were
//! supplied when calling StartAutomationExecution") carries the target parameter at that
//! child's own value beside every parameter the start supplied, while the PARENT, which
//! supplied no such parameter, reports only what the start did.**
//!
//! Why it matters beyond the member: the children of one rate-controlled start are told apart
//! by WHICH target each ran for ("The name of the parameter used as the target resource for
//! the rate-controlled execution", `StartAutomationExecutionRequest$TargetParameterName`), and
//! a client reading them back — to pair a per-target outcome with the value that produced it —
//! has only the child's own parameters and `Target` to read it from. Children that all report
//! the parent's parameters are indistinguishable, so no per-target outcome can be attributed.
//!
//! The rows differ along what the rule generalises over: how many values the targets resolve
//! to, what the target parameter is called, and whether the start supplies parameters of its
//! own beside it.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>` and
//! an `awsJson1_1` body through the multi-service router — and the children are found the way
//! a client finds them, through `DescribeAutomationExecutions` filtered by
//! `ParentExecutionId`, then read back one by one through `GetAutomationExecution`.
//!
//! The service owes a started automation one transition a span after the start
//! (`automation::PICKUP_DELAY`); the case that reads the children AFTER they have run moves
//! the clock to it through the service's own state ([`pick_up`]) rather than waiting for a
//! span to pass, and then reads until the parent has settled.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::ComAmazonawsSsmAmazonssmState;
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, router_with_engine, REGION};

/// How many reads a case makes before giving up on the parent settling: each read
/// materialises what the clock owes at that instant, so a case reads until the parent is
/// terminal rather than waiting for a span.
const READS_UNTIL_SETTLED: usize = 20;

/// A string member of a response body.
fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or("<unset>").to_string()
}

/// A `Parameters` map as `name -> values`.
fn parameters(map: &Value) -> BTreeMap<String, Vec<String>> {
    map.as_object()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|(name, values)| {
            (
                name,
                values
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|value| value.as_str().unwrap_or("<unset>").to_string())
                    .collect(),
            )
        })
        .collect()
}

/// Create an Automation runbook of `name` declaring `declared` as its parameters.
async fn runbook(router: &MultiServiceRouter, name: &str, declared: &Value) {
    let content = json!({
        "schemaVersion": "0.3",
        "description": "one step, walked once per target",
        "parameters": declared,
        "mainSteps": [
            {"name": "hold", "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
        ],
    });
    let (status, created) = call(
        router,
        "CreateDocument",
        &json!({
            "Name": name,
            "DocumentType": "Automation",
            "Content": content.to_string(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the runbook {name} must be created first, got {status} with {created}"
    );
}

/// Start an automation, asserting it succeeded, and answering the id it minted.
async fn started(router: &MultiServiceRouter, case: &str, body: &Value) -> String {
    let (status, response) = call(router, "StartAutomationExecution", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {response}"
    );
    text(&response, "AutomationExecutionId")
}

/// Read one execution back through `GetAutomationExecution`.
async fn read(router: &MultiServiceRouter, case: &str, execution_id: &str) -> Value {
    let (status, response) = call(
        router,
        "GetAutomationExecution",
        &json!({"AutomationExecutionId": execution_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetAutomationExecution, got {status} with \
         {response}"
    );
    response["AutomationExecution"].clone()
}

/// The ids of the children `parent_id` started, as a client finds them: the executions the
/// report lists under that parent.
async fn children_of(router: &MultiServiceRouter, case: &str, parent_id: &str) -> Vec<String> {
    let (status, response) = call(
        router,
        "DescribeAutomationExecutions",
        &json!({
            "Filters": [{"Key": "ParentExecutionId", "Values": [parent_id]}],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeAutomationExecutions, got {status} with \
         {response}"
    );
    response["AutomationExecutionMetadataList"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|row| text(row, "AutomationExecutionId"))
        .collect()
}

/// Let the clock reach the pickup every execution of the Region is waiting for.
///
/// The pickup is an instant this service holds on the execution
/// (`automation::AutomationExecutionRecord::runnable_at`), so a case that reads what the
/// children came to moves the clock to it through the store rather than sleeping for the span.
fn pick_up(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsSsmAmazonssmState>();
    let mut store = state.lock();
    for ((held, _), execution) in store.automation_executions.iter_mut() {
        if held == REGION && execution.runnable_at.is_some() {
            execution.runnable_at = Some(SystemTime::UNIX_EPOCH);
        }
    }
}

/// One row of the table: a rate-controlled start over `values`, with `supplied` of its own.
struct Row {
    case: &'static str,
    /// The runbook the start names.
    document: &'static str,
    /// The parameters that runbook declares.
    declared: Value,
    /// The name of the parameter the targets are bound to.
    parameter: &'static str,
    /// The values the targets resolve to.
    values: Vec<&'static str>,
    /// What the start supplies besides the targets.
    supplied: Value,
}

/// RULE: each child of a rate-controlled start reports the target parameter at its OWN value,
/// beside the parameters the start supplied, while the parent reports only the start's.
#[tokio::test]
async fn each_child_reports_the_target_parameter_at_its_own_value() {
    let (router, engine) = router_with_engine();

    let rows = vec![
        Row {
            case: "two target values",
            document: "ChildParams-Pause",
            declared: json!({"Pause": {"type": "String"}}),
            parameter: "Pause",
            values: vec!["PT1S", "PT60S"],
            supplied: json!({}),
        },
        Row {
            case: "three target values beside a parameter the start supplied",
            document: "ChildParams-PauseAndNote",
            declared: json!({
                "Pause": {"type": "String"},
                "Note": {"type": "String"},
            }),
            parameter: "Pause",
            values: vec!["PT0S", "PT2S", "PT3S"],
            supplied: json!({"Note": ["kept"]}),
        },
        Row {
            case: "a single target value bound to a parameter of another name",
            document: "ChildParams-Which",
            declared: json!({"Which": {"type": "String"}}),
            parameter: "Which",
            values: vec!["only"],
            supplied: json!({}),
        },
    ];

    for row in rows {
        let Row {
            case,
            document,
            declared,
            parameter,
            values,
            supplied,
        } = row;
        runbook(&router, document, &declared).await;
        let mut start = json!({
            "DocumentName": document,
            "TargetParameterName": parameter,
            "MaxConcurrency": values.len().to_string(),
            "Targets": [{"Key": "ParameterValues", "Values": values}],
        });
        let supplied_map: BTreeMap<String, Vec<String>> = parameters(&supplied);
        if !supplied_map.is_empty() {
            start["Parameters"] = supplied.clone();
        }
        let parent_id = started(&router, case, &start).await;

        // The parent supplied no target parameter: "which were supplied when calling
        // StartAutomationExecution" is what it reports, and nothing more.
        let parent = read(&router, case, &parent_id).await;
        assert_eq!(
            parameters(&parent["Parameters"]),
            supplied_map,
            "case {case:?}: expected the parent to report only the parameters the start \
             supplied, got {parent}"
        );

        // One child per resolved target value, each carrying the target parameter at its own
        // value — before it has run, and again after it has.
        let children = children_of(&router, case, &parent_id).await;
        assert_eq!(
            children.len(),
            values.len(),
            "case {case:?}: expected one child per resolved target value, got {children:?}"
        );
        let mut seen: Vec<String> = Vec::new();
        for child_id in &children {
            let child = read(&router, case, child_id).await;
            let reported = parameters(&child["Parameters"]);
            let target = text(&child, "Target");
            let mut expected = supplied_map.clone();
            expected.insert(parameter.to_string(), vec![target.clone()]);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the child that ran for {target:?} to report \
                 {expected:?}, got {reported:?} in {child}"
            );
            assert_eq!(
                text(&child, "ParentAutomationExecutionId"),
                parent_id,
                "case {case:?}: expected the child to name its parent, got {child}"
            );
            seen.push(target);
        }
        seen.sort();
        let mut wanted: Vec<String> = values.iter().map(|value| (*value).to_string()).collect();
        wanted.sort();
        assert_eq!(
            seen, wanted,
            "case {case:?}: expected one child per value, got {seen:?}"
        );

        // The binding is what the child RAN with, so it still reports it once the run is
        // over: the clock is moved to every pickup and the parent read until it has settled.
        pick_up(&engine);
        let mut parent = read(&router, case, &parent_id).await;
        for _ in 0..READS_UNTIL_SETTLED {
            if text(&parent, "AutomationExecutionStatus") == "Success" {
                break;
            }
            pick_up(&engine);
            parent = read(&router, case, &parent_id).await;
        }
        assert_eq!(
            text(&parent, "AutomationExecutionStatus"),
            "Success",
            "case {case:?}: expected every child of this start to succeed, got {parent}"
        );
        for child_id in &children {
            let child = read(&router, case, child_id).await;
            let target = text(&child, "Target");
            let mut expected = supplied_map.clone();
            expected.insert(parameter.to_string(), vec![target.clone()]);
            assert_eq!(
                parameters(&child["Parameters"]),
                expected,
                "case {case:?}: expected the child that ran for {target:?} to keep reporting \
                 {expected:?} after it ended, got {child}"
            );
            assert_eq!(
                text(&child, "AutomationExecutionStatus"),
                "Success",
                "case {case:?}: expected the child that ran for {target:?} to have succeeded, \
                 got {child}"
            );
        }
    }
}
