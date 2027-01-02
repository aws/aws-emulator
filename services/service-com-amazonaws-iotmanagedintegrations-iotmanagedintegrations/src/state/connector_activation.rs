// SPDX-License-Identifier: CC0-1.0

//! The CLOUD CONNECTOR a C2C account association is established through, and the ONE hop
//! this service makes to it.
//!
//! A connector destination "connect[s] a cloud-to-cloud (C2C) connector to the customer's
//! Amazon Web Services account", and a `LAMBDA` endpoint is how that connector reaches the
//! third-party cloud: the function its `arn` names is INVOKED
//! ([`super::CloudConnector::endpoint_config`]). Linking an end user's third-party account
//! is therefore work the CONNECTOR performs, not work this service can answer out of its own
//! store — so a create that needs a user linked asks the connector for it, under the
//! connector operation that does the linking ([`ACTIVATE_USER_OPERATION`]), and derives what
//! it reports from the connector's own answer:
//!
//! * the connector names the end user it activated — the association is established, so the
//!   record carries that terminal state ([`super::ASSOCIATION_STATE_SUCCEEDED`]);
//! * the connector answers the operation but names no user — no account was linked, which is
//!   the modelled conflict the caller is refused with ([`BLANK_ACTIVATION_MESSAGE`]), and
//!   nothing is recorded for it;
//! * nothing could be ASKED — the destination's connector names no function, the function
//!   could not be invoked, it failed, it reported the operation itself unhandled, or it
//!   answered nothing this service can read — which establishes nothing about the activation,
//!   so the create stands as the authorization flow it starts and the record keeps
//!   [`super::INITIAL_ASSOCIATION_STATE`]. A refusal has to be grounded in what was answered,
//!   never assumed, exactly as the reference resolutions beside this one are
//!   ([`super::references`]).
//!
//! The connector surface the hop travels on — the envelope's members, how long one hop is
//! given and what a response code other than the handled one establishes — is shared with the
//! other hop this service makes to a connector ([`super::connector_discovery`]), so the two
//! cannot address one connector two ways.
//!
//! The invocation is made THROUGH THIS EMULATOR, over the in-process transport the framework
//! hands this crate ([`smithy_server_runtime::OperationContext::callback`]) and through the
//! one Lambda client this crate builds ([`super::references`]): nothing is dialled and no
//! connection is opened, so what a create reports is what the function itself returned.

use ::serde_json::{json, Value};

/// The connector operation that LINKS an end user's third-party account, which a create of
/// an account association is recorded invoking the destination's connector for.
pub const ACTIVATE_USER_OPERATION: &str = "AWS.ActivateUser";

/// How this service states that the connector answered [`ACTIVATE_USER_OPERATION`] naming no
/// end user: the whole sentence is FIXED text for this error class — it names the connector
/// operation and the member that came back blank, and interpolates nothing of the request or
/// of the stored record — the way the other reasons this resource is refused with are
/// ([`super::ACCOUNT_ASSOCIATION_CONFLICT_REASON`]).
pub const BLANK_ACTIVATION_MESSAGE: &str = "ActivateUser on the connector returned a blank userId.";

/// How long one connector invocation is given to answer before the create that made it
/// carries on with nothing established about the activation.
///
/// This emulator's own ceiling rather than a duration AWS publishes: it is held generous —
/// the function's own `Timeout` is what bounds the run — and exists so a connector that never
/// answers cannot hold a create open for ever.
pub(super) const CONNECTOR_DEADLINE: ::std::time::Duration = ::std::time::Duration::from_secs(30);

/// The member the connector event carries its operation under, and the member the answer's
/// envelope carries. Both halves of a connector exchange are a `payload` beside a `header`,
/// as the recorded exchange of this operation shows: the request names the operation on
/// `payload.operationName`, and the answer reports its outcome on `header.responseCode` with
/// the operation's own result on `payload`.
pub(super) const PAYLOAD_MEMBER: &str = "payload";
pub(super) const HEADER_MEMBER: &str = "header";
pub(super) const OPERATION_NAME_MEMBER: &str = "operationName";
pub(super) const RESPONSE_CODE_MEMBER: &str = "responseCode";

/// The member of the answer's payload that names the end user the connector activated.
const USER_ID_MEMBER: &str = "userId";

/// The `header.responseCode` of a connector answer that HANDLED the operation it was sent.
/// Any other code is a connector that did not carry the operation out at all, which says
/// nothing about the end user's account.
pub(super) const HANDLED_RESPONSE_CODE: i64 = 200;

