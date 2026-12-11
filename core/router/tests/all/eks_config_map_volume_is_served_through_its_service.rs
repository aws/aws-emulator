// SPDX-License-Identifier: CC0-1.0

//! A workload that serves a CONFIG MAP: the bytes a client put in a ConfigMap, mounted into
//! the pod as a volume and served by the pod's own web server, read back through the Service
//! in front of it.
//!
//! The RULE under test: **a `configMap` volume makes the ConfigMap's entries readable as FILES
//! inside every container that mounts it — each entry at the key's own name, or at the `path`
//! an `items` entry maps that key to — so a static web server whose document root is that
//! mount point serves those entries unchanged, byte for byte, under the paths they are
//! readable at; the Service in front of the pod is allocated an address out of the cluster's
//! own service CIDR, publishes the ready pod's address in its `EndpointSlice`, and carries a
//! request made to the Service's cluster-local DNS name to that pod, so a second pod of the
//! cluster reads back exactly the bytes the ConfigMap holds.**
//!
//! The rows differ along what the rule generalises over: HOW the ConfigMap's entry reaches the
//! document root (every key by its own name, and one key MAPPED to a path of its own), WHICH
//! document the client asks for (the directory, and a document by its own name), and the bytes
//! the entry holds (markup, text with no trailing terminator, and a value whose bytes are not
//! ASCII).
//!
//! Three crates have to agree for that to hold — Amazon EKS serves the cluster's Kubernetes
//! API, materialises the volume into the container and runs the pods' programs, Amazon EC2
//! owns the subnets the node sits in and the pool a pod's address comes out of, and Amazon ECR
//! Public serves the image the pods run — so the suite lives here rather than in any one of
//! them. The control-plane harness is the test crate's own (`eks_wire`), the Kubernetes half
//! the one HTTP/1.1 exchange `eks_service_endpoints` owns, and the log read the one
//! `eks_in_cluster_service_fetch` owns. Every wait is for a CONDITION, re-read until it holds
//! or a generous deadline passes; nothing here measures elapsed time.

use std::net::Ipv4Addr;
use std::sync::Arc;

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};

use crate::eks_in_cluster_service_fetch::{container_log, one};
use crate::eks_service_endpoints::{api_until, default_subnets, k8s, read_until, BOOT_STACK_SIZE};
use crate::eks_wire::{cluster_body, eks, role_arn};

/// The namespace every object of this suite lives in: one the client creates, rather than the
/// namespace a cluster is created with, because a manifest a client applies names its own.
const NAMESPACE: &str = "serving-site";

/// The node group the pods of this suite run on.
const NODEGROUP: &str = "serving";

/// The image the pods run: a release the public gallery this emulator serves publishes, whose
/// own small web server is the program the workloads below start.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The directory each workload mounts its ConfigMap at and serves, and the port its server
/// listens on — which is also the port the Service in front of it answers on.
const DOCUMENT_ROOT: &str = "/www";
const SERVER_PORT: i64 = 8080;

/// The entries of the ConfigMap the first workload serves, each under the key that is its file
/// name in the volume. The bytes carry no trailing terminator, markup and non-ASCII text,
/// because what a ConfigMap holds is what the client put in it.
const INDEX_KEY: &str = "index.html";
const INDEX_BODY: &str = "<h1>served from a config map</h1>";
const NOTES_KEY: &str = "notes.txt";
const NOTES_BODY: &str = "notes \u{00e9}tendues, with no trailing terminator";

/// The entry of the ConfigMap the second workload serves, and the path its volume MAPS that
/// key to — the key's own name is not a document name, so only the mapping makes it one.
const MAPPED_KEY: &str = "page";
const MAPPED_BODY: &str = "mapped onto the document root";

/// The ConfigMap `name` holding `data`.
fn config_map(name: &str, data: Value) -> Value {
    json!({
        "apiVersion": "v1",
        "kind": "ConfigMap",
        "metadata": { "name": name },
        "data": data,
    })
}

