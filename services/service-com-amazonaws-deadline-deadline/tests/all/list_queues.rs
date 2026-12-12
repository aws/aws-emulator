// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListQueues`.
//!
//! The rules under test:
//!
//! * `ListQueues` reports the queues of the farm in its path and nothing else, each
//!   summary carrying what the farm's stored queue carries (the same values `GetQueue`
//!   reports for the members a summary shares with it);
//! * `status` selects by an exact value of the member it names, so only the queues in that
//!   status are reported;
//! * paging hands back every queue exactly once in at most `maxResults` per page and stops
//!   handing back a token at the end; an unknown token, and a `maxResults` outside the
//!   modeled range, are both a 400 `ValidationException`;
//! * a queue hangs off its farm, so listing under a farm this emulator does not hold —
//!   never created, or deleted — is a 404 `ResourceNotFoundException` naming the farm, and
//!   a farm with no queues lists none;
//! * the list tracks each queue from its create to its delete: a created queue appears, a
//!   deleted one stops appearing, and listing itself is a read, so a second call answers
//!   the same.
//!
//! The harness (`Emulator`) is the one `farm_queue_job` already drives the service with,
//! so these tests go through routing, deserialization, constraint validation, the handler
//! and serialization, exactly as the router does in production.

use serde_json::{json, Value};

use crate::farm_queue_job::{absent_id, error_code, is_resource_id, string_at, Emulator};

/// Modeled `@range` bounds of `MaxResults`, the target of `maxResults`
/// (`range 1..100`, default 100), from
/// `smithy_query(query="operation", operation="ListQueues")`.
const MIN_MAX_RESULTS: i64 = 1;
const MAX_MAX_RESULTS: i64 = 100;

/// Every value of the modeled `QueueStatus`, from
/// `smithy_query(query="shape", shape="QueueStatus")`: `IDLE`, `SCHEDULING`,
/// `SCHEDULING_BLOCKED`.
const QUEUE_STATUSES: [&str; 3] = ["IDLE", "SCHEDULING", "SCHEDULING_BLOCKED"];

/// The status a queue nothing schedules onto carries, which is every queue these tests
/// create: `CreateQueue` answers with the queue `IDLE`.
const CREATED_STATUS: &str = "IDLE";

/// Collection path of the queue resource, from
/// `smithy_query(query="operation", operation="ListQueues")`:
/// `GET /2023-10-12/farms/{farmId}/queues`.
fn queues_path(farm_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues")
}

/// Single-queue path, from `smithy_query(query="operation", operation="GetQueue")`.
fn queue_path(farm_id: &str, queue_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}")
}

/// Create a queue under `farm_id` from `request` and return its id.
async fn create_queue(emulator: &Emulator, farm_id: &str, request: Value) -> String {
    let (status, body) = emulator.post(&queues_path(farm_id), request).await;
    assert_eq!(
        status, 200,
        "CreateQueue: expected 200, got {status} with {body}"
    );
    string_at(&body, "queueId")
}

