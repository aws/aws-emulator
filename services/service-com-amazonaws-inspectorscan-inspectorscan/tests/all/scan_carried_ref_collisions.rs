// SPDX-License-Identifier: CC0-1.0

//! A `bom-ref` naming TWO of the elements a report keeps verbatim.
//!
//! RULE: within one CycloneDX document a `bom-ref` identifies exactly one
//! element, so a submitted document that names two of the elements the report
//! carries over unchanged (`metadata.component`, a 1.5 tool component, a
//! deprecated 1.4 tool entry, a `services[]` entry, a submitted
//! `vulnerabilities[]` node, a component's `pedigree`, …) by one ref is refused
//! HTTP 400 `ValidationException` for that member — the refusal
//! `scan_sbom_refusals.rs` already pins for two `components[]` entries sharing a
//! ref. The report cannot rename either site, so accepting the document would
//! answer a 200 whose `sbom`, presented as a CycloneDX 1.5 BOM, names two
//! elements by one ref.
//!
//! `scan_report_ref_uniqueness.rs` drives the EMITTING half of the same
//! invariant with the colliding ref at ONE carried site; the rows here place it
//! at TWO, and differ along what the rule generalises over: WHICH pair of sites
//! shares it (both inside `metadata.tools`, one at the document level and one
//! under a scanned component, two at different depths of an assembly), HOW MANY
//! sites share it, the SPELLING and LENGTH of the ref, and the DEPTH the two
//! sites sit at. The accepted table is the same documents with the two sites
//! named apart, plus the one collision the scan resolves itself — a
//! `components[]` entry's own ref, which the scan replaces.
//!
//! Shares the HTTP helpers of `scan_sbom.rs`, and the refusal sentence of
//! `scan_sbom_refusals.rs`, through the `super` path the test crate root gives
//! them.

use super::scan_sbom::{emulator, post_scan};
use super::scan_sbom_refusals::invalid_value;
use serde_json::{json, Value};

/// The `outputFormat` whose report IS the submitted document augmented, and so
/// the one every carried-over ref reaches.
const CYCLONEDX_FORMAT: &str = "CYCLONE_DX_1_5";

/// The error code the model gives an input-SBOM refusal, as the protocol's
/// discriminator carries it.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The longest `bom-ref` the handler reads off a component, as
/// `src/ops/scan_sbom.rs::MAX_BOM_REF_LEN` states it: a row repeats a ref past
/// this length, which no component may carry but a carried-over site may.
const MAX_BOM_REF_LEN: usize = 512;

/// A coordinate the advisory catalog holds a rule for, submitted WITHOUT a
/// `bom-ref` so the scan identifies it itself. The catalog is
/// `src/state.rs::seed_vulnerability_db`.
fn vulnerable_component() -> Value {
    json!({
        "type": "library",
        "name": "lodash",
        "version": "4.17.20",
        "purl": "pkg:npm/lodash@4.17.20",
    })
}

/// A valid CycloneDX 1.5 BOM carrying `components`, with each of `members`
/// written at the document level.
fn bom_with(members: Vec<(&str, Value)>, components: Vec<Value>) -> Value {
    let mut document = json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "components": components,
    });
    for (member, value) in members {
        document[member] = value;
    }
    document
}

/// The BOM's own `metadata.component`, named by `bom_ref`.
fn metadata_component(bom_ref: &str) -> Value {
    json!({ "component": { "type": "application", "name": "app", "bom-ref": bom_ref } })
}

/// A `services[]` entry named by `bom_ref`.
fn service(name: &str, bom_ref: &str) -> Value {
    json!({ "name": name, "bom-ref": bom_ref })
}

/// A scanned component carrying a `pedigree` ancestor named by `bom_ref`.
fn component_with_ancestor(bom_ref: &str) -> Value {
    json!({
        "type": "library",
        "name": "lodash",
        "version": "4.17.20",
        "purl": "pkg:npm/lodash@4.17.20",
        "pedigree": {
            "ancestors": [
                { "type": "library", "name": "lodash", "version": "4.17.19", "bom-ref": bom_ref }
            ]
        },
    })
}

/// A `bom-ref` of exactly `len` characters.
fn ref_of_len(len: usize) -> String {
    "r".repeat(len)
}

/// One row: a submitted document and what the two sites it names share.
struct Case {
    what: String,
    document: Value,
}

