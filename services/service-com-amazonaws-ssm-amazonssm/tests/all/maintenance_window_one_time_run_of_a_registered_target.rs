// SPDX-License-Identifier: CC0-1.0

//! The ONE run a maintenance window scheduled to run ONCE records, and the execution tree a
//! client reads it through.
//!
//! RULE under test: **a maintenance window whose `Schedule` names a SINGLE occurrence records
//! exactly one execution of itself for that occurrence — whether the instant it names stands
//! ahead of the window's creation or already behind it — and
//! `DescribeMaintenanceWindowExecutions` lists it for the window it belongs to: "describes the
//! information about an execution of a maintenance window"
//! (`smithy_query(query="shape",shape="MaintenanceWindowExecution")`), carrying that window's own
//! `WindowId`, a `WindowExecutionId` of the modelled length, a `StartTime`, a `Status` the clock
//! carries from a non-terminal `MaintenanceWindowExecutionStatus` to the terminal one the work it
//! dispatched came to, and an `EndTime` once the run is over. That run DISPATCHES the task
//! registered with the window, so the same record reads back through
//! `GetMaintenanceWindowExecution` and its `TaskIds` lead to the task execution, its invocation
//! and the Automation execution that invocation really started.**
//!
//! A one-time `at(...)` body names no later occurrence to wait for, so a window on one never
//! silently skips the only occurrence its schedule ever named, and the run of that occurrence is
//! the only chance the window's work has of running at all.
//!
//! Why it matters: a one-time window is what a client schedules when work must run once, and
//! polling `DescribeMaintenanceWindowExecutions` for the run is the documented way to learn whether
//! that work happened. A window that lists no execution leaves a waiter with no state to wait on —
//! no `PENDING`, no `IN_PROGRESS` and no outcome — and one that lists a successful execution which
//! dispatched nothing is worse: every control-plane call reported success, the client is told the
//! window ran, and the task it registered never ran at all.
//!
//! The rows differ along what the rule generalises over: WHERE the one occurrence stands relative
//! to the window (two minutes behind its creation, inside the minute it was created in, and seconds
//! ahead of it) and whether the window states a `ScheduleTimezone` of its own or is read in the zone
//! it defaults to. Each window registers a TARGET and aims its `AUTOMATION` task at that target by
//! `WindowTargetIds` — the order a client writes these calls in — so the invocation the run records
//! is the one that target owed.
//!
//! Every call goes through the front door the multi-service harness in
//! `all/ec2_instance_managed_nodes.rs` dispatches; the runbooks are created over this service's own
//! `CreateDocument` and the service role over IAM's `CreateRole`, and nothing of a window is reached
//! through the engine. Nothing here sleeps for a transition or asserts on elapsed time: a read that
//! waits looks AGAIN until the condition holds or a generous deadline passes.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use crate::ec2_instance_managed_nodes::Emulator;
use crate::maintenance_window_waits_for_the_work_it_started::{
    automation_task, given_runbook, is_terminal, run_until, ssm, status_of, window_service_role,
};

/// Every `MaintenanceWindowExecutionStatus` the modelled enum declares
/// (`smithy_query(query="shape",shape="MaintenanceWindowExecutionStatus")`), so a row can pin that
/// the status a listing reports is one of them whenever it is read.
const EXECUTION_STATUSES: [&str; 8] = [
    "PENDING",
    "IN_PROGRESS",
    "SUCCESS",
    "FAILED",
    "TIMED_OUT",
    "CANCELLING",
    "CANCELLED",
    "SKIPPED_OVERLAPPING",
];

/// The length the modelled `MaintenanceWindowExecutionId` states (@length 36..36).
const EXECUTION_ID_LENGTH: usize = 36;

/// How many characters each group of the modelled id's pattern holds
/// (`^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$`).
const EXECUTION_ID_GROUPS: [usize; 5] = [8, 4, 4, 4, 12];

/// The span the runbook of every row waits out: a step that is over as soon as Automation has
/// picked the execution up, so what the rows are about is the WINDOW's own progression.
const RUNBOOK_SPAN: &str = "PT1S";

/// How many seconds a minute holds, which is the finest field the instant a window reports its
/// occurrence at is written to.
const MINUTE: u64 = 60;

/// `at` in the local-date-and-time form a one-time `at(...)` body states its instant in
/// (`at(yyyy-mm-ddThh:mm:ss)`, read in the window's own zone, which is UTC when it states none).
fn local_instant(at: SystemTime) -> String {
    let seconds = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("the clock stands after the epoch")
        .as_secs();
    ::chrono::DateTime::from_timestamp(
        i64::try_from(seconds).expect("an instant inside the calendar"),
        0,
    )
    .expect("an instant inside the calendar")
    .format("%Y-%m-%dT%H:%M:%S")
    .to_string()
}

