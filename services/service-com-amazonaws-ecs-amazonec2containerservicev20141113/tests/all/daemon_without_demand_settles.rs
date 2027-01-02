// SPDX-License-Identifier: CC0-1.0

//! The WHOLE no-demand Managed Instances daemon scenario, gate by gate: a daemon created over
//! an ECS Managed Instances capacity provider on a cluster that holds no other workload, read
//! back, and torn down again.
//!
//! RULE under test: **a daemon is a scheduling plan over the container instances of the
//! capacity providers it names — "Amazon ECS deploys exactly one daemon task on each container
//! instance of the specified capacity providers" — so a daemon whose providers hold no
//! registered container instance schedules nothing, and every gate of its scenario answers
//! TERMINALLY: the provider settles from the `PROVISIONING` its create answers into `ACTIVE`,
//! the daemon is `ACTIVE` with a deployment the instant it is created, `DescribeDaemon` reports
//! exactly one `currentRevisions` entry per deployed revision naming exactly that daemon's
//! providers with `runningCount`/`withoutDaemonCount` (and the revision's two totals) at zero
//! while the cluster holds no container instance and no task, and the tear-down — the
//! association emptied, the provider deleted to `INACTIVE`, the cluster deleted — is accepted.**
//!
//! Every count in that answer is COMPUTED from the container instances and tasks the store
//! holds ([`a_daemon_counts_the_container_instance_that_joins`] drives the same reads after one
//! instance joins and sees the same members carry one), so the zeros above are the tally of an
//! empty cluster rather than a value the read writes for a daemon that has none.
//!
//! What this suite adds over [`crate::daemon_scheduling`], which pins the scheduler's rules one
//! by one, and over [`crate::capacity_providers`], which pins the provider's own control plane,
//! is the CHAIN a client walks: every gate of it is driven in order, each one waited for by its
//! CONDITION, so a gate that answered nothing terminal — a provider that never left
//! `PROVISIONING`, a `currentRevisions` that never filled, a provider that never reached
//! `INACTIVE` or a `DeleteCluster` that stayed refused — reads as a failure of the row instead
//! of a client that polls for ever.
//!
//! The rows differ along what the rule generalises over: how many capacity providers the daemon
//! names (one, two), how many daemons the cluster holds (one, two), and the shape of the
//! provider's own launch template (the members the model requires, and the fuller template that
//! also states `instanceRequirements` and `monitoring`) — the provider configuration being what
//! the daemon's capacity is described by, and none of it anything the counts may depend on.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door a
//! client uses, so nothing reaches into the state struct and a response that is not computed
//! from persisted state cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::capacity_providers::managed_instances_monitored;
use crate::daemon_scheduling::{create_daemon, describe_daemon, register_daemon_definition, IMAGE};
use crate::ecs_wire::{
    answered, count, create_cluster, describe_capacity_provider, list, ok, poll_until,
    register_instance, service, string,
};

/// One row: the estate the scenario is walked over.
struct Row {
    case: &'static str,
    cluster: &'static str,
    /// The capacity providers the cluster is given, which are also the ones each daemon of the
    /// row is created over — "Managed instances capacity providers are cluster-scoped".
    providers: &'static [&'static str],
    /// The daemons created over them, each with its own task-definition family.
    daemons: &'static [&'static str],
    /// Whether the launch template states the OPTIONAL members a client may add to it
    /// (`instanceRequirements` and `monitoring`) beside the ones the model requires.
    full_launch_template: bool,
}

/// The rows, spanning the provider count, the daemon count and both launch-template shapes.
const ROWS: &[Row] = &[
    Row {
        case: "one daemon over one provider, the template's required members only",
        cluster: "nodemand-one",
        providers: &["nodemand-one-a"],
        daemons: &["monitor-one"],
        full_launch_template: false,
    },
    Row {
        case: "one daemon over two providers, a fully stated launch template",
        cluster: "nodemand-two",
        providers: &["nodemand-two-a", "nodemand-two-b"],
        daemons: &["monitor-two"],
        full_launch_template: true,
    },
    Row {
        case: "two daemons over one provider, a fully stated launch template",
        cluster: "nodemand-pair",
        providers: &["nodemand-pair-a"],
        daemons: &["monitor-pair-first", "monitor-pair-second"],
        full_launch_template: true,
    },
];

