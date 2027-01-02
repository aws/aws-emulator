// SPDX-License-Identifier: CC0-1.0

//! How many providers of ONE authorization type an Event API's configuration may set up, on
//! both writes of an `Api`.
//!
//! The rule, one level above any single type or request:
//!
//! > An Event API resolves a call by the authorization TYPE its modes name — each entry of
//! > `connectionAuthModes`, `defaultPublishAuthModes` and `defaultSubscribeAuthModes` carries
//! > an `authType` and nothing else — so `eventConfig.authProviders` may set each type up at
//! > most once. A list carrying one type twice is refused `BadRequestException` (HTTP 400)
//! > with the fixed sentence `Event API configuration contains a duplicate auth type.`,
//! > whatever pool, issuer or authorizer function the two entries name, and the refused write
//! > leaves the account as it was: the refused create makes no API, and the refused update
//! > changes none.
//!
//! The rows span what the rule generalises over: WHICH type repeats (every value
//! `AuthenticationType` declares, configured ones and ones configured by nothing alike),
//! whether the two entries of it carry the SAME configuration or different ones, where the
//! repeat sits in the list (adjacent, or with another type between them), how long the list
//! is, and which write carries it (`CreateApi`, `UpdateApi`).
//!
//! The harness (`call`, `router`, `Answer`) is the error-contract suite's, and the type set is
//! the Event API suite's.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::error_contract::{call, router, Answer};
use crate::event_api::AUTHENTICATION_TYPES;
use crate::graphql_api_lifecycle::REGION;

/// The account id every emulated ARN carries.
const ACCOUNT: &str = "000000000000";

/// The fixed sentence a configuration setting one authorization type up twice is refused
/// with; the service's own copy is `state::DUPLICATE_EVENT_AUTH_TYPE_MESSAGE`.
const DUPLICATE: &str = "Event API configuration contains a duplicate auth type.";

/// The modelled client error either write states it under.
const BAD_REQUEST: &str = "BadRequestException";

/// One `authProviders` entry for `auth_type`, whose configuration member — the one that type
/// is set up THROUGH — names `configuration`.
///
/// Source: the `AuthProvider` shape's `cognitoConfig`, `openIDConnectConfig` and
/// `lambdaAuthorizerConfig`, with the members each of those shapes requires
/// (`smithy_query(query="closure", operation="CreateApi")`). `API_KEY` and `AWS_IAM` are set
/// up through no member at all, so their entry carries only the type.
fn provider(auth_type: &str, configuration: &str) -> Value {
    match auth_type {
        "AMAZON_COGNITO_USER_POOLS" => json!({
            "authType": auth_type,
            "cognitoConfig": {"userPoolId": format!("pool_{configuration}"), "awsRegion": REGION},
        }),
        "OPENID_CONNECT" => json!({
            "authType": auth_type,
            "openIDConnectConfig": {"issuer": format!("https://{configuration}.example.com/")},
        }),
        "AWS_LAMBDA" => json!({
            "authType": auth_type,
            "lambdaAuthorizerConfig": {
                "authorizerUri":
                    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:authorizer_{configuration}"),
            },
        }),
        _ => json!({"authType": auth_type}),
    }
}

/// The `authProviders` list over `entries`, each a type and the configuration its entry names.
fn providers(entries: &[(&str, &str)]) -> Value {
    Value::Array(
        entries
            .iter()
            .map(|(auth_type, configuration)| provider(auth_type, configuration))
            .collect(),
    )
}

/// An `eventConfig` over `providers` whose three mode lists all name `API_KEY` — which every
/// row of this suite sets up, so the only thing a refused row gets wrong is the repeat.
fn event_config(providers: Value) -> Value {
    json!({
        "authProviders": providers,
        "connectionAuthModes": [{"authType": "API_KEY"}],
        "defaultPublishAuthModes": [{"authType": "API_KEY"}],
        "defaultSubscribeAuthModes": [{"authType": "API_KEY"}],
    })
}

/// The type that separates the two entries of `repeated` in the row that spreads them: any
/// type but the repeated one, so the list holds exactly one duplicate.
fn separator(repeated: &str) -> &'static str {
    match repeated {
        "API_KEY" => "AWS_IAM",
        _ => "API_KEY",
    }
}

/// The refused rows: (the case, the `eventConfig` it submits).
///
/// Three rows per declared `AuthenticationType` — the two entries of it carrying one
/// configuration, carrying different ones, and sitting either side of another type.
fn duplicate_rows() -> Vec<(String, Value)> {
    let mut rows = Vec::new();
    for repeated in AUTHENTICATION_TYPES {
        rows.push((
            format!("two {repeated} providers naming one configuration"),
            event_config(providers(&[
                ("API_KEY", ""),
                (repeated, "first"),
                (repeated, "first"),
            ])),
        ));
        rows.push((
            format!("two {repeated} providers naming different configurations"),
            event_config(providers(&[
                ("API_KEY", ""),
                (repeated, "first"),
                (repeated, "second"),
            ])),
        ));
        rows.push((
            format!("two {repeated} providers with another type between them"),
            event_config(providers(&[
                (repeated, "first"),
                (separator(repeated), ""),
                (repeated, "second"),
            ])),
        ));
    }
    rows
}

