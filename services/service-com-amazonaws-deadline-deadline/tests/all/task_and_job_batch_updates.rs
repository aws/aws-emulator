// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the updates addressed at a job's WORK: `UpdateTask`,
//! `BatchUpdateTask` and `BatchUpdateJob`.
//!
//! The rules under test:
//!
//! * `targetRunStatus` is the run status to move the named task to, so the task a call names
//!   carries it afterwards, dates the change and names the principal that made it, and the
//!   tasks the call did not name are untouched;
//! * a task driven to a status its run does not come back out of is ended: `endedAt` is
//!   stamped with the moment the change was made, and a task the update cannot move is
//!   skipped rather than refused;
//! * a batch update applies each item of its list and reports the items it could not apply
//!   individually, as one entry per failure naming the resource and the modeled error code —
//!   an item naming a resource this emulator does not hold is one such entry, and the other
//!   items of the same request are applied all the same;
//! * `UpdateStep`'s `targetTaskRunStatus` is the status to move the named STEP's tasks to, so
//!   every task of that step the update can move carries it, the step records what the update
//!   did to its tasks (its lifecycle, the three tallies in its message, and the stamp), and
//!   the step the call did not name is untouched;
//! * a step is reached only through its own job, queue and farm, so each missing level of
//!   that path is the modeled 404 naming that level and nothing is written;
//! * `BatchUpdateJob` is the batch version of `UpdateJob`: the values its items carry are
//!   persisted, and the job is worked through the update it was given — it reports
//!   `UPDATE_SUCCEEDED` once the service has applied it, with `updatedAt`/`updatedBy` set.
//!
//! The harness (`Emulator`) and the fleet helper are the ones the other suites drive the
//! service with, so these tests go through routing, deserialization, constraint validation,
//! the handler and serialization, exactly as the router does in production.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::farm_queue_job::{
    absent_id, assert_update_recorded, caller, error_code, string_at, tasks_updated_message,
    Emulator,
};
use crate::fleet::create_fleet;

/// How long a test waits for a condition the clock owes before it gives up.
///
/// Generous on purpose: every wait here polls for the CONDITION and returns as soon as it
/// holds, so this bounds only a run in which the emulator never gets there.
const CONDITION_DEADLINE: Duration = Duration::from_secs(90);

/// How long a poll loop waits between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// An Open Job Description job template whose steps are the named ones, each running the
/// number of tasks given for it.
fn template_of(name: &str, steps: &[(&str, i64)]) -> String {
    let steps: Vec<Value> = steps
        .iter()
        .map(|(step, frames)| {
            let range: Vec<i64> = (1..=*frames).collect();
            json!({
                "name": step,
                "parameterSpace": {
                    "taskParameterDefinitions": [
                        {"name": "Frame", "type": "INT", "range": range},
                    ],
                },
                "script": {"actions": {"onRun": {"command": "echo"}}},
            })
        })
        .collect();
    json!({
        "specificationVersion": "jobtemplate-2023-09",
        "name": name,
        "steps": steps,
    })
    .to_string()
}

/// A farm and a queue a fleet schedules the work of, so a created job settles on the run
/// status it was submitted with rather than on the one nothing can pick up.
struct Fixture {
    emulator: Emulator,
    farm_id: String,
    queue_id: String,
}

impl Fixture {
    async fn new(name: &str) -> Self {
        let emulator = Emulator::new();
        let farm_id = emulator.farm(name).await;
        let queue_id = emulator.queue(&farm_id, name).await;
        let fleet_id = create_fleet(&emulator, &farm_id, name).await;
        let (status, body) = emulator
            .call(
                "PUT",
                &format!("/2023-10-12/farms/{farm_id}/queue-fleet-associations"),
                Some(json!({"queueId": queue_id, "fleetId": fleet_id})),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateQueueFleetAssociation {name}: expected 200, got {status} with {body}"
        );
        Self {
            emulator,
            farm_id,
            queue_id,
        }
    }

    fn job_path(&self, job_id: &str) -> String {
        format!(
            "/2023-10-12/farms/{}/queues/{}/jobs/{job_id}",
            self.farm_id, self.queue_id
        )
    }

