// SPDX-License-Identifier: CC0-1.0

//! The CONDITIONS a Deployment reports: the two observations its own controller
//! maintains of it.
//!
//! The RULE under test: **`DeploymentStatus.conditions` is "the latest available
//! observations of a deployment's current state", and a Deployment's controller
//! maintains TWO of them — `Available`, whose reason says whether the minimum number
//! of replicas is available (`MinimumReplicasAvailable` / `MinimumReplicasUnavailable`),
//! and `Progressing`, whose reason says whether the revision being rolled out is still
//! being taken up (`ReplicaSetUpdated`) or has been taken up completely
//! (`NewReplicaSetAvailable`), carrying a sentence that names the ReplicaSet of that
//! revision. Both are read off what the cluster holds for the Deployment, so a client
//! that judges a rollout reads an observation for every Deployment rather than only for
//! one that has converged.**
//!
//! The rows differ along what the rule generalises over: the replica count the
//! Deployment asks for, whether the cluster can run those replicas at all (a cluster
//! with nodes against one with none, which is what tells the two reasons of each
//! condition apart), and the pod template's own image — and the ReplicaSet the
//! `Progressing` sentence names is read back off the ReplicaSets the Deployment owns
//! rather than written out here.
//!
//! The harness is the crate's own: the cluster provision and raw kubeconfig-built
//! client of `kubernetes_api.rs`, and the node registration of
//! `kubernetes_cluster_resources.rs`. Every wait is for a CONDITION, re-read until it
//! holds or a generous deadline passes; nothing here measures elapsed time.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::kubernetes_api::{dial, Kubeconfig};
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};

/// How long a polled condition is given before the case fails. Generous: the span
/// these cases wait out is the service's own pod-start span.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often the condition is looked at again while waiting for it.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The namespace Kubernetes creates with a cluster, which every case runs in.
const NAMESPACE: &str = "default";

/// One row: the Deployment, the replicas it asks for, the image its template runs,
/// whether the cluster it is created in has nodes to run them on, and the reason each
/// of its two conditions must carry.
struct Row {
    case: &'static str,
    cluster: &'static str,
    name: &'static str,
    replicas: u64,
    image: &'static str,
    /// Whether the cluster has a node group whose nodes can take the replicas.
    nodes: bool,
    available: &'static str,
    available_reason: &'static str,
    progressing_reason: &'static str,
    /// The sentence the `Progressing` condition's message ends with, after the name of
    /// the ReplicaSet it is about.
    progressing_sentence: &'static str,
}

/// The rows.
const ROWS: &[Row] = &[
    Row {
        case: "a one-replica Deployment the cluster runs",
        cluster: "deployment-conditions-one",
        name: "web",
        replicas: 1,
        image: "public.ecr.aws/docker/library/nginx:1.26",
        nodes: true,
        available: "True",
        available_reason: "MinimumReplicasAvailable",
        progressing_reason: "NewReplicaSetAvailable",
        progressing_sentence: "has successfully progressed.",
    },
    Row {
        case: "a three-replica Deployment the cluster runs",
        cluster: "deployment-conditions-three",
        name: "api",
        replicas: 3,
        image: "public.ecr.aws/docker/library/httpd:2.4",
        nodes: true,
        available: "True",
        available_reason: "MinimumReplicasAvailable",
        progressing_reason: "NewReplicaSetAvailable",
        progressing_sentence: "has successfully progressed.",
    },
    Row {
        case: "a Deployment whose replicas no node of the cluster can take",
        cluster: "deployment-conditions-nodeless",
        name: "stalled",
        replicas: 2,
        image: "public.ecr.aws/docker/library/nginx:1.27",
        nodes: false,
        available: "False",
        available_reason: "MinimumReplicasUnavailable",
        progressing_reason: "ReplicaSetUpdated",
        progressing_sentence: "is progressing.",
    },
];

/// The collection path of one resource of the apps group.
fn apps_path(resource: &str) -> String {
    format!("/apis/apps/v1/namespaces/{NAMESPACE}/{resource}")
}

/// The Deployment manifest `row` is created from.
fn manifest(row: &Row) -> Value {
    let labels = json!({ "app": row.name });
    json!({
        "apiVersion": "apps/v1",
        "kind": "Deployment",
        "metadata": { "name": row.name },
        "spec": {
            "replicas": row.replicas,
            "selector": { "matchLabels": labels },
            "template": {
                "metadata": { "labels": labels },
                "spec": { "containers": [{ "name": "web", "image": row.image }] },
            },
        },
    })
}

