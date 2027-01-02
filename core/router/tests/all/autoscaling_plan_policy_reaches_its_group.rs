// SPDX-License-Identifier: CC0-1.0

//! The target tracking scaling policy a scaling plan installs on an Amazon EC2 Auto Scaling
//! GROUP, over the whole mounted service set the binary assembles.
//!
//! The RULE under test: **a scaling instruction names one scalable resource, and "AWS Auto
//! Scaling creates target tracking scaling policies based on the scaling instructions" in the
//! service that OWNS that resource's scaling policies — for the `autoscaling` namespace that
//! is Amazon EC2 Auto Scaling, whose `DescribePolicies` then reports one
//! `TargetTrackingScaling` policy per target tracking configuration on the group the
//! instruction names, in force, under the name the plan derives for it
//! (`AutoScaling-<ScalingPlanName>-<generated id>`) and tracking the configuration in force —
//! and an `UpdateScalingPlan` re-points that same policy while a `DeleteScalingPlan` takes it
//! away, leaving the caller's group itself alone.**
//!
//! Why the suite lives beside the router: three crates have to agree over one engine for any of
//! this to hold. Amazon EC2 holds the launch template and the network the group launches into,
//! Amazon EC2 Auto Scaling owns the group and the policies `DescribePolicies` reports, and AWS
//! Auto Scaling owns the plan that writes them. Every value asserted is read back through the
//! owning service's own API, so the plan can never report a policy nobody holds. The sibling
//! suite `autoscaling_plans_policies_reach_application_auto_scaling` pins the same rule for the
//! namespaces whose policies Application Auto Scaling owns, and this one is where the OTHER
//! owning service is reached; the plan's own rules — what an update puts in force, how a policy
//! is named — are pinned over tables in the plans crate's own suites.
//!
//! The rows differ along what the rule generalises over: which metric the instruction tracks
//! (predefined and customized), the target value the create states, whether scale-in is
//! disabled, and the value the update re-points the policy to.
//!
//! Every wait here ends on the CONDITION a client polls for, never on a span of the clock; the
//! deadline is only there so a convergence that never happens fails the case instead of
//! hanging it.

use std::time::Instant;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::autoscaling_plans_policies_reach_application_auto_scaling::{
    applied, plans, CREATED_MESSAGE, LOOK_AGAIN, SETTLE_DEADLINE, UPDATED_MESSAGE,
};
use crate::cloudwatch_alarm_action_reaches_its_subscribed_queue::{authorization, router};
use crate::query_wire::{block_of, form_encode, nested_members_of, opt_element};

/// The Region the whole wiring lives in: the group, the plan and the policies it installs.
const REGION: &str = "us-east-1";

/// The API versions an ec2Query and an Auto Scaling request carries.
const EC2_API_VERSION: &str = "2016-11-15";
const ASG_VERSION: &str = "2011-01-01";

/// The literal prefix of the name a plan derives for a policy it installs, spelled out here
/// rather than imported, so a wrong constant in the implementation cannot make this suite pass.
const POLICY_NAME_PREFIX: &str = "AutoScaling-";

/// The one `PolicyType` a scaling plan installs, as Amazon EC2 Auto Scaling names it.
const TARGET_TRACKING_SCALING: &str = "TargetTrackingScaling";

/// The `ScalableDimension` of an Auto Scaling group's desired capacity, and the prefix its
/// `ResourceId` carries ("a prefix (autoScalingGroup) followed by the name of a specified Auto
/// Scaling group").
const GROUP_DIMENSION: &str = "autoscaling:autoScalingGroup:DesiredCapacity";
const GROUP_RESOURCE_PREFIX: &str = "autoScalingGroup/";

/// The `ScalingStatusCode` a covered resource reports once the plan is applied to it.
const RESOURCE_ACTIVE: &str = "Active";

/// The capacity window every instruction below states for its group.
const MIN_CAPACITY: i64 = 0;
const MAX_CAPACITY: i64 = 2;

/// The image and instance type the launch template names, and the network it launches into.
const IMAGE_ID: &str = "ami-00000000000000001";
const INSTANCE_TYPE: &str = "t3.micro";
const VPC_CIDR: &str = "10.96.0.0/16";
const SUBNET_CIDR: &str = "10.96.1.0/24";

