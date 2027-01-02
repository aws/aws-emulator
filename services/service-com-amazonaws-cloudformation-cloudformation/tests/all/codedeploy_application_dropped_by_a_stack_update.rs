// SPDX-License-Identifier: CC0-1.0

//! What a stack UPDATE that drops an `AWS::CodeDeploy::Application` and its
//! `AWS::CodeDeploy::DeploymentGroup` leaves behind in AWS CodeDeploy itself.
//!
//! RULE: a resource the submitted template no longer declares is DELETED in the service that
//! owns it, and deleting a CodeDeploy application takes the deployment groups it owns and the
//! deployment records of that application with it — so once the update has completed, every
//! read addressed to the dropped application refuses as that service refuses a name it does not
//! hold (`ApplicationDoesNotExistException`), and the deployment that ran under it is no longer
//! a record `GetDeployment` can report (`DeploymentDoesNotExistException`).
//!
//! The rows differ along what the rule generalises over: how many deployment groups the
//! application owned and how many deployments had run under it when the update dropped it — and
//! one row keeps a SECOND application, untouched by the update, to pin that the erasure is
//! scoped to the application the stack dropped rather than to the account's deployment history.
//!
//! Everything goes over the wire each service speaks — the CloudFormation calls over its
//! awsQuery wire, the CodeDeploy calls over that service's `awsJson1_1` wire, the AWS Lambda
//! calls over its `restJson1` wire — so what is asserted is what a client that deploys the
//! template, deploys a revision and then updates the stack observes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{member, xml_texts, REGION};
use crate::stack_lifecycle::{
    acknowledging_iam, call, create_stack, lambda_execution_role, settled_stack, xml_text,
};

/// The name IAM holds the execution role every function here runs as under, which the `Role`
/// each create names is the ARN of.
const EXECUTION_ROLE_NAME: &str = "handler";

/// How long a case waits for a condition the emulator's clock owes (a stack status, a function
/// reaching `Active`, a deployment reaching a terminal status), and how often it looks again.
/// Generous: what is asserted is the CONDITION, never how long it took.
const DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(50);

/// The alias the AppSpec revision shifts, which is no version-number spelling.
const ALIAS: &str = "live";

/// The built-in configuration a Lambda-platform deployment group takes.
const ALL_AT_ONCE: &str = "CodeDeployDefault.LambdaAllAtOnce";

/// CloudFormation, AWS Identity and Access Management, AWS Lambda and AWS CodeDeploy on ONE
/// engine, as `core/router/src/lib.rs` mounts them: the stack's declared role, application and
/// deployment group are really created in those services.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_codedeploy_codedeploy_20141006::EmulatedService::new(engine),
    );
    router
}

