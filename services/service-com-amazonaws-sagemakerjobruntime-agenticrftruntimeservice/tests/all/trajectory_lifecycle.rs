// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the AgenticRFT runtime emulator's trajectory
//! lifecycle: `Sample`, `SampleWithResponseStream`, `CompleteRollout` and
//! `UpdateReward`.
//!
//! Every assertion goes over the wire — the suite mounts the service in a
//! [`MultiServiceRouter`] and dispatches real `restJson1` requests — so what it
//! pins is the emulator's HTTP behaviour, never a handler's Rust signature. The
//! service's own store is read afterwards, the way the NEXT request would read
//! it, to show the answer came from persisted state.
//!
//! Each rule is stated once and asserted over a TABLE whose rows differ along
//! what that rule generalises over: the job ARN's account, the
//! trajectory id's length (both modelled bounds), the number of turns, which
//! sampling operation served each turn, the form and size of the inference
//! payload, the terminal completion status, and the length and values of the
//! reward list.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_sagemakerjobruntime_agenticrftruntimeservice::state;
use service_com_amazonaws_sagemakerjobruntime_agenticrftruntimeservice::ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState as ServiceState;
use smithy_server_runtime::MultiServiceRouter;

// The shared harness: the wire-answer reduction and the job-directory setup every suite
// of this crate drives (`tests/all/harness.rs`).
use crate::harness::{
    create_job_at_arn as create_job, job_arn, mounted_service, send, served_completion,
    stream_events, Reply, ACCOUNT, COMPLETE_ROLLOUT_PATH, JOB_ARN_HEADER, SAMPLE_PATH,
    SAMPLE_STREAM_PATH, TRAJECTORY_ID_HEADER, UPDATE_REWARD_PATH,
};

/// One `Sample` or `SampleWithResponseStream` call.
async fn sample(
    router: &MultiServiceRouter,
    job_arn: &str,
    trajectory_id: &str,
    payload: &[u8],
    streamed: bool,
) -> Reply {
    let path = if streamed {
        SAMPLE_STREAM_PATH
    } else {
        SAMPLE_PATH
    };
    send(
        router,
        path,
        &[
            (JOB_ARN_HEADER, job_arn),
            (TRAJECTORY_ID_HEADER, trajectory_id),
            ("content-type", "application/json"),
        ],
        payload.to_vec(),
    )
    .await
}

/// One `CompleteRollout` call; `status` is omitted from the body when `None`.
async fn complete_rollout(
    router: &MultiServiceRouter,
    job_arn: &str,
    trajectory_id: &str,
    status: Option<&str>,
    client_token: &str,
) -> Reply {
    complete_rollout_with(router, job_arn, trajectory_id, status, Some(client_token)).await
}

/// One `CompleteRollout` call; `status` and `client_token` are each omitted from the body
/// when `None`, which is what a caller that provides neither sends.
async fn complete_rollout_with(
    router: &MultiServiceRouter,
    job_arn: &str,
    trajectory_id: &str,
    status: Option<&str>,
    client_token: Option<&str>,
) -> Reply {
    let mut body = json!({ "TrajectoryId": trajectory_id });
    if let Some(status) = status {
        body["Status"] = Value::String(status.to_string());
    }
    if let Some(client_token) = client_token {
        body["ClientToken"] = Value::String(client_token.to_string());
    }
    send(
        router,
        COMPLETE_ROLLOUT_PATH,
        &[
            (JOB_ARN_HEADER, job_arn),
            ("content-type", "application/json"),
        ],
        serde_json::to_vec(&body).expect("a serializable body"),
    )
    .await
}

/// One `UpdateReward` call.
async fn update_reward(
    router: &MultiServiceRouter,
    job_arn: &str,
    trajectory_id: &str,
    rewards: &[f64],
    client_token: &str,
) -> Reply {
    update_reward_with(router, job_arn, trajectory_id, rewards, Some(client_token)).await
}

/// One `UpdateReward` call whose `ClientToken` is omitted from the body when `None`,
/// which is what a caller that provides no identifier sends.
async fn update_reward_with(
    router: &MultiServiceRouter,
    job_arn: &str,
    trajectory_id: &str,
    rewards: &[f64],
    client_token: Option<&str>,
) -> Reply {
    let mut body = json!({
        "TrajectoryId": trajectory_id,
        "Rewards": rewards,
    });
    if let Some(client_token) = client_token {
        body["ClientToken"] = Value::String(client_token.to_string());
    }
    send(
        router,
        UPDATE_REWARD_PATH,
        &[
            (JOB_ARN_HEADER, job_arn),
            ("content-type", "application/json"),
        ],
        serde_json::to_vec(&body).expect("a serializable body"),
    )
    .await
}

// ---------------------------------------------------------------------------
// The trajectory table
// ---------------------------------------------------------------------------

/// One row of the trajectory table: a whole rollout, so a row differs from its
/// neighbours along the ARN's account, the trajectory id's
/// length, the number of turns, which operation serves each turn, and the form
/// and size of each inference payload. Every row addresses the partition and the
/// Region this emulator serves, because an ARN addressing another one is refused
/// for its scope before the job is resolved at all
/// (`job_arn_is_the_callers_job.rs`).
struct TrajectoryCase {
    case: &'static str,
    job_arn: String,
    trajectory_id: String,
    /// One `(payload, streamed)` pair per turn, in the order they are served.
    turns: Vec<(Vec<u8>, bool)>,
}

/// An OpenAI-compatible chat-completions request body.
fn chat_payload(text: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "model": "rft-policy",
        "messages": [{ "role": "user", "content": text }],
        "max_tokens": 64,
    }))
    .expect("a serializable payload")
}

fn trajectory_cases() -> Vec<TrajectoryCase> {
    vec![
        TrajectoryCase {
            case: "one Sample turn, chat-completions payload",
            job_arn: job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "traj-run"),
            trajectory_id: "traj-1".to_string(),
            turns: vec![(chat_payload("Summarize the rollout."), false)],
        },
        TrajectoryCase {
            case: "three turns mixing Sample and SampleWithResponseStream",
            job_arn: job_arn(
                "aws",
                "us-east-1",
                "210987654321",
                "AgentRFTEvaluation",
                "run-7",
            ),
            trajectory_id: "trajectory-with-a-longer-id-0042".to_string(),
            turns: vec![
                (
                    serde_json::to_vec(&json!({ "prompt": "step one" })).expect("payload"),
                    false,
                ),
                (b"this payload is not JSON at all".to_vec(), true),
                (chat_payload(&"token ".repeat(512)), false),
            ],
        },
        TrajectoryCase {
            case: "two streamed turns, trajectory id at the modelled maximum of 256",
            job_arn: job_arn("aws", "us-east-1", "000000000001", "AgentRFT", "r"),
            trajectory_id: "t".repeat(256),
            turns: vec![
                (chat_payload("first"), true),
                (chat_payload("second"), true),
            ],
        },
        TrajectoryCase {
            case: "one streamed turn, trajectory id at the modelled minimum of 1",
            job_arn: job_arn(
                "aws",
                "us-east-1",
                "999999999999",
                "AgentRFTEvaluation",
                "a",
            ),
            trajectory_id: "x".to_string(),
            turns: vec![(b"{}".to_vec(), true)],
        },
    ]
}

// ---------------------------------------------------------------------------
// Sampling
// ---------------------------------------------------------------------------

/// RULE: every sampling call captures one turn on the `(JobArn, TrajectoryId)`
/// trajectory — creating it on the first call — and serves exactly the response
/// body it recorded for that turn, in the framing its operation uses.
#[tokio::test]
async fn every_sampling_call_captures_a_turn_and_serves_what_it_recorded() {
    for case in trajectory_cases() {
        let (engine, router) = mounted_service();
        let TrajectoryCase {
            case,
            job_arn,
            trajectory_id,
            turns,
        } = case;

        let mut served: Vec<Reply> = Vec::new();
        create_job(&engine, &job_arn);
        for (index, (payload, streamed)) in turns.iter().enumerate() {
            let reply = sample(&router, &job_arn, &trajectory_id, payload, *streamed).await;
            assert_eq!(
                reply.status,
                200,
                "case {case:?} turn {index}: expected 200, got {} / {}",
                reply.status,
                reply.text()
            );
            let expected_content_type = if *streamed {
                state::EVENT_STREAM_CONTENT_TYPE
            } else {
                state::JSON_CONTENT_TYPE
            };
            assert_eq!(
                reply.content_type.as_deref(),
                Some(expected_content_type),
                "case {case:?} turn {index}: expected Content-Type {expected_content_type:?}, got \
                 {:?}",
                reply.content_type
            );
            assert!(
                !reply.body.is_empty(),
                "case {case:?} turn {index}: expected a response payload, got an empty body"
            );
            served.push(reply);
        }

        // The store, read the way the next request would read it.
        let store = engine.state::<ServiceState>();
        let guard = store.lock();
        let trajectory = guard
            .trajectory(&job_arn, &trajectory_id)
            .unwrap_or_else(|| panic!("case {case:?}: expected the trajectory to exist in state"));
        assert_eq!(
            trajectory.turns.len(),
            turns.len(),
            "case {case:?}: expected {} captured turn(s), got {}",
            turns.len(),
            trajectory.turns.len()
        );
        assert_eq!(
            trajectory.status,
            state::TrajectoryStatus::InProgress,
            "case {case:?}: expected an un-sealed trajectory, got {:?}",
            trajectory.status
        );
        assert!(
            trajectory.completion_status.is_none() && trajectory.rewards.is_none(),
            "case {case:?}: expected no completion status and no rewards before CompleteRollout, \
             got {:?} / {:?}",
            trajectory.completion_status,
            trajectory.rewards
        );

        for (index, ((payload, streamed), reply)) in turns.iter().zip(&served).enumerate() {
            let turn = &trajectory.turns[index];
            assert_eq!(
                turn.index, index,
                "case {case:?} turn {index}: expected index {index}, got {}",
                turn.index
            );
            assert_eq!(
                &turn.request_body, payload,
                "case {case:?} turn {index}: expected the prompt to be captured verbatim, got {} \
                 byte(s)",
                turn.request_body.len()
            );
            assert_eq!(
                turn.request_content_type.as_deref(),
                Some("application/json"),
                "case {case:?} turn {index}: expected the request Content-Type to be captured, got \
                 {:?}",
                turn.request_content_type
            );
            assert_eq!(
                turn.streamed, *streamed,
                "case {case:?} turn {index}: expected streamed={streamed}, got {}",
                turn.streamed
            );
            assert_eq!(
                turn.response_body, reply.body,
                "case {case:?} turn {index}: expected the served body to be the recorded one, got \
                 {} served vs {} recorded byte(s)",
                reply.body.len(),
                turn.response_body.len()
            );

            // The framing each operation serves, and the id the turn reports.
            let expected_id = state::completion_id(&job_arn, &trajectory_id, index);
            if *streamed {
                let events = stream_events(&reply.body).unwrap_or_else(|error| {
                    panic!(
                        "case {case:?} turn {index}: expected an event-stream body, got \
                         {error} / {:?}",
                        reply.text()
                    )
                });
                assert!(
                    events.len() > 1,
                    "case {case:?} turn {index}: expected the completion as a series of \
                     events, got {} event(s)",
                    events.len()
                );
                for (position, event) in events.iter().enumerate() {
                    assert_eq!(
                        (
                            event.message_type.as_deref(),
                            event.event_type.as_deref(),
                            event.payload_content_type.as_deref()
                        ),
                        (
                            Some("event"),
                            Some(state::PAYLOAD_PART_EVENT),
                            Some(state::JSON_CONTENT_TYPE)
                        ),
                        "case {case:?} turn {index}: expected event {position} to be a \
                         {:?} event carrying {:?}, got {event:?}",
                        state::PAYLOAD_PART_EVENT,
                        state::JSON_CONTENT_TYPE
                    );
                }
                let chunk: Value = served_completion(reply);
                assert_eq!(
                    chunk["object"], "chat.completion.chunk",
                    "case {case:?} turn {index}: expected a chat.completion.chunk, got {:?}",
                    chunk["object"]
                );
                assert_eq!(
                    chunk["id"], expected_id,
                    "case {case:?} turn {index}: expected id {expected_id:?}, got {:?}",
                    chunk["id"]
                );
            } else {
                let completion = reply.json();
                assert_eq!(
                    completion["object"], "chat.completion",
                    "case {case:?} turn {index}: expected a chat.completion, got {:?}",
                    completion["object"]
                );
                assert_eq!(
                    completion["id"], expected_id,
                    "case {case:?} turn {index}: expected id {expected_id:?}, got {:?}",
                    completion["id"]
                );
                let content = completion["choices"][0]["message"]["content"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                assert_eq!(
                    content,
                    state::emulated_turn_text(
                        index + 1,
                        state::count_text_tokens(&state::prompt_text_of_body(payload))
                    ),
                    "case {case:?} turn {index}: expected the emulator's own turn notice, got \
                     {content:?}"
                );
            }
        }

        // Every turn of a trajectory reports its own id.
        let mut ids: Vec<String> = (0..turns.len())
            .map(|index| state::completion_id(&job_arn, &trajectory_id, index))
            .collect();
        let distinct = {
            ids.sort();
            ids.dedup();
            ids.len()
        };
        assert_eq!(
            distinct,
            turns.len(),
            "case {case:?}: expected {} distinct completion id(s), got {distinct}",
            turns.len()
        );
    }
}

/// RULE: a streamed sampling answer delivers its completion as a SERIES of
/// `PayloadPart` events in the `vnd.amazon.eventstream` framing an event-delivered body
/// carries — one event per chunk, each announcing the media type of the inference result
/// inside it — and those chunks concatenate back into exactly the completion the
/// non-streamed framing of the same turn answers with in one document.
///
/// The media type and the event name are the externally stated ones, not this crate's own
/// spelling of them: `application/vnd.amazon.eventstream` is the media type of an
/// event-delivered body, and `PayloadPart` is the event the model's own
/// `SampleWithResponseStreamResponse$Body` documentation names ("The streaming response
/// body, delivered as a series of PayloadPart events").
///
/// The rows differ along what the rule generalises over — the form and the size of the
/// inference payload, and the position of the turn in its trajectory — which is what the
/// chunked text, the number of chunks and the token totals vary with.
#[tokio::test]
async fn the_streamed_answer_is_a_series_of_payload_part_events() {
    /// The media type an event-delivered body carries, as the framing itself states it.
    const EVENT_STREAM_MEDIA_TYPE: &str = "application/vnd.amazon.eventstream";
    /// The event the model documents this member's chunks as being delivered as.
    const PAYLOAD_PART: &str = "PayloadPart";

    let (engine, router) = mounted_service();
    let arn = job_arn(
        "aws",
        "us-east-1",
        "000000000000",
        "AgentRFT",
        "stream-framing",
    );
    create_job(&engine, &arn);

    for (case, trajectory_id, payload) in [
        (
            "a payload with no prompt-bearing field",
            "traj-bare",
            b"{}".to_vec(),
        ),
        (
            "a chat-completions payload",
            "traj-chat",
            chat_payload("hello there model"),
        ),
        (
            "a payload that is not JSON at all",
            "traj-text",
            b"not json at all".to_vec(),
        ),
        (
            "a payload carrying many prompt tokens",
            "traj-long",
            chat_payload(&"token ".repeat(64)),
        ),
    ] {
        // Two turns on the same trajectory, so the rule is asserted at more than one
        // position of one trajectory.
        for index in 0..2usize {
            let reply = sample(&router, &arn, trajectory_id, &payload, true).await;
            assert_eq!(
                reply.status,
                200,
                "case {case:?} turn {index}: expected 200, got {} / {}",
                reply.status,
                reply.text()
            );
            assert_eq!(
                reply.content_type.as_deref(),
                Some(EVENT_STREAM_MEDIA_TYPE),
                "case {case:?} turn {index}: expected the event-stream media type \
                 {EVENT_STREAM_MEDIA_TYPE:?}, got {:?}",
                reply.content_type
            );

            let events = stream_events(&reply.body).unwrap_or_else(|error| {
                panic!(
                    "case {case:?} turn {index}: expected a body of event-stream frames, got \
                     {error} / {:?}",
                    reply.text()
                )
            });
            let expected_text = state::emulated_turn_text(
                index + 1,
                state::count_text_tokens(&state::prompt_text_of_body(&payload)),
            );
            // One event per chunk of the text, and one last event that ends the stream.
            let expected_events = usize::try_from(state::count_text_tokens(&expected_text))
                .expect("a token count that fits this host")
                + 1;
            assert_eq!(
                events.len(),
                expected_events,
                "case {case:?} turn {index}: expected {expected_events} event(s), got {}",
                events.len()
            );

            let expected_id = state::completion_id(&arn, trajectory_id, index);
            for (position, event) in events.iter().enumerate() {
                assert_eq!(
                    (
                        event.message_type.as_deref(),
                        event.event_type.as_deref(),
                        event.payload_content_type.as_deref()
                    ),
                    (Some("event"), Some(PAYLOAD_PART), Some("application/json")),
                    "case {case:?} turn {index}: expected event {position} to be a \
                     {PAYLOAD_PART} event carrying the inference result's own media type, got \
                     {event:?}"
                );
                assert_eq!(
                    (
                        event.document["object"].as_str(),
                        event.document["id"].as_str()
                    ),
                    (Some("chat.completion.chunk"), Some(expected_id.as_str())),
                    "case {case:?} turn {index}: expected event {position} to be a chunk of \
                     completion {expected_id:?}, got {:?}",
                    event.document
                );
            }

            // The deltas concatenate into exactly the text the one-document framing of the
            // same turn reports.
            let streamed: String = events
                .iter()
                .filter_map(|event| event.document["choices"][0]["delta"]["content"].as_str())
                .collect();
            assert_eq!(
                streamed, expected_text,
                "case {case:?} turn {index}: expected the chunks to concatenate into the \
                 served text, got {streamed:?}"
            );

            // Only the last event ends the completion, and only it reports the totals.
            let (last, earlier) = events
                .split_last()
                .expect("a stream that delivered at least one event");
            for (position, event) in earlier.iter().enumerate() {
                assert!(
                    event.document["choices"][0]["finish_reason"].is_null()
                        && event.document["usage"].is_null(),
                    "case {case:?} turn {index}: expected event {position} to end nothing, got \
                     {:?}",
                    event.document
                );
            }
            let prompt_tokens = state::count_text_tokens(&state::prompt_text_of_body(&payload));
            let completion_tokens = state::count_text_tokens(&expected_text);
            assert_eq!(
                (
                    last.document["choices"][0]["finish_reason"].clone(),
                    last.document["usage"].clone()
                ),
                (
                    json!("stop"),
                    json!({
                        "prompt_tokens": prompt_tokens,
                        "completion_tokens": completion_tokens,
                        "total_tokens": prompt_tokens + completion_tokens,
                    })
                ),
                "case {case:?} turn {index}: expected the last event to end the completion and \
                 report its totals, got {:?}",
                last.document
            );

            // The frames are what the trajectory RETAINED for the turn, read the way the
            // next request would read it.
            let store = engine.state::<ServiceState>();
            let guard = store.lock();
            let turn = guard
                .trajectory(&arn, trajectory_id)
                .and_then(|trajectory| trajectory.turns.get(index))
                .unwrap_or_else(|| {
                    panic!("case {case:?} turn {index}: expected the turn to be captured")
                });
            assert_eq!(
                (
                    turn.response_body == reply.body,
                    turn.response_content_type.as_deref()
                ),
                (true, Some(EVENT_STREAM_MEDIA_TYPE)),
                "case {case:?} turn {index}: expected the served frames to be the recorded \
                 ones, got {} recorded byte(s) labelled {:?}",
                turn.response_body.len(),
                turn.response_content_type
            );
        }
    }
}

/// RULE: a trajectory id names ONE trajectory of the account, owned by the JOB whose call
/// first established it, so a sampling call of any OTHER job — another job name, or another
/// job category — captures no turn under that id: it is refused, and the owner's trajectory
/// is left exactly as it stands. (A different account is not a different job: that half of
/// the rule is pinned in `job_identity_keys_the_trajectory.rs`.)
#[tokio::test]
async fn a_trajectory_id_belongs_to_the_job_that_established_it() {
    let (engine, router) = mounted_service();
    let owner = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "run-a");
    let second = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "run-b");
    let third = job_arn(
        "aws",
        "us-east-1",
        "210987654321",
        "AgentRFTEvaluation",
        "run-a",
    );
    // How many turns each job tries to capture under the one shared id: the owner's land,
    // every other job's are refused.
    let rows = [(&owner, 2usize), (&second, 1), (&third, 3)];

    for (arn, _turns) in rows {
        create_job(&engine, arn);
    }

    for (arn, turns) in rows {
        for turn in 0..turns {
            let reply = sample(&router, arn, "shared-id", &chat_payload("hello"), false).await;
            if arn == &owner {
                assert_eq!(
                    reply.status,
                    200,
                    "case {arn:?} (turn {turn}): expected the owning job's turn to answer 200, \
                     got {} / {}",
                    reply.status,
                    reply.text()
                );
            } else {
                let expected = state::AppendRefusal::AnotherJob.message("shared-id");
                assert_eq!(
                    (reply.status, reply.error_code(), reply.message()),
                    (400, "ValidationException".to_string(), expected.clone()),
                    "case {arn:?} (turn {turn}): expected another job's turn under an established \
                     id to be refused {expected:?}, got {} {:?} / {}",
                    reply.status,
                    reply.error_code(),
                    reply.text()
                );
            }
        }
    }

    let store = engine.state::<ServiceState>();
    let guard = store.lock();
    assert_eq!(
        guard.trajectories.len(),
        1,
        "case \"distinct jobs\": expected one trajectory for one trajectory id, got {}",
        guard.trajectories.len()
    );
    for (arn, _turns) in rows {
        let actual = guard
            .trajectory(arn, "shared-id")
            .map_or(0, |trajectory| trajectory.turns.len());
        let expected = if arn == &owner { 2 } else { 0 };
        assert_eq!(
            actual, expected,
            "case {arn:?}: expected {expected} captured turn(s), got {actual}"
        );
    }
}

