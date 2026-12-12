// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `ListHyperParameterTuningJobs`.
//!
//! Every case goes over the wire (`POST /` with
//! `X-Amz-Target: SageMaker.ListHyperParameterTuningJobs`, `awsJson1_1`) through the same
//! `MultiServiceRouter` the production router uses, so what these tests exercise is what a
//! real SDK client gets.
//!
//! Most fixture jobs are put into the shared store directly, through the same
//! `crate::state` record `CreateHyperParameterTuningJob` writes, so each row's instants,
//! status, strategy and resource limits are exactly what the table declares rather than
//! whatever a create would mint from the wall clock — which is what the listing's order,
//! filters, paging and projection are asserted over. Seeding is therefore the fixture, and
//! only the listing is under test, which is what the shared harness's `pub(crate) engine`
//! is for, so this suite reuses [`super::inference_deployment_lifecycle::Emulator`] rather
//! than growing another copy of the dispatch path. One case goes the whole way through
//! `CreateHyperParameterTuningJob` and reads the job back through both
//! `ListHyperParameterTuningJobs` and `DescribeHyperParameterTuningJob`, so the listing is
//! shown to report the records the writer actually stored, and to agree with the reader on
//! the status the clock owed.
//!
//! The tests assert RULES over a TABLE of inputs rather than one recorded call: every
//! documented sort field and order, every documented filter on each published bound, the
//! projection of each stored member into a `HyperParameterTuningJobSummary`, the paging
//! walk at every page size up to past the end of the result set, the documented
//! `MaxResults` default and the server-side ceiling, and the refusals the modelled
//! constraints require.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::ops::types::{
    HyperParameterTuningJobConfig, ResourceLimits, HYPER_PARAMETER_TUNING_JOB_STATUS_VALUES,
};
use service_com_amazonaws_sagemaker_sagemaker::state::{
    ComAmazonawsSagemakerSagemakerState, HyperParameterTuningJob, MAX_PAGE_SIZE,
};

use super::hyperparameter_tuning_job::valid_body;
use super::inference_deployment_lifecycle::{error_code, str_field, Emulator, ACCOUNT};

/// The region these tests sign for, so a seeded ARN and a minted one agree — the one
/// [`Emulator::call`] signs for.
const REGION: &str = "us-east-1";

/// The instant the fixture's timestamps hang off, so every bound in a table is exact
/// rather than relative to the test's wall clock.
const EPOCH_BASE_SECS: u64 = 1_700_000_000;

/// `MaxResults`' documented default for this operation ("The maximum number of tuning jobs
/// to return. The default value is 10." — smithy_query
/// operation=ListHyperParameterTuningJobs).
const DOCUMENTED_DEFAULT_MAX_RESULTS: usize = 10;

/// The `HyperParameterTuningJobStatus` members past which nothing more is owed, so
/// `HyperParameterTuningEndTime` is set exactly for them ("The date and time that the
/// tuning job ended" — `HyperParameterTuningJobSummary$HyperParameterTuningEndTime`).
const TERMINAL_STATUSES: [&str; 3] = ["Completed", "Failed", "Stopped"];

/// How long a poll for a created tuning job's own terminal status may take before the test
/// gives up.
///
/// A tuning job is over only once the training jobs it launched are, so the wait is for
/// that CONDITION rather than for a fixed time; this deadline is generous against the span
/// those jobs take so the test does not depend on how fast the host runs.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);

/// How long the poll below waits between reads.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Put a tuning job in the shared store, under the key `CreateHyperParameterTuningJob`
/// files it by: the name case-folded, which for these lower-case fixture names is the name
/// itself.
fn seed(emulator: &Emulator, job: HyperParameterTuningJob) {
    emulator
        .engine
        .state::<ComAmazonawsSagemakerSagemakerState>()
        .lock()
        .tuning_jobs
        .insert(job.name.to_lowercase(), job);
}

/// The keys the store holds, so a read can be shown not to change it.
fn stored_jobs(emulator: &Emulator) -> Vec<String> {
    emulator
        .engine
        .state::<ComAmazonawsSagemakerSagemakerState>()
        .lock()
        .tuning_jobs
        .keys()
        .cloned()
        .collect()
}

