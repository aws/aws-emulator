// SPDX-License-Identifier: CC0-1.0

//! Resolving the KMS key a `StartSnapshot` names, through KMS.
//!
//! A snapshot encrypted under a caller-named key is a snapshot that depends on another
//! service's resource, and `StartSnapshotRequest$KmsKeyArn` is a reference to it rather
//! than a value this service can judge on its own: the ARN's form is all the model
//! constrains, and an ARN of the right form can still name a key that does not exist.
//! So the reference is RESOLVED — through the KMS endpoint of this same emulator, the way
//! every emulated service reaches another, over the in-process transport the operation
//! callback hands out ([`smithy_server_runtime::OperationContext::callback`]). No socket
//! is opened, no name is resolved, and nothing outside this process is reachable: the
//! endpoint URL below is ADDRESSING for that transport, which routes the call back into
//! this emulator's own KMS service. Its only variable part is the Region the request was
//! signed for, which names which regional endpoint of this emulator is addressed; no
//! caller-supplied value becomes a destination, and the caller's `Authorization` header is
//! never forwarded — the credentials are the emulator's own.
//!
//! A key KMS does not hold is a DEPENDENT SERVICE refusing the request, and that is what
//! the caller is told: the refusal relays KMS's own answer — the exception class, its
//! message, the status its class is answered with and the identifier of that answer —
//! inside the tree's one rendering of a caught exception
//! (`service_common::relayed_refusal`), opened by this service's own sentence for a
//! dependency it could not use. KMS's sentence is worded around the key identifier the
//! CALLER supplied, so it is held to what that rendering leaves of the `@length` of the
//! `Message` carrying it, like every other refusal this service words around a value whose
//! size it does not bound.
//!
//! An emulator assembled WITHOUT a KMS cannot resolve anything, so the reference is
//! accepted as given: the transport's own refusal says nothing about the key, and
//! refusing every encrypted snapshot would make this service unusable without KMS
//! mounted beside it.

use ::aws_sdk_kms::error::{ProvideErrorMetadata, SdkError};
use ::aws_smithy_runtime_api::client::orchestrator::HttpResponse;
use ::service_common::relayed_refusal::{answered_request_id, caught_exception_message, CaughtCall};

/// The service name a relayed KMS refusal names itself by, which is KMS's own in the
/// wrapped failure this service relays.
const KMS_SERVICE_NAME: &str = "AWSKMS";

/// The package the relayed exception class is named under, which is KMS's own: the
/// wrapped failure is reported as `com.amazonaws.services.kms.model.<ErrorCode>`.
const KMS_EXCEPTION_PACKAGE: &str = "com.amazonaws.services.kms.model";

/// The status a relayed KMS refusal reports for a request KMS rejected, and the one for a
/// fault on its side: KMS answers a client-side refusal with 400 and a fault of its own
/// with 500, whichever exception shape carries it, so the status the relay states is the
/// one for the refusal's CLASS rather than the status line of one answer.
const KMS_CLIENT_STATUS: u16 = 400;
const KMS_FAULT_STATUS: u16 = 500;

/// How this service introduces a dependent service's refusal: its own opening of the
/// `Message` it answers with, which the relayed answer follows. Without its colon, which
/// the rendering of the envelope states.
const DEPENDENCY_RELAY_OPENING: &str = "Invalid parameters for a dependent service";

/// The outcome of resolving a `KmsKeyArn`.
#[derive(Debug)]
pub enum KeyReference {
    /// The key resolved, or there was no KMS to resolve it against (see the module
    /// docs): the request may create its snapshot.
    Usable,
    /// KMS refused the reference. The string is the `Message` this service answers with:
    /// its own sentence for a dependency it could not use, wrapping KMS's answer.
    Refused(String),
}

/// The AWS Region a request was signed for, which is the Region the key it names lives
/// in: a KMS key is a regional resource, so the same key identifier in another Region is
/// a different (absent) key. An unsigned request names no Region, so it is attributed to
/// the Region every emulated endpoint answers on by default.
pub fn request_region(ctx: &smithy_server_runtime::OperationContext<'_>) -> String {
    ::emulator_server::sigv4_credential_scope(&ctx.parts().headers)
        .map_or_else(|| DEFAULT_REGION.to_string(), |scope| scope.region)
}

