// SPDX-License-Identifier: CC0-1.0

//! The requests Amazon ECS REFUSES for what one member, or one pair of members, says —
//! driven end to end over the shared wire harness in [`crate::ecs_wire`], the same front door
//! a client uses.
//!
//! The rules under test, each stated by the member that publishes it:
//!
//! 1. A member is held to the LENGTH its own member documents, per operation:
//!    `RunTask$clientToken` is "up to 64 characters", `RunTask$startedBy` "up to 128 letters
//!    ... are allowed" and `StartTask$startedBy` up to 36, so the same text is served by one
//!    placement and refused by the other — each in the sentence that member's own bound is
//!    stated in.
//! 2. A request may not ask a resource to carry more tags than one may hold ("Maximum number
//!    of tags per resource - 50"): the request is refused as the CLIENT error it is, with the
//!    one fixed sentence this API states that limit in — whichever operation carried the tags.
//! 3. A deployment MONITOR watches a rollout the ECS scheduler owns, so
//!    `deploymentConfiguration.alarms` turned on under any other deployment controller is
//!    refused ("You can only use the `DeploymentAlarms` method to detect failures when the
//!    `DeploymentController` is set to `ECS`").
//! 4. An `AWS_LAMBDA` lifecycle hook has to name BOTH the function it invokes
//!    (`DeploymentLifecycleHook$hookTargetArn`) and the role it is invoked under
//!    (`DeploymentLifecycleHook$roleArn`: "the IAM role that grants Amazon ECS permission to
//!    call Lambda functions on your behalf"), and one sentence covers either one missing.
//! 5. A container's `resourceRequirements` may only ask for what its own `ResourceType`
//!    documents: Neuron devices are reserved whole ("the value must be `ALL`"), in at most one
//!    container of a task, and only on Managed Instances.
//! 6. A service's `volumeConfigurations` configure the volumes the revision it runs declared
//!    `configuredAtLaunch`, matched by name, and each needs the infrastructure role Amazon ECS
//!    creates the volume as.
//! 7. A `taskDefinition` a call would put to work names the STATE the revision is in, so a
//!    client branching on it can tell a deregistered revision from one being deleted.
//! 8. `ManagedScaling$instanceWarmupPeriod` is accepted up to the maximum the sentence Amazon
//!    ECS refuses a longer one with publishes, and the provider keeps the period it had.
//!
//! Every table spans what its rule generalises over — the length, the count, the controller,
//! the kind of resource, the revision's state — rather than the one request a defect was found
//! on.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    answered, assert_absent, cluster_with_capacity, create_auto_scaling_group, create_cluster, ok,
    refusal, register_capacity, register_definition, service, string,
};

/// The refusal class a request whose PARAMETERS this API will not serve earns.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The class a request this API will not serve at all earns.
const CLIENT_EXCEPTION: &str = "ClientException";

/// The sentence this API states the per-resource tag limit in
/// (`state`'s `TAGS_PER_RESOURCE_LIMIT_MESSAGE`).
const TAG_LIMIT: &str = "Tag Limit Exceeded.";

/// How many tags one resource may carry (`state`'s `MAX_TAGS_PER_RESOURCE`).
const MAX_TAGS: usize = 50;

/// The sentence a deployment lifecycle hook that could not be invoked as configured earns
/// (`state`'s `LAMBDA_HOOK_ARNS_REQUIRED_MESSAGE`).
const LAMBDA_HOOK_ARNS_MISSING: &str =
    "Role arn or Hook Target arn is missing for one or more deployment lifecycle hooks";

/// `tags` holding `count` distinct entries.
fn tags(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| json!({ "key": format!("k{index}"), "value": "v" }))
            .collect(),
    )
}

