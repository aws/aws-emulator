Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: bf5b60e1a6adf96ff51ac0ca85c39c8344e89688

# The catalogue-refusal suite claims to span "every catalogue this service checks a member against" and names five of at least twelve

_Filed: 2026-12-26T13:19:14Z_
_Operation: ListApplications | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `bf5b60e1a6adf96ff51ac0ca85c39c8344e89688`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/catalogue_refusal_wording.rs` pins the one sentence this service refuses an off-catalogue value with, and its module header states the rows span "every catalogue this service checks a member against", enumerating the model's `ApplicationType`, `BackintMode`, `ConnectedEntityType` and `FilterOperator` enums "plus the filter-name catalogue a listing reports" (singular). Its `catalogues()` table holds exactly those five.

That census is contradicted twice inside this crate:

1. Its own sibling suite, `tests/all/persisted_enum_catalogues.rs`, opens by saying it covers the stored-enum members "beyond the two already covered by `tests/all/catalogue_refusal_wording.rs`" and then names four more catalogues this service checks members against through the same one place — `CredentialType`, the declarable `ComponentType` set, `PutResourcePermission$ActionType` and `StartConfigurationChecks$ConfigurationCheckIds`. So one suite's "every catalogue" and the other's "four more catalogues" cannot both be right.

2. The filter-name catalogue is not one but FOUR. `validate_filters` passes each filtered listing's own name catalogue to the very same `value_within_catalogue("Filter Name", ...)` call, and this crate declares four of them — `FILTER_NAMES` (ListApplications, 4 names), `CONFIGURATION_CHECK_FILTER_NAMES` (7), `OPERATION_FILTER_NAMES` (7) and `OPERATION_EVENT_FILTER_NAMES` (3). The suite drives only `FILTER_NAMES`, through `ListApplications`.

The effect is a census that tells a maintainer the refusal wording is pinned for every catalogue in the crate when seven further catalogues — including the two seven-name filter catalogues, the largest this service refuses against — reach no row of it, so a divergence in any of them would not show up here.

## Evidence

The claim, services/service-com-amazonaws-ssmsap-ssmsap/tests/all/catalogue_refusal_wording.rs:13-16:
```
//! The rows span what the rule generalises over: every catalogue this service checks a
//! member against — the model's `ApplicationType`, `BackintMode`, `ConnectedEntityType`
//! and `FilterOperator` enums, plus the filter-name catalogue a listing reports — so
//! catalogues of one, two, three and four values, and, for each of them, every value it
```
and the table it rests on, same file, lines 62-70:
```
fn catalogues() -> Vec<(&'static str, &'static [&'static str])> {
    vec![
        ("ApplicationType", APPLICATION_TYPE_VALUES),
        ("BackintMode", BACKINT_MODE_VALUES),
        ("StopConnectedEntity", CONNECTED_ENTITY_TYPE_VALUES),
        ("Filter Operator", FILTER_OPERATOR_VALUES),
        ("Filter Name", FILTER_NAMES),
    ]
}
```

The sibling census that contradicts it, services/service-com-amazonaws-ssmsap-ssmsap/tests/all/persisted_enum_catalogues.rs:12-22:
```
//! The members here are the ones a call of this service stores an enum value of beyond the
//! two already covered by `tests/all/catalogue_refusal_wording.rs`
//! (`RegisterApplication$ApplicationType` and `UpdateApplicationSettings$Backint$BackintMode`):
//! `ApplicationCredential$CredentialType` (stored by `RegisterApplication$Credentials` and
//! by `UpdateApplicationSettings$CredentialsToAddOrUpdate`/`$CredentialsToRemove`),
//! `ComponentInfo$ComponentType` (stored by `RegisterApplication$ComponentsInfo`, ...),
//! `PutResourcePermission$ActionType` (stored as the action a grant is held under) and
//! `StartConfigurationChecks$ConfigurationCheckIds` (stored with the operation record each
//! started run files).
```
Those four go through the same one place: src/state.rs:3816-3827 (`credential_types_within_catalogue` -> `value_within_catalogue("CredentialType", CREDENTIAL_TYPE_VALUES, ...)`), src/state.rs:3841-3852 (`component_types_declarable` -> `value_within_catalogue("ComponentType", DECLARABLE_COMPONENT_TYPE_VALUES, ...)`), src/ops/put_resource_permission.rs:181-186 (`value_within_catalogue("ActionType", PERMISSION_ACTION_TYPE_VALUES, ...)`) and src/ops/start_configuration_checks.rs:183-188 (`values_within_catalogue("ConfigurationCheckIds", CONFIGURATION_CHECK_TYPE_VALUES, ...)`, which src/state.rs:3794-3803 forwards to `value_within_catalogue`).

The four filter-name catalogues the single "Filter Name" row stands for, src/state.rs:4758-4769:
```
pub fn validate_filters(filters: &[Filter], operators: FilterOperators<'_>, allowed_names: &[&str]) -> Result<(), ValidationException> {
    filters_within_bounds(filters)?;
    for filter in filters {
        operators.accepts(&filter.operator)?;
        value_within_catalogue("Filter Name", allowed_names, &filter.name)?;
```
with src/state.rs:4583 `FILTER_NAMES` (4 names), :4594 `CONFIGURATION_CHECK_FILTER_NAMES` (7), :4613 `OPERATION_FILTER_NAMES` (7), :4633 `OPERATION_EVENT_FILTER_NAMES` (3) — passed by src/ops/list_applications.rs:161-165, src/ops/list_configuration_check_operations.rs:194-199, src/ops/list_operations.rs:171-176 and src/ops/list_operation_events.rs:186-191 respectively.

Test coverage: the only rows are `one_sentence_words_every_catalogue_refusal` (catalogue_refusal_wording.rs:114) and the end-to-end accepting-side test in the same file, both driven over `catalogues()` alone.

## Steps to Reproduce

1. Read services/service-com-amazonaws-ssmsap-ssmsap/tests/all/catalogue_refusal_wording.rs:13-16 — the rows claim to span "every catalogue this service checks a member against".
2. Read `catalogues()` at lines 62-70 of the same file — five entries.
3. Read services/service-com-amazonaws-ssmsap-ssmsap/tests/all/persisted_enum_catalogues.rs:12-22 — four further catalogues this service checks members against, declared as being "beyond the two already covered by tests/all/catalogue_refusal_wording.rs".
4. Grep src/state.rs for the filter-name catalogues: lines 4583, 4594, 4613 and 4633 declare four of them, and src/state.rs:4766 passes each to the same `value_within_catalogue("Filter Name", ...)` check, while the suite drives only `FILTER_NAMES`.
5. Conclude that at least seven catalogues this service refuses values against reach no row of the suite whose header says it spans every one of them.
