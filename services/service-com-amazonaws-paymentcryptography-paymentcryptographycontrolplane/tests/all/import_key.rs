// SPDX-License-Identifier: CC0-1.0

//! `ImportKey`, end to end over the wire: the key a wrapped key block or a key
//! cryptogram brings into this service, and what is refused instead of stored.
//!
//! Every call goes through the real `MultiServiceRouter` (`POST /` with
//! `X-Amz-Target: PaymentCryptographyControlPlane.<Op>`, awsJson1_0) and the
//! modelled-constraint walk, through the same harness `key_lifecycle` and `export_key`
//! use, so what these tests assert is what a signed SDK request observes.
//!
//! The rule under test: a key arrives in this service as the key its wrapped material
//! carries — the material is recovered under the key encryption key the request names,
//! the imported key's own attributes are the ones that material itself describes (a key
//! block's header for a key block, the declaration the cryptogram's own mechanism
//! carries for a cryptogram), its origin is `EXTERNAL`, and the key the store ends up
//! holding is byte for byte the key that was wrapped. Material that is not intact under
//! the key named, and a key encryption key that cannot unwrap, are refused rather than
//! stored.
//!
//! Each case is one row of a table spanning what the rule generalises over — both key
//! block binding methods, each symmetric key algorithm, each mode of use a header can
//! carry, every exportability the header can carry, each AS 2805 key variant, and each
//! way wrapped material can fail to be intact — not the one algorithm an issue happened
//! to name. That the recovered key is the key that was wrapped is asserted through the
//! check value both ends report, which is a function of the key's own material.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_paymentcryptography_paymentcryptographycontrolplane::ops::types::AS2805_KEY_VARIANT_VALUES;
use service_com_amazonaws_paymentcryptography_paymentcryptographycontrolplane::state::key_check_value;

use crate::export_and_replication_parameters::certificate_der;
use crate::key_lifecycle::{call, error_code, error_message, ok_call, router, string};

/// The `KeyUsage` of a key encryption key, the usage every key below is wrapped and
/// unwrapped under.
const KEK_USAGE: &str = "TR31_K0_KEY_ENCRYPTION_KEY";

/// The `KeyOrigin` of an imported key, from `Key.KeyOrigin`'s own documentation: "For
/// keys imported into Amazon Web Services Payment Cryptography, the value is
/// `EXTERNAL`."
const ORIGIN_IMPORTED: &str = "EXTERNAL";

/// The sentence an import of a key block that is not valid key block data is refused
/// with.
const KEY_BLOCK_INVALID: &str = "KeyBlock data in the imported payload is invalid.";

/// A `CreateKey` body for one symmetric key.
fn create_body(key_usage: &str, key_algorithm: &str, modes: &Value, exportable: bool) -> Value {
    json!({
        "KeyAttributes": {
            "KeyUsage": key_usage,
            // Every algorithm below is symmetric, which is the class the model gives
            // those algorithms.
            "KeyClass": "SYMMETRIC_KEY",
            "KeyAlgorithm": key_algorithm,
            "KeyModesOfUse": modes,
        },
        "Exportable": exportable,
    })
}

/// Create one key and answer the `Key` the service stored.
async fn create_key(
    router: &MultiServiceRouter,
    key_usage: &str,
    key_algorithm: &str,
    modes: &Value,
    exportable: bool,
) -> Value {
    let body = create_body(key_usage, key_algorithm, modes, exportable);
    let created = ok_call(router, "CreateKey", &body).await;
    created
        .get("Key")
        .cloned()
        .unwrap_or_else(|| panic!("no Key in {created}"))
}

/// Create a key encryption key of `key_algorithm` that may both wrap and unwrap.
async fn create_kek(router: &MultiServiceRouter, key_algorithm: &str) -> String {
    let key = create_key(
        router,
        KEK_USAGE,
        key_algorithm,
        &json!({"Wrap": true, "Unwrap": true}),
        false,
    )
    .await;
    string(&key, "KeyArn").to_string()
}

/// Export `key_identifier` in a TR-31 key block under `wrapping`, with the header
/// fields `headers` asks for, and answer the `WrappedKey`.
async fn export_tr31(
    router: &MultiServiceRouter,
    key_identifier: &str,
    wrapping: &str,
    headers: Option<Value>,
) -> Value {
    let mut block = json!({"WrappingKeyIdentifier": wrapping});
    if let Some(headers) = headers {
        block["KeyBlockHeaders"] = headers;
    }
    let body = json!({
        "ExportKeyIdentifier": key_identifier,
        "KeyMaterial": {"Tr31KeyBlock": block},
    });
    let exported = ok_call(router, "ExportKey", &body).await;
    exported
        .get("WrappedKey")
        .cloned()
        .unwrap_or_else(|| panic!("no WrappedKey in {exported}"))
}

/// An `ImportKey` body for a TR-31 key block.
fn import_tr31_body(wrapping: &str, block: &str) -> Value {
    json!({
        "KeyMaterial": {
            "Tr31KeyBlock": {
                "WrappingKeyIdentifier": wrapping,
                "WrappedKeyBlock": block,
            }
        }
    })
}

/// Import a TR-31 key block and answer the `Key` the service stored.
async fn import_tr31(router: &MultiServiceRouter, wrapping: &str, block: &str) -> Value {
    let imported = ok_call(router, "ImportKey", &import_tr31_body(wrapping, block)).await;
    imported
        .get("Key")
        .cloned()
        .unwrap_or_else(|| panic!("no Key in {imported}"))
}

/// The `Key` a `GetKey` reports for `key_identifier`.
async fn get_key(router: &MultiServiceRouter, key_identifier: &str) -> Value {
    let read = ok_call(router, "GetKey", &json!({"KeyIdentifier": key_identifier})).await;
    read.get("Key")
        .cloned()
        .unwrap_or_else(|| panic!("no Key in {read}"))
}

/// One row of the round-trip table: a key to wrap, the key encryption key to wrap it
/// under, and the modes of use the key comes back with.
struct RoundTrip {
    case: &'static str,
    /// The `KeyUsage` of the key under export, which the block's header carries.
    key_usage: &'static str,
    /// Its `KeyAlgorithm`, which the header's algorithm character and the payload's
    /// length together name on the way back.
    key_algorithm: &'static str,
    /// Its `KeyModesOfUse`, which the header's mode of use character carries.
    modes: Value,
    /// The modelled `KeyModesOfUse` members the imported key permits: the ones the mode
    /// of use character the header carried names. A character names both the data
    /// operation and the key operation it permits — the standard reads `B` as "both
    /// encrypt and decrypt / wrap and unwrap" — so a key exported permitting one of a
    /// pair comes back permitting both, which the first row below is the case of.
    expected_modes: &'static [&'static str],
    /// The `KeyAlgorithm` of the key encryption key: a TDES one binds the block by the
    /// standard's TDES method and an AES one by its AES method.
    wrapping_key_algorithm: &'static str,
}

