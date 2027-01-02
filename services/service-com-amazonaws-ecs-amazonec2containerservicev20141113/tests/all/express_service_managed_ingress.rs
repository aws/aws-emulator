// SPDX-License-Identifier: CC0-1.0

//! The INGRESS an Express service is published behind, driven end to end over HTTP across Amazon
//! ECS, Amazon EC2 and Elastic Load Balancing v2 on one engine.
//!
//! RULE: `CreateExpressGatewayService` "provisions and configures Application Load Balancers,
//! target groups, security groups, and auto-scaling policies automatically", and the service
//! revision it releases reports what it provisioned:
//! `ServiceRevision$ecsManagedResources` is "the resources created and managed by Amazon ECS when
//! you create an Express service", whose `ingressPaths` are "the ingress paths and endpoints for
//! the Express service" — one entry per entry point, carrying the load balancer, its listener,
//! the rule and the target group, each with the `ManagedResourceStatus` it is in and each naming
//! a resource Elastic Load Balancing's OWN reads answer for. The load balancer is reached at the
//! host the service is published at, so the Express services of one cluster SHARE it and it
//! outlives every one of them but the last.
//!
//! The rows differ along what the rule generalises over: the network the service stands in —
//! which is what its `AccessType` and so its balancer's scheme follow — and the port its
//! container receives traffic on.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::default_network_alb_service::{elb_ok, emulator, gatewayed_vpc, security_group};
use crate::ecs_wire::{
    create_cluster, ec2_element, ec2_form, list, ok, string, POLL_BUDGET, POLL_INTERVAL,
};
use crate::express_gateway_services::infrastructure_role;
use crate::load_balancer_target_groups::{all_texts, first_text};

/// `AccessType`'s two values, and the `LoadBalancerSchemeEnum` value each of them is published
/// behind: a service "publicly accessible from the internet" stands behind an `internet-facing`
/// load balancer and one "reachable only from within the VPC" behind an `internal` one.
const ACCESS_PUBLIC: &str = "PUBLIC";
const ACCESS_PRIVATE: &str = "PRIVATE";
const SCHEME_INTERNET_FACING: &str = "internet-facing";
const SCHEME_INTERNAL: &str = "internal";

/// `ManagedResourceStatus`' `ACTIVE`, which is what a provisioned resource settles in
/// (smithy_query query="shape" shape="ManagedResourceStatus": PROVISIONING, ACTIVE,
/// DEPROVISIONING, DELETED, FAILED).
const ACTIVE: &str = "ACTIVE";

/// The documented default of `ExpressGatewayContainer$containerPort` ("the container port
/// (defaults to 80)") and of `CreateExpressGatewayServiceRequest$healthCheckPath` ("the default
/// health check path is `/ping`").
const DEFAULT_CONTAINER_PORT: i64 = 80;
const DEFAULT_HEALTH_CHECK_PATH: &str = "/ping";

/// The image every service below runs.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// What one of these suites asks `CreateExpressGatewayService` for.
struct Requested<'a> {
    cluster: &'a str,
    name: &'a str,
    subnets: &'a [String],
    security_groups: &'a [String],
    /// `ExpressGatewayContainer$containerPort`, and `None` for a request that names none.
    container_port: Option<i64>,
    /// `healthCheckPath`, and `None` for a request that names none.
    health_check_path: Option<&'a str>,
}

