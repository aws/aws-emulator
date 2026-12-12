// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what the SCHEDULER says about a worker, as opposed to what the
//! worker's own agent reports about itself.
//!
//! The rules under test:
//!
//! * `UpdatedWorkerStatus` is the three statuses an agent reports — `STARTED`, `STOPPING`,
//!   `STOPPED` — while `WorkerStatus` additionally spells `IDLE` and `RUNNING`: those two are
//!   the scheduler's own, so a worker carries them from the moment the scheduler has looked
//!   at it, which is its poll of the schedule. A polled worker is `RUNNING` while it holds an
//!   unfinished session action and `IDLE` when it holds none; a worker that has only reported
//!   itself started still carries `STARTED`, and a status the scheduler does not own is left
//!   exactly as the agent reported it;
//! * `UpdateWorker` answers with what the service hands a worker that is COMING UP — the
//!   destination its agent writes its logs to — and with an empty body for an update that
//!   only carries the worker's own properties or reports it winding down;
//! * a worker-facing call refused by the status the worker is in states, in the 409's
//!   `context`, both that status and the list of statuses the call WOULD have been accepted
//!   in, so a client learns which transition to drive the worker through before retrying;
//! * what a worker reports about the task it ran rolls up to the job: a job whose tasks have
//!   all reached an end state carries that run status with the run's start and end stamped.
//!
//! The harness (`Emulator`) and the farm, fleet, queue and worker helpers are the ones the
//! other suites drive the service with, so every call goes through routing, deserialization,
//! constraint validation, the handler and serialization, exactly as the router does in
//! production.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use service_com_amazonaws_deadline_deadline::state as deadline_state;

use crate::delete_worker::worker_in_status;
use crate::farm_queue_job::{error_code, string_at, Emulator};
use crate::fleet::create_fleet;
use crate::get_session_action::template;
use crate::service_made_updates::run_status_counts;
use crate::worker::{
    create_fleet_with_max, expected_worker_log, get_worker_path, started_worker,
    worker_capabilities,
};

/// How long a test waits for a condition the clock owes before it gives up.
///
/// Generous on purpose: every wait here polls for the CONDITION and returns as soon as it
/// holds, so this bounds only a run in which the emulator never gets there.
const CONDITION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop waits between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// One farm with one queue, one fleet whose work that queue is scheduled onto, and one
/// registered worker.
struct Scheduled {
    emulator: Emulator,
    farm_id: String,
    queue_id: String,
    fleet_id: String,
    worker_id: String,
}

impl Scheduled {
    /// Build the farm, queue, fleet and association, and register a worker that has reported
    /// itself STARTED: only a worker serving its fleet is answered by the worker-facing data
    /// plane.
    async fn new(name: &str) -> Self {
        let emulator = Emulator::new();
        let farm_id = emulator.farm(name).await;
        let queue_id = emulator.queue(&farm_id, name).await;
        let fleet_id = create_fleet(&emulator, &farm_id, name).await;
        let worker_id = started_worker(&emulator, &farm_id, &fleet_id).await;
        let scheduled = Self {
            emulator,
            farm_id,
            queue_id,
            fleet_id,
            worker_id,
        };
        scheduled.associate().await;
        scheduled
    }

    /// Put this fixture's queue's work on its fleet, which is what lets the scheduler hand
    /// the queue's jobs to the fleet's workers.
    async fn associate(&self) {
        let (status, body) = self
            .emulator
            .call(
                "PUT",
                &format!(
                    "/2023-10-12/farms/{}/queue-fleet-associations",
                    self.farm_id
                ),
                Some(json!({"queueId": self.queue_id, "fleetId": self.fleet_id})),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateQueueFleetAssociation: expected 200, got {status} with {body}"
        );
    }

    /// Create a job of this fixture's queue carrying `body`, and answer its id.
    async fn job(&self, body: Value) -> String {
        let (status, created) = self
            .emulator
            .post(
                &format!(
                    "/2023-10-12/farms/{}/queues/{}/jobs",
                    self.farm_id, self.queue_id
                ),
                body,
            )
            .await;
        assert_eq!(
            status, 201,
            "CreateJob: expected 201, got {status} with {created}"
        );
        string_at(&created, "jobId")
    }

