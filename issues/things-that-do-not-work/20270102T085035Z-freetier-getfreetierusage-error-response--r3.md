Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.freetier#AWSFreeTierService
Issue-Commit: 28b64bb40cc99bd6d8caab97667e3952919264d3

# GetFreeTierUsage words a ValidationException for an unknown Dimension that its own enum re-check makes unreachable

_Filed: 2027-01-02T08:50:35Z_
_Operation: GetFreeTierUsage | Class: error-response_

> _Note: this issue was identified against the code base at commit `28b64bb40cc99bd6d8caab97667e3952919264d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`check_dimension` carries a refusal sentence (`KNOWN_DIMENSION`) that it documents as "What the service states when the dimension a comparison names is not one a usage record carries a value for". No request can ever be answered with it.

Two layers above it already guarantee the opposite:

1. `DimensionValues$Key` targets the modelled `Dimension` enum, which the framework's constraint walk enforces in front of `handle`, and the handler re-checks the same set for itself (rule 8) at the top of `check_dimension`, refusing with the walk's own clause.
2. `crate::state::dimension_kind` answers `Some(..)` for every one of the seven values that enum declares, because `UsageRecord::dimension_value` has an arm for each of `SERVICE`, `OPERATION`, `USAGE_TYPE`, `REGION`, `FREE_TIER_TYPE`, `DESCRIPTION` and `USAGE_PERCENTAGE`.

So by the time `let Some(kind) = crate::state::dimension_kind(key) else { return Err(validation(KNOWN_DIMENSION)); }` runs, `key` is necessarily one of those seven and the `else` arm is dead. The defect is the census, not the branch: `crate::state::stated_validation`'s own doc lists this operation as carrying the `[Message = …]` envelope "for every condition its own filter and pagination checks raise", and `KNOWN_DIMENSION` is documented as one of those conditions — yet it is a sentence the service never states, so the crate's record of what `GetFreeTierUsage` can refuse a caller with is wrong, and a reader extending the dimension table (or dropping an arm from `dimension_value`) cannot tell from these docs whether the refusal is live.

## Evidence

The documented trigger, services/service-com-amazonaws-freetier-awsfreetierservice/src/ops/get_free_tier_usage.rs:289-297:
  "/// What the service states when the dimension a comparison names is not one\n/// a usage record carries a value for (`crate::state::dimension_kind`).\n...\nconst KNOWN_DIMENSION: &str = \"The dimension must be one a Free Tier usage record carries\";"

The branch that would state it, get_free_tier_usage.rs:557-559:
  "let Some(kind) = crate::state::dimension_kind(key) else {\n        return Err(validation(KNOWN_DIMENSION));\n    };"

The re-check that makes it unreachable, get_free_tier_usage.rs:524-534:
  "let key = dimensions.key.as_str();\n    // `Key` is an enum member, so the framework refuses a value outside it\n    // before `handle` runs; checking here as well keeps the refusal a 400\n    // `ValidationException` whatever the boundary does with a value the enum\n    // does not declare...\n    let key_member = member_path(path, DIMENSION_KEY_MEMBER);\n    if let Some(message) = crate::state::declared_enum_value_refusal(&key_member, key) {\n        return Err(stated_verbatim(&message));\n    }"

The value set that check resolves, from the model: `smithy_query(query="shape", shape="Dimension")` -> `"values": ["SERVICE", "OPERATION", "USAGE_TYPE", "REGION", "FREE_TIER_TYPE", "DESCRIPTION", "USAGE_PERCENTAGE"]`.

And the mapping that answers every one of them, src/state.rs:426-437:
  "pub fn dimension_value(&self, key: &str) -> Option<DimensionValue> {\n        let text = match key {\n            \"SERVICE\" => &self.service,\n            \"OPERATION\" => &self.operation,\n            \"USAGE_TYPE\" => &self.usage_type,\n            \"REGION\" => &self.region,\n            \"FREE_TIER_TYPE\" => &self.free_tier_type,\n            \"DESCRIPTION\" => &self.description,\n            \"USAGE_PERCENTAGE\" => return Some(DimensionValue::Number(self.usage_percentage())),\n            _ => return None,\n        };"
reached through src/state.rs:524-528:
  "pub fn dimension_kind(key: &str) -> Option<DimensionKind> {\n    UsageRecord::default()\n        .dimension_value(key)\n        .map(|value| value.kind())\n}"

The census that counts the dead sentence as a live condition, src/state.rs:909-914:
  "/// WHICH refusals carry it is a property of the OPERATION that states them and\n/// not of the condition... Its callers are the two operations whose refusals are recorded\n/// wrapped: `GetFreeTierUsage`, for every condition its own filter and pagination\n/// checks raise, ..."

Test coverage: `tests/all/shared_rules.rs` drives `GetFreeTierUsage` for "every `Dimension` the model declares" (module header, lines 23-29) and `src/state/one_reading_of_an_enum_value_set.rs` pins the `Key` enum re-check at the root and nested — i.e. the suites already show every modelled `Dimension` resolving a kind, so no test exercises (or can exercise) the `KNOWN_DIMENSION` arm.

## Steps to Reproduce

1. Read services/service-com-amazonaws-freetier-awsfreetierservice/src/ops/get_free_tier_usage.rs:289-297 — the crate documents `KNOWN_DIMENSION` as the sentence the service states when a comparison names a dimension no usage record carries.
2. Read get_free_tier_usage.rs:524-534 — any `Key` outside the modelled `Dimension` enum is already refused there with the boundary walk's own clause (and by the framework walk in front of `handle`).
3. Run `smithy_query(query="shape", shape="Dimension")` — the enum declares exactly SERVICE, OPERATION, USAGE_TYPE, REGION, FREE_TIER_TYPE, DESCRIPTION, USAGE_PERCENTAGE.
4. Read src/state.rs:426-437 and :524-528 — `dimension_kind` answers `Some(..)` for each of those seven keys, so it can only answer `None` for a key the check in step 2 already refused.
5. Conclude that get_free_tier_usage.rs:557-559's `else` arm cannot be reached by any request, so the condition src/state.rs:909-914 counts among "every condition its own filter and pagination checks raise" is one the service never answers.
