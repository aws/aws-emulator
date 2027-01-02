// SPDX-License-Identifier: CC0-1.0

//! What identifies a FINDING in a `ScanSbom` report, end-to-end over HTTP.
//!
//! The rules under test:
//!
//! * a scan reports one finding per MATCH — one component against one advisory
//!   the store holds for that component's package — and at one component a
//!   record is identified by the vulnerability it states: two records stating
//!   one vulnerability for one component are that advisory held twice and
//!   report ONE finding, while records stating different vulnerabilities stay
//!   separate findings even where one vendor advisory publishes both of them
//!   under a single id;
//! * `useVendorAdvisories` chooses which of a vulnerability's publications the
//!   report NAMES it by — the model documents the member as "whether to return
//!   vendor advisory IDs as vulnerabilities when available"
//!   (`ScanSbomRequest$useVendorAdvisories`) — so the match set it is taken
//!   over, the counts summarised from it and the ids the recorded scan states
//!   are the same whichever publication was asked for;
//! * neither the match set nor those counts depend on the order the store holds
//!   the records in.
//!
//! The rows inject their advisories into the SAME store the handler answers
//! from, because the seeded catalog (`src/state.rs::seed_vulnerability_db`)
//! holds no coordinate that two records state one vulnerability at.

use super::scan_sbom::{bom, component, emulator, post_scan};
use serde_json::{json, Value};
use service_com_amazonaws_inspectorscan_inspectorscan::state::{
    build_index, ComAmazonawsInspectorscanInspectorscanState, ReleaseVersion, VendorAdvisory,
    VersionRange, VulnRecord,
};
use std::sync::Arc;

/// The modeled `outputFormat` values — `src/ops/types`' `OUTPUT_FORMAT_VALUES`,
/// generated from the model's `OutputFormat` enum.
const FORMATS: &[&str] = &["INSPECTOR", "INSPECTOR_ALT", "CYCLONE_DX_1_5"];

/// The format that collapses the matches of one reported advisory into a single
/// node, so its node count is the grouping rather than the match count.
const PER_ADVISORY_FORMAT: &str = "INSPECTOR_ALT";

/// The format that answers the submitted CycloneDX document augmented with the
/// scan, which states the scan's totals as namespaced `metadata.properties`
/// rather than as a `vulnerability_count` object.
const CYCLONEDX_FORMAT: &str = "CYCLONE_DX_1_5";

/// The namespace the scan's own annotations live under in a CycloneDX report.
const NAMESPACE: &str = "amazon:inspector:sbom_scanner";

/// The severity buckets a scan summary is reported over: the Inspector forms'
/// `vulnerability_count` member names, each paired with the CycloneDX property
/// that states the same total. Every finding is counted in exactly one of them,
/// so their sum is how many findings the report carries.
const BUCKETS: &[(&str, &str)] = &[
    ("critical", "critical_vulnerabilities"),
    ("high", "high_vulnerabilities"),
    ("medium", "medium_vulnerabilities"),
    ("low", "low_vulnerabilities"),
    ("other", "other_vulnerabilities"),
];

/// The coordinate every row's records and the scanned component sit at: a
/// package of a distribution that maintains its own security stream, which is
/// where a vulnerability has a vendor publication beside the database one.
const PACKAGE_TYPE: &str = "rpm";
const DISTRIBUTION: &str = "amzn";
const PACKAGE_NAME: &str = "zlib";
const COMPONENT_VERSION: &str = "1.2.11";
const COMPONENT_PURL: &str = "pkg:rpm/amzn/zlib@1.2.11";
const COMPONENT_REF: &str = "ref-zlib";

/// One advisory to seed: the vulnerability-database id it states, and the
/// vendor advisory published for it where the vendor published one.
#[derive(Debug, Clone, Copy)]
struct Seeded {
    cve: &'static str,
    vendor_id: Option<&'static str>,
}

