// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for one rule the `/tags/{resourceArn}` surface shares with every
//! other write of this service: a tag write that leaves a record's own read reporting
//! other tags is a change accepted on that record, so a record whose read hands out a
//! concurrency precondition hands out a different one afterwards and the precondition
//! a caller read before the write is no longer current.
//!
//! The readers that hand such a precondition out are the three link readers — the
//! `lockToken` member is theirs alone — and they report the record's tags in the very
//! same response, so a tagging call that changes those tags changes what the read
//! describes. `PutLinkFlows` is the write that presents the precondition back, and it
//! is what a stale one is refused by.
//!
//! The tables span what the rule generalises over: which operation of the surface
//! writes (`TagResource` and `UntagResource`), whether the write leaves the record
//! holding other tags at all (a key added, a value replaced, a key removed, against a
//! value restated unchanged and a removal of keys the record does not hold), how many
//! keys one call names, and each of the three kinds of link whose reader hands out a
//! precondition. The last suite pins the other side of it: the change is on the record
//! the ARN addressed, so tagging a gateway, a routing rule or another link leaves a
//! link's own precondition current.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::{json, Map, Value};
use service_com_amazonaws_rtbfabric_rtbfabric::state::LINK_STATUS_ACTIVE;
use service_com_amazonaws_rtbfabric_rtbfabric::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the test signs for, and so the region every ARN it builds names.
const REGION: &str = "us-west-2";

/// How long a poll waits for a status the clock owes before it gives up. Far above any
/// span this service owes a transition, so a slow or loaded host changes how many times
/// the loop looks, never whether it succeeds.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// `LinkLogSettings` with its one required member, as
/// `smithy_query(query="shape", shape="LinkLogSettings")` declares it.
fn log_settings() -> Value {
    json!({ "applicationLogs": { "sampling": { "errorLog": 100.0, "filterLog": 0.0 } } })
}

fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or_default().to_string()
}

/// Percent-encode a value the way an AWS SDK serializes a non-greedy `@httpLabel` or an
/// `@httpQuery` value, so an ARN's `:` and `/` arrive as ONE path segment.
fn encoded(value: &str) -> String {
    utf8_percent_encode(value, NON_ALPHANUMERIC).to_string()
}

/// The `/tags/{resourceArn}` path for `resource_arn`.
fn tags_path(resource_arn: &str) -> String {
    format!("/tags/{}", encoded(resource_arn))
}

/// The `UntagResource` path: the resource in the label, the keys in the repeated
/// `tagKeys` query parameter the model binds.
fn untag_path(resource_arn: &str, tag_keys: &[&str]) -> String {
    let query: Vec<String> = tag_keys
        .iter()
        .map(|key| format!("tagKeys={}", encoded(key)))
        .collect();
    format!("{}?{}", tags_path(resource_arn), query.join("&"))
}

/// The ARN of a resource of this service, in the account and Region this emulator
/// serves.
fn resource_arn(resource: &str) -> String {
    ::engine::emulator_arn("rtbfabric", REGION, resource)
}

/// The `tags` member a read reports for a record holding exactly `pairs`: a record
/// holding none has the member left out rather than reported empty.
fn reported_tags(pairs: &[(&str, &str)]) -> Value {
    if pairs.is_empty() {
        return Value::Null;
    }
    let mut members = Map::new();
    for (key, value) in pairs {
        members.insert((*key).to_string(), json!(value));
    }
    Value::Object(members)
}

/// Which operation of the tagging surface a row drives, and with what.
#[derive(Debug, Clone, Copy)]
enum Write {
    /// `TagResource` assigning these key-value pairs.
    Tag(&'static [(&'static str, &'static str)]),
    /// `UntagResource` naming these keys.
    Untag(&'static [&'static str]),
}

/// One row of the table: a write of the surface, the tags the record holds once it has
/// been answered, and whether it left the record reporting other tags at all.
struct Row {
    name: &'static str,
    write: Write,
    holds_afterwards: &'static [(&'static str, &'static str)],
    changes_the_record: bool,
}

