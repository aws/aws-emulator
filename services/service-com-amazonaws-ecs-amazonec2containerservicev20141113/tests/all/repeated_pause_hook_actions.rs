// SPDX-License-Identifier: CC0-1.0

//! A `ContinueServiceDeployment` RE-SENT on a `hookId` of the lifecycle stage the rollout is
//! still standing at, driven end to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! The rule under test:
//!
//! > The rollout is held at a lifecycle STAGE, and it leaves that stage only once every hook
//! > configured at it has been resolved. So while one hook of a stage is still waiting, a
//! > `hookId` of that stage is one of the ids the rollout reports for where it stands:
//! > presenting it again with the action its hook was already closed by asks for a state the
//! > rollout is already in, so the call is answered as the one it repeats — HTTP 200 echoing the
//! > `serviceDeploymentArn` the request named — and writes nothing, neither a hook status, nor a
//! > stage advance, nor a second hook event. Only a `hookId` naming none of the hooks the call
//! > can act on is refused `InvalidParameterException`: one of a stage the rollout has LEFT, one
//! > of another rollout, one nothing was minted under, or one presented with an action other
//! > than the one its hook was closed by.
//!
//! The docs the rule is read off:
//!
//! * `ContinueServiceDeployment`: "Continues or rolls back an Amazon ECS service deployment that
//!   is paused at a lifecycle hook. When a service deployment reaches a lifecycle stage that has
//!   a PAUSE hook configured, the deployment pauses and waits for an explicit action."
//! * `ContinueServiceDeployment$hookId`: "The ID of the paused lifecycle hook to act on. You can
//!   find the hookId by calling DescribeServiceDeployments and inspecting the
//!   lifecycleHookDetails field of the service deployment."
//! * `ContinueServiceDeployment$action`: "CONTINUE - Proceeds the deployment to the next
//!   lifecycle stage. ... If no value is specified, the default action is CONTINUE."
//! * `DeploymentLifecycleHook$targetType`: "PAUSE - Pauses the deployment at the specified
//!   lifecycle stage until you call ContinueServiceDeployment to continue or roll back."
//! * `DeploymentLifecycleHook$lifecycleStages`: "The lifecycle stages at which to run the hook."
//! * `DeploymentLifecycleHookStatus`: "AWAITING_ACTION, IN_PROGRESS, SUCCEEDED, FAILED, and
//!   TIMED_OUT."
//!
//! The rows differ along what the rule generalises over: WHICH stage the shared pauses sit at,
//! HOW MANY of them share it, HOW OFTEN the action is re-sent, and whether the repeat names the
//! action or leaves it to the modelled default — and each row reads the same id once the rollout
//! has LEFT that stage, which is the boundary of the rule. Every wait is on a CONDITION, looked
//! for again until it holds; nothing asserts on how long anything took.
//!
//! The sibling suites pin the neighbouring readings: [`crate::pause_hooks_sharing_a_stage`] for
//! what several hooks at one stage each take, [`crate::spent_pause_hook_ids`] for an id of a
//! stage the rollout has left and for a live id of another rollout, and
//! [`crate::refusal_classes_and_validation_order`] for the order the refusals are decided in.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::deployment_events_for_a_queue_watcher_that_calls_no_ecs::{collect_until, named};
use crate::ecs_wire::{
    cluster_with_capacity, list, ok, refusal, register_definition, service, string,
};
use crate::pause_hooks_sharing_a_stage::{
    configuration, continue_deployment, describe_deployment, pause_hook, poll_deployment,
    waiting_hook_ids,
};
use crate::service_events_on_rules_scoped_before_the_service::{emulator, predicted_service_arn};
use crate::task_state_change_events::{given_queue, given_rule, grant_delivery};

/// The cluster every service below is created in.
const CLUSTER: &str = "repeatedhooks";

/// The `ServiceDeploymentStatus` of a rollout that is still under way.
const IN_PROGRESS: &str = "IN_PROGRESS";

/// The `DeploymentLifecycleHookStatus` of a hook whose `CONTINUE` has been taken.
const SUCCEEDED: &str = "SUCCEEDED";

/// The modelled error a `hookId` naming none of the hooks this call can act on earns.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The whole sentence such a `hookId` is refused with: fixed text, nothing of the request or of
/// the state interpolated, and it names a COMPLETED hook first.
const HOOK_UNAVAILABLE: &str = "Provided hookId is either completed, unavailable, or not \
                                associated with the given Resource ARN";

