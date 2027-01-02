// SPDX-License-Identifier: CC0-1.0

//! How this signaling plane answers a request whose BODY the layer AHEAD of it refuses, and
//! which of the model's requirements that layer applies here.
//!
//! Both routes of this service are `POST`s whose every input member travels in the JSON body
//! (`smithy_query(query="operation",operation="GetIceServerConfig,SendAlexaOfferToMaster")`
//! binds no member to a label, a query parameter or a header), and recorded behaviour shows a
//! body member outside its modelled `@length`, or outside the value set of an enumerated type,
//! refused with HTTP 400 and the one fixed sentence
//! `service_common::front_door::INVALID_REQUEST_BODY` — which names neither the member, nor the
//! limit or the value set, nor the value the caller sent.
//!
//! RULE: that refusal is announced under the error shape THIS MODEL declares for an invalid
//! input value — [`super::channel_refusal::INVALID_ARGUMENT`], "The value for this input
//! parameter is invalid" (`smithy_query(query="shape", shape="InvalidArgumentException")`:
//! errorKind client, httpError 400, bound to both routes) — named in the form this LAYER names
//! a shape in: qualified with the API namespace this endpoint's wire declares its shapes under
//! ([`super::error_type_header`], which owns that form and the layer each form belongs to). A
//! `restJson1` client resolves a
//! failure's error shape from the `x-amzn-errortype` header and can resolve only a shape its
//! model declares, so a name outside the model is a failure no generated client can classify:
//! it falls through every typed branch, and a caller cannot tell a permanently bad argument
//! from throttling or an authorization failure on the same status. The same class refused by
//! this service's own code — a `ChannelARN` it cannot parse, a member the request omits — is
//! already that shape, so ONE logical failure keeps ONE code whichever layer of this endpoint
//! notices it first.
//!
//! The SENTENCE is the shared door's and is not restated here: the class selection and the
//! wording stay `service_common::front_door::length_or_enum_body`'s, the door each operation is
//! served behind ([`super::EmulatedService::new`]), so neither can drift per crate; only the
//! code that announces it is this service's own ([`super::error_type_locator`] owns which shape
//! each layer names).
//!
//! What this module also owns is the one thing that IS this endpoint's: WHICH violations the
//! door is asked about, because this endpoint does not apply every requirement the model states
//! ([`super::unenforced_member_patterns`]) and a door asked about a requirement the service
//! does not apply would refuse a request AWS serves.

use ::service_common::front_door::{length_or_enum_body, RefusedWithEchoes};
use ::service_common::validation::SubmittedEcho;
use ::smithy_server_runtime::{Refused, Violation};

