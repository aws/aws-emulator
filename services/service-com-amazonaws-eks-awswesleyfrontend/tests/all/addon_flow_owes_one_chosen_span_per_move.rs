// SPDX-License-Identifier: CC0-1.0

//! WHAT AN ADD-ON FLOW COSTS A CLIENT THAT DRIVES IT: the settlement each of its
//! asynchronous moves is owed.
//!
//! The RULE under test: **every asynchronous move this service owes an add-on — the
//! install, the change and the removal — is owed in a span that OUTLASTS the accepting
//! caller's next request and still falls due inside the one window every move of this
//! service falls due inside, which is the span this service owes the other moves a client
//! waits on (a cluster's activation, a node group's, a cluster update's). A client drives
//! such a flow by making the accepting call and then polling for its terminal state: the
//! reads it makes while the move runs are where it observes `CREATING`, `InProgress` and
//! `DELETING`, where it meets the refusals those statuses carry, and — for a REMOVAL —
//! the ONLY place it can observe the move at all, since every call that observes a
//! teardown (the read that reports the add-on `DELETING`, the repeat delete, the install
//! of the same name refused while it is still on the cluster) arrives AFTER the accepting
//! one. So a span that closed before the probe after the accepting call would publish an
//! install, a change and a removal as instantaneous and leave every state gate behind them
//! unreachable. The add-on flow is no slower to settle than the cluster and node group it
//! runs on, so install, reconfigure and remove still reach their verdicts inside one
//! client session.**
//!
//! The rows differ along what the rule generalises over: WHICH move of the flow is owed —
//! the install `CreateAddon` answers `CREATING` with, the change `UpdateAddon` answers
//! `InProgress` with, and the removal `DeleteAddon` answers `DELETING` with. Each row's
//! bounds are WRITTEN OUT rather than named, so a change to any of the constants in the
//! alias chain behind them cannot keep this suite green.
//!
//! The other half of the rule — that the transitional status and the state refusals it
//! carries stay readable — is pinned next door by `addon_owed_move_spans.rs`, which reads
//! each of them back with no wait at all; and that the configured replica count reaches the
//! workload is pinned by `addon_configuration_reaches_the_workload.rs`, whose helpers the
//! driven case below reuses rather than copying.
//!
//! Nothing here measures elapsed time or sleeps a span out: the spans are compared with
//! bounds this file states, and every settled state is reached by re-reading until it holds
//! or a generous deadline passes.

use std::time::Duration;

use service_com_amazonaws_eks_awswesleyfrontend::state::{
    ADDON_ACTIVATION_DELAY, ADDON_DELETION_DELAY, ADDON_UPDATE_COMPLETION_DELAY,
    DRIVEN_MOVE_SETTLEMENT_DELAY, OWED_MOVE_SETTLEMENT_WINDOW, UPDATE_COMPLETION_DELAY,
};

use crate::addon_catalog_publication::configuration_schema;
use crate::addon_configuration_reaches_the_workload::{
    addon_until, deployment_path, deployment_until, shipped_replicas, update_addon, ADDON,
};
use crate::addon_deletion::delete_addon;
use crate::addon_lifecycle::{catalog_builds, create_addon, default_cluster_version};
use crate::kubernetes_api::dial;
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};

/// The longest gap there can be before the accepting caller's NEXT request: a client that
/// is not waiting sends it as soon as it is answered.
/// Written out rather than named — see the module docs.
const LONGEST_GAP_BEFORE_THE_NEXT_REQUEST: Duration = Duration::from_millis(500);

/// RULE: each move of the add-on flow is owed in a span bounded on BOTH sides — it
/// OUTLASTS the accepting caller's next request, so that caller reads the transitional
/// status and meets the refusals that status carries, and it falls due inside the one
/// window every move of this service falls due inside, so a polling client still reaches
/// its verdict in one session — and that span is the one this service owes the other moves
/// a client waits on.
#[test]
fn every_move_of_an_addon_flow_is_owed_in_the_span_this_service_owes_its_chosen_moves() {
    // The rows: the three moves an add-on's clock owes, with the span each is owed in.
    let rows: [(&str, Duration); 3] = [
        ("the install, answered CREATING", ADDON_ACTIVATION_DELAY),
        (
            "the change, answered InProgress",
            ADDON_UPDATE_COMPLETION_DELAY,
        ),
        ("the removal, answered DELETING", ADDON_DELETION_DELAY),
    ];
    for (case, span) in rows {
        assert!(
            span > LONGEST_GAP_BEFORE_THE_NEXT_REQUEST,
            "case {case:?}: a move owed inside {LONGEST_GAP_BEFORE_THE_NEXT_REQUEST:?} is \
             settled before the probe the accepting caller sends next, so no client ever \
             reads the transitional status or meets the refusals it carries, got {span:?}"
        );
        assert!(
            span <= OWED_MOVE_SETTLEMENT_WINDOW,
            "case {case:?}: and every move of this service falls due inside one window \
             ({OWED_MOVE_SETTLEMENT_WINDOW:?}), got {span:?}"
        );
    }

    // The two moves the accepting call itself reports are owed the span this service owes
    // every move a client drives a flow through; the removal is owed its own span of the
    // same length ([`TEARDOWN_SPAN`]), which the bounds above pin.
    let driven: [(&str, Duration); 2] = [
        ("the install, answered CREATING", ADDON_ACTIVATION_DELAY),
        (
            "the change, answered InProgress",
            ADDON_UPDATE_COMPLETION_DELAY,
        ),
    ];
    for (case, span) in driven {
        assert_eq!(
            span, UPDATE_COMPLETION_DELAY,
            "case {case:?}: expected the span a cluster update is owed in \
             ({UPDATE_COMPLETION_DELAY:?}), got {span:?}"
        );
        assert_eq!(
            span, DRIVEN_MOVE_SETTLEMENT_DELAY,
            "case {case:?}: expected the span this service owes every move a client drives a \
             flow through ({DRIVEN_MOVE_SETTLEMENT_DELAY:?}), got {span:?}"
        );
    }
}