/// `ListHyperParameterTuningJobs` with `body`, requiring a 200.
async fn list(emulator: &Emulator, body: &Value) -> Value {
    emulator.ok("ListHyperParameterTuningJobs", body).await
}

/// `EPOCH_BASE_SECS + offset` as the epoch-seconds number `awsJson1_1` carries a
/// `Timestamp` as.
fn epoch_secs(offset: u64) -> i64 {
    i64::try_from(EPOCH_BASE_SECS + offset).expect("the fixture's instants fit an i64")
}

/// `EPOCH_BASE_SECS + offset` as a stored instant.
fn at(offset: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(EPOCH_BASE_SECS + offset)
}

/// A `hyper-parameter-tuning-job` ARN of the form this service mints
/// (`arn:aws:sagemaker:<region>:<account>:hyper-parameter-tuning-job/<name>`).
fn tuning_job_arn(name: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:hyper-parameter-tuning-job/{name}")
}

/// A stored tuning job: `created` and `modified` are offsets from [`EPOCH_BASE_SECS`], and
/// `HyperParameterTuningEndTime` is set exactly for the terminal statuses.
///
/// A row still in a non-terminal status is due to settle an hour from the test's own clock,
/// so the listing's clock-owed transition is not what these cases observe; the create round
/// trip below is where that transition is asserted. A seeded row carries no recorded run,
/// so the listing reports every counter at zero for it.
fn job(
    name: &str,
    status: &str,
    strategy: &str,
    created: u64,
    modified: u64,
) -> HyperParameterTuningJob {
    let terminal = TERMINAL_STATUSES.contains(&status);
    HyperParameterTuningJob {
        name: name.to_string(),
        arn: tuning_job_arn(name),
        config: HyperParameterTuningJobConfig {
            strategy: strategy.to_string(),
            resource_limits: ResourceLimits {
                max_number_of_training_jobs: Some(4),
                max_parallel_training_jobs: 2,
                max_runtime_in_seconds: None,
            },
            ..HyperParameterTuningJobConfig::default()
        },
        training_job_definition: None,
        training_job_definitions: None,
        warm_start_config: None,
        autotune: None,
        status: status.to_string(),
        failure_reason: None,
        tags: Vec::new(),
        creation_time: at(created),
        last_modified_time: at(modified),
        end_time: terminal.then(|| at(modified)),
        settles_at: if terminal {
            at(modified)
        } else {
            SystemTime::now() + Duration::from_secs(3600)
        },
        run: None,
    }
}

/// Four tuning jobs whose rows differ along name, status, strategy, creation time and
/// last-modified time (ordered the OPPOSITE way to creation time, so the two bounds cannot
/// be confused), and end time.
fn seed_fixture(emulator: &Emulator) {
    // The strategies are `HyperParameterTuningJobStrategyType`'s members (smithy_query
    // shape=HyperParameterTuningJobStrategyType), one per row.
    for record in [
        job("alpha-one", "InProgress", "Bayesian", 10, 40),
        job("beta-two", "Completed", "Random", 20, 30),
        job("demo-three", "Failed", "Hyperband", 30, 20),
        job("demo-four", "Stopped", "Grid", 40, 10),
    ] {
        seed(emulator, record);
    }
}

fn summaries(listed: &Value) -> Vec<Value> {
    listed
        .get("HyperParameterTuningJobSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| {
            panic!("HyperParameterTuningJobSummaries is a required output member: {listed}")
        })
}

