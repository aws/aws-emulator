// SPDX-License-Identifier: CC0-1.0

//! What an account that has not enabled the Security Hub **V2** service reads from a V2
//! operation, and when that is decided.
//!
//! RULE: a V2 call from an account that holds no V2 subscription in the request's Region is
//! refused for the precondition that failed, in the class the addressed operation states:
//!
//! * the OCSF FINDINGS plane — the operations the model binds under the findings resource —
//!   is refused at AUTHORIZATION with the modelled `AccessDeniedException` (HTTP 403), worded
//!   as IAM words one (`User: <principal> is not authorized to perform: securityhub:<action>`,
//!   with the action the operation's own documentation names), and authorization is settled
//!   before a request is read for anything, so that is the answer whatever the payload
//!   carries;
//! * every other V2 operation is ADMITTED, so its parameters are checked first (HTTP 400 for a
//!   value outside a constraint the model declares) and the absent subscription is then
//!   reported as the `ConflictException` (HTTP 409) its model declares — or, where its model
//!   declares no conflict shape, not reported at all.
//!
//! The rule is about the V2 SURFACE and about the ORDER, not about one operation or one
//! member: the rows below span the operations of both classes and those of neither, both
//! bindings a parameter travels in, and the payload classes on either side of that order — a
//! value past a published ceiling, one below a published floor, one outside a published enum
//! set, a list shorter than its published minimum, an absent required member, a timestamp
//! nothing can parse, and a payload with nothing wrong with it at all.
//!
//! Every case drives the real restJson1 wire path through `MultiServiceRouter`, so a status,
//! a header or a serialized member that is wrong on the wire fails here.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The two classes, read from the crate rather than restated here, so the table below cannot
// cover fewer operations than the service gates.
use service_com_amazonaws_securityhub_securityhubapiservice::service::authorization::{
    REFUSED_AS_UNAUTHORIZED, REPORTED_AS_A_CONFLICT,
};

/// The Region every case signs for unless it says otherwise.
const REGION: &str = "us-east-1";

/// A second Region, so a case can show the subscription — and therefore the decision — is
/// per account AND Region.
const OTHER_REGION: &str = "eu-west-2";

/// The exceptions the two refusals name, and the statuses their model declares for them.
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;
const CONFLICT_EXCEPTION: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

/// The status every client-input refusal of this model declares.
const CLIENT_INPUT_STATUS: u16 = 400;

/// The principal every emulated caller speaks for, as `sts:GetCallerIdentity` reports it.
fn caller_principal() -> String {
    service_common::caller_principal::ambient_user_arn()
}

/// The account every emulated caller speaks for, which the conflict sentence names.
fn caller_account() -> String {
    engine::emulator_account_id().to_string()
}

/// One emulator with the Security Hub service mounted, driven over HTTP.
struct Harness {
    router: MultiServiceRouter,
}

/// One response, as a client sees it: the status, the `x-amzn-errortype` header and the
/// parsed body.
struct Answer {
    status: u16,
    error_type: String,
    body: Value,
}

impl Answer {
    /// A body member as a string, or the empty string when it is absent.
    fn member(&self, name: &str) -> String {
        self.body[name].as_str().unwrap_or_default().to_string()
    }

    /// The refusal's message, under either casing: this service's own envelope spells it
    /// `Message`, the framework's counted constraint envelope spells it `message`.
    fn message(&self) -> String {
        let stated = self.member("Message");
        if stated.is_empty() {
            self.member("message")
        } else {
            stated
        }
    }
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

    async fn call_in(&self, region: &str, method: &str, path: &str, body: Option<Value>) -> Answer {
        let serialized = body.map(|b| serde_json::to_vec(&b).expect("serializable request body"));
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261209/{region}/securityhub/aws4_request, \
                     SignedHeaders=host, Signature=0000"
                ),
            )
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(serialized.unwrap_or_default()))
            .expect("valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let raw = response.into_body();
        let body = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        Answer {
            status,
            error_type,
            body,
        }
    }

    /// Enable the V2 service for the account in `region` — the one call that creates the
    /// subscription the decision rests on.
    async fn enable_v2_in(&self, region: &str) {
        let answer = self.call_in(region, "POST", "/hubv2", Some(json!({}))).await;
        assert_eq!(
            answer.status, 200,
            "case enabling the V2 service in {region}: expected 200, got {} with {}",
            answer.status, answer.body
        );
    }
}