/// Every row spans one thing the rule generalises over: both binding methods, each
/// symmetric key algorithm a key block's header and payload length name, and every mode
/// of use character a header can carry.
fn round_trips() -> Vec<RoundTrip> {
    vec![
        RoundTrip {
            case: "a key encryption key, wrap and unwrap, under an AES-256 key",
            key_usage: KEK_USAGE,
            key_algorithm: "TDES_2KEY",
            modes: json!({"Wrap": true, "Unwrap": true}),
            expected_modes: &["Encrypt", "Decrypt", "Wrap", "Unwrap"],
            wrapping_key_algorithm: "AES_256",
        },
        RoundTrip {
            case: "a data key, encrypt, decrypt, wrap and unwrap, under a TDES-3KEY key",
            key_usage: "TR31_D0_SYMMETRIC_DATA_ENCRYPTION_KEY",
            key_algorithm: "AES_128",
            modes: json!({"Encrypt": true, "Decrypt": true, "Wrap": true, "Unwrap": true}),
            expected_modes: &["Encrypt", "Decrypt", "Wrap", "Unwrap"],
            wrapping_key_algorithm: "TDES_3KEY",
        },
        RoundTrip {
            case: "a base derivation key, derive only, under an AES-128 key",
            key_usage: "TR31_B0_BASE_DERIVATION_KEY",
            key_algorithm: "TDES_3KEY",
            modes: json!({"DeriveKey": true}),
            expected_modes: &["DeriveKey"],
            wrapping_key_algorithm: "AES_128",
        },
        RoundTrip {
            case: "a PIN encryption key, encrypt and wrap, under a TDES-2KEY key",
            key_usage: "TR31_P0_PIN_ENCRYPTION_KEY",
            key_algorithm: "AES_192",
            modes: json!({"Encrypt": true, "Wrap": true}),
            expected_modes: &["Encrypt", "Wrap"],
            wrapping_key_algorithm: "TDES_2KEY",
        },
        RoundTrip {
            case: "a data key, decrypt and unwrap, under an AES-128 key",
            key_usage: "TR31_D0_SYMMETRIC_DATA_ENCRYPTION_KEY",
            key_algorithm: "AES_128",
            modes: json!({"Decrypt": true, "Unwrap": true}),
            expected_modes: &["Decrypt", "Unwrap"],
            wrapping_key_algorithm: "AES_128",
        },
        RoundTrip {
            case: "a MAC key, generate and verify, under an AES-192 key",
            key_usage: "TR31_M0_ISO_16609_MAC_KEY",
            key_algorithm: "AES_256",
            modes: json!({"Generate": true, "Verify": true}),
            expected_modes: &["Generate", "Verify"],
            wrapping_key_algorithm: "AES_192",
        },
        RoundTrip {
            case: "a MAC key, generate only, under a TDES-2KEY key",
            key_usage: "TR31_M6_ISO_9797_5_CMAC_KEY",
            key_algorithm: "AES_128",
            modes: json!({"Generate": true}),
            expected_modes: &["Generate"],
            wrapping_key_algorithm: "TDES_2KEY",
        },
        RoundTrip {
            case: "a MAC key, sign only, under an AES-256 key",
            key_usage: "TR31_M1_ISO_9797_1_MAC_KEY",
            key_algorithm: "AES_192",
            modes: json!({"Sign": true}),
            expected_modes: &["Sign"],
            wrapping_key_algorithm: "AES_256",
        },
        RoundTrip {
            case: "a MAC key, sign and decipher, under a TDES-3KEY key",
            key_usage: "TR31_M1_ISO_9797_1_MAC_KEY",
            key_algorithm: "TDES_3KEY",
            modes: json!({"Sign": true, "Decrypt": true, "Unwrap": true}),
            expected_modes: &["Sign", "Decrypt", "Unwrap"],
            wrapping_key_algorithm: "TDES_3KEY",
        },
        RoundTrip {
            case: "a PIN verification key, verify only, under an AES-128 key",
            key_usage: "TR31_V2_VISA_PIN_VERIFICATION_KEY",
            key_algorithm: "TDES_2KEY",
            modes: json!({"Verify": true}),
            expected_modes: &["Verify"],
            wrapping_key_algorithm: "AES_128",
        },
        RoundTrip {
            case: "a ZKA master key, encrypt and decrypt, under an AES-256 key",
            key_usage: "TR31_11_ZKA_MASTER_KEY",
            key_algorithm: "TDES_3KEY",
            modes: json!({"Encrypt": true, "Decrypt": true}),
            expected_modes: &["Encrypt", "Decrypt", "Wrap", "Unwrap"],
            wrapping_key_algorithm: "AES_256",
        },
        RoundTrip {
            case: "a key with no restrictions on its use, under a TDES-3KEY key",
            key_usage: "TR31_D0_SYMMETRIC_DATA_ENCRYPTION_KEY",
            key_algorithm: "AES_256",
            modes: json!({"NoRestrictions": true}),
            expected_modes: &["NoRestrictions"],
            wrapping_key_algorithm: "TDES_3KEY",
        },
    ]
}

/// The nine modelled `KeyModesOfUse` members, from
/// `smithy_query(query="shape",shape="KeyModesOfUse")`.
const MODE_MEMBERS: &[&str] = &[
    "Encrypt",
    "Decrypt",
    "Wrap",
    "Unwrap",
    "Generate",
    "Sign",
    "Verify",
    "DeriveKey",
    "NoRestrictions",
];

/// Assert `modes` permits exactly the members `permitted` names and nothing else.
fn assert_modes(case: &str, modes: &Value, permitted: &[&str]) {
    for member in MODE_MEMBERS {
        let expected = permitted.contains(member);
        assert_eq!(
            modes.get(*member).and_then(Value::as_bool),
            Some(expected),
            "case {case}: expected {member} to be {expected}, got {modes}"
        );
    }
}

#[tokio::test]
async fn import_key_stores_the_key_the_tr31_key_block_carries() {
    let router = router();

    for row in round_trips() {
        let case = row.case;
        let wrapping = create_kek(&router, row.wrapping_key_algorithm).await;
        let created = create_key(
            &router,
            row.key_usage,
            row.key_algorithm,
            &row.modes,
            true,
        )
        .await;
        let exported = export_tr31(
            &router,
            string(&created, "KeyArn"),
            &wrapping,
            None,
        )
        .await;

        let imported = import_tr31(&router, &wrapping, string(&exported, "KeyMaterial")).await;

        // A fresh record of this store, not the key that was exported.
        assert_ne!(
            string(&imported, "KeyArn"),
            string(&created, "KeyArn"),
            "case {case}: an import stores a key of its own, got {imported}"
        );
        // The key inside the block is the key that comes out: the check value is a
        // function of the key's own material, and the one the export reported for the
        // material it wrapped is the one the imported record reports.
        assert_eq!(
            imported.get("KeyCheckValue"),
            exported.get("KeyCheckValue"),
            "case {case}: expected the check value of the wrapped key {:?}, got {imported}",
            exported.get("KeyCheckValue")
        );
        assert_eq!(
            imported.get("KeyCheckValue"),
            created.get("KeyCheckValue"),
            "case {case}: expected the check value of the key that was exported {:?}, got \
             {imported}",
            created.get("KeyCheckValue")
        );
        // Every attribute is the one the block's header described, which is what the
        // exported key carried.
        for member in ["KeyUsage", "KeyClass", "KeyAlgorithm"] {
            assert_eq!(
                imported["KeyAttributes"].get(member),
                created["KeyAttributes"].get(member),
                "case {case}: expected the {member} of the wrapped key, got {imported}"
            );
        }
        // …and what may be done with the imported key is what the header's mode of use
        // character permits.
        assert_modes(
            case,
            &imported["KeyAttributes"]["KeyModesOfUse"],
            row.expected_modes,
        );
        assert_eq!(
            string(&imported, "KeyOrigin"),
            ORIGIN_IMPORTED,
            "case {case}: expected the origin {ORIGIN_IMPORTED}, got {imported}"
        );
        assert_eq!(
            imported.get("Enabled"),
            Some(&Value::Bool(true)),
            "case {case}: expected an imported key to be enabled, got {imported}"
        );

        // …and the record a later reader sees is that same record.
        let read = get_key(&router, string(&imported, "KeyArn")).await;
        assert_eq!(
            read, imported,
            "case {case}: expected GetKey to report the imported key, got {read}"
        );
    }
}

#[tokio::test]
async fn import_key_takes_exportability_from_the_key_block_header() {
    let router = router();
    // `KeyExportability`'s three modelled values
    // (`smithy_query(query="shape",shape="KeyExportability")`), each with whether a key
    // marked that way in a key block header may leave this service again.
    let cases: [(&str, bool); 3] = [
        ("EXPORTABLE", true),
        ("SENSITIVE", true),
        ("NON_EXPORTABLE", false),
    ];

    for (exportability, exportable) in cases {
        let wrapping = create_kek(&router, "AES_256").await;
        let created = create_key(
            &router,
            "TR31_D0_SYMMETRIC_DATA_ENCRYPTION_KEY",
            "AES_128",
            &json!({"Encrypt": true, "Decrypt": true}),
            true,
        )
        .await;
        let exported = export_tr31(
            &router,
            string(&created, "KeyArn"),
            &wrapping,
            Some(json!({"KeyExportability": exportability})),
        )
        .await;
        let imported = import_tr31(&router, &wrapping, string(&exported, "KeyMaterial")).await;

        assert_eq!(
            imported.get("Exportable"),
            Some(&Value::Bool(exportable)),
            "case {exportability}: expected Exportable {exportable}, got {imported}"
        );

        // …and that is what a later export of the imported key is decided by.
        let arn = string(&imported, "KeyArn").to_string();
        let export_again = json!({
            "ExportKeyIdentifier": arn,
            "KeyMaterial": {"Tr31KeyBlock": {"WrappingKeyIdentifier": wrapping}},
        });
        let (status, parsed) = call(&router, "ExportKey", &export_again).await;
        if exportable {
            assert_eq!(
                status, 200,
                "case {exportability}: expected the imported key to export again, got {status} \
                 {parsed}"
            );
            let wrapped = parsed
                .get("WrappedKey")
                .cloned()
                .unwrap_or_else(|| panic!("case {exportability}: no WrappedKey in {parsed}"));
            assert_eq!(
                wrapped.get("KeyCheckValue"),
                imported.get("KeyCheckValue"),
                "case {exportability}: expected the exported material to be the imported key, \
                 got {wrapped}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {exportability}: expected 400, got {status} {parsed}"
            );
            assert_eq!(
                error_code(&parsed),
                "ValidationException",
                "case {exportability}: expected ValidationException, got {parsed}"
            );
            let expected = format!("Export is not enabled for the key {arn}.");
            assert_eq!(
                error_message(&parsed),
                expected,
                "case {exportability}: expected the message {expected:?}, got {parsed}"
            );
        }
    }
}

