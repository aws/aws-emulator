// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `cacheKeyParameters` entries an integration may be stored with,
//! and for what the stage's cache then tells apart.
//!
//! RULE, asserted over tables rather than over one recorded call: **a `cacheKeyParameters`
//! entry names a REQUEST PARAMETER of the hop — one the method declares
//! (`method.request.{location}.{name}`) or one of the INTEGRATION request this integration's
//! own `requestParameters` map a value onto (`integration.request.{location}.{name}`) — and
//! only an entry that is neither is refused.** "To be valid values for cacheKeyParameters,
//! these parameters must also be specified for Method requestParameters"
//! (`Integration$cacheKeyParameters`), and "the key is an integration request parameter name"
//! (`Integration$requestParameters`): either spelling names a value the call carries, which is
//! what a cache key is made of, while a parameter neither side declares names no value at all.
//!
//! The accepted list is stored VERBATIM — `GetIntegration` and `GetMethod`'s
//! `methodIntegration` read back exactly what was sent — and a request that named no
//! `cacheNamespace` is stored under the resource's own id ("by default, API Gateway uses the
//! resource ID as the cacheNamespace").
//!
//! The data-plane half of the same rule is the last test: what an `integration.request`
//! entry contributes to the key is the value of the method request parameter the integration
//! maps onto it, so two calls differing in that value are two entries.
//!
//! Every case drives the real wire path — an HTTP request through the multi-service router
//! into the mounted service — so what is asserted is what a client sees.

use serde_json::{json, Value};

use crate::execute_api_data_plane::{
    deploy, integration_response, invoke, json_template, method_response,
    put_method as put_live_method,
};
use crate::method_integration::{get_integration, get_method, put_integration, resource_with_a_method};
use crate::rest_api_lifecycle::{assert_failure, create_api, resource_under, Gateway};
use crate::stage_response_cache::settled_cluster;

/// The fixed sentence API Gateway refuses an entry that is a request parameter of neither
/// request of the hop with; it quotes nothing of the request back.
const INVALID_CACHE_KEY_PARAMETER: &str = "Invalid cache key parameter specified";

/// One row of the tables below.
struct Row {
    /// What the row is, named in every assertion.
    case: &'static str,
    /// The verb the method is put under, so each row stands on a method of its own.
    verb: &'static str,
    /// The method's own `requestParameters`.
    method_parameters: Value,
    /// The integration's `requestParameters`: the integration request parameters it maps, and
    /// where each is mapped from.
    integration_parameters: Value,
    /// The `cacheKeyParameters` the request carries.
    cache_keys: Vec<&'static str>,
}

/// The `PutIntegration` body of `row`: a `MOCK` carrying that row's mappings and cache keys.
fn integration_of(row: &Row) -> Value {
    let mut body = json!({ "type": "MOCK", "cacheKeyParameters": row.cache_keys });
    if row
        .integration_parameters
        .as_object()
        .is_some_and(|mappings| !mappings.is_empty())
    {
        body["requestParameters"] = row.integration_parameters.clone();
    }
    body
}

