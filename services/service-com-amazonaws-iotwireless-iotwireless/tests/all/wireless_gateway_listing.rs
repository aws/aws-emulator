// SPDX-License-Identifier: CC0-1.0

//! `ListWirelessGateways`, end to end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch`
//! with a signed `http::Request` — so what is asserted is what an SDK client sees, not
//! a handler return value.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded
//! request:
//!
//! * paging enumerates every stored gateway exactly once, in one stable order, whatever
//!   the page size — and mints a `NextToken` only while a further page exists;
//! * the list projects the SAME persisted record its reader returns, so every member
//!   `WirelessGatewayStatistics` carries agrees with `GetWirelessGateway`, before and
//!   after an update that rewrites only some of them;
//! * a delete is observable through this reader too, so a removed gateway leaves the
//!   list and every other one stays;
//! * a `NextToken` this service did not issue is refused.
//!
//! The wire harness is the one the sibling suites already have: `tests/all/*.rs` are
//! modules of ONE test target, so `call`, `error_code`, `router` and `assert_echoes`
//! are shared from there rather than copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The ONE wire harness this crate's suites share.
use super::destination_and_wireless_device_lifecycle::{call, error_code, router};
use super::multicast_group_lifecycle::assert_echoes;

/// `MaxResults`' published range on `ListWirelessGateways`.
/// Source: `smithy_query(query="operation", operation="ListWirelessGateways")`.
const MAX_RESULTS_MIN: i64 = 0;
const MAX_RESULTS_MAX: i64 = 250;

/// How many gateways the paging cases enumerate.
const STORED: usize = 6;

async fn create_gateway(router: &MultiServiceRouter, body: Value) -> (StatusCode, Value) {
    call(router, Method::POST, "/wireless-gateways", Some(body)).await
}

/// Read one gateway back through its own reader, by the `Id` the create minted.
async fn get_gateway(router: &MultiServiceRouter, id: &str) -> (StatusCode, Value) {
    call(
        router,
        Method::GET,
        &format!("/wireless-gateways/{id}?identifierType=WirelessGatewayId"),
        None,
    )
    .await
}

