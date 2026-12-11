// SPDX-License-Identifier: CC0-1.0

//! Whether a published product entitles the buyer a metering call names, and what a buyer
//! it does not entitle is told.
//!
//! One decision, reached from the same product lookup by both operations that refuse with
//! `CustomerNotEntitledException` — `MeterUsage` and `RegisterUsage` — so it lives here
//! rather than in each of them: what counts as entitled and the sentence the refusal
//! carries are single-homed exactly like the neighbouring
//! [`super::invalid_product_code_message`], and neither can be changed in one handler
//! alone.
//!
//! Who is entitled is read over the WHOLE pair of members a call names its buyer by
//! ([`super::CustomerIdentity`]), because a seller's set holds its buyers in either form.

use super::{CustomerIdentity, Product};
use crate::ops::types::CustomerNotEntitledException;

impl Product {
    /// Whether this product's seller entitled the buyer a request names — true when ANY
    /// form the request names its buyer by is a form the published set holds.
    #[must_use]
    pub fn entitles(&self, customer: CustomerIdentity<'_>) -> bool {
        customer.in_set(&self.entitled_customers)
    }

    /// The refusal this product owes a caller it does not entitle, and `None` for a caller
    /// it does: the one place the `CustomerNotEntitledException` of this service is decided
    /// and worded.
    ///
    /// `CustomerNotEntitledException` is "thrown when the customer does not have a valid
    /// subscription for the product", so the sentence names the two things that decided it:
    /// the buyer, as the request named it, and the product code the request carried.
    #[must_use]
    pub fn entitlement_refusal(
        &self,
        customer: CustomerIdentity<'_>,
        product_code: &str,
    ) -> Option<CustomerNotEntitledException> {
        if self.entitles(customer) {
            return None;
        }
        Some(CustomerNotEntitledException {
            message: Some(not_entitled_message(
                customer.key_form().unwrap_or_default(),
                product_code,
            )),
        })
    }
}

