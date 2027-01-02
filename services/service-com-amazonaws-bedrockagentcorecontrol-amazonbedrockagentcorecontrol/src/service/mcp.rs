// SPDX-License-Identifier: CC0-1.0

//! The MCP wire surface a gateway publishes: the endpoint `CreateGateway` hands back in
//! `gatewayUrl`, and what answers on it.
//!
//! # Not a modelled operation
//!
//! Every operation in this service's model is control plane: it creates, reads, updates
//! and deletes gateways and the targets configured on them. What an MCP client then does
//! with the URL `CreateGateway` / `GetGateway` hand back is the Model Context Protocol
//! itself — a JSON-RPC 2.0 `POST` to that URL, whose path ends in the fixed `/mcp`
//! transport path of the gateway's protocol ([`crate::state::GATEWAY_MCP_PATH`], which
//! [`crate::state::published_gateway_url`] publishes as part of the endpoint), carrying
//! `initialize`, `tools/list` and
//! `tools/call`. None of those is a modelled operation and none carries an `X-Amz-Target`:
//! they are addressed by host, path and method, so nothing in the generated routing table
//! can name them and they are reached through the seams
//! [`crate::service::EmulatedService`] has for a request the model's routing key cannot
//! name.
//!
//! # The one published address, and the other one this emulator answers on
//!
//! A gateway PUBLISHES the endpoint AWS assigns it — its own endpoint host, carrying the
//! transport path of its protocol ([`crate::state::published_gateway_url`]) — and this
//! emulator also answers that gateway at an address of its OWN, its endpoint with the
//! gateway named in the path ([`crate::state::GATEWAY_PLANE_SEGMENT`]), for a client that
//! resolves nothing but the endpoint it is already talking to. [`AddressedGateway`] reads
//! both, so either address reaches the gateway behind it.
//!
//! What follows the address is the transport path, read IDEMPOTENTLY
//! ([`crate::state::addresses_transport_path`]): the published URL already carries it, so a
//! client that joins the transport path onto the URL it holds reaches the same endpoint
//! rather than a resource the address does not publish.
//!
//! A gateway's TARGETS are published under the same origin as that transport path
//! ([`passthrough`]), so a client composes a target's path onto the ORIGIN of the URL it
//! holds. Where a client composes that path onto an address of this emulator's own, whose
//! origin carries no gateway, the address it builds is this emulator's own endpoint with
//! the target's path alone, and the gateway it names is the one that publishes that target
//! ([`gateway_publishing_target_path`]).
//!
//! # What is served
//!
//! * `initialize` — the protocol version this surface speaks and the one capability it
//!   has, `tools`.
//! * `tools/list` — the tools of the gateway's `READY` targets, aggregated under the
//!   qualified name a gateway reports them as, `<targetName>___<toolName>`
//!   ([`crate::state::qualified_tool_name`]). A target's tools are the ones it DECLARES —
//!   the inline tool schema of a Lambda MCP target, and the operations of the OpenAPI schema
//!   a target carries ([`open_api_schema`]) — and, for a target configured over an
//!   API Gateway REST API stage, the operations of that api its configuration exposes,
//!   projected from the api itself ([`rest_api_stage`]), and, for a target backed by a
//!   built-in connector, the operations of the service that connector integrates which its
//!   configuration selects ([`connector`]). A target whose schema lives in S3, and every
//!   other target shape, declares none here, so nothing is listed for it.
//! * `tools/call` — validated against the schema the called tool is DECLARED with
//!   ([`missing_required_arguments`], and for a CONNECTOR tool the parameters its target
//!   pins and what each advertised property admits, [`connector::ConnectorTool`]) and then
//!   translated into the call the called tool's
//!   TARGET is reached by, through the in-process callback into this same emulator: an
//!   invocation of a Lambda target's own `lambdaArn`
//!   ([`crate::state::invoke_lambda_tool`]), the request the method describes at the
//!   stage of a REST-API-stage target ([`rest_api_stage::invoke`]), the request the
//!   operation describes at the server an OpenAPI-schema target's schema declares
//!   ([`open_api_schema::invoke`]), and the operation a
//!   connector target's connector names ([`connector::invoke`]). The tool's result is
//!   what the target answered, in the JSON envelope a tool result carries
//!   ([`payload_text`]); an invocation that did not produce one is reported as a tool
//!   error, never as a result nothing produced, and carries nothing of the target's own
//!   failure detail ([`TOOL_INVOCATION_FAILED`]). A target that ANSWERED and did not serve
//!   the call is reported as the tool error that answer calls for: for a STAGE and for the api
//!   an OPENAPI-schema target describes, the fixed
//!   text an upstream HTTP failure is relayed by, carrying the status it answered and the
//!   body it carried ([`relayed_answer`]), because that answer — the authorization it
//!   refused the gateway's role among it — is what the caller has to act on, and, for the
//!   service behind a CONNECTOR, the exception a failed dependency is named by followed by
//!   the error code and sentence that service stated ([`dependency_failure`]).
//! * `ping` — the JSON-RPC liveness call, an empty result.
//!
//! Where the gateway names a POLICY ENGINE whose mode enforces its decision, that engine's
//! policies decide every `tools/call` before any target is reached, and decide again over the
//! output of a tool that ran ([`policy_engine`]): a call they deny runs nothing and is
//! answered with the JSON-RPC error a denied tool call carries, and an output they withhold is
//! not handed back at all. A policy whose statement names the IAM identity it decides about
//! decides only the calls THAT identity signs, so the principal a request speaks for is read
//! for the decision exactly as every other refusal of this endpoint reads it
//! ([`crate::service::authorization::request_principal`]). Where a statement in force holds
//! under a guardrails block, taking that decision CALLS a guardrail check, which the gateway
//! makes as its own role — so the role's own permission to run it is decided first, and a call
//! whose evaluation it may not perform is refused before anything is evaluated
//! ([`guardrail_authorization`]).
//!
//! A JSON-RPC notification is answered `202` with no body, as a request that expects no
//! response must be.
//!
//! # The two transports one response may travel as
//!
//! MCP's streamable-HTTP transport lets a server answer a `POST` either as a single JSON
//! document or as an event stream, and a client states which of them it can read in its
//! `Accept` header. A client that accepts `text/event-stream` is answered as one
//! ([`accepts_event_stream`], [`event_stream_response`]): the JSON-RPC message is the
//! `data` of one SSE event, so a client that negotiated the stream reads the same message
//! off the transport it asked for. A refusal at the DOOR — the caller the endpoint did not
//! authenticate — is answered before any session is negotiated, so it travels as the single
//! JSON document it is, and so does a failure of the ENDPOINT that is no JSON-RPC message at
//! all.
//!
//! # The two error envelopes
//!
//! A failure of the JSON-RPC exchange itself — a method this surface does not serve,
//! parameters it cannot read — is a JSON-RPC `error` object, which is what an MCP client
//! branches on, and so is the refusal of a caller the endpoint did not AUTHENTICATE
//! ([`unauthenticated`]): the transport path a gateway publishes speaks JSON-RPC, so a client
//! that reaches it holds a request id to correlate the refusal with and an `error.code` to
//! branch on. A failure of the ENDPOINT that is not about the caller's credential — a host no
//! gateway publishes, a path it does not serve, a method the transport is not addressed with —
//! is the AWS error envelope of this service's `restJson1` protocol, because that is the layer
//! it happens at, and so is every refusal on an address of the gateway that speaks no JSON-RPC
//! at all (a passthrough target's path, the inference surface).

use std::sync::Arc;
use std::time::SystemTime;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use aws_smithy_types::body::SdkBody;
use serde_json::{json, Map, Value};
use smithy_server_runtime::{http, BoxFuture, ErasedOperation, OperationContext, Service};

use crate::ops::types::{
    ApiGatewayTargetConfiguration, ApiSchemaConfiguration, HttpTargetConfiguration,
    McpTargetConfiguration, SchemaDefinition, TargetConfiguration, ToolDefinition,
};
use crate::state;

/// The tools a target over an API GATEWAY REST API STAGE contributes, and the request a
/// call of one of them makes at that stage; in a file of its own.
mod rest_api_stage;

/// The tools a target backed by a BUILT-IN CONNECTOR contributes, and the AWS call a call of
/// one of them makes; in a file of its own.
mod connector;

/// The tools a target carrying an OPENAPI SCHEMA contributes, and the request a call of one of
/// them makes at the api that schema describes; in a file of its own.
mod open_api_schema;

/// What a write of a connector-backed target is REFUSED for, reached where the handlers
/// reach the rest of this service's refusals: the catalogue of what each built-in connector
/// provides lives with the projection above, so the create and the update judge a
/// configuration against the one reading of it.
pub(crate) use connector::connector_configuration_refusal;

/// The ONE in-process caller every call a gateway makes on a target's behalf goes out by:
/// the session of the gateway's role it presents, and what the called endpoint answered.
///
/// `pub(crate)` because the gateway's fetch of a target's TOOL DEFINITIONS
/// (`crate::state::fetch_tool_definitions`) is one of those calls: it reads the target's own
/// endpoint as the credential provider the target configures, so it goes out by this seam
/// rather than by a second reading of the transport and of what an answer means.
pub(crate) mod role_signed_call;

/// The INTERCEPTORS a gateway runs around a call on this surface: what each configured
/// interceptor is handed and what the gateway does with what it answers; in a file of its
/// own.
mod interceptors;

/// The headers a gateway PROPAGATES to a target — which ones a target admits, and the field
/// of an invocation's client context they travel in; in a file of its own.
mod propagated_headers;

/// The INFERENCE surface a gateway's inference targets publish beside its transport path:
/// the models they serve and the completion a client posts; in a file of its own.
mod inference;

/// The request a gateway FORWARDS to an HTTP PASSTHROUGH target, on the path that target
/// publishes beside the gateway's own transport path; in a file of its own.
mod passthrough;

/// The POLICY ENGINE a gateway carries: the authorization decision a `tools/call` is taken
/// under, and what a call its policies deny is answered with; in a file of its own. It also
/// holds the create-time reading of a statement's guardrail conditions
/// ([`policy_engine::guardrail_condition_defect`]), which `CreatePolicy` asks: the statement is
/// judged by the very reader that would evaluate it, so a condition the engine could never
/// evaluate is refused rather than stored.
pub(crate) mod policy_engine;

/// What the built-in guardrail provider answers when a policy's guardrails block calls one of
/// its checks on the content a call carries; in a file of its own.
mod guardrail_assessment;

/// Whether the gateway's own role may RUN the check a policy's guardrails block calls, which
/// is what the policy engine evaluates that block with; in a file of its own.
mod guardrail_authorization;

/// The media type JSON-RPC travels as on this wire when the client did not negotiate the
/// event stream, and the one every endpoint-level answer carries.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The media type MCP's streamable-HTTP transport carries a server-to-client message as,
/// and the one a client negotiates by accepting it.
const EVENT_STREAM_CONTENT_TYPE: &str = "text/event-stream";

/// The SSE event type an MCP message is framed under on that transport.
const EVENT_STREAM_MESSAGE_EVENT: &str = "message";

/// The JSON-RPC version every request and response on this wire declares (JSON-RPC 2.0
/// §4: "A String specifying the version of the JSON-RPC protocol. MUST be exactly
/// "2.0"").
const JSONRPC_VERSION: &str = "2.0";

/// The MCP protocol revision this surface speaks, which `initialize` answers with and the
/// recorded client declares in its `MCP-Protocol-Version` header.
///
/// Read by the gateway's own MCP CLIENT as well — the tool-definition fetch a target's
/// status is decided by (`crate::state::fetch_tool_definitions`) declares the revision it
/// asks for — so the two halves of the protocol this crate speaks cannot name two
/// revisions.
pub(crate) const MCP_PROTOCOL_VERSION: &str = "2025-03-26";

/// The version reported in `initialize`'s `serverInfo`, which the MCP `Implementation`
/// object requires beside the name. A gateway publishes no version of its own anywhere in
/// this service's model, so this is the version of the surface serving it; the NAME is the
/// gateway's own.
const SERVER_VERSION: &str = "1.0.0";

/// JSON-RPC 2.0 §5.1 error codes: the reserved ones this surface answers with.
const PARSE_ERROR: i64 = -32700;
/// See [`PARSE_ERROR`].
const INVALID_REQUEST: i64 = -32600;
/// See [`PARSE_ERROR`].
const METHOD_NOT_FOUND: i64 = -32601;
/// See [`PARSE_ERROR`].
const INVALID_PARAMS: i64 = -32602;

/// The MCP methods this surface serves.
const METHOD_INITIALIZE: &str = "initialize";
/// See [`METHOD_INITIALIZE`].
const METHOD_PING: &str = "ping";
/// See [`METHOD_INITIALIZE`].
const METHOD_TOOLS_LIST: &str = "tools/list";
/// See [`METHOD_INITIALIZE`].
const METHOD_TOOLS_CALL: &str = "tools/call";

/// The one method this surface is addressed with. MCP's HTTP transport reaches a server's
/// JSON-RPC endpoint with `POST`; the `GET` of its streaming transport opens a
/// server-to-client event stream, which this surface does not serve, and the transport
/// states `405` for a `GET` a server does not support.
const ALLOWED_METHOD: &str = "POST";

/// This service's `restJson1` error codes for a failure of the endpoint itself. Both are
/// modelled errors of the gateway's control plane
/// (`smithy_query operation=GetGateway,CreateGateway`), reported here at the same statuses
/// the model gives them.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
/// See [`RESOURCE_NOT_FOUND`].
const UNAUTHORIZED: &str = "UnauthorizedException";
/// See [`RESOURCE_NOT_FOUND`].
const INTERNAL_SERVER: &str = "InternalServerException";

/// The wire error code this emulator answers with for a surface nobody has implemented
/// yet ([`crate::scaffolded`]).
const NOT_IMPLEMENTED: &str = "NotImplemented";

/// What a request that addresses no gateway endpoint of this emulator is told. It carries
/// nothing from the request: a caller branches on the status and the code.
const NO_GATEWAY_HERE: &str = "No READY gateway of this account serves this endpoint";

/// What a request to a path on a gateway host that publishes nothing is told.
const NO_SUCH_PATH: &str = "This gateway serves no resource at this path";

/// What a request the gateway's inbound authorizer refuses is told.
const NOT_AUTHORIZED: &str = "Unauthorized";

/// The JSON-RPC error code a gateway's MCP endpoint refuses an unauthenticated caller with.
///
/// `-32001` lies in the `-32099`..`-32000` band JSON-RPC 2.0 §5.1 leaves to an implementation
/// for the errors of its own server, which is where a failure of the endpoint's own
/// authentication belongs — a different class from the `tools/call` an authorization decision
/// denies, so a client can tell "present a credential" from "you may not do that".
const AUTHENTICATION_ERROR: i64 = -32001;

/// The sentence that error carries: it names nothing of the request and nothing of which half
/// of a credential was missing or wrong, so the caller learns only that the endpoint did not
/// authenticate it.
const AUTHENTICATION_ERROR_MESSAGE: &str = "Authentication error - Invalid credentials";

