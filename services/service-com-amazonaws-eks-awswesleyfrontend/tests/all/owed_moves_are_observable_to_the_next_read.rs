// SPDX-License-Identifier: CC0-1.0

//! The asynchronous moves of this service as a CLIENT meets them, with nothing driving
//! the clock: the calls a caller makes straight after an accepting one, on the wall clock
//! of the host the suite runs on.
//!
//! RULE: a status this service publishes as transitional — a node group or an add-on
//! `CREATING`, a node group `DELETING`, an insights refresh `IN_PROGRESS` — is a status a
//! CLIENT READS. The span the clock owes such a move therefore outlasts the call that
//! accepted it and the requests that caller makes next, so the read after the accepting
//! call reports the transitional status, the resource stays describable until the move is
//! made, and every state gate that status carries — a change to compute that has not
//! settled, a second change while one is running, a change to an add-on that is still
//! installing, a second refresh inside a running one — is answered to that caller rather
//! than to nobody. A move settled inside the accepting call publishes a create, a change
//! and a removal as instantaneous: a waiter, a CloudFormation handler or any gate that
//! waits for nodes to join passes instantly here and hangs against the real service, and
//! no client ever reads the refusals those statuses carry.
//!
//! This is the half the sibling suites cannot see: `asynchronous_control_plane_windows.rs`
//! and `nodegroup_lifecycle.rs` pin the same statuses and gates with the stored due
//! instant HELD past the settlement window, so they hold however short the span is, and
//! `addon_owed_move_spans.rs` pins the span as a duration. Every row here drives nothing
//! and holds nothing.
//!
//! The rows differ along what the rule generalises over: WHICH resource the move belongs
//! to and which move it is (a node group's creation and its removal, an add-on's install,
//! an insights refresh), which call the status gates, and — for the concurrency rule — HOW
//! MANY writers arrive at once.
//!
//! Nothing here sleeps for a span or asserts on elapsed time: the transitional status is
//! read by CALLING, and every settled state is reached by LOOKING AGAIN until it holds or
//! a generous deadline passes ([`read_until`]).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::addon_lifecycle::{create_addon, describe_addon};
use crate::nodegroup_lifecycle::{
    create_cluster, create_nodegroup_in, describe_nodegroup, minimal_request as nodegroup_request,
};
use crate::wire::{call, emulator, encode_label, error_code, read_until, Answer};

/// The Region every request of this suite is signed for — the shared helpers' own.
const REGION: &str = "us-west-2";

/// The add-on every row installs: one of the Amazon EKS-managed add-ons the catalog
/// publishes for every cluster version this emulator offers.
const ADDON: &str = "vpc-cni";

// ---------------------------------------------------------------------------
// The routes this suite drives, beside the ones the slice suites already expose
// (`create_cluster`, `create_nodegroup_in`, `describe_nodegroup`, `create_addon`,
// `describe_addon`).
// ---------------------------------------------------------------------------

async fn delete_nodegroup(router: &MultiServiceRouter, cluster: &str, nodegroup: &str) -> Answer {
    call(
        router,
        REGION,
        "DELETE",
        &format!(
            "/clusters/{}/node-groups/{}",
            encode_label(cluster),
            encode_label(nodegroup)
        ),
        "",
    )
    .await
}

async fn update_nodegroup_config(
    router: &MultiServiceRouter,
    cluster: &str,
    nodegroup: &str,
    body: &Value,
) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!(
            "/clusters/{}/node-groups/{}/update-config",
            encode_label(cluster),
            encode_label(nodegroup)
        ),
        &body.to_string(),
    )
    .await
}

async fn update_addon(router: &MultiServiceRouter, cluster: &str, body: &Value) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!(
            "/clusters/{}/addons/{}/update",
            encode_label(cluster),
            encode_label(ADDON)
        ),
        &body.to_string(),
    )
    .await
}

async fn start_refresh(router: &MultiServiceRouter, cluster: &str) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!("/clusters/{}/insights-refresh", encode_label(cluster)),
        "",
    )
    .await
}

async fn describe_refresh(router: &MultiServiceRouter, cluster: &str) -> Answer {
    call(
        router,
        REGION,
        "GET",
        &format!("/clusters/{}/insights-refresh", encode_label(cluster)),
        "",
    )
    .await
}

