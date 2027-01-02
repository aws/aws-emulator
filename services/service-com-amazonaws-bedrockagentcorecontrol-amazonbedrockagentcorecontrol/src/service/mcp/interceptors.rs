// SPDX-License-Identifier: CC0-1.0

//! The INTERCEPTORS a gateway runs around a call on its MCP surface: the function each
//! configured interceptor names, what it is handed at each interception point, and what
//! the gateway does with the output it returns.
//!
//! # What an interceptor is
//!
//! "Gateway interceptors allow custom code to be invoked at specific points during a
//! gateway invocation" (`CreateGateway$interceptorConfigurations`). One configuration names
//! the function to invoke ([`state::GatewayInterceptorConfiguration`]'s
//! `interceptor.lambda.arn`), the POINTS of the invocation to invoke it at
//! (`interceptionPoints`, `REQUEST` | `RESPONSE`) and how its input is built
//! (`inputConfiguration`: whether the caller's request headers are passed, and which parts
//! of the payload are excluded from it).
//!
//! # What it is handed, and what it answers
//!
//! The event is VERSIONED, so a function can tell which revision of the contract it was
//! handed ([`INPUT_VERSION_MEMBER`]), and carries the call under the PROTOCOL the gateway
//! serves it on ([`Flavour`]): the `gatewayRequest` — the raw body as it arrived, the
//! same body parsed, and the caller's headers for a configuration that passes them — and,
//! at the `RESPONSE` point, the `gatewayResponse` the gateway has buffered: the status, the
//! body, and whether the caller is being answered on the event stream.
//!
//! A gateway serves two kinds of call, so the event carries the call under the member that
//! names the one being served: the JSON-RPC exchange of its MCP surface under [`MCP_MEMBER`]
//! and the HTTP request forwarded to one of its HTTP targets under [`HTTP_MEMBER`]
//! ([`super::passthrough`]). Everything inside that member is the same contract either way —
//! a request has a method, a path, headers and a body, and an answer has a status and a
//! body — so a function reads one shape whichever call it was attached to.
//!
//! The output is versioned the same way ([`OUTPUT_VERSION_MEMBER`]), and an output that
//! does not declare the version this surface speaks is not an interceptor answer at all:
//! the gateway cannot tell what to do with it, so the call FAILS rather than proceeding as
//! though nothing had been asked. What the output may carry:
//!
//! * a transformed REQUEST ([`Flavour::transformed_request_members`]), whose body REPLACES
//!   the request from here on and whose headers are SET on it — so the target is invoked
//!   with what the interceptor produced;
//! * a transformed RESPONSE ([`Flavour::transformed_response_members`]), which at the
//!   `REQUEST` point SHORT-CIRCUITS the call —
//!   the answer the interceptor returned is what the caller reads and the target is never
//!   invoked, which is how an interceptor denies a call — and at the `RESPONSE` point
//!   REPLACES the answer the caller reads;
//! * neither, which leaves the call as it stands.

use serde_json::{json, Map, Value};
use smithy_server_runtime::OperationContext;

use crate::ops::types::{
    GatewayInterceptorConfiguration, InterceptorConfiguration, InterceptorPayloadExclusionSelector,
};
use crate::state;

/// The member the event declares the contract revision it was built under in.
const INPUT_VERSION_MEMBER: &str = "interceptorInputVersion";

/// The member an interceptor's output declares the contract revision it answers under in.
const OUTPUT_VERSION_MEMBER: &str = "interceptorOutputVersion";

/// The one revision of the interceptor contract this surface speaks, on both sides of it.
const INTERCEPTOR_VERSION: &str = "1.0";

/// The member the event and the output carry the call under when the gateway is serving the
/// JSON-RPC exchange of its MCP surface.
const MCP_MEMBER: &str = "mcp";

/// The member the event and the output carry the call under when the gateway is forwarding an
/// HTTP request to one of its HTTP targets.
const HTTP_MEMBER: &str = "http";

/// The member of [`MCP_MEMBER`] carrying the request as it reached the gateway, PARSED.
const GATEWAY_REQUEST_MEMBER: &str = "gatewayRequest";

/// The member of [`MCP_MEMBER`] carrying that same request as it ARRIVED, so an
/// interceptor can read the bytes the caller sent rather than this surface's reading of
/// them.
const RAW_GATEWAY_REQUEST_MEMBER: &str = "rawGatewayRequest";

