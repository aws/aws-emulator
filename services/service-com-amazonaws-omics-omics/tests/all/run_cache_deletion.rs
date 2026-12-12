// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `DeleteRunCache`.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes. The HTTP harness is the one
//! `private_workflow_runs` owns; only the run-cache helpers live here.
//!
//! The rule under test: a delete RECLAIMS the one metadata record its path id names, so
//! afterwards every reader of that id — `GetRunCache`, a further `DeleteRunCache`, the
//! `StartRun` that would bind a run to it — answers the modelled
//! `ResourceNotFoundException` (404), `ListRunCaches` no longer enumerates it and its ARN
//! names no taggable resource; an id the registry does not hold answers that same 404 and
//! reclaims nothing. A reclaimed id and an id no cache ever carried are indistinguishable,
//! down to the sentence each reader words the refusal with. The rule is asserted over the
//! class of stored caches (the members present, each value of the modelled `CacheBehavior`
//! enum, the form of the S3 location, the bucket owner, the tag count) and over how the
//! request spells the `^[0-9]+$` id, never over one record.

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::{json, Map, Value};
use service_com_amazonaws_omics_omics::state::{MAX_TAGS, TAGGING_RESOURCE_NOT_FOUND_MESSAGE};
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{
    assert_arn, call, created_id, emulator, error_code, get_run, items, start_run, start_run_body,
    tag_map, workflow_for_runs,
};

/// The status a successful `DeleteRunCache` answers, with no body: its output shape models
/// no member and the operation declares `@http(code: 202)`.
/// Source: `smithy_query(query="operation",operation="DeleteRunCache")`.
const DELETE_STATUS: u16 = 202;

/// The published bounds of the modelled `RunCacheId` length (1..18).
/// Source: the `id` member of `DeleteRunCacheRequest`.
const RUN_CACHE_ID_WIDTH: (usize, usize) = (1, 18);

/// Every value the modelled `CacheBehavior` enum admits.
/// Source: `smithy_query(query="shape",shape="CacheBehavior")` -> CACHE_ON_FAILURE |
/// CACHE_ALWAYS.
const CACHE_BEHAVIORS: &[&str] = &["CACHE_ON_FAILURE", "CACHE_ALWAYS"];

/// An S3 location satisfying the modelled `S3UriForBucketOrObject` pattern.
const CACHE_LOCATION: &str = "s3://omics-emulator-cache/cache/";

/// `POST /runCache`.
async fn create_cache(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/runCache", Some(body)).await
}

/// `GET /runCache/{id}`.
async fn get_cache(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    call(router, "GET", &format!("/runCache/{id}"), None).await
}

/// `DELETE /runCache/{id}`.
async fn delete_cache(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    call(router, "DELETE", &format!("/runCache/{id}"), None).await
}

/// `GET /runCache{query}` — `ListRunCaches`.
async fn list_caches(router: &MultiServiceRouter, query: &str) -> (u16, Value) {
    call(router, "GET", &format!("/runCache{query}"), None).await
}

/// `GET /tags/{resourceArn}` — `ListTagsForResource`, the reader a run cache's tags are
/// read through. The ARN is one non-greedy `@httpLabel`, so its `:` and `/` arrive
/// percent-encoded the way an AWS SDK encodes a label.
async fn list_tags(router: &MultiServiceRouter, resource_arn: &str) -> (u16, Value) {
    let encoded = utf8_percent_encode(resource_arn, NON_ALPHANUMERIC).to_string();
    call(router, "GET", &format!("/tags/{encoded}"), None).await
}

/// The sentence this service states when the run cache a request names is not one it
/// holds. Fixed text, with the id the REQUEST carried as its only variable part, the same
/// sentence every reader of the cache resource words that condition with — and its own, not
/// the `<kind> <id> not found` form the workflow, run and run group readers share.
fn run_cache_not_found_sentence(id: &str) -> String {
    format!("Run Cache {id} was not found")
}

