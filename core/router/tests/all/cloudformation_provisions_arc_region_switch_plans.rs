// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares an `AWS::ARCRegionSwitch::Plan` deploys: the Region
//! switch plan is created through ARC Region Switch's own API, that service's own `GetPlan`
//! answers what the template asked for, the stack publishes the ARN that service minted,
//! deleting the stack takes the plan away — and a declaration ARC REFUSES fails the resource
//! with its own refusal and rolls the stack back.
//!
//! RULE: **a resource type AWS publishes is one a template may declare, and a declaration of it
//! is deployed by calling the service that OWNS the type — so what a client reads back from
//! that service is what the template declared, what the stack publishes is the identity that
//! service minted, what the stack's deletion removes is what it created, and what that service
//! refuses is a FAILED RESOURCE rather than a template-format error.** Two crates have to agree
//! for that to hold (CloudFormation submits the template and makes the calls, ARC Region Switch
//! serves them), so the suite lives here: a crate-local test can only ever see one side of it.
//!
//! The rows differ along what the rule generalises over: which optional properties the
//! declaration states (none beyond the required set, the whole set), which recovery approach it
//! asks for (both traffic-shifting members of the enum), how many steps and workflows the plan
//! carries, the template spelling (JSON and block YAML), and how many plans one body declares.
//!
//! The refusal rows differ along the CLASS of declaration ARC Region Switch refuses: a Region
//! pair naming one Region twice (over several pairs, and with and without the optional
//! properties beside it), a name outside the pattern a plan's name takes, and a recovery
//! approach outside the enum its model declares. Each must carry that service's own sentence, the
//! diagnostic its SDK appends to the exception it raises, and the `HandlerErrorCode` class this
//! type's provider files a refused request under.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state::DUPLICATE_REGIONS_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{elements, form_encode, opt_element, outputs_of};

/// The Region every request here is signed for, and so the Region the stacks belong to.
const REGION: &str = "us-east-1";

/// The resource type under test, spelled as AWS's own resource-type reference publishes it (the
/// middle segment is that service model's `awsService.cloudFormationName`).
const PLAN_TYPE: &str = "AWS::ARCRegionSwitch::Plan";

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The statuses a stack operation settles in, and the suffix one still running carries.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";
const IN_PROGRESS_SUFFIX: &str = "_IN_PROGRESS";

