// SPDX-License-Identifier: CC0-1.0

//! WHICH error identity a refused call of this service names in the `x-amzn-errortype` response
//! header a `restJson1` client resolves the error shape from.
//!
//! RULE: the operations addressed by a resource ARN — `TagResource`, `UntagResource` and
//! `ListTagsForResource`, the three this model binds to `/tags/{resourceArn}` — are fronted by a
//! stack of their own, whose refusals carry ITS generic error identity rather than a shape this
//! service's model declares: [`TAGGING_BAD_REQUEST`] for a request that stack refuses, and
//! [`TAGGING_NOT_FOUND`] for an ARN that resolves to no resource. Every operation addressed by a
//! resource ID — `GetDomain`, `DeleteDomain`, `GetSubscription`, the patient-insights readers, … —
//! keeps the modelled shape its own handler raised.
//!
//! RECORDED behaviour, not modelled: no operation of this model declares either identity
//! (`smithy_query(query="operation",operation="TagResource,UntagResource,ListTagsForResource",model_path="services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json")`
//! lists `errors: []` on all three, so the shapes their handlers can raise at all are this
//! service's own, widened in). The recorded refusals of that surface are that stack's throughout,
//! and this is the last part of them this crate did not yet answer with: its not-found sentence is
//! fixed with nothing interpolated (`super::error_detail::RESOURCE_NOT_FOUND_MESSAGE`), and its
//! constraint clause names the map `addedTags` rather than the `tags` member this model binds
//! (`super::tag_bounds::ADDED_TAGS_MEMBER`) — neither of which this service's own planes state.
//! The same front door is recorded on another service of this emulator, with the same sentence and
//! the same two identities
//! (`services/service-com-amazonaws-emrserverless-awstoledowebservice/src/service/error_type_locator.rs`).
//!
//! The distinction is client-visible, which is the point: `restJson1` resolves the error SHAPE
//! from that header, so an SDK unmarshals a modelled `ResourceNotFoundException` into a typed
//! error and this identity into a generic service error — a caller's `catch
//! ResourceNotFoundException` fires on a domain read and not on a tag call, exactly as it does
//! against AWS.
//!
//! Only the HEADER moves. The status, the sentence the handler stated and every byte of the body
//! stay as the serializer wrote them: the recorded bodies of these refusals name no shape at all
//! (they carry their sentence and nothing else), so the body's `__type` discriminator is this
//! emulator's own addition, and it keeps naming the shape the handler really raised — which is
//! what the handler returned, what this crate's own suites read, and what an in-process caller of
//! the operation sees.
//!
//! Neither seam that WORDS a refusal can decide any of this:
//! [`smithy_server_runtime::Service::override_refusal`] is handed the violations alone — no
//! request and no operation — and a handler cannot reach the rendering of its own error. So the
//! identity is named on the way OUT of the operation, where the operation that answered is known,
//! at the two places a request of this service reaches one:
//!
//! * [`SERVED_OPERATION_LAYER`], which [`crate::service::EmulatedService`] hands the router for
//!   every request the generated routing table serves. The plumbing is
//!   [`service_common::restated_refusal`]'s, the fleet's one home for it: it serves the modelled
//!   operation that table names — so the framework keeps the whole deserialize -> validate ->
//!   handle -> serialize walk and every status, code and word it answers with — with the served
//!   operation in scope, and hands what it rendered to the restatement below;
//! * [`AddressedRoute`], for the one class the routing key names no operation for, which this
//!   service hands to the operation its method and path addressed ([`super::required_query_route`]
//!   — a route of the tagging surface itself).

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::error_type_locator::{header_shape_named, ERROR_TYPE_HEADER};
use ::service_common::restated_refusal::{served_operation, RestatedRefusalOperation};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, Operation, OperationContext, Service,
};

/// The identity the tagging front door refuses a REQUEST with — the counterpart of
/// [`TAGGING_NOT_FOUND`], for everything it judges about the call rather than about the resource.
pub const TAGGING_BAD_REQUEST: &str = "BadRequestException";

/// The identity the tagging front door answers an ARN that names no resource with.
pub const TAGGING_NOT_FOUND: &str = "NotFoundException";

/// The shape such a refusal is RENDERED under: the 400 shape this service models for invalid
/// client input, which is the name its serializer wrote and the one the front door's identity
/// replaces in the header.
const MODELLED_VALIDATION: &str = "ValidationException";

/// The same, for the 404 shape this service models for a resource that does not resolve.
const MODELLED_NOT_FOUND: &str = "ResourceNotFoundException";

/// The lowest status that names an error shape at all: below it a response is a success and names
/// none.
const FIRST_ERROR_STATUS: u16 = 400;