/// The sentence an operation that BINDS a run to a run cache states for that same
/// condition: it is refusing a member of the run it was asked to start, so it names the
/// `cacheId` the request carried instead of addressing the resource.
fn run_cache_entry_not_found_sentence(id: &str) -> String {
    format!("Run Cache entry (id: {id}) was not found")
}

/// The `id` of each item of a listing page, in the order the page carried them.
fn listed_ids(page: &[Value]) -> Vec<String> {
    page.iter()
        .map(|item| {
            item.get("id")
                .and_then(Value::as_str)
                .unwrap_or("<no id>")
                .to_string()
        })
        .collect()
}

/// The rows the delete is asserted over: one per way a stored cache can differ, so the
/// rule covers the class of records and not one shape of request. They vary along the
/// members present, the enum value named, the form of the S3 location, the bucket owner
/// and the number of tags.
fn cache_requests() -> Vec<(String, Value)> {
    let mut rows: Vec<(String, Value)> = vec![
        (
            "only the required location".to_string(),
            json!({ "cacheS3Location": CACHE_LOCATION }),
        ),
        (
            "a named cache".to_string(),
            json!({ "cacheS3Location": CACHE_LOCATION, "name": "autumn cohort" }),
        ),
        (
            "a described cache".to_string(),
            json!({
                "cacheS3Location": CACHE_LOCATION,
                "description": "task outputs for the autumn cohort",
            }),
        ),
        (
            // The modelled `S3UriForBucketOrObject` pattern admits a bucket with no key.
            "a bucket-only location".to_string(),
            json!({ "cacheS3Location": "s3://omics-emulator-cache" }),
        ),
        (
            "a bucket owned by another account".to_string(),
            json!({
                "cacheS3Location": "s3://omics.emulator.cache/runs/cohort/2026/",
                "cacheBucketOwnerId": "123456789012",
            }),
        ),
        (
            "one tag".to_string(),
            json!({ "cacheS3Location": CACHE_LOCATION, "tags": tag_map(1) }),
        ),
        (
            "tags at the documented bound".to_string(),
            json!({ "cacheS3Location": CACHE_LOCATION, "tags": tag_map(MAX_TAGS) }),
        ),
    ];
    // One row per value the modelled enum admits, so the whole catalog is reclaimed and
    // not only the default.
    for behavior in CACHE_BEHAVIORS {
        rows.push((
            format!("an explicit {behavior} behavior"),
            json!({ "cacheS3Location": CACHE_LOCATION, "cacheBehavior": behavior }),
        ));
    }
    rows
}

/// One created fixture cache: the row that made it, its id, its ARN and the record
/// `GetRunCache` reported for it before any delete ran.
struct StoredCache {
    case: String,
    id: String,
    arn: String,
    record: Value,
}

/// Create every row of [`cache_requests`], in order, reading each one back so the 404s
/// asserted later are about the delete and not about a create that never stored anything.
async fn stored_caches(router: &MultiServiceRouter, scope: &str) -> Vec<StoredCache> {
    let mut stored = Vec::new();
    for (case, request) in cache_requests() {
        let mut body = request.as_object().cloned().unwrap_or_else(Map::new);
        body.insert(
            "requestId".to_string(),
            Value::String(format!("{scope}-{case}")),
        );
        let (status, response) = create_cache(router, &Value::Object(body)).await;
        let id = created_id(&case, status, &response);
        let arn = response
            .get("arn")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert_arn(&case, &arn, "runCache", &id);
        let (status, record) = get_cache(router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetRunCache before the deletes, got {record:?}"
        );
        stored.push(StoredCache {
            case,
            id,
            arn,
            record,
        });
    }
    stored
}

