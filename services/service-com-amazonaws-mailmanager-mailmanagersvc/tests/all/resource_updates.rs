// SPDX-License-Identifier: CC0-1.0

//! What an accepted `Update*` call does to the resource it names — and what a refused one does
//! not — end to end over the wire.
//!
//! RULE under test: every `Update*` operation of this service is a PARTIAL update of the stored
//! resource. Each member the request CARRIES replaces the stored value, each member it OMITS is
//! left exactly as it was, and a list member replaces the stored list wholesale — the empty list
//! included, since the member is the resource's whole list rather than an addition to it. So the
//! read that follows an accepted update reports what that update stored, and a request refused
//! for any reason leaves the resource exactly as the last accepted call stored it.
//!
//! The tables span what that generalises over: which operation states the rule
//! (`UpdateTrafficPolicy`, `UpdateRuleSet`, `UpdateIngressPoint`, `UpdateRelay`), which SUBSET
//! of members one request names (each member alone, every member at once, and none at all), and
//! how a list member is replaced (by a longer list, by a different list of the same length, and
//! by the empty one).
//!
//! Every assertion goes through the real request path — `MultiServiceRouter::dispatch` with
//! `awsJson1_0` bodies, `POST /` and `X-Amz-Target: MailManagerSvc.<Operation>` — so what it
//! pins is the emulator's HTTP behaviour, not an internal helper.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_mailmanager_mailmanagersvc::scaffolded;
use service_com_amazonaws_mailmanager_mailmanagersvc::state;
use service_com_amazonaws_mailmanager_mailmanagersvc::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every case signs for; the ARNs the service returns must carry it.
const REGION: &str = "eu-west-1";

/// A Secrets Manager secret ARN inside `SecretArn`'s modelled pattern
/// (`smithy_query(query="shape",shape="IngressPointConfiguration")`).
const SECRET_ARN: &str = "arn:aws:secretsmanager:eu-west-1:123456789012:secret:mail-smtp-aBcDeF";

/// One emulator holding one MailManager service on one shared engine.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The signature itself is not under test here, and the fixed test credential below is
        // not this process's signing key.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Call one operation and return `(http status, parsed body)`.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("MailManagerSvc.{operation}"))
            // A signed SDK request routes by its SigV4 credential scope, whose 4th field is this
            // service's signing name (`ses`) and whose 3rd is the region the response's ARNs
            // must use.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/{REGION}/ses/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid HTTP request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            json!({})
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Call one operation that must be SERVED, and answer its body.
    async fn served(&self, case: &str, operation: &str, body: Value) -> Value {
        let (status, out) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {operation} to answer 200, got {status} {out:?}"
        );
        out
    }

    /// Call a create that must be served, and answer the identifier it minted.
    async fn created(&self, case: &str, operation: &str, member: &str, body: Value) -> String {
        let out = self.served(case, operation, body).await;
        out[member]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: {operation} returned no {member}: {out:?}"))
            .to_string()
    }

    /// Place the instant an ingress endpoint's `ACTIVE` status falls due, so a case that is not
    /// about the provisioning span reads the endpoint on the far side of it without waiting.
    fn set_active_at(&self, ingress_point_id: &str, active_at_millis: i64) {
        let store = state::service_state(&*self.engine).expect("this service's store");
        let mut store = store.lock();
        let record = store
            .ingress_points
            .get_mut(ingress_point_id)
            .unwrap_or_else(|| panic!("the store holds ingress point {ingress_point_id}"));
        record.active_at_millis = active_at_millis;
    }
}

/// The wire error code of a failure body: the `__type` member, without its namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .split('#')
        .next_back()
        .unwrap_or_default()
        .to_string()
}

/// The `Message` of a failure body.
fn error_message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("<no Message>")
        .to_string()
}

/// One member of a response body, with an absent member read as JSON null — so a case that
/// expects no member at all states that as `Value::Null` rather than as a separate assertion.
fn member<'a>(body: &'a Value, name: &str) -> &'a Value {
    body.get(name).unwrap_or(&Value::Null)
}

/// Assert that every member `expected` names reads back exactly as it names it.
fn assert_members(case: &str, operation: &str, read: &Value, expected: &Value) {
    let members = expected
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: the expectation must be an object"));
    for (name, want) in members {
        assert_eq!(
            member(read, name),
            want,
            "case {case:?}: expected {operation} to report {name} as {want:?}, got \
             {:?} (whole read {read:?})",
            member(read, name)
        );
    }
}

/// A `PolicyStatement` on an IPv4 condition, carrying `action` and matching `cidr` under
/// `operator` (`smithy_query(query="shape",shape="PolicyStatement,IngressIpv4Expression")`).
fn ip_statement(action: &str, operator: &str, cidr: &str) -> Value {
    json!({
        "Conditions": [{
            "IpExpression": {
                "Evaluate": { "Attribute": "SENDER_IP" },
                "Operator": operator,
                "Values": [cidr],
            }
        }],
        "Action": action,
    })
}