/// The refusal a request that presents NO credential is answered with.
///
/// Nothing authenticated the caller, which is a 401 and not a 403: a 401 tells a client to
/// present a credential and retry, where a 403 tells it the credential it presented is not
/// allowed to make the call.
///
/// WHICH ENVELOPE carries it is the envelope the ADDRESS speaks. A request on the transport
/// path a gateway's MCP protocol publishes is a JSON-RPC exchange, and the only thing an MCP
/// client parses off that wire is a JSON-RPC message: so the refusal is the JSON-RPC error
/// object ([`AUTHENTICATION_ERROR`]) under the id the request itself carried
/// ([`request_message_id`]), which is what lets the client correlate it with the call it made
/// and branch on the failure class. Every other address a gateway endpoint answers — a
/// passthrough target's path, the inference surface — speaks no JSON-RPC, so the refusal there
/// stays the AWS error envelope of this service's protocol.
///
/// `pub(super)` because the gateway's authorizer is not the only layer that reaches this
/// verdict about such a request: the emulator's authentication layer turns a request
/// presenting nothing away before this surface runs, and the seam that restates that verdict
/// for this address space answers it with THIS refusal
/// ([`super::gateway_refusal`]), so one request cannot be refused two ways.
pub(super) fn unauthenticated(req: &RtRequest) -> RtResponse {
    if addresses_mcp_transport(req) {
        return jsonrpc_error(
            // The refusal is made at the door, before any MCP session is negotiated, so it
            // travels as the single JSON document a JSON-RPC response is.
            Transport::Json,
            401,
            request_message_id(req),
            AUTHENTICATION_ERROR,
            AUTHENTICATION_ERROR_MESSAGE,
        );
    }
    aws_error(401, UNAUTHORIZED, NOT_AUTHORIZED)
}

/// Whether `req` addresses the transport path of a gateway's MCP protocol — the one address a
/// gateway endpoint serves a JSON-RPC exchange on, read exactly as the surface serving it reads
/// one ([`AddressedGateway::addresses_mcp_path`]), so the refusal and the surface cannot
/// disagree about which address speaks JSON-RPC.
fn addresses_mcp_transport(req: &RtRequest) -> bool {
    AddressedGateway::of(req, ::service_common::request_path(req.uri()))
        .is_some_and(|addressed| addressed.addresses_mcp_path())
}

/// The id the JSON-RPC message in `req`'s body was sent under, or `Null` for a body that
/// carries none — a body that is no JSON-RPC request object at all included, since a refusal at
/// the door is answered without reading the exchange.
fn request_message_id(req: &RtRequest) -> Value {
    let body = req.body().bytes().unwrap_or_default();
    ::serde_json::from_slice::<Value>(body)
        .ok()
        .map(|message| message_id(&message))
        .unwrap_or(Value::Null)
}

/// The id a JSON-RPC message is answered under: the `id` it carries when that is one of the
/// types JSON-RPC 2.0 §4 admits for it, else `Null` ("If there was an error in detecting the
/// id in the Request object […] it MUST be Null", §5).
fn message_id(message: &Value) -> Value {
    message
        .get("id")
        .filter(|id| id.is_string() || id.is_number())
        .cloned()
        .unwrap_or(Value::Null)
}

/// The auth schemes a request to a published gateway endpoint is verified under.
///
/// SigV4 is the only scheme this service's model declares. This is NOT a modelled
/// operation, so there is no modelled operation for the router to read schemes off:
/// without this the router would find no scheme for such a request and could not verify
/// the credential it carries. Whether a presented signature is CORRECT is the emulator's
/// own check, never this service's.
const DATA_PLANE_AUTH_SCHEMES: &[&str] = &[::emulator_server::aws_credentials::SIGV4_SCHEME];

/// The longest run of a caller's own text any message here quotes back.
const MAX_QUOTED_LEN: usize = 128;

/// One gateway's MCP surface, as the one [`ErasedOperation`] the service holds for it.
///
/// Owns the shared engine exactly as a generated operation does, so every answer is
/// computed from the SAME per-service store the control plane's handlers write: the tools
/// a gateway lists are the tools of the targets `CreateGatewayTarget` persisted on it, and
/// a gateway `DeleteGateway` removed serves nothing.
pub struct GatewayMcpSurface<Eng> {
    engine: Arc<Eng>,
}

impl<Eng> GatewayMcpSurface<Eng> {
    /// Build the surface from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for GatewayMcpSurface<Eng> {
    fn run<'r>(
        &'r self,
        _svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move { self.serve(req, ctx).await })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        Some(DATA_PLANE_AUTH_SCHEMES)
    }
}

impl<Eng: Send + Sync + 'static> GatewayMcpSurface<Eng> {
    /// Serve one request to a published gateway endpoint.
    ///
    /// The address names the gateway, the path names the MCP surface, and the JSON-RPC
    /// body names the interaction — which is how an MCP server is addressed; there is no
    /// operation name on this wire.
    pub async fn serve(&self, req: &RtRequest, ctx: &OperationContext<'_>) -> RtResponse {
        let path = ::service_common::request_path(req.uri());
        // Which gateway the address names: the gateway's own endpoint host or the path of
        // this emulator's own endpoint that names the gateway ([`AddressedGateway::of`]),
        // and — for an address a client composed from the ORIGIN of the URL it holds — the
        // gateway that publishes the resource that path names
        // ([`gateway_publishing_target_path`],
        // [`inference::gateway_publishing_inference_path`]).
        let addressed = AddressedGateway::of(req, path).or_else(|| {
            gateway_publishing_target_path(&*self.engine, path)
                .or_else(|| inference::gateway_publishing_inference_path(&*self.engine, path))
                .map(|gateway_id| AddressedGateway {
                    gateway_id,
                    region: None,
                    transport_path: path,
                })
        });
        let Some(addressed) = addressed else {
            // Unreachable: the service claims a request for this surface only when its
            // address IS a gateway endpoint of this emulator. Answering the envelope
            // rather than panicking keeps the handler total.
            return aws_error(404, RESOURCE_NOT_FOUND, NO_GATEWAY_HERE);
        };
        // The resources a gateway endpoint publishes: its own protocol's transport path, the
        // inference surface its inference targets route ([`inference`]), and one path per
        // passthrough target it forwards ([`passthrough`]). WHICH of them a path addresses is
        // decided against the gateway's own targets below; what is settled here is the one
        // answer that depends on the path alone, so a non-`POST` on the MCP endpoint is told
        // which method addresses it whatever the gateway holds.
        let mcp_path = addressed.addresses_mcp_path();
        if mcp_path && req.method() != ALLOWED_METHOD {
            let mut answer = aws_error(
                405,
                RESOURCE_NOT_FOUND,
                &format!("This MCP endpoint is addressed with {ALLOWED_METHOD}"),
            );
            answer.headers_mut().insert("allow", ALLOWED_METHOD);
            return answer;
        }

        let Some(store) = state::service_state(&*self.engine) else {
            return aws_error(500, INTERNAL_SERVER, "the gateway store is unavailable");
        };
        // The gateway is read at THIS instant, with the transitions the clock already
        // made due materialised first: the `CREATING` -> `READY` the create owed it, and
        // the removal an accepted deletion owed it. That is what makes a client which
        // polled until `READY` able to drive the endpoint, and a deleted gateway stop
        // serving. The snapshot is owned, so the store's lock is released before the
        // tool call below reaches Lambda.
        let now = SystemTime::now();
        let serving = {
            let mut store = store.lock();
            store.expire_deleted_gateways_and_targets(now);
            store.expire_deleted_policy_engines_and_policies(now);
            let record = match addressed.region {
                Some(region) => store.gateway_on_endpoint_host(region, &addressed.gateway_id),
                None => store.gateway_by_id(&addressed.gateway_id),
            };
            record.map(|gateway| {
                let attached = policy_engine::attached(&store, gateway, now);
                ServingGateway::of(gateway, now, attached)
            })
        };
        let Some(gateway) = serving.filter(ServingGateway::serves) else {
            return aws_error(404, RESOURCE_NOT_FOUND, NO_GATEWAY_HERE);
        };

        // Which of the gateway's own resources the path addresses, in the order their
        // addresses are read: the endpoint's own transport path, then the inference surface
        // its targets declare paths for, then the path of one of its passthrough targets —
        // a target's NAME is the caller's, so it publishes nothing the endpoint itself
        // publishes. A path that is none of them addresses nothing here.
        let inference = match mcp_path {
            true => None,
            false => inference::addressed(&gateway.inference_targets, addressed.transport_path),
        };
        let forwarded = !mcp_path
            && inference.is_none()
            && passthrough::addresses_a_target(addressed.transport_path, state::GATEWAY_MCP_PATH);
        if !mcp_path && inference.is_none() && !forwarded {
            return aws_error(404, RESOURCE_NOT_FOUND, NO_SUCH_PATH);
        }
        if let Some(refusal) = gateway.refuse_unauthorized(req) {
            return refusal;
        }

        // A request on the INFERENCE surface carries no JSON-RPC exchange either: it is the
        // provider's own call, answered by the provider the addressed target routes to.
        if let Some(inference) = &inference {
            return inference::serve(&*self.engine, ctx, req, &gateway, inference).await;
        }

        // A request on a TARGET's own path is forwarded to the endpoint that target names,
        // and the answer to it is what the caller reads: there is no JSON-RPC exchange on
        // that path to read or to decide a tool call over, but the gateway's interceptors
        // run around that forward exactly as they run around a call of the MCP surface,
        // under the HTTP flavour of their contract ([`interceptors::Flavour::Http`]).
        if forwarded {
            return passthrough::serve(
                &*self.engine,
                ctx,
                req,
                &gateway,
                addressed.transport_path,
                state::GATEWAY_MCP_PATH,
            )
            .await;
        }

        // Which transport the answer travels as is the client's own statement of what it
        // can read, so it is settled before any message is written.
        let transport = Transport::of(req);
        let body = req.body().bytes().unwrap_or_default();
        let message: Value = match ::serde_json::from_slice(body) {
            Ok(message) => message,
            Err(error) => {
                return jsonrpc_error(
                    transport,
                    400,
                    Value::Null,
                    PARSE_ERROR,
                    &format!("Parse error: {}", bounded(&error.to_string())),
                )
            }
        };

        // Every interceptor attached at the REQUEST point runs BEFORE the call is served,
        // in the order the gateway holds them: the body each one transforms is what the
        // next one — and the target — is handed, and an answer one returns is what the
        // caller reads, with nothing served behind it.
        //
        // The id the message arrived under is read first: an interception that cannot be
        // applied is reported under the id of the call it was applied to.
        let message_id = message_id(&message);
        let mut intercepted = interceptors::InterceptedRequest {
            http_method: req.method().to_string(),
            path: addressed.transport_path.to_string(),
            raw_body: String::from_utf8_lossy(body).to_string(),
            body: message,
            headers: request_headers(req),
            interceptor_headers: Map::new(),
        };
        // Every interceptor of THIS call is told the same thing about it, the id of the
        // gateway's own request included, so the context is built once for the call rather
        // than once per invocation.
        let context = gateway.interceptor_client_context();
        for interceptor in gateway
            .interceptors
            .iter()
            .filter(|interceptor| interceptor.runs_at(interceptors::POINT_REQUEST))
        {
            match interceptors::apply(
                ctx,
                interceptors::Flavour::Mcp,
                interceptor,
                &intercepted,
                None,
                Some(context.clone()),
            )
            .await
            {
                interceptors::Intercepted::Unchanged => {}
                interceptors::Intercepted::TransformedRequest(transformed) => {
                    if let Err(detail) = intercepted.apply(transformed) {
                        return interception_failure(&message_id, &detail);
                    }
                }
                // The interceptor answered the call itself, which is how it denies one:
                // the target is never reached. Nothing has been served, so the answer the
                // caller reads is what the interceptor stated over an empty one — and it is
                // an answer of this gateway like any other, so the RESPONSE point runs over
                // it.
                interceptors::Intercepted::TransformedResponse(transformed) => {
                    let mut answer = interceptors::InterceptedResponse {
                        status: ANSWERED_STATUS,
                        body: Value::Null,
                        streaming: transport == Transport::EventStream,
                    };
                    answer.apply(transformed);
                    return response_point(
                        ctx,
                        &gateway,
                        &intercepted,
                        answer,
                        transport,
                        &message_id,
                        &context,
                    )
                    .await;
                }
                interceptors::Intercepted::Failed { detail }
                | interceptors::Intercepted::InvalidOutput { detail } => {
                    return interception_failure(&message_id, &detail)
                }
            }
        }
        let message = intercepted.body.clone();

        let Some(request) = JsonRpcRequest::of(&message) else {
            return jsonrpc_error(
                transport,
                400,
                message.get("id").cloned().unwrap_or(Value::Null),
                INVALID_REQUEST,
                "Invalid Request: expected a JSON-RPC 2.0 request object carrying a method",
            );
        };
        // "A Notification is a Request object without an "id" member. […] The Server MUST
        // NOT reply to a Notification" (JSON-RPC 2.0 §4.1), so there is no response to
        // write and the exchange is simply accepted.
        let Some(id) = request.id else {
            return accepted();
        };

        let mut served_status = ANSWERED_STATUS;
        let served = match request.method {
            METHOD_INITIALIZE => jsonrpc_result_body(id, gateway.initialize_result()),
            METHOD_PING => jsonrpc_result_body(id, json!({})),
            METHOD_TOOLS_LIST => {
                let projected = gateway.projected_tools(ctx).await;
                let open_api = gateway.open_api_tools(ctx).await;
                jsonrpc_result_body(id, gateway.tools_list_result(&projected, &open_api))
            }
            METHOD_TOOLS_CALL => {
                let projected = gateway.projected_tools(ctx).await;
                let open_api = gateway.open_api_tools(ctx).await;
                // The call the gateway's policy engine decides, and its decision: taken
                // BEFORE any target is reached, because it is the authorization boundary
                // the call passes through, not a reading of what the target answered. WHO
                // calls is part of that call, read from the same place every other refusal
                // of this endpoint names the principal from, with no store guard held.
                let principal = super::authorization::request_principal(&*self.engine, ctx);
                let called = policy_engine::CalledTool::of(request.params, &principal);
                // Why the call is refused, where it is: a call whose policies call a
                // guardrail check the gateway's role may not run is refused for the
                // evaluation that could not be performed — the authorization comes BEFORE
                // the condition is evaluated, so nothing is decided on a check nothing was
                // allowed to call — and a call the policies themselves decided against is
                // refused for the reason that decision was taken for.
                let denial = match gateway.policy_evaluation_unauthorized(&*self.engine, &called) {
                    Some(message) => Some(message.to_string()),
                    None => gateway
                        .denied_by_policy(&called)
                        .map(|reason| policy_engine::tool_execution_denied(&reason)),
                };
                match (
                    gateway.tool_call(
                        request.params,
                        &projected,
                        &open_api,
                        &id,
                        &intercepted.carried_headers(),
                    ),
                    denial,
                ) {
                    // A call the TOOL's own contract refuses is a tool failure, which MCP
                    // reports inside the result; one the JSON-RPC exchange cannot read at
                    // all is a protocol failure.
                    (Err(ToolCallRefusal::Tool(message)), _) => {
                        jsonrpc_result_body(id, tool_error_result(message))
                    }
                    (Err(ToolCallRefusal::Protocol(message)), _) => {
                        jsonrpc_error_body(id, INVALID_PARAMS, &message)
                    }
                    // A call the policies deny runs nothing: it is answered with the
                    // refusal that decision calls for and the target is never reached.
                    (Ok(_), Some(message)) => {
                        jsonrpc_error_body(id, policy_engine::TOOL_EXECUTION_DENIED, &message)
                    }
                    (Ok(resolved), None) => {
                        let result = match resolved {
                            ResolvedCall::Lambda(call) => {
                                let outcome = state::invoke_lambda_tool(
                                    ctx,
                                    &call.lambda_arn,
                                    call.payload,
                                    Some(call.client_context),
                                )
                                .await;
                                tool_call_result(outcome)
                            }
                            ResolvedCall::RestStage(call) => {
                                let answer = rest_api_stage::invoke(
                                    &*self.engine,
                                    ctx,
                                    &gateway.region,
                                    &gateway.role_arn,
                                    &call,
                                    &intercepted.interceptor_headers,
                                )
                                .await;
                                stage_call_result(answer)
                            }
                            ResolvedCall::OpenApi(call) => {
                                let answer = open_api_schema::invoke(
                                    &*self.engine,
                                    ctx,
                                    &call,
                                    &intercepted.interceptor_headers,
                                )
                                .await;
                                api_call_result(answer)
                            }
                            ResolvedCall::Connector(call) => {
                                let answer = connector::invoke(
                                    &*self.engine,
                                    ctx,
                                    &gateway.region,
                                    &gateway.role_arn,
                                    &call,
                                    &intercepted.interceptor_headers,
                                )
                                .await;
                                connector_call_result(
                                    answer,
                                    call.service(),
                                    call.operation(),
                                    call.names_error_type_in_body(),
                                )
                            }
                        };
                        // The tool RAN; what the caller is handed back is the other half of
                        // the decision, taken over the output it produced.
                        match gateway.withheld_by_policy(&called, &result) {
                            Some(message) => {
                                served_status = policy_engine::OUTPUT_WITHHELD_STATUS;
                                jsonrpc_error_body(
                                    id,
                                    policy_engine::TOOL_EXECUTION_DENIED,
                                    &message,
                                )
                            }
                            None => jsonrpc_result_body(id, result),
                        }
                    }
                }
            }
            // Everything else, including a notification method that arrived WITH an id:
            // a request for something that has no response is no method to call.
            other => jsonrpc_error_body(
                id,
                METHOD_NOT_FOUND,
                &format!("Method not found: {}", bounded(other)),
            ),
        };

        // Every interceptor attached at the RESPONSE point then runs over the answer the
        // gateway has buffered for the caller, in the same order, and the answer each one
        // transforms is what the next one — and the caller — reads.
        let answer = interceptors::InterceptedResponse {
            status: served_status,
            body: served,
            streaming: transport == Transport::EventStream,
        };
        response_point(
            ctx,
            &gateway,
            &intercepted,
            answer,
            transport,
            &message_id,
            &context,
        )
        .await
    }
}

