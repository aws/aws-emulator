// SPDX-License-Identifier: CC0-1.0

//! A report the recorded catalog KEYS is an entry of the enumeration, carrying the members
//! that key discloses.
//!
//! RULE: AWS Artifact has no `CreateReport`
//! (`smithy_query(query="list_operations")` binds no such operation), so the catalog is the
//! published inventory and `ListReports` is its enumeration — `@paginated(items: reports)`
//! with `nextToken` carrying the rest, so the UNION of the pages is the inventory. A report
//! the published inventory holds is therefore reported once across the exhausted walk, under
//! the ARN `arn:aws:artifact:<region>::report/<reportId>:<version>` of its latest published
//! version, and every member of that entry is the value published for the report that ARN
//! identifies: the members a recording of the live listing discloses for the key carry those
//! disclosed values, and the ones it does not disclose still carry the stored record's own
//! value, within the constraints `ReportSummary` declares for them
//! (`smithy_query(query="shape",shape="ReportSummary")`). Nothing in a request decides any of
//! it, so an inventory short of one of those keys enumerates a successful 200 that a client
//! reads as "no such report", and the reads it would chain after discovery — the version
//! listing, the metadata read, the term acceptance and the download — are unreachable for it.
//!
//! This suite reads the rule from the KEY side: `catalog_published_identity.rs` asserts the
//! enumeration reports nothing but published reports, `catalog_disclosed_entries.rs` that
//! every WHOLE disclosed identity is enumerated with its published members, and
//! `catalog_published_text.rs` the published text. This one holds the inventory to the keys
//! whose disclosure is PARTIAL — the acceptance class, the category and the document a key
//! names, without that entry's own title or period text — because such a key names a
//! published report just as much as a fully disclosed one, and a row is complete when the
//! entry is served with the disclosed members and the stored record answers the whole chain.
//!
//! The rows differ along what the rule generalises over: the acceptance class of the report
//! the key names (both of `AcceptanceType`'s values), the publication class and category, how
//! many versions it publishes (one, two and nine), and how much of its identity the recording
//! discloses (a title and series, or neither).

use aws_smithy_types::DateTime;
use serde_json::Value;

use crate::harness::{
    assert_rendered_date_time, emulator, follow_announced_url, get_report, get_report_metadata,
    get_term_for_report, list_report_versions, page_size_case, walk_reports, ACCEPTANCE_EXPLICIT,
    ACCEPTANCE_PASSTHROUGH, HOME_REGION,
};

/// The page sizes the enumeration is walked at: the unpaged call, the floor of
/// `MaxResultsAttribute`'s `@range(min: 1, max: 300)`, a size that cuts the catalog mid-page,
/// and its ceiling.
const PAGE_SIZES: &[Option<i32>] = &[None, Some(1), Some(2), Some(300)];

/// `PublishedState$PUBLISHED` and `PUBLIC`: the state and visibility of every entry of the
/// published inventory, as the recorded entries carry them.
const PUBLISHED: &str = "PUBLISHED";
/// See [`PUBLISHED`].
const PUBLIC: &str = "PUBLIC";

/// `companyName`/`productName` of every entry: AWS publishes the catalog, under the AWS
/// product, which is what the recorded entries carry.
const AWS: &str = "AWS";

/// `ShortStringAttribute`'s published maximum, which `ReportSummary$name` and
/// `ReportSummary$series` target: `@length(min: 1, max: 256)`
/// (`smithy_query(query="shape",shape="ShortStringAttribute")`).
const SHORT_STRING_MAX: usize = 256;

/// `LongStringAttribute`'s published maximum, which `ReportSummary$description` targets:
/// `@length(min: 1, max: 2048)`, `@pattern ^[^<>]*$`
/// (`smithy_query(query="shape",shape="LongStringAttribute")`).
const LONG_STRING_MAX: usize = 2048;

/// One ARN the recorded `ListReports` body keys an entry by, with the members that recorded
/// entry discloses for it.
struct Keyed {
    /// The `ReportId` the key names.
    id: &'static str,
    /// Every published version of the report, ascending — the count read off the key's
    /// `:<version>`, whose last member is the version the enumeration reports.
    versions: &'static [i64],
    /// `acceptanceType`, which the recorded entry discloses for every row here: one of
    /// `AcceptanceType`'s two values.
    acceptance_type: &'static str,
    /// `category`, likewise disclosed.
    category: &'static str,
    /// `series`, where the recorded entry discloses it. `None` where it does not: the member
    /// is then held to the rule's other half only — the stored record's own value, within the
    /// member's constraints.
    series: Option<&'static str>,
    /// `name`, on the same terms as [`Keyed::series`].
    name: Option<&'static str>,
}