/// The `managedInstancesProvider` configuration a row creates its providers with: the members
/// the model requires, and — for a row that states the fuller template — the instance
/// requirements Amazon ECS picks the instance types from and the monitoring option, in the
/// lower-case spelling that member's own documentation publishes.
fn provider_configuration(full_launch_template: bool) -> Value {
    if !full_launch_template {
        return managed_instances_monitored(None);
    }
    let mut configuration = managed_instances_monitored(Some("basic"));
    configuration["instanceLaunchTemplate"]["instanceRequirements"] = json!({
        "vCpuCount": { "min": 2, "max": 4 },
        "memoryMiB": { "min": 4096, "max": 8192 },
    });
    configuration
}

/// Create one Managed Instances capacity provider scoped to `cluster` and wait for it to reach
/// the terminal status its create promised, answering its ARN.
///
/// `CapacityProviderStatus` carries `PROVISIONING` for a provider whose capacity Amazon ECS is
/// still standing up, so the create is answered in it and the provider is ACTIVE one transition
/// later — the first gate of the scenario, waited for by its condition.
async fn provider_reaching_active(
    router: &MultiServiceRouter,
    cluster: &str,
    name: &str,
    full_launch_template: bool,
    case: &str,
) -> String {
    let created = ok(
        router,
        "CreateCapacityProvider",
        json!({
            "name": name,
            "cluster": cluster,
            "managedInstancesProvider": provider_configuration(full_launch_template),
        }),
        case,
    )
    .await;
    let provider = &created["capacityProvider"];
    let arn = string(provider, "capacityProviderArn", case);
    let settled = poll_until(
        case,
        &format!("the capacity provider {name} to settle into a terminal status"),
        || describe_capacity_provider(router, name, case),
        |reported| reported["status"] == json!("ACTIVE"),
    )
    .await;
    assert_eq!(
        settled["type"],
        json!("MANAGED_INSTANCES"),
        "case {case:?}: expected {name} to be a Managed Instances provider, got {settled}"
    );
    arn
}

/// One cluster as `DescribeClusters` reports it, with the attachments a capacity-provider
/// association leaves on it.
async fn describe_cluster(router: &MultiServiceRouter, cluster: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeClusters",
        json!({ "clusters": [cluster], "include": ["ATTACHMENTS"] }),
        case,
    )
    .await;
    list(&body, "clusters", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the cluster {cluster} back, got {body}"))
}

/// Give `cluster` exactly `providers`, with a default strategy naming the first of them, and
/// wait for the attachments update the association owes to land.
async fn associate_with_default_strategy(
    router: &MultiServiceRouter,
    cluster: &str,
    providers: &[&str],
    case: &str,
) {
    let strategy: Vec<Value> = providers
        .iter()
        .map(|provider| json!({ "capacityProvider": provider, "weight": 1 }))
        .collect();
    ok(
        router,
        "PutClusterCapacityProviders",
        json!({
            "cluster": cluster,
            "capacityProviders": providers,
            "defaultCapacityProviderStrategy": strategy,
        }),
        case,
    )
    .await;
    let settled = poll_until(
        case,
        "the cluster to settle the attachments its association owes",
        || describe_cluster(router, cluster, case),
        |reported| reported["attachmentsStatus"] == json!("UPDATE_COMPLETE"),
    )
    .await;
    assert_eq!(
        settled["status"],
        json!("ACTIVE"),
        "case {case:?}: expected the cluster to stay ACTIVE through its association, got \
         {settled}"
    );
}

