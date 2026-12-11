// SPDX-License-Identifier: CC0-1.0

//! What an update that changes an `AWS::IAM::InstanceProfile` does to the profile the stack
//! already has, end to end over the awsQuery wire.
//!
//! RULE under test: **a property of a resource type the owning service publishes a call to
//! change on a resource that already exists is APPLIED to that resource — the logical id
//! reports `UPDATE_COMPLETE` on the SAME physical resource id and the owning service reports
//! the new value — while a property no call of that service changes is create-only, so a
//! declaration restating one REPLACES the resource; a supported property change is never
//! refused by the provider.** For this type that means the `Roles` list reaches IAM as the
//! `RemoveRoleFromInstanceProfile`/`AddRoleToInstanceProfile` pair a client would make on the
//! profile the stack created, while `InstanceProfileName` and `Path` — the profile's own
//! identity and the path its ARN is built from, which no IAM call moves on a profile that
//! exists — replace it.
//!
//! Without it no stack that declares an instance profile can be updated at all: an instance
//! profile is how a CloudFormation-managed instance or Auto Scaling group gets its role, so a
//! routine role swap would take the whole stack into rollback.
//!
//! The rows differ along what the rule generalises over: which property the update changes,
//! whether the template NAMES the profile or leaves the name to CloudFormation, the path the
//! profile sits under, how the declaration spells the role it carries (a `Ref` to a role of
//! the same template, and the role's own name written out), and the `UpdateReplacePolicy` the
//! replaced profile is declared with.
//!
//! Every assertion is a client's: the stack is read through `DescribeStackResources` and
//! `DescribeStackEvents`, and the profile through IAM's own `GetInstanceProfile`, so a role
//! the stack reports as swapped is one IAM really holds on that profile.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{
    deletion_policy, resource_status, status,
};

use crate::harness::{
    call, create_stack, member, physical_resource_id, router, settled_stack_status, xml_text,
    xml_texts, REGION,
};
use crate::stack_lifecycle::{acknowledging_iam, iam, resource_event_statuses, ACCOUNT_ID};

/// The logical id the profile is declared under in every revision below.
const PROFILE: &str = "Profile";

/// The logical ids of the two roles every template declares, so a row can swap the profile
/// from one to the other.
const FIRST_ROLE: &str = "RoleOne";
const SECOND_ROLE: &str = "RoleTwo";

/// The trust policy both roles carry, `AssumeRolePolicyDocument` being required on the type.
fn trust_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "ec2.amazonaws.com"},
            "Action": "sts:AssumeRole"
        }]
    })
}

/// How a row's declaration names the role the profile carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RoleSpelling {
    /// `{"Ref": "<logical id>"}`, which resolves to the role's name.
    Reference,
    /// The role's own name, written out by the template.
    Name,
}

/// One revision of the template: the two roles, and the profile carrying the role
/// `logical_role` names under the name and path the revision states.
///
/// `name` is the `InstanceProfileName` the revision declares, or `None` for a name
/// CloudFormation generates; `path` is the `Path` it declares, or `None` for IAM's default.
fn template(
    stack: &str,
    logical_role: &str,
    spelling: RoleSpelling,
    name: Option<&str>,
    path: Option<&str>,
    policy: Option<&str>,
) -> String {
    let role = match spelling {
        RoleSpelling::Reference => json!({"Ref": logical_role}),
        RoleSpelling::Name => json!(role_name(stack, logical_role)),
    };
    let mut properties = json!({"Roles": [role]});
    if let Some(name) = name {
        properties["InstanceProfileName"] = json!(name);
    }
    if let Some(path) = path {
        properties["Path"] = json!(path);
    }
    let mut profile = json!({
        "Type": "AWS::IAM::InstanceProfile",
        "Properties": properties,
    });
    if let (Some(policy), Some(members)) = (policy, profile.as_object_mut()) {
        members.insert(
            "UpdateReplacePolicy".to_string(),
            Value::String(policy.to_string()),
        );
    }
    json!({
        "Resources": {
            FIRST_ROLE: declared_role(stack, FIRST_ROLE),
            SECOND_ROLE: declared_role(stack, SECOND_ROLE),
            PROFILE: profile,
        },
        "Outputs": {"ProfileRef": {"Value": {"Ref": PROFILE}}},
    })
    .to_string()
}

