// SPDX-License-Identifier: CC0-1.0

//! The accessibility-conformance class of the published report catalog: the Accessibility
//! Conformance Report (the Voluntary Product Accessibility Template) AWS publishes for a
//! product it has evaluated.
//!
//! This class lives in its own file because of how it is SHAPED. The rest of the catalog
//! ([`super::SEED`]) is one row per compliance programme — one certificate, one
//! attestation, one questionnaire — while an accessibility-conformance report is published
//! PER PRODUCT, so the class is a set of rows that grows with the products AWS evaluates
//! and shares one series, one category, one acceptance type and one published description
//! between all of them. Those are therefore stated once here rather than repeated on every
//! row.
//!
//! Catalog membership is not something the model bounds: AWS Artifact has no
//! `CreateReport`, so what the catalog holds is the published inventory, and a row is
//! seeded only for a report whose PUBLISHED IDENTITY is known, as
//! [`super::programme_reports`] states the rule for the catalog as a whole. The rows below
//! are therefore the ones a recorded `ListReports` body discloses for this class —
//! `report-7e9Lry5mRqaZefUf`, `report-7g5j2DTVeNXWx7St`, `report-8edLvaBFbvnQCR1L`,
//! `report-DqUA3nN9SgiaZDRm`,
//! `report-EoPCqoQjoEEMygkU` and
//! `report-G1t3WuRDBH148xiD` at one published version,
//! `report-0QjvdIs6Bsw4uPxb` and `report-AHwka8cgwSd8kbj5` at two and
//! `report-0c1IXmudeXuTlHJJ` at three — each under the
//! id AWS publishes it with.
//!
//! An id the corpus discloses names ONE published report, so the row that carries it is
//! the report the recording reports under it: a listing projects each entry from the row
//! its id names, which is why `report-0c1IXmudeXuTlHJJ` is seeded here, in the class the
//! recording reports it in, rather than beside the compliance programmes.
//!
//! What each member CARRIES is the published metadata of the document the row's id names,
//! never prose re-authored about the product: every row is TITLED the way AWS titles this
//! class — the kind of document, the template it is reported on, then the product evaluated
//! ("Accessibility Conformance Report (VPAT) - <product>", as the recorded catalog entry of
//! this class is titled) — and carries the published description of the template
//! ([`ACCESSIBILITY_DESCRIPTION`]) and the cycle the class is published on (the batch each
//! version names). A published title carries punctuation that
//! `ShortStringAttribute`'s `@pattern` — a constraint on what a REQUEST may send — does not
//! admit; a response reports the title as it is published, which is what the recorded
//! catalog entry of this class shows. That extends to the WHITESPACE of published text, in
//! a title and in a description alike: the
//! recorded entries of this class that separate the template from the product with U+00A0
//! NO-BREAK SPACE rather than an ASCII space also publish their description with U+00A0 on
//! either side of the template's name, so the rows carrying them store those characters
//! — text whose spacing has been normalised is text no publisher published. Which spacing a
//! row carries is content of the record, so it is stated PER MEMBER, on the row: the other
//! rows of the
//! class are published with the ASCII space in both members, so the class's shared text
//! ([`ACCESSIBILITY_DESCRIPTION`]) carries that and each row published with the no-break
//! spacing carries the no-break spelling ([`ACCESSIBILITY_DESCRIPTION_NO_BREAK`]). Each
//! `description` satisfies `LongStringAttribute`'s
//! `^[^<>]*$` within 1..=2048 characters.

use super::*;

/// The width a row states its published reporting period at; see
/// [`super::Report::period_fraction`].
use ::service_common::date_time_json::FractionalSeconds;

/// The series AWS publishes every accessibility-conformance report under, as the recorded
/// catalog entries for this class name it.
const ACCESSIBILITY_SERIES: &str = "ACR";

/// `AcceptanceType$PASSTHROUGH`: an accessibility-conformance report is published for
/// everyone, so no click-through acceptance of its term is required of a downloader. The
/// recorded entries of this class carry this value.
const ACCESSIBILITY_ACCEPTANCE: &str = "PASSTHROUGH";

