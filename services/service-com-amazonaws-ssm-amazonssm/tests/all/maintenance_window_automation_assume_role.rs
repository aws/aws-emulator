// SPDX-License-Identifier: CC0-1.0

//! WHO a maintenance window's `AUTOMATION` task runs its runbook as, and who may hand Systems
//! Manager the role it names.
//!
//! Two rules, both about the identity an Automation execution acts under:
//!
//! 1. **Handing Systems Manager a role for an automation to run as is `iam:PassRole` on that
//!    role.** A start whose `AutomationAssumeRole` parameter names a role — "(Optional) The ARN
//!    of the role that allows Automation to perform the actions on your behalf", as every
//!    published runbook's own description of it has it — is allowed only where the identity-based
//!    policies in force on the CALLER allow `iam:PassRole` on that role, and is otherwise refused
//!    `AccessDeniedException` with no execution created. A window's dispatch makes that start as
//!    a session of the window's own `ServiceRoleArn`, so the caller whose documents decide it is
//!    that role — and a dispatch the start refused fails the invocation, the task execution and
//!    the window execution over it.
//! 2. **An automation that names no assume role acts as the identity that STARTED it.** The
//!    runbook's steps then make their Amazon Web Services calls as a session of the principal the
//!    start was made by, which for a window's dispatch is the window's service role — so a step
//!    reporting its own identity reports
//!    `arn:<partition>:sts::<account>:assumed-role/<role name>/Automation-<AutomationExecutionId>`,
//!    the session name Automation opens an execution's session under.
//!
//! Why they matter beyond the two assertions: the window's service role is the only thing between
//! a scheduled task and an arbitrary role, so a window that can pass a role its service role may
//! not pass is a privilege escalation reported as a green run. And every step of a runbook
//! observes the identity it acts as, so a client that authorizes on the window's service role —
//! or that records who acted — is told the wrong principal when the execution runs as the
//! emulator's ambient caller instead.
//!
//! Every case goes through the front door: the roles and their policies are made through IAM's
//! own `awsQuery` operations, the runbook through `CreateDocument`, the window and its task
//! through `CreateMaintenanceWindow` / `RegisterTaskWithMaintenanceWindow`, and what the run came
//! to is read back through `DescribeMaintenanceWindowExecutions` and the two listings below it.
//! The step's own identity is read out of `GetAutomationExecution`, which is where a client reads
//! a step's declared outputs.
//!
//! The rows differ along what the rule generalises over: what the window service role's documents
//! say about `iam:PassRole` (nothing at all, the role the task hands over, another role only,
//! every resource, and an explicit deny on top of a grant of everything), and — for the second
//! rule — whether the task names an assume role at all, so the identity the steps act as is the
//! window's service role in one row and the role the task passed in the other.
//!
//! Nothing here sleeps for a transition and nothing asserts on elapsed time: the window is moved
//! back so an occurrence its own schedule names has already passed, and every read that waits
//! looks AGAIN until the condition holds or a generous deadline passes — the harness this shares
//! with `all/maintenance_window_waits_for_the_work_it_started.rs`.

use serde_json::{json, Value};

use crate::ec2_instance_managed_nodes::{Emulator, REGION};
use crate::maintenance_window_waits_for_the_work_it_started::{
    is_terminal, opened_run, run_until, ssm, status_of, task_execution_of,
    window_past_its_first_group,
};

/// The account every role below is held by, as this emulator publishes it.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The IAM action a caller performs when it hands a role over.
const PASS_ROLE: &str = "iam:PassRole";

/// The trust policy a maintenance window's service role carries: the service that runs the task
/// is the principal that assumes it.
const SSM_TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ssm.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The step every row's runbook runs, and the output it declares: the identity the step acts as,
/// as the token service reports it to whoever calls it.
const STEP: &str = "whoami";

/// The output that step selects out of the answer.
const OUTPUT: &str = "Arn";

/// The session an execution's steps act under, as Automation names it: the fixed prefix
/// `Automation-` and the execution's own id, on the role the execution runs as.
fn session_arn(role_name: &str, execution_id: &str) -> String {
    format!("arn:aws:sts::{ACCOUNT}:assumed-role/{role_name}/Automation-{execution_id}")
}