/// Run every interceptor attached at the RESPONSE point over the answer `answer` the gateway
/// has buffered for the caller, in the order the gateway holds them, and answer what they
/// left: the answer each one transforms is what the next one — and the caller — reads.
///
/// Every answer of this surface passes this point, including one a REQUEST interceptor
/// produced in place of serving the call: what the point runs over is the answer the gateway
/// is about to give, whoever produced it.
async fn response_point(
    ctx: &OperationContext<'_>,
    gateway: &ServingGateway,
    intercepted: &interceptors::InterceptedRequest,
    answer: interceptors::InterceptedResponse,
    transport: Transport,
    message_id: &Value,
    client_context: &str,
) -> RtResponse {
    let mut answer = answer;
    for interceptor in gateway
        .interceptors
        .iter()
        .filter(|interceptor| interceptor.runs_at(interceptors::POINT_RESPONSE))
    {
        match interceptors::apply(
            ctx,
            interceptors::Flavour::Mcp,
            interceptor,
            intercepted,
            Some(&answer),
            Some(client_context.to_string()),
        )
        .await
        {
            // At this point the call has been served, so a request the interceptor
            // transforms has nothing left to transform.
            interceptors::Intercepted::Unchanged
            | interceptors::Intercepted::TransformedRequest(_) => {}
            interceptors::Intercepted::TransformedResponse(transformed) => {
                answer.apply(transformed);
            }
            interceptors::Intercepted::Failed { detail }
            | interceptors::Intercepted::InvalidOutput { detail } => {
                return interception_failure(message_id, &detail)
            }
        }
    }
    interception_answer(transport, answer)
}

/// The status a JSON-RPC exchange this surface SERVED is answered under: the exchange
/// happened, whatever the message in it reports.
const ANSWERED_STATUS: u16 = 200;

/// The answer an interceptor produced, on the transport the caller negotiated.
fn interception_answer(
    transport: Transport,
    answer: interceptors::InterceptedResponse,
) -> RtResponse {
    jsonrpc_response(transport, answer.status, &answer.body)
}

/// What a call whose interceptor did not answer under the interceptor contract is answered
/// with.
///
/// The interception is part of serving the call, so a failure of it is a failure of the
/// call: the gateway answers the exchange it was given — under the id the call arrived
/// with — reporting the tool error an interception that could not be applied is, at the
/// status a failure inside the gateway carries. The detail is logged rather than handed to
/// the caller: it is the interceptor's own, not the caller's.
fn interception_failure(id: &Value, detail: &str) -> RtResponse {
    // The failure is the gateway's own answer to the request rather than a message of the
    // JSON-RPC exchange — nothing was served to report — so it is answered as the document it
    // is, whatever transport the caller negotiated for the exchange's own messages.
    ::tracing::warn!(detail, "a gateway interceptor's output could not be applied");
    json_response(
        INTERCEPTION_FAILED_STATUS,
        &jsonrpc_result_body(
            id.clone(),
            tool_error_result(INTERCEPTION_FAILED.to_string()),
        ),
    )
}

/// What a caller is told when an interceptor's output could not be applied to a call the
/// gateway FORWARDS ([`passthrough`]).
///
/// The same failure as [`interception_failure`], at the same status, in the envelope that
/// path answers in: a forwarded call carries no JSON-RPC exchange, so there is no message to
/// report it inside and the endpoint's own error envelope says it. The detail is logged
/// rather than handed to the caller: it is the interceptor's own, not the caller's.
fn interception_failed(detail: &str) -> RtResponse {
    ::tracing::warn!(detail, "a gateway interceptor's output could not be applied");
    aws_error(INTERCEPTION_FAILED_STATUS, INTERNAL_SERVER, INTERCEPTION_FAILED)
}

/// The status an interception that could not be applied is answered under: the failure is
/// the gateway's own, not the request's.
const INTERCEPTION_FAILED_STATUS: u16 = 500;

/// What a caller is told when an interceptor's output could not be applied. It carries
/// nothing of the interceptor's own answer: a caller branches on the exception it names. The
/// sentence after the exception name is [`INVALID_INTERCEPTOR_RESPONSE`], the one the
/// forwarded call's own refusal states.
const INTERCEPTION_FAILED: &str =
    "InterceptorException - Received invalid response from interceptor";

/// What a caller is told when the OUTPUT an interceptor answered with is not one the gateway
/// can apply to a call it FORWARDS ([`passthrough`]): the call is refused, the target is never
/// reached, and the gateway states the refusal in a document of its own.
///
/// The failure is the interceptor's OUTPUT and not the gateway's: the configured function
/// answered, and what it answered the contract does not define — a method on a request whose
/// method is the caller's own, a body stated outside the encoding this flavour carries, a
/// status that is no HTTP status, an output declaring another revision — so no retry of the
/// same call can succeed. That makes it a client-side refusal, at
/// [`INVALID_INTERCEPTOR_RESPONSE_STATUS`], rather than the server fault
/// [`interception_failed`] states for a function the gateway could not reach or that failed
/// while running.
///
/// The document is the gateway's own two members rather than this service's error envelope,
/// and it carries nothing of the interceptor's answer: the detail is logged, not handed to a
/// caller who configured neither the gateway nor its interceptor.
fn invalid_interceptor_response(detail: &str) -> RtResponse {
    ::tracing::warn!(detail, "a gateway interceptor answered an invalid output");
    json_response(
        INVALID_INTERCEPTOR_RESPONSE_STATUS,
        &json!({
            INVALID_INTERCEPTOR_RESPONSE_OUTCOME_MEMBER: false,
            INVALID_INTERCEPTOR_RESPONSE_MEMBER: INVALID_INTERCEPTOR_RESPONSE,
        }),
    )
}

/// The status an invalid interceptor output is refused under: the output the gateway was
/// handed is invalid, so the call never succeeds as configured — a client error and not a
/// fault the caller may retry.
const INVALID_INTERCEPTOR_RESPONSE_STATUS: u16 = 400;

/// The members that refusal's document states the outcome and the reason under.
const INVALID_INTERCEPTOR_RESPONSE_OUTCOME_MEMBER: &str = "success";
/// See [`INVALID_INTERCEPTOR_RESPONSE_OUTCOME_MEMBER`].
const INVALID_INTERCEPTOR_RESPONSE_MEMBER: &str = "error";

/// The one fixed sentence that refusal states, with no variable part: it names neither the
/// interceptor, the target nor anything the output carried.
const INVALID_INTERCEPTOR_RESPONSE: &str = "Received invalid response from interceptor";

/// The caller's own request headers, as an interceptor's input carries them: one member
/// per header, lowercased as HTTP carries it, with the values of a repeated header joined
/// the way HTTP folds them.
///
/// The headers that carry the CALLER'S CREDENTIAL are withheld
/// ([`WITHHELD_FROM_INTERCEPTORS`]). An interceptor is a function a gateway's configuration
/// names, so handing it the caller's credential would hand that credential to
/// configuration-chosen code; what an interceptor exists to read is the request, and the
/// request is everything else.
fn request_headers(req: &RtRequest) -> Map<String, Value> {
    let mut headers = Map::new();
    for name in req.headers().iter().map(|(name, _)| name) {
        let name = name.to_ascii_lowercase();
        if WITHHELD_FROM_INTERCEPTORS.contains(&name.as_str()) {
            continue;
        }
        let folded: Vec<&str> = req.headers().get_all(&name).collect();
        headers.insert(name, json!(folded.join(", ")));
    }
    headers
}

/// The request headers no interceptor is handed: the ones a caller's credential travels in
/// — the signature or bearer token itself, and the session token beside it.
const WITHHELD_FROM_INTERCEPTORS: &[&str] = &["authorization", "x-amz-security-token"];

/// Which gateway a request to a gateway endpoint addresses, read off the two addresses this
/// emulator answers a gateway at ([`state::published_gateway_url`]).
#[derive(Debug)]
struct AddressedGateway<'r> {
    /// The gateway the address names.
    gateway_id: String,
    /// The Region the ADDRESS carries, for the form that carries one — the gateway's own
    /// endpoint host, where the Region is part of the host. `None` for an address of this
    /// emulator's own, which names the gateway in its path and no Region at all.
    region: Option<&'r str>,
    /// What is left of the request path once the address has been read: the transport
    /// path the gateway's protocol is served on.
    transport_path: &'r str,
}

impl<'r> AddressedGateway<'r> {
    /// The gateway `req` addresses, or `None` for a request that addresses no gateway
    /// endpoint of this emulator.
    fn of(req: &'r RtRequest, path: &'r str) -> Option<Self> {
        // The gateway's own endpoint host: the whole path is the transport path.
        if let Some((gateway_id, region)) = host_of(req).and_then(state::gateway_endpoint_identity)
        {
            return Some(Self {
                gateway_id: gateway_id.to_string(),
                region: Some(region),
                transport_path: path,
            });
        }
        // An address of this emulator's own: the gateway is named in the path, and the
        // transport path is what follows it.
        let (gateway_id, transport_path) = state::gateway_plane_identity(path)?;
        Some(Self {
            gateway_id: gateway_id.to_string(),
            region: None,
            transport_path,
        })
    }

    /// Whether what follows the address names the gateway's MCP endpoint — the one
    /// resource a gateway endpoint publishes.
    ///
    /// Addressed idempotently, by [`state::addresses_transport_path`]: the `gatewayUrl` a
    /// client holds already ends in this transport path, so a client that appended its own
    /// separator sends `/mcp/` and one that appended the transport path again sends
    /// `/mcp/mcp` — each of them the one endpoint this address serves.
    fn addresses_mcp_path(&self) -> bool {
        state::addresses_transport_path(self.transport_path, state::GATEWAY_MCP_PATH)
    }
}

/// One gateway as this surface reads it: everything an answer is computed from, owned, so
/// the store's lock is not held across the Lambda invocation a tool call makes.
#[derive(Debug)]
struct ServingGateway {
    /// The gateway's own name, which `initialize` reports as the server's name.
    name: String,
    /// The status the clock owes the gateway at the instant it was read.
    status: String,
    /// The protocol the gateway speaks, which decides whether it has an MCP surface at
    /// all.
    protocol_type: Option<String>,
    /// How the gateway authorizes an inbound request (`AuthorizerType`).
    authorizer_type: String,
    /// Every tool the gateway's `READY` targets declare, in the deterministic order the
    /// target store holds them in.
    tools: Vec<GatewayTool>,
    /// Every `READY` target configured over an API Gateway REST API stage, whose tools are
    /// projected from that api rather than declared on the target
    /// ([`rest_api_stage::projected_tools`]).
    rest_api_stage_targets: Vec<(String, ApiGatewayTargetConfiguration)>,
    /// Every tool the gateway's `READY` CONNECTOR targets contribute: the operations of the
    /// service each connector integrates that the target's configuration selects
    /// ([`connector::projected_tools`]).
    connector_tools: Vec<connector::ConnectorTool>,
    /// Every `READY` target carrying an OPENAPI SCHEMA, whose tools are the operations that
    /// schema declares, read from it when the gateway is asked
    /// ([`ServingGateway::open_api_tools`]).
    open_api_targets: Vec<OpenApiTarget>,
    /// Every `READY` HTTP PASSTHROUGH target, each of which publishes a path of its own on
    /// the gateway's endpoint and forwards what arrives there ([`passthrough`]).
    passthrough_targets: Vec<passthrough::PassthroughTarget>,
    /// Every `READY` INFERENCE target, each of which routes the inference operations it
    /// serves to the provider it names ([`inference`]).
    inference_targets: Vec<inference::InferenceTarget>,
    /// The Region the gateway was created in, which is where the resources its targets name
    /// live and the Region a call it makes is signed for.
    region: String,
    /// The role the gateway makes a call to a target as (`roleArn`).
    role_arn: String,
    /// The gateway's own id, which the client context of a target invocation names.
    gateway_id: String,
    /// The interceptors configured on the gateway, in the order it holds them
    /// ([`interceptors::ConfiguredInterceptor`]).
    interceptors: Vec<interceptors::ConfiguredInterceptor>,
    /// The gateway's own ARN, which is the resource a policy of its policy engine decides
    /// about ([`policy_engine`]).
    gateway_arn: String,
    /// The policy engine the gateway names, where it names one this account holds: the
    /// authorization decision every `tools/call` on this surface is taken under.
    policy_engine: Option<policy_engine::AttachedPolicyEngine>,
}

/// One `READY` target carrying an OPENAPI SCHEMA, as the surface serving it reads it: the
/// configuration itself, owned, so the caller's document is read with no store guard held.
#[derive(Debug)]
struct OpenApiTarget {
    /// The target's own name, which its tools are aggregated under.
    name: String,
    /// The schema the target carries, which is what declares its operations.
    schema: ApiSchemaConfiguration,
    /// What the gateway presents when it reaches the api that schema describes.
    credential: state::FetchCredential,
}

/// One tool of one target, as the gateway aggregates it.
#[derive(Debug)]
struct GatewayTool {
    /// `<targetName>___<toolName>`, the name the gateway reports, a caller calls and the
    /// target's own invocation is told.
    qualified_name: String,
    /// The id of the TARGET the tool belongs to, which the client context of its
    /// invocation names.
    target_id: String,
    /// The tool as its target declares it.
    definition: ToolDefinition,
    /// The function the tool's call is an invocation of.
    lambda_arn: String,
    /// What the TARGET states about the headers the gateway propagates to it: which of them
    /// may travel, and how the invocation's client context carries them
    /// ([`propagated_headers::Propagation`]).
    propagation: propagated_headers::Propagation,
}

/// A `tools/call` resolved against the gateway's targets: the function to invoke and what
/// to invoke it with.
#[derive(Debug)]
struct ToolCall {
    lambda_arn: String,
    /// The event the function is invoked with: the call's own `arguments` object.
    payload: Vec<u8>,
    /// Lambda's `ClientContext`, carrying the name of the tool being called, so a handler
    /// serving several tools can tell which one it was asked for.
    client_context: String,
}

