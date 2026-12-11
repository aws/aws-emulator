// SPDX-License-Identifier: CC0-1.0

//! `ListWirelessGatewayTaskDefinitions`, end to end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch`
//! with a signed `http::Request` — so what is asserted is what an SDK client sees, not
//! a handler return value.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded
//! request:
//!
//! * paging enumerates every stored task definition exactly once, in one stable id
//!   order, whatever the page size — and mints a `NextToken` only while a further page
//!   exists;
//! * a list entry projects the SAME record the definition's reader returns: its
//!   identity, and the two gateway firmware versions its `Update` names;
//! * `TaskDefinitionType` selects on the definition's own kind, and a value the model
//!   does not name is refused;
//! * a delete is observable through this reader too, so a removed definition leaves the
//!   list and every other one stays;
//! * a `MaxResults` outside its published range, and a `NextToken` this service did not
//!   issue, are refused.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The ONE wire harness this crate's suites share.
use super::destination_and_wireless_device_lifecycle::{call, error_code, router};

/// `MaxResults`' published range on `ListWirelessGatewayTaskDefinitions`.
/// Source: `smithy_query(query="operation",
/// operation="ListWirelessGatewayTaskDefinitions")`.
const MAX_RESULTS_MIN: i64 = 0;
const MAX_RESULTS_MAX: i64 = 250;

/// `WirelessGatewayTaskDefinitionType`'s modelled values — the model-generated constant
/// the handler validates against, so the suite and the service cannot drift apart.
const TASK_DEFINITION_TYPES: &[&str] =
    service_com_amazonaws_iotwireless_iotwireless::ops::types::WIRELESS_GATEWAY_TASK_DEFINITION_TYPE_VALUES;

/// How many definitions the paging cases enumerate.
const STORED: usize = 6;

async fn create_definition(router: &MultiServiceRouter, body: Value) -> (StatusCode, Value) {
    call(
        router,
        Method::POST,
        "/wireless-gateway-task-definitions",
        Some(body),
    )
    .await
}

/// A create body whose `Update` carries the two firmware versions the list entry
/// reports, plus the members it must NOT report.
fn definition_body(index: usize) -> Value {
    json!({
        "AutoCreateTasks": index.is_multiple_of(2),
        "Name": format!("Listed{index}"),
        "Update": {
            "UpdateDataSource": format!("s3://gateway-firmware/station-2.0.{index}.bin"),
            "UpdateDataRole": "arn:aws:iam::000000000000:role/iotwireless-update",
            "LoRaWAN": {
                "UpdateSignature": format!("signature-{index}"),
                "SigKeyCrc": 1 + index as i64,
                "CurrentVersion": {
                    "PackageVersion": format!("1.0.{index}"),
                    "Model": "SX1301",
                    "Station": "2.0.5",
                },
                "UpdateVersion": {
                    "PackageVersion": format!("2.0.{index}"),
                    "Model": "SX1301",
                    "Station": "2.0.6",
                },
            },
        },
    })
}

/// Every `Id` the list serves, walked page by page at `max_results` (0 meaning "no
/// caller-supplied page size"), plus the number of pages it took.
async fn walk(router: &MultiServiceRouter, max_results: i64) -> (Vec<String>, usize) {
    let (ids, pages) = walk_entries(router, max_results, None).await;
    (
        ids.iter()
            .map(|entry| entry["Id"].as_str().expect("an Id").to_string())
            .collect(),
        pages,
    )
}

/// Every entry the list serves, walked page by page, optionally under a
/// `taskDefinitionType` filter.
async fn walk_entries(
    router: &MultiServiceRouter,
    max_results: i64,
    task_definition_type: Option<&str>,
) -> (Vec<Value>, usize) {
    let mut entries = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut uri = format!("/wireless-gateway-task-definitions?maxResults={max_results}");
        if let Some(filter) = task_definition_type {
            uri.push_str(&format!("&taskDefinitionType={filter}"));
        }
        if let Some(token) = &token {
            uri.push_str(&format!("&nextToken={token}"));
        }
        let (status, body) = call(router, Method::GET, &uri, None).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case maxResults={max_results} type={task_definition_type:?}: expected 200, \
             got {status} {body}"
        );
        pages += 1;
        let page = body["TaskDefinitions"].as_array().unwrap_or_else(|| {
            panic!("case maxResults={max_results}: no TaskDefinitions in {body}")
        });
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

