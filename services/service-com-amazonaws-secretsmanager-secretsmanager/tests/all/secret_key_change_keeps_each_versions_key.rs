// SPDX-License-Identifier: CC0-1.0

//! Pointing a secret at another KMS key re-wraps the versions the key member names: the
//! ones carrying `AWSCURRENT`, `AWSPENDING` or `AWSPREVIOUS` are opened under the key
//! holding them and sealed again under the new one, in place, and every other version stays
//! where it is.
//!
//! THE RULE these tables assert: `KmsKeyId` names "the KMS key that Secrets Manager uses to
//! encrypt new secret versions as well as any existing versions with the staging labels
//! AWSCURRENT, AWSPENDING, or AWSPREVIOUS" (`UpdateSecretRequest$KmsKeyId`, this service's
//! Smithy model), so a key change covers exactly those three and nothing else about the
//! secret: it mints no version, disturbs no staging label, and leaves every version's bytes
//! readable. What follows from it, and is what a caller rolling a secret onto a new key
//! depends on: once the change is made, the NEW key decides every read of those versions,
//! so disabling it refuses them and disabling the key they came from no longer does — the
//! old key is no longer needed. A version no reserved label names is not covered, so its
//! read goes on depending on the key it was written under.
//!
//! The rows span what the rule generalises over rather than one recorded request: the FORM
//! the update names the new key in (key ARN, bare key id, alias name, alias ARN — "the
//! ARN, key ID, or alias of the KMS key"), the member and size of the value each version
//! holds (a short string, a JSON document, a long string, a binary blob, a one-byte blob),
//! the LABEL a version carries (each of the three the service moves itself, and a
//! deprecated version under none of them), the DIRECTION the change goes in (from a
//! customer managed key, and from the Amazon Web Services managed key, which holds its
//! values as sent), and WHICH write stores the version that comes after the change
//! (`PutSecretValue`, and an `UpdateSecret` carrying a value).
//!
//! KMS is mounted beside Secrets Manager on ONE engine, so every key below is a real key
//! minted through KMS's own operations and every state change is made through them too;
//! the harness is the one [`crate::secret_kms_key_state`] builds.

use serde_json::{json, Value};

use crate::secret_kms_key_state::{
    assert_relays_kms, create_body, value_body, version_count, version_id_of, Emulator,
    DECRYPTION_SENTENCE,
};
use crate::secret_lifecycle::ValueCase;

/// The state of a key KMS will not perform a cryptographic operation with that these cases
/// retire a key by, and the sentence KMS refuses such a call with — what the read refusals
/// below relay.
const DISABLED_CODE: &str = "DisabledException";
const DISABLED_PHRASE: &str = "is disabled.";

/// The three staging labels the service itself moves, which are the versions AWS documents
/// a key change as covering (`UpdateSecretRequest$KmsKeyId`, this service's Smithy model).
const AWSCURRENT: &str = "AWSCURRENT";
const AWSPREVIOUS: &str = "AWSPREVIOUS";
const AWSPENDING: &str = "AWSPENDING";

/// Which form of `KmsKeyId` an update names the new key in: "the ARN, key ID, or alias of
/// the KMS key" (`UpdateSecretRequest$KmsKeyId`, this service's Smithy model), with an
/// alias in both spellings KMS accepts for one.
#[derive(Clone, Copy, Debug)]
enum KeyForm {
    KeyArn,
    KeyId,
    AliasName,
    AliasArn,
}

/// Every form, with the label each case reports itself under.
const KEY_FORMS: [(&str, KeyForm); 4] = [
    ("the key ARN", KeyForm::KeyArn),
    ("the bare key id", KeyForm::KeyId),
    ("the alias name", KeyForm::AliasName),
    ("the alias ARN", KeyForm::AliasArn),
];

/// One row of the value table: what the labelled versions hold, which the envelope is the
/// same for and so has to survive the re-wrap byte for byte, beside the deprecated version
/// no key change covers.
struct ValueRow {
    label: &'static str,
    deprecated: ValueCase,
    previous: ValueCase,
    current: ValueCase,
    pending: ValueCase,
}