/// The `authType` of every entry of an `authProviders` list, in order.
fn auth_types(providers: &Value) -> Vec<String> {
    providers
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry["authType"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// A configuration every row of this suite can be created from: one API key provider.
fn api_key_config() -> Value {
    event_config(providers(&[("API_KEY", "")]))
}

/// Create one Event API and answer what the create was answered with.
async fn create(router: &MultiServiceRouter, name: &str, event_config: Value) -> Answer {
    call(
        router,
        "POST",
        "/v2/apis",
        Some(json!({"name": name, "eventConfig": event_config})),
    )
    .await
}

/// Every API name the account holds, read back through `ListApis`.
async fn listed_names(router: &MultiServiceRouter) -> Vec<String> {
    let listed = call(router, "GET", "/v2/apis", None).await;
    listed.body["apis"]
        .as_array()
        .map(|apis| {
            apis.iter()
                .filter_map(|api| api["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: a create whose `authProviders` set one authorization type up twice is refused with
/// the fixed duplicate sentence, and makes no API.
#[tokio::test]
async fn a_create_setting_one_auth_type_up_twice_is_refused_and_creates_nothing() {
    let router = router();

    for (index, (case, config)) in duplicate_rows().into_iter().enumerate() {
        let name = format!("Events_dup_{index}");
        let answer = create(&router, &name, config).await;
        assert_eq!(
            (answer.status, answer.error_type.as_str(), answer.message.as_str()),
            (400, BAD_REQUEST, DUPLICATE),
            "case {case:?}: expected the duplicate refusal, got {answer:?}"
        );
        assert!(
            answer.body["api"].is_null(),
            "case {case:?}: a refused create answers no API, got {answer:?}"
        );

        // Nothing was created: the refused name names no API of the account.
        let names = listed_names(&router).await;
        assert!(
            !names.contains(&name),
            "case {case:?}: expected no API named {name:?}, got {names:?}"
        );
    }
}

/// RULE: the same configuration on an UPDATE is refused the same way, and the stored API is
/// left exactly as it was.
#[tokio::test]
async fn an_update_setting_one_auth_type_up_twice_is_refused_and_changes_nothing() {
    let router = router();
    let created = create(&router, "Events_dup_update", api_key_config()).await;
    assert_eq!(
        created.status, 200,
        "case seed one API: expected 200, got {created:?}"
    );
    let stored = created.body["api"].clone();
    let api_id = stored["apiId"]
        .as_str()
        .expect("the created API carries an id")
        .to_string();

    for (case, config) in duplicate_rows() {
        let answer = call(
            &router,
            "POST",
            &format!("/v2/apis/{api_id}"),
            Some(json!({"name": "Events_dup_updated", "eventConfig": config})),
        )
        .await;
        assert_eq!(
            (answer.status, answer.error_type.as_str(), answer.message.as_str()),
            (400, BAD_REQUEST, DUPLICATE),
            "case {case:?}: expected the duplicate refusal, got {answer:?}"
        );
        assert!(
            answer.body["api"].is_null(),
            "case {case:?}: a refused update answers no API, got {answer:?}"
        );

        // Nothing was written: the API reads back exactly as it was created, providers and
        // name included.
        let read = call(&router, "GET", &format!("/v2/apis/{api_id}"), None).await;
        assert_eq!(
            read.body["api"], stored,
            "case {case:?}: expected the stored API untouched as {stored:?}, got {read:?}"
        );
    }
}

/// RULE (the other side of it): a list naming each type ONCE is a well-formed configuration
/// however many types it sets up, so the refusal is about the repeat and not about the list.
#[tokio::test]
async fn one_provider_per_auth_type_is_served_on_both_writes() {
    let router = router();

    // The rows span how many types the list sets up: one, two, and every type the model
    // declares — each named once.
    let rows: Vec<(String, Vec<(&str, &str)>)> = vec![
        ("one type".to_string(), vec![("API_KEY", "")]),
        (
            "two types".to_string(),
            vec![("API_KEY", ""), ("AWS_LAMBDA", "first")],
        ),
        (
            "every declared type, once each".to_string(),
            AUTHENTICATION_TYPES
                .iter()
                .map(|auth_type| (*auth_type, "first"))
                .collect(),
        ),
    ];

    for (index, (case, entries)) in rows.into_iter().enumerate() {
        let expected = providers(&entries);
        let name = format!("Events_once_{index}");
        let created = create(&router, &name, event_config(expected.clone())).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected the configuration served, got {created:?}"
        );
        let api_id = created.body["api"]["apiId"]
            .as_str()
            .expect("the created API carries an id")
            .to_string();

        // The update carrying the same list is served too, and what it left behind is what a
        // read reports.
        let updated = call(
            &router,
            "POST",
            &format!("/v2/apis/{api_id}"),
            Some(json!({"name": name, "eventConfig": event_config(expected.clone())})),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected the update served, got {updated:?}"
        );
        // Every entry the request carried is stored, in order: the types it named, and for a
        // type set up through a member of its own the configuration that member carried. (A
        // stored Lambda provider also reports the lifetime its authorizer caches a decision
        // for, which the request left to the service, so the entries are compared member by
        // member rather than whole.)
        let read = call(&router, "GET", &format!("/v2/apis/{api_id}"), None).await;
        let stored = &read.body["api"]["eventConfig"]["authProviders"];
        assert_eq!(
            auth_types(stored),
            auth_types(&expected),
            "case {case:?}: expected the providers stored as {expected:?}, got {read:?}"
        );
        for (index, entry) in entries.iter().enumerate() {
            let (auth_type, _) = entry;
            for member in [
                "cognitoConfig",
                "openIDConnectConfig",
                "lambdaAuthorizerConfig",
            ] {
                let requested = &expected[index][member];
                if requested.is_null() {
                    continue;
                }
                for (name, value) in requested.as_object().expect("a configuration object") {
                    assert_eq!(
                        &stored[index][member][name],
                        value,
                        "case {case:?}: expected {auth_type}'s {member}.{name} stored as \
                         {value:?}, got {read:?}"
                    );
                }
            }
        }
    }
}
