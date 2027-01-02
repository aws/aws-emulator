// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal the V2 resources that live inside a hub V2 subscription answer, and in
//! which ORDER they answer them.
//!
//! Two rules are under test, both driven over the real restJson1 wire path:
//!
//! * **a handle the request addresses a resource by is read before anything this service's
//!   state says**: a value that is not of the form this service hands a client back for a V2
//!   automation rule — the rule's own ARN, or the `RuleId` inside it — names no rule of any
//!   account, so it is refused with the operation's modelled `ValidationException` (HTTP 400)
//!   naming the input member it arrived in, identically whether or not the account holds a
//!   subscription;
//! * **an account that holds no V2 subscription for the resource to live in is refused for
//!   the state of the service resource**: the modelled `ConflictException` (HTTP 409),
//!   `Security Hub V2 is not enabled for <account id>`. The modelled
//!   `ResourceNotFoundException` (HTTP 404) is reserved for a WELL-FORMED handle that names
//!   no such resource of a subscription that does exist.
//!
//! The rows differ along what the rules generalise over: the form of the refused handle (a
//! bare word, a number, an ARN of another vendor, an ARN of this service naming another
//! resource type, a truncated ARN, an ARN with no id, an id whose grouping is not the one
//! this service mints), the operation addressed (the read and the delete of a rule, and the
//! create, read and delete of an aggregator), the form of an accepted handle (the ARN and the
//! id), the Region signed for, and whether the account holds a subscription at all.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_securityhub_securityhubapiservice::state::{
    hub_v2_not_enabled_message, invalid_format_message, AUTOMATION_RULE_V2_IDENTIFIER_MEMBER,
};

/// The Region the test signs for; the handler reads it out of the SigV4 credential scope,
/// exactly as a signed SDK request carries it.
const REGION: &str = "us-east-1";

/// A second Region, so a case can show the subscription is per account AND Region.
const OTHER_REGION: &str = "eu-west-2";

/// The `AutomationRulesActionTypeV2` value a finding-field action carries
/// (`smithy_query(query="shape", shape="AutomationRulesActionTypeV2")`).
const FINDING_FIELDS_UPDATE: &str = "FINDING_FIELDS_UPDATE";

/// One emulator with the Security Hub service mounted, driven over HTTP.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_securityhub_securityhubapiservice::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// One emulator with the V2 service enabled in `REGION`.
    async fn subscribed() -> Self {
        let harness = Self::new();
        let (status, body) = harness.enable_v2_in(REGION).await;
        assert_eq!(
            status, 200,
            "case the fixture: EnableSecurityHubV2 must succeed, got {status} with {body}"
        );
        harness
    }

    /// Dispatch one request and return `(status, parsed body)`. An empty body parses as
    /// `Value::Null`, which is what an operation with no output members returns.
    async fn call_in(
        &self,
        region: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let serialized = body.map(|b| serde_json::to_vec(&b).expect("serializable request body"));
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261116/{region}/securityhub/aws4_request, \
                     SignedHeaders=host, Signature=0000"
                ),
            )
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(serialized.unwrap_or_default()))
            .expect("valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let parsed = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    async fn enable_v2_in(&self, region: &str) -> (u16, Value) {
        self.call_in(region, "POST", "/hubv2", Some(json!({}))).await
    }

    async fn create_rule_in(&self, region: &str, body: Value) -> (u16, Value) {
        self.call_in(region, "POST", "/automationrulesv2/create", Some(body))
            .await
    }

    async fn get_rule_in(&self, region: &str, identifier: &str) -> (u16, Value) {
        self.call_in(
            region,
            "GET",
            &format!("/automationrulesv2/{}", path_escape(identifier)),
            None,
        )
        .await
    }

    async fn delete_rule_in(&self, region: &str, identifier: &str) -> (u16, Value) {
        self.call_in(
            region,
            "DELETE",
            &format!("/automationrulesv2/{}", path_escape(identifier)),
            None,
        )
        .await
    }

    async fn create_aggregator_in(&self, region: &str) -> (u16, Value) {
        self.call_in(
            region,
            "POST",
            "/aggregatorv2/create",
            Some(json!({"RegionLinkingMode": "ALL_REGIONS"})),
        )
        .await
    }

    async fn get_aggregator_in(&self, region: &str, arn: &str) -> (u16, Value) {
        self.call_in(
            region,
            "GET",
            &format!("/aggregatorv2/get/{}", arn.replace('%', "%25")),
            None,
        )
        .await
    }

    async fn delete_aggregator_in(&self, region: &str, arn: &str) -> (u16, Value) {
        self.call_in(
            region,
            "DELETE",
            &format!("/aggregatorv2/delete/{}", arn.replace('%', "%25")),
            None,
        )
        .await
    }
}

/// Escape an identifier for the single, non-greedy `{Identifier}` path segment: only `/`
/// (and a literal `%`) would otherwise end the segment, and the server percent-decodes the
/// label back to the identifier.
fn path_escape(identifier: &str) -> String {
    identifier.replace('%', "%25").replace('/', "%2F")
}