/// One of the two roles a template declares, under the name this suite computes for it.
fn declared_role(stack: &str, logical_role: &str) -> Value {
    json!({
        "Type": "AWS::IAM::Role",
        "Properties": {
            "RoleName": role_name(stack, logical_role),
            "AssumeRolePolicyDocument": trust_policy(),
        },
    })
}

/// The name the role `logical_role` of stack `stack` is declared under — computed here from
/// the row rather than read back out of the answer being checked.
fn role_name(stack: &str, logical_role: &str) -> String {
    format!("{stack}-{}", logical_role.to_lowercase())
}

/// What IAM holds under the profile `name`: its `Arn`, its `Path` and the names of the roles
/// it carries — `None` where IAM holds no profile of that name at all.
///
/// The profile's own `Arn` and `Path` precede its `Roles` in the record IAM reports
/// (`InstanceProfile`), so the first of each is the profile's rather than a role's.
async fn held_profile(
    router: &MultiServiceRouter,
    name: &str,
) -> Option<(String, String, Vec<String>)> {
    let (code, body) = iam(router, "GetInstanceProfile", &[("InstanceProfileName", name)]).await;
    if code != 200 {
        return None;
    }
    Some((
        xml_text(&body, "Arn").unwrap_or_default(),
        xml_text(&body, "Path").unwrap_or_default(),
        xml_texts(&body, "RoleName"),
    ))
}

/// Deploy `body` as stack `stack` and assert the create completed.
async fn deploy(router: &MultiServiceRouter, case: &str, stack: &str, body: &str) {
    let (code, answer) = create_stack(router, stack, body, &acknowledging_iam(&[])).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack({stack}) answered {code}: {answer}"
    );
    let settled = settled_stack_status(case, router, REGION, stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {settled:?}"
    );
}

/// Update stack `stack` to `body` and answer the status it settles on.
async fn redeploy(router: &MultiServiceRouter, case: &str, stack: &str, body: &str) -> String {
    let mut members = vec![member("StackName", stack), member("TemplateBody", body)];
    members.extend(acknowledging_iam(&[]));
    let (code, answer) = call(router, "UpdateStack", &members).await;
    assert_eq!(
        code, 200,
        "case {case:?}: UpdateStack({stack}) answered {code}: {answer}"
    );
    settled_stack_status(case, router, REGION, stack).await
}

/// One row of the in-place table: how the profile is declared, and which role it is moved to.
struct InPlaceRow {
    case: &'static str,
    stack: &'static str,
    /// The `InstanceProfileName` both revisions declare, or `None` for a generated name.
    declared_name: Option<&'static str>,
    /// The `Path` both revisions declare, or `None` for IAM's default.
    path: Option<&'static str>,
    /// How the first revision spells the role it carries.
    before: RoleSpelling,
    /// How the second revision spells the role it carries.
    after: RoleSpelling,
}

