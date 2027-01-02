// SPDX-License-Identifier: CC0-1.0

//! A snapshot copy grant as this store holds it, and the KMS grant it places on the
//! key it names.
//!
//! # The rule this module implements
//!
//! "Creates a snapshot copy grant that PERMITS Amazon Redshift to use an encrypted
//! symmetric key from Key Management Service (KMS) to encrypt copied snapshots in a
//! destination region"
//! (`smithy_query(query="doc", shape="CreateSnapshotCopyGrant")`). A permission to use
//! another principal's KMS key is not this service's to assert on its own say-so: the
//! authorization has to be one KMS itself holds. So a snapshot copy grant IS a KMS
//! grant on the named key — issued to the service principal Amazon Redshift encrypts
//! those snapshots as ([`service_principal`]), limited to the one operation encrypting
//! a copied snapshot under the key needs ([`GRANT_OPERATIONS`]), and retiring to that
//! same principal, since deleting the copy grant is what retires it — and deleting the
//! copy grant RETIRES it, because an authorization outlives nothing it was taken for.
//! `kms:ListGrants` on the key is then the record of what Amazon Redshift may do with
//! it, which is what a key owner audits and revokes against.
//!
//! A copy grant a KMS grant could not be placed for is not a key copied snapshots can
//! be encrypted under, so the create is REFUSED and nothing is stored: a key in a
//! lifecycle state that admits no grant at all is the refusal this module words
//! ([`key_inaccessible_message`]), and a key already carrying as many grants as KMS
//! holds for one key is the service's own modelled `LimitExceededFault`, "the
//! encryption key has exceeded its grant limit in Amazon Web Services KMS".
//!
//! # How KMS is reached
//!
//! The way every emulated service reaches another: the AWS SDK driven over the
//! framework's in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), through the tree's one
//! construction of that client (`service_common::kms_key::kms_client`). No socket is
//! opened, no name is resolved, nothing outside this process is reachable, and the
//! credentials are the emulator's own — the caller's `Authorization` header is never
//! forwarded. Every call is made with NO store lock held.
//!
//! # What an answer from KMS establishes
//!
//! Only KMS answering, with a client status, about the key ITSELF refuses anything
//! ([`GrantIssuance::KeyUnusable`], [`GrantIssuance::GrantLimitReached`]). Anything
//! else establishes nothing about the key — an emulator assembled with no KMS beside
//! this service, a fault, a throttle, a refusal of the call itself — so it refuses
//! nothing ([`GrantIssuance::Unknown`]): the copy grant is stored without a KMS grant
//! recorded for it, and the non-answer is logged, because a deployment with no KMS to
//! ask is one where this half of the contract does not run.

use ::aws_sdk_kms::error::ProvideErrorMetadata;
use ::aws_smithy_runtime_api::client::orchestrator::HttpResponse;

use crate::ops::types::SnapshotCopyGrant;

/// One snapshot copy grant as this store holds it: the record every read reports,
/// and the KMS grant this service placed for it.
///
/// The two are kept in ONE record rather than in a second map beside the grants, so
/// no two operations can read two copies of one snapshot copy grant.
#[derive(Debug, Clone)]
pub struct StoredSnapshotCopyGrant {
    /// The modelled record `DescribeSnapshotCopyGrants` reports verbatim: the name
    /// the create carried, the `KmsKeyId` it supplied and the tags it carried.
    pub grant: SnapshotCopyGrant,
    /// The KMS grant this copy grant placed on that key, and `None` for a copy grant
    /// created where KMS established nothing about the key (see the module docs), so
    /// there is no grant of this service's to retire.
    pub kms_grant: Option<KmsGrant>,
}

/// The KMS grant one snapshot copy grant holds on the key it names.
///
/// Both members are what KMS answered: the key's own ARN as `kms:DescribeKey` reports
/// it (`KeyMetadata$Arn`) and the `GrantId` `kms:CreateGrant` minted. They are kept
/// together because retiring the grant names both — "to identify the grant to retire,
/// use a grant token, or both the grant ID and a key identifier of the KMS key" — and
/// a grant token is a credential, so none is stored.
#[derive(Debug, Clone)]
pub struct KmsGrant {
    /// The ARN of the key the grant is on, as KMS reports the key.
    pub key_arn: String,
    /// The `GrantId` KMS minted for the grant.
    pub grant_id: String,
}

