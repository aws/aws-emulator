// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a blueprint run's IN-FLIGHT phase: what a client observes while the
//! run is creating the entities of the workflow it produces, and what it observes once that
//! work has answered.
//!
//! RULE: the work a blueprint run performs — executing the blueprint's layout and creating the
//! workflow's entities under the `RoleArn` the start carried — is the RUN's own work and not
//! the work of the call that started it ("`StartBlueprintRun` starts a new run of the specified
//! blueprint" and answers the `RunId` it minted, and `BlueprintRun$WorkflowName` is "the name
//! of a workflow that is created as a result of a successful blueprint run"). So the run is in
//! the modelled `RUNNING` state — "Running — The blueprint run is in progress" — from the
//! instant the start answers, with `StartedOn` set and no `CompletedOn`, and it is owed its
//! terminal state a whole span after that work ANSWERED and never before: a run whose work
//! takes longer than the span stays in progress for as long as it takes, and a run whose work
//! answers at once is still in progress for the span. A second start is accepted while a run
//! of the same blueprint is still in flight, under an id of its own, because a blueprint
//! publishes no ceiling on its concurrent runs.
//!
//! The rows differ along what the rule generalises over: how long the run's own work takes
//! compared with the span it is owed its terminal state after — shorter than it, exactly it,
//! and twice it — which is what the span must not be consumed by.
//!
//! Amazon S3 is mounted beside Glue on one engine, so the archive a row stages
//! ([`crate::blueprint_archive_registration::stage_archive`]) is the archive the run really
//! executes, and the job the layout creates is read back through Glue's own reader — so what a
//! run reports as deployed exists.
//!
//! Every wait here is a poll for the CONDITION it waits on, against a generous deadline
//! ([`crate::job_runs::RUN_AT_REST_DEADLINE`]); nothing sleeps for a fixed span and no
//! assertion reads this host's clock. The one invariant that cannot be observed over the wire
//! without racing the clock — that the due instant sits a whole span after the instant the
//! run's work answered — is read off the stored run, where no call has to land inside the span
//! for it to hold.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    ComAmazonawsGlueAwsglueState, BLUEPRINT_RUN_SETTLES_AFTER, BLUEPRINT_RUN_STATE_RUNNING,
    BLUEPRINT_RUN_STATE_SUCCEEDED, BLUEPRINT_SETTLES_AFTER, TERMINAL_BLUEPRINT_RUN_STATES,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::blueprint_archive_registration::stage_archive;
use crate::blueprint_layout_deployment::{archive, CONFIGURATION, PASS_ROLE, ROLE_ARN};
use crate::blueprint_runs::{await_deployments, get_run, rewind};
use crate::job_runs::{RUN_AT_REST_DEADLINE, RUN_POLL_INTERVAL};
use crate::job_script_execution::{create_bucket, emulator_with_s3, BUCKET};
use crate::wire::ok;

/// The layout every row runs: it waits for the seconds its own `WaitSeconds` parameter names
/// and then returns a workflow carrying ONE job.
///
/// The wait comes from the run's own parameters, so one layout serves every row, and the wait
/// is spent in the RUN's own time (the interpreter's clock lets a wait a layout asks for really
/// pass), so what each row varies is how long the run's work takes.
const WAITS_THEN_CREATES_A_JOB: &str = r#"
import time

from awsglue.blueprint.workflow import *
from awsglue.blueprint.job import *


def generate_layout(user_params, system_params):
    time.sleep(float(user_params["WaitSeconds"]))
    etl_job = Job(
        Name="%s_etl_job" % user_params["WorkflowName"],
        Role=user_params["PassRole"],
        Command={
            "Name": "glueetl",
            "ScriptLocation": user_params["ScriptLocation"],
            "PythonVersion": "3",
        },
    )
    return Workflow(
        Name=user_params["WorkflowName"],
        Entities=Entities(Jobs=[etl_job]),
    )
"#;