/// The Region an unsigned request is attributed to, which is the one every emulated
/// endpoint answers on when a request's credential scope names none.
const DEFAULT_REGION: &str = "us-east-1";

/// Resolve `kms_key_arn` through the KMS endpoint of this emulator, in the Region the
/// request was signed for.
///
/// `DescribeKey` is the read that resolves a key reference and nothing else: it reports
/// the key's metadata, so a key KMS holds answers it and a key it does not hold is
/// refused with the not-found class this relays.
pub async fn resolve_key(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kms_key_arn: &str,
) -> KeyReference {
    match kms_client(ctx, region)
        .describe_key()
        .key_id(kms_key_arn)
        .send()
        .await
    {
        Ok(_) => KeyReference::Usable,
        Err(error) => classify(&error),
    }
}

/// Which [`KeyReference`] an SDK error from the resolving call is.
///
/// A refusal KMS stated is relayed as it was answered: the exception class it stated it
/// under, the message it stated, the status its class is answered with, and the
/// identifier of that answer — read off that answer by the tree's one reading of it
/// (`service_common::relayed_refusal::answered_request_id`). An error that reached no KMS
/// at all, and a fault that reached no answer, say nothing about the key, so the reference
/// is left as given.
fn classify<E: ProvideErrorMetadata + ::std::error::Error + 'static>(
    error: &SdkError<E, HttpResponse>,
) -> KeyReference {
    let SdkError::ServiceError(context) = error else {
        ::tracing::debug!(
            error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
            "KMS did not answer the key reference of this snapshot"
        );
        return KeyReference::Usable;
    };
    let refused = context.err();
    let Some(code) = refused.code() else {
        // An answer with no error code names no class to relay.
        return KeyReference::Usable;
    };
    if TRANSPORT_REFUSALS.contains(&code) {
        ::tracing::debug!(
            code,
            "no KMS answered the key reference of this snapshot"
        );
        return KeyReference::Usable;
    }
    let answered = context.raw();
    let status = if answered.status().as_u16() >= KMS_FAULT_STATUS {
        KMS_FAULT_STATUS
    } else {
        KMS_CLIENT_STATUS
    };
    let request_id = answered_request_id(answered.headers());
    KeyReference::Refused(relayed_message(code, status, &request_id, refused.message()))
}

/// This service's sentence for a dependency it could not use, wrapping the answer the
/// dependency gave: its exception class, the sentence it stated, the status its class is
/// answered with and the identifier of that answer.
///
/// The envelope around that answer is the tree's ONE rendering of a caught exception
/// (`service_common::relayed_refusal::caught_exception_message`), so a client parses one
/// form whichever emulated service relayed the call.
///
/// What this service decides is how much of the dependency's own sentence that envelope
/// leaves: the sentence is worded around the key identifier the CALLER supplied, and an
/// echoed member's own bound does not bound the message that carries it — `KmsKeyArn` is
/// `@length` 1..2048, eight times the whole budget the `Message` has
/// ([`crate::state::ERROR_MESSAGE_MAX_LENGTH`]), so unheld it puts an ordinary key ARN past
/// the bound and a maximal one a kilobyte past. So the relayed sentence is held to what the
/// envelope leaves ([`crate::state::fitted_echo`]) before the envelope is worded around it,
/// and how much the envelope itself occupies is MEASURED by rendering it around no sentence
/// at all rather than counted by hand — the rendering states the sentence followed by one
/// space, which is the separator added here.
fn relayed_message(code: &str, status: u16, request_id: &str, said: Option<&str>) -> String {
    let call = CaughtCall {
        service: KMS_SERVICE_NAME,
        status,
        code,
        request_id,
    };
    let envelope =
        caught_exception_message(DEPENDENCY_RELAY_OPENING, KMS_EXCEPTION_PACKAGE, "", call);
    // An answer that stated no sentence of its own carries no caller-supplied value: the
    // envelope alone is worded from this service's opening and the answer's own bounded
    // vocabulary (its exception class and identifier), so there is no echo to hold.
    let Some(said) = said else {
        return envelope;
    };
    let held = crate::state::fitted_echo(envelope.len() + 1, said);
    caught_exception_message(DEPENDENCY_RELAY_OPENING, KMS_EXCEPTION_PACKAGE, &held, call)
}

