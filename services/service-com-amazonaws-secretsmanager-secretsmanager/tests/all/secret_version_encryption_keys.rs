// SPDX-License-Identifier: CC0-1.0

//! Which KMS key a secret version reports, end to end over the wire.
//!
//! Every case drives the real HTTP path — an `awsJson1_1` POST through the router's
//! `dispatch` — so these are the same bytes an SDK client sends. Nothing reaches into the
//! service's state struct: the key a version is held under is only ever read back through
//! `ListSecretVersionIds`, beside the key `DescribeSecret` reports for the secret itself.
//!
//! THE RULE: `SecretVersionsListEntry$KmsKeyIds` names the key THAT version's value is
//! held under, as the request that put it there named the key — in whichever of the forms
//! `KmsKeyId` accepts (key ARN, key id, alias) it was given. Pointing the secret at
//! another key names "the KMS key that Secrets Manager uses to encrypt new secret versions
//! as well as any existing versions with the staging labels `AWSCURRENT`, `AWSPENDING`, or
//! `AWSPREVIOUS`" (`UpdateSecretRequest$KmsKeyId`, this service's Smithy model), so those
//! three versions are re-wrapped in place and report the key the change named, while a
//! version carrying none of them — a deprecated one, or one under a caller's own label
//! alone — stays where it is and goes on naming the key holding it. A version stored while
//! no key was named at all reports the default key's own token, which is the one case the
//! service has no identifier of the caller's to report. For a secret whose versions were
//! all stored under the key its configuration still names, what they report is the key
//! `DescribeSecret` answers.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_secretsmanager_secretsmanager::state::{
    DEFAULT_ENCRYPTION_KEY_ID, DEFAULT_KMS_KEY_ALIAS,
};
use service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::secret_kms_key_state::{create_body, value_body, version_id_of, Emulator};
use crate::secret_lifecycle::ValueCase;

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// A fresh emulator holding only this service, over its own engine.
fn emulator() -> MultiServiceRouter {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(EmulatedService::new(engine));
    router
}

