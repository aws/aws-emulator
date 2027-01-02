// SPDX-License-Identifier: CC0-1.0

//! @op StartBatchEvaluation
//! Starts a batch evaluation job in [`crate::state`]: this emulator mints the
//! `batchEvaluationId` and the ARN it is addressed by, stores the data source, the
//! evaluators, the insights, the per-session evaluation metadata, the KMS key, the
//! description and the tags the request asked for, and reports that stored record back.
//! `GetBatchEvaluation` reports what this call wrote.
//!
//! WHERE THE RESULTS GO is resolved here rather than echoed: the output configuration this
//! job is started with is the one the request carried with the values the SERVICE decides
//! filled in ([`crate::state::resolved_output_config`]), and a start that carried none at all
//! still reports the destination this service chose for it. A configuration the model
//! documents a limit on — a result group under this service's own reserved namespace, a
//! metrics namespace under the one AWS keeps for itself, a group named beside the destination
//! it does not apply under — is REFUSED here rather than started, as is a data source that
//! names its log groups both ways or neither, one whose time range does not run forwards, and
//! per-session metadata past the length its own list declares.
//!
//! The response is 202 Accepted, so the job is `PENDING` and runs through the rest of
//! its lifecycle on the clock ([`crate::state::BatchEvaluationRecord::status_as_of`]) —
//! nothing is slept for here. What the job DOES is carried out by the run this call makes
//! ([`crate::state::run_batch_evaluation`]), inside the call itself: the agent sessions the
//! data source holds are read out of the log groups it names and one result per session is
//! written where the resolved output configuration says the results go. The work is done in
//! the call rather than handed to a task left behind by it, because work this process may
//! never get back to is work a client was told was accepted and that never happens — and the
//! job would then report no session until a run could no longer be going at all. The job's
//! STATUS is still the clock's, so a caller reading the job straight back still sees it
//! `PENDING` on its way.
//!
//! A start may also ask for a DATASET RUN (`datasetExecutionConfig`): the scenarios of a
//! dataset version are sent to an agent runtime endpoint and the sessions they produce
//! are what gets evaluated. That configuration names a dataset whose version may be left
//! open and an endpoint without its agent runtime version, while
//! `GetBatchEvaluation`'s `datasetExecutionDetails` reports both settled, so it is
//! RESOLVED here, once, against the CONTROL plane that owns the dataset and the endpoint
//! ([`crate::state::resolve_dataset_execution`]) and the resolved details are what the
//! job holds. A dataset, a version or an endpoint this account cannot run is refused
//! rather than started as a job that could never run, and so is a start that asks for a
//! dataset run without what the model documents must accompany it.
//!
//! `clientToken` is an `@idempotencyToken`, so a replayed token answers with the job it
//! already started rather than starting a second one. A token identifies ONE request, so it is
//! the job's own REQUEST a replay is judged against
//! ([`crate::state::batch_evaluation_request_fingerprint`]): the same token beside the same
//! payload is that replay, and the same token beside any other payload is a second request,
//! which is refused rather than answered with a job it did not ask for. The job's NAME is the
//! account's own, and it is checked separately from the token: a start under a
//! `batchEvaluationName` this account already holds a job under asks for a second resource of
//! one name and is refused `ConflictException`
//! ([`crate::state::batch_evaluation_name_taken_message`]). What the account HOLDS is what a
//! read-then-create registry finds: a job is held under its name from the moment the start that
//! created it was answered, so two starts admitted under one name before either was answered each
//! mint their own job, and from then on exactly one job stays listed under that name until a
//! delete frees it.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `StartBatchEvaluation::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back:
//!
//! ```ignore
//!     let state = crate::state::service_state(&*self.engine)
//!         .ok_or(/* a modelled server error */)?;
//!     state.lock().your_field = /* ... */;
//! ```
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! @generated by the emulator core scaffold op-stub generator.
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `StartBatchEvaluation`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/smithy-model/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json")
//! ```
//!
//! Starts a batch evaluation job that evaluates agent performance across multiple sessions.
//! Batch evaluations pull agent traces from CloudWatch Logs or an existing online
//! evaluation configuration and run specified evaluators and insights against them.
//!
//! ## Input
//!
//! * `batchEvaluationName` (BatchEvaluationName, pattern ^[a-zA-Z][a-zA-Z0-9_]{0,47}$)
//!   **required** — The name of the batch evaluation. Must be unique within your account.
//! * `clientToken` (ClientToken, len 33..256, pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}$,
//!   @idempotencyToken) — A unique, case-sensitive identifier to ensure that the API request
//!   completes no more than one time. If this token matches a previous request, the service
//!   ignores the request, but does not return an error.
//! * `dataSourceConfig` (DataSourceConfig) **required** — The data source configuration that
//!   specifies where to pull agent session traces from for evaluation.
//! * `description` (BatchEvaluationDescription, len ..200) — The description of the batch
//!   evaluation.
//! * `evaluationMetadata` (EvaluationMetadata) — Optional metadata for the evaluation,
//!   including session-specific ground truth data and test scenario identifiers.
//! * `evaluators` (EvaluatorList) — The list of evaluators to apply during the batch
//!   evaluation. Can include both built-in evaluators and custom evaluators. Maximum of 10
//!   evaluators.
//! * `insights` (InsightList, len 0..10) — The list of insight analyses to run against
//!   sessions during the batch evaluation. Maximum of 10 insights.
//! * `kmsKeyArn` (KmsKeyArn, len 1..2048, pattern
//!   ^arn:aws(|-cn|-us-gov):kms:[a-zA-Z0-9-]*:[0-9]{12}:key/[a-zA-Z0-9-]{36}$) — The ARN of
//!   the KMS key used to encrypt evaluation data. If provided, customer data is encrypted at
//!   rest with the specified key.
//! * `outputConfig` (OutputConfig) — Output destination configuration.
//! * `tags` (TagsMap, len 0..50) — A map of tag keys and values to associate with the batch
//!   evaluation.
//!
//! ## Output
//!
//! * `batchEvaluationArn` (BatchEvaluationArn) **required** — The Amazon Resource Name (ARN)
//!   of the created batch evaluation.
//! * `batchEvaluationId` (BatchEvaluationId, pattern
//!   ^[a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}$) **required** — The unique identifier of
//!   the created batch evaluation.
//! * `batchEvaluationName` (BatchEvaluationName, pattern ^[a-zA-Z][a-zA-Z0-9_]{0,47}$)
//!   **required** — The name of the batch evaluation.
//! * `createdAt` (Timestamp) **required** — The timestamp when the batch evaluation was
//!   created.
//! * `description` (BatchEvaluationDescription, len ..200) — The description of the batch
//!   evaluation.
//! * `evaluators` (EvaluatorList) — The list of evaluators applied during the batch
//!   evaluation.
//! * `insights` (InsightList, len 0..10) — The list of insight analyses applied during the
//!   batch evaluation.
//! * `kmsKeyArn` (KmsKeyArn, len 1..2048, pattern
//!   ^arn:aws(|-cn|-us-gov):kms:[a-zA-Z0-9-]*:[0-9]{12}:key/[a-zA-Z0-9-]{36}$) — The ARN of
//!   the KMS key used to encrypt evaluation data.
//! * `outputConfig` (OutputConfig) — The output configuration specifying where evaluation
//!   results are written.
//! * `status` (BatchEvaluationStatus, one of: COMPLETED | COMPLETED_WITH_ERRORS | DELETING |
//!   FAILED | IN_PROGRESS | PENDING | STOPPED | STOPPING) **required** — The status of the
//!   batch evaluation.
//! * `tags` (TagsMap, len 0..50) — The tags associated with the batch evaluation.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The exception that occurs when you do not have
//!   sufficient permissions to perform an action. Verify that your IAM policy includes the
//!   necessary permissions for the operation you are trying to perform.
//! * `ConflictException` (HTTP 409) — The exception that occurs when the request conflicts
//!   with the current state of the resource. This can happen when trying to modify a resource
//!   that is currently being modified by another request, or when trying to create a resource
//!   that already exists.
//! * `InternalServerException` (HTTP 500) — The exception that occurs when the service
//!   encounters an unexpected internal error. This is a temporary condition that will resolve
//!   itself with retries. We recommend implementing exponential backoff retry logic in your
//!   application.
//! * `ServiceQuotaExceededException` (HTTP 402) — The exception that occurs when the request
//!   would cause a service quota to be exceeded. Review your service quotas and either reduce
//!   your request rate or request a quota increase.
//! * `ThrottlingException` (HTTP 429) — The exception that occurs when the request was denied
//!   due to request throttling. This happens when you exceed the allowed request rate for an
//!   operation. Reduce the frequency of requests or implement exponential backoff retry logic
//!   in your application.
//! * `UnauthorizedException` (HTTP 401) — This exception is thrown when the JWT bearer token
//!   is invalid or not found for OAuth bearer token based access
//! * `ValidationException` (HTTP 400) — The exception that occurs when the input fails to
//!   satisfy the constraints specified by the service. Check the error message for details
//!   about which input parameter is invalid and correct your request.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `StartBatchEvaluationError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `StartBatchEvaluationError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.bedrockagentcore#StartBatchEvaluation")]
#[derive(Debug)]
pub enum StartBatchEvaluationErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
    ThrottlingException(ThrottlingException),
    UnauthorizedException(UnauthorizedException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::start_batch_evaluation::StartBatchEvaluationError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type StartBatchEvaluationError = crate::scaffolded::Scaffolded<StartBatchEvaluationErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<StartBatchEvaluationErrorModeled> for StartBatchEvaluationError {
    fn from(modeled: StartBatchEvaluationErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// Refuse the request, naming the member it was refused over both in the message and in
/// the `fieldList` a client reads programmatically.
///
/// `reason` is `ValidationExceptionReason`'s `FieldValidationFailed` (source:
/// smithy_query query="shape" shape="ValidationExceptionReason", values CannotParse |
/// FieldValidationFailed | IdempotentParameterMismatchException | EventInOtherSession |
/// ResourceConflict), which is the member-level failure every case here is.
fn refused(member: &str, message: String) -> StartBatchEvaluationErrorModeled {
    StartBatchEvaluationErrorModeled::ValidationException(ValidationException {
        message: message.clone(),
        reason: crate::service::validation::FIELD_VALIDATION_FAILED.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: member.to_string(),
            message,
        }]),
    })
}

