// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListReferenceImportJobs`.
//!
//! Every case drives the real wire path — restJson1 serialization, the modelled-constraint
//! walk and the handlers — so what is asserted is what a signed AWS SDK request observes.
//! The import READS its sources out of the object store that holds them, so the harness is
//! the one `reference_imports` owns: this service mounted beside Amazon S3 on ONE engine,
//! with every source staged through Amazon S3's own `PutObject`.
//!
//! The rules under test:
//!
//! * a listing reports the collection ITS reference store holds: every job
//!   `StartReferenceImportJob` stored against that store appears exactly once, in creation
//!   order, and a store holding none is an empty page rather than a refusal;
//! * every member of a listed item is the one the single stored record carries, so an item
//!   and `GetReferenceImportJob` cannot disagree, and the item carries nothing
//!   `ImportReferenceJobItem` does not model;
//! * `maxResults` bounds one page, only a page with more behind it carries the `nextToken`
//!   that resumes exactly there, and the pages concatenate to the whole collection at any
//!   page size;
//! * a `nextToken` this listing never issued — another listing's included — is the
//!   modelled 400 rather than a resume point;
//! * each `filter` member narrows the listing on its own, a member the filter leaves out
//!   narrows nothing, and the two instant bounds are inclusive;
//! * a job is held BY a reference store: a store id the registry does not hold — one a
//!   delete took away included — is the modelled 404, and one store's jobs are never
//!   listed under another;
//! * listing is reporting-only, so a second call over a settled collection answers
//!   identically.
//!
//! The rows differ along what the rules generalise over: how many sources a job names and
//! what became of each (so the jobs span the terminal values of the modelled
//! `ReferenceImportJobStatus`), the page size, the filter member named, and the width and
//! value of a store id no registry holds.

use serde_json::{json, Value};

use crate::private_workflow_runs::{assert_absent, error_code};
use crate::reference_imports::{
    create_store, emulator_with_bucket, get_import_job, settled_job, stage, start_import, BUCKET,
    ROLE_ARN,
};
use crate::run_output_objects::Emulator;

/// Every member `ImportReferenceJobItem` models, so each is asserted against the one
/// record `GetReferenceImportJob` reports rather than against whichever member a single
/// row happened to carry.
/// Source: `smithy_query(query="shape",shape="ImportReferenceJobItem")` -> completionTime |
/// creationTime | id | referenceStoreId | roleArn | status.
const LIST_ITEM_MEMBERS: &[&str] = &[
    "completionTime",
    "creationTime",
    "id",
    "referenceStoreId",
    "roleArn",
    "status",
];

/// Members `ImportReferenceJobItem` does NOT model, so a listed item carries none of them
/// however much the stored job holds.
/// Source: the same shape, which models neither `statusMessage` nor `sources`.
const NOT_ON_A_LIST_ITEM: &[&str] = &["statusMessage", "sources"];

/// The published bounds of the modelled `maxResults` range (1..100).
/// Source: the `maxResults` member of `ListReferenceImportJobsRequest`.
const MAX_RESULTS_RANGE: (i64, i64) = (1, 100);

/// The published bounds of the modelled `ReferenceStoreId` length (10..36).
/// Source: the `referenceStoreId` member of `ListReferenceImportJobsRequest`.
const STORE_ID_WIDTH: (usize, usize) = (10, 36);

/// Every value the modelled `ReferenceImportJobStatus` admits, so the status filter is
/// asserted over the whole catalog and not only over the values this fixture reaches.
/// Source: `smithy_query(query="shape",shape="ReferenceImportJobStatus")` -> SUBMITTED |
/// IN_PROGRESS | CANCELLING | CANCELLED | FAILED | COMPLETED | COMPLETED_WITH_FAILURES.
const EVERY_JOB_STATUS: &[&str] = &[
    "SUBMITTED",
    "IN_PROGRESS",
    "CANCELLING",
    "CANCELLED",
    "FAILED",
    "COMPLETED",
    "COMPLETED_WITH_FAILURES",
];

/// A staged FASTA holding one record, the file a source that imports names.
const FIRST_FASTA: &str = ">chr1\nACGT\n";

/// Another, so a job can name two sources that both import.
const SECOND_FASTA: &str = ">chr2 second\nTTTTTTTT\n";

/// Bytes that are no FASTA at all, so a source can fail on the CONTENT rather than on a
/// file the object store does not hold.
const NOT_A_FASTA: &str = "sample,coverage\nNA12878,30\n";