/// The KMS operations one snapshot copy grant permits, as the key's own grant list
/// reports them.
///
/// Exactly what a copy of a snapshot into another Region needs of the key and no
/// more: the copy is ENCRYPTED under it ("to encrypt copied snapshots in a destination
/// region"), so the one cryptographic operation the grant carries is `Encrypt`. A
/// grant is "a policy instrument that allows Amazon Web Services principals to use KMS
/// keys in cryptographic operations", so nothing that is not such a use is in it — in
/// particular no management operation, which a grant taken to encrypt snapshots has no
/// reason to carry.
pub const GRANT_OPERATIONS: [&str; 1] = ["Encrypt"];

/// The service principal Amazon Redshift encrypts a copied snapshot as, for `region`.
///
/// The REGIONAL form, because the grant is placed at one Region's endpoint on a key
/// that lives in that Region: an AWS service principal is
/// `<service>.<region>.amazonaws.com` where the service's use of the key is regional,
/// and this service's namespace is the one its ARNs carry (`redshift`).
#[must_use]
pub fn service_principal(region: &str) -> String {
    format!("redshift.{region}.amazonaws.com")
}

/// What came of placing the KMS grant one snapshot copy grant needs.
#[derive(Debug, Clone)]
pub enum GrantIssuance {
    /// KMS holds this grant for the copy grant.
    Granted(KmsGrant),
    /// KMS answered that the key is in a lifecycle state that admits no grant at all,
    /// so no copy grant on it could ever permit encrypting a snapshot.
    KeyUnusable,
    /// KMS answered that the key already carries as many grants as it holds for one
    /// key, so this one could not be added.
    GrantLimitReached,
    /// KMS established nothing about the key (see the module docs), so nothing is
    /// refused and no grant is held.
    Unknown,
}

/// The KMS error codes that say the key is in a LIFECYCLE STATE admitting no grant,
/// rather than something about the call, about KMS, or about which key was named:
/// `DisabledException`, "the specified KMS key is not enabled", and
/// `KMSInvalidStateException`, "the key state of the KMS key is not compatible with
/// the operation" (`smithy_query(query="operation", operation="CreateGrant")` of the
/// key service's model). A key in either is one copied snapshots cannot be encrypted
/// under.
const KEY_STATE_KMS_ERROR_CODES: &[&str] = &["DisabledException", "KMSInvalidStateException"];

/// The KMS error code for a key that already carries every grant KMS holds for one
/// key, which is the condition this service models its own `LimitExceededFault` for.
const GRANT_LIMIT_KMS_ERROR_CODE: &str = "LimitExceededException";

/// Place the KMS grant a snapshot copy grant needs on the key already resolved to
/// `key_arn`, at `region`'s KMS endpoint.
///
/// The key is named by its own ARN, which is the identifier the grant is retired by,
/// and the one KMS accepts for a grant at all — "specify the key ID or key ARN"
/// (`smithy_query(query="doc", shape="CreateGrantRequest", member="KeyId")`), an alias
/// being no form that member takes — so the caller resolves whatever identifier the
/// request named before calling this.
pub async fn issue(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    key_arn: &str,
) -> GrantIssuance {
    let Some(client) = ::service_common::kms_key::kms_client(ctx, region) else {
        return GrantIssuance::Unknown;
    };
    let principal = service_principal(region);
    let mut request = client
        .create_grant()
        .key_id(key_arn)
        .grantee_principal(&principal)
        // The principal that retires this grant is the one it was placed for, since
        // deleting the copy grant is what retires it.
        .retiring_principal(&principal);
    for operation in GRANT_OPERATIONS {
        request = request.operations(::aws_sdk_kms::types::GrantOperation::from(operation));
    }
    let created = match request.send().await {
        Ok(created) => created,
        Err(error) => return answered_about_the_key(&error, "place a grant on", key_arn),
    };
    match created.grant_id {
        Some(grant_id) if !grant_id.is_empty() => GrantIssuance::Granted(KmsGrant {
            key_arn: key_arn.to_string(),
            grant_id,
        }),
        // A grant KMS reported without an id is one nothing can retire, so it is not
        // recorded as one this copy grant holds.
        _ => {
            ::tracing::warn!(
                key_arn = ?key_arn,
                "KMS reported no GrantId for the grant this snapshot copy grant needs on its key"
            );
            GrantIssuance::Unknown
        }
    }
}

