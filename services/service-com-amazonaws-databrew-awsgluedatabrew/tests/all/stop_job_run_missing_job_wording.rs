// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: a not-found refusal interpolates the identifier of the RESOURCE whose
//! lookup failed — the path label addressing that resource — and never another label the same
//! request carries. `StopJobRun` binds two required labels
//! (`POST /jobs/{Name}/jobRun/{RunId}/stopJobRun`), and the resource its 404 is about is the
//! JOB: so the refusal states the `Name` label, in the definite-article predicate the
//! run-addressing sites word a job miss in — fixed text `The job ` / ` wasn't found`, with no
//! terminating period.
//!
//! The table spans what the rule generalises over: the form of the job name the sentence names
//! (the modelled `JobName` bounds — `len 1..240` — a plain name, each published bound, and a
//! name carrying a space) crossed with the form of the run id the request also carried (the
//! modelled `JobRunId` bounds — `len 1..255` — an id of the shape this service mints and one of
//! no shape it mints, at each published bound), because neither the run id nor the length of
//! the job name may change which identifier the refusal reports or which sentence it is stated
//! in. The neighbours that must NOT be reworded are asserted beside it: the run READ's and the
//! run LISTING's own sentence, which ends in a period, the (job, run) PAIR sentence of a run an
//! existing job never minted, and the bare-kind sentence every lookup of the job's own
//! definition states.

use serde_json::json;

use crate::databrew_harness::{label, Emulator, Reply, ROLE_ARN};

/// The sentence the run STOP words a missing JOB with, in its period-less form: the
/// definite article, the kind in lower case, the JOB NAME whose lookup failed and the
/// predicate.
fn stop_missing_job_message(job: &str) -> String {
    format!("The job {job} wasn't found")
}

/// The sentence the run READ and the run LISTING state for a missing job — the form that
/// ends in a period, about that same JOB NAME.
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
            format!("jr_{}", "a".repeat(64)),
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
            &format!("/jobs/{}/jobRun/{}/stopJobRun", label(job), label(run_id)),
            None,
        )
        .await
}

/// A stop addressed at a job this account holds nothing under is refused 404
/// `ResourceNotFoundException` whose message states the JOB NAME whose lookup failed, in the
/// run-addressing definite-article form with no terminating period — whatever the job name's
/// form and whatever run id the request carried.
#[tokio::test]
async fn a_stop_of_a_missing_job_states_the_job_name_in_the_article_form() {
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
            // The run id is NOT what this refusal reports: the resource that could not be
            // resolved is the job, so the sentence naming the run id is a different string
            // from the one answered.
            assert_ne!(
                refused.error_message(),
                stop_missing_job_message(&run_id),
                "case {case:?}: the stop must name the job whose lookup failed, not the run \
                 id, got {:?}",
                refused.error_message()
            );
        }
    }
}

/// The reported identifier is a function of the REQUEST's job name: two stops differing only
/// in the job name answer two different messages, while two stops of one missing job under
/// two different run ids answer the same one.
#[tokio::test]
async fn the_stop_sentence_tracks_the_job_name_and_not_the_run_id() {
    let emulator = Emulator::new();

    let absent = "no-such-job";
    let other_absent = "another-absent-job";
    let first_run = "jr_000000000000000000000001";
    let second_run = "jr_000000000000000000000002";

    let first = stop(&emulator, absent, first_run).await;
    let second = stop(&emulator, other_absent, first_run).await;
    assert_eq!(
        (first.error_message(), second.error_message()),
        (
            stop_missing_job_message(absent),
            stop_missing_job_message(other_absent)
        ),
        "case \"two jobs, one run id\": each stop names the job it failed to resolve, got {:?} \
         and {:?}",
        first.error_message(),
        second.error_message()
    );

    let other_run = stop(&emulator, absent, second_run).await;
    assert_eq!(
        other_run.error_message(),
        first.error_message(),
        "case \"one job, two run ids\": the run id is no part of this refusal's sentence, got \
         {:?} and {:?}",
        other_run.error_message(),
        first.error_message()
    );
}