/// The operations the tagging front door answers for: the ones this model binds to
/// `/tags/{resourceArn}`, which are exactly the ones addressed by a resource ARN rather than by a
/// resource id.
///
/// Each row is the operation's own [`Operation::NAME`] — the model-derived routing key the
/// generated table is keyed by, read off the operation rather than spelled again, so this list
/// cannot drift from the model.
const TAGGING_OPERATIONS: [&str; 3] = [
    <crate::ops::tag_resource::TagResource<()> as Operation>::NAME,
    <crate::ops::untag_resource::UntagResource<()> as Operation>::NAME,
    <crate::ops::list_tags_for_resource::ListTagsForResource<()> as Operation>::NAME,
];

/// Whether `operation` is one that front door answers for.
#[must_use]
pub fn fronts_the_tagging_surface(operation: &str) -> bool {
    TAGGING_OPERATIONS.contains(&operation)
}

/// The front door's identity for a refusal this service RENDERED under `shape`, or `None` when
/// that stack has no identity of its own for it — which leaves the rendered shape naming itself.
fn front_door_identity(shape: &str) -> Option<&'static str> {
    match shape {
        MODELLED_VALIDATION => Some(TAGGING_BAD_REQUEST),
        MODELLED_NOT_FOUND => Some(TAGGING_NOT_FOUND),
        _ => None,
    }
}

/// `resp` as the tagging front door answers it: the error shape its header names is that stack's
/// own identity ([`front_door_identity`]).
///
/// A success is returned untouched, as is a failure whose renderer named no shape and one whose
/// shape that stack has no identity for (a server-side failure, a quota refusal): there is nothing
/// to restate, and this invents no header the renderer did not write. IDEMPOTENT: the shape is
/// read back out of whatever the header carries, and an identity is not itself one of the modelled
/// shapes, so a value already restated is left as it is. A header value the HTTP layer will not
/// carry is left as it was rather than turned into a transport failure, which on an error path
/// would replace a modelled 4xx with a 500 an SDK retries.
#[must_use]
pub fn answered(mut resp: RtResponse) -> RtResponse {
    if resp.status().as_u16() < FIRST_ERROR_STATUS {
        return resp;
    }
    let Some(named) = resp.headers().get(ERROR_TYPE_HEADER) else {
        return resp;
    };
    let Some(identity) = front_door_identity(header_shape_named(named)) else {
        return resp;
    };
    let _ = resp.headers_mut().try_insert(ERROR_TYPE_HEADER, identity);
    resp
}

/// `resp` as the plane that served this request answers it: a refusal of the tagging surface
/// names the front door's identity, and everything else is answered exactly as it was rendered.
///
/// Outside a served operation there is no operation's identity to read, and an operation that
/// front door does not cover keeps the shape its own serializer wrote, so both are returned as
/// they came. Nothing noted by the refusal seam is read: the words it chose are already in the
/// body it rendered, and only the header's shape NAME is restated here.
fn restated(_req: &RtRequest, resp: RtResponse, _noted: Option<String>) -> RtResponse {
    match served_operation() {
        Some(served) if fronts_the_tagging_surface(&served) => answered(resp),
        _ => resp,
    }
}

/// The layer every modelled operation of this service is served through, so each of their
/// responses passes through the one restatement above.
///
/// A `static` so the reference `Service::override_operation` hands back outlives the call, and one
/// value for the whole process because the wrapper holds nothing per service but that one
/// function.
pub static SERVED_OPERATION_LAYER: RestatedRefusalOperation =
    RestatedRefusalOperation::new(restated);

/// The operation a request ADDRESSED when the routing key named none
/// ([`super::required_query_route`]), served so the refusal it earns names the identity of the
/// plane that answered it.
///
/// It holds no operation: the one that serves such a request is in the generated table and is
/// looked up there per request, exactly as [`super::required_query_route`] looks it up — and it
/// is the shared served-operation layer above that cannot serve it, because that layer resolves
/// the operation from the routing key this class of request resolves none for. The schemes are the
/// ones the table declares for the addressed routes, read off it once when this service is built,
/// so serving such a request through this wrapper cannot change which schemes sign it.
pub struct AddressedRoute {
    /// The auth schemes the generated table declares for the addressed routes.
    schemes: Option<&'static [&'static str]>,
}

impl AddressedRoute {
    /// Serve the addressed route of a request `definition` resolves no routing key for.
    #[must_use]
    pub fn new(definition: &dyn ErasedServiceDefinition) -> Self {
        Self {
            schemes: super::required_query_route::addressed_auth_schemes(definition),
        }
    }
}

