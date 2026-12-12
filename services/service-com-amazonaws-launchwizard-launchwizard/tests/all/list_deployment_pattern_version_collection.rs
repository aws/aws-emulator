// SPDX-License-Identifier: CC0-1.0

//! WHICH collection one call of `ListDeploymentPatternVersions` passes over — driven over
//! HTTP through the same router the production emulator serves with (the harness in
//! `tests/all/harness.rs`).
//!
//! The rule under test: a call passes over the catalogue's PUBLISHED VERSION COLLECTION —
//! one entry per version of every deployment pattern of every catalogue entry — and
//! `@paginated`'s `pageSize` (`maxResults`) bounds how many entries of that collection ONE
//! call examines, out of which the page reports the ones the request selects. So the
//! listing a request scopes to one pattern takes as many calls as that collection and the
//! page size decide, not as that pattern's own line does; a call whose pass fell on entries
//! of other patterns reports none of the request's own and hands back its continuation all
//! the same; and across the pass the request's own line comes back once each, in order.
//! What a client can check, and what this suite asserts over every `(workload, pattern)`
//! pair the catalogue holds crossed with several page sizes:
//!
//! * the number of calls a listing takes is ceil(published entries / maxResults) — the
//!   SAME count for every pair, which is what says the pass is over one collection rather
//!   than over each pattern's line;
//! * a call that examines entries of other patterns only reports no entry and still hands
//!   back a continuation, and the pass still reports the request's line once each, in
//!   order;
//! * every entry of every page carries the workload and the pattern the request named, and
//!   a filter narrows that same line — several patterns publish the same version NAMES, so
//!   the pair is what tells two versions apart;
//! * the three identifiers of each listed version route to it through the model's `read`.
//!
//! `tests/all/list_deployment_pattern_version_page_scope.rs` asserts WHEN a token comes
//! back; what belongs here is the collection the page scope is applied to.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::deployment_pattern_versions::get_version;
use crate::deployment_update::every_pattern;
use crate::harness::{one_page, walk_page_list, Harness};
use crate::list_deployment_pattern_version_page_scope::{
    list_body, names, update_from, value_that_selects_nothing, version_name, with, ITEMS, PATH,
};

/// `MaxWorkloadResults` is `@range(min: 1, max: 100)`, so this is the largest page the
/// shape allows — a call that examines that many entries of the published collection.
const WHOLE_LINE: usize = 100;

/// The members `DeploymentPatternVersionDataSummary` declares that identify the resource
/// (`smithy_query(query="shape", shape="DeploymentPatternVersionDataSummary")`), in the
/// order the resource's identifiers name them.
const IDENTIFYING_MEMBERS: &[&str] = &[
    "workloadName",
    "deploymentPatternName",
    "deploymentPatternVersionName",
];

/// How many calls a pass over `total` entries takes at `page_size`.
fn calls(total: usize, page_size: usize) -> usize {
    total.div_ceil(page_size).max(1)
}

/// Every `(workload, pattern)` pair the catalogue holds with the version line it
/// publishes, read off the call that names no page size — which passes over the whole
/// collection and so reports the pair's line whole.
async fn published_lines(harness: &Harness) -> Vec<(String, String, Vec<String>)> {
    let mut lines = Vec::new();
    for (workload, pattern) in every_pattern(harness).await {
        let case = format!("{workload}/{pattern}");
        let (line, token) = one_page(harness, &case, PATH, list_body(&workload, &pattern), ITEMS).await;
        assert!(
            token.is_none(),
            "case {case:?}: a call that passes over the whole collection must hand back no \
             token, got {token:?}"
        );
        let published = names(&case, &line);
        assert!(
            published.len() > 1,
            "case {case:?}: the pattern must publish more than one version for a page size to \
             bound the line, got {published:?}"
        );
        lines.push((workload, pattern, published));
    }
    lines
}