/// The `HyperParameterTuningJobName`s a response lists, in the order it listed them.
fn listed_names(listed: &Value) -> Vec<String> {
    summaries(listed)
        .iter()
        .map(|summary| {
            summary
                .get("HyperParameterTuningJobName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

fn next_token(listed: &Value) -> Option<String> {
    listed
        .get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// RULE: with nothing stored, the listing answers 200 with an empty
/// `HyperParameterTuningJobSummaries` and no `NextToken` — never a 501, and never a token
/// to follow.
#[tokio::test]
async fn an_empty_store_lists_no_tuning_jobs() {
    let emulator = Emulator::new();

    // Rows: the bare call, and one carrying each filter — an absent resource is an empty
    // page for a listing whatever the request selected on.
    let cases = [
        ("no-members", json!({})),
        ("name-contains", json!({ "NameContains": "anything" })),
        ("status-equals", json!({ "StatusEquals": "InProgress" })),
        (
            "creation-bounds",
            json!({ "CreationTimeAfter": epoch_secs(0), "CreationTimeBefore": epoch_secs(100) }),
        ),
        (
            "max-results",
            json!({ "MaxResults": 100, "SortBy": "Name", "SortOrder": "Descending" }),
        ),
    ];

    for (case, body) in cases {
        let listed = list(&emulator, &body).await;
        assert_eq!(
            listed_names(&listed),
            Vec::<String>::new(),
            "case {case}: an empty store must list nothing, got {listed:?}"
        );
        assert_eq!(
            next_token(&listed),
            None,
            "case {case}: an empty page must carry no NextToken, got {listed:?}"
        );
    }
}

/// RULE: the listing orders the stored jobs by `SortBy` in `SortOrder`, defaulting to
/// `Name` / `Ascending` as those members' model docs state for this operation, and breaks a
/// tie on `HyperParameterTuningJobName` ascending in both directions.
#[tokio::test]
async fn the_listing_honours_every_documented_sort_field_and_order() {
    let emulator = Emulator::new();
    seed_fixture(&emulator);

    // `SortBy` is `Name | Status | CreationTime` and `SortOrder` is
    // `Ascending | Descending` (smithy_query operation=ListHyperParameterTuningJobs): the
    // rows below are every combination, plus the two defaults.
    let by_creation = ["alpha-one", "beta-two", "demo-three", "demo-four"];
    let by_name = ["alpha-one", "beta-two", "demo-four", "demo-three"];
    // `Completed` < `Failed` < `InProgress` < `Stopped`.
    let by_status = ["beta-two", "demo-three", "alpha-one", "demo-four"];

    let reversed = |order: [&'static str; 4]| {
        let mut rows = order.to_vec();
        rows.reverse();
        rows
    };

    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        // `SortBy`'s documented default for THIS operation is `Name`, and `SortOrder`'s is
        // `Ascending`.
        ("defaults", json!({}), by_name.to_vec()),
        (
            "creation-ascending",
            json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
            by_creation.to_vec(),
        ),
        (
            "creation-descending",
            json!({ "SortBy": "CreationTime", "SortOrder": "Descending" }),
            reversed(by_creation),
        ),
        (
            "name-ascending",
            json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
            by_name.to_vec(),
        ),
        (
            "name-descending",
            json!({ "SortBy": "Name", "SortOrder": "Descending" }),
            reversed(by_name),
        ),
        (
            "status-ascending",
            json!({ "SortBy": "Status", "SortOrder": "Ascending" }),
            by_status.to_vec(),
        ),
        (
            "status-descending",
            json!({ "SortBy": "Status", "SortOrder": "Descending" }),
            reversed(by_status),
        ),
        (
            "sort-order-only",
            json!({ "SortOrder": "Descending" }),
            reversed(by_name),
        ),
        (
            "sort-by-only",
            json!({ "SortBy": "CreationTime" }),
            by_creation.to_vec(),
        ),
    ];

    for (case, body, expected) in cases {
        let listed = list(&emulator, &body).await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {case}: ListHyperParameterTuningJobs order, got {listed:?}"
        );
    }
}

/// RULE: jobs sharing a sort key are ordered by `HyperParameterTuningJobName` ascending
/// whichever way the sort key runs, so a page boundary is stable.
#[tokio::test]
async fn jobs_sharing_a_sort_key_are_tie_broken_by_name_in_both_orders() {
    let emulator = Emulator::new();
    // Three jobs with one creation instant and one status: only the tie-break orders them.
    for name in ["c-job", "a-job", "b-job"] {
        seed(&emulator, job(name, "Completed", "Bayesian", 10, 10));
    }

    for (case, sort_by) in [("creation-tie", "CreationTime"), ("status-tie", "Status")] {
        for order in ["Ascending", "Descending"] {
            let listed = list(&emulator, &json!({ "SortBy": sort_by, "SortOrder": order })).await;
            assert_eq!(
                listed_names(&listed),
                vec!["a-job", "b-job", "c-job"],
                "case {case}/{order}: a shared sort key is tie-broken by name ascending, \
                 got {listed:?}"
            );
        }
    }
}

/// RULE: each documented filter selects on the job's stored value, every time bound is
/// inclusive, an omitted filter selects every job, and filters combine conjunctively.
#[tokio::test]
async fn every_documented_filter_selects_the_jobs_it_names() {
    let emulator = Emulator::new();
    seed_fixture(&emulator);

    // Rows differ along which filter is applied, the bound's position relative to the
    // stored instants (before, exactly on — the inclusive case — and after), the needle's
    // shape, and the status named. Ordered by name ascending so the expectation is exact.
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "no-filter",
            json!({}),
            vec!["alpha-one", "beta-two", "demo-four", "demo-three"],
        ),
        (
            "name-contains-prefix",
            json!({ "NameContains": "demo" }),
            vec!["demo-four", "demo-three"],
        ),
        (
            "name-contains-infix",
            json!({ "NameContains": "-" }),
            vec!["alpha-one", "beta-two", "demo-four", "demo-three"],
        ),
        (
            "name-contains-whole-name",
            json!({ "NameContains": "beta-two" }),
            vec!["beta-two"],
        ),
        ("name-contains-no-match", json!({ "NameContains": "gamma" }), vec![]),
        (
            "status-equals-completed",
            json!({ "StatusEquals": "Completed" }),
            vec!["beta-two"],
        ),
        (
            "status-equals-failed",
            json!({ "StatusEquals": "Failed" }),
            vec!["demo-three"],
        ),
        (
            "status-equals-in-progress",
            json!({ "StatusEquals": "InProgress" }),
            vec!["alpha-one"],
        ),
        (
            "status-equals-stopped",
            json!({ "StatusEquals": "Stopped" }),
            vec!["demo-four"],
        ),
        (
            "status-equals-stopping-none-stored",
            json!({ "StatusEquals": "Stopping" }),
            vec![],
        ),
        (
            // The bound lands exactly on beta-two's creation instant, and an inclusive
            // bound still selects it.
            "creation-after-inclusive",
            json!({ "CreationTimeAfter": epoch_secs(20) }),
            vec!["beta-two", "demo-four", "demo-three"],
        ),
        (
            "creation-before-inclusive",
            json!({ "CreationTimeBefore": epoch_secs(20) }),
            vec!["alpha-one", "beta-two"],
        ),
        (
            "creation-window-of-one-instant",
            json!({ "CreationTimeAfter": epoch_secs(20), "CreationTimeBefore": epoch_secs(20) }),
            vec!["beta-two"],
        ),
        (
            "creation-window-past-every-job",
            json!({ "CreationTimeAfter": epoch_secs(41) }),
            vec![],
        ),
        (
            "modified-after-inclusive",
            json!({ "LastModifiedTimeAfter": epoch_secs(30) }),
            vec!["alpha-one", "beta-two"],
        ),
        (
            "modified-before-inclusive",
            json!({ "LastModifiedTimeBefore": epoch_secs(20) }),
            vec!["demo-four", "demo-three"],
        ),
        (
            // The two time ranges are independent: a creation window that keeps three jobs
            // and a last-modified window that keeps two leave only their intersection.
            "creation-and-modified-windows",
            json!({
                "CreationTimeAfter": epoch_secs(20),
                "LastModifiedTimeAfter": epoch_secs(20),
            }),
            vec!["beta-two", "demo-three"],
        ),
        (
            "name-and-status",
            json!({ "NameContains": "demo", "StatusEquals": "Stopped" }),
            vec!["demo-four"],
        ),
        (
            "name-and-status-disjoint",
            json!({ "NameContains": "alpha", "StatusEquals": "Completed" }),
            vec![],
        ),
    ];

    for (case, body, expected) in cases {
        let mut request = json!({ "SortBy": "Name", "SortOrder": "Ascending" });
        for (key, value) in body.as_object().expect("a JSON object of filter members") {
            request[key] = value.clone();
        }
        let listed = list(&emulator, &request).await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {case}: ListHyperParameterTuningJobs selection, got {listed:?}"
        );
    }
}

