// SPDX-License-Identifier: CC0-1.0

//! A stack that composes an object store, the identities that run it, an inline-source function
//! and a workflow — the shape a cross-service pipeline is deployed in — end to end over the
//! awsQuery wire with every owning service mounted beside CloudFormation on one engine.
//!
//! RULE: a well-formed template is deployed by calling the service that OWNS each declared
//! resource, so a stack composing `AWS::S3::Bucket`, `AWS::IAM::Role` (with inline `Policies`),
//! `AWS::Lambda::Function` (with `Code.ZipFile`), `AWS::Lambda::Permission` and
//! `AWS::StepFunctions::StateMachine` settles at `CREATE_COMPLETE` with every declared output
//! populated, and every identifier it publishes resolves in the service that holds the resource —
//! never at a rollback, which is what a create whose resources could not be made ends in.
//!
//! That terminal status is the whole contract of a deploy step: a client reads the pipeline's
//! handles (the bucket's name, the function's name and ARN, the execution role's name, the state
//! machine's ARN) out of the stack's outputs and exercises the estate through them, so a stack
//! that rolls back leaves nothing downstream of the deploy to exercise at all and reports no
//! outputs to reach it by.
//!
//! The rows differ along what the rule generalises over: WHICH of those types the template
//! composes and in which dependency direction (a workflow whose task is the function, against a
//! function carrying the workflow's ARN in its environment, against no workflow at all and a
//! bucket whose `NotificationConfiguration` targets the function through an
//! `AWS::Lambda::Permission`), whether the identities and the function carry DECLARED names or are
//! left for CloudFormation to name, and the function's runtime family. Every expected value is
//! read back out of the owning service's own wire — Amazon S3, IAM, AWS Lambda and AWS Step
//! Functions — rather than out of the CloudFormation answer under test.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router, settled_stack, stack_event_reasons, xml_text, REGION,
};
use crate::hotswapped_function_code::lambda;
use crate::iam_identity_resources::xml_policy_document;
use crate::stack_declared_function_identity::get_function;
use crate::stack_lifecycle::{acknowledging_iam, iam, output_value};
use crate::stack_resource_provisioning::s3;
use crate::step_functions_state_machine_replacement::sfn_json;
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The logical ids every row's template declares its resources under.
const BUCKET_ID: &str = "DataBucket";
const FUNCTION_ROLE_ID: &str = "FunctionRole";
const FUNCTION_ID: &str = "PipelineFunction";
const PERMISSION_ID: &str = "InvokePermission";
const WORKFLOW_ROLE_ID: &str = "WorkflowRole";
const WORKFLOW_ID: &str = "Workflow";

/// The output keys every row publishes, and the two more a row with a workflow publishes.
const BUCKET_NAME: &str = "BucketName";
const FUNCTION_NAME: &str = "FunctionName";
const FUNCTION_ARN: &str = "FunctionArn";
const FUNCTION_ROLE_NAME: &str = "LambdaRoleName";
const FUNCTION_ROLE_ARN: &str = "LambdaRoleArn";
const WORKFLOW_ROLE_ARN: &str = "StateMachineRoleArn";
const STATE_MACHINE_ARN: &str = "StateMachineArn";

/// The inline policies each role is declared with, by the name the declaration gives them.
const FUNCTION_POLICY: &str = "reads-the-bucket";
const WORKFLOW_POLICY: &str = "invokes-the-function";

/// The function's source, stated in the template itself: what is under test is the estate the
/// declaration builds, so the source only has to be a function.
const HANDLER_SOURCE: &str = "def handler(event, context):\n    return {}\n";
const NODE_HANDLER_SOURCE: &str = "exports.handler = async () => ({});\n";

/// The event a bucket's notification is declared on, and the principal the grant admits.
const OBJECT_CREATED: &str = "s3:ObjectCreated:*";
const S3_PRINCIPAL: &str = "s3.amazonaws.com";
const INVOKE_ACTION: &str = "lambda:InvokeFunction";

