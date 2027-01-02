// SPDX-License-Identifier: CC0-1.0

//! The runs an experiment holds, the projection of the experiment that is READ off them, and
//! the state rules a write to a configured experiment is judged by.
//!
//! It lives beside the experiment record because a run belongs to one experiment: "Deletes an
//! experiment and its runs" (`DeleteExperiment`) makes the runs part of that record, and
//! every member of `ExperimentDetails` that counts or summarises runs — `runCount`,
//! `targetRunCount`, `latestRun` — is a reading of the runs the record holds rather than a
//! number anyone stores. Holding them here is what makes those members move as runs are
//! created and ended, and what lets a write to the experiment be judged against the runs in
//! flight.

use crate::ops::types::{
    ControlSource, ExperimentEvaluator, ExperimentProducer, ExperimentRunDataset,
    ExperimentRunDetails, ExperimentRunSummary, ExperimentRule, TargetConfig, VerdictCheck,
};

use super::StoredExperiment;

/// `ExperimentRunStatus`'s value for a run that is still open — the status a reported run
/// carries while its producer is still writing results to it.
pub const RUN_STATUS_RUNNING: &str = "RUNNING";

/// `ExperimentRunStatus`'s value for a run that has been asked to stop and has not finished
/// doing so.
pub const RUN_STATUS_STOPPING: &str = "STOPPING";

/// `ExperimentRunStatus`'s value for a run that ended normally.
pub const RUN_STATUS_COMPLETED: &str = "COMPLETED";

/// `ExperimentRunStatus`'s value for a run that ended without finishing, whose
/// `statusReason` says why ("Why the run did not finish. Present when status is
/// DID_NOT_FINISH").
pub const RUN_STATUS_DID_NOT_FINISH: &str = "DID_NOT_FINISH";

/// `RunRole`'s value for a run of the experiment's own target — "The role of the run: TARGET,
/// or CONTROL for a live control run".
pub const RUN_ROLE_TARGET: &str = "TARGET";

/// `RunRole`'s value for a live control run, which `targetRunCount` leaves out ("The number
/// of runs of the experiment, excluding live control runs").
pub const RUN_ROLE_CONTROL: &str = "CONTROL";

/// The whole text a refusal of a write to an experiment with a run in flight carries.
///
/// Recorded behavior, verbatim: wholly FIXED text — the `EXPERIMENT_HAS_ACTIVE_RUNS` error
/// code, which statuses count as in flight, and what the caller has to do first. Nothing of
/// the request appears in it, so every such refusal reads the same way. One sentence for the
/// class, reached by every operation that writes a configured experiment, so a caller reads
/// the same rule whichever write it attempted.
pub const EXPERIMENT_HAS_ACTIVE_RUNS: &str = "EXPERIMENT_HAS_ACTIVE_RUNS: the experiment has \
     a run that is RUNNING or STOPPING. Stop its runs first";

/// How a `ConflictException` and a `ResourceNotFoundException` of this service name the RUN
/// kind in their `resourceType`, which the model calls "Not always present" — the kind as this
/// service's own surface places it, one run of an experiment, like the other kinds of this
/// service ([`super::EXPERIMENT_RESOURCE_TYPE`]).
pub const EXPERIMENT_RUN_RESOURCE_TYPE: &str = "Experiment run";

/// The whole text a delete of a run that has not ended carries.
///
/// `DeleteExperimentRun`: "Fails with a ConflictException (RUN_ACTIVE) while the run is RUNNING
/// or STOPPING; stop or complete it first." FIXED text: the error code, which statuses it
/// holds for, and what the caller has to do first and then retry, with nothing of the request
/// in it.
pub const RUN_ACTIVE: &str = "RUN_ACTIVE: the run is RUNNING or STOPPING. Stop or complete it \
     first, then delete it";

/// The whole text a delete of a live control run another run still needs carries.
///
/// `DeleteExperimentRun`: "Also fails with RUN_REFERENCED for a live control run while its
/// target run exists, and for the control of a RUNNING or STOPPING run." FIXED text, for the
/// same reason [`RUN_ACTIVE`] is.
pub const RUN_REFERENCED: &str = "RUN_REFERENCED: the run is the live control of a run that \
     still exists. Delete that run first";

/// The text a refusal of a `baselineRunId` that names no run of the experiment carries.
///
/// Recorded behavior: the `BASELINE_RUN_NOT_FOUND` error code and the member that was wrong,
/// then the run id the request named, then the reason it was refused — the run id is the only
/// variable, taken from the request.
pub fn baseline_run_not_found_message(run_id: &str) -> String {
    format!(
        "BASELINE_RUN_NOT_FOUND: baselineRunId names {run_id}, which is not a run of this \
         experiment"
    )
}

/// The text a refusal of a `baselineRunId` that names a run of the experiment which has not
/// COMPLETED carries.
///
/// Recorded behavior: the `BASELINE_RUN_NOT_COMPLETED` error code, the member that was wrong,
/// the run id the request named — the only variable — and the requirement that run did not meet
/// ("The run must be a COMPLETED target run of this experiment"). A run the experiment HOLDS is
/// not one it cannot find, so the refusal states the state the named run is in rather than
/// denying that it exists.
pub fn baseline_run_not_completed_message(run_id: &str) -> String {
    format!(
        "BASELINE_RUN_NOT_COMPLETED: baselineRunId names {run_id}, which is not COMPLETED; only \
         a COMPLETED run can be the baseline"
    )
}

