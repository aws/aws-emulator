Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Commit: 54ad81ed4d10830321aef550a050bb9e7fb2bd1e

# can_handle claims every path under /revocations, although its own comment says a path the model does not publish must reach the router's 404

_Filed: 2026-12-07T16:08:43Z_
_Operation: GetRevocationStatus | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `54ad81ed4d10830321aef550a050bb9e7fb2bd1e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`EmulatedService::can_handle` states, in its own comment, that this service's claim is narrowed to the one URI path its model publishes (`GET /revocations`) so that a request addressed at this endpoint on any other path reaches the router's `404 UnknownService` rather than this service. The code implements that narrowing with `service_common::claims_modeled_path(parts, crate::ROUTE_PATH_SEGMENTS)`, whose own documentation says it compares only the FIRST URI path segment, by exact segment equality.

The two do not say the same thing. A request such as `GET /revocations/anything` (or `GET /revocations/revocations`) addressed at `data-signer.<region>.amazonaws.com` has first path segment `revocations`, so `claims_modeled_path` returns true and this service claims a path its model does not bind. The framework then resolves no route for it, `override_operation` returns `None`, and `override_routing_error` also returns `None` (its `missing_required_query_parameters` requires `uri.path().trim_matches('/') == "revocations"` exactly), so the answer is the restJson1 routing-error default — HTTP 501 `NotImplemented` — from this service, instead of the router's `404 UnknownService` the comment promises.

The shared crate already publishes the helper that implements the rule the comment states: `service_common::claims_modeled_route`, documented as "the request's resolved routing key names this endpoint, and this service's own model binds a route for the request" — "[`claims_request`]'s rule with its path conjunct sharpened from 'a first path segment my model declares' to 'a whole route my model binds'". Nothing pins the current behaviour: the router test that exists for this claim only exercises a path with a DIFFERENT first segment.

## Evidence

The rule this crate states — `services/service-com-amazonaws-signerdata-signerdataplane/src/service.rs:150-155`:
```
        // The claim is also narrowed to this service's own modeled URI path space
        // (`/revocations`), read through the SHARED
        // `service_common::claims_modeled_path` — the one home of that reading, which
        // mirrors the framework's own discriminator including both of its edge cases —
        // so a request addressed at this endpoint on a path this model does not publish
        // reaches the router's own `404 UnknownService` rather than this service.
```
The code under it — `services/service-com-amazonaws-signerdata-signerdataplane/src/service.rs:161-166`:
```
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) if key == ENDPOINT_PREFIX => {
                service_common::claims_modeled_path(parts, crate::ROUTE_PATH_SEGMENTS)
            }
            _ => false,
        }
```
What that helper actually compares — `services/common/src/lib.rs:1723-1740`:
```
/// Whether `parts` addresses a path inside `path_segments` — the model-derived first
/// URI path segments a service declares (`crate::ROUTE_PATH_SEGMENTS`).
...
/// `POST /` claims the root path without claiming every path. Matching is EXACT
/// segment equality, deliberately never a prefix test.
pub fn claims_modeled_path(parts: &http::request::Parts, path_segments: &[&str]) -> bool {
    if path_segments.is_empty() {
        return true;
    }
    match first_path_segment(parts.uri.path()) {
```
The narrower helper the same shared crate already publishes — `services/common/src/lib.rs:1703-1720`:
```
/// This is [`claims_request`]'s rule with its path conjunct sharpened from "a first path
/// segment my model declares" to "a whole route my model binds", which is how AWS itself
/// dispatches a REST request once the endpoint host has chosen the service.
...
pub fn claims_modeled_route(
    parts: &http::request::Parts,
    route_keys: &[&str],
    definition: &dyn ErasedServiceDefinition,
) -> bool {
    routes_to_any(parts, route_keys) && addresses_modeled_route(parts, definition)
}
```
Why a claimed-but-unbound path is answered 501 rather than 404 — `services/service-com-amazonaws-signerdata-signerdataplane/src/service.rs:229-240` (the handler's own account of the default) :
```
        // router's required-binding check rejects the only route it has whenever one
        // of those query parameters is absent — and the protocol default would then
        // answer 501 `NotImplemented`, claiming nobody implemented the operation when
        // what actually happened is that the request left a required parameter out.
...
        let missing = missing_required_query_parameters(req)?;
```
and `missing_required_query_parameters` bails out for any other path — `services/service-com-amazonaws-signerdata-signerdataplane/src/service.rs:458-461`:
```
    let uri: http::Uri = req.uri().parse().ok()?;
    if uri.path().trim_matches('/') != REVOCATIONS_PATH_SEGMENT {
        return None;
    }
```
The framework's own table confirms the default for this protocol — `vendor/smithy-server-runtime/src/pre_dispatch.rs:30`:
```
//! | awsJson / restJson1 | **501** `NotImplemented` | no (falls to `InternalServerError`) | caller-supplied |
```
Test coverage: the only test of this claim exercises a path with a different FIRST segment, so the sub-path case is unpinned — `core/router/tests/all/signer_data_plane_endpoint_claim.rs:64-67`:
```
/// The one URI path the data plane's model publishes, and a path it does not (the control
/// plane's profile space), for the rows that must reach nobody.
const MODELLED_PATH: &str = "/revocations";
const UNPUBLISHED_PATH: &str = "/signing-profiles/Claim_Probe";
```
and the row that uses it — `core/router/tests/all/signer_data_plane_endpoint_claim.rs:251-259`:
```
            // The data plane's key is narrowed to the path space its model publishes: a path
            // it does not bind reaches the router's own 404 instead.
            "the data plane's key on a path its model does not publish",
            DATA_PLANE_KEY,
            UNPUBLISHED_PATH,
            Some(DATA_PLANE_KEY),
            vec![],
```

## Steps to Reproduce

1. Read `services/service-com-amazonaws-signerdata-signerdataplane/src/service.rs:150-166`: the comment promises that a request at this endpoint on a path the model does not publish reaches the router's `404 UnknownService`, and the code implements it with `service_common::claims_modeled_path`.
2. Read `services/common/src/lib.rs:1723-1740`: `claims_modeled_path` compares only `first_path_segment(parts.uri.path())` against `ROUTE_PATH_SEGMENTS` (for this crate: the single segment `revocations`).
3. Conclude that `GET /revocations/anything` signed for (or host-addressed at) `data-signer` is CLAIMED by this service, although `/revocations/anything` is not a route this model binds.
4. Follow the request through the service: `override_operation` resolves no routing key, and `override_routing_error` returns `None` because `missing_required_query_parameters` requires `uri.path().trim_matches('/') == "revocations"` (`src/service.rs:458-461`).
5. Per `vendor/smithy-server-runtime/src/pre_dispatch.rs:30`, the restJson1 routing-error default is HTTP 501 `NotImplemented`, so this service answers 501 for a path it does not publish instead of the promised router-level `404 UnknownService`.
6. Note that nothing pins the current behaviour: the router claim test only covers `UNPUBLISHED_PATH = "/signing-profiles/Claim_Probe"`, a different first path segment (`core/router/tests/all/signer_data_plane_endpoint_claim.rs:64-67, 251-259`).