/// The record `seeded` states, at the row coordinate and over a range the
/// scanned component's version falls in.
fn advisory(seeded: Seeded) -> VulnRecord {
    VulnRecord {
        cve_id: seeded.cve.to_string(),
        source: "NVD".to_string(),
        source_url: Some(format!("https://nvd.nist.gov/vuln/detail/{}", seeded.cve)),
        package_name: PACKAGE_NAME.to_string(),
        package_type: PACKAGE_TYPE.to_string(),
        distribution: Some(DISTRIBUTION.to_string()),
        affected: VersionRange::before(ReleaseVersion::new(1, 3, 0)),
        fixed_in_version: Some("1.3.0".to_string()),
        cvss_v3_score: 7.5,
        cvss_v3_vector: "CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:N/I:N/A:H".to_string(),
        nvd_severity: "HIGH".to_string(),
        inspector_score: 7.5,
        inspector_cvss_vector: "CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:N/I:N/A:H".to_string(),
        inspector_severity: "HIGH".to_string(),
        epss_score: None,
        cwes: vec![787],
        description: format!("{} applies to {PACKAGE_NAME}.", seeded.cve),
        published: "2022-03-25T00:00:00Z".to_string(),
        modified: "2022-09-01T00:00:00Z".to_string(),
        vendor_advisory: seeded.vendor_id.map(|id| VendorAdvisory {
            id: id.to_string(),
            source: "Amazon Linux Security Center".to_string(),
            url: Some(format!(
                "https://alas.aws.amazon.com/AL2023/{}.html",
                id.replace("ALAS2023-", "ALAS-")
            )),
        }),
    }
}

/// Put `records` into the SAME store the handler reads, and rebuild the lookup
/// index over it so a scan matches them like any other advisory.
fn seed(engine: &Arc<engine::InMemoryEngine>, records: &[Seeded]) {
    let state = engine.state::<ComAmazonawsInspectorscanInspectorscanState>();
    let mut state = state.lock();
    for record in records {
        state.vulnerability_db.push(advisory(*record));
    }
    let index = build_index(&state.vulnerability_db);
    state.index = index;
}

/// The one-component document every row scans.
fn sbom() -> Value {
    bom(vec![component(
        COMPONENT_REF,
        PACKAGE_NAME,
        COMPONENT_VERSION,
        COMPONENT_PURL,
    )])
}

/// A `ScanSbom` request for the row document in `format`, naming the
/// publication the report states its vulnerabilities under.
fn request(format: &str, use_vendor_advisories: bool) -> Value {
    json!({
        "sbom": sbom(),
        "outputFormat": format,
        "useVendorAdvisories": use_vendor_advisories,
    })
}

/// How many findings the report says it carries, read off the totals it
/// summarises them under: the five buckets count every finding exactly once, so
/// their sum is the size of the match set whatever format states them.
fn summarised_findings(report: &Value, format: &str) -> u64 {
    BUCKETS
        .iter()
        .map(|(member, property)| {
            if format == CYCLONEDX_FORMAT {
                let name = format!("{NAMESPACE}:{property}");
                report["metadata"]["properties"]
                    .as_array()
                    .and_then(|entries| {
                        entries
                            .iter()
                            .find(|entry| entry["name"].as_str() == Some(name.as_str()))
                    })
                    .and_then(|entry| entry["value"].as_str())
                    .and_then(|value| value.parse::<u64>().ok())
                    .unwrap_or_default()
            } else {
                report["vulnerability_count"][member]
                    .as_u64()
                    .unwrap_or_default()
            }
        })
        .sum()
}

/// How many vulnerability nodes a report lists.
fn node_count(report: &Value) -> u64 {
    reported_ids(report).len() as u64
}

