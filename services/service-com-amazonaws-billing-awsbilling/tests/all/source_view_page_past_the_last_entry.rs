// SPDX-License-Identifier: CC0-1.0

//! What `ListSourceViewsForBillingView` answers a `nextToken` with once the
//! entries that token had NOT yet reported are no longer associated, end to end
//! over the awsJson1_0 wire.
//!
//! One rule: every page this read answers carries at least the modelled minimum
//! of entries, so the end of a walk is said by the ABSENCE of a `nextToken` and
//! never by an empty page — a token stops being a cut point of the list once
//! every entry behind it has gone, and resuming with it is refused with the
//! modelled `ValidationException` (400) instead of answering a list the model
//! admits no value of. The other half of the same rule is that a token whose
//! tail only SHRANK is still a cut point: the page reports the entries that are
//! left.
//!
//! Sources (the model, not a recording): `smithy_query(query="shape",
//! shape="ListSourceViewsForBillingViewResponse,BillingViewSourceViewsList")` —
//! the read's `sourceViews` output is `required` and its list is
//! `{"type": "list", "length": {"min": 1, "max": 10}}`.
//!
//! The rows span what the rule generalises over: how many entries the view holds
//! (from two to the modelled maximum of ten), the page size the walk asks for,
//! how many pages the walk takes before the list moves, and how much of the list
//! goes — the whole unreported tail, that tail together with entries the walk had
//! already reported, or only part of the tail, which leaves a page to serve.
//!
//! The harness (`call`, `error_code`, …) is the one `billing_views.rs` owns, the
//! view creation and the `BillingViewArn` formatter are
//! `source_view_disassociation.rs`'s, the `sourceViews` extractor is
//! `source_views.rs`'s and the page reader that pins what a page may carry,
//! beside the removal helper, are `source_view_page_cursor.rs`'s: this module
//! adds a second copy of none of them. The write-side end of the same bound is
//! `source_view_minimum.rs`'s.

