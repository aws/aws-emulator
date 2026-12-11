// SPDX-License-Identifier: CC0-1.0

//! `ListFuotaTasks`, end to end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rule under test: **the listing reports exactly the FUOTA tasks this account's store
//! holds at the moment of the call — each as its own `Id`, `Arn` and `Name` — walked in one
//! stable `Id` order, in pages of at most the `MaxResults` asked for (0, the modelled default,
//! being "no caller-supplied page size"), with an opaque `NextToken` that resumes strictly
//! AFTER the last entry a page carried and is absent on the last page; a task a delete removed
//! is in no later page, and a `NextToken` this service did not issue is refused with 400
//! `ValidationException`.**
//!
//! The cases differ along what the rule generalises over: how many tasks the store holds, the
//! page size asked for (one, several, the exact count, one past it, each published bound of
//! `MaxResults`), whether a task carries a name, and where in the walk a delete lands —
//! including the entry a held token resumes after. Nothing here waits on the clock: no answer
//! this listing gives depends on it.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The ONE wire harness this crate's suites share.
use super::destination_and_wireless_device_lifecycle::{call, error_code, router, ACCOUNT, REGION};

/// `MaxResults`' published range on `ListFuotaTasks`.
/// Source: `smithy_query(query="operation", operation="ListFuotaTasks")`.
const MAX_RESULTS_MIN: i64 = 0;
const MAX_RESULTS_MAX: i64 = 250;

/// How many tasks the paging cases enumerate.
const STORED: usize = 6;

/// The two members `CreateFuotaTask` requires, which no case here varies.
const IMAGE: &str = "s3://fuota-images/firmware-v1.bin";
const ROLE: &str = "arn:aws:iam::000000000000:role/iotwireless-fuota";

/// Create a FUOTA task carrying `name` (or an unnamed one); answers its `Id`.
async fn seed_task(router: &MultiServiceRouter, case: &str, name: Option<&str>) -> String {
    let mut body = json!({
        "FirmwareUpdateImage": IMAGE,
        "FirmwareUpdateRole": ROLE,
        "LoRaWAN": { "RfRegion": "US915" },
    });
    if let Some(name) = name {
        body["Name"] = json!(name);
    }
    let (status, created) = call(router, Method::POST, "/fuota-tasks", Some(body)).await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "case {case:?}: expected 201 from CreateFuotaTask, got {status} {created}"
    );
    created["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create mints an Id, got {created}"))
        .to_string()
}

/// Delete the task `id`, which must succeed.
async fn delete_task(router: &MultiServiceRouter, case: &str, id: &str) {
    let (status, body) = call(router, Method::DELETE, &format!("/fuota-tasks/{id}"), None).await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "case {case:?}: expected 204 from DeleteFuotaTask({id}), got {status} {body}"
    );
}

/// One listing call at `max_results` (omitted when `None`), resuming after `token`.
async fn list_page(
    router: &MultiServiceRouter,
    case: &str,
    max_results: Option<i64>,
    token: Option<&str>,
) -> (Vec<Value>, Option<String>) {
    let mut uri = "/fuota-tasks".to_string();
    let mut separator = '?';
    if let Some(max_results) = max_results {
        uri.push_str(&format!("{separator}maxResults={max_results}"));
        separator = '&';
    }
    if let Some(token) = token {
        uri.push_str(&format!("{separator}nextToken={token}"));
    }
    let (status, body) = call(router, Method::GET, &uri, None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "case {case:?}: expected 200 from {uri}, got {status} {body}"
    );
    let page = body["FuotaTaskList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no FuotaTaskList in {body}"))
        .clone();
    if let Some(max_results) = max_results.filter(|limit| *limit > 0) {
        assert!(
            page.len() <= max_results as usize,
            "case {case:?}: a page of at most {max_results} entries carried {}",
            page.len()
        );
    }
    let token = body["NextToken"].as_str().map(str::to_string);
    if token.is_some() {
        assert!(
            !page.is_empty(),
            "case {case:?}: a page answering a NextToken must carry entries, got {body}"
        );
    }
    (page, token)
}

/// The `Id` of each entry, in the order the page carried them.
fn ids(case: &str, entries: &[Value]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| {
            entry["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no Id in {entry}"))
                .to_string()
        })
        .collect()
}

