// SPDX-License-Identifier: CC0-1.0

//! The INFRASTRUCTURE ROLE a LAUNCH's managed Amazon EBS volume configuration names, driven end
//! to end over the real wire path (an `awsJson1_1` request through the multi-service router into
//! the mounted services), so what is asserted is what a client sees.
//!
//! THE RULE UNDER TEST: `TaskManagedEBSVolumeConfiguration$roleArn` is "the ARN of the IAM role
//! to associate with this volume ... this is the Amazon ECS infrastructure IAM role that is used
//! to manage your Amazon Web Services infrastructure" — Amazon ECS has to ACT AS that role to
//! create the volume the launch configures, so the reference is resolved against the account's
//! own IAM records while the call that configures it is answered. A role the account holds no
//! record of names nothing Amazon ECS could create the volume as: the launch is refused HTTP 400
//! `InvalidParameterException` naming that role, and NO task is placed — rather than accepted and
//! failed later, at a volume attachment no caller is there to be told about. A role the account
//! DOES hold is accepted, and the task carries the volume the configuration described.
//!
//! This is the same rule, read off the launch's own shape, that the service calls are held to for
//! `ServiceManagedEBSVolumeConfiguration$roleArn`
//! ([`crate::service_volume_infrastructure_role`]), so the rows here span what it generalises
//! over on this side: the call that configures the volume (`RunTask` and `StartTask`, the two
//! operations that carry a `TaskVolumeConfiguration`) and the form of the role ARN the
//! configuration names. The role is made the way a client makes it, through IAM's own API against
//! the same shared engine.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, create_infrastructure_role, list, ok, refusal, register_capacity, string,
    ACCOUNT,
};
use crate::mutating_request_authorization::emulator;

/// The cluster every launch below is made in.
const CLUSTER: &str = "launchebsrole";

/// The task-definition family it runs, declaring the volume the launch configures.
const FAMILY: &str = "launchebsroleapp";

/// The volume the revision declares `configuredAtLaunch` and every configuration names.
const VOLUME: &str = "data";

/// The role this account HOLDS, which Amazon ECS can act as.
const HELD_ROLE: &str = "ecsLaunchEbsInfrastructureRole";

/// A role this account holds no record of at all.
const UNHELD_ROLE: &str = "ecsLaunchEbsAbsentRole";

/// The error class a bad parameter earns.
const INVALID_PARAMETER_EXCEPTION: &str = "InvalidParameterException";

/// `Attachment$type` of the volume a launch configured at launch, and the detail naming the role
/// it was configured with — `Attachment$details`: "For Elastic Block Storage, this includes
/// `roleArn`, `deleteOnTermination`, `volumeName`, `volumeId`".
const EBS_ATTACHMENT_TYPE: &str = "AmazonElasticBlockStorage";
const DETAIL_ROLE_ARN: &str = "roleArn";

/// The ARN of an IAM role of this account, as that service mints one.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// The WHOLE sentence Amazon ECS words the refusal of an infrastructure role it cannot act as
/// with: the fixed text it opens with, the role the request named quoted inside it, and the
/// remedy clause it closes with — the trust relationship that role needs with Amazon ECS, the one
/// thing the caller can act on. RECORDED wording; the role's ARN is its only variable part.
fn unable_to_assume_sentence(role_arn: &str) -> String {
    format!(
        "ECS was unable to assume the configured ECS Infrastructure Role '{role_arn}'. Please \
         verify that the role being passed has the proper trust relationship with Amazon ECS."
    )
}

/// The `volumeConfigurations` a launch carries, naming `role` as the role Amazon ECS creates and
/// manages the volume as.
fn volume_configurations(role: &str) -> Value {
    json!([{
        "name": VOLUME,
        "managedEBSVolume": { "roleArn": role, "sizeInGiB": 10 },
    }])
}

/// What every row launches against: the cluster with one container instance registered to it, the
/// infrastructure role this account's IAM HOLDS, and the revision declaring the volume a
/// configuration names ("To configure a volume at launch time, use this task definition revision
/// and specify a `volumeConfigurations` object when calling the ... `RunTask` or `StartTask`
/// APIs" — `Volume$configuredAtLaunch`). Returns the container instance `StartTask` places onto.
async fn cluster_role_and_revision(router: &MultiServiceRouter, case: &str) -> String {
    create_cluster(router, CLUSTER, case).await;
    let instance = register_capacity(router, CLUSTER, case).await;
    // Through IAM's own API, with the trust policy an infrastructure role carries — the one
    // reading of that setup in this crate ([`crate::ecs_wire::create_infrastructure_role`]).
    create_infrastructure_role(router, HELD_ROLE, case).await;
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "volumes": [{ "name": VOLUME, "configuredAtLaunch": true }],
            "containerDefinitions": [{
                "name": "web",
                "image": "public.ecr.aws/nginx/nginx:latest",
                "memory": 128,
                "mountPoints": [{ "sourceVolume": VOLUME, "containerPath": "/data" }],
            }],
        }),
        case,
    )
    .await;
    instance
}

/// The `RunTask` or `StartTask` body configuring the volume with `role`.
fn launch_request(operation: &str, instance: &str, role: &str) -> Value {
    let mut body = json!({
        "cluster": CLUSTER,
        "taskDefinition": FAMILY,
        "volumeConfigurations": volume_configurations(role),
    });
    if operation == "StartTask" {
        body["containerInstances"] = json!([instance]);
    } else {
        body["launchType"] = json!("EC2");
        body["count"] = json!(1);
    }
    body
}

