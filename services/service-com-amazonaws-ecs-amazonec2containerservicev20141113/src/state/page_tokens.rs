// SPDX-License-Identifier: CC0-1.0

//! The continuation token a paginated read of this service hands out, and how it tells one
//! it MINTED from one a caller assembled.
//!
//! Every paginated operation here documents its token the same way — `nextToken` "should be
//! treated as an opaque identifier that is only used to retrieve the next items in a list
//! and not for other programmatic purposes" — and an opaque identifier is exactly what this
//! module makes it. Two properties follow, and a listing needs both:
//!
//! * the token discloses no record of this store. A cursor spelled as the ARN or the name
//!   the next page starts at puts a resource identifier into a value clients log, compare,
//!   cache and route on, and makes the token's FORMAT observable — so a client comes to
//!   depend on it and any later change to how a listing walks its set breaks resumption
//!   silently;
//! * a token this store did not mint for THIS listing names no position at all, so it is
//!   refused by the operation that was handed it rather than silently read as some insertion
//!   point in the sequence. That covers a value a caller built, one another store minted
//!   (another emulator process, a restarted one), and one minted for another operation or
//!   another listing scope — a cursor spelled as a plain ARN is portable across the
//!   clusters, services and Regions whose listings happen to hold it, which no real
//!   continuation token is.
//!
//! The authenticator over the cursor is the workspace's one reading of a page token
//! ([`::service_common::page_tokens::PageTokenKey`]), under a secret this store draws from
//! the system's randomness when it is created and never reveals. What this module adds is
//! only what is this service's own: the SCOPE a token is bound to, and the hexadecimal
//! spelling the authenticated bytes travel as.
//!
//! WHICH refusal a token this listing never minted earns stays the OPERATION's own: the
//! class and the sentence each paginated read answers with are properties of that operation
//! (see [`super::INVALID_NEXT_TOKEN_MESSAGE`]), and this module only answers WHAT the value
//! names — the position to carry on from, a token of this same listing minted under other
//! filter parameters, or no position at all ([`PresentedPageToken`]).

use super::*;

pub use ::service_common::page_tokens::PageTokenKey;

/// What separates a token's scope from the cursor inside it: a control character, which no
/// cluster name, service name, ARN, family name or setting name a scope or a cursor of this
/// service is built from can contain.
const CURSOR_SEPARATOR: char = '\u{1e}';

/// What separates the parts of a scope from each other, for the same reason.
const SCOPE_SEPARATOR: char = '\u{1f}';

/// The scope a listing's tokens are bound to: the operation that minted them, then the
/// parts of the request that decide WHICH set is being walked.
///
/// A token is honoured only against the scope it was minted for, so the continuation of one
/// listing can never resume another: `within` names the request's own scope as the store
/// keys it (the cluster of a service listing, the cluster and service of a deployment
/// listing, the family prefix of a revision listing).
#[must_use]
pub fn listing_scope(operation: &str, within: &[&str]) -> String {
    let mut scope = String::from(operation);
    for part in within {
        scope.push(SCOPE_SEPARATOR);
        scope.push_str(part);
    }
    scope
}

/// The `nextToken` a listing in `scope` hands back for `cursor`, the position the next page
/// resumes from.
///
/// Hexadecimal, so the token is one word of URL- and log-safe text whatever bytes the
/// authenticator holds.
#[must_use]
pub fn encode_page_token(key: &PageTokenKey, scope: &str, cursor: &str) -> String {
    ::hex::encode(key.mint(&format!("{scope}{CURSOR_SEPARATOR}{cursor}")))
}

/// The position `token` names for a listing in `scope`, or `None` for every value this
/// store did not mint for that scope: one that is not the hexadecimal of a minted token,
/// one whose authenticator does not match the cursor it travels with, and one minted for
/// another operation or another listing scope.
#[must_use]
pub fn decode_page_token(key: &PageTokenKey, scope: &str, token: &str) -> Option<String> {
    match presented_page_token(key, scope, token) {
        PresentedPageToken::Resumes(cursor) => Some(cursor),
        PresentedPageToken::FilterChanged | PresentedPageToken::Unminted => None,
    }
}

