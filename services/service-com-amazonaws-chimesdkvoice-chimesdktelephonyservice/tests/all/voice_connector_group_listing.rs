// SPDX-License-Identifier: CC0-1.0

//! Listing the Voice Connector GROUPS, end to end over the wire.
//!
//! One rule: the listing reports the groups the store HOLDS, each projected exactly as a read
//! of that group reports it, in one stable order, cut into pages no longer than the requested
//! page size and resumed by the opaque token the previous page handed back — and it writes
//! nothing, so a group appears in it from its create until its delete and never afterwards.
//!
//! The rows differ along the dimensions the rule generalises over: how many groups the store
//! holds (none, one, several), how large a page is asked for (both published `MaxResults`
//! bounds and values between them), how much routing a group carries (none, one item, the
//! documented per-group maximum, with priorities stated and defaulted), and whether the store
//! last saw a create, an update or a delete.
//!
//! The harness is the sibling suites' (`crate::voice_connector_lifecycle` and
//! `crate::voice_connector_group_deletion`): one shared engine, the service, and the router
//! dispatching signed restJson1 requests to it, so routing, deserialization, the modelled
//! constraints, the handler and the response envelope are all exercised.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use crate::voice_connector_group_deletion::{
    create_group, fetch_group, seed_connectors, BAD_REQUEST_CODE, CALL_DISTRIBUTION_TYPES,
};
use crate::voice_connector_lifecycle::{call, emulator, MODELLED_RULE_CLASS};

/// The error class a refusal only this service can state is answered under
/// (`smithy_query(query="operation", operation="ListVoiceConnectorGroups")` lists
/// `BadRequestException`, `@httpError 400`).
const BAD_REQUEST_CLASS: &str = "BadRequestException";

/// The page sizes every walk below is driven at: the published `MaxResults` bounds (1 and
/// 100, per `smithy_query(query="operation", operation="ListVoiceConnectorGroups")`) and two
/// values between them.
const PAGE_SIZES: [usize; 4] = [1, 2, 3, 100];

/// The body of the `n`th seeded group: the routing it carries cycles through none, one item
/// with a defaulted priority, two items with stated priorities and the three the model
/// documents as the per-group maximum, so the listing is asked to project every form.
fn seed_group_body(n: usize, connectors: &[String]) -> Value {
    let name = format!("listed-group-{n}");
    match n % 4 {
        0 => json!({ "Name": name }),
        1 => json!({
            "Name": name,
            "VoiceConnectorItems": [{ "VoiceConnectorId": connectors[0] }],
        }),
        2 => json!({
            "Name": name,
            "CallDistributionType": CALL_DISTRIBUTION_TYPES[0],
            "VoiceConnectorItems": [
                { "VoiceConnectorId": connectors[0], "Priority": 2 },
                { "VoiceConnectorId": connectors[1], "Priority": 1 },
            ],
        }),
        _ => json!({
            "Name": name,
            "CallDistributionType": CALL_DISTRIBUTION_TYPES[1],
            "VoiceConnectorItems": [
                { "VoiceConnectorId": connectors[0], "Priority": 3 },
                { "VoiceConnectorId": connectors[1], "Priority": 2 },
                { "VoiceConnectorId": connectors[2], "Priority": 1 },
            ],
        }),
    }
}

/// Walk the whole listing at `page_size` and hand back the groups it reported, in the order
/// it reported them. Asserts the per-page invariants on the way: 200, a list, no page longer
/// than asked for, and a walk that terminates.
async fn walk(router: &MultiServiceRouter, case: &str, page_size: usize) -> Vec<Value> {
    let mut seen: Vec<Value> = Vec::new();
    let mut next_token: Option<String> = None;
    let mut pages = 0_usize;
    loop {
        pages += 1;
        assert!(
            pages <= seen.len() + 2,
            "case {case:?}: the paged walk did not terminate after {pages} pages"
        );
        let mut query = format!("?max-results={page_size}");
        if let Some(token) = next_token.as_deref() {
            query.push_str(&format!("&next-token={token}"));
        }
        let reply = call(router, "GET", &format!("/voice-connector-groups{query}"), None).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected HTTP 200, got {} with body {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        let body = reply.json(case);
        let page = body["VoiceConnectorGroups"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?}: VoiceConnectorGroups is not a list: {body}")
            })
            .clone();
        assert!(
            page.len() <= page_size,
            "case {case:?}: expected at most {page_size} per page, got {}",
            page.len()
        );
        seen.extend(page);
        next_token = body["NextToken"].as_str().map(str::to_string);
        if next_token.is_none() {
            break;
        }
    }
    seen
}

/// The ids of the groups `listed` reports, with a panic naming the case for one that carries
/// no id.
fn ids_of(case: &str, listed: &[Value]) -> Vec<String> {
    listed
        .iter()
        .map(|group| {
            group["VoiceConnectorGroupId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a listed group has no id: {group}"))
                .to_string()
        })
        .collect()
}

