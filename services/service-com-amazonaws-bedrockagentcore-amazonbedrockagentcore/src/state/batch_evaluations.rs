// SPDX-License-Identifier: CC0-1.0

//! The batch-evaluation plane's state: the batch evaluation jobs this service holds.
//!
//! A batch evaluation job is MINTED by `StartBatchEvaluation` — the call that starts it
//! chooses the data source its agent session traces are pulled from, the evaluators and
//! insights to run and where the results are written, and this emulator mints the
//! `batchEvaluationId` and the ARN it is addressed by ([`mint_batch_evaluation_id`],
//! [`batch_evaluation_arn`]). `GetBatchEvaluation` reports one of them back, so a
//! `batchEvaluationId` this plane holds no job for is refused with the shared
//! not-found sentence ([`super::resource_not_found_message`]).
//!
//! WHERE A JOB'S RESULTS GO is the SERVICE's decision, taken once by the start
//! ([`resolved_output_config`]): the output configuration the request carried has the values
//! this service decides filled in — the metrics namespace it publishes under when none was
//! named, the group it manages for results when none was named, and the log stream of the
//! job's own run — and that RESOLVED configuration is what the record holds, so the start and
//! every later read of the job report the destination in force rather than echoing the
//! request or leaving the member unset.
//!
//! A job's `status` is read off the CLOCK and its own RUN rather than stored:
//! `StartBatchEvaluation` answers 202 Accepted, so a job that was just started is still
//! `PENDING`, is `IN_PROGRESS` once [`BATCH_EVALUATION_TRANSITION_SPAN`] has passed and
//! has run to its end once [`BATCH_EVALUATION_RUN_SPAN`] has passed AND the run that evaluates
//! its sessions has finished, with no call needed to make it so
//! ([`BatchEvaluationRecord::status_as_of`]). Nothing is slept for and nothing is
//! written by a read: the instants a transition falls due follow from the instant the
//! job was started and from what its run has got through.
//!
//! WHAT THE JOB ACTUALLY DOES is carried out by its own run ([`super::run_batch_evaluation`]),
//! which the start sets going: the agent sessions the data source holds are read out of the log
//! groups the job was pointed at, each of them is RATED by each of the job's evaluators
//! ([`super::rate_session`]), one result per session is written into the destination the output
//! configuration resolved to, one datapoint per score is published into the metrics namespace it
//! resolved to, and the sessions it got through and the scores it recorded are kept on the job
//! ([`BatchEvaluationRecord::evaluated_sessions`], [`BatchEvaluationRecord::scores`]).
//!
//! HOW FAR THROUGH ITS SESSIONS a job is follows the same clock: `evaluationResults` carries
//! the job's PROGRESS counters ([`BatchEvaluationRecord::evaluation_results_as_of`]) — how many
//! of the sessions it has to evaluate the lifecycle has carried it through — beside what its
//! evaluators MADE of the sessions those counters count as evaluated
//! ([`BatchEvaluationRecord::evaluator_summaries`]), which is folded from the scores the run
//! itself recorded. The two halves of one report are about the same sessions, so a job counting
//! no session as completed reports no per-evaluator statistics either.
//!
//! `StopBatchEvaluation` and `DeleteBatchEvaluation` are the two calls that end a job, and
//! both are decided by the status it is in when they arrive. A stop is accepted only while
//! there is still work to end ([`BATCH_EVALUATION_STOPPABLE_STATUSES`]) — a stop of a job
//! with no work left is refused with this plane's fixed conflict sentence
//! ([`BATCH_EVALUATION_NOT_STOPPABLE_MESSAGE`]) — and from then on
//! the job is on the STOP's clock — `STOPPING`, then `STOPPED` one span later. A delete is
//! accepted only once the job has finished ([`BATCH_EVALUATION_TERMINAL_STATUSES`]), and
//! it removes the record, so the id it addressed afterwards resolves to nothing at all.
//!
//! The plane has an explicit ceiling: `StartBatchEvaluation` is its growth site and a
//! caller chooses both the names it starts jobs under and the `clientToken` each insert
//! is recorded with, so it is bounded by [`MAX_BATCH_EVALUATIONS`] and
//! [`MAX_BATCH_EVALUATION_IDEMPOTENCY_RECORDS`], each evicting its least recently
//! started record once that maximum is passed.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use crate::ops::types::{
    BatchEvaluationSummary, CloudWatchOutputConfig, DataSourceConfig, DatasetExecutionDetails,
    EvaluationJobResults, EvaluationMetadata, Evaluator, EvaluatorStatistics, EvaluatorSummary,
    Insight, OutputConfig, SessionFilterConfig, StartBatchEvaluationInput,
};

use super::{
    mint_named_resource_id, resource_not_found_message, NotFoundResource, ARN_SERVICE,
    ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState,
};

/// The most batch evaluation jobs this emulator retains; the least recently started one
/// is evicted once the store passes it.
///
/// An EMULATOR ceiling, not an AWS quota: every `StartBatchEvaluation` appends a record,
/// so without one a caller looping on the start would grow the process heap without end.
pub const MAX_BATCH_EVALUATIONS: usize = 256;

/// The most `StartBatchEvaluation` `clientToken` records this emulator retains.
pub const MAX_BATCH_EVALUATION_IDEMPOTENCY_RECORDS: usize = 1_000;

/// How long a batch evaluation job's lifecycle takes to reach each of its steps: `PENDING`
/// until one span has passed, `IN_PROGRESS` for the span after that.
///
/// `StartBatchEvaluation` answers 202 Accepted — the job is accepted for execution
/// rather than finished — and AWS publishes no duration for how long a batch evaluation
/// takes (it depends on how many sessions the data source yields), so this span is the
/// EMULATOR's own. What is chosen is the RUN: a job settles one [`BATCH_EVALUATION_RUN_SPAN`]
/// after the call that started it, the span this tree gives a clock-owed settling. The run
/// passes through two statuses on its way there and both have to be observable, so one step is
/// HALF of that run rather than a span of its own — long enough that a caller which starts a job
/// and reads it back at once still sees the transient status and its state errors, and short
/// enough that a client polling for the job's own results is not held up by the emulator.
pub const BATCH_EVALUATION_TRANSITION_SPAN: Duration = Duration::from_millis(1_500);

/// How long a batch evaluation job takes to reach a terminal status, counted from the start
/// that accepted it: the span a clock-owed settling of this emulator is due after the call that
/// starts it. The run passes through `PENDING` and `IN_PROGRESS` inside it
/// ([`BATCH_EVALUATION_TRANSITION_SPAN`] each).
pub const BATCH_EVALUATION_RUN_SPAN: Duration = Duration::from_secs(3);

/// `BatchEvaluationStatus` for a job that has been accepted and has not started running
/// yet (source: smithy_query query="shape" shape="BatchEvaluationStatus", values PENDING
/// | IN_PROGRESS | COMPLETED | COMPLETED_WITH_ERRORS | FAILED | STOPPING | STOPPED |
/// DELETING).
pub const BATCH_EVALUATION_STATUS_PENDING: &str = "PENDING";

/// `BatchEvaluationStatus` for a job that is running, from the same enum.
pub const BATCH_EVALUATION_STATUS_IN_PROGRESS: &str = "IN_PROGRESS";