// ---------------------------------------------------------------------------
// CompleteRollout
// ---------------------------------------------------------------------------

/// The sentence a rollout-lifecycle call is refused with when the trajectory's current
/// status does not admit the transition it asks for.
///
/// Written out here rather than taken from the service, so the suite pins the wording
/// and not whatever the implementation happens to produce: the fixed text is
/// "Cannot transition trajectory " / " to " / " from current status: ", the target is
/// the status the call would move the trajectory to and the current status is the one
/// the stored trajectory holds.
fn transition_sentence(trajectory_id: &str, target: &str, current: &str) -> String {
    format!("Cannot transition trajectory {trajectory_id} to {target} from current status: {current}")
}

/// The sentence a SEAL is refused with when the trajectory's current status does not
/// admit it.
///
/// Written out here for the same reason as [`transition_sentence`]: a seal that would make
/// a trajectory the platform already failed usable again is answered by naming that
/// termination — fixed text "Trajectory " / " was terminated by the platform. Contact AWS
/// support with this trajectory id if the issue persists.", with the trajectory id from
/// the request — and every other seal the lifecycle does not admit gets the transition
/// sentence.
fn seal_refusal_sentence(trajectory_id: &str, target: &str, current: &str) -> String {
    if (current, target) == ("failed", "ready") {
        format!(
            "Trajectory {trajectory_id} was terminated by the platform. Contact AWS support \
             with this trajectory id if the issue persists."
        )
    } else {
        transition_sentence(trajectory_id, target, current)
    }
}

/// RULE: `CompleteRollout` seals the trajectory with its terminal status; that seal is
/// the trajectory's status from then on, and because the lifecycle runs forwards once,
/// EVERY later seal is refused
/// `400 ValidationException` with the sentence its case takes — the one asking for the
/// status the trajectory already holds as much as the one asking for the OTHER terminal
/// status, whatever identifier it carries — and no further
/// turn can be appended either.
#[tokio::test]
async fn complete_rollout_seals_the_trajectory_and_refuses_every_later_seal() {
    // Rows: the status the first call asks for (including the omitted form,
    // which the model leaves optional), and the status a later call tries to
    // move it to. The catalogue of values comes from the model's own
    // `CompletionStatus` enum.
    let rows: [(&str, Option<&str>, state::CompletionStatus, &str); 3] = [
        (
            "sealed ready",
            Some("ready"),
            state::CompletionStatus::Ready,
            "failed",
        ),
        (
            "sealed failed",
            Some("failed"),
            state::CompletionStatus::Failed,
            "ready",
        ),
        (
            "Status omitted",
            None,
            state::CompletionStatus::Ready,
            "failed",
        ),
    ];

    for (case, requested, expected, other) in rows {
        let (engine, router) = mounted_service();
        let arn = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "run-1");
        create_job(&engine, &arn);
        assert_eq!(
            sample(&router, &arn, "traj-1", &chat_payload("go"), false)
                .await
                .status,
            200,
            "case {case:?}: expected the first Sample to answer 200"
        );

        let sealed = complete_rollout(&router, &arn, "traj-1", requested, "tok-1").await;
        assert_eq!(
            sealed.status,
            200,
            "case {case:?}: expected CompleteRollout to answer 200, got {} / {}",
            sealed.status,
            sealed.text()
        );

        {
            let store = engine.state::<ServiceState>();
            let guard = store.lock();
            let trajectory = guard
                .trajectory(&arn, "traj-1")
                .unwrap_or_else(|| panic!("case {case:?}: expected the trajectory in state"));
            assert_eq!(
                trajectory.completion_status,
                Some(expected),
                "case {case:?}: expected completion status {expected:?}, got {:?}",
                trajectory.completion_status
            );
            assert_eq!(
                trajectory.status,
                expected.lifecycle_status(),
                "case {case:?}: expected the sealed trajectory to hold the status it was sealed \
                 with, got {:?}",
                trajectory.status
            );
            assert_eq!(
                trajectory.complete_rollout_token.as_deref(),
                Some("tok-1"),
                "case {case:?}: expected the sealing ClientToken to be recorded, got {:?}",
                trajectory.complete_rollout_token
            );
        }

        // The lifecycle runs forwards once: every later call is refused with the sentence
        // its case takes, whether it asks for the status the trajectory already holds or
        // for the OTHER terminal status.
        for (replay_case, token, target) in [
            ("fresh token, same status", "tok-2", expected.as_str()),
            ("fresh token, the other terminal status", "tok-3", other),
        ] {
            let asked = if target == other { Some(other) } else { requested };
            let replay = complete_rollout(&router, &arn, "traj-1", asked, token).await;
            let answer = (
                400,
                "ValidationException".to_string(),
                seal_refusal_sentence("traj-1", target, expected.as_str()),
            );
            assert_eq!(
                (replay.status, replay.error_code(), replay.message()),
                answer.clone(),
                "case {case:?}/{replay_case:?}: expected {answer:?}, got {} {:?} / {}",
                replay.status,
                replay.error_type,
                replay.text()
            );
        }

        // And neither later seal wrote anything: the trajectory is exactly as the accepted
        // one sealed it, under the identifier THAT seal was made under.
        {
            let store = engine.state::<ServiceState>();
            let guard = store.lock();
            let trajectory = guard
                .trajectory(&arn, "traj-1")
                .unwrap_or_else(|| panic!("case {case:?}: expected the trajectory in state"));
            assert_eq!(
                (
                    trajectory.completion_status,
                    trajectory.status,
                    trajectory.complete_rollout_token.clone()
                ),
                (
                    Some(expected),
                    expected.lifecycle_status(),
                    Some("tok-1".to_string())
                ),
                "case {case:?}: expected the later seals to change nothing, got {:?} / {:?} / \
                 {:?}",
                trajectory.completion_status,
                trajectory.status,
                trajectory.complete_rollout_token
            );
        }

        // And no further turn is appended, by either sampling operation.
        for streamed in [false, true] {
            let refused = sample(&router, &arn, "traj-1", &chat_payload("more"), streamed).await;
            assert_eq!(
                refused.status,
                400,
                "case {case:?}/streamed={streamed}: expected a sealed trajectory to refuse another \
                 turn with 400, got {} / {}",
                refused.status,
                refused.text()
            );
            assert_eq!(
                refused.error_code(),
                "ValidationException",
                "case {case:?}/streamed={streamed}: expected ValidationException, got {:?}",
                refused.error_type
            );
        }
        let store = engine.state::<ServiceState>();
        let guard = store.lock();
        let turns = guard
            .trajectory(&arn, "traj-1")
            .map_or(0, |trajectory| trajectory.turns.len());
        assert_eq!(
            turns, 1,
            "case {case:?}: expected the sealed trajectory to still hold 1 turn, got {turns}"
        );
    }
}

/// RULE: marking a rollout FAILED needs no captured turn — a rollout that failed before
/// it issued any inference call is the normal case of it, so the mark itself is what
/// establishes the trajectory and its terminal status — while a mark claiming the rollout
/// completed successfully (`ready`, which is also what an omitted `Status` means) is a
/// claim ABOUT a rollout that ran, so a `(JobArn, TrajectoryId)` pair no sampling call
/// materialised is reported absent for the account instead, as the reward submission that
/// only READS one is.
///
/// Rows differ along the terminal status asked for (including the omitted form the model
/// leaves optional), the trajectory id's length (both modelled bounds of `@length`
/// 1..256, and an ordinary one) and how the ARN addresses the job (its partition,
/// account and job category).
/// One row of the never-sampled table: a mark of a pair nothing sampled, and what the
/// mark establishes.
struct NeverSampledRow {
    case: &'static str,
    /// The ARN every call of the row carries.
    arn: String,
    trajectory_id: String,
    /// The `Status` the mark carries, `None` for the omitted form the model leaves
    /// optional.
    requested: Option<&'static str>,
    /// The status the mark seals the trajectory with, `None` where it establishes nothing
    /// at all.
    seals: Option<&'static str>,
}