/// The `queues` array of a successful `ListQueues` answer.
fn queues_of(case: &str, body: &Value) -> Vec<Value> {
    body["queues"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a queues list in {body}"))
        .clone()
}

/// Every member a `QueueSummary` carries, from
/// `smithy_query(query="shape", shape="QueueSummary")`, as a comparable value. An absent
/// optional member is `Value::Null` here.
fn summary_members(item: &Value) -> Vec<(&'static str, Value)> {
    [
        "farmId",
        "queueId",
        "displayName",
        "status",
        "defaultBudgetAction",
        "blockedReason",
        "createdAt",
        "createdBy",
        "updatedAt",
        "updatedBy",
    ]
    .into_iter()
    .map(|member| (member, item.get(member).cloned().unwrap_or(Value::Null)))
    .collect()
}

/// The ids a single unpaged `ListQueues` for `farm_id` reports, in the order reported.
async fn listed_ids(emulator: &Emulator, case: &str, farm_id: &str) -> Vec<String> {
    let (status, body) = emulator.get(&queues_path(farm_id)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListQueues to answer 200, got {status} with {body}"
    );
    queues_of(case, &body)
        .iter()
        .map(|item| string_at(item, "queueId"))
        .collect()
}

/// Walk every page of `ListQueues` for `farm_id` at `max_results` and return the ids in
/// the order they were handed back.
async fn page_all(emulator: &Emulator, case: &str, farm_id: &str, max_results: i64) -> Vec<String> {
    let mut seen = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let query = match &token {
            Some(token) => format!("?maxResults={max_results}&nextToken={token}"),
            None => format!("?maxResults={max_results}"),
        };
        let (status, body) = emulator
            .get(&format!("{}{query}", queues_path(farm_id)))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListQueues to answer 200, got {status} with {body}"
        );
        let page = queues_of(case, &body);
        assert!(
            page.len() as i64 <= max_results,
            "case {case:?}: expected at most {max_results} queues on a page, got {}",
            page.len()
        );
        for item in &page {
            seen.push(string_at(item, "queueId"));
        }
        pages += 1;
        assert!(
            pages <= seen.len() + 2,
            "case {case:?}: paging did not terminate after {pages} pages"
        );
        match body.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    seen
}

#[tokio::test]
async fn list_queues_reports_every_stored_member_of_each_queue() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Listing farm").await;

    // The rule: each summary carries what the farm's stored queue carries. The rows differ
    // along the members a create accepts — the display name alone, a description, each
    // modeled `defaultBudgetAction` and a role, and the two list members filled.
    let cases: Vec<(&str, Value)> = vec![
        ("the display name alone", json!({"displayName": "queue-a"})),
        (
            "described, with a role",
            json!({
                "displayName": "queue-b",
                "description": "the second queue",
                "roleArn": "arn:aws:iam::000000000000:role/DeadlineQueue",
            }),
        ),
        (
            "a budget action that completes tasks",
            json!({
                "displayName": "queue-c",
                "defaultBudgetAction": "STOP_SCHEDULING_AND_COMPLETE_TASKS",
            }),
        ),
        (
            "a budget action that cancels tasks, with both lists filled",
            json!({
                "displayName": "queue-d",
                "defaultBudgetAction": "STOP_SCHEDULING_AND_CANCEL_TASKS",
                "requiredFileSystemLocationNames": ["assets", "scratch"],
                "allowedStorageProfileIds": ["sp-0123456789abcdef0123456789abcdef"],
            }),
        ),
    ];

    let mut created: Vec<(&str, String)> = Vec::new();
    for (case, request) in &cases {
        created.push((case, create_queue(&emulator, &farm_id, request.clone()).await));
    }

    let (status, listed) = emulator.get(&queues_path(&farm_id)).await;
    assert_eq!(
        status, 200,
        "expected ListQueues to answer 200, got {status} with {listed}"
    );
    let items = queues_of("every stored queue", &listed);
    assert_eq!(
        items.len(),
        created.len(),
        "expected every created queue on the default page, got {listed}"
    );
    assert!(
        listed.get("nextToken").is_none(),
        "expected no nextToken once the list is exhausted, got {listed}"
    );

    for ((case, queue_id), request) in created.iter().zip(cases.iter().map(|(_, body)| body)) {
        let item = items
            .iter()
            .find(|item| string_at(item, "queueId") == *queue_id)
            .unwrap_or_else(|| panic!("case {case:?}: expected {queue_id} in {listed}"));
        assert!(
            is_resource_id(queue_id, "queue"),
            "case {case:?}: expected a ^queue-[0-9a-f]{{32}}$ id, got {queue_id:?}"
        );
        let wanted_action = request
            .get("defaultBudgetAction")
            .and_then(Value::as_str)
            // `DefaultQueueBudgetAction` a create that named none leaves the queue with,
            // as `GetQueue` reads it back.
            .unwrap_or("NONE");
        assert_eq!(
            (
                string_at(item, "farmId"),
                string_at(item, "displayName"),
                string_at(item, "status"),
                string_at(item, "defaultBudgetAction"),
            ),
            (
                farm_id.clone(),
                string_at(request, "displayName"),
                CREATED_STATUS.to_string(),
                wanted_action.to_string(),
            ),
            "case {case:?}: expected the stored values on the summary, got {item}"
        );
        assert!(
            // Modelled `@timestampFormat("date-time")`: an RFC 3339 string, never the
            // protocol-default epoch number (`date_time_wire_form` owns that rule).
            item.get("createdAt").and_then(Value::as_str).is_some(),
            "case {case:?}: expected createdAt as an RFC 3339 string, got {item}"
        );
        assert!(
            !string_at(item, "createdBy").is_empty(),
            "case {case:?}: expected a createdBy principal, got {item}"
        );
        assert!(
            item.get("updatedAt").is_none() && item.get("updatedBy").is_none(),
            "case {case:?}: expected no updatedAt/updatedBy before an update, got {item}"
        );
        // A summary is the stored queue, so every member it shares with `GetQueue` agrees.
        let (status, got) = emulator.get(&queue_path(&farm_id, queue_id)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetQueue to answer 200, got {status} with {got}"
        );
        assert_eq!(
            summary_members(item),
            summary_members(&got),
            "case {case:?}: expected the summary to agree with GetQueue, got {item} against {got}"
        );
    }

    // A read does not change what the next reader sees.
    let (_, again) = emulator.get(&queues_path(&farm_id)).await;
    assert_eq!(
        again, listed,
        "a second ListQueues answered differently, got {again}"
    );
}