/// `BatchEvaluationStatus` for a job that has run to its end, from the same enum.
pub const BATCH_EVALUATION_STATUS_COMPLETED: &str = "COMPLETED";

/// `BatchEvaluationStatus` for a job that ran to its end but could not evaluate every
/// session it was given, from the same enum.
pub const BATCH_EVALUATION_STATUS_COMPLETED_WITH_ERRORS: &str = "COMPLETED_WITH_ERRORS";

/// `BatchEvaluationStatus` for a job that gave up, from the same enum.
pub const BATCH_EVALUATION_STATUS_FAILED: &str = "FAILED";

/// `BatchEvaluationStatus` for a job a stop has been asked for but has not taken effect
/// yet, from the same enum.
pub const BATCH_EVALUATION_STATUS_STOPPING: &str = "STOPPING";

/// `BatchEvaluationStatus` for a job a stop ended, from the same enum.
pub const BATCH_EVALUATION_STATUS_STOPPED: &str = "STOPPED";

/// `BatchEvaluationStatus` for a job a delete has been accepted for, from the same enum —
/// the status the delete reports back for the deletion it accepted.
pub const BATCH_EVALUATION_STATUS_DELETING: &str = "DELETING";

/// The statuses a batch evaluation job has FINISHED in: a job in one of them is running
/// no longer, so there is no work left for a delete to interrupt. Every other value of
/// `BatchEvaluationStatus` names a job that is still on its way somewhere (`PENDING`,
/// `IN_PROGRESS`, `STOPPING`, `DELETING`).
///
/// The order is the order [`batch_evaluation_not_deletable_message`] lists them in.
pub const BATCH_EVALUATION_TERMINAL_STATUSES: [&str; 4] = [
    BATCH_EVALUATION_STATUS_COMPLETED,
    BATCH_EVALUATION_STATUS_COMPLETED_WITH_ERRORS,
    BATCH_EVALUATION_STATUS_FAILED,
    BATCH_EVALUATION_STATUS_STOPPED,
];

/// Whether a job reported under `status` has finished
/// ([`BATCH_EVALUATION_TERMINAL_STATUSES`]) — which is what decides whether a delete of
/// it can be accepted.
#[must_use]
pub fn batch_evaluation_status_is_terminal(status: &str) -> bool {
    BATCH_EVALUATION_TERMINAL_STATUSES.contains(&status)
}

/// The message a delete of a batch evaluation job that has not finished is refused with.
///
/// The sentence names the status the job is in at the instant of the delete — its only
/// variable part — and then the statuses a job can be deleted in
/// ([`BATCH_EVALUATION_TERMINAL_STATUSES`]), so a caller is told both what blocks the
/// delete and what to wait for.
#[must_use]
pub fn batch_evaluation_not_deletable_message(status: &str) -> String {
    let [first, second, third, last] = BATCH_EVALUATION_TERMINAL_STATUSES;
    format!(
        "Cannot delete batch evaluation in status {status}. \
         Only {first}, {second}, {third}, or {last} evaluations can be deleted."
    )
}

/// The statuses a batch evaluation job can be STOPPED in: a stop ends work that is still
/// owed, so there has to be some. Every other value of `BatchEvaluationStatus` names a
/// job whose run is already over or already ending.
pub const BATCH_EVALUATION_STOPPABLE_STATUSES: [&str; 2] = [
    BATCH_EVALUATION_STATUS_PENDING,
    BATCH_EVALUATION_STATUS_IN_PROGRESS,
];

/// Whether a job reported under `status` still has work a stop could end
/// ([`BATCH_EVALUATION_STOPPABLE_STATUSES`]) — which is what decides whether a stop of it
/// can be accepted.
#[must_use]
pub fn batch_evaluation_status_is_stoppable(status: &str) -> bool {
    BATCH_EVALUATION_STOPPABLE_STATUSES.contains(&status)
}

/// The whole `ConflictException` message a stop of a batch evaluation job that has no work
/// left to end is refused with — FIXED text, exactly as this plane's not-found sentence
/// ([`BATCH_EVALUATION_NOT_FOUND_MESSAGE`]) is.
///
/// The batch-evaluation API words a conflicting change after the resource the request
/// failed to change and the retry that would succeed, so nothing of the request or of the
/// store appears in it: not the `batchEvaluationId` the call spelled, not the status the
/// job is in and not the statuses a stop is still possible in
/// ([`BATCH_EVALUATION_STOPPABLE_STATUSES`], which decides the refusal but is not reported
/// by it).
pub const BATCH_EVALUATION_NOT_STOPPABLE_MESSAGE: &str =
    "Failed to update the resource as a concurrent request modified the resource. \
     Retry the request after the other request has completed.";

/// The message a lookup of a batch evaluation job that this plane holds none for is
/// refused with — the whole `ResourceNotFoundException` message, which is FIXED text: the
/// batch-evaluation API words this refusal after the resource the request failed to reach
/// and the retry that would succeed, so neither the `batchEvaluationId` the request
/// spelled nor the resource type appears in it.
///
/// One sentence for every caller that misses — the read, the listing's own lookups and the
/// delete, including a delete or a read of an id a delete has already removed — so the
/// "gone" answer cannot be worded two ways.
pub const BATCH_EVALUATION_NOT_FOUND_MESSAGE: &str =
    "Failed to retrieve the resource because it doesn't exist. \
     Retry the request with a different resource identifier.";

/// How `StartBatchEvaluation` refuses a `clientToken` that already started a job from a
/// DIFFERENT request.
///
/// An `@idempotencyToken` identifies ONE request, so a token coming back beside another payload is
/// not a replay of the job it started and cannot be answered with that job: the token already
/// names a resource and this request asks for another, which is the state conflict the operation
/// models `ConflictException` (HTTP 409) for — "when trying to create a resource that already
/// exists" (source: smithy_query query="shape" shape="ConflictException"). The token the request
/// sent is the sentence's only variable part, so a client reads which token it has spent, and
/// nothing of the earlier request is disclosed.
#[must_use]
pub fn batch_evaluation_client_token_mismatch_message(client_token: &str) -> String {
    format!("clientToken '{client_token}' was already used with a different request payload")
}

/// How `StartBatchEvaluation` refuses a `batchEvaluationName` this account already holds a job
/// under.
///
/// A batch evaluation job is a NAMED resource of the account, so a start under a name already
/// taken asks for a resource that already exists — the state conflict this operation models
/// `ConflictException` (HTTP 409) for, "when trying to create a resource that already exists"
/// (source: smithy_query query="shape" shape="ConflictException"). The name the request asked
/// for is the sentence's only variable part, so a client reads which name is taken and nothing
/// of the job holding it is disclosed.
///
/// What ALREADY EXISTS means is the other half of the rule
/// ([`BatchEvaluationRecord::start_answered`]): a job exists under its name from the moment the
/// start that created it has been answered, so two starts under one name that are each admitted
/// before either has been answered both mint their own job.
#[must_use]
pub fn batch_evaluation_name_taken_message(batch_evaluation_name: &str) -> String {
    format!(
        "A batch evaluation with name '{batch_evaluation_name}' already exists for this account."
    )
}

