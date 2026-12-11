Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 3ec76f63adbd75ba60ca5a40ee34169138219cbd

# A forged nextToken carrying a listing's own tag is accepted as an arbitrary cursor, though decode_page_token documents that a token the listing never issued is refused

_Filed: 2026-12-10T12:44:52Z_
_Operation: ListScopes | Class: pagination_

> _Note: this issue was identified against the code base at commit `3ec76f63adbd75ba60ca5a40ee34169138219cbd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The three paginated listings of this crate (`ListScopes`, `ListMonitors`, `ListPerformanceMonitors`) validate `nextToken` by hex-decoding it and checking only that the decoded bytes START WITH the listing's tag. Everything after the tag is taken verbatim as the resume key and fed to `crate::state::page` as a raw lower bound on the store's key order — nothing checks that the key is one this listing ever handed out, or that it names anything in the store.

So `nextToken = hex("scopes/1:" + <any string>)` is NOT refused: it is served. Because the cursor is applied as `skip_while(key < cursor)`, an invented key that sorts after every stored id silently yields a successful 200 with an empty `scopes` list and no `nextToken` — i.e. "you have reached the end of the listing" — and an invented key that sorts in the middle resumes the walk mid-store, silently skipping every earlier record. A paginating client that corrupts, truncates or hand-builds a cursor is told it has finished the scan instead of being told its cursor is bad.

This contradicts the rule the crate states for exactly this helper in three places (the helper's own doc, the handler comment, and the suite's module doc): a token this listing did not issue is REFUSED with `ValidationException`, not served as a page. The handler-level `ValidationException` branch exists and is reached for every forgery that lacks the tag; the tag prefix is simply not a check that the token was issued.

## Evidence

The helper's own doc asserts the property the code does not have — services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:1812-1824:
```
/// The key a `nextToken` resumes the `tag` listing at, or `None` when the token is
/// not one this listing issued.
///
/// The tag is what makes that check real: a token has to decode to this listing's
/// own prefix, so neither a hex string a caller invented nor a token another
/// listing minted resumes a walk from an arbitrary lower bound.
pub fn decode_page_token(tag: &str, token: &str) -> Option<String> {
    let decoded = String::from_utf8(::hex::decode(token).ok()?).ok()?;
    decoded
        .strip_prefix(tag)
        .filter(|key| !key.is_empty())
        .map(ToString::to_string)
}
```
`strip_prefix(tag)` accepts ANY non-empty remainder, so "a hex string a caller invented" that happens to carry the tag DOES resume "a walk from an arbitrary lower bound" — the sentence directly above the code.

The raw lower bound it becomes — src/state.rs:1867-1868:
```
    let cursor = after.unwrap_or_default().to_string();
    let mut remaining = items.skip_while(move |(key, _)| key.as_str() < cursor.as_str());
```
(no lookup of `cursor`, no membership check; src/state.rs:1806-1807 states this is deliberate for ISSUED tokens: "the service can always resume from a token it issued ... because the cursor is compared as a lower bound rather than looked up").

The handler comment that states the refusal rule — src/ops/list_scopes.rs:155-172:
```
        // `nextToken` is this service's own opaque cursor: a token of any other
        // shape — including one `ListMonitors` issued — was never issued by THIS
        // listing, so it is refused rather than served as "start from the
        // beginning".
        let after = match input.next_token.as_deref() {
            None => None,
            Some(token) => {
                match crate::state::decode_page_token(crate::state::SCOPES_PAGE_TAG, token) {
                    Some(cursor) => Some(cursor),
                    None => {
                        return Err(ListScopesErrorModeled::ValidationException(
                            crate::state::invalid_next_token(),
```
The same comment and the same `decode_page_token`-only gate sit on src/ops/list_monitors.rs:161-178 and src/ops/list_performance_monitors.rs:161-179.

Test coverage that pins the intent but misses this case — tests/all/scope_listing.rs:9-11: "`maxResults` items with a `nextToken` that resumes after the last one — and refuses a `nextToken` this listing did not issue." and tests/all/scope_listing.rs:288-304, which enumerates the forgeries it checks:
```
    // A token this listing did NOT issue is refused with the modelled 400 rather
    // than served as "start from the beginning" — including hex that decodes
    // cleanly but carries another listing's tag or no cursor at all.
    let rows = [
        ("not hex at all", "not-a-token".to_string()),
        ...
        ("hex of arbitrary text", hex::encode("zzzz")),
        ("hex of the tag with no key", hex::encode("scopes/1:")),
        (
            "hex of the monitors listing's tag",
            hex::encode(format!("monitors/1:{}", ids[0])),
        ),
    ];
```
Every row either is not hex, or decodes without this listing's tag, or decodes to the tag with an EMPTY key — so every row is caught by the two conditions `decode_page_token` actually implements. The one combination the rule claims to cover and the code does not — this listing's tag followed by a key it never minted, e.g. `hex::encode("scopes/1:zzzzzz")` — is absent from the table, so nothing pins the current behaviour.

The tag constants whose values make the forgery trivial: src/state.rs:1791 `pub const SCOPES_PAGE_TAG: &str = "scopes/1:";`, src/state.rs:1791/1795 (`MONITORS_PAGE_TAG = "monitors/1:"`), src/state/performance_monitors.rs:61 (`PERFORMANCE_MONITORS_PAGE_TAG = "performance-monitors/1:"`) — and src/state.rs:1802-1804 confirms the encoding "is not a secret and is trivially reversible".

## Steps to Reproduce

1. Create more than one scope so `ListScopes` has records to walk (sign requests for two different Regions, since `SCOPE_QUOTA` is 1 per Region): `POST /scopes` twice with a valid `targets` list.
2. `GET /scopes` — 200, both scopes listed, confirming the store is non-empty.
3. Confirm the intended refusal still works: `GET /scopes?nextToken=<hex of "zzzz">` — 400 `ValidationException` "NextToken provided isn't valid." (this is the path tests/all/scope_listing.rs:288-304 pins).
4. Now hand back a token carrying this listing's own tag and an invented key: `GET /scopes?nextToken=73636f7065732f313a7a7a7a7a7a7a` (= hex of `scopes/1:zzzzzz`). Expected per src/state.rs:1812-1817 and src/ops/list_scopes.rs:155-158 — 400 `ValidationException`, because no page of this listing ever issued that token. Actual — 200 with `{"scopes":[]}` and no `nextToken`: every scope (ids begin with `0`, which sorts before `z`) is skipped by `skip_while(key < cursor)` at src/state.rs:1868, so the client is told the scan is complete.
5. Mid-walk variant that silently drops records: note the two scope ids from step 2, take the LATER one as `<id2>`, and call `GET /scopes?nextToken=<hex of "scopes/1:" + id2>` — 200 listing only the second scope, i.e. an invented cursor resumed the walk from an arbitrary lower bound and skipped the first scope, with no token having been issued for that position.
6. Same two steps against `GET /monitors?nextToken=<hex of "monitors/1:" + <a monitor name>>` and `GET /performance-monitors?nextToken=<hex of "performance-monitors/1:" + <a name>>` — the shared helper makes both behave identically.
