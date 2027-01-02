// SPDX-License-Identifier: CC0-1.0

//! Calling another emulated service IN-PROCESS: the four wires a resource provider reaches
//! an owning service's own handlers over, and how a refusal it answers is read.
//!
//! Every per-type arm of [`super`] creates, changes or deletes its resource by CALLING the
//! service that owns it, and what differs between them is only the wire that service
//! publishes: an awsJson document ([`call_json_rpc`]), an awsQuery form body
//! ([`call_query`]), a REST-JSON request ([`call_rest_json`]) or a REST-XML one
//! ([`call_rest_xml`]). Each of them ends at the one [`dispatch`] below, which signs the
//! request with the emulator's own credentials — the emulator verifies every request
//! signature, and the credential scope is also what routes the call — and serves it on a task
//! of its own.
//!
//! Reading what the called service ANSWERED lives here too, for the same reason: an awsQuery
//! or REST-XML answer is an XML document ([`xml_element`] and its siblings), and a refusal is
//! the code and the message that service worded ([`refusal_of`], which words the message as
//! that service's own SDK would raise it).
//!
//! Split out of [`super`] unchanged, so that file stays inside the length a change to this
//! repository may touch; the algorithm that makes the calls is still there.

use super::*;

/// The error codes that say NO service answered the call: no emulated service is registered
/// for the request, or more than one claims it, so the emulator's own router refused it before
/// any service saw it (`UnknownService` / `AmbiguousService`,
/// `vendor/smithy-server-runtime`'s own refusals).
///
/// Only the router's own two, deliberately: a code a service could itself answer a create with
/// says nothing about who answered it, and reading one of those as "nobody answered" would
/// drop an identifier that WAS in force. Neither of these is a modelled error of any service
/// — which is what [`super::issued_under_its_identity`] reads them for: a create no service
/// answered was issued to nobody.
pub(super) const UNANSWERED_CALL_CODES: [&str; 2] = [NO_SERVICE_REGISTERED, MORE_THAN_ONE_SERVICE];

/// The codes that router answers when it will not serve the request itself.
const NO_SERVICE_REGISTERED: &str = "UnknownService";
const MORE_THAN_ONE_SERVICE: &str = "AmbiguousService";

/// The code for a call no service of this emulator took, which is what a dispatch that answers
/// nothing is reported under.
const UNDISPATCHED_CALL: &str = "InternalFailure";

/// The code for a request this module could not even render, which is likewise no answer.
const UNBUILT_REQUEST: &str = "SerializationException";

/// Call one awsJson operation of another emulated service in-process and read its
/// answer document. `Err(refusal)` is the service's own refusal: its code, and the message
/// it worded.
///
/// `content_type` is the awsJson version that service's model declares
/// ([`AWS_JSON_1_0`] / [`AWS_JSON_1_1`]), which is what its answers are rendered in.
///
/// A 501 — the owning operation is still one of this emulator's stubs — is a refusal like
/// any other, so a resource of a type this emulator DOES provision is never passed off as
/// created when nothing created it; the type's own entry in [`owner_for`] is what decides
/// whether a create is attempted at all.
pub(crate) async fn call_json_rpc(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    content_type: &str,
    target: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    // BOXED, like the per-type arms that reach a service through another of this emulator's
    // own: the shared body below holds the request bytes, the header list and the answered
    // document, and this wrapper is awaited from inside the one future the whole deployment
    // walk is polled through ([`super::reconcile`]). Boxing it keeps that future's size — and
    // so the stack the walk needs — independent of this call's own locals.
    Box::pin(call_json_rpc_as(
        ctx,
        signing_name,
        region,
        content_type,
        target,
        None,
        None,
        request,
    ))
    .await
}

/// [`call_json_rpc`] made ON THE CALLER'S BEHALF: the call STATES the endpoint the caller whose
/// stack operation this is reached this emulator at, so a service that publishes a value which
/// depends on WHO is asking answers the one that caller is answered.
///
/// A few services publish an ADDRESS a client is then expected to dial as it stands — an ACME
/// directory handed to certbot, a data-plane endpoint a stock client is configured with — and
/// such an address is minted for the caller being answered: a caller that reached this emulator
/// is told an address of this emulator, and one that resolves AWS's own hostnames is told the
/// service's own published host
/// ([`::service_common::data_plane_addressing::reached_emulator_endpoint_of_parts`] is the one
/// reading of that question). A provisioning call is made from INSIDE the emulator, so the
/// address it reaches the owning service at names that service rather than the client — and the
/// value the stack then publishes for the resource would be one its own caller cannot dial,
/// different from what that caller's own read of the resource answers.
///
/// So the call is made the way a FORWARDING FRONT END makes one: the endpoint the client dialled
/// travels in the header such a front end states it in
/// ([`::service_common::data_plane_addressing::FORWARDED_HOST_HEADER`]), which is the field
/// those services already read for exactly this question. A caller that reached no endpoint of
/// this emulator states nothing, and the owning service answers its own published host, which is
/// again what that caller's own read would be answered.
///
/// Everything else is [`call_json_rpc`]'s — the same signing, the same routing, the same reading
/// of an answer.
pub(crate) async fn call_json_rpc_for_the_caller(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    content_type: &str,
    target: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    let reached =
        ::service_common::data_plane_addressing::reached_emulator_endpoint_of_parts(ctx.parts());
    // Boxed for the reason [`call_json_rpc`] records.
    Box::pin(call_json_rpc_as(
        ctx,
        signing_name,
        region,
        content_type,
        target,
        None,
        reached.as_deref(),
        request,
    ))
    .await
}

/// [`call_json_rpc`] for a caller that states WHICH operation of that service it is calling,
/// which is part of the diagnostic some SDKs word and what says which of the services sharing
/// one signing name was called ([`super::sdk_diagnostics::sdk_diagnostic`]).
///
/// An RPC target already ENDS with the operation's name, but reading it back off the target
/// would state one for every awsJson call this crate makes, including the services whose
/// recorded diagnostics carry none. So the operation is stated by the arm that knows it is
/// needed, exactly as [`call_rest_json_named`] states one on the REST wire.
pub(crate) async fn call_json_rpc_named(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    content_type: &str,
    target: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    // Boxed for the reason [`call_json_rpc`] records.
    Box::pin(call_json_rpc_as(
        ctx,
        signing_name,
        region,
        content_type,
        target,
        Some(operation),
        None,
        request,
    ))
    .await
}

/// The ONE body behind the three awsJson callers above, so the signing, the routing and the
/// reading of an answer cannot differ between a call that names its operation, one that states
/// the endpoint its caller reached, and one that does neither.
#[allow(clippy::too_many_arguments)]
async fn call_json_rpc_as(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    content_type: &str,
    target: &str,
    operation: Option<&str>,
    forwarded_endpoint: Option<&str>,
    request: &Value,
) -> Result<Value, Refusal> {
    // The call is made under the stack's service role, so what that role is DENIED is not
    // made at all: the operation an awsJson request invokes is the part of its `X-Amz-Target`
    // after the service shape's name ([`super::service_role::refusal`]).
    if let Some(denied) = denied_by_the_service_role(signing_name, target.rsplit('.').next())
    {
        return Err(denied);
    }
    let body = serde_json::to_vec(request).map_err(|error| Refusal {
        code: UNBUILT_REQUEST.to_string(),
        message: error.to_string(),
    })?;
    let mut headers = vec![
        ("content-type", content_type.to_string()),
        ("x-amz-target", target.to_string()),
    ];
    if let Some(reached) = forwarded_endpoint {
        headers.push((
            ::service_common::data_plane_addressing::FORWARDED_HOST_HEADER,
            reached.to_string(),
        ));
    }
    let (status, _answered, payload) =
        dispatch(ctx, signing_name, region, "POST", "/", headers, body, &[])
            .await
            .map_err(|message| Refusal {
                code: UNDISPATCHED_CALL.to_string(),
                message,
            })?;
    let document: Value = serde_json::from_slice(&payload).unwrap_or(Value::Null);
    if (200..300).contains(&status) {
        return Ok(document);
    }
    Err(refusal_of_call(signing_name, operation, None, status, &document))
}

/// The header an SDK of an `awsQueryCompatible` service opts into the legacy error report
/// with, the value it carries, and the header that report travels back in.
const QUERY_MODE_HEADER: &str = "x-amzn-query-mode";
const QUERY_MODE_ON: &str = "true";
const QUERY_ERROR_HEADER: &str = "x-amzn-query-error";

/// [`call_json_rpc`] as an SDK of an `awsQueryCompatible` service makes it: asking for the
/// LEGACY error code of whatever class the answer names, and reporting a refusal under that
/// code.
///
/// Such a service migrated off the query protocol and still states the class of a failure
/// twice — the error SHAPE in the awsJson body, and the `awsQueryError` code of that class in
/// a header, for a client that asked for it. The second is the code a client of that service
/// branches on, so it is the code the exception its SDK raises carries and the one a resource
/// provider quoting that refusal reports ([`sdk_diagnostics::sdk_diagnostic`]). A service that
/// is not query-compatible reports no such header, and its refusal is read exactly as
/// [`call_json_rpc`] reads one; everything else is that function's — the same signing, the
/// same routing, the same answer document.
pub(crate) async fn call_query_compatible_json_rpc(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    content_type: &str,
    target: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    query_compatible_json_rpc(ctx, signing_name, region, content_type, target, None, request).await
}

/// [`call_query_compatible_json_rpc`] for a caller that states WHICH operation of that service
/// it is calling, exactly as [`call_json_rpc_named`] does on the plain awsJson wire: that is
/// what says which of the service's resource PROVIDERS made the call, and so which name and
/// which diagnostic shape the exception its own SDK client raised carries
/// ([`super::sdk_diagnostics::SDK_PROVIDER_SHAPES`],
/// [`super::sdk_diagnostics::SDK_PROVIDER_SERVICE_NAMES`]).
///
/// Stated by the arm that knows it is needed rather than read back off the target, for the
/// reason [`call_json_rpc_named`] records: a target ends with the operation's name, so reading
/// it there would state one for every call this crate makes over this wire, including the
/// providers whose recorded diagnostics name none.
pub(crate) async fn call_query_compatible_json_rpc_named(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    content_type: &str,
    target: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    query_compatible_json_rpc(
        ctx,
        signing_name,
        region,
        content_type,
        target,
        Some(operation),
        request,
    )
    .await
}