#[tokio::test]
async fn an_updated_queue_is_reported_with_the_update_it_took() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Updating farm").await;
    let untouched = create_queue(&emulator, &farm_id, json!({"displayName": "left alone"})).await;
    let patched = create_queue(&emulator, &farm_id, json!({"displayName": "before"})).await;

    let (status, body) = emulator
        .call(
            "PATCH",
            &queue_path(&farm_id, &patched),
            Some(json!({"displayName": "after"})),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "UpdateQueue: expected 200, got {status} with {body}"
    );

    // The rule: a summary carries what the queue carries NOW, so an update shows up in the
    // list, and the queue nothing updated still carries no update stamp.
    let (status, listed) = emulator.get(&queues_path(&farm_id)).await;
    assert_eq!(
        status, 200,
        "expected ListQueues to answer 200, got {status} with {listed}"
    );
    let items = queues_of("after an update", &listed);
    for (case, queue_id, display_name, updated) in [
        ("the updated queue", &patched, "after", true),
        ("the untouched queue", &untouched, "left alone", false),
    ] {
        let item = items
            .iter()
            .find(|item| string_at(item, "queueId") == *queue_id)
            .unwrap_or_else(|| panic!("case {case:?}: expected {queue_id} in {listed}"));
        assert_eq!(
            string_at(item, "displayName"),
            display_name,
            "case {case:?}: expected the stored display name, got {item}"
        );
        assert_eq!(
            item.get("updatedAt").and_then(Value::as_str).is_some(),
            updated,
            "case {case:?}: expected updatedAt present={updated}, got {item}"
        );
        assert_eq!(
            item.get("updatedBy").and_then(Value::as_str).is_some(),
            updated,
            "case {case:?}: expected updatedBy present={updated}, got {item}"
        );
        // The summary is the stored queue, so it agrees with the single-queue read.
        let (_, got) = emulator.get(&queue_path(&farm_id, queue_id)).await;
        assert_eq!(
            summary_members(item),
            summary_members(&got),
            "case {case:?}: expected the summary to agree with GetQueue, got {item} against {got}"
        );
    }
}

