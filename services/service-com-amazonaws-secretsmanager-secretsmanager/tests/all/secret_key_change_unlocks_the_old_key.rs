// SPDX-License-Identifier: CC0-1.0

//! A key change leaves the key the secret came FROM unneeded, end to end over the wire.
//!
//! THE RULE: `UpdateSecretRequest$KmsKeyId` names "the KMS key that Secrets Manager uses to
//! encrypt new secret versions as well as any existing versions with the staging labels
//! `AWSCURRENT`, `AWSPENDING`, or `AWSPREVIOUS`" (this service's Smithy model), so an update
//! that changes the key opens each of those versions under the key holding it and seals it
//! again under the one the update named, in place: the version reports the new key under
//! `SecretVersionsListEntry$KmsKeyIds`, and its value still reads back once the key it came
//! from can perform no cryptographic operation at all.
//!
//! The rows span what the rule generalises over: the FORM the update names the new key in
//! (a key of the account by ARN and by bare id, the Amazon Web Services managed key by its
//! alias, and that key by the empty string the model documents for it — "if you set this to
//! an empty string, Secrets Manager uses the Amazon Web Services managed key
//! aws/secretsmanager"), crossed with the value member each version holds.
//!
//! KMS is mounted beside Secrets Manager on ONE engine, so every key below is a real key
//! minted through KMS's own operations and disabled through them; the harness is the one
//! [`crate::secret_kms_key_state`] builds.

use serde_json::json;
use service_com_amazonaws_secretsmanager_secretsmanager::state::DEFAULT_KMS_KEY_ALIAS;

use crate::secret_kms_key_state::{create_body, value_body, version_id_of, Emulator};
use crate::secret_lifecycle::ValueCase;

/// The two staging labels the secrets below carry when the key change is made, both of them
/// among the three the key member names.
const AWSCURRENT: &str = "AWSCURRENT";
const AWSPREVIOUS: &str = "AWSPREVIOUS";

/// The keys every version of `secret_id` reports, by version id.
async fn reported_keys(emulator: &Emulator, secret_id: &str, case: &str) -> Vec<(String, Vec<String>)> {
    let listed = emulator
        .sm_ok(
            "ListSecretVersionIds",
            &json!({"SecretId": secret_id, "IncludeDeprecated": true}),
            case,
        )
        .await;
    listed["Versions"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no Versions in {listed}"))
        .iter()
        .map(|entry| {
            let version_id = entry["VersionId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no VersionId in {entry}"))
                .to_string();
            let keys = entry["KmsKeyIds"]
                .as_array()
                .cloned()
                .unwrap_or_else(|| panic!("case {case:?}: no KmsKeyIds in {entry}"))
                .iter()
                .map(|key| key.as_str().unwrap_or_default().to_string())
                .collect();
            (version_id, keys)
        })
        .collect()
}

