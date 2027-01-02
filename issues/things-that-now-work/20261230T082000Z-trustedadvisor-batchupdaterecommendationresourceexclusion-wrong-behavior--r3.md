Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: 78f60af1fed07ab228fc4dab9489bd8dcca90da7

# The value-echo rule's bound is justified by a claim that "every member this service models declares a @length maximum", which the crate's own cursor doc refutes

_Filed: 2026-12-30T08:20:00Z_
_Operation: BatchUpdateRecommendationResourceExclusion | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `78f60af1fed07ab228fc4dab9489bd8dcca90da7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::service::validation::with_submitted_values` is the crate's one home for rule 2 (a `ValidationException` clause echoes the bytes the caller submitted, read back off the built input past the framework's own 256-byte elision). Its doc justifies why the shared restoring walk's 16 KiB ceiling can never truncate a value a caller was allowed to send, and it does so with a UNIVERSAL claim about this service's model: "every member this service models declares a `@length` maximum under it — 10000 on `nextToken`, the largest".

The crate itself refutes that claim elsewhere, about the same model: `crate::state::encode_token`'s doc says "The model bounds only part of a scope's text — the Region code both resource lists filter on carries no `@length` at all". The model agrees with `state.rs`, not with `validation.rs`: `ListRecommendationResourcesRequest$regionCode` and `ListOrganizationRecommendationResourcesRequest$regionCode` are plain `String` members with no `length` and no `pattern` at all, and several other input members (`maxResults`, `isExcluded`, `afterLastUpdatedAt`) declare no `@length` either — the quantifier is false, not merely imprecise.

Nothing on the wire changes today: a member with no constraint trait can produce no `Violation`, so `regionCode` never reaches a clause and the ceiling argument's CONCLUSION still holds. The defect is that the crate's one statement of the echo bound is supported by in-crate evidence the crate elsewhere contradicts, so the next maintainer who adds or audits an input member follows this sentence, reads "every member … declares a `@length` maximum", and concludes that every value a clause can echo is bounded by 10000 — which is exactly the premise `state.rs:2119-2122` was written to deny. The fix is to state the bound over the members whose values can reach a clause (those carrying a constraint trait), leaving every response and every existing test byte-identical.

## Evidence

The universal claim — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/service/validation.rs:491-495`:

```
/// The ceiling on ONE restored value is the shared walk's own (16 KiB): every member this
/// service models declares a `@length` maximum under it — 10000 on `nextToken`, the
/// largest — so a value inside its modelled maximum is always echoed whole, and a value
/// past that ceiling keeps the framework's shortened rendering rather than sizing one
/// clause by the request.
pub(super) fn with_submitted_values(
```

The same crate, about the same model — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:2119-2122`:

```
/// the model declares for the member it travels on, however long the filter values of
/// the request were. The model bounds only part of a scope's text — the Region code
/// both resource lists filter on carries no `@length` at all, and the AWS
/// resource ARN `ListRecommendationsForResource` is taken under ends in a
```

The model, which supports `state.rs` — `smithy_query(query="shape", shape="ListRecommendationResourcesRequest")`:

```
"regionCode": {"target": "String", "httpQuery": "regionCode", "doc": "<p>The AWS Region code of the resource</p>"}
```

(no `length`, no `pattern`; `ListOrganizationRecommendationResourcesRequest$regionCode` is declared identically, while the members the sentence does name carry `"length": {"min": 4, "max": 10000}` on `nextToken` and `{"min": 20, "max": 2048}` on the ARNs.)

The caller of the quoted function, which is wrapped around every one of the 12 operations — `src/service.rs:328-330`: `let collections = rendered_collections(input, schema); let violations = validation::with_submitted_values(violations, input, schema, &collections);`, reached for every operation through `wrap_operations!` at `src/service.rs:143-158`.

Test coverage that pins the refusal sentences and must stay unchanged: `tests/all/validation_message_rendering.rs` (the clause/envelope rows, e.g. `:794` `"Value '0' at 'maxResults' failed to satisfy constraint: Member must have value …"`) and `tests/all/refusal_sentence_one_builder.rs` — neither asserts anything about `regionCode`, which carries no constraint to fail.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/service/validation.rs` and read lines 491-495: the doc of `with_submitted_values` bounds the echo with "every member this service models declares a `@length` maximum under it — 10000 on `nextToken`, the largest".
2. Open `src/state.rs` and read lines 2119-2122: the crate's cursor-encoding doc states the opposite about the same model — "the Region code both resource lists filter on carries no `@length` at all".
3. Run `smithy_query(query="shape", shape="ListRecommendationResourcesRequest", model_path="services/service-com-amazonaws-trustedadvisor-trustedadvisor/smithy-model/com-amazonaws-trustedadvisor-trustedadvisor.json")` and observe `regionCode` is `{"target": "String", "httpQuery": "regionCode"}` — no `length` member at all, so the universal claim in validation.rs is false and the statement in state.rs is the accurate one.
4. Observe that no response changes either way: a member with no constraint trait raises no `Violation`, so the fix is to re-state the bound over the members whose values can reach a clause.