/// A one-replica Deployment whose pod mounts `volume` at the document root and runs the small
/// web server over it, with `app=<name>` on the pod so the Service in front of it selects it.
fn deployment(name: &str, volume: Value) -> Value {
    json!({
        "apiVersion": "apps/v1",
        "kind": "Deployment",
        "metadata": { "name": name },
        "spec": {
            "replicas": 1,
            "selector": { "matchLabels": { "app": name } },
            "template": {
                "metadata": { "labels": { "app": name } },
                "spec": {
                    "volumes": [volume],
                    "containers": [{
                        "name": "web",
                        "image": IMAGE,
                        "command": [
                            "httpd", "-f", "-p", "8080", "-h", DOCUMENT_ROOT,
                        ],
                        "ports": [{ "containerPort": SERVER_PORT }],
                        "volumeMounts": [{ "name": "site", "mountPath": DOCUMENT_ROOT }],
                    }],
                },
            },
        },
    })
}

/// The ClusterIP Service in front of the Deployment `name`.
fn service(name: &str) -> Value {
    json!({
        "apiVersion": "v1",
        "kind": "Service",
        "metadata": { "name": name },
        "spec": {
            "type": "ClusterIP",
            "selector": { "app": name },
            "ports": [{ "port": SERVER_PORT, "targetPort": SERVER_PORT }],
        },
    })
}

/// One row of the fetch table: the case, the marker the client's program reports it under, the
/// Service it addresses, the path it asks for, and the bytes that must come back.
struct Row {
    case: &'static str,
    marker: &'static str,
    service: &'static str,
    path: &'static str,
    body: &'static str,
}

/// The rows. Every one of them reaches a document that came out of a ConfigMap and nothing a
/// container's own program wrote.
const ROWS: &[Row] = &[
    Row {
        case: "the directory, served by the ConfigMap entry named like the document a static \
               server answers a directory with",
        marker: "ROOT",
        service: "keyed",
        path: "/",
        body: INDEX_BODY,
    },
    Row {
        case: "a second entry of the same ConfigMap, by its own name",
        marker: "NOTES",
        service: "keyed",
        path: "/notes.txt",
        body: NOTES_BODY,
    },
    Row {
        case: "a key MAPPED to a document path by the volume's items",
        marker: "MAPPED",
        service: "mapped",
        path: "/index.html",
        body: MAPPED_BODY,
    },
    Row {
        case: "the directory of the workload whose only document is a mapped key",
        marker: "MAPPEDROOT",
        service: "mapped",
        path: "/",
        body: MAPPED_BODY,
    },
];

