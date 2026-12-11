// SPDX-License-Identifier: CC0-1.0

//! WHICH model an invocation routes to on an endpoint that deploys its models as INFERENCE
//! COMPONENTS.
//!
//! RULE: `InferenceComponentName` "specifies the name of inference component to invoke" on an
//! endpoint that hosts one, and an inference component is what DEPLOYS a model to such an
//! endpoint — so an invocation carrying that header is served from the model that component's own
//! specification deploys (the model it names, or the artifact its own container names), and the
//! answer is attributed to the production variant the component is hosted on. The endpoint
//! configuration's production variants carry no `ModelName` on such an endpoint, so nothing but the
//! component decides which model answers. A component the endpoint does not host is refused with
//! the modelled `ValidationError` (HTTP 400), and one whose copies are not placed yet is answered
//! with the modelled `ModelNotReadyException` (HTTP 429), which is the retryable failure for a
//! hosting unit still being provisioned.
//!
//! What each row pins is the model the invocation ROUTED to, read off the condition the modelled
//! 424 `ModelError` names: the deployments here carry no model artifact, so the failure names the
//! model whose artifacts were missing — which is the component's own model and never the variant's.
//! The served answer of a component whose artifact this emulator's Amazon S3 really holds is
//! asserted in `core/router/tests/all/sagemaker_endpoint_serves_an_inference_component.rs`, the
//! suite that can mount Amazon S3 beside both planes.
//!
//! The rows differ along what the rule generalises over: how the component deploys its model (by
//! `ModelName`, or by its own `Container`), how many components the endpoint hosts, how many
//! variants it lists and whether the component names the one it is placed on, and — for the
//! refusals — why the name names no component of this endpoint.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_sagemakerruntime_amazonsagemakerruntime::state::InvocationOutcome;

use crate::endpoint_invocation::{content_type, Emulator};

/// The `X-Amzn-SageMaker-Inference-Component` header, which is how a request names the component
/// to invoke.
const COMPONENT_HEADER: &str = "x-amzn-sagemaker-inference-component";

/// How long a resource is polled for the status it has to reach before a case fails, and how
/// often. What the poll waits for is the CONDITION, re-read in a loop, so a loaded host does not
/// fail a case the clock would have served.
const SETTLE_BUDGET: Duration = Duration::from_secs(60);
const SETTLE_POLL: Duration = Duration::from_millis(25);