/// RULE: a paged walk reports every stored group exactly once, in one order that does not
/// depend on how the pages were cut, and each entry is the projection a read of that group
/// reports.
#[tokio::test]
async fn a_paged_listing_yields_every_group_exactly_once() {
    // Store sizes around and above the smaller page sizes, including the empty store.
    for store_size in [0_usize, 1, 2, 5] {
        let case_store = format!("{store_size} groups");
        let router = emulator();
        let connectors = seed_connectors(&router, 3).await;

        let mut expected: BTreeSet<String> = BTreeSet::new();
        for n in 0..store_size {
            let (id, _created) = create_group(
                &router,
                &case_store,
                seed_group_body(n, &connectors),
            )
            .await;
            expected.insert(id);
        }

        let mut reference_order: Option<Vec<String>> = None;
        for page_size in PAGE_SIZES {
            let case = format!("{case_store} paged by {page_size}");
            let listed = walk(&router, &case, page_size).await;
            let ids = ids_of(&case, &listed);

            let unique: BTreeSet<String> = ids.iter().cloned().collect();
            assert_eq!(
                unique.len(),
                ids.len(),
                "case {case:?}: the walk reported {} groups but only {} distinct ones",
                ids.len(),
                unique.len()
            );
            assert_eq!(
                unique, expected,
                "case {case:?}: the walk reported {unique:?}, expected {expected:?}"
            );

            // The order is the store's, not the page size's.
            match reference_order.as_ref() {
                None => reference_order = Some(ids.clone()),
                Some(first) => assert_eq!(
                    &ids, first,
                    "case {case:?}: the walk's order changed with the page size: {ids:?} vs {first:?}"
                ),
            }

            // Each entry is the stored record, identical to what a read reports.
            for group in &listed {
                let id = group["VoiceConnectorGroupId"].as_str().unwrap_or_default();
                assert_eq!(
                    group,
                    &fetch_group(&router, &case, id).await,
                    "case {case:?}: listed group {id} differs from its read-back"
                );
            }
        }
    }
}

/// RULE (the write half): the listing follows the store — a group a create added is listed, an
/// update's new routing is what the listing reports, and a group a delete removed is listed no
/// more, while the groups beside it are untouched.
#[tokio::test]
async fn the_listing_follows_creates_updates_and_deletes() {
    let router = emulator();
    let connectors = seed_connectors(&router, 3).await;

    // Three groups whose routing differs: the documented maximum, one item, and none.
    let (busy, _) = create_group(
        &router,
        "the group whose routing is rewritten",
        seed_group_body(3, &connectors),
    )
    .await;
    let (single, _) = create_group(&router, "the group kept as it is", seed_group_body(1, &connectors))
        .await;
    let (empty, _) = create_group(&router, "the group deleted first", seed_group_body(0, &connectors))
        .await;

    let case = "three groups created";
    let listed = walk(&router, case, 2).await;
    let ids: BTreeSet<String> = ids_of(case, &listed).into_iter().collect();
    assert_eq!(
        ids,
        BTreeSet::from([busy.clone(), single.clone(), empty.clone()]),
        "case {case:?}: expected every created group to be listed, got {ids:?}"
    );

    // An update REPLACES the routing, and the listing reports the replacement.
    let rewritten = json!({
        "Name": "routing-rewritten",
        "CallDistributionType": CALL_DISTRIBUTION_TYPES[0],
        "VoiceConnectorItems": [
            { "VoiceConnectorId": connectors[2], "Priority": 11 },
            { "VoiceConnectorId": connectors[0], "Priority": 22 },
        ],
    });
    let case = "the routing is rewritten";
    let updated = call(
        &router,
        "PUT",
        &format!("/voice-connector-groups/{busy}"),
        Some(rewritten),
    )
    .await;
    assert_eq!(
        updated.status, 202,
        "case {case:?}: expected HTTP 202, got {} with body {:?}",
        updated.status,
        String::from_utf8_lossy(&updated.body)
    );
    let expected_group = updated.json(case)["VoiceConnectorGroup"].clone();
    let listed = walk(&router, case, 1).await;
    let reported = listed
        .iter()
        .find(|group| group["VoiceConnectorGroupId"] == json!(busy))
        .unwrap_or_else(|| panic!("case {case:?}: the updated group is not listed: {listed:?}"));
    assert_eq!(
        reported, &expected_group,
        "case {case:?}: the listing reports {reported} rather than the update's answer"
    );

    // A delete UNLISTS the group, at every page size, and leaves the others listed.
    let case = "the empty group is deleted";
    let deleted = call(
        &router,
        "DELETE",
        &format!("/voice-connector-groups/{empty}"),
        None,
    )
    .await;
    assert_eq!(
        deleted.status, 204,
        "case {case:?}: expected HTTP 204, got {} with body {:?}",
        deleted.status,
        String::from_utf8_lossy(&deleted.body)
    );
    for page_size in PAGE_SIZES {
        let case = format!("{case} (paged by {page_size})");
        let ids: BTreeSet<String> = ids_of(&case, &walk(&router, &case, page_size).await)
            .into_iter()
            .collect();
        assert_eq!(
            ids,
            BTreeSet::from([busy.clone(), single.clone()]),
            "case {case:?}: expected the deleted group to be unlisted, got {ids:?}"
        );
    }

    // ... and so does the last one, down to the empty listing.
    for group in [&busy, &single] {
        let case = format!("group {group} emptied and deleted");
        let emptied = call(
            &router,
            "PUT",
            &format!("/voice-connector-groups/{group}"),
            Some(json!({ "Name": "about-to-go", "VoiceConnectorItems": [] })),
        )
        .await;
        assert_eq!(
            emptied.status, 202,
            "case {case:?}: expected HTTP 202 from the emptying update, got {}",
            emptied.status
        );
        let gone = call(
            &router,
            "DELETE",
            &format!("/voice-connector-groups/{group}"),
            None,
        )
        .await;
        assert_eq!(
            gone.status, 204,
            "case {case:?}: expected HTTP 204 from the delete, got {} with body {:?}",
            gone.status,
            String::from_utf8_lossy(&gone.body)
        );
    }
    let case = "every group deleted";
    let listed = walk(&router, case, 100).await;
    assert!(
        listed.is_empty(),
        "case {case:?}: expected an empty listing, got {listed:?}"
    );
}

