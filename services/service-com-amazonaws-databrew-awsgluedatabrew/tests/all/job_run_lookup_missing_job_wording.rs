// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: a `ResourceNotFoundException` about a missing JOB is worded by the
//! SITE that states it, and the operations that address a job's RUNS rather than the job's
//! own definition (`GET /jobs/{Name}/jobRuns`, `GET /jobs/{Name}/jobRun/{RunId}`,
//! `POST /jobs/{Name}/jobRun/{RunId}/stopJobRun`, `POST /jobs/{Name}/startJobRun` —
//! `smithy_query(query="operation",
//! operation="ListJobRuns,DescribeJobRun,StopJobRun,StartJobRun")`) state it with the
//! definite article and the kind in LOWER case, where an operation bound at the job's own
//! definition (`/jobs/{Name}`) states the capitalised bare kind. The
//! run LISTING, the run READ and the run START therefore answer one and the same sentence
//! for one and the same missing job: fixed text `The job ` / ` wasn't found.` around the
//! identifier the
//! request carried in its `Name` path label, which is the only variable part. (The run STOP
//! is worded in that same article form about that same `Name` label, without its terminating
//! period, which `stop_job_run_missing_job_wording.rs` pins.)
//!
//! The table spans what the rule generalises over: the form of the job name the refusal
//! names (the modelled `JobName` bounds — `len 1..240` — a plain name, and a name carrying
//! a space the URI label has to encode) crossed with the two ways a name holds no job (one
//! nothing was ever created under, and one whose job was deleted) crossed with the paging
//! arguments the listing carries (none, and each modelled `MaxResults100` bound), because
//! none of those may change which sentence the miss is stated in. The neighbours that must
//! NOT be reworded are asserted beside it: the run STOP's period-less form about that same
//! job name, and the bare-kind sentence every lookup of the job itself states.

use serde_json::json;

use crate::databrew_harness::{job_outputs, label, Emulator, ROLE_ARN};

/// The sentence an operation addressing a job's RUNS words a missing JOB with: the definite
/// article, the kind in lower case, the identifier the request carried and the predicate,
/// ended with a period.
fn run_site_missing_job_message(job: &str) -> String {
    format!("The job {job} wasn't found.")
}

/// The sentence a lookup of the JOB ITSELF words a missing job with: the capitalised bare
/// kind, which is the form every kind off DataBrew's wording table takes.
fn job_site_missing_job_message(job: &str) -> String {
    format!("Job {job} wasn't found.")
}

/// The forms a job name takes. `JobName` is `len 1..240` and the name may carry a space
/// (`smithy_query(query="shape", shape="JobName")` and `ListJobRunsRequest$Name`'s own
/// documentation), so every form here is a name a create accepts as well as one a listing
/// can address.
fn job_name_forms() -> Vec<(&'static str, String)> {
    vec![
        ("a plain name", "listed-absent-job".to_string()),
        ("one character, the modelled minimum", "j".to_string()),
        ("240 characters, the modelled maximum", "j".repeat(240)),
        ("a name carrying a space", "a job with a space".to_string()),
    ]
}

/// The paging arguments a listing carries, as the query string appended to its URI.
/// `MaxResults` is `MaxResults100`, `range 1..100` (`smithy_query(query="operation",
/// operation="ListJobRuns")`), so both published bounds are driven beside the request that
/// asks for no page size at all.
fn paging_forms() -> [(&'static str, &'static str); 3] {
    [
        ("no paging arguments", ""),
        ("maxResults at its modelled minimum", "?maxResults=1"),
        ("maxResults at its modelled maximum", "?maxResults=100"),
    ]
}