/// A `Rule` named `name` that drops the message (`smithy_query(query="shape",shape="Rule")`).
fn drop_rule(name: &str) -> Value {
    json!({ "Name": name, "Actions": [{ "Drop": {} }] })
}

/// A `Rule` carrying an IP condition under `operator`, which is where the rule-set table reads
/// the stored `RuleIpOperator` back from (`CIDR_MATCHES | NOT_CIDR_MATCHES`).
fn ip_rule(name: &str, operator: &str) -> Value {
    json!({
        "Name": name,
        "Conditions": [{
            "IpExpression": {
                "Evaluate": { "Attribute": "SOURCE_IP" },
                "Operator": operator,
                "Values": ["10.0.0.0/8"],
            }
        }],
        "Actions": [{ "Drop": {} }],
    })
}

/// The traffic policy every row of the traffic-policy table starts from: a DENY policy with one
/// statement and a size ceiling, so each member a row does NOT name can be seen to survive.
fn baseline_policy() -> Value {
    json!({
        "TrafficPolicyName": "baseline-policy",
        "DefaultAction": "DENY",
        "MaxMessageSizeBytes": 1_048_576,
        "PolicyStatements": [ip_statement("ALLOW", "CIDR_MATCHES", "10.0.0.0/8")],
    })
}

/// RULE: `UpdateTrafficPolicy` applies every member the request names to the stored policy and
/// leaves every member it omits alone, so `GetTrafficPolicy` reports what the update stored.
#[tokio::test]
async fn update_traffic_policy_applies_the_members_it_names_and_leaves_the_rest() {
    let harness = Harness::new();

    let replacement = vec![
        ip_statement("DENY", "NOT_CIDR_MATCHES", "192.168.0.0/16"),
        ip_statement("ALLOW", "CIDR_MATCHES", "172.16.0.0/12"),
    ];

    // Rows: each member alone, several at once, every member at once, and none at all — plus the
    // three shapes a list replacement takes (longer, same length, empty).
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "no member at all leaves the whole policy where it was",
            json!({}),
            json!({
                "TrafficPolicyName": "baseline-policy",
                "DefaultAction": "DENY",
                "MaxMessageSizeBytes": 1_048_576,
                "PolicyStatements": [ip_statement("ALLOW", "CIDR_MATCHES", "10.0.0.0/8")],
            }),
        ),
        (
            "only the default action",
            json!({ "DefaultAction": "ALLOW" }),
            json!({
                "TrafficPolicyName": "baseline-policy",
                "DefaultAction": "ALLOW",
                "MaxMessageSizeBytes": 1_048_576,
                "PolicyStatements": [ip_statement("ALLOW", "CIDR_MATCHES", "10.0.0.0/8")],
            }),
        ),
        (
            "only the size ceiling",
            json!({ "MaxMessageSizeBytes": 2_097_152 }),
            json!({
                "TrafficPolicyName": "baseline-policy",
                "DefaultAction": "DENY",
                "MaxMessageSizeBytes": 2_097_152,
                "PolicyStatements": [ip_statement("ALLOW", "CIDR_MATCHES", "10.0.0.0/8")],
            }),
        ),
        (
            "only the name",
            json!({ "TrafficPolicyName": "renamed-policy" }),
            json!({
                "TrafficPolicyName": "renamed-policy",
                "DefaultAction": "DENY",
                "MaxMessageSizeBytes": 1_048_576,
                "PolicyStatements": [ip_statement("ALLOW", "CIDR_MATCHES", "10.0.0.0/8")],
            }),
        ),
        (
            "a longer statement list replaces the stored one",
            json!({ "PolicyStatements": replacement.clone() }),
            json!({
                "TrafficPolicyName": "baseline-policy",
                "DefaultAction": "DENY",
                "MaxMessageSizeBytes": 1_048_576,
                "PolicyStatements": replacement.clone(),
            }),
        ),
        (
            "a statement list of the same length replaces the stored one",
            json!({ "PolicyStatements": [ip_statement("DENY", "NOT_CIDR_MATCHES", "10.0.0.0/8")] }),
            json!({
                "TrafficPolicyName": "baseline-policy",
                "DefaultAction": "DENY",
                "MaxMessageSizeBytes": 1_048_576,
                "PolicyStatements": [ip_statement("DENY", "NOT_CIDR_MATCHES", "10.0.0.0/8")],
            }),
        ),
        (
            "the empty statement list replaces the stored one",
            json!({ "PolicyStatements": [] }),
            json!({
                "TrafficPolicyName": "baseline-policy",
                "DefaultAction": "DENY",
                "MaxMessageSizeBytes": 1_048_576,
                "PolicyStatements": [],
            }),
        ),
        (
            "every member at once",
            json!({
                "TrafficPolicyName": "fully-updated-policy",
                "DefaultAction": "ALLOW",
                "MaxMessageSizeBytes": 4_194_304,
                "PolicyStatements": replacement.clone(),
            }),
            json!({
                "TrafficPolicyName": "fully-updated-policy",
                "DefaultAction": "ALLOW",
                "MaxMessageSizeBytes": 4_194_304,
                "PolicyStatements": replacement.clone(),
            }),
        ),
    ];

    for (case, update, expected) in rows {
        let traffic_policy_id = harness
            .created(
                case,
                "CreateTrafficPolicy",
                "TrafficPolicyId",
                baseline_policy(),
            )
            .await;

        let before = harness
            .served(
                case,
                "GetTrafficPolicy",
                json!({ "TrafficPolicyId": traffic_policy_id }),
            )
            .await;

        let mut body = update;
        body["TrafficPolicyId"] = json!(traffic_policy_id);
        harness.served(case, "UpdateTrafficPolicy", body).await;

        let after = harness
            .served(
                case,
                "GetTrafficPolicy",
                json!({ "TrafficPolicyId": traffic_policy_id }),
            )
            .await;
        assert_members(case, "GetTrafficPolicy", &after, &expected);

        // The identity of the policy is untouched by an update, and the instant it was last
        // written moves: a caller comparing two reads sees the write it asked for.
        assert_eq!(
            member(&after, "TrafficPolicyArn"),
            member(&before, "TrafficPolicyArn"),
            "case {case:?}: an update must not re-mint the policy's ARN, got {after:?}"
        );
        let (updated_before, updated_after) = (
            member(&before, "LastUpdatedTimestamp").as_f64(),
            member(&after, "LastUpdatedTimestamp").as_f64(),
        );
        assert!(
            updated_after >= updated_before,
            "case {case:?}: LastUpdatedTimestamp must not move backwards, got \
             {updated_before:?} then {updated_after:?}"
        );
    }
}