/// The text a refusal of a `baselineRunId` that names a LIVE CONTROL run of the experiment
/// carries.
///
/// `UpdateExperimentInput$baselineRunId`: "A live control's run is rejected whether or not it
/// has ended" — the run exists and may well have COMPLETED, so neither of the refusals above
/// states why it was refused; what is wrong with it is its ROLE, which is what this one states.
/// The run id is the only variable, taken from the request.
pub fn baseline_run_not_target_message(run_id: &str) -> String {
    format!(
        "BASELINE_RUN_NOT_TARGET: baselineRunId names {run_id}, which is a live control run; \
         only a target run of this experiment can be the baseline"
    )
}

/// One run of an experiment as it is stored.
///
/// The model declares one `ExperimentRunSummary` for what a listing of an experiment's runs
/// and the experiment's own `latestRun` report, so the record holds that projection once and
/// every reader of a run reports it off the record rather than recomputing one — the same way
/// [`StoredExperiment`] holds `ExperimentDetails`' members.
#[derive(Debug, Clone)]
pub struct StoredExperimentRun {
    /// Creation order within the experiment, so runs created in the same second still have
    /// the order they were created in.
    pub seq: u64,
    /// When the run STARTED, which is what "the most recently started run"
    /// (`ExperimentDetails$latestRun`) is decided by: for a reported run "the declared
    /// run.startedAt, or createdAt if none was declared"
    /// (`ExperimentRunDetails$startedAt`).
    pub started_at: ::aws_smithy_types::DateTime,
    /// The run as every read of it answers.
    pub summary: ExperimentRunSummary,
    /// The half of the run only the run operations read: the definition it was created
    /// from, the cases reported into it, and what the service computed when it ended.
    pub detail: ReportedRun,
}

/// A reported run's own half of the record: what the creating call declared, what has been
/// reported into it since, and what the service computed when it ended.
///
/// It sits beside [`StoredExperimentRun::summary`] rather than inside it because the summary
/// is the projection EVERY reader of an experiment takes (`latestRun`, `ListExperimentRuns`),
/// while these members are read only by the run operations themselves — `GetExperimentRun`'s
/// `ExperimentRunDetails` and the records a completed run writes to its log stream. Every
/// member has a `Default`, so a run seeded without a definition carries the empty one rather
/// than a fabricated one.
#[derive(Debug, Clone, Default)]
pub struct ReportedRun {
    /// `ExperimentRunDetails$producer` — "The producer that reports the run. Reported runs
    /// only", as the creating call declared it.
    pub producer: Option<ExperimentProducer>,
    /// `ExperimentRunDetails$rule` — the rule the run is checked against, "as given … to the
    /// creating PutExperimentRunResults call". Absent when the run has no rule.
    pub rule: Option<ExperimentRule>,
    /// `ExperimentRunDetails$control` — "What the run is compared against, as given".
    pub control: Option<ControlSource>,
    /// `ExperimentRunDetails$evaluators` — "The evaluators the run is scored with, as given …
    /// to the creating PutExperimentRunResults call".
    pub evaluators: Vec<ExperimentEvaluator>,
    /// `ExperimentRunDetails$target` — "The version of the experiment's target that the run
    /// tested, as given when the run was started or created". Absent when the creating call
    /// named none, in which case the run tested the experiment's own target, which is what
    /// the projection reports.
    pub target: Option<TargetConfig>,
    /// `ExperimentRunDetails$dataset` — "The dataset the run tested", as the creating call
    /// declared it.
    pub dataset: Option<ExperimentRunDataset>,
    /// `ExperimentRunDetails$producerPrincipal` — "The IAM principal that started the run,
    /// without the session name", read from the credential the creating call presented.
    pub producer_principal: String,
    /// `ExperimentRunDetails$statusDetail` — "Additional detail about the status: the
    /// StopExperimentRun detail".
    pub status_detail: Option<String>,
    /// `ExperimentRunDetails$targetRunId` — "For a CONTROL run, the ID of the run it is the
    /// control for".
    pub target_run_id: Option<String>,
    /// Every case reported into the run, in the order it was reported. The run's case
    /// summary, its evaluator metrics and the case records it writes are all READ off these,
    /// so nothing about a case is remembered twice.
    pub cases: Vec<StoredCase>,
    /// `ExperimentRunDetails$caseRecordsWritten` — "The number of case records written,
    /// across every attempt and revision", counted as the records go into the log stream.
    pub case_records_written: i32,
    /// `ExperimentRunDetails$checks` — "The result of checking each of the rule's gates", as
    /// they read when the run ENDED. Held rather than recomputed because a check against a
    /// control is a reading of that control at the moment the run ended; a run still open
    /// reports the reading its gates take right now.
    pub checks: Vec<VerdictCheck>,
    /// `ExperimentRunDetails$updatedAt` — "The time when the run was last updated". Absent
    /// only for a run nothing has written since it was created, which reports its creation
    /// instant.
    pub updated_at: Option<::aws_smithy_types::DateTime>,
    /// `PutExperimentRunResults` `clientToken` -> what that call answered, so a retry
    /// carrying the same token is answered again instead of reporting its cases twice. The
    /// operation is `@idempotent`, and the run remembers the most recent
    /// [`REPORTED_CALL_MEMORY`] accepted calls, oldest first out.
    pub result_tokens: ::std::collections::VecDeque<(String, ReportedCaseWrites)>,
    /// The `clientToken` of the `StartExperimentRun` call that STARTED this run, when it
    /// carried one — "Repeated requests with the same token return the original run instead of
    /// starting another" (`StartExperimentRunInput$clientToken`).
    ///
    /// Held on the run the token started rather than in a map beside the experiment, so the
    /// token is released exactly when that run is, and a retry is answered with the run itself.
    pub start_token: Option<String>,
}

