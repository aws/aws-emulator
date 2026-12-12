// SPDX-License-Identifier: CC0-1.0

//! An `UpdateStack` that restates a MUTABLE property of an `AWS::ApiGateway::Stage`, end to
//! end: the CloudFormation calls over its awsQuery wire, the stage over Amazon API Gateway's
//! own `restJson1` wire.
//!
//! RULE under test: **`AWS::ApiGateway::Stage` is an updatable resource type — every property
//! of it that `UpdateStage`'s patch surface can write is applied IN PLACE to the stage the
//! stack already holds, so the stage keeps the name it was created under (its physical id),
//! API Gateway itself reports the value the new template states, and the stack reaches
//! `UPDATE_COMPLETE` with no `UPDATE_FAILED` recorded for that resource.** Nothing about a
//! mutable-property change makes the stage unprovisionable: the stage is re-pointed, re-tagged
//! or re-configured by that call rather than replaced, and never left as it was.
//!
//! Why it matters: re-pointing the stage at a NEW deployment is what every redeploy of a REST
//! API does — a deployment is an immutable snapshot of the api's methods, so adding a method
//! declares another one and states it as the stage's `DeploymentId`. A stack that refuses any
//! in-place change of this type rolls the whole update back, and a client can then never
//! evolve a deployed REST API through CloudFormation.
//!
//! The rows differ along what the rule generalises over: the FORM of the property restated — a
//! scalar the patch call replaces (`Description`), a boolean the stage always reports
//! (`TracingEnabled`), a collection the caller keys, with one entry changed and one added
//! (`Variables`), a nested per-method structure (`MethodSettings`), a flag with the capacity it
//! requires (`CacheClusterEnabled` and `CacheClusterSize`) and an identity the OWNING service
//! assigned (the `DeploymentId` of the snapshot a redeployment took). Every revision restates
//! exactly one of them, and every expected value is computed from what the revision declares
//! and read back through API Gateway's own `GetStage` rather than out of the stack's records.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::apigateway_vpc_link_resources::apigateway;
use crate::harness::physical_resource_id;
use crate::stack_lifecycle::{
    call, create_stack, list_members, member, output_value, resource_event_statuses, router,
    settled_stack, xml_text,
};

/// The stage every revision below declares, which is the stage's own identity and the
/// resource's physical id.
const STAGE: &str = "live";

/// The method path a setting stated for every method of the stage is keyed by: "method paths
/// defined as {resource_path}/{http_method} for an individual method override, or /\*/\* for
/// overriding all methods in the stage" (`Stage$methodSettings`).
const EVERY_METHOD: &str = "*/*";

/// The statuses a stack operation of this suite must settle on.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// The resource status the issue's symptom showed, which no revision below may record.
const UPDATE_FAILED: &str = "UPDATE_FAILED";

/// The logical ids the template declares.
const API: &str = "Api";
const STAGE_ID: &str = "Stage";

/// One revision of the stack: every field is a property some row restates. A revision carries
/// the whole declaration, so a row changes exactly one field of the one before it.
#[derive(Clone, Copy, Debug)]
struct Declared {
    /// The logical id the deployment is declared under: a template that deploys the api again
    /// declares ANOTHER snapshot, which is another resource.
    deployment: &'static str,
    /// Whether the api declares a second method, which is what forces that new snapshot.
    second_method: bool,
    /// `Description` — one `replace` of `/description`.
    description: &'static str,
    /// `TracingEnabled` — a boolean the stage always reports, so it can be written and not
    /// cleared.
    tracing: bool,
    /// `Variables`, which `UpdateStage` writes one ENTRY at a time
    /// (`/variables/{variable_name}`).
    variables: &'static [(&'static str, &'static str)],
    /// The `ThrottlingBurstLimit` of the `MethodSettings` entry stated for every method,
    /// written on `throttling/burstLimit`.
    burst_limit: i64,
    /// That entry's `CacheTtlInSeconds`, written on `caching/ttlInSeconds`.
    cache_ttl_seconds: i64,
    /// The `CacheClusterSize` the stage declares, or `None` for a revision that declares no
    /// cache cluster at all.
    cache_cluster: Option<&'static str>,
}

