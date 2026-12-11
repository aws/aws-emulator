// SPDX-License-Identifier: CC0-1.0

//! What a program INSIDE a pod reaches: the Services of its own cluster, and the pods
//! standing behind them.
//!
//! The RULE under test: **a client program in a pod's container reaches another workload of
//! its own cluster through the Service in front of it — the cluster's DNS answers that
//! Service's name with the address it was allocated, a request to that address on a port the
//! Service answers on is carried to one of the pods its selector names that report ready, at
//! the port the Service's `targetPort` resolves to on that pod, and what comes back is the
//! body the SERVER that pod's own program started serves; consecutive requests to one Service
//! address are carried to consecutive backends, so a program that fetches it several times
//! reaches every pod behind it. A pod's own address is reached directly, a path the server
//! holds no document for is the status the client reports for an error response, an
//! `address:port` nothing of the cluster listens at is a connection it could not make, and a
//! name the cluster's DNS answers with no address is one it could not resolve — each reported
//! as the status that client documents for it.**
//!
//! Three crates have to agree for that to hold — Amazon EKS serves the cluster's Kubernetes
//! API, runs the pods' containers and allocates the Service addresses, Amazon EC2 owns the
//! subnets the nodes sit in and the pool every pod address comes out of (a pod with no address
//! is reachable by nothing), and Amazon ECR Public serves the image the pods run — so the
//! suite lives here rather than in any one of them: what a program inside a pod can reach is
//! only real in the assembled emulator.
//!
//! The rows differ along what the rule generalises over: HOW the client addresses the workload
//! (the Service's fully qualified cluster name, its bare name completed by the pod's own search
//! list, its allocated address, and a pod's own address), WHICH client makes the request and HOW
//! its invocation is written (the two clients a container ships, the downloader's short options
//! clustered into one word, and its own timeout and retry options), and what the request comes
//! to (a document, a path nothing is served at, a port nothing listens on, and a name nothing
//! resolves).
//!
//! The control-plane harness is the test crate's own (`eks_wire`); the Kubernetes half is the
//! one HTTP/1.1 exchange on the published port `eks_service_endpoints` owns.

use std::collections::BTreeSet;
use std::sync::Arc;

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::eks_service_endpoints::{
    api_until, default_subnets, k8s, read_until, BOOT_STACK_SIZE,
};
use crate::eks_wire::{account_kubernetes_bearer_token, cluster_body, eks, role_arn};

/// The namespace every object of this suite lives in: the one Kubernetes creates with a
/// cluster.
const NAMESPACE: &str = "default";

/// The node group the pods of this suite run on.
const NODEGROUP: &str = "serving";

/// The Service in front of the workload, and the port it answers on — which is also the port
/// the server in each pod listens on.
const SERVICE: &str = "web";
const SERVICE_PORT: i64 = 8080;

/// The image the pods run: a release the public gallery this emulator serves publishes, whose
/// own shell is the program the client pod's script is written for.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// How many replicas stand behind the Service, so a row can show one Service's connections
/// reaching more than one pod.
const REPLICAS: u64 = 2;

/// How many times the client fetches the Service to show the connections are SPREAD: twice as
/// many as there are pods behind it, so every pod is reached whichever backend the first
/// connection went to.
const SPREAD_FETCHES: usize = 4;

/// The status `wget` exits with for a response it reports as an error: "8   Server issued an
/// error response" (the GNU Wget manual's exit-status list).
const WGET_SERVER_ERROR: &str = "8";

/// The status it exits with for an address it could not reach and a name it could not resolve:
/// "4   Network failure".
const WGET_NETWORK_FAILURE: &str = "4";

/// The port nothing of the cluster listens on, which one row dials.
const CLOSED_PORT: i64 = 9999;

/// The name no object of the cluster holds, which another row asks for.
const UNRESOLVED_NAME: &str = "nothing-here";

