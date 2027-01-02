// SPDX-License-Identifier: CC0-1.0

//! The INSTANCE REFRESH an update of an Auto Scaling group starts, for a group whose
//! declaration asks for one with an `AutoScalingInstanceRefresh` `UpdatePolicy`.
//!
//! One file of [`super`]'s Auto Scaling group arms: what the policy STATES is read where every
//! update policy is read ([`crate::state::group_update_policy`]), and this is the half that
//! reaches the owning service — the refresh it starts there, and the refusal that service
//! answers a preference it does not accept with.
//!
//! ## The rule this file carries
//!
//! A change to the configuration an Auto Scaling group LAUNCHES FROM is carried out on the
//! group's instances by Amazon EC2 Auto Scaling itself where the declaration asks for it: the
//! policy's `Strategy` and `Preferences` are handed to that service's `StartInstanceRefresh`
//! once the group's own configuration change is applied, and the refresh replaces the
//! instances under exactly the preferences the template declared. Nothing of them is
//! interpreted here: every member of that policy is a member of that call's own request, and
//! which values it accepts — the ranges its percentages and its spans publish, the enumerations
//! its behaviours publish, the cap on the monitors one refresh may be watched against — are
//! that service's to state. A preference it refuses is a 400 and no refresh: the group's update
//! FAILS carrying that service's own sentence, and the stack rolls back, so a template carrying
//! a preference Amazon EC2 Auto Scaling will not run does not deploy.
//!
//! A change that leaves the configuration the group launches from alone starts no refresh:
//! there is nothing about the instances to replace, which is the same reading of a change the
//! group's other two policies are given
//! ([`crate::state::replacing_update::launch_configuration_properties_changed`] is the one
//! place that question is answered).

use super::*;

/// The members `StartInstanceRefresh` takes that the policy states, in that call's own
/// spelling (`smithy_query(query="operation",operation="StartInstanceRefresh",
/// model_path="services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/\
/// smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json")`): the `Strategy` the
/// refresh runs under and the `Preferences` it runs with, which the policy spells identically.
///
/// `Preferences` is a STRUCTURE, so the document the policy states is walked to its leaves
/// ([`push_structure`]): a nested structure's members follow its name
/// (`Preferences.AlarmSpecification.Alarms`) and a list's entries are indexed under the Smithy
/// default element name of its own list shape (`…Alarms.member.1`,
/// `Preferences.CheckpointPercentages.member.1`) — neither of those lists fixes an `@xmlName`.
///
/// The group's own name is no member of the policy: the arm pushes it from the resource's
/// physical id, exactly as the group's own create and update do.
const START_INSTANCE_REFRESH_MEMBERS: &[(&str, QueryMember)] = &[
    (PREFERENCES, QueryMember::Structure),
    ("Strategy", QueryMember::Scalar),
];
/// The member `StartInstanceRefresh` names the group in, and the member its answer carries the
/// refresh it created in.
const AUTO_SCALING_GROUP_NAME: &str = "AutoScalingGroupName";
const INSTANCE_REFRESH_ID: &str = "InstanceRefreshId";

/// The PREFERENCE members whose value is one of an ENUMERATION, with the constants each of
/// those enumerations publishes, in the order its model lists them
/// (`smithy_query(query="shape",shape="ScaleInProtectedInstances,StandbyInstances",
/// model_path="services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/\
/// smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json")`).
///
/// Spelled here rather than imported, for the reason the group-name tag beside it is
/// ([`super::GROUP_NAME_TAG`]): this crate reaches every owning service over its own WIRE and
/// links none of them. A constant that enumeration GAINS has to be added here too — until it
/// is, a declaration stating it is forwarded as the unknown one and refused, which is the same
/// answer a handler built against the older model gives.
const ENUMERATED_PREFERENCES: &[(&str, &[&str])] = &[
    ("ScaleInProtectedInstances", &["Refresh", "Ignore", "Wait"]),
    ("StandbyInstances", &["Terminate", "Ignore", "Wait"]),
];

/// What goes on the wire for an enumerated preference the declaration states a constant OUTSIDE
/// that enumeration for.
///
/// A resource handler is built against the owning service's API model, and it reads the
/// declaration INTO that model: a constant the enumeration does not publish is the UNKNOWN
/// constant, and what the SDK renders the unknown constant as is what the request carries. So
/// the owning service is asked about that rendering rather than about the text the template
/// wrote, and refuses it naming the whole set the member publishes — which is why a template
/// declaring a misspelled behaviour is told the behaviours there are.
const UNKNOWN_ENUMERATION_CONSTANT: &str = "null";