/// Register one daemon task-definition revision and create a daemon over `providers` from it,
/// answering the daemon's ARN.
///
/// The two calls are the shared ones [`crate::daemon_scheduling`] owns, so this suite spells
/// neither payload: `create_daemon` there already requires the create to answer the ARN of the
/// rollout it started. What is asserted HERE is the status that create leaves the daemon in —
/// `DaemonStatus` models `ACTIVE` and `DELETE_IN_PROGRESS` and nothing else, so a created
/// daemon is live at once and nothing about it is owed to a later call.
async fn daemon_over(
    router: &MultiServiceRouter,
    cluster_arn: &str,
    name: &str,
    providers: &[String],
    case: &str,
) -> String {
    let definition = register_daemon_definition(router, name, IMAGE, case).await;
    let (daemon_arn, _rollout) =
        create_daemon(router, cluster_arn, name, providers, &definition, case).await;
    let created = describe_daemon(router, &daemon_arn, case).await;
    assert_eq!(
        created["status"],
        json!("ACTIVE"),
        "case {case:?}: expected the create of {name} to leave a live daemon, got {created}"
    );
    daemon_arn
}

/// Assert that `daemon` reports exactly one current revision, over exactly `providers`, with
/// every count the revision carries at `expected` — the whole of what a client reads the
/// rollout of a daemon off.
fn assert_revision_counts(daemon: &Value, providers: &[String], expected: i64, case: &str) {
    let revisions = list(daemon, "currentRevisions", case);
    assert_eq!(
        revisions.len(),
        1,
        "case {case:?}: expected exactly one current revision, got {daemon}"
    );
    let revision = &revisions[0];
    assert!(
        revision["arn"].is_string(),
        "case {case:?}: expected the revision to name itself, got {revision}"
    );
    let reported = list(revision, "capacityProviders", case);
    let mut reported_arns: Vec<String> = reported
        .iter()
        .map(|entry| string(entry, "arn", case))
        .collect();
    reported_arns.sort();
    let mut wanted = providers.to_vec();
    wanted.sort();
    assert_eq!(
        reported_arns, wanted,
        "case {case:?}: expected the revision to name exactly the daemon's providers, got \
         {revision}"
    );
    for entry in &reported {
        let arn = string(entry, "arn", case);
        assert_eq!(
            count(entry, "runningCount", case),
            expected,
            "case {case:?}: expected {arn} to carry {expected} running daemon task(s), got \
             {entry}"
        );
        assert_eq!(
            count(entry, "withoutDaemonCount", case),
            0,
            "case {case:?}: expected no instance of {arn} to be running without the daemon, \
             got {entry}"
        );
    }
    assert_eq!(
        count(revision, "totalRunningCount", case),
        expected,
        "case {case:?}: expected the revision's total running count to be {expected}, got \
         {revision}"
    );
    assert_eq!(
        count(revision, "totalWithoutDaemonCount", case),
        0,
        "case {case:?}: expected the revision's total without-daemon count to be zero, got \
         {revision}"
    );
}