/// Which workflow, if any, a row's template declares beside the bucket and the function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Workflow {
    /// A state machine whose one task invokes the function, so the machine is declared in terms
    /// of the function's ARN and is created after it.
    InvokesTheFunction,
    /// A state machine the function starts, so the FUNCTION is declared in terms of the machine's
    /// ARN (an environment variable) and the dependency runs the other way.
    StartedByTheFunction,
}

/// One row: the composition a stack is deployed from, and what each owning service must then hold.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The suffix the bucket's `Fn::Sub`-derived name ends in.
    bucket_suffix: &'static str,
    /// Whether the roles, the function and the state machine carry names the template STATES, or
    /// are left for CloudFormation to name.
    declared_names: bool,
    runtime: &'static str,
    handler: &'static str,
    /// Whether the bucket declares a notification targeting the function, with the
    /// `AWS::Lambda::Permission` that admits it.
    notifies_the_function: bool,
    workflow: Option<Workflow>,
}

const ROWS: &[Row] = &[
    Row {
        case: "bucket, two named roles, an inline-source function and the workflow that invokes it",
        stack: "composed-pipeline-workflow",
        bucket_suffix: "data",
        declared_names: true,
        runtime: "python3.11",
        handler: "index.handler",
        notifies_the_function: false,
        workflow: Some(Workflow::InvokesTheFunction),
    },
    Row {
        case: "bucket, unnamed roles and function, and a workflow the function starts",
        stack: "composed-pipeline-started-workflow",
        bucket_suffix: "landing",
        declared_names: false,
        runtime: "python3.12",
        handler: "app.handler",
        notifies_the_function: false,
        workflow: Some(Workflow::StartedByTheFunction),
    },
    Row {
        case: "function, its named role, the grant and a bucket notifying it, with no workflow",
        stack: "composed-pipeline-notification",
        bucket_suffix: "uploads",
        declared_names: true,
        runtime: "nodejs20.x",
        handler: "index.handler",
        notifies_the_function: true,
        workflow: None,
    },
];

/// The `Fn::Sub` spelling of a name derived from the stack's own name, which is how a deployed
/// template keeps one account's stacks from colliding on a globally named resource.
fn derived_name(suffix: &str) -> Value {
    json!({ "Fn::Sub": format!("${{AWS::StackName}}-{suffix}") })
}

/// The bucket's name as the row's `Fn::Sub` resolves it.
fn bucket_name(row: &Row) -> String {
    format!("{}-{}", row.stack, row.bucket_suffix)
}

/// A trust policy admitting one service principal, the form a template states
/// `AssumeRolePolicyDocument` in.
fn trust_policy(service: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": service },
            "Action": "sts:AssumeRole",
        }],
    })
}

/// The inline policy the function's role carries: read access to the row's bucket, written
/// against the PSEUDO parameters rather than the bucket resource, so the identity does not have
/// to wait on the object store.
fn function_policy(row: &Row) -> Value {
    let objects = format!(
        "arn:${{AWS::Partition}}:s3:::${{AWS::StackName}}-{}/*",
        row.bucket_suffix
    );
    let mut statements = vec![json!({
        "Effect": "Allow",
        "Action": ["s3:GetObject", "s3:ListBucket"],
        "Resource": { "Fn::Sub": objects },
    })];
    if row.workflow == Some(Workflow::StartedByTheFunction) {
        statements.push(json!({
            "Effect": "Allow",
            "Action": "states:StartExecution",
            "Resource": { "Ref": WORKFLOW_ID },
        }));
    }
    json!([{
        "PolicyName": FUNCTION_POLICY,
        "PolicyDocument": { "Version": "2012-10-17", "Statement": statements },
    }])
}