/// One call that must be served, answering its payload.
///
/// A write this service models `ClientRequestToken` on carries one, named here when
/// the case did not name its own; see
/// `secret_client_request_token::with_staked_version`.
async fn ok(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let body = crate::secret_client_request_token::with_staked_version(operation, &body);
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("secretsmanager.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/\
                 secretsmanager/aws4_request, SignedHeaders=host;x-amz-date, Signature=deadbeef"
            ),
        )
        .body(::bytes::Bytes::from(
            ::serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = if response.body().is_empty() {
        Value::Null
    } else {
        ::serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must answer 200, got {status} with {payload}"
    );
    payload
}

/// The keys every version of `secret_id` reports, as one set of lists in listing order.
async fn reported_keys(router: &MultiServiceRouter, case: &str, secret_id: &str) -> Vec<Vec<String>> {
    ok(
        router,
        case,
        "ListSecretVersionIds",
        json!({ "SecretId": secret_id, "IncludeDeprecated": true }),
    )
    .await["Versions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            entry["KmsKeyIds"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|key| key.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .collect()
}

/// The key `DescribeSecret` reports for `secret_id`, or `None` for a secret that names none.
async fn configured_key(router: &MultiServiceRouter, case: &str, secret_id: &str) -> Option<String> {
    ok(
        router,
        case,
        "DescribeSecret",
        json!({ "SecretId": secret_id }),
    )
    .await["KmsKeyId"]
        .as_str()
        .map(str::to_string)
}

/// One row of the rekey table: the case, the `KmsKeyId` its `UpdateSecret` names (or none at
/// all), and the key the secret's configuration must then report.
type RekeyRow = (&'static str, Option<String>, Option<String>);

/// A key ARN of the form `KmsKeyId` documents, for a key of this account.
fn key_arn(key_id: &str) -> String {
    format!(
        "arn:aws:kms:{REGION}:{}:key/{key_id}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The id the `number`-th version this suite stakes is created under.
///
/// A write that stores a value has to NAME the version it creates, and
/// `ClientRequestToken` is `len 32..64` — so the token takes the 36-character form a UUID
/// has, which is the form the service's own ids take.
fn version_token(number: usize) -> String {
    format!("00000000-0000-0000-0000-{number:012}")
}

/// THE RULE over what a key change leaves a version reporting: the version the staging
/// label `AWSCURRENT` names is one of those the key member covers, so it is re-wrapped
/// under the key the update names and reports it.
///
/// The rows span what the rule generalises over: a secret re-keyed onto the Amazon Web
/// Services managed key by its alias, onto that key by the empty string the model documents
/// for it, onto another customer managed key by bare id and by ARN, and one whose update
/// names no key at all (so the secret stays on the key it was created with). Every row starts
/// from a secret created under a customer managed key, which is the state a key change is
/// made from.
#[tokio::test]
async fn the_current_version_reports_the_key_a_rekey_named() {
    let created_under = "1234abcd-12ab-34cd-56ef-1234567890ab";
    let another_key = "9876fedc-98fe-76dc-54ba-9876543210fe";
    let another_key_arn = key_arn(another_key);
    let rows: Vec<RekeyRow> = vec![
        (
            "re-keyed onto the managed key by its alias",
            Some(DEFAULT_KMS_KEY_ALIAS.to_string()),
            Some(DEFAULT_KMS_KEY_ALIAS.to_string()),
        ),
        (
            "re-keyed onto the managed key by the empty string",
            Some(String::new()),
            Some(DEFAULT_KMS_KEY_ALIAS.to_string()),
        ),
        (
            "re-keyed onto another key by its id",
            Some(another_key.to_string()),
            Some(another_key.to_string()),
        ),
        (
            "re-keyed onto another key by its ARN",
            Some(another_key_arn.clone()),
            Some(another_key_arn.clone()),
        ),
        (
            "an update that names no key",
            None,
            Some(created_under.to_string()),
        ),
    ];

    let router = emulator();
    for (number, (case, rekey_to, configured_after)) in rows.iter().enumerate() {
        let name = format!("rekey/{}", case.replace(' ', "-"));
        ok(
            &router,
            case,
            "CreateSecret",
            json!({
                "Name": name.clone(),
                "SecretString": "value-0",
                "KmsKeyId": created_under,
                "ClientRequestToken": version_token(number),
            }),
        )
        .await;
        let stored_under = vec![vec![created_under.to_string()]];
        assert_eq!(
            reported_keys(&router, case, &name).await,
            stored_under,
            "case {case:?}: a fresh secret's version reports the key it was created under"
        );

        let mut update = json!({
            "SecretId": name.clone(),
            "Description": "re-keyed in place",
        });
        if let Some(key) = rekey_to {
            update["KmsKeyId"] = json!(key);
        }
        ok(&router, case, "UpdateSecret", update).await;

        let reported = keys_after_rekey(configured_after.as_deref());
        assert_eq!(
            reported_keys(&router, case, &name).await,
            reported,
            "case {case:?}: expected the current version to report {reported:?}"
        );
        // The secret's own configuration is the key the NEXT version will be stored
        // under, and the key its labelled versions are now held under.
        assert_eq!(
            configured_key(&router, case, &name).await.as_deref(),
            configured_after.as_deref(),
            "case {case:?}: expected DescribeSecret to report {configured_after:?}"
        );
    }
}

/// What the one labelled version of a secret re-keyed onto `configured_after` reports: the
/// key the secret now names, which is the key the re-wrap sealed it under.
fn keys_after_rekey(configured_after: Option<&str>) -> Vec<Vec<String>> {
    vec![vec![configured_after
        .unwrap_or(DEFAULT_ENCRYPTION_KEY_ID)
        .to_string()]]
}

/// THE RULE's one exception: a secret whose configuration names NO key reports the default
/// key's own token over every version it holds — the one case the service has no identifier
/// of the caller's to report — and an update that gives the secret a key of its own
/// re-wraps the versions its staging labels name onto it.
#[tokio::test]
async fn only_a_secret_that_names_no_key_reports_the_default_key_token() {
    let router = emulator();
    let case = "a secret created with no key";
    let name = "rekey/no-key-at-first";
    ok(
        &router,
        case,
        "CreateSecret",
        json!({
            "Name": name,
            "SecretString": "value-0",
            "ClientRequestToken": version_token(0),
        }),
    )
    .await;
    ok(
        &router,
        case,
        "PutSecretValue",
        json!({
            "SecretId": name,
            "SecretString": "value-1",
            "ClientRequestToken": version_token(1),
        }),
    )
    .await;
    assert_eq!(
        reported_keys(&router, case, name).await,
        vec![
            vec![DEFAULT_ENCRYPTION_KEY_ID.to_string()],
            vec![DEFAULT_ENCRYPTION_KEY_ID.to_string()],
        ],
        "case {case:?}: every version of a secret that names no key reports the default token"
    );
    assert_eq!(
        configured_key(&router, case, name).await,
        None,
        "case {case:?}: such a secret reports no KmsKeyId of its own"
    );

    let case = "the same secret given a key of its own";
    let given = "alias/my-secrets";
    ok(
        &router,
        case,
        "UpdateSecret",
        json!({ "SecretId": name, "KmsKeyId": given }),
    )
    .await;
    assert_eq!(
        reported_keys(&router, case, name).await,
        vec![vec![given.to_string()], vec![given.to_string()]],
        "case {case:?}: the versions the staging labels name are re-wrapped onto the key \
         the update named"
    );
    assert_eq!(
        configured_key(&router, case, name).await.as_deref(),
        Some(given),
        "case {case:?}: the secret itself is on the key the update named"
    );
    // The next version stored IS under that key, which is what the secret's
    // configuration decides.
    ok(
        &router,
        case,
        "PutSecretValue",
        json!({
            "SecretId": name,
            "SecretString": "value-2",
            "ClientRequestToken": version_token(2),
        }),
    )
    .await;
    assert_eq!(
        reported_keys(&router, case, name).await,
        vec![
            vec![given.to_string()],
            vec![given.to_string()],
            vec![given.to_string()],
        ],
        "case {case:?}: every version of the secret now names that key"
    );
}

// --- the key a version of its OWN -------------------------------------------------
//
// The cases below mount KMS beside Secrets Manager on one engine (the harness
// `crate::secret_kms_key_state` builds), so every key named is a real key minted through
// KMS's own operations and every version really is sealed under the key it reports.

/// The staging label a rotation stakes, one of the three the service itself moves — the
/// labels AWS documents a key change as covering (`UpdateSecretRequest$KmsKeyId`, this
/// service's Smithy model).
const AWSPENDING: &str = "AWSPENDING";

/// A staging label a CALLER attaches, which is none of those three — a version under it
/// alone is not one the key member covers.
const CALLER_LABEL: &str = "ANALYTICS";

/// Every version of `secret_id` with the keys it reports, deprecated versions included,
/// read back through `ListSecretVersionIds` over the wire.
async fn keys_by_version(
    emulator: &Emulator,
    secret_id: &str,
    case: &str,
) -> BTreeMap<String, Vec<String>> {
    let listed = emulator
        .sm_ok(
            "ListSecretVersionIds",
            &json!({"SecretId": secret_id, "IncludeDeprecated": true}),
            case,
        )
        .await;
    let versions = listed["Versions"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no Versions in {listed}"));
    versions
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
                .map(|key| {
                    key.as_str()
                        .unwrap_or_else(|| panic!("case {case:?}: {key} is not a key reference"))
                        .to_string()
                })
                .collect();
            (version_id, keys)
        })
        .collect()
}

/// One write of a value, answering the id of the version it created.
async fn write(
    emulator: &Emulator,
    name: &str,
    case: &str,
    value: &'static str,
    stages: &[&str],
) -> String {
    version_id_of(
        &emulator
            .sm_ok(
                "PutSecretValue",
                &value_body(name, &ValueCase::string("a stored value", value), stages),
                case,
            )
            .await,
        case,
    )
}

#[tokio::test]
async fn a_key_change_re_wraps_the_versions_its_labels_name_and_leaves_the_others() {
    let emulator = Emulator::new();
    let setup = "two customer managed keys";
    let (first_key, _) = emulator.create_key(setup).await;
    let (second_key, second_key_id) = emulator.create_key(setup).await;

    // The rows span what the rule generalises over rather than one recorded request: the
    // FORM the update names the new key in (key ARN, bare key id, the managed key's
    // alias, and the empty string the model documents for that key — "if you set this to
    // an empty string, Secrets Manager uses the Amazon Web Services managed key
    // aws/secretsmanager", `UpdateSecretRequest$KmsKeyId`), the DIRECTION the change goes
    // in (from a customer managed key, and from the managed key a secret naming no key is
    // on), and an update that names no key at all.
    let rows: Vec<(&str, Option<String>, Option<String>)> = vec![
        (
            "onto another key by its ARN",
            Some(first_key.clone()),
            Some(second_key.clone()),
        ),
        (
            "onto another key by its bare id",
            Some(first_key.clone()),
            Some(second_key_id.clone()),
        ),
        (
            "onto the managed key by its alias",
            Some(first_key.clone()),
            Some(DEFAULT_KMS_KEY_ALIAS.to_string()),
        ),
        (
            "onto the managed key by the empty string",
            Some(first_key.clone()),
            Some(String::new()),
        ),
        (
            "from the managed key onto a customer managed key",
            None,
            Some(second_key.clone()),
        ),
        (
            "an update that names no key at all",
            Some(first_key.clone()),
            None,
        ),
        ("a secret that never named a key", None, None),
    ];

    for (row_index, (case, created_under, rekey_to)) in rows.iter().enumerate() {
        let name = format!("per-version-{row_index}");
        // What every version reports before the update: the key the create named, or the
        // default key's own token for a secret that named none.
        let expected_before = created_under
            .clone()
            .unwrap_or_else(|| DEFAULT_ENCRYPTION_KEY_ID.to_string());

        // Five writes, leaving one version in each position the rule distinguishes:
        // deprecated, AWSPREVIOUS, AWSCURRENT, a caller's own label, and AWSPENDING.
        let deprecated = version_id_of(
            &emulator
                .sm_ok(
                    "CreateSecret",
                    &create_body(
                        &name,
                        created_under.as_deref(),
                        &ValueCase::string("the created value", "value-one"),
                    ),
                    case,
                )
                .await,
            case,
        );
        let previous = write(&emulator, &name, case, "value-two", &[]).await;
        let current = write(&emulator, &name, case, "value-three", &[]).await;
        let caller_labelled = write(&emulator, &name, case, "value-four", &[CALLER_LABEL]).await;
        let pending = write(&emulator, &name, case, "value-five", &[AWSPENDING]).await;

        let before = keys_by_version(&emulator, &name, case).await;
        for version in [&deprecated, &previous, &current, &caller_labelled, &pending] {
            assert_eq!(
                before.get(version),
                Some(&vec![expected_before.clone()]),
                "case {case:?}: expected the version {version} to report the key it was \
                 stored under, {expected_before:?}, got {before:?}"
            );
        }

        let mut update = json!({"SecretId": name.clone()});
        match rekey_to {
            Some(key) => update["KmsKeyId"] = json!(key),
            // A row that names no key still updates SOMETHING, so it changes a detail
            // that has nothing to do with the key.
            None => update["Description"] = json!("updated without naming a key"),
        }
        emulator.sm_ok("UpdateSecret", &update, case).await;

        let after = keys_by_version(&emulator, &name, case).await;
        // The versions the three reserved labels name are re-wrapped under the key the
        // update points the secret at — in the form the update named it, the empty string
        // naming the managed key by its alias — and every other version stays sealed
        // under, and naming, the key holding it.
        let expected_after = match rekey_to {
            None => expected_before.clone(),
            Some(key) if key.is_empty() => DEFAULT_KMS_KEY_ALIAS.to_string(),
            Some(key) => key.clone(),
        };
        for version in [&previous, &current, &pending] {
            assert_eq!(
                after.get(version),
                Some(&vec![expected_after.clone()]),
                "case {case:?}: expected the labelled version {version} to report \
                 {expected_after:?}, got {after:?}"
            );
        }
        for version in [&deprecated, &caller_labelled] {
            assert_eq!(
                after.get(version),
                Some(&vec![expected_before.clone()]),
                "case {case:?}: expected the version {version}, which no reserved label \
                 names, to keep {expected_before:?}, got {after:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_deprecated_versions_key_is_the_one_in_force_when_it_was_stored() {
    // A deprecated version's key is its OWN HISTORY: no staging label names it, so no key
    // change reaches it, and two key changes with writes between them leave the secret's
    // versions on different keys.
    let emulator = Emulator::new();
    let case = "two key changes over a version history";
    let (first_key, _) = emulator.create_key(case).await;
    let (second_key, _) = emulator.create_key(case).await;
    let name = "per-version-history";

    let stored_under_first = version_id_of(
        &emulator
            .sm_ok(
                "CreateSecret",
                &create_body(
                    name,
                    Some(&first_key),
                    &ValueCase::string("the created value", "value-one"),
                ),
                case,
            )
            .await,
        case,
    );
    // The first change re-wraps that version, which `AWSCURRENT` names, and points the
    // secret at the second key.
    emulator
        .sm_ok(
            "UpdateSecret",
            &json!({"SecretId": name, "KmsKeyId": second_key.clone()}),
            case,
        )
        .await;
    // Two writes under the second key, the second of which deprecates the created
    // version.
    let deprecated = write(&emulator, name, case, "value-two", &[]).await;
    let also_stored_under_second = write(&emulator, name, case, "value-three", &[]).await;
    // An update that stores a value AND names the first key again: it mints a version
    // under that key and re-wraps the versions the labels name onto it, leaving the
    // deprecated one on the key that holds it.
    let minted = version_id_of(
        &emulator
            .sm_ok(
                "UpdateSecret",
                &json!({
                    "SecretId": name,
                    "SecretString": "value-four",
                    "KmsKeyId": first_key.clone(),
                }),
                case,
            )
            .await,
        case,
    );

    let reported = keys_by_version(&emulator, name, case).await;
    for (version, expected) in [
        (&stored_under_first, &second_key),
        (&deprecated, &first_key),
        (&also_stored_under_second, &first_key),
        (&minted, &first_key),
    ] {
        assert_eq!(
            reported.get(version),
            Some(&vec![expected.clone()]),
            "case {case:?}: expected the version {version} to report {expected:?}, got \
             {reported:?}"
        );
    }
    // The secret's own configuration and the version `AWSCURRENT` names cannot disagree
    // about the key in force now: that version was minted by the call that set it.
    let described = emulator
        .sm_ok("DescribeSecret", &json!({"SecretId": name}), case)
        .await;
    assert_eq!(
        described["KmsKeyId"].as_str(),
        Some(first_key.as_str()),
        "case {case:?}: expected DescribeSecret to name the key the current version is \
         held under, got {described}"
    );
}