/// The member of [`MCP_MEMBER`] carrying the answer the gateway has buffered for the
/// caller.
const GATEWAY_RESPONSE_MEMBER: &str = "gatewayResponse";

/// The member of an output carrying the request the interceptor produced in place of the
/// one it was handed.
const TRANSFORMED_REQUEST_MEMBER: &str = "transformedGatewayRequest";

/// The member of an output carrying the answer the interceptor produced: the one the
/// caller reads.
const TRANSFORMED_RESPONSE_MEMBER: &str = "transformedGatewayResponse";

/// The member an output carries the request it produced under for a call the gateway is
/// FORWARDING: the HTTP flavour of the contract names the transformed call after the
/// protocol it is a call of.
const TRANSFORMED_HTTP_REQUEST_MEMBER: &str = "transformedHttpRequest";

/// The member an output carries the answer it produced under for that same call. See
/// [`TRANSFORMED_HTTP_REQUEST_MEMBER`].
const TRANSFORMED_HTTP_RESPONSE_MEMBER: &str = "transformedHttpResponse";

/// Which CALL of the gateway an interceptor is being run around, which is the member the
/// event and the output carry it under.
///
/// The two differ in what a BODY is, because the two calls differ in what a body is: the MCP
/// surface's body is a JSON-RPC message, carried as the document it is, and an HTTP request's
/// and answer's body is arbitrary bytes, which no JSON document can hold, so it is carried
/// base64-encoded ([`encoded_body`] / [`decoded_body`]) in the event and read back the same
/// way from what the interceptor answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavour {
    /// The JSON-RPC exchange of the gateway's MCP surface.
    Mcp,
    /// An HTTP request the gateway forwards to one of its HTTP targets.
    Http,
}

impl Flavour {
    /// The member the event and the output carry this call under.
    const fn member(self) -> &'static str {
        match self {
            Self::Mcp => MCP_MEMBER,
            Self::Http => HTTP_MEMBER,
        }
    }

    /// The members an output can carry the request it produced under, in the order they are
    /// read: the one this flavour names it by, then the spelling that names the call
    /// GENERICALLY. Both, because both are what functions written against this contract
    /// answer with — the recorded interceptors of a forwarded call name the transformed call
    /// the generic way while the member that CARRIES the call is the flavour's own — and an
    /// output asking for something under a member the gateway did not read would be served as
    /// though it had asked for nothing.
    const fn transformed_request_members(self) -> &'static [&'static str] {
        match self {
            Self::Mcp => &[TRANSFORMED_REQUEST_MEMBER],
            Self::Http => &[TRANSFORMED_HTTP_REQUEST_MEMBER, TRANSFORMED_REQUEST_MEMBER],
        }
    }

    /// The members an output can carry the answer it produced under, read as
    /// [`Flavour::transformed_request_members`] is.
    const fn transformed_response_members(self) -> &'static [&'static str] {
        match self {
            Self::Mcp => &[TRANSFORMED_RESPONSE_MEMBER],
            Self::Http => &[TRANSFORMED_HTTP_RESPONSE_MEMBER, TRANSFORMED_RESPONSE_MEMBER],
        }
    }
}

/// The `GatewayInterceptionPoint` members a configuration attaches a function at
/// (`smithy_query shape=GatewayInterceptionPoint`).
pub const POINT_REQUEST: &str = "REQUEST";
/// See [`POINT_REQUEST`].
pub const POINT_RESPONSE: &str = "RESPONSE";

/// The `InterceptorPayloadExclusion` member that withholds the answer's body from the
/// event (`smithy_query shape=InterceptorPayloadExclusion`).
const EXCLUDE_RESPONSE_BODY: &str = "RESPONSE_BODY";

/// One interceptor of a gateway, as the surface running it reads its configuration.
#[derive(Debug, Clone)]
pub struct ConfiguredInterceptor {
    /// The function to invoke.
    pub arn: String,
    /// The points of the invocation it is attached at.
    pub points: Vec<String>,
    /// Whether the caller's request headers are part of its input.
    pub pass_request_headers: bool,
    /// Whether the answer's BODY is withheld from its input.
    pub exclude_response_body: bool,
}

