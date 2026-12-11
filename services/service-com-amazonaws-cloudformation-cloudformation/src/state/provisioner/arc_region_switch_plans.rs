// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of Amazon Application Recovery Controller's REGION SWITCH
//! plane: the plan an `AWS::ARCRegionSwitch::Plan` declares. One file of [`super`]'s per-type
//! arms, dispatched to by its `Provisioner`, with the type's own name, the attributes it
//! publishes and its create-only properties beside them, so the registry of recognised types,
//! the return-value catalogue and the replacement rules cannot spell them differently.
//!
//! ## Why the plan is really created
//!
//! `CreatePlan` takes the plan's whole definition — the name, the two Regions, the recovery
//! approach, the execution role and the workflows among it — and answers the `plan` it made,
//! carrying the `arn` that service MINTED for it. That ARN is the handle every later call of
//! that service on a plan takes (`GetPlan$arn`, `UpdatePlan$arn`, `DeletePlan$arn`,
//! `StartPlanExecution$planArn`, and the tagging calls' own `arn`), so it is this resource's
//! physical id and what the type's `Ref` returns —
//! [`super::super::template::identity_is_service_assigned`] names the type for exactly that
//! reason. A stack that reported the plan created while nothing created it would publish an
//! ARN that resolves to nothing: no plan to read, no plan to execute and no tag set on one.
//!
//! ## The properties
//!
//! The type's properties are the owning API's own members with each initial letter
//! upper-cased, which is how a resource type spells them, and the model itself says which of
//! them a declaration states: the members marked `create-and-read` are the plan's `Name`, its
//! `Regions`, its `RecoveryApproach` and its `PrimaryRegion` — create-only, so a declaration
//! stating another value for one asks for a DIFFERENT plan
//! ([`PLAN_REPLACEMENT_PROPERTIES`]) — and the members marked `full` are the ones
//! `UpdatePlan` takes on the plan the stack already has. The `read` members are the plan's
//! `Owner` and `Version`, which that service decides and this type publishes as
//! `Fn::GetAtt` attributes beside the `Arn` ([`PLAN_ATTRIBUTES`]).
//!
//! The declared tag set is the `Tags` CloudFormation's tagging convention gives every
//! taggable type ([`tags_of`]), carried onto the create's own `tags` map and reconciled
//! afterwards through that service's own `TagResource`/`UntagResource`, which is what a
//! stack's own tags change through ([`retag_arc_region_switch_plan`]).
//!
//! A declared property no call carries is REFUSED rather than dropped
//! ([`refuse_unmapped_properties`]): a plan reported created with fewer workflows than its
//! declaration asked for is the shallow success this arm exists to avoid.
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here checks a declared value: every constraint is that service's own — a plan's
//! two Regions have to be two DIFFERENT Regions, its `name` is
//! `^[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,30}[a-zA-Z0-9])?$`, its `executionRole` an IAM role ARN,
//! its `recoveryApproach` one of the two the enum admits and its
//! `recoveryTimeObjectiveMinutes` inside `1..10080` — so a declaration outside one of them is
//! refused BY that service, and that refusal is what fails the resource and rolls the stack
//! back, in that service's own wording.

use super::*;

/// ARC Region Switch's signing name, from its model (`sigv4Name: arc-region-switch`, which is
/// also its `awsService.arnNamespace`), and the `X-Amz-Target` prefix its service shape's own
/// name gives: it speaks `awsJson1_0`, so its calls ride on [`call_json_rpc_named`], naming
/// the operation so a refusal is reported the way that service's own SDK raises it.
pub(in crate::state) const ARC_REGION_SWITCH_SIGNING_NAME: &str = "arc-region-switch";
const ARC_REGION_SWITCH_TARGET_PREFIX: &str = "ArcRegionSwitch";

/// The resource type this module provisions. The middle segment is that model's own
/// `awsService.cloudFormationName` (`ARCRegionSwitch`).
pub(in crate::state) const ARC_REGION_SWITCH_PLAN: &str = "AWS::ARCRegionSwitch::Plan";