/// What an account that holds no V2 subscription reads from one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unsubscribed {
    /// Refused for WHO is asking: the access-denied exception naming the operation's IAM
    /// action.
    Unauthorized,
    /// Admitted, and the absent subscription reported as the conflict its model declares.
    Conflict,
    /// Admitted, and refused for the value its payload carries — the sentence stated here.
    ForItsPayload(&'static str),
    /// Admitted, with nothing the subscription decides: the operation itself answers.
    ByTheOperation,
}

/// One V2 call: the operation it addresses, the action a refusal would blame, the request it
/// sends, and what an account holding no subscription reads from it.
struct Addressed {
    /// The operation, for the case label.
    operation: &'static str,
    /// The IAM action the operation authorizes against, which an unauthorized refusal names.
    action: &'static str,
    /// What the payload carries, for the case label — the axis the rule generalises over.
    payload: &'static str,
    method: &'static str,
    /// The `@http` path, with the query string a parameter bound to one travels in.
    path: &'static str,
    body: Option<Value>,
    /// What this call reads from an account that holds no subscription.
    unsubscribed: Unsubscribed,
    /// The sentence a SUBSCRIBED account reads for this payload, where the subscription no
    /// longer answers the call and the request's own parameters do. `None` where nothing of
    /// this row's payload is refused, and for a row the unsubscribed half already pins the
    /// sentence of.
    subscribed_payload_refusal: Option<&'static str>,
}