/// RULE (the refusal half): a page size outside the modelled range is refused 400 by the
/// layer that owns the modelled rule, a resumption token this listing never issued is refused
/// 400 with the error this operation's own model declares, and a value ON a published bound is
/// accepted.
#[tokio::test]
async fn a_page_size_or_token_outside_the_rule_is_refused() {
    let router = emulator();
    let connectors = seed_connectors(&router, 2).await;
    for n in 0..2 {
        create_group(&router, "seed", seed_group_body(n, &connectors)).await;
    }

    // A token the CONNECTOR listing issued is not one the GROUP listing issued: the two page
    // over different resources, so neither accepts the other's token.
    let connector_page = call(&router, "GET", "/voice-connectors?max-results=1", None).await;
    let foreign_token = connector_page.json("a connector listing's token")["NextToken"]
        .as_str()
        .expect("the connector listing hands back a token with two connectors stored")
        .to_string();

    let modelled: [(&str, String); 2] = [
        (
            "MaxResults one below the minimum",
            "?max-results=0".to_string(),
        ),
        (
            "MaxResults one above the maximum",
            "?max-results=101".to_string(),
        ),
    ];
    for (case, query) in modelled {
        let reply = call(
            &router,
            "GET",
            &format!("/voice-connector-groups{query}"),
            None,
        )
        .await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        assert_eq!(
            reply.error_code(case),
            MODELLED_RULE_CLASS,
            "case {case:?}: expected {MODELLED_RULE_CLASS}, got {:?}",
            reply.error_code(case)
        );
    }

    // Only the service can tell a token it issued from one it did not, so it refuses those
    // under the error its own model declares.
    let service_refused: [(&str, String); 4] = [
        ("a token that is not even hex", "not-a-token".to_string()),
        ("hex that decodes to something else", "6e6f7065".to_string()),
        ("a token of another listing", foreign_token),
        (
            "a bare group id passed as a token",
            "abcdef0123456789abcde".to_string(),
        ),
    ];
    for (case, token) in service_refused {
        let reply = call(
            &router,
            "GET",
            &format!("/voice-connector-groups?next-token={token}"),
            None,
        )
        .await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        assert_eq!(
            reply.error_code(case),
            BAD_REQUEST_CLASS,
            "case {case:?}: expected {BAD_REQUEST_CLASS}, got {:?}",
            reply.error_code(case)
        );
        let body = reply.json(case);
        assert_eq!(
            body["Code"],
            json!(BAD_REQUEST_CODE),
            "case {case:?}: expected the {BAD_REQUEST_CODE} code, got {body}"
        );
    }

    // The published bounds themselves, and an absent page size, are ACCEPTED.
    for (case, query) in [
        ("MaxResults at the minimum", "?max-results=1"),
        ("MaxResults at the maximum", "?max-results=100"),
        ("no MaxResults at all", ""),
        ("an empty next-token", "?next-token="),
    ] {
        let reply = call(
            &router,
            "GET",
            &format!("/voice-connector-groups{query}"),
            None,
        )
        .await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected HTTP 200, got {} with body {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        assert!(
            reply.json(case)["VoiceConnectorGroups"].is_array(),
            "case {case:?}: expected a list of groups, got {}",
            reply.json(case)
        );
    }
}
