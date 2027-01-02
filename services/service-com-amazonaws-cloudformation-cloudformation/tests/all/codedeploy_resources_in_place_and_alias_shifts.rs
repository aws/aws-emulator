// SPDX-License-Identifier: CC0-1.0

//! What a stack does to the CodeDeploy resources it declares AFTER they exist: the instance
//! selection a deployment group is created with, the changes a later template applies to a
//! resource in place, the report a create onto a taken name carries, and the CodeDeploy
//! DEPLOYMENT that carries out a Lambda alias's traffic shift.
//!
//! Everything goes over the wire each service speaks — the CloudFormation calls over its
//! awsQuery wire, the CodeDeploy calls over that service's `awsJson1_1` wire, the AWS Lambda
//! calls over its `restJson1` wire — so what is asserted is what a client that deploys the
//! template and then reads the resources back observes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::codedeploy_application_dropped_by_a_stack_update::{codedeploy, codedeploy_ok};
use crate::harness::{member, xml_blocks, REGION};
use crate::stack_lifecycle::{
    acknowledging_iam, call, create_stack, lambda_execution_role, resource_event_reason,
    settled_stack, xml_text,
};

/// The name IAM holds the execution role every function here runs as under, which the `Role`
/// each create names is the ARN of.
const EXECUTION_ROLE_NAME: &str = "handler";

/// How long a case waits for a condition the emulator's clock owes (a stack status, a function
/// reaching `Active`, a deployment reaching a terminal status), and how often it looks again.
/// Generous: what is asserted is the CONDITION, never how long it took.
const DEADLINE: Duration = Duration::from_secs(90);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(50);

/// The alias the stack declares and a deployment moves.
const ALIAS: &str = "live";

/// The built-in configuration a Lambda-platform deployment group takes, which shifts all of the
/// traffic in one increment — so a case that asserts WHAT a deployment does to the alias is not
/// one that waits out a configured canary interval.
const ALL_AT_ONCE: &str = "CodeDeployDefault.LambdaAllAtOnce";

/// CloudFormation, IAM, AWS Lambda and AWS CodeDeploy on ONE engine, as
/// `core/router/src/lib.rs` mounts them.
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

/// The declaration of the role every deployment group names, under `stack`'s own name.
fn deploy_role(stack: &str) -> Value {
    json!({
        "Type": "AWS::IAM::Role",
        "Properties": {
            "RoleName": format!("{stack}-deploy"),
            "AssumeRolePolicyDocument": {
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": {"Service": "codedeploy.amazonaws.com"},
                    "Action": "sts:AssumeRole",
                }],
            },
        },
    })
}

/// One template out of the resources a case declares.
fn template(resources: Value) -> String {
    json!({"AWSTemplateFormatVersion": "2010-09-09", "Resources": resources}).to_string()
}

/// Deploy `body` as a new stack and answer the status it settled in.
async fn created(router: &MultiServiceRouter, case: &str, stack: &str, body: &str) -> String {
    let (status, answered) = create_stack(router, stack, body, &acknowledging_iam(&[])).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateStack to be accepted, got {status} with {answered}"
    );
    let settled = settled_stack(router, case, stack).await;
    xml_text(&settled, "StackStatus").unwrap_or_default()
}

/// Submit `body` as an update of `stack` and answer the status it settled in.
async fn updated(router: &MultiServiceRouter, case: &str, stack: &str, body: &str) -> String {
    let mut members = vec![member("StackName", stack), member("TemplateBody", body)];
    members.extend(acknowledging_iam(&[]));
    let (status, answered) = call(router, "UpdateStack", &members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected UpdateStack to be accepted, got {status} with {answered}"
    );
    let settled = settled_stack(router, case, stack).await;
    xml_text(&settled, "StackStatus").unwrap_or_default()
}

/// The deployment group CodeDeploy holds, as `GetDeploymentGroup` reports it.
async fn deployment_group(
    router: &MultiServiceRouter,
    case: &str,
    application: &str,
    group: &str,
) -> Value {
    let answered = codedeploy_ok(
        router,
        case,
        "GetDeploymentGroup",
        &json!({"applicationName": application, "deploymentGroupName": group}),
    )
    .await;
    answered["deploymentGroupInfo"].clone()
}