/// How many accepted `PutExperimentRunResults` calls one run remembers the `clientToken` of.
///
/// A token is the one thing a run holds that grows per CALL rather than per record: a producer
/// that repeats the same batch under a fresh token reports no new case, so the per-run case
/// bound ([`super::CASES_PER_RUN_QUOTA`]) does not bound it. An `@idempotencyToken` names the
/// call it repeats and is retried within seconds of it, so remembering the most recent calls is
/// what idempotency needs; this is the emulator's OWN bound on that memory, set far above any
/// retry depth a client uses, and the oldest entry is forgotten when a newer one arrives.
pub const REPORTED_CALL_MEMORY: usize = 64;

impl ReportedRun {
    /// What the accepted call carrying `token` answered, or `None` when the run remembers no
    /// such call.
    #[must_use]
    pub fn replayed_call(&self, token: &str) -> Option<&ReportedCaseWrites> {
        self.result_tokens
            .iter()
            .find(|(held, _)| held == token)
            .map(|(_, answered)| answered)
    }

    /// Remember what this call answered under the `clientToken` it carried, forgetting the
    /// oldest remembered call once [`REPORTED_CALL_MEMORY`] of them are held.
    pub fn remember_call(&mut self, token: String, answered: ReportedCaseWrites) {
        self.result_tokens.retain(|(held, _)| *held != token);
        while self.result_tokens.len() >= REPORTED_CALL_MEMORY {
            self.result_tokens.pop_front();
        }
        self.result_tokens.push_back((token, answered));
    }
}

/// What one accepted `PutExperimentRunResults` call answered, held under the `clientToken` it
/// carried so a retry of that call is answered rather than applied a second time.
#[derive(Debug, Clone)]
pub struct ReportedCaseWrites {
    /// The `caseWrites` the call answered, one entry per result it carried.
    pub case_writes: Vec<crate::ops::types::CaseWriteResult>,
    /// Whether that call is the one that created the run.
    pub run_created: bool,
}

/// One case as it was reported into a run, with the status the service derived for it.
///
/// The reported result is kept whole because the case RECORD the run writes to its log stream
/// reports the turns and the evaluator results the producer sent; the derived status is kept
/// beside it because it is what `PutExperimentRunResults` already answered for that case.
#[derive(Debug, Clone)]
pub struct StoredCase {
    /// The case exactly as the producer reported it.
    pub result: crate::ops::types::ExperimentCaseResult,
    /// `CaseWriteResult$status` — "The status of the case, derived from its scores and the
    /// run's rule, if the run has one".
    pub status: String,
    /// `CaseWriteResult$statusReason` — "The reason for the status. Present only for statuses
    /// that have a reason".
    pub status_reason: Option<String>,
    /// When the case was reported, which is what the case record it writes is stamped with.
    pub reported_at: ::aws_smithy_types::DateTime,
}

impl StoredExperimentRun {
    /// Whether this run is IN FLIGHT: a run that has not ended, which is what blocks a write
    /// to the experiment it belongs to ("Fails with a ConflictException while a run is
    /// RUNNING or STOPPING; stop the runs first").
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.summary.status == RUN_STATUS_RUNNING || self.summary.status == RUN_STATUS_STOPPING
    }

    /// Whether this run counts towards `targetRunCount`, which counts the experiment's runs
    /// "excluding live control runs, which share the number of their target run".
    #[must_use]
    pub fn is_target_run(&self) -> bool {
        self.summary.role != RUN_ROLE_CONTROL
    }
}