/// The recorded catalog keys this suite holds the inventory to.
///
/// Source: the recorded `ListReports` entries quoted in the issue reports under `issues/` that
/// name each key — `…/report/report-6V7DLoWXc5DU5VeM:2` discloses `acceptanceType` EXPLICIT,
/// `category` "Certifications and Attestations", two published versions and the document the
/// entry is published for (the AWS European Sovereign Cloud SOC 2 Type 1 report);
/// `…/report/report-6tWXUYrEgWzLlxAR:9` discloses that entry's title, series, category,
/// acceptance type and nine versions but not its period text; and
/// `…/report/report-EoPCqoQjoEEMygkU:1` discloses a whole entry of the per-product class.
/// Spelled out here from those recorded entries rather than from `harness::CATALOG` or the
/// seed, so an inventory reseeded without one of these keys — or with another report's
/// acceptance class or category under it — fails here.
const KEYED: &[Keyed] = &[
    Keyed {
        id: "report-6V7DLoWXc5DU5VeM",
        versions: &[1, 2],
        acceptance_type: ACCEPTANCE_EXPLICIT,
        category: "Certifications and Attestations",
        series: None,
        name: None,
    },
    Keyed {
        id: "report-6tWXUYrEgWzLlxAR",
        versions: &[1, 2, 3, 4, 5, 6, 7, 8, 9],
        acceptance_type: ACCEPTANCE_PASSTHROUGH,
        category: "Alignment Documents",
        series: Some("Healthcare"),
        name: Some("HDS Certification in English"),
    },
    Keyed {
        id: "report-EoPCqoQjoEEMygkU",
        versions: &[1],
        acceptance_type: ACCEPTANCE_PASSTHROUGH,
        category: "Certifications and Attestations",
        series: Some("ACR"),
        name: Some("Accessibility Conformance Report (VPAT) - Amazon SageMaker Neo"),
    },
];

/// The newest version `row` publishes — the one the enumeration reports.
fn latest(row: &Keyed) -> i64 {
    *row.versions
        .last()
        .expect("a recorded catalog key names a published version")
}

/// The ARN the recorded listing keys `row`'s entry by.
fn arn_of(row: &Keyed) -> String {
    format!(
        "arn:aws:artifact:{HOME_REGION}::report/{}:{}",
        row.id,
        latest(row)
    )
}

/// The one entry the walk reported for `row`, or a failure naming the walk — a key the
/// enumeration never reports is the defect this suite is about.
fn enumerated<'a>(case: &str, entries: &'a [(usize, Value)], row: &Keyed) -> &'a Value {
    let found: Vec<&Value> = entries
        .iter()
        .map(|(_, summary)| summary)
        .filter(|summary| summary["id"].as_str() == Some(row.id))
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: the report keyed {} is enumerated exactly once across the exhausted \
         walk, got {} entries out of {}",
        arn_of(row),
        found.len(),
        entries.len()
    );
    found[0]
}

/// Assert `entry` carries the members `row`'s recorded key discloses, plus the ones every
/// entry of the published inventory carries.
fn assert_disclosed_members(case: &str, entry: &Value, row: &Keyed) {
    let mut expected: Vec<(&str, String)> = vec![
        ("id", row.id.to_string()),
        ("arn", arn_of(row)),
        ("acceptanceType", row.acceptance_type.to_string()),
        ("category", row.category.to_string()),
        ("companyName", AWS.to_string()),
        ("productName", AWS.to_string()),
        ("state", PUBLISHED.to_string()),
        ("visibility", PUBLIC.to_string()),
    ];
    if let Some(series) = row.series {
        expected.push(("series", series.to_string()));
    }
    if let Some(name) = row.name {
        expected.push(("name", name.to_string()));
    }
    for (member, published) in expected {
        let reported = entry[member].as_str().unwrap_or_default();
        assert_eq!(
            reported, published,
            "case {case:?}: {member} is the value published for {}, expected {published:?}, got \
             {reported:?}",
            arn_of(row)
        );
    }
    assert_eq!(
        entry["version"].as_i64(),
        Some(latest(row)),
        "case {case:?}: the entry names the version its key does, got {entry:?}"
    );
}

/// Assert the members `row`'s key does not disclose are still the stored record's own value,
/// within the constraints `ReportSummary` declares for them — an entry is a summary of a
/// report, not a stub naming one.
fn assert_undisclosed_members_are_complete(case: &str, entry: &Value, row: &Keyed) {
    for member in ["name", "series", "category"] {
        let reported = entry[member].as_str().unwrap_or_default();
        assert!(
            (1..=SHORT_STRING_MAX).contains(&reported.chars().count()),
            "case {case:?}: {member} targets ShortStringAttribute (@length 1..256), so the \
             entry for {} must carry one, got {reported:?}",
            arn_of(row)
        );
    }
    let description = entry["description"].as_str().unwrap_or_default();
    assert!(
        (1..=LONG_STRING_MAX).contains(&description.chars().count())
            && !description.contains('<')
            && !description.contains('>'),
        "case {case:?}: description targets LongStringAttribute (@length 1..2048, @pattern \
         ^[^<>]*$), so the entry for {} must carry one, got {description:?}",
        arn_of(row)
    );
}

