// SPDX-License-Identifier: CC0-1.0

//! Job QUEUEING at the concurrency ceiling for the batch transcription family, end to
//! end over the wire.
//!
//! Every call goes through the same `MultiServiceRouter` the production router
//! dispatches on, so these tests exercise the awsJson1_1 envelope, the boundary
//! constraint validation and the handler's own refusals — not just the handler body.
//! The emulator and the call are the transcription-job suite's harness
//! (`crate::transcription_jobs`) and the jobs that fill the ceiling are
//! `crate::job_concurrency_quota`'s, both reused rather than stood up a second time.
//!
//! THE RULE UNDER TEST: where a start operation models an opt-in into job queueing, a
//! start made while that family's concurrency ceiling's worth of jobs are in flight is
//! ACCEPTED into the queue — readable in the `QUEUED` status its `*JobStatus` enum
//! models, with no start time — when the request opts in, and is refused with the
//! modelled `LimitExceededException` when it does not; a queued job then leaves the
//! queue for `IN_PROGRESS` and reaches `COMPLETED` on the clock, and below the ceiling
//! the opt-in queues nothing. A waiting job holds no running slot, so the queue has a
//! depth of its own (`crate::state::MAX_QUEUED_TRANSCRIPTION_JOBS`) and a start past it
//! is refused the same way.
//!
//! For `StartTranscriptionJob` the opt-in is
//! `JobExecutionSettings.AllowDeferredExecution`: "When AllowDeferredExecution is set to
//! true, transcription job requests are placed in a queue until the number of jobs falls
//! below the concurrent request limit. If AllowDeferredExecution is set to false and the
//! number of transcription job requests exceed the concurrent request limit, you get a
//! LimitExceededException error"
//! (`smithy_query(query="shape", shape="JobExecutionSettings")`). The sibling family
//! spells the same opt-in `DataAccessRoleArn`, which
//! `crate::call_analytics_job_queueing` drives.
//!
//! Each test asserts that over a table spanning the class the rule generalises over:
//! whether the opt-in member is absent, `false` or `true`, which ARN partition the role
//! beside it names, the media URI scheme and format, how the language is specified,
//! which documented output location form is asked for, and which subtitles, redaction
//! and tags the rest of the request carries.
//!
//! HOW THE SITUATION IS REACHED, and why no step of it is timed: every job this family
//! holds is started over the wire, and every clock-owed transition of the records those
//! starts leave behind is due at an instant STORED ON THE RECORD. So the fixture holds
//! those instants where it needs them — the ceiling's worth of jobs in flight
//! (`crate::transcription_jobs::hold_jobs_in_flight`) and the records it accepted into the
//! queue still waiting (`crate::transcription_jobs::hold_jobs_in_the_queue`) — instead of
//! relying on the host getting through the test's calls before the first span of
//! `crate::state::JOB_TRANSITION_DELAY` runs out. The state every asserted call meets is
//! the one a fast host meets; nothing sleeps for a span, nothing is asserted about elapsed
//! time, and a transition a test does want is released
//! (`crate::transcription_jobs::release_held_job_completions`) and then POLLED for through
//! the family's own reader.

use serde_json::{json, Value};

use crate::job_concurrency_quota::transcription_request;
use crate::transcription_jobs::{
    hold_jobs_in_flight, hold_jobs_in_the_queue, jobs_in_flight, jobs_waiting_in_the_queue,
    release_held_job_completions, Reply, Transcribe,
};

/// The ceiling a batch transcription start is bounded by, read off the service rather
/// than restated here.
fn ceiling() -> usize {
    service_com_amazonaws_transcribe_transcribe::state::MAX_CONCURRENT_TRANSCRIPTION_JOBS
}

/// One row: a start request made while the family is at its ceiling, and whether it
/// opts into the queue the model documents.
struct Row {
    case: &'static str,
    /// `true` when the request sets `JobExecutionSettings.AllowDeferredExecution` to
    /// `true`.
    opts_in: bool,
    request: fn(&str) -> Value,
}

