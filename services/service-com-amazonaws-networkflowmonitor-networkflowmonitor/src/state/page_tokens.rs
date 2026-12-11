// SPDX-License-Identifier: CC0-1.0

//! The opaque `nextToken` every paginated LISTING of this service hands out, and the
//! one page of a key-ordered walk a token resumes.
//!
//! A listing's cursor is the service's own state, not a value a client composes: the
//! only token that resumes a walk is one a page of that listing ISSUED, and anything
//! else — a corrupted token, a truncated one, one another listing minted, one a
//! caller built to look like a cursor — names no position in the sequence of pages and
//! is refused ([`super::invalid_next_token`]).
//!
//! What tells the two apart is the workspace's one authenticated-cursor rendering
//! ([`::service_common::page_tokens`]): the position travels inside the token behind
//! an authenticator computed under a secret this store drew and never reveals
//! ([`PageTokenKey`]), so a caller cannot produce the authenticator of a position the
//! store did not hand it. The position itself stays readable to the service that
//! minted it, which is what lets a listing resume from a token it issued even after
//! the record the previous page stopped at was deleted — the cursor is compared as a
//! lower bound on the walk's key order rather than looked up.

use super::*;

pub use ::service_common::page_tokens::PageTokenKey;

/// The `nextToken` that resumes the `tag` listing at `key`.
///
/// `nextToken` is a plain `String` in the model with no documented form, so it is this
/// service's to choose: the listing's tag and the key the next page starts at,
/// authenticated under this store's key, hex-coded. Hex rather than base64 because the
/// token travels back in a query string (`?nextToken=...`), where hex needs no
/// escaping while base64's `+` would arrive as a space; the codec is the `hex` crate
/// this crate already renders digests with, not a codec written here.
pub fn page_token(token_key: &PageTokenKey, tag: &str, key: &str) -> String {
    ::hex::encode(token_key.mint(&format!("{tag}{key}")))
}

/// The key a `nextToken` resumes the `tag` listing at, or `None` when the token is not
/// one this listing issued: a value that is not hex, one whose authenticator this
/// store's key does not verify (a value a caller assembled, one another store minted,
/// one changed on the way back), one this store minted for a DIFFERENT listing, one
/// naming no key at all, and any RE-SPELLING of a token this listing issued.
///
/// The last of those is why the decoded position is resolved only from the one string
/// [`page_token`] would itself write for it: `::hex::decode` reads the upper-case and
/// mixed-case hex digits `::hex::encode` never emits, so a value whose characters
/// differ from the token this listing wrote is a value this listing did not issue.
pub fn decode_page_token(token_key: &PageTokenKey, tag: &str, token: &str) -> Option<String> {
    let raw = ::hex::decode(token).ok()?;
    let cursor = token_key.cursor_of(&raw)?;
    let key = cursor.strip_prefix(tag).filter(|key| !key.is_empty())?;
    (page_token(token_key, tag, key) == token).then(|| key.to_string())
}

