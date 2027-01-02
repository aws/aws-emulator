// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: `StopJobRun` ASKS for a run of a job to be stopped, and answers
//! the `RunId` the request carried (model: `StopJobRunResponse$RunId` against the
//! operation's own `RunId` `httpLabel`). The JOB is what has to resolve: a run id the job
//! holds nothing under leaves nothing to move, so the request is answered with that id, no
//! run is recorded for it, and the job keeps exactly the runs it had — while a job this
//! account does not hold is refused the modelled `ResourceNotFoundException`.
//!
//! The table spans what the rule generalises over: how the unresolved id is unresolved (an
//! id nothing minted, an id that belongs to ANOTHER job's run) and its form (the `jr_` plus
//! 64 hexadecimal characters this service mints, the shortest id the model admits and one
//! at its 255-character maximum — model: `JobRunId`, len 1..255, which states no pattern).

use serde_json::json;

use crate::databrew_harness::{poll_until_terminal, Emulator, ROLE_ARN};

/// The job every stop below addresses, and the one a run really is minted for.
const JOB: &str = "stoppable-job";

/// Another job of the same account, whose run id the table addresses against [`JOB`].
const OTHER_JOB: &str = "other-job";

/// The dataset both jobs read.
const DATASET: &str = "stop-ds";

/// The bucket the dataset's object and both jobs' outputs live in.
const BUCKET: &str = "brew-stops";

/// An emulator holding the two jobs and one started run of each.
async fn emulator_with_jobs() -> Emulator {
    let emulator = Emulator::with_object_store_and_iam();
    emulator.given_bucket(BUCKET).await;
    emulator
        .given_object(BUCKET, "in/stop.csv", "name,size\nhalyard,2\n")
        .await;
    let created = emulator
        .call(
            "POST",
            "/datasets",
            Some(json!({
                "Name": DATASET,
                "Format": "CSV",
                "Input": {"S3InputDefinition": {"Bucket": BUCKET, "Key": "in/stop.csv"}},
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the dataset must be created, got {} {:?}",
        created.status, created.body
    );
    for job in [JOB, OTHER_JOB] {
        let created = emulator
            .call(
                "POST",
                "/recipeJobs",
                Some(json!({
                    "Name": job,
                    "DatasetName": DATASET,
                    "RoleArn": ROLE_ARN,
                    "Outputs": [{"Location": {"Bucket": BUCKET, "Key": format!("{job}/")}}],
                })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "the job {job} must be created, got {} {:?}",
            created.status, created.body
        );
    }
    emulator
}

/// `StartJobRun` on `job`, answering the id it minted.
async fn start(emulator: &Emulator, job: &str) -> String {
    let started = emulator
        .call("POST", &format!("/jobs/{job}/startJobRun"), None)
        .await;
    assert_eq!(
        started.status, 200,
        "StartJobRun must be served for {job}, got {} {:?}",
        started.status, started.body
    );
    started.text("RunId")
}

/// The ids of the runs `ListJobRuns` reports for `job`.
///
/// The IDS rather than the whole listing: a run moves through its own states while the
/// clock carries it to the one its work reached, and what these cases are about is which
/// runs the job holds.
async fn run_ids_of(emulator: &Emulator, job: &str) -> Vec<String> {
    emulator
        .call("GET", &format!("/jobs/{job}/jobRuns"), None)
        .await
        .member("JobRuns")
        .as_array()
        .map(|runs| {
            runs.iter()
                .map(|run| run["RunId"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn stopping_a_run_the_job_does_not_hold_answers_the_id_and_records_nothing() {
    let emulator = emulator_with_jobs().await;
    let own_run = start(&emulator, JOB).await;
    let other_run = start(&emulator, OTHER_JOB).await;

    // (case, the id the stop addresses against JOB)
    let cases = [
        (
            "an id nothing minted, in the form this service mints",
            format!("jr_{}", "e".repeat(64)),
        ),
        ("another job's run id", other_run.clone()),
        ("the shortest id the model admits", "x".to_string()),
        ("an id at the model's maximum length", "z".repeat(255)),
    ];

    let before = run_ids_of(&emulator, JOB).await;
    for (case, run_id) in &cases {
        let stopped = emulator
            .call(
                "POST",
                &format!("/jobs/{JOB}/jobRun/{run_id}/stopJobRun"),
                None,
            )
            .await;
        assert_eq!(
            stopped.status, 200,
            "case {case:?}: expected the stop to be served, got {} {:?}",
            stopped.status, stopped.body
        );
        assert_eq!(
            stopped.text("RunId"),
            *run_id,
            "case {case:?}: the stop must answer the id it addressed, got {:?}",
            stopped.body
        );
        assert_eq!(
            run_ids_of(&emulator, JOB).await,
            before,
            "case {case:?}: the stop must record no run for an id the job holds nothing under"
        );
        let described = emulator
            .call("GET", &format!("/jobs/{JOB}/jobRun/{run_id}"), None)
            .await;
        assert_eq!(
            described.status, 404,
            "case {case:?}: the job holds no run under that id, got {} {:?}",
            described.status, described.body
        );
    }

    // The other job's own run is untouched by a stop addressed to the wrong job: the run
    // the pair really resolves to is the only one a stop can move, so this one still reaches
    // the state its own work settled rather than the stop's.
    let other = poll_until_terminal(&emulator, &format!("/jobs/{OTHER_JOB}/jobRun/{other_run}"))
        .await;
    assert_eq!(
        other.status, 200,
        "the other job's run must still resolve under its own job, got {} {:?}",
        other.status, other.body
    );
    assert_eq!(
        other.text("State"),
        "SUCCEEDED",
        "a stop addressed to another job must not move this run, got {:?}",
        other.body
    );

    // The JOB is what has to resolve: a stop against a job nobody created is refused, and
    // names the job name whose lookup failed.
    let absent_job = emulator
        .call(
            "POST",
            &format!("/jobs/no-such-job/jobRun/{own_run}/stopJobRun"),
            None,
        )
        .await;
    assert_eq!(
        absent_job.status, 404,
        "case \"a job nothing created\": expected 404, got {} {:?}",
        absent_job.status, absent_job.body
    );
    assert_eq!(
        absent_job.error_type.as_deref(),
        Some("ResourceNotFoundException"),
        "case \"a job nothing created\": expected ResourceNotFoundException, got {:?}",
        absent_job.error_type
    );
    assert_eq!(
        absent_job.error_message(),
        "The job no-such-job wasn't found",
        "case \"a job nothing created\": the refusal must name the job it could not resolve, \
         got {:?}",
        absent_job.error_message()
    );
}
