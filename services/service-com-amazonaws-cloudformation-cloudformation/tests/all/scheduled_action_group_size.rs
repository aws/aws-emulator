// SPDX-License-Identifier: CC0-1.0

//! The `UpdatePolicy` that asks a stack update to leave the SIZE of an Auto Scaling group alone,
//! end to end over the wire.
//!
//! RULE: **where `UpdatePolicy.AutoScalingScheduledAction.IgnoreUnmodifiedGroupSizeProperties` is
//! true, a stack update leaves the group's current `MinSize`, `MaxSize` and `DesiredCapacity`
//! alone for every one of them the template restates UNCHANGED — so a size set outside the
//! template survives the update — while a size the template states differently, and every other
//! changed property, is applied.** "If true, CloudFormation ignores differences in group size
//! properties between your current Auto Scaling group and the `AutoScalingGroup` resource of your
//! template during a stack update. If you modify any of the group size property values in your
//! template, CloudFormation uses the modified values and updates your Auto Scaling group."
//!
//! Why a client cares: this policy exists so that scheduled scaling survives a deployment. A
//! client that scales a group on a schedule — or lets a scaling policy do it — and then deploys a
//! cooldown or launch-template change has its capacity reset by an update that should not have
//! touched it, which is exactly the outcome the policy is declared to prevent.
//!
//! The rows differ along what the rule generalises over: whether the policy asks for it at all,
//! which size property the out-of-band caller moved, and whether the template's own value for
//! that property changed in the update.

use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    autoscaling, call, create_stack, ec2, member, router, wait_for_the_transition, xml_text,
    xml_texts,
};

/// The logical id the template gives the group.
const GROUP: &str = "Group";

/// How a client resolves the image its instances would boot from, as the suites beside this one
/// do: the newest available image the `amazon` owner publishes under the AL2023 name family.
const AMAZON: &str = "amazon";
const AVAILABLE: &str = "available";
const AL2023_NAME_PATTERN: &str = "al2023-ami-2*-kernel-*-x86_64";

/// A published instance type, and the zone the group is declared in.
const INSTANCE_TYPE: &str = "t3.micro";
const ZONE: &str = "us-east-1a";

/// The template every row deploys: a group of no instances at all — the sizes are what this suite
/// is about, not the fleet — whose `UpdatePolicy` and declared sizes the row writes in.
const TEMPLATE: &str = r#"
Parameters:
  Cooldown:
    Type: String
    Default: "300"
  MaxSize:
    Type: String
    Default: "1"
Resources:
  Launch:
    Type: AWS::EC2::LaunchTemplate
    Properties:
      LaunchTemplateData:
        ImageId: __IMAGE__
        InstanceType: __INSTANCE_TYPE__
  Group:
    Type: AWS::AutoScaling::AutoScalingGroup
    Properties:
      MinSize: "0"
      MaxSize: !Ref MaxSize
      DesiredCapacity: "0"
      Cooldown: !Ref Cooldown
      AvailabilityZones:
        - __ZONE__
      LaunchTemplate:
        LaunchTemplateId: !Ref Launch
        Version: !GetAtt Launch.LatestVersionNumber
    UpdatePolicy:
      AutoScalingScheduledAction:
        IgnoreUnmodifiedGroupSizeProperties: __IGNORES__
"#;

/// One row: what the policy states, what a caller set out of band, what the update changes, and
/// the sizes the group must read back with afterwards.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// What `IgnoreUnmodifiedGroupSizeProperties` states.
    ignores: bool,
    /// The `MaxSize` a caller sets OUT OF BAND after the create, as a scheduled action would.
    out_of_band_max_size: i32,
    /// The `MaxSize` the template states in the update, and the cooldown it states with it.
    updated_template_max_size: &'static str,
    updated_cooldown: &'static str,
    /// The `MaxSize` the group must report once that update has settled.
    expected_max_size: i32,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the policy asking for it, the template's sizes unchanged",
            stack: "scheduled-action-keeps-size",
            ignores: true,
            out_of_band_max_size: 2,
            updated_template_max_size: "1",
            updated_cooldown: "301",
            expected_max_size: 2,
        },
        Row {
            case: "the policy asking for it, the template raising the ceiling itself",
            stack: "scheduled-action-applies-a-changed-size",
            ignores: true,
            out_of_band_max_size: 2,
            updated_template_max_size: "4",
            updated_cooldown: "301",
            expected_max_size: 4,
        },
        Row {
            case: "the policy stating false, so the template's ceiling is reapplied",
            stack: "scheduled-action-reapplies-size",
            ignores: false,
            out_of_band_max_size: 2,
            updated_template_max_size: "1",
            updated_cooldown: "301",
            expected_max_size: 1,
        },
    ]
}

/// The template of `row`, launching from `image`.
fn template(row: &Row, image: &str) -> String {
    TEMPLATE
        .replace("__IMAGE__", image)
        .replace("__INSTANCE_TYPE__", INSTANCE_TYPE)
        .replace("__ZONE__", ZONE)
        .replace("__IGNORES__", &row.ignores.to_string())
}

