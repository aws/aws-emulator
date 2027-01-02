// SPDX-License-Identifier: CC0-1.0

//! The KMS GRANT a snapshot copy grant is, end to end over the awsQuery wire with
//! the KMS service mounted beside Redshift on one shared engine — exactly the pair
//! the assembled emulator boots.
//!
//! The rule under test: a snapshot copy grant PERMITS Amazon Redshift to use one Key
//! Management Service key to encrypt copied snapshots, and a permission to use
//! another principal's key is one KMS holds rather than one this service asserts — so
//! creating a copy grant places a KMS grant on the key it names, to the regional
//! Redshift service principal as both the grantee and the retiring principal, for the
//! one cryptographic operation encrypting a copied snapshot needs, and deleting the
//! copy grant retires that grant, after which the key carries none. A key KMS will
//! place no grant on — one in a lifecycle state that admits none — is therefore a key
//! no copy grant on it could permit anything under: the create is refused with HTTP
//! 400 `InvalidParameterValue`, nothing is stored and no grant is left behind, and
//! the identical request is served once the key is usable again.
//!
//! The suites assert that over TABLES rather than one recorded key: the rows differ
//! in the FORM the request names the key in (its ARN, its bare key id), in the REGION
//! the key and the grant live in — which is what the grantee principal carries — and
//! in WHICH lifecycle state makes a key one no grant can be placed on.

use crate::cluster_lifecycle::{all_text, assert_refusal, Answer, Emulator, REGION};

/// Another Region than [`REGION`], so one row of each table asserts a value derived
/// from the Region the call was signed for rather than from a constant.
const OTHER_REGION: &str = "eu-west-1";

/// How a row names the key its copy grant is created on.
#[derive(Debug, Clone, Copy)]
enum KeyForm {
    /// The key's full ARN, as `kms:CreateKey` reported it.
    Arn,
    /// The bare key id inside that ARN — the other form `DescribeKey` resolves.
    KeyId,
}

impl KeyForm {
    /// `key_arn` spelled the way this form names it.
    fn spell(self, key_arn: &str) -> String {
        match self {
            Self::Arn => key_arn.to_string(),
            Self::KeyId => key_arn
                .rsplit_once("key/")
                .map(|(_, id)| id.to_string())
                .expect("CreateKey reports a key ARN carrying its key id"),
        }
    }
}

/// What makes a key one KMS will place no grant on.
#[derive(Debug, Clone, Copy)]
enum Unusable {
    /// `kms:DisableKey` — "the specified KMS key is not enabled".
    Disabled,
    /// `kms:ScheduleKeyDeletion` — a key whose deletion is scheduled is in no key
    /// state compatible with taking a grant.
    PendingDeletion,
}

impl Unusable {
    /// The KMS operation and body that puts a key into this state.
    fn applied_to(self, key_arn: &str) -> (&'static str, serde_json::Value) {
        match self {
            Self::Disabled => ("DisableKey", serde_json::json!({ "KeyId": key_arn })),
            Self::PendingDeletion => (
                "ScheduleKeyDeletion",
                serde_json::json!({ "KeyId": key_arn, "PendingWindowInDays": 7 }),
            ),
        }
    }
}

/// `CreateSnapshotCopyGrant` in `region`, naming `name` and `kms_key_id`.
async fn create_grant(emulator: &Emulator, region: &str, name: &str, kms_key_id: &str) -> Answer {
    emulator
        .call_in_region(
            region,
            "CreateSnapshotCopyGrant",
            &[
                ("SnapshotCopyGrantName", name),
                ("KmsKeyId", kms_key_id),
            ],
        )
        .await
}

/// `DeleteSnapshotCopyGrant` in `region`, for one name.
async fn delete_grant(emulator: &Emulator, region: &str, name: &str) -> Answer {
    emulator
        .call_in_region(
            region,
            "DeleteSnapshotCopyGrant",
            &[("SnapshotCopyGrantName", name)],
        )
        .await
}

/// Every grant `kms:ListGrants` reports on `key_arn` in `region`, read through KMS's
/// own operation — the service that OWNS the grants — rather than out of this
/// service's store.
async fn list_grants(emulator: &Emulator, region: &str, key_arn: &str) -> Vec<serde_json::Value> {
    let (status, body) = emulator
        .call_kms_in_region(region, "ListGrants", &serde_json::json!({ "KeyId": key_arn }))
        .await;
    assert_eq!(
        status, 200,
        "case \"list the grants on {key_arn}\": expected status 200, got {status} with body {body}"
    );
    body["Grants"]
        .as_array()
        .cloned()
        .expect("ListGrants reports a Grants list")
}

/// Put the key `key_arn` names into `state`, through KMS's own operation.
async fn make_unusable(emulator: &Emulator, region: &str, key_arn: &str, state: Unusable) {
    let (operation, body) = state.applied_to(key_arn);
    let (status, answer) = emulator.call_kms_in_region(region, operation, &body).await;
    assert_eq!(
        status, 200,
        "case \"{operation} on {key_arn}\": expected status 200, got {status} with body {answer}"
    );
}

