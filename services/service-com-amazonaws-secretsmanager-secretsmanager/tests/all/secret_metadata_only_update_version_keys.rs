// SPDX-License-Identifier: CC0-1.0

//! What an `UpdateSecret` that stores no value leaves behind in a secret's version
//! list, driven end to end over the wire through the router.
//!
//! THE RULE: an update that carries neither `SecretString` nor `SecretBinary` mints no
//! version — "If Secrets Manager created a new version of the secret during this
//! operation, then VersionId contains the unique identifier of the new version"
//! (`UpdateSecretResponse$VersionId`, this service's Smithy model) — so the secret goes
//! on holding exactly the versions it held, each still carrying the staging labels it
//! carried, and each still reporting under `SecretVersionsListEntry$KmsKeyIds` the key
//! its value is held under: the key the write that stored it named, in the form it was
//! named, and the service's own default-key TOKEN where that write named no key at all,
//! which is the one case the service has no identifier of the caller's to report.
//!
//! The rows span what the rule generalises over: the form the key was named in at create
//! (not at all, the Amazon Web Services managed key by its alias, a key of the secret's
//! own by bare id, and the same key by ARN) crossed with what the metadata-only update
//! says (a description, an emptied description, and nothing at all beside the members
//! every update carries). The control in each row is an update that DOES carry a value:
//! it mints a version, which is how a reader can tell a version list that was left alone
//! from one that was never written to.

