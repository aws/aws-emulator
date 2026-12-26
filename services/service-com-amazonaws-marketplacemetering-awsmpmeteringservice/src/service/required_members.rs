// SPDX-License-Identifier: CC0-1.0

//! What a `@required` member of this service is held to: the constraints its shape declares,
//! and nothing beside them.
//!
//! Every member this service's operations declare `@required` is enforced by the framework's
//! own validating walk against the model, before any handler of this crate runs: a request
//! that leaves such a member out is refused with the shared `ValidationException` envelope and
//! the clause that names the member and the requirement it broke (`Member must not be null`),
//! inflected and prefixed by the framework exactly as every other boundary clause of this
//! service is ([`crate::service::stated_refusal`] states only how two of that clause's slots
//! are RENDERED, never which requirements there are).
//!
//! So this service adds no requirement of its own for any of them. In particular the member
//! every metering operation names its product by is held to its shape alone, which admits a
//! value of no characters: what answers a request naming no product is stated beside the
//! member it is about ([`super::product_code`]), and it is never a clause about the member's
//! length.
//!
//! So this module carries this statement and the tests that hold the service to it, and no
//! enforcement code: there is none to carry. A requirement this service added of its own would
//! be a requirement the model does not declare.

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bytes::Bytes;
    use serde_json::{json, Value};
    use smithy_server_runtime::MultiServiceRouter;

    /// A router serving this one service over an empty store: an absent `@required` member is
    /// answered before any handler reads the store, so nothing needs to be in it.
    fn mounted() -> MultiServiceRouter {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(engine));
        router
    }

    /// Call one operation over the wire, signed as software running on a supported compute
    /// platform so the two operations a platform binds reach the walk's verdict rather than
    /// their own.
    async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20250818/us-east-1/aws-marketplace/aws4_request, \
                 SignedHeaders=host;x-amz-date;x-amz-target, Signature=0000",
            )
            .header("host", "metering.marketplace.us-east-1.amazonaws.com")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-security-token", "IQoJb3JpZ2luX2VjEXAMPLEPLATFORMROLESESSION")
            .header("x-amz-target", format!("AWSMPMeteringService.{operation}"))
            .body(Bytes::from(
                ::serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");

        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                panic!(
                    "{operation} answered a body that is not JSON ({e}): {}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        (status, parsed)
    }

    /// The sentence a refusal carries, in either member one travels in.
    fn error_message(body: &Value) -> &str {
        body.get("message")
            .or_else(|| body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// A request that leaves a `@required` member out is refused by the framework's walk
    /// against the model, naming that member and the one requirement it broke — whichever
    /// operation declared it, and whatever else the request carries.
    ///
    /// The rows span every member this service's operations declare `@required`
    /// (`smithy_query(query="operation", operation="RegisterUsage,MeterUsage,BatchMeterUsage")`
    /// and `ResolveCustomer`), each left out of an otherwise complete body, so each row states
    /// exactly one clause.
    #[tokio::test]
    async fn a_required_member_left_out_is_refused_by_the_walk_that_enforces_the_model() {
        let router = mounted();
        let now = crate::state::now_epoch_secs();

        // (the operation, the member the body omits, the body without it)
        let rows: &[(&str, &str, Value)] = &[
            (
                "RegisterUsage",
                "productCode",
                json!({"PublicKeyVersion": 1}),
            ),
            (
                "RegisterUsage",
                "publicKeyVersion",
                json!({"ProductCode": "7xkh1qv0ab2cd3ef4gh5ij6kl"}),
            ),
            (
                "MeterUsage",
                "productCode",
                json!({"UsageDimension": "Users", "UsageQuantity": 1, "Timestamp": now - 60}),
            ),
            (
                "MeterUsage",
                "usageDimension",
                json!({"ProductCode": "7xkh1qv0ab2cd3ef4gh5ij6kl", "UsageQuantity": 1,
                       "Timestamp": now - 60}),
            ),
            (
                "MeterUsage",
                "timestamp",
                json!({"ProductCode": "7xkh1qv0ab2cd3ef4gh5ij6kl", "UsageDimension": "Users",
                       "UsageQuantity": 1}),
            ),
            (
                "BatchMeterUsage",
                "usageRecords",
                json!({"ProductCode": "7xkh1qv0ab2cd3ef4gh5ij6kl"}),
            ),
            ("ResolveCustomer", "registrationToken", json!({})),
        ];

        for (operation, member, body) in rows {
            let case = format!("{operation} without its {member}");
            let (status, answered) = call(&router, operation, body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status}: {answered}"
            );
            assert!(
                answered
                    .get("__type")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .ends_with("ValidationException"),
                "case {case:?}: expected ValidationException, got {answered}"
            );
            let expected = format!(
                "1 validation error detected: Value null at '{member}' failed to satisfy \
                 constraint: Member must not be null"
            );
            assert_eq!(
                error_message(&answered),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                error_message(&answered)
            );
        }
    }
}
