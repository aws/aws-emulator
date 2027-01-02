// SPDX-License-Identifier: CC0-1.0

//! A published catalog string is reported as its publisher wrote it, character for
//! character.
//!
//! RULE: the title and the description of a report are text the PUBLISHER of the document
//! wrote, so the service stores and reports them as the exact Unicode text they are
//! published as, transliterating nothing: a typographic character of the published text —
//! U+2019 RIGHT SINGLE QUOTATION MARK, U+201C/U+201D LEFT/RIGHT DOUBLE QUOTATION MARK, a
//! U+00AE REGISTERED SIGN, a U+00A0 NO-BREAK SPACE — is reported as itself and never folded
//! to an ASCII lookalike.
//! Nothing in the model asks for a folding: `ReportSummary$description` and
//! `ReportDetail$description` target `LongStringAttribute`, whose `@pattern ^[^<>]*$`
//! excludes `<` and `>` and nothing else, and the `@pattern` on the `ShortStringAttribute`
//! the title targets bounds what a REQUEST may send rather than what the catalog publishes
//! (`smithy_query(query="shape",shape="LongStringAttribute,ShortStringAttribute")`), which
//! is why a published title already carries punctuation that pattern does not admit.
//!
//! Why it matters as its own suite: a folded copy is word-for-word right and byte-for-byte
//! wrong, so the suites that read a description as prose
//! (`report_published_description.rs`) and the ones that compare a row's members
//! (`catalog_published_text.rs`) can pass over text no publisher published. The rows below
//! therefore spell the published characters out and name the ASCII folding each one has, so
//! a catalog reseeded with the folding fails here.
//!
//! The rows differ along what the rule generalises over: the member the text is carried by
//! (a title and a description), the class of non-ASCII character (a lone quotation mark, a
//! matched pair of them, a symbol, and a space that is not the ASCII one), how many such
//! characters one string carries (one, two, three) and the publication class of the report
//! carrying it (an alignment document and a per-product accessibility-conformance report) —
//! and one row is the SAME sentence another entry of its class publishes with the ASCII
//! space, so neither spelling may be folded onto the other.

use serde_json::Value;

use crate::harness::{
    emulator, get_report_metadata, list_report_versions, page_size_case, walk_reports, CATALOG,
};

/// The page sizes the enumeration is walked at: the unpaged call, the floor of
/// `MaxResultsAttribute`'s `@range(min: 1, max: 300)`, a size that cuts the catalog
/// mid-page, and its ceiling.
const PAGE_SIZES: &[Option<i32>] = &[None, Some(1), Some(2), Some(300)];

/// One published string of the catalog, with the characters it is published with.
struct Encoded {
    /// The `ReportId` of the report that publishes the text.
    id: &'static str,
    /// The member carrying it, as `smithy_query(query="shape",shape="ReportSummary")`
    /// spells it.
    member: &'static str,
    /// The text AWS publishes, character for character.
    published: &'static str,
    /// The same text with its typographic characters folded to their ASCII lookalikes —
    /// what a store that transliterates what it was given would serve.
    folded: &'static str,
    /// The non-ASCII scalars the published text carries.
    marks: &'static [char],
}