/// The calls the cases below make: every operation of both classes, plus the V2 operations
/// the decision leaves alone, each with payloads that span what the rule generalises over.
///
/// The paths, the bindings, the bounds and the enum sets are the model's own
/// (`smithy_query(query="operation", operation="GetFindingsV2,GetFindingStatisticsV2,\
/// GetFindingsTrendsV2,GetResourcesTrendsV2,ListExportJobsV2,ListAutomationRulesV2,\
/// BatchUpdateFindingsV2,CreateAutomationRuleV2,StartExportJobV2,DisableSecurityHubV2")`).
fn addressed() -> Vec<Addressed> {
    vec![
        // The OCSF findings plane: refused for who is asking, whatever the payload carries.
        Addressed {
            operation: "GetFindingStatisticsV2",
            action: "GetAdhocInsightResults",
            payload: "a page size past the published ceiling",
            method: "POST",
            path: "/findingsv2/statistics",
            body: Some(json!({
                "GroupByRules": [{ "GroupByField": "severity" }],
                "MaxStatisticResults": 401,
            })),
            unsubscribed: Unsubscribed::Unauthorized,
            subscribed_payload_refusal: Some(
                "Invalid parameter 'MaxStatisticResults'. '401' is greater than maximum \
                 value: 400.",
            ),
        },
        Addressed {
            operation: "GetFindingStatisticsV2",
            action: "GetAdhocInsightResults",
            payload: "nothing wrong with it at all",
            method: "POST",
            path: "/findingsv2/statistics",
            body: Some(json!({
                "GroupByRules": [{ "GroupByField": "severity" }],
                "MaxStatisticResults": 400,
            })),
            unsubscribed: Unsubscribed::Unauthorized,
            subscribed_payload_refusal: None,
        },
        Addressed {
            operation: "GetFindingsV2",
            action: "GetFindings",
            payload: "a page size past the published ceiling",
            method: "POST",
            path: "/findingsv2",
            body: Some(json!({ "MaxResults": 101 })),
            unsubscribed: Unsubscribed::Unauthorized,
            subscribed_payload_refusal: Some(
                "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100.",
            ),
        },
        Addressed {
            operation: "GetFindingsV2",
            action: "GetFindings",
            payload: "an empty body",
            method: "POST",
            path: "/findingsv2",
            body: Some(json!({})),
            unsubscribed: Unsubscribed::Unauthorized,
            subscribed_payload_refusal: None,
        },
        Addressed {
            operation: "GetFindingsTrendsV2",
            action: "GetFindingsTrendsV2",
            payload: "a timestamp nothing can parse",
            method: "POST",
            path: "/findingsTrendsv2",
            body: Some(json!({ "StartTime": "the day before", "EndTime": "today" })),
            unsubscribed: Unsubscribed::Unauthorized,
            subscribed_payload_refusal: None,
        },
        Addressed {
            operation: "GetFindingsTrendsV2",
            action: "GetFindingsTrendsV2",
            payload: "both required members absent",
            method: "POST",
            path: "/findingsTrendsv2",
            body: Some(json!({})),
            unsubscribed: Unsubscribed::Unauthorized,
            subscribed_payload_refusal: Some(
                "1 validation error detected: Value null at 'startTime' failed to satisfy \
                 constraint: Member must not be null",
            ),
        },
        Addressed {
            operation: "GetFindingsTrendsV2",
            action: "GetFindingsTrendsV2",
            payload: "a window and a page size with nothing wrong with them",
            method: "POST",
            path: "/findingsTrendsv2",
            body: Some(json!({
                "StartTime": 1_764_547_200,
                "EndTime": 1_765_238_400,
                "MaxResults": 10,
            })),
            unsubscribed: Unsubscribed::Unauthorized,
            subscribed_payload_refusal: None,
        },
        Addressed {
            operation: "BatchUpdateFindingsV2",
            action: "BatchUpdateFindings",
            payload: "a comment and a severity",
            method: "PATCH",
            path: "/findingsv2/batchupdatev2",
            body: Some(json!({ "Comment": "triaged", "SeverityId": 3 })),
            unsubscribed: Unsubscribed::Unauthorized,
            subscribed_payload_refusal: None,
        },
        // Admitted, with the absent subscription reported as the conflict the model declares —
        // behind the request's own parameter checks.
        Addressed {
            operation: "ListAutomationRulesV2",
            action: "ListAutomationRulesV2",
            payload: "no parameter at all",
            method: "GET",
            path: "/automationrulesv2/list",
            body: None,
            unsubscribed: Unsubscribed::Conflict,
            subscribed_payload_refusal: None,
        },
        Addressed {
            operation: "ListAutomationRulesV2",
            action: "ListAutomationRulesV2",
            payload: "a page size past its own ceiling, in the query string",
            method: "GET",
            path: "/automationrulesv2/list?MaxResults=101",
            body: None,
            unsubscribed: Unsubscribed::ForItsPayload(
                "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100.",
            ),
            subscribed_payload_refusal: None,
        },
        Addressed {
            operation: "CreateAutomationRuleV2",
            action: "CreateAutomationRuleV2",
            payload: "a rule the model admits",
            method: "POST",
            path: "/automationrulesv2/create",
            body: Some(json!({
                "ClientToken": "subscription-probe",
                "RuleName": "probed",
                "Description": "probed",
                "RuleOrder": 1,
                "Criteria": { "OcsfFindingCriteria": {} },
                "Actions": [{
                    "Type": "FINDING_FIELDS_UPDATE",
                    "FindingFieldsUpdate": { "Comment": "triaged" },
                }],
            })),
            unsubscribed: Unsubscribed::Conflict,
            subscribed_payload_refusal: None,
        },
        // The idempotency token this operation requires is one of the request's own checks,
        // so a request that leaves it out is refused for THAT rather than for the absent
        // subscription — the same side of the layer a modelled constraint is refused on.
        Addressed {
            operation: "CreateAutomationRuleV2",
            action: "CreateAutomationRuleV2",
            payload: "a rule the model admits, with no idempotency token",
            method: "POST",
            path: "/automationrulesv2/create",
            body: Some(json!({
                "RuleName": "probed",
                "Description": "probed",
                "RuleOrder": 1,
                "Criteria": { "OcsfFindingCriteria": {} },
                "Actions": [{
                    "Type": "FINDING_FIELDS_UPDATE",
                    "FindingFieldsUpdate": { "Comment": "triaged" },
                }],
            })),
            unsubscribed: Unsubscribed::ForItsPayload("Missing required parameter: 'ClientToken'."),
            subscribed_payload_refusal: Some("Missing required parameter: 'ClientToken'."),
        },
        Addressed {
            operation: "CreateAutomationRuleV2",
            action: "CreateAutomationRuleV2",
            payload: "a rule order past the published ceiling and an empty action list",
            method: "POST",
            path: "/automationrulesv2/create",
            body: Some(json!({
                "ClientToken": "subscription-probe",
                "RuleName": "probed",
                "Description": "probed",
                "RuleOrder": 1001,
                "Criteria": { "OcsfFindingCriteria": {} },
                "Actions": [],
            })),
            // Both values are outside a bound this service states a sentence for, and a
            // sentence is about ONE value: the first finding of the walk is the one stated.
            unsubscribed: Unsubscribed::ForItsPayload(
                "Invalid parameter 'RuleOrder'. '1001' is greater than maximum value: 1000.",
            ),
            subscribed_payload_refusal: None,
        },
        Addressed {
            operation: "StartExportJobV2",
            action: "StartExportJobV2",
            payload: "an export the model admits",
            method: "POST",
            path: "/exportjobsv2",
            body: Some(json!({
                "Destination": {
                    "S3": {
                        "BucketArn": "arn:aws:s3:::findings-export",
                        "KmsKeyArn": "arn:aws:kms:us-east-1:000000000000:key/export",
                    },
                },
                "OutputConfiguration": { "Findings": { "Format": "CSV" } },
            })),
            unsubscribed: Unsubscribed::Conflict,
            subscribed_payload_refusal: None,
        },
        Addressed {
            operation: "StartExportJobV2",
            action: "StartExportJobV2",
            payload: "both required members absent",
            method: "POST",
            path: "/exportjobsv2",
            body: Some(json!({})),
            unsubscribed: Unsubscribed::ForItsPayload(
                "1 validation error detected: Value null at 'destination' failed to satisfy \
                 constraint: Member must not be null",
            ),
            subscribed_payload_refusal: None,
        },
        // Admitted, with no conflict shape to report the absent subscription in: the
        // operation's own answer, and its own parameter checks, are all there is.
        Addressed {
            operation: "ListExportJobsV2",
            action: "ListExportJobsV2",
            payload: "a status outside the published enum set, in the query string",
            method: "GET",
            path: "/exportjobsv2?Status=PENDING",
            body: None,
            unsubscribed: Unsubscribed::ForItsPayload(
                "1 validation error detected: Value 'PENDING' at 'status' failed to satisfy \
                 constraint: Member must satisfy enum value set: [SUCCEEDED, CANCELLED, FAILED, \
                 RUNNING]",
            ),
            subscribed_payload_refusal: None,
        },
        Addressed {
            operation: "ListExportJobsV2",
            action: "ListExportJobsV2",
            payload: "a page size past its own ceiling, in the query string",
            method: "GET",
            path: "/exportjobsv2?MaxResults=21",
            body: None,
            unsubscribed: Unsubscribed::ForItsPayload(
                "1 validation error detected: Value '21' at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to 20",
            ),
            subscribed_payload_refusal: None,
        },
        Addressed {
            operation: "ListExportJobsV2",
            action: "ListExportJobsV2",
            payload: "no parameter at all",
            method: "GET",
            path: "/exportjobsv2",
            body: None,
            unsubscribed: Unsubscribed::ByTheOperation,
            subscribed_payload_refusal: None,
        },
        Addressed {
            operation: "GetResourcesTrendsV2",
            action: "GetResourcesTrendsV2",
            payload: "a page size below the published floor",
            method: "POST",
            path: "/resourcesTrendsv2",
            body: Some(json!({
                "StartTime": 1_764_547_200,
                "EndTime": 1_765_238_400,
                "MaxResults": 0,
            })),
            unsubscribed: Unsubscribed::ForItsPayload(
                "Invalid parameter 'MaxResults'. '0' is less than minimum value: '1'.",
            ),
            subscribed_payload_refusal: None,
        },
        Addressed {
            operation: "GetResourcesTrendsV2",
            action: "GetResourcesTrendsV2",
            payload: "a window and a page size with nothing wrong with them",
            method: "POST",
            path: "/resourcesTrendsv2",
            body: Some(json!({
                "StartTime": 1_764_547_200,
                "EndTime": 1_765_238_400,
                "MaxResults": 10,
            })),
            unsubscribed: Unsubscribed::ByTheOperation,
            subscribed_payload_refusal: None,
        },
        Addressed {
            operation: "DisableSecurityHubV2",
            action: "DisableSecurityHubV2",
            payload: "no body",
            method: "DELETE",
            path: "/hubv2",
            body: None,
            unsubscribed: Unsubscribed::ByTheOperation,
            subscribed_payload_refusal: None,
        },
    ]
}