/// The codes the TRANSPORT answers when this emulator was assembled without a KMS, or
/// when more than one of its services claims a KMS request. Either way the call reached
/// no KMS, so it says nothing about the key — the same reading every service that calls
/// another in process makes of these two codes.
const TRANSPORT_REFUSALS: [&str; 2] = ["UnknownService", "AmbiguousService"];

/// A KMS client over the in-process callback into this same emulator.
///
/// `region` is the request's own signing Region, so the key is resolved where the
/// snapshot that names it is created. The transport is in-process, so there is nothing to
/// retry, time out or watch for a stalled stream — each would need a sleep implementation
/// this client is not given — and the credentials the callback hands over are used
/// directly rather than cached. Those credentials are the emulator's own: the caller's
/// `Authorization` header is never forwarded.
fn kms_client(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> ::aws_sdk_kms::Client {
    let config = ::aws_sdk_kms::Config::builder()
        .behavior_version(::aws_sdk_kms::config::BehaviorVersion::latest())
        .region(::aws_sdk_kms::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://kms.{region}.amazonaws.com"))
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .http_client(ctx.callback().http_client())
        .retry_config(::aws_sdk_kms::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_kms::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_kms::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_kms::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_kms::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::relayed_message;
    use crate::state::ERROR_MESSAGE_MAX_LENGTH;

    /// The identifier of the answer the clause names, fixed here so every row below states
    /// the same sentence twice — once as the relay builds it, once as this test words it.
    const ANSWER_ID: &str = "11111111-2222-3333-4444-555555555555";

    /// The modelled `@length` maximum of `com.amazonaws.ebs#KmsKeyArn`
    /// (`smithy_query(query="shape",shape="com.amazonaws.ebs#KmsKeyArn")` reports `@length`
    /// 1..2048), which is how large a key identifier a refusal may be worded around.
    const KMS_KEY_ARN_MAX_LENGTH: usize = 2048;

    /// A key ARN of the form the modelled `@pattern` admits
    /// (`^arn:aws[a-z\-]*:kms:.*:[0-9]{12}:key/`), naming `key_id`.
    fn key_arn(key_id: &str) -> String {
        format!("arn:aws:kms:us-east-1:123456789012:key/{key_id}")
    }

    /// The opening this service words, restated here so the rows pin the wording rather
    /// than reading it back out of the code under test.
    fn opening(code: &str) -> String {
        format!(
            "Invalid parameters for a dependent service: \
             com.amazonaws.services.kms.model.{code}: "
        )
    }

    /// The clause naming the answer being relayed, restated for the same reason.
    fn clause(code: &str, status: u16, request_id: &str) -> String {
        format!(
            "(Service: AWSKMS; Status Code: {status}; Error Code: {code}; \
             Request ID: {request_id}; Proxy: null)"
        )
    }

    /// RULE: the sentence this service answers a refused dependency reference with states
    /// its own text and the relayed answer's whole clause, and holds the answer's OWN
    /// sentence — the part worded around the key identifier the caller supplied — to what
    /// that text leaves of the `@length` of the `Message` member carrying it, naming the
    /// held sentence's byte count where it did not fit.
    ///
    /// The rows span what the rule generalises over: which exception class the dependency
    /// refused under (every class `DescribeKey` models, from
    /// `smithy_query(query="operation",operation="DescribeKey")`: `NotFoundException`,
    /// `InvalidArnException`, `KMSInternalException`, `DependencyTimeoutException`), the
    /// status that class is answered with, and the size and encoding of the sentence it
    /// stated — one short enough to relay whole, one worded around an ordinary key ARN, one
    /// worded around a key identifier at the modelled maximum, one carrying multi-byte
    /// characters, and an answer that stated no sentence at all.
    #[test]
    fn every_relayed_dependency_refusal_fits_the_modelled_message_length() {
        // A key identifier as large as the member admits, which is where the unfitted
        // sentence grew to roughly a kilobyte beyond the bound.
        let maximal = key_arn(&"a".repeat(KMS_KEY_ARN_MAX_LENGTH - key_arn("").len()));
        let rows: &[(&str, &str, u16, Option<String>)] = &[
            (
                "a key the dependency does not hold",
                "NotFoundException",
                400,
                Some(format!(
                    "Key '{}' does not exist",
                    key_arn("12345678-1234-1234-1234-123456789012")
                )),
            ),
            (
                "a key identifier at the modelled maximum",
                "NotFoundException",
                400,
                Some(format!("Invalid keyId '{maximal}'")),
            ),
            (
                "a sentence short enough to relay whole",
                "NotFoundException",
                400,
                Some("Key is pending deletion".to_string()),
            ),
            (
                "an identifier that is no key ARN",
                "InvalidArnException",
                400,
                Some(format!("Invalid arn {}", key_arn("not-a-key-id"))),
            ),
            (
                "a sentence carrying multi-byte characters",
                "InvalidArnException",
                400,
                Some(format!("Invalid keyId '{}'", "キー".repeat(60))),
            ),
            (
                "a fault on the dependency's side",
                "KMSInternalException",
                500,
                Some("An internal error occurred while processing the request".to_string()),
            ),
            (
                "an answer that stated no sentence",
                "DependencyTimeoutException",
                500,
                None,
            ),
        ];

        for (case, code, status, said) in rows {
            let message = relayed_message(code, *status, ANSWER_ID, said.as_deref());
            let opening = opening(code);
            let clause = clause(code, *status, ANSWER_ID);

            assert!(
                message.chars().count() <= ERROR_MESSAGE_MAX_LENGTH,
                "case {case:?}: expected a Message of at most {ERROR_MESSAGE_MAX_LENGTH} \
                 characters, got {} in {message:?}",
                message.chars().count()
            );
            assert!(
                message.starts_with(&opening),
                "case {case:?}: expected the message to open {opening:?}, got {message:?}"
            );
            assert!(
                message.ends_with(&clause),
                "case {case:?}: expected the message to close {clause:?}, got {message:?}"
            );

            let Some(said) = said else {
                assert_eq!(
                    message,
                    format!("{opening}{clause}"),
                    "case {case:?}: an answer with no sentence is relayed as its class and \
                     its clause alone, got {message:?}"
                );
                continue;
            };

            // What the message states of the dependency's own sentence: the whole sentence
            // when it fits, else a prefix of it marked with the size of the whole.
            let stated = message
                .strip_prefix(&opening)
                .and_then(|rest| rest.strip_suffix(&clause))
                .and_then(|rest| rest.strip_suffix(' '))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected opening, sentence and clause, got {message:?}")
                });
            let budget = ERROR_MESSAGE_MAX_LENGTH - opening.len() - clause.len() - 1;
            if said.len() <= budget {
                assert_eq!(
                    stated,
                    said.as_str(),
                    "case {case:?}: a sentence the bound leaves room for is relayed whole, \
                     got {stated:?}"
                );
                continue;
            }
            let marker = format!("... [{} bytes]", said.len());
            let kept = stated.strip_suffix(&marker).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a held sentence naming {marker:?}, got {stated:?}"
                )
            });
            assert!(
                said.starts_with(kept),
                "case {case:?}: what is stated must be a prefix of the relayed sentence \
                 {said:?}, got {kept:?}"
            );
            assert!(
                stated.len() <= budget,
                "case {case:?}: expected the relayed sentence held to {budget} bytes, got {} \
                 in {stated:?}",
                stated.len()
            );
        }
    }
}