/// A node group of `cluster`, polled until the clock has owed it `ACTIVE`: what a row
/// that changes or removes compute needs before it starts.
async fn active_nodegroup(router: &MultiServiceRouter, case: &str, cluster: &str, name: &str) {
    let created = create_nodegroup_in(router, REGION, cluster, &nodegroup_request(name)).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: setup CreateNodegroup must be accepted, got {created:?}"
    );
    read_until(
        case,
        "the node group to reach ACTIVE",
        || describe_nodegroup(router, cluster, name),
        |answer| answer.body["nodegroup"]["status"] == json!("ACTIVE"),
    )
    .await;
}

/// Which accepted move a row of the first table observes.
#[derive(Clone, Copy, Debug)]
enum Move {
    /// `CreateNodegroup`, which the node group reports `CREATING` for.
    NodegroupCreate,
    /// `DeleteNodegroup`, which the node group reports `DELETING` for until it is gone.
    NodegroupRemoval,
    /// `CreateAddon`, which the add-on reports `CREATING` for.
    AddonInstall,
    /// `StartInsightsRefresh`, which the refresh reports `IN_PROGRESS` for.
    InsightsRefresh,
}

/// The status `answer` reports for the resource the move belongs to, wherever that
/// operation's output carries it.
fn reported_status(owed: Move, answer: &Answer) -> Value {
    match owed {
        Move::NodegroupCreate | Move::NodegroupRemoval => answer.body["nodegroup"]["status"].clone(),
        Move::AddonInstall => answer.body["addon"]["status"].clone(),
        Move::InsightsRefresh => answer.body["status"].clone(),
    }
}

// ---------------------------------------------------------------------------
// RULE: the call a client makes straight after the accepting one reads the
// TRANSITIONAL status, because the move is owed at an instant that call arrives
// before — and the move is still made, reached by looking again.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_read_after_an_accepting_call_reports_the_transitional_status() {
    // The rows: the move, the status the accepting call and the read after it both
    // report, and the statuses the clock may settle it in (empty for a removal, which
    // leaves no resource behind; an install settles in whichever SETTLED status its
    // workload earns, which is a rule of its own suite rather than of this one).
    let rows: [(&str, Move, &str, &[&str]); 4] = [
        (
            "a node group being created",
            Move::NodegroupCreate,
            "CREATING",
            &["ACTIVE"],
        ),
        (
            "a node group being removed",
            Move::NodegroupRemoval,
            "DELETING",
            &[],
        ),
        (
            "an add-on being installed",
            Move::AddonInstall,
            "CREATING",
            &["ACTIVE", "DEGRADED"],
        ),
        (
            "an insights refresh that is running",
            Move::InsightsRefresh,
            "IN_PROGRESS",
            &["COMPLETED"],
        ),
    ];

    for (case, owed, transitional, settles_in) in rows {
        let router = emulator();
        let cluster = "owed-moves-are-observable";
        create_cluster(&router, cluster).await;
        let nodegroup = "workers";

        // The accepting call, and the read THE SAME CLIENT makes next. Nothing holds a
        // due instant and nothing waits: the read is made as soon as the accepting call
        // has been answered, which is the earliest a client can make it.
        let (accepted, read_back): (Answer, Answer) = match owed {
            Move::NodegroupCreate => {
                let accepted =
                    create_nodegroup_in(&router, REGION, cluster, &nodegroup_request(nodegroup))
                        .await;
                let read_back = describe_nodegroup(&router, cluster, nodegroup).await;
                (accepted, read_back)
            }
            Move::NodegroupRemoval => {
                active_nodegroup(&router, case, cluster, nodegroup).await;
                let accepted = delete_nodegroup(&router, cluster, nodegroup).await;
                let read_back = describe_nodegroup(&router, cluster, nodegroup).await;
                (accepted, read_back)
            }
            Move::AddonInstall => {
                let accepted = create_addon(&router, cluster, &json!({ "addonName": ADDON })).await;
                let read_back = describe_addon(&router, cluster, ADDON).await;
                (accepted, read_back)
            }
            Move::InsightsRefresh => {
                let accepted = start_refresh(&router, cluster).await;
                let read_back = describe_refresh(&router, cluster).await;
                (accepted, read_back)
            }
        };

        assert_eq!(
            accepted.status, 200,
            "case {case:?}: the call that starts the move must be accepted, got {accepted:?}"
        );
        assert_eq!(
            reported_status(owed, &accepted),
            json!(transitional),
            "case {case:?}: the accepting call reports the move running, got {accepted:?}"
        );
        assert_eq!(
            read_back.status, 200,
            "case {case:?}: the resource stays describable while the move runs, got \
             {read_back:?}"
        );
        assert_eq!(
            reported_status(owed, &read_back),
            json!(transitional),
            "case {case:?}: expected the read after the accepting call to report \
             {transitional:?}, got {read_back:?}"
        );

        // A refresh that is running has not ended, so it reports no `endedAt` yet —
        // the member a client tells a finished analysis by.
        if let Move::InsightsRefresh = owed {
            assert!(
                read_back
                    .body
                    .get("endedAt")
                    .is_none_or(serde_json::Value::is_null),
                "case {case:?}: a refresh that is still running reports no endedAt, got \
                 {read_back:?}"
            );
        }

        // And the move IS made: the clock owes it, nothing sleeps for it, and the state
        // it settles in is reached by looking again.
        let settled = read_until(
            case,
            "the clock to make the move it owed",
            || async {
                match owed {
                    Move::NodegroupCreate | Move::NodegroupRemoval => {
                        describe_nodegroup(&router, cluster, nodegroup).await
                    }
                    Move::AddonInstall => describe_addon(&router, cluster, ADDON).await,
                    Move::InsightsRefresh => describe_refresh(&router, cluster).await,
                }
            },
            |answer| match settles_in.is_empty() {
                true => answer.status == 404,
                false => {
                    answer.status == 200
                        && settles_in
                            .iter()
                            .any(|status| reported_status(owed, answer) == json!(status))
                }
            },
        )
        .await;
        match settles_in.is_empty() {
            true => assert_eq!(
                (settled.status, error_code(&settled).as_str()),
                (404, "ResourceNotFoundException"),
                "case {case:?}: expected the removal to finish, got {settled:?}"
            ),
            false => assert!(
                settles_in
                    .iter()
                    .any(|status| reported_status(owed, &settled) == json!(status)),
                "case {case:?}: expected the move to settle in one of {settles_in:?}, got \
                 {settled:?}"
            ),
        }
    }
}