/// The published description every report of this class carries.
///
/// ONE text for the whole class rather than one per product: the publisher's description is
/// written about the template, not about a product — it states what an ACR is, which
/// standards the VPAT references, and that it informs about "the relevant AWS product or
/// service" — so which product a row reports on is carried by its title, never by this
/// text. This is the description the corpus records for an entry of this class.
const ACCESSIBILITY_DESCRIPTION: &str =
    "This document is an Accessibility Conformance Report (ACR) based on the ITI VPAT® \
     and is intended to provide information on the accessibility of the relevant AWS \
     product or service. The VPAT references accessibility standards for information and \
     communications technology including: Section 508 (U.S.), EN 301 549 (EU), and \
     W3C/WAI WCAG.";

/// The same published description, as the entries that publish it with NO-BREAK SPACES
/// carry it: U+00A0 on either side of the template's name rather than the ASCII space
/// [`ACCESSIBILITY_DESCRIPTION`] carries there.
///
/// The two texts are the same sentence and differ only in those two code points, which is
/// exactly why both are stored: the spacing of a published string is the publisher's, so a
/// row reports the characters ITS entry is published with and nothing folds one spelling
/// onto the other. `LongStringAttribute`'s `@pattern ^[^<>]*$` excludes `<` and `>` and
/// nothing else, so U+00A0 is served as itself
/// (`smithy_query(query="shape",shape="LongStringAttribute")`).
const ACCESSIBILITY_DESCRIPTION_NO_BREAK: &str =
    "This document is an Accessibility Conformance Report (ACR) based on the\u{a0}ITI \
     VPAT®\u{a0}and is intended to provide information on the accessibility of the \
     relevant AWS product or service. The VPAT references accessibility standards for \
     information and communications technology including: Section 508 (U.S.), EN 301 549 \
     (EU), and W3C/WAI WCAG.";

/// One publication cycle of this class: when a batch of accessibility-conformance reports
/// is published, and the instant the versions it publishes are effective to.
///
/// The class is published in BATCHES — AWS evaluates its products and publishes the
/// conformance reports of a round together — so a version's window opens on the batch it
/// was published in and closes on the 1 January that follows it, which is the pair the
/// recorded catalog entries of this class carry: one of them opens on 1 November 2024 and
/// closes on 1 January 2025, and another opens on 1 October 2025 and closes on 1 January
/// 2026. A row publishing several versions carries the last that many batches, so the
/// version a catalog listing reports is the one of the newest batch that evaluated it.
struct Batch {
    /// When the batch was published, which opens the window its versions cover.
    published_at: u64,
    /// The 1 January the batch's versions are effective to.
    effective_to: u64,
}

/// The batch published in the fourth quarter of 2022.
const BATCH_2022: Batch = Batch {
    published_at: T2022NOV,
    effective_to: T2023JAN,
};
/// The batch published in the fourth quarter of 2023.
const BATCH_2023: Batch = Batch {
    published_at: T2023NOV,
    effective_to: T2024JAN,
};
/// The batch published at the START of December 2023 — the one the recorded entry of the
/// AWS Directory Service report is published in (`periodStart` `2023-12-01T00:00:00.000Z`),
/// a month after the November round, which is why a batch is read off the entry that names
/// it rather than assumed to be one month of the year.
const BATCH_2023DEC: Batch = Batch {
    published_at: T2023DEC,
    effective_to: T2024JAN,
};
/// The batch published in the fourth quarter of 2024 — the one the recorded entry of the
/// AWS Transfer Family report is published in.
const BATCH_2024: Batch = Batch {
    published_at: T2024NOV,
    effective_to: T2025JAN,
};
/// The batch published in the fourth quarter of 2025 — the one the recorded entry of the
/// Amazon Polly report is published in.
const BATCH_2025: Batch = Batch {
    published_at: T2025OCT,
    effective_to: T2026JAN,
};
/// The batch published in the third quarter of 2025 — the one the recorded entry of the
/// AWS Console Mobile Application report is published in (`periodStart`
/// `2025-07-01T00:00:00Z`), which is why the class's cycle is read as the batch a version
/// was published in rather than as one fixed month of the year.
const BATCH_2025JUL: Batch = Batch {
    published_at: T2025JUL,
    effective_to: T2026JAN,
};