/// The ONE body behind the two query-compatible callers above, so a call that names its
/// operation and one that does not cannot sign, route or read an answer differently.
async fn query_compatible_json_rpc(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    content_type: &str,
    target: &str,
    operation: Option<&str>,
    request: &Value,
) -> Result<Value, Refusal> {
    // Under the stack's service role, exactly as [`call_json_rpc`] is.
    if let Some(denied) = denied_by_the_service_role(signing_name, target.rsplit('.').next()) {
        return Err(denied);
    }
    let body = serde_json::to_vec(request).map_err(|error| Refusal {
        code: UNBUILT_REQUEST.to_string(),
        message: error.to_string(),
    })?;
    let headers = vec![
        ("content-type", content_type.to_string()),
        ("x-amz-target", target.to_string()),
        (QUERY_MODE_HEADER, QUERY_MODE_ON.to_string()),
    ];
    let (status, answered, payload) = dispatch(
        ctx,
        signing_name,
        region,
        "POST",
        "/",
        headers,
        body,
        &[QUERY_ERROR_HEADER],
    )
    .await
    .map_err(|message| Refusal {
        code: UNDISPATCHED_CALL.to_string(),
        message,
    })?;
    let document: Value = serde_json::from_slice(&payload).unwrap_or(Value::Null);
    if (200..300).contains(&status) {
        return Ok(document);
    }
    let reported = answered
        .get(QUERY_ERROR_HEADER)
        .and_then(|report| reported_query_code(report));
    Err(refusal_naming(
        signing_name,
        operation,
        None,
        status,
        &document,
        reported,
    ))
}

/// The legacy error code an `awsQueryCompatible` answer REPORTS: the class named before the
/// fault side in the report (`ValidationError;Sender`), or `None` when the report names none.
fn reported_query_code(report: &str) -> Option<&str> {
    let code = report.split(';').next().unwrap_or_default().trim();
    (!code.is_empty()).then_some(code)
}

/// The media type an awsQuery request carries: its parameters are a form body, not a
/// document ("the request is sent as `application/x-www-form-urlencoded`"). Read only by
/// [`call_query`], which is the one place this module writes such a body.
pub(super) const FORM_URLENCODED: &str = "application/x-www-form-urlencoded";

/// Call one awsQuery operation of another emulated service in-process and read the XML
/// document it answers with. `Err(refusal)` is the service's own refusal: the
/// `awsQueryError` code it carries, and the message it worded.
///
/// `version` is the API version that service's model declares (`2010-03-31` for Amazon
/// SNS), which an awsQuery request names beside the action. `parameters` are the request's
/// members in the awsQuery spelling — `Attributes.entry.<n>.key`, `Tags.member.<n>.Key` —
/// percent-encoded here, so a value carrying `&` or `=` cannot be read as a second
/// parameter.
///
/// A 501 is a refusal like any other, exactly as it is for [`call_json_rpc`]: the
/// difference between the two is only the wire the called service publishes.
pub(crate) async fn call_query(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    version: &str,
    action: &str,
    parameters: &[(String, String)],
) -> Result<String, Refusal> {
    call_query_carrying(ctx, signing_name, region, version, action, parameters, Vec::new())
        .await
}

/// [`call_query`] for a provider whose own control plane SHARES the signing name with the
/// service that owns it, where nothing on the wire tells the two apart.
///
/// `sdk_service` is the name this type's provider reports the called service under — the name
/// of the SDK client that provider holds — which is what the exception a refused call raises
/// states ([`sdk_diagnostics::sdk_diagnostic_as`]). Everything else is [`call_query`]'s: the
/// request is signed, routed and read exactly the same way, and the answer a successful call
/// returns is the same document.
pub(crate) async fn call_query_as(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    sdk_service: &str,
    region: &str,
    version: &str,
    action: &str,
    parameters: &[(String, String)],
) -> Result<String, Refusal> {
    query(
        ctx,
        signing_name,
        Some(sdk_service),
        region,
        version,
        action,
        parameters,
        Vec::new(),
    )
    .await
}