/// `block` with the character at `at` changed to another the modelled
/// `Tr31WrappedKeyBlock` pattern `^[0-9a-zA-Z]+$` admits, so the mutation is refused
/// for what it is rather than for the shape of the string.
fn altered(block: &str, at: usize) -> String {
    block
        .chars()
        .enumerate()
        .map(|(index, character)| {
            if index != at {
                return character;
            }
            if character == '0' {
                '1'
            } else {
                '0'
            }
        })
        .collect()
}

#[tokio::test]
async fn import_key_refuses_wrapped_material_that_is_not_intact() {
    let router = router();
    let wrapping = create_kek(&router, "AES_256").await;
    let other_wrapping = create_kek(&router, "AES_256").await;
    let created = create_key(
        &router,
        "TR31_D0_SYMMETRIC_DATA_ENCRYPTION_KEY",
        "AES_192",
        &json!({"Encrypt": true, "Decrypt": true}),
        true,
    )
    .await;
    let exported = export_tr31(
        &router,
        string(&created, "KeyArn"),
        &wrapping,
        // Two optional blocks, so the header region a mutation can fall in is as wide
        // as a caller can make it.
        Some(json!({"OptionalBlocks": {"KS": "00112233445566", "TS": "2026"}})),
    )
    .await;
    let block = string(&exported, "KeyMaterial").to_string();
    let last = block.len() - 1;
    // An AES-bound key block closes with the 32 hexadecimal characters of its 16-byte
    // MAC, so the character before them is the last one of the wrapped payload.
    let payload_end = block.len() - 33;

    // Each row alters the block somewhere a party could alter it, or names a key
    // encryption key that did not wrap it: in each case the block is no longer the one
    // that key authenticated.
    let cases: Vec<(&str, String, &str)> = vec![
        (
            "a character of the wrapped payload",
            altered(&block, payload_end),
            wrapping.as_str(),
        ),
        ("a character of the MAC", altered(&block, last), wrapping.as_str()),
        (
            "the header's mode of use, which the MAC authenticates",
            altered(&block, 8),
            wrapping.as_str(),
        ),
        (
            "an optional block's value, which the MAC authenticates",
            altered(&block, 20),
            wrapping.as_str(),
        ),
        (
            "the length field, which no longer counts the block",
            altered(&block, 4),
            wrapping.as_str(),
        ),
        (
            "the whole block, under a key encryption key that did not wrap it",
            block.clone(),
            other_wrapping.as_str(),
        ),
        (
            "the block with its last two characters dropped",
            block[..block.len() - 2].to_string(),
            wrapping.as_str(),
        ),
    ];

    for (case, altered_block, key) in cases {
        let (status, parsed) = call(&router, "ImportKey", &import_tr31_body(key, &altered_block))
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            "ValidationException",
            "case {case}: expected ValidationException, got {parsed}"
        );
        // One sentence for the whole class: what a sending party is told is that the
        // payload's key block data is not valid, and nothing about which field of it
        // this service could not read.
        assert_eq!(
            error_message(&parsed),
            KEY_BLOCK_INVALID,
            "case {case}: expected the message {KEY_BLOCK_INVALID:?}, got {parsed}"
        );
    }

    // Nothing of any of them was stored: the one key this store holds beside the two
    // key encryption keys is the key that was created.
    let listed = ok_call(&router, "ListKeys", &json!({})).await;
    let keys = listed
        .get("Keys")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("no Keys in {listed}"));
    assert_eq!(
        keys.len(),
        3,
        "expected no key to have been stored for a refused import, got {listed}"
    );
}

#[tokio::test]
async fn import_key_refuses_a_block_outside_the_published_length_bounds() {
    let router = router();
    let wrapping = create_kek(&router, "AES_256").await;
    // The published bounds of `Tr31WrappedKeyBlock`
    // (`smithy_query(query="operation",operation="ImportKey")` gives length 56..9984),
    // each bound and one character past it. A block past a bound is refused before any
    // of it is read, so no parse ever walks an oversized or a truncated one; a block of
    // exactly a bound's length reaches the handler and is refused for what it carries.
    let cases: [(&str, usize); 4] = [
        ("one character below the minimum", 55),
        ("exactly the minimum", 56),
        ("exactly the maximum", 9984),
        ("one character above the maximum", 9985),
    ];

    for (case, len) in cases {
        // Every character satisfies the modelled `^[0-9a-zA-Z]+$`, so the length is the
        // only thing about the block under test.
        let block = "0".repeat(len);
        let (status, parsed) = call(&router, "ImportKey", &import_tr31_body(&wrapping, &block))
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            "ValidationException",
            "case {case}: expected ValidationException, got {parsed}"
        );
    }
}

#[tokio::test]
async fn import_key_refuses_a_key_that_cannot_unwrap_the_material() {
    let router = router();
    let wrapping = create_kek(&router, "AES_256").await;
    let created = create_key(
        &router,
        "TR31_D0_SYMMETRIC_DATA_ENCRYPTION_KEY",
        "AES_128",
        &json!({"Encrypt": true, "Decrypt": true}),
        true,
    )
    .await;
    let exported = export_tr31(&router, string(&created, "KeyArn"), &wrapping, None).await;
    let block = string(&exported, "KeyMaterial").to_string();

    // A key encryption key that may wrap but not unwrap: the direction this call needs
    // is the one its modes of use do not permit.
    let wrap_only = create_key(&router, KEK_USAGE, "AES_256", &json!({"Wrap": true}), false).await;
    // A data encryption key is not a key keys are sent under at all.
    let data_key = create_key(
        &router,
        "TR31_D0_SYMMETRIC_DATA_ENCRYPTION_KEY",
        "AES_256",
        &json!({"Encrypt": true, "Decrypt": true, "Wrap": true, "Unwrap": true}),
        false,
    )
    .await;
    // A key encryption key whose use has been stopped.
    let stopped = create_kek(&router, "AES_256").await;
    ok_call(&router, "StopKeyUsage", &json!({"KeyIdentifier": stopped})).await;
    // An ARN of this account and region no key was ever minted under.
    let unknown = format!(
        "arn:aws:payment-cryptography:{}:000000000000:key/neverminted00000",
        crate::key_lifecycle::REGION
    );

    let cases: Vec<(&str, String, &str)> = vec![
        (
            "a key encryption key that may wrap but not unwrap",
            string(&wrap_only, "KeyArn").to_string(),
            "ValidationException",
        ),
        (
            "a data encryption key rather than a key encryption key",
            string(&data_key, "KeyArn").to_string(),
            "ValidationException",
        ),
        (
            "a key encryption key whose use has been stopped",
            stopped.clone(),
            "ValidationException",
        ),
        (
            "an identifier naming no key this account holds",
            unknown.clone(),
            "ResourceNotFoundException",
        ),
    ];

    for (case, identifier, expected_code) in cases {
        let (status, parsed) =
            call(&router, "ImportKey", &import_tr31_body(&identifier, &block)).await;
        // This service answers every client error under one status, whatever
        // `@httpError` the class's own shape declares (see `client_error_status`).
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            expected_code,
            "case {case}: expected {expected_code}, got {parsed}"
        );
        let named = parsed
            .get("Message")
            .or_else(|| parsed.get("ResourceId"))
            .and_then(Value::as_str)
            .unwrap_or("");
        assert!(
            named.contains(&identifier),
            "case {case}: expected the refusal to name {identifier}, got {parsed}"
        );
    }
}