/// The key each staged file above lives under, and one no object is ever staged at.
const FIRST_KEY: &str = "listing/first.fasta";
const SECOND_KEY: &str = "listing/second.fasta";
const PLAIN_KEY: &str = "listing/not-a-fasta.csv";
const ABSENT_KEY: &str = "listing/absent.fasta";
const OTHER_ABSENT_KEY: &str = "listing/also-absent.fa";

/// `POST /referencestore/{store}/importjobs{query}` — `ListReferenceImportJobs`.
async fn list_import_jobs(
    emulator: &Emulator,
    store: &str,
    query: &str,
    filter: Option<&Value>,
) -> (u16, Value) {
    let body = match filter {
        Some(filter) => json!({ "filter": filter }),
        None => json!({}),
    };
    emulator
        .call(
            "POST",
            &format!("/referencestore/{store}/importjobs{query}"),
            Some(&body),
        )
        .await
}

/// The `importJobs` of a listing page, with the page asserted to have been served at all.
fn listed(case: &str, status: u16, body: &Value) -> Vec<Value> {
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListReferenceImportJobs, got {body:?}"
    );
    body.get("importJobs")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected an importJobs list, got {body:?}"))
}

/// The `id` of each item of a page, in the order the page carried them.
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

/// One row of the fixture: the sources a job names and the terminal status those sources
/// establish for it.
struct JobCase {
    case: &'static str,
    /// Each source as `(key, name)`: the object key its `s3://` URI names, and the
    /// modelled `ReferenceName` it imports under.
    sources: &'static [(&'static str, &'static str)],
    /// The modelled `ReferenceImportJobStatus` the job settles in.
    status: &'static str,
}

/// The rows the listing is asserted over: one per way a stored job can differ, so the rules
/// are asserted over the class and not over one job. They vary along how many sources the
/// job names, whether each source's file was staged at all, whether its bytes are a FASTA,
/// and therefore which terminal status the job reaches.
fn job_cases() -> Vec<JobCase> {
    vec![
        JobCase {
            case: "one source that imports",
            sources: &[(FIRST_KEY, "listing-one")],
            status: "COMPLETED",
        },
        JobCase {
            case: "one source the object store does not hold",
            sources: &[(ABSENT_KEY, "listing-absent")],
            status: "FAILED",
        },
        JobCase {
            case: "an imported and an absent source",
            sources: &[(FIRST_KEY, "listing-mixed-a"), (ABSENT_KEY, "listing-mixed-b")],
            status: "COMPLETED_WITH_FAILURES",
        },
        JobCase {
            case: "two sources that import",
            sources: &[(FIRST_KEY, "listing-two-a"), (SECOND_KEY, "listing-two-b")],
            status: "COMPLETED",
        },
        JobCase {
            case: "one source that is no FASTA",
            sources: &[(PLAIN_KEY, "listing-plain")],
            status: "FAILED",
        },
        JobCase {
            case: "two sources neither of which is held",
            sources: &[
                (ABSENT_KEY, "listing-none-a"),
                (OTHER_ABSENT_KEY, "listing-none-b"),
            ],
            status: "FAILED",
        },
    ]
}

/// The request body one row starts its job with.
fn start_body(row: &JobCase) -> Value {
    let sources: Vec<Value> = row
        .sources
        .iter()
        .map(|(key, name)| json!({ "sourceFile": format!("s3://{BUCKET}/{key}"), "name": name }))
        .collect();
    json!({
        "roleArn": ROLE_ARN,
        "clientToken": format!("listing-{}", row.case),
        "sources": sources,
    })
}

/// An emulator holding the bucket, the staged files, one reference store and every row of
/// [`job_cases`] started against it, each polled to the terminal status it establishes.
///
/// Answers the emulator, the store id, and the job ids in the order they were started.
async fn fixture() -> (Emulator, String, Vec<String>) {
    let emulator = emulator_with_bucket().await;
    stage(&emulator, FIRST_KEY, FIRST_FASTA.as_bytes()).await;
    stage(&emulator, SECOND_KEY, SECOND_FASTA.as_bytes()).await;
    stage(&emulator, PLAIN_KEY, NOT_A_FASTA.as_bytes()).await;

    let store = create_store(&emulator, "the listed genomes").await;
    let mut ids = Vec::new();
    for row in job_cases() {
        let (status, started) = start_import(&emulator, &store, &start_body(&row)).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from StartReferenceImportJob, got {started:?}",
            row.case
        );
        ids.push(
            started
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {:?}: the start reported no id, got {started:?}", row.case)
                })
                .to_string(),
        );
    }
    // Every assertion below is over a SETTLED collection, so each job is polled to the
    // terminal status its sources establish before anything is listed.
    for (row, id) in job_cases().iter().zip(&ids) {
        let settled = settled_job(&emulator, &store, id, row.case).await;
        assert_eq!(
            settled.get("status").and_then(Value::as_str),
            Some(row.status),
            "case {:?}: expected the job to settle {}, got {settled:?}",
            row.case,
            row.status
        );
    }
    (emulator, store, ids)
}

