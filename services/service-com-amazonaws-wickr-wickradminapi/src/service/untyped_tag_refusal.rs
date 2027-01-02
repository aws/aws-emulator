// SPDX-License-Identifier: CC0-1.0

//! How the `/tags/{arn}` surface names the error shape of a resource it cannot resolve: with a
//! code this service's model does not declare.
//!
//! # What the wire shows
//!
//! A request on that surface naming an ARN this endpoint did not mint for a network of this
//! account is refused with HTTP 404 and this API's fixed sentence for such a refusal
//! ([`crate::state::TAG_RESOURCE_GONE_MESSAGE`]) — and the error shape it names is
//! [`TAG_SURFACE_NOT_FOUND_CODE`], the TAG tier's own not-found code, not the
//! [`MODELLED_NOT_FOUND_SHAPE`] the model declares for this operation's 404:
//!
//! ```text
//! HTTP/1.1 404 Not Found
//! x-amzn-errortype: NotFoundException
//!
//! {"__type":"NotFoundException","message":"Resource was not found"}
//! ```
//!
//! RECORDED behaviour, the model stating nothing about the wire discriminator: the recorded
//! refusal of an ARN the surface cannot resolve names that code, which is no error shape of
//! this model at all — so a client generated from this model resolves NO modelled exception
//! from it and classifies the refusal by its status, exactly as it does for the two other
//! refusals of this API that name no shape of the model
//! ([`crate::service::untyped_bot_refusal`],
//! [`crate::service::untyped_security_group_refusal`]). The sentence, whose wording is the
//! resource-oriented one this whole surface shares, is the state module's and is not restated
//! here. That is what this module is named for: the refusal is UNTYPED with respect to this
//! model, since the code it carries resolves to none of the model's error shapes.
//!
//! # What it reaches, and what it does not
//!
//! It is the REFUSAL that names the code, not one operation's answers, so it reaches every
//! operation of the surface that states it — the read of a network's tags, the write that adds
//! them and the removal that drops them — each of which answers this refusal for exactly one
//! reason: the ARN the request carried names no network of this account
//! ([`crate::ops::list_tags_for_resource`], [`crate::ops::tag_resource`],
//! [`crate::ops::untag_resource`]).
//!
//! Every OTHER answer of those operations is handed back exactly as its renderer wrote it: a
//! success, a tag map this service will not accept (the typed `ValidationError` at the status
//! that shape declares) and a body this API turns down ahead of its own errors (the
//! request-body layer's own 400, [`crate::service::request_body_door`]). The restatement is
//! keyed on the error SHAPE the renderer named rather than on the status alone, so only the one
//! refusal this module is about is renamed.
//!
//! The mechanism — writing the code into both places a JSON failure carries it, so a client
//! reading the header and one reading the body cannot disagree — is
//! [`service_common::error_type_locator`]'s; the facts this module states are the two codes.

use aws_smithy_runtime_api::http::Response as RtResponse;

/// The error shape the framework's renderer names this refusal with: the one the model
/// declares for the 404 of every operation of the tag surface (`ResourceNotFoundError`,
/// `@httpError(404)`).
pub const MODELLED_NOT_FOUND_SHAPE: &str = "ResourceNotFoundError";

/// The error code the tag surface's refusal of an ARN it cannot resolve carries on this API's
/// wire.
///
/// No shape of this service's model bears this name, which is the point: the tag tier answers
/// with its own code, and a client generated from the model resolves no modelled exception
/// from it.
pub const TAG_SURFACE_NOT_FOUND_CODE: &str = "NotFoundException";

