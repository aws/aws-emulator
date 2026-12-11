// SPDX-License-Identifier: CC0-1.0

//! `ListMulticastGroups`, end to end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch`
//! with a signed `http::Request` — so what is asserted is what an SDK client sees, not
//! a handler return value.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded
//! request:
//!
//! * paging enumerates every stored group exactly once, in one stable order, whatever
//!   the page size — and mints a `NextToken` only while a further page exists;
//! * the list projects the SAME persisted record the group's own reader returns, so
//!   every member `MulticastGroup` carries agrees with `GetMulticastGroup`, before and
//!   after an update that rewrites only some of them;
//! * a delete is observable through this reader too, so a removed group leaves the list
//!   and every other one stays;
//! * listing is a read: it leaves the group's own reader answering exactly what it did
//!   before;
//! * a `NextToken` this service did not issue is refused, and the published `MaxResults`
//!   ceiling is enforced one past its bound.
//!
//! The wire harness is the one the sibling suites already have: `tests/all/*.rs` are
//! modules of ONE test target, so `call`, `error_code` and `router` are shared from
//! there rather than copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The ONE wire harness this crate's suites share.
use super::destination_and_wireless_device_lifecycle::{call, error_code, router};
use super::multicast_group_lifecycle::get_group;

/// `MaxResults`' published range on `ListMulticastGroups`.
/// Source: `smithy_query(query="operation", operation="ListMulticastGroups")`.
const MAX_RESULTS_MIN: i64 = 0;
const MAX_RESULTS_MAX: i64 = 250;

/// How many groups the paging cases enumerate.
const STORED: usize = 6;

async fn create_group(router: &MultiServiceRouter, body: Value) -> (StatusCode, Value) {
    call(router, Method::POST, "/multicast-groups", Some(body)).await
}

/// Every entry the list serves, walked page by page at `max_results` (0 meaning "no
/// caller-supplied page size"), plus the number of pages it took.
async fn walk(router: &MultiServiceRouter, max_results: i64) -> (Vec<Value>, usize) {
    let mut entries = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut uri = format!("/multicast-groups?maxResults={max_results}");
        if let Some(token) = &token {
            uri.push_str(&format!("&nextToken={token}"));
        }
        let (status, body) = call(router, Method::GET, &uri, None).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case maxResults={max_results}: expected 200, got {status} {body}"
        );
        pages += 1;
        let page = body["MulticastGroupList"]
            .as_array()
            .unwrap_or_else(|| panic!("case maxResults={max_results}: no list in {body}"));
        if max_results > 0 {
            assert!(
                page.len() <= max_results as usize,
                "case maxResults={max_results}: a page returned {} entries",
                page.len()
            );
        }
        entries.extend(page.iter().cloned());
        token = body["NextToken"].as_str().map(str::to_string);
        if token.is_none() {
            return (entries, pages);
        }
        assert!(
            pages <= STORED + 2,
            "case maxResults={max_results}: pagination did not terminate"
        );
    }
}