/// Register the blueprint `name` at `location` and move its registration past the span the
/// clock owed it, so a run may be started of it.
async fn register(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    location: &str,
) {
    ok(
        router,
        "CreateBlueprint",
        &json!({ "Name": name, "BlueprintLocation": location }),
    )
    .await;
    rewind(engine, name, BLUEPRINT_SETTLES_AFTER).await;
}

/// The `Parameters` a start carries: the workflow the run is to create, the role it gives the
/// job it lays out, where that job's script lives, and how long the layout waits before it
/// answers.
fn parameters(workflow: &str, waits: Duration) -> String {
    json!({
        "WorkflowName": workflow,
        "PassRole": PASS_ROLE,
        "ScriptLocation": format!("s3://{BUCKET}/scripts/etl.py"),
        "WaitSeconds": format!("{}", waits.as_secs_f64()),
    })
    .to_string()
}

/// Start a run of `blueprint` for the workflow `workflow` and answer the `RunId` it minted.
async fn start(
    router: &MultiServiceRouter,
    blueprint: &str,
    workflow: &str,
    waits: Duration,
) -> String {
    let started = ok(
        router,
        "StartBlueprintRun",
        &json!({
            "BlueprintName": blueprint,
            "RoleArn": ROLE_ARN,
            "Parameters": parameters(workflow, waits),
        }),
    )
    .await;
    started
        .get("RunId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("StartBlueprintRun must report a RunId, got {started}"))
        .to_string()
}

/// Whether the `BlueprintRun` `run` has come to rest, by the modelled terminal states.
fn at_rest(run: &Value) -> bool {
    run.get("State")
        .and_then(Value::as_str)
        .is_some_and(|state| TERMINAL_BLUEPRINT_RUN_STATES.contains(&state))
}

/// Poll the run `run_id` of `blueprint` until it has come to rest, answering every state it was
/// seen in, in order, and the run it came to rest as.
///
/// Nothing is made due through the store: this is asking what the run's OWN lifecycle does, so
/// the states fall due on the service's own clock. The wait is a poll for the condition — that
/// the run has come to rest — against a generous deadline, and nothing is asserted about how
/// long any of it took. A run read while it is in flight is also asked the two questions such a
/// run answers the same way however long its work takes.
async fn observe(
    router: &MultiServiceRouter,
    case: &str,
    blueprint: &str,
    run_id: &str,
) -> (Vec<String>, Value) {
    let deadline = SystemTime::now() + RUN_AT_REST_DEADLINE;
    let mut states: Vec<String> = Vec::new();
    loop {
        let run = get_run(router, blueprint, run_id).await;
        let state = run
            .get("State")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if states.last() != Some(&state) {
            states.push(state);
        }
        if at_rest(&run) {
            return (states, run);
        }
        assert!(
            run.get("CompletedOn").is_none_or(Value::is_null),
            "case {case}: a run that is still in flight has not completed, got {run}"
        );
        assert!(
            run.get("ErrorMessage").is_none_or(Value::is_null),
            "case {case}: a run that is still in flight carries no error, got {run}"
        );
        assert!(
            SystemTime::now() < deadline,
            "case {case}: run {run_id} of {blueprint} must come to rest, and it reports {run}"
        );
        tokio::time::sleep(RUN_POLL_INTERVAL).await;
    }
}

/// The instant the run `run_id` of `blueprint` had its work answered at, and the instant the
/// clock owes it its terminal state at, read off the stored run.
fn work_and_due_instants(
    engine: &Arc<engine::InMemoryEngine>,
    blueprint: &str,
    run_id: &str,
) -> (SystemTime, SystemTime, SystemTime) {
    let state = engine.state::<ComAmazonawsGlueAwsglueState>();
    let store = state.lock();
    let run = store
        .blueprint(blueprint)
        .and_then(|held| held.run(run_id))
        .unwrap_or_else(|| panic!("{blueprint} holds the run {run_id}"));
    (
        run.started_on,
        run.deployed_at
            .unwrap_or_else(|| panic!("the work of run {run_id} has answered")),
        run.settles_at
            .unwrap_or_else(|| panic!("run {run_id} is owed a terminal state at an instant")),
    )
}

/// A started run is served in the modelled running state from the instant the start answers,
/// and reaches its terminal state only a whole span after its own work answered — so a client
/// polling the run observes it in progress whatever the work took, and what it reports as
/// deployed exists by the time it reports it.
#[tokio::test]
async fn a_run_is_in_flight_until_its_own_work_has_answered() {
    // (case, how long this row's layout waits before it answers)
    let rows: &[(&str, Duration)] = &[
        ("a layout that answers at once", Duration::ZERO),
        (
            "a layout that takes the whole span the run is owed its terminal state after",
            BLUEPRINT_RUN_SETTLES_AFTER,
        ),
        ("a layout that takes twice that span", 2 * BLUEPRINT_RUN_SETTLES_AFTER),
    ];

    let (router, engine) = emulator_with_s3();
    create_bucket(&router).await;

    for (index, (case, waits)) in rows.iter().enumerate() {
        let blueprint = format!("in-flight-blueprint-{index}");
        let workflow = format!("bp_in_flight_{index}");
        let location = stage_archive(
            &router,
            &format!("in-flight/{index}.zip"),
            archive(&[
                ("blueprint.cfg", CONFIGURATION),
                ("layout.py", WAITS_THEN_CREATES_A_JOB),
            ]),
        )
        .await;
        register(&router, &engine, &blueprint, &location).await;

        let run_id = start(&router, &blueprint, &workflow, *waits).await;

        // The FIRST read a client makes of the id the start answered with: the run is in
        // progress, it started, and it has neither completed nor failed.
        let first = get_run(&router, &blueprint, &run_id).await;
        assert_eq!(
            first.get("State").and_then(Value::as_str),
            Some(BLUEPRINT_RUN_STATE_RUNNING),
            "case {case}: expected {BLUEPRINT_RUN_STATE_RUNNING} on the first read after the \
             start, got {first}"
        );
        assert!(
            first
                .get("StartedOn")
                .and_then(Value::as_f64)
                .is_some_and(|at| at > 0.0),
            "case {case}: expected a StartedOn instant, got {first}"
        );
        assert!(
            first.get("CompletedOn").is_none_or(Value::is_null),
            "case {case}: a run still in flight has not completed, got {first}"
        );

        // The span the run is owed its terminal state after is counted from the instant its
        // own work ANSWERED, so no part of it is spent by that work however long it took.
        await_deployments(&engine, &blueprint).await;
        let (started_on, worked_until, due_at) = work_and_due_instants(&engine, &blueprint, &run_id);
        assert!(
            worked_until >= started_on,
            "case {case}: the work of a run answers after it started, got {worked_until:?} \
             against {started_on:?}"
        );
        let span = due_at.duration_since(worked_until).unwrap_or_else(|error| {
            panic!("case {case}: the due instant must follow the work, got {error}")
        });
        assert_eq!(
            span, BLUEPRINT_RUN_SETTLES_AFTER,
            "case {case}: expected the terminal state due {BLUEPRINT_RUN_SETTLES_AFTER:?} after \
             the work answered, got {span:?}"
        );

        let (states, at_rest) = observe(&router, case, &blueprint, &run_id).await;
        assert_eq!(
            states,
            vec![
                BLUEPRINT_RUN_STATE_RUNNING.to_string(),
                BLUEPRINT_RUN_STATE_SUCCEEDED.to_string(),
            ],
            "case {case}: expected the run to pass through the running state into the succeeded \
             one, got {states:?}"
        );
        assert_eq!(
            at_rest.get("WorkflowName").and_then(Value::as_str),
            Some(workflow.as_str()),
            "case {case}: expected the run to report the workflow it deployed, got {at_rest}"
        );
        let completed_on = at_rest
            .get("CompletedOn")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("case {case}: a finished run reports CompletedOn"));
        let reported_start = at_rest
            .get("StartedOn")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("case {case}: a run reports StartedOn"));
        assert!(
            completed_on > reported_start,
            "case {case}: a run that was in flight completed after it started, got \
             {reported_start} then {completed_on}"
        );

        // What the run reports as deployed EXISTS: the job its layout created is read back
        // through Glue's own reader, by the time the run reports it succeeded.
        let job_name = format!("{workflow}_etl_job");
        let read = ok(&router, "GetJob", &json!({ "JobName": job_name })).await;
        assert_eq!(
            read.get("Job")
                .and_then(|held| held.get("Role"))
                .and_then(Value::as_str),
            Some(PASS_ROLE),
            "case {case}: the job {job_name} the run deployed must be readable, got {read}"
        );
    }
}

