// SPDX-License-Identifier: CC0-1.0

//! What an ANSWER of this endpoint's JSON API tells a browser: the terms under which the page
//! that asked may read it.
//!
//! The user-pool API is addressed straight from a web page. Several of its operations carry
//! `@optionalAuth` with no auth scheme — a client has no credentials until it has signed in —
//! so Amplify and the JavaScript SDK call this endpoint from the browser, and the endpoint
//! answers the preflight that precedes such a call by sharing the API with every origin
//! ([`super::cors_preflight`]).
//!
//! A permission on the PREFLIGHT alone is no permission at all. A browser hands a
//! cross-origin response to the page that asked for it only when that RESPONSE states
//! `Access-Control-Allow-Origin`, and it lets the page read a response header only when that
//! header is named in `Access-Control-Expose-Headers`. So the same two terms the preflight
//! states belong on every answer to a call of this API — the SUCCESS and the REFUSAL alike,
//! whichever layer of this service answered it: a page that cannot read a refusal sees a
//! generic network failure instead, and cannot tell a request that was not signed from an
//! attribute its pool requires, which is the one branch every front end without the hosted UI
//! depends on.
//!
//! The terms are the preflight's own ([`super::cors_preflight::ALLOW_ORIGIN`],
//! [`super::cors_preflight::EXPOSE_HEADERS`]), read from there rather than restated, so the
//! permission a browser is promised before it calls and the permission it is given afterwards
//! cannot disagree. Neither carries anything of the request: the API is shared with every
//! origin, so the answer is the wildcard rather than the origin that asked.
//!
//! WHICH answers carry them is [`answering_a_browser`]: an answer to a request that states an
//! `Origin` — the header a browser puts the page's own address in, and the one thing that says
//! a browser is waiting for this answer — and that addresses the JSON API, by naming the
//! operation it calls in the header an `awsJson1_1` client names one in. The endpoint's other
//! routes answer their own terms where they have any: the preflight states the whole CORS
//! answer, a pool's well-known documents are shared with every origin by the seam that renders
//! them, and the hosted authorization server's endpoints state the terms of the OAuth2 plane
//! ([`super::oauth2`]). A request that states no `Origin` is no browser's and is answered
//! exactly as it was before.
//!
//! Two seams apply it, because two layers of this service answer a call:
//! [`SharedWithEveryOrigin`] for the responses NO operation produced — a refusal the front
//! door worded, a request naming no modelled operation, a transport failure — and
//! [`AnsweringABrowser`] for whatever the operation chain answered.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::ProtocolError;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, OperationContext, OperationRoutingTable,
    Refused, ServerHttpProtocol, Service, ServiceIdentity, WireProtocol,
};

use super::cors_preflight::{
    ALLOW_ORIGIN, ALLOW_ORIGIN_HEADER, EXPOSE_HEADERS, EXPOSE_HEADERS_HEADER,
};

/// The header a browser states the address of the page it acts for in, and the one thing about
/// a request that says a browser is waiting for the answer. A client that is not a browser
/// sends none.
const ORIGIN_HEADER: &str = "origin";

/// The header an `awsJson1_1` client names the operation it is calling in, which is what makes
/// a request a call of this endpoint's JSON API rather than of one of the routes this service
/// serves beside it.
const TARGET_HEADER: &str = "x-amz-target";

/// Whether the answer to `req` is an answer to a BROWSER's call of this JSON API: the request
/// states the origin of the page it acts for, and names the operation it calls.
///
/// A pure read of two request headers; nothing of either reaches the response.
fn answering_a_browser(req: &RtRequest) -> bool {
    let stated = |name: &str| {
        req.headers()
            .get(name)
            .map(str::trim)
            .is_some_and(|value| !value.is_empty())
    };
    stated(ORIGIN_HEADER) && stated(TARGET_HEADER)
}

/// `answered` carrying the terms this endpoint shares its API under: the origins a page may act
/// for, and the response headers it may read off this answer.
///
/// Inserted rather than appended, so an answer a layer inside already stated the terms on
/// carries one value of each and two layers cannot state two permissions. A plain
/// `fn(RtResponse) -> RtResponse`, so one compiled copy serves every operation this service
/// serves behind [`AnsweringABrowser`] (`service_common::served_future`).
fn shared_with_every_origin(mut answered: RtResponse) -> RtResponse {
    let headers = answered.headers_mut();
    headers.insert(ALLOW_ORIGIN_HEADER, ALLOW_ORIGIN);
    headers.insert(EXPOSE_HEADERS_HEADER, EXPOSE_HEADERS);
    answered
}