/// Assert one answer is the authorization refusal naming `action`: the status, the exception
/// through all three channels, IAM's sentence, and a request id of its own.
fn assert_refused_as_unauthorized(case: &str, answer: &Answer, action: &str) {
    assert_eq!(
        answer.status, ACCESS_DENIED_STATUS,
        "case {case:?}: expected {ACCESS_DENIED_STATUS}, got {} with {}",
        answer.status, answer.body
    );
    assert_eq!(
        (
            answer.error_type.as_str(),
            answer.member("Code").as_str(),
            answer.member("Type").as_str(),
        ),
        (
            ACCESS_DENIED_EXCEPTION,
            ACCESS_DENIED_EXCEPTION,
            ACCESS_DENIED_EXCEPTION
        ),
        "case {case:?}: expected {ACCESS_DENIED_EXCEPTION} in the x-amzn-errortype header, in \
         Code and in Type, got {:?} with {}",
        answer.error_type,
        answer.body
    );
    let expected = format!(
        "User: {} is not authorized to perform: securityhub:{action}",
        caller_principal()
    );
    let actual = answer.member("Message");
    assert_eq!(
        actual, expected,
        "case {case:?}: expected IAM's sentence {expected:?}, got {actual:?} in {}",
        answer.body
    );
    assert_reports_a_request_id(case, answer);
}