/// One row of the projection table: a stored fixture job, and what its summary must carry.
/// `created` and `modified` are offsets from [`EPOCH_BASE_SECS`].
struct ExpectedSummary {
    name: &'static str,
    status: &'static str,
    strategy: &'static str,
    created: u64,
    modified: u64,
}

/// RULE: each listed job is projected into a `HyperParameterTuningJobSummary` carrying the
/// members the store holds for it — name, ARN, status, search strategy, creation and
/// last-modified instants, the resource limits its configuration declared, the end time
/// exactly where the job has one, and both required counter sets.
#[tokio::test]
async fn summaries_project_every_stored_member_of_each_listed_job() {
    let emulator = Emulator::new();
    seed_fixture(&emulator);

    let expected = [
        ExpectedSummary {
            name: "alpha-one",
            status: "InProgress",
            strategy: "Bayesian",
            created: 10,
            modified: 40,
        },
        ExpectedSummary {
            name: "beta-two",
            status: "Completed",
            strategy: "Random",
            created: 20,
            modified: 30,
        },
        ExpectedSummary {
            name: "demo-three",
            status: "Failed",
            strategy: "Hyperband",
            created: 30,
            modified: 20,
        },
        ExpectedSummary {
            name: "demo-four",
            status: "Stopped",
            strategy: "Grid",
            created: 40,
            modified: 10,
        },
    ];

    let listed = list(
        &emulator,
        &json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
    )
    .await;
    let summaries = summaries(&listed);
    assert_eq!(
        summaries.len(),
        expected.len(),
        "the fixture's jobs must all be listed, got {listed:?}"
    );

    for (summary, row) in summaries.iter().zip(expected) {
        let ExpectedSummary {
            name,
            status,
            strategy,
            created,
            modified,
        } = row;
        let case = name;
        assert_eq!(
            summary
                .get("HyperParameterTuningJobName")
                .and_then(Value::as_str),
            Some(name),
            "case {case}: HyperParameterTuningJobName, got {summary:?}"
        );
        assert_eq!(
            summary
                .get("HyperParameterTuningJobArn")
                .and_then(Value::as_str),
            Some(tuning_job_arn(name).as_str()),
            "case {case}: HyperParameterTuningJobArn, got {summary:?}"
        );
        assert_eq!(
            summary
                .get("HyperParameterTuningJobStatus")
                .and_then(Value::as_str),
            Some(status),
            "case {case}: HyperParameterTuningJobStatus, got {summary:?}"
        );
        assert_eq!(
            summary.get("Strategy").and_then(Value::as_str),
            Some(strategy),
            "case {case}: Strategy, got {summary:?}"
        );
        assert_eq!(
            summary.get("CreationTime").and_then(Value::as_i64),
            Some(epoch_secs(created)),
            "case {case}: CreationTime, got {summary:?}"
        );
        assert_eq!(
            summary.get("LastModifiedTime").and_then(Value::as_i64),
            Some(epoch_secs(modified)),
            "case {case}: LastModifiedTime, got {summary:?}"
        );
        assert_eq!(
            summary
                .get("HyperParameterTuningEndTime")
                .and_then(Value::as_i64),
            TERMINAL_STATUSES
                .contains(&status)
                .then(|| epoch_secs(modified)),
            "case {case}: HyperParameterTuningEndTime must be present exactly where the job \
             ended, got {summary:?}"
        );
        assert_eq!(
            summary.get("ResourceLimits"),
            Some(&json!({ "MaxNumberOfTrainingJobs": 4, "MaxParallelTrainingJobs": 2 })),
            "case {case}: ResourceLimits must be the stored configuration's, got {summary:?}"
        );
        // A seeded job launched nothing, so every counter is present and zero rather than
        // absent: both counter members are modelled required.
        assert_eq!(
            summary.get("TrainingJobStatusCounters"),
            Some(&json!({
                "Completed": 0,
                "InProgress": 0,
                "RetryableError": 0,
                "NonRetryableError": 0,
                "Stopped": 0,
            })),
            "case {case}: TrainingJobStatusCounters, got {summary:?}"
        );
        assert_eq!(
            summary.get("ObjectiveStatusCounters"),
            Some(&json!({ "Succeeded": 0, "Pending": 0, "Failed": 0 })),
            "case {case}: ObjectiveStatusCounters, got {summary:?}"
        );
    }
}

