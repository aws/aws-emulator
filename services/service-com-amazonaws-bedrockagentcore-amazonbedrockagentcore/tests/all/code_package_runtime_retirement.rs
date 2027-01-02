// SPDX-License-Identifier: CC0-1.0

//! The LIFECYCLE of a code-package agent runtime, end to end over the wire: minted by the
//! control plane, invoked through the data plane's session commands, and RETIRED by its
//! delete.
//!
//! THE RULE under test: `CreateAgentRuntime` ACCEPTS a create (202, `status` `CREATING`) whose
//! provisioning this emulator completes with the call, so the first `GetAgentRuntime` — with no
//! poll — reports `READY` and the runtime is invocable from that instant. `DeleteAgentRuntime`
//! ACCEPTS the removal the same way (202, `status` `DELETING`): the runtime stays readable and
//! reports `DELETING` while the removal the clock owes it is under way, and once it comes due
//! every read of the id is the modelled `ResourceNotFoundException` (404) — the runtime family's
//! fixed lookup sentence, with the id the request carried, the account the lookup ran in and the
//! version it asked for as its variable parts. So a client following the documented lifecycle —
//! create, poll until the status leaves `CREATING`, invoke, delete, poll until the read is
//! `ResourceNotFoundException` before tearing down the role, bucket and log group the runtime
//! used — TERMINATES at every step, and never rests in a transient status.
//!
//! The rows span what the rule generalises over: whether the runtime carries a session-storage
//! mount its commands write under, and whether a session of it ran commands at all before the
//! delete — neither changes the lifecycle, which is the point.
//!
//! Sources: `smithy_query(query="operation",operation="CreateAgentRuntime,GetAgentRuntime,\
//! DeleteAgentRuntime,InvokeAgentRuntimeCommand,StopRuntimeSession")` for the routes, the
//! success statuses, the `AgentRuntimeStatus` values and the modelled errors.

use aws_smithy_eventstream::frame::read_message_from;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;
use std::time::{Duration, Instant};

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control;

use super::harness::label;

/// The Region every call signs for.
const REGION: &str = "us-east-1";

/// The role every created runtime carries, inside `RoleArn`'s own pattern.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AgentRuntimeRole";

/// The `AgentManagedRuntimeType` the code package names (source:
/// `smithy_query(query="shape", shape="AgentManagedRuntimeType")`).
const PYTHON_RUNTIME: &str = "PYTHON_3_12";

/// The header the session a command runs in travels in, whose `SessionType` target is
/// `@length(33..256)`.
const SESSION_HEADER: &str = "X-Amzn-Bedrock-AgentCore-Runtime-Session-Id";
/// A session id inside that bound.
const SESSION_ID: &str = "retirement-probe-session-0000000000";

/// Where a runtime of the first row mounts its session storage.
const MOUNT_PATH: &str = "/mnt/ws";

/// The `AgentRuntimeStatus` values the rows assert, as the model spells them.
const CREATING: &str = "CREATING";
const READY: &str = "READY";
const DELETING: &str = "DELETING";

/// The modelled error code a read of a removed runtime answers with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// How long a row waits for the clock-owed removal before giving up, and how long it waits
/// between two looks. The deadline is generous: a row waits for the CONDITION — the runtime
/// being gone — so it finishes as soon as the removal is due, and the deadline only catches a
/// removal that never comes at all.
const REMOVAL_DEADLINE: Duration = Duration::from_secs(60);
/// See [`REMOVAL_DEADLINE`].
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The emulator: the control plane that OWNS agent runtimes and the data plane that serves
/// their sessions, over one shared engine, exactly as the router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(control::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// One HTTP exchange.
struct Call {
    status: u16,
    headers: http::HeaderMap,
    body: bytes::Bytes,
}

impl Call {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// The `status` member of a control-plane answer.
    fn runtime_status(&self) -> String {
        self.json()["status"].as_str().unwrap_or_default().to_string()
    }

    /// The modelled error code of a refusal: the `x-amzn-errortype` header `restJson1` sets.
    fn error_code(&self) -> String {
        self.headers
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .rsplit(['#', '/'])
            .next()
            .unwrap_or_default()
            .to_string()
    }

    fn message(&self) -> String {
        self.json()["message"].as_str().unwrap_or_default().to_string()
    }
}

