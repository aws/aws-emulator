Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssmguiconnect#SSMGuiConnect
Issue-Commit: 10f5c1cb1624c767400fa043a41863340d17ade1

# Caller identity and request Region are read from the Authorization header only, so a query-presigned call is decided as the account's own credential in the default Region

_Filed: 2027-01-02T14:48:19Z_
_Operation: GetConnectionRecordingPreferences | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `10f5c1cb1624c767400fa043a41863340d17ade1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

All three handlers of this service take their authorization decision through `crate::state::authorization::refusal`, and that gate resolves WHO is calling with `::emulator_server::extract_akid(&ctx.parts().headers)` — a reader that looks at the `Authorization` header and nothing else, answering the literal string `"default"` when that header is absent. The Region every gate and the record key are derived from (`crate::state::request_region`) is read the same header-only way.

A SigV4 QUERY-PRESIGNED request carries its credential scope in `X-Amz-Credential` instead of that header, and this emulator supports that form end to end for this service: `EmulatedService::can_handle` claims a request through `smithy_server_runtime::resolve_route_key`, whose second signal is the presigned-query reader, and the front door's authenticator verifies such a request's signature against the key id in the query.

For such a request this crate's gates then see nothing:

1. `extract_akid` answers `"default"`. That key id names no STS session and no IAM access key, which this crate's own gate documents as the position of the account's own published credential: `caller.account_credential` is set, `Caller::identity_is_unbounded()` is true, and the grant check is short-circuited, so `refusal` answers `None`. A presigned call signed with an IAM user's own access key is therefore SERVED — including a user whose inline policy explicitly denies `ssm-guiconnect:*`, because no document is read for the ambient identity at all and `said` is `NotStated`, never `Denied`. The same call signed in the header is refused 403, which this crate's own suites pin. So a `Get` discloses the stored preferences to a principal its policies refuse, which is exactly what the handler's own header says it must not do; a presigned `Update`/`Delete` likewise writes or removes the singleton.
2. `request_region` falls back to the default Region for a presigned request whose scope names, say, `eu-west-1`: the IAM resource ARN the decision is taken against, the Region the just-in-time node access gate is asked about, and the key the record is stored under all become `us-east-1`. That contradicts the function's own doc, which says the default is for a request that carries NO scope.
3. The audit record logs `access_key_id = default`, although `audit`'s doc says the record carries "the identity the request PRESENTED (the SigV4 access key id)" — so not even the log names the credential that was used.

One root cause (the identity/Region of a request are read from one location only), filed once on the first reporting operation whose handler calls the gate. This is NOT the already-filed Get/wrong-behavior issue about the singleton being stored globally instead of per Region, nor the open Update/wrong-behavior issue about two disagreeing well-formedness filters: both of those are about header-signed requests.

## Evidence

The rule this breaks, stated by the handler itself — `services/service-com-amazonaws-ssmguiconnect-ssmguiconnect/src/ops/get_connection_recording_preferences.rs:18-21`:
```
//! AUTHORIZED FIRST: a caller whose identity-based IAM policies do not allow this
//! action is refused with the modeled `AccessDeniedException` (403) before the
//! singleton is looked up, so the refusal tells an unauthorized caller nothing about
//! whether the resource exists ([`crate::state::authorization`]).
```
and by the gate's own module doc — `src/state/authorization.rs:7-9`:
```
//! Every operation of this service is a signed call (`sigv4`, with no `@optionalAuth`
//! operation anywhere in the model ...), and AWS
//! decides such a call against the caller's identity-based policies ahead of the service:
```

The gate reads the key id from the header only — `src/state/authorization.rs:281`:
```
    let access_key_id = ::emulator_server::extract_akid(&ctx.parts().headers);