/// RULE: paging with `MaxResults` walks the whole ordered result exactly once — each page
/// holds at most `MaxResults` entries, a `NextToken` is present only while more remain, and
/// feeding it back resumes immediately after the previous page.
#[tokio::test]
async fn paging_walks_the_whole_ordered_result_exactly_once() {
    let emulator = Emulator::new();
    seed_fixture(&emulator);
    let ordered = vec!["alpha-one", "beta-two", "demo-four", "demo-three"];

    // Rows: every page size from one entry up to past the end of the result set.
    // `MaxResults` is `range 1..100` (smithy_query
    // operation=ListHyperParameterTuningJobs), so 1 and 100 are the published bounds.
    for page_size in [1_i64, 2, 3, 4, 5, 100] {
        let case = format!("MaxResults={page_size}");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            pages += 1;
            assert!(pages <= 10, "case {case}: paging must terminate, saw {seen:?}");
            let mut body = json!({
                "SortBy": "Name",
                "SortOrder": "Ascending",
                "MaxResults": page_size,
            });
            if let Some(ref value) = token {
                body["NextToken"] = Value::String(value.clone());
            }
            let listed = list(&emulator, &body).await;
            let names = listed_names(&listed);
            assert!(
                names.len() as i64 <= page_size,
                "case {case}: a page must hold at most {page_size} entries, got {names:?}"
            );
            seen.extend(names);
            token = next_token(&listed);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            seen, ordered,
            "case {case}: the walk must cover the ordered result exactly once"
        );
    }

    // A token that names no boundary of this result set is refused rather than silently
    // restarting the listing.
    for (case, token) in [
        ("not-hex", "not-a-token"),
        // Well-formed, but names a job no longer in the result set.
        ("unknown-boundary", "6e6f2d73756368"),
    ] {
        let (status, parsed) = emulator
            .call(
                "ListHyperParameterTuningJobs",
                &json!({ "NextToken": token }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            "ValidationException",
            "case {case}: error code, got {parsed:?}"
        );
    }
}

