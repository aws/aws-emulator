// SPDX-License-Identifier: CC0-1.0

//! A hook whose notification target is a function that NEVER CALLS BACK: the hold it took is
//! ended by the hook's own heartbeat, and the token that run was handed is spent with it.
//!
//! The RULE under test: **`HeartbeatTimeout` is "the maximum time, in seconds, that can elapse
//! before the lifecycle hook times out. If the lifecycle hook times out, Amazon EC2 Auto Scaling
//! performs the action that you specified in the DefaultResult property"
//! (`smithy_query(query="doc",shape="LifecycleHook",member="HeartbeatTimeout")`) — so a wait no
//! callback ends is ended by the CLOCK at that deadline whatever the hook's target DID with the
//! message it was handed, the hook's own `DefaultResult` decides what becomes of the instance, and
//! the action is then over: the `LifecycleActionToken` the target was handed names no active
//! action, so a `CompleteLifecycleAction` carrying it is refused HTTP 400 `ValidationError` and
//! the group's membership is unchanged by that refusal.**
//!
//! Why it matters: the whole point of the pair `NotificationTargetARN` + `HeartbeatTimeout` is
//! that a target which is down, throttled, mis-permissioned or simply QUIET cannot wedge a
//! scale-out — "if you finish before the timeout period ends, send a callback by using the
//! CompleteLifecycleAction API call"
//! (`smithy_query(query="operation",operation="CompleteLifecycleAction")`), and a target that
//! never finishes is exactly what the deadline exists for. Without it a group that gates its
//! launches behind such a hook never delivers the capacity it was asked for, and the difference
//! between `DefaultResult=CONTINUE` and `ABANDON` is unobservable because neither branch is taken.
//!
//! What this suite adds beside [`crate::a_hook_times_out_to_its_default_result`], which drives the
//! same deadline for a hook standing with NO target at all: the target DIMENSION — a hook standing
//! with a function target that is really invoked with the hold and really does nothing about it —
//! and what the spent token then earns. The rows differ along the one thing that decides the
//! outcome, the `DefaultResult` the hook states, and each asserts the outcome that result
//! documents for the very instance the function was handed, the spent token's refusal, and (for
//! the launch that carried on) the launch activity ending `Successful`.
//!
//! Nothing is re-declared here that a harness of this crate already owns: the group, the hook, the
//! deployed function and the readers come from [`crate::lifecycle_hook_execution`] and
//! [`crate::lifecycle_hook_lambda_notification_target`], the hold the FUNCTION was handed from
//! [`crate::lifecycle_hook_function_target_drives_the_hold`] and the wait that outlasts the hook's
//! own deadline from [`crate::a_hook_times_out_to_its_default_result`]. What is defined here is the
//! quiet handler, the activity reader and the rows. Nothing here sleeps for a span: every wait
//! polls for the CONDITION it is about with a budget generously past that deadline, and nothing
//! asserts on elapsed time.

use std::time::Instant;

use smithy_server_runtime::MultiServiceRouter;

use crate::a_hook_times_out_to_its_default_result::{
    until_past_the_deadline, LOOK_AGAIN, SHORTEST_HEARTBEAT,
};
use crate::lifecycle_hook_execution::{
    poll_states, refusal_of, set_capacity, state_of, ABANDON, CONTINUE, IN_SERVICE, LAUNCHING,
    PENDING_WAIT,
};
use crate::lifecycle_hook_function_target_drives_the_hold::{no_active_action_by_token, until_held};
use crate::lifecycle_hook_lambda_notification_target::{
    emulator, given_function_running, given_permission, service_linked_role_arn, until_active,
    INVOKE_ACTION,
};
use crate::lifecycle_hooks::{create_group, put_hook};
use crate::support::{list_members, p, query, tag_value, CONDITION_DEADLINE};

/// The terminal `StatusCode` a scaling activity that carried through ends in
/// (`Activity$StatusCode`, whose value this suite spells out rather than imports).
const SUCCESSFUL: &str = "Successful";

/// What the activity of a LAUNCH describes itself as, as the group words it
/// ("Launching a new EC2 instance: <id>"), which is how one row's activity is told from the
/// group's others.
const LAUNCH_DESCRIPTION: &str = "Launching a new";

/// The handler every row deploys: it prints the WHOLE event it was handed and returns. It never
/// calls `CompleteLifecycleAction` and never records a heartbeat — the quiet target the deadline
/// exists for.
const QUIET_HANDLER: &str = r#"
import json


def lambda_handler(event, context):
    print("DELIVERED:" + json.dumps(event))
    return {"ok": True}
"#;

/// The `StatusCode` of the activity the group recorded for the launch of `instance_id`, or `None`
/// when it records no launch activity naming that instance.
async fn launch_activity_status(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    instance_id: &str,
) -> Option<String> {
    let (status, body) = query(
        router,
        "DescribeScalingActivities",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the activity log of {group:?} must be readable, got {status} with {body:?}"
    );
    list_members(&body, "Activities")
        .into_iter()
        .find(|member| member.contains(instance_id) && member.contains(LAUNCH_DESCRIPTION))
        .map(|member| tag_value(member, "StatusCode"))
}

