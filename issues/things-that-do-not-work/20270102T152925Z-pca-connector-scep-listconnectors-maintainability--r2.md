Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: 8b11cb0204bdb970422619f48d59211d128d1438

# Share the pagination-token wrapping-schema reading instead of keeping a second copy

_Filed: 2027-01-02T15:29:25Z_
_Operation: ListConnectors | Class: maintainability_

> _Note: this issue was identified against the code base at commit `8b11cb0204bdb970422619f48d59211d128d1438`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Both `@paginated` listings of this service word an unminted `NextToken` through `crate::state::unminted_pagination_token_message`, whose number comes from `payload_wrapping_schema` — a 20-line computation (take the leading base64 group, pad it with zero sextets, base64url-decode it, read the first two octets as a big-endian `i16`) plus its two constants `BASE64_GROUP` and `ZERO_SEXTET`.

That computation, its two constants and even its doc prose exist a second time, character-for-character, in `service-com-amazonaws-pcaconnectorad-pcaconnectorad/src/state.rs`. The copy is not accidental: the doc comment directly above this crate's copy says so and names the intended fix ("the two are to be migrated onto one shared statement rather than copied again"), so the crate itself records that the rule is stated twice and can drift — a change to the padding character, the group width or the signedness in one copy silently leaves the other answering a different number for the same token.

The fix is a pure extraction into the workspace crate both copies already depend on for the decode step (`service_common`, already reached here as `::service_common::jwt::decode_base64url`). No response body, status, message or error code changes, and no existing test changes: the function is identical in both copies.

## Evidence

The copy is admitted in this crate, immediately above the function:

`services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:1340-1342`:
```
/// `services/service-com-amazonaws-pcaconnectorad-pcaconnectorad/src/state.rs` states the same
/// reading for the sibling connector service, written before this one; the two are to be
/// migrated onto one shared statement rather than copied again.
```

This crate's copy — `services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:1343-1362`:
```
fn payload_wrapping_schema(next_token: &str) -> i16 {
    let mut leading: String = next_token.chars().take(BASE64_GROUP).collect();
    while leading.chars().count() < BASE64_GROUP {
        leading.push(ZERO_SEXTET);
    }
    // The base64url codec this workspace already reads opaque token payloads with, so this
    // service introduces no second decoder.
    let octets = ::service_common::jwt::decode_base64url(&leading).unwrap_or_default();
    i16::from_be_bytes([
        octets.first().copied().unwrap_or_default(),
        octets.get(1).copied().unwrap_or_default(),
    ])
}

/// The number of characters one base64 group spells three octets in (RFC 4648 §4).
const BASE64_GROUP: usize = 4;

/// The base64 character for six zero bits, which a token shorter than one group is read as if
/// padded with.
const ZERO_SEXTET: char = 'A';
```

The second copy — `services/service-com-amazonaws-pcaconnectorad-pcaconnectorad/src/state.rs:1012-1031`:
```
fn payload_wrapping_schema(next_token: &str) -> i16 {
    let mut leading: String = next_token.chars().take(BASE64_GROUP).collect();
    while leading.chars().count() < BASE64_GROUP {
        leading.push(ZERO_SEXTET);
    }
    // The base64url codec this workspace already reads opaque token payloads with,
    // so this service introduces no second decoder.
    let octets = ::service_common::jwt::decode_base64url(&leading).unwrap_or_default();
    i16::from_be_bytes([
        octets.first().copied().unwrap_or_default(),
        octets.get(1).copied().unwrap_or_default(),
    ])
}

/// The number of characters one base64 group spells three octets in (RFC 4648 §4).
const BASE64_GROUP: usize = 4;

/// The base64 character for six zero bits, which a token shorter than one group is
/// read as if padded with.
const ZERO_SEXTET: char = 'A';
```

Callers in this crate (both listings reach the one message builder, which is the only caller of the duplicated computation):
- `services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/list_connectors.rs:225`: `message: crate::state::unminted_pagination_token_message(failure, operation, next_token),`
- `services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/list_challenge_metadata.rs:291`: `message: crate::state::unminted_pagination_token_message(failure, operation, next_token),`
- `services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:1325`: `payload_wrapping_schema(next_token)`

Test coverage that must stay unchanged: `services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/tests/all/pagination_token_wrapping_schema.rs` pins the wire message for both listings — "`<n>` the leading 16 bits of the token's payload read as a big-endian signed integer" (lines 9-12) — with every row's expected number "worked out BY HAND from the token's own text, never read back from the implementation" (lines 20-24). `tests/all/page_cursor_authenticity.rs` covers which tokens are refused at all.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs` at line 1340 and read the doc comment admitting the copy, then the function at 1343-1362 and the constants at 1358 and 1362.
2. Open `services/service-com-amazonaws-pcaconnectorad-pcaconnectorad/src/state.rs` at lines 1012-1031 and compare: the body, both constants and the inline comment are identical.
3. Change one copy (e.g. the `ZERO_SEXTET` padding character or the `i16` signedness) and observe that only that service's `ValidationException` message for an unminted `NextToken` moves, while the other keeps the old reading — the drift the comment anticipates.
4. Fix: move the computation and its two constants into `service_common` (already a dependency of both crates, used here for `::service_common::jwt::decode_base64url`) and have both `state.rs` copies call it; `tests/all/pagination_token_wrapping_schema.rs` and `tests/all/page_cursor_authenticity.rs` must pass unchanged.
