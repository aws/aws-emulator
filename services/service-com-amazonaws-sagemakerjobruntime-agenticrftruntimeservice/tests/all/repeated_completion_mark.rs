// SPDX-License-Identifier: CC0-1.0

//! A `CompleteRollout` that re-asserts the outcome a rollout is already recorded with.
//!
//! RULE: sealing a rollout is ONE transition of the stored trajectory, so a mark naming the
//! terminal status the trajectory is ALREADY sealed with asks for a transition the lifecycle
//! has no more to give: it is refused `400 ValidationException` with the sentence the
//! lifecycle words such a refusal with, and writes nothing — the status, the terminal status,
//! the recorded identifier and the rewards all stay as the mark that sealed the rollout left
//! them. `CompleteRollout` binds an `@idempotencyToken` `ClientToken`
//! (`smithy_query(query="operation", operation="CompleteRollout")`), and that identifies the
//! CALL that took the transition rather than an outcome a later mark may re-assert, so the
//! identifier the repeat carries, omits, or spells in another case selects nothing: the
//! refusal is the same. A mark asking for the OTHER terminal status is refused the same way
//! (`trajectory_lifecycle.rs`).
//!
//! Rows span what the rule generalises over: the terminal status the rollout was sealed with
//! (both modelled `CompletionStatus` values and the omitted form the model leaves optional),
//! whether the rollout captured turns at all, the trajectory id's length (both modelled
//! `@length` bounds and an ordinary one), how many repeats arrive, and how each repeat
//! spells its `Status` and its `ClientToken`.

use serde_json::{json, Value};
use service_com_amazonaws_sagemakerjobruntime_agenticrftruntimeservice::ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState as ServiceState;
use smithy_server_runtime::MultiServiceRouter;

// The shared harness: the wire-answer reduction and the job-directory setup every suite
// of this crate drives (`tests/all/harness.rs`).
use crate::harness::{
    create_job_at_arn, minted_job_arn, mounted_service, send, Reply, COMPLETE_ROLLOUT_PATH,
    JOB_ARN_HEADER, ROLLOUT_CATEGORY, SAMPLE_PATH, TRAJECTORY_ID_HEADER, UPDATE_REWARD_PATH,
};

/// One `Sample` call, which is what captures a turn on the trajectory.
async fn sample(router: &MultiServiceRouter, job_arn: &str, trajectory_id: &str) -> Reply {
    send(
        router,
        SAMPLE_PATH,
        &[
            (JOB_ARN_HEADER, job_arn),
            (TRAJECTORY_ID_HEADER, trajectory_id),
            ("content-type", "application/json"),
        ],
        serde_json::to_vec(&json!({ "messages": [{ "role": "user", "content": "go" }] }))
            .expect("a serializable payload"),
    )
    .await
}

/// One `CompleteRollout` call; `status` and `client_token` are each omitted from the body
/// when `None`, which is what the model leaves optional.
async fn complete_rollout(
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

/// One `UpdateReward` call carrying `rewards`.
async fn update_reward(
    router: &MultiServiceRouter,
    job_arn: &str,
    trajectory_id: &str,
    rewards: &[f64],
) -> Reply {
    send(
        router,
        UPDATE_REWARD_PATH,
        &[
            (JOB_ARN_HEADER, job_arn),
            ("content-type", "application/json"),
        ],
        serde_json::to_vec(&json!({
            "TrajectoryId": trajectory_id,
            "Rewards": rewards,
            "ClientToken": "tok-reward",
        }))
        .expect("a serializable body"),
    )
    .await
}

/// What the store holds for one trajectory, read the way the next request would read it.
#[derive(Debug, PartialEq)]
struct Recorded {
    status: String,
    completion_status: Option<String>,
    sealing_token: Option<String>,
    rewards: Option<Vec<f64>>,
    turns: usize,
}

fn recorded(engine: &engine::InMemoryEngine, job_arn: &str, trajectory_id: &str) -> Option<Recorded> {
    let store = engine.state::<ServiceState>();
    let guard = store.lock();
    let trajectory = guard.trajectory(job_arn, trajectory_id)?;
    Some(Recorded {
        status: trajectory.status.as_str().to_string(),
        completion_status: trajectory
            .completion_status
            .map(|status| status.as_str().to_string()),
        sealing_token: trajectory.complete_rollout_token.clone(),
        rewards: trajectory.rewards.clone(),
        turns: trajectory.turns.len(),
    })
}

/// The sentence a rollout-lifecycle call is refused with when the trajectory's current
/// status does not admit the transition it asks for.
///
/// Written out here rather than taken from the service, so the suite pins the wording: the
/// fixed text is "Cannot transition trajectory " / " to " / " from current status: ", with
/// the trajectory id taken from the request.
fn transition_sentence(trajectory_id: &str, target: &str, current: &str) -> String {
    format!("Cannot transition trajectory {trajectory_id} to {target} from current status: {current}")
}

/// One row: a rollout sealed once, and the repeats of that same mark that follow it.
struct Row {
    case: &'static str,
    trajectory_id: String,
    /// Turns captured before the mark — a rollout that failed before it issued any
    /// inference call captures none.
    turns: usize,
    /// The `Status` the sealing mark spells, omitted from its body when `None`.
    marks: Option<&'static str>,
    /// The terminal status that mark establishes, which an omitted `Status` asks for too.
    sealed_with: &'static str,
    /// Each repeat of that mark: the `Status` it spells and the `ClientToken` it carries,
    /// either omitted from the body when `None`.
    repeats: Vec<(Option<&'static str>, Option<&'static str>)>,
}

/// The identifier the sealing mark of every row is made under.
const SEALING_TOKEN: &str = "tok-sealed";

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a failed mark of a rollout nothing sampled, repeated twice",
            trajectory_id: "traj-failed".to_string(),
            turns: 0,
            marks: Some("failed"),
            sealed_with: "failed",
            // The repeat under the identifier the mark was made under, then one under a
            // brand-new identifier: neither selects another outcome.
            repeats: vec![
                (Some("failed"), Some(SEALING_TOKEN)),
                (Some("failed"), Some("tok-fresh")),
            ],
        },
        Row {
            case: "a failed mark of a sampled rollout, repeated with no identifier and with one differing in case",
            trajectory_id: "traj-sampled".to_string(),
            turns: 2,
            marks: Some("failed"),
            sealed_with: "failed",
            repeats: vec![
                (Some("failed"), None),
                (Some("failed"), Some("TOK-SEALED")),
                (Some("failed"), Some(SEALING_TOKEN)),
            ],
        },
        Row {
            case: "a ready seal repeated spelled and omitted, trajectory id at the modelled minimum",
            // `TrajectoryId` is `@length` 1..256.
            trajectory_id: "t".to_string(),
            turns: 1,
            marks: Some("ready"),
            sealed_with: "ready",
            repeats: vec![
                (Some("ready"), Some("tok-fresh")),
                (None, Some(SEALING_TOKEN)),
            ],
        },
        Row {
            case: "a seal whose Status was omitted, repeated spelled out, trajectory id at the modelled maximum",
            trajectory_id: "r".repeat(256),
            turns: 1,
            marks: None,
            sealed_with: "ready",
            repeats: vec![
                (Some("ready"), None),
                (None, Some("tok-fresh")),
                (Some("ready"), Some(SEALING_TOKEN)),
            ],
        },
    ]
}

