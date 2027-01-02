// SPDX-License-Identifier: CC0-1.0

//! A key identifier that names an alias bound to NO key, end to end over the wire.
//!
//! The rule under test: an identifier of the modelled `KeyArnOrKeyAliasType` that resolves
//! to an alias this account HOLDS whose binding is unset is an INVALID identifier — HTTP
//! 400 `ValidationException` whose `Message` says that alias has no `KeyArn` assigned —
//! while `ResourceNotFoundException` is reserved for an identifier that resolves to no
//! alias and no key at all. `KeyArn` is optional on `CreateAlias` and `UpdateAlias` naming
//! no key removes a binding
//! (`smithy_query(query="operation",operation="CreateAlias,UpdateAlias")`), so an alias
//! bound to nothing is a reachable configuration the caller fixes by binding it, not a
//! resource that is not there.
//!
//! The rows span what the rule generalises over: every operation whose input carries a
//! member of that type, both identifier forms the type admits (the bare `alias/<name>` and
//! the alias ARN), and alias names across the class the modelled `AliasName` admits.
//!
//! Every call goes through the real `MultiServiceRouter` (`POST /` with `X-Amz-Target:
//! PaymentCryptographyControlPlane.<Op>`, awsJson1_0) and the modelled-constraint walk,
//! through the same harness `key_lifecycle` uses, so what these tests assert is what a
//! signed SDK request observes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::key_lifecycle::{call, error_code, error_message, ok_call, router, string, REGION};

/// The canonical emulator account every ARN of this store carries.
const ACCOUNT: &str = "000000000000";

/// The sentence AWS refuses a key identifier naming a keyless alias with: fixed text
/// around the one alias the identifier named.
fn expected_message(alias_name: &str) -> String {
    format!("Alias {alias_name} does not have a KeyArn assigned to it.")
}

/// The alias ARN form of `alias_name`, the second spelling the modelled
/// `KeyArnOrKeyAliasType` admits for an alias.
fn alias_arn(alias_name: &str) -> String {
    format!("arn:aws:payment-cryptography:{REGION}:{ACCOUNT}:{alias_name}")
}

/// A `CreateKey` body for one symmetric key encryption key: a key that may wrap another
/// for export, so an export row can name a real wrapping key beside the alias under test.
fn wrapping_key_body() -> Value {
    json!({
        "KeyAttributes": {
            "KeyUsage": "TR31_K0_KEY_ENCRYPTION_KEY",
            "KeyClass": "SYMMETRIC_KEY",
            "KeyAlgorithm": "AES_128",
            "KeyModesOfUse": {"Wrap": true, "Unwrap": true},
        },
        "Exportable": true,
    })
}

/// Create one key and answer its `KeyArn`.
async fn fresh_key_arn(router: &MultiServiceRouter) -> String {
    let created = ok_call(router, "CreateKey", &wrapping_key_body()).await;
    string(
        created.get("Key").expect("CreateKey answers a Key"),
        "KeyArn",
    )
    .to_string()
}

