// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arm of Amazon EC2's PLACEMENT GROUP: the group an
//! `AWS::EC2::PlacementGroup` declares, "in which to launch instances". One file of [`super`]'s
//! per-type arms, dispatched to by its `Provisioner`.
//!
//! ## The rule this file carries
//!
//! A resource a stack declares EXISTS in the service that owns it: `CreatePlacementGroup` makes
//! the group under the name CloudFormation decided, so `DescribePlacementGroups` answers that
//! name for as long as the stack holds the resource and answers
//! `InvalidPlacementGroup.Unknown` only once the group has really been deleted — and an Auto
//! Scaling group or an instance placed in it lands in a group Amazon EC2 holds rather than in
//! none.
//!
//! ## What travels onto the call
//!
//! "Ref returns the name of the placement group" and the type publishes no name property at all
//! — "if you don't specify a name, CloudFormation generates a unique physical ID" — so the group
//! is created under this resource's own physical id and no identifier is taken over. Every other
//! property of the type is a member of that create under the name of the same spelling
//! ([`PLACEMENT_GROUP_CREATE_MEMBERS`]), and a property outside that catalogue is REFUSED rather
//! than dropped ([`query_members`]), so a stack never reports a group configured differently from
//! its declaration. Which combinations of them are legal — a partition count only with the
//! `partition` strategy, a spread level only with `spread` — is Amazon EC2's to state, and its
//! refusal fails the resource and rolls the stack back.
//!
//! The tags CloudFormation gives the group are written after the create, through the one call
//! Amazon EC2 publishes for the tags of a resource that exists ([`tag_ec2_resource`]): the set
//! carries the `aws:cloudformation:*` keys that service admits from a provisioner rather than
//! from a caller's own `TagSpecifications`, exactly as every other Amazon EC2 resource of a stack
//! is tagged.
//!
//! The group is `available` as its create answers, so nothing of its creation is held open; the
//! delete is immediate in the same way. Every property of the type is create-only
//! ([`super::super::template::replacement_properties`]), so a changed declaration REPLACES the
//! group rather than being applied to it — there is no update arm here.

use super::*;

/// `AWS::EC2::PlacementGroup`: the placement group `CreatePlacementGroup` makes. "Ref returns the
/// name of the placement group", which is the name CloudFormation decided and this resource's
/// physical id.
pub(crate) const EC2_PLACEMENT_GROUP: &str = "AWS::EC2::PlacementGroup";

/// The members `CreatePlacementGroup` takes that a declaration states, from Amazon EC2's own
/// model (`smithy_query(query="operation",operation="CreatePlacementGroup",
/// model_path="services/service-com-amazonaws-ec2-amazonec2/smithy-model/\
/// com-amazonaws-ec2-amazonec2.json")`): the strategy the group is organised by, the number of
/// partitions a partition group has and the level a spread group spreads over.
///
/// The type's properties ARE these members, each spelled identically; the group's NAME is no
/// property of the type at all, so the arm pushes it from the resource's physical id, and the
/// tags travel on the create's own `TagSpecifications` ([`PLACEMENT_GROUP_PROPERTIES_NOT_SENT`]).
const PLACEMENT_GROUP_CREATE_MEMBERS: &[(&str, QueryMember)] = &[
    ("PartitionCount", QueryMember::Scalar),
    ("SpreadLevel", QueryMember::Scalar),
    ("Strategy", QueryMember::Scalar),
];

/// The `AWS::EC2::PlacementGroup` properties the walk does NOT turn into a member of that call:
/// the tag set, which reaches that service through the call it publishes for the tags of a
/// resource that exists ([`tag_ec2_resource`]).
const PLACEMENT_GROUP_PROPERTIES_NOT_SENT: &[&str] = &[TAGS_PROPERTY];

/// The property the type publishes its tag set as.
const TAGS_PROPERTY: &str = "Tags";

/// The error code Amazon EC2 answers for a placement group this account does not hold, which the
/// delete and the drift read judge "already gone" on — the CODE, never a message, which carries
/// the request's own group name.
const INVALID_PLACEMENT_GROUP_UNKNOWN: &str = "InvalidPlacementGroup.Unknown";

/// The element an answer carries the reported groups under, from that output member's own
/// `@xmlName` (`placementGroupSet`).
const REPORTED_PLACEMENT_GROUP_SET: &str = "placementGroupSet";

/// The attributes the create publishes, as `(attribute, element of the answered group)`.
///
/// The two values only Amazon EC2 can report — the `pg-…` id it minted and the ARN built around
/// it — beside the name the group was created under, which is what this type's `Ref` returns and
/// its one documented `Fn::GetAtt` value.
const PLACEMENT_GROUP_ATTRIBUTES: &[(&str, &str)] = &[
    ("GroupArn", "groupArn"),
    ("GroupId", "groupId"),
    ("GroupName", "groupName"),
];