    /// Create a job of `frames` tasks in one step and return its id.
    async fn job(&self, name: &str, frames: i64, priority: i64) -> String {
        self.job_of(name, &[("Frames", frames)], priority).await
    }

    /// Create a job whose steps are the named ones and return its id.
    async fn job_of(&self, name: &str, steps: &[(&str, i64)], priority: i64) -> String {
        let (status, created) = self
            .emulator
            .post(
                &format!(
                    "/2023-10-12/farms/{}/queues/{}/jobs",
                    self.farm_id, self.queue_id
                ),
                json!({
                    "template": template_of(name, steps),
                    "templateType": "JSON",
                    "priority": priority,
                }),
            )
            .await;
        assert_eq!(
            status, 201,
            "CreateJob {name}: expected 201, got {status} with {created}"
        );
        string_at(&created, "jobId")
    }

    async fn read_job(&self, case: &str, job_id: &str) -> Value {
        let (status, job) = self.emulator.get(&self.job_path(job_id)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetJob to answer 200, got {status} with {job}"
        );
        job
    }

    /// Poll `GetJob` until `settled` holds for what it reports, and answer that report.
    ///
    /// The moves a job makes are owed by the clock, so this waits for the CONDITION rather
    /// than for a span: it looks again until the job is there or the deadline passes.
    async fn job_until(
        &self,
        case: &str,
        job_id: &str,
        wanted: &str,
        settled: impl Fn(&Value) -> bool,
    ) -> Value {
        let deadline = Instant::now() + CONDITION_DEADLINE;
        loop {
            let job = self.read_job(case, job_id).await;
            if settled(&job) {
                return job;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {wanted} within the deadline, last read {job}"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }

    /// The id of the job's FIRST step, once its creation has converged.
    async fn step_id(&self, case: &str, job_id: &str) -> String {
        let steps = self.list_steps(case, job_id).await;
        let step = steps
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected the declared step, got {steps:?}"));
        string_at(step, "stepId")
    }

    /// The summaries of the job's steps, in declared order, once its creation has converged.
    async fn list_steps(&self, case: &str, job_id: &str) -> Vec<Value> {
        self.job_until(case, job_id, "the created job to converge", |job| {
            job.get("lifecycleStatus").and_then(Value::as_str) == Some("CREATE_COMPLETE")
        })
        .await;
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

    /// `PATCH …/tasks/{taskId}` with the asked-for run status, from
    /// `smithy_query(query="operation", operation="UpdateTask")`.
    async fn update_task(
        &self,
        job_id: &str,
        step_id: &str,
        task_id: &str,
        target: &str,
    ) -> (u16, Value) {
        self.emulator
            .call(
                "PATCH",
                &format!(
                    "{}/steps/{step_id}/tasks/{task_id}",
                    self.job_path(job_id)
                ),
                Some(json!({"targetRunStatus": target})),
                None,
            )
            .await
    }

    /// `PATCH …/steps/{stepId}` with the asked-for task run status, from
    /// `smithy_query(query="operation", operation="UpdateStep")`.
    async fn update_step(&self, job_id: &str, step_id: &str, target: &str) -> (u16, Value) {
        self.emulator
            .call(
                "PATCH",
                &format!("{}/steps/{step_id}", self.job_path(job_id)),
                Some(json!({"targetTaskRunStatus": target})),
                None,
            )
            .await
    }

    /// `PATCH /2023-10-12/batch-update-task` with the items the request carries.
    async fn batch_update_task(&self, tasks: Value) -> (u16, Value) {
        self.emulator
            .call(
                "PATCH",
                "/2023-10-12/batch-update-task",
                Some(json!({"tasks": tasks})),
                None,
            )
            .await
    }

    /// `PATCH /2023-10-12/batch-update-job` with the items the request carries.
    async fn batch_update_job(&self, jobs: Value) -> (u16, Value) {
        self.emulator
            .call(
                "PATCH",
                "/2023-10-12/batch-update-job",
                Some(json!({"jobs": jobs})),
                None,
            )
            .await
    }
}

/// Assert that `document` dates an update and names the calling principal as its author.
///
/// The assertion itself is the one every suite of this target shares
/// ([`assert_update_recorded`]); here the principal is always the caller, because every
/// change these tests make is one a call asked for.
fn assert_stamped(case: &str, what: &str, document: &Value) {
    assert_update_recorded(case, what, document, &caller());
}

/// The entries of a batch update's `errors`, which is `@required` of the response.
fn errors_of(case: &str, body: &Value) -> Vec<Value> {
    body["errors"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected an errors list in {body}"))
        .clone()
}

#[tokio::test]
async fn update_task_moves_the_task_it_names_and_leaves_the_others_alone() {
    let fixture = Fixture::new("Task update farm").await;

    // The rule generalises over the run status asked for, so each row asks for another one:
    // the two statuses a waiting task can be held at, the three a run ends in, and the
    // status the task already carries, which moves nothing. Each row has a job of its own
    // with three tasks, and names the MIDDLE task, so a row also asserts that the tasks the
    // call did not name are untouched.
    let cases: [(&str, &str, bool); 6] = [
        ("suspended", "SUSPENDED", false),
        ("requeued", "PENDING", false),
        ("canceled", "CANCELED", true),
        ("failed", "FAILED", true),
        ("succeeded", "SUCCEEDED", true),
        ("already there", "READY", false),
    ];

    for (case, target, ends_the_run) in &cases {
        let job_id = fixture.job(case, 3, 50).await;
        let step_id = fixture.step_id(case, &job_id).await;
        let tasks = fixture.list_tasks(case, &job_id, &step_id).await;
        assert_eq!(
            tasks.len(),
            3,
            "case {case:?}: expected one task per declared frame, got {tasks:?}"
        );
        let named = string_at(&tasks[1], "taskId");

        let (status, body) = fixture
            .update_task(&job_id, &step_id, &named, target)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateTask to answer 200, got {status} with {body}"
        );

        let task = fixture.get_task(case, &job_id, &step_id, &named).await;
        assert_eq!(
            task.get("runStatus").and_then(Value::as_str),
            Some(*target),
            "case {case:?}: expected the asked-for run status on the named task, got {task}"
        );
        if *case == "already there" {
            // The task already carried the status, so the update moved nothing and the
            // task reports no change: it is skipped, not refused.
            assert!(
                task.get("updatedAt").is_none() && task.get("updatedBy").is_none(),
                "case {case:?}: expected a skipped task to record no update, got {task}"
            );
        } else {
            assert_stamped(case, "the task", &task);
        }
        // A task driven to a status its run does not come back out of has ended; one that
        // can still run has not.
        assert_eq!(
            task.get("endedAt").is_some(),
            *ends_the_run,
            "case {case:?}: expected endedAt only for a run that has ended, got {task}"
        );

        // The tasks the call did not name are exactly as the create left them, and the
        // listing agrees with the single read of the task that moved.
        let after = fixture.list_tasks(case, &job_id, &step_id).await;
        for (index, listed) in after.iter().enumerate() {
            if index == 1 {
                assert_eq!(
                    (
                        listed.get("runStatus").cloned(),
                        listed.get("updatedAt").cloned(),
                        listed.get("updatedBy").cloned(),
                    ),
                    (
                        task.get("runStatus").cloned(),
                        task.get("updatedAt").cloned(),
                        task.get("updatedBy").cloned(),
                    ),
                    "case {case:?}: expected the listing to agree with the read, got \
                     {listed} against {task}"
                );
                continue;
            }
            assert_eq!(
                listed.get("runStatus").and_then(Value::as_str),
                Some("READY"),
                "case {case:?}: expected task {index} to carry what the create settled it \
                 on, got {listed}"
            );
            assert!(
                listed.get("updatedAt").is_none() && listed.get("updatedBy").is_none(),
                "case {case:?}: expected task {index} to record no update, got {listed}"
            );
        }
    }
}

#[tokio::test]
async fn batch_update_task_applies_every_item_it_can_and_reports_the_rest() {
    let fixture = Fixture::new("Batch task farm").await;
    let case = "a batch over two jobs";
    let first = fixture.job("first", 2, 50).await;
    let second = fixture.job("second", 2, 50).await;
    let first_step = fixture.step_id(case, &first).await;
    let second_step = fixture.step_id(case, &second).await;
    let first_tasks = fixture.list_tasks(case, &first, &first_step).await;
    let second_tasks = fixture.list_tasks(case, &second, &second_step).await;
    let absent_task = format!("{}-7", absent_id("task", "0000000000000000000000000000000a"));

    let item = |job_id: &str, step_id: &str, task_id: &str, target: &str| {
        json!({
            "farmId": fixture.farm_id,
            "queueId": fixture.queue_id,
            "jobId": job_id,
            "stepId": step_id,
            "taskId": task_id,
            "targetRunStatus": target,
        })
    };

    // One request carrying items this emulator can apply and items it cannot: a task of each
    // job, a task id no step holds, and a job id no queue holds. Every item it can apply is
    // applied, and each one it cannot is one entry of `errors`.
    let (status, body) = fixture
        .batch_update_task(json!([
            item(
                &first,
                &first_step,
                &string_at(&first_tasks[0], "taskId"),
                "SUSPENDED",
            ),
            item(&first, &first_step, &absent_task, "SUSPENDED"),
            item(
                &second,
                &second_step,
                &string_at(&second_tasks[1], "taskId"),
                "CANCELED",
            ),
            item(
                &absent_id("job", "0000000000000000000000000000000b"),
                &second_step,
                &string_at(&second_tasks[0], "taskId"),
                "CANCELED",
            ),
        ]))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected BatchUpdateTask to answer 200, got {status} with {body}"
    );
    let errors = errors_of(case, &body);
    assert_eq!(
        errors.len(),
        2,
        "case {case:?}: expected one entry per item it could not apply, got {errors:?}"
    );
    for error in &errors {
        assert_eq!(
            error.get("code").and_then(Value::as_str),
            Some("ResourceNotFoundException"),
            "case {case:?}: expected the modeled code of the refusal, got {error}"
        );
        assert!(
            string_at(error, "message").contains("does not exist"),
            "case {case:?}: expected the refusal's own sentence, got {error}"
        );
        assert!(
            error.get("taskId").is_some() && error.get("jobId").is_some(),
            "case {case:?}: expected the entry to name the task it is about, got {error}"
        );
    }

    // The items the request could apply are applied, with the tasks they did not name left
    // where the create settled them.
    let moved = fixture.list_tasks(case, &first, &first_step).await;
    assert_eq!(
        moved[0].get("runStatus").and_then(Value::as_str),
        Some("SUSPENDED"),
        "case {case:?}: expected the asked-for status on the first job's task, got {moved:?}"
    );
    assert_stamped(case, "the first job's task", &moved[0]);
    assert_eq!(
        moved[1].get("runStatus").and_then(Value::as_str),
        Some("READY"),
        "case {case:?}: expected the unnamed task to be untouched, got {moved:?}"
    );
    let canceled = fixture.list_tasks(case, &second, &second_step).await;
    assert_eq!(
        canceled[1].get("runStatus").and_then(Value::as_str),
        Some("CANCELED"),
        "case {case:?}: expected the asked-for status on the second job's task, got \
         {canceled:?}"
    );
    assert!(
        canceled[1].get("endedAt").is_some(),
        "case {case:?}: expected the canceled task's run to have ended, got {canceled:?}"
    );
    assert_eq!(
        canceled[0].get("runStatus").and_then(Value::as_str),
        Some("READY"),
        "case {case:?}: expected the item its own entry refused to have moved nothing, got \
         {canceled:?}"
    );

    // A task the update cannot move is skipped rather than refused: asking a task for the
    // status it already carries moves nothing and is reported by nothing.
    let settled = canceled[1].clone();
    let task_id = string_at(&settled, "taskId");
    let case = "a task already at the asked-for status";
    let (status, body) = fixture
        .batch_update_task(json!([item(
            &second,
            &second_step,
            &task_id,
            "CANCELED",
        )]))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected BatchUpdateTask to answer 200, got {status} with {body}"
    );
    assert!(
        errors_of(case, &body).is_empty(),
        "case {case:?}: expected a skipped task to be reported by nothing, got {body}"
    );
    let again = fixture
        .get_task(case, &second, &second_step, &task_id)
        .await;
    assert_eq!(
        again, settled,
        "case {case:?}: expected the skipped task to stay exactly as it was, got {again}"
    );

    // A task whose run is over is re-queued by an update asking for a status it can run in,
    // and the end its last run recorded goes with it.
    let case = "a task whose run is over, re-queued";
    let (status, body) = fixture
        .batch_update_task(json!([item(&second, &second_step, &task_id, "READY")]))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected BatchUpdateTask to answer 200, got {status} with {body}"
    );
    assert!(
        errors_of(case, &body).is_empty(),
        "case {case:?}: expected the re-queued task to be reported by nothing, got {body}"
    );
    let requeued = fixture
        .get_task(case, &second, &second_step, &task_id)
        .await;
    assert_eq!(
        requeued.get("runStatus").and_then(Value::as_str),
        Some("READY"),
        "case {case:?}: expected the asked-for status, got {requeued}"
    );
    assert!(
        requeued.get("endedAt").is_none(),
        "case {case:?}: expected a task that can run again to carry no end, got {requeued}"
    );
    assert_stamped(case, "the re-queued task", &requeued);
}

#[tokio::test]
async fn batch_update_job_persists_its_items_and_is_worked_through_each_job() {
    let fixture = Fixture::new("Batch job farm").await;

    // The rows differ along the members one item carries and the values they move to: the
    // priority at both published ends of its modeled `range 0..100`, the job's own values,
    // and a run status for the service to work through the job's tasks.
    let cases: Vec<(&str, Value)> = vec![
        ("priority at the bottom of the range", json!({"priority": 0})),
        ("priority at the top of the range", json!({"priority": 100})),
        (
            "name and description",
            json!({"name": "Renamed by the batch", "description": "renamed by the batch"}),
        ),
        (
            "every stored value at once",
            json!({
                "name": "All at once",
                "description": "all at once",
                "priority": 70,
                "maxFailedTasksCount": 9,
                "maxRetriesPerTask": 4,
                "maxWorkerCount": -1,
            }),
        ),
        (
            "a run status to work the tasks to",
            json!({"targetTaskRunStatus": "SUSPENDED", "priority": 60}),
        ),
    ];

    let mut jobs = Vec::new();
    for (case, _) in &cases {
        let job_id = fixture.job(case, 2, 30).await;
        // The batch patches the job as it stands, so each row lets the create converge
        // first and asserts about the update rather than about the creation.
        fixture.step_id(case, &job_id).await;
        jobs.push(job_id);
    }

    let items: Vec<Value> = cases
        .iter()
        .zip(jobs.iter())
        .map(|((_, patch), job_id)| {
            let mut item = json!({
                "farmId": fixture.farm_id,
                "queueId": fixture.queue_id,
                "jobId": job_id,
            });
            if let (Some(item), Some(patch)) = (item.as_object_mut(), patch.as_object()) {
                for (member, value) in patch {
                    item.insert(member.clone(), value.clone());
                }
            }
            item
        })
        .collect();

    // One item names a job this emulator does not hold, so the batch reports that item and
    // applies every other one.
    let mut with_absent = items.clone();
    with_absent.push(json!({
        "farmId": fixture.farm_id,
        "queueId": fixture.queue_id,
        "jobId": absent_id("job", "0000000000000000000000000000000c"),
        "priority": 11,
    }));
    let (status, body) = fixture.batch_update_job(json!(with_absent)).await;
    assert_eq!(
        status, 200,
        "expected BatchUpdateJob to answer 200, got {status} with {body}"
    );
    let errors = errors_of("a batch with one absent job", &body);
    assert_eq!(
        errors.len(),
        1,
        "expected one entry for the item it could not apply, got {errors:?}"
    );
    assert_eq!(
        errors[0].get("code").and_then(Value::as_str),
        Some("ResourceNotFoundException"),
        "expected the modeled code of the refusal, got {:?}",
        errors[0]
    );

    for ((case, patch), job_id) in cases.iter().zip(jobs.iter()) {
        // The service works a batch update through the job, so the job reports it as in
        // progress until the move the clock owes it has come due.
        let job = fixture
            .job_until(case, job_id, "UPDATE_SUCCEEDED", |job| {
                job.get("lifecycleStatus").and_then(Value::as_str) == Some("UPDATE_SUCCEEDED")
            })
            .await;
        for member in [
            "name",
            "description",
            "priority",
            "maxFailedTasksCount",
            "maxRetriesPerTask",
            "maxWorkerCount",
        ] {
            if let Some(wanted) = patch.get(member) {
                assert_eq!(
                    job.get(member),
                    Some(wanted),
                    "case {case:?}: expected the batch's {member} to be persisted, got {job}"
                );
            }
        }
        // A member no item carried keeps what the create stored.
        if patch.get("priority").is_none() {
            assert_eq!(
                job.get("priority").and_then(Value::as_i64),
                Some(30),
                "case {case:?}: expected the created priority to survive, got {job}"
            );
        }
        assert_stamped(case, "the job", &job);
        // The job describes the change the update made to it.
        assert!(
            !string_at(&job, "lifecycleStatusMessage").is_empty(),
            "case {case:?}: expected the job to describe the update, got {job}"
        );
        if let Some(target) = patch.get("targetTaskRunStatus").and_then(Value::as_str) {
            // An item asking for a task run status is worked through the job's tasks, so
            // the job's own run status is what those tasks have settled to.
            assert_eq!(
                job.get("taskRunStatus").and_then(Value::as_str),
                Some(target),
                "case {case:?}: expected the job's run status to be the asked-for one, got \
                 {job}"
            );
        }
    }
}

#[tokio::test]
async fn update_step_moves_the_tasks_of_the_step_it_names_and_records_what_it_did() {
    let fixture = Fixture::new("Step update farm").await;

    // The rule generalises over the run status asked for, so each row asks for another value
    // of the modeled `StepTargetTaskRunStatus`, including the status the step's tasks already
    // carry (which moves nothing and is counted as skipped). Every row's job declares TWO
    // steps of different task counts and the update names the FIRST, so each row also asserts
    // that the step the call did not name is untouched and reads the tallies off more than one
    // count.
    let cases: [(&str, &str, i64, i64); 5] = [
        ("suspended", "SUSPENDED", 3, 0),
        ("requeued", "PENDING", 3, 0),
        ("canceled", "CANCELED", 3, 0),
        ("succeeded", "SUCCEEDED", 3, 0),
        ("already there", "READY", 0, 3),
    ];

    for (case, target, updated, skipped) in &cases {
        let job_id = fixture
            .job_of(case, &[("Render", 3), ("Comp", 1)], 50)
            .await;
        let steps = fixture.list_steps(case, &job_id).await;
        assert_eq!(
            steps.len(),
            2,
            "case {case:?}: expected one summary per declared step, got {steps:?}"
        );
        let named = string_at(&steps[0], "stepId");
        let other = string_at(&steps[1], "stepId");

        let (status, body) = fixture.update_step(&job_id, &named, target).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateStep to answer 200, got {status} with {body}"
        );

        // Every task of the named step the update could move carries the asked-for status and
        // records the change; the ones it could not are left exactly as the create settled
        // them.
        let moved = fixture.list_tasks(case, &job_id, &named).await;
        for task in &moved {
            assert_eq!(
                task.get("runStatus").and_then(Value::as_str),
                Some(if *updated > 0 { *target } else { "READY" }),
                "case {case:?}: expected the asked-for status on the step's task, got {task}"
            );
            if *updated > 0 {
                assert_stamped(case, "the moved task", task);
            } else {
                assert!(
                    task.get("updatedAt").is_none() && task.get("updatedBy").is_none(),
                    "case {case:?}: expected a skipped task to record no update, got {task}"
                );
            }
        }

        // The step itself records the update: it lands in UPDATE_SUCCEEDED, dates it, names
        // the principal that asked for it, and its message states the status asked for and
        // the three tallies of its own tasks.
        let after = fixture.list_steps(case, &job_id).await;
        let summary = &after[0];
        assert_eq!(
            (
                summary.get("lifecycleStatus").and_then(Value::as_str),
                summary.get("lifecycleStatusMessage").and_then(Value::as_str),
            ),
            (
                Some("UPDATE_SUCCEEDED"),
                Some(tasks_updated_message(target, *updated, *skipped).as_str()),
            ),
            "case {case:?}: expected the update's own tallies on the named step, got {summary}"
        );
        assert_stamped(case, "the named step", summary);

        // The step the call did not name holds its own tasks, so nothing of this update
        // reaches it.
        let untouched = &after[1];
        assert_eq!(
            untouched.get("lifecycleStatus").and_then(Value::as_str),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the unnamed step to be untouched, got {untouched}"
        );
        assert!(
            untouched.get("updatedAt").is_none() && untouched.get("updatedBy").is_none(),
            "case {case:?}: expected the unnamed step to record no update, got {untouched}"
        );
        for task in &fixture.list_tasks(case, &job_id, &other).await {
            assert_eq!(
                (
                    task.get("runStatus").and_then(Value::as_str),
                    task.get("updatedAt").cloned(),
                ),
                (Some("READY"), None),
                "case {case:?}: expected the unnamed step's task to be untouched, got {task}"
            );
        }
    }
}

