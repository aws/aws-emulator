// SPDX-License-Identifier: CC0-1.0

//! What a catalog row's `description` CARRIES, end to end over HTTP.
//!
//! RULE D — a report's `description` is the PUBLISHED description of the document: the
//! prose its publisher writes about it. So it is the document's own description rather
//! than a label naming it (a complete sentence about the document, never a restatement of
//! the row's `name`), it is as long as the publisher wrote it — one sentence for one
//! document and a paragraph for another, which is why nothing here bounds it below — it
//! satisfies the constraints the member's target declares, and every operation that
//! projects it — `ListReports`, `ListReportVersions` and `GetReportMetadata` at every
//! published version — reports that same one text, read from the one stored record.
//!
//! A description belongs to the DOCUMENT, so two documents of different publication
//! classes never share one. Within one class they can: the accessibility-conformance class
//! publishes one description about the template it reports on ("the relevant AWS product or
//! service"), which every report of the class carries — the recorded catalog entry of that
//! class is what shows it — while the product each one reports on is carried by its title.
//! Some entries of that class publish that same sentence with U+00A0 NO-BREAK SPACE on
//! either side of the template's name, as their recorded entries show, so the text a row
//! carries is the one ITS entry is published with, character for character.
//!
//! The rows below span the whole catalog, which differs along what the rule generalises
//! over: the report series it publishes, two categories, both `AcceptanceType` values,
//! reports publishing one, two, three, seven and ten versions, and a published description that
//! is one sentence as well as ones that run to a paragraph. The texts the corpus records
//! are quoted from it — `report-073F0fUCdVVNKJrF`'s in
//! `issues/things-that-now-work/20261029T192742Z-artifact-read-plane-serves-an-incomplete-report-catalog.md`,
//! the accessibility class's and `report-5eevElBv6MyRmQsD`'s in the `ListReports` issue
//! that reported them — and the rest are the catalog's own, which this suite spells out
//! independently of `src/state.rs` so a row reseeded with a label fails here rather than
//! redefining what the suite asserts.

use serde_json::Value;

use crate::harness::{emulator, get_report_metadata, list_report_versions, list_reports, CATALOG};

/// `LongStringAttribute`'s published maximum, which `ReportSummary$description` and
/// `ReportDetail$description` both target: `@length(min: 1, max: 2048)`, `@pattern
/// ^[^<>]*$` (`smithy_query(query="shape",shape="LongStringAttribute")`).
const DESCRIPTION_MAX: usize = 2048;

/// The published description of every report of the accessibility-conformance class, as
/// the corpus records it for an entry of that class: one text about the template, which
/// every report of the class carries.
const ACCESSIBILITY_DESCRIPTION: &str =
    "This document is an Accessibility Conformance Report (ACR) based on the ITI VPAT® \
     and is intended to provide information on the accessibility of the relevant AWS \
     product or service. The VPAT references accessibility standards for information and \
     communications technology including: Section 508 (U.S.), EN 301 549 (EU), and \
     W3C/WAI WCAG.";

/// The same sentence as the entries that publish it with NO-BREAK SPACES carry it: U+00A0
/// on either side of the template's name, as the recorded entries keyed
/// `…/report/report-G1t3WuRDBH148xiD:1` and `…/report/report-8edLvaBFbvnQCR1L:1` publish
/// their description (`published_text_encoding.rs` pins the code points of both spellings).
const ACCESSIBILITY_DESCRIPTION_NO_BREAK: &str =
    "This document is an Accessibility Conformance Report (ACR) based on the\u{a0}ITI \
     VPAT®\u{a0}and is intended to provide information on the accessibility of the \
     relevant AWS product or service. The VPAT references accessibility standards for \
     information and communications technology including: Section 508 (U.S.), EN 301 549 \
     (EU), and W3C/WAI WCAG.";

/// The text every row of the class the recording KEYS without disclosing a published member
/// of carries: it says that the report is published under the id the entry names and that
/// the publisher's own text for the document is not reproduced. One text for that class, the
/// way the accessibility-conformance class publishes one text about its template, which is
/// why the rows below share it; `src/state/keyed_reports.rs` states it for the class.
const KEYED_DESCRIPTION: &str =
    "This report is published in the AWS Artifact catalog under the report id this entry \
     names, at the versions the catalog holds for it. The title and the description AWS \
     publishes for the document itself are not reproduced here: the published record this \
     catalog reads its inventory from names the report and the versions it publishes \
     without disclosing that text.";