#[tokio::test]
async fn a_never_sampled_rollout_is_sealed_only_by_a_failed_mark() {
    let at_max_id = "t".repeat(256);
    let rows = vec![
        NeverSampledRow {
            case: "failed, the normal pre-inference failure path",
            arn: job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "unsampled-run"),
            trajectory_id: "traj-unsampled".to_string(),
            requested: Some("failed"),
            seals: Some("failed"),
        },
        NeverSampledRow {
            case: "failed, id at the 1-character minimum, evaluation category",
            arn: job_arn(
                "aws",
                "us-east-1",
                "210987654321",
                "AgentRFTEvaluation",
                "unsampled-eval",
            ),
            trajectory_id: "t".to_string(),
            requested: Some("failed"),
            seals: Some("failed"),
        },
        NeverSampledRow {
            case: "ready, id at the 256-character maximum, another account",
            arn: job_arn(
                "aws",
                "us-east-1",
                "123456789012",
                "AgentRFT",
                "unsampled-far",
            ),
            trajectory_id: at_max_id,
            requested: Some("ready"),
            seals: None,
        },
        NeverSampledRow {
            case: "Status omitted, which asks for ready",
            arn: job_arn("aws", "us-west-2", "123456789012", "AgentRFT", "unsampled-default"),
            trajectory_id: "traj-default".to_string(),
            requested: None,
            seals: None,
        },
    ];

    for NeverSampledRow {
        case,
        arn,
        trajectory_id,
        requested,
        seals,
    } in rows
    {
        let trajectory_id = trajectory_id.as_str();
        let (engine, router) = mounted_service();
        create_job(&engine, &arn);

        // Before any mark exists there is no trajectory to score: the reward submission
        // reports the pair absent.
        let early = update_reward(&router, &arn, trajectory_id, &[0.5], "tok-r").await;
        assert_eq!(
            (early.status, early.error_code().as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected 404 ResourceNotFoundException before any mark, got {} {:?} / \
             {}",
            early.status,
            early.error_type,
            early.text()
        );
        assert_eq!(
            early.message(),
            format!("Trajectory {trajectory_id} not found for account {ACCOUNT}"),
            "case {case:?}: expected the trajectory-not-found sentence, got {:?}",
            early.message()
        );

        let Some(sealed_with) = seals else {
            // A mark claiming success names a rollout this service holds nothing for.
            let refused = complete_rollout(&router, &arn, trajectory_id, requested, "tok-c").await;
            assert_eq!(
                (
                    refused.status,
                    refused.error_code().as_str(),
                    refused.message()
                ),
                (
                    404,
                    "ResourceNotFoundException",
                    format!("Trajectory {trajectory_id} not found for account {ACCOUNT}")
                ),
                "case {case:?}: expected the never-sampled pair to be reported absent, got {} \
                 {:?} / {}",
                refused.status,
                refused.error_type,
                refused.text()
            );
            let held = engine.state::<ServiceState>().lock().trajectories.len();
            assert_eq!(
                held, 0,
                "case {case:?}: expected the refused mark to have written nothing, got {held} \
                 trajectory/ies"
            );
            continue;
        };

        // The mark itself is served, and it is what brings the trajectory into being.
        let sealed = complete_rollout(&router, &arn, trajectory_id, requested, "tok-c").await;
        assert_eq!(
            (sealed.status, sealed.error_code().as_str(), sealed.message()),
            (200, "", String::new()),
            "case {case:?}: expected the mark of a never-sampled rollout to answer 200 with no \
             error, got {} {:?} / {}",
            sealed.status,
            sealed.error_type,
            sealed.text()
        );
        {
            let store = engine.state::<ServiceState>();
            let guard = store.lock();
            let trajectory = guard.trajectory(&arn, trajectory_id).unwrap_or_else(|| {
                panic!("case {case:?}: expected the mark to have created the trajectory")
            });
            assert_eq!(
                (
                    trajectory.turns.len(),
                    trajectory.status.as_str(),
                    trajectory.completion_status.map(state::CompletionStatus::as_str),
                    trajectory.complete_rollout_token.clone(),
                ),
                (
                    0,
                    sealed_with,
                    Some(sealed_with),
                    Some("tok-c".to_string())
                ),
                "case {case:?}: expected a turn-less trajectory sealed {sealed_with:?}, got \
                 {trajectory:?}"
            );
        }

        // The mark is the whole transition, and the lifecycle has no transition left to
        // take: a second mark of the outcome already recorded is refused like every other
        // later seal, under a fresh identifier as under the recorded one, and writes
        // nothing.
        let again = complete_rollout(&router, &arn, trajectory_id, requested, "tok-c2").await;
        assert_eq!(
            (
                again.status,
                again.error_code(),
                again.message()
            ),
            (
                400,
                "ValidationException".to_string(),
                transition_sentence(trajectory_id, sealed_with, sealed_with)
            ),
            "case {case:?}: expected a second mark of the recorded outcome to be refused, got \
             {} {:?} / {}",
            again.status,
            again.error_type,
            again.text()
        );
        {
            let store = engine.state::<ServiceState>();
            let guard = store.lock();
            let trajectory = guard.trajectory(&arn, trajectory_id).unwrap_or_else(|| {
                panic!("case {case:?}: expected the trajectory the first mark established")
            });
            assert_eq!(
                (
                    trajectory.status.as_str(),
                    trajectory.completion_status.map(state::CompletionStatus::as_str),
                    trajectory.complete_rollout_token.clone(),
                ),
                (sealed_with, Some(sealed_with), Some("tok-c".to_string())),
                "case {case:?}: expected the second mark to write nothing, got {trajectory:?}"
            );
        }

        // And the reward submission is answered by the status the mark established: a
        // terminal `failed` admits no reward at all — a transition the trajectory's status
        // does not admit — while a trajectory sealed `ready` gets past the
        // transition and is held to one score per captured turn, of which a never-sampled
        // rollout has none, which IS a statement about the request's parameters.
        let rewarded = update_reward(&router, &arn, trajectory_id, &[0.5], "tok-r2").await;
        let (expected_status, expected_code, expected_message) = if sealed_with == "ready" {
            (
                400,
                "ValidationException",
                format!(
                    "Rewards list must contain one reward value per turn in the trajectory; \
                     trajectory {trajectory_id} has 0 turn(s) but 1 reward value(s) were provided"
                ),
            )
        } else {
            (
                400,
                "ValidationException",
                transition_sentence(trajectory_id, "reward_received", sealed_with),
            )
        };
        assert_eq!(
            (
                rewarded.status,
                rewarded.error_code().as_str(),
                rewarded.message().as_str()
            ),
            (expected_status, expected_code, expected_message.as_str()),
            "case {case:?}: expected {expected_status} {expected_code} {expected_message:?} for \
             the reward submission, got {} {:?} / {}",
            rewarded.status,
            rewarded.error_type,
            rewarded.text()
        );

        // A sealed trajectory appends no turn, whether a turn was ever captured or not.
        for streamed in [false, true] {
            let refused = sample(&router, &arn, trajectory_id, &chat_payload("go"), streamed).await;
            assert_eq!(
                (refused.status, refused.error_code().as_str()),
                (400, "ValidationException"),
                "case {case:?}/streamed={streamed}: expected the seal to refuse a turn, got {} \
                 {:?} / {}",
                refused.status,
                refused.error_type,
                refused.text()
            );
        }
    }
}

/// RULE: sealing a rollout is ONE transition on the stored trajectory, applied under the
/// lock that reads it — creating the record when the mark is the `failed` one that
/// establishes it — so however many identical marks arrive at once exactly ONE of them
/// writes the seal and is answered the `200` and empty output, while every other is refused
/// the transition the trajectory has by then already taken, whatever identifier it carries.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn simultaneous_marks_of_one_rollout_commit_exactly_once() {
    // Rows differ along how many marks race — a pair, the five of the reported race,
    // and more marks than the runtime has worker threads — along the terminal status
    // they ask for, and along whether the rollout they seal was sampled at all, which
    // is what decides whether the winning mark CREATES the record or transitions one
    // that already stands.
    for (case, marks, status, sampled) in [
        ("two simultaneous marks, failed", 2usize, "failed", false),
        ("five simultaneous marks, failed", 5, "failed", false),
        (
            "nine simultaneous marks, ready, on a sampled rollout",
            9,
            "ready",
            true,
        ),
    ] {
        let (engine, router) = mounted_service();
        let arn = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "race-run");
        create_job(&engine, &arn);
        if sampled {
            assert_eq!(
                sample(&router, &arn, "traj-race", &chat_payload("go"), false)
                    .await
                    .status,
                200,
                "case {case:?}: expected the seeding turn to answer 200"
            );
        }

        // Every mark waits at the barrier, so they are released together rather than
        // one after another.
        let barrier = Arc::new(tokio::sync::Barrier::new(marks));
        let mut tasks = Vec::with_capacity(marks);
        for mark in 0..marks {
            let router = router.clone();
            let arn = arn.clone();
            let barrier = Arc::clone(&barrier);
            let token = format!("tok-{mark}");
            tasks.push(tokio::spawn(async move {
                barrier.wait().await;
                complete_rollout(&router, &arn, "traj-race", Some(status), &token).await
            }));
        }

        let mut accepted = Vec::new();
        let mut refused = Vec::new();
        for task in tasks {
            let reply = task.await.expect("a mark task to run to completion");
            if reply.status == 200 {
                accepted.push(reply);
            } else {
                refused.push(reply);
            }
        }

        assert_eq!(
            accepted.len(),
            1,
            "case {case:?}: expected exactly 1 of {marks} simultaneous marks to commit, got {} \
             accepted and {} refused ({:?})",
            accepted.len(),
            refused.len(),
            refused
                .iter()
                .map(|reply| (reply.status, reply.error_code(), reply.message()))
                .collect::<Vec<_>>()
        );
        for reply in &accepted {
            assert_eq!(
                (reply.error_code().as_str(), reply.text().as_str()),
                ("", "{}"),
                "case {case:?}: expected the mark that commits to answer the empty output, got \
                 {:?} / {}",
                reply.error_type,
                reply.text()
            );
        }
        // Every other mark found the transition already taken and was refused by the
        // trajectory's own status, in the one sentence the lifecycle words that with.
        for reply in &refused {
            assert_eq!(
                (reply.status, reply.error_code(), reply.message()),
                (
                    400,
                    "ValidationException".to_string(),
                    transition_sentence("traj-race", status, status)
                ),
                "case {case:?}: expected a losing mark to be refused the transition, got {} \
                 {:?} / {}",
                reply.status,
                reply.error_type,
                reply.text()
            );
        }

        // One trajectory, sealed once by ONE of the racing marks — the identifier the store
        // records is that mark's and nothing is written twice — is what the next caller
        // reads.
        {
            let store = engine.state::<ServiceState>();
            let guard = store.lock();
            assert_eq!(
                guard.trajectories.len(),
                1,
                "case {case:?}: expected the race to leave exactly 1 trajectory, got {}",
                guard.trajectories.len()
            );
            let trajectory = guard
                .trajectory(&arn, "traj-race")
                .unwrap_or_else(|| panic!("case {case:?}: expected the raced trajectory"));
            assert_eq!(
                (
                    trajectory.turns.len(),
                    trajectory.status.as_str(),
                    trajectory.completion_status.map(state::CompletionStatus::as_str),
                ),
                (usize::from(sampled), status, Some(status)),
                "case {case:?}: expected one trajectory sealed {status:?}, got {trajectory:?}"
            );
            // Exactly one of the racing marks wrote the seal, so the identifier recorded
            // with it is one of theirs.
            let recorded = trajectory.complete_rollout_token.clone();
            let tokens: Vec<String> = (0..marks).map(|mark| format!("tok-{mark}")).collect();
            assert!(
                recorded
                    .as_ref()
                    .is_some_and(|token| tokens.contains(token)),
                "case {case:?}: expected the seal to record the identifier of one of the \
                 {marks} marks ({tokens:?}), got {recorded:?}"
            );
        }
    }
}

/// The reward list the submission numbered `submission` carries for a trajectory of `turns`
/// captured turns: one score per turn, carrying the submission's own number, so the scores
/// the store ends up holding name WHICH submission wrote them.
fn racing_rewards(submission: usize, turns: usize) -> Vec<f64> {
    let base = f64::from(u32::try_from(submission).expect("a small submission count"));
    (0..turns)
        .map(|turn| base + f64::from(u32::try_from(turn).expect("a small turn count")) / 100.0)
        .collect()
}

/// RULE: recording the scores is ONE transition of the stored trajectory, applied under the
/// lock that reads it, so however many submissions arrive at once exactly ONE commits and
/// every other asks for a transition the status the winner established does not admit — and
/// such a refusal is the modelled `400 ValidationException` carrying the transition sentence,
/// whether the losing call raced the one that committed or followed it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn simultaneous_reward_submissions_commit_exactly_once() {
    // Rows differ along how many submissions race — a pair, five, and more submissions than
    // the runtime has worker threads — and along how many turns the sealed rollout captured,
    // which is how many scores each of them carries.
    for (case, submissions, turns) in [
        ("two simultaneous submissions, one turn", 2usize, 1usize),
        ("five simultaneous submissions, two turns", 5, 2),
        ("nine simultaneous submissions, three turns", 9, 3),
    ] {
        let (engine, router) = mounted_service();
        let arn = job_arn(
            "aws",
            "us-east-1",
            "123456789012",
            "AgentRFT",
            "reward-race-run",
        );
        create_job(&engine, &arn);
        for turn in 0..turns {
            // Alternate the two sampling operations, so a row's turns are not all served by
            // the same one.
            let served = sample(
                &router,
                &arn,
                "traj-race",
                &chat_payload("go"),
                turn % 2 == 1,
            )
            .await;
            assert_eq!(
                served.status,
                200,
                "case {case:?}: expected the seeding turn {turn} to answer 200, got {} / {}",
                served.status,
                served.text()
            );
        }
        let sealed = complete_rollout(&router, &arn, "traj-race", Some("ready"), "tok-seal").await;
        assert_eq!(
            sealed.status,
            200,
            "case {case:?}: expected the seal to answer 200, got {} / {}",
            sealed.status,
            sealed.text()
        );

        // Every submission waits at the barrier, so they are released together rather than
        // one after another.
        let barrier = Arc::new(tokio::sync::Barrier::new(submissions));
        let mut tasks = Vec::with_capacity(submissions);
        for submission in 0..submissions {
            let router = router.clone();
            let arn = arn.clone();
            let barrier = Arc::clone(&barrier);
            tasks.push(tokio::spawn(async move {
                barrier.wait().await;
                let reply = update_reward(
                    &router,
                    &arn,
                    "traj-race",
                    &racing_rewards(submission, turns),
                    &format!("reward-tok-{submission}"),
                )
                .await;
                (submission, reply)
            }));
        }

        let mut accepted = Vec::new();
        let mut refused = Vec::new();
        for task in tasks {
            let (submission, reply) = task.await.expect("a submission task to run to completion");
            if reply.status == 200 {
                accepted.push(submission);
            } else {
                refused.push(reply);
            }
        }

        assert_eq!(
            accepted.len(),
            1,
            "case {case:?}: expected exactly 1 of {submissions} simultaneous submissions to be \
             accepted, got {} accepted and {} refused ({:?})",
            accepted.len(),
            refused.len(),
            refused
                .iter()
                .map(|reply| (reply.status, reply.error_code()))
                .collect::<Vec<_>>()
        );
        let sentence = transition_sentence("traj-race", "reward_received", "reward_received");
        for reply in &refused {
            assert_eq!(
                (
                    reply.status,
                    reply.error_code().as_str(),
                    reply.message().as_str()
                ),
                (400, "ValidationException", sentence.as_str()),
                "case {case:?}: expected every losing submission to be refused 400 \
                 ValidationException {sentence:?}, got {} {:?} / {}",
                reply.status,
                reply.error_type,
                reply.text()
            );
        }

        // The scores the ONE accepted submission carried, under the identifier that
        // submission was made under, are what the next caller reads.
        let winner = accepted[0];
        {
            let store = engine.state::<ServiceState>();
            let guard = store.lock();
            let trajectory = guard
                .trajectory(&arn, "traj-race")
                .unwrap_or_else(|| panic!("case {case:?}: expected the raced trajectory"));
            assert_eq!(
                (
                    trajectory.status.as_str(),
                    trajectory.rewards.clone(),
                    trajectory.update_reward_token.clone(),
                ),
                (
                    "reward_received",
                    Some(racing_rewards(winner, turns)),
                    Some(format!("reward-tok-{winner}")),
                ),
                "case {case:?}: expected the scores of submission {winner} alone, got \
                 {trajectory:?}"
            );
        }
    }
}