#[tokio::test]
async fn the_status_filter_reports_only_the_queues_in_that_status() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Filtered farm").await;
    let mut created = vec![
        create_queue(&emulator, &farm_id, json!({"displayName": "one"})).await,
        create_queue(&emulator, &farm_id, json!({"displayName": "two"})).await,
    ];
    created.sort();

    // The rule: `status` selects by an exact value of the member it names. The rows are
    // every value the modeled enum allows — the one these queues hold reports them all,
    // and each other reports none.
    for status_filter in QUEUE_STATUSES {
        let case = format!("status={status_filter}");
        let (status, body) = emulator
            .get(&format!("{}?status={status_filter}", queues_path(&farm_id)))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListQueues to answer 200, got {status} with {body}"
        );
        let mut listed: Vec<String> = queues_of(&case, &body)
            .iter()
            .map(|item| string_at(item, "queueId"))
            .collect();
        listed.sort();
        let want = if status_filter == CREATED_STATUS {
            created.clone()
        } else {
            Vec::new()
        };
        assert_eq!(
            listed, want,
            "case {case:?}: expected exactly the queues in that status {want:?}, got {listed:?}"
        );
    }

    // A value outside the modeled enum is refused rather than silently matching nothing.
    let (status, body) = emulator
        .get(&format!("{}?status=NOT_A_STATUS", queues_path(&farm_id)))
        .await;
    assert_eq!(
        status, 400,
        "an unmodeled status: expected 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "an unmodeled status: expected a ValidationException, got {body}"
    );
}

#[tokio::test]
async fn list_queues_pages_over_every_queue_exactly_once() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Paging farm").await;

    let mut created: Vec<String> = Vec::new();
    for index in 0..7 {
        created.push(
            create_queue(
                &emulator,
                &farm_id,
                json!({"displayName": format!("page-{index}")}),
            )
            .await,
        );
    }
    let mut want = created.clone();
    want.sort();

    // The rule: paging returns every queue exactly once, in at most `maxResults` per page,
    // and stops handing back a token at the end. The rows are page sizes that divide the
    // set evenly, unevenly and exceed it, plus both published bounds of `maxResults`.
    for max_results in [MIN_MAX_RESULTS, 2, 3, 7, 50, MAX_MAX_RESULTS] {
        let case = format!("maxResults {max_results}");
        let seen = page_all(&emulator, &case, &farm_id, max_results).await;
        let mut sorted = seen.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(
            sorted, want,
            "case {case:?}: expected every queue exactly once, got {seen:?}"
        );
        // Paging order is stable, so the same walk at the same page size repeats itself.
        let again = page_all(&emulator, &case, &farm_id, max_results).await;
        assert_eq!(
            again, seen,
            "case {case:?}: expected a stable paging order, got {again:?} after {seen:?}"
        );
    }

    // Every page size walks the set in one order: the order the default page reports.
    let default_order = listed_ids(&emulator, "default page", &farm_id).await;
    for max_results in [MIN_MAX_RESULTS, 3, MAX_MAX_RESULTS] {
        let case = format!("order at maxResults {max_results}");
        let seen = page_all(&emulator, &case, &farm_id, max_results).await;
        assert_eq!(
            seen, default_order,
            "case {case:?}: expected the same order as the unpaged list {default_order:?}, got {seen:?}"
        );
    }
}

#[tokio::test]
async fn a_bad_paging_argument_is_refused() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Bounded paging farm").await;
    create_queue(&emulator, &farm_id, json!({"displayName": "bounded"})).await;

    // The rule: `maxResults` stays inside its modeled range, so a value outside it is a
    // 400 ValidationException rather than a page. The values AT the published bounds are
    // walked by the paging table above.
    let cases: Vec<(&str, i64)> = vec![
        ("one below the modeled minimum", MIN_MAX_RESULTS - 1),
        ("one above the modeled maximum", MAX_MAX_RESULTS + 1),
    ];
    for (case, max_results) in &cases {
        let (status, body) = emulator
            .get(&format!(
                "{}?maxResults={max_results}",
                queues_path(&farm_id)
            ))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected ListQueues to answer 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {body}"
        );
    }

    // An unknown token is a client error, not an empty page.
    let unknown = absent_id("queue", "00000000000000000000000000000009");
    let (status, body) = emulator
        .get(&format!("{}?nextToken={unknown}", queues_path(&farm_id)))
        .await;
    assert_eq!(
        status, 400,
        "unknown nextToken: expected 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "unknown nextToken: expected a ValidationException, got {body}"
    );
}