/// The published description of every report in the catalog, keyed by its `ReportId`.
///
/// Source for `report-073F0fUCdVVNKJrF` and `report-5eevElBv6MyRmQsD`: the recorded
/// `ListReports` body for those reports, as the issues named in this file's header quote
/// it. The accessibility-conformance rows carry that class's one published description,
/// also recorded. Every row of the catalog is a report a recording of a live `ListReports`
/// KEYS (see `programme_reports`, `accessibility_reports`, `nda_reports` and `keyed_reports`
/// in `src/state.rs`); for `report-ACMviMe3x6fbaA9b`, `report-Cd8YrsCXl2dESBcz` and
/// `report-Ci1od57vfDdFobb2` the
/// recording discloses the id, the version count, the category and the acceptance class
/// only, so their description is the one the catalog states for the document that id names,
/// and for the keys it discloses nothing else about at all the description is the one text
/// their class states ([`KEYED_DESCRIPTION`]).
const PUBLISHED: &[(&str, &str)] = &[
    (
        "report-073F0fUCdVVNKJrF",
        "The AWS Outposts Information Security FAQ document is designed to help customer \
         teams responsible for information security evaluate the service against their \
         organizational requirements. The document is aligned to common questions relating \
         to people, process, and technology that this audience often ask. This document is \
         reviewed and updated regularly with the latest information.",
    ),
    (
        "report-0QjvdIs6Bsw4uPxb",
        ACCESSIBILITY_DESCRIPTION,
    ),
    (
        "report-0c1IXmudeXuTlHJJ",
        ACCESSIBILITY_DESCRIPTION,
    ),
    (
        "report-5eevElBv6MyRmQsD",
        "Independent compliance assessment against the United Arab Emirates (UAE) \
         Information Assurance Regulation (IAR).",
    ),
    (
        // The recording discloses the document this id is published for (the AWS European
        // Sovereign Cloud SOC 2 Type 1 report) but no description text, so this is the text
        // the catalog states for that document.
        "report-6V7DLoWXc5DU5VeM",
        "Independent service auditor's examination report on the suitability of the design \
         of the controls of the AWS European Sovereign Cloud against the Trust Services \
         criteria, as of the date of the examination.",
    ),
    (
        // TRANSCRIBED from the recorded catalog entry for this id, which discloses the
        // description AWS publishes the document under.
        "report-6tWXUYrEgWzLlxAR",
        "This certification, issued by an independent third-party auditor, validates that \
         AWS complies with the ANS HDS standard. The standard provides technical and \
         governance measures to secure and protect personal health data.",
    ),
    (
        "report-7g5j2DTVeNXWx7St",
        ACCESSIBILITY_DESCRIPTION,
    ),
    (
        "report-7e9Lry5mRqaZefUf",
        ACCESSIBILITY_DESCRIPTION,
    ),
    (
        // TRANSCRIBED from the recorded catalog entry keyed
        // `…/report/report-8edLvaBFbvnQCR1L:1`, which names this report as an Accessibility
        // Conformance Report of this class, titled for the product it reports on, and
        // discloses the period its one published version covers. The description quoted for
        // that entry carries U+00A0 NO-BREAK SPACE on either side of the template's name, the
        // way its title carries one before the product evaluated, so this row carries the
        // no-break spelling rather than the class's ASCII-spaced text.
        "report-8edLvaBFbvnQCR1L",
        ACCESSIBILITY_DESCRIPTION_NO_BREAK,
    ),
    (
        "report-G1t3WuRDBH148xiD",
        ACCESSIBILITY_DESCRIPTION_NO_BREAK,
    ),
    (
        "report-EoPCqoQjoEEMygkU",
        ACCESSIBILITY_DESCRIPTION,
    ),
    (
        "report-AHwka8cgwSd8kbj5",
        ACCESSIBILITY_DESCRIPTION,
    ),
    (
        // The recorded entry keyed `…/report/report-DqUA3nN9SgiaZDRm:1` carries this class's
        // published description; the quotation of it is clipped, so the row carries the
        // class's ASCII-spaced text rather than the no-break spelling one other entry of the
        // class is published with.
        "report-DqUA3nN9SgiaZDRm",
        ACCESSIBILITY_DESCRIPTION,
    ),
    (
        // TRANSCRIBED from the recorded catalog entry keyed
        // `…/report/report-CBwlYI1PGW4jKnah:2`, which discloses the description AWS publishes
        // this certificate letter under: a letter published WITH ITS SCOPE carries that scope
        // statement as its description — which management system, of which part of the
        // business, the certification is limited to.
        "report-CBwlYI1PGW4jKnah",
        "The scope of the ISO/IEC 20000-1:2018 certification is limited to the IT Service \
         Management System (ITSMS) of AWS India DC Operations that supports the delivery of \
         Security Operations Center (SOC) and Network Operation Center (NOC) managed services.",
    ),
    (
        "report-ACMviMe3x6fbaA9b",
        "Independent service auditor's examination report on the AWS control environment \
         relevant to a customer's internal control over financial reporting, covering the \
         suitability of the design and the operating effectiveness of those controls over \
         the reporting period.",
    ),
    (
        "report-Cd8YrsCXl2dESBcz",
        "Independent service auditor's examination report on the AWS control environment \
         against the Trust Services criteria for security, availability and \
         confidentiality, covering the suitability of the design and the operating \
         effectiveness of those controls over the reporting period.",
    ),
    (
        "report-Ci1od57vfDdFobb2",
        "Attestation of Compliance issued by a qualified security assessor for the AWS \
         services in scope of the Payment Card Industry Data Security Standard, with the \
         summary of which requirements are the responsibility of AWS and which remain the \
         customer's.",
    ),
    (
        // TRANSCRIBED from the recorded catalog entry for this id, which discloses the
        // description AWS publishes the document under — its typographic punctuation
        // (U+2019, U+201C/U+201D) included.
        "report-CKWRe4CwVxUEA8yg",
        "This document provides information to financial institutions that are located in \
         Italy and seek to use AWS services. It provides various considerations related to \
         the European Banking Authority\u{2019}s (EBA) Guidelines on outsourcing \
         arrangements and the national discretion for its application to the Italian market \
         according to Circular No. 285 issued by the Bank of Italy on December 17th, 2013 \
         (\u{201C}Circular 285\u{201D}), as amended from time to time.",
    ),
    (
        // TRANSCRIBED from the recorded catalog entry keyed
        // `…/report/report-AgbrChD2I7XfDGTs:7`, which discloses the description AWS publishes
        // this certificate under — the repeated article included, because a published
        // description is reported as published.
        "report-AgbrChD2I7XfDGTs",
        "This certification, issued by an independent third-party auditor, demonstrates that \
         AWS meets the the ISO 42001 standard for the Artificial intelligence Management \
         system.",
    ),
    // The keys the recorded listing names while disclosing no published member of them: each
    // carries the one text its class states (see this file's `KEYED_DESCRIPTION`).
    ("report-0nXRsThNM4eHtuyn", KEYED_DESCRIPTION),
    ("report-0rFcyFMKMKeV4r7E", KEYED_DESCRIPTION),
    ("report-0tuV14iFC4pwSHN8", KEYED_DESCRIPTION),
    ("report-1KaYpOBS1YqdkgLq", KEYED_DESCRIPTION),
    ("report-1eeKakKqkqNogdxu", KEYED_DESCRIPTION),
    ("report-1gzd64WKTKBTmkWL", KEYED_DESCRIPTION),
    ("report-24ZPZtKtq4lXM7xK", KEYED_DESCRIPTION),
    ("report-2CT7khLdHVukyFrr", KEYED_DESCRIPTION),
    ("report-2eb6Lw3okRxAr46L", KEYED_DESCRIPTION),
    ("report-2qxiJVQcB8Y6i4h4", KEYED_DESCRIPTION),
    ("report-2yywphQJLJKFJbqK", KEYED_DESCRIPTION),
    ("report-3CyU4KfcUSoTTugQ", KEYED_DESCRIPTION),
    ("report-3GPLgTvoK6hNNlCM", KEYED_DESCRIPTION),
    ("report-3LgCBR1UcBMJrgZQ", KEYED_DESCRIPTION),
    ("report-3WVRBLePOhJq9Ps2", KEYED_DESCRIPTION),
    ("report-3aNG2JkvUOoRMJke", KEYED_DESCRIPTION),
    ("report-3eT3e9E7lskzdfzg", KEYED_DESCRIPTION),
    ("report-3uXXAP052cP70xWZ", KEYED_DESCRIPTION),
    ("report-3vlDroh1ZfDCy54Z", KEYED_DESCRIPTION),
    ("report-44fCKoiTqg5ukTmG", KEYED_DESCRIPTION),
    ("report-4EOEHbrWabh3GXCc", KEYED_DESCRIPTION),
    ("report-4PqLatIiw2rzPQ4r", KEYED_DESCRIPTION),
    ("report-4Ti2BohPRQ2orMGi", KEYED_DESCRIPTION),
    ("report-4ZWXj1ySRufvzpvZ", KEYED_DESCRIPTION),
    ("report-4bczfzeG1YlRAWWh", KEYED_DESCRIPTION),
    ("report-4lTPw8JiQNeAMNr6", KEYED_DESCRIPTION),
    ("report-4q124TUw3Unqqumi", KEYED_DESCRIPTION),
    ("report-4y9GefzXYQ9Akd9A", KEYED_DESCRIPTION),
    ("report-4yhjoely7xZEVoSJ", KEYED_DESCRIPTION),
    ("report-5WYmKFxO0e7UFeZf", KEYED_DESCRIPTION),
    ("report-6TPJASCatHU5f4Ee", KEYED_DESCRIPTION),
    ("report-6VGZEmNyEh5RtVkI", KEYED_DESCRIPTION),
    ("report-6an5Mwl7c0aIcuMW", KEYED_DESCRIPTION),
    ("report-6kppaB7Xqr53biLL", KEYED_DESCRIPTION),
    ("report-6lQxFXmgheGrxTyS", KEYED_DESCRIPTION),
    ("report-6xdplykjRJbHIgym", KEYED_DESCRIPTION),
    ("report-7CKH3Ut6fUqGOa5b", KEYED_DESCRIPTION),
    ("report-7FWSUONRBMsiJt4d", KEYED_DESCRIPTION),
    ("report-7Hqlu31FYzy6WpME", KEYED_DESCRIPTION),
    ("report-7uLZ2776Z6xQ7MH5", KEYED_DESCRIPTION),
    ("report-83oLlIW0DJFUJI5W", KEYED_DESCRIPTION),
    ("report-89hNnK79CoCrDfPj", KEYED_DESCRIPTION),
    ("report-8LtTmJefCJN9jTPx", KEYED_DESCRIPTION),
    ("report-8UIPaR1wmWheUaKS", KEYED_DESCRIPTION),
    ("report-8j2BiWbiRgJ8ko8V", KEYED_DESCRIPTION),
    ("report-8tMAlk91hsGoE95s", KEYED_DESCRIPTION),
    ("report-9QgRYt2G9bMBZoCM", KEYED_DESCRIPTION),
    ("report-9RNhIQWolrSBhJxz", KEYED_DESCRIPTION),
    ("report-9ohI1VfLJP8UQQAt", KEYED_DESCRIPTION),
    ("report-9rOuhxSq0oC1FJho", KEYED_DESCRIPTION),
    ("report-A3jx4mv7vqyL3ocP", KEYED_DESCRIPTION),
    ("report-AJT6BTPRtqzJZcI8", KEYED_DESCRIPTION),
    ("report-B4mFXVKnwRbIzvqy", KEYED_DESCRIPTION),
    ("report-BVAV6AAjv9T7d4ab", KEYED_DESCRIPTION),
    ("report-BX6Qx9htxRicefQJ", KEYED_DESCRIPTION),
    ("report-BunjwWEmIz0uBKZG", KEYED_DESCRIPTION),
    ("report-CEVi8nHE9HNRoa7i", KEYED_DESCRIPTION),
    ("report-CZRF1twa94yeXLbu", KEYED_DESCRIPTION),
    ("report-ClfCtG1RHbGJOXYi", KEYED_DESCRIPTION),
    ("report-CpMpZKkg0hZvBho8", KEYED_DESCRIPTION),
    ("report-Cz5P9ecUeFN9nshB", KEYED_DESCRIPTION),
    ("report-DD1SyYGWGoJxCIQv", KEYED_DESCRIPTION),
    ("report-DG7RK1e6cHgUh0Ss", KEYED_DESCRIPTION),
    ("report-DHoJ12xBoTEJ8UAv", KEYED_DESCRIPTION),
    ("report-Dp6XRFDdEkdWzThH", KEYED_DESCRIPTION),
    ("report-DqSUP2IRJj2cKe6w", KEYED_DESCRIPTION),
    ("report-DqaUidbAUEASpTan", KEYED_DESCRIPTION),
    ("report-EBdwoTy2hKP5yBsL", KEYED_DESCRIPTION),
    ("report-EDeEjVGX4MLA2dAZ", KEYED_DESCRIPTION),
    ("report-EF7AoY17ksDEe5Ig", KEYED_DESCRIPTION),
    ("report-EYlrJkQrqRbZFHs9", KEYED_DESCRIPTION),
    ("report-EbeSHrwSFD35VSPj", KEYED_DESCRIPTION),
    ("report-EbkRyg8ZrFKqELAE", KEYED_DESCRIPTION),
    ("report-Ee4EtE8iql0L2lvY", KEYED_DESCRIPTION),
    ("report-Ej5ZeunrMGbkLr44", KEYED_DESCRIPTION),
    ("report-Ek8gUzpBx0XsvGXi", KEYED_DESCRIPTION),
    ("report-EqmQhOuWvrxgehaj", KEYED_DESCRIPTION),
    ("report-F4SvcHaoI6BDjNk7", KEYED_DESCRIPTION),
    ("report-F8MUiGlrespwdMAP", KEYED_DESCRIPTION),
    ("report-FafQSyPAGQGN01IS", KEYED_DESCRIPTION),
    ("report-GPgCvOpdYAXj0Dhs", KEYED_DESCRIPTION),
    ("report-GUjPwj5aoYBp5bmz", KEYED_DESCRIPTION),
    ("report-H54AWYvvCyD2eg3u", KEYED_DESCRIPTION),
    ("report-H7LJssDJFhd4CyDX", KEYED_DESCRIPTION),
    ("report-HDnyY89Xu5CWmbG1", KEYED_DESCRIPTION),
    ("report-HGvDhm69Sixsb6i5", KEYED_DESCRIPTION),
    ("report-HIIDfXs8KNQp29dd", KEYED_DESCRIPTION),
    ("report-HQCgRQx66KQ5cWZP", KEYED_DESCRIPTION),
    ("report-HWd27Vwo1kAuzBe9", KEYED_DESCRIPTION),
    ("report-HZw1r3Ecaki6VSJ3", KEYED_DESCRIPTION),
    ("report-HbTPKmdoXsXJHDub", KEYED_DESCRIPTION),
    ("report-IIj9QiLe6GaK4wVM", KEYED_DESCRIPTION),
    ("report-J5ppzAs19et6dOR0", KEYED_DESCRIPTION),
    ("report-JIE5Y57zGd662kkX", KEYED_DESCRIPTION),
    ("report-JTBYALnB4EUTTl3l", KEYED_DESCRIPTION),
    ("report-JUiEHe1YLyokvmOT", KEYED_DESCRIPTION),
    ("report-K2mlT6jJvst0H25i", KEYED_DESCRIPTION),
    ("report-KI3Zsvr52MEXAVlz", KEYED_DESCRIPTION),
    ("report-KTqi76HDRY1fHhy6", KEYED_DESCRIPTION),
    ("report-KWVJzcrPHzKJhwab", KEYED_DESCRIPTION),
    ("report-Kf03HDbkLHLXcfA4", KEYED_DESCRIPTION),
    ("report-Ki98xlDeQ6UO5xPL", KEYED_DESCRIPTION),
    ("report-KtuQZIUoTnZq8MOi", KEYED_DESCRIPTION),
    ("report-LDd0By2OZSsD1Nqj", KEYED_DESCRIPTION),
    ("report-LIE0oFai46aosWjf", KEYED_DESCRIPTION),
    ("report-LJQxjAd6H3rJu35l", KEYED_DESCRIPTION),
    ("report-LbEfCUQNhNArdDB6", KEYED_DESCRIPTION),
    ("report-LefDR4dJ4lJEmzjG", KEYED_DESCRIPTION),
    ("report-Lp48Ohx8OLFSTTWT", KEYED_DESCRIPTION),
    ("report-Lq21PTxTKoffz9dx", KEYED_DESCRIPTION),
    ("report-LqJU7iEXG3nJwhUz", KEYED_DESCRIPTION),
    ("report-MBGyvhVdl463zGof", KEYED_DESCRIPTION),
    ("report-MRIuy1WmVmqjrux8", KEYED_DESCRIPTION),
    ("report-MXvCagfD6qCK5pNM", KEYED_DESCRIPTION),
    ("report-MdhLgcBQiscT8hml", KEYED_DESCRIPTION),
    ("report-MeHokp29POlUzMnK", KEYED_DESCRIPTION),
    ("report-MthAhY4cKE5QA8HX", KEYED_DESCRIPTION),
    ("report-N48y6n8tIBuRI8Ej", KEYED_DESCRIPTION),
    ("report-NIOYxJahsTrC5WMf", KEYED_DESCRIPTION),
    ("report-NL2fTxSlrjqznJHU", KEYED_DESCRIPTION),
    ("report-NLA8MHchjPXwUepK", KEYED_DESCRIPTION),
    ("report-NLRDCoa1e9TWSmU0", KEYED_DESCRIPTION),
    ("report-NOTJxZ7TZTfPgmPR", KEYED_DESCRIPTION),
    ("report-NY8wUqBmuSKmLgcn", KEYED_DESCRIPTION),
    ("report-NYqi5FLTSQAAMj0V", KEYED_DESCRIPTION),
    ("report-Nh3K6O7k01l695OG", KEYED_DESCRIPTION),
    ("report-O7LQJpryTmkr6u0c", KEYED_DESCRIPTION),
    ("report-OFftmmcKOnaBCVxb", KEYED_DESCRIPTION),
    ("report-Ob7TiHQQaUgYUB0H", KEYED_DESCRIPTION),
    ("report-OszIdbbOGw9P6tRD", KEYED_DESCRIPTION),
    ("report-P4znPOcS3jytpZrX", KEYED_DESCRIPTION),
    ("report-P70QCzswAHRD2Jj8", KEYED_DESCRIPTION),
    ("report-PNCmhRXJDTe5l0na", KEYED_DESCRIPTION),
    ("report-PQ50Z4y13n1sj4s9", KEYED_DESCRIPTION),
    ("report-PTdYK3WweXDcW7W5", KEYED_DESCRIPTION),
    ("report-PaRtRcGNsYau1Rrt", KEYED_DESCRIPTION),
    ("report-PayOnUkvk9Y2XAZi", KEYED_DESCRIPTION),
    ("report-PbK908vvJuKyJKk2", KEYED_DESCRIPTION),
    ("report-PwXC5myJ6mNqc6v0", KEYED_DESCRIPTION),
    ("report-QCDzgwqwIbbNNKdK", KEYED_DESCRIPTION),
    ("report-QTrovNMeJT8Zlg0b", KEYED_DESCRIPTION),
    ("report-QjrDZyWBNdeRQc4f", KEYED_DESCRIPTION),
    ("report-Qkuzy9w83mWdvBdQ", KEYED_DESCRIPTION),
    ("report-QsSAxv9WCa68SIyV", KEYED_DESCRIPTION),
    ("report-RY5JIU5pTHNnvOje", KEYED_DESCRIPTION),
    ("report-Rc5aqCV2uF6KMfiX", KEYED_DESCRIPTION),
    ("report-RjDQnj7Q7S3NFknv", KEYED_DESCRIPTION),
    ("report-RnPJYy3ZfXeCO9tx", KEYED_DESCRIPTION),
    ("report-Rv5133Q0g5Ze0eVs", KEYED_DESCRIPTION),
    ("report-RyIfVM32zPhZMGzp", KEYED_DESCRIPTION),
    ("report-S4E5EGfz4cX6aH7D", KEYED_DESCRIPTION),
    ("report-S7DWZKRNsZRr2XhM", KEYED_DESCRIPTION),
    ("report-SCV12VPg8gC1fEjW", KEYED_DESCRIPTION),
    ("report-SKRnQ7WHSwhC3efI", KEYED_DESCRIPTION),
    ("report-SWA5kcRC9fnNZcSg", KEYED_DESCRIPTION),
    ("report-T4ECGzOigCheipJH", KEYED_DESCRIPTION),
    ("report-TBRRKNR4C1BYqnmT", KEYED_DESCRIPTION),
    ("report-TSkTnyWEGCcAHsjv", KEYED_DESCRIPTION),
    ("report-TcvSGRnPZceYZUwY", KEYED_DESCRIPTION),
    ("report-ThIlbrCitE0sFjof", KEYED_DESCRIPTION),
    ("report-TlGE8aucf2QFHn8k", KEYED_DESCRIPTION),
    ("report-TtBg0vUvRlVfQh7H", KEYED_DESCRIPTION),
    ("report-TydM32Slo2Jj0FsW", KEYED_DESCRIPTION),
    ("report-U1PowM2ecV8Zfzqr", KEYED_DESCRIPTION),
    ("report-U8hPICAumbq7a9u4", KEYED_DESCRIPTION),
    ("report-UKMojZFx3nADqRcA", KEYED_DESCRIPTION),
    ("report-UWYeZiCCOjSozoHp", KEYED_DESCRIPTION),
    ("report-Uwv3bgJchwOtKyff", KEYED_DESCRIPTION),
    ("report-V4EkrY5Sxp39dwOR", KEYED_DESCRIPTION),
    ("report-VSxyOnartQVOqW85", KEYED_DESCRIPTION),
    ("report-Vfr8Y45ouKtQdt1V", KEYED_DESCRIPTION),
    ("report-VlH1oWduNuG7ncL5", KEYED_DESCRIPTION),
    ("report-VzFxwQ4ogqmEqb3W", KEYED_DESCRIPTION),
    ("report-W3Ooqt5BJESdzbDL", KEYED_DESCRIPTION),
    ("report-W5B93hxouET9lzMw", KEYED_DESCRIPTION),
    ("report-WJRmOxo8GPEGkiZJ", KEYED_DESCRIPTION),
    ("report-WS9XVhH5hrmfOtJS", KEYED_DESCRIPTION),
    ("report-WoflnbjUdczWV2lA", KEYED_DESCRIPTION),
    ("report-WpMe61lYrdTd0doV", KEYED_DESCRIPTION),
    ("report-WtNGJncJd5dJfots", KEYED_DESCRIPTION),
    ("report-XTDmcJKsXVA71RG8", KEYED_DESCRIPTION),
    ("report-XTE5UzgaEMA0LjI3", KEYED_DESCRIPTION),
    ("report-XZHr3C8afZMRNzdZ", KEYED_DESCRIPTION),
    ("report-XmUk0xwijRcp70wr", KEYED_DESCRIPTION),
    ("report-YEEV1IRVnOBI1AMM", KEYED_DESCRIPTION),
    ("report-YMcWWdJZGqYM33LG", KEYED_DESCRIPTION),
    ("report-YdblcvOwIeTB27cu", KEYED_DESCRIPTION),
    ("report-YfGXyiyqNPLxI5OA", KEYED_DESCRIPTION),
    ("report-YiPben2dA7qVux4U", KEYED_DESCRIPTION),
    ("report-YqH0I3h2duVCCe5N", KEYED_DESCRIPTION),
    ("report-YxuubDeDGHzEupWw", KEYED_DESCRIPTION),
    ("report-Z7bOphnVM1r4jQTl", KEYED_DESCRIPTION),
    ("report-Z7s3iVXIVIOI1JEe", KEYED_DESCRIPTION),
    ("report-ZUNeHKqF0G8fRjwL", KEYED_DESCRIPTION),
    ("report-ZZ9Qlzf0gWAWHWzD", KEYED_DESCRIPTION),
    ("report-ZbRrnc3OiKd3FVHO", KEYED_DESCRIPTION),
    ("report-a0ZbPJTGOMtrezay", KEYED_DESCRIPTION),
    ("report-a6tS156TXTsXrGrO", KEYED_DESCRIPTION),
    ("report-aDU2C0cHl35Is7Db", KEYED_DESCRIPTION),
    ("report-aMXBoQYPOwR8MSII", KEYED_DESCRIPTION),
    ("report-aiCTCNzFJWsF42OF", KEYED_DESCRIPTION),
    ("report-bA0mmMy7nszywnJT", KEYED_DESCRIPTION),
    ("report-bELGA86nBZdR8443", KEYED_DESCRIPTION),
    ("report-bNpznyxweZ6YwBxz", KEYED_DESCRIPTION),
    ("report-bOqOjh9leLi5O4r9", KEYED_DESCRIPTION),
    ("report-bRypYjLJGeJaYATH", KEYED_DESCRIPTION),
    ("report-bq8kQk7PjUuQ9G3G", KEYED_DESCRIPTION),
    ("report-bvgfoMFqmW48CORY", KEYED_DESCRIPTION),
    ("report-bvilcWbCieSZtPYD", KEYED_DESCRIPTION),
    ("report-c47eIZCNC0FV1mUn", KEYED_DESCRIPTION),
    ("report-cHvmaq85alGukOmY", KEYED_DESCRIPTION),
    ("report-cJBUbCHDn2xqsdFX", KEYED_DESCRIPTION),
    ("report-cLy1LmDP9oRbihcU", KEYED_DESCRIPTION),
    ("report-cXAInZUUNiaQrHi3", KEYED_DESCRIPTION),
    ("report-cffbCyy2FKTkaVF5", KEYED_DESCRIPTION),
    ("report-ch0pyOPuewNjmPUT", KEYED_DESCRIPTION),
    ("report-chLp9VMjfQ72a76K", KEYED_DESCRIPTION),
    ("report-ciB6EKvuFl1nyjJ1", KEYED_DESCRIPTION),
    ("report-ciUunXV5IQ3z0nzu", KEYED_DESCRIPTION),
    ("report-cnqPDbH0i4NqaVQX", KEYED_DESCRIPTION),
    ("report-cp74W78yBO03AJAw", KEYED_DESCRIPTION),
    ("report-d62sCvqV7p7hBZMh", KEYED_DESCRIPTION),
    ("report-dM2DyqRxFw8lMM3f", KEYED_DESCRIPTION),
    ("report-dOnbHSbqi1Wpco4F", KEYED_DESCRIPTION),
    ("report-dST6fl4NKBPmkCrx", KEYED_DESCRIPTION),
    ("report-dUtenFtM6pDO6Nkm", KEYED_DESCRIPTION),
    ("report-dgOaKJIrRelnvZi6", KEYED_DESCRIPTION),
    ("report-dnvDmaVUXFt5N4ZJ", KEYED_DESCRIPTION),
    ("report-dtu65Skvph7SOGMV", KEYED_DESCRIPTION),
    ("report-dv7twXv4bDeclrTV", KEYED_DESCRIPTION),
    ("report-dy6YBt6IcR3Dp8bS", KEYED_DESCRIPTION),
    ("report-e0iuVnJbqV4xoUo5", KEYED_DESCRIPTION),
    ("report-e6IIVwXArAieqo1R", KEYED_DESCRIPTION),
    ("report-eIy4YWoJYS44gAf3", KEYED_DESCRIPTION),
    ("report-eLdiFo07BpfbFcoF", KEYED_DESCRIPTION),
    ("report-eYzT3bFdWL0cjypK", KEYED_DESCRIPTION),
    ("report-eZCJpd5Z7RyNC7ww", KEYED_DESCRIPTION),
    ("report-ebEd6KxeRf8EqWWL", KEYED_DESCRIPTION),
    ("report-edRfnZ0cm4xfP7vZ", KEYED_DESCRIPTION),
    ("report-ef4hmg0zJwZJDi2w", KEYED_DESCRIPTION),
    ("report-evp1RHMtP7kWiyL9", KEYED_DESCRIPTION),
    ("report-eyxwI5MsHW5pBw0e", KEYED_DESCRIPTION),
    ("report-f5YazP77z5C7Urto", KEYED_DESCRIPTION),
    ("report-fJd7KDIX67raRM6m", KEYED_DESCRIPTION),
    ("report-fKrDN0SZZokcr6rx", KEYED_DESCRIPTION),
    ("report-fPCrq8zz10tV0q4v", KEYED_DESCRIPTION),
    ("report-fgGU7JtUdC1LckyN", KEYED_DESCRIPTION),
    ("report-fxSOclIRTU683LRi", KEYED_DESCRIPTION),
    ("report-fxSrVMtvq9NlyCIR", KEYED_DESCRIPTION),
    ("report-fyoHzfcXsPFLYZnu", KEYED_DESCRIPTION),
    ("report-fzA2AVhGtk9xjo9H", KEYED_DESCRIPTION),
    ("report-g87fnPBB9F1JEfOd", KEYED_DESCRIPTION),
    ("report-gBumuZ1bvkVDzIO5", KEYED_DESCRIPTION),
    ("report-gSP5hSyf4UVfY9ZG", KEYED_DESCRIPTION),
    ("report-gXkH7vPXbN3U1No2", KEYED_DESCRIPTION),
    ("report-gszYQeECtaIXtmyy", KEYED_DESCRIPTION),
    ("report-h5fNSvlRyleMft3K", KEYED_DESCRIPTION),
    ("report-has7JrJVGDNSzPbH", KEYED_DESCRIPTION),
    ("report-hicO7wX1GjQpguhJ", KEYED_DESCRIPTION),
    ("report-hogbvRkN8Ctp7UD0", KEYED_DESCRIPTION),
    ("report-hsfkDDH4Iw1Kfl9Z", KEYED_DESCRIPTION),
    ("report-i4jo4KVME4jx2nx6", KEYED_DESCRIPTION),
    ("report-iEn6LmqFJHTBUFQO", KEYED_DESCRIPTION),
    ("report-iJDVwy3MOW8H3l8t", KEYED_DESCRIPTION),
    ("report-iV304fa7ojz5Z7gO", KEYED_DESCRIPTION),
    ("report-iaJlwLidh8G7FH1l", KEYED_DESCRIPTION),
    ("report-iaXV1sJeCqyrCFW6", KEYED_DESCRIPTION),
    ("report-ig8j78ju8n2l2d3o", KEYED_DESCRIPTION),
    ("report-j0IQG0qI30ZZWbGE", KEYED_DESCRIPTION),
    ("report-j0njCWKzIkitsQH4", KEYED_DESCRIPTION),
    ("report-j4aW4jFhIwjKYdJY", KEYED_DESCRIPTION),
    ("report-jCh7Eg7KBex9mjkd", KEYED_DESCRIPTION),
    ("report-jE6IF2pkPGlN2v2d", KEYED_DESCRIPTION),
    ("report-jKuc2m68IArKzq0t", KEYED_DESCRIPTION),
    ("report-jMbBltPB32I0CMCb", KEYED_DESCRIPTION),
    ("report-jP6wls2qHFheonvr", KEYED_DESCRIPTION),
    ("report-jSxnAo3tUDNxKzdH", KEYED_DESCRIPTION),
    ("report-jWMOCMsgPKDuwUPz", KEYED_DESCRIPTION),
    ("report-ji0rGbHrPdVL4vjp", KEYED_DESCRIPTION),
    ("report-jrqsTcQxraZpWrYi", KEYED_DESCRIPTION),
    ("report-jxN7ZDUbzVt6KMrh", KEYED_DESCRIPTION),
    ("report-kAP0NjviekruXzgl", KEYED_DESCRIPTION),
    ("report-kOqYq4G23tSP0n6r", KEYED_DESCRIPTION),
    ("report-kXjtxMhAeiPyykZR", KEYED_DESCRIPTION),
    ("report-kXmFhY73ctDidFSw", KEYED_DESCRIPTION),
    ("report-kx9mwMUQVlBamPKC", KEYED_DESCRIPTION),
    ("report-kyxa7LsVsBRY8crK", KEYED_DESCRIPTION),
    ("report-lOMjvvfRJ1znCKLl", KEYED_DESCRIPTION),
    ("report-lgKSOxcQ8pkaIw9m", KEYED_DESCRIPTION),
    ("report-lmozjOdaizHOT94L", KEYED_DESCRIPTION),
    ("report-lmqxOlRdugJGbixe", KEYED_DESCRIPTION),
    ("report-ltS2629UQyndPYrl", KEYED_DESCRIPTION),
    ("report-mS2tONnKyQGI1IEQ", KEYED_DESCRIPTION),
    ("report-mWujhqAOVVVzc4wh", KEYED_DESCRIPTION),
    ("report-mu1k0RToQyZW1lYQ", KEYED_DESCRIPTION),
    ("report-mzgi7ShXDDs84cGv", KEYED_DESCRIPTION),
    ("report-n0igy4PijhPKnsIF", KEYED_DESCRIPTION),
    ("report-n3ZlzplAztH4qEFe", KEYED_DESCRIPTION),
    ("report-n6NbQLqKfiylKXEs", KEYED_DESCRIPTION),
    ("report-nJT0Z2WinD3RjVSx", KEYED_DESCRIPTION),
    ("report-nM059OeyEiopTrYI", KEYED_DESCRIPTION),
    ("report-ncuaYT2mcXKxxRdd", KEYED_DESCRIPTION),
    ("report-noCL0PToBiV4yiU8", KEYED_DESCRIPTION),
    ("report-ntMbELYfqBgPj1e7", KEYED_DESCRIPTION),
    ("report-nxC25NXo3fOkPSG3", KEYED_DESCRIPTION),
    ("report-oCQtM7woxojqqtHO", KEYED_DESCRIPTION),
    ("report-oCcjqXBIWHy3KSWK", KEYED_DESCRIPTION),
    ("report-oCvIwaMbY3AkM3rz", KEYED_DESCRIPTION),
    ("report-oSb1cpkvkB2w1GDc", KEYED_DESCRIPTION),
    ("report-oYcgbv1seQVrp9tX", KEYED_DESCRIPTION),
    ("report-ocpEEFGK4WGYbaB7", KEYED_DESCRIPTION),
    ("report-olr58rqzAJGiy8o7", KEYED_DESCRIPTION),
    ("report-omCU3goUJ2zDtjbO", KEYED_DESCRIPTION),
    ("report-osDtLEuv40bG48JG", KEYED_DESCRIPTION),
    ("report-p3ufgDXkGFzJ2s7N", KEYED_DESCRIPTION),
    ("report-pMuIoxgVQUTXLcGa", KEYED_DESCRIPTION),
    ("report-ph0cHJ4iwVA7T85N", KEYED_DESCRIPTION),
    ("report-pq2I8OA5RgrnaQkZ", KEYED_DESCRIPTION),
    ("report-pwbZf2sc9XK0z0qE", KEYED_DESCRIPTION),
    ("report-pxnobLX5ReD3dQcR", KEYED_DESCRIPTION),
    ("report-qMaSmeX6tU9KQazK", KEYED_DESCRIPTION),
    ("report-qepmWWhWrw1X97PF", KEYED_DESCRIPTION),
    ("report-qiAAqaGiwmthtqrj", KEYED_DESCRIPTION),
    ("report-qixceEBYcpYqTCDM", KEYED_DESCRIPTION),
    ("report-qrgIcVpyheC5OcAs", KEYED_DESCRIPTION),
    ("report-qvOkjsXFQGG1qjU8", KEYED_DESCRIPTION),
    ("report-rMDWmYBjORsOeLLy", KEYED_DESCRIPTION),
    ("report-rRDulIpGxIDiNo9G", KEYED_DESCRIPTION),
    ("report-rY5fYsZpmJFEYyJP", KEYED_DESCRIPTION),
    ("report-rYgmKfdUALFPNLpH", KEYED_DESCRIPTION),
    ("report-rdeQ9sV6KVvQXAm0", KEYED_DESCRIPTION),
    ("report-s6TqIZNr392ei837", KEYED_DESCRIPTION),
    ("report-sOIQDUOtbMZ0CPVT", KEYED_DESCRIPTION),
    ("report-stmcllz3DAmjFOho", KEYED_DESCRIPTION),
    ("report-tLlIyjyC6gj9G8WO", KEYED_DESCRIPTION),
    ("report-tLlazxXSKkYGcjfr", KEYED_DESCRIPTION),
    ("report-tM4OILzSqSvXmk06", KEYED_DESCRIPTION),
    ("report-tNs9IIrc6Quo61yh", KEYED_DESCRIPTION),
    ("report-tQN2Z2hlb3pFUHXb", KEYED_DESCRIPTION),
    ("report-tauPTaW6WL8GJVpe", KEYED_DESCRIPTION),
    ("report-tbDAQKWwlqkR5FSH", KEYED_DESCRIPTION),
    ("report-tkDkkennACJyo947", KEYED_DESCRIPTION),
    ("report-tkZCYZo2EFRvN4CQ", KEYED_DESCRIPTION),
    ("report-tlvhUR7XnEIeWl5g", KEYED_DESCRIPTION),
    ("report-tnOKge442rb7NsU3", KEYED_DESCRIPTION),
    ("report-toXMAUq5hU4Vur08", KEYED_DESCRIPTION),
    ("report-tomrQHgeEhawiQES", KEYED_DESCRIPTION),
    ("report-tpsd0m7A0hj5wbti", KEYED_DESCRIPTION),
    ("report-u6z31Y4IJvELnSLj", KEYED_DESCRIPTION),
    ("report-u9fg024i17r0xdQR", KEYED_DESCRIPTION),
    ("report-u9ocM6OwYB2G0LY2", KEYED_DESCRIPTION),
    ("report-uF1bHH25VdfArhco", KEYED_DESCRIPTION),
    ("report-uPg7m70RzvxYIyCb", KEYED_DESCRIPTION),
    ("report-ufEN8CjKPMfO8LgV", KEYED_DESCRIPTION),
    ("report-uknD6G2Ryi8r3st1", KEYED_DESCRIPTION),
    ("report-urV2duY1cYNSkKNA", KEYED_DESCRIPTION),
    ("report-uu2aZjKAVFFl5eiS", KEYED_DESCRIPTION),
    ("report-uv1MakxlmH2o2hLO", KEYED_DESCRIPTION),
    ("report-uxerNzS4DB5rdPCo", KEYED_DESCRIPTION),
    ("report-vAguRu6AEdVKkSIk", KEYED_DESCRIPTION),
    ("report-vByqiLBXq4SVZ8ka", KEYED_DESCRIPTION),
    ("report-vStMy6lNdLhFpIQP", KEYED_DESCRIPTION),
    ("report-vWopFcAfHagL7JeS", KEYED_DESCRIPTION),
    ("report-vZ3odsbqWC8qmaHo", KEYED_DESCRIPTION),
    ("report-vgfbgyx4XYCEhanh", KEYED_DESCRIPTION),
    ("report-vsFjS1j7sKj9Laad", KEYED_DESCRIPTION),
    ("report-vxrKwgkgZyQh2VCm", KEYED_DESCRIPTION),
    ("report-w8DRpEhX3kWgaAQ6", KEYED_DESCRIPTION),
    ("report-wS0zhF1QtjE85yeg", KEYED_DESCRIPTION),
    ("report-wlhEcjoLMHAllcG8", KEYED_DESCRIPTION),
    ("report-wmHAjleJinaIRSYe", KEYED_DESCRIPTION),
    ("report-x8ojj9tNHOu9dp75", KEYED_DESCRIPTION),
    ("report-xiW5xMAuxgIpGA7j", KEYED_DESCRIPTION),
    ("report-xpzAaTTcNdkl5Unu", KEYED_DESCRIPTION),
    ("report-xsVIjIsKCgd6wiaU", KEYED_DESCRIPTION),
    ("report-xwQFCodDSiTDhGD5", KEYED_DESCRIPTION),
    ("report-xyc0nJFcDsfKvSV7", KEYED_DESCRIPTION),
    ("report-yAXlZy0I5WGmD1TV", KEYED_DESCRIPTION),
    ("report-yIOqFlLpFxE5im0M", KEYED_DESCRIPTION),
    ("report-yKLSWTooYgxo02rF", KEYED_DESCRIPTION),
    ("report-yLlybNTKIYnku6KT", KEYED_DESCRIPTION),
    ("report-yO6Kzy3KtcJ0I7fr", KEYED_DESCRIPTION),
    ("report-yZz0ZTvWGSn0WlX2", KEYED_DESCRIPTION),
    ("report-yfCv2903JMsRkyEi", KEYED_DESCRIPTION),
    ("report-zFn3ydDJOyL8kJ96", KEYED_DESCRIPTION),
    ("report-zPO5YApHRAVa3Rwl", KEYED_DESCRIPTION),
    ("report-zwmfu2DoodFPZ4bY", KEYED_DESCRIPTION),
];

