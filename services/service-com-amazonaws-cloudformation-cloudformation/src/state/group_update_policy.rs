// SPDX-License-Identifier: CC0-1.0

//! The `UpdatePolicy` of an Auto Scaling group as far as the UPDATE of the group itself is
//! concerned: the instance REFRESH that update starts in Amazon EC2 Auto Scaling, and the
//! bound CloudFormation holds the batched replacement's own percentage to.
//!
//! ## The rule this module implements
//!
//! A template states how an update treats an Auto Scaling group with the `UpdatePolicy`
//! resource attribute. One of its policies — `AutoScalingInstanceRefresh` — asks for the
//! group's instances to be replaced by an INSTANCE REFRESH of the owning service: an update
//! that changes the configuration the group launches from hands the policy's `Strategy` and
//! `Preferences` to that service's `StartInstanceRefresh`, and the refresh replaces the
//! instances. So those preferences are a REQUEST, and the preferences Amazon EC2 Auto Scaling
//! does not accept — a percentage outside the range its member publishes, a value outside an
//! enumeration, more monitors than one refresh may be watched against — are refused by that
//! service with a 400 and nothing is refreshed. A refused call is a resource that could not be
//! updated, so the group's update FAILS and the stack rolls back: a template carrying an
//! illegal preference does not deploy.
//!
//! The other policy — `AutoScalingRollingUpdate` — asks CloudFormation itself to replace the
//! instances a batch at a time ([`super::rolling_update`]), and two of its members state
//! something no group can be replaced under. `MinActiveInstancesPercent` is a SHARE of the group
//! rather than a count, so a declaration stating one outside 0 to 100 states a share that is not
//! one; and `MinInstancesInService` is the floor the replacement keeps, which "must be less than
//! the `MaxSize` of the Auto Scaling group" — a floor at or above that ceiling leaves the
//! replacement no instance it may take out of service and no room to launch one first.
//! CloudFormation refuses either, and the group's update fails exactly as a preference the owning
//! service refuses does — at once, rather than being held until a batch runs out of time.
//!
//! This module is the MODEL of what such a declaration states ([`GroupUpdatePolicy`]) and of
//! which of a deployment's resources carry one ([`declared`]). Nothing here calls anybody:
//! starting the refresh and reading what that service answered is
//! [`super::provisioning::instance_refresh`]'s, which is the one place this emulator reaches
//! another service from.
//!
//! ## Bounds
//!
//! One entry per Auto Scaling group of the template being deployed, so the set is bounded by
//! the resources a template may declare ([`super::template::MAX_RESOURCES_PER_TEMPLATE`]), and
//! each entry holds the policy document that template wrote.

use ::serde_json::Value;

use super::template;

/// The resource attribute the policies of an update live under.
const UPDATE_POLICY: &str = "UpdatePolicy";

/// The policy that asks for the group's instances to be replaced by an instance refresh of the
/// owning service, under the `Strategy` and `Preferences` it states.
const AUTOSCALING_INSTANCE_REFRESH: &str = "AutoScalingInstanceRefresh";

/// The policy that asks an update to leave the SIZE of the group alone where the template does
/// not change it, and the member of it that asks for that.
///
/// "If true, CloudFormation ignores differences in group size properties between your current
/// Auto Scaling group and the `AutoScalingGroup` resource of your template during a stack
/// update. If you modify any of the group size property values in your template,
/// CloudFormation uses the modified values and updates your Auto Scaling group"
/// (`IgnoreUnmodifiedGroupSizeProperties`).
const AUTOSCALING_SCHEDULED_ACTION: &str = "AutoScalingScheduledAction";
const IGNORE_UNMODIFIED_GROUP_SIZE_PROPERTIES: &str = "IgnoreUnmodifiedGroupSizeProperties";