/// The identifier the refusal names is the one the CALLER asked about: a job whose own run
/// this service minted, deleted and then addressed again, is reported back verbatim — so a
/// client matching the message against the job name it asked to stop finds it, and never the
/// run id it was handed.
#[tokio::test]
async fn the_refusal_names_the_job_the_caller_asked_to_stop() {
    let emulator = Emulator::new();

    let job = "minted-run-job";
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
        "the job whose run is minted must be created, got {} {:?}",
        created.status, created.body
    );
    let started = emulator
        .call("POST", &format!("/jobs/{job}/startJobRun"), None)
        .await;
    assert_eq!(
        started.status, 200,
        "the run must be started, got {} {:?}",
        started.status, started.body
    );
    let minted = started.text("RunId");
    assert!(
        !minted.is_empty(),
        "case \"a minted run id\": the start must answer a run id, got {:?}",
        started.body
    );

    // With the job gone, the stop of that very run id is refused about the JOB the caller
    // named, and the minted id appears nowhere in the sentence.
    let deleted = emulator
        .call("DELETE", &format!("/jobs/{job}"), None)
        .await;
    assert_eq!(
        deleted.status, 200,
        "the job must be deleted, got {} {:?}",
        deleted.status, deleted.body
    );
    let refused = stop(&emulator, job, &minted).await;
    assert_eq!(
        (refused.status, refused.error_message()),
        (404, stop_missing_job_message(job)),
        "case \"a minted run id\": expected the refusal to name the job, got {} {:?}",
        refused.status,
        refused.error_message()
    );
    assert!(
        !refused.error_message().contains(&minted),
        "case \"a minted run id\": the run id is no part of the sentence, got {:?}",
        refused.error_message()
    );
}

/// The site decides the wording, and nothing else does: the run READ and the run LISTING state
/// their own period-ended sentence about the same job name, a run of an EXISTING job states the
/// pair sentence, and the lookups of the job's own definition keep the bare-kind sentence their
/// kind is worded with.
#[tokio::test]
async fn the_neighbouring_sites_keep_their_own_sentences() {
    let emulator = Emulator::new();

    let absent = "no-such-job";
    let run_id = "jr_000000000000000000000001";

    // The run READ of the same missing job: the article sentence about the JOB NAME, ending
    // in a period.
    let described = emulator
        .call("GET", &format!("/jobs/{absent}/jobRun/{run_id}"), None)
        .await;
    assert_eq!(
        described.error_message(),
        described_missing_job_message(absent),
        "case \"DescribeJobRun of a missing job\": expected the read's own sentence, got {:?}",
        described.error_message()
    );

    // The run LISTING of the same missing job states that same article sentence: it, too,
    // addresses the job's runs rather than the job.
    let listed = emulator
        .call("GET", &format!("/jobs/{absent}/jobRuns"), None)
        .await;
    assert_eq!(
        listed.error_message(),
        described_missing_job_message(absent),
        "case \"ListJobRuns of a missing job\": expected the run sites' article sentence, got {:?}",
        listed.error_message()
    );

    // The stop states its own period-less form about that same job name, so the read's
    // sentence is not its sentence.
    let stopped = stop(&emulator, absent, run_id).await;
    assert_eq!(
        stopped.error_message(),
        stop_missing_job_message(absent),
        "case \"StopJobRun of a missing job\": expected the job name in the period-less form, \
         got {:?}",
        stopped.error_message()
    );
    assert_ne!(
        stopped.error_message(),
        described.error_message(),
        "case \"the two run sites\": each states its own recorded form, got {:?} twice",
        stopped.error_message()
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

    // An operation bound at the job's own definition addresses no run, so it states the
    // sentence the job kind's own lookups state, about the job name — while the run START,
    // which mints a run of the job, states the run sites' sentence about the job name.
    for (case, method, uri) in [
        ("DescribeJob", "GET", format!("/jobs/{absent}")),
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
    let started = emulator
        .call("POST", &format!("/jobs/{absent}/startJobRun"), None)
        .await;
    assert_eq!(
        started.error_message(),
        described_missing_job_message(absent),
        "case \"StartJobRun\": expected the run sites' article sentence, got {:?}",
        started.error_message()
    );
}