/// RULE (the same rule, reached through the other operation after a race): a rollout the
/// race sealed `failed` has taken its one transition, so a reward submission that FOLLOWS
/// the race asks for a transition the trajectory's current status does not admit and is
/// refused the modelled `400 ValidationException` with the transition sentence naming the
/// status the race left it in, writing nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reward_submission_following_a_failed_mark_race_is_refused_as_a_validation_error() {
    // Rows differ along how many marks raced and how many scores the submission that follows
    // them carries — neither changes what the status the race established admits.
    for (case, marks, scores) in [
        ("two racing marks, one score", 2usize, 1usize),
        ("five racing marks, three scores", 5, 3),
    ] {
        let (engine, router) = mounted_service();
        let arn = job_arn(
            "aws",
            "us-east-1",
            "123456789012",
            "AgentRFT",
            "post-race-run",
        );
        create_job(&engine, &arn);

        let barrier = Arc::new(tokio::sync::Barrier::new(marks));
        let mut tasks = Vec::with_capacity(marks);
        for mark in 0..marks {
            let router = router.clone();
            let arn = arn.clone();
            let barrier = Arc::clone(&barrier);
            let token = format!("mark-tok-{mark}");
            tasks.push(tokio::spawn(async move {
                barrier.wait().await;
                complete_rollout(&router, &arn, "traj-race", Some("failed"), &token).await
            }));
        }
        let mut accepted = 0usize;
        for task in tasks {
            let reply = task.await.expect("a mark task to run to completion");
            if reply.status == 200 {
                accepted += 1;
            }
        }
        // Exactly one mark takes the transition; the rest find it already taken.
        assert_eq!(
            accepted, 1,
            "case {case:?}: expected exactly 1 of {marks} simultaneous marks of one outcome to \
             be answered 200, got {accepted}"
        );

        let reply = update_reward(
            &router,
            &arn,
            "traj-race",
            &racing_rewards(0, scores),
            "reward-after-the-race",
        )
        .await;
        let sentence = transition_sentence("traj-race", "reward_received", "failed");
        assert_eq!(
            (
                reply.status,
                reply.error_code().as_str(),
                reply.message().as_str()
            ),
            (400, "ValidationException", sentence.as_str()),
            "case {case:?}: expected 400 ValidationException {sentence:?} for a submission \
             following the race, got {} {:?} / {}",
            reply.status,
            reply.error_type,
            reply.text()
        );

        // The refused submission recorded nothing: the trajectory is still the one the race
        // sealed.
        {
            let store = engine.state::<ServiceState>();
            let guard = store.lock();
            let trajectory = guard
                .trajectory(&arn, "traj-race")
                .unwrap_or_else(|| panic!("case {case:?}: expected the raced trajectory"));
            assert_eq!(
                (
                    trajectory.status.as_str(),
                    trajectory.completion_status.map(state::CompletionStatus::as_str),
                    trajectory.rewards.clone(),
                    trajectory.update_reward_token.clone(),
                ),
                ("failed", Some("failed"), None, None),
                "case {case:?}: expected the sealed trajectory to be left as the race left it, \
                 got {trajectory:?}"
            );
        }
    }
}

/// RULE: a trajectory the SEAL creates is held to the same store-wide bound a first
/// captured turn is — this emulator keeps every trajectory in memory for the life of the
/// process, so what a caller can create is bounded whichever call creates it — and the
/// bound is reported as the modelled `ServiceQuotaExceededException` with nothing written;
/// a mark that creates nothing — one of a pair the store already holds, or one claiming a
/// rollout the store knows nothing about completed successfully — asks for no new capacity
/// and is answered without the bound standing in its way.
#[tokio::test]
async fn a_mark_that_would_create_a_trajectory_past_the_store_bound_is_a_quota() {
    // Rows differ along the terminal status the mark of an absent pair asks for, which is
    // what decides whether it would create a record at all: only the `failed` mark that
    // establishes a trajectory can reach the bound.
    for (status, expected) in [
        (
            "failed",
            (
                402,
                "ServiceQuotaExceededException",
                // The ONE wording of this bound, which the sampling path reports it with
                // too: a trajectory is created by a first captured turn or by a failed
                // mark, and neither can take the store past the ceiling.
                state::AppendRefusal::TrajectoryQuota.message("one-too-many"),
            ),
        ),
        (
            "ready",
            (
                404,
                "ResourceNotFoundException",
                state::trajectory_not_found_message("one-too-many"),
            ),
        ),
    ] {
        let (engine, router) = mounted_service();
        let arn = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "full-run");
        create_job(&engine, &arn);

        // Fill the store to its bound directly, so the test does not have to drive ten
        // thousand requests to reach it.
        {
            let store = engine.state::<ServiceState>();
            let mut guard = store.lock();
            let now = std::time::SystemTime::now();
            for index in 0..state::MAX_TRAJECTORIES {
                let id = format!("seeded-{index}");
                guard.trajectories.insert(
                    state::trajectory_key(&id),
                    state::Trajectory::new(&arn, &id, now),
                );
            }
        }

        let refused = complete_rollout(&router, &arn, "one-too-many", Some(status), "tok").await;
        assert_eq!(
            (
                refused.status,
                refused.error_code(),
                refused.message()
            ),
            (expected.0, expected.1.to_string(), expected.2.clone()),
            "case {status:?}: expected {expected:?} for a mark of an absent pair at the bound, \
             got {} {:?} / {}",
            refused.status,
            refused.error_type,
            refused.text()
        );

        // A mark of a pair the store already holds creates nothing, so the bound does not
        // stand in its way.
        let sealed = complete_rollout(&router, &arn, "seeded-0", Some(status), "tok").await;
        assert_eq!(
            sealed.status,
            200,
            "case {status:?}: expected a mark of a held pair to be served at the bound, got {} / \
             {}",
            sealed.status,
            sealed.text()
        );

        let store = engine.state::<ServiceState>();
        let guard = store.lock();
        assert_eq!(
            (
                guard.trajectories.len(),
                guard.trajectory(&arn, "one-too-many").is_some()
            ),
            (state::MAX_TRAJECTORIES, false),
            "case {status:?}: expected the refused mark to write nothing, got {} trajectory/ies",
            guard.trajectories.len()
        );
    }
}


/// RULE: `UpdateReward` records the reward list on a trajectory sealed `ready`
/// and moves it to `reward_received` — the one transition that status admits — so a
/// trajectory that is not sealed, one sealed `failed`, and one already rewarded (by
/// the same list or another, under an identifier no submission of it was made under) are all
/// refused `400 ValidationException` with the transition sentence.
#[tokio::test]
async fn update_reward_records_scores_only_on_a_ready_trajectory() {
    // Rows differ along the length and the values of the reward list: one score,
    // several mixed-sign fractional scores, a list whose scores are all zero, and
    // a long list. Each row captures one turn per score it submits, because the
    // submission carries one reward value per turn — the cardinality rule is
    // asserted on its own in `a_reward_list_carries_one_score_per_captured_turn`. The `other` list of a row is
    // the same length with different scores, so a row drives both a replay of the
    // recorded submission and a different one. (The EMPTY list is refused, not
    // recorded — see `an_empty_reward_list_is_refused`.)
    let rows: [(&str, Vec<f64>, Vec<f64>); 4] = [
        ("single reward", vec![1.0], vec![0.0]),
        (
            "mixed-sign fractional rewards",
            vec![0.5, -0.25, 3.0],
            vec![0.5, -0.25, 2.0],
        ),
        ("all-zero rewards", vec![0.0, 0.0], vec![1.0, 0.0]),
        (
            "long reward list",
            (0..64).map(|index| f64::from(index) / 8.0).collect(),
            (0..64).map(|index| f64::from(index) / 4.0).collect(),
        ),
    ];

    for (case, rewards, other) in rows {
        let (engine, router) = mounted_service();
        let arn = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "run-1");
        create_job(&engine, &arn);

        // Not eligible before CompleteRollout. One turn is captured per score the
        // row submits.
        for turn in 0..rewards.len() {
            assert_eq!(
                sample(&router, &arn, "traj-1", &chat_payload("go"), false)
                    .await
                    .status,
                200,
                "case {case:?}: expected Sample {turn} to answer 200"
            );
        }
        let early = update_reward(&router, &arn, "traj-1", &rewards, "tok-r").await;
        assert_eq!(
            (
                early.status,
                early.error_code().as_str(),
                early.message().as_str()
            ),
            (
                400,
                "ValidationException",
                transition_sentence("traj-1", "reward_received", "in_progress").as_str()
            ),
            "case {case:?}: expected the transition refusal for an un-sealed trajectory, got {} \
             {:?} / {}",
            early.status,
            early.error_type,
            early.text()
        );

        // Sealed `ready`: the reward is recorded and the trajectory transitions.
        assert_eq!(
            complete_rollout(&router, &arn, "traj-1", Some("ready"), "tok-c")
                .await
                .status,
            200,
            "case {case:?}: expected CompleteRollout to answer 200"
        );
        let accepted = update_reward(&router, &arn, "traj-1", &rewards, "tok-r").await;
        assert_eq!(
            accepted.status,
            200,
            "case {case:?}: expected UpdateReward to answer 200, got {} / {}",
            accepted.status,
            accepted.text()
        );
        {
            let store = engine.state::<ServiceState>();
            let guard = store.lock();
            let trajectory = guard
                .trajectory(&arn, "traj-1")
                .unwrap_or_else(|| panic!("case {case:?}: expected the trajectory in state"));
            assert_eq!(
                trajectory.rewards.as_deref(),
                Some(rewards.as_slice()),
                "case {case:?}: expected the rewards to be persisted, got {:?}",
                trajectory.rewards
            );
            assert_eq!(
                trajectory.status,
                state::TrajectoryStatus::RewardReceived,
                "case {case:?}: expected reward-received status, got {:?}",
                trajectory.status
            );
            assert_eq!(
                trajectory.update_reward_token.as_deref(),
                Some("tok-r"),
                "case {case:?}: expected the UpdateReward ClientToken to be recorded, got {:?}",
                trajectory.update_reward_token
            );
        }

        // The reward is the whole transition: a later submission under a fresh identifier is
        // refused by the status it established, whether it repeats the recorded scores or
        // carries others. (The retry of the recorded submission, which carries the identifier
        // that submission was made under, is answered with its own success; see
        // `a_later_reward_submission_is_served_only_as_the_retry_of_the_recorded_one`.)
        let replayed_sentence = transition_sentence("traj-1", "reward_received", "reward_received");
        for (replay_case, submitted) in [("the same list", &rewards), ("a different list", &other)] {
            let reply = update_reward(&router, &arn, "traj-1", submitted, "tok-r2").await;
            assert_eq!(
                (
                    reply.status,
                    reply.error_code().as_str(),
                    reply.message().as_str()
                ),
                (
                    400,
                    "ValidationException",
                    replayed_sentence.as_str()
                ),
                "case {case:?}/{replay_case:?}: expected the transition refusal for an already \
                 rewarded trajectory, got {} {:?} / {}",
                reply.status,
                reply.error_type,
                reply.text()
            );
        }
        {
            let store = engine.state::<ServiceState>();
            let guard = store.lock();
            let persisted = guard
                .trajectory(&arn, "traj-1")
                .and_then(|trajectory| trajectory.rewards.clone());
            assert_eq!(
                persisted.as_deref(),
                Some(rewards.as_slice()),
                "case {case:?}: expected the refused call to leave the rewards alone, got {persisted:?}"
            );
        }

        // Sealed `failed` is terminal: it accepts no reward at all, not even one
        // carrying a score per captured turn.
        for turn in 0..rewards.len() {
            assert_eq!(
                sample(&router, &arn, "traj-2", &chat_payload("go"), true)
                    .await
                    .status,
                200,
                "case {case:?}: expected Sample {turn} on traj-2 to answer 200"
            );
        }
        assert_eq!(
            complete_rollout(&router, &arn, "traj-2", Some("failed"), "tok-c2")
                .await
                .status,
            200,
            "case {case:?}: expected CompleteRollout(failed) to answer 200"
        );
        let on_failed = update_reward(&router, &arn, "traj-2", &rewards, "tok-r3").await;
        assert_eq!(
            (
                on_failed.status,
                on_failed.error_code().as_str(),
                on_failed.message().as_str()
            ),
            (
                400,
                "ValidationException",
                transition_sentence("traj-2", "reward_received", "failed").as_str()
            ),
            "case {case:?}: expected the transition refusal for a trajectory sealed failed, got \
             {} {:?} / {}",
            on_failed.status,
            on_failed.error_type,
            on_failed.text()
        );
    }
}

/// Distinct score values a reward submission is filled from, as long as the
/// widest row below needs. The per-turn cardinality rule generalises over the
/// LENGTH of the list, so these values only have to be distinguishable from
/// each other.
const SCORE_POOL: [f64; 7] = [0.0, 0.25, -0.5, 1.0, 2.5, -1.25, 3.75];

/// RULE: a reward submission carries exactly one score per turn captured on the
/// trajectory — "Provide one reward value per turn in the trajectory"
/// (`smithy_query(query="doc",shape="UpdateRewardRequest",member="Rewards")`) —
/// so a list of any other length is refused as invalid and records nothing,
/// while a list of exactly that length is recorded.
#[tokio::test]
async fn a_reward_list_carries_one_score_per_captured_turn() {
    // The grid spans the rule's two free dimensions: how many turns the
    // trajectory captured, and how many scores the submission carries. Every
    // pair is driven, so each turn count is exercised with too few scores, the
    // matching count, and too many. (Zero scores is the EMPTY list, refused
    // before the trajectory is even resolved — see `modelled_rejections`.)
    let turn_counts = [1usize, 2, 3, 5];
    let reward_counts = [1usize, 2, 3, 4, 5, 7];

    for turns in turn_counts {
        for scores in reward_counts {
            let case = format!("{turns} captured turn(s), {scores} reward value(s)");
            let (engine, router) = mounted_service();
            let arn = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "run-1");
            create_job(&engine, &arn);

            // Capture the turns, alternating the sampling operation so the count
            // is the count of turns however they were served.
            for turn in 0..turns {
                assert_eq!(
                    sample(&router, &arn, "traj-1", &chat_payload("go"), turn % 2 == 1)
                        .await
                        .status,
                    200,
                    "case {case:?}: expected Sample {turn} to answer 200"
                );
            }
            assert_eq!(
                complete_rollout(&router, &arn, "traj-1", Some("ready"), "tok-c")
                    .await
                    .status,
                200,
                "case {case:?}: expected CompleteRollout to answer 200"
            );

            let rewards: Vec<f64> = SCORE_POOL[..scores].to_vec();
            let reply = update_reward(&router, &arn, "traj-1", &rewards, "tok-r").await;

            if scores == turns {
                assert_eq!(
                    reply.status,
                    200,
                    "case {case:?}: expected one score per turn to answer 200, got {} / {}",
                    reply.status,
                    reply.text()
                );
                let store = engine.state::<ServiceState>();
                let guard = store.lock();
                let trajectory = guard
                    .trajectory(&arn, "traj-1")
                    .unwrap_or_else(|| panic!("case {case:?}: expected the trajectory in state"));
                assert_eq!(
                    (trajectory.rewards.as_deref(), trajectory.status),
                    (
                        Some(rewards.as_slice()),
                        state::TrajectoryStatus::RewardReceived
                    ),
                    "case {case:?}: expected the scores recorded and reward-received status, got \
                     {:?} / {:?}",
                    trajectory.rewards,
                    trajectory.status
                );
                continue;
            }

            assert_eq!(
                (reply.status, reply.error_code().as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected 400 ValidationException for a mis-sized reward list, \
                 got {} {:?} / {}",
                reply.status,
                reply.error_type,
                reply.text()
            );
            // The `Message` member as the MODEL declares it on this service's error
            // shapes, so a refusal the framework made before reaching this
            // operation (which writes a lowercase `message`) cannot pass for it.
            assert_eq!(
                reply.json()["Message"].as_str(),
                Some(
                    format!(
                        "Rewards list must contain one reward value per turn in the trajectory; \
                         trajectory traj-1 has {turns} turn(s) but {scores} reward value(s) were \
                         provided"
                    )
                    .as_str()
                ),
                "case {case:?}: expected the per-turn cardinality sentence, got {:?}",
                reply.json()["Message"]
            );

            // The refused submission recorded nothing: the trajectory is still
            // the sealed, un-rewarded one the next caller reads.
            let store = engine.state::<ServiceState>();
            let guard = store.lock();
            let trajectory = guard
                .trajectory(&arn, "traj-1")
                .unwrap_or_else(|| panic!("case {case:?}: expected the trajectory in state"));
            assert_eq!(
                (
                    trajectory.rewards.clone(),
                    trajectory.status,
                    trajectory.update_reward_token.clone()
                ),
                (None, state::TrajectoryStatus::Ready, None),
                "case {case:?}: expected a refused UpdateReward to leave the sealed trajectory \
                 un-rewarded, got {:?} / {:?} / {:?}",
                trajectory.rewards,
                trajectory.status,
                trajectory.update_reward_token
            );
        }
    }
}