impl ServingGateway {
    /// Snapshot `gateway` as it stands at `now`, with the policy engine `attached` to it.
    fn of(
        gateway: &state::GatewayRecord,
        now: SystemTime,
        attached: Option<policy_engine::AttachedPolicyEngine>,
    ) -> Self {
        let mut tools = Vec::new();
        let mut rest_api_stage_targets = Vec::new();
        let mut connector_tools = Vec::new();
        let mut open_api_targets = Vec::new();
        let mut passthrough_targets = Vec::new();
        let mut inference_targets = Vec::new();
        for target in gateway.targets.values() {
            // A target that is not READY is not serving: its tools are not aggregated
            // into the gateway's listing, and a call naming one of them resolves to no
            // tool.
            if target.status_at(now) != state::STATUS_READY {
                continue;
            }
            let configuration = &target.target_configuration;
            // A passthrough target declares no tool at all: it publishes a path of its own on
            // the gateway's endpoint and forwards what arrives there to the endpoint it
            // names, as the credential provider it is configured with.
            if let TargetConfiguration::Http(HttpTargetConfiguration::Passthrough(forwarding)) =
                configuration
            {
                passthrough_targets.push(passthrough::PassthroughTarget::of(
                    &target.name,
                    forwarding,
                    state::FetchCredential::of(
                        gateway,
                        &target.credential_provider_configurations,
                    ),
                ));
                continue;
            }
            // An INFERENCE target declares no tool either: it routes the inference
            // operations it serves to a model provider, on the request paths its own
            // configuration declares ([`inference`]).
            if let TargetConfiguration::Inference(routed) = configuration {
                inference_targets.push(inference::InferenceTarget::of(&target.name, routed));
                continue;
            }
            // A target over an API Gateway REST API stage declares no tool of its own: its
            // tools are the operations of that api its configuration exposes, which are
            // read from the api when the gateway is asked.
            if let TargetConfiguration::Mcp(McpTargetConfiguration::apiGateway(stage)) =
                configuration
            {
                rest_api_stage_targets.push((target.name.clone(), stage.clone()));
                continue;
            }
            // A target backed by a connector declares no tool of its own either: its tools
            // are the operations of the service that connector integrates which its own
            // configuration selects, read off that configuration.
            if let TargetConfiguration::Mcp(McpTargetConfiguration::Connector(wired)) =
                configuration
            {
                connector_tools.extend(connector::projected_tools(&target.name, wired));
                continue;
            }
            // A target carrying an OPENAPI SCHEMA declares its tools in that schema: one per
            // operation the document declares. The schema is a caller's document, so it is
            // READ once the store's guard is released rather than parsed under it
            // ([`ServingGateway::open_api_tools`]); what the snapshot carries is the
            // configuration itself.
            if let TargetConfiguration::Mcp(McpTargetConfiguration::openApiSchema(schema)) =
                configuration
            {
                open_api_targets.push(OpenApiTarget {
                    name: target.name.clone(),
                    schema: schema.clone(),
                    credential: state::FetchCredential::of(
                        gateway,
                        &target.credential_provider_configurations,
                    ),
                });
                continue;
            }
            let Some(lambda_arn) = state::mcp_lambda_arn(configuration) else {
                continue;
            };
            let Some(declared) = state::inline_tool_definitions(configuration) else {
                continue;
            };
            let propagation = propagated_headers::Propagation::of(target);
            for definition in declared {
                tools.push(GatewayTool {
                    qualified_name: state::qualified_tool_name(&target.name, &definition.name),
                    target_id: target.target_id.clone(),
                    definition: definition.clone(),
                    lambda_arn: lambda_arn.to_string(),
                    propagation: propagation.clone(),
                });
            }
        }
        Self {
            name: gateway.name.clone(),
            status: gateway.status_at(now).to_string(),
            protocol_type: gateway.protocol_type.clone(),
            authorizer_type: gateway.authorizer_type.clone(),
            tools,
            rest_api_stage_targets,
            connector_tools,
            open_api_targets,
            passthrough_targets,
            inference_targets,
            region: gateway
                .region()
                .unwrap_or(state::DEFAULT_REGION)
                .to_string(),
            role_arn: gateway.role_arn.clone(),
            gateway_id: gateway.gateway_id.clone(),
            interceptors: interceptors::ConfiguredInterceptor::of(
                gateway.interceptor_configurations.as_ref(),
            ),
            gateway_arn: gateway.gateway_arn.clone(),
            policy_engine: attached,
        }
    }

    /// Whether this gateway serves an MCP surface at all: a gateway reaches its endpoint
    /// when it is `READY`, and the surface it then serves is the protocol it was created
    /// with.
    fn serves(&self) -> bool {
        self.status == state::STATUS_READY
            && self.protocol_type.as_deref() == Some(state::PROTOCOL_TYPE_MCP)
    }

    /// The refusal this gateway's inbound authorizer answers `req` with, or `None` when
    /// it admits the request.
    fn refuse_unauthorized(&self, req: &RtRequest) -> Option<RtResponse> {
        match self.authorizer_type.as_str() {
            // "AWS_IAM - Authorize with your Amazon Web Services IAM credentials"
            // (`AuthorizerType`'s own documentation), so a request that presents none is
            // refused before anything is served. Only the PRESENTATION is read here: whether
            // the signature over a presented credential verifies is the emulator's own check,
            // already made before this surface was reached
            // ([`presents_a_sigv4_credential`]).
            //
            // "AUTHENTICATE_ONLY" admits the AUTHENTICATED caller and makes no
            // authorization decision of its own: the request has to carry a credential
            // just the same, and what is then allowed is left to the gateway's request
            // interceptor, which runs with the call in hand and can answer the caller
            // itself.
            state::AUTHORIZER_TYPE_AWS_IAM | state::AUTHORIZER_TYPE_AUTHENTICATE_ONLY => {
                (!presents_a_sigv4_credential(req)).then(|| unauthenticated(req))
            }
            // "NONE - No authorization".
            state::AUTHORIZER_TYPE_NONE => None,
            // `CUSTOM_JWT` ("Authorize with a bearer token") admits a request on a bearer
            // token this emulator verifies no signature of, so there is nothing here that
            // can tell an authorized caller from any other one, and admitting every caller
            // would report an authorization nothing performed.
            other => Some(aws_error(
                501,
                NOT_IMPLEMENTED,
                &format!(
                    "inbound {} authorization of a gateway's MCP endpoint is not implemented in \
                     this emulator",
                    bounded(other)
                ),
            )),
        }
    }

    /// `initialize`'s result: the protocol revision this surface speaks, the one
    /// capability it has, and which server answered.
    fn initialize_result(&self) -> Value {
        json!({
            "protocolVersion": MCP_PROTOCOL_VERSION,
            // The tools of a gateway change when a target is created, deleted or
            // synchronized, and nothing here notifies a connected client of that, so the
            // capability is declared without `listChanged`.
            "capabilities": {"tools": {}},
            "serverInfo": {"name": self.name, "version": SERVER_VERSION},
        })
    }

    /// `tools/list`'s result: every tool of the gateway's `READY` targets, under the
    /// qualified name the gateway reports it as — the ones its targets DECLARE, then the
    /// ones projected from the apis its REST-API-stage targets expose, then the ones its
    /// connector targets contribute.
    /// `tools/list`'s result: every tool of the gateway's `READY` targets, under the
    /// qualified name the gateway reports it as — the ones its targets DECLARE, then the
    /// ones projected from the apis its REST-API-stage targets expose, then the ones its
    /// connector targets contribute, then the operations the schema each of its
    /// OpenAPI-schema targets carries declares.
    fn tools_list_result(
        &self,
        projected: &[rest_api_stage::RestStageTool],
        open_api: &[open_api_schema::OpenApiTool],
    ) -> Value {
        let mut tools: Vec<Value> = self
            .tools
            .iter()
            .map(|tool| {
                let mut entry = Map::new();
                entry.insert("name".to_string(), json!(tool.qualified_name));
                entry.insert(
                    "description".to_string(),
                    json!(tool.definition.description),
                );
                entry.insert(
                    "inputSchema".to_string(),
                    json_schema(&tool.definition.input_schema),
                );
                // Reported only for a tool whose target declares one: `outputSchema` is
                // optional on `ToolDefinition`.
                if let Some(output) = &tool.definition.output_schema {
                    entry.insert("outputSchema".to_string(), json_schema(output));
                }
                Value::Object(entry)
            })
            .collect();
        for tool in projected {
            let mut entry = Map::new();
            entry.insert("name".to_string(), json!(tool.qualified_name));
            // Carried only for a tool the target's configuration describes: a method of a
            // REST API carries no description of its own, and MCP leaves one optional.
            if let Some(description) = &tool.description {
                entry.insert("description".to_string(), json!(description));
            }
            entry.insert("inputSchema".to_string(), tool.input_schema());
            tools.push(Value::Object(entry));
        }
        for tool in &self.connector_tools {
            let mut entry = Map::new();
            entry.insert("name".to_string(), json!(tool.qualified_name));
            // Carried only for a tool the target's configuration describes one for, as
            // MCP leaves a tool's description optional.
            if let Some(description) = &tool.description {
                entry.insert("description".to_string(), json!(description));
            }
            entry.insert("inputSchema".to_string(), tool.input_schema());
            tools.push(Value::Object(entry));
        }
        for tool in open_api {
            let mut entry = Map::new();
            entry.insert("name".to_string(), json!(tool.qualified_name));
            // Carried only for an operation the schema describes, as MCP leaves a tool's
            // description optional.
            if let Some(description) = &tool.description {
                entry.insert("description".to_string(), json!(description));
            }
            entry.insert("inputSchema".to_string(), tool.input_schema());
            tools.push(Value::Object(entry));
        }
        json!({"tools": tools})
    }

    /// The tools the gateway's REST-API-stage targets contribute at this instant, read from
    /// the apis they name.
    ///
    /// A READ: it writes nothing here and nothing in API Gateway, so listing and calling a
    /// tool leave what a later caller sees unchanged.
    async fn projected_tools(
        &self,
        ctx: &OperationContext<'_>,
    ) -> Vec<rest_api_stage::RestStageTool> {
        let mut projected = Vec::new();
        for (target_name, configuration) in &self.rest_api_stage_targets {
            projected.extend(
                rest_api_stage::projected_tools(ctx, &self.region, target_name, configuration)
                    .await,
            );
        }
        projected
    }

    /// The tools the gateway's OPENAPI-SCHEMA targets contribute at this instant, read from
    /// the schema each of them carries — the document the configuration carries inline, or
    /// the object of this emulator's own object storage it names
    /// ([`open_api_schema::projected_tools`]).
    ///
    /// A READ: it writes nothing, here or in object storage, so listing and calling a tool
    /// leave what a later caller sees unchanged. It runs with NO STORE GUARD HELD — the schema
    /// is a caller's document, and reading one is bounded work this surface does on its own
    /// snapshot rather than work every other request waits behind ([`open_api_schema`]).
    async fn open_api_tools(
        &self,
        ctx: &OperationContext<'_>,
    ) -> Vec<open_api_schema::OpenApiTool> {
        let mut projected = Vec::new();
        for target in &self.open_api_targets {
            projected.extend(
                open_api_schema::projected_tools(
                    ctx,
                    &self.region,
                    &target.name,
                    &target.schema,
                    &target.credential,
                )
                .await,
            );
        }
        projected
    }

    /// Resolve a `tools/call` against this gateway's tools, or say why it names none.
    ///
    /// `message_id` is the JSON-RPC id of the `tools/call`, which the client context of a
    /// Lambda target's invocation names, so the function can tell which MCP message it is
    /// serving.
    ///
    /// `carried_headers` are the headers the request carries now, of which a Lambda target is
    /// handed the ones it admits ([`tool_client_context`]).
    fn tool_call(
        &self,
        params: Option<&Value>,
        projected: &[rest_api_stage::RestStageTool],
        open_api: &[open_api_schema::OpenApiTool],
        message_id: &Value,
        carried_headers: &Map<String, Value>,
    ) -> Result<ResolvedCall, ToolCallRefusal> {
        let name = params
            .and_then(|params| params.get("name"))
            .and_then(Value::as_str)
            .ok_or_else(|| {
                ToolCallRefusal::Protocol(
                    "Invalid params: tools/call requires a tool name".to_string(),
                )
            })?;
        let declared = self.tools.iter().find(|tool| tool.qualified_name == name);
        let stage_tool = projected.iter().find(|tool| tool.qualified_name == name);
        let connector_tool = self
            .connector_tools
            .iter()
            .find(|tool| tool.qualified_name == name);
        let open_api_tool = open_api.iter().find(|tool| tool.qualified_name == name);
        if declared.is_none()
            && stage_tool.is_none()
            && connector_tool.is_none()
            && open_api_tool.is_none()
        {
            return Err(ToolCallRefusal::Protocol(unknown_tool(name)));
        }
        // "arguments" is the tool's input object, which is what the target's handler is
        // invoked with; a call that carries none invokes it with an empty one.
        let arguments = params
            .and_then(|params| params.get("arguments"))
            .cloned()
            .unwrap_or_else(|| json!({}));
        if !arguments.is_object() {
            return Err(ToolCallRefusal::Protocol(
                "Invalid params: tools/call arguments must be an object".to_string(),
            ));
        }
        // The schema the gateway ADVERTISES for this tool is the one its arguments have to
        // satisfy, and it is enforced here — before anything is invoked — so a target
        // function is never handed an input its own declaration forbids.
        if let Some(tool) = stage_tool {
            let missing = tool.missing_required(&arguments);
            if !missing.is_empty() {
                return Err(ToolCallRefusal::Tool(missing_required_fields_message(
                    &missing,
                )));
            }
            return Ok(ResolvedCall::RestStage(tool.call(&arguments)));
        }
        if let Some(tool) = open_api_tool {
            let missing = tool.missing_required(&arguments);
            if !missing.is_empty() {
                return Err(ToolCallRefusal::Tool(missing_required_fields_message(
                    &missing,
                )));
            }
            return Ok(ResolvedCall::OpenApi(tool.call(&arguments)));
        }
        if let Some(tool) = connector_tool {
            // A pinned parameter is the target's: the tool advertises no property for it, so
            // a call that names one asks the gateway to perform a call its target does not
            // offer, and it is refused here rather than performed on the agent's value.
            let pinned = tool.pinned_parameters_set_by(&arguments);
            if !pinned.is_empty() {
                return Err(ToolCallRefusal::Tool(cannot_set_parameters(&pinned)));
            }
            // Then the arguments against the schema this gateway ADVERTISED for the tool —
            // the members it requires and what each property admits — so a bad argument is
            // the caller's own failure and not one of the service behind the connector,
            // which is never called with it.
            let mut violations = Vec::new();
            let missing = tool.missing_required(&arguments);
            if !missing.is_empty() {
                violations.push(missing_required_fields_report(&missing));
            }
            violations.extend(tool.schema_violations(&arguments));
            if !violations.is_empty() {
                return Err(ToolCallRefusal::Tool(parameter_validation_failed(
                    &violations,
                )));
            }
            return Ok(ResolvedCall::Connector(tool.call(&arguments)));
        }
        let tool = declared.ok_or_else(|| ToolCallRefusal::Protocol(unknown_tool(name)))?;
        let missing = missing_required_arguments(&tool.definition.input_schema, &arguments);
        if !missing.is_empty() {
            return Err(ToolCallRefusal::Tool(missing_required_fields_message(
                &missing,
            )));
        }
        Ok(ResolvedCall::Lambda(ToolCall {
            lambda_arn: tool.lambda_arn.clone(),
            payload: arguments.to_string().into_bytes(),
            client_context: tool_client_context(self, tool, message_id, carried_headers),
        }))
    }