/// A second start is served while a run of the same blueprint is still in flight: it gets an id
/// of its own, both runs are read as the runs they are, and each comes to rest having deployed
/// its own workflow.
#[tokio::test]
async fn a_second_run_starts_while_the_first_is_still_in_flight() {
    let (router, engine) = emulator_with_s3();
    create_bucket(&router).await;
    let blueprint = "concurrent-runs-blueprint";
    let location = stage_archive(
        &router,
        "in-flight/concurrent.zip",
        archive(&[
            ("blueprint.cfg", CONFIGURATION),
            ("layout.py", WAITS_THEN_CREATES_A_JOB),
        ]),
    )
    .await;
    register(&router, &engine, blueprint, &location).await;

    // The first run's layout waits twice the span the run is owed its terminal state after, so
    // the run cannot have finished while the second start is made.
    let waits = 2 * BLUEPRINT_RUN_SETTLES_AFTER;
    let first_run = start(&router, blueprint, "bp_concurrent_first", waits).await;
    let in_flight = get_run(&router, blueprint, &first_run).await;
    assert_eq!(
        in_flight.get("State").and_then(Value::as_str),
        Some(BLUEPRINT_RUN_STATE_RUNNING),
        "case the first run: expected it to be in progress before the second start, got \
         {in_flight}"
    );

    let second_run = start(&router, blueprint, "bp_concurrent_second", Duration::ZERO).await;
    assert_ne!(
        second_run, first_run,
        "case the second start: a run of its own gets an id of its own, got {second_run} again"
    );
    let second = get_run(&router, blueprint, &second_run).await;
    assert_eq!(
        second.get("State").and_then(Value::as_str),
        Some(BLUEPRINT_RUN_STATE_RUNNING),
        "case the second start: the run it recorded is in progress, got {second}"
    );

    for (case, run_id, workflow) in [
        ("the first run", &first_run, "bp_concurrent_first"),
        ("the second run", &second_run, "bp_concurrent_second"),
    ] {
        let (_, at_rest) = observe(&router, case, blueprint, run_id).await;
        assert_eq!(
            at_rest.get("State").and_then(Value::as_str),
            Some(BLUEPRINT_RUN_STATE_SUCCEEDED),
            "case {case}: expected it to succeed, got {at_rest}"
        );
        assert_eq!(
            at_rest.get("RunId").and_then(Value::as_str),
            Some(run_id.as_str()),
            "case {case}: a read reports the run it was asked for, got {at_rest}"
        );
        assert_eq!(
            at_rest.get("WorkflowName").and_then(Value::as_str),
            Some(workflow),
            "case {case}: expected the workflow this run deployed, got {at_rest}"
        );
        let job_name = format!("{workflow}_etl_job");
        let read = ok(&router, "GetJob", &json!({ "JobName": job_name })).await;
        assert_eq!(
            read.get("Job")
                .and_then(|held| held.get("Name"))
                .and_then(Value::as_str),
            Some(job_name.as_str()),
            "case {case}: the job {job_name} this run deployed must be readable, got {read}"
        );
    }
}
