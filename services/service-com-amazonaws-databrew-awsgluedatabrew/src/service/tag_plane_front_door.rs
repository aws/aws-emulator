// SPDX-License-Identifier: CC0-1.0

//! WHICH error SHAPE a not-found refusal of the TAG plane names, in the two places a rendered
//! `restJson1` failure names one: the `x-amzn-errortype` response header a client resolves the
//! shape from, and the body's own `__type` discriminator.
//!
//! RULE: the operations addressed by a resource ARN — the ones this model binds to
//! `/tags/{ResourceArn}` — are fronted by the shared tagging stack, and a refusal that stack
//! answers carries ITS generic not-found identity ([`TAG_PLANE_NOT_FOUND`]) rather than the
//! shape this service's model declares ([`MODELLED_RESOURCE_NOT_FOUND`]). Every operation
//! addressed by a resource NAME — a dataset's, a job's, a project's, a recipe's, a ruleset's,
//! a schedule's read, write and delete, and the job-run sites under them — keeps the modelled
//! shape its own handler raised.
//!
//! That is the same front door the refusal's SENTENCE already comes from: the tag plane states
//! one fixed sentence naming neither the kind nor the name the ARN carries
//! (`crate::state::NotFoundForm::AddressedResourceFixed`), where every name-addressed lookup
//! states its kind and identifier. The identity is the other half of that same fact, and it is
//! client-visible: `restJson1` resolves the error SHAPE from the header, so an SDK unmarshals a
//! modelled `ResourceNotFoundException` into a typed error and this identity into a generic
//! service error — a caller's `catch ResourceNotFoundException` fires on a resource read and
//! not on a tag call.
//!
//! Only the NAME moves. The status, the sentence the handler stated and every other member and
//! byte of the body stay exactly as the serializer wrote them, and both places are rewritten
//! together, so a client reading the header and one reading the body cannot disagree about what
//! was refused. A success is answered byte for byte.
//!
//! Neither seam that words a refusal can state it: `Service::override_refusal` is handed the
//! violations ALONE, and a handler cannot reach the rendering of its own modelled error — the
//! shape name comes from the generated `OperationError::shape_name`. So it is restated on the
//! way OUT of the operation, where the operation that answered is known: the tag-plane rows of
//! [`super::management_events::audited_table`] are served behind [`TagPlaneFrontDoor`], and no
//! other row is. The restatement itself is
//! [`service_common::error_type_locator::with_restated_error_shape`], the fleet's one home for
//! it; this module supplies only which name replaces which, which is this service's own fact.

use aws_smithy_runtime_api::http::{Request as WireRequest, Response as WireResponse};
use service_common::error_type_locator::with_restated_error_shape;
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The error-type identity the tagging front door answers an ARN that addresses a resource the
/// account does not hold with: its own generic not-found shape, which no operation of this
/// model declares.
pub const TAG_PLANE_NOT_FOUND: &str = "NotFoundException";

/// The shape such a refusal is RENDERED under: the only 404 shape this model declares for the
/// tagging operations (`smithy_query(query="operation",
/// operation="ListTagsForResource,TagResource,UntagResource")` lists
/// `ResourceNotFoundException` with `httpError` 404 on all three), and so the name the
/// serializer wrote and the one the front door's identity replaces.
pub const MODELLED_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// `resp` as the tagging front door answers it: a not-found refusal rendered under
/// [`MODELLED_RESOURCE_NOT_FOUND`] names [`TAG_PLANE_NOT_FOUND`] instead, in its header and its
/// body alike.
///
/// A response naming any other shape is handed back exactly as its renderer wrote it — every
/// success byte for byte, and every refusal of another class (a value that is no resource ARN,
/// a tag map past its bound) under the name its renderer chose.
#[must_use]
pub fn answered(resp: WireResponse) -> WireResponse {
    with_restated_error_shape(resp, MODELLED_RESOURCE_NOT_FOUND, TAG_PLANE_NOT_FOUND)
}

/// ONE tag-plane operation served so that the not-found refusal it answers names the front
/// door's own identity ([`answered`]).
///
/// It HOLDS the operation it fronts — already boxed, because the layer it wraps is the audited
/// call this service serves every operation behind — so it composes with those layers instead of
/// re-reading the service's routing table, which would serve the unwrapped operation the
/// generated table holds.
pub struct TagPlaneFrontDoor {
    operation: Box<dyn ErasedOperation>,
}

impl TagPlaneFrontDoor {
    /// Front `operation` with the tag plane's own refusal identity.
    #[must_use]
    pub fn new(operation: Box<dyn ErasedOperation>) -> Self {
        Self { operation }
    }
}

