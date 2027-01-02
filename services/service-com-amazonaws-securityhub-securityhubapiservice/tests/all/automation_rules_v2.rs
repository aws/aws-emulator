// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the Security Hub **V2** resources a client creates inside
//! its hub V2 subscription: the automation rule (`CreateAutomationRuleV2` →
//! `GetAutomationRuleV2` / `ListAutomationRulesV2` → `DeleteAutomationRuleV2`) and the
//! cross-Region aggregator (`CreateAggregatorV2` → `GetAggregatorV2` →
//! `DeleteAggregatorV2`).
//!
//! The rule under test: **a V2 resource a create stores is read back through that
//! resource's own read exactly as the request stated it** — the rule's name, description,
//! priority, status, criteria and actions, and the aggregator's aggregation Region,
//! linking mode and linked Regions — **and the modelled constraints of the create are
//! refused at the boundary rather than stored**, `RuleOrder`'s `@range(min: 1.0, max:
//! 1000.0)` among them.
//!
//! Every case drives the real restJson1 wire path through `MultiServiceRouter` — the
//! `@httpLabel`-bound identifiers, the JSON bodies and the per-Region SigV4 credential
//! scope — so a route, a status code or a serialized member that is wrong on the wire
//! fails here.
//!
//! The rows differ along what the rule generalises over: the priority a rule carries
//! (each published bound of `RuleOrder`, one inside it and one past each end), the status
//! it is created with (named and defaulted), which handle a read addresses it by (the ARN
//! and the id), how many rules one subscription holds, the Region deployed in, and the
//! linking mode an aggregator states (each published mode, with and without a linked
//! Region list).

use std::sync::Arc;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region the test signs for; the handler reads it out of the SigV4 credential scope,
/// exactly as a signed SDK request carries it.
const REGION: &str = "us-east-1";

/// A second Region, so a case can show a V2 rule belongs to one account AND Region.
const OTHER_REGION: &str = "eu-west-2";

/// The account every emulated caller presents.
const ACCOUNT_ID: &str = "000000000000";

/// The published bounds of `RuleOrder`. Source: the member's own target in this service's
/// model — `RuleOrderValueV2` carries `@range(min: 1.0, max: 1000.0)`
/// (`smithy_query(query="operation", operation="CreateAutomationRuleV2")`).
const MIN_RULE_ORDER: f64 = 1.0;
const MAX_RULE_ORDER: f64 = 1000.0;

/// The two `RuleStatusV2` values (`smithy_query(query="shape", shape="RuleStatusV2")`).
const STATUS_ENABLED: &str = "ENABLED";
const STATUS_DISABLED: &str = "DISABLED";

/// The `AutomationRulesActionTypeV2` value a finding-field action carries
/// (`smithy_query(query="shape", shape="AutomationRulesActionTypeV2")`).
const FINDING_FIELDS_UPDATE: &str = "FINDING_FIELDS_UPDATE";

/// The `RegionLinkingMode` values this service publishes, in the order
/// `smithy_query(query="doc", shape="CreateFindingAggregatorRequest",
/// member="RegionLinkingMode")` lists them — the same set the V2 aggregator's own
/// `RegionLinkingMode` is held to, that member being modelled `NonEmptyString`.
const REGION_LINKING_MODES: &[&str] = &[
    "ALL_REGIONS",
    "ALL_REGIONS_EXCEPT_SPECIFIED",
    "SPECIFIED_REGIONS",
    "NO_REGIONS",
];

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

    async fn list_rules_in(&self, region: &str) -> (u16, Value) {
        self.call_in(region, "GET", "/automationrulesv2/list", None)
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

    async fn create_aggregator_in(&self, region: &str, body: Value) -> (u16, Value) {
        self.call_in(region, "POST", "/aggregatorv2/create", Some(body))
            .await
    }

    async fn get_aggregator_in(&self, region: &str, arn: &str) -> (u16, Value) {
        self.call_in(
            region,
            "GET",
            &format!("/aggregatorv2/get/{}", greedy_path(arn)),
            None,
        )
        .await
    }

    async fn delete_aggregator_in(&self, region: &str, arn: &str) -> (u16, Value) {
        self.call_in(
            region,
            "DELETE",
            &format!("/aggregatorv2/delete/{}", greedy_path(arn)),
            None,
        )
        .await
    }

    async fn disable_v2_in(&self, region: &str) -> (u16, Value) {
        self.call_in(region, "DELETE", "/hubv2", None).await
    }

    /// One emulator with the V2 service enabled in `REGION`.
    async fn subscribed() -> Self {
        let harness = Self::new();
        let (status, body) = harness.enable_v2_in(REGION).await;
        assert_eq!(
            status, 200,
            "EnableSecurityHubV2 must succeed, got {status} with {body}"
        );
        harness
    }
}