/// One row: the stage the row's `PAUSE` hooks share, how many of them share it, the stage the
/// rollout reaches once it has been left, how often the repeat is sent, and whether the repeat
/// NAMES the action or leaves it to the modelled default.
struct Row {
    case: &'static str,
    /// A stage `DeploymentLifecycleHook$lifecycleStages` admits a `PAUSE` hook at
    /// (`smithy_query(query="shape",shape="DeploymentLifecycleHookStage")`).
    stage: &'static str,
    hooks: usize,
    /// A further stage one hook is configured at, so the rollout stays under way after it leaves
    /// the shared stage: the id of the stage it left is then read against a rollout that is still
    /// ongoing, rather than against one whose own end this operation reports first.
    behind: &'static str,
    repeats: usize,
    /// `None` leaves `action` out of the repeat, which is a `CONTINUE`: "If no value is
    /// specified, the default action is CONTINUE."
    action: Option<&'static str>,
}

/// The rows this suite spans.
const ROWS: [Row; 4] = [
    Row {
        case: "two pauses before the production traffic shift, the repeat sent once",
        stage: "PRE_PRODUCTION_TRAFFIC_SHIFT",
        hooks: 2,
        behind: "POST_PRODUCTION_TRAFFIC_SHIFT",
        repeats: 1,
        action: Some("CONTINUE"),
    },
    Row {
        case: "two pauses at the service reconcile, the repeat sent three times over",
        stage: "RECONCILE_SERVICE",
        hooks: 2,
        behind: "POST_SCALE_UP",
        repeats: 3,
        action: Some("CONTINUE"),
    },
    Row {
        case: "three pauses before the scale-up",
        stage: "PRE_SCALE_UP",
        hooks: 3,
        behind: "POST_TEST_TRAFFIC_SHIFT",
        repeats: 2,
        action: Some("CONTINUE"),
    },
    Row {
        case: "two pauses after the scale-up, the repeat leaving the action to its default",
        stage: "POST_SCALE_UP",
        hooks: 2,
        behind: "POST_PRODUCTION_TRAFFIC_SHIFT",
        repeats: 1,
        action: None,
    },
];

/// The request one repeat carries: the rollout, the hook, and the action when the row names one.
fn repeat_request(arn: &str, hook_id: &str, action: Option<&str>) -> Value {
    let mut request = json!({ "serviceDeploymentArn": arn, "hookId": hook_id });
    if let Some(action) = action {
        request["action"] = json!(action);
    }
    request
}

/// Everything about the rollout `arn` that a write would move: the ids still waiting, the status
/// it reports, the stage it stands at, and the status of every hook it has reached, by id.
pub(crate) async fn standing_of(router: &MultiServiceRouter, arn: &str, case: &str) -> Value {
    let deployment = describe_deployment(router, arn, case).await;
    let mut hooks: Vec<Value> = list(&deployment, "lifecycleHookDetails", case)
        .into_iter()
        .map(|hook| json!([hook["hookId"].clone(), hook["status"].clone()]))
        .collect();
    hooks.sort_by_key(|entry| entry.to_string());
    json!({
        "waiting": waiting_hook_ids(&deployment, case),
        "status": deployment["status"].clone(),
        "lifecycleStage": deployment["lifecycleStage"].clone(),
        "hooks": hooks,
    })
}