/// The whole scenario, row by row: every gate answers terminally, the daemon's rollout counts
/// nothing while nothing demands capacity, and the tear-down is accepted.
#[tokio::test]
async fn a_daemon_without_demand_settles_at_zero_and_tears_down() {
    for row in ROWS {
        let case = row.case;
        let router = service();
        let cluster_arn = create_cluster(&router, row.cluster, case).await;

        let mut provider_arns: Vec<String> = Vec::new();
        for provider in row.providers {
            provider_arns.push(
                provider_reaching_active(
                    &router,
                    row.cluster,
                    provider,
                    row.full_launch_template,
                    case,
                )
                .await,
            );
        }
        associate_with_default_strategy(&router, row.cluster, row.providers, case).await;

        let mut daemon_arns: Vec<String> = Vec::new();
        for daemon in row.daemons {
            daemon_arns
                .push(daemon_over(&router, &cluster_arn, daemon, &provider_arns, case).await);
        }

        for daemon_arn in &daemon_arns {
            let settled = poll_until(
                case,
                "the daemon to report a current revision",
                || describe_daemon(&router, daemon_arn, case),
                |daemon| !list(daemon, "currentRevisions", case).is_empty(),
            )
            .await;
            assert_eq!(
                settled["status"],
                json!("ACTIVE"),
                "case {case:?}: expected the daemon to be live, got {settled}"
            );
            assert_eq!(
                settled["clusterArn"],
                json!(cluster_arn.clone()),
                "case {case:?}: expected the daemon to report its cluster, got {settled}"
            );
            assert_revision_counts(&settled, &provider_arns, 0, case);
        }

        // Nothing demands capacity, so the provider launched no instance and the daemon
        // scheduled no task: the two cluster listings are empty.
        let instances = ok(
            &router,
            "ListContainerInstances",
            json!({ "cluster": row.cluster }),
            case,
        )
        .await;
        assert!(
            list(&instances, "containerInstanceArns", case).is_empty(),
            "case {case:?}: expected no container instance behind the provider, got {instances}"
        );
        let tasks = ok(&router, "ListTasks", json!({ "cluster": row.cluster }), case).await;
        assert!(
            list(&tasks, "taskArns", case).is_empty(),
            "case {case:?}: expected no task on the cluster, got {tasks}"
        );

        // And the read is a read: issued again after those listings it repeats the same
        // settled answer.
        for daemon_arn in &daemon_arns {
            let again = describe_daemon(&router, daemon_arn, case).await;
            assert_revision_counts(&again, &provider_arns, 0, case);
        }

        // Tear-down: the association emptied, every provider deleted to INACTIVE, and the
        // cluster accepted for deletion.
        ok(
            &router,
            "PutClusterCapacityProviders",
            json!({
                "cluster": row.cluster,
                "capacityProviders": [],
                "defaultCapacityProviderStrategy": [],
            }),
            case,
        )
        .await;
        poll_until(
            case,
            "the cluster to settle the attachments the detach owes",
            || describe_cluster(&router, row.cluster, case),
            |reported| reported["attachmentsStatus"] == json!("UPDATE_COMPLETE"),
        )
        .await;
        for provider in row.providers {
            ok(
                &router,
                "DeleteCapacityProvider",
                json!({ "capacityProvider": provider }),
                case,
            )
            .await;
            poll_until(
                case,
                &format!("the deleted capacity provider {provider} to reach INACTIVE"),
                || describe_capacity_provider(&router, provider, case),
                |reported| reported["status"] == json!("INACTIVE"),
            )
            .await;
        }
        let deleted = poll_until(
            case,
            "DeleteCluster to be accepted",
            || async {
                let (status, body) =
                    answered(&router, "DeleteCluster", json!({ "cluster": row.cluster })).await;
                json!({ "status": status, "body": body })
            },
            |answer| answer["status"] == json!(200),
        )
        .await;
        assert_eq!(
            deleted["body"]["cluster"]["status"],
            json!("INACTIVE"),
            "case {case:?}: expected the deleted cluster to report its tombstone, got {deleted}"
        );
    }
}

/// The same reads once ONE container instance joins the cluster: the members that carried zero
/// above carry the daemon task that instance is given, so the zeros are the tally of an empty
/// cluster and not a constant.
#[tokio::test]
async fn a_daemon_counts_the_container_instance_that_joins() {
    let case = "an instance joins the cluster behind the provider";
    let router = service();
    let cluster_arn = create_cluster(&router, "nodemand-join", case).await;
    let provider_arn =
        provider_reaching_active(&router, "nodemand-join", "nodemand-join-a", true, case).await;
    associate_with_default_strategy(&router, "nodemand-join", &["nodemand-join-a"], case).await;
    let providers = vec![provider_arn];
    let daemon_arn = daemon_over(&router, &cluster_arn, "monitor-join", &providers, case).await;

    let before = poll_until(
        case,
        "the daemon to report a current revision",
        || describe_daemon(&router, &daemon_arn, case),
        |daemon| !list(daemon, "currentRevisions", case).is_empty(),
    )
    .await;
    assert_revision_counts(&before, &providers, 0, case);

    register_instance(&router, "nodemand-join", "i-0daemonjoins00001", case).await;
    let after = poll_until(
        case,
        "the daemon to count the task its new instance was given",
        || describe_daemon(&router, &daemon_arn, case),
        |daemon| {
            list(daemon, "currentRevisions", case)
                .first()
                .is_some_and(|revision| count(revision, "totalRunningCount", case) == 1)
        },
    )
    .await;
    assert_revision_counts(&after, &providers, 1, case);
}
