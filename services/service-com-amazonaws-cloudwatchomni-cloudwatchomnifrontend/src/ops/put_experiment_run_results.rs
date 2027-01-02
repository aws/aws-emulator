// SPDX-License-Identifier: CC0-1.0

//! @op PutExperimentRunResults
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `PutExperimentRunResults::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request. Reach the
//! store through [`crate::state::service_state`] and read and write it through the guard it
//! hands back.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `PutExperimentRunResults`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json")
//! ```
//!
//! Reports a batch of scored cases for a run. Applies to runs reported from the caller's code
//! (REPORTED runs). Each call reports up to 25 cases. The first call with a new runId creates
//! the run and must include the run block. Repeat the call to report more cases, then call
//! CompleteExperimentRun to end the run. Fails with a ConflictException (RUN_TERMINAL) for a
//! run that has ended, and (RUN_ID_DELETED) for the runId of a deleted run. The batch is
//! atomic: an invalid item fails the whole request with a ValidationException that names the
//! item and field (for example, results[3].caseId), and nothing is written.
//!
//! ## Input
//!
//! * `experimentId` (ExperimentId, len 30..30, pattern ^exp-[0-9A-Z]{26}$) **required** — The
//!   ID of the experiment the run belongs to.
//! * `runId` (ExperimentRunId, len 1..128, pattern ^[a-zA-Z0-9_.-]+$) **required** — The ID of
//!   the run, chosen by the producer.
//! * `clientToken` (ClientToken, len 1..64, pattern ^[!-~]+$) — An idempotency token.
//! * `run` (ReportedRunInfo) — The definition of the run. Required on the call that creates
//!   it; on a later call it must match or be omitted.
//! * `results` (ExperimentCaseResultList, len 1..25) **required** — The scored cases to report.
//!
//! ## Output
//!
//! * `experimentId` (ExperimentId) **required** — The experiment the run belongs to.
//! * `runId` (ExperimentRunId) **required** — The run the results were reported into.
//! * `caseWrites` (CaseWriteResultList, len ..25) **required** — One entry per submitted
//!   result.
//! * `runCreated` (Boolean) **required** — Whether this call created the run.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The caller is not authorized to perform this action.
//! * `ConflictException` (HTTP 409) — The operation could not be completed because of a
//!   conflict with the current state of the resource.
//! * `InternalServerException` (HTTP 500) — An unexpected error occurred while processing the
//!   request.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource does not exist.
//! * `ServiceQuotaExceededException` (HTTP 402) — The request would exceed a service quota.
//! * `ThrottlingException` (HTTP 429) — The request was throttled due to exceeding the allowed
//!   request rate.
//! * `ValidationException` (HTTP 400) — A parameter is specified incorrectly.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json");