/// RULE: the per-turn cardinality is checked on the trajectory the request
/// names, so it is reached only once that trajectory is resolved and its status
/// admits the reward transition: a pair the store holds nothing for is not found,
/// and a trajectory that `CompleteRollout` has not sealed yet is refused by the
/// transition, whatever the submission's length.
#[tokio::test]
async fn an_unresolvable_or_unsealed_trajectory_is_answered_before_the_reward_count() {
    // Rows: the submission's length against a store holding one trajectory of
    // two captured turns, un-sealed.
    for scores in [1usize, 2, 3] {
        let case = format!("{scores} reward value(s)");
        let (engine, router) = mounted_service();
        let arn = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "run-1");
        create_job(&engine, &arn);
        for turn in 0..2 {
            assert_eq!(
                sample(&router, &arn, "traj-1", &chat_payload("go"), false)
                    .await
                    .status,
                200,
                "case {case:?}: expected Sample {turn} to answer 200"
            );
        }

        let rewards: Vec<f64> = SCORE_POOL[..scores].to_vec();

        let unknown = update_reward(&router, &arn, "no-such-trajectory", &rewards, "tok-r").await;
        assert_eq!(
            (unknown.status, unknown.error_code().as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected 404 ResourceNotFoundException for an unknown trajectory, \
             got {} {:?} / {}",
            unknown.status,
            unknown.error_type,
            unknown.text()
        );

        let unsealed = update_reward(&router, &arn, "traj-1", &rewards, "tok-r").await;
        assert_eq!(
            (
                unsealed.status,
                unsealed.error_code().as_str(),
                unsealed.message().as_str()
            ),
            (
                400,
                "ValidationException",
                transition_sentence("traj-1", "reward_received", "in_progress").as_str()
            ),
            "case {case:?}: expected the transition refusal for an un-sealed trajectory, got {} \
             {:?} / {}",
            unsealed.status,
            unsealed.error_type,
            unsealed.text()
        );

        let store = engine.state::<ServiceState>();
        let guard = store.lock();
        let trajectory = guard
            .trajectory(&arn, "traj-1")
            .unwrap_or_else(|| panic!("case {case:?}: expected the trajectory in state"));
        assert!(
            trajectory.rewards.is_none(),
            "case {case:?}: expected the refused submissions to record nothing, got {:?}",
            trajectory.rewards
        );
    }
}

// ---------------------------------------------------------------------------
// Refusals
// ---------------------------------------------------------------------------

/// RULE: `UpdateReward` names a trajectory it can only SCORE, so an id this emulator holds
/// no trajectory of the calling job under is not found; a `CompleteRollout` marking that
/// rollout FAILED ESTABLISHES one under an id no job owns yet, and establishes nothing
/// under one another job owns — either way it leaves every other trajectory of the
/// store alone.
#[tokio::test]
async fn an_unknown_trajectory_is_scored_by_nobody_and_sealed_on_its_own_pair() {
    let known = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "run-1");
    let other_job = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "run-2");
    let other_category = job_arn(
        "aws",
        "us-east-1",
        "210987654321",
        "AgentRFTEvaluation",
        "run-1",
    );

    // Rows: the pair that is looked up, against a store holding exactly
    // (known, "traj-1"). The job each row addresses EXISTS (it is created below), so a
    // row is answered because of its own pair and not because the job is
    // unresolvable — including the last row, whose job name matches the sampled one but
    // whose category names another job however it is addressed. The last element is whether
    // the row's `failed` mark ESTABLISHES a record: an id no job owns yet is established by
    // it, while "traj-1" belongs to the job that sampled it.
    let rows: [(&str, &String, &str, bool); 4] = [
        (
            "never-sampled trajectory id",
            &known,
            "never-sampled",
            true,
        ),
        (
            "trajectory id that differs by case",
            &known,
            "TRAJ-1",
            true,
        ),
        (
            "known trajectory id, other job run",
            &other_job,
            "traj-1",
            false,
        ),
        (
            "known trajectory id, other job category through another account",
            &other_category,
            "traj-1",
            false,
        ),
    ];

    for (case, arn, trajectory_id, establishes) in rows {
        let (engine, router) = mounted_service();
        create_job(&engine, &known);
        create_job(&engine, arn);
        assert_eq!(
            sample(&router, &known, "traj-1", &chat_payload("go"), false)
                .await
                .status,
            200,
            "case {case:?}: expected the seeding Sample to answer 200"
        );

        let rewarded = update_reward(&router, arn, trajectory_id, &[1.0], "tok").await;
        assert_eq!(
            (
                rewarded.status,
                rewarded.error_code().as_str(),
                rewarded.message().as_str()
            ),
            (
                404,
                "ResourceNotFoundException",
                format!("Trajectory {trajectory_id} not found for account {ACCOUNT}").as_str()
            ),
            "case {case:?}: expected UpdateReward to report the pair absent, got {} {:?} / {}",
            rewarded.status,
            rewarded.error_type,
            rewarded.text()
        );

        let completed = complete_rollout(&router, arn, trajectory_id, Some("failed"), "tok").await;
        assert_eq!(
            completed.status,
            200,
            "case {case:?}: expected CompleteRollout to answer the mark, got {} / {}",
            completed.status,
            completed.text()
        );

        // The seal landed on the trajectory the call named when that id was nobody's, and
        // the sampled trajectory — a different id, or the same id of another job, in every
        // row — is untouched by it.
        let store = engine.state::<ServiceState>();
        let guard = store.lock();
        let sealed = guard
            .trajectory(arn, trajectory_id)
            .and_then(|trajectory| trajectory.completion_status);
        let expected_seal = establishes.then_some(state::CompletionStatus::Failed);
        assert_eq!(
            sealed, expected_seal,
            "case {case:?}: expected the named pair to hold {expected_seal:?}, got {sealed:?}"
        );
        let sampled = guard
            .trajectory(&known, "traj-1")
            .unwrap_or_else(|| panic!("case {case:?}: expected the sampled trajectory in state"));
        assert_eq!(
            (sampled.turns.len(), sampled.status, sampled.completion_status),
            (1, state::TrajectoryStatus::InProgress, None),
            "case {case:?}: expected the sampled trajectory to be left in progress, got \
             {sampled:?}"
        );
    }
}

/// RULE: a request that violates a modelled constraint on `JobArn` or
/// `TrajectoryId`, carries no inference payload, or names a `Status` outside the
/// modelled `CompletionStatus` enum, is refused as invalid and writes nothing.
#[tokio::test]
async fn a_malformed_request_is_refused_as_invalid() {
    let valid = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "run-1");

    // Rows: each one breaks a DIFFERENT modelled constraint — the ARN pattern in
    // four places, both ends of the trajectory id's 1..256 length range, the
    // required payload, and the enum catalogue.
    let long_trajectory_id = "t".repeat(257);
    let long_arn = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", &"a".repeat(63));
    let sampling_rows: Vec<(&str, String, String, Vec<u8>)> = vec![
        (
            "JobArn is not an ARN",
            "not-an-arn".to_string(),
            "traj-1".to_string(),
            chat_payload("go"),
        ),
        (
            "JobArn names another service",
            "arn:aws:bedrock:us-east-1:123456789012:job/AgentRFT/run-1".to_string(),
            "traj-1".to_string(),
            chat_payload("go"),
        ),
        (
            "JobArn account is not 12 digits",
            "arn:aws:sagemaker:us-east-1:12345:job/AgentRFT/run-1".to_string(),
            "traj-1".to_string(),
            chat_payload("go"),
        ),
        (
            "JobArn has no job run segment",
            "arn:aws:sagemaker:us-east-1:123456789012:job/AgentRFT".to_string(),
            "traj-1".to_string(),
            chat_payload("go"),
        ),
        (
            "TrajectoryId one past the 256-character maximum",
            valid.clone(),
            long_trajectory_id.clone(),
            chat_payload("go"),
        ),
        (
            "TrajectoryId below the 1-character minimum",
            valid.clone(),
            String::new(),
            chat_payload("go"),
        ),
        (
            "no inference payload",
            valid.clone(),
            "traj-1".to_string(),
            Vec::new(),
        ),
    ];

    for (case, arn, trajectory_id, payload) in sampling_rows {
        for streamed in [false, true] {
            let (engine, router) = mounted_service();
            create_job(&engine, &valid);
            let reply = sample(&router, &arn, &trajectory_id, &payload, streamed).await;
            assert_eq!(
                reply.status,
                400,
                "case {case:?}/streamed={streamed}: expected 400, got {} / {}",
                reply.status,
                reply.text()
            );
            assert_eq!(
                reply.error_code(),
                "ValidationException",
                "case {case:?}/streamed={streamed}: expected ValidationException, got {:?}",
                reply.error_type
            );
            let store = engine.state::<ServiceState>();
            let held = store.lock().trajectories.len();
            assert_eq!(
                held, 0,
                "case {case:?}/streamed={streamed}: expected a refused request to write nothing, \
                 got {held} trajectory/ies"
            );
        }
    }

    // The ARN rows above are refused on the pattern; this one satisfies it at the
    // job-run segment's 63-character maximum and is accepted, which is what makes
    // the refusals above about the pattern and not about length.
    let (engine, router) = mounted_service();
    create_job(&engine, &long_arn);
    let accepted = sample(&router, &long_arn, "traj-1", &chat_payload("go"), false).await;
    assert_eq!(
        accepted.status,
        200,
        "case \"job run segment at its 63-character maximum\": expected 200, got {} / {}",
        accepted.status,
        accepted.text()
    );

    // A `Status` outside the modelled enum, on a trajectory that does exist.
    let (engine, router) = mounted_service();
    create_job(&engine, &valid);
    assert_eq!(
        sample(&router, &valid, "traj-1", &chat_payload("go"), false)
            .await
            .status,
        200,
        "case \"unknown Status\": expected the seeding Sample to answer 200"
    );
    let bad_status = complete_rollout(&router, &valid, "traj-1", Some("Ready"), "tok").await;
    assert_eq!(
        bad_status.status,
        400,
        "case \"unknown Status\": expected 400, got {} / {}",
        bad_status.status,
        bad_status.text()
    );
    assert_eq!(
        bad_status.error_code(),
        "ValidationException",
        "case \"unknown Status\": expected ValidationException, got {:?}",
        bad_status.error_type
    );
    let store = engine.state::<ServiceState>();
    let guard = store.lock();
    let sealed = guard
        .trajectory(&valid, "traj-1")
        .and_then(|trajectory| trajectory.completion_status);
    assert!(
        sealed.is_none(),
        "case \"unknown Status\": expected a refused CompleteRollout to seal nothing, got {sealed:?}"
    );
}

/// RULE: the emulator's per-trajectory turn bound is reported as the modelled
/// `ServiceQuotaExceededException`, and the turn is not captured.
#[tokio::test]
async fn the_turn_bound_is_reported_as_a_service_quota() {
    let arn = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "run-1");
    for streamed in [false, true] {
        let (engine, router) = mounted_service();
        create_job(&engine, &arn);

        // Seed a trajectory that already holds the bound, so the test does not
        // have to drive a thousand requests to reach it.
        {
            let store = engine.state::<ServiceState>();
            let mut guard = store.lock();
            let now = std::time::SystemTime::now();
            let mut trajectory = state::Trajectory::new(&arn, "traj-full", now);
            trajectory.turns = (0..state::MAX_TURNS_PER_TRAJECTORY)
                .map(|index| state::Turn {
                    request_body: b"{}".to_vec(),
                    request_content_type: Some("application/json".to_string()),
                    response_body: b"{}".to_vec(),
                    response_content_type: Some(state::JSON_CONTENT_TYPE.to_string()),
                    streamed: false,
                    index,
                    at: now,
                })
                .collect();
            guard
                .trajectories
                .insert(state::trajectory_key("traj-full"), trajectory);
        }

        let reply = sample(&router, &arn, "traj-full", &chat_payload("one more"), streamed).await;
        assert_eq!(
            reply.status,
            402,
            "case streamed={streamed}: expected 402 at the turn bound, got {} / {}",
            reply.status,
            reply.text()
        );
        assert_eq!(
            reply.error_code(),
            "ServiceQuotaExceededException",
            "case streamed={streamed}: expected ServiceQuotaExceededException, got {:?}",
            reply.error_type
        );
        let store = engine.state::<ServiceState>();
        let guard = store.lock();
        let turns = guard
            .trajectory(&arn, "traj-full")
            .map_or(0, |trajectory| trajectory.turns.len());
        assert_eq!(
            turns,
            state::MAX_TURNS_PER_TRAJECTORY,
            "case streamed={streamed}: expected the refused turn not to be captured, got {turns}"
        );
    }
}

// ---------------------------------------------------------------------------
// The store-bound admission rule, whichever call creates the trajectory
// ---------------------------------------------------------------------------

/// WHICH call creates the trajectory: the two sampling operations, whose first captured
/// turn establishes the record, and the `failed` mark, which establishes a record for a
/// rollout nothing ever sampled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Creator {
    Sample,
    StreamedSample,
    FailedMark,
}

/// Drive one call of `creator` for `trajectory_id`, over the wire.
async fn create_through(
    router: &MultiServiceRouter,
    creator: Creator,
    arn: &str,
    trajectory_id: &str,
) -> Reply {
    match creator {
        Creator::Sample => {
            sample(
                router,
                arn,
                trajectory_id,
                &chat_payload("a turn of a bounded store"),
                false,
            )
            .await
        }
        Creator::StreamedSample => {
            sample(
                router,
                arn,
                trajectory_id,
                &chat_payload("a streamed turn of a bounded store"),
                true,
            )
            .await
        }
        Creator::FailedMark => {
            complete_rollout(router, arn, trajectory_id, Some("failed"), "tok-bound").await
        }
    }
}

/// Seed `held` trajectories straight into the store, so a row about the store's ceiling
/// costs inserts rather than ten thousand requests.
fn seed_trajectories(engine: &engine::InMemoryEngine, arn: &str, held: usize) {
    let store = engine.state::<ServiceState>();
    let mut guard = store.lock();
    let now = std::time::SystemTime::now();
    for index in 0..held {
        let id = format!("seeded-{index}");
        guard.trajectories.insert(
            state::trajectory_key(&id),
            state::Trajectory::new(arn, &id, now),
        );
    }
}