/// Walk the listing to exhaustion at `max_results`, answering every entry the pages carried
/// and how many pages it took.
async fn walk(
    router: &MultiServiceRouter,
    case: &str,
    max_results: Option<i64>,
) -> (Vec<Value>, usize) {
    let mut entries: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let (page, next) = list_page(router, case, max_results, token.as_deref()).await;
        pages += 1;
        entries.extend(page);
        match next {
            None => return (entries, pages),
            Some(next) => token = Some(next),
        }
        // A token that fails to advance ends the case instead of looping for ever.
        assert!(
            pages <= STORED + 2,
            "case {case:?}: pagination did not terminate"
        );
    }
}

/// The ARN this service mints for the task `id`, spelled out here rather than imported so a
/// changed template fails this suite.
fn expected_arn(id: &str) -> String {
    format!("arn:aws:iotwireless:{REGION}:{ACCOUNT}:FuotaTask/{id}")
}

/// The listing reports every task the store holds, in one stable `Id` order, each as the
/// identity members of its own record. The rows differ along how many tasks the store holds
/// and whether a task carries a name.
#[tokio::test]
async fn the_listing_reports_every_task_the_store_holds() {
    // (case, the names the stored tasks carry)
    let rows: &[(&str, &[Option<&str>])] = &[
        ("an empty store", &[]),
        ("one named task", &[Some("SoloTask")]),
        ("one unnamed task", &[None]),
        (
            "several tasks, one of them unnamed",
            &[Some("Alpha"), None, Some("Gamma")],
        ),
    ];

    for (case, names) in rows {
        // One store per row, so a row reports its own tasks only.
        let router = router();
        let mut created: Vec<(String, Option<&str>)> = Vec::new();
        for name in *names {
            created.push((seed_task(&router, case, *name).await, *name));
        }

        let (entries, pages) = walk(&router, case, None).await;
        assert_eq!(
            entries.len(),
            created.len(),
            "case {case:?}: expected {} entries, got {entries:?}",
            created.len()
        );
        assert_eq!(
            pages, 1,
            "case {case:?}: a listing asking for no page size must answer in one page, took \
             {pages}"
        );

        let reported = ids(case, &entries);
        let mut expected: Vec<String> = created.iter().map(|(id, _)| id.clone()).collect();
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the stored ids in id order {expected:?}, got {reported:?}"
        );

        for (id, name) in &created {
            let entry = entries
                .iter()
                .find(|entry| entry["Id"] == json!(id))
                .unwrap_or_else(|| panic!("case {case:?}: {id} must be listed, got {entries:?}"));
            assert_eq!(
                entry["Arn"],
                json!(expected_arn(id)),
                "case {case:?}: expected the arn {}, got {entry}",
                expected_arn(id)
            );
            let expected_name = name.map_or(Value::Null, |name| json!(name));
            assert_eq!(
                entry["Name"], expected_name,
                "case {case:?}: expected the name {expected_name}, got {entry}"
            );
        }
    }
}

/// A page carries at most the `MaxResults` asked for and its token resumes strictly after the
/// last entry it carried, so a full walk is the whole list with neither a repeat nor an
/// omission — at every page size, the published bounds of `MaxResults` included.
#[tokio::test]
async fn paging_serves_every_fuota_task_exactly_once() {
    let router = router();
    let mut created: Vec<String> = Vec::new();
    for index in 0..STORED {
        created.push(seed_task(&router, "paged store", Some(&format!("Paged{index}"))).await);
    }
    // The list walks one stable id order, which is the order the store keys them in.
    created.sort();

    for max_results in [
        Some(MAX_RESULTS_MIN),
        Some(1),
        Some(2),
        Some(STORED as i64 - 1),
        Some(STORED as i64),
        Some(STORED as i64 + 1),
        Some(MAX_RESULTS_MAX),
        None,
    ] {
        let case = format!("maxResults={max_results:?}");
        let (entries, pages) = walk(&router, &case, max_results).await;
        assert_eq!(
            ids(&case, &entries),
            created,
            "case {case:?}: expected every task exactly once in id order, got {entries:?}"
        );
        let expected_pages = match max_results {
            Some(limit) if limit > 0 => STORED.div_ceil(limit as usize),
            _ => 1,
        };
        assert_eq!(
            pages, expected_pages,
            "case {case:?}: expected {expected_pages} page(s), took {pages}"
        );
    }

    // The token is opaque: the id it resumes after is not readable in it.
    let (first, token) = list_page(&router, "one entry a page", Some(1), None).await;
    assert_eq!(
        ids("one entry a page", &first),
        vec![created[0].clone()],
        "the first page must carry the lowest id, got {first:?}"
    );
    let token = token.expect("a page narrower than the store answers a NextToken");
    assert!(
        !token.contains(&created[0]),
        "the token {token:?} must not spell the id it resumes after"
    );
    let (second, _) = list_page(&router, "one entry a page, resumed", Some(1), Some(&token)).await;
    assert_eq!(
        ids("one entry a page, resumed", &second),
        vec![created[1].clone()],
        "the resumed page must start strictly after the first page, got {second:?}"
    );
}

