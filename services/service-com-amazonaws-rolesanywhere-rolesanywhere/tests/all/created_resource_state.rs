// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the state a CREATE leaves behind, and for the notification
//! settings a trust anchor is created or customized with.
//!
//! The rules under test:
//!
//! * A create's optional `enabled` member carries no modelled default
//!   (`smithy_query(query="shape", shape="CreateTrustAnchorRequest")`: `enabled` is a plain
//!   `Boolean` with no `@default`), so a request that omits it creates the resource with
//!   the flag OFF — nothing trusts the certificate authority, nothing vends from the
//!   profile and nothing is revoked by the list until the separate enable call says so.
//!   The rule holds for every create of this service that carries the member.
//! * A request's `notificationSettings` list is applied per `NotificationSettingKey` (the
//!   event and the channel, with an unnamed channel meaning every channel), and a list
//!   that names one key more than once settles on the FIRST entry for that key: a setting
//!   this request has already written is not replaced by a later entry of the same
//!   request, while a key the anchor held from an earlier call — a service default
//!   included — is replaced. A repeat is unavoidable at the modelled 50-entry cap of
//!   `NotificationSettings` against the two-value `NotificationEvent` enum.
//! * A `threshold` is the lead time of a setting that is IN FORCE — "This value is
//!   required for a notification setting that is enabled"
//!   (`smithy_query(query="doc", shape="NotificationSetting", member="threshold")`) — so a
//!   setting read back as not enabled is reported without one, while the write that
//!   submitted that setting echoes the threshold it was handed.
//!
//! Each test therefore spans a TABLE of inputs rather than one recorded request.
//!
//! The harness below is local to this suite: each sibling suite's client is private to
//! its own module, and the targets are compiled into one test binary only as separate
//! modules.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// A PEM bundle holding one real certificate authority, kept beside the suites that need
/// one: `CreateTrustAnchor` refuses certificate data it cannot read as PEM X.509
/// certificates.
const CERTIFICATE_BUNDLE_PEM: &str = include_str!("../data/certificate_authority_a.pem");

/// A certificate revocation list in the PEM form `ImportCrl` accepts.
const CRL_PEM: &str = "-----BEGIN X509 CRL-----\nZW11bGF0ZWQtdGVzdC1jcmw=\n-----END X509 CRL-----\n";

/// The Region the suite signs for.
const REGION: &str = "us-west-2";

/// The account every emulated ARN carries (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// Every value the modelled `NotificationEvent` enum accepts, in the order the model
/// lists them (`smithy_query(query="shape", shape="NotificationEvent")`).
const NOTIFICATION_EVENTS: [&str; 2] = ["CA_CERTIFICATE_EXPIRY", "END_ENTITY_CERTIFICATE_EXPIRY"];

/// The only value the modelled `NotificationChannel` enum accepts, and the channel a
/// setting that names none applies to.
const ALL_CHANNELS: &str = "ALL";

/// The published `@length` cap of `NotificationSettings` (`@length(0, 50)`).
const MAX_NOTIFICATION_SETTINGS: i64 = 50;

/// A client over one emulator: one engine, one mounted service, so every request in a
/// test observes the state the previous one wrote.
struct Client {
    router: MultiServiceRouter,
}

/// One HTTP answer: the status and the parsed JSON body (`Value::Null` for an empty body).
#[derive(Debug)]
struct Answer {
    status: u16,
    body: Value,
}

