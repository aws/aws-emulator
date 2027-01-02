// SPDX-License-Identifier: CC0-1.0

//! An action a resource type's provider publishes NO HANDLER for.
//!
//! The rule every case here holds the service to: **Cloud Control API acts on a resource
//! only through the handlers the resource type's provider publishes, so every action is
//! gated on the ONE handler it would call — `create`, `read`, `update`, `delete` or `list` —
//! and an action whose handler the type does not declare is refused with the modelled
//! `UnsupportedActionException`, naming the type the request carried and the action the
//! operation performs, before the identifier or the desired state the request names is
//! resolved and before any handler runs; every action whose handler the type DOES declare is
//! served as before.**
//!
//! The handler block of each type is `service_common::cfn_provisioning`'s record, the one
//! catalogue the registry reports a type's `handlers` from, so this suite cannot target a
//! type the registry publishes differently.
//!
//! The first table is one row per `(type, operation)` pair over the types whose provider
//! declares NO handler at all — the provisioning class the CloudFormation registry reports as
//! `NON_PROVISIONABLE`, "the resource type doesn't include create, read, and delete handlers,
//! and therefore can't actually be provisioned" — so every one of the five actions is
//! refused. The rows differ in the desired state and the identifier they carry too, because
//! the refusal is reached before either is resolved. The second table is the heart of the
//! rule: types that declare SOME handlers, each asked for one action it declares and one it
//! does not. The third is the positive control — including a type from the SAME namespace as
//! the refused ones, so what is asserted is a rule about the TYPE rather than about its
//! namespace.
//!
//! The STATUS is 400 rather than the `@httpError 405` the model annotates the shape with:
//! the recorded wire responses of this service carry 400 for it, and the wire is the truth
//! about the wire (`crate::scaffolded`'s `wire_status`).

use serde_json::{json, Value};

use super::emulator::{code, descriptions, message, progress, text, Emulator};

/// A patch that changes nothing: a case about the type never reaches the patch.
pub(crate) fn inert_patch() -> Value {
    json!([{ "op": "add", "path": "/Tags", "value": [] }])
}

/// The desired states the refused creates carry, cycled over the rows: an empty resource
/// model, one naming a property the type would hold, and one carrying several — none of
/// which is read, because the type is resolved first.
fn desired_states() -> Vec<Value> {
    vec![
        json!({}),
        json!({ "Name": "whatever" }),
        json!({ "Tags": [], "Timeout": 300 }),
    ]
}

/// The identifiers the refused reads, updates and deletes carry, cycled the same way: a
/// plain name, a name with the punctuation an identifier may carry, and a long-ish one.
fn identifiers() -> Vec<&'static str> {
    vec![
        "does-not-matter",
        "stack/whatever/0123456789abcdef",
        "WhateverTheCallerHappenedToName",
    ]
}

/// The status this service answers an unsupported action with: the recorded wire status,
/// which is not the `@httpError 405` the model annotates the shape with.
const UNSUPPORTED_ACTION_STATUS: u16 = 400;

/// Check that `body` is the refusal of `action` against `type_name`, answered with the status
/// this service answers one with.
pub(crate) fn assert_unsupported(
    status: u16,
    body: &Value,
    type_name: &str,
    action: &str,
    case: &str,
) {
    assert_eq!(
        status, UNSUPPORTED_ACTION_STATUS,
        "case {case:?}: expected HTTP {UNSUPPORTED_ACTION_STATUS}, got {status} with body \
         {body:?}"
    );
    assert!(
        code(body).contains("UnsupportedActionException"),
        "case {case:?}: expected UnsupportedActionException, got {:?}",
        code(body)
    );
    assert_eq!(
        message(body),
        format!("Resource type {type_name} does not support {action} action"),
        "case {case:?}: unexpected wording"
    );
    assert!(
        progress(body).is_null(),
        "case {case:?}: a refused request mints no resource operation, got {body:?}"
    );
}