#[tokio::test]
async fn one_call_passes_over_the_catalogues_published_version_collection() {
    let harness = Harness::new();
    // One row per (workload, pattern) pair the catalogue holds, so the rule is asserted
    // wherever in the catalogue the request points — including the pairs whose versions
    // the catalogue publishes last.
    let lines = published_lines(&harness).await;
    // The collection a call passes over: one entry per published version of every pattern
    // of every catalogue entry.
    let published_entries: usize = lines.iter().map(|(_, _, line)| line.len()).sum();
    for (workload, pattern, published) in &lines {
        let base = list_body(workload, pattern);
        let case = format!("{workload}/{pattern}");

        // Page sizes the rule generalises over: one entry a call, a few, the pattern's
        // own line and the shape's ceiling.
        for page_size in [1usize, 2, published.len(), WHOLE_LINE] {
            let case = format!("{case} at maxResults {page_size}");
            let pages =
                walk_page_list(&harness, &case, PATH, &base, ITEMS, &[Some(page_size)]).await;
            // The collection is the catalogue's published versions, so the call count is
            // decided by THAT collection and the page size — the same count whichever
            // pair the request scopes the listing to.
            assert_eq!(
                pages.len(),
                calls(published_entries, page_size),
                "case {case:?}: a pass over {published_entries} published entries at \
                 {page_size} a call takes {} calls, got {}",
                calls(published_entries, page_size),
                pages.len()
            );
            // A call that examined entries of other patterns only reports none of the
            // request's own, and says the pass is unfinished all the same.
            if page_size < published_entries {
                let passed_over = pages
                    .iter()
                    .filter(|page| page.items.is_empty() && page.token.is_some())
                    .count();
                assert!(
                    passed_over > 0,
                    "case {case:?}: a pass of {} calls over {published_entries} entries must \
                     include a call that reports none of this pattern's {} versions and \
                     continues",
                    pages.len(),
                    published.len()
                );
            }
            let reported: Vec<Value> = pages.into_iter().flat_map(|page| page.items).collect();
            let walked = names(&case, &reported);
            assert_eq!(
                &walked, published,
                "case {case:?}: the pass must report the pattern's own line once each, in \
                 order, got {walked:?}"
            );
            // Every entry is a version OF THE PAIR the request named.
            for summary in &reported {
                assert_eq!(
                    (
                        summary["workloadName"].as_str(),
                        summary["deploymentPatternName"].as_str()
                    ),
                    (Some(workload.as_str()), Some(pattern.as_str())),
                    "case {case:?}: a page carried an entry of another pattern: {summary}"
                );
            }
        }

        // A filter narrows the line it is applied to and nothing else: the narrowed
        // selection is a subset of this pattern's own versions.
        let nothing = value_that_selects_nothing(&harness, &case, &base).await;
        for (label, value) in [
            (
                "the oldest published version",
                published.last().cloned().expect("a published version"),
            ),
            ("a version the pattern does not publish", nothing),
        ] {
            let case = format!("{case}, filtered from {label}");
            let body = with(&base, "filters", update_from(&value));
            let (selected, _) = one_page(&harness, &case, PATH, body, ITEMS).await;
            for summary in &selected {
                let name = version_name(&case, summary);
                assert!(
                    published.contains(&name),
                    "case {case:?}: the filter reported {name:?}, which this pattern does not \
                     publish: {summary}"
                );
            }
        }
    }
}

#[tokio::test]
async fn each_listed_versions_identifiers_route_to_it_through_the_models_read() {
    let harness = Harness::new();
    // Which patterns publish each version NAME, so the rows below reach the names several
    // patterns share — the case a collection pooled across patterns, or a cursor built
    // without the pair, would get wrong.
    let mut holders: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (workload, pattern) in every_pattern(&harness).await {
        let case = format!("{workload}/{pattern}");
        let (line, _) = one_page(&harness, &case, PATH, list_body(&workload, &pattern), ITEMS).await;
        for summary in &line {
            let name = version_name(&case, summary);
            let case = format!("{case}@{name}");
            // The listing reports each member the resource is identified by, as the
            // request's own identifiers — nothing is reported as a version of some other
            // pattern, and nothing is left for the client to infer.
            for member in IDENTIFYING_MEMBERS {
                assert!(
                    summary[*member].is_string(),
                    "case {case:?}: a listed version must report {member}, got {summary}"
                );
            }
            // Those three identifiers are what the model's `read` takes, and they route
            // to the version the listing reported: the two views are one record. (Both
            // are projected from one place in the crate, so what this row exercises is
            // the ROUTING of the identifiers, not agreement between two independent
            // readers.)
            let read = get_version(&harness, &case, &workload, &pattern, &name).await;
            assert_eq!(
                summary, &read,
                "case {case:?}: the identifiers must read back the version the listing \
                 reported, got {read}"
            );
            holders
                .entry(name)
                .or_default()
                .insert(format!("{workload}/{pattern}"));
        }
    }
    // The catalogue publishes at least one version name under several patterns, so the
    // rows above really did exercise a name that identifies nothing on its own.
    let shared = holders
        .values()
        .filter(|holders| holders.len() > 1)
        .count();
    assert!(
        shared > 0,
        "the catalogue must publish one version name under several patterns for this rule to \
         have a row, got {holders:?}"
    );
}
