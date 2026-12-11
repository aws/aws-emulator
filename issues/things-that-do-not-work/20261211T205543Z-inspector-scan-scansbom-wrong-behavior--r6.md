Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.inspectorscan#InspectorScan
Issue-Commit: 8b1dc22a4a6f6017654708b135879a952716c82f

# The Inspector-native report writes explicit JSON `null` at members the crate's own rule says carry no value, where the CycloneDX form omits them

_Filed: 2026-12-11T20:55:43Z_
_Operation: ScanSbom | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8b1dc22a4a6f6017654708b135879a952716c82f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ScanSbom` renders the same matched advisories in three formats, and the crate states one rule for a value a matched advisory does not hold: the member is OMITTED rather than written with a claimed value. The `CYCLONE_DX_1_5` path implements exactly that — the EPSS rating entry, the `fixed_in_version` property and the publisher `url` are each pushed/inserted only inside an `if let Some(..)`, so an advisory holding no estimate yields a node with no such entry at all.

The `INSPECTOR` / `INSPECTOR_ALT` path breaks the same rule in the same function family, directly under a comment that claims the opposite. `inspector_finding` interpolates `Option` values straight into `json!`, and `serde_json` renders `None` as the JSON literal `null` — not as an absent member. So an advisory with no exploit estimate is reported as `"epss": null`, immediately below a comment reading "Absent for an advisory the scoring system has published no estimate for". The member is present; it is not absent.

The same defect recurs at every nullable member of this form, all symptoms of one rule applied inconsistently:

* `"epss": null` (scan_sbom.rs:2709) when `advisory.epss_score` is `None`, while the CycloneDX form pushes no EPSS rating at all (scan_sbom.rs:2152-2158).
* `"inspectorScoreDetails": { "adjustedCvss": null }` (scan_sbom.rs:2710) when the advisory carries no Inspector CVSS vector, under a comment saying the adjusted score is "reported only when the advisory carries the vector" — the sibling `"cvss"` member on the SAME object does it correctly, via a `Vec` that renders as `[]` rather than as a null object (scan_sbom.rs:2681-2691).
* `"remediation": { "recommendation": { "text": null } }` (scan_sbom.rs:2713) for an advisory with no fixed-in version, where the CycloneDX form appends no `fixed_in_version` property at all (scan_sbom.rs:2164-2169).
* `"fixedInVersion": null` and `"purl": null` in every `vulnerablePackages[]` entry (scan_sbom.rs:2598-2599) — the latter on every matched component the submitted document gave no `purl` for.

The result is that the two report forms disagree about how "the advisory holds no such value" is expressed, even though the handler's own module doc promises the formats "can never disagree" about a match, and a client reading `epss.score` or `remediation.recommendation.text` off the Inspector form must handle a null object where the CycloneDX form simply has nothing to read. The crate already owns the correct shape in its sibling path (`if let Some(..)` before writing, or a list that renders empty), so this is a path that skips a pattern the crate has, not a new feature.

## Evidence

The rule the crate states, and the side that APPLIES it — services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:2146-2158 (`cyclonedx_vulnerability`):
```rust
    // The exploit-probability rating, reported under its own scoring vendor
    // beside the severity ones: it answers a different question (how likely is
    // this to be exploited) on a different scale (a probability), so it is one
    // more entry of the per-vendor set and not a restatement of a CVSS score. An
    // advisory the scoring system has published no estimate for carries no such
    // entry rather than a claimed zero.
    if let Some(probability) = advisory.epss_score {
        ratings.push(json!({
            "source": { "name": EPSS_RATING_SOURCE },
            "score": probability,
            "method": EPSS_RATING_METHOD,
        }));
    }
```
and scan_sbom.rs:2121-2125, which states it as a general rule for this node:
```rust
    // The operation's documentation states the output "reports NVD and CVSS
    // scores when NVD and CVSS scores are available" and warns that the two can
    // disagree, so each is reported under the source that produced it — and a
    // rating whose vector the advisory does not carry is OMITTED rather than
    // claimed. `method` is read from the vector's own version prefix.
```
and scan_sbom.rs:2164-2169, the same `if let Some` guard for the fixed-in version:
```rust
    if let Some(fixed) = &advisory.fixed_in_version {
        properties.push(json!({
            "name": format!("{INSPECTOR_PROPERTY_NAMESPACE}:fixed_in_version"),
            "value": fixed,
        }));
    }
```

The side that BREAKS it, with the comment that contradicts the line under it — scan_sbom.rs:2704-2713 (`inspector_finding`):
```rust
        "inspectorScore": advisory.inspector_score,
        // The exploit-probability estimate, reported beside the severity scores
        // for the same reason the CycloneDX form reports it beside its CVSS
        // ratings: it is a different quantity on a different scale. Absent for
        // an advisory the scoring system has published no estimate for.
        "epss": advisory.epss_score.map(|probability| json!({ "score": probability })),
        "inspectorScoreDetails": { "adjustedCvss": adjusted },
        "cvss": base,
        "vulnerablePackages": [ inspector_vulnerable_package(finding) ],
        "remediation": { "recommendation": { "text": remediation } },