/// Escape an identifier for the single, non-greedy `{Identifier}` path segment: only `/`
/// (and a literal `%`) would otherwise end the segment, and the server percent-decodes the
/// label back to the identifier.
fn path_escape(identifier: &str) -> String {
    identifier.replace('%', "%25").replace('/', "%2F")
}

/// An ARN for a GREEDY `{AggregatorV2Arn+}` label, which spans `/` itself: only a literal
/// `%` has to be escaped.
fn greedy_path(arn: &str) -> String {
    arn.replace('%', "%25")
}

/// A `CreateAutomationRuleV2` body with the members the model marks required and the
/// idempotency token this operation requires beside them, plus the optional status when
/// `status` names one.
fn rule_body(name: &str, order: f64, status: Option<&str>) -> Value {
    let mut body = Map::new();
    // One token per rule: the create is refused for an absent `ClientToken`
    // (`src/service/validation.rs`), and two creates in one case are two requests.
    body.insert("ClientToken".to_string(), json!(format!("token-{name}")));
    body.insert("RuleName".to_string(), json!(name));
    body.insert(
        "Description".to_string(),
        json!(format!("{name} description")),
    );
    body.insert("RuleOrder".to_string(), json!(order));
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
    if let Some(status) = status {
        body.insert("RuleStatus".to_string(), json!(status));
    }
    Value::Object(body)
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

/// One row of the rule table: the priority and status a rule is created with, and whether
/// the create is admitted at all.
struct RuleRow {
    case: &'static str,
    name: &'static str,
    order: f64,
    status: Option<&'static str>,
    /// The status the stored rule reports, or `None` for a create the model refuses.
    expected_status: Option<&'static str>,
}

/// The rows: each published bound of `RuleOrder`, a value inside it, a value past each
/// end, and both spellings of the rule's status.
fn rule_rows() -> Vec<RuleRow> {
    vec![
        RuleRow {
            case: "the smallest priority the model admits, status defaulted",
            name: "floor-rule",
            order: MIN_RULE_ORDER,
            status: None,
            expected_status: Some(STATUS_ENABLED),
        },
        RuleRow {
            case: "a priority inside the range, created disabled",
            name: "middle-rule",
            order: 5.0,
            status: Some(STATUS_DISABLED),
            expected_status: Some(STATUS_DISABLED),
        },
        RuleRow {
            case: "the largest priority the model admits, created enabled",
            name: "ceiling-rule",
            order: MAX_RULE_ORDER,
            status: Some(STATUS_ENABLED),
            expected_status: Some(STATUS_ENABLED),
        },
        RuleRow {
            case: "one past the floor of the range",
            name: "below-floor-rule",
            order: MIN_RULE_ORDER - 1.0,
            status: None,
            expected_status: None,
        },
        RuleRow {
            case: "one past the ceiling of the range",
            name: "above-ceiling-rule",
            order: MAX_RULE_ORDER + 1.0,
            status: None,
            expected_status: None,
        },
    ]
}

/// A V2 automation rule a create stored reads back through `GetAutomationRuleV2` with
/// everything the request stated, and a priority outside the modelled range is refused
/// with nothing stored.
#[tokio::test]
async fn a_v2_automation_rule_reads_back_as_it_was_created() {
    for row in rule_rows() {
        let harness = Harness::subscribed().await;
        let (status, created) = harness
            .create_rule_in(REGION, rule_body(row.name, row.order, row.status))
            .await;
        let Some(expected_status) = row.expected_status else {
            assert_eq!(
                status, 400,
                "case {}: expected the create of a priority outside the modelled range to be \
                 refused with 400, got {status} with {created}",
                row.case
            );
            let (list_status, listed) = harness.list_rules_in(REGION).await;
            assert_eq!(
                list_status, 200,
                "case {}: expected the listing to succeed, got {list_status} with {listed}",
                row.case
            );
            assert_eq!(
                listed["Rules"].as_array().map(Vec::len).unwrap_or_default(),
                0,
                "case {}: expected a refused create to store no rule, got {listed}",
                row.case
            );
            continue;
        };
        assert_eq!(
            status, 200,
            "case {}: expected the create to succeed, got {status} with {created}",
            row.case
        );
        let rule_arn = created["RuleArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {}: expected a RuleArn, got {created}", row.case))
            .to_string();
        let rule_id = created["RuleId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {}: expected a RuleId, got {created}", row.case))
            .to_string();
        assert_eq!(
            rule_arn,
            format!("arn:aws:securityhub:{REGION}:{ACCOUNT_ID}:automation-rulev2/{rule_id}"),
            "case {}: expected the ARN to carry the reported id, got {rule_arn}",
            row.case
        );

        // Both handles this service hands back address the same rule.
        for identifier in [rule_arn.as_str(), rule_id.as_str()] {
            let (read_status, read) = harness.get_rule_in(REGION, identifier).await;
            assert_eq!(
                read_status, 200,
                "case {}: expected a read by {identifier} to succeed, got {read_status} with \
                 {read}",
                row.case
            );
            assert_eq!(
                read["RuleName"].as_str(),
                Some(row.name),
                "case {}: expected the declared RuleName, got {read}",
                row.case
            );
            assert_eq!(
                read["Description"].as_str(),
                Some(format!("{} description", row.name).as_str()),
                "case {}: expected the declared Description, got {read}",
                row.case
            );
            assert_eq!(
                read["RuleOrder"].as_f64(),
                Some(row.order),
                "case {}: expected the declared RuleOrder, got {read}",
                row.case
            );
            assert_eq!(
                read["RuleStatus"].as_str(),
                Some(expected_status),
                "case {}: expected RuleStatus {expected_status}, got {read}",
                row.case
            );
            assert_eq!(
                read["Actions"][0]["Type"].as_str(),
                Some(FINDING_FIELDS_UPDATE),
                "case {}: expected the declared action type, got {read}",
                row.case
            );
            assert_eq!(
                read["Actions"][0]["FindingFieldsUpdate"]["Comment"].as_str(),
                Some(format!("set by {}", row.name).as_str()),
                "case {}: expected the declared action configuration, got {read}",
                row.case
            );
            assert_eq!(
                read["Criteria"]["OcsfFindingCriteria"]["CompositeOperator"].as_str(),
                Some("AND"),
                "case {}: expected the declared criteria, got {read}",
                row.case
            );
            assert!(
                read["CreatedAt"].is_string() && read["UpdatedAt"].is_string(),
                "case {}: expected both instants of the rule's clock, got {read}",
                row.case
            );
        }

        // ...and the rule is gone once it is deleted, by either handle.
        let (deleted, body) = harness.delete_rule_in(REGION, &rule_arn).await;
        assert_eq!(
            deleted, 200,
            "case {}: expected the delete to succeed, got {deleted} with {body}",
            row.case
        );
        let (read_status, read) = harness.get_rule_in(REGION, &rule_arn).await;
        assert_eq!(
            read_status, 404,
            "case {}: expected a read of the deleted rule to answer 404, got {read_status} with \
             {read}",
            row.case
        );
    }
}