impl ConfiguredInterceptor {
    /// The interceptors `configured` attaches, in the order the gateway holds them. A
    /// configuration whose interceptor names no function invokes nothing, so it is not one.
    pub fn of(configured: Option<&Vec<GatewayInterceptorConfiguration>>) -> Vec<Self> {
        configured
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|configuration| {
                let InterceptorConfiguration::Lambda(lambda) = &configuration.interceptor;
                Self {
                    arn: lambda.arn.clone(),
                    points: configuration.interception_points.clone(),
                    pass_request_headers: configuration
                        .input_configuration
                        .as_ref()
                        .is_some_and(|input| input.pass_request_headers),
                    exclude_response_body: configuration
                        .input_configuration
                        .as_ref()
                        .and_then(|input| input.payload_filter.as_ref())
                        .is_some_and(|filter| {
                            filter.exclude.iter().any(|selector| match selector {
                                InterceptorPayloadExclusionSelector::Field(field) => {
                                    field == EXCLUDE_RESPONSE_BODY
                                }
                            })
                        }),
                }
            })
            .collect()
    }

    /// Whether this interceptor is attached at `point`.
    pub fn runs_at(&self, point: &str) -> bool {
        self.points.iter().any(|attached| attached == point)
    }
}

/// The request an interceptor is handed: everything about the call the event carries.
#[derive(Debug, Clone)]
pub struct InterceptedRequest {
    /// The HTTP method the caller reached the endpoint with.
    pub http_method: String,
    /// The path the caller reached: the transport path of the gateway's protocol, or the
    /// path of the target the request is forwarded to.
    pub path: String,
    /// The body as it ARRIVED, byte for byte.
    pub raw_body: String,
    /// That same body parsed, which is where the MCP method and the call's parameters are.
    pub body: Value,
    /// The caller's own request headers, for a configuration that passes them.
    pub headers: Map<String, Value>,
    /// The headers a REQUEST interceptor SET on the transformed request, which are part of
    /// the request from there on: the next interceptor reads them beside the caller's own,
    /// and the target the call reaches observes them ([`InterceptedRequest::apply`]).
    pub interceptor_headers: Map<String, Value>,
}

impl InterceptedRequest {
    /// The request `transformed` asks for, in place of the one in hand: its body REPLACES the
    /// body from here on, and each header it states is set on the request.
    ///
    /// A member the output leaves out asks for nothing, so what the interceptor did not
    /// state is carried over unchanged.
    ///
    /// `Err` where the output asks for something a gateway cannot do to the request it was
    /// given: the METHOD is not the interceptor's to change — what the gateway forwards is
    /// the request the caller made — so an output stating another one is an output that
    /// cannot be applied, and the detail says which.
    pub fn apply(&mut self, transformed: TransformedRequest) -> Result<(), String> {
        if let Some(stated) = transformed
            .method
            .as_deref()
            .filter(|stated| !stated.eq_ignore_ascii_case(&self.http_method))
        {
            return Err(format!(
                "the interceptor's transformed request states the method {}, and the method of \
                 a forwarded request is the caller's own",
                super::bounded(stated)
            ));
        }
        if let Some(body) = transformed.body {
            self.raw_body = body_text(&body);
            self.body = body;
        }
        for (name, value) in transformed.headers.into_iter().flatten() {
            self.interceptor_headers
                .insert(name.to_ascii_lowercase(), value);
        }
        Ok(())
    }

    /// The headers the request carries now: the caller's own, with every header an
    /// interceptor set over them.
    ///
    /// Read both for the EVENT of an interceptor whose configuration passes the request's
    /// headers, and for the set a target is PROPAGATED the headers it admits out of
    /// ([`super::propagated_headers`]).
    pub fn carried_headers(&self) -> Map<String, Value> {
        let mut headers = self.headers.clone();
        for (name, value) in &self.interceptor_headers {
            headers.insert(name.clone(), value.clone());
        }
        headers
    }
}