/// Assert `id` names no run cache any reader of this service holds: the read and a further
/// delete answer the modelled 404 with the sentence that condition is worded with, and the
/// tag reader of its ARN refuses the request with the tagging path's own fixed sentence, so
/// the record is gone rather than merely hidden from one reader. The two paths deliberately
/// do not answer alike: the resource's own readers state the resource-level 404, the
/// ARN-addressed tagging path a request-level 400.
async fn assert_gone(router: &MultiServiceRouter, case: &str, id: &str, arn: &str) {
    for (reader, answered) in [
        ("GetRunCache", get_cache(router, id).await),
        ("DeleteRunCache", delete_cache(router, id).await),
    ] {
        let (status, body) = answered;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404 from {reader} for a deleted cache, got {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException from {reader}, got {body:?}"
        );
        let expected = run_cache_not_found_sentence(id);
        assert_eq!(
            body.get("message").and_then(Value::as_str),
            Some(expected.as_str()),
            "case {case:?}: expected {reader} to answer {expected:?}, got {body:?}"
        );
    }

    let (status, body) = list_tags(router, arn).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from ListTagsForResource for a deleted cache, got {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "case {case:?}: expected ValidationException from ListTagsForResource, got {body:?}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(TAGGING_RESOURCE_NOT_FOUND_MESSAGE),
        "case {case:?}: expected ListTagsForResource to answer \
         {TAGGING_RESOURCE_NOT_FOUND_MESSAGE:?}, got {body:?}"
    );
}

#[tokio::test]
async fn a_deleted_run_cache_is_gone_from_every_reader() {
    let router = emulator();
    let stored = stored_caches(&router, "deleted").await;

    // Rows differing along which record the delete has to reach: the first in the
    // registry, two in the middle and the last one. Every other row is named by a
    // NON-canonical spelling of its own `^[0-9]+$` id, so the delete is asserted to
    // resolve an id the way every other reader of this service does.
    let last = stored.len() - 1;
    let mut indices = vec![0, 2, last / 2, last];
    indices.sort_unstable();
    indices.dedup();
    let targets: Vec<(usize, String)> = indices
        .iter()
        .enumerate()
        .map(|(n, at)| {
            let id = stored[*at].id.clone();
            (*at, if n % 2 == 0 { id } else { format!("00{id}") })
        })
        .collect();

    for (at, spelling) in &targets {
        let case = &stored[*at].case;
        let (status, body) = delete_cache(&router, spelling).await;
        assert_eq!(
            status, DELETE_STATUS,
            "case {case:?}: expected {DELETE_STATUS} from DeleteRunCache for id \
             {spelling:?}, got {body:?}"
        );
        assert_eq!(
            body,
            Value::Null,
            "case {case:?}: expected no response body from DeleteRunCache, got {body:?}"
        );
    }

    let deleted: std::collections::BTreeSet<usize> = targets.iter().map(|(at, _)| *at).collect();
    for (at, cache) in stored.iter().enumerate() {
        if deleted.contains(&at) {
            assert_gone(&router, &cache.case, &cache.id, &cache.arn).await;
        } else {
            // A delete reaches exactly the one record its path id names: every cache it
            // did not name reads back as it stood.
            let (status, body) = get_cache(&router, &cache.id).await;
            assert_eq!(
                status, 200,
                "case {:?}: expected 200 from GetRunCache after other caches were deleted, \
                 got {body:?}",
                cache.case
            );
            assert_eq!(
                body, cache.record,
                "case {:?}: a delete of another cache must leave this one as it stood, got \
                 {body:?}",
                cache.case
            );
        }
    }

    // The listing reports exactly the survivors, still in creation order, at every page
    // size: the deleted records are gone from the collection, not skipped inside a page.
    let survivors: Vec<String> = stored
        .iter()
        .enumerate()
        .filter(|(at, _)| !deleted.contains(at))
        .map(|(_, cache)| cache.id.clone())
        .collect();
    for page_size in [1usize, 2, survivors.len(), 100] {
        let case = format!("page size {page_size} after the deletes");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let query = match &token {
                Some(token) => format!("?maxResults={page_size}&startingToken={token}"),
                None => format!("?maxResults={page_size}"),
            };
            let (status, body) = list_caches(&router, &query).await;
            let page = items(&case, status, &body);
            seen.extend(listed_ids(&page));
            assert!(
                seen.len() <= survivors.len(),
                "case {case:?}: the listing reported more caches than survive: {seen:?}"
            );
            match body.get("nextToken").and_then(Value::as_str) {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            seen, survivors,
            "case {case:?}: expected exactly the caches that were not deleted, got {seen:?}"
        );
    }
}

