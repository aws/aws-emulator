// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the ML compute instance type a production variant may name.
//!
//! The rule under test: SageMaker hosts an endpoint on no instance type of the BURSTABLE
//! generation — every endpoint it stands up is one that supports inference components, and
//! that hosting cannot be sized from a burstable instance — so `CreateEndpointConfig`
//! refuses a variant naming one with HTTP 400 `ValidationException`, whatever else the
//! variant is configured with, and stores the configuration NOWHERE: the name it asked for
//! stays free, and no reader replays it.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, reusing
//! the harness in [`crate::inference_deployment_lifecycle`], so what these tests exercise
//! is what a real SDK client gets.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{
    error_code, message, primary_container, str_field, Emulator, ACCOUNT,
};

/// The model every configuration below hosts.
const MODEL: &str = "component-model";

/// Instance types the burstable generation offers for hosting, derived from the modelled
/// enum rather than written out: every `ProductionVariantInstanceType` member whose family
/// — the middle segment of `ml.<family>.<size>` — is a `t<generation>` one
/// (`smithy_query(query="shape",shape="ProductionVariantInstanceType")`, read through the
/// generated constant). A type outside the enum never reaches a handler — the boundary
/// validator refuses it — so these are the whole class the rule refuses.
fn burstable_instance_types() -> Vec<&'static str> {
    service_com_amazonaws_sagemaker_sagemaker::ops::types::PRODUCTION_VARIANT_INSTANCE_TYPE_VALUES
        .iter()
        .copied()
        .filter(|instance_type| {
            let family = instance_type.split('.').nth(1).unwrap_or_default();
            family
                .strip_prefix('t')
                .is_some_and(|generation| generation.chars().all(|digit| digit.is_ascii_digit()))
        })
        .collect()
}

/// Instance types SageMaker hosts an endpoint on: dedicated-compute and accelerated
/// families the same enum declares. `ml.c5.large` is the one the recorded corrected request
/// used; the others are entries the issue never cited, spanning a general-purpose, a
/// newer-generation compute and an accelerated family.
const HOSTED_INSTANCE_TYPES: [&str; 4] = [
    "ml.c5.large",
    "ml.m5.large",
    "ml.c6i.xlarge",
    "ml.g5.xlarge",
];

/// The FORMS a variant takes beyond its instance type: a plain model-hosted one, and the
/// ones carrying the members an endpoint hosting inference components is configured with —
/// the managed instance scaling the placement grows and shrinks the fleet by, and the
/// routing that spreads invocations across the copies on it. The rule is a property of the
/// instance type, so each form is one row of it.
fn variant_forms() -> Vec<(&'static str, Value)> {
    vec![
        ("a plain model-hosted variant", json!({})),
        (
            "managed instance scaling",
            json!({
                "ManagedInstanceScaling": {
                    "Status": "ENABLED",
                    "MinInstanceCount": 1,
                    "MaxInstanceCount": 4,
                },
            }),
        ),
        (
            "routing configuration",
            json!({ "RoutingConfig": { "RoutingStrategy": "LEAST_OUTSTANDING_REQUESTS" } }),
        ),
        (
            "managed instance scaling and routing configuration",
            json!({
                "ManagedInstanceScaling": { "Status": "ENABLED", "MaxInstanceCount": 2 },
                "RoutingConfig": { "RoutingStrategy": "RANDOM" },
            }),
        ),
    ]
}

/// A one-variant configuration body: the variant names `instance_type` and carries the
/// members of `form`.
fn config_body(name: &str, instance_type: &str, form: &Value) -> Value {
    let mut variant = json!({
        "VariantName": "AllTraffic",
        "ModelName": MODEL,
        "InitialInstanceCount": 1,
        "InstanceType": instance_type,
    });
    for (member, value) in form.as_object().into_iter().flatten() {
        variant[member] = value.clone();
    }
    json!({ "EndpointConfigName": name, "ProductionVariants": [variant] })
}

/// The sentence SageMaker refuses the type with: the type as the caller sent it, then the
/// fixed text naming the hosting that cannot run it and the specification to drop.
fn refusal(instance_type: &str) -> String {
    format!(
        "The instance type {instance_type} is not supported for an inference component \
         supported endpoint. Please disable the instance type specification."
    )
}

/// How the service states a configuration the account does not hold.
fn not_found(name: &str) -> String {
    format!("Could not find endpoint configuration \"{name}\".")
}

async fn given_model(emulator: &Emulator) {
    emulator
        .ok(
            "CreateModel",
            &json!({ "ModelName": MODEL, "PrimaryContainer": primary_container("demo:1") }),
        )
        .await;
}