/// The run as `GetExperimentRun`, `CompleteExperimentRun` and `StopExperimentRun` answer it.
///
/// Every member is READ off the record: the status, the verdict and the counts off the summary
/// the run already reports to every reader of its experiment, the definition off the creating
/// call, and the case summary and the evaluator metrics off the cases reported into the run —
/// so one run cannot report one thing to a listing and another to a read. `target` falls back
/// to the experiment's own target, which is what a run whose creating call named none tested.
pub fn experiment_run_details(
    experiment: &StoredExperiment,
    run: &StoredExperimentRun,
) -> ExperimentRunDetails {
    let summary = &run.summary;
    let detail = &run.detail;
    // A gate bounded against the run's control reads that control run, the one the run resolved
    // when it was created.
    let control = summary
        .control_run_id
        .as_ref()
        .and_then(|control_run_id| experiment.runs.get(control_run_id));
    ExperimentRunDetails {
        experiment_id: experiment.experiment_id.clone(),
        run_id: summary.run_id.clone(),
        source: summary.source.clone(),
        status: summary.status.clone(),
        status_reason: summary.status_reason.clone(),
        status_detail: detail.status_detail.clone(),
        producer: detail.producer.clone(),
        producer_principal: detail.producer_principal.clone(),
        target: detail
            .target
            .clone()
            .unwrap_or_else(|| super::target_config_of(&experiment.target)),
        control: detail.control.clone(),
        control_run_id: summary.control_run_id.clone(),
        role: summary.role.clone(),
        target_run_id: detail.target_run_id.clone(),
        dataset: detail.dataset.clone(),
        evaluators: (!detail.evaluators.is_empty()).then(|| detail.evaluators.clone()),
        rule: detail.rule.clone(),
        metadata: summary.metadata.clone(),
        description: summary.description.clone(),
        trace_stats: summary.trace_stats.clone(),
        // "The progress of the hosted run's batch evaluation. Hosted runs only"
        // (`ExperimentRunDetails$batchEvaluation`): a reported run is run by the producer's own
        // code, so there is no batch evaluation to report progress of; a hosted run's progress
        // is the AgentCore batch evaluation's own, and its ARN is "Absent until AgentCore
        // accepts the start of the hosted run" (`BatchEvaluationProgress$batchEvaluationArn`) —
        // so nothing is reported here for a run no batch evaluation has been accepted for,
        // rather than counts no evaluation produced.
        batch_evaluation: None,
        summary: Some(super::case_summary(run)),
        metrics: Some(super::evaluator_metrics(run)),
        case_records_written: Some(detail.case_records_written),
        verdict: summary.verdict.clone(),
        verdict_reason_code: summary.verdict_reason_code.clone(),
        verdict_reason: summary.verdict_reason.clone(),
        // "The result of checking each of the rule's gates": a run that has ENDED reports the
        // checks it ended with, so a gate read against a control is the reading taken at that
        // moment; a run still open reports what its gates read over the cases it holds so far.
        checks: if run.is_active() {
            super::run_checks(run, control)
        } else {
            (!detail.checks.is_empty()).then(|| detail.checks.clone())
        },
        created_at: summary.created_at,
        started_at: Some(run.started_at),
        completed_at: summary.completed_at,
        updated_at: detail.updated_at.unwrap_or(summary.created_at),
    }
}

impl StoredExperiment {
    /// `ExperimentDetails$runCount` — "The number of runs of the experiment, including live
    /// control runs", which is how many runs the record holds.
    #[must_use]
    pub fn run_count(&self) -> i32 {
        i32::try_from(self.runs.len()).unwrap_or(i32::MAX)
    }

    /// `ExperimentDetails$targetRunCount` — the same count "excluding live control runs".
    #[must_use]
    pub fn target_run_count(&self) -> i32 {
        i32::try_from(
            self.runs
                .values()
                .filter(|run| run.is_target_run())
                .count(),
        )
        .unwrap_or(i32::MAX)
    }

    /// `ExperimentDetails$latestRun` — "The most recently started run, including its verdict
    /// when it has a rule", or `None` for an experiment no run has been reported for.
    ///
    /// The order is the one the member documents, taken over the instant each run started and
    /// then over the creation order the experiment hands out, so two runs started within one
    /// second of each other still have the order they were created in. `traceStats` is
    /// dropped from the projection because the member documents it "Absent on an experiment's
    /// latestRun".
    #[must_use]
    pub fn latest_run(&self) -> Option<ExperimentRunSummary> {
        let latest = self.runs.values().max_by_key(|run| {
            (
                run.started_at.secs(),
                run.started_at.subsec_nanos(),
                run.seq,
            )
        })?;
        Some(ExperimentRunSummary {
            trace_stats: None,
            ..latest.summary.clone()
        })
    }

    /// Whether any run of this experiment is in flight, which is what a write to it is refused
    /// for ([`EXPERIMENT_HAS_ACTIVE_RUNS`]).
    #[must_use]
    pub fn has_active_run(&self) -> bool {
        self.runs.values().any(StoredExperimentRun::is_active)
    }
}

/// Why `baseline_run_id` may not become the experiment's baseline, or `None` when it may.
///
/// `ExperimentDetails$baselineRunId` is "The ID of the run chosen as the experiment's baseline
/// with UpdateExperiment. Always a COMPLETED target run, never a live control run", and
/// `UpdateExperimentInput$baselineRunId` states the same requirement as the rule the write is
/// judged by: "The run must be a COMPLETED target run of this experiment … Otherwise fails
/// with a ValidationException." So the run a baseline may name is one of the experiment's own
/// COMPLETED target runs, and anything else names no run the experiment can be based on.
/// `ExperimentRunIdOrEmpty` is "A run ID, or an empty string. In UpdateExperiment, an empty
/// baselineRunId clears the experiment's baseline", so the empty string asks for no run at all
/// and names none to find. A pure reading of the experiment's runs, so every write that
/// chooses a baseline is judged the same way.
///
/// Each way the requirement can be missed is reported as ITSELF, because the refusal is what
/// tells the caller what to fix: an id the experiment holds no run under is not found, a run it
/// holds that has not ended yet is not completed, and a live control run is refused "whether or
/// not it has ended". A refusal may not state that a run the experiment HOLDS does not exist.
pub fn baseline_run_rejection(
    experiment: &StoredExperiment,
    baseline_run_id: &str,
) -> Option<String> {
    if baseline_run_id.is_empty() {
        return None;
    }
    let Some(run) = experiment.runs.get(baseline_run_id) else {
        return Some(baseline_run_not_found_message(baseline_run_id));
    };
    // The role is read first because it holds "whether or not it has ended": a live control run
    // is refused for being one, not for the status it carries.
    if !run.is_target_run() {
        return Some(baseline_run_not_target_message(baseline_run_id));
    }
    (run.summary.status != RUN_STATUS_COMPLETED)
        .then(|| baseline_run_not_completed_message(baseline_run_id))
}