#[tokio::test]
async fn deleting_an_id_no_run_cache_holds_is_not_found_and_changes_nothing() {
    let router = emulator();
    // One real cache exists, so the 404s below are about the id, not about an empty
    // registry.
    let (status, body) = create_cache(
        &router,
        &json!({
            "requestId": "the only cache",
            "cacheS3Location": CACHE_LOCATION,
            "name": "lonely cohort",
            "tags": tag_map(1),
        }),
    )
    .await;
    let existing = created_id("the only cache", status, &body);
    let (status, before) = get_cache(&router, &existing).await;
    assert_eq!(
        status, 200,
        "the only cache: expected 200 from GetRunCache, got {before:?}"
    );
    let minted: u64 = existing.parse().expect("a decimal run cache id");

    // Every id below is admissible for the modelled `RunCacheId` (`^[0-9]+$`, len 1..18)
    // and names no stored cache: each published length bound, one the counter has not
    // reached, and one far past it.
    let (min, max) = RUN_CACHE_ID_WIDTH;
    for id in [
        "0".repeat(min),
        "9".repeat(min),
        "9".repeat(max),
        (minted + 1).to_string(),
        (minted + 1_000_000).to_string(),
    ] {
        assert_ne!(id, existing, "the fixture must not collide with the real id");
        let (status, body) = delete_cache(&router, &id).await;
        assert_eq!(
            status, 404,
            "case {id:?}: expected 404 from DeleteRunCache, got {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {id:?}: expected ResourceNotFoundException, got {body:?}"
        );
        // The refusal names the id the REQUEST carried, in the sentence this service
        // words a missing run cache with.
        let expected = run_cache_not_found_sentence(&id);
        assert_eq!(
            body.get("message").and_then(Value::as_str),
            Some(expected.as_str()),
            "case {id:?}: expected {expected:?}, got {body:?}"
        );
        // Every reader of a run cache words that condition the same way.
        let (_, read) = get_cache(&router, &id).await;
        assert_eq!(
            read.get("message").and_then(Value::as_str),
            Some(expected.as_str()),
            "case {id:?}: expected GetRunCache to answer {expected:?}, got {read:?}"
        );
    }

    // An id one character past the published length bound is outside the modelled
    // constraint, so the walk refuses it before any record is looked up.
    let too_long = "1".repeat(max + 1);
    let (status, body) = delete_cache(&router, &too_long).await;
    assert_eq!(
        status, 400,
        "case {too_long:?}: expected 400 from DeleteRunCache, got {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "case {too_long:?}: expected ValidationException, got {body:?}"
    );

    // A refused delete deleted nothing: the one stored cache reads back exactly as it was
    // and the registry still holds it alone.
    let (status, after) = get_cache(&router, &existing).await;
    assert_eq!(
        status, 200,
        "the only cache: expected 200 from GetRunCache after the refusals, got {after:?}"
    );
    assert_eq!(
        after, before,
        "the only cache: a refused delete must leave the cache as it stood, got {after:?}"
    );
    let (status, body) = list_caches(&router, "").await;
    let page = items("after the refusals", status, &body);
    assert_eq!(
        listed_ids(&page),
        vec![existing],
        "after the refusals: expected exactly the one created cache, got {body:?}"
    );
}