/// RULE: `UpdateRuleSet` applies every member the request names to the stored rule set and
/// leaves every member it omits alone; a `Rules` list replaces the stored list wholesale.
#[tokio::test]
async fn update_rule_set_applies_the_members_it_names_and_leaves_the_rest() {
    let harness = Harness::new();

    let created_rules = json!([drop_rule("drop-everything")]);
    let replacement = json!([drop_rule("drop-listed"), ip_rule("drop-subject", "CIDR_MATCHES")]);

    // Rows: each member alone, both at once, none at all, and the three shapes a `Rules`
    // replacement takes (longer, same length, the empty list at the bottom of `Rules`' 0..40).
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "no member at all leaves the whole rule set where it was",
            json!({}),
            json!({ "RuleSetName": "baseline-rules", "Rules": created_rules.clone() }),
        ),
        (
            "only the name",
            json!({ "RuleSetName": "renamed-rules" }),
            json!({ "RuleSetName": "renamed-rules", "Rules": created_rules.clone() }),
        ),
        (
            "a longer rule list replaces the stored one",
            json!({ "Rules": replacement.clone() }),
            json!({ "RuleSetName": "baseline-rules", "Rules": replacement.clone() }),
        ),
        (
            "a rule list of the same length replaces the stored one",
            json!({ "Rules": [drop_rule("drop-something-else")] }),
            json!({
                "RuleSetName": "baseline-rules",
                "Rules": [drop_rule("drop-something-else")],
            }),
        ),
        (
            "the empty rule list replaces the stored one",
            json!({ "Rules": [] }),
            json!({ "RuleSetName": "baseline-rules", "Rules": [] }),
        ),
        (
            "both members at once",
            json!({ "RuleSetName": "fully-updated-rules", "Rules": replacement.clone() }),
            json!({ "RuleSetName": "fully-updated-rules", "Rules": replacement.clone() }),
        ),
    ];

    for (case, update, expected) in rows {
        let rule_set_id = harness
            .created(
                case,
                "CreateRuleSet",
                "RuleSetId",
                json!({ "RuleSetName": "baseline-rules", "Rules": created_rules.clone() }),
            )
            .await;

        let mut body = update;
        body["RuleSetId"] = json!(rule_set_id);
        harness.served(case, "UpdateRuleSet", body).await;

        let after = harness
            .served(case, "GetRuleSet", json!({ "RuleSetId": rule_set_id }))
            .await;
        assert_members(case, "GetRuleSet", &after, &expected);
        assert_eq!(
            member(&after, "RuleSetId"),
            &json!(rule_set_id),
            "case {case:?}: an update must not re-mint the rule set's id, got {after:?}"
        );
    }
}