/// The parameter members one deployment passes.
fn parameters(cooldown: &str, max_size: &str) -> Vec<(String, String)> {
    vec![
        member("Parameters.member.1.ParameterKey", "Cooldown"),
        member("Parameters.member.1.ParameterValue", cooldown),
        member("Parameters.member.2.ParameterKey", "MaxSize"),
        member("Parameters.member.2.ParameterValue", max_size),
    ]
}

/// The id of the newest available Amazon-owned image of the AL2023 family.
async fn newest_al2023_image(case: &str, router: &MultiServiceRouter) -> String {
    let (code, body) = ec2(
        router,
        "DescribeImages",
        &[
            ("Owner.1", AMAZON),
            ("Filter.1.Name", "name"),
            ("Filter.1.Value.1", AL2023_NAME_PATTERN),
            ("Filter.2.Name", "state"),
            ("Filter.2.Value.1", AVAILABLE),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected Amazon EC2 to describe its images, got {code} {body}"
    );
    xml_texts(&body, "imageId")
        .into_iter()
        .zip(xml_texts(&body, "creationDate"))
        .max_by(|left, right| left.1.cmp(&right.1))
        .map(|(image_id, _)| image_id)
        .unwrap_or_else(|| panic!("case {case:?}: expected an available image, got {body}"))
}

/// The sizes and the cooldown the owning service reports for `group` right now.
async fn reported_sizes(case: &str, router: &MultiServiceRouter, group: &str) -> (i32, i32, i32, i32) {
    let (code, body) = autoscaling(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected Amazon EC2 Auto Scaling to describe {group}, got {code} {body}"
    );
    let read = |member: &str| -> i32 {
        xml_text(&body, member)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the group to report {member}, got {body}")
            })
            .parse()
            .unwrap_or_else(|_| panic!("case {case:?}: expected a whole number for {member}"))
    };
    (
        read("MinSize"),
        read("MaxSize"),
        read("DesiredCapacity"),
        read("DefaultCooldown"),
    )
}

/// The physical id the stack reports for one of its resources.
async fn physical_id(case: &str, router: &MultiServiceRouter, stack: &str, logical: &str) -> String {
    let (code, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeStackResource({logical}) to answer, got {code} {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_default()
}

/// The `StackStatus` the stack reports right now.
async fn stack_status(case: &str, router: &MultiServiceRouter, stack: &str) -> String {
    let (code, body) = call(router, "DescribeStacks", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeStacks({stack}) to answer, got {code} {body}"
    );
    xml_text(&body, "StackStatus").unwrap_or_default()
}

#[tokio::test]
async fn an_unmodified_group_size_survives_a_stack_update_under_the_scheduled_action_policy() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let image = newest_al2023_image(case, &router).await;
        let body = template(&row, &image);

        let (code, answer) = create_stack(&router, row.stack, &body, &parameters("300", "1")).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected CreateStack to succeed, got {code} {answer}"
        );
        wait_for_the_transition().await;
        let created = stack_status(case, &router, row.stack).await;
        assert_eq!(
            created, "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {created:?}"
        );
        let group = physical_id(case, &router, row.stack, GROUP).await;

        // A caller raises the ceiling OUT OF BAND, which is what a scheduled action does to a
        // group between deployments.
        let (code, answer) = autoscaling(
            &router,
            "UpdateAutoScalingGroup",
            &[
                ("AutoScalingGroupName", group.as_str()),
                ("MaxSize", &row.out_of_band_max_size.to_string()),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the out-of-band UpdateAutoScalingGroup to be accepted, got \
             {code} {answer}"
        );
        let (_, raised, _, _) = reported_sizes(case, &router, &group).await;
        assert_eq!(
            raised, row.out_of_band_max_size,
            "case {case:?}: expected the out-of-band ceiling to be in force before the update"
        );

        // ...and the stack is updated: a new cooldown, with the template's own sizes as the row
        // states them.
        let (code, answer) = call(
            &router,
            "UpdateStack",
            &[
                vec![
                    member("StackName", row.stack),
                    member("TemplateBody", &body),
                ],
                parameters(row.updated_cooldown, row.updated_template_max_size),
            ]
            .concat(),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected UpdateStack to be accepted, got {code} {answer}"
        );
        wait_for_the_transition().await;
        let updated = stack_status(case, &router, row.stack).await;
        assert_eq!(
            updated, "UPDATE_COMPLETE",
            "case {case:?}: expected the update to complete, got {updated:?}"
        );

        // The group reads back with the ceiling the rule leaves it at, the sizes the template
        // never changed, and the cooldown the update DID change.
        let (min_size, max_size, desired, cooldown) = reported_sizes(case, &router, &group).await;
        assert_eq!(
            max_size, row.expected_max_size,
            "case {case:?}: expected the group to report MaxSize {}, got {max_size}",
            row.expected_max_size
        );
        assert_eq!(
            (min_size, desired),
            (0, 0),
            "case {case:?}: expected the sizes nobody changed to stay at zero, got \
             MinSize {min_size} and DesiredCapacity {desired}"
        );
        assert_eq!(
            cooldown.to_string(),
            row.updated_cooldown,
            "case {case:?}: expected the changed cooldown to be applied, got {cooldown}"
        );
    }
}