/// The `KeyUsage` the key an AS 2805 key cryptogram carries under `variant` is held
/// under: each modelled `As2805KeyVariant` names the kind of key the standard forms
/// that variant for, and this is the modelled usage of that kind. A variant the model
/// gains later has no row here and fails this suite rather than passing silently.
fn usage_of(variant: &str) -> &'static str {
    match variant {
        "TERMINAL_MAJOR_KEY_VARIANT_00" => "TR31_K0_KEY_ENCRYPTION_KEY",
        "PIN_ENCRYPTION_KEY_VARIANT_28" => "TR31_P0_PIN_ENCRYPTION_KEY",
        "MESSAGE_AUTHENTICATION_KEY_VARIANT_24" => "TR31_M1_ISO_9797_1_MAC_KEY",
        "DATA_ENCRYPTION_KEY_VARIANT_22" => "TR31_D0_SYMMETRIC_DATA_ENCRYPTION_KEY",
        other => panic!("no key usage is expected for the key variant {other}"),
    }
}

#[tokio::test]
async fn import_key_stores_the_key_an_as2805_key_cryptogram_carries() {
    let router = router();
    // Each modelled `As2805KeyVariant`, from the generated value list of
    // `smithy_query(query="shape",shape="As2805KeyVariant")`, paired with a key
    // algorithm whose material is a whole number of TDES blocks.
    let key_algorithms = ["TDES_2KEY", "TDES_3KEY", "AES_128", "AES_192"];

    for (index, variant) in AS2805_KEY_VARIANT_VALUES.iter().enumerate() {
        let key_algorithm = key_algorithms[index % key_algorithms.len()];
        let wrapping = create_kek(&router, "TDES_3KEY").await;
        let created = create_key(
            &router,
            "TR31_D0_SYMMETRIC_DATA_ENCRYPTION_KEY",
            key_algorithm,
            &json!({"Encrypt": true, "Decrypt": true}),
            true,
        )
        .await;
        let exported = ok_call(
            &router,
            "ExportKey",
            &json!({
                "ExportKeyIdentifier": string(&created, "KeyArn"),
                "KeyMaterial": {"As2805KeyCryptogram": {
                    "WrappingKeyIdentifier": wrapping,
                    "As2805KeyVariant": variant,
                }},
            }),
        )
        .await;
        let wrapped = exported
            .get("WrappedKey")
            .cloned()
            .unwrap_or_else(|| panic!("case {variant}: no WrappedKey in {exported}"));

        let body = json!({
            "KeyMaterial": {"As2805KeyCryptogram": {
                "As2805KeyVariant": variant,
                "KeyAlgorithm": key_algorithm,
                "KeyModesOfUse": {"Encrypt": true, "Decrypt": true},
                "Exportable": true,
                "WrappingKeyIdentifier": wrapping,
                "WrappedKeyCryptogram": string(&wrapped, "KeyMaterial"),
            }},
        });
        let answered = ok_call(&router, "ImportKey", &body).await;
        let imported = answered
            .get("Key")
            .cloned()
            .unwrap_or_else(|| panic!("case {variant}: no Key in {answered}"));

        // The cryptogram carried the key, so the key that comes out has the material
        // that went in: both ends report the check value of those same bytes.
        assert_eq!(
            imported.get("KeyCheckValue"),
            wrapped.get("KeyCheckValue"),
            "case {variant}: expected the check value of the wrapped key {:?}, got {imported}",
            wrapped.get("KeyCheckValue")
        );
        assert_eq!(
            imported["KeyAttributes"].get("KeyAlgorithm"),
            Some(&Value::String(key_algorithm.to_string())),
            "case {variant}: expected the declared algorithm, got {imported}"
        );
        assert_eq!(
            string(&imported, "KeyOrigin"),
            ORIGIN_IMPORTED,
            "case {variant}: expected the origin {ORIGIN_IMPORTED}, got {imported}"
        );
        // The variant a cryptogram is formed under is what says what the key is for, so
        // the imported key's usage is the one that variant names.
        assert_eq!(
            string(&imported["KeyAttributes"], "KeyUsage"),
            usage_of(variant),
            "case {variant}: expected the key usage that variant names, got {imported}"
        );

        // A cryptogram that does not yield a key of the declared algorithm's length is
        // refused rather than stored under a declaration it does not support. No key
        // algorithm above carries the 32 bytes an AES-256 key does.
        let mut mismatched = body.clone();
        mismatched["KeyMaterial"]["As2805KeyCryptogram"]["KeyAlgorithm"] = json!("AES_256");
        let (status, parsed) = call(&router, "ImportKey", &mismatched).await;
        assert_eq!(
            status, 400,
            "case {variant}: expected 400 for a declared algorithm the cryptogram does not \
             carry, got {status} {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            "ValidationException",
            "case {variant}: expected ValidationException, got {parsed}"
        );
    }
}

#[tokio::test]
async fn import_key_refuses_a_cryptogram_outside_the_published_length_bounds() {
    let router = router();
    let wrapping = create_kek(&router, "TDES_3KEY").await;
    // The published bounds of `WrappedKeyCryptogram`
    // (`smithy_query(query="closure",operation="ImportKey")` gives length 16..4096),
    // each bound and one character past it. A cryptogram past a bound is refused before
    // any of it is read, so nothing is decoded or decrypted for it; one of exactly a
    // bound's length reaches the handler, which judges its length against the key the
    // request declares before decoding it.
    let cases: [(&str, usize); 4] = [
        ("one character below the minimum", 15),
        ("exactly the minimum", 16),
        ("exactly the maximum", 4096),
        ("one character above the maximum", 4097),
    ];

    for (case, len) in cases {
        let body = json!({
            "KeyMaterial": {"As2805KeyCryptogram": {
                "As2805KeyVariant": "DATA_ENCRYPTION_KEY_VARIANT_22",
                "KeyAlgorithm": "TDES_2KEY",
                "KeyModesOfUse": {"Encrypt": true, "Decrypt": true},
                "Exportable": true,
                "WrappingKeyIdentifier": wrapping,
                // Every character satisfies the modelled `^[0-9A-F]+$`, so the length is
                // the only thing about the cryptogram under test.
                "WrappedKeyCryptogram": "0".repeat(len),
            }},
        });
        let (status, parsed) = call(&router, "ImportKey", &body).await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            "ValidationException",
            "case {case}: expected ValidationException, got {parsed}"
        );
    }
}

// ---------------------------------------------------------------------------
// The public key a certificate carries into this service
// ---------------------------------------------------------------------------

/// The `KeyUsage` of a key that verifies digital signatures: what a root or trusted public
/// key certificate is imported for ("KeyUsage: TR31_S0_ASYMMETRIC_KEY_FOR_DIGITAL_SIGNATURE",
/// `ImportKey`'s own documentation).
const DIGITAL_SIGNATURE_USAGE: &str = "TR31_S0_ASYMMETRIC_KEY_FOR_DIGITAL_SIGNATURE";

/// The `KeyClass` of the public half of a pair, which is what a certificate carries
/// ("KeyClass: PUBLIC_KEY", the same documentation).
const PUBLIC_KEY_CLASS: &str = "PUBLIC_KEY";

/// The `KeyCheckValueAlgorithm` a key with no symmetric check value is reported under.
const SHA_1: &str = "SHA_1";

/// The status every client error of this service is answered with, whatever `@httpError`
/// the refused shape declares — the rule the `client_error_status` suite covers.
const CLIENT_ERROR_STATUS: u16 = 400;

/// The `KeyAttributes` a public key certificate import declares.
fn public_key_attributes(key_usage: &str, key_class: &str, key_algorithm: &str, modes: Value) -> Value {
    json!({
        "KeyUsage": key_usage,
        "KeyClass": key_class,
        "KeyAlgorithm": key_algorithm,
        "KeyModesOfUse": modes,
    })
}

/// An `ImportKey` body for a root public key certificate.
fn import_root_body(attributes: Value, certificate: &str) -> Value {
    json!({
        "KeyMaterial": {"RootCertificatePublicKey": {
            "KeyAttributes": attributes,
            "PublicKeyCertificate": certificate,
        }},
    })
}