/// How a start is refused when the time range its data source selects sessions by does not run
/// forwards.
///
/// A range selects "sessions with activity at or after this timestamp" (`startTime`) and
/// "sessions with activity before this timestamp" (`endTime`) (source: smithy_query
/// query="shape" shape="SessionFilterConfig"), so a range whose start is not before its end
/// selects no session at all and is refused rather than started as a job with nothing to
/// evaluate. The sentence names the member path and the requirement and has no variable part:
/// it states what has to hold of the range, not what either side of it carried.
pub const BATCH_EVALUATION_TIME_RANGE_ORDER_MESSAGE: &str =
    "timeRange.startTime must be before timeRange.endTime";

/// Whether `range` runs forwards ([`BATCH_EVALUATION_TIME_RANGE_ORDER_MESSAGE`]).
///
/// A bound the request left out bounds nothing on that side, so only a range carrying BOTH of
/// them can fail to run forwards. The two instants are compared at the resolution a modelled
/// timestamp carries — whole seconds and the nanoseconds inside one — so a range of less than a
/// second still runs forwards.
#[must_use]
pub fn time_range_runs_forwards(range: &SessionFilterConfig) -> bool {
    let (Some(start), Some(end)) = (range.start_time, range.end_time) else {
        return true;
    };
    (start.secs(), start.subsec_nanos()) < (end.secs(), end.subsec_nanos())
}

/// The CloudWatch metrics namespace a job's result metrics are published under when the
/// request named none: "If you omit this value, the service publishes metrics to
/// `Bedrock-AgentCore/Evaluations`" (source: smithy_query query="shape"
/// shape="CloudWatchOutputConfig", member `metricsNamespace`). A caller who named one keeps
/// it.
pub const DEFAULT_METRICS_NAMESPACE: &str = "Bedrock-AgentCore/Evaluations";

/// The `ResultDestination` a job's results are written to a DEDICATED results log group
/// under — "`DEDICATED_LOG_GROUP` (default) – Writes results to a dedicated result log
/// group" — beside `SOURCE_LOG_GROUP`, which writes them back to the log group the traces
/// were read from and names no group of its own (source: smithy_query query="shape"
/// shape="CloudWatchOutputConfig", member `resultDestination`).
pub const RESULT_DESTINATION_DEDICATED_LOG_GROUP: &str = "DEDICATED_LOG_GROUP";

/// The log group batch evaluation results are written to when the request named none: the
/// "service-managed default group" of this service's reserved
/// `/aws/bedrock-agentcore/evaluations/` namespace, which a caller-named group may not be
/// under (source: smithy_query query="shape" shape="CloudWatchOutputConfig", member
/// `logGroupName`). Fixed: the service writes into its own namespace and the caller names no
/// part of it; one job's results are told apart from another's by the log STREAM
/// ([`results_log_stream`]), not by the group.
pub const DEFAULT_RESULTS_LOG_GROUP: &str =
    "/aws/bedrock-agentcore/evaluations/batch-evaluations/results/default";

/// The log group name namespace this SERVICE keeps for itself: "The name can't be under the
/// service-reserved `/aws/bedrock-agentcore/evaluations/` namespace, apart from the
/// service-managed default group" (source: smithy_query query="shape"
/// shape="CloudWatchOutputConfig", member `logGroupName`).
pub const RESERVED_RESULTS_LOG_GROUP_NAMESPACE: &str = "/aws/bedrock-agentcore/evaluations/";

/// Whether `named` is a log group a caller may not direct results to: one under the namespace
/// this service reserves ([`RESERVED_RESULTS_LOG_GROUP_NAMESPACE`]) other than the one group
/// the service manages there itself ([`DEFAULT_RESULTS_LOG_GROUP`]), which is the documented
/// exception.
#[must_use]
pub fn is_reserved_results_log_group(named: &str) -> bool {
    named.starts_with(RESERVED_RESULTS_LOG_GROUP_NAMESPACE) && named != DEFAULT_RESULTS_LOG_GROUP
}

/// What a start naming a group in that namespace is refused with: the member it was refused
/// over, the namespace it may not be under and the one group there that is the exception.
#[must_use]
pub fn reserved_results_log_group_message() -> String {
    format!(
        "logGroupName must not be under the service-reserved namespace \
         '{RESERVED_RESULTS_LOG_GROUP_NAMESPACE}' (except the default group \
         '{DEFAULT_RESULTS_LOG_GROUP}')."
    )
}

/// The metrics namespace prefix AWS keeps for the namespaces its own services publish under:
/// a caller-named one "can't begin with `AWS/`" (source: smithy_query query="shape"
/// shape="CloudWatchOutputConfig", member `metricsNamespace`).
pub const RESERVED_METRICS_NAMESPACE_PREFIX: &str = "AWS/";

/// Whether `named` is a metrics namespace a caller may not publish results under.
#[must_use]
pub fn is_reserved_metrics_namespace(named: &str) -> bool {
    named.starts_with(RESERVED_METRICS_NAMESPACE_PREFIX)
}

/// What a start naming such a namespace is refused with: the member and the prefix it may not
/// begin with.
#[must_use]
pub fn reserved_metrics_namespace_message() -> String {
    format!("metricsNamespace must not use the reserved '{RESERVED_METRICS_NAMESPACE_PREFIX}' prefix.")
}

/// The `ResultDestination` a job's results are written back to the log group its traces were
/// read from under: "`SOURCE_LOG_GROUP` – Writes results back to the log group that the agent
/// traces were read from. If you use this value, don't specify `logGroupName`" (same member as
/// [`RESULT_DESTINATION_DEDICATED_LOG_GROUP`]).
pub const RESULT_DESTINATION_SOURCE_LOG_GROUP: &str = "SOURCE_LOG_GROUP";

/// What a start that names a log group BESIDE that destination is refused with: the member
/// that does not apply and the destination it does not apply under.
#[must_use]
pub fn log_group_name_with_source_destination_message() -> String {
    format!(
        "logGroupName must not be specified when resultDestination is \
         {RESULT_DESTINATION_SOURCE_LOG_GROUP}; results are written to each session's source \
         log group."
    )
}

/// The log stream ONE job's results are written to: the run of the job the start minted the
/// id for.
///
/// The stream is the SERVICE's to name — a job's results go to the stream of its own run,
/// whatever stream the request asked for — and the name is a function of the job rather than
/// of anything the caller sent. Every character of it is one CloudWatch Logs admits in a
/// stream name (`LogStreamName` is `^[^:*]*$`, source: smithy_query query="shape"
/// shape="CloudWatchOutputConfig").
#[must_use]
pub fn results_log_stream(batch_evaluation_id: &str) -> String {
    format!("run-{batch_evaluation_id}")
}

