Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.agentregistry#AgentRegistry
Issue-Commit: d5065fd78acba90ce4eddb933c37a7ec01d096a6

# The 403 refusal concatenates the caller's registry identifier into AccessDeniedException$message, which the model bounds at 2048 characters

_Filed: 2026-12-28T16:53:55Z_
_Operation: ListDiscoverableRegistryRecords | Class: error-response_

> _Note: this issue was identified against the code base at commit `d5065fd78acba90ce4eddb933c37a7ec01d096a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The two registry-scoped discovery reads (`ListDiscoverableRegistryRecords`, `SearchDiscoverableRegistryRecords`) take their IAM decision against a resource string produced by `crate::state::authorization::resolved_registry_resource`. When the store holds no such registry and the request named it by ARN, that function returns the caller's identifier VERBATIM (`carried_registry_resource`). `not_authorized` then concatenates that resource into a fixed sentence together with the principal ARN, the action and the reason clause, and puts the whole thing in `AccessDeniedException$message`.

The model bounds `AccessDeniedException$message` at 2048 characters (it targets `NonBlankString`), while it bounds `RegistryIdentifier` at 2048 characters too. A request naming an unheld registry at the identifier's own modelled maximum therefore produces a `message` of (2048 + ~130 for the fixed text, the principal ARN, the action and the reason) characters — a response member outside the constraint its own member schema declares. The overflow is reachable precisely because the module makes the decision BEFORE the registry is resolved ("a read is refused or allowed before it resolves the registry"), so the unheld-registry branch that echoes the identifier verbatim is on the normal 403 path. Nothing in the crate states or enforces a bound on the concatenated sentence.

The batch read is NOT affected: `authorize_batch_entry` discards IAM's sentence and answers the fixed `BATCH_READ_NOT_AUTHORIZED` text, which "carries no variable part, so nothing of the request reaches it". That is exactly what makes the two registry-scoped reads the inconsistent pair.

This is a different code path and a different error shape from the already-open 404 finding on `crate::state::registry_not_found` / `ResourceNotFoundException$message`; the 403 path goes through `authorization::not_authorized` and is unbounded independently of it.

## Evidence

Smithy (smithy_query query="shape" shape="AccessDeniedException"):
```
"AccessDeniedException": {"errorKind": "client", "httpError": 403, "members": {"message": {"target": "NonBlankString", "length": {"min": 1, "max": 2048}, "pattern": "^[\\s\\S]+$"}}}
```

Smithy (smithy_query query="shape" shape="RegistryIdentifier"):
```
{"type": "string", "length": {"min": 1, "max": 2048}, "pattern": "^(arn:aws(-[^:]+)?:agent-registry:[a-z0-9-]+:[0-9]{12}:registry/)?[a-zA-Z0-9]{12,16}$"}
```
Both `(-[^:]+)?` (the partition suffix) and `[a-z0-9-]+` (the Region segment) are unbounded in that expression, so an ARN of exactly 2048 characters matches it. It is the shape `ListDiscoverableRegistryRecordsRequest$registryId` (an `@httpLabel`) and `RegistryIdList`'s member both target.

services/service-com-amazonaws-agentregistry-agentregistry/src/state/authorization.rs:112-129 — the judged resource is the identifier as sent when the registry is not held:
```
pub fn resolved_registry_resource<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    identifier: &str,
) -> String {
    if let Some(published) = crate::state::owner::published_registry_arn(engine, identifier) {
        return published;
    }
    if let Some(carried) = carried_registry_resource(identifier) {
        return carried.to_string();
    }
```

services/service-com-amazonaws-agentregistry-agentregistry/src/state/authorization.rs:273-285 — the unbounded concatenation into the modelled member:
```
fn not_authorized(
    principal: &str,
    action: &str,
    resource: &str,
    reason: &str,
) -> AccessDeniedException {
    AccessDeniedException {
        message: Some(format!(
            "User: {principal} is not authorized to perform: {action} on resource: \
             {resource} {reason}"
        )),
    }
}
```
No length check anywhere between the input bound and this `format!`.

The call path, services/service-com-amazonaws-agentregistry-agentregistry/src/ops/list_discoverable_registry_records.rs:273-283:
```
        crate::state::authorization::authorize(
            &*self.engine,
            ctx,
            Self::NAME,
            &crate::state::authorization::resolved_registry_resource(
                &*self.engine,
                ctx,
                &input.registry_id,
            ),
        )
        .map_err(ListDiscoverableRegistryRecordsErrorModeled::AccessDeniedException)?;
```
and the same in services/service-com-amazonaws-agentregistry-agentregistry/src/ops/search_discoverable_registry_records.rs:261-272 (`for registry_id in &input.registry_ids { ... resolved_registry_resource(&*self.engine, ctx, registry_id) ... }`).

The contrasting sibling, services/service-com-amazonaws-agentregistry-agentregistry/src/state/authorization.rs:150-156 and :179-181 — the batch read's refusal carries no request value, so it cannot overflow:
```
/// The fixed text the BATCH read words its own refusal with.
/// ... It carries no variable part, so nothing of the
/// request reaches it.
const BATCH_READ_NOT_AUTHORIZED: &str = "Caller is not authorized to read the requested records.";
...
    authorize(engine, ctx, operation, &resource).map_err(|_| AccessDeniedException {
        message: Some(BATCH_READ_NOT_AUTHORIZED.to_string()),
    })
```

Test coverage: `tests/all/discovery_read_authorization.rs:80-81` only ever exercises short identifiers — `const REGISTRY: &str = "abc123def456";` / `const ABSENT_REGISTRY: &str = "zzz999999999";` — and `tests/all/discovery_read_authorization.rs:246-258 refusal_message` builds the expected resource as `registry_arn(registry_id_of(identifier))`, i.e. a freshly minted short ARN, so no existing test pins a 403 message at or past the member's declared bound. `:621 authorization_is_decided_before_the_registry_is_resolved` and `:680 the_resource_judged_is_the_one_each_read_names` pin the unheld-registry 403 path itself with those short values.

## Steps to Reproduce

1. Build a registry ARN of exactly 2048 characters that satisfies `RegistryIdentifier`'s pattern, e.g. "arn:aws:agent-registry:" (23 chars) + "a".repeat(1990) + ":000000000000:registry/" (23 chars) + "abc123def456" (12 chars). Both the `@pattern` and the `@length(min:1,max:2048)` the framework checks before `handle` runs admit it.
2. Seed an engine whose store holds NO registry with that id, and a caller (assumed-role session) whose identity-based policies allow nothing — the setup `tests/all/discovery_read_authorization.rs` uses for its default-deny rows.
3. POST that value as the percent-encoded `{registryId}` label of `/registries/{registryId}/discoverable-records-list` (or as `{"registryIds":["<the 2048-char ARN>"]}` to `/discoverable-records-search`).
4. The handler reaches `crate::state::authorization::authorize` (list_discoverable_registry_records.rs:273) with the resource produced by `resolved_registry_resource`; the registry is not held, so `carried_registry_resource` hands back the 2048-character identifier verbatim (authorization.rs:120-122).
5. `authorize` finds no allowing statement and returns `not_authorized(...)` (authorization.rs:242-247 -> :273-285).
6. Observe the 403 body's `message`: "User: <principal> is not authorized to perform: agent-registry:ListDiscoverableRegistryRecords on resource: " + <2048 chars> + " because no identity-based policy allows the agent-registry:ListDiscoverableRegistryRecords action" — well past the `@length(max: 2048)` that `AccessDeniedException$message` declares.
