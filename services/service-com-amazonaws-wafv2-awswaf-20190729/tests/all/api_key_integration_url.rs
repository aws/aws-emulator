// SPDX-License-Identifier: CC0-1.0

//! `ListAPIKeys`' `ApplicationIntegrationURL`, end to end over the wire.
//!
//! "The CAPTCHA application integration URL, for use in your JavaScript
//! implementation" (`ListAPIKeysResponse$ApplicationIntegrationURL`) is where a
//! client loads the CAPTCHA script from. The RULE asserted here: WAF hosts that
//! integration per ACCOUNT, so the listing reports its URL on every call — whatever
//! keys the scope holds, and whatever page of them the call asked for. A client reads
//! the URL from this listing BEFORE it has a key to use with it, so an empty listing
//! carries it too.
//!
//! WHERE that URL is answered, and that the integration is served at the path it
//! names, is the sibling suite `crate::captcha_integration_endpoint`'s subject; this
//! one asserts the published FORM through that suite's own reading of it, so the two
//! cannot disagree: the address this emulator is served at, carrying the account's
//! TWELVE-character lowercase hex integration id as the single path segment with its
//! trailing slash.
//!
//! Each suite asserts that over a TABLE spanning the class: both scopes (and so both
//! endpoint regions), a scope with no keys, with one and with several, and every way
//! a call can ask for a page — no `Limit`, a `Limit` at each published bound, a
//! marker from a previous page, and a marker past the end.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::state::{SCOPE_CLOUDFRONT, SCOPE_REGIONAL};

use crate::captcha_integration_endpoint::asserted_published_form;
use crate::web_acl_lifecycle::Waf;

/// How many lowercase hex characters the integration id WAF publishes the CAPTCHA
/// integration under carries: the recorded `ApplicationIntegrationURL` carries a
/// six-byte id rendered as hex. `OutputUrl` is an unconstrained string
/// (`smithy_query(query="shape",shape="OutputUrl")`), so this width is the recorded
/// one and is spelled out here independently of the service's own constant.
const INTEGRATION_ID_LENGTH: usize = 12;

/// The address the emulator of every row here is served at, and so the address every
/// published integration URL is composed on — the one a client that read the URL out of
/// a listing then fetches it at.
const SERVED_BASE: &str = "https://127.0.0.1:38103";

/// The bounds `PaginationLimit` allows
/// (`smithy_query(query="shape",shape="PaginationLimit")` → `range 1..100`).
const MIN_PAGE_LIMIT: i64 = 1;
/// See [`MIN_PAGE_LIMIT`].
const MAX_PAGE_LIMIT: i64 = 100;

/// One `ListAPIKeys` call, as a 200.
async fn list(waf: &Waf, scope: &str, limit: Option<i64>, marker: Option<&str>) -> Value {
    let mut request = json!({ "Scope": scope });
    if let Some(limit) = limit {
        request["Limit"] = json!(limit);
    }
    if let Some(marker) = marker {
        request["NextMarker"] = json!(marker);
    }
    waf.ok("ListAPIKeys", request).await
}

/// The `ApplicationIntegrationURL` a listing reported; it must be there.
fn integration_url(page: &Value, case: &str) -> String {
    page["ApplicationIntegrationURL"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the listing must report an ApplicationIntegrationURL, got {page}")
        })
        .to_string()
}

/// The integration id a URL of the published form carries, asserting that form through
/// the sibling suite's reading of it for a call answered by an emulator served at
/// [`SERVED_BASE`].
fn asserted_integration_id(url: &str, case: &str) -> String {
    let id = asserted_published_form(url, SERVED_BASE, case);
    assert_eq!(
        id.chars().count(),
        INTEGRATION_ID_LENGTH,
        "case {case:?}: the integration id must be {INTEGRATION_ID_LENGTH} characters \
         wide, got {id:?} in {url:?}"
    );
    id
}