/// Every operation whose input carries a member of the modelled `KeyArnOrKeyAliasType`,
/// with a body that is admissible but for the identifier under test.
///
/// Source: `smithy_query(query="operation",operation="DeleteKey,GetKey,StopKeyUsage,
/// StartKeyUsage,RestoreKey,AddKeyReplicationRegions,RemoveKeyReplicationRegions,
/// GetPublicKeyCertificate,GetCertificateSigningRequest,ExportKey")` — `KeyIdentifier` on
/// the first nine, `ExportKeyIdentifier` and the key material's own
/// `WrappingKeyIdentifier` on `ExportKey`. `ResourceArn` is deliberately absent: its
/// modelled pattern admits a key ARN alone, so no alias reaches those operations.
fn addressed_operations(identifier: &str, wrapping_key_arn: &str) -> Vec<(String, String, Value)> {
    vec![
        (
            "GetKey".to_string(),
            "KeyIdentifier".to_string(),
            json!({"KeyIdentifier": identifier}),
        ),
        (
            "DeleteKey".to_string(),
            "KeyIdentifier".to_string(),
            json!({"KeyIdentifier": identifier}),
        ),
        (
            "DeleteKey".to_string(),
            // The same identifier with the optional waiting period the model admits: the
            // identifier is judged whatever else the request carries.
            "KeyIdentifier with DeleteKeyInDays".to_string(),
            json!({"KeyIdentifier": identifier, "DeleteKeyInDays": 7}),
        ),
        (
            "StopKeyUsage".to_string(),
            "KeyIdentifier".to_string(),
            json!({"KeyIdentifier": identifier}),
        ),
        (
            "StartKeyUsage".to_string(),
            "KeyIdentifier".to_string(),
            json!({"KeyIdentifier": identifier}),
        ),
        (
            "RestoreKey".to_string(),
            "KeyIdentifier".to_string(),
            json!({"KeyIdentifier": identifier}),
        ),
        (
            "AddKeyReplicationRegions".to_string(),
            "KeyIdentifier".to_string(),
            json!({
                "KeyIdentifier": identifier,
                "ReplicationRegions": ["us-east-1"],
            }),
        ),
        (
            "RemoveKeyReplicationRegions".to_string(),
            "KeyIdentifier".to_string(),
            json!({
                "KeyIdentifier": identifier,
                "ReplicationRegions": ["us-east-1"],
            }),
        ),
        (
            "GetPublicKeyCertificate".to_string(),
            "KeyIdentifier".to_string(),
            json!({"KeyIdentifier": identifier}),
        ),
        (
            "GetCertificateSigningRequest".to_string(),
            "KeyIdentifier".to_string(),
            json!({
                "KeyIdentifier": identifier,
                "SigningAlgorithm": "SHA256",
                "CertificateSubject": {"CommonName": "keyless-alias"},
            }),
        ),
        (
            "ExportKey".to_string(),
            "ExportKeyIdentifier".to_string(),
            json!({
                "ExportKeyIdentifier": identifier,
                "KeyMaterial": {
                    "Tr31KeyBlock": {"WrappingKeyIdentifier": wrapping_key_arn},
                },
            }),
        ),
        (
            "ExportKey".to_string(),
            "KeyMaterial.Tr31KeyBlock.WrappingKeyIdentifier".to_string(),
            json!({
                "ExportKeyIdentifier": wrapping_key_arn,
                "KeyMaterial": {
                    "Tr31KeyBlock": {"WrappingKeyIdentifier": identifier},
                },
            }),
        ),
    ]
}

/// RULE: every operation addressed through a key identifier that names an alias this
/// account holds with no key bound is refused as an INVALID REQUEST — 400
/// `ValidationException` naming that alias as having no `KeyArn` assigned — whichever of
/// the two forms the modelled type admits the request used, and whichever member carried
/// it.
///
/// The rows span the alias-name class the modelled `AliasName` admits (its shortest name,
/// a nested one, one using every punctuation character the pattern allows, and one at the
/// 256-character maximum; source `smithy_query(query="operation",
/// operation="CreateAlias")` — `length 7..256`, `pattern ^alias/[a-zA-Z0-9/_-]+$`), both
/// identifier spellings, and every operation of [`addressed_operations`].
#[tokio::test]
async fn a_keyless_alias_is_refused_as_an_invalid_identifier_by_every_key_operation() {
    let router = router();
    let wrapping_key_arn = fresh_key_arn(&router).await;

    // Alias names across the class the model admits; none of them is bound to a key.
    let alias_names = [
        "alias/k".to_string(),
        "alias/team/payments/pin_key-1".to_string(),
        "alias/UPPER-and-lower_09".to_string(),
        format!("alias/{}", "n".repeat(250)),
    ];

    for alias_name in &alias_names {
        let created = ok_call(&router, "CreateAlias", &json!({"AliasName": alias_name})).await;
        assert!(
            created["Alias"].get("KeyArn").is_none(),
            "setup {alias_name}: the alias must be created bound to no key, got {created}"
        );

        for identifier in [alias_name.clone(), alias_arn(alias_name)] {
            for (operation, member, body) in addressed_operations(&identifier, &wrapping_key_arn) {
                let case = format!("{operation} through {member} = {identifier}");
                let (status, parsed) = call(&router, &operation, &body).await;
                assert_eq!(
                    status, 400,
                    "case {case}: expected HTTP 400, got {status} {parsed}"
                );
                assert_eq!(
                    error_code(&parsed),
                    "ValidationException",
                    "case {case}: expected ValidationException, got {parsed}"
                );
                assert_eq!(
                    error_message(&parsed),
                    expected_message(alias_name),
                    "case {case}: expected the unbound-alias sentence, got {parsed}"
                );
            }
        }
    }
}