#[tokio::test]
async fn a_placement_is_refused_for_text_past_the_length_its_own_member_documents() {
    let router = service();
    cluster_with_capacity(&router, "boundscluster", "setup").await;
    register_definition(&router, "boundsfamily", "setup").await;

    // (case, the member, how long the text is, the bound the operation publishes, refused)
    let rows: &[(&str, &str, usize, usize, bool)] = &[
        ("a token at the documented length", "clientToken", 64, 64, false),
        ("a token one character past it", "clientToken", 65, 64, true),
        ("a token far past it", "clientToken", 200, 64, true),
        ("a tag at the documented length", "startedBy", 128, 128, false),
        ("a tag one character past it", "startedBy", 129, 128, true),
        ("a tag far past it", "startedBy", 512, 128, true),
    ];
    for (case, member, length, bound, refused) in rows {
        // Every token is distinct, so a served row is a run of its own rather than a repeat
        // answered out of the idempotency record.
        let text = format!("{}{}", "t".repeat(length - 1), length % 10);
        let mut request = json!({
            "cluster": "boundscluster",
            "taskDefinition": "boundsfamily",
            "launchType": "EC2",
            "count": 1,
        });
        request[*member] = json!(text);
        let (status, parsed) = answered(&router, "RunTask", request).await;
        if !refused {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the placement to be served, got {status} with {parsed}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected the placement to be refused, got {status} with {parsed}"
        );
        // The idempotency token has a sentence of its own, naming the token as the API's prose
        // does and the bound it was weighed against; the other members state the member and its
        // bound.
        let expected = if *member == "clientToken" {
            format!("Client Token must have length less than or equal to {bound}")
        } else {
            format!("{member} longer than {bound}.")
        };
        let code = parsed["__type"].as_str().unwrap_or_default();
        let message = parsed["message"].as_str().unwrap_or_default();
        assert!(
            code.contains(INVALID_PARAMETER) && message == expected,
            "case {case:?}: expected {expected:?}, got {parsed}"
        );
        assert!(
            !message.contains(&text),
            "case {case:?}: the sentence states the rule, not the value, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_start_holds_the_same_tag_to_the_shorter_bound_its_own_member_documents() {
    let router = service();
    create_cluster(&router, "startbounds", "setup").await;
    let instance = register_capacity(&router, "startbounds", "setup").await;
    register_definition(&router, "startboundsfamily", "setup").await;

    // `StartTask$startedBy` publishes "up to 36 letters", where the run publishes 128: the
    // bound travels with the OPERATION, so one placement serves what the other refuses.
    let rows: &[(&str, usize, bool)] = &[
        ("a tag at the length this operation documents", 36, false),
        ("a tag one character past it", 37, true),
        ("a tag the other placement would serve", 128, true),
    ];
    for (case, length, refused) in rows {
        let request = json!({
            "cluster": "startbounds",
            "taskDefinition": "startboundsfamily",
            "containerInstances": [instance.clone()],
            "startedBy": "s".repeat(*length),
        });
        let (status, parsed) = answered(&router, "StartTask", request).await;
        if *refused {
            assert_eq!(
                (status, parsed["message"].as_str().unwrap_or_default()),
                (400, "startedBy longer than 36."),
                "case {case:?}: expected this operation's own bound to be named, got {parsed}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the placement to be served, got {status} with {parsed}"
            );
        }
    }
}

#[tokio::test]
async fn more_tags_than_one_resource_may_hold_is_a_client_error_whichever_call_carried_them() {
    let router = service();
    cluster_with_capacity(&router, "tagscluster", "setup").await;
    register_definition(&router, "tagsfamily", "setup").await;

    // (case, the operation, the request the tags are added to)
    let rows: &[(&str, &str, Value)] = &[
        (
            "a placement",
            "RunTask",
            json!({
                "cluster": "tagscluster",
                "taskDefinition": "tagsfamily",
                "launchType": "EC2",
                "count": 1,
            }),
        ),
        (
            "a cluster create",
            "CreateCluster",
            json!({ "clusterName": "tagged-cluster" }),
        ),
        (
            "a registration",
            "RegisterTaskDefinition",
            json!({
                "family": "taggedfamily",
                "containerDefinitions": [{
                    "name": "web",
                    "image": "public.ecr.aws/nginx/nginx:latest",
                    "memory": 128,
                }],
            }),
        ),
    ];
    for (case, operation, request) in rows {
        // At the limit the call is served; one tag past it is the limit breach, and both are
        // the same request otherwise.
        let mut within = request.clone();
        within["tags"] = tags(MAX_TAGS);
        let (status, parsed) = answered(&router, operation, within).await;
        assert_eq!(
            status, 200,
            "case {case:?} at the limit: expected it to be served, got {status} with {parsed}"
        );
        let mut over = request.clone();
        over["tags"] = tags(MAX_TAGS + 1);
        let (status, parsed) = answered(&router, operation, over).await;
        let code = parsed["__type"].as_str().unwrap_or_default();
        assert!(
            status == 400 && code.contains(CLIENT_EXCEPTION)
                && parsed["message"] == json!(TAG_LIMIT),
            "case {case:?} past the limit: expected a {CLIENT_EXCEPTION} stating the tag \
             limit, got {status} with {parsed}"
        );
    }
}

/// The `deploymentConfiguration` a row carries: the alarms, turned on or off, and whatever
/// else that row names.
fn alarm_configuration(enable: bool) -> Value {
    json!({
        "alarms": {
            "alarmNames": ["rollout-errors"],
            "rollback": true,
            "enable": enable,
        }
    })
}

#[tokio::test]
async fn deployment_alarms_need_the_controller_whose_rollout_they_watch() {
    let router = service();
    cluster_with_capacity(&router, "alarmscluster", "setup").await;
    register_definition(&router, "alarmsfamily", "setup").await;

    // (case, the controller the service deploys through, the alarms, refused)
    //
    // A service the EXTERNAL controller deploys carries no task definition of its own
    // ("a task definition must be specified if the service uses either the ECS or CODE_DEPLOY
    // deployment controllers"), so those rows name none.
    let rows: &[(&str, &str, bool, bool)] = &[
        ("the controller the method is for", "ECS", true, false),
        ("alarms named off under another controller", "EXTERNAL", false, false),
        ("alarms turned on under another controller", "EXTERNAL", true, true),
    ];
    for (index, (case, controller, enable, refused)) in rows.iter().enumerate() {
        let name = format!("alarmsvc{index}");
        let mut request = json!({
            "cluster": "alarmscluster",
            "serviceName": name,
            "desiredCount": 0,
            "deploymentController": { "type": controller },
            "deploymentConfiguration": alarm_configuration(*enable),
        });
        if *controller == "ECS" {
            request["taskDefinition"] = json!("alarmsfamily");
        }
        let (status, parsed) = answered(&router, "CreateService", request).await;
        if *refused {
            let code = parsed["__type"].as_str().unwrap_or_default();
            assert!(
                status == 400 && code.contains(INVALID_PARAMETER),
                "case {case:?}: expected the pair to be refused, got {status} with {parsed}"
            );
            assert!(
                parsed["message"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("ECS"),
                "case {case:?}: expected the controller the method needs to be named, got \
                 {parsed}"
            );
            // Nothing is created for a refused pair.
            let listed = ok(
                &router,
                "ListServices",
                json!({ "cluster": "alarmscluster" }),
                case,
            )
            .await;
            let services = listed["serviceArns"].as_array().cloned().unwrap_or_default();
            assert!(
                !services
                    .iter()
                    .any(|arn| arn.as_str().unwrap_or_default().ends_with(&name)),
                "case {case:?}: a refused create must leave no service, got {listed}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} with {parsed}"
            );
        }
    }
}

#[tokio::test]
async fn a_function_lifecycle_hook_must_name_the_arns_it_is_invoked_with() {
    let router = service();
    cluster_with_capacity(&router, "hookscluster", "setup").await;
    register_definition(&router, "hooksfamily", "setup").await;
    let function = "arn:aws:lambda:us-west-2:000000000000:function:gate";
    let role = "arn:aws:iam::000000000000:role/hooks";

    // The case, the hook's target type, the hook target it names, the role it names, and
    // whether the create is refused.
    type HookRow = (&'static str, Option<&'static str>, Option<&'static str>, Option<&'static str>, bool);

    let rows: &[HookRow] = &[
        (
            "a function hook naming both ARNs",
            Some("AWS_LAMBDA"),
            Some(function),
            Some(role),
            false,
        ),
        ("a function hook naming no target", Some("AWS_LAMBDA"), None, Some(role), true),
        ("a function hook naming no role", Some("AWS_LAMBDA"), Some(function), None, true),
        ("a function hook naming neither", Some("AWS_LAMBDA"), None, None, true),
        ("a hook that names no target type at all", None, None, Some(role), true),
        ("a pause hook, which invokes nothing", Some("PAUSE"), None, None, false),
    ];
    for (index, (case, target_type, target, named_role, refused)) in rows.iter().enumerate() {
        let mut hook = json!({ "lifecycleStages": ["PRE_SCALE_UP"] });
        if let Some(target_type) = target_type {
            hook["targetType"] = json!(target_type);
        }
        if let Some(target) = target {
            hook["hookTargetArn"] = json!(target);
        }
        if let Some(named_role) = named_role {
            hook["roleArn"] = json!(named_role);
        }
        let request = json!({
            "cluster": "hookscluster",
            "serviceName": format!("hooksvc{index}"),
            "taskDefinition": "hooksfamily",
            "desiredCount": 0,
            "deploymentConfiguration": {
                "strategy": "BLUE_GREEN",
                "bakeTimeInMinutes": 0,
                "lifecycleHooks": [hook],
            },
        });
        let (status, parsed) = answered(&router, "CreateService", request).await;
        if *refused {
            let code = parsed["__type"].as_str().unwrap_or_default();
            let message = parsed["message"].as_str().unwrap_or_default();
            assert!(
                status == 400
                    && code.contains(INVALID_PARAMETER)
                    && message == LAMBDA_HOOK_ARNS_MISSING,
                "case {case:?}: expected 400 {INVALID_PARAMETER} {LAMBDA_HOOK_ARNS_MISSING:?}, \
                 got {status} with {parsed}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} with {parsed}"
            );
        }
    }
}

/// A registration of `family` whose container reserves `requirements`, validated against
/// `compatibilities`.
fn neuron_registration(family: &str, requirements: Value, compatibilities: &[&str]) -> Value {
    json!({
        "family": family,
        "requiresCompatibilities": compatibilities,
        "containerDefinitions": [{
            "name": "infer",
            "image": "public.ecr.aws/amazonlinux/amazonlinux:2023",
            "memory": 512,
            "resourceRequirements": requirements,
        }],
    })
}

#[tokio::test]
async fn a_neuron_device_requirement_is_held_to_what_its_own_resource_type_documents() {
    let router = service();
    let managed = ["MANAGED_INSTANCES"];

    // (case, the requirements one container reserves, the compatibilities, the refusal)
    let rows: &[(&str, Value, &[&str], Option<&str>)] = &[
        (
            "every Neuron device on a Managed Instances revision",
            json!([{ "type": "NeuronDevice", "value": "ALL" }]),
            &managed,
            None,
        ),
        (
            "a count of Neuron devices",
            json!([{ "type": "NeuronDevice", "value": "1" }]),
            &managed,
            Some("NeuronDevice resource only supports value 'ALL'."),
        ),
        (
            "the value in the wrong case",
            json!([{ "type": "NeuronDevice", "value": "all" }]),
            &managed,
            Some("NeuronDevice resource only supports value 'ALL'."),
        ),
        (
            "every Neuron device on an EC2 revision",
            json!([{ "type": "NeuronDevice", "value": "ALL" }]),
            &["EC2"],
            Some("Tasks using the EC2 launch type do not support NeuronDevice resource requirements."),
        ),
        (
            "every Neuron device on a revision validated against nothing",
            json!([{ "type": "NeuronDevice", "value": "ALL" }]),
            &[],
            Some("Tasks using the EC2 launch type do not support NeuronDevice resource requirements."),
        ),
        (
            "every Neuron device on a revision validated against both",
            json!([{ "type": "NeuronDevice", "value": "ALL" }]),
            &["MANAGED_INSTANCES", "EC2"],
            None,
        ),
        (
            "a GPU count, which that kind does take",
            json!([{ "type": "GPU", "value": "2" }]),
            &["EC2"],
            None,
        ),
    ];
    for (index, (case, requirements, compatibilities, refusal_message)) in rows.iter().enumerate() {
        let family = format!("neuronfamily{index}");
        let request = neuron_registration(&family, requirements.clone(), compatibilities);
        let (status, parsed) = answered(&router, "RegisterTaskDefinition", request).await;
        match refusal_message {
            Some(expected) => {
                let code = parsed["__type"].as_str().unwrap_or_default();
                assert!(
                    status == 400 && code.contains(CLIENT_EXCEPTION)
                        && parsed["message"] == json!(expected),
                    "case {case:?}: expected {expected:?}, got {status} with {parsed}"
                );
                // No revision is registered for a refused request.
                let listed = ok(
                    &router,
                    "ListTaskDefinitions",
                    json!({ "familyPrefix": family }),
                    case,
                )
                .await;
                assert_eq!(
                    listed["taskDefinitionArns"],
                    json!([]),
                    "case {case:?}: a refused registration must leave no revision, got {listed}"
                );
            }
            None => assert_eq!(
                status, 200,
                "case {case:?}: expected the registration to be served, got {status} with {parsed}"
            ),
        }
    }

    // And the devices are allocated whole to the container that reserves them, so a task may
    // reserve them in at most one of its containers.
    let case = "two containers reserving the devices";
    let reserving = json!([{ "type": "NeuronDevice", "value": "ALL" }]);
    let (code, message) = refusal(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": "neurontwice",
            "requiresCompatibilities": managed,
            "containerDefinitions": [
                {
                    "name": "first",
                    "image": "public.ecr.aws/amazonlinux/amazonlinux:2023",
                    "memory": 512,
                    "resourceRequirements": reserving,
                },
                {
                    "name": "second",
                    "image": "public.ecr.aws/amazonlinux/amazonlinux:2023",
                    "memory": 512,
                    "resourceRequirements": reserving,
                },
            ],
        }),
        case,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (
            CLIENT_EXCEPTION,
            "Only one container in a task can specify NeuronDevice resources."
        ),
        "case {case:?}: expected the one-container rule to be stated, got {code:?} with \
         {message:?}"
    );
}

/// The volume a revision of this suite declares `configuredAtLaunch`.
const LAUNCH_VOLUME: &str = "data";

/// The infrastructure role a managed volume configuration names.
const VOLUME_ROLE: &str = "arn:aws:iam::000000000000:role/ecsInfrastructureRole";

/// A `volumeConfigurations` entry naming `volume`, with the role where `with_role` asks for
/// one.
fn volume_configuration(volume: &str, with_role: bool) -> Value {
    let mut managed = json!({ "sizeInGiB": 10 });
    if with_role {
        managed["roleArn"] = json!(VOLUME_ROLE);
    }
    json!([{ "name": volume, "managedEBSVolume": managed }])
}

#[tokio::test]
async fn a_service_volume_configuration_names_a_volume_the_revision_configures_at_launch() {
    let router = service();
    cluster_with_capacity(&router, "volumescluster", "setup").await;
    ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": "volumesfamily",
            "volumes": [{ "name": LAUNCH_VOLUME, "configuredAtLaunch": true }],
            "containerDefinitions": [{
                "name": "web",
                "image": "public.ecr.aws/nginx/nginx:latest",
                "memory": 128,
                "mountPoints": [{ "sourceVolume": LAUNCH_VOLUME, "containerPath": "/data" }],
            }],
        }),
        "setup",
    )
    .await;

    // (case, the volume the configuration names, whether it names a role, the sentence)
    //
    // The row that names the revision's OWN volume is the positive control: it is refused for
    // the ROLE it asks Amazon ECS to create the volume as — this account holds no such role —
    // which is the next question after the one under test, so the volume itself was matched.
    let unable_to_assume = format!(
        "ECS was unable to assume the configured ECS Infrastructure Role '{VOLUME_ROLE}'. Please \
         verify that the role being passed has the proper trust relationship with Amazon ECS."
    );
    let no_role = "An ECS Infrastructure Role is required for ECS managed EBS volumes. Specify a \
                   roleArn in the managedEBSVolume configuration and try again.";
    let rows: &[(&str, &str, bool, &str)] = &[
        (
            "the volume the revision configures at launch",
            LAUNCH_VOLUME,
            true,
            &unable_to_assume,
        ),
        (
            "the same volume with no infrastructure role at all",
            LAUNCH_VOLUME,
            false,
            no_role,
        ),
        (
            "a volume the revision never declared",
            "elsewhere",
            true,
            "The volume name 'elsewhere' in your request does not have a matching volume in \
             your Task Definition that is configurable at launch.",
        ),
        (
            "a volume named nothing at all",
            "",
            true,
            "The volume name '' in your request does not have a matching volume in your Task \
             Definition that is configurable at launch.",
        ),
    ];
    for (index, (case, volume, with_role, expected)) in rows.iter().enumerate() {
        let (code, message) = refusal(
            &router,
            "CreateService",
            json!({
                "cluster": "volumescluster",
                "serviceName": format!("volumesvc{index}"),
                "taskDefinition": "volumesfamily",
                "desiredCount": 0,
                "volumeConfigurations": volume_configuration(volume, *with_role),
            }),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, *expected),
            "case {case:?}: expected {expected:?}, got {code:?} with {message:?}"
        );
        assert!(
            !message.contains("volumeConfigurations."),
            "case {case:?}: the sentence names no member path, got {message:?}"
        );
        // Nothing is created for any of them.
        let listed = ok(
            &router,
            "ListServices",
            json!({ "cluster": "volumescluster" }),
            case,
        )
        .await;
        assert_eq!(
            listed["serviceArns"],
            json!([]),
            "case {case:?}: a refused create must leave no service, got {listed}"
        );
    }
}