/// RULE: a changed `Roles` list is applied to the profile the stack already has — the same
/// physical resource id, the same ARN, and the role the template now declares reported by
/// IAM's own `GetInstanceProfile`.
#[tokio::test]
async fn a_changed_roles_list_is_applied_to_the_profile_the_stack_created() {
    let rows = &[
        InPlaceRow {
            case: "a profile the template names, at the default path",
            stack: "cfnprofile-named",
            declared_name: Some("cfn-named-profile"),
            path: None,
            before: RoleSpelling::Reference,
            after: RoleSpelling::Reference,
        },
        InPlaceRow {
            case: "a profile CloudFormation names, at a path of its own",
            stack: "cfnprofile-generated",
            declared_name: None,
            path: Some("/department/compute/"),
            before: RoleSpelling::Reference,
            after: RoleSpelling::Reference,
        },
        InPlaceRow {
            case: "a role referenced before and written out by name after",
            stack: "cfnprofile-spelled",
            declared_name: Some("cfn-spelled-profile"),
            path: None,
            before: RoleSpelling::Reference,
            after: RoleSpelling::Name,
        },
        InPlaceRow {
            case: "a role written out by name in both revisions, at a path of its own",
            stack: "cfnprofile-literal",
            declared_name: Some("cfn-literal-profile"),
            path: Some("/compute/"),
            before: RoleSpelling::Name,
            after: RoleSpelling::Name,
        },
    ];

    for row in rows {
        let case = row.case;
        let router = router();
        deploy(
            &router,
            case,
            row.stack,
            &template(
                row.stack,
                FIRST_ROLE,
                row.before,
                row.declared_name,
                row.path,
                None,
            ),
        )
        .await;

        let created = physical_resource_id(&router, case, row.stack, PROFILE).await;
        if let Some(declared) = row.declared_name {
            assert_eq!(
                created, declared,
                "case {case:?}: expected the declared profile name as the physical id, got \
                 {created:?}"
            );
        }
        let expected_path = row.path.unwrap_or("/");
        let before = held_profile(&router, &created).await.unwrap_or_else(|| {
            panic!("case {case:?}: expected IAM to hold the profile {created:?} after the create")
        });
        assert_eq!(
            before.2,
            vec![role_name(row.stack, FIRST_ROLE)],
            "case {case:?}: expected the first role on the created profile, got {before:?}"
        );
        assert_eq!(
            before.1, expected_path,
            "case {case:?}: expected the declared path on the created profile, got {before:?}"
        );
        let expected_arn = format!(
            "arn:aws:iam::{ACCOUNT_ID}:instance-profile{expected_path}{created}"
        );
        assert_eq!(
            before.0, expected_arn,
            "case {case:?}: expected the profile's ARN to be built from its path and name, got \
             {before:?}"
        );

        // The update swaps the role the profile carries and states every other property
        // exactly as the deployed revision did: an in-place change.
        let settled = redeploy(
            &router,
            case,
            row.stack,
            &template(
                row.stack,
                SECOND_ROLE,
                row.after,
                row.declared_name,
                row.path,
                None,
            ),
        )
        .await;
        assert_eq!(
            settled,
            status::UPDATE_COMPLETE,
            "case {case:?}: expected the role swap to complete, got {settled:?} with the events \
             {:?}",
            resource_event_statuses(&router, case, row.stack, PROFILE).await
        );

        // The profile kept its identity: the same physical resource id, the same ARN and the
        // same path, so everything that named it goes on resolving.
        let updated = physical_resource_id(&router, case, row.stack, PROFILE).await;
        assert_eq!(
            updated, created,
            "case {case:?}: expected the profile to keep its physical id {created:?}, got \
             {updated:?}"
        );
        let after = held_profile(&router, &created).await.unwrap_or_else(|| {
            panic!("case {case:?}: expected IAM to still hold the profile {created:?}")
        });
        assert_eq!(
            after.0, before.0,
            "case {case:?}: expected the profile to keep its ARN {:?}, got {after:?}",
            before.0
        );
        assert_eq!(
            after.1, before.1,
            "case {case:?}: expected the profile to keep its path {:?}, got {after:?}",
            before.1
        );

        // ...and it carries the role the template now declares, and only that one: "only one
        // role can be assigned to an EC2 instance profile at a time".
        assert_eq!(
            after.2,
            vec![role_name(row.stack, SECOND_ROLE)],
            "case {case:?}: expected IAM to report the newly declared role, got {after:?}"
        );

        // The logical id reports the update, never a failure.
        let events = resource_event_statuses(&router, case, row.stack, PROFILE).await;
        assert!(
            events
                .iter()
                .any(|reported| reported == resource_status::UPDATE_COMPLETE),
            "case {case:?}: expected an UPDATE_COMPLETE event for the profile, got {events:?}"
        );
        assert!(
            !events
                .iter()
                .any(|reported| reported == resource_status::UPDATE_FAILED),
            "case {case:?}: expected no UPDATE_FAILED event for the profile, got {events:?}"
        );
    }
}