/// The output configuration a job is STARTED, stored and reported with, for the `requested`
/// one the starting request carried: the destination the caller asked for with the values the
/// SERVICE decides filled in.
///
/// `cloudWatchConfig` is the only member of `OutputConfig` and its `resultDestination`
/// defaults to [`RESULT_DESTINATION_DEDICATED_LOG_GROUP`], so a start that carried no output
/// configuration at all is one whose results are written to the group this service manages
/// for them ([`DEFAULT_RESULTS_LOG_GROUP`]) under the stream of its own run
/// ([`results_log_stream`]) with metrics published to [`DEFAULT_METRICS_NAMESPACE`] — which is
/// what a client reads the response for, so the resolved configuration is what the record
/// holds and what the start and every later read of the job report.
///
/// A caller who named a log group or a metrics namespace keeps it; a job whose results go
/// back to the SOURCE log group names no group of its own, so no group is filled in for it.
#[must_use]
pub fn resolved_output_config(
    batch_evaluation_id: &str,
    requested: Option<OutputConfig>,
) -> OutputConfig {
    let OutputConfig::cloudWatchConfig(mut cloud_watch) =
        requested.unwrap_or(OutputConfig::cloudWatchConfig(CloudWatchOutputConfig {
            log_group_name: None,
            log_stream_name: None,
            metrics_namespace: None,
            result_destination: RESULT_DESTINATION_DEDICATED_LOG_GROUP.to_string(),
        }));
    // The member carries the modelled default on the wire, so a request that stated no
    // destination is one whose results go to the dedicated group.
    if cloud_watch.result_destination.is_empty() {
        cloud_watch.result_destination = RESULT_DESTINATION_DEDICATED_LOG_GROUP.to_string();
    }
    if cloud_watch.result_destination == RESULT_DESTINATION_DEDICATED_LOG_GROUP
        && cloud_watch
            .log_group_name
            .as_ref()
            .is_none_or(|named| named.is_empty())
    {
        cloud_watch.log_group_name = Some(DEFAULT_RESULTS_LOG_GROUP.to_string());
    }
    cloud_watch.log_stream_name = Some(results_log_stream(batch_evaluation_id));
    if cloud_watch
        .metrics_namespace
        .as_ref()
        .is_none_or(|named| named.is_empty())
    {
        cloud_watch.metrics_namespace = Some(DEFAULT_METRICS_NAMESPACE.to_string());
    }
    OutputConfig::cloudWatchConfig(cloud_watch)
}

/// What a replayed `clientToken` is decided against: a canonical rendering of every member of
/// `StartBatchEvaluation`'s payload BESIDE the token itself, so two requests that ask for the
/// same work read the same and a token coming back beside any other payload is told apart from a
/// replay of the job it started.
///
/// The two MAPS of that payload — the job's `tags` and a session metadata entry's own `metadata`
/// — are rendered from their SORTED entries, because a map has no order of its own: the same map
/// would otherwise render two ways from one request to the next and a replay would read as a
/// different request.
///
/// It is bounded by the request it renders: every member of it is one the job's record already
/// holds, inside the bounds the request boundary already holds that request to, and one
/// fingerprint is kept per job ([`MAX_BATCH_EVALUATIONS`]).
#[must_use]
pub fn batch_evaluation_request_fingerprint(input: &StartBatchEvaluationInput) -> String {
    [
        format!("batchEvaluationName={:?}", input.batch_evaluation_name),
        format!("description={:?}", input.description),
        format!("dataSourceConfig={:?}", input.data_source_config),
        format!("evaluators={:?}", input.evaluators),
        format!("insights={:?}", input.insights),
        format!("outputConfig={:?}", input.output_config),
        format!(
            "datasetExecutionConfig={:?}",
            input.dataset_execution_config
        ),
        format!("kmsKeyArn={:?}", input.kms_key_arn),
        format!("tags={}", sorted_entries(input.tags.as_ref())),
        format!(
            "evaluationMetadata={}",
            session_metadata_text(input.evaluation_metadata.as_ref())
        ),
    ]
    .join("\n")
}

/// One string map as the text a fingerprint carries it as: its entries in key order, so one map
/// has one rendering.
fn sorted_entries(map: Option<&HashMap<String, String>>) -> String {
    let Some(map) = map else {
        return "-".to_string();
    };
    let ordered: std::collections::BTreeMap<&str, &str> = map
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    format!("{ordered:?}")
}

/// The per-session evaluation metadata as the text a fingerprint carries it as: each entry in
/// the order the request listed them, with its own metadata map rendered by [`sorted_entries`].
fn session_metadata_text(metadata: Option<&EvaluationMetadata>) -> String {
    let Some(EvaluationMetadata::sessionMetadata(entries)) = metadata else {
        return "-".to_string();
    };
    entries
        .iter()
        .map(|entry| {
            format!(
                "{:?}/{:?}/{:?}/{}",
                entry.session_id,
                entry.test_scenario_id,
                entry.ground_truth,
                sorted_entries(entry.metadata.as_ref())
            )
        })
        .collect::<Vec<String>>()
        .join(";")
}

/// One batch evaluation job: what `StartBatchEvaluation` persisted, which is what every
/// later read of the job reports.
#[derive(Debug, Clone)]
pub struct BatchEvaluationRecord {
    /// Minted by [`mint_batch_evaluation_id`]; never client-supplied.
    pub batch_evaluation_id: String,
    /// Minted by [`batch_evaluation_arn`] for the region the starting request was signed
    /// for.
    pub batch_evaluation_arn: String,
    pub name: String,
    pub description: Option<String>,
    /// Where the agent session traces to evaluate are pulled from.
    pub data_source_config: DataSourceConfig,
    pub evaluators: Option<Vec<Evaluator>>,
    pub insights: Option<Vec<Insight>>,
    /// The per-session ground truth and test-scenario identifiers the starting request
    /// supplied, kept with the job so what it was started with is what is held.
    pub evaluation_metadata: Option<EvaluationMetadata>,
    /// Where this job's results are written, as the START RESOLVED it
    /// ([`resolved_output_config`]): never absent, because the service decides a destination
    /// for every job whether or not the request named one.
    pub output_config: OutputConfig,
    /// How many agent sessions this job has to evaluate, as the start settled it
    /// ([`Self::evaluation_results_as_of`] reports how far through them the job is).
    pub sessions_to_evaluate: i32,
    /// The agent sessions this job's RUN found in the data source it was pointed at and
    /// wrote a result for, in the order it found them
    /// ([`super::run_batch_evaluation`]): empty for a job whose run has not got to them yet,
    /// and for one whose data source holds none. They count towards this job's sessions
    /// beside [`Self::sessions_to_evaluate`], which is what a dataset run settled before the
    /// job had read anything.
    pub evaluated_sessions: Vec<String>,
    /// What each evaluator RATED each of those sessions, as the run measured it
    /// ([`super::rate_session`]): one entry per session per evaluator, in the order the run
    /// recorded them, and empty for a job whose run has not rated anything yet. The job's
    /// per-evaluator summaries ([`Self::evaluator_summaries`]) are folded from these, and the
    /// datapoints published into the job's metrics namespace are the same scores, so the three
    /// surfaces that report a score cannot disagree.
    pub scores: Vec<super::EvaluationScore>,
    /// The dataset run this job carries out before it evaluates anything, as the start
    /// RESOLVED it ([`super::resolve_dataset_execution`]): the dataset version its
    /// scenarios come from and the agent runtime version they are sent to, settled at the
    /// instant the job started. `None` for a job whose start asked for no dataset run.
    pub dataset_execution_details: Option<DatasetExecutionDetails>,
    pub tags: Option<HashMap<String, String>>,
    pub kms_key_arn: Option<String>,
    /// The WRAPPED data key this job's data is sealed under, as the key service answered it
    /// when the start drew it ([`super::data_key_for`]): `None` for a job started under no
    /// customer managed key, and for one whose start established nothing about the key it
    /// named. The plaintext copy is never held; what a read of this job has to open again is
    /// this one ([`super::decrypt_denial`]).
    pub data_key_ciphertext: Option<Vec<u8>>,
    pub created_at: SystemTime,
    /// The instant this job's own RUN finished — the run that discovers the sessions, rates
    /// them, writes the results where the output configuration says they go and records what it
    /// evaluated on the job ([`super::run_batch_evaluation`]) — and `None` while that run is
    /// still going.
    ///
    /// It is what the job's SETTLING waits for beside the clock ([`Self::finished_at`]): a job
    /// reports a terminal status only once the work it accepted has really been carried out, so
    /// a client that polls for that status and then reads the counters or the destination log
    /// group finds the sessions counted and the results written rather than a finished job with
    /// nothing behind it.
    pub run_finished_at: Option<SystemTime>,
    /// Whether the `StartBatchEvaluation` call that created this job has been ANSWERED, so the
    /// job is a resource of the account that EXISTS under its name rather than one still being
    /// created.
    ///
    /// The name a job is started under is held by a read-then-create registry: the name is read
    /// for a job that already exists, and the row naming this one is written as its creation
    /// completes. A start admitted while another start under the same name has not been answered
    /// yet therefore reads no job under it and mints its own, which is why two starts made at
    /// once under one name each get a job while a start made after one of them has been answered
    /// is refused ([`batch_evaluation_name_taken_message`]).
    pub start_answered: bool,
    /// The instant a `StopBatchEvaluation` asked for this job to stop, or `None` while
    /// none has: the stop is what takes the job off the run's own clock
    /// ([`Self::status_as_of`]).
    pub stop_requested_at: Option<SystemTime>,
    /// The value [`ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState::next_seq`]
    /// handed this job: its eviction order, and what keeps two jobs started in the same
    /// millisecond apart.
    pub seq: u64,
    /// The request this job was STARTED by, as [`batch_evaluation_request_fingerprint`]
    /// renders it: what a replayed `clientToken` is decided against
    /// ([`Self::was_started_with`]).
    pub request_fingerprint: String,
}