/// Whether `id` is spelled the way the modelled execution id is: the five hexadecimal groups of
/// that pattern, in their stated lengths.
fn is_modelled_execution_id(id: &str) -> bool {
    let groups: Vec<&str> = id.split('-').collect();
    groups.len() == EXECUTION_ID_GROUPS.len()
        && groups
            .iter()
            .zip(EXECUTION_ID_GROUPS)
            .all(|(group, length)| {
                group.len() == length && group.chars().all(|digit| digit.is_ascii_hexdigit())
            })
}

/// WHERE a row's one occurrence stands: the instant its `at(...)` body names, worked out from the
/// clock at the moment the window is created.
#[derive(Debug, Clone, Copy)]
enum Occurrence {
    /// That many seconds behind the clock — an instant the window's work arrives after, so the
    /// window has no later occurrence to wait for.
    Behind(u64),
    /// The start of the minute the window is created in, so the occurrence has already come round
    /// while the window was being created.
    TheCreationMinute,
    /// That many seconds ahead of the clock — the occurrence a window created to run shortly is
    /// waiting for.
    Ahead(u64),
}

impl Occurrence {
    /// The instant this occurrence stands at, read against the clock now.
    fn instant(self) -> SystemTime {
        let now = SystemTime::now();
        match self {
            Self::Behind(seconds) => now - Duration::from_secs(seconds),
            Self::TheCreationMinute => {
                let since = now
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .expect("the clock stands after the epoch")
                    .as_secs();
                SystemTime::UNIX_EPOCH + Duration::from_secs(since - since % MINUTE)
            }
            Self::Ahead(seconds) => now + Duration::from_secs(seconds),
        }
    }
}

/// The run `run_id` as `GetMaintenanceWindowExecution` reports it, with the task executions it
/// leads to: "the ID of the task executions from the maintenance window execution"
/// (`GetMaintenanceWindowExecutionResult$TaskIds`).
async fn read_run(emulator: &Emulator, case: &str, run_id: &str) -> (Value, Vec<String>) {
    let read = ssm(
        emulator,
        case,
        "GetMaintenanceWindowExecution",
        &json!({ "WindowExecutionId": run_id }),
    )
    .await;
    let ids = read["TaskIds"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|id| id.as_str().map(str::to_string))
        .collect();
    (read, ids)
}

