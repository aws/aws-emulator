// SPDX-License-Identifier: CC0-1.0

//! The WHOLE flow a client deploys a workload with, driven as one sequence: create the cluster
//! and the node group, apply a namespace, a ConfigMap and a Deployment, expose it with a
//! ClusterIP Service, and fetch that Service from a second pod by its cluster-local DNS name.
//!
//! The RULE under test: **every stage of that flow SETTLES for a client that polls it — a
//! cluster created in `CREATING` reaches `ACTIVE` and advertises the
//! `kubernetesNetworkConfig.serviceIpv4Cidr` its Service addresses come out of, a managed node
//! group created in `CREATING` reaches `ACTIVE` and registers a node labelled
//! `eks.amazonaws.com/nodegroup=<nodegroupName>`, and a Deployment's replica reaches phase
//! `Running` with its container ready and never restarted on that node — and the objects the
//! flow then reads agree with one another: the ConfigMap reads back byte for byte as applied
//! and is readable in the container as one file per key, so the server the container runs over
//! the mount serves those bytes; the Service is allocated a `spec.clusterIP` inside the block
//! the cluster advertises; the pod holds an address out of one of the cluster's own subnet
//! blocks; the Service's `EndpointSlice` reports exactly the ready pod's address; and the
//! client pod's request to `<service>.<namespace>.svc.cluster.local` comes back with the
//! ConfigMap's bytes and nothing else.**
//!
//! Each of those relationships has a suite of its own that pins it in depth — the lifecycle
//! spans ([`crate::eks_nodegroup_lifecycle_convergence`]), the node a group registers
//! ([`crate::eks_nodegroup_nodes_join_the_cluster_api`]), a pod's address
//! ([`crate::eks_pod_address_is_a_vpc_subnet_address`]), a Service's slices
//! ([`crate::eks_service_endpoint_slices`]), and the projection of a ConfigMap volume onto a
//! document root ([`crate::eks_config_map_volume_is_served_through_its_service`], which maps a
//! key onto a path and serves bytes that are not ASCII). What none of them does, and what this
//! suite is for, is driving the stages TOGETHER: a client that deploys the ordinary way waits
//! out each stage before it can read the next, so a flow whose stages settle one at a time is
//! only observable as one sequence.
//!
//! Three crates have to agree for it to hold — Amazon EKS serves the cluster's Kubernetes API,
//! runs the containers and allocates the Service addresses, Amazon EC2 owns the subnets the
//! nodes sit in and the pool every pod address comes out of (a pod with no address is behind no
//! Service), and Amazon ECR Public serves the image the pods run — so the suite lives here
//! rather than in any one of them.
//!
//! The rows differ along what the rule generalises over: HOW MANY keys the ConfigMap carries
//! and under what NAMES (one key served as the server's own default document, two keys each
//! fetched by its own path), what the value IS (a line of text, a line of markup, several lines
//! at once), WHERE the volume is mounted, and which PORT the server and the Service in front of
//! it answer on — the last two fixed by the sibling suite and varied here.
//!
//! The control-plane harness is the test crate's own (`eks_wire`), the Kubernetes half the one
//! HTTP/1.1 exchange `eks_service_endpoints` owns, and the log read the one
//! `eks_in_cluster_service_fetch` owns. Every wait is for a CONDITION, re-read until it holds
//! or a generous deadline passes; nothing here measures elapsed time.

use std::sync::Arc;

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Map, Value};

use crate::eks_in_cluster_service_fetch::container_log;
use crate::eks_pod_address_is_a_vpc_subnet_address::subnet_block;
use crate::eks_service_endpoints::{
    api_until, default_subnets, k8s, read_until, BOOT_STACK_SIZE,
};
use crate::eks_wire::{cluster_body, eks, role_arn};
use crate::query_wire::block_contains;

/// The namespace every object of this suite lives in: one the client CREATES, the way a client
/// that deploys a workload does, rather than the one Kubernetes makes with a cluster.
const NAMESPACE: &str = "applied-workload";

/// The node group the workloads of this suite run on.
const NODEGROUP: &str = "applied";

/// The label a managed node group's node carries, naming the group it belongs to.
const NODEGROUP_LABEL: &str = "eks.amazonaws.com/nodegroup";

/// The label the EndpointSlice controller puts on every slice it publishes, which a client
/// selects one Service's slices by.
const SERVICE_NAME_LABEL: &str = "kubernetes.io/service-name";

