// SPDX-License-Identifier: CC0-1.0

//! What ONE ACTION EXECUTION reports: the record `ListActionExecutions` pages through,
//! built from the action's declaration and from the run the execution's plan holds for it
//! ([`execution::ActionRun`]).
//!
//! The status side of that is the part worth stating here: an action execution exists for
//! an action its execution has REACHED, and the status it carries is the outcome its own
//! run reported — or, while no outcome has been reported for it,
//! [`unreported_action_status`], which is what the execution's own state makes true of it.
//!
//! Nothing here reads the store: a record is built from one execution and one declaration,
//! so the listing cannot drift from what `GetPipelineState` reports about the same action.

use super::*;

/// One stored action execution: an action of a pipeline execution that the execution
/// has STARTED, as `ListActionExecutions` reports it.
///
/// Every member is either read from the declaration the execution runs, recorded when
/// the action started, or recorded when its outcome was reported — by an approver, by a
/// job worker, or by the execution plane's refusal to invent an outcome for work that
/// runs outside this emulator (see [`execution`]).
#[derive(Debug, Clone)]
pub struct ActionExecutionRecord {
    /// The generated id, modelled `ActionExecutionId`.
    pub action_execution_id: String,
    /// The execution this action execution belongs to.
    pub pipeline_execution_id: String,
    /// The pipeline whose execution it is, so the listing can select by pipeline.
    pub pipeline_name: String,
    /// The pipeline version the action ran at — the execution's version.
    pub pipeline_version: i32,
    /// The stage that contains the action.
    pub stage_name: String,
    /// The declared action's name.
    pub action_name: String,
    /// An `ActionExecutionStatus` value.
    pub status: String,
    /// When the action started.
    pub start_time: SystemTime,
    /// When this record last changed.
    pub last_update_time: SystemTime,
    /// The ARN of the principal that last changed this run, when a caller's own call did
    /// — the reviewer that answered an approval. `None` for a run only the execution
    /// plane moved.
    pub updated_by: Option<String>,
    /// The action's input, as its declaration configures it.
    pub input: ActionExecutionInput,
    /// What the action's run has produced SO FAR — empty collections while it has
    /// produced nothing ([`action_execution_output`]).
    pub output: ActionExecutionOutput,
}