/// The Amazon States Language definition a row's state machine is declared with.
fn definition(workflow: Workflow) -> Value {
    match workflow {
        Workflow::InvokesTheFunction => json!({
            "Fn::Sub": format!(
                "{{\"StartAt\":\"Handle\",\"States\":{{\"Handle\":{{\"Type\":\"Task\",\
                 \"Resource\":\"${{{FUNCTION_ID}.Arn}}\",\"End\":true}}}}}}"
            ),
        }),
        Workflow::StartedByTheFunction => json!(
            "{\"StartAt\":\"Done\",\"States\":{\"Done\":{\"Type\":\"Pass\",\"End\":true}}}"
        ),
    }
}

/// The estate one row deploys, as the JSON body a client submits.
fn template(row: &Row) -> String {
    let mut resources = serde_json::Map::new();

    // The object store. Where the row declares a notification, the bucket is created LAST —
    // Amazon S3 validates the configuration against the grant — so it is declared after the
    // permission through `DependsOn`.
    let mut bucket_properties = json!({ "BucketName": derived_name(row.bucket_suffix) });
    if row.notifies_the_function {
        bucket_properties["NotificationConfiguration"] = json!({
            "LambdaConfigurations": [{
                "Event": OBJECT_CREATED,
                "Function": { "Fn::GetAtt": [FUNCTION_ID, "Arn"] },
            }],
        });
    }
    let mut bucket = json!({ "Type": "AWS::S3::Bucket", "Properties": bucket_properties });
    if row.notifies_the_function {
        bucket["DependsOn"] = json!(PERMISSION_ID);
    }
    resources.insert(BUCKET_ID.to_string(), bucket);

    // The identity the function runs as, with its inline policy.
    let mut role_properties = json!({
        "AssumeRolePolicyDocument": trust_policy("lambda.amazonaws.com"),
        "Policies": function_policy(row),
    });
    if row.declared_names {
        role_properties["RoleName"] = derived_name("fn-role");
    }
    resources.insert(
        FUNCTION_ROLE_ID.to_string(),
        json!({ "Type": "AWS::IAM::Role", "Properties": role_properties }),
    );

    // The function, whose source the template states inline.
    let source = if row.runtime.starts_with("nodejs") {
        NODE_HANDLER_SOURCE
    } else {
        HANDLER_SOURCE
    };
    let mut function_properties = json!({
        "Runtime": row.runtime,
        "Handler": row.handler,
        "Role": { "Fn::GetAtt": [FUNCTION_ROLE_ID, "Arn"] },
        "Code": { "ZipFile": source },
        "Timeout": 30,
    });
    if row.declared_names {
        function_properties["FunctionName"] = derived_name("handler");
    }
    if row.workflow == Some(Workflow::StartedByTheFunction) {
        function_properties["Environment"] =
            json!({ "Variables": { "STATE_MACHINE_ARN": { "Ref": WORKFLOW_ID } } });
    }
    resources.insert(
        FUNCTION_ID.to_string(),
        json!({ "Type": "AWS::Lambda::Function", "Properties": function_properties }),
    );

    // The grant that admits the bucket's notification.
    if row.notifies_the_function {
        let source_arn = format!(
            "arn:${{AWS::Partition}}:s3:::${{AWS::StackName}}-{}",
            row.bucket_suffix
        );
        resources.insert(
            PERMISSION_ID.to_string(),
            json!({
                "Type": "AWS::Lambda::Permission",
                "Properties": {
                    "Action": INVOKE_ACTION,
                    "FunctionName": { "Fn::GetAtt": [FUNCTION_ID, "Arn"] },
                    "Principal": S3_PRINCIPAL,
                    "SourceAccount": { "Ref": "AWS::AccountId" },
                    "SourceArn": { "Fn::Sub": source_arn },
                },
            }),
        );
    }

    // The workflow and the identity it runs as.
    if let Some(workflow) = row.workflow {
        let mut workflow_role_properties = json!({
            "AssumeRolePolicyDocument": trust_policy("states.amazonaws.com"),
            "Policies": [{
                "PolicyName": WORKFLOW_POLICY,
                "PolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Action": INVOKE_ACTION,
                        "Resource": "*",
                    }],
                },
            }],
        });
        if row.declared_names {
            workflow_role_properties["RoleName"] = derived_name("wf-role");
        }
        resources.insert(
            WORKFLOW_ROLE_ID.to_string(),
            json!({ "Type": "AWS::IAM::Role", "Properties": workflow_role_properties }),
        );
        let mut machine_properties = json!({
            "DefinitionString": definition(workflow),
            "RoleArn": { "Fn::GetAtt": [WORKFLOW_ROLE_ID, "Arn"] },
        });
        if row.declared_names {
            machine_properties["StateMachineName"] = derived_name("workflow");
        }
        resources.insert(
            WORKFLOW_ID.to_string(),
            json!({
                "Type": "AWS::StepFunctions::StateMachine",
                "Properties": machine_properties,
            }),
        );
    }

    let mut outputs = json!({
        BUCKET_NAME: { "Value": { "Ref": BUCKET_ID } },
        FUNCTION_NAME: { "Value": { "Ref": FUNCTION_ID } },
        FUNCTION_ARN: { "Value": { "Fn::GetAtt": [FUNCTION_ID, "Arn"] } },
        FUNCTION_ROLE_NAME: { "Value": { "Ref": FUNCTION_ROLE_ID } },
        FUNCTION_ROLE_ARN: { "Value": { "Fn::GetAtt": [FUNCTION_ROLE_ID, "Arn"] } },
    });
    if row.workflow.is_some() {
        outputs[STATE_MACHINE_ARN] = json!({ "Value": { "Ref": WORKFLOW_ID } });
        outputs[WORKFLOW_ROLE_ARN] =
            json!({ "Value": { "Fn::GetAtt": [WORKFLOW_ROLE_ID, "Arn"] } });
    }

    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "a cross-service pipeline deployed in one stack",
        "Resources": Value::Object(resources),
        "Outputs": outputs,
    })
    .to_string()
}

