// SPDX-License-Identifier: CC0-1.0

//! @op ListExperimentRuns
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `ListExperimentRuns::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request. Reach the
//! store through [`crate::state::service_state`] and read it through the guard it hands back.
//!
//! The page is a reading of the runs the experiment HOLDS: the summary each run already
//! reports to every reader of it, ordered the way this operation documents and cut at the
//! page size the request asked for, resuming from the cursor the previous page minted
//! ([`crate::state::encode_experiment_run_page_token`]). Nothing about a run is remembered
//! for the listing, so a run created, reported into, ended or deleted moves what the next
//! page reports without this operation writing anything.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `ListExperimentRuns`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json")
//! ```
//!
//! Lists the runs of an experiment. Returns a summary for each run, newest first. Use
//! GetExperimentRun to retrieve a single run's full details.
//!
//! ## Input
//!
//! * `experimentId` (ExperimentId, len 30..30, pattern ^exp-[0-9A-Z]{26}$) **required** — The
//!   ID of the experiment to list runs for.
//! * `maxResults` (Integer, default 50) **required** — The maximum number of runs to return
//!   in one page, from 1 to 100. Defaults to 50.
//! * `nextToken` (NextToken, len 1..2048) — A token to retrieve the next page of results.
//!
//! ## Output
//!
//! * `items` (ExperimentRunSummaryList, len ..100) **required** — The summaries of the
//!   experiment's runs on this page, newest first.
//! * `nextToken` (NextToken, len 1..2048) — A token to retrieve the next page of results, or
//!   null if there are no more results.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The caller is not authorized to perform this
//!   action.
//! * `InternalServerException` (HTTP 500) — An unexpected error occurred while processing the
//!   request.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource does not exist.
//! * `ThrottlingException` (HTTP 429) — The request was throttled due to exceeding the
//!   allowed request rate.
//! * `ValidationException` (HTTP 400) — A parameter is specified incorrectly.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListExperimentRunsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListExperimentRunsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.cloudwatchomni#ListExperimentRuns")]
#[derive(Debug)]
pub enum ListExperimentRunsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_experiment_runs::ListExperimentRunsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ListExperimentRunsError = crate::scaffolded::Scaffolded<ListExperimentRunsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListExperimentRunsErrorModeled> for ListExperimentRunsError {
    fn from(modeled: ListExperimentRunsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListExperimentRuns` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListExperimentRuns<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListExperimentRuns<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListExperimentRuns<Eng>
{
    type Input = ListExperimentRunsInput;
    type Output = ListExperimentRunsOutput;
    type Error = ListExperimentRunsError;

    const NAME: &'static str = "ListExperimentRuns";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_EXPERIMENT_RUNS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_EXPERIMENT_RUNS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            ListExperimentRunsError::from(ListExperimentRunsErrorModeled::InternalServerException(
                InternalServerException {
                    message: "the CloudWatchOmni store is unavailable".to_string(),
                    error_code: None,
                },
            ))
        })?;

        // A token this service did not mint for a listing of THIS experiment's runs cannot
        // name a resume point, so it is a bad request rather than an empty page — as in every
        // other paged read of this service.
        let already_reported = match input.next_token.as_deref() {
            None => 0_usize,
            Some(token) => {
                crate::state::decode_experiment_run_page_token(&input.experiment_id, token)
                    .and_then(|returned| usize::try_from(returned).ok())
                    .ok_or_else(|| {
                        audit(ctx, &input, "refused_invalid_next_token");
                        ListExperimentRunsError::from(
                            ListExperimentRunsErrorModeled::ValidationException(
                                ValidationException {
                                    message: crate::state::INVALID_NEXT_TOKEN_MESSAGE.to_string(),
                                    error_code: None,
                                },
                            ),
                        )
                    })?
            }
        };

        // "The maximum number of runs to return in one page, from 1 to 100. Defaults to 50" —
        // the `@range` is already enforced at the boundary, and a request that carries no page
        // size takes the default the member declares.
        let page_size = usize::try_from(input.max_results)
            .ok()
            .filter(|size| *size > 0)
            .unwrap_or_else(|| {
                usize::try_from(crate::state::DEFAULT_EXPERIMENT_RUN_PAGE_SIZE).unwrap_or(1)
            });

        let store = state.lock();
        // A run belongs to one experiment, so an id the store holds no experiment under names
        // no collection of runs to list.
        let Some(experiment) = store.experiments.get(&input.experiment_id) else {
            drop(store);
            audit(ctx, &input, "refused_unknown_experiment");
            return Err(ListExperimentRunsErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: crate::state::experiment_not_found_message(&input.experiment_id),
                    resource_type: Some(crate::state::EXPERIMENT_RESOURCE_TYPE.to_string()),
                    resource_id: Some(input.experiment_id.clone()),
                    error_code: None,
                },
            )
            .into());
        };

        let ordered = experiment.runs_newest_first();
        // The page resumes where the last one stopped: the cursor counts the runs already
        // reported, so a page past the end of the sequence is an empty page rather than a
        // failure.
        let remaining = ordered.get(already_reported..).unwrap_or(&[]);
        let page_len = page_size.min(remaining.len());
        // Every member is read off the RECORD — the summary the run reports to every reader of
        // it — so one run cannot report one thing to this listing and another to a read of it.
        let items: Vec<ExperimentRunSummary> = remaining[..page_len]
            .iter()
            .map(|run| run.summary.clone())
            .collect();
        // A token only when runs remain beyond this page.
        let next_token = (remaining.len() > page_len).then(|| {
            crate::state::encode_experiment_run_page_token(
                &input.experiment_id,
                u64::try_from(already_reported + page_len).unwrap_or(u64::MAX),
            )
        });
        drop(store);

        audit(ctx, &input, "read");
        Ok(ListExperimentRunsOutput { items, next_token })
    }
}

/// Record this read the way this service's other reads of a run record one: which access key
/// id the request presented, what it asked for, and the outcome.
fn audit(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    input: &ListExperimentRunsInput,
    outcome: &str,
) {
    ::tracing::info!(
        operation = "ListExperimentRuns",
        access_key_id = %::emulator_server::extract_akid(&ctx.parts().headers),
        experiment_id = %input.experiment_id,
        outcome = %outcome,
        "cloudwatchomni read"
    );
}
