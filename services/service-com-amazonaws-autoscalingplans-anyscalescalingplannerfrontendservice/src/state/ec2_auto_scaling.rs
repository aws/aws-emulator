// SPDX-License-Identifier: CC0-1.0

//! The target tracking scaling policy a scaling plan installs on an Amazon EC2 Auto Scaling
//! GROUP, in the service that owns it.
//!
//! `ScalingInstruction` is documented as "AWS Auto Scaling creates target tracking scaling
//! policies based on the scaling instructions"
//! (`smithy_query(query="shape",shape="ScalingInstruction")`), and the scaling policies of an
//! Auto Scaling group are Amazon EC2 Auto Scaling's: that is the service whose
//! `DescribePolicies` reports them, whose `PutScalingPolicy` a caller would otherwise write
//! one with, and whose group the policy moves the capacity of. So a plan whose instruction
//! names the `autoscaling` namespace installs its policies THERE — one per target tracking
//! configuration, under the name the plan derives for it
//! ([`crate::state::derived_policy_name`]), of `PolicyType` `TargetTrackingScaling` and in
//! force — and a resource the plan stops covering has them deleted again, which is what makes
//! a dropped configuration, a re-pointed metric, a dropped instruction and a deleted plan stop
//! reporting a policy that nothing is tracking any more.
//!
//! The group itself is the CALLER's resource throughout: a plan puts policies on it and takes
//! them away, and nothing here creates, re-sizes or removes a group.
//!
//! WHICH members of a target tracking configuration reach such a policy is stated by the
//! configuration's own documentation, member by member: `ScaleOutCooldown` and
//! `ScaleInCooldown` are "not used if the scalable resource is an Auto Scaling group", while
//! `EstimatedInstanceWarmup` "is used only if the resource is an Auto Scaling group"
//! (`smithy_query(query="shape",shape="TargetTrackingConfiguration")`) — which is exactly the
//! mirror of what an Application Auto Scaling resource's policy carries
//! ([`super::application_auto_scaling`]), and of where that service's own configuration words
//! the cooldowns. The metric is carried over as Amazon EC2 Auto Scaling words it: a predefined
//! metric type with the resource label it is measured on, or a customized metric's namespace,
//! name, statistic, dimensions and unit.
//!
//! The writes are made by CALLING that service in process
//! ([`super::in_process_calls::query_action`], the AWS Query API request its wire takes), so
//! the policies are its own records, answered by its own reads, and the two services can no
//! more disagree about them than two readers of one store can. An engine that does not hold
//! Amazon EC2 Auto Scaling answers such a call with the router's own `UnknownService`, and that
//! service answers its own refusal for a group it does not hold: neither is this operation's
//! answer to give, since a plan is stored and reported on its own terms whatever another
//! service says about the resources it names.

use std::collections::BTreeSet;

use crate::ops::types::{ScalingInstruction, TargetTrackingConfiguration};
use crate::state::application_auto_scaling::{policies_to_replace, MAX_POLICIES_READ};
use crate::state::{configures_dynamic_scaling, derived_policy_name, replaces_external_policies};

/// Amazon EC2 Auto Scaling's signing name, which is what routes an in-process call to its own
/// handlers (that model's `sigv4Name`, `smithy_query(query="service_info")`).
const SIGNING_NAME: &str = "autoscaling";

/// The API version an AWS Query API request to that service carries (its model's `version`).
const API_VERSION: &str = "2011-01-01";

/// The `ServiceNamespace` of the scalable dimension whose scaling policies Amazon EC2 Auto
/// Scaling owns: the Auto Scaling group's own
/// (`smithy_query(query="shape",shape="ServiceNamespace")`).
pub const SERVICE_NAMESPACE: &str = "autoscaling";

/// Where the `ResourceId` of an Auto Scaling group starts: "consists of a prefix
/// (`autoScalingGroup`) followed by the name of a specified Auto Scaling group"
/// (`smithy_query(query="doc",shape="ScalingInstruction",member="ResourceId")`) — so the group
/// a policy is put on is the rest of that id.
const GROUP_RESOURCE_PREFIX: &str = "autoScalingGroup/";

/// The only `PolicyType` a scaling plan installs, as Amazon EC2 Auto Scaling names it (that
/// model's `PolicyType` value list).
const TARGET_TRACKING_SCALING: &str = "TargetTrackingScaling";

/// Whether the scaling policies of the resource `instruction` applies to are Amazon EC2 Auto
/// Scaling's to hold.
pub fn owns(instruction: &ScalingInstruction) -> bool {
    owns_namespace(instruction.service_namespace.as_str())
}

