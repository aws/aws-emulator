// SPDX-License-Identifier: CC0-1.0

//! What `ListAWSDefaultServiceQuotas` serves a caller that names NO `MaxResults`.
//!
//! Every call here is a real `POST /` with `X-Amz-Target:
//! ServiceQuotasV20190624.ListAWSDefaultServiceQuotas` dispatched through the same
//! `MultiServiceRouter` the emulator serves with, over ONE shared engine, so what is
//! exercised is the wire behaviour.
//!
//! THE RULE: `MaxResults` documents no default ("If you do not include this parameter,
//! it defaults to a value appropriate to the operation. If additional items exist beyond
//! those included in the current response, the `NextToken` response element is present"
//! — `smithy_query(query="doc", shape="ListAWSDefaultServiceQuotasRequest",
//! member="MaxResults")`), so the page a caller that names none is served is the one this
//! listing's own recorded answers show, and for a QUOTA listing that page is BOUNDED
//! (`crate::state::QUOTA_LISTING_PAGE_SIZE`): the first page carries at most that many
//! rows, a `NextToken` follows it exactly while rows remain, and walking that chain
//! reports the published set — the same rows, in the same order, as a walk at the largest
//! page a caller may ask for.
//!
//! The rows differ along what the rule generalises over: the length of the published set
//! (none, fewer rows than the unasked page, several pages' worth, and past the largest
//! page a caller may ask for). The sibling applied-quota listing's half of the same rule
//! is pinned by `applied_quota_listing_pages.rs`, and the listings this service answers
//! WHOLE by `unasked_page_size.rs`.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use service_com_amazonaws_servicequotas_servicequotasv20190624::state::{
    MAX_PAGE_SIZE, QUOTA_LISTING_PAGE_SIZE,
};

use crate::quota_workflow::{client, emulator, walk_pages, Client};

/// The operation under test.
const OPERATION: &str = "ListAWSDefaultServiceQuotas";

/// Service codes whose published default-quota sets span the lengths the rule
/// generalises over: `app-integrations` publishes none, `iam` fewer rows than the unasked
/// page, `acm` and `lambda` several pages' worth, and `ec2` more rows than the largest
/// page a caller may ask for.
const SERVICE_CODES: &[&str] = &["app-integrations", "iam", "acm", "lambda", "ec2"];