/// RULE: a request a service REFUSES changes nothing, so the read that follows it reports
/// exactly what the last ACCEPTED call stored — neither the rejected values nor anything else.
#[tokio::test]
async fn a_refused_update_leaves_the_resource_as_the_last_accepted_call_stored_it() {
    let harness = Harness::new();

    // The rule set this case reads back: created with one operator, then moved to the OTHER one
    // by an accepted update, so a refusal that reverted the stored rule would be visible as the
    // created value and one that applied the rejected rule as a third value.
    let rule_set_id = harness
        .created(
            "the refused rule-set updates",
            "CreateRuleSet",
            "RuleSetId",
            json!({
                "RuleSetName": "stored-rules",
                "Rules": [ip_rule("match-source", "NOT_CIDR_MATCHES")],
            }),
        )
        .await;
    harness
        .served(
            "the accepted rule-set update",
            "UpdateRuleSet",
            json!({
                "RuleSetId": rule_set_id,
                "Rules": [ip_rule("match-source", "CIDR_MATCHES")],
            }),
        )
        .await;
    let stored = json!({
        "RuleSetName": "stored-rules",
        "Rules": [ip_rule("match-source", "CIDR_MATCHES")],
    });

    // Rows: the ways one `UpdateRuleSet` is refused — an id nothing resolves, a value outside a
    // modelled enum, a rule whose action could never assume its role, and a name outside
    // `RuleSetName`'s modelled pattern.
    let refusals: Vec<(&str, Value)> = vec![
        (
            "an IP operator outside the modelled RuleIpOperator enum",
            json!({
                "RuleSetId": rule_set_id,
                "Rules": [ip_rule("match-source", "CIDR_IN")],
            }),
        ),
        (
            "a rule whose action names something that is not a role ARN",
            json!({
                "RuleSetId": rule_set_id,
                "Rules": [{
                    "Name": "publish",
                    "Actions": [{
                        "PublishToSns": {
                            "TopicArn": format!(
                                "arn:aws:sns:{REGION}:{}:mail-events",
                                engine::EMULATOR_ACCOUNT_ID
                            ),
                            "RoleArn": "not-an-arn",
                        }
                    }],
                }],
            }),
        ),
        (
            "a name outside RuleSetName's modelled pattern",
            json!({ "RuleSetId": rule_set_id, "RuleSetName": "not a valid name" }),
        ),
    ];

    for (case, body) in refusals {
        let (status, out) = harness.call("UpdateRuleSet", body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected UpdateRuleSet to refuse with 400, got {status} {out:?}"
        );
        assert_eq!(
            error_code(&out),
            "ValidationException",
            "case {case:?}: expected the modelled ValidationException, got {out:?}"
        );

        let after = harness
            .served(case, "GetRuleSet", json!({ "RuleSetId": rule_set_id }))
            .await;
        assert_members(case, "GetRuleSet", &after, &stored);
    }

    // And an id this service holds no resource under is the modelled `ResourceNotFoundException`
    // for each resource kind, in that kind's own sentence — with nothing written for it.
    let missing: Vec<(&str, &str, Value, String)> = vec![
        (
            "a rule set id nothing resolves",
            "UpdateRuleSet",
            json!({ "RuleSetId": "rs-nothing", "RuleSetName": "whatever" }),
            state::rule_set_not_found_message("rs-nothing"),
        ),
        (
            "a traffic policy id nothing resolves",
            "UpdateTrafficPolicy",
            json!({ "TrafficPolicyId": "tp-nothing", "DefaultAction": "ALLOW" }),
            state::traffic_policy_not_found_message("tp-nothing"),
        ),
        (
            "an ingress point id nothing resolves",
            "UpdateIngressPoint",
            json!({ "IngressPointId": "inp-nothing", "IngressPointName": "whatever" }),
            state::ingress_point_not_found_message("inp-nothing"),
        ),
        (
            "a relay id nothing resolves",
            "UpdateRelay",
            json!({ "RelayId": "r-nothing", "ServerPort": 2525 }),
            state::relay_not_found_message("r-nothing"),
        ),
    ];

    for (case, operation, body, expected_message) in missing {
        let (status, out) = harness.call(operation, body).await;
        assert_eq!(
            status,
            scaffolded::RESOURCE_NOT_FOUND_STATUS,
            "case {case:?}: expected {operation} to answer the status this service states a \
             missing resource at, got {status} {out:?}"
        );
        assert_eq!(
            error_code(&out),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled ResourceNotFoundException, got {out:?}"
        );
        assert_eq!(
            error_message(&out),
            expected_message,
            "case {case:?}: expected {expected_message:?}, got {out:?}"
        );
    }
}

