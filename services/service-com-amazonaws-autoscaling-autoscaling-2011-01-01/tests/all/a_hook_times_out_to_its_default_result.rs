// SPDX-License-Identifier: CC0-1.0

//! What becomes of a held instance when NOBODY calls back: the hook's own heartbeat runs out and
//! the hook applies its `DefaultResult` itself.
//!
//! The RULE under test: **`HeartbeatTimeout` is "the maximum time, in seconds, that can elapse
//! before the lifecycle hook times out. If the lifecycle hook times out, Amazon EC2 Auto Scaling
//! performs the action that you specified in the DefaultResult property"
//! (`smithy_query(query="doc",shape="LifecycleHook",member="HeartbeatTimeout")`) — so a wait no
//! callback ends is ended by the CLOCK at that deadline, with no further call from anybody, and
//! what the instance then does is what the hook's own `DefaultResult` says: a launch that carries
//! on comes into service, and one that is abandoned never does.**
//!
//! Why it matters: without it every hook is an indefinite hold. A client whose target is down,
//! slow or simply quiet never recovers, where the real service self-heals at the heartbeat — and
//! a group that gates its launches behind such a hook never delivers the capacity it was asked
//! for.
//!
//! The two tests differ along what the rule generalises over: the `DefaultResult` the hook states,
//! which is the one thing that decides the outcome. Each states the SHORTEST heartbeat the range
//! publishes, so what crosses the deadline is the service's OWN clock rather than a stored instant
//! a test moved — the hold harness's `time_out_every_hold` drives that instant where a row is
//! about something else, and nothing here drives it. The suite is therefore deliberately slow:
//! each test waits out the 30 seconds the published range floors a heartbeat at, looking for the
//! CONDITION — a state the group reports — with a budget generously past it, never for a span.
//!
//! The group read and the states are the hold harness [`crate::lifecycle_hook_execution`] owns;
//! the one thing defined here is a wait whose budget OUTLASTS the hook's own deadline, which that
//! harness's own waiter (bounded by a deadline shorter than this heartbeat) cannot give a row
//! that is about the deadline itself.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::lifecycle_hook_execution::{
    set_capacity, state_of, ABANDON, CONTINUE, IN_SERVICE, LAUNCHING, PENDING_WAIT,
};
use crate::lifecycle_hooks::create_group;
use crate::support::{emulator, query};

/// The shortest `HeartbeatTimeout` the member publishes ("the range is from 30 to 7200 seconds",
/// `PutLifecycleHookType$HeartbeatTimeout`), which is the deadline these tests cross.
pub(crate) const SHORTEST_HEARTBEAT: &str = "30";

/// How long a wait gives the condition it is about before calling it a failure: generously more
/// than the deadline the hook states, so nothing here is asserted about how fast the host runs.
const PAST_THE_DEADLINE: Duration = Duration::from_secs(120);

/// How often it looks again while waiting.
pub(crate) const LOOK_AGAIN: Duration = Duration::from_millis(250);

/// Look until the group reports `instance_id` in the state `wanted` — or, for `None`, reports it
/// no more — allowing for the whole of the hook's own deadline to pass first.
///
/// THE ONE COPY of that wait for the suites about the DEADLINE itself: the hold harness's own
/// waiter is bounded by a deadline SHORTER than this heartbeat, so a row about what the heartbeat
/// does cannot use it ([`crate::a_quiet_notified_hook_times_out_to_its_default_result`] drives this
/// one beside the rows here).
pub(crate) async fn until_past_the_deadline(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    instance_id: &str,
    wanted: Option<&str>,
) {
    let deadline = Instant::now() + PAST_THE_DEADLINE;
    loop {
        let held = state_of(router, case, group, instance_id).await;
        if held.as_deref() == wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {group:?} to report {instance_id} as {wanted:?}, got {held:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// A group whose launching hook states `default_result` and the shortest heartbeat the range
/// publishes, with one instance asked for and nothing to complete the action it is held by.
///
/// Answers the router and the id of the instance the hook is holding, read back through
/// `DescribeAutoScalingGroups`, so each test starts from a hold a client can see.
async fn given_a_held_launch(
    case: &str,
    group: &str,
    default_result: &str,
) -> (MultiServiceRouter, String) {
    let (router, _engine) = emulator();
    create_group(&router, group).await;
    let (status, body) = query(
        &router,
        "PutLifecycleHook",
        &[
            ("AutoScalingGroupName", group),
            ("LifecycleHookName", "quiet"),
            ("LifecycleTransition", LAUNCHING),
            ("DefaultResult", default_result),
            ("HeartbeatTimeout", SHORTEST_HEARTBEAT),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the hook must be stored, got {status} with {body:?}"
    );
    set_capacity(&router, case, group, 1).await;
    let held = crate::lifecycle_hook_execution::poll_states(&router, case, group, PENDING_WAIT, 1)
        .await
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the hook must hold the launch it was put for"));
    (router, held)
}

/// RULE, for a hook that defaults to carrying on: the wait nobody ended is ended by the hook's own
/// heartbeat, and the launch it was holding proceeds into service.
#[tokio::test]
async fn an_elapsed_heartbeat_continues_the_launch_it_defaults_to_continuing() {
    let case = "the hook carries the launch on";
    let group = "asg-heartbeat-continue";
    let (router, held) = given_a_held_launch(case, group, CONTINUE).await;
    // Nothing completes the action: the deadline the hook stated is the whole of what ends the
    // wait, and the group then reports the very instance it was holding in service.
    until_past_the_deadline(&router, case, group, &held, Some(IN_SERVICE)).await;
}

/// RULE, for a hook that defaults to abandoning: the same deadline gives the instance back, so the
/// launch it was holding never comes into service at all.
#[tokio::test]
async fn an_elapsed_heartbeat_abandons_the_launch_it_defaults_to_abandoning() {
    let case = "the hook abandons the launch";
    let group = "asg-heartbeat-abandon";
    let (router, held) = given_a_held_launch(case, group, ABANDON).await;
    // The abandoned instance leaves the group; the capacity it was launched for stays owed, so
    // the group goes on launching for it — what this asserts is that THIS instance is gone.
    until_past_the_deadline(&router, case, group, &held, None).await;
}