/// One form body: the action, the API version and the parameters.
fn form(action: &str, version: &str, params: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    body
}

/// One form-wire call against the service whose signing name is `signing_name`, which must
/// answer 200.
async fn form_call(
    router: &MultiServiceRouter,
    case: &str,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", &host)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(signing_name, REGION))
        .body(Bytes::from(form(action, version, params)))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {signing_name} {action}, got {status} with {body}"
    );
    body
}

/// One Amazon EC2 action that must succeed.
async fn ec2(router: &MultiServiceRouter, case: &str, action: &str, params: &[(&str, &str)]) -> String {
    form_call(router, case, "ec2", EC2_API_VERSION, action, params).await
}

/// One Amazon EC2 Auto Scaling action that must succeed.
async fn asg(router: &MultiServiceRouter, case: &str, action: &str, params: &[(&str, &str)]) -> String {
    form_call(router, case, "autoscaling", ASG_VERSION, action, params).await
}

/// The text of one element of an XML answer, or a panic quoting the answer.
fn element_of(case: &str, body: &str, name: &str) -> String {
    opt_element(body, name)
        .unwrap_or_else(|| panic!("case {case:?}: no <{name}> element in {body}"))
}

/// One Auto Scaling group of the caller's, in a network and on a launch template of its own.
async fn given_group(router: &MultiServiceRouter, case: &str, group: &str, tag: &str) {
    let vpc = element_of(
        case,
        &ec2(router, case, "CreateVpc", &[("CidrBlock", VPC_CIDR)]).await,
        "vpcId",
    );
    let subnet = element_of(
        case,
        &ec2(
            router,
            case,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", SUBNET_CIDR),
                ("AvailabilityZone", &format!("{REGION}a")),
            ],
        )
        .await,
        "subnetId",
    );
    let template = format!("{group}-template");
    ec2(
        router,
        case,
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", template.as_str()),
            ("LaunchTemplateData.ImageId", IMAGE_ID),
            ("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
        ],
    )
    .await;
    asg(
        router,
        case,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", group),
            ("MinSize", &MIN_CAPACITY.to_string()),
            ("MaxSize", &MAX_CAPACITY.to_string()),
            ("DesiredCapacity", "0"),
            ("LaunchTemplate.LaunchTemplateName", template.as_str()),
            ("VPCZoneIdentifier", subnet.as_str()),
            ("Tags.member.1.Key", "suite"),
            ("Tags.member.1.Value", tag),
            ("Tags.member.1.PropagateAtLaunch", "false"),
        ],
    )
    .await;
}

/// ONE scaling policy, as a client reads it off `DescribePolicies`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Policy {
    name: String,
    policy_type: String,
    enabled: String,
    predefined_metric: Option<String>,
    customized_metric: Option<(String, String, String)>,
    target_value: String,
    disable_scale_in: Option<String>,
}