/// A deleted task leaves the listing and every task the delete did not name stays — wherever
/// in the walk the removal lands.
#[tokio::test]
async fn a_deleted_fuota_task_leaves_the_listing() {
    let router = router();
    let mut remaining: Vec<String> = Vec::new();
    for index in 0..STORED {
        remaining.push(seed_task(&router, "removable store", Some(&format!("Removable{index}"))).await);
    }
    remaining.sort();

    // Delete from the middle, the front and the back, so the surviving order is re-checked
    // around each removal point. The position is taken against the list as it stands when
    // that delete runs.
    for where_from in ["middle", "front", "back"] {
        let position = match where_from {
            "middle" => remaining.len() / 2,
            "front" => 0,
            _ => remaining.len() - 1,
        };
        let removed = remaining.remove(position);
        delete_task(&router, where_from, &removed).await;

        for max_results in [Some(MAX_RESULTS_MIN), Some(1), Some(2), None] {
            let case = format!("deleted from the {where_from} maxResults={max_results:?}");
            let (entries, _) = walk(&router, &case, max_results).await;
            let reported = ids(&case, &entries);
            assert!(
                !reported.contains(&removed),
                "case {case:?}: the deleted {removed} must be in no page, got {reported:?}"
            );
            assert_eq!(
                reported, remaining,
                "case {case:?}: expected the surviving tasks, got {reported:?}"
            );
        }
    }
}

/// A token names a POSITION, not a record: a token held across the delete of the entry it
/// resumes after still resumes at the next task the store holds.
#[tokio::test]
async fn a_token_resumes_at_a_position_a_delete_cannot_move() {
    let case = "a deleted resume point";
    let router = router();
    let mut created: Vec<String> = Vec::new();
    for index in 0..4 {
        created.push(seed_task(&router, case, Some(&format!("Held{index}"))).await);
    }
    created.sort();

    let (first, token) = list_page(&router, case, Some(1), None).await;
    assert_eq!(
        ids(case, &first),
        vec![created[0].clone()],
        "case {case:?}: the first page must carry the lowest id, got {first:?}"
    );
    let token = token.expect("a page narrower than the store answers a NextToken");
    delete_task(&router, case, &created[0]).await;

    let (resumed, _) = list_page(&router, case, Some(1), Some(&token)).await;
    assert_eq!(
        ids(case, &resumed),
        vec![created[1].clone()],
        "case {case:?}: a token whose entry was deleted must resume at the next stored task, \
         got {resumed:?}"
    );
}

/// A `NextToken` this service did not issue is a 400 `ValidationException`, whatever it looks
/// like; an EMPTY one is "no token", so the listing is served from the start.
#[tokio::test]
async fn a_next_token_the_service_did_not_issue_is_refused() {
    let router = router();
    let mut created: Vec<String> = Vec::new();
    for index in 0..3 {
        created.push(seed_task(&router, "token rows", Some(&format!("Token{index}"))).await);
    }
    created.sort();

    for bad in [
        "not-hex",
        "deadbeef",
        "00",
        // An odd number of hex digits, so the token does not even decode.
        "6f7",
        // Hex of a plain id: well-formed hex carrying no position this service issued.
        &hex::encode(&created[0]),
        // Hex of `iotwireless/v1/`, a marker naming no position.
        "696f74776972656c6573732f76312f",
    ] {
        let (status, body) = call(
            &router,
            Method::GET,
            &format!("/fuota-tasks?maxResults=2&nextToken={bad}"),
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

    // An empty token, and none at all, both answer the first page.
    for (case, uri) in [
        ("an empty nextToken", "/fuota-tasks?maxResults=2&nextToken="),
        ("no nextToken at all", "/fuota-tasks?maxResults=2"),
    ] {
        let (status, body) = call(&router, Method::GET, uri, None).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: expected the first page, got {status} {body}"
        );
        let entries = body["FuotaTaskList"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no FuotaTaskList in {body}"))
            .clone();
        assert_eq!(
            ids(case, &entries),
            vec![created[0].clone(), created[1].clone()],
            "case {case:?}: expected the first two stored tasks, got {entries:?}"
        );
    }
}