/// The writes a link takes in order, each measured against the record the row before it
/// left. Spans both operations of the surface, a call that names one key and a call that
/// names several, and — the other half of the rule — the calls that leave the record
/// exactly as it was.
const ROWS: &[Row] = &[
    Row {
        name: "a tag the link does not carry",
        write: Write::Tag(&[("team", "ads")]),
        holds_afterwards: &[("team", "ads")],
        changes_the_record: true,
    },
    Row {
        name: "the value the link already carries for that key",
        write: Write::Tag(&[("team", "ads")]),
        holds_afterwards: &[("team", "ads")],
        changes_the_record: false,
    },
    Row {
        name: "another value for a key the link carries",
        write: Write::Tag(&[("team", "video")]),
        holds_afterwards: &[("team", "video")],
        changes_the_record: true,
    },
    Row {
        name: "two keys at once, one of them already held with that value",
        write: Write::Tag(&[("team", "video"), ("tier", "gold")]),
        holds_afterwards: &[("team", "video"), ("tier", "gold")],
        changes_the_record: true,
    },
    Row {
        name: "a key the link carries",
        write: Write::Untag(&["tier"]),
        holds_afterwards: &[("team", "video")],
        changes_the_record: true,
    },
    Row {
        name: "a key the link does not carry",
        write: Write::Untag(&["tier"]),
        holds_afterwards: &[("team", "video")],
        changes_the_record: false,
    },
    Row {
        name: "several keys, none of them held",
        write: Write::Untag(&["tier", "owner"]),
        holds_afterwards: &[("team", "video")],
        changes_the_record: false,
    },
    Row {
        name: "every key the link holds",
        write: Write::Untag(&["team"]),
        holds_afterwards: &[],
        changes_the_record: true,
    },
];

/// One link a table drives, of whichever kind: its id, the gateway a change to it is
/// addressed through, the path its own reader answers on, and the ARN the tagging
/// surface addresses it by.
struct LinkUnderTest {
    case: &'static str,
    gateway_id: String,
    link_id: String,
    read_path: String,
    arn: String,
}

/// The one emulated service, behind the same `MultiServiceRouter` the production router
/// assembles, so these calls take the real deserialize -> validate -> handle ->
/// serialize path.
struct Fabric {
    router: MultiServiceRouter,
}

impl Fabric {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Send one restJson1 request and return `(status, the wire error code, the body)`.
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

    /// Read a resource's own reading, asserting the read itself answered.
    async fn read(&self, case: &str, path: &str) -> Value {
        let (status, _, body) = self.send("GET", path, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a read of {path:?} to answer 200, got {status} {body:?}"
        );
        body
    }