/// Walk the listing from the first page to the last at `page_size`, answering every id it
/// reported in order. Follows the token the listing itself issued, so what is asserted is
/// that the pages concatenate to the whole collection.
async fn walk_listing(
    emulator: &Emulator,
    store: &str,
    case: &str,
    page_size: usize,
    total: usize,
) -> Vec<String> {
    let mut seen = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let query = match &token {
            Some(token) => format!("?maxResults={page_size}&nextToken={token}"),
            None => format!("?maxResults={page_size}"),
        };
        let (status, body) = list_import_jobs(emulator, store, &query, None).await;
        let page = listed(case, status, &body);
        assert!(
            page.len() <= page_size,
            "case {case:?}: a page of at most {page_size} carried {} items",
            page.len()
        );
        seen.extend(listed_ids(&page));
        pages += 1;
        assert!(
            pages <= total + 1,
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
async fn the_listing_reports_every_persisted_job_and_pages_over_it() {
    let emulator = emulator_with_bucket().await;
    let store = create_store(&emulator, "a store with no jobs").await;

    // A store holding no job is an empty page, not a refusal and not a token.
    let (status, body) = list_import_jobs(&emulator, &store, "", None).await;
    let page = listed("a store with no jobs", status, &body);
    assert!(
        page.is_empty(),
        "a store holding no import job must list none, got {body:?}"
    );
    assert!(
        body.get("nextToken").is_none(),
        "an empty page must carry no nextToken, got {body:?}"
    );

    let (emulator, store, started) = fixture().await;

    // The rule generalises over the page size: the pages concatenate to the whole
    // collection in creation order, whatever size is asked for, and only a page with more
    // behind it carries a nextToken.
    for page_size in [1usize, 2, 3, started.len(), MAX_RESULTS_RANGE.1 as usize] {
        let case = format!("page size {page_size}");
        let seen = walk_listing(&emulator, &store, &case, page_size, started.len()).await;
        assert_eq!(
            seen, started,
            "case {case:?}: expected every import job in creation order, got {seen:?}"
        );
    }

    // A page that exactly exhausts the collection has nothing behind it, so it carries no
    // token to resume from.
    let query = format!("?maxResults={}", started.len());
    let (status, body) = list_import_jobs(&emulator, &store, &query, None).await;
    let page = listed("an exact fit", status, &body);
    assert_eq!(
        page.len(),
        started.len(),
        "an exact fit must carry every import job, got {body:?}"
    );
    assert!(
        body.get("nextToken").is_none(),
        "a page with nothing behind it must carry no nextToken, got {body:?}"
    );
}

#[tokio::test]
async fn a_listed_job_is_the_record_the_reader_reports() {
    let (emulator, store, started) = fixture().await;
    let rows = job_cases();

    let (status, body) = list_import_jobs(&emulator, &store, "", None).await;
    let page = listed("the whole collection", status, &body);
    assert_eq!(
        page.len(),
        started.len(),
        "the listing must report every stored job, got {body:?}"
    );

    for (row, (id, item)) in rows.iter().zip(started.iter().zip(&page)) {
        let (status, stored) = get_import_job(&emulator, &store, id).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from GetReferenceImportJob, got {stored:?}",
            row.case
        );
        for member in LIST_ITEM_MEMBERS {
            assert_eq!(
                item.get(*member),
                stored.get(*member),
                "case {:?}: the listed {member} must be the one GetReferenceImportJob \
                 reports, got {:?} against {stored:?}",
                row.case,
                item.get(*member)
            );
        }
        assert_absent(row.case, NOT_ON_A_LIST_ITEM, item);
    }

    // Listing reports: a second call over a settled collection answers identically, so
    // nothing was moved or restamped by the read.
    let (status, again) = list_import_jobs(&emulator, &store, "", None).await;
    assert_eq!(
        status, 200,
        "expected 200 from a second listing, got {again:?}"
    );
    assert_eq!(
        again, body,
        "a second listing must report the same records, got {again:?}"
    );
}

#[tokio::test]
async fn a_next_token_this_listing_never_issued_is_refused() {
    let (emulator, store, started) = fixture().await;

    // A token no listing issued, a tag with nothing behind it, and tokens belonging to
    // this crate's OTHER listings: none of them resumes a walk over the import jobs.
    for token in ["not-a-token", "rij_", "run_6a6f", "rs_3130", "mrsu_zz", "wf_zz"] {
        let query = format!("?nextToken={token}");
        let (status, body) = list_import_jobs(&emulator, &store, &query, None).await;
        assert_eq!(
            status, 400,
            "case {token:?}: an unissued nextToken must be refused, got {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {token:?}: expected ValidationException, got {body:?}"
        );
    }

    // The token this listing DID issue resumes exactly where the page stopped.
    let (status, body) = list_import_jobs(&emulator, &store, "?maxResults=2", None).await;
    let first = listed("the first page", status, &body);
    assert_eq!(
        listed_ids(&first),
        started[..2].to_vec(),
        "the first page must carry the first two stored jobs, got {body:?}"
    );
    let token = body
        .get("nextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a ListReferenceImportJobs nextToken, got {body:?}"))
        .to_string();
    let query = format!("?nextToken={token}");
    let (status, body) = list_import_jobs(&emulator, &store, &query, None).await;
    let resumed = listed("the resumed page", status, &body);
    assert_eq!(
        listed_ids(&resumed),
        started[2..].to_vec(),
        "a nextToken must resume exactly where the page stopped, got {body:?}"
    );
}