/// RULE (the suite's own, stated in full at the top of this file): every repeat of the mark
/// a rollout's recorded outcome came from is REFUSED the transition the trajectory has
/// already taken, and writes nothing, whatever `ClientToken` it carries.
#[tokio::test]
async fn a_repeated_mark_of_the_recorded_outcome_is_refused_and_writes_nothing() {
    for row in rows() {
        let case = row.case;
        let trajectory_id = row.trajectory_id.as_str();
        let (engine, router) = mounted_service();
        let arn = minted_job_arn(ROLLOUT_CATEGORY, "repeat-run");
        create_job_at_arn(&engine, &arn);

        for turn in 0..row.turns {
            assert_eq!(
                sample(&router, &arn, trajectory_id).await.status,
                200,
                "case {case:?}: expected the seeding Sample {turn} to answer 200"
            );
        }

        let sealed = complete_rollout(
            &router,
            &arn,
            trajectory_id,
            row.marks,
            Some(SEALING_TOKEN),
        )
        .await;
        assert_eq!(
            (sealed.status, sealed.error_code(), sealed.text()),
            (200, String::new(), "{}".to_string()),
            "case {case:?}: expected the sealing mark to answer 200 with the empty output, got \
             {} {:?} / {}",
            sealed.status,
            sealed.error_type,
            sealed.text()
        );
        let before = recorded(&engine, &arn, trajectory_id);
        assert_eq!(
            before,
            Some(Recorded {
                status: row.sealed_with.to_string(),
                completion_status: Some(row.sealed_with.to_string()),
                sealing_token: Some(SEALING_TOKEN.to_string()),
                rewards: None,
                turns: row.turns,
            }),
            "case {case:?}: expected the rollout sealed {:?}, got {before:?}",
            row.sealed_with
        );

        for (repeat, (status, token)) in row.repeats.iter().enumerate() {
            let reply = complete_rollout(&router, &arn, trajectory_id, *status, *token).await;
            // An omitted `Status` asks for `ready`, which is the status every row whose
            // repeat omits it was sealed with.
            let target = status.unwrap_or("ready");
            let refusal = transition_sentence(trajectory_id, target, row.sealed_with);
            assert_eq!(
                (reply.status, reply.error_code(), reply.message()),
                (400, "ValidationException".to_string(), refusal.clone()),
                "case {case:?} (repeat {repeat}, Status {status:?} under {token:?}): expected 400 \
                 {refusal:?}, got {} {:?} / {}",
                reply.status,
                reply.error_type,
                reply.text()
            );
            let after = recorded(&engine, &arn, trajectory_id);
            assert_eq!(
                after, before,
                "case {case:?} (repeat {repeat}, Status {status:?} under {token:?}): expected the \
                 store to still hold {before:?}, got {after:?}"
            );
        }

        // The repeats left the rollout exactly where its seal put it, so the reward
        // submission that follows them is answered by that seal and by nothing the repeats
        // did: a rollout sealed `failed` is terminal and admits none, while one sealed
        // `ready` is still eligible for one score per captured turn. (A submission carries
        // at least one score, an empty list being refused for itself before the trajectory
        // is read at all.)
        let rewards: Vec<f64> = (0..row.turns.max(1))
            .map(|turn| 0.5 + f64::from(u32::try_from(turn).expect("a small turn count")))
            .collect();
        let rewarded = update_reward(&router, &arn, trajectory_id, &rewards).await;
        let expected = if row.sealed_with == "failed" {
            (
                400,
                "ValidationException".to_string(),
                transition_sentence(trajectory_id, "reward_received", "failed"),
            )
        } else {
            (200, String::new(), String::new())
        };
        assert_eq!(
            (rewarded.status, rewarded.error_code(), rewarded.message()),
            expected.clone(),
            "case {case:?}: expected the following reward submission to answer {expected:?}, got \
             {} {:?} / {}",
            rewarded.status,
            rewarded.error_type,
            rewarded.text()
        );
    }
}