/// One CodeDeploy call over the `awsJson1_1` wire its model declares, answered with the HTTP
/// status and the parsed body.
///
/// `pub(crate)` with [`codedeploy_ok`] because more than one suite of this target reads the
/// CodeDeploy resources a stack provisioned back through that service's own wire, and there is
/// one spelling of that call
/// (`codedeploy_resources_in_place_and_alias_shifts.rs` reads the groups, tags and deployments a
/// stack's updates leave behind through it).
pub(crate) async fn codedeploy(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let host = format!("codedeploy.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("CodeDeploy_20141006.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/codedeploy/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed CodeDeploy request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The same, requiring success.
pub(crate) async fn codedeploy_ok(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, payload) = codedeploy(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CodeDeploy {operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// The `__type` code and the `message` of a refusal CodeDeploy answered, with the JSON
/// protocol's `<namespace>#` prefix dropped from the code.
fn refusal(payload: &Value) -> (String, String) {
    let code = payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let code = code.rsplit('#').next().unwrap_or(code).to_string();
    let message = payload
        .get("message")
        .or_else(|| payload.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    (code, message)
}

/// Create `function` with `versions` published versions and the alias the AppSpec shifts.
///
/// Each publish carries its own `Description`: AWS Lambda does not publish a version whose
/// configuration and code match the last one, so a distinct description is what makes each call
/// its own snapshot with its own number.
async fn given_function(router: &MultiServiceRouter, case: &str, function: &str, versions: usize) {
    // `CreateFunction` resolves the execution role against this account's IAM records before it
    // stores a function, so the role the create names is held first.
    lambda_execution_role(router, case, EXECUTION_ROLE_NAME).await;
    let created = crate::hotswapped_function_code::lambda(
        router,
        "POST",
        "/2015-03-31/functions",
        &serde_json::to_vec(&json!({
            "FunctionName": function,
            "Role": format!("arn:aws:iam::{}:role/handler", engine::emulator_account_id()),
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": {"ZipFile": "cGFja2FnZQ=="},
        }))
        .expect("the request body serializes"),
        &[],
    )
    .await;
    assert!(
        (200..300).contains(&created.status),
        "case {case:?}: expected CreateFunction to succeed, got {} with {}",
        created.status,
        created.body
    );
    // A freshly created function is owed the transition to `Active` before a version of it can
    // be published, so this waits for that report rather than for a span of time.
    let deadline = Instant::now() + DEADLINE;
    loop {
        let reported = crate::hotswapped_function_code::lambda(
            router,
            "GET",
            &format!("/2015-03-31/functions/{function}/configuration"),
            &[],
            &[],
        )
        .await;
        if reported.body.get("State").and_then(Value::as_str) == Some("Active") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: AWS Lambda never reported {function} Active, last {}",
            reported.body
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
    for version in 1..=versions {
        // "Lambda doesn't publish a version if the function's configuration and code haven't
        // changed since the last version": each version past the first follows a change to the
        // FUNCTION, because a description the publish request states changes nothing about it.
        if version > 1 {
            crate::hotswapped_function_code::describe_function(
                router,
                case,
                function,
                &format!("snapshot {version}"),
            )
            .await;
        }
        let published = crate::hotswapped_function_code::lambda(
            router,
            "POST",
            &format!("/2015-03-31/functions/{function}/versions"),
            &serde_json::to_vec(&json!({"Description": format!("snapshot {version}")}))
                .expect("the request body serializes"),
            &[],
        )
        .await;
        assert_eq!(
            published.body.get("Version").and_then(Value::as_str),
            Some(version.to_string().as_str()),
            "case {case:?}: PublishVersion must publish version {version}, got {}",
            published.body
        );
    }
    let alias = crate::hotswapped_function_code::lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{function}/aliases"),
        &serde_json::to_vec(&json!({"Name": ALIAS, "FunctionVersion": "1"}))
            .expect("the request body serializes"),
        &[],
    )
    .await;
    assert!(
        (200..300).contains(&alias.status),
        "case {case:?}: expected CreateAlias to succeed, got {} with {}",
        alias.status,
        alias.body
    );
}

/// An AppSpec declaring the shift of [`ALIAS`] on `function`, in the spelling the AWS CodeDeploy
/// User Guide writes one in.
fn app_spec(function: &str, current: &str, target: &str) -> String {
    format!(
        "version: 0.0\n\
         Resources:\n\
         \x20 - {function}:\n\
         \x20     Type: AWS::Lambda::Function\n\
         \x20     Properties:\n\
         \x20       Name: {function}\n\
         \x20       Alias: {ALIAS}\n\
         \x20       CurrentVersion: \"{current}\"\n\
         \x20       TargetVersion: \"{target}\"\n"
    )
}

/// The template the case deploys: the deploy role, the application and one deployment group per
/// name in `groups`. `groups` empty is the UPDATE's template, which keeps only the role.
fn template(stack: &str, application: &str, groups: &[String]) -> String {
    let mut resources = serde_json::Map::new();
    resources.insert(
        "DeployRole".to_string(),
        json!({
            "Type": "AWS::IAM::Role",
            "Properties": {
                "RoleName": format!("{stack}-deploy"),
                "AssumeRolePolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": { "Service": "codedeploy.amazonaws.com" },
                        "Action": "sts:AssumeRole"
                    }]
                }
            }
        }),
    );
    if !groups.is_empty() {
        resources.insert(
            "App".to_string(),
            json!({
                "Type": "AWS::CodeDeploy::Application",
                "Properties": {
                    "ApplicationName": application,
                    "ComputePlatform": "Lambda"
                }
            }),
        );
    }
    for (index, group) in groups.iter().enumerate() {
        resources.insert(
            format!("Group{index}"),
            json!({
                "Type": "AWS::CodeDeploy::DeploymentGroup",
                "Properties": {
                    "ApplicationName": { "Ref": "App" },
                    "DeploymentGroupName": group,
                    "ServiceRoleArn": { "Fn::GetAtt": ["DeployRole", "Arn"] },
                    "DeploymentConfigName": ALL_AT_ONCE
                }
            }),
        );
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": Value::Object(resources),
    })
    .to_string()
}

/// The logical ids `ListStackResources` reports for `stack`, sorted.
async fn stack_resources(router: &MultiServiceRouter, stack: &str) -> Vec<String> {
    let (status, body) = call(
        router,
        "ListStackResources",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        status, 200,
        "ListStackResources({stack}) must answer 200, got {status} with {body}"
    );
    let mut ids = xml_texts(&body, "LogicalResourceId");
    ids.sort();
    ids
}

/// Poll `GetDeployment` until the deployment holds a terminal status, answering that status.
async fn terminal_status(router: &MultiServiceRouter, case: &str, deployment: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let info = codedeploy_ok(
            router,
            case,
            "GetDeployment",
            &json!({ "deploymentId": deployment }),
        )
        .await;
        let status = info["deploymentInfo"]["status"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if matches!(status.as_str(), "Succeeded" | "Failed" | "Stopped") {
            return status;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: deployment {deployment} reached no terminal status, last {status:?}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// One row of the table: the shape of the estate the update drops.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// How many deployment groups the application owns.
    groups: usize,
    /// How many deployments have run under the application's FIRST group.
    deployments: usize,
    /// Whether a second application, outside the stack, is kept beside it.
    keeps_another_application: bool,
}

/// The rows: the estate varies along the number of groups the dropped application owns, the
/// number of deployment records it accumulated, and whether another application of the same
/// account is there to be left alone.
const ROWS: &[Row] = &[
    Row {
        case: "one group with one succeeded deployment",
        stack: "cd-drop-one",
        groups: 1,
        deployments: 1,
        keeps_another_application: false,
    },
    Row {
        case: "one group that never deployed anything",
        stack: "cd-drop-none",
        groups: 1,
        deployments: 0,
        keeps_another_application: false,
    },
    Row {
        case: "two groups and two deployments, beside another application the update keeps",
        stack: "cd-drop-two",
        groups: 2,
        deployments: 2,
        keeps_another_application: true,
    },
];

/// RULE: the update that drops the CodeDeploy resources reaches `UPDATE_COMPLETE` holding only
/// the resources the submitted template still declares, and the application it dropped is gone
/// from CodeDeploy together with its deployment groups and its deployment records — so
/// `GetApplication`, `GetDeploymentGroup` and `ListDeployments` refuse the dropped name and
/// `GetDeployment` refuses the deployments that ran under it, each with that service's own
/// sentence.
#[tokio::test]
async fn a_stack_update_dropping_an_application_erases_its_groups_and_deployment_records() {
    for row in ROWS {
        let case = row.case;
        let router = emulator();
        let application = format!("{}-app", row.stack);
        let function = format!("{}-fn", row.stack);
        let groups: Vec<String> = (0..row.groups)
            .map(|index| format!("{}-group-{index}", row.stack))
            .collect();

        given_function(&router, case, &function, row.deployments.max(1) + 1).await;

        // ---- The stack that creates the application and its groups.
        let (status, body) = create_stack(
            &router,
            row.stack,
            &template(row.stack, &application, &groups),
            &acknowledging_iam(&[]),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateStack to be accepted, got {status} with {body}"
        );
        let settled = settled_stack(&router, case, row.stack).await;
        let created = xml_text(&settled, "StackStatus").unwrap_or_default();
        assert_eq!(
            created, "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {created:?} ({settled})"
        );

        // The application and every group it declares really are in CodeDeploy.
        codedeploy_ok(
            &router,
            case,
            "GetApplication",
            &json!({ "applicationName": application }),
        )
        .await;
        for group in &groups {
            codedeploy_ok(
                &router,
                case,
                "GetDeploymentGroup",
                &json!({ "applicationName": application, "deploymentGroupName": group }),
            )
            .await;
        }

        // ---- A second application of the same account, which the stack does not declare: what
        // the update drops is ITS application, not the account's CodeDeploy estate.
        let bystander = format!("{}-other", row.stack);
        if row.keeps_another_application {
            codedeploy_ok(
                &router,
                case,
                "CreateApplication",
                &json!({ "applicationName": bystander, "computePlatform": "Lambda" }),
            )
            .await;
            codedeploy_ok(
                &router,
                case,
                "CreateDeploymentGroup",
                &json!({
                    "applicationName": bystander,
                    "deploymentGroupName": "kept-group",
                    "serviceRoleArn": format!(
                        "arn:aws:iam::{}:role/{}-deploy",
                        engine::emulator_account_id(),
                        row.stack
                    ),
                    "deploymentConfigName": ALL_AT_ONCE,
                }),
            )
            .await;
        }

        // ---- The deployments that run under the stack's own application.
        let mut deployments: Vec<String> = Vec::new();
        for ordinal in 0..row.deployments {
            let created = codedeploy_ok(
                &router,
                case,
                "CreateDeployment",
                &json!({
                    "applicationName": application,
                    "deploymentGroupName": groups[0],
                    "revision": {
                        "revisionType": "AppSpecContent",
                        "appSpecContent": {
                            "content": app_spec(
                                &function,
                                &(ordinal + 1).to_string(),
                                &(ordinal + 2).to_string(),
                            ),
                        },
                    },
                }),
            )
            .await;
            let deployment = created["deploymentId"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                !deployment.is_empty(),
                "case {case:?}: expected CreateDeployment to mint an id, got {created}"
            );
            let reached = terminal_status(&router, case, &deployment).await;
            assert_eq!(
                reached, "Succeeded",
                "case {case:?}: expected the deployment to succeed, got {reached:?}"
            );
            deployments.push(deployment);
        }

        // The deployments that ran are exactly the ones the group lists, newest first.
        let listed = codedeploy_ok(
            &router,
            case,
            "ListDeployments",
            &json!({ "applicationName": application, "deploymentGroupName": groups[0] }),
        )
        .await;
        let reported: Vec<String> = listed["deployments"]
            .as_array()
            .map(|ids| {
                ids.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let mut expected = deployments.clone();
        expected.reverse();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the group's own deployments, got {reported:?}"
        );

        // ---- The update that drops the application and its groups, keeping only the role.
        let mut members = vec![
            member("StackName", row.stack),
            member("TemplateBody", &template(row.stack, &application, &[])),
        ];
        members.extend(acknowledging_iam(&[]));
        let (status, body) = call(&router, "UpdateStack", &members).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateStack to be accepted, got {status} with {body}"
        );
        let settled = settled_stack(&router, case, row.stack).await;
        let updated = xml_text(&settled, "StackStatus").unwrap_or_default();
        assert_eq!(
            updated, "UPDATE_COMPLETE",
            "case {case:?}: expected the update to complete, got {updated:?} ({settled})"
        );
        let remaining = stack_resources(&router, row.stack).await;
        assert_eq!(
            remaining,
            vec!["DeployRole".to_string()],
            "case {case:?}: expected only the role to remain, got {remaining:?}"
        );

        // ---- What the dropped names answer afterwards.
        let not_found = format!("No application found for name: {application}");
        for (operation, request) in [
            (
                "GetApplication",
                json!({ "applicationName": application }),
            ),
            (
                "GetDeploymentGroup",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": groups[0],
                }),
            ),
            (
                "ListDeployments",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": groups[0],
                }),
            ),
        ] {
            let (status, payload) = codedeploy(&router, operation, &request).await;
            let (code, message) = refusal(&payload);
            assert_eq!(
                (status, code.as_str()),
                (400, "ApplicationDoesNotExistException"),
                "case {case:?}: expected {operation} to refuse the dropped application, got \
                 {status} with {payload}"
            );
            assert_eq!(
                message, not_found,
                "case {case:?}: expected {operation} to carry CodeDeploy's own sentence for a \
                 name it does not hold, got {message:?}"
            );
        }
        for deployment in &deployments {
            let (status, payload) =
                codedeploy(&router, "GetDeployment", &json!({ "deploymentId": deployment })).await;
            let (code, message) = refusal(&payload);
            assert_eq!(
                (status, code.as_str()),
                (400, "DeploymentDoesNotExistException"),
                "case {case:?}: expected the erased deployment {deployment} to be gone, got \
                 {status} with {payload}"
            );
            assert_eq!(
                message,
                format!("The deployment {deployment} could not be found"),
                "case {case:?}: expected CodeDeploy's own sentence for a deployment it does not \
                 hold, got {message:?}"
            );
        }

        // ...and an application the update did not drop is exactly where it was.
        if row.keeps_another_application {
            codedeploy_ok(
                &router,
                case,
                "GetApplication",
                &json!({ "applicationName": bystander }),
            )
            .await;
            codedeploy_ok(
                &router,
                case,
                "GetDeploymentGroup",
                &json!({ "applicationName": bystander, "deploymentGroupName": "kept-group" }),
            )
            .await;
        }
    }
}
