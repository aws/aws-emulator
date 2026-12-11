// SPDX-License-Identifier: CC0-1.0

//! How the TOKEN VAULT family reports a vault this account does not hold.
//!
//! One concern, kept beside the store the vaults live in rather than inside any
//! one `ops/` file: `GetTokenVault` and `SetTokenVaultCMK` are the two routes
//! that resolve a `tokenVaultId`, so the sentence they refuse an unknown one
//! with comes from here and cannot be worded two ways.

use super::*;

/// The modelled not-found error for a `tokenVaultId` this account holds no token
/// vault under ("Token Vault not found").
///
/// The token vault family words this refusal in its OWN fixed sentence rather
/// than through the service-wide [`super::resource_not_found`] template: the
/// text is entirely fixed and names the resource that could not be resolved.
/// Nothing is interpolated — the identifier is the caller's own value and the
/// remedy does not depend on it — so both vault routes report a missing vault in
/// exactly these words. The model states no message text, so the wording is the
/// recorded one.
pub fn token_vault_not_found() -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some("Token Vault not found".to_string()),
    }
}