/// RULE: a trajectory record is admitted by ONE store-bound rule whichever call creates
/// it — a pair the store already holds is served however full the store is, because
/// serving it adds no record, while a pair the store holds nothing under is created only
/// while the store holds fewer than the trajectories it keeps — so every creator of a
/// trajectory (a sampling call capturing a first turn, in either framing, and a `failed`
/// `CompleteRollout` sealing a rollout nothing sampled) admits the same calls and refuses
/// the rest with the one store-bound sentence, as the modelled
/// `ServiceQuotaExceededException`, with nothing written.
#[tokio::test]
async fn one_store_bound_admits_or_refuses_every_creator_of_a_trajectory_alike() {
    let arn = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "bounded-run");
    // Rows differ along WHICH creator the call is — the two copies the rule used to be
    // written in, the sampling one in both framings — and along how much capacity the
    // store has left: one record short of its ceiling, where the pair is created, and at
    // the ceiling, where it is refused. The pair the store already holds is asked in
    // every row, at a store that is full by then either way.
    for creator in [Creator::Sample, Creator::StreamedSample, Creator::FailedMark] {
        for (held, admitted) in [
            (state::MAX_TRAJECTORIES - 1, true),
            (state::MAX_TRAJECTORIES, false),
        ] {
            let case = format!("{creator:?} with {held} trajectories held");
            let (engine, router) = mounted_service();
            create_job(&engine, &arn);
            seed_trajectories(&engine, &arn, held);

            let reply = create_through(&router, creator, &arn, "fresh-pair").await;
            if admitted {
                assert_eq!(
                    reply.status, 200,
                    "case {case:?}: expected the creator to be served below the store bound, got \
                     {} {:?} / {}",
                    reply.status,
                    reply.error_type,
                    reply.text()
                );
            } else {
                let expected = state::TrajectoryBoundReached.message("fresh-pair");
                assert_eq!(
                    (reply.status, reply.error_code(), reply.message()),
                    (402, "ServiceQuotaExceededException".to_string(), expected.clone()),
                    "case {case:?}: expected 402 ServiceQuotaExceededException {expected:?} at the \
                     store bound, got {} {:?} / {}",
                    reply.status,
                    reply.error_type,
                    reply.text()
                );
            }

            // A pair the store already holds consumes no capacity, so the same creator is
            // served for it with the store full.
            let held_pair = create_through(&router, creator, &arn, "seeded-0").await;
            assert_eq!(
                held_pair.status, 200,
                "case {case:?}: expected a creator of a pair the store already holds to be served \
                 with the store full, got {} {:?} / {}",
                held_pair.status,
                held_pair.error_type,
                held_pair.text()
            );

            // What the NEXT caller reads: the admitted pair is a record, the refused one
            // is nothing, and neither call changed how many trajectories the store keeps
            // beyond the one it admitted.
            let store = engine.state::<ServiceState>();
            let guard = store.lock();
            assert_eq!(
                (
                    guard.trajectories.len(),
                    guard.trajectory(&arn, "fresh-pair").is_some(),
                    guard.trajectory(&arn, "seeded-0").is_some(),
                ),
                (state::MAX_TRAJECTORIES, admitted, true),
                "case {case:?}: expected {} trajectories with the fresh pair {}, got {} \
                 trajectories / fresh pair {:?}",
                state::MAX_TRAJECTORIES,
                if admitted { "created" } else { "absent" },
                guard.trajectories.len(),
                guard.trajectory(&arn, "fresh-pair"),
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The RETRY of a lifecycle call
// ---------------------------------------------------------------------------

/// The identifier the recorded lifecycle call of a row is made under, which a later call
/// of the same operation can repeat.
const RECORDED_TOKEN: &str = "tok-recorded";

/// An identifier no recorded call was made under, which is what makes a later call a NEW
/// one rather than one repeating an identifier already recorded.
const FRESH_TOKEN: &str = "tok-fresh";

/// What the stored trajectory holds, as the NEXT request would read it: its lifecycle
/// status, how many turns it captured, the terminal status it was sealed with, the scores
/// recorded for it, both recorded identifiers, and the instant it last changed — so a call
/// that wrote ANYTHING at all shows up here.
#[derive(Debug, Clone, PartialEq)]
struct Recorded {
    status: &'static str,
    turns: usize,
    completion_status: Option<&'static str>,
    rewards: Option<Vec<f64>>,
    sealing_token: Option<String>,
    reward_token: Option<String>,
    updated_at: std::time::SystemTime,
}

/// Read the stored trajectory the way the next request would.
fn recorded(engine: &engine::InMemoryEngine, arn: &str, trajectory_id: &str) -> Recorded {
    let store = engine.state::<ServiceState>();
    let guard = store.lock();
    let trajectory = guard
        .trajectory(arn, trajectory_id)
        .unwrap_or_else(|| panic!("expected the trajectory {trajectory_id:?} in state"));
    Recorded {
        status: trajectory.status.as_str(),
        turns: trajectory.turns.len(),
        completion_status: trajectory
            .completion_status
            .map(state::CompletionStatus::as_str),
        rewards: trajectory.rewards.clone(),
        sealing_token: trajectory.complete_rollout_token.clone(),
        reward_token: trajectory.update_reward_token.clone(),
        updated_at: trajectory.updated_at,
    }
}

/// How often a later call is driven, so what a row pins is the answer to the call rather
/// than the answer to the FIRST later call: a call the lifecycle refuses is refused
/// however often it
/// arrives, and writes nothing every time.
const LATER_ATTEMPTS: usize = 3;

/// The `Status` a `CompleteRollout` asks for when its body omits the member: "Defaults to
/// READY if not specified" (`smithy_query(query="operation",operation="CompleteRollout")`).
const DEFAULT_SEAL_STATUS: &str = "ready";

/// One row of the later-seal table: a trajectory sealed once, and ONE later
/// `CompleteRollout` driven against it.
struct LaterSeal {
    case: &'static str,
    trajectory_id: String,
    /// Turns captured before the seal — a seal claiming the rollout completed
    /// successfully is served only by a trajectory that exists, while the `failed` mark
    /// establishes one.
    turns: usize,
    /// The `Status` the recorded seal asked for, omitted from its body when `None`.
    sealed_with: Option<&'static str>,
    /// The `ClientToken` the recorded seal was made under, omitted when `None`.
    recorded_token: Option<&'static str>,
    /// The `Status` the later call asks for, omitted from its body when `None`.
    asks_for: Option<&'static str>,
    /// The `ClientToken` the later call carries, omitted when `None`.
    token: Option<&'static str>,
}

fn later_seal_rows() -> Vec<LaterSeal> {
    // The trajectory id at its modelled 256-character maximum (`@length` 1..256).
    let at_max_id = "s".repeat(256);
    vec![
        LaterSeal {
            case: "a failed mark retried under its own identifier",
            trajectory_id: "traj-failed".to_string(),
            turns: 0,
            sealed_with: Some("failed"),
            recorded_token: Some(RECORDED_TOKEN),
            asks_for: Some("failed"),
            token: Some(RECORDED_TOKEN),
        },
        LaterSeal {
            case: "a ready seal retried under its own identifier",
            trajectory_id: at_max_id,
            turns: 2,
            sealed_with: Some("ready"),
            recorded_token: Some(RECORDED_TOKEN),
            asks_for: Some("ready"),
            token: Some(RECORDED_TOKEN),
        },
        LaterSeal {
            case: "a retry that omits the Status the recorded seal spelled",
            trajectory_id: "t".to_string(),
            turns: 1,
            sealed_with: Some("ready"),
            recorded_token: Some(RECORDED_TOKEN),
            asks_for: None,
            token: Some(RECORDED_TOKEN),
        },
        LaterSeal {
            case: "a retry that spells the Status the recorded seal omitted",
            trajectory_id: "traj-default".to_string(),
            turns: 3,
            sealed_with: None,
            recorded_token: Some(RECORDED_TOKEN),
            asks_for: Some("ready"),
            token: Some(RECORDED_TOKEN),
        },
        LaterSeal {
            case: "a retry of a mark that established the trajectory, Status omitted twice",
            trajectory_id: "traj-both-default".to_string(),
            turns: 1,
            sealed_with: None,
            recorded_token: Some(RECORDED_TOKEN),
            asks_for: None,
            token: Some(RECORDED_TOKEN),
        },
        LaterSeal {
            case: "a seal under a fresh identifier",
            trajectory_id: "traj-fresh".to_string(),
            turns: 1,
            sealed_with: Some("ready"),
            recorded_token: Some(RECORDED_TOKEN),
            asks_for: Some("ready"),
            token: Some(FRESH_TOKEN),
        },
        LaterSeal {
            case: "a seal whose identifier differs only in case",
            trajectory_id: "traj-case".to_string(),
            turns: 1,
            sealed_with: Some("ready"),
            recorded_token: Some("tok-recorded"),
            asks_for: Some("ready"),
            token: Some("TOK-RECORDED"),
        },
        LaterSeal {
            case: "a seal carrying no identifier at all",
            trajectory_id: "traj-tokenless".to_string(),
            turns: 1,
            sealed_with: Some("failed"),
            recorded_token: Some(RECORDED_TOKEN),
            asks_for: Some("failed"),
            token: None,
        },
        LaterSeal {
            case: "a repeat of a seal that carried no identifier either",
            trajectory_id: "traj-neither".to_string(),
            turns: 1,
            sealed_with: Some("failed"),
            recorded_token: None,
            asks_for: Some("failed"),
            token: None,
        },
        LaterSeal {
            case: "an identifier presented where the recorded seal carried none",
            trajectory_id: "traj-elsewhere".to_string(),
            turns: 1,
            sealed_with: Some("ready"),
            recorded_token: None,
            asks_for: Some("ready"),
            token: Some(RECORDED_TOKEN),
        },
        LaterSeal {
            case: "the recorded identifier asking for the other terminal status",
            trajectory_id: "traj-other".to_string(),
            turns: 2,
            sealed_with: Some("ready"),
            recorded_token: Some(RECORDED_TOKEN),
            asks_for: Some("failed"),
            token: Some(RECORDED_TOKEN),
        },
        LaterSeal {
            case: "the recorded identifier asking to revive a platform-failed rollout",
            trajectory_id: "traj-revive".to_string(),
            turns: 1,
            sealed_with: Some("failed"),
            recorded_token: Some(RECORDED_TOKEN),
            asks_for: Some("ready"),
            token: Some(RECORDED_TOKEN),
        },
    ]
}

/// RULE: sealing a rollout is ONE transition of the stored trajectory and the lifecycle
/// runs forwards once, so EVERY later seal of a sealed trajectory is refused `400
/// ValidationException` with the sentence the lifecycle words such a refusal with, and
/// writes nothing — the seal asking for the terminal status the trajectory is already
/// sealed with as much as the one asking for the OTHER terminal status.
/// `CompleteRollout` binds an `@idempotencyToken` `ClientToken` — "a unique,
/// case-sensitive identifier that you provide to ensure the idempotency of the request" —
/// and that identifies the CALL that took the transition rather than an outcome a later
/// mark may re-assert, so a repeat under the identifier the seal was made under, under a
/// fresh one, under one differing only in case, or under none at all is one and the same
/// refusal: the trajectory has no transition left to take.
///
/// Rows span what the rule generalises over: the terminal status sealed with (both modelled
/// values and the omitted form), whether the rollout was sampled and how many turns it
/// captured, the trajectory id's length (both modelled bounds), whether each call carries an
/// identifier at all, and how the later call's identifier and `Status` relate to the
/// recorded ones — equal, equal but for case, fresh, absent, recorded nowhere, or asking for
/// the other terminal status.
#[tokio::test]
async fn every_later_seal_of_a_sealed_trajectory_is_refused() {
    for row in later_seal_rows() {
        let case = row.case;
        let (engine, router) = mounted_service();
        let arn = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "retry-run");
        create_job(&engine, &arn);
        for turn in 0..row.turns {
            assert_eq!(
                sample(&router, &arn, &row.trajectory_id, &chat_payload("go"), false)
                    .await
                    .status,
                200,
                "case {case:?}: expected the seeding Sample {turn} to answer 200"
            );
        }

        let sealed = complete_rollout_with(
            &router,
            &arn,
            &row.trajectory_id,
            row.sealed_with,
            row.recorded_token,
        )
        .await;
        assert_eq!(
            (sealed.status, sealed.error_code().as_str()),
            (200, ""),
            "case {case:?}: expected the recorded seal to answer 200, got {} {:?} / {}",
            sealed.status,
            sealed.error_type,
            sealed.text()
        );
        let before = recorded(&engine, &arn, &row.trajectory_id);

        for attempt in 1..=LATER_ATTEMPTS {
            let reply =
                complete_rollout_with(&router, &arn, &row.trajectory_id, row.asks_for, row.token)
                    .await;
            // The transition the later call asks for, and the status it finds: `Status` is
            // optional and asks for `ready` when it is omitted, on the recorded seal as on
            // this one.
            let target = row.asks_for.unwrap_or(DEFAULT_SEAL_STATUS);
            let current = row.sealed_with.unwrap_or(DEFAULT_SEAL_STATUS);
            let expected = (
                400,
                "ValidationException",
                seal_refusal_sentence(&row.trajectory_id, target, current),
            );
            assert_eq!(
                (
                    reply.status,
                    reply.error_code().as_str(),
                    reply.message().as_str()
                ),
                (expected.0, expected.1, expected.2.as_str()),
                "case {case:?} (attempt {attempt}): expected {} {:?} {:?}, got {} {:?} / {}",
                expected.0,
                expected.1,
                expected.2,
                reply.status,
                reply.error_type,
                reply.text()
            );

            // The refusal wrote nothing: the trajectory the next caller reads is the one
            // the recorded seal left.
            let after = recorded(&engine, &arn, &row.trajectory_id);
            assert_eq!(
                after, before,
                "case {case:?} (attempt {attempt}): expected the store to still hold \
                 {before:?}, got {after:?}"
            );
        }
    }
}

/// The identifier the reward submission of a scored row is made under.
///
/// Each rollout-lifecycle operation binds its OWN `@idempotencyToken`, so a trajectory
/// that has taken both transitions carries two recorded identifiers and a later seal can
/// quote either one of them.
const REWARD_TOKEN: &str = "tok-rewarded";

/// One row of the scored-trajectory table: a trajectory sealed `ready` and then scored,
/// and ONE later `CompleteRollout` driven against the status that left it in.
struct SealAfterReward {
    case: &'static str,
    trajectory_id: String,
    /// The scores the reward submission carries — one per captured turn, which is how many
    /// turns the row samples.
    rewards: Vec<f64>,
    /// The `Status` the later seal asks for, omitted from its body when `None`.
    asks_for: Option<&'static str>,
    /// The `ClientToken` the later seal carries, omitted when `None`.
    token: Option<&'static str>,
}

fn seal_after_reward_rows() -> Vec<SealAfterReward> {
    // The trajectory id at its modelled 256-character maximum (`@length` 1..256).
    let at_max_id = "w".repeat(256);
    vec![
        SealAfterReward {
            case: "the sealing identifier asking for the status it sealed with",
            // The trajectory id at its modelled 1-character minimum (`@length` 1..256).
            trajectory_id: "t".to_string(),
            rewards: vec![0.5],
            asks_for: Some("ready"),
            token: Some(RECORDED_TOKEN),
            // The RETRY of the seal this trajectory holds, which the reward submission that
            // followed it did not undo: it asks for the seal that is already recorded, under
            // the identifier it is recorded with.
        },
        SealAfterReward {
            case: "the rewarding identifier asking for the other terminal status",
            trajectory_id: "traj-rewarded".to_string(),
            rewards: vec![1.0, -2.5],
            asks_for: Some("failed"),
            token: Some(REWARD_TOKEN),
        },
        SealAfterReward {
            case: "a seal omitting the Status under a fresh identifier",
            trajectory_id: at_max_id,
            rewards: vec![0.0, 0.25, 3.0],
            asks_for: None,
            token: Some(FRESH_TOKEN),
            // An omitted `Status` asks for `ready`, which is the seal this trajectory
            // carries: the scoring that followed did not undo it, so the mark still asks
            // for nothing the trajectory does not hold.
        },
        SealAfterReward {
            case: "a seal carrying no identifier at all",
            trajectory_id: "traj-scored".to_string(),
            rewards: vec![7.5],
            asks_for: Some("failed"),
            token: None,
        },
    ]
}

/// RULE: the one lifecycle predicate admits a seal out of the in-progress status alone, so
/// a trajectory that has moved ON from a seal — one whose scores `UpdateReward` has
/// recorded — admits no `CompleteRollout` at all: every such call is
/// refused
/// `400 ValidationException`, naming the error shape in `x-amzn-errortype` and carrying the
/// sentence the lifecycle words such a refusal with, and it writes nothing — the mark asking
/// for the terminal status the trajectory was sealed with as much as the one asking for the
/// OTHER, whatever identifier either carries.
///
/// This is the fourth stored status the rule ranges over; the terminal statuses a seal
/// itself leaves are spanned by
/// `every_later_seal_of_a_sealed_trajectory_is_refused`. Rows differ along
/// the trajectory id's length (both modelled bounds), how many turns were captured and
/// scored, the `Status` the later seal asks for (both modelled values and the omitted
/// form), and which identifier it carries — the one the seal was made under, the one the
/// reward was made under, one no call of this trajectory used, and none at all.
#[tokio::test]
async fn a_scored_trajectory_admits_no_seal_at_all() {
    for row in seal_after_reward_rows() {
        let case = row.case;
        let (engine, router) = mounted_service();
        let arn = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "scored-run");
        create_job(&engine, &arn);
        for turn in 0..row.rewards.len() {
            assert_eq!(
                sample(&router, &arn, &row.trajectory_id, &chat_payload("go"), false)
                    .await
                    .status,
                200,
                "case {case:?}: expected the seeding Sample {turn} to answer 200"
            );
        }

        let sealed = complete_rollout(
            &router,
            &arn,
            &row.trajectory_id,
            Some("ready"),
            RECORDED_TOKEN,
        )
        .await;
        assert_eq!(
            (sealed.status, sealed.error_code().as_str()),
            (200, ""),
            "case {case:?}: expected the seal to answer 200, got {} {:?} / {}",
            sealed.status,
            sealed.error_type,
            sealed.text()
        );
        let scored = update_reward(
            &router,
            &arn,
            &row.trajectory_id,
            &row.rewards,
            REWARD_TOKEN,
        )
        .await;
        assert_eq!(
            (scored.status, scored.error_code().as_str()),
            (200, ""),
            "case {case:?}: expected the reward submission to answer 200, got {} {:?} / {}",
            scored.status,
            scored.error_type,
            scored.text()
        );

        let before = recorded(&engine, &arn, &row.trajectory_id);
        assert_eq!(
            before.status, "reward_received",
            "case {case:?}: expected the scored trajectory to hold the reward-received \
             status, got {before:?}"
        );

        for attempt in 1..=LATER_ATTEMPTS {
            let reply =
                complete_rollout_with(&router, &arn, &row.trajectory_id, row.asks_for, row.token)
                    .await;
            let expected = (
                400,
                "ValidationException",
                // The scored trajectory holds the reward-received status, and an omitted
                // `Status` asks for `ready`.
                seal_refusal_sentence(
                    &row.trajectory_id,
                    row.asks_for.unwrap_or(DEFAULT_SEAL_STATUS),
                    "reward_received",
                ),
            );
            assert_eq!(
                (
                    reply.status,
                    reply.error_code().as_str(),
                    reply.message().as_str()
                ),
                (expected.0, expected.1, expected.2.as_str()),
                "case {case:?} (attempt {attempt}): expected {} {:?} {:?}, got {} {:?} / {}",
                expected.0,
                expected.1,
                expected.2,
                reply.status,
                reply.error_type,
                reply.text()
            );

            // Neither answer wrote anything: the trajectory the next caller reads is the
            // one the reward submission left.
            let after = recorded(&engine, &arn, &row.trajectory_id);
            assert_eq!(
                after, before,
                "case {case:?} (attempt {attempt}): expected the store to still hold \
                 {before:?}, got {after:?}"
            );
        }
    }
}

/// What a later `UpdateReward` of a row is owed.
#[derive(Debug, Clone, Copy)]
enum LaterAnswer {
    /// The RETRY of the call the trajectory's transition is recorded under: answered with
    /// the `200` that call was answered, writing nothing.
    Replayed,
    /// A later call the lifecycle does not admit: refused `400 ValidationException` with the
    /// sentence worded from the `(target, current)` statuses it carries.
    Refused(&'static str, &'static str),
}

/// One row of the repeated-reward table: a trajectory sealed `ready` and scored once, and
/// ONE later `UpdateReward` driven against it.
struct RewardRetry {
    case: &'static str,
    trajectory_id: String,
    /// The scores the recorded submission carried — one per captured turn, which is how
    /// many turns the row samples.
    recorded_rewards: Vec<f64>,
    /// The `ClientToken` the recorded submission was made under, omitted when `None`.
    recorded_token: Option<&'static str>,
    /// The scores the later submission carries.
    submits: Vec<f64>,
    /// The `ClientToken` the later submission carries, omitted when `None`.
    token: Option<&'static str>,
    /// What that later submission is owed.
    answer: LaterAnswer,
}

fn reward_retry_rows() -> Vec<RewardRetry> {
    // The trajectory id at its modelled 256-character maximum (`@length` 1..256).
    let at_max_id = "r".repeat(256);
    vec![
        RewardRetry {
            case: "one score retried under its own identifier",
            trajectory_id: "t".to_string(),
            recorded_rewards: vec![0.5],
            recorded_token: Some(RECORDED_TOKEN),
            submits: vec![0.5],
            token: Some(RECORDED_TOKEN),
            answer: LaterAnswer::Replayed,
        },
        RewardRetry {
            case: "three scores, a zero and a negative among them, retried",
            trajectory_id: at_max_id,
            recorded_rewards: vec![0.0, -1.5, 2.25],
            recorded_token: Some(RECORDED_TOKEN),
            submits: vec![0.0, -1.5, 2.25],
            token: Some(RECORDED_TOKEN),
            answer: LaterAnswer::Replayed,
        },
        RewardRetry {
            case: "five whole-numbered scores retried",
            trajectory_id: "traj-whole".to_string(),
            recorded_rewards: vec![1.0, 2.0, 3.0, 4.0, 5.0],
            recorded_token: Some(RECORDED_TOKEN),
            submits: vec![1.0, 2.0, 3.0, 4.0, 5.0],
            token: Some(RECORDED_TOKEN),
            answer: LaterAnswer::Replayed,
        },
        RewardRetry {
            case: "the same scores under a fresh identifier",
            trajectory_id: "traj-fresh".to_string(),
            recorded_rewards: vec![0.1, -0.2, 7.5],
            recorded_token: Some(RECORDED_TOKEN),
            submits: vec![0.1, -0.2, 7.5],
            token: Some(FRESH_TOKEN),
            answer: LaterAnswer::Refused("reward_received", "reward_received"),
        },
        RewardRetry {
            case: "the same scores under an identifier differing only in case",
            trajectory_id: "traj-case".to_string(),
            recorded_rewards: vec![0.25, 0.75],
            recorded_token: Some("tok-recorded"),
            submits: vec![0.25, 0.75],
            token: Some("TOK-RECORDED"),
            answer: LaterAnswer::Refused("reward_received", "reward_received"),
        },
        RewardRetry {
            case: "the same scores carrying no identifier at all",
            trajectory_id: "traj-tokenless".to_string(),
            recorded_rewards: vec![3.5],
            recorded_token: Some(RECORDED_TOKEN),
            submits: vec![3.5],
            token: None,
            answer: LaterAnswer::Refused("reward_received", "reward_received"),
        },
        RewardRetry {
            case: "a repeat of a submission that carried no identifier either",
            trajectory_id: "traj-neither".to_string(),
            recorded_rewards: vec![3.5],
            recorded_token: None,
            submits: vec![3.5],
            token: None,
            answer: LaterAnswer::Refused("reward_received", "reward_received"),
        },
        RewardRetry {
            case: "the recorded identifier with the scores in another order",
            trajectory_id: "traj-order".to_string(),
            recorded_rewards: vec![0.1, -0.2, 7.5],
            recorded_token: Some(RECORDED_TOKEN),
            submits: vec![7.5, 0.1, -0.2],
            token: Some(RECORDED_TOKEN),
            answer: LaterAnswer::Refused("reward_received", "reward_received"),
        },
        RewardRetry {
            case: "the recorded identifier with one score changed",
            trajectory_id: "traj-changed".to_string(),
            recorded_rewards: vec![1.0, 1.0],
            recorded_token: Some(RECORDED_TOKEN),
            submits: vec![1.0, 2.0],
            token: Some(RECORDED_TOKEN),
            answer: LaterAnswer::Refused("reward_received", "reward_received"),
        },
        RewardRetry {
            case: "the recorded identifier with fewer scores than it recorded",
            trajectory_id: "traj-shorter".to_string(),
            recorded_rewards: vec![0.1, -0.2, 7.5],
            recorded_token: Some(RECORDED_TOKEN),
            submits: vec![0.1, -0.2],
            token: Some(RECORDED_TOKEN),
            answer: LaterAnswer::Refused("reward_received", "reward_received"),
        },
    ]
}

/// RULE: recording the scores is ONE transition of the stored trajectory — "transitions it
/// to reward-received status" — so EVERY later submission against a trajectory that has
/// taken it is refused `400 ValidationException` with the sentence the lifecycle words such
/// a refusal with, and writes nothing — unless it is the RETRY of the submission the
/// trajectory holds. `UpdateReward` is `@idempotent` and binds a `@idempotencyToken`
/// `ClientToken`, "a unique, case-sensitive identifier that you provide to ensure the
/// idempotency of the request", which is recorded with the scores it was submitted under: a
/// submission carrying that same identifier and repeating exactly those scores asks for the
/// state the trajectory is already in, so it is answered with the `200` that submission was
/// answered and writes nothing either. A submission under another identifier, under none, or
/// carrying other scores is a request to take a transition already taken and is refused.
///
/// Rows span what the rule generalises over: how many scores the submission carries and
/// their values (whole, fractional, zero, negative), the trajectory id's length (both
/// modelled bounds), whether each call carries an identifier at all, and how the later
/// submission's identifier and scores relate to the recorded ones — equal, equal but for
/// case, fresh, absent, reordered, changed, or fewer.
#[tokio::test]
async fn a_later_reward_submission_is_served_only_as_the_retry_of_the_recorded_one() {
    for row in reward_retry_rows() {
        let case = row.case;
        let (engine, router) = mounted_service();
        let arn = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "retry-run");
        create_job(&engine, &arn);

        // One captured turn per recorded score, so the recorded submission carries one
        // reward value per turn in the trajectory, and a seal that makes it eligible.
        for turn in 0..row.recorded_rewards.len() {
            assert_eq!(
                sample(&router, &arn, &row.trajectory_id, &chat_payload("go"), false)
                    .await
                    .status,
                200,
                "case {case:?}: expected the seeding Sample {turn} to answer 200"
            );
        }
        assert_eq!(
            complete_rollout(&router, &arn, &row.trajectory_id, Some("ready"), "tok-seal")
                .await
                .status,
            200,
            "case {case:?}: expected the seeding CompleteRollout to answer 200"
        );
        let scored = update_reward_with(
            &router,
            &arn,
            &row.trajectory_id,
            &row.recorded_rewards,
            row.recorded_token,
        )
        .await;
        assert_eq!(
            (scored.status, scored.error_code().as_str()),
            (200, ""),
            "case {case:?}: expected the recorded submission to answer 200, got {} {:?} / {}",
            scored.status,
            scored.error_type,
            scored.text()
        );
        let before = recorded(&engine, &arn, &row.trajectory_id);

        for attempt in 1..=LATER_ATTEMPTS {
            let reply = update_reward_with(
                &router,
                &arn,
                &row.trajectory_id,
                &row.submits,
                row.token,
            )
            .await;
            let expected = match row.answer {
                LaterAnswer::Replayed => (200, "", String::new()),
                LaterAnswer::Refused(target, current) => (
                    400,
                    "ValidationException",
                    transition_sentence(&row.trajectory_id, target, current),
                ),
            };
            assert_eq!(
                (
                    reply.status,
                    reply.error_code().as_str(),
                    reply.message().as_str()
                ),
                (expected.0, expected.1, expected.2.as_str()),
                "case {case:?} (attempt {attempt}): expected {} {:?} {:?}, got {} {:?} / {}",
                expected.0,
                expected.1,
                expected.2,
                reply.status,
                reply.error_type,
                reply.text()
            );

            // Neither answer wrote anything: the scores the next caller reads are the
            // recorded ones.
            let after = recorded(&engine, &arn, &row.trajectory_id);
            assert_eq!(
                after, before,
                "case {case:?} (attempt {attempt}): expected the store to still hold \
                 {before:?}, got {after:?}"
            );
        }
    }
}