/// One page of a `@paginated` list over key-ordered `(key, item)` pairs: at most
/// `max_results` items (never more than [`MAX_PAGE_SIZE`]) starting at `after`, and
/// the token that resumes after them.
///
/// An absent `max_results` asks for everything, which this service answers with at
/// most [`MAX_PAGE_SIZE`] items plus a resume token: no single call returns the whole
/// store. The returned token is `None` on the last page, so paging through yields
/// every item exactly once.
pub fn page<'a, T, I>(
    items: I,
    token_key: &PageTokenKey,
    tag: &str,
    after: Option<&str>,
    max_results: Option<i32>,
) -> (Vec<&'a T>, Option<String>)
where
    I: Iterator<Item = (&'a String, &'a T)>,
{
    // `after` is a key this listing itself handed out ([`decode_page_token`]), so it is
    // applied as a lower bound on the walk's key order rather than looked up: the walk
    // resumes even if the record the previous page stopped at is gone.
    let cursor = after.unwrap_or_default().to_string();
    let mut remaining = items.skip_while(move |(key, _)| key.as_str() < cursor.as_str());
    // A `maxResults` outside 1..25 is refused by the boundary validator before a
    // handler runs; the clamp is what makes an ABSENT one a bounded page.
    let limit = max_results.map_or(MAX_PAGE_SIZE, |value| value.clamp(1, MAX_PAGE_SIZE)) as usize;
    let page: Vec<&T> = remaining
        .by_ref()
        .take(limit)
        .map(|(_, item)| item)
        .collect();
    let next = remaining
        .next()
        .map(|(key, _)| page_token(token_key, tag, key));
    (page, next)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every listing's tag, so the rules below are asserted for all three rather than
    /// for whichever one a caller reached first.
    const TAGS: [&str; 3] = [
        MONITORS_PAGE_TAG,
        SCOPES_PAGE_TAG,
        PERFORMANCE_MONITORS_PAGE_TAG,
    ];

    /// The positions a cursor can name, differing in the form and the size of the key:
    /// a minted `scopeId`, a one-character resource name, one carrying the tags' own
    /// punctuation, a non-ASCII one, and one far longer than any record's key.
    fn keys() -> Vec<String> {
        vec![
            "00000000-0000-4000-8000-000000000001".to_string(),
            "a".to_string(),
            "monitors/1:scopes/1:".to_string(),
            "naïve-monitor-\u{1F600}".to_string(),
            "k".repeat(512),
        ]
    }

    #[test]
    fn a_minted_token_resumes_the_position_it_names() {
        let token_key = PageTokenKey::new();
        for tag in TAGS {
            for key in keys() {
                let token = page_token(&token_key, tag, &key);
                assert_eq!(
                    decode_page_token(&token_key, tag, &token),
                    Some(key.clone()),
                    "case {tag} {key:?}: expected the token to resume its own position, got {:?}",
                    decode_page_token(&token_key, tag, &token)
                );
                for other in TAGS {
                    if other == tag {
                        continue;
                    }
                    assert_eq!(
                        decode_page_token(&token_key, other, &token),
                        None,
                        "case {tag} -> {other} {key:?}: one listing's token resumes no other, got {:?}",
                        decode_page_token(&token_key, other, &token)
                    );
                }
            }
        }
    }

    #[test]
    fn a_token_this_store_did_not_issue_resumes_nothing() {
        let token_key = PageTokenKey::new();
        // A second store: its tokens are authenticated under its own key, so neither
        // store resumes the other's walk.
        let other_store = PageTokenKey::new();

        for tag in TAGS {
            for key in keys() {
                let issued = page_token(&token_key, tag, &key);
                let authenticated = token_key.mint(&format!("{tag}{key}"));
                let (authenticator, _) = authenticated
                    .split_at(::service_common::page_tokens::AUTHENTICATOR_BYTES);
                // A token carrying this position's own authenticator over another
                // position: the forgery a client can actually build, since the
                // position travels in the clear.
                let repositioned = |position: String| {
                    ::hex::encode([authenticator, position.as_bytes()].concat())
                };
                let rows = [
                    ("not hex at all", "not-a-token".to_string()),
                    ("the empty token", String::new()),
                    ("the tag alone, with no authenticator", ::hex::encode(tag)),
                    (
                        "the tag and the key, with no authenticator",
                        ::hex::encode(format!("{tag}{key}")),
                    ),
                    (
                        "this token's authenticator over the tag with no key",
                        repositioned(tag.to_string()),
                    ),
                    (
                        "this token's authenticator over another key",
                        repositioned(format!("{tag}{key}-elsewhere")),
                    ),
                    (
                        "this token's authenticator over another listing's tag",
                        repositioned(format!(
                            "{}{key}",
                            TAGS.iter()
                                .find(|other| **other != tag)
                                .expect("another listing's tag")
                        )),
                    ),
                    (
                        "the token with its last byte dropped",
                        issued[..issued.len() - 2].to_string(),
                    ),
                    (
                        "the token re-spelled in upper-case hex",
                        issued.to_uppercase(),
                    ),
                    (
                        "another store's token for the same position",
                        page_token(&other_store, tag, &key),
                    ),
                ];
                for (case, token) in rows {
                    // The one row that can fail to be a forgery: an upper-case
                    // re-spelling of a token whose own hex carries no letters is that
                    // same token, which this listing did issue.
                    if token == issued {
                        continue;
                    }
                    assert_eq!(
                        decode_page_token(&token_key, tag, &token),
                        None,
                        "case {tag} {key:?}: {case} ({token:?}) must resume nothing, got {:?}",
                        decode_page_token(&token_key, tag, &token)
                    );
                }
            }
        }
    }
}