/// The value table: the member and the size of what each version holds.
fn value_rows() -> Vec<ValueRow> {
    vec![
        ValueRow {
            label: "short strings",
            deprecated: ValueCase::string("the deprecated value", "value-nobody-labels"),
            previous: ValueCase::string("the superseded value", "value-under-the-first-key"),
            current: ValueCase::string("the current value", "s3cr3t"),
            pending: ValueCase::string("the candidate value", "candidate"),
        },
        ValueRow {
            label: "a JSON document and a long string",
            deprecated: ValueCase::string("the deprecated value", "value-nobody-labels"),
            previous: ValueCase::string("the superseded value", "value-under-the-first-key"),
            current: ValueCase::string(
                "a JSON document",
                json!({"username": "admin", "password": "p@ssw0rd", "host": "db.internal"})
                    .to_string(),
            ),
            // Larger than one AES block and not a multiple of it, so the ciphertext is not
            // a single block however the AEAD pads.
            pending: ValueCase::string("a long string", "x".repeat(1_000)),
        },
        ValueRow {
            label: "binary blobs",
            deprecated: ValueCase::binary("a deprecated blob", vec![0x01, 0x02, 0x03]),
            previous: ValueCase::string("the superseded value", "value-under-the-first-key"),
            current: ValueCase::binary("a binary blob", (0u8..=255).cycle().take(300).collect()),
            pending: ValueCase::binary("a one-byte blob", vec![0x00]),
        },
    ]
}