/// The error code an error body carries, in the envelope this service renders.
fn error_code(body: &Value) -> String {
    body["Code"]
        .as_str()
        .or_else(|| body["Type"].as_str())
        .or_else(|| body["__type"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// The message an error body carries.
fn error_message(body: &Value) -> String {
    body["Message"]
        .as_str()
        .or_else(|| body["message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// A `CreateAutomationRuleV2` body with the members the model marks required.
fn rule_body(name: &str) -> Value {
    let mut body = Map::new();
    // The idempotency token this operation requires beside the members the model marks
    // required (`src/service/validation.rs`), one per rule.
    body.insert("ClientToken".to_string(), json!(format!("token-{name}")));
    body.insert("RuleName".to_string(), json!(name));
    body.insert(
        "Description".to_string(),
        json!(format!("{name} description")),
    );
    body.insert("RuleOrder".to_string(), json!(7.0));
    body.insert(
        "Criteria".to_string(),
        json!({"OcsfFindingCriteria": {"CompositeOperator": "AND", "CompositeFilters": [
            {"Operator": "AND", "StringFilters": [
                {"FieldName": "finding_info.title",
                 "Filter": {"Value": name, "Comparison": "EQUALS"}}]}]}}),
    );
    body.insert(
        "Actions".to_string(),
        json!([{"Type": FINDING_FIELDS_UPDATE,
                "FindingFieldsUpdate": {"SeverityId": 1, "Comment": format!("set by {name}")}}]),
    );
    Value::Object(body)
}

/// An ARN of a V2 automation rule of the signed Region and the emulator's account, carrying
/// `rule_id` as its id.
fn rule_arn(rule_id: &str) -> String {
    format!(
        "arn:aws:securityhub:{REGION}:{}:automation-rulev2/{rule_id}",
        ::engine::emulator_account_id()
    )
}

/// Handles that are NOT of the form this service hands a client back for a V2 automation
/// rule, each with what is wrong with it.
///
/// The accepted forms come from the member's own documentation — `Identifier` is "The ARN of
/// the V2 automation rule" (`smithy_query(query="operation",
/// operation="GetAutomationRuleV2")`) — and from the id inside that ARN, which the create
/// answers as `RuleId`; every row below is one way of being neither.
fn malformed_identifiers() -> Vec<(&'static str, String)> {
    vec![
        ("a bare word", "not-an-identifier".to_string()),
        ("a number", "12345".to_string()),
        ("an ARN of another vendor", "arn:aws:s3:::bucket".to_string()),
        (
            "an ARN of this service naming another resource type",
            format!(
                "arn:aws:securityhub:{REGION}:{}:hubv2/default",
                ::engine::emulator_account_id()
            ),
        ),
        (
            "an ARN that stops before its resource",
            format!(
                "arn:aws:securityhub:{REGION}:{}",
                ::engine::emulator_account_id()
            ),
        ),
        ("an ARN with no id at all", rule_arn("")),
        (
            "an id in no grouping this service mints",
            "6f1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d".to_string(),
        ),
        (
            "an id one group short",
            "6f1b2c3d-4e5f-6a7b-0e1f2a3b4c5d".to_string(),
        ),
        (
            "an id whose digits are not hex",
            "zzzzzzzz-4e5f-6a7b-8c9d-0e1f2a3b4c5d".to_string(),
        ),
    ]
}

/// A handle that IS of the form this service hands back, naming no rule any account holds:
/// the ARN form and the id form of the same handle.
fn well_formed_identifiers() -> Vec<(&'static str, String)> {
    let rule_id = "6f1b2c3d-4e5f-6a7b-8c9d-0e1f2a3b4c5d".to_string();
    vec![
        ("the ARN form", rule_arn(&rule_id)),
        ("the id form", rule_id),
    ]
}

/// RULE: a handle that is not of the form this service hands a client back is refused with
/// the operation's modelled `ValidationException` (400) naming the input member it arrived
/// in — BEFORE the account's subscription or the hub's rules are read, so the same refusal
/// is answered whether or not the account holds a subscription.
#[tokio::test]
async fn a_malformed_identifier_is_refused_on_the_input() {
    let expected = invalid_format_message(AUTOMATION_RULE_V2_IDENTIFIER_MEMBER);
    for subscribed in [false, true] {
        let harness = if subscribed {
            Harness::subscribed().await
        } else {
            Harness::new()
        };
        for (case, identifier) in malformed_identifiers() {
            for operation in ["GetAutomationRuleV2", "DeleteAutomationRuleV2"] {
                let (status, body) = if operation == "GetAutomationRuleV2" {
                    harness.get_rule_in(REGION, &identifier).await
                } else {
                    harness.delete_rule_in(REGION, &identifier).await
                };
                assert_eq!(
                    status, 400,
                    "case {case} ({identifier:?}) on {operation}, subscribed={subscribed}: \
                     expected 400, got {status} with {body}"
                );
                assert_eq!(
                    error_code(&body),
                    "ValidationException",
                    "case {case} ({identifier:?}) on {operation}, subscribed={subscribed}: \
                     expected ValidationException, got {body}"
                );
                assert_eq!(
                    error_message(&body),
                    expected,
                    "case {case} ({identifier:?}) on {operation}, subscribed={subscribed}: \
                     expected {expected:?}, got {body}"
                );
            }
        }
    }
}

/// RULE: a resource that lives inside the subscription is refused for the STATE OF THE
/// SERVICE RESOURCE when the account holds none in the Region signed for — the modelled
/// `ConflictException` (409), naming the account the call is signed for — rather than for a
/// resource the request never said was missing.
#[tokio::test]
async fn an_account_with_no_subscription_reads_the_conflict() {
    let expected = hub_v2_not_enabled_message(::engine::emulator_account_id());
    // Subscribed in ONE Region: the other Region's calls still have no subscription for
    // their resource to live in, so the refusal is per account AND Region.
    let harness = Harness::subscribed().await;
    let handle = well_formed_identifiers();
    let aggregator_arn = format!(
        "arn:aws:securityhub:{OTHER_REGION}:{}:aggregatorv2/6f1b2c3d-4e5f-6a7b-8c9d-0e1f2a3b4c5d",
        ::engine::emulator_account_id()
    );
    let mut cases: Vec<(String, (u16, Value))> = Vec::new();
    for (case, identifier) in &handle {
        cases.push((
            format!("GetAutomationRuleV2 by {case}"),
            harness.get_rule_in(OTHER_REGION, identifier).await,
        ));
        cases.push((
            format!("DeleteAutomationRuleV2 by {case}"),
            harness.delete_rule_in(OTHER_REGION, identifier).await,
        ));
    }
    cases.push((
        "CreateAggregatorV2".to_string(),
        harness.create_aggregator_in(OTHER_REGION).await,
    ));
    cases.push((
        "GetAggregatorV2".to_string(),
        harness.get_aggregator_in(OTHER_REGION, &aggregator_arn).await,
    ));
    cases.push((
        "DeleteAggregatorV2".to_string(),
        harness
            .delete_aggregator_in(OTHER_REGION, &aggregator_arn)
            .await,
    ));
    for (case, (status, body)) in cases {
        assert_eq!(
            status, 409,
            "case {case}: expected 409 without a subscription, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ConflictException",
            "case {case}: expected ConflictException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case}: expected {expected:?}, got {body}"
        );
    }
}

/// RULE: the not-found is reserved for a WELL-FORMED handle naming no rule of a subscription
/// that does exist, and a handle the create answered is accepted in both its forms — so the
/// three refusals are ordered input, subscription, resource.
#[tokio::test]
async fn a_well_formed_handle_of_a_subscribed_account_reads_the_not_found() {
    let harness = Harness::subscribed().await;
    for (case, identifier) in well_formed_identifiers() {
        for operation in ["GetAutomationRuleV2", "DeleteAutomationRuleV2"] {
            let (status, body) = if operation == "GetAutomationRuleV2" {
                harness.get_rule_in(REGION, &identifier).await
            } else {
                harness.delete_rule_in(REGION, &identifier).await
            };
            assert_eq!(
                status, 404,
                "case {case} on {operation}: expected 404 inside a subscription, got {status} \
                 with {body}"
            );
            assert_eq!(
                error_code(&body),
                "ResourceNotFoundException",
                "case {case} on {operation}: expected ResourceNotFoundException, got {body}"
            );
        }
    }

    // The handles the create answers are accepted by the same input check: the rule reads
    // back by its ARN and by its id, and is gone from both after the delete.
    let (status, created) = harness.create_rule_in(REGION, rule_body("ordered-rule")).await;
    assert_eq!(
        status, 200,
        "case the create: expected 200, got {status} with {created}"
    );
    let arn = created["RuleArn"].as_str().unwrap_or_default().to_string();
    let id = created["RuleId"].as_str().unwrap_or_default().to_string();
    for (case, handle) in [("the ARN", arn.as_str()), ("the id", id.as_str())] {
        let (status, read) = harness.get_rule_in(REGION, handle).await;
        assert_eq!(
            (status, read["RuleName"].as_str()),
            (200, Some("ordered-rule")),
            "case {case}: expected the stored rule, got {status} with {read}"
        );
    }
    let (status, body) = harness.delete_rule_in(REGION, &id).await;
    assert_eq!(
        status, 200,
        "case the delete: expected 200, got {status} with {body}"
    );
    for (case, handle) in [("the ARN", arn.as_str()), ("the id", id.as_str())] {
        let (status, read) = harness.get_rule_in(REGION, handle).await;
        assert_eq!(
            status, 404,
            "case {case} after the delete: expected 404, got {status} with {read}"
        );
    }
}
