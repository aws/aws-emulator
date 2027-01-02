Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: 7d9e8e2b89a2c8f6015261f27449d8f03ad15607

# The store-unavailable suite states that 23 of 25 operations declare InternalServerException, where the model declares it for 24

_Filed: 2026-12-27T01:02:39Z_
_Operation: DescribeSafetyRule | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7d9e8e2b89a2c8f6015261f27449d8f03ad15607`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/state_roundtrip.rs` is the suite that pins the class every handler answers an unreachable store in. The doc on its `UNAVAILABLE_CODE` constant states, as a fact about the shipped model, how many operations declare that shape: "23 of its 25 operations declare" it. The model declares `InternalServerException` for 24 of the 25 operations — every one except `DescribeSafetyRule`.

The crate's own code says the same thing: `DescribeSafetyRule` is the ONE operation that has to widen the shape in through `extra_errors`, and it is the only `extra_errors` list in `src/ops/` that names `InternalServerException` at all (every other widening in the crate names `AccessDeniedException`, `ServiceQuotaExceededException` or `ValidationException`). So the suite's count claims that TWO operations of this service do not declare the server-fault shape, while both the model and the crate's own widening list say exactly one does not.

The statement is the suite's justification for asserting one single refusal across the whole surface, so a reader auditing which operations needed the shape widened in — the question the neighbouring `#[operation_error]` attributes answer — is sent to the wrong number by the one comment that states it.

## Evidence

Repo side (the claim), services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/tests/all/state_roundtrip.rs:77-80:
```
/// The error code a store-less engine earns: this service's server-fault shape, which the
/// service models (`smithy_query(query="shape",shape="InternalServerException")`) and 23
/// of its 25 operations declare.
const UNAVAILABLE_CODE: &str = "InternalServerException";
```

Model side: `smithy_query(query="digest")` lists `InternalServerException` in the `errors` of every operation except one — `"DescribeSafetyRule": {... "errors": ["ResourceNotFoundException", "ValidationException"] ...}` — i.e. 24 of 25 declare it, not 23.

Crate side (same conclusion, one operation): src/ops/describe_safety_rule.rs:92 is the only `extra_errors` entry in the crate naming the shape —
```
    extra_errors = ["AccessDeniedException", "InternalServerException"]
```
and its module doc, src/ops/describe_safety_rule.rs:73, states
```
//! * `InternalServerException` (HTTP 500) — widened in through `extra_errors` (see below):
```
while the other nine `extra_errors` lists in `src/ops/` (update_safety_rule.rs:90, get_resource_policy.rs:97, untag_resource.rs:93, list_tags_for_resource.rs:97, delete_safety_rule.rs:80, list_associated_route53_health_checks.rs:105, create_safety_rule.rs:129, tag_resource.rs:98) name no `InternalServerException`.

Test coverage: `an_engine_carrying_no_store_earns_one_refusal_from_every_operation` (tests/all/state_roundtrip.rs:302) and `the_engine_this_emulator_mounts_reaches_the_store_in_every_operation` (line 337) both read `UNAVAILABLE_CODE`; neither asserts the count, so nothing fails on the stale number.

## Steps to Reproduce

1. Read services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/tests/all/state_roundtrip.rs:77-80 and note the claim "23 of its 25 operations declare" InternalServerException.
2. Run smithy_query(query="digest") against services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/smithy-model/com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig.json and count the operations whose `errors` include `InternalServerException`: 24 of 25 — only `DescribeSafetyRule` omits it (its errors are `ResourceNotFoundException`, `ValidationException`).
3. Grep `extra_errors` under src/ops/: only src/ops/describe_safety_rule.rs:92 widens `InternalServerException` in, confirming one operation — not two — lacks the declaration.