/// RULE: `UpdateIngressPoint` applies every member the request names to the stored endpoint —
/// its name, the rule set and traffic policy it attaches, its TLS policy, the configuration it
/// authenticates senders with, and the status it is in — and leaves every member it omits alone.
#[tokio::test]
async fn update_ingress_point_applies_the_members_it_names_and_leaves_the_rest() {
    let harness = Harness::new();

    let first_rule_set = harness
        .created(
            "the attachments",
            "CreateRuleSet",
            "RuleSetId",
            json!({ "RuleSetName": "first-rules", "Rules": [] }),
        )
        .await;
    let second_rule_set = harness
        .created(
            "the attachments",
            "CreateRuleSet",
            "RuleSetId",
            json!({ "RuleSetName": "second-rules", "Rules": [] }),
        )
        .await;
    let first_policy = harness
        .created(
            "the attachments",
            "CreateTrafficPolicy",
            "TrafficPolicyId",
            json!({
                "TrafficPolicyName": "first-policy",
                "DefaultAction": "ALLOW",
                "PolicyStatements": [],
            }),
        )
        .await;
    let second_policy = harness
        .created(
            "the attachments",
            "CreateTrafficPolicy",
            "TrafficPolicyId",
            json!({
                "TrafficPolicyName": "second-policy",
                "DefaultAction": "DENY",
                "PolicyStatements": [],
            }),
        )
        .await;

    let create_endpoint = |name: &str| {
        json!({
            "IngressPointName": name,
            "Type": "OPEN",
            "RuleSetId": first_rule_set,
            "TrafficPolicyId": first_policy,
            "TlsPolicy": "OPTIONAL",
        })
    };

    // Rows: each member alone, every member at once, and none at all.
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "no member at all leaves the whole endpoint where it was",
            json!({}),
            json!({
                "IngressPointName": "baseline-endpoint",
                "RuleSetId": first_rule_set,
                "TrafficPolicyId": first_policy,
                "TlsPolicy": "OPTIONAL",
                "Status": state::INGRESS_POINT_STATUS_ACTIVE,
            }),
        ),
        (
            "only the name",
            json!({ "IngressPointName": "renamed-endpoint" }),
            json!({
                "IngressPointName": "renamed-endpoint",
                "RuleSetId": first_rule_set,
                "TrafficPolicyId": first_policy,
                "TlsPolicy": "OPTIONAL",
                "Status": state::INGRESS_POINT_STATUS_ACTIVE,
            }),
        ),
        (
            "only the rule set it attaches",
            json!({ "RuleSetId": second_rule_set }),
            json!({
                "IngressPointName": "baseline-endpoint",
                "RuleSetId": second_rule_set,
                "TrafficPolicyId": first_policy,
                "TlsPolicy": "OPTIONAL",
                "Status": state::INGRESS_POINT_STATUS_ACTIVE,
            }),
        ),
        (
            "only the traffic policy it attaches",
            json!({ "TrafficPolicyId": second_policy }),
            json!({
                "IngressPointName": "baseline-endpoint",
                "RuleSetId": first_rule_set,
                "TrafficPolicyId": second_policy,
                "TlsPolicy": "OPTIONAL",
                "Status": state::INGRESS_POINT_STATUS_ACTIVE,
            }),
        ),
        (
            "only the TLS policy",
            json!({ "TlsPolicy": "REQUIRED" }),
            json!({
                "IngressPointName": "baseline-endpoint",
                "RuleSetId": first_rule_set,
                "TrafficPolicyId": first_policy,
                "TlsPolicy": "REQUIRED",
                "Status": state::INGRESS_POINT_STATUS_ACTIVE,
            }),
        ),
        (
            "only the status, closed",
            json!({ "StatusToUpdate": "CLOSED" }),
            json!({
                "IngressPointName": "baseline-endpoint",
                "RuleSetId": first_rule_set,
                "TrafficPolicyId": first_policy,
                "TlsPolicy": "OPTIONAL",
                "Status": state::INGRESS_POINT_STATUS_CLOSED,
            }),
        ),
        (
            "every member at once",
            json!({
                "IngressPointName": "fully-updated-endpoint",
                "RuleSetId": second_rule_set,
                "TrafficPolicyId": second_policy,
                "TlsPolicy": "REQUIRED",
                "StatusToUpdate": "ACTIVE",
            }),
            json!({
                "IngressPointName": "fully-updated-endpoint",
                "RuleSetId": second_rule_set,
                "TrafficPolicyId": second_policy,
                "TlsPolicy": "REQUIRED",
                "Status": state::INGRESS_POINT_STATUS_ACTIVE,
            }),
        ),
    ];

    for (case, update, expected) in rows {
        let ingress_point_id = harness
            .created(
                case,
                "CreateIngressPoint",
                "IngressPointId",
                create_endpoint("baseline-endpoint"),
            )
            .await;
        // The provisioning span is not what this case is about, so its instant is placed rather
        // than waited for: every row reads the endpoint on the far side of it.
        harness.set_active_at(&ingress_point_id, 0);

        let mut body = update;
        body["IngressPointId"] = json!(ingress_point_id);
        harness.served(case, "UpdateIngressPoint", body).await;

        let after = harness
            .served(
                case,
                "GetIngressPoint",
                json!({ "IngressPointId": ingress_point_id }),
            )
            .await;
        assert_members(case, "GetIngressPoint", &after, &expected);
    }
}