/// The validation results one stack's events carry, as `DescribeEvents` reports them: the
/// logical resource each was applied to, which validation it was, how it ended, how its failure
/// was handled, what it reported and where it was applied.
async fn validation_rows(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String, String, String, String, String)> {
    let (status, body) = call(router, "DescribeEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeEvents({stack}) must answer 200, got {status} with {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter_map(|entry| {
            Some((
                xml_text(entry, "LogicalResourceId").unwrap_or_default(),
                xml_text(entry, "ValidationName")?,
                xml_text(entry, "ValidationStatus").unwrap_or_default(),
                xml_text(entry, "ValidationFailureMode").unwrap_or_default(),
                xml_text(entry, "ValidationStatusReason").unwrap_or_default(),
                xml_text(entry, "ValidationPath").unwrap_or_default(),
            ))
        })
        .collect()
}

/// Create `function` with two published versions, through AWS Lambda's own wire.
async fn given_function(router: &MultiServiceRouter, case: &str, function: &str) {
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
    for version in 1..=2 {
        // "Lambda doesn't publish a version if the function's configuration and code haven't
        // changed since the last version": the second version follows a change to the FUNCTION,
        // because a description the publish request states changes nothing about it.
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
}

/// The alias as AWS Lambda reports it: the version it invokes and the weights it splits its
/// invocations by.
async fn alias_state(
    router: &MultiServiceRouter,
    function: &str,
    alias: &str,
) -> (Option<String>, Option<Value>) {
    let reported = crate::hotswapped_function_code::lambda(
        router,
        "GET",
        &format!("/2015-03-31/functions/{function}/aliases/{alias}"),
        &[],
        &[],
    )
    .await;
    (
        reported
            .body
            .get("FunctionVersion")
            .and_then(Value::as_str)
            .map(str::to_string),
        reported.body.get("RoutingConfig").cloned(),
    )
}

/// The deployments CodeDeploy holds for one group, newest first.
async fn deployments_of(
    router: &MultiServiceRouter,
    case: &str,
    application: &str,
    group: &str,
) -> Vec<String> {
    let listed = codedeploy_ok(
        router,
        case,
        "ListDeployments",
        &json!({"applicationName": application, "deploymentGroupName": group}),
    )
    .await;
    listed["deployments"]
        .as_array()
        .map(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: a deployment group is created with the instance selection its declaration states, in
/// the shape the owning API models it — the property types wrap each tag GROUP of a tag set in
/// a structure of its own, while `EC2TagSet`/`OnPremisesTagSet` carry "a list that contains
/// other lists of … instance tag groups", so each declared group reaches CodeDeploy as one list
/// of filters — and the flat filter list is carried as the list it already is.
///
/// The rows span what the rule generalises over: which instance-selection property the
/// declaration states (the two tag SETS and the two flat filter lists), how many groups a set
/// declares (one, two) and how many filters a group holds (one, two).
#[tokio::test]
async fn a_deployment_group_is_created_with_the_instance_selection_it_declares() {
    struct Row {
        case: &'static str,
        stack: &'static str,
        /// The property the declaration states, and the value it states for it.
        property: &'static str,
        declared: fn() -> Value,
        /// The member CodeDeploy reports it under, and the value it must report.
        reported: &'static str,
        expected: fn() -> Value,
        /// The member that must be ABSENT, since the declaration states the other form.
        absent: &'static str,
    }
    let rows: &[Row] = &[
        Row {
            case: "one tag group of two Amazon EC2 filters",
            stack: "cd-sel-set-one",
            property: "Ec2TagSet",
            declared: || {
                json!({"Ec2TagSetList": [{"Ec2TagGroup": [
                    {"Key": "stage", "Value": "prod", "Type": "KEY_AND_VALUE"},
                    {"Key": "tier", "Value": "web", "Type": "KEY_AND_VALUE"},
                ]}]})
            },
            reported: "ec2TagSet",
            expected: || {
                json!({"ec2TagSetList": [[
                    {"Key": "stage", "Value": "prod", "Type": "KEY_AND_VALUE"},
                    {"Key": "tier", "Value": "web", "Type": "KEY_AND_VALUE"},
                ]]})
            },
            absent: "ec2TagFilters",
        },
        Row {
            case: "two tag groups of one Amazon EC2 filter each",
            stack: "cd-sel-set-two",
            property: "Ec2TagSet",
            declared: || {
                json!({"Ec2TagSetList": [
                    {"Ec2TagGroup": [{"Key": "stage", "Value": "prod", "Type": "KEY_AND_VALUE"}]},
                    {"Ec2TagGroup": [{"Key": "tier", "Value": "web", "Type": "KEY_AND_VALUE"}]},
                ]})
            },
            reported: "ec2TagSet",
            expected: || {
                json!({"ec2TagSetList": [
                    [{"Key": "stage", "Value": "prod", "Type": "KEY_AND_VALUE"}],
                    [{"Key": "tier", "Value": "web", "Type": "KEY_AND_VALUE"}],
                ]})
            },
            absent: "ec2TagFilters",
        },
        Row {
            case: "the flat Amazon EC2 filter list",
            stack: "cd-sel-filters",
            property: "Ec2TagFilters",
            declared: || json!([{"Key": "stage", "Value": "prod", "Type": "KEY_AND_VALUE"}]),
            reported: "ec2TagFilters",
            expected: || json!([{"Key": "stage", "Value": "prod", "Type": "KEY_AND_VALUE"}]),
            absent: "ec2TagSet",
        },
        Row {
            case: "one on-premises tag group",
            stack: "cd-sel-onprem-set",
            property: "OnPremisesTagSet",
            declared: || {
                json!({"OnPremisesTagSetList": [{"OnPremisesTagGroup": [
                    {"Key": "rack", "Value": "a1", "Type": "KEY_AND_VALUE"},
                ]}]})
            },
            reported: "onPremisesTagSet",
            expected: || {
                json!({"onPremisesTagSetList": [[
                    {"Key": "rack", "Value": "a1", "Type": "KEY_AND_VALUE"},
                ]]})
            },
            absent: "onPremisesInstanceTagFilters",
        },
        Row {
            case: "the flat on-premises filter list",
            stack: "cd-sel-onprem-filters",
            property: "OnPremisesInstanceTagFilters",
            declared: || json!([{"Key": "rack", "Value": "a1", "Type": "KEY_AND_VALUE"}]),
            reported: "onPremisesInstanceTagFilters",
            expected: || json!([{"Key": "rack", "Value": "a1", "Type": "KEY_AND_VALUE"}]),
            absent: "onPremisesTagSet",
        },
    ];

    for row in rows {
        let case = row.case;
        let router = emulator();
        let application = format!("{}-app", row.stack);
        let group = format!("{}-group", row.stack);
        let mut properties = serde_json::Map::new();
        properties.insert("ApplicationName".to_string(), json!({"Ref": "App"}));
        properties.insert("DeploymentGroupName".to_string(), json!(group));
        properties.insert(
            "ServiceRoleArn".to_string(),
            json!({"Fn::GetAtt": ["DeployRole", "Arn"]}),
        );
        properties.insert(row.property.to_string(), (row.declared)());
        let body = template(json!({
            "DeployRole": deploy_role(row.stack),
            "App": {
                "Type": "AWS::CodeDeploy::Application",
                "Properties": {"ApplicationName": application, "ComputePlatform": "Server"},
            },
            "Group": {
                "Type": "AWS::CodeDeploy::DeploymentGroup",
                "Properties": Value::Object(properties),
            },
        }));
        let status = created(&router, case, row.stack, &body).await;
        assert_eq!(
            status, "CREATE_COMPLETE",
            "case {case:?}: expected the stack to create, got {status:?} ({:?})",
            resource_event_reason(&router, row.stack, "Group", "CREATE_FAILED").await
        );
        let reported = deployment_group(&router, case, &application, &group).await;
        assert_eq!(
            reported.get(row.reported).cloned().unwrap_or(Value::Null),
            (row.expected)(),
            "case {case:?}: expected CodeDeploy to hold the declared {} as {}, got {reported}",
            row.property,
            row.reported
        );
        assert!(
            reported.get(row.absent).is_none_or(Value::is_null),
            "case {case:?}: expected no {} on a group declaring {}, got {reported}",
            row.absent,
            row.property
        );
    }
}

/// RULE: a change that states only properties the owning service publishes a call to write on
/// a resource that EXISTS is applied to the resource the stack created rather than replacing
/// it — the stack reaches `UPDATE_COMPLETE`, the resource keeps the identifier CodeDeploy
/// minted for it, and the new value is what that service reports.
///
/// The rows span what the rule generalises over: which resource is changed (an application, a
/// deployment group) and which kind of property (the tag set CodeDeploy holds through its own
/// tagging calls, an instance-selection list `UpdateDeploymentGroup` carries, the deployment
/// configuration it also carries).
#[tokio::test]
async fn an_in_place_change_keeps_the_codedeploy_resource_it_changes() {
    let stack = "cd-in-place";
    let case = "an application and a deployment group changed in place";
    let router = emulator();
    let application = format!("{stack}-app");
    let group = format!("{stack}-group");
    // Each revision of the template: the tag the application carries, and the filter key and
    // deployment configuration the group selects its instances and paces its deployments by.
    let body = |tag: &str, filter: &str, configuration: &str| {
        template(json!({
            "DeployRole": deploy_role(stack),
            "App": {
                "Type": "AWS::CodeDeploy::Application",
                "Properties": {
                    "ApplicationName": application,
                    "ComputePlatform": "Server",
                    "Tags": [{"Key": "owner", "Value": tag}],
                },
            },
            "Group": {
                "Type": "AWS::CodeDeploy::DeploymentGroup",
                "Properties": {
                    "ApplicationName": {"Ref": "App"},
                    "DeploymentGroupName": group,
                    "ServiceRoleArn": {"Fn::GetAtt": ["DeployRole", "Arn"]},
                    "DeploymentConfigName": configuration,
                    "Ec2TagFilters": [
                        {"Key": filter, "Value": "prod", "Type": "KEY_AND_VALUE"},
                    ],
                },
            },
        }))
    };
    let status = created(
        &router,
        case,
        stack,
        &body("platform", "stage", "CodeDeployDefault.AllAtOnce"),
    )
    .await;
    assert_eq!(
        status, "CREATE_COMPLETE",
        "case {case:?}: expected the stack to create, got {status:?}"
    );
    let application_id = codedeploy_ok(
        &router,
        case,
        "GetApplication",
        &json!({"applicationName": application}),
    )
    .await["application"]["applicationId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let group_id = deployment_group(&router, case, &application, &group).await
        ["deploymentGroupId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !application_id.is_empty() && !group_id.is_empty(),
        "case {case:?}: expected CodeDeploy to have minted both identifiers, got \
         {application_id:?} and {group_id:?}"
    );

    // Each update states ONE change, and each is to be applied where the resources stand.
    let updates: &[(&str, &str, &str, &str)] = &[
        (
            "only the application's tags",
            "finance",
            "stage",
            "CodeDeployDefault.AllAtOnce",
        ),
        (
            "only the group's instance filter",
            "finance",
            "tier",
            "CodeDeployDefault.AllAtOnce",
        ),
        (
            "only the group's deployment configuration",
            "finance",
            "tier",
            "CodeDeployDefault.HalfAtATime",
        ),
    ];
    for (changed, tag, filter, configuration) in updates {
        let case = format!("{case}: {changed}");
        let case = case.as_str();
        let status = updated(&router, case, stack, &body(tag, filter, configuration)).await;
        assert_eq!(
            status,
            "UPDATE_COMPLETE",
            "case {case:?}: expected the update to complete, got {status:?} ({:?} / {:?})",
            resource_event_reason(&router, stack, "App", "UPDATE_FAILED").await,
            resource_event_reason(&router, stack, "Group", "UPDATE_FAILED").await,
        );
        // The application is the one CodeDeploy minted, carrying the tag the template now
        // states.
        let reported = codedeploy_ok(
            &router,
            case,
            "GetApplication",
            &json!({"applicationName": application}),
        )
        .await;
        assert_eq!(
            reported["application"]["applicationId"]
                .as_str()
                .unwrap_or_default(),
            application_id,
            "case {case:?}: expected the application to keep its id, got {reported}"
        );
        let tags = codedeploy_ok(
            &router,
            case,
            "ListTagsForResource",
            &json!({"ResourceArn": format!(
                "arn:aws:codedeploy:{REGION}:{}:application:{application}",
                engine::emulator_account_id(),
            )}),
        )
        .await;
        let owner = tags["Tags"]
            .as_array()
            .and_then(|held| {
                held.iter()
                    .find(|entry| entry.get("Key").and_then(Value::as_str) == Some("owner"))
            })
            .and_then(|entry| entry.get("Value").and_then(Value::as_str))
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            owner, *tag,
            "case {case:?}: expected the application to carry the declared tag, got {tags}"
        );
        // ...and the group is the one that service minted, carrying the filter and the
        // configuration the template now states.
        let reported = deployment_group(&router, case, &application, &group).await;
        assert_eq!(
            reported["deploymentGroupId"].as_str().unwrap_or_default(),
            group_id,
            "case {case:?}: expected the group to keep its id, got {reported}"
        );
        assert_eq!(
            reported["ec2TagFilters"],
            json!([{"Key": filter, "Value": "prod", "Type": "KEY_AND_VALUE"}]),
            "case {case:?}: expected the declared filter, got {reported}"
        );
        assert_eq!(
            reported["deploymentConfigName"].as_str().unwrap_or_default(),
            *configuration,
            "case {case:?}: expected the declared deployment configuration, got {reported}"
        );
    }
}

/// RULE: a create whose identifier the owning service already holds a resource under is
/// reported with the resource HANDLER's own already-exists sentence — `Resource of type
/// '<type>' with identifier '<identifier>' already exists.` quoted in the provider envelope
/// under the `AlreadyExists` class — where the identifier is every part a client names one
/// resource of the type by: the name for an application, and the application and the group's
/// own name joined for a deployment group.
///
/// The collision is reached by RENAMING the resource the stack manages onto a name a client
/// took outside any stack: the create half of that replacement is the create the owning service
/// refuses, which is what CloudFormation reports on the resource.
///
/// The rows span what the rule generalises over: the resource type, and how many parts its
/// identifier has.
#[tokio::test]
async fn a_create_onto_a_taken_codedeploy_name_reports_the_handler_sentence() {
    struct Row {
        case: &'static str,
        stack: &'static str,
        /// The logical id of the resource that collides, and its type.
        logical_id: &'static str,
        resource_type: &'static str,
    }
    let rows: &[Row] = &[
        Row {
            case: "an application renamed onto a name a client already took",
            stack: "cd-taken-app",
            logical_id: "App",
            resource_type: "AWS::CodeDeploy::Application",
        },
        Row {
            case: "a deployment group renamed onto a name its application already holds",
            stack: "cd-taken-group",
            logical_id: "Group",
            resource_type: "AWS::CodeDeploy::DeploymentGroup",
        },
    ];
    for row in rows {
        let case = row.case;
        let router = emulator();
        let collides_on_the_group = row.logical_id == "Group";
        let application = format!("{}-app", row.stack);
        let group = format!("{}-group", row.stack);
        // The names the CLIENT took outside any stack, which the rename then collides with.
        let taken_application = format!("{application}-other");
        let taken_group = format!("{group}-other");
        codedeploy_ok(
            &router,
            case,
            "CreateApplication",
            &json!({
                "applicationName": if collides_on_the_group {
                    application.clone()
                } else {
                    taken_application.clone()
                },
                "computePlatform": "Server",
            }),
        )
        .await;
        // The stack, whose own resource the update then renames onto the taken name. The
        // group's case names its application rather than declaring it, since that application
        // is the client's.
        let body = |application_name: &str, group_name: &str| {
            if collides_on_the_group {
                template(json!({
                    "DeployRole": deploy_role(row.stack),
                    "Group": {
                        "Type": "AWS::CodeDeploy::DeploymentGroup",
                        "Properties": {
                            "ApplicationName": application_name,
                            "DeploymentGroupName": group_name,
                            "ServiceRoleArn": {"Fn::GetAtt": ["DeployRole", "Arn"]},
                            "DeploymentConfigName": "CodeDeployDefault.AllAtOnce",
                        },
                    },
                }))
            } else {
                template(json!({
                    "App": {
                        "Type": "AWS::CodeDeploy::Application",
                        "Properties": {
                            "ApplicationName": application_name,
                            "ComputePlatform": "Server",
                        },
                    },
                }))
            }
        };
        let status = created(&router, case, row.stack, &body(&application, &group)).await;
        assert_eq!(
            status, "CREATE_COMPLETE",
            "case {case:?}: expected the stack to create, got {status:?}"
        );
        // The GROUP the client holds, created once the stack's own role exists — a deployment
        // group names a role CodeDeploy can assume, and that role is the stack's.
        if collides_on_the_group {
            codedeploy_ok(
                &router,
                case,
                "CreateDeploymentGroup",
                &json!({
                    "applicationName": application,
                    "deploymentGroupName": taken_group,
                    "serviceRoleArn": format!(
                        "arn:aws:iam::{}:role/{}-deploy",
                        engine::emulator_account_id(),
                        row.stack,
                    ),
                    "deploymentConfigName": "CodeDeployDefault.AllAtOnce",
                }),
            )
            .await;
        }

        // ---- The update that renames the stack's own resource onto the taken name.
        let renamed = if collides_on_the_group {
            body(&application, &taken_group)
        } else {
            body(&taken_application, &group)
        };
        let status = updated(&router, case, row.stack, &renamed).await;
        assert_eq!(
            status, "UPDATE_ROLLBACK_COMPLETE",
            "case {case:?}: expected the rename to roll back, got {status:?}"
        );
        let identifier = if collides_on_the_group {
            format!("{application}|{taken_group}")
        } else {
            taken_application.clone()
        };
        let reason =
            resource_event_reason(&router, row.stack, row.logical_id, "UPDATE_FAILED").await;
        let head = format!(
            "Resource handler returned message: \"Resource of type '{}' with identifier '{}' \
             already exists.\" (RequestToken: ",
            row.resource_type, identifier
        );
        assert!(
            reason.starts_with(&head) && reason.ends_with(", HandlerErrorCode: AlreadyExists)"),
            "case {case:?}: expected the handler's already-exists report over {identifier:?}, \
             got {reason:?}"
        );
    }
}

/// RULE: a stack whose template declares a deployment group under a name its application
/// already holds fails CloudFormation's name validation: the stack ends `ROLLBACK_COMPLETE`
/// and its validation results carry exactly one `NAME_CONFLICT_VALIDATION` row for that logical
/// resource, reporting the already-exists sentence over the identifier a client names one group
/// by — the application and the group's own name joined — at the `Resources` entry the template
/// declared it under.
#[tokio::test]
async fn a_duplicate_deployment_group_name_fails_the_name_validation() {
    let case = "a second stack claiming the first stack's deployment group name";
    let router = emulator();
    let application = "cd-claim-app";
    let group = "cd-claim-group";
    let holder = "cd-claim-holder";
    let claimant = "cd-claim-second";
    let declaration = |stack: &str, logical_id: &str, declares_the_application: bool| {
        let mut resources = serde_json::Map::new();
        resources.insert("DeployRole".to_string(), deploy_role(stack));
        if declares_the_application {
            resources.insert(
                "App".to_string(),
                json!({
                    "Type": "AWS::CodeDeploy::Application",
                    "Properties": {"ApplicationName": application, "ComputePlatform": "Server"},
                }),
            );
        }
        resources.insert(
            logical_id.to_string(),
            json!({
                "Type": "AWS::CodeDeploy::DeploymentGroup",
                "Properties": {
                    "ApplicationName": application,
                    "DeploymentGroupName": group,
                    "ServiceRoleArn": {"Fn::GetAtt": ["DeployRole", "Arn"]},
                    "DeploymentConfigName": "CodeDeployDefault.AllAtOnce",
                },
            }),
        );
        template(Value::Object(resources))
    };
    // The stack that holds the name. Its own application is declared by name, so the second
    // stack's group names the same application without depending on this stack.
    let status = created(&router, case, holder, &declaration(holder, "Group", true)).await;
    assert_eq!(
        status, "CREATE_COMPLETE",
        "case {case:?}: expected the holding stack to create, got {status:?}"
    );

    // ...and the stack that claims it, which declares the GROUP alone: the application is the
    // first stack's, so the only name this one asks for is the group's.
    let status = created(&router, case, claimant, &declaration(claimant, "Claim", false)).await;
    assert_eq!(
        status, "ROLLBACK_COMPLETE",
        "case {case:?}: expected the claiming stack to roll back, got {status:?}"
    );
    let rows = validation_rows(&router, case, claimant).await;
    let expected = vec![(
        "Claim".to_string(),
        "NAME_CONFLICT_VALIDATION".to_string(),
        "FAILED".to_string(),
        "FAIL".to_string(),
        format!(
            "Resource of type 'AWS::CodeDeploy::DeploymentGroup' with identifier \
             '{application}|{group}' already exists."
        ),
        "/Resources/Claim".to_string(),
    )];
    assert_eq!(
        rows, expected,
        "case {case:?}: expected the name-conflict validation row, got {rows:?}"
    );
}

/// RULE: an `AWS::Lambda::Alias` whose declaration carries a `CodeDeployLambdaAliasUpdate`
/// `UpdatePolicy` is not moved by CloudFormation at all: every update of it is carried out by a
/// CodeDeploy deployment in the group the policy names — one deployment per update, whether or
/// not the version moves, which is the behaviour recorded for a second update that changed the
/// alias's description alone — and the stack reaches `UPDATE_COMPLETE` only once CodeDeploy
/// reports that deployment succeeded. A deployment that cannot be carried out fails the
/// resource's update instead, and the alias is left invoking the version it already invoked.
///
/// The rows span what the rule generalises over: whether the policy names a deployment group
/// CodeDeploy can deploy to; and the healthy row goes on to a change that moves NO traffic.
#[tokio::test]
async fn an_alias_update_policy_hands_the_traffic_shift_to_a_codedeploy_deployment() {
    struct Row {
        case: &'static str,
        stack: &'static str,
        /// Whether the policy names the group the template declares, or one nothing holds.
        names_the_declared_group: bool,
        /// The status the update settles in, and the version the alias invokes afterwards.
        settles_in: &'static str,
        invokes_afterwards: &'static str,
    }
    let rows: &[Row] = &[
        Row {
            case: "the policy's own deployment group",
            stack: "cd-alias-shift",
            names_the_declared_group: true,
            settles_in: "UPDATE_COMPLETE",
            invokes_afterwards: "2",
        },
        Row {
            case: "a deployment group CodeDeploy does not hold",
            stack: "cd-alias-missing",
            names_the_declared_group: false,
            settles_in: "UPDATE_ROLLBACK_COMPLETE",
            invokes_afterwards: "1",
        },
    ];
    for row in rows {
        let case = row.case;
        let router = emulator();
        let application = format!("{}-app", row.stack);
        let group = format!("{}-group", row.stack);
        let function = format!("{}-fn", row.stack);
        given_function(&router, case, &function).await;
        let named_group = if row.names_the_declared_group {
            group.clone()
        } else {
            format!("{group}-elsewhere")
        };
        let body = |version: &str| {
            template(json!({
                "DeployRole": deploy_role(row.stack),
                "App": {
                    "Type": "AWS::CodeDeploy::Application",
                    "Properties": {"ApplicationName": application, "ComputePlatform": "Lambda"},
                },
                "Group": {
                    "Type": "AWS::CodeDeploy::DeploymentGroup",
                    "Properties": {
                        "ApplicationName": {"Ref": "App"},
                        "DeploymentGroupName": group,
                        "ServiceRoleArn": {"Fn::GetAtt": ["DeployRole", "Arn"]},
                        "DeploymentConfigName": ALL_AT_ONCE,
                    },
                },
                "Alias": {
                    "Type": "AWS::Lambda::Alias",
                    "Properties": {
                        "FunctionName": function,
                        "Name": ALIAS,
                        "FunctionVersion": version,
                    },
                    "UpdatePolicy": {
                        "CodeDeployLambdaAliasUpdate": {
                            "ApplicationName": {"Ref": "App"},
                            "DeploymentGroupName": named_group,
                        },
                    },
                },
            }))
        };
        let status = created(&router, case, row.stack, &body("1")).await;
        assert_eq!(
            status, "CREATE_COMPLETE",
            "case {case:?}: expected the stack to create, got {status:?} ({:?})",
            resource_event_reason(&router, row.stack, "Alias", "CREATE_FAILED").await
        );
        let before = deployments_of(&router, case, &application, &group).await;
        assert!(
            before.is_empty(),
            "case {case:?}: expected the create to run no deployment, got {before:?}"
        );

        // ---- The update that changes the version the alias invokes.
        let status = updated(&router, case, row.stack, &body("2")).await;
        assert_eq!(
            status, row.settles_in,
            "case {case:?}: expected the update to settle {:?}, got {status:?} ({:?})",
            row.settles_in,
            resource_event_reason(&router, row.stack, "Alias", "UPDATE_FAILED").await
        );
        let after = deployments_of(&router, case, &application, &group).await;
        let expected_deployments = usize::from(row.names_the_declared_group);
        assert_eq!(
            after.len(),
            expected_deployments,
            "case {case:?}: expected {expected_deployments} deployment(s) in the group, got \
             {after:?}"
        );
        if let Some(deployment) = after.first() {
            let info = codedeploy_ok(
                &router,
                case,
                "GetDeployment",
                &json!({"deploymentId": deployment}),
            )
            .await;
            assert_eq!(
                info["deploymentInfo"]["status"].as_str().unwrap_or_default(),
                "Succeeded",
                "case {case:?}: expected the update to wait for the deployment, got {info}"
            );
            assert_eq!(
                info["deploymentInfo"]["applicationName"]
                    .as_str()
                    .unwrap_or_default(),
                application,
                "case {case:?}: expected the deployment to be the policy's, got {info}"
            );
        }
        // ...and the version the alias invokes, which only the deployment moves.
        let (invoked, routing) = alias_state(&router, &function, ALIAS).await;
        assert_eq!(
            invoked.as_deref(),
            Some(row.invokes_afterwards),
            "case {case:?}: expected the alias to invoke version {:?}, got {invoked:?}",
            row.invokes_afterwards
        );
        assert!(
            routing.is_none_or(|config| config
                .get("AdditionalVersionWeights")
                .is_none_or(|weights| weights.as_object().is_none_or(serde_json::Map::is_empty))),
            "case {case:?}: expected no weighted routing once the shift is through"
        );
        // A group nothing holds is one CodeDeploy will not deploy to, which is what failed the
        // update: the read of its deployments refuses as that service refuses a group it does
        // not hold.
        if !row.names_the_declared_group {
            let (status, payload) = codedeploy(
                &router,
                "ListDeployments",
                &json!({"applicationName": application, "deploymentGroupName": named_group}),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the missing group to be refused, got {status} with \
                 {payload}"
            );
            continue;
        }

        // ---- A change to the alias that moves NO traffic: the alias is still one CodeDeploy
        // deploys, so the update goes through a deployment of its own.
        let described = template(json!({
            "DeployRole": deploy_role(row.stack),
            "App": {
                "Type": "AWS::CodeDeploy::Application",
                "Properties": {"ApplicationName": application, "ComputePlatform": "Lambda"},
            },
            "Group": {
                "Type": "AWS::CodeDeploy::DeploymentGroup",
                "Properties": {
                    "ApplicationName": {"Ref": "App"},
                    "DeploymentGroupName": group,
                    "ServiceRoleArn": {"Fn::GetAtt": ["DeployRole", "Arn"]},
                    "DeploymentConfigName": ALL_AT_ONCE,
                },
            },
            "Alias": {
                "Type": "AWS::Lambda::Alias",
                "Properties": {
                    "FunctionName": function,
                    "Name": ALIAS,
                    "FunctionVersion": "2",
                    "Description": "the release that is already live",
                },
                "UpdatePolicy": {
                    "CodeDeployLambdaAliasUpdate": {
                        "ApplicationName": {"Ref": "App"},
                        "DeploymentGroupName": named_group,
                    },
                },
            },
        }));
        let status = updated(&router, case, row.stack, &described).await;
        assert_eq!(
            status, "UPDATE_COMPLETE",
            "case {case:?}: expected the description-only update to complete, got {status:?} \
             ({:?})",
            resource_event_reason(&router, row.stack, "Alias", "UPDATE_FAILED").await
        );
        let described_deployments = deployments_of(&router, case, &application, &group).await;
        assert_eq!(
            described_deployments.len(),
            2,
            "case {case:?}: expected the description-only update to run a deployment of its \
             own, got {described_deployments:?}"
        );
        let (invoked, _) = alias_state(&router, &function, ALIAS).await;
        assert_eq!(
            invoked.as_deref(),
            Some("2"),
            "case {case:?}: expected the alias to stay on the version it invoked, got \
             {invoked:?}"
        );
    }
}