/// The preferences as the HANDLER reads them: every enumerated member whose declared constant
/// its enumeration does not publish carries the rendering of the unknown constant
/// ([`UNKNOWN_ENUMERATION_CONSTANT`]). Every other member goes on the wire exactly as the
/// policy declared it.
fn as_the_handler_reads_them(parameters: &mut [(String, String)]) {
    for (name, value) in parameters.iter_mut() {
        let Some(member) = name.strip_prefix(PREFERENCES).and_then(|member| member.strip_prefix('.'))
        else {
            continue;
        };
        let Some((_, published)) = ENUMERATED_PREFERENCES
            .iter()
            .find(|(enumerated, _)| *enumerated == member)
        else {
            continue;
        };
        if !published.contains(&value.as_str()) {
            *value = UNKNOWN_ENUMERATION_CONSTANT.to_string();
        }
    }
}

/// The member of the policy the preferences live under, which is also that call's own member.
const PREFERENCES: &str = "Preferences";

/// The two preference members that make a refresh a STAGED one: the thresholds it stops at and
/// the span it holds at each of them.
const CHECKPOINT_PERCENTAGES: &str = "CheckpointPercentages";
const CHECKPOINT_DELAY: &str = "CheckpointDelay";

/// Whether the deployment is HELD OPEN for the refresh `policy` asks for until the owning
/// service reports it over ([`readiness`]).
///
/// It is, for a refresh that runs straight through: the instances the policy asked to be
/// replaced are what the group's update consists of, so the stack reports the group updated
/// once they have been.
///
/// It is NOT, for a refresh that runs under CHECKPOINTS. Such a refresh is a STAGED
/// replacement the operator paces: it stops at each threshold the preferences state and holds
/// there for `CheckpointDelay` — "the amount of time, in seconds, to wait after a checkpoint
/// before continuing", a span of up to two days — and the work that span exists for is done
/// outside the deployment. CloudFormation starts such a refresh and reports the group updated;
/// a stack held open for the operator's own verification window would report no terminal status
/// for as long as the preferences asked for.
fn held_open_for(policy: &Value) -> bool {
    let stated = |member: &str| {
        policy
            .get(PREFERENCES)
            .and_then(|preferences| preferences.get(member))
            .is_some_and(|stated| !stated.is_null())
    };
    !stated(CHECKPOINT_PERCENTAGES) && !stated(CHECKPOINT_DELAY)
}

/// What the owning service answered when the refresh the policy asked for was started: the
/// refresh it recorded, and whether the deployment is held open for it ([`held_open_for`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::state) struct Started {
    /// `StartInstanceRefreshOutput$InstanceRefreshId`: the refresh that service created, which
    /// is what the wait on this resource asks that service about
    /// ([`crate::state::stabilising::StabilisationBarrier::awaited_operation`]).
    pub(in crate::state) instance_refresh_id: String,
    /// Whether the resource's update waits for that refresh to be over.
    pub(in crate::state) held_open: bool,
}

/// Why CloudFormation refuses the `UpdatePolicy` of `resource` as it stands, or `None` for a
/// policy it accepts — one declaring no such policy at all included.
///
/// CloudFormation's own account of a declaration no update could be carried out under
/// ([`crate::state::group_update_policy::GroupUpdatePolicy::refused`]), so it is reported in
/// CloudFormation's own words with nothing of an owning service around it: no service was asked
/// for anything, and the group is left exactly as it is.
///
/// Refused whatever the change touches: it is the policy governing THIS update.
///
/// It governs an update a CLIENT asked for, and nothing else: a deployment PUTTING a
/// configuration BACK ([`crate::state::provisioning::StackProvenance::putting_back`]) is
/// CloudFormation's own revert of an operation that already failed, so the policy declared
/// alongside the configuration being restored is not a verdict on it. A revert refused by it
/// could never be carried out at all — the stack would be left needing
/// `ContinueUpdateRollback` for a configuration it was in before anybody asked for anything —
/// so a refused update rolls back to the configuration it started from either way.
pub(in crate::state) fn refused_policy(
    stack: &crate::state::provisioning::StackProvenance,
    resource: &StoredResource,
) -> Option<String> {
    if stack.putting_back {
        return None;
    }
    declared_policy(stack, resource)?.refused.clone()
}