/// The rows a response carries under `Quotas`.
fn quotas(case: &str, response: &Value) -> Vec<Value> {
    response["Quotas"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected a Quotas list, got {response}"))
        .clone()
}

/// Walk the listing of `service_code` with NO `MaxResults` on any call, returning every
/// row it yielded and the size of each page.
async fn unasked_walk(caller: &Client, service_code: &str) -> (Vec<Value>, Vec<usize>) {
    let mut rows: Vec<Value> = Vec::new();
    let mut sizes: Vec<usize> = Vec::new();
    let mut token: Option<String> = None;

    // Bounded so a listing that never reports its last page fails instead of hanging:
    // the longest published catalog, walked at the unasked page size, with headroom.
    for _ in 0..1_024 {
        let case = format!("{OPERATION} {service_code} unasked page {}", sizes.len());
        let mut body = json!({"ServiceCode": service_code});
        if let Some(resume) = &token {
            body["NextToken"] = json!(resume);
        }
        let response = caller.ok(OPERATION, body).await;
        let page = quotas(&case, &response);
        assert!(
            page.len() <= QUOTA_LISTING_PAGE_SIZE,
            "case {case}: an unasked page holds at most {QUOTA_LISTING_PAGE_SIZE} rows, got {}",
            page.len()
        );
        sizes.push(page.len());
        rows.extend(page);
        match response["NextToken"].as_str() {
            Some(resume) => token = Some(resume.to_string()),
            None => return (rows, sizes),
        }
    }
    panic!("case {OPERATION} {service_code}: the unasked walk never reported a last page");
}

/// RULE: the unasked page is bounded, a `NextToken` follows it exactly while rows remain,
/// and the unasked walk reports the published set — the same rows in the same order as a
/// walk at the largest page a caller may ask for.
#[tokio::test]
async fn an_unasked_default_quota_listing_serves_a_bounded_page() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    let mut empty = 0_usize;
    let mut under_one_page = 0_usize;
    let mut several_pages = 0_usize;
    let mut past_the_largest_asked_page = 0_usize;

    for service_code in SERVICE_CODES {
        let case = format!("{OPERATION} {service_code}");

        // The published set, as the tokens the service issues for the largest page a
        // caller may ask for yield it: the reference every assertion is against.
        let whole = walk_pages(
            &caller,
            OPERATION,
            &json!({"ServiceCode": service_code}),
            "Quotas",
            Some(MAX_PAGE_SIZE as i64),
        )
        .await;

        let first = caller
            .ok(OPERATION, json!({"ServiceCode": service_code}))
            .await;
        let page = quotas(&case, &first);
        let served = QUOTA_LISTING_PAGE_SIZE.min(whole.len());
        assert_eq!(
            page.len(),
            served,
            "case {case}: an unasked first page carries {served} of the service's {} rows, got {}",
            whole.len(),
            page.len()
        );
        assert_eq!(
            page,
            whole[..served],
            "case {case}: the unasked page must be the first rows of the published order"
        );
        assert_eq!(
            first["NextToken"].as_str().is_some(),
            served < whole.len(),
            "case {case}: a NextToken follows the unasked page exactly while rows remain \
             ({served} of {} served), got {first}",
            whole.len()
        );

        // Walking that chain, naming no page size on any call, reports the published set
        // exactly once each and in the published order.
        let (walked, sizes) = unasked_walk(&caller, service_code).await;
        assert_eq!(
            walked,
            whole,
            "case {case}: the unasked walk must report the published set of {} rows, got {}",
            whole.len(),
            walked.len()
        );
        let codes: BTreeSet<&str> = walked
            .iter()
            .filter_map(|quota| quota["QuotaCode"].as_str())
            .collect();
        assert_eq!(
            codes.len(),
            walked.len(),
            "case {case}: the unasked walk must report each QuotaCode once, got {} rows under \
             {} codes",
            walked.len(),
            codes.len()
        );
        assert_eq!(
            sizes.len(),
            whole.len().div_ceil(QUOTA_LISTING_PAGE_SIZE).max(1),
            "case {case}: {} rows at {QUOTA_LISTING_PAGE_SIZE} a page, got pages of {sizes:?}",
            whole.len()
        );

        if whole.is_empty() {
            empty += 1;
        } else if whole.len() < QUOTA_LISTING_PAGE_SIZE {
            under_one_page += 1;
        }
        if whole.len() > QUOTA_LISTING_PAGE_SIZE {
            several_pages += 1;
        }
        if whole.len() > MAX_PAGE_SIZE {
            past_the_largest_asked_page += 1;
        }
    }

    // The table must actually span the lengths the rule generalises over.
    assert!(
        empty >= 1 && under_one_page >= 1 && several_pages >= 2 && past_the_largest_asked_page >= 1,
        "case table: expected rows spanning an empty set, one under the unasked page, ones over \
         it and one past {MAX_PAGE_SIZE}, got {empty}, {under_one_page}, {several_pages} and \
         {past_the_largest_asked_page}"
    );
}

/// RULE, the other half: a caller that DOES name a page size gets exactly that page, and
/// the set it walks is the one the unasked walk reports — the default page bounds what is
/// served, never which rows are published.
#[tokio::test]
async fn an_asked_page_size_yields_the_same_published_set() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");

    for service_code in SERVICE_CODES {
        let (unasked, _) = unasked_walk(&caller, service_code).await;
        // Page sizes that divide none of these sets evenly, plus both published bounds of
        // the modelled `MaxResults` @range 1..100.
        for size in [1_i64, 7, 63, MAX_PAGE_SIZE as i64] {
            if size == 1 && unasked.len() > MAX_PAGE_SIZE {
                // A one-row walk of a catalog of hundreds is covered by the other sizes.
                continue;
            }
            let paged = walk_pages(
                &caller,
                OPERATION,
                &json!({"ServiceCode": service_code}),
                "Quotas",
                Some(size),
            )
            .await;
            assert_eq!(
                paged,
                unasked,
                "case {OPERATION} {service_code} MaxResults={size}: paging must yield the one \
                 published set of {} rows, got {}",
                unasked.len(),
                paged.len()
            );
        }
    }
}