/// Poll `reader` until the resource it reads reports `member` `InService`.
///
/// The transition is one the CLOCK owes the resource, so what this waits for is that status being
/// reported, re-read in a loop until it is — never a fixed span of this host's time.
async fn settled(emulator: &Emulator, case: &str, reader: &str, body: &Value, member: &str) {
    let deadline = Instant::now() + SETTLE_BUDGET;
    loop {
        let read = emulator.control(reader, body).await;
        if read.get(member).and_then(Value::as_str) == Some("InService") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: {reader} never reported {member} InService; last read {read}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// How a container-deployed image is named: an ECR path in this account's registry. The emulator
/// pulls no image; the path is the reference the control plane records.
fn image() -> String {
    format!(
        "{}.dkr.ecr.us-east-1.amazonaws.com/component-serving:1",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// Deploy an endpoint whose configuration lists `variants` with NO model behind any of them — the
/// shape of an endpoint whose models are deployed as inference components — and answer once it
/// reports `InService`.
async fn component_endpoint(emulator: &Emulator, endpoint: &str, variants: &[&str]) {
    let config = format!("{endpoint}-config");
    let production: Vec<Value> = variants
        .iter()
        .map(|variant| {
            json!({
                "VariantName": variant,
                "InstanceType": "ml.m5.large",
                "InitialInstanceCount": 1,
            })
        })
        .collect();
    emulator
        .control(
            "CreateEndpointConfig",
            &json!({ "EndpointConfigName": config, "ProductionVariants": production }),
        )
        .await;
    emulator
        .control(
            "CreateEndpoint",
            &json!({ "EndpointName": endpoint, "EndpointConfigName": config }),
        )
        .await;
    settled(
        emulator,
        endpoint,
        "DescribeEndpoint",
        &json!({ "EndpointName": endpoint }),
        "EndpointStatus",
    )
    .await;
}

/// One `InferenceComponentSpecification` naming `model`, with the compute requirement whose
/// `MinMemoryRequiredInMb` member the shape makes required.
fn model_specification(model: &str) -> Value {
    json!({
        "ModelName": model,
        "InstanceType": "ml.m5.large",
        "ComputeResourceRequirements": { "MinMemoryRequiredInMb": 1024 },
    })
}

/// One `InferenceComponentSpecification` deploying a container of its OWN rather than a model this
/// account holds.
fn container_specification() -> Value {
    json!({
        "InstanceType": "ml.m5.large",
        "Container": { "Image": image() },
        "ComputeResourceRequirements": { "MinMemoryRequiredInMb": 1024 },
    })
}

/// Create the model `model`, carrying a container that names NO model data — so an invocation that
/// routes to it is answered with the condition naming it.
async fn given_model(emulator: &Emulator, model: &str) {
    emulator
        .control(
            "CreateModel",
            &json!({
                "ModelName": model,
                "PrimaryContainer": { "Image": image() },
            }),
        )
        .await;
}

/// Place the component `component` on `endpoint` with `specification`, on the variant `placed_on`
/// when the create names one, and answer once the component reports `InService`.
async fn placed_component(
    emulator: &Emulator,
    endpoint: &str,
    component: &str,
    specification: Value,
    placed_on: Option<&str>,
) {
    create_component(emulator, endpoint, component, specification, placed_on).await;
    settled(
        emulator,
        component,
        "DescribeInferenceComponent",
        &json!({ "InferenceComponentName": component }),
        "InferenceComponentStatus",
    )
    .await;
}

/// `CreateInferenceComponent`, answering as soon as the create has — so the component is still in
/// the transient status its copies are placed from.
async fn create_component(
    emulator: &Emulator,
    endpoint: &str,
    component: &str,
    specification: Value,
    placed_on: Option<&str>,
) {
    let mut create = json!({
        "InferenceComponentName": component,
        "EndpointName": endpoint,
        "Specification": specification,
        "RuntimeConfig": { "CopyCount": 1 },
    });
    if let Some(variant) = placed_on {
        create["VariantName"] = json!(variant);
    }
    emulator.control("CreateInferenceComponent", &create).await;
}

/// One row: the component the request names and the model the invocation must route to.
struct Row {
    case: &'static str,
    /// The component the request names, or `None` for a request that names none.
    component: Option<&'static str>,
    /// The model the condition that stopped the invocation must name: the component's own model,
    /// the component itself where it deploys a container of its own, and the endpoint where the
    /// request routed through no component at all.
    routed_to: &'static str,
}

/// RULE: the component the request names decides which model answers.
#[tokio::test]
async fn an_invocation_routes_to_the_model_the_named_component_deploys() {
    let emulator = Emulator::new();
    // Two variants, neither carrying a model: on an endpoint whose models are inference
    // components, the configuration names none.
    component_endpoint(&emulator, "components", &["blue", "green"]).await;
    // Three components of one endpoint, deploying three different things.
    given_model(&emulator, "left-model").await;
    given_model(&emulator, "right-model").await;
    placed_component(
        &emulator,
        "components",
        "left",
        model_specification("left-model"),
        Some("blue"),
    )
    .await;
    placed_component(
        &emulator,
        "components",
        "right",
        model_specification("right-model"),
        Some("green"),
    )
    .await;
    placed_component(
        &emulator,
        "components",
        "own-container",
        container_specification(),
        None,
    )
    .await;

    let rows = [
        Row {
            case: "the component naming the first model",
            component: Some("left"),
            routed_to: "left-model",
        },
        Row {
            case: "the component naming the second model, on another variant",
            component: Some("right"),
            routed_to: "right-model",
        },
        Row {
            case: "the component deploying a container of its own",
            component: Some("own-container"),
            // The component is what deployed that container, so it is the model the condition
            // names.
            routed_to: "own-container",
        },
        Row {
            case: "a request naming no component at all",
            component: None,
            // Nothing is deployed behind either variant, so the endpoint itself is what has no
            // model artifact — which is what makes the rows above the component's own routing.
            routed_to: "components",
        },
    ];

    for row in rows {
        let case = row.case;
        let mut headers = vec![content_type("application/json")];
        if let Some(component) = row.component {
            headers.push((COMPONENT_HEADER, component));
        }
        let call = emulator
            .invoke("components", &headers, br#"{"instances":[[1,2,3]]}"#)
            .await;
        assert_eq!(
            (call.status, call.error_code().as_str()),
            (424, "ModelError"),
            "case {case:?}: a deployment with no model artifact answers the modelled ModelError, \
             got {} with {}",
            call.status,
            String::from_utf8_lossy(&call.body)
        );
        assert_eq!(
            call.message(),
            format!(
                "Model {} carries no ModelDataUrl, so there are no model artifacts to compute an \
                 inference from.",
                row.routed_to
            ),
            "case {case:?}: the invocation must route to the model the named component deploys, \
             got {:?}",
            call.message()
        );
        assert_eq!(
            emulator.last_logged().map(|entry| entry.outcome),
            Some(InvocationOutcome::NoInferenceContainer),
            "case {case:?}: the call the data plane answered must be logged as one it served"
        );
    }
}

/// RULE: a name that names no inference component of the endpoint the request addressed is refused
/// with the modelled `ValidationError`, naming the component asked for and the ones the endpoint
/// hosts — and no other component's model answers for it.
#[tokio::test]
async fn an_invocation_naming_a_component_the_endpoint_does_not_host_is_refused() {
    let emulator = Emulator::new();
    component_endpoint(&emulator, "hosting", &["AllTraffic"]).await;
    given_model(&emulator, "hosted-model").await;
    placed_component(
        &emulator,
        "hosting",
        "hosted",
        model_specification("hosted-model"),
        None,
    )
    .await;
    // A second endpoint with a component of its own: a component of another endpoint is not one
    // this endpoint hosts.
    component_endpoint(&emulator, "elsewhere", &["AllTraffic"]).await;
    placed_component(
        &emulator,
        "elsewhere",
        "somewhere-else",
        container_specification(),
        None,
    )
    .await;

    // The rows differ along WHY the name names no component of this endpoint.
    let rows = [
        ("a name nobody created", "no-such-component"),
        ("a component of another endpoint", "somewhere-else"),
        ("the endpoint's own name", "hosting"),
        ("the deployed model's name", "hosted-model"),
        // The modelled maximum of the member (`len 0..63`, smithy_query operation=InvokeEndpoint).
        (
            "a name at the modelled maximum",
            "a234567890123456789012345678901234567890123456789012345678901b",
        ),
    ];
    for (case, named) in rows {
        let call = emulator
            .invoke(
                "hosting",
                &[content_type("application/json"), (COMPONENT_HEADER, named)],
                b"1,2,3",
            )
            .await;
        assert_eq!(
            (call.status, call.error_code().as_str()),
            (400, "ValidationError"),
            "case {case:?}: naming a component the endpoint does not host must be refused, got {} \
             with {}",
            call.status,
            String::from_utf8_lossy(&call.body)
        );
        assert_eq!(
            call.message(),
            format!(
                "Inference component {named} not found for endpoint hosting. The endpoint hosts: \
                 hosted."
            ),
            "case {case:?}: the refusal must name the component asked for and the ones the \
             endpoint hosts, got {:?}",
            call.message()
        );
        assert_eq!(
            emulator.last_logged().map(|entry| entry.outcome),
            Some(InvocationOutcome::InferenceComponentNotFound),
            "case {case:?}: the refusal must be logged as the unresolved component it was"
        );
    }

    // And an endpoint hosting NO component at all says so rather than naming a list of none.
    let call = emulator
        .invoke(
            "elsewhere",
            &[
                content_type("application/json"),
                (COMPONENT_HEADER, "hosted"),
            ],
            b"1,2,3",
        )
        .await;
    assert_eq!(
        (call.status, call.message()),
        (
            400,
            "Inference component hosted not found for endpoint elsewhere. The endpoint hosts: \
             somewhere-else."
                .to_string()
        ),
        "case \"a component of this endpoint named on another\": got {} with {:?}",
        call.status,
        call.message()
    );
}

/// RULE: a component whose copies are not placed yet has nothing loaded to hand the payload to, so
/// the invocation is answered with the modelled `ModelNotReadyException` (HTTP 429) — the failure
/// that says waiting and trying again helps — and once the placement the clock owed has happened
/// the same invocation reaches the component's own model.
#[tokio::test]
async fn an_invocation_of_a_component_whose_copies_are_not_placed_is_told_to_retry() {
    let emulator = Emulator::new();
    component_endpoint(&emulator, "placing", &["AllTraffic"]).await;
    given_model(&emulator, "placing-model").await;
    // Created and invoked without waiting: the copies are placed a span after the create, so the
    // component is still in its transient status here.
    create_component(
        &emulator,
        "placing",
        "placing-component",
        model_specification("placing-model"),
        None,
    )
    .await;

    let call = emulator
        .invoke(
            "placing",
            &[
                content_type("application/json"),
                (COMPONENT_HEADER, "placing-component"),
            ],
            b"1,2,3",
        )
        .await;
    assert_eq!(
        (call.status, call.error_code().as_str()),
        (429, "ModelNotReadyException"),
        "case \"still placing\": a component whose copies are not placed yet is not ready, got {} \
         with {}",
        call.status,
        String::from_utf8_lossy(&call.body)
    );
    assert!(
        call.message().contains("placing-component") && call.message().contains("Creating"),
        "case \"still placing\": the failure must name the component and the status it is in, got \
         {:?}",
        call.message()
    );
    assert_eq!(
        emulator.last_logged().map(|entry| entry.outcome),
        Some(InvocationOutcome::InferenceComponentNotReady),
        "case \"still placing\": the call must be logged as one answered for an unplaced component"
    );

    // Once the placement the clock owed has happened — waited for by re-reading the component
    // until it reports it, never by a span of this host's time — the same invocation reaches the
    // model the component deploys, which is how the row above is known to be the transient state
    // and not a refusal of the request.
    settled(
        &emulator,
        "placed",
        "DescribeInferenceComponent",
        &json!({ "InferenceComponentName": "placing-component" }),
        "InferenceComponentStatus",
    )
    .await;
    let served = emulator
        .invoke(
            "placing",
            &[
                content_type("application/json"),
                (COMPONENT_HEADER, "placing-component"),
            ],
            b"1,2,3",
        )
        .await;
    assert_eq!(
        (served.status, served.message()),
        (
            424,
            "Model placing-model carries no ModelDataUrl, so there are no model artifacts to \
             compute an inference from."
                .to_string()
        ),
        "case \"placed\": the invocation must reach the component's own model, got {} with {}",
        served.status,
        String::from_utf8_lossy(&served.body)
    );
}