#[tokio::test]
async fn a_run_cannot_bind_to_a_deleted_run_cache() {
    let router = emulator();
    let workflow_id = workflow_for_runs(&router, "cache-deleted").await;
    // One cache per modelled behavior, so the rule is asserted over the catalog rather
    // than over one stored record.
    let mut caches = Vec::new();
    for behavior in CACHE_BEHAVIORS {
        let (status, body) = create_cache(
            &router,
            &json!({
                "requestId": format!("bound-{behavior}"),
                "cacheS3Location": CACHE_LOCATION,
                "cacheBehavior": behavior,
            }),
        )
        .await;
        caches.push((*behavior, created_id(behavior, status, &body)));
    }

    // A run started while the cache existed is a record of its own: the delete reclaims
    // the cache, not the run that read from it.
    let mut runs = Vec::new();
    for (behavior, cache_id) in &caches {
        let body = start_run_body(
            &workflow_id,
            &format!("run-before-delete-{behavior}"),
            &json!({ "cacheId": cache_id }),
        );
        let (status, response) = start_run(&router, &body).await;
        runs.push((
            *behavior,
            created_id(behavior, status, &response),
            cache_id.clone(),
        ));
    }

    for (behavior, cache_id) in &caches {
        let (status, body) = delete_cache(&router, cache_id).await;
        assert_eq!(
            status, DELETE_STATUS,
            "case {behavior:?}: expected {DELETE_STATUS} from DeleteRunCache, got {body:?}"
        );
    }

    for (behavior, run_id, cache_id) in &runs {
        let (status, run) = get_run(&router, run_id).await;
        assert_eq!(
            status, 200,
            "case {behavior:?}: expected 200 from GetRun after the delete, got {run:?}"
        );
        assert_eq!(
            run.get("cacheId").and_then(Value::as_str),
            Some(cache_id.as_str()),
            "case {behavior:?}: expected the run to still report cacheId {cache_id:?}, got \
             {run:?}"
        );
    }

    // A run that names a reclaimed cache is refused exactly as one naming an id no cache
    // ever held is, however the id is spelled.
    let mut spellings: Vec<String> = Vec::new();
    for (_, cache_id) in &caches {
        spellings.push(cache_id.clone());
        spellings.push(format!("00{cache_id}"));
    }
    // Ids no create in this emulator ever handed out, across the published width of the
    // modelled `RunCacheId`: a reclaimed id is answered exactly like one that never was.
    let (min, max) = RUN_CACHE_ID_WIDTH;
    spellings.push("0".repeat(min));
    spellings.push("7777777".to_string());
    spellings.push("9".repeat(max));
    for spelling in &spellings {
        let case = format!("a run naming the cache id {spelling:?}");
        let body = start_run_body(
            &workflow_id,
            &format!("run-after-delete-{spelling}"),
            &json!({ "cacheId": spelling }),
        );
        let (status, response) = start_run(&router, &body).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404 from StartRun, got {response:?}"
        );
        assert_eq!(
            error_code(&response),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {response:?}"
        );
        let expected = run_cache_entry_not_found_sentence(spelling);
        assert_eq!(
            response.get("message").and_then(Value::as_str),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {response:?}"
        );
    }
}

#[tokio::test]
async fn a_request_id_whose_run_cache_was_deleted_creates_a_fresh_one() {
    let router = emulator();
    // The registry cannot answer a replayed token with a record it no longer holds, so
    // the token is free again — across the ways a create can differ.
    for (case, request) in cache_requests() {
        let mut body = request.as_object().cloned().unwrap_or_else(Map::new);
        body.insert("requestId".to_string(), Value::String(format!("re-{case}")));
        let body = Value::Object(body);

        let (status, response) = create_cache(&router, &body).await;
        let first = created_id(&case, status, &response);
        let (status, answered) = delete_cache(&router, &first).await;
        assert_eq!(
            status, DELETE_STATUS,
            "case {case:?}: expected {DELETE_STATUS} from DeleteRunCache, got {answered:?}"
        );

        let (status, response) = create_cache(&router, &body).await;
        let second = created_id(&case, status, &response);
        assert_ne!(
            second, first,
            "case {case:?}: a token whose cache was deleted must mint a new one, got \
             {second} again"
        );
        let (status, record) = get_cache(&router, &second).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetRunCache for the fresh cache, got {record:?}"
        );
    }
}
