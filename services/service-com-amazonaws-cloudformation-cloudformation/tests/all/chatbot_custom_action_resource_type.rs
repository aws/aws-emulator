// SPDX-License-Identifier: CC0-1.0

//! `AWS::Chatbot::CustomAction` is a resource type a template may DECLARE: every operation that
//! submits a template admits a body declaring one, and the catalogue entries behind that say
//! what a resource of the type is identified by and reports.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the
//! catalogue a submitted template is held to, so a body declaring it is admitted and the type
//! reports the identity and the return values its own "Return values" section publishes** —
//! the half of the rule this crate owns on its own. It is the mirror of
//! `unrecognized_resource_types.rs`, which pins the other direction: a type CloudFormation does
//! NOT know is refused `Template format error: Unrecognized resource types: [<types>]`, and
//! that refusal must never be the answer for a type AWS publishes — nor for a declaration of a
//! published type whose PROPERTY value is outside its published form, which is a different
//! refusal at a different stage.
//!
//! What the stack then DOES with the declaration — the call to AWS Chatbot's own
//! `CreateCustomAction`, the action it holds, the ARN every reader of the stack publishes, the
//! action's removal with the stack and the rollback a bad `ActionName` settles on — needs that
//! service mounted beside this one, so it lives in the router's own cross-service suite
//! (`core/router/tests/all/cloudformation_chatbot_custom_action_provisioning.rs`). This suite
//! asserts admission alone, which is what a client sees before any resource is attempted.
//!
//! The rows differ along what the rule generalises over: the declared properties (the name and
//! the command alone, those plus the chat-channel alias and the notification attachments, those
//! plus the type's own `Tags`), the template spelling (JSON and YAML), how many actions one
//! body declares, whether the declaration stands beside a resource of another type, and whether
//! the declared name is one the published form admits — the last because a value outside that
//! form is refused by the pre-deployment validation, never by the type catalogue.

use service_com_amazonaws_cloudformation_cloudformation::state::primary_identifier;
use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, name_property_candidates, published_attribute_names,
    CHATBOT_CUSTOM_ACTION,
};

use crate::stack_lifecycle::{call, create_stack, member, router, xml_text};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// One row: a template body declaring the type, and the name of the stack it is submitted
/// under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The reported case: the name and the command, with both return values read back
        // through `Outputs`.
        Row {
            case: "the name and the command, with every return value read back",
            stack_name: "chatbot-action-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{"Action": {{"Type": "{CHATBOT_CUSTOM_ACTION}",
                       "Properties": {{"ActionName": "my-action",
                         "Definition": {{"CommandText": "echo hi"}}}}}}}},
                     "Outputs": {{"ActionRef": {{"Value": {{"Ref": "Action"}}}},
                       "ActionArn": {{"Value": {{"Fn::GetAtt": ["Action", "CustomActionArn"]}}}}}}}}"#
            ),
        },
        // The same type carrying every OPTIONAL property it publishes beside those two: the
        // alias it is invoked by in a chat channel and the notification attachments that decide
        // when its button is shown.
        Row {
            case: "a declaration carrying the alias and the notification attachments",
            stack_name: "chatbot-action-attached",
            template: format!(
                r#"{{"Resources": {{"Action": {{"Type": "{CHATBOT_CUSTOM_ACTION}",
                     "Properties": {{"ActionName": "Restart_web-01",
                       "AliasName": "restart-web",
                       "Definition": {{"CommandText": "restart $instance"}},
                       "Attachments": [{{"ButtonText": "Restart",
                         "NotificationType": "CloudWatchAlarm",
                         "Criteria": [{{"Operator": "EQUALS", "VariableName": "state",
                           "Value": "ALARM"}}],
                         "Variables": {{"instance": "web-01"}}}}]}}}}}}}}"#
            ),
        },
        // The YAML spelling, with the type's own `Tags` and a short-form intrinsic.
        Row {
            case: "the YAML spelling, with the type's own Tags",
            stack_name: "chatbot-action-yaml",
            template: format!(
                "\
Resources:
  Action:
    Type: {CHATBOT_CUSTOM_ACTION}
    Properties:
      ActionName: runbook_2026
      Definition:
        CommandText: run $runbook
      Tags:
        - Key: team
          Value: sre
Outputs:
  ActionArn:
    Value: !GetAtt Action.CustomActionArn
"
            ),
        },
        // Two actions in one body, beside a resource of another type: the catalogue admits
        // every type a body declares or none of them.
        Row {
            case: "two actions beside a resource of another type",
            stack_name: "chatbot-action-mixed",
            template: format!(
                r#"{{"Resources": {{
                     "First": {{"Type": "{CHATBOT_CUSTOM_ACTION}",
                       "Properties": {{"ActionName": "first-action",
                         "Definition": {{"CommandText": "echo one"}}}}}},
                     "Second": {{"Type": "{CHATBOT_CUSTOM_ACTION}",
                       "Properties": {{"ActionName": "second_action",
                         "Definition": {{"CommandText": "echo two"}}}}}},
                     "Topic": {{"Type": "AWS::SNS::Topic",
                       "Properties": {{"TopicName": "chatbot-action-topic"}}}}}}}}"#
            ),
        },
        // A declaration whose `ActionName` is OUTSIDE the published form: still a type the
        // catalogue carries, so the body is admitted here and the value is judged by the
        // pre-deployment validation instead — the two questions are decided at different
        // stages, and the type catalogue answers only the first.
        Row {
            case: "an action name outside its published form, which is not a type refusal",
            stack_name: "chatbot-action-bad-name",
            template: format!(
                r#"{{"Resources": {{"Action": {{"Type": "{CHATBOT_CUSTOM_ACTION}",
                     "Properties": {{"ActionName": "bad action name",
                       "Definition": {{"CommandText": "echo bad action name"}}}}}}}}}}"#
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