/// RULE: while the rollout is still standing at a hook's stage, re-sending the action that hook
/// was closed by is the call it repeats — answered with the rollout's own ARN and writing
/// nothing — and the OTHER action is one the rollout can no longer take there, so it is refused;
/// once the rollout has LEFT that stage the very same id names none of the hooks the call can act
/// on and is refused too.
#[tokio::test]
async fn a_repeat_at_the_stage_the_rollout_still_stands_at_is_the_call_it_repeats() {
    let router = service();
    cluster_with_capacity(&router, CLUSTER, "capacity").await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let definition = register_definition(&router, &format!("repeated{index}"), case).await;
        let mut hooks: Vec<Value> = (0..row.hooks).map(|_| pause_hook(&[row.stage])).collect();
        hooks.push(pause_hook(&[row.behind]));
        let body = ok(
            &router,
            "CreateService",
            json!({
                "cluster": CLUSTER,
                "serviceName": format!("repeated-service-{index}"),
                "taskDefinition": definition,
                "desiredCount": 1,
                "launchType": "EC2",
                "deploymentConfiguration": configuration(hooks),
            }),
            case,
        )
        .await;
        let arn = string(&body["service"], "currentServiceDeployment", case);

        // Reaching the stage reaches every hook of it, so the rollout waits there under one id
        // per configured hook.
        let deployment = poll_deployment(
            &router,
            &arn,
            &format!("{} hook(s) waiting at {}", row.hooks, row.stage),
            case,
            |held| waiting_hook_ids(held, case).len() >= row.hooks,
        )
        .await;
        let waiting = waiting_hook_ids(&deployment, case);
        assert_eq!(
            waiting.len(),
            row.hooks,
            "case {case:?}: expected exactly {} hook(s) waiting at {}, got {deployment}",
            row.hooks,
            row.stage
        );

        // The first of them takes its action; the rest of the stage keeps the rollout there.
        let first = waiting[0].clone();
        let answered = continue_deployment(&router, &arn, &first, "CONTINUE", case).await;
        assert_eq!(
            answered, arn,
            "case {case:?}: expected the continued rollout's own ARN, got {answered:?}"
        );
        let standing = standing_of(&router, &arn, case).await;
        assert_eq!(
            standing["status"],
            json!(IN_PROGRESS),
            "case {case:?}: expected the rollout to stay under way while a hook of its stage \
             waits, got {standing}"
        );

        // Every re-send of that same action is the call it repeats: the ARN the REQUEST named is
        // echoed back, and nothing of the rollout moves.
        for presented in 1..=row.repeats {
            let body = ok(
                &router,
                "ContinueServiceDeployment",
                repeat_request(&arn, &first, row.action),
                case,
            )
            .await;
            assert_eq!(
                string(&body, "serviceDeploymentArn", case),
                arn,
                "case {case:?}: repeat {presented}: expected the requested ARN echoed back, got \
                 {body}"
            );
            let after = standing_of(&router, &arn, case).await;
            assert_eq!(
                after, standing,
                "case {case:?}: repeat {presented}: expected the repeat to write nothing, got \
                 {after} against {standing}"
            );
        }

        // The OTHER action is not the one this hook was closed by, so it names an action the
        // rollout can no longer take at it.
        let (code, message) = refusal(
            &router,
            "ContinueServiceDeployment",
            repeat_request(&arn, &first, Some("ROLLBACK")),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, HOOK_UNAVAILABLE),
            "case {case:?}: expected ROLLBACK on the continued hook to be refused, got {code} \
             with {message:?}"
        );
        let after = standing_of(&router, &arn, case).await;
        assert_eq!(
            after, standing,
            "case {case:?}: expected the refused action to write nothing, got {after}"
        );

        // The hooks of the stage that are still waiting each take their own action, which is what
        // takes the rollout OFF the stage.
        for hook_id in waiting.iter().skip(1) {
            continue_deployment(&router, &arn, hook_id, "CONTINUE", case).await;
        }
        let next = poll_deployment(
            &router,
            &arn,
            &format!("the rollout to come to wait at {}", row.behind),
            case,
            |held| {
                waiting_hook_ids(held, case)
                    .iter()
                    .any(|id| !waiting.contains(id))
            },
        )
        .await;
        let left = standing_of(&router, &arn, case).await;

        // And the boundary: the rollout stands at that stage no longer, so the very same id now
        // names none of the hooks this call can act on — with the action it was closed by as with
        // any other — and still writes nothing.
        for action in [row.action, Some("ROLLBACK")] {
            let (code, message) = refusal(
                &router,
                "ContinueServiceDeployment",
                repeat_request(&arn, &first, action),
                case,
            )
            .await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, HOOK_UNAVAILABLE),
                "case {case:?}: expected {action:?} on an id of the stage the rollout has left to \
                 be refused, got {code} with {message:?}"
            );
        }
        let after = standing_of(&router, &arn, case).await;
        assert_eq!(
            after, left,
            "case {case:?}: expected the refusals past the stage to write nothing, got {after} \
             against {left}"
        );
        assert_eq!(
            after["status"],
            json!(IN_PROGRESS),
            "case {case:?}: expected the rollout to still be under way at {}, got {next}",
            row.behind
        );

        // The hook the repeats were made on keeps the status its ONE action left it in.
        let reported = describe_deployment(&router, &arn, case).await;
        let hooks = list(&reported, "lifecycleHookDetails", case);
        let held = hooks
            .iter()
            .find(|hook| hook["hookId"] == json!(first))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the rollout to keep reporting its own hook, got {reported}")
            });
        assert_eq!(
            held["status"],
            json!(SUCCEEDED),
            "case {case:?}: expected the repeated hook to stay {SUCCEEDED}, got {held}"
        );
    }
}

/// What the hook events say about themselves, spelled out here rather than imported from the
/// crate under test, so a wrong constant in the implementation cannot make this suite pass.
const EVENT_SOURCE: &str = "aws.ecs";
const HOOK_STATE_CHANGE: &str = "ECS Hook State Change";
const AWAITING_ACTION_EVENT: &str = "HOOK_AWAITING_ACTION";
const SUCCEEDED_EVENT: &str = "HOOK_SUCCEEDED";

