// SPDX-License-Identifier: CC0-1.0

//! Automation's own EventBridge events, and the Systems Manager targets a rule delivers to:
//! the status changes an automation execution publishes, and the runbook and OpsItem a
//! matched event's targets start and open.
//!
//! The RULES pinned here:
//!
//! 1. **every status an automation execution and each of its step executions REACHES is
//!    published onto the account's default event bus under `source` `aws.ssm` — the
//!    execution's own change as `EC2 Automation Execution Status-change Notification` and one
//!    step's as `EC2 Automation Step Status-change Notification` — naming BOTH the execution's
//!    ARN and the ARN of the automation definition it runs in the envelope's `resources`, and
//!    carrying in its `detail` the execution's id, the runbook, the version it resolved and
//!    the status reached. So a rule filtered on one status receives exactly the changes that
//!    reached it and nothing else.**
//! 2. **a target EventBridge invokes by making an API call AS the role the target names has to
//!    name one: an automation-definition target carrying no `RoleArn` is refused where it is
//!    configured (400 `ValidationException`), and the same target naming a role is accepted.**
//! 3. **what a Systems Manager target is handed is the parameter document of the call it
//!    makes, so a target that states one runs the document with it, a target that states none
//!    runs the document with its own defaults, and a target that states something that is NOT
//!    a parameter document is an invocation that FAILS and is dead-lettered — as is one whose
//!    parameters the document itself refuses, whose letter carries that service's own answer
//!    in AWS's service-error form and the class of a target that would not take what it was
//!    handed.**
//! 4. **a target addressing the OpsCenter ingress (`…:ssm:…:opsitem`, with or without the
//!    `:<severity>` the items it opens carry) opens one OpsItem per matched event from what
//!    the target receives — the members Systems Manager models that call with, matched by NAME
//!    whichever spelling of a name the input states — so the `/aws/dedup` string that input
//!    states is what decides how many items a run of firings leaves behind, and the role's
//!    grant is decided over the ITEM the create opens rather than over the ingress.**
//!
//! Sources: the documented Automation EventBridge events, which the Systems Manager Smithy
//! model does not describe (`smithy_query(query="operation",
//! operation="StartAutomationExecution")` models the synchronous answer alone), so every
//! asserted `detail` member is asserted against what the SAME execution's own control-plane
//! read reports for it — the `AutomationExecutionId`, `DocumentName`, `DocumentVersion` and
//! `AutomationExecutionStatus` of `GetAutomationExecution`, and the `StepName`, `Action` and
//! `StepStatus` of its `StepExecutions` — never against a value this suite put there alone.
//! The two calls a target makes are the model's own
//! (`smithy_query(query="operation",operation="StartAutomationExecution,CreateOpsItem")`), and
//! `Target$RoleArn` is "the Amazon Resource Name (ARN) of the IAM role to be used for this
//! target when the rule is triggered".
//!
//! Four crates have to agree for the rules to hold — Systems Manager runs the automation and
//! publishes its changes, EventBridge matches each envelope and makes the target's call, IAM
//! holds the role that call is made as, and Amazon SQS holds what was handed to it — so the
//! suite lives here rather than in any one of them.
//!
//! Nothing here sleeps for a transition: every runbook below waits out no span at all, and
//! every read that waits looks AGAIN until the condition holds or a generous deadline passes.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::form_encode;

/// The account every generated emulator presents, whose resources the ARNs below name.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The Region every request below is signed for.
const REGION: &str = "us-east-2";

/// The `source` Systems Manager publishes under, and the two `detail-type`s an automation's
/// changes carry — spelled out here rather than imported from the service crate, so a wrong
/// constant in the implementation cannot make this suite pass.
const EVENT_SOURCE: &str = "aws.ssm";
const EXECUTION_STATUS_CHANGE: &str = "EC2 Automation Execution Status-change Notification";
const STEP_STATUS_CHANGE: &str = "EC2 Automation Step Status-change Notification";

/// The event every rule below matches.
const SOURCE: &str = "app.tickets";
const DETAIL_TYPE: &str = "Ticket Opened";

/// The service principal EventBridge assumes a target's role as, and the one a queue's own
/// policy has to admit the write of.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";
const ASSUME_ROLE_ACTION: &str = "sts:AssumeRole";
const SEND_MESSAGE_ACTION: &str = "sqs:SendMessage";

/// The actions the targets below perform, which the role each names has to be allowed.
const START_AUTOMATION_ACTION: &str = "ssm:StartAutomationExecution";
const CREATE_OPS_ITEM_ACTION: &str = "ssm:CreateOpsItem";

/// The statuses an automation execution and its steps stop moving at
/// (`smithy_query(query="shape", shape="AutomationExecutionStatus")` names the whole set; these
/// are the ones a runbook of one `aws:sleep` step reaches).
const SUCCESS: &str = "Success";
const FAILED: &str = "Failed";

/// The conditions EventBridge publishes on a dead letter, and the sentence it words for an
/// input a target may not be handed. Spelled here rather than imported, so a wrong value in
/// the service would fail this suite.
const INVALID_JSON: &str = "INVALID_JSON";
const INVALID_PARAMETER: &str = "INVALID_PARAMETER";
const INVALID_INPUT_SENTENCE: &str = "Invalid input for target.";

/// How long a poll loop looks for a condition before failing the case, and how long one looks
/// for something that must NEVER arrive. Each is generous: nothing here measures how fast the
/// host runs.
const DEADLINE: Duration = Duration::from_secs(60);
const QUIET_WINDOW: Duration = Duration::from_secs(3);

