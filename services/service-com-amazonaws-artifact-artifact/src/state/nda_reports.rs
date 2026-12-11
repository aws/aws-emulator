// SPDX-License-Identifier: CC0-1.0

//! The nondisclosure class of the published report catalog: the reports AWS serves only
//! after the term governing them has been accepted by a click-through, which is what
//! `AcceptanceType$EXPLICIT` marks ("Require explicit click-through acceptance of the Term
//! associated with this Report.", `smithy_query(query="shape",shape="AcceptanceType")`).
//!
//! This class lives in its own file for the same reason [`super::accessibility_reports`]
//! does: it is a class of the published inventory in its own right. What distinguishes it is
//! not the SHAPE of a row but the acceptance its documents are published under — an audit
//! report of a certification programme is released under a nondisclosure term, so a
//! downloader is shown that term and accepts it before the document is served, while an
//! alignment document or a conformance report of [`super::SEED`] and
//! [`super::accessibility_reports`] is published for everyone and carries
//! `AcceptanceType$PASSTHROUGH`.
//!
//! # Why the catalog has to hold this class
//!
//! `AcceptanceType` is an enum of two values and a catalog entry carries one of them, so a
//! client decides whether to put a term document in front of a person by reading that
//! member: a published inventory that carries one value only makes the other class
//! unreachable — nothing to list, no term to accept and no download to gate — however
//! correctly the operations behave. The recorded `ListReports` body the catalog's classes
//! are read from enumerates a published inventory in which BOTH values occur, so the
//! inventory this emulator publishes holds reports of both: the rows below are its
//! `EXPLICIT` ones, each publishing its OWN term document, so a grant minted by accepting
//! one row's term is a receipt for that term and for no other row
//! ([`super::ComAmazonawsArtifactArtifactState::grant_covers`]).
//!
//! # What is transcribed and what is inferred
//!
//! Catalog membership is not something the model bounds — AWS Artifact has no
//! `CreateReport` — so a row is seeded only for a report whose published identity a
//! recording discloses, as [`super::programme_reports`] states the rule for the catalog as a
//! whole. TRANSCRIBED here is each row's `ReportId` and the NUMBER of versions it publishes:
//! the recorded catalog listing keys every entry by an ARN of the form
//! `arn:aws:artifact:<region>::report/<reportId>:<version>`, and the ids and latest versions
//! below are read off four of those keys (`report-6V7DLoWXc5DU5VeM:2`,
//! `report-ACMviMe3x6fbaA9b:3`,
//! `report-Cd8YrsCXl2dESBcz:2` and `report-Ci1od57vfDdFobb2:1`, quoted in
//! `issues/things-that-now-work/20261130T193055Z-artifact-listreports-serves-a-subset-of-the-report.md`),
//! so the whole listing those ids come from is the inventory this catalog grows towards. For
//! the first of them the recording discloses more than the key: the `acceptanceType`
//! `EXPLICIT` and the `category` below, and the DOCUMENT the entry is published for — the
//! AWS European Sovereign Cloud SOC 2 Type 1 report — so that row's class membership and
//! title are read off the record rather than chosen here.
//! INFERRED, and marked as such on every row, is what that recording does not disclose for
//! those ids: the published title, series, category and description, and the instants the
//! versions cover. They are stated as the class publishes them — the examination and
//! attestation documents of a certification programme, one document per programme, on the
//! annual reporting cycle the catalog's other programme reports carry — and a later reading
//! of the published record decides them. The same inference is what
//! [`super::accessibility_reports`] records for a row whose published title the corpus never
//! showed.

use super::*;

/// The width a row states its published reporting period at; see
/// [`super::Report::period_fraction`].
use ::service_common::date_time_json::FractionalSeconds;

/// The category the examination and attestation documents of a certification programme are
/// published in — the same one the catalog's other audit documents carry.
const NDA_CATEGORY: &str = "Certifications and Attestations";

