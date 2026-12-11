// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: a `ResourceNotFoundException` message is worded by the SITE that
//! states it — the operation together with the kind of resource it addressed — so a refusal
//! takes its kind's own sentence only where the site is not recorded wording it
//! differently. The two run-addressing operations (`DescribeJobRun` and `StopJobRun`, which
//! the model binds to `Name` + `RunId` path labels) state a missing JOB with the definite
//! article and the kind in LOWER case, where every plain job lookup states the capitalised
//! bare kind; the stop's sentence carries no terminating period while the read's does. The
//! only VARIABLE part of either sentence is the identifier the request looked the job up
//! by, taken from the `Name` path label.
//!
//! The table spans what the rule generalises over: the form of the job name the refusal
//! names (the modelled `JobName` bounds — `len 1..240` — a plain name and a name carrying
//! a space) crossed with the form of the run id the stop addressed (the `db_` shape this
//! service mints, a shape it mints nothing of, and the modelled `JobRunId` bounds,
//! `len 1..255`), because neither the run id nor the length of the name may change which
//! sentence a job miss is stated in. The neighbours that must NOT be reworded are asserted
//! beside it: the run READ's own sentence, the (job, run) PAIR sentence of a run an existing
//! job never minted, and the bare-kind sentence every job-only lookup states.

use serde_json::json;

use crate::databrew_harness::{label, Emulator, Reply, ROLE_ARN};

/// The sentence a run-addressing operation words a missing JOB with, in the stop's
/// period-less form: the definite article, the kind in lower case, the identifier the
/// request carried and the predicate.
fn stop_missing_job_message(job: &str) -> String {
    format!("The job {job} wasn't found")
}

/// The same sentence as the run READ states it — the one form that ends in a period.
fn described_missing_job_message(job: &str) -> String {
    format!("The job {job} wasn't found.")
}

/// The sentence a run of an EXISTING job that was never minted is refused with: the pair
/// of identifiers the request carried.
fn pair_message(job: &str, run_id: &str) -> String {
    format!("Job Run with job name: {job} and runId: {run_id} was not found.")
}

/// The forms a job name takes. `JobName` is `len 1..240` and the name may carry a space
/// (`smithy_query(query="shape", shape="JobName")` and
/// `StopJobRunRequest$Name`'s own documentation).
fn job_name_forms() -> Vec<(&'static str, String)> {
    vec![
        ("a plain name", "stop-absent-job".to_string()),
        ("one character, the modelled minimum", "j".to_string()),
        ("240 characters, the modelled maximum", "j".repeat(240)),
        ("a name carrying a space", "a job with a space".to_string()),
    ]
}

/// The forms a run id takes. `JobRunId` is `len 1..255` and states no pattern
/// (`smithy_query(query="shape", shape="JobRunId")`), so a caller may address a run by any
/// text of that length — including one shaped like the ids this service mints and one
/// shaped like nothing it mints.
fn run_id_forms() -> Vec<(&'static str, String)> {
    vec![
        (
            "an id of the shape this service mints",
            format!("db_{}", "a".repeat(64)),
        ),
        (
            "an id of no shape this service mints",
            "not-an-id-this-service-mints".to_string(),
        ),
        ("one character, the modelled minimum", "r".to_string()),
        ("255 characters, the modelled maximum", "r".repeat(255)),
    ]
}

/// `StopJobRun` on `job`/`run_id`.
async fn stop(emulator: &Emulator, job: &str, run_id: &str) -> Reply {
    emulator
        .call(
            "POST",
            &format!(
                "/jobs/{}/jobRun/{}/stopJobRun",
                label(job),
                label(run_id)
            ),
            None,
        )
        .await
}