/// RULE: an ingress endpoint that has been CLOSED publishes no address to deliver to, and
/// reopening it publishes it again — the one reading behind both halves of the answer.
#[tokio::test]
async fn a_closed_ingress_endpoint_publishes_no_address_until_it_is_reopened() {
    let harness = Harness::new();

    let rule_set_id = harness
        .created(
            "the attachments",
            "CreateRuleSet",
            "RuleSetId",
            json!({ "RuleSetName": "closing-rules", "Rules": [] }),
        )
        .await;
    let traffic_policy_id = harness
        .created(
            "the attachments",
            "CreateTrafficPolicy",
            "TrafficPolicyId",
            json!({
                "TrafficPolicyName": "closing-policy",
                "DefaultAction": "ALLOW",
                "PolicyStatements": [],
            }),
        )
        .await;
    let ingress_point_id = harness
        .created(
            "the endpoint",
            "CreateIngressPoint",
            "IngressPointId",
            json!({
                "IngressPointName": "closing-endpoint",
                "Type": "OPEN",
                "RuleSetId": rule_set_id,
                "TrafficPolicyId": traffic_policy_id,
            }),
        )
        .await;
    harness.set_active_at(&ingress_point_id, 0);

    let read = |case: &'static str| {
        let harness = &harness;
        let ingress_point_id = ingress_point_id.clone();
        async move {
            harness
                .served(
                    case,
                    "GetIngressPoint",
                    json!({ "IngressPointId": ingress_point_id }),
                )
                .await
        }
    };

    let active = read("an endpoint whose provisioning has fallen due").await;
    let published = member(&active, "ARecord").as_str().map(str::to_string);
    let published = published.unwrap_or_else(|| {
        panic!("an ACTIVE endpoint publishes the address a sender dials, got {active:?}")
    });

    harness
        .served(
            "closing the endpoint",
            "UpdateIngressPoint",
            json!({ "IngressPointId": ingress_point_id, "StatusToUpdate": "CLOSED" }),
        )
        .await;
    let closed = read("a closed endpoint").await;
    assert_eq!(
        member(&closed, "Status"),
        &json!(state::INGRESS_POINT_STATUS_CLOSED),
        "case \"a closed endpoint\": expected the CLOSED status, got {closed:?}"
    );
    assert_eq!(
        member(&closed, "ARecord"),
        &Value::Null,
        "case \"a closed endpoint\": a closed endpoint takes no mail, so it publishes no \
         address, got {closed:?}"
    );

    harness
        .served(
            "reopening the endpoint",
            "UpdateIngressPoint",
            json!({ "IngressPointId": ingress_point_id, "StatusToUpdate": "ACTIVE" }),
        )
        .await;
    let reopened = read("a reopened endpoint").await;
    assert_eq!(
        member(&reopened, "Status"),
        &json!(state::INGRESS_POINT_STATUS_ACTIVE),
        "case \"a reopened endpoint\": expected the ACTIVE status, got {reopened:?}"
    );
    assert_eq!(
        member(&reopened, "ARecord"),
        &json!(published),
        "case \"a reopened endpoint\": the endpoint publishes the address it had, got \
         {reopened:?}"
    );
}

/// RULE: an `IngressPointConfiguration` in the request ROTATES what the endpoint authenticates
/// senders with, so the version a read reports moves to the new generation and the generation it
/// replaced is reported as the previous one.
#[tokio::test]
async fn updating_an_ingress_endpoint_configuration_rotates_what_it_authenticates_with() {
    let harness = Harness::new();

    let rule_set_id = harness
        .created(
            "the attachments",
            "CreateRuleSet",
            "RuleSetId",
            json!({ "RuleSetName": "auth-rules", "Rules": [] }),
        )
        .await;
    let traffic_policy_id = harness
        .created(
            "the attachments",
            "CreateTrafficPolicy",
            "TrafficPolicyId",
            json!({
                "TrafficPolicyName": "auth-policy",
                "DefaultAction": "ALLOW",
                "PolicyStatements": [],
            }),
        )
        .await;

    let password_configuration = |out: &Value| -> Value {
        member(
            member(out, "IngressPointAuthConfiguration"),
            "IngressPointPasswordConfiguration",
        )
        .clone()
    };

    let ingress_point_id = harness
        .created(
            "a password-authenticated endpoint",
            "CreateIngressPoint",
            "IngressPointId",
            json!({
                "IngressPointName": "rotating-endpoint",
                "Type": "AUTH",
                "RuleSetId": rule_set_id,
                "TrafficPolicyId": traffic_policy_id,
                "IngressPointConfiguration": { "SmtpPassword": "Str0ng!Passw0rd-42" },
            }),
        )
        .await;
    harness.set_active_at(&ingress_point_id, 0);

    let created = harness
        .served(
            "a password-authenticated endpoint",
            "GetIngressPoint",
            json!({ "IngressPointId": ingress_point_id }),
        )
        .await;
    let first_version = member(&password_configuration(&created), "SmtpPasswordVersion")
        .as_str()
        .unwrap_or_else(|| {
            panic!("a password-authenticated endpoint reports a version, got {created:?}")
        })
        .to_string();
    assert_eq!(
        member(&password_configuration(&created), "PreviousSmtpPasswordVersion"),
        &Value::Null,
        "an endpoint nothing has rotated reports no previous version, got {created:?}"
    );

    harness
        .served(
            "rotating the password",
            "UpdateIngressPoint",
            json!({
                "IngressPointId": ingress_point_id,
                "IngressPointConfiguration": { "SmtpPassword": "An0ther-Passw0rd" },
            }),
        )
        .await;
    let rotated = harness
        .served(
            "rotating the password",
            "GetIngressPoint",
            json!({ "IngressPointId": ingress_point_id }),
        )
        .await;
    let rotated_configuration = password_configuration(&rotated);
    let second_version = member(&rotated_configuration, "SmtpPasswordVersion")
        .as_str()
        .unwrap_or_else(|| panic!("a rotated endpoint reports a version, got {rotated:?}"))
        .to_string();
    assert_ne!(
        second_version, first_version,
        "case \"rotating the password\": the version must move with the password generation, \
         got {second_version:?} twice"
    );
    assert_eq!(
        member(&rotated_configuration, "PreviousSmtpPasswordVersion"),
        &json!(first_version),
        "case \"rotating the password\": the replaced generation is the previous one, got \
         {rotated_configuration:?}"
    );
    assert!(
        member(&rotated_configuration, "PreviousSmtpPasswordExpiryTimestamp") != &Value::Null,
        "case \"rotating the password\": the replaced generation carries its expiry, got \
         {rotated_configuration:?}"
    );
    assert!(
        !rotated.to_string().contains("An0ther-Passw0rd"),
        "case \"rotating the password\": the submitted password is @sensitive and must not be \
         reported, got {rotated:?}"
    );

    // Rows: the other `IngressPointConfiguration` variants an update may move the endpoint to.
    // Each replaces what the endpoint authenticates with, so the password configuration of the
    // generation it replaced is no longer reported.
    let variants: Vec<(&str, Value, &str)> = vec![
        (
            "a secret holding the credentials",
            json!({ "SecretArn": SECRET_ARN }),
            "SecretArn",
        ),
        (
            "mutual TLS against a trust store",
            json!({
                "TlsAuthConfiguration": {
                    "TrustStore": {
                        "CAContent":
                            "-----BEGIN CERTIFICATE-----\nTEST-CA\n-----END CERTIFICATE-----\n",
                    },
                },
            }),
            "TlsAuthConfiguration",
        ),
    ];

    for (case, configuration, reported) in variants {
        harness
            .served(
                case,
                "UpdateIngressPoint",
                json!({
                    "IngressPointId": ingress_point_id,
                    "IngressPointConfiguration": configuration,
                }),
            )
            .await;
        let out = harness
            .served(
                case,
                "GetIngressPoint",
                json!({ "IngressPointId": ingress_point_id }),
            )
            .await;
        let auth = member(&out, "IngressPointAuthConfiguration");
        assert!(
            member(auth, reported) != &Value::Null,
            "case {case:?}: expected the endpoint to report {reported}, got {out:?}"
        );
        assert_eq!(
            member(auth, "IngressPointPasswordConfiguration"),
            &Value::Null,
            "case {case:?}: an endpoint holding no password of this service reports no password \
             configuration, got {out:?}"
        );
    }
}

