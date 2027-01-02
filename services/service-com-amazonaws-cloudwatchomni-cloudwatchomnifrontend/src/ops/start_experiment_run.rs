// SPDX-License-Identifier: CC0-1.0

//! @op StartExperimentRun
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `StartExperimentRun::new(engine)` and drives it through the centralized request walk:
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
//! ## What a started run is backed by
//!
//! The run a start records is this service's OWN resource: `GetExperimentRun` reads it back,
//! `StopExperimentRun` and `CompleteExperimentRun` end it and `DeleteExperimentRun` removes it.
//! The Amazon Bedrock AgentCore batch evaluation that would RUN the dataset's cases against the
//! target belongs to that service, and this emulator starts none, so nothing about it is
//! declared here: the run reports no batch-evaluation progress, no session counts, and no case,
//! score, metric or verdict. One consequence is worth stating plainly — a real hosted run
//! reaches COMPLETED when its batch evaluation finishes, and here nothing finishes one, so the
//! run stays RUNNING until a caller ends it with `StopExperimentRun` or
//! `CompleteExperimentRun`.
//!
//! ---
//!
//! # Modeled contract for `StartExperimentRun`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json")
//! ```
//!
//! Starts a hosted run of an experiment. The service runs the dataset's cases against the given
//! version of the experiment's target with an Amazon Bedrock AgentCore batch evaluation and
//! scores them with the given evaluators. The run starts as RUNNING and ends as COMPLETED, or as
//! DID_NOT_FINISH when it is stopped or fails. Use GetExperimentRun to check the run's progress.
//! When the run has a rule, it gets a verdict when it ends. A target control starts a second,
//! live control run alongside this one.
//!
//! ## Input
//!
//! * `experimentId` (ExperimentId, len 30..30, pattern ^exp-[0-9A-Z]{26}$) **required** — The
//!   ID of the experiment to start the run in.
//! * `clientToken` (ClientToken, len 1..64, pattern ^[!-~]+$, @idempotencyToken) — Idempotency
//!   token for safe retries. Repeated requests with the same token return the original run
//!   instead of starting another.
//! * `rule` (ExperimentRule) — An optional rule. When present, the run gets a verdict when it
//!   ends.
//! * `evaluators` (ExperimentEvaluatorList, len 1..20) **required** — The evaluators to score
//!   the run with. The run's rule can reference only these evaluators.
//! * `target` (TargetConfig) **required** — The version of the experiment's target to run.
//!   Hosted runs support only agentCoreRuntime.
//! * `dataset` (ExperimentRunDataset) **required** — The dataset to run, with source AGENTCORE,
//!   an id and a published version. Fails with FIELD_REQUIRED without a version, and the
//!   version cannot be DRAFT. Omit caseCount and contentHash.
//! * `control` (ControlSource) — An optional control to compare the run with. A target control
//!   starts a second run on the same dataset alongside this one, which counts toward the
//!   experiment's run quota. Required by rules that use vsControl or paired metrics
//!   (RULE_CONTROL_REQUIRED).
//! * `metadata` (RunMetadataMap, len ..50) — Additional details about what the run tested.
//! * `description` (Description, len 0..1024, sensitive) — An optional description of the run.
//!
//! ## Output
//!
//! * `run` (ExperimentRunDetails) **required** — The run that was started.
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
#[smithy_macros::operation_error("com.amazonaws.cloudwatchomni#StartExperimentRun")]
#[derive(Debug)]
pub enum StartExperimentRunErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::start_experiment_run::StartExperimentRunError`).
pub type StartExperimentRunError = crate::scaffolded::Scaffolded<StartExperimentRunErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel.
impl From<StartExperimentRunErrorModeled> for StartExperimentRunError {
    fn from(modeled: StartExperimentRunErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `StartExperimentRun` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type.
pub struct StartExperimentRun<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> StartExperimentRun<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for StartExperimentRun<Eng>
{
    type Input = StartExperimentRunInput;
    type Output = StartExperimentRunOutput;
    type Error = StartExperimentRunError;

    const NAME: &'static str = "StartExperimentRun";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::START_EXPERIMENT_RUN_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::START_EXPERIMENT_RUN_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            StartExperimentRunError::from(StartExperimentRunErrorModeled::InternalServerException(
                InternalServerException {
                    message: "the CloudWatchOmni store is unavailable".to_string(),
                    error_code: None,
                },
            ))
        })?;

        let producer_principal = crate::state::caller_principal(ctx);
        let at = crate::state::now();
        let mut store = state.lock();

        // A run belongs to one experiment, so an id the store holds no experiment under has no
        // run to start in — the same miss every other experiment operation reports for it.
        let Some(experiment) = store.experiments.get_mut(&input.experiment_id) else {
            drop(store);
            audit(ctx, &input, "refused_unknown_experiment");
            return Err(StartExperimentRunErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: crate::state::experiment_not_found_message(&input.experiment_id),
                    resource_type: Some(crate::state::EXPERIMENT_RESOURCE_TYPE.to_string()),
                    resource_id: Some(input.experiment_id.clone()),
                    error_code: None,
                },
            )
            .into());
        };

        // "Repeated requests with the same token return the original run instead of starting
        // another": read before anything is decided, because a retry asks for no second run.
        // The token is held on the run it started, so a token whose run is gone names none to
        // answer with and the request is handled as the start it is.
        if let Some(started) = input.client_token.as_deref().and_then(|token| {
            experiment
                .runs
                .values()
                .find(|run| run.detail.start_token.as_deref() == Some(token))
        }) {
            let output = StartExperimentRunOutput {
                run: crate::state::experiment_run_details(experiment, started),
            };
            drop(store);
            audit(ctx, &input, "replayed_client_token");
            return Ok(output);
        }

        // Every rule this start is judged by, in one place
        // ([`crate::state::hosted_run_rejection`]) — the kind of target the service can run
        // itself first of all, because an experiment it cannot run has nothing for the rest of
        // the request to be judged against.
        if let Some(reason) = crate::state::hosted_run_rejection(&input, experiment) {
            drop(store);
            audit(ctx, &input, "refused_hosted_run_definition");
            return Err(validation(&reason));
        }

        // "A target control starts a second run on the same dataset alongside this one, which
        // uses a second AgentCore batch evaluation and counts toward the experiment's run
        // quota" (`StartExperimentRunInput$control`), so both runs are counted against the
        // bound before either is written.
        let control_target = match &input.control {
            Some(ControlSource::Target(target)) => Some(target.clone()),
            _ => None,
        };
        let starting = 1 + usize::from(control_target.is_some());
        if experiment.runs.len() + starting > crate::state::RUN_QUOTA {
            drop(store);
            audit(ctx, &input, "refused_run_quota_exceeded");
            return Err(quota(format!(
                "this experiment already holds the maximum of {} runs",
                crate::state::RUN_QUOTA
            )));
        }

        // Nothing is refused from here on, so the run — and the live control run a target
        // control asks for — are written.
        let run_id = crate::state::mint_hosted_run_id();
        let seq = experiment
            .runs
            .values()
            .map(|run| run.seq)
            .max()
            .unwrap_or(0)
            + 1;
        // "The ID of the run this run is compared with, resolved when the run starts: either the
        // live control run or the earlier run" (`ExperimentRunDetails$controlRunId`): a live
        // control is the run this call starts beside the target run, and any other control names
        // a run the experiment already holds.
        let control_run_id = match &control_target {
            Some(target) => {
                let control_run_id = crate::state::mint_hosted_run_id();
                let control = hosted_run(
                    &input,
                    StartedRun {
                        run_id: control_run_id.clone(),
                        target: target.clone(),
                        // "For a CONTROL run, the ID of the run it is the control for"
                        // (`ExperimentRunDetails$targetRunId`), which is what makes this the
                        // CONTROL run of the two this call starts.
                        target_run_id: Some(run_id.clone()),
                        seq: seq + 1,
                    },
                    producer_principal.clone(),
                    at,
                );
                experiment.runs.insert(control_run_id.clone(), control);
                Some(control_run_id)
            }
            None => input
                .control
                .as_ref()
                .and_then(|control| crate::state::resolve_control_run(experiment, control)),
        };

        let mut started = hosted_run(
            &input,
            StartedRun {
                run_id: run_id.clone(),
                target: input.target.clone(),
                target_run_id: None,
                seq,
            },
            producer_principal,
            at,
        );
        started.summary.control_run_id = control_run_id;
        started.detail.start_token = input.client_token.clone();
        // The run this call answers with is the record it just wrote — the same projection
        // every later read of the run takes off it — so a reader and this caller are told the
        // same thing.
        let projected = started.clone();
        experiment.runs.insert(run_id, started);
        let output = StartExperimentRunOutput {
            run: crate::state::experiment_run_details(experiment, &projected),
        };
        drop(store);

        audit(ctx, &input, "started");
        Ok(output)
    }
}

/// Which of the (at most two) runs one start writes this is.
///
/// A start writes the run the caller asked for and, when the control it names is a target, the
/// live control run beside it — so what differs between the two is the id the service minted
/// for it, the version of the target it runs, the run it is the control FOR, and its place in
/// the experiment's creation order. Everything else about them is the one request.
struct StartedRun {
    /// The run id the service minted ([`crate::state::mint_hosted_run_id`]).
    run_id: String,
    /// "The version of the experiment's target that the run tested"
    /// (`ExperimentRunDetails$target`) — the one the request named, or the one its live control
    /// names for the control run.
    target: TargetConfig,
    /// "For a CONTROL run, the ID of the run it is the control for"
    /// (`ExperimentRunDetails$targetRunId`), and `None` for the run the caller asked for.
    target_run_id: Option<String>,
    /// Creation order within the experiment, so two runs started by one call keep the order
    /// they were created in.
    seq: u64,
}

/// The run this call starts, as it is stored: either the TARGET run the request asked for or the
/// live CONTROL run a target control asks for beside it.
///
/// Every member is read off the request or off the instant the run started; the members a run
/// only has once the service has run it — the case counts, the evaluator metrics, the verdict
/// and the completion instant — are absent until it does, and the progress of the AgentCore
/// batch evaluation is reported by that evaluation rather than declared here
/// ([`crate::state::experiment_run_details`]).
fn hosted_run(
    input: &StartExperimentRunInput,
    started: StartedRun,
    producer_principal: String,
    at: ::aws_smithy_types::DateTime,
) -> crate::state::StoredExperimentRun {
    let StartedRun {
        run_id,
        target,
        target_run_id,
        seq,
    } = started;
    // A run that is the control FOR another run is that experiment's live CONTROL run; the run
    // the caller asked for is its TARGET run — "The role of the run: TARGET, or CONTROL for a
    // live control run" (`ExperimentRunDetails$role`).
    let target_run = target_run_id.is_none();
    let role = if target_run {
        crate::state::RUN_ROLE_TARGET
    } else {
        crate::state::RUN_ROLE_CONTROL
    };
    // "Omit caseCount and contentHash" (`StartExperimentRunInput$dataset`): both are "Output
    // only for hosted runs", read off the dataset the batch evaluation ran rather than taken
    // from the request, so neither is held for a run nothing has run yet.
    let dataset = ExperimentRunDataset {
        case_count: None,
        content_hash: None,
        ..input.dataset.clone()
    };
    // "Output only; ignored on input" (`ExperimentRule$contentHash`): the rule is held with the
    // hash of its OWN content, whatever hash the request carried for it. The gates of the target
    // run's rule are what a comparison against the control is made against, so a live control run
    // carries no rule of its own to be gated by.
    let rule = input
        .rule
        .clone()
        .filter(|_| target_run)
        .map(crate::state::rule_with_content_hash);
    crate::state::StoredExperimentRun {
        seq,
        // "The time when the run started" — the instant this call started it, which is also
        // what the experiment's `latestRun` is ordered on.
        started_at: at,
        summary: crate::ops::types::ExperimentRunSummary {
            run_id: run_id.to_string(),
            // "Whether the run is reported by the caller's code or hosted by the service": the
            // service runs this one.
            source: crate::state::RUN_SOURCE_HOSTED.to_string(),
            // "The run starts as RUNNING and ends as COMPLETED, or as DID_NOT_FINISH when it is
            // stopped or fails."
            status: crate::state::RUN_STATUS_RUNNING.to_string(),
            status_reason: None,
            // "The producer that reports the run. Reported runs only"
            // (`ExperimentRunDetails$producer`): nobody reports a hosted run.
            producer_kind: None,
            target_version: crate::state::target_version(&target),
            dataset_source: Some(dataset.source.clone()),
            dataset_id: dataset.id.clone(),
            dataset_name: dataset.name.clone(),
            dataset_version: dataset.version.clone(),
            rule_name: rule.as_ref().and_then(|rule| rule.name.clone()),
            rule_content_hash: rule.as_ref().map(crate::state::rule_content_hash),
            metadata: input.metadata.clone(),
            description: input.description.clone(),
            // "Statistics from the agent's spans for the run, read after the run ended"
            // (`ExperimentRunDetails$traceStats`): a run that has not ended has none.
            trace_stats: None,
            verdict: None,
            verdict_reason_code: None,
            verdict_reason: None,
            pass_rate: None,
            control_pass_rate: None,
            role: role.to_string(),
            // Filled in by the caller for the target run, once the control it is compared with
            // is resolved; a live control run is compared with nothing itself.
            control_run_id: None,
            cases_total: None,
            passed: None,
            created_at: at,
            completed_at: None,
        },
        detail: crate::state::ReportedRun {
            producer: None,
            rule,
            // "What the run is compared against, as given" — the live control run is compared
            // with nothing of its own, so only the target run carries this.
            control: input.control.clone().filter(|_| target_run),
            target_run_id,
            evaluators: input.evaluators.clone(),
            target: Some(target),
            dataset: Some(dataset),
            producer_principal,
            updated_at: Some(at),
            ..crate::state::ReportedRun::default()
        },
    }
}

/// A refusal of a request this operation models a `ValidationException` for.
fn validation(message: &str) -> StartExperimentRunError {
    StartExperimentRunErrorModeled::ValidationException(ValidationException {
        message: message.to_string(),
        error_code: None,
    })
    .into()
}

/// A refusal of a start that would take the experiment past its own bound on how many runs it
/// holds.
fn quota(message: String) -> StartExperimentRunError {
    StartExperimentRunErrorModeled::ServiceQuotaExceededException(ServiceQuotaExceededException {
        message,
    })
    .into()
}

/// Record this state change, or the refusal of one, the way this service's other state changes
/// do: which access key id the request presented, what it asked for, and the outcome.
///
/// No secret is logged — an access key id is the public half the request already carries in
/// its SigV4 credential scope — and the run's `description` is `@sensitive`, so it is not
/// logged either.
fn audit(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    input: &StartExperimentRunInput,
    outcome: &str,
) {
    ::tracing::info!(
        operation = "StartExperimentRun",
        access_key_id = %::emulator_server::extract_akid(&ctx.parts().headers),
        experiment_id = %input.experiment_id,
        target = %crate::state::target_config_member(&input.target),
        evaluators = input.evaluators.len(),
        outcome = %outcome,
        "cloudwatchomni state change"
    );
}