/// EventBridge, Systems Manager, IAM and Amazon SQS over ONE engine, as
/// `core/router/src/lib.rs` mounts them: the publication Systems Manager makes is dispatched
/// back into this same router, and every record this suite reads comes back through a front
/// door.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Nothing here signs: the `Authorization` header carries only the credential scope, which
    // is where a service reads the Region from.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`, which is what
/// routes the request; the signature is never checked here.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// One `X-Amz-Target` RPC call, as its status and parsed body.
async fn rpc(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    json_version: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header(
            "content-type",
            format!("application/x-amz-json-{json_version}"),
        )
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One EventBridge call, with whatever status it answered.
async fn events_call(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    rpc(router, "events", "AWSEvents", "1.1", operation, body).await
}

/// One EventBridge call that must answer 200.
async fn events(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, parsed) = events_call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from EventBridge {operation}, got {status} with \
         {parsed}"
    );
    parsed
}

/// One Systems Manager call that must answer 200.
async fn ssm(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, parsed) = rpc(router, "ssm", "AmazonSSM", "1.1", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Systems Manager {operation}, got {status} with \
         {parsed}"
    );
    parsed
}

/// One Amazon SQS call that must answer 200.
async fn sqs(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, parsed) = rpc(router, "sqs", "AmazonSQS", "1.0", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Amazon SQS {operation}, got {status} with {parsed}"
    );
    parsed
}

/// One `awsQuery` call to IAM that must answer 200. Every role and every document in force on
/// one is created through IAM's OWN API, never written into its store.
async fn iam(router: &MultiServiceRouter, case: &str, action: &str, params: &[(&str, String)]) {
    let mut body = format!("Action={action}&Version=2010-05-08");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("iam.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("iam"))
        .body(Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from IAM {action}, got {status} with {text}"
    );
}

/// The ARN of a Systems Manager resource of this account, in the Region every call here is
/// signed for.
fn ssm_arn(resource: &str) -> String {
    format!("arn:aws:ssm:{REGION}:{ACCOUNT}:{resource}")
}

/// A runbook called `name` declaring the one required parameter `Ticket` — no default, so a
/// start that names no value for it is refused — and waiting out `duration`.
///
/// `duration` of a span no instant can be reached by adding is the one way a runbook of this
/// shape FAILS, which is what gives the status table below its failing row.
async fn given_runbook(router: &MultiServiceRouter, case: &str, name: &str, duration: &str) {
    let content = json!({
        "schemaVersion": "0.3",
        "description": "Pause for the ticket the rule carried.",
        "parameters": {
            "Ticket": { "type": "String", "description": "(Required) The ticket." },
        },
        "mainSteps": [{
            "name": "pause",
            "action": "aws:sleep",
            "inputs": { "Duration": duration },
        }],
    });
    ssm(
        router,
        case,
        "CreateDocument",
        &json!({
            "Name": name,
            "DocumentType": "Automation",
            "DocumentFormat": "JSON",
            "Content": content.to_string(),
        }),
    )
    .await;
}

/// A role trusting EventBridge whose inline policy allows `allowed` on `resource`. Answers the
/// ARN a target names it by.
async fn given_role(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    allowed: &str,
    resource: &str,
) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": [EVENTS_PRINCIPAL] },
            "Action": [ASSUME_ROLE_ACTION],
        }],
    });
    iam(
        router,
        case,
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            ("AssumeRolePolicyDocument", trust.to_string()),
        ],
    )
    .await;
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": [allowed],
            "Resource": [resource],
        }],
    });
    iam(
        router,
        case,
        "PutRolePolicy",
        &[
            ("RoleName", name.to_string()),
            ("PolicyName", "granted".to_string()),
            ("PolicyDocument", document.to_string()),
        ],
    )
    .await;
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// A queue whose own policy admits the write EventBridge makes to it ("for … Amazon SQS
/// queues, EventBridge relies on resource-based policies", `PutTargets`). Answers its url and
/// the ARN a target names it by, read back from the queue rather than built here.
async fn given_queue(router: &MultiServiceRouter, case: &str, name: &str) -> (String, String) {
    let created = sqs(router, case, "CreateQueue", &json!({ "QueueName": name })).await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a QueueUrl, got {created}"))
        .to_string();
    let attributes = sqs(
        router,
        case,
        "GetQueueAttributes",
        &json!({ "QueueUrl": &url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    let arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a QueueArn, got {attributes}"))
        .to_string();
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": EVENTS_PRINCIPAL },
            "Action": SEND_MESSAGE_ACTION,
            "Resource": &arn,
        }],
    });
    sqs(
        router,
        case,
        "SetQueueAttributes",
        &json!({ "QueueUrl": &url, "Attributes": { "Policy": policy.to_string() } }),
    )
    .await;
    (url, arn)
}

/// Install the ENABLED rule `rule` on `pattern` with `targets` on it.
async fn given_rule(
    router: &MultiServiceRouter,
    case: &str,
    rule: &str,
    pattern: &Value,
    targets: Value,
) {
    events(
        router,
        case,
        "PutRule",
        &json!({ "Name": rule, "State": "ENABLED", "EventPattern": pattern.to_string() }),
    )
    .await;
    let attached = events(
        router,
        case,
        "PutTargets",
        &json!({ "Rule": rule, "Targets": targets }),
    )
    .await;
    assert_eq!(
        attached["FailedEntryCount"].as_i64(),
        Some(0),
        "case {case:?}: every target must be attached, got {attached}"
    );
}