#[tokio::test]
async fn a_revision_a_call_may_not_use_is_refused_naming_the_state_it_is_in() {
    let router = service();
    cluster_with_capacity(&router, "statecluster", "setup").await;
    let arn = register_definition(&router, "statefamily", "setup").await;
    ok(
        &router,
        "DeregisterTaskDefinition",
        json!({ "taskDefinition": arn }),
        "setup",
    )
    .await;

    // A deregistered revision is INACTIVE, and the refusal names that state.
    let case = "a create on a deregistered revision";
    let (code, message) = refusal(
        &router,
        "CreateService",
        json!({
            "cluster": "statecluster",
            "serviceName": "statesvc",
            "taskDefinition": arn,
            "desiredCount": 0,
        }),
        case,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (INVALID_PARAMETER, "TaskDefinition is inactive"),
        "case {case:?}: expected the revision's own state to be named, got {code:?} with \
         {message:?}"
    );

    // And a revision a delete was requested for is DELETE_IN_PROGRESS: a client branching on
    // the state in the message has to tell the two apart (retry against re-register).
    ok(
        &router,
        "DeleteTaskDefinitions",
        json!({ "taskDefinitions": [arn.clone()] }),
        "setup",
    )
    .await;
    let case = "a create on a revision being deleted";
    let (code, message) = refusal(
        &router,
        "CreateService",
        json!({
            "cluster": "statecluster",
            "serviceName": "statesvc",
            "taskDefinition": arn,
            "desiredCount": 0,
        }),
        case,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (INVALID_PARAMETER, "TaskDefinition is delete_in_progress"),
        "case {case:?}: expected the revision's own state to be named, got {code:?} with \
         {message:?}"
    );
}