/// An `ImportKey` body for a trusted public key certificate under `authority`.
fn import_trusted_body(attributes: Value, certificate: &str, authority: &str) -> Value {
    json!({
        "KeyMaterial": {"TrustedCertificatePublicKey": {
            "KeyAttributes": attributes,
            "PublicKeyCertificate": certificate,
            "CertificateAuthorityPublicKeyIdentifier": authority,
        }},
    })
}

/// A `GetParametersForExport` body for the TR-34 export parameters: a leaf signing
/// certificate and the self-signed root that signed it.
fn tr34_export_parameters() -> Value {
    json!({"KeyMaterialType": "TR34_KEY_BLOCK", "SigningKeyAlgorithm": "RSA_2048"})
}

/// A `GetParametersForImport` body for a key cryptogram wrapping key of `algorithm`.
fn key_cryptogram_parameters(algorithm: &str) -> Value {
    json!({"KeyMaterialType": "KEY_CRYPTOGRAM", "WrappingKeyAlgorithm": algorithm})
}

/// The DER `SubjectPublicKeyInfo` of the public key `certificate` publishes: the key an
/// import of that certificate is expected to store.
fn certificate_public_key(case: &str, member: &str, certificate: &str) -> Vec<u8> {
    use x509_cert::der::{Decode, Encode};

    let der = certificate_der(case, member, certificate);
    let parsed = ::x509_cert::Certificate::from_der(&der)
        .unwrap_or_else(|e| panic!("case {case}: {member} is not X.509 DER ({e})"));
    parsed
        .tbs_certificate
        .subject_public_key_info
        .to_der()
        .unwrap_or_else(|e| panic!("case {case}: {member}'s public key re-encodes ({e})"))
}

/// Import `certificate` as a root public key certificate of `key_algorithm` and answer the
/// stored key's ARN.
async fn import_root(
    router: &MultiServiceRouter,
    key_algorithm: &str,
    certificate: &str,
) -> String {
    let body = import_root_body(
        public_key_attributes(
            DIGITAL_SIGNATURE_USAGE,
            PUBLIC_KEY_CLASS,
            key_algorithm,
            json!({"Verify": true}),
        ),
        certificate,
    );
    let imported = ok_call(router, "ImportKey", &body).await;
    let key = imported
        .get("Key")
        .unwrap_or_else(|| panic!("no Key in {imported}"));
    string(key, "KeyArn").to_string()
}

/// RULE: a public key certificate import stores the PUBLIC KEY THE CERTIFICATE PUBLISHES —
/// its origin is external, it is not exportable, and the check value it reports is computed
/// over that very key.
///
/// The rows are two of the RSA modulus sizes a certificate of this slice carries, so what is
/// under test is the rule rather than one size: each certificate is a real X.509 document
/// this service minted, which is the same kind of document a caller brings. An elliptic
/// curve certificate is driven through the trusted-certificate case below, where the
/// authority that signed it is in the store too.
#[tokio::test]
async fn import_key_stores_the_public_key_a_root_certificate_publishes() {
    let router = router();

    for key_algorithm in ["RSA_2048", "RSA_3072"] {
        let case = format!("a {key_algorithm} root certificate");
        let parameters = ok_call(
            &router,
            "GetParametersForImport",
            &key_cryptogram_parameters(key_algorithm),
        )
        .await;
        let certificate = string(&parameters, "WrappingKeyCertificate").to_string();

        let answered = ok_call(
            &router,
            "ImportKey",
            &import_root_body(
                public_key_attributes(
                    DIGITAL_SIGNATURE_USAGE,
                    PUBLIC_KEY_CLASS,
                    key_algorithm,
                    json!({"Verify": true}),
                ),
                &certificate,
            ),
        )
        .await;
        let key = answered
            .get("Key")
            .cloned()
            .unwrap_or_else(|| panic!("case {case}: no Key in {answered}"));

        assert_eq!(
            string(&key["KeyAttributes"], "KeyClass"),
            PUBLIC_KEY_CLASS,
            "case {case}: expected the class a certificate carries, got {key}"
        );
        assert_eq!(
            string(&key["KeyAttributes"], "KeyAlgorithm"),
            key_algorithm,
            "case {case}: expected the declared algorithm, got {key}"
        );
        assert_eq!(
            string(&key, "KeyOrigin"),
            ORIGIN_IMPORTED,
            "case {case}: expected the origin {ORIGIN_IMPORTED}, got {key}"
        );
        assert_eq!(
            key.get("Exportable"),
            Some(&Value::Bool(false)),
            "case {case}: an imported public key has no private half to export, got {key}"
        );
        // The key that is stored IS the key the certificate publishes: the check value the
        // service reports is the one computed over that public key's own bytes.
        let public_key = certificate_public_key(&case, "WrappingKeyCertificate", &certificate);
        let expected = key_check_value(SHA_1, key_algorithm, &public_key)
            .unwrap_or_else(|| panic!("case {case}: the SHA_1 check value is defined"));
        assert_eq!(
            string(&key, "KeyCheckValue"),
            expected,
            "case {case}: expected the check value of the certificate's own public key, got {key}"
        );
        assert_eq!(
            string(&key, "KeyCheckValueAlgorithm"),
            SHA_1,
            "case {case}: expected {SHA_1}, got {key}"
        );

        // Round trip: the stored record is what a later read reports.
        let fetched = get_key(&router, string(&key, "KeyArn")).await;
        assert_eq!(
            fetched, key,
            "case {case}: GetKey must report the imported key unchanged"
        );
    }
}