/// The client pod: one program that fetches every row through the Service's cluster-local DNS
/// name and reports what came back under that row's marker.
fn client_pod() -> Value {
    let lines: Vec<String> = ROWS
        .iter()
        .map(|row| {
            format!(
                "echo \"{marker}:$(wget -q -O - \
                 http://{service}.{NAMESPACE}.svc.cluster.local:{SERVER_PORT}{path})\"",
                marker = row.marker,
                service = row.service,
                path = row.path,
            )
        })
        .collect();
    json!({
        "apiVersion": "v1",
        "kind": "Pod",
        "metadata": { "name": "client" },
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

/// Whether the address `address` lies inside the CIDR block `block`, written as `a.b.c.d/len`.
///
/// Read rather than matched on text: the block is the one the cluster reports as its
/// `serviceIpv4Cidr`, and a Service's address is inside it or it is not.
fn inside(block: &str, address: &str) -> bool {
    let Some((network, length)) = block.split_once('/') else {
        return false;
    };
    let (Ok(network), Ok(length), Ok(address)) = (
        network.parse::<Ipv4Addr>(),
        length.parse::<u32>(),
        address.parse::<Ipv4Addr>(),
    ) else {
        return false;
    };
    if length > 32 {
        return false;
    }
    let mask = if length == 0 {
        0
    } else {
        u32::MAX << (32 - length)
    };
    u32::from(network) & mask == u32::from(address) & mask
}

/// The `EndpointSlice` the endpoints controller published for the Service `name`: the slice of
/// the namespace that carries the Service's own name label.
fn endpoint_slice_of(slices: &Value, name: &str) -> Option<Value> {
    slices["items"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .find(|slice| {
            slice["metadata"]["labels"]["kubernetes.io/service-name"] == json!(name)
        })
        .cloned()
}

/// The addresses a published slice reports as READY, which is the set a Service carries traffic
/// to.
fn ready_addresses(slice: &Value) -> Vec<String> {
    slice["endpoints"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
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
fn a_config_maps_bytes_are_served_by_the_pod_that_mounts_it_and_reached_through_its_service() {
    std::thread::Builder::new()
        .name("eks-config-map-serving".to_string())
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

            let subnets = default_subnets(&router, &runtime);
            let cluster = "config-map-serving-host";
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
            let active = read_until(
                "the cluster to reach ACTIVE with its API server address published",
                || eks(&router, &runtime, "GET", &format!("/clusters/{cluster}"), None),
                |answer| {
                    answer.body["cluster"]["status"] == json!("ACTIVE")
                        && answer.body["cluster"]["endpoint"].is_string()
                },
            );
            let endpoint = active.body["cluster"]["endpoint"]
                .as_str()
                .expect("the published API server address")
                .to_string();
            // The block every Service of this cluster is addressed out of, as the control
            // plane reports it: what a Service's own address has to lie inside.
            let service_cidr = active.body["cluster"]["kubernetesNetworkConfig"]
                ["serviceIpv4Cidr"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "setup: the cluster must report its service CIDR, got {:?}",
                        active.body["cluster"]["kubernetesNetworkConfig"]
                    )
                })
                .to_string();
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
                })),
            );
            assert_eq!(
                nodegroup.status, 200,
                "setup: the node group must be created, got {nodegroup:?} ({})",
                nodegroup.message()
            );
            api_until(
                &runtime,
                &endpoint,
                "the cluster to report the node its node group launched",
                "/api/v1/nodes",
                |body| {
                    body["items"]
                        .as_array()
                        .is_some_and(|items| !items.is_empty())
                },
            );

            // THE NAMESPACE the client puts its own objects in.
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

            // THE CONFIG MAPS, the workloads that mount them, and the Services in front of
            // them. Each workload's container runs the small web server over the mount point
            // and writes no document of its own, so everything served below came out of a
            // ConfigMap.
            let objects: Vec<(&str, String, Value)> = vec![
                (
                    "the keyed ConfigMap",
                    format!("/api/v1/namespaces/{NAMESPACE}/configmaps"),
                    config_map(
                        "keyed",
                        json!({ INDEX_KEY: INDEX_BODY, NOTES_KEY: NOTES_BODY }),
                    ),
                ),
                (
                    "the mapped ConfigMap",
                    format!("/api/v1/namespaces/{NAMESPACE}/configmaps"),
                    config_map("mapped", json!({ MAPPED_KEY: MAPPED_BODY })),
                ),
                (
                    "the Deployment over the keyed ConfigMap",
                    format!("/apis/apps/v1/namespaces/{NAMESPACE}/deployments"),
                    deployment(
                        "keyed",
                        json!({ "name": "site", "configMap": { "name": "keyed" } }),
                    ),
                ),
                (
                    "the Deployment over the mapped ConfigMap",
                    format!("/apis/apps/v1/namespaces/{NAMESPACE}/deployments"),
                    deployment(
                        "mapped",
                        json!({
                            "name": "site",
                            "configMap": {
                                "name": "mapped",
                                "items": [{ "key": MAPPED_KEY, "path": INDEX_KEY }],
                            },
                        }),
                    ),
                ),
                (
                    "the Service over the keyed workload",
                    format!("/api/v1/namespaces/{NAMESPACE}/services"),
                    service("keyed"),
                ),
                (
                    "the Service over the mapped workload",
                    format!("/api/v1/namespaces/{NAMESPACE}/services"),
                    service("mapped"),
                ),
            ];
            for (what, path, body) in &objects {
                let answered = k8s(&runtime, &endpoint, what, "POST", path, Some(body));
                assert_eq!(
                    answered.status, 201,
                    "setup: {what} must be created, got {answered:?}"
                );
            }

            // Every replica RUNNING and ready, which is what puts its address behind the
            // Service: the rollout is clock-owed work, so the condition is polled.
            for workload in ["keyed", "mapped"] {
                api_until(
                    &runtime,
                    &endpoint,
                    &format!("the {workload} Deployment to report its replica ready"),
                    &format!(
                        "/apis/apps/v1/namespaces/{NAMESPACE}/deployments/{workload}"
                    ),
                    |body| body["status"]["readyReplicas"] == json!(1),
                );
            }

            // THE SERVICE'S OWN ADDRESS, out of the block the control plane reports, and the
            // READY endpoint the controller publishes for it: the pod's own address and no
            // other.
            let served = k8s(
                &runtime,
                &endpoint,
                "the keyed Service",
                "GET",
                &format!("/api/v1/namespaces/{NAMESPACE}/services/keyed"),
                None,
            );
            let cluster_ip = served.body["spec"]["clusterIP"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("the Service must report its address, got {served:?}")
                })
                .to_string();
            assert!(
                inside(&service_cidr, &cluster_ip),
                "case \"the Service's own address\": expected an address inside the cluster's \
                 service CIDR {service_cidr:?}, got {cluster_ip:?}"
            );
            let pods = k8s(
                &runtime,
                &endpoint,
                "the pods of the keyed workload",
                "GET",
                &format!("/api/v1/namespaces/{NAMESPACE}/pods"),
                None,
            );
            let pod_address = pods.body["items"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .filter(|pod| {
                    pod["metadata"]["labels"]["app"] == json!("keyed")
                })
                .filter_map(|pod| pod["status"]["podIP"].as_str().map(str::to_string))
                .next()
                .unwrap_or_else(|| {
                    panic!("the running pod must report an address, got {pods:?}")
                });
            let slices = api_until(
                &runtime,
                &endpoint,
                "the keyed Service's EndpointSlice to carry its ready pod",
                &format!("/apis/discovery.k8s.io/v1/namespaces/{NAMESPACE}/endpointslices"),
                |body| {
                    endpoint_slice_of(body, "keyed")
                        .is_some_and(|slice| !ready_addresses(&slice).is_empty())
                },
            );
            let slice = endpoint_slice_of(&slices, "keyed")
                .unwrap_or_else(|| panic!("the published slice, got {slices:?}"));
            assert_eq!(
                ready_addresses(&slice),
                vec![pod_address.clone()],
                "case \"the Service's ready endpoints\": expected the serving pod's own \
                 address {pod_address:?}, got the slice {slice:?}"
            );

            // THE CLIENT: one pod whose program fetches every row through the Service's
            // cluster-local DNS name.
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
            api_until(
                &runtime,
                &endpoint,
                "the client pod to reach a terminal phase",
                &format!("/api/v1/namespaces/{NAMESPACE}/pods/client"),
                |body| {
                    body["status"]["phase"] == json!("Succeeded")
                        || body["status"]["phase"] == json!("Failed")
                },
            );
            let (log_status, written) = container_log(
                &runtime,
                &endpoint,
                &format!("/api/v1/namespaces/{NAMESPACE}/pods/client/log"),
            );
            assert_eq!(
                log_status, 200,
                "the client pod's log must be served, got {log_status} with {written:?}"
            );

            // EVERY ROW: the bytes that came back are the bytes the ConfigMap holds.
            for row in ROWS {
                let Row { case, marker, body, .. } = row;
                let fetched = one(&written, marker);
                assert_eq!(
                    fetched, *body,
                    "case {case:?}: expected the ConfigMap's bytes {body:?}, got {fetched:?} \
                     out of {written:?}"
                );
            }
        })
        .expect("spawn the eks config-map serving thread")
        .join()
        .expect("the eks config-map serving thread");
}