/// RULE: a variant naming a burstable instance type is refused with the service's sentence,
/// and NOTHING is stored — the configuration cannot be read back, the name is still free for
/// a corrected request, and what that request created is what a later reader reports.
#[tokio::test]
async fn a_variant_naming_a_burstable_instance_type_stores_nothing() {
    let burstable = burstable_instance_types();
    assert!(
        !burstable.is_empty(),
        "case \"the modelled enum offers a burstable family\": expected at least one \
         burstable member, got none"
    );

    for refused_type in burstable {
        for (form, members) in variant_forms() {
            let case = format!("instance_type={refused_type} form={form:?}");
            let emulator = Emulator::new();
            given_model(&emulator).await;

            // The name the caller chose, asked for twice: once wrongly, once corrected.
            let name = "component-config";
            let (status, refused) = emulator
                .call(
                    "CreateEndpointConfig",
                    &config_body(name, refused_type, &members),
                )
                .await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "ValidationException"),
                "case {case}: expected 400 ValidationException, got {status} with {refused:?}"
            );
            assert_eq!(
                message(&refused),
                refusal(refused_type),
                "case {case}: expected the service's sentence, got {:?}",
                message(&refused)
            );
            assert_eq!(
                refused.get("EndpointConfigArn"),
                None,
                "case {case}: a refused create mints no ARN, got {refused:?}"
            );

            // Nothing was stored: the reader reports the configuration does not exist.
            let (status, missing) = emulator
                .call(
                    "DescribeEndpointConfig",
                    &json!({ "EndpointConfigName": name }),
                )
                .await;
            assert_eq!(
                (status, error_code(&missing).as_str()),
                (400, "ValidationException"),
                "case {case}: expected the describe refused, got {status} with {missing:?}"
            );
            assert_eq!(
                message(&missing),
                not_found(name),
                "case {case}: expected the not-found sentence, got {:?}",
                message(&missing)
            );

            // The name is still free: the corrected request, under the SAME name, is
            // accepted, and the reader reports what it created.
            let accepted_type = HOSTED_INSTANCE_TYPES[0];
            let created = emulator
                .ok(
                    "CreateEndpointConfig",
                    &config_body(name, accepted_type, &members),
                )
                .await;
            assert_eq!(
                str_field(&created, "EndpointConfigArn"),
                format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:endpoint-config/{name}"),
                "case {case}: expected the corrected create to mint the ARN, got {created:?}"
            );

            let described = emulator
                .ok(
                    "DescribeEndpointConfig",
                    &json!({ "EndpointConfigName": name }),
                )
                .await;
            let reported = described["ProductionVariants"][0]["InstanceType"].as_str();
            assert_eq!(
                reported,
                Some(accepted_type),
                "case {case}: expected the accepted variant's instance type, got {reported:?}"
            );
        }
    }
}

/// RULE: the refusal is a property of the instance FAMILY and of nothing else — a type
/// SageMaker hosts an endpoint on is stored and read back in every variant form, including
/// the ones a burstable type is refused in.
#[tokio::test]
async fn an_instance_type_the_hosting_supports_is_stored_and_read_back() {
    let mut rows: Vec<(String, &str, Value)> = Vec::new();
    for hosted in HOSTED_INSTANCE_TYPES {
        for (form, members) in variant_forms() {
            rows.push((format!("{hosted} with {form}"), hosted, members));
        }
    }

    for (index, (case, instance_type, members)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        given_model(&emulator).await;
        let name = format!("cfg{index}");

        let created = emulator
            .ok(
                "CreateEndpointConfig",
                &config_body(&name, instance_type, &members),
            )
            .await;
        assert_eq!(
            str_field(&created, "EndpointConfigArn"),
            format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:endpoint-config/{name}"),
            "case {case:?}: expected the create to mint the ARN, got {created:?}"
        );

        let described = emulator
            .ok(
                "DescribeEndpointConfig",
                &json!({ "EndpointConfigName": name }),
            )
            .await;
        let reported = described["ProductionVariants"][0]["InstanceType"].as_str();
        assert_eq!(
            reported,
            Some(instance_type),
            "case {case:?}: expected the stored instance type, got {reported:?}"
        );
    }
}

/// RULE: the rule holds for EVERY variant list a configuration carries — a shadow variant
/// naming a burstable instance type is refused with the same sentence, and the
/// configuration is stored nowhere.
#[tokio::test]
async fn a_shadow_variant_carries_the_same_rule() {
    for refused_type in burstable_instance_types() {
        for (form, members) in variant_forms() {
            let case = format!("shadow instance_type={refused_type} form={form:?}");
            let emulator = Emulator::new();
            given_model(&emulator).await;

            let name = "shadow-config";
            // The production variant names a type the hosting supports, so the only reason
            // to refuse is the SHADOW variant. A configuration using shadow variants names
            // one of each ("you can only specify one variant for ProductionVariants and one
            // variant for ShadowProductionVariants").
            let mut body = config_body(name, HOSTED_INSTANCE_TYPES[1], &members);
            body["ShadowProductionVariants"] =
                config_body(name, refused_type, &members)["ProductionVariants"].clone();
            body["ShadowProductionVariants"][0]["VariantName"] = json!("Shadow");

            let (status, refused) = emulator.call("CreateEndpointConfig", &body).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "ValidationException"),
                "case {case}: expected 400 ValidationException, got {status} with {refused:?}"
            );
            assert_eq!(
                message(&refused),
                refusal(refused_type),
                "case {case}: expected the service's sentence, got {:?}",
                message(&refused)
            );

            let (status, missing) = emulator
                .call(
                    "DescribeEndpointConfig",
                    &json!({ "EndpointConfigName": name }),
                )
                .await;
            assert_eq!(
                (status, error_code(&missing).as_str()),
                (400, "ValidationException"),
                "case {case}: expected the describe refused, got {status} with {missing:?}"
            );
            assert_eq!(
                message(&missing),
                not_found(name),
                "case {case}: expected the not-found sentence, got {:?}",
                message(&missing)
            );
        }
    }
}