/// [`call_query`], with HEADERS the caller adds to the request beside the ones the wire needs.
///
/// For a call whose CHAIN matters: the nested-stack provider carries the deployment a call is
/// already inside on the request, because each level is a request of its own and the bound on
/// that chain has to travel with it ([`nested_stack`]). Everything else is [`call_query`]'s.
pub(crate) async fn call_query_carrying(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    version: &str,
    action: &str,
    parameters: &[(String, String)],
    carried: Vec<(&'static str, String)>,
) -> Result<String, Refusal> {
    query(
        ctx,
        signing_name,
        None,
        region,
        version,
        action,
        parameters,
        carried,
    )
    .await
}

/// The ONE awsQuery call the three above are, so none of them can sign, route or read an
/// answer differently from the others. `sdk_service` is [`call_query_as`]'s.
#[allow(clippy::too_many_arguments)]
async fn query(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    sdk_service: Option<&str>,
    region: &str,
    version: &str,
    action: &str,
    parameters: &[(String, String)],
    carried: Vec<(&'static str, String)>,
) -> Result<String, Refusal> {
    // Under the stack's service role, exactly as [`call_json_rpc`] is: an awsQuery request
    // names the operation it invokes in its `Action` parameter.
    if let Some(denied) = denied_by_the_service_role(signing_name, Some(action)) {
        return Err(denied);
    }
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in parameters {
        body.push('&');
        body.push_str(&percent_encoded(name));
        body.push('=');
        body.push_str(&percent_encoded(value));
    }
    let mut headers = vec![("content-type", FORM_URLENCODED.to_string())];
    headers.extend(carried);
    let (status, _answered, payload) = dispatch(
        ctx,
        signing_name,
        region,
        "POST",
        "/",
        headers,
        body.into_bytes(),
        &[],
    )
    .await
    .map_err(|message| Refusal {
        code: UNDISPATCHED_CALL.to_string(),
        message,
    })?;
    let document = String::from_utf8_lossy(&payload).into_owned();
    if (200..300).contains(&status) {
        return Ok(document);
    }
    // An awsQuery error answer is `<ErrorResponse><Error><Code/><Message/></Error>…`, and
    // the code is the one the model's `awsQueryError` trait fixes for that error shape
    // (`NotFoundException` -> `NotFound`), which is what a client branches on.
    //
    // The `Action` the body named IS the operation that was refused, so it is stated with the
    // refusal: that is what says which of a service's resource PROVIDERS made the call, and so
    // which diagnostic shape the exception its SDK raised carries
    // ([`sdk_diagnostics::SDK_PROVIDER_SHAPES`]).
    let code = xml_element(&document, "Code")
        .unwrap_or_else(|| format!("{UNNAMED_CODE_PREFIX}{status}"));
    Err(Refusal {
        message: sdk_message_as(
            sdk_service,
            signing_name,
            Some(action),
            status,
            &code,
            &xml_element(&document, "Message").unwrap_or_default(),
        ),
        code,
    })
}

/// One value as a single form component, URI path segment or query value: everything
/// outside RFC 3986's unreserved set escaped ([`FORM_VALUE`]), which is what an AWS SDK
/// sends for an awsQuery parameter or a non-greedy `@httpLabel` and what the SigV4
/// canonical request assumes.
///
/// The ONE spelling of that encoding here, so a parameter of an awsQuery call
/// ([`call_query`]) and a name written into a REST URI are escaped identically.
///
/// A value that comes from the TEMPLATE — the name a declaration asks for — therefore
/// reaches the called operation as one value rather than as extra URI structure, so a name
/// outside the called model's own pattern is refused by that operation's validation instead
/// of addressing a different one.
pub(crate) fn percent_encoded(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, FORM_VALUE).to_string()
}

/// Call one REST-JSON operation of another emulated service in-process and read its answer
/// document. `Err(refusal)` is that service's own refusal, exactly as for
/// [`call_json_rpc`].
///
/// A `restJson1` service binds each operation to an HTTP method and a URI rather than to an
/// `X-Amz-Target` header (AWS FIS: `POST /experimentTemplates`,
/// `DELETE /experimentTemplates/{id}`), so the caller passes the binding the called
/// operation's model declares and this writes the request on it. `body` is `None` for an
/// operation whose input is entirely in the URI.
pub(crate) async fn call_rest_json(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    method: &'static str,
    uri: &str,
    body: Option<&Value>,
) -> Result<Value, Refusal> {
    rest_json(
        ctx,
        signing_name,
        region,
        None,
        method,
        uri,
        body,
        Vec::new(),
    )
    .await
}

/// [`call_rest_json`], with HEADERS the caller adds to the request beside the ones the wire
/// needs.
///
/// For an operation that binds an input member to a HEADER rather than into its document: AWS
/// AppConfig's `CreateExtension` takes the version an extension's history is at as
/// `@httpHeader("Latest-Version-Number")`, so a caller with such a member to carry states it
/// here — a member written into the body instead is one that operation never reads. Everything
/// else is [`call_rest_json`]'s.
pub(crate) async fn call_rest_json_carrying(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    method: &'static str,
    uri: &str,
    body: Option<&Value>,
    carried: Vec<(&'static str, String)>,
) -> Result<Value, Refusal> {
    rest_json(ctx, signing_name, region, None, method, uri, body, carried).await
}

/// [`call_rest_json`] for a caller that also states WHICH operation of that service the
/// method and URI name.
///
/// The binding alone does not say it — a REST URI is a resource, not an operation — and the
/// diagnostic the SDK of some services appends to a refused call's message NAMES the
/// operation ([`super::SdkDiagnostic::Operation`]). An arm that calls such a service passes
/// the operation its own model names, so the refusal a failed resource reports is the one
/// that service's SDK would raise.
pub(crate) async fn call_rest_json_named(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    operation: &str,
    method: &'static str,
    uri: &str,
    body: Option<&Value>,
) -> Result<Value, Refusal> {
    rest_json(
        ctx,
        signing_name,
        region,
        Some(operation),
        method,
        uri,
        body,
        Vec::new(),
    )
    .await
}

/// The one REST-JSON call the three above are: `operation` is the called operation's own name
/// where the caller stated it, and `carried` the headers it adds to the request
/// ([`call_rest_json_carrying`]).
#[allow(clippy::too_many_arguments)]
async fn rest_json(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    operation: Option<&str>,
    method: &'static str,
    uri: &str,
    body: Option<&Value>,
    carried: Vec<(&'static str, String)>,
) -> Result<Value, Refusal> {
    let payload = match body {
        Some(document) => serde_json::to_vec(document).map_err(|error| Refusal {
            code: UNBUILT_REQUEST.to_string(),
            message: error.to_string(),
        })?,
        None => Vec::new(),
    };
    let mut headers = vec![("content-type", REST_JSON.to_string())];
    headers.extend(carried);
    let (status, answered_headers, answer) = dispatch(
        ctx,
        signing_name,
        region,
        method,
        uri,
        headers,
        payload,
        &[ERROR_TYPE_HEADER],
    )
    .await
    .map_err(|message| Refusal {
        code: UNDISPATCHED_CALL.to_string(),
        message,
    })?;
    let document: Value = serde_json::from_slice(&answer).unwrap_or(Value::Null);
    if (200..300).contains(&status) {
        return Ok(document);
    }
    let document = with_the_named_error_shape(document, &answered_headers);
    Err(refusal_of_call(
        signing_name,
        operation,
        Some(uri),
        status,
        &document,
    ))
}

/// [`call_rest_json`] for an operation whose input is an `@httpPayload`: the bytes the
/// caller passes ARE the request's body, under the media type that payload is sent as.
///
/// A REST operation that binds a member as its payload takes that member's bytes alone —
/// API Gateway's `ImportRestApi` takes an OpenAPI document that way — so the request cannot
/// be written as a JSON envelope of members. What comes back is the operation's own answer
/// document, read exactly as [`call_rest_json`] reads one, and a refusal is that service's
/// own.
pub(crate) async fn call_rest_payload(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    method: &'static str,
    uri: &str,
    media_type: &str,
    payload: Vec<u8>,
) -> Result<Value, Refusal> {
    let headers = vec![("content-type", media_type.to_string())];
    let (status, answered_headers, answer) = dispatch(
        ctx,
        signing_name,
        region,
        method,
        uri,
        headers,
        payload,
        &[ERROR_TYPE_HEADER],
    )
    .await
    .map_err(|message| Refusal {
        code: UNDISPATCHED_CALL.to_string(),
        message,
    })?;
    let document: Value = serde_json::from_slice(&answer).unwrap_or(Value::Null);
    if (200..300).contains(&status) {
        return Ok(document);
    }
    let document = with_the_named_error_shape(document, &answered_headers);
    Err(refusal_of(signing_name, Some(uri), status, &document))
}

/// [`call_rest_payload`] for an operation that both TAKES its input and REPORTS its answer
/// outside a document: the bytes the caller passes are the request's body and the headers it
/// names are what the answer is read from.
///
/// A REST operation may bind every member of its input and its output to a header beside one
/// payload member — AWS AppConfig's `CreateHostedConfigurationVersion` takes the configuration's
/// content as its `@httpPayload` and reports the `VersionNumber` it minted in a `Version-Number`
/// header — so neither half of such a call can be written or read as a JSON envelope. `sent` are
/// the request headers the called operation's own `@httpHeader` traits name, including the
/// content type the payload is sent under; `answered` the response headers to report back, one
/// entry per named header the answer actually had, keyed by the name as the caller spelled it.
///
/// A refusal is that service's own, read out of its error DOCUMENT exactly as
/// [`call_rest_payload`] reads one: a `restJson1` service words an error as a document whichever
/// way its successful answer is bound. `operation` is the called operation as its own model names
/// it, which is what says which PROVIDER made the call and therefore which diagnostic its SDK
/// words ([`call_rest_json_named`] states the same for a call with a JSON body).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn call_rest_payload_reporting(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    operation: &str,
    method: &'static str,
    uri: &str,
    sent: Vec<(&'static str, String)>,
    payload: Vec<u8>,
    answered: &[&str],
) -> Result<BTreeMap<String, String>, Refusal> {
    let mut named: Vec<&str> = answered.to_vec();
    named.push(ERROR_TYPE_HEADER);
    let (status, reported, answer) =
        dispatch(ctx, signing_name, region, method, uri, sent, payload, &named)
            .await
            .map_err(|message| Refusal {
                code: UNDISPATCHED_CALL.to_string(),
                message,
            })?;
    if (200..300).contains(&status) {
        return Ok(reported);
    }
    let document: Value = serde_json::from_slice(&answer).unwrap_or(Value::Null);
    let document = with_the_named_error_shape(document, &reported);
    Err(refusal_of_call(
        signing_name,
        Some(operation),
        Some(uri),
        status,
        &document,
    ))
}

/// Call one REST-XML operation of another emulated service in-process and read the XML
/// document it answers with, with the response HEADERS the caller names beside it.
/// `Err(refusal)` is that service's own refusal: the error CODE it carries, and the message
/// it worded.
///
/// A `restXml` service (Amazon Route 53) binds each operation to a method and a URI like a
/// REST-JSON one, and takes an XML document rather than a JSON one — so the caller passes
/// the binding the called operation's model declares and the body it writes, and what comes
/// back is the answer's text, read with [`xml_element`] and [`xml_scalar_children`].
/// `body` is `None` for an operation whose input is entirely in the URI.
///
/// `sent` are the request headers to add beside the ones the wire needs, and `answered` the
/// response headers to report back: a `restXml` service can report a resource's VERSION in a
/// header rather than in the answer's body — CloudFront answers every read of a distribution
/// with an `ETag`, and the update and the delete of one take that version back as their
/// `If-Match` — so a provider that changes or removes such a resource reads that header here
/// and sends it on the next call. A header the answer does not carry is simply absent from
/// the map.
///
/// A 501 is a refusal like any other, exactly as it is for [`call_json_rpc`]: the
/// difference between the two is only the wire the called service publishes.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn call_rest_xml(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    method: &'static str,
    uri: &str,
    body: Option<&str>,
    sent: &[(&'static str, String)],
    answered: &[&str],
) -> Result<(String, BTreeMap<String, String>), Refusal> {
    call_rest_xml_named(
        ctx,
        signing_name,
        region,
        None,
        method,
        uri,
        body,
        sent,
        answered,
    )
    .await
}

/// [`call_rest_xml`] for a caller that also states WHICH operation of that service the method
/// and URI name.
///
/// The binding alone does not say it — a REST URI is a resource, not an operation — and the
/// diagnostic the SDK of some services appends to a refused call's message NAMES the
/// operation ([`super::SdkDiagnostic::Operation`]), exactly as it does on the REST-JSON wire
/// ([`call_rest_json_named`]). An arm whose provider reports such a diagnostic passes the
/// operation its own model names; `None` is [`call_rest_xml`], the call that states none.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn call_rest_xml_named(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    operation: Option<&str>,
    method: &'static str,
    uri: &str,
    body: Option<&str>,
    sent: &[(&'static str, String)],
    answered: &[&str],
) -> Result<(String, BTreeMap<String, String>), Refusal> {
    let payload = body.map(str::as_bytes).unwrap_or_default().to_vec();
    let mut request_headers = vec![("content-type", REST_XML.to_string())];
    request_headers.extend(sent.iter().cloned());
    let (status, reported, answer) = dispatch(
        ctx,
        signing_name,
        region,
        method,
        uri,
        request_headers,
        payload,
        answered,
    )
    .await
    .map_err(|message| Refusal {
        code: UNDISPATCHED_CALL.to_string(),
        message,
    })?;
    let document = String::from_utf8_lossy(&answer).into_owned();
    if (200..300).contains(&status) {
        return Ok((document, reported));
    }
    // A restXml error answer is `<ErrorResponse><Error><Type/><Code/><Message/></Error>…`,
    // and the code is the one the model's error shape carries (`NoSuchHostedZone`), which is
    // what a client branches on.
    let code = xml_element(&document, "Code")
        .unwrap_or_else(|| format!("{UNNAMED_CODE_PREFIX}{status}"));
    Err(Refusal {
        message: sdk_message_of(
            signing_name,
            operation,
            Some(uri),
            status,
            &code,
            &xml_element(&document, "Message").unwrap_or_default(),
        ),
        code,
    })
}

/// One element carrying TEXT, as a restXml request body spells a scalar member:
/// `<Name>value</Name>`, with the five predefined entities escaped by the same maintained
/// XML implementation that reads the answers back ([`xml_element`]) — so a value carrying
/// `&` or `<` reaches the called operation as the text it is rather than as markup.
///
/// Whitespace at the value's own EDGES is written as a numeric CHARACTER REFERENCE rather
/// than as the literal byte, for the one reason the value would otherwise lose it: an XML
/// reader cannot tell indentation a formatter added from whitespace a value begins or ends
/// with, so it drops layout whitespace at the edge of an element's text — which is what
/// turns a declared PEM document (newline-terminated, as a client's own key file is) into
/// one without its final newline by the time the owning service stores it. A reference is
/// content the document STATES, so it survives that; it is ordinary XML, resolved to the
/// character it names by any conformant reader. The interior of the value is left as text,
/// which is where a formatter never puts anything.
///
/// The element NAME is the called model's own member name, never caller text.
pub(crate) fn xml_leaf(name: &str, value: &str) -> String {
    format!("<{name}>{}</{name}>", stated_text(value))
}

/// The whitespace characters XML treats as layout, which is the set a reader may drop from
/// the edge of an element's text.
const XML_LAYOUT_WHITESPACE: [char; 4] = [' ', '\t', '\r', '\n'];

/// `value` as the content of one element: its interior escaped as text, and the layout
/// whitespace at each of its edges stated as a numeric character reference
/// ([`character_reference`]).
///
/// A value that is whitespace throughout is stated in full: every one of its characters is
/// at an edge.
fn stated_text(value: &str) -> String {
    let layout = |character: char| XML_LAYOUT_WHITESPACE.contains(&character);
    let body_start = value.len() - value.trim_start_matches(layout).len();
    let body_end = value.trim_end_matches(layout).len().max(body_start);
    let mut stated = String::with_capacity(value.len());
    for character in value[..body_start].chars() {
        stated.push_str(&character_reference(character));
    }
    stated.push_str(&::quick_xml::escape::escape(&value[body_start..body_end]));
    for character in value[body_end..].chars() {
        stated.push_str(&character_reference(character));
    }
    stated
}

/// One character as the numeric reference that states it: `&#xA;` for a newline.
fn character_reference(character: char) -> String {
    format!("&#x{:X};", character as u32)
}

/// An INSTANT an owning service reported, as CloudFormation publishes one in a return value:
/// ISO 8601 UTC with exactly three fractional digits.
///
/// CloudFormation reports a resource's instants to millisecond precision, while the service
/// that owns the resource may write its own answer more finely (this emulator's restXml
/// serializer writes microseconds) — so an attribute read off such an answer is re-rendered
/// here rather than copied digit for digit, and a client comparing the stack's output against
/// the owning service's own read compares two spellings of one instant.
///
/// The fraction is TRUNCATED, not rounded: the milliseconds of an instant are its first three
/// fractional digits. Text this does not recognise as a UTC instant — one carrying an offset
/// rather than `Z`, or no time at all — is passed through exactly as that service wrote it.
///
/// Whether the text IS an instant is decided by the modelled `date-time` parse the answering
/// service serialized it through, rather than by the characters it happens to carry: an opaque
/// identifier a service minted can end in `Z` and hold a `T` without naming any instant, and
/// re-rendering one as an instant would publish an identifier no read of that service resolves.
pub(crate) fn published_instant(reported: &str) -> String {
    let Some(body) = reported.strip_suffix('Z') else {
        return reported.to_string();
    };
    if ::aws_smithy_types::DateTime::from_str(
        reported,
        ::aws_smithy_types::date_time::Format::DateTime,
    )
    .is_err()
    {
        return reported.to_string();
    }
    let (seconds, fraction) = body.split_once('.').unwrap_or((body, ""));
    let mut milliseconds: String = fraction.chars().take(PUBLISHED_FRACTION_DIGITS).collect();
    while milliseconds.len() < PUBLISHED_FRACTION_DIGITS {
        milliseconds.push('0');
    }
    format!("{seconds}.{milliseconds}Z")
}

/// How many fractional digits such an instant carries: three, the milliseconds.
const PUBLISHED_FRACTION_DIGITS: usize = 3;

/// What an awsQuery parameter name or value is percent-encoded against: everything
/// outside the UNRESERVED set of RFC 3986 (`A-Z a-z 0-9 - _ . ~`) is escaped, which is
/// what an AWS SDK sends and what the SigV4 canonical request assumes.
pub(super) const FORM_VALUE: &::percent_encoding::AsciiSet = &::percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// The text one ENTITY REFERENCE stands for, as the reader hands it over.
///
/// The XML reader BREAKS a text run at a reference and reports `&amp;`, `&lt;`, `&gt;`,
/// `&quot;` and `&apos;` as events of their own, so a reader that handles only text events
/// drops the character every one of them escapes — and an answering service's own message
/// quoting a value (`Invalid value 'x' for …`) reaches the wire with two of them. Resolved by
/// the parser's own escaping rules rather than by a table here; a reference that stands for
/// nothing is read as no text at all, which is what it contributes.
pub(super) fn referenced_text(reference: &::quick_xml::events::BytesRef<'_>) -> String {
    let Ok(name) = reference.decode() else {
        return String::new();
    };
    ::quick_xml::escape::unescape(&format!("&{name};"))
        .map(::std::borrow::Cow::into_owned)
        .unwrap_or_default()
}

/// The text of the first `<tag>` element of an XML document, with its entities decoded, or
/// `None` where the document carries no such element.
///
/// A LEAF element's text: the character data between that element's own tags, concatenated,
/// which is what the members read through it are (`<TopicArn>`, `<Code>`, `<Message>`).
/// It keeps no element depth, so reading a member that HOLDS other elements — or one whose
/// name repeats inside itself — needs a depth-aware reader rather than this helper.
///
/// Read with the same XML reader the emulator's own restXml services use, so an escaped
/// value (`&amp;`, `&lt;`) comes back as the text the answering service wrote rather than
/// as its escaping.
pub(crate) fn xml_element(document: &str, tag: &str) -> Option<String> {
    use ::quick_xml::events::Event;

    let mut reader = ::quick_xml::Reader::from_str(document);
    reader.config_mut().trim_text(false);
    let mut inside = false;
    let mut text = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) if start.local_name().as_ref() == tag.as_bytes() => {
                inside = true;
            }
            Ok(Event::Text(found)) if inside => {
                text.push_str(&found.xml10_content().unwrap_or_default());
            }
            Ok(Event::GeneralRef(reference)) if inside => {
                text.push_str(&referenced_text(&reference));
            }
            Ok(Event::End(end)) if inside && end.local_name().as_ref() == tag.as_bytes() => {
                return Some(text);
            }
            // An empty element (`<TopicArn/>`) is the empty value of that element.
            Ok(Event::Empty(empty)) if empty.local_name().as_ref() == tag.as_bytes() => {
                return Some(String::new());
            }
            Ok(Event::Eof) | Err(_) => return None,
            Ok(_) => {}
        }
    }
}

/// The text of EVERY `<tag>` element of an XML document, in document order, with their
/// entities decoded.
///
/// [`xml_element`] reads the first one; a LIST member of an awsQuery answer repeats its
/// element once per entry (`<Tags><member><Key/><Value/></member>…`), so a reader of one
/// such member reads them all. Two members of the same list are read as PARALLEL lists and
/// zipped, which is sound exactly where the answering service reports both on every entry.
pub(crate) fn xml_elements(document: &str, tag: &str) -> Vec<String> {
    use ::quick_xml::events::Event;

    let mut reader = ::quick_xml::Reader::from_str(document);
    reader.config_mut().trim_text(false);
    let mut found = Vec::new();
    let mut reading: Option<String> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) if start.local_name().as_ref() == tag.as_bytes() => {
                reading = Some(String::new());
            }
            Ok(Event::Text(text)) => {
                if let Some(held) = reading.as_mut() {
                    held.push_str(&text.xml10_content().unwrap_or_default());
                }
            }
            Ok(Event::GeneralRef(reference)) => {
                if let Some(held) = reading.as_mut() {
                    held.push_str(&referenced_text(&reference));
                }
            }
            Ok(Event::End(end)) if end.local_name().as_ref() == tag.as_bytes() => {
                if let Some(held) = reading.take() {
                    found.push(held);
                }
            }
            // An empty element (`<Value/>`) is the empty value of that element.
            Ok(Event::Empty(empty)) if empty.local_name().as_ref() == tag.as_bytes() => {
                found.push(String::new());
            }
            Ok(Event::Eof) | Err(_) => return found,
            Ok(_) => {}
        }
    }
}