/// RULE: an `UpdateIngressPoint` refused for what it names — a rule set or traffic policy this
/// service does not hold, or a TLS policy the endpoint may not be updated to — changes nothing.
#[tokio::test]
async fn a_refused_ingress_endpoint_update_leaves_the_endpoint_as_it_was() {
    let harness = Harness::new();

    let rule_set_id = harness
        .created(
            "the attachments",
            "CreateRuleSet",
            "RuleSetId",
            json!({ "RuleSetName": "refusal-rules", "Rules": [] }),
        )
        .await;
    let traffic_policy_id = harness
        .created(
            "the attachments",
            "CreateTrafficPolicy",
            "TrafficPolicyId",
            json!({
                "TrafficPolicyName": "refusal-policy",
                "DefaultAction": "ALLOW",
                "PolicyStatements": [],
            }),
        )
        .await;
    // An AUTH endpoint on the default (public) network: the one this service refuses to answer
    // authenticated senders on under an optional TLS policy, so the policy it carries is fixed.
    let ingress_point_id = harness
        .created(
            "a public authenticated endpoint",
            "CreateIngressPoint",
            "IngressPointId",
            json!({
                "IngressPointName": "refusal-endpoint",
                "Type": "AUTH",
                "RuleSetId": rule_set_id,
                "TrafficPolicyId": traffic_policy_id,
                "IngressPointConfiguration": { "SmtpPassword": "Str0ng!Passw0rd-42" },
            }),
        )
        .await;
    harness.set_active_at(&ingress_point_id, 0);

    let stored = json!({
        "IngressPointName": "refusal-endpoint",
        "RuleSetId": rule_set_id,
        "TrafficPolicyId": traffic_policy_id,
        "TlsPolicy": state::TLS_POLICY_REQUIRED,
        "Status": state::INGRESS_POINT_STATUS_ACTIVE,
    });

    // Rows: each reason one update is refused, with the sentence this service states it in.
    let refusals: Vec<(&str, Value, String)> = vec![
        (
            "a rule set this service does not hold",
            json!({ "IngressPointId": ingress_point_id, "RuleSetId": "rs-nothing" }),
            state::ATTACHED_RULE_SET_NOT_FOUND_MESSAGE.to_string(),
        ),
        (
            "a traffic policy this service does not hold",
            json!({ "IngressPointId": ingress_point_id, "TrafficPolicyId": "tp-nothing" }),
            state::traffic_policy_not_found_message("tp-nothing"),
        ),
        (
            "an optional TLS policy on a public authenticated endpoint",
            json!({ "IngressPointId": ingress_point_id, "TlsPolicy": "OPTIONAL" }),
            state::PUBLIC_AUTH_INGRESS_POINT_TLS_POLICY.to_string(),
        ),
        (
            "a TLS policy outside the two an update may ask for",
            json!({ "IngressPointId": ingress_point_id, "TlsPolicy": "FIPS" }),
            state::UPDATABLE_TLS_POLICY_VALUES.to_string(),
        ),
    ];

    for (case, body, expected_message) in refusals {
        let (status, out) = harness.call("UpdateIngressPoint", body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected UpdateIngressPoint to refuse with 400, got {status} {out:?}"
        );
        assert_eq!(
            error_code(&out),
            "ValidationException",
            "case {case:?}: expected the modelled ValidationException, got {out:?}"
        );
        assert_eq!(
            error_message(&out),
            expected_message,
            "case {case:?}: expected {expected_message:?}, got {out:?}"
        );

        let after = harness
            .served(
                case,
                "GetIngressPoint",
                json!({ "IngressPointId": ingress_point_id }),
            )
            .await;
        assert_members(case, "GetIngressPoint", &after, &stored);
    }
}

