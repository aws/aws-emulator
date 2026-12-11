// SPDX-License-Identifier: CC0-1.0

//! The keys this identity plane SIGNS the tokens it mints with, and the key set it publishes
//! for them.
//!
//! Every token this plane hands a caller back is a CREDENTIAL the caller then presents
//! somewhere — a workload access token goes back to this plane's own first-party calls as
//! `workloadIdentityToken`, a resource access token goes to the resource the grant is of — and
//! every consumer of a JWT reads `alg` and `kid` out of its JOSE header, finds that key in the
//! issuer's published key set and checks the signature over
//! `base64url(header) '.' base64url(claims)` (RFC 7515 §5.2). A token whose header names the
//! unsecured algorithm of RFC 7515 §6, or whose third segment is empty, is one no issuer
//! signed: a client that refuses such a value rejects it before it is ever presented, so a flow
//! that works against AWS cannot be carried out against it. So the tokens minted here are
//! SIGNED, and a token that could not be signed is not issued at all.
//!
//! The signing identity behind them is per REGION: a token names the issuing authority of the
//! Region the request was signed for ([`super::workload_access_token_issuer`]), and that
//! authority is what signs it. This module therefore holds one key pair per Region a token has
//! been minted in, each generated the first time that Region is asked for and standing for the
//! life of the process, and publishes the PUBLIC half of every one of them as the key set
//! ([`identity_token_key_set`]) a verifier in this same process checks a token against. The
//! `kid` names the Region, so the entry a verifier finds and the header of the token that
//! named it cannot describe different keys.
//!
//! What a signing key IS — the key pair, the `kid` that names it, the public JWK a key set
//! publishes and the compact serialization a signed token travels in — is the workspace's one
//! JOSE signing seam ([`::service_common::jws_signing`]), beside the reading that verifies such
//! a token, so none of it is laid out here. What this module decides is only which algorithm
//! this issuer signs under and that it holds one key per Region.
//!
//! An in-process COMPUTATION over data: it opens no listener, spawns nothing, reads nothing off
//! the host, and no private parameter leaves it — only a signature comes back out.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use ::service_common::jws_signing::SigningKey;

/// The `alg` of every token this plane signs, and of the JWK it publishes for the key that
/// signed it: RSASSA-PKCS1-v1_5 using SHA-256 (RFC 7518 §3.3), named by the seam that signs
/// under it. It is the algorithm the JOSE header of a token of this plane names, and the one
/// every JOSE verifier implements, so a relying party handed such a token can check it.
pub const IDENTITY_TOKEN_SIGNING_ALGORITHM: &str = ::service_common::jws_signing::RS256;

/// The `typ` the JOSE header of a workload access token carries: this plane's workload access
/// token is read as a JWT, so its header names that media type (RFC 7519 §5.1).
pub const WORKLOAD_ACCESS_TOKEN_HEADER_TYPE: &str =
    ::service_common::jws_signing::TOKEN_HEADER_TYPE;

/// The `typ` the JOSE header of a RESOURCE access token carries: an OAuth 2.0 access token in
/// JWT form names the media type RFC 9068 §2.1 registers for one, which is what distinguishes
/// it from an identity token for a consumer that reads both.
pub const RESOURCE_ACCESS_TOKEN_HEADER_TYPE: &str = "at+jwt";

/// The most REGIONS this plane holds a signing key for at once.
///
/// Not an AWS quota: THIS emulator's own ceiling on a store that grows by one key pair per
/// Region a token has been minted in. The Region is the one the minting request was signed for,
/// so the ceiling is what keeps a caller from growing this process by signing in Region after
/// Region. It is far above the Regions AWS publishes, so no legitimate caller meets it; a mint
/// that would need a key past it signs nothing, and its caller answers its own server error
/// rather than handing out a token no key signed.
pub const MAX_IDENTITY_TOKEN_SIGNING_REGIONS: usize = 64;

/// The signing keys this plane holds, one per Region, keyed by that Region.
///
/// Generating a key pair is CPU-bound work measured in milliseconds, so it is done ONCE per
/// Region — never per request — and a Region whose key could not be generated holds none, in
/// which case no token of it is signed and none is issued.
static SIGNING_KEYS: OnceLock<Mutex<BTreeMap<String, SigningKey>>> = OnceLock::new();

