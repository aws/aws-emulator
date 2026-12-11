// SPDX-License-Identifier: CC0-1.0

//! `AWS::ARCRegionSwitch::Plan` is a type a template may DECLARE: every operation that submits a
//! template admits a body declaring one, and the catalogue entries behind that say what a
//! resource of the type is identified by, what it reports and which of its properties a resource
//! cannot take a new value for.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the catalogue
//! a submitted template is held to, so a body declaring it is admitted and the type reports the
//! identity and the return values its own schema publishes** — the half of the rule this crate
//! owns on its own. It is the mirror of `unrecognized_resource_types.rs`, which pins the other
//! direction: a type CloudFormation does NOT know is refused `Template format error:
//! Unrecognized resource types: [<types>]`, and that refusal must never be the answer for a type
//! AWS publishes.
//!
//! What the stack then DOES with the declaration — the `CreatePlan`, `UpdatePlan`, `DeletePlan`
//! and tagging calls, the plan a client reads back, its removal with the stack and the refusals
//! it answers — needs ARC Region Switch mounted beside this one, so it lives in the router's own
//! cross-service suite (`core/router/tests/all/cloudformation_provisions_arc_region_switch_\
//! plans.rs`). This suite asserts admission and the per-type catalogue entries, which is what a
//! client sees before any resource is attempted.
//!
//! The rows differ along what the rule generalises over: which optional properties the
//! declaration states, how many plans one body declares, the template spelling (JSON and YAML),
//! and whether the declaration stands beside a resource of another type.

use service_com_amazonaws_cloudformation_cloudformation::state::primary_identifier;
use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    name_property_candidates, published_attribute_names, read_only_properties,
    replacement_properties, IMPLEMENTED_RESOURCE_TYPES,
};

use crate::stack_lifecycle::{call, create_stack, member, router, xml_text};

/// The resource type under test, spelled as AWS's own resource-type reference publishes it (the
/// middle segment is that service model's `awsService.cloudFormationName`).
const ARC_REGION_SWITCH_PLAN: &str = "AWS::ARCRegionSwitch::Plan";

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The execution role every declared plan names, which is the form `IamRoleArn`'s own pattern
/// fixes.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/ArcRegionSwitchStackRole";

/// The role a manual-approval step of a declared workflow names.
const APPROVAL_ROLE: &str = "arn:aws:iam::000000000000:role/ArcApprover";

/// One row: a template body declaring at least one plan, and the name of the stack it is
/// submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

/// The workflow set the bodies below declare, as a template spells it: the API's own members with
/// each initial letter upper-cased.
fn workflow_json() -> String {
    format!(
        r#"[{{"WorkflowTargetAction": "activate",
             "WorkflowDescription": "the activate workflow",
             "Steps": [{{"Name": "approve-shift",
               "ExecutionBlockType": "ManualApproval",
               "ExecutionBlockConfiguration": {{
                 "ExecutionApprovalConfig": {{
                   "ApprovalRole": "{APPROVAL_ROLE}",
                   "TimeoutMinutes": 60}}}}}}]}}]"#
    )
}