/// Assert the entry's reporting-period boundaries are date-time renderings of the instants
/// the stored record holds, and answer them.
fn assert_period(case: &str, entry: &Value, row: &Keyed) -> (DateTime, DateTime) {
    let start = assert_rendered_date_time(case, "periodStart", &entry["periodStart"]);
    let end = assert_rendered_date_time(case, "periodEnd", &entry["periodEnd"]);
    assert!(
        start.secs() < end.secs(),
        "case {case:?}: the period of {} opens before it closes, got {:?} to {:?}",
        arn_of(row),
        entry["periodStart"],
        entry["periodEnd"]
    );
    (start, end)
}

/// RULE, through the enumeration: every recorded catalog key is reported once across the
/// exhausted walk — at every page size, so a key reached on a later page is served exactly as
/// one on the first — carrying the members its recorded entry discloses and a complete
/// summary besides.
#[tokio::test]
async fn every_recorded_catalog_key_is_enumerated_with_the_members_it_discloses() {
    let router = emulator();

    for size in PAGE_SIZES {
        let walk_case = page_size_case(*size);
        let entries = walk_reports(&router, &walk_case, *size).await;

        for row in KEYED {
            let case = format!("{walk_case} {}", arn_of(row));
            let entry = enumerated(&case, &entries, row);
            assert_disclosed_members(&case, entry, row);
            assert_undisclosed_members_are_complete(&case, entry, row);
            assert_period(&case, entry, row);
        }
    }
}

/// RULE, through the reads a client chains after discovering an entry: the key resolves at
/// every version the report publishes, the record those reads serve is the one the entry
/// projected, and the document the report publishes is really held — the acceptance mints the
/// receipt `GetReportRequest$termToken` requires and the download it authorises resolves to
/// bytes.
#[tokio::test]
async fn a_recorded_catalog_key_resolves_through_the_reads_a_client_chains() {
    let router = emulator();
    let entries = walk_reports(&router, "key round trip", Some(4)).await;

    for row in KEYED {
        let case = arn_of(row);
        let entry = enumerated(&case, &entries, row).clone();

        // The report's own version listing holds every version its key implies.
        let versions = list_report_versions(&router, &format!("?reportId={}", row.id)).await;
        assert_eq!(
            versions.status, 200,
            "case {case:?}: the version listing must be served, got {} with {:?}",
            versions.status, versions.body
        );
        let published: Vec<i64> = versions
            .reports()
            .iter()
            .map(|summary| summary["version"].as_i64().unwrap_or_default())
            .collect();
        assert_eq!(
            published,
            row.versions.to_vec(),
            "case {case:?}: every published version of the keyed report must be listed, got \
             {published:?}"
        );

        // And the metadata read of each of them answers from the same stored record.
        for version in row.versions {
            let case = format!("{case} read at v{version}");
            let metadata = get_report_metadata(
                &router,
                &format!("?reportId={}&reportVersion={version}", row.id),
            )
            .await;
            assert_eq!(
                metadata.status, 200,
                "case {case:?}: the metadata read must be served, got {} with {:?}",
                metadata.status, metadata.body
            );
            let detail = &metadata.body["reportDetails"];
            assert_eq!(
                detail["arn"].as_str().unwrap_or_default(),
                format!(
                    "arn:aws:artifact:{HOME_REGION}::report/{}:{version}",
                    row.id
                ),
                "case {case:?}: the read names the ARN of the version asked for, got {detail:?}"
            );
            for member in ["name", "series", "category", "acceptanceType", "description"] {
                assert_eq!(
                    detail[member].as_str().unwrap_or_default(),
                    entry[member].as_str().unwrap_or_default(),
                    "case {case:?}: the enumeration and the read project ONE record, so \
                     {member} must agree, got {detail:?}"
                );
            }
        }

        // The download chain, which is what makes the entry a report a client can fetch
        // rather than a row in a list: the acceptance mints the receipt, the receipt serves
        // the document, and the URL it announces resolves to bytes this service holds.
        let term = get_term_for_report(&router, &format!("?reportId={}", row.id)).await;
        assert_eq!(
            term.status, 200,
            "case {case:?}: the term of a published report must be served, got {} with {:?}",
            term.status, term.body
        );
        let token = term.body["termToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the acceptance mints a receipt, got {:?}",
                    term.body
                )
            })
            .to_string();
        let served = get_report(
            &router,
            &format!("?reportId={}&termToken={token}", row.id),
        )
        .await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the receipt of this report's own acceptance must serve it, got {} \
             with {:?}",
            served.status, served.body
        );
        let url = served.body["documentPresignedUrl"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: a served download announces a document, got {:?}",
                    served.body
                )
            })
            .to_string();
        let document = follow_announced_url(&router, &case, &url).await;
        assert_eq!(
            document.status, 200,
            "case {case:?}: the announced document must resolve, got {} for {url:?}",
            document.status
        );
        assert!(
            !document.bytes.is_empty(),
            "case {case:?}: the announced document must carry bytes, got {} for {url:?}",
            document.bytes.len()
        );
    }
}