#[tokio::test]
async fn update_step_reports_each_missing_level_of_the_path_as_that_level() {
    let fixture = Fixture::new("Missing step farm").await;
    let case = "the path levels";
    let job_id = fixture.job(case, 1, 50).await;
    let step_id = fixture.step_id(case, &job_id).await;
    let other_job = fixture.job("another job", 1, 50).await;
    let other_step = fixture.step_id(case, &other_job).await;

    let no_farm = absent_id("farm", "00000000000000000000000000000011");
    let no_queue = absent_id("queue", "00000000000000000000000000000012");
    let no_job = absent_id("job", "00000000000000000000000000000013");
    let no_step = absent_id("step", "00000000000000000000000000000014");

    // A step is reached only through its own job, queue and farm, so each level the path does
    // not hold is the modeled 404 naming THAT level. The last row is a step of another job of
    // the same queue: reached through a job that does not hold it, it is not found either.
    let cases: Vec<(&str, String, String, String, String, &str)> = vec![
        (
            "no such farm",
            no_farm.clone(),
            fixture.queue_id.clone(),
            job_id.clone(),
            step_id.clone(),
            "farm",
        ),
        (
            "no such queue",
            fixture.farm_id.clone(),
            no_queue,
            job_id.clone(),
            step_id.clone(),
            "queue",
        ),
        (
            "no such job",
            fixture.farm_id.clone(),
            fixture.queue_id.clone(),
            no_job,
            step_id.clone(),
            "job",
        ),
        (
            "no such step",
            fixture.farm_id.clone(),
            fixture.queue_id.clone(),
            job_id.clone(),
            no_step,
            "step",
        ),
        (
            "a step of another job",
            fixture.farm_id.clone(),
            fixture.queue_id.clone(),
            job_id.clone(),
            other_step,
            "step",
        ),
    ];

    for (row, farm, queue, job, step, resource_type) in &cases {
        let (status, body) = fixture
            .emulator
            .call(
                "PATCH",
                &format!(
                    "/2023-10-12/farms/{farm}/queues/{queue}/jobs/{job}/steps/{step}"
                ),
                Some(json!({"targetTaskRunStatus": "SUSPENDED"})),
                None,
            )
            .await;
        assert_eq!(
            (status, error_code(&body)),
            (404, "ResourceNotFoundException".to_string()),
            "case {row:?}: expected the modeled 404, got {status} with {body}"
        );
        assert_eq!(
            body.get("resourceType").and_then(Value::as_str),
            Some(*resource_type),
            "case {row:?}: expected the missing level to be named, got {body}"
        );
    }

    // None of those refusals touched the step the path does hold.
    for task in &fixture.list_tasks(case, &job_id, &step_id).await {
        assert_eq!(
            (
                task.get("runStatus").and_then(Value::as_str),
                task.get("updatedAt").cloned(),
            ),
            (Some("READY"), None),
            "expected the refused updates to have changed nothing, got {task}"
        );
    }
}