/// The published description this suite expects for `id`.
fn published(id: &str) -> &'static str {
    PUBLISHED
        .iter()
        .find(|(row, _)| *row == id)
        .map(|(_, description)| *description)
        .unwrap_or_else(|| {
            panic!(
                "case {id:?}: the catalog serves a report this suite names no published \
                 description for"
            )
        })
}

/// How many complete sentences `text` carries: a run of text closed by a full stop.
fn sentences(text: &str) -> usize {
    text.split_terminator(". ")
        .filter(|part| !part.trim().is_empty())
        .count()
}

/// The series the catalog reports for `id`, which is the publication CLASS a description
/// may be shared within.
fn series_of(id: &str) -> &'static str {
    CATALOG
        .iter()
        .find(|row| row.id == id)
        .map(|row| row.series)
        .unwrap_or_else(|| panic!("case {id:?}: the catalog holds no such report"))
}

/// The report the listing reports under `id`.
fn row<'a>(reports: &'a [Value], id: &str) -> &'a Value {
    reports
        .iter()
        .find(|entry| entry["id"].as_str() == Some(id))
        .unwrap_or_else(|| panic!("case {id:?}: the catalog listing must report this report"))
}

#[tokio::test]
async fn every_catalog_row_reports_its_published_description() {
    let router = emulator();
    let listed = list_reports(&router, "").await;
    assert_eq!(
        listed.status, 200,
        "expected HTTP 200 from ListReports, got {} with {:?}",
        listed.status, listed.body
    );
    assert_eq!(
        listed.reports().len(),
        PUBLISHED.len(),
        "this suite names a published description for every catalog row, so the catalog and \
         the table must have the same length; got {} rows",
        listed.reports().len()
    );

    for expected in CATALOG {
        let case = expected.id;
        let text = published(case);
        let actual = row(listed.reports(), case)["description"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            actual, text,
            "case {case:?}: ListReports must report the published description, got {actual:?}"
        );
    }
}

