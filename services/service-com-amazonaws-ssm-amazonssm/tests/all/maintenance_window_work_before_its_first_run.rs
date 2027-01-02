// SPDX-License-Identifier: CC0-1.0

//! Reading a maintenance window that has nothing to run does not COST it the occurrence its
//! schedule names.
//!
//! RULE under test: **the run of a window's FIRST occurrence — the one this emulator brings
//! forward rather than waiting out — is the run of the window's WORK, so a window nothing is
//! registered with is owed no such run however often it is read. A run exists to run the window's
//! tasks, and one occurrence opens exactly one run, so an empty run opened before a client has
//! registered anything would be the only run a window whose schedule names a single occurrence ever
//! has: the work registered a moment later would then sit registered and never run, while the
//! window reported a successful run of work nothing performed. Once the window HAS work, its first
//! occurrence owes its run as it always did, and that run dispatches the registered task.**
//!
//! Why it matters: creating a window, reading it back and then registering the work is the order a
//! client — a console, a template's resource handler, a script — writes these calls in. A read that
//! burns the window's one occurrence makes the work that follows it unrunnable, and nothing about
//! the window says so: every call reports success and the task never runs.
//!
//! The rows differ along what the rule generalises over: the FORM of the schedule whose first
//! occurrence stands ahead of the clock (a one-time `at(...)` instant, a daily `cron(...)` and a
//! `rate(...)` in days) — each read before anything is registered with the window, and again after.
//!
//! Every call goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>` through
//! the multi-service router. The ONE thing reached through the engine is the window's
//! `CreatedDate`, moved BACK so the span this emulator compresses the lead-in of a first occurrence
//! to has already passed by the time the row reads anything: the schedule is read against the
//! clock, so ageing the window is how a row gets past that span without waiting for it. Nothing
//! here sleeps for a transition and nothing asserts on elapsed time: a read that waits looks AGAIN
//! until the condition holds or a generous deadline passes.

use std::time::Duration;

use serde_json::json;
use service_com_amazonaws_ssm_amazonssm::state::maintenance_window_runs::RUN_STEP;
use smithy_server_runtime::MultiServiceRouter;

use crate::maintenance_window_first_run::at_in;
use crate::maintenance_window_first_run_lead::{opened_runs, runs, window_on, LOOKS};
use crate::parameter_store::{call, router_with_engine};

/// The document a row's task names: an AWS-published command document, registered against no
/// target at all — these rows are about WHICH occurrence runs the task, not about what the
/// dispatch performs.
const TASK_ARN: &str = "AWS-UpdateSSMAgent";

/// An hour, as a span: how far ahead of the clock the one-time row places its instant, so no
/// occurrence of any row's schedule can come round while the row is read.
const ONE_HOUR: Duration = Duration::from_secs(3_600);

/// How far back each row moves the window's creation: past the span this emulator compresses the
/// lead-in of a first occurrence to (`maintenance_window_runs::FIRST_RUN_LEAD_IN`), with room to
/// spare, so a run brought forward to the window's own creation would already be due on the first
/// read — which is what makes the row about what is REGISTERED rather than about the clock.
fn aged_past_the_lead_in() -> Duration {
    4 * RUN_STEP
}

/// A daily cron naming ONE hour of the day — the hour standing half a day from the clock, so the
/// occurrence it names is always far ahead whenever the row runs.
fn daily_cron() -> String {
    let hour = (::chrono::Timelike::hour(&::chrono::Utc::now()) + 12) % 24;
    format!("cron(0 {hour} ? * * *)")
}

/// Register one task with `window_id`, naming [`TASK_ARN`] and no target.
async fn register_task(router: &MultiServiceRouter, case: &str, window_id: &str) {
    let (status, registered) = call(
        router,
        "RegisterTaskWithMaintenanceWindow",
        &json!({
            "WindowId": window_id,
            "TaskArn": TASK_ARN,
            "TaskType": "RUN_COMMAND",
            "Priority": 1,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the task must be registered, got {status} {registered}"
    );
}

/// The `TaskArn`s of the task executions the run `run_id` dispatched, as
/// `DescribeMaintenanceWindowExecutionTasks` reports them.
async fn dispatched_tasks(router: &MultiServiceRouter, case: &str, run_id: &str) -> Vec<String> {
    let (status, listed) = call(
        router,
        "DescribeMaintenanceWindowExecutionTasks",
        &json!({ "WindowExecutionId": run_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the run's task executions must be listable, got {status} {listed}"
    );
    listed["WindowExecutionTaskIdentities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|identity| identity["TaskArn"].as_str().map(str::to_string))
        .collect()
}

/// RULE: a window with nothing registered is owed no brought-forward first run, so reading it does
/// not consume the occurrence its schedule names — and the task registered next is dispatched by
/// the run that occurrence then owes.
#[tokio::test]
async fn reading_a_window_with_nothing_to_run_leaves_its_occurrence_to_its_work() {
    // (case, the schedule, whose first occurrence stands far ahead of the clock)
    let rows: [(&str, String); 3] = [
        ("a one-time instant an hour ahead", at_in(ONE_HOUR)),
        ("a daily cron at a fixed hour", daily_cron()),
        ("a rate of one day", "rate(1 day)".to_string()),
    ];

    for (ordinal, (case, schedule)) in rows.into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("work-first-window-{ordinal}"),
            &schedule,
            // Past the compressed lead-in: a first run the window owed whatever is registered
            // would already be due on the reads below.
            aged_past_the_lead_in(),
            false,
        )
        .await;

        // Nothing is registered, so the window is owed no run — however often it is read, and
        // whatever the clock has done since it was created.
        for look in 0..LOOKS {
            let listed = runs(&router, case, &window_id).await;
            assert!(
                listed.is_empty(),
                "case {case:?}: look {look} expected no run of a window with nothing to run, got \
                 {listed:?}"
            );
        }

        // Now the window has work — and the occurrence those reads did not consume opens its run,
        // which dispatches that work.
        register_task(&router, case, &window_id).await;
        let listed = opened_runs(&router, case, &window_id).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: the window's first occurrence opens one run, got {listed:?}"
        );
        let run = listed[0].clone();
        assert_eq!(
            run["WindowId"].as_str(),
            Some(window_id.as_str()),
            "case {case:?}: the run names the window it is a run of, got {run}"
        );
        let run_id = run["WindowExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the run reports its id, got {run}"))
            .to_string();

        // The run dispatched the registered task: "the ID of the task executions from the
        // maintenance window execution" (`GetMaintenanceWindowExecutionResult$TaskIds`) names it,
        // and the task execution reports the task that ran.
        let (status, read) = call(
            &router,
            "GetMaintenanceWindowExecution",
            &json!({ "WindowExecutionId": run_id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the run must read back by its id, got {status} {read}"
        );
        assert_eq!(
            read["TaskIds"].as_array().map(Vec::len),
            Some(1),
            "case {case:?}: the run dispatched the window's one task, so it holds one task \
             execution, got {read}"
        );
        assert_eq!(
            dispatched_tasks(&router, case, &run_id).await,
            vec![TASK_ARN.to_string()],
            "case {case:?}: the run dispatched the task registered with the window"
        );
    }
}