/// What a `nextToken` a paginated read was handed NAMES for that read.
///
/// Three answers, because they are three different things to tell a paginating client: the
/// position to carry on from, a token of THIS listing minted while the request's filter
/// parameters were other than they are now, and a value this store named no position with at
/// all. The last two are opposite instructions — re-issue the walk with the parameters the
/// token was minted under, against start the walk again because the cursor is not one of ours
/// — so the operation answers them with sentences of their own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresentedPageToken {
    /// The cursor the next page resumes from.
    Resumes(String),
    /// A token this store minted for the same OPERATION under another scope: it names a
    /// position in a set some other filter selected, so the request's filter parameters are
    /// not the ones the walk was started with.
    FilterChanged,
    /// A value this store named no position with: not the hexadecimal of a minted token, one
    /// whose authenticator does not match the cursor it travels with, or one minted by another
    /// store or for another operation.
    Unminted,
}

/// What `token` names for a listing in `scope` — see [`PresentedPageToken`].
#[must_use]
pub fn presented_page_token(
    key: &PageTokenKey,
    scope: &str,
    token: &str,
) -> PresentedPageToken {
    let minted = ::hex::decode(token)
        .ok()
        .and_then(|bytes| key.cursor_of(&bytes));
    let Some(minted) = minted else {
        return PresentedPageToken::Unminted;
    };
    let Some((minted_scope, cursor)) = minted.split_once(CURSOR_SEPARATOR) else {
        return PresentedPageToken::Unminted;
    };
    if minted_scope == scope {
        return PresentedPageToken::Resumes(cursor.to_string());
    }
    // A scope names the OPERATION first and the parts of the request that decide which set is
    // walked after it ([`listing_scope`]), so a token whose scope agrees on the operation and
    // on nothing else is this listing's own token under another filter.
    if scope_operation(minted_scope) == scope_operation(scope) {
        PresentedPageToken::FilterChanged
    } else {
        PresentedPageToken::Unminted
    }
}