/// The entries of the `<set>` an `ec2Query` answer flattens a list of VALUES under, each as the
/// text its `<item>` holds.
///
/// [`xml_elements`] reads every `<item>` ANYWHERE in the document, which folds every set of the
/// answer into one — a VPC endpoint reports its route tables, its subnets and its network
/// interfaces as `<item>` lists of the same record — so a reader of ONE of them is bounded by
/// that set's own end tag, and an `<item>` of another set cannot be mistaken for one of these.
/// A set the answer does not carry, and one it carries empty, are both the empty list, which is
/// what that service reported.
pub(crate) fn xml_set_items(document: &str, set: &str) -> Vec<String> {
    let open = format!("<{set}>");
    let Some(start) = document.find(&open) else {
        return Vec::new();
    };
    let entries = &document[start + open.len()..];
    let end = entries
        .find(&format!("</{set}>"))
        .unwrap_or(entries.len());
    xml_elements(&entries[..end], "item")
}

/// The map an awsQuery answer carries under `parent`, as the JSON object the rest of this
/// module compares: one entry per `<entry><key>…</key><value>…</value></entry>`, which is
/// how the query protocol serializes a map member (`Attributes` on
/// `GetTopicAttributes`).
///
/// Only the entries of THAT parent element: the walk starts at its start tag and stops at
/// its end tag, so a second map elsewhere in the document is not folded into this one. An
/// entry with no `<key>` is not an entry and is skipped; a `<value>` the answer leaves
/// empty is the empty string, which is what the answering service reported.
pub(crate) fn xml_entry_map(document: &str, parent: &str) -> ::serde_json::Map<String, Value> {
    use ::quick_xml::events::Event;

    const ENTRY: &[u8] = b"entry";
    const KEY: &[u8] = b"key";
    const VALUE: &[u8] = b"value";

    let mut reader = ::quick_xml::Reader::from_str(document);
    reader.config_mut().trim_text(false);
    let mut entries = ::serde_json::Map::new();
    let mut inside = false;
    // The entry being read: its key and its value, each `Some` once its element opened.
    let mut key: Option<String> = None;
    let mut value: Option<String> = None;
    let mut reading: Option<&[u8]> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) => match start.local_name().as_ref() {
                name if name == parent.as_bytes() => inside = true,
                ENTRY if inside => {
                    key = None;
                    value = None;
                }
                KEY if inside => {
                    key = Some(String::new());
                    reading = Some(KEY);
                }
                VALUE if inside => {
                    value = Some(String::new());
                    reading = Some(VALUE);
                }
                _ => {}
            },
            Ok(Event::Text(found)) if reading.is_some() => {
                let text = found.xml10_content().unwrap_or_default();
                let held = match reading {
                    Some(KEY) => key.as_mut(),
                    Some(VALUE) => value.as_mut(),
                    _ => None,
                };
                if let Some(held) = held {
                    held.push_str(&text);
                }
            }
            Ok(Event::GeneralRef(reference)) if reading.is_some() => {
                let text = referenced_text(&reference);
                let held = match reading {
                    Some(KEY) => key.as_mut(),
                    Some(VALUE) => value.as_mut(),
                    _ => None,
                };
                if let Some(held) = held {
                    held.push_str(&text);
                }
            }
            Ok(Event::End(end)) => match end.local_name().as_ref() {
                name if name == parent.as_bytes() => return entries,
                ENTRY if inside => {
                    if let Some(key) = key.take() {
                        entries.insert(key, Value::String(value.take().unwrap_or_default()));
                    }
                }
                KEY | VALUE => reading = None,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => return entries,
            Ok(_) => {}
        }
    }
}