/// The published strings this suite holds the catalog to.
///
/// Source: the recorded `ListReports` entries quoted in the issue reports under `issues/`
/// that name each id — the entry keyed `…/report/report-CKWRe4CwVxUEA8yg:2` carries the
/// title and the description below with `European Banking Authority\u{2019}s` and
/// `(\u{201C}Circular 285\u{201D})`, the recorded entry of the
/// accessibility-conformance class carries that class's description with `ITI VPAT\u{00ae}`,
/// and the entries keyed `…/report/report-8edLvaBFbvnQCR1L:1` and
/// `…/report/report-G1t3WuRDBH148xiD:1` carry both their title and their
/// description with U+00A0 NO-BREAK SPACE where the other entries of that same class carry
/// the ASCII space.
/// Spelled out here rather than read from `src/state.rs`, so a row reseeded with an ASCII
/// folding of its published text fails here.
const ENCODED: &[Encoded] = &[
    Encoded {
        id: "report-CKWRe4CwVxUEA8yg",
        member: "name",
        published: "AWS User Guide to the European Banking Authority Guidelines and Bank of \
                    Italy\u{2019}s Circular 285/2013",
        folded: "AWS User Guide to the European Banking Authority Guidelines and Bank of \
                 Italy's Circular 285/2013",
        marks: &['\u{2019}'],
    },
    Encoded {
        id: "report-CKWRe4CwVxUEA8yg",
        member: "description",
        published: "This document provides information to financial institutions that are \
                    located in Italy and seek to use AWS services. It provides various \
                    considerations related to the European Banking Authority\u{2019}s (EBA) \
                    Guidelines on outsourcing arrangements and the national discretion for \
                    its application to the Italian market according to Circular No. 285 \
                    issued by the Bank of Italy on December 17th, 2013 \
                    (\u{201C}Circular 285\u{201D}), as amended from time to time.",
        folded: "This document provides information to financial institutions that are \
                 located in Italy and seek to use AWS services. It provides various \
                 considerations related to the European Banking Authority's (EBA) \
                 Guidelines on outsourcing arrangements and the national discretion for \
                 its application to the Italian market according to Circular No. 285 \
                 issued by the Bank of Italy on December 17th, 2013 \
                 (\"Circular 285\"), as amended from time to time.",
        marks: &['\u{2019}', '\u{201C}', '\u{201D}'],
    },
    Encoded {
        id: "report-EoPCqoQjoEEMygkU",
        member: "description",
        published: "This document is an Accessibility Conformance Report (ACR) based on the \
                    ITI VPAT\u{00ae} and is intended to provide information on the \
                    accessibility of the relevant AWS product or service. The VPAT \
                    references accessibility standards for information and communications \
                    technology including: Section 508 (U.S.), EN 301 549 (EU), and W3C/WAI \
                    WCAG.",
        folded: "This document is an Accessibility Conformance Report (ACR) based on the \
                 ITI VPAT(R) and is intended to provide information on the \
                 accessibility of the relevant AWS product or service. The VPAT \
                 references accessibility standards for information and communications \
                 technology including: Section 508 (U.S.), EN 301 549 (EU), and W3C/WAI \
                 WCAG.",
        marks: &['\u{00ae}'],
    },
    Encoded {
        // A SECOND entry of that class published with the no-break spacing: the recorded
        // entry keyed `…/report/report-8edLvaBFbvnQCR1L:1` carries U+00A0 between the
        // template and the product evaluated in its title…
        id: "report-8edLvaBFbvnQCR1L",
        member: "name",
        published: "Accessibility Conformance Report (VPAT) -\u{a0}AWS Batch",
        folded: "Accessibility Conformance Report (VPAT) - AWS Batch",
        marks: &['\u{00a0}'],
    },
    Encoded {
        // …and, in the same entry, on either side of the template's name in its description,
        // so the entry is served with its own spacing in BOTH members and not with the
        // ASCII-spaced sentence the other entries of the class publish.
        id: "report-8edLvaBFbvnQCR1L",
        member: "description",
        published: "This document is an Accessibility Conformance Report (ACR) based on \
                    the\u{a0}ITI VPAT\u{00ae}\u{a0}and is intended to provide information \
                    on the accessibility of the relevant AWS product or service. The VPAT \
                    references accessibility standards for information and communications \
                    technology including: Section 508 (U.S.), EN 301 549 (EU), and W3C/WAI \
                    WCAG.",
        folded: "This document is an Accessibility Conformance Report (ACR) based on \
                 the ITI VPAT(R) and is intended to provide information \
                 on the accessibility of the relevant AWS product or service. The VPAT \
                 references accessibility standards for information and communications \
                 technology including: Section 508 (U.S.), EN 301 549 (EU), and W3C/WAI \
                 WCAG.",
        marks: &['\u{00a0}', '\u{00ae}'],
    },
    Encoded {
        // The recorded entry keyed `…/report/report-G1t3WuRDBH148xiD:1` carries this title
        // with U+00A0 NO-BREAK SPACE between the template and the product evaluated, where
        // the other titles of its class carry an ASCII space.
        id: "report-G1t3WuRDBH148xiD",
        member: "name",
        published: "Accessibility Conformance Report (VPAT) -\u{a0}AWS Console Mobile \
                    Application (ACMA) for Android",
        folded: "Accessibility Conformance Report (VPAT) - AWS Console Mobile \
                 Application (ACMA) for Android",
        marks: &['\u{00a0}'],
    },
    Encoded {
        // The SAME entry's description: the recorded body carries U+00A0 on either side of
        // the template's name (`…based on the ITI VPAT\u{00ae} and is intended…`, with each
        // of those two spaces a NO-BREAK one), while the other entries of this class publish
        // that sentence with the ASCII space, so the spacing is content of the published
        // record rather than a property of the class — and a store that normalised its
        // whitespace would serve the folding below for every one of them.
        id: "report-G1t3WuRDBH148xiD",
        member: "description",
        published: "This document is an Accessibility Conformance Report (ACR) based on \
                    the\u{a0}ITI VPAT\u{00ae}\u{a0}and is intended to provide information \
                    on the accessibility of the relevant AWS product or service. The VPAT \
                    references accessibility standards for information and communications \
                    technology including: Section 508 (U.S.), EN 301 549 (EU), and W3C/WAI \
                    WCAG.",
        folded: "This document is an Accessibility Conformance Report (ACR) based on \
                 the ITI VPAT(R) and is intended to provide information \
                 on the accessibility of the relevant AWS product or service. The VPAT \
                 references accessibility standards for information and communications \
                 technology including: Section 508 (U.S.), EN 301 549 (EU), and W3C/WAI \
                 WCAG.",
        marks: &['\u{00a0}', '\u{00ae}'],
    },
];

