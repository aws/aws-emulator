// SPDX-License-Identifier: CC0-1.0

//! What a container's own program READS when it fetches a document from a Service of its
//! cluster: the bytes the serving pod's server answered, and nothing after them.
//!
//! The RULE under test: **a client program inside a container that writes what it fetched to
//! its own standard output writes exactly the bytes the response carried — a document carrying
//! no line terminator of its own is written carrying none — so what the container's own stream
//! holds is the served document itself.** That stream is what every reader of the container
//! sees: the pod's log, and a command a client runs inside the pod.
//!
//! The rows differ along what the rule generalises over: a document ending with a line
//! terminator and one ending with none, one line and several, a document whose own last line is
//! blank, and a one-byte one — each served by a pod's own program and fetched through the
//! ClusterIP Service in front of it.
//!
//! The client is the raw, kubeconfig-built one `kubernetes_api.rs` dials with, over the cluster
//! whose node is a real Amazon EC2 instance ([`crate::kubernetes_pod_exec`]), because a pod the
//! cluster's networking plugin has not addressed publishes its server nowhere. Every wait is for
//! a CONDITION, re-read until it holds or a generous deadline passes; nothing here measures
//! elapsed time.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::kubernetes_api::{dial, ApiAnswer, Kubeconfig};
use crate::kubernetes_pod_exec::cluster_with_an_addressed_node;

/// How long a polled condition is given before the case fails. Generous: the spans these cases
/// wait out are the service's own pod-start and container-run spans.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often a polled condition is looked at again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The namespace every object of this suite is created in.
const NAMESPACE: &str = "default";

/// The image every pod of this suite runs: a reference no registry this emulator holds answers
/// for, so nothing is decided about the pull and what is under test is what the programs did.
const IMAGE: &str = "registry.example.com/fetching:1";

/// The container every pod of this suite declares.
const CONTAINER: &str = "app";

/// The port the serving pods listen on, which is also the Service's own port.
const PORT: u16 = 8080;

/// The media type a log is answered as, which is text rather than an object.
const LOG_MEDIA_TYPE: &str = "text/plain; charset=utf-8";

/// One row: the document the serving pod writes and the fetching pod must read back.
struct Row {
    case: &'static str,
    /// The names this row's own objects carry, so the rows share one cluster.
    suffix: &'static str,
    /// The document the serving pod's program writes into the directory its server serves.
    document: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a document carrying no line terminator of its own",
        suffix: "bare",
        document: "payload backend-one",
    },
    Row {
        case: "a document ending with a line terminator",
        suffix: "terminated",
        document: "payload backend-one\n",
    },
    Row {
        case: "several lines, the last carrying no terminator",
        suffix: "lines",
        document: "first\nsecond\nthird",
    },
    Row {
        case: "a document whose own last line is blank",
        suffix: "blank",
        document: "first\n\n",
    },
    Row {
        case: "a document of one byte",
        suffix: "byte",
        document: "x",
    },
];

/// The manifest of the pod that SERVES `row`: a program that writes the document and then
/// replaces itself with a server over the directory it wrote it in, which is what keeps the pod
/// running and the document served.
fn serving_pod(row: &Row) -> Value {
    json!({
        "metadata": {
            "name": serving_name(row),
            "labels": { "app": service_name(row) },
        },
        "spec": {
            "restartPolicy": "Always",
            "containers": [{
                "name": CONTAINER,
                "image": IMAGE,
                // `printf '%s'` writes the value and no terminator, so the document is
                // exactly what the pod's own environment carries.
                "command": [
                    "sh",
                    "-c",
                    format!(
                        "mkdir -p /www && printf '%s' \"$PAGE\" > /www/index.html && \
                         exec httpd -f -p {PORT} -h /www"
                    ),
                ],
                "env": [{ "name": "PAGE", "value": row.document }],
                "ports": [{ "containerPort": PORT }],
            }],
        },
    })
}

/// The manifest of the pod that FETCHES it: a one-shot program whose whole output is what the
/// client wrote, which is what the pod's log then holds.
fn fetching_pod(row: &Row) -> Value {
    let url = format!(
        "http://{}.{NAMESPACE}.svc.cluster.local:{PORT}/index.html",
        service_name(row)
    );
    json!({
        "metadata": { "name": fetching_name(row) },
        "spec": {
            "restartPolicy": "Never",
            "containers": [{
                "name": CONTAINER,
                "image": IMAGE,
                "command": ["wget", "-q", "-O-", url],
            }],
        },
    })
}

