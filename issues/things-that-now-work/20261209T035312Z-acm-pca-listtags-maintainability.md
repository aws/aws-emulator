Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 30a41cad614460d16db6cba90b30c5667b64a7d0

# ListTags hand-rolls the page-token codec and the page-size rule that state.rs already holds and the crate's other four listings call

_Filed: 2026-12-09T03:53:11Z_
_Operation: ListTags | Class: maintainability_

> _Note: this issue was identified against the code base at commit `30a41cad614460d16db6cba90b30c5667b64a7d0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate has one page-token codec and one page-size rule in `src/state.rs` — `encode_page_token`/`decode_page_token` (hex of `<listing>\u{1f}<key>`, with the stamp checked and an empty key refused), `listing_of_certificate_authority` for a listing that is the pair (operation, CA), and `page_size_within(max_results, ceiling)` with `MAX_RESULTS_CEILING` — and four of the five paginated reads go through them: ListCertificateAuthorities, ListPermissions, ListCertificateAuthorityAssociations and ListCertificateAuthorityReplicas.

ListTags is the one listing that writes both rules out again inside its own module: a private `TOKEN_SEPARATOR: char = '\u{1f}'`, its own `encode_next_token`/`decode_next_token` performing the same hex encode, the same separator split, the same "the stamp must be this CA's" check and the same non-empty-key check; and its own page-size clamp with the ceiling spelled as the literal `1_000` instead of `crate::state::MAX_RESULTS_CEILING`. So the crate holds two copies of one codec and two spellings of one ceiling, which can drift (change the separator, the hex framing or the ceiling in state.rs and four listings move while ListTags does not — nothing fails to compile).

The copies are byte-for-byte replaceable: `encode_page_token(arn, key)` produces exactly `hex(arn + '\u{1f}' + key)`, which is what `encode_next_token` produces today, and `decode_page_token(arn, token)` accepts exactly the tokens `decode_next_token` accepts (same stamp equality, same empty-key refusal). For the page size, `page_size_within(input.max_results, MAX_RESULTS_CEILING)` returns the same page for every request this operation can receive, because a CA holds at most `MAX_TAGS_PER_CERTIFICATE_AUTHORITY = 50` tags (state.rs:2490), far below both the current `usize::MAX` fallback and the 1 000 ceiling. Folding the copies in therefore leaves every response byte-identical and every existing test passing.

This is the same rule the previously fixed ListPermissions maintainability issue consolidated for the other three listings; ListTags was not among the copies it named.

## Evidence

The duplicated codec — services/service-com-amazonaws-acmpca-acmprivateca/src/ops/list_tags.rs:277-313:
```
/// The byte that separates the two fields of a token. Outside the `Arn` pattern
const TOKEN_SEPARATOR: char = '\u{1f}';
...
fn encode_next_token(arn: &str, key: &str) -> String {
    ::hex::encode(format!("{arn}{TOKEN_SEPARATOR}{key}"))
}
...
fn decode_next_token(token: &str, arn: &str) -> Result<String, ListTagsError> {
    ...
    let bytes = ::hex::decode(token).map_err(|_| invalid())?;
    let decoded = ::std::string::String::from_utf8(bytes).map_err(|_| invalid())?;
    let (token_arn, key) = decoded.split_once(TOKEN_SEPARATOR).ok_or_else(invalid)?;
    if token_arn != arn || key.is_empty() {
        return Err(invalid().into());
    }
    Ok(key.to_string())
}
```
The crate's own codec for exactly that — src/state.rs:634-655:
```
/// The separator between a cursor's listing and the key it resumes at: an ASCII unit
/// separator, which no ARN and no listing name contains.
const PAGE_TOKEN_SEPARATOR: char = '\u{1f}';
...
pub fn encode_page_token(listing: &str, key: &str) -> String {
    ::hex::encode(format!("{listing}{PAGE_TOKEN_SEPARATOR}{key}"))
}
...
pub fn decode_page_token(listing: &str, token: &str) -> Option<String> {
    let decoded = String::from_utf8(::hex::decode(token).ok()?).ok()?;
    let (stamped, key) = decoded.split_once(PAGE_TOKEN_SEPARATOR)?;
    (stamped == listing && !key.is_empty()).then(|| key.to_string())
}
```
plus src/state.rs:611-620 `listing_of_certificate_authority` ("Such a listing is the pair (operation, CA) … so a cursor it mints names both").

The duplicated page-size rule — src/ops/list_tags.rs:234-241:
```
        // `MaxResults` is `range 1..1000`, refused outside that at the boundary, so a
        // request that names it asks for at least one item; one that does not asks for
        // every tag the CA holds (at most `TagList`'s 50). The clamp is defensive rather
        // than load-bearing ...
        let page_size = input
            .max_results
            .map_or(usize::MAX, |max| max.clamp(1, 1_000) as usize);
```
against the crate's helper — src/state.rs:574-591:
```
pub const MAX_RESULTS_CEILING: i32 = 1_000;
...
pub fn page_size_within(max_results: Option<i32>, ceiling: i32) -> usize {
    let requested = max_results.unwrap_or(ceiling);
    requested.clamp(1, ceiling) as usize
}
```
The four siblings that call the shared pair instead: src/ops/list_permissions.rs:241-244 and :285-309; src/ops/list_certificate_authority_associations.rs:178-181, :232-235, :248; src/ops/list_certificate_authority_replicas.rs:179-182, :243-246, :256; src/ops/list_certificate_authorities.rs:178-182 and :234.

Tests that must stay green and unchanged: tests/all/tag_listing.rs:195 (`paging_walks_every_tag_exactly_once_whatever_max_results_asks_for`), :265 (`max_results_is_honoured_on_its_bounds_and_refused_past_them`), :306 (`list_tags_refuses_a_continuation_token_it_did_not_issue`, including another CA's token) and :369 (`the_tags_member_is_present_whatever_the_ca_holds`).

## Steps to Reproduce

1. Open src/ops/list_tags.rs:277-313 and src/state.rs:634-655 side by side: the separator constant, the hex framing, the stamp comparison and the empty-key refusal are the same rule written twice.
2. Compare src/ops/list_tags.rs:239-241 with src/state.rs:588-591: the same clamp, with the ceiling spelled `1_000` in one place and `MAX_RESULTS_CEILING` in the other.
3. Change `PAGE_TOKEN_SEPARATOR` (or the hex framing, or `MAX_RESULTS_CEILING`) in src/state.rs: ListCertificateAuthorities, ListPermissions, ListCertificateAuthorityAssociations and ListCertificateAuthorityReplicas all move, ListTags silently does not, and the crate still compiles.
4. Check that the copies are interchangeable: `encode_page_token(arn, key)` is `hex(arn + U+001F + key)`, identical to `encode_next_token(arn, key)`, and `page_size_within(max, MAX_RESULTS_CEILING)` yields the same page as the current clamp for every request, since a CA holds at most MAX_TAGS_PER_CERTIFICATE_AUTHORITY = 50 tags (src/state.rs:2490).