/// One rollout of a store that holds several, every one of them sealed under the SAME
/// identifier.
struct SharedTokenRollout {
    case: &'static str,
    /// The ARN every call naming this rollout carries.
    arn: String,
    trajectory_id: &'static str,

    /// Turns captured before the seal — a seal claiming the rollout completed
    /// successfully is served only by a trajectory that exists, while the `failed` mark
    /// establishes one.
    turns: usize,
    /// The `Status` each seal of it spells, omitted from the body when `None`.
    asks_for: Option<&'static str>,
    /// The terminal status that seal establishes, which an omitted `Status` asks for too.
    sealed_with: &'static str,
}

/// The rollouts of one store, differing along WHICH record of it a call is served by: a
/// sibling trajectory of one job, a trajectory of another job of the same category, one of
/// another job category, and one of a job addressed through
/// another account — sealed with either modelled `CompletionStatus` and with the omitted
/// form the model leaves optional, over rollouts that captured no turn and rollouts that
/// captured several. Each id is established by one job, which owns it account-wide, so no
/// two rows share one.
fn shared_token_rollouts() -> Vec<SharedTokenRollout> {
    vec![
        SharedTokenRollout {
            case: "a sampled rollout sealed ready",
            arn: job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "scope-run"),
            trajectory_id: "traj-a",
            turns: 2,
            asks_for: Some("ready"),
            sealed_with: "ready",
        },
        SharedTokenRollout {
            case: "a sibling trajectory of the same job, marked failed with no turn",
            arn: job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "scope-run"),
            trajectory_id: "traj-b",
            turns: 0,
            asks_for: Some("failed"),
            sealed_with: "failed",
        },
        SharedTokenRollout {
            case: "a trajectory of another job of the category, Status omitted",
            arn: job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "scope-other"),
            trajectory_id: "traj-c",
            turns: 1,
            asks_for: None,
            sealed_with: "ready",
        },
        SharedTokenRollout {
            case: "a trajectory of the evaluation category",
            arn: job_arn(
                "aws",
                "us-east-1",
                "210987654321",
                "AgentRFTEvaluation",
                "scope-eval",
            ),
            trajectory_id: "traj-d",
            turns: 3,
            asks_for: Some("ready"),
            sealed_with: "ready",
        },
        SharedTokenRollout {
            case: "a trajectory of a job addressed through another account",
            arn: job_arn("aws", "us-east-1", "999999999999", "AgentRFT", "scope-far"),
            trajectory_id: "traj-e",
            turns: 0,
            asks_for: Some("failed"),
            sealed_with: "failed",
        },
    ]
}

/// What the store holds under every rollout of [`shared_token_rollouts`].
fn shared_token_store(
    engine: &engine::InMemoryEngine,
    rows: &[SharedTokenRollout],
) -> Vec<Recorded> {
    rows.iter()
        .map(|row| recorded(engine, &row.arn, row.trajectory_id))
        .collect()
}

