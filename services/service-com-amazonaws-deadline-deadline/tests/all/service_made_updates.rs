// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what this service RECORDS when it changes a job's tasks, and
//! for the host properties every reader of a worker reports.
//!
//! The rules under test:
//!
//! * a change to a task's run status is dated and attributed: the task carries `updatedAt`
//!   and `updatedBy`, and `updatedBy` is the principal that made the change — this
//!   service's own service principal for a change its reconciliation made, the calling
//!   principal for one a call asked for;
//! * the step those tasks belong to records that update: it lands in `UPDATE_SUCCEEDED`,
//!   carries the same `updatedAt`/`updatedBy`, and its `lifecycleStatusMessage` states the
//!   status asked for and the three tallies of its tasks — updated, failed to update,
//!   skipped;
//! * `taskRunStatusCounts` is a complete histogram over `TaskRunStatus`: an entry for every
//!   value of that enum, zero for the statuses no task holds, so the entries sum to the
//!   task count;
//! * a worker's host properties are reported for every worker this service holds — EMPTY
//!   for one registered without any — while its log configuration is answered to the worker
//!   and to a read of that single worker, not to a row of the fleet's listing.
//!
//! The harness (`Emulator`) and the fleet and worker helpers are the ones the other suites
//! drive the service with, so these tests go through routing, deserialization, constraint
//! validation, the handler and serialization, exactly as the router does in production.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::farm_queue_job::{
    assert_update_recorded, caller, string_at, tasks_updated_message, Emulator,
};
use crate::fleet::create_fleet;
use crate::worker::{create_fleet_with_max, create_worker_path, get_worker_path};

/// The principal a change the SERVICE itself made is recorded as having been made by.
///
/// `updatedBy` is "the user or system that updated this resource"
/// (`smithy_query(query="shape", shape="StepSummary")`): the system that makes a change no
/// call asked for is this service, named by the service principal of its own endpoint
/// (`smithy_query(query="service_info")` publishes the namespace `deadline`).
///
/// `pub(crate)` so every suite in this test target expects the one principal from the one
/// place rather than spelling it out again.
pub(crate) const SERVICE_PRINCIPAL: &str = "deadline.amazonaws.com";

/// Every value of `TaskRunStatus`, from
/// `smithy_query(query="shape", shape="TaskRunStatus")`: the key set of
/// `TaskRunStatusCounts`, which is `map<TaskRunStatus, Integer>`.
pub(crate) const TASK_RUN_STATUSES: &[&str] = &[
    "PENDING",
    "READY",
    "ASSIGNED",
    "STARTING",
    "SCHEDULED",
    "INTERRUPTING",
    "RUNNING",
    "SUSPENDED",
    "CANCELED",
    "FAILED",
    "SUCCEEDED",
    "NOT_COMPATIBLE",
];

/// The `taskRunStatusCounts` of a set of tasks of which `held` many carry each named status:
/// an entry per value of `TaskRunStatus`, zero for every status not named.
pub(crate) fn run_status_counts(held: &[(&str, i64)]) -> Value {
    let mut counts: BTreeMap<&str, i64> = TASK_RUN_STATUSES
        .iter()
        .map(|status| (*status, 0))
        .collect();
    for (status, count) in held {
        counts.insert(*status, *count);
    }
    json!(counts)
}

/// How long a test waits for a condition the clock owes before it gives up.
///
/// Generous on purpose: every wait here polls for the CONDITION and returns as soon as it
/// holds, so this bounds only a run in which the emulator never gets there.
const CONDITION_DEADLINE: Duration = Duration::from_secs(90);

/// How long a poll loop waits between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// An Open Job Description job template declaring `steps`, written in JSON.
fn template(name: &str, steps: Value) -> String {
    json!({
        "specificationVersion": "jobtemplate-2023-09",
        "name": name,
        "steps": steps,
    })
    .to_string()
}

/// One step with no parameter space: one task, with no parameters.
fn bare_step(name: &str) -> Value {
    json!({
        "name": name,
        "script": {"actions": {"onRun": {"command": "echo"}}},
    })
}