/// RULE: a window whose schedule names ONE occurrence lists exactly one execution of itself for it,
/// wherever that instant stands relative to the window — and that record is the handle the whole
/// execution tree, down to the Automation execution the task really started, is read through.
#[tokio::test]
async fn a_one_time_window_lists_the_one_execution_its_occurrence_owes() {
    let emulator = Emulator::new();
    let setup = "the one-time execution rows";
    let role = window_service_role(&emulator, setup, "one-time-execution-role").await;

    // (case, where the one occurrence stands, the zone the window states)
    let rows: [(&str, Occurrence, Option<&str>); 3] = [
        (
            "an occurrence two minutes behind the create, read in a stated zone",
            Occurrence::Behind(2 * MINUTE),
            Some("Etc/UTC"),
        ),
        (
            "an occurrence inside the minute the window is created in",
            Occurrence::TheCreationMinute,
            Some("Etc/UTC"),
        ),
        (
            "an occurrence seconds ahead of the create, in the window's default zone",
            Occurrence::Ahead(20),
            None,
        ),
    ];

    for (ordinal, (case, occurrence, zone)) in rows.into_iter().enumerate() {
        let runbook = format!("one-time-execution-runbook-{ordinal}");
        given_runbook(&emulator, case, &runbook, RUNBOOK_SPAN).await;

        // The window: the shortest period the model admits, with no cutoff — "the duration of the
        // maintenance window in hours" (range 1..24) and "the number of hours before the end of the
        // maintenance window that [...] Systems Manager stops scheduling new tasks for execution".
        let mut body = json!({
            "Name": format!("one-time-execution-window-{ordinal}"),
            "Schedule": format!("at({})", local_instant(occurrence.instant())),
            "Duration": 1,
            "Cutoff": 0,
            "AllowUnassociatedTargets": true,
        });
        if let Some(zone) = zone {
            body["ScheduleTimezone"] = json!(zone);
        }
        let created = ssm(&emulator, case, "CreateMaintenanceWindow", &body).await;
        let window_id = created["WindowId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create reports a WindowId, got {created}"))
            .to_string();

        // A registered target, and then the task aimed at it by id: the order a client writes
        // these calls in.
        let registered = ssm(
            &emulator,
            case,
            "RegisterTargetWithMaintenanceWindow",
            &json!({
                "WindowId": window_id,
                "ResourceType": "INSTANCE",
                "Targets": [{ "Key": "InstanceIds", "Values": ["i-0123456789abcdef0"] }],
            }),
        )
        .await;
        let target_id = registered["WindowTargetId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the register reports a WindowTargetId, got {registered}")
            })
            .to_string();
        let mut register = automation_task(&runbook, 1, &role);
        register["WindowId"] = json!(window_id);
        register["Targets"] = json!([{ "Key": "WindowTargetIds", "Values": [target_id] }]);
        ssm(
            &emulator,
            case,
            "RegisterTaskWithMaintenanceWindow",
            &register,
        )
        .await;

        // The run the window's one occurrence owes, once the clock has carried it to an outcome:
        // what a client polling `DescribeMaintenanceWindowExecutions` for its window is handed.
        let settled = run_until(&emulator, case, &window_id, "the run to settle", |run| {
            is_terminal(&status_of(run))
        })
        .await;
        assert_eq!(
            settled["WindowId"].as_str(),
            Some(window_id.as_str()),
            "case {case:?}: the listed run belongs to the window that was queried, got {settled}"
        );
        assert_eq!(
            status_of(&settled),
            "SUCCESS",
            "case {case:?}: a run nothing failed and nothing cancelled settles on SUCCESS, got \
             {settled}"
        );
        assert!(
            settled["StartTime"].is_number() && settled["EndTime"].is_number(),
            "case {case:?}: a run that is over reports when it started and when it finished, got \
             {settled}"
        );
        let run_id = settled["WindowExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the run reports its id, got {settled}"))
            .to_string();
        assert!(
            run_id.len() == EXECUTION_ID_LENGTH && is_modelled_execution_id(&run_id),
            "case {case:?}: the run is issued an id of the modelled shape, got {settled}"
        );

        // It is the ONE run the window holds, and every status it is reported at is one the
        // modelled enum declares — a one-time schedule names nothing after that occurrence.
        let listed = ssm(
            &emulator,
            case,
            "DescribeMaintenanceWindowExecutions",
            &json!({ "WindowId": window_id }),
        )
        .await;
        let runs = listed["WindowExecutions"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            runs.iter()
                .filter_map(|run| run["WindowExecutionId"].as_str())
                .collect::<Vec<&str>>(),
            vec![run_id.as_str()],
            "case {case:?}: the window's one occurrence opens one run, got {runs:?}"
        );
        assert!(
            runs.iter()
                .all(|run| EXECUTION_STATUSES.contains(&status_of(run).as_str())),
            "case {case:?}: every reported status is one the model declares, got {runs:?}"
        );

        // The same record reads back by the id it was executed under, and its `TaskIds` lead to the
        // task execution the run dispatched for the registered task.
        let (read, task_execution_ids) = read_run(&emulator, case, &run_id).await;
        assert_eq!(
            (
                read["WindowExecutionId"].as_str(),
                read["Status"].as_str(),
                read["EndTime"].is_number(),
            ),
            (Some(run_id.as_str()), Some("SUCCESS"), true),
            "case {case:?}: the read reports the run the listing did, got {read}"
        );
        assert_eq!(
            task_execution_ids.len(),
            1,
            "case {case:?}: the run dispatched the window's one task, so it holds one task \
             execution, got {read}"
        );
        let task_execution_id = task_execution_ids[0].clone();
        let task = ssm(
            &emulator,
            case,
            "GetMaintenanceWindowExecutionTask",
            &json!({ "WindowExecutionId": run_id, "TaskId": task_execution_id }),
        )
        .await;
        assert_eq!(
            (task["TaskArn"].as_str(), task["Status"].as_str()),
            (Some(runbook.as_str()), Some("SUCCESS")),
            "case {case:?}: the task execution reports the task that ran, got {task}"
        );

        // The ONE invocation that task execution holds is the one the registered target owed, and
        // it names the action that really handled it.
        let invocations = ssm(
            &emulator,
            case,
            "DescribeMaintenanceWindowExecutionTaskInvocations",
            &json!({ "WindowExecutionId": run_id, "TaskId": task_execution_id }),
        )
        .await["WindowExecutionTaskInvocationIdentities"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            invocations.len(),
            1,
            "case {case:?}: the task was dispatched against the one registered target, so it \
             reports one invocation, got {invocations:?}"
        );
        let invocation = invocations[0].clone();
        assert_eq!(
            (
                invocation["WindowTargetId"].as_str(),
                invocation["Status"].as_str(),
            ),
            (Some(target_id.as_str()), Some("SUCCESS")),
            "case {case:?}: the invocation names the registered target it ran against, got \
             {invocation}"
        );
        let started = invocation["ExecutionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the invocation reports the action that handled it, got \
                     {invocation}"
                )
            })
            .to_string();
        let execution = ssm(
            &emulator,
            case,
            "GetAutomationExecution",
            &json!({ "AutomationExecutionId": started }),
        )
        .await["AutomationExecution"]
            .clone();
        assert_eq!(
            (
                execution["AutomationExecutionStatus"].as_str(),
                execution["DocumentName"].as_str(),
            ),
            (Some("Success"), Some(runbook.as_str())),
            "case {case:?}: the run settled SUCCESS, so the execution {started} it started ran the \
             window's runbook to the end, got {execution}"
        );
    }
}
