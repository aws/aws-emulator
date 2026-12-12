Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 9f6d94bba048dd0c31b5bb633a96c52ec5e7dcae

# Locate the modelled `/@connections/` binding once: `modeled_uri` and `invoke_path_prefix` each re-parse the URI and re-find the same split point

_Filed: 2026-12-08T04:23:40Z_
_Operation: PostToConnection | Class: maintainability_

> _Note: this issue was identified against the code base at commit `9f6d94bba048dd0c31b5bb633a96c52ec5e7dcae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service.rs` holds the rule "where in an arriving path does the modelled `/@connections/{ConnectionId}` binding begin" TWICE, in two private functions that compute the identical split point and then return opposite halves of it:

* `modeled_uri` parses the target, takes `path_and_query()`, takes `path()`, runs `path.find(CONNECTIONS_SEGMENT)` and returns the part AT and after the hit (`&path[segment_at..]`), re-attaching scheme/authority/query;
* `invoke_path_prefix` parses the target, takes `path_and_query()?.path()`, runs the same `path.find(CONNECTIONS_SEGMENT)` and returns the part BEFORE the hit (`path[..segment_at]`).

Both are load-bearing for `PostToConnection`'s own dispatch: `override_operation` calls `invoke_path_prefix(req.uri())` to put the stage prefix to the endpoint authority, and then builds the routing view through `modeled_uri` (via `routing_view_at_modeled_path`) to decide whether the routing key is `PostToConnection` and therefore whether the oversized-payload gate applies. `manage_connections_authorization::addressed_stage` calls `invoke_path_prefix` a third time for the IAM resource.

Because the locating step is written out twice, any change to it — requiring the hit to fall on a segment boundary, taking the LAST occurrence instead of the first, handling a non-origin target differently — has to be made in both copies, and a change made in one silently desynchronises the prefix the endpoint/IAM gates are judged on from the path the operation is routed and deserialized at. The deliberate difference between the two (that `modeled_uri` answers `None` for `segment_at == 0` while `invoke_path_prefix` answers `Some("")`) is a caller-side distinction, not a difference in where the binding is located, so one helper returning both halves preserves it.

Responses and existing tests are unaffected: this is the same bytes out of the same inputs, expressed once.

## Evidence

Copy 1 — `services/service-com-amazonaws-apigatewaymanagementapi-apigatewaymanagementapi/src/service.rs:88-103`:
```
fn modeled_uri(uri: &str) -> Option<String> {
    // Parsed with the `http::Uri` parser the crate already depends on, rather than
    // split by hand: ...
    let addressed: http::Uri = uri.parse().ok()?;
    let path_and_query = addressed.path_and_query()?;
    let path = path_and_query.path();
    let segment_at = path.find(CONNECTIONS_SEGMENT)?;
    if segment_at == 0 {
        // Already the modeled path: the generated routing table resolves it.
        return None;
    }
    ...
    let modeled = format!("{}{query}", &path[segment_at..]);
```

Copy 2 — same file, `services/.../src/service.rs:170-175`:
```
fn invoke_path_prefix(uri: &str) -> Option<String> {
    let addressed: http::Uri = uri.parse().ok()?;
    let path = addressed.path_and_query()?.path();
    let segment_at = path.find(CONNECTIONS_SEGMENT)?;
    Some(path[..segment_at].to_string())
}
```

Both read the one constant that states the rule, `services/.../src/service.rs:69`:
```
const CONNECTIONS_SEGMENT: &str = "/@connections/";
```

Both copies are on `PostToConnection`'s dispatch path, `services/.../src/service.rs:430` and `:445`:
```
        if let Some(prefix) = invoke_path_prefix(req.uri()) {
            if connections_endpoint::addresses_nothing(
...
        let routing_view = routing_view_at_modeled_path(req);
```
and a third call site in `services/.../src/service/manage_connections_authorization.rs:397`:
```
    let prefix = super::invoke_path_prefix(&parts.uri.to_string())?;
```

Test coverage that pins both halves and must stay green unchanged:
* `tests/all/invoke_path_routing.rs` — `get_connection_reports_the_registry_through_the_invoke_path`, `post_to_connection_delivers_through_the_invoke_path_and_advances_last_active_at`, `delete_connection_through_the_invoke_path_removes_the_connection`, `the_modelled_failures_answer_the_same_under_an_invoke_prefix`, `a_path_that_does_not_carry_the_modelled_binding_is_not_served`;
* `tests/all/connections_error_layer.rs` — `an_addressing_that_names_no_stage_serves_nothing`, `the_endpoint_is_judged_before_the_request_it_carries`, `an_addressing_nothing_judges_is_served`;
* `tests/all/manage_connections_authorization.rs` — `the_reported_resource_masks_all_but_the_last_four_account_digits`, which drives the IAM resource through the invoke URL and therefore through copy 2.

## Steps to Reproduce

1. Open services/service-com-amazonaws-apigatewaymanagementapi-apigatewaymanagementapi/src/service.rs and read `modeled_uri` (lines 88-119) and `invoke_path_prefix` (lines 170-175): both parse the target with `http::Uri`, take `path_and_query()`, take `path()` and run `path.find(CONNECTIONS_SEGMENT)` — the identical four steps — then slice on opposite sides of the same `segment_at`.
2. Note that `override_operation` (lines 430 and 445) uses BOTH for one request — the prefix for the endpoint-authority verdict and the modelled suffix for the routing key that gates the oversized `PostToConnection` payload — and `service/manage_connections_authorization.rs:397` calls `invoke_path_prefix` again for the IAM resource.
3. Change the locating rule in one copy only (for example, require the hit to start at a `/`-delimited segment boundary, or search from the end with `rfind`) and observe that nothing forces the other copy to agree: the prefix the endpoint and IAM gates are judged on and the path the operation is routed/deserialized at can then be split at different points for the same request.
4. Expected: one helper (e.g. returning `(prefix, modelled_path_and_query)`) that both callers consume, with the `segment_at == 0` distinction kept at the call sites, so `cargo test -p service-com-amazonaws-apigatewaymanagementapi-apigatewaymanagementapi` passes byte-for-byte unchanged.