/// Assert one answer is the conflict the absent subscription is reported as: the status, the
/// exception through all three channels, the sentence naming the caller's account, and a
/// request id of its own.
fn assert_reported_as_a_conflict(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, CONFLICT_STATUS,
        "case {case:?}: expected {CONFLICT_STATUS}, got {} with {}",
        answer.status, answer.body
    );
    assert_eq!(
        (
            answer.error_type.as_str(),
            answer.member("Code").as_str(),
            answer.member("Type").as_str(),
        ),
        (CONFLICT_EXCEPTION, CONFLICT_EXCEPTION, CONFLICT_EXCEPTION),
        "case {case:?}: expected {CONFLICT_EXCEPTION} in the x-amzn-errortype header, in Code \
         and in Type, got {:?} with {}",
        answer.error_type,
        answer.body
    );
    let expected = format!("Security Hub V2 is not enabled for {}", caller_account());
    let actual = answer.member("Message");
    assert_eq!(
        actual, expected,
        "case {case:?}: expected the absent-subscription sentence {expected:?}, got {actual:?} \
         in {}",
        answer.body
    );
    assert_reports_a_request_id(case, answer);
}

/// Every failure this service words itself reports its own request id.
fn assert_reports_a_request_id(case: &str, answer: &Answer) {
    let request_id = answer.member("RequestId");
    assert!(
        !request_id.is_empty(),
        "case {case:?}: every failure of this service reports its own RequestId, got {}",
        answer.body
    );
}

/// Assert one answer is the payload refusal the model's own checks state: HTTP 400 carrying
/// `expected`.
fn assert_refused_for_its_payload(case: &str, answer: &Answer, expected: &str) {
    assert_eq!(
        answer.status, CLIENT_INPUT_STATUS,
        "case {case:?}: expected the payload refusal at {CLIENT_INPUT_STATUS}, got {} with {}",
        answer.status, answer.body
    );
    let actual = answer.message();
    assert_eq!(
        actual, expected,
        "case {case:?}: expected the parameter refusal {expected:?}, got {actual:?} in {}",
        answer.body
    );
}