/// [`owns`], asked of a stored policy's namespace rather than of an instruction.
pub fn owns_namespace(service_namespace: &str) -> bool {
    service_namespace == SERVICE_NAMESPACE
}

/// The Auto Scaling group a `ResourceId` names, or `None` for an id that names none.
pub fn group_of(resource_id: &str) -> Option<&str> {
    let name = resource_id.strip_prefix(GROUP_RESOURCE_PREFIX)?;
    (!name.is_empty()).then_some(name)
}

/// Put the policies `instruction` asks for on the group it names, for the plan `plan_name`.
///
/// One policy per target tracking configuration, under the name the plan derives for it; an
/// instruction that configures no dynamic scaling ("When dynamic scaling is enabled, AWS Auto
/// Scaling creates target tracking scaling policies based on the specified target tracking
/// configurations", `ScalingInstruction$DisableDynamicScaling`) installs none.
///
/// An instruction whose `ScalingPolicyUpdateBehavior` asks for the group's existing policies to
/// be REPLACED takes one more step first ([`replace_external_policies`]), so the group ends up
/// carrying the plan's policies and nothing else.
///
/// Answers nothing: a plan is created, updated and deleted on its own terms, and what the
/// owning service says about the group it names is not this operation's answer to give.
pub async fn install(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    plan_name: &str,
    instruction: &ScalingInstruction,
) {
    if !configures_dynamic_scaling(instruction) {
        return;
    }
    let Some(group) = group_of(&instruction.resource_id) else {
        return;
    };
    let own: BTreeSet<String> = instruction
        .target_tracking_configurations
        .iter()
        .enumerate()
        .map(|(position, configuration)| {
            derived_policy_name(plan_name, instruction, configuration, position)
        })
        .collect();
    let replacing = replaces_external_policies(instruction);
    // "Any scaling policies that are external to AWS Auto Scaling are deleted and new target
    // tracking scaling policies created" — the existing ones go first, so the group is not left
    // carrying both the policy the caller asked to have replaced and the plan's own.
    if replacing && !replace_external_policies(callback, region, group, &own).await {
        // Past the documented condition, which keeps every existing policy and creates none of
        // the plan's own.
        return;
    }
    for (position, configuration) in instruction
        .target_tracking_configurations
        .iter()
        .enumerate()
    {
        let name = derived_policy_name(plan_name, instruction, configuration, position);
        if put_scaling_policy(callback, region, group, &name, configuration).await {
            continue;
        }
        // The owning service did not take the policy. For an instruction that asked for the
        // group's existing policies to be replaced, a policy this plan did not install is what
        // stands in the way of its own, so the group is reconciled once more and the policy put
        // again. A refusal left after that is one the group itself earned, which a plan reports
        // through its own failure statuses rather than here.
        if replacing && replace_external_policies(callback, region, group, &own).await {
            put_scaling_policy(callback, region, group, &name, configuration).await;
        }
    }
}

/// Delete one policy a plan installed on `group`.
pub async fn delete_policy(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    group: &str,
    policy_name: &str,
) {
    let params = vec![
        ("AutoScalingGroupName".to_string(), group.to_string()),
        ("PolicyName".to_string(), policy_name.to_string()),
    ];
    call(callback, region, "DeletePolicy", &params).await;
}

/// Delete the policies `group` already carries that this plan did not install, answering
/// whether the replacement went ahead.
///
/// The same rule both owning services apply ([`policies_to_replace`]): external to AWS Auto
/// Scaling is what the plan did not install, so the policies it is about to put under its own
/// derived names (`own`) are left alone and every other policy ON THAT GROUP goes. `false`
/// answers the documented condition, with more policies to replace than it allows.
async fn replace_external_policies(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    group: &str,
    own: &BTreeSet<String>,
) -> bool {
    let carried = policies_on(callback, region, group).await;
    let Some(replaced) = policies_to_replace(&carried, own) else {
        return false;
    };
    for policy_name in replaced {
        delete_policy(callback, region, group, &policy_name).await;
    }
    true
}