/// Refuse a start whose `clientToken` already started a job from ANOTHER request.
///
/// A spent token carrying another request is a conflict with the job that token already started,
/// not malformed input: the token names an existing resource and this request asks for a
/// different one, which is the state conflict `ConflictException` (409) is modelled for on this
/// operation — so no member is named, because the parameter at fault is not what has to change
/// ([`crate::state::batch_evaluation_client_token_mismatch_message`]).
fn spent_token(client_token: &str) -> StartBatchEvaluationErrorModeled {
    StartBatchEvaluationErrorModeled::ConflictException(ConflictException {
        message: Some(crate::state::batch_evaluation_client_token_mismatch_message(
            client_token,
        )),
    })
}

/// Refuse a start whose `batchEvaluationName` this account already holds a job under.
///
/// A batch evaluation job is a NAMED resource of the account, so a second job under one name is
/// the resource that already exists `ConflictException` (409) is modelled for on this operation,
/// not malformed input — the name is well formed, it is simply taken
/// ([`crate::state::batch_evaluation_name_taken_message`]). It is a DIFFERENT refusal from the
/// spent-token one above: a replayed token answers with the job that token started, while a
/// fresh token under a taken name asks for a second job and gets this.
fn name_taken(batch_evaluation_name: &str) -> StartBatchEvaluationErrorModeled {
    StartBatchEvaluationErrorModeled::ConflictException(ConflictException {
        message: Some(crate::state::batch_evaluation_name_taken_message(
            batch_evaluation_name,
        )),
    })
}

