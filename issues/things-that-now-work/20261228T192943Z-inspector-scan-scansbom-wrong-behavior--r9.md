Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.inspectorscan#InspectorScan
Issue-Commit: a00fe9425f20bfdac5af4bb9d4c814ee7da321c5

# The finding dedup key is neither the sort key's prefix nor the crate's stated match identity, so collapsing two records depends on useVendorAdvisories

_Filed: 2026-12-28T19:29:43Z_
_Operation: ScanSbom | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a00fe9425f20bfdac5af4bb9d4c814ee7da321c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

After matching, `handle` sorts the findings and then de-duplicates them, but the two steps are keyed differently and neither agrees with the identity of a match the comment directly above them states.

1. The sort key is `(component.position, reported().id, advisory.cve_id)`. Its MIDDLE component, `reported().id`, is the id the request chose to name the vulnerability by: `Finding::reported()` returns the vendor advisory's id when `identity == AdvisoryIdentity::Vendor` (i.e. the request set `useVendorAdvisories`) and the record holds one, and the database `cve_id` otherwise.
2. The dedup key is `(component.position, advisory.cve_id)` — it skips `reported().id` entirely.

`Vec::dedup_by` removes only CONSECUTIVE matching elements, so a dedup key that is not a prefix of the sort key is unreliable by construction. Two findings for one component whose records share a `cve_id` but differ in `vendor_advisory` get DIFFERENT `reported().id` values under `useVendorAdvisories: true`; any third finding for the same component whose reported id sorts between them leaves the pair non-adjacent and the dedup silently does nothing. Under `useVendorAdvisories: false` the same two findings share a reported id, sort adjacent, and ARE collapsed. So a member the model documents as choosing which ID is returned also decides how many findings the report contains — `findingCount`, `vulnerability_count`, the `vulnerabilities[]` node list and the recorded `ScanRecord.finding_ids` all move with it.

Independently, the dedup contradicts the identity rule the comment two lines above it states: it collapses two DISTINCT `VulnRecord`s that happen to share a `cve_id` at one component, while the comment says a match is identified by the advisory record behind it.

The seeded advisory data holds no coordinate with two records sharing a `cve_id` (the two `CVE-2023-4911` records differ in `distribution`, so no single component resolves to both), so the dedup never fires today and there is no behavioural impact at the current seed — hence LOW. The defect is that the collapse rule is keyed three different ways in three adjacent statements, so whichever of them is intended, two of them are wrong.

## Evidence

The three disagreeing statements, adjacent in one block — services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:3673-3683:
```
            // tenth component's finding follows the second's. A MATCH is still
            // identified by the advisory record behind it, so two records
            // reported under one id stay two findings.
            findings.sort_by(|a, b| {
                (a.component.position, a.reported().id, &a.advisory.cve_id)
                    .cmp(&(b.component.position, b.reported().id, &b.advisory.cve_id))
            });
            findings.dedup_by(|a, b| {
                a.component.position == b.component.position
                    && a.advisory.cve_id == b.advisory.cve_id
            });
```
The sort's middle key is request-dependent — src/ops/scan_sbom.rs:2199-2212:
```
    fn reported(&self) -> ReportedAdvisory<'_> {
        match (self.identity, self.advisory.vendor_advisory.as_ref()) {
            (AdvisoryIdentity::Vendor, Some(vendor)) => ReportedAdvisory {
                id: &vendor.id,
```
and `identity` is read straight off the request — src/ops/scan_sbom.rs:3584-3587:
```
            use_vendor_advisories: input.use_vendor_advisories.unwrap_or(false),
        };
        let detail = VulnerabilityDetail::of(options.truncated);
        let identity = AdvisoryIdentity::of(options.use_vendor_advisories);
```
What the model says that member decides — `smithy_query(query="doc", shape="ScanSbomRequest", member="useVendorAdvisories")`:
```
Specifies whether to return vendor advisory IDs as vulnerabilities when available. Currently supported for Amazon Linux 2023 only. The default is false.
```
It says the member chooses which IDs come back, not how many findings the report carries; the dedup/sort key mismatch makes it decide both.

The crate's own statement that a match is identified by the RECORD, which the cve_id-only dedup collapses — src/ops/scan_sbom.rs:3673-3675 (quoted above), beside `ScanRecord::finding_ids`, which is read off this same deduped set (src/ops/scan_sbom.rs:3711 `finding_ids: reported_finding_ids(&findings, output_format),`).

Test coverage: tests/all/scan_invariants.rs:38-105 asserts the report's order and `@idempotent` identity over every 1- and 2-component multiset of the catalog, and tests/all/scan_report_order.rs covers the ordering; neither builds two records sharing one `cve_id` at one coordinate, so nothing exercises the dedup at all, and no test pins the current keys.

## Steps to Reproduce

1. Read services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:3676-3683: the sort key is `(position, reported().id, cve_id)` and the dedup key is `(position, cve_id)` — the dedup key is not a prefix of the sort key, and `Vec::dedup_by` only removes consecutive matches.
2. Read src/ops/scan_sbom.rs:2199-2212 and :3587: `reported().id` is the vendor advisory id when the request sets `useVendorAdvisories` and the matched record carries one, and the `cve_id` otherwise — so the sort's middle key, and therefore adjacency, depends on a request flag.
3. Add to `seed_vulnerability_db` two `VulnRecord`s for ONE coordinate (same `package_type`, `distribution`, `package_name`) that share a `cve_id`, one carrying a `vendor_advisory` and one not, plus a third record for the same coordinate whose reported id sorts between them; rebuild the index with `build_index` as tests/all/scan_report_annotations.rs:107-133 does.
4. POST /scan/sbom for a component at that coordinate with `useVendorAdvisories: false`: the two same-`cve_id` findings sort adjacent and are collapsed to one node.
5. POST the identical document with `useVendorAdvisories: true`: the two findings get different reported ids, the third sorts between them, `dedup_by` sees no consecutive pair, and the report now carries one extra `vulnerabilities[]` node and a `findingCount` one higher — a member documented to choose which IDs are returned has changed how many findings the report contains.
6. Read the comment at src/ops/scan_sbom.rs:3673-3675 ("A MATCH is still identified by the advisory record behind it") against the dedup predicate, which identifies a match by `(position, cve_id)` and so collapses two distinct records.
