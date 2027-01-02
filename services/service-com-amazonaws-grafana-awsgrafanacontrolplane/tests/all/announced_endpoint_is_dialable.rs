// SPDX-License-Identifier: CC0-1.0

//! Whether the address this control plane ANNOUNCES for a workspace is one a client that was
//! taught nothing about this emulator can OPEN.
//!
//! The RULE under test: `WorkspaceDescription$endpoint` / `WorkspaceSummary$endpoint` is "The
//! URL that users can use to access the Grafana console in the workspace"
//! (`smithy_query(query="shape", shape="WorkspaceDescription")`), so the one value the member
//! carries is an ADDRESS a client follows — it splices a Grafana route onto it
//! (`https://<endpoint>/api/org`) or hands it to something that takes a host and nothing else.
//! An address is worth nothing to a client that cannot open it, and such a client holds
//! nothing of this emulator's own naming: it hands the host to its OWN resolver and then opens
//! a socket. So every value announced has to be an address THIS emulator is reached at —
//! a host the platform's own resolver answers with the interface this emulator's listeners are
//! bound on — and never
//!
//! * a name in a zone Amazon Web Services serves, which resolves nowhere near this process or,
//!   worse, at genuine Grafana infrastructure, taking the client out of the emulated
//!   environment with the credentials it holds, nor
//! * a name MINTED by prepending labels to the zone RFC 6761 reserves for the loopback
//!   interface, because a resolver answers the single label that zone reserves and not labels
//!   somebody prepended to it — such a name is one only this process can answer, so a client
//!   that does exactly what the member invites reaches nothing.
//!
//! What this adds to the suites beside it: `workspace_native_api` asserts WHICH value every
//! projection reports (the address the reading request reached this emulator at) and that the
//! plane answers there, and `workspace_grafana_api` drives the credentials at it. Neither asks
//! whether the announced host is one a client that was taught nothing RESOLVES, which is the
//! only kind of client a published address exists for — and which is exactly what a
//! well-formed, unresolvable name of the provider's own shape passes every other assertion of.
//!
//! The rows differ along what the rule generalises over: the address a client reached the
//! control plane at (the loopback interface by address on two ports, by the name the loopback
//! zone reserves, and as an IPv6 literal), the Region the create was signed for, and the
//! projection the announced value was read from (`CreateWorkspace`, `DescribeWorkspace` and
//! the `ListWorkspaces` summary). Every row reaches this emulator AT an address of its own,
//! because an address is what such a client can be handed back: a request that reached no
//! address of this emulator's is the subject of `workspace_native_api`, which pins what is
//! announced to it.

use std::net::ToSocketAddrs;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::state::LIFECYCLE_TRANSITION;
use service_com_amazonaws_grafana_awsgrafanacontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// How long a case waits for the status the clock owes a new workspace before giving up. Far
/// above the transition span, so a loaded host still reaches it; nothing asserts on how long
/// it actually took.
const STATUS_DEADLINE: Duration = LIFECYCLE_TRANSITION.saturating_mul(40);

/// How often such a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The zone RFC 6761 reserves for the loopback interface — the interface the core binds this
/// emulator's listeners on. Source: `service_common::data_plane_addressing::LOOPBACK_ZONE`,
/// the tree's one spelling of it.
const LOOPBACK_ZONE: &str = "localhost";

/// What one call answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

/// One row: the case it stands for, the `host[:port]` the client reaches this emulator at, the
/// Region its create is signed for, and the workspace name (which is the name the workspace's
/// own Grafana organization carries).
struct Row {
    case: &'static str,
    host: &'static str,
    region: &'static str,
    workspace: &'static str,
}

/// The addresses a client reaches this emulator's control plane at, each an address of this
/// emulator's own: loopback by address on the port the router binds by default and on another,
/// by the name the loopback zone reserves, and as an IPv6 literal.
const ROWS: [Row; 4] = [
    Row {
        case: "loopback by address, the default port",
        host: "127.0.0.1:9297",
        region: "eu-west-1",
        workspace: "monitoring",
    },
    Row {
        case: "loopback by address, another port",
        host: "127.0.0.1:34567",
        region: "us-west-2",
        workspace: "reporting",
    },
    Row {
        case: "loopback by the name its zone reserves",
        host: "localhost:9297",
        region: "ap-southeast-3",
        workspace: "observability",
    },
    Row {
        case: "an IPv6 loopback literal",
        host: "[::1]:9297",
        region: "us-east-1",
        workspace: "dashboards",
    },
];

fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 credential scope naming this service in `region`: it is what routes a control-plane
/// request here, and the Region the call is served in.
fn signed_for(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/grafana/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

/// One request through the router, with an explicit `Host` and an optional `Authorization`.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    host: &str,
    authorization: Option<&str>,
    body: Option<Value>,
) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", host);
    if let Some(authorization) = authorization {
        builder = builder.header("authorization", authorization);
    }
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = match bytes.is_empty() {
        true => Value::Null,
        false => serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    };
    Answer { status, body }
}

/// One control-plane call in `region`, reaching this emulator at `host`.
async fn call(
    router: &MultiServiceRouter,
    row: &Row,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Answer {
    send(
        router,
        method,
        uri,
        row.host,
        Some(&signed_for(row.region)),
        body,
    )
    .await
}

/// A call to the workspace's own Grafana HTTP API at the address the control plane announced:
/// `route` spliced onto `endpoint` the way a client splices it, with no SigV4 credential — a
/// Grafana client has none — and only the bearer `authorization`.
async fn native(
    router: &MultiServiceRouter,
    endpoint: &str,
    route: &str,
    authorization: &str,
) -> Answer {
    let (host, path) = match endpoint.split_once('/') {
        Some((host, path)) => (host.to_string(), format!("/{path}{route}")),
        None => (endpoint.to_string(), route.to_string()),
    };
    send(router, "GET", &path, &host, Some(authorization), None).await
}

/// Create the row's workspace: its id and the endpoint the create announced.
async fn create_workspace(router: &MultiServiceRouter, row: &Row) -> (String, String) {
    let created = call(
        router,
        row,
        "POST",
        "/workspaces",
        Some(json!({
            "accountAccessType": "CURRENT_ACCOUNT",
            "permissionType": "SERVICE_MANAGED",
            "authenticationProviders": ["SAML"],
            "workspaceName": row.workspace,
            "workspaceRoleArn": "arn:aws:iam::000000000000:role/grafana-workspace",
        })),
    )
    .await;
    assert_eq!(
        created.status,
        202,
        "case {:?}: CreateWorkspace must accept the create, got {} with {:?}",
        row.case,
        created.status,
        created.body
    );
    let id = created.body["workspace"]["id"]
        .as_str()
        .expect("CreateWorkspace answers an id")
        .to_string();
    let endpoint = created.body["workspace"]["endpoint"]
        .as_str()
        .expect("CreateWorkspace answers an endpoint")
        .to_string();
    (id, endpoint)
}

/// Look again until the workspace `id` is ACTIVE — the status the clock owes a new workspace —
/// or the deadline passes. Nothing sleeps for a fixed span and nothing asserts on elapsed time.
async fn await_active(router: &MultiServiceRouter, row: &Row, id: &str) -> Answer {
    let deadline = Instant::now() + STATUS_DEADLINE;
    loop {
        let described = call(router, row, "GET", &format!("/workspaces/{id}"), None).await;
        if described.body["workspace"]["status"] == json!("ACTIVE") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {:?}: workspace {id} never reached ACTIVE, last read {} with {:?}",
            row.case,
            described.status,
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The host of an announced `host[:port]`, without the brackets an IPv6 literal is written in —
/// the part a client hands to its resolver.
fn resolved_host(announced: &str) -> String {
    let host = ::service_common::data_plane_addressing::host_only(announced);
    host.trim_matches(['[', ']']).to_string()
}

/// Assert that `announced` is an address a client holding nothing of this emulator's own naming
/// can open: an authority and nothing else, naming no endpoint of Amazon Web Services' own, not
/// a name minted under the zone the loopback interface reserves, and answered by the PLATFORM's
/// own resolver — which this process has taught nothing — with that interface.
fn assert_an_untaught_client_can_open(case: &str, read_from: &str, announced: &str) {
    assert!(
        !announced.is_empty()
            && !announced.contains("://")
            && !announced.contains('/'),
        "case {case:?} read from {read_from}: an announced endpoint is a bare authority, \
         carrying no scheme and no path, got {announced:?}"
    );
    let host = resolved_host(announced);
    assert!(
        !::service_common::data_plane_addressing::addresses_an_aws_endpoint(&host),
        "case {case:?} read from {read_from}: an announced endpoint must name no endpoint of \
         Amazon Web Services' own, got {announced:?}"
    );
    assert!(
        !host
            .to_ascii_lowercase()
            .trim_end_matches('.')
            .ends_with(&format!(".{LOOPBACK_ZONE}")),
        "case {case:?} read from {read_from}: an announced endpoint must be an address this \
         emulator is reached at rather than a name minted under the {LOOPBACK_ZONE:?} zone, \
         which a resolver does not answer, got {announced:?}"
    );
    // The platform's OWN resolver, which this process has taught nothing: a published address
    // is handed to such a resolver before any socket is opened, so a host it cannot answer is
    // no address at all.
    let answered: Vec<::std::net::IpAddr> = (host.as_str(), 0_u16)
        .to_socket_addrs()
        .map(|addresses| addresses.map(|address| address.ip()).collect())
        .unwrap_or_default();
    assert!(
        !answered.is_empty(),
        "case {case:?} read from {read_from}: the platform's own resolver must answer the \
         announced host {host:?}, got nothing for {announced:?}"
    );
    assert!(
        answered.iter().all(::std::net::IpAddr::is_loopback),
        "case {case:?} read from {read_from}: the announced host must be answered with the \
         interface this emulator's listeners are bound on, got {answered:?} for {announced:?}"
    );
}

/// RULE: every projection of a workspace announces one address, that address is one a client
/// that was taught nothing about this emulator resolves and opens, and the workspace's own
/// Grafana HTTP API answers the credential the control plane minted at exactly that address.
#[tokio::test]
async fn every_announced_endpoint_is_an_address_an_untaught_client_opens() {
    let router = emulator();

    // Create every row's workspace FIRST and only then wait for any of them: the move to
    // ACTIVE is one the clock owes each workspace from its own create, so the waits overlap
    // instead of adding up.
    let mut created = Vec::new();
    for row in &ROWS {
        created.push(create_workspace(&router, row).await);
    }

    for (row, (id, announced)) in ROWS.iter().zip(created) {
        assert_an_untaught_client_can_open(row.case, "CreateWorkspace", &announced);

        let described = await_active(&router, row, &id).await;
        assert_eq!(
            described.status,
            200,
            "case {:?}: DescribeWorkspace must answer 200, got {} with {:?}",
            row.case,
            described.status,
            described.body
        );
        let reported = described.body["workspace"]["endpoint"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_an_untaught_client_can_open(row.case, "DescribeWorkspace", &reported);
        assert_eq!(
            reported, announced,
            "case {:?}: every read of a workspace reports the one address its create \
             announced, expected {announced:?}, got {reported:?}",
            row.case
        );

        let listed = call(&router, row, "GET", "/workspaces", None).await;
        assert_eq!(
            listed.status,
            200,
            "case {:?}: ListWorkspaces must answer 200, got {} with {:?}",
            row.case,
            listed.status,
            listed.body
        );
        let summarised = listed.body["workspaces"]
            .as_array()
            .and_then(|workspaces| {
                workspaces
                    .iter()
                    .find(|workspace| workspace["id"] == json!(id))
                    .map(|workspace| workspace["endpoint"].as_str().unwrap_or_default().to_string())
            })
            .unwrap_or_default();
        assert_an_untaught_client_can_open(row.case, "the ListWorkspaces summary", &summarised);
        assert_eq!(
            summarised, announced,
            "case {:?}: the summary reports the one address the create announced, expected \
             {announced:?}, got {summarised:?}",
            row.case
        );

        // And the address ANSWERS: a key the control plane minted for this workspace, presented
        // at exactly the announced value, is served that workspace's own organization.
        let key = call(
            &router,
            row,
            "POST",
            &format!("/workspaces/{id}/apikeys"),
            Some(json!({"keyName": "dashboards", "keyRole": "ADMIN", "secondsToLive": 3_600})),
        )
        .await;
        assert_eq!(
            key.status,
            200,
            "case {:?}: CreateWorkspaceApiKey must mint the key, got {} with {:?}",
            row.case,
            key.status,
            key.body
        );
        let secret = key.body["key"].as_str().unwrap_or_default().to_string();
        let org = native(
            &router,
            &announced,
            "/api/org",
            &format!("Bearer {secret}"),
        )
        .await;
        assert_eq!(
            org.status,
            200,
            "case {:?}: the minted key must be served at the announced address {announced:?}, \
             got {} with {:?}",
            row.case,
            org.status,
            org.body
        );
        assert_eq!(
            org.body["name"],
            json!(row.workspace),
            "case {:?}: the announced address must reach the workspace's own organization, got \
             {:?}",
            row.case,
            org.body
        );
    }
}