/// Refuse a start whose `kmsKeyArn` names a key this job may not be started under.
///
/// WHOSE permission is missing is what the answer differs by ([`crate::state::KeyUnusable`]). A
/// key in a state that admits no cryptographic operation, and one whose own authorities withhold
/// the encryption from THIS SERVICE, are a `kmsKeyArn` no job could be run under: the invalid
/// parameter this operation reports as `ValidationException`, naming that member both in the
/// message and in the `fieldList` a client reads programmatically. A key the CALLER itself may
/// not have this service use is this request's own authorization failing, which is
/// `AccessDeniedException` (HTTP 403) and names no member: the parameter is not what has to
/// change.
fn key_refusal(unusable: &crate::state::KeyUnusable) -> StartBatchEvaluationError {
    match unusable {
        crate::state::KeyUnusable::NotEnabled { key_arn, key_state } => refused(
            "kmsKeyArn",
            crate::state::not_enabled_message(key_arn, key_state),
        )
        .into(),
        crate::state::KeyUnusable::ServiceCannotEncrypt { key_arn } => {
            refused("kmsKeyArn", crate::state::cannot_encrypt_message(key_arn)).into()
        }
        crate::state::KeyUnusable::CallerCannotUse { key_arn } => {
            StartBatchEvaluationErrorModeled::AccessDeniedException(AccessDeniedException {
                message: Some(crate::state::key_use_denied_message(key_arn)),
            })
            .into()
        }
    }
}