/// The documents that name two kept elements by one ref.
fn colliding_cases() -> Vec<Case> {
    let long = ref_of_len(MAX_BOM_REF_LEN + 1);
    vec![
        Case {
            what: "metadata.component and a document-level service".to_string(),
            document: bom_with(
                vec![
                    ("metadata", metadata_component("dup")),
                    ("services", json!([service("billing", "dup")])),
                ],
                vec![vulnerable_component()],
            ),
        },
        Case {
            what: "two 1.5 tool components".to_string(),
            document: bom_with(
                vec![(
                    "metadata",
                    json!({
                        "tools": {
                            "components": [
                                { "type": "application", "name": "generator", "bom-ref": "tool" },
                                { "type": "application", "name": "linter", "bom-ref": "tool" },
                            ]
                        }
                    }),
                )],
                vec![vulnerable_component()],
            ),
        },
        Case {
            what: "two deprecated 1.4 metadata.tools entries".to_string(),
            document: bom_with(
                vec![(
                    "metadata",
                    json!({
                        "tools": [
                            { "vendor": "acme", "name": "generator", "bom-ref": "tool" },
                            { "vendor": "acme", "name": "linter", "bom-ref": "tool" },
                        ]
                    }),
                )],
                vec![vulnerable_component()],
            ),
        },
        Case {
            what: "a 1.5 tool component and the BOM's own metadata.component".to_string(),
            document: bom_with(
                vec![(
                    "metadata",
                    json!({
                        "component": { "type": "application", "name": "app", "bom-ref": "one" },
                        "tools": {
                            "components": [
                                { "type": "application", "name": "generator", "bom-ref": "one" },
                            ]
                        },
                    }),
                )],
                vec![vulnerable_component()],
            ),
        },
        Case {
            what: "two tool services".to_string(),
            document: bom_with(
                vec![(
                    "metadata",
                    json!({
                        "tools": {
                            "services": [
                                service("sbom-api", "svc"),
                                service("policy-api", "svc"),
                            ]
                        }
                    }),
                )],
                vec![vulnerable_component()],
            ),
        },
        Case {
            what: "two submitted vulnerability nodes".to_string(),
            document: bom_with(
                vec![(
                    "vulnerabilities",
                    json!([
                        { "bom-ref": "vuln", "id": "CVE-1999-0001" },
                        { "bom-ref": "vuln", "id": "CVE-1999-0002" },
                    ]),
                )],
                vec![vulnerable_component()],
            ),
        },
        Case {
            what: "a scanned component's pedigree ancestor and metadata.component".to_string(),
            document: bom_with(
                vec![("metadata", metadata_component("dup"))],
                vec![component_with_ancestor("dup")],
            ),
        },
        Case {
            what: "the pedigree ancestors of two scanned components".to_string(),
            document: bom_with(
                Vec::new(),
                vec![
                    component_with_ancestor("ancestor"),
                    component_with_ancestor("ancestor"),
                ],
            ),
        },
        Case {
            what: "an assembly child's pedigree ancestor and a document-level service"
                .to_string(),
            document: bom_with(
                vec![("services", json!([service("billing", "deep")]))],
                vec![json!({
                    "type": "application",
                    "name": "app-tree",
                    "version": "1.0.0",
                    "components": [component_with_ancestor("deep")],
                })],
            ),
        },
        Case {
            what: "three sites sharing one ref".to_string(),
            document: bom_with(
                vec![
                    ("metadata", metadata_component("dup")),
                    (
                        "services",
                        json!([service("billing", "dup"), service("shipping", "dup")]),
                    ),
                ],
                vec![vulnerable_component()],
            ),
        },
        Case {
            what: "a ref spelled like one the scan mints".to_string(),
            document: bom_with(
                vec![
                    ("metadata", metadata_component("comp-1")),
                    ("services", json!([service("billing", "comp-1")])),
                ],
                vec![vulnerable_component()],
            ),
        },
        Case {
            what: format!("a ref of {} characters, repeated", MAX_BOM_REF_LEN + 1),
            document: bom_with(
                vec![
                    ("metadata", metadata_component(&long)),
                    ("services", json!([service("billing", &long)])),
                ],
                vec![vulnerable_component()],
            ),
        },
        Case {
            what: "an empty ref at two sites".to_string(),
            document: bom_with(
                vec![
                    ("metadata", metadata_component("")),
                    ("services", json!([service("billing", "")])),
                ],
                vec![vulnerable_component()],
            ),
        },
    ]
}