/// RULE: an absent `MaxResults` takes this operation's documented default of 10, an
/// explicit one is capped by the service's own ceiling so no single call serialises the
/// whole store, and the resume token still walks the full set.
#[tokio::test]
async fn the_page_takes_the_documented_default_and_is_capped_server_side() {
    let ceiling = usize::try_from(MAX_PAGE_SIZE).expect("the page ceiling is positive");
    let stored = ceiling + 7;

    let emulator = Emulator::new();
    for index in 0..stored {
        let offset = index as u64;
        seed(
            &emulator,
            job(
                &format!("job-{index:03}"),
                "Completed",
                "Bayesian",
                offset,
                offset,
            ),
        );
    }

    for (case, body, expected_page) in [
        ("no-max-results", json!({}), DOCUMENTED_DEFAULT_MAX_RESULTS),
        ("max-results-at-the-bound", json!({ "MaxResults": 100 }), ceiling),
        ("max-results-below-the-ceiling", json!({ "MaxResults": 7 }), 7),
        ("max-results-at-the-low-bound", json!({ "MaxResults": 1 }), 1),
    ] {
        let mut request = json!({ "SortBy": "Name", "SortOrder": "Ascending" });
        for (key, value) in body.as_object().expect("a JSON object of extra members") {
            request[key] = value.clone();
        }
        let listed = list(&emulator, &request).await;
        let names = listed_names(&listed);
        assert_eq!(
            names.len(),
            expected_page,
            "case {case}: page size, got {} entries",
            names.len()
        );
        assert!(
            next_token(&listed).is_some(),
            "case {case}: entries remain, so a NextToken must be present, got {listed:?}"
        );
    }

    // The capped walk still reaches every stored job exactly once.
    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut body = json!({ "SortBy": "Name", "SortOrder": "Ascending" });
        if let Some(ref value) = token {
            body["NextToken"] = Value::String(value.clone());
        }
        let listed = list(&emulator, &body).await;
        let names = listed_names(&listed);
        assert!(
            names.len() <= ceiling,
            "case capped-walk: a page must never exceed the ceiling, got {} entries",
            names.len()
        );
        seen.extend(names);
        token = next_token(&listed);
        if token.is_none() {
            break;
        }
    }
    assert_eq!(
        seen.len(),
        stored,
        "case capped-walk: the walk must cover every stored job exactly once, got {} entries",
        seen.len()
    );
}