/// The image every pod of this suite runs: a release the public gallery this emulator serves
/// publishes, whose own shell and small web server are the programs these manifests name.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The client pod that fetches every Service of the table.
const CLIENT_POD: &str = "client";

/// One row: the ConfigMap a workload serves, where its volume is mounted, the port the server
/// in the pod and the Service in front of it answer on, and what the client asks that Service
/// for.
struct Row {
    case: &'static str,
    /// The name the row's ConfigMap, Deployment and Service all carry.
    name: &'static str,
    /// The ConfigMap's `data`, as applied: one entry per key.
    data: &'static [(&'static str, &'static str)],
    /// Where the ConfigMap volume is mounted, which is also the server's document root.
    mount: &'static str,
    /// The port the server listens on, the Service's `port` and its `targetPort`.
    port: i64,
    /// Each request the client makes against this row's Service: the path it asks for, and
    /// the ConfigMap key whose bytes must come back.
    fetches: &'static [(&'static str, &'static str)],
}

/// The rows.
const ROWS: &[Row] = &[
    Row {
        case: "one key, served as the server's own default document",
        name: "web",
        data: &[("index.html", "the page the ConfigMap holds\n")],
        mount: "/www",
        port: 8080,
        fetches: &[("/", "index.html")],
    },
    Row {
        case: "two keys, each a file of the mount fetched by its own path",
        name: "home",
        data: &[
            ("home.html", "<html><body>home of the cluster</body></html>\n"),
            ("about.html", "<html><body>about this cluster</body></html>\n"),
        ],
        mount: "/srv/site",
        port: 8081,
        fetches: &[("/home.html", "home.html"), ("/about.html", "about.html")],
    },
    Row {
        case: "a value of several lines, served under a name of its own",
        name: "notes",
        data: &[("notes.txt", "first line\nsecond line\nthird line\n")],
        mount: "/data",
        port: 8082,
        fetches: &[("/notes.txt", "notes.txt")],
    },
];

/// The value `row`'s ConfigMap holds under `key`.
fn value_of(row: &Row, key: &str) -> &'static str {
    row.data
        .iter()
        .find(|(held, _)| *held == key)
        .map(|(_, value)| *value)
        .unwrap_or_else(|| panic!("case {:?}: the table must hold the key {key:?}", row.case))
}

/// `row`'s `data`, as the object a client applies and reads back.
fn data_of(row: &Row) -> Value {
    let mut data = Map::new();
    for (key, value) in row.data {
        data.insert((*key).to_string(), json!(value));
    }
    Value::Object(data)
}

/// The ConfigMap `row` applies.
fn config_map(row: &Row) -> Value {
    json!({
        "apiVersion": "v1",
        "kind": "ConfigMap",
        "metadata": { "name": row.name },
        "data": data_of(row),
    })
}

/// The Deployment `row` applies: one replica whose container mounts the ConfigMap volume and
/// runs the small server over it, so the bytes it serves are the ones the kubelet projected.
fn deployment(row: &Row) -> Value {
    json!({
        "apiVersion": "apps/v1",
        "kind": "Deployment",
        "metadata": { "name": row.name },
        "spec": {
            "replicas": 1,
            "selector": { "matchLabels": { "app": row.name } },
            "template": {
                "metadata": { "labels": { "app": row.name } },
                "spec": {
                    "volumes": [{
                        "name": "content",
                        "configMap": { "name": row.name },
                    }],
                    "containers": [{
                        "name": "web",
                        "image": IMAGE,
                        "command": [
                            "httpd",
                            "-f",
                            "-p",
                            row.port.to_string(),
                            "-h",
                            row.mount,
                        ],
                        "ports": [{ "containerPort": row.port }],
                        "volumeMounts": [{
                            "name": "content",
                            "mountPath": row.mount,
                        }],
                    }],
                },
            },
        },
    })
}

/// The ClusterIP Service `row` exposes its Deployment through.
fn service(row: &Row) -> Value {
    json!({
        "apiVersion": "v1",
        "kind": "Service",
        "metadata": { "name": row.name },
        "spec": {
            "type": "ClusterIP",
            "selector": { "app": row.name },
            "ports": [{ "port": row.port, "targetPort": row.port }],
        },
    })
}

/// How one fetch of the table is reported in the client's log.
fn marker(row: &Row, index: usize) -> String {
    format!("{}-{index}", row.name)
}

