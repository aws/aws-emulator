// SPDX-License-Identifier: CC0-1.0

//! The add-on install → reconfigure → remove flow as a POLLING client meets it: what each
//! move of it is OBSERVABLE as, and that the flow still reaches its verdict in one session.
//!
//! The RULE under test: **every move this service owes an add-on is observable to the
//! client that started it — the call that ACCEPTS the move answers the transitional status
//! (`CREATING`, `UPDATING`, `DELETING`), the read that client makes NEXT still reports that
//! status, and the clock makes the move afterwards, so the client reaches each settled
//! state by LOOKING AGAIN rather than by being handed it inside the accepting call.** A
//! client waits on such a move by polling, and what it polls for is a status Amazon EKS
//! publishes as transitional: a move settled inside the accepting call reports a status no
//! client can ever read, publishes an install, a change and a removal as instantaneous, and
//! leaves every gate those statuses carry — a change to an add-on that is still installing,
//! a change to one that is gone — unreachable. A REMOVAL cannot be observed any other way
//! at all: every call that observes a teardown arrives after the one that accepted it. The
//! flow is still one session's work: each move falls due inside the one window this service
//! owes every move of its records, so install, reconfigure and remove all settle while the
//! client is still driving them.
//!
//! What this adds to the suites beside it: `addon_configuration_reaches_the_workload.rs`
//! drives the same install, reconfiguration and removal but only waits for each state, so
//! it would still pass if no transitional status were observable at all;
//! `addon_install_settles_its_in_cluster_workload.rs` pins the workload behind a settled
//! install; `addon_flow_owes_one_chosen_span_per_move.rs` pins the SPANS those moves are
//! owed in, as durations of this service's own records; and `addon_transitional_state.rs`
//! pins the transitional statuses with their due instants HELD open. This suite is the
//! CLIENT's side of the same rule, with nothing held and nothing driven: it reads each move
//! exactly ONCE before waiting for it, which is what says the transitional status reaches a
//! client at all, and it ends where a client's session does, on the refusal a change to the
//! removed add-on is answered with.
//!
//! The rows differ along what the rule generalises over: the replica count the install asks
//! for, the direction the reconfiguration then moves it (up and down), and whether the
//! install pins a build of the catalogue or takes the default one.
//!
//! Nothing here sleeps a span out or measures elapsed time: every assertion is about what
//! ONE request answers, and every settled state is reached by looking again until it holds
//! or a generous deadline passes.

use serde_json::{json, Value};

use crate::addon_catalog_publication::configuration_schema;
use crate::addon_configuration_reaches_the_workload::{
    addon_until, deployment_path, deployment_until, shipped_replicas, update_addon, ADDON,
};
use crate::addon_deletion::delete_addon;
use crate::addon_lifecycle::{catalog_builds, create_addon, default_cluster_version, describe_addon};
use crate::kubernetes_api::{dial, Kubeconfig};
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};
use crate::wire::{error_code, Answer};

/// The statuses the accepting call of each move answers — and which the read made straight
/// after it must still report, as `AddonStatus` and `UpdateStatus` carry them.
const CREATING: &str = "CREATING";
const UPDATING: &str = "UPDATING";
const DELETING: &str = "DELETING";

/// The status an install and a change settle in.
const ACTIVE: &str = "ACTIVE";

/// The status the asynchronous `Update` an `UpdateAddon` answers with carries while the
/// change it tracks is still in flight.
const IN_PROGRESS: &str = "InProgress";

/// The workload the add-on of this suite runs, read back over the cluster's own API exactly
/// ONCE.
async fn read_workload(config: &Kubeconfig, case: &str) -> (u16, Value) {
    let read = dial(config, case, "GET", &deployment_path(), None).await;
    (read.status, read.body)
}

/// The `configurationValues` document an install or a change carries: the replica count the
/// published schema declares, set to `replicas`.
fn configured(replica_key: &str, replicas: u64) -> String {
    json!({ replica_key: replicas }).to_string()
}

/// The status the add-on of `answer` reports, read through the accessor this crate's harness
/// already exposes for that member ([`Answer::addon`]).
fn reported_status(answer: &Answer) -> &Value {
    &answer.addon()["status"]
}