/// `answered`, which answers `req`, with this endpoint's CORS terms on it where `req` is a
/// browser's call of this JSON API — and byte for byte otherwise.
pub fn answering(req: &RtRequest, answered: RtResponse) -> RtResponse {
    if answering_a_browser(req) {
        shared_with_every_origin(answered)
    } else {
        answered
    }
}

/// A service's model-derived half whose framework-rendered answers carry this endpoint's CORS
/// terms (see the module docs).
///
/// The responses in question are the ones NO operation produced: a request the front door
/// refused before any handler ran, a request naming no modelled operation, and a transport
/// failure detected up front. Identity, the routing table, the protocol and every rendering
/// come from the wrapped definition untouched — only the two headers are added, and only to an
/// answer to a browser's call. Generic over that definition rather than over an engine, so this
/// module names no generated type.
pub struct SharedWithEveryOrigin<D> {
    inner: D,
}

impl<D: ErasedServiceDefinition> SharedWithEveryOrigin<D> {
    /// Wrap a definition, sharing with every origin what it answers a browser's call with.
    pub const fn new(inner: D) -> Self {
        Self { inner }
    }
}

impl<D: ErasedServiceDefinition> ErasedServiceDefinition for SharedWithEveryOrigin<D> {
    fn identity(&self) -> &ServiceIdentity {
        self.inner.identity()
    }

    fn protocol(&self) -> &dyn ServerHttpProtocol {
        self.inner.protocol()
    }

    fn routing_table(&self) -> &OperationRoutingTable {
        self.inner.routing_table()
    }

    fn routing_error_response(&self, req: &RtRequest) -> RtResponse {
        answering(req, self.inner.routing_error_response(req))
    }

    fn framework_error_response(&self, error: ProtocolError, req: &RtRequest) -> RtResponse {
        answering(req, self.inner.framework_error_response(error, req))
    }

    fn refusal_response(
        &self,
        error: ProtocolError,
        chosen: Option<Refused>,
        req: &RtRequest,
    ) -> RtResponse {
        answering(req, self.inner.refusal_response(error, chosen, req))
    }

    fn wire_protocol(&self, req: &RtRequest) -> WireProtocol<'_> {
        self.inner.wire_protocol(req)
    }
}

/// One modelled operation of this service, whose answer carries this endpoint's CORS terms
/// where a browser is waiting for it (see the module docs).
///
/// Applied to what the operation CHAIN answered, whatever layer inside it answered — the
/// operation's own success, a modelled error it raised, a constraint refusal collected ahead of
/// it, or a refusal one of this service's own layers worded — so one call is never answered
/// with the terms and another without them.
pub struct AnsweringABrowser<O> {
    operation: O,
}

impl<O: ErasedOperation> AnsweringABrowser<O> {
    /// Serve `operation`, sharing with every origin what it answers a browser's call with.
    pub const fn new(operation: O) -> Self {
        Self { operation }
    }
}

impl<O: ErasedOperation> ErasedOperation for AnsweringABrowser<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // WHETHER the terms belong on the answer is read from the request here, synchronously,
        // so the rewrite carried into the future is a plain function pointer and this layer
        // compiles to ONE state machine for every operation it wraps rather than one per
        // operation.
        let served = self.operation.run(svc, req, ctx);
        if !answering_a_browser(req) {
            return served;
        }
        ::service_common::served_future::answered_through(served, shared_with_every_origin)
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapped operation's own schemes: wrapping an operation must not change which
        // schemes sign it.
        self.operation.auth_schemes()
    }
}

#[cfg(test)]
mod tests {
    use ::aws_smithy_runtime_api::http::StatusCode;
    use ::aws_smithy_types::body::SdkBody;

    use super::*;

