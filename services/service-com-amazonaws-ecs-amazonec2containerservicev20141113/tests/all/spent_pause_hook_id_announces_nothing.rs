// SPDX-License-Identifier: CC0-1.0

//! A `hookId` whose pause the rollout has already LEFT, presented again to
//! `ContinueServiceDeployment` while the rollout waits at its NEXT pause — read through the
//! event bus as well as through the API, over the shared wire harness in [`crate::ecs_wire`].
//!
//! The rule under test:
//!
//! > `ContinueServiceDeployment` acts only on a hook the rollout the `serviceDeploymentArn`
//! > names is still WAITING at. A well-formed `hookId` that names no such hook — one whose
//! > action has already been taken and whose stage the rollout has left among them — is refused
//! > `InvalidParameterException` with the one sentence that states it, whichever action it is
//! > presented with, and that refusal WRITES nothing and ANNOUNCES nothing: the hook that is
//! > waiting keeps its wait, every hook keeps the status its own action left it in, the rollout
//! > keeps its status and its stage, and no second hook state change reaches the bus.
//!
//! The docs the rule is read off:
//!
//! * `ContinueServiceDeployment`: "Continues or rolls back an Amazon ECS service deployment
//!   that is paused at a lifecycle hook. ... To find the hookId of the paused hook, call
//!   DescribeServiceDeployments and inspect the lifecycleHookDetails field."
//! * `ContinueServiceDeployment$hookId`: "The ID of the paused lifecycle hook to act on."
//! * `ContinueServiceDeployment$action`: "CONTINUE - Proceeds the deployment to the next
//!   lifecycle stage. ROLLBACK - Rolls back the deployment to the previous service revision. If
//!   no value is specified, the default action is CONTINUE."
//! * `DeploymentLifecycleHookDetail$status`: "Valid values include AWAITING_ACTION,
//!   IN_PROGRESS, SUCCEEDED, FAILED, and TIMED_OUT."
//! * `InvalidParameterException`: "The specified parameter isn't valid."
//!
//! What the rows differ along is which PAIR of lifecycle stages the two pauses sit at, so the
//! spent id belongs to a stage the rollout has left; within a row the spent id is presented
//! with each action `DeploymentLifecycleHookAction` carries and with no action at all, which is
//! the modelled default. Every wait is on a CONDITION, looked for again until it holds;
//! nothing asserts on how long anything took.
//!
//! The sibling suites pin the neighbouring readings: [`crate::spent_pause_hook_ids`] for the
//! same refusal read through the API alone and for a live id of another rollout,
//! [`crate::repeated_pause_hook_actions`] for an id of the stage the rollout is STILL standing
//! at, and [`crate::continue_service_deployment_validation`] for the FORM refusal an id spelled
//! in no form this API hands out earns instead.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::deployment_events_for_a_queue_watcher_that_calls_no_ecs::{collect_until, named};
use crate::ecs_wire::{cluster_with_capacity, ok, refusal, register_definition, string};
use crate::pause_hooks_sharing_a_stage::{
    configuration, continue_deployment, pause_hook, poll_deployment, waiting_hook_ids,
};
use crate::repeated_pause_hook_actions::{announced_for, standing_of};
use crate::service_events_on_rules_scoped_before_the_service::{emulator, predicted_service_arn};
use crate::task_state_change_events::{given_queue, given_rule, grant_delivery};

/// The `ServiceDeploymentStatus` of a rollout that is still under way.
const IN_PROGRESS: &str = "IN_PROGRESS";

/// The modelled error a `hookId` naming none of the hooks this call can act on earns.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The whole sentence such a `hookId` is refused with: fixed text, nothing of the request or of
/// the state interpolated, and it names a COMPLETED hook first.
const HOOK_UNAVAILABLE: &str = "Provided hookId is either completed, unavailable, or not \
                                associated with the given Resource ARN";