/// U+FFFD REPLACEMENT CHARACTER: what a text that lost a character on its way through a
/// lossy re-encoding carries in its place.
const REPLACEMENT: char = '\u{fffd}';

/// The text members of a catalog record, as the model spells them.
const TEXT_MEMBERS: &[&str] = &["name", "description", "series", "category"];

/// Assert one record carries `row`'s published text in `row.member`.
fn assert_published_characters(case: &str, record: &Value, row: &Encoded) {
    let served = record[row.member].as_str().unwrap_or_default();
    assert_eq!(
        served, row.published,
        "case {case:?}: {} is the published text of this report, reported character for \
         character, expected {:?}, got {served:?}",
        row.member, row.published
    );
    for mark in row.marks {
        assert!(
            served.contains(*mark),
            "case {case:?}: {} carries {mark:?} (U+{:04X}) where it is published, got \
             {served:?}",
            row.member,
            u32::from(*mark)
        );
    }
    assert!(
        !served.contains(REPLACEMENT),
        "case {case:?}: {} must not carry a replacement character, got {served:?}",
        row.member
    );
}

/// RULE, as the table's own invariant: every row names a folding that DIFFERS from the
/// published text, and differs by being ASCII where the published text is not. Asserted
/// once here rather than per case, so the per-case assertions carry no tautology: a row
/// whose "folding" were the published text itself would make them pass over a folded
/// catalog.
#[test]
fn every_row_names_a_folding_of_its_published_text() {
    for row in ENCODED {
        let case = format!("{} {}", row.id, row.member);
        assert_ne!(
            row.published, row.folded,
            "case {case:?}: the folding must differ from the published text, got \
             {:?}",
            row.folded
        );
        assert!(
            !row.published.is_ascii() && row.folded.is_ascii(),
            "case {case:?}: the published text carries the characters an ASCII folding \
             loses, got published {:?} and folded {:?}",
            row.published,
            row.folded
        );
    }
}

/// The entry the walk reported for `id`, or a failure naming the walk.
fn enumerated<'a>(case: &str, entries: &'a [(usize, Value)], id: &str) -> &'a Value {
    let found: Vec<&Value> = entries
        .iter()
        .map(|(_, summary)| summary)
        .filter(|summary| summary["id"].as_str() == Some(id))
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: a published report is enumerated exactly once across the walk, got \
         {} entries out of {}",
        found.len(),
        entries.len()
    );
    found[0]
}

/// RULE through the enumeration: every published string is reported with the characters it
/// is published with, on whichever page and at whichever page size — a folding is not a
/// property of a page.
#[tokio::test]
async fn the_enumeration_reports_published_text_character_for_character() {
    let router = emulator();

    for size in PAGE_SIZES {
        let walked = page_size_case(*size);
        let entries = walk_reports(&router, &walked, *size).await;

        for row in ENCODED {
            let case = format!("{walked} {} {}", row.id, row.member);
            assert_published_characters(&case, enumerated(&case, &entries, row.id), row);
        }
    }
}