/// The operations this module calls, as that service's own model names them.
const CREATE_PLAN: &str = "CreatePlan";
const GET_PLAN: &str = "GetPlan";
const UPDATE_PLAN: &str = "UpdatePlan";
const DELETE_PLAN: &str = "DeletePlan";
const LIST_TAGS_FOR_RESOURCE: &str = "ListTagsForResource";
const TAG_RESOURCE: &str = "TagResource";
const UNTAG_RESOURCE: &str = "UntagResource";

/// The error code that service answers for a plan it does not hold (`ResourceNotFoundException`,
/// the modelled 404 of `GetPlan`, `UpdatePlan`, `DeletePlan` and the tagging calls), which is
/// what says a delete has nothing left to remove and a read has no plan to report. Judged on
/// the CODE and never on a message, which carries the request's own values.
const ARC_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The code that service answers for a request it refuses as invalid — a plan whose two Regions
/// name one Region twice is one. Read by [`super::handler_reporting`], which records the
/// `HandlerErrorCode` class this type's provider files such a refusal under.
pub(in crate::state) const ARC_VALIDATION_EXCEPTION: &str = "ValidationException";

/// The member every call on one plan addresses it by, and the member the plan's own record
/// carries the ARN that service minted in.
const ARN_MEMBER: &str = "arn";

/// The member the create, the update and the read answer the plan's record in.
const PLAN_MEMBER: &str = "plan";

/// The members of that record this type publishes as `Fn::GetAtt` attributes: the account that
/// owns the plan and the version the service holds it at.
const OWNER_MEMBER: &str = "owner";
const VERSION_MEMBER: &str = "version";

/// The member the create takes its tag MAP in, the member the tag read answers one in, and the
/// member the untag takes the keys to drop in.
const TAGS_MEMBER: &str = "tags";
const RESOURCE_TAGS_MEMBER: &str = "resourceTags";
const RESOURCE_TAG_KEYS_MEMBER: &str = "resourceTagKeys";

/// Every `Fn::GetAtt` attribute an [`ARC_REGION_SWITCH_PLAN`] publishes, in the sorted order a
/// resource's own attribute map holds them in: the ARN that service minted for the plan — which
/// is also what its `Ref` returns and its primary identifier — beside the two read-only members
/// of the plan's record, the account that owns it and the version it is held at.
pub(in crate::state) const PLAN_ATTRIBUTES: &[&str] = &[
    PLAN_ARN_ATTRIBUTE,
    PLAN_OWNER_ATTRIBUTE,
    PLAN_VERSION_ATTRIBUTE,
];
/// See [`PLAN_ATTRIBUTES`].
pub(in crate::state) const PLAN_ARN_ATTRIBUTE: &str = "Arn";
/// See [`PLAN_ATTRIBUTES`].
pub(in crate::state) const PLAN_OWNER_ATTRIBUTE: &str = "Owner";
/// See [`PLAN_ATTRIBUTES`].
pub(in crate::state) const PLAN_VERSION_ATTRIBUTE: &str = "Version";

/// The properties the plan is CREATED with and no call changes afterwards, beside its `Name`
/// (which is in that position for every type whose owning service cannot rename the resource,
/// and which the naming rules read off the declaration rather than from here): the two Regions
/// the switch is between, the recovery approach it takes and the Region the application normally
/// runs in. The model marks all four `create-and-read` and `UpdatePlan` carries no member for
/// any of them, so a declaration stating one differently asks for a DIFFERENT plan.
pub(in crate::state) const PLAN_REPLACEMENT_PROPERTIES: &[&str] = &[
    PRIMARY_REGION_PROPERTY,
    RECOVERY_APPROACH_PROPERTY,
    REGIONS_PROPERTY,
];