/// The `Id` of every entry the list serves, at one page size.
async fn walk_ids(router: &MultiServiceRouter, max_results: i64) -> (Vec<String>, usize) {
    let (entries, pages) = walk(router, max_results).await;
    let ids = entries
        .iter()
        .map(|entry| {
            entry["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("case maxResults={max_results}: no Id in {entry}"))
                .to_string()
        })
        .collect();
    (ids, pages)
}

/// Paging serves every stored group exactly once, in the same order, at every page size
/// — including the published bounds of `MaxResults`.
#[tokio::test]
async fn paging_serves_every_multicast_group_exactly_once() {
    let router = router();
    let mut created: Vec<String> = Vec::new();
    for index in 0..STORED {
        let (status, body) = create_group(
            &router,
            json!({
                "Name": format!("Listed{index}"),
                "LoRaWAN": { "RfRegion": "US915", "DlClass": "ClassB" },
            }),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {index}: expected 201, got {status} {body}"
        );
        created.push(body["Id"].as_str().expect("an Id").to_string());
    }
    // The list walks one stable id order, which is the order the store keys them in.
    created.sort();

    for max_results in [
        MAX_RESULTS_MIN,
        1,
        2,
        STORED as i64 - 1,
        STORED as i64,
        STORED as i64 + 1,
        MAX_RESULTS_MAX,
    ] {
        let (ids, pages) = walk_ids(&router, max_results).await;
        assert_eq!(
            ids, created,
            "case maxResults={max_results}: expected every group exactly once in id \
             order, got {ids:?}"
        );
        let expected_pages = if max_results == 0 {
            1
        } else {
            STORED.div_ceil(max_results as usize)
        };
        assert_eq!(
            pages, expected_pages,
            "case maxResults={max_results}: expected {expected_pages} page(s), took {pages}"
        );
    }
}

/// One stored group: the members the create carried, so the projection is asserted over
/// both presence states of the only optional member the list shape carries (`Name`) and
/// over several LoRaWAN configurations.
struct Case {
    case: &'static str,
    /// The create body, whose `LoRaWAN` member is required by the model.
    body: Value,
    /// What `UpdateMulticastGroup` later rewrites, if anything.
    patch: Option<Value>,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "every-member",
            body: json!({
                "Name": "Projected_1",
                "Description": "the whole member set",
                "LoRaWAN": {
                    "RfRegion": "EU868",
                    "DlClass": "ClassC",
                    "DefaultSessionParameters": { "DlDr": 5, "DlFreq": 869_525_000 },
                },
            }),
            // A rename alone: the list must report the new name.
            patch: Some(json!({ "Name": "Projected_1_renamed" })),
        },
        Case {
            case: "no-name",
            body: json!({
                "Description": "no name at all",
                "LoRaWAN": { "RfRegion": "AS923-1", "DlClass": "ClassB" },
            }),
            // A description patch alone: the entry's `Name` must stay absent.
            patch: Some(json!({ "Description": "described after the fact" })),
        },
        Case {
            case: "lorawan-empty",
            body: json!({ "Name": "Projected_3", "LoRaWAN": {} }),
            patch: None,
        },
        Case {
            case: "name-only",
            body: json!({ "Name": "Projected_4", "LoRaWAN": { "RfRegion": "US915" } }),
            // A name the patch empties: the list reports what the store holds.
            patch: Some(json!({ "Name": "Projected_4_renamed", "Description": "re-described" })),
        },
    ]
}

/// The members `MulticastGroup` (the list entry) and `GetMulticastGroup` share, so the
/// list's projection is asserted against the group's own reader rather than against a
/// value written out by hand.
/// Source: `smithy_query(query="shape", shape="MulticastGroup")`.
const SHARED_MEMBERS: &[&str] = &["Id", "Arn", "Name"];

/// Every member the list shape does NOT carry, so an entry reports exactly the three
/// members the model gives it and nothing the group's full reader owns.
/// Source: `smithy_query(query="shape", shape="MulticastGroup")`.
const MEMBERS_NOT_IN_THE_LIST: &[&str] = &["Description", "Status", "LoRaWAN", "CreatedAt"];

/// The list entry whose `Id` is `id`, from a full walk of the list.
async fn listed(router: &MultiServiceRouter, id: &str) -> Value {
    let (entries, _) = walk(router, MAX_RESULTS_MIN).await;
    entries
        .into_iter()
        .find(|entry| entry["Id"].as_str() == Some(id))
        .unwrap_or_else(|| panic!("case {id}: the list served no entry for it"))
}

/// The list projects the same persisted record the group's reader returns — before and
/// after an update that rewrites only the members it carries.
#[tokio::test]
async fn the_list_projects_the_same_record_the_reader_returns() {
    let router = router();

    for case in cases() {
        let (status, created) = create_group(&router, case.body.clone()).await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {:?}: expected 201, got {status} {created}",
            case.case
        );
        let id = created["Id"].as_str().expect("an Id").to_string();

        for stage in ["created", "updated"] {
            if stage == "updated" {
                let Some(patch) = &case.patch else { continue };
                let (status, body) = call(
                    &router,
                    Method::PATCH,
                    &format!("/multicast-groups/{id}"),
                    Some(patch.clone()),
                )
                .await;
                assert_eq!(
                    status,
                    StatusCode::NO_CONTENT,
                    "case {:?}: expected 204 from the update, got {status} {body}",
                    case.case
                );
            }

            let (status, fetched) = get_group(&router, &id).await;
            assert_eq!(
                status,
                StatusCode::OK,
                "case {:?}/{stage}: expected 200 from the read, got {status} {fetched}",
                case.case
            );
            let entry = listed(&router, &id).await;

            for member in SHARED_MEMBERS {
                assert_eq!(
                    entry.get(member),
                    fetched.get(member),
                    "case {:?}/{stage}: expected the list's {member} to be the reader's \
                     {:?}, got {:?}",
                    case.case,
                    fetched.get(member),
                    entry.get(member)
                );
            }
            for member in MEMBERS_NOT_IN_THE_LIST {
                assert_eq!(
                    entry.get(member),
                    None,
                    "case {:?}/{stage}: the list entry must not carry {member}, got {:?}",
                    case.case,
                    entry.get(member)
                );
            }
            // A group created without a name has none to report, and nothing invents one
            // for it; one created with a name reports whatever the store holds now.
            let expected_name = case
                .patch
                .as_ref()
                .filter(|_| stage == "updated")
                .and_then(|patch| patch.get("Name").cloned())
                .or_else(|| case.body.get("Name").cloned());
            assert_eq!(
                entry.get("Name"),
                expected_name.as_ref(),
                "case {:?}/{stage}: expected Name {expected_name:?}, got {:?}",
                case.case,
                entry.get("Name")
            );

            // Listing is a read: the group's own reader answers exactly what it did
            // before the walk.
            let (status, after) = get_group(&router, &id).await;
            assert_eq!(
                (status, &after),
                (StatusCode::OK, &fetched),
                "case {:?}/{stage}: listing changed what the reader answers, got \
                 {status} {after}",
                case.case
            );
        }
    }
}