    /// Read a link until it reports `expected`: the status is owed by the clock, so the
    /// test waits for the CONDITION rather than for a span.
    async fn poll_status(&self, path: &str, expected: &str) -> Value {
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let (status, _, body) = self.send("GET", path, None).await;
            assert_eq!(
                status, 200,
                "expected a read of {path:?} to answer 200, got {status} {body:?}"
            );
            if text(&body, "status") == expected {
                return body;
            }
            assert!(
                Instant::now() < deadline,
                "expected {path:?} to reach {expected:?}, got {:?}",
                body["status"]
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Drive one write of the tagging surface against `arn`, asserting the surface
    /// answered it.
    async fn write_tags(&self, case: &str, arn: &str, write: Write) {
        let (status, _, body) = match write {
            Write::Tag(pairs) => {
                let mut tags = Map::new();
                for (key, value) in pairs {
                    tags.insert((*key).to_string(), json!(value));
                }
                self.send(
                    "POST",
                    &tags_path(arn),
                    Some(json!({ "tags": Value::Object(tags) })),
                )
                .await
            }
            Write::Untag(keys) => self.send("DELETE", &untag_path(arn, keys), None).await,
        };
        assert_eq!(
            status, 204,
            "case {case:?}: expected {write:?} on a stored link to answer 204, got {status} {body:?}"
        );
    }

    /// Present `lock_token` back to `PutLinkFlows`, stating the empty configuration, and
    /// return `(status, the wire error code, the body)`.
    async fn put_flows(
        &self,
        gateway_id: &str,
        link_id: &str,
        lock_token: &str,
    ) -> (u16, String, Value) {
        self.send(
            "PUT",
            &format!("/gateway/{gateway_id}/link/{link_id}/flows"),
            Some(json!({ "lockToken": lock_token, "flows": [] })),
        )
        .await
    }

    /// A requester gateway and a responder gateway that takes links from outside the
    /// fabric, as `(the requester's id, the responder's id)`.
    async fn gateway_pair(&self, token: &str) -> (String, String) {
        let (status, _, requester) = self
            .send(
                "POST",
                "/requester-gateway",
                Some(json!({
                    "vpcId": "vpc-0123456789abcdef0",
                    "subnetIds": ["subnet-0123456789abcdef0"],
                    "securityGroupIds": ["sg-0123456789abcdef0"],
                    "clientToken": format!("{token}-requester"),
                })),
            )
            .await;
        assert_eq!(status, 200, "CreateRequesterGateway: {status} {requester:?}");
        let (status, _, responder) = self
            .send(
                "POST",
                "/responder-gateway",
                Some(json!({
                    "vpcId": "vpc-0123456789abcdef0",
                    "subnetIds": ["subnet-0123456789abcdef0"],
                    "securityGroupIds": ["sg-0123456789abcdef0"],
                    "port": 443,
                    "protocol": "HTTPS",
                    "domainName": "responder.example.com",
                    "gatewayType": "EXTERNAL",
                    "clientToken": format!("{token}-responder"),
                })),
            )
            .await;
        assert_eq!(status, 200, "CreateResponderGateway: {status} {responder:?}");
        (text(&requester, "gatewayId"), text(&responder, "gatewayId"))
    }

    /// One link of each kind whose reader hands out a concurrency precondition, each
    /// brought up: a link between two gateways, a link whose traffic arrives from
    /// outside the fabric, and a link whose traffic leaves it. The creates are all
    /// issued before any link is polled, so the spans the clock owes them run together.
    async fn one_link_of_each_kind(&self, token: &str) -> Vec<LinkUnderTest> {
        let (requester_id, responder_id) = self.gateway_pair(token).await;

        let (status, _, link) = self
            .send(
                "POST",
                &format!("/gateway/{requester_id}/create-link"),
                Some(json!({ "peerGatewayId": responder_id, "logSettings": log_settings() })),
            )
            .await;
        assert_eq!(status, 200, "CreateLink: {status} {link:?}");
        let between_id = text(&link, "linkId");
        let (status, _, accepted) = self
            .send(
                "POST",
                &format!("/gateway/{responder_id}/link/{between_id}/accept"),
                Some(json!({ "logSettings": log_settings() })),
            )
            .await;
        assert_eq!(status, 200, "AcceptLink: {status} {accepted:?}");

        let (status, _, inbound) = self
            .send(
                "POST",
                &format!("/responder-gateway/{responder_id}/inbound-external-link"),
                Some(json!({
                    "logSettings": log_settings(),
                    "clientToken": format!("{token}-inbound"),
                })),
            )
            .await;
        assert_eq!(status, 200, "CreateInboundExternalLink: {status} {inbound:?}");
        let inbound_id = text(&inbound, "linkId");

        let (status, _, outbound) = self
            .send(
                "POST",
                &format!("/requester-gateway/{requester_id}/outbound-external-link"),
                Some(json!({
                    "publicEndpoint": "https://exchange.example.com",
                    "logSettings": log_settings(),
                    "clientToken": format!("{token}-outbound"),
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateOutboundExternalLink: {status} {outbound:?}"
        );
        let outbound_id = text(&outbound, "linkId");

        let links = vec![
            // Addressed through its responder end, which is one of the two gateways
            // either of which addresses it.
            LinkUnderTest {
                case: "a link between two gateways",
                read_path: format!("/gateway/{responder_id}/link/{between_id}"),
                arn: resource_arn(&format!("gateway/{responder_id}/link/{between_id}")),
                gateway_id: responder_id.clone(),
                link_id: between_id,
            },
            LinkUnderTest {
                case: "a link whose traffic arrives from outside the fabric",
                read_path: format!(
                    "/responder-gateway/{responder_id}/inbound-external-link/{inbound_id}"
                ),
                arn: resource_arn(&format!("gateway/{responder_id}/link/{inbound_id}")),
                gateway_id: responder_id,
                link_id: inbound_id,
            },
            LinkUnderTest {
                case: "a link whose traffic leaves the fabric",
                read_path: format!(
                    "/requester-gateway/{requester_id}/outbound-external-link/{outbound_id}"
                ),
                arn: resource_arn(&format!("gateway/{requester_id}/link/{outbound_id}")),
                gateway_id: requester_id,
                link_id: outbound_id,
            },
        ];
        for link in &links {
            self.poll_status(&link.read_path, LINK_STATUS_ACTIVE).await;
        }
        links
    }
}

/// A tagging write that leaves a link reporting other tags moves the precondition that
/// link's reader hands out, and the precondition read before it is then refused; one
/// that leaves the link exactly as it was moves nothing and leaves it usable.
#[tokio::test]
async fn a_tagging_write_that_changes_a_link_makes_a_precondition_read_before_it_stale() {
    let fabric = Fabric::new();
    let links = fabric.one_link_of_each_kind("tag-precondition").await;

    for link in &links {
        for row in ROWS {
            let case = format!("{}: {}", link.case, row.name);
            let before = fabric.read(&case, &link.read_path).await;
            let presented = text(&before, "lockToken");
            assert!(
                !presented.is_empty(),
                "case {case:?}: expected a link read to hand out a lockToken, got {before:?}"
            );
            let tags_before = before["tags"].clone();

            fabric.write_tags(&case, &link.arn, row.write).await;

            let after = fabric.read(&case, &link.read_path).await;
            assert_eq!(
                after["tags"],
                reported_tags(row.holds_afterwards),
                "case {case:?}: expected the read to report the tags the write left, got {:?}",
                after["tags"]
            );
            let current = text(&after, "lockToken");
            assert_eq!(
                after["tags"] != tags_before,
                row.changes_the_record,
                "case {case:?}: expected the write to leave the link reporting {} tags, got {:?} after {tags_before:?}",
                if row.changes_the_record { "other" } else { "the same" },
                after["tags"]
            );
            assert_eq!(
                current != presented,
                row.changes_the_record,
                "case {case:?}: expected a write that changed the link to hand out another lockToken and one that changed nothing to hand out the same, got {current:?} after {presented:?}"
            );

            // The precondition the caller read BEFORE the tagging write, presented back
            // to the conditional write: refused once the link has changed, usable while
            // it has not.
            let (status, code, body) = fabric
                .put_flows(&link.gateway_id, &link.link_id, &presented)
                .await;
            if row.changes_the_record {
                assert_eq!(
                    status, 409,
                    "case {case:?}: expected the precondition the write made stale to be refused, got {status} {body:?}"
                );
                assert_eq!(
                    code, "ConflictException",
                    "case {case:?}: expected the modelled conflict code, got {code:?}"
                );
                assert!(
                    !text(&body, "message").contains(&presented),
                    "case {case:?}: a refusal must not echo the token presented, got {body:?}"
                );

                // The precondition the link stands at now is the one that works, so a
                // caller that reads again can make its change.
                let (status, _, accepted) = fabric
                    .put_flows(&link.gateway_id, &link.link_id, &current)
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the link's current precondition to be accepted, got {status} {accepted:?}"
                );
            } else {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected a write that changed nothing to leave the precondition usable, got {status} {body:?}"
                );
            }
        }
    }
}

/// The change is on the record the ARN addressed: tagging another record of the store —
/// a gateway, a routing rule, another link — leaves a link's own precondition current.
#[tokio::test]
async fn tagging_another_record_leaves_a_link_s_precondition_current() {
    let fabric = Fabric::new();
    let links = fabric.one_link_of_each_kind("tag-other-record").await;
    let between = &links[0];
    let outbound = &links[2];

    let (status, _, rule) = fabric
        .send(
            "POST",
            &format!(
                "/responder-gateway/{}/link/{}/routing-rule",
                between.gateway_id, between.link_id
            ),
            Some(json!({
                "clientToken": "tag-other-record-rule",
                "priority": 1,
                "conditions": { "pathPrefix": "/bid" },
            })),
        )
        .await;
    assert_eq!(status, 200, "CreateLinkRoutingRule: {status} {rule:?}");
    let rule_id = text(&rule, "ruleId");

    let mut tokens: Vec<(&str, String)> = Vec::new();
    for link in &links {
        let read = fabric.read(link.case, &link.read_path).await;
        tokens.push((link.case, text(&read, "lockToken")));
    }

    for (case, arn) in [
        (
            "the gateway the link is on",
            resource_arn(&format!("gateway/{}", between.gateway_id)),
        ),
        (
            "a routing rule on the link",
            resource_arn(&format!(
                "gateway/{}/link/{}/routing-rule/{rule_id}",
                between.gateway_id, between.link_id
            )),
        ),
        ("another link of the store", outbound.arn.clone()),
    ] {
        fabric
            .write_tags(case, &arn, Write::Tag(&[("owner", "ads-eng")]))
            .await;
    }

    // Only the link that was itself tagged hands out another precondition; every other
    // link stands where it did.
    for (link, (case, presented)) in links.iter().zip(tokens.iter()) {
        let current = text(&fabric.read(case, &link.read_path).await, "lockToken");
        let addressed = link.link_id == outbound.link_id;
        assert_eq!(
            &current != presented,
            addressed,
            "case {case:?}: expected tagging another record to leave this link's precondition current, got {current:?} after {presented:?}"
        );
        let (status, _, body) = fabric
            .put_flows(&link.gateway_id, &link.link_id, presented)
            .await;
        let expected = if addressed { 409 } else { 200 };
        assert_eq!(
            status, expected,
            "case {case:?}: expected the precondition read before the tagging calls to answer {expected}, got {status} {body:?}"
        );
    }
}