/// RULE: `UpdateRelay` applies every member the request names to the stored relay and leaves
/// every member it omits alone; a rename onto a name another relay holds is refused, and the
/// relay keeps the name it had.
#[tokio::test]
async fn update_relay_applies_the_members_it_names_and_leaves_the_rest() {
    let harness = Harness::new();

    let create_relay = |name: &str| {
        json!({
            "RelayName": name,
            "ServerName": "smtp.example.com",
            "ServerPort": 587,
            "Authentication": { "NoAuthentication": {} },
        })
    };

    // Rows: each member alone, every member at once, and none at all.
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "no member at all leaves the whole relay where it was",
            json!({}),
            json!({
                "RelayName": "baseline-relay",
                "ServerName": "smtp.example.com",
                "ServerPort": 587,
            }),
        ),
        (
            "only the name",
            json!({ "RelayName": "renamed-relay" }),
            json!({
                "RelayName": "renamed-relay",
                "ServerName": "smtp.example.com",
                "ServerPort": 587,
            }),
        ),
        (
            "only the destination server",
            json!({ "ServerName": "relay.example.net" }),
            json!({
                "RelayName": "baseline-relay",
                "ServerName": "relay.example.net",
                "ServerPort": 587,
            }),
        ),
        (
            "only the destination port, at the top of RelayServerPort's 1..65535",
            json!({ "ServerPort": 65_535 }),
            json!({
                "RelayName": "baseline-relay",
                "ServerName": "smtp.example.com",
                "ServerPort": 65_535,
            }),
        ),
        (
            "every member at once",
            json!({
                "RelayName": "fully-updated-relay",
                "ServerName": "mx.example.org",
                "ServerPort": 2525,
                "Authentication": { "SecretArn": SECRET_ARN },
            }),
            json!({
                "RelayName": "fully-updated-relay",
                "ServerName": "mx.example.org",
                "ServerPort": 2525,
            }),
        ),
    ];

    for (case, update, expected) in rows {
        let harness = Harness::new();
        let relay_id = harness
            .created(case, "CreateRelay", "RelayId", create_relay("baseline-relay"))
            .await;

        let mut body = update;
        body["RelayId"] = json!(relay_id);
        harness.served(case, "UpdateRelay", body).await;

        let after = harness
            .served(case, "GetRelay", json!({ "RelayId": relay_id }))
            .await;
        assert_members(case, "GetRelay", &after, &expected);
    }

    // "The unique name of the relay resource": a rename onto a name another live relay holds is
    // the conflict the modelled `ConflictException` refuses, and nothing is written for it.
    let taken = harness
        .created(
            "the relay holding the name",
            "CreateRelay",
            "RelayId",
            create_relay("taken-relay-name"),
        )
        .await;
    let renaming = harness
        .created(
            "the relay asking for it",
            "CreateRelay",
            "RelayId",
            create_relay("renaming-relay"),
        )
        .await;

    let (status, out) = harness
        .call(
            "UpdateRelay",
            json!({ "RelayId": renaming, "RelayName": "taken-relay-name" }),
        )
        .await;
    assert_eq!(
        status, 409,
        "a rename onto a name another relay holds must be refused with 409, got {status} {out:?}"
    );
    assert_eq!(
        error_code(&out),
        "ConflictException",
        "expected the modelled ConflictException, got {out:?}"
    );
    assert_eq!(
        error_message(&out),
        format!("Relay name taken-relay-name is already used by relay {taken}."),
        "expected the refusal to name the relay already using it, got {out:?}"
    );

    let after = harness
        .served("the relay asking for it", "GetRelay", json!({ "RelayId": renaming }))
        .await;
    assert_eq!(
        member(&after, "RelayName"),
        &json!("renaming-relay"),
        "a refused rename leaves the relay with the name it had, got {after:?}"
    );
}