/// Every entry the list serves, walked page by page at `max_results` (0 meaning "no
/// caller-supplied page size"), plus the number of pages it took.
async fn walk(router: &MultiServiceRouter, max_results: i64) -> (Vec<Value>, usize) {
    let mut entries = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut uri = format!("/wireless-gateways?maxResults={max_results}");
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
        let page = body["WirelessGatewayList"]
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

/// Paging serves every stored gateway exactly once, in the same order, at every page
/// size — including the published bounds of `MaxResults`.
#[tokio::test]
async fn paging_serves_every_wireless_gateway_exactly_once() {
    let router = router();
    let mut created: Vec<String> = Vec::new();
    for index in 0..STORED {
        let (status, body) = create_gateway(
            &router,
            json!({
                "Name": format!("Listed{index}"),
                "LoRaWAN": { "GatewayEui": format!("01020304050607{index:02x}") },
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
            "case maxResults={max_results}: expected every gateway exactly once in id \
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

/// One stored gateway: the members the create carried, so the projection is asserted
/// over both presence states of each optional member and over a gateway whose radio
/// configuration is empty.
struct Case {
    case: &'static str,
    /// The create body, whose `LoRaWAN` member is required by the model.
    body: Value,
    /// What `UpdateWirelessGateway` later rewrites, if anything.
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
                    "GatewayEui": "a1a2a3a4a5a6a7a8",
                    "RfRegion": "US915",
                    "JoinEuiFilters": [["0000000000000001", "00000000000000ff"]],
                    "NetIdFilters": ["000001", "ffffff"],
                    "SubBands": [1, 8],
                    "MaxEirp": 30.0,
                },
            }),
            // A rename alone: the list must report the new name and keep every member
            // the patch did not carry.
            patch: Some(json!({ "Name": "Projected_1_renamed" })),
        },
        Case {
            case: "no-name",
            body: json!({
                "Description": "no name at all",
                "LoRaWAN": { "GatewayEui": "b1b2b3b4b5b6b7b8", "RfRegion": "EU868" },
            }),
            // A radio patch alone: the description and the EUI must survive it.
            patch: Some(json!({ "NetIdFilters": ["00000a"], "MaxEirp": 0.0 })),
        },
        Case {
            case: "lorawan-empty",
            body: json!({ "Name": "Projected_3", "LoRaWAN": {} }),
            patch: Some(json!({ "Description": "described after the fact" })),
        },
        Case {
            case: "name-and-eui-only",
            body: json!({
                "Name": "Projected_4",
                "LoRaWAN": { "GatewayEui": "c1:c2:c3:c4:c5:c6:c7:c8" },
            }),
            patch: None,
        },
    ]
}

/// The members `WirelessGatewayStatistics` and `GetWirelessGateway` share, so the list's
/// projection is asserted against the gateway's own reader rather than against a value
/// written out by hand.
/// Source: `smithy_query(query="shape", shape="WirelessGatewayStatistics")`.
const SHARED_MEMBERS: &[&str] = &["Arn", "Id", "Name", "Description", "LoRaWAN"];

/// The list entry whose `Id` is `id`, from a full walk of the list.
async fn listed(router: &MultiServiceRouter, id: &str) -> Value {
    let (entries, _) = walk(router, MAX_RESULTS_MIN).await;
    entries
        .into_iter()
        .find(|entry| entry["Id"].as_str() == Some(id))
        .unwrap_or_else(|| panic!("case {id}: the list served no entry for it"))
}

/// The list projects the same persisted record the gateway's reader returns — before and
/// after an update that rewrites only the members it carries.
#[tokio::test]
async fn the_list_projects_the_same_record_the_reader_returns() {
    let router = router();

    for case in cases() {
        let (status, created) = create_gateway(&router, case.body.clone()).await;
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
                    &format!("/wireless-gateways/{id}"),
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

            let (status, fetched) = get_gateway(&router, &id).await;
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
            // The create's own `LoRaWAN` members survive into the list whatever the
            // patch rewrote, except for a member the patch itself named.
            let patched: Vec<String> = case
                .patch
                .as_ref()
                .filter(|_| stage == "updated")
                .and_then(Value::as_object)
                .map(|patch| patch.keys().cloned().collect())
                .unwrap_or_default();
            let mut expected_lorawan = case.body["LoRaWAN"].clone();
            if let Some(members) = expected_lorawan.as_object_mut() {
                members.retain(|key, _| !patched.contains(key));
            }
            assert_echoes(case.case, "LoRaWAN", &expected_lorawan, &entry);
            // No uplink path is emulated, so nothing has been received for any gateway
            // and the list reports no uplink instant rather than inventing traffic.
            assert_eq!(
                entry.get("LastUplinkReceivedAt"),
                None,
                "case {:?}/{stage}: expected no LastUplinkReceivedAt, got {:?}",
                case.case,
                entry.get("LastUplinkReceivedAt")
            );
        }

        // A patched member is what the list reports for it, so the list reads live state
        // rather than a snapshot taken at create time.
        if let Some(patch) = &case.patch {
            let entry = listed(&router, &id).await;
            for (member, value) in patch.as_object().expect("a patch object") {
                let found = match member.as_str() {
                    "Name" | "Description" => entry.get(member),
                    radio => entry.get("LoRaWAN").and_then(|lorawan| lorawan.get(radio)),
                };
                assert_eq!(
                    found,
                    Some(value),
                    "case {:?}: expected the list's {member} = {value}, got {found:?}",
                    case.case
                );
            }
        }
    }
}

/// A deleted gateway leaves the list, and every gateway the delete did not name stays.
#[tokio::test]
async fn a_deleted_gateway_leaves_the_list() {
    let router = router();
    let mut remaining: Vec<String> = Vec::new();
    for index in 0..STORED {
        let (_, body) = create_gateway(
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
            &format!("/wireless-gateways/{id}"),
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
                 gateways, got {ids:?}"
            );
        }
    }
}

/// A `NextToken` this service did not issue is a 400, whatever it looks like.
#[tokio::test]
async fn a_next_token_the_service_did_not_issue_is_refused() {
    let router = router();
    let (_, created) = create_gateway(&router, json!({ "LoRaWAN": {} })).await;
    let id = created["Id"].as_str().expect("an Id").to_string();

    for bad in ["deadbeef", "not-hex", &hex::encode(&id), "00"] {
        let (status, body) = call(
            &router,
            Method::GET,
            &format!("/wireless-gateways?nextToken={bad}"),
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

    // An EMPTY token is "no token", so the list is served from the start.
    let (status, body) = call(&router, Method::GET, "/wireless-gateways?nextToken=", None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "an empty nextToken must be served, got {status} {body}"
    );
    assert_eq!(
        body["WirelessGatewayList"]
            .as_array()
            .map(|list| list.len())
            .unwrap_or_default(),
        1,
        "an empty nextToken must list from the start, got {body}"
    );
}