/// Look until the group's activity for the launch of `instance_id` has settled in `wanted`.
async fn until_activity_settles(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    instance_id: &str,
    wanted: &str,
) {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let reported = launch_activity_status(router, case, group, instance_id).await;
        if reported.as_deref() == Some(wanted) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the launch activity of {instance_id} to end {wanted:?}, got \
             {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// A group whose launching hook states the shortest heartbeat the range publishes,
/// `default_result` and a FUNCTION target that only logs what it is handed — with one instance
/// asked for.
///
/// Answers the router, the token the function was handed and the instance that hold is about, so
/// each row starts from a hold its own target has seen and done nothing about. The group's own
/// report of the hold is read FIRST, because it is a fact of the call that launched the instance,
/// and the function's report of it afterwards: the delivery is another service's work, and a host
/// slow enough to deliver it late must not make the precondition fail.
async fn given_a_quiet_function_holds_the_launch(
    case: &str,
    group: &str,
    function: &str,
    default_result: &str,
) -> (MultiServiceRouter, String, String) {
    let (router, _engine) = emulator();
    create_group(&router, group).await;
    let arn = given_function_running(&router, case, function, QUIET_HANDLER).await;
    given_permission(
        &router,
        case,
        function,
        INVOKE_ACTION,
        &service_linked_role_arn(),
    )
    .await;
    until_active(&router, case, function).await;

    let (status, code, message) = put_hook(
        &router,
        group,
        "quiet",
        &[
            p("LifecycleTransition", LAUNCHING),
            p("NotificationTargetARN", arn),
            p("HeartbeatTimeout", SHORTEST_HEARTBEAT),
            p("DefaultResult", default_result),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the hook naming the function must be stored, got {status} {code:?}: \
         {message:?}"
    );

    set_capacity(&router, case, group, 1).await;
    let instance_id = poll_states(&router, case, group, PENDING_WAIT, 1)
        .await
        .first()
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the hook must hold the launch its target is quiet about")
        });
    // The hold the FUNCTION was handed, read out of its own log group: the token that run could
    // have completed the action with and did not.
    let (token, notified) = until_held(&router, case, function).await;
    assert_eq!(
        notified, instance_id,
        "case {case:?}: the function must be handed the hold of the instance the group parked, \
         got {notified:?}"
    );
    (router, token, instance_id)
}

/// One `CompleteLifecycleAction` carrying the spent token, answered with its status and the code
/// and message of the refusal it earns.
async fn completing_with(
    router: &MultiServiceRouter,
    group: &str,
    token: &str,
) -> (u16, String, String) {
    let (status, body) = query(
        router,
        "CompleteLifecycleAction",
        &[
            ("AutoScalingGroupName", group),
            ("LifecycleHookName", "quiet"),
            ("LifecycleActionToken", token),
            ("LifecycleActionResult", ABANDON),
        ],
    )
    .await;
    let (code, message) = refusal_of(&body);
    (status, code, message)
}

/// RULE, for a quiet function target under a hook that defaults to carrying on: the deadline the
/// hook stated admits the very instance the function was handed — the group reports it in service
/// and its launch activity ends `Successful` — and the token that run never used names no active
/// action afterwards.
#[tokio::test]
async fn a_quiet_function_targets_hold_is_continued_by_the_heartbeat() {
    let case = "the hook carries the launch on";
    let group = "asg-quiet-target-continue";
    let (router, token, instance_id) =
        given_a_quiet_function_holds_the_launch(case, group, "quiet-continue-fn", CONTINUE).await;

    // Nothing completes the action and nothing heartbeats it: the deadline the hook stated is the
    // whole of what ends the wait, and the group then reports the very instance it was holding in
    // service — an admission, not a replacement.
    until_past_the_deadline(&router, case, group, &instance_id, Some(IN_SERVICE)).await;
    until_activity_settles(&router, case, group, &instance_id, SUCCESSFUL).await;

    let (status, code, message) = completing_with(&router, group, &token).await;
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (
            400,
            "ValidationError",
            no_active_action_by_token(&token).as_str()
        ),
        "case {case:?}: the token the run never used must name no active action, got {status} \
         {code:?}: {message:?}"
    );
    // And that refusal moved nothing: the instance the deadline admitted is still a member in
    // service.
    let after = state_of(&router, case, group, &instance_id).await;
    assert_eq!(
        after.as_deref(),
        Some(IN_SERVICE),
        "case {case:?}: the refusal must leave {instance_id} in service, got {after:?}"
    );
}

/// RULE, for the same quiet target under a hook that defaults to abandoning: the same deadline
/// gives the instance back, so the launch it was holding never comes into service at all — and
/// its token is spent just the same.
#[tokio::test]
async fn a_quiet_function_targets_hold_is_abandoned_by_the_heartbeat() {
    let case = "the hook abandons the launch";
    let group = "asg-quiet-target-abandon";
    let (router, token, instance_id) =
        given_a_quiet_function_holds_the_launch(case, group, "quiet-abandon-fn", ABANDON).await;

    // The abandoned instance leaves the group; the capacity it was launched for stays owed, so the
    // group goes on launching for it — what this asserts is that THIS instance is gone.
    until_past_the_deadline(&router, case, group, &instance_id, None).await;

    let (status, code, message) = completing_with(&router, group, &token).await;
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (
            400,
            "ValidationError",
            no_active_action_by_token(&token).as_str()
        ),
        "case {case:?}: the token the run never used must name no active action, got {status} \
         {code:?}: {message:?}"
    );
}