/// A deleted group leaves the list, and every group the delete did not name stays.
#[tokio::test]
async fn a_deleted_multicast_group_leaves_the_list() {
    let router = router();
    let mut remaining: Vec<String> = Vec::new();
    for index in 0..STORED {
        let (_, body) = create_group(
            &router,
            json!({
                "Name": format!("Removable{index}"),
                "LoRaWAN": { "RfRegion": "US915" },
            }),
        )
        .await;
        remaining.push(body["Id"].as_str().expect("an Id").to_string());
    }
    remaining.sort();

    // Delete from the middle, the front and the back, so the surviving order is
    // re-checked around each removal point. The position is taken against the list as it
    // stands when that delete runs.
    for where_from in ["middle", "front", "back"] {
        let position = match where_from {
            "middle" => remaining.len() / 2,
            "front" => 0,
            _ => remaining.len() - 1,
        };
        let id = remaining.remove(position);
        let (status, body) = call(
            &router,
            Method::DELETE,
            &format!("/multicast-groups/{id}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {id}: expected 204 from the delete, got {status} {body}"
        );

        for max_results in [MAX_RESULTS_MIN, 1, 2] {
            let (ids, _) = walk_ids(&router, max_results).await;
            assert_eq!(
                ids, remaining,
                "case {where_from} {id} maxResults={max_results}: expected the surviving \
                 groups, got {ids:?}"
            );
        }
    }
}

/// An empty store lists nothing rather than refusing, at every page size.
#[tokio::test]
async fn an_empty_store_lists_no_multicast_group() {
    let router = router();
    for max_results in [MAX_RESULTS_MIN, 1, MAX_RESULTS_MAX] {
        let (ids, pages) = walk_ids(&router, max_results).await;
        assert!(
            ids.is_empty() && pages == 1,
            "case maxResults={max_results}: expected one empty page, got {ids:?} over \
             {pages} page(s)"
        );
    }
}

/// A `NextToken` this service did not issue is a 400, whatever it looks like — and a page
/// size one past its published ceiling is refused too.
#[tokio::test]
async fn a_next_token_the_service_did_not_issue_is_refused() {
    let router = router();
    let (_, created) = create_group(&router, json!({ "LoRaWAN": {} })).await;
    let id = created["Id"].as_str().expect("an Id").to_string();

    for bad in ["deadbeef", "not-hex", &hex::encode(&id), "00"] {
        let (status, body) = call(
            &router,
            Method::GET,
            &format!("/multicast-groups?nextToken={bad}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case nextToken={bad:?}: expected 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case nextToken={bad:?}: expected ValidationException, got {body}"
        );
    }

    // One past each published bound of `MaxResults`.
    for bad in [MAX_RESULTS_MIN - 1, MAX_RESULTS_MAX + 1] {
        let (status, body) = call(
            &router,
            Method::GET,
            &format!("/multicast-groups?maxResults={bad}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case maxResults={bad}: expected 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case maxResults={bad}: expected ValidationException, got {body}"
        );
    }

    // An EMPTY token is "no token", so the list is served from the start.
    let (status, body) = call(&router, Method::GET, "/multicast-groups?nextToken=", None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "an empty nextToken must be served, got {status} {body}"
    );
    assert_eq!(
        body["MulticastGroupList"]
            .as_array()
            .map(|list| list.len())
            .unwrap_or_default(),
        1,
        "an empty nextToken must list from the start, got {body}"
    );
}