/// Paging serves every stored definition exactly once, in the same order, at every page
/// size — including the published bounds of `MaxResults`.
#[tokio::test]
async fn paging_serves_every_task_definition_exactly_once() {
    let router = router();
    let mut created: Vec<String> = Vec::new();
    for index in 0..STORED {
        let (status, body) = create_definition(&router, definition_body(index)).await;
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
        let (ids, pages) = walk(&router, max_results).await;
        assert_eq!(
            ids, created,
            "case maxResults={max_results}: expected every definition exactly once in id \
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

/// A list entry projects the stored record: its identity and the firmware versions its
/// `Update` names, and nothing the entry's shape does not model.
#[tokio::test]
async fn a_list_entry_projects_the_stored_definition() {
    let router = router();

    // Three creates spanning what an `Update` can carry: the full payload, the LoRaWAN
    // half with only a current version, and an update with no LoRaWAN settings at all.
    let sent = [
        ("full", definition_body(3)),
        (
            "current-version-only",
            json!({
                "AutoCreateTasks": false,
                "Update": { "LoRaWAN": { "CurrentVersion": { "Station": "2.0.5" } } },
            }),
        ),
        (
            "no-lorawan",
            json!({
                "AutoCreateTasks": true,
                "Update": { "UpdateDataSource": "s3://gateway-firmware/station.bin" },
            }),
        ),
    ];

    let mut expected: Vec<(&str, String, Value)> = Vec::new();
    for (case, body) in sent {
        let (status, created) = create_definition(&router, body.clone()).await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {case:?}: expected 201, got {status} {created}"
        );
        expected.push((
            case,
            created["Id"].as_str().expect("an Id").to_string(),
            body,
        ));
    }

    let (entries, _) = walk_entries(&router, MAX_RESULTS_MIN, None).await;
    for (case, id, body) in &expected {
        let entry = entries
            .iter()
            .find(|entry| entry["Id"].as_str() == Some(id.as_str()))
            .unwrap_or_else(|| panic!("case {case:?}: {id} is not in {entries:?}"));

        // The same reader the create's round trip goes through, so the list and the get
        // report one record.
        let (status, fetched) = call(
            &router,
            Method::GET,
            &format!("/wireless-gateway-task-definitions/{id}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: expected 200 from the get, got {status} {fetched}"
        );
        assert_eq!(
            entry["Arn"], fetched["Arn"],
            "case {case:?}: expected the ARN the get reports {}, got {}",
            fetched["Arn"], entry["Arn"]
        );

        let lorawan = body["Update"].get("LoRaWAN");
        match lorawan {
            Some(lorawan) => {
                for member in ["CurrentVersion", "UpdateVersion"] {
                    assert_eq!(
                        entry["LoRaWAN"][member],
                        lorawan
                            .get(member)
                            .cloned()
                            .unwrap_or(Value::Null),
                        "case {case:?}: expected LoRaWAN.{member} {:?}, got {:?}",
                        lorawan.get(member),
                        entry["LoRaWAN"][member]
                    );
                }
                // The entry models only the two versions, so the signature material the
                // create carried is not reported here.
                assert!(
                    entry["LoRaWAN"].get("UpdateSignature").is_none()
                        && entry["LoRaWAN"].get("SigKeyCrc").is_none(),
                    "case {case:?}: the entry reported signature material: {entry}"
                );
            }
            None => assert!(
                entry.get("LoRaWAN").is_none(),
                "case {case:?}: expected no LoRaWAN member, got {entry}"
            ),
        }
        assert!(
            entry.get("UpdateDataSource").is_none() && entry.get("UpdateDataRole").is_none(),
            "case {case:?}: the entry reported members its shape does not model: {entry}"
        );
    }
}

/// `TaskDefinitionType` selects on the definition's own kind: every modelled value
/// serves the definitions of that kind, and a value the model does not name is a 400.
#[tokio::test]
async fn the_task_definition_type_filter_selects_on_the_stored_kind() {
    let router = router();
    let mut created: Vec<String> = Vec::new();
    for index in 0..3 {
        let (_, body) = create_definition(&router, definition_body(index)).await;
        created.push(body["Id"].as_str().expect("an Id").to_string());
    }
    created.sort();

    // Every kind the model names. A definition carries the `Update` payload a gateway
    // firmware transfer is described by, so each stored definition is of that kind.
    for task_definition_type in TASK_DEFINITION_TYPES {
        for max_results in [MAX_RESULTS_MIN, 1, 2] {
            let (entries, _) = walk_entries(&router, max_results, Some(task_definition_type)).await;
            let ids: Vec<String> = entries
                .iter()
                .map(|entry| entry["Id"].as_str().expect("an Id").to_string())
                .collect();
            assert_eq!(
                ids, created,
                "case type={task_definition_type} maxResults={max_results}: expected every \
                 definition, got {ids:?}"
            );
        }
    }

    for bad in ["update", "Update", "DELETE", "UPDATE_ALL"] {
        let (status, body) = call(
            &router,
            Method::GET,
            &format!("/wireless-gateway-task-definitions?taskDefinitionType={bad}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case taskDefinitionType={bad:?}: expected 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case taskDefinitionType={bad:?}: expected ValidationException, got {body}"
        );
    }
}

/// A deleted definition leaves the list, and every definition the delete did not name
/// stays.
#[tokio::test]
async fn a_deleted_task_definition_leaves_the_list() {
    let router = router();
    let mut remaining: Vec<String> = Vec::new();
    for index in 0..STORED {
        let (_, body) = create_definition(&router, definition_body(index)).await;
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
            &format!("/wireless-gateway-task-definitions/{id}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {id}: expected 204 from the delete, got {status} {body}"
        );

        for max_results in [MAX_RESULTS_MIN, 1, 2] {
            let (ids, _) = walk(&router, max_results).await;
            assert_eq!(
                ids, remaining,
                "case {where_from} {id} maxResults={max_results}: expected the surviving \
                 definitions, got {ids:?}"
            );
        }
    }
}

/// `MaxResults` outside its published range is refused.
#[tokio::test]
async fn a_max_results_outside_the_published_range_is_refused() {
    let router = router();
    for bad in [MAX_RESULTS_MIN - 1, MAX_RESULTS_MAX + 1, 1_000] {
        let (status, body) = call(
            &router,
            Method::GET,
            &format!("/wireless-gateway-task-definitions?maxResults={bad}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case maxResults={bad}: expected 400, got {status} {body}"
        );
    }
}

/// A `NextToken` this service did not issue is a 400, whatever it looks like; an empty
/// one is "no token" and serves the list from the start.
#[tokio::test]
async fn a_next_token_the_service_did_not_issue_is_refused() {
    let router = router();
    let (_, created) = create_definition(&router, definition_body(0)).await;
    let id = created["Id"].as_str().expect("an Id").to_string();

    for bad in ["deadbeef", "not-hex", &hex::encode(&id), "00", "7a7a7a"] {
        let (status, body) = call(
            &router,
            Method::GET,
            &format!("/wireless-gateway-task-definitions?nextToken={bad}"),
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

    let (status, body) = call(
        &router,
        Method::GET,
        "/wireless-gateway-task-definitions?nextToken=",
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "an empty nextToken must be served, got {status} {body}"
    );
    assert_eq!(
        body["TaskDefinitions"]
            .as_array()
            .map(|list| list.len())
            .unwrap_or_default(),
        1,
        "an empty nextToken must list from the start, got {body}"
    );
}
