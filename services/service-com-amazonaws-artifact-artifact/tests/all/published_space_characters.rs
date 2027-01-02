// SPDX-License-Identifier: CC0-1.0

//! The SPACE CHARACTERS of a published catalog string belong to the ENTRY that publishes it.
//!
//! RULE: a report's `name` and `description` are reported as the exact Unicode text its
//! publisher published, the space characters inside them included, so the spacing of one
//! entry's text is never folded onto another entry's spelling or onto an ASCII lookalike.
//! Nothing in the model asks for a normalisation: `ReportSummary$description` targets
//! `LongStringAttribute`, whose `@pattern ^[^<>]*$` excludes `<` and `>` and nothing else, and
//! the `@pattern` on the `ShortStringAttribute` a title targets bounds what a REQUEST may send
//! rather than what the catalog publishes
//! (`smithy_query(query="shape",shape="LongStringAttribute,ShortStringAttribute")`).
//!
//! `published_text_encoding.rs` pins the CODE POINTS of each string whose publication the
//! corpus discloses, id by id, and holds one class's two spellings of one sentence apart. What
//! neither can say, because both have to name the row first, is the rule that catches a row
//! whose text is folded on one side only. This suite states that as an INVARIANT over a whole
//! publication class, naming no id and writing out no published sentence: the class is picked
//! out by its published `series` member — so a row added to it is covered without this file
//! being edited — and what is asserted is that the spacing is a property of the ENTRY and
//! shows in BOTH of its members at once. The separator an entry's title carries before the
//! product evaluated is the separator its description carries around the template's name, so
//! folding either member leaves the entry disagreeing with itself, whichever entry it is.
//!
//! A guard beside it keeps the coupling from holding vacuously: the class really does publish
//! some of its entries with U+00A0 and some with the ASCII space, so neither spelling may be
//! served to all of them. Asserted at several page sizes, because a spacing is not a property
//! of a page.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::harness::{emulator, page_size_case, walk_reports};

/// U+00A0 NO-BREAK SPACE: the space character a published string carries where its publisher
/// asked a renderer not to break the line.
const NO_BREAK_SPACE: char = '\u{a0}';

/// The `series` the accessibility-conformance class publishes under, as the recorded catalog
/// entries of that class carry it — `series` is "Series for the report resource"
/// (`smithy_query(query="shape",shape="ReportSummary")`), so it is the published member that
/// says which class an entry belongs to.
const CLASS_SERIES: &str = "ACR";

/// The page sizes the enumeration is walked at: the unpaged call, the floor of
/// `MaxResultsAttribute`'s `@range(min: 1, max: 300)`, a size that cuts the class across
/// pages, and its ceiling.
const PAGE_SIZES: &[Option<i32>] = &[None, Some(1), Some(3), Some(300)];

/// `ShortStringAttribute`'s published maximum: `@length(min: 1, max: 256)`.
const NAME_MAX: usize = 256;

/// `LongStringAttribute`'s published maximum: `@length(min: 1, max: 2048)`.
const DESCRIPTION_MAX: usize = 2048;

/// The text member `member` of one reported entry.
fn member_of(case: &str, entry: &Value, member: &str) -> String {
    entry[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a catalog entry reports {member}, got {entry:?}"))
        .to_string()
}

/// Every entry of the accessibility-conformance class in one walk of the enumeration.
fn class_entries(case: &str, entries: &[(usize, Value)]) -> Vec<Value> {
    let found: Vec<Value> = entries
        .iter()
        .map(|(_, summary)| summary)
        .filter(|summary| summary["series"].as_str() == Some(CLASS_SERIES))
        .cloned()
        .collect();
    assert!(
        found.len() >= 2,
        "case {case:?}: the catalog publishes a class of at least two reports under series \
         {CLASS_SERIES:?}, for the rule to be checkable across two entries, got {} of {}",
        found.len(),
        entries.len()
    );
    found
}

/// RULE at its sharpest, and the one a folding cannot survive: the spacing belongs to the
/// ENTRY, so the separator an entry's TITLE carries before the product evaluated is the
/// separator its DESCRIPTION carries around the template's name. An entry whose description
/// were folded onto the class's ASCII-spaced text would keep the publisher's separator in its
/// title and so disagree with itself here, whichever entry it is — and the guard at the end
/// keeps that from being satisfied by a class served entirely in one spelling.
#[tokio::test]
async fn an_entry_s_title_and_description_carry_one_published_spacing() {
    let router = emulator();

    for size in PAGE_SIZES {
        let case = format!("one entry, one spacing, {}", page_size_case(*size));
        let entries = walk_reports(&router, &case, *size).await;
        let class = class_entries(&case, &entries);

        let mut titles: BTreeSet<String> = BTreeSet::new();
        let mut no_break_entries = 0usize;
        for entry in &class {
            let id = member_of(&case, entry, "id");
            let name = member_of(&case, entry, "name");
            let description = member_of(&case, entry, "description");
            assert!(
                (1..=NAME_MAX).contains(&name.chars().count()),
                "case {case:?}: {id} name targets ShortStringAttribute (@length 1..256), got \
                 {name:?}"
            );
            assert!(
                (1..=DESCRIPTION_MAX).contains(&description.chars().count())
                    && !description.contains('<')
                    && !description.contains('>'),
                "case {case:?}: {id} description targets LongStringAttribute (@length \
                 1..2048, @pattern ^[^<>]*$), got {description:?}"
            );
            assert!(
                titles.insert(name.clone()),
                "case {case:?}: a title names one report, got {name:?} twice"
            );

            let titled_no_break = name.contains(NO_BREAK_SPACE);
            let described_no_break = description.contains(NO_BREAK_SPACE);
            assert_eq!(
                titled_no_break, described_no_break,
                "case {case:?}: {id} is published with ONE spacing, so its title and its \
                 description carry U+00A0 together or neither, got {titled_no_break} in \
                 {name:?} against {described_no_break} in {description:?}"
            );
            if titled_no_break {
                no_break_entries += 1;
            }
        }

        // The coupling above is a claim about the catalog only if the class really publishes
        // both spacings: a class served entirely in one of them would satisfy it vacuously.
        assert!(
            no_break_entries >= 1 && no_break_entries < class.len(),
            "case {case:?}: the class publishes its text both with U+00A0 and with the ASCII \
             space, so some but not all of its {} entries carry U+00A0, got \
             {no_break_entries}",
            class.len()
        );
    }
}