    /// The `ClientContext` an INTERCEPTOR invocation of this gateway carries: which gateway
    /// is running it, the account that gateway belongs to, and the id of the gateway's own
    /// request.
    ///
    /// An interceptor is invoked on a call the gateway is serving, so it is told which gateway
    /// it is running for — a function attached to several gateways tells them apart by these
    /// values, and one that reports or audits a call names the gateway and the request by
    /// them. What a TARGET is told is its own contract ([`tool_client_context`]): a target is
    /// told which TOOL of which target it is serving, which an interceptor \u2014 running before
    /// any tool has been resolved \u2014 has nothing to be told about.
    fn interceptor_client_context(&self) -> String {
        let account = ::service_common::arn::parse(&self.gateway_arn)
            .map(|parsed| parsed.account.to_string())
            .unwrap_or_default();
        client_context(Map::from_iter([
            (GATEWAY_ARN_CONTEXT_KEY.to_string(), json!(self.gateway_arn)),
            (GATEWAY_ACCOUNT_CONTEXT_KEY.to_string(), json!(account)),
            (
                REQUEST_ID_CONTEXT_KEY.to_string(),
                json!(::service_common::query_error_envelope::new_request_id()),
            ),
        ]))
    }

    /// Why this gateway cannot EVALUATE the policies that decide `called` — the message such
    /// a call is refused with — or `None` where it can.
    ///
    /// A statement in force that applies to the call may hold under a guardrails block, and
    /// evaluating that block calls a check of the built-in guardrail provider, which the
    /// gateway makes as its own role: a role that may not run that check is a decision that
    /// cannot be reached, so the call is refused and nothing runs
    /// ([`guardrail_authorization`]).
    fn policy_evaluation_unauthorized<Eng: Send + Sync + 'static>(
        &self,
        engine: &Eng,
        called: &policy_engine::CalledTool<'_>,
    ) -> Option<&'static str> {
        let attached = self.policy_engine.as_ref()?;
        let calls_a_check = attached.calls_a_guardrail_check(&self.gateway_arn, called);
        (calls_a_check
            && guardrail_authorization::checks_are_unauthorized(engine, &self.role_arn))
        .then_some(guardrail_authorization::POLICY_EVALUATION_NOT_PERMITTED)
    }

    /// Why this gateway's policy engine denies `called`, or `None` where the call is
    /// allowed to reach its target — which is every call of a gateway that names no policy
    /// engine, since a gateway without one authorizes a call by its inbound authorizer
    /// alone.
    fn denied_by_policy(&self, called: &policy_engine::CalledTool<'_>) -> Option<String> {
        self.policy_engine
            .as_ref()?
            .refuses_call(&self.gateway_arn, called)
    }

    /// Why this gateway's policy engine withholds the `result` the tool `called` produced,
    /// or `None` where the caller is served it.
    fn withheld_by_policy(
        &self,
        called: &policy_engine::CalledTool<'_>,
        result: &Value,
    ) -> Option<String> {
        let engine = self.policy_engine.as_ref()?;
        engine.withholds_output(
            &self.gateway_arn,
            called,
            &policy_engine::produced_document(result),
        )
    }
}

/// Which TARGET a resolved `tools/call` reaches, and what it is reached with.
#[derive(Debug)]
enum ResolvedCall {
    /// An invocation of a Lambda target's own function.
    Lambda(ToolCall),
    /// A request at the stage of a REST-API-stage target.
    RestStage(rest_api_stage::StageCall),
    /// An operation of the service a connector target's connector integrates.
    Connector(connector::ConnectorCall),
    /// The request an operation of an OpenAPI-schema target's own schema describes.
    OpenApi(open_api_schema::OpenApiCall),
}

/// Why a `tools/call` naming a tool this gateway does not serve is refused: the sentence a
/// gateway answers such a call with, naming the tool that was called and nothing else.
///
/// The CALLED NAME is the only variable part, bounded as every message here bounds a
/// caller's own text ([`bounded`]). It is a JSON-RPC `error` rather than a tool error: no
/// tool was reached, so there is no tool to report a failure of.
fn unknown_tool(name: &str) -> String {
    format!("Unknown tool: {}", bounded(name))
}

/// Why a `tools/call` was not invoked, and therefore which envelope says so.
#[derive(Debug)]
enum ToolCallRefusal {
    /// The JSON-RPC exchange could not be read as a call of a tool this gateway serves: a
    /// protocol failure, reported as a JSON-RPC `error`.
    Protocol(String),
    /// The call named a tool and carried arguments the tool's own declaration refuses: a
    /// TOOL failure, which MCP reports inside the result with `isError` set.
    Tool(String),
}

/// The members `arguments` leaves out of the ones `schema` REQUIRES, in the order the
/// schema declares them.
///
/// A tool's `inputSchema` is a `SchemaDefinition` whose `required` member lists the
/// property names an input object must carry (`smithy_query shape=SchemaDefinition`:
/// `type`, `properties`, `required`, `items`, `description`), so that list is what an
/// argument object is checked against. A schema that requires nothing, and one whose
/// top-level type is not an object, require no member of a call.
fn missing_required_arguments(schema: &SchemaDefinition, arguments: &Value) -> Vec<String> {
    let Some(required) = &schema.required else {
        return Vec::new();
    };
    let Some(carried) = arguments.as_object() else {
        return Vec::new();
    };
    required
        .iter()
        .filter(|name| !carried.contains_key(name.as_str()))
        .cloned()
        .collect()
}

/// How a tool reports arguments its schema requires and the call did not carry: the fixed
/// sentence, then every missing member name in the order the schema declares them, each
/// quoted.
fn missing_required_fields_message(missing: &[String]) -> String {
    parameter_validation_failed(&[missing_required_fields_report(missing)])
}

/// How a gateway reports a call whose arguments its tool's own schema refuses: the fixed
/// sentence naming the failure, then one line per `report`.
///
/// A validation report is one line of this message, which is what lets a call refused for
/// several reasons at once be answered once ([`missing_required_fields_report`],
/// [`enum_validation_failed`], [`type_validation_failed`]).
fn parameter_validation_failed(reports: &[String]) -> String {
    format!(
        "ValidationException - Parameter validation failed: Invalid request parameters:\n{}",
        reports.join("\n")
    )
}

/// The report of the members a call left out of the ones its tool's schema REQUIRES: every
/// missing member name in the order the schema declares them, each quoted.
fn missing_required_fields_report(missing: &[String]) -> String {
    let named: Vec<String> = missing.iter().map(|name| format!("'{name}'")).collect();
    format!("- Missing required field(s): {}", named.join(", "))
}

/// The report of a property whose value is outside the ENUMERATION its tool's schema states
/// for it: the property as the JSON pointer of the member it names, and the values that
/// schema admits, in the order it declares them.
///
/// Both the pointer and the enumeration are read off the tool's own published schema, so a
/// caller is told exactly what the tool advertised and nothing is worded about the service
/// behind it, which is not called.
fn enum_validation_failed(property: &str, admitted: &[&str]) -> String {
    let values: Vec<String> = admitted.iter().map(|value| format!("\"{value}\"")).collect();
    format!(
        "- Field '/{property}' enum validation failed: does not have a value in the \
         enumeration [{}]",
        values.join(", ")
    )
}

/// The report of a property carrying a value of another TYPE than its tool's schema states
/// for it: the property as the JSON pointer of the member it names, the type the value is,
/// and the type the schema declares.
fn type_validation_failed(property: &str, found: &str, expected: &str) -> String {
    format!("- Field '/{property}' type validation failed: {found} found, {expected} expected")
}

/// How a gateway reports a call that tries to set a parameter its target's configuration
/// PINS: the exception such a request is refused with, and the JSON pointer of every pinned
/// parameter the call named.
///
/// A pinned parameter is not one the tool offers, so the request is invalid as written — the
/// gateway states that and performs nothing, rather than reporting a failure of the service
/// it did not call. Everything is fixed text but the pointer list, which names the members of
/// the call and the target's own configuration, each bounded as every message here bounds a
/// caller's own text ([`bounded`]).
fn cannot_set_parameters(parameters: &[String]) -> String {
    let pointers: Vec<String> = parameters
        .iter()
        .map(|name| format!("/{}", bounded(name)))
        .collect();
    format!(
        "IllegalArgumentException - Invalid request parameters: cannot set parameter(s): [{}]",
        pointers.join(", ")
    )
}

/// The `ClientContext` a tool invocation carries: a base64 JSON object whose `custom`
/// member tells the function WHICH call it is serving — the gateway and the target that
/// routed it, the QUALIFIED name of the tool that was called (`<targetName>___<toolName>`,
/// the only name a gateway advertises and a caller can invoke), the id of the MCP message
/// the call arrived as, and the revision of this metadata contract.
///
/// A function serving several tools, or several targets' identically named tools, tells
/// them apart by exactly these values, and code that splits the qualified name on the
/// separator needs the qualified name rather than the schema's bare one.
///
/// `carried_headers` are the headers the request carries now — the caller's own, with every
/// header a REQUEST interceptor SET on the transformed request over them
/// ([`interceptors::InterceptedRequest::carried_headers`]) — of which the ones this TARGET
/// admits are propagated to it: an invocation carries no HTTP request of its own, so the
/// propagated set travels beside the event, as the one field the model names and encoded as
/// the target states ([`propagated_headers`]). The metadata below is the gateway's own
/// statement about the call and is stated beside that field, so a propagated header can
/// never be mistaken for it or displace it.
fn tool_client_context(
    gateway: &ServingGateway,
    tool: &GatewayTool,
    message_id: &Value,
    carried_headers: &Map<String, Value>,
) -> String {
    let mut custom = Map::new();
    tool.propagation
        .set_propagated_headers(&mut custom, carried_headers);
    custom.insert(GATEWAY_ID_CONTEXT_KEY.to_string(), json!(gateway.gateway_id));
    custom.insert(TARGET_ID_CONTEXT_KEY.to_string(), json!(tool.target_id));
    custom.insert(
        TOOL_NAME_CONTEXT_KEY.to_string(),
        json!(tool.qualified_name),
    );
    custom.insert(
        MCP_MESSAGE_ID_CONTEXT_KEY.to_string(),
        json!(message_id_text(message_id)),
    );
    custom.insert(
        AWS_REQUEST_ID_CONTEXT_KEY.to_string(),
        json!(::service_common::query_error_envelope::new_request_id()),
    );
    custom.insert(
        MESSAGE_VERSION_CONTEXT_KEY.to_string(),
        json!(CLIENT_CONTEXT_MESSAGE_VERSION),
    );
    client_context(custom)
}

/// One `ClientContext` as Lambda carries it: the base64 of a JSON object whose `custom`
/// member holds `custom`.
fn client_context(custom: Map<String, Value>) -> String {
    ::aws_smithy_types::base64::encode(json!({"custom": custom}).to_string())
}

/// How the client context spells the id of the MCP message: a string id as itself and a
/// number as its own spelling, because `ClientContext`'s custom values are strings and a
/// JSON-RPC id is "a String, Number, or NULL value".
fn message_id_text(message_id: &Value) -> String {
    match message_id {
        Value::String(id) => id.clone(),
        other => other.to_string(),
    }
}

/// The `clientContext.custom` keys a gateway names a target invocation by.
const TOOL_NAME_CONTEXT_KEY: &str = "bedrockAgentCoreToolName";
/// See [`TOOL_NAME_CONTEXT_KEY`].
const GATEWAY_ID_CONTEXT_KEY: &str = "bedrockAgentCoreGatewayId";
/// See [`TOOL_NAME_CONTEXT_KEY`].
const TARGET_ID_CONTEXT_KEY: &str = "bedrockAgentCoreTargetId";
/// See [`TOOL_NAME_CONTEXT_KEY`].
const MCP_MESSAGE_ID_CONTEXT_KEY: &str = "bedrockAgentCoreMcpMessageId";
/// The `clientContext.custom` key carrying the id of the GATEWAY's own request, which is
/// what correlates one routed call with the gateway's record of it: a fresh correlation id
/// per call, in the form this tree mints one in
/// ([`::service_common::query_error_envelope::new_request_id`]).
const AWS_REQUEST_ID_CONTEXT_KEY: &str = "bedrockAgentCoreAwsRequestId";
/// See [`TOOL_NAME_CONTEXT_KEY`].
const MESSAGE_VERSION_CONTEXT_KEY: &str = "bedrockAgentCoreMessageVersion";

/// The revision of the client-context metadata contract a gateway states beside the call
/// it routed.
const CLIENT_CONTEXT_MESSAGE_VERSION: &str = "1.0";

/// The `clientContext.custom` keys a gateway names an INTERCEPTOR invocation by: the gateway
/// the interceptor is running for, the account it belongs to, and the gateway's own request.
const GATEWAY_ARN_CONTEXT_KEY: &str = "GATEWAY_ARN";
/// See [`GATEWAY_ARN_CONTEXT_KEY`].
const GATEWAY_ACCOUNT_CONTEXT_KEY: &str = "GATEWAY_ACCOUNT_ID";
/// See [`GATEWAY_ARN_CONTEXT_KEY`].
const REQUEST_ID_CONTEXT_KEY: &str = "REQUEST_ID";

/// A `tools/call` result built from what Lambda answered.
///
/// MCP distinguishes a protocol failure (a JSON-RPC `error`) from a TOOL failure, which
/// "should be reported inside the result object" with `isError` set, so the model driving
/// the client can see it: a function that failed, and an invocation Lambda refused, are
/// both the latter.
///
/// An invocation that did not produce a response payload carries NOTHING of why: the
/// gateway answers the one sentence it reports every failed tool invocation with
/// ([`TOOL_INVOCATION_FAILED`]), because the target's own failure detail — the runtime's
/// error type, its message, the limit it met — is the target's, not the caller's. The
/// detail is logged instead, so a failed invocation stays diagnosable.
fn tool_call_result(outcome: Result<state::LambdaInvocation, String>) -> Value {
    match outcome {
        Ok(invocation) => match invocation.function_error {
            Some(error) => {
                ::tracing::warn!(
                    function_error = %error,
                    "the function behind a gateway tool reported a failure"
                );
                tool_error_result(TOOL_INVOCATION_FAILED.to_string())
            }
            None => {
                let text = payload_text(&invocation.payload);
                json!({"content": [{"type": "text", "text": text}], "isError": false})
            }
        },
        Err(refusal) => {
            ::tracing::warn!(
                refusal = %refusal,
                "the invocation behind a gateway tool was not performed"
            );
            tool_error_result(TOOL_INVOCATION_FAILED.to_string())
        }
    }
}

/// What a gateway reports for a tool invocation that produced no response: the fixed
/// sentence AWS answers a failed tool call with, carrying no value of its own.
const TOOL_INVOCATION_FAILED: &str = "An internal error occurred. Please retry later.";

/// A `tools/call` result built from what the STAGE behind a REST-API-stage tool answered.
///
/// A stage that SERVED the call is reported as the response it served, which is the tool's
/// result. A stage that ANSWERED WITHOUT SERVING it — the authorization it refused the
/// gateway's role, a request no method serves — is a TOOL failure RELAYING that answer: the
/// status it answered and the body it carried, under the fixed text such a failure is
/// relayed by ([`relayed_answer`]), because what a caller has to act on is what the stage
/// said and nothing here can say it better. A
/// call NOTHING answered produced no response at all, so it is the one sentence every failed
/// invocation of this surface reports ([`TOOL_INVOCATION_FAILED`]), with the detail logged
/// instead.
fn stage_call_result(answer: rest_api_stage::StageAnswer) -> Value {
    match answer {
        rest_api_stage::StageAnswer::Answered { status, body, .. } => {
            if served(status) {
                return served_result(payload_text(&body));
            }
            ::tracing::warn!(
                status,
                "the API Gateway stage behind a gateway tool did not serve the call"
            );
            tool_error_result(relayed_answer(status, &body))
        }
        rest_api_stage::StageAnswer::Unreached(detail) => {
            ::tracing::warn!(
                detail = %detail,
                "the request behind a gateway tool was not answered by the stage"
            );
            tool_error_result(TOOL_INVOCATION_FAILED.to_string())
        }
    }
}