/// The Deployment behind the Service: each replica writes its OWN name into the directory its
/// server serves, so the body a fetch comes back with names the pod that answered it.
fn deployment() -> Value {
    json!({
        "apiVersion": "apps/v1",
        "kind": "Deployment",
        "metadata": { "name": SERVICE },
        "spec": {
            "replicas": REPLICAS,
            "selector": { "matchLabels": { "app": SERVICE } },
            "template": {
                "metadata": { "labels": { "app": SERVICE } },
                "spec": {
                    "containers": [{
                        "name": "web",
                        "image": IMAGE,
                        "command": [
                            "sh",
                            "-c",
                            "mkdir -p /www && printf '%s' \"$HOSTNAME\" > /www/index.html && \
                             exec httpd -f -p 8080 -h /www",
                        ],
                        "ports": [{ "containerPort": SERVICE_PORT }],
                    }],
                },
            },
        },
    })
}

/// The ClusterIP Service in front of it.
fn service() -> Value {
    json!({
        "apiVersion": "v1",
        "kind": "Service",
        "metadata": { "name": SERVICE },
        "spec": {
            "type": "ClusterIP",
            "selector": { "app": SERVICE },
            "ports": [{ "port": SERVICE_PORT, "targetPort": SERVICE_PORT }],
        },
    })
}