/// `CreateRecipeJob` of `name` and then `DeleteJob` of it, so the name is one a job was
/// created under and no longer holds.
async fn create_then_delete_job(emulator: &Emulator, name: &str) {
    let created = emulator
        .call(
            "POST",
            "/recipeJobs",
            Some(json!({
                "Name": name,
                "RoleArn": ROLE_ARN,
                "Outputs": job_outputs("out/"),
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: the job to be deleted must be created, got {} {:?}",
        created.status, created.body
    );
    let deleted = emulator
        .call("DELETE", &format!("/jobs/{}", label(name)), None)
        .await;
    assert_eq!(
        deleted.status, 200,
        "case {name:?}: the job must be deleted, got {} {:?}",
        deleted.status, deleted.body
    );
}

/// A run listing addressed at a job this account holds nothing under is refused 404
/// `ResourceNotFoundException` whose message states the job in the run sites'
/// definite-article form — whatever the name's form, however the name came to hold no job,
/// and whatever paging the request asked for.
#[tokio::test]
async fn a_run_listing_of_a_missing_job_states_the_job_in_the_article_form() {
    let emulator = Emulator::new();

    for (name_form, name) in job_name_forms() {
        // The second world needs a name of the SAME form that no other case addresses, so
        // its first character is swapped rather than its length changed.
        let mut deleted = name.clone();
        deleted.replace_range(0..1, "d");

        // (how the name came to hold no job, the name, whether a job held it first)
        for (world, job, held_first) in [
            ("a name nothing was ever created under", name.clone(), false),
            ("a name whose job was deleted", deleted, true),
        ] {
            if held_first {
                create_then_delete_job(&emulator, &job).await;
            }
            assert_run_listing_refuses(&emulator, name_form, world, &job).await;
        }
    }
}

/// Every paging form of `ListJobRuns(Name=job)` answers 404 `ResourceNotFoundException`
/// with the run sites' article sentence about `job`.
async fn assert_run_listing_refuses(
    emulator: &Emulator,
    name_form: &str,
    world: &str,
    job: &str,
) {
    for (paging, query) in paging_forms() {
        let case = format!("{world} / {name_form} / {paging}");
        let refused = emulator
            .call("GET", &format!("/jobs/{}/jobRuns{query}", label(job)), None)
            .await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (404, Some("ResourceNotFoundException")),
            "case {case:?}: expected 404 ResourceNotFoundException, got {} {:?}",
            refused.status,
            refused.body
        );
        let expected = run_site_missing_job_message(job);
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.error_message()
        );
    }
}

/// The run LOOKUPS and the run START agree about a missing job and the neighbouring sites
/// keep their own sentences: the run stop states the period-less form, and every operation
/// bound at the job's own definition states the bare-kind sentence.
#[tokio::test]
async fn the_run_lookups_agree_and_the_neighbouring_sites_keep_their_sentences() {
    let emulator = Emulator::new();

    let absent = "no-such-job";
    let run_id = "jr_000000000000000000000001";

    let listed = emulator
        .call("GET", &format!("/jobs/{absent}/jobRuns"), None)
        .await;
    let described = emulator
        .call("GET", &format!("/jobs/{absent}/jobRun/{run_id}"), None)
        .await;
    let started = emulator
        .call("POST", &format!("/jobs/{absent}/startJobRun"), None)
        .await;
    assert_eq!(
        listed.error_message(),
        described.error_message(),
        "case \"the two run lookups\": both address the job's runs, so both state one \
         sentence, got {:?} and {:?}",
        listed.error_message(),
        described.error_message()
    );
    assert_eq!(
        started.error_message(),
        described.error_message(),
        "case \"the run start\": it mints a run of the job, so it states the run sites' \
         sentence, got {:?} and {:?}",
        started.error_message(),
        described.error_message()
    );
    assert_eq!(
        listed.error_message(),
        run_site_missing_job_message(absent),
        "case \"ListJobRuns of a missing job\": expected the article sentence, got {:?}",
        listed.error_message()
    );

    // The run STOP words a miss of the same job without the terminating period, about that
    // same job name, so the listing's sentence is not its sentence.
    let stopped = emulator
        .call(
            "POST",
            &format!("/jobs/{absent}/jobRun/{run_id}/stopJobRun"),
            None,
        )
        .await;
    assert_eq!(
        stopped.error_message(),
        format!("The job {absent} wasn't found"),
        "case \"StopJobRun of a missing job\": expected the period-less form naming the job, \
         got {:?}",
        stopped.error_message()
    );

    // An operation bound at the job's own definition is no run site: it keeps the job
    // kind's own sentence.
    for (case, method, uri) in [
        ("DescribeJob", "GET", format!("/jobs/{absent}")),
        ("DeleteJob", "DELETE", format!("/jobs/{absent}")),
    ] {
        let refused = emulator.call(method, &uri, None).await;
        let expected = job_site_missing_job_message(absent);
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.error_message()
        );
    }
}

/// The refusal belongs to the job that is MISSING and to nothing else: a job that exists has
/// its runs listed, with the run it holds reported, and only once the job is deleted does the
/// same listing answer the article sentence — and that sentence names the job the request
/// asked for, so two listings of two missing jobs answer two different messages.
#[tokio::test]
async fn a_listing_is_served_while_the_job_exists_and_refused_once_it_is_gone() {
    let emulator = Emulator::new();

    let job = "listed-live-job";
    let created = emulator
        .call(
            "POST",
            "/recipeJobs",
            Some(json!({
                "Name": job,
                "RoleArn": ROLE_ARN,
                "Outputs": job_outputs("out/"),
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the job whose runs are listed must be created, got {} {:?}",
        created.status, created.body
    );
    let run_id = emulator.given_run_in_flight(job);

    let listed = emulator
        .call("GET", &format!("/jobs/{job}/jobRuns"), None)
        .await;
    assert_eq!(
        listed.status, 200,
        "case \"the job exists\": expected the listing served, got {} {:?}",
        listed.status, listed.body
    );
    let ids: Vec<String> = listed.body["JobRuns"]
        .as_array()
        .map(|runs| {
            runs.iter()
                .map(|run| run["RunId"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        ids,
        vec![run_id],
        "case \"the job exists\": the listing reports the run the store holds, got {:?}",
        listed.body["JobRuns"]
    );

    assert_eq!(
        emulator
            .call("DELETE", &format!("/jobs/{job}"), None)
            .await
            .status,
        200,
        "the job must be deleted"
    );
    let gone = emulator
        .call("GET", &format!("/jobs/{job}/jobRuns"), None)
        .await;
    assert_eq!(
        gone.error_message(),
        run_site_missing_job_message(job),
        "case \"the job was deleted\": expected the article sentence, got {:?}",
        gone.error_message()
    );
    let other = emulator
        .call("GET", "/jobs/another-absent-job/jobRuns", None)
        .await;
    assert_eq!(
        other.error_message(),
        run_site_missing_job_message("another-absent-job"),
        "case \"another missing job\": the message must name the job asked for, got {:?}",
        other.error_message()
    );
}