// The operation's MODELED errors.
#[smithy_macros::operation_error("com.amazonaws.cloudwatchomni#PutExperimentRunResults")]
#[derive(Debug)]
pub enum PutExperimentRunResultsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::put_experiment_run_results::PutExperimentRunResultsError`).
pub type PutExperimentRunResultsError =
    crate::scaffolded::Scaffolded<PutExperimentRunResultsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel.
impl From<PutExperimentRunResultsErrorModeled> for PutExperimentRunResultsError {
    fn from(modeled: PutExperimentRunResultsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `PutExperimentRunResults` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type.
pub struct PutExperimentRunResults<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> PutExperimentRunResults<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for PutExperimentRunResults<Eng>
{
    type Input = PutExperimentRunResultsInput;
    type Output = PutExperimentRunResultsOutput;
    type Error = PutExperimentRunResultsError;

    const NAME: &'static str = "PutExperimentRunResults";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::PUT_EXPERIMENT_RUN_RESULTS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::PUT_EXPERIMENT_RUN_RESULTS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            PutExperimentRunResultsError::from(
                PutExperimentRunResultsErrorModeled::InternalServerException(
                    InternalServerException {
                        message: "the CloudWatchOmni store is unavailable".to_string(),
                        error_code: None,
                    },
                ),
            )
        })?;

        let producer_principal = crate::state::caller_principal(ctx);
        let at = crate::state::now();
        let mut store = state.lock();

        // A run belongs to one experiment, so an id the store holds no experiment under names
        // no run either — the same miss every other experiment operation reports for it.
        let Some(experiment) = store.experiments.get_mut(&input.experiment_id) else {
            drop(store);
            audit(ctx, &input, "refused_unknown_experiment");
            return Err(PutExperimentRunResultsErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: crate::state::experiment_not_found_message(&input.experiment_id),
                    resource_type: Some(crate::state::EXPERIMENT_RESOURCE_TYPE.to_string()),
                    resource_id: Some(input.experiment_id.clone()),
                    error_code: None,
                },
            )
            .into());
        };

        // "A deleted run's ID cannot be reused": the records that run wrote are kept in the
        // log stream named after it, so a report under its id is refused rather than appended
        // to a second run with the same name.
        if experiment.holds_deleted_run(&input.run_id) {
            drop(store);
            audit(ctx, &input, "refused_run_id_deleted");
            return Err(conflict(crate::state::RUN_ID_DELETED, &input.run_id));
        }

        // "Retrying with the same token returns the original": the token is read before
        // anything is decided, because a retry reports nothing new. Held on the run the token
        // reported into, so it is released with that run.
        if let Some(replayed) = input.client_token.as_deref().and_then(|token| {
            experiment
                .runs
                .get(&input.run_id)
                .and_then(|run| run.detail.replayed_call(token))
                .cloned()
        }) {
            let output = PutExperimentRunResultsOutput {
                experiment_id: input.experiment_id.clone(),
                run_id: input.run_id.clone(),
                case_writes: replayed.case_writes,
                run_created: replayed.run_created,
            };
            drop(store);
            audit(ctx, &input, "replayed_client_token");
            return Ok(output);
        }

        let held = experiment.runs.get(&input.run_id);
        // A run that has ended "takes no more results", and the first call for a runId is the
        // one that defines the run: both are decided before any case is judged, because
        // neither depends on what the batch carries.
        if let Some(run) = held {
            if !run.is_active() {
                drop(store);
                audit(ctx, &input, "refused_run_terminal");
                return Err(conflict(crate::state::RUN_TERMINAL, &input.run_id));
            }
            if let Some(info) = &input.run {
                if !crate::state::same_reported_run(run, info) {
                    drop(store);
                    audit(ctx, &input, "refused_run_definition_mismatch");
                    return Err(validation(crate::state::RUN_DEFINITION_MISMATCH));
                }
            }
        } else if input.run.is_none() {
            drop(store);
            audit(ctx, &input, "refused_run_info_required");
            return Err(validation(crate::state::RUN_INFO_REQUIRED));
        }

        // The evaluators the cases are judged against: the ones the run was created with, or —
        // on the creating call — the ones that call declares. A creating call always carries the
        // `run` block, because one that does not was refused just above.
        let creating = held.is_none();
        let declared = input.run.as_ref().filter(|_| creating);
        if let Some(info) = declared {
            if let Some(reason) = crate::state::reported_run_rejection(info, &experiment.target) {
                drop(store);
                audit(ctx, &input, "refused_run_definition");
                return Err(validation(&reason));
            }
            // "An earlier run to compare this run with": a control named by `runId` has to be
            // a run of this experiment, resolved as the run is created
            // (`ExperimentRunDetails$controlRunId`).
            if let Some(ControlSource::runId(control_run_id)) = &info.control {
                if !experiment.runs.contains_key(control_run_id) {
                    let reason = crate::state::control_run_not_found_message(control_run_id);
                    drop(store);
                    audit(ctx, &input, "refused_control_run_not_found");
                    return Err(validation(&reason));
                }
            }
            if experiment.runs.len() >= crate::state::RUN_QUOTA {
                drop(store);
                audit(ctx, &input, "refused_run_quota_exceeded");
                return Err(quota(format!(
                    "this experiment already holds the maximum of {} runs",
                    crate::state::RUN_QUOTA
                )));
            }
        }

        let evaluators: Vec<ExperimentEvaluator> = match declared {
            Some(info) => info.evaluators.clone().unwrap_or_default(),
            None => held
                .map(|run| run.detail.evaluators.clone())
                .unwrap_or_default(),
        };

        // "The batch is atomic: an invalid item fails the whole request … and nothing is
        // written", so every item is judged before any of them is applied.
        if let Some(reason) = crate::state::results_rejection(&input.results, &evaluators) {
            drop(store);
            audit(ctx, &input, "refused_invalid_result_item");
            return Err(validation(&reason));
        }

        // The cases this report ADDS: a case the run already holds is reported again as a
        // revision of that case rather than as a second case of the same id, so it takes no
        // further room in the run.
        let added = input
            .results
            .iter()
            .filter(|result| {
                held.is_none_or(|run| {
                    !run.detail
                        .cases
                        .iter()
                        .any(|case| case.result.case_id == result.case_id)
                })
            })
            .count();
        let reported_so_far = held.map_or(0, |run| run.detail.cases.len());
        if reported_so_far.saturating_add(added) > crate::state::CASES_PER_RUN_QUOTA {
            drop(store);
            audit(ctx, &input, "refused_case_quota_exceeded");
            return Err(quota(format!(
                "this run already holds the maximum of {} cases",
                crate::state::CASES_PER_RUN_QUOTA
            )));
        }

        // Nothing is refused from here on, so the run is created or taken up and the cases are
        // written into it.
        let control_run_id = input
            .run
            .as_ref()
            .and_then(|info| info.control.as_ref())
            .and_then(|control| crate::state::resolve_control_run(experiment, control));
        let seq = experiment
            .runs
            .values()
            .map(|run| run.seq)
            .max()
            .unwrap_or(0)
            + 1;
        let experiment_target = experiment.target.clone();
        let run = match experiment.runs.entry(input.run_id.clone()) {
            // A run the experiment already holds takes the cases of this call.
            ::std::collections::hash_map::Entry::Occupied(held) => held.into_mut(),
            // The call that creates the run defines it from the `run` block it carries, which
            // the refusal above is what guarantees is there.
            ::std::collections::hash_map::Entry::Vacant(slot) => match declared {
                None => return Err(validation(crate::state::RUN_INFO_REQUIRED)),
                Some(info) => slot.insert(crate::state::StoredExperimentRun {
                    seq,
                    // "For reported runs, the declared run.startedAt, or createdAt if none was
                    // declared" (`ExperimentRunDetails$startedAt`).
                    started_at: info.started_at.unwrap_or(at),
                    summary: fresh_summary(&input.run_id, info, control_run_id.clone(), at),
                    detail: crate::state::ReportedRun {
                        producer: Some(info.producer.clone()),
                        // "Output only; ignored on input" (`ExperimentRule$contentHash`): the
                        // rule is held with the hash of its OWN content, whatever hash the
                        // creating call carried for it.
                        rule: info
                            .rule
                            .clone()
                            .map(crate::state::rule_with_content_hash),
                        control: info.control.clone(),
                        evaluators: info.evaluators.clone().unwrap_or_default(),
                        target: Some(info.target.clone().unwrap_or_else(|| {
                            crate::state::target_config_of(&experiment_target)
                        })),
                        dataset: Some(info.dataset.clone()),
                        producer_principal,
                        updated_at: Some(at),
                        ..crate::state::ReportedRun::default()
                    },
                }),
            },
        };

        // Each result becomes a case of the run, with the status the service derives from its
        // scores and the run's rule. A case reported again is a REVISION of that case rather
        // than a second case of the same id, so it replaces what the run held for it, while the
        // record it wrote is one more record the run has written — "The number of case records
        // written, across every attempt and revision".
        let rule = run.detail.rule.clone();
        let mut case_writes = Vec::with_capacity(input.results.len());
        for result in &input.results {
            let (status, status_reason) = crate::state::derived_case_status(rule.as_ref(), result);
            case_writes.push(CaseWriteResult {
                case_id: result.case_id.clone(),
                status: status.clone(),
                status_reason: status_reason.clone(),
            });
            let stored = crate::state::StoredCase {
                result: result.clone(),
                status,
                status_reason,
                reported_at: at,
            };
            match run
                .detail
                .cases
                .iter_mut()
                .find(|case| case.result.case_id == result.case_id)
            {
                Some(held) => *held = stored,
                None => run.detail.cases.push(stored),
            }
        }
        run.detail.updated_at = Some(at);
        run.detail.case_records_written = run
            .detail
            .case_records_written
            .saturating_add(i32::try_from(input.results.len()).unwrap_or(i32::MAX));
        if let Some(token) = input.client_token.clone() {
            run.detail.remember_call(
                token,
                crate::state::ReportedCaseWrites {
                    case_writes: case_writes.clone(),
                    run_created: creating,
                },
            );
        }
        // The counts the summary reports are readings of the cases the run now holds, so they
        // move with this report rather than being remembered separately.
        let summary = crate::state::case_summary(run);
        run.summary.cases_total = summary.cases_total;
        run.summary.passed = summary.passed;
        run.summary.pass_rate = summary.pass_rate;
        drop(store);

        audit(ctx, &input, if creating { "created_run" } else { "reported" });
        Ok(PutExperimentRunResultsOutput {
            experiment_id: input.experiment_id.clone(),
            run_id: input.run_id.clone(),
            case_writes,
            run_created: creating,
        })
    }
}

/// The summary a freshly created run reports, off the definition its creating call carried.
///
/// Every member the model declares for an `ExperimentRunSummary` is read from that definition
/// or from the run's own state: nothing is reported that the producer did not declare, and the
/// members a run only has once it has ended — the verdict, the completion instant — are absent
/// until it does.
fn fresh_summary(
    run_id: &str,
    info: &ReportedRunInfo,
    control_run_id: Option<String>,
    at: ::aws_smithy_types::DateTime,
) -> ExperimentRunSummary {
    ExperimentRunSummary {
        run_id: run_id.to_string(),
        source: crate::state::RUN_SOURCE_REPORTED.to_string(),
        // "The first call with a new runId creates the run": the producer is still reporting
        // into it, which is the RUNNING status.
        status: crate::state::RUN_STATUS_RUNNING.to_string(),
        status_reason: None,
        producer_kind: Some(info.producer.kind.clone()),
        target_version: info.target.as_ref().and_then(crate::state::target_version),
        dataset_source: Some(info.dataset.source.clone()),
        dataset_id: info.dataset.id.clone(),
        dataset_name: info.dataset.name.clone(),
        dataset_version: info.dataset.version.clone(),
        rule_name: info.rule.as_ref().and_then(|rule| rule.name.clone()),
        rule_content_hash: info
            .rule
            .as_ref()
            .map(crate::state::rule_content_hash),
        metadata: info.metadata.clone(),
        description: info.description.clone(),
        // "Statistics from the agent's spans for the run, read after the run ended"
        // (`ExperimentRunDetails$traceStats`): a run that has not ended has none.
        trace_stats: None,
        verdict: None,
        verdict_reason_code: None,
        verdict_reason: None,
        pass_rate: None,
        control_pass_rate: None,
        // A run reported by a producer is a run of the experiment's own target; a CONTROL run
        // is one the service runs itself beside a target run.
        role: crate::state::RUN_ROLE_TARGET.to_string(),
        control_run_id,
        cases_total: None,
        passed: None,
        created_at: at,
        completed_at: None,
    }
}

/// A refusal of a report that conflicts with the state the run is in, naming the run it was
/// made for.
fn conflict(message: &str, run_id: &str) -> PutExperimentRunResultsError {
    PutExperimentRunResultsErrorModeled::ConflictException(ConflictException {
        message: message.to_string(),
        conflict_type: None,
        resource_id: Some(run_id.to_string()),
        resource_type: Some(crate::state::EXPERIMENT_RUN_RESOURCE_TYPE.to_string()),
        error_code: None,
    })
    .into()
}

/// A refusal of a request this operation models a `ValidationException` for.
fn validation(message: &str) -> PutExperimentRunResultsError {
    PutExperimentRunResultsErrorModeled::ValidationException(ValidationException {
        message: message.to_string(),
        error_code: None,
    })
    .into()
}

/// A refusal of a report that would take the store past one of its own bounds.
fn quota(message: String) -> PutExperimentRunResultsError {
    PutExperimentRunResultsErrorModeled::ServiceQuotaExceededException(
        ServiceQuotaExceededException { message },
    )
    .into()
}

/// Record this state change, or the refusal of one, the way this service's other state changes
/// do: which access key id the request presented, what it asked for, and the outcome.
///
/// No secret is logged — an access key id is the public half the request already carries in
/// its SigV4 credential scope.
fn audit(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    input: &PutExperimentRunResultsInput,
    outcome: &str,
) {
    ::tracing::info!(
        operation = "PutExperimentRunResults",
        access_key_id = %::emulator_server::extract_akid(&ctx.parts().headers),
        experiment_id = %input.experiment_id,
        run_id = %input.run_id,
        results = input.results.len(),
        outcome = %outcome,
        "cloudwatchomni state change"
    );
}
