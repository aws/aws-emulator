// SPDX-License-Identifier: CC0-1.0

//! The API KEY resources of this account: what one holds, how its opaque key value is
//! minted, and how a read reports it.
//!
//! Kept beside [`super`] rather than inside one operation's file because the key operations
//! (`CreateKey`, `DescribeKey`, `DeleteKey`, `ListKeys`) all reach the same per-account map,
//! and a key's reported form has to be the same whichever of them answers it.

use std::collections::BTreeMap;

use super::EpochMillis;

/// One API key resource: the members a key read reports for it, with the restrictions kept
/// as the modelled `ApiKeyRestrictions` the key was created with so a read reports what the
/// create stored.
#[derive(Debug, Clone)]
pub struct ApiKey {
    pub name: String,
    pub arn: String,
    /// "The key value/string of an API key. This value is used when making API calls to
    /// authorize the call" (`CreateKeyResponse$Key`) — minted by
    /// [`mint_api_key_value`], never computed from the request.
    pub key: String,
    /// `DescribeKey` models `Description` as optional, so a key created without one reports
    /// no description rather than an empty string.
    pub description: Option<String>,
    pub restrictions: crate::ops::types::ApiKeyRestrictions,
    /// The instant the key stops authorizing calls, or `None` for a key that never does —
    /// one whose create asked for no expiry (`CreateKeyRequest$NoExpiry`).
    pub expire_time: Option<EpochMillis>,
    pub tags: BTreeMap<String, String>,
    pub create_time: EpochMillis,
    pub update_time: EpochMillis,
}

/// `arn:aws:geo:<region>:<account>:api-key/<name>` — the ARN `CreateKeyResponse$KeyArn`
/// answers for a key, whose resource field is the API key resource type
/// ([`API_KEY_ARN_PATH`]) and the key's own name.
///
/// The member doc's "Format example: arn:aws:geo:region:account-id:key/ExampleKey"
/// (`smithy_query(query="doc",shape="CreateKeyResponse",member="KeyArn")`) is NOT the
/// resource type the service publishes: an API key is identified as `api-key`, which is
/// also the resource type the resource catalogue of this account resolves to this service's
/// key resources.
pub fn api_key_arn(region: &str, name: &str) -> String {
    ::engine::emulator_arn("geo", region, &format!("{API_KEY_ARN_PATH}/{name}"))
}

/// The resource type an API key's ARN carries, as this service identifies an API key
/// resource.
pub const API_KEY_ARN_PATH: &str = "api-key";

/// How this service names an API key resource in a refusal about it, as the `*_RESOURCE`
/// constants of [`super`] name the other resources of this API.
pub const API_KEY_RESOURCE: &str = "Api key";

/// The cursor tag for `ListKeys`, whose page key is the `KeyName` of the next page's first
/// entry: the account holds its API keys keyed by that name.
pub const API_KEYS_CURSOR: &str = "api-keys";

/// The state a key that has stopped authorizing calls is in, spelled as the model's `Status`
/// enum spells it (`smithy_query(query="shape",shape="Status")` lists `Active` and `Expired`,
/// the two values `ApiKeyFilter$KeyStatus` filters a listing on).
pub const API_KEY_STATUS_EXPIRED: &str = "Expired";

/// The state a key that still authorizes calls is in, from the same enum.
pub const API_KEY_STATUS_ACTIVE: &str = "Active";

/// Emulator memory bound, NOT an AWS quota: API key resources held at once. `CreateKey`
/// refuses past it with the modelled `ServiceQuotaExceededException` rather than growing
/// the store without limit, exactly as every other resource plane of this service does.
pub const MAX_API_KEYS: usize = 1_000;

/// How many characters a minted key value carries.
///
/// The modelled `ApiKey` shape bounds the value at 1000 characters and states no form for
/// it, so the length is this emulator's: long enough that the value is not guessable, and
/// well inside that bound.
const API_KEY_VALUE_CHARACTERS: usize = 64;

/// A fresh key value for `CreateKey`.
///
/// The value is a secret handed to a caller — a client presents it as the `key` parameter of
/// a Location data-plane call — but it is NOT a credential of this emulator and must never
/// be accepted as one. Nothing in a service may construct a secret itself, so the value is
/// cut from a secret minted by the one component that generates secrets, the emulator's
/// credential store, which is then removed from that store again: the caller gets the
/// secret, the emulator keeps no credential it would accept, and nothing accumulates per
/// call. Only the alphanumeric characters of that secret are kept, the store's secret
/// alphabet also holding characters a URL parameter would have to escape.
///
/// `None` when the store minted no secret, or one with fewer than
/// [`API_KEY_VALUE_CHARACTERS`] usable characters, which leaves the operation to refuse
/// rather than report a value it made up.
pub fn mint_api_key_value(store: &::emulator_server::CredentialStore) -> Option<String> {
    let minted = store.create(&::emulator_server::aws_credentials::AWS_SESSION);
    let value: String = minted
        .secret(::emulator_server::aws_credentials::SESSION_TOKEN)
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(API_KEY_VALUE_CHARACTERS)
        .collect();
    // The key value is not a credential of this emulator; see above.
    let _ = store.delete(&minted.id);
    (value.chars().count() == API_KEY_VALUE_CHARACTERS).then_some(value)
}