/// One step whose parameter space enumerates `frames` tasks.
///
/// The parameter space is declared as the list of values the step runs over, which is one
/// of the forms an Open Job Description `INT` range takes, so the step holds one task per
/// element of that list.
fn frames_step(name: &str, frames: i64) -> Value {
    let range: Vec<i64> = (1..=frames).collect();
    json!({
        "name": name,
        "parameterSpace": {
            "taskParameterDefinitions": [
                {"name": "Frame", "type": "INT", "range": range},
            ],
        },
        "script": {"actions": {"onRun": {"command": "echo"}}},
    })
}

/// A farm and a queue of it, with the calls this suite makes about the jobs of that queue.
struct Fixture {
    emulator: Emulator,
    farm_id: String,
    queue_id: String,
}

impl Fixture {
    /// A farm and a queue NO fleet is associated with: the arrangement in which the
    /// service's own reconciliation settles a created job's tasks on the status nothing can
    /// pick up.
    async fn unscheduled(name: &str) -> Self {
        let emulator = Emulator::new();
        let farm_id = emulator.farm(name).await;
        let queue_id = emulator.queue(&farm_id, name).await;
        Self {
            emulator,
            farm_id,
            queue_id,
        }
    }

    /// [`Fixture::unscheduled`] with a fleet scheduling the queue's work, so a created job
    /// settles on the run status it was submitted with.
    async fn scheduled(name: &str) -> Self {
        let fixture = Self::unscheduled(name).await;
        let fleet_id = create_fleet(&fixture.emulator, &fixture.farm_id, name).await;
        let (status, body) = fixture
            .emulator
            .call(
                "PUT",
                &format!(
                    "/2023-10-12/farms/{}/queue-fleet-associations",
                    fixture.farm_id
                ),
                Some(json!({"queueId": fixture.queue_id, "fleetId": fleet_id})),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateQueueFleetAssociation {name}: expected 200, got {status} with {body}"
        );
        fixture
    }

    fn jobs_path(&self) -> String {
        format!(
            "/2023-10-12/farms/{}/queues/{}/jobs",
            self.farm_id, self.queue_id
        )
    }

    fn job_path(&self, job_id: &str) -> String {
        format!("{}/{job_id}", self.jobs_path())
    }

    /// Create a job from the template declaring `steps` and return its id.
    async fn job(&self, name: &str, steps: Value) -> String {
        let (status, created) = self
            .emulator
            .post(
                &self.jobs_path(),
                json!({
                    "template": template(name, steps),
                    "templateType": "JSON",
                    "priority": 50,
                }),
            )
            .await;
        assert_eq!(
            status, 201,
            "CreateJob {name}: expected 201, got {status} with {created}"
        );
        string_at(&created, "jobId")
    }

    /// `GetJob`, which must succeed.
    async fn read_job(&self, case: &str, job_id: &str) -> Value {
        let (status, job) = self.emulator.get(&self.job_path(job_id)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetJob to answer 200, got {status} with {job}"
        );
        job
    }