#[tokio::test]
async fn a_cache_key_naming_a_request_parameter_of_the_hop_is_stored_verbatim() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "cache-key-mapped").await;

    // Rows differ along what the rule generalises over: WHICH SPELLING the entry is written in
    // (the integration request, the method request, and both together), the LOCATION the
    // parameter travels in (each of the three `Method$requestParameters` names), what the
    // mapping's SOURCE is (a method request parameter of the same name, one of another name, a
    // static value, a stage variable), and how many entries the list carries.
    let rows: Vec<Row> = vec![
        Row {
            case: "a query string parameter of the integration request, mapped from the method's",
            verb: "GET",
            method_parameters: json!({ "method.request.querystring.flavour": false }),
            integration_parameters: json!({
                "integration.request.querystring.flavour": "method.request.querystring.flavour"
            }),
            cache_keys: vec!["integration.request.querystring.flavour"],
        },
        Row {
            case: "a header of the integration request, mapped from the method's",
            verb: "POST",
            method_parameters: json!({ "method.request.header.x-flavour": true }),
            integration_parameters: json!({
                "integration.request.header.x-flavour": "method.request.header.x-flavour"
            }),
            cache_keys: vec!["integration.request.header.x-flavour"],
        },
        Row {
            case: "an integration request parameter whose name differs from the method's",
            verb: "PUT",
            method_parameters: json!({ "method.request.querystring.breed": false }),
            integration_parameters: json!({
                "integration.request.querystring.kind": "method.request.querystring.breed"
            }),
            cache_keys: vec!["integration.request.querystring.kind"],
        },
        Row {
            case: "a path parameter of the integration request, mapped from a static value",
            verb: "DELETE",
            method_parameters: json!({}),
            integration_parameters: json!({ "integration.request.path.slot": "'fixed'" }),
            cache_keys: vec!["integration.request.path.slot"],
        },
        Row {
            case: "a header of the integration request, mapped from a stage variable",
            verb: "PATCH",
            method_parameters: json!({}),
            integration_parameters: json!({
                "integration.request.header.x-tenant": "stageVariables.tenant"
            }),
            cache_keys: vec!["integration.request.header.x-tenant"],
        },
        Row {
            case: "both spellings in one list",
            verb: "HEAD",
            method_parameters: json!({ "method.request.querystring.breed": true }),
            integration_parameters: json!({
                "integration.request.header.x-breed": "method.request.querystring.breed"
            }),
            cache_keys: vec![
                "method.request.querystring.breed",
                "integration.request.header.x-breed",
            ],
        },
        Row {
            case: "the method request spelling alone",
            verb: "OPTIONS",
            method_parameters: json!({ "method.request.querystring.breed": true }),
            integration_parameters: json!({}),
            cache_keys: vec!["method.request.querystring.breed"],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let resource = resource_with_a_method(
            &gateway,
            &api,
            &root,
            &format!("kept{index}"),
            row.verb,
            row.method_parameters.clone(),
        )
        .await;
        let answer = put_integration(
            &gateway,
            &api,
            &resource,
            row.verb,
            integration_of(row),
        )
        .await;
        assert_eq!(
            answer.status, 201,
            "case {:?}: expected 201 from PutIntegration, got {} with {:?}",
            row.case, answer.status, answer.body
        );
        let expected = json!(row.cache_keys);
        assert_eq!(
            answer.body["cacheKeyParameters"], expected,
            "case {:?}: expected the list sent back as stored, got {:?}",
            row.case, answer.body["cacheKeyParameters"]
        );
        // With no `cacheNamespace` in the request the namespace is the resource's own id.
        assert_eq!(
            answer.body["cacheNamespace"].as_str(),
            Some(resource.as_str()),
            "case {:?}: expected the resource id as the default cacheNamespace, got {:?}",
            row.case,
            answer.body["cacheNamespace"]
        );

        // ...and both readers of a stored integration report the same list.
        let read = get_integration(&gateway, &api, &resource, row.verb).await;
        assert_eq!(
            read.body["cacheKeyParameters"], expected,
            "case {:?}: expected GetIntegration to read the stored list back, got {:?}",
            row.case, read.body["cacheKeyParameters"]
        );
        assert_eq!(
            read.body["cacheNamespace"].as_str(),
            Some(resource.as_str()),
            "case {:?}: expected GetIntegration to read the stored namespace back, got {:?}",
            row.case,
            read.body["cacheNamespace"]
        );
        let method = get_method(&gateway, &api, &resource, row.verb).await;
        assert_eq!(
            method.body["methodIntegration"]["cacheKeyParameters"], expected,
            "case {:?}: expected the method's own integration to carry the list, got {:?}",
            row.case, method.body["methodIntegration"]["cacheKeyParameters"]
        );
    }
}

