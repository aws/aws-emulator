// SPDX-License-Identifier: CC0-1.0

//! A lifecycle hook whose notification target is a FUNCTION drives the instance it holds: the
//! function is invoked with the hold, and the callback it makes from inside the run is what ends
//! the wait.
//!
//! The RULE under test: **a lifecycle hook's `NotificationTargetARN` exists to be notified "when
//! an instance is in a wait state for the lifecycle hook"
//! (`smithy_query(query="doc",shape="PutLifecycleHookType",member="NotificationTargetARN")`), and
//! the message carries the `LifecycleActionToken` a client completes the action with — so a target
//! this service notifies by INVOKING it is handed that token inside the run, and the
//! `CompleteLifecycleAction` the run makes with it resolves the hold exactly as one made by any
//! other client: the result the callback carries decides what becomes of the instance, and the
//! spent token is afterwards refused.**
//!
//! Why it matters: the function at the end of a hook is the documented way to gate an instance
//! into or out of service, and the only thing it can do about the hold is call back. A run that
//! cannot reach Amazon EC2 Auto Scaling from inside the function leaves every hook-gated launch
//! and every hook-gated termination hanging on its own heartbeat, whatever the handler does.
//!
//! The rows differ along what the rule generalises over: the TRANSITION the hook holds
//! (launching, terminating), the RESULT the run's callback carries (`CONTINUE`, `ABANDON`) and the
//! group's own standing instruction for an abandoned termination (`TerminateHookAbandon` set to
//! `retain`) — so each row asserts the outcome the (transition, result) pair documents for the
//! very instance the function was handed. Every row reads that outcome back through
//! `DescribeAutoScalingGroups` and then presents the spent token to `CompleteLifecycleAction`,
//! asserting the service's own refusal.
//!
//! The group read, the per-instance wait and the states they are asserted against are the hold
//! harness [`crate::lifecycle_hook_execution`] owns; what is defined here is only what is about a
//! FUNCTION target — the deployed handler, the hold it reported, and the refusal a spent token
//! earns.
//!
//! Nothing here waits out a span: every wait polls for the CONDITION it is about — a function the
//! service reports `Active`, a hold the function reported, a state the group reports — never for a
//! duration.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::lifecycle_hook_execution::{
    poll_states, poll_until_state_of, refusal_of, set_capacity, ABANDON, CONTINUE, IN_SERVICE,
    LAUNCHING, TERMINATING, TERMINATING_RETAINED,
};
use crate::lifecycle_hook_lambda_notification_target::{
    delivered, emulator, given_function_running, given_permission, service_linked_role_arn,
    until_active, INVOKE_ACTION,
};
use crate::lifecycle_hooks::{create_group_with, put_hook};
use crate::support::{p, query};

/// The member that keeps the instance of an abandoned termination, and the value that keeps it:
/// "set to `retain` to move instances to a retained state"
/// (`RetentionTriggers$TerminateHookAbandon`).
const RETENTION_TRIGGER: &str = "InstanceLifecyclePolicy.RetentionTriggers.TerminateHookAbandon";
const RETAIN: &str = "retain";

/// A `HeartbeatTimeout` far longer than any row here runs for, so no row's outcome is the hook's
/// own deadline rather than the callback it is about ("the range is from 30 to 7200 seconds",
/// `PutLifecycleHookType$HeartbeatTimeout`).
const UNREACHED_HEARTBEAT: &str = "3600";

/// How long a wait gives a condition another service owes — a function becoming `Active`, an
/// asynchronous invocation, the handler's own log delivery — before calling it a failure, and how
/// often it looks again. Generous on purpose: nothing here is asserted about how fast the host
/// runs.
const CONDITION_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The handler every row deploys: it reports the hold it was handed into its own log group and
/// then COMPLETES the lifecycle action that hold names, with the result the function was deployed
/// with — the one thing a hook's target exists to do.
///
/// The result travels in the deployment package rather than in the event, because the event is the
/// service's own document: a row that wants `ABANDON` deploys a function that abandons.
const HANDLER_SOURCE: &str = r#"
import json

import boto3


