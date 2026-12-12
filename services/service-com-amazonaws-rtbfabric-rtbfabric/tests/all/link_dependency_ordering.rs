// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the two refusals this service answers when a request asks
//! for something no retry of it can ever be served.
//!
//! `ConflictException` (HTTP 409) is the class a caller RETRIES: the resource is
//! being modified right now, or has not finished settling. A request that asks for
//! something no later state of the store serves is a different class — the modelled
//! `ValidationException` (HTTP 400) — and this suite states both sides of that line
//! over the two places it falls:
//!
//! * a gateway delete while that gateway still has at least one link: a link is a
//!   resource of its own, released by its own delete, and it is an end of the
//!   gateway, so the gateway goes only once nothing is linked to it. The refusal
//!   names the gateway and the links it still has, and leaves both untouched;
//! * every call that asks a link in a terminal status (`REJECTED`, `FAILED`,
//!   `DELETED` — nothing moves a link out of one of those) to move: the answer to
//!   its link request, a change to its configuration, and a rule that routes for
//!   it. A link still moving through a status of its own keeps the retryable class,
//!   which the control rows here pin.
//!
//! The tables span what the rules generalise over: which kind of link the gateway
//! has (between two gateways, with one end outside the fabric in either
//! direction), how many it has, which end of a link the delete addresses, which
//! terminal status the link stands in, and which operation asks it to move.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_rtbfabric_rtbfabric::ops::types::LINK_STATUS_VALUES;
use service_com_amazonaws_rtbfabric_rtbfabric::state::{
    link_status_terminal, listed_modules, ComAmazonawsRtbfabricRtbfabricState, LINK_STATUS_REJECTED,
    LINK_STATUS_REQUESTED,
};
use service_com_amazonaws_rtbfabric_rtbfabric::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the test signs for.
const REGION: &str = "us-west-2";

/// How long a poll waits for a status the clock owes before it gives up. Far above
/// any span this service owes a transition, so a slow or loaded host changes how
/// many times the loop looks, never whether it succeeds.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The fixed text a delete refused for a link the gateway still has carries.
const STILL_LINKED_TEXT: &str = "at least one link";

fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or_default().to_string()
}

/// `LinkLogSettings` with its one required member, as
/// `smithy_query(query="shape", shape="LinkLogSettings")` declares it.
fn log_settings() -> Value {
    json!({ "applicationLogs": { "sampling": { "errorLog": 100.0, "filterLog": 0.0 } } })
}

/// One flow, naming a version of a module this emulator's catalog really holds.
fn one_flow() -> Value {
    let modules = listed_modules();
    let module = modules[0];
    let version = module
        .listed_versions()
        .into_iter()
        .next()
        .expect("a catalog module has a listed version");
    json!({
        "name": "Main",
        "pipeline": { "sequential": { "modules": [{
            "name": "Observe",
            "moduleVersionArn": format!(
                "arn:aws:rtbfabric:{REGION}::modules/{}/versions/{}",
                module.module_id, version.version
            ),
            "selectedActions": ["OBSERVE"],
            "failureMode": "OPEN",
        }] } },
    })
}

/// The one emulated service, behind the same `MultiServiceRouter` the production
/// router assembles, so these calls take the real deserialize -> validate ->
/// handle -> serialize path.
struct Fabric {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Fabric {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Send one restJson1 request and answer with `(status, wire error code, body)`:
    /// a refusal is a status AND a code, and a caller's SDK dispatches on the code.
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> (u16, String, Value) {
        let bytes = match body {
            Some(body) => Bytes::from(serde_json::to_vec(&body).expect("serialize the body")),
            None => Bytes::new(),
        };
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!("https://rtbfabric.{REGION}.amazonaws.com{path}"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/rtbfabric/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(bytes)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, code, parsed)
    }

    /// Read `path`, asserting the read itself answered.
    async fn read(&self, case: &str, path: &str) -> Value {
        let (status, _, body) = self.send("GET", path, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the read of {path:?} to answer 200, got {status} {body:?}"
        );
        body
    }

