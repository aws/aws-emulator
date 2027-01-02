Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Commit: b7f3a26ea776e82cc31835396fce1d6ff489b028

# The InvalidNextToken text copies the submitted NextToken verbatim, skipping the echo ceiling this crate declares for every handler-stated refusal

_Filed: 2026-12-27T18:05:20Z_
_Operation: ListTargets | Class: error-response_

> _Note: this issue was identified against the code base at commit `b7f3a26ea776e82cc31835396fce1d6ff489b028`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::service::validation` declares ONE ceiling for any submitted value a HANDLER (rather than the framework's constraint walk) quotes back: `pattern_refusal` routes its value through `::service_common::validation::quoted_echo`, and its own doc states the reason — "so no request can draw a longer message through a handler than through the walk".

`crate::state::invalid_next_token` is a second handler-stated refusal that quotes a submitted value, and it skips that helper: it interpolates the raw `NextToken` into the message with no call to `quoted_echo`. `NextToken` carries only a `@pattern` and NO `@length`, so nothing upstream bounds what a caller may put there — a megabyte of `a` characters satisfies `^[\w/+=]+$`, fails to decode as a page token, and is reflected whole into the `InvalidNextTokenException` body of all three paginated operations (`ListTargets`, `ListNotificationRules`, `ListEventTypes`).

This is not a new feature: the crate already owns the capping helper and already calls it one module away, for exactly this reason. It is the same omission the open issue `20261227T003827Z-...-deletenotificationrule-error-response--r2` reports for the ARN texts (`insufficient_permissions`, `no_resource_with_arn`, `no_rule_with_id`, `no_rule_with_identifier`); that issue enumerates those five functions and does not touch `invalid_next_token`, which is a distinct call site on a distinct member.

## Evidence

The rule the crate states, `src/service/validation.rs:147-165`:
```
/// The whole `ValidationException` text for a `value` a request carried at `path` that is
/// outside the `pattern` its member's shape declares.
...
/// What the clause QUOTES is held to the one ceiling a clause of this tree quotes a
/// submitted value under ([`::service_common::validation::quoted_echo`]), so
/// no request can draw a longer message through a handler than through the walk; the CHECK
/// is always made against the value as submitted.
pub(crate) fn pattern_refusal(path: &str, pattern: &str, value: &str) -> String {
    one_clause_envelope(&clause(&Violation {
        path: path.to_string(),
        kind: ViolationKind::Pattern(pattern.to_string()),
        value: Some(::service_common::validation::quoted_echo(value).into_owned()),
```

The path that skips it, `src/state.rs:1011-1013`:
```
pub fn invalid_next_token(token: &str) -> String {
    format!("Invalid nextToken parameter {token}.")
}
```
reached from `src/state.rs:1025-1030`:
```
pub fn page_start(scope: &PageScope, next_token: Option<&str>) -> Result<u64, String> {
    match next_token {
        None => Ok(0),
        Some(token) => decode_page_token(scope, token).ok_or_else(|| invalid_next_token(token)),
```
and worded by each listing handler: `src/ops/list_targets.rs:171-175`, `src/ops/list_notification_rules.rs:165-171`, `src/ops/list_event_types.rs:182-186` (`ListTargetsErrorModeled::InvalidNextTokenException(InvalidNextTokenException { message: Some(reason) })`).

Why nothing upstream bounds the value — `smithy_query(query="shape",shape="NextToken")`:
```
"NextToken": {"shape_id": "com.amazonaws.codestarnotifications#NextToken", "type": "string", "pattern": "^[\\w/+=]+$"}
```
(a `@pattern` and no `@length`; the same is true of the member on all three requests, e.g. `ListTargetsRequest$NextToken`).

The crate's own note that the echo itself is intended, `src/state.rs:999-1010`: "the wire message names the parameter and echoes its value, which is the only part of this error that tells a caller WHICH token was refused ... it is safe to echo because `NextToken` is not `@sensitive`" — it argues for echoing, never for echoing unbounded.

Test coverage: the ceiling IS pinned for the handler-stated pattern clause (`src/service/validation.rs:511-552`, `a_handler_stated_pattern_refusal_reads_as_a_walk_stated_one`, with rows at `MAX_RESTORED_ECHO` and `MAX_RESTORED_ECHO + 7`). No token test uses a long value: `tests/all/event_type_catalog_and_next_token.rs:306-341` refuses only `"notarealtoken"`, `"7"`, `"AAAA=="`, `"a/b+c="`, `"76393a33"`, `"7631"`, `"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"` and asserts `format!("Invalid nextToken parameter {token}.")`, so routing the text through `quoted_echo` leaves every existing assertion unchanged.

## Steps to Reproduce

1. Build a `NextToken` that satisfies `^[\w/+=]+$` and is far longer than `service_common::validation::MAX_RESTORED_ECHO`, e.g. 100_000 `a` characters.
2. POST /listTargets with `{"NextToken": "<that value>"}`. `page_start` cannot decode it (`src/state.rs:1028`) and the handler answers 400 `InvalidNextTokenException` whose `Message` contains all 100_000 characters.
3. Repeat against /listNotificationRules and /listEventTypes — same unbounded echo, since all three go through the one `invalid_next_token`.
4. For contrast, POST /describeNotificationRule with a 100_000-character `Arn` that is not an ARN at all: the handler-stated clause goes through `validation::pattern_refusal` (`src/service/validation.rs:162`) and the message quotes only a bounded prefix plus the byte count.
5. Compare the two bodies: one request-controlled, length-unconstrained member is capped on the path that calls `quoted_echo` and uncapped on the path that does not.