/// The class of start a caller can make at the ceiling.
///
/// The deferring rows walk the partitions `DataAccessRoleArn`'s own `@pattern` admits —
/// `^arn:(aws|aws-cn|aws-us-gov|aws-iso-{0,1}[a-z]{0,1}):iam::[0-9]{0,63}:role/…$`
/// (`smithy_query(query="shape", shape="JobExecutionSettings")`) — so the opt-in is
/// recognised by the flag being set and not by one recorded ARN. The rows that do not
/// opt in span a minimal request, a rich one, and one that carries the whole
/// `JobExecutionSettings` structure with the flag explicitly `false` — the case the
/// model names as getting the error — so what decides the answer is that flag alone and
/// not how much else the request says.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no JobExecutionSettings at all, the family's minimal request",
            opts_in: false,
            request: |name| {
                json!({
                    "TranscriptionJobName": name,
                    "LanguageCode": "en-US",
                    "Media": {"MediaFileUri": "s3://example-media/audio.flac"}
                })
            },
        },
        Row {
            case: "no JobExecutionSettings, an output key, subtitles and two tags",
            opts_in: false,
            request: |name| {
                json!({
                    "TranscriptionJobName": name,
                    "LanguageCode": "es-US",
                    "MediaFormat": "wav",
                    "Media": {"MediaFileUri": "s3://example-media/lecture.wav"},
                    "OutputBucketName": "example-output",
                    "OutputKey": "transcripts/lecture.json",
                    "Subtitles": {"Formats": ["vtt", "srt"], "OutputStartIndex": 1},
                    "Tags": [{"Key": "team", "Value": "research"}, {"Key": "cost", "Value": "7"}]
                })
            },
        },
        Row {
            case: "AllowDeferredExecution explicitly false, with the role beside it",
            opts_in: false,
            request: |name| {
                json!({
                    "TranscriptionJobName": name,
                    "LanguageCode": "de-DE",
                    "MediaFormat": "mp3",
                    "Media": {"MediaFileUri": "s3://example-media/meeting.mp3"},
                    // Both sub-parameters are required once `JobExecutionSettings` is
                    // included (`smithy_query(query="shape",
                    // shape="JobExecutionSettings")`).
                    "JobExecutionSettings": {
                        "AllowDeferredExecution": false,
                        "DataAccessRoleArn": "arn:aws:iam::111122223333:role/NotDeferred"
                    }
                })
            },
        },
        Row {
            case: "deferred with an aws-partition role, minimal otherwise",
            opts_in: true,
            request: |name| {
                json!({
                    "TranscriptionJobName": name,
                    "LanguageCode": "en-US",
                    "Media": {"MediaFileUri": "s3://example-media/audio.flac"},
                    "JobExecutionSettings": {
                        "AllowDeferredExecution": true,
                        "DataAccessRoleArn": "arn:aws:iam::111122223333:role/TranscribeAccess"
                    }
                })
            },
        },
        Row {
            case: "deferred with an aws-cn-partition role, https media and a customer bucket",
            opts_in: true,
            request: |name| {
                json!({
                    "TranscriptionJobName": name,
                    "LanguageCode": "en-GB",
                    "MediaFormat": "mp4",
                    "Media": {"MediaFileUri": "https://example.invalid/media/clip.mp4"},
                    "OutputBucketName": "example-output",
                    "JobExecutionSettings": {
                        "AllowDeferredExecution": true,
                        "DataAccessRoleArn": "arn:aws-cn:iam::111122223333:role/Queued"
                    }
                })
            },
        },
        Row {
            case: "deferred with an aws-us-gov-partition role with a path, redacted output",
            opts_in: true,
            request: |name| {
                json!({
                    "TranscriptionJobName": name,
                    "LanguageCode": "en-US",
                    "MediaFormat": "ogg",
                    "Media": {"MediaFileUri": "s3://example-media/call.ogg"},
                    // Both members of `ContentRedaction` are required
                    // (`smithy_query(query="shape", shape="ContentRedaction")`).
                    "ContentRedaction": {
                        "RedactionType": "PII",
                        "RedactionOutput": "redacted_and_unredacted"
                    },
                    "JobExecutionSettings": {
                        "AllowDeferredExecution": true,
                        "DataAccessRoleArn":
                            "arn:aws-us-gov:iam::111122223333:role/support/Transcribe"
                    }
                })
            },
        },
        Row {
            case: "deferred with an aws-iso-partition role, language identification",
            opts_in: true,
            request: |name| {
                json!({
                    "TranscriptionJobName": name,
                    "MediaFormat": "amr",
                    "Media": {"MediaFileUri": "s3://example-media/batch.amr"},
                    "IdentifyLanguage": true,
                    "LanguageOptions": ["en-US", "fr-FR"],
                    "JobExecutionSettings": {
                        "AllowDeferredExecution": true,
                        "DataAccessRoleArn": "arn:aws-iso:iam::111122223333:role/Queued"
                    }
                })
            },
        },
        Row {
            case: "deferred with an aws-iso-b-partition role, multi-language and one tag",
            opts_in: true,
            request: |name| {
                json!({
                    "TranscriptionJobName": name,
                    "MediaFormat": "mp3",
                    "Media": {"MediaFileUri": "s3://example-media/panel.mp3"},
                    "IdentifyMultipleLanguages": true,
                    "LanguageOptions": ["en-US", "es-US", "de-DE"],
                    "Tags": [{"Key": "queued", "Value": "yes"}],
                    "JobExecutionSettings": {
                        "AllowDeferredExecution": true,
                        "DataAccessRoleArn": "arn:aws-iso-b:iam::111122223333:role/Queued"
                    }
                })
            },
        },
    ]
}

