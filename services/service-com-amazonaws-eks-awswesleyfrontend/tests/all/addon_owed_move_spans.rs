// SPDX-License-Identifier: CC0-1.0

//! The SPAN an accepted asynchronous move of an add-on reports its transitional status
//! for, driven over the wire through the same `MultiServiceRouter` the production binary
//! mounts.
//!
//! RULE: every move this service's clock owes an add-on falls due ONE settlement span
//! after the call that accepted it, not inside that call — so the calls a client makes
//! straight after the accepting one still read the transitional status
//! (`CREATING`/`UPDATING`/`DELETING`) that call answered with, still find the add-on
//! listed, and are still answered the state refusal that span carries. A span the next
//! request outruns reports a status no client can ever read.
//!
//! The suite asserts that rule over a TABLE of the three moves an add-on can be in
//! (install, change, removal), which is what the rule generalises over: each row makes
//! the accepting call, then — with NO wait of any kind — reads the add-on back, lists the
//! cluster's add-ons and makes the call that span refuses, and finally drives the stored
//! due instant into the past to show the span is what the move was waiting on. Nothing
//! here asserts on the wall clock and nothing sleeps for a span: every settled state is
//! reached by holding the clock or by LOOKING AGAIN.
//!
//! The request harness (`Answer`, `emulator_with_engine`, `call`, `encode_label`) is the
//! one every suite in this crate shares, from `tests/all/wire.rs`; the cluster, node
//! group, install, read-back and removal are the helpers the add-on and cluster suites
//! already expose.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_eks_awswesleyfrontend::state::{
    addon_not_updatable_message, ComAmazonawsEksAwswesleyfrontendState,
    DRIVEN_MOVE_SETTLEMENT_DELAY, OWED_MOVE_SETTLEMENT_WINDOW, UPDATE_COMPLETION_DELAY,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::addon_deletion::delete_addon;
use crate::addon_lifecycle::{create_addon, describe_addon};
use crate::addon_update::hold_addon_update;
use crate::cluster_lifecycle::{create as create_cluster, describe_when_active, minimal_request};
use crate::nodegroup_lifecycle::{create_nodegroup_in, minimal_request as nodegroup_request};
use crate::wire::{call, emulator_with_engine, encode_label, error_code, read_until, Answer};

/// The Region every request of this suite is signed for — the shared helpers' own.
const REGION: &str = "us-west-2";

/// The add-on every row installs: one of the Amazon EKS-managed add-ons the catalog
/// publishes for any cluster version.
const ADDON: &str = "vpc-cni";

/// An IAM role ARN of the form the add-on members that take one want, so the row that
/// changes an add-on has a change to ask for.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AddonRole";

/// Which accepted call a row makes, which is what the table spans.
#[derive(Clone, Copy, Debug)]
enum Accepted {
    /// `CreateAddon` — the install, which the add-on reports `CREATING` for.
    Install,
    /// `UpdateAddon` — the change, which the add-on reports `UPDATING` for.
    Change,
    /// `DeleteAddon` — the removal, which the add-on reports `DELETING` for.
    Removal,
}

/// What the refusal the span carries has to say.
#[derive(Debug)]
enum Says {
    /// The whole sentence, verbatim.
    Exactly(String),
    /// A sentence that names this value — the update already in progress.
    Naming(String),
}

/// One cluster with compute, so an add-on installed on it has somewhere to place the
/// replicas of its workload and its install settles running rather than degraded.
///
/// The cluster's own move is waited for by LOOKING AGAIN, never by waiting out a span.
async fn cluster_with_compute(router: &MultiServiceRouter, name: &str) {
    let created = create_cluster(router, &minimal_request(name)).await;
    assert_eq!(
        created.status, 200,
        "setup CreateCluster {name:?}: got {created:?}"
    );
    let active = describe_when_active(router, name).await;
    assert_eq!(
        active.cluster()["status"],
        serde_json::json!("ACTIVE"),
        "setup: the cluster {name:?} must reach ACTIVE, got {active:?}"
    );
    let nodes = create_nodegroup_in(router, REGION, name, &nodegroup_request("nodes")).await;
    assert_eq!(
        nodes.status, 200,
        "setup CreateNodegroup on {name:?}: got {nodes:?}"
    );
}