#[tokio::test]
async fn a_key_change_re_wraps_every_labelled_version_under_the_new_key() {
    for (form_index, (form_label, form)) in KEY_FORMS.into_iter().enumerate() {
        for (row_index, row) in value_rows().into_iter().enumerate() {
            let case = format!("named by {form_label}, holding {}", row.label);
            let emulator = Emulator::new();
            let (first_key, _) = emulator.create_key(&case).await;
            let (second_key, second_key_id) = emulator.create_key(&case).await;
            let alias = format!("alias/kept-{form_index}-{row_index}");
            emulator
                .kms_ok(
                    "CreateAlias",
                    &json!({"AliasName": alias.clone(), "TargetKeyId": second_key_id.clone()}),
                    &case,
                )
                .await;
            let named_key = match form {
                KeyForm::KeyArn => second_key.clone(),
                KeyForm::KeyId => second_key_id.clone(),
                KeyForm::AliasName => alias.clone(),
                KeyForm::AliasArn => alias_arn_of(&second_key, &alias, &case),
            };
            let name = format!("kept-{form_index}-{row_index}");

            // Four versions under the FIRST key: a deprecated one no staging label names,
            // and one for each label the service moves — AWSPREVIOUS and AWSCURRENT from
            // writes of a value, and AWSPENDING from a write that stakes the label a
            // rotation stages.
            let deprecated_id = version_id_of(
                &emulator
                    .sm_ok(
                        "CreateSecret",
                        &create_body(&name, Some(&first_key), &row.deprecated),
                        &case,
                    )
                    .await,
                &case,
            );
            let previous_id = version_id_of(
                &emulator
                    .sm_ok(
                        "PutSecretValue",
                        &value_body(&name, &row.previous, &[]),
                        &case,
                    )
                    .await,
                &case,
            );
            let current_id = version_id_of(
                &emulator
                    .sm_ok("PutSecretValue", &value_body(&name, &row.current, &[]), &case)
                    .await,
                &case,
            );
            let pending_id = version_id_of(
                &emulator
                    .sm_ok(
                        "PutSecretValue",
                        &value_body(&name, &row.pending, &[AWSPENDING]),
                        &case,
                    )
                    .await,
                &case,
            );
            let staged_before = emulator
                .sm_ok("DescribeSecret", &json!({"SecretId": name.clone()}), &case)
                .await["VersionIdsToStages"]
                .clone();
            let count_before = version_count(&emulator, &name, &case).await;

            // The key change itself, carrying no value at all.
            let updated = emulator
                .sm_ok(
                    "UpdateSecret",
                    &json!({"SecretId": name.clone(), "KmsKeyId": named_key.clone()}),
                    &case,
                )
                .await;
            // "If Secrets Manager created a new version of the secret during this
            // operation, then VersionId contains the unique identifier of the new version."
            // (`UpdateSecretResponse$VersionId`, this service's Smithy model.) A key change
            // stores no value, so it creates none.
            assert!(
                updated.get("VersionId").is_none_or(Value::is_null),
                "case {case:?}: expected the key change to create no version, got {updated}"
            );
            let described = emulator
                .sm_ok("DescribeSecret", &json!({"SecretId": name.clone()}), &case)
                .await;
            assert_eq!(
                described.get("KmsKeyId").and_then(Value::as_str),
                Some(named_key.as_str()),
                "case {case:?}: expected the secret to name the key it was pointed at, got \
                 {described}"
            );
            assert_eq!(
                described["VersionIdsToStages"], staged_before,
                "case {case:?}: expected the key change to disturb no staging label, got \
                 {described}"
            );
            assert_eq!(
                version_count(&emulator, &name, &case).await,
                count_before,
                "case {case:?}: expected the key change to mint no version"
            );

            // With the key the versions came FROM disabled, every version a staging label
            // names still reads back: the change re-wrapped each of them onto the key the
            // secret is now on, so the old key is no longer needed.
            emulator
                .kms_ok("DisableKey", &json!({"KeyId": first_key.clone()}), &case)
                .await;
            for (version_id, value) in [
                (&previous_id, &row.previous),
                (&current_id, &row.current),
                (&pending_id, &row.pending),
            ] {
                value.assert_round_trip(
                    &emulator
                        .sm_ok(
                            "GetSecretValue",
                            &json!({"SecretId": name.clone(), "VersionId": version_id.clone()}),
                            &case,
                        )
                        .await,
                    &case,
                );
            }
            for (stage, value) in [
                (AWSCURRENT, &row.current),
                (AWSPREVIOUS, &row.previous),
                (AWSPENDING, &row.pending),
            ] {
                value.assert_round_trip(
                    &emulator
                        .sm_ok(
                            "GetSecretValue",
                            &json!({"SecretId": name.clone(), "VersionStage": stage}),
                            &case,
                        )
                        .await,
                    &case,
                );
            }
            // The deprecated version is not one the key member names, so it stayed where it
            // was: the key it was written under is still the one its read depends on.
            let (code, message) = emulator
                .sm_err(
                    "GetSecretValue",
                    &json!({"SecretId": name.clone(), "VersionId": deprecated_id.clone()}),
                    &case,
                )
                .await;
            assert_eq!(
                code, "DecryptionFailure",
                "case {case:?}: expected the read of the deprecated {deprecated_id} to depend \
                 on the key it was written under, got {code} with {message:?}"
            );
            assert_relays_kms(
                &message,
                DECRYPTION_SENTENCE,
                DISABLED_CODE,
                DISABLED_PHRASE,
                &case,
            );
            assert!(
                message.contains(&first_key),
                "case {case:?}: expected the refusal to relay a refusal of the key the \
                 deprecated version was written under, {first_key}, got {message:?}"
            );

            // And the key they were re-wrapped ONTO is the one their reads now depend on:
            // it is the only key whose state refuses them.
            emulator
                .kms_ok("EnableKey", &json!({"KeyId": first_key.clone()}), &case)
                .await;
            emulator
                .kms_ok("DisableKey", &json!({"KeyId": second_key.clone()}), &case)
                .await;
            row.deprecated.assert_round_trip(
                &emulator
                    .sm_ok(
                        "GetSecretValue",
                        &json!({"SecretId": name.clone(), "VersionId": deprecated_id.clone()}),
                        &case,
                    )
                    .await,
                &case,
            );
            for version_id in [&previous_id, &current_id, &pending_id] {
                let (code, message) = emulator
                    .sm_err(
                        "GetSecretValue",
                        &json!({"SecretId": name.clone(), "VersionId": version_id.clone()}),
                        &case,
                    )
                    .await;
                assert_eq!(
                    code, "DecryptionFailure",
                    "case {case:?}: expected the read of {version_id} to depend on the key it \
                     was re-wrapped onto, got {code} with {message:?}"
                );
                assert_relays_kms(
                    &message,
                    DECRYPTION_SENTENCE,
                    DISABLED_CODE,
                    DISABLED_PHRASE,
                    &case,
                );
                assert!(
                    message.contains(&second_key),
                    "case {case:?}: expected the refusal to relay a refusal of the key the \
                     version was re-wrapped onto, {second_key}, got {message:?}"
                );
            }
        }
    }
}

/// Which write stores the version that comes AFTER the key change — both of the writes that
/// store a value under the key the secret is on.
#[derive(Clone, Copy, Debug)]
enum LaterWrite {
    PutSecretValue,
    UpdateSecretWithAValue,
}