/// Where the results of a job may be written, as the model documents the three limits on an
/// output configuration — each one a restriction this call is what enforces, since a request
/// that breaks it is a configuration AWS starts no job for:
///
/// * `logGroupName` "can't be under the service-reserved `/aws/bedrock-agentcore/evaluations/`
///   namespace, apart from the service-managed default group";
/// * `metricsNamespace` "can't begin with `AWS/`";
/// * under `SOURCE_LOG_GROUP` "don't specify `logGroupName`", which "doesn't apply when
///   `resultDestination` is `SOURCE_LOG_GROUP`"
///
/// (source: smithy_query query="shape" shape="CloudWatchOutputConfig"). A start carrying no
/// output configuration, or one that names none of those members, is held to none of it: the
/// values the SERVICE fills in are its own to choose, which is why the default results group is
/// the documented exception to the first.
fn output_destination_limits(
    input: &StartBatchEvaluationInput,
) -> Result<(), StartBatchEvaluationErrorModeled> {
    let Some(OutputConfig::cloudWatchConfig(asked_for)) = input.output_config.as_ref() else {
        return Ok(());
    };
    let named_group = asked_for
        .log_group_name
        .as_deref()
        .filter(|named| !named.is_empty());
    if let Some(named) = named_group {
        if crate::state::is_reserved_results_log_group(named) {
            return Err(refused(
                "logGroupName",
                crate::state::reserved_results_log_group_message(),
            ));
        }
        if asked_for.result_destination == crate::state::RESULT_DESTINATION_SOURCE_LOG_GROUP {
            return Err(refused(
                "logGroupName",
                crate::state::log_group_name_with_source_destination_message(),
            ));
        }
    }
    if let Some(named) = asked_for
        .metrics_namespace
        .as_deref()
        .filter(|named| !named.is_empty())
    {
        if crate::state::is_reserved_metrics_namespace(named) {
            return Err(refused(
                "metricsNamespace",
                crate::state::reserved_metrics_namespace_message(),
            ));
        }
    }
    Ok(())
}

/// The most per-session metadata entries one start may carry: `EvaluationMetadata`'s
/// `sessionMetadata` targets `SessionMetadataList`, a `@length(max: 500)` list (source:
/// smithy_query query="shape" shape="EvaluationMetadata,SessionMetadataList").
const MAX_SESSION_METADATA: i64 = 500;