```
`advisory.epss_score` is `Option<f64>` and `adjusted`/`remediation` are `Option<Value>`/`Option<String>` (scan_sbom.rs:2665-2680), so `json!` writes the JSON literal `null` at each of those members rather than leaving them out.

The comment in the SAME function that claims conditional reporting for `adjustedCvss` — scan_sbom.rs:2670-2673:
```rust
    // The adjusted (Inspector) and base (advisory) scores are each reported
    // only when the advisory carries the vector they were computed from, and
    // with the CVSS version that vector names rather than an assumed one.
    let adjusted = cvss_version(&advisory.inspector_cvss_vector).map(|version| {
```
The `base` half of that very sentence IS honoured, because it collects into a `Vec` (scan_sbom.rs:2681-2691: `.into_iter().collect()`), so `"cvss"` renders as `[]`; the `adjusted` half renders as `"adjustedCvss": null`.

And in the `vulnerablePackages[]` entry — scan_sbom.rs:2591-2602:
```rust
/// The `vulnerablePackages[]` entry for one matched component.
fn inspector_vulnerable_package(finding: &Finding) -> Value {
    let component = &finding.component;
    json!({
        "name": component.package_name,
        "version": component.version,
        "packageManager": inspector_package_manager(&component.package_type),
        "fixedInVersion": finding.advisory.fixed_in_version,
        "purl": component.purl,
        "bomRef": component.bom_ref,
    })
}
```
(`fixed_in_version: Option<String>`, `ScannedComponent::purl: Option<String>` — scan_sbom.rs:615-616 "The submitted `purl`, when present.")

The handler's own promise that the forms agree — scan_sbom.rs:2718-2720:
```
/// Both carry the same envelope and the same matches, computed from the same
/// findings as the CycloneDX form, so the formats can never disagree.
```

Test coverage, and why a fix leaves it green: tests/all/scan_sbom_scoring_vendors.rs:300-304 is the only assertion over this member for an advisory with no estimate —
```rust
    assert!(
        response["sbom"]["vulnerabilities"][0]["epss"].is_null(),
        "the Inspector form reports no estimate either, got {}",
        response["sbom"]["vulnerabilities"][0]
    );
```
`serde_json`'s `Value::is_null()` is satisfied by an ABSENT member as well as by an explicit `null`, so it pins "no estimate reported" and not "a null literal"; omitting the member keeps it passing. The same holds for tests/all/scan_sbom_cvss_notations.rs:230 (`let versioned = !adjusted["version"].is_null();`) and tests/all/scan_report_links.rs:220 (`rating["source"]["url"].is_null()`, which already passes against the CycloneDX form that OMITS the member). tests/all/scan_sbom.rs:848-851 only asserts that a finding WITH a fix carries remediation text. No test states a reason for emitting the null literal.

## Steps to Reproduce

1. Scan a document whose component matches an advisory the store holds no EPSS estimate for (e.g. the injected `CVE-2024-00001` advisory with `epss_score: None` used by tests/all/scan_sbom_scoring_vendors.rs, or any seed record with `epss_score: None` as in tests/all/scan_report_annotations.rs:125): POST /scan/sbom with {"outputFormat":"INSPECTOR","sbom":{...}}.
2. Read the answered `sbom`: `vulnerabilities[0]` carries the member `"epss": null` — the member is PRESENT with a null literal, while src/ops/scan_sbom.rs:2707-2708 states it is "Absent for an advisory the scoring system has published no estimate for".
3. Repeat the identical scan with "outputFormat":"CYCLONE_DX_1_5" and read `vulnerabilities[0].ratings`: there is no EPSS entry at all (src/ops/scan_sbom.rs:2152-2158), so the two formats express "no estimate held" differently for the same advisory.
4. In the same INSPECTOR response, inspect an advisory whose `inspector_cvss_vector` is empty: `vulnerabilities[0].inspectorScoreDetails.adjustedCvss` is `null` (src/ops/scan_sbom.rs:2710) while the sibling `cvss` member on the same object is `[]` (src/ops/scan_sbom.rs:2711, built from a `Vec` at :2681-2691) — the same `Option` rendered two different ways one line apart.
5. Scan a component carrying no `purl` whose name matches a record with `fixed_in_version: None`: the INSPECTOR node carries `"remediation":{"recommendation":{"text":null}}` (src/ops/scan_sbom.rs:2713) and `vulnerablePackages[0]` carries `"fixedInVersion": null` and `"purl": null` (src/ops/scan_sbom.rs:2598-2599), whereas the CycloneDX form appends no `…:fixed_in_version` property at all (src/ops/scan_sbom.rs:2164-2169).