/// One row of the replacement table: which create-only property the update restates.
struct ReplacementRow {
    case: &'static str,
    stack: &'static str,
    /// The `InstanceProfileName` the two revisions declare — `None` for a name CloudFormation
    /// generates, which is what lets a row restate another property and still leave a name for
    /// the replacement to be created under.
    first_name: Option<&'static str>,
    second_name: Option<&'static str>,
    /// The `Path` the two revisions declare.
    first_path: Option<&'static str>,
    second_path: Option<&'static str>,
}

/// RULE: a create-only property of the type — the profile's own name, and the path its ARN is
/// built from — REPLACES the profile instead: the logical id completes on a NEW physical id,
/// and `UpdateReplacePolicy` `Retain` leaves the old profile with IAM and records one
/// `DELETE_SKIPPED` against it.
#[tokio::test]
async fn a_changed_create_only_property_replaces_the_profile_and_retains_the_old_one() {
    let rows = &[
        ReplacementRow {
            case: "a renamed profile",
            stack: "cfnprofile-renamed",
            first_name: Some("cfn-renamed-profile-one"),
            second_name: Some("cfn-renamed-profile-two"),
            first_path: None,
            second_path: None,
        },
        ReplacementRow {
            case: "a profile moved to another path, under a generated name",
            stack: "cfnprofile-repathed",
            first_name: None,
            second_name: None,
            first_path: Some("/first/"),
            second_path: Some("/second/"),
        },
    ];

    for row in rows {
        let case = row.case;
        let router = router();
        deploy(
            &router,
            case,
            row.stack,
            &template(
                row.stack,
                FIRST_ROLE,
                RoleSpelling::Reference,
                row.first_name,
                row.first_path,
                Some(deletion_policy::RETAIN),
            ),
        )
        .await;
        let created = physical_resource_id(&router, case, row.stack, PROFILE).await;
        assert!(
            held_profile(&router, &created).await.is_some(),
            "case {case:?}: expected IAM to hold the profile {created:?} after the create"
        );

        let settled = redeploy(
            &router,
            case,
            row.stack,
            &template(
                row.stack,
                FIRST_ROLE,
                RoleSpelling::Reference,
                row.second_name,
                row.second_path,
                Some(deletion_policy::RETAIN),
            ),
        )
        .await;
        assert_eq!(
            settled,
            status::UPDATE_COMPLETE,
            "case {case:?}: expected the replacing update to complete, got {settled:?} with the \
             events {:?}",
            resource_event_statuses(&router, case, row.stack, PROFILE).await
        );

        // The replacement is a DIFFERENT profile: a new physical id, held by IAM under the
        // path this revision declares and carrying the declared role.
        let replacement = physical_resource_id(&router, case, row.stack, PROFILE).await;
        assert_ne!(
            replacement, created,
            "case {case:?}: expected the replacement to carry a new physical id, got \
             {replacement:?} for both"
        );
        if let Some(declared) = row.second_name {
            assert_eq!(
                replacement, declared,
                "case {case:?}: expected the newly declared name as the physical id, got \
                 {replacement:?}"
            );
        }
        let held = held_profile(&router, &replacement)
            .await
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected IAM to hold the replacement {replacement:?}")
            });
        assert_eq!(
            held.1,
            row.second_path.unwrap_or("/"),
            "case {case:?}: expected the replacement at the declared path, got {held:?}"
        );
        assert_eq!(
            held.2,
            vec![role_name(row.stack, FIRST_ROLE)],
            "case {case:?}: expected the declared role on the replacement, got {held:?}"
        );

        // ...and the profile it replaced was RETAINED: IAM still holds it, and the stack
        // recorded one skipped deletion rather than a delete.
        assert!(
            held_profile(&router, &created).await.is_some(),
            "case {case:?}: expected IAM to still hold the retained profile {created:?}"
        );
        let events = resource_event_statuses(&router, case, row.stack, PROFILE).await;
        assert!(
            events
                .iter()
                .any(|reported| reported == resource_status::DELETE_SKIPPED),
            "case {case:?}: expected a DELETE_SKIPPED event for the retained profile, got \
             {events:?}"
        );
        assert!(
            !events
                .iter()
                .any(|reported| reported == resource_status::UPDATE_FAILED),
            "case {case:?}: expected no UPDATE_FAILED event for the profile, got {events:?}"
        );
    }
}