impl BatchEvaluationRecord {
    /// A job as the call that starts it leaves it: the configuration that call asked for,
    /// started at `created_at`.
    #[allow(clippy::too_many_arguments)]
    pub fn started(
        seq: u64,
        region: &str,
        name: String,
        description: Option<String>,
        data_source_config: DataSourceConfig,
        evaluators: Option<Vec<Evaluator>>,
        insights: Option<Vec<Insight>>,
        evaluation_metadata: Option<EvaluationMetadata>,
        output_config: Option<OutputConfig>,
        dataset_execution_details: Option<DatasetExecutionDetails>,
        sessions_to_evaluate: i32,
        tags: Option<HashMap<String, String>>,
        kms_key_arn: Option<String>,
        created_at: SystemTime,
        request_fingerprint: String,
    ) -> Self {
        let batch_evaluation_id = mint_batch_evaluation_id(&name, created_at, seq);
        let output_config = resolved_output_config(&batch_evaluation_id, output_config);
        Self {
            batch_evaluation_arn: batch_evaluation_arn(region, &batch_evaluation_id),
            batch_evaluation_id,
            name,
            description,
            data_source_config,
            evaluators,
            insights,
            evaluation_metadata,
            output_config,
            sessions_to_evaluate,
            evaluated_sessions: Vec::new(),
            scores: Vec::new(),
            dataset_execution_details,
            tags,
            kms_key_arn,
            data_key_ciphertext: None,
            created_at,
            run_finished_at: None,
            start_answered: false,
            stop_requested_at: None,
            seq,
            request_fingerprint,
        }
    }

    /// Whether this job was started by the request `request_fingerprint` renders
    /// ([`batch_evaluation_request_fingerprint`]) — which is what an `@idempotencyToken`
    /// replay is decided against: the same token beside the same payload is a replay of this
    /// job, and the same token beside any other payload is a second request
    /// ([`BATCH_EVALUATION_CLIENT_TOKEN_PAYLOAD_DIFFERS_MESSAGE`]).
    #[must_use]
    pub fn was_started_with(&self, request_fingerprint: &str) -> bool {
        self.request_fingerprint == request_fingerprint
    }

    /// The instant this job starts running, or `None` when that instant is not
    /// representable (so nothing can be past it).
    pub fn running_at(&self) -> Option<SystemTime> {
        self.created_at.checked_add(BATCH_EVALUATION_TRANSITION_SPAN)
    }

    /// The instant this job has run to its end, read the same way as
    /// [`Self::running_at`]: one whole run span after it was started, which is one more
    /// transition span after it started running — and never before the job's own RUN has
    /// finished ([`Self::run_finished_at`]), however long that takes.
    ///
    /// BOTH have to have happened. The span is what the clock OWES a job this emulator accepted
    /// 202 Accepted (so a caller reading the job straight back still sees it on its way), and the
    /// run is the work the job was accepted FOR: a job whose run is still discovering sessions,
    /// rating them or writing its results has not run to its end, and reporting it as finished
    /// would let a client that polled for that status read counters and a destination log group
    /// the run has not filled in yet.
    ///
    /// A run that has not reported at all is waited for only as long as a run can last: it is
    /// bounded by its own ceiling ([`super::BATCH_EVALUATION_RUN_CEILING`]), so once the span and
    /// that ceiling have both passed the run is over however it ended, and the job settles rather
    /// than reporting work in progress for ever.
    pub fn finished_at(&self) -> Option<SystemTime> {
        let owed = self.created_at.checked_add(BATCH_EVALUATION_RUN_SPAN)?;
        let Some(run_finished_at) = self.run_finished_at else {
            return owed.checked_add(super::BATCH_EVALUATION_RUN_CEILING);
        };
        Some(owed.max(run_finished_at))
    }

    /// Record that this job's own run finished at `now`, which is what lets the job settle
    /// ([`Self::finished_at`]).
    pub fn record_run_finished(&mut self, now: SystemTime) {
        self.run_finished_at = Some(now);
    }

    /// Record that the start which created this job has been answered, which is what makes the
    /// job a resource that EXISTS under its name ([`Self::start_answered`]).
    pub fn record_start_answered(&mut self) {
        self.start_answered = true;
    }

    /// The instant this job has stopped, read the same way as [`Self::running_at`]: one
    /// span after a stop was asked for, or `None` while none has been.
    pub fn stopped_at(&self) -> Option<SystemTime> {
        self.stop_requested_at
            .and_then(|requested_at| requested_at.checked_add(BATCH_EVALUATION_TRANSITION_SPAN))
    }