#[tokio::test]
async fn a_published_description_is_prose_about_the_document_not_a_label() {
    let router = emulator();
    let listed = list_reports(&router, "").await;

    for expected in CATALOG {
        let case = expected.id;
        let actual = row(listed.reports(), case)["description"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        // The member's own constraints: `@length(min: 1, max: 2048)` and `@pattern
        // ^[^<>]*$`.
        assert!(
            (1..=DESCRIPTION_MAX).contains(&actual.chars().count())
                && !actual.contains('<')
                && !actual.contains('>'),
            "case {case:?}: a description must match ^[^<>]*$ within 1..=2048 characters, \
             got {actual:?}"
        );
        // Prose about the document: at least one complete sentence, closed by a full
        // stop. How MANY is the publisher's business — a recorded published description
        // runs to one sentence as well as to a paragraph.
        assert!(
            sentences(&actual) >= 1 && actual.ends_with('.'),
            "case {case:?}: expected a complete sentence of published description, got \
             {actual:?}"
        );
        // And it describes the document rather than restating the row's identity.
        assert!(
            actual != expected.name && actual != expected.series && actual != expected.category,
            "case {case:?}: a description must not restate the row's own name, series or \
             category, got {actual:?}"
        );
        // A description belongs to the document, so two documents share one only when
        // their publication CLASS publishes one text for the class (the
        // accessibility-conformance class publishes one description about the template).
        let shared_across_classes: Vec<&str> = PUBLISHED
            .iter()
            .filter(|(id, text)| {
                *id != case && *text == actual.as_str() && series_of(id) != expected.series
            })
            .map(|(id, _)| *id)
            .collect();
        assert!(
            shared_across_classes.is_empty(),
            "case {case:?}: a published description is shared only inside one class, also \
             found on {shared_across_classes:?}"
        );
    }
}

#[tokio::test]
async fn every_operation_projecting_a_description_reports_the_same_one() {
    let router = emulator();
    let listed = list_reports(&router, "").await;

    for expected in CATALOG {
        let text = published(expected.id);

        // Every published version of the report, as `ListReportVersions` reports them.
        let versions = list_report_versions(&router, &format!("?reportId={}", expected.id)).await;
        assert_eq!(
            versions.status, 200,
            "case {:?}: expected HTTP 200 from ListReportVersions, got {} with {:?}",
            expected.id, versions.status, versions.body
        );
        assert_eq!(
            versions.reports().len(),
            expected.versions.len(),
            "case {:?}: expected every published version, got {:?}",
            expected.id,
            versions.body
        );
        for (version, summary) in expected.versions.iter().zip(versions.reports()) {
            let case = format!("{} v{version}", expected.id);
            let actual = summary["description"].as_str().unwrap_or_default();
            assert_eq!(
                actual, text,
                "case {case:?}: ListReportVersions must report the published description, \
                 got {actual:?}"
            );

            // The single-report metadata read, at that same version.
            let metadata = get_report_metadata(
                &router,
                &format!("?reportId={}&reportVersion={version}", expected.id),
            )
            .await;
            assert_eq!(
                metadata.status, 200,
                "case {case:?}: expected HTTP 200 from GetReportMetadata, got {} with {:?}",
                metadata.status, metadata.body
            );
            let reported = metadata.body["reportDetails"]["description"]
                .as_str()
                .unwrap_or_default();
            assert_eq!(
                reported, text,
                "case {case:?}: GetReportMetadata must report the published description, \
                 got {reported:?}"
            );
        }

        // And the catalog listing, which reports the latest version, agrees with both.
        let listed_text = row(listed.reports(), expected.id)["description"]
            .as_str()
            .unwrap_or_default();
        assert_eq!(
            listed_text, text,
            "case {:?}: ListReports must report the same published description as the \
             per-version reads, got {listed_text:?}",
            expected.id
        );
    }
}