/// What `served` answered, under the front door's identity — the one compiled state machine
/// [`TagPlaneFrontDoor`] hands back for every operation it fronts, since nothing in it names
/// that operation's own type.
fn fronted(served: BoxFuture<'_, WireResponse>) -> BoxFuture<'_, WireResponse> {
    Box::pin(async move { answered(served.await) })
}

impl ErasedOperation for TagPlaneFrontDoor {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r WireRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, WireResponse> {
        fronted(self.operation.run(svc, req, ctx))
    }

    /// The fronted operation's modelled auth schemes: fronting an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_runtime_api::http::StatusCode;
    use aws_smithy_types::body::SdkBody;
    use service_common::error_type_locator::ERROR_TYPE_HEADER;

    /// The two identities this module moves BETWEEN, written out here rather than read off the
    /// constants above, so a module that stopped restating the shape — or restated it to the
    /// wrong name — fails these cases: `NotFoundException` is the shared tagging surface's own
    /// recorded identity and `ResourceNotFoundException` the shape this model declares.
    const FRONT_DOOR_NOT_FOUND: &str = "NotFoundException";

    /// The modelled 404 shape — see [`FRONT_DOOR_NOT_FOUND`].
    const MODELLED: &str = "ResourceNotFoundException";

    /// One rendered response: a status, and the shape its serializer named in the header and in
    /// the body the way this service's `restJson1` renderer writes it.
    fn response(status: u16, shape: &str, message: &str) -> WireResponse {
        let mut resp = WireResponse::new(
            StatusCode::try_from(status).expect("a valid status"),
            SdkBody::from(format!(r#"{{"__type":"{shape}","Message":"{message}"}}"#)),
        );
        resp.headers_mut()
            .insert(ERROR_TYPE_HEADER, shape.to_string());
        resp
    }

    /// One member of a response's JSON body.
    fn member(resp: &WireResponse, name: &str) -> String {
        let document: serde_json::Value =
            serde_json::from_slice(resp.body().bytes().expect("an in-memory body"))
                .expect("the error body is JSON");
        document[name].as_str().unwrap_or_default().to_string()
    }

    /// RULE: only the NAME moves — the status, the sentence and every other member survive the
    /// restatement, however the serializer spelled the modelled shape.
    #[test]
    fn a_restated_refusal_keeps_everything_but_the_shape_name() {
        let sentence = crate::state::not_found_message_stated_by(
            "ListTagsForResource",
            "Dataset",
            "whatever-the-arn-named",
        );
        for (case, rendered) in [
            ("the bare shape", MODELLED.to_string()),
            (
                "a namespaced shape",
                format!("com.amazonaws.databrew#{MODELLED}"),
            ),
        ] {
            let answer = answered(response(404, &rendered, &sentence));
            assert_eq!(
                answer.headers().get(ERROR_TYPE_HEADER),
                Some(FRONT_DOOR_NOT_FOUND),
                "case {case:?}: expected the header {FRONT_DOOR_NOT_FOUND:?}, got {:?}",
                answer.headers().get(ERROR_TYPE_HEADER)
            );
            assert_eq!(
                member(&answer, "__type"),
                FRONT_DOOR_NOT_FOUND,
                "case {case:?}: expected the body to name {FRONT_DOOR_NOT_FOUND:?}, got {:?}",
                member(&answer, "__type")
            );
            assert_eq!(
                answer.status().as_u16(),
                404,
                "case {case:?}: the status must not move, got {}",
                answer.status().as_u16()
            );
            assert_eq!(
                member(&answer, "Message"),
                sentence,
                "case {case:?}: the sentence must survive the restatement, got {:?}",
                member(&answer, "Message")
            );
        }
    }

    /// RULE: the two names this module moves between are the ones the service states, so a
    /// constant edited away from the wire's own identity fails here rather than silently
    /// reshaping every tag-plane refusal.
    #[test]
    fn the_restated_names_are_the_wires_own() {
        assert_eq!(
            (TAG_PLANE_NOT_FOUND, MODELLED_RESOURCE_NOT_FOUND),
            (FRONT_DOOR_NOT_FOUND, MODELLED),
            "expected the front door's identity {FRONT_DOOR_NOT_FOUND:?} to replace the \
             modelled {MODELLED:?}, got {TAG_PLANE_NOT_FOUND:?} replacing \
             {MODELLED_RESOURCE_NOT_FOUND:?}"
        );
    }

    /// RULE: every other response is handed back exactly as its renderer wrote it — a success,
    /// and a refusal of another class, whose own shape a client still resolves.
    #[test]
    fn every_other_response_is_answered_as_the_renderer_wrote_it() {
        for (case, status, shape) in [
            ("a tag listing", 200, ""),
            ("a value that is no resource ARN", 400, "ValidationException"),
            ("the store being unavailable", 500, "InternalServerException"),
            ("an operation nobody has written yet", 501, "NotImplemented"),
        ] {
            let arrived = response(status, shape, "whatever the renderer stated");
            let body = arrived.body().bytes().expect("an in-memory body").to_vec();
            let answer = answered(arrived);
            assert_eq!(
                answer.headers().get(ERROR_TYPE_HEADER),
                Some(shape),
                "case {case:?}: expected the header left at {shape:?}, got {:?}",
                answer.headers().get(ERROR_TYPE_HEADER)
            );
            assert_eq!(
                answer.body().bytes().expect("an in-memory body"),
                body.as_slice(),
                "case {case:?}: expected the body left as the renderer wrote it"
            );
        }
    }
}
