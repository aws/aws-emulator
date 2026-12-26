Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: bf5b60e1a6adf96ff51ac0ca85c39c8344e89688

# The persisted-enum suite's census of catalogue sizes names "eight values", which none of the four catalogues it drives holds

_Filed: 2026-12-26T13:19:14Z_
_Operation: StartConfigurationChecks | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `bf5b60e1a6adf96ff51ac0ca85c39c8344e89688`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/persisted_enum_catalogues.rs` is the suite that pins the catalogue re-check every handler makes for an enum value it persists, including `StartConfigurationChecks$ConfigurationCheckIds`. Its module header states which catalogue SIZES the rows span — "one, three and eight values" — but the suite drives exactly four catalogues and their sizes are one, one, one and three. No catalogue of eight values is reached by any row.

The "eight" is the size of the `ComponentType` enum SHAPE, which the SAME header explicitly says is not what the `ComponentInfo$ComponentType` row is driven over ("whose accepted set is the one that MEMBER documents rather than the whole enum shape it targets"). The crate narrowed that accepted set to a single value (`DECLARABLE_COMPONENT_TYPE_VALUES = &[COMPONENT_TYPE_WD]`) and the header's count was never brought with it. The same staleness is visible in the suite's own end-to-end body, which still chunks that one-value set at the five-entry `ComponentInfoList` bound (`DECLARABLE_COMPONENT_TYPE_VALUES.chunks(5)`), a split that can only ever yield one chunk.

So the header advertises coverage of a multi-value catalogue that the rule — and therefore the re-check `StartConfigurationChecks` makes over `ConfigurationCheckIds` — is never exercised against, and a reader checking whether the rule generalises over catalogue size is told a number the code contradicts.

## Evidence

Census (the claim), services/service-com-amazonaws-ssmsap-ssmsap/tests/all/persisted_enum_catalogues.rs:24-25:
```
//! The rows span what the rule generalises over: the size of the catalogue (one, three and
//! eight values), the FORM the member takes (a scalar member, a member of a structure
```

The four catalogues the rows are actually driven over, same file, lines 80-107:
```
fn members() -> Vec<Member> {
    vec![
        Member { name: "CredentialType", catalogue: CREDENTIAL_TYPE_VALUES, ... },
        Member { name: "ComponentType", catalogue: DECLARABLE_COMPONENT_TYPE_VALUES, ... },
        Member { name: "ActionType", catalogue: PERMISSION_ACTION_TYPE_VALUES, ... },
        Member { name: "ConfigurationCheckIds", catalogue: CONFIGURATION_CHECK_TYPE_VALUES, ... },
    ]
}
```

Their sizes:
- `DECLARABLE_COMPONENT_TYPE_VALUES` — ONE value, services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:366: `pub const DECLARABLE_COMPONENT_TYPE_VALUES: &[&str] = &[COMPONENT_TYPE_WD];`
- `smithy_query(query="shape", shape="CredentialType")` -> `"values": ["ADMIN"]` (one)
- `smithy_query(query="shape", shape="PermissionActionType")` -> `"values": ["RESTORE"]` (one)
- `smithy_query(query="shape", shape="ConfigurationCheckType")` -> `"values": ["SAP_CHECK_01", "SAP_CHECK_02", "SAP_CHECK_03"]` (three)

The same header's own sentence that rules the eight-value shape out, lines 17-19:
```
//! `ComponentInfo$ComponentType` (stored by `RegisterApplication$ComponentsInfo`, whose
//! accepted set is the one that MEMBER documents rather than the whole enum shape it
//! targets — see `tests/all/declared_component_type_member_rule.rs`),
```
and `smithy_query(query="shape", shape="ComponentType")` -> eight values (`HANA`, `HANA_NODE`, `ABAP`, `ASCS`, `DIALOG`, `WEBDISP`, `WD`, `ERS`) — the shape the header says is NOT the row's catalogue.

Dead split left from the same assumption, same file, line 430:
```
    for (chunk, component_types) in DECLARABLE_COMPONENT_TYPE_VALUES.chunks(5).enumerate() {
```
with a one-element slice this always produces exactly one chunk.

Test coverage: the suite's own rows are `every_catalogued_value_a_handler_would_store_is_accepted` and `an_off_catalogue_value_a_handler_would_store_is_refused_by_the_one_sentence` (persisted_enum_catalogues.rs:203, :234), plus the end-to-end `every_catalogued_value_is_served_and_read_back` (:424); none of them reaches a catalogue of more than three values.

## Steps to Reproduce

1. Read services/service-com-amazonaws-ssmsap-ssmsap/tests/all/persisted_enum_catalogues.rs:24-25 — the rows are said to span catalogue sizes "one, three and eight values".
2. Read the same file's `members()` at lines 80-107 — the four catalogues driven are CREDENTIAL_TYPE_VALUES, DECLARABLE_COMPONENT_TYPE_VALUES, PERMISSION_ACTION_TYPE_VALUES and CONFIGURATION_CHECK_TYPE_VALUES.
3. Resolve their sizes: src/state.rs:366 gives DECLARABLE_COMPONENT_TYPE_VALUES one value; smithy_query shows CredentialType one value, PermissionActionType one value, ConfigurationCheckType three values.
4. Observe that no catalogue of eight values is driven, and that the eight-value `ComponentType` shape is the one the same header (lines 17-19) says is not the row's catalogue.
5. Observe the residue of the stale assumption at line 430, where a one-element set is chunked at five.