/// A listing reports every rule of the subscription it was created in, oldest first, and
/// no rule of another Region.
#[tokio::test]
async fn a_listing_reports_the_rules_of_its_own_subscription() {
    let harness = Harness::subscribed().await;
    let (status, body) = harness.enable_v2_in(OTHER_REGION).await;
    assert_eq!(
        status, 200,
        "enabling the second Region must succeed, got {status} with {body}"
    );

    let mut created: Vec<String> = Vec::new();
    for (index, name) in ["first-rule", "second-rule", "third-rule"].iter().enumerate() {
        let order = (index + 1) as f64;
        let (status, body) = harness
            .create_rule_in(REGION, rule_body(name, order, None))
            .await;
        assert_eq!(
            status, 200,
            "case {name}: expected the create to succeed, got {status} with {body}"
        );
        created.push(
            body["RuleArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {name}: expected a RuleArn, got {body}"))
                .to_string(),
        );
    }
    let (status, other) = harness
        .create_rule_in(OTHER_REGION, rule_body("other-region-rule", 7.0, None))
        .await;
    assert_eq!(
        status, 200,
        "the second Region's create must succeed, got {status} with {other}"
    );

    let (status, listed) = harness.list_rules_in(REGION).await;
    assert_eq!(
        status, 200,
        "the listing must succeed, got {status} with {listed}"
    );
    let reported: Vec<&str> = listed["Rules"]
        .as_array()
        .map(|rules| {
            rules
                .iter()
                .map(|rule| rule["RuleArn"].as_str().unwrap_or_default())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        reported,
        created.iter().map(String::as_str).collect::<Vec<&str>>(),
        "expected the listing to report this Region's rules oldest first, got {listed}"
    );
    assert_eq!(
        listed["Rules"][0]["Actions"][0]["Type"].as_str(),
        Some(FINDING_FIELDS_UPDATE),
        "expected the listing to report each rule's action types, got {listed}"
    );

    // The other Region's listing reports its own single rule and nothing of this one's.
    let (status, listed) = harness.list_rules_in(OTHER_REGION).await;
    assert_eq!(
        status, 200,
        "the second Region's listing must succeed, got {status} with {listed}"
    );
    assert_eq!(
        listed["Rules"].as_array().map(Vec::len).unwrap_or_default(),
        1,
        "expected the second Region to report only its own rule, got {listed}"
    );
}