/// `UpdateAddon` for one add-on of `cluster`.
async fn update_addon(
    router: &MultiServiceRouter,
    cluster: &str,
    body: &serde_json::Value,
) -> Answer {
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

/// The change the row that updates an add-on asks for.
fn change() -> serde_json::Value {
    serde_json::json!({ "serviceAccountRoleArn": ROLE_ARN })
}

/// The add-on names `ListAddons` reports for `cluster`.
async fn listed_addons(router: &MultiServiceRouter, cluster: &str) -> Vec<String> {
    let answer = call(
        router,
        REGION,
        "GET",
        &format!("/clusters/{}/addons", encode_label(cluster)),
        "",
    )
    .await;
    assert_eq!(answer.status, 200, "ListAddons {cluster:?}: got {answer:?}");
    answer.body["addons"]
        .as_array()
        .map(|names| {
            names
                .iter()
                .filter_map(|name| name.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// The instant the store says one add-on's own move is owed at: the install and the
/// change are both owed at the add-on's `active_at`, the removal at its `removed_at`.
fn owed_at(
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    cluster: &str,
    accepted: Accepted,
) -> SystemTime {
    let store = engine.state::<ComAmazonawsEksAwswesleyfrontendState>();
    let guard = store.lock();
    let record = guard
        .addons
        .get(&(REGION.to_string(), cluster.to_string(), ADDON.to_string()))
        .unwrap_or_else(|| panic!("the add-on {ADDON:?} of {cluster:?} must be in the store"));
    let due = match accepted {
        Accepted::Install | Accepted::Change => record.active_at,
        Accepted::Removal => record.removed_at,
    };
    due.unwrap_or_else(|| panic!("the {accepted:?} of {ADDON:?} must be owed an instant"))
}

/// Install one add-on and look again until the clock has settled it, so the rows that
/// change or remove a SETTLED add-on start from one.
async fn settled_addon(router: &MultiServiceRouter, cluster: &str) {
    let created = create_addon(router, cluster, &serde_json::json!({ "addonName": ADDON })).await;
    assert_eq!(
        created.status, 200,
        "setup CreateAddon {ADDON:?}: got {created:?}"
    );
    let described = read_until(
        "setup",
        "the install settles ACTIVE",
        || describe_addon(router, cluster, ADDON),
        |answer| answer.addon()["status"] == serde_json::json!("ACTIVE"),
    )
    .await;
    assert_eq!(
        described.addon()["status"],
        serde_json::json!("ACTIVE"),
        "setup: the install of {ADDON:?} must settle ACTIVE, got {described:?}"
    );
}

/// Make the row's accepted call, and answer with it and the id of the update it started
/// when it started one.
async fn accept(
    router: &MultiServiceRouter,
    cluster: &str,
    accepted: Accepted,
) -> (Answer, Option<String>) {
    match accepted {
        Accepted::Install => (
            create_addon(router, cluster, &serde_json::json!({ "addonName": ADDON })).await,
            None,
        ),
        Accepted::Change => {
            let answer = update_addon(router, cluster, &change()).await;
            let id = answer.body["update"]["id"].as_str().map(str::to_owned);
            (answer, id)
        }
        Accepted::Removal => (delete_addon(router, cluster, ADDON, Some(false)).await, None),
    }
}

/// The status the accepting call itself reports the move with: the add-on's own status on
/// the two calls that answer with the add-on, and the `Update`'s status on the one that
/// answers with the update it started.
fn reported_by(answer: &Answer, accepted: Accepted) -> serde_json::Value {
    match accepted {
        Accepted::Install | Accepted::Removal => answer.addon()["status"].clone(),
        Accepted::Change => answer.body["update"]["status"].clone(),
    }
}

/// The call a client makes next that the span refuses, with what that refusal must say:
/// an add-on the clock still owes a move is in use by that move, which is the modelled
/// 409.
async fn refused_while_owed(
    router: &MultiServiceRouter,
    cluster: &str,
    accepted: Accepted,
    transitional: &str,
    update_id: Option<&str>,
) -> (Answer, Says) {
    match accepted {
        // An add-on its own install still holds has not settled, so it cannot take an
        // update, and the refusal names the status it is in.
        Accepted::Install => (
            update_addon(router, cluster, &change()).await,
            Says::Exactly(addon_not_updatable_message(ADDON, transitional)),
        ),
        // One add-on takes one update at a time, and the refusal names the update that
        // already has it.
        Accepted::Change => (
            update_addon(router, cluster, &change()).await,
            Says::Naming(
                update_id
                    .expect("an accepted UpdateAddon reports its update's id")
                    .to_string(),
            ),
        ),
        // An add-on on its way off the cluster is still in the way of installing the
        // same one again.
        Accepted::Removal => (
            create_addon(router, cluster, &serde_json::json!({ "addonName": ADDON })).await,
            Says::Exactly("Addon already exists.".to_string()),
        ),
    }
}

/// Hold the row's own due instant PAST the window every owed move of this service falls
/// due inside, so the transitional status the accepting call reported is what the calls
/// below read: the suite drives the clock rather than racing the span.
fn hold_owed(
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    cluster: &str,
    accepted: Accepted,
    update_id: Option<&str>,
) {
    let later = SystemTime::now() + 2 * OWED_MOVE_SETTLEMENT_WINDOW;
    if let Accepted::Change = accepted {
        hold_addon_update(
            engine,
            cluster,
            ADDON,
            update_id.expect("an accepted UpdateAddon reports its update's id"),
            later,
        );
        return;
    }
    let store = engine.state::<ComAmazonawsEksAwswesleyfrontendState>();
    let mut guard = store.lock();
    let record = guard
        .addons
        .get_mut(&(REGION.to_string(), cluster.to_string(), ADDON.to_string()))
        .unwrap_or_else(|| panic!("the add-on {ADDON:?} of {cluster:?} must be in the store"));
    match accepted {
        Accepted::Install => record.active_at = Some(later),
        Accepted::Removal => record.removed_at = Some(later),
        Accepted::Change => unreachable!("the change is held above"),
    }
}

/// Move the row's own due instant into the past, so the next call materialises the move
/// the clock owed: the suite drives the clock rather than waiting for it.
fn complete_now(
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    cluster: &str,
    accepted: Accepted,
    update_id: Option<&str>,
) {
    let past = SystemTime::now() - OWED_MOVE_SETTLEMENT_WINDOW;
    if let Accepted::Change = accepted {
        // A change is owed on the update record AND on the add-on waiting for it.
        hold_addon_update(
            engine,
            cluster,
            ADDON,
            update_id.expect("an accepted UpdateAddon reports its update's id"),
            past,
        );
        return;
    }
    let store = engine.state::<ComAmazonawsEksAwswesleyfrontendState>();
    let mut guard = store.lock();
    let record = guard
        .addons
        .get_mut(&(REGION.to_string(), cluster.to_string(), ADDON.to_string()))
        .unwrap_or_else(|| panic!("the add-on {ADDON:?} of {cluster:?} must be in the store"));
    match accepted {
        Accepted::Install => record.active_at = Some(past),
        Accepted::Removal => record.removed_at = Some(past),
        Accepted::Change => unreachable!("the change is held above"),
    }
}

// ---------------------------------------------------------------------------
// RULE: the span a chosen move of this service is owed in OUTLASTS the accepting caller's
// NEXT request — the move is owed at an instant that caller's following reads arrive
// before, so those reads answer the transitional status and the refusals that status
// carries stand for the whole span — and still falls due inside the one window every move
// of this service falls due inside, so a client that polls for the move reaches its
// verdict inside the session it gives the flow.
// ---------------------------------------------------------------------------

/// The longest gap there can be before the accepting caller's NEXT request: a client that
/// is not waiting sends it as soon as it is answered.
///
/// WRITTEN OUT rather than named, so raising or lowering the constants this suite guards
/// cannot keep it green.
const LONGEST_GAP_BEFORE_THE_NEXT_REQUEST: Duration = Duration::from_millis(500);

#[test]
fn the_span_a_driven_move_is_owed_in_outlasts_the_next_request() {
    assert!(
        DRIVEN_MOVE_SETTLEMENT_DELAY > LONGEST_GAP_BEFORE_THE_NEXT_REQUEST,
        "a move a client drives a flow through is owed at an instant the next request that \
         caller sends ({LONGEST_GAP_BEFORE_THE_NEXT_REQUEST:?}) arrives before, so that \
         request reads the transitional status rather than a move that was made \
         instantaneously, got {DRIVEN_MOVE_SETTLEMENT_DELAY:?}"
    );
    assert_eq!(
        DRIVEN_MOVE_SETTLEMENT_DELAY, UPDATE_COMPLETION_DELAY,
        "and it is the span this service owes the other moves a client drives a flow \
         through, got {DRIVEN_MOVE_SETTLEMENT_DELAY:?} against {UPDATE_COMPLETION_DELAY:?}"
    );
    assert!(
        DRIVEN_MOVE_SETTLEMENT_DELAY <= OWED_MOVE_SETTLEMENT_WINDOW,
        "every move of this service falls due inside one window \
         ({OWED_MOVE_SETTLEMENT_WINDOW:?}), got {DRIVEN_MOVE_SETTLEMENT_DELAY:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE: the transitional status an accepted move answers with is what every call
// made inside that move's span reads — the read, the listing, and the refusal
// the status carries — because the move falls due one span AFTER the accepting
// call rather than inside it. The span is DRIVEN here ([`hold_owed`]), never raced.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_accepted_move_is_still_owed_when_the_next_call_arrives() {
    // The rows: the three moves an add-on's clock owes, each with the status its
    // accepting call reports, the status the add-on reports while the move is owed, and
    // what the finished move leaves behind.
    let rows: [(&str, Accepted, &str, &str, Option<&str>); 3] = [
        (
            "an install",
            Accepted::Install,
            "CREATING",
            "CREATING",
            Some("ACTIVE"),
        ),
        (
            "a change",
            Accepted::Change,
            "InProgress",
            "UPDATING",
            Some("ACTIVE"),
        ),
        (
            "a removal",
            Accepted::Removal,
            "DELETING",
            "DELETING",
            // A removal the clock has finished leaves no add-on behind at all.
            None,
        ),
    ];

    for (case, accepted, reported, transitional, settles_in) in rows {
        let (router, engine) = emulator_with_engine();
        let cluster = format!("addon-span-{}", case.replace(' ', "-"));
        cluster_with_compute(&router, &cluster).await;
        if !matches!(accepted, Accepted::Install) {
            settled_addon(&router, &cluster).await;
        }

        // The instant the accepting call is made at, which is what the span is owed
        // FROM. Read before the call, so the due instant asserted below cannot be
        // earlier than one span after it.
        let accepted_at = SystemTime::now();
        let (answer, update_id) = accept(&router, &cluster, accepted).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the call that starts the move must be accepted, got {answer:?}"
        );
        assert_eq!(
            reported_by(&answer, accepted),
            serde_json::json!(reported),
            "case {case:?}: expected the accepting call to report {reported:?}, got {answer:?}"
        );

        // NO WAIT of any kind from here: these are the calls a client makes next, made
        // with the move HELD where the accepting call left it.
        hold_owed(&engine, &cluster, accepted, update_id.as_deref());
        let read_back = describe_addon(&router, &cluster, ADDON).await;
        assert_eq!(
            read_back.status, 200,
            "case {case:?}: the add-on a move is still owed on is readable, got {read_back:?}"
        );
        assert_eq!(
            read_back.addon()["status"],
            serde_json::json!(transitional),
            "case {case:?}: expected the read to report {transitional:?}, got {:?}",
            read_back.addon()["status"]
        );
        let listed = listed_addons(&router, &cluster).await;
        assert!(
            listed.iter().any(|name| name == ADDON),
            "case {case:?}: expected {ADDON:?} among the cluster's add-ons, got {listed:?}"
        );

        let (refused, says) = refused_while_owed(
            &router,
            &cluster,
            accepted,
            transitional,
            update_id.as_deref(),
        )
        .await;
        assert_eq!(
            refused.status, 409,
            "case {case:?}: the call a client makes next is refused while the move is owed, \
             got {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceInUseException",
            "case {case:?}: the add-on is in use by the move the clock owes it, got {refused:?}"
        );
        match &says {
            Says::Exactly(sentence) => assert_eq!(
                &refused.message(),
                sentence,
                "case {case:?}: expected the refusal {sentence:?}, got {:?}",
                refused.message()
            ),
            Says::Naming(value) => assert!(
                refused.message().contains(value.as_str()),
                "case {case:?}: expected the refusal to name {value:?}, got {:?}",
                refused.message()
            ),
        }

        // The due instant itself: at a strictly later instant than the call that accepted
        // the move, which is the fact every assertion above follows from.
        let due = owed_at(&engine, &cluster, accepted);
        assert!(
            due > accepted_at,
            "case {case:?}: expected the move owed later than the accepting call \
             ({accepted_at:?}), got {due:?}"
        );

        // And the move IS owed, not stuck: held into the past, the next call
        // materialises it.
        complete_now(&engine, &cluster, accepted, update_id.as_deref());
        let settled = describe_addon(&router, &cluster, ADDON).await;
        match settles_in {
            Some(status) => assert_eq!(
                settled.addon()["status"],
                serde_json::json!(status),
                "case {case:?}: expected the finished move to leave the add-on {status:?}, got \
                 {settled:?}"
            ),
            None => {
                assert_eq!(
                    settled.status, 404,
                    "case {case:?}: the add-on the clock has finished removing is gone, got \
                     {settled:?}"
                );
                let reinstalled =
                    create_addon(&router, &cluster, &serde_json::json!({ "addonName": ADDON }))
                        .await;
                assert_eq!(
                    reinstalled.status, 200,
                    "case {case:?}: the name the finished removal freed installs again, got \
                     {reinstalled:?}"
                );
            }
        }
    }
}