/// Retire the KMS grant a snapshot copy grant held, at `region`'s KMS endpoint.
///
/// Best effort and reported nowhere: the copy grant it was placed for is gone either
/// way, and a grant KMS no longer holds — one a key owner revoked, one on a key whose
/// deletion is scheduled — is already retired as far as this service is concerned.
pub async fn retire(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    grant: &KmsGrant,
) {
    let Some(client) = ::service_common::kms_key::kms_client(ctx, region) else {
        return;
    };
    if let Err(error) = client
        .retire_grant()
        .key_id(&grant.key_arn)
        .grant_id(&grant.grant_id)
        .send()
        .await
    {
        ::tracing::warn!(
            key_arn = ?grant.key_arn,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the KMS grant this snapshot copy grant held on its key could not be retired"
        );
    }
}

/// How one failed `kms:CreateGrant` is read: an answer KMS gave with a CLIENT status,
/// under one of the codes that is about the KEY, is its judgement of a key no copy
/// grant can be placed on; anything else establishes nothing (see the module docs). A
/// 5xx is about KMS rather than about the key, whatever code travels with it.
///
/// `attempted` names what was being done to the key, for the operator-visible line a
/// non-answer leaves behind.
fn answered_about_the_key<E>(
    error: &::aws_sdk_kms::error::SdkError<E, HttpResponse>,
    attempted: &str,
    key_arn: &str,
) -> GrantIssuance
where
    E: ProvideErrorMetadata + ::std::error::Error + 'static,
{
    let client_error = error
        .raw_response()
        .is_some_and(|response| response.status().is_client_error());
    let code = ProvideErrorMetadata::code(error).unwrap_or_default();
    if client_error {
        if KEY_STATE_KMS_ERROR_CODES
            .iter()
            .any(|known| known.eq_ignore_ascii_case(code))
        {
            return GrantIssuance::KeyUnusable;
        }
        if GRANT_LIMIT_KMS_ERROR_CODE.eq_ignore_ascii_case(code) {
            return GrantIssuance::GrantLimitReached;
        }
    }
    // Visible to an operator: an answer nothing can be read from is not a judgement
    // about the key, so without this line it would be indistinguishable from a key
    // that was granted on. The caller's own value is rendered in its escaped `Debug`
    // form, so a key identifier carrying a newline cannot forge a log line.
    ::tracing::warn!(
        key_arn = ?key_arn,
        attempted = attempted,
        error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
        "KMS gave no answer about this key, so no grant was placed on it"
    );
    GrantIssuance::Unknown
}

/// How a create naming a key KMS will place no grant on is refused: the fixed
/// sentence, with the key the request named filled in.
///
/// Recorded behavior — the model states nothing of the message — and the same shape as
/// every other `InvalidParameterValue` this service words: what failed, then why. The
/// key is named as the REQUEST named it, exactly as the grant itself reports the
/// identifier form the request supplied.
#[must_use]
pub fn key_inaccessible_message(kms_key_id: &str) -> String {
    format!("Unable to create snapshot copy grant. The key '{kms_key_id}' is inaccessible.")
}

/// How a create naming a key that already carries every grant KMS holds for one key is
/// refused: the modelled `LimitExceededFault`'s own documented sentence, "the
/// encryption key has exceeded its grant limit in Amazon Web Services KMS"
/// (`smithy_query(query="operation", operation="CreateSnapshotCopyGrant")`).
pub const KEY_GRANT_LIMIT_MESSAGE: &str =
    "The encryption key has exceeded its grant limit in Amazon Web Services KMS.";