/// The cross-Region aggregator a create stored reads back through `GetAggregatorV2` with
/// the aggregation Region, linking mode and linked Regions the request stated — for every
/// mode this service publishes — and a second create is refused while the first stands.
#[tokio::test]
async fn a_v2_aggregator_reads_back_as_it_was_created() {
    for mode in REGION_LINKING_MODES {
        for linked in [Vec::new(), vec!["eu-west-2", "ap-south-1"]] {
            let case = format!("{mode} with {} linked Regions", linked.len());
            let harness = Harness::subscribed().await;
            let mut body = Map::new();
            body.insert("RegionLinkingMode".to_string(), json!(mode));
            if !linked.is_empty() {
                body.insert("LinkedRegions".to_string(), json!(linked));
            }
            let (status, created) = harness
                .create_aggregator_in(REGION, Value::Object(body))
                .await;
            assert_eq!(
                status, 200,
                "case {case}: expected the create to succeed, got {status} with {created}"
            );
            let arn = created["AggregatorV2Arn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: expected an AggregatorV2Arn, got {created}"))
                .to_string();
            assert!(
                arn.starts_with(&format!(
                    "arn:aws:securityhub:{REGION}:{ACCOUNT_ID}:aggregatorv2/"
                )),
                "case {case}: expected a V2 aggregator ARN, got {arn}"
            );
            assert_eq!(
                created["AggregationRegion"].as_str(),
                Some(REGION),
                "case {case}: expected the signed Region to be the aggregation Region, got \
                 {created}"
            );

            let (read_status, read) = harness.get_aggregator_in(REGION, &arn).await;
            assert_eq!(
                read_status, 200,
                "case {case}: expected the read to succeed, got {read_status} with {read}"
            );
            assert_eq!(
                read["RegionLinkingMode"].as_str(),
                Some(*mode),
                "case {case}: expected the declared RegionLinkingMode, got {read}"
            );
            let reported: Vec<&str> = read["LinkedRegions"]
                .as_array()
                .map(|regions| {
                    regions
                        .iter()
                        .map(|region| region.as_str().unwrap_or_default())
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                reported, linked,
                "case {case}: expected the declared LinkedRegions, got {read}"
            );

            // Aggregation is one account-wide setting: a second create conflicts with the
            // one the account already holds, and succeeds once that one is deleted.
            let (second, conflict) = harness
                .create_aggregator_in(REGION, json!({"RegionLinkingMode": mode}))
                .await;
            assert_eq!(
                second, 409,
                "case {case}: expected a second create to conflict, got {second} with {conflict}"
            );
            assert_eq!(
                error_code(&conflict),
                "ConflictException",
                "case {case}: expected the modelled conflict, got {conflict}"
            );
            let (deleted, body) = harness.delete_aggregator_in(REGION, &arn).await;
            assert_eq!(
                deleted, 200,
                "case {case}: expected the delete to succeed, got {deleted} with {body}"
            );
            let (read_status, read) = harness.get_aggregator_in(REGION, &arn).await;
            assert_eq!(
                read_status, 404,
                "case {case}: expected a read of the deleted aggregator to answer 404, got \
                 {read_status} with {read}"
            );
            let (again, body) = harness
                .create_aggregator_in(REGION, json!({"RegionLinkingMode": mode}))
                .await;
            assert_eq!(
                again, 200,
                "case {case}: expected a create after the delete to succeed, got {again} with \
                 {body}"
            );
        }
    }
}