#[tokio::test]
async fn max_results_is_honoured_inside_its_published_bounds() {
    let (emulator, store, started) = fixture().await;
    let (min, max) = MAX_RESULTS_RANGE;

    // Each published bound of the modelled range is served, bounding the page by the
    // smaller of what was asked for and what the store holds.
    for requested in [min, 2, max] {
        let query = format!("?maxResults={requested}");
        let (status, body) = list_import_jobs(&emulator, &store, &query, None).await;
        let page = listed(&format!("maxResults={requested}"), status, &body);
        let expected = (requested as usize).min(started.len());
        assert_eq!(
            page.len(),
            expected,
            "case maxResults={requested}: expected {expected} items, got {body:?}"
        );
    }

    // One past each bound is outside the modelled range, so it is refused rather than
    // clamped.
    for requested in [min - 1, max + 1] {
        let query = format!("?maxResults={requested}");
        let (status, body) = list_import_jobs(&emulator, &store, &query, None).await;
        assert_eq!(
            status, 400,
            "case maxResults={requested}: expected 400, got {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case maxResults={requested}: expected ValidationException, got {body:?}"
        );
    }
}

#[tokio::test]
async fn each_filter_member_narrows_the_listing_on_its_own() {
    let (emulator, store, started) = fixture().await;
    let rows = job_cases();

    // A filter that names no member narrows nothing.
    let (status, body) = list_import_jobs(&emulator, &store, "", Some(&json!({}))).await;
    let page = listed("a filter naming nothing", status, &body);
    assert_eq!(
        listed_ids(&page),
        started,
        "a filter naming no member must narrow nothing, got {body:?}"
    );

    // The status filter, over the WHOLE modelled catalog: each value selects exactly the
    // jobs standing in it, and a value no job of this store stands in is an empty page.
    for status_value in EVERY_JOB_STATUS {
        let expected: Vec<String> = rows
            .iter()
            .zip(&started)
            .filter(|(row, _)| row.status == *status_value)
            .map(|(_, id)| id.clone())
            .collect();
        let filter = json!({ "status": status_value });
        let (status, body) = list_import_jobs(&emulator, &store, "", Some(&filter)).await;
        let page = listed(status_value, status, &body);
        assert_eq!(
            listed_ids(&page),
            expected,
            "case {status_value:?}: expected exactly the jobs in that status, got {body:?}"
        );
    }

    // The two instant bounds, over an interval that holds every job and over one that holds
    // none: each narrows on its own and the two combine.
    let before_everything = "2000-01-01T00:00:00Z";
    let after_everything = "2100-01-01T00:00:00Z";
    for (case, filter, expected) in [
        (
            "createdAfter before every job",
            json!({ "createdAfter": before_everything }),
            started.clone(),
        ),
        (
            "createdBefore after every job",
            json!({ "createdBefore": after_everything }),
            started.clone(),
        ),
        (
            "an interval holding every job",
            json!({ "createdAfter": before_everything, "createdBefore": after_everything }),
            started.clone(),
        ),
        (
            "createdAfter after every job",
            json!({ "createdAfter": after_everything }),
            Vec::new(),
        ),
        (
            "createdBefore before every job",
            json!({ "createdBefore": before_everything }),
            Vec::new(),
        ),
        (
            "an interval holding no job",
            json!({ "createdAfter": before_everything, "createdBefore": before_everything }),
            Vec::new(),
        ),
    ] {
        let (status, body) = list_import_jobs(&emulator, &store, "", Some(&filter)).await;
        let page = listed(case, status, &body);
        assert_eq!(
            listed_ids(&page),
            expected,
            "case {case:?}: expected {expected:?}, got {body:?}"
        );
    }

    // Both bounds are INCLUSIVE: a job's own creation instant, named as either bound,
    // selects that job rather than excluding it.
    let (http_status, body) = list_import_jobs(&emulator, &store, "?maxResults=1", None).await;
    let first = listed("the first job", http_status, &body);
    let created = first[0]
        .get("creationTime")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a creationTime on the first item, got {body:?}"))
        .to_string();
    for (case, filter) in [
        ("createdAfter at the job's own instant", json!({ "createdAfter": created })),
        ("createdBefore at the job's own instant", json!({ "createdBefore": created })),
    ] {
        let (status, body) = list_import_jobs(&emulator, &store, "", Some(&filter)).await;
        let page = listed(case, status, &body);
        assert!(
            listed_ids(&page).contains(&started[0]),
            "case {case:?}: an inclusive bound must select the job at that instant, \
             got {body:?}"
        );
    }

    // The status filter narrows WITHIN a page, so a filter and maxResults compose: the
    // first FAILED job is a page of one with the rest behind it.
    let failed: Vec<String> = rows
        .iter()
        .zip(&started)
        .filter(|(row, _)| row.status == "FAILED")
        .map(|(_, id)| id.clone())
        .collect();
    assert!(
        failed.len() > 1,
        "the fixture must hold more than one FAILED job to page over, got {failed:?}"
    );
    let filter = json!({ "status": "FAILED" });
    let (status, body) = list_import_jobs(&emulator, &store, "?maxResults=1", Some(&filter)).await;
    let page = listed("one FAILED job at a time", status, &body);
    assert_eq!(
        listed_ids(&page),
        failed[..1].to_vec(),
        "a filtered page must carry only the filtered jobs, got {body:?}"
    );
    let token = body
        .get("nextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a filtered page with more behind it must resume, got {body:?}"))
        .to_string();
    let query = format!("?nextToken={token}");
    let (status, body) = list_import_jobs(&emulator, &store, &query, Some(&filter)).await;
    let page = listed("the rest of the FAILED jobs", status, &body);
    assert_eq!(
        listed_ids(&page),
        failed[1..].to_vec(),
        "a filtered walk must concatenate to every filtered job, got {body:?}"
    );
}