/// A stop addressed at a job this account holds nothing under is refused 404
/// `ResourceNotFoundException` whose message states the job in the run-addressing
/// definite-article form, with no terminating period — whatever the name's form and
/// whatever run id was asked for.
#[tokio::test]
async fn a_stop_of_a_missing_job_states_the_job_in_the_article_form() {
    let emulator = Emulator::new();

    for (name_form, job) in job_name_forms() {
        for (id_form, run_id) in run_id_forms() {
            let case = format!("{name_form} / {id_form}");
            let refused = stop(&emulator, &job, &run_id).await;
            assert_eq!(
                (refused.status, refused.error_type.as_deref()),
                (404, Some("ResourceNotFoundException")),
                "case {case:?}: expected 404 ResourceNotFoundException, got {} {:?}",
                refused.status,
                refused.body
            );
            let expected = stop_missing_job_message(&job);
            assert_eq!(
                refused.error_message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.error_message()
            );
        }
    }
}

/// The site decides the wording and nothing else does: the run READ states its own
/// sentence for the same missing job, a run of an EXISTING job states the pair sentence,
/// and the job-only lookups keep the bare-kind sentence their kind is worded with.
#[tokio::test]
async fn the_neighbouring_sites_keep_their_own_sentences() {
    let emulator = Emulator::new();

    let absent = "no-such-job";
    let run_id = "db_000000000000000000000001";

    // The run READ of the same missing job: the article sentence, ending in a period.
    let described = emulator
        .call("GET", &format!("/jobs/{absent}/jobRun/{run_id}"), None)
        .await;
    assert_eq!(
        described.error_message(),
        described_missing_job_message(absent),
        "case \"DescribeJobRun of a missing job\": expected the read's own sentence, got {:?}",
        described.error_message()
    );

    // The two run-addressing sentences differ only in that period, so the stop's is a
    // prefix of the read's and not the same string.
    let stopped = stop(&emulator, absent, run_id).await;
    assert_ne!(
        stopped.error_message(),
        described.error_message(),
        "case \"the two run sites\": each states its own recorded form, got {:?} twice",
        stopped.error_message()
    );

    // The message is a function of the REQUEST: another missing job is named in the stop's
    // sentence too.
    let other = stop(&emulator, "another-absent-job", run_id).await;
    assert_eq!(
        other.error_message(),
        stop_missing_job_message("another-absent-job"),
        "case \"another missing job\": the stop must name the job asked for, got {:?}",
        other.error_message()
    );

    // A job that DOES exist: the run half is what did not resolve, and the pair sentence
    // the READ states for it is untouched — while the stop of an id the job holds nothing
    // under is served, as a stop only ASKS for a run to be stopped.
    let job = "stoppable-job";
    let created = emulator
        .call(
            "POST",
            "/recipeJobs",
            Some(json!({
                "Name": job,
                "RoleArn": ROLE_ARN,
                "Outputs": [{"Location": {"Bucket": "brew-bucket", "Key": "out/"}}],
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the job whose runs are addressed must be created, got {} {:?}",
        created.status, created.body
    );
    let pair_miss = emulator
        .call("GET", &format!("/jobs/{job}/jobRun/{run_id}"), None)
        .await;
    assert_eq!(
        pair_miss.error_message(),
        pair_message(job, run_id),
        "case \"a run an existing job never minted\": expected the pair sentence, got {:?}",
        pair_miss.error_message()
    );
    let stopped_unknown = stop(&emulator, job, run_id).await;
    assert_eq!(
        stopped_unknown.status, 200,
        "case \"a stop of an unminted run of an existing job\": expected it served, got {} {:?}",
        stopped_unknown.status, stopped_unknown.body
    );

    // A lookup addressed by the job name ALONE is no run site, so it states the sentence
    // the job kind's own lookups state.
    for (case, method, uri) in [
        ("DescribeJob", "GET", format!("/jobs/{absent}")),
        ("ListJobRuns", "GET", format!("/jobs/{absent}/jobRuns")),
        ("StartJobRun", "POST", format!("/jobs/{absent}/startJobRun")),
        ("DeleteJob", "DELETE", format!("/jobs/{absent}")),
    ] {
        let refused = emulator.call(method, &uri, None).await;
        assert_eq!(
            refused.error_message(),
            format!("Job {absent} wasn't found."),
            "case {case:?}: a job-only lookup keeps the job kind's sentence, got {:?}",
            refused.error_message()
        );
    }
}