/// RULE: each move of the install → reconfigure → remove flow is observable to the client
/// that started it, and settles inside the session it drives.
#[tokio::test]
async fn every_move_of_the_add_on_flow_is_observable_and_then_settles() {
    let cluster = "addon-flow-settles-before-the-next-read";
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

    // The builds the catalogue offers THIS cluster, and the replica count the build ships,
    // both read the way a client reads them.
    let kubernetes_version = default_cluster_version(&router).await;
    let builds: Vec<String> = catalog_builds(&router, ADDON, &kubernetes_version)
        .await
        .iter()
        .filter_map(|build| build["addonVersion"].as_str().map(str::to_string))
        .collect();
    let pinned = builds
        .first()
        .unwrap_or_else(|| panic!("setup: the catalogue publishes a build of {ADDON}"))
        .clone();
    let document = configuration_schema(&router, ADDON, &pinned).await;
    let (replica_key, shipped) = shipped_replicas("the published document", &document);

    // Rows: the count the install asks for, the count the change then asks for, and the
    // build the install pins.
    let rows: &[(&str, Option<String>, u64, u64)] = &[
        (
            "installed one past the shipped count, changed back down to it, at a pinned build",
            Some(pinned.clone()),
            shipped + 1,
            shipped,
        ),
        (
            "installed at the shipped count, changed upward, at the catalogue's default build",
            None,
            shipped,
            shipped + 2,
        ),
    ];

    for (case, build, installed, reconfigured) in rows {
        let case = *case;

        // THE INSTALL. The accepting call answers the transitional status: a caller acting
        // straight after it still sees the install running.
        let mut request = json!({
            "addonName": ADDON,
            "configurationValues": configured(&replica_key, *installed),
            "resolveConflicts": "OVERWRITE",
        });
        if let Some(build) = build {
            request["addonVersion"] = json!(build);
        }
        let created = create_addon(&router, cluster, &request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateAddon, got {created:?}"
        );
        assert_eq!(
            reported_status(&created),
            &json!(CREATING),
            "case {case:?}: the call that accepted the install reports it running, got {:?}",
            reported_status(&created)
        );

        // ONE read, made as soon as that call was answered: the install is still running,
        // which is where a client reads the status it polls on.
        let installing = describe_addon(&router, cluster, ADDON).await;
        assert_eq!(
            (installing.status, reported_status(&installing)),
            (200, &json!(CREATING)),
            "case {case:?}: the read after the install must still report it running, got \
             {installing:?}"
        );

        // And the install settles, reached by looking again.
        let described = addon_until(&router, cluster, case, "the install settled", |answer| {
            answer.body["addon"]["status"] == json!(ACTIVE)
        })
        .await;
        assert_eq!(
            described.body["addon"]["configurationValues"],
            request["configurationValues"],
            "case {case:?}: that read reports the configuration installed, got {described:?}"
        );

        // And the workload it applied, over the cluster's own API.
        deployment_until(
            &config,
            case,
            "the installed count reached the workload",
            |status, body| {
                status == 200
                    && body["spec"]["replicas"] == json!(installed)
                    && body["status"]["readyReplicas"] == json!(installed)
            },
        )
        .await;

        // THE CHANGE. The accepted update is answered in flight, the read after it still
        // finds the add-on taking it, and a SECOND change inside that window is refused the
        // conflict an add-on already taking one earns.
        let updated = update_addon(
            &router,
            cluster,
            &json!({
                "configurationValues": configured(&replica_key, *reconfigured),
                "resolveConflicts": "OVERWRITE",
            }),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected 200 from UpdateAddon, got {updated:?}"
        );
        assert_eq!(
            updated.body["update"]["status"],
            json!(IN_PROGRESS),
            "case {case:?}: the call that accepted the change answers it in flight, got \
             {updated:?}"
        );
        let changing = describe_addon(&router, cluster, ADDON).await;
        assert_eq!(
            (changing.status, reported_status(&changing)),
            (200, &json!(UPDATING)),
            "case {case:?}: the read after the change must still report it running, got \
             {changing:?}"
        );
        let second = update_addon(
            &router,
            cluster,
            &json!({
                "configurationValues": configured(&replica_key, shipped),
                "resolveConflicts": "OVERWRITE",
            }),
        )
        .await;
        assert_eq!(
            (second.status, error_code(&second).as_str()),
            (409, "ResourceInUseException"),
            "case {case:?}: a second change while the first is running is refused the \
             conflict the operation models, got {second:?}"
        );

        // The change settles too, and reaches the workload.
        addon_until(&router, cluster, case, "the change settled", |answer| {
            answer.body["addon"]["status"] == json!(ACTIVE)
                && answer.body["addon"]["configurationValues"]
                    == json!(configured(&replica_key, *reconfigured))
        })
        .await;
        deployment_until(
            &config,
            case,
            "the reconfigured count reached the workload",
            |status, body| {
                status == 200
                    && body["spec"]["replicas"] == json!(reconfigured)
                    && body["status"]["readyReplicas"] == json!(reconfigured)
            },
        )
        .await;

        // THE REMOVAL. The accepting call answers the removal running, and so does the read
        // a client makes straight after it — every call that observes a teardown arrives
        // after the one that accepted it, so this is the only place a client can poll a
        // removal to completion. Once the clock has finished it the add-on is gone, the
        // workload is off the cluster, and a change to the add-on is refused as the API
        // models a resource it does not hold.
        let deleted = delete_addon(&router, cluster, ADDON, Some(false)).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected 200 from DeleteAddon, got {deleted:?}"
        );
        assert_eq!(
            reported_status(&deleted),
            &json!(DELETING),
            "case {case:?}: the call that accepted the removal reports it running, got {:?}",
            reported_status(&deleted)
        );
        let removing = describe_addon(&router, cluster, ADDON).await;
        assert_eq!(
            (removing.status, reported_status(&removing)),
            (200, &json!(DELETING)),
            "case {case:?}: the read after the removal must still report it running, got \
             {removing:?}"
        );
        let gone = addon_until(&router, cluster, case, "the removal finished", |answer| {
            answer.status == 404
        })
        .await;
        assert_eq!(
            (gone.status, error_code(&gone).as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: the add-on must be gone once the removal has finished, got \
             {gone:?}"
        );
        let (status, workload) = read_workload(&config, case).await;
        assert_eq!(
            status, 404,
            "case {case:?}: the workload leaves the cluster with the add-on, got {status} \
             with {workload:?}"
        );
        let refused = update_addon(
            &router,
            cluster,
            &json!({ "configurationValues": configured(&replica_key, shipped) }),
        )
        .await;
        assert_eq!(
            (refused.status, error_code(&refused).as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: a change to an add-on that is gone is refused as a missing \
             resource, got {refused:?}"
        );
    }
}