/// The names of the policies Amazon EC2 Auto Scaling holds for `group`, read from that
/// service's own `DescribePolicies`.
///
/// The read is addressed by the group alone, which is how that service addresses the policies
/// of a group. It is paginated, so the pages are walked by the `NextToken` it mints — up to
/// [`MAX_POLICIES_READ`] names, which is as many as the decision they feed can need.
async fn policies_on(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    group: &str,
) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut next_token: Option<String> = None;
    // One iteration per page, and a page carries at least one policy, so the cap on the names
    // read is also a cap on the calls made.
    for _ in 0..MAX_POLICIES_READ {
        let mut params = vec![("AutoScalingGroupName".to_string(), group.to_string())];
        if let Some(token) = &next_token {
            params.push(("NextToken".to_string(), token.clone()));
        }
        let Some(answered) = call(callback, region, "DescribePolicies", &params).await else {
            return names;
        };
        if !answered.is_success() {
            return names;
        }
        names.extend(answered.xml_element_texts("PolicyName"));
        next_token = answered
            .xml_element_texts("NextToken")
            .into_iter()
            .find(|token| !token.is_empty());
        if next_token.is_none() || names.len() >= MAX_POLICIES_READ {
            break;
        }
    }
    names
}

/// Put the target tracking scaling policy one configuration describes on `group`, answering
/// whether that service now HOLDS it.
///
/// The answer is READ: the policy a plan reports for a group is only real once the service that
/// owns it holds it, so a refusal is told from a success rather than discarded. A call nothing
/// served (an engine that does not hold Amazon EC2 Auto Scaling at all) resolves nothing either
/// way, which is no refusal of this policy.
async fn put_scaling_policy(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    group: &str,
    policy_name: &str,
    configuration: &TargetTrackingConfiguration,
) -> bool {
    let params = put_policy_params(group, policy_name, configuration);
    call(callback, region, "PutScalingPolicy", &params)
        .await
        .is_none_or(|answered| answered.is_success() || answered.unserved())
}

/// The fields of the `PutScalingPolicy` request one configuration of a plan's instruction is
/// installed by, as Amazon EC2 Auto Scaling's own input words them.
///
/// The policy is the plan's, so it is in force (`Enabled`) the moment it is put: a plan applies
/// its configuration to the resources it covers, and a policy nothing enabled would track
/// nothing. See the module docs for which members of the configuration reach it.
fn put_policy_params(
    group: &str,
    policy_name: &str,
    configuration: &TargetTrackingConfiguration,
) -> Vec<(String, String)> {
    let mut params: Vec<(String, String)> = vec![
        ("AutoScalingGroupName".to_string(), group.to_string()),
        ("PolicyName".to_string(), policy_name.to_string()),
        (
            "PolicyType".to_string(),
            TARGET_TRACKING_SCALING.to_string(),
        ),
        ("Enabled".to_string(), "true".to_string()),
        (
            "TargetTrackingConfiguration.TargetValue".to_string(),
            render_double(configuration.target_value),
        ),
    ];
    if let Some(disabled) = configuration.disable_scale_in {
        params.push((
            "TargetTrackingConfiguration.DisableScaleIn".to_string(),
            disabled.to_string(),
        ));
    }
    if let Some(warmup) = configuration.estimated_instance_warmup {
        params.push(("EstimatedInstanceWarmup".to_string(), warmup.to_string()));
    }
    if let Some(predefined) = &configuration.predefined_scaling_metric_specification {
        params.push((
            "TargetTrackingConfiguration.PredefinedMetricSpecification.PredefinedMetricType"
                .to_string(),
            predefined.predefined_scaling_metric_type.clone(),
        ));
        if let Some(label) = &predefined.resource_label {
            params.push((
                "TargetTrackingConfiguration.PredefinedMetricSpecification.ResourceLabel"
                    .to_string(),
                label.clone(),
            ));
        }
    }
    if let Some(customized) = &configuration.customized_scaling_metric_specification {
        let at = |member: &str| {
            format!("TargetTrackingConfiguration.CustomizedMetricSpecification.{member}")
        };
        params.push((at("MetricName"), customized.metric_name.clone()));
        params.push((at("Namespace"), customized.namespace.clone()));
        params.push((at("Statistic"), customized.statistic.clone()));
        if let Some(unit) = &customized.unit {
            params.push((at("Unit"), unit.clone()));
        }
        for (position, dimension) in customized
            .dimensions
            .iter()
            .flatten()
            .enumerate()
            .map(|(index, dimension)| (index + 1, dimension))
        {
            params.push((
                at(&format!("Dimensions.member.{position}.Name")),
                dimension.name.clone(),
            ));
            params.push((
                at(&format!("Dimensions.member.{position}.Value")),
                dimension.value.clone(),
            ));
        }
    }
    params
}

/// One double as a form field's text: the value itself, never a rounding of it, and without the
/// trailing `.0` a whole number would otherwise carry into a field a client reads back.
fn render_double(value: f64) -> String {
    if value.fract() == 0.0 && value.is_finite() {
        return format!("{value:.0}");
    }
    value.to_string()
}