    /// Read `path` until it reports `expected`, and answer with that reading.
    ///
    /// Waits for the CONDITION rather than for a span: it looks again until the
    /// status holds, giving up only once [`POLL_DEADLINE`] has passed.
    async fn poll_status(&self, case: &str, path: &str, expected: &str) -> Value {
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let body = self.read(case, path).await;
            if text(&body, "status") == expected {
                return body;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {path:?} to reach {expected:?}, got {:?}",
                body["status"]
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// One requester gateway, over the wire.
    async fn create_requester(&self, case: &str, token: &str) -> String {
        let (status, _, body) = self
            .send(
                "POST",
                "/requester-gateway",
                Some(json!({
                    "vpcId": "vpc-0123456789abcdef0",
                    "subnetIds": ["subnet-0123456789abcdef0"],
                    "securityGroupIds": ["sg-0123456789abcdef0"],
                    "clientToken": token,
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateRequesterGateway to answer 200, got {status} {body:?}"
        );
        text(&body, "gatewayId")
    }

    /// One responder gateway, over the wire. `external` asks for the `EXTERNAL`
    /// `gatewayType`, which is the only type a link from outside the fabric is
    /// created on.
    async fn create_responder(&self, case: &str, token: &str, external: bool) -> String {
        let mut request = json!({
            "vpcId": "vpc-0123456789abcdef0",
            "subnetIds": ["subnet-0123456789abcdef0"],
            "securityGroupIds": ["sg-0123456789abcdef0"],
            "port": 443,
            "protocol": "HTTPS",
            "domainName": "responder.example.com",
            "clientToken": token,
        });
        if external {
            request["gatewayType"] = json!("EXTERNAL");
        }
        let (status, _, body) = self.send("POST", "/responder-gateway", Some(request)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateResponderGateway to answer 200, got {status} {body:?}"
        );
        text(&body, "gatewayId")
    }

    /// Open a link from `opener` to `peer` over the wire and answer with its id.
    async fn open_link(&self, case: &str, opener: &str, peer: &str) -> String {
        let (status, _, body) = self
            .send(
                "POST",
                &format!("/gateway/{opener}/create-link"),
                Some(json!({ "peerGatewayId": peer, "logSettings": log_settings() })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateLink to answer 200, got {status} {body:?}"
        );
        text(&body, "linkId")
    }

    /// Open a link whose other end is OUTSIDE the fabric, on the requester gateway.
    async fn open_outbound_external_link(&self, case: &str, gateway: &str, token: &str) -> String {
        let (status, _, body) = self
            .send(
                "POST",
                &format!("/requester-gateway/{gateway}/outbound-external-link"),
                Some(json!({
                    "clientToken": token,
                    "publicEndpoint": "https://exchange.example.com/bid",
                    "logSettings": log_settings(),
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateOutboundExternalLink to answer 200, got {status} {body:?}"
        );
        text(&body, "linkId")
    }

    /// Create a link whose traffic ARRIVES from outside the fabric, on the
    /// responder gateway.
    async fn create_inbound_external_link(&self, case: &str, gateway: &str, token: &str) -> String {
        let (status, _, body) = self
            .send(
                "POST",
                &format!("/responder-gateway/{gateway}/inbound-external-link"),
                Some(json!({ "clientToken": token, "logSettings": log_settings() })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateInboundExternalLink to answer 200, got {status} {body:?}"
        );
        text(&body, "linkId")
    }

    /// Put `status` on every stored link between two gateways.
    ///
    /// The terminal statuses beyond the one a decline leaves are reached by
    /// operations this service does not serve, so the record is set directly to
    /// cover the whole modelled set rather than only the part the wire reaches.
    fn force_link_status(&self, status: &str) {
        let state = self.engine.state::<ComAmazonawsRtbfabricRtbfabricState>();
        let mut store = state.lock();
        for link in store.links.values_mut() {
            link.status = status.to_string();
            link.settles_at = None;
        }
    }
}

// ---------------------------------------------------------------------------
// A gateway delete while the gateway still has a link.
// ---------------------------------------------------------------------------

/// Which links the gateway under test holds when the delete arrives.
enum Held {
    /// One link between the two gateways, its request outstanding.
    Fabric,
    /// One link between the two gateways the peer has declined, so the link has
    /// reached a terminal status while its record is still the gateway's link.
    FabricDeclined,
    /// That many links with one end outside the fabric, opened on the requester
    /// gateway.
    Outbound(usize),
    /// One link whose traffic arrives from outside the fabric, on the responder
    /// gateway.
    Inbound,
}

/// One row of the delete-ordering table.
struct Row {
    name: &'static str,
    held: Held,
    /// Whether the delete addresses the requester gateway; otherwise the
    /// responder, which a link between two gateways is just as much an end of.
    delete_requester: bool,
}

const ROWS: &[Row] = &[
    Row {
        name: "the requester end of a link whose request is outstanding",
        held: Held::Fabric,
        delete_requester: true,
    },
    Row {
        name: "the responder end of a link whose request is outstanding",
        held: Held::Fabric,
        delete_requester: false,
    },
    Row {
        name: "the requester end of a link the peer declined",
        held: Held::FabricDeclined,
        delete_requester: true,
    },
    Row {
        name: "a gateway holding one link with one end outside the fabric",
        held: Held::Outbound(1),
        delete_requester: true,
    },
    Row {
        name: "a gateway holding three links with one end outside the fabric",
        held: Held::Outbound(3),
        delete_requester: true,
    },
    Row {
        name: "a gateway holding a link whose traffic arrives from outside the fabric",
        held: Held::Inbound,
        delete_requester: false,
    },
];

/// What one row set up: the gateway the delete addresses, the links it has, and
/// the call that releases each of them.
struct Setup {
    gateway_path: String,
    delete_path: String,
    link_ids: Vec<String>,
    link_delete_paths: Vec<String>,
}

impl Fabric {
    async fn set_up(&self, case: &str, row: &Row) -> Setup {
        let requester = self.create_requester(case, "token-requester").await;
        let responder = self
            .create_responder(case, "token-responder", matches!(row.held, Held::Inbound))
            .await;
        let (link_ids, link_delete_paths) = match row.held {
            Held::Fabric => {
                let link_id = self.open_link(case, &requester, &responder).await;
                let delete = format!("/gateway/{requester}/link/{link_id}");
                (vec![link_id], vec![delete])
            }
            Held::FabricDeclined => {
                let link_id = self.open_link(case, &requester, &responder).await;
                let (status, _, declined) = self
                    .send(
                        "POST",
                        &format!("/gateway/{responder}/link/{link_id}/reject"),
                        None,
                    )
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected RejectLink to answer 200, got {status} {declined:?}"
                );
                let delete = format!("/gateway/{requester}/link/{link_id}");
                (vec![link_id], vec![delete])
            }
            Held::Outbound(count) => {
                let mut ids = Vec::new();
                let mut deletes = Vec::new();
                for n in 0..count {
                    let link_id = self
                        .open_outbound_external_link(case, &requester, &format!("token-link-{n}"))
                        .await;
                    deletes.push(format!(
                        "/requester-gateway/{requester}/outbound-external-link/{link_id}"
                    ));
                    ids.push(link_id);
                }
                (ids, deletes)
            }
            Held::Inbound => {
                let link_id = self
                    .create_inbound_external_link(case, &responder, "token-link")
                    .await;
                let delete =
                    format!("/responder-gateway/{responder}/inbound-external-link/{link_id}");
                (vec![link_id], vec![delete])
            }
        };
        let gateway_path = if row.delete_requester {
            format!("/requester-gateway/{requester}")
        } else {
            format!("/responder-gateway/{responder}")
        };
        Setup {
            delete_path: gateway_path.clone(),
            gateway_path,
            link_ids,
            link_delete_paths,
        }
    }
}

#[tokio::test]
async fn a_gateway_delete_is_refused_while_the_gateway_still_has_a_link() {
    for row in ROWS {
        let case = row.name;
        let fabric = Fabric::new();
        let setup = fabric.set_up(case, row).await;

        let (status, code, refused) = fabric.send("DELETE", &setup.delete_path, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the delete of a linked gateway to be refused with 400, got {status} {refused:?}"
        );
        assert_eq!(
            code, "ValidationException",
            "case {case:?}: expected ValidationException, got {code:?}"
        );
        let message = text(&refused, "message");
        assert!(
            message.contains(STILL_LINKED_TEXT),
            "case {case:?}: expected the refusal to state {STILL_LINKED_TEXT:?}, got {message:?}"
        );
        for link_id in &setup.link_ids {
            assert!(
                message.contains(link_id.as_str()),
                "case {case:?}: expected the refusal to name the link {link_id:?}, got {message:?}"
            );
        }

        // Nothing was released: the gateway is still there, it still counts its
        // links, and every link still reads back.
        let gateway = fabric.read(case, &setup.gateway_path).await;
        assert_eq!(
            gateway["totalLinksCount"],
            json!(setup.link_ids.len()),
            "case {case:?}: expected the refused delete to leave the gateway's links counted, got {gateway:?}"
        );
        for path in &setup.link_delete_paths {
            let (status, _, link) = fabric.send("GET", path, None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the refused delete to leave {path:?} readable, got {status} {link:?}"
            );
        }

        // The links go first, and then the gateway is released.
        for path in &setup.link_delete_paths {
            let (status, _, released) = fabric.send("DELETE", path, None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the delete of {path:?} to answer 200, got {status} {released:?}"
            );
        }
        let (status, _, deleted) = fabric.send("DELETE", &setup.delete_path, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the delete to be served once the links are gone, got {status} {deleted:?}"
        );
        let (status, _, gone) = fabric.send("GET", &setup.gateway_path, None).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the released gateway to be unreadable, got {status} {gone:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Every call that asks a terminal link to move.
// ---------------------------------------------------------------------------

/// One call that asks a link to move, as the wire states it.
struct Asking {
    name: &'static str,
    method: &'static str,
    /// The path, from the gateway the call addresses and the link id.
    path: fn(&Addressed) -> String,
    /// The body, from the gateway the call addresses, the link id and the
    /// concurrency precondition the link stands at.
    body: fn(&Addressed) -> Option<Value>,
    /// The terminal status this call's OWN answer leaves on the link, if any: a
    /// repeat of such a call asks for the state the link is already in, so this
    /// `@idempotent` operation answers it with that record instead of refusing it.
    repeats: Option<&'static str>,
}

/// What a call needs to address one link: the end it is addressed to, the end that
/// opened the link, the link, and the link's current precondition.
struct Addressed {
    requester: String,
    responder: String,
    link_id: String,
    lock_token: String,
}

/// Every operation this service serves that asks a link to move: the two answers
/// to its link request, the three writes that change its configuration, and the
/// rule that routes for it. Each is addressed to an end that may make that call
/// on a link whose request is outstanding, so what refuses it below is the
/// link's status rather than the end it came from.
const ASKING: &[Asking] = &[
    Asking {
        name: "AcceptLink",
        method: "POST",
        path: |it| format!("/gateway/{}/link/{}/accept", it.responder, it.link_id),
        body: |_| Some(json!({ "logSettings": log_settings() })),
        repeats: None,
    },
    Asking {
        name: "RejectLink",
        method: "POST",
        path: |it| format!("/gateway/{}/link/{}/reject", it.responder, it.link_id),
        body: |_| None,
        repeats: Some(LINK_STATUS_REJECTED),
    },
    Asking {
        name: "UpdateLink",
        method: "PATCH",
        path: |it| format!("/gateway/{}/link/{}", it.requester, it.link_id),
        body: |_| Some(json!({ "timeoutInMillis": 2500 })),
        repeats: None,
    },
    Asking {
        name: "PutLinkFlows",
        method: "PUT",
        path: |it| format!("/gateway/{}/link/{}/flows", it.requester, it.link_id),
        body: |it| Some(json!({ "lockToken": it.lock_token, "flows": [one_flow()] })),
        repeats: None,
    },
    Asking {
        name: "UpdateLinkModuleFlow",
        method: "POST",
        path: |it| format!("/gateway/{}/link/{}/module-flow", it.requester, it.link_id),
        body: |_| {
            Some(json!({
                "clientToken": "token-module-flow",
                "modules": [{ "name": "Rate Limiter" }],
            }))
        },
        repeats: None,
    },
    Asking {
        name: "CreateLinkRoutingRule",
        method: "POST",
        path: |it| {
            format!(
                "/responder-gateway/{}/link/{}/routing-rule",
                it.responder, it.link_id
            )
        },
        body: |_| {
            Some(json!({
                "clientToken": "token-rule",
                "priority": 1,
                "conditions": { "pathPrefix": "/bid" },
            }))
        },
        repeats: None,
    },
];

/// The statuses nothing moves a link out of, read off this crate's one statement
/// of that question over the modelled `LinkStatus` catalog
/// (`smithy_query(query="shape", shape="LinkStatus")`), so a member added to the
/// model is covered here.
fn terminal_statuses() -> Vec<&'static str> {
    LINK_STATUS_VALUES
        .iter()
        .copied()
        .filter(|status| link_status_terminal(status))
        .collect()
}

#[tokio::test]
async fn a_terminal_link_refuses_every_call_that_asks_it_to_move_as_an_invalid_request() {
    let statuses = terminal_statuses();
    assert!(
        statuses.len() >= 3,
        "expected the modelled catalog to carry the terminal statuses, got {statuses:?}"
    );
    for status_value in statuses {
        for asking in ASKING {
            let case = format!("{} on a {status_value} link", asking.name);
            let case = case.as_str();
            let fabric = Fabric::new();
            let requester = fabric.create_requester(case, "token-requester").await;
            let responder = fabric.create_responder(case, "token-responder", false).await;
            let link_id = fabric.open_link(case, &requester, &responder).await;
            let link_path = format!("/gateway/{requester}/link/{link_id}");
            let lock_token = text(
                &fabric
                    .poll_status(case, &link_path, LINK_STATUS_REQUESTED)
                    .await,
                "lockToken",
            );
            let addressed = Addressed {
                requester: requester.clone(),
                responder: responder.clone(),
                link_id: link_id.clone(),
                lock_token,
            };
            fabric.force_link_status(status_value);
            let before = fabric.read(case, &link_path).await;

            let (status, code, refused) = fabric
                .send(
                    asking.method,
                    &(asking.path)(&addressed),
                    (asking.body)(&addressed),
                )
                .await;

            if asking.repeats == Some(status_value) {
                // The status this very call's own answer leaves: the repeat asks
                // for the state the link is already in, so this `@idempotent`
                // operation answers it with that record rather than refusing it.
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the repeat of this call to be answered, got {status} {refused:?}"
                );
                assert_eq!(
                    text(&refused, "status"),
                    status_value,
                    "case {case:?}: expected the stored status, got {:?}",
                    refused["status"]
                );
                continue;
            }
            assert_eq!(
                status,
                400,
                "case {case:?}: expected a terminal link to refuse the call with 400, got {status} {refused:?}"
            );
            assert_eq!(
                code, "ValidationException",
                "case {case:?}: expected ValidationException, got {code:?}"
            );
            let message = text(&refused, "message");
            for named in [link_id.as_str(), status_value] {
                assert!(
                    message.contains(named),
                    "case {case:?}: expected the refusal to name {named:?}, got {message:?}"
                );
            }
            let after = fabric.read(case, &link_path).await;
            assert_eq!(
                after, before,
                "case {case:?}: expected the refused call to change nothing, got {after:?} after {before:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_link_that_is_still_moving_keeps_the_retryable_refusal() {
    // The control for the rule above: a refusal a LATER state of the store clears
    // — the end that opened the link cannot answer its own request, and the
    // acceptance of a link whose request is already answered asks for settings the
    // record does not hold — stays the retryable class.
    for (case, method, path, body) in [
        (
            "the opening end answering its own request",
            "POST",
            "accept",
            Some(json!({ "logSettings": log_settings() })),
        ),
        (
            "the opening end declining its own request",
            "POST",
            "reject",
            None,
        ),
    ] {
        let fabric = Fabric::new();
        let requester = fabric.create_requester(case, "token-requester").await;
        let responder = fabric.create_responder(case, "token-responder", false).await;
        let link_id = fabric.open_link(case, &requester, &responder).await;

        let (status, code, refused) = fabric
            .send(
                method,
                &format!("/gateway/{requester}/link/{link_id}/{path}"),
                body,
            )
            .await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected the retryable refusal to answer 409, got {status} {refused:?}"
        );
        assert_eq!(
            code, "ConflictException",
            "case {case:?}: expected ConflictException, got {code:?}"
        );
    }

    // And so does an accept of a link whose request this operation has already
    // answered, stating OTHER settings than the record holds.
    let case = "an accept restating other settings";
    let fabric = Fabric::new();
    let requester = fabric.create_requester(case, "token-requester").await;
    let responder = fabric.create_responder(case, "token-responder", false).await;
    let link_id = fabric.open_link(case, &requester, &responder).await;
    let accept_path = format!("/gateway/{responder}/link/{link_id}/accept");
    let (status, _, accepted) = fabric
        .send(
            "POST",
            &accept_path,
            Some(json!({ "logSettings": log_settings() })),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected AcceptLink to answer 200, got {status} {accepted:?}"
    );
    let (status, code, refused) = fabric
        .send(
            "POST",
            &accept_path,
            Some(json!({
                "logSettings": {
                    "applicationLogs": { "sampling": { "errorLog": 50.0, "filterLog": 10.0 } }
                }
            })),
        )
        .await;
    assert_eq!(
        status, 409,
        "case {case:?}: expected the retryable refusal to answer 409, got {status} {refused:?}"
    );
    assert_eq!(
        code, "ConflictException",
        "case {case:?}: expected ConflictException, got {code:?}"
    );
}