impl Client {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_rolesanywhere_rolesanywhere::EmulatedService::new(engine),
        );
        Self { router }
    }

    async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> Answer {
        let payload = body
            .map(|value| bytes::Bytes::from(serde_json::to_vec(&value).expect("serialize body")))
            .unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            // The SigV4 credential scope is how the router resolves the service and how
            // the handler learns the request's Region.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/rolesanywhere/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .body(payload)
            .expect("build request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Answer { status, body }
    }

    async fn create_trust_anchor(&self, body: Value) -> Answer {
        self.send("POST", "/trustanchors", Some(body)).await
    }

    async fn get_trust_anchor(&self, id: &str) -> Answer {
        self.send("GET", &format!("/trustanchor/{id}"), None).await
    }

    async fn list_trust_anchors(&self) -> Answer {
        self.send("GET", "/trustanchors", None).await
    }

    async fn delete_trust_anchor(&self, id: &str) -> Answer {
        self.send("DELETE", &format!("/trustanchor/{id}"), None)
            .await
    }

    async fn put_notification_settings(&self, id: &str, settings: Value) -> Answer {
        self.send(
            "PATCH",
            "/put-notifications-settings",
            Some(json!({"trustAnchorId": id, "notificationSettings": settings})),
        )
        .await
    }
}

/// A `CreateTrustAnchor` body carrying the members this suite varies.
fn trust_anchor_body(name: &str) -> Value {
    json!({
        "name": name,
        "source": {
            "sourceType": "CERTIFICATE_BUNDLE",
            "sourceData": {"x509CertificateData": CERTIFICATE_BUNDLE_PEM},
        },
    })
}

/// The resource detail a successful call answered with, under the member that carries it.
fn detail_of(case: &str, member: &str, expected_status: u16, answer: &Answer) -> Value {
    assert_eq!(
        answer.status, expected_status,
        "case {case:?}: expected HTTP {expected_status}, got {answer:?}"
    );
    answer
        .body
        .get(member)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no {member} in {answer:?}"))
}

/// The id member of a detail.
fn id_of(case: &str, detail: &Value, member: &str) -> String {
    detail
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no {member} in {detail:?}"))
        .to_string()
}

/// The `enabled` flag a detail reports.
fn enabled_of(case: &str, detail: &Value) -> bool {
    detail
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| panic!("case {case:?}: enabled must be a boolean, got {detail:?}"))
}

/// The notification setting a trust anchor reports for one event.
fn setting_of(case: &str, anchor: &Value, event: &str) -> Value {
    anchor
        .get("notificationSettings")
        .and_then(Value::as_array)
        .and_then(|settings| {
            settings
                .iter()
                .find(|setting| setting.get("event").and_then(Value::as_str) == Some(event))
                .cloned()
        })
        .unwrap_or_else(|| panic!("case {case:?}: no setting for {event} in {anchor:?}"))
}

/// The `threshold` a trust anchor reports for one event, or `None` where it reports none.
fn threshold_of(case: &str, anchor: &Value, event: &str) -> Option<i64> {
    setting_of(case, anchor, event)
        .get("threshold")
        .map(|threshold| {
            threshold.as_i64().unwrap_or_else(|| {
                panic!("case {case:?}: threshold for {event} must be an integer, got {threshold:?}")
            })
        })
}

/// One notification setting as a request carries it.
fn setting(event: &str, enabled: bool, threshold: Option<i64>, channel: Option<&str>) -> Value {
    let mut value = json!({"enabled": enabled, "event": event});
    if let Some(threshold) = threshold {
        value["threshold"] = json!(threshold);
    }
    if let Some(channel) = channel {
        value["channel"] = json!(channel);
    }
    value
}

