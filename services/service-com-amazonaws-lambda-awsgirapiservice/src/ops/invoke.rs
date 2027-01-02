// SPDX-License-Identifier: CC0-1.0

//! @op Invoke
//!
//! Resolves the function and version to invoke out of [`crate::state`], refuses a
//! request the service itself would refuse, and answers the two invocation types whose
//! answer does not depend on the run: `DryRun`, which as the model documents runs no
//! function code at all ("Validate parameter values and verify that the user or role
//! has permission to invoke the function"), and `Event`, whose answer is the QUEUEING
//! receipt — "Event – Invoke the function asynchronously […] The API response only
//! includes a status code" — so the event is queued against the resolved version
//! exactly as `InvokeAsync` queues one, and the accepted status is answered. The queued
//! event is then DELIVERED to the function off the response path: the handler runs with
//! it, through the same in-process engine a synchronous invocation runs through, so
//! whatever the handler itself performs becomes observable shortly after the accepting
//! call, and a delivery whose handler errored is attempted again up to the attempts
//! Lambda documents (`crate::state::async_invocation`).
//!
//! An accepted `Event` invocation of a DURABLE function — one whose resolved
//! configuration carries a `DurableConfig` — or one that names a `DurableExecutionName`
//! also STARTS a durable execution in the function's own durable-execution state, and
//! answers the ARN that execution is addressed by: "The ARN of the durable execution that
//! was started. This is returned when invoking a durable function and provides a unique
//! identifier for tracking the execution." `ListDurableExecutionsByFunction` reports the
//! execution from that moment on, and a start naming an execution the function already
//! holds starts no duplicate: it answers that execution, except where the call WAITS for the
//! outcome of other work than the execution was started with, which is the modelled
//! `DurableExecutionAlreadyStartedException` (see [`start_durable_execution`]).
//!
//! Whether the invocation happens AT ALL is decided before any of that, by Lambda's
//! recursive-loop guardrail: an invocation that arrives as part of a request chain which
//! has already come back round into this function is one Lambda "stops […] being invoked"
//! when the function's recursive loop detection configuration is `Terminate`, and serves
//! untouched when it is `Allow`. A stopped synchronous invocation is the modelled
//! `RecursiveInvocationException`, a stopped asynchronous one is accepted and never
//! delivered, and each is metered as one `RecursiveInvocationsDropped` datapoint for the
//! function (`crate::state::recursion`).
//!
//! Every invocation the guardrail does NOT stop is one Lambda admits to the function, and
//! each is metered as one `Invocations` datapoint of the function and of the resource the
//! call addressed (`crate::state::metrics`), which is what a client reads to learn that a
//! function is being invoked at all. The dry run is metered by neither series, because it
//! invokes nothing.
//!
//! A `RequestResponse` invocation RUNS the function: the deployment package the store
//! holds for the resolved version is read, its handler is imported and called with the
//! event and the context, and what the handler produced is the answer — its returned value
//! as the response payload, or the error document and the `Unhandled` function-error signal
//! for an exception it raised, with the log tail when `LogType=Tail` asked for one. The run
//! happens in this process, in the interpreter `crate::state::execution` builds for the
//! function's runtime, bounded and contained there; a package this emulator embeds no
//! engine for is the modelled failure for it rather than a payload no function produced.
//!
//! Every run begins with Lambda ASSUMING the function's execution role — the role the run
//! happens as, and the role the credentials the handler's own SDK signs with are vended from —
//! so the role the resolved configuration names is resolved AT THE INSTANT OF THE INVOCATION:
//! once this account's IAM holds no role at that ARN any more, nothing can be assumed from it,
//! and the invocation is answered out of what credential is left rather than with this
//! emulator's own. An execution environment already vended a session of the role keeps it — the
//! handler runs and every call its SDK makes is refused by the service serving it, because that
//! credential resolves to no principal — and an invocation with no such credential at all is
//! refused with the AWS COMMON `AccessDeniedException` and runs nothing
//! (`crate::state::withdrawn_execution_role`). Either way the work the handler would have done
//! does not happen.
//!
//! An invocation of a PUBLISHED version of a function whose `SnapStart.ApplyOn` is
//! `PublishedVersions` is served by RESTORING the snapshot taken of that version when it was
//! published rather than by initializing the package again: the state the snapshotted
//! initialization left is the state the handler sees, every registered after-restore runtime
//! hook runs once per restored environment, and the run's report states what the restore took
//! in place of an `Init Duration` (`crate::state::execution::snapshot_entropy`). A restore
//! that cannot be performed is the modelled failure for it — the hook that raised, or the
//! restore budget the phase ran past — and never a result no handler produced.
//!
//! Two members of the REQUEST are read before any of that and passed on rather than judged.
//! The `x-amzn-RequestId` header a client may name its own request in NAMES THE INVOCATION: a
//! value that is a UUID is the id the run reports as `context.aws_request_id` and the id this
//! answer names, and one that is not is the modelled `InvalidRequestContentException` —
//! "a request header is invalid. For example, the 'x-amzn-RequestId' header is not a valid
//! UUID string" — refused whichever invocation type the request asked for, before anything is
//! resolved, queued, metered or run (`crate::service::request_id_header`). And the
//! `ClientContext` is DECODED and handed to the runtime, which builds the context object out
//! of it: what the decoded document holds is that runtime's to read, so a document it cannot
//! build a context object from fails the RUN the way a handler fails rather than being refused
//! as a bad request (`crate::state::invocation_client_context`).
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `Invoke::new(engine)` and drives it through the centralized request walk:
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
//! # Modeled contract for `Invoke`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json")
//! ```
//!
//! Invokes a Lambda Event Function. You can invoke a function synchronously (and wait for
//! the response), or asynchronously. By default, Lambda invokes your function synchronously
//! (i.e. theInvocationType is RequestResponse). To invoke a function asynchronously, set
//! InvocationType to Event. Lambda passes the ClientContext object to your function for
//! synchronous invocations only. For synchronous invocations, the maximum payload size is 6
//! MB. For asynchronous invocations, the maximum payload size is 1 MB. For synchronous
//! invocation, details about the function response, including errors, are included in the
//! response body and headers. For either invocation type, you can find more information in
//! the execution log and trace. When an error occurs, your function may be invoked multiple
//! times. Retry behavior varies by error type, client, event source, and invocation type.
//! For example, if you invoke a function asynchronously and it returns an error, Lambda
//! executes the function up to two more times. For more information, see Error handling and
//! automatic retries in Lambda. For asynchronous invocation, Lambda adds events to a queue
//! before sending them to your function. If your function does not have enough capacity to
//! keep up with the queue, events may be lost. Occasionally, your function may receive the
//! same event multiple times, even if no error occurs. To retain events that were not
//! processed, configure your function with a dead-letter queue. The status code in the API
//! response doesn't reflect function errors. Error codes are reserved for errors that
//! prevent your function from executing, such as permissions errors, quota errors, or
//! issues with your function's code and configuration. For example, Lambda returns
//! TooManyRequestsException if running the function would cause you to exceed a concurrency
//! limit at either the account level (ConcurrentInvocationLimitExceeded) or function level
//! (ReservedFunctionConcurrentInvocationLimitExceeded). For functions with a long timeout,
//! your client might disconnect during synchronous invocation while it waits for a
//! response. Configure your HTTP client, SDK, firewall, proxy, or operating system to allow
//! for long connections with timeout or keep-alive settings. This operation requires
//! permission for the lambda:InvokeFunction action. For details on how to set up
//! permissions for cross-account invocations, see Granting function access to other
//! accounts.
//!
//! ## Input
//!
//! * `ClientContext` (String) — Up to 3,583 bytes of base64-encoded data about the invoking
//!   client to pass to the function in the context object. Lambda passes the ClientContext
//!   object to your function for synchronous invocations only.
//! * `DurableExecutionName` (DurableExecutionName, len 1..64, pattern ^[a-zA-Z0-9-_]+$) — A
//!   unique name for the durable execution. If you invoke a durable function using a name
//!   that already exists with the same payload, Lambda returns the existing execution instead
//!   of creating a duplicate. If the payload differs, Lambda returns a
//!   DurableExecutionAlreadyStartedException error. If not specified, Lambda generates a
//!   unique identifier automatically. For more information, see Execution names.
//! * `FunctionName` (NamespacedFunctionName, len 1..256, pattern
//!   ^(arn:(aws[a-zA-Z-]*)?:lambda:)?((eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:)?(\d{12}:)?(function:)?([a-zA-Z0
//!   …) **required** — The name or ARN of the Lambda function, version, or alias. Name
//!   formats Function name – my-function (name-only), my-function:v1 (with alias). Function
//!   ARN – arn:aws:lambda:us-west-2:123456789012:function:my-function. Partial ARN –
//!   123456789012:function:my-function. You can append a version number or alias to any of
//!   the formats. The length constraint applies only to the full ARN. If you specify only the
//!   function name, it is limited to 64 characters in length.
//! * `InvocationType` (InvocationType, one of: DryRun | Event | RequestResponse) — Choose
//!   from the following options. RequestResponse (default) – Invoke the function
//!   synchronously. Keep the connection open until the function returns a response or times
//!   out. The API response includes the function response and additional data. Event – Invoke
//!   the function asynchronously. Send events that fail multiple times to the function's
//!   dead-letter queue (if one is configured). The API response only includes a status code.
//!   DryRun – Validate parameter values and verify that the user or role has permission to
//!   invoke the function.
//! * `LogType` (LogType, one of: None | Tail) — Set to Tail to include the execution log in
//!   the response. Applies to synchronously invoked functions only.
//! * `Payload` (Blob) — The JSON that you want to provide to your Lambda function as input.
//!   The maximum payload size is 6 MB for synchronous invocations and 1 MB for asynchronous
//!   invocations. You can enter the JSON directly. For example, --payload '{ "key": "value"
//!   }'. You can also specify a file path. For example, --payload file://payload.json.
//! * `Qualifier` (NumericLatestPublishedOrAliasQualifier, len 1..128, pattern
//!   ^\$(LATEST(\.PUBLISHED)?)|[a-zA-Z0-9-_$]+$) — Specify a version or alias to invoke a
//!   published version of the function.
//! * `TenantId` (TenantId, len 1..256, pattern ^[a-zA-Z0-9\._:\/=+\-@ ]+$) — The identifier
//!   of the tenant in a multi-tenant Lambda function.
//!
//! ## Output
//!
//! * `DurableExecutionArn` (DurableExecutionArn, len 1..1024, pattern
//!   ^arn:([a-zA-Z0-9-]+):lambda:([a-zA-Z0-9-]+):(\d{12}):function:([a-zA-Z0-9_-]+):(\$LATEST(?:\.PUBLISHED)?|[0-9]+)/durable
//!   …) — The ARN of the durable execution that was started. This is returned when invoking a
//!   durable function and provides a unique identifier for tracking the execution.
//! * `ExecutedVersion` (Version, len 1..1024, pattern ^(\$LATEST|[0-9]+)$) — The version of
//!   the function that executed. When you invoke a function with an alias, this indicates
//!   which version the alias resolved to.
//! * `FunctionError` (String) — If present, indicates that an error occurred during function
//!   execution. Details about the error are included in the response payload.
//! * `LogResult` (String) — The last 4 KB of the execution log, which is base64-encoded.
//! * `Payload` (Blob) — The response from the function, or an error object.
//! * `StatusCode` (Integer, default 0) **required** — The HTTP status code is in the 200
//!   range for a successful request. For the RequestResponse invocation type, this status
//!   code is 200. For the Event invocation type, this status code is 202. For the DryRun
//!   invocation type, the status code is 204.
//!
//! ## Errors
//!
//! * `CodeArtifactUserDeletedException` (HTTP 409) — The Lambda function couldn't be invoked
//!   because its code artifact user has been deleted. Wait for Lambda to provision a new code
//!   artifact user, or update the function's code package to recreate it.
//! * `CodeArtifactUserFailedException` (HTTP 409) — The Lambda function couldn't be invoked
//!   because provisioning of its code artifact user failed. Update the function's code
//!   package or check the Lambda function's State and StateReasonCode for additional context.
//! * `CodeArtifactUserPendingException` (HTTP 409) — The Lambda function couldn't be invoked
//!   because its code artifact user is still being provisioned. Wait for the function's State
//!   to become Active and try the request again.
//! * `DurableExecutionAlreadyStartedException` (HTTP 409) — The durable execution with the
//!   specified name has already been started. Each durable execution name must be unique
//!   within the function. Use a different name or check the status of the existing execution.
//! * `EC2AccessDeniedException` (HTTP 502) — Need additional permissions to configure VPC
//!   settings.
//! * `EC2ThrottledException` (HTTP 502) — Amazon EC2 throttled Lambda during Lambda function
//!   initialization using the execution role provided for the function.
//! * `EC2UnexpectedException` (HTTP 502) — Lambda received an unexpected Amazon EC2 client
//!   exception while setting up for the Lambda function.
//! * `EFSIOException` (HTTP 410) — An error occurred when reading from or writing to a
//!   connected file system.
//! * `EFSMountConnectivityException` (HTTP 408) — The Lambda function couldn't make a network
//!   connection to the configured file system.
//! * `EFSMountFailureException` (HTTP 403) — The Lambda function couldn't mount the
//!   configured file system due to a permission or configuration issue.
//! * `EFSMountTimeoutException` (HTTP 408) — The Lambda function made a network connection to
//!   the configured file system, but the mount operation timed out.
//! * `ENILimitReachedException` (HTTP 502) — Lambda couldn't create an elastic network
//!   interface in the VPC, specified as part of Lambda function configuration, because the
//!   limit for network interfaces has been reached. For more information, see Lambda quotas.
//! * `ENINotReadyException` (HTTP 502) — Lambda couldn't invoke the Lambda function because
//!   the elastic network interface (ENI) configured for its VPC connection isn't ready yet.
//!   Wait a few moments and try the request again. For more information about VPC
//!   configuration, see Configuring a Lambda function to access resources in a VPC.
//! * `InvalidParameterValueException` (HTTP 400) — One of the parameters in the request is
//!   not valid.
//! * `InvalidRequestContentException` (HTTP 400) — The request body could not be parsed as
//!   JSON, or a request header is invalid. For example, the 'x-amzn-RequestId' header is not
//!   a valid UUID string.
//! * `InvalidRuntimeException` (HTTP 502) — The runtime or runtime version specified is not
//!   supported.
//! * `InvalidSecurityGroupIDException` (HTTP 502) — The security group ID provided in the
//!   Lambda function VPC configuration is not valid.
//! * `InvalidSubnetIDException` (HTTP 502) — The subnet ID provided in the Lambda function
//!   VPC configuration is not valid.
//! * `InvalidZipFileException` (HTTP 502) — Lambda could not unzip the deployment package.
//! * `KMSAccessDeniedException` (HTTP 502) — Lambda couldn't decrypt the environment
//!   variables because KMS access was denied. Check the Lambda function's KMS permissions.
//! * `KMSDisabledException` (HTTP 502) — Lambda couldn't decrypt the environment variables
//!   because the KMS key used is disabled. Check the Lambda function's KMS key settings.
//! * `KMSInvalidStateException` (HTTP 502) — Lambda couldn't decrypt the environment
//!   variables because the state of the KMS key used is not valid for Decrypt. Check the
//!   function's KMS key settings.
//! * `KMSNotFoundException` (HTTP 502) — Lambda couldn't decrypt the environment variables
//!   because the KMS key was not found. Check the function's KMS key settings.
//! * `ModeNotSupportedException` (HTTP 400) — The Lambda function doesn't support the
//!   invocation mode requested. For example, calling Invoke with
//!   InvocationType=RequestResponse on a function configured for asynchronous-only
//!   invocation, or vice versa. For more information about invocation types, see Invoking
//!   Lambda functions.
//! * `NoPublishedVersionException` (HTTP 400) — The function has no published versions
//!   available.
//! * `RecursiveInvocationException` (HTTP 400) — Lambda has detected your function being
//!   invoked in a recursive loop with other Amazon Web Services resources and stopped your
//!   function's invocation.
//! * `RequestTooLargeException` (HTTP 413) — The request payload exceeded the Invoke request
//!   body JSON input quota. For more information, see Lambda quotas.
//! * `ResourceConflictException` (HTTP 409) — The resource already exists, or another
//!   operation is in progress.
//! * `ResourceNotFoundException` (HTTP 404) — The resource specified in the request does not
//!   exist.
//! * `ResourceNotReadyException` (HTTP 502) — The function is inactive and its VPC connection
//!   is no longer available. Wait for the VPC connection to reestablish and try again.
//! * `RuntimeAliasDeletedException` (HTTP 409) — The runtime alias for your function is no
//!   longer available. Update your function to use an available runtime alias.
//! * `RuntimeVersionDeletedException` (HTTP 409) — The runtime version used by your function
//!   is no longer available. Update your function to use an available runtime version or
//!   runtime alias.
//! * `S3FilesMountConnectivityException` (HTTP 408) — The Lambda function couldn't make a
//!   network connection to the configured S3 Files access point.
//! * `S3FilesMountFailureException` (HTTP 403) — The Lambda function couldn't mount the
//!   configured S3 Files access point due to a permission or configuration issue.
//! * `S3FilesMountTimeoutException` (HTTP 408) — The Lambda function made a network
//!   connection to the configured S3 Files access point, but the mount operation timed out.
//! * `SerializedRequestEntityTooLargeException` (HTTP 413) — The request payload exceeded the
//!   maximum allowed size for serialized request entities.
//! * `ServiceException` (HTTP 500) — The Lambda service encountered an internal error.
//! * `ServiceQuotaExceededException` (HTTP 402) — The request would exceed a service quota.
//!   For more information about Lambda service quotas, see Lambda quotas. To request a quota
//!   increase, see Requesting a quota increase in the Service Quotas User Guide.
//! * `SnapStartException` (HTTP 400) — The afterRestore() runtime hook encountered an error.
//!   For more information, check the Amazon CloudWatch logs.
//! * `SnapStartNotReadyException` (HTTP 409) — Lambda is initializing your function. You can
//!   invoke the function when the function state becomes Active.
//! * `SnapStartRegenerationFailureException` (HTTP 409) — Lambda couldn't regenerate the
//!   SnapStart snapshot for the function. SnapStart-enabled functions periodically regenerate
//!   snapshots when their underlying runtime or dependencies change; this regeneration
//!   failed. Wait for Lambda to retry, or update the function's configuration to trigger a
//!   new snapshot. For more information, see Lambda SnapStart.
//! * `SnapStartTimeoutException` (HTTP 408) — Lambda couldn't restore the snapshot within the
//!   timeout limit.
//! * `SubnetIPAddressLimitReachedException` (HTTP 502) — Lambda couldn't set up VPC access
//!   for the Lambda function because one or more configured subnets has no available IP
//!   addresses.
//! * `TooManyRequestsException` (HTTP 429) — The request throughput limit was exceeded. For
//!   more information, see Lambda quotas.
//! * `UnsupportedMediaTypeException` (HTTP 415) — The content type of the Invoke request body
//!   is not JSON.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `InvokeError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-lambda-awsgirapiservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `InvokeError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.lambda#Invoke")]
#[derive(Debug)]
pub enum InvokeErrorModeled {
    CodeArtifactUserDeletedException(CodeArtifactUserDeletedException),
    CodeArtifactUserFailedException(CodeArtifactUserFailedException),
    CodeArtifactUserPendingException(CodeArtifactUserPendingException),
    DurableExecutionAlreadyStartedException(DurableExecutionAlreadyStartedException),
    EC2AccessDeniedException(EC2AccessDeniedException),
    EC2ThrottledException(EC2ThrottledException),
    EC2UnexpectedException(EC2UnexpectedException),
    EFSIOException(EFSIOException),
    EFSMountConnectivityException(EFSMountConnectivityException),
    EFSMountFailureException(EFSMountFailureException),
    EFSMountTimeoutException(EFSMountTimeoutException),
    ENILimitReachedException(ENILimitReachedException),
    ENINotReadyException(ENINotReadyException),
    InvalidParameterValueException(InvalidParameterValueException),
    InvalidRequestContentException(InvalidRequestContentException),
    InvalidRuntimeException(InvalidRuntimeException),
    InvalidSecurityGroupIDException(InvalidSecurityGroupIDException),
    InvalidSubnetIDException(InvalidSubnetIDException),
    InvalidZipFileException(InvalidZipFileException),
    KMSAccessDeniedException(KMSAccessDeniedException),
    KMSDisabledException(KMSDisabledException),
    KMSInvalidStateException(KMSInvalidStateException),
    KMSNotFoundException(KMSNotFoundException),
    ModeNotSupportedException(ModeNotSupportedException),
    NoPublishedVersionException(NoPublishedVersionException),
    RecursiveInvocationException(RecursiveInvocationException),
    RequestTooLargeException(RequestTooLargeException),
    ResourceConflictException(ResourceConflictException),
    ResourceNotFoundException(ResourceNotFoundException),
    ResourceNotReadyException(ResourceNotReadyException),
    RuntimeAliasDeletedException(RuntimeAliasDeletedException),
    RuntimeVersionDeletedException(RuntimeVersionDeletedException),
    S3FilesMountConnectivityException(S3FilesMountConnectivityException),
    S3FilesMountFailureException(S3FilesMountFailureException),
    S3FilesMountTimeoutException(S3FilesMountTimeoutException),
    SerializedRequestEntityTooLargeException(SerializedRequestEntityTooLargeException),
    ServiceException(ServiceException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
    SnapStartException(SnapStartException),
    SnapStartNotReadyException(SnapStartNotReadyException),
    SnapStartRegenerationFailureException(SnapStartRegenerationFailureException),
    SnapStartTimeoutException(SnapStartTimeoutException),
    SubnetIPAddressLimitReachedException(SubnetIPAddressLimitReachedException),
    TooManyRequestsException(TooManyRequestsException),
    UnsupportedMediaTypeException(UnsupportedMediaTypeException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::invoke::InvokeError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type InvokeError = crate::scaffolded::Scaffolded<InvokeErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<InvokeErrorModeled> for InvokeError {
    fn from(modeled: InvokeErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `Invoke` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct Invoke<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> Invoke<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for Invoke<Eng>
{
    type Input = InvokeInput;
    type Output = InvokeOutput;
    type Error = InvokeError;

    const NAME: &'static str = "Invoke";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::INVOKE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::INVOKE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // A client may name this invocation itself, in the `x-amzn-RequestId` header: the id
        // it named is the id the invocation runs under and its answer reports, and a value
        // that is no UUID is the modelled 400 before anything is resolved, queued, metered or
        // run — whichever invocation type the request asked for, since the header is read off
        // the request alone (`crate::service::request_id_header`).
        let caller_request_id =
            crate::service::request_id_header::caller_request_id(ctx).map_err(|message| {
                InvokeError::from(InvokeErrorModeled::InvalidRequestContentException(
                    InvalidRequestContentException {
                        r#type: None,
                        message: Some(message.to_string()),
                    },
                ))
            })?;
        // A `Qualifier` outside the pattern its member declares names no version or alias
        // at all, so it is refused as the request violation it is, before anything is
        // looked up (`crate::state::admitted_qualifier`).
        crate::state::admitted_qualifier(input.qualifier.as_deref())?;

        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(InvokeErrorModeled::ServiceException(ServiceException {
                r#type: None,
                message: Some("Lambda state is not reachable on this engine".to_string()),
            })
            .into());
        };

        // "By default, Lambda invokes your function synchronously (i.e. the
        // InvocationType is RequestResponse)." The model's `InvocationType` enum is
        // what the boundary validator checked, so only its three values reach here.
        let invocation_type = input
            .invocation_type
            .as_deref()
            .unwrap_or(INVOCATION_TYPE_REQUEST_RESPONSE)
            .to_string();

        let region = crate::state::request_region(ctx);
        // Lambda decides an invocation at the IAM layer, BEFORE the function is reached: an
        // invocation whose calling principal is granted `lambda:InvokeFunction` on the
        // addressed function neither by its own identity-based policies nor by that
        // function's resource-based policy is refused with the 403 `AccessDeniedException`
        // (`crate::state::invoke_authorization`). It is asked first, with no store guard
        // held, so a refused invocation resolves nothing, queues nothing, meters nothing and
        // runs nothing — and tells an unauthorized caller nothing about what the account
        // holds. The DRY RUN is decided here too: it "validate[s] parameter values and
        // verif[ies] that the user or role has permission to invoke the function".
        crate::state::authorize_invocation(
            &*self.engine,
            ctx,
            crate::state::INVOKE_FUNCTION_ACTION,
            &region,
            &input.function_name,
            input.qualifier.as_deref(),
        )?;
        let now = ::std::time::SystemTime::now();
        // "Set to Tail to include the execution log in the response. Applies to
        // synchronously invoked functions only."
        let log_type = input.log_type.clone();
        // "Up to 3,583 bytes of base64-encoded data about the invoking client to pass to
        // the function in the context object": the handler is given the DECODED document, and
        // the object the handler reads (`context.client_context`) is the one its own runtime
        // builds out of it — so a value that does not DECODE is refused rather than passed on
        // as itself, a value past the quota is refused where it would be DELIVERED, and an
        // asynchronous invocation — whose answer "only includes a status code" and whose queued
        // event is not this request — is handed none of it
        // (`crate::state::invocation_client_context`). What the document holds is the runtime's
        // to read: one it cannot build a context object from fails the RUN, as a handler fails.
        let client_context = crate::state::invocation_client_context(
            input.client_context.as_deref(),
            invocation_type != INVOCATION_TYPE_EVENT,
        )
        .map_err(|message| {
            InvokeError::from(InvokeErrorModeled::InvalidRequestContentException(
                InvalidRequestContentException {
                    r#type: None,
                    message: Some(message),
                },
            ))
        })?;
        // "The JSON that you want to provide to your Lambda function as input": a body that
        // is not JSON is refused with the modelled 400 carrying the parse diagnostic
        // (`crate::state::invocation_payload`), and an absent or empty one is the documented
        // no-event invocation.
        //
        // The content of the request is judged BEFORE the function it names is resolved,
        // exactly as the `ClientContext` above is: the payload is read off this request alone
        // and no state decides whether it is JSON, so a body that carries none is the
        // request's own defect however the name it carries resolves. Resolving first would
        // answer a malformed body with the refusal for a missing resource, and a caller
        // branching on the error code would go looking for a deployment instead of fixing
        // its event.
        let payload = input.payload.clone().unwrap_or_default();
        if let Some(message) = crate::state::unparseable_payload_message(&payload) {
            return Err(InvokeErrorModeled::InvalidRequestContentException(
                InvalidRequestContentException {
                    r#type: None,
                    message: Some(message),
                },
            )
            .into());
        }
        // WHO this invocation is made by, as the runtime reports it to the handler in
        // `context.identity`: the Amazon Cognito identity the CALLER's credential was vended
        // to, resolved off the credential this request was signed with
        // (`crate::state::caller_cognito_identity`). `None` for a credential no identity pool
        // vended — an IAM user's key, an assumed-role session, the account's own — whose
        // handler reads no identity off its context. Read once, off this request.
        let cognito_identity =
            crate::state::caller_cognito_identity(&*self.engine, ctx, now);
        // The tracing header the CALLER supplied, which is both what the recursive-loop
        // guardrail names this request's chain by and what the run's own trace context
        // continues (`crate::state::execution::trace_context`). Read once, off this
        // request.
        let supplied_trace = crate::state::supplied_trace_header(ctx);
        // The chains of the RECORDS this invocation is being handed, where it is a delivery an
        // event source mapping's poller is making: a batch may carry records of many chains, so
        // the invocation runs under a chain of its own and LINKS back to each of theirs
        // (`crate::state::execution::trace_context`). Read once, off this request.
        let supplied_links = crate::state::supplied_event_source_links(ctx);
        // The resource an INVOCATION says it could not find, built from the request alone.
        // Which of the two readings of it applies is what the INVOCATION TYPE decides: a
        // synchronous caller is waiting on the version that would have run, so the refusal
        // names the version the pair RESOLVED — the unpublished version's own label where the
        // request named no qualifier (`crate::state::resolved_invocation_arn`). An
        // asynchronous invocation is handed on rather than run for the caller, so no version
        // is resolved on its behalf and the refusal names the identifier the request
        // ADDRESSED, unqualified where it named no qualifier
        // (`crate::state::addressed_arn_of`) — which is also how the asynchronous entry
        // point `InvokeAsync` and every LOOKUP of a function spell it.
        let not_found_arn = match crate::state::parse_function_reference(&input.function_name) {
            Some(reference) if invocation_type == INVOCATION_TYPE_EVENT => {
                crate::state::addressed_arn_of(&region, &reference, input.qualifier.as_deref())
            }
            Some(reference) => crate::state::resolved_invocation_arn(
                &region,
                &reference,
                input.qualifier.as_deref(),
            ),
            // A `FunctionName` that names no function at all: the resolution refuses it as
            // malformed, so there is no resource of this service to name.
            None => None,
        };
        // The store guard lives in THIS block and no longer: everything the run needs is
        // copied out of the record here, and the run below happens with no guard held, so
        // one caller's handler cannot stall another caller's request.
        let (invocation, slot, function_name, metered, kms_key_arn) = {
            let mut store = state.lock();
        let (record, version) = crate::state::resolve_function(
            &mut store,
            &input.function_name,
            input.qualifier.as_deref(),
            &region,
            now,
        )
        .map_err(|failure| match failure {
            crate::state::ResolveFailure::Malformed(message) => {
                InvokeErrorModeled::InvalidParameterValueException(
                    InvalidParameterValueException {
                        r#type: None,
                        message: Some(message),
                    },
                )
            }
            crate::state::ResolveFailure::NotFound(message) => {
                InvokeErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
                    r#type: None,
                    message: Some(
                        not_found_arn
                            .as_ref()
                            .map_or(message, |arn| format!("Function not found: {arn}")),
                    ),
                })
            }
        })?;

        // The model documents the provisioning window on `CreateFunction` ("During this
        // time, you can't invoke or modify the function") and on `StateReasonCode`
        // ("When the code is Creating, you can't invoke or modify the function"), so an
        // invocation that RUNS the function for its caller and arrives inside it is refused
        // rather than served.
        //
        // An ASYNCHRONOUS invocation is not one of those. "For asynchronous invocation,
        // Lambda adds events to a queue before sending them to your function"
        // (`smithy_query(query="operation",operation="Invoke")`), and what its answer
        // promises is that queueing alone — "a success response (202 Accepted) indicates
        // that the request is queued for invocation" — so nothing is run for the caller
        // here and the window refuses nothing: the event is QUEUED like any other, and the
        // function is sent it once it is invocable
        // (`crate::state::FunctionRecord::queue_async_invocation`). Answering the window
        // with a refusal instead would lose an event to a state the clock was already about
        // to clear.
        if invocation_type != INVOCATION_TYPE_EVENT {
            // The state the QUALIFIER this call addressed is served in, which is the
            // function's for every qualifier but one whose own lifecycle has to settle first:
            // a SnapStart published version is usable only once the snapshot taken when it was
            // published succeeded (`crate::state::VersionLifecycle`), so a version whose
            // initialization failed is refused here with the state it is in.
            let serving_state = record.serving_state(&version);
            if serving_state != crate::state::STATE_ACTIVE {
                return Err(InvokeErrorModeled::ResourceConflictException(
                    ResourceConflictException {
                        r#type: None,
                        message: Some(format!(
                            "The operation cannot be performed at this time. The function is \
                             currently in the following state: {serving_state}"
                        )),
                    },
                )
                .into());
            }
        }

        // The payload QUOTA — "the maximum payload size is 6 MB for synchronous
        // invocations and 1 MB for asynchronous invocations" — is checked on the request's
        // own body before it is read as an input at all, and answered in the envelope AWS
        // answers it in (`crate::service::request_quota`), so there is no second check
        // here; whether the body is JSON at all was judged above, off the request alone.

        // `ExecutedVersion` is "the version of the function that executed. When you invoke
        // a function with an alias, this indicates which version the alias resolved to" —
        // so it is the version the qualifier resolves to for THIS invocation (a number, or
        // `$LATEST`), never the alias name the call addressed. An alias that splits its
        // invocations between two versions resolves per invocation
        // (`crate::state::alias_routing`), which is what makes a weighted alias reach both.
        let executed_version = record
            .routed_version(&version)
            .unwrap_or_else(|| version.clone());
        // The ARN the handler is told it was invoked through: the one the CALL addressed,
        // carrying exactly the qualifier the call named ($LATEST included) and unqualified
        // only where the call named none (`crate::state::invoked_function_arn`) — so a call
        // that named the unpublished version reads that name back rather than an ARN with no
        // qualifier on it.
        let invoked_arn = crate::state::invoked_function_arn(
            &record.arn,
            crate::state::named_qualifier(&input.function_name, input.qualifier.as_deref())
                .as_deref(),
        );
        // The configuration the invocation RESOLVED — a published version's frozen one, or
        // the unpublished version's — which is what the run is performed under. It is read
        // for the version this invocation resolved to, so the configuration the run happens
        // under belongs to the version it reports.
        let resolved_config = record
            .config_of(&executed_version)
            .cloned()
            .unwrap_or_else(|| record.config.clone());

        // A function that runs on a CAPACITY PROVIDER is invoked through a PUBLISHED version
        // registered with that provider: its unpublished configuration runs on no compute of
        // the provider, so an invocation that resolved to the unpublished version is refused
        // here, before anything is run or metered, in the modelled error AWS answers that
        // precondition with (see [`crate::state::capacity_provider_invocation_refusal`]).
        if let Some(refusal) = crate::state::capacity_provider_invocation_refusal(
            record,
            &executed_version,
            crate::state::named_qualifier(&input.function_name, input.qualifier.as_deref())
                .as_deref(),
        ) {
            return Err(match refusal {
                crate::state::CapacityProviderInvocationRefusal::NoPublishedVersion(message) => {
                    InvokeErrorModeled::NoPublishedVersionException(NoPublishedVersionException {
                        r#type: None,
                        message: Some(message),
                    })
                }
                crate::state::CapacityProviderInvocationRefusal::UnpublishedVersion(message) => {
                    InvokeErrorModeled::InvalidParameterValueException(
                        InvalidParameterValueException {
                            r#type: None,
                            message: Some(message),
                        },
                    )
                }
            }
            .into());
        }

        // `ExecutionTimeout` "applies to the entire durable execution, not individual function
        // invocations", and the SYNCHRONOUS path serves an execution configured to run no
        // longer than the thirty-minute cap: a version configured above it is refused as the
        // parameter value that rules the mode out, before anything runs, is started or is
        // metered, rather than answered with the result of one run — and the refusal starts no
        // execution (see [`crate::state::durable_invocation_mode_refusal`]).
        if let Some(message) = crate::state::durable_invocation_mode_refusal(
            resolved_config.durable_config.as_ref(),
            &invocation_type,
        ) {
            return Err(InvokeErrorModeled::InvalidParameterValueException(
                InvalidParameterValueException {
                    r#type: None,
                    message: Some(message),
                },
            )
            .into());
        }

        // "Tenant isolation mode allows for invocation to be sent to a corresponding
        // execution environment dedicated to a specific tenant ID": a function configured
        // that way has no un-tenanted environment to run in, so an invocation of it that
        // names no tenant is refused here — before the run, before an environment is chosen
        // and before the invocation is metered — rather than served with no tenant context,
        // and an invocation that names a tenant of a function configured for NO tenancy names
        // a tenant no environment of it is keyed by, so it is refused as well.
        // The requirement is the FUNCTION's and conditional on its stored configuration,
        // which no input constraint can state, so Lambda words the refusal itself, in its own
        // text for this error class, carried by the modelled 400 AWS answers it with (see
        // [`crate::state::tenancy_invocation_refusal`]). The DRY RUN enters NO execution
        // environment — it "validate[s] parameter values and verif[ies] that the user or role
        // has permission to invoke the function" and runs nothing — so neither half of the
        // requirement is asked of it: which environment would have served the invocation is
        // what both halves are about, and no environment is chosen for a call that runs
        // nothing.
        if let Some(message) = crate::state::tenancy_invocation_refusal(
            resolved_config.tenancy_config.as_ref(),
            input.tenant_id.as_deref(),
            invocation_type != INVOCATION_TYPE_DRY_RUN,
        ) {
            return Err(InvokeErrorModeled::InvalidParameterValueException(
                InvalidParameterValueException {
                    // WHICH of the two legs of this invocation names the CLASS of its fault is
                    // recorded per leg: the asynchronous one, whose request is taken by the
                    // queueing front door, carries the class, and the synchronous one carries
                    // its message alone. So this is one of the two refusals of this service
                    // that state the member themselves rather than having it named on the
                    // rendered body (`crate::service::fault_class`, whose own table holds the
                    // sentence back from that naming).
                    r#type: (invocation_type == INVOCATION_TYPE_EVENT)
                        .then(|| crate::service::fault_class::USER_FAULT.to_string()),
                    message: Some(message),
                },
            )
            .into());
        }

        if invocation_type == INVOCATION_TYPE_DRY_RUN {
            // "DryRun – Validate parameter values and verify that the user or role has
            // permission to invoke the function." Nothing runs for a dry run even on
            // the real service, so this is the whole operation: the validation above
            // passed, and the documented status for it is 204 with no payload. `LogType`
            // "applies to synchronously invoked functions only", so there is no log
            // tail to report either.
            //
            // The payload is the EMPTY one rather than no payload at all: `Payload` is
            // this operation's `@httpPayload`, so it IS the response body, and a `None`
            // would leave the body to the JSON object the other members would otherwise
            // make up — a body the 204 status cannot carry, which an SDK reads as a
            // response shorter than its declared length.
            return Ok(InvokeOutput {
                status_code: DRY_RUN_STATUS,
                executed_version: Some(executed_version),
                payload: Some(Vec::new()),
                ..InvokeOutput::default()
            });
        }

        // Lambda's RECURSIVE-LOOP guardrail decides whether this invocation happens at
        // all, which is before anything is queued, started or run: "When Lambda detects a
        // recursive loop and your function's recursive loop detection configuration is set
        // to Terminate, it stops your function being invoked and notifies you"
        // (`PutFunctionRecursionConfig`). So the invocation is counted against the request
        // chain it belongs to and the decision read off the function's own stored
        // configuration (`crate::state::recursion`), and an invocation the guardrail stops
        // is metered as one `RecursiveInvocationsDropped` datapoint for the function —
        // published off the response path, with the store lock released, because it goes
        // into CloudWatch's own store.
        //
        // The DRY RUN returns above this point deliberately: it "validate[s] parameter
        // values and verif[ies] that the user or role has permission to invoke the
        // function" and invokes nothing, so it is no hop of any chain.
        //
        // The chain this invocation belongs to is the one it RUNS under: the chain its caller
        // named, or the one Lambda minted for it where the caller named none — "every
        // invocation has one", and the invocations the handler then makes carry that same
        // root onward (`crate::state::execution::trace_context`). So the hop a client makes
        // with no tracing header of its own is counted as the FIRST hop of the chain Lambda
        // minted for it, and the depth the guardrail counts is the depth of the whole chain
        // rather than of the part of it a caller happened to name.
        let invocation_trace = crate::state::invocation_trace_context(
            supplied_trace.as_deref(),
            &resolved_config.tracing_mode,
            now,
        );
        let stopped = crate::state::guardrail(record, invocation_trace.chain(), now)
            == crate::state::Guardrail::Stopped;
        let function_name = record.config.name.clone();
        // An invocation the guardrail did not stop is one Lambda ADMITS to the function, and
        // every admitted invocation is metered as one `Invocations` datapoint of the function,
        // of the resource this call addressed and of the version that served it
        // (`crate::state::metrics`). The count is of invocation requests that reached the
        // function, whatever the execution each one started comes to, so it is published for
        // the run this emulator refuses below as much as for one it serves — and never for a
        // request refused before the function is reached (an unresolvable name, a function that
        // cannot be invoked yet, a payload over the limit or not JSON, the dry run that returns
        // above, a stopped invocation).
        let metered =
            crate::state::InvokedTarget::new(&function_name, &version, &executed_version);

        if invocation_type == INVOCATION_TYPE_EVENT {
            // An accepted event whose invocation the guardrail stopped is still ACCEPTED —
            // the answer to an asynchronous invocation "only includes a status code" and
            // reports the queueing, which happened — but the invocation it would have been
            // delivered to does not happen, and no durable execution starts for a run
            // Lambda stopped. The entry records that outcome at once rather than waiting
            // for a delivery attempt that will never be made.
            if stopped {
                record.record_stopped_async_invocation(
                    &version,
                    &crate::service::request_id_header::starting_invocation_named_by(
                        caller_request_id.as_deref(),
                    ),
                    payload,
                    now,
                );
                drop(store);
                crate::state::publish_recursive_invocation_dropped(&*self.engine, &function_name);
                return Ok(InvokeOutput {
                    status_code: ACCEPTED_STATUS,
                    payload: Some(Vec::new()),
                    ..InvokeOutput::default()
                });
            }
            // "Event – Invoke the function asynchronously. […] The API response only
            // includes a status code": an asynchronous invocation's answer says nothing
            // about the run, because the run has not happened when it is given. What the
            // call promises is the QUEUEING — "A success response (202 Accepted)
            // indicates that the request is queued for invocation" — so that is what is
            // performed and persisted here, one queue entry against the version this
            // call resolved, through the same state as `InvokeAsync`'s. The function is
            // then INVOKED with that event, off the response path and after the queueing
            // delay, and the entry keeps what the run came to
            // (`crate::state::async_invocation::deliver`).
            //
            // `ExecutedVersion` is withheld: it is "the version of the function that
            // executed", and no version has executed when the event is merely queued.
            // The payload is the EMPTY one rather than no payload at all, for the reason
            // the dry run's is (`Payload` is this operation's `@httpPayload`, so it IS
            // the body the accepted status carries).
            //
            // An accepted invocation of a DURABLE function also STARTS a durable
            // execution, which is the handle every durable-execution operation addresses:
            // `DurableExecutionName` is "A unique name for the durable execution […] If
            // not specified, Lambda generates a unique identifier automatically", and
            // `DurableExecutionArn` is "The ARN of the durable execution that was started.
            // This is returned when invoking a durable function". So the execution is
            // registered before the event is queued — a start that is refused queues
            // nothing — and its ARN is answered.
            let started = start_durable_execution(
                record,
                input.durable_execution_name.as_deref(),
                &executed_version,
                &payload,
                // The execution keeps the tenant the invocation named and the X-Ray chain it
                // runs under — the very context the queued delivery reports to the handler in
                // `_X_AMZN_TRACE_ID` below.
                &crate::state::DurableExecutionStartContext {
                    tenant_id: input.tenant_id.as_deref(),
                    trace_header: Some(invocation_trace.header.as_str()),
                    // "The API response only includes a status code": this invocation is
                    // answered that its request was accepted rather than the outcome of the
                    // execution it names, so a name the function already holds is answered
                    // with that execution whatever payload this call carries
                    // (`crate::state::FunctionRecord::start_durable_execution_for_tenant`).
                    awaits_the_outcome: false,
                },
                now,
            )?;
            // A repeat that named an execution already started is the SAME invocation,
            // not a second one — "Lambda returns the existing execution instead of
            // creating a duplicate" — so it queues no second event either.
            //
            // The event the queue holds is the one the function is then INVOKED with:
            // "Event – Invoke the function asynchronously", so the delivery is made once
            // the store is released, and the entry the delivery records its outcome on is
            // the one carrying this invocation's own request id.
            let delivered = (!started.deduplicated).then(|| {
                let invocation = crate::state::Invocation {
                    function_name: function_name.clone(),
                    executed_version: executed_version.clone(),
                    invoked_function_arn: invoked_arn.clone(),
                    region: region.clone(),
                    runtime: resolved_config.runtime.clone(),
                    handler: resolved_config.handler.clone(),
                    code_revision: record
                        .serving_revision_of(&executed_version, &resolved_config.revision_id),
                    variables: resolved_config.environment.clone().unwrap_or_default(),
                    memory_size: resolved_config.memory_size,
                    ephemeral_storage_mb: resolved_config.ephemeral_storage_mb,
                    timeout: resolved_config.timeout,
                    architecture: resolved_config
                        .architectures
                        .first()
                        .cloned()
                        .unwrap_or_default(),
                    zip_bytes: record
                        .serving_code_of(&executed_version)
                        .zip_bytes
                        .clone(),
                    layer_zips: crate::state::layer_archives(&resolved_config.layers),
                    layer_arns: crate::state::layer_version_arns(&resolved_config.layers),
                    // The event the DELIVERY hands the handler carries the durable execution
                    // this invocation started — its ARN, its current checkpoint token and the
                    // state the run begins from — under the same rule the synchronous run's
                    // event carries them
                    // (`crate::state::durable_run::durable_handler_event`); an invocation of a
                    // function configured for nothing durable starts none, and its event is
                    // the payload the caller sent.
                    payload: match (
                        started.durable_execution_arn.as_deref(),
                        started.checkpoint_token.as_deref(),
                    ) {
                        (Some(arn), Some(token)) => {
                            crate::state::durable_run::durable_handler_event(
                                &payload,
                                arn,
                                token,
                                &started.initial_execution_state,
                            )
                        }
                        _ => payload.clone(),
                    },
                    client_context: client_context.clone(),
                    tenant_id: input.tenant_id.clone(),
                    // The identity the CALLER of this accepting call was vended, which is
                    // the identity the delivery's own run reports: the event is invoked on
                    // behalf of the caller that queued it.
                    cognito_identity: cognito_identity.clone(),
                    request_id: crate::service::request_id_header::starting_invocation_named_by(
                        caller_request_id.as_deref(),
                    ),
                    // The X-Ray trace context the queued invocation runs with: the chain
                    // its CALLER named, read off this request's own tracing header, under
                    // the rule the function's `TracingConfig` mode gives, linking back to
                    // the chains of the records it was handed
                    // (`crate::state::execution::trace_context`). It is the very context the
                    // guardrail counted this hop against above, so the chain this delivery
                    // runs under is the one its own depth was read off.
                    trace: Some(invocation_trace.clone().linking_to(supplied_links.clone())),
                    // A queued event is delivered off the response path, so no execution
                    // environment has been chosen for it at this point and none of the
                    // qualifier's provisioned ones is holding it: the delivery runs on an
                    // environment Lambda initialises for it
                    // (`crate::state::execution_slot`).
                    initialization_type:
                        crate::state::execution_slot::INITIALIZATION_TYPE_ON_DEMAND,
                    // The AWS SDK this runtime supplies the handler reaches the rest of
                    // this emulator through, built from the callback the framework handed
                    // THIS request and signing as the session of the function's own
                    // execution role — the same seam a synchronous invocation's run gets.
                    aws: crate::state::function_sdk_access_in_vpc(
                        &*self.engine,
                        ctx,
                        &region,
                        &resolved_config.role,
                        &function_name,
                        &record.vpc_network_interface_ids,
                    ),
                    // Whether that seam has any credential of the role to sign with at all:
                    // Lambda assumes the function's execution role to run it, so an event whose
                    // function names a role this account's IAM held and holds no longer is
                    // delivered to an execution environment that either presents the credential
                    // it was already vended — and has every call it makes refused — or has none
                    // and cannot be built (`crate::state::withdrawn_execution_role`). Read where
                    // the delivery is assembled, which is the instant this invocation resolves
                    // the role.
                    execution_role_withdrawn: crate::state::execution_role_vends_no_credential(
                        &*self.engine,
                        &resolved_config.role,
                        &function_name,
                    ),
                    // The FILE SYSTEMS the run mounts: each Amazon EFS access point the
                    // function's `FileSystemConfigs` name, resolved to the access point's own
                    // root directory and the files behind it
                    // (`crate::state::file_system_mounts`).
                    file_systems: crate::state::mounted_file_systems(
                        &*self.engine,
                        &region,
                        &resolved_config,
                        now,
                    ),
                    // Where the run's log is delivered, and what the function's execution
                    // role may do there (`crate::state::execution::log_delivery`).
                    logs: Some(crate::state::log_target(
                        &*self.engine,
                        &region,
                        &resolved_config,
                    )),
                    // What the run this delivery makes is metered by once it has run,
                    // carried on the invocation because the run happens off the response
                    // path (`crate::state::metrics`).
                    metrics: Some(crate::state::InvocationMetrics::new(
                        &*self.engine,
                        &metered,
                    )),
                    // Whether the execution environment the delivery runs in is RESTORED
                    // FROM A SNAPSHOT, which is what gives it a restore phase at all
                    // (`crate::state::restores_from_a_snapshot`).
                    restored_from_a_snapshot: crate::state::restores_from_a_snapshot(
                        resolved_config.snap_start_apply_on.as_deref(),
                        &executed_version,
                    ),
                    // ... and the SNAPSHOT it is restored from, which is the one taken of the
                    // version this delivery resolved to
                    // (`crate::state::execution::snapshot_entropy`).
                    snapshot: record.snapshot_of(&executed_version),
                    // An event delivery is the BUFFERED delivery: nothing streams a queued
                    // event's answer anywhere, so the run answers under that quota.
                    streamed: false,
                    // Its answer is read whole once the run has ended, so nothing of it is
                    // handed over as it is written (`crate::state::live_answer`).
                    live: None,
                };
                record.queue_async_invocation(&version, &invocation.request_id, payload, now);
                invocation
            });
            drop(store);
            // The accepted invocation's execution is RUNNING from this instant, which is a
            // status the account's event bus is owed
            // (`crate::state::durable_events`): it is recorded BEFORE the delivery is
            // handed over, so the move into `RUNNING` is published as its own event rather
            // than being overtaken by the terminal status the run settles on. An invocation
            // that started no execution moved no status, so it owes the bus nothing.
            if started.execution_name.is_some() {
                crate::state::durable_events::publish(&*self.engine, ctx.callback());
            }
            // The de-duplicated repeat is the SAME invocation answered again rather than a
            // second one, so it is not counted a second time either.
            if let Some(invocation) = delivered {
                crate::state::publish_invocation(&*self.engine, &metered);
                // It is also one asynchronous event ACCEPTED onto the invocation queue,
                // metered as one `AsyncEventsReceived` datapoint
                // (`crate::state::metrics`).
                crate::state::publish_async_event_received(&*self.engine, &metered);
                // The run this delivery makes is the durable execution's own run, when the
                // start above registered one, so the execution it names is settled on what
                // that run comes to (`crate::state::durable_run`).
                crate::state::async_invocation::deliver(
                    &state,
                    invocation,
                    started.execution_name.clone(),
                );
            }
            return Ok(InvokeOutput {
                status_code: ACCEPTED_STATUS,
                payload: Some(Vec::new()),
                durable_execution_arn: started.durable_execution_arn,
                ..InvokeOutput::default()
            });
        }

        // A synchronous invocation the guardrail stopped is the modelled 400: Lambda
        // "stopped your function's invocation", so there is no run to report on and the
        // client is told the loop was detected. This is decided before the run is
        // attempted at all, and only for an invocation the function's own configuration
        // says must be stopped.
        if stopped {
            drop(store);
            crate::state::publish_recursive_invocation_dropped(&*self.engine, &function_name);
            return Err(InvokeErrorModeled::RecursiveInvocationException(
                RecursiveInvocationException {
                    r#type: None,
                    message: Some(crate::state::RECURSIVE_INVOCATION_MESSAGE.to_string()),
                },
            )
            .into());
        }

        // Everything the RUN needs is copied out of the record first, because the run
        // happens with no store guard held: one caller's handler cannot stall another
        // caller's request.
        // The package the run reads is the one of the version this invocation resolved to,
        // so a weighted alias runs the code of the version it reports — and, inside a code
        // update's window, the deployment that is STILL SERVING rather than the one being
        // applied (`crate::state::FunctionRecord::serving_code_of`).
        let zip_bytes = record
            .serving_code_of(&executed_version)
            .zip_bytes
            .clone();
        // The SnapStart SNAPSHOT of that version, where one was taken: the execution
        // environment this invocation runs in is RESTORED from it rather than initialized from
        // the package (`crate::state::execution::snapshot_entropy`).
        let snap_start_snapshot = record.snapshot_of(&executed_version);
        // ... and the revision that deployment was made at, which is what says which
        // execution environments may serve this invocation
        // (`crate::state::FunctionRecord::serving_revision_of`).
        let code_revision =
            record.serving_revision_of(&executed_version, &resolved_config.revision_id);
        // The interfaces Lambda stood up for the function's `VpcConfig`, which ATTACH the run
        // to a VPC (`crate::state::vpc_interfaces`): copied out with the rest, because the run
        // happens with no store guard held.
        let vpc_network_interface_ids = record.vpc_network_interface_ids.clone();
        let kms_key_arn = resolved_config.kms_key_arn.clone();
        drop(store);
        // Lambda ADMITS the invocation to the function only while the function's own
        // concurrency pool has room for it — "Lambda returns TooManyRequestsException if
        // running the function would cause you to exceed a concurrency limit at either the
        // account level […] or function level" — so the slot is claimed before the run and
        // held until this invocation is done, whatever it comes to
        // (`crate::state::execution_slot`). The admission also decides which kind of
        // execution environment serves it, which the run reports to the handler.
        // A request the pool had no room for is answered the modelled 429 and metered as
        // one request the service throttled, which is what a client reads to learn that its
        // calls are arriving faster than the function's concurrency allows
        // (`crate::state::metrics`).
        let admitted = match crate::state::admit_invocation(&state, &function_name, &version, now)
        {
            Ok(admitted) => admitted,
            Err(refused) => {
                crate::state::publish_throttle(&*self.engine, &metered);
                return Err(throttled(refused));
            }
        };
        // Admitting the invocation RAISED the function's concurrency, and that quantity is a
        // gauge a client reads the peak of: the reading it was taken to is published here, so
        // the peak of a window is the concurrency the function really reached in it however
        // short the executions were (`crate::state::concurrency_metering`).
        crate::state::publish_function_concurrency(
            &*self.engine,
            &function_name,
            admitted.concurrent_executions,
            now,
        );
        // The admission also decided which kind of execution environment serves this
        // invocation, and an invocation of a qualifier with provisioned concurrency is metered
        // on the provisioned-concurrency family for it: the side of the split that served it,
        // and how much of the allocation that left in use (`crate::state::metrics`).
        crate::state::publish_provisioned_concurrency(
            &*self.engine,
            &metered,
            &admitted.provisioned,
        );
        let invocation = crate::state::Invocation {
            function_name: function_name.clone(),
            executed_version: executed_version.clone(),
            invoked_function_arn: invoked_arn.clone(),
            region: region.clone(),
            runtime: resolved_config.runtime.clone(),
            handler: resolved_config.handler.clone(),
            code_revision,
            variables: resolved_config.environment.clone().unwrap_or_default(),
            memory_size: resolved_config.memory_size,
            ephemeral_storage_mb: resolved_config.ephemeral_storage_mb,
            timeout: resolved_config.timeout,
            architecture: resolved_config
                .architectures
                .first()
                .cloned()
                .unwrap_or_default(),
            zip_bytes,
            layer_zips: crate::state::layer_archives(&resolved_config.layers),
            layer_arns: crate::state::layer_version_arns(&resolved_config.layers),
            payload,
            client_context: client_context.clone(),
            tenant_id: input.tenant_id.clone(),
            // The Amazon Cognito identity this call was signed by, which the run reports to
            // the handler as `context.identity`.
            cognito_identity: cognito_identity.clone(),
            // The invocation this call runs is the one its answer names: the id the run
            // reports as `context.aws_request_id`, writes into its `START`/`END`/`REPORT`
            // lines and carries in the error document of a handler that raised (see
            // `crate::service::request_id_header`).
            request_id: crate::service::request_id_header::starting_invocation_named_by(
                caller_request_id.as_deref(),
            ),
            // The X-Ray trace context this invocation runs with, which the run reports to
            // the handler in `_X_AMZN_TRACE_ID`: the chain this caller named, continued or
            // started under the rule the function's `TracingConfig` mode gives, linking back
            // to the chains of the records it was handed
            // (`crate::state::execution::trace_context`). It is the very context the
            // guardrail counted this hop against above, so the chain the handler's own
            // invocations carry onward is the one this hop's depth was read off.
            trace: Some(invocation_trace.clone().linking_to(supplied_links.clone())),
            initialization_type: admitted.initialization_type,
            // The AWS SDK this runtime supplies the handler reaches the rest of this
            // emulator through the callback the framework handed THIS request, signing
            // every call the handler makes as the session of the function's own execution
            // role (`crate::state::execution_role_session`).
            aws: crate::state::function_sdk_access_in_vpc(
                &*self.engine,
                ctx,
                &region,
                &resolved_config.role,
                &function_name,
                &vpc_network_interface_ids,
            ),
            // Whether that seam has any credential of the role to sign with at all: Lambda
            // assumes the function's execution role to run it and to vend the credentials the
            // handler's own SDK uses, so an invocation whose function names a role this
            // account's IAM held and holds no longer runs in an execution environment that
            // either presents the credential it was already vended — and has every call it makes
            // refused — or has none and cannot be built
            // (`crate::state::withdrawn_execution_role`). Read HERE, where the invocation is
            // assembled, so the role is resolved at the instant of the invocation rather than at
            // the write that named it.
            execution_role_withdrawn: crate::state::execution_role_vends_no_credential(
                &*self.engine,
                &resolved_config.role,
                &function_name,
            ),
            // The FILE SYSTEMS the run mounts: each Amazon EFS access point the function's
            // `FileSystemConfigs` name, resolved to the access point's own root directory and
            // the files behind it (`crate::state::file_system_mounts`).
            file_systems: crate::state::mounted_file_systems(
                &*self.engine,
                &region,
                &resolved_config,
                now,
            ),
            // Where the run's log is delivered, and what the function's execution role may
            // do there (`crate::state::execution::log_delivery`).
            logs: Some(crate::state::log_target(
                &*self.engine,
                &region,
                &resolved_config,
            )),
            // What this invocation is metered by once it has run: the time the run took and
            // the failure it came to (`crate::state::metrics`).
            metrics: Some(crate::state::InvocationMetrics::new(
                &*self.engine,
                &metered,
            )),
            // Whether the execution environment this invocation runs in is RESTORED FROM A
            // SNAPSHOT, which is what gives it a restore phase at all
            // (`crate::state::restores_from_a_snapshot`).
            restored_from_a_snapshot: crate::state::restores_from_a_snapshot(
                resolved_config.snap_start_apply_on.as_deref(),
                &executed_version,
            ),
            // ... and the SNAPSHOT it is restored from, which is the one taken of the version
            // this invocation resolved to (`crate::state::execution::snapshot_entropy`).
            snapshot: snap_start_snapshot,
            // `Invoke` IS the buffered delivery — "BUFFERED … Invocation results are
            // available when the payload is complete" (`InvokeMode`) — so the run answers
            // under that quota and not the response-streaming one.
            streamed: false,
            // Its answer is read whole once the run has ended, so nothing of it is handed
            // over as it is written (`crate::state::live_answer`).
            live: None,
        };
            (invocation, admitted.slot, function_name, metered, kms_key_arn)
        };
        // The slot this invocation holds, released when it goes out of scope — which is when
        // this invocation is answered, however it ends. "Keep the connection open until the
        // function returns a response or times out": this caller's own call is what the
        // execution's span is spent inside, so the answer is where its capacity goes back
        // (`crate::state::execution_slot`). The run of a DURABLE execution outlives this call,
        // so the slot travels onto the task that makes it and is released when the RUN ends
        // rather than when the connection does.
        let mut slot = Some(slot);
        let executed_version = invocation.executed_version.clone();
        // The invocation is admitted to the function at this point, so it is metered before
        // the run is attempted: the datapoint counts this invocation request, and reports
        // nothing about what the execution produced.
        crate::state::publish_invocation(&*self.engine, &metered);

        // A function whose environment variables are encrypted with a customer managed key
        // is only invoked while that key can decrypt them: the invocation begins with that
        // decrypt, and each way it can fail is one of the KMS failures this operation binds
        // at 502 (`crate::state::execution::environment_key`). Nothing has run at this
        // point, and nothing will if the key cannot be used.
        if let Some(fault) = crate::state::environment_key_fault(
            ctx.callback(),
            &invocation.region,
            kms_key_arn.as_deref(),
            &invocation.variables,
        )
        .await
        {
            return Err(environment_key_refusal(fault));
        }

        // An invocation of a DURABLE function starts a durable execution whatever the
        // invocation type is: `DurableExecutionArn` is "The ARN of the durable execution
        // that was started. This is returned when invoking a durable function", which is
        // the handle every durable-execution operation addresses, so a client that invokes
        // one synchronously has it too.
        //
        // It is started HERE, once this invocation is admitted and its environment key has
        // answered and before the run begins: an invocation Lambda refuses runs nothing, so
        // it registers no execution for something that will never run — and the execution
        // this one does register is settled below on what its run comes to.
        let started_durable = {
            let mut store = state.lock();
            let started = match store.functions.get_mut(&function_name) {
                // A function deleted while this invocation was being admitted holds nothing
                // to register an execution on.
                None => StartedDurableExecution::default(),
                Some(record) => start_durable_execution(
                    record,
                    input.durable_execution_name.as_deref(),
                    &executed_version,
                    &invocation.payload,
                    // The execution keeps the tenant this invocation named and the X-Ray chain
                    // it runs under, which is the context the run itself reports in
                    // `_X_AMZN_TRACE_ID` (`crate::state::execution::trace_context`).
                    &crate::state::DurableExecutionStartContext {
                        tenant_id: input.tenant_id.as_deref(),
                        trace_header: invocation
                            .trace
                            .as_ref()
                            .map(|trace| trace.header.as_str()),
                        // "Keep the connection open until the function returns a response":
                        // this invocation is answered the OUTCOME of the execution it names, so
                        // a name the function already holds carrying other work than that
                        // execution was started with cannot be answered at all
                        // (`crate::state::FunctionRecord::start_durable_execution_for_tenant`).
                        awaits_the_outcome: true,
                    },
                    now,
                )?,
            };
            // An execution a CHAINED INVOCATION of another execution started is NAMED on that
            // invocation's own `ChainedInvokeStarted` event, here — where the execution is
            // registered, and before its handler runs — so a client reading the invoking
            // execution's history while this child still runs can address this child
            // (`crate::state::durable_steps::name_chained_child`). A start no chained
            // invocation reserved names nothing.
            if let (Some(name), Some(arn)) = (
                started.execution_name.as_deref(),
                started.durable_execution_arn.as_deref(),
            ) {
                crate::state::durable_steps::name_chained_child(
                    &mut store,
                    &function_name,
                    name,
                    arn,
                );
            }
            started
        };
        if started_durable.deduplicated {
            // "If you invoke a durable function using a name that already exists with the
            // same payload, Lambda returns the existing execution instead of creating a
            // duplicate": the repeat is the SAME invocation answered again, so the handler
            // does not run a second time and the answer is what the execution it names
            // already came to — the result it returned, or the error it failed with under
            // the `FunctionError` signal that failure carries.
            let (payload, function_error) = deduplicated_answer(
                &state,
                &function_name,
                input.durable_execution_name.as_deref(),
                input.tenant_id.as_deref(),
            );
            return Ok(InvokeOutput {
                status_code: REQUEST_RESPONSE_STATUS,
                executed_version: Some(executed_version),
                function_error,
                payload: Some(payload),
                durable_execution_arn: started_durable.durable_execution_arn,
                log_result: None,
            });
        }

        // The run of a durable execution is handed the execution it is the run OF: the event
        // carries the execution's ARN and its current checkpoint token, because every durable
        // operation the handler makes addresses that execution and presents that token, and
        // neither value is derivable inside the function — the execution is registered by the
        // invocation that started it (`crate::state::durable_run::durable_handler_event`,
        // which also states what of the caller's own payload is kept).
        let invocation = match (
            started_durable.durable_execution_arn.as_deref(),
            started_durable.checkpoint_token.as_deref(),
        ) {
            (Some(arn), Some(token)) => crate::state::Invocation {
                payload: crate::state::durable_run::durable_handler_event(
                    &invocation.payload,
                    arn,
                    token,
                    &started_durable.initial_execution_state,
                ),
                ..invocation
            },
            _ => invocation,
        };

        // "RequestResponse (default) – Invoke the function synchronously. Keep the
        // connection open until the function returns a response or times out. The API
        // response includes the function response and additional data." So the handler is
        // RUN, and what it produced is the answer: its value as the payload, or — "An
        // unhandled error is still HTTP 200" — the error document and the `FunctionError`
        // signal for an exception it raised. "The status code in the API response doesn't
        // reflect function errors."
        //
        // The execution this invocation registered is RUNNING from the instant it was
        // registered, so that status is recorded before the run begins: the account's event
        // bus is owed one event per status the execution MOVES INTO
        // (`crate::state::durable_events`), and a run that settles the execution in this
        // same call would otherwise leave the move into `RUNNING` unreported.
        if started_durable.execution_name.is_some() {
            crate::state::durable_events::publish(&*self.engine, ctx.callback());
        }
        // The run the durable execution this invocation started IS: the steps it takes are
        // checkpointed onto that execution's history as it takes them
        // (`crate::state::durable_steps`), which is how the durable-execution SDK this
        // runtime ships records what the handler did.
        //
        // THIS invocation, whose own end the execution's history records — when the handler
        // suspends on work outside the execution, and when the run it is settles that
        // execution (`crate::state::durable_callbacks::record_invocation_completed`).
        let running = crate::state::RunningInvocation {
            request_id: invocation.request_id.clone(),
            started: ::std::time::SystemTime::now(),
        };
        let journal = started_durable.execution_name.as_ref().map(|name| {
            crate::state::DurableStepJournal::new(&state, &function_name, name)
                .of_invocation(running.clone())
        });
        // The run was the durable execution's own, so the execution ends in the status this
        // invocation came to: a caller polling the handle it was answered sees a terminal
        // status rather than `RUNNING` for ever (`crate::state::durable_run`).
        //
        // A durable execution OUTLIVES the call that started it — it is the handle "for tracking
        // the execution", which every durable-execution operation addresses and which a client
        // reads long after this response — so the run and the settling it owes do not belong to
        // this REQUEST: they happen on a task of their own, and this call awaits the answer from
        // it. A caller that goes away (a timed-out client, a dropped connection) therefore leaves
        // the execution settled on what its run came to rather than parked `RUNNING` with nothing
        // left to end it.
        //
        // The task adds no unbounded work: this invocation has already been ADMITTED into the
        // function's concurrency slot above, and what the task does is the one run that admission
        // allows — bounded by its own span, its memory claim and this host's ceiling on a run
        // (`crate::state::execution::run_invocation`), which is also what ends it if nobody is
        // waiting for its answer any more.
        let (invoked, settled) = match started_durable.execution_name.clone() {
            Some(name) => {
                let settling = ::engine::ServiceState::clone(&state);
                let settling_function = function_name.clone();
                let settling_invocation = running.clone();
                // The slot follows the RUN: an execution that outlives this call holds the
                // function's capacity for as long as its run does, so a caller that goes away
                // does not hand that capacity back while the handler is still running
                // (`crate::state::execution_slot::hold_for_the_rest_of_the_execution`).
                let held = slot.take();
                let run = ::tokio::spawn(async move {
                    let _slot = held;
                    let invoked = crate::state::run_invocation(invocation, journal).await;
                    let settled = crate::state::durable_run::settle_of_invocation(
                        &settling,
                        &settling_function,
                        &name,
                        &crate::state::durable_run::run_outcome(&invoked),
                        Some(&settling_invocation),
                    );
                    (invoked, settled)
                });
                let (invoked, settled) = run.await.unwrap_or_else(|error| {
                    (
                        Err(crate::state::Unrunnable::Internal(format!(
                            "the run of this durable execution could not be awaited: {error}"
                        ))),
                        None,
                    )
                });
                // Both statuses the execution moved into during this call — `RUNNING` and the
                // one its run settled on — are recorded here, and the clock this store runs
                // publishes each as its own event off this response path. The clock armed when
                // the execution was registered is what publishes the terminal one for a caller
                // that has gone away: it stands down only once no execution is still in flight
                // and nothing is left unpublished (`crate::state::durable_events`).
                crate::state::durable_events::publish(&*self.engine, ctx.callback());
                (invoked, settled)
            }
            None => (
                crate::state::run_invocation(invocation, journal).await,
                None,
            ),
        };
        let invoked = invoked.map_err(unrunnable)?;
        // What a SYNCHRONOUS invocation answers is what the execution it started came to, and
        // an execution ended by its own `ExecutionTimeout` — "this timeout applies to the
        // entire durable execution, not individual function invocations" — came to that
        // timeout rather than to anything the handler or its sandbox reported. "An unhandled
        // error is still HTTP 200", so it is answered as the unhandled failure it is, carrying
        // the execution's own error document.
        let timed_out = settled
            .filter(|(status, _)| status == crate::state::EXECUTION_STATUS_TIMED_OUT)
            .and_then(|(_, error)| error);
        if let Some(error) = timed_out {
            return Ok(InvokeOutput {
                status_code: REQUEST_RESPONSE_STATUS,
                executed_version: Some(executed_version),
                function_error: Some(
                    crate::state::execution::FUNCTION_ERROR_UNHANDLED.to_string(),
                ),
                log_result: match log_type.as_deref() {
                    Some(LOG_TYPE_TAIL) => Some(invoked.log_tail()),
                    _ => None,
                },
                payload: Some(crate::state::durable_run::error_document(&error)),
                durable_execution_arn: started_durable.durable_execution_arn,
            });
        }
        // …and the answer of a run that IS a durable execution's own is the RESULT that execution
        // came to and never the envelope its handler reported it in: a durable handler answers
        // the durable runtime with the envelope naming the execution's outcome and the result it
        // carries (`crate::state::durable_run::response_envelope`, which is also what the
        // execution is settled on), so the invoker reads that result — or, for an outcome the
        // envelope reports as FAILED, that failure's own error document under the
        // `FunctionError` signal, because "an unhandled error is still HTTP 200".
        let answered = started_durable
            .execution_name
            .as_ref()
            .and_then(|_| crate::state::durable_run::response_envelope(&invoked.payload));
        if let Some(answered) = answered {
            return Ok(InvokeOutput {
                status_code: REQUEST_RESPONSE_STATUS,
                executed_version: Some(executed_version),
                function_error: answered
                    .failed()
                    .then(|| crate::state::execution::FUNCTION_ERROR_UNHANDLED.to_string()),
                log_result: match log_type.as_deref() {
                    Some(LOG_TYPE_TAIL) => Some(invoked.log_tail()),
                    _ => None,
                },
                payload: Some(answered.answered_payload()),
                durable_execution_arn: started_durable.durable_execution_arn,
            });
        }
        Ok(InvokeOutput {
            status_code: REQUEST_RESPONSE_STATUS,
            executed_version: Some(executed_version),
            function_error: invoked.function_error.clone(),
            // "Set to Tail to include the execution log in the response. Applies to
            // synchronously invoked functions only."
            log_result: match log_type.as_deref() {
                Some(LOG_TYPE_TAIL) => Some(invoked.log_tail()),
                _ => None,
            },
            payload: Some(invoked.payload),
            durable_execution_arn: started_durable.durable_execution_arn,
        })
    }
}

/// What a DE-DUPLICATED repeat answers: what the execution it names already came to.
///
/// "Lambda returns the existing execution instead of creating a duplicate", so the repeat is
/// not a second run and invents no answer of its own — it reports the `Result` the execution
/// returned, or, for one that FAILED, the error it holds as the two members every runtime's
/// error document carries, under the `FunctionError` signal a failed invocation reports. An
/// execution that has reached neither — one still running, started by an asynchronous
/// invocation — has produced no answer yet, so there is none to report.
///
/// The execution is the one the NAME addresses within the function, whoever started it: a
/// durable execution name "must be unique within the function", so the handle a repeat is
/// answered is that one execution's
/// ([`crate::state::FunctionRecord::start_durable_execution_for_tenant`]).
///
/// What it came to is the answer of the TENANT whose work it is: `tenant_id` is the `TenantId`
/// the repeat carried, and a repeat from another tenant is answered the handle and nothing of
/// the data that tenant's work produced — the recorded behaviour of a cross-tenant repeat is an
/// asynchronous one, whose answer "only includes a status code" and carries no payload at all,
/// so nothing here renders one tenant's result for another.
fn deduplicated_answer(
    state: &::engine::ServiceState<crate::state::ComAmazonawsLambdaAwsgirapiserviceState>,
    function: &str,
    name: Option<&str>,
    tenant_id: Option<&str>,
) -> (Vec<u8>, Option<String>) {
    let mut store = state.lock();
    let Some(execution) = name
        .and_then(|name| {
            store
                .functions
                .get_mut(function)
                .and_then(|record| record.durable_executions.get(name))
        })
        .filter(|execution| execution.tenant_id.as_deref() == tenant_id)
    else {
        return (Vec::new(), None);
    };
    if let Some(error) = execution.error.as_ref() {
        let mut document = ::serde_json::Map::new();
        if let Some(message) = error.error_message.as_ref() {
            document.insert(
                "errorMessage".to_string(),
                ::serde_json::Value::String(message.clone()),
            );
        }
        if let Some(error_type) = error.error_type.as_ref() {
            document.insert(
                "errorType".to_string(),
                ::serde_json::Value::String(error_type.clone()),
            );
        }
        return (
            ::serde_json::Value::Object(document).to_string().into_bytes(),
            Some(crate::state::FUNCTION_ERROR_UNHANDLED.to_string()),
        );
    }
    (
        execution
            .result
            .clone()
            .unwrap_or_default()
            .into_bytes(),
        None,
    )
}

/// How a key that cannot decrypt a function's environment variables is answered: the
/// modelled 502 for the fault the key service reported.
fn environment_key_refusal(fault: crate::state::EnvironmentKeyFault) -> InvokeError {
    match fault {
        crate::state::EnvironmentKeyFault::Disabled(message) => {
            InvokeErrorModeled::KMSDisabledException(KMSDisabledException {
                r#type: None,
                message: Some(message),
            })
        }
        crate::state::EnvironmentKeyFault::InvalidState(message) => {
            InvokeErrorModeled::KMSInvalidStateException(KMSInvalidStateException {
                r#type: None,
                message: Some(message),
            })
        }
        crate::state::EnvironmentKeyFault::NotFound(message) => {
            InvokeErrorModeled::KMSNotFoundException(KMSNotFoundException {
                r#type: None,
                message: Some(message),
            })
        }
        crate::state::EnvironmentKeyFault::AccessDenied(message) => {
            InvokeErrorModeled::KMSAccessDeniedException(KMSAccessDeniedException {
                r#type: None,
                message: Some(message),
            })
        }
    }
    .into()
}

/// How an invocation the function's concurrency pool had no room for is answered: the
/// modelled 429, naming the limit that was reached.
///
/// "Lambda returns `TooManyRequestsException` if running the function would cause you to
/// exceed a concurrency limit at either the account level
/// (`ConcurrentInvocationLimitExceeded`) or function level
/// (`ReservedFunctionConcurrentInvocationLimitExceeded`)": the `Reason` is the one the
/// admission decided (`crate::state::execution_slot`), so a client can tell which pool it
/// has to wait for.
fn throttled(refused: crate::state::Throttled) -> InvokeError {
    InvokeErrorModeled::TooManyRequestsException(TooManyRequestsException {
        r#type: None,
        message: Some(refused.message),
        reason: Some(refused.reason.to_string()),
        retry_after_seconds: None,
    })
    .into()
}

/// How an invocation that ran NOTHING is answered: one modelled failure per reason, so a
/// client is never told a function ran when none did.
fn unrunnable(why: crate::state::Unrunnable) -> InvokeError {
    match why {
        // "The runtime or runtime version specified is not supported" — this emulator
        // embeds an interpreter for the Python runtimes and an engine for the node ones,
        // and for no other, and a container image is a package it cannot run at all.
        crate::state::Unrunnable::NoEngine { runtime } => {
            InvokeErrorModeled::InvalidRuntimeException(InvalidRuntimeException {
                r#type: None,
                message: Some(format!(
                    "The runtime {runtime} is not supported by this emulator, which runs the \
                     Python and node runtimes."
                )),
            })
            .into()
        }
        crate::state::Unrunnable::NoHandler => {
            InvokeErrorModeled::InvalidParameterValueException(InvalidParameterValueException {
                r#type: None,
                message: Some(
                    "The function configuration names no Handler to run.".to_string(),
                ),
            })
            .into()
        }
        // "Lambda could not unzip the deployment package": the bytes this emulator holds
        // for the package are not a package it can read.
        crate::state::Unrunnable::PackageUnreadable(why) => {
            InvokeErrorModeled::InvalidZipFileException(InvalidZipFileException {
                r#type: None,
                message: Some(format!("The deployment package could not be read: {why}")),
            })
            .into()
        }
        // Lambda had no credential of the role the function names to run it with — this
        // account's IAM held a role at that ARN and holds it no longer, and no execution
        // environment of this function holds a session of it — so there was no execution
        // environment to build and nothing of the function ran
        // (`crate::state::withdrawn_execution_role`). The model declares no authorization error
        // for this operation, so it is the AWS COMMON refusal: HTTP 403 with the error code
        // `AccessDeniedException`, carrying the sentence this service words for a role it
        // cannot assume — fixed text, because the condition is the function's own and the
        // request names no part of it.
        crate::state::Unrunnable::ExecutionRoleUnassumable => {
            crate::scaffolded::AccessDeniedException::new(
                crate::state::ROLE_NOT_ASSUMABLE_MESSAGE.to_string(),
            )
            .into()
        }
        // "The Lambda function couldn't mount the configured file system due to a permission
        // or configuration issue": the function's execution role is not granted the call a
        // client mounts an Amazon EFS file system with, so the execution environment this
        // invocation would have run in could not be built at all
        // (`crate::state::file_system_mounts`).
        crate::state::Unrunnable::FileSystemUnmountable { access_point_arn } => {
            InvokeErrorModeled::EFSMountFailureException(EFSMountFailureException {
                r#type: None,
                message: Some(crate::state::mount_failure_message(&access_point_arn)),
            })
            .into()
        }
        // "The request throughput limit was exceeded": the capacity that was full is the
        // host's pool of run slots, which stands in for the account's concurrent executions,
        // so the throttle names that limit the way the operation documents it.
        crate::state::Unrunnable::Overloaded(message) => {
            InvokeErrorModeled::TooManyRequestsException(TooManyRequestsException {
                r#type: None,
                message: Some(message),
                reason: Some(crate::state::ACCOUNT_CONCURRENCY_REASON.to_string()),
                retry_after_seconds: None,
            })
            .into()
        }
        // The SnapStart snapshot of the published version could not be RESTORED into an
        // execution environment, so the handler was never called: each of the two ways a
        // restore fails is the modelled failure `Invoke` declares for it
        // (`crate::state::execution::SnapStartFailure`), and the sentence is the one AWS words
        // for that failure — fixed text, because the condition is the version's and the request
        // names no part of it.
        crate::state::Unrunnable::SnapStartUnrestorable(failure) => match failure {
            crate::state::execution::SnapStartFailure::HookRaised => {
                InvokeErrorModeled::SnapStartException(SnapStartException {
                    r#type: None,
                    message: Some(crate::state::SNAP_START_HOOK_FAILURE_MESSAGE.to_string()),
                })
                .into()
            }
            crate::state::execution::SnapStartFailure::TimedOut => {
                InvokeErrorModeled::SnapStartTimeoutException(SnapStartTimeoutException {
                    r#type: None,
                    message: Some(crate::state::SNAP_START_RESTORE_TIMEOUT_MESSAGE.to_string()),
                })
                .into()
            }
        },
        crate::state::Unrunnable::Internal(message) => {
            InvokeErrorModeled::ServiceException(ServiceException {
                r#type: None,
                message: Some(message),
            })
            .into()
        }
    }
}

/// Start the durable execution an accepted invocation of `record` starts, reporting the
/// ARN to answer for it and whether the invocation was de-duplicated onto one already
/// started.
///
/// An invocation starts one only when it is an invocation of a DURABLE function: one whose
/// resolved configuration carries a `DurableConfig`, which is "Configuration settings for
/// durable functions". Every other invocation starts none, whatever it names — a
/// `DurableExecutionName` names the execution a durable invocation starts and makes no
/// invocation durable, so a function that is not durable RUNS every invocation it is sent and
/// answers no `DurableExecutionArn` for any of them, however often one name is reused.
///
/// The name is the one the request named, or a generated one: "If not specified, Lambda
/// generates a unique identifier automatically." A name the function already holds never
/// starts a second execution — the one already started answers the repeat — and a SYNCHRONOUS
/// start, which is answered that execution's outcome, carrying another payload than the held
/// execution was started with is the modelled `DurableExecutionAlreadyStartedException`.
/// `context` carries what else the
/// starting invocation contributes to the execution: the `TenantId` it named, which is the
/// tenant whose work the execution is, the X-Ray tracing header it runs under, which the
/// execution keeps and `GetDurableExecution` reports, and whether this invocation waits for the
/// execution's outcome (see
/// [`crate::state::FunctionRecord::start_durable_execution_for_tenant`]).
///
/// `executed_version` is the version THIS invocation resolved to and runs on — a version
/// number or `$LATEST`, never the qualifier the call named, since the modelled
/// `DurableExecutionArn` pattern admits no alias name there. It is the version the execution
/// is registered and read under, and the version whose configuration says whether the
/// function is durable at all: an invocation of an alias that splits its invocations between
/// two versions resolves per invocation (`crate::state::alias_routing`), so the execution it
/// starts belongs to the version its run actually happened on rather than to whichever
/// version the alias names.
fn start_durable_execution(
    record: &mut crate::state::FunctionRecord,
    requested_name: Option<&str>,
    executed_version: &str,
    payload: &[u8],
    context: &crate::state::DurableExecutionStartContext<'_>,
    now: ::std::time::SystemTime,
) -> Result<StartedDurableExecution, InvokeError> {
    let durable = record
        .config_of(executed_version)
        .is_some_and(|config| config.durable_config.is_some());
    if !durable {
        return Ok(StartedDurableExecution::default());
    }
    let name = requested_name
        .map(str::to_string)
        .unwrap_or_else(crate::state::mint_durable_execution_name);
    match record.start_durable_execution_for_tenant(&name, executed_version, payload, context, now)
    {
        crate::state::DurableExecutionStart::Started(arn) => Ok(StartedDurableExecution {
            durable_execution_arn: Some(arn),
            // The token the execution was minted with, read off the record that holds it: it
            // is the one a checkpoint of this run has to present
            // (`crate::state::DurableExecutionRecord::current_checkpoint_token`), and the run
            // is handed it in its event.
            checkpoint_token: record
                .durable_executions
                .get(&name)
                .and_then(|execution| execution.current_checkpoint_token())
                .map(str::to_string),
            // …and so is the state the run begins from, read off that same record
            // (`crate::state::durable_run::initial_execution_state`).
            initial_execution_state: record
                .durable_executions
                .get(&name)
                .map(crate::state::durable_run::initial_execution_state)
                .unwrap_or_default(),
            execution_name: Some(name),
            deduplicated: false,
        }),
        // "If you invoke a durable function using a name that already exists with the
        // same payload, Lambda returns the existing execution instead of creating a
        // duplicate."
        crate::state::DurableExecutionStart::AlreadyStarted(arn) => {
            Ok(StartedDurableExecution {
                durable_execution_arn: Some(arn),
                // No run follows a de-duplicated repeat, so there is no execution for one
                // to settle: the execution already started is the running one.
                execution_name: None,
                checkpoint_token: None,
                initial_execution_state: ::serde_json::Value::default(),
                deduplicated: true,
            })
        }
        crate::state::DurableExecutionStart::NameAlreadyStarted(existing) => Err(
            InvokeErrorModeled::DurableExecutionAlreadyStartedException(
                DurableExecutionAlreadyStartedException {
                    r#type: None,
                    // How this refusal is worded: the fixed sentence, then the execution
                    // ALREADY STARTED under the name the request asked for — which is how a
                    // client recovers the in-flight execution from the refusal, since the
                    // ARN is the handle every read of a durable execution is addressed by.
                    message: Some(format!("{ALREADY_STARTED_PREFIX}{existing}")),
                },
            )
            .into(),
        ),
        crate::state::DurableExecutionStart::LimitExceeded => {
            Err(InvokeErrorModeled::ServiceQuotaExceededException(
                ServiceQuotaExceededException {
                    r#type: None,
                    message: Some(format!(
                        "Durable execution limit exceeded: this function already holds the \
                         maximum of {} durable executions.",
                        crate::state::MAX_DURABLE_EXECUTIONS
                    )),
                },
            )
            .into())
        }
    }
}

/// What an accepted invocation's durable execution came to: the ARN to report for it, if
/// the invocation started one at all, and whether the invocation was DE-DUPLICATED onto an
/// execution already started rather than starting one.
#[derive(Default)]
struct StartedDurableExecution {
    /// The `DurableExecutionArn` to answer, absent when the invocation starts no durable
    /// execution.
    durable_execution_arn: Option<String>,
    /// The NAME of the execution this invocation started, which is the one the run that
    /// follows settles; absent when the invocation started none of its own.
    execution_name: Option<String>,
    /// The execution's CURRENT checkpoint token, which the run is handed beside the ARN so the
    /// handler can checkpoint the execution it is the run of
    /// ([`crate::state::durable_run::durable_handler_event`]); absent when this invocation
    /// started no execution, and for a repeat that runs nothing.
    checkpoint_token: Option<String>,
    /// The execution STATE the run begins from, which travels in the same event
    /// ([`crate::state::durable_run::initial_execution_state`]); the JSON `null` of
    /// `Value::default()` where this invocation started no execution.
    initial_execution_state: ::serde_json::Value,
    /// Whether this invocation named an execution the function already held, carrying the
    /// same payload — the repeat the model answers with "the existing execution instead of
    /// creating a duplicate", which therefore performs nothing a second time.
    deduplicated: bool,
}

/// How a start under a `DurableExecutionName` the function already holds is worded: the
/// fixed sentence AWS refuses one with, followed by the execution already started under
/// that name.
///
/// Every word of it is fixed; the only variable part is the `DurableExecutionArn` that
/// follows, which is read off the execution the function holds rather than from the request
/// ([`start_durable_execution`]).
const ALREADY_STARTED_PREFIX: &str = "Execution already started: ";

/// `InvocationType` values, from the model's `InvocationType` enum
/// (`Event | RequestResponse | DryRun`).
const INVOCATION_TYPE_REQUEST_RESPONSE: &str = "RequestResponse";
/// See [`INVOCATION_TYPE_REQUEST_RESPONSE`].
const INVOCATION_TYPE_EVENT: &str = "Event";
/// See [`INVOCATION_TYPE_REQUEST_RESPONSE`].
const INVOCATION_TYPE_DRY_RUN: &str = "DryRun";

/// The `StatusCode` a `DryRun` invocation answers with, which the model's own
/// `StatusCode` documentation states: "For the DryRun invocation type, the status code
/// is 204."
const DRY_RUN_STATUS: i32 = 204;

/// The `StatusCode` an accepted `Event` invocation answers with, which the model's own
/// `StatusCode` documentation states: "For the Event invocation type, this status code
/// is 202."
const ACCEPTED_STATUS: i32 = 202;

/// The `StatusCode` a `RequestResponse` invocation answers with, which the model's own
/// `StatusCode` documentation states: "For the RequestResponse invocation type, this
/// status code is 200."
const REQUEST_RESPONSE_STATUS: i32 = 200;

/// The `LogType` value that asks for the log tail, from the model's `LogType` enum
/// (`None | Tail`): "Set to Tail to include the execution log in the response."
const LOG_TYPE_TAIL: &str = "Tail";
