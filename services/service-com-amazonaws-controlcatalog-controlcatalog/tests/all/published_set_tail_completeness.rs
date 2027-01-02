// SPDX-License-Identifier: CC0-1.0

//! `ListControlMappings`: a 200 that carries no `NextToken` carries the filtered control's
//! whole published mapping set, down to its last row.
//!
//! The rule these tests pin is one sentence: `ControlMappings` together with the absence of
//! `NextToken` is the claim "this is the whole set", so for a `Filter.ControlArns` naming a
//! control the Control Catalog publishes a mapping set for, a response with no token carries
//! every row of that publication in publication order — and a caller whose page stops short
//! of the set is handed a token to read the rest with.
//!
//! So a set is never silently cut off at a prefix: a client enumerating the
//! compliance-framework coverage, the common controls and the related controls of one
//! control reads all of them from a tokenless answer, or is told there is more to read.
//! `published_mapping_rows.rs` and `mapping_sets_without_a_control_record.rs` pin which rows
//! each publication carries; this suite pins that the TAIL of a set reaches the client, over
//! a table that spans what the rule generalises over — published sets of 16, 18 and 33 rows,
//! a tail that ends in a FRAMEWORK row and one that ends in a RELATED_CONTROL row, a control
//! whose descriptive record this emulator also holds and two it does not — and then over
//! every control the catalog publishes mappings for, whichever page size the caller walks
//! with.
//!
//! The harness (`Emulator`, `drain`, `at_path`) is the one `control_catalog.rs` already
//! drives the service through, `MAPPINGS_PATH` / `MAPPINGS_KEY` are `control_mappings.rs`'
//! declarations of the route, and `Row` / `served` are
//! `mapping_sets_without_a_control_record.rs`' reading of a served row.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::control_catalog::{at_path, catalog_arn, drain, Emulator};
use crate::control_mappings::{MAPPINGS_KEY, MAPPINGS_PATH};
use crate::mapping_sets_without_a_control_record::{served, Row};

/// One control whose COMPLETE published mapping set this crate holds: how many rows the
/// publication carries, and the rows it ends with, at the places it gives them.
struct CompleteSet {
    /// The opaque identifier the catalog publishes the control's ARN under.
    control: &'static str,
    /// What the catalog publishes the control against, for the failure message.
    about: &'static str,
    /// How many rows the publication carries for the control.
    rows: usize,
    /// The rows the publication ends with, as `(the place the publication gives the row,
    /// the row)`.
    tail: &'static [(usize, Row)],
}

/// The controls whose whole published mapping set the catalog records here.
///
/// Source: the Control Catalog's own published control-mapping table — the rows
/// `ListControlMappings` answers for each of these control ARNs, at the places that answer
/// gives them (the same table `super::published_control_mappings` records).
const COMPLETE_SETS: &[CompleteSet] = &[
    // The Cognito user-pool advanced-security control, whose descriptive record this
    // emulator also holds: the longest set recorded here, ending in the
    // controlled-unclassified-information requirement over the users a system admits and
    // the Level 2 practice that states it.
    CompleteSet {
        control: "1038h7d21e6g8i10g6v3xsssi",
        about: "advanced security on a user pool",
        rows: 33,
        tail: &[
            (28, Row::Framework("FedRAMP-r5", "AC-3")),
            (29, Row::Framework("AWS-WAF-v10", "SEC02-BP01")),
            (30, Row::Framework("CRI-Profile-v2.2", "PR.AA-01.01")),
            (31, Row::Framework("NIST-SP-800-171-r2", "3.1.1")),
            (32, Row::Framework("CMMC-Level2", "AC.L2-3.1.1")),
        ],
    },
    // A control whose published content is its mapping set alone, ending in a
    // RELATED_CONTROL row and a framework-core outcome.
    CompleteSet {
        control: "5w9ie29h0nydz0kiqjaw8f5wg",
        about: "configuration-setting enforcement",
        rows: 16,
        tail: &[
            (
                14,
                Row::RelatedControl("dw4ny8jtkvna1j52wkfahm0c5", "COMPLEMENTARY"),
            ),
            (15, Row::Framework("NIST-CSF-v1.1", "PR.DS-4")),
        ],
    },
    // Another such control, whose set ends in the same control enhancement two
    // publications write in their own spellings.
    CompleteSet {
        control: "6m6ffltyr8ddio6ocdabw8xak",
        about: "data backup",
        rows: 18,
        tail: &[
            (16, Row::Framework("CRI-Profile-v2.2", "PR.IR-03.01")),
            (
                17,
                Row::Framework("CCCS-Medium-Cloud-Control-May-2019", "CP-10(2)"),
            ),
        ],
    },
];