/// The refusal AWS answers a create naming a key it will place no grant on: fixed
/// wording, with the key the request named filled in.
///
/// Written out HERE rather than taken from the crate under test, so wording that
/// drifts fails this suite.
fn inaccessible_message(kms_key_id: &str) -> String {
    format!("Unable to create snapshot copy grant. The key '{kms_key_id}' is inaccessible.")
}

/// The one KMS grant a snapshot copy grant places, reduced to what the rule is about:
/// the key, the grantee, the retiring principal and the permitted operations.
fn grant_terms(grant: &serde_json::Value) -> (String, String, String, Vec<String>) {
    let text = |member: &str| {
        grant[member]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    let operations = grant["Operations"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .map(|value| value.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default();
    (
        text("KeyId"),
        text("GranteePrincipal"),
        text("RetiringPrincipal"),
        operations,
    )
}

/// RULE: creating a snapshot copy grant places exactly one KMS grant on the key it
/// names — to `redshift.<region>.amazonaws.com` as both grantee and retiring
/// principal, permitting `Encrypt` on that key — and deleting the copy grant retires
/// it, after which the key carries no grants at all.
///
/// The rows differ along what the rule generalises over: the FORM the request names
/// the key in, and the REGION the key and the grant live in, which is what the
/// grantee principal carries.
#[tokio::test]
async fn a_copy_grant_places_one_encrypt_grant_for_redshift_and_the_delete_retires_it() {
    let emulator = Emulator::with_kms();

    // (case, the Region the key and the copy grant live in, how the request names
    // the key)
    let rows: Vec<(&str, &str, KeyForm)> = vec![
        ("a key named by its full ARN", REGION, KeyForm::Arn),
        ("the same key named by its bare key id", REGION, KeyForm::KeyId),
        ("a key of another Region", OTHER_REGION, KeyForm::Arn),
    ];

    for (index, (case, region, form)) in rows.into_iter().enumerate() {
        let key_arn = emulator.create_kms_key(region).await;
        let named = form.spell(&key_arn);
        let name = format!("grant-kmsgrant-{index}");

        // The key starts with no grants at all, so every grant below is one this
        // create placed.
        let before = list_grants(&emulator, region, &key_arn).await;
        assert!(
            before.is_empty(),
            "case {case}: expected a fresh key to carry no grants, got {before:?}"
        );

        let created = create_grant(&emulator, region, &name, &named).await;
        assert_eq!(
            created.status, 200,
            "case {case}: expected the create served, got {} with body {}",
            created.status, created.body
        );

        // The permission the copy grant IS, read back from the service that holds
        // it: ONE grant, on this key, for this Region's Redshift service principal,
        // permitting exactly the operation a copied snapshot is encrypted with.
        let placed = list_grants(&emulator, region, &key_arn).await;
        assert_eq!(
            placed.len(),
            1,
            "case {case}: expected exactly one grant on {key_arn}, got {placed:?}"
        );
        let principal = format!("redshift.{region}.amazonaws.com");
        let expected = (
            key_arn.clone(),
            principal.clone(),
            principal.clone(),
            vec!["Encrypt".to_string()],
        );
        let terms = grant_terms(&placed[0]);
        assert_eq!(
            terms, expected,
            "case {case}: expected the grant {expected:?}, got {terms:?} from {:?}",
            placed[0]
        );

        // Deleting the copy grant gives the permission back: the key carries no
        // grant for this service any more.
        let deleted = delete_grant(&emulator, region, &name).await;
        assert_eq!(
            deleted.status, 200,
            "case {case}: expected the delete served, got {} with body {}",
            deleted.status, deleted.body
        );
        let after = list_grants(&emulator, region, &key_arn).await;
        assert!(
            after.is_empty(),
            "case {case}: expected the delete to retire the grant, got {after:?}"
        );
    }
}

/// RULE: two copy grants on ONE key hold one KMS grant each, and deleting one retires
/// only its own.
///
/// The invariant the rule rests on — a copy grant's permission is its own — which a
/// table of single grants cannot show: the count is what a key owner auditing the key
/// reads.
#[tokio::test]
async fn each_copy_grant_on_one_key_holds_its_own_grant() {
    let emulator = Emulator::with_kms();
    let key_arn = emulator.create_kms_key(REGION).await;

    for name in ["grant-shared-a", "grant-shared-b"] {
        let created = create_grant(&emulator, REGION, name, &key_arn).await;
        assert_eq!(
            created.status, 200,
            "case {name}: expected the create served, got {} with body {}",
            created.status, created.body
        );
    }
    let placed = list_grants(&emulator, REGION, &key_arn).await;
    assert_eq!(
        placed.len(),
        2,
        "case \"two copy grants on one key\": expected two grants on {key_arn}, got {placed:?}"
    );

    // The first delete retires ITS grant and leaves the other one's in place.
    let deleted = delete_grant(&emulator, REGION, "grant-shared-a").await;
    assert_eq!(
        deleted.status, 200,
        "case \"the first delete\": expected it served, got {} with body {}",
        deleted.status, deleted.body
    );
    let left = list_grants(&emulator, REGION, &key_arn).await;
    assert_eq!(
        left.len(),
        1,
        "case \"the first delete\": expected one grant left on {key_arn}, got {left:?}"
    );

    let deleted = delete_grant(&emulator, REGION, "grant-shared-b").await;
    assert_eq!(
        deleted.status, 200,
        "case \"the second delete\": expected it served, got {} with body {}",
        deleted.status, deleted.body
    );
    let after = list_grants(&emulator, REGION, &key_arn).await;
    assert!(
        after.is_empty(),
        "case \"the second delete\": expected the key to carry no grants, got {after:?}"
    );
}

/// RULE: a create naming a key KMS will place no grant on is refused with HTTP 400
/// `InvalidParameterValue` naming that key, and leaves nothing behind — no copy grant
/// in this service and no grant on the key.
///
/// The rows differ along what the rule generalises over: WHICH lifecycle state admits
/// no grant, and the FORM the refused request names the key in — which is the value
/// the refusal quotes back.
#[tokio::test]
async fn a_create_naming_a_key_kms_will_not_grant_on_is_refused_and_leaves_nothing_behind() {
    let emulator = Emulator::with_kms();

    // (case, what makes the key one no grant can be placed on, how the request names
    // it)
    let rows: Vec<(&str, Unusable, KeyForm)> = vec![
        ("a disabled key, named by its ARN", Unusable::Disabled, KeyForm::Arn),
        (
            "a disabled key, named by its bare key id",
            Unusable::Disabled,
            KeyForm::KeyId,
        ),
        (
            "a key whose deletion is scheduled",
            Unusable::PendingDeletion,
            KeyForm::Arn,
        ),
    ];

    for (index, (case, state, form)) in rows.into_iter().enumerate() {
        let key_arn = emulator.create_kms_key(REGION).await;
        make_unusable(&emulator, REGION, &key_arn, state).await;
        let named = form.spell(&key_arn);
        let name = format!("grant-unusable-{index}");

        let answer = create_grant(&emulator, REGION, &name, &named).await;
        assert_refusal(
            case,
            &answer,
            400,
            "InvalidParameterValue",
            &inaccessible_message(&named),
        );

        // Nothing was written: the read of the name is refused, and the key carries
        // no grant for a copy grant that does not exist.
        let read = emulator
            .call(
                "DescribeSnapshotCopyGrants",
                &[("SnapshotCopyGrantName", &name)],
            )
            .await;
        assert_refusal(
            case,
            &read,
            400,
            "SnapshotCopyGrantNotFoundFault",
            &format!("Snapshot copy grant '{name}' not found."),
        );
        let grants = list_grants(&emulator, REGION, &key_arn).await;
        assert!(
            grants.is_empty(),
            "case {case}: expected no grant on {key_arn}, got {grants:?}"
        );
    }

    // Not one of the refused creates reached the registry.
    let listed = emulator.call("DescribeSnapshotCopyGrants", &[]).await;
    assert_eq!(
        all_text(&listed.body, "SnapshotCopyGrantName"),
        Vec::<String>::new(),
        "case \"the whole account\": expected no grants at all, got {:?}",
        all_text(&listed.body, "SnapshotCopyGrantName")
    );
}

/// RULE: the refusal is about the key's STATE and nothing else, so the identical
/// request is served once the key is usable again — and the grant it could not place
/// before is placed then.
#[tokio::test]
async fn the_identical_request_is_served_once_the_key_is_enabled_again() {
    let emulator = Emulator::with_kms();
    let key_arn = emulator.create_kms_key(REGION).await;
    make_unusable(&emulator, REGION, &key_arn, Unusable::Disabled).await;

    let name = "grant-reenabled";
    let refused = create_grant(&emulator, REGION, name, &key_arn).await;
    assert_refusal(
        "while the key is disabled",
        &refused,
        400,
        "InvalidParameterValue",
        &inaccessible_message(&key_arn),
    );

    let (status, body) = emulator
        .call_kms("EnableKey", &serde_json::json!({ "KeyId": key_arn }))
        .await;
    assert_eq!(
        status, 200,
        "case \"enable the key again\": expected status 200, got {status} with body {body}"
    );

    let served = create_grant(&emulator, REGION, name, &key_arn).await;
    assert_eq!(
        served.status, 200,
        "case \"the identical request once enabled\": expected it served, got {} with body {}",
        served.status, served.body
    );
    let placed = list_grants(&emulator, REGION, &key_arn).await;
    assert_eq!(
        placed.len(),
        1,
        "case \"the identical request once enabled\": expected one grant on {key_arn}, got {placed:?}"
    );
}
