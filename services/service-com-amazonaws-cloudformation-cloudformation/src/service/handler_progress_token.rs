// SPDX-License-Identifier: CC0-1.0

//! The `BearerToken` a handler progress report is made under, resolved BEFORE the report's
//! own members are weighed.
//!
//! ## The rule
//!
//! `RecordHandlerProgress` "reports progress of a resource handler to CloudFormation", and
//! the only thing that names the invocation a report is about is the `BearerToken`
//! CloudFormation issued when it invoked that handler. So the token is what the service
//! resolves FIRST: a report arriving under a token that names no invocation is refused about
//! the token (`BearerToken '<the token>' is invalid`,
//! [`crate::state::handler_progress::unknown_bearer_token`]) and no constrained member of the
//! report is weighed, because a report nothing can be recorded against has nothing for the
//! rest of the request to be judged as. A resource provider whose callback token has expired
//! is then told to re-acquire a token rather than to shorten its status text.
//!
//! The token's OWN declared bounds come first of all: a value the member itself does not
//! admit is no token to resolve, and the member's constraint is what refuses such a request —
//! so that request is left to the framework's own clause ([`BEARER_TOKEN_LENGTH`]).
//!
//! ## Where it is applied
//!
//! In the operation wrapper every request of this service passes through
//! ([`super::query_error_envelope::RequestIdEnvelopeOperation`]), between the authorization
//! gate and the operation's own `deserialize -> validate -> handle` sequence: the framework's
//! constraint walk runs INSIDE that sequence, so a refusal that has to precede it has to be
//! stated here. Nothing else about the report is decided here — a token this store DOES hold
//! leaves the whole request, member constraints included, to the walk and the handler behind
//! it ([`crate::ops::record_handler_progress`]), which is also where the status rules live.
//!
//! The token is read off the request as the front door's other pre-dispatch readings read a
//! member ([`super::identity_authorization::bound_parameter`]), because no handler has built
//! an input yet; the store is read, never written.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::smithy_server_runtime::{Operation, Refused, ServerHttpProtocol};

use super::VALIDATION_REFUSAL_CODE;

/// The member that names the invocation a report is about, as an awsQuery request binds it:
/// `RecordHandlerProgressInput$BearerToken`, "reserved for use by the CloudFormation CLI"
/// (`smithy_query(query="operation", operation="RecordHandlerProgress")`).
const BEARER_TOKEN_MEMBER: &str = "BearerToken";

/// The bounds the model declares for that member: `BearerToken` targets `ClientToken`, whose
/// `@length` is `1..128`
/// (`smithy_query(query="operation", operation="RecordHandlerProgress")`).
///
/// A value OUTSIDE them is not a token this service resolves at all: the member's own
/// constraint is what refuses such a request, in the framework's own clause, and the
/// recorded refusal of a token past that bound is that clause. So a value outside the bounds
/// is declined here and left to the walk, and the resolution below is of a value the member
/// admits.
const BEARER_TOKEN_LENGTH: ::std::ops::RangeInclusive<usize> = 1..=128;

/// The refusal this service states for `req` when it is a handler progress report whose
/// `BearerToken` names no invocation of the Region it was signed for, or `None` for every
/// other request — another operation, a report carrying no token at all (an absent required
/// member) or one outside the member's own declared bounds (both the framework's own
/// refusal), and a report whose token this store holds.
pub fn unresolved_bearer_token<Eng: Send + Sync + 'static>(
    engine: &Eng,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    parts: &::http::request::Parts,
) -> Option<Refused> {
    let key = protocol.routing_key(req).ok()?;
    if key != <crate::ops::record_handler_progress::RecordHandlerProgress<()> as Operation>::NAME {
        return None;
    }
    let bearer_token = super::identity_authorization::bound_parameter(req, BEARER_TOKEN_MEMBER)?;
    if !BEARER_TOKEN_LENGTH.contains(&bearer_token.chars().count()) {
        return None;
    }
    let state = crate::state::service_state(engine)?;
    // A bearer token names an invocation only in the Region the request was signed for, which
    // is how the handler behind this resolves one too.
    let region = crate::state::request_region(parts);
    let held = state
        .lock()
        .holds_handler_invocation(&region, &bearer_token);
    (!held).then(|| Refused {
        code: VALIDATION_REFUSAL_CODE.to_string(),
        message: crate::state::handler_progress::unknown_bearer_token(&bearer_token),
    })
}