/// Assert the subscription decided NOTHING about this answer: neither refusal was given, so
/// whatever the caller reads came from the operation itself.
fn assert_answered_by_the_operation(case: &str, answer: &Answer) {
    assert_ne!(
        answer.status, ACCESS_DENIED_STATUS,
        "case {case:?}: this operation is not refused as unauthorized, got {}",
        answer.body
    );
    assert!(
        !answer.message().contains("is not authorized to perform"),
        "case {case:?}: this operation is not refused as unauthorized, got {}",
        answer.body
    );
    assert!(
        !answer.message().contains("Security Hub V2 is not enabled"),
        "case {case:?}: this operation declares no conflict shape to report the absent \
         subscription in, got {}",
        answer.body
    );
}

/// Assert `answer` is what the row says an account with no subscription reads.
fn assert_unsubscribed_answer(case: &str, call: &Addressed, answer: &Answer) {
    match call.unsubscribed {
        Unsubscribed::Unauthorized => assert_refused_as_unauthorized(case, answer, call.action),
        Unsubscribed::Conflict => assert_reported_as_a_conflict(case, answer),
        Unsubscribed::ForItsPayload(expected) => {
            assert_refused_for_its_payload(case, answer, expected);
        }
        Unsubscribed::ByTheOperation => assert_answered_by_the_operation(case, answer),
    }
}

/// RULE: every V2 call from an account that never enabled the service reads the refusal its
/// own operation states — the findings plane as unauthorized whatever its payload carries, an
/// admitted operation's own parameter refusal where its payload breaks a modelled constraint,
/// and otherwise the conflict its model declares or nothing of the subscription at all.
#[tokio::test]
async fn an_account_that_never_enabled_the_service_reads_the_refusal_its_operation_states() {
    let calls = addressed();
    assert!(
        calls.len() > 15,
        "case the addressed calls: expected the rows spanning both classes and the operations \
         of neither, got {}",
        calls.len()
    );

    let harness = Harness::new();
    for call in calls {
        let case = format!("{} with {}", call.operation, call.payload);
        let answer = harness
            .call_in(REGION, call.method, call.path, call.body.clone())
            .await;
        assert_unsubscribed_answer(&case, &call, &answer);
    }
}

/// RULE (the ORDER): for an ADMITTED operation the request's own parameters decide first — a
/// payload that breaks a constraint the model declares is refused for THAT, whether or not the
/// account ever enabled the service, because the absent subscription is reported by the
/// operation behind those checks.
///
/// The rows are every admitted call above whose payload breaks such a constraint: it reads the
/// same parameter refusal unsubscribed and subscribed. Nothing else about the request changes
/// between the two halves.
#[tokio::test]
async fn a_payload_refusal_precedes_an_admitted_operations_subscription_report() {
    let refusable: Vec<Addressed> = addressed()
        .into_iter()
        .filter(|call| matches!(call.unsubscribed, Unsubscribed::ForItsPayload(_)))
        .collect();
    assert!(
        refusable.len() > 3,
        "case the payload-refusable calls: expected the admitted rows whose payload breaks a \
         modelled constraint, got {}",
        refusable.len()
    );

    let harness = Harness::new();
    for subscribed in [false, true] {
        if subscribed {
            harness.enable_v2_in(REGION).await;
        }
        for call in &refusable {
            let case = format!(
                "{} with {} ({}subscribed)",
                call.operation,
                call.payload,
                if subscribed { "" } else { "not " }
            );
            let Unsubscribed::ForItsPayload(expected) = call.unsubscribed else {
                unreachable!("every row here breaks a modelled constraint");
            };
            let answer = harness
                .call_in(REGION, call.method, call.path, call.body.clone())
                .await;
            assert_refused_for_its_payload(&case, &answer, expected);
        }
    }
}

/// RULE: the validation layer still stands in front of every findings-plane operation — the
/// authorization decision precedes it, so once the subscription admits the call the request's
/// own parameters are what refuse it, in this service's own wording.
///
/// The rows are the findings-plane calls whose payload breaks a constraint the model declares:
/// each reads the access-denied refusal unsubscribed (pinned above) and its own parameter
/// refusal subscribed, so both halves of the order are asserted on one request.
#[tokio::test]
async fn a_subscribed_findings_plane_call_is_refused_for_its_payload() {
    let refusable: Vec<Addressed> = addressed()
        .into_iter()
        .filter(|call| call.subscribed_payload_refusal.is_some())
        .collect();
    assert!(
        refusable.len() > 2,
        "case the findings-plane calls with a refusable payload: expected the rows whose \
         payload breaks a modelled constraint, got {}",
        refusable.len()
    );

    let harness = Harness::new();
    harness.enable_v2_in(REGION).await;
    for call in refusable {
        let case = format!("{} with {} (subscribed)", call.operation, call.payload);
        let expected = call
            .subscribed_payload_refusal
            .expect("every row here states the sentence its payload earns");
        let answer = harness
            .call_in(REGION, call.method, call.path, call.body.clone())
            .await;
        assert_refused_for_its_payload(&case, &answer, expected);
    }
}