/// Mint `count` keys in `scope`, each over its own domain.
async fn mint_keys(waf: &Waf, scope: &str, count: usize) {
    for index in 0..count {
        waf.ok(
            "CreateAPIKey",
            json!({ "Scope": scope, "TokenDomains": [format!("host{index}.example.com")] }),
        )
        .await;
    }
}

/// Every listing carries the integration URL, composed on the address this emulator is
/// served at, for every scope and whatever the scope holds: no keys, one, or several.
#[tokio::test]
async fn every_listing_reports_the_integration_url() {
    for scope in [SCOPE_REGIONAL, SCOPE_CLOUDFRONT] {
        for keys in [0_usize, 1, 4] {
            let case = format!("{scope} with {keys} key(s)");
            // A fresh service per row, so the row's key count is the scope's.
            let waf = Waf::served_at(SERVED_BASE);
            mint_keys(&waf, scope, keys).await;

            let page = list(&waf, scope, None, None).await;
            assert_eq!(
                page["APIKeySummaries"].as_array().map(Vec::len),
                Some(keys),
                "case {case:?}: the listing must report the scope's keys, got {page}"
            );
            let url = integration_url(&page, &case);
            let id = asserted_integration_id(&url, &case);

            // The URL is the account's, not the listing's: the same value on every
            // call, and the same integration id on the listing of the other scope,
            // whose calls reach the same emulator.
            let again = integration_url(&list(&waf, scope, None, None).await, &case);
            assert_eq!(
                again, url,
                "case {case:?}: the integration URL must be the same on every call, \
                 got {again:?} after {url:?}"
            );
            let other = if scope == SCOPE_REGIONAL {
                SCOPE_CLOUDFRONT
            } else {
                SCOPE_REGIONAL
            };
            let other_url = integration_url(&list(&waf, other, None, None).await, &case);
            let other_id = asserted_integration_id(&other_url, &case);
            assert_eq!(
                other_id, id,
                "case {case:?}: the integration id is the account's, so both scopes \
                 report it, got {other_id:?} against {id:?}"
            );
        }
    }
}

/// Paging does not take the integration URL away: every page of a listing carries
/// it, at each published `Limit` bound, after a marker, and on the empty page past
/// the end.
#[tokio::test]
async fn every_page_of_a_listing_reports_the_integration_url() {
    let waf = Waf::served_at(SERVED_BASE);
    let scope = SCOPE_REGIONAL;
    mint_keys(&waf, scope, 3).await;
    let expected = integration_url(&list(&waf, scope, None, None).await, "the whole listing");

    // Walked to exhaustion one key at a time, then at the other published bound, so
    // a first page, a middle page and the terminal page are all rows.
    for limit in [MIN_PAGE_LIMIT, 2, MAX_PAGE_LIMIT] {
        let mut marker: Option<String> = None;
        let mut pages = 0_usize;
        loop {
            let case = format!("Limit {limit}, page {pages}");
            let page = list(&waf, scope, Some(limit), marker.as_deref()).await;
            assert_eq!(
                integration_url(&page, &case),
                expected,
                "case {case:?}: every page must carry the account's integration URL"
            );
            asserted_integration_id(&expected, &case);
            pages += 1;
            assert!(
                pages <= 5,
                "case {case:?}: the walk must terminate, got {page}"
            );
            match page["NextMarker"].as_str() {
                Some(next) if !next.is_empty() => marker = Some(next.to_string()),
                _ => break,
            }
        }
    }

    // A marker past every key names a position nothing follows: an empty page, which
    // still reports where the integration lives.
    let case = "a marker past the end";
    let past = list(&waf, scope, None, Some(&"9".repeat(20))).await;
    assert_eq!(
        past["APIKeySummaries"].as_array().map(Vec::len),
        Some(0),
        "case {case:?}: a marker past the end must answer an empty page, got {past}"
    );
    assert_eq!(
        integration_url(&past, case),
        expected,
        "case {case:?}: an empty page must carry the account's integration URL"
    );
}