/// Every output key a row's stack must report with a value.
fn declared_outputs(row: &Row) -> Vec<&'static str> {
    let mut keys = vec![
        BUCKET_NAME,
        FUNCTION_NAME,
        FUNCTION_ARN,
        FUNCTION_ROLE_NAME,
        FUNCTION_ROLE_ARN,
    ];
    if row.workflow.is_some() {
        keys.push(STATE_MACHINE_ARN);
        keys.push(WORKFLOW_ROLE_ARN);
    }
    keys
}

/// The `Sid`-carrying statements of the function's resource-based policy, as AWS Lambda reports
/// them.
async fn policy_statements(case: &str, router: &MultiServiceRouter, function: &str) -> Vec<Value> {
    let answered = lambda(
        router,
        "GET",
        &format!("/2015-03-31/functions/{function}/policy"),
        &[],
        &[],
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: expected AWS Lambda to report {function}'s policy, got {} with {:?}",
        answered.status, answered.body
    );
    answered
        .body
        .get("Policy")
        .and_then(Value::as_str)
        .and_then(|policy| serde_json::from_str::<Value>(policy).ok())
        .and_then(|document| {
            document
                .get("Statement")
                .and_then(Value::as_array)
                .cloned()
        })
        .unwrap_or_default()
}

/// The whole rule over one row: the stack completes, it publishes every handle it declared, and
/// each of those handles resolves in the service that owns the resource.
async fn the_pipeline_is_deployed(row: &Row) {
    let case = row.case;
    let router = router();

    let (code, created) =
        create_stack(&router, row.stack, &template(row), &acknowledging_iam(&[])).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected CreateStack to answer 200, got {code} with {created}"
    );
    assert!(
        xml_text(&created, "StackId").is_some(),
        "case {case:?}: expected CreateStack to report a StackId, got {created}"
    );

    // THE OBSERVABLE: the stack settles at CREATE_COMPLETE. A deployment that could not make one
    // of these resources rolls the whole composition back, and then none of the handles below
    // exists to be read.
    let described = settled_stack(case, &router, REGION, row.stack).await;
    let reached = xml_text(&described, "StackStatus").unwrap_or_default();
    let reasons = stack_event_reasons(&router, REGION, row.stack).await;
    assert_eq!(
        reached,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {reached} with {reasons:?}"
    );

    // Every declared output carries a value: the contract the next step reads the estate by.
    for key in declared_outputs(row) {
        let value = output_value(&described, key);
        assert!(
            value.as_deref().is_some_and(|text| !text.is_empty()),
            "case {case:?}: expected the stack to publish {key}, got {value:?} in {described}"
        );
    }
    let published = |key: &str| {
        output_value(&described, key)
            .unwrap_or_else(|| panic!("case {case:?}: no {key} in {described}"))
    };

    // THE OBJECT STORE: Amazon S3 holds the bucket the template named, at the name the stack
    // published.
    let bucket = published(BUCKET_NAME);
    assert_eq!(
        bucket,
        bucket_name(row),
        "case {case:?}: expected the Fn::Sub-derived bucket name, got {bucket:?}"
    );
    let head = s3(&router, "HEAD", &format!("/{bucket}"), b"").await;
    assert_eq!(
        head.status, 200,
        "case {case:?}: expected Amazon S3 to hold {bucket}, got {} with {}",
        head.status, head.body
    );

    // THE IDENTITY: IAM holds the role at the ARN the stack published, with the inline policy the
    // declaration carried — resolved, so no logical id or unexpanded substitution is left in it.
    let role = published(FUNCTION_ROLE_NAME);
    let (code, body) = iam(&router, "GetRole", &[("RoleName", &role)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected IAM to hold the role {role:?}, got {code} {body}"
    );
    assert_eq!(
        xml_text(&body, "Arn").as_deref(),
        Some(published(FUNCTION_ROLE_ARN).as_str()),
        "case {case:?}: expected the role ARN IAM publishes, got {body}"
    );
    let (code, body) = iam(
        &router,
        "GetRolePolicy",
        &[("RoleName", &role), ("PolicyName", FUNCTION_POLICY)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected GetRolePolicy({role:?}, {FUNCTION_POLICY:?}) to answer, got \
         {code} {body}"
    );
    let document = xml_policy_document(&body, "PolicyDocument")
        .unwrap_or_else(|| panic!("case {case:?}: expected the inline policy, got {body}"));
    assert!(
        document.contains(&format!("{}/*", bucket_arn(&bucket))),
        "case {case:?}: expected the bucket's objects in the policy IAM holds, got {document:?}"
    );
    for unresolved in ["${", "Fn::", FUNCTION_ID] {
        assert!(
            !document.contains(unresolved),
            "case {case:?}: expected no {unresolved:?} left in the policy IAM holds, got \
             {document:?}"
        );
    }

    // THE FUNCTION: AWS Lambda holds it at the name the stack published, running as that role,
    // with the declared runtime and handler.
    let function = published(FUNCTION_NAME);
    let (code, answered) = get_function(&router, &function).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected AWS Lambda to hold {function:?}, got {code} with {answered}"
    );
    let configuration = answered
        .get("Configuration")
        .cloned()
        .unwrap_or(Value::Null);
    for (member_name, expected) in [
        ("FunctionArn", published(FUNCTION_ARN)),
        ("Role", published(FUNCTION_ROLE_ARN)),
        ("Runtime", row.runtime.to_string()),
        ("Handler", row.handler.to_string()),
    ] {
        let reported = configuration.get(member_name).and_then(Value::as_str);
        assert_eq!(
            reported,
            Some(expected.as_str()),
            "case {case:?}: expected AWS Lambda to report {member_name} as {expected:?}, got \
             {reported:?}"
        );
    }

    // THE GRANT: the row that declares a permission has it on the function's own policy, and the
    // bucket carries the notification that needs it.
    if row.notifies_the_function {
        let statements = policy_statements(case, &router, &function).await;
        let admits = statements.iter().any(|statement| {
            statement.get("Principal").and_then(|principal| {
                principal
                    .get("Service")
                    .and_then(Value::as_str)
                    .or_else(|| principal.as_str())
            }) == Some(S3_PRINCIPAL)
                && statement.get("Action").and_then(Value::as_str) == Some(INVOKE_ACTION)
        });
        assert!(
            admits,
            "case {case:?}: expected a statement admitting {S3_PRINCIPAL} to {INVOKE_ACTION}, got \
             {statements:?}"
        );
        let notifications = s3(&router, "GET", &format!("/{bucket}?notification"), b"").await;
        assert_eq!(
            notifications.status, 200,
            "case {case:?}: expected Amazon S3 to report {bucket}'s notifications, got {} with {}",
            notifications.status, notifications.body
        );
        let target = published(FUNCTION_ARN);
        assert!(
            notifications.body.contains(target.as_str()),
            "case {case:?}: expected the notification to target {target:?}, got {}",
            notifications.body
        );
    }

    // THE WORKFLOW: AWS Step Functions holds the machine at the ARN the stack published, running
    // as the declared role — and where the definition was written in terms of the function, the
    // machine holds the function's REAL ARN, so the reference was resolved before the create.
    if let Some(workflow) = row.workflow {
        let machine = published(STATE_MACHINE_ARN);
        let (code, answered) = sfn_json(
            &router,
            "DescribeStateMachine",
            &json!({ "stateMachineArn": machine }),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected Step Functions to hold {machine:?}, got {code} with {answered}"
        );
        let reported_role = answered.get("roleArn").and_then(Value::as_str);
        assert_eq!(
            reported_role,
            Some(published(WORKFLOW_ROLE_ARN).as_str()),
            "case {case:?}: expected the machine to run as the declared role, got {reported_role:?}"
        );
        let definition = answered
            .get("definition")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if workflow == Workflow::InvokesTheFunction {
            let target = published(FUNCTION_ARN);
            assert!(
                definition.contains(target.as_str()),
                "case {case:?}: expected the definition to carry {target:?}, got {definition:?}"
            );
        }
        assert!(
            !definition.contains("${") && !definition.is_empty(),
            "case {case:?}: expected a resolved definition, got {definition:?}"
        );
    }

    // And the estate is the one the stack reports: every declared resource is CREATE_COMPLETE.
    for logical in declared_logical_ids(row) {
        let (code, body) = call(
            &router,
            "DescribeStackResource",
            &[
                member("StackName", row.stack),
                member("LogicalResourceId", logical),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected DescribeStackResource({logical}) to answer, got {code} {body}"
        );
        let reported = xml_text(&body, "ResourceStatus").unwrap_or_default();
        assert_eq!(
            reported,
            status::CREATE_COMPLETE,
            "case {case:?}: expected {logical} to be created, got {reported} in {body}"
        );
    }
}

/// The bucket's ARN, as the policy the role holds names it.
fn bucket_arn(bucket: &str) -> String {
    format!("arn:aws:s3:::{bucket}")
}

/// The logical ids a row's template declares.
fn declared_logical_ids(row: &Row) -> Vec<&'static str> {
    let mut ids = vec![BUCKET_ID, FUNCTION_ROLE_ID, FUNCTION_ID];
    if row.notifies_the_function {
        ids.push(PERMISSION_ID);
    }
    if row.workflow.is_some() {
        ids.push(WORKFLOW_ROLE_ID);
        ids.push(WORKFLOW_ID);
    }
    ids
}

#[tokio::test]
async fn a_bucket_roles_an_inline_function_and_its_workflow_deploy_in_one_stack() {
    the_pipeline_is_deployed(&ROWS[0]).await;
}

#[tokio::test]
async fn an_unnamed_estate_whose_function_starts_the_workflow_deploys_in_one_stack() {
    the_pipeline_is_deployed(&ROWS[1]).await;
}

#[tokio::test]
async fn a_notifying_bucket_beside_the_function_it_invokes_deploys_in_one_stack() {
    the_pipeline_is_deployed(&ROWS[2]).await;
}