/// Publish ONE event the rules here match, carrying `ticket` as its detail.
async fn publish(router: &MultiServiceRouter, case: &str, ticket: &str) {
    let published = events(
        router,
        case,
        "PutEvents",
        &json!({
            "Entries": [{
                "Source": SOURCE,
                "DetailType": DETAIL_TYPE,
                "Detail": json!({ "ticket": ticket }).to_string(),
            }],
        }),
    )
    .await;
    assert_eq!(
        published["FailedEntryCount"].as_i64(),
        Some(0),
        "case {case:?}: the event must be published, got {published}"
    );
}

/// Every message waiting on the queue at `url`, oldest first, with the attributes each
/// carries.
async fn drain(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    /// How many `ReceiveMessage` calls one drain makes at most.
    const MAX_RECEIVES: usize = 4;
    let mut held = Vec::new();
    for _ in 0..MAX_RECEIVES {
        let received = sqs(
            router,
            case,
            "ReceiveMessage",
            &json!({
                "QueueUrl": url,
                "MaxNumberOfMessages": 10,
                "MessageAttributeNames": ["All"],
            }),
        )
        .await;
        let messages = received["Messages"].as_array().cloned().unwrap_or_default();
        if messages.is_empty() {
            break;
        }
        held.extend(messages);
    }
    held
}

/// The envelopes waiting on the queue at `url`, each message's body read back as the JSON
/// document EventBridge handed over.
async fn envelopes(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    drain(router, case, url)
        .await
        .into_iter()
        .map(|message| {
            let body = message["Body"].as_str().unwrap_or_default();
            serde_json::from_str::<Value>(body).unwrap_or(Value::Null)
        })
        .collect()
}

/// Look again until the queue at `url` has handed over at least `wanted` envelopes, keeping
/// what each look collects, or fail the case at [`DEADLINE`].
async fn envelopes_at_least(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    wanted: usize,
) -> Vec<Value> {
    let deadline = Instant::now() + DEADLINE;
    let mut held = Vec::new();
    loop {
        held.extend(envelopes(router, case, url).await);
        if held.len() >= wanted {
            return held;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected at least {wanted} envelope(s) on {url:?} within \
             {DEADLINE:?}, got {held:?}"
        );
        // Hand the runtime back, so anything the emulator is doing beside this task makes
        // progress between attempts rather than only when this one happens to block.
        tokio::task::yield_now().await;
    }
}

/// The value of one message attribute of a dead letter, or `None` when it carries none.
fn attribute(message: &Value, name: &str) -> Option<String> {
    message["MessageAttributes"][name]["StringValue"]
        .as_str()
        .map(str::to_string)
}

/// Start one execution of `runbook` with `Ticket` at `ticket`, and answer its id.
async fn start_automation(
    router: &MultiServiceRouter,
    case: &str,
    runbook: &str,
    ticket: &str,
) -> String {
    let started = ssm(
        router,
        case,
        "StartAutomationExecution",
        &json!({
            "DocumentName": runbook,
            "Parameters": { "Ticket": [ticket] },
        }),
    )
    .await;
    started["AutomationExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected an execution id, got {started}"))
        .to_string()
}

/// Look again until the execution `execution_id` reports a terminal status, and answer the
/// `AutomationExecution` the read reports — the record every expectation below is held to.
async fn settled_execution(router: &MultiServiceRouter, case: &str, execution_id: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = ssm(
            router,
            case,
            "GetAutomationExecution",
            &json!({ "AutomationExecutionId": execution_id }),
        )
        .await;
        let execution = read["AutomationExecution"].clone();
        let status = execution["AutomationExecutionStatus"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if status == SUCCESS || status == FAILED {
            return execution;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected execution {execution_id} to reach a terminal status \
             within {DEADLINE:?}, got {read}"
        );
        tokio::task::yield_now().await;
    }
}

/// The envelopes among `seen` that are of `detail_type` and about `execution_id`.
fn about<'a>(seen: &'a [Value], detail_type: &str, execution_id: &str) -> Vec<&'a Value> {
    seen.iter()
        .filter(|envelope| {
            envelope["detail-type"] == json!(detail_type)
                && envelope["detail"]["ExecutionId"] == json!(execution_id)
        })
        .collect()
}

/// Hold one envelope to the envelope Systems Manager publishes: its source, its Region, and
/// the two ARNs its `resources` names — the EXECUTION the change is about and the automation
/// DEFINITION it runs, each composed from what the execution's own read reports.
fn assert_envelope(case: &str, envelope: &Value, execution: &Value) {
    let execution_id = execution["AutomationExecutionId"].as_str().unwrap_or_default();
    let document = execution["DocumentName"].as_str().unwrap_or_default();
    let version = execution["DocumentVersion"].as_str().unwrap_or_default();
    assert_eq!(
        envelope["source"],
        json!(EVENT_SOURCE),
        "case {case:?}: expected the source {EVENT_SOURCE:?}, got {envelope}"
    );
    assert_eq!(
        envelope["region"],
        json!(REGION),
        "case {case:?}: expected the region {REGION:?}, got {envelope}"
    );
    assert_eq!(
        envelope["resources"],
        json!([
            ssm_arn(&format!("automation-execution/{execution_id}")),
            ssm_arn(&format!("automation-definition/{document}:{version}")),
        ]),
        "case {case:?}: expected the execution's and the definition's own ARNs in resources, \
         got {envelope}"
    );
    assert_eq!(
        envelope["detail"]["Definition"],
        json!(document),
        "case {case:?}: expected the detail to name the runbook the execution reports, got \
         {envelope}"
    );
}