/// `resp` as the tag surface answers it: a refusal the renderer named
/// [`MODELLED_NOT_FOUND_SHAPE`] names [`TAG_SURFACE_NOT_FOUND_CODE`] instead, in the header a
/// `restJson1` client resolves the shape from and in the body's discriminator alike.
///
/// Every other response — a success, a refusal of another shape — is handed back exactly as its
/// renderer wrote it: status, headers and every body byte.
#[must_use]
pub fn tag_surface_refusal(resp: RtResponse) -> RtResponse {
    ::service_common::error_type_locator::with_restated_error_shape(
        resp,
        MODELLED_NOT_FOUND_SHAPE,
        TAG_SURFACE_NOT_FOUND_CODE,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_types::body::SdkBody;
    use serde_json::Value;

    /// The header a `restJson1` client resolves a failure's error shape from.
    const ERROR_TYPE_HEADER: &str = ::service_common::error_type_locator::ERROR_TYPE_HEADER;

    /// The member a JSON error envelope names that same shape in.
    const SHAPE_DISCRIMINATOR: &str = ::service_common::error_type_locator::SHAPE_DISCRIMINATOR;

    /// A response at `status` carrying `body`, named by `error_type` where a renderer named the
    /// shape in the header.
    fn response(status: u16, body: &str, error_type: Option<&str>) -> RtResponse {
        let mut resp = RtResponse::new(
            aws_smithy_runtime_api::http::StatusCode::try_from(status).expect("a valid status"),
            SdkBody::from(body),
        );
        if let Some(error_type) = error_type {
            resp.headers_mut()
                .insert(ERROR_TYPE_HEADER, error_type.to_string());
        }
        resp
    }

    /// The error shape `resp` names in the header, or `""` when it names none.
    fn header_shape(resp: &RtResponse) -> String {
        resp.headers()
            .get(ERROR_TYPE_HEADER)
            .unwrap_or_default()
            .to_string()
    }

    /// The error shape `resp` names in its body, or `""` when it names none.
    fn body_shape(resp: &RtResponse) -> String {
        serde_json::from_slice::<Value>(resp.body().bytes().expect("an in-memory body"))
            .ok()
            .and_then(|document| {
                document
                    .get(SHAPE_DISCRIMINATOR)
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default()
    }

    /// RULE: the refusal the renderer named with the modelled not-found shape names the tag
    /// tier's code in BOTH places a JSON failure carries it.
    ///
    /// The rows differ along what the rule generalises over: which operation of the surface
    /// stated the refusal (the sentence is one, the renderer's output differs only in the
    /// members the shape declares), whether the renderer named the shape in the header as well,
    /// and whether it wrote the discriminator namespaced.
    #[test]
    fn the_tag_surfaces_not_found_refusal_names_the_tag_tiers_code() {
        let sentence = crate::state::TAG_RESOURCE_GONE_MESSAGE;
        // (case, the body as rendered, the header as rendered)
        let rows: Vec<(&str, String, Option<&str>)> = vec![
            (
                "a tag read's refusal",
                format!(r#"{{"__type":"{MODELLED_NOT_FOUND_SHAPE}","message":"{sentence}"}}"#),
                Some(MODELLED_NOT_FOUND_SHAPE),
            ),
            (
                "a tag write's refusal",
                format!(r#"{{"__type":"{MODELLED_NOT_FOUND_SHAPE}","message":"{sentence}"}}"#),
                Some(MODELLED_NOT_FOUND_SHAPE),
            ),
            (
                "a refusal the renderer named in the body alone",
                format!(r#"{{"__type":"{MODELLED_NOT_FOUND_SHAPE}","message":"{sentence}"}}"#),
                None,
            ),
            (
                "a namespaced discriminator",
                format!(
                    r#"{{"__type":"com.amazonaws.wickr#{MODELLED_NOT_FOUND_SHAPE}","message":"{sentence}"}}"#
                ),
                Some(MODELLED_NOT_FOUND_SHAPE),
            ),
        ];

        for (case, body, error_type) in rows {
            let answered = tag_surface_refusal(response(404, &body, error_type));
            assert_eq!(
                answered.status().as_u16(),
                404,
                "case {case:?}: the status stays the renderer's, got {}",
                answered.status().as_u16()
            );
            assert_eq!(
                header_shape(&answered),
                TAG_SURFACE_NOT_FOUND_CODE,
                "case {case:?}: expected the header to name {TAG_SURFACE_NOT_FOUND_CODE:?}, got \
                 {:?}",
                header_shape(&answered)
            );
            assert_eq!(
                body_shape(&answered),
                TAG_SURFACE_NOT_FOUND_CODE,
                "case {case:?}: expected the body to name {TAG_SURFACE_NOT_FOUND_CODE:?}, got \
                 {:?}",
                body_shape(&answered)
            );
            let document: Value =
                serde_json::from_slice(answered.body().bytes().expect("an in-memory body"))
                    .expect("the body is JSON");
            assert_eq!(
                document.get("message").and_then(Value::as_str),
                Some(sentence),
                "case {case:?}: the sentence must survive, got {document}"
            );
        }
    }

    /// RULE: every answer this rule does not own is returned exactly as its renderer wrote it —
    /// a success and a refusal of another shape, whose own code a client still resolves.
    ///
    /// The rows span what else these operations answer: the success of each of the three, the
    /// tag map refusal they state at the modelled validation status, the body layer's own
    /// refusal, and a refusal of another shape that happens to travel at the not-found status.
    #[test]
    fn an_answer_this_rule_does_not_own_is_returned_unchanged() {
        // (case, the status answered, the body, the header)
        let rows: &[(&str, u16, &str, Option<&str>)] = &[
            ("a tag read", 200, r#"{"tags":{"env":"prod"}}"#, None),
            ("a tag write", 204, "", None),
            (
                "a refused tag map",
                422,
                r#"{"__type":"ValidationError","reasons":[{"field":"tags"}]}"#,
                Some("ValidationError"),
            ),
            (
                "a body this API turns down",
                400,
                r#"{"__type":"BadRequestException","message":"invalid request body"}"#,
                Some("BadRequestException"),
            ),
            (
                "another shape at the not-found status",
                404,
                r#"{"__type":"ForbiddenError","message":"Network not found"}"#,
                Some("ForbiddenError"),
            ),
        ];

        for (case, status, body, error_type) in rows {
            let answered = tag_surface_refusal(response(*status, body, *error_type));
            assert_eq!(
                answered.headers().get(ERROR_TYPE_HEADER),
                *error_type,
                "case {case:?}: the header stays as rendered, got {:?}",
                answered.headers().get(ERROR_TYPE_HEADER)
            );
            assert_eq!(
                answered.body().bytes().expect("an in-memory body"),
                body.as_bytes(),
                "case {case:?}: the body must be byte-identical"
            );
        }
    }

    /// RULE: the code the tag tier names is no error shape of this service's model, which is
    /// why a client generated from the model resolves none from it.
    #[test]
    fn the_tag_tiers_code_is_no_shape_of_this_model() {
        // Every error shape this model declares for the tag surface's operations, from
        // `smithy_query(query="operation",operation="ListTagsForResource")`.
        const MODELLED_SHAPES: [&str; 7] = [
            "BadRequestError",
            "ForbiddenError",
            "InternalServerError",
            "RateLimitError",
            "ResourceNotFoundError",
            "UnauthorizedError",
            "ValidationError",
        ];
        assert!(
            MODELLED_SHAPES.contains(&MODELLED_NOT_FOUND_SHAPE),
            "case \"the shape the renderer names\": expected one of {MODELLED_SHAPES:?}, got \
             {MODELLED_NOT_FOUND_SHAPE:?}"
        );
        assert!(
            !MODELLED_SHAPES.contains(&TAG_SURFACE_NOT_FOUND_CODE),
            "case \"the code the tag tier names\": expected a code outside {MODELLED_SHAPES:?}, \
             got {TAG_SURFACE_NOT_FOUND_CODE:?}"
        );
    }
}