/// The pod whose program makes every request of this suite, and the script it runs: one line
/// per row, each naming the row it is the answer to.
fn client_pod(cluster_ip: &str, pod_address: &str) -> Value {
    let fetch = |marker: &str, url: String| {
        format!("echo \"{marker}:$(wget -q -O - {url})\"")
    };
    // The same request written the way a probe usually is: the client's short options as ONE
    // word, with the one naming where the document goes carrying the rest of it.
    let clustered = |marker: &str, url: String| {
        format!("echo \"{marker}:$(wget -qO- {url})\"")
    };
    let status = |marker: &str, url: String| {
        format!("wget -q -O - {url} > /dev/null; echo \"{marker}:$?\"")
    };
    let mut lines: Vec<String> = vec![
        // The Service by the name the cluster's DNS holds for it, fully qualified.
        fetch(
            "FQDN",
            format!("http://{SERVICE}.{NAMESPACE}.svc.cluster.local:{SERVICE_PORT}/"),
        ),
        // ... and by its bare name, which the pod's own search list completes.
        fetch("BARE", format!("http://{SERVICE}:{SERVICE_PORT}/")),
        // ... and by the address it was allocated.
        fetch("CLUSTERIP", format!("http://{cluster_ip}:{SERVICE_PORT}/")),
        // A POD's own address, reached directly rather than through a Service.
        fetch("POD", format!("http://{pod_address}:{SERVICE_PORT}/")),
        // The other client a container ships, asking for the document by its own path.
        format!(
            "echo \"CURL:$(curl -s http://{SERVICE}.{NAMESPACE}.svc.cluster.local:\
             {SERVICE_PORT}/index.html)\""
        ),
        // The downloader's own options written as one clustered word, and a request whose
        // timeout and retries it states in spellings of its own.
        clustered(
            "CLUSTERED",
            format!("http://{SERVICE}.{NAMESPACE}.svc.cluster.local:{SERVICE_PORT}/"),
        ),
        format!(
            "echo \"TIMEOUT:$(wget -q -T 10 -t 2 -O - \
             http://{SERVICE}.{NAMESPACE}.svc.cluster.local:{SERVICE_PORT}/)\""
        ),
        // A path the server holds no document for, a port nothing listens on, and a name
        // nothing of the cluster resolves.
        status(
            "MISSING",
            format!("http://{SERVICE}.{NAMESPACE}.svc.cluster.local:{SERVICE_PORT}/absent"),
        ),
        status(
            "CLOSED",
            format!("http://{SERVICE}.{NAMESPACE}.svc.cluster.local:{CLOSED_PORT}/"),
        ),
        status(
            "UNRESOLVED",
            format!("http://{UNRESOLVED_NAME}.{NAMESPACE}.svc.cluster.local:{SERVICE_PORT}/"),
        ),
    ];
    // The connections one Service address is sent are SPREAD across the pods behind it.
    for _ in 0..SPREAD_FETCHES {
        lines.push(fetch(
            "SPREAD",
            format!("http://{SERVICE}.{NAMESPACE}.svc.cluster.local:{SERVICE_PORT}/"),
        ));
    }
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

/// The values the client's log carries for `marker`, in the order it wrote them.
///
/// `pub(crate)` for the same reason as [`container_log`]: a client pod that makes several
/// requests reports each one under a marker of its own, and there is one reading of that log.
pub(crate) fn reported(log: &str, marker: &str) -> Vec<String> {
    log.lines()
        .filter_map(|line| line.strip_prefix(&format!("{marker}:")))
        .map(str::to_string)
        .collect()
}

/// A container's LOG as the bytes the subresource answers with: that answer is the text the
/// container wrote rather than an object, so it is read as text — the one read of this suite
/// the shared JSON helper cannot make.
///
/// `pub(crate)` because every suite that reads what a pod's program wrote needs this ONE read
/// rather than a copy of it.
pub(crate) fn container_log(
    runtime: &tokio::runtime::Runtime,
    endpoint: &str,
    path: &str,
) -> (u16, String) {
    let authority = endpoint
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("expected an https endpoint, got {endpoint:?}"))
        .to_string();
    let (_, port) = authority
        .rsplit_once(':')
        .unwrap_or_else(|| panic!("the endpoint must carry a port, got {authority:?}"));
    let port: u16 = port
        .parse()
        .unwrap_or_else(|error| panic!("{port:?} must be a port: {error}"));
    let path = path.to_string();
    runtime.block_on(async move {
        let mut stream = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap_or_else(|error| panic!("the published address must accept: {error}"));
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: {authority}\r\nAuthorization: Bearer {}\r\n\
             Content-Length: 0\r\nConnection: close\r\n\r\n",
            account_kubernetes_bearer_token()
        );
        stream
            .write_all(request.as_bytes())
            .await
            .unwrap_or_else(|error| panic!("the request must be written: {error}"));
        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .await
            .unwrap_or_else(|error| panic!("the answer must be read: {error}"));
        let text = String::from_utf8_lossy(&raw).to_string();
        let (head, answered) = text
            .split_once("\r\n\r\n")
            .unwrap_or_else(|| panic!("expected an HTTP answer, got {text:?}"));
        let status = head
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|code| code.parse::<u16>().ok())
            .unwrap_or_else(|| panic!("expected a status line, got {head:?}"));
        (status, answered.to_string())
    })
}

/// The one value it carries for `marker`.
pub(crate) fn one(log: &str, marker: &str) -> String {
    let held = reported(log, marker);
    assert_eq!(
        held.len(),
        1,
        "the client must report {marker:?} once, got {held:?} out of {log:?}"
    );
    held[0].clone()
}

