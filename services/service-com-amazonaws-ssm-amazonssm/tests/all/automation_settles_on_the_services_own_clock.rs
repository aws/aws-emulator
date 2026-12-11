// SPDX-License-Identifier: CC0-1.0

//! Whether a started automation gets on with the runbook on the SERVICE's own clock, with
//! nothing reaching into this service's state to move it along.
//!
//! RULE under test: **`Pending` is the brief admission state only — the service picks an
//! admitted execution up a span after the start and then walks the runbook's `mainSteps`, so
//! an execution reaches a TERMINAL `AutomationExecutionStatus` without anything but the clock
//! and the calls a client makes: a step that finishes inside the window its own
//! `timeoutSeconds` gave it ends `Success` and the execution with it, a step still running
//! when that window closes ends `TimedOut` and ends the execution `TimedOut` under the
//! default `onTimeout` of `Abort`, and a rate-controlled start ends `Failed` once a child of
//! it has not succeeded.**
//!
//! Why it matters beyond the statuses: every caller that starts a runbook and waits for a
//! terminal status — a deployment runbook, a remediation an alarm triggered, a rate-controlled
//! fan-out over a parameter list — blocks on `Pending` if nothing dispatches the execution,
//! and a step timeout then bounds no run at all. The sibling suites move the service's stored
//! due instants to assert what the walk COMPUTES; this one asserts that no such help is
//! needed, which is the one thing they cannot show.
//!
//! Nothing here sleeps for a span or asserts on elapsed time: every wait is a poll loop that
//! looks again until the execution has come to rest or a generous deadline passes, and every
//! declared duration is small so the suite is quick on any host. The rows differ along what
//! the rule generalises over: whether the step finishes inside its window, and whether the
//! start fans out over targets.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>` and
//! an `awsJson1_1` body through the multi-service router — and the statuses are read back
//! through both `GetAutomationExecution` and `DescribeAutomationExecutions`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, router, REGION};

/// The `AutomationExecutionStatus` values an execution never leaves again
/// (`smithy_query(query="shape",shape="AutomationExecutionStatus")`; these are the ones a
/// runbook of `aws:sleep` steps reaches).
const TERMINAL: &[&str] = &["Success", "TimedOut", "Failed", "Cancelled", "Exited"];

/// How long a case looks for a terminal status before failing.
///
/// Generous on purpose: the loop waits for the STATUS, looked for again until it is terminal,
/// and this deadline only bounds a run that never settles — so a loaded or slow host still
/// sees one that does. The spans the runbooks below declare add up to a few seconds.
const DEADLINE: Duration = Duration::from_secs(120);

/// How long one look waits before looking again, so the loop costs nothing while the service
/// gets on with the work.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(100);

/// A string member of a response body.
fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or("<unset>").to_string()
}