/// The ids a report lists its vulnerability nodes under, in report order.
fn reported_ids(report: &Value) -> Vec<String> {
    report["vulnerabilities"]
        .as_array()
        .map(|nodes| {
            nodes
                .iter()
                .map(|node| node["id"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The ids the recorded scans say they reported, in their own order.
fn recorded_ids(engine: &Arc<engine::InMemoryEngine>) -> Vec<Vec<String>> {
    let state = engine.state::<ComAmazonawsInspectorscanInspectorscanState>();
    let state = state.lock();
    state
        .scans()
        .iter()
        .map(|record| record.finding_ids.clone())
        .collect()
}

/// One row: the advisories the store holds for the scanned component's package,
/// and how many MATCHES a scan of that component therefore reports.
#[derive(Debug)]
struct Case {
    what: &'static str,
    records: Vec<Seeded>,
    matches: u64,
}

/// The vulnerability-database ids the rows state. `SECOND_CVE` sorts between
/// the vendor advisory id below and `FIRST_CVE`, which is what puts a third
/// record BETWEEN two records of one vulnerability once the report is ordered by
/// the ids it names them under.
const FIRST_CVE: &str = "CVE-2018-25032";
const SECOND_CVE: &str = "CVE-2016-9841";
const THIRD_CVE: &str = "CVE-2022-37434";
const VENDOR_ID: &str = "ALAS2023-2022-018";
/// One vendor advisory announcing the fixes for two vulnerabilities at once,
/// which is how a distribution publishes a release that closes several.
const SHARED_VENDOR_ID: &str = "ALAS2023-2022-021";

/// Rows differing along what the rule generalises over: how many records the
/// store holds for the package, whether two of them state one vulnerability,
/// whether a record carries a vendor publication, where a record of another
/// vulnerability falls among them once the report is ordered, and the order the
/// store holds them in.
fn cases() -> Vec<Case> {
    vec![
        Case {
            what: "one advisory for the package",
            records: vec![Seeded {
                cve: FIRST_CVE,
                vendor_id: None,
            }],
            matches: 1,
        },
        Case {
            what: "two advisories stating different vulnerabilities",
            records: vec![
                Seeded {
                    cve: FIRST_CVE,
                    vendor_id: None,
                },
                Seeded {
                    cve: SECOND_CVE,
                    vendor_id: None,
                },
            ],
            matches: 2,
        },
        Case {
            what: "two records of ONE vulnerability, the second carrying a vendor publication",
            records: vec![
                Seeded {
                    cve: FIRST_CVE,
                    vendor_id: None,
                },
                Seeded {
                    cve: FIRST_CVE,
                    vendor_id: Some(VENDOR_ID),
                },
            ],
            matches: 1,
        },
        Case {
            what: "those two records with another vulnerability's record ordered between them",
            records: vec![
                Seeded {
                    cve: FIRST_CVE,
                    vendor_id: None,
                },
                Seeded {
                    cve: SECOND_CVE,
                    vendor_id: None,
                },
                Seeded {
                    cve: FIRST_CVE,
                    vendor_id: Some(VENDOR_ID),
                },
            ],
            matches: 2,
        },
        Case {
            what: "the same three records in another store order",
            records: vec![
                Seeded {
                    cve: FIRST_CVE,
                    vendor_id: Some(VENDOR_ID),
                },
                Seeded {
                    cve: FIRST_CVE,
                    vendor_id: None,
                },
                Seeded {
                    cve: SECOND_CVE,
                    vendor_id: None,
                },
            ],
            matches: 2,
        },
        Case {
            what: "two vulnerabilities published under ONE vendor advisory id",
            records: vec![
                Seeded {
                    cve: FIRST_CVE,
                    vendor_id: Some(SHARED_VENDOR_ID),
                },
                Seeded {
                    cve: THIRD_CVE,
                    vendor_id: Some(SHARED_VENDOR_ID),
                },
            ],
            matches: 2,
        },
    ]
}

/// The three records of the regression row, whose store order every
/// permutation of is scanned below.
fn ordering_records() -> Vec<Seeded> {
    vec![
        Seeded {
            cve: FIRST_CVE,
            vendor_id: None,
        },
        Seeded {
            cve: SECOND_CVE,
            vendor_id: None,
        },
        Seeded {
            cve: FIRST_CVE,
            vendor_id: Some(VENDOR_ID),
        },
    ]
}

/// Every order three records can be held in.
const ORDERS: &[[usize; 3]] = &[
    [0, 1, 2],
    [0, 2, 1],
    [1, 0, 2],
    [1, 2, 0],
    [2, 0, 1],
    [2, 1, 0],
];

#[tokio::test]
async fn a_scan_reports_one_finding_per_match_whichever_publication_names_it() {
    for case in cases() {
        for format in FORMATS {
            for use_vendor_advisories in [false, true] {
                let (engine, router) = emulator();
                seed(&engine, &case.records);
                let label = format!(
                    "{:?} in {format} (useVendorAdvisories={use_vendor_advisories})",
                    case.what
                );
                let (status, response) =
                    post_scan(&router, &request(format, use_vendor_advisories)).await;
                assert_eq!(
                    status, 200,
                    "case {label}: expected HTTP 200, got {status}: {response}"
                );
                let report = &response["sbom"];
                assert_eq!(
                    summarised_findings(report, format),
                    case.matches,
                    "case {label}: expected the scan to summarise {} findings, got {report}",
                    case.matches
                );
                if *format != CYCLONEDX_FORMAT {
                    assert_eq!(
                        report["findingCount"].as_u64(),
                        Some(case.matches),
                        "case {label}: expected findingCount {}, got {}",
                        case.matches,
                        report["findingCount"]
                    );
                }
                // A format that lists one node per match lists exactly the
                // match set; the per-advisory form groups those matches, so its
                // node count is the grouping and is pinned elsewhere.
                if *format != PER_ADVISORY_FORMAT {
                    assert_eq!(
                        node_count(report),
                        case.matches,
                        "case {label}: expected {} vulnerability nodes, got {:?}",
                        case.matches,
                        reported_ids(report)
                    );
                }
                assert_eq!(
                    recorded_ids(&engine),
                    vec![reported_ids(report)],
                    "case {label}: the recorded scan lists the ids the response named, got {}",
                    report["vulnerabilities"]
                );
            }
        }
    }
}

#[tokio::test]
async fn the_publication_a_report_names_its_vulnerabilities_by_does_not_change_how_many_it_carries()
{
    for case in cases() {
        for format in FORMATS {
            let mut answers: Vec<(bool, u64, u64)> = Vec::new();
            for use_vendor_advisories in [false, true] {
                let (engine, router) = emulator();
                seed(&engine, &case.records);
                let (status, response) =
                    post_scan(&router, &request(format, use_vendor_advisories)).await;
                assert_eq!(
                    status, 200,
                    "case {:?} in {format} (useVendorAdvisories={use_vendor_advisories}): \
                     expected HTTP 200, got {status}: {response}",
                    case.what
                );
                let report = &response["sbom"];
                answers.push((
                    use_vendor_advisories,
                    summarised_findings(report, format),
                    node_count(report),
                ));
            }
            let (_, without_total, without_nodes) = answers[0];
            let (_, with_total, with_nodes) = answers[1];
            assert_eq!(
                without_total, with_total,
                "case {:?} in {format}: useVendorAdvisories chooses which ids the report \
                 states, not how many findings it carries; got {without_total} findings \
                 without vendor advisory ids and {with_total} with them",
                case.what
            );
            if format != &PER_ADVISORY_FORMAT {
                assert_eq!(
                    without_nodes, with_nodes,
                    "case {:?} in {format}: useVendorAdvisories chooses which ids the report \
                     states, not how many nodes it lists; got {without_nodes} then {with_nodes}",
                    case.what
                );
            }
        }
    }
}

#[tokio::test]
async fn the_match_set_does_not_depend_on_the_order_the_store_holds_the_records_in() {
    let records = ordering_records();
    for order in ORDERS {
        let held: Vec<Seeded> = order.iter().map(|&i| records[i]).collect();
        for use_vendor_advisories in [false, true] {
            let (engine, router) = emulator();
            seed(&engine, &held);
            let label = format!(
                "records held as {order:?} (useVendorAdvisories={use_vendor_advisories})"
            );
            let (status, response) =
                post_scan(&router, &request("INSPECTOR", use_vendor_advisories)).await;
            assert_eq!(
                status, 200,
                "case {label}: expected HTTP 200, got {status}: {response}"
            );
            let report = &response["sbom"];
            // Two vulnerabilities are stated for the package, one of them by
            // two records: two matches, whatever order they were found in.
            assert_eq!(
                report["findingCount"].as_u64(),
                Some(2),
                "case {label}: expected findingCount 2, got {report}"
            );
            assert_eq!(
                node_count(report),
                2,
                "case {label}: expected 2 vulnerability nodes, got {:?}",
                reported_ids(report)
            );
        }
    }
}