#[test]
fn a_pods_program_reaches_its_clusters_services_through_their_addresses() {
    std::thread::Builder::new()
        .name("eks-in-cluster-fetch".to_string())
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
            let cluster = "in-cluster-fetch-host";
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

            // THE WORKLOAD AND THE SERVICE IN FRONT OF IT.
            for (what, path, body) in [
                (
                    "the Deployment",
                    format!("/apis/apps/v1/namespaces/{NAMESPACE}/deployments"),
                    deployment(),
                ),
                (
                    "the Service",
                    format!("/api/v1/namespaces/{NAMESPACE}/services"),
                    service(),
                ),
            ] {
                let answered = k8s(&runtime, &endpoint, what, "POST", &path, Some(&body));
                assert_eq!(
                    answered.status, 201,
                    "setup: {what} must be created, got {answered:?}"
                );
            }
            // Every replica RUNNING and ready, which is what puts its address behind the
            // Service: the rollout is clock-owed work, so the condition is polled.
            api_until(
                &runtime,
                &endpoint,
                "the Deployment to report every replica ready",
                &format!("/apis/apps/v1/namespaces/{NAMESPACE}/deployments/{SERVICE}"),
                |body| body["status"]["readyReplicas"] == json!(REPLICAS),
            );
            let service_object = k8s(
                &runtime,
                &endpoint,
                "the Service",
                "GET",
                &format!("/api/v1/namespaces/{NAMESPACE}/services/{SERVICE}"),
                None,
            );
            let cluster_ip = service_object.body["spec"]["clusterIP"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("the Service must report its address, got {service_object:?}")
                })
                .to_string();
            // The pods behind it, as the ENDPOINTS controller publishes them: the addresses
            // the client's requests must be carried to, and the names those pods serve.
            let endpoints = api_until(
                &runtime,
                &endpoint,
                "the Service's endpoints to carry every ready pod",
                &format!("/api/v1/namespaces/{NAMESPACE}/endpoints/{SERVICE}"),
                |body| {
                    body["subsets"][0]["addresses"]
                        .as_array()
                        .is_some_and(|addresses| addresses.len() == REPLICAS as usize)
                },
            );
            let backends: Vec<(String, String)> = endpoints["subsets"][0]["addresses"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .filter_map(|entry| {
                    Some((
                        entry["ip"].as_str()?.to_string(),
                        entry["targetRef"]["name"].as_str()?.to_string(),
                    ))
                })
                .collect();
            assert_eq!(
                backends.len(),
                REPLICAS as usize,
                "the Service's endpoints must name every ready pod, got {endpoints}"
            );
            let served: BTreeSet<String> =
                backends.iter().map(|(_, pod)| pod.clone()).collect();

            // THE CLIENT: one pod whose program makes every request of the table.
            let client = k8s(
                &runtime,
                &endpoint,
                "the client pod",
                "POST",
                &format!("/api/v1/namespaces/{NAMESPACE}/pods"),
                Some(&client_pod(&cluster_ip, &backends[0].0)),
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

            // EVERY WAY OF ADDRESSING THE WORKLOAD reaches a pod that stands behind the
            // Service, and what comes back is the body that pod itself serves — its own name.
            for marker in ["FQDN", "BARE", "CLUSTERIP", "CURL", "CLUSTERED", "TIMEOUT"] {
                let body = one(&written, marker);
                assert!(
                    served.contains(&body),
                    "case {marker:?}: expected the body one of {served:?} serves, got {body:?} \
                     out of {written:?}"
                );
            }
            // A POD's own address answers with that pod's own body and no other's.
            assert_eq!(
                one(&written, "POD"),
                backends[0].1,
                "case \"a pod's own address\": expected the body {:?} serves, got the log \
                 {written:?}",
                backends[0].1
            );
            // What a request that was NOT served comes to, each as its client's own status.
            for (marker, expected) in [
                ("MISSING", WGET_SERVER_ERROR),
                ("CLOSED", WGET_NETWORK_FAILURE),
                ("UNRESOLVED", WGET_NETWORK_FAILURE),
            ] {
                let status = one(&written, marker);
                assert_eq!(
                    status, expected,
                    "case {marker:?}: expected the client to exit {expected}, got {status:?} \
                     out of {written:?}"
                );
            }
            // The connections one Service address is sent are SPREAD: every pod behind it
            // answered one of them.
            let spread: BTreeSet<String> = reported(&written, "SPREAD").into_iter().collect();
            assert_eq!(
                spread, served,
                "case \"the connections of one Service address\": expected every pod behind it \
                 to answer one, got {spread:?} out of {written:?}"
            );
        })
        .expect("spawn the eks in-cluster-fetch thread")
        .join()
        .expect("the eks in-cluster-fetch thread");
}