/// The client pod: one program that fetches every Service of the table by its cluster-local
/// DNS name, writing each answer's bytes between a pair of lines naming the fetch — so a value
/// of several lines is read back as it was served.
fn client_pod() -> Value {
    let mut lines: Vec<String> = Vec::new();
    for row in ROWS {
        for (index, (path, _)) in row.fetches.iter().enumerate() {
            let marker = marker(row, index);
            lines.push(format!("echo \"BEGIN {marker}\""));
            lines.push(format!(
                "wget -q -O - http://{}.{NAMESPACE}.svc.cluster.local:{}{path}",
                row.name, row.port
            ));
            lines.push(format!("echo \"END {marker}\""));
        }
    }
    json!({
        "apiVersion": "v1",
        "kind": "Pod",
        "metadata": { "name": CLIENT_POD },
        "spec": {
            "restartPolicy": "Never",
            "containers": [{
                "name": "client",
                "image": IMAGE,
                "command": ["sh", "-c", lines.join("\n")],
            }],
        },
    })
}

/// The bytes the client's log carries for the fetch `marker`.
fn fetched(log: &str, marker: &str) -> String {
    let begin = format!("BEGIN {marker}\n");
    let end = format!("END {marker}\n");
    let (_, after) = log.split_once(begin.as_str()).unwrap_or_else(|| {
        panic!("case {marker:?}: the client must report the fetch it made, got {log:?}")
    });
    let (body, _) = after.split_once(end.as_str()).unwrap_or_else(|| {
        panic!("case {marker:?}: the client's report must be closed, got {log:?}")
    });
    body.to_string()
}

