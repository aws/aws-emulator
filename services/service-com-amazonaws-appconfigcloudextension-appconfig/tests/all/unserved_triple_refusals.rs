// SPDX-License-Identifier: CC0-1.0

//! What a read of a triple the Extension can serve nothing for is TOLD.
//!
//! The rule under test: the Extension serves what its background poll of AWS AppConfig put
//! in its cache, so a read it holds nothing for is refused with what that service answers
//! the poll — the modelled `ValidationException` (HTTP 400, `reason`
//! `FIELD_VALIDATION_FAILED`) whose `semanticError` names the RESOURCE AppConfig reports it
//! does not hold as `item`, carries that refusal's own message, and carries no `value`,
//! because what is missing is a resource rather than a value of the request. The levels of
//! the hierarchy and the DEPLOYMENT that would have put a configuration into an environment
//! are distinct resources, so an environment nothing was ever deployed to is not reported as
//! a missing configuration profile — the profile is there, and the remedy is to deploy.
//!
//! The rows walk what the rule generalises over: which resource of the triple AppConfig does
//! not hold, with the records for the others in place, and both reads of the service; the
//! same triple is read again once a deployment reaches it, which is what proves the refusal
//! is about the records rather than about the identifiers the request carried.
//!
//! The AppConfig records are seeded through that service's own state API — the records its
//! control plane writes — and every read goes over the real awsJson1_1 request path through
//! the harness the cache suite uses ([`super::extension_cache::Emulator`]).

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use serde_json::json;

use service_com_amazonaws_appconfig_amazonappconfig::state as appconfig;
use service_com_amazonaws_appconfigcloudextension_appconfig::ops::types::VALIDATION_EXCEPTION_REASON_VALUES;
use service_com_amazonaws_appconfigcloudextension_appconfig::state::CacheKey;

use super::extension_cache::{triple, Emulator, Reply};

/// The records every row reads against, named as a caller would have created them.
const APPLICATION: &str = "orders";
/// The environment the profile is deployed into.
const DEPLOYED_ENVIRONMENT: &str = "prod";
/// A sibling environment of the same application that nothing is deployed into.
const IDLE_ENVIRONMENT: &str = "staging";
/// The configuration profile both environments hold.
const PROFILE: &str = "limits";

/// The ids the control plane minted for those records.
const APPLICATION_ID: &str = "app0001";
/// See [`APPLICATION_ID`].
const PROFILE_ID: &str = "prf0001";

/// The configuration the deployment put in service.
const CONTENT: &[u8] = br#"{"limit":7}"#;

/// The id of the environment named `name`, as the control plane minted it.
fn environment_id(name: &str) -> String {
    format!("env{name}")
}

/// The `ResourceType` values the AppConfig data plane reports a missing resource by, which
/// is what a refusal names as the item the problem concerns
/// (`service-com-amazonaws-appconfigdata-appconfigdata`'s `RESOURCE_TYPE_*`).
const APPLICATION_RESOURCE: &str = "Application";
/// See [`APPLICATION_RESOURCE`].
const ENVIRONMENT_RESOURCE: &str = "Environment";
/// See [`APPLICATION_RESOURCE`].
const CONFIGURATION_PROFILE_RESOURCE: &str = "ConfigurationProfile";
/// See [`APPLICATION_RESOURCE`].
const DEPLOYMENT_RESOURCE: &str = "Deployment";

/// A strategy that reaches every target in one growth interval, as
/// `CreateDeploymentStrategy` would have stored one.
fn all_at_once() -> appconfig::DeploymentStrategy {
    appconfig::DeploymentStrategy {
        id: "str0001".to_string(),
        name: "all-at-once".to_string(),
        description: None,
        deployment_duration_in_minutes: 0,
        growth_type: appconfig::GROWTH_LINEAR.to_string(),
        growth_factor: 100.0,
        final_bake_time_in_minutes: 0,
        replicate_to: appconfig::REPLICATE_TO_NONE.to_string(),
        tags: HashMap::new(),
    }
}

/// A deployment of the profile into `environment_id`, started far enough in the past that
/// its rollout has reached every target by the time a read is answered — the record
/// `StartDeployment` writes, carrying the content it delivered.
fn deployment(environment_id: &str) -> appconfig::Deployment {
    let started_at = SystemTime::now() - Duration::from_secs(600);
    let mut deployment = appconfig::Deployment::start(
        appconfig::NewDeployment {
            deployment_number: 1,
            application_id: APPLICATION_ID.to_string(),
            environment_id: environment_id.to_string(),
            configuration_profile_id: PROFILE_ID.to_string(),
            configuration_name: PROFILE.to_string(),
            configuration_location_uri: "hosted".to_string(),
            configuration_version: "1".to_string(),
            description: None,
            kms_key_identifier: None,
            kms_key_arn: None,
            version_label: Some("v1".to_string()),
            applied_extensions: Vec::new(),
            tags: HashMap::new(),
        },
        &all_at_once(),
        started_at,
    );
    deployment.deliver(appconfig::DeliveredConfiguration {
        content: CONTENT.to_vec(),
        content_type: "application/json".to_string(),
    });
    deployment
}