/// Every operation that submits a template for deployment admits a body declaring the type,
/// and so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_a_chatbot_custom_action() {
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

/// The catalogue entries the rule rests on: the type is published and recognised, a near-miss
/// spelling of it still is not, and the type reports the identity and the return value its own
/// "Return values" section publishes.
#[test]
fn the_catalogue_publishes_the_custom_action_type_and_what_it_returns() {
    assert!(
        AWS_RESOURCE_TYPES.contains(&CHATBOT_CUSTOM_ACTION),
        "expected {CHATBOT_CUSTOM_ACTION:?} in the published catalogue, it is absent"
    );
    assert!(
        is_published(CHATBOT_CUSTOM_ACTION) && is_recognized(CHATBOT_CUSTOM_ACTION),
        "expected {CHATBOT_CUSTOM_ACTION:?} to be a type a template may declare, it is not"
    );
    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::Chatbot::CustomActions",
        "AWS::Chatbot::Action",
        "AWS::Chatbot::CustomActionDefinition",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
    // AWS Chatbot mints NO identifier for a custom action: the action's name is "included in
    // the Amazon Resource Name (ARN)" it is stored under, so the whole identity is a function
    // of the declaration and the identifier in force is the one these naming rules computed.
    assert!(
        !identity_is_service_assigned(CHATBOT_CUSTOM_ACTION),
        "expected the type's identity to be computed from the declaration, it is reported as \
         one the owning service assigns"
    );
    // ...which the naming rules read out of the type's own `ActionName` property, since neither
    // `CustomActionName` nor a plain `Name` is a property this type publishes. The candidates
    // are ordered most specific first, so the type's own registered property is the one in
    // force.
    assert_eq!(
        name_property_candidates(CHATBOT_CUSTOM_ACTION).first(),
        Some(&"ActionName".to_string()),
        "expected the action's own name property to be the one in force, got {:?}",
        name_property_candidates(CHATBOT_CUSTOM_ACTION)
    );
    assert_eq!(
        published_attribute_names(CHATBOT_CUSTOM_ACTION),
        &["CustomActionArn"],
        "expected the ARN to be the one return value these naming rules compute, got {:?}",
        published_attribute_names(CHATBOT_CUSTOM_ACTION)
    );
    // And that ARN is what a client has to supply to name an existing action: it is the handle
    // every call of that service on one takes.
    assert_eq!(
        primary_identifier::properties(CHATBOT_CUSTOM_ACTION),
        vec!["CustomActionArn".to_string()],
        "expected the action's ARN to be the type's primary identifier, got {:?}",
        primary_identifier::properties(CHATBOT_CUSTOM_ACTION)
    );
}
