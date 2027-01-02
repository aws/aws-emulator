// SPDX-License-Identifier: CC0-1.0

//! WHICH modelled class refuses a rollout-lifecycle call the stored trajectory's current
//! status does not admit — asserted through both operations that transition a trajectory.
//!
//! RULE: a rollout-lifecycle call asking for a transition the stored trajectory's current
//! status does not admit is an invalid request that no retry can make succeed, so both
//! operations that transition a trajectory refuse it through their own modelled
//! `400 ValidationException` — never through the `409 ConflictException` the same two
//! operations also declare
//! (`smithy_query(query="operation",operation="CompleteRollout,UpdateReward")` binds
//! `ValidationException` 400 and `ConflictException` 409 on each) — carrying the sentence
//! the lifecycle words such a refusal with, and write nothing. The class follows from the
//! trajectory's status rather than from the operation, so the two operations cannot disagree
//! about it: for one stored trajectory every refusal of this kind carries the same status
//! code and the same `x-amzn-errortype`.
//!
//! Rows span what the rule generalises over: every status a stored trajectory can hold
//! against the call it does not admit (in progress, sealed with either value of the modelled
//! `CompletionStatus` enum, reward-received), how the rollout reached that status, how many
//! turns it captured (none at all, one, two, three), the trajectory id's length (both
//! modelled `@length` bounds and ordinary names), the target each refused seal asks for
//! (either modelled value and the omitted form the model leaves optional), and the
//! identifier each refused call carries (a fresh one, none at all, and the one the seeding
//! call of its own operation was made under). The two wordings a refusal of this kind takes
//! — the lifecycle's transition sentence, and the termination sentence a seal that would
//! make a failed rollout eligible again earns — are both among the rows, so the rows show
//! one class carrying either sentence.
//!
//! Every answer goes over the wire through a [`MultiServiceRouter`], and the store is read
//! afterwards the way the NEXT request would read it.

use serde_json::{json, Value};
use service_com_amazonaws_sagemakerjobruntime_agenticrftruntimeservice::ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState as ServiceState;
use smithy_server_runtime::MultiServiceRouter;

// The shared harness: the wire-answer reduction and the job-directory setup every suite
// of this crate drives (`tests/all/harness.rs`).
use crate::harness::{
    create_job_at_arn, minted_job_arn, mounted_service, send, Reply, COMPLETE_ROLLOUT_PATH,
    JOB_ARN_HEADER, ROLLOUT_CATEGORY, SAMPLE_PATH, TRAJECTORY_ID_HEADER, UPDATE_REWARD_PATH,
};

/// The `ClientToken` every seeding seal of a row is made under.
const SEEDING_SEAL_TOKEN: &str = "tok-seal";

/// The `ClientToken` every seeding reward submission of a row is made under.
const SEEDING_REWARD_TOKEN: &str = "tok-reward";

/// An identifier no transition of the trajectory was taken under.
const LATER_TOKEN: &str = "tok-later";

/// One `Sample` call, which is what captures a turn and creates the trajectory.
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