#[tokio::test]
async fn a_managed_scaling_warmup_period_is_held_to_the_maximum_the_refusal_publishes() {
    let router = service();
    create_cluster(&router, "warmupcluster", "setup").await;
    create_auto_scaling_group(&router, "asg-warmup", "setup").await;

    /// The sentence Amazon ECS publishes that bound in (`state`'s
    /// `MANAGED_SCALING_INSTANCE_WARMUP_PERIOD_MESSAGE`).
    const WARMUP_INVALID: &str = "The managed scaling instance warmup period value is invalid. \
                                  Specify an integer greater than or equal to 0 and less than \
                                  or equal to 9999 and try again.";

    let created = ok(
        &router,
        "CreateCapacityProvider",
        json!({
            "name": "warmupprovider",
            "autoScalingGroupProvider": {
                "autoScalingGroupArn": "asg-warmup",
                "managedScaling": { "status": "ENABLED", "instanceWarmupPeriod": 120 },
            },
        }),
        "setup",
    )
    .await;
    assert_eq!(
        created["capacityProvider"]["autoScalingGroupProvider"]["managedScaling"]
            ["instanceWarmupPeriod"],
        json!(120),
        "case setup: expected the period the create asked for, got {created}"
    );

    // (case, the period the update asks for, refused)
    let rows: &[(&str, i64, bool)] = &[
        ("the smallest period the member takes", 0, false),
        ("one second under it", -1, true),
        ("the largest period the refusal publishes", 9999, false),
        ("one second past it", 10000, true),
        ("far past it", 100_000, true),
    ];
    let mut standing = 9999;
    for (case, period, refused) in rows {
        let request = json!({
            "name": "warmupprovider",
            "autoScalingGroupProvider": {
                "managedScaling": { "status": "ENABLED", "instanceWarmupPeriod": period },
            },
        });
        let (status, parsed) = answered(&router, "UpdateCapacityProvider", request).await;
        if *refused {
            let code = parsed["__type"].as_str().unwrap_or_default();
            assert!(
                status == 400 && code.contains(CLIENT_EXCEPTION)
                    && parsed["message"] == json!(WARMUP_INVALID),
                "case {case:?}: expected the published bounds to be stated, got {status} with \
                 {parsed}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be served, got {status} with {parsed}"
            );
            standing = *period;
        }
        // Whichever way the update went, the provider reports the last period it ACCEPTED: a
        // refused update leaves the stored configuration exactly as it stood.
        let described = ok(
            &router,
            "DescribeCapacityProviders",
            json!({ "capacityProviders": ["warmupprovider"] }),
            case,
        )
        .await;
        let reported = &described["capacityProviders"][0]["autoScalingGroupProvider"]
            ["managedScaling"]["instanceWarmupPeriod"];
        assert_eq!(
            reported,
            &json!(standing),
            "case {case:?}: expected the provider to report {standing}, got {described}"
        );
    }
}