/// What the hook events say about themselves, spelled out here rather than imported from the
/// crate under test, so a wrong constant in the implementation cannot make this suite pass.
const EVENT_SOURCE: &str = "aws.ecs";
const HOOK_STATE_CHANGE: &str = "ECS Hook State Change";
const AWAITING_ACTION_EVENT: &str = "HOOK_AWAITING_ACTION";
const SUCCEEDED_EVENT: &str = "HOOK_SUCCEEDED";
const FAILED_EVENT: &str = "HOOK_FAILED";

/// The action a spent id is presented with. `None` leaves `action` out of the request, which is
/// a `CONTINUE`: "If no value is specified, the default action is CONTINUE."
const ACTIONS: [Option<&str>; 3] = [Some("CONTINUE"), Some("ROLLBACK"), None];

/// The request one presentation of a spent id carries.
fn presented(arn: &str, hook_id: &str, action: Option<&str>) -> Value {
    let mut request = json!({ "serviceDeploymentArn": arn, "hookId": hook_id });
    if let Some(action) = action {
        request["action"] = json!(action);
    }
    request
}

/// Drive the rule for a rollout pausing at `first_stage` and then at `second_stage`, with its
/// hook state changes watched through a queue an EventBridge rule delivers to.
async fn spent_id_is_refused_and_announces_nothing(
    case: &str,
    slug: &str,
    first_stage: &str,
    second_stage: &str,
) {
    let router: MultiServiceRouter = emulator();
    let cluster = format!("{slug}-cluster");
    let service_name = format!("{slug}-svc");

    let (url, queue_arn) = given_queue(&router, case, slug).await;
    given_rule(
        &router,
        case,
        slug,
        json!({
            "source": [EVENT_SOURCE],
            "detail-type": [HOOK_STATE_CHANGE],
            "detail": { "serviceArn": [predicted_service_arn(&cluster, &service_name)] },
        }),
        &queue_arn,
    )
    .await;
    grant_delivery(&router, case, &url, &queue_arn).await;

    cluster_with_capacity(&router, &cluster, case).await;
    let definition = register_definition(&router, &service_name, case).await;
    let body = ok(
        &router,
        "CreateService",
        json!({
            "cluster": &cluster,
            "serviceName": &service_name,
            "taskDefinition": definition,
            "desiredCount": 1,
            "launchType": "EC2",
            "deploymentConfiguration": configuration(vec![
                pause_hook(&[first_stage]),
                pause_hook(&[second_stage]),
            ]),
        }),
        case,
    )
    .await;
    let arn = string(&body["service"], "currentServiceDeployment", case);

    // The rollout comes to its first pause and publishes the id it is waiting under.
    let paused = poll_deployment(&router, &arn, "the first pause to be reached", case, |held| {
        !waiting_hook_ids(held, case).is_empty()
    })
    .await;
    let waiting = waiting_hook_ids(&paused, case);
    assert_eq!(
        waiting.len(),
        1,
        "case {case:?}: expected exactly one hook waiting at {first_stage}, got {paused}"
    );
    let first = waiting[0].clone();
    let mut received: Vec<Value> = collect_until(
        &router,
        case,
        &url,
        &format!("{AWAITING_ACTION_EVENT} for {first}"),
        |held| announced_for(held, AWAITING_ACTION_EVENT, &first) >= 1,
    )
    .await;

    // That id opens its gate once: the rollout travels on to its next hooked stage, which waits
    // under an id of its own.
    let answered = continue_deployment(&router, &arn, &first, "CONTINUE", case).await;
    assert_eq!(
        answered, arn,
        "case {case:?}: expected the continued rollout's own ARN, got {answered:?}"
    );
    let standing = poll_deployment(
        &router,
        &arn,
        &format!("the rollout to come to wait at {second_stage}"),
        case,
        |held| waiting_hook_ids(held, case).iter().any(|id| *id != first),
    )
    .await;
    let outstanding = waiting_hook_ids(&standing, case);
    assert_eq!(
        outstanding.len(),
        1,
        "case {case:?}: expected exactly one hook waiting at {second_stage}, got {standing}"
    );
    let second = outstanding[0].clone();
    assert_ne!(
        second, first,
        "case {case:?}: expected the second pause to wait under an id of its own"
    );
    received.extend(
        collect_until(
            &router,
            case,
            &url,
            &format!("{SUCCEEDED_EVENT} for {first}"),
            |held| announced_for(held, SUCCEEDED_EVENT, &first) >= 1,
        )
        .await,
    );

    // The spent id now names no hook this call can act on, whichever action it carries, and
    // every refusal leaves the rollout exactly as it stood.
    let before = standing_of(&router, &arn, case).await;
    for action in ACTIONS {
        let (code, message) = refusal(
            &router,
            "ContinueServiceDeployment",
            presented(&arn, &first, action),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, HOOK_UNAVAILABLE),
            "case {case:?}: expected {action:?} on the spent id to be refused, got {code} with \
             {message:?}"
        );
        let after = standing_of(&router, &arn, case).await;
        assert_eq!(
            after, before,
            "case {case:?}: expected {action:?} on the spent id to write nothing, got {after} \
             against {before}"
        );
        assert_eq!(
            (after["waiting"].clone(), after["status"].clone()),
            (json!([second.clone()]), json!(IN_PROGRESS)),
            "case {case:?}: expected the outstanding hook to keep its wait, got {after}"
        );
    }

    // The id the rollout IS waiting at still releases that pause — so the refusals above are
    // about the spent id and not about the call — and its own report is what says the bus has
    // caught up past them: a second report for the spent hook, or any report of a hook having
    // FAILED on the refused rollback, would have arrived by the time this is read.
    let answered = continue_deployment(&router, &arn, &second, "CONTINUE", case).await;
    assert_eq!(
        answered, arn,
        "case {case:?}: expected the outstanding id to still release its pause, got {answered:?}"
    );
    received.extend(
        collect_until(
            &router,
            case,
            &url,
            &format!("{SUCCEEDED_EVENT} for {second}"),
            |held| announced_for(held, SUCCEEDED_EVENT, &second) >= 1,
        )
        .await,
    );

    for (what, hook_id) in [("the spent hook", &first), ("the outstanding hook", &second)] {
        assert_eq!(
            announced_for(&received, AWAITING_ACTION_EVENT, hook_id),
            1,
            "case {case:?}: expected {what} to be announced waiting exactly once, got {received:?}"
        );
        assert_eq!(
            announced_for(&received, SUCCEEDED_EVENT, hook_id),
            1,
            "case {case:?}: expected {what} to be reported resolved exactly once, got {received:?}"
        );
    }
    assert!(
        named(&received, FAILED_EVENT).is_empty(),
        "case {case:?}: expected the refused rollback to announce no hook failure, got \
         {received:?}"
    );
}

/// RULE, at the scale-up pauses: the id of the pause the rollout has left is refused at the
/// next pause, with every action, and writes and announces nothing.
#[tokio::test]
async fn a_spent_hook_id_is_refused_across_the_scale_up_pauses() {
    spent_id_is_refused_and_announces_nothing(
        "the scale-up pauses",
        "spentannounce-scaleup",
        "PRE_SCALE_UP",
        "POST_SCALE_UP",
    )
    .await;
}

/// RULE, at another pair of stages, so nothing in it is keyed to which stages pause: the same
/// refusal and the same silence hold between a reconcile pause and a production-traffic pause.
#[tokio::test]
async fn a_spent_hook_id_is_refused_across_the_reconcile_and_traffic_pauses() {
    spent_id_is_refused_and_announces_nothing(
        "a reconcile pause and a production-traffic pause",
        "spentannounce-traffic",
        "RECONCILE_SERVICE",
        "POST_PRODUCTION_TRAFFIC_SHIFT",
    )
    .await;
}