/// The ENTRIES of one LIST member of an awsQuery answer: the text of each `<member>` element
/// directly inside the first `<parent>`, in document order, with their entities decoded.
///
/// [`xml_elements`] reads every element of a name ANYWHERE in the document, which folds two
/// lists of the same answer into one — a load balancer reports both its `SecurityGroups` and
/// its `AvailabilityZones` as `<member>` lists — so a reader of ONE of them is scoped to that
/// member's own element: the walk starts at its start tag and stops at its end tag, and only
/// an entry opened at its own depth is one of its entries, so a `<member>` nested deeper
/// cannot be mistaken for one. A list the answer does not carry, and one it carries empty,
/// are both the empty list, which is what that service reported.
pub(crate) fn xml_member_list(document: &str, parent: &str) -> Vec<String> {
    use ::quick_xml::events::Event;

    const MEMBER: &[u8] = b"member";

    let mut reader = ::quick_xml::Reader::from_str(document);
    reader.config_mut().trim_text(false);
    let mut entries = Vec::new();
    let mut inside = false;
    // How many elements are open BELOW `parent`: an entry opens at 0, and only one read at
    // that level is an entry of this list.
    let mut depth = 0usize;
    let mut reading: Option<String> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) => {
                let name = start.local_name();
                if !inside {
                    inside = name.as_ref() == parent.as_bytes();
                    continue;
                }
                if depth == 0 && name.as_ref() == MEMBER {
                    reading = Some(String::new());
                }
                depth += 1;
            }
            Ok(Event::Text(found)) if reading.is_some() => {
                if let Some(held) = reading.as_mut() {
                    held.push_str(&found.xml10_content().unwrap_or_default());
                }
            }
            Ok(Event::GeneralRef(reference)) if reading.is_some() => {
                if let Some(held) = reading.as_mut() {
                    held.push_str(&referenced_text(&reference));
                }
            }
            Ok(Event::Empty(empty)) if inside && depth == 0 => {
                if empty.local_name().as_ref() == MEMBER {
                    entries.push(String::new());
                }
            }
            Ok(Event::End(end)) => {
                if !inside {
                    continue;
                }
                if depth == 0 && end.local_name().as_ref() == parent.as_bytes() {
                    return entries;
                }
                depth = depth.saturating_sub(1);
                if depth == 0 && end.local_name().as_ref() == MEMBER {
                    if let Some(held) = reading.take() {
                        entries.push(held);
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => return entries,
            Ok(_) => {}
        }
    }
}

/// The ENTRIES of one list member whose entries are STRUCTURES: the scalar children of every
/// `<member>` element directly inside the first `<parent>`, in document order, one map per
/// entry.
///
/// [`xml_member_list`] reads a list whose entries are scalars and [`xml_scalar_children`] one
/// structure; a list of structures — a stack's `Outputs`, carried as
/// `<Outputs><member><OutputKey/><OutputValue/></member>…` — is read by this one. Reading each
/// entry on its own is what keeps an OPTIONAL member honest: a member one entry does not carry
/// is absent from that entry, rather than shifting the next entry's value onto it the way
/// reading two members as parallel lists would.
///
/// Scoped to that member's own element exactly as [`xml_member_list`] is: the walk starts at
/// its start tag and stops at its end tag, and only an entry opened at its own depth is one of
/// its entries, so a `<member>` nested deeper cannot be mistaken for one. A list the answer
/// does not carry, and one it carries empty, are both the empty list. A child that HOLDS other
/// elements is not a scalar and is left out of its entry, as it is for
/// [`xml_scalar_children`].
pub(crate) fn xml_member_structures(
    document: &str,
    parent: &str,
) -> Vec<::serde_json::Map<String, Value>> {
    xml_entry_structures(document, parent, MEMBER_ELEMENT)
}

/// The ENTRIES of one list member whose entries are STRUCTURES, each read as the whole DOCUMENT
/// that service answers for it: one value per `<member>` element directly inside the first
/// `<parent>`, in document order.
///
/// [`xml_member_structures`] reads each entry's SCALAR members and leaves out every child that
/// holds elements; this one reads the entry whole — an Elastic Load Balancing listener's
/// `DefaultActions` carries a `ForwardConfig` whose own `TargetGroups` is a list of structures,
/// and a rule's `Conditions` carry the values of each condition — so a caller that has to report
/// the entry as the configuration it is reads it through here. A list this reader cannot see the
/// inside of is no reason to report part of one: what it answers is every level the answer
/// carries.
///
/// The shape of each entry follows the protocol the answer is written in: an element with no
/// child elements is the TEXT it holds, an element whose children are all the protocol's own
/// list entries (`<member>`) is the LIST of those entries read the same way, and every other
/// element is the OBJECT of its children, keyed by their names. That is the one list-entry
/// element name this model gives a list ([`MEMBER_ELEMENT`]), so a structure can carry a list and
/// a list a structure, to whatever depth the answer nests — bounded by
/// [`MAX_ANSWERED_NESTING`], past which nothing further is read.
///
/// Scoped to that member's own element exactly as [`xml_member_structures`] is. A list the answer
/// does not carry, and one it carries empty, are both the empty list.
pub(crate) fn xml_member_documents(document: &str, parent: &str) -> Vec<Value> {
    use ::quick_xml::events::Event;

    let mut reader = ::quick_xml::Reader::from_str(document);
    reader.config_mut().trim_text(false);
    let mut entries: Vec<Value> = Vec::new();
    let mut inside = false;
    // The elements open below `parent`, innermost last: each holds the children read inside it
    // so far and the text it carries.
    let mut open: Vec<AnsweredElement> = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) => {
                let name = String::from_utf8_lossy(start.local_name().as_ref()).into_owned();
                if !inside {
                    inside = name == parent;
                    continue;
                }
                if open.len() >= MAX_ANSWERED_NESTING {
                    return entries;
                }
                open.push(AnsweredElement::named(name));
            }
            Ok(Event::Text(read)) if inside => {
                if let Some(held) = open.last_mut() {
                    held.text.push_str(&read.xml10_content().unwrap_or_default());
                }
            }
            Ok(Event::GeneralRef(reference)) if inside => {
                if let Some(held) = open.last_mut() {
                    held.text.push_str(&referenced_text(&reference));
                }
            }
            Ok(Event::Empty(empty)) if inside => {
                let name = String::from_utf8_lossy(empty.local_name().as_ref()).into_owned();
                let read = AnsweredElement::named(name);
                match open.last_mut() {
                    Some(held) => held.children.push(read),
                    // An empty entry (`<member/>`) is one structure carrying no member at all.
                    None if read.name == MEMBER_ELEMENT => {
                        entries.push(Value::Object(::serde_json::Map::new()));
                    }
                    None => {}
                }
            }
            Ok(Event::End(end)) if inside => {
                let name = String::from_utf8_lossy(end.local_name().as_ref()).into_owned();
                let Some(read) = open.pop() else {
                    // The list's own end tag: every entry it carries has been read.
                    if name == parent {
                        return entries;
                    }
                    continue;
                };
                match open.last_mut() {
                    Some(held) => held.children.push(read),
                    None if read.name == MEMBER_ELEMENT => entries.push(read.document()),
                    None => {}
                }
            }
            Ok(Event::Eof) | Err(_) => return entries,
            Ok(_) => {}
        }
    }
}

/// How deeply [`xml_member_documents`] reads into one list entry.
///
/// The answer is this emulator's own — one service answering another in process — so this is a
/// bound on the reader rather than a documented quota: far deeper than any shape of these models
/// nests, and shallow enough that nothing a reader holds grows with what an answer nests.
const MAX_ANSWERED_NESTING: usize = 32;

/// One element of an answer while it is being read: its name, the children read inside it so
/// far, and the text it carries.
struct AnsweredElement {
    name: String,
    children: Vec<AnsweredElement>,
    text: String,
}

impl AnsweredElement {
    fn named(name: String) -> Self {
        Self {
            name,
            children: Vec::new(),
            text: String::new(),
        }
    }

    /// This element as the JSON document it spells ([`xml_member_documents`] states the rule).
    fn document(self) -> Value {
        if self.children.is_empty() {
            return Value::String(self.text);
        }
        if self
            .children
            .iter()
            .all(|child| child.name == MEMBER_ELEMENT)
        {
            return Value::Array(self.children.into_iter().map(Self::document).collect());
        }
        Value::Object(
            self.children
                .into_iter()
                .map(|child| {
                    let name = child.name.clone();
                    (name, child.document())
                })
                .collect(),
        )
    }
}

/// The element name the query protocol gives a list entry that fixes none of its own: what
/// [`xml_member_structures`] and [`xml_member_list`] read a list's entries under.
const MEMBER_ELEMENT: &str = "member";

