Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 953b9b084e2ce467063eea557bc84148cf06d306

# A bom-ref repeated at two carried-over sites is swallowed instead of refused, so the answered CycloneDX document names two elements by one ref

_Filed: 2026-12-08T20:56:29Z_
_Operation: ScanSbom | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `953b9b084e2ce467063eea557bc84148cf06d306`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ScanSbom` enforces CycloneDX's `bom-ref` uniqueness rule on only ONE of the two sets of refs that reach the answered document.

* `collect_component_refs` refuses a submitted document that repeats a `bom-ref` across two `components[]` entries — and those are exactly the refs the report THROWS AWAY, because `resolve_component_tree` re-identifies every component it reports.
* `ReportRefs::carried_over` collects the refs the report KEEPS VERBATIM (`metadata.component`, a tool component, a `services[]` entry, a submitted `vulnerabilities[]` node, a component's `pedigree`, …) into a `BTreeSet` via `collect_carried_refs`, and DISCARDS `BTreeSet::insert`'s return value. A ref repeated across two of those sites is therefore silently collapsed to one set entry, the document is accepted, and both sites are copied into the report unchanged.

The result is a 200 response whose `sbom` is presented as a CycloneDX 1.5 BOM (the handler re-stamps `bomFormat`/`specVersion`) in which one `bom-ref` names two elements — precisely the invariant the handler's own module documentation claims for the answer, and precisely what the crate's own `tests/all/scan_report_ref_uniqueness.rs::assert_refs_name_one_element` asserts must never happen. Every row of that test's table places the colliding ref at ONE carried-over site only, so the two-site case is uncovered.

The crate already owns both halves of the fix and uses them elsewhere: the refusal (`invalid(SbomDefect::InvalidValue("bom-ref"))`, used by `collect_component_refs`) and the collision signal (`ReportRefs::claim` keeps `insert`'s boolean precisely so "a ref handed out is a ref recorded"). Only `collect_carried_refs` throws that boolean away. This is the complement of the already-FIXED gap "ScanSbom mints comp-N bom-refs without checking the bom-refs it carries over" (20261207T175523Z) — that fix made minted refs clear the carried-over set; this one is the remaining hole WITHIN the carried-over set, so fixing it tightens the same invariant rather than reversing it.

## Evidence

The invariant the handler claims for the ANSWER — services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:21-26:
```
//! Those assigned refs hold the uniqueness rule CycloneDX states for the
//! member, on the ANSWER as well as on the input: a document is refused for
//! naming two components by one ref ([`collect_component_refs`]), and the
//! report in turn names every ref it mints past the refs it carries over from
//! the submitted document ([`ReportRefs`]), so one ref of the answered document
//! names exactly one element of it.
```

The path that DOES enforce it, on the refs the report discards — scan_sbom.rs:824-829:
```
        if let Some(submitted) = submitted_bom_ref(object)? {
            if !submitted_refs.insert(submitted.to_string()) {
                // CycloneDX requires `bom-ref` to be unique within a document,
                // so a repeat is not a value that member can hold.
                return Err(invalid(SbomDefect::InvalidValue("bom-ref")));
            }
        }
```

The sibling path that does NOT, on the refs the report keeps — scan_sbom.rs:1263-1269 (`insert`'s return value dropped):
```
                if member.as_str() == "bom-ref" {
                    if let Some(carried) = member_value
                        .as_str()
                        .filter(|carried| carried.chars().count() <= MAX_BOM_REF_LEN)
                    {
                        into.insert(carried.to_string());
                    }
                }
```

…while the very same crate keeps that boolean where it needs it — scan_sbom.rs:1233-1238:
```
    /// Take `candidate` for the report, reporting whether it was free. Every
    /// mint above goes through this, so a ref handed out is a ref recorded and
    /// the next mint cannot hand it out again.
    fn claim(&mut self, candidate: &str) -> bool {
        self.used.insert(candidate.to_string())
    }
```

And `carried_over` is documented as covering exactly the sites the report keeps verbatim — scan_sbom.rs:1174-1177: "while every OTHER ref the document carries (`metadata.component`, a tool component, a submitted `vulnerabilities[]` node, a component's `pedigree`, a service, …) is carried over into the report and therefore does." Those values are then copied through unchanged: `cyclonedx_report` starts from `let mut report = submitted.clone();` (scan_sbom.rs:2211) and only replaces `components`, `metadata.timestamp`, `metadata.tools`, `metadata.properties` and `vulnerabilities`.

Test coverage — the crate asserts the broken invariant but never builds the two-site case. tests/all/scan_report_ref_uniqueness.rs:151-165:
```
fn assert_refs_name_one_element(case: &str, response: &Value) {
    let mut carried = Vec::new();
    bom_refs(&response["sbom"], "sbom", &mut carried);
    for (index, (path, value)) in carried.iter().enumerate() {
        let repeat = carried
            .iter()
            .skip(index + 1)
            .find(|(_, other)| other == value);
        assert!(
            repeat.is_none(),
            "case {case:?}: {value:?} names two elements of the answered document, \
             at {path} and at {}; every bom-ref in it is {carried:?}",
```
and tests/all/scan_report_ref_uniqueness.rs:18-21 states the rows' axis: "The rows below differ in WHERE the submitted document carries the colliding ref (the BOM's own `metadata.component`, a 1.5 tool component, a deprecated 1.4 tool entry, a component's `pedigree`, a document-level service, a submitted vulnerability node)" — one site per row (`ref_cases()`, lines 196-353), never two sites sharing one ref.

## Steps to Reproduce

1. POST /scan/sbom with {"outputFormat":"CYCLONE_DX_1_5","sbom":{"bomFormat":"CycloneDX","specVersion":"1.5","version":1,"metadata":{"component":{"type":"application","name":"app","bom-ref":"dup"}},"services":[{"name":"billing","bom-ref":"dup"}],"components":[{"type":"library","name":"lodash","version":"4.17.20","purl":"pkg:npm/lodash@4.17.20"}]}}
2. Observe HTTP 200. `ReportRefs::carried_over` (src/ops/scan_sbom.rs:1181-1194) inserted "dup" once from `metadata.component` and then dropped the `false` returned for the identical ref under `services` (src/ops/scan_sbom.rs:1268), so nothing refused the document.
3. Read the answered `sbom`: `metadata.component.bom-ref` is "dup" AND `services[0].bom-ref` is "dup" — one ref naming two elements of a document the same response re-stamps as "bomFormat":"CycloneDX","specVersion":"1.5" (src/ops/scan_sbom.rs:2215-2222). Running tests/all/scan_report_ref_uniqueness.rs::assert_refs_name_one_element on this response fails.
4. Contrast the sibling path: move the collision onto two `components[]` entries instead — {"components":[{"type":"library","name":"lodash","version":"4.17.20","purl":"pkg:npm/lodash@4.17.20","bom-ref":"dup"},{"type":"library","name":"left-pad","version":"1.0.0","purl":"pkg:npm/left-pad@1.0.0","bom-ref":"dup"}]} — and the call is refused HTTP 400 `Input SBOM failed validation: Invalid value for "bom-ref"` (src/ops/scan_sbom.rs:824-829; pinned by tests/all/scan_sbom_refusals.rs and tests/all/scan_sbom_refusal_member_set.rs:218-225), even though those refs never reach the answer.
5. Repeat step 1 with the collision at two other carried-over sites — e.g. a scanned component's `pedigree.ancestors[0].bom-ref` and `metadata.component.bom-ref` both "dup", or two entries of `metadata.tools.components[]` both "dup" — and the same 200-with-duplicate-ref result follows, since all of them go through `collect_carried_refs`.
