Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.licensemanagerlinuxsubscriptions#LicenseManagerLinuxSubscriptions
Issue-Commit: 73c149cf552d92ccfa5c02ee1f4582b3b719c916

# Drop the unreachable Filter$Operator enum re-check in validate_filters

_Filed: 2026-12-11T10:54:35Z_
_Operation: ListLinuxSubscriptionInstances | Class: maintainability_

> _Note: this issue was identified against the code base at commit `73c149cf552d92ccfa5c02ee1f4582b3b719c916`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::validate_filters` is the shared filter pre-check both discovery lists run before they select (`ListLinuxSubscriptionInstances` and `ListLinuxSubscriptions`). Two of its three branches state rules the model cannot express and are live: `Filter$Name` carries no modelled constraint at all, and an ABSENT `Values` member is model-legal. The third branch is not: it re-states the domain of the modelled `Operator` enum, which the framework's boundary walk already refuses before any handler runs, so the branch can never fire and the sentence it carries (`Filters.Operator must be one of ["Contains", "Equal", "NotEqual"], got ...`) is a response no client can ever receive.

The operator domain is therefore stated twice inside this crate: once by the generated input schemas the framework validates against (`Filter$Operator` targets the `Operator` enum) plus the generated `OPERATOR_VALUES` table, and once by hand in the state module with its own wording. The hand-written copy is dead code that reads as live refusal logic — a later reader (or a later test) can easily be written against a message the service cannot produce.

The fix is to delete the operator branch only (lines 1440-1446) and the clause of the doc comment that announces it, keeping the `Name` and absent-`Values` branches. Every response stays byte-identical, because the deleted branch is unreachable, and no existing test changes.

## Evidence

The hand-written re-check — `src/state.rs:1440-1446`:
```
        if let Some(operator) = filter.operator.as_deref() {
            if !OPERATOR_VALUES.contains(&operator) {
                return Err(StateError::Validation(format!(
                    "Filters.Operator must be one of {OPERATOR_VALUES:?}, got {operator:?}"
                )));
            }
        }
```
announced by the same function's doc — `src/state.rs:1420-1422`:
```
/// and is a `ValidationException` rather than a silently empty page. A filter carrying no
/// value has nothing to compare against (the modelled `Values` list is `len 1..100`), and
/// an operator outside the modelled `Operator` set names no comparison.
```
The other statement of the same domain, generated from the model — `src/ops/types/shared_types.rs:57-58`:
```
/// The values `Operator` accepts on the wire.
pub const OPERATOR_VALUES: &[&str] = &["Contains", "Equal", "NotEqual"];
```
The model makes this a boundary constraint, not a handler one: `smithy_query(query="shape",shape="Operator")` reports `{"type": "string", "length": {"min": 1, "max": 20}, "values": ["Equal", "NotEqual", "Contains"]}`, and `Filter$Operator` targets it (`smithy_query(query="shape",shape="Filter")`: `"Operator": {"target": "Operator", "length": {"min": 1, "max": 20}}`).

Proof that the boundary — not this branch — answers every out-of-domain operator, over the real wire path, `tests/all/enum_value_set_order.rs:135-160`:
```
    let operator_forms: &[(&str, &str)] = &[
        ("a word outside the set", "NotAnOperator"),
        ("the documented lowercase spelling", "equals"),
        ("a member of the set, recased", "notequal"),
        ("a value carrying punctuation", "Equal!"),
    ];
    for (list, operation, name) in [
        (SUBSCRIPTIONS, "ListLinuxSubscriptions", "Subscription"),
        (INSTANCES, "ListLinuxSubscriptionInstances", "Region"),
    ] {
```
with the clause those rows assert built from the shared enum derivation (`tests/all/enum_value_set_order.rs:85-99`: `Member must satisfy enum value set: [...]` at `filters.<n>.member.operator`) — the wording of `src/service/validation.rs:604-615` (`pub(crate) fn refused`), never the state module's sentence. `tests/all/filter_names_match_their_members.rs:268-287` covers the branch that IS live (`a_filter_name_a_list_does_not_address_is_refused`), and `tests/all/absent_filter_operator_means_equal.rs` covers the absent-operator default — none of them can reach `src/state.rs:1442`.

## Steps to Reproduce

1. Read `src/state.rs:1423-1449`: `validate_filters` refuses an `Operator` outside `OPERATOR_VALUES` with its own `StateError::Validation` sentence.
2. Ask the model what that member is: `smithy_query(query="shape",shape="Filter")` shows `Operator` targets the `Operator` enum, and `smithy_query(query="shape",shape="Operator")` lists its three values — a modelled constraint the framework walk enforces before `handle` runs.
3. POST /subscription/ListLinuxSubscriptionInstances with `{"Filters":[{"Name":"Region","Values":["us-west-2"],"Operator":"equals"}]}` and read the body: it is the boundary envelope `1 validation error detected: Value 'equals' at 'filters.1.member.operator' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [...]]`, exactly as `tests/all/enum_value_set_order.rs` asserts — not `Filters.Operator must be one of [...]`.
4. grep the crate for `Filters.Operator must be one of`: it appears only at `src/state.rs:1443` and in no test, so no caller and no suite observes it.
5. Delete `src/state.rs:1440-1446` and the trailing clause of the doc comment at `src/state.rs:1422`, then run the crate's integration target: `enum_value_set_order`, `absent_filter_operator_means_equal`, `filter_names_match_their_members` and `linux_subscriptions` still pass unchanged.