/// How many runs one `ListExperimentRuns` page reports when the request names no
/// `maxResults`.
///
/// `ListExperimentRunsInput$maxResults`' model doc: "The maximum number of runs to return in
/// one page, from 1 to 100. Defaults to 50", which is also the member's `@default`.
pub const DEFAULT_EXPERIMENT_RUN_PAGE_SIZE: i32 = 50;

/// The prefix a run-list page token carries, so a token minted for one collection cannot be
/// replayed against another.
const EXPERIMENT_RUN_PAGE_TOKEN_PREFIX: &str = "experiment-runs:";

/// What a run-list page token is minted under: the collection AND the experiment whose runs
/// it resumes, because a run belongs to one experiment, so a token minted while paging one
/// experiment's runs names no resume point among another's.
fn experiment_run_page_scope(experiment_id: &str) -> String {
    format!("{EXPERIMENT_RUN_PAGE_TOKEN_PREFIX}{experiment_id}:")
}

/// Mint the opaque `nextToken` that resumes a listing of `experiment_id`'s runs once
/// `returned` of them have been reported.
///
/// `ListExperimentRuns` SORTS its page — "Returns a summary for each run, newest first" — so
/// the cursor is the number of runs already reported rather than one of the experiment's
/// sequence numbers: the next page is the rest of that same sorted sequence, which the total
/// order [`StoredExperiment::runs_newest_first`] sorts into keeps stable.
pub fn encode_experiment_run_page_token(experiment_id: &str, returned: u64) -> String {
    super::encode_page_token(&experiment_run_page_scope(experiment_id), returned)
}

/// Read a run-list `nextToken` back, or `None` when it is not one this service minted for a
/// listing of `experiment_id`'s runs — a token of another experiment's runs among them.
pub fn decode_experiment_run_page_token(experiment_id: &str, token: &str) -> Option<u64> {
    super::decode_page_token(&experiment_run_page_scope(experiment_id), token)
}

impl StoredExperiment {
    /// The runs this experiment holds, NEWEST FIRST.
    ///
    /// The order is the one `ListExperimentRuns` documents for its page ("Returns a summary
    /// for each run, newest first"), taken over the instant each run was created —
    /// `ExperimentRunSummary$createdAt`, "The time when the run was created", which is the
    /// only instant a summary places a run by — and then over the creation order the
    /// experiment hands out ([`StoredExperimentRun::seq`]), so two runs created within one
    /// second of each other still have the order they were created in.
    ///
    /// A run the experiment no longer holds is not reported: its id outlives it
    /// ([`StoredExperiment::deleted_run_ids`]) but the run does not, so a listing reports
    /// exactly the runs a read of one would answer.
    ///
    /// Linear in the number of runs the experiment holds, which [`super::RUN_QUOTA`] bounds.
    #[must_use]
    pub fn runs_newest_first(&self) -> Vec<&StoredExperimentRun> {
        let mut ordered: Vec<&StoredExperimentRun> = self.runs.values().collect();
        ordered.sort_by_key(|run| {
            ::std::cmp::Reverse((
                run.summary.created_at.secs(),
                run.summary.created_at.subsec_nanos(),
                run.seq,
            ))
        });
        ordered
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        AgentCoreRuntimeDefinition, DatasetExperimentConfig, ExperimentConfig, ExperimentTarget,
        TargetDefinition,
    };

    /// An experiment holding `runs`, with everything else at the shape a create writes.
    fn experiment_holding(runs: Vec<StoredExperimentRun>) -> StoredExperiment {
        StoredExperiment {
            seq: 1,
            experiment_id: "exp-00000000000000000000000000".to_string(),
            experiment_arn: "arn:aws:cloudwatch:us-east-1:000000000000:experiment/exp-0"
                .to_string(),
            name: None,
            description: None,
            target: ExperimentTarget {
                name: None,
                service_name: "checkout".to_string(),
                environment: "prod".to_string(),
                definition: TargetDefinition::agentCoreRuntime(AgentCoreRuntimeDefinition {
                    runtime_arn: "arn:aws:bedrock-agentcore:us-east-1:000000000000:runtime/a"
                        .to_string(),
                }),
            },
            experiment_type: "DATASET".to_string(),
            experiment_config: ExperimentConfig::Dataset(DatasetExperimentConfig {
                execution_role_arn: "arn:aws:iam::000000000000:role/Runner".to_string(),
                results_log_group: "/aws/cloudwatch/experiments/results".to_string(),
                trace_log_groups: None,
                collect_trace_stats: None,
            }),
            baseline_run_id: None,
            deleted_run_ids: ::std::collections::VecDeque::new(),
            runs: runs
                .into_iter()
                .map(|run| (run.summary.run_id.clone(), run))
                .collect(),
            created_at: ::aws_smithy_types::DateTime::from_secs(1_700_000_000),
            updated_at: ::aws_smithy_types::DateTime::from_secs(1_700_000_000),
            tags: ::std::collections::HashMap::new(),
        }
    }