/// What a connector's answer to [`ACTIVATE_USER_OPERATION`] establishes about the end user's
/// account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Activation {
    /// The connector linked the account and named the end user it activated.
    Activated(String),
    /// The connector answered the operation naming no end user at all.
    Blank,
    /// Nothing was established: there was no connector function to ask, or the invocation
    /// produced no answer this service can read one out of.
    NotEstablished,
}

/// Ask the cloud-connector function `lambda_arn` to activate this association's end user, and
/// read what it answered.
///
/// Synchronous — the create is not answered until the connector has, because the connector's
/// answer IS what the create reports — and bounded by [`CONNECTOR_DEADLINE`], so a function
/// that never returns leaves the activation unestablished rather than holding the request
/// open. A function that could not be invoked, one that RAISED (Lambda's `FunctionError`) and
/// one that answered something other than a JSON document each establish nothing either: none
/// of them is the connector reporting on the end user's account.
pub async fn activate_user(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    lambda_arn: &str,
) -> Activation {
    let call = super::references::lambda_client(ctx, region, lambda_arn)
        .invoke()
        .function_name(lambda_arn)
        // "RequestResponse (default) – Invoke the function synchronously": the answer is
        // what the create reports, so there is nothing to answer until the run ends.
        .invocation_type(::aws_sdk_lambda::types::InvocationType::RequestResponse)
        // A `Value` renders as JSON text infallibly, so there is no serialization failure
        // here that could hand the connector an event it cannot read.
        .payload(::aws_sdk_lambda::primitives::Blob::new(
            activate_user_event().to_string().into_bytes(),
        ))
        .send();
    let answered = match ::tokio::time::timeout(CONNECTOR_DEADLINE, call).await {
        Ok(answered) => answered,
        Err(_elapsed) => {
            ::tracing::warn!(
                lambda = ?lambda_arn,
                "the cloud connector did not answer the end-user activation in time"
            );
            return Activation::NotEstablished;
        }
    };
    let output = match answered {
        Ok(output) => output,
        Err(error) => {
            // An assembly with no Lambda to ask lands here too, so this establishes nothing
            // about the activation — and it is worth a warning, because a create against such
            // an assembly is one where this reading does not run. The caller's own value is
            // rendered in its escaped `Debug` form, so a value carrying a newline cannot
            // forge a log line.
            ::tracing::warn!(
                lambda = ?lambda_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a cloud connector could not be invoked for the end-user activation"
            );
            return Activation::NotEstablished;
        }
    };
    if output
        .function_error
        .as_deref()
        .is_some_and(|signal| !signal.trim().is_empty())
    {
        ::tracing::warn!(
            lambda = ?lambda_arn,
            "the cloud connector raised while activating the end user"
        );
        return Activation::NotEstablished;
    }
    let bytes = output
        .payload
        .map(::aws_sdk_lambda::primitives::Blob::into_inner)
        .unwrap_or_default();
    match ::serde_json::from_slice::<Value>(&bytes) {
        Ok(answer) => activation_of(&answer),
        Err(error) => {
            ::tracing::warn!(
                lambda = ?lambda_arn,
                error = %error,
                "a cloud connector answered the end-user activation with no JSON document"
            );
            Activation::NotEstablished
        }
    }
}

/// The event a connector is handed for [`ACTIVATE_USER_OPERATION`]: the operation it is being
/// asked to carry out, on the `payload` of the exchange envelope.
///
/// Nothing else is put on it. The credentials the connector links the account with live in
/// the Secrets Manager secret its destination names, whose CONTENT this emulator never reads
/// ([`super::connector_destination_secret_arn`]), so any further member here could only be
/// invented.
fn activate_user_event() -> Value {
    json!({ PAYLOAD_MEMBER: { OPERATION_NAME_MEMBER: ACTIVATE_USER_OPERATION } })
}

/// What `answer` — the JSON document a connector answered [`ACTIVATE_USER_OPERATION`] with —
/// establishes about the end user's account.
///
/// The end user is read off the answer's own payload, and only from an answer whose envelope
/// reports the operation HANDLED: an answer stating any other response code is a connector
/// that did not carry the activation out, which establishes nothing about the account rather
/// than establishing that no user was named. A `userId` of whitespace names no user, since the
/// value is an identifier rather than text.
pub fn activation_of(answer: &Value) -> Activation {
    let reported = answer
        .get(HEADER_MEMBER)
        .and_then(|header| header.get(RESPONSE_CODE_MEMBER));
    if reported.is_some_and(|code| code.as_i64() != Some(HANDLED_RESPONSE_CODE)) {
        return Activation::NotEstablished;
    }
    answer
        .get(PAYLOAD_MEMBER)
        .and_then(|payload| payload.get(USER_ID_MEMBER))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|user| !user.is_empty())
        .map_or(Activation::Blank, |user| {
            Activation::Activated(user.to_string())
        })
}