    /// One request carrying `headers`.
    fn request(headers: &[(&str, &str)]) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::from("{}"));
        req.set_method("POST").expect("a valid method");
        req.set_uri("/").expect("a valid URI");
        for (name, value) in headers {
            req.headers_mut()
                .append((*name).to_string(), (*value).to_string());
        }
        req
    }

    /// One answer at `status`.
    fn answer(status: u16) -> RtResponse {
        RtResponse::new(
            StatusCode::try_from(status).expect("a valid status"),
            SdkBody::from("{}"),
        )
    }

    /// One row of [`the_terms_are_stated_on_every_answer_to_a_browsers_call`]: the case, the
    /// request headers, and whether the answer states the terms.
    type TermsRow<'r> = (&'r str, &'r [(&'r str, &'r str)], bool);

    /// The origin a page acts for, as a browser states it.
    const PAGE_ORIGIN: &str = "https://app.example.com";

    /// A call of this JSON API, as an `awsJson1_1` client names the operation it calls.
    const SIGNED_OPERATION: &str = "AWSCognitoIdentityProviderService.AdminCreateUser";
    const UNSIGNED_OPERATION: &str = "AWSCognitoIdentityProviderService.SignUp";

    /// RULE: an answer to a request that states an `Origin` and names an operation of this
    /// JSON API states the terms the API is shared under; every other answer states neither,
    /// because no browser is waiting for it.
    ///
    /// The rows span what the rule reads: whether the request states an origin, whether it
    /// names an operation of this API, which half of the API it names (the signed one and the
    /// unsigned one), and whether a stated header carries a value at all.
    #[test]
    fn the_terms_are_stated_on_every_answer_to_a_browsers_call() {
        let rows: [TermsRow<'_>; 7] = [
            (
                "a browser calling the signed half",
                &[("origin", PAGE_ORIGIN), ("x-amz-target", SIGNED_OPERATION)],
                true,
            ),
            (
                "a browser calling the unsigned half",
                &[("origin", PAGE_ORIGIN), ("x-amz-target", UNSIGNED_OPERATION)],
                true,
            ),
            (
                "an SDK or CLI, which states no origin",
                &[("x-amz-target", SIGNED_OPERATION)],
                false,
            ),
            ("a request that states neither", &[], false),
            (
                "a browser fetching something that is not a call of this API",
                &[("origin", PAGE_ORIGIN)],
                false,
            ),
            (
                "an empty origin",
                &[("origin", "  "), ("x-amz-target", SIGNED_OPERATION)],
                false,
            ),
            (
                "an empty target",
                &[("origin", PAGE_ORIGIN), ("x-amz-target", " ")],
                false,
            ),
        ];
        for (case, headers, stated) in rows {
            let answered = answering(&request(headers), answer(400));
            let read = |name: &str| answered.headers().get(name).map(str::to_string);
            let expected_origin = stated.then(|| ALLOW_ORIGIN.to_string());
            let expected_exposed = stated.then(|| EXPOSE_HEADERS.to_string());
            assert_eq!(
                read(ALLOW_ORIGIN_HEADER),
                expected_origin,
                "case {case:?}: expected {expected_origin:?} as the origins this API is \
                 shared with, got {:?}",
                read(ALLOW_ORIGIN_HEADER)
            );
            assert_eq!(
                read(EXPOSE_HEADERS_HEADER),
                expected_exposed,
                "case {case:?}: expected {expected_exposed:?} as the headers a page may read, \
                 got {:?}",
                read(EXPOSE_HEADERS_HEADER)
            );
        }
    }

    /// RULE: the terms are the same whatever the answer is — a success and a refusal are both
    /// read by the page that asked — and stating them twice leaves ONE value of each, so two
    /// layers of this service cannot state two permissions.
    ///
    /// The rows span the statuses this endpoint answers: a success, the refusal of the caller
    /// it words every 4xx as, and a server fault.
    #[test]
    fn every_answer_carries_one_copy_of_the_same_terms() {
        for status in [200u16, 400, 500, 501] {
            let browser = request(&[("origin", PAGE_ORIGIN), ("x-amz-target", SIGNED_OPERATION)]);
            let once = answering(&browser, answer(status));
            let twice = answering(&browser, once);
            for (header, expected) in [
                (ALLOW_ORIGIN_HEADER, ALLOW_ORIGIN),
                (EXPOSE_HEADERS_HEADER, EXPOSE_HEADERS),
            ] {
                let stated: Vec<&str> = twice.headers().get_all(header).collect();
                assert_eq!(
                    stated,
                    vec![expected],
                    "case {status}: expected one {header} stating {expected:?}, got {stated:?}"
                );
            }
        }
    }
}