/// Set on `builder` every header a REQUEST interceptor set on the transformed gateway
/// request ([`InterceptedRequest::apply`]), which is what a target reached by an HTTP
/// REQUEST observes them as: an interceptor that mints, rewrites or forwards a credential
/// for the target hands it over in a header, so the request the gateway then makes carries
/// it.
///
/// They are SET rather than appended, so a header the interceptor rewrote replaces the value
/// the call itself declared for it rather than travelling beside it. The one reading of that
/// hand-over, for every target shape a gateway reaches over a request — a forwarded
/// passthrough call ([`super::passthrough`]), a REST API stage
/// ([`super::rest_api_stage`]), an operation of an OpenAPI schema
/// ([`super::open_api_schema`]) and a connector's operation ([`super::connector`]) — so no
/// leg of the gateway can drift from the others on what the interceptor handed the target.
///
/// A header an interceptor stated that NO HTTP REQUEST CAN CARRY — a name or a value outside
/// what a field may hold — is an output the gateway cannot apply: the value is left on the
/// builder, which then renders no request, and the call is answered as the invalid interceptor
/// response it is (`super::invalid_interceptor_response`). A value that is no string at all
/// states no field value, so nothing is set for it and the rest of the headers still are.
pub fn set_interceptor_headers(
    builder: ::http::request::Builder,
    headers: &Map<String, Value>,
) -> ::http::request::Builder {
    let mut builder = builder;
    for (name, value) in headers {
        let Some(value) = value.as_str() else { continue };
        match (
            ::http::HeaderName::try_from(name.as_str()),
            ::http::HeaderValue::from_str(value),
        ) {
            (Ok(name), Ok(value)) => {
                if let Some(carried) = builder.headers_mut() {
                    carried.insert(name, value);
                }
            }
            // Handed to the builder as stated, which is what records the failure on it.
            _ => builder = builder.header(name.as_str(), value),
        }
    }
    builder
}

/// A body as the raw request carries it: a string body is those bytes, and every other
/// document the JSON it is written as.
fn body_text(body: &Value) -> String {
    match body {
        Value::String(text) => text.clone(),
        document => document.to_string(),
    }
}

/// `body` as the HTTP flavour of this contract carries one: base64, because a request's or an
/// answer's body is arbitrary bytes and a JSON document holds no bytes. An EMPTY body is no
/// body at all, so there is nothing to carry for it.
pub fn encoded_body(body: &[u8]) -> Value {
    match body.is_empty() {
        true => Value::Null,
        false => Value::String(::aws_smithy_types::base64::encode(body)),
    }
}

/// The BYTES a body stated under that flavour is: what the stated base64 decodes to.
///
/// `Err` for a body stated any other way — text that is not base64, or a JSON document — which
/// is an output the gateway cannot apply: this flavour carries a body as base64 and nothing
/// else, so there is no reading of such a value that is the bytes the function meant. The
/// detail says which.
///
/// A body stated as NULL is no body, which is the empty one.
pub fn decoded_body(body: &Value) -> Result<Vec<u8>, String> {
    match body {
        Value::Null => Ok(Vec::new()),
        Value::String(text) => ::aws_smithy_types::base64::decode(text)
            .map_err(|error| format!("the interceptor's body is not base64 ({error})")),
        document => Err(format!(
            "the interceptor's body is a {} and this contract carries a body as base64",
            match document {
                Value::Object(_) => "JSON object",
                Value::Array(_) => "JSON array",
                _ => "JSON scalar",
            }
        )),
    }
}

/// The request one interceptor produced in place of the one it was handed.
#[derive(Debug, Default)]
pub struct TransformedRequest {
    /// The body it stated, or `None` where it stated none.
    pub body: Option<Value>,
    /// The headers it stated, or `None` where it stated none.
    pub headers: Option<Map<String, Value>>,
    /// The METHOD it stated, or `None` where it stated none
    /// ([`InterceptedRequest::apply`] refuses one that is not the caller's own).
    pub method: Option<String>,
}

/// The answer an interceptor at the `RESPONSE` point is handed, and the one a transformed
/// answer replaces it with.
#[derive(Debug, Clone)]
pub struct InterceptedResponse {
    /// The HTTP status the gateway is answering with.
    pub status: u16,
    /// The body it is answering with.
    pub body: Value,
    /// Whether the caller is being answered on MCP's event-stream transport.
    pub streaming: bool,
}

impl InterceptedResponse {
    /// The answer `transformed` asks for, in place of the one in hand: the status it stated
    /// and the body it stated.
    ///
    /// A member the output leaves out asks for nothing, so an interceptor that states only a
    /// status leaves the body the gateway had buffered as it stands — and one that states
    /// only a body leaves the status. A body stated as NULL states no body either: there is
    /// nothing to answer with in its place, so the answer keeps the body it had.
    pub fn apply(&mut self, transformed: TransformedResponse) {
        if let Some(status) = transformed.status {
            self.status = status;
        }
        if let Some(body) = transformed.body {
            self.body = body;
        }
    }
}

/// The answer one interceptor produced in place of the one the gateway had in hand.
#[derive(Debug, Default)]
pub struct TransformedResponse {
    /// The status it stated, or `None` where it stated none.
    pub status: Option<u16>,
    /// The body it stated, or `None` where it stated none.
    pub body: Option<Value>,
}