    /// This job's `BatchEvaluationStatus` at `now`: `PENDING` until it starts running,
    /// `IN_PROGRESS` while it is, and `COMPLETED` once it has run to its end
    /// ([`Self::finished_at`], which is the clock's span AND the job's own run). Read off the
    /// stored start instant, the run's own record and the clock, so a report of the job states
    /// the transition that was already due without writing anything.
    ///
    /// A job a stop was asked for is on the STOP's clock instead, from the instant that
    /// call was served: `STOPPING` until one span has passed and `STOPPED` after it. The
    /// run it was carrying out is over either way, so the instants the original run would
    /// have fallen due at no longer say anything about the job.
    pub fn status_as_of(&self, now: SystemTime) -> &'static str {
        if self.stop_requested_at.is_some() {
            return match self.stopped_at() {
                Some(stopped_at) if now >= stopped_at => BATCH_EVALUATION_STATUS_STOPPED,
                _ => BATCH_EVALUATION_STATUS_STOPPING,
            };
        }
        match (self.running_at(), self.finished_at()) {
            (_, Some(finished_at)) if now >= finished_at => BATCH_EVALUATION_STATUS_COMPLETED,
            (Some(running_at), _) if now >= running_at => BATCH_EVALUATION_STATUS_IN_PROGRESS,
            _ => BATCH_EVALUATION_STATUS_PENDING,
        }
    }

    /// Record that a stop was asked for at `now`, which is what moves this job onto the
    /// stop's clock ([`Self::status_as_of`]).
    pub fn stop(&mut self, now: SystemTime) {
        self.stop_requested_at = Some(now);
    }

    /// How many agent sessions this job has to evaluate: the ones its RUN found in the data
    /// source and wrote a result for ([`Self::evaluated_sessions`]) once it has, and until then
    /// the count the start settled from the dataset run it asked for
    /// ([`Self::sessions_to_evaluate`]).
    ///
    /// The run's own sessions SUPERSEDE the settled count rather than adding to it: a start that
    /// asks for a dataset run must also name a `cloudWatchLogs` data source, and the sessions
    /// that run's scenarios produce are the very sessions the run then reads out of those log
    /// groups — counting both would report more sessions than the job has.
    #[must_use]
    pub fn sessions_of_this_job(&self) -> i32 {
        if self.evaluated_sessions.is_empty() {
            return self.sessions_to_evaluate;
        }
        i32::try_from(self.evaluated_sessions.len()).unwrap_or(i32::MAX)
    }

    /// The aggregated results of this job at `now`: how many of the sessions it has to
    /// evaluate ([`Self::sessions_of_this_job`]) the job's own LIFECYCLE has carried it through,
    /// read off the same clock its status is ([`Self::status_as_of`]) — nothing is written by
    /// reporting them.
    ///
    /// The counters say how far the run the clock drives has got. A job that has not started
    /// running has taken up none of its sessions; one that is running has them all in progress;
    /// one that has run to its end has them all completed; and one a stop ended evaluated none of
    /// what was left, so those sessions were ignored. No session FAILS: a failure is an
    /// evaluation that ran and could not be rated, and every session the run reached was rated.
    ///
    /// Beside those counters the job reports what its evaluators MADE of the sessions they rated
    /// ([`Self::evaluator_summaries`]), and the two halves of ONE report are about the SAME
    /// sessions: the summaries are reported only for a job whose counters count sessions as
    /// completed, so no report states a score for a session it counts as never evaluated. The
    /// run of a job is carried out inside the call that accepted it, so its scores are recorded
    /// long before the clock has carried the job through the statuses that report them — a read
    /// taken in between would otherwise serve `PENDING` beside per-evaluator statistics over
    /// every session.
    pub fn evaluation_results_as_of(&self, now: SystemTime) -> EvaluationJobResults {
        let total = self.sessions_of_this_job();
        let (completed, in_progress, ignored) = match self.status_as_of(now) {
            BATCH_EVALUATION_STATUS_IN_PROGRESS => (0, total, 0),
            BATCH_EVALUATION_STATUS_COMPLETED | BATCH_EVALUATION_STATUS_COMPLETED_WITH_ERRORS => {
                (total, 0, 0)
            }
            // A stop ends the run, so the sessions it had not got through were not evaluated.
            BATCH_EVALUATION_STATUS_STOPPING | BATCH_EVALUATION_STATUS_STOPPED => (0, 0, total),
            // `PENDING`, and every status this plane's clock reports for no job (`FAILED`,
            // `DELETING`): nothing has been taken up, so no session is counted anywhere.
            _ => (0, 0, 0),
        };
        EvaluationJobResults {
            total_number_of_sessions: Some(total),
            number_of_sessions_completed: Some(completed),
            number_of_sessions_in_progress: Some(in_progress),
            number_of_sessions_failed: Some(0),
            number_of_sessions_ignored: Some(ignored),
            evaluator_summaries: if completed > 0 {
                self.evaluator_summaries()
            } else {
                None
            },
        }
    }

    /// What each evaluator of this job made of the sessions it rated: "a list of per-evaluator
    /// summary statistics" (source: smithy_query query="shape" shape="EvaluationJobResults",
    /// member `evaluatorSummaries`), one entry per evaluator that rated at least one session.
    ///
    /// Each entry is folded from the scores the run recorded ([`Self::scores`]): the mean of them
    /// is the evaluator's `averageScore`, how many sessions it rated is `totalEvaluated`, and
    /// `totalFailed` is how many of them it could not rate — none, because a session the run
    /// reached was measured. `evaluationDimensionName` is left out: it "is set only for
    /// evaluators that use a multi-dimensional rating scale" (same shape, member
    /// `evaluationDimensionName`) and every rating here is on one scale.
    ///
    /// A job whose run has rated nothing yet reports no summaries at all rather than empty ones.
    #[must_use]
    pub fn evaluator_summaries(&self) -> Option<Vec<EvaluatorSummary>> {
        if self.scores.is_empty() {
            return None;
        }
        // The job's own evaluator order first, so a listing of the summaries reads in the order
        // the start asked for them; an evaluator the run recorded that the job does not name
        // (none, for a job that names no evaluator at all) follows.
        let mut order: Vec<Option<String>> = self
            .evaluators
            .iter()
            .flatten()
            .map(|evaluator| Some(evaluator.evaluator_id.clone()))
            .collect();
        for score in &self.scores {
            if !order.contains(&score.evaluator_id) {
                order.push(score.evaluator_id.clone());
            }
        }
        let summaries: Vec<EvaluatorSummary> = order
            .into_iter()
            .filter_map(|evaluator_id| {
                let rated: Vec<f64> = self
                    .scores
                    .iter()
                    .filter(|score| score.evaluator_id == evaluator_id)
                    .map(|score| score.value)
                    .collect();
                if rated.is_empty() {
                    return None;
                }
                let total: f64 = rated.iter().sum();
                Some(EvaluatorSummary {
                    evaluator_id,
                    evaluation_dimension_name: None,
                    statistics: Some(EvaluatorStatistics {
                        average_score: Some(total / rated.len() as f64),
                    }),
                    total_evaluated: Some(i32::try_from(rated.len()).unwrap_or(i32::MAX)),
                    total_failed: Some(0),
                })
            })
            .collect();
        Some(summaries)
    }

    /// This job as the modelled `BatchEvaluationSummary`, as of `now`.
    ///
    /// The summary carries the same identity, configuration, clock-derived lifecycle and
    /// aggregated results a full report of the job does, so a listing and a read of one job
    /// cannot disagree; `errorDetails` is left out for the same reason the full report leaves
    /// it out — nothing has failed.
    pub fn summary(&self, now: SystemTime) -> BatchEvaluationSummary {
        BatchEvaluationSummary {
            batch_evaluation_id: self.batch_evaluation_id.clone(),
            batch_evaluation_arn: self.batch_evaluation_arn.clone(),
            batch_evaluation_name: self.name.clone(),
            status: self.status_as_of(now).to_string(),
            created_at: crate::state::reported_instant(self.created_at),
            description: self.description.clone(),
            evaluators: self.evaluators.clone(),
            insights: self.insights.clone(),
            evaluation_results: Some(self.evaluation_results_as_of(now)),
            error_details: None,
            kms_key_arn: self.kms_key_arn.clone(),
            updated_at: Some(crate::state::reported_instant(self.updated_at_as_of(now))),
        }
    }

    /// The total order batch evaluation jobs are reported in: newest first, with the
    /// start sequence breaking a tie between two jobs started in the same millisecond, so
    /// one state always paginates the same way.
    pub fn order_key(&self) -> (SystemTime, u64) {
        (self.created_at, self.seq)
    }

    /// When this job last changed at `now`: the instant of the most recent lifecycle
    /// transition the clock has made due, which is its start instant while it is still
    /// `PENDING`.
    ///
    /// A job a stop was asked for reports the instant of that call while it is `STOPPING`
    /// and the instant it stopped once it has, for the same reason
    /// [`Self::status_as_of`] reads the stop's clock rather than the run's.
    pub fn updated_at_as_of(&self, now: SystemTime) -> SystemTime {
        if let Some(stop_requested_at) = self.stop_requested_at {
            return match self.stopped_at() {
                Some(stopped_at) if now >= stopped_at => stopped_at,
                _ => stop_requested_at,
            };
        }
        match (self.running_at(), self.finished_at()) {
            (_, Some(finished_at)) if now >= finished_at => finished_at,
            (Some(running_at), _) if now >= running_at => running_at,
            _ => self.created_at,
        }
    }
}