/// What a create whose request does not enable the resource leaves behind: the flag OFF,
/// on the create's own answer and on the read that follows it.
///
/// The rows span every create of this service that carries the optional `enabled` member —
/// `CreateTrustAnchor`, `CreateProfile` and `ImportCrl` — against each way the member can
/// arrive: absent, explicitly false, explicitly true.
#[tokio::test]
async fn a_create_that_does_not_enable_the_resource_leaves_it_off() {
    let client = Client::new();
    let anchor_arn = {
        let created = detail_of(
            "setup",
            "trustAnchor",
            201,
            &client
                .create_trust_anchor(trust_anchor_body("crl anchor"))
                .await,
        );
        id_of("setup", &created, "trustAnchorArn")
    };

    // (the operation's label, its path, the member its answer carries, the member its
    // read is addressed by, the read's path prefix, the body builder — which is handed
    // the resource name and the trust anchor ARN a CRL is imported against)
    type Body = fn(&str, &str) -> Value;
    let creates: [(&str, &str, &str, &str, &str, Body); 3] = [
        (
            "CreateTrustAnchor",
            "/trustanchors",
            "trustAnchor",
            "trustAnchorId",
            "/trustanchor",
            |name, _anchor| trust_anchor_body(name),
        ),
        (
            "CreateProfile",
            "/profiles",
            "profile",
            "profileId",
            "/profile",
            |name, _anchor| {
                json!({"name": name, "roleArns": [format!("arn:aws:iam::{ACCOUNT}:role/Vend")]})
            },
        ),
        (
            "ImportCrl",
            "/crls",
            "crl",
            "crlId",
            "/crl",
            |name, anchor| {
                json!({
                    "name": name,
                    "crlData": aws_smithy_types::base64::encode(CRL_PEM.as_bytes()),
                    "trustAnchorArn": anchor,
                })
            },
        ),
    ];

    for (operation, path, detail_member, id_member, read_prefix, body_of) in creates {
        for (label, requested) in [
            ("absent", None),
            ("explicitly-false", Some(false)),
            ("explicitly-true", Some(true)),
        ] {
            let case = format!("{operation}-enabled-{label}");
            let case = case.as_str();
            let mut body = body_of(&format!("{operation} {label}"), &anchor_arn);
            if let Some(enabled) = requested {
                body["enabled"] = json!(enabled);
            }

            let created = detail_of(
                case,
                detail_member,
                201,
                &client.send("POST", path, Some(body)).await,
            );
            let expected = requested.unwrap_or(false);
            assert_eq!(
                enabled_of(case, &created),
                expected,
                "case {case:?}: the create must report enabled {expected}, got {created:?}"
            );

            let id = id_of(case, &created, id_member);
            let read = detail_of(
                case,
                detail_member,
                200,
                &client
                    .send("GET", &format!("{read_prefix}/{id}"), None)
                    .await,
            );
            assert_eq!(
                enabled_of(case, &read),
                expected,
                "case {case:?}: the read must report enabled {expected}, got {read:?}"
            );
        }
    }
}