/// The ENTRIES of one list member whose entries are structures carried under an element of
/// the list's OWN naming: the scalar children of every `<entry>` element directly inside the
/// first `<parent>`, in document order, one map per entry.
///
/// [`xml_member_structures`] is this read of a list whose entries are the protocol's default
/// `<member>`; a list shape whose member fixes an `@xmlName` carries them under THAT name
/// instead — Amazon RDS reports a DB instance's role associations as
/// `<AssociatedRoles><DBInstanceRole><RoleArn/><FeatureName/>…` — so the entry element is a
/// parameter here and the one walk serves both.
pub(crate) fn xml_entry_structures(
    document: &str,
    parent: &str,
    entry_element: &str,
) -> Vec<::serde_json::Map<String, Value>> {
    use ::quick_xml::events::Event;

    let entry_bytes = entry_element.as_bytes();

    let mut reader = ::quick_xml::Reader::from_str(document);
    reader.config_mut().trim_text(false);
    let mut entries: Vec<::serde_json::Map<String, Value>> = Vec::new();
    let mut inside = false;
    // How many elements are open BELOW `parent`: an entry opens at 0 and its own members at 1.
    let mut depth = 0usize;
    // The entry being read, the direct child of it being read while that child is still a
    // candidate scalar, and that child's text.
    let mut entry: Option<::serde_json::Map<String, Value>> = None;
    let mut member: Option<String> = None;
    let mut text = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) => {
                let name = String::from_utf8_lossy(start.local_name().as_ref()).into_owned();
                if !inside {
                    inside = name == parent;
                    continue;
                }
                match depth {
                    0 if name.as_bytes() == entry_bytes => {
                        entry = Some(::serde_json::Map::new())
                    }
                    1 if entry.is_some() => {
                        member = Some(name);
                        text.clear();
                    }
                    // The child this is nested in holds elements, so it is not a scalar.
                    _ => member = None,
                }
                depth += 1;
            }
            Ok(Event::Text(found)) if inside && depth == 2 && member.is_some() => {
                text.push_str(&found.xml10_content().unwrap_or_default());
            }
            Ok(Event::GeneralRef(reference)) if inside && depth == 2 && member.is_some() => {
                text.push_str(&referenced_text(&reference));
            }
            Ok(Event::Empty(empty)) if inside => {
                let name = String::from_utf8_lossy(empty.local_name().as_ref()).into_owned();
                match depth {
                    // An empty entry (`<member/>`) carries no member at all.
                    0 if name.as_bytes() == entry_bytes => {
                        entries.push(::serde_json::Map::new())
                    }
                    // An empty element (`<OutputValue/>`) is the empty value of that member.
                    1 => {
                        if let Some(held) = entry.as_mut() {
                            held.insert(name, Value::String(String::new()));
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(end)) if inside => {
                let name = String::from_utf8_lossy(end.local_name().as_ref()).into_owned();
                if depth == 0 {
                    if name == parent {
                        return entries;
                    }
                    continue;
                }
                depth -= 1;
                if depth == 0 {
                    if name.as_bytes() == entry_bytes {
                        if let Some(held) = entry.take() {
                            entries.push(held);
                        }
                    }
                } else if depth == 1 {
                    if let Some(read) = member.take() {
                        if read == name {
                            if let Some(held) = entry.as_mut() {
                                held.insert(
                                    read,
                                    Value::String(::std::mem::take(&mut text)),
                                );
                            }
                        }
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => return entries,
            Ok(_) => {}
        }
    }
}

/// Each DIRECT child element of `parent` that holds TEXT, as the JSON object the rest of
/// this module compares: one entry per such element, keyed by its own name.
///
/// This is how an awsQuery answer carries a resource's scalar members — Amazon RDS reports
/// a DB instance as `<DBInstance><DBInstanceClass>db.t3.micro</DBInstanceClass>…` — so it
/// is the reader for a service whose answer is a STRUCTURE rather than the entry map
/// [`xml_entry_map`] reads, beside [`xml_member_list`] for one that is a LIST.
///
/// Only the first `parent` element, and only its own children: the walk starts at that
/// element's start tag and stops at its end tag, so a second structure elsewhere in the
/// document (the next DB instance of a list) is not folded into this one. A child that
/// HOLDS other elements is not a scalar and is left out entirely rather than reported as
/// the concatenation of its descendants' text; an empty element (`<Iops/>`) is the empty
/// value of that member, which is what the answering service reported.
pub(crate) fn xml_scalar_children(
    document: &str,
    parent: &str,
) -> ::serde_json::Map<String, Value> {
    use ::quick_xml::events::Event;

    let mut reader = ::quick_xml::Reader::from_str(document);
    reader.config_mut().trim_text(false);
    let mut members = ::serde_json::Map::new();
    let mut inside = false;
    // How many elements are open BELOW `parent`: a direct child opens at 0, and only a
    // child read at that level is one of this structure's own members.
    let mut depth = 0usize;
    // The direct child being read, while it is still a candidate scalar, and its text.
    let mut member: Option<String> = None;
    let mut text = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) => {
                let name = String::from_utf8_lossy(start.local_name().as_ref()).into_owned();
                if !inside {
                    inside = name == parent;
                    continue;
                }
                if depth == 0 {
                    member = Some(name);
                    text.clear();
                } else {
                    // The child this is nested in holds elements, so it is not a scalar.
                    member = None;
                }
                depth += 1;
            }
            Ok(Event::Text(found)) if inside && depth == 1 => {
                text.push_str(&found.xml10_content().unwrap_or_default());
            }
            Ok(Event::GeneralRef(reference)) if inside && depth == 1 => {
                text.push_str(&referenced_text(&reference));
            }
            Ok(Event::Empty(empty)) if inside && depth == 0 => {
                let name = String::from_utf8_lossy(empty.local_name().as_ref()).into_owned();
                members.insert(name, Value::String(String::new()));
            }
            Ok(Event::End(end)) if inside => {
                let name = String::from_utf8_lossy(end.local_name().as_ref()).into_owned();
                if depth == 0 {
                    if name == parent {
                        return members;
                    }
                    continue;
                }
                if depth == 1 {
                    if let Some(read) = member.take() {
                        if read == name {
                            members.insert(read, Value::String(::std::mem::take(&mut text)));
                        }
                    }
                }
                depth -= 1;
            }
            Ok(Event::Eof) | Err(_) => return members,
            Ok(_) => {}
        }
    }
}

/// The scalar children of EVERY `<parent>` element of a document, in document order, one map
/// per occurrence.
///
/// [`xml_scalar_children`] reads the FIRST such element, which is the whole answer for a
/// member a resource carries once; a member one resource repeats — a replication group's node
/// group members each carry a `ReadEndpoint`, which is what the group's own read-endpoint
/// return values are the delimited lists of — is read by this one. Each occurrence is read on
/// its own, exactly as [`xml_entry_structures`] reads a list's entries, so an optional member
/// one occurrence does not carry is absent from that occurrence rather than shifting the next
/// one's value onto it.
///
/// A child that HOLDS other elements is not a scalar and is left out of its occurrence, and an
/// empty element (`<Port/>`) is the empty value of that member, both as they are for
/// [`xml_scalar_children`]; an occurrence the answer writes empty (`<ReadEndpoint/>`) is one
/// structure carrying no member at all.
pub(crate) fn xml_scalar_children_of_each(
    document: &str,
    parent: &str,
) -> Vec<::serde_json::Map<String, Value>> {
    use ::quick_xml::events::Event;

    let mut reader = ::quick_xml::Reader::from_str(document);
    reader.config_mut().trim_text(false);
    let mut found: Vec<::serde_json::Map<String, Value>> = Vec::new();
    // The occurrence being read, `Some` between that element's start and end tags.
    let mut members: Option<::serde_json::Map<String, Value>> = None;
    // How many elements are open BELOW it: a direct child opens at 0, and only a child read at
    // that level is one of this structure's own members.
    let mut depth = 0usize;
    // The direct child being read, while it is still a candidate scalar, and its text.
    let mut member: Option<String> = None;
    let mut text = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) => {
                let name = String::from_utf8_lossy(start.local_name().as_ref()).into_owned();
                if members.is_none() {
                    if name == parent {
                        members = Some(::serde_json::Map::new());
                        depth = 0;
                        member = None;
                    }
                    continue;
                }
                if depth == 0 {
                    member = Some(name);
                    text.clear();
                } else {
                    // The child this is nested in holds elements, so it is not a scalar.
                    member = None;
                }
                depth += 1;
            }
            Ok(Event::Text(read)) if members.is_some() && depth == 1 => {
                text.push_str(&read.xml10_content().unwrap_or_default());
            }
            Ok(Event::GeneralRef(reference)) if members.is_some() && depth == 1 => {
                text.push_str(&referenced_text(&reference));
            }
            Ok(Event::Empty(empty)) => {
                let name = String::from_utf8_lossy(empty.local_name().as_ref()).into_owned();
                match members.as_mut() {
                    Some(held) if depth == 0 => {
                        held.insert(name, Value::String(String::new()));
                    }
                    None if name == parent => found.push(::serde_json::Map::new()),
                    _ => {}
                }
            }
            Ok(Event::End(end)) if members.is_some() => {
                let name = String::from_utf8_lossy(end.local_name().as_ref()).into_owned();
                if depth == 0 {
                    if name == parent {
                        if let Some(held) = members.take() {
                            found.push(held);
                        }
                    }
                    continue;
                }
                if depth == 1 {
                    if let Some(read) = member.take() {
                        if read == name {
                            if let Some(held) = members.as_mut() {
                                held.insert(read, Value::String(::std::mem::take(&mut text)));
                            }
                        }
                    }
                }
                depth -= 1;
            }
            Ok(Event::Eof) | Err(_) => return found,
            Ok(_) => {}
        }
    }
}

/// A service's error answer as the code it carries and the message it worded. The code is
/// the last segment of the awsJson `__type`
/// (`com.amazonaws.firehose#ResourceInUseException` -> `ResourceInUseException`), which is
/// what a client branches on.
///
/// The message is the one an SDK of that service would raise ([`sdk_message`]), because what
/// a resource provider reports is what its own SDK call raised.
///
/// `uri` is the path the refused call was made on, which is what says which of the services
/// sharing one signing name answered it (the prefix-keyed table in
/// [`super::sdk_diagnostics`]); `None` for a wire that binds every operation to one path,
/// whose URI tells them apart from nothing.
pub(super) fn refusal_of(
    signing_name: &str,
    uri: Option<&str>,
    status: u16,
    document: &Value,
) -> Refusal {
    refusal_of_call(signing_name, None, uri, status, document)
}