```
What that reader answers with no such header — `vendor/server/src/lib.rs:54-66`:
```
/// Returns `"default"` if the header is missing, unparseable, or empty.
pub fn extract_akid(headers: &http::HeaderMap) -> String {
    headers
        .get("authorization")
...
        .unwrap_or("default")
```
What this crate then does with a key id nothing holds — `src/state/authorization.rs:60-64`:
```
//! * **The account's own published credential.** A request whose access key id neither STS
//!   nor IAM holds a record for resolves to [`sts_store::ambient_identity`], which is not a
//!   principal the IAM store holds policies for — the position AWS account root credentials
//!   are in. Such a request is allowed.
```
and the code that makes "allowed" skip every document — `src/state/authorization.rs:197` with `:252-254`:
```
    if !(iam::is_allowed(said, Decision::NotStated) || caller.identity_is_unbounded()) {
```
```
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }
```
(`account_credential` is set at `src/state/authorization.rs:306`: `account_credential: identity.arn == sts_store::ambient_identity().arn,`; the IAM long-term-key rescue at `:319-328` looks the same `access_key_id` up, so `"default"` rescues nothing.)

That a presigned request IS claimed by this service and IS authenticated — `src/service.rs:166-169`:
```
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
```
`vendor/server/src/lib.rs:1686-1692`:
```
fn resolve_route_key_from(uri: &http::Uri, headers: &http::HeaderMap) -> Option<String> {
    service_from_sigv4(headers)
        .or_else(|| service_from_sigv4_query(uri))
```
`vendor/server/src/lib.rs:1706-1712`:
```
/// A presigned request (an S3 presigned URL is the common case) carries its SigV4
/// scope in the query string instead of an `Authorization` header, so the primary
/// [`service_from_sigv4`] reader never sees it.
pub fn service_from_sigv4_query(uri: &http::Uri) -> Option<String> {
    let credential = query_param_value(uri, "X-Amz-Credential")?;
```
`vendor/server/src/request_authentication.rs:244-249`:
```
    fn of(parts: &Parts) -> Option<Self> {
        let header = parts.headers.get(http::header::AUTHORIZATION);
        let field = |name: &str| match header {
            Some(header) => authorization_field(header.to_str().ok()?, name),
            None => presigned_field(parts, &format!("X-Amz-{name}")),
```

The Region side — `src/state/authorization.rs:131-141` states the rule:
```
/// The region this request was signed for, defaulting to [`DEFAULT_REGION`].
///
/// The only region a request carries is the one in its SigV4 credential scope, so that is
/// what the region-scoped resource ARN below is built from
```
and `:142-144`: "It is THE ONE reading of a request's Region in this service", implemented at `:152-154` as `ssm_store::request_region(parts)`, which is header-only — `services/service-com-amazonaws-ssm-amazonssm/src/state.rs:4816-4827`:
```
/// The region this request was signed for, from its SigV4 credential scope; the
/// emulator's default region when it carries none.
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
```

The audit side — `src/state.rs:888-891`:
```
/// carries the operation, the identity the request PRESENTED (the SigV4 access key id,
/// which is an identifier and not a secret), the request target it named, and the
/// outcome;
```
against `src/state.rs:988`:
```
        access_key_id = %audit_field(&::engine::extract_akid(&parts.headers)),
```

Test coverage: every suite signs in the HEADER and none presigns, so the path is unpinned in either direction — `src/state/one_region_per_request.rs:166-171`:
```
fn authorization(access_key_id: &str, region: &str, service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{region}/{service}/aws4_request, \
```
and `src/state/authorization.rs:360-366` / `tests/all/connection_recording_preferences.rs` build the same header form.

## Steps to Reproduce

1. Mount this service together with IAM, STS and Systems Manager on ONE engine (the set `src/state/one_region_per_request.rs::build_router` assembles) and enroll `eu-west-1` in just-in-time node access through SSM `CreateDocument`.
2. Create an IAM user with one inline policy that explicitly DENIES `ssm-guiconnect:*` on `*`, and mint a long-term access key for it (`CreateUser` + `PutUserPolicy` + `CreateAccessKey`, as that suite does).
3. Call `POST /UpdateConnectionRecordingPreferences` with a valid body, signed in the HEADER with that key for `eu-west-1`: observe 403 `AccessDeniedException` — the explicit deny is honoured.
4. Send the SAME call with NO `Authorization` header and the scope in the query instead: `POST /UpdateConnectionRecordingPreferences?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=<AKID>%2F20260101%2Feu-west-1%2Fssm-guiconnect%2Faws4_request&X-Amz-Date=<now>&X-Amz-Expires=60&X-Amz-SignedHeaders=host&X-Amz-Signature=<sig>`. `resolve_route_key` claims it for this service through `service_from_sigv4_query` (vendor/server/src/lib.rs:1688) and the authenticator reads its scope from the query (vendor/server/src/request_authentication.rs:248).
5. Observe HTTP 200: in the handler `extract_akid(&ctx.parts().headers)` returned `"default"`, so `caller.account_credential` was set (src/state/authorization.rs:306) and `identity_is_unbounded()` short-circuited the grant check (src/state/authorization.rs:197) — the user's deny was never consulted.
6. Call `POST /GetConnectionRecordingPreferences` presigned the same way with that same denied user's key: 200 with the stored preferences, although the handler's own header says an unauthorized caller must learn nothing about whether the resource exists.
7. Observe the Region symptom: a presigned Get signed in the header for `us-east-1` returns the record the presigned `eu-west-1` call wrote, while a header-signed Get for `eu-west-1` answers 404 — the record was filed under the default Region and the enrollment gate was asked about the default Region, not the one the presigned scope named.
8. Observe the log line for these calls: `access_key_id=default`, so the record does not name the credential that was presented.
