Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.inspectorscan#InspectorScan
Issue-Commit: a6c8f16346959eb43f72920e86ba3b4eaad35fdd

# A 1.4 tool entry's `vendor: null` is read as a VALUE and overwrites the submitted `publisher`, dropping it from the report

_Filed: 2026-12-12T02:02:04Z_
_Operation: ScanSbom | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `a6c8f16346959eb43f72920e86ba3b4eaad35fdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tool_component` maps a deprecated 1.4-style `metadata.tools[]` entry onto the 1.5 tool COMPONENT the report carries. It reads `vendor` twice: once through the crate's accessor (`submitted_string`, whose answer it throws away) and once RAW, off the submitted map, to decide the component's `publisher`.

The crate's own rule for every member it reads a value off is that a member present as JSON `null` states NO value and is read exactly as an absent member is (`submitted_string`, scan_sbom.rs:994-995). The raw read at scan_sbom.rs:2285 does not hold that rule: `Some(Value::Null)` matches, so `vendor: null` is treated as a value and written at `publisher`.

Two consequences, both HTTP 200:

* An entry carrying `{"vendor": null, "publisher": "Acme Corp", "name": "gen"}` is answered with `"publisher": null`: the carry-over loop (scan_sbom.rs:2276-2281) copies the submitted `publisher` string, and the mapping then overwrites it with the null read off `vendor`. The string the caller submitted at a member CycloneDX declares on a component is silently dropped from a document the same response re-stamps `"bomFormat":"CycloneDX","specVersion":"1.5"`.
* An entry carrying `{"vendor": null, "name": "gen"}` — no `publisher` at all — is answered with a `"publisher": null` member the caller never sent, which is exactly what the handler's module doc forbids a report from doing ("a report that wrote the scan's data in its place would state the caller sent something it did not", scan_sbom.rs:34-36).

The sibling mapping in the SAME function does it correctly: the `type` stamp at scan_sbom.rs:2288-2290 branches on `declared_type`, i.e. on the ACCESSOR's answer, so `type: null` is read as absent and the scan's own classification is stamped (pinned by tests/all/scan_sbom_tool_entry_members.rs:343-347). One of the two mappings in `tool_component` honours the null-is-absent rule; the other re-reads the raw member and does not. The crate already owns the value this site needs — `_vendor` at scan_sbom.rs:2262 is the accessor-read `Option<&str>` that is discarded — so this is a path that skips a helper the crate has, not a new feature.

## Evidence

The rule the crate states for a member it reads a value off — services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:994-995 (`submitted_string`):
```rust
/// A member present as `null` states no value, which is read as absent exactly
/// as an absent member is.
```

The side that BREAKS it, including the discarded accessor read one screen above — scan_sbom.rs:2260-2262 and 2282-2290 (`tool_component`):
```rust
    // Each accessor is called for its type check; the values themselves are
    // carried over below.
    let _vendor = submitted_string(object, TOOL_VENDOR_MEMBER)?;
...
    // Written AFTER the carry-over, so the mapping decides `publisher` for an
    // entry carrying both members whatever order the submitted object is read
    // in.
    if let Some(vendor) = object.get(TOOL_VENDOR_MEMBER) {
        component.insert("publisher".to_string(), vendor.clone());
    }
    if declared_type.is_none() {
        component.insert("type".to_string(), json!(TOOL_COMPONENT_TYPE));
    }
```
`object.get(TOOL_VENDOR_MEMBER)` returns `Some(Value::Null)` for `vendor: null`, so the mapping fires; the `type` mapping two lines below instead tests `declared_type`, the accessor answer from scan_sbom.rs:2264 (`let declared_type = submitted_component_type(object)?;`), for which a `null` IS absent.

The value that gets dropped is copied in by the carry-over loop immediately above — scan_sbom.rs:2275-2281:
```rust
    let mut component = Map::new();
    for (member, value) in object {
        if member.as_str() == TOOL_VENDOR_MEMBER {
            continue;
        }
        component.insert(member.clone(), value.clone());
    }
```

The handler's own statement of why the report may not state something the caller did not send — scan_sbom.rs:34-36:
```
//! gets ([`validate_report_members`]) — a value of the wrong type cannot carry
//! the scan's own data beside it, and a report that wrote the scan's data in its
//! place would state the caller sent something it did not.
```

Test coverage, and why the gap is uncovered rather than intended:
* tests/all/scan_sbom_tool_entry_members.rs:343-347 pins the CORRECT sibling behaviour for the other mapping — `what: "an entry whose type states no value"`, `entries: vec![json!({ "name": "legacy-generator", "type": Value::Null })]`, expected component `json!({ "type": "application", "name": "legacy-generator" })` — i.e. `null` read as absent at `type`.
* tests/all/scan_sbom_tool_entry_members.rs:301-309 pins a submitted `publisher` being carried over (`entries: vec![json!({ "name": "legacy-generator", "publisher": "Acme Corp" })]` -> `"publisher": "Acme Corp"`), but no row of `carried_over_cases()` (tests/all/scan_sbom_tool_entry_members.rs:272-365) submits `vendor: null`, and none submits `vendor` together with `publisher`, so nothing states a reason for the overwrite.
* tests/all/scan_sbom_tool_entry_members.rs:59-148 (`mistyped_cases`) refuses `vendor` sent as a number/object/array, so a null is the one spelling that reaches the mapping un-refused.

## Steps to Reproduce

1. POST /scan/sbom with {"outputFormat":"CYCLONE_DX_1_5","sbom":{"bomFormat":"CycloneDX","specVersion":"1.5","version":1,"metadata":{"tools":[{"vendor":null,"publisher":"Acme Corp","name":"legacy-generator"}]},"components":[{"type":"library","name":"left-pad","version":"1.0.0","purl":"pkg:npm/left-pad@1.0.0"}]}}
2. Observe HTTP 200 and read `sbom.metadata.tools.components[0]`: it carries `"publisher": null` — the submitted string "Acme Corp" is gone, overwritten at src/ops/scan_sbom.rs:2285-2287 by the raw `vendor` read, even though src/ops/scan_sbom.rs:994-995 states a `null` member "states no value, which is read as absent exactly as an absent member is".
3. Repeat with the same entry but `"type": null` added and `vendor`/`publisher` removed — {"metadata":{"tools":[{"name":"legacy-generator","type":null}]}} — and the answered tool component carries `"type": "application"` (src/ops/scan_sbom.rs:2288-2290, pinned by tests/all/scan_sbom_tool_entry_members.rs:343-347): the same `null` is read as ABSENT at the sibling mapping in the same function.
4. Repeat step 1 with {"metadata":{"tools":[{"vendor":null,"name":"legacy-generator"}]}}: the answered tool component carries a `"publisher": null` member the request never sent at all.
5. Submit the same entry with the vendor member simply omitted — {"metadata":{"tools":[{"publisher":"Acme Corp","name":"legacy-generator"}]}} — and `publisher` is preserved (tests/all/scan_sbom_tool_entry_members.rs:301-309), so whether the caller's `publisher` survives depends on a sibling member stating no value.