/// [`refusal_of`] for a caller that states WHICH operation of that service was refused,
/// which is part of the diagnostic some SDKs word ([`call_rest_json_named`]).
///
/// It is also what says which PROVIDER made the call, and a provider of some services states
/// the input member the refusal was attributed to after that diagnostic
/// ([`attributed_parameter`]) or the refused answer's own body before it
/// ([`sdk_message_with_body`]) — so a refused resource reports what that provider's own SDK
/// call raised, and not only the sentence.
pub(super) fn refusal_of_call(
    signing_name: &str,
    operation: Option<&str>,
    uri: Option<&str>,
    status: u16,
    document: &Value,
) -> Refusal {
    refusal_naming(signing_name, operation, uri, status, document, None)
}

/// The response header a `restJson1` answer names its error SHAPE in.
///
/// That protocol conveys the shape THERE and carries the exception's own modelled members in
/// the body, so a service of that class may name the shape nowhere else — reading the body
/// alone would leave a provider unable to say WHICH refusal it relayed.
const ERROR_TYPE_HEADER: &str = ::service_common::error_type_locator::ERROR_TYPE_HEADER;

/// `document` with the error SHAPE `answered` names in [`ERROR_TYPE_HEADER`] folded in, under
/// the member an answer of the AWS JSON families would have named it in.
///
/// The BODY still decides where it names a code of its own: this only fills in a shape the
/// document names nowhere, which is what a `restJson1` answer leaves to the header. Neither the
/// namespace nor the locator a wire may qualify that value with is part of the shape's name —
/// the tree's one reading of the form is
/// [`::service_common::error_type_locator::header_shape_named`] — so one code reaches the
/// diagnostic whichever place the answer named it in. An answer with no body at all names the
/// shape alone.
fn with_the_named_error_shape(document: Value, answered: &BTreeMap<String, String>) -> Value {
    let Some(raw) = answered.get(ERROR_TYPE_HEADER) else {
        return document;
    };
    let named = ::service_common::error_type_locator::header_shape_named(raw);
    if named.is_empty() {
        return document;
    }
    let mut document = match document {
        Value::Null => Value::Object(serde_json::Map::new()),
        other => other,
    };
    if let Value::Object(members) = &mut document {
        members
            .entry("__type")
            .or_insert_with(|| Value::String(named.to_string()));
    }
    document
}