/// The revision the stack is created from, and the one every row below restates one field of.
const CREATED: Declared = Declared {
    deployment: "DeploymentOne",
    second_method: false,
    description: "the stage as first declared",
    tracing: false,
    variables: &[("Backend", "primary")],
    burst_limit: 100,
    cache_ttl_seconds: 300,
    cache_cluster: None,
};

/// One row: what it restates, and the revision that restates it.
struct Row {
    case: &'static str,
    declared: Declared,
}

/// The revisions, in the order one stack is updated through them. Each is the row before it
/// with ONE property restated, so what every assertion weighs is that one change having been
/// applied to the stage that already existed.
fn rows() -> Vec<Row> {
    let described = Declared {
        description: "the stage as redeclared",
        ..CREATED
    };
    let traced = Declared {
        tracing: true,
        ..described
    };
    let revaried = Declared {
        // One entry changed and one added, which is how that call writes a keyed collection.
        variables: &[("Backend", "standby"), ("Shelf", "front")],
        ..traced
    };
    let rethrottled = Declared {
        burst_limit: 25,
        cache_ttl_seconds: 60,
        ..revaried
    };
    let cached = Declared {
        cache_cluster: Some("0.5"),
        ..rethrottled
    };
    let redeployed = Declared {
        deployment: "DeploymentTwo",
        second_method: true,
        ..cached
    };
    vec![
        Row {
            case: "the stage's description, a scalar the patch call replaces",
            declared: described,
        },
        Row {
            case: "active tracing, a boolean the stage always reports",
            declared: traced,
        },
        Row {
            case: "the stage variables, a collection the caller keys",
            declared: revaried,
        },
        Row {
            case: "the per-method settings, a nested structure restated",
            declared: rethrottled,
        },
        Row {
            case: "a cache cluster, a flag with the capacity it requires",
            declared: cached,
        },
        Row {
            case: "a method added, so the stage points at the snapshot the redeployment took",
            declared: redeployed,
        },
    ]
}