/// The addresses a Service's slices report as READY backends, in the order they are published.
fn ready_addresses(slices: &Value) -> Vec<String> {
    slices["items"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .flat_map(|slice| {
            slice["endpoints"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
        })
        .filter(|endpoint| endpoint["conditions"]["ready"] == json!(true))
        .flat_map(|endpoint| {
            endpoint["addresses"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
        })
        .filter_map(|address| address.as_str().map(str::to_string))
        .collect()
}

#[test]
fn an_applied_deployment_serves_its_config_map_through_a_cluster_ip_service() {
    std::thread::Builder::new()
        .name("eks-config-map-served".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_io()
                .enable_time()
                .build()
                .expect("a current-thread runtime");

            // THE CLUSTER: created over the account's own subnets, polled until it settles.
            let subnets = default_subnets(&router, &runtime);
            let blocks: Vec<String> = subnets
                .iter()
                .map(|subnet| subnet_block(&router, &runtime, subnet))
                .collect();
            let cluster = "applied-workload-host";
            let created = eks(
                &router,
                &runtime,
                "POST",
                "/clusters",
                Some(cluster_body(cluster, &subnets)),
            );
            assert_eq!(
                created.status, 200,
                "setup: the cluster must be created, got {created:?} ({})",
                created.message()
            );
            assert_eq!(
                created.body["cluster"]["status"],
                json!("CREATING"),
                "setup: a cluster is created before it is ready, got {}",
                created.body["cluster"]
            );
            let active = read_until(
                "the cluster to reach ACTIVE with its API server address and its Service CIDR \
                 block published",
                || eks(&router, &runtime, "GET", &format!("/clusters/{cluster}"), None),
                |answer| {
                    answer.body["cluster"]["status"] == json!("ACTIVE")
                        && answer.body["cluster"]["endpoint"].is_string()
                        && answer.body["cluster"]["kubernetesNetworkConfig"]["serviceIpv4Cidr"]
                            .is_string()
                },
            );
            let endpoint = active.body["cluster"]["endpoint"]
                .as_str()
                .expect("the published API server address")
                .to_string();
            let service_block = active.body["cluster"]["kubernetesNetworkConfig"]
                ["serviceIpv4Cidr"]
                .as_str()
                .expect("the advertised Service CIDR block")
                .to_string();

            // THE NODE GROUP: created, polled until it settles, and reported by the cluster's
            // own API as a node that names the group it belongs to.
            let nodegroup = eks(
                &router,
                &runtime,
                "POST",
                &format!("/clusters/{cluster}/node-groups"),
                Some(json!({
                    "nodegroupName": NODEGROUP,
                    "nodeRole": role_arn("eksNodeRole"),
                    "subnets": subnets,
                    "scalingConfig": { "minSize": 1, "maxSize": 1, "desiredSize": 1 },
                    "instanceTypes": ["t3.medium"],
                    "amiType": "AL2023_x86_64_STANDARD",
                    "capacityType": "ON_DEMAND",
                    "diskSize": 20,
                })),
            );
            assert_eq!(
                nodegroup.status, 200,
                "setup: the node group must be created, got {nodegroup:?} ({})",
                nodegroup.message()
            );
            assert_eq!(
                nodegroup.body["nodegroup"]["status"],
                json!("CREATING"),
                "setup: a node group is created before it is ready, got {}",
                nodegroup.body["nodegroup"]
            );
            read_until(
                "the node group to reach ACTIVE",
                || {
                    eks(
                        &router,
                        &runtime,
                        "GET",
                        &format!("/clusters/{cluster}/node-groups/{NODEGROUP}"),
                        None,
                    )
                },
                |answer| answer.body["nodegroup"]["status"] == json!("ACTIVE"),
            );
            let nodes = api_until(
                &runtime,
                &endpoint,
                "the cluster to report the node its node group registered",
                "/api/v1/nodes",
                |body| {
                    body["items"]
                        .as_array()
                        .is_some_and(|items| !items.is_empty())
                },
            );
            assert_eq!(
                nodes["items"][0]["metadata"]["labels"][NODEGROUP_LABEL],
                json!(NODEGROUP),
                "the registered node must name the node group it belongs to, got {}",
                nodes["items"][0]["metadata"]
            );

            // THE NAMESPACE the workloads are applied into, created the way a client creates
            // one.
            let namespace = k8s(
                &runtime,
                &endpoint,
                "the namespace",
                "POST",
                "/api/v1/namespaces",
                Some(&json!({
                    "apiVersion": "v1",
                    "kind": "Namespace",
                    "metadata": { "name": NAMESPACE },
                })),
            );
            assert_eq!(
                namespace.status, 201,
                "setup: the namespace must be created, got {namespace:?}"
            );

            // THE WORKLOADS: every row's ConfigMap, Deployment and Service, applied the way a
            // client applies a manifest.
            for row in ROWS {
                for (what, path, body) in [
                    (
                        "the ConfigMap",
                        format!("/api/v1/namespaces/{NAMESPACE}/configmaps"),
                        config_map(row),
                    ),
                    (
                        "the Deployment",
                        format!("/apis/apps/v1/namespaces/{NAMESPACE}/deployments"),
                        deployment(row),
                    ),
                    (
                        "the Service",
                        format!("/api/v1/namespaces/{NAMESPACE}/services"),
                        service(row),
                    ),
                ] {
                    let answered = k8s(&runtime, &endpoint, what, "POST", &path, Some(&body));
                    assert_eq!(
                        answered.status, 201,
                        "case {:?}: {what} must be created, got {answered:?}",
                        row.case
                    );
                }
            }

            // WHAT EACH ROW'S OBJECTS REPORT once the rollout has settled.
            let mut pod_addresses: Vec<(&str, String)> = Vec::new();
            for row in ROWS {
                let case = row.case;
                api_until(
                    &runtime,
                    &endpoint,
                    &format!("case {case:?}: the Deployment to report its replica ready"),
                    &format!(
                        "/apis/apps/v1/namespaces/{NAMESPACE}/deployments/{}",
                        row.name
                    ),
                    |body| body["status"]["readyReplicas"] == json!(1),
                );

                // THE CONFIGMAP READS BACK EXACTLY AS APPLIED.
                let held = k8s(
                    &runtime,
                    &endpoint,
                    "the ConfigMap",
                    "GET",
                    &format!("/api/v1/namespaces/{NAMESPACE}/configmaps/{}", row.name),
                    None,
                );
                assert_eq!(
                    held.body["data"],
                    data_of(row),
                    "case {case:?}: the ConfigMap's data must read back as applied, got {held:?}"
                );

                // THE POD: running, ready, never restarted, addressed out of a subnet of the
                // cluster, and on the node the node group registered.
                let listed = k8s(
                    &runtime,
                    &endpoint,
                    "the pods of the workload",
                    "GET",
                    &format!(
                        "/api/v1/namespaces/{NAMESPACE}/pods?labelSelector=app%3D{}",
                        row.name
                    ),
                    None,
                );
                let items = listed.body["items"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                assert_eq!(
                    items.len(),
                    1,
                    "case {case:?}: the Deployment's one replica must be one pod, got {listed:?}"
                );
                let pod = items[0].clone();
                assert_eq!(
                    pod["status"]["phase"],
                    json!("Running"),
                    "case {case:?}: the replica must be running, got {}",
                    pod["status"]
                );
                let container = pod["status"]["containerStatuses"][0].clone();
                assert_eq!(
                    (container["ready"].clone(), container["restartCount"].clone()),
                    (json!(true), json!(0)),
                    "case {case:?}: the container must be ready and never restarted, got \
                     {container}"
                );
                let address = pod["status"]["podIP"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: the pod must report its address, got {pod}")
                    })
                    .to_string();
                assert!(
                    blocks.iter().any(|block| block_contains(block, &address)),
                    "case {case:?}: expected an address out of one of the cluster's subnet \
                     blocks {blocks:?}, got {address:?}"
                );
                assert_eq!(
                    pod["spec"]["nodeName"], nodes["items"][0]["metadata"]["name"],
                    "case {case:?}: the replica must be scheduled onto the registered node, got \
                     {}",
                    pod["spec"]
                );

                // THE SERVICE: addressed out of the block the cluster advertises.
                let exposed = k8s(
                    &runtime,
                    &endpoint,
                    "the Service",
                    "GET",
                    &format!("/api/v1/namespaces/{NAMESPACE}/services/{}", row.name),
                    None,
                );
                let cluster_ip = exposed.body["spec"]["clusterIP"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: the Service must report its address, got {exposed:?}"
                        )
                    })
                    .to_string();
                assert!(
                    block_contains(&service_block, &cluster_ip),
                    "case {case:?}: expected an address inside the advertised block \
                     {service_block}, got {cluster_ip:?}"
                );

                // ITS ENDPOINT SLICE: exactly the ready pod's address.
                let slices = api_until(
                    &runtime,
                    &endpoint,
                    &format!("case {case:?}: the Service's slices to carry its ready backend"),
                    &format!(
                        "/apis/discovery.k8s.io/v1/namespaces/{NAMESPACE}/endpointslices\
                         ?labelSelector={SERVICE_NAME_LABEL}%3D{}",
                        row.name
                    ),
                    |body| !ready_addresses(body).is_empty(),
                );
                assert_eq!(
                    ready_addresses(&slices),
                    vec![address.clone()],
                    "case {case:?}: the Service's ready backends must be exactly the pod's \
                     address, got {slices}"
                );
                pod_addresses.push((row.name, address));
            }

            // THE CLIENT: one pod that fetches every Service by its cluster-local DNS name.
            let client = k8s(
                &runtime,
                &endpoint,
                "the client pod",
                "POST",
                &format!("/api/v1/namespaces/{NAMESPACE}/pods"),
                Some(&client_pod()),
            );
            assert_eq!(
                client.status, 201,
                "the client pod must be created, got {client:?}"
            );
            let concluded = api_until(
                &runtime,
                &endpoint,
                "the client pod to reach a terminal phase",
                &format!("/api/v1/namespaces/{NAMESPACE}/pods/{CLIENT_POD}"),
                |body| {
                    body["status"]["phase"] == json!("Succeeded")
                        || body["status"]["phase"] == json!("Failed")
                },
            );
            let (log_status, written) = container_log(
                &runtime,
                &endpoint,
                &format!("/api/v1/namespaces/{NAMESPACE}/pods/{CLIENT_POD}/log"),
            );
            assert_eq!(
                log_status, 200,
                "the client pod's log must be served, got {log_status} with {written:?}"
            );
            assert_eq!(
                concluded["status"]["phase"],
                json!("Succeeded"),
                "the client's every request must have been served, got {} with the log \
                 {written:?}",
                concluded["status"]
            );

            // WHAT CAME BACK: the ConfigMap's bytes, for every fetch of the table.
            for row in ROWS {
                for (index, (path, key)) in row.fetches.iter().enumerate() {
                    let marker = marker(row, index);
                    let body = fetched(&written, &marker);
                    assert_eq!(
                        body,
                        value_of(row, key),
                        "case {:?}: expected {path} to serve the bytes the ConfigMap holds \
                         under {key:?}, got {body:?} out of {written:?}",
                        row.case
                    );
                }
            }
            assert_eq!(
                pod_addresses.len(),
                ROWS.len(),
                "every row of the table must have been reached, got {pod_addresses:?}"
            );
        })
        .expect("spawn the eks config-map-served thread")
        .join()
        .expect("the eks config-map-served thread");
}