/// Hold the list this request carries INSIDE a union member to the `@length` bound the model
/// declares for it.
///
/// A constraint of a member the framework's validating walk reads is refused ahead of this
/// handler, but that walk reads a constraint off the member schema codegen attached the trait
/// to, and a UNION member's schema carries none — so a list a union member carries reaches the
/// handler unmeasured, whatever the model declares for it. `evaluationMetadata` is a union whose
/// one member is such a list, so this operation measures it itself, in the words the boundary
/// states the same violation in ([`outside_modelled_length`]) and before any job is started.
fn session_metadata_within_bound(
    input: &StartBatchEvaluationInput,
) -> Result<(), StartBatchEvaluationErrorModeled> {
    let Some(EvaluationMetadata::sessionMetadata(entries)) = input.evaluation_metadata.as_ref()
    else {
        return Ok(());
    };
    if i64::try_from(entries.len()).unwrap_or(i64::MAX) <= MAX_SESSION_METADATA {
        return Ok(());
    }
    Err(outside_modelled_length(
        SESSION_METADATA_MEMBER,
        ::smithy_server_runtime::ViolationKind::MaxLength(MAX_SESSION_METADATA),
    ))
}

/// The `evaluationMetadata.sessionMetadata` member path a refusal names.
const SESSION_METADATA_MEMBER: &str = "evaluationMetadata.sessionMetadata";

/// The refusal of a member outside a `@length` bound the model declares for it, worded by the
/// one place this service states a broken requirement
/// ([`crate::service::validation::stated_envelope`]) — so one bound does not read two ways
/// depending on which layer measured the value, and a COLLECTION's refusal names the member path
/// and the requirement with no count of a caller's own in it.
fn outside_modelled_length(
    member: &str,
    broken: ::smithy_server_runtime::ViolationKind,
) -> StartBatchEvaluationErrorModeled {
    refused(
        member,
        crate::service::validation::stated_envelope(&[::smithy_server_runtime::Violation {
            path: member.to_string(),
            kind: broken,
            value: None,
            sensitive: false,
        }]),
    )
}

/// The `timeRange` member path a refusal of the range names.
const TIME_RANGE_MEMBER: &str = "timeRange";

/// How the TIME RANGE a data source selects its sessions by has to run: a range selects
/// "sessions with activity at or after" its `startTime` and "sessions with activity before" its
/// `endTime` (source: smithy_query query="shape" shape="SessionFilterConfig"), so one whose
/// start is not before its end selects no session at all and no job is started for it
/// ([`crate::state::time_range_runs_forwards`]).
///
/// BOTH data sources are held to it — the one that reads log groups and the one that reads an
/// online evaluation configuration — because the range is the same shape on both and selects
/// sessions the same way; a source that carries no range, or only one side of one, bounds
/// nothing and is held to nothing.
fn time_range_runs_forwards(
    input: &StartBatchEvaluationInput,
) -> Result<(), StartBatchEvaluationErrorModeled> {
    let stated = match &input.data_source_config {
        DataSourceConfig::cloudWatchLogs(source) => source
            .filter_config
            .as_ref()
            .and_then(|filter| filter.time_range.as_ref()),
        DataSourceConfig::onlineEvaluationConfigSource(source) => source.time_range.as_ref(),
    };
    match stated {
        Some(range) if !crate::state::time_range_runs_forwards(range) => Err(refused(
            TIME_RANGE_MEMBER,
            crate::state::BATCH_EVALUATION_TIME_RANGE_ORDER_MESSAGE.to_string(),
        )),
        _ => Ok(()),
    }
}

/// How a `cloudWatchLogs` data source may name the log groups its traces are read from:
/// "Specify either `logGroupNames` or `logGroupNamePrefixes`, not both. One of the two is
/// required." (source: smithy_query query="shape" shape="CloudWatchLogsSource", member
/// `logGroupNamePrefixes`).
///
/// Both members carry lists, so "specified" is a list with something in it: the empty
/// `logGroupNames` the member's own default puts on the wire names no group, and a request
/// carrying it beside prefixes has named one of the two.
fn data_source_log_groups(
    input: &StartBatchEvaluationInput,
) -> Result<(), StartBatchEvaluationErrorModeled> {
    let DataSourceConfig::cloudWatchLogs(source) = &input.data_source_config else {
        return Ok(());
    };
    let named = source
        .log_group_names
        .as_ref()
        .is_some_and(|asked_for| !asked_for.is_empty());
    let prefixed = source
        .log_group_name_prefixes
        .as_ref()
        .is_some_and(|asked_for| !asked_for.is_empty());
    if named && prefixed {
        return Err(refused(
            "logGroupNamePrefixes",
            "cloudWatchLogs must have exactly one of logGroupNames or logGroupNamePrefixes, \
             not both"
                .to_string(),
        ));
    }
    if !named && !prefixed {
        return Err(refused(
            "logGroupNames",
            "cloudWatchLogs must have exactly one of logGroupNames or logGroupNamePrefixes"
                .to_string(),
        ));
    }
    Ok(())
}