/// The members a create states the key's expiry with, as the model spells them.
pub const EXPIRE_TIME_MEMBER: &str = "ExpireTime";
pub const NO_EXPIRY_MEMBER: &str = "NoExpiry";

/// The expiry a create stores for the key it is about to make, or the refusal its expiry
/// members earn.
///
/// Both members' docs state the rule: "One of `NoExpiry` or `ExpireTime` must be set"
/// (`smithy_query(query="doc",shape="CreateKeyRequest",member="ExpireTime")` and the same
/// sentence on `NoExpiry`), and the two are alternatives — `NoExpiry` asks for a key that
/// never stops authorizing calls, `ExpireTime` names the instant one stops at. So a request
/// that carries NEITHER has made no choice and is refused as input that is ABSENT, and one
/// that asks for no expiry while naming an instant contradicts itself and is refused as a
/// member whose value is invalid. An instant that has already passed is refused the same
/// way: a key is created to authorize calls, and one that stopped before it existed never
/// could.
///
/// `expire_time` is the instant the request named, in stored form, and `no_expiry` the
/// boolean it carried — `None` for a member the request left out, which is what the rule is
/// about. `now` is the instant of the call.
///
/// The checks run in that order: what the request failed to STATE, then the two members
/// disagreeing, then the value of the instant itself — so a refusal is about the most
/// structural thing wrong with the pair. `Ok(None)` is a key that never expires.
pub fn chosen_expiry(
    expire_time: Option<EpochMillis>,
    no_expiry: Option<bool>,
    now: EpochMillis,
) -> Result<Option<EpochMillis>, crate::ops::types::ValidationException> {
    if expire_time.is_none() && no_expiry.is_none() {
        return Err(super::missing_input_exception(
            EXPIRE_TIME_MEMBER,
            format!(
                "At least one of the following fields must be set: \
                 '{EXPIRE_TIME_MEMBER}', '{NO_EXPIRY_MEMBER}'."
            ),
        ));
    }
    if no_expiry == Some(true) {
        if expire_time.is_some() {
            return Err(super::field_validation_exception(
                EXPIRE_TIME_MEMBER,
                format!(
                    "'{EXPIRE_TIME_MEMBER}' must not be set when '{NO_EXPIRY_MEMBER}' \
                     has value true."
                ),
            ));
        }
        return Ok(None);
    }
    if expire_time.is_some_and(|instant| instant < now) {
        return Err(super::field_validation_exception(
            EXPIRE_TIME_MEMBER,
            format!("'{EXPIRE_TIME_MEMBER}' must not be in the past."),
        ));
    }
    // A request that states `NoExpiry` false and names no instant has stated one of the two
    // members and contradicts neither, so it is not refused: it asked for no expiry instant,
    // and the key it creates never stops authorizing calls.
    Ok(expire_time)
}

impl ApiKey {
    /// The `ExpireTime` a read reports for this key.
    ///
    /// `DescribeKeyResponse$ExpireTime` is REQUIRED, so a read reports an instant for every
    /// key — including one the create gave no expiry at all, which never stops authorizing
    /// calls: such a key is reported at [`NO_EXPIRY_INSTANT`], the farthest instant the
    /// wire's own timestamp form can spell, since that is the instant past which the key
    /// would stop authorizing calls and there is none.
    pub fn reported_expire_time(&self) -> EpochMillis {
        self.expire_time.unwrap_or(NO_EXPIRY_INSTANT)
    }

    /// Whether this key has stopped authorizing calls by `now`.
    ///
    /// A key stops at the instant its create or update set it to expire at, so one whose
    /// expiry has arrived is past it; a key with no expiry at all never stops and so is
    /// never in that state.
    pub fn is_expired(&self, now: EpochMillis) -> bool {
        self.expire_time.is_some_and(|expire| expire <= now)
    }

    /// Whether this key is in the state a listing's `KeyStatus` filter asks for, at `now`:
    /// [`API_KEY_STATUS_EXPIRED`] keeps the keys that have stopped authorizing calls and
    /// [`API_KEY_STATUS_ACTIVE`] the ones that have not.
    ///
    /// `KeyStatus` targets the model's `Status` enum, so the request boundary has already
    /// refused every value outside those two by the time this is asked.
    pub fn has_key_status(&self, status: &str, now: EpochMillis) -> bool {
        self.is_expired(now) == (status == API_KEY_STATUS_EXPIRED)
    }

    /// The `Tags` member a key read projects, as every other resource read of this service
    /// projects its own ([`super::projected_tags`]).
    pub fn projected_tags(&self) -> Option<::std::collections::HashMap<String, String>> {
        super::projected_tags(&self.tags)
    }
}

/// The instant a key created with `NoExpiry` reports as its expiry: `9999-12-31T23:59:59Z`
/// in epoch milliseconds, the last instant the ISO 8601 `date-time` form this model's
/// timestamps are rendered in can spell.
pub const NO_EXPIRY_INSTANT: EpochMillis = 253_402_300_799_000;