/// The documents whose kept elements are each named by a ref of their own —
/// including the one collision the scan resolves itself.
fn accepted_cases() -> Vec<Case> {
    let long = ref_of_len(MAX_BOM_REF_LEN + 1);
    vec![
        Case {
            what: "metadata.component and a service named apart".to_string(),
            document: bom_with(
                vec![
                    ("metadata", metadata_component("app")),
                    ("services", json!([service("billing", "billing")])),
                ],
                vec![vulnerable_component()],
            ),
        },
        Case {
            what: "two 1.5 tool components named apart".to_string(),
            document: bom_with(
                vec![(
                    "metadata",
                    json!({
                        "tools": {
                            "components": [
                                { "type": "application", "name": "generator", "bom-ref": "gen" },
                                { "type": "application", "name": "linter", "bom-ref": "lint" },
                            ]
                        }
                    }),
                )],
                vec![vulnerable_component()],
            ),
        },
        Case {
            what: "two submitted vulnerability nodes named apart".to_string(),
            document: bom_with(
                vec![(
                    "vulnerabilities",
                    json!([
                        { "bom-ref": "vuln-1", "id": "CVE-1999-0001" },
                        { "bom-ref": "vuln-2", "id": "CVE-1999-0002" },
                    ]),
                )],
                vec![vulnerable_component()],
            ),
        },
        Case {
            what: "two pedigree ancestors named apart".to_string(),
            document: bom_with(
                Vec::new(),
                vec![
                    component_with_ancestor("ancestor-1"),
                    component_with_ancestor("ancestor-2"),
                ],
            ),
        },
        Case {
            what: format!("a ref of {} characters, carried once", MAX_BOM_REF_LEN + 1),
            document: bom_with(
                vec![("metadata", metadata_component(&long))],
                vec![vulnerable_component()],
            ),
        },
        Case {
            // The scan re-identifies every component it reports, so the ref such
            // an entry submitted names nothing in the answer and collides with
            // nothing in it.
            what: "a components[] entry carrying the ref metadata.component holds".to_string(),
            document: bom_with(
                vec![("metadata", metadata_component("dup"))],
                vec![json!({
                    "type": "library",
                    "name": "lodash",
                    "version": "4.17.20",
                    "purl": "pkg:npm/lodash@4.17.20",
                    "bom-ref": "dup",
                })],
            ),
        },
    ]
}

/// Every `bom-ref` `value` carries, at any depth and under any member, with the
/// path it sits at.
fn bom_refs(value: &Value, path: &str, into: &mut Vec<(String, String)>) {
    match value {
        Value::Array(entries) => {
            for (index, entry) in entries.iter().enumerate() {
                bom_refs(entry, &format!("{path}[{index}]"), into);
            }
        }
        Value::Object(members) => {
            for (member, member_value) in members {
                if member == "bom-ref" {
                    if let Some(carried) = member_value.as_str() {
                        into.push((format!("{path}.{member}"), carried.to_string()));
                    }
                }
                bom_refs(member_value, &format!("{path}.{member}"), into);
            }
        }
        _ => {}
    }
}

/// A document naming two kept elements by one ref is refused for the member,
/// with the sentence and the body every input-SBOM refusal carries, and no
/// report beside it.
#[tokio::test]
async fn a_ref_naming_two_kept_elements_is_refused() {
    let expected = invalid_value("bom-ref");
    for case in colliding_cases() {
        let (_engine, router) = emulator();
        let request = json!({ "sbom": case.document, "outputFormat": CYCLONEDX_FORMAT });
        let (status, response) = post_scan(&router, &request).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400, got {status}: {response}",
            case.what
        );
        assert_eq!(
            response["__type"].as_str(),
            Some(VALIDATION_EXCEPTION),
            "case {:?}: expected the {VALIDATION_EXCEPTION} discriminator, got {response}",
            case.what
        );
        assert_eq!(
            response["message"].as_str(),
            Some(expected.as_str()),
            "case {:?}: expected message {expected:?}, got {response}",
            case.what
        );
        assert!(
            response.get("sbom").is_none(),
            "case {:?}: a refused call carries no report, got {response}",
            case.what
        );
    }
}

/// The refusal is about the REPEAT and not about the sites: the same documents
/// with their kept elements named apart are scanned, and every ref of the
/// answered document names exactly one element of it.
#[tokio::test]
async fn kept_elements_named_apart_are_scanned() {
    for case in accepted_cases() {
        let (_engine, router) = emulator();
        let request = json!({ "sbom": case.document, "outputFormat": CYCLONEDX_FORMAT });
        let (status, response) = post_scan(&router, &request).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200, got {status}: {response}",
            case.what
        );

        let mut answered = Vec::new();
        bom_refs(&response["sbom"], "sbom", &mut answered);
        for (index, (path, value)) in answered.iter().enumerate() {
            let repeat = answered
                .iter()
                .skip(index + 1)
                .find(|(_, other)| other == value);
            assert!(
                repeat.is_none(),
                "case {:?}: {value:?} names two elements of the answered document, at {path} \
                 and at {}; every bom-ref in it is {answered:?}",
                case.what,
                repeat.map(|(other, _)| other.as_str()).unwrap_or_default()
            );
        }

        let ids: Vec<String> = response["sbom"]["vulnerabilities"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|node| node["id"].as_str().map(str::to_string))
            .collect();
        assert!(
            ids.iter().any(|id| id == "CVE-2021-23337"),
            "case {:?}: the vulnerable component is still ruled on, got {ids:?}",
            case.what
        );
    }
}