/// The properties of the type whose values travel to that service, each the member of the same
/// name with its initial letter lower-cased.
const NAME_PROPERTY: &str = "Name";
const REGIONS_PROPERTY: &str = "Regions";
const RECOVERY_APPROACH_PROPERTY: &str = "RecoveryApproach";
const PRIMARY_REGION_PROPERTY: &str = "PrimaryRegion";
const DESCRIPTION_PROPERTY: &str = "Description";
const EXECUTION_ROLE_PROPERTY: &str = "ExecutionRole";
const RECOVERY_TIME_OBJECTIVE_MINUTES_PROPERTY: &str = "RecoveryTimeObjectiveMinutes";
const ASSOCIATED_ALARMS_PROPERTY: &str = "AssociatedAlarms";
const TRIGGERS_PROPERTY: &str = "Triggers";
const WORKFLOWS_PROPERTY: &str = "Workflows";
const REPORT_CONFIGURATION_PROPERTY: &str = "ReportConfiguration";
const SERVICE_QUOTA_CHECKS_ENABLED_PROPERTY: &str = "ServiceQuotaChecksEnabled";
/// The tag set the type publishes, which travels as the create's own `tags` map rather than as
/// a member of this name.
const TAGS_PROPERTY: &str = "Tags";

/// The members `CreatePlan` takes the declaration's properties as: every property the model
/// marks `create-and-read` or `full`, which is the whole definition of a plan.
const PLAN_CREATE_PROPERTIES: &[&str] = &[
    ASSOCIATED_ALARMS_PROPERTY,
    DESCRIPTION_PROPERTY,
    EXECUTION_ROLE_PROPERTY,
    NAME_PROPERTY,
    PRIMARY_REGION_PROPERTY,
    RECOVERY_APPROACH_PROPERTY,
    RECOVERY_TIME_OBJECTIVE_MINUTES_PROPERTY,
    REGIONS_PROPERTY,
    REPORT_CONFIGURATION_PROPERTY,
    SERVICE_QUOTA_CHECKS_ENABLED_PROPERTY,
    TRIGGERS_PROPERTY,
    WORKFLOWS_PROPERTY,
];

/// The members `UpdatePlan` takes: the properties the model marks `full`, which are the ones
/// that call carries for the plan the ARN already names. The create-only four
/// ([`PLAN_REPLACEMENT_PROPERTIES`] and the `Name`) are no members of it at all, so a
/// declaration that restates one of them is a REPLACEMENT rather than a change carried here.
const PLAN_UPDATE_PROPERTIES: &[&str] = &[
    ASSOCIATED_ALARMS_PROPERTY,
    DESCRIPTION_PROPERTY,
    EXECUTION_ROLE_PROPERTY,
    RECOVERY_TIME_OBJECTIVE_MINUTES_PROPERTY,
    REPORT_CONFIGURATION_PROPERTY,
    SERVICE_QUOTA_CHECKS_ENABLED_PROPERTY,
    TRIGGERS_PROPERTY,
    WORKFLOWS_PROPERTY,
];

/// Every property this layer applies: the definition the create carries, plus the `Tags` the
/// tagging convention gives the type. A declared property outside this set is refused
/// ([`refuse_unmapped_properties`]) rather than reported as applied by nothing.
const PLAN_PROPERTIES: &[&str] = &[
    ASSOCIATED_ALARMS_PROPERTY,
    DESCRIPTION_PROPERTY,
    EXECUTION_ROLE_PROPERTY,
    NAME_PROPERTY,
    PRIMARY_REGION_PROPERTY,
    RECOVERY_APPROACH_PROPERTY,
    RECOVERY_TIME_OBJECTIVE_MINUTES_PROPERTY,
    REGIONS_PROPERTY,
    REPORT_CONFIGURATION_PROPERTY,
    SERVICE_QUOTA_CHECKS_ENABLED_PROPERTY,
    TAGS_PROPERTY,
    TRIGGERS_PROPERTY,
    WORKFLOWS_PROPERTY,
];