/// RULE: both refusals rest on the account's subscription and on nothing else, so enabling the
/// service lifts each for every operation behind it.
#[tokio::test]
async fn enabling_the_service_lifts_every_subscription_refusal() {
    let harness = Harness::new();
    harness.enable_v2_in(REGION).await;
    for call in addressed() {
        let case = format!("{} with {}", call.operation, call.payload);
        let answer = harness
            .call_in(REGION, call.method, call.path, call.body.clone())
            .await;
        if let Unsubscribed::ForItsPayload(expected) = call.unsubscribed {
            assert_refused_for_its_payload(&case, &answer, expected);
        } else if let Some(expected) = call.subscribed_payload_refusal {
            assert_refused_for_its_payload(&case, &answer, expected);
        } else {
            assert_answered_by_the_operation(&case, &answer);
            assert_ne!(
                answer.status, CONFLICT_STATUS,
                "case {case:?}: a subscribed account reads no absent-subscription conflict, \
                 got {}",
                answer.body
            );
        }
    }
}

/// RULE: the subscription both refusals rest on is per account AND Region, exactly as the
/// resource the enable creates is — so a call signed for a Region that holds no subscription
/// reads the same refusal even when another Region holds one.
#[tokio::test]
async fn the_decision_is_taken_per_region() {
    let harness = Harness::new();
    harness.enable_v2_in(REGION).await;
    for call in addressed() {
        let case = format!(
            "{} with {} signed for {OTHER_REGION}",
            call.operation, call.payload
        );
        let answer = harness
            .call_in(OTHER_REGION, call.method, call.path, call.body.clone())
            .await;
        assert_unsubscribed_answer(&case, &call, &answer);
    }
}

/// RULE: the decision is the V2 service's own — an operation that is not work inside it is
/// not refused by it.
///
/// The rows are the reads this service answers to every caller, subscribed or not: its
/// published catalogs (the standards, the products of both surfaces, the security-control
/// definitions), the CSPM surface's own hub read, and the V2 subscription read itself, which
/// is how a caller LEARNS whether the service is enabled.
#[tokio::test]
async fn an_operation_outside_the_v2_service_is_not_refused_by_the_decision() {
    let harness = Harness::new();
    // (case, method, path)
    for (case, method, path) in [
        ("DescribeStandards", "GET", "/standards"),
        ("DescribeProducts", "GET", "/products"),
        ("DescribeProductsV2", "GET", "/productsV2"),
        (
            "ListSecurityControlDefinitions",
            "GET",
            "/securityControls/definitions",
        ),
        ("DescribeHub", "GET", "/accounts"),
        ("DescribeSecurityHubV2", "GET", "/hubv2"),
    ] {
        let answer = harness.call_in(REGION, method, path, None).await;
        assert_answered_by_the_operation(case, &answer);
    }
}

/// Every operation of either class is covered by a case above whose payload the model admits,
/// so the subscription decision is what answers it: the table is held to the crate's own sets,
/// so an operation added to one without such a case fails here.
#[test]
fn every_gated_operation_is_addressed_by_a_case() {
    for (operation, class) in REFUSED_AS_UNAUTHORIZED
        .iter()
        .map(|operation| (operation, Unsubscribed::Unauthorized))
        .chain(
            REPORTED_AS_A_CONFLICT
                .iter()
                .map(|operation| (operation, Unsubscribed::Conflict)),
        )
    {
        assert!(
            addressed()
                .iter()
                .any(|call| call.operation == *operation && call.unsubscribed == class),
            "case {operation}: every operation behind the decision is addressed by a case whose \
             payload the model admits, and this one is not"
        );
    }
}