/// The configuration profile both environments hold: a freeform profile on AppConfig's own
/// hosted store.
fn profile() -> appconfig::ConfigurationProfile {
    appconfig::ConfigurationProfile {
        id: PROFILE_ID.to_string(),
        application_id: APPLICATION_ID.to_string(),
        name: PROFILE.to_string(),
        description: None,
        location_uri: "hosted".to_string(),
        retrieval_role_arn: None,
        validators: Vec::new(),
        profile_type: appconfig::FREEFORM_PROFILE_TYPE.to_string(),
        kms_key_identifier: None,
        kms_key_arn: None,
        tags: HashMap::new(),
        hosted_versions: Default::default(),
        next_version_number: 2,
    }
}

/// Seed the AppConfig control plane an Extension poll reads: one application with the
/// profile and both environments, deployed into the deployed environment only.
fn seed_appconfig(emulator: &Emulator) {
    let state = appconfig::service_state(&**emulator.engine())
        .expect("the AppConfig store is reachable from the shared in-memory engine");
    let mut store = state.lock();
    let mut application = appconfig::Application::new(
        APPLICATION_ID.to_string(),
        APPLICATION.to_string(),
        None,
        HashMap::new(),
    );
    application
        .profiles
        .insert(PROFILE_ID.to_string(), profile());
    for name in [DEPLOYED_ENVIRONMENT, IDLE_ENVIRONMENT] {
        let id = environment_id(name);
        let mut environment = appconfig::Environment::new(
            id.clone(),
            APPLICATION_ID.to_string(),
            name.to_string(),
            None,
            Vec::new(),
            HashMap::new(),
        );
        if name == DEPLOYED_ENVIRONMENT {
            environment.record_deployment(deployment(&id));
        }
        application.environments.insert(id, environment);
    }
    store.try_insert_application(application);
}

/// Deploy the profile into `environment`, as a caller's `StartDeployment` would.
fn deploy_into(emulator: &Emulator, environment: &str) {
    let state = appconfig::service_state(&**emulator.engine())
        .expect("the AppConfig store is reachable from the shared in-memory engine");
    let mut store = state.lock();
    let id = environment_id(environment);
    store
        .application_mut(APPLICATION_ID)
        .expect("the seeded application")
        .environments
        .get_mut(&id)
        .expect("the seeded environment")
        .record_deployment(deployment(&id));
}

/// One read, and the resource AppConfig does not hold for it.
struct Row {
    case: &'static str,
    key: CacheKey,
    /// The `ResourceType` the refusal must name, or `None` for a triple that is served.
    missing: Option<&'static str>,
}

/// The rows: each resource of the triple AppConfig can be missing, with the others in place.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the deployed triple",
            key: CacheKey::new(APPLICATION, DEPLOYED_ENVIRONMENT, PROFILE),
            missing: None,
        },
        Row {
            case: "a sibling environment nothing was ever deployed to",
            key: CacheKey::new(APPLICATION, IDLE_ENVIRONMENT, PROFILE),
            missing: Some(DEPLOYMENT_RESOURCE),
        },
        Row {
            case: "an application nothing answers to",
            key: CacheKey::new("ledger", DEPLOYED_ENVIRONMENT, PROFILE),
            missing: Some(APPLICATION_RESOURCE),
        },
        Row {
            case: "an application that differs only in case",
            key: CacheKey::new("Orders", DEPLOYED_ENVIRONMENT, PROFILE),
            missing: Some(APPLICATION_RESOURCE),
        },
        Row {
            case: "a configuration profile nothing answers to",
            key: CacheKey::new(APPLICATION, DEPLOYED_ENVIRONMENT, "quotas"),
            missing: Some(CONFIGURATION_PROFILE_RESOURCE),
        },
        Row {
            case: "an environment nothing answers to",
            key: CacheKey::new(APPLICATION, "qa", PROFILE),
            missing: Some(ENVIRONMENT_RESOURCE),
        },
    ]
}