/// The policies Amazon EC2 Auto Scaling itself holds on `group`.
async fn held_policies(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<Policy> {
    let body = asg(
        router,
        case,
        "DescribePolicies",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    let listed = block_of(&body, "ScalingPolicies").unwrap_or_default();
    nested_members_of(listed)
        .into_iter()
        .map(|policy| {
            let configuration = block_of(policy, "TargetTrackingConfiguration").unwrap_or_default();
            Policy {
                name: opt_element(policy, "PolicyName").unwrap_or_default(),
                policy_type: opt_element(policy, "PolicyType").unwrap_or_default(),
                enabled: opt_element(policy, "Enabled").unwrap_or_default(),
                predefined_metric: opt_element(configuration, "PredefinedMetricType"),
                customized_metric: opt_element(configuration, "MetricName").map(|metric| {
                    (
                        opt_element(configuration, "Namespace").unwrap_or_default(),
                        metric,
                        opt_element(configuration, "Statistic").unwrap_or_default(),
                    )
                }),
                target_value: opt_element(configuration, "TargetValue").unwrap_or_default(),
                disable_scale_in: opt_element(configuration, "DisableScaleIn"),
            }
        })
        .collect()
}

/// Poll Amazon EC2 Auto Scaling until it holds exactly `wanted` policies on `group`, answering
/// what it held then.
async fn held_until(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    wanted: usize,
) -> Vec<Policy> {
    let started = Instant::now();
    let mut last = Vec::new();
    while started.elapsed() < SETTLE_DEADLINE {
        last = held_policies(router, case, group).await;
        if last.len() == wanted {
            return last;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    panic!(
        "case {case:?}: Amazon EC2 Auto Scaling never held {wanted} policies on {group}, last \
         {last:?}"
    );
}

/// The `(ResourceId, ScalingStatusCode)` pairs the plan reports for the resources it covers.
async fn covered_resources(
    router: &MultiServiceRouter,
    case: &str,
    plan: &str,
) -> Vec<(String, String)> {
    let body = plans(
        router,
        case,
        "DescribeScalingPlanResources",
        &json!({ "ScalingPlanName": plan, "ScalingPlanVersion": 1 }),
    )
    .await;
    body["ScalingPlanResources"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|resource| {
            (
                resource["ResourceId"].as_str().unwrap_or_default().to_string(),
                resource["ScalingStatusCode"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// One target tracking configuration of a row, at `target`.
fn configuration(row: &Row, target: f64) -> Value {
    let mut document = match row.customized {
        Some((namespace, metric, statistic)) => json!({
            "CustomizedScalingMetricSpecification": {
                "Namespace": namespace,
                "MetricName": metric,
                "Statistic": statistic,
            },
            "TargetValue": target,
        }),
        None => json!({
            "PredefinedScalingMetricSpecification": {
                "PredefinedScalingMetricType": row.predefined,
            },
            "TargetValue": target,
        }),
    };
    if let Some(disabled) = row.disable_scale_in {
        document["DisableScaleIn"] = json!(disabled);
    }
    document
}

/// One scaling instruction over `group`, tracking the row's metric at `target`.
fn instruction(row: &Row, group: &str, target: f64) -> Value {
    json!({
        "ServiceNamespace": "autoscaling",
        "ResourceId": format!("{GROUP_RESOURCE_PREFIX}{group}"),
        "ScalableDimension": GROUP_DIMENSION,
        "MinCapacity": MIN_CAPACITY,
        "MaxCapacity": MAX_CAPACITY,
        "TargetTrackingConfigurations": [configuration(row, target)],
    })
}

/// One row of the table: which metric the plan tracks on the group, at which value, and what
/// the update re-points it to.
struct Row {
    case: &'static str,
    group: &'static str,
    plan: &'static str,
    /// The predefined metric the instruction tracks, used when `customized` names none.
    predefined: &'static str,
    /// A customized metric `(Namespace, MetricName, Statistic)`, for the row that tracks one.
    customized: Option<(&'static str, &'static str, &'static str)>,
    /// Whether the instruction disables scale-in, and the text that policy then reports.
    disable_scale_in: Option<bool>,
    /// The target value the create states and the one the update re-points the policy to,
    /// each with the text Amazon EC2 Auto Scaling reports it as.
    created: (f64, &'static str),
    updated: (f64, &'static str),
}

const ROWS: &[Row] = &[
    Row {
        case: "average CPU utilization, raised by the update",
        group: "plan-group-cpu",
        plan: "plan-over-a-group-cpu",
        predefined: "ASGAverageCPUUtilization",
        customized: None,
        disable_scale_in: None,
        created: (40.0, "40.0"),
        updated: (70.0, "70.0"),
    },
    Row {
        case: "bytes received, with scale-in disabled and lowered by the update",
        group: "plan-group-network",
        plan: "plan-over-a-group-network",
        predefined: "ASGAverageNetworkIn",
        customized: None,
        disable_scale_in: Some(true),
        created: (1_048_576.0, "1048576.0"),
        updated: (524_288.0, "524288.0"),
    },
    Row {
        case: "a customized metric of the caller's own",
        group: "plan-group-custom",
        plan: "plan-over-a-group-custom",
        predefined: "ASGAverageCPUUtilization",
        customized: Some(("Acme/Queue", "Backlog", "Average")),
        disable_scale_in: Some(false),
        created: (7.5, "7.5"),
        updated: (12.5, "12.5"),
    },
];

/// Hold one policy to what the row says the plan installed: the plan's own derived name, the
/// one policy type, in force, tracking the row's metric at `target`.
fn assert_policy(case: &str, policy: &Policy, plan: &str, target: &str) {
    let prefix = format!("{POLICY_NAME_PREFIX}{plan}-");
    assert!(
        policy.name.starts_with(&prefix),
        "case {case:?}: a derived policy must be named {prefix:?} plus a generated id, got \
         {policy:?}"
    );
    assert_eq!(
        (policy.policy_type.as_str(), policy.enabled.as_str()),
        (TARGET_TRACKING_SCALING, "true"),
        "case {case:?}: a plan installs one target tracking policy, in force, got {policy:?}"
    );
    assert_eq!(
        policy.target_value, target,
        "case {case:?}: expected the policy to track {target}, got {policy:?}"
    );
}

/// A plan over an Auto Scaling group installs its target tracking policy on that group, in the
/// service that owns it, and the update and the delete move that same policy.
#[tokio::test]
async fn a_plans_target_tracking_policy_is_held_by_amazon_ec2_auto_scaling() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        given_group(&router, case, row.group, row.plan).await;

        plans(
            &router,
            case,
            "CreateScalingPlan",
            &json!({
                "ScalingPlanName": row.plan,
                "ApplicationSource": { "TagFilters": [{ "Key": "suite", "Values": [row.plan] }] },
                "ScalingInstructions": [instruction(row, row.group, row.created.0)],
            }),
        )
        .await;
        applied(&router, case, row.plan, CREATED_MESSAGE).await;

        // The plan reports the group as a resource it covers, and applied.
        let covered = covered_resources(&router, case, row.plan).await;
        assert_eq!(
            covered,
            vec![(
                format!("{GROUP_RESOURCE_PREFIX}{}", row.group),
                RESOURCE_ACTIVE.to_string()
            )],
            "case {case:?}: the plan must report the group it covers, got {covered:?}"
        );

        // …and the policy it installed is the one Amazon EC2 Auto Scaling holds on the group.
        let held = held_until(&router, case, row.group, 1).await;
        assert_policy(case, &held[0], row.plan, row.created.1);
        assert_eq!(
            (
                held[0].predefined_metric.as_deref(),
                held[0].customized_metric.clone(),
            ),
            (
                row.customized.is_none().then_some(row.predefined),
                row.customized.map(|(namespace, metric, statistic)| (
                    namespace.to_string(),
                    metric.to_string(),
                    statistic.to_string()
                )),
            ),
            "case {case:?}: expected the metric the instruction names, got {:?}",
            held[0]
        );
        assert_eq!(
            held[0].disable_scale_in.as_deref(),
            Some(row.disable_scale_in.unwrap_or(false).to_string()).as_deref(),
            "case {case:?}: expected the scale-in the instruction states, got {:?}",
            held[0]
        );
        let installed = held[0].name.clone();

        // An update that moves the value the plan tracks re-points that same policy.
        plans(
            &router,
            case,
            "UpdateScalingPlan",
            &json!({
                "ScalingPlanName": row.plan,
                "ScalingPlanVersion": 1,
                "ScalingInstructions": [instruction(row, row.group, row.updated.0)],
            }),
        )
        .await;
        applied(&router, case, row.plan, UPDATED_MESSAGE).await;
        let held = held_until(&router, case, row.group, 1).await;
        assert_eq!(
            held[0].name, installed,
            "case {case:?}: an update re-points the policy it installed rather than replacing \
             it, got {held:?}"
        );
        assert_policy(case, &held[0], row.plan, row.updated.1);

        // Deleting the plan takes the policy away, and leaves the caller's group where it is.
        plans(
            &router,
            case,
            "DeleteScalingPlan",
            &json!({ "ScalingPlanName": row.plan, "ScalingPlanVersion": 1 }),
        )
        .await;
        let left = held_until(&router, case, row.group, 0).await;
        assert!(
            left.is_empty(),
            "case {case:?}: a deleted plan leaves no policy on the group, got {left:?}"
        );
        let described = asg(
            &router,
            case,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", row.group)],
        )
        .await;
        assert_eq!(
            opt_element(&described, "AutoScalingGroupName").as_deref(),
            Some(row.group),
            "case {case:?}: the caller's group is still there, got {described}"
        );
    }
}