/// How long a wait for a stack to reach a terminal status runs before the case fails, and how
/// often it looks again.
///
/// Generous: a stack's deployment makes further requests of this emulator, each with the span
/// the clock owes it, so the budget is far above anything that flow takes even on a host
/// running the whole workspace at once. Nothing is waited OUT — every wait looks again until
/// the condition holds.
const STACK_BUDGET: Duration = Duration::from_secs(120);
const LOOK: Duration = Duration::from_millis(25);

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_arcregionswitch_arcregionswitch::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`, which is what
/// routes the request; the signature is never checked, since this router runs with request
/// authentication off.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (name, value) in members {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one ARC Region Switch operation over the awsJson1_0 wire its model declares, which an
/// SDK addresses by `X-Amz-Target: ArcRegionSwitch.<Operation>` on `POST /`.
async fn arc(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let host = format!("arc-region-switch.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", &host)
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("ArcRegionSwitch.{operation}"))
        .header("authorization", authorization("arc-region-switch"))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, answered)
}

/// The plan ARC Region Switch reports for one ARN, with the HTTP status of the read beside it.
async fn plan_of(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    let (status, body) = arc(router, "GetPlan", &json!({ "arn": arn })).await;
    let plan = body.get("plan").cloned().unwrap_or(Value::Null);
    (status, plan)
}

/// Every plan ARC Region Switch holds for this account, in the order its own listing answers
/// them — read from that service rather than from CloudFormation's record of what it created.
async fn held_plan_arns(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = arc(router, "ListPlans", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListPlans must answer 200, got {status} with {body}"
    );
    body.get("plans")
        .and_then(Value::as_array)
        .map(|plans| {
            plans
                .iter()
                .filter_map(|plan| plan.get("arn").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The tags ARC Region Switch holds on one plan, as the key-to-value map a client reads them as.
async fn plan_tags(router: &MultiServiceRouter, case: &str, arn: &str) -> BTreeMap<String, String> {
    let (status, body) = arc(router, "ListTagsForResource", &json!({ "arn": arn })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListTagsForResource must answer 200, got {status} with {body}"
    );
    body.get("resourceTags")
        .and_then(Value::as_object)
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Submit a template and read the stack until it reports a status that is no longer in progress,
/// answering `(StackStatus, the whole DescribeStacks answer)`.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
) -> (String, String) {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack({stack}) — {PLAN_TYPE} is a type a \
         template may declare — got {status} with {body}"
    );
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected the declared type to be recognised, got {body}"
    );
    settled(router, case, stack).await
}

/// Read one stack until it reports a status that is no longer in progress.
async fn settled(router: &MultiServiceRouter, case: &str, stack: &str) -> (String, String) {
    let started = Instant::now();
    loop {
        let (status, described) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks({stack}), got {status} with \
             {described}"
        );
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reported.ends_with(IN_PROGRESS_SUFFIX) {
            return (reported, described);
        }
        assert!(
            started.elapsed() < STACK_BUDGET,
            "case {case:?}: the deployment of {stack} never settled; last status {reported:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Delete one stack and read it until its deletion has settled, answering the status it settled
/// in — `DELETE_COMPLETE` for a stack CloudFormation no longer holds, which `DescribeStacks` by
/// NAME stops answering for, so a stack that has gone reports as deleted.
async fn deleted(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let (status, body) = cloudformation(router, "DeleteStack", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack({stack}), got {status} with {body}"
    );
    let started = Instant::now();
    loop {
        let (status, described) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        if status != 200 {
            return DELETE_COMPLETE.to_string();
        }
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reported.ends_with(IN_PROGRESS_SUFFIX) {
            return reported;
        }
        assert!(
            started.elapsed() < STACK_BUDGET,
            "case {case:?}: the deletion of {stack} never settled; last status {reported:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Every `ResourceStatusReason` one stack's event stream carries, which is where the refusal an
/// owning service answered a resource with is recorded.
async fn failure_reasons(router: &MultiServiceRouter, case: &str, stack: &str) -> Vec<String> {
    let (status, body) =
        cloudformation(router, "DescribeStackEvents", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackEvents({stack}), got {status} with \
         {body}"
    );
    elements(&body, "ResourceStatusReason")
}

/// The execution role every row's plan names: an IAM role ARN, which is the form
/// `IamRoleArn`'s own pattern fixes (`^arn:aws[a-zA-Z0-9-]*:iam::[0-9]{12}:role/.+$`).
fn execution_role() -> String {
    format!(
        "arn:aws:iam::{}:role/ArcRegionSwitchStackRole",
        engine::emulator_account_id()
    )
}

/// One workflow as a TEMPLATE spells it: the API's own members with each initial letter
/// upper-cased, which is how a resource type publishes them.
///
/// Source for the members: `smithy_query(query="shape",shape="Workflow,Step")` on the ARC Region
/// Switch model, whose members are these property names with their initial letters lower-cased;
/// a manual-approval block is the `ExecutionApprovalConfig` of an `ExecutionBlockConfiguration`
/// the same way.
fn workflow(action: &str, steps: &[&str]) -> Value {
    let steps: Vec<Value> = steps
        .iter()
        .map(|name| {
            json!({
                "Name": name,
                "ExecutionBlockType": "ManualApproval",
                "ExecutionBlockConfiguration": {
                    "ExecutionApprovalConfig": {
                        "ApprovalRole": approval_role(),
                        "TimeoutMinutes": 60,
                    },
                },
            })
        })
        .collect();
    json!({
        "WorkflowTargetAction": action,
        "WorkflowDescription": format!("the {action} workflow"),
        "Steps": steps,
    })
}

/// The name a row's alarm map keys its one alarm by: the caller's OWN name for it, which a
/// trigger's `AssociatedAlarmName` references — so it is not a modelled member name and nothing
/// may re-case it.
const ALARM_NAME: &str = "ApplicationHealthAlarm";

/// One row of the deploy table: what the declaration states, and what the plan must therefore
/// carry once the stack has completed.
struct Row {
    case: &'static str,
    stack: &'static str,
    plan: &'static str,
    /// The recovery approach the declaration asks for, which is one of the two the enum admits.
    approach: &'static str,
    /// How many workflows the plan carries, and how many steps each of them has.
    workflows: usize,
    steps: usize,
    /// Whether the declaration states every optional property the type publishes beside the
    /// required set.
    states_optional: bool,
    /// Whether the body is written in YAML rather than JSON.
    yaml: bool,
}

/// The deploy table.
const ROWS: &[Row] = &[
    Row {
        case: "the required set alone",
        stack: "arc-region-switch-required",
        plan: "RequiredOnlyPlan",
        approach: "activePassive",
        workflows: 1,
        steps: 1,
        states_optional: false,
        yaml: false,
    },
    Row {
        case: "every optional property the type publishes, active/active",
        stack: "arc-region-switch-full",
        plan: "FullPlan",
        approach: "activeActive",
        workflows: 2,
        steps: 3,
        states_optional: true,
        yaml: false,
    },
    Row {
        case: "the block YAML spelling, required set alone",
        stack: "arc-region-switch-yaml",
        plan: "YamlPlan",
        approach: "activePassive",
        workflows: 1,
        steps: 2,
        states_optional: false,
        yaml: true,
    },
];

/// The two Regions a row's plan switches between: two DIFFERENT Regions, which is what a plan
/// describes a switch between.
const PLAN_REGIONS: [&str; 2] = ["us-east-1", "us-west-2"];

/// The actions a row's workflows target, and the names its steps take: the first `workflows` and
/// `steps` of each, so a row states how many of them its plan carries.
///
/// `WorkflowTargetAction` is an enum of `activate | deactivate | postRecovery`
/// (`smithy_query(query="shape",shape="WorkflowTargetAction")` on the ARC Region Switch model);
/// the two traffic-shifting ones are what a row's workflows target.
const WORKFLOW_ACTIONS: [&str; 2] = ["activate", "deactivate"];
const STEP_NAMES: [&str; 3] = ["approve-shift", "approve-scale", "approve-drain"];

/// The properties one row declares, as a template states them.
fn plan_properties(row: &Row) -> Value {
    let workflows: Vec<Value> = WORKFLOW_ACTIONS
        .iter()
        .take(row.workflows)
        .map(|action| {
            let steps: Vec<&str> = STEP_NAMES.into_iter().take(row.steps).collect();
            workflow(action, &steps)
        })
        .collect();
    let mut properties = json!({
        "Name": row.plan,
        "Regions": PLAN_REGIONS,
        "RecoveryApproach": row.approach,
        "ExecutionRole": execution_role(),
        "Workflows": workflows,
    });
    if !row.states_optional {
        return properties;
    }
    properties["Description"] = json!(format!("the {} plan", row.plan));
    properties["PrimaryRegion"] = json!(PLAN_REGIONS[0]);
    properties["RecoveryTimeObjectiveMinutes"] = json!(45);
    properties["ServiceQuotaChecksEnabled"] = json!(true);
    properties["AssociatedAlarms"] = json!({
        ALARM_NAME: {
            "ResourceIdentifier": format!(
                "arn:aws:cloudwatch:{REGION}:{}:alarm:application-health",
                engine::emulator_account_id()
            ),
            "AlarmType": "applicationHealth",
        },
    });
    properties["Tags"] = json!({ "team": "resilience" });
    properties
}

/// The template one row deploys, in the spelling the row asks for: the plan's declaration, with
/// every return value the type publishes read back through `Outputs`.
fn plan_template(row: &Row) -> String {
    if row.yaml {
        return yaml_plan_template(row);
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": { "Plan": { "Type": PLAN_TYPE, "Properties": plan_properties(row) } },
        "Outputs": {
            "PlanRef": { "Value": { "Ref": "Plan" } },
            "PlanArn": { "Value": { "Fn::GetAtt": ["Plan", "Arn"] } },
            "PlanOwner": { "Value": { "Fn::GetAtt": ["Plan", "Owner"] } },
            "PlanVersion": { "Value": { "Fn::GetAtt": ["Plan", "Version"] } },
        },
    })
    .to_string()
}

/// The role a manual-approval step names.
fn approval_role() -> String {
    format!(
        "arn:aws:iam::{}:role/ArcApprover",
        engine::emulator_account_id()
    )
}

/// The same stack written in BLOCK YAML, with the short-form intrinsics a YAML body states a
/// `Ref` and a `Fn::GetAtt` with: the body a client writes by hand, which the template reader has
/// to accept as the JSON one beside it. A YAML row states the required set alone, so the whole
/// body is written out here rather than interpolated as a flow mapping.
fn yaml_plan_template(row: &Row) -> String {
    let mut body = format!(
        "\
AWSTemplateFormatVersion: '2010-09-09'
Resources:
  Plan:
    Type: {PLAN_TYPE}
    Properties:
      Name: {}
      RecoveryApproach: {}
      ExecutionRole: {}
      Regions:
        - {}
        - {}
      Workflows:
",
        row.plan,
        row.approach,
        execution_role(),
        PLAN_REGIONS[0],
        PLAN_REGIONS[1],
    );
    for action in WORKFLOW_ACTIONS.iter().take(row.workflows) {
        body.push_str(&format!(
            "        - WorkflowTargetAction: {action}\n          \
             WorkflowDescription: the {action} workflow\n          Steps:\n"
        ));
        for step in STEP_NAMES.iter().take(row.steps) {
            body.push_str(&format!(
                "            - Name: {step}\n              \
                 ExecutionBlockType: ManualApproval\n              \
                 ExecutionBlockConfiguration:\n                \
                 ExecutionApprovalConfig:\n                  ApprovalRole: {}\n                  \
                 TimeoutMinutes: 60\n",
                approval_role()
            ));
        }
    }
    body.push_str(
        "\
Outputs:
  PlanRef:
    Value: !Ref Plan
  PlanArn:
    Value: !GetAtt Plan.Arn
  PlanOwner:
    Value: !GetAtt Plan.Owner
  PlanVersion:
    Value: !GetAtt Plan.Version
",
    );
    body
}

#[tokio::test]
async fn a_deployed_stack_creates_the_plan_arc_region_switch_reports() {
    for row in ROWS {
        let router = build_router();
        let case = row.case;

        // Before the stack: ARC Region Switch holds no plan at all, so what it reports
        // afterwards is what the deployment created rather than something already there.
        assert!(
            held_plan_arns(&router, case).await.is_empty(),
            "case {case:?}: the account must start with no Region switch plan"
        );

        let (status, described) = deployed(&router, case, row.stack, &plan_template(row)).await;
        assert_eq!(
            status, CREATE_COMPLETE,
            "case {case:?}: expected the create to complete, got {described}"
        );

        // The identity the stack publishes is the ARN that service MINTED: `Ref` and the type's
        // own `Arn` attribute carry one string, and that string is the ARN ARC Region Switch
        // itself lists the plan under.
        let outputs: BTreeMap<String, String> = outputs_of(&described);
        let arn = outputs
            .get("PlanRef")
            .unwrap_or_else(|| panic!("case {case:?}: no PlanRef output in {described}"))
            .clone();
        assert_eq!(
            outputs.get("PlanArn"),
            Some(&arn),
            "case {case:?}: expected Ref and Fn::GetAtt Arn to carry one string, got {outputs:?}"
        );
        assert_eq!(
            held_plan_arns(&router, case).await,
            vec![arn.clone()],
            "case {case:?}: expected the plan the stack published to be the one that service \
             holds"
        );
        let account = engine::emulator_account_id().to_string();
        let expected_prefix = format!("arn:aws:arc-region-switch::{account}:plan/{}:", row.plan);
        assert!(
            arn.starts_with(&expected_prefix),
            "case {case:?}: expected the published identity to be the plan ARN that service \
             mints, got {arn:?}"
        );
        assert_eq!(
            outputs.get("PlanOwner"),
            Some(&account),
            "case {case:?}: expected the account that owns the plan, got {outputs:?}"
        );
        assert!(
            outputs
                .get("PlanVersion")
                .is_some_and(|version| !version.is_empty()),
            "case {case:?}: expected the version that service holds the plan at, got {outputs:?}"
        );

        // What that service itself reports for the plan is what the template declared.
        let (read, plan) = plan_of(&router, &arn).await;
        assert_eq!(
            read, 200,
            "case {case:?}: GetPlan({arn}) must answer 200, got {read} with {plan}"
        );
        assert_eq!(
            plan.get("name").and_then(Value::as_str),
            Some(row.plan),
            "case {case:?}: expected the declared name, got {plan}"
        );
        assert_eq!(
            plan.get("recoveryApproach").and_then(Value::as_str),
            Some(row.approach),
            "case {case:?}: expected the declared recovery approach, got {plan}"
        );
        assert_eq!(
            plan.get("regions").and_then(Value::as_array).map(|regions| {
                regions
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<&str>>()
            }),
            Some(PLAN_REGIONS.to_vec()),
            "case {case:?}: expected the declared Region pair, got {plan}"
        );
        assert_eq!(
            plan.get("executionRole").and_then(Value::as_str),
            Some(execution_role().as_str()),
            "case {case:?}: expected the declared execution role, got {plan}"
        );
        // The whole workflow document reaches that service, down to the steps inside it: a plan
        // created with fewer steps than its declaration asked for is the shallow success this
        // rule rules out.
        let workflows = plan
            .get("workflows")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: no workflows in {plan}"));
        assert_eq!(
            workflows.len(),
            row.workflows,
            "case {case:?}: expected the declared workflow count, got {plan}"
        );
        for workflow in workflows {
            assert_eq!(
                workflow
                    .get("steps")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or_default(),
                row.steps,
                "case {case:?}: expected the declared step count, got {workflow}"
            );
        }

        if row.states_optional {
            assert_eq!(
                plan.get("description").and_then(Value::as_str),
                Some(format!("the {} plan", row.plan).as_str()),
                "case {case:?}: expected the declared description, got {plan}"
            );
            assert_eq!(
                plan.get("primaryRegion").and_then(Value::as_str),
                Some(PLAN_REGIONS[0]),
                "case {case:?}: expected the declared primary Region, got {plan}"
            );
            assert_eq!(
                plan.get("recoveryTimeObjectiveMinutes").and_then(Value::as_i64),
                Some(45),
                "case {case:?}: expected the declared recovery time objective, got {plan}"
            );
            assert_eq!(
                plan.get("serviceQuotaChecksEnabled").and_then(Value::as_bool),
                Some(true),
                "case {case:?}: expected the declared quota-check posture, got {plan}"
            );
            // The alarm map's KEY is the caller's own name for the alarm — what a trigger's
            // `AssociatedAlarmName` references — so it reaches that service exactly as declared
            // while the alarm's own members are the API's.
            let alarm = plan
                .get("associatedAlarms")
                .and_then(|alarms| alarms.get(ALARM_NAME))
                .unwrap_or_else(|| panic!("case {case:?}: no {ALARM_NAME} alarm in {plan}"));
            assert_eq!(
                alarm.get("alarmType").and_then(Value::as_str),
                Some("applicationHealth"),
                "case {case:?}: expected the declared alarm type, got {alarm}"
            );

            // The plan carries the declaration's own tags and the three CloudFormation records
            // on every resource it provisions.
            let tags = plan_tags(&router, case, &arn).await;
            assert_eq!(
                tags.get("team").map(String::as_str),
                Some("resilience"),
                "case {case:?}: expected the declared tag, got {tags:?}"
            );
            for provenance in [
                "aws:cloudformation:stack-name",
                "aws:cloudformation:stack-id",
                "aws:cloudformation:logical-id",
            ] {
                assert!(
                    tags.get(provenance).is_some_and(|value| !value.is_empty()),
                    "case {case:?}: expected the {provenance} tag on the plan, got {tags:?}"
                );
            }
            assert_eq!(
                tags.get("aws:cloudformation:logical-id").map(String::as_str),
                Some("Plan"),
                "case {case:?}: expected the resource's own logical id recorded, got {tags:?}"
            );
        }

        // Deleting the stack takes the plan away: the ARN the stack published resolves to
        // nothing afterwards, and that service holds no plan for the account.
        let deletion = deleted(&router, case, row.stack).await;
        assert_eq!(
            deletion, DELETE_COMPLETE,
            "case {case:?}: expected the stack's deletion to complete, got {deletion:?}"
        );
        let (read, gone) = plan_of(&router, &arn).await;
        assert_eq!(
            read, 404,
            "case {case:?}: expected the deleted plan to resolve to nothing, got {read} with \
             {gone}"
        );
        assert!(
            held_plan_arns(&router, case).await.is_empty(),
            "case {case:?}: expected the stack's deletion to leave no plan behind"
        );
    }
}

#[tokio::test]
async fn one_body_declaring_two_plans_creates_both() {
    // How many plans one body declares is one of the things the rule generalises over: each
    // declaration is deployed by its own call, so a body declaring two plans leaves that service
    // holding two — each under the identity it minted for that one.
    let router = build_router();
    let case = "two plans in one body";
    let first = Row {
        case,
        stack: "arc-region-switch-pair",
        plan: "PairFirstPlan",
        approach: "activePassive",
        workflows: 1,
        steps: 1,
        states_optional: false,
        yaml: false,
    };
    let second = Row {
        plan: "PairSecondPlan",
        approach: "activeActive",
        workflows: 2,
        steps: 2,
        ..first
    };
    let template = json!({
        "Resources": {
            "First": { "Type": PLAN_TYPE, "Properties": plan_properties(&first) },
            "Second": { "Type": PLAN_TYPE, "Properties": plan_properties(&second) },
        },
        "Outputs": {
            "FirstRef": { "Value": { "Ref": "First" } },
            "SecondRef": { "Value": { "Ref": "Second" } },
        },
    })
    .to_string();

    let (status, described) = deployed(&router, case, first.stack, &template).await;
    assert_eq!(
        status, CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {described}"
    );
    let outputs: BTreeMap<String, String> = outputs_of(&described);
    let mut published: Vec<String> = ["FirstRef", "SecondRef"]
        .into_iter()
        .map(|key| {
            outputs
                .get(key)
                .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {described}"))
                .clone()
        })
        .collect();
    published.sort();
    assert_ne!(
        published[0], published[1],
        "case {case:?}: expected two plans to carry two identities, got {published:?}"
    );
    let mut held = held_plan_arns(&router, case).await;
    held.sort();
    assert_eq!(
        held, published,
        "case {case:?}: expected that service to hold exactly the plans the stack published"
    );

    let deletion = deleted(&router, case, first.stack).await;
    assert_eq!(
        deletion, DELETE_COMPLETE,
        "case {case:?}: expected the stack's deletion to complete, got {deletion:?}"
    );
    assert!(
        held_plan_arns(&router, case).await.is_empty(),
        "case {case:?}: expected the stack's deletion to remove both plans"
    );
}

/// One row of the refusal table: a declaration ARC Region Switch refuses, the class of value
/// that makes it one, and — where that service's refusal is a sentence of its own rather than a
/// boundary check — the text the failed resource's recorded reason must carry.
struct Refused {
    case: &'static str,
    stack: &'static str,
    properties: fn() -> Value,
    /// Text the failed resource's recorded reason must carry, which is that service's own.
    quoted: Option<&'static str>,
}

/// The head of the diagnostic ARC Region Switch's own SDK appends to the message of the
/// exception it raises for a refused call: the SDK's name for the service and the status it
/// answered.
const SDK_DIAGNOSTIC_OPENS: &str =
    " (Service: ArcRegionSwitch, Status Code: 400, Request ID: ";

/// The `HandlerErrorCode` class this type's provider files a refusal of the REQUEST under: the
/// plugin's class for a service that failed, which is what it reports an exception it has no
/// mapping for under.
const REFUSED_REQUEST_CLASS: &str = "HandlerErrorCode: GeneralServiceException)";

/// The declarations ARC Region Switch refuses. Each must fail the RESOURCE and roll the stack
/// back carrying that service's own refusal — never the template-format error a type
/// CloudFormation does not know is refused with, and never a stack that completed while nothing
/// was created.
///
/// The first three rows are the DUPLICATE-REGION class, which the service answers with one fixed
/// sentence whatever Region is named twice: the rows differ along which Region the pair repeats
/// and whether the declaration states the optional properties beside it. The last two are other
/// classes of value that service refuses — a name outside the pattern a plan's name takes and a
/// recovery approach outside the enum its model declares — where what is pinned is that the
/// RESOURCE failed and nothing was created.
const REFUSED: &[Refused] = &[
    Refused {
        case: "a Region pair repeating the first Region",
        stack: "arc-region-switch-duplicate-first",
        properties: || refused_properties(false, |properties| {
            properties["Regions"] = json!([PLAN_REGIONS[0], PLAN_REGIONS[0]]);
        }),
        quoted: Some(DUPLICATE_REGIONS_MESSAGE),
    },
    Refused {
        case: "a Region pair repeating the second Region",
        stack: "arc-region-switch-duplicate-second",
        properties: || refused_properties(false, |properties| {
            properties["Regions"] = json!([PLAN_REGIONS[1], PLAN_REGIONS[1]]);
        }),
        quoted: Some(DUPLICATE_REGIONS_MESSAGE),
    },
    Refused {
        case: "a duplicated pair beside every optional property",
        stack: "arc-region-switch-duplicate-full",
        properties: || refused_properties(true, |properties| {
            properties["Regions"] = json!(["eu-west-1", "eu-west-1"]);
            properties["PrimaryRegion"] = json!("eu-west-1");
        }),
        quoted: Some(DUPLICATE_REGIONS_MESSAGE),
    },
    Refused {
        case: "a plan name outside the pattern a plan's name takes",
        stack: "arc-region-switch-bad-name",
        properties: || refused_properties(false, |properties| {
            properties["Name"] = json!("not a plan name");
        }),
        quoted: None,
    },
    Refused {
        case: "a recovery approach outside the enum the model declares",
        stack: "arc-region-switch-bad-approach",
        properties: || refused_properties(false, |properties| {
            properties["RecoveryApproach"] = json!("activeStandby");
        }),
        quoted: None,
    },
];

/// The properties of a refused row: the deploy table's own document, with the one value the row
/// breaks written over it.
fn refused_properties(states_optional: bool, break_one: fn(&mut Value)) -> Value {
    let mut properties = plan_properties(&Row {
        case: "refused",
        stack: "refused",
        plan: "RefusedPlan",
        approach: "activePassive",
        workflows: 1,
        steps: 1,
        states_optional,
        yaml: false,
    });
    break_one(&mut properties);
    properties
}

#[tokio::test]
async fn a_declaration_arc_region_switch_refuses_rolls_the_stack_back() {
    for row in REFUSED {
        let router = build_router();
        let case = row.case;
        let template = json!({
            "Resources": {
                "Plan": { "Type": PLAN_TYPE, "Properties": (row.properties)() },
            },
            "Outputs": { "PlanRef": { "Value": { "Ref": "Plan" } } },
        })
        .to_string();

        let (status, described) = deployed(&router, case, row.stack, &template).await;
        assert_eq!(
            status, ROLLBACK_COMPLETE,
            "case {case:?}: expected the failed create to be rolled back rather than report a \
             plan nothing created, got {described}"
        );
        assert!(
            outputs_of(&described).is_empty(),
            "case {case:?}: expected no output for a resource nothing created, got {described}"
        );

        // The resource's recorded reason is that SERVICE's refusal, not a template-format error:
        // its own sentence, the diagnostic its SDK appends to the exception it raises, and the
        // class this type's provider files a refused request under.
        let reasons = failure_reasons(&router, case, row.stack).await;
        assert!(
            !reasons
                .iter()
                .any(|reason| reason.contains(UNRECOGNIZED_TYPES)),
            "case {case:?}: expected the declared type to be recognised, got {reasons:?}"
        );
        let refusal = reasons
            .iter()
            .find(|reason| reason.contains(SDK_DIAGNOSTIC_OPENS))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a reason carrying {SDK_DIAGNOSTIC_OPENS:?}, got \
                     {reasons:?}"
                )
            });
        assert!(
            refusal.contains(REFUSED_REQUEST_CLASS),
            "case {case:?}: expected the refusal filed under {REFUSED_REQUEST_CLASS:?}, got \
             {refusal:?}"
        );
        if let Some(quoted) = row.quoted {
            let quoted = quoted.trim();
            assert!(
                refusal.contains(quoted),
                "case {case:?}: expected a recorded reason carrying {quoted:?}, got {refusal:?}"
            );
        }

        // And nothing was left behind: the account holds no plan.
        assert!(
            held_plan_arns(&router, case).await.is_empty(),
            "case {case:?}: expected a refused declaration to create no plan"
        );
    }
}