/// RULE 1: every status an execution and its steps reach is published, naming the execution
/// and the definition, so a rule filtered on ONE status receives exactly the changes that
/// reached it.
///
/// The rows differ along what the rule generalises over: the terminal status the run reaches
/// (a runbook that waits out no span at all, and one whose `aws:sleep` names no span that can
/// be waited out), which is also what the status-filtered rule separates.
#[tokio::test]
async fn every_automation_status_change_reaches_the_rules_that_name_it() {
    let case = "an automation that succeeds beside one that fails";
    let router = build_router();

    // One rule for every change of this source, and one for the FAILED executions alone.
    let (all_url, all_arn) = given_queue(&router, case, "automation-changes").await;
    given_rule(
        &router,
        case,
        "automation-changes",
        &json!({ "source": [EVENT_SOURCE] }),
        json!([{ "Id": "queue", "Arn": all_arn }]),
    )
    .await;
    let (failed_url, failed_arn) = given_queue(&router, case, "automation-failures").await;
    given_rule(
        &router,
        case,
        "automation-failures",
        &json!({
            "source": [EVENT_SOURCE],
            "detail-type": [EXECUTION_STATUS_CHANGE],
            "detail": { "Status": [FAILED] },
        }),
        json!([{ "Id": "queue", "Arn": failed_arn }]),
    )
    .await;

    // (the row, the runbook, the span its one step waits, the status the run reaches)
    let rows: [(&str, &str, &str, &str); 2] = [
        ("a runbook that waits out no span", "Ticket-Pause", "PT0S", SUCCESS),
        (
            "a runbook whose span can never be waited out",
            "Ticket-Unwaitable",
            "not-a-span",
            FAILED,
        ),
    ];
    let mut settled: Vec<(&str, Value)> = Vec::new();
    for (row, runbook, duration, expected) in rows {
        let case = &format!("{case}: {row}");
        given_runbook(&router, case, runbook, duration).await;
        let execution_id = start_automation(&router, case, runbook, "t-1").await;
        let execution = settled_execution(&router, case, &execution_id).await;
        assert_eq!(
            execution["AutomationExecutionStatus"],
            json!(expected),
            "case {case:?}: expected the run to reach {expected:?}, got {execution}"
        );
        settled.push((row, execution));
    }

    // Both runs' changes reach the rule that names the source: each run publishes the status
    // its EXECUTION reached and the status its one STEP reached.
    let seen = envelopes_at_least(&router, case, &all_url, 2 * settled.len()).await;
    for (row, execution) in &settled {
        let case = &format!("{case}: {row}");
        let execution_id = execution["AutomationExecutionId"].as_str().unwrap_or_default();
        let status = execution["AutomationExecutionStatus"].as_str().unwrap_or_default();
        let step = execution["StepExecutions"][0].clone();
        let changes = about(&seen, EXECUTION_STATUS_CHANGE, execution_id);
        assert!(
            !changes.is_empty(),
            "case {case:?}: expected an execution status change for {execution_id}, got {seen:?}"
        );
        for envelope in &changes {
            assert_envelope(case, envelope, execution);
        }
        assert!(
            changes
                .iter()
                .any(|envelope| envelope["detail"]["Status"] == json!(status)),
            "case {case:?}: expected the status {status:?} the read reports among the changes, \
             got {changes:?}"
        );
        let steps = about(&seen, STEP_STATUS_CHANGE, execution_id);
        assert!(
            !steps.is_empty(),
            "case {case:?}: expected a step status change for {execution_id}, got {seen:?}"
        );
        for envelope in &steps {
            assert_envelope(case, envelope, execution);
            assert_eq!(
                envelope["detail"]["StepName"], step["StepName"],
                "case {case:?}: expected the step the read reports, got {envelope}"
            );
            assert_eq!(
                envelope["detail"]["Action"], step["Action"],
                "case {case:?}: expected the action the read reports, got {envelope}"
            );
        }
        assert!(
            steps
                .iter()
                .any(|envelope| envelope["detail"]["Status"] == step["StepStatus"]),
            "case {case:?}: expected the step status {:?} the read reports among the changes, \
             got {steps:?}",
            step["StepStatus"]
        );
    }

    // The status-filtered rule is owed the FAILED execution's own change and nothing of the
    // successful run — looked for until it is there, then looked at again for as long as a
    // change that must not arrive would have.
    let failures = envelopes_at_least(&router, case, &failed_url, 1).await;
    let failed_id = settled
        .iter()
        .find(|(_, execution)| execution["AutomationExecutionStatus"] == json!(FAILED))
        .map(|(_, execution)| {
            execution["AutomationExecutionId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .unwrap_or_default();
    let mut on_the_filtered_rule = failures;
    let quiet_until = Instant::now() + QUIET_WINDOW;
    while Instant::now() < quiet_until {
        on_the_filtered_rule.extend(envelopes(&router, case, &failed_url).await);
        tokio::task::yield_now().await;
    }
    for envelope in &on_the_filtered_rule {
        assert_eq!(
            envelope["detail"]["Status"],
            json!(FAILED),
            "case {case:?}: the status-filtered rule receives only the {FAILED:?} changes, got \
             {envelope}"
        );
        assert_eq!(
            envelope["detail"]["ExecutionId"],
            json!(failed_id),
            "case {case:?}: the status-filtered rule receives only the failed run's changes, \
             got {envelope}"
        );
    }
}

/// RULE 2: an automation-definition target is invoked AS the role it names, so a target
/// carrying no `RoleArn` is refused where it is configured and the same target naming one is
/// accepted.
///
/// The rows differ along what the rule generalises over: which Systems Manager resource the
/// target addresses, whether its ARN pins a document version, and whether it names a role.
#[tokio::test]
async fn put_targets_requires_the_role_an_automation_target_is_invoked_as() {
    let case = "the role an SSM target must name";
    let router = build_router();
    given_runbook(&router, case, "Role-Runbook", "PT0S").await;
    let role = given_role(
        &router,
        case,
        "events-starts-runbooks",
        START_AUTOMATION_ACTION,
        &ssm_arn("automation-definition/Role-Runbook"),
    )
    .await;
    events(
        &router,
        case,
        "PutRule",
        &json!({
            "Name": "role-rule",
            "State": "ENABLED",
            "EventPattern": json!({ "source": [SOURCE] }).to_string(),
        }),
    )
    .await;

    // (the row, the target's ARN, the role it names, whether the call is accepted)
    let rows: [(&str, String, Option<&str>, bool); 4] = [
        (
            "a runbook target naming no role",
            ssm_arn("automation-definition/Role-Runbook"),
            None,
            false,
        ),
        (
            "a runbook target pinning a version and naming no role",
            ssm_arn("automation-definition/Role-Runbook:$DEFAULT"),
            None,
            false,
        ),
        (
            "the same runbook target naming a role",
            ssm_arn("automation-definition/Role-Runbook"),
            Some(role.as_str()),
            true,
        ),
        (
            // A COMMAND document target is accepted without one: `PutTargets` requires of
            // such a target the criteria naming the nodes to send to, not a role.
            "a command document target naming no role",
            ssm_arn("document/Role-Command"),
            None,
            true,
        ),
    ];
    for (row, arn, role_arn, accepted) in rows {
        let case = &format!("{case}: {row}");
        let mut target = json!({ "Id": "target", "Arn": &arn });
        if let Some(role_arn) = role_arn {
            target["RoleArn"] = json!(role_arn);
        }
        if arn.contains(":document/") {
            target["RunCommandParameters"] =
                json!({ "RunCommandTargets": [{ "Key": "tag:Fleet", "Values": ["web"] }] });
        }
        let (status, answer) = events_call(
            &router,
            "PutTargets",
            &json!({ "Rule": "role-rule", "Targets": [target] }),
        )
        .await;
        if accepted {
            assert_eq!(
                (status, answer["FailedEntryCount"].as_i64()),
                (200, Some(0)),
                "case {case:?}: expected the target to be accepted, got {status} with {answer}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected the call to be refused, got {status} with {answer}"
        );
        assert_eq!(
            answer["__type"].as_str().map(|held| held
                .rsplit(['#', ':'])
                .next()
                .unwrap_or(held)
                .to_string()),
            Some("ValidationException".to_string()),
            "case {case:?}: expected a ValidationException, got {answer}"
        );
        let message = answer["message"]
            .as_str()
            .or_else(|| answer["Message"].as_str())
            .unwrap_or_default();
        assert!(
            message.contains("RoleArn") && message.contains(&arn),
            "case {case:?}: expected the refusal to name the member and the target, got \
             {answer}"
        );
    }
}

/// RULE 3: what a Systems Manager target is handed is the parameter document of the call it
/// makes — so the target that states one starts the runbook with it, and the two that state
/// something the call cannot be made with are dead-lettered.
///
/// The targets of the one rule below span what the rule generalises over: a stated parameter
/// document the runbook accepts (on a target that PINS the version it runs and on one that
/// pins none, so the version the grant is decided over is the one the start runs), one the
/// runbook REFUSES (it omits the parameter the runbook requires), and an input that is no
/// parameter document at all (it wraps the document the way a client writing the call by hand
/// would).
#[tokio::test]
async fn an_automation_target_starts_the_runbook_and_dead_letters_what_it_cannot_start() {
    let case = "four automation-definition targets of one rule";
    let router = build_router();
    given_runbook(&router, case, "Ticket-Runbook", "PT0S").await;
    // The policy names the automation definition AND the version a start that names none runs
    // — the resource Systems Manager publishes for this action — so the grant covers the
    // target that pins that version and the one that pins none alike.
    let role = given_role(
        &router,
        case,
        "events-runs-tickets",
        START_AUTOMATION_ACTION,
        &ssm_arn("automation-definition/Ticket-Runbook:$DEFAULT"),
    )
    .await;
    let (dead_url, dead_arn) = given_queue(&router, case, "runbook-dead-letters").await;
    let pinned_arn = ssm_arn("automation-definition/Ticket-Runbook:$DEFAULT");
    let unpinned_arn = ssm_arn("automation-definition/Ticket-Runbook");
    let target = |id: &str, arn: &str, template: String| {
        json!({
            "Id": id,
            "Arn": arn,
            "RoleArn": &role,
            "DeadLetterConfig": { "Arn": &dead_arn },
            "InputTransformer": {
                "InputPathsMap": { "ticket": "$.detail.ticket" },
                "InputTemplate": template,
            },
        })
    };
    let parameters = json!({ "Ticket": ["<ticket>"] }).to_string();
    given_rule(
        &router,
        case,
        "ticket-runbooks",
        &json!({ "source": [SOURCE], "detail-type": [DETAIL_TYPE] }),
        json!([
            // The parameter document the runbook declares, on the target that pins the
            // version it runs and on the one that pins none.
            target("control", &pinned_arn, parameters.clone()),
            target("default-version", &unpinned_arn, parameters),
            // A parameter document that omits the parameter the runbook requires.
            target("missing", &pinned_arn, json!({ "Other": ["<ticket>"] }).to_string()),
            // An input that is no parameter document: it wraps the document instead.
            target(
                "wrapper",
                &pinned_arn,
                json!({
                    "DocumentName": "Ticket-Runbook",
                    "Parameters": { "Ticket": ["<ticket>"] },
                })
                .to_string(),
            ),
        ]),
    )
    .await;
    publish(&router, case, "t-42").await;

    // The executions the two granted targets started, read back through Systems Manager's own
    // report: each ran with the parameter its target stated and reached a terminal status.
    let deadline = Instant::now() + DEADLINE;
    let executions = loop {
        let listed = ssm(&router, case, "DescribeAutomationExecutions", &json!({})).await;
        let held = listed["AutomationExecutionMetadataList"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if held.len() >= 2 {
            let mut settled = Vec::new();
            for metadata in &held {
                let execution_id = metadata["AutomationExecutionId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                settled.push(settled_execution(&router, case, &execution_id).await);
            }
            break settled;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the two granted targets to start an execution each within \
             {DEADLINE:?}, got {listed}"
        );
        tokio::task::yield_now().await;
    };
    assert_eq!(
        executions.len(),
        2,
        "case {case:?}: expected exactly the two granted targets to start a runbook, got \
         {executions:?}"
    );
    for execution in &executions {
        assert_eq!(
            execution["AutomationExecutionStatus"],
            json!(SUCCESS),
            "case {case:?}: expected the started runbook to succeed, got {execution}"
        );
        // The principal the start was MADE as: a session of the role the target names, which
        // is what attributes the run to the rule's target rather than to this emulator.
        let session_prefix = format!("arn:aws:sts::{ACCOUNT}:assumed-role/events-runs-tickets/");
        assert!(
            execution["ExecutedBy"]
                .as_str()
                .is_some_and(|held| held.starts_with(&session_prefix)),
            "case {case:?}: expected the run to be attributed to a session of the target's \
             role ({session_prefix:?}), got {execution}"
        );
        assert_eq!(
            execution["Parameters"]["Ticket"],
            json!(["t-42"]),
            "case {case:?}: expected the runbook to run with the parameter the target stated, \
             got {execution}"
        );
        assert_eq!(
            execution["DocumentName"],
            json!("Ticket-Runbook"),
            "case {case:?}: expected an execution of the runbook the target named, got \
             {execution}"
        );
    }

    // The two targets whose stated parameters the call cannot be made with are dead-lettered,
    // one letter each, carrying EventBridge's own condition for what failed: the input that is
    // no parameter document at all is the INVALID_JSON class, with AWS's own sentence for an
    // input a target may not be handed, while the document's own refusal of the parameters it
    // was given is the class of a target that would not take what the delivery handed it.
    let letters = {
        let deadline = Instant::now() + DEADLINE;
        let mut held: Vec<Value> = Vec::new();
        loop {
            held.extend(drain(&router, case, &dead_url).await);
            if held.len() >= 2 {
                break held;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected a dead letter for each target whose parameters the \
                 call could not be made with within {DEADLINE:?}, got {held:?}"
            );
            tokio::task::yield_now().await;
        }
    };
    assert_eq!(
        letters.len(),
        2,
        "case {case:?}: expected exactly the two undeliverable targets to dead-letter, got \
         {letters:?}"
    );
    let mut codes: Vec<String> = letters
        .iter()
        .map(|letter| {
            assert_eq!(
                attribute(letter, "TARGET_ARN").as_deref(),
                Some(pinned_arn.as_str()),
                "case {case:?}: expected the dead letter to name the target it was for, got \
                 {letter}"
            );
            attribute(letter, "ERROR_CODE").unwrap_or_default()
        })
        .collect();
    codes.sort();
    assert_eq!(
        codes,
        vec![INVALID_JSON.to_string(), INVALID_PARAMETER.to_string()],
        "case {case:?}: expected the input that is no parameter document under \
         {INVALID_JSON:?} and the document's own refusal under {INVALID_PARAMETER:?}, got \
         {letters:?}"
    );
    let not_json = letters
        .iter()
        .find(|letter| attribute(letter, "ERROR_CODE").as_deref() == Some(INVALID_JSON))
        .unwrap_or_else(|| panic!("case {case:?}: expected an {INVALID_JSON} letter"));
    assert_eq!(
        attribute(not_json, "ERROR_MESSAGE").as_deref(),
        Some(INVALID_INPUT_SENTENCE),
        "case {case:?}: expected AWS's own sentence for an input a target may not be handed, \
         got {not_json}"
    );
    // The letter for the refusal Systems Manager ANSWERED carries that answer in AWS's
    // service-error form: the sentence that service worded, then the clause naming the call it
    // came from. Nothing of the SDK's own account of its error chain is in it.
    let refused = letters
        .iter()
        .find(|letter| attribute(letter, "ERROR_CODE").as_deref() == Some(INVALID_PARAMETER))
        .unwrap_or_else(|| panic!("case {case:?}: expected an {INVALID_PARAMETER} letter"));
    let message = attribute(refused, "ERROR_MESSAGE").unwrap_or_default();
    let (sentence, clause) = message
        .rsplit_once(" (")
        .unwrap_or_else(|| panic!("case {case:?}: expected a service-error clause, got {message:?}"));
    assert!(
        !sentence.is_empty() && !sentence.contains('('),
        "case {case:?}: expected the service's own sentence ahead of the clause, got {message:?}"
    );
    let fields: Vec<&str> = clause
        .strip_suffix(')')
        .unwrap_or_else(|| panic!("case {case:?}: expected a closed clause, got {message:?}"))
        .split("; ")
        .collect();
    // (the field's name, what it must hold)
    let named = |name: &str| {
        fields
            .iter()
            .find_map(|field| field.strip_prefix(&format!("{name}: ")))
            .unwrap_or_else(|| panic!("case {case:?}: expected a {name} field, got {message:?}"))
    };
    assert_eq!(
        named("Status Code"),
        "400",
        "case {case:?}: expected the status the refused call was answered with, got {message:?}"
    );
    assert_eq!(
        named("Error Code"),
        "InvalidAutomationExecutionParametersException",
        "case {case:?}: expected the error code Systems Manager answered under, got {message:?}"
    );
    assert_eq!(
        named("Proxy"),
        "null",
        "case {case:?}: expected no proxy in front of the call, got {message:?}"
    );
    for (field, held) in [
        ("Service", named("Service")),
        ("Request ID", named("Request ID")),
    ] {
        assert!(
            !held.is_empty(),
            "case {case:?}: expected the refused call's {field}, got {message:?}"
        );
    }
    for noise in ["ServiceError(", "SdkBody", "ErrorMetadata", "service error:"] {
        assert!(
            !message.contains(noise),
            "case {case:?}: the letter must carry the service's answer, not an SDK rendering \
             of it ({noise:?}), got {message:?}"
        );
    }
}

/// RULE 4 again, over the OTHER form such a target's ARN takes — the resource type ALONE,
/// naming no severity — with the role's grant scoped to the items the create opens rather
/// than written over everything: the ingress is addressed either way, so the item the input
/// states is opened either way.
#[tokio::test]
async fn an_opsitem_target_naming_no_severity_opens_the_item_its_input_states() {
    let case = "an OpsCenter ingress target naming no severity";
    let router = build_router();
    let ops_item_arn = ssm_arn("opsitem");
    let role = given_role(
        &router,
        case,
        "events-opens-scoped-opsitems",
        CREATE_OPS_ITEM_ACTION,
        &ssm_arn("opsitem/*"),
    )
    .await;
    let (dead_url, dead_arn) = given_queue(&router, case, "opsitem-dead-letters").await;
    let template = json!({
        "title": "Ticket <ticket>",
        "description": "Opened by the rule for ticket <ticket>.",
        "category": "Availability",
        "severity": "3",
        "source": "scoped-ticket-watch",
        "operationalData": {
            "/aws/dedup": {
                "type": "SearchableString",
                "value": "{\"dedupString\":\"<ticket>\"}",
            },
        },
    });
    given_rule(
        &router,
        case,
        "scoped-ticket-opsitems",
        &json!({ "source": [SOURCE], "detail-type": [DETAIL_TYPE] }),
        json!([{
            "Id": "opsitem",
            "Arn": &ops_item_arn,
            "RoleArn": &role,
            "DeadLetterConfig": { "Arn": &dead_arn },
            "RetryPolicy": { "MaximumRetryAttempts": 0 },
            "InputTransformer": {
                "InputPathsMap": { "ticket": "$.detail.ticket" },
                "InputTemplate": template.to_string(),
            },
        }]),
    )
    .await;
    publish(&router, case, "t-7").await;

    let described = json!({
        "OpsItemFilters": [{
            "Key": "Source",
            "Values": ["scoped-ticket-watch"],
            "Operator": "Equal",
        }],
    });
    let deadline = Instant::now() + DEADLINE;
    let items = loop {
        let answer = ssm(&router, case, "DescribeOpsItems", &described).await;
        let held = answer["OpsItemSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if !held.is_empty() {
            break held;
        }
        let refused: Vec<String> = drain(&router, case, &dead_url)
            .await
            .iter()
            .map(|letter| {
                format!(
                    "{:?}/{:?}",
                    attribute(letter, "ERROR_CODE"),
                    attribute(letter, "ERROR_MESSAGE")
                        .map(|held| held.chars().take(120).collect::<String>())
                )
            })
            .collect();
        assert!(
            refused.is_empty(),
            "case {case:?}: expected the ingress target to open its item, dead-lettered \
             {refused:?}"
        );
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected one OpsItem within {DEADLINE:?}, got {answer}"
        );
        tokio::task::yield_now().await;
    };
    assert_eq!(
        items.len(),
        1,
        "case {case:?}: expected exactly one OpsItem for the one firing, got {items:?}"
    );
    let item = &items[0];
    assert_eq!(
        item["Title"], json!("Ticket t-7"),
        "case {case:?}: expected the title the target's input stated, got {item}"
    );
    assert_eq!(
        item["Severity"], json!("3"),
        "case {case:?}: expected the severity the target's input stated, got {item}"
    );
    assert_eq!(
        item["Category"], json!("Availability"),
        "case {case:?}: expected the category the target's input stated, got {item}"
    );
    let letters = drain(&router, case, &dead_url).await;
    assert!(
        letters.is_empty(),
        "case {case:?}: a delivery that was made parks nothing, got {letters:?}"
    );
}

/// RULE 4: a target addressing the OpsCenter ingress opens ONE OpsItem per matched event from
/// what the target receives, so the dedup string that input states decides how many items a
/// run of firings leaves behind.
#[tokio::test]
async fn an_opsitem_target_opens_one_item_per_dedup_string() {
    let case = "one OpsItem per dedup string";
    let router = build_router();
    let severity = "2";
    let ops_item_arn = ssm_arn(&format!("opsitem:{severity}"));
    let role = given_role(
        &router,
        case,
        "events-opens-opsitems",
        CREATE_OPS_ITEM_ACTION,
        "*",
    )
    .await;
    // (the row, the item's `Source`, the dedup string the input states, the template the
    // target reshapes the event into)
    //
    // The rows differ along the SPELLING the input states the call's members in: the one the
    // model uses and the one OpsCenter's own published event uses for the same members — a
    // name is the same member either way, so each target opens the items its input states.
    let rows: [(&str, &str, &str, Value); 2] = [
        (
            "an input in the spelling the model uses",
            "ticket-watch",
            "<ticket>",
            json!({
                "Title": "Ticket <ticket>",
                "Source": "ticket-watch",
                "Description": "Opened by the rule for ticket <ticket>.",
                "OperationalData": {
                    "/aws/dedup": {
                        "Value": "{\"dedupString\":\"<ticket>\"}",
                        "Type": "SearchableString",
                    },
                },
            }),
        ),
        (
            "an input in the spelling the published event uses",
            "ticket-watch-events",
            "event-<ticket>",
            json!({
                "title": "Ticket <ticket>",
                "source": "ticket-watch-events",
                "description": "Opened by the rule for ticket <ticket>.",
                "operational-data": {
                    "/aws/dedup": {
                        "value": "{\"dedupString\":\"event-<ticket>\"}",
                        "type": "SearchableString",
                    },
                },
            }),
        ),
    ];
    let targets: Vec<Value> = rows
        .iter()
        .enumerate()
        .map(|(position, (_, _, _, template))| {
            json!({
                "Id": format!("opsitem-{position}"),
                "Arn": &ops_item_arn,
                "RoleArn": &role,
                "InputTransformer": {
                    "InputPathsMap": { "ticket": "$.detail.ticket" },
                    "InputTemplate": template.to_string(),
                },
            })
        })
        .collect();
    given_rule(
        &router,
        case,
        "ticket-opsitems",
        &json!({ "source": [SOURCE], "detail-type": [DETAIL_TYPE] }),
        json!(targets),
    )
    .await;

    // Two firings for ONE ticket and one for another: the first opens an item, the second
    // deduplicates against the item still open under the same string, and the third opens a
    // second item — per target, because each states its own dedup string.
    for ticket in ["t-1", "t-1", "t-2"] {
        publish(&router, case, ticket).await;
    }

    for (row, item_source, _, _) in rows {
        let case = &format!("{case}: {row}");
        let described = |source: &'static str| {
            json!({
                "OpsItemFilters": [{
                    "Key": "Source",
                    "Values": [source],
                    "Operator": "Equal",
                }],
            })
        };
        let deadline = Instant::now() + DEADLINE;
        let items = loop {
            let answer = ssm(&router, case, "DescribeOpsItems", &described(item_source)).await;
            let held = answer["OpsItemSummaries"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            if held.len() >= 2 {
                break held;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected one OpsItem per distinct dedup string within \
                 {DEADLINE:?}, got {answer}"
            );
            tokio::task::yield_now().await;
        };
        // Looked at again for as long as a third item would have taken to appear, so the
        // deduplicated firing is shown to have opened nothing.
        let quiet_until = Instant::now() + QUIET_WINDOW;
        let mut items = items;
        while Instant::now() < quiet_until {
            let answer = ssm(&router, case, "DescribeOpsItems", &described(item_source)).await;
            items = answer["OpsItemSummaries"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            tokio::task::yield_now().await;
        }
        assert_eq!(
            items.len(),
            2,
            "case {case:?}: expected one OpsItem per distinct dedup string and no more, got \
             {items:?}"
        );
        let titles: BTreeMap<String, String> = items
            .iter()
            .map(|item| {
                (
                    item["Title"].as_str().unwrap_or_default().to_string(),
                    item["Severity"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        assert_eq!(
            titles.keys().cloned().collect::<Vec<String>>(),
            vec!["Ticket t-1".to_string(), "Ticket t-2".to_string()],
            "case {case:?}: expected the titles the target's input stated, got {items:?}"
        );
        for (title, held) in &titles {
            assert_eq!(
                held, severity,
                "case {case:?}: expected the item {title:?} to carry the severity the target's \
                 ARN names, got {items:?}"
            );
        }
        // The principal each create was MADE as: a session of the role the target names,
        // which is what attributes the item to the rule's target rather than to this
        // emulator.
        let session_prefix =
            format!("arn:aws:sts::{ACCOUNT}:assumed-role/events-opens-opsitems/");
        for item in &items {
            assert!(
                item["CreatedBy"]
                    .as_str()
                    .is_some_and(|held| held.starts_with(&session_prefix)),
                "case {case:?}: expected the item to be attributed to a session of the \
                 target's role ({session_prefix:?}), got {item}"
            );
        }
    }
}