/// The operation part of a listing scope: everything before the first scope separator.
fn scope_operation(scope: &str) -> &str {
    scope.split(SCOPE_SEPARATOR).next().unwrap_or(scope)
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// The secret THIS store's page tokens are authenticated under.
    ///
    /// Handed back by value (the key is `Copy`), so a paginated read takes it off the store
    /// and goes on to borrow the records it is about to report in the same call.
    pub fn page_token_key(&self) -> PageTokenKey {
        self.page_token_key
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A presented token is read as ONE of three things: the position it names, this
    /// listing's own token under other filter parameters, or no position at all.
    ///
    /// The rows span what the presented value differs from the minted one along: WHICH part
    /// of the scope differs (none, one filter part's value, a part added, a part dropped,
    /// the operation itself), the key it was minted under, and the values a caller can
    /// assemble instead of a token.
    #[test]
    fn a_presented_token_is_read_as_a_position_a_changed_filter_or_nothing() {
        let key = PageTokenKey::new();
        let another_store = PageTokenKey::new();
        let cursor = "arn:aws:ecs:us-east-1:000000000000:service/production/web";
        let minted_for = listing_scope("ListServicesByNamespace", &["production"]);
        let token = encode_page_token(&key, &minted_for, cursor);

        let rows: [(&str, PageTokenKey, String, String, PresentedPageToken); 7] = [
            (
                "the scope that minted it",
                key,
                minted_for.clone(),
                token.clone(),
                PresentedPageToken::Resumes(cursor.to_string()),
            ),
            (
                "the same listing filtered by another value",
                key,
                listing_scope("ListServicesByNamespace", &["staging"]),
                token.clone(),
                PresentedPageToken::FilterChanged,
            ),
            (
                "the same listing with no filter at all",
                key,
                listing_scope("ListServicesByNamespace", &[]),
                token.clone(),
                PresentedPageToken::FilterChanged,
            ),
            (
                "the same listing with a filter part added",
                key,
                listing_scope("ListServicesByNamespace", &["production", "web"]),
                token.clone(),
                PresentedPageToken::FilterChanged,
            ),
            (
                "another operation over the same filter",
                key,
                listing_scope("ListServices", &["production"]),
                token.clone(),
                PresentedPageToken::Unminted,
            ),
            (
                "another store's key",
                another_store,
                minted_for.clone(),
                token.clone(),
                PresentedPageToken::Unminted,
            ),
            (
                "a value a caller assembled",
                key,
                minted_for.clone(),
                "not a token".to_string(),
                PresentedPageToken::Unminted,
            ),
        ];

        for (case, key, scope, presented, expected) in rows {
            let read = presented_page_token(&key, &scope, &presented);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
            // And the position a listing resumes from is exactly the token that reads as one.
            assert_eq!(
                decode_page_token(&key, &scope, &presented),
                match &expected {
                    PresentedPageToken::Resumes(cursor) => Some(cursor.clone()),
                    _ => None,
                },
                "case {case:?}: expected only a resumable token to name a position"
            );
        }
    }

    /// A cursor round-trips under the key and the scope that minted it, and under nothing
    /// else: another store's key, another operation, another listing scope, and any value a
    /// caller could assemble name no position at all.
    #[test]
    fn a_cursor_round_trips_only_under_its_own_key_and_scope() {
        let key = PageTokenKey::new();
        let another_store = PageTokenKey::new();
        let scope = listing_scope("ListServices", &["production"]);
        let other_scopes = [
            listing_scope("ListServices", &["staging"]),
            listing_scope("ListServices", &[]),
            listing_scope("ListTasks", &["production"]),
            listing_scope("ListServices", &["production", "web"]),
        ];

        // Cursors spanning the positions a listing of this service names: a short name, a
        // full ARN, a composite position, one holding the separators themselves, and the
        // empty position.
        for cursor in [
            "",
            "web",
            "arn:aws:ecs:us-east-1:000000000000:service/production/web",
            "family:12",
            "a\u{1f}b\u{1e}c",
        ] {
            let token = encode_page_token(&key, &scope, cursor);
            assert_eq!(
                decode_page_token(&key, &scope, &token).as_deref(),
                Some(cursor),
                "case {cursor:?}: a minted token must name its own cursor"
            );
            assert_eq!(
                decode_page_token(&another_store, &scope, &token),
                None,
                "case {cursor:?}: another store's key must not decode this token"
            );
            assert!(
                !token.contains(cursor) || cursor.is_empty(),
                "case {cursor:?}: the token must not carry the cursor in the clear, got \
                 {token:?}"
            );
            for other in &other_scopes {
                assert_eq!(
                    decode_page_token(&key, other, &token),
                    None,
                    "case {cursor:?}: a token minted for {scope:?} must not decode in \
                     {other:?}"
                );
            }
        }

        // Values a caller could assemble, none of which this store minted for this scope.
        let minted = encode_page_token(&key, &scope, "web");
        for (case, forged) in [
            ("a plain name", "web".to_string()),
            (
                "a resource ARN",
                "arn:aws:ecs:us-east-1:000000000000:service/production/web".to_string(),
            ),
            ("empty", String::new()),
            ("not hexadecimal", "zzzz".to_string()),
            (
                "a minted token with its last byte dropped",
                minted[..minted.len() - 2].to_string(),
            ),
            (
                "the shape of a token, all zero",
                ::hex::encode(vec![
                    0_u8;
                    ::service_common::page_tokens::AUTHENTICATOR_BYTES + 4
                ]),
            ),
        ] {
            assert_eq!(
                decode_page_token(&key, &scope, &forged),
                None,
                "case {case:?}: a value this store did not mint must name no position"
            );
        }
    }
}