/// RULE: the listing reports what `CreateHyperParameterTuningJob` stored, and the terminal
/// status the clock owes shows up in the summary exactly as
/// `DescribeHyperParameterTuningJob` reports it.
#[tokio::test]
async fn created_jobs_are_listed_and_their_clock_owed_status_matches_describe() {
    let emulator = Emulator::new();

    // Rows differ along the name's shape, which the listing projects verbatim. Each create
    // launches one training job, so the tuning job's own work is bounded.
    let names = ["t", "job1", "demo-tuning-job-with-hyphens"];
    for name in names {
        let mut body = valid_body(name);
        body["HyperParameterTuningJobConfig"]["ResourceLimits"] =
            json!({ "MaxNumberOfTrainingJobs": 1, "MaxParallelTrainingJobs": 1 });
        let created = emulator
            .ok("CreateHyperParameterTuningJob", &body)
            .await;
        assert_eq!(
            str_field(&created, "HyperParameterTuningJobArn"),
            tuning_job_arn(name),
            "case {name}: CreateHyperParameterTuningJob ARN, got {created:?}"
        );
    }

    // Every created job is listed under the strategy and limits its create declared.
    let running = list(&emulator, &json!({ "SortBy": "Name", "SortOrder": "Ascending" })).await;
    assert_eq!(
        listed_names(&running),
        vec!["demo-tuning-job-with-hyphens", "job1", "t"],
        "case fresh: every created job is listed, got {running:?}"
    );
    for summary in summaries(&running) {
        let case = str_field(&summary, "HyperParameterTuningJobName");
        assert_eq!(
            summary.get("Strategy").and_then(Value::as_str),
            Some("Bayesian"),
            "case {case}: the created job's own search strategy, got {summary:?}"
        );
        assert_eq!(
            summary.get("ResourceLimits"),
            Some(&json!({ "MaxNumberOfTrainingJobs": 1, "MaxParallelTrainingJobs": 1 })),
            "case {case}: the created job's own resource limits, got {summary:?}"
        );
    }

    // Wait for the CONDITION — every created job out of `InProgress` — rather than for a
    // span, because the job's terminal status falls due only once its launched training
    // jobs are over.
    let deadline = ::std::time::Instant::now() + TERMINAL_DEADLINE;
    let settled = loop {
        let listed = list(&emulator, &json!({ "SortBy": "Name", "SortOrder": "Ascending" })).await;
        let still_running = summaries(&listed).into_iter().any(|summary| {
            summary
                .get("HyperParameterTuningJobStatus")
                .and_then(Value::as_str)
                == Some("InProgress")
        });
        if !still_running {
            break listed;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "the created tuning jobs never settled, last read {listed}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };

    for summary in summaries(&settled) {
        let name = str_field(&summary, "HyperParameterTuningJobName");
        let described = emulator
            .ok(
                "DescribeHyperParameterTuningJob",
                &json!({ "HyperParameterTuningJobName": name }),
            )
            .await;
        for member in [
            "HyperParameterTuningJobStatus",
            "HyperParameterTuningEndTime",
            "LastModifiedTime",
            "TrainingJobStatusCounters",
            "ObjectiveStatusCounters",
        ] {
            assert_eq!(
                summary.get(member),
                described.get(member),
                "case {name}: the summary's {member} must be the one the reader reports, \
                 got {summary:?} and {described:?}"
            );
        }
        // The tuning job's work IS the training jobs it launched, so a settled job counts
        // at least the one each create here launched — whichever status that child reached.
        let counted: i64 = summary
            .get("TrainingJobStatusCounters")
            .and_then(Value::as_object)
            .map(|counters| counters.values().filter_map(Value::as_i64).sum())
            .unwrap_or_default();
        assert!(
            counted > 0,
            "case {name}: a settled job counts the training jobs it launched, got {summary:?}"
        );
    }

    // The transition happened once: a later listing answers exactly the same.
    let again = list(&emulator, &json!({ "SortBy": "Name", "SortOrder": "Ascending" })).await;
    assert_eq!(
        again, settled,
        "case stable: the settled listing must be stable across reads, got {again:?} then \
         {settled:?}"
    );
}

/// RULE: listing is a report — it changes nothing, so a second identical call answers
/// identically and the store still holds exactly what it held.
#[tokio::test]
async fn listing_changes_nothing_a_later_caller_sees() {
    let emulator = Emulator::new();
    seed_fixture(&emulator);
    let before = stored_jobs(&emulator);

    let cases = [
        ("no-members", json!({})),
        ("max-results", json!({ "MaxResults": 2 })),
        (
            "filtered",
            json!({ "StatusEquals": "Completed", "SortBy": "Name" }),
        ),
        (
            "time-bounded",
            json!({ "CreationTimeAfter": epoch_secs(10), "SortBy": "Status" }),
        ),
    ];

    for (case, body) in cases {
        let first = list(&emulator, &body).await;
        let second = list(&emulator, &body).await;
        assert_eq!(
            first, second,
            "case {case}: a repeated read must answer identically, got {first:?} then {second:?}"
        );
        assert_eq!(
            stored_jobs(&emulator),
            before,
            "case {case}: a read must not change the store"
        );
    }
}

/// RULE: a request outside a member's modelled constraint, or naming a value its enum does
/// not hold, is refused with HTTP 400 — never a 200 listing something, and never a 501.
#[tokio::test]
async fn requests_outside_the_modelled_constraints_are_refused() {
    let emulator = Emulator::new();
    seed_fixture(&emulator);

    // Rows: each published bound of this operation's members and one past it —
    // `MaxResults` range 1..100 and `NameContains` len 0..63 with pattern
    // `^[a-zA-Z0-9\-]+$` (smithy_query operation=ListHyperParameterTuningJobs) — plus a
    // value outside each enum.
    let within: Vec<(&str, Value)> = vec![
        ("max-results-at-1", json!({ "MaxResults": 1 })),
        ("max-results-at-100", json!({ "MaxResults": 100 })),
        (
            "name-contains-at-63",
            json!({ "NameContains": "a".repeat(63) }),
        ),
    ];
    for (case, body) in within {
        let (status, parsed) = emulator
            .call("ListHyperParameterTuningJobs", &body)
            .await;
        assert_eq!(
            status, 200,
            "case {case}: a value on the published bound is accepted, got {status} with {parsed}"
        );
    }

    let mut refused: Vec<(String, Value)> = vec![
        ("max-results-below-1".to_string(), json!({ "MaxResults": 0 })),
        (
            "max-results-above-100".to_string(),
            json!({ "MaxResults": 101 }),
        ),
        (
            "name-contains-past-63".to_string(),
            json!({ "NameContains": "a".repeat(64) }),
        ),
        (
            "name-contains-outside-pattern".to_string(),
            json!({ "NameContains": "bad_name" }),
        ),
        ("sort-by-unknown".to_string(), json!({ "SortBy": "EndTime" })),
        ("sort-by-wrong-case".to_string(), json!({ "SortBy": "name" })),
        (
            "sort-order-wrong-case".to_string(),
            json!({ "SortOrder": "ascending" }),
        ),
        (
            "status-equals-unknown".to_string(),
            json!({ "StatusEquals": "Pending" }),
        ),
    ];
    // Each `HyperParameterTuningJobStatus` member lower-cased is NOT that member, so none
    // of them is accepted in the wrong case either. The catalogue is the generated value
    // list, so these rows cover the members the model declares rather than a transcription.
    for status in HYPER_PARAMETER_TUNING_JOB_STATUS_VALUES {
        refused.push((
            format!("status-equals-wrong-case-{status}"),
            json!({ "StatusEquals": status.to_lowercase() }),
        ));
    }

    for (case, body) in refused {
        let (status, parsed) = emulator
            .call("ListHyperParameterTuningJobs", &body)
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {parsed}"
        );
    }

    // A refused request changed nothing: the fixture still lists in full.
    let listed = list(&emulator, &json!({})).await;
    assert_eq!(
        listed_names(&listed).len(),
        4,
        "a refused request must leave the store untouched, got {listed:?}"
    );
}
