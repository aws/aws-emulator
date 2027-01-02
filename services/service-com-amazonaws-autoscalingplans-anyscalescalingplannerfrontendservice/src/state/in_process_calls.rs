// SPDX-License-Identifier: CC0-1.0

//! The in-process calls this service makes to the services that OWN a scaling plan's target
//! tracking scaling policies, and the reading of what one of them answered.
//!
//! A plan's policies are not records kept here: they belong to the service that owns the
//! scalable resource the plan covers — Application Auto Scaling for a DynamoDB table, an ECS
//! service, a Spot Fleet request or an Aurora replica set
//! ([`super::application_auto_scaling`]), Amazon EC2 Auto Scaling for an Auto Scaling group
//! ([`super::ec2_auto_scaling`]) — so applying a plan means CALLING that service, and the two
//! paths need the same three things: the request signed as the identity the framework hands
//! this service, dispatched over the in-process connector, and the answer read far enough to
//! tell the called service's own answer from the emulator's own front door refusing a call
//! nothing served. They are written once here, so a change to the signing or to the reading of
//! an answer is made in one place.
//!
//! The two protocols those services speak are both driven from here: the `awsJson1_1` request
//! Application Auto Scaling takes ([`json_rpc`]) and the AWS Query API request Amazon EC2 Auto
//! Scaling takes ([`query_action`]), whose form body's fields are percent-encoded by the
//! maintained coder for that encoding rather than by an escaper written here.
//!
//! Nothing here opens a socket or leaves the host: the connector dispatches the request back
//! into this same emulator, and an address no mounted service serves is answered by the front
//! door ([`Answered::unserved`]).

use ::serde_json::Value;

/// How much of an answer this service copies and reads.
///
/// The EMULATOR's own bound: each of these answers is a page of policy names or a single
/// policy's ARN, so the bytes a read costs are fixed here rather than by whatever the called
/// service answers.
const MAX_ANSWER_BYTES: usize = 64 * 1024;

/// The media type an `awsJson1_1` request and its answer carry.
const AWS_JSON_1_1: &str = "application/x-amz-json-1.1";

/// The media type an AWS Query API request carries its form-encoded body in.
const FORM_URLENCODED: &str = "application/x-www-form-urlencoded";

/// What one in-process call answered.
///
/// Only what deciding whether the called service HOLDS what this plan asked it to hold takes:
/// the status it answered with, and the body it carried, read up to [`MAX_ANSWER_BYTES`].
#[derive(Debug)]
pub struct Answered {
    /// The status the answer carried.
    status: u16,
    /// The body it carried, up to [`MAX_ANSWER_BYTES`].
    payload: Vec<u8>,
}

impl Answered {
    /// Whether the called service answered a success.
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The document the answer carries, when the body is one.
    pub fn document(&self) -> Option<Value> {
        ::serde_json::from_slice(&self.payload).ok()
    }

    /// Whether this is the emulator's own FRONT DOOR refusing a call no mounted service served,
    /// rather than an answer from the addressed service itself
    /// (`::service_common::in_process_refusal`) — which is what an engine that does not hold
    /// that service answers, and resolves nothing rather than refusing anything.
    pub fn unserved(&self) -> bool {
        ::service_common::in_process_refusal::is_transport_refusal(&self.payload)
    }

    /// The text of every `<name>` element of the XML document the answer carries, in document
    /// order, and nothing for an answer that carries no such document.
    ///
    /// Read through the maintained XML reader rather than by scanning the bytes: the document
    /// comes from another service's answer, so it is parsed by something that reports a
    /// malformed one instead of guessing at it.
    pub fn xml_element_texts(&self, name: &str) -> Vec<String> {
        let Ok(document) = ::std::str::from_utf8(&self.payload) else {
            return Vec::new();
        };
        let Ok(parsed) = ::roxmltree::Document::parse(document) else {
            return Vec::new();
        };
        parsed
            .descendants()
            .filter(|node| node.has_tag_name(name))
            .map(|node| node.text().unwrap_or_default().trim().to_string())
            .collect()
    }
}

/// One `awsJson1_1` call: the operation in the `X-Amz-Target` header and the input document as
/// the body.
pub async fn json_rpc(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    signing_name: &str,
    target_prefix: &str,
    region: &str,
    operation: &str,
    request: &Value,
) -> Option<Answered> {
    let body = ::serde_json::to_vec(request).ok()?;
    let built = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", service_host(signing_name, region))
        .header("content-type", AWS_JSON_1_1)
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .body(body)
        .ok()?;
    call(callback, signing_name, region, built).await
}

/// One AWS Query API call: the action, the API version and the operation's parameters as the
/// fields of a form body.
pub async fn query_action(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    signing_name: &str,
    region: &str,
    version: &str,
    action: &str,
    params: &[(String, String)],
) -> Option<Answered> {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&percent_encoded(value));
    }
    let built = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", service_host(signing_name, region))
        .header("content-type", FORM_URLENCODED)
        .body(body.into_bytes())
        .ok()?;
    call(callback, signing_name, region, built).await
}