/// The condition of type `named` the Deployment `read` reports, and `Value::Null` for
/// one it reports none of.
fn condition(read: &Value, named: &str) -> Value {
    read["status"]["conditions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|held| held["type"] == json!(named))
        .unwrap_or(Value::Null)
}

/// Every condition type the Deployment `read` reports, in the order it reports them.
fn condition_types(read: &Value) -> Vec<String> {
    read["status"]["conditions"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|held| held["type"].as_str().map(str::to_string))
        .collect()
}

/// Read the Deployment `name` back.
async fn read_deployment(config: &Kubeconfig, case: &str, name: &str) -> Value {
    let read = dial(
        config,
        case,
        "GET",
        &format!("{}/{name}", apps_path("deployments")),
        None,
    )
    .await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: the Deployment must read back, got {read:?}"
    );
    read.body
}

/// The names of the ReplicaSets the Deployment `name` owns, read off the
/// `ownerReferences` a client reads them by.
async fn owned_replica_set_names(
    config: &Kubeconfig,
    case: &str,
    name: &str,
) -> Vec<String> {
    let listed = dial(config, case, "GET", &apps_path("replicasets"), None).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: the replicasets collection must be served, got {listed:?}"
    );
    listed.body["items"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|held| {
            held["metadata"]["ownerReferences"]
                .as_array()
                .is_some_and(|owners| owners.iter().any(|owner| owner["name"] == json!(name)))
        })
        .filter_map(|held| held["metadata"]["name"].as_str().map(str::to_string))
        .collect()
}

#[tokio::test]
async fn a_deployment_reports_both_the_observations_its_controller_maintains() {
    for row in ROWS {
        let Row { case, cluster, name, replicas, nodes, .. } = row;
        let (router, engine, config) = published_cluster(cluster).await;
        if *nodes {
            active_nodegroup(&router, cluster, "workers").await;
            register_nodes(
                &engine,
                cluster,
                "workers",
                &[
                    instance("i-0aaa1111aaa1111aa", "us-west-2a", "t3.medium", "10.0.1.11"),
                    instance("i-0bbb2222bbb2222bb", "us-west-2b", "m5.large", "10.0.2.22"),
                ],
            );
        }
        let created = dial(
            &config,
            case,
            "POST",
            &apps_path("deployments"),
            Some(&manifest(row)),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: the Deployment must be created, got {created:?}"
        );

        // The replicas reaching their node is clock-owed work, so the row's expected
        // availability is WAITED FOR as a condition rather than at a moment.
        let deadline = Instant::now() + DEADLINE;
        let mut read = read_deployment(&config, case, name).await;
        loop {
            if condition(&read, "Available")["status"] == json!(row.available) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the Available condition to stand at {:?}, the last \
                 read answered {read:?}",
                row.available
            );
            tokio::time::sleep(POLL_INTERVAL).await;
            read = read_deployment(&config, case, name).await;
        }

        // BOTH observations, and no third one.
        assert_eq!(
            condition_types(&read),
            vec!["Available".to_string(), "Progressing".to_string()],
            "case {case:?}: expected the two conditions a Deployment's controller \
             maintains, got {read:?}"
        );
        let available = condition(&read, "Available");
        assert_eq!(
            (available["status"].clone(), available["reason"].clone()),
            (json!(row.available), json!(row.available_reason)),
            "case {case:?}: expected the availability {:?} for reason {:?}, got {available}",
            row.available,
            row.available_reason
        );
        let progressing = condition(&read, "Progressing");
        assert_eq!(
            (progressing["status"].clone(), progressing["reason"].clone()),
            (json!("True"), json!(row.progressing_reason)),
            "case {case:?}: expected the rollout reported as progressing for reason {:?}, \
             got {progressing}",
            row.progressing_reason
        );
        // The sentence names the ReplicaSet of the revision being rolled out, which is
        // one the Deployment OWNS rather than a name written out in this test.
        let owned = owned_replica_set_names(&config, case, name).await;
        let message = progressing["message"].as_str().unwrap_or_default().to_string();
        let named = owned.iter().find(|revision| {
            message == format!("ReplicaSet \"{revision}\" {}", row.progressing_sentence)
        });
        assert!(
            named.is_some(),
            "case {case:?}: expected the sentence to name one of the Deployment's own \
             ReplicaSets {owned:?} followed by {:?}, got {message:?}",
            row.progressing_sentence
        );
        // The replicas the condition is an observation OF are the ones the Deployment
        // asked for, so the case is about the count it states rather than about one.
        assert_eq!(
            read["spec"]["replicas"],
            json!(replicas),
            "case {case:?}: the Deployment must stand at the replicas it asked for, got \
             {read:?}"
        );
    }
}