/// What a start that asks for a DATASET RUN has to carry beside the run itself: "You must
/// also specify `evaluators` and a `dataSourceConfig` that uses `cloudWatchLogs` […] You
/// can't specify `insights` or an `onlineEvaluationConfigSource` data source with this
/// field" (source: smithy_query query="doc" shape="StartBatchEvaluationRequest"
/// member="datasetExecutionConfig").
///
/// A start that asks for no dataset run is not held to any of it: the three members are
/// independent of each other without one.
fn dataset_run_companions(
    input: &StartBatchEvaluationInput,
) -> Result<(), StartBatchEvaluationErrorModeled> {
    if input.dataset_execution_config.is_none() {
        return Ok(());
    }
    if input
        .evaluators
        .as_ref()
        .is_none_or(|asked_for| asked_for.is_empty())
    {
        return Err(refused(
            "evaluators",
            "A batch evaluation that runs the scenarios of a dataset must also specify \
             evaluators."
                .to_string(),
        ));
    }
    if !matches!(input.data_source_config, DataSourceConfig::cloudWatchLogs(_)) {
        return Err(refused(
            "dataSourceConfig",
            "A batch evaluation that runs the scenarios of a dataset must specify a \
             dataSourceConfig that uses cloudWatchLogs."
                .to_string(),
        ));
    }
    if input
        .insights
        .as_ref()
        .is_some_and(|asked_for| !asked_for.is_empty())
    {
        return Err(refused(
            "insights",
            "A batch evaluation that runs the scenarios of a dataset cannot specify insights."
                .to_string(),
        ));
    }
    Ok(())
}

/// A stored batch evaluation job as this operation reports it, as of `now`: the identity
/// this call minted, the configuration it was started with and the status the clock
/// implies for a job started at that instant.
fn started_output(
    record: &crate::state::BatchEvaluationRecord,
    now: ::std::time::SystemTime,
) -> StartBatchEvaluationOutput {
    StartBatchEvaluationOutput {
        batch_evaluation_id: record.batch_evaluation_id.clone(),
        batch_evaluation_arn: record.batch_evaluation_arn.clone(),
        batch_evaluation_name: record.name.clone(),
        evaluators: record.evaluators.clone(),
        insights: record.insights.clone(),
        status: record.status_as_of(now).to_string(),
        created_at: crate::state::reported_instant(record.created_at),
        output_config: Some(record.output_config.clone()),
        tags: record.tags.clone(),
        kms_key_arn: record.kms_key_arn.clone(),
        description: record.description.clone(),
    }
}

/// The `StartBatchEvaluation` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct StartBatchEvaluation<Eng> {
    engine: ::std::sync::Arc<Eng>,
    /// The run slots [`MAX_CONCURRENT_BATCH_EVALUATION_RUNS`] declares, held by the service
    /// rather than by a request, so they bound every caller of this endpoint together.
    runs: ::std::sync::Arc<::tokio::sync::Semaphore>,
}

/// How many batch evaluation jobs this service RUNS at once.
///
/// An EMULATOR bound: a start answers 202 and the run it sets going reads the log groups the
/// job was pointed at and writes its results, so the number of them bounds the work a caller
/// looping on the start can have in flight at once, however many calls arrive together. A run
/// that finds no slot WAITS for one rather than being dropped: the job it belongs to has been
/// accepted, so its results are owed.
const MAX_CONCURRENT_BATCH_EVALUATION_RUNS: usize = 4;