impl ActionExecutionRecord {
    /// The action execution of `action_run` — the run of `action`, in `stage`, of
    /// `execution`.
    ///
    /// Everything about the RUN is read from the plan: the id it is reported under, the
    /// `ActionExecutionStatus` it carries, when it started, when it last changed and what
    /// its work produced.
    ///
    /// An action the execution has reached and that has not started its work yet is
    /// `InProgress`, which is what it is — for as long as the execution is still in
    /// flight. Once the execution has reached a terminal `PipelineExecutionStatus` that
    /// run was given up ([`unreported_action_status`]).
    ///
    /// The input is the declaration's: the action's type id, its configured
    /// `configuration`, the role that performs it, its Region, its variable namespace and
    /// the input artifacts it consumes — each by the name the declaration gives it,
    /// with no `s3location`, because the location an input artifact was read at is the
    /// producing action's output rather than this action's declaration.
    ///
    /// `ActionExecutionInput$roleArn` is "the ARN of the IAM service role that PERFORMS the
    /// declared action[, which] is assumed through the roleArn for the pipeline": the role
    /// it names is the one the ACTION DECLARES, assumed THROUGH the pipeline's role, so an
    /// action that declares none has no such role to report and the member is absent —
    /// reporting the pipeline's role there would name a role the declaration never gave
    /// the action. The rule a rule execution's own `roleArn` already follows
    /// ([`rules`]), on the same member of the same kind of record.
    ///
    /// `updatedBy` is the identity of the principal that last changed the run, which is
    /// recorded on the run itself when a caller's own call moved it.
    pub(super) fn of(
        execution: &PipelineExecutionRecord,
        action_run: &ActionRun,
        stage_name: &str,
        action: &ActionDeclaration,
        pipeline_region: Option<String>,
    ) -> Self {
        let configuration = action.configuration.clone();
        Self {
            action_execution_id: action_run.action_execution_id.clone(),
            pipeline_execution_id: execution.pipeline_execution_id.clone(),
            pipeline_name: execution.pipeline_name.clone(),
            pipeline_version: execution.pipeline_version,
            stage_name: stage_name.to_string(),
            action_name: action.name.clone(),
            status: action_run
                .status
                .clone()
                .unwrap_or_else(|| unreported_action_status(execution).to_string()),
            start_time: action_run.start_time.unwrap_or(execution.start_time),
            last_update_time: action_run.last_status_change,
            updated_by: action_run.last_updated_by.clone(),
            input: ActionExecutionInput {
                action_type_id: Some(action.action_type_id.clone()),
                resolved_configuration: configuration
                    .as_ref()
                    .and_then(|configuration| {
                        resolved_configuration(configuration, execution)
                    }),
                configuration,
                role_arn: action.role_arn.clone(),
                region: action.region.clone().or(pipeline_region),
                // `ActionExecutionInput$inputArtifacts` is "details of input artifacts of
                // the action that correspond to the action execution": the list belongs
                // to the action's input, so an action that declares none reports it EMPTY
                // rather than absent — a caller may iterate it without first telling an
                // action with no input artifacts from a missing member.
                //
                // WHERE each one is, is what the execution recorded for it: an input
                // artifact is the object an earlier action of this execution produced, so
                // the detail names that object — the same location the consuming action
                // was handed. One this execution has not produced (an action that has not
                // run, or one whose producer failed) has none to name, and the detail then
                // carries the artifact's name alone rather than a location nothing wrote.
                input_artifacts: Some(
                    action
                        .input_artifacts
                        .as_deref()
                        .unwrap_or_default()
                        .iter()
                        .map(|artifact| ArtifactDetail {
                            name: Some(artifact.name.clone()),
                            s3location: execution.artifacts.get(&artifact.name).map(
                                |location| S3Location {
                                    bucket: Some(location.bucket.clone()),
                                    key: Some(location.key.clone()),
                                },
                            ),
                        })
                        .collect(),
                ),
                namespace: action.namespace.clone(),
            },
            output: action_execution_output(execution, action_run, action),
        }
    }

    /// This action execution as `ListActionExecutions` reports it.
    pub fn to_detail(&self) -> ActionExecutionDetail {
        ActionExecutionDetail {
            pipeline_execution_id: Some(self.pipeline_execution_id.clone()),
            action_execution_id: Some(self.action_execution_id.clone()),
            pipeline_version: Some(self.pipeline_version),
            stage_name: Some(self.stage_name.clone()),
            action_name: Some(self.action_name.clone()),
            start_time: Some(to_date_time(self.start_time)),
            last_update_time: Some(to_date_time(self.last_update_time)),
            // The ARN of the user who last changed the execution: recorded when a
            // caller's own call moved this run (the reviewer that answered its
            // approval), and absent for a run only the execution plane moved.
            updated_by: self.updated_by.clone(),
            status: Some(self.status.clone()),
            input: Some(self.input.clone()),
            output: Some(self.output.clone()),
        }
    }
}

/// The `ActionExecutionStatus` an action of `execution` reports while its own run has
/// reported no outcome.
///
/// An action execution exists for an action its execution has REACHED, and the status it
/// then carries is what is true of that run: it is `InProgress` while the execution is
/// still in flight — the work is the execution's next, or is being performed — and
/// `Abandoned` once the execution has reached a terminal `PipelineExecutionStatus`,
/// because no worker, approver or engine will report an outcome for it any more. One rule
/// for every way an execution can end (superseded by a later one, stopped, failed at a
/// gate before the action ran), so a terminal execution never reports an action of its own
/// as still running.
pub(super) fn unreported_action_status(execution: &PipelineExecutionRecord) -> &'static str {
    match execution::is_terminal_status(&execution.status) {
        true => ACTION_STATUS_ABANDONED,
        false => ACTION_STATUS_IN_PROGRESS,
    }
}