#[tokio::test]
async fn list_queues_reports_only_the_queues_of_its_own_farm() {
    let emulator = Emulator::new();
    let left = emulator.farm("Left farm").await;
    let right = emulator.farm("Right farm").await;
    let empty = emulator.farm("Empty farm").await;

    let mut left_queues = vec![
        create_queue(&emulator, &left, json!({"displayName": "left-one"})).await,
        create_queue(&emulator, &left, json!({"displayName": "left-two"})).await,
    ];
    left_queues.sort();
    let right_queues =
        vec![create_queue(&emulator, &right, json!({"displayName": "right-one"})).await];

    // The rule: a queue hangs off its farm, so a list reports that farm's queues and no
    // other farm's — a farm holding none lists none.
    let cases: Vec<(&str, &String, Vec<String>)> = vec![
        ("the farm holding two queues", &left, left_queues),
        ("the farm holding one queue", &right, right_queues),
        ("a farm holding no queues", &empty, Vec::new()),
    ];
    for (case, farm_id, expected) in &cases {
        let mut listed = listed_ids(&emulator, case, farm_id).await;
        listed.sort();
        let mut want = expected.clone();
        want.sort();
        assert_eq!(
            listed, want,
            "case {case:?}: expected exactly this farm's queues {want:?}, got {listed:?}"
        );
    }

    // A list under a farm this emulator does not hold names the farm in a 404 — whether it
    // was never created or has been deleted.
    let deleted = emulator.farm("Doomed farm").await;
    let (status, body) = emulator
        .call("DELETE", &format!("/2023-10-12/farms/{deleted}"), None, None)
        .await;
    assert_eq!(
        status, 200,
        "DeleteFarm: expected 200, got {status} with {body}"
    );
    for (case, farm_id) in [
        (
            "a farm never created",
            absent_id("farm", "00000000000000000000000000000001"),
        ),
        ("a deleted farm", deleted.clone()),
    ] {
        let (status, body) = emulator.get(&queues_path(&farm_id)).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected ListQueues to answer 404, got {status} with {body}"
        );
        assert_eq!(
            (
                error_code(&body),
                string_at(&body, "resourceType"),
                string_at(&body, "resourceId"),
            ),
            (
                "ResourceNotFoundException".to_string(),
                "farm".to_string(),
                farm_id.clone(),
            ),
            "case {case:?}: expected the 404 to name the farm, got {body}"
        );
    }
}

#[tokio::test]
async fn the_list_tracks_each_queue_from_create_to_delete() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Lifecycle farm").await;

    // The rule: the list is the farm's queues as they stand, so a create adds exactly one
    // entry and a delete removes exactly that one.
    assert!(
        listed_ids(&emulator, "before any create", &farm_id)
            .await
            .is_empty(),
        "expected an empty list before any create"
    );

    let mut live: Vec<String> = Vec::new();
    for display_name in ["first", "second", "third"] {
        live.push(create_queue(&emulator, &farm_id, json!({"displayName": display_name})).await);
        let case = format!("after creating {display_name}");
        let mut listed = listed_ids(&emulator, &case, &farm_id).await;
        listed.sort();
        let mut want = live.clone();
        want.sort();
        assert_eq!(
            listed, want,
            "case {case:?}: expected every live queue {want:?}, got {listed:?}"
        );
    }

    while let Some(queue_id) = live.pop() {
        let (status, body) = emulator
            .call("DELETE", &queue_path(&farm_id, &queue_id), None, None)
            .await;
        assert_eq!(
            status, 200,
            "DeleteQueue {queue_id}: expected 200, got {status} with {body}"
        );
        let case = format!("after deleting {queue_id}");
        let mut listed = listed_ids(&emulator, &case, &farm_id).await;
        listed.sort();
        let mut want = live.clone();
        want.sort();
        assert_eq!(
            listed, want,
            "case {case:?}: expected only the queues still held {want:?}, got {listed:?}"
        );
    }
}