/// A `tools/call` result built from what the API behind an OPENAPI-SCHEMA tool answered.
///
/// Read exactly as a stage's answer is ([`stage_call_result`]): an api that SERVED the call
/// is reported as the response it served, one that ANSWERED WITHOUT SERVING it is a TOOL
/// failure relaying that answer ([`relayed_answer`]), because what a caller has to act on is
/// what the api said, and a call NOTHING answered produced no response at all and is the one
/// sentence every failed invocation of this surface reports ([`TOOL_INVOCATION_FAILED`]).
fn api_call_result(answer: role_signed_call::Answer) -> Value {
    match answer {
        role_signed_call::Answer::Answered { status, body, .. } => {
            if served(status) {
                return served_result(payload_text(&body));
            }
            ::tracing::warn!(
                status,
                "the api behind a gateway tool did not serve the call"
            );
            tool_error_result(relayed_answer(status, &body))
        }
        role_signed_call::Answer::Unreached(detail) => {
            ::tracing::warn!(
                detail = %detail,
                "the request behind a gateway tool was not answered by the api"
            );
            tool_error_result(TOOL_INVOCATION_FAILED.to_string())
        }
    }
}

/// A `tools/call` result built from what the CONNECTED SERVICE behind a connector tool
/// answered.
///
/// A service that SERVED the call is reported as the response it served — that API's own
/// JSON, which is the tool's result. A call it ANSWERED WITHOUT SERVING — the authorization
/// it refused the gateway's role, a value it would not take — is a failure OF THE DEPENDENCY
/// the gateway called, so it is reported as the exception AWS names a failed dependency by,
/// followed by that failure as a document ([`dependency_failure`]): the error type that
/// service named, the sentence it stated, the status it answered and which operation of which
/// service it was, so a client branches on the dependency's own failure rather than on prose.
/// A call NOTHING answered produced no response at all, so it is the one sentence every
/// failed invocation of this surface reports ([`TOOL_INVOCATION_FAILED`]), with the detail
/// logged instead.
fn connector_call_result(
    answer: rest_api_stage::StageAnswer,
    service: &str,
    operation: &str,
    error_type_in_body: bool,
) -> Value {
    match answer {
        rest_api_stage::StageAnswer::Answered { status, body, .. } => {
            if served(status) {
                return served_result(payload_text(&body));
            }
            ::tracing::warn!(
                status,
                service,
                operation,
                "the service behind a gateway connector tool did not serve the call"
            );
            tool_error_result(dependency_failure(
                status,
                &body,
                service,
                operation,
                error_type_in_body,
            ))
        }
        rest_api_stage::StageAnswer::Unreached(detail) => {
            ::tracing::warn!(
                detail = %detail,
                "the call behind a gateway connector tool was not answered"
            );
            tool_error_result(TOOL_INVOCATION_FAILED.to_string())
        }
    }
}

/// A `tools/call` result reporting what the target SERVED: its answer as the tool's one text
/// item, and no error.
fn served_result(text: String) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": false})
}

/// Whether a status says the endpoint SERVED the request: the 2xx range, outside which it
/// answered without serving it.
fn served(status: u16) -> bool {
    (LOWEST_SUCCESS_STATUS..FIRST_UNSUCCESSFUL_STATUS).contains(&status)
}

/// How a gateway reports a call its DEPENDENCY — the service behind a connector target —
/// answered without serving: the exception a failed dependency is named by, then that
/// failure as the document a client reads it out of.
///
/// The exception is the gateway's own. Everything in the document is the call and its
/// answer: the error TYPE the service's envelope named (as it named it, namespace and all),
/// the SENTENCE it stated, the STATUS it answered, and the SERVICE and OPERATION the gateway
/// called — so a caller branches on the dependency's own failure, and on which call of which
/// service had it, and nothing here words a reason of its own.
///
/// `error_type_in_body` is whether the called service's protocol names the failed shape in
/// the BODY it answers with ([`connector::ConnectorCall::names_error_type_in_body`]), which
/// is the document read here. An answer that carries no such name states no type: one whose
/// protocol names it elsewhere is reported as the [`UNKNOWN_ERROR`] it is to this reading,
/// and one whose protocol names it here but did not is named by the gateway's own exception.
fn dependency_failure(
    status: u16,
    body: &[u8],
    service: &str,
    operation: &str,
    error_type_in_body: bool,
) -> String {
    let envelope: Option<Value> = ::serde_json::from_slice(body).ok();
    let envelope = envelope.filter(Value::is_object);
    let stated = |member: &str| -> Option<String> {
        envelope
            .as_ref()?
            .get(member)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let error_type = if error_type_in_body {
        stated(::service_common::error_type_locator::SHAPE_DISCRIMINATOR)
            .unwrap_or_else(|| DEPENDENCY_FAILED.to_string())
    } else {
        UNKNOWN_ERROR.to_string()
    };
    let error_message = stated("message")
        .or_else(|| stated("Message"))
        .unwrap_or_else(|| payload_text(body));
    let detail = json!({
        "errorType": error_type,
        "errorMessage": error_message,
        "statusCode": status,
        "service": service,
        "operation": operation,
    });
    format!("{DEPENDENCY_FAILED}{DEPENDENCY_FAILED_SEPARATOR}{detail}")
}

/// The exception a gateway names a call that failed in the service behind a connector target
/// by, and the separator the document stating that failure follows it after.
///
/// Both are the RECORDED wording of such a tool error: the recorded client reads the text as
/// the exception name, this separator and then a JSON document whose `errorType`,
/// `errorMessage`, `statusCode`, `service` and `operation` it branches on — which is what
/// [`dependency_failure`] writes, with every value in it read off the call and the answer.
/// The exception itself is the one AWS names a failed dependency by across its agent APIs
/// (`DependencyFailedException`, modelled by the agent runtime's own API); this service's
/// control-plane model declares no error for an MCP tool call, which is not a modelled
/// operation at all.
const DEPENDENCY_FAILED: &str = "DependencyFailedException";
/// See [`DEPENDENCY_FAILED`].
const DEPENDENCY_FAILED_SEPARATOR: &str = " - ";

/// The `errorType` a failed dependency is reported with when its answer names no error shape
/// to this reading: RECORDED for a connector whose service answers a REST envelope, which
/// names the shape outside the body this document is read from.
const UNKNOWN_ERROR: &str = "UnknownError";


/// What a target's unsuccessful answer is relayed as: the fixed text a gateway relays an
/// upstream HTTP failure by, carrying the STATUS the upstream answered and, after the
/// separator, the BODY it carried, byte for byte.
///
/// Only those two are variable, and both are read off the answer; nothing here words a
/// reason of its own. That is also what the text is FOR: a client splits it at
/// [`RELAYED_FAILURE_SEPARATOR`] to recover the upstream status and the document the
/// upstream answered with, so neither may be reworded or re-rendered on the way through.
fn relayed_answer(status: u16, body: &[u8]) -> String {
    format!(
        "{RELAYED_FAILURE_PREFIX}{status}{RELAYED_FAILURE_SEPARATOR}{}",
        String::from_utf8_lossy(body)
    )
}

/// The fixed text a gateway relays an upstream HTTP failure of a target by, and the
/// separator the upstream's own body follows the status after.
///
/// Both are the RECORDED wording of such a tool error, which is the only account of it:
/// the text is not a modelled shape of this service, whose control-plane model declares no
/// error for an MCP tool call at all.
const RELAYED_FAILURE_PREFIX: &str = "Client error: API request failed with status: ";
/// See [`RELAYED_FAILURE_PREFIX`].
const RELAYED_FAILURE_SEPARATOR: &str = " - ";

/// The lowest and the first-unsuccessful HTTP status an endpoint SERVED a request with: the
/// 2xx range, outside which it answered without serving the request.
const LOWEST_SUCCESS_STATUS: u16 = 200;
/// See [`LOWEST_SUCCESS_STATUS`].
const FIRST_UNSUCCESSFUL_STATUS: u16 = 300;

/// A `tools/call` result reporting a TOOL failure: the one text item saying what went
/// wrong, with `isError` set.
fn tool_error_result(text: String) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": true})
}

/// The function's response payload as the text content of a tool result.
///
/// A tool's content is the JSON envelope a client parses: the string the function
/// returned when it returned one, the JSON document it returned otherwise, and — for a
/// response that is not JSON at all — that payload's own text carried under the
/// [`NON_JSON_CONTENT_MEMBER`] member of an object, so a client reading tool content as
/// JSON is never handed bytes it cannot parse.
fn payload_text(payload: &[u8]) -> String {
    match ::serde_json::from_slice::<Value>(payload) {
        Ok(Value::String(text)) => text,
        Ok(document) => document.to_string(),
        // Not JSON at all: the bytes as they arrived, wrapped.
        Err(_) => {
            json!({NON_JSON_CONTENT_MEMBER: String::from_utf8_lossy(payload)}).to_string()
        }
    }
}

/// The member a target response that is not JSON is relayed under.
const NON_JSON_CONTENT_MEMBER: &str = "content";

/// One tool's `inputSchema` / `outputSchema` as the JSON Schema object MCP carries, built
/// from the [`SchemaDefinition`] the target declared.
///
/// Every member of the modelled shape is a JSON Schema keyword of the same name
/// (`smithy_query shape=SchemaDefinition`: `type`, `properties`, `required`, `items`,
/// `description`), so the projection is member for member and adds nothing. Properties
/// are written in sorted key order, so one stored target always renders one document.
fn json_schema(schema: &SchemaDefinition) -> Value {
    json_schema_to_depth(schema, 0)
}

/// How deep a declared schema is projected. A schema arrives as the JSON body of
/// `CreateGatewayTarget`, whose own parser bounds nesting well below this, so no stored
/// schema reaches it; it is here so this walk stays total — and bounded on the request
/// thread — whatever a target holds.
const MAX_SCHEMA_DEPTH: usize = 64;

/// [`json_schema`] at nesting level `depth`: past [`MAX_SCHEMA_DEPTH`] only the type is
/// projected, so the walk cannot recurse without bound.
fn json_schema_to_depth(schema: &SchemaDefinition, depth: usize) -> Value {
    let mut document = Map::new();
    document.insert("type".to_string(), json!(schema.r#type));
    if depth >= MAX_SCHEMA_DEPTH {
        return Value::Object(document);
    }
    if let Some(description) = &schema.description {
        document.insert("description".to_string(), json!(description));
    }
    if let Some(properties) = &schema.properties {
        let mut rendered = Map::new();
        let mut names: Vec<&String> = properties.keys().collect();
        names.sort();
        for name in names {
            if let Some(property) = properties.get(name) {
                rendered.insert(name.clone(), json_schema_to_depth(property, depth + 1));
            }
        }
        document.insert("properties".to_string(), Value::Object(rendered));
    }
    if let Some(required) = &schema.required {
        document.insert("required".to_string(), json!(required));
    }
    if let Some(items) = &schema.items {
        document.insert("items".to_string(), json_schema_to_depth(items, depth + 1));
    }
    Value::Object(document)
}

/// One JSON-RPC request message, as this surface reads it.
#[derive(Debug)]
struct JsonRpcRequest<'m> {
    /// The id to answer under, or `None` for a notification, which is not answered.
    id: Option<Value>,
    method: &'m str,
    params: Option<&'m Value>,
}

impl<'m> JsonRpcRequest<'m> {
    /// `message` as a JSON-RPC 2.0 request, or `None` when it is not one: a batch, a
    /// scalar, a missing or non-string `method`, or a `jsonrpc` member that is not
    /// exactly `"2.0"`.
    fn of(message: &'m Value) -> Option<Self> {
        let object = message.as_object()?;
        if object.get("jsonrpc").and_then(Value::as_str) != Some(JSONRPC_VERSION) {
            return None;
        }
        let method = object.get("method").and_then(Value::as_str)?;
        // "An identifier established by the Client that MUST contain a String, Number, or
        // NULL value if included" — and MCP forbids the null id, so a message carrying
        // one is read as a notification rather than answered under it.
        let id = object
            .get("id")
            .filter(|id| id.is_string() || id.is_number())
            .cloned();
        Some(Self {
            id,
            method,
            params: object.get("params"),
        })
    }
}

/// Which transport one answer travels as, read off what the request states it accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Transport {
    /// A single JSON document, for a client that accepts no event stream.
    Json,
    /// MCP's streamable-HTTP event stream, for a client that accepts one.
    EventStream,
}

impl Transport {
    /// The transport `req` negotiated.
    fn of(req: &RtRequest) -> Self {
        if accepts_event_stream(req) {
            Self::EventStream
        } else {
            Self::Json
        }
    }
}

/// Whether the request states it accepts MCP's event-stream transport: any media range of
/// any `Accept` header value naming [`EVENT_STREAM_CONTENT_TYPE`], whatever position it
/// holds in the list — a client that can read the stream is answered on it.
fn accepts_event_stream(req: &RtRequest) -> bool {
    req.headers().get_all("accept").any(|value| {
        value.split(',').any(|range| {
            range
                .split(';')
                .next()
                .is_some_and(|media| media.trim().eq_ignore_ascii_case(EVENT_STREAM_CONTENT_TYPE))
        })
    })
}

/// The MESSAGE a JSON-RPC response carrying a result is, before any transport carries it
/// and before the gateway's RESPONSE interceptors have seen it.
fn jsonrpc_result_body(id: Value, result: Value) -> Value {
    json!({"jsonrpc": JSONRPC_VERSION, "id": id, "result": result})
}

/// The MESSAGE a JSON-RPC response carrying an error object is (JSON-RPC 2.0 §5.1), for
/// the same reason as [`jsonrpc_result_body`].
fn jsonrpc_error_body(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": id,
        "error": {"code": code, "message": message},
    })
}

/// A JSON-RPC response carrying an error object (JSON-RPC 2.0 §5.1).
fn jsonrpc_error(
    transport: Transport,
    status: u16,
    id: Value,
    code: i64,
    message: &str,
) -> RtResponse {
    jsonrpc_response(
        transport,
        status,
        &json!({
            "jsonrpc": JSONRPC_VERSION,
            "id": id,
            "error": {"code": code, "message": message},
        }),
    )
}

/// One JSON-RPC message on the transport the request negotiated.
fn jsonrpc_response(transport: Transport, status: u16, body: &Value) -> RtResponse {
    match transport {
        Transport::Json => json_response(status, body),
        Transport::EventStream => event_stream_response(status, body),
    }
}

/// One JSON-RPC message as the single SSE event of an event-stream answer: the message
/// event type, then the message itself as the event's `data`, terminated by the blank line
/// that ends an SSE event.
fn event_stream_response(status: u16, body: &Value) -> RtResponse {
    let framed = format!(
        "event: {EVENT_STREAM_MESSAGE_EVENT}\ndata: {body}\n\n"
    );
    let mut answer = RtResponse::new(answered_status(status), SdkBody::from(framed));
    let headers = answer.headers_mut();
    headers.insert("content-type", EVENT_STREAM_CONTENT_TYPE);
    // An event stream is a live exchange, never a document to be held: SSE states that a
    // client must not cache one.
    headers.insert("cache-control", "no-cache");
    answer
}

/// The answer to a notification: accepted, with no body, because a notification has no
/// response.
fn accepted() -> RtResponse {
    RtResponse::new(
        StatusCode::try_from(202).expect("202 is a valid status"),
        SdkBody::empty(),
    )
}