#[tokio::test]
async fn every_action_against_a_type_with_no_provider_is_unsupported() {
    let emulator = Emulator::new();
    let catalog = ::service_common::cfn_provisioning::NON_PROVISIONABLE_RESOURCE_TYPES;
    assert!(
        !catalog.is_empty(),
        "expected the registry to publish at least one resource type no provider stands \
         behind, got {catalog:?}"
    );
    let states = desired_states();
    let identifiers = identifiers();

    for (row, type_name) in catalog.iter().enumerate() {
        let desired = &states[row % states.len()];
        let identifier = identifiers[row % identifiers.len()];
        // Every operation that names a type, with the action Cloud Control API performs
        // for it.
        let answers = [
            (
                "CreateResource",
                "CREATE",
                emulator.create(type_name, desired, None).await,
            ),
            (
                "GetResource",
                "READ",
                emulator.get(type_name, identifier).await,
            ),
            (
                "ListResources",
                "LIST",
                emulator
                    .cc(
                        "ListResources",
                        Emulator::list_request(type_name, None, None, None),
                    )
                    .await,
            ),
            (
                "UpdateResource",
                "UPDATE",
                emulator
                    .update(type_name, identifier, &inert_patch(), None)
                    .await,
            ),
            (
                "DeleteResource",
                "DELETE",
                emulator.delete(type_name, identifier).await,
            ),
        ];
        for (operation, action, (status, body)) in answers {
            let case = format!("{type_name} ({operation})");
            assert_unsupported(status, &body, type_name, action, &case);
        }
    }
}

/// Which operation of this service performs `action`, called against `type_name`.
pub(crate) async fn answer_for(emulator: &Emulator, type_name: &str, action: &str) -> (u16, Value) {
    match action {
        "CREATE" => {
            emulator
                .create(type_name, &json!({ "Name": "whatever" }), None)
                .await
        }
        "READ" => emulator.get(type_name, "does-not-matter").await,
        "LIST" => {
            emulator
                .cc(
                    "ListResources",
                    Emulator::list_request(type_name, None, None, None),
                )
                .await
        }
        "UPDATE" => {
            emulator
                .update(type_name, "does-not-matter", &inert_patch(), None)
                .await
        }
        "DELETE" => emulator.delete(type_name, "does-not-matter").await,
        other => panic!("{other} is not an action this service performs"),
    }
}

#[tokio::test]
async fn an_action_whose_handler_the_type_does_not_declare_is_unsupported() {
    let emulator = Emulator::new();
    // One row per recorded type that declares SOME handlers, taken from the catalogue the
    // registry reports a type's `handlers` from — so the rows differ along the type, its
    // namespace, and WHICH handler is the missing one (no `list`, no `update`, or neither).
    // Every action the row's type does not declare must be refused, and every action it does
    // declare must NOT be: the gate is about the one handler the action calls.
    let recorded: Vec<(&str, &'static [&'static str])> = [
        "AWS::ACMPCA::Certificate",
        "AWS::ACMPCA::CertificateAuthority",
        "AWS::ACMPCA::CertificateAuthorityActivation",
        "AWS::ACMPCA::Permission",
        "AWS::AppConfig::Deployment",
        "AWS::AppConfig::HostedConfigurationVersion",
        "AWS::AppRunner::VpcConnector",
        "AWS::AppStream::AppBlock",
        "AWS::Bedrock::Guardrail",
        "AWS::Bedrock::GuardrailVersion",
        "AWS::LakeFormation::PrincipalPermissions",
        "AWS::LakeFormation::TagAssociation",
        "AWS::Scheduler::ScheduleGroup",
    ]
    .into_iter()
    .map(|type_name| {
        let handlers = ::service_common::cfn_provisioning::declared_handlers(type_name)
            .unwrap_or_else(|| panic!("{type_name} must have a recorded handler block"));
        (type_name, handlers)
    })
    .collect();

    // The action each handler name is the handler of, which is what the refusal names.
    let actions: &[(&str, &str)] = &[
        ("create", "CREATE"),
        ("read", "READ"),
        ("update", "UPDATE"),
        ("delete", "DELETE"),
        ("list", "LIST"),
    ];

    for (type_name, handlers) in recorded {
        assert!(
            !handlers.is_empty(),
            "case {type_name:?}: this table is about types that declare SOME handlers"
        );
        for (handler, action) in actions {
            let case = format!("{type_name} ({action})");
            let (status, body) = answer_for(&emulator, type_name, action).await;
            if handlers.contains(handler) {
                assert!(
                    !code(&body).contains("UnsupportedActionException"),
                    "case {case:?}: the type declares the {handler} handler, so the action \
                     must not be refused as unsupported, got {body:?}"
                );
            } else {
                assert_unsupported(status, &body, type_name, action, &case);
            }
        }
    }
}