/// The request body that narrows the listing to one control ARN.
fn filtered(arn: &str) -> String {
    format!(r#"{{"Filter":{{"ControlArns":["{arn}"]}}}}"#)
}

/// One page of the listing: `(the rows it carries, the token it offers)`.
async fn page(
    emulator: &Emulator,
    arn: &str,
    max_results: Option<usize>,
    token: Option<&str>,
) -> (Vec<Value>, Option<String>) {
    let mut query: Vec<String> = Vec::new();
    if let Some(max) = max_results {
        query.push(format!("maxResults={max}"));
    }
    if let Some(token) = token {
        query.push(format!("nextToken={token}"));
    }
    let uri = if query.is_empty() {
        MAPPINGS_PATH.to_string()
    } else {
        format!("{MAPPINGS_PATH}?{}", query.join("&"))
    };
    let body = emulator.ok(&uri, &filtered(arn)).await;
    let rows = body
        .get(MAPPINGS_KEY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("case {uri}: the response carries a {MAPPINGS_KEY} list"));
    let token = body
        .get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    (rows, token)
}

/// A tokenless answer carries every row of the publication, the rows it ends with included,
/// whatever page size the caller walks the set with.
///
/// This is what a set cut off at a prefix fails: the client is told the answer is complete
/// and never sees the rows past the cut, so the control reads as uncovered by the
/// frameworks, common controls and related controls the tail names.
#[tokio::test]
async fn a_tokenless_answer_carries_the_whole_published_set() {
    let emulator = Emulator::new();

    for set in COMPLETE_SETS {
        let arn = catalog_arn(set.control);
        let case = set.about;
        let (rows, token) = page(&emulator, &arn, None, None).await;
        assert_eq!(
            token, None,
            "case {case}: a set answered in one page offers no token, got {token:?}"
        );
        assert_eq!(
            rows.len(),
            set.rows,
            "case {case}: expected the {} published row(s), got {} ({rows:?})",
            set.rows,
            rows.len()
        );
        for (place, expected) in set.tail {
            let expected = expected.wire();
            let reported = served(&rows[*place]);
            assert_eq!(
                (reported.0, reported.1.as_str(), reported.2.as_str()),
                (expected.0, expected.1.as_str(), expected.2.as_str()),
                "case {case} row {place}: expected the published row {expected:?}, got \
                 {:?}",
                rows[*place]
            );
        }

        // The same sequence however the caller pages it: a row that only a single
        // unbounded page reaches is a row a paging client never reads.
        let whole: Vec<(&str, String, String)> = rows.iter().map(served).collect();
        for max_results in [1usize, 3, set.rows - 1, set.rows, 1_000] {
            let walked = drain(
                &emulator,
                MAPPINGS_PATH,
                MAPPINGS_KEY,
                Some(max_results as u32),
                &filtered(&arn),
            )
            .await;
            let walked: Vec<(&str, String, String)> = walked.iter().map(served).collect();
            assert_eq!(
                walked, whole,
                "case {case} maxResults={max_results}: expected the {} published row(s) in \
                 publication order, got {walked:?}",
                set.rows
            );
        }
    }
}

/// A page that stops short of the set comes with a token, and following it reads the rest.
///
/// The token is the other half of the rule: a response may carry fewer rows than the
/// publication only while it also says where the remainder resumes.
#[tokio::test]
async fn a_page_that_stops_short_of_the_set_offers_a_token_for_the_rest() {
    let emulator = Emulator::new();

    for set in COMPLETE_SETS {
        let arn = catalog_arn(set.control);
        let case = set.about;
        let (whole, _) = page(&emulator, &arn, None, None).await;

        let short = set.rows - 1;
        let (first, token) = page(&emulator, &arn, Some(short), None).await;
        assert_eq!(
            first.len(),
            short,
            "case {case}: expected a page of {short} row(s), got {} ({first:?})",
            first.len()
        );
        let token = token.unwrap_or_else(|| {
            panic!(
                "case {case}: a page of {short} of {} published row(s) must offer a token",
                set.rows
            )
        });

        let (rest, last_token) = page(&emulator, &arn, None, Some(&token)).await;
        assert_eq!(
            last_token, None,
            "case {case}: the page that ends the set offers no token, got {last_token:?}"
        );
        let resumed: Vec<(&str, String, String)> =
            first.iter().chain(rest.iter()).map(served).collect();
        let expected: Vec<(&str, String, String)> = whole.iter().map(served).collect();
        assert_eq!(
            resumed, expected,
            "case {case}: expected the token to resume the publication, got {resumed:?}"
        );
    }
}

/// The rule over the whole catalog, not only the table above: for EVERY control the catalog
/// publishes mappings for, the tokenless answer to that control's filter is exactly the rows
/// the unfiltered listing reports for it, in the same order.
///
/// The unfiltered walk is the catalog's own record of what it holds, so a filtered answer
/// that carries fewer rows than it is the truncation this suite exists to close — for every
/// control at once rather than for the ones a table names.
#[tokio::test]
async fn every_published_control_answers_every_row_the_catalog_holds_for_it() {
    let emulator = Emulator::new();

    let everything = drain(&emulator, MAPPINGS_PATH, MAPPINGS_KEY, None, "{}").await;
    assert!(
        !everything.is_empty(),
        "case catalog: expected the catalog to publish control mappings, got none"
    );
    let mut held: BTreeMap<String, Vec<(&str, String, String)>> = BTreeMap::new();
    for mapping in &everything {
        let arn = at_path(mapping, &["ControlArn"])
            .unwrap_or_else(|| panic!("case catalog: a row names its control, got {mapping:?}"));
        held.entry(arn.to_string()).or_default().push(served(mapping));
    }
    assert!(
        held.len() > 1,
        "case catalog: expected mappings for more than one control, got {}",
        held.len()
    );

    for (arn, expected) in &held {
        let (rows, token) = page(&emulator, arn, None, None).await;
        assert_eq!(
            token, None,
            "case {arn}: an answer that holds the control's whole set offers no token, got \
             {token:?}"
        );
        let reported: Vec<(&str, String, String)> = rows.iter().map(served).collect();
        assert_eq!(
            &reported, expected,
            "case {arn}: expected the {} row(s) the catalog holds for the control, got {} \
             ({reported:?})",
            expected.len(),
            reported.len()
        );
    }
}