/// A failure of the endpoint itself, in this service's `restJson1` error envelope: the
/// `__type` a client branches on, the header the protocol carries it in, and a sentence
/// that quotes nothing from the request.
///
/// `pub(super)` because it is this service's ONE rendering of an error answered outside the
/// framework's own refusal channel: [`super::client_token`] answers the idempotency-token
/// conflict through it, so no seam of this service can shape that envelope differently.
pub(super) fn aws_error(status: u16, code: &str, message: &str) -> RtResponse {
    let mut answer = json_response(status, &json!({"__type": code, "message": message}));
    answer
        .headers_mut()
        .insert("x-amzn-errortype", code.to_string());
    answer
}

/// One JSON answer on this wire.
fn json_response(status: u16, body: &Value) -> RtResponse {
    let mut answer = RtResponse::new(answered_status(status), SdkBody::from(body.to_string()));
    answer
        .headers_mut()
        .insert("content-type", JSON_CONTENT_TYPE);
    answer
}

/// `status` as the status an answer carries.
///
/// Every status this module names is one it can answer with; a value that is NOT an HTTP
/// status is answered as the failure inside the gateway it is, because nothing here can
/// frame a response under it. No panic: an answer's status is not always a constant of this
/// module — an interceptor's own answer carries one it stated ([`interceptors`]).
fn answered_status(status: u16) -> StatusCode {
    StatusCode::try_from(status).unwrap_or_else(|_| {
        ::tracing::warn!(status, "a gateway answer stated no HTTP status");
        StatusCode::try_from(INTERCEPTION_FAILED_STATUS)
            .expect("the fallback status is a constant of this module")
    })
}

/// `value` as a message quotes it: ASCII graphic characters only and at most
/// [`MAX_QUOTED_LEN`] of them, so a message cannot carry control characters or an
/// unbounded run of a caller's own text.
fn bounded(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(MAX_QUOTED_LEN)
        .collect()
}

/// The first path segments the SIBLING AgentCore plane — the DATA plane this service shares
/// the `bedrock-agentcore` signing name with
/// (`services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore`) — publishes its
/// resource families under.
///
/// Source: `smithy_query(query="digest", model_path="services/\
/// service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/smithy-model/\
/// com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json")`, the first segment of every
/// `http.uri` it binds.
///
/// A target NAME is the caller's, and these segments are not the caller's to take over: the
/// two services are separated by the endpoint host and the modelled route, so a target named
/// like one of these families would make this service claim that plane's requests as well and
/// leave the router — which refuses rather than guesses — with two claimants. A target of such
/// a name is reached at the gateway's own published path, which carries the gateway and names
/// no family at all.
const SIBLING_RESOURCE_FAMILIES: &[&str] = &[
    "ab-tests",
    "agentinsights",
    "browser-profiles",
    "browsers",
    "capacity-providers",
    "code-interpreters",
    "datasets",
    "evaluations",
    "harnesses",
    "identities",
    "memories",
    "payments",
    "recommendations",
    "registry-records",
    "runtimes",
    "web-search",
];

/// Whether the first segment of `path` names one of [`SIBLING_RESOURCE_FAMILIES`].
fn names_a_sibling_resource_family(path: &str) -> bool {
    ::service_common::data_plane_addressing::first_segment(path)
        .is_some_and(|(segment, _rest)| SIBLING_RESOURCE_FAMILIES.contains(&segment))
}

/// The gateway a request addressed at THIS EMULATOR's own endpoint with a target's path
/// alone names, or `None` for a path that names no such target.
///
/// AWS publishes a gateway at an endpoint of its OWN, and every path that gateway serves —
/// its protocol's transport path and one path per target — is published under that endpoint's
/// origin, so a client composes a target's path onto the ORIGIN of the `gatewayUrl` it holds.
/// This emulator ALSO answers each gateway at an address of its own with the gateway named in
/// the PATH ([`state::GATEWAY_PLANE_SEGMENT`]), for a client that can dial no other address —
/// and the origin of THAT address carries no gateway, so the address such a client builds is
/// this emulator's endpoint with the target's path alone. The gateway it names is the one
/// that publishes that target
/// ([`state::ComAmazonawsBedrockagentcorecontrolState::gateway_publishing_passthrough_target`]),
/// which is the gateway the address named before the origin was rewritten; a target name two
/// gateways publish names neither, and the address addresses nothing.
///
/// A first segment the SIBLING AgentCore plane publishes a resource family under names no
/// target here ([`SIBLING_RESOURCE_FAMILIES`]): that address space is not a target name's to
/// take over, and such a target is reached at the gateway's own published path.
pub fn gateway_publishing_target_path<Eng: Send + Sync + 'static>(
    engine: &Eng,
    path: &str,
) -> Option<String> {
    let (target_name, _at_target) =
        ::service_common::data_plane_addressing::first_segment(path)?;
    if target_name.is_empty() || names_a_sibling_resource_family(path) {
        return None;
    }
    let store = state::service_state(engine)?;
    let gateway_id = store
        .lock()
        .gateway_publishing_passthrough_target(target_name)
        .map(|gateway| gateway.gateway_id.clone());
    gateway_id
}

/// Whether `path` addresses a resource a gateway of this emulator publishes at THIS
/// EMULATOR's own endpoint with that resource's path alone — a passthrough target's path, read
/// the way [`gateway_publishing_target_path`] reads one, or an inference operation's path,
/// read the way [`inference::gateway_publishing_inference_path`] reads one — which is what
/// makes such an address this service's to claim and to answer.
pub fn addresses_a_published_target_path<Eng: Send + Sync + 'static>(
    engine: &Eng,
    path: &str,
) -> bool {
    gateway_publishing_target_path(engine, path).is_some()
        || inference::gateway_publishing_inference_path(engine, path).is_some()
}

/// Whether `req` addresses a gateway endpoint of this emulator — either of the addresses it
/// answers a gateway at ([`state::published_gateway_url`]): the gateway's own endpoint host,
/// which is the one it publishes, or a path of this emulator's own endpoint naming this
/// plane.
pub fn addresses_gateway_endpoint(req: &RtRequest) -> bool {
    host_of(req)
        .and_then(state::gateway_endpoint_identity)
        .is_some()
        || state::gateway_plane_path(::service_common::request_path(req.uri())).is_some()
}

/// Whether a buffered request addresses a gateway endpoint of this emulator.
///
/// Reads the `Host` header an HTTP/1 request carries, else the authority an HTTP/2
/// request carries on its URI (`http` parses `:authority` onto the URI rather than
/// exposing it as a header) — and, for the path form, the request path, which carries no
/// host at all.
pub fn addresses_gateway_endpoint_parts(parts: &http::request::Parts) -> bool {
    if state::gateway_plane_path(::service_common::request_path(&parts.uri.to_string())).is_some() {
        return true;
    }
    let host = match parts.headers.get("host").and_then(|host| host.to_str().ok()) {
        Some(host) => host,
        None => match parts.uri.authority() {
            Some(authority) => authority.as_str(),
            None => return false,
        },
    };
    state::gateway_endpoint_identity(host).is_some()
}

/// The host a runtime-API request addresses: its `Host` header, else the authority of its
/// absolute-form URI.
fn host_of(req: &RtRequest) -> Option<&str> {
    match req.headers().get("host") {
        Some(host) => Some(host),
        None => authority_of(req.uri()),
    }
}

/// The authority of an absolute request URI, or `None` when the URI is origin-form.
fn authority_of(uri: &str) -> Option<&str> {
    let (_scheme, rest) = uri.split_once("://")?;
    Some(match rest.find('/') {
        Some(path_start) => &rest[..path_start],
        None => rest,
    })
}