#[tokio::test]
async fn every_labelled_version_depends_on_the_key_the_change_named() {
    // The rows span the DIRECTION the change goes in — from a customer managed key, and
    // from the Amazon Web Services managed key a secret naming no key is on, which holds
    // its values as sent — crossed with the write that stores the later version.
    for (row_index, (direction, from_a_customer_key)) in [
        ("from a customer managed key", true),
        ("from the Amazon Web Services managed key", false),
    ]
    .into_iter()
    .enumerate()
    {
        for (write_index, later) in [
            LaterWrite::PutSecretValue,
            LaterWrite::UpdateSecretWithAValue,
        ]
        .into_iter()
        .enumerate()
        {
            let case = format!("{direction}, the later version written by {later:?}");
            let emulator = Emulator::new();
            let (first_key, _) = emulator.create_key(&case).await;
            let (second_key, _) = emulator.create_key(&case).await;
            let name = format!("after-the-change-{row_index}-{write_index}");

            let before = ValueCase::string("the value stored before the change", "before");
            let before_id = version_id_of(
                &emulator
                    .sm_ok(
                        "CreateSecret",
                        &create_body(
                            &name,
                            from_a_customer_key.then_some(first_key.as_str()),
                            &before,
                        ),
                        &case,
                    )
                    .await,
                &case,
            );
            emulator
                .sm_ok(
                    "UpdateSecret",
                    &json!({"SecretId": name.clone(), "KmsKeyId": second_key.clone()}),
                    &case,
                )
                .await;

            let after = ValueCase::string("the value stored after the change", "after");
            let after_id = match later {
                LaterWrite::PutSecretValue => version_id_of(
                    &emulator
                        .sm_ok("PutSecretValue", &value_body(&name, &after, &[]), &case)
                        .await,
                    &case,
                ),
                LaterWrite::UpdateSecretWithAValue => {
                    let mut body = json!({"SecretId": name.clone()});
                    if let (Value::Object(members), Value::Object(body)) =
                        (after.wire_members(), &mut body)
                    {
                        body.extend(members);
                    }
                    version_id_of(&emulator.sm_ok("UpdateSecret", &body, &case).await, &case)
                }
            };

            // Both versions are held under the NEW key — the one written after the change
            // by the write that stored it, and the one written before it by the re-wrap
            // the change made — so its state refuses both reads.
            emulator
                .kms_ok("DisableKey", &json!({"KeyId": second_key.clone()}), &case)
                .await;
            for (version_id, what) in [
                (&before_id, "stored before the change"),
                (&after_id, "written after the change"),
            ] {
                let (code, message) = emulator
                    .sm_err(
                        "GetSecretValue",
                        &json!({"SecretId": name.clone(), "VersionId": version_id.clone()}),
                        &case,
                    )
                    .await;
                assert_eq!(
                    code, "DecryptionFailure",
                    "case {case:?}: expected the version {what} to depend on the new key, got \
                     {code} with {message:?}"
                );
                assert!(
                    message.contains(&second_key),
                    "case {case:?}: expected the refusal to relay a refusal of the new key \
                     {second_key}, got {message:?}"
                );
            }

            // And the other way round: with the new key usable again, the key the first
            // version came from is no longer needed — disabling it refuses neither read.
            emulator
                .kms_ok("EnableKey", &json!({"KeyId": second_key.clone()}), &case)
                .await;
            emulator
                .kms_ok("DisableKey", &json!({"KeyId": first_key.clone()}), &case)
                .await;
            for (version_id, value) in [(&before_id, &before), (&after_id, &after)] {
                value.assert_round_trip(
                    &emulator
                        .sm_ok(
                            "GetSecretValue",
                            &json!({"SecretId": name.clone(), "VersionId": version_id.clone()}),
                            &case,
                        )
                        .await,
                    &case,
                );
            }
        }
    }
}

/// The ARN of `alias` at the endpoint `key_arn` names: an alias ARN is the key ARN's own
/// account and region with the alias as its resource
/// (`arn:aws:kms:<region>:<account>:alias/<name>`).
fn alias_arn_of(key_arn: &str, alias: &str, case: &str) -> String {
    let (account_scope, _) = key_arn
        .split_once(":key/")
        .unwrap_or_else(|| panic!("case {case:?}: {key_arn} is not a key ARN"));
    format!("{account_scope}:{alias}")
}