/// The ClusterIP Service in front of this row's serving pod.
fn service(row: &Row) -> Value {
    json!({
        "metadata": { "name": service_name(row) },
        "spec": {
            "type": "ClusterIP",
            "selector": { "app": service_name(row) },
            "ports": [{ "port": PORT, "targetPort": PORT }],
        },
    })
}

fn serving_name(row: &Row) -> String {
    format!("fetched-server-{}", row.suffix)
}

fn fetching_name(row: &Row) -> String {
    format!("fetched-client-{}", row.suffix)
}

fn service_name(row: &Row) -> String {
    format!("fetched-svc-{}", row.suffix)
}

/// Create one object of the namespace and answer what the server said.
async fn create(config: &Kubeconfig, case: &str, collection: &str, manifest: &Value) -> ApiAnswer {
    let created = dial(
        config,
        case,
        "POST",
        &format!("/api/v1/namespaces/{NAMESPACE}/{collection}"),
        Some(manifest),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the {collection} must be created, got {created:?}"
    );
    created
}

/// Poll the pod `pod` until `holds` is true of the answer, and answer that read.
async fn pod_until(
    config: &Kubeconfig,
    case: &str,
    pod: &str,
    what: &str,
    holds: impl Fn(&ApiAnswer) -> bool,
) -> ApiAnswer {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = dial(
            config,
            case,
            "GET",
            &format!("/api/v1/namespaces/{NAMESPACE}/pods/{pod}"),
            None,
        )
        .await;
        if holds(&read) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what}; the last answer was {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Poll the endpoints of this row's Service until they carry the serving pod's address, which
/// is what makes the Service's name reach that pod.
async fn until_behind_the_service(config: &Kubeconfig, case: &str, row: &Row) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = dial(
            config,
            case,
            "GET",
            &format!(
                "/api/v1/namespaces/{NAMESPACE}/endpoints/{}",
                service_name(row)
            ),
            None,
        )
        .await;
        let addressed = read.body["subsets"][0]["addresses"][0]["ip"].is_string();
        if read.status == 200 && addressed {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the serving pod behind the Service; the last answer was \
             {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Poll the pod `pod` until its one container has run to its end, so the node's log file for it
/// holds everything the program wrote.
async fn until_concluded(config: &Kubeconfig, case: &str, pod: &str) -> ApiAnswer {
    pod_until(config, case, pod, "the pod to terminate", |read| {
        let phase = read.body["status"]["phase"].clone();
        phase == json!("Succeeded") || phase == json!("Failed")
    })
    .await
}

#[tokio::test]
async fn a_container_reads_the_document_a_service_answered_byte_for_byte() {
    let (_router, _engine, config) =
        cluster_with_an_addressed_node("fetched-document-cluster").await;

    for row in ROWS {
        let case = row.case;
        create(&config, case, "pods", &serving_pod(row)).await;
        create(&config, case, "services", &service(row)).await;
        let serving = pod_until(&config, case, &serving_name(row), "the serving pod to run", |read| {
            read.body["status"]["phase"] == json!("Running")
                && read.body["status"]["podIP"].is_string()
        })
        .await;
        assert!(
            serving.body["status"]["podIP"].is_string(),
            "case {case:?}: the serving pod must hold an address of its node's subnet, got \
             {serving:?}"
        );
        until_behind_the_service(&config, case, row).await;

        // The fetching pod's program writes what it fetched to its own standard output and
        // ends, so the whole of that container's log is the document the Service answered.
        create(&config, case, "pods", &fetching_pod(row)).await;
        let concluded = until_concluded(&config, case, &fetching_name(row)).await;
        assert_eq!(
            concluded.body["status"]["phase"],
            json!("Succeeded"),
            "case {case:?}: the fetch must succeed, got {concluded:?}"
        );
        let read = dial(
            &config,
            case,
            "GET",
            &format!(
                "/api/v1/namespaces/{NAMESPACE}/pods/{}/log",
                fetching_name(row)
            ),
            None,
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the log subresource routes GET, got {read:?}"
        );
        assert_eq!(
            read.content_type.as_deref(),
            Some(LOG_MEDIA_TYPE),
            "case {case:?}: a log is text rather than an object, got {read:?}"
        );
        assert_eq!(
            read.text, row.document,
            "case {case:?}: expected the document's own bytes {:?}, got {:?}",
            row.document, read.text
        );
    }
}