/// RULE: a trusted public key certificate is admitted only under a certificate authority
/// public key this store holds that ACTUALLY SIGNED it; a certificate any other authority
/// signed is refused rather than stored as trusted.
///
/// The rows are two independent parameter sets — each a leaf certificate and the
/// self-signed root that signed it — and an elliptic curve certificate this service issued
/// for a key pair of its own, so the rule is checked across both public-key families and
/// across certificates with different issuers.
#[tokio::test]
async fn import_key_admits_a_trusted_certificate_only_under_the_root_that_signed_it() {
    let router = router();

    let first = ok_call(&router, "GetParametersForExport", &tr34_export_parameters()).await;
    let second = ok_call(&router, "GetParametersForExport", &tr34_export_parameters()).await;
    let root = import_root(
        &router,
        "RSA_2048",
        string(&first, "SigningKeyCertificateChain"),
    )
    .await;

    // The leaf of the FIRST set was signed by the root that was imported, so it is trusted
    // under it.
    let case = "the leaf of the imported root";
    let answered = ok_call(
        &router,
        "ImportKey",
        &import_trusted_body(
            public_key_attributes(
                DIGITAL_SIGNATURE_USAGE,
                PUBLIC_KEY_CLASS,
                "RSA_2048",
                json!({"Verify": true}),
            ),
            string(&first, "SigningKeyCertificate"),
            &root,
        ),
    )
    .await;
    let key = answered
        .get("Key")
        .cloned()
        .unwrap_or_else(|| panic!("case {case}: no Key in {answered}"));
    assert_eq!(
        string(&key, "KeyOrigin"),
        ORIGIN_IMPORTED,
        "case {case}: expected the origin {ORIGIN_IMPORTED}, got {key}"
    );
    let fetched = get_key(&router, string(&key, "KeyArn")).await;
    assert_eq!(
        fetched, key,
        "case {case}: GetKey must report the imported key unchanged"
    );

    // An elliptic curve certificate this service issued for a key pair of its own, under
    // the authority that signed it: the same rule for the other public-key family.
    let created = ok_call(
        &router,
        "CreateKey",
        &json!({
            "KeyAttributes": {
                "KeyUsage": "TR31_K3_ASYMMETRIC_KEY_FOR_KEY_AGREEMENT",
                "KeyClass": "ASYMMETRIC_KEY_PAIR",
                "KeyAlgorithm": "ECC_NIST_P256",
                "KeyModesOfUse": {"DeriveKey": true},
            },
            "Exportable": true,
        }),
    )
    .await;
    let agreement = created
        .get("Key")
        .cloned()
        .unwrap_or_else(|| panic!("no Key in {created}"));
    let certified = ok_call(
        &router,
        "GetPublicKeyCertificate",
        &json!({"KeyIdentifier": string(&agreement, "KeyArn")}),
    )
    .await;
    let curve_root = import_root(
        &router,
        "RSA_2048",
        string(&certified, "KeyCertificateChain"),
    )
    .await;
    let curve_attributes = public_key_attributes(
        "TR31_K3_ASYMMETRIC_KEY_FOR_KEY_AGREEMENT",
        PUBLIC_KEY_CLASS,
        "ECC_NIST_P256",
        json!({"DeriveKey": true}),
    );
    let case = "an elliptic curve leaf under its own authority";
    let answered = ok_call(
        &router,
        "ImportKey",
        &import_trusted_body(
            curve_attributes.clone(),
            string(&certified, "KeyCertificate"),
            &curve_root,
        ),
    )
    .await;
    let curve_key = answered
        .get("Key")
        .cloned()
        .unwrap_or_else(|| panic!("case {case}: no Key in {answered}"));
    let public_key = certificate_public_key(
        case,
        "KeyCertificate",
        string(&certified, "KeyCertificate"),
    );
    let expected = key_check_value(SHA_1, "ECC_NIST_P256", &public_key)
        .unwrap_or_else(|| panic!("case {case}: the SHA_1 check value is defined"));
    assert_eq!(
        string(&curve_key, "KeyCheckValue"),
        expected,
        "case {case}: expected the check value of the certificate's own public key, got \
         {curve_key}"
    );

    // Every way a trusted import is NOT admitted, one row each.
    let rows: &[(&str, Value, &str, &str, &str)] = &[
        (
            "a leaf another root signed",
            public_key_attributes(
                DIGITAL_SIGNATURE_USAGE,
                PUBLIC_KEY_CLASS,
                "RSA_2048",
                json!({"Verify": true}),
            ),
            string(&second, "SigningKeyCertificate"),
            &root,
            "ValidationException",
        ),
        (
            "an authority this store holds no key for",
            public_key_attributes(
                DIGITAL_SIGNATURE_USAGE,
                PUBLIC_KEY_CLASS,
                "RSA_2048",
                json!({"Verify": true}),
            ),
            string(&first, "SigningKeyCertificate"),
            // A well-formed `KeyArn` of this account and region that names no key.
            "arn:aws:payment-cryptography:eu-west-1:000000000000:key/0000000000000000",
            "ResourceNotFoundException",
        ),
        (
            "an authority that is not a public key",
            public_key_attributes(
                DIGITAL_SIGNATURE_USAGE,
                PUBLIC_KEY_CLASS,
                "RSA_2048",
                json!({"Verify": true}),
            ),
            string(&first, "SigningKeyCertificate"),
            string(&agreement, "KeyArn"),
            "ValidationException",
        ),
        (
            "an algorithm the certificate does not carry",
            public_key_attributes(
                "TR31_K3_ASYMMETRIC_KEY_FOR_KEY_AGREEMENT",
                PUBLIC_KEY_CLASS,
                "ECC_NIST_P384",
                json!({"DeriveKey": true}),
            ),
            string(&certified, "KeyCertificate"),
            &curve_root,
            "ValidationException",
        ),
        (
            "an RSA modulus size the certificate does not carry",
            public_key_attributes(
                DIGITAL_SIGNATURE_USAGE,
                PUBLIC_KEY_CLASS,
                "RSA_4096",
                json!({"Verify": true}),
            ),
            string(&first, "SigningKeyCertificate"),
            &root,
            "ValidationException",
        ),
        (
            "a class a certificate does not carry",
            public_key_attributes(
                DIGITAL_SIGNATURE_USAGE,
                "ASYMMETRIC_KEY_PAIR",
                "RSA_2048",
                json!({"Verify": true}),
            ),
            string(&first, "SigningKeyCertificate"),
            &root,
            "ValidationException",
        ),
        (
            "a usage no public-key algorithm can key",
            public_key_attributes(
                "TR31_P0_PIN_ENCRYPTION_KEY",
                PUBLIC_KEY_CLASS,
                "RSA_2048",
                json!({"Encrypt": true}),
            ),
            string(&first, "SigningKeyCertificate"),
            &root,
            "ValidationException",
        ),
        (
            "a member carrying no certificate at all",
            public_key_attributes(
                DIGITAL_SIGNATURE_USAGE,
                PUBLIC_KEY_CLASS,
                "RSA_2048",
                json!({"Verify": true}),
            ),
            "not a certificate",
            &root,
            "ValidationException",
        ),
    ];

    for (case, attributes, certificate, authority, expected_code) in rows {
        let (status, parsed) = call(
            &router,
            "ImportKey",
            &import_trusted_body(attributes.clone(), certificate, authority),
        )
        .await;
        // Every client error of this service is answered with its one client-error status,
        // whatever `@httpError` the refused shape declares — the rule `client_error_status`
        // covers — so what distinguishes these rows is the class in `__type`.
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {case}: expected {CLIENT_ERROR_STATUS}, got {status} {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            *expected_code,
            "case {case}: expected {expected_code}, got {parsed}"
        );
    }
}

// ---------------------------------------------------------------------------
// The key an RSA key cryptogram carries into this service
// ---------------------------------------------------------------------------

/// `WrappedKeyCryptogram` as the caller produces it: `material` encrypted under the public
/// key `certificate` publishes, with the RSAES-OAEP scheme `wrapping_spec` names, rendered
/// as the modelled `^[0-9A-F]+$`.
///
/// The encryption is `aws-lc-rs`' own, under the certificate this service handed out, so
/// what the import unwraps is a real RSA cryptogram rather than anything this test shaped
/// to fit.
fn wrap_cryptogram(
    case: &str,
    member: &str,
    certificate: &str,
    wrapping_spec: &str,
    material: &[u8],
) -> String {
    let public_key = certificate_public_key(case, member, certificate);
    let key = ::aws_lc_rs::rsa::PublicEncryptingKey::from_der(&public_key)
        .unwrap_or_else(|e| panic!("case {case}: {member} carries no RSA public key ({e})"));
    let oaep = ::aws_lc_rs::rsa::OaepPublicEncryptingKey::new(key)
        .unwrap_or_else(|e| panic!("case {case}: the OAEP key is built ({e})"));
    let algorithm = match wrapping_spec {
        "RSA_OAEP_SHA_256" => &::aws_lc_rs::rsa::OAEP_SHA256_MGF1SHA256,
        "RSA_OAEP_SHA_512" => &::aws_lc_rs::rsa::OAEP_SHA512_MGF1SHA512,
        other => panic!("case {case}: {other} is not a modelled WrappingKeySpec"),
    };
    // An RSA ciphertext is exactly one modulus wide.
    let mut ciphertext = vec![0u8; oaep.key_size_bytes()];
    let len = oaep
        .encrypt(algorithm, material, &mut ciphertext, None)
        .unwrap_or_else(|e| panic!("case {case}: the material is encrypted ({e})"))
        .len();
    ciphertext.truncate(len);
    ::hex::encode_upper(&ciphertext)
}

/// The key material a cryptogram carries: `len` deterministic bytes, so the check value
/// both ends report is a function of bytes this test knows.
fn cryptogram_material(len: usize) -> Vec<u8> {
    (0..len).map(|index| (index as u8).wrapping_mul(7).wrapping_add(1)).collect()
}

/// An `ImportKey` body for an RSA key cryptogram.
fn import_cryptogram_body(
    attributes: Value,
    cryptogram: &str,
    import_token: &str,
    wrapping_spec: Option<&str>,
) -> Value {
    let mut material = json!({
        "KeyAttributes": attributes,
        "Exportable": true,
        "WrappedKeyCryptogram": cryptogram,
        "ImportToken": import_token,
    });
    if let Some(wrapping_spec) = wrapping_spec {
        material["WrappingSpec"] = json!(wrapping_spec);
    }
    json!({"KeyMaterial": {"KeyCryptogram": material}})
}

/// One row of the key cryptogram round-trip table: the wrapping key the caller wraps
/// under, the scheme it wraps with, and the key the cryptogram carries.
struct Cryptogram {
    case: &'static str,
    /// The `WrappingKeyAlgorithm` the import token's own key pair is minted at.
    wrapping_key_algorithm: &'static str,
    /// The `WrappingSpec` the request names, or `None` to leave the member out and be held
    /// to the scheme the service applies by default.
    wrapping_spec: Option<&'static str>,
    /// The `KeyUsage` the cryptogram's own mechanism declares for the key it carries.
    key_usage: &'static str,
    /// Its `KeyAlgorithm`, which the unwrapped material has to be as long as.
    key_algorithm: &'static str,
    /// How many bytes of key the cryptogram carries.
    material_len: usize,
    /// The `KeyCheckValueAlgorithm` a key of that algorithm is reported under.
    kcv_algorithm: &'static str,
}