#[tokio::test]
async fn a_cache_key_naming_no_request_parameter_of_the_hop_is_refused() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "cache-key-unmapped").await;

    // Rows differ along WHY the entry names no request parameter: an integration request
    // parameter the integration maps nothing onto (with other mappings beside it, with none at
    // all, and in each location), a method request parameter the method does not declare, an
    // expression that is no request parameter at all, and a valid entry standing beside an
    // unmapped one.
    let rows: Vec<Row> = vec![
        Row {
            case: "an integration request parameter the integration does not map",
            verb: "GET",
            method_parameters: json!({ "method.request.querystring.flavour": false }),
            integration_parameters: json!({
                "integration.request.querystring.flavour": "method.request.querystring.flavour"
            }),
            cache_keys: vec!["integration.request.querystring.colour"],
        },
        Row {
            case: "an integration request parameter on an integration that maps nothing",
            verb: "POST",
            method_parameters: json!({ "method.request.querystring.flavour": false }),
            integration_parameters: json!({}),
            cache_keys: vec!["integration.request.querystring.flavour"],
        },
        Row {
            case: "an unmapped header of the integration request",
            verb: "PUT",
            method_parameters: json!({}),
            integration_parameters: json!({ "integration.request.path.slot": "'fixed'" }),
            cache_keys: vec!["integration.request.header.x-flavour"],
        },
        Row {
            case: "an unmapped path parameter of the integration request",
            verb: "DELETE",
            method_parameters: json!({}),
            integration_parameters: json!({
                "integration.request.header.x-tenant": "stageVariables.tenant"
            }),
            cache_keys: vec!["integration.request.path.slot"],
        },
        Row {
            case: "a method request parameter the method does not declare",
            verb: "PATCH",
            method_parameters: json!({ "method.request.querystring.flavour": false }),
            integration_parameters: json!({
                "integration.request.querystring.flavour": "method.request.querystring.flavour"
            }),
            cache_keys: vec!["method.request.querystring.colour"],
        },
        Row {
            case: "an expression that names no request parameter at all",
            verb: "HEAD",
            method_parameters: json!({}),
            integration_parameters: json!({ "integration.request.path.slot": "'fixed'" }),
            cache_keys: vec!["slot"],
        },
        Row {
            case: "a mapped entry beside an unmapped one",
            verb: "OPTIONS",
            method_parameters: json!({}),
            integration_parameters: json!({
                "integration.request.querystring.flavour": "'vanilla'"
            }),
            cache_keys: vec![
                "integration.request.querystring.flavour",
                "integration.request.querystring.colour",
            ],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let resource = resource_with_a_method(
            &gateway,
            &api,
            &root,
            &format!("refused{index}"),
            row.verb,
            row.method_parameters.clone(),
        )
        .await;
        let answer = put_integration(
            &gateway,
            &api,
            &resource,
            row.verb,
            integration_of(row),
        )
        .await;
        assert_failure(&answer, 400, "BadRequestException", row.case);
        assert_eq!(
            answer.body["message"].as_str(),
            Some(INVALID_CACHE_KEY_PARAMETER),
            "case {:?}: expected the fixed sentence {INVALID_CACHE_KEY_PARAMETER:?}, got {:?}",
            row.case,
            answer.body["message"]
        );
        // A refused request stores nothing, so the method still carries no integration.
        assert_failure(
            &get_integration(&gateway, &api, &resource, row.verb).await,
            404,
            "NotFoundException",
            &format!("{} / GetIntegration after the refusal", row.case),
        );
    }
}

/// The stage the data-plane test deploys to, carrying the cache cluster a held response needs.
const CACHED_STAGE: &str = "cached";

/// The resource the cached method sits on.
const CACHED_RESOURCE: &str = "items";

/// The parameter the client sends, the integration request parameter it is mapped onto, and
/// the entry the integration names as its one cache key — written in the integration request
/// form, which is the spelling API Gateway's caching documentation uses.
const SENT_PARAMETER: &str = "method.request.querystring.tag";
const MAPPED_PARAMETER: &str = "integration.request.querystring.tag";

/// The serial the integration answers while the cluster is filled, and the one it answers after
/// the answer has been rewritten: what a client reads says which of the two served it.
const FIRST: &str = "first";
const SECOND: &str = "second";

/// The response template the method carries: it renders the serial the INTEGRATION answered.
const ECHO_TEMPLATE: &str = r#"{"serial":"$input.path('$.serial')"}"#;

/// The body [`ECHO_TEMPLATE`] renders for `serial`.
fn body_of(serial: &str) -> String {
    format!("{{\"serial\":\"{serial}\"}}")
}

/// The `requestTemplates` of a `MOCK` whose answer carries `serial`.
fn answers(serial: &str) -> Value {
    json!({ "application/json": format!("{{\"statusCode\":200,\"serial\":\"{serial}\"}}") })
}