fn rows() -> Vec<Row> {
    let workflows = workflow_json();
    vec![
        // The required set alone, with every return value the type publishes read back through
        // `Outputs`.
        Row {
            case: "the required set alone, with every return value read back",
            stack_name: "arc-region-switch-plan-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{"Plan": {{"Type": "{ARC_REGION_SWITCH_PLAN}",
                       "Properties": {{"Name": "AdmittedPlan",
                         "Regions": ["us-east-1", "us-west-2"],
                         "RecoveryApproach": "activePassive",
                         "ExecutionRole": "{EXECUTION_ROLE}",
                         "Workflows": {workflows}}}}}}},
                     "Outputs": {{"PlanRef": {{"Value": {{"Ref": "Plan"}}}},
                       "PlanArn": {{"Value": {{"Fn::GetAtt": ["Plan", "Arn"]}}}},
                       "PlanOwner": {{"Value": {{"Fn::GetAtt": ["Plan", "Owner"]}}}},
                       "PlanVersion": {{"Value": {{"Fn::GetAtt": ["Plan", "Version"]}}}}}}}}"#
            ),
        },
        // Every optional property the type publishes beside the required set, active/active.
        Row {
            case: "every optional property the type publishes",
            stack_name: "arc-region-switch-plan-full",
            template: format!(
                r#"{{"Resources": {{"Plan": {{"Type": "{ARC_REGION_SWITCH_PLAN}",
                     "Properties": {{"Name": "FullPlan",
                       "Regions": ["eu-west-1", "eu-central-1"],
                       "RecoveryApproach": "activeActive",
                       "PrimaryRegion": "eu-west-1",
                       "Description": "the full plan",
                       "RecoveryTimeObjectiveMinutes": 45,
                       "ServiceQuotaChecksEnabled": true,
                       "ExecutionRole": "{EXECUTION_ROLE}",
                       "AssociatedAlarms": {{"ApplicationHealthAlarm": {{
                         "ResourceIdentifier":
                           "arn:aws:cloudwatch:eu-west-1:000000000000:alarm:application-health",
                         "AlarmType": "applicationHealth"}}}},
                       "Tags": {{"team": "resilience"}},
                       "Workflows": {workflows}}}}}}}}}"#
            ),
        },
        // The YAML spelling, with a short-form intrinsic reading the published ARN.
        Row {
            case: "the YAML spelling, with a short-form intrinsic",
            stack_name: "arc-region-switch-plan-yaml",
            template: format!(
                "\
Resources:
  Plan:
    Type: {ARC_REGION_SWITCH_PLAN}
    Properties:
      Name: YamlPlan
      Regions:
        - us-east-1
        - us-west-2
      RecoveryApproach: activePassive
      ExecutionRole: {EXECUTION_ROLE}
      Workflows:
        - WorkflowTargetAction: activate
          WorkflowDescription: the activate workflow
          Steps:
            - Name: approve-shift
              ExecutionBlockType: ManualApproval
              ExecutionBlockConfiguration:
                ExecutionApprovalConfig:
                  ApprovalRole: {APPROVAL_ROLE}
                  TimeoutMinutes: 60
Outputs:
  PlanArn:
    Value: !GetAtt Plan.Arn
"
            ),
        },
        // Two plans in one body, beside a resource of another type: the catalogue admits every
        // type a body declares or none of them.
        Row {
            case: "two plans beside a resource of another type",
            stack_name: "arc-region-switch-plan-mixed",
            template: format!(
                r#"{{"Resources": {{
                     "First": {{"Type": "{ARC_REGION_SWITCH_PLAN}",
                       "Properties": {{"Name": "FirstPlan",
                         "Regions": ["us-east-1", "us-west-2"],
                         "RecoveryApproach": "activePassive",
                         "ExecutionRole": "{EXECUTION_ROLE}",
                         "Workflows": {workflows}}}}},
                     "Second": {{"Type": "{ARC_REGION_SWITCH_PLAN}",
                       "Properties": {{"Name": "SecondPlan",
                         "Regions": ["ap-south-1", "ap-southeast-2"],
                         "RecoveryApproach": "activeActive",
                         "ExecutionRole": "{EXECUTION_ROLE}",
                         "Workflows": {workflows}}}}},
                     "Topic": {{"Type": "AWS::SNS::Topic",
                       "Properties": {{"TopicName": "arc-region-switch-topic"}}}}}}}}"#
            ),
        },
    ]
}

/// Assert one answer admitted the body rather than refusing its resource types.
fn assert_admitted(case: &str, status: u16, body: &str) {
    let message = xml_text(body, "Message").unwrap_or_default();
    assert!(
        !message.starts_with(UNRECOGNIZED_PREFIX),
        "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got \
         {message:?}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 for a body declaring a published type, got {status} \
         with body {body}"
    );
}