/// RULE: an RSA key cryptogram brings in the key it unwraps to under the import token's own
/// private half — the stored key is that material, and its check value is computed over
/// those very bytes.
///
/// The rows span what the rule generalises over: the modulus size of the wrapping key, the
/// wrapping spec (including the one a request that names none is held to), and the
/// symmetric key the cryptogram carries.
#[tokio::test]
async fn import_key_unwraps_an_rsa_key_cryptogram_under_its_import_token() {
    let router = router();
    let rows = [
        Cryptogram {
            case: "a TDES-3KEY key encryption key under a 2048-bit wrapping key",
            wrapping_key_algorithm: "RSA_2048",
            wrapping_spec: Some("RSA_OAEP_SHA_256"),
            key_usage: KEK_USAGE,
            key_algorithm: "TDES_3KEY",
            material_len: 24,
            kcv_algorithm: "ANSI_X9_24",
        },
        Cryptogram {
            case: "an AES-256 data key under a 3072-bit wrapping key, OAEP SHA-512",
            wrapping_key_algorithm: "RSA_3072",
            wrapping_spec: Some("RSA_OAEP_SHA_512"),
            key_usage: "TR31_D0_SYMMETRIC_DATA_ENCRYPTION_KEY",
            key_algorithm: "AES_256",
            material_len: 32,
            kcv_algorithm: "CMAC",
        },
        Cryptogram {
            case: "a TDES-2KEY PIN encryption key, no wrapping spec named",
            wrapping_key_algorithm: "RSA_2048",
            wrapping_spec: None,
            key_usage: "TR31_P0_PIN_ENCRYPTION_KEY",
            key_algorithm: "TDES_2KEY",
            material_len: 16,
            kcv_algorithm: "ANSI_X9_24",
        },
        Cryptogram {
            case: "an AES-128 key block protection key under a 4096-bit wrapping key",
            wrapping_key_algorithm: "RSA_4096",
            wrapping_spec: Some("RSA_OAEP_SHA_256"),
            key_usage: "TR31_K1_KEY_BLOCK_PROTECTION_KEY",
            key_algorithm: "AES_128",
            material_len: 16,
            kcv_algorithm: "CMAC",
        },
    ];

    for row in &rows {
        let Cryptogram {
            case,
            wrapping_key_algorithm,
            wrapping_spec,
            key_usage,
            key_algorithm,
            material_len,
            kcv_algorithm,
        } = row;
        let len = material_len;
        let parameters = ok_call(
            &router,
            "GetParametersForImport",
            &key_cryptogram_parameters(wrapping_key_algorithm),
        )
        .await;
        let material = cryptogram_material(*len);
        let cryptogram = wrap_cryptogram(
            case,
            "WrappingKeyCertificate",
            string(&parameters, "WrappingKeyCertificate"),
            // A request that names no spec is held to the one the service applies by
            // default, which is what this row wraps under.
            wrapping_spec.unwrap_or("RSA_OAEP_SHA_256"),
            &material,
        );
        let attributes = json!({
            "KeyUsage": key_usage,
            "KeyClass": "SYMMETRIC_KEY",
            "KeyAlgorithm": key_algorithm,
            "KeyModesOfUse": {"Wrap": true, "Unwrap": true},
        });
        let answered = ok_call(
            &router,
            "ImportKey",
            &import_cryptogram_body(
                attributes,
                &cryptogram,
                string(&parameters, "ImportToken"),
                *wrapping_spec,
            ),
        )
        .await;
        let key = answered
            .get("Key")
            .cloned()
            .unwrap_or_else(|| panic!("case {case}: no Key in {answered}"));

        // The key that is stored is the key the cryptogram unwrapped to: the check value
        // the service reports is the one computed over those bytes.
        let expected = key_check_value(kcv_algorithm, key_algorithm, &material)
            .unwrap_or_else(|| panic!("case {case}: the {kcv_algorithm} check value is defined"));
        assert_eq!(
            string(&key, "KeyCheckValue"),
            expected,
            "case {case}: expected the check value of the unwrapped material, got {key}"
        );
        assert_eq!(
            string(&key["KeyAttributes"], "KeyAlgorithm"),
            *key_algorithm,
            "case {case}: expected the declared algorithm, got {key}"
        );
        assert_eq!(
            string(&key["KeyAttributes"], "KeyUsage"),
            *key_usage,
            "case {case}: expected the declared usage, got {key}"
        );
        assert_eq!(
            string(&key, "KeyOrigin"),
            ORIGIN_IMPORTED,
            "case {case}: expected the origin {ORIGIN_IMPORTED}, got {key}"
        );
        assert_eq!(
            key.get("Exportable"),
            Some(&Value::Bool(true)),
            "case {case}: this mechanism's own member says the key may be exported, got {key}"
        );

        // Round trip: the stored record is what a later read reports.
        let fetched = get_key(&router, string(&key, "KeyArn")).await;
        assert_eq!(
            fetched, key,
            "case {case}: GetKey must report the imported key unchanged"
        );

        // The token is not consumed: "You can use the same import token to import multiple
        // keys to the same service account" (`ImportToken`'s own documentation).
        let again = ok_call(
            &router,
            "ImportKey",
            &import_cryptogram_body(
                json!({
                    "KeyUsage": key_usage,
                    "KeyClass": "SYMMETRIC_KEY",
                    "KeyAlgorithm": key_algorithm,
                    "KeyModesOfUse": {"Wrap": true, "Unwrap": true},
                }),
                &cryptogram,
                string(&parameters, "ImportToken"),
                *wrapping_spec,
            ),
        )
        .await;
        let repeated = again
            .get("Key")
            .unwrap_or_else(|| panic!("case {case}: no Key in {again}"));
        assert_eq!(
            string(repeated, "KeyCheckValue"),
            expected,
            "case {case}: the same token must unwrap the same material again, got {repeated}"
        );
        assert_ne!(
            string(repeated, "KeyArn"),
            string(&key, "KeyArn"),
            "case {case}: a second import is a second key, got {repeated}"
        );
    }
}

/// One row of the key cryptogram refusal table: a payload, the token it is offered under,
/// and the refusal the pair earns.
struct CryptogramRefusal<'a> {
    case: &'a str,
    /// `WrappedKeyCryptogram`, as some wrapping key sealed it.
    cryptogram: &'a str,
    /// The `ImportToken` the request names.
    import_token: &'a str,
    /// The `WrappingSpec` the request names, if any.
    wrapping_spec: Option<&'a str>,
    /// The modelled error the refusal carries in `__type`.
    expected_code: &'a str,
    /// Its message, where the class has one sentence of its own.
    expected_message: Option<&'a str>,
}