/// The host a call to `signing_name` is addressed on, which is also what names the service a
/// host-addressed request resolves to.
fn service_host(signing_name: &str, region: &str) -> String {
    format!("{signing_name}.{region}.amazonaws.com")
}

/// Percent-encode one form field value, through the maintained coder for that encoding: every
/// byte outside the ASCII alphanumerics is escaped — the conservative set, and over-encoding an
/// unreserved byte is still correct (RFC 3986 section 2.1) — so a value carrying a resource
/// id's `:` and `/` stays one form field.
fn percent_encoded(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// Sign `request` as the identity the framework hands this service and dispatch it in process,
/// answering what the called service answered.
///
/// `None` where the call could not be MADE at all (it could not be signed, or nothing in this
/// process could dispatch it), which is a fact about this process rather than about the
/// request.
async fn call(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    signing_name: &str,
    region: &str,
    mut request: ::http::Request<Vec<u8>>,
) -> Option<Answered> {
    // The emulator verifies every request signature, so an in-process call carries one too:
    // the credential the framework hands this service, signed through the tree's one
    // in-process signer. It is never reported or logged.
    ::service_common::in_process_sigv4::sign_callback_request(
        &mut request,
        signing_name,
        region,
        callback,
    )
    .await
    .ok()?;
    let (parts, body) = request.into_parts();
    let request = ::aws_smithy_runtime_api::http::Request::try_from(::http::Request::from_parts(
        parts,
        ::aws_smithy_types::body::SdkBody::from(::bytes::Bytes::from(body)),
    ))
    .ok()?;
    let answer = {
        use ::aws_smithy_runtime_api::client::http::HttpConnector;
        let connector = callback.http_connector();
        HttpConnector::call(&connector, request).await.ok()?
    };
    // Only the prefix one of these answers can occupy is copied and parsed: everything past the
    // cap is dropped, which leaves a long body an answer this reader cannot read rather than an
    // allocation the answer chose the size of.
    let payload: Vec<u8> = answer
        .body()
        .bytes()
        .unwrap_or_default()
        .iter()
        .take(MAX_ANSWER_BYTES)
        .copied()
        .collect();
    Some(Answered {
        status: answer.status().as_u16(),
        payload,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One answer carrying `payload`.
    fn answered(payload: &str) -> Answered {
        Answered {
            status: 200,
            payload: payload.as_bytes().to_vec(),
        }
    }

    /// RULE: every element of the named tag is read, in document order, so a paged list of
    /// names is read whole rather than as its first entry.
    #[test]
    fn every_element_of_the_named_tag_is_read() {
        // (case, the answer's body, the names it carries)
        let rows: &[(&str, &str, &[&str])] = &[
            (
                "a list of policies",
                "<DescribePoliciesResponse><ScalingPolicies><member><PolicyName>one\
                 </PolicyName></member><member><PolicyName>two</PolicyName></member>\
                 </ScalingPolicies></DescribePoliciesResponse>",
                &["one", "two"],
            ),
            (
                "a list of one",
                "<DescribePoliciesResponse><ScalingPolicies><member><PolicyName>only\
                 </PolicyName></member></ScalingPolicies></DescribePoliciesResponse>",
                &["only"],
            ),
            (
                "an empty list",
                "<DescribePoliciesResponse><ScalingPolicies></ScalingPolicies>\
                 </DescribePoliciesResponse>",
                &[],
            ),
            ("a body that is no document at all", r#"{"Policies":[]}"#, &[]),
            ("no body", "", &[]),
        ];
        for (case, payload, expected) in rows {
            let read = answered(payload).xml_element_texts("PolicyName");
            assert_eq!(
                read, *expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: a form field's value is escaped, so a value carrying a separator stays one field.
    #[test]
    fn a_form_field_value_is_escaped() {
        // (case, the value, what the field carries). NON_ALPHANUMERIC escapes every byte
        // outside the ASCII alphanumerics, the conservative set, so an unreserved byte is
        // escaped too — which a decoder reads back as itself (RFC 3986 section 2.1).
        let rows: &[(&str, &str, &str)] = &[
            ("a plain name", "myasg", "myasg"),
            ("a hyphenated name", "my-asg", "my%2Dasg"),
            (
                "a resource id carrying a separator",
                "autoScalingGroup/my-asg",
                "autoScalingGroup%2Fmy%2Dasg",
            ),
            ("a value carrying an ampersand", "a&b", "a%26b"),
            ("a value carrying a space", "a b", "a%20b"),
        ];
        for (case, value, expected) in rows {
            let encoded = percent_encoded(value);
            assert_eq!(
                encoded, *expected,
                "case {case:?}: expected {expected:?}, got {encoded:?}"
            );
        }
    }
}