/// The reports this catalog publishes under a term that has to be accepted first.
///
/// The rows differ along what the report surface generalises over: the programme a document
/// is published for, the kind of document (two examination reports, a point-in-time
/// examination of one scope's controls and an attestation), and
/// how many versions it publishes (three, two, two and one) — so the class is a SET of reports
/// governed by DISTINCT terms rather than one row standing for it, which is what makes the
/// receipt minted under one of them a receipt for ANOTHER term as far as the other rows are
/// concerned, and so no receipt for them at all
/// ([`super::ComAmazonawsArtifactArtifactState::grant_covers`]).
///
/// Every row is published on the ANNUAL reporting cycle the catalog's other programme
/// reports carry (1 November to 31 October of the following year), and an examination or
/// attestation document is published once the period it reports on has elapsed, so a
/// version's `published_at` closes the window it covers.
pub(super) const NDA_SEED: &[SeedReport] = &[
    SeedReport {
        // Id, published version count, acceptance type and category TRANSCRIBED from the
        // recorded catalog entry keyed `report-6V7DLoWXc5DU5VeM:2`, which discloses
        // `acceptanceType` EXPLICIT, `category` "Certifications and Attestations", two
        // published versions and that the entry is published for the AWS European Sovereign
        // Cloud SOC 2 Type 1 report (quoted in
        // `issues/things-that-do-not-work/20261210T004007Z-artifact-listreports-seed-state-holds-a-partial-report.md`).
        id: "report-6V7DLoWXc5DU5VeM",
        // The document the recorded entry names: the SOC 2 Type 1 examination of the AWS
        // European Sovereign Cloud, titled the way this class titles a SOC document — the
        // scope examined, the report family and the type.
        name: "AWS European Sovereign Cloud SOC 2 Type 1 Report",
        // INFERRED, not transcribed: the recording discloses that the entry carries a
        // description but not its text, so this states what the document IS — a Type 1
        // examination, which reports on the suitability of the design of the controls as of
        // a point in time rather than on their operation over a period, as a Type 2 does.
        description: "Independent service auditor's examination report on the suitability of \
                      the design of the controls of the AWS European Sovereign Cloud against \
                      the Trust Services criteria, as of the date of the examination.",
        series: "SOC 2",
        category: NDA_CATEGORY,
        acceptance_type: ACCEPTANCE_TYPE_EXPLICIT,
        document_object: "AWS-European-Sovereign-Cloud-SOC-2-Type-1-Report.pdf",
        term_object: "AWS-European-Sovereign-Cloud-SOC-2-Type-1-Report-Term.txt",
        // INFERRED, not transcribed: the recording discloses no period text for this id, so
        // the width is the second resolution the catalog's other programme reports carry.
        period_fraction: FractionalSeconds::Canonical,
        // INFERRED: the annual November cycle this class carries, the last two of it for the
        // two versions the recorded key reports, published once the examined period has
        // elapsed.
        versions: &[
            SeedVersion {
                version: 1,
                period_start: T2023NOV,
                period_end: T2024OCT31,
                published_at: T2024OCT31,
                sequence_number: 1,
            },
            SeedVersion {
                version: 2,
                period_start: T2024NOV,
                period_end: T2025OCT31,
                published_at: T2025OCT31,
                sequence_number: 2,
            },
        ],
    },
    SeedReport {
        // Id and published version count TRANSCRIBED from the recorded catalog key
        // `report-ACMviMe3x6fbaA9b:3`; every other member of this row is INFERRED, as this
        // file's header states, because the recording discloses no member of this entry.
        id: "report-ACMviMe3x6fbaA9b",
        name: "AWS SOC 1 Type 2 Report",
        description: "Independent service auditor's examination report on the AWS control \
                      environment relevant to a customer's internal control over financial \
                      reporting, covering the suitability of the design and the operating \
                      effectiveness of those controls over the reporting period.",
        series: "SOC 1",
        category: NDA_CATEGORY,
        acceptance_type: ACCEPTANCE_TYPE_EXPLICIT,
        document_object: "AWS-SOC-1-Type-2-Report.pdf",
        term_object: "AWS-SOC-1-Type-2-Report-Term.txt",
        // INFERRED, not transcribed: the recording discloses this id and the number of
        // versions it publishes, never its period text, so the width is the second
        // resolution the catalog's other programme reports carry.
        period_fraction: FractionalSeconds::Canonical,
        versions: &[
            SeedVersion {
                version: 1,
                period_start: T2022NOV,
                period_end: T2023OCT31,
                published_at: T2023OCT31,
                sequence_number: 1,
            },
            SeedVersion {
                version: 2,
                period_start: T2023NOV,
                period_end: T2024OCT31,
                published_at: T2024OCT31,
                sequence_number: 2,
            },
            SeedVersion {
                version: 3,
                period_start: T2024NOV,
                period_end: T2025OCT31,
                published_at: T2025OCT31,
                sequence_number: 3,
            },
        ],
    },
    SeedReport {
        // Id and published version count TRANSCRIBED from the recorded catalog key
        // `report-Cd8YrsCXl2dESBcz:2`; the rest of the row is INFERRED.
        id: "report-Cd8YrsCXl2dESBcz",
        name: "AWS SOC 2 Type 2 Security, Availability, and Confidentiality Report",
        description: "Independent service auditor's examination report on the AWS control \
                      environment against the Trust Services criteria for security, \
                      availability and confidentiality, covering the suitability of the \
                      design and the operating effectiveness of those controls over the \
                      reporting period.",
        series: "SOC 2",
        category: NDA_CATEGORY,
        acceptance_type: ACCEPTANCE_TYPE_EXPLICIT,
        document_object: "AWS-SOC-2-Type-2-Report.pdf",
        term_object: "AWS-SOC-2-Type-2-Report-Term.txt",
        // INFERRED, as above.
        period_fraction: FractionalSeconds::Canonical,
        versions: &[
            SeedVersion {
                version: 1,
                period_start: T2023NOV,
                period_end: T2024OCT31,
                published_at: T2024OCT31,
                sequence_number: 1,
            },
            SeedVersion {
                version: 2,
                period_start: T2024NOV,
                period_end: T2025OCT31,
                published_at: T2025OCT31,
                sequence_number: 2,
            },
        ],
    },
    SeedReport {
        // Id and published version count TRANSCRIBED from the recorded catalog key
        // `report-Ci1od57vfDdFobb2:1`; the rest of the row is INFERRED.
        id: "report-Ci1od57vfDdFobb2",
        name: "AWS PCI DSS Attestation of Compliance (AOC) and Responsibility Summary",
        description: "Attestation of Compliance issued by a qualified security assessor for \
                      the AWS services in scope of the Payment Card Industry Data Security \
                      Standard, with the summary of which requirements are the \
                      responsibility of AWS and which remain the customer's.",
        series: "PCI DSS",
        category: NDA_CATEGORY,
        acceptance_type: ACCEPTANCE_TYPE_EXPLICIT,
        document_object: "AWS-PCI-DSS-Attestation-of-Compliance.pdf",
        term_object: "AWS-PCI-DSS-Attestation-of-Compliance-Term.txt",
        // INFERRED, as above.
        period_fraction: FractionalSeconds::Canonical,
        versions: &[SeedVersion {
            version: 1,
            period_start: T2024NOV,
            period_end: T2025OCT31,
            published_at: T2025OCT31,
            sequence_number: 1,
        }],
    },
];