/// Mint a `batchEvaluationId` for a job of `name` started at `created_at`.
///
/// `BatchEvaluationId` publishes the pattern
/// `^[a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}$`, so the id is the name the request
/// asked for followed by the ten-character discriminator
/// [`mint_named_resource_id`] builds — the shared form for every id of this service that
/// publishes that pattern.
pub fn mint_batch_evaluation_id(name: &str, created_at: SystemTime, seq: u64) -> String {
    mint_named_resource_id(name, created_at, seq)
}

/// The ARN a batch evaluation job is addressed by in `region`.
///
/// `BatchEvaluationArn` publishes no pattern of its own, only the ARN resource type it
/// references (`AWS::BedrockAgentCore::BatchEvaluate`, source: smithy_query
/// query="shape" shape="BatchEvaluationArn"); this service's ARNs spell a resource
/// segment as that type lowercased and hyphenated, which is also the path segment the
/// operation is bound to (`/evaluations/batch-evaluate`).
pub fn batch_evaluation_arn(region: &str, batch_evaluation_id: &str) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("batch-evaluate/{batch_evaluation_id}"),
    )
}

impl ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState {
    /// The batch evaluation job this `StartBatchEvaluation` `clientToken` already
    /// started, or `None` when it has started none this store still holds.
    pub fn batch_evaluation_for_token(&self, client_token: &str) -> Option<&BatchEvaluationRecord> {
        self.batch_evaluation_idempotency
            .get(client_token)
            .and_then(|batch_evaluation_id| self.batch_evaluations.get(batch_evaluation_id))
    }

    /// Whether this account already holds a batch evaluation job under
    /// `batch_evaluation_name` ([`batch_evaluation_name_taken_message`]).
    ///
    /// The name is matched exactly as the request spelled it (`BatchEvaluationName` publishes the
    /// pattern `^[a-zA-Z][a-zA-Z0-9_]{0,47}$`, source: smithy_query query="operation"
    /// operation="StartBatchEvaluation"), so two spellings differing in case are two names. A job
    /// a delete has removed holds its name no longer: this store is what holds the jobs of the
    /// account, so the name it was started under is free again.
    ///
    /// A job whose own start has not been ANSWERED yet holds its name no more than a deleted one
    /// does ([`BatchEvaluationRecord::start_answered`]): it is a creation still under way rather
    /// than a resource that already exists, so a start admitted beside it reads no job under the
    /// name and mints its own.
    #[must_use]
    pub fn holds_batch_evaluation_named(&self, batch_evaluation_name: &str) -> bool {
        self.batch_evaluations
            .values()
            .any(|held| held.start_answered && held.name == batch_evaluation_name)
    }

    /// Record that the start which created the job `batch_evaluation_id` has been answered, so
    /// the job EXISTS under its name from here on
    /// ([`BatchEvaluationRecord::start_answered`]). A job a delete removed while its start was
    /// still being served takes no name with it, so there is nothing to record for it.
    pub fn record_batch_evaluation_start_answered(&mut self, batch_evaluation_id: &str) {
        if let Some(held) = self.batch_evaluations.get_mut(batch_evaluation_id) {
            held.record_start_answered();
        }
    }

    /// Store a started batch evaluation job, recording `client_token` as the token that
    /// started it, and hold every bound this plane declares.
    pub fn insert_batch_evaluation(
        &mut self,
        record: BatchEvaluationRecord,
        client_token: Option<String>,
    ) {
        if let Some(token) = client_token {
            self.batch_evaluation_idempotency
                .insert(token, record.batch_evaluation_id.clone());
        }
        self.batch_evaluations
            .insert(record.batch_evaluation_id.clone(), record);

        while self.batch_evaluations.len() > MAX_BATCH_EVALUATIONS {
            // The least recently started job gives way first; the jobs a live workflow
            // just started are the ones that stay readable.
            let Some(oldest) = self
                .batch_evaluations
                .values()
                .min_by_key(|held| held.seq)
                .map(|held| held.batch_evaluation_id.clone())
            else {
                break;
            };
            self.batch_evaluations.remove(&oldest);
            // The tokens that pointed at it go with it: a token whose job is gone would
            // otherwise let a replayed start mint a SECOND job instead of answering with
            // the one it already started.
            self.batch_evaluation_idempotency
                .retain(|_, held| held != &oldest);
        }
        while self.batch_evaluation_idempotency.len() > MAX_BATCH_EVALUATION_IDEMPOTENCY_RECORDS {
            // A token whose job is already gone is of no use to a replay, so it gives way
            // before one that can still be answered.
            let Some(oldest) = self
                .batch_evaluation_idempotency
                .iter()
                .min_by_key(|(token, batch_evaluation_id)| {
                    (
                        self.batch_evaluations
                            .get(*batch_evaluation_id)
                            .map_or(0, |held| held.seq),
                        (*token).clone(),
                    )
                })
                .map(|(token, _)| token.clone())
            else {
                break;
            };
            self.batch_evaluation_idempotency.remove(&oldest);
        }
    }

    /// Every batch evaluation job this store holds, newest first
    /// ([`BatchEvaluationRecord::order_key`]) — the one order every page of a listing is
    /// cut from, so following a token reports each held job exactly once.
    pub fn batch_evaluations_newest_first(&self) -> Vec<&BatchEvaluationRecord> {
        let mut jobs: Vec<&BatchEvaluationRecord> = self.batch_evaluations.values().collect();
        jobs.sort_by_key(|job| std::cmp::Reverse(job.order_key()));
        jobs
    }

    /// The batch evaluation job a read addressed, or the sentence naming it as the
    /// missing resource — the SHARED not-found wording this service words every missed
    /// lookup with.
    pub fn resolve_batch_evaluation(
        &self,
        batch_evaluation_id: &str,
    ) -> Result<&BatchEvaluationRecord, String> {
        self.batch_evaluations
            .get(batch_evaluation_id)
            .ok_or_else(|| {
                resource_not_found_message(
                    NotFoundResource::BatchEvaluation,
                    batch_evaluation_id,
                )
            })
    }