    /// Poll `GetJob` until its `lifecycleStatus` reads `wanted`.
    ///
    /// The moves a job makes are owed by the clock, so this waits for the CONDITION rather
    /// than for a span: it looks again until the job is there or the deadline passes.
    async fn job_until(&self, case: &str, job_id: &str, wanted: &str) -> Value {
        let deadline = Instant::now() + CONDITION_DEADLINE;
        loop {
            let job = self.read_job(case, job_id).await;
            if job.get("lifecycleStatus").and_then(Value::as_str) == Some(wanted) {
                return job;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected lifecycleStatus {wanted:?} within the deadline, \
                 last read {job}"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }

    /// The `steps` of a successful `ListSteps`.
    async fn list_steps(&self, case: &str, job_id: &str) -> Vec<Value> {
        let (status, body) = self
            .emulator
            .get(&format!("{}/steps", self.job_path(job_id)))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListSteps to answer 200, got {status} with {body}"
        );
        body["steps"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a steps list in {body}"))
            .clone()
    }

    /// Poll `ListSteps` until every step of the job reports `wanted` as its lifecycle
    /// status, and answer the summaries then.
    async fn steps_until(&self, case: &str, job_id: &str, wanted: &str) -> Vec<Value> {
        let deadline = Instant::now() + CONDITION_DEADLINE;
        loop {
            let steps = self.list_steps(case, job_id).await;
            let settled = !steps.is_empty()
                && steps.iter().all(|step| {
                    step.get("lifecycleStatus").and_then(Value::as_str) == Some(wanted)
                });
            if settled {
                return steps;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected every step at {wanted:?} within the deadline, last \
                 read {steps:?}"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }

    /// The `tasks` of a successful `ListTasks` for `step_id`.
    async fn list_tasks(&self, case: &str, job_id: &str, step_id: &str) -> Vec<Value> {
        let (status, body) = self
            .emulator
            .get(&format!("{}/steps/{step_id}/tasks", self.job_path(job_id)))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListTasks to answer 200, got {status} with {body}"
        );
        body["tasks"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a tasks list in {body}"))
            .clone()
    }

    /// `GetTask`, which must succeed.
    async fn get_task(&self, case: &str, job_id: &str, step_id: &str, task_id: &str) -> Value {
        let (status, task) = self
            .emulator
            .get(&format!(
                "{}/steps/{step_id}/tasks/{task_id}",
                self.job_path(job_id)
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetTask to answer 200, got {status} with {task}"
        );
        task
    }
}


/// One row of the reconciliation table: the case, the `steps` its template declares, and
/// the name and task count of each declared step, in declared order.
type DeclaredCase = (&'static str, Value, Vec<(&'static str, i64)>);

#[tokio::test]
async fn the_services_own_reconciliation_is_recorded_on_the_steps_and_tasks_it_moves() {
    let fixture = Fixture::unscheduled("reconciled").await;

    // The rule: when the service moves a step's tasks to a run status, the step and every
    // task it moved record that update. The rows differ along the shape of the work the
    // update lands on — one step with one task, one step with several, and a job whose two
    // steps hold different numbers of tasks — so the tallies in the step's message are read
    // off more than one count.
    let cases: Vec<DeclaredCase> = vec![
        (
            "one step of one task",
            json!([bare_step("Render")]),
            vec![("Render", 1)],
        ),
        (
            "one step of three tasks",
            json!([frames_step("Frames", 3)]),
            vec![("Frames", 3)],
        ),
        (
            "two steps of different sizes",
            json!([bare_step("light"), frames_step("comp", 2)]),
            vec![("light", 1), ("comp", 2)],
        ),
    ];

    // Every job is created first: the reconciliation of each is owed by the clock from the
    // moment its create was answered, so the rows wait side by side rather than one after
    // another.
    let mut jobs = Vec::new();
    for (case, steps, _) in &cases {
        jobs.push(fixture.job(case, steps.clone()).await);
    }

    for ((case, _, declared), job_id) in cases.iter().zip(jobs.iter()) {
        let steps = fixture.steps_until(case, job_id, "UPDATE_SUCCEEDED").await;
        assert_eq!(
            steps.len(),
            declared.len(),
            "case {case:?}: expected one summary per declared step, got {steps:?}"
        );

        for (summary, (name, tasks)) in steps.iter().zip(declared.iter()) {
            assert_eq!(
                string_at(summary, "name"),
                *name,
                "case {case:?}: expected the declared steps in declared order, got {summary}"
            );
            // Nothing a fleet can run is associated with the queue, so the service moved
            // every one of the step's tasks to the status nothing can pick up, and the step
            // describes exactly that move.
            assert_eq!(
                summary.get("lifecycleStatusMessage").and_then(Value::as_str),
                Some(tasks_updated_message("NOT_COMPATIBLE", *tasks, 0).as_str()),
                "case {case:?}: expected the update's message on {name:?}, got {summary}"
            );
            assert_update_recorded(case, "the step", summary, SERVICE_PRINCIPAL);
            assert_eq!(
                summary.get("taskRunStatusCounts"),
                Some(&run_status_counts(&[("NOT_COMPATIBLE", *tasks)])),
                "case {case:?}: expected a zero-filled histogram over every task run \
                 status on {name:?}, got {summary}"
            );
            // The histogram is the step's own tasks: it counts every one of them and
            // nothing else.
            let counted: i64 = summary["taskRunStatusCounts"]
                .as_object()
                .map(|counts| counts.values().filter_map(Value::as_i64).sum())
                .unwrap_or_default();
            assert_eq!(
                counted, *tasks,
                "case {case:?}: expected the counts of {name:?} to sum to its task count, \
                 got {summary}"
            );

            // Every task the update moved records it too, and the single read of a task
            // agrees with its summary.
            let step_id = string_at(summary, "stepId");
            let listed = fixture.list_tasks(case, job_id, &step_id).await;
            assert_eq!(
                listed.len() as i64,
                *tasks,
                "case {case:?}: expected {tasks} tasks under {name:?}, got {listed:?}"
            );
            for task in &listed {
                assert_eq!(
                    task.get("runStatus").and_then(Value::as_str),
                    Some("NOT_COMPATIBLE"),
                    "case {case:?}: expected the reconciled run status on a task of \
                     {name:?}, got {task}"
                );
                assert_update_recorded(case, "the task", task, SERVICE_PRINCIPAL);
                let task_id = string_at(task, "taskId");
                let read = fixture.get_task(case, job_id, &step_id, &task_id).await;
                assert_eq!(
                    (
                        read.get("updatedAt").cloned(),
                        read.get("updatedBy").cloned(),
                        read.get("runStatus").cloned(),
                    ),
                    (
                        task.get("updatedAt").cloned(),
                        task.get("updatedBy").cloned(),
                        task.get("runStatus").cloned(),
                    ),
                    "case {case:?}: expected the read of {task_id} to agree with its \
                     summary, got {read} against {task}"
                );
            }
        }

        // Reporting the steps does not change what the next reader sees.
        let again = fixture.list_steps(case, job_id).await;
        assert_eq!(
            again, steps,
            "case {case:?}: a second ListSteps answered differently: {steps:?} then {again:?}"
        );
    }
}

#[tokio::test]
async fn an_update_a_call_asked_for_is_recorded_on_the_steps_it_lands_on() {
    let fixture = Fixture::scheduled("retargeted").await;

    // The rule: the principal recorded for an update is the one that asked for it, and the
    // tallies are what the update did. The rows differ along the status asked for — two a
    // waiting task can be moved to, and the status those tasks already carry, which moves
    // nothing and is counted as skipped.
    let cases: [(&str, &str, i64, i64); 3] = [
        ("suspended", "SUSPENDED", 2, 0),
        ("canceled", "CANCELED", 2, 0),
        ("already there", "READY", 0, 2),
    ];

    let mut jobs = Vec::new();
    for (case, _, _, _) in &cases {
        let job_id = fixture.job(case, json!([frames_step("Frames", 2)])).await;
        jobs.push(job_id);
    }
    // The update is worked through the tasks the job's creation settled, so each row waits
    // for that creation to converge before asking for a status.
    for ((case, target, _, _), job_id) in cases.iter().zip(jobs.iter()) {
        fixture.job_until(case, job_id, "CREATE_COMPLETE").await;
        let (status, body) = fixture
            .emulator
            .call(
                "PATCH",
                &fixture.job_path(job_id),
                Some(json!({"targetTaskRunStatus": target})),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateJob to answer 200, got {status} with {body}"
        );
    }

    for ((case, target, updated, skipped), job_id) in cases.iter().zip(jobs.iter()) {
        let steps = fixture.steps_until(case, job_id, "UPDATE_SUCCEEDED").await;
        let summary = steps
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected the declared step, got {steps:?}"));
        assert_eq!(
            summary.get("lifecycleStatusMessage").and_then(Value::as_str),
            Some(tasks_updated_message(target, *updated, *skipped).as_str()),
            "case {case:?}: expected the update's own tallies in the message, got {summary}"
        );
        // The call asked for the status, so the call's principal is what the step and the
        // tasks it moved name.
        assert_update_recorded(case, "the step", summary, &caller());
        let step_id = string_at(summary, "stepId");
        for task in &fixture.list_tasks(case, job_id, &step_id).await {
            assert_eq!(
                task.get("runStatus").and_then(Value::as_str),
                Some(*target),
                "case {case:?}: expected the asked-for run status on the task, got {task}"
            );
            if *updated > 0 {
                assert_update_recorded(case, "the task", task, &caller());
            } else {
                // The update moved nothing, so it changed no task and dated none: the row
                // the update skipped is the one the create left alone.
                assert!(
                    task.get("updatedAt").is_none() && task.get("updatedBy").is_none(),
                    "case {case:?}: expected a skipped task to carry no update, got {task}"
                );
            }
        }
    }
}

#[tokio::test]
async fn every_worker_reports_host_properties_and_only_its_own_read_reports_its_logs() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("worker host properties").await;
    let fleet_id = create_fleet_with_max(&emulator, &farm_id, "hosts", 8).await;

    // The rule: `hostProperties` is there to be read for every worker the service holds.
    // The rows differ along what the registration said about the host — nothing at all, a
    // name, one address family, and both with a name — so the empty structure is one row of
    // the same table as the filled ones.
    let cases: Vec<(&str, Value, Value)> = vec![
        ("no host properties at all", json!({}), json!({})),
        (
            "a host name only",
            json!({"hostProperties": {"hostName": "render-31"}}),
            json!({"hostName": "render-31"}),
        ),
        (
            "one address family only",
            json!({"hostProperties": {"ipAddresses": {"ipV4Addresses": ["10.0.0.31"]}}}),
            json!({"ipAddresses": {"ipV4Addresses": ["10.0.0.31"]}}),
        ),
        (
            "a name and both address families",
            json!({
                "hostProperties": {
                    "hostName": "render-32",
                    "ipAddresses": {
                        "ipV4Addresses": ["10.0.0.32"],
                        "ipV6Addresses": ["2001:0DB8:0000:0000:0000:0000:0000:0001"],
                    },
                },
            }),
            json!({
                "hostName": "render-32",
                "ipAddresses": {
                    "ipV4Addresses": ["10.0.0.32"],
                    "ipV6Addresses": ["2001:0DB8:0000:0000:0000:0000:0000:0001"],
                },
            }),
        ),
    ];

    let mut registered = Vec::new();
    for (case, request, _) in &cases {
        let (status, created) = emulator
            .post(&create_worker_path(&farm_id, &fleet_id), request.clone())
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateWorker to answer 200, got {status} with {created}"
        );
        registered.push(string_at(&created, "workerId"));
    }

    let (status, listed) = emulator.get(&create_worker_path(&farm_id, &fleet_id)).await;
    assert_eq!(
        status, 200,
        "expected ListWorkers to answer 200, got {status} with {listed}"
    );

    for ((case, _, expected), worker_id) in cases.iter().zip(registered.iter()) {
        let (status, read) = emulator
            .get(&get_worker_path(&farm_id, &fleet_id, worker_id))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetWorker to answer 200, got {status} with {read}"
        );
        assert_eq!(
            read.get("hostProperties"),
            Some(expected),
            "case {case:?}: expected the registered host, got {read}"
        );
        assert!(
            read.get("log").is_some(),
            "case {case:?}: expected the read of the one worker to name where it logs, got \
             {read}"
        );

        let summary = listed["workers"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a workers list in {listed}"))
            .iter()
            .find(|item| string_at(item, "workerId") == *worker_id)
            .unwrap_or_else(|| panic!("case {case:?}: expected {worker_id} in {listed}"));
        assert_eq!(
            summary.get("hostProperties"),
            Some(expected),
            "case {case:?}: expected the same host on the summary, got {summary}"
        );
        assert_eq!(
            summary.get("log"),
            None,
            "case {case:?}: expected no log configuration on the summary, got {summary}"
        );
    }
}