/// The GROUP SIZE properties that policy is about: the three members of
/// `UpdateAutoScalingGroup` that state how many instances the group holds, which is what a
/// scaling schedule moves out of band.
///
/// Source: the `AWS::AutoScaling::AutoScalingGroup` properties of those names, which are the
/// members `CreateAutoScalingGroup` and `UpdateAutoScalingGroup` publish for the group's
/// minimum, maximum and desired size.
pub const GROUP_SIZE_PROPERTIES: &[&str] = &["DesiredCapacity", "MaxSize", "MinSize"];

/// The group property the batched replacement's floor is held below: "the maximum size of the
/// group" (`AutoScalingGroup$MaxSize`).
const MAX_SIZE: &str = "MaxSize";

/// The policy that asks CloudFormation to replace them a batch at a time, whose own percentage
/// that module bounds ([`super::rolling_update::percentage_refusal`]) and whose floor it holds
/// below the group's own ceiling ([`super::rolling_update::floor_refusal`]).
///
/// What the `UpdatePolicy` of one Auto Scaling group states about the replacement of its
/// instances that the update of the GROUP carries out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupUpdatePolicy {
    /// `AutoScalingInstanceRefresh` as this deployment evaluated it — the `Strategy` the
    /// refresh runs under and the `Preferences` it runs with — or `None` for a declaration
    /// carrying no such policy.
    ///
    /// Kept as the DOCUMENT the template wrote rather than as members read out of it: every
    /// member of it is a member of `StartInstanceRefresh`'s own request, and which values that
    /// service accepts is that service's to say — so the policy is handed on as declared and
    /// the refusal of a value outside a published range or enumeration is the owning service's
    /// own ([`super::provisioning::instance_refresh`]).
    pub instance_refresh: Option<Value>,
    /// Whether `AutoScalingScheduledAction` asks this update to leave the group's size alone
    /// where the template does not change it
    /// ([`Self::omit_unmodified_group_size`] is what that asks of the update).
    pub ignores_unmodified_group_size: bool,
    /// Why CloudFormation refuses the policy as it stands, for a declaration whose
    /// `AutoScalingRollingUpdate` states a percentage that is no share of a group, or a floor
    /// that is not below the group's own `MaxSize`.
    pub refused: Option<String>,
}

impl GroupUpdatePolicy {
    /// What the declaration of `declared` states, or `None` where it states nothing this
    /// module's rules are about.
    ///
    /// Read off the resource ATTRIBUTE, which is where the policies of an update live, and only
    /// for the type those policies govern — an Auto Scaling group.
    ///
    /// The attribute is EVALUATED before it is read, exactly as the alias update policy beside
    /// it is ([`super::codedeploy_alias_update::AliasUpdatePolicy::declared`]): a resource
    /// attribute may be written as an intrinsic function, and what the policy states is the
    /// value that function resolves to in this deployment's own scope
    /// ([`template::resolve`]). A value the scope cannot resolve, and a caller with no scope to
    /// evaluate in, leave the attribute as written. The group's own `MaxSize` — a PROPERTY rather
    /// than an attribute — is read and evaluated the same way, since the policy's floor is
    /// refused against it.
    pub fn declared(
        declared: &template::DeclaredResource,
        scope: Option<&template::Scope<'_>>,
        budget: &mut template::Budget,
    ) -> Option<Self> {
        if declared.resource_type != template::AUTOSCALING_GROUP {
            return None;
        }
        let declared_policies = declared.declaration.get(UPDATE_POLICY)?;
        let evaluated = scope.and_then(|scope| template::resolve(declared_policies, scope, budget));
        let policies = evaluated.as_ref().unwrap_or(declared_policies);
        let instance_refresh = policies
            .get(AUTOSCALING_INSTANCE_REFRESH)
            .filter(|policy| policy.is_object())
            .cloned();
        // The group's own `MaxSize` is what the policy's floor is held below, so it is read
        // from the same declaration and evaluated in the same scope the policies were.
        let stated_ceiling = declared.properties.get(MAX_SIZE);
        let evaluated_ceiling = stated_ceiling
            .zip(scope)
            .and_then(|(ceiling, scope)| template::resolve(ceiling, scope, budget));
        let ceiling = evaluated_ceiling.as_ref().or(stated_ceiling);
        let refused = super::rolling_update::percentage_refusal(policies)
            .or_else(|| super::rolling_update::floor_refusal(policies, ceiling));
        let ignores_unmodified_group_size = policies
            .get(AUTOSCALING_SCHEDULED_ACTION)
            .and_then(|policy| policy.get(IGNORE_UNMODIFIED_GROUP_SIZE_PROPERTIES))
            .is_some_and(template::flag);
        (instance_refresh.is_some() || refused.is_some() || ignores_unmodified_group_size)
            .then_some(Self {
                instance_refresh,
                ignores_unmodified_group_size,
                refused,
            })
    }