/// What `declared` asks for on `resource`, or `None` where this change asks for nothing beside
/// the group's own configuration change.
///
/// It asks for a refresh exactly when the resource's declaration carries the policy
/// ([`StackProvenance::group_updates`]) and this change touches the configuration the group
/// launches from — the one question
/// [`crate::state::replacing_update::launch_configuration_properties_changed`] answers for all
/// three of the group's policies, so none of them can read a change differently.
///
/// A resource this deployment is PUTTING BACK whatever the records say
/// ([`StackProvenance::reapplied`]) asks for one too: the owning service was asked for the
/// launch configuration the failed deployment declared, so the group may be holding it, and
/// what the put-back declares there is the launch configuration it had before — a change to
/// what the group launches from however the two records read. A STAGED refresh is the
/// exception, below.
///
/// `in_force` is the declaration the group carries now and `declared` the one being deployed.
pub(in crate::state) fn planned(
    stack: &crate::state::provisioning::StackProvenance,
    resource: &StoredResource,
    in_force: &Value,
    declared: &Value,
) -> Option<Value> {
    let refresh = declared_policy(stack, resource)?.instance_refresh.clone()?;
    // A STAGED refresh is not one a PUT-BACK starts ([`held_open_for`] records what a staged
    // refresh is): its stages are paced by delays the preferences ask for and driven from
    // outside the deployment, and a rollback is not an operator rolling a fleet out — it is
    // CloudFormation restoring the configuration a client's own update was to replace. A
    // rollback that left such a rollout running would have Amazon EC2 Auto Scaling refuse the
    // group's NEXT deployment for as long as those delays asked for, nobody having asked for
    // either.
    if stack.putting_back && !held_open_for(&refresh) {
        return None;
    }
    if !stack.reapplied.contains(&resource.logical_id)
        && !crate::state::replacing_update::launch_configuration_properties_changed(
            in_force, declared,
        )
    {
        return None;
    }
    Some(refresh)
}

/// What the `UpdatePolicy` of `resource` states, for the deployment in flight — read through the
/// one place that lookup is made, so every rule read off a group's policy reads the same record.
fn declared_policy<'policies>(
    stack: &'policies crate::state::provisioning::StackProvenance,
    resource: &StoredResource,
) -> Option<&'policies crate::state::group_update_policy::GroupUpdatePolicy> {
    crate::state::group_update_policy::for_resource(stack, &resource.logical_id)
}

/// Start the refresh `policy` declares on the group `name`, and report the refresh Amazon EC2
/// Auto Scaling created.
///
/// `Err` is that service's own refusal of the request the policy's preferences are — which is
/// what the group's update fails with, since the instances the deployment declared a
/// replacement for are not going to be replaced.
pub(in crate::state) async fn start(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
    policy: &Value,
) -> Result<Started, Refusal> {
    let mut parameters = query_members(
        policy,
        START_INSTANCE_REFRESH_MEMBERS,
        &[],
        &[],
        AUTOSCALING_GROUP,
    )?;
    as_the_handler_reads_them(&mut parameters);
    parameters.push((AUTO_SCALING_GROUP_NAME.to_string(), name.to_string()));
    let answered = call_query(
        ctx,
        AUTOSCALING_SIGNING_NAME,
        region,
        AUTOSCALING_API_VERSION,
        "StartInstanceRefresh",
        &parameters,
    )
    .await?;
    // The refresh that service recorded: an answer naming none leaves the deployment reporting
    // a replacement nothing is carrying out, which is reported as the failure it is rather than
    // as a group that was refreshed.
    xml_element(&answered, INSTANCE_REFRESH_ID)
        .filter(|refresh| !refresh.is_empty())
        .map(|instance_refresh_id| Started {
            instance_refresh_id,
            held_open: held_open_for(policy),
        })
        .ok_or_else(unnamed_refresh)
}

/// The refusal a `StartInstanceRefresh` answer carrying no `InstanceRefreshId` is reported as:
/// nothing named the refresh, so the deployment cannot follow the replacement the policy asked
/// for.
///
/// Worded as the sibling arms word the same answer (a `CreateDeployment` that named no
/// deployment): the class is the provider's own internal failure, since nothing about the
/// request was wrong.
fn unnamed_refresh() -> Refusal {
    Refusal {
        code: "InternalFailure".to_string(),
        message: "Amazon EC2 Auto Scaling answered StartInstanceRefresh without an \
                  InstanceRefreshId"
            .to_string(),
    }
}