/// Every V2 resource lives inside the account's V2 subscription, so disabling the service
/// takes them down with it: a rule and an aggregator the subscription held stop existing, and
/// the account that re-enables starts from none of them.
#[tokio::test]
async fn disabling_the_service_takes_its_v2_resources_with_it() {
    let harness = Harness::subscribed().await;
    let (status, rule) = harness
        .create_rule_in(REGION, rule_body("doomed-rule", 3.0, None))
        .await;
    assert_eq!(
        status, 200,
        "the rule must be created, got {status} with {rule}"
    );
    let rule_arn = rule["RuleArn"].as_str().unwrap_or_default().to_string();
    let (status, aggregator) = harness
        .create_aggregator_in(REGION, json!({"RegionLinkingMode": "ALL_REGIONS"}))
        .await;
    assert_eq!(
        status, 200,
        "the aggregator must be created, got {status} with {aggregator}"
    );
    let aggregator_arn = aggregator["AggregatorV2Arn"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    let (status, body) = harness.disable_v2_in(REGION).await;
    assert_eq!(
        status, 200,
        "DisableSecurityHubV2 must succeed, got {status} with {body}"
    );
    // Nothing of the subscription is left to read, and a disable of an account that holds no
    // subscription is the state it asks for already being in force.
    let (status, body) = harness.disable_v2_in(REGION).await;
    assert_eq!(
        status, 200,
        "a repeated disable must succeed, got {status} with {body}"
    );

    let (status, body) = harness.enable_v2_in(REGION).await;
    assert_eq!(
        status, 200,
        "the account must be able to enable the service again, got {status} with {body}"
    );
    let (status, listed) = harness.list_rules_in(REGION).await;
    assert_eq!(
        (status, listed["Rules"].as_array().map(Vec::len)),
        (200, Some(0)),
        "expected the re-enabled subscription to hold no rule, got {status} with {listed}"
    );
    let (status, read) = harness.get_rule_in(REGION, &rule_arn).await;
    assert_eq!(
        status, 404,
        "expected the rule to be gone with the subscription, got {status} with {read}"
    );
    let (status, read) = harness.get_aggregator_in(REGION, &aggregator_arn).await;
    assert_eq!(
        status, 404,
        "expected the aggregator to be gone with the subscription, got {status} with {read}"
    );
    // ...and the aggregator the disable removed no longer refuses the next create.
    let (status, body) = harness
        .create_aggregator_in(REGION, json!({"RegionLinkingMode": "ALL_REGIONS"}))
        .await;
    assert_eq!(
        status, 200,
        "expected a create after the disable to succeed, got {status} with {body}"
    );
}

/// Every V2 resource lives inside the account's V2 subscription, so an account that holds
/// none is refused for the state of that service resource — the modelled `ConflictException`
/// (409) — rather than answered with an empty resource or told the resource it named is
/// missing.
#[tokio::test]
async fn the_v2_resources_need_the_v2_subscription() {
    let harness = Harness::new();
    let cases: &[(&str, u16, &str)] = &[
        ("CreateAutomationRuleV2", 409, "ConflictException"),
        ("ListAutomationRulesV2", 409, "ConflictException"),
        ("CreateAggregatorV2", 409, "ConflictException"),
        ("GetAutomationRuleV2", 409, "ConflictException"),
    ];
    for (operation, expected_status, expected_code) in cases {
        let (status, body) = match *operation {
            "CreateAutomationRuleV2" => {
                harness
                    .create_rule_in(REGION, rule_body("unsubscribed-rule", 1.0, None))
                    .await
            }
            "ListAutomationRulesV2" => harness.list_rules_in(REGION).await,
            "CreateAggregatorV2" => {
                harness
                    .create_aggregator_in(REGION, json!({"RegionLinkingMode": "ALL_REGIONS"}))
                    .await
            }
            _ => {
                harness
                    .get_rule_in(
                        REGION,
                        &format!(
                            "arn:aws:securityhub:{REGION}:{ACCOUNT_ID}:automation-rulev2/\
                             6f1b2c3d-4e5f-6a7b-8c9d-0e1f2a3b4c5d"
                        ),
                    )
                    .await
            }
        };
        assert_eq!(
            status, *expected_status,
            "case {operation}: expected {expected_status} without a subscription, got {status} \
             with {body}"
        );
        assert_eq!(
            error_code(&body),
            *expected_code,
            "case {operation}: expected {expected_code}, got {body}"
        );
    }
}