    /// Leave out of `deployed` — the document the owning service is asked to change the group
    /// with — every group-size property this update does not change, where the policy asks for
    /// it.
    ///
    /// The rule the `AutoScalingScheduledAction` policy states: a size property whose template
    /// value this update restates unchanged is no longer part of what the update writes, so the
    /// value the group carries NOW — the one a scaling schedule, or any other caller, set out of
    /// band — survives the update; a size property the template states DIFFERENTLY is applied,
    /// and so is every other changed property of the declaration.
    ///
    /// `in_force` is the declaration the stack has and `declared` the one being deployed, both
    /// read as the TEMPLATE states them: the comparison is between the two templates, never
    /// between a template and the group, so the size a caller moved out of band is not itself
    /// read as a change to apply.
    pub fn omit_unmodified_group_size(&self, in_force: &Value, declared: &Value, deployed: &mut Value) {
        if !self.ignores_unmodified_group_size {
            return;
        }
        let Some(members) = deployed.as_object_mut() else {
            return;
        };
        for property in GROUP_SIZE_PROPERTIES {
            if in_force.get(*property) == declared.get(*property) {
                members.remove(*property);
            }
        }
    }
}

/// What the `UpdatePolicy` of the resource `logical_id` states, for the deployment in flight.
///
/// The one place that lookup is made, so every rule read off a group's policy — the refresh its
/// update starts, the refusal CloudFormation answers it with, the group size it leaves alone —
/// reads the same record.
pub fn for_resource<'policies>(
    stack: &'policies super::provisioning::StackProvenance,
    logical_id: &str,
) -> Option<&'policies GroupUpdatePolicy> {
    stack
        .group_updates
        .iter()
        .find(|group_update| group_update.logical_id == logical_id)
        .map(|group_update| &group_update.policy)
}

/// One resource of the template being deployed whose `UpdatePolicy` states one of those
/// policies: the logical id it is declared under and what the policy states.
///
/// Computed where the template is READ ([`super::StoredStack::deploy_template`]), outside the
/// store lock, exactly as the rolling updates and the alias updates beside it are; which of
/// them an update really starts a refresh for is decided by the walk, from the configuration
/// the declaration now states ([`super::provisioning::instance_refresh`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredGroupUpdate {
    pub logical_id: String,
    pub policy: GroupUpdatePolicy,
}