use serde_json::{json, Value};
use service_com_amazonaws_secretsmanager_secretsmanager::state::{
    DEFAULT_ENCRYPTION_KEY_ID, DEFAULT_KMS_KEY_ALIAS,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::secret_client_request_token::{emulator, fresh_token, ok};

/// The Region the shared harness signs every request for.
const REGION: &str = "us-west-2";

/// A key of the secret's own, named the way `UpdateSecretRequest$KmsKeyId` documents:
/// "the ARN, key ID, or alias of the KMS key".
const CUSTOMER_KEY_ID: &str = "1234abcd-12ab-34cd-56ef-1234567890ab";

/// The staging label the current version of a secret carries (`AWSCURRENT`,
/// `SecretVersionsListEntry$VersionStages`, this service's Smithy model).
const AWSCURRENT: &str = "AWSCURRENT";

/// The label the version that was current before the newest write carries.
const AWSPREVIOUS: &str = "AWSPREVIOUS";

/// One `SecretVersionsListEntry` as this suite reads it: the members the rule is about.
/// `CreatedDate` is a per-run timestamp and is only required to be present, which
/// [`versions`] checks.
#[derive(Debug, PartialEq, Eq)]
struct VersionEntry {
    version_id: String,
    stages: Vec<String>,
    keys: Vec<String>,
}

/// A key ARN of the form `KmsKeyId` accepts, for a key of this account.
fn key_arn(key_id: &str) -> String {
    format!(
        "arn:aws:kms:{REGION}:{}:key/{key_id}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// Every version `secret_id` holds, deprecated ones included, read back over the wire
/// through `ListSecretVersionIds` in listing order.
async fn versions(router: &MultiServiceRouter, secret_id: &str, case: &str) -> Vec<VersionEntry> {
    let listed = ok(
        router,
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
            assert!(
                entry.get("CreatedDate").is_some(),
                "case {case:?}: expected a CreatedDate on every entry, got {entry}"
            );
            VersionEntry {
                version_id: entry["VersionId"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: no VersionId in {entry}"))
                    .to_string(),
                stages: strings(&entry["VersionStages"]),
                keys: strings(&entry["KmsKeyIds"]),
            }
        })
        .collect()
}

/// A JSON list of strings, as a list of strings; empty where the member is absent.
fn strings(member: &Value) -> Vec<String> {
    member
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| item.as_str().unwrap_or_default().to_string())
        .collect()
}

/// One row: how the create named the key, and the keys every version of that secret
/// must then report.
type KeyRow = (&'static str, Option<String>, Vec<String>);

/// What a metadata-only update says, beside the `SecretId` and `ClientRequestToken`
/// every update carries.
type MetadataRow = (&'static str, Value);

#[tokio::test]
async fn a_metadata_only_update_mints_no_version_and_leaves_every_versions_key_alone() {
    let key_rows: Vec<KeyRow> = vec![
        (
            // "If you don't include this field, Secrets Manager uses the key
            // `aws/secretsmanager`" (`CreateSecretRequest$KmsKeyId`), which the service
            // reports under `KmsKeyIds` by its own token rather than by id or alias.
            "created-with-no-key",
            None,
            vec![DEFAULT_ENCRYPTION_KEY_ID.to_string()],
        ),
        (
            // That same key named BY the caller: an identifier of the caller's, so it is
            // the identifier that comes back.
            "created-under-the-managed-key-by-its-alias",
            Some(DEFAULT_KMS_KEY_ALIAS.to_string()),
            vec![DEFAULT_KMS_KEY_ALIAS.to_string()],
        ),
        (
            "created-under-a-key-of-its-own-by-id",
            Some(CUSTOMER_KEY_ID.to_string()),
            vec![CUSTOMER_KEY_ID.to_string()],
        ),
        (
            "created-under-a-key-of-its-own-by-arn",
            Some(key_arn(CUSTOMER_KEY_ID)),
            vec![key_arn(CUSTOMER_KEY_ID)],
        ),
    ];
    let metadata_rows: Vec<MetadataRow> = vec![
        ("a-description", json!({"Description": "metadata only"})),
        // `DescriptionType` is modelled with a minimum length of 0, so an update can
        // empty a description; it still stores no value.
        ("an-emptied-description", json!({"Description": ""})),
        ("no-other-member-at-all", json!({})),
    ];

    let router = emulator();

    for (key_case, kms_key_id, expected_keys) in &key_rows {
        for (metadata_case, metadata) in &metadata_rows {
            let case = format!("{key_case} then updated with {metadata_case}");
            let case = case.as_str();
            let name = format!("metadata-only/{key_case}/{metadata_case}");

            let created_version = fresh_token();
            let mut create = json!({
                "Name": name.clone(),
                "SecretString": "the-stored-value",
                "ClientRequestToken": created_version.clone(),
            });
            if let Some(key) = kms_key_id {
                create["KmsKeyId"] = json!(key);
            }
            ok(&router, "CreateSecret", &create, case).await;

            let before = versions(&router, &name, case).await;
            assert_eq!(
                before,
                vec![VersionEntry {
                    version_id: created_version.clone(),
                    stages: vec![AWSCURRENT.to_string()],
                    keys: expected_keys.clone(),
                }],
                "case {case:?}: expected the created version to report {expected_keys:?}, got \
                 {before:?}"
            );

            // The update itself: metadata only, so it stores no value.
            let mut update = metadata.clone();
            let members = update
                .as_object_mut()
                .expect("every metadata row is a JSON object");
            members.insert("SecretId".to_string(), json!(name.clone()));
            members.insert("ClientRequestToken".to_string(), json!(fresh_token()));
            let answered = ok(&router, "UpdateSecret", &update, case).await;
            assert!(
                answered.get("VersionId").is_none(),
                "case {case:?}: an update that stores no value reports no VersionId, got \
                 {answered}"
            );

            let after = versions(&router, &name, case).await;
            assert_eq!(
                after, before,
                "case {case:?}: expected the version list to be untouched ({before:?}), got \
                 {after:?}"
            );

            // The control: an update that DOES carry a value mints a version, and both
            // versions go on reporting the key the secret is held under.
            let stored_version = fresh_token();
            let answered = ok(
                &router,
                "UpdateSecret",
                &json!({
                    "SecretId": name.clone(),
                    "SecretString": "the-next-value",
                    "ClientRequestToken": stored_version.clone(),
                }),
                case,
            )
            .await;
            assert_eq!(
                answered.get("VersionId").and_then(Value::as_str),
                Some(stored_version.as_str()),
                "case {case:?}: an update that stores a value reports the version it minted, got \
                 {answered}"
            );
            let minted = versions(&router, &name, case).await;
            assert_eq!(
                minted,
                vec![
                    VersionEntry {
                        version_id: created_version.clone(),
                        stages: vec![AWSPREVIOUS.to_string()],
                        keys: expected_keys.clone(),
                    },
                    VersionEntry {
                        version_id: stored_version.clone(),
                        stages: vec![AWSCURRENT.to_string()],
                        keys: expected_keys.clone(),
                    },
                ],
                "case {case:?}: expected the stored value to mint a version reporting \
                 {expected_keys:?}, got {minted:?}"
            );
        }
    }
}

/// The same projection read for a secret an update gives a key of its own: naming
/// `KmsKeyId` mints no version, and the versions the service's own staging labels name are
/// re-wrapped onto that key — "any existing versions with the staging labels AWSCURRENT,
/// AWSPENDING, or AWSPREVIOUS" (`UpdateSecretRequest$KmsKeyId`, this service's Smithy
/// model) — so they report it rather than the default-key token they reported before.
#[tokio::test]
async fn naming_a_key_on_a_metadata_only_update_re_wraps_every_labelled_version() {
    let router = emulator();
    let case = "a secret created with no key and then given one";
    let name = "metadata-only/re-keyed";
    let created_version = fresh_token();
    ok(
        &router,
        "CreateSecret",
        &json!({
            "Name": name,
            "SecretString": "the-stored-value",
            "ClientRequestToken": created_version.clone(),
        }),
        case,
    )
    .await;
    assert_eq!(
        versions(&router, name, case).await,
        vec![VersionEntry {
            version_id: created_version.clone(),
            stages: vec![AWSCURRENT.to_string()],
            keys: vec![DEFAULT_ENCRYPTION_KEY_ID.to_string()],
        }],
        "case {case:?}: a version stored while no key was named reports the default-key token"
    );

    let answered = ok(
        &router,
        "UpdateSecret",
        &json!({
            "SecretId": name,
            "KmsKeyId": CUSTOMER_KEY_ID,
            "ClientRequestToken": fresh_token(),
        }),
        case,
    )
    .await;
    assert!(
        answered.get("VersionId").is_none(),
        "case {case:?}: a re-key stores no value, so it mints no version, got {answered}"
    );
    assert_eq!(
        versions(&router, name, case).await,
        vec![VersionEntry {
            version_id: created_version.clone(),
            stages: vec![AWSCURRENT.to_string()],
            keys: vec![CUSTOMER_KEY_ID.to_string()],
        }],
        "case {case:?}: the version AWSCURRENT names reports the key the update named"
    );
    assert_eq!(
        ok(&router, "DescribeSecret", &json!({"SecretId": name}), case).await["KmsKeyId"]
            .as_str(),
        Some(CUSTOMER_KEY_ID),
        "case {case:?}: the secret itself is on the key the update named"
    );

    // The next version stored is the one that key holds, which is what the secret's
    // configuration decides.
    let stored_version = fresh_token();
    ok(
        &router,
        "PutSecretValue",
        &json!({
            "SecretId": name,
            "SecretString": "the-next-value",
            "ClientRequestToken": stored_version.clone(),
        }),
        case,
    )
    .await;
    assert_eq!(
        versions(&router, name, case).await,
        vec![
            VersionEntry {
                version_id: created_version.clone(),
                stages: vec![AWSPREVIOUS.to_string()],
                keys: vec![CUSTOMER_KEY_ID.to_string()],
            },
            VersionEntry {
                version_id: stored_version.clone(),
                stages: vec![AWSCURRENT.to_string()],
                keys: vec![CUSTOMER_KEY_ID.to_string()],
            },
        ],
        "case {case:?}: every version the secret holds is now on the key it names"
    );
}