/// The scalar properties `DescribePlacementGroups` reports back under the names the type declares,
/// as `(property, member)`, for drift detection: every member the answer spells with an initial
/// lower-case letter is reported under its own name once [`ec2_reported_entry`] has capitalised
/// it.
///
/// The SCALAR members only, which is the position every arm whose properties are not all scalars
/// is in ([`super::drift`] documents it): the tags travel as a nested list rather than as a scalar
/// member.
const PLACEMENT_GROUP_REPORTED_PROPERTIES: &[(&str, &str)] = &[
    ("PartitionCount", "PartitionCount"),
    ("SpreadLevel", "SpreadLevel"),
    ("Strategy", "Strategy"),
];

/// Create the placement group an `AWS::EC2::PlacementGroup` declares, in Amazon EC2 — so a client
/// that deployed the stack reads the group back through that service's own
/// `DescribePlacementGroups` under the name the stack published, and every instance placed in it
/// really lands in it.
///
/// The group keeps the name CloudFormation generated for the resource, which is its physical id,
/// so nothing of the resource's identity changes: the create publishes the id and the ARN Amazon
/// EC2 minted beside that name, read off the group that service answered with rather than
/// computed here.
pub(super) async fn create_ec2_placement_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let group_name = resource.physical_resource_id.clone();
    let mut parameters = query_members(
        &resource.properties,
        PLACEMENT_GROUP_CREATE_MEMBERS,
        &[],
        PLACEMENT_GROUP_PROPERTIES_NOT_SENT,
        EC2_PLACEMENT_GROUP,
    )?;
    parameters.push(("GroupName".to_string(), group_name.clone()));
    let answered = call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        "CreatePlacementGroup",
        &parameters,
    )
    .await?;
    // The group that service recorded: an answer naming none leaves the stack reporting a group
    // nothing holds, which is reported as the failure it is.
    let group_id = xml_element(&answered, "groupId")
        .filter(|id| !id.is_empty())
        .ok_or_else(|| Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: "CreatePlacementGroup answered no groupId".to_string(),
        })?;
    tag_ec2_resource(
        ctx,
        region,
        &group_id,
        &tags_of(&resource.properties, propagated),
    )
    .await?;
    let attributes = PLACEMENT_GROUP_ATTRIBUTES
        .iter()
        .filter_map(|(attribute, element)| {
            xml_element(&answered, element)
                .filter(|reported| !reported.is_empty())
                .map(|reported| ((*attribute).to_string(), reported))
        })
        .collect();
    Ok(Created::attributes(attributes))
}