/// One `UpdateReward` call; `client_token` is omitted from the body when `None`.
async fn update_reward(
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

/// What the store holds for one trajectory, read the way the next request would read it.
#[derive(Debug, PartialEq)]
struct Recorded {
    status: String,
    completion_status: Option<String>,
    sealing_token: Option<String>,
    reward_token: Option<String>,
    rewards: Option<Vec<f64>>,
    turns: usize,
}

fn recorded(
    engine: &engine::InMemoryEngine,
    job_arn: &str,
    trajectory_id: &str,
) -> Option<Recorded> {
    let store = engine.state::<ServiceState>();
    let guard = store.lock();
    let trajectory = guard.trajectory(job_arn, trajectory_id)?;
    Some(Recorded {
        status: trajectory.status.as_str().to_string(),
        completion_status: trajectory
            .completion_status
            .map(|status| status.as_str().to_string()),
        sealing_token: trajectory.complete_rollout_token.clone(),
        reward_token: trajectory.update_reward_token.clone(),
        rewards: trajectory.rewards.clone(),
        turns: trajectory.turns.len(),
    })
}

/// The sentence a rollout-lifecycle call is refused with when the trajectory's current
/// status does not admit the transition it asks for.
///
/// Written out here rather than taken from the service, so the suite pins the wording: the
/// fixed text is "Cannot transition trajectory " / " to " / " from current status: ", with
/// the trajectory id taken from the request, the target the call asks for, and the status
/// the stored trajectory holds.
fn transition_sentence(trajectory_id: &str, target: &str, current: &str) -> String {
    format!("Cannot transition trajectory {trajectory_id} to {target} from current status: {current}")
}

/// The sentence a SEAL that would make a rollout the platform already failed eligible again
/// is refused with, written out here for the same reason.
fn platform_termination_sentence(trajectory_id: &str) -> String {
    format!(
        "Trajectory {trajectory_id} was terminated by the platform. Contact AWS support with \
         this trajectory id if the issue persists."
    )
}

/// One rollout-lifecycle call: a seal asking for the `Status` it carries (omitted when
/// `None`) under the `ClientToken` it carries (omitted when `None`), or a reward submission
/// carrying these scores under that identifier.
#[derive(Debug, Clone, Copy)]
enum Call {
    Seal(Option<&'static str>, Option<&'static str>),
    Reward(&'static [f64], Option<&'static str>),
}

impl Call {
    /// The status this call would move the trajectory to. An omitted `Status` asks for
    /// `ready`, the status the seal's own documentation describes.
    fn target(self) -> &'static str {
        match self {
            Self::Seal(None | Some("ready"), _) => "ready",
            Self::Seal(..) => "failed",
            Self::Reward(..) => "reward_received",
        }
    }

    /// The sentence this call earns against a trajectory holding `current`: a seal that
    /// would make a failed rollout eligible again is refused by naming that termination,
    /// every other call of this kind by the lifecycle's transition sentence.
    fn refusal_sentence(self, trajectory_id: &str, current: &str) -> String {
        let target = self.target();
        if matches!(self, Self::Seal(..)) && current == "failed" && target == "ready" {
            platform_termination_sentence(trajectory_id)
        } else {
            transition_sentence(trajectory_id, target, current)
        }
    }
}

/// One row: a rollout driven to the status under test, and the calls that status admits
/// none of.
struct Row {
    case: &'static str,
    trajectory_id: String,
    /// Turns captured before the seeding seal — a rollout that failed before it issued any
    /// inference call captures none.
    turns: usize,
    /// The `Status` the seeding seal asks for, the row leaving the rollout in progress when
    /// `None`.
    seal_with: Option<&'static str>,
    /// Whether the row scores the sealed rollout, which is the reward-received status.
    scored: bool,
    /// The status the stored trajectory holds once the row is seeded.
    current: &'static str,
    calls: Vec<Call>,
}

/// One score per captured turn, which is what a submission against a sealed rollout carries.
fn seeding_scores(turns: usize) -> Vec<f64> {
    (0..turns)
        .map(|turn| 0.5 + f64::from(u32::try_from(turn).expect("a small turn count")))
        .collect()
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a rollout still in progress admits no reward submission",
            trajectory_id: "traj-open".to_string(),
            turns: 1,
            seal_with: None,
            scored: false,
            current: "in_progress",
            calls: vec![
                Call::Reward(&[0.5], Some(LATER_TOKEN)),
                Call::Reward(&[0.5], None),
            ],
        },
        Row {
            case: "a never-sampled rollout marked failed, trajectory id at the modelled minimum",
            // `TrajectoryId` is `@length` 1..256.
            trajectory_id: "t".to_string(),
            turns: 0,
            seal_with: Some("failed"),
            scored: false,
            current: "failed",
            calls: vec![
                Call::Seal(Some("failed"), Some(LATER_TOKEN)),
                Call::Seal(Some("failed"), Some(SEEDING_SEAL_TOKEN)),
                // A seal that would make the failed rollout eligible again: the other
                // wording, the same class.
                Call::Seal(Some("ready"), None),
                Call::Reward(&[0.5], Some(LATER_TOKEN)),
            ],
        },
        Row {
            case: "a sampled rollout marked failed",
            trajectory_id: "traj-failed".to_string(),
            turns: 2,
            seal_with: Some("failed"),
            scored: false,
            current: "failed",
            calls: vec![
                // An omitted `Status` asks for `ready`.
                Call::Seal(None, Some(LATER_TOKEN)),
                Call::Reward(&[0.5, 1.5], None),
            ],
        },
        Row {
            case: "a rollout sealed ready admits no second seal, trajectory id at the modelled maximum",
            trajectory_id: "r".repeat(256),
            turns: 1,
            seal_with: Some("ready"),
            scored: false,
            current: "ready",
            calls: vec![
                Call::Seal(Some("ready"), Some(SEEDING_SEAL_TOKEN)),
                Call::Seal(Some("failed"), Some(LATER_TOKEN)),
                Call::Seal(None, None),
            ],
        },
        Row {
            case: "a rollout sealed ready and scored admits nothing further",
            trajectory_id: "traj-scored".to_string(),
            turns: 3,
            seal_with: Some("ready"),
            scored: true,
            current: "reward_received",
            calls: vec![
                Call::Seal(Some("ready"), Some(LATER_TOKEN)),
                Call::Seal(Some("failed"), None),
                // The scores the recorded submission holds, under an identifier no
                // submission was made under; and the recorded identifier carrying other
                // scores. Neither asks for the state the trajectory already holds.
                Call::Reward(&[0.5, 1.5, 2.5], Some(LATER_TOKEN)),
                Call::Reward(&[0.25], Some(SEEDING_REWARD_TOKEN)),
            ],
        },
    ]
}