/// Send one request to either plane; the HOST is what separates the two planes that share this
/// signing name.
async fn send(
    router: &MultiServiceRouter,
    host: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> Call {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(value.to_string())
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = router
        .dispatch(request.body(payload).expect("build the request"))
        .await;
    let (parts, body) = response.into_parts();
    Call {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

fn control_host() -> String {
    format!("bedrock-agentcore-control.{REGION}.amazonaws.com")
}

fn data_host() -> String {
    format!("bedrock-agentcore.{REGION}.amazonaws.com")
}

/// What one served command answered: the two streams, the status it exited with and how the
/// stream closed.
struct Served {
    stdout: String,
    exit_code: i64,
    status: String,
}

/// Read a command's event-stream body into what it produced.
fn served(case: &str, call: &Call) -> Served {
    assert_eq!(
        call.status,
        200,
        "case {case:?}: expected HTTP 200 from InvokeAgentRuntimeCommand, got {} with {:?}",
        call.status,
        call.text()
    );
    let mut buffer = bytes::Bytes::copy_from_slice(&call.body);
    let mut stdout = String::new();
    let mut exit_code = None;
    let mut status = String::new();
    while !buffer.is_empty() {
        let message = read_message_from(&mut buffer)
            .unwrap_or_else(|error| panic!("case {case:?}: the body must decode: {error}"));
        let payload: Value = serde_json::from_slice(message.payload())
            .unwrap_or_else(|error| panic!("case {case:?}: the payload must be JSON: {error}"));
        if let Some(text) = payload.pointer("/contentDelta/stdout").and_then(Value::as_str) {
            stdout.push_str(text);
        }
        if let Some(stop) = payload.get("contentStop") {
            exit_code = stop.get("exitCode").and_then(Value::as_i64);
            status = stop
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
        }
    }
    Served {
        stdout,
        exit_code: exit_code
            .unwrap_or_else(|| panic!("case {case:?}: the stream closes with an exitCode")),
        status,
    }
}

/// One row of the table below.
struct Row {
    case: &'static str,
    /// The runtime's name, inside `AgentRuntimeName`'s pattern `^[a-zA-Z][a-zA-Z0-9_]{0,47}$`.
    name: &'static str,
    /// The mount path the runtime's `filesystemConfigurations` gives its sessions, when it
    /// carries one at all.
    mount: Option<&'static str>,
    /// Whether a session of the runtime runs commands before the delete.
    invoked: bool,
}

/// The create body of a code-package runtime: the artifact names an object-storage location,
/// a managed runtime and an entry point, exactly as a code deployment does.
fn create_body(name: &str, mount: Option<&str>) -> Value {
    let mut body = json!({
        "agentRuntimeName": name,
        "roleArn": ROLE_ARN,
        "agentRuntimeArtifact": {"codeConfiguration": {
            "code": {"s3": {"bucket": "agent-code", "prefix": "code/agent.zip"}},
            "runtime": PYTHON_RUNTIME,
            "entryPoint": ["main.py"],
        }},
        "networkConfiguration": {"networkMode": "PUBLIC"},
        "protocolConfiguration": {"serverProtocol": "HTTP"},
    });
    if let Some(mount) = mount {
        body["filesystemConfigurations"] = json!([{"sessionStorage": {"mountPath": mount}}]);
    }
    body
}

/// RULE: a code-package agent runtime is READY on the first read after its accepted create, and
/// its delete RETIRES it — 202 `DELETING`, readable as `DELETING` while the removal the clock
/// owes is under way, and the modelled `ResourceNotFoundException` (404) for the id afterwards.
#[tokio::test]
async fn a_code_package_runtime_is_ready_at_once_and_its_delete_retires_it() {
    let router = emulator();
    let account = ::engine::emulator_account_id();

    let rows = [
        Row {
            case: "a runtime with a session-storage mount whose session ran commands",
            name: "retire_mounted_runtime",
            mount: Some(MOUNT_PATH),
            invoked: true,
        },
        Row {
            case: "a runtime with no mount that nothing ever invoked",
            name: "retire_bare_runtime",
            mount: None,
            invoked: false,
        },
    ];

    for Row {
        case,
        name,
        mount,
        invoked,
    } in rows
    {
        let created = send(
            &router,
            &control_host(),
            "PUT",
            "/runtimes/",
            &[],
            Some(create_body(name, mount)),
        )
        .await;
        assert_eq!(
            (created.status, created.runtime_status()),
            (202, CREATING.to_string()),
            "case {case:?}: expected the create to be ACCEPTED as creating, got {} with {:?}",
            created.status,
            created.text()
        );
        let runtime_id = created.json()["agentRuntimeId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create answers an id, got {:?}", created.text()))
            .to_string();
        let runtime_arn = created.json()["agentRuntimeArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create answers an ARN, got {:?}", created.text()))
            .to_string();

        // The FIRST read, with no poll at all: the provisioning this create started is
        // complete with the call, so the runtime is already settled rather than resting in
        // the status the create entered.
        let read = send(
            &router,
            &control_host(),
            "GET",
            &format!("/runtimes/{runtime_id}/"),
            &[],
            None,
        )
        .await;
        assert_eq!(
            (read.status, read.runtime_status()),
            (200, READY.to_string()),
            "case {case:?}: expected the first read to report a settled runtime, got {} with {:?}",
            read.status,
            read.text()
        );

        if invoked {
            // The runtime is invocable from that instant: a command of its session writes
            // under the mount the deployment gave it and a later command of the same session
            // reads it back.
            let path = mount.unwrap_or(MOUNT_PATH);
            let wrote = served(
                case,
                &send(
                    &router,
                    &data_host(),
                    "POST",
                    &format!("/runtimes/{}/commands", label(&runtime_arn)),
                    &[(SESSION_HEADER, SESSION_ID)],
                    Some(json!({"command": format!(
                        "/bin/sh -c 'mkdir -p {path}/held && printf stored > {path}/held/note.txt'"
                    )})),
                )
                .await,
            );
            assert_eq!(
                (wrote.exit_code, wrote.status.as_str()),
                (0, "COMPLETED"),
                "case {case:?}: expected the write under the mount to succeed, got exit {} and \
                 status {:?}",
                wrote.exit_code,
                wrote.status
            );
            let held = served(
                case,
                &send(
                    &router,
                    &data_host(),
                    "POST",
                    &format!("/runtimes/{}/commands", label(&runtime_arn)),
                    &[(SESSION_HEADER, SESSION_ID)],
                    Some(json!({"command": format!("/bin/sh -c 'cat {path}/held/note.txt'")})),
                )
                .await,
            );
            assert_eq!(
                (held.stdout.as_str(), held.exit_code),
                ("stored", 0),
                "case {case:?}: expected the session's own filesystem to hold what the first \
                 command wrote, got {:?} and exit {}",
                held.stdout,
                held.exit_code
            );

            let stopped = send(
                &router,
                &data_host(),
                "POST",
                &format!("/runtimes/{}/stopruntimesession", label(&runtime_arn)),
                &[(SESSION_HEADER, SESSION_ID)],
                None,
            )
            .await;
            assert_eq!(
                stopped.status,
                200,
                "case {case:?}: expected the session stop to be served, got {} with {:?}",
                stopped.status,
                stopped.text()
            );
        }

        // The delete ACCEPTS the removal and reports the status a resource being deleted is
        // in; the runtime is still readable in that status, which is how a client tells
        // "busy, going away" from "gone".
        let deleted = send(
            &router,
            &control_host(),
            "DELETE",
            &format!("/runtimes/{runtime_id}/"),
            &[],
            None,
        )
        .await;
        assert_eq!(
            (deleted.status, deleted.runtime_status()),
            (202, DELETING.to_string()),
            "case {case:?}: expected the delete to be ACCEPTED as deleting, got {} with {:?}",
            deleted.status,
            deleted.text()
        );
        let deleting = send(
            &router,
            &control_host(),
            "GET",
            &format!("/runtimes/{runtime_id}/"),
            &[],
            None,
        )
        .await;
        assert_eq!(
            (deleting.status, deleting.runtime_status()),
            (200, DELETING.to_string()),
            "case {case:?}: expected the runtime to report the deletion under way, got {} with \
             {:?}",
            deleting.status,
            deleting.text()
        );

        // And the removal CONVERGES: the read looks again for the condition — the runtime
        // being gone — rather than waiting a fixed time, so nothing here depends on how fast
        // this host runs.
        let started = Instant::now();
        let gone = loop {
            let answer = send(
                &router,
                &control_host(),
                "GET",
                &format!("/runtimes/{runtime_id}/"),
                &[],
                None,
            )
            .await;
            if answer.status == 404 {
                break answer;
            }
            assert!(
                started.elapsed() < REMOVAL_DEADLINE,
                "case {case:?}: the deleted runtime never went away, last answer {} with {:?}",
                answer.status,
                answer.text()
            );
            ::tokio::time::sleep(POLL_INTERVAL).await;
        };
        assert_eq!(
            (gone.error_code(), gone.message()),
            (
                NOT_FOUND.to_string(),
                // The runtime family's fixed lookup sentence: the id the request carried, the
                // account the lookup ran in, and the version it asked for — `null` where the
                // request named none.
                format!("Agent with agentId: {runtime_id}, accountId: {account}, and version: null not found!")
            ),
            "case {case:?}: expected the modelled not-found refusal for the removed id, got {} \
             with {:?}",
            gone.error_code(),
            gone.text()
        );

        // A runtime that is gone is gone for the LISTING too, so a client that reclaims the
        // name it reserved sees it released.
        let listed = send(
            &router,
            &control_host(),
            "POST",
            "/runtimes/?maxResults=100",
            &[],
            None,
        )
        .await;
        let names: Vec<String> = listed.json()["agentRuntimes"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| row["agentRuntimeName"].as_str())
                    .map(ToString::to_string)
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            !names.iter().any(|held| held == name),
            "case {case:?}: expected the removed runtime to be out of the listing, got {names:?}"
        );
    }
}