/// A MOCK integration that answers `status` with `body`: a mock has no backend, so the
/// `statusCode` its rendered request template names is the integration response the call maps
/// to.
fn mock_integration(status: &str, body: &str) -> Value {
    json!({
        "Type": "MOCK",
        "RequestTemplates": { "application/json": format!(r#"{{"statusCode":{status}}}"#) },
        "IntegrationResponses": [{
            "StatusCode": status,
            "ResponseTemplates": { "application/json": body }
        }]
    })
}

/// The `Variables` map a revision states as an object.
fn variables(entries: &[(&str, &str)]) -> Value {
    let mut map = serde_json::Map::new();
    for (name, value) in entries {
        map.insert((*name).to_string(), json!(value));
    }
    Value::Object(map)
}

/// The template one revision deploys: one api with a resource and a method on it (a second
/// method where the revision declares one), a deployment of them, and the stage that serves it.
fn template(stack: &str, declared: &Declared) -> String {
    let mut depends_on: Vec<&str> = vec!["GetItems"];
    let mut resources = json!({
        API: {
            "Type": "AWS::ApiGateway::RestApi",
            "Properties": {
                "Name": format!("{stack}-api"),
                "EndpointConfiguration": { "Types": ["REGIONAL"] }
            }
        },
        "Items": {
            "Type": "AWS::ApiGateway::Resource",
            "Properties": {
                "RestApiId": { "Ref": API },
                "ParentId": { "Fn::GetAtt": [API, "RootResourceId"] },
                "PathPart": "items"
            }
        },
        "GetItems": {
            "Type": "AWS::ApiGateway::Method",
            "Properties": {
                "RestApiId": { "Ref": API },
                "ResourceId": { "Ref": "Items" },
                "HttpMethod": "GET",
                "AuthorizationType": "NONE",
                "MethodResponses": [{ "StatusCode": "200" }],
                "Integration": mock_integration("200", r#"{"items":[]}"#)
            }
        }
    });
    let mut stage = json!({
        "RestApiId": { "Ref": API },
        "DeploymentId": { "Ref": declared.deployment },
        "StageName": STAGE,
        "Description": declared.description,
        "TracingEnabled": declared.tracing,
        "Variables": variables(declared.variables),
        "MethodSettings": [{
            "ResourcePath": "/*",
            "HttpMethod": "*",
            "ThrottlingBurstLimit": declared.burst_limit,
            "MetricsEnabled": true,
            "CacheTtlInSeconds": declared.cache_ttl_seconds
        }]
    });
    if let Some(size) = declared.cache_cluster {
        let properties = stage.as_object_mut().expect("an object");
        properties.insert("CacheClusterEnabled".to_string(), json!(true));
        properties.insert("CacheClusterSize".to_string(), json!(size));
    }
    let declarations = resources.as_object_mut().expect("an object");
    if declared.second_method {
        declarations.insert(
            "PostItems".to_string(),
            json!({
                "Type": "AWS::ApiGateway::Method",
                "Properties": {
                    "RestApiId": { "Ref": API },
                    "ResourceId": { "Ref": "Items" },
                    "HttpMethod": "POST",
                    "AuthorizationType": "NONE",
                    "MethodResponses": [{ "StatusCode": "201" }],
                    "Integration": mock_integration("201", r#"{"created":true}"#)
                }
            }),
        );
        depends_on.push("PostItems");
    }
    // The deployment is declared under the logical id the revision states, which is what a
    // template deploying the api AGAIN changes. It DEPENDS ON every method of the api: a
    // deployment is the snapshot taken when it is created.
    declarations.insert(
        declared.deployment.to_string(),
        json!({
            "Type": "AWS::ApiGateway::Deployment",
            "DependsOn": depends_on,
            "Properties": { "RestApiId": { "Ref": API } }
        }),
    );
    declarations.insert(
        STAGE_ID.to_string(),
        json!({ "Type": "AWS::ApiGateway::Stage", "Properties": stage }),
    );
    json!({
        "Resources": resources,
        "Outputs": {
            "ApiId": { "Value": { "Ref": API } },
            "StageDeployment": { "Value": { "Ref": declared.deployment } }
        }
    })
    .to_string()
}

/// The `Outputs` value the described stack published under `name`, read through the shared
/// reader of that section so two outputs' members cannot be paired.
fn output(described: &str, name: &str, case: &str) -> String {
    output_value(described, name).unwrap_or_else(|| {
        panic!("case {case:?}: the stack published no {name} output in {described}")
    })
}

/// Deploy `body` under `stack` with `action`, wait for the stack to settle and answer the
/// response that reported it — reporting what a resource of a stack that settled elsewhere
/// recorded.
async fn deploy_revision(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    stack: &str,
    body: &str,
    wanted: &str,
) -> String {
    let (code, answered) = if action == "CreateStack" {
        create_stack(router, stack, body, &[]).await
    } else {
        call(
            router,
            action,
            &[member("StackName", stack), member("TemplateBody", body)],
        )
        .await
    };
    assert_eq!(
        code, 200,
        "case {case:?}: {action} answered {code} with {answered}"
    );
    let settled = settled_stack(router, case, stack).await;
    let reported = xml_text(&settled, "StackStatus").unwrap_or_default();
    if reported != wanted {
        let (_, events) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
        let failures: Vec<String> = list_members(&events, "StackEvents")
            .iter()
            .filter_map(|entry| xml_text(entry, "ResourceStatusReason"))
            .collect();
        panic!(
            "case {case:?}: expected the stack to settle on {wanted}, got {reported} with the \
             resource failures {failures:?}"
        );
    }
    settled
}

/// RULE: see the module docs — every mutable property of an `AWS::ApiGateway::Stage` a
/// revision restates is applied to the stage that exists.
#[tokio::test]
async fn every_mutable_stage_property_is_applied_to_the_stage_that_exists() {
    let router = router();
    let stack = "apigateway-stage-in-place-updates";

    let described = deploy_revision(
        &router,
        "the stage as created",
        "CreateStack",
        stack,
        &template(stack, &CREATED),
        CREATE_COMPLETE,
    )
    .await;
    let api_id = output(&described, "ApiId", "the stage as created");
    let created_stage =
        physical_resource_id(&router, "the stage as created", stack, STAGE_ID).await;
    let mut deployment = output(&described, "StageDeployment", "the stage as created");

    for row in rows() {
        let case = row.case;
        let described = deploy_revision(
            &router,
            case,
            "UpdateStack",
            stack,
            &template(stack, &row.declared),
            UPDATE_COMPLETE,
        )
        .await;

        // The stage was changed IN PLACE: it still carries the name it was created under, and
        // the stack recorded no failure for it.
        let held = physical_resource_id(&router, case, stack, STAGE_ID).await;
        assert_eq!(
            held, created_stage,
            "case {case:?}: expected the stage to keep the physical id {created_stage:?}, got \
             {held:?}"
        );
        let statuses = resource_event_statuses(&router, case, stack, STAGE_ID).await;
        assert!(
            !statuses.iter().any(|status| status == UPDATE_FAILED),
            "case {case:?}: expected no {UPDATE_FAILED} for the stage, got {statuses:?}"
        );

        // ...and API Gateway itself reports the whole declaration, read back through its own
        // GetStage rather than out of the stack's records.
        let (code, stage) = apigateway(
            &router,
            "GET",
            &format!("/restapis/{api_id}/stages/{STAGE}"),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from GetStage, got {code} with {stage}"
        );
        assert_eq!(
            stage["description"],
            json!(row.declared.description),
            "case {case:?}: expected the declared description, got {stage}"
        );
        assert_eq!(
            stage["tracingEnabled"],
            json!(row.declared.tracing),
            "case {case:?}: expected tracingEnabled {}, got {stage}",
            row.declared.tracing
        );
        assert_eq!(
            stage["variables"],
            variables(row.declared.variables),
            "case {case:?}: expected the declared variables, got {stage}"
        );
        let settings = stage["methodSettings"][EVERY_METHOD].clone();
        assert_eq!(
            settings["throttlingBurstLimit"],
            json!(row.declared.burst_limit),
            "case {case:?}: expected the declared burst limit under {EVERY_METHOD:?}, got \
             {stage}"
        );
        assert_eq!(
            settings["cacheTtlInSeconds"],
            json!(row.declared.cache_ttl_seconds),
            "case {case:?}: expected the declared cache TTL under {EVERY_METHOD:?}, got {stage}"
        );
        assert_eq!(
            stage["cacheClusterEnabled"],
            json!(row.declared.cache_cluster.is_some()),
            "case {case:?}: expected the cache cluster to be {}, got {stage}",
            row.declared.cache_cluster.is_some()
        );
        if let Some(size) = row.declared.cache_cluster {
            assert_eq!(
                stage["cacheClusterSize"],
                json!(size),
                "case {case:?}: expected the declared cache capacity {size:?}, got {stage}"
            );
        }

        // The deployment the stage points at is the one the revision declared: a revision that
        // declares another snapshot re-points the stage at it, and one that does not leaves it
        // where it was.
        let now_serving = output(&described, "StageDeployment", case);
        if row.declared.deployment == CREATED.deployment {
            assert_eq!(
                now_serving, deployment,
                "case {case:?}: expected the stage to keep the snapshot it served"
            );
        } else {
            assert_ne!(
                now_serving, deployment,
                "case {case:?}: expected the redeployment to take a snapshot of its own"
            );
        }
        assert_eq!(
            stage["deploymentId"],
            json!(now_serving),
            "case {case:?}: expected the stage to point at {now_serving}, got {stage}"
        );
        deployment = now_serving;
    }

    // The method the last revision added is one API Gateway holds on the api, so the snapshot
    // the stage now serves is of both methods.
    let (code, resources) =
        apigateway(&router, "GET", &format!("/restapis/{api_id}/resources")).await;
    assert_eq!(
        code, 200,
        "case \"the methods the last snapshot took\": expected HTTP 200 from GetResources, got \
         {code} with {resources}"
    );
    let resource_id = resources["item"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|resource| resource["path"] == json!("/items"))
        .and_then(|resource| resource["id"].as_str().map(str::to_string))
        .unwrap_or_else(|| panic!("no /items resource in {resources}"));
    for verb in ["GET", "POST"] {
        let (code, method) = apigateway(
            &router,
            "GET",
            &format!("/restapis/{api_id}/resources/{resource_id}/methods/{verb}"),
        )
        .await;
        assert_eq!(
            code, 200,
            "case \"the methods the last snapshot took\": expected the api to hold the {verb} \
             method, got {code} with {method}"
        );
    }
}