/// RULE: every version a staging label of the service's own names is re-wrapped under the
/// key a change named, so it reports that key and its value is served after the key it came
/// from is disabled.
#[tokio::test]
async fn a_key_change_leaves_the_old_key_unneeded_for_every_labelled_version() {
    // (the case, the value the two versions hold, how the update names the new key, and the
    // key every labelled version must then report)
    let rows: [(&str, ValueCase, ValueCase, bool, &str); 4] = [
        (
            "onto a key of the account by its ARN",
            ValueCase::string("the superseded value", "first"),
            ValueCase::string("the current value", "second"),
            true,
            "arn",
        ),
        (
            "onto a key of the account by its bare id",
            ValueCase::string("the superseded value", "first"),
            ValueCase::binary("a binary blob", (0u8..=255).cycle().take(300).collect()),
            true,
            "id",
        ),
        (
            "onto the managed key by its alias",
            ValueCase::string("the superseded value", "first"),
            ValueCase::string(
                "a JSON document",
                json!({"username": "admin", "password": "p@ssw0rd"}).to_string(),
            ),
            false,
            "alias",
        ),
        (
            "onto the managed key by the empty string",
            ValueCase::string("the superseded value", "first"),
            ValueCase::string("the current value", "second"),
            false,
            "empty",
        ),
    ];

    for (index, (case, previous, current, onto_a_customer_key, form)) in rows.into_iter().enumerate()
    {
        let emulator = Emulator::new();
        let (held_under, _) = emulator.create_key(case).await;
        let (target_arn, target_id) = emulator.create_key(case).await;
        let name = format!("rewrapped-{index}");

        let previous_id = version_id_of(
            &emulator
                .sm_ok(
                    "CreateSecret",
                    &create_body(&name, Some(&held_under), &previous),
                    case,
                )
                .await,
            case,
        );
        let current_id = version_id_of(
            &emulator
                .sm_ok("PutSecretValue", &value_body(&name, &current, &[]), case)
                .await,
            case,
        );

        let (named, reported) = match form {
            "arn" => (target_arn.clone(), target_arn.clone()),
            "id" => (target_id.clone(), target_id.clone()),
            "alias" => (
                DEFAULT_KMS_KEY_ALIAS.to_string(),
                DEFAULT_KMS_KEY_ALIAS.to_string(),
            ),
            // "If you set this to an empty string, Secrets Manager uses the Amazon Web
            // Services managed key aws/secretsmanager" (`UpdateSecretRequest$KmsKeyId`),
            // which the secret and its versions then name by that key's own alias.
            _ => (String::new(), DEFAULT_KMS_KEY_ALIAS.to_string()),
        };
        emulator
            .sm_ok(
                "UpdateSecret",
                &json!({"SecretId": name.clone(), "KmsKeyId": named}),
                case,
            )
            .await;

        // Both versions the labels name report the key the change named.
        let keys = reported_keys(&emulator, &name, case).await;
        for version_id in [&previous_id, &current_id] {
            let held = keys
                .iter()
                .find(|(id, _)| id == version_id)
                .map(|(_, keys)| keys.clone());
            assert_eq!(
                held,
                Some(vec![reported.clone()]),
                "case {case:?}: expected the version {version_id} to report {reported:?}, got \
                 {keys:?}"
            );
        }

        // The key the versions came FROM is no longer needed: with it disabled, every one
        // of them still serves its value.
        emulator
            .kms_ok("DisableKey", &json!({"KeyId": held_under.clone()}), case)
            .await;
        for (version_id, value) in [(&previous_id, &previous), (&current_id, &current)] {
            value.assert_round_trip(
                &emulator
                    .sm_ok(
                        "GetSecretValue",
                        &json!({"SecretId": name.clone(), "VersionId": version_id.clone()}),
                        case,
                    )
                    .await,
                case,
            );
        }
        for (stage, value) in [(AWSCURRENT, &current), (AWSPREVIOUS, &previous)] {
            value.assert_round_trip(
                &emulator
                    .sm_ok(
                        "GetSecretValue",
                        &json!({"SecretId": name.clone(), "VersionStage": stage}),
                        case,
                    )
                    .await,
                case,
            );
        }

        // And where the change named a key of the account, that key is the one the reads
        // now depend on.
        if onto_a_customer_key {
            emulator
                .kms_ok("DisableKey", &json!({"KeyId": target_arn.clone()}), case)
                .await;
            let (code, message) = emulator
                .sm_err(
                    "GetSecretValue",
                    &json!({"SecretId": name.clone(), "VersionId": current_id.clone()}),
                    case,
                )
                .await;
            assert_eq!(
                code, "DecryptionFailure",
                "case {case:?}: expected the re-wrapped version to depend on the key it was \
                 sealed under, got {code} with {message:?}"
            );
            assert!(
                message.contains(&target_arn),
                "case {case:?}: expected the refusal to relay a refusal of {target_arn}, got \
                 {message:?}"
            );
        }
    }
}