/// The ARN of the service a row of [`describe_service`] reads back, for a suite that needs the
/// stored record rather than the create's own answer.
async fn describe_service(router: &MultiServiceRouter, cluster: &str, name: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeServices",
        json!({ "cluster": cluster, "services": [name] }),
        case,
    )
    .await;
    body["services"][0].clone()
}

#[tokio::test]
async fn a_refused_service_update_leaves_the_deployment_it_was_running() {
    let router = service();
    cluster_with_capacity(&router, "untouched", "setup").await;
    register_definition(&router, "untouchedfamily", "setup").await;
    let created = ok(
        &router,
        "CreateService",
        json!({
            "cluster": "untouched",
            "serviceName": "untouchedsvc",
            "taskDefinition": "untouchedfamily",
            "desiredCount": 0,
        }),
        "setup",
    )
    .await;
    let deployment = string(&created["service"]["deployments"][0], "id", "setup");

    // An update carrying a volume configuration the revision has no volume for is refused,
    // and the service keeps the deployment it was running: AWS starts none when it refuses.
    let case = "an update refused for its volume configuration";
    refusal(
        &router,
        "UpdateService",
        json!({
            "cluster": "untouched",
            "service": "untouchedsvc",
            "volumeConfigurations": volume_configuration("elsewhere", true),
        }),
        case,
    )
    .await;
    let described = describe_service(&router, "untouched", "untouchedsvc", case).await;
    assert_eq!(
        described["deployments"][0]["id"],
        json!(deployment),
        "case {case:?}: expected the service to keep the deployment it had, got {described}"
    );
    // `Deployment$volumeConfigurations` is optional and declares no default, so a deployment
    // that holds no volume configuration does not carry the member at all: "nothing was
    // configured" is told by its ABSENCE, not by an empty list.
    assert_absent(&described["deployments"][0], "volumeConfigurations", case);
}