/// A settings list that names one key more than once settles on the FIRST entry for that
/// key, while a later REQUEST replaces what the anchor holds — on the create path and on
/// `PutNotificationSettings` alike, in the answer and in the read that follows.
///
/// The rows differ along what the rule generalises over: how many entries repeat a key,
/// which keys repeat, the order they arrive in, how the repeat spells its channel, and a
/// list at the published 50-entry cap.
#[tokio::test]
async fn repeated_notification_settings_in_one_request_keep_the_first() {
    let [ca, end_entity] = NOTIFICATION_EVENTS;
    // A list at the modelled cap: one entry per position, alternating the two events, each
    // with its own threshold, so the first entry for each key carries thresholds 1 and 2.
    let at_the_cap: Vec<Value> = (1..=MAX_NOTIFICATION_SETTINGS)
        .map(|index| {
            let event = NOTIFICATION_EVENTS[(index as usize - 1) % NOTIFICATION_EVENTS.len()];
            setting(event, true, Some(index), None)
        })
        .collect();

    // (case, the settings the request carries, the threshold each key must then report)
    let rows: Vec<(&str, Value, [Option<i64>; 2])> = vec![
        (
            "one-key-twice",
            json!([
                setting(ca, true, Some(5), None),
                setting(ca, true, Some(9), None),
            ]),
            [Some(5), None],
        ),
        (
            "one-key-twice-spelling-the-channel-both-ways",
            json!([
                setting(end_entity, true, Some(11), None),
                setting(end_entity, true, Some(22), Some(ALL_CHANNELS)),
            ]),
            [None, Some(11)],
        ),
        (
            "both-keys-repeated-out-of-order",
            json!([
                setting(end_entity, true, Some(300), None),
                setting(ca, true, Some(7), Some(ALL_CHANNELS)),
                setting(end_entity, true, Some(8), Some(ALL_CHANNELS)),
                setting(ca, true, Some(9), None),
            ]),
            [Some(7), Some(300)],
        ),
        (
            "at-the-published-cap",
            Value::Array(at_the_cap),
            [Some(1), Some(2)],
        ),
    ];

    let client = Client::new();
    // The threshold a key reports while this service, rather than a caller, configures it.
    let service_threshold = {
        let created = detail_of(
            "service-default",
            "trustAnchor",
            201,
            &client
                .create_trust_anchor(trust_anchor_body("service default anchor"))
                .await,
        );
        threshold_of("service-default", &created, ca)
    };

    for (case, settings, expected) in rows {
        // The create path: the settings land on the anchor this request creates.
        let created = detail_of(
            case,
            "trustAnchor",
            201,
            &client
                .create_trust_anchor({
                    let mut body = trust_anchor_body(&format!("{case} create"));
                    body["notificationSettings"] = settings.clone();
                    body
                })
                .await,
        );
        let created_id = id_of(case, &created, "trustAnchorId");
        let read = detail_of(
            case,
            "trustAnchor",
            200,
            &client.get_trust_anchor(&created_id).await,
        );

        // The write path: the same list against an anchor holding this service's own
        // settings.
        let plain = detail_of(
            case,
            "trustAnchor",
            201,
            &client
                .create_trust_anchor(trust_anchor_body(&format!("{case} put")))
                .await,
        );
        let put_id = id_of(case, &plain, "trustAnchorId");
        let put = detail_of(
            case,
            "trustAnchor",
            200,
            &client.put_notification_settings(&put_id, settings).await,
        );
        let put_read = detail_of(
            case,
            "trustAnchor",
            200,
            &client.get_trust_anchor(&put_id).await,
        );

        for (event, expected) in NOTIFICATION_EVENTS.iter().zip(expected) {
            // A key the request said nothing about keeps the setting this service
            // configures for it.
            let expected = expected.or(service_threshold);
            for (path, anchor) in [
                ("CreateTrustAnchor", &created),
                ("CreateTrustAnchor/GetTrustAnchor", &read),
                ("PutNotificationSettings", &put),
                ("PutNotificationSettings/GetTrustAnchor", &put_read),
            ] {
                let labelled = format!("{case}/{path}");
                assert_eq!(
                    threshold_of(&labelled, anchor, event),
                    expected,
                    "case {labelled:?}: the setting for {event} must report threshold \
                     {expected:?}, got {anchor:?}"
                );
            }
        }
    }

    // And a LATER request still replaces the key a held setting occupies: precedence is
    // within one list, not across calls.
    let case = "a-later-request-replaces-the-held-setting";
    let held = detail_of(
        case,
        "trustAnchor",
        201,
        &client
            .create_trust_anchor({
                let mut body = trust_anchor_body("replaced anchor");
                body["notificationSettings"] = json!([setting(ca, true, Some(5), None)]);
                body
            })
            .await,
    );
    let held_id = id_of(case, &held, "trustAnchorId");
    let replaced = detail_of(
        case,
        "trustAnchor",
        200,
        &client
            .put_notification_settings(&held_id, json!([setting(ca, true, Some(9), None)]))
            .await,
    );
    assert_eq!(
        threshold_of(case, &replaced, ca),
        Some(9),
        "case {case:?}: the write must replace the held setting, got {replaced:?}"
    );
    let replaced_read = detail_of(
        case,
        "trustAnchor",
        200,
        &client.get_trust_anchor(&held_id).await,
    );
    assert_eq!(
        threshold_of(case, &replaced_read, ca),
        Some(9),
        "case {case:?}: the read must report the replacement, got {replaced_read:?}"
    );
}