def lambda_handler(event, context):
    print("DELIVERED:" + json.dumps(event))
    if event.get("Event") == "autoscaling:TEST_NOTIFICATION":
        return {"ok": True}
    boto3.client("autoscaling").complete_lifecycle_action(
        AutoScalingGroupName=event["AutoScalingGroupName"],
        LifecycleHookName=event["LifecycleHookName"],
        LifecycleActionToken=event["LifecycleActionToken"],
        LifecycleActionResult="__RESULT__",
    )
    return {"ok": True}
"#;

/// The whole message a callback naming a token no action of the group is held under is refused
/// with: fixed text and the token the request sent. Spelled out here rather than taken from the
/// crate, so the assertion does not take the handler's own word for the sentence.
///
/// THE ONE COPY for the suites that present a SPENT token
/// ([`crate::a_quiet_notified_hook_times_out_to_its_default_result`] presents the one a quiet
/// target was handed).
pub(crate) fn no_active_action_by_token(token: &str) -> String {
    format!("No active Lifecycle Action found with token {token}")
}

/// The same for a callback that addressed the INSTANCE instead.
fn no_active_action_by_instance(instance_id: &str) -> String {
    format!("No active Lifecycle Action found with instance ID {instance_id}")
}

/// One `CompleteLifecycleAction` carrying `CONTINUE` that must be REFUSED, answering its status
/// and the code and message of that refusal.
///
/// The accepted callback has its own writer in the hold harness
/// ([`crate::lifecycle_hook_execution::complete`]); what a row here needs is the refusal a spent
/// token earns, which that writer asserts against.
async fn refused_complete(
    router: &MultiServiceRouter,
    group: &str,
    hook: &str,
    address: &[(&str, &str)],
) -> (u16, String, String) {
    let mut params = vec![
        ("AutoScalingGroupName", group),
        ("LifecycleHookName", hook),
        ("LifecycleActionResult", CONTINUE),
    ];
    params.extend_from_slice(address);
    let (status, body) = query(router, "CompleteLifecycleAction", &params).await;
    let (code, message) = refusal_of(&body);
    (status, code, message)
}

/// Every hold the function `name` reported about `instance_id`, as the tokens it was handed:
/// the run prints the document it received, so what is read here is what the FUNCTION got.
async fn holds_reported(
    router: &MultiServiceRouter,
    name: &str,
    instance_id: Option<&str>,
) -> Vec<String> {
    delivered(router, name)
        .await
        .iter()
        .filter(|document| {
            instance_id.is_none_or(|wanted| {
                document.get("EC2InstanceId").and_then(|held| held.as_str()) == Some(wanted)
            })
        })
        .filter_map(|document| Some(document.get("LifecycleActionToken")?.as_str()?.to_string()))
        .collect()
}