/// RULE: a key cryptogram that does not unwrap to a key under the import token the request
/// names is refused rather than stored — with the sentence this service refuses an invalid
/// payload with when the token names a key pair, and as a resource that does not exist when
/// the token names none.
///
/// The rows span every way the pair can fail to match: the token, the wrapping key behind
/// it, the scheme the payload was produced under, and the key the payload yields.
#[tokio::test]
async fn import_key_refuses_a_key_cryptogram_its_import_token_does_not_unwrap() {
    let router = router();
    let parameters = ok_call(
        &router,
        "GetParametersForImport",
        &key_cryptogram_parameters("RSA_2048"),
    )
    .await;
    let token = string(&parameters, "ImportToken").to_string();
    let certificate = string(&parameters, "WrappingKeyCertificate").to_string();
    // A second set: its wrapping key is a different RSA key pair, and a cryptogram wrapped
    // under it does not unwrap under the first set's token.
    let other = ok_call(
        &router,
        "GetParametersForImport",
        &key_cryptogram_parameters("RSA_2048"),
    )
    .await;
    // A set of the OTHER key material type an import token is issued for.
    let tr34 = ok_call(
        &router,
        "GetParametersForImport",
        &json!({"KeyMaterialType": "TR34_KEY_BLOCK", "WrappingKeyAlgorithm": "RSA_2048"}),
    )
    .await;

    let material = cryptogram_material(24);
    let wrapped = wrap_cryptogram(
        "the refusals",
        "WrappingKeyCertificate",
        &certificate,
        "RSA_OAEP_SHA_256",
        &material,
    );
    let foreign = wrap_cryptogram(
        "another wrapping key",
        "WrappingKeyCertificate",
        string(&other, "WrappingKeyCertificate"),
        "RSA_OAEP_SHA_256",
        &material,
    );
    let under_sha512 = wrap_cryptogram(
        "another wrapping spec",
        "WrappingKeyCertificate",
        &certificate,
        "RSA_OAEP_SHA_512",
        &material,
    );
    let short = wrap_cryptogram(
        "a shorter key",
        "WrappingKeyCertificate",
        &certificate,
        "RSA_OAEP_SHA_256",
        &cryptogram_material(16),
    );
    let for_tr34 = wrap_cryptogram(
        "a TR-34 token",
        "WrappingKeyCertificate",
        string(&tr34, "WrappingKeyCertificate"),
        "RSA_OAEP_SHA_256",
        &material,
    );
    // A token that satisfies the modelled `^(import-token-[0-9a-zA-Z]{16,64})?$` and that
    // no call of this service issued.
    let unissued = "import-token-0123456789abcdef";

    let rows = [
        CryptogramRefusal {
            case: "a token no call of this service issued",
            cryptogram: &wrapped,
            import_token: unissued,
            wrapping_spec: Some("RSA_OAEP_SHA_256"),
            expected_code: "ResourceNotFoundException",
            expected_message: None,
        },
        CryptogramRefusal {
            case: "a cryptogram wrapped under another token's wrapping key",
            cryptogram: &foreign,
            import_token: &token,
            wrapping_spec: Some("RSA_OAEP_SHA_256"),
            expected_code: "ValidationException",
            expected_message: Some(KEY_BLOCK_INVALID),
        },
        CryptogramRefusal {
            case: "a wrapping spec the cryptogram was not produced under",
            cryptogram: &under_sha512,
            import_token: &token,
            wrapping_spec: Some("RSA_OAEP_SHA_256"),
            expected_code: "ValidationException",
            expected_message: Some(KEY_BLOCK_INVALID),
        },
        CryptogramRefusal {
            case: "material the declared algorithm is longer than",
            cryptogram: &short,
            import_token: &token,
            wrapping_spec: Some("RSA_OAEP_SHA_256"),
            expected_code: "ValidationException",
            expected_message: Some(KEY_BLOCK_INVALID),
        },
        CryptogramRefusal {
            case: "a token issued for another key material type",
            cryptogram: &for_tr34,
            import_token: string(&tr34, "ImportToken"),
            wrapping_spec: Some("RSA_OAEP_SHA_256"),
            expected_code: "ValidationException",
            expected_message: None,
        },
    ];

    for row in &rows {
        let CryptogramRefusal {
            case,
            cryptogram,
            import_token,
            wrapping_spec,
            expected_code,
            expected_message,
        } = row;
        let body = import_cryptogram_body(
            json!({
                "KeyUsage": KEK_USAGE,
                "KeyClass": "SYMMETRIC_KEY",
                "KeyAlgorithm": "TDES_3KEY",
                "KeyModesOfUse": {"Wrap": true, "Unwrap": true},
            }),
            cryptogram,
            import_token,
            *wrapping_spec,
        );
        let (status, parsed) = call(&router, "ImportKey", &body).await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {case}: expected {CLIENT_ERROR_STATUS}, got {status} {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            *expected_code,
            "case {case}: expected {expected_code}, got {parsed}"
        );
        if let Some(expected_message) = expected_message {
            assert_eq!(
                error_message(&parsed),
                *expected_message,
                "case {case}: expected the message {expected_message:?}, got {parsed}"
            );
        }
        // Nothing is stored for a refused import: the token names no key that came in
        // under it.
        assert!(
            parsed.get("Key").is_none(),
            "case {case}: a refused import answers no Key, got {parsed}"
        );
    }

    // The refusal for a token nothing issued names the member that carried it.
    let (_, parsed) = call(
        &router,
        "ImportKey",
        &import_cryptogram_body(
            json!({
                "KeyUsage": KEK_USAGE,
                "KeyClass": "SYMMETRIC_KEY",
                "KeyAlgorithm": "TDES_3KEY",
                "KeyModesOfUse": {"Wrap": true, "Unwrap": true},
            }),
            &wrapped,
            unissued,
            Some("RSA_OAEP_SHA_256"),
        ),
    )
    .await;
    assert_eq!(
        parsed.get("ResourceId").and_then(Value::as_str),
        Some("ImportToken"),
        "case an unissued token: expected the refusal to name the ImportToken member, got {parsed}"
    );
}

/// RULE: a wrapping key identifier that RESOLVES and resolves to a NULL key — an alias the
/// registry holds whose binding is unset — is a validation failure naming the null
/// identifier, while an identifier that resolves to no alias and no key at all is the
/// resource that is not there; and neither refusal binds anything to the alias it named.
///
/// The two are different answers because they are different mistakes: an alias bound to
/// nothing is a configuration the caller fixes by binding it (`KeyArn` is optional on
/// `CreateAlias`, and `UpdateAlias` naming no key removes a binding, so the state is
/// reachable), while a key that is not there is a provision-or-retry path.
///
/// The rows span every form the modelled `KeyArnOrKeyAliasType` admits — a bare alias name,
/// an alias ARN, and a key ARN — against both resolutions.
#[tokio::test]
async fn an_import_tells_a_wrapping_key_that_is_null_from_one_that_is_not_there() {
    let router = router();
    let region = crate::key_lifecycle::REGION;
    let account = ::engine::EMULATOR_ACCOUNT_ID;
    // A block of the form the modelled `Tr31WrappedKeyBlock` admits (56..9984 characters of
    // `[0-9a-zA-Z]`): the refusals below are decided on the identifier, before any material
    // is read, so what this carries never reaches a cipher.
    let block = format!("D0144D0AB00E0000{}", "FEDCBA9876543210".repeat(8));

    // An alias the registry holds, bound to no key.
    let unbound = "alias/import-wrap-unbound";
    let created = ok_call(&router, "CreateAlias", &json!({"AliasName": unbound})).await;
    assert!(
        created["Alias"].get("KeyArn").is_none(),
        "setup: the alias must be created bound to no key, got {created}"
    );

    // (case, the identifier the material names, the error code, the prose it carries)
    let cases: Vec<(&str, String, &str, String)> = vec![
        (
            "an alias the registry holds that is bound to no key",
            unbound.to_string(),
            "ValidationException",
            format!("Alias {unbound} does not have a KeyArn assigned to it."),
        ),
        (
            "the alias ARN of that same unbound name",
            format!("arn:aws:payment-cryptography:{region}:{account}:{unbound}"),
            "ValidationException",
            format!("Alias {unbound} does not have a KeyArn assigned to it."),
        ),
        (
            "an alias name the registry does not hold at all",
            "alias/import-wrap-absent".to_string(),
            "ResourceNotFoundException",
            String::new(),
        ),
        (
            "the alias ARN of a name the registry does not hold",
            format!("arn:aws:payment-cryptography:{region}:{account}:alias/import-wrap-gone"),
            "ResourceNotFoundException",
            String::new(),
        ),
        (
            "a key ARN no key was ever minted under",
            format!("arn:aws:payment-cryptography:{region}:{account}:key/neverminted00000"),
            "ResourceNotFoundException",
            String::new(),
        ),
    ];

    for (case, identifier, expected_code, expected_message) in &cases {
        let (status, parsed) = call(&router, "ImportKey", &import_tr31_body(identifier, &block)).await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, *expected_code),
            "case {case}: expected {expected_code}, got {status} {parsed}"
        );
        if expected_message.is_empty() {
            // The not-found refusal declares no prose member at all; what it names is the
            // subject it could not locate.
            assert_eq!(
                parsed.get("ResourceId").and_then(Value::as_str),
                Some(identifier.as_str()),
                "case {case}: expected the refusal to name the subject it could not locate, \
                 got {parsed}"
            );
        } else {
            assert_eq!(
                error_message(&parsed),
                *expected_message,
                "case {case}: expected the validation sentence, got {parsed}"
            );
        }
    }

    // Nothing the refused imports named was bound: the alias is still the unbound name the
    // create registered, and no key answers for it.
    let read = ok_call(&router, "GetAlias", &json!({"AliasName": unbound})).await;
    assert_eq!(
        read.get("Alias"),
        Some(&json!({"AliasName": unbound})),
        "a refused import binds nothing to the alias it named, got {read}"
    );
}
