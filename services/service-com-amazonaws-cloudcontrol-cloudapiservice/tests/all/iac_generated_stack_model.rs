// SPDX-License-Identifier: CC0-1.0

//! The template CloudFormation's IaC GENERATOR produces for a stack this API created, end to
//! end over the wire.
//!
//! RULE: `CreateGeneratedTemplate` "creates a template from existing resources", so the
//! resource it models is declared with the configuration that resource IS IN — the same model
//! this API's own read reports for it — rather than with the identifier alone. For a stack that
//! is its `StackName` above all: the name is where a stack's identity lives, so a generated
//! stack resource without it names no stack and cannot be deployed. Each property is declared
//! in the JSON type the type's schema declares for it, which for `TemplateBody` is an OBJECT:
//! the nested template itself, so the generated template deploys as it stands.
//!
//! Why a client cares: importing an existing estate means generating a template and deploying
//! it. A generated resource that states only what identifies it mints a differently-named stack
//! (or is refused), and disagrees with the read model it is documented to be derived from.
//!
//! The suite drives the two APIs the rule spans: the stack is created through Cloud Control API
//! and the template generated and read through CloudFormation's own, so what is asserted is what
//! a client doing exactly that sees.

use serde_json::{json, Value};

use crate::emulator::{element, Emulator};

/// The stack these cases create, and the generated template they generate from it.
const STACK_NAME: &str = "cc-iac-generated";
const GENERATED: &str = "cc-iac-generated-template";

/// The template the stack is created from: one resource of a type no owning service has to be
/// mounted for, so the case is about the generation rather than about what the stack deploys.
const INNER: &str = r#"{"AWSTemplateFormatVersion": "2010-09-09", "Resources": {"Wait": {"Type": "AWS::CloudFormation::WaitConditionHandle"}}}"#;

/// That template as the DOCUMENT it spells, which is what this type's schema declares
/// `TemplateBody` as — "structure containing the template body" — and so what both the
/// generated template and this API's own read carry it as.
fn inner_document() -> Value {
    serde_json::from_str(INNER).expect("the template the case deploys is a JSON document")
}

/// The tags the stack is created with, as the type's schema carries them.
fn tags() -> Value {
    json!([{ "Key": "owner", "Value": "platform" }, { "Key": "stage", "Value": "test" }])
}

/// Generate a template over the stack `stack_id` and answer the resource the generation
/// modelled, with its `Properties` parsed back.
async fn modelled_stack_resource(emulator: &Emulator, stack_id: &str) -> Value {
    emulator
        .cfn_ok(
            "CreateGeneratedTemplate",
            &[
                ("GeneratedTemplateName", GENERATED),
                ("Resources.member.1.ResourceType", "AWS::CloudFormation::Stack"),
                ("Resources.member.1.ResourceIdentifier.entry.1.key", "StackId"),
                ("Resources.member.1.ResourceIdentifier.entry.1.value", stack_id),
            ],
        )
        .await;
    // Wait for the CONDITION — the generation has concluded — never for a span.
    let started = ::std::time::Instant::now();
    let body = loop {
        let described = emulator
            .cfn_ok(
                "DescribeGeneratedTemplate",
                &[("GeneratedTemplateName", GENERATED)],
            )
            .await;
        if element(&described, "Status") == "COMPLETE" {
            break emulator
                .cfn_ok(
                    "GetGeneratedTemplate",
                    &[("GeneratedTemplateName", GENERATED), ("Format", "JSON")],
                )
                .await;
        }
        assert!(
            started.elapsed() < ::std::time::Duration::from_secs(60),
            "the generation has not concluded: {described}"
        );
        tokio::time::sleep(::std::time::Duration::from_millis(50)).await;
    };
    let document: Value = serde_json::from_str(&element(&body, "TemplateBody"))
        .unwrap_or_else(|error| panic!("the generated template must be JSON: {error} in {body}"));
    document
        .get("Resources")
        .and_then(Value::as_object)
        .and_then(|resources| resources.values().next().cloned())
        .unwrap_or_else(|| panic!("the generated template must declare the stack: {document}"))
}

#[tokio::test]
async fn the_generated_template_declares_the_stack_as_this_api_reports_it() {
    let emulator = Emulator::with_cloudformation();
    let desired = json!({
        "StackName": STACK_NAME,
        "TemplateBody": INNER,
        "Tags": tags(),
    });
    let stack_id = emulator
        .provision("AWS::CloudFormation::Stack", &desired)
        .await;

    let resource = modelled_stack_resource(&emulator, &stack_id).await;
    assert_eq!(
        resource.get("Type").and_then(Value::as_str),
        Some("AWS::CloudFormation::Stack"),
        "expected the generation to model the stack, got {resource}"
    );
    let properties = resource
        .get("Properties")
        .cloned()
        .unwrap_or_else(|| panic!("expected the modelled resource to declare properties: {resource}"));

    // The stack as the generation read it: the name it answers to, the document it was deployed
    // from, and the tags it carries — each the value the stack really holds.
    assert_eq!(
        properties.get("StackName").and_then(Value::as_str),
        Some(STACK_NAME),
        "expected the generated resource to name the stack, got {properties}"
    );
    assert_eq!(
        properties.get("TemplateBody"),
        Some(&inner_document()),
        "expected the generated resource to carry the stack's own template, got {properties}"
    );
    assert_eq!(
        properties.get("Tags"),
        Some(&tags()),
        "expected the generated resource to carry the stack's tags, got {properties}"
    );

    // ...and every property it states agrees with the model this API's own read reports for the
    // same stack, which is what the generated template is derived from.
    let model = emulator
        .properties("AWS::CloudFormation::Stack", &stack_id)
        .await;
    for property in [
        "StackName",
        "TemplateBody",
        "Tags",
        "DisableRollback",
        "EnableTerminationProtection",
    ] {
        assert_eq!(
            properties.get(property),
            model.get(property),
            "expected the generated {property} to agree with the read model, got {properties} \
             against {model}"
        );
    }
}