/// RULE through the single-report reads: the same stored characters, at every version the
/// report publishes, so a client that discovered an entry and then read it sees one text.
#[tokio::test]
async fn every_projection_reports_the_published_characters() {
    let router = emulator();

    for row in ENCODED {
        let listed = list_report_versions(&router, &format!("?reportId={}", row.id)).await;
        assert_eq!(
            listed.status, 200,
            "case {:?}: the version listing must be served, got {} with {:?}",
            row.id, listed.status, listed.body
        );
        assert!(
            !listed.reports().is_empty(),
            "case {:?}: the report publishes at least one version, got {:?}",
            row.id,
            listed.body
        );
        for summary in listed.reports() {
            let version = summary["version"].as_i64().unwrap_or_default();
            let case = format!("{} v{version} listed", row.id);
            assert_published_characters(&case, summary, row);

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
            let case = format!("{} v{version} metadata", row.id);
            assert_published_characters(&case, &metadata.body["reportDetails"], row);
        }
    }
}

/// Two entries of ONE publication class that publish the same sentence with different
/// spacing: the pair the rule is sharpest on, since a store that normalised whitespace, or
/// one that served a whole class from a single string, would report one text for both.
///
/// Source: the recorded `ListReports` entries keyed `…/report/report-G1t3WuRDBH148xiD:1`,
/// whose `description` carries U+00A0 NO-BREAK SPACE on either side of the template's name,
/// and `…/report/report-EoPCqoQjoEEMygkU:1`, whose `description` carries the ASCII space
/// in those two places and is otherwise the same sentence.
const SAME_SENTENCE_DIFFERENT_SPACING: (&str, &str) =
    ("report-G1t3WuRDBH148xiD", "report-EoPCqoQjoEEMygkU");

/// RULE at its sharpest: the spacing of a published string belongs to the ENTRY, so two
/// reports of one class publishing one sentence with different space characters are each
/// served as published — the same words, and not the same string.
#[tokio::test]
async fn one_sentence_published_with_two_spacings_keeps_both() {
    let router = emulator();
    let case = "one sentence, two spacings";
    let entries = walk_reports(&router, case, Some(5)).await;
    let (no_break_id, ascii_id) = SAME_SENTENCE_DIFFERENT_SPACING;

    let served = |id: &str| -> String {
        enumerated(case, &entries, id)["description"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    let no_break = served(no_break_id);
    let ascii = served(ascii_id);

    // The same words, so neither entry carries a sentence written about another document…
    assert_eq!(
        no_break.replace('\u{a0}', " "),
        ascii,
        "case {case:?}: both entries publish one sentence about the template, got \
         {no_break:?} against {ascii:?}"
    );
    // …and not the same string: each is served with the space characters ITS entry is
    // published with.
    assert_ne!(
        no_break, ascii,
        "case {case:?}: {no_break_id} publishes this sentence with U+00A0 where {ascii_id} \
         publishes the ASCII space, so the two must differ, got {no_break:?}"
    );
    assert!(
        no_break.contains('\u{a0}') && !ascii.contains('\u{a0}'),
        "case {case:?}: expected U+00A0 in {no_break_id} only, got {no_break:?} against \
         {ascii:?}"
    );
}

/// RULE over the WHOLE catalog rather than the rows above: no text member of any entry
/// carries a replacement character, and the catalog really does serve text outside ASCII —
/// a catalog that folded every published string would satisfy the first half and fail the
/// second.
#[tokio::test]
async fn the_whole_catalog_serves_its_text_unmangled() {
    let router = emulator();
    let case = "whole catalog";
    let entries = walk_reports(&router, case, None).await;
    assert_eq!(
        entries.len(),
        CATALOG.len(),
        "case {case:?}: the enumeration must report every published report, got {} entries",
        entries.len()
    );

    let mut beyond_ascii = 0usize;
    for (_, summary) in &entries {
        let id = summary["id"].as_str().unwrap_or_default().to_string();
        for member in TEXT_MEMBERS {
            let served = summary[*member].as_str().unwrap_or_default();
            assert!(
                !served.contains(REPLACEMENT),
                "case {case:?}: {id} {member} must not carry a replacement character, got \
                 {served:?}"
            );
            if !served.is_ascii() {
                beyond_ascii += 1;
            }
        }
    }

    assert!(
        beyond_ascii >= ENCODED.len(),
        "case {case:?}: the published catalog carries text outside ASCII, so the listing \
         must report at least {} such members, got {beyond_ascii}",
        ENCODED.len()
    );
}