/// Every operation that submits a template for deployment admits a body declaring the type, and
/// so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_plan_type() {
    for row in rows() {
        let router = router();
        let (status, body) = create_stack(&router, row.stack_name, &row.template, &[]).await;
        assert_admitted(row.case, status, &body);
        let stack_id = xml_text(&body, "StackId").unwrap_or_default();
        assert!(
            stack_id.contains(":stack/"),
            "case {:?}: expected CreateStack to answer a stack id, got {body}",
            row.case
        );

        let (status, body) = call(
            &router,
            "ValidateTemplate",
            &[member("TemplateBody", &row.template)],
        )
        .await;
        assert_admitted(row.case, status, &body);

        let (status, body) = call(
            &router,
            "CreateChangeSet",
            &[
                member("StackName", &format!("{}-change-set", row.stack_name)),
                member("ChangeSetName", "a-change-set"),
                member("ChangeSetType", "CREATE"),
                member("TemplateBody", &row.template),
            ],
        )
        .await;
        assert_admitted(row.case, status, &body);
    }
}

/// The catalogue entries the rule rests on: the type is published, recognised and implemented, a
/// near-miss spelling of it still is not, and it reports the identity and the return values its
/// own schema publishes.
#[test]
fn the_catalogue_publishes_the_plan_type_and_what_it_returns() {
    assert!(
        AWS_RESOURCE_TYPES.contains(&ARC_REGION_SWITCH_PLAN),
        "expected {ARC_REGION_SWITCH_PLAN:?} in the published catalogue, it is absent"
    );
    assert!(
        is_published(ARC_REGION_SWITCH_PLAN) && is_recognized(ARC_REGION_SWITCH_PLAN),
        "expected {ARC_REGION_SWITCH_PLAN:?} to be a type a template may declare, it is not"
    );
    assert!(
        IMPLEMENTED_RESOURCE_TYPES.contains(&ARC_REGION_SWITCH_PLAN),
        "expected {ARC_REGION_SWITCH_PLAN:?} to be a type this emulator publishes return values \
         for, it is absent"
    );

    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::ARCRegionSwitch::Plans",
        "AWS::ARCRegionSwitch::RegionSwitchPlan",
        "AWS::ArcRegionSwitch::Plan",
        "AWS::ARCRegionSwitch::PlanExecution",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }

    // The plan is identified by the ARN that service minted — the handle every later call on one
    // takes — and publishes that ARN beside the two other read-only members of its record.
    assert_eq!(
        published_attribute_names(ARC_REGION_SWITCH_PLAN),
        &["Arn", "Owner", "Version"],
        "expected the ARN, the owner and the version to be what a plan publishes, got {:?}",
        published_attribute_names(ARC_REGION_SWITCH_PLAN)
    );
    assert_eq!(
        primary_identifier::properties(ARC_REGION_SWITCH_PLAN),
        vec!["Arn".to_string()],
        "expected the minted ARN to be the plan's identity, got {:?}",
        primary_identifier::properties(ARC_REGION_SWITCH_PLAN)
    );
    // The plan's own `Name` is still what the resource is CREATED under, which is the property the
    // naming rules read a declared name from.
    assert_eq!(
        name_property_candidates(ARC_REGION_SWITCH_PLAN)
            .first()
            .map(String::as_str),
        Some("PlanName"),
        "expected the conventional name candidates for the type, got {:?}",
        name_property_candidates(ARC_REGION_SWITCH_PLAN)
    );
    assert!(
        name_property_candidates(ARC_REGION_SWITCH_PLAN).contains(&"Name".to_string()),
        "expected the declared Name to be one of the candidates, got {:?}",
        name_property_candidates(ARC_REGION_SWITCH_PLAN)
    );

    // The three read-only members are values the owning service decides, so a declaration
    // carrying one is deployed as though it had not.
    assert_eq!(
        read_only_properties(ARC_REGION_SWITCH_PLAN),
        published_attribute_names(ARC_REGION_SWITCH_PLAN),
        "expected the plan's read-only properties to be the three it publishes, got {:?}",
        read_only_properties(ARC_REGION_SWITCH_PLAN)
    );

    // And the switch a plan DESCRIBES cannot be rewritten on a plan that exists: those three are
    // the type's create-only properties beside its name.
    assert_eq!(
        replacement_properties(ARC_REGION_SWITCH_PLAN),
        &["PrimaryRegion", "RecoveryApproach", "Regions"],
        "expected the switch's own properties to be create-only, got {:?}",
        replacement_properties(ARC_REGION_SWITCH_PLAN)
    );
}