/// Call one Amazon EC2 Auto Scaling operation in process, over the AWS Query API wire its model
/// declares.
async fn call(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    action: &str,
    params: &[(String, String)],
) -> Option<super::in_process_calls::Answered> {
    super::in_process_calls::query_action(
        callback,
        SIGNING_NAME,
        region,
        API_VERSION,
        action,
        params,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ops::types::{
        CustomizedScalingMetricSpecification, MetricDimension, PredefinedScalingMetricSpecification,
    };

    /// The value of one field of a request, by name.
    fn field<'a>(params: &'a [(String, String)], name: &str) -> Option<&'a str> {
        params
            .iter()
            .find(|(field, _)| field == name)
            .map(|(_, value)| value.as_str())
    }

    /// One configuration tracking the predefined metric `metric` to `target`.
    fn predefined(metric: &str, target: f64) -> TargetTrackingConfiguration {
        TargetTrackingConfiguration {
            predefined_scaling_metric_specification: Some(PredefinedScalingMetricSpecification {
                predefined_scaling_metric_type: metric.to_string(),
                resource_label: None,
            }),
            customized_scaling_metric_specification: None,
            target_value: target,
            disable_scale_in: None,
            scale_out_cooldown: None,
            scale_in_cooldown: None,
            estimated_instance_warmup: None,
        }
    }

    /// RULE: a group's policy carries the metric and the target value the instruction states,
    /// as Amazon EC2 Auto Scaling words them, and is put in force.
    #[test]
    fn a_groups_policy_carries_the_configuration_the_instruction_states() {
        // (case, the metric tracked, the target value, the text the field carries)
        let rows: &[(&str, &str, f64, &str)] = &[
            ("average CPU", "ASGAverageCPUUtilization", 40.0, "40"),
            ("bytes in", "ASGAverageNetworkIn", 1_048_576.0, "1048576"),
            ("a fractional target", "ASGAverageNetworkOut", 12.5, "12.5"),
            (
                "requests per target",
                "ALBRequestCountPerTarget",
                1000.0,
                "1000",
            ),
        ];
        for (case, metric, target, rendered) in rows {
            let params = put_policy_params("my-asg", "AutoScaling-plan-id", &predefined(metric, *target));
            assert_eq!(
                (
                    field(&params, "AutoScalingGroupName"),
                    field(&params, "PolicyName"),
                    field(&params, "PolicyType"),
                    field(&params, "Enabled"),
                    field(
                        &params,
                        "TargetTrackingConfiguration.PredefinedMetricSpecification.\
                         PredefinedMetricType"
                    ),
                    field(&params, "TargetTrackingConfiguration.TargetValue"),
                ),
                (
                    Some("my-asg"),
                    Some("AutoScaling-plan-id"),
                    Some("TargetTrackingScaling"),
                    Some("true"),
                    Some(*metric),
                    Some(*rendered),
                ),
                "case {case:?}: expected the configuration to be carried over, got {params:?}"
            );
        }
    }

    /// RULE: the members a configuration does not carry are not sent, and the two cooldowns —
    /// which the model states are not used for an Auto Scaling group — are never sent, while
    /// the instance warm-up, which is used only for one, is.
    #[test]
    fn only_the_members_an_auto_scaling_group_uses_are_sent() {
        let mut configuration = predefined("ASGAverageCPUUtilization", 40.0);
        configuration.scale_out_cooldown = Some(60);
        configuration.scale_in_cooldown = Some(300);
        configuration.estimated_instance_warmup = Some(120);
        configuration.disable_scale_in = Some(true);
        let params = put_policy_params("my-asg", "AutoScaling-plan-id", &configuration);
        for member in [
            "TargetTrackingConfiguration.ScaleOutCooldown",
            "TargetTrackingConfiguration.ScaleInCooldown",
            "ScaleOutCooldown",
            "ScaleInCooldown",
        ] {
            assert!(
                field(&params, member).is_none(),
                "case {member:?}: the member is not one an Auto Scaling group's policy uses, \
                 got {params:?}"
            );
        }
        assert_eq!(
            (
                field(&params, "EstimatedInstanceWarmup"),
                field(&params, "TargetTrackingConfiguration.DisableScaleIn"),
            ),
            (Some("120"), Some("true")),
            "case \"the members a group's policy does use\": got {params:?}"
        );
        let bare = predefined("ASGAverageCPUUtilization", 40.0);
        let params = put_policy_params("my-asg", "AutoScaling-plan-id", &bare);
        for member in [
            "EstimatedInstanceWarmup",
            "TargetTrackingConfiguration.DisableScaleIn",
            "TargetTrackingConfiguration.PredefinedMetricSpecification.ResourceLabel",
            "TargetTrackingConfiguration.CustomizedMetricSpecification.MetricName",
        ] {
            assert!(
                field(&params, member).is_none(),
                "case {member:?}: an absent member must not be sent, got {params:?}"
            );
        }
    }

    /// RULE: a customized metric is carried over as that service words it, dimensions included.
    #[test]
    fn a_customized_metric_is_carried_over_member_for_member() {
        let configuration = TargetTrackingConfiguration {
            predefined_scaling_metric_specification: None,
            customized_scaling_metric_specification: Some(CustomizedScalingMetricSpecification {
                metric_name: "Backlog".to_string(),
                namespace: "Acme/Queue".to_string(),
                dimensions: Some(vec![
                    MetricDimension {
                        name: "QueueName".to_string(),
                        value: "orders".to_string(),
                    },
                    MetricDimension {
                        name: "Stage".to_string(),
                        value: "prod".to_string(),
                    },
                ]),
                statistic: "Average".to_string(),
                unit: Some("Count".to_string()),
            }),
            target_value: 7.5,
            disable_scale_in: None,
            scale_out_cooldown: None,
            scale_in_cooldown: None,
            estimated_instance_warmup: None,
        };
        let params = put_policy_params("my-asg", "AutoScaling-plan-id", &configuration);
        // (the field, the value it carries)
        let expected: &[(&str, &str)] = &[
            (
                "TargetTrackingConfiguration.CustomizedMetricSpecification.MetricName",
                "Backlog",
            ),
            (
                "TargetTrackingConfiguration.CustomizedMetricSpecification.Namespace",
                "Acme/Queue",
            ),
            (
                "TargetTrackingConfiguration.CustomizedMetricSpecification.Statistic",
                "Average",
            ),
            (
                "TargetTrackingConfiguration.CustomizedMetricSpecification.Unit",
                "Count",
            ),
            (
                "TargetTrackingConfiguration.CustomizedMetricSpecification.Dimensions.member.1.Name",
                "QueueName",
            ),
            (
                "TargetTrackingConfiguration.CustomizedMetricSpecification.Dimensions.member.1.Value",
                "orders",
            ),
            (
                "TargetTrackingConfiguration.CustomizedMetricSpecification.Dimensions.member.2.Name",
                "Stage",
            ),
            (
                "TargetTrackingConfiguration.CustomizedMetricSpecification.Dimensions.member.2.Value",
                "prod",
            ),
            ("TargetTrackingConfiguration.TargetValue", "7.5"),
        ];
        for (member, value) in expected {
            assert_eq!(
                field(&params, member),
                Some(*value),
                "case {member:?}: expected {value:?}, got {params:?}"
            );
        }
    }

    /// RULE: a `ResourceId` names an Auto Scaling group only where the documented prefix is
    /// followed by a name; the namespace decides whose policies the resource's are.
    #[test]
    fn a_resource_id_names_the_group_its_policy_goes_on() {
        // (case, the resource id, the group it names)
        let rows: &[(&str, &str, Option<&str>)] = &[
            ("a group", "autoScalingGroup/my-asg", Some("my-asg")),
            (
                "a name carrying separators",
                "autoScalingGroup/team/my-asg",
                Some("team/my-asg"),
            ),
            ("the prefix alone", "autoScalingGroup/", None),
            ("the prefix without its separator", "autoScalingGroup", None),
            ("another namespace's id", "table/orders", None),
            ("nothing at all", "", None),
        ];
        for (case, resource_id, expected) in rows {
            let named = group_of(resource_id);
            assert_eq!(
                named, *expected,
                "case {case:?}: expected {expected:?}, got {named:?}"
            );
        }
        // (case, the namespace, whether its policies are this service's)
        let namespaces: &[(&str, &str, bool)] = &[
            ("an Auto Scaling group", "autoscaling", true),
            ("a DynamoDB table", "dynamodb", false),
            ("an ECS service", "ecs", false),
            ("a Spot Fleet request", "ec2", false),
            ("an Aurora replica set", "rds", false),
        ];
        for (case, namespace, expected) in namespaces {
            let owned = owns_namespace(namespace);
            assert_eq!(
                owned, *expected,
                "case {case:?}: expected {expected}, got {owned}"
            );
        }
    }
}