/// How this endpoint words a body it refused: the shared `length_or_enum_body` sentence,
/// asked about the violations this endpoint APPLIES alone, announced under the shape this
/// model declares for an invalid input value, qualified as this layer qualifies a shape
/// ([`super::error_type_header`]).
///
/// A request whose only violations are requirements this endpoint does not apply is not a
/// body rejection at all — the door answers `None` for it and the layers behind it serve the
/// request ([`super::unenforced_member_patterns::Relaxed`]).
#[must_use]
pub fn applied_body_wording(refused: &[(Violation, SubmittedEcho)]) -> Option<Refused> {
    let applied: RefusedWithEchoes = refused
        .iter()
        .filter(|(violation, _)| !super::unenforced_member_patterns::is_unapplied(violation))
        .cloned()
        .collect();
    length_or_enum_body(&applied).map(|refused| Refused {
        code: super::error_type_header::qualified(super::channel_refusal::INVALID_ARGUMENT),
        message: refused.message,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::service_common::front_door::INVALID_REQUEST_BODY;
    use ::smithy_server_runtime::ViolationKind;

    /// Every error shape THIS service's model declares: the four errors bound to every
    /// operation and the two the viewer route adds
    /// (`smithy_query(query="digest")` reports common_errors
    /// `ClientLimitExceededException,InvalidArgumentException,NotAuthorizedException,
    /// ResourceNotFoundException` and `GetIceServerConfig` errors `InvalidClientException,
    /// SessionExpiredException`). Written out here, from the model, so a refusal announced
    /// under a name no client of this model can resolve fails this suite.
    const MODELLED_ERROR_SHAPES: &[&str] = &[
        "ClientLimitExceededException",
        "InvalidArgumentException",
        "NotAuthorizedException",
        "ResourceNotFoundException",
        "InvalidClientException",
        "SessionExpiredException",
    ];

    /// The WHOLE value this endpoint's wire announces a door-refused body under: the shape
    /// this model declares for an invalid input value, qualified with the API namespace this
    /// endpoint's wire declares a door-level refusal's shape under
    /// ([`super::super::error_type_header`]).
    ///
    /// Written out here as the recorded value rather than composed through that module, so a
    /// change to either half — the shape, or the namespace before it — fails this suite
    /// instead of following the implementation. Five other spellings of an exception name
    /// have been served on this wire and none of them classified this refusal, so what a
    /// client reads here is pinned as a whole value.
    const ANNOUNCED_BODY_REFUSAL_CODE: &str =
        "com.amazon.kinesis.video.v20170930.InvalidArgumentException";

    /// RULE: a refused body is announced under the shape this MODEL declares for an invalid
    /// input value — the one a `restJson1` client can resolve from the error-type header —
    /// qualified with the API namespace this layer names a shape under.
    #[test]
    fn a_refused_body_is_announced_under_a_shape_this_model_declares() {
        let answered = applied_body_wording(&[refused("clientId", ViolationKind::MinLength(1))])
            .expect("a length violation this endpoint applies is a body rejection");
        assert_eq!(
            answered.code, ANNOUNCED_BODY_REFUSAL_CODE,
            "case \"an empty viewer client id\": expected the shape this model declares for an \
             invalid input value, qualified as this layer qualifies one, got {:?}",
            answered.code
        );
        assert!(
            MODELLED_ERROR_SHAPES
                .contains(&super::super::error_type_header::shape_named(&answered.code)),
            "case \"an empty viewer client id\": a refusal must be announced under one of this \
             model's shapes ({MODELLED_ERROR_SHAPES:?}), got {:?}",
            answered.code
        );
    }

    /// One violation at `path` of class `kind`, with the value the caller submitted, as the
    /// walk hands a pair to a wording.
    fn refused(path: &str, kind: ViolationKind) -> (Violation, SubmittedEcho) {
        (
            Violation {
                path: path.to_string(),
                kind,
                value: Some("a value".to_string()),
                sensitive: false,
            },
            SubmittedEcho::Rendered("a value".to_string()),
        )
    }

    /// The rows span what one request can break: a length bound alone (on each member that
    /// carries one), a value outside an enumerated type, a requirement broken beside one
    /// this endpoint does not apply, and every other class — which the door leaves to the
    /// layers behind it.
    #[test]
    fn the_door_answers_for_the_requirements_this_endpoint_applies() {
        let cases: Vec<(&str, RefusedWithEchoes, bool)> = vec![
            (
                "the offer sender past its maximum",
                vec![refused("senderClientId", ViolationKind::MaxLength(256))],
                true,
            ),
            (
                "the optional TURN username past its maximum",
                vec![refused("username", ViolationKind::MaxLength(256))],
                true,
            ),
            (
                "an empty Alexa payload",
                vec![refused("messagePayload", ViolationKind::MinLength(1))],
                true,
            ),
            (
                "a service outside the modelled enumeration",
                vec![refused(
                    "service",
                    ViolationKind::EnumValue(vec!["TURN".to_string()]),
                )],
                true,
            ),
            (
                "an empty viewer client id",
                vec![refused("clientId", ViolationKind::MinLength(1))],
                true,
            ),
            (
                "two members past their maxima at once",
                vec![
                    refused("senderClientId", ViolationKind::MaxLength(256)),
                    refused("channelARN", ViolationKind::MaxLength(1024)),
                ],
                true,
            ),
            (
                "a length bound broken beside a requirement this endpoint does not apply",
                vec![
                    refused(
                        "messagePayload",
                        ViolationKind::Pattern("^[a-zA-Z0-9+/=]+$".to_string()),
                    ),
                    refused("senderClientId", ViolationKind::MaxLength(256)),
                ],
                true,
            ),
            (
                "a character class this endpoint does not apply, alone",
                vec![refused(
                    "messagePayload",
                    ViolationKind::Pattern("^[a-zA-Z0-9+/=]+$".to_string()),
                )],
                false,
            ),
            (
                "the relayed payload past the maximum this endpoint does not apply",
                vec![refused("messagePayload", ViolationKind::MaxLength(10_000))],
                false,
            ),
            (
                "a channel ARN that is not one",
                vec![refused(
                    "channelARN",
                    ViolationKind::Pattern("^arn:aws:kinesisvideo:.+$".to_string()),
                )],
                false,
            ),
            (
                "a member the request omits",
                vec![refused(
                    "senderClientId",
                    ViolationKind::MissingRequiredMember,
                )],
                false,
            ),
            (
                "a length bound broken beside a member the request omits",
                vec![
                    refused("clientId", ViolationKind::MaxLength(256)),
                    refused("senderClientId", ViolationKind::MissingRequiredMember),
                ],
                false,
            ),
            ("no violations at all", Vec::new(), false),
        ];
        for (case, violations, expected) in &cases {
            let answered = applied_body_wording(violations);
            assert_eq!(
                answered.is_some(),
                *expected,
                "case {case:?}: expected the door to answer == {expected}, got {answered:?}"
            );
            if let Some(answered) = answered {
                assert_eq!(
                    (answered.code.as_str(), answered.message.as_str()),
                    (ANNOUNCED_BODY_REFUSAL_CODE, INVALID_REQUEST_BODY),
                    "case {case:?}: expected this model's shape for an invalid input value, \
                     qualified as this layer qualifies one, and the one fixed sentence"
                );
            }
        }
    }
}