    /// The same lookup taken mutably, for the stop that changes what it found.
    pub fn resolve_batch_evaluation_mut(
        &mut self,
        batch_evaluation_id: &str,
    ) -> Result<&mut BatchEvaluationRecord, String> {
        self.batch_evaluations
            .get_mut(batch_evaluation_id)
            .ok_or_else(|| {
                resource_not_found_message(
                    NotFoundResource::BatchEvaluation,
                    batch_evaluation_id,
                )
            })
    }

    /// Remove the batch evaluation job a delete addressed and hand it back, or the
    /// sentence this plane refuses a missed lookup with.
    ///
    /// The `clientToken` records that point at it go with it, exactly as they do when the
    /// plane's ceiling evicts a job: a token whose job is gone would otherwise let a
    /// replayed start answer with a job no caller can read.
    pub fn remove_batch_evaluation(
        &mut self,
        batch_evaluation_id: &str,
    ) -> Result<BatchEvaluationRecord, String> {
        let removed = self
            .batch_evaluations
            .remove(batch_evaluation_id)
            .ok_or_else(|| {
                resource_not_found_message(
                    NotFoundResource::BatchEvaluation,
                    batch_evaluation_id,
                )
            })?;
        self.batch_evaluation_idempotency
            .retain(|_, held| held != &removed.batch_evaluation_id);
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ops::types::{CloudWatchLogsSource, Evaluator};

    /// A job started at `created_at`, as `StartBatchEvaluation` leaves one: accepted, with its
    /// run still to be carried out.
    fn started_job(created_at: SystemTime) -> BatchEvaluationRecord {
        BatchEvaluationRecord::started(
            1,
            "us-east-1",
            "nightly".to_string(),
            None,
            DataSourceConfig::cloudWatchLogs(CloudWatchLogsSource {
                service_names: vec!["checkout-agent".to_string()],
                log_group_names: Some(vec!["/acme/agents".to_string()]),
                log_group_name_prefixes: None,
                filter_config: None,
            }),
            Some(vec![Evaluator {
                evaluator_id: "Builtin.TrajectoryExactOrderMatch".to_string(),
            }]),
            None,
            None,
            None,
            None,
            0,
            None,
            None,
            created_at,
            "a test job".to_string(),
        )
    }

    /// An instant well clear of the epoch, so a case can read a job before and after its start.
    fn at() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    /// RULE: a job settles only once BOTH the span the clock owes its acceptance has passed and
    /// the run it was accepted for is over — so the status is `PENDING` until it starts running,
    /// `IN_PROGRESS` for as long as either is still owed, and terminal from the later of the two
    /// instants; a run that reports nothing at all is waited for no longer than a run can last
    /// ([`crate::state::BATCH_EVALUATION_RUN_CEILING`]).
    #[test]
    fn a_job_settles_once_the_span_has_passed_and_its_run_is_over() {
        let started_at = at();
        // How long a job whose run reports nothing is `IN_PROGRESS` for at the outside: the span
        // plus the ceiling a run is bounded by.
        let outside_millis = u64::try_from(
            (BATCH_EVALUATION_RUN_SPAN + crate::state::BATCH_EVALUATION_RUN_CEILING).as_millis(),
        )
        .expect("a span of milliseconds");
        // (case, how far past the start the job is read, how far past the start its run
        // finished — `None` for a run that is still going — and the status that reads as)
        let rows: &[(&str, u64, Option<u64>, &str)] = &[
            ("just started, nothing run yet", 0, None, BATCH_EVALUATION_STATUS_PENDING),
            (
                "just started, with a run that is already over",
                0,
                Some(0),
                BATCH_EVALUATION_STATUS_PENDING,
            ),
            (
                "at the first span, with its run over",
                1_500,
                Some(10),
                BATCH_EVALUATION_STATUS_IN_PROGRESS,
            ),
            (
                "at the end of the span, with its run over",
                3_000,
                Some(10),
                BATCH_EVALUATION_STATUS_COMPLETED,
            ),
            (
                "at the end of the span, with its run still going",
                3_000,
                None,
                BATCH_EVALUATION_STATUS_IN_PROGRESS,
            ),
            (
                "inside the ceiling a run is bounded by, with its run still going",
                outside_millis - 1,
                None,
                BATCH_EVALUATION_STATUS_IN_PROGRESS,
            ),
            (
                "past that ceiling, with a run that reported nothing",
                outside_millis,
                None,
                BATCH_EVALUATION_STATUS_COMPLETED,
            ),
            (
                "past the span, with a run that finished after it",
                4_000,
                Some(10_000),
                BATCH_EVALUATION_STATUS_IN_PROGRESS,
            ),
            (
                "past a run that finished after the span",
                10_000,
                Some(10_000),
                BATCH_EVALUATION_STATUS_COMPLETED,
            ),
        ];
        for (case, read_at_millis, run_over_millis, expected) in rows {
            let mut job = started_job(started_at);
            if let Some(over) = run_over_millis {
                job.record_run_finished(started_at + Duration::from_millis(*over));
            }
            let now = started_at + Duration::from_millis(*read_at_millis);
            let status = job.status_as_of(now);
            assert_eq!(
                status, *expected,
                "case {case:?}: expected the status {expected:?} at {read_at_millis}ms past the \
                 start, got {status:?}"
            );
        }
    }

    /// RULE: a job that reports a terminal status reports the sessions its run evaluated as
    /// completed, and one whose run has not finished reports none of them completed — the two
    /// halves of one report cannot disagree about whether the work is done.
    #[test]
    fn a_settled_job_reports_the_sessions_its_run_evaluated() {
        let started_at = at();
        let evaluated = ["sess-a".to_string(), "sess-b".to_string()];
        // (case, how far past the start the job is read, whether its run is over)
        let rows: &[(&str, u64, bool)] = &[
            ("read while the run is still going", 3_000, false),
            ("read once the run is over", 3_000, true),
        ];
        for (case, read_at_millis, run_over) in rows {
            let mut job = started_job(started_at);
            job.evaluated_sessions = evaluated.to_vec();
            if *run_over {
                job.record_run_finished(started_at + Duration::from_millis(10));
            }
            let now = started_at + Duration::from_millis(*read_at_millis);
            let results = job.evaluation_results_as_of(now);
            let terminal = batch_evaluation_status_is_terminal(job.status_as_of(now));
            assert_eq!(
                terminal, *run_over,
                "case {case:?}: expected a terminal status only for a job whose run is over, \
                 got {:?}",
                job.status_as_of(now)
            );
            let completed = if *run_over {
                i32::try_from(evaluated.len()).ok()
            } else {
                Some(0)
            };
            assert_eq!(
                results.number_of_sessions_completed, completed,
                "case {case:?}: expected {completed:?} of the job's sessions completed, got \
                 {results:?}"
            );
            assert_eq!(
                results.total_number_of_sessions,
                i32::try_from(evaluated.len()).ok(),
                "case {case:?}: expected the sessions the run evaluated to be this job's total, \
                 got {results:?}"
            );
        }
    }
}