/// Create the Region switch plan an `AWS::ARCRegionSwitch::Plan` declares, so a client that
/// deployed the stack finds the plan in that service's own `GetPlan` and `ListPlans` — and can
/// start, tag or delete it with the identifier the stack published — rather than reading
/// nothing back for it.
///
/// The plan is recorded in the service that OWNS it, so everything about it is that service's
/// to decide: a pair naming one Region twice, a name outside the pattern a plan's name takes,
/// an execution role that is no IAM role ARN and a recovery time objective outside the range
/// the member declares are all its refusals, which fail the resource and roll the stack back
/// rather than publishing an ARN for a plan nothing holds.
///
/// What comes back is the ARN that service minted, which no naming rule could compute: it is
/// this resource's physical id and the value of its own `Arn` attribute, so both are reported
/// off the create's own answer, beside the `Owner` and `Version` the record carries.
pub(super) async fn create_arc_region_switch_plan(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, PLAN_PROPERTIES)?;
    let mut request = declared_members(&resource.properties, PLAN_CREATE_PROPERTIES)?;
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }
    let answered = call_arc_region_switch(ctx, region, CREATE_PLAN, &Value::Object(request)).await?;
    reported_creation(CREATE_PLAN, &answered)
}

/// Apply a CHANGED declaration to the plan the stack already has, through the one call that
/// rewrites one: `UpdatePlan` takes the plan's ARN together with the members the model marks
/// `full`, so the plan keeps the ARN the stack published and every execution already recorded
/// against it.
///
/// The create-only properties are no members of that call, so a declaration restating one of
/// them never reaches here: it is a replacement ([`PLAN_REPLACEMENT_PROPERTIES`], and the
/// `Name` through [`super::super::template::name_is_create_only`]). The `Tags` travel
/// separately ([`retag_arc_region_switch_plan`]).
pub(super) async fn update_arc_region_switch_plan(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let mut request = declared_members(declared, PLAN_UPDATE_PROPERTIES)?;
    request.insert(
        ARN_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    let answered = call_arc_region_switch(ctx, region, UPDATE_PLAN, &Value::Object(request)).await?;
    reported_creation(UPDATE_PLAN, &answered)
}

/// Delete the plan a stack created, by the ARN it was created under — this resource's physical
/// id. A plan that service no longer holds (its modelled 404) is already in the state the
/// delete asks for; a plan it refuses to delete because an execution is still running is that
/// service's own refusal, which fails the resource rather than being read as a plan that went.
pub(super) async fn delete_arc_region_switch_plan(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    match call_arc_region_switch(
        ctx,
        region,
        DELETE_PLAN,
        &Value::Object(plan_handle(physical_resource_id)),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == ARC_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The plan's configuration as that service reports it, for drift detection: the members
/// `GetPlan` answers, under the property names the type declares them with — so the two
/// documents a drift detection compares are in one spelling and a plan in step with its
/// template is never reported as modified.
///
/// A plan that service no longer holds reports as deleted (`None`). The `Tags` are not reported
/// here: the plan's record carries none — its tag set is a read of its own — so they are never
/// read as drift rather than compared against a set this read cannot see.
pub(super) async fn describe_arc_region_switch_plan(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let Some(plan) = reported_plan(ctx, region, physical_resource_id).await? else {
        return Ok(None);
    };
    let mut properties = Map::new();
    for property in PLAN_CREATE_PROPERTIES {
        let Some(reported) = plan
            .get(lower_initial(property))
            .filter(|value| !value.is_null())
        else {
            continue;
        };
        let reported = if *property == ASSOCIATED_ALARMS_PROPERTY {
            associated_alarms(reported, upper_initialled)?
        } else {
            upper_initialled(reported, 0)?
        };
        properties.insert((*property).to_string(), reported);
    }
    Ok(Some(Value::Object(properties)))
}

/// Bring the plan's tags to the set this deployment gives it, through that service's own
/// `TagResource`/`UntagResource`: the create's `tags` map applies to the plan that call creates
/// and to no plan that already exists, and `UpdatePlan` carries no tag member at all, so this
/// is the one place the set a carried-forward plan ends up carrying is reconciled.
///
/// Idempotent, as every re-tagging arm is: a plan whose tags already agree with the set yields
/// two empty halves and nothing is called about it. A plan that service no longer holds has no
/// tags to reconcile.
pub(super) async fn retag_arc_region_switch_plan(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let handle = plan_handle(&resource.physical_resource_id);
    let listed = match call_arc_region_switch(
        ctx,
        region,
        LIST_TAGS_FOR_RESOURCE,
        &Value::Object(handle.clone()),
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == ARC_RESOURCE_NOT_FOUND => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    let held = reported_tag_map(&listed, RESOURCE_TAGS_MEMBER);
    let (added, removed) = tag_delta(&held, &tags_of(declared, propagated));
    if !added.is_empty() {
        let mut request = handle.clone();
        request.insert(
            TAGS_MEMBER.to_string(),
            Value::Object(tags_as_map(&added)),
        );
        call_arc_region_switch(ctx, region, TAG_RESOURCE, &Value::Object(request)).await?;
    }
    if !removed.is_empty() {
        let mut request = handle;
        request.insert(
            RESOURCE_TAG_KEYS_MEMBER.to_string(),
            tag_keys_as_list(&removed),
        );
        call_arc_region_switch(ctx, region, UNTAG_RESOURCE, &Value::Object(request)).await?;
    }
    Ok(())
}

/// The plan that service reports for one ARN, or `None` where it holds none — which for a READ
/// is a plan that is gone rather than a failure.
async fn reported_plan(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    arn: &str,
) -> Result<Option<Value>, Refusal> {
    match call_arc_region_switch(ctx, region, GET_PLAN, &Value::Object(plan_handle(arn))).await {
        Ok(answered) => Ok(answered.get(PLAN_MEMBER).cloned()),
        Err(refusal) if refusal.code == ARC_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// What a create or an update of the plan answered, as the stack records it: the ARN that
/// service minted — this resource's identity — beside the two read-only members the type
/// publishes as attributes.
///
/// An answer carrying no plan, or a plan carrying no ARN, is reported as a FAILURE: nothing
/// addresses a plan by an identity nothing minted, so this is never recorded as a resource with
/// a physical id this module invented.
fn reported_creation(operation: &str, answered: &Value) -> Result<Created, Refusal> {
    let plan = answered
        .get(PLAN_MEMBER)
        .ok_or_else(|| unanswered(operation, PLAN_MEMBER))?;
    let Some(arn) = reported_text(plan, ARN_MEMBER) else {
        return Err(unanswered(operation, ARN_MEMBER));
    };
    let mut attributes = BTreeMap::new();
    attributes.insert(PLAN_ARN_ATTRIBUTE.to_string(), arn.clone());
    if let Some(owner) = reported_text(plan, OWNER_MEMBER) {
        attributes.insert(PLAN_OWNER_ATTRIBUTE.to_string(), owner);
    }
    if let Some(version) = reported_text(plan, VERSION_MEMBER) {
        attributes.insert(PLAN_VERSION_ATTRIBUTE.to_string(), version);
    }
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// The refusal for a 2xx answer that carried none of the members its own output models.
fn unanswered(operation: &str, member: &str) -> Refusal {
    Refusal {
        code: UNIDENTIFIED_FAILURE.to_string(),
        message: format!("{operation} answered no {member}"),
    }
}

/// The request one call on a single plan is addressed by: the one member every such call takes,
/// carrying the ARN that service minted.
fn plan_handle(arn: &str) -> Map<String, Value> {
    let mut request = Map::new();
    request.insert(ARN_MEMBER.to_string(), Value::String(arn.to_string()));
    request
}

/// The declared properties `properties` names, as the MEMBERS the owning API takes them as:
/// each property's initial letter lower-cased, over the whole document ([`camel_cased`]),
/// which is the one difference between a resource type's property names and the API members
/// they are.
///
/// A property the declaration does not state is absent from the request rather than sent as a
/// value this module guessed; which of them a call REQUIRES is that service's own to enforce.
fn declared_members(
    declared: &Value,
    properties: &[&str],
) -> Result<Map<String, Value>, Refusal> {
    let mut request = Map::new();
    for property in properties {
        let Some(stated) = declared
            .get(*property)
            .filter(|value| !value.is_null())
        else {
            continue;
        };
        let carried = if *property == ASSOCIATED_ALARMS_PROPERTY {
            associated_alarms(stated, camel_cased)?
        } else {
            camel_cased(stated, 0)?
        };
        request.insert(lower_initial(property), carried);
    }
    Ok(request)
}

/// The associated-alarm map with `recase` applied to each alarm's own members and its KEYS left
/// exactly as stated.
///
/// `AssociatedAlarmMap`'s keys are the CALLER's own names for the alarms it associates — the
/// map's key target is a plain `String`, not a modelled member name — so re-casing them would
/// rename the alarms a plan is associated with. The VALUES are `AssociatedAlarm` structures,
/// whose members are property names like any other, so they are re-cased in both directions by
/// the same walk the rest of the document takes.
///
/// A declaration stating something that is not a map at all states no alarm map: it is passed
/// through the walk as it came, so the owning operation's own validation is what refuses it
/// rather than this provider dropping it.
fn associated_alarms(
    stated: &Value,
    recase: fn(&Value, usize) -> Result<Value, Refusal>,
) -> Result<Value, Refusal> {
    let Value::Object(alarms) = stated else {
        return recase(stated, 0);
    };
    let mut recased = Map::new();
    for (name, alarm) in alarms {
        recased.insert(name.clone(), recase(alarm, 0)?);
    }
    Ok(Value::Object(recased))
}

/// One operation of that service on the awsJson1_0 wire its model declares, named so a refusal
/// is reported the way that service's own SDK raises it.
async fn call_arc_region_switch(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    call_json_rpc_named(
        ctx,
        ARC_REGION_SWITCH_SIGNING_NAME,
        region,
        AWS_JSON_1_0,
        &format!("{ARC_REGION_SWITCH_TARGET_PREFIX}.{operation}"),
        operation,
        request,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every member either call carries is a property the type publishes, and every property
    /// the create carries is one this layer applies: the catalogues cannot drift apart, which
    /// is what keeps a declaration from being reported as applied while a member went nowhere.
    #[test]
    fn every_carried_property_is_one_the_type_publishes() {
        for property in PLAN_CREATE_PROPERTIES
            .iter()
            .chain(PLAN_UPDATE_PROPERTIES)
            .chain(PLAN_REPLACEMENT_PROPERTIES)
        {
            assert!(
                PLAN_PROPERTIES.contains(property),
                "case {property:?}: expected the property to be one this layer applies, got \
                 {PLAN_PROPERTIES:?}"
            );
        }
    }

    /// The create-only properties are no members of the update, and the update's members are
    /// all create members too: the model marks the first four `create-and-read` and the rest
    /// `full`.
    #[test]
    fn the_update_carries_no_create_only_property() {
        for property in PLAN_REPLACEMENT_PROPERTIES.iter().chain(&[NAME_PROPERTY]) {
            assert!(
                !PLAN_UPDATE_PROPERTIES.contains(property),
                "case {property:?}: expected the create-only property to be no member of \
                 UpdatePlan, got {PLAN_UPDATE_PROPERTIES:?}"
            );
        }
        for property in PLAN_UPDATE_PROPERTIES {
            assert!(
                PLAN_CREATE_PROPERTIES.contains(property),
                "case {property:?}: expected every updatable property to travel on the create \
                 too, got {PLAN_CREATE_PROPERTIES:?}"
            );
        }
    }

    /// An alarm map's KEYS are the caller's own names, so neither direction of the re-casing
    /// walk renames them, while the alarm's own members change case in both.
    #[test]
    fn an_alarm_maps_keys_are_left_as_stated() {
        let stated = ::serde_json::json!({
            "ApplicationHealthAlarm": {
                "ResourceIdentifier": "arn:aws:cloudwatch:us-east-1:000000000000:alarm:health",
                "AlarmType": "applicationHealth",
            },
        });
        let carried = associated_alarms(&stated, camel_cased).expect("a map of one alarm");
        let alarm = carried
            .get("ApplicationHealthAlarm")
            .unwrap_or_else(|| panic!("the key is left as stated, got {carried}"));
        assert_eq!(
            alarm.get("alarmType").and_then(Value::as_str),
            Some("applicationHealth"),
            "expected the alarm's members lower-initialled, got {carried}"
        );
        let reported = associated_alarms(&carried, upper_initialled).expect("the way back");
        assert_eq!(
            reported, stated,
            "expected the walk back to restore the declaration, got {reported}"
        );
    }
}
