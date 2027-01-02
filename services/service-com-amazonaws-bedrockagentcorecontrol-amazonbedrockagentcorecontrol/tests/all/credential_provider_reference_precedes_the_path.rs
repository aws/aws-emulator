// SPDX-License-Identifier: CC0-1.0

//! Where the payments plane resolves the resources its URI PATH addresses, relative to a
//! reference the request BODY carries.
//!
//! RULE under test: a `credentialProviderArn` a connector write carries is judged BEFORE the
//! resources that write's PATH addresses are resolved — the reference is a value of the
//! request, so an ARN naming no payment credential provider of this account's token vault is
//! the modelled `ValidationException` (HTTP 400) carrying the sentence that names that member,
//! whatever the path names. Only once every reference the body carries resolves is a
//! `paymentManagerId` (and, for the update, a `paymentConnectorId`) this account holds nothing
//! under the modelled `ResourceNotFoundException` (HTTP 404), in the sentence the payments
//! plane words that missing resource in.
//!
//! `smithy_query(query="operation",operation="CreatePaymentConnector,UpdatePaymentConnector")`:
//! both carry `paymentManagerId` as `@httpLabel @required` and both carry
//! `credentialProviderConfigurations`, whose
//! `PaymentCredentialProviderConfiguration$credentialProviderArn` is `@required`; both model
//! `ValidationException` (400) and `ResourceNotFoundException` (404).
//!
//! The rows differ along what the rule generalises over: the OPERATION (the create, which
//! addresses the manager's connector collection, and the update, which addresses one
//! connector through that manager), the connector `type` the configuration is carried for
//! (and so the union member it is carried in), which part of the ARN makes it resolve
//! nothing, and which half of the path is the gap (the manager, the connector, or neither).
//! The rows carrying a reference that DOES resolve drive the very same paths, so a row cannot
//! pass by refusing everything with one status.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every request in this suite is signed for.
const REGION: &str = "us-east-1";

/// The account id this emulator mints its ARNs under.
const ACCOUNT: &str = "000000000000";

/// How long a wait for the clock-owed `CREATING` -> `READY` transition may take before the
/// test gives up. Far longer than the span the service gives that transition, so a loaded
/// host cannot fail this suite; the wait looks for the STATUS, never for a span to pass.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often that wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// `PaymentConnectorType`'s full value list, `CoinbaseCDP | StripePrivy` (`smithy_query
/// query="shape" shape="PaymentConnectorType"`), and the
/// `CredentialsProviderConfiguration` union member each type's configuration is carried in.
const TYPE_COINBASE_CDP: &str = "CoinbaseCDP";
const TYPE_STRIPE_PRIVY: &str = "StripePrivy";
const MEMBER_COINBASE_CDP: &str = "coinbaseCDP";
const MEMBER_STRIPE_PRIVY: &str = "stripePrivy";

/// A Coinbase CDP `apiKeySecret` in the key format that vendor issues one in: the base64 of
/// an Ed25519 private key, which `CreatePaymentCredentialProvider` refuses a managed value
/// outside of.
const CDP_API_KEY_SECRET: &str =
    "YWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjZA==";

/// An IAM role ARN inside the modelled `RoleArn` pattern
/// `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/PaymentManagerRole";

/// Identifiers inside each label's own modelled pattern that nothing here ever creates:
/// `PaymentManagerId` is `^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$` (len 12..211) and
/// `PaymentConnectorId` the same with an underscore admitted in its stem.
const ABSENT_MANAGER: &str = "absentmanager-referenc01";
const ABSENT_CONNECTOR: &str = "absent_connector-referenc01";

/// How this service words a `credentialProviderArn` that references no payment credential
/// provider of the account's token vault. Entirely fixed text: the ARN is the caller's own
/// value, so nothing of it is echoed back.
const ARN_UNRESOLVED: &str =
    "credentialProviderArn does not reference an existing payment credential provider";

/// The sentence every route that resolves the PARENT manager owes for a manager this account
/// holds none under: the id under the label this surface names that parent by.
fn parent_manager_not_found(payment_manager_id: &str) -> String {
    format!("Payment manager not found: managerId={payment_manager_id}")
}

/// The sentence a WRITE of one connector owes once its manager resolves: both ids the path
/// addressed it by, under the labels this surface names them with.
fn connector_not_found_scoped(payment_connector_id: &str, payment_manager_id: &str) -> String {
    format!(
        "Payment connector not found: connectorId={payment_connector_id}, \
         managerId={payment_manager_id}"
    )
}