/// Look until the function `name` reports a HOLD of its own, and answer that hold's token and the
/// instance it is about.
///
/// THE ONE COPY of that read for the suites whose hook names a FUNCTION: the run prints the
/// document it received, so what is read here is what the FUNCTION got
/// ([`crate::a_quiet_notified_hook_times_out_to_its_default_result`] reads the hold its own quiet
/// target was handed through this).
pub(crate) async fn until_held(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> (String, String) {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let held = delivered(router, name).await.iter().find_map(|document| {
            Some((
                document.get("LifecycleActionToken")?.as_str()?.to_string(),
                document.get("EC2InstanceId")?.as_str()?.to_string(),
            ))
        });
        if let Some(held) = held {
            return held;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the function {name:?} was never handed a hold of its own"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Look until the function `name` has been handed at least `wanted` holds about `instance_id`.
async fn until_holds_for(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    instance_id: &str,
    wanted: usize,
) {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let holds = holds_reported(router, name, Some(instance_id)).await;
        if holds.len() >= wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted} holds about {instance_id} to reach {name:?}, got \
             {holds:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// What one row holds, and what its callback must make of it.
struct Row {
    case: &'static str,
    /// The transition the row's hook holds.
    transition: &'static str,
    /// The result the deployed function completes the action with.
    result: &'static str,
    /// Whether the group keeps the instance of an abandoned termination.
    retains: bool,
    /// The state the group must report for the held instance once the callback has been made, or
    /// `None` when that instance leaves the group altogether.
    settles_at: Option<&'static str>,
}

/// RULE: the function a hook names is invoked with the hold, and the `CompleteLifecycleAction`
/// that run makes resolves it — the instance reaching the state the (transition, result) pair
/// documents, and the spent token afterwards naming no active action.
#[tokio::test]
async fn a_function_target_completes_the_action_it_was_handed() {
    let rows: &[Row] = &[
        Row {
            case: "a launch the function carries on",
            transition: LAUNCHING,
            result: CONTINUE,
            retains: false,
            settles_at: Some(IN_SERVICE),
        },
        Row {
            case: "a launch the function abandons, which never comes into service",
            transition: LAUNCHING,
            result: ABANDON,
            retains: false,
            settles_at: None,
        },
        Row {
            case: "a termination the function abandons under a group that retains it",
            transition: TERMINATING,
            result: ABANDON,
            retains: true,
            settles_at: Some(TERMINATING_RETAINED),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (router, _engine) = emulator();
        let group = format!("asg-hook-driven-{index}");
        let function = format!("hook-driven-fn-{index}");
        let hook = "driven";

        let retention: Vec<(String, String)> = if row.retains {
            vec![p(RETENTION_TRIGGER, RETAIN)]
        } else {
            Vec::new()
        };
        create_group_with(&router, &group, &retention).await;

        let arn = given_function_running(
            &router,
            case,
            &function,
            &HANDLER_SOURCE.replace("__RESULT__", row.result),
        )
        .await;
        given_permission(
            &router,
            case,
            &function,
            INVOKE_ACTION,
            &service_linked_role_arn(),
        )
        .await;
        until_active(&router, case, &function).await;

        // A TERMINATION is held on the way out, so the group needs a member before its hook can
        // hold one; a LAUNCH is held on the way in, so the hook goes in front of the capacity.
        if row.transition == TERMINATING {
            set_capacity(&router, case, &group, 1).await;
            poll_states(&router, case, &group, IN_SERVICE, 1).await;
        }

        let (status, code, message) = put_hook(
            &router,
            &group,
            hook,
            &[
                p("LifecycleTransition", row.transition),
                p("NotificationTargetARN", arn.clone()),
                p("HeartbeatTimeout", UNREACHED_HEARTBEAT),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the hook naming the function must be stored, got {status} {code:?}: \
             {message:?}"
        );

        set_capacity(
            &router,
            case,
            &group,
            i32::from(row.transition != TERMINATING),
        )
        .await;

        // The hold the FUNCTION was handed: the token its callback was made with, and the
        // instance that callback decides.
        let (token, instance_id) = until_held(&router, case, &function).await;

        // What the callback that run made became of that instance.
        poll_until_state_of(&router, case, &group, &instance_id, row.settles_at).await;

        // The spent token names no active action afterwards, whichever way the callback went: the
        // run consumed it.
        let (status, code, message) = refused_complete(
            &router,
            &group,
            hook,
            &[("LifecycleActionToken", token.as_str())],
        )
        .await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (
                400,
                "ValidationError",
                no_active_action_by_token(&token).as_str()
            ),
            "case {case:?}: the spent token must name no active action, got {status} {code:?}: \
             {message:?}"
        );

        if row.settles_at == Some(TERMINATING_RETAINED) {
            // A RETAINED instance is held by no action either, so a callback addressing the
            // instance is refused for the instance it named.
            let (status, code, message) = refused_complete(
                &router,
                &group,
                hook,
                &[("InstanceId", instance_id.as_str())],
            )
            .await;
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (
                    400,
                    "ValidationError",
                    no_active_action_by_instance(&instance_id).as_str()
                ),
                "case {case:?}: the retained instance must hold no active action, got {status} \
                 {code:?}: {message:?}"
            );
            // And nothing but a termination of the group starts a new action for it: that call is
            // served, the group's terminating hook holds the instance again, and the same function
            // is handed a SECOND hold about it — which, abandoned again, retains it again.
            let (status, body) = query(
                &router,
                "TerminateInstanceInAutoScalingGroup",
                &[
                    ("InstanceId", instance_id.as_str()),
                    ("ShouldDecrementDesiredCapacity", "false"),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the termination of the retained instance must be accepted, got \
                 {status} with {body:?}"
            );
            until_holds_for(&router, case, &function, &instance_id, 2).await;
            poll_until_state_of(
                &router,
                case,
                &group,
                &instance_id,
                Some(TERMINATING_RETAINED),
            )
            .await;
        }
    }
}