/// Start transcription jobs until the family is exactly at its limit with every slot held
/// by a job in flight — and keep them in flight for as long as the test that called this
/// needs.
///
/// Each job is held as it is started, not once the whole fixture is built: a job's
/// completion is due at an instant stored on it, so holding only at the end would let the
/// first starts fall due while the last ones are still being made on a loaded host. And
/// the loop runs until the SERVICE counts the ceiling's worth of jobs in flight
/// (`crate::transcription_jobs::jobs_in_flight`), so a host that did let one finish before
/// it could be held leaves the fixture one more start, not a family below the ceiling it
/// is supposed to sit at.
async fn fill_to_the_ceiling(transcribe: &Transcribe, engine: &engine::InMemoryEngine) {
    let mut index = 0;
    while jobs_in_flight(engine) < ceiling() {
        let case = format!("job {index} of the transcription ceiling");
        transcribe
            .call(
                "StartTranscriptionJob",
                transcription_request(&format!("fill-{index}"), index),
            )
            .await
            .ok_status(&case, 200);
        hold_jobs_in_flight(engine);
        index += 1;
    }
}

/// Read one transcription job back.
async fn get(transcribe: &Transcribe, name: &str) -> Reply {
    transcribe
        .call("GetTranscriptionJob", json!({"TranscriptionJobName": name}))
        .await
}

/// The `TranscriptionJob` projection a read of `name` reports.
async fn job_of(transcribe: &Transcribe, case: &str, name: &str) -> Value {
    get(transcribe, name).await.ok(case)["TranscriptionJob"].clone()
}

/// The job `name` once the clock has taken it OUT of the queue, read through this
/// family's own reader (`crate::transcription_jobs::Transcribe::job_out_of_the_queue`,
/// the one poll loop both queueing suites wait in).
async fn out_of_the_queue(transcribe: &Transcribe, name: &str) -> Value {
    transcribe
        .job_out_of_the_queue(
            "GetTranscriptionJob",
            "TranscriptionJobName",
            "TranscriptionJob",
            "TranscriptionJobStatus",
            name,
            None,
        )
        .await
}