/// What one interceptor's output asks the gateway to do.
#[derive(Debug)]
pub enum Intercepted {
    /// Nothing: the call goes on as it stands.
    Unchanged,
    /// The request the interceptor produced replaces the one it was handed.
    TransformedRequest(TransformedRequest),
    /// The answer the interceptor produced is the one the caller reads; at the `REQUEST`
    /// point that short-circuits the call, so the target is never reached.
    TransformedResponse(TransformedResponse),
    /// The interceptor's FUNCTION did not answer at all — it was not invoked, or it failed
    /// while running — so what the gateway should do is unknown and the call fails. `detail`
    /// says what happened.
    Failed { detail: String },
    /// The interceptor ANSWERED, and what it answered is not an output under this contract:
    /// the gateway cannot apply it, so the call fails. `detail` says what was wrong with the
    /// output.
    ///
    /// Told apart from [`Intercepted::Failed`] because the two are different failures: one is
    /// the gateway unable to reach the function it was configured with, the other the
    /// configured function answering something the contract does not define — and a surface
    /// that words them differently cannot tell them apart from a sentence.
    InvalidOutput { detail: String },
}

/// Invoke `interceptor` with the call in hand and report what its output asks for.
///
/// Which POINT it is invoked at is settled by the caller, which runs the interceptors
/// attached at that point and hands this the answer the gateway has at that point.
///
/// The function is reached the way a gateway reaches a Lambda target: through the
/// in-process callback, as an invocation whose response is the interceptor's output.
pub async fn apply(
    ctx: &OperationContext<'_>,
    flavour: Flavour,
    interceptor: &ConfiguredInterceptor,
    request: &InterceptedRequest,
    response: Option<&InterceptedResponse>,
    client_context: Option<String>,
) -> Intercepted {
    let payload = event(flavour, interceptor, request, response);
    match state::invoke_lambda_tool(ctx, &interceptor.arn, payload, client_context).await {
        Ok(invocation) => match invocation.function_error {
            None => read_output(flavour, &invocation.payload),
            Some(error) => Intercepted::Failed {
                detail: format!("the interceptor's function failed: {error}"),
            },
        },
        Err(refusal) => Intercepted::Failed {
            detail: format!("the interceptor's function was not invoked: {refusal}"),
        },
    }
}

/// The event one interceptor is invoked with.
///
/// Which POINT it is being invoked at is told by the event's own shape rather than by a
/// member of its own: the answer is part of it only where the gateway HAS one, which is
/// the `RESPONSE` point.
fn event(
    flavour: Flavour,
    interceptor: &ConfiguredInterceptor,
    request: &InterceptedRequest,
    response: Option<&InterceptedResponse>,
) -> Vec<u8> {
    let mut gateway_request = Map::new();
    gateway_request.insert("httpMethod".to_string(), json!(request.http_method));
    gateway_request.insert("path".to_string(), json!(request.path));
    gateway_request.insert("body".to_string(), request.body.clone());
    // "Indicates whether to pass request headers as input into the interceptor. When set
    // to true, request headers will be passed" — so a configuration that does not set it
    // is handed none, and the member is not carried at all.
    if interceptor.pass_request_headers {
        gateway_request.insert(
            "headers".to_string(),
            Value::Object(request.carried_headers()),
        );
    }
    // The same request as it ARRIVED: the body is the caller's own bytes, not this
    // surface's reading of them. Carried for the flavour whose body member IS a reading of
    // them — a JSON-RPC exchange is parsed before it is served — and for no other: an HTTP
    // request's body is already carried as the bytes it is ([`Flavour::Http`]), so there is
    // no second reading of it to hand over.
    let mut served = Map::new();
    if flavour == Flavour::Mcp {
        let mut raw_request = gateway_request.clone();
        raw_request.insert("body".to_string(), json!(request.raw_body));
        served.insert(
            RAW_GATEWAY_REQUEST_MEMBER.to_string(),
            Value::Object(raw_request),
        );
    }
    served.insert(
        GATEWAY_REQUEST_MEMBER.to_string(),
        Value::Object(gateway_request),
    );
    // The answer is part of the event only where there IS one: at the `REQUEST` point the
    // gateway has not answered anything yet.
    if let Some(answered) = response {
        let mut gateway_response = Map::new();
        gateway_response.insert("statusCode".to_string(), json!(answered.status));
        // The body is withheld where the configuration's payload filter excludes it: the
        // member is still carried, because what the filter removes is the payload and not
        // the shape of the answer.
        gateway_response.insert(
            "body".to_string(),
            match interceptor.exclude_response_body {
                true => Value::Null,
                false => answered.body.clone(),
            },
        );
        gateway_response.insert("isStreamingResponse".to_string(), json!(answered.streaming));
        served.insert(
            GATEWAY_RESPONSE_MEMBER.to_string(),
            Value::Object(gateway_response),
        );
    }
    json!({
        INPUT_VERSION_MEMBER: INTERCEPTOR_VERSION,
        flavour.member(): Value::Object(served),
    })
    .to_string()
    .into_bytes()
}