    /// One run of an experiment, named by its id and placed in time by `started_at`.
    fn run(run_id: &str, status: &str, role: &str, seq: u64, started_at: i64) -> StoredExperimentRun {
        StoredExperimentRun {
            seq,
            started_at: ::aws_smithy_types::DateTime::from_secs(started_at),
            summary: ExperimentRunSummary {
                run_id: run_id.to_string(),
                source: "REPORTED".to_string(),
                status: status.to_string(),
                status_reason: None,
                producer_kind: Some("SDK".to_string()),
                target_version: None,
                dataset_source: Some("FILE".to_string()),
                dataset_id: None,
                dataset_name: Some("cases".to_string()),
                dataset_version: None,
                rule_name: None,
                rule_content_hash: None,
                metadata: None,
                description: None,
                trace_stats: None,
                verdict: None,
                verdict_reason_code: None,
                verdict_reason: None,
                pass_rate: None,
                control_pass_rate: None,
                role: role.to_string(),
                control_run_id: None,
                cases_total: None,
                passed: None,
                created_at: ::aws_smithy_types::DateTime::from_secs(started_at),
                completed_at: None,
            },
            detail: ReportedRun::default(),
        }
    }

    /// Both counts are readings of the runs the experiment holds: every run counts towards
    /// `runCount`, and every run but a live control run counts towards `targetRunCount`. The
    /// rows differ along how many runs there are and along the mix of roles.
    #[test]
    fn the_counts_are_read_off_the_runs_the_experiment_holds() {
        for (case, runs, expected_total, expected_target) in [
            ("an experiment no run has been reported for", vec![], 0, 0),
            (
                "one target run",
                vec![run("build-1", RUN_STATUS_COMPLETED, RUN_ROLE_TARGET, 1, 10)],
                1,
                1,
            ),
            (
                "a target run beside its live control run",
                vec![
                    run("build-1", RUN_STATUS_COMPLETED, RUN_ROLE_TARGET, 1, 10),
                    run("build-1-control", RUN_STATUS_COMPLETED, RUN_ROLE_CONTROL, 2, 11),
                ],
                2,
                1,
            ),
            (
                "several target runs and one control run",
                vec![
                    run("build-1", RUN_STATUS_COMPLETED, RUN_ROLE_TARGET, 1, 10),
                    run("build-2", RUN_STATUS_RUNNING, RUN_ROLE_TARGET, 2, 20),
                    run("build-3", RUN_STATUS_DID_NOT_FINISH, RUN_ROLE_TARGET, 3, 30),
                    run("build-3-control", RUN_STATUS_COMPLETED, RUN_ROLE_CONTROL, 4, 31),
                ],
                4,
                3,
            ),
        ] {
            let experiment = experiment_holding(runs);
            assert_eq!(
                (experiment.run_count(), experiment.target_run_count()),
                (expected_total, expected_target),
                "case {case:?}: expected ({expected_total}, {expected_target}), got ({}, {})",
                experiment.run_count(),
                experiment.target_run_count()
            );
        }
    }

    /// `latestRun` is the most recently STARTED run, whatever order the runs were created or
    /// ended in; runs that started in the same second fall back on the creation order.
    #[test]
    fn the_latest_run_is_the_one_that_started_last() {
        for (case, runs, expected) in [
            ("no run at all", vec![], None),
            (
                "one run",
                vec![run("build-1", RUN_STATUS_COMPLETED, RUN_ROLE_TARGET, 1, 10)],
                Some("build-1"),
            ),
            (
                "a later run created after an earlier one",
                vec![
                    run("build-1", RUN_STATUS_COMPLETED, RUN_ROLE_TARGET, 1, 10),
                    run("build-2", RUN_STATUS_RUNNING, RUN_ROLE_TARGET, 2, 20),
                ],
                Some("build-2"),
            ),
            (
                "a run that started later but was created first",
                vec![
                    run("build-late", RUN_STATUS_RUNNING, RUN_ROLE_TARGET, 1, 90),
                    run("build-early", RUN_STATUS_COMPLETED, RUN_ROLE_TARGET, 2, 20),
                ],
                Some("build-late"),
            ),
            (
                "two runs that started in the same second",
                vec![
                    run("build-first", RUN_STATUS_COMPLETED, RUN_ROLE_TARGET, 1, 50),
                    run("build-second", RUN_STATUS_RUNNING, RUN_ROLE_TARGET, 2, 50),
                ],
                Some("build-second"),
            ),
        ] {
            let latest = experiment_holding(runs).latest_run();
            assert_eq!(
                latest.as_ref().map(|summary| summary.run_id.as_str()),
                expected,
                "case {case:?}: expected {expected:?}, got {latest:?}"
            );
        }
    }