/// One answer: the HTTP status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The error code `restJson1` puts in `__type` / `x-amzn-errortype`.
    fn code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or("<no __type>")
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    fn text(&self, member: &str) -> String {
        self.body
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// This service and Secrets Manager over one shared engine, the shape `core/router/src/lib.rs`
/// mounts them in, so every credential provider a configuration names is one this account
/// really holds.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        Self { router }
    }

    /// One `restJson1` request of this service, signed for [`REGION`].
    async fn call(&self, method: &str, uri: &str, body: Option<&Value>) -> Answer {
        let payload = body.map_or_else(Bytes::new, |value| {
            Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
        });
        let mut request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/\
                     bedrock-agentcore/aws4_request, SignedHeaders=host, Signature=abc"
                ),
            )
            .header("host", "bedrock-agentcore-control.us-east-1.amazonaws.com");
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let request = request.body(payload).expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        Answer {
            status: response.status().as_u16(),
            body: if response.body().is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(response.body()).unwrap_or(Value::Null)
            },
        }
    }

    /// `CreatePaymentManager`: `POST /payments/managers`.
    async fn create_manager(&self, name: &str) -> String {
        let created = self
            .call(
                "POST",
                "/payments/managers",
                Some(&json!({"name": name, "authorizerType": "AWS_IAM", "roleArn": ROLE_ARN})),
            )
            .await;
        assert_eq!(
            created.status, 202,
            "setup: the payment manager {name:?} must be created, got {} ({})",
            created.status, created.body
        );
        created.text("paymentManagerId")
    }

    /// `CreatePaymentCredentialProvider` for `vendor`, and the ARN the created provider
    /// reports — the only place a resolvable `credentialProviderArn` comes from.
    async fn create_credential_provider(&self, name: &str, vendor: &str) -> String {
        let configuration = if vendor == TYPE_COINBASE_CDP {
            json!({"coinbaseCdpConfiguration": {
                "apiKeyId": format!("{name}-api-key"),
                "apiKeySecret": CDP_API_KEY_SECRET,
                "walletSecret": "d2FsbGV0LXNlY3JldA==",
            }})
        } else {
            json!({"stripePrivyConfiguration": {
                "appId": format!("{name}-app"),
                "authorizationId": format!("{name}-authorization"),
                "appSecret": "cHJpdnktYXBwLXNlY3JldA==",
                "authorizationPrivateKey":
                    crate::payment_credential_key_material::PRIVY_AUTHORIZATION_PRIVATE_KEY_PREFIXED
                        .as_str(),
            }})
        };
        let created = self
            .call(
                "POST",
                "/identities/CreatePaymentCredentialProvider",
                Some(&json!({
                    "name": name,
                    "credentialProviderVendor": vendor,
                    "providerConfigurationInput": configuration,
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "setup: the {vendor} credential provider {name:?} must be created, got {} ({})",
            created.status, created.body
        );
        created.text("credentialProviderArn")
    }

    /// `CreatePaymentConnector`: `POST /payments/managers/{paymentManagerId}/connectors`.
    async fn create_connector(&self, payment_manager_id: &str, body: &Value) -> Answer {
        self.call(
            "POST",
            &format!("/payments/managers/{payment_manager_id}/connectors"),
            Some(body),
        )
        .await
    }

    /// `UpdatePaymentConnector`: `PATCH
    /// /payments/managers/{paymentManagerId}/connectors/{paymentConnectorId}`.
    async fn update_connector(
        &self,
        payment_manager_id: &str,
        payment_connector_id: &str,
        body: &Value,
    ) -> Answer {
        self.call(
            "PATCH",
            &format!("/payments/managers/{payment_manager_id}/connectors/{payment_connector_id}"),
            Some(body),
        )
        .await
    }

    /// `GetPaymentConnector`: `GET
    /// /payments/managers/{paymentManagerId}/connectors/{paymentConnectorId}`.
    async fn get_connector(&self, payment_manager_id: &str, payment_connector_id: &str) -> Answer {
        self.call(
            "GET",
            &format!("/payments/managers/{payment_manager_id}/connectors/{payment_connector_id}"),
            None,
        )
        .await
    }

    /// Create one connector and read it again until it has settled, so an update addressed to
    /// it is not refused for colliding with its own create. The transition is owed by the
    /// clock, so this waits for the CONDITION rather than for a span.
    async fn settled_connector(
        &self,
        payment_manager_id: &str,
        name: &str,
        connector_type: &str,
        member: &str,
        credential_provider_arn: &str,
    ) -> String {
        let created = self
            .create_connector(
                payment_manager_id,
                &json!({
                    "name": name,
                    "type": connector_type,
                    "provisionMode": "MANUAL",
                    "credentialProviderConfigurations":
                        configuration(member, credential_provider_arn),
                }),
            )
            .await;
        assert_eq!(
            created.status, 202,
            "setup: the connector {name:?} must be created, got {} ({})",
            created.status, created.body
        );
        let payment_connector_id = created.text("paymentConnectorId");
        let deadline = tokio::time::Instant::now() + SETTLE_DEADLINE;
        loop {
            let read = self
                .get_connector(payment_manager_id, &payment_connector_id)
                .await;
            if read.text("status") == "READY" {
                return payment_connector_id;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "setup: the connector {name:?} never settled, last answer {} ({})",
                read.status,
                read.body
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// One configuration of the `CredentialsProviderConfigurations` list: the union member the
/// vendor's configuration is carried in, holding the ARN of a credential provider.
fn configuration(member: &str, credential_provider_arn: &str) -> Value {
    json!([{ member: {"credentialProviderArn": credential_provider_arn} }])
}

/// Which vendor a row configures, and the union member its configuration is carried in.
struct Vendor {
    connector_type: &'static str,
    member: &'static str,
}

/// Both vendors `PaymentConnectorType` declares.
const VENDORS: [Vendor; 2] = [
    Vendor {
        connector_type: TYPE_COINBASE_CDP,
        member: MEMBER_COINBASE_CDP,
    },
    Vendor {
        connector_type: TYPE_STRIPE_PRIVY,
        member: MEMBER_STRIPE_PRIVY,
    },
];

/// RULE: a `credentialProviderArn` that resolves nothing is the modelled 400 naming that
/// member whatever the path addresses; only a body whose every reference resolves leaves the
/// path's own 404 to answer — the manager on both operations, and the connector on the update
/// once its manager is there.
#[tokio::test]
async fn the_bodys_reference_is_judged_before_the_path_resolves() {
    let emulator = Emulator::new();
    let manager_id = emulator.create_manager("referenceorder").await;
    let coinbase_arn = emulator
        .create_credential_provider("reference-coinbase", TYPE_COINBASE_CDP)
        .await;

    // Every ARN below is one `PaymentCredentialProviderArn`'s own form admits and that no
    // provider of this account reports, each differing from a resolvable one in a different
    // part of the ARN — plus the one that DOES resolve, which is what leaves the path to
    // answer.
    let references: [(&str, String, bool); 5] = [
        (
            "a provider name nothing was created under",
            format!(
                "arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:token-vault/default/\
                 paymentcredentialprovider/never-created"
            ),
            false,
        ),
        (
            "the held provider's name under another token vault",
            coinbase_arn.replace("token-vault/default", "token-vault/other-vault"),
            false,
        ),
        (
            "the held provider's name under another account",
            coinbase_arn.replace(ACCOUNT, "210987654321"),
            false,
        ),
        (
            "the held provider's name in another partition",
            coinbase_arn.replace("arn:aws:", "arn:aws-us-gov:"),
            false,
        ),
        ("a reference that resolves", coinbase_arn.clone(), true),
    ];

    for (arn_case, arn, resolves) in &references {
        for vendor in &VENDORS {
            let body = json!({
                "name": "unresolvableReference",
                "type": vendor.connector_type,
                "credentialProviderConfigurations": configuration(vendor.member, arn),
            });

            // The create addresses the manager's connector collection, so the manager is
            // what a path that resolves nothing fails to address — reported only once the
            // body's own reference resolves.
            let refused = emulator.create_connector(ABSENT_MANAGER, &body).await;
            let case = format!("{arn_case}/{} (CreatePaymentConnector)", vendor.connector_type);
            let expected = if *resolves {
                (
                    404,
                    "ResourceNotFoundException".to_string(),
                    parent_manager_not_found(ABSENT_MANAGER),
                )
            } else {
                (
                    400,
                    "ValidationException".to_string(),
                    ARN_UNRESOLVED.to_string(),
                )
            };
            assert_eq!(
                (refused.status, refused.code(), refused.text("message")),
                expected,
                "case {case:?}: expected {expected:?}, got {} ({})",
                refused.status,
                refused.body
            );

            // The update addresses one connector THROUGH its manager: the manager while
            // that is the gap, and the connector once the manager is there — both behind
            // the body's reference.
            let patch = json!({
                "type": vendor.connector_type,
                "credentialProviderConfigurations": configuration(vendor.member, arn),
            });
            for (path_case, manager, connector, absent) in [
                (
                    "a manager this account does not hold",
                    ABSENT_MANAGER,
                    ABSENT_CONNECTOR,
                    parent_manager_not_found(ABSENT_MANAGER),
                ),
                (
                    "a connector this manager does not hold",
                    manager_id.as_str(),
                    ABSENT_CONNECTOR,
                    connector_not_found_scoped(ABSENT_CONNECTOR, &manager_id),
                ),
            ] {
                let refused = emulator.update_connector(manager, connector, &patch).await;
                let case = format!(
                    "{arn_case}/{}/{path_case} (UpdatePaymentConnector)",
                    vendor.connector_type
                );
                let expected = if *resolves {
                    (404, "ResourceNotFoundException".to_string(), absent)
                } else {
                    (
                        400,
                        "ValidationException".to_string(),
                        ARN_UNRESOLVED.to_string(),
                    )
                };
                assert_eq!(
                    (refused.status, refused.code(), refused.text("message")),
                    expected,
                    "case {case:?}: expected {expected:?}, got {} ({})",
                    refused.status,
                    refused.body
                );
            }
        }
    }

    // Nothing any of them wrote: the manager still takes a well-formed create.
    let created = emulator
        .create_connector(
            &manager_id,
            &json!({
                "name": "afterReferenceRefusals",
                "type": TYPE_COINBASE_CDP,
                "credentialProviderConfigurations":
                    configuration(MEMBER_COINBASE_CDP, &coinbase_arn),
            }),
        )
        .await;
    assert_eq!(
        created.status, 202,
        "a well-formed create after the refusals is served, got {} ({})",
        created.status, created.body
    );
}

/// The other half of the rule, so the rows above cannot pass by answering every request with
/// one status: on a path that addresses a resource this account holds, an unresolvable
/// `credentialProviderArn` is the modelled 400 naming that member — and a reference that
/// resolves is served.
#[tokio::test]
async fn a_path_that_resolves_leaves_the_bodys_reference_to_decide() {
    let emulator = Emulator::new();
    let manager_id = emulator.create_manager("referencecontrol").await;
    let coinbase_arn = emulator
        .create_credential_provider("control-coinbase", TYPE_COINBASE_CDP)
        .await;
    let privy_arn = emulator
        .create_credential_provider("control-privy", TYPE_STRIPE_PRIVY)
        .await;

    for vendor in &VENDORS {
        let resolvable = if vendor.connector_type == TYPE_COINBASE_CDP {
            &coinbase_arn
        } else {
            &privy_arn
        };
        // A connector of this vendor that IS there, so an update row addresses a pair that
        // resolves entirely.
        let held_connector = emulator
            .settled_connector(
                &manager_id,
                &format!("held{}", vendor.connector_type),
                vendor.connector_type,
                vendor.member,
                resolvable,
            )
            .await;

        let unresolvable = resolvable.replace("token-vault/default", "token-vault/other-vault");
        let refused = emulator
            .create_connector(
                &manager_id,
                &json!({
                    "name": "unresolvableOnAHeldManager",
                    "type": vendor.connector_type,
                    "credentialProviderConfigurations":
                        configuration(vendor.member, &unresolvable),
                }),
            )
            .await;
        assert_eq!(
            (refused.status, refused.code(), refused.text("message")),
            (
                400,
                "ValidationException".to_string(),
                ARN_UNRESOLVED.to_string()
            ),
            "case {} (CreatePaymentConnector on a held manager): expected the modelled 400 \
             naming the member, got {} ({})",
            vendor.connector_type,
            refused.status,
            refused.body
        );

        let refused = emulator
            .update_connector(
                &manager_id,
                &held_connector,
                &json!({
                    "type": vendor.connector_type,
                    "credentialProviderConfigurations":
                        configuration(vendor.member, &unresolvable),
                }),
            )
            .await;
        assert_eq!(
            (refused.status, refused.code(), refused.text("message")),
            (
                400,
                "ValidationException".to_string(),
                ARN_UNRESOLVED.to_string()
            ),
            "case {} (UpdatePaymentConnector on a held pair): expected the modelled 400 naming \
             the member, got {} ({})",
            vendor.connector_type,
            refused.status,
            refused.body
        );

        // And the same pair with a reference that resolves is served, so neither refusal
        // above is this service answering every configuration the same way.
        let served = emulator
            .update_connector(
                &manager_id,
                &held_connector,
                &json!({
                    "type": vendor.connector_type,
                    "credentialProviderConfigurations": configuration(vendor.member, resolvable),
                }),
            )
            .await;
        assert_eq!(
            served.status, 202,
            "case {} (UpdatePaymentConnector, resolvable reference): expected the change to be \
             accepted, got {} ({})",
            vendor.connector_type, served.status, served.body
        );
    }
}