/// RULE (the suite's own, stated in full at the top of this file): every rollout-lifecycle
/// call the stored trajectory's current status does not admit is refused the modelled
/// `400 ValidationException`, whichever of the two operations carries it and whichever of
/// the lifecycle's two sentences it earns, and writes nothing.
#[tokio::test]
async fn a_non_admitted_lifecycle_transition_is_refused_by_one_modelled_class() {
    for row in rows() {
        let case = row.case;
        let trajectory_id = row.trajectory_id.as_str();
        let (engine, router) = mounted_service();
        let arn = minted_job_arn(ROLLOUT_CATEGORY, "class-run");
        create_job_at_arn(&engine, &arn);

        for turn in 0..row.turns {
            let sampled = sample(&router, &arn, trajectory_id).await;
            assert_eq!(
                sampled.status,
                200,
                "case {case:?}: expected the seeding Sample {turn} to answer 200, got {} / {}",
                sampled.status,
                sampled.text()
            );
        }
        if let Some(status) = row.seal_with {
            let sealed = complete_rollout(
                &router,
                &arn,
                trajectory_id,
                Some(status),
                Some(SEEDING_SEAL_TOKEN),
            )
            .await;
            assert_eq!(
                sealed.status,
                200,
                "case {case:?}: expected the seeding seal to answer 200, got {} / {}",
                sealed.status,
                sealed.text()
            );
        }
        if row.scored {
            let scored = update_reward(
                &router,
                &arn,
                trajectory_id,
                &seeding_scores(row.turns),
                Some(SEEDING_REWARD_TOKEN),
            )
            .await;
            assert_eq!(
                scored.status,
                200,
                "case {case:?}: expected the seeding reward submission to answer 200, got {} / {}",
                scored.status,
                scored.text()
            );
        }

        // The status the refused calls below meet, read out of the store the way the next
        // request would read it.
        let before = recorded(&engine, &arn, trajectory_id);
        assert_eq!(
            before.as_ref().map(|held| held.status.as_str()),
            Some(row.current),
            "case {case:?}: expected the seeded rollout to hold {:?}, got {before:?}",
            row.current
        );

        for call in &row.calls {
            let reply = match *call {
                Call::Seal(status, token) => {
                    complete_rollout(&router, &arn, trajectory_id, status, token).await
                }
                Call::Reward(rewards, token) => {
                    update_reward(&router, &arn, trajectory_id, rewards, token).await
                }
            };
            let sentence = call.refusal_sentence(trajectory_id, row.current);
            assert_eq!(
                (
                    reply.status,
                    reply.error_code().as_str(),
                    reply.message().as_str()
                ),
                (400, "ValidationException", sentence.as_str()),
                "case {case:?} ({call:?}): expected 400 ValidationException {sentence:?}, got {} \
                 {:?} / {}",
                reply.status,
                reply.error_type,
                reply.text()
            );

            let after = recorded(&engine, &arn, trajectory_id);
            assert_eq!(
                after, before,
                "case {case:?} ({call:?}): expected the refused call to have written nothing, got \
                 {after:?}"
            );
        }
    }
}