    /// The same run with the instant it was CREATED moved, so the order a listing takes can
    /// be told apart from the order the runs started in.
    fn created_at(mut run: StoredExperimentRun, created_at: i64) -> StoredExperimentRun {
        run.summary.created_at = ::aws_smithy_types::DateTime::from_secs(created_at);
        run
    }

    /// A listing reports the experiment's runs NEWEST FIRST, by the instant each run was
    /// created — the only instant a run summary places a run by — and falls back on the
    /// creation order for runs created in the same second. The rows differ along how many runs
    /// there are, the order they were created in, whether two share a second, and whether the
    /// order they started in differs from the order they were created in.
    #[test]
    fn the_runs_are_listed_newest_first() {
        for (case, runs, expected) in [
            (
                "an experiment no run has been reported for",
                vec![],
                Vec::<&str>::new(),
            ),
            (
                "one run",
                vec![run("build-1", RUN_STATUS_COMPLETED, RUN_ROLE_TARGET, 1, 10)],
                vec!["build-1"],
            ),
            (
                "runs created one after another",
                vec![
                    run("build-1", RUN_STATUS_COMPLETED, RUN_ROLE_TARGET, 1, 10),
                    run("build-2", RUN_STATUS_COMPLETED, RUN_ROLE_TARGET, 2, 20),
                    run("build-3", RUN_STATUS_RUNNING, RUN_ROLE_TARGET, 3, 30),
                ],
                vec!["build-3", "build-2", "build-1"],
            ),
            (
                "a target run beside the live control run created for it",
                vec![
                    run("build-1", RUN_STATUS_COMPLETED, RUN_ROLE_TARGET, 1, 10),
                    run(
                        "build-1-control",
                        RUN_STATUS_COMPLETED,
                        RUN_ROLE_CONTROL,
                        2,
                        10,
                    ),
                ],
                vec!["build-1-control", "build-1"],
            ),
            (
                "two runs created in the same second",
                vec![
                    run("build-first", RUN_STATUS_COMPLETED, RUN_ROLE_TARGET, 1, 50),
                    run("build-second", RUN_STATUS_RUNNING, RUN_ROLE_TARGET, 2, 50),
                ],
                vec!["build-second", "build-first"],
            ),
            (
                "a run that started later but was created first",
                vec![
                    created_at(
                        run("build-late-start", RUN_STATUS_RUNNING, RUN_ROLE_TARGET, 1, 90),
                        10,
                    ),
                    created_at(
                        run(
                            "build-early-start",
                            RUN_STATUS_COMPLETED,
                            RUN_ROLE_TARGET,
                            2,
                            20,
                        ),
                        99,
                    ),
                ],
                vec!["build-early-start", "build-late-start"],
            ),
        ] {
            let experiment = experiment_holding(runs);
            let listed: Vec<&str> = experiment
                .runs_newest_first()
                .iter()
                .map(|run| run.summary.run_id.as_str())
                .collect();
            assert_eq!(
                listed, expected,
                "case {case:?}: expected {expected:?}, got {listed:?}"
            );
        }
    }

    /// A run-list page token round-trips the number of runs already reported, and names a
    /// resume point only in the listing of the experiment it was minted for: a token of
    /// another experiment's runs, or text this service never minted, names none.
    #[test]
    fn a_run_page_token_resumes_only_the_experiment_it_was_minted_for() {
        let paged = "exp-0000000000000000000000000A";
        let another = "exp-0000000000000000000000000B";
        for returned in [0_u64, 1, 50, 100, u64::MAX] {
            let token = encode_experiment_run_page_token(paged, returned);
            assert_eq!(
                decode_experiment_run_page_token(paged, &token),
                Some(returned),
                "case {returned:?}: expected the cursor to round-trip, got {:?}",
                decode_experiment_run_page_token(paged, &token)
            );
            assert_eq!(
                decode_experiment_run_page_token(another, &token),
                None,
                "case {returned:?}: expected a token of another experiment's runs to name no \
                 resume point, got {:?}",
                decode_experiment_run_page_token(another, &token)
            );
        }
        for foreign in ["", "not-a-token", &crate::state::encode_experiment_page_token(1)] {
            assert_eq!(
                decode_experiment_run_page_token(paged, foreign),
                None,
                "case {foreign:?}: expected text this listing did not mint to name no resume \
                 point, got {:?}",
                decode_experiment_run_page_token(paged, foreign)
            );
        }
    }

    /// A run is in flight exactly while it has not ended, which is what a write to the
    /// experiment is refused for. The rows span every status the model declares.
    #[test]
    fn a_run_is_in_flight_exactly_until_it_ends() {
        for (status, active) in [
            (RUN_STATUS_RUNNING, true),
            (RUN_STATUS_STOPPING, true),
            (RUN_STATUS_COMPLETED, false),
            (RUN_STATUS_DID_NOT_FINISH, false),
        ] {
            let experiment =
                experiment_holding(vec![run("build-1", status, RUN_ROLE_TARGET, 1, 10)]);
            assert_eq!(
                experiment.has_active_run(),
                active,
                "case {status:?}: expected in flight {active}, got {}",
                experiment.has_active_run()
            );
        }
    }