/// Assert `reply` is the refusal for a triple whose `missing` resource AppConfig does not
/// hold.
fn assert_refused(case: &str, operation: &str, reply: &Reply, missing: &str) {
    assert_eq!(
        reply.status, 400,
        "case {case} ({operation}): expected 400, got {} body {}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_code(),
        "ValidationException",
        "case {case} ({operation}): expected ValidationException, got {}",
        reply.body
    );
    assert_eq!(
        reply.text("reason"),
        "FIELD_VALIDATION_FAILED",
        "case {case} ({operation}): expected the field-validation reason, got {}",
        reply.body
    );
    assert!(
        VALIDATION_EXCEPTION_REASON_VALUES.contains(&reply.text("reason").as_str()),
        "case {case} ({operation}): the reason must be one the model declares \
         ({VALIDATION_EXCEPTION_REASON_VALUES:?}), got {}",
        reply.body
    );
    let semantic = &reply.body["errors"][0]["semanticError"];
    assert_eq!(
        semantic["problem"],
        json!("RESOURCE_NOT_FOUND"),
        "case {case} ({operation}): expected a RESOURCE_NOT_FOUND semantic error, got {}",
        reply.body
    );
    assert_eq!(
        semantic["item"],
        json!(missing),
        "case {case} ({operation}): expected the resource AppConfig does not hold, got {}",
        reply.body
    );
    assert!(
        semantic.get("value").is_none(),
        "case {case} ({operation}): a missing resource carries no value, got {}",
        reply.body
    );
    assert_eq!(
        reply.text("message"),
        format!("{missing} not found"),
        "case {case} ({operation}): expected the data plane's own wording, got {}",
        reply.body
    );
    assert!(
        reply.body.get("content").is_none() && reply.body.get("enabled").is_none(),
        "case {case} ({operation}): a refusal serves nothing, got {}",
        reply.body
    );
}

/// RULE: both reads refuse a triple AWS AppConfig has nothing for with the RESOURCE that
/// service reports it does not hold — the deployment included — and serve the triple it does.
#[tokio::test]
async fn a_triple_appconfig_holds_nothing_for_names_the_resource_it_lacks() {
    let emulator = Emulator::new();
    seed_appconfig(&emulator);

    for row in rows() {
        for operation in ["GetConfiguration", "GetFlag"] {
            let mut body = triple(&row.key);
            if operation == "GetFlag" {
                body["flag"] = json!("rollout");
            }
            let reply = emulator.call(operation, &body).await;
            match row.missing {
                Some(missing) => assert_refused(row.case, operation, &reply, missing),
                // The served triple holds a freeform configuration: `GetConfiguration`
                // serves its bytes, and the flag read of it is refused as a flag that cannot
                // be read from that configuration — never as a missing resource.
                None if operation == "GetConfiguration" => {
                    assert_eq!(
                        reply.status, 200,
                        "case {}: expected the deployed configuration, got {} body {}",
                        row.case, reply.status, reply.body
                    );
                    assert_eq!(
                        reply.content(),
                        CONTENT.to_vec(),
                        "case {}: expected the deployed bytes, got {:?}",
                        row.case,
                        String::from_utf8_lossy(&reply.content())
                    );
                    assert_eq!(
                        reply.text("versionLabel"),
                        "v1",
                        "case {}: expected the deployed version's label, got {}",
                        row.case,
                        reply.body
                    );
                }
                None => {
                    let problem = &reply.body["errors"][0]["semanticError"]["problem"];
                    assert_eq!(
                        *problem,
                        json!("FLAG_UNREADABLE"),
                        "case {}: a flag read of a served freeform configuration is not a \
                         missing resource, got {}",
                        row.case,
                        reply.body
                    );
                }
            }
        }
    }
}

/// RULE: the refusal reports the records, not the identifiers — the same request that was
/// refused for a missing deployment is served once a deployment reaches that environment.
#[tokio::test]
async fn an_environment_refused_for_its_deployment_is_served_once_one_reaches_it() {
    let emulator = Emulator::new();
    seed_appconfig(&emulator);
    let key = CacheKey::new(APPLICATION, IDLE_ENVIRONMENT, PROFILE);

    let refused = emulator.get_configuration(&key).await;
    assert_refused(
        "before any deployment",
        "GetConfiguration",
        &refused,
        DEPLOYMENT_RESOURCE,
    );

    deploy_into(&emulator, IDLE_ENVIRONMENT);

    let served = emulator.get_configuration(&key).await;
    assert_eq!(
        served.status, 200,
        "after deploying, the same request must be served, got {} body {}",
        served.status, served.body
    );
    assert_eq!(
        served.content(),
        CONTENT.to_vec(),
        "after deploying, the deployed bytes must be served, got {:?}",
        String::from_utf8_lossy(&served.content())
    );
}
