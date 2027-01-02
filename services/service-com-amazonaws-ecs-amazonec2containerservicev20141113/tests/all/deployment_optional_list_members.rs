// SPDX-License-Identifier: CC0-1.0

//! The OPTIONAL, default-less LIST members a reported `Deployment` carries, driven end to end
//! over the real wire path (an `awsJson1_1` request through the multi-service router into the
//! mounted service), so what is asserted is what a client sees.
//!
//! THE RULE UNDER TEST: `com.amazonaws.ecs#Deployment` declares four list members that are
//! optional and carry no default — `capacityProviderStrategy`, `serviceConnectResources`,
//! `volumeConfigurations` and `vpcLatticeConfigurations` — so a deployment that holds no entry
//! for one of them does not carry that member AT ALL. "This deployment has no configuration of
//! that kind" and "this deployment has a configuration of that kind, and it is empty" are
//! different answers: a client that branches on whether the member is there is told the first
//! by the member's ABSENCE, where an empty list tells it the second.
//!
//! The rows span what the rule generalises over: which of those members the deployment holds
//! entries for (none of them, one, two at once), and HOW it came to hold none — never
//! configured at all, or configured and then cleared by a call that states the member as an
//! EMPTY LIST, which is the one input that tells a projection writing `[]` apart from one that
//! leaves the member unset. Every row is read back through all three operations that project
//! the same `Deployment`: the create, the update, and `DescribeServices`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{assert_absent, create_cluster, iam, list, ok, ACCOUNT, SIGNED_REGION};
use crate::mutating_request_authorization::emulator;

/// The cluster every service of this suite lives in.
const CLUSTER: &str = "deploymember";

/// The family whose revision declares NO volume configured at launch.
const PLAIN_FAMILY: &str = "deploymemberplain";

/// The family whose revision declares one volume `configuredAtLaunch`, which a service
/// configuring a managed Amazon EBS volume has to name.
const VOLUME_FAMILY: &str = "deploymembervolume";

/// The volume that revision declares, and the one a configuration names.
const VOLUME: &str = "data";

/// The `portMappings` name a VPC Lattice configuration addresses ("The name that you use in
/// the `serviceConnectConfiguration` and the `vpcLatticeConfigurations` of a service" —
/// `PortMapping$name`).
const PORT_NAME: &str = "web";

/// The infrastructure role this account's IAM holds, which Amazon ECS can act as.
const ROLE: &str = "ecsDeploymentMemberRole";

/// The service principal Amazon ECS manages a resource of the account as.
const ECS_PRINCIPAL: &str = "ecs.amazonaws.com";

/// The status of the deployment a service's current rollout is reported under
/// (`Deployment$status`: "PRIMARY: The most recent deployment of a service").
const PRIMARY: &str = "PRIMARY";

/// Every OPTIONAL, default-less list member of `Deployment`, which is what this suite is
/// about. Source: `smithy_query` for shape `com.amazonaws.ecs#Deployment` — these four are
/// its list-typed members, and none of them is `@required` or carries a `@default`.
const OPTIONAL_LIST_MEMBERS: [&str; 4] = [
    "capacityProviderStrategy",
    "serviceConnectResources",
    "volumeConfigurations",
    "vpcLatticeConfigurations",
];

/// The ARN of the infrastructure role, as IAM mints one.
fn role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{ROLE}")
}

/// The trust document that role carries, admitting the principal Amazon ECS manages a
/// resource of the account as.
fn ecs_trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": ECS_PRINCIPAL },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// The `volumeConfigurations` a call carries for the volume the revision declares.
fn volume_configurations() -> Value {
    json!([{
        "name": VOLUME,
        "managedEBSVolume": { "roleArn": role_arn(), "sizeInGiB": 10 },
    }])
}

/// The `vpcLatticeConfigurations` a call carries: the target group the service binds, the
/// port mapping it is bound on, and the role Amazon ECS binds it as.
fn vpc_lattice_configurations() -> Value {
    json!([{
        "roleArn": role_arn(),
        "targetGroupArn":
            format!("arn:aws:vpc-lattice:{SIGNED_REGION}:{ACCOUNT}:targetgroup/tg-0123456789abcdef0"),
        "portName": PORT_NAME,
    }])
}

/// One container declaring the named port mapping a VPC Lattice configuration addresses, and
/// the mount points `mount` names.
fn container(mount: bool) -> Value {
    let mut definition = json!({
        "name": PORT_NAME,
        "image": "public.ecr.aws/nginx/nginx:latest",
        "memory": 128,
        "portMappings": [{ "containerPort": 80, "name": PORT_NAME }],
    });
    if mount {
        definition["mountPoints"] =
            json!([{ "sourceVolume": VOLUME, "containerPath": "/data" }]);
    }
    definition
}

/// The cluster, the infrastructure role and the two revisions every row of this suite runs
/// against: one declaring no volume at all, and one declaring the volume a managed Amazon EBS
/// volume configuration names.
async fn cluster_role_and_revisions(router: &MultiServiceRouter, case: &str) {
    create_cluster(router, CLUSTER, case).await;
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", ROLE.to_string()),
            ("AssumeRolePolicyDocument", ecs_trust_policy()),
        ],
        case,
    )
    .await;
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": PLAIN_FAMILY,
            "containerDefinitions": [container(false)],
        }),
        case,
    )
    .await;
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": VOLUME_FAMILY,
            "volumes": [{ "name": VOLUME, "configuredAtLaunch": true }],
            "containerDefinitions": [container(true)],
        }),
        case,
    )
    .await;
}