/// One step of an execution read, by name.
fn step(execution: &Value, name: &str) -> Value {
    execution["StepExecutions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|step| text(step, "StepName") == name)
        .unwrap_or(Value::Null)
}

/// Create an Automation runbook of `name` whose single step waits out `duration` inside a
/// window of `window` seconds.
async fn runbook(router: &MultiServiceRouter, name: &str, duration: &str, window: i64) {
    let content = json!({
        "schemaVersion": "0.3",
        "description": "one wait, held to its own window",
        "parameters": {"Pause": {"type": "String", "default": duration}},
        "mainSteps": [{
            "name": "hold",
            "action": "aws:sleep",
            "timeoutSeconds": window,
            "inputs": {"Duration": "{{ Pause }}"},
        }],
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

/// Read `execution_id` until it has come to rest, and answer what it came to rest as — or
/// fail the case at [`DEADLINE`].
///
/// Nothing in this loop reaches into the service's state: the only thing that can carry the
/// execution on is the service itself.
async fn at_rest(router: &MultiServiceRouter, case: &str, execution_id: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let execution = read(router, case, execution_id).await;
        let status = text(&execution, "AutomationExecutionStatus");
        if TERMINAL.contains(&status.as_str()) {
            return execution;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the service to carry this execution to a terminal status \
             within {DEADLINE:?} with nothing moving its stored instants, and it is still \
             {status:?}: {execution}"
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The statuses `DescribeAutomationExecutions` reports for one execution id.
async fn listed_status(router: &MultiServiceRouter, case: &str, execution_id: &str) -> Vec<String> {
    let (status, response) = call(
        router,
        "DescribeAutomationExecutions",
        &json!({"Filters": [{"Key": "ExecutionId", "Values": [execution_id]}]}),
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
        .map(|row| text(row, "AutomationExecutionStatus"))
        .collect()
}

/// RULE: an admitted execution leaves `Pending` and runs its runbook on the service's own
/// clock, ending `Success` when its step finished inside its window and `TimedOut` when the
/// step outlived it — and both reads agree about which.
#[tokio::test]
async fn a_started_automation_reaches_a_terminal_status_on_its_own() {
    let router = router();

    // (case, the runbook's name, the span its step waits out, the window the step declares,
    //  the status the execution ends at, the status the step ends at)
    let rows: Vec<(&str, &str, &str, i64, &str, &str)> = vec![
        (
            "a wait that finishes inside its window",
            "OwnClock-Inside",
            "PT1S",
            30,
            "Success",
            "Success",
        ),
        (
            "a wait of no span at all",
            "OwnClock-NoSpan",
            "PT0S",
            30,
            "Success",
            "Success",
        ),
        (
            "a wait that outlives its window",
            "OwnClock-Outlast",
            "PT1H",
            1,
            "TimedOut",
            "TimedOut",
        ),
    ];

    for (case, name, pause, window, expected, expected_step) in rows {
        runbook(&router, name, pause, window).await;
        let id = started(&router, case, &json!({"DocumentName": name})).await;
        let execution = at_rest(&router, case, &id).await;
        assert_eq!(
            text(&execution, "AutomationExecutionStatus"),
            expected,
            "case {case:?}: expected the execution to end {expected}, got {execution}"
        );
        let held = step(&execution, "hold");
        assert_eq!(
            text(&held, "StepStatus"),
            expected_step,
            "case {case:?}: expected the step to end {expected_step}, got {held}"
        );
        assert_eq!(
            listed_status(&router, case, &id).await,
            vec![expected.to_string()],
            "case {case:?}: expected the report of this execution to agree with the read, \
             which said {expected}"
        );
    }
}

/// RULE: a rate-controlled start runs one child per resolved target value on the same clock,
/// and the parent ends `Failed` once a child of it has not succeeded.
#[tokio::test]
async fn a_rate_controlled_start_settles_its_children_and_the_parent_on_its_own() {
    let router = router();
    // The runbook's step waits out whatever the target value binds its `Pause` to, inside a
    // one-second window: the target that waits longer than the window times out and the other
    // succeeds, so the parent's children do not agree and the parent is held to their
    // aggregate.
    runbook(&router, "OwnClock-RateControl", "PT0S", 1).await;
    let case = "one target inside its window and one past it";
    let parent_id = started(
        &router,
        case,
        &json!({
            "DocumentName": "OwnClock-RateControl",
            "TargetParameterName": "Pause",
            "MaxConcurrency": "2",
            "MaxErrors": "1",
            "Targets": [{"Key": "ParameterValues", "Values": ["PT0S", "PT1H"]}],
        }),
    )
    .await;

    let parent = at_rest(&router, case, &parent_id).await;
    assert_eq!(
        text(&parent, "AutomationExecutionStatus"),
        "Failed",
        "case {case:?}: expected the parent of a child that did not succeed to end Failed, \
         got {parent}"
    );

    // One child per value, each at the status its OWN target value leads to, read through the
    // report a client finds them with.
    let (status, response) = call(
        &router,
        "DescribeAutomationExecutions",
        &json!({"Filters": [{"Key": "ParentExecutionId", "Values": [parent_id]}]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeAutomationExecutions, got {status} with \
         {response}"
    );
    let mut by_target: Vec<(String, String)> = Vec::new();
    for row in response["AutomationExecutionMetadataList"]
        .as_array()
        .cloned()
        .unwrap_or_default()
    {
        let child_id = text(&row, "AutomationExecutionId");
        let child = at_rest(&router, case, &child_id).await;
        by_target.push((
            child["Parameters"]["Pause"][0]
                .as_str()
                .unwrap_or("<unset>")
                .to_string(),
            text(&child, "AutomationExecutionStatus"),
        ));
    }
    by_target.sort();
    assert_eq!(
        by_target,
        vec![
            ("PT0S".to_string(), "Success".to_string()),
            ("PT1H".to_string(), "TimedOut".to_string()),
        ],
        "case {case:?}: expected the child bound to PT0S to succeed and the one bound to PT1H \
         to time out, got {by_target:?}"
    );
    // The Region this suite signs for is where the executions ran, which is what the report
    // above read them from.
    assert_eq!(
        listed_status(&router, case, &parent_id).await,
        vec!["Failed".to_string()],
        "case {case:?}: expected the report of the parent in {REGION} to agree with the read"
    );
}