/// One Express service created through the operation a caller calls, as `(the service it
/// reported, its one service revision's ARN)`.
async fn create_express_service(
    router: &MultiServiceRouter,
    requested: &Requested<'_>,
    case: &str,
) -> (Value, String) {
    let mut container = json!({ "image": IMAGE });
    if let Some(port) = requested.container_port {
        container["containerPort"] = json!(port);
    }
    let mut request = json!({
        "cluster": requested.cluster,
        "serviceName": requested.name,
        "infrastructureRoleArn": infrastructure_role(),
        "primaryContainer": container,
        "networkConfiguration": {
            "subnets": requested.subnets,
            "securityGroups": requested.security_groups,
        },
    });
    if let Some(path) = requested.health_check_path {
        request["healthCheckPath"] = json!(path);
    }
    let body = ok(router, "CreateExpressGatewayService", request, case).await;
    let service = body["service"].clone();
    let configuration = list(&service, "activeConfigurations", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected one active configuration, got {body}"));
    let revision = string(&configuration, "serviceRevisionArn", case);
    (service, revision)
}

/// The `ingressPaths` entry the service revision `revision` reports, once every resource of it is
/// `ACTIVE` — the read a client's readiness gate waits on.
async fn active_ingress_path(router: &MultiServiceRouter, revision: &str, case: &str) -> Value {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let body = ok(
            router,
            "DescribeServiceRevisions",
            json!({ "serviceRevisionArns": [revision] }),
            case,
        )
        .await;
        let reported = list(&body, "serviceRevisions", case)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: expected the revision back, got {body}"));
        let paths = list(&reported["ecsManagedResources"], "ingressPaths", case);
        let settled = paths.first().is_some_and(|path| {
            path["loadBalancer"]["status"] == json!(ACTIVE)
                && path["targetGroups"][0]["status"] == json!(ACTIVE)
        });
        if settled {
            assert_eq!(
                paths.len(),
                1,
                "case {case:?}: an Express service publishes one entry point, got {paths:?}"
            );
            return paths[0].clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the revision's load balancer and target group to reach \
             {ACTIVE}, got {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every load balancer ARN Elastic Load Balancing v2 holds for the account.
async fn held_load_balancers(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    all_texts(
        &elb_ok(router, "DescribeLoadBalancers", &[], case).await,
        "LoadBalancerArn",
    )
}

/// Every target group ARN it holds.
async fn held_target_groups(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    all_texts(
        &elb_ok(router, "DescribeTargetGroups", &[], case).await,
        "TargetGroupArn",
    )
}

/// One row of the ingress table: the network its service stands in and the port its container
/// receives traffic on.
struct Row {
    case: &'static str,
    /// The name its cluster and service are built from.
    label: &'static str,
    vpc_cidr: &'static str,
    subnet_cidrs: [&'static str; 2],
    /// Whether its VPC carries internet-bound traffic to an internet gateway, which is what
    /// makes the endpoint it publishes a public one.
    gatewayed: bool,
    access_type: &'static str,
    scheme: &'static str,
    /// `ExpressGatewayContainer$containerPort`, and `None` for a request that names none.
    container_port: Option<i64>,
    /// `healthCheckPath`, and `None` for a request that names none.
    health_check_path: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "a service on public subnets, taking the documented container port",
        label: "ingress-public",
        vpc_cidr: "10.91.0.0/16",
        subnet_cidrs: ["10.91.1.0/24", "10.91.2.0/24"],
        gatewayed: true,
        access_type: ACCESS_PUBLIC,
        scheme: SCHEME_INTERNET_FACING,
        container_port: None,
        health_check_path: None,
    },
    Row {
        case: "a service on private subnets, on a container port and health check path of its own",
        label: "ingress-private",
        vpc_cidr: "10.92.0.0/16",
        subnet_cidrs: ["10.92.1.0/24", "10.92.2.0/24"],
        gatewayed: false,
        access_type: ACCESS_PRIVATE,
        scheme: SCHEME_INTERNAL,
        container_port: Some(8080),
        health_check_path: Some("/healthz"),
    },
];

/// A VPC with two subnets and NO internet gateway — the private counterpart of
/// [`gatewayed_vpc`], built through the same operations a caller calls.
async fn isolated_vpc(
    router: &MultiServiceRouter,
    case: &str,
    vpc_cidr: &str,
    subnet_cidrs: [&str; 2],
) -> (String, Vec<String>) {
    let vpc = ec2_element(
        &ec2_form(router, "CreateVpc", &[("CidrBlock", vpc_cidr)], case).await,
        "vpcId",
        case,
    );
    let mut subnets = Vec::new();
    for (index, cidr) in subnet_cidrs.into_iter().enumerate() {
        let zone = format!("{}{}", crate::ecs_wire::SIGNED_REGION, ["a", "b"][index]);
        subnets.push(ec2_element(
            &ec2_form(
                router,
                "CreateSubnet",
                &[
                    ("VpcId", &vpc),
                    ("CidrBlock", cidr),
                    ("AvailabilityZone", &zone),
                ],
                case,
            )
            .await,
            "subnetId",
            case,
        ));
    }
    (vpc, subnets)
}

/// RULE: the service revision of an Express service reports the ingress Amazon ECS provisioned
/// for it — the load balancer, its listener, the rule and the target group — each `ACTIVE` and
/// each a resource Elastic Load Balancing answers for.
#[tokio::test]
async fn an_express_service_revision_reports_the_ingress_ecs_provisioned() {
    for row in ROWS {
        let case = row.case;
        let router = emulator();
        let (vpc, subnets) = match row.gatewayed {
            true => gatewayed_vpc(&router, case, row.vpc_cidr, row.subnet_cidrs).await,
            false => isolated_vpc(&router, case, row.vpc_cidr, row.subnet_cidrs).await,
        };
        let group = security_group(&router, &vpc, row.label, "the group of the service", case).await;
        create_cluster(&router, row.label, case).await;
        let (service, revision) = create_express_service(
            &router,
            &Requested {
                cluster: row.label,
                name: row.label,
                subnets: &subnets,
                security_groups: std::slice::from_ref(&group),
                container_port: row.container_port,
                health_check_path: row.health_check_path,
            },
            case,
        )
        .await;

        let path = active_ingress_path(&router, &revision, case).await;
        // The entry point the path is for is the service's own, as every configuration of the
        // service reports it.
        let published = list(&service, "activeConfigurations", case)
            .into_iter()
            .next()
            .and_then(|configuration| {
                list(&configuration, "ingressPaths", case).into_iter().next()
            })
            .unwrap_or_else(|| panic!("case {case:?}: expected an entry point, got {service}"));
        for member in ["accessType", "endpoint"] {
            assert_eq!(
                path[member], published[member],
                "case {case:?}: expected the managed path to carry the service's own {member}, \
                 got {path} beside {published}"
            );
        }
        assert_eq!(
            path["accessType"],
            json!(row.access_type),
            "case {case:?}: expected the access type of its network, got {path}"
        );

        let balancer = string(&path["loadBalancer"], "arn", case);
        let listener = string(&path["listener"], "arn", case);
        let rule = string(&path["rule"], "arn", case);
        let target_group = string(&path["targetGroups"][0], "arn", case);
        assert_eq!(
            path["loadBalancer"]["scheme"],
            json!(row.scheme),
            "case {case:?}: expected the scheme its access type is published behind, got {path}"
        );
        assert_eq!(
            list(&path["loadBalancer"], "subnetIds", case),
            subnets.iter().map(|id| json!(id)).collect::<Vec<Value>>(),
            "case {case:?}: expected the balancer on the service's own subnets, got {path}"
        );
        assert_eq!(
            list(&path["loadBalancer"], "securityGroupIds", case),
            vec![json!(group)],
            "case {case:?}: expected the balancer to name the group it is attached to, got {path}"
        );
        let expected_port = row.container_port.unwrap_or(DEFAULT_CONTAINER_PORT);
        for (member, want) in [
            ("port", json!(expected_port)),
            ("healthCheckPort", json!(expected_port)),
            (
                "healthCheckPath",
                json!(row.health_check_path.unwrap_or(DEFAULT_HEALTH_CHECK_PATH)),
            ),
            ("status", json!(ACTIVE)),
        ] {
            assert_eq!(
                path["targetGroups"][0][member], want,
                "case {case:?}: expected the target group's {member} to be {want}, got {path}"
            );
        }
        for member in ["listener", "rule"] {
            assert_eq!(
                path[member]["status"],
                json!(ACTIVE),
                "case {case:?}: expected the {member} to be {ACTIVE}, got {path}"
            );
        }

        // Every ARN names a resource Elastic Load Balancing's OWN reads answer for.
        assert!(
            held_load_balancers(&router, case).await.contains(&balancer),
            "case {case:?}: expected Elastic Load Balancing to hold {balancer}, got {path}"
        );
        assert!(
            held_target_groups(&router, case).await.contains(&target_group),
            "case {case:?}: expected Elastic Load Balancing to hold {target_group}, got {path}"
        );
        // And the group that service holds is health-checked at the path the revision reports
        // for it: what the path states about a resource is what its owner holds.
        let described = elb_ok(
            &router,
            "DescribeTargetGroups",
            &[("TargetGroupArns.member.1", &target_group)],
            case,
        )
        .await;
        assert_eq!(
            first_text(&described, "HealthCheckPath").as_deref(),
            Some(row.health_check_path.unwrap_or(DEFAULT_HEALTH_CHECK_PATH)),
            "case {case:?}: expected the group's own health check path, got {described}"
        );
        let listeners = elb_ok(
            &router,
            "DescribeListeners",
            &[("LoadBalancerArn", &balancer)],
            case,
        )
        .await;
        assert!(
            all_texts(&listeners, "ListenerArn").contains(&listener),
            "case {case:?}: expected the balancer to hold {listener}, got {listeners}"
        );
        let rules = elb_ok(&router, "DescribeRules", &[("ListenerArn", &listener)], case).await;
        assert!(
            all_texts(&rules, "RuleArn").contains(&rule),
            "case {case:?}: expected the listener to hold {rule}, got {rules}"
        );
        // The rule picks the service out by the very host it is published at.
        let host = string(&path, "endpoint", case)
            .split_once("://")
            .map(|(_, authority)| authority.to_string())
            .unwrap_or_default();
        assert!(
            rules.contains(&host),
            "case {case:?}: expected the rule to match the published host {host}, got {rules}"
        );
        // And the target group it forwards to is the one the path reports.
        assert!(
            rules.contains(&target_group),
            "case {case:?}: expected the rule to forward to {target_group}, got {rules}"
        );
    }
}

/// The load balancer and target group one Express service of `cluster` is published behind.
async fn ingress_of(
    router: &MultiServiceRouter,
    cluster: &str,
    name: &str,
    subnets: &[String],
    security_groups: &[String],
    case: &str,
) -> (String, String, String) {
    let (service, revision) = create_express_service(
        router,
        &Requested {
            cluster,
            name,
            subnets,
            security_groups,
            container_port: None,
            health_check_path: None,
        },
        case,
    )
    .await;
    let path = active_ingress_path(router, &revision, case).await;
    (
        string(&service, "serviceArn", case),
        string(&path["loadBalancer"], "arn", case),
        string(&path["targetGroups"][0], "arn", case),
    )
}

/// Delete one Express service and answer nothing — the call that gives its ingress back.
async fn delete_express_service(router: &MultiServiceRouter, service_arn: &str, case: &str) {
    ok(
        router,
        "DeleteExpressGatewayService",
        json!({ "serviceArn": service_arn }),
        case,
    )
    .await;
}

/// RULE: the Express services of one cluster share the load balancer Amazon ECS provisioned for
/// it, each behind a target group of its own — so deleting one takes only its own routing away
/// and the balancer goes with the LAST service published behind it, while another cluster's
/// balancer is untouched throughout.
#[tokio::test]
async fn the_shared_load_balancer_outlives_every_express_service_but_the_last() {
    let case = "two services of one cluster and one of another";
    let router = emulator();
    let (vpc, subnets) = gatewayed_vpc(&router, case, "10.93.0.0/16", ["10.93.1.0/24", "10.93.2.0/24"])
        .await;
    let group = security_group(&router, &vpc, "shared-ingress", "the group of the services", case).await;
    let groups = std::slice::from_ref(&group);
    create_cluster(&router, "shared-one", case).await;
    create_cluster(&router, "shared-two", case).await;

    let (first_arn, first_balancer, first_group) =
        ingress_of(&router, "shared-one", "one", &subnets, groups, case).await;
    let (second_arn, second_balancer, second_group) =
        ingress_of(&router, "shared-one", "two", &subnets, groups, case).await;
    let (other_arn, other_balancer, other_group) =
        ingress_of(&router, "shared-two", "one", &subnets, groups, case).await;

    assert_eq!(
        first_balancer, second_balancer,
        "case {case:?}: expected the two services of one cluster to share its balancer, got \
         {first_balancer} and {second_balancer}"
    );
    assert_ne!(
        first_group, second_group,
        "case {case:?}: expected each service its own target group, got {first_group} twice"
    );
    assert_ne!(
        other_balancer, first_balancer,
        "case {case:?}: expected another cluster its own balancer, got {other_balancer}"
    );

    // The first service goes: only its own routing goes with it.
    delete_express_service(&router, &first_arn, case).await;
    let balancers = held_load_balancers(&router, case).await;
    let target_groups = held_target_groups(&router, case).await;
    assert!(
        balancers.contains(&first_balancer),
        "case {case:?}: expected the shared balancer to outlive the first service, got \
         {balancers:?}"
    );
    assert!(
        !target_groups.contains(&first_group),
        "case {case:?}: expected the deleted service's target group to go with it, got \
         {target_groups:?}"
    );
    assert!(
        target_groups.contains(&second_group) && target_groups.contains(&other_group),
        "case {case:?}: expected every other service's target group to stay, got \
         {target_groups:?}"
    );

    // The LAST service of that cluster goes, and the balancer with it.
    delete_express_service(&router, &second_arn, case).await;
    let balancers = held_load_balancers(&router, case).await;
    let target_groups = held_target_groups(&router, case).await;
    assert!(
        !balancers.contains(&first_balancer),
        "case {case:?}: expected the balancer to go with the last service behind it, got \
         {balancers:?}"
    );
    assert!(
        !target_groups.contains(&second_group),
        "case {case:?}: expected the last service's target group to go with it, got \
         {target_groups:?}"
    );
    assert!(
        balancers.contains(&other_balancer) && target_groups.contains(&other_group),
        "case {case:?}: expected the other cluster's ingress to be untouched, got {balancers:?} \
         and {target_groups:?}"
    );

    // And that other cluster's own last service takes its balancer with it in turn.
    delete_express_service(&router, &other_arn, case).await;
    let balancers = held_load_balancers(&router, case).await;
    assert!(
        !balancers.contains(&other_balancer),
        "case {case:?}: expected the other cluster's balancer to go with its last service, got \
         {balancers:?}"
    );
}