#[tokio::test]
async fn a_start_at_the_ceiling_is_queued_only_when_it_defers_execution() {
    for (index, row) in rows().into_iter().enumerate() {
        // A fresh emulator per row, so each row meets a family that is exactly at its
        // ceiling with nothing queued behind it.
        let (transcribe, engine) = Transcribe::new_keeping_its_engine();
        fill_to_the_ceiling(&transcribe, &engine).await;

        let case = row.case;
        let name = format!("at-the-ceiling-{index}");
        let request = (row.request)(&name);
        let reply = transcribe
            .call("StartTranscriptionJob", request.clone())
            .await;
        // The record this start left behind is read back and listed below, and leaving
        // the queue is due at an instant stored on it, so it is held waiting for as long
        // as those reads take.
        hold_jobs_in_the_queue(&engine);

        if !row.opts_in {
            reply.refused(case, 400, "LimitExceededException");
            let message = reply.error_message(case);
            assert!(
                message.contains(&ceiling().to_string()),
                "case {case:?}: the refusal must name the quota it exceeded, got {message:?}"
            );
            // A refused start stores nothing: the name it asked for is still unknown.
            get(&transcribe, &name)
                .await
                .refused(case, 400, "BadRequestException");
            continue;
        }

        // Accepted into the documented queue, and the answer IS the stored record.
        let started = reply.ok(case)["TranscriptionJob"].clone();
        for (where_read, job) in [
            ("the start's own answer", started),
            ("a read of the job", job_of(&transcribe, case, &name).await),
        ] {
            assert_eq!(
                job["TranscriptionJobStatus"],
                json!("QUEUED"),
                "case {case:?}: {where_read} must report a queued job, got {job:?}"
            );
            assert!(
                job["StartTime"].is_null(),
                "case {case:?}: {where_read} must report no StartTime for a job that has \
                 not begun processing, got {:?}",
                job["StartTime"]
            );
            assert!(
                !job["CreationTime"].is_null(),
                "case {case:?}: {where_read} must report when the job was created, got \
                 {job:?}"
            );
            assert!(
                job["Transcript"].is_null() && job["CompletionTime"].is_null(),
                "case {case:?}: {where_read} must report nothing a finished job reports, \
                 got {job:?}"
            );
            assert_eq!(
                job["JobExecutionSettings"], request["JobExecutionSettings"],
                "case {case:?}: {where_read} must report the settings the start opted in \
                 with, got {:?}",
                job["JobExecutionSettings"]
            );
        }

        // The queued job is listable in the status it is in, which is what makes the
        // documented `QUEUED` state observable to a caller that polls the family.
        let listing = transcribe
            .call(
                "ListTranscriptionJobs",
                json!({"Status": "QUEUED", "MaxResults": 100}),
            )
            .await;
        let summaries = listing.ok(case)["TranscriptionJobSummaries"].clone();
        let names: Vec<&str> = summaries
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a list, got {summaries:?}"))
            .iter()
            .filter_map(|summary| summary["TranscriptionJobName"].as_str())
            .collect();
        assert_eq!(
            names,
            vec![name.as_str()],
            "case {case:?}: exactly the queued job must be listed as QUEUED, got \
             {summaries:?}"
        );
    }
}

#[tokio::test]
async fn a_queued_job_leaves_the_queue_and_completes_on_the_clock() {
    for (index, row) in rows().into_iter().filter(|row| row.opts_in).enumerate() {
        let (transcribe, engine) = Transcribe::new_keeping_its_engine();
        fill_to_the_ceiling(&transcribe, &engine).await;

        let case = row.case;
        let name = format!("queued-{index}");
        transcribe
            .call("StartTranscriptionJob", (row.request)(&name))
            .await
            .ok_status(case, 200);

        // Nothing sleeps inside the service: each transition is due at an instant stored
        // on the record. The one this step is about is the job LEAVING THE QUEUE, so the
        // completion behind it is held out of reach and the family's own reader is polled
        // until it reports the transition.
        hold_jobs_in_flight(&engine);
        let processing = out_of_the_queue(&transcribe, &name).await;
        assert_eq!(
            processing["TranscriptionJobStatus"],
            json!("IN_PROGRESS"),
            "case {case:?}: a job the clock has taken out of the queue must be \
             processing, got {processing:?}"
        );
        let start_time = processing["StartTime"].as_f64().unwrap_or_else(|| {
            panic!(
                "case {case:?}: a job that has begun processing must report a StartTime, \
                 got {processing:?}"
            )
        });

        // With the job processing, its completion is the next transition the clock owes
        // it: released, and polled for the same way.
        release_held_job_completions(&engine);
        let finished = transcribe.transcription_job_settled(&name, None).await;
        assert_eq!(
            finished["TranscriptionJobStatus"],
            json!("COMPLETED"),
            "case {case:?}: a job the clock has finished must report COMPLETED, got \
             {finished:?}"
        );
        assert_eq!(
            finished["StartTime"].as_f64(),
            Some(start_time),
            "case {case:?}: the instant the job began processing must not move between \
             reads, got {:?}",
            finished["StartTime"]
        );
        let completion_time = finished["CompletionTime"].as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: a finished job must report a CompletionTime, got {finished:?}")
        });
        assert!(
            completion_time >= start_time,
            "case {case:?}: a job cannot finish before it started, got {completion_time} \
             after {start_time}"
        );
        assert!(
            !finished["Transcript"].is_null(),
            "case {case:?}: a finished job must report where its transcript would be \
             written, got {finished:?}"
        );
    }
}