/// RULE, on the bus: a repeat writes nothing, so it ANNOUNCES nothing — the hook whose action was
/// re-sent is reported resolved exactly once, however often the action is presented again, and
/// the stage's other hook is announced only when its own action is taken.
#[tokio::test]
async fn a_repeated_action_publishes_no_second_hook_event() {
    let case = "two pauses sharing a stage, the first continue re-sent";
    let cluster = "repeatedhookevents";
    let service_name = "repeatedhookevents-svc";
    let router = emulator();

    let (url, queue_arn) = given_queue(&router, case, "ecs-repeated-hooks").await;
    let predicted = predicted_service_arn(cluster, service_name);
    given_rule(
        &router,
        case,
        "ecs-repeated-hooks",
        json!({
            "source": [EVENT_SOURCE],
            "detail-type": [HOOK_STATE_CHANGE],
            "detail": { "serviceArn": [&predicted] },
        }),
        &queue_arn,
    )
    .await;
    grant_delivery(&router, case, &url, &queue_arn).await;

    cluster_with_capacity(&router, cluster, case).await;
    let definition = register_definition(&router, service_name, case).await;
    let body = ok(
        &router,
        "CreateService",
        json!({
            "cluster": cluster,
            "serviceName": service_name,
            "taskDefinition": definition,
            "desiredCount": 1,
            "launchType": "EC2",
            "deploymentConfiguration": configuration(vec![
                pause_hook(&["PRE_PRODUCTION_TRAFFIC_SHIFT"]),
                pause_hook(&["PRE_PRODUCTION_TRAFFIC_SHIFT"]),
            ]),
        }),
        case,
    )
    .await;
    let arn = string(&body["service"], "currentServiceDeployment", case);

    let deployment = poll_deployment(&router, &arn, "both hooks to wait", case, |held| {
        waiting_hook_ids(held, case).len() >= 2
    })
    .await;
    let waiting = waiting_hook_ids(&deployment, case);
    assert_eq!(
        waiting.len(),
        2,
        "case {case:?}: expected exactly two hooks waiting, got {deployment}"
    );
    let (first, second) = (waiting[0].clone(), waiting[1].clone());

    // Both hooks are announced as awaiting their action, and neither is reported resolved yet.
    let mut received: Vec<Value> = collect_until(
        &router,
        case,
        &url,
        &format!("{AWAITING_ACTION_EVENT} for each of {waiting:?}"),
        |held| {
            announced_for(held, AWAITING_ACTION_EVENT, &first) == 1
                && announced_for(held, AWAITING_ACTION_EVENT, &second) == 1
        },
    )
    .await;

    // The first hook's action is taken, and exactly that hook is reported resolved.
    continue_deployment(&router, &arn, &first, "CONTINUE", case).await;
    let what = format!("{SUCCEEDED_EVENT} for {first}");
    received.extend(
        collect_until(&router, case, &url, &what, |held| {
            announced_for(held, SUCCEEDED_EVENT, &first) >= 1
        })
        .await,
    );

    // Re-sending that action announces nothing: the second hook's own action is taken AFTER the
    // repeats, and its announcement is what says the bus has caught up past them — so a second
    // report for the first hook would have arrived by the time it is read.
    for presented in 1..=3 {
        let body = ok(
            &router,
            "ContinueServiceDeployment",
            json!({ "serviceDeploymentArn": &arn, "hookId": &first, "action": "CONTINUE" }),
            case,
        )
        .await;
        assert_eq!(
            string(&body, "serviceDeploymentArn", case),
            arn,
            "case {case:?}: repeat {presented}: expected the requested ARN echoed back, got {body}"
        );
    }
    continue_deployment(&router, &arn, &second, "CONTINUE", case).await;
    let what = format!("{SUCCEEDED_EVENT} for {second}");
    received.extend(
        collect_until(&router, case, &url, &what, |held| {
            announced_for(held, SUCCEEDED_EVENT, &second) >= 1
        })
        .await,
    );

    for (what, hook_id) in [("the repeated hook", &first), ("the other hook", &second)] {
        assert_eq!(
            announced_for(&received, SUCCEEDED_EVENT, hook_id),
            1,
            "case {case:?}: expected {what} to be reported resolved exactly once, got {received:?}"
        );
        assert_eq!(
            announced_for(&received, AWAITING_ACTION_EVENT, hook_id),
            1,
            "case {case:?}: expected {what} to be announced waiting exactly once, got {received:?}"
        );
    }
}

/// How many envelopes of `held` named `event_name` are about the hook `hook_id` — COUNTED, since
/// what a repeat must not do is publish a SECOND report of the same move.
pub(crate) fn announced_for(held: &[Value], event_name: &str, hook_id: &str) -> usize {
    named(held, event_name)
        .iter()
        .filter(|envelope| envelope["detail"]["hookId"] == json!(hook_id))
        .count()
}