/// What an interceptor's output asks for, read off the response payload.
///
/// The VERSION is read first: an output that does not declare the revision this surface
/// speaks is not an answer under this contract, whatever else it carries.
fn read_output(flavour: Flavour, payload: &[u8]) -> Intercepted {
    let Ok(answered) = ::serde_json::from_slice::<Value>(payload) else {
        return Intercepted::InvalidOutput {
            detail: "the interceptor's output is not a JSON document".to_string(),
        };
    };
    let stated = answered.get(OUTPUT_VERSION_MEMBER).and_then(Value::as_str);
    if stated != Some(INTERCEPTOR_VERSION) {
        return Intercepted::InvalidOutput {
            detail: format!(
                "the interceptor's output declares {OUTPUT_VERSION_MEMBER} {}, and this \
                 gateway speaks {INTERCEPTOR_VERSION}",
                match stated {
                    Some(stated) => format!("'{stated}'"),
                    None => "nothing".to_string(),
                }
            ),
        };
    }
    let Some(served) = answered.get(flavour.member()) else {
        return Intercepted::Unchanged;
    };
    if let Some(transformed) = stated_member(served, flavour.transformed_response_members()) {
        // The status is the INTERCEPTOR's own value, so it is validated here rather than
        // asserted downstream: a value outside the HTTP status range is no status this
        // surface can answer with, which makes the output one it cannot apply.
        let status = match transformed.get("statusCode") {
            None => None,
            Some(stated) => match stated
                .as_u64()
                .and_then(|status| u16::try_from(status).ok())
                .filter(|status| (LOWEST_STATUS..=HIGHEST_STATUS).contains(status))
            {
                Some(status) => Some(status),
                None => {
                    return Intercepted::InvalidOutput {
                        detail: format!(
                            "the interceptor's answer states {stated} as its status, which is \
                             no HTTP status"
                        ),
                    }
                }
            },
        };
        return Intercepted::TransformedResponse(TransformedResponse {
            status,
            body: transformed
                .get("body")
                .filter(|body| !body.is_null())
                .cloned(),
        });
    }
    if let Some(transformed) = stated_member(served, flavour.transformed_request_members()) {
        let stated = TransformedRequest {
            body: transformed.get("body").cloned(),
            headers: transformed
                .get("headers")
                .and_then(Value::as_object)
                .cloned(),
            // Either spelling of the member a request's method is carried under: the event
            // states it as `httpMethod`, and an output that names it `method` names the same
            // thing — and what the gateway does with a stated method is refuse the output, so
            // reading both is what makes that refusal reachable either way.
            method: ["httpMethod", "method"]
                .iter()
                .find_map(|member| transformed.get(*member))
                .and_then(Value::as_str)
                .map(str::to_string),
        };
        if stated.body.is_some() || stated.headers.is_some() || stated.method.is_some() {
            return Intercepted::TransformedRequest(stated);
        }
    }
    Intercepted::Unchanged
}

/// The first of `members` the output's call object states, or `None` where it states none of
/// them.
///
/// A member stated as NULL states NOTHING: "a member the output leaves out asks for nothing",
/// and a function that writes the member with no value in it has left it out just the same —
/// which is what a function answering ONE shape for both halves of the contract does with the
/// half it is not answering. Reading such a member as stated would make an output that asks
/// for nothing short-circuit the call it was handed.
fn stated_member<'o>(served: &'o Value, members: &[&str]) -> Option<&'o Value> {
    members
        .iter()
        .filter_map(|member| served.get(member))
        .find(|stated| !stated.is_null())
}

/// The range an HTTP status code lies in, which is what a status an interceptor states has
/// to be for this surface to answer with it.
const LOWEST_STATUS: u16 = 100;
/// See [`LOWEST_STATUS`].
const HIGHEST_STATUS: u16 = 599;