impl ErasedOperation for AddressedRoute {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let definition = svc.definition();
            let Some((operation, addressed)) =
                super::required_query_route::addressed_route(definition, req)
            else {
                // Unreachable through a `Service::override_operation` that claims a request only
                // when that same lookup named the route; answered as the framework answers a
                // request naming no operation rather than guessed at.
                return definition.routing_error_response(req);
            };
            let served = addressed.run(svc, req, ctx).await;
            if fronts_the_tagging_surface(operation) {
                answered(served)
            } else {
                served
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.schemes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::aws_smithy_runtime_api::http::StatusCode;
    use ::aws_smithy_types::body::SdkBody;

    /// One rendered response: a status, and the shape its serializer named in the header.
    fn response(status: u16, named: &str) -> RtResponse {
        let mut resp = RtResponse::new(
            StatusCode::try_from(status).expect("a valid status"),
            SdkBody::from(format!(r#"{{"__type":"{named}","message":"whatever"}}"#)),
        );
        if !named.is_empty() {
            resp.headers_mut()
                .insert(ERROR_TYPE_HEADER, named.to_string());
        }
        resp
    }

    /// The shape a response names in the header.
    fn named(resp: &RtResponse) -> String {
        resp.headers()
            .get(ERROR_TYPE_HEADER)
            .unwrap_or_default()
            .to_string()
    }

    /// RULE: the operations the tagging front door covers are the ones addressed by a resource
    /// ARN, and only those.
    ///
    /// The rows span all three of them, operations addressed by a resource id (a domain's, a
    /// subscription's, a job's), the create that carries a tag map of its own, and a name this
    /// model binds to nothing.
    #[test]
    fn only_the_operations_addressed_by_a_resource_arn_are_fronted() {
        for (operation, expected) in [
            ("TagResource", true),
            ("UntagResource", true),
            ("ListTagsForResource", true),
            ("CreateDomain", false),
            ("GetDomain", false),
            ("DeleteDomain", false),
            ("ListDomains", false),
            ("GetSubscription", false),
            ("GetPatientInsightsJob", false),
            ("NoSuchOperation", false),
        ] {
            let actual = fronts_the_tagging_surface(operation);
            assert_eq!(
                actual, expected,
                "case {operation:?}: expected {expected}, got {actual}"
            );
        }
    }

    /// RULE: each of the two shapes that surface renders takes that stack's own identity, and the
    /// restatement is idempotent — an identity already named stays itself rather than being
    /// restated twice.
    #[test]
    fn each_rendered_shape_takes_the_front_doors_identity() {
        for (case, status, rendered, expected) in [
            ("a refused request", 400, MODELLED_VALIDATION, TAGGING_BAD_REQUEST),
            ("an ARN naming nothing", 404, MODELLED_NOT_FOUND, TAGGING_NOT_FOUND),
            (
                "an identity already named",
                404,
                TAGGING_NOT_FOUND,
                TAGGING_NOT_FOUND,
            ),
            (
                "the same for a refused request",
                400,
                TAGGING_BAD_REQUEST,
                TAGGING_BAD_REQUEST,
            ),
            // A namespaced rendering names the same shape, and is read for the name alone.
            (
                "a namespaced rendering",
                404,
                "com.amazonaws.connecthealth#ResourceNotFoundException",
                TAGGING_NOT_FOUND,
            ),
        ] {
            let answer = answered(response(status, rendered));
            assert_eq!(
                named(&answer),
                expected,
                "case {case:?}: expected the header {expected:?}, got {:?}",
                named(&answer)
            );
            assert_eq!(
                answer.status().as_u16(),
                status,
                "case {case:?}: the status must not move, got {}",
                answer.status().as_u16()
            );
        }
    }

    /// Nothing to restate: a success, a failure naming no shape, and a shape that stack has no
    /// identity of its own for, are each answered exactly as they were rendered.
    #[test]
    fn every_other_response_is_answered_as_the_renderer_wrote_it() {
        for (case, status, rendered) in [
            ("a success", 200, ""),
            ("a created resource", 201, ""),
            ("a failure naming no shape", 404, ""),
            ("a server-side failure", 500, "InternalServerException"),
            ("a quota refusal", 402, "ServiceQuotaExceededException"),
            ("an authorization refusal", 403, "AccessDeniedException"),
        ] {
            let answer = answered(response(status, rendered));
            assert_eq!(
                named(&answer),
                rendered,
                "case {case:?}: expected the header left at {rendered:?}, got {:?}",
                named(&answer)
            );
        }
    }

    /// Outside a served operation there is no operation's identity to name, so a rendered
    /// response is answered as it was.
    #[tokio::test]
    async fn no_served_operation_restates_nothing() {
        let req = RtRequest::new(SdkBody::empty());
        let answer = restated(&req, response(404, MODELLED_NOT_FOUND), None);
        assert_eq!(
            named(&answer),
            MODELLED_NOT_FOUND,
            "expected the rendered shape kept, got {:?}",
            named(&answer)
        );
    }
}