#[tokio::test]
async fn the_queue_itself_has_a_bound() {
    use service_com_amazonaws_transcribe_transcribe::state;

    // A waiting job holds no running slot, so the ceiling cannot cap how many of them
    // one caller accumulates: the queue's own depth does, and a start past it is
    // refused exactly as a start that deferred nothing is.
    let depth = state::MAX_QUEUED_TRANSCRIPTION_JOBS;
    let row = rows()
        .into_iter()
        .find(|row| row.opts_in)
        .expect("a row that opts into the queue");
    let (transcribe, engine) = Transcribe::new_keeping_its_engine();
    fill_to_the_ceiling(&transcribe, &engine).await;

    let mut index = 0;
    // Until the queue really is at its depth, as the service itself counts it: every
    // start this makes is answered at the ceiling and so must be accepted into the
    // queue, and each accepted record is held waiting as soon as it is — for the reason
    // [`fill_to_the_ceiling`] holds the jobs in flight, since the clock would otherwise
    // take the records accepted first back out of the queue while the last ones are
    // still being started.
    while jobs_waiting_in_the_queue(&engine) < depth {
        let case = format!("job {index} of the queue's depth");
        let name = format!("waiting-{index}");
        let reply = transcribe
            .call("StartTranscriptionJob", (row.request)(&name))
            .await;
        assert_eq!(
            reply.ok(&case)["TranscriptionJob"]["TranscriptionJobStatus"],
            json!("QUEUED"),
            "case {case:?}: every start up to the queue's depth must be accepted into \
             it, got {:?}",
            reply.body
        );
        hold_jobs_in_the_queue(&engine);
        index += 1;
    }

    let case = "one start past the queue's depth";
    let refused = transcribe
        .call("StartTranscriptionJob", (row.request)("past-the-queue"))
        .await;
    refused.refused(case, 400, "LimitExceededException");
    let message = refused.error_message(case);
    assert!(
        message.contains(&ceiling().to_string()),
        "case {case:?}: the refusal must name the quota it exceeded, got {message:?}"
    );
    // Nothing was stored for it, and the queue is no deeper than its bound.
    get(&transcribe, "past-the-queue")
        .await
        .refused(case, 400, "BadRequestException");
    let listing = transcribe
        .call(
            "ListTranscriptionJobs",
            json!({"Status": "QUEUED", "MaxResults": 100}),
        )
        .await;
    let page = listing.ok(case)["TranscriptionJobSummaries"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default();
    // Exactly the queue's depth is waiting — one page's worth of it, since the listing
    // serves at most `MAX_LIST_MAX_RESULTS` summaries at a time.
    let expected = depth.min(state::MAX_LIST_MAX_RESULTS);
    assert_eq!(
        page, expected,
        "case {case:?}: the queue must hold exactly its depth of {depth} waiting jobs, \
         a page of it reported {page}"
    );
}

#[tokio::test]
async fn deferring_execution_queues_nothing_below_the_ceiling() {
    // One emulator for every row: the rows below start far fewer jobs than the
    // ceiling, so none of them is ever at the limit.
    let transcribe = Transcribe::new();
    for (index, row) in rows().into_iter().filter(|row| row.opts_in).enumerate() {
        let case = row.case;
        let name = format!("below-the-ceiling-{index}");
        let reply = transcribe
            .call("StartTranscriptionJob", (row.request)(&name))
            .await;
        let job = reply.ok(case)["TranscriptionJob"].clone();
        assert_eq!(
            job["TranscriptionJobStatus"],
            json!("IN_PROGRESS"),
            "case {case:?}: a start below the concurrent request limit has no queue to \
             enter, so it must be processing already, got {job:?}"
        );
        assert!(
            !job["StartTime"].is_null(),
            "case {case:?}: a job that is processing must report when it began, got \
             {job:?}"
        );
    }

    // And the jobs those starts left in flight are counted the same way: a start that
    // defers nothing is still served while the family is below its ceiling.
    let case = "a start that defers nothing, below the ceiling";
    let served = transcribe
        .call(
            "StartTranscriptionJob",
            transcription_request("not-deferred-below", 1),
        )
        .await;
    assert_eq!(
        served.ok(case)["TranscriptionJob"]["TranscriptionJobStatus"],
        json!("IN_PROGRESS"),
        "case {case:?}: nothing queues a start the ceiling does not refuse, got {:?}",
        served.body
    );
}