use serde_json::json;
use service_com_amazonaws_billing_awsbilling::state::{
    MIN_SOURCE_VIEWS_PER_VIEW, PAGE_TOKEN_REFUSAL, VALIDATION_REASON_CANNOT_PARSE,
    VALIDATION_REASON_FIELD,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_views::{call, emulator_with_engine, error_code};
use crate::rejection_fidelity::message;
use crate::source_view_disassociation::{create_view, source_arn};
use crate::source_view_page_cursor::{disassociate, page_of, page_or_refusal};
use crate::source_views::source_views;

/// Every source view the view `arn` is left reporting, read back on a fresh walk
/// of the whole list.
async fn whole_list(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<String> {
    let (status, listed) =
        call(router, "ListSourceViewsForBillingView", &json!({ "arn": arn })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 for a fresh walk, got {status} {listed:?}"
    );
    let entries = source_views(&listed);
    assert!(
        entries.len() >= MIN_SOURCE_VIEWS_PER_VIEW,
        "case {case:?}: a fresh walk reports at least {MIN_SOURCE_VIEWS_PER_VIEW} entry, \
         got {entries:?}"
    );
    entries
}

/// Walk `pages` pages of `arn` at `page_size` and hand back what they reported
/// and the token that would continue the walk.
async fn walk_pages(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
    page_size: usize,
    pages: usize,
) -> (Vec<String>, String) {
    let mut reported: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    for page in 0..pages {
        let (entries, next) = page_of(router, case, arn, page_size, token.as_deref()).await;
        reported.extend(entries);
        token = Some(next.unwrap_or_else(|| {
            panic!("case {case:?}: page {page} must carry a nextToken over {reported:?}")
        }));
    }
    let token = token
        .unwrap_or_else(|| panic!("case {case:?}: the walk must take at least one page first"));
    (reported, token)
}

/// One row: a view of `entries` source views walked `pages_before` pages deep at
/// `page_size`, which then loses entries.
struct Row {
    case: &'static str,
    /// How many source views the view is created with.
    entries: usize,
    /// The page size every page of the walk asks for.
    page_size: usize,
    /// How many pages the walk takes before the list loses anything.
    pages_before: usize,
    /// How many of the entries the walk had already reported go as well, taken
    /// from the end of that reported prefix. The modelled minimum keeps at least
    /// one entry, so this stays below what the walk reported.
    reported_removed: usize,
}

/// The rows the refusal is asserted over: in every one of them the WHOLE
/// unreported tail goes, so the token has nothing left to report.
fn exhausted_rows() -> Vec<Row> {
    vec![
        Row {
            case: "the one entry a first page of two had not reported",
            entries: 3,
            page_size: 2,
            pages_before: 1,
            reported_removed: 0,
        },
        Row {
            case: "the second of two entries, one entry to a page",
            entries: 2,
            page_size: 1,
            pages_before: 1,
            reported_removed: 0,
        },
        Row {
            case: "the tail left after two pages of two",
            entries: 5,
            page_size: 2,
            pages_before: 2,
            reported_removed: 0,
        },
        Row {
            case: "seven of the modelled maximum of ten, after one page of three",
            entries: 10,
            page_size: 3,
            pages_before: 1,
            reported_removed: 0,
        },
        Row {
            case: "the last of the modelled maximum, after a page of nine",
            entries: 10,
            page_size: 9,
            pages_before: 1,
            reported_removed: 0,
        },
        Row {
            case: "the tail left after three pages of one",
            entries: 4,
            page_size: 1,
            pages_before: 3,
            reported_removed: 0,
        },
        Row {
            case: "the tail and the entry the page ended on",
            entries: 4,
            page_size: 2,
            pages_before: 1,
            reported_removed: 1,
        },
        Row {
            case: "the tail and every reported entry but one",
            entries: 6,
            page_size: 3,
            pages_before: 1,
            reported_removed: 2,
        },
    ]
}

#[tokio::test]
async fn a_resumed_walk_whose_unreported_entries_are_gone_is_refused_rather_than_answered_empty() {
    let (router, engine) = emulator_with_engine();

    for (index, row) in exhausted_rows().iter().enumerate() {
        let case = row.case;
        let stored: Vec<String> = (0..row.entries)
            .map(|entry| source_arn(&format!("past-{index}-{entry}")))
            .collect();
        let arn = create_view(&router, &engine, case, &format!("past-view-{index}"), &stored).await;

        let (reported, token) =
            walk_pages(&router, case, &arn, row.page_size, row.pages_before).await;
        assert_eq!(
            reported,
            stored[..row.pages_before * row.page_size].to_vec(),
            "case {case:?}: expected the walk to report the stored prefix, got {reported:?}"
        );

        // Everything the walk had not reported goes, plus — where the row says
        // so — entries it had, which leaves the stored view at or above the
        // modelled minimum either way.
        let kept = reported.len() - row.reported_removed;
        disassociate(&router, case, &arn, &stored[kept..]).await;
        let left = stored[..kept].to_vec();
        assert_eq!(
            whole_list(&router, case, &arn).await,
            left,
            "case {case:?}: expected the view to keep exactly {left:?}"
        );

        // The token names a position past the last entry the view holds, so it
        // is refused as a bad `nextToken` rather than answered with the empty
        // list the modelled `sourceViews` admits no value of.
        let (status, refused) = call(
            &router,
            "ListSourceViewsForBillingView",
            &json!({ "arn": arn, "nextToken": token, "maxResults": row.page_size }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException for an exhausted token, \
             got {status} {refused:?}"
        );
        assert!(
            refused.get("sourceViews").is_none(),
            "case {case:?}: a refusal carries no page, got {refused:?}"
        );
        let refusal = message(&refused);
        assert!(
            refusal.contains("nextToken"),
            "case {case:?}: expected the refusal to name nextToken, got {refused:?}"
        );
        assert_ne!(
            refusal, PAGE_TOKEN_REFUSAL,
            "case {case:?}: a token this service DID mint must not be refused as one it did \
             not, got {refused:?}"
        );
        assert_eq!(
            refused["fieldList"][0]["name"].as_str(),
            Some("nextToken"),
            "case {case:?}: expected the fieldList to name nextToken, got {refused:?}"
        );
        // The whole modelled refusal shape, not the message alone: the reason a
        // refusal naming the offending member carries, which is what tells this
        // refusal of a token the service DID mint from the one it answers a
        // value it cannot read back at all with.
        assert_eq!(
            refused["reason"].as_str(),
            Some(VALIDATION_REASON_FIELD),
            "case {case:?}: expected the reason of a refusal naming a member, got {refused:?}"
        );
        assert_ne!(
            refused["reason"].as_str(),
            Some(VALIDATION_REASON_CANNOT_PARSE),
            "case {case:?}: a token this service could read back is not refused as unreadable, \
             got {refused:?}"
        );

        // The refusal changed nothing: the view still reports every entry it
        // holds, on a walk that starts again at the first of them.
        assert_eq!(
            whole_list(&router, case, &arn).await,
            left,
            "case {case:?}: the refusal must leave the stored list alone, expected {left:?}"
        );
        let (first, _) = page_of(&router, case, &arn, row.page_size, None).await;
        assert_eq!(
            first,
            left[..row.page_size.min(left.len())].to_vec(),
            "case {case:?}: expected a fresh walk to start at the first entry, got {first:?}"
        );
    }
}

/// One row of the table where only PART of the unreported tail goes, so the
/// token still has entries to report.
struct SurvivingRow {
    case: &'static str,
    entries: usize,
    page_size: usize,
    /// How many entries of the unreported tail are disassociated, counted from
    /// its end.
    tail_removed: usize,
}

#[tokio::test]
async fn a_resumed_walk_still_reports_the_unreported_entries_that_are_left() {
    let (router, engine) = emulator_with_engine();

    // The rows differ along how much of the tail survives: all but one entry
    // gone, half gone, one gone, and none gone at all.
    let rows = [
        SurvivingRow {
            case: "all of the tail but its first entry",
            entries: 5,
            page_size: 2,
            tail_removed: 2,
        },
        SurvivingRow {
            case: "half of the tail",
            entries: 6,
            page_size: 2,
            tail_removed: 2,
        },
        SurvivingRow {
            case: "one entry of the tail",
            entries: 4,
            page_size: 1,
            tail_removed: 1,
        },
        SurvivingRow {
            case: "none of the tail, over the modelled maximum",
            entries: 10,
            page_size: 4,
            tail_removed: 0,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let stored: Vec<String> = (0..row.entries)
            .map(|entry| source_arn(&format!("left-{index}-{entry}")))
            .collect();
        let arn = create_view(&router, &engine, case, &format!("left-view-{index}"), &stored).await;

        let (reported, token) = walk_pages(&router, case, &arn, row.page_size, 1).await;
        let kept = stored.len() - row.tail_removed;
        assert!(
            kept > reported.len(),
            "case {case:?}: the row must leave an unreported entry, {kept} of {} reported \
             {reported:?}",
            stored.len()
        );
        if row.tail_removed > 0 {
            disassociate(&router, case, &arn, &stored[kept..]).await;
        }

        // The entries behind the cursor that are still associated are what the
        // resumed walk reports, and it reports each of them exactly once.
        let mut collected = reported;
        let mut token = Some(token);
        let mut pages = 1;
        while let Some(resume) = token.clone() {
            let (entries, next) = page_of(&router, case, &arn, row.page_size, Some(&resume)).await;
            collected.extend(entries);
            token = next;
            pages += 1;
            assert!(
                pages <= row.entries + 2,
                "case {case:?}: the walk must terminate, got {pages} pages of {collected:?}"
            );
        }
        assert_eq!(
            collected,
            stored[..kept].to_vec(),
            "case {case:?}: expected every surviving entry exactly once in stored order, \
             got {collected:?}"
        );
    }
}

#[tokio::test]
async fn no_page_of_a_walk_over_a_shrinking_list_is_ever_empty() {
    let (router, engine) = emulator_with_engine();

    // The property, over every page size from one entry to one past the whole
    // list crossed with every slice of the list a removal may take: a 200 from
    // this read carries at least the modelled minimum, and the only other answer
    // is the modelled refusal of a cursor with nothing left behind it. A removal
    // may not empty the association, so the slice that goes always starts at or
    // after the modelled minimum.
    let stored: Vec<String> = (0..5)
        .map(|entry| source_arn(&format!("bound-{entry}")))
        .collect();

    for page_size in 1..=stored.len() + 1 {
        for removed_from in MIN_SOURCE_VIEWS_PER_VIEW..stored.len() {
            let case = format!("page size {page_size}, entries from {removed_from} removed");
            let arn = create_view(
                &router,
                &engine,
                &case,
                &format!("bound-view-{page_size}-{removed_from}"),
                &stored,
            )
            .await;

            let (first, mut token) = page_of(&router, &case, &arn, page_size, None).await;
            let mut collected = first;
            disassociate(&router, &case, &arn, &stored[removed_from..]).await;
            let left = stored[..removed_from].to_vec();

            let mut pages = 1;
            while let Some(resume) = token.clone() {
                // Either a page the model admits, or the refusal of a cursor the
                // shrunken list has nothing behind — the only two answers.
                let Some((entries, next)) =
                    page_or_refusal(&router, &case, &arn, page_size, Some(&resume)).await
                else {
                    // A walk is only refused once every entry the view still
                    // holds has been reported.
                    for entry in &left {
                        assert!(
                            collected.contains(entry),
                            "case {case:?}: {entry} is still associated but unreported in \
                             {collected:?}"
                        );
                    }
                    break;
                };
                collected.extend(entries);
                token = next;
                pages += 1;
                assert!(
                    pages <= stored.len() + 2,
                    "case {case:?}: the walk must terminate, got {pages} pages of {collected:?}"
                );
            }

            // Whatever the list lost, the walk reported every surviving entry
            // and repeated none.
            for entry in &left {
                assert!(
                    collected.contains(entry),
                    "case {case:?}: expected {entry} to be reported, got {collected:?}"
                );
            }
            let mut seen = collected.clone();
            seen.sort();
            let before = seen.len();
            seen.dedup();
            assert_eq!(
                seen.len(),
                before,
                "case {case:?}: an entry was reported more than once, got {collected:?}"
            );
        }
    }
}