/// A notification setting that is not enabled is READ back without a threshold, while the
/// write that submitted it echoes the threshold it was handed.
///
/// The rows differ along what the rule generalises over: whether the submitted setting is
/// enabled, whether it carries a threshold at all, and which key it occupies.
#[tokio::test]
async fn a_setting_that_is_not_enabled_is_read_back_without_a_threshold() {
    /// One row: the setting a request submits for `event`, the threshold the write that
    /// submitted it echoes, and the threshold every read of the anchor then reports.
    struct Row {
        case: &'static str,
        event: &'static str,
        submitted: Value,
        echoed: Option<i64>,
        read_back: Option<i64>,
    }

    let [ca, end_entity] = NOTIFICATION_EVENTS;
    let rows: Vec<Row> = vec![
        Row {
            case: "disabled-with-a-threshold",
            event: ca,
            submitted: setting(ca, false, Some(30), None),
            echoed: Some(30),
            read_back: None,
        },
        Row {
            case: "disabled-without-a-threshold",
            event: end_entity,
            submitted: setting(end_entity, false, None, Some(ALL_CHANNELS)),
            echoed: None,
            read_back: None,
        },
        Row {
            case: "enabled-with-a-threshold",
            event: end_entity,
            submitted: setting(end_entity, true, Some(360), None),
            echoed: Some(360),
            read_back: Some(360),
        },
    ];

    let client = Client::new();
    for Row {
        case,
        event,
        submitted,
        echoed,
        read_back,
    } in rows
    {
        // The create that submits the setting echoes it; every read of that anchor
        // reports what the anchor holds.
        let created = detail_of(
            case,
            "trustAnchor",
            201,
            &client
                .create_trust_anchor({
                    let mut body = trust_anchor_body(&format!("{case} create"));
                    body["notificationSettings"] = json!([submitted.clone()]);
                    body
                })
                .await,
        );
        let id = id_of(case, &created, "trustAnchorId");
        assert_eq!(
            threshold_of(case, &created, event),
            echoed,
            "case {case:?}: CreateTrustAnchor must echo threshold {echoed:?}, got {created:?}"
        );

        let read = detail_of(case, "trustAnchor", 200, &client.get_trust_anchor(&id).await);
        assert_eq!(
            threshold_of(case, &read, event),
            read_back,
            "case {case:?}: GetTrustAnchor must report threshold {read_back:?}, got {read:?}"
        );
        let page = client.list_trust_anchors().await;
        assert_eq!(
            page.status, 200,
            "case {case:?}: expected ListTrustAnchors 200, got {page:?}"
        );
        let listed = page
            .body
            .get("trustAnchors")
            .and_then(Value::as_array)
            .and_then(|anchors| {
                anchors
                    .iter()
                    .find(|anchor| anchor.get("trustAnchorId").and_then(Value::as_str) == Some(&id))
                    .cloned()
            })
            .unwrap_or_else(|| panic!("case {case:?}: {id} is not listed in {page:?}"));
        assert_eq!(
            threshold_of(case, &listed, event),
            read_back,
            "case {case:?}: the list projection must report threshold {read_back:?}, got \
             {listed:?}"
        );

        // The same setting through the write that addresses an existing anchor: its echo
        // reports the threshold it was handed, the read that follows does not.
        let put = detail_of(
            case,
            "trustAnchor",
            200,
            &client
                .put_notification_settings(&id, json!([submitted]))
                .await,
        );
        assert_eq!(
            threshold_of(case, &put, event),
            echoed,
            "case {case:?}: PutNotificationSettings must echo threshold {echoed:?}, got {put:?}"
        );
        let after_put = detail_of(case, "trustAnchor", 200, &client.get_trust_anchor(&id).await);
        assert_eq!(
            threshold_of(case, &after_put, event),
            read_back,
            "case {case:?}: the read after the write must report threshold {read_back:?}, got \
             {after_put:?}"
        );

        // The delete receipt is a read of the record as it stood, not the write's echo.
        let deleted = detail_of(
            case,
            "trustAnchor",
            200,
            &client.delete_trust_anchor(&id).await,
        );
        assert_eq!(
            threshold_of(case, &deleted, event),
            read_back,
            "case {case:?}: the delete receipt must report threshold {read_back:?}, got \
             {deleted:?}"
        );
    }
}