/// Delete the placement group a stack created, addressed by the name it was created under — this
/// resource's physical id.
///
/// A group Amazon EC2 no longer holds ([`INVALID_PLACEMENT_GROUP_UNKNOWN`], judged on the CODE) is
/// already in the state the delete asks for.
pub(super) async fn delete_ec2_placement_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    match call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        "DeletePlacementGroup",
        &[("GroupName".to_string(), physical_resource_id.to_string())],
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == INVALID_PLACEMENT_GROUP_UNKNOWN => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The group's configuration as Amazon EC2 reports it, for drift detection: that service's own
/// record of the name the stack published, under the property names the type declares those
/// members as. A group it no longer holds was deleted, which is what `None` reports.
pub(super) async fn describe_ec2_placement_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let answered = match call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        "DescribePlacementGroups",
        &[(
            "GroupName.1".to_string(),
            physical_resource_id.to_string(),
        )],
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == INVALID_PLACEMENT_GROUP_UNKNOWN => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let reported = ec2_reported_entry(&answered, REPORTED_PLACEMENT_GROUP_SET);
    if reported.is_empty() {
        return Ok(None);
    }
    Ok(Some(reported_as_properties(
        &Value::Object(reported),
        PLACEMENT_GROUP_REPORTED_PROPERTIES,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The type is one a template may DECLARE and one something PROVISIONS: a recognised type with
    /// no provisioner would deploy as declared-only, reporting a stack resource nothing created —
    /// which is a name every read of the owning service answers "unknown" for.
    #[test]
    fn the_type_is_recognized_and_provisioned() {
        assert!(
            crate::state::resource_types::is_recognized(EC2_PLACEMENT_GROUP),
            "case {EC2_PLACEMENT_GROUP:?}: expected the catalogue of recognised types to carry \
             it, it does not"
        );
        assert!(
            crate::state::provisioner::provisioner_for(EC2_PLACEMENT_GROUP).is_some(),
            "case {EC2_PLACEMENT_GROUP:?}: expected a provisioner, got none"
        );
    }

    /// The group is addressed by the NAME CloudFormation decided — "Ref returns the name of the
    /// placement group" — so its identity is not one the owning service assigns.
    #[test]
    fn the_identity_is_the_name_cloudformation_decides() {
        assert!(
            !crate::state::template::identity_is_service_assigned(EC2_PLACEMENT_GROUP),
            "case {EC2_PLACEMENT_GROUP:?}: expected the name CloudFormation decides to be the \
             identity, the type is read as service-assigned"
        );
    }

    /// One row of the create table below: the case, the declaration, and the members the create
    /// must carry for it.
    type CreateRow = (&'static str, Value, &'static [(&'static str, &'static str)]);

    /// RULE: the create carries the group under the name the stack gave the resource, every
    /// declared property under the member of the same name, and the tags through the call that
    /// tags a resource that exists; a property the type does not publish is refused rather than
    /// dropped.
    #[test]
    fn the_create_carries_the_declaration_under_the_name_the_stack_decided() {
        let rows: &[CreateRow] = &[
            (
                "a cluster group",
                ::serde_json::json!({"Strategy": "cluster"}),
                &[("Strategy", "cluster")],
            ),
            (
                "a partition group with a count",
                ::serde_json::json!({"Strategy": "partition", "PartitionCount": 3}),
                &[("Strategy", "partition"), ("PartitionCount", "3")],
            ),
            (
                "a spread group with a level",
                ::serde_json::json!({"Strategy": "spread", "SpreadLevel": "host"}),
                &[("Strategy", "spread"), ("SpreadLevel", "host")],
            ),
            (
                "a group the declaration states nothing of",
                ::serde_json::json!({}),
                &[],
            ),
        ];
        for (case, properties, expected) in rows {
            let resource = declared("a-group", properties.clone());
            let parameters = query_members(
                &resource.properties,
                PLACEMENT_GROUP_CREATE_MEMBERS,
                &[],
                PLACEMENT_GROUP_PROPERTIES_NOT_SENT,
                EC2_PLACEMENT_GROUP,
            )
            .unwrap_or_else(|refusal| {
                panic!("case {case:?}: expected the declaration to travel, got {refusal:?}")
            });
            for (member, value) in *expected {
                assert!(
                    parameters
                        .iter()
                        .any(|(sent, carried)| sent == member && carried == value),
                    "case {case:?}: expected {member}={value} on the create, got {parameters:?}"
                );
            }
            assert_eq!(
                parameters.len(),
                expected.len(),
                "case {case:?}: expected only the declared members on the create, got \
                 {parameters:?}"
            );
        }
        // The tags the stack gives the group travel through the call Amazon EC2 publishes for the
        // tags of a resource that exists, so the declared tags and the ones CloudFormation
        // propagates are one set ([`tags_of`]).
        let tagged = declared(
            "a-tagged-group",
            ::serde_json::json!({"Strategy": "cluster", "Tags": [{"Key": "team", "Value": "core"}]}),
        );
        let tags = tags_of(
            &tagged.properties,
            &[(
                "aws:cloudformation:stack-name".to_string(),
                "a-stack".to_string(),
            )],
        );
        assert!(
            tags.iter().any(|(key, value)| key == "team" && value == "core")
                && tags
                    .iter()
                    .any(|(key, _)| key == "aws:cloudformation:stack-name"),
            "case \"a tagged group\": expected the declared and the propagated tags, got {tags:?}"
        );
        // A property the type does not publish is refused rather than sent under a member this
        // create does not take.
        let unmapped = declared(
            "an-unmapped-group",
            ::serde_json::json!({"Strategy": "cluster", "ParentGroupId": "pg-1"}),
        );
        assert!(
            query_members(
                &unmapped.properties,
                PLACEMENT_GROUP_CREATE_MEMBERS,
                &[],
                PLACEMENT_GROUP_PROPERTIES_NOT_SENT,
                EC2_PLACEMENT_GROUP,
            )
            .is_err(),
            "case \"a property the type does not publish\": expected a refusal, the create was \
             built"
        );
    }

    /// One declared resource, as the deployment records it before its create is made: the physical
    /// id is the name CloudFormation generated for it.
    fn declared(physical_resource_id: &str, properties: Value) -> StoredResource {
        StoredResource {
            logical_id: "Group".to_string(),
            resource_type: EC2_PLACEMENT_GROUP.to_string(),
            physical_resource_id: physical_resource_id.to_string(),
            attributes: BTreeMap::new(),
            metadata: None,
            properties,
            materialised: false,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }
}
