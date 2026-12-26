// SPDX-License-Identifier: CC0-1.0

//! What the `ProductCode` of a request is held to, and what answers a code that names no
//! published product.
//!
//! Every operation that meters usage takes the product code as the member that NAMES the
//! product the usage is reported for, and the shape the model ships states the whole of that
//! member's form (`smithy_query(query="shape", shape="ProductCode")`: `@length(0..255)` and
//! `^[-a-zA-Z0-9/=:_.@]*$`, a floor of NO characters and a pattern the empty string matches).
//! Both bounds are enforced by the framework's own validating walk against the model before a
//! handler runs, so this service adds nothing of its own for the member: a value the model
//! admits is carried into the judgements the operation documents rather than refused for its
//! length.
//!
//! So a request naming no product at all — a member submitted with no characters, and for
//! `BatchMeterUsage` a member left out, which carries the `""` the model defaults it to — is
//! answered by those judgements in their own order:
//!
//! * where the caller is metering from, for the two operations a platform binds
//!   ([`super::caller_platform`]): `RegisterUsage` answers `PlatformNotSupportedException` and
//!   `MeterUsage` answers `AccessDeniedException` to a caller that did not sign with the
//!   compute platform's own role, whatever the request names;
//! * then what the seller's catalog holds for the code
//!   ([`crate::state::ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState::published_product`]),
//!   which holds no product under a code of no characters and refuses it with
//!   `InvalidProductCodeException` like any other code it does not hold.
//!
//! `BatchMeterUsage` is the one operation whose product may be named another way: "the
//! `LicenseArn` in each `UsageRecord` identifies both the product and the specific agreement"
//! (`BatchMeterUsageRequest$ProductCode`), so a batch whose records carry licences names its
//! product through them and this member names nothing it is held to.
//!
//! A member the model DOES constrain further keeps that constraint, enforced by the same walk
//! (`MeterUsageRequest$UsageDimension` and `ResolveCustomerRequest$RegistrationToken`, whose
//! shapes state a floor of 1 and a `+` pattern), so this service adds nothing for them either.

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    use bytes::Bytes;
    use serde_json::{json, Value};
    use smithy_server_runtime::MultiServiceRouter;

    use crate::service::caller_platform::{
        METER_USAGE_UNSUPPORTED_CALLER_MESSAGE, REGISTER_USAGE_UNSUPPORTED_PLATFORM_MESSAGE,
    };
    use crate::state::{
        invalid_product_code_message, ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState as MeteringState,
        Product, PublicKeyEntry,
    };

    /// The member the judgements this module states are taken over, as the API names that
    /// parameter: one name for all three operations, because it is the same member of the same
    /// shape wherever it is carried. Nothing of this service refuses a request AT this member,
    /// so the name is read only here — by the assertion that a batch on the licence style is
    /// never answered with a clause about it.
    const PRODUCT_CODE_PARAMETER: &str = "productCode";

    /// The dimension the published product of this module's store accepts.
    const DIMENSION: &str = "Users";
    /// The public-key version that product is published with, so `RegisterUsage` gets past
    /// the catalog for it.
    const KEY_VERSION: i32 = 1;
    /// The one code this store's seller published.
    const PUBLISHED_PRODUCT: &str = "7xkh1qv0ab2cd3ef4gh5ij6kl";
    /// The security token a caller signing with the compute platform's own role presents.
    const PLATFORM_SECURITY_TOKEN: &str = "IQoJb3JpZ2luX2VjEXAMPLEPLATFORMROLESESSION";

    /// The account the caller's credentials belong to: the buyer every row meters for.
    fn caller_account() -> String {
        ::engine::emulator_account_id().to_string()
    }

    /// One form of the `ProductCode` a request submits.
    struct Row {
        case: &'static str,
        product_code: String,
        /// Whether the catalog holds the submitted code.
        published: bool,
    }

    /// The forms the member is submitted in. The rows differ along what the reading of the
    /// member generalises over: the LENGTH of the value against the bounds the API publishes
    /// (the floor of NO characters, one character, the usual 25-character code, and a value at
    /// the maximum of 255), the characters it spells from the set the
    /// `^[-a-zA-Z0-9/=:_.@]*$` pattern admits, and whether the catalog holds it. Both bounds
    /// and the pattern from `smithy_query(query="shape", shape="ProductCode")`.
    fn rows() -> Vec<Row> {
        vec![
            Row {
                // The floor the model publishes: a value of no characters is inside the
                // shape's `@length(0..255)` and matches its pattern, so it is judged like
                // every other code rather than refused for its length.
                case: "a code of no characters at all",
                product_code: String::new(),
                published: false,
            },
            Row {
                case: "a code of one character",
                product_code: "a".to_string(),
                published: false,
            },
            Row {
                case: "the code the seller published",
                product_code: PUBLISHED_PRODUCT.to_string(),
                published: true,
            },
            Row {
                case: "a code nobody published",
                product_code: "2wk6r4xq7mlfeab3cd4ef5gh6".to_string(),
                published: false,
            },
            Row {
                case: "the published code in another case",
                product_code: PUBLISHED_PRODUCT.to_uppercase(),
                published: false,
            },
            Row {
                case: "a code spelling every punctuation the pattern allows",
                product_code: "-prod/code=1:2_3.4@5".to_string(),
                published: false,
            },
            Row {
                case: "a code at the modelled maximum length",
                product_code: "z".repeat(255),
                published: false,
            },
        ]
    }

    /// A router serving this one service over an engine holding the published product.
    fn seeded() -> MultiServiceRouter {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        {
            let state = engine.state::<MeteringState>();
            let mut state = state.lock();
            let mut public_key_versions = BTreeMap::new();
            public_key_versions.insert(
                KEY_VERSION,
                PublicKeyEntry {
                    rotation_timestamp: SystemTime::now() + Duration::from_secs(90 * 24 * 3600),
                },
            );
            state.products.insert(
                PUBLISHED_PRODUCT.to_string(),
                Product {
                    dimensions: [DIMENSION.to_string()].into_iter().collect(),
                    entitled_customers: [caller_account()].into_iter().collect(),
                    public_key_versions,
                },
            );
        }

        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(engine));
        router
    }

    /// Call one operation over the wire, presenting a security token (the presentation of a
    /// temporary, platform-role credential) only when `security_token` is given.
    async fn call_presenting(
        router: &MultiServiceRouter,
        operation: &str,
        body: &Value,
        security_token: Option<&str>,
    ) -> (u16, Value) {
        let mut request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20250818/us-east-1/aws-marketplace/aws4_request, \
                 SignedHeaders=host;x-amz-date;x-amz-target, Signature=0000",
            )
            .header("host", "metering.marketplace.us-east-1.amazonaws.com")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AWSMPMeteringService.{operation}"));
        if let Some(token) = security_token {
            request = request.header("x-amz-security-token", token);
        }
        let request = request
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

    /// The error code of a refusal, as the awsJson error channel spells it.
    fn error_code(body: &Value) -> &str {
        body.get("__type")
            .and_then(Value::as_str)
            .unwrap_or("<no __type>")
    }

    /// The sentence a refusal carries, in either member one travels in.
    fn error_message(body: &Value) -> &str {
        body.get("message")
            .or_else(|| body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// How an operation refuses a caller that did not sign with the compute platform's own
    /// role, or `None` for one served to any authenticated caller.
    fn unsupported_caller(operation: &str) -> Option<(&'static str, &'static str)> {
        match operation {
            "MeterUsage" => Some((
                "AccessDeniedException",
                METER_USAGE_UNSUPPORTED_CALLER_MESSAGE,
            )),
            "RegisterUsage" => Some((
                "PlatformNotSupportedException",
                REGISTER_USAGE_UNSUPPORTED_PLATFORM_MESSAGE,
            )),
            _ => None,
        }
    }

    /// No operation refuses a `ProductCode` the MODEL admits for the value it carries — the
    /// empty one included: every such form of the member is carried into the judgements the
    /// operation documents — where the caller is metering from, and then what the seller's
    /// catalog holds for the code — so the answer turns on those and never on a requirement
    /// the shape does not declare.
    ///
    /// The rows differ along the form of the submitted member; the columns along the two
    /// judgements that follow it — the credential the call presents, and what the catalog
    /// holds for the code.
    #[tokio::test]
    async fn a_product_code_the_model_admits_is_judged_by_the_platform_and_the_catalog() {
        let router = seeded();
        // Inside every operation's reported-usage window, in the units an awsJson timestamp
        // travels in.
        let timestamp = crate::state::now_epoch_secs() - 60;

        for row in rows() {
            let code = row.product_code.as_str();
            for presenting_a_token in [true, false] {
                let signed = if presenting_a_token {
                    "by the platform's own role"
                } else {
                    "with a long-term access key"
                };
                // A fresh `Nonce` per call, so every `RegisterUsage` row below is the
                // INITIAL call for its own running software instance.
                let nonce = format!("{}-{signed}", row.case);
                let requests: [(&str, Value); 3] = [
                    (
                        "MeterUsage",
                        json!({
                            "ProductCode": code,
                            "UsageDimension": DIMENSION,
                            "UsageQuantity": 3,
                            "Timestamp": timestamp,
                        }),
                    ),
                    (
                        "RegisterUsage",
                        json!({
                            "ProductCode": code,
                            "PublicKeyVersion": KEY_VERSION,
                            "Nonce": nonce,
                        }),
                    ),
                    (
                        "BatchMeterUsage",
                        json!({
                            "ProductCode": code,
                            "UsageRecords": [{
                                "Timestamp": timestamp,
                                "CustomerAWSAccountId": caller_account(),
                                "Dimension": DIMENSION,
                                "Quantity": 3,
                            }],
                        }),
                    ),
                ];

                for (operation, body) in &requests {
                    let case = format!("{} to {operation} signed {signed}", row.case);
                    let (status, answered) =
                        call_presenting(&router, operation, body, presenting_a_token.then_some(PLATFORM_SECURITY_TOKEN))
                            .await;

                    // Where the caller is metering from is what the operations requiring a
                    // platform answer first; every request that gets past it is answered by
                    // what the catalog holds for the code it named, whatever that code's
                    // length.
                    let expected = if let (false, Some((code_name, message))) =
                        (presenting_a_token, unsupported_caller(operation))
                    {
                        Some((code_name, message.to_string()))
                    } else if row.published {
                        None
                    } else {
                        Some((
                            "InvalidProductCodeException",
                            invalid_product_code_message(code),
                        ))
                    };

                    let Some((expected_code, expected_message)) = expected else {
                        assert_eq!(
                            status, 200,
                            "case {case:?}: expected the published code to be served, got {status}: {answered}"
                        );
                        continue;
                    };
                    assert_eq!(
                        status, 400,
                        "case {case:?}: expected HTTP 400, got {status}: {answered}"
                    );
                    assert!(
                        error_code(&answered).contains(expected_code),
                        "case {case:?}: expected {expected_code}, got {}",
                        error_code(&answered)
                    );
                    assert_eq!(
                        error_message(&answered),
                        expected_message,
                        "case {case:?}: expected {expected_message:?}, got {:?}",
                        error_message(&answered)
                    );
                    // The clause of a constraint the model does not declare is what no answer
                    // here may be: a member inside its shape's bounds is never refused for
                    // its length or its spelling.
                    assert!(
                        !error_message(&answered).contains("failed to satisfy constraint"),
                        "case {case:?}: expected no boundary constraint clause, got {:?}",
                        error_message(&answered)
                    );
                }
            }
        }
    }

    /// The one member that may be LEFT OUT carries the `""` the model defaults it to, so a
    /// batch naming neither a code nor a licence is answered by the catalog over that default
    /// — the same answer as the batch that submitted the member empty, and never a clause
    /// about an absent member.
    ///
    /// `BatchMeterUsageRequest$ProductCode` is the member in question: `@default("")` with
    /// `@addedDefault`, where `MeterUsage` and `RegisterUsage` declare theirs `@required`
    /// (`smithy_query(query="operation", operation="BatchMeterUsage")`).
    #[tokio::test]
    async fn a_batch_that_left_the_member_out_is_answered_over_the_default_it_carries() {
        let router = seeded();
        let timestamp = crate::state::now_epoch_secs() - 60;
        let record = json!({
            "Timestamp": timestamp,
            "CustomerAWSAccountId": caller_account(),
            "Dimension": DIMENSION,
            "Quantity": 3,
        });
        // (case, the request)
        let rows: [(&str, Value); 2] = [
            (
                "a batch that left the member out",
                json!({ "UsageRecords": [record.clone()] }),
            ),
            (
                "a batch that submitted the member empty",
                json!({ "ProductCode": "", "UsageRecords": [record] }),
            ),
        ];

        for (case, body) in rows {
            let (status, answered) =
                call_presenting(&router, "BatchMeterUsage", &body, Some(PLATFORM_SECURITY_TOKEN))
                    .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status}: {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "InvalidProductCodeException",
                "case {case:?}: expected InvalidProductCodeException, got {}",
                error_code(&answered)
            );
            let expected = invalid_product_code_message("");
            assert_eq!(
                error_message(&answered),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                error_message(&answered)
            );
            assert!(
                !error_message(&answered).contains("failed to satisfy constraint"),
                "case {case:?}: expected no boundary constraint clause, got {:?}",
                error_message(&answered)
            );
        }
    }

    /// The batch whose records name their product by LICENCE is the one request this member is
    /// not the naming one for: "the `LicenseArn` in each `UsageRecord` identifies both the
    /// product and the specific agreement", so such a batch carries no `ProductCode` and is
    /// answered by what this store holds for the licences — never by a clause about the member.
    #[tokio::test]
    async fn a_batch_naming_its_product_by_licence_is_answered_by_the_licences() {
        let router = seeded();
        let timestamp = crate::state::now_epoch_secs() - 60;
        let body = json!({
            "UsageRecords": [{
                "Timestamp": timestamp,
                "CustomerAWSAccountId": caller_account(),
                "Dimension": DIMENSION,
                "Quantity": 3,
                // A well-formed `LicenseArn` this store holds no licence for, so the answer is
                // the licence resolution's and the request never reaches the catalog.
                "LicenseArn":
                    "arn:aws:license-manager::315241236658:license:l-deadbeefdeadbeefdeadbeefdeadbeef",
            }],
        });

        let (status, answered) =
            call_presenting(&router, "BatchMeterUsage", &body, Some(PLATFORM_SECURITY_TOKEN)).await;
        assert_eq!(
            status, 400,
            "expected HTTP 400 for a batch naming a licence nobody granted, got {status}: \
             {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "InvalidLicenseException",
            "expected the licence resolution's refusal, got {}",
            error_code(&answered)
        );
        assert!(
            !error_message(&answered).contains(PRODUCT_CODE_PARAMETER),
            "expected no clause about the product code member, got {:?}",
            error_message(&answered)
        );
    }
}