/// What a caller the named product does not entitle is told.
///
/// The one wording for the whole service, so the operations that resolve a product code
/// cannot word their `CustomerNotEntitledException` differently: the buyer, the product it
/// is not subscribed to, and the verdict.
#[must_use]
pub fn not_entitled_message(customer: &str, product_code: &str) -> String {
    format!("Customer {customer} does not have a valid subscription for product {product_code}")
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    use bytes::Bytes;
    use serde_json::{json, Value};
    use smithy_server_runtime::MultiServiceRouter;

    use super::{CustomerIdentity, Product};
    use crate::state::{
        ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState as MeteringState, PublicKeyEntry,
    };

    /// A buyer named by `CustomerIdentifier` (the legacy form).
    const BUYER_BY_IDENTIFIER: &str = "Lp8TgKBdc2w";
    /// A buyer named by `CustomerAWSAccountId` (digits only, as the member's `^[0-9]+$`
    /// pattern requires).
    const BUYER_BY_ACCOUNT: &str = "315241236658";

    /// The dimension every product in this module's store is published with.
    const DIMENSION: &str = "Users";
    /// The public-key version every product in this module's store is published with, so
    /// `RegisterUsage` reaches the entitlement decision rather than stopping before it.
    const KEY_VERSION: i32 = 1;

    /// The account the caller's credentials belong to: the buyer `MeterUsage` and
    /// `RegisterUsage` meter against.
    fn caller_account() -> String {
        ::engine::emulator_account_id().to_string()
    }

    /// One published product, and whether its seller entitled the caller.
    struct Row {
        case: &'static str,
        product_code: &'static str,
        /// The buyers the seller published the product for.
        entitled: &'static [&'static str],
        /// Whether those buyers include the caller.
        entitles_caller: bool,
    }

    /// The products both operations are driven against. The rows differ along what the
    /// entitlement rule generalises over: the product code, and whether the published set
    /// holds the caller, nobody at all, or only other buyers.
    fn rows() -> Vec<Row> {
        vec![
            Row {
                case: "a product published for this caller",
                product_code: "7xkh1qv0ab2cd3ef4gh5ij6kl",
                entitled: &[],
                entitles_caller: true,
            },
            Row {
                case: "a product published for nobody",
                product_code: "zz9plural-z-alpha",
                entitled: &[],
                entitles_caller: false,
            },
            Row {
                case: "a product published for other buyers only",
                product_code: "prod-2wk6r4xq7mlfe",
                entitled: &[BUYER_BY_IDENTIFIER, BUYER_BY_ACCOUNT],
                entitles_caller: false,
            },
        ]
    }

    /// A router serving this one service over an engine holding the rows' products.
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
            for row in rows() {
                let mut entitled_customers: BTreeSet<String> =
                    row.entitled.iter().map(|b| (*b).to_string()).collect();
                if row.entitles_caller {
                    entitled_customers.insert(caller_account());
                }
                state.products.insert(
                    row.product_code.to_string(),
                    Product {
                        dimensions: [DIMENSION.to_string()].into_iter().collect(),
                        entitled_customers,
                        public_key_versions: public_key_versions.clone(),
                    },
                );
            }
        }

        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(engine));
        router
    }

    /// Call one operation over the wire, signed as software running on a supported compute
    /// platform (the temporary credential both operations require presents a security
    /// token beside the key id).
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
            .header("x-amz-target", format!("AWSMPMeteringService.{operation}"))
            .header(
                "x-amz-security-token",
                "IQoJb3JpZ2luX2VjEXAMPLEPLATFORMROLESESSION",
            )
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

    /// Now, as whole epoch seconds — the units an awsJson timestamp goes on the wire in.
    fn now_secs() -> i64 {
        crate::state::now_epoch_secs()
    }

    /// Both operations that take this decision read it from the SAME product record and
    /// refuse a buyer the seller did not entitle with the same code and the same sentence.
    #[tokio::test]
    async fn both_metering_operations_refuse_an_unentitled_buyer_alike() {
        let router = seeded();

        for row in rows() {
            let case = row.case;
            let meter = json!({
                "ProductCode": row.product_code,
                "UsageDimension": DIMENSION,
                "UsageQuantity": 7,
                "Timestamp": now_secs(),
            });
            let register = json!({
                "ProductCode": row.product_code,
                "PublicKeyVersion": KEY_VERSION,
                "Nonce": case,
            });

            let (meter_status, meter_body) = call(&router, "MeterUsage", &meter).await;
            let (register_status, register_body) = call(&router, "RegisterUsage", &register).await;

            if row.entitles_caller {
                assert_eq!(
                    meter_status, 200,
                    "case {case:?}: expected MeterUsage to meter for an entitled buyer, got {meter_status}: {meter_body}"
                );
                assert!(
                    meter_body.get("MeteringRecordId").and_then(Value::as_str).is_some_and(|id| !id.is_empty()),
                    "case {case:?}: expected a MeteringRecordId, got {meter_body}"
                );
                assert_eq!(
                    register_status, 200,
                    "case {case:?}: expected RegisterUsage to register an entitled buyer, got {register_status}: {register_body}"
                );
                assert!(
                    register_body.get("Signature").and_then(Value::as_str).is_some_and(|signature| !signature.is_empty()),
                    "case {case:?}: expected a Signature, got {register_body}"
                );
                continue;
            }

            // The sentence a caller the product does not entitle is told, with the buyer and
            // the product code taken from the request and the store.
            let expected = format!(
                "Customer {} does not have a valid subscription for product {}",
                caller_account(),
                row.product_code
            );
            for (operation, status, body) in [
                ("MeterUsage", meter_status, &meter_body),
                ("RegisterUsage", register_status, &register_body),
            ] {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400 from {operation}, got {status}: {body}"
                );
                let code = body
                    .get("__type")
                    .and_then(Value::as_str)
                    .unwrap_or("<no __type>");
                assert!(
                    code.contains("CustomerNotEntitledException"),
                    "case {case:?}: expected CustomerNotEntitledException from {operation}, got {code}"
                );
                let message = body
                    .get("message")
                    .or_else(|| body.get("Message"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected {operation} to refuse with {expected:?}, got {message:?}"
                );
            }
        }
    }

    /// The predicate behind that refusal, over the forms a call names its buyer by: a
    /// seller's set holds its buyers in either form, so either form names the buyer.
    #[test]
    fn a_product_entitles_a_buyer_named_in_either_form() {
        let product = Product {
            dimensions: [DIMENSION.to_string()].into_iter().collect(),
            entitled_customers: [BUYER_BY_IDENTIFIER.to_string(), BUYER_BY_ACCOUNT.to_string()]
                .into_iter()
                .collect(),
            public_key_versions: BTreeMap::new(),
        };

        // The rows differ along which form the call named its buyer by.
        let rows: &[(&str, Option<&str>, Option<&str>, bool)] = &[
            (
                "the legacy identifier alone",
                Some(BUYER_BY_IDENTIFIER),
                None,
                true,
            ),
            ("the account id alone", None, Some(BUYER_BY_ACCOUNT), true),
            (
                "both forms of the same buyer",
                Some(BUYER_BY_IDENTIFIER),
                Some(BUYER_BY_ACCOUNT),
                true,
            ),
            (
                "one entitled form beside an unpublished one",
                Some("Qb2rXy9"),
                Some(BUYER_BY_ACCOUNT),
                true,
            ),
            (
                "neither form published",
                Some("Qb2rXy9"),
                Some("991112223334"),
                false,
            ),
            ("no buyer named at all", None, None, false),
        ];

        for (case, identifier, account_id, entitled) in rows {
            let customer = CustomerIdentity::new(*identifier, *account_id);
            assert_eq!(
                product.entitles(customer),
                *entitled,
                "case {case:?}: expected entitles == {entitled}, got {:?} for {customer:?}",
                product.entitles(customer)
            );
            let refusal = product.entitlement_refusal(customer, "7xkh1qv0ab2cd3ef4gh5ij6kl");
            assert_eq!(
                refusal.is_none(),
                *entitled,
                "case {case:?}: a refusal is owed exactly to a buyer the product does not entitle, got {refusal:?}"
            );
            if let Some(refusal) = refusal {
                // The sentence names the buyer the call named and the product code it
                // carried; the key form is the buyer as the ledger holds it.
                let expected = format!(
                    "Customer {} does not have a valid subscription for product {}",
                    customer.key_form().unwrap_or_default(),
                    "7xkh1qv0ab2cd3ef4gh5ij6kl"
                );
                assert_eq!(
                    refusal.message.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?}: expected the refusal to carry {expected:?}, got {refusal:?}"
                );
            }
        }
    }
}