/// The statuses an instance refresh has FINISHED in, from that service's own
/// `InstanceRefreshStatus` (`smithy_query(query="shape",shape="InstanceRefreshStatus",
/// model_path="services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/\
/// smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json")`: Pending | InProgress
/// | Successful | Failed | Cancelling | Cancelled | RollbackInProgress | RollbackFailed |
/// RollbackSuccessful | Baking): the one it finished in having replaced the instances it set
/// out to, and the four it finished in without.
const REFRESH_SUCCESSFUL: &str = "Successful";
const REFRESH_SETTLED_WITHOUT_REPLACING: &[&str] = &[
    "Cancelled",
    "Failed",
    "RollbackFailed",
    "RollbackSuccessful",
];

/// The members a refresh is read back by, and the two its report carries its outcome in.
const INSTANCE_REFRESH_IDS: &str = "InstanceRefreshIds.member.1";
const STATUS: &str = "Status";
const STATUS_REASON: &str = "StatusReason";

/// Whether the refresh `refresh_id` names has replaced the group's instances, read from Amazon
/// EC2 Auto Scaling's own `DescribeInstanceRefreshes`.
///
/// A refresh that ended `Successful` replaced them, so the resource's update is finished. One
/// that settled in any other terminal status did not, and nothing is going to: the resource's
/// update failed, carrying what that service recorded about it — the `StatusReason` it holds,
/// which for a refresh a CloudWatch monitor stopped is that monitor's own verdict — rather than
/// waiting the window out. Every other status is a refresh still running, which is what holds
/// the wait: a client reading the group while it holds sees the replacement happening, and the
/// stack reports its update complete only once the instances the policy asked to be replaced
/// have been.
///
/// An answer that reports no status at all is about a refresh that service does not hold, which
/// can never answer the question, so the wait is ended as the failure it is; a refusal of the
/// READ says nothing about the refresh and is reported as the unanswered read it is.
pub(in crate::state) async fn readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
    refresh_id: &str,
) -> Result<Readiness, Refusal> {
    let parameters = vec![
        (AUTO_SCALING_GROUP_NAME.to_string(), name.to_string()),
        (INSTANCE_REFRESH_IDS.to_string(), refresh_id.to_string()),
    ];
    let answered = call_query(
        ctx,
        AUTOSCALING_SIGNING_NAME,
        region,
        AUTOSCALING_API_VERSION,
        "DescribeInstanceRefreshes",
        &parameters,
    )
    .await?;
    // The request names ONE refresh, so the first `<member>` of the answer's list is that
    // refresh, exactly as the group's own read takes the first of its list.
    let reported = xml_scalar_children(&answered, "member");
    let status = reported
        .get(STATUS)
        .and_then(Value::as_str)
        .unwrap_or_default();
    if status == REFRESH_SUCCESSFUL {
        return Ok(Readiness::Ready);
    }
    if !status.is_empty() && !REFRESH_SETTLED_WITHOUT_REPLACING.contains(&status) {
        return Ok(Readiness::Pending(status.to_string()));
    }
    if status.is_empty() {
        return Ok(Readiness::Failed(no_such_refresh(refresh_id)));
    }
    let recorded = reported
        .get(STATUS_REASON)
        .and_then(Value::as_str)
        .filter(|reason| !reason.is_empty())
        .map(ToString::to_string);
    Ok(Readiness::Failed(recorded.unwrap_or_else(|| {
        settled_without_replacing(refresh_id, status)
    })))
}

/// What the provider reports for a refresh Amazon EC2 Auto Scaling does not hold: the
/// replacement it was carrying out can no longer be established, so the group is not reported
/// as refreshed.
fn no_such_refresh(refresh_id: &str) -> String {
    format!(
        "Amazon EC2 Auto Scaling no longer holds the instance refresh {refresh_id}, so the \
         replacement it was carrying out could not be completed."
    )
}

/// What it reports for a refresh that finished without replacing the group's instances and
/// recorded no reason of its own: the refresh and the status it settled in.
fn settled_without_replacing(refresh_id: &str, status: &str) -> String {
    format!(
        "The instance refresh {refresh_id} ended {status}, so the instances this update \
         declared a replacement for were not replaced."
    )
}