/// A policy document of `statements`.
fn document(statements: Vec<Value>) -> String {
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// An `Allow` of `PASS_ROLE` on `resource`.
fn allow_pass(resource: &str) -> Value {
    json!({ "Effect": "Allow", "Action": PASS_ROLE, "Resource": resource })
}

/// Create the role `name` with the Systems Manager trust policy and the inline document
/// `policy`, and answer its ARN.
async fn given_role(emulator: &Emulator, case: &str, name: &str, policy: Option<String>) -> String {
    let created = emulator
        .iam(
            case,
            "CreateRole",
            &[
                ("RoleName", name),
                ("AssumeRolePolicyDocument", SSM_TRUST_POLICY),
            ],
        )
        .await;
    if let Some(policy) = policy {
        emulator
            .iam(
                case,
                "PutRolePolicy",
                &[
                    ("RoleName", name),
                    ("PolicyName", "inline"),
                    ("PolicyDocument", &policy),
                ],
            )
            .await;
    }
    Emulator::answered(&created, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: the role must report its ARN, got {created}"))
}

/// Create the runbook `name`: one `aws:executeAwsApi` step reporting the identity it acts as,
/// and an `AutomationAssumeRole` parameter defaulting to no role at all — the parameter every
/// AWS-published Automation runbook declares, whose value the document's own `assumeRole`
/// resolves from.
async fn given_runbook(emulator: &Emulator, case: &str, name: &str) {
    ssm(
        emulator,
        case,
        "CreateDocument",
        &json!({
            "Name": name,
            "DocumentType": "Automation",
            "Content": json!({
                "schemaVersion": "0.3",
                "assumeRole": "{{ AutomationAssumeRole }}",
                "parameters": {
                    "AutomationAssumeRole": { "type": "String", "default": "" },
                },
                "mainSteps": [{
                    "name": STEP,
                    "action": "aws:executeAwsApi",
                    "inputs": { "Service": "sts", "Api": "GetCallerIdentity" },
                    "outputs": [{ "Name": OUTPUT, "Selector": "$.Arn", "Type": "String" }],
                }],
            })
            .to_string(),
        }),
    )
    .await;
}

/// An `AUTOMATION` task naming `runbook`, running as the window service role `role`, and passing
/// `assume_role` to the runbook when one is given.
fn automation_task(runbook: &str, role: &str, assume_role: Option<&str>) -> Value {
    let mut automation = json!({ "DocumentVersion": "$DEFAULT" });
    if let Some(assume_role) = assume_role {
        automation["Parameters"] = json!({ "AutomationAssumeRole": [assume_role] });
    }
    json!({
        "TaskType": "AUTOMATION",
        "TaskArn": runbook,
        "Priority": 1,
        "ServiceRoleArn": role,
        "TaskInvocationParameters": { "Automation": automation },
    })
}

/// Let the clock reach the pickup every execution of this Region is waiting for.
///
/// The service owes a started automation ONE transition, a span after the start
/// (`automation::PICKUP_DELAY`); a case that asserts what the walk DID moves the clock to it
/// through the store rather than sleeping for it, exactly as the Automation suites do.
fn pick_up(emulator: &Emulator) {
    let state = emulator.ssm_state();
    let mut store = state.lock();
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3_600);
    for ((held, _), execution) in store.automation_executions.iter_mut() {
        if held == REGION && execution.runnable_at.is_some() {
            execution.runnable_at = Some(long_ago);
        }
    }
}

/// The run of `window` once it has reached a terminal `MaintenanceWindowExecutionStatus`, with
/// the clock driven to each pickup the automations it started are waiting for.
async fn settled_run(emulator: &Emulator, case: &str, window: &str, run_id: &str) -> Value {
    run_until(emulator, case, window, "the run to settle", |run| {
        pick_up(emulator);
        run["WindowExecutionId"].as_str() == Some(run_id) && is_terminal(&status_of(run))
    })
    .await
}

/// The single invocation the task naming `task_arn` of the run `run_id` holds.
async fn invocation_of(emulator: &Emulator, case: &str, run_id: &str, task_arn: &str) -> Value {
    let identity = task_execution_of(emulator, case, run_id, task_arn)
        .await
        .unwrap_or_else(|| {
            panic!("case {case:?}: the run must list a task execution for {task_arn}")
        });
    let task_execution_id = identity["TaskExecutionId"].as_str().unwrap_or_default();
    let listed = ssm(
        emulator,
        case,
        "DescribeMaintenanceWindowExecutionTaskInvocations",
        &json!({ "WindowExecutionId": run_id, "TaskId": task_execution_id }),
    )
    .await;
    let held = listed["WindowExecutionTaskInvocationIdentities"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        held.len(),
        1,
        "case {case:?}: {task_arn} was dispatched once, so it reports one invocation, got {held:?}"
    );
    held[0].clone()
}

/// What one `iam:PassRole` row says about the window service role's documents.
struct PassRow {
    case: &'static str,
    /// What the role's inline document states, given the role the task hands over and another
    /// role of the same account.
    statements: fn(handed: &str, other: &str) -> Vec<Value>,
    /// The `MaintenanceWindowExecutionStatus` the run must come to.
    run: &'static str,
}

/// RULE: a window's `AUTOMATION` task that hands Systems Manager an `AutomationAssumeRole` is
/// started only where the window's service role may PASS that role, and a start that role may not
/// make fails the window execution.
#[tokio::test]
async fn an_automation_tasks_assume_role_is_decided_against_the_window_roles_pass_role_grant() {
    let emulator = Emulator::new();
    let runbook = "window-assume-role-identity";
    given_runbook(&emulator, "the pass-role rows", runbook).await;
    // The role the tasks hand over, and another role of the same account for a grant scoped
    // somewhere else to name. Neither carries a document of its own: what is decided here is what
    // the PASSING role may do, not what the passed one may.
    let handed = given_role(&emulator, "the pass-role rows", "mw-passed", None).await;
    let other = given_role(&emulator, "the pass-role rows", "mw-other", None).await;

    let rows: [PassRow; 5] = [
        PassRow {
            case: "a service role holding no iam:PassRole at all",
            statements: |_, _| Vec::new(),
            run: "FAILED",
        },
        PassRow {
            case: "a service role allowed to pass exactly the role the task hands over",
            statements: |handed, _| vec![allow_pass(handed)],
            run: "SUCCESS",
        },
        PassRow {
            case: "a service role allowed to pass ANOTHER role only",
            statements: |_, other| vec![allow_pass(other)],
            run: "FAILED",
        },
        PassRow {
            case: "a service role allowed to pass any role",
            statements: |_, _| vec![allow_pass("*")],
            run: "SUCCESS",
        },
        PassRow {
            case: "a service role allowed everything with an explicit deny of the pass",
            statements: |handed, _| {
                vec![
                    json!({ "Effect": "Allow", "Action": "*", "Resource": "*" }),
                    json!({ "Effect": "Deny", "Action": PASS_ROLE, "Resource": handed }),
                ]
            },
            run: "FAILED",
        },
    ];

    for (ordinal, row) in rows.into_iter().enumerate() {
        let PassRow {
            case,
            statements,
            run: expected,
        } = row;
        let service_role = given_role(
            &emulator,
            case,
            &format!("mw-pass-{ordinal}"),
            Some(document(statements(&handed, &other))),
        )
        .await;
        let window = window_past_its_first_group(
            &emulator,
            case,
            &format!("pass-role-window-{ordinal}"),
            &[automation_task(runbook, &service_role, Some(&handed))],
        )
        .await;
        let run_id = opened_run(&emulator, case, &window).await;
        let settled = settled_run(&emulator, case, &window, &run_id).await;
        assert_eq!(
            status_of(&settled),
            expected,
            "case {case:?}: expected the run to come to {expected}, got {settled}"
        );

        let invocation = invocation_of(&emulator, case, &run_id, runbook).await;
        assert_eq!(
            invocation["Status"].as_str(),
            Some(expected),
            "case {case:?}: the invocation reports what its dispatch came to, got {invocation}"
        );
        if expected == "SUCCESS" {
            // The start really happened: the invocation names the execution that handled it.
            assert!(
                invocation["ExecutionId"]
                    .as_str()
                    .is_some_and(|id| !id.is_empty()),
                "case {case:?}: a served dispatch names the execution that handled it, got \
                 {invocation}"
            );
            continue;
        }
        // Nothing was started for a refused dispatch, and the refusal is what explains it.
        assert!(
            invocation["ExecutionId"]
                .as_str()
                .is_none_or(str::is_empty),
            "case {case:?}: a refused dispatch started nothing, so it names no execution, got \
             {invocation}"
        );
        // The refusal itself is what EXPLAINS the failed invocation: the code the start was
        // refused with and the action that was withheld. The sentence is held to the modelled
        // length of `StatusDetails`, so what it names past that is cut rather than asserted on.
        let details = invocation["StatusDetails"].as_str().unwrap_or_default();
        assert!(
            details.contains("AccessDeniedException") && details.contains(PASS_ROLE),
            "case {case:?}: the invocation explains the refusal with the pass that was withheld, \
             got {details:?}"
        );
    }
}

/// What one identity row hands the runbook, and which role its steps must therefore act as.
struct IdentityRow {
    case: &'static str,
    /// Whether the task passes an `AutomationAssumeRole` of its own.
    passes_a_role: bool,
}

/// RULE: a runbook step of a window's `AUTOMATION` task acts as a session of the execution's
/// assume role, and — where the task names none — as a session of the role the window's dispatch
/// started the execution as, which is the window's own `ServiceRoleArn`.
#[tokio::test]
async fn an_automation_task_without_an_assume_role_runs_as_the_windows_service_role() {
    let emulator = Emulator::new();
    let case_setup = "the identity rows";
    let runbook = "window-identity-whoami";
    given_runbook(&emulator, case_setup, runbook).await;
    let passed_name = "window-identity-passed-role";
    let passed = given_role(&emulator, case_setup, passed_name, None).await;
    // The window's service role may pass that role, so both rows' dispatches are served: what the
    // rows differ on is WHICH identity the runbook then acts as, not whether it runs.
    let service_role_name = "window-identity-service-role";
    let service_role = given_role(
        &emulator,
        case_setup,
        service_role_name,
        Some(document(vec![allow_pass(&passed)])),
    )
    .await;

    let rows: [IdentityRow; 2] = [
        IdentityRow {
            case: "an automation task that names no assume role",
            passes_a_role: false,
        },
        IdentityRow {
            case: "an automation task that names an assume role of its own",
            passes_a_role: true,
        },
    ];

    for (ordinal, row) in rows.into_iter().enumerate() {
        let IdentityRow {
            case,
            passes_a_role,
        } = row;
        let assume_role = passes_a_role.then_some(passed.as_str());
        // The role the steps must act as: the one the task passed, or the window's own service
        // role for a task that passed none.
        let acting_as = if passes_a_role {
            passed_name
        } else {
            service_role_name
        };
        let window = window_past_its_first_group(
            &emulator,
            case,
            &format!("identity-window-{ordinal}"),
            &[automation_task(runbook, &service_role, assume_role)],
        )
        .await;
        let run_id = opened_run(&emulator, case, &window).await;
        let settled = settled_run(&emulator, case, &window, &run_id).await;
        assert_eq!(
            status_of(&settled),
            "SUCCESS",
            "case {case:?}: expected the run to come to SUCCESS, got {settled}"
        );

        let invocation = invocation_of(&emulator, case, &run_id, runbook).await;
        let execution_id = invocation["ExecutionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the invocation names the execution that handled it, got {invocation}")
            })
            .to_string();
        let read = ssm(
            &emulator,
            case,
            "GetAutomationExecution",
            &json!({ "AutomationExecutionId": execution_id }),
        )
        .await;
        let execution = read["AutomationExecution"].clone();
        let step = execution["StepExecutions"]
            .as_array()
            .and_then(|steps| steps.iter().find(|step| step["StepName"] == json!(STEP)))
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the execution reports its step, got {execution}"));
        assert_eq!(
            step["StepStatus"].as_str(),
            Some("Success"),
            "case {case:?}: the step reporting its identity must succeed, got {step}"
        );
        let reported = step["Outputs"][OUTPUT][0].as_str().unwrap_or_default();
        let expected = session_arn(acting_as, &execution_id);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the step to act as {expected:?}, got {reported:?}"
        );
        // And the execution itself is attributed to the principal the window's dispatch made the
        // start as: a session of the window's service role, whichever role the steps then act as.
        let executed_by = execution["ExecutedBy"].as_str().unwrap_or_default();
        assert!(
            executed_by.starts_with(&format!(
                "arn:aws:sts::{ACCOUNT}:assumed-role/{service_role_name}/"
            )),
            "case {case:?}: expected the start to be attributed to a session of the window's \
             service role, got {executed_by:?}"
        );
    }
}