// ---------------------------------------------------------------------------
// RULE: every state gate a transitional status carries is answered to the caller
// that made the accepting call, with no due instant held: the call the status
// gates is refused for as long as the clock owes the move.
// ---------------------------------------------------------------------------

/// Which gate a row of this table reads.
#[derive(Clone, Copy, Debug)]
enum Gate {
    /// A change to compute that has not finished being created.
    ChangeToACreatingNodegroup,
    /// A change to an add-on that has not finished installing.
    ChangeToACreatingAddon,
    /// A second refresh of insights that are already being refreshed.
    SecondRefreshInsideARunningOne,
}

#[tokio::test]
async fn the_gates_a_transitional_status_carries_are_answered_to_the_next_caller() {
    // The rows: the gate, the HTTP status and error code the API models for it, and
    // whether the refusal names the status it found.
    let rows: [(&str, Gate, u16, &str); 3] = [
        (
            "UpdateNodegroupConfig against a node group that is still being created",
            Gate::ChangeToACreatingNodegroup,
            400,
            "InvalidRequestException",
        ),
        (
            "UpdateAddon against an add-on that is still installing",
            Gate::ChangeToACreatingAddon,
            409,
            "ResourceInUseException",
        ),
        (
            "StartInsightsRefresh inside a refresh that is already running",
            Gate::SecondRefreshInsideARunningOne,
            400,
            "InvalidRequestException",
        ),
    ];

    for (case, gate, status, code) in rows {
        let router = emulator();
        let cluster = "transitional-status-gates";
        create_cluster(&router, cluster).await;
        let nodegroup = "workers";

        let refused = match gate {
            Gate::ChangeToACreatingNodegroup => {
                let created =
                    create_nodegroup_in(&router, REGION, cluster, &nodegroup_request(nodegroup))
                        .await;
                assert_eq!(
                    created.status, 200,
                    "case {case:?}: setup CreateNodegroup must be accepted, got {created:?}"
                );
                update_nodegroup_config(
                    &router,
                    cluster,
                    nodegroup,
                    &json!({ "scalingConfig": { "minSize": 1, "maxSize": 4, "desiredSize": 3 } }),
                )
                .await
            }
            Gate::ChangeToACreatingAddon => {
                let created = create_addon(&router, cluster, &json!({ "addonName": ADDON })).await;
                assert_eq!(
                    created.status, 200,
                    "case {case:?}: setup CreateAddon must be accepted, got {created:?}"
                );
                update_addon(&router, cluster, &json!({ "resolveConflicts": "OVERWRITE" })).await
            }
            Gate::SecondRefreshInsideARunningOne => {
                let started = start_refresh(&router, cluster).await;
                assert_eq!(
                    started.status, 200,
                    "case {case:?}: setup StartInsightsRefresh must be accepted, got {started:?}"
                );
                start_refresh(&router, cluster).await
            }
        };

        assert_eq!(
            (refused.status, error_code(&refused).as_str()),
            (status, code),
            "case {case:?}: expected the gate the transitional status carries, got {refused:?}"
        );

        // The refusal a change to an installing add-on earns names the add-on and the
        // status it is in, as Amazon EKS words it. The sentence is WRITTEN OUT rather than
        // read from the service's own helper, so a change to the wording cannot keep this
        // assertion green; only the add-on's name comes from the row.
        if let Gate::ChangeToACreatingAddon = gate {
            assert_eq!(
                refused.message(),
                format!("Addon {ADDON} cannot be updated as it is currently in CREATING state"),
                "case {case:?}: expected the sentence the API states for an add-on that has \
                 not settled, got {:?}",
                refused.message()
            );
        }

        // The gate is a WINDOW, not a verdict on the request: once the clock has made the
        // move, the same call is accepted.
        if let Gate::ChangeToACreatingNodegroup = gate {
            read_until(
                case,
                "the node group to reach ACTIVE",
                || describe_nodegroup(&router, cluster, nodegroup),
                |answer| answer.body["nodegroup"]["status"] == json!("ACTIVE"),
            )
            .await;
            let accepted = update_nodegroup_config(
                &router,
                cluster,
                nodegroup,
                &json!({ "scalingConfig": { "minSize": 1, "maxSize": 4, "desiredSize": 3 } }),
            )
            .await;
            assert_eq!(
                accepted.status, 200,
                "case {case:?}: the same change is accepted once the move is made, got \
                 {accepted:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE: one node group takes ONE update at a time — however many writers arrive
// together, exactly one is accepted and the rest are refused the 409 the operation
// models, because the update the accepted one started is still running when they
// are read.
// ---------------------------------------------------------------------------

/// Calls sent CONCURRENTLY, each its own task so they really do overlap, with nothing
/// holding a due instant: the update the accepted writer started is still running when
/// the others are read, which is the whole of why they are refused.
///
/// The rows differ along how many writers race: two, as a retrying client sends, and four
/// and eight, which is the same rule with more losers.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_changes_to_one_nodegroup_admit_exactly_one() {
    for writers in [2_usize, 4, 8] {
        let case = format!("{writers} simultaneous UpdateNodegroupConfig calls");
        let router = Arc::new(emulator());
        let cluster = "concurrent-nodegroup-changes";
        create_cluster(&router, cluster).await;
        let nodegroup = "workers";
        active_nodegroup(&router, &case, cluster, nodegroup).await;

        // Each writer asks for a different size inside the same bounds, so no two are the
        // same request, every one of them is a request the node group could take, and
        // none carries a `clientRequestToken`: an absorbed retry is not a second writer.
        let mut racing = Vec::new();
        for index in 0..writers {
            let router = Arc::clone(&router);
            racing.push(tokio::spawn(async move {
                update_nodegroup_config(
                    &router,
                    cluster,
                    nodegroup,
                    &json!({
                        "scalingConfig": {
                            "minSize": 1,
                            "maxSize": 16,
                            "desiredSize": 1 + index,
                        }
                    }),
                )
                .await
            }));
        }
        let mut answers = Vec::new();
        for racer in racing {
            answers.push(racer.await.expect("a racing change must answer"));
        }

        let accepted: Vec<&Answer> = answers
            .iter()
            .filter(|answer| answer.status == 200)
            .collect();
        let codes: Vec<String> = answers
            .iter()
            .filter(|answer| answer.status != 200)
            .map(error_code)
            .collect();
        assert_eq!(
            accepted.len(),
            1,
            "case {case:?}: exactly one concurrent change may be accepted, got {} accepted \
             with {codes:?}",
            accepted.len()
        );
        assert!(
            codes.iter().all(|code| code == "ResourceInUseException"),
            "case {case:?}: every writer that lost is refused the conflict the operation \
             models, got {codes:?}"
        );
    }
}