/// RULE: a seal is served by the status of the trajectory the call names and by nothing
/// another trajectory holds, so one identifier used across a store's rollouts seals each of
/// them on its own record — each being a trajectory no seal of which the store holds — and a
/// later seal of any of them is then answered from that trajectory's own record: a mark of
/// the outcome it already holds is answered with that seal's success whatever identifier it
/// carries, and one asking for the other terminal status is refused by its status. Neither
/// writes anything,
/// to the trajectory it names or to any other holding that same identifier.
///
/// Rows span WHICH record of one store a call is served by (a sibling
/// trajectory of one job, a trajectory of another job, of another job category, of another
/// account's ARN), the terminal status sealed with (both modelled values and the
/// omitted form) and how many turns the rollout captured.
#[tokio::test]
async fn one_identifier_seals_each_rollout_on_its_own_record() {
    let rows = shared_token_rollouts();
    let (engine, router) = mounted_service();
    for row in &rows {
        create_job(&engine, &row.arn);
    }

    // Every rollout is sealed under the SAME identifier: each is a trajectory the store
    // holds no seal of, so each seal is served by that trajectory's own in-progress status
    // (or establishes the record, for the `failed` mark) and is recorded on it.
    for row in &rows {
        let case = row.case;
        for turn in 0..row.turns {
            assert_eq!(
                sample(&router, &row.arn, row.trajectory_id, &chat_payload("go"), false)
                    .await
                    .status,
                200,
                "case {case:?}: expected the seeding Sample {turn} to answer 200"
            );
        }
        let reply = complete_rollout_with(
            &router,
            &row.arn,
            row.trajectory_id,
            row.asks_for,
            Some(RECORDED_TOKEN),
        )
        .await;
        assert_eq!(
            (reply.status, reply.error_code().as_str()),
            (200, ""),
            "case {case:?}: expected the seal to answer 200, got {} {:?} / {}",
            reply.status,
            reply.error_type,
            reply.text()
        );
        let stored = recorded(&engine, &row.arn, row.trajectory_id);
        assert_eq!(
            (
                stored.status,
                stored.completion_status,
                stored.sealing_token.as_deref(),
                stored.turns
            ),
            (
                row.sealed_with,
                Some(row.sealed_with),
                Some(RECORDED_TOKEN),
                row.turns
            ),
            "case {case:?}: expected a trajectory sealed {:?} under the submitted identifier, got \
             {stored:?}",
            row.sealed_with
        );
    }

    let before = shared_token_store(&engine, &rows);

    // No later seal of any rollout writes anything — not to the trajectory it names, and
    // not to any of the others holding that same identifier. The rows differ in what the
    // later call asks for and under which identifier: the outcome that rollout already
    // holds, under the identifier it was sealed under and under one no seal of it was made
    // under, and the OTHER terminal status — each of them asking a sealed trajectory to
    // take a transition it cannot, so each is refused by its status.
    for row in &rows {
        let case = row.case;
        let other = if row.sealed_with == "ready" {
            "failed"
        } else {
            "ready"
        };
        for (asks_for, token) in [
            (row.asks_for, RECORDED_TOKEN),
            (row.asks_for, FRESH_TOKEN),
            (Some(other), FRESH_TOKEN),
        ] {
            let target = asks_for.unwrap_or(DEFAULT_SEAL_STATUS);
            let expected = (
                400,
                "ValidationException",
                seal_refusal_sentence(row.trajectory_id, target, row.sealed_with),
            );
            for attempt in 1..=LATER_ATTEMPTS {
                let reply = complete_rollout_with(
                    &router,
                    &row.arn,
                    row.trajectory_id,
                    asks_for,
                    Some(token),
                )
                .await;
                assert_eq!(
                    (
                        reply.status,
                        reply.error_code().as_str(),
                        reply.message().as_str()
                    ),
                    (expected.0, expected.1, expected.2.as_str()),
                    "case {case:?} (asking {asks_for:?} under {token:?}, attempt {attempt}): \
                     expected {} {:?} {:?}, got {} {:?} / {}",
                    expected.0,
                    expected.1,
                    expected.2,
                    reply.status,
                    reply.error_type,
                    reply.text()
                );
                let after = shared_token_store(&engine, &rows);
                assert_eq!(
                    after, before,
                    "case {case:?} (asking {asks_for:?} under {token:?}, attempt {attempt}): \
                     expected the later seal to have written nothing, got {after:?}"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Which class refuses a rollout-lifecycle call
// ---------------------------------------------------------------------------

/// How far a rollout got before the call under test reaches it, which is what decides the
/// status that call meets.
#[derive(Debug, Clone, Copy)]
enum Reached {
    /// Sampled, never sealed: `in_progress`.
    InProgress,
    /// Sampled and sealed with the terminal status this carries.
    Sealed(&'static str),
    /// Sampled, sealed `ready`, and scored: `reward_received`.
    Rewarded,
}

impl Reached {
    /// The status the stored trajectory holds once this much has happened.
    const fn status(self) -> &'static str {
        match self {
            Self::InProgress => "in_progress",
            Self::Sealed(status) => status,
            Self::Rewarded => "reward_received",
        }
    }
}

/// One rollout-lifecycle call: a seal asking for the `Status` it carries (omitted when
/// `None`, which the model leaves optional), or a reward submission.
#[derive(Debug, Clone, Copy)]
enum Lifecycle {
    Seal(Option<&'static str>),
    Reward,
}

impl Lifecycle {
    /// The status this call would move the trajectory to. An omitted `Status` asks for
    /// `ready`, the status the seal's own documentation describes.
    fn target(self) -> &'static str {
        match self {
            Self::Seal(None | Some("ready")) => "ready",
            Self::Seal(_) => "failed",
            Self::Reward => "reward_received",
        }
    }
}

/// The `ClientToken` the seeding seal of [`rollout_at`] is made under, which a later
/// `CompleteRollout` of the same trajectory can repeat.
const SEEDING_SEAL_TOKEN: &str = "tok-seed";

/// The `ClientToken` the seeding reward submission of [`rollout_at`] is made under, which a
/// later `UpdateReward` of the same trajectory can repeat.
const SEEDING_REWARD_TOKEN: &str = "tok-seed-reward";

/// Drive one rollout to `reached` on a fresh engine, asserting every seeding call was
/// served, and answer the engine and the router it is held in.
///
/// One captured turn and one score, so neither the seal claiming the rollout completed
/// successfully nor the reward submission is refused for a rule of its own.
async fn rollout_at(
    case: &str,
    arn: &str,
    trajectory_id: &str,
    reached: Reached,
) -> (Arc<engine::InMemoryEngine>, MultiServiceRouter) {
    let (engine, router) = mounted_service();
    create_job(&engine, arn);
    assert_eq!(
        sample(&router, arn, trajectory_id, &chat_payload("go"), false)
            .await
            .status,
        200,
        "case {case:?}: expected the seeding turn to answer 200"
    );
    // The seal the row needs before the call under test: none while the rollout is still
    // in progress, the row's own terminal status where it is sealed, and the `ready` seal
    // that makes a rollout eligible for the scoring that follows it.
    let seal_with = match reached {
        Reached::InProgress => None,
        Reached::Sealed(status) => Some(status),
        Reached::Rewarded => Some("ready"),
    };
    if let Some(status) = seal_with {
        let sealed =
            complete_rollout(&router, arn, trajectory_id, Some(status), SEEDING_SEAL_TOKEN).await;
        assert_eq!(
            sealed.status,
            200,
            "case {case:?}: expected the seeding seal to answer 200, got {} / {}",
            sealed.status,
            sealed.text()
        );
    }
    if matches!(reached, Reached::Rewarded) {
        let scored =
            update_reward(&router, arn, trajectory_id, &[0.5], SEEDING_REWARD_TOKEN).await;
        assert_eq!(
            scored.status,
            200,
            "case {case:?}: expected the seeding reward submission to answer 200, got {} / {}",
            scored.status,
            scored.text()
        );
    }
    (engine, router)
}

/// RULE: a rollout-lifecycle call the model admits but the trajectory's current status does
/// not is refused the modelled `400 ValidationException` — the class the recorded behavior
/// answers a transition the lifecycle does not admit with — carrying the sentence the
/// lifecycle words such a refusal with, and it writes nothing. A caller is told WHICH
/// transition was refused and the status the trajectory is actually in. The calls that
/// escape the refusal are the ones asking for nothing the trajectory does not already hold:
/// a seal naming the terminal status it is already sealed with, whatever identifier that
/// seal carries, and a reward submission carrying the identifier the recorded submission was
/// made under with the scores it recorded. Each is answered that recorded call's own `200`,
/// writing nothing.
///
/// The grid spans what the rule generalises over: every status a stored trajectory can hold
/// (in progress, sealed with either value of the modelled `CompletionStatus` enum, and
/// reward-received) against every rollout-lifecycle call (a seal asking for either modelled
/// status or carrying none at all, and a reward submission), each driven twice — under an
/// identifier no transition of the trajectory was taken under, and under the identifier the
/// seeding call of that same operation was made under. The two transitions the
/// lifecycle admits answer 200; so do the calls asking for what the trajectory holds, and
/// they write nothing; every other cell is the refusal, and writes nothing.
#[tokio::test]
async fn a_refused_lifecycle_transition_is_answered_as_a_validation_error() {
    let arn = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "class-run");
    let trajectory_id = "traj-class";

    for reached in [
        Reached::InProgress,
        Reached::Sealed("ready"),
        Reached::Sealed("failed"),
        Reached::Rewarded,
    ] {
        for call in [
            Lifecycle::Seal(Some("ready")),
            Lifecycle::Seal(Some("failed")),
            Lifecycle::Seal(None),
            Lifecycle::Reward,
        ] {
            // The identifier the call under test carries: one nothing was taken under, and
            // the one the seeding call of its OWN operation was made under, which is the
            // identifier a duplicate submit or a replayed queue entry repeats.
            let seeding_token = match call {
                Lifecycle::Seal(_) => SEEDING_SEAL_TOKEN,
                Lifecycle::Reward => SEEDING_REWARD_TOKEN,
            };
            for (token_case, token) in [
                ("an identifier no transition was taken under", "tok-later"),
                ("the identifier the seeding call was made under", seeding_token),
            ] {
                let current = reached.status();
                let target = call.target();
                let case = format!("{current} + {call:?} under {token_case}");
                let (engine, router) = rollout_at(&case, &arn, trajectory_id, reached).await;
                let before = recorded(&engine, &arn, trajectory_id);

                let reply = match call {
                    Lifecycle::Seal(status) => {
                        complete_rollout_with(&router, &arn, trajectory_id, status, Some(token))
                            .await
                    }
                    Lifecycle::Reward => {
                        update_reward(&router, &arn, trajectory_id, &[0.5], token).await
                    }
                };

                // The lifecycle runs forwards once: a seal is admitted out of the
                // in-progress status alone, and the reward transition out of the `ready`
                // seal alone.
                let admitted = match call {
                    Lifecycle::Seal(_) => current == "in_progress",
                    Lifecycle::Reward => current == "ready",
                };
                // Past that, the call is served only when it asks for nothing the
                // trajectory does not already hold, which for the SUBMISSION — whose
                // identifier is what identifies it — is the one score the seeding
                // submission recorded under the identifier it was made under. A SEAL has no
                // such retry: the identifier names the call that took the transition, so
                // every later mark asks for a transition the trajectory has already taken.
                let asks_for_nothing_new = match call {
                    Lifecycle::Seal(_) => false,
                    Lifecycle::Reward => {
                        token == seeding_token && matches!(reached, Reached::Rewarded)
                    }
                };
                let expected = if admitted || asks_for_nothing_new {
                    (200, "", String::new())
                } else if matches!(call, Lifecycle::Seal(_)) {
                    (
                        400,
                        "ValidationException",
                        seal_refusal_sentence(trajectory_id, target, current),
                    )
                } else {
                    (
                        400,
                        "ValidationException",
                        transition_sentence(trajectory_id, target, current),
                    )
                };
                assert_eq!(
                    (
                        reply.status,
                        reply.error_code().as_str(),
                        reply.message().as_str()
                    ),
                    (expected.0, expected.1, expected.2.as_str()),
                    "case {case:?}: expected {} {:?} {:?}, got {} {:?} / {}",
                    expected.0,
                    expected.1,
                    expected.2,
                    reply.status,
                    reply.error_type,
                    reply.text()
                );

                // A call that was refused, and one answered as a retry, each wrote nothing:
                // the trajectory the next caller reads is the one the seeding calls left.
                if !admitted {
                    let after = recorded(&engine, &arn, trajectory_id);
                    assert_eq!(
                        after, before,
                        "case {case:?}: expected the call to have written nothing, got {after:?}"
                    );
                }
            }
        }
    }
}

/// RULE (the other half of the same rule): a rollout-lifecycle request whose own syntax or
/// values this service will not accept is refused the `400 ValidationException` the model
/// documents as being about the request's syntax and parameters, carrying the sentence that
/// states what is wrong with the request rather than the lifecycle's transition sentence —
/// even where the trajectory's status would admit the transition it asks for.
///
/// Rows span the kinds of request fault either operation can carry: a `Status` outside the
/// modelled `CompletionStatus` value set (including the same value in another case, which
/// the member documents as case-sensitive), a `Rewards` list with no score in it, and a
/// `Rewards` list whose length is not the trajectory's turn count — the class of fault
/// stated once for each operation that can carry it.
#[tokio::test]
async fn a_request_the_service_will_not_accept_is_answered_as_a_validation_error() {
    // (case, how far the rollout got, the call to drive, the sentence it earns)
    enum Faulty {
        /// A seal carrying a `Status` the modelled enum does not declare.
        Seal(&'static str),
        /// A reward submission carrying these scores.
        Reward(Vec<f64>),
    }

    // The enum clause the framework words a value outside a modelled value set with, and
    // the two sentences `UpdateReward` states about a submission's own list: the modelled
    // `CompletionStatus` values are `ready` and `failed`
    // (`smithy_query(query="shape",shape="CompletionStatus")`).
    let enum_clause = |value: &str| {
        format!(
            "1 validation error detected: Value '{value}' at 'status' failed to satisfy \
             constraint: Member must satisfy enum value set: [ready, failed]"
        )
    };

    for (case, reached, faulty, sentence) in [
        (
            "a Status the model does not declare",
            Reached::InProgress,
            Faulty::Seal("completed"),
            enum_clause("completed"),
        ),
        (
            "the modelled value in another case",
            Reached::InProgress,
            Faulty::Seal("READY"),
            enum_clause("READY"),
        ),
        (
            "a reward submission with no score at all",
            Reached::Sealed("ready"),
            Faulty::Reward(vec![]),
            "Rewards list cannot be empty".to_string(),
        ),
        (
            "more scores than the trajectory captured turns",
            Reached::Sealed("ready"),
            Faulty::Reward(vec![0.5, 1.5, 2.5]),
            "Rewards list must contain one reward value per turn in the trajectory; trajectory \
             traj-fault has 1 turn(s) but 3 reward value(s) were provided"
                .to_string(),
        ),
    ] {
        let arn = job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "fault-run");
        let trajectory_id = "traj-fault";
        let (engine, router) = rollout_at(case, &arn, trajectory_id, reached).await;
        let before = recorded(&engine, &arn, trajectory_id);

        let reply = match &faulty {
            Faulty::Seal(status) => {
                complete_rollout(&router, &arn, trajectory_id, Some(status), "tok-fault").await
            }
            Faulty::Reward(rewards) => {
                update_reward(&router, &arn, trajectory_id, rewards, "tok-fault").await
            }
        };
        assert_eq!(
            (
                reply.status,
                reply.error_code().as_str(),
                reply.message().as_str()
            ),
            (400, "ValidationException", sentence.as_str()),
            "case {case:?}: expected 400 ValidationException {sentence:?}, got {} {:?} / {}",
            reply.status,
            reply.error_type,
            reply.text()
        );

        let after = recorded(&engine, &arn, trajectory_id);
        assert_eq!(
            after, before,
            "case {case:?}: expected the refused request to have written nothing, got {after:?}"
        );
    }
}