/// How many tasks the cluster holds.
async fn task_count(router: &MultiServiceRouter, case: &str) -> usize {
    let listed = ok(router, "ListTasks", json!({ "cluster": CLUSTER }), case).await;
    list(&listed, "taskArns", case).len()
}

/// The role ARNs the rows below configure the volume with, none of them a role this account's IAM
/// holds: one sentence has to come back for every one of them, differing only in the ARN it
/// quotes.
///
/// They span the forms an IAM role ARN takes — a bare role name, a role under a path
/// (`com.amazonaws.iam#pathType`, a `/`-delimited path the ARN carries before the name), a role of
/// ANOTHER account, a name at the longest IAM admits (`com.amazonaws.iam#roleNameType`, length
/// 1-64) and one using the punctuation that type's pattern admits (`^[\w+=,.@-]+$`) — because the
/// ARN is echoed, so a row that changes its shape or its length is what would catch a message
/// assembled from anything but the request's own value.
fn unheld_role_arns() -> Vec<(&'static str, String)> {
    vec![
        ("a bare role name", role_arn(UNHELD_ROLE)),
        (
            "a role under an IAM path",
            format!("arn:aws:iam::{ACCOUNT}:role/ecs/infrastructure/{UNHELD_ROLE}"),
        ),
        (
            "a role of another account",
            "arn:aws:iam::210987654321:role/ecsLaunchEbsAbsentRole".to_string(),
        ),
        (
            "a role name at the longest IAM admits",
            role_arn(&"e".repeat(64)),
        ),
        (
            "a role name using the punctuation IAM admits",
            role_arn("ecs+ebs=role,v1.0@infra-2"),
        ),
    ]
}

/// RULE: a LAUNCH that configures a managed Amazon EBS volume with an infrastructure role Amazon
/// ECS cannot act as is refused `InvalidParameterException` carrying the WHOLE sentence Amazon ECS
/// words that refusal with — its fixed opening text, the role the request named quoted inside it,
/// and the remedy clause naming the trust relationship that role needs with Amazon ECS — whichever
/// launch carried the configuration and whatever ARN it named, and nothing is placed for it.
#[tokio::test]
async fn an_unassumable_infrastructure_role_refuses_the_launch_and_places_nothing() {
    let case = "the launch refusal";
    let router = emulator();
    let instance = cluster_role_and_revision(&router, case).await;

    for (form, role) in unheld_role_arns() {
        for operation in ["RunTask", "StartTask"] {
            let case = format!("{operation} with {form}");
            let (code, message) = refusal(
                &router,
                operation,
                launch_request(operation, &instance, &role),
                &case,
            )
            .await;
            assert_eq!(
                code, INVALID_PARAMETER_EXCEPTION,
                "case {case:?}: expected the modelled class of a bad parameter, got {code:?} with \
                 {message:?}"
            );
            assert_eq!(
                message,
                unable_to_assume_sentence(&role),
                "case {case:?}: expected the whole refusal Amazon ECS words for a role it cannot \
                 act as, got {message:?}"
            );
            assert_eq!(
                task_count(&router, &case).await,
                0,
                "case {case:?}: a refused launch places no task"
            );
        }
    }
}

/// RULE (the other side of the same one): a launch naming a role the account DOES hold is served,
/// and the task it places carries the volume that role creates — read back through `DescribeTasks`
/// rather than off the launch's own answer.
#[tokio::test]
async fn a_launch_naming_a_role_the_account_holds_is_served_and_carries_the_volume() {
    let case = "the launch control";
    let router = emulator();
    let instance = cluster_role_and_revision(&router, case).await;
    let held = role_arn(HELD_ROLE);

    for operation in ["RunTask", "StartTask"] {
        let case = format!("{operation} naming a role IAM holds");
        let answered = ok(
            &router,
            operation,
            launch_request(operation, &instance, &held),
            &case,
        )
        .await;
        let placed = list(&answered, "tasks", &case);
        assert_eq!(
            placed.len(),
            1,
            "case {case:?}: expected the one task the launch placed, got {answered}"
        );
        let task_arn = string(&placed[0], "taskArn", &case);

        let described = ok(
            &router,
            "DescribeTasks",
            json!({ "cluster": CLUSTER, "tasks": [task_arn.clone()] }),
            &case,
        )
        .await;
        let read = list(&described, "tasks", &case);
        let attachments: Vec<Value> = read
            .first()
            .map(|task| list(task, "attachments", &case))
            .unwrap_or_default();
        let volume_roles: Vec<String> = attachments
            .iter()
            .filter(|attachment| attachment["type"] == json!(EBS_ATTACHMENT_TYPE))
            .flat_map(|attachment| list(attachment, "details", &case))
            .filter(|detail| detail["name"] == json!(DETAIL_ROLE_ARN))
            .filter_map(|detail| detail["value"].as_str().map(ToString::to_string))
            .collect();
        assert_eq!(
            volume_roles,
            vec![held.clone()],
            "case {case:?}: expected the task's volume attachment to name the role it was \
             configured with, got {described}"
        );
    }
}
