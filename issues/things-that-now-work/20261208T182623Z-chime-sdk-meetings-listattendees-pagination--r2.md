Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Commit: 48c28d476ccd93c1df731679440a15fd034de2ba

# A case-flipped rendering of a NextToken this listing never issued is honoured as a page boundary

_Filed: 2026-12-08T18:26:23Z_
_Operation: ListAttendees | Class: pagination_

> _Note: this issue was identified against the code base at commit `48c28d476ccd93c1df731679440a15fd034de2ba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListAttendees` mints its `NextToken` as LOWER-CASE hexadecimal (`hex::encode`) and refuses, with the modelled `BadRequestException`, any value "this listing did not issue". But the reader decodes with `hex::decode(token)`, which accepts upper- and mixed-case hex digits as well, so the upper-cased spelling of an issued token — a string `encode_page_token` can never produce, and therefore a value this listing never handed out — decodes to the same bytes, passes `PageTokenKey::cursor_of` and resumes the listing with HTTP 200.

That contradicts the crate's own statement of the rule in two places: `decode_page_token`'s doc enumerates "every way one can fail to be a token of this listing" (not hexadecimal at all / not minted by this store / minted for another listing) and claims the function answers `None` "for any value that listing did not issue", while `encode_page_token`'s doc states hexadecimal is "this service's spelling for every opaque value it hands out". The handler is written on the strength of that claim: it treats a `None` from the decoder as the only way to detect a boundary the caller assembled. A rendering the encoder cannot emit is exactly such a value, and it is served instead of refused.

The gap is in the decoder's acceptance set, not in the authenticator: the whole-token HMAC still has to verify, so a caller must already hold a genuine token's bytes. The defect is that the service answers a boundary for a token form it never offered, which is the one thing the quoted doc and the handler comment say cannot happen.

## Evidence

The encoder — lower-case hex only, with the doc that calls it this service's one spelling (services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state.rs:1211-1220):
```
/// service's spelling for every opaque value it hands out, which also travels unchanged in
/// the `next-token` query string the operation binds the member to; 2 characters per byte
/// keeps the result far inside the modelled length 0..4096.
pub fn encode_page_token(key: &PageTokenKey, scope: &str, next_id: &str) -> String {
    hex::encode(key.mint(&format!(
```

The decoder — the doc that claims completeness, and the case-insensitive decode under it (same file, :1222-1233):
```
/// The position `token` resumes the listing of `scope` at, or `None` for any value that
/// listing did not issue.
///
/// Three ways a value names no boundary here, which is every way one can fail to be a
/// token of this listing: it is not hexadecimal at all; it is not a token this store
/// minted ([`PageTokenKey::cursor_of`] answers `None` — too short, tampered with, or
/// minted under another store's key, which is what a caller assembling its own value
/// cannot get past); or it was minted for ANOTHER listing, whose position means nothing
/// here. The caller refuses such a token rather than seeking its own listing to a position
/// the caller chose.
pub fn decode_page_token(key: &PageTokenKey, scope: &str, token: &str) -> Option<String> {
    let bytes = hex::decode(token).ok()?;
```
`hex::decode` accepts `0-9`, `a-f` AND `A-F`, so `hex::decode(ISSUED.to_ascii_uppercase())` yields the identical bytes `hex::encode` produced; nothing after that line can tell the two renderings apart.

The handler that relies on the decoder being complete (src/ops/list_attendees.rs:183-197):
```
        let resume_at = match requested_token {
            None => None,
            Some(token) => {
                match crate::state::decode_page_token(&page_token_key, &listing, token) {
                    Some(attendee_id) => Some(attendee_id),
                    // A token this listing did not issue carries no boundary OF THIS
                    // listing, so the request cannot be served: refuse it rather than
                    // resuming at a position the caller chose, which would answer with
                    // attendees skipped and nothing saying any were.
                    None => {
                        return Err(ListAttendeesErrorModeled::BadRequestException(
                            crate::state::invalid_pagination_token(),
                        )
```

Test coverage: `tests/all/meeting_attendee_lifecycle.rs:1060-1165` states the rule — "Only a `next-token` THIS listing issued names a page boundary in it: every other value is refused with the modelled `BadRequestException` (HTTP 400) ... whether a caller assembled it, altered one the listing issued, or was handed it by a different listing" — and its rows cover "not hexadecimal at all", a bare/hex-wrapped `AttendeeId`, a made-up authenticator, a token with its first/last byte changed, truncated, extended, and tokens of other listings and other stores. No row re-cases an issued token (`with_byte_changed` at :1048-1057 flips a `'0'`/`'1'` character, not case), so nothing in the crate pins the current acceptance, and refusing the non-issued rendering leaves every existing assertion and every issued token's behaviour unchanged.

## Steps to Reproduce

1. CreateMeeting(ClientRequestToken='tok-token-case', MediaRegion='us-east-1', ExternalMeetingId='ext-token-case') and note the MeetingId.
2. CreateAttendee three times on that meeting (ExternalUserId='u1','u2','u3').
3. GET /meetings/<MeetingId>/attendees?max-results=1 and copy the `NextToken` from the body — it is lower-case hexadecimal, as `encode_page_token` renders it.
4. GET /meetings/<MeetingId>/attendees?max-results=1&next-token=<the token upper-cased> — observe HTTP 200 and the second attendee returned, i.e. the listing resumed at a boundary from a token string it never issued.
5. Contrast with the rows the suite does cover (for example the same token with its last byte changed), which are refused HTTP 400 BadRequestException 'Invalid pagination token' per src/state.rs:1222-1233 and src/ops/list_attendees.rs:183-197.