impl super::ComAmazonawsIotmanagedintegrationsIotmanagedintegrationsState {
    /// The cloud-connector function a create against the connector destination
    /// `connector_destination_id` of `region` has to ask, if any: the `arn` of the `LAMBDA`
    /// endpoint of the C2C connector that destination was created against.
    ///
    /// `None` where there is no function to ask — this region holds no such destination, the
    /// connector it names is gone, or that connector's endpoint configures no Lambda at all —
    /// which is what leaves an activation unestablished ([`Activation::NotEstablished`]).
    /// A pure READ of both records, so asking changes nothing a later caller sees.
    pub fn destination_connector_lambda(
        &self,
        region: &str,
        connector_destination_id: &str,
    ) -> Option<String> {
        let destination = self.connector_destination_in(region, connector_destination_id)?;
        self.cloud_connector_in(region, &destination.cloud_connector_id)?
            .endpoint_config
            .lambda
            .as_ref()
            .map(|lambda| lambda.arn.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::{activate_user_event, activation_of, Activation, ACTIVATE_USER_OPERATION};

    use ::serde_json::{json, Value};

    /// RULE: the end user an account association is established for is the one the connector
    /// NAMES in its answer; an answer naming none — however it spells "none" — establishes no
    /// account, while an answer reporting the operation itself unhandled establishes nothing
    /// about the account at all.
    ///
    /// The rows differ along the FORM of the answer, which is what the rule generalises over:
    /// the user id member present and non-empty, present and empty, present as whitespace,
    /// present with a value of another JSON type, absent, its whole payload absent, and an
    /// envelope reporting a response code other than the handled one — as an integer and as a
    /// value of another type.
    #[test]
    fn the_end_user_is_the_one_the_connector_names() {
        let rows: Vec<(&str, Value, Activation)> = vec![
            (
                "a named end user",
                json!({"header": {"responseCode": 200}, "payload": {"userId": "partner-user-1"}}),
                Activation::Activated("partner-user-1".to_string()),
            ),
            (
                "a named end user and no envelope at all",
                json!({"payload": {"userId": "partner-user-2"}}),
                Activation::Activated("partner-user-2".to_string()),
            ),
            (
                "a user id carrying surrounding space",
                json!({"header": {"responseCode": 200}, "payload": {"userId": " spaced-user "}}),
                Activation::Activated("spaced-user".to_string()),
            ),
            (
                "an empty user id",
                json!({"header": {"responseCode": 200}, "payload": {"userId": ""}}),
                Activation::Blank,
            ),
            (
                "a user id of whitespace",
                json!({"header": {"responseCode": 200}, "payload": {"userId": "   "}}),
                Activation::Blank,
            ),
            (
                "a user id that is no string",
                json!({"header": {"responseCode": 200}, "payload": {"userId": 17}}),
                Activation::Blank,
            ),
            (
                "a payload naming no user id",
                json!({"header": {"responseCode": 200}, "payload": {"responseMessage": "handled"}}),
                Activation::Blank,
            ),
            (
                "an answer carrying no payload",
                json!({"header": {"responseCode": 200}}),
                Activation::Blank,
            ),
            (
                "an answer that is no object",
                json!("handled"),
                Activation::Blank,
            ),
            (
                "an envelope reporting the operation unhandled",
                json!({"header": {"responseCode": 500}, "payload": {"userId": "partner-user-3"}}),
                Activation::NotEstablished,
            ),
            (
                "an envelope whose response code is no integer",
                json!({"header": {"responseCode": "200"}, "payload": {"userId": "partner-user-4"}}),
                Activation::NotEstablished,
            ),
        ];

        for (case, answer, expected) in rows {
            let actual = activation_of(&answer);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the event a connector is handed names the operation it is being asked to carry
    /// out, on the payload of the exchange envelope — which is where a connector function
    /// reads it from.
    #[test]
    fn the_event_names_the_connector_operation() {
        let event = activate_user_event();
        assert_eq!(
            event
                .get("payload")
                .and_then(|payload| payload.get("operationName"))
                .and_then(Value::as_str),
            Some(ACTIVATE_USER_OPERATION),
            "expected the event to name {ACTIVATE_USER_OPERATION:?} on its payload, got {event:?}"
        );
    }
}