/// The store above, locked. A lock poisoned by a panic elsewhere is read through rather than
/// propagated: the keys behind it are immutable once inserted, so what it holds is intact, and a
/// token is still signed by the key this plane already published.
fn held_keys() -> MutexGuard<'static, BTreeMap<String, SigningKey>> {
    SIGNING_KEYS
        .get_or_init(|| Mutex::new(BTreeMap::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// What the `kid` of every key signing for `region` starts with: the Region itself, which is
/// what a relying party reads the signing Region of a token of this plane out of the header by.
#[must_use]
pub fn identity_token_kid_prefix(region: &str) -> String {
    format!("{region}-")
}

/// The key this plane signs the tokens of `region` with, generated on first use, or `None` when
/// no key could be generated at all and when this process already holds keys for
/// [`MAX_IDENTITY_TOKEN_SIGNING_REGIONS`] Regions.
fn signing_key(region: &str) -> Option<SigningKey> {
    let mut held = held_keys();
    if let Some(key) = held.get(region) {
        return Some(key.clone());
    }
    if held.len() >= MAX_IDENTITY_TOKEN_SIGNING_REGIONS {
        return None;
    }
    let key = SigningKey::generate(IDENTITY_TOKEN_SIGNING_ALGORITHM)?
        .with_kid_prefix(&identity_token_kid_prefix(region));
    held.insert(region.to_string(), key.clone());
    Some(key)
}

/// The JSON Web Key Set (RFC 7517 §5) this plane publishes for the tokens it mints: the PUBLIC
/// half of every key it holds and nothing private, through the shared rendering of that document
/// ([`::service_common::jws_signing::key_set`]).
///
/// A verifier holding this document checks a token this plane minted exactly as RFC 7515 §5.2
/// defines ([`::service_common::jwt::verify`]), which is what makes the signature on a minted
/// token worth anything — whichever Region's key signed it, each entry being found by the `kid`
/// the token's own header names.
#[must_use]
pub fn identity_token_key_set() -> ::serde_json::Value {
    ::service_common::jws_signing::key_set(held_keys().values())
}

/// `claims` as a compact JWS signed with the key of `region`, with `header_type` as the media
/// type its JOSE header names: the header also names the algorithm and the `kid` a verifier
/// finds that key by in [`identity_token_key_set`], which names the Region.
///
/// `None` when nothing could be signed, so a token of this plane is either SIGNED or not issued
/// — a third segment that is not a signature is a token no issuer vended, and the caller answers
/// its own server error rather than handing one out.
#[must_use]
pub fn signed_identity_token(
    region: &str,
    claims: &::serde_json::Value,
    header_type: &str,
) -> Option<String> {
    signing_key(region)?.signed_compact_jws_typed(claims, header_type)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a token this plane mints is a SIGNED compact JWS — three non-empty segments, a
    /// header naming a real signing algorithm and the key of the Region it was signed for, and a
    /// signature that verifies against the key set this plane publishes.
    ///
    /// The rows differ along the three things the token is made of: the claim set signed, the
    /// media type the header names, and the Region whose key signs it.
    #[test]
    fn a_minted_token_verifies_against_the_published_key_set() {
        for (case, region, header_type, claims) in [
            (
                "the claims of a workload access token",
                "us-east-1",
                WORKLOAD_ACCESS_TOKEN_HEADER_TYPE,
                ::serde_json::json!({"sub": "demo.agent", "workloadName": "demo.agent"}),
            ),
            (
                "the claims of a resource access token",
                "us-east-1",
                RESOURCE_ACCESS_TOKEN_HEADER_TYPE,
                ::serde_json::json!({"sub": "user-1", "scope": "read write"}),
            ),
            (
                "an empty claim set",
                "us-east-1",
                WORKLOAD_ACCESS_TOKEN_HEADER_TYPE,
                ::serde_json::json!({}),
            ),
            (
                "another Region's key",
                "eu-west-3",
                WORKLOAD_ACCESS_TOKEN_HEADER_TYPE,
                ::serde_json::json!({"sub": "other.agent"}),
            ),
        ] {
            let token = signed_identity_token(region, &claims, header_type)
                .unwrap_or_else(|| panic!("case {case:?}: nothing was signed"));
            let segments: Vec<&str> = token.split('.').collect();
            assert_eq!(
                segments.len(),
                3,
                "case {case:?}: a compact JWS has three segments, got {token:?}"
            );
            assert!(
                segments.iter().all(|segment| !segment.is_empty()),
                "case {case:?}: every segment of a signed JWS is populated, got {token:?}"
            );
            // The reading that refuses an unsecured token is the one every consumer makes.
            let read = ::service_common::jwt::read(&token)
                .unwrap_or_else(|defect| panic!("case {case:?}: it does not read: {defect}"));
            assert_eq!(
                read.algorithm, IDENTITY_TOKEN_SIGNING_ALGORITHM,
                "case {case:?}: expected {IDENTITY_TOKEN_SIGNING_ALGORITHM}, got {:?}",
                read.algorithm
            );
            assert_eq!(
                read.header.get("typ").and_then(::serde_json::Value::as_str),
                Some(header_type),
                "case {case:?}: expected the header to name {header_type}, got {:?}",
                read.header
            );
            let kid = read.header.get("kid").and_then(::serde_json::Value::as_str);
            assert!(
                kid.is_some_and(|kid| kid.starts_with(&identity_token_kid_prefix(region))),
                "case {case:?}: expected a kid naming {region}, got {:?}",
                read.header
            );
            let verified = ::service_common::jwt::verify(&token, &identity_token_key_set())
                .unwrap_or_else(|defect| panic!("case {case:?}: it does not verify: {defect}"));
            assert_eq!(
                verified.claims,
                *claims.as_object().expect("a claim set is a JSON object"),
                "case {case:?}: expected the claims as signed, got {:?}",
                verified.claims
            );
        }
    }

    /// RULE: the key set publishes the PUBLIC half alone, and one Region's key signs that
    /// Region's tokens alone — asking twice for the same Region answers the key it already
    /// published, so a relying party that fetched the set keeps finding the key that signed the
    /// tokens it holds.
    #[test]
    fn each_region_keeps_its_own_key_and_publishes_no_private_parameter() {
        let kid_of = |case: &str, token: &str| {
            ::service_common::jwt::read(token)
                .unwrap_or_else(|defect| panic!("case {case:?}: it does not read: {defect}"))
                .header
                .get("kid")
                .and_then(::serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let mut named: Vec<String> = Vec::new();
        for region in ["ap-south-1", "eu-central-1"] {
            let first = signed_identity_token(
                region,
                &::serde_json::json!({"sub": "probe"}),
                WORKLOAD_ACCESS_TOKEN_HEADER_TYPE,
            )
            .unwrap_or_else(|| panic!("case {region:?}: nothing was signed"));
            let again = signed_identity_token(
                region,
                &::serde_json::json!({"sub": "probe-2"}),
                WORKLOAD_ACCESS_TOKEN_HEADER_TYPE,
            )
            .unwrap_or_else(|| panic!("case {region:?}: nothing was signed twice"));
            let (first, again) = (kid_of(region, &first), kid_of(region, &again));
            assert_eq!(
                first, again,
                "case {region:?}: a Region keeps the key it published, got {first:?} then \
                 {again:?}"
            );
            named.push(first);
        }
        assert_ne!(
            named[0], named[1],
            "case \"two Regions\": each Region names its own key, got {named:?}"
        );

        let published = identity_token_key_set();
        let keys = published["keys"]
            .as_array()
            .unwrap_or_else(|| panic!("case \"the key set\": expected keys, got {published}"));
        assert!(
            named
                .iter()
                .all(|kid| keys.iter().any(|key| key.get("kid")
                    .and_then(::serde_json::Value::as_str)
                    == Some(kid.as_str()))),
            "case \"the key set\": expected every key a token names to be published, got \
             {published}"
        );
        for key in keys {
            for parameter in ["d", "p", "q", "dp", "dq", "qi", "oth"] {
                assert!(
                    key.get(parameter).is_none(),
                    "case {parameter:?}: a published entry carries no private parameter, got \
                     {published}"
                );
            }
        }
    }
}