    /// One `UpdateWorkerSchedule` carrying `reported`, whatever it answers.
    async fn poll(&self, reported: Map<String, Value>) -> (u16, Value) {
        let body = if reported.is_empty() {
            json!({})
        } else {
            json!({"updatedSessionActions": Value::Object(reported)})
        };
        self.emulator
            .call(
                "PATCH",
                &format!(
                    "/2023-10-12/farms/{}/fleets/{}/workers/{}/schedule",
                    self.farm_id, self.fleet_id, self.worker_id
                ),
                Some(body),
                None,
            )
            .await
    }

    /// One `UpdateWorkerSchedule` carrying `reported`, which must be served.
    async fn poll_ok(&self, case: &str, reported: Map<String, Value>) -> Value {
        let (status, answer) = self.poll(reported).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateWorkerSchedule to answer 200, got {status} with \
             {answer}"
        );
        answer
    }

    /// `GetWorker` for this fixture's worker, which must succeed.
    async fn read_worker(&self, case: &str) -> Value {
        let (status, worker) = self
            .emulator
            .get(&get_worker_path(&self.farm_id, &self.fleet_id, &self.worker_id))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetWorker to answer 200, got {status} with {worker}"
        );
        worker
    }

    /// The status this fixture's worker is reported in by `GetWorker` and by `ListWorkers`,
    /// which must agree: one stored status, whichever reader reports it.
    async fn status(&self, case: &str) -> String {
        let read = string_at(&self.read_worker(case).await, "status");
        let (status, listed) = self
            .emulator
            .get(&format!(
                "/2023-10-12/farms/{}/fleets/{}/workers",
                self.farm_id, self.fleet_id
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListWorkers to answer 200, got {status} with {listed}"
        );
        let summaries = listed
            .get("workers")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected a workers list in {listed}"));
        let listed_status = summaries
            .iter()
            .find(|summary| string_at(summary, "workerId") == self.worker_id)
            .map(|summary| string_at(summary, "status"))
            .unwrap_or_else(|| panic!("case {case:?}: expected this worker in {listed}"));
        assert_eq!(
            listed_status, read,
            "case {case:?}: expected the listing and the read to report one status"
        );
        read
    }

    /// Poll the schedule until it hands the worker at least one action, and answer the ids of
    /// the actions it holds with the definition member each one carries.
    async fn handed_until(&self, case: &str) -> Vec<(String, String)> {
        let deadline = Instant::now() + CONDITION_DEADLINE;
        loop {
            let answer = self.poll_ok(case, Map::new()).await;
            let handed = handed_actions(&answer);
            if !handed.is_empty() {
                return handed;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the schedule to hand the worker an action, last read \
                 {answer}"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }

    /// `GetJob` for `job_id`, polled until its `taskRunStatus` is `wanted`.
    async fn job_until(&self, case: &str, job_id: &str, wanted: &str) -> Value {
        let deadline = Instant::now() + CONDITION_DEADLINE;
        loop {
            let (status, job) = self
                .emulator
                .get(&format!(
                    "/2023-10-12/farms/{}/queues/{}/jobs/{job_id}",
                    self.farm_id, self.queue_id
                ))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetJob to answer 200, got {status} with {job}"
            );
            if job.get("taskRunStatus").and_then(Value::as_str) == Some(wanted) {
                return job;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the job to reach taskRunStatus {wanted:?}, last read \
                 {job}"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }
}

/// Every action an `UpdateWorkerSchedule` answer assigned, as `(id, definition member)`.
fn handed_actions(answer: &Value) -> Vec<(String, String)> {
    let Some(sessions) = answer.get("assignedSessions").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut handed = Vec::new();
    for session in sessions.values() {
        let actions = session
            .get("sessionActions")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("expected sessionActions in {session}"));
        for action in actions {
            let kind = action
                .get("definition")
                .and_then(Value::as_object)
                .and_then(|members| members.keys().next().cloned())
                .unwrap_or_else(|| panic!("expected a definition member in {action}"));
            handed.push((string_at(action, "sessionActionId"), kind));
        }
    }
    handed
}

/// Report `entry` for every action the worker holds, and answer the schedule it then holds.
async fn report_each(scheduled: &Scheduled, case: &str, handed: &[(String, String)], entry: Value) {
    let mut reported = Map::new();
    for (session_action_id, _) in handed {
        reported.insert(session_action_id.clone(), entry.clone());
    }
    scheduled.poll_ok(case, reported).await;
}

#[tokio::test]
async fn a_polled_worker_carries_what_the_scheduler_holds_it_on() {
    // The rule: `IDLE` and `RUNNING` are the SCHEDULER's own `WorkerStatus` values, decided
    // when the worker polls its schedule — `RUNNING` while it holds an unfinished action,
    // `IDLE` when it holds none — while a worker that has only reported itself STARTED
    // carries what it reported.
    let case = "the scheduler's own account of its worker";
    let scheduled = Scheduled::new("settled").await;

    // Before any poll: the agent's own report is what the worker carries, which is what a
    // reader of a started worker that has never asked for work sees.
    assert_eq!(
        scheduled.status(case).await,
        "STARTED",
        "case {case:?}: expected a started worker that has not polled to carry its own report"
    );
    let started = scheduled.read_worker(case).await;

    // A poll with nothing to hand out: the scheduler holds no work on the worker, so it is
    // IDLE — and the settle is the scheduler's own account of the worker rather than an
    // update of it, so the worker is not re-dated and still names the caller that last
    // changed it.
    scheduled.poll_ok(case, Map::new()).await;
    assert_eq!(
        scheduled.status(case).await,
        "IDLE",
        "case {case:?}: expected a polled worker with no work to be IDLE"
    );
    let idle = scheduled.read_worker(case).await;
    assert_eq!(
        (idle.get("updatedAt"), idle.get("updatedBy")),
        (started.get("updatedAt"), started.get("updatedBy")),
        "case {case:?}: expected the poll to leave the worker's own update alone, got {idle}"
    );

    // A job of the associated queue: the poll that hands its task over leaves the worker
    // RUNNING, and the poll after the worker has reported every action finished leaves it
    // IDLE again.
    let job_id = scheduled
        .job(json!({
            "template": template("Settled", 1),
            "templateType": "JSON",
            "priority": 50,
        }))
        .await;
    let mut handed = scheduled.handed_until(case).await;
    assert_eq!(
        scheduled.status(case).await,
        "RUNNING",
        "case {case:?}: expected a worker holding an action to be RUNNING"
    );
    let deadline = Instant::now() + CONDITION_DEADLINE;
    while !handed.is_empty() {
        report_each(
            &scheduled,
            case,
            &handed,
            json!({"completedStatus": "SUCCEEDED", "processExitCode": 0}),
        )
        .await;
        handed = handed_actions(&scheduled.poll_ok(case, Map::new()).await);
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the worker to run out of work"
        );
    }
    assert_eq!(
        scheduled.status(case).await,
        "IDLE",
        "case {case:?}: expected the worker whose work is done to be IDLE again"
    );
    // The work really was done: the job its one task belonged to has succeeded.
    scheduled.job_until(case, &job_id, "SUCCEEDED").await;
}

#[tokio::test]
async fn a_poll_leaves_a_status_the_scheduler_does_not_own_alone() {
    // The rule, the other way round: only the statuses the scheduler holds work in are
    // settled by a poll. The rows differ along the status the worker is in: the one it is
    // winding down in and the one the fleet found it unable to run the work in are served
    // (both are statuses a worker's data plane answers in) and neither is the scheduler's to
    // decide.
    let scheduled = Scheduled::new("left-alone").await;
    for current in ["STOPPING", "NOT_COMPATIBLE"] {
        let case = format!("a poll of a {current} worker");
        let worker_id = worker_in_status(
            &scheduled.emulator,
            &scheduled.farm_id,
            &scheduled.fleet_id,
            current,
        )
        .await;
        let (status, answer) = scheduled
            .emulator
            .call(
                "PATCH",
                &format!(
                    "/2023-10-12/farms/{}/fleets/{}/workers/{worker_id}/schedule",
                    scheduled.farm_id, scheduled.fleet_id
                ),
                Some(json!({})),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the poll to be served, got {status} with {answer}"
        );
        let (status, worker) = scheduled
            .emulator
            .get(&get_worker_path(
                &scheduled.farm_id,
                &scheduled.fleet_id,
                &worker_id,
            ))
            .await;
        assert_eq!(
            (status, string_at(&worker, "status")),
            (200, current.to_string()),
            "case {case:?}: expected the poll to leave the status alone, got {worker}"
        );
    }
}

#[tokio::test]
async fn update_worker_answers_the_log_only_on_the_report_that_brings_the_worker_up() {
    // The rule: the destination a worker's agent writes its logs to is what the service hands
    // a worker that is COMING UP, so only the report that brings it up is answered with it;
    // every other accepted update carries the worker's own properties or reports it winding
    // down and is answered with an empty body. The rows differ along what the update carries
    // — host properties, capabilities, each status an agent reports — and the ones that carry
    // no status span the members `UpdateWorker` takes beside it.
    let emulator = Emulator::new();
    let farm_id = emulator.farm("log on bring-up").await;
    let fleet_id = create_fleet_with_max(&emulator, &farm_id, "bringing up", 16).await;
    let worker_id = {
        let (status, created) = emulator
            .post(
                &format!("/2023-10-12/farms/{farm_id}/fleets/{fleet_id}/workers"),
                json!({}),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateWorker: expected 200, got {status} with {created}"
        );
        string_at(&created, "workerId")
    };

    // (case, the update's body, whether it is the report that brings the worker up). The
    // bring-up report comes first, because the stop reports are only accepted from a worker
    // that has started.
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "the report that brings the worker up",
            json!({"status": "STARTED", "capabilities": worker_capabilities()}),
            true,
        ),
        (
            "an update of the host's properties alone",
            json!({"hostProperties": {"hostName": "render-7"}}),
            false,
        ),
        (
            "an update of what the host can run alone",
            json!({"capabilities": worker_capabilities()}),
            false,
        ),
        (
            "an update carrying both of the worker's own properties",
            json!({
                "hostProperties": {"ipAddresses": {"ipV4Addresses": ["10.0.0.7"]}},
                "capabilities": worker_capabilities(),
            }),
            false,
        ),
        (
            "the report that the worker is winding down",
            json!({"status": "STOPPING"}),
            false,
        ),
        (
            "the report that the worker has stopped",
            json!({"status": "STOPPED"}),
            false,
        ),
    ];

    for (case, body, brings_up) in rows {
        let (status, answered) = emulator
            .call(
                "PATCH",
                &get_worker_path(&farm_id, &fleet_id, &worker_id),
                Some(body),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the update to be accepted, got {status} with {answered}"
        );
        if brings_up {
            assert_eq!(
                answered,
                json!({"log": expected_worker_log(&farm_id, &fleet_id, &worker_id)}),
                "case {case:?}: expected the bring-up report to be answered with the worker's \
                 log destination, got {answered}"
            );
        } else {
            assert_eq!(
                answered,
                json!({}),
                "case {case:?}: expected an empty body, got {answered}"
            );
        }
    }
}

/// The `context` a worker's status conflict states, as a comparable value: the status the
/// worker is in and the statuses the call would have been accepted in.
fn expected_context(status: &str, valid_statuses: &[&str]) -> Value {
    json!({"status": status, "validStatuses": valid_statuses})
}

#[tokio::test]
async fn a_worker_status_conflict_states_the_statuses_the_call_accepts() {
    // The rule: a call refused by the status its worker is in states, beside the sentence,
    // both that status and the LIST of statuses the call IS valid in — the very list the call
    // was decided on, so a client reads which transition to drive the worker through. The
    // rows differ along the operation refused, along the status the worker is in, and along
    // which of the service's two valid-status lists that operation decides on; the lists come
    // from the one place the handlers read them, so no row can pin a list this emulator does
    // not act on.
    let emulator = Emulator::new();
    let farm_id = emulator.farm("conflict context").await;
    let fleet_id = create_fleet_with_max(&emulator, &farm_id, "conflicted", 32).await;
    let working = deadline_state::WORKER_WORKING_STATUSES;
    let startable = deadline_state::WORKER_STARTABLE_STATUSES;
    let unknown_job = format!("job-{}", "0".repeat(32));

    // (case, the status to arrange the worker in, the call, and the list it decides on).
    let rows: Vec<(&str, &str, &str, &[&str])> = vec![
        (
            "a schedule polled by a worker that has not started",
            "CREATED",
            "UpdateWorkerSchedule",
            working,
        ),
        (
            "a schedule polled by a worker that has stopped",
            "STOPPED",
            "UpdateWorkerSchedule",
            working,
        ),
        (
            "a job entity read by a worker that has not started",
            "CREATED",
            "BatchGetJobEntity",
            working,
        ),
        (
            "a job entity read by a worker out of contact",
            "NOT_RESPONDING",
            "BatchGetJobEntity",
            working,
        ),
        (
            "a stop report from a worker that has not started",
            "CREATED",
            "StopReport",
            working,
        ),
        (
            "a start report from a worker that is winding down",
            "STOPPING",
            "StartReport",
            startable,
        ),
        (
            "a start report from a worker found unable to run the work",
            "NOT_COMPATIBLE",
            "StartReport",
            startable,
        ),
    ];

    for (case, current, operation, valid) in rows {
        let worker_id = worker_in_status(&emulator, &farm_id, &fleet_id, current).await;
        let (method, path, body) = match operation {
            "UpdateWorkerSchedule" => (
                "PATCH",
                format!(
                    "/2023-10-12/farms/{farm_id}/fleets/{fleet_id}/workers/{worker_id}/schedule"
                ),
                json!({}),
            ),
            "BatchGetJobEntity" => (
                "POST",
                format!(
                    "/2023-10-12/farms/{farm_id}/fleets/{fleet_id}/workers/{worker_id}/batchGetJobEntity"
                ),
                json!({"identifiers": [{"jobDetails": {"jobId": unknown_job}}]}),
            ),
            "StartReport" => (
                "PATCH",
                get_worker_path(&farm_id, &fleet_id, &worker_id),
                json!({"status": "STARTED", "capabilities": worker_capabilities()}),
            ),
            _ => (
                "PATCH",
                get_worker_path(&farm_id, &fleet_id, &worker_id),
                json!({"status": "STOPPING"}),
            ),
        };
        let (status, body) = emulator.call(method, &path, Some(body), None).await;
        assert_eq!(
            (status, error_code(&body)),
            (409, "ConflictException".to_string()),
            "case {case:?}: expected the status conflict, got {status} with {body}"
        );
        assert_eq!(
            body.get("context"),
            Some(&expected_context(current, valid)),
            "case {case:?}: expected the conflict to state the status and the accepted \
             statuses, got {body}"
        );
        // The list is a list: a client reads the statuses as values rather than parsing them
        // out of one string.
        assert_eq!(
            body.get("context")
                .and_then(|context| context.get("validStatuses"))
                .and_then(Value::as_array)
                .map(|statuses| statuses.len()),
            Some(valid.len()),
            "case {case:?}: expected validStatuses to carry one entry per accepted status, \
             got {body}"
        );
    }
}

#[tokio::test]
async fn a_job_whose_run_has_begun_carries_when_it_started() {
    // The rule: a job reports `RUNNING` from the moment the scheduler places one of its
    // tasks on a worker, and a job that reports a run status its run has reached carries when
    // that run started — a job still waiting for a worker carries none. The two rows are
    // those two points, read before the worker has reported anything about the work it holds.
    let case = "a run that has begun";
    let scheduled = Scheduled::new("begun").await;
    let job_id = scheduled
        .job(json!({
            "template": template("Begun", 1),
            "templateType": "JSON",
            "priority": 50,
        }))
        .await;

    // Waiting for a worker: the run has not begun, so there is nothing to date.
    let waiting = scheduled.job_until(case, &job_id, "READY").await;
    assert_eq!(
        waiting.get("startedAt"),
        None,
        "case {case:?}: expected a job still waiting for a worker to carry no start, got \
         {waiting}"
    );

    // Handed to a worker: the job is RUNNING, so the run began, whether or not the worker has
    // reported anything about it yet.
    let handed = scheduled.handed_until(case).await;
    assert!(
        handed.iter().any(|(_, kind)| kind == "taskRun"),
        "case {case:?}: expected a task-run action to be handed over, got {handed:?}"
    );
    let running = scheduled.job_until(case, &job_id, "RUNNING").await;
    assert!(
        running.get("startedAt").and_then(Value::as_str).is_some(),
        "case {case:?}: expected the job whose task a worker holds to carry when its run \
         started, got {running}"
    );
    assert_eq!(
        running.get("endedAt"),
        None,
        "case {case:?}: expected a running job to carry no end, got {running}"
    );
}

#[tokio::test]
async fn the_run_a_worker_reported_rolls_up_to_its_job() {
    // The rule: what a worker reports about the task it ran settles the job's own run status,
    // and a job whose run has begun carries when it started, a job whose tasks have all
    // reached an end state when it ended. The rows differ along what the worker reported —
    // progress on a task still running, and each end state a single run reaches — and the job
    // allows no retry, so one report decides the run.
    let rows: Vec<(&str, Value, &str, bool)> = vec![
        (
            "progress on a task still running",
            json!({"updatedAt": "2026-01-01T00:00:00Z", "progressPercent": 40.0}),
            "RUNNING",
            false,
        ),
        (
            "a task its worker ran successfully",
            json!({"completedStatus": "SUCCEEDED", "processExitCode": 0}),
            "SUCCEEDED",
            true,
        ),
        (
            "a task whose run failed",
            json!({"completedStatus": "FAILED", "processExitCode": 137}),
            "FAILED",
            true,
        ),
        (
            "a task whose run was cancelled",
            json!({"completedStatus": "CANCELED"}),
            "CANCELED",
            true,
        ),
    ];

    for (case, entry, wanted, ended) in rows {
        let scheduled = Scheduled::new("rolled-up").await;
        let job_id = scheduled
            .job(json!({
                "template": template("RolledUp", 1),
                "templateType": "JSON",
                "priority": 50,
                "maxRetriesPerTask": 0,
            }))
            .await;
        let handed = scheduled.handed_until(case).await;
        let task_run = handed
            .iter()
            .find(|(_, kind)| kind == "taskRun")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected a task-run action in {handed:?}"));
        report_each(&scheduled, case, &[task_run], entry).await;

        let job = scheduled.job_until(case, &job_id, wanted).await;
        assert_eq!(
            job.get("taskRunStatusCounts"),
            Some(&run_status_counts(&[(wanted, 1)])),
            "case {case:?}: expected the job's one task to be counted under {wanted}, got {job}"
        );
        assert!(
            job.get("startedAt").and_then(Value::as_str).is_some(),
            "case {case:?}: expected the job to carry when its run started, got {job}"
        );
        assert_eq!(
            job.get("endedAt").and_then(Value::as_str).is_some(),
            ended,
            "case {case:?}: expected when the run ended only once every task had, got {job}"
        );
        // Two reads agree: the roll-up is stored, not recomputed differently per read.
        let again = scheduled.job_until(case, &job_id, wanted).await;
        let members: BTreeMap<&str, Option<&Value>> = ["taskRunStatus", "startedAt", "endedAt"]
            .into_iter()
            .map(|member| (member, again.get(member)))
            .collect();
        let before: BTreeMap<&str, Option<&Value>> = ["taskRunStatus", "startedAt", "endedAt"]
            .into_iter()
            .map(|member| (member, job.get(member)))
            .collect();
        assert_eq!(
            members, before,
            "case {case:?}: expected two reads of the job to agree, got {again}"
        );
    }
}