/// Whether the request PRESENTS a SigV4 credential at all, in either of the two presentations
/// SigV4 has — the `Authorization` header a signing client writes, or the `X-Amz-*` query
/// parameters a presigned URL carries — read through the tree's ONE reading of that rule
/// ([`::service_common::sigv4_presentation`]), so a header naming another scheme, or a field
/// whose name merely resembles one of SigV4's, presents nothing.
///
/// This is a reading of the REQUEST and NOT an authentication result. Whether the signature over
/// the presented credential verifies is the emulator's own check, made by its front door before
/// this surface is reached: the surface declares the SigV4 scheme ([`DATA_PLANE_AUTH_SCHEMES`]),
/// so the router authenticates the request against the credential store
/// (`::smithy_server_runtime::MultiServiceRouter::authenticate`) and a request whose signature
/// does not verify never reaches a handler — which is also why a service never checks a
/// signature itself. What is left for a gateway's own inbound authorizer to decide is the
/// request that presents NO credential, which is the 401 ([`unauthenticated`]) rather than a
/// refusal of a credential.
pub fn presents_a_sigv4_credential(req: &RtRequest) -> bool {
    ::service_common::authentication_refusal::presented_credential(req).credential
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One unsigned request as the refusal seam reads it: the address it was made to and the
    /// body it carried.
    fn unsigned_request(host: &str, path: &str, body: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::from(body.to_string()));
        req.set_method("POST").expect("POST is a valid method");
        req.set_uri(path).expect("the path is a valid request target");
        req.headers_mut().insert("host", host.to_string());
        req.headers_mut()
            .insert("accept", "application/json, text/event-stream");
        req
    }

    /// RULE: a caller the gateway endpoint did not AUTHENTICATE is refused 401 in the envelope
    /// the ADDRESS speaks — the JSON-RPC authentication error under the id the request carried
    /// on the transport path the gateway's MCP protocol publishes, the service's modelled error
    /// envelope on an address of the endpoint that serves no JSON-RPC.
    #[test]
    fn an_unauthenticated_caller_is_refused_in_the_envelope_its_address_speaks() {
        let host = state::gateway_endpoint_host("us-west-2", "testgw-0123456789");
        let plane = format!(
            "/{namespace}/{plane}/testgw-0123456789{transport}",
            namespace = ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE,
            plane = state::GATEWAY_PLANE_SEGMENT,
            transport = state::GATEWAY_MCP_PATH,
        );
        // (case, host, path, body, the JSON-RPC message expected, or `None` for the modelled
        // envelope)
        //
        // The rows span what the rule generalises over: which of the two addresses this
        // emulator publishes a gateway at, how a client joined the transport path onto the URL
        // it holds, the form of the id the refused call carried, and an address of the same
        // endpoint that speaks no JSON-RPC at all.
        let rows: Vec<(&str, &str, String, &str, Option<Value>)> = vec![
            (
                "the published transport path, a numeric id",
                &host,
                state::GATEWAY_MCP_PATH.to_string(),
                r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{}}"#,
                Some(json!(3)),
            ),
            (
                "the transport path joined onto itself, a string id",
                &host,
                format!("{}{}", state::GATEWAY_MCP_PATH, state::GATEWAY_MCP_PATH),
                r#"{"jsonrpc":"2.0","id":"call-7","method":"tools/list"}"#,
                Some(json!("call-7")),
            ),
            (
                "a call carrying no id",
                &host,
                state::GATEWAY_MCP_PATH.to_string(),
                r#"{"jsonrpc":"2.0","method":"tools/list"}"#,
                Some(Value::Null),
            ),
            (
                "a body that is no JSON document at all",
                &host,
                state::GATEWAY_MCP_PATH.to_string(),
                "not json",
                Some(Value::Null),
            ),
            (
                "an address of this emulator's own naming the gateway in its path",
                "localhost:9297",
                plane.clone(),
                r#"{"jsonrpc":"2.0","id":11,"method":"ping"}"#,
                Some(json!(11)),
            ),
            (
                "a path of the same endpoint that serves no JSON-RPC",
                &host,
                "/orders/list".to_string(),
                r#"{"jsonrpc":"2.0","id":3,"method":"tools/call"}"#,
                None,
            ),
        ];
        for (case, host, path, body, expected_id) in rows {
            let refused = unauthenticated(&unsigned_request(host, &path, body));
            let answered: Value = ::serde_json::from_slice(
                refused.body().bytes().expect("the refusal carries a body"),
            )
            .expect("the refusal is one JSON document");
            assert_eq!(
                refused.status().as_u16(),
                401,
                "case {case:?}: expected HTTP 401, got {} with {answered}",
                refused.status().as_u16()
            );
            match expected_id {
                Some(id) => assert_eq!(
                    answered,
                    json!({
                        "jsonrpc": JSONRPC_VERSION,
                        "id": id,
                        "error": {
                            "code": AUTHENTICATION_ERROR,
                            "message": AUTHENTICATION_ERROR_MESSAGE,
                        },
                    }),
                    "case {case:?}: expected the JSON-RPC authentication error under id {id}, \
                     got {answered}"
                ),
                None => assert_eq!(
                    answered,
                    json!({"__type": UNAUTHORIZED, "message": NOT_AUTHORIZED}),
                    "case {case:?}: expected the modelled error envelope, got {answered}"
                ),
            }
        }
    }

    /// RULE: the content a tool result carries is the JSON envelope a client parses — the
    /// string a target returned, the document it returned, and the payload's own text under
    /// the `content` member of an object for a response that is no JSON at all.
    #[test]
    fn a_targets_response_is_relayed_as_the_json_envelope_a_client_parses() {
        // (case, the bytes the target answered with, the content item they are relayed as)
        //
        // The rows span the forms a response can take: every JSON value a target can
        // return, and the responses that are no JSON document at all.
        let rows: Vec<(&str, &str, &str)> = vec![
            (
                "a JSON object",
                r#"{"total": 5}"#,
                // Relayed as the document it is, compactly.
                r#"{"total":5}"#,
            ),
            ("a JSON array", "[1, 2]", "[1,2]"),
            ("a JSON string", r#""plain text""#, "plain text"),
            ("a JSON number", "5", "5"),
            ("a JSON null", "null", "null"),
            // `NaN` is the token a runtime writes for a value JSON has no literal for, so
            // the payload is not a JSON document.
            ("a payload that is no JSON document", "NaN", r#"{"content":"NaN"}"#),
            ("a payload that is prose", "not json at all", r#"{"content":"not json at all"}"#),
            ("no payload at all", "", r#"{"content":""}"#),
            (
                "a payload carrying a quote",
                "say \"go\"",
                r#"{"content":"say \"go\""}"#,
            ),
        ];
        for (case, answered, expected) in rows {
            let relayed = payload_text(answered.as_bytes());
            assert_eq!(
                relayed, expected,
                "case {case:?}: expected {expected:?}, got {relayed:?}"
            );
            // Whatever the target wrote, the content item a client reads is JSON.
            assert!(
                ::serde_json::from_str::<Value>(&relayed).is_ok()
                    || ::serde_json::from_slice::<Value>(answered.as_bytes())
                        .is_ok_and(|value| value.is_string()),
                "case {case:?}: expected the content to be readable as JSON, got {relayed:?}"
            );
        }
    }

    /// RULE: an invocation that produced no response is one tool error carrying the fixed
    /// sentence and nothing of the failure behind it; one that produced a response is that
    /// response, with `isError` clear.
    #[test]
    fn an_invocation_that_produced_no_response_reports_one_fixed_sentence() {
        // (case, what the invocation answered, isError, the one text item expected)
        let rows: Vec<(&str, Result<state::LambdaInvocation, String>, bool, &str)> = vec![
            (
                "a response the function returned",
                Ok(state::LambdaInvocation {
                    payload: br#"{"total":5}"#.to_vec(),
                    function_error: None,
                }),
                false,
                r#"{"total":5}"#,
            ),
            (
                "a function that failed",
                Ok(state::LambdaInvocation {
                    payload: br#"{"errorType":"Function.ResponseSizeTooLarge"}"#.to_vec(),
                    function_error: Some("Unhandled".to_string()),
                }),
                true,
                TOOL_INVOCATION_FAILED,
            ),
            (
                "an invocation that was refused",
                Err("ResourceNotFoundException: no such function".to_string()),
                true,
                TOOL_INVOCATION_FAILED,
            ),
        ];
        for (case, outcome, is_error, expected) in rows {
            let result = tool_call_result(outcome);
            assert_eq!(
                result,
                json!({"content": [{"type": "text", "text": expected}], "isError": is_error}),
                "case {case:?}: expected the one text item {expected:?} with isError \
                 {is_error}, got {result}"
            );
        }
    }

    /// RULE: a call naming a tool the gateway does not serve is refused by name, and an
    /// answer the target did not serve the call with is relayed as the fixed text an
    /// upstream HTTP failure is relayed by, carrying that status and that body.
    #[test]
    fn an_answer_the_target_did_not_serve_is_relayed_as_the_answer_it_is() {
        // (case, the status the target answered, the body text, the relayed text)
        //
        // The rows differ along the answer: the status (a refusal, a resolution failure,
        // one outside the statuses a reason phrase is published for, a server failure) and
        // the body (a JSON document, text that is no JSON at all, none at all).
        let rows: Vec<(&str, u16, &str, &str)> = vec![
            (
                "an authorization the target refused",
                403,
                r#"{"Message":"User: x is not authorized"}"#,
                "Client error: API request failed with status: 403 - \
                 {\"Message\":\"User: x is not authorized\"}",
            ),
            (
                "a request the target serves nothing for",
                404,
                r#"{"message":"Not Found"}"#,
                "Client error: API request failed with status: 404 - {\"message\":\"Not Found\"}",
            ),
            (
                "a status with no reason phrase of its own",
                599,
                "unreadable",
                "Client error: API request failed with status: 599 - unreadable",
            ),
            (
                "an answer carrying no body",
                500,
                "",
                "Client error: API request failed with status: 500 - ",
            ),
        ];
        for (case, status, body, expected) in rows {
            let result = stage_call_result(rest_api_stage::StageAnswer::Answered {
                status,
                content_type: None,
                body: body.as_bytes().to_vec(),
            });
            assert_eq!(
                result,
                json!({"content": [{"type": "text", "text": expected}], "isError": true}),
                "case {case:?}: expected the relayed answer {expected:?}, got {result}"
            );
        }
        // A call nothing answered carries the one fixed sentence instead.
        let unreached = stage_call_result(rest_api_stage::StageAnswer::Unreached(
            "nothing serves that invoke url".to_string(),
        ));
        assert_eq!(
            unreached,
            json!({
                "content": [{"type": "text", "text": TOOL_INVOCATION_FAILED}],
                "isError": true,
            }),
            "case \"a call nothing answered\": got {unreached}"
        );
        // A tool the gateway does not serve is refused by the name that was called.
        for (case, called, expected) in [
            ("a qualified name", "orders___createOrder", "Unknown tool: orders___createOrder"),
            ("an unqualified name", "createOrder", "Unknown tool: createOrder"),
            ("a name carrying a control character", "a\nb", "Unknown tool: ab"),
        ] {
            let message = unknown_tool(called);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// RULE: a call the service behind a CONNECTOR target answered without serving is
    /// reported as the exception a failed dependency is named by, followed by that failure as
    /// a document: the type and sentence that service stated, the status it answered, and
    /// which operation of which service was called.
    #[test]
    fn a_connector_call_the_service_did_not_serve_is_a_dependency_failure() {
        /// The service and the operation every row below is a call of.
        const SERVICE: &str = "states";
        /// See [`SERVICE`].
        const OPERATION: &str = "SendTaskSuccess";
        // (case, the status it answered, the body it carried, the document the tool's error
        // carries after the exception it names)
        //
        // The rows differ along what the answer carries: a code with a sentence, a
        // namespace-qualified code, a code alone, a body that names no error shape at all,
        // and a body that is not JSON.
        let rows: Vec<(&str, u16, &str, Value)> = vec![
            (
                "a code and its sentence",
                400,
                r#"{"__type":"InvalidOutput","message":"Invalid Output: 'x' is not valid JSON."}"#,
                json!({
                    "errorType": "InvalidOutput",
                    "errorMessage": "Invalid Output: 'x' is not valid JSON.",
                    "statusCode": 400,
                    "service": SERVICE,
                    "operation": OPERATION,
                }),
            ),
            (
                "a namespace-qualified code, and the other spelling of the sentence",
                400,
                r#"{"__type":"com.amazonaws.sfn#TaskTimedOut","Message":"Task Timed Out"}"#,
                json!({
                    "errorType": "com.amazonaws.sfn#TaskTimedOut",
                    "errorMessage": "Task Timed Out",
                    "statusCode": 400,
                    "service": SERVICE,
                    "operation": OPERATION,
                }),
            ),
            (
                "a code stating no sentence",
                400,
                r#"{"__type":"InvalidToken"}"#,
                json!({
                    "errorType": "InvalidToken",
                    "errorMessage": r#"{"__type":"InvalidToken"}"#,
                    "statusCode": 400,
                    "service": SERVICE,
                    "operation": OPERATION,
                }),
            ),
            (
                "an answer naming no error shape, whose text is the sentence",
                500,
                r#"{"failed":true}"#,
                json!({
                    "errorType": "DependencyFailedException",
                    "errorMessage": r#"{"failed":true}"#,
                    "statusCode": 500,
                    "service": SERVICE,
                    "operation": OPERATION,
                }),
            ),
            (
                "an answer that is not JSON at all",
                502,
                "unreadable",
                json!({
                    "errorType": "DependencyFailedException",
                    "errorMessage": r#"{"content":"unreadable"}"#,
                    "statusCode": 502,
                    "service": SERVICE,
                    "operation": OPERATION,
                }),
            ),
        ];
        for (case, status, body, expected) in rows {
            let result = connector_call_result(
                rest_api_stage::StageAnswer::Answered {
                    status,
                    content_type: None,
                    body: body.as_bytes().to_vec(),
                },
                SERVICE,
                OPERATION,
                true,
            );
            assert_eq!(
                result["isError"],
                json!(true),
                "case {case:?}: expected a tool failure, got {result}"
            );
            let text = result["content"][0]["text"].as_str().unwrap_or_default();
            // Read the way a client reads such a text: the exception the gateway named,
            // then the answer the service gave as the document it is.
            let (named, detail) = text
                .split_once(DEPENDENCY_FAILED_SEPARATOR)
                .unwrap_or_else(|| panic!("case {case:?}: expected a relayed failure, got {text}"));
            assert_eq!(
                named, DEPENDENCY_FAILED,
                "case {case:?}: expected the failed dependency to be named, got {text}"
            );
            let carried: Value = ::serde_json::from_str(detail).unwrap_or_else(|error| {
                panic!("case {case:?}: expected the failure as a document, got {error} for {detail}")
            });
            assert_eq!(
                carried, expected,
                "case {case:?}: expected the answer {expected}, got {carried}"
            );
        }
        // A call the service SERVED is its own answer, which is the tool's result.
        let served = connector_call_result(
            rest_api_stage::StageAnswer::Answered {
                status: 200,
                content_type: None,
                body: br#"{"executionArn":"arn:aws:states:us-west-2:000000000000:execution:a:b"}"#
                    .to_vec(),
            },
            SERVICE,
            OPERATION,
            true,
        );
        assert_eq!(
            served,
            json!({
                "content": [{
                    "type": "text",
                    "text": r#"{"executionArn":"arn:aws:states:us-west-2:000000000000:execution:a:b"}"#,
                }],
                "isError": false,
            }),
            "case \"a call the service served\": got {served}"
        );
        // One nothing answered carries the one fixed sentence instead.
        let unreached = connector_call_result(
            rest_api_stage::StageAnswer::Unreached("nothing serves that service".to_string()),
            SERVICE,
            OPERATION,
            true,
        );
        assert_eq!(
            unreached,
            json!({
                "content": [{"type": "text", "text": TOOL_INVOCATION_FAILED}],
                "isError": true,
            }),
            "case \"a call nothing answered\": got {unreached}"
        );
    }

    /// RULE: the `errorType` a failed dependency is reported with is the shape its answer
    /// names in the body this document is read from; a connector whose service answers an
    /// envelope that names the shape elsewhere states none to this reading, and the failure
    /// is reported as `UnknownError`.
    #[test]
    fn a_rest_dependency_states_no_error_type_in_the_document_it_answers() {
        /// The service and the operation every row below is a call of: the one a
        /// knowledge-base connector tool calls, which answers a REST envelope.
        const SERVICE: &str = "bedrock";
        /// See [`SERVICE`].
        const OPERATION: &str = "Retrieve";
        // (case, the status it answered, the body it carried, the sentence the document
        // states)
        //
        // The rows differ along what the REST answer carries: the sentence alone, a body that
        // also names a shape (which this reading does not take, because the protocol does not
        // name it there), the other spelling of the sentence, and a body that is not JSON.
        let rows: Vec<(&str, u16, &str, &str)> = vec![
            (
                "a sentence alone",
                400,
                r#"{"message":"1 validation error detected"}"#,
                "1 validation error detected",
            ),
            (
                "a body that also names a shape",
                400,
                r#"{"__type":"ValidationException","message":"1 validation error detected"}"#,
                "1 validation error detected",
            ),
            (
                "the other spelling of the sentence",
                404,
                r#"{"Message":"Could not find knowledge base"}"#,
                "Could not find knowledge base",
            ),
            (
                "an answer that is not JSON at all",
                502,
                "unreadable",
                r#"{"content":"unreadable"}"#,
            ),
        ];
        for (case, status, body, sentence) in rows {
            let result = connector_call_result(
                rest_api_stage::StageAnswer::Answered {
                    status,
                    content_type: None,
                    body: body.as_bytes().to_vec(),
                },
                SERVICE,
                OPERATION,
                false,
            );
            assert_eq!(
                result["isError"],
                json!(true),
                "case {case:?}: expected a tool failure, got {result}"
            );
            let text = result["content"][0]["text"].as_str().unwrap_or_default();
            let (named, detail) = text
                .split_once(DEPENDENCY_FAILED_SEPARATOR)
                .unwrap_or_else(|| panic!("case {case:?}: expected a relayed failure, got {text}"));
            assert_eq!(
                named, DEPENDENCY_FAILED,
                "case {case:?}: expected the failed dependency to be named, got {text}"
            );
            let carried: Value = ::serde_json::from_str(detail).unwrap_or_else(|error| {
                panic!("case {case:?}: expected the failure as a document, got {error} for {detail}")
            });
            assert_eq!(
                carried,
                json!({
                    "errorType": UNKNOWN_ERROR,
                    "errorMessage": sentence,
                    "statusCode": status,
                    "service": SERVICE,
                    "operation": OPERATION,
                }),
                "case {case:?}: got {carried}"
            );
        }
    }

    /// RULE: the members a call leaves out of the ones its tool's schema REQUIRES are
    /// reported, in the order the schema declares them, and nothing else is.
    #[test]
    fn the_missing_required_members_are_the_ones_the_schema_declares() {
        let schema = |required: Option<Vec<&str>>| SchemaDefinition {
            r#type: "object".to_string(),
            properties: None,
            required: required
                .map(|names| names.into_iter().map(ToString::to_string).collect()),
            items: None,
            description: None,
        };
        /// One row: the case, the members the schema requires, the arguments carried and
        /// the ones reported missing.
        type Row<'r> = (&'r str, Option<Vec<&'r str>>, Value, Vec<&'r str>);
        let rows: Vec<Row<'_>> = vec![
            (
                "one of two carried",
                Some(vec!["left", "right"]),
                json!({"left": 1}),
                vec!["right"],
            ),
            (
                "neither carried",
                Some(vec!["left", "right"]),
                json!({}),
                vec!["left", "right"],
            ),
            (
                "both carried, beside a member the schema does not require",
                Some(vec!["left", "right"]),
                json!({"left": 1, "right": 2, "label": "sum"}),
                Vec::new(),
            ),
            (
                "a schema requiring nothing",
                None,
                json!({}),
                Vec::new(),
            ),
            (
                "a schema requiring nothing, with an empty list",
                Some(Vec::new()),
                json!({}),
                Vec::new(),
            ),
            (
                "a required member carried as null, which is still carried",
                Some(vec!["left"]),
                json!({"left": Value::Null}),
                Vec::new(),
            ),
        ];
        for (case, required, arguments, missing) in rows {
            let reported = missing_required_arguments(&schema(required), &arguments);
            assert_eq!(
                reported, missing,
                "case {case:?}: expected {missing:?}, got {reported:?}"
            );
        }
        // The sentence those names are reported in names them in that order, each quoted.
        let message = missing_required_fields_message(&[
            "left".to_string(),
            "right".to_string(),
        ]);
        assert_eq!(
            message,
            "ValidationException - Parameter validation failed: Invalid request parameters:\n\
             - Missing required field(s): 'left', 'right'",
            "case \"two missing members\": got {message:?}"
        );
    }

    /// RULE: a gateway endpoint HOST addresses the gateway its leading label names, in either
    /// zone such a host leads back to this process in — the zone AWS publishes the endpoint in
    /// and the zone RFC 6761 reserves for the loopback interface, which is where a client that
    /// rewrote the documented name so that it resolves here writes it — and in no other zone,
    /// whatever port it was dialled at.
    #[test]
    fn a_gateway_endpoint_host_addresses_its_gateway_in_either_zone_it_is_served_under() {
        const GATEWAY: &str = "testgw-0123456789";
        let endpoint = |zone: &str| format!("{GATEWAY}.gateway.bedrock-agentcore.us-west-2.{zone}");
        // (case, the host a client addressed, the gateway and Region it names)
        //
        // The rows span what the rule generalises over: the zone the name is written in, the
        // port the client dialled, and hosts of the same shape that name no gateway endpoint of
        // this emulator at all.
        /// One row: the case, the host a client addressed, and the `(gatewayId, region)` that
        /// host names — `None` for a host naming no gateway endpoint of this emulator.
        type Row<'r> = (&'r str, String, Option<(&'r str, &'r str)>);
        let rows: Vec<Row<'_>> = vec![
            (
                "the zone AWS publishes the endpoint in",
                endpoint("amazonaws.com"),
                Some((GATEWAY, "us-west-2")),
            ),
            (
                "the loopback zone, dialled at this emulator's own port",
                format!("{}:9297", endpoint("localhost")),
                Some((GATEWAY, "us-west-2")),
            ),
            (
                "the loopback zone, written in the case a client sent",
                endpoint("LOCALHOST"),
                Some((GATEWAY, "us-west-2")),
            ),
            ("a zone only somebody else's resolver places here", endpoint("example.test"), None),
            ("the endpoint zone with no gateway label", "gateway.bedrock-agentcore.us-west-2.amazonaws.com".to_string(), None),
            ("a host that ends at the Region", format!("{GATEWAY}.gateway.bedrock-agentcore.us-west-2"), None),
            ("this service's own control-plane endpoint", "bedrock-agentcore-control.us-west-2.amazonaws.com".to_string(), None),
            ("an address of this emulator's own", "127.0.0.1:9297".to_string(), None),
        ];
        for (case, host, named) in rows {
            let read = state::gateway_endpoint_identity(&host);
            assert_eq!(
                read, named,
                "case {case:?}: reading {host:?} as a gateway endpoint host gave {read:?}, \
                 expected {named:?}"
            );
            // And what the surface CLAIMS follows that same reading, so every host it answers
            // for is one it is handed.
            let mut req = unsigned_request(&host, state::GATEWAY_MCP_PATH, "{}");
            req.headers_mut()
                .insert("authorization", "AWS4-HMAC-SHA256 Credential=x".to_string());
            assert_eq!(
                addresses_gateway_endpoint(&req),
                named.is_some(),
                "case {case:?}: the surface must claim exactly the hosts it reads a gateway off"
            );
        }
    }
}