    /// A baseline may name one of the experiment's COMPLETED target runs, or nothing at all;
    /// anything else is refused with the run it named and with the part of the requirement that
    /// run missed. The rows span the empty string that clears a baseline, a completed target
    /// run, a target run still in flight, a target run that ended without finishing, a
    /// completed live control run, a run id the experiment holds nothing under, and a run id
    /// carrying the punctuation its class admits.
    #[test]
    fn a_baseline_names_a_completed_target_run_of_this_experiment_or_nothing() {
        let experiment = experiment_holding(vec![
            run("ci-build-1", RUN_STATUS_COMPLETED, RUN_ROLE_TARGET, 1, 10),
            run("ci-build-2", RUN_STATUS_RUNNING, RUN_ROLE_TARGET, 2, 20),
            run("ci-build-2-control", RUN_STATUS_COMPLETED, RUN_ROLE_CONTROL, 3, 21),
            run("ci-build-3", RUN_STATUS_DID_NOT_FINISH, RUN_ROLE_TARGET, 4, 30),
            run("ci-build-4", RUN_STATUS_STOPPING, RUN_ROLE_TARGET, 5, 40),
        ]);
        for (case, baseline, expected) in [
            ("the empty string, which clears the baseline", "", None),
            ("a completed target run of the experiment", "ci-build-1", None),
            (
                "a target run of the experiment still in flight",
                "ci-build-2",
                Some(baseline_run_not_completed_message("ci-build-2")),
            ),
            (
                "a target run of the experiment that is stopping",
                "ci-build-4",
                Some(baseline_run_not_completed_message("ci-build-4")),
            ),
            (
                "a target run of the experiment that did not finish",
                "ci-build-3",
                Some(baseline_run_not_completed_message("ci-build-3")),
            ),
            (
                "a completed live control run of the experiment",
                "ci-build-2-control",
                Some(baseline_run_not_target_message("ci-build-2-control")),
            ),
            (
                "a run id the experiment holds nothing under",
                "ci-absent-1",
                Some(baseline_run_not_found_message("ci-absent-1")),
            ),
            (
                "a run id carrying the punctuation its class admits",
                "build.2026-01-01_rc1",
                Some(baseline_run_not_found_message("build.2026-01-01_rc1")),
            ),
        ] {
            let rejection = baseline_run_rejection(&experiment, baseline);
            assert_eq!(
                rejection, expected,
                "case {case:?}: expected {expected:?}, got {rejection:?}"
            );
        }
    }

    /// Each refusal states the part of the requirement the named run missed, and never denies
    /// that a run the experiment HOLDS exists.
    #[test]
    fn each_baseline_refusal_states_what_the_named_run_missed() {
        for (case, message, expected) in [
            (
                "a run id the experiment holds nothing under",
                baseline_run_not_found_message("ci-absent-1"),
                "BASELINE_RUN_NOT_FOUND: baselineRunId names ci-absent-1, which is not a run of \
                 this experiment",
            ),
            (
                "a run the experiment holds that has not completed",
                baseline_run_not_completed_message("ci-build-2"),
                "BASELINE_RUN_NOT_COMPLETED: baselineRunId names ci-build-2, which is not \
                 COMPLETED; only a COMPLETED run can be the baseline",
            ),
            (
                "a live control run of the experiment",
                baseline_run_not_target_message("ci-build-2-control"),
                "BASELINE_RUN_NOT_TARGET: baselineRunId names ci-build-2-control, which is a \
                 live control run; only a target run of this experiment can be the baseline",
            ),
        ] {
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// What a run remembers about the calls reported into it is BOUNDED: a producer retrying
    /// under a fresh token forever cannot grow the run, the most recent calls are the ones a
    /// retry can still name, and repeating one token holds one entry rather than two.
    #[test]
    fn a_run_remembers_a_bounded_number_of_reported_calls() {
        let answered = |case_id: &str| ReportedCaseWrites {
            case_writes: vec![crate::ops::types::CaseWriteResult {
                case_id: case_id.to_string(),
                status: super::super::CASE_STATUS_COMPLETED.to_string(),
                status_reason: None,
            }],
            run_created: false,
        };
        let mut reported = ReportedRun::default();
        for call in 0..REPORTED_CALL_MEMORY * 3 {
            reported.remember_call(format!("token-{call}"), answered(&format!("case-{call}")));
            assert!(
                reported.result_tokens.len() <= REPORTED_CALL_MEMORY,
                "call {call}: expected at most {REPORTED_CALL_MEMORY} remembered calls, got {}",
                reported.result_tokens.len()
            );
        }
        let newest = REPORTED_CALL_MEMORY * 3 - 1;
        assert!(
            reported.replayed_call(&format!("token-{newest}")).is_some(),
            "the most recent call is the one a retry can still name"
        );
        assert!(
            reported.replayed_call("token-0").is_none(),
            "the oldest call is forgotten once the memory is full"
        );
        // The same token twice is one remembered call, not two.
        let held = reported.result_tokens.len();
        reported.remember_call(format!("token-{newest}"), answered("case-again"));
        assert_eq!(
            reported.result_tokens.len(),
            held,
            "repeating a token holds one entry for it, got {}",
            reported.result_tokens.len()
        );
    }
}