/// What an action's run has produced SO FAR.
///
/// `ActionExecutionOutput` is the record of what the run PRODUCED, so it belongs to every
/// action execution a reader can see rather than only to one that has finished: a run that
/// has produced nothing yet produced an empty set of artifacts and an empty set of
/// variables, which is a FACT about that run and not a missing member. A client polling an
/// in-flight action may therefore iterate `outputArtifacts` and read `outputVariables`
/// without first telling an action that produced nothing from one whose output member is
/// absent.
///
/// What each member carries:
///
/// * `outputArtifacts` — the artifacts the run actually WROTE into the artifact store,
///   which are the artifact-store locations the execution recorded for the names this
///   action's declaration produces. A run that has not finished its work has written none
///   of them, so the list is empty until it has.
/// * `outputVariables` — what the RUN published ([`ActionRun::output_variables`]), so it is
///   reported for every action that published any; the `namespace` an action declares is
///   the prefix its execution's LATER actions resolve those variables through
///   ([`PipelineExecutionRecord::variables_map`]) and not a condition on reporting them.
/// * `executionResult` — what the run in the EXTERNAL system reported about itself, which
///   is reported only once something has been reported: a run nothing has reported an id, a
///   summary or a failure for has no result to state, so the member is absent rather than
///   present and empty. The structure itself is not a collection a caller iterates, so an
///   empty one would state nothing.
pub(super) fn action_execution_output(
    execution: &PipelineExecutionRecord,
    action_run: &ActionRun,
    action: &ActionDeclaration,
) -> ActionExecutionOutput {
    // Only a run that FINISHED its work wrote the artifacts its declaration names; one
    // still in flight has produced none of them yet, whatever location it was handed.
    let output_artifacts = match action_run.is_terminal() {
        false => Vec::new(),
        true => action
            .output_artifacts
            .as_deref()
            .unwrap_or_default()
            .iter()
            .filter_map(|artifact| {
                let location = execution.artifacts.get(&artifact.name)?;
                Some(ArtifactDetail {
                    name: Some(artifact.name.clone()),
                    s3location: Some(S3Location {
                        bucket: Some(location.bucket.clone()),
                        key: Some(location.key.clone()),
                    }),
                })
            })
            .collect(),
    };
    let output_variables: HashMap<String, String> = action_run
        .output_variables
        .iter()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    ActionExecutionOutput {
        output_artifacts: Some(output_artifacts),
        execution_result: action_execution_result(action_run),
        output_variables: Some(output_variables),
    }
}

/// What the run performing an action reported about itself, or `None` while nothing has
/// been reported for it.
///
/// `ActionExecutionResult` states the EXTERNAL run an action's work was performed as: the
/// id the provider names that run by, the summary the provider published for it, and the
/// `errorDetails` of a failure. A run none of those is known for — one whose work nothing
/// has performed yet, and one that was given up without anything having been reported for
/// it — has no result to state at all, so the member is absent rather than present and
/// empty. The message an approval request carries is the ACTION's own, not a report of
/// work performed, which is why it is held apart from the run's summary
/// ([`execution::ActionRun::request_summary`]) and states no result here.
fn action_execution_result(action_run: &ActionRun) -> Option<ActionExecutionResult> {
    let error_details = action_run.error.as_ref().map(|failure| ErrorDetails {
        code: Some(failure.code.clone()),
        // A sentence the party that performed the action PUBLISHED about a failure — the
        // provider's classification of the declaration, or the text a job worker reported
        // with its result — is its summary for the execution, reported once, as
        // `externalExecutionSummary` below, rather than again here. A failure this service
        // accounts for itself is explained beside the code
        // ([`execution::ActionFailure::reported_as_summary`]).
        message: (!failure.reported_as_summary).then(|| failure.message.clone()),
    });
    if action_run.external_execution_id.is_none()
        && action_run.summary.is_none()
        && error_details.is_none()
    {
        return None;
    }
    Some(ActionExecutionResult {
        external_execution_id: action_run.external_execution_id.clone(),
        // What the run that performed the work reported about it, which is the same text
        // the action's state reports as its `summary`.
        external_execution_summary: action_run.summary.clone(),
        external_execution_url: None,
        error_details,
        log_stream_arn: None,
    })
}