#[tokio::test]
async fn jobs_are_listed_only_through_the_store_that_holds_them() {
    let (emulator, store, started) = fixture().await;

    // A job is held BY a store, so another store of the same registry lists none of them.
    let other = create_store(&emulator, "another store").await;
    let (status, body) = list_import_jobs(&emulator, &other, "", None).await;
    let page = listed("another store", status, &body);
    assert!(
        page.is_empty(),
        "one store's jobs must not be listed under another, got {body:?}"
    );

    // The rule generalises over the id's width and value, across the whole modelled
    // 10..36 length: a store id the registry does not hold has no job collection at all,
    // so the listing is the modelled 404 rather than an empty page.
    let (min, max) = STORE_ID_WIDTH;
    for id in [
        "0".repeat(min),
        "9".repeat(min),
        "1".repeat(max),
        "9".repeat(max),
        started[0].clone(),
    ] {
        let (status, body) = list_import_jobs(&emulator, &id, "", None).await;
        assert_eq!(
            status, 404,
            "case {id:?}: expected 404 from ListReferenceImportJobs, got {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {id:?}: expected ResourceNotFoundException, got {body:?}"
        );
    }

    // A store a delete took away is one the registry no longer holds, so its jobs — which
    // went with it — are refused the same way rather than listed.
    let (status, body) = emulator
        .call("DELETE", &format!("/referencestore/{store}"), None)
        .await;
    assert_eq!(
        status, 200,
        "expected 200 from DeleteReferenceStore, got {body:?}"
    );
    let (status, body) = list_import_jobs(&emulator, &store, "", None).await;
    assert_eq!(
        status, 404,
        "a deleted store must have no job collection, got {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "expected ResourceNotFoundException from a deleted store, got {body:?}"
    );
}