#[tokio::test]
async fn a_type_a_provider_stands_behind_is_served() {
    let emulator = Emulator::new();
    // The rows differ along the owning service — including `AWS::CloudFormation::Macro`,
    // whose namespace is the one every refused row above lives in — and along where the
    // primary identifier comes from: a desired state that carries it, and a type whose
    // OWNING service assigns it (`AWS::SNS::Topic`'s `TopicArn`, which its schema declares
    // read-only). Each row names the model a read must report: for a type whose resources
    // live in the OWNING service's store (`AWS::Logs::LogGroup` is a CloudWatch Logs log
    // group) that is the model that service holds, read-only properties included.
    //
    // `AWS::CloudFormation::Stack` is NOT a row here: its resources are stacks
    // CloudFormation provisions through its own API, so it is served only where that
    // service is reachable — which is `cloudformation_stack_provisioning`.
    let topic_arn =
        engine::emulator_arn("sns", super::emulator::SIGNING_REGION, "provisionable-topic");
    let rows = [
        (
            "AWS::SNS::Topic",
            json!({ "TopicName": "provisionable-topic" }),
            topic_arn.clone(),
            json!({ "TopicArn": topic_arn, "TopicName": "provisionable-topic" }),
        ),
        (
            "AWS::CloudFormation::Macro",
            json!({ "Name": "provisionable-macro", "FunctionName": "transform" }),
            "provisionable-macro".to_string(),
            json!({ "Name": "provisionable-macro", "FunctionName": "transform" }),
        ),
        (
            "AWS::Logs::LogGroup",
            json!({ "LogGroupName": "/provisionable/group" }),
            "/provisionable/group".to_string(),
            json!({
                "LogGroupName": "/provisionable/group",
                "LogGroupClass": "STANDARD",
                "Arn": engine::emulator_arn(
                    "logs",
                    super::emulator::SIGNING_REGION,
                    "log-group:/provisionable/group:*",
                ),
                "LogGroupArn": engine::emulator_arn(
                    "logs",
                    super::emulator::SIGNING_REGION,
                    "log-group:/provisionable/group",
                ),
                "DataProtectionPolicy": {},
                "FieldIndexPolicies": [],
                "DeletionProtectionEnabled": false,
                "BearerTokenAuthenticationEnabled": false,
            }),
        ),
    ];

    for (type_name, desired, expected_identifier, expected) in rows {
        let identifier = emulator.provision(type_name, &desired).await;
        assert_eq!(
            identifier, expected_identifier,
            "case {type_name:?}: expected the identifier {expected_identifier:?}, got \
             {identifier:?}"
        );
        let stored = emulator.properties(type_name, &identifier).await;
        assert_eq!(
            stored, expected,
            "case {type_name:?}: expected the created resource to read back as \
             {expected:?}, got {stored:?}"
        );
        let listed = emulator.list(type_name, None, None).await;
        let identifiers: Vec<String> = descriptions(&listed)
            .iter()
            .map(|description| text(description, "Identifier"))
            .collect();
        assert_eq!(
            identifiers,
            vec![identifier.clone()],
            "case {type_name:?}: expected the inventory of the type to be the one resource \
             created, got {identifiers:?}"
        );
    }
}