/// Every resource of `template` whose `UpdatePolicy` states one of them, each policy evaluated
/// in the deployment's own scope ([`GroupUpdatePolicy::declared`]).
pub fn declared(
    template: &template::Template,
    scope: Option<&template::Scope<'_>>,
    budget: &mut template::Budget,
) -> Vec<DeclaredGroupUpdate> {
    template
        .resources
        .iter()
        .filter_map(|declared| {
            GroupUpdatePolicy::declared(declared, scope, budget).map(|policy| DeclaredGroupUpdate {
                logical_id: declared.logical_id.clone(),
                policy,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A declaration of an Auto Scaling group carrying `policies` as its `UpdatePolicy`.
    fn group(policies: Value) -> template::DeclaredResource {
        template::DeclaredResource {
            logical_id: "Group".to_string(),
            resource_type: template::AUTOSCALING_GROUP.to_string(),
            properties: ::serde_json::json!({}),
            condition: None,
            declaration: ::serde_json::json!({ "UpdatePolicy": policies }),
        }
    }

    /// The same declaration, with `max_size` as the group's own `MaxSize` property.
    fn group_sized(policies: Value, max_size: Value) -> template::DeclaredResource {
        let mut declared = group(policies);
        declared.properties = ::serde_json::json!({ "MaxSize": max_size });
        declared
    }

    /// RULE: a `MinInstancesInService` that is not below the group's own `MaxSize` is refused,
    /// naming the member and the property it has to be below — whichever way the two are spelled,
    /// and only where both state a whole number.
    #[test]
    fn a_floor_that_is_not_below_the_groups_max_size_is_refused() {
        // Each row: the `MaxSize` the group declares, the `MinInstancesInService` the policy
        // states, and whether CloudFormation can carry an update out under them. The rule comes
        // from the member itself — "`MinInstancesInService` … this value must be less than the
        // `MaxSize` of the Auto Scaling group".
        let rows: &[(&str, Value, Option<Value>, bool)] = &[
            (
                "a floor one instance below the ceiling",
                ::serde_json::json!(4),
                Some(::serde_json::json!(3)),
                false,
            ),
            (
                "a floor of none at all, against a ceiling of one",
                ::serde_json::json!(1),
                Some(::serde_json::json!(0)),
                false,
            ),
            (
                "a floor exactly at the ceiling",
                ::serde_json::json!(3),
                Some(::serde_json::json!(3)),
                true,
            ),
            (
                "a floor above the ceiling",
                ::serde_json::json!(3),
                Some(::serde_json::json!(4)),
                true,
            ),
            (
                "both stated as text, the floor at the ceiling",
                ::serde_json::json!("2"),
                Some(::serde_json::json!("2")),
                true,
            ),
            (
                "both stated as text, the floor below the ceiling",
                ::serde_json::json!("2"),
                Some(::serde_json::json!("1")),
                false,
            ),
            (
                "a ceiling stating no whole number at all",
                ::serde_json::json!({"Ref": "Size"}),
                Some(::serde_json::json!(3)),
                false,
            ),
            (
                "a floor stating no whole number at all",
                ::serde_json::json!(1),
                Some(::serde_json::json!({"Ref": "Floor"})),
                false,
            ),
            (
                "a policy stating no floor at all",
                ::serde_json::json!(0),
                None,
                false,
            ),
        ];
        let mut budget = template::Budget::new();
        for (case, max_size, floor, refused) in rows {
            let mut policy = ::serde_json::json!({"MaxBatchSize": 1});
            if let Some(floor) = floor {
                policy["MinInstancesInService"] = floor.clone();
            }
            let declared = group_sized(
                ::serde_json::json!({ "AutoScalingRollingUpdate": policy }),
                max_size.clone(),
            );
            let read = GroupUpdatePolicy::declared(&declared, None, &mut budget)
                .and_then(|policy| policy.refused);
            assert_eq!(
                read.is_some(),
                *refused,
                "case {case:?}: expected refused={refused}, got {read:?}"
            );
            if let Some(reason) = read {
                assert_eq!(
                    reason,
                    crate::state::rolling_update::min_instances_in_service_not_below_max_size(),
                    "case {case:?}: the refusal states the rule the member documents"
                );
            }
        }
    }

    /// RULE: the instance-refresh policy is read off the `UpdatePolicy` attribute of an Auto
    /// Scaling group and handed on as the document the template wrote; a declaration carrying
    /// another policy, or none, states no refresh.
    #[test]
    fn the_instance_refresh_policy_is_read_off_the_update_policy_attribute() {
        let rows: &[(&str, Value, Option<Value>)] = &[
            (
                "the policy with a strategy and preferences",
                ::serde_json::json!({"AutoScalingInstanceRefresh": {
                    "Strategy": "Rolling",
                    "Preferences": {"MinHealthyPercentage": 90},
                }}),
                Some(::serde_json::json!({
                    "Strategy": "Rolling",
                    "Preferences": {"MinHealthyPercentage": 90},
                })),
            ),
            (
                "the policy with no preferences at all",
                ::serde_json::json!({"AutoScalingInstanceRefresh": {}}),
                Some(::serde_json::json!({})),
            ),
            (
                "another of the group's update policies",
                ::serde_json::json!({"AutoScalingRollingUpdate": {"MaxBatchSize": 1}}),
                None,
            ),
            (
                "the policy stated as something other than a document",
                ::serde_json::json!({"AutoScalingInstanceRefresh": true}),
                None,
            ),
        ];
        let mut budget = template::Budget::new();
        for (case, policies, expected) in rows {
            let read = GroupUpdatePolicy::declared(&group(policies.clone()), None, &mut budget)
                .and_then(|policy| policy.instance_refresh);
            assert_eq!(
                read, *expected,
                "case {case:?}: expected the refresh policy {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: a `MinActiveInstancesPercent` outside 0 to 100 is refused, naming the member and
    /// the range; every share inside it, and every value stating no whole number at all, is
    /// accepted. Driven through this module's own reading of the attribute, which delegates the
    /// bound to the module that models that policy
    /// ([`super::rolling_update::percentage_refusal`]).
    #[test]
    fn a_min_active_instances_percent_outside_the_range_is_refused() {
        let rows: &[(&str, Value, bool)] = &[
            ("the bottom of the range", ::serde_json::json!(0), false),
            ("the top of the range", ::serde_json::json!(100), false),
            ("one past the top", ::serde_json::json!(101), true),
            ("one below the bottom", ::serde_json::json!(-1), true),
            ("far past the top", ::serde_json::json!(1000), true),
            ("a share written as text", ::serde_json::json!("50"), false),
            (
                "a share written as text, past the top",
                ::serde_json::json!("101"),
                true,
            ),
            (
                "a member stating no whole number at all",
                ::serde_json::json!({"Ref": "Share"}),
                false,
            ),
        ];
        let mut budget = template::Budget::new();
        for (case, stated, refused) in rows {
            let policies = ::serde_json::json!({"AutoScalingRollingUpdate": {
                "MaxBatchSize": 1,
                "MinActiveInstancesPercent": stated.clone(),
            }});
            let read = GroupUpdatePolicy::declared(&group(policies), None, &mut budget)
                .and_then(|policy| policy.refused);
            assert_eq!(
                read.is_some(),
                *refused,
                "case {case:?}: expected refused={refused}, got {read:?}"
            );
            if let Some(reason) = read {
                assert!(
                    reason.contains("MinActiveInstancesPercent")
                        && reason.contains('0')
                        && reason.contains("100"),
                    "case {case:?}: the refusal names the member and the range, got {reason:?}"
                );
            }
        }
        // A policy stating no percentage at all states nothing to refuse, and so states nothing
        // about the update of the group at all.
        let silent = ::serde_json::json!({"AutoScalingRollingUpdate": {"MaxBatchSize": 2}});
        assert!(
            GroupUpdatePolicy::declared(&group(silent), None, &mut budget).is_none(),
            "a policy stating no percentage is accepted",
        );
    }

    /// RULE: where `AutoScalingScheduledAction.IgnoreUnmodifiedGroupSizeProperties` is stated,
    /// the update leaves out every group-size property the template restates UNCHANGED and
    /// carries every one it states differently; where it is not, the update carries all of them.
    #[test]
    fn an_unmodified_group_size_is_left_out_of_the_update_under_the_scheduled_action_policy() {
        // Each row: whether the policy asks for it, the sizes the stack has, the sizes the
        // template now states, and the size properties the update is expected to carry. The
        // other declared properties are there to show they travel either way.
        let rows: &[(&str, Value, Value, Value, &[&str])] = &[
            (
                "the policy asking for it, with no size property changed",
                ::serde_json::json!({"AutoScalingScheduledAction": {
                    "IgnoreUnmodifiedGroupSizeProperties": true,
                }}),
                ::serde_json::json!({"MinSize": 0, "MaxSize": 1, "DesiredCapacity": 0, "Cooldown": "300"}),
                ::serde_json::json!({"MinSize": 0, "MaxSize": 1, "DesiredCapacity": 0, "Cooldown": "301"}),
                &[],
            ),
            (
                "the policy asking for it, with the ceiling changed",
                ::serde_json::json!({"AutoScalingScheduledAction": {
                    "IgnoreUnmodifiedGroupSizeProperties": true,
                }}),
                ::serde_json::json!({"MinSize": 0, "MaxSize": 1, "DesiredCapacity": 0}),
                ::serde_json::json!({"MinSize": 0, "MaxSize": 4, "DesiredCapacity": 0}),
                &["MaxSize"],
            ),
            (
                "the policy asking for it, with every size changed",
                ::serde_json::json!({"AutoScalingScheduledAction": {
                    "IgnoreUnmodifiedGroupSizeProperties": true,
                }}),
                ::serde_json::json!({"MinSize": 0, "MaxSize": 1, "DesiredCapacity": 0}),
                ::serde_json::json!({"MinSize": 1, "MaxSize": 4, "DesiredCapacity": 2}),
                &["DesiredCapacity", "MaxSize", "MinSize"],
            ),
            (
                "the policy asking for it, with a size the template now drops",
                ::serde_json::json!({"AutoScalingScheduledAction": {
                    "IgnoreUnmodifiedGroupSizeProperties": true,
                }}),
                ::serde_json::json!({"MinSize": 0, "MaxSize": 1, "DesiredCapacity": 0}),
                ::serde_json::json!({"MinSize": 0, "MaxSize": 1}),
                &[],
            ),
            (
                "the policy stating the member as false",
                ::serde_json::json!({"AutoScalingScheduledAction": {
                    "IgnoreUnmodifiedGroupSizeProperties": false,
                }}),
                ::serde_json::json!({"MinSize": 0, "MaxSize": 1, "DesiredCapacity": 0}),
                ::serde_json::json!({"MinSize": 0, "MaxSize": 1, "DesiredCapacity": 0}),
                &["DesiredCapacity", "MaxSize", "MinSize"],
            ),
            (
                "another of the group's update policies",
                ::serde_json::json!({"AutoScalingRollingUpdate": {"MaxBatchSize": 1}}),
                ::serde_json::json!({"MinSize": 0, "MaxSize": 1, "DesiredCapacity": 0}),
                ::serde_json::json!({"MinSize": 0, "MaxSize": 1, "DesiredCapacity": 0}),
                &["DesiredCapacity", "MaxSize", "MinSize"],
            ),
        ];
        let mut budget = template::Budget::new();
        for (case, policies, in_force, declared_now, carried) in rows {
            let mut declaration = group(policies.clone());
            declaration.properties = declared_now.clone();
            let policy = GroupUpdatePolicy::declared(&declaration, None, &mut budget)
                .unwrap_or(GroupUpdatePolicy {
                    instance_refresh: None,
                    ignores_unmodified_group_size: false,
                    refused: None,
                });
            let mut deployed = declared_now.clone();
            policy.omit_unmodified_group_size(in_force, declared_now, &mut deployed);
            let present: Vec<&str> = GROUP_SIZE_PROPERTIES
                .iter()
                .copied()
                .filter(|property| deployed.get(*property).is_some())
                .collect();
            assert_eq!(
                present, *carried,
                "case {case:?}: expected the update to carry {carried:?}, got {present:?}"
            );
            // Every property that is NOT a group size travels whatever the policy states.
            for (property, value) in declared_now.as_object().into_iter().flatten() {
                if GROUP_SIZE_PROPERTIES.contains(&property.as_str()) {
                    continue;
                }
                assert_eq!(
                    deployed.get(property),
                    Some(value),
                    "case {case:?}: expected the update to carry {property:?} as {value:?}, got \
                     {:?}",
                    deployed.get(property)
                );
            }
        }
    }
}