/// One version of a report of this class: `version`, published in `batch`.
const fn published_in(version: i64, batch: Batch) -> SeedVersion {
    SeedVersion {
        version,
        period_start: batch.published_at,
        period_end: batch.effective_to,
        published_at: batch.published_at,
        // A version is the n-th document published for the report, so the sequence number
        // the optimistic-locking member reports is that version's own position.
        sequence_number: version,
    }
}

/// The accessibility-conformance reports the catalog publishes, one per evaluated product.
///
/// The rows differ along what the report surface generalises over: the product evaluated,
/// the number of published versions (one, two and three) and the publication batches those
/// versions were published in. Which batches a row carries is a property of that document —
/// AWS evaluates a product in the rounds it evaluates it in — and the ones the corpus
/// discloses are the AWS Transfer Family, Amazon SageMaker Neo and AWS Launch Wizard
/// reports' single versions, published in the fourth quarter of 2024, and the Amazon Polly
/// report's third, published in the fourth quarter of 2025.
///
/// One row per report whose published identity the recording discloses, and no row for a
/// product this emulator merely knows AWS evaluates: an entry under an id AWS did not
/// publish is a report the service does not serve.
///
/// A version's `published_at` opens the window it covers rather than closing it: an
/// accessibility conformance report states the conformance of a product AS EVALUATED, and
/// is published when that evaluation completes and then stands for the period that follows
/// — the same way [`super::SEED`]'s certificates carry the start of the cycle they were
/// issued for, and unlike an examination report, which is published once the period it
/// reports on has elapsed.
pub(super) const ACCESSIBILITY_SEED: &[SeedReport<'static>] = &[
    SeedReport {
        id: "report-0QjvdIs6Bsw4uPxb",
        // INFERRED, not transcribed: the recording reports this id in this class but discloses
        // no title for it, so the row is titled the way the class titles its reports over a
        // PRODUCT this catalog inferred — the recorded entry's own title is a value no reading
        // of the published record has shown, and a later one decides which product it names.
        name: "Accessibility Conformance Report (VPAT) - Amazon Connect",
        description: ACCESSIBILITY_DESCRIPTION,
        series: ACCESSIBILITY_SERIES,
        category: CERTIFICATIONS_CATEGORY,
        acceptance_type: ACCESSIBILITY_ACCEPTANCE,
        document_object: "Accessibility-Conformance-Report-Amazon-Connect.pdf",
        term_object: "Accessibility-Conformance-Report-Amazon-Connect-Term.txt",
        // INFERRED, not transcribed: the corpus discloses this id's entry but neither its
        // published title nor its period text, and a boundary of this row has been served at
        // both widths without matching, so the recorded period of this row is an instant this
        // catalog does not hold. Millisecond resolution is what the other rows published in
        // the same batch carry; a later reading of the published record decides it.
        period_fraction: FractionalSeconds::Milliseconds,
        versions: &[published_in(1, BATCH_2023), published_in(2, BATCH_2024)],
    },
    SeedReport {
        // The id the recorded `ListReports` body names this report under: the recording
        // reports it as the accessibility-conformance report of Amazon Polly at its third
        // published version, so that id names THIS row and the members a listing projects
        // under it are this row's.
        id: "report-0c1IXmudeXuTlHJJ",
        name: "Accessibility Conformance Report (VPAT) - Amazon Polly",
        description: ACCESSIBILITY_DESCRIPTION,
        series: ACCESSIBILITY_SERIES,
        category: CERTIFICATIONS_CATEGORY,
        acceptance_type: ACCESSIBILITY_ACCEPTANCE,
        document_object: "Accessibility-Conformance-Report-Amazon-Polly.pdf",
        term_object: "Accessibility-Conformance-Report-Amazon-Polly-Term.txt",
        // Published at SECOND resolution: the recorded entry for this id reports
        // `periodStart` as `2025-10-01T00:00:00Z`, with no fractional group, while the
        // rows below and above it carry one.
        period_fraction: FractionalSeconds::Canonical,
        versions: &[
            published_in(1, BATCH_2023),
            published_in(2, BATCH_2024),
            published_in(3, BATCH_2025),
        ],
    },
    SeedReport {
        // Id, title, series, category, acceptance type, published description, published
        // version count and reporting-period start TRANSCRIBED from the recorded catalog
        // entry keyed `arn:aws:artifact:us-east-1::report/report-7e9Lry5mRqaZefUf:1`, which
        // discloses this report's whole published identity: the title below, `series` ACR,
        // `category` "Certifications and Attestations", `acceptanceType` PASSTHROUGH, one
        // published version, the class's published description and `periodStart`
        // `2024-11-01T00:00:00.000Z` — the batch [`BATCH_2024`] publishes (quoted in
        // `issues/things-that-now-work/20261216T200920Z-artifact-listreports-catalog-diverges-absent-report-entries-and.md`).
        id: "report-7e9Lry5mRqaZefUf",
        name: "Accessibility Conformance Report (VPAT) - AWS Resource Explorer",
        description: ACCESSIBILITY_DESCRIPTION,
        series: ACCESSIBILITY_SERIES,
        category: CERTIFICATIONS_CATEGORY,
        acceptance_type: ACCESSIBILITY_ACCEPTANCE,
        document_object: "Accessibility-Conformance-Report-AWS-Resource-Explorer.pdf",
        term_object: "Accessibility-Conformance-Report-AWS-Resource-Explorer-Term.txt",
        // Published at MILLISECOND resolution, as the recorded entry for this id reports its
        // period start (`2024-11-01T00:00:00.000Z`) — the very instant another row of the
        // catalog reports with no fractional group.
        period_fraction: FractionalSeconds::Milliseconds,
        versions: &[published_in(1, BATCH_2024)],
    },
    SeedReport {
        id: "report-7g5j2DTVeNXWx7St",
        name: "Accessibility Conformance Report (VPAT) - AWS Transfer Family",
        description: ACCESSIBILITY_DESCRIPTION,
        series: ACCESSIBILITY_SERIES,
        category: CERTIFICATIONS_CATEGORY,
        acceptance_type: ACCESSIBILITY_ACCEPTANCE,
        document_object: "Accessibility-Conformance-Report-AWS-Transfer-Family.pdf",
        term_object: "Accessibility-Conformance-Report-AWS-Transfer-Family-Term.txt",
        // Published at MILLISECOND resolution: the recorded entry for this id reports
        // `periodStart` as `2024-11-01T00:00:00.000Z` — the same instant another row of
        // the catalog reports without any fractional group, which is why the width cannot
        // be read off the instant.
        period_fraction: FractionalSeconds::Milliseconds,
        versions: &[published_in(1, BATCH_2024)],
    },
    SeedReport {
        // Id, title, series, category, acceptance type, published description, published
        // version count and reporting-period start TRANSCRIBED from the recorded catalog
        // entry keyed `arn:aws:artifact:us-east-1::report/report-AHwka8cgwSd8kbj5:2`, which
        // discloses this report's whole published identity: the title below, `series` ACR,
        // `category` "Certifications and Attestations", `acceptanceType` PASSTHROUGH, a
        // SECOND published version and `periodStart` `2023-12-01T00:00:00.000Z` — the batch
        // [`BATCH_2023DEC`] publishes.
        id: "report-AHwka8cgwSd8kbj5",
        name: "Accessibility Conformance Report (VPAT) - AWS Directory Service",
        description: ACCESSIBILITY_DESCRIPTION,
        series: ACCESSIBILITY_SERIES,
        category: CERTIFICATIONS_CATEGORY,
        acceptance_type: ACCESSIBILITY_ACCEPTANCE,
        document_object: "Accessibility-Conformance-Report-AWS-Directory-Service.pdf",
        term_object: "Accessibility-Conformance-Report-AWS-Directory-Service-Term.txt",
        // Published at MILLISECOND resolution, as the recorded entry for this id reports its
        // period start (`2023-12-01T00:00:00.000Z`).
        period_fraction: FractionalSeconds::Milliseconds,
        // The recorded entry names the SECOND version, so [`BATCH_2023DEC`] publishes that
        // one. INFERRED for the first: the annual round a year before it ([`BATCH_2022`], the
        // fourth quarter of 2022), the cycle the rest of this class is published on — the
        // recording discloses no period for it, and a later reading of the published record
        // decides it.
        versions: &[published_in(1, BATCH_2022), published_in(2, BATCH_2023DEC)],
    },
    SeedReport {
        // Id, title, series, category, acceptance type, published version count and
        // reporting-period start TRANSCRIBED from the recorded catalog entry keyed
        // `arn:aws:artifact:us-east-1::report/report-DqUA3nN9SgiaZDRm:1`, which discloses this
        // report's whole published identity: the title below, `series` ACR, `category`
        // "Certifications and Attestations", `acceptanceType` PASSTHROUGH, `state` PUBLISHED,
        // `visibility` PUBLIC, one published version and `periodStart`
        // `2024-11-01T00:00:00.000Z` — the batch [`BATCH_2024`] publishes (quoted in
        // `issues/things-that-now-work/20261225T002412Z-artifact-listreports-the-report-catalog-it-serves-is.md`).
        id: "report-DqUA3nN9SgiaZDRm",
        name: "Accessibility Conformance Report (VPAT) - AWS Launch Wizard",
        // The class's shared published text: the recorded entry carries the description of
        // this class, clipped where it was quoted, so the row carries the sentence the class
        // publishes rather than a sentence written about this product. Which SPACING that
        // entry is published with is not disclosed, so it carries the class's ASCII-spaced
        // text and a later reading of the published record decides it
        // ([`ACCESSIBILITY_DESCRIPTION_NO_BREAK`] is what an entry published with the
        // no-break spacing carries).
        description: ACCESSIBILITY_DESCRIPTION,
        series: ACCESSIBILITY_SERIES,
        category: CERTIFICATIONS_CATEGORY,
        acceptance_type: ACCESSIBILITY_ACCEPTANCE,
        document_object: "Accessibility-Conformance-Report-AWS-Launch-Wizard.pdf",
        term_object: "Accessibility-Conformance-Report-AWS-Launch-Wizard-Term.txt",
        // Published at MILLISECOND resolution, as the recorded entry for this id reports its
        // period start (`2024-11-01T00:00:00.000Z`) — the very instant another row of the
        // catalog reports with no fractional group at all.
        period_fraction: FractionalSeconds::Milliseconds,
        versions: &[published_in(1, BATCH_2024)],
    },
    SeedReport {
        // Id, title, series, category, acceptance type and published reporting-period start
        // TRANSCRIBED from the recorded catalog entry keyed
        // `arn:aws:artifact:us-east-1::report/report-EoPCqoQjoEEMygkU:1`, which discloses
        // this report's whole published identity: the title below, `series` ACR, `category`
        // "Certifications and Attestations", `acceptanceType` PASSTHROUGH, one published
        // version, the class's published description and `periodStart`
        // `2024-11-01T00:00:00.000Z` — the batch [`BATCH_2024`] publishes.
        id: "report-EoPCqoQjoEEMygkU",
        name: "Accessibility Conformance Report (VPAT) - Amazon SageMaker Neo",
        description: ACCESSIBILITY_DESCRIPTION,
        series: ACCESSIBILITY_SERIES,
        category: CERTIFICATIONS_CATEGORY,
        acceptance_type: ACCESSIBILITY_ACCEPTANCE,
        document_object: "Accessibility-Conformance-Report-Amazon-SageMaker-Neo.pdf",
        term_object: "Accessibility-Conformance-Report-Amazon-SageMaker-Neo-Term.txt",
        // Published at MILLISECOND resolution, as the recorded entry for this id reports its
        // period start (`2024-11-01T00:00:00.000Z`) — the very instant another row of the
        // catalog reports without a fractional group.
        period_fraction: FractionalSeconds::Milliseconds,
        versions: &[published_in(1, BATCH_2024)],
    },
    SeedReport {
        // Id, title, series, published description and reporting-period start TRANSCRIBED
        // from the recorded catalog entry keyed
        // `arn:aws:artifact:us-east-1::report/report-8edLvaBFbvnQCR1L:1`: the title below,
        // `series` ACR, the class's published description, one published version and
        // `periodStart` `2025-07-01T00:00:00Z` — the batch [`BATCH_2025JUL`] publishes. Its
        // `category` and `acceptanceType` are the ones a replay of that entry reports no
        // divergence on, which is the record agreeing with the values below.
        id: "report-8edLvaBFbvnQCR1L",
        // The published title, character for character: as for the row below it, the
        // separator between the template and the product evaluated is U+00A0 NO-BREAK SPACE
        // where this entry is published, not the ASCII space the rows above carry.
        name: "Accessibility Conformance Report (VPAT) -\u{a0}AWS Batch",
        // The published description of this entry, character for character: it carries
        // U+00A0 NO-BREAK SPACE on either side of the template's name, the way this entry's
        // title carries one before the product evaluated. The quotation of this entry's
        // recorded description spells both of those separators as U+00A0, so the row carries
        // the no-break spelling rather than the class's ASCII-spaced one — the spacing of a
        // published string belongs to the ENTRY, and the rows above publish the same
        // sentence with the ASCII space there.
        description: ACCESSIBILITY_DESCRIPTION_NO_BREAK,
        series: ACCESSIBILITY_SERIES,
        category: CERTIFICATIONS_CATEGORY,
        acceptance_type: ACCESSIBILITY_ACCEPTANCE,
        document_object: "Accessibility-Conformance-Report-AWS-Batch.pdf",
        term_object: "Accessibility-Conformance-Report-AWS-Batch-Term.txt",
        // Published at SECOND resolution: the recorded entry for this id reports
        // `periodStart` as `2025-07-01T00:00:00Z`, with no fractional group.
        period_fraction: FractionalSeconds::Canonical,
        versions: &[published_in(1, BATCH_2025JUL)],
    },
    SeedReport {
        // Id, title, acceptance type, state, visibility and reporting-period start
        // TRANSCRIBED from the recorded catalog entry keyed
        // `arn:aws:artifact:us-east-1::report/report-G1t3WuRDBH148xiD:1`: one published
        // version, `acceptanceType` PASSTHROUGH and `periodStart` `2025-07-01T00:00:00Z` —
        // the batch [`BATCH_2025JUL`] publishes.
        id: "report-G1t3WuRDBH148xiD",
        // The published title, character for character: the separator between the template
        // and the product evaluated is U+00A0 NO-BREAK SPACE where this entry is published,
        // not the ASCII space the rows above carry. A published title is reported as
        // published, so the character is stored as published — collapsing it to a space
        // would serve a title the publisher did not publish.
        name: "Accessibility Conformance Report (VPAT) -\u{a0}AWS Console Mobile \
               Application (ACMA) for Android",
        // The published description of this entry, character for character: it carries
        // U+00A0 NO-BREAK SPACE on either side of the template's name, the way this entry's
        // title carries one before the product evaluated, where the other rows of the class
        // publish the ASCII space. Serving the folded spelling would be text the publisher
        // did not publish.
        description: ACCESSIBILITY_DESCRIPTION_NO_BREAK,
        series: ACCESSIBILITY_SERIES,
        category: CERTIFICATIONS_CATEGORY,
        acceptance_type: ACCESSIBILITY_ACCEPTANCE,
        document_object: "Accessibility-Conformance-Report-AWS-Console-Mobile-Application-Android.pdf",
        term_object: "Accessibility-Conformance-Report-AWS-Console-Mobile-Application-Android-Term.txt",
        // Published at SECOND resolution: the recorded entry for this id reports
        // `periodStart` as `2025-07-01T00:00:00Z`, with no fractional group.
        period_fraction: FractionalSeconds::Canonical,
        versions: &[published_in(1, BATCH_2025JUL)],
    },
];