#[tokio::test]
async fn a_mapped_integration_request_cache_key_tells_two_values_apart() {
    // Rows differ along the value the SECOND call sends for the parameter the cache key names:
    // the same value, which is the entry the first call filled, and another value, which is an
    // entry of its own.
    let rows: &[(&str, &str, bool)] = &[
        ("the same value", "blue", true),
        ("another value", "green", false),
    ];

    for (index, (case, second, held)) in rows.iter().enumerate() {
        let gateway = Gateway::new();
        let (api, root) = create_api(&gateway, &format!("cache-key-plane-{index}")).await;
        let resource = resource_under(&gateway, &api, &root, CACHED_RESOURCE).await;
        put_live_method(
            &gateway,
            &api,
            &resource,
            "GET",
            json!({
                "authorizationType": "NONE",
                "requestParameters": { SENT_PARAMETER: false },
            }),
        )
        .await;
        // The cache key is the INTEGRATION request parameter, mapped from the one the client
        // sends: what it contributes to the key is the value of that mapping's source.
        let put = put_integration(
            &gateway,
            &api,
            &resource,
            "GET",
            json!({
                "type": "MOCK",
                "requestTemplates": answers(FIRST),
                "requestParameters": { MAPPED_PARAMETER: SENT_PARAMETER },
                "cacheKeyParameters": [MAPPED_PARAMETER],
            }),
        )
        .await;
        assert_eq!(
            put.status, 201,
            "case {case:?}: expected 201 from PutIntegration, got {} with {:?}",
            put.status, put.body
        );
        method_response(&gateway, &api, &resource, "GET", "200", json!({})).await;
        integration_response(
            &gateway,
            &api,
            &resource,
            "GET",
            "200",
            json!({ "responseTemplates": json_template(ECHO_TEMPLATE) }),
        )
        .await;
        let deployed = gateway
            .call(
                "POST",
                &format!("/restapis/{api}/deployments"),
                Some(json!({
                    "stageName": CACHED_STAGE,
                    "cacheClusterEnabled": true,
                    "cacheClusterSize": "0.5"
                })),
            )
            .await;
        assert_eq!(
            deployed.status, 201,
            "case {case:?}: expected 201 from CreateDeployment, got {} with {:?}",
            deployed.status, deployed.body
        );
        settled_cluster(&gateway, &api, CACHED_STAGE, case).await;
        let patched = gateway
            .call(
                "PATCH",
                &format!("/restapis/{api}/stages/{CACHED_STAGE}"),
                Some(json!({
                    "patchOperations": [
                        { "op": "replace", "path": "/*/*/caching/enabled", "value": "true" },
                        { "op": "replace", "path": "/*/*/caching/ttlInSeconds", "value": "300" },
                    ]
                })),
            )
            .await;
        assert_eq!(
            patched.status, 200,
            "case {case:?}: expected 200 from UpdateStage, got {} with {:?}",
            patched.status, patched.body
        );

        let path = format!("/{CACHED_STAGE}/{CACHED_RESOURCE}");
        let filled = invoke(&gateway, &api, "GET", &format!("{path}?tag=blue"), &[]).await;
        assert_eq!(
            filled.body,
            body_of(FIRST),
            "case {case:?}: expected the integration's own body first, got {:?}",
            filled.body
        );

        // Rewrite what the integration ANSWERS and redeploy, so a call the integration serves
        // from now on reads the second serial while whatever the cluster holds stays as it was.
        let rewritten = gateway
            .call(
                "PATCH",
                &format!("/restapis/{api}/resources/{resource}/methods/GET/integration"),
                Some(json!({
                    "patchOperations": [{
                        "op": "replace",
                        "path": "/requestTemplates/application~1json",
                        "value": answers(SECOND)["application/json"]
                    }]
                })),
            )
            .await;
        assert_eq!(
            rewritten.status, 200,
            "case {case:?}: expected 200 from UpdateIntegration, got {} with {:?}",
            rewritten.status, rewritten.body
        );
        deploy(&gateway, &api, CACHED_STAGE).await;

        let again = invoke(&gateway, &api, "GET", &format!("{path}?tag={second}"), &[]).await;
        let expected = if *held { FIRST } else { SECOND };
        assert_eq!(
            again.body,
            body_of(expected),
            "case {case:?}: expected the {} answer for ?tag={second}, got {:?}",
            if *held { "held" } else { "integration's fresh" },
            again.body
        );
    }
}