/// The deployment a service's current rollout is reported as — the one a client reads the
/// configuration the service runs with off.
fn primary_deployment(service: &Value, case: &str) -> Value {
    list(service, "deployments", case)
        .into_iter()
        .find(|deployment| deployment["status"] == json!(PRIMARY))
        .unwrap_or_else(|| panic!("case {case:?}: expected a {PRIMARY} deployment, got {service}"))
}

/// One service, as `DescribeServices` reports it.
async fn describe(router: &MultiServiceRouter, name: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [name] }),
        case,
    )
    .await;
    list(&body, "services", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the service {name} back, got {body}"))
}

/// Assert that `deployment` carries exactly the entries of `held` for the members named there,
/// and NOTHING AT ALL for every other optional, default-less list member of `Deployment`.
fn carries_only(deployment: &Value, held: &[(&str, Value)], case: &str) {
    for member in OPTIONAL_LIST_MEMBERS {
        match held.iter().find(|(name, _)| *name == member) {
            Some((_, entries)) => assert_eq!(
                &deployment[member], entries,
                "case {case:?}: expected {member} to carry the entries the deployment holds, \
                 got {deployment}"
            ),
            None => assert_absent(deployment, member, case),
        }
    }
}

/// One row: a service created with `configured`, whose deployment then holds `held`, and which
/// an update stating `cleared` leaves holding `held_after`.
struct Row {
    case: &'static str,
    family: &'static str,
    configured: Value,
    held: Vec<(&'static str, Value)>,
    cleared: Value,
    held_after: Vec<(&'static str, Value)>,
}

/// The rows: none of the members configured, each of the two a caller can state on its own,
/// and both at once — and, for each, the members it is left holding once a call states the
/// EMPTY LIST for the ones it may clear (a revision declaring a volume `configuredAtLaunch`
/// keeps its volume configuration, since a service running it may not leave that volume
/// unconfigured).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a service that configures none of them",
            family: PLAIN_FAMILY,
            configured: json!({}),
            held: vec![],
            cleared: json!({ "volumeConfigurations": [], "vpcLatticeConfigurations": [] }),
            held_after: vec![],
        },
        Row {
            case: "a service that configures a VPC Lattice target group",
            family: PLAIN_FAMILY,
            configured: json!({ "vpcLatticeConfigurations": vpc_lattice_configurations() }),
            held: vec![("vpcLatticeConfigurations", vpc_lattice_configurations())],
            cleared: json!({ "vpcLatticeConfigurations": [] }),
            held_after: vec![],
        },
        Row {
            case: "a service that configures a managed Amazon EBS volume",
            family: VOLUME_FAMILY,
            configured: json!({ "volumeConfigurations": volume_configurations() }),
            held: vec![("volumeConfigurations", volume_configurations())],
            cleared: json!({ "vpcLatticeConfigurations": [] }),
            held_after: vec![("volumeConfigurations", volume_configurations())],
        },
        Row {
            case: "a service that configures both of them",
            family: VOLUME_FAMILY,
            configured: json!({
                "volumeConfigurations": volume_configurations(),
                "vpcLatticeConfigurations": vpc_lattice_configurations(),
            }),
            held: vec![
                ("volumeConfigurations", volume_configurations()),
                ("vpcLatticeConfigurations", vpc_lattice_configurations()),
            ],
            cleared: json!({ "vpcLatticeConfigurations": [] }),
            held_after: vec![("volumeConfigurations", volume_configurations())],
        },
    ]
}

/// RULE: see the module docs — a reported `Deployment` carries one of its optional,
/// default-less list members only when it holds entries for it, and leaves the member out
/// entirely when it holds none, whether it was never configured or was cleared by a call
/// stating an empty list.
#[tokio::test]
async fn a_deployment_leaves_out_a_list_member_it_holds_no_entries_for() {
    let case = "the deployment's optional list members";
    let router = emulator();
    cluster_role_and_revisions(&router, case).await;

    for (index, row) in rows().into_iter().enumerate() {
        let name = format!("deploymember{index}");
        let mut request = json!({
            "cluster": CLUSTER,
            "serviceName": name,
            "taskDefinition": row.family,
            "desiredCount": 0,
        });
        crate::ecs_wire::with_members(&mut request, row.configured);

        // The CREATE's own answer, which is the first projection of the deployment a client
        // sees.
        let created = ok(&router, "CreateService", request, row.case).await;
        let case = format!("{} on the create", row.case);
        carries_only(&primary_deployment(&created["service"], &case), &row.held, &case);

        // And the READ of the same service, which projects the same deployment.
        let case = format!("{} on the read", row.case);
        let read = describe(&router, &name, &case).await;
        carries_only(&primary_deployment(&read, &case), &row.held, &case);

        // The UPDATE that states the members it may clear as an EMPTY LIST: what the service
        // then holds for them is nothing, so the deployment leaves them out rather than
        // reporting the empty list the caller sent.
        let mut update = json!({ "cluster": CLUSTER, "service": name });
        crate::ecs_wire::with_members(&mut update, row.cleared);
        let case = format!("{} on the update that clears them", row.case);
        let updated = ok(&router, "UpdateService", update, &case).await;
        carries_only(
            &primary_deployment(&updated["service"], &case),
            &row.held_after,
            &case,
        );

        // Read back once more: the cleared members stay absent for every later caller.
        let case = format!("{} on the read after the clear", row.case);
        let read = describe(&router, &name, &case).await;
        carries_only(&primary_deployment(&read, &case), &row.held_after, &case);
    }
}
