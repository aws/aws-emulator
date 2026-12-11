// SPDX-License-Identifier: CC0-1.0

//! Which compute node groups a stored PCS queue assigns jobs to, end to end over the
//! awsJson1_0 wire through the same router the emulator serves from, on the harness
//! [`crate::cluster_lifecycle`] builds.
//!
//! RULE under test: how many compute node groups a stored queue assigns jobs to is not a
//! bound this service places on a request. `ComputeNodeGroupConfigurationList` carries no
//! `@length` and the member is `@required` on neither write path
//! (`smithy_query(query="shape",
//! shape="ComputeNodeGroupConfigurationList,CreateQueueRequest,UpdateQueueRequest")`), so a
//! queue that assigns jobs to NOTHING — however the request manages that: the member absent,
//! an empty list, or entries that name no group, since
//! `ComputeNodeGroupConfiguration`'s one member is optional — is a queue this service stores
//! and reports, and `UpdateQueue` is how a caller gives it associations later. What a
//! request's set IS held to is that every group it names is one the cluster holds, which is
//! the member's own refusal; an update that OMITS the member writes no set at all and leaves
//! the stored one alone, and the cluster a request is scoped to is reported as unresolvable
//! before its association list is looked at at all.
//!
//! Each test builds its own engine, so the state one test writes is invisible to the others,
//! and nothing here waits on the wall clock: the transition a create owes is materialised
//! before the next request is answered.

use serde_json::{json, Value};
use service_com_amazonaws_pcs_awsparallelcomputingservice::service::wire::CLIENT_ERROR_STATUS;
use smithy_server_runtime::MultiServiceRouter;

use super::{call, create_cluster, create_compute_node_group, emulator};

/// The member a queue's associations travel in, in both request shapes that place them
/// (`smithy_query(query="shape", shape="CreateQueueRequest,UpdateQueueRequest")`).
const ASSOCIATIONS_MEMBER: &str = "computeNodeGroupConfigurations";

/// The sentence PCS states a cluster it cannot find with: fixed text throughout, echoing no
/// value the caller sent.
const CLUSTER_NOT_FOUND: &str = "AWS PCS couldn't find the cluster you specified.";