impl<Eng> StartBatchEvaluation<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self {
            engine,
            runs: ::std::sync::Arc::new(::tokio::sync::Semaphore::new(
                MAX_CONCURRENT_BATCH_EVALUATION_RUNS,
            )),
        }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for StartBatchEvaluation<Eng>
{
    type Input = StartBatchEvaluationInput;
    type Output = StartBatchEvaluationOutput;
    type Error = StartBatchEvaluationError;

    const NAME: &'static str = "StartBatchEvaluation";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::START_BATCH_EVALUATION_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::START_BATCH_EVALUATION_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 202u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // The region segment of the ARN this call mints is the region the request was
        // signed for, read off its SigV4 credential scope.
        let region = crate::state::request_region(ctx.parts());
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            StartBatchEvaluationErrorModeled::InternalServerException(InternalServerException {
                message: Some("the shared engine does not carry this service's state".to_string()),
            })
        })?;

        // `clientToken` is an `@idempotencyToken` whose documented effect is that a token
        // matching an earlier request is ignored rather than refused: answer with the job
        // that token already started, so no second job is started. A token coming back beside
        // ANOTHER request is not that earlier request at all, so it cannot be answered with
        // that job and is refused as the spent token it is rather than starting a second one.
        //
        // The store is read inside a block of its own: the dataset run and the job's key are
        // resolved against the services that own them, so no guard of this plane's store is
        // held while either is read.
        let request_fingerprint = crate::state::batch_evaluation_request_fingerprint(&input);
        if let Some(token) = input.client_token.as_deref() {
            let replayed = {
                let store = state.lock();
                store.batch_evaluation_for_token(token).map(|started| {
                    if started.was_started_with(&request_fingerprint) {
                        Ok(started_output(started, ::std::time::SystemTime::now()))
                    } else {
                        Err(spent_token(token))
                    }
                })
            };
            if let Some(answered) = replayed {
                return answered.map_err(Into::into);
            }
        }

        // The NAME is the account's own: a job is addressed by it in every listing and every
        // piece of name-keyed bookkeeping a client keeps, so a second job under a name this
        // account already holds one under is refused rather than started. This is decided after
        // the token replay above and separately from it: a client that replays its token is
        // answered with the job it already started, and only a request asking for a SECOND job
        // under a taken name is refused.
        //
        // What the account ALREADY HOLDS is what a read-then-create registry would find: a job
        // exists under its name once the start that created it has been ANSWERED, so two starts
        // admitted under one name before either has been answered each mint their own job, as any
        // read-then-create of a name does.
        if state
            .lock()
            .holds_batch_evaluation_named(&input.batch_evaluation_name)
        {
            return Err(name_taken(&input.batch_evaluation_name).into());
        }

        // What a start that asks for a dataset run has to carry beside it.
        dataset_run_companions(&input)?;
        // Where the data source reads the traces from, and where the results may be written:
        // each a restriction the model documents on a member of the configuration this call
        // accepts, so a request that breaks one is refused rather than started as a job whose
        // configuration AWS would not take.
        data_source_log_groups(&input)?;
        time_range_runs_forwards(&input)?;
        session_metadata_within_bound(&input)?;
        output_destination_limits(&input)?;

        // The dataset run this job will carry out, SETTLED at the instant it starts: the
        // version of the dataset its scenarios come from, the agent runtime version they are
        // sent to, and how many sessions those scenarios produce for the job to evaluate. A
        // dataset, a version or an endpoint this account cannot run is refused here rather
        // than started as a job that could never run.
        let dataset_run = match input.dataset_execution_config.as_ref() {
            None => None,
            Some(requested) => Some(
                crate::state::resolve_dataset_execution(
                    &*self.engine,
                    requested,
                    ::std::time::SystemTime::now(),
                )
                .map_err(|unavailable| match unavailable {
                    crate::state::DatasetExecutionUnavailable::Refused { member, message } => {
                        refused(member, message)
                    }
                    crate::state::DatasetExecutionUnavailable::StoreUnavailable(message) => {
                        StartBatchEvaluationErrorModeled::InternalServerException(
                            InternalServerException {
                                message: Some(message),
                            },
                        )
                    }
                })?,
            ),
        };
        // The sessions this job has to evaluate from its dataset run: one per scenario of the
        // dataset version that run sends to the agent. The sessions its CloudWatch Logs source
        // holds are the RUN's to find, below.
        let sessions_to_evaluate = dataset_run.as_ref().map_or(0, |run| run.sessions);
        let dataset_execution_details = dataset_run.map(|run| run.details);

        let seq = {
            let mut store = state.lock();
            store.next_seq()
        };
        let created_at = ::std::time::SystemTime::now();
        let mut record = crate::state::BatchEvaluationRecord::started(
            seq,
            &region,
            input.batch_evaluation_name.clone(),
            input.description.clone(),
            input.data_source_config.clone(),
            input.evaluators.clone(),
            input.insights.clone(),
            input.evaluation_metadata.clone(),
            input.output_config.clone(),
            dataset_execution_details,
            sessions_to_evaluate,
            input.tags.clone(),
            input.kms_key_arn.clone(),
            created_at,
            request_fingerprint,
        );
        // The customer managed key this job would encrypt its data under is judged BEFORE the
        // job is stored, by the service that owns the key: the data key the job's data is
        // sealed under is drawn for THIS job, under an encryption context naming it, and a key
        // that admits no cryptographic operation or whose authorities do not reach that
        // operation is refused rather than started as a job whose results could never be
        // encrypted ([`crate::state::data_key_for`]).
        if let Some(kms_key_arn) = input
            .kms_key_arn
            .as_deref()
            .filter(|named| !named.is_empty())
        {
            match crate::state::data_key_for(
                &*self.engine,
                ctx,
                &region,
                kms_key_arn,
                crate::state::BATCH_EVALUATION_ARN_CONTEXT_KEY,
                &record.batch_evaluation_arn,
            )
            .await
            {
                // The WRAPPED data key is what the job keeps, so a later read of its report
                // opens the very key this start drew.
                Ok(wrapped) => record.data_key_ciphertext = wrapped,
                Err(unusable) => return Err(key_refusal(&unusable)),
            }
        }

        // Built from what is about to be stored, so the response and the store cannot
        // disagree.
        let output = started_output(&record, created_at);
        let started_id = record.batch_evaluation_id.clone();
        {
            let mut store = state.lock();
            store.insert_batch_evaluation(record, input.client_token);
        }

        // The job's RUN is carried out HERE, as part of the call that was accepted for it: the
        // agent sessions are read out of the log groups the data source names, each is rated,
        // one result per session is written where the output configuration says they go, over
        // the in-process callback into this same emulator, and one datapoint per score is
        // published into the metrics namespace the start resolved
        // ([`crate::state::run_batch_evaluation`]).
        //
        // IN THE CALL, not in a task left behind by it: work handed to a task this process may
        // never get back to is work a client is told was accepted and that never happens — the
        // job would then report no session for as long as a run could still have been going
        // ([`crate::state::BATCH_EVALUATION_RUN_CEILING`]) and only settle after it, which a
        // caller polling for a terminal status cannot tell from a job that hung. The sibling
        // plane of this service reads the same log groups the same way, inside the call that
        // starts a dataset generation ([`crate::state::generation_results_of`]). The
        // LIFECYCLE is still the clock's and nothing is slept for here: the response is 202
        // Accepted with the job `PENDING`, and it reaches `IN_PROGRESS` and then its terminal
        // status as the spans the clock owes pass
        // ([`crate::state::BatchEvaluationRecord::status_as_of`]) — so what the run did is
        // already true of the job by the time any status reports it.
        crate::state::run_batch_evaluation(
            ::std::sync::Arc::clone(&self.engine),
            ctx.callback().clone(),
            region.clone(),
            started_id.clone(),
            ::std::sync::Arc::clone(&self.runs),
        )
        .await;

        // The job EXISTS under its name from the instant this start is answered, which is what a
        // later start under that name is refused against
        // ([`crate::state::ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState::holds_batch_evaluation_named`]):
        // the name is held by a read-then-create registry whose row is written as the creation
        // completes, so a start admitted while this one was still being served read no job under
        // the name and minted its own.
        {
            let mut store = state.lock();
            store.record_batch_evaluation_start_answered(&started_id);
        }

        Ok(output)
    }
}