/// RULE, driven: a client that makes all three accepting calls on one cluster in ONE
/// session reads the transitional status off each of them and then reaches each terminal
/// state by looking again — the half the sibling suites do not assert, over the helpers
/// they own.
#[tokio::test]
async fn one_session_reads_the_transitional_status_of_every_move_it_drives() {
    let cluster = "addon-flow-owes-one-chosen-span-per-move";
    let (router, engine, config) = published_cluster(cluster).await;
    active_nodegroup(&router, cluster, "workers").await;
    register_nodes(
        &engine,
        cluster,
        "workers",
        &[
            instance("i-0aaa1111aaa1111aa", "us-west-2a", "t3.medium", "10.0.1.11"),
            instance("i-0bbb2222bbb2222bb", "us-west-2b", "t3.medium", "10.0.2.12"),
        ],
    );

    // The build the catalogue offers THIS cluster, and the replica count that build
    // ships — both read the way a client reads them.
    let kubernetes_version = default_cluster_version(&router).await;
    let builds = catalog_builds(&router, ADDON, &kubernetes_version).await;
    let pinned = builds
        .first()
        .and_then(|build| build["addonVersion"].as_str())
        .unwrap_or_else(|| panic!("setup: the catalogue publishes a build of {ADDON}"))
        .to_string();
    let document = configuration_schema(&router, ADDON, &pinned).await;
    let (replica_key, shipped) = shipped_replicas("the published document", &document);
    let installed = shipped + 1;

    // The install.
    let created = create_addon(
        &router,
        cluster,
        &serde_json::json!({
            "addonName": ADDON,
            "addonVersion": pinned,
            "configurationValues":
                serde_json::json!({ replica_key.as_str(): installed }).to_string(),
            "resolveConflicts": "OVERWRITE",
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the install: expected 200 from CreateAddon, got {created:?}"
    );
    assert_eq!(
        created.body["addon"]["status"],
        serde_json::json!("CREATING"),
        "the install: the accepting call reports the transitional status, got {created:?}"
    );
    addon_until(&router, cluster, "the install", "the install settled", |answer| {
        answer.body["addon"]["status"] == serde_json::json!("ACTIVE")
    })
    .await;
    deployment_until(
        &config,
        "the install",
        "the installed count reached the workload",
        |status, body| {
            status == 200
                && body["spec"]["replicas"] == serde_json::json!(installed)
                && body["status"]["readyReplicas"] == serde_json::json!(installed)
        },
    )
    .await;

    // The change, on the very same session.
    let updated = update_addon(
        &router,
        cluster,
        &serde_json::json!({
            "configurationValues": serde_json::json!({ replica_key.as_str(): shipped }).to_string(),
            "resolveConflicts": "OVERWRITE",
        }),
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "the change: expected 200 from UpdateAddon, got {updated:?}"
    );
    assert_eq!(
        updated.body["update"]["status"],
        serde_json::json!("InProgress"),
        "the change: the accepting call reports the transitional status, got {updated:?}"
    );
    addon_until(&router, cluster, "the change", "the change settled", |answer| {
        answer.body["addon"]["status"] == serde_json::json!("ACTIVE")
            && answer.body["addon"]["configurationValues"]
                == serde_json::json!(
                    serde_json::json!({ replica_key.as_str(): shipped }).to_string()
                )
    })
    .await;
    deployment_until(
        &config,
        "the change",
        "the changed count reached the workload",
        |status, body| {
            status == 200
                && body["spec"]["replicas"] == serde_json::json!(shipped)
                && body["status"]["readyReplicas"] == serde_json::json!(shipped)
        },
    )
    .await;

    // And the removal, still inside it.
    let deleted = delete_addon(&router, cluster, ADDON, Some(false)).await;
    assert_eq!(
        deleted.status, 200,
        "the removal: expected 200 from DeleteAddon, got {deleted:?}"
    );
    assert_eq!(
        deleted.body["addon"]["status"],
        serde_json::json!("DELETING"),
        "the removal: the accepting call reports the transitional status, got {deleted:?}"
    );
    addon_until(&router, cluster, "the removal", "the removal finished", |answer| {
        answer.status == 404
    })
    .await;
    let gone = dial(&config, "the removal", "GET", &deployment_path(), None).await;
    assert_eq!(
        gone.status, 404,
        "the removal: the workload leaves the cluster with the add-on, got {gone:?}"
    );
}