/// A cluster holding two compute node groups, as `(cluster id, [(group name, group id)])`.
/// Every resource is settled by the request that follows its own create, so there is
/// nothing to wait for.
async fn cluster_with_two_groups(router: &MultiServiceRouter) -> (String, Vec<(String, String)>) {
    let (status, created) = call(
        router,
        "CreateCluster",
        &create_cluster("queue-host", "SMALL"),
    )
    .await;
    assert_eq!(status, 200, "setup: CreateCluster: got {status} {created}");
    let cluster_id = created["cluster"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    let mut groups = Vec::new();
    for name in ["nodes-a", "nodes-b"] {
        let (status, group) = call(
            router,
            "CreateComputeNodeGroup",
            &create_compute_node_group(&cluster_id, name),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: CreateComputeNodeGroup {name}: got {status} {group}"
        );
        groups.push((
            name.to_string(),
            group["computeNodeGroup"]["id"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        ));
    }
    (cluster_id, groups)
}

/// The queues `ListQueues` reports for `cluster`, by name, in the order it lists them.
async fn queue_names(router: &MultiServiceRouter, cluster: &str) -> Vec<String> {
    let (status, listed) = call(
        router,
        "ListQueues",
        &json!({"clusterIdentifier": cluster, "maxResults": 100}),
    )
    .await;
    assert_eq!(status, 200, "ListQueues must answer 200, got {listed}");
    listed["queues"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| row["name"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The association lists that name NO compute node group, as `(case, the member's value or
/// `None` for a request that omits it)` — every way a request can carry an association set
/// that associates nothing.
fn associates_nothing() -> Vec<(&'static str, Option<Value>)> {
    vec![
        ("the member absent altogether", None),
        ("an empty list", Some(json!([]))),
        ("one entry naming no group", Some(json!([{}]))),
        (
            "three entries, none naming a group",
            Some(json!([{}, {}, {}])),
        ),
    ]
}

/// RULE: a create that associates no compute node group is SERVED, and the queue it mints
/// reads back with the association set the request carried — whatever form "no group" took.
#[tokio::test]
async fn a_create_that_associates_no_compute_node_group_is_stored_and_reaches_active() {
    let router = emulator();
    let (cluster_id, _groups) = cluster_with_two_groups(&router).await;

    let mut created_names = Vec::new();
    for (index, (case, configurations)) in associates_nothing().into_iter().enumerate() {
        // One queue per row, so each is a create of its own rather than a name already taken.
        let queue = format!("orphan-{index}");
        let mut request = json!({"clusterIdentifier": &cluster_id, "queueName": &queue});
        let carried = configurations.clone();
        if let Some(configurations) = configurations {
            request[ASSOCIATIONS_MEMBER] = configurations;
        }
        let (status, created) = call(&router, "CreateQueue", &request).await;
        assert_eq!(
            (status, created["queue"]["status"].as_str()),
            (200, Some("CREATING")),
            "case {case}: expected the queue to be created, got {status} with {created}"
        );
        // The stored set is the one the request carried: an entry naming no group is stored
        // as it was sent, and a request that carried no set at all stores an empty one.
        let expected = carried.unwrap_or_else(|| json!([]));
        assert_eq!(
            created["queue"][ASSOCIATIONS_MEMBER], expected,
            "case {case}: expected the create to answer the set it was given, got {created}"
        );

        // Read back through the queue's own reader: the record is there and has settled.
        let (status, read) = call(
            &router,
            "GetQueue",
            &json!({"clusterIdentifier": &cluster_id, "queueIdentifier": &queue}),
        )
        .await;
        assert_eq!(
            (
                status,
                read["queue"]["status"].as_str(),
                &read["queue"][ASSOCIATIONS_MEMBER]
            ),
            (200, Some("ACTIVE"), &expected),
            "case {case}: expected the stored queue to read back ACTIVE with the set it was \
             created with, got {status} with {read}"
        );
        created_names.push(queue);
    }

    let names = queue_names(&router, &cluster_id).await;
    assert_eq!(
        names, created_names,
        "expected every created queue to be listed in creation order, got {names:?}"
    );
}

/// RULE, on the OTHER path that writes a queue's associations: an update that carries the
/// member writes the WHOLE association set, so one naming no group leaves the queue
/// associating nothing — while an update that omits the member writes no set at all and
/// leaves the stored one alone.
#[tokio::test]
async fn an_update_may_leave_a_queue_associating_nothing() {
    for (case, configurations) in associates_nothing() {
        // A fresh emulator per row, so each row judges one update against the set a create
        // of its own stored.
        let router = emulator();
        let (cluster_id, groups) = cluster_with_two_groups(&router).await;
        let (first_name, _first_id) = groups[0].clone();
        let stored_associations = json!([{"computeNodeGroupId": &first_name}]);
        let (status, created) = call(
            &router,
            "CreateQueue",
            &json!({
                "clusterIdentifier": &cluster_id,
                "queueName": "updatable",
                ASSOCIATIONS_MEMBER: &stored_associations,
            }),
        )
        .await;
        assert_eq!(status, 200, "setup: CreateQueue got {status} with {created}");
        let queue_id = created["queue"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        let mut request =
            json!({"clusterIdentifier": &cluster_id, "queueIdentifier": &queue_id});
        let carried = configurations.clone();
        if let Some(configurations) = configurations {
            request[ASSOCIATIONS_MEMBER] = configurations;
        }
        let (status, answered) = call(&router, "UpdateQueue", &request).await;
        assert_eq!(
            status, 200,
            "case {case}: expected the update to be served, got {status} with {answered}"
        );

        // The member a request carries REPLACES the stored set; one it omits leaves it.
        let expected = carried.unwrap_or_else(|| stored_associations.clone());
        let (status, read) = call(
            &router,
            "GetQueue",
            &json!({"clusterIdentifier": &cluster_id, "queueIdentifier": &queue_id}),
        )
        .await;
        assert_eq!(status, 200, "case {case}: GetQueue got {status} with {read}");
        assert_eq!(
            read["queue"][ASSOCIATIONS_MEMBER], expected,
            "case {case}: expected the set the update wrote to be stored, got {read}"
        );
    }
}

/// RULE: what a create naming no group IS refused about FIRST is the cluster it is scoped to —
/// a `clusterIdentifier` in the generated-id form that resolves to nothing earns the
/// modelled cluster not-found, however few groups the request names, and persists nothing.
#[tokio::test]
async fn a_create_on_an_absent_cluster_reports_the_cluster_whatever_it_associates() {
    let router = emulator();
    let absent = format!("pcs_{}", "2".repeat(20));

    // Rows: no associations at all, in each form, and one naming a group — the refusal
    // follows the cluster identifier and not the association list.
    let mut rows: Vec<(&str, Option<Value>)> = associates_nothing();
    rows.push((
        "one entry naming a group",
        Some(json!([{"computeNodeGroupId": "nodes"}])),
    ));

    for (case, configurations) in rows {
        let mut request = json!({"clusterIdentifier": &absent, "queueName": "work"});
        if let Some(configurations) = configurations {
            request[ASSOCIATIONS_MEMBER] = configurations;
        }
        let (status, refused) = call(&router, "CreateQueue", &request).await;
        assert_eq!(
            (status, refused["__type"].as_str()),
            (CLIENT_ERROR_STATUS, Some("ResourceNotFoundException")),
            "case {case}: expected the cluster not-found, got {status} with {refused}"
        );
        assert_eq!(
            (
                refused["message"].as_str(),
                refused["resourceId"].as_str(),
                refused["resourceType"].as_str()
            ),
            (
                Some(CLUSTER_NOT_FOUND),
                Some(absent.as_str()),
                Some("Cluster ID")
            ),
            "case {case}: expected the fixed cluster sentence with the identifier as \
             supplied, got {refused}"
        );
    }

    // Nothing was stored: the identifier still resolves to no cluster.
    let (status, refused) = call(
        &router,
        "GetCluster",
        &json!({"clusterIdentifier": &absent}),
    )
    .await;
    assert_eq!(
        (status, refused["__type"].as_str()),
        (CLIENT_ERROR_STATUS, Some("ResourceNotFoundException")),
        "case GetCluster after the refused creates: got {status} with {refused}"
    );
}

#[tokio::test]
async fn a_create_naming_a_compute_node_group_stores_the_associations_it_was_given() {
    let router = emulator();
    let (cluster_id, groups) = cluster_with_two_groups(&router).await;
    let (first_name, first_id) = groups[0].clone();
    let (second_name, _second_id) = groups[1].clone();

    // Rows: the two forms a configuration can name a group in (a group NAME and the
    // generated group id), how many groups one queue associates, and an entry naming no
    // group BESIDE one that does — what the bound counts is the configurations that name a
    // group.
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "one group, by name",
            "by-name",
            json!([{"computeNodeGroupId": &first_name}]),
        ),
        (
            "one group, by its generated id",
            "by-id",
            json!([{"computeNodeGroupId": &first_id}]),
        ),
        (
            "two groups",
            "by-both",
            json!([
                {"computeNodeGroupId": &first_name},
                {"computeNodeGroupId": &second_name},
            ]),
        ),
        (
            "one group beside an entry naming none",
            "with-unnamed",
            json!([{}, {"computeNodeGroupId": &first_id}]),
        ),
    ];

    for (case, queue, configurations) in &rows {
        let (status, created) = call(
            &router,
            "CreateQueue",
            &json!({
                "clusterIdentifier": &cluster_id,
                "queueName": queue,
                "computeNodeGroupConfigurations": configurations,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: expected the create served, got {status} with {created}"
        );
        assert_eq!(
            &created["queue"][ASSOCIATIONS_MEMBER], configurations,
            "case {case}: expected the configurations the request wrote, got {created}"
        );

        // Read back through the queue's own reader: a create and a later read cannot differ.
        let (status, read) = call(
            &router,
            "GetQueue",
            &json!({"clusterIdentifier": &cluster_id, "queueIdentifier": queue}),
        )
        .await;
        assert_eq!(status, 200, "case {case}: GetQueue got {status} with {read}");
        assert_eq!(
            &read["queue"][ASSOCIATIONS_MEMBER], configurations,
            "case {case}: expected the stored configurations read back, got {read}"
        );
    }

    let expected: Vec<String> = rows
        .iter()
        .map(|(_, queue, _)| (*queue).to_string())
        .collect();
    let names = queue_names(&router, &cluster_id).await;
    assert_eq!(
        names, expected,
        "expected every served create to have persisted its queue, got {names:?}"
    );
}