/// RULE (the other side of it): an identifier that resolves to NO alias and no key is the
/// resource that is not there — `ResourceNotFoundException` naming the identifier as the
/// request gave it — and an alias that IS bound resolves to its key, so the same call that
/// was refused is served once the caller binds the alias.
///
/// The rows span both identifier spellings and every absent-identifier form the modelled
/// type admits: an alias name never created, an alias ARN of one, and a key ARN no key was
/// minted under.
#[tokio::test]
async fn an_identifier_that_resolves_to_nothing_stays_the_resource_that_is_not_there() {
    let router = router();
    let key_arn = fresh_key_arn(&router).await;

    // (case, the identifier the request names)
    let absent = [
        ("an alias name never created", "alias/never-created".to_string()),
        ("the alias ARN of a name never created", alias_arn("alias/never-created")),
        (
            "a key ARN no key was minted under",
            format!("arn:aws:payment-cryptography:{REGION}:{ACCOUNT}:key/neverminted00000"),
        ),
    ];
    for (case, identifier) in &absent {
        // The status is this service's one client-error status, not the `@httpError` the shape
        // declares: `awsJson1_0` names the error in the body's `__type`, and every client error
        // of this service is answered HTTP 400 whatever its shape declares — the rule
        // `crate::ops` answers through `src/service/wire.rs`, which owns it and tests it over
        // every error shape of the model. What this row is about is the error CLASS.
        let (status, parsed) = call(&router, "GetKey", &json!({"KeyIdentifier": identifier})).await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case}: expected ResourceNotFoundException, got {status} {parsed}"
        );
        assert_eq!(
            parsed.get("ResourceId").and_then(Value::as_str),
            Some(identifier.as_str()),
            "case {case}: the refusal must name the identifier as the request gave it, \
             got {parsed}"
        );
    }

    // The same alias, first unbound and then bound: the refusal the caller is told to fix
    // by binding the alias is fixed by binding the alias.
    let alias_name = "alias/bound-after-refusal";
    ok_call(&router, "CreateAlias", &json!({"AliasName": alias_name})).await;
    for identifier in [alias_name.to_string(), alias_arn(alias_name)] {
        let (status, parsed) =
            call(&router, "GetKey", &json!({"KeyIdentifier": &identifier})).await;
        assert_eq!(
            (status, error_code(&parsed).as_str(), error_message(&parsed)),
            (400, "ValidationException", expected_message(alias_name)),
            "case {identifier}: an unbound alias is an invalid identifier, got {parsed}"
        );
    }

    ok_call(
        &router,
        "UpdateAlias",
        &json!({"AliasName": alias_name, "KeyArn": &key_arn}),
    )
    .await;
    for identifier in [alias_name.to_string(), alias_arn(alias_name)] {
        let read = ok_call(&router, "GetKey", &json!({"KeyIdentifier": &identifier})).await;
        assert_eq!(
            read.get("Key").map(|key| string(key, "KeyArn")),
            Some(key_arn.as_str()),
            "case {identifier}: a bound alias resolves to its key, got {read}"
        );
    }

    // And once the binding is removed again, the identifier is invalid once more: the
    // answer is a function of the stored binding and of nothing else.
    ok_call(&router, "UpdateAlias", &json!({"AliasName": alias_name})).await;
    let (status, parsed) = call(&router, "GetKey", &json!({"KeyIdentifier": alias_name})).await;
    assert_eq!(
        (status, error_code(&parsed).as_str(), error_message(&parsed)),
        (400, "ValidationException", expected_message(alias_name)),
        "case the binding removed again: expected the unbound-alias sentence, got {parsed}"
    );
}