/// [`refusal_of_call`] with the error CODE stated by the caller, where the answer REPORTED one
/// of its own beside the shape its body names
/// ([`call_query_compatible_json_rpc`]): `None` reads the code off the document, which is what
/// every other wire's answer says.
///
/// A `restJson1` answer names its shape in [`ERROR_TYPE_HEADER`] rather than in its body, so the
/// REST-JSON callers above fold that header onto the document first
/// ([`with_the_named_error_shape`]) and the reading below is unchanged.
///
/// The ONE body behind both, so the code a refusal carries and the message built from it cannot
/// be derived from different values.
fn refusal_naming(
    signing_name: &str,
    operation: Option<&str>,
    uri: Option<&str>,
    status: u16,
    document: &Value,
    reported: Option<&str>,
) -> Refusal {
    let code = reported.map(ToString::to_string).unwrap_or_else(|| {
        document
            .get("__type")
            .or_else(|| document.get("code"))
            .or_else(|| document.get("Code"))
            // A service whose error shapes MODEL the code as a member of their own carries it
            // there rather than under one of the wire's conventional keys: every error of Amazon
            // EFS declares a required `ErrorCode` beside its `Message`
            // (`smithy_query(query="shape",shape="MountTargetConflict")`), and that member is the
            // value a client of that service branches on.
            .or_else(|| document.get("ErrorCode"))
            .and_then(Value::as_str)
            .map(|code| code.rsplit('#').next().unwrap_or(code).to_string())
            .unwrap_or_else(|| format!("{UNNAMED_CODE_PREFIX}{status}"))
    });
    let message = document
        .get("message")
        .or_else(|| document.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut message = sdk_message_with_body(
        signing_name,
        operation,
        uri,
        status,
        &code,
        message,
        document,
    );
    if let Some(parameter) = attributed_parameter(signing_name, operation, document) {
        message = match message.is_empty() {
            true => parameter,
            false => format!("{message} {parameter}"),
        };
    }
    Refusal { message, code }
}

/// Sign a request with the emulator's own credentials and dispatch it in-process to the
/// service its credential scope names.
///
/// The request is signed because the emulator verifies every request signature when
/// authentication is on; the credential scope is also what routes it, so the service that
/// owns the resource is the one that serves the call.
///
/// `method` and `uri` are the called operation's own HTTP binding: an RPC protocol binds
/// every operation to `POST /` and names what it acts on in its document — or, for
/// awsQuery, in its form body — while a REST protocol binds each operation to its own
/// method and path.
///
/// The call itself is served on a TASK of its own. It reaches the called service's whole
/// deserialize → handle → serialize chain, and for a type whose owning service is
/// CloudFormation itself — a nested stack — that chain deploys a stack, which provisions its
/// own resources through this same function: a chain of calls would otherwise pile every
/// level's frames onto the stack of the ONE request that started it, and the emulator's worker
/// stack is a fixed size. A task starts from the top of a worker's stack, so one call costs
/// one level however deeply a template nests. The answer is awaited right here, so the call is
/// still synchronous to the walk that made it.
///
/// `answered` names the response HEADERS to report back beside the status and the body. Most
/// answers say everything they say in their body; a `restXml` service reports a resource's
/// VERSION in a header instead — CloudFront's `ETag`, which its own update and delete take
/// back as an `If-Match` — so a caller that has to address the resource again names the
/// headers it needs and they are read off the answer here, where the response still exists.
/// One entry per named header the answer actually had, keyed by the name as the caller
/// spelled it.
///
/// The work is done inside a BOXED future, so this function's own future is a pointer however
/// much the signing, the request and the answer need: every provisioning arm of this crate
/// reaches an owning service through here, so the size of this future is paid by the future of
/// every arm that calls it and, through those, by the deployment walk that awaits them — and
/// the stack that walk shares with everything it runs is the scarce resource (the per-type arms
/// are boxed for the same reason). One allocation per in-process call is nothing beside the
/// request it carries.
#[allow(clippy::too_many_arguments)]
pub(super) async fn dispatch(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    method: &'static str,
    uri: &str,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
    answered: &[&str],
) -> Result<(u16, BTreeMap<String, String>, Vec<u8>), String> {
    Box::pin(dispatched(
        ctx,
        signing_name,
        region,
        method,
        uri,
        headers,
        body,
        answered,
    ))
    .await
}

/// The call [`dispatch`] boxes: everything that function documents, done here so that its own
/// future holds only the pointer to this one.
#[allow(clippy::too_many_arguments)]
async fn dispatched(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    signing_name: &str,
    region: &str,
    method: &'static str,
    uri: &str,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
    answered: &[&str],
) -> Result<(u16, BTreeMap<String, String>, Vec<u8>), String> {
    let host = format!("{signing_name}.{region}.amazonaws.com");
    let mut request = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", host);
    for (name, value) in &headers {
        request = request.header(*name, value);
    }
    let mut request = request.body(body).map_err(|error| error.to_string())?;

    let (access_key_id, secret_access_key) = callback_credentials(ctx).await?;
    sign_callback_request(
        &mut request,
        signing_name,
        region,
        &access_key_id,
        &secret_access_key,
    )?;

    let (parts, body) = request.into_parts();
    let request = ::http::Request::from_parts(
        parts,
        ::aws_smithy_types::body::SdkBody::from(::bytes::Bytes::from(body)),
    );
    let mut request = ::aws_smithy_runtime_api::http::Request::try_from(request)
        .map_err(|error| error.to_string())?;
    // WHO is making this call, and as WHOSE identity, for the record the CALLED service
    // writes of it: a call this service made while carrying out a caller's own stack
    // operation is recorded with `invokedBy` naming this service, under the identity the
    // deployment acts as — a session of the stack's service role where it names one, and the
    // caller's own principal where it does not (`::service_common::invoking_service`). Stated
    // on every wire a resource provider reaches an owning service over, because it is the
    // same fact on each.
    ::service_common::invoking_service::stamp(
        &mut request,
        crate::service::management_events::EVENT_SOURCE,
        crate::state::service_role::acting_session(),
    );
    // The connector is a cloneable handle to the router, so the task owns everything it
    // needs and borrows nothing of this request's context. It is taken from the CALLBACK, so
    // the chain's recursion depth is stamped on the request exactly as it is for a call made
    // here (`smithy_server_runtime::CallbackRecursionDepth`).
    let connector = ctx.callback().http_connector();
    // ABORTED WITH THE CALLER: the task's handle is held in a guard that aborts it when
    // dropped, so a request that goes away — a client that disconnected, a wait that ran out
    // — takes the work it started with it instead of leaving it running (and spawning
    // further levels of its own).
    let mut served = AbortedWithTheCaller(::tokio::spawn(async move {
        ::aws_smithy_runtime_api::client::http::HttpConnector::call(&connector, request).await
    }));
    let response = served
        .answered()
        .await
        // The task was cancelled or panicked: nothing answered, which is what the caller is
        // told. A panic in another service's handler is that service's own fault and is not
        // swallowed — it is reported as the failure of this call.
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;
    let status = response.status().as_u16();
    let reported = answered
        .iter()
        .filter_map(|name| {
            response
                .headers()
                .get(*name)
                .map(|value| ((*name).to_string(), value.to_string()))
        })
        .collect();
    let payload = response
        .body()
        .bytes()
        .ok_or("the in-process answer carried a streaming body")?
        .to_vec();
    Ok((status, reported, payload))
}

/// One in-process call's task, held so that dropping this guard ABORTS it.
///
/// `tokio::spawn` detaches: dropping a `JoinHandle` leaves the task running, and for a call
/// that re-enters this walk that means a request nobody is waiting for any more goes on
/// deploying (and spawning further levels). The guard makes the task's lifetime the caller's:
/// the awaiting future owns it, and whatever drops that future — a disconnected client, a
/// ceiling that ran out, a cancelled operation — stops the work it set off.
pub(super) struct AbortedWithTheCaller<T>(pub(super) ::tokio::task::JoinHandle<T>);

impl<T> AbortedWithTheCaller<T> {
    /// What the task answered, awaited through the handle the guard holds (a `JoinHandle` is
    /// `Unpin`, so it is polled in place and the guard keeps ownership until the answer or the
    /// cancellation).
    pub(super) async fn answered(&mut self) -> Result<T, ::tokio::task::JoinError> {
        (&mut self.0).await
    }
}

impl<T> Drop for AbortedWithTheCaller<T> {
    fn drop(&mut self) {
        // A task that has already answered is finished, and aborting a finished task does
        // nothing — so this is the cancellation path only.
        self.0.abort();
    }
}

/// SigV4-sign one in-process request to another emulated service, in place.
///
/// The settings are the ones the emulator's own verifier re-signs with
/// (`vendor/server/src/request_authentication.rs`), so the signature this produces is the
/// one that verifier computes over the same request — which is what lets a stack create a
/// resource with request authentication ON. Public so a test can hold it to exactly that
/// (`tests/all/callback_signature.rs`).
pub fn sign_callback_request(
    request: &mut ::http::Request<Vec<u8>>,
    signing_name: &str,
    region: &str,
    access_key_id: &str,
    secret_access_key: &str,
) -> Result<(), String> {
    use ::aws_sigv4::http_request::{
        sign, PayloadChecksumKind, SignableBody, SignableRequest, SigningSettings,
    };

    let identity: ::aws_smithy_runtime_api::client::identity::Identity =
        ::aws_credential_types::Credentials::builder()
            .provider_name("aws-emulator-cloudformation")
            .access_key_id(access_key_id)
            .secret_access_key(secret_access_key)
            .build()
            .into();
    let mut settings = SigningSettings::default();
    settings.payload_checksum_kind = PayloadChecksumKind::NoHeader;
    settings.excluded_headers = None;
    let params = ::aws_sigv4::sign::v4::SigningParams::builder()
        .identity(&identity)
        .region(region)
        .name(signing_name)
        .settings(settings)
        .time(SystemTime::now())
        .build()
        .map_err(|error| error.to_string())?;
    let body = request.body().clone();
    let signable_headers: Vec<(String, String)> = request
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                value.to_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    let signable = SignableRequest::new(
        request.method().as_str(),
        request.uri().to_string(),
        signable_headers
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
        SignableBody::Bytes(&body),
    )
    .map_err(|error| error.to_string())?;
    let (instructions, _signature) = sign(signable, &params.into())
        .map_err(|error| error.to_string())?
        .into_parts();
    instructions.apply_to_request_http1x(request);
    Ok(())
}

/// The credentials a callback signs with: the emulator's own, through the provider the
/// framework hands every handler — which falls back to its placeholder pair when the
/// router vends none (request authentication off, where nothing verifies a signature).
pub(super) async fn callback_credentials(
    ctx: &smithy_server_runtime::OperationContext<'_>,
) -> Result<(String, String), String> {
    use ::aws_credential_types::provider::ProvideCredentials;

    let credentials = ctx
        .callback()
        .aws_credentials_provider()
        .provide_credentials()
        .await
        .map_err(|error| error.to_string())?;
    Ok((
        credentials.access_key_id().to_string(),
        credentials.secret_access_key().to_string(),
    ))
}

#[cfg(test)]
mod request_text_tests {
    use super::*;

    /// RULE: a value reaches the called operation as the text it is — the five predefined
    /// entities escaped, and whitespace at the value's own edges STATED as a character
    /// reference, since that is the whitespace an XML reader may otherwise drop as layout.
    #[test]
    fn a_leaf_states_the_whitespace_at_a_values_edges() {
        // (case, the value, the element the request carries)
        let rows: &[(&str, &str, &str)] = &[
            (
                "no edge whitespace: the value as it stands",
                "a-name",
                "<Name>a-name</Name>",
            ),
            (
                "a newline-terminated document, as a client's own key file is",
                "-----BEGIN-----\nbody\n-----END-----\n",
                "<Name>-----BEGIN-----\nbody\n-----END-----&#xA;</Name>",
            ),
            (
                "whitespace at both edges, each character stated",
                " \tvalue\r\n",
                "<Name>&#x20;&#x9;value&#xD;&#xA;</Name>",
            ),
            (
                "interior whitespace, which no formatter put there",
                "two words\nand a line",
                "<Name>two words\nand a line</Name>",
            ),
            (
                "markup in the value, escaped as the entity it is",
                "a & b <c>",
                "<Name>a &amp; b &lt;c&gt;</Name>",
            ),
            (
                "a value that is whitespace throughout: every character is at an edge",
                "  ",
                "<Name>&#x20;&#x20;</Name>",
            ),
            ("the empty value", "", "<Name></Name>"),
        ];

        for (case, value, expected) in rows {
            let rendered = xml_leaf("Name", value);
            assert_eq!(
                &rendered, expected,
                "case {case:?}: expected {expected:?}, got {rendered:?}"
            );
        }
    }

    /// RULE: an instant CloudFormation publishes as a return value carries exactly three
    /// fractional digits, whatever precision the owning service wrote; text that is no UTC
    /// instant travels exactly as that service wrote it.
    #[test]
    fn a_published_instant_carries_milliseconds() {
        // (case, what the owning service answered, what the stack publishes)
        let rows: &[(&str, &str, &str)] = &[
            (
                "microseconds, truncated to the milliseconds",
                "2026-11-16T05:27:03.959597Z",
                "2026-11-16T05:27:03.959Z",
            ),
            (
                "no fraction at all",
                "2026-11-16T05:27:03Z",
                "2026-11-16T05:27:03.000Z",
            ),
            (
                "fewer than three digits, padded",
                "2026-11-16T05:27:03.9Z",
                "2026-11-16T05:27:03.900Z",
            ),
            (
                "exactly three digits, unchanged",
                "2026-11-16T05:27:03.123Z",
                "2026-11-16T05:27:03.123Z",
            ),
            (
                "nanoseconds, truncated to the milliseconds",
                "2026-11-16T05:27:03.123456789Z",
                "2026-11-16T05:27:03.123Z",
            ),
            (
                "an offset rather than Z: not an instant this re-renders",
                "2026-11-16T05:27:03.959597+00:00",
                "2026-11-16T05:27:03.959597+00:00",
            ),
            (
                "a date with no time at all",
                "2026-11-16Z",
                "2026-11-16Z",
            ),
            (
                // An opaque identifier a service minted is text that ends in `Z` and may hold
                // a `T` without naming any instant; re-rendering one would publish an
                // identifier no read of that service resolves.
                "a namespace-prefixed identifier ending in Z",
                "cf_8TnQvrLkMaZpdWbxjEyCo3UhZ",
                "cf_8TnQvrLkMaZpdWbxjEyCo3UhZ",
            ),
            (
                // ...and one whose tail reads like a fraction of a second all the same.
                "an identifier whose tail reads like a fraction",
                "dt_1TbKq.250Z",
                "dt_1TbKq.250Z",
            ),
            ("no instant at all", "READY", "READY"),
        ];

        for (case, reported, expected) in rows {
            let published = published_instant(reported);
            assert_eq!(
                &published, expected,
                "case {case:?}: expected {expected:?}, got {published:?}"
            );
        }
    }

    /// RULE: a list member whose entries are structures is read as the DOCUMENTS the answering
    /// service wrote — an element with no child elements is its text, an element whose children
    /// are all the protocol's own list entries is the list of them, and every other element is
    /// the object of its children — so every level of an entry is answered rather than its
    /// scalar members alone.
    ///
    /// The rows differ along what the rule generalises over: how deeply an entry nests, whether
    /// a nested member is a structure or a list, how many entries the list carries, and the two
    /// ways a list can be absent.
    #[test]
    fn a_list_entry_is_read_as_the_document_it_spells() {
        // (case, the answer, the entries read out of `DefaultActions`)
        let rows: &[(&str, &str, Value)] = &[
            (
                "one entry of scalar members",
                "<DefaultActions><member><Type>forward</Type>\
                 <TargetGroupArn>arn:tg</TargetGroupArn></member></DefaultActions>",
                ::serde_json::json!([{ "Type": "forward", "TargetGroupArn": "arn:tg" }]),
            ),
            (
                "an entry carrying a nested STRUCTURE whose own member is a list of structures",
                "<DefaultActions><member><Type>forward</Type><ForwardConfig><TargetGroups>\
                 <member><TargetGroupArn>arn:tg</TargetGroupArn><Weight>1</Weight></member>\
                 </TargetGroups></ForwardConfig></member></DefaultActions>",
                ::serde_json::json!([{
                    "Type": "forward",
                    "ForwardConfig": {
                        "TargetGroups": [{ "TargetGroupArn": "arn:tg", "Weight": "1" }],
                    },
                }]),
            ),
            (
                "an entry carrying a list of SCALARS",
                "<DefaultActions><member><Type>fixed-response</Type><Values><member>/a</member>\
                 <member>/b</member></Values></member></DefaultActions>",
                ::serde_json::json!([{
                    "Type": "fixed-response",
                    "Values": ["/a", "/b"],
                }]),
            ),
            (
                "two entries, each read on its own",
                "<DefaultActions><member><Type>authenticate-oidc</Type></member>\
                 <member><Type>forward</Type></member></DefaultActions>",
                ::serde_json::json!([{ "Type": "authenticate-oidc" }, { "Type": "forward" }]),
            ),
            (
                "an entry whose member is empty, which is that member's empty value",
                "<DefaultActions><member><Type>forward</Type><Order/></member></DefaultActions>",
                ::serde_json::json!([{ "Type": "forward", "Order": "" }]),
            ),
            (
                "a list the answer carries empty",
                "<DefaultActions></DefaultActions>",
                ::serde_json::json!([]),
            ),
            (
                "a list the answer does not carry at all",
                "<Listeners><member><Port>8080</Port></member></Listeners>",
                ::serde_json::json!([]),
            ),
        ];

        for (case, answered, expected) in rows {
            let read = Value::Array(xml_member_documents(answered, "DefaultActions"));
            assert_eq!(
                &read, expected,
                "case {case:?}: expected {expected}, got {read}"
            );
        }
    }
}
