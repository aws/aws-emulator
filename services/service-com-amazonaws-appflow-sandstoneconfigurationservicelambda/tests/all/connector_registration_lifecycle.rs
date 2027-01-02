// SPDX-License-Identifier: CC0-1.0

//! `UpdateConnectorRegistration` and `UnregisterConnector`, end to end over HTTP — the rest of
//! a custom connector registration's life after `RegisterConnector` stored it
//! (`connector_registration.rs` covers that call).
//!
//! RULE: a custom connector registration is addressed by its `connectorLabel` for its whole
//! life — "the name is unique for each `ConnectorRegistration` in your Amazon Web Services
//! account" — so `UpdateConnectorRegistration` re-points the registration held under the label
//! it names, leaving everything that call does not carry exactly as the register recorded it
//! (the instant and the principal included, which is why the ARN it answers is the one the
//! register answered), and `UnregisterConnector` takes that registration away, after which the
//! label resolves to nothing. A label the account holds no registration under is that one
//! absence for both calls (`ResourceNotFoundException`, HTTP 404 —
//! `smithy_query(query="operation", operation="UpdateConnectorRegistration,
//! UnregisterConnector")`), each worded the way AppFlow words it for that operation, and an
//! unforced unregister of a connector a connector profile is an
//! instance of is the modelled `ConflictException` (HTTP 409), since `forceDelete` "indicates
//! whether Amazon AppFlow should unregister the connector, even if it is currently in use in
//! one or more connector profiles".
//!
//! The rows of the update table differ along what the rule generalises over: WHICH members the
//! call carries (a new description alone, a new Lambda alone, both at once, neither), and the
//! character classes `ConnectorLabel` admits in the label addressing it. Every case is asserted
//! through a READ (`DescribeConnector`), so what is checked is what a client sees rather than
//! what the store holds.
//!
//! The harness (`call`, `Answer`) is the one `flow_lifecycle` drives the service with, so these
//! cases reach the service exactly the way a client does.

use serde_json::{json, Value};
use service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::ops::types::ConnectorProfileProperties;
use service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::state::{
    connector_profile_arn, connector_profile_credentials_secret_name,
    connector_with_label_does_not_exist, new_credentials_secret_id, no_connector_with_label,
    registered_connector_is_in_use, service_state, ConnectorProfileRecord, CONNECTOR_TYPE_CUSTOM,
    CONNECTOR_TYPE_CUSTOM_TOKEN, DESIRED_RESOURCE_ABSENT, MANAGED_CONNECTOR_OWNER,
};
use smithy_server_runtime::MultiServiceRouter;

use super::flow_lifecycle::{appflow, appflow_with_engine, call, Answer, ACCOUNT, REGION};

/// The HTTP bindings of the operations under test and of the read every case is checked
/// through (`smithy_query(query="operation", operation="RegisterConnector,
/// UpdateConnectorRegistration,UnregisterConnector,DescribeConnector,ListConnectors")`: POST,
/// each on its own URI).
const REGISTER_CONNECTOR: &str = "/register-connector";
const UPDATE_CONNECTOR_REGISTRATION: &str = "/update-connector-registration";
const UNREGISTER_CONNECTOR: &str = "/unregister-connector";
const DESCRIBE_CONNECTOR: &str = "/describe-connector";
const LIST_CONNECTORS: &str = "/list-connectors";

/// The one provisioning type the model declares
/// (`smithy_query(query="shape", shape="ConnectorProvisioningType")`: `LAMBDA`).
const LAMBDA: &str = "LAMBDA";

/// One row of the update table: the registration as it is REGISTERED, and what the update that
/// follows carries.
#[derive(Debug)]
struct Update {
    /// What this row is about, named in every assertion it makes.
    case: &'static str,
    /// The label the registration is held under, and the handle the update addresses it by. The
    /// rows differ in the characters `ConnectorLabel` admits
    /// (`smithy_query(query="shape", shape="ConnectorLabel")`: `^[a-zA-Z0-9][\w!@#.-]+$`).
    label: &'static str,
    /// The description the REGISTER stated.
    registered_description: &'static str,
    /// The Lambda the REGISTER named as the connector.
    registered_lambda: &'static str,
    /// The description the UPDATE states, or `None` for a call that carries none — which leaves
    /// the registered one in force.
    updated_description: Option<&'static str>,
    /// The Lambda the UPDATE re-points the connector at, or `None` for a call that carries no
    /// provisioning configuration at all.
    updated_lambda: Option<&'static str>,
}

/// One row per class an update falls into: both members at once, each one on its own, and
/// neither — over labels spanning the character classes the label pattern admits.
const UPDATES: &[Update] = &[
    Update {
        case: "a new description and a new lambda at once",
        label: "AcmeCrm",
        registered_description: "The Acme CRM application",
        registered_lambda: "arn:aws:lambda:us-east-1:000000000000:function:acme-crm-connector",
        updated_description: Some("The Acme CRM application release two"),
        updated_lambda: Some("arn:aws:lambda:us-east-1:000000000000:function:acme-crm-v2"),
    },
    Update {
        case: "a new lambda alone, leaving the description in force",
        label: "BetaWarehouse",
        registered_description: "Loads the beta warehouse",
        registered_lambda: "arn:aws:lambda:us-east-1:000000000000:function:beta-warehouse",
        updated_description: None,
        updated_lambda: Some("arn:aws:lambda:eu-west-1:123456789012:function:beta-warehouse-eu"),
    },
    Update {
        case: "a new description alone, leaving the lambda in force",
        label: "Gamma.Archive-9",
        registered_description: "Archives records to cold storage",
        registered_lambda: "arn:aws:lambda:us-east-1:000000000000:function:gamma-archive",
        updated_description: Some("Archives records to colder storage"),
        updated_lambda: None,
    },
    Update {
        case: "neither member, so the registration stands as it was",
        label: "Delta_Sink#1",
        registered_description: "Writes orders into the delta sink",
        registered_lambda: "arn:aws:lambda:us-east-1:000000000000:function:delta-sink",
        updated_description: None,
        updated_lambda: None,
    },
];

/// The description the update leaves in force on `row`: the one it states, or the registered
/// one when it states none.
fn expected_description(row: &Update) -> &'static str {
    row.updated_description.unwrap_or(row.registered_description)
}

/// The Lambda the update leaves the connector deployed as: the one it names, or the registered
/// one when it names none.
fn expected_lambda(row: &Update) -> &'static str {
    row.updated_lambda.unwrap_or(row.registered_lambda)
}

/// The ARN a registration under `label` reports:
/// `arn:aws:appflow:<region>:<account>:connector/<connectorLabel>`.
fn expected_arn(label: &str) -> String {
    format!("arn:aws:appflow:{REGION}:{ACCOUNT}:connector/{label}")
}

/// What `DescribeConnector` answers for `label` — the one read every case here is checked
/// through.
async fn described(router: &MultiServiceRouter, label: &str) -> Answer {
    call(
        router,
        DESCRIBE_CONNECTOR,
        &json!({ "connectorType": CONNECTOR_TYPE_CUSTOM, "connectorLabel": label }),
    )
    .await
}

/// A string member of a configuration, or `None` when it is absent.
fn member<'a>(configuration: &'a Value, name: &str) -> Option<&'a str> {
    configuration.get(name).and_then(Value::as_str)
}

/// Register `row`'s connector, as a client deploying it does.
async fn register(router: &MultiServiceRouter, row: &Update) -> Answer {
    call(
        router,
        REGISTER_CONNECTOR,
        &json!({
            "connectorLabel": row.label,
            "description": row.registered_description,
            "connectorProvisioningType": LAMBDA,
            "connectorProvisioningConfig": {
                "lambda": { "lambdaArn": row.registered_lambda },
            },
        }),
    )
    .await
}

/// The body `row`'s update carries: only the members that row states.
fn update_body(row: &Update) -> Value {
    let mut body = json!({ "connectorLabel": row.label });
    if let Some(description) = row.updated_description {
        body["description"] = json!(description);
    }
    if let Some(lambda_arn) = row.updated_lambda {
        body["connectorProvisioningConfig"] = json!({ "lambda": { "lambdaArn": lambda_arn } });
    }
    body
}

/// An update re-points the registration its label addresses, answers the ARN that label makes,
/// and leaves every member it does not carry — the instant and the principal the register
/// recorded included — exactly as it was.
#[tokio::test]
async fn an_update_re_points_the_registration_its_label_addresses() {
    let router = appflow();

    for row in UPDATES {
        let case = row.case;
        let registered = register(&router, row).await;
        assert!(
            registered.is_ok(),
            "case {case:?}: expected the register to be served, got {registered:?}"
        );
        let before = described(&router, row.label).await;
        let registered_at = before
            .get("connectorConfiguration")
            .get("registeredAt")
            .cloned();
        let registered_by = before
            .get("connectorConfiguration")
            .get("registeredBy")
            .cloned();

        let updated = call(&router, UPDATE_CONNECTOR_REGISTRATION, &update_body(row)).await;
        assert!(
            updated.is_ok(),
            "case {case:?}: expected HTTP 200 from the update, got {updated:?}"
        );
        assert_eq!(
            updated.string("connectorArn"),
            expected_arn(row.label),
            "case {case:?}: expected the update to answer the ARN the label makes, got {:?}",
            updated.string("connectorArn")
        );

        // Read back through the operation that reads ONE registration, so the values can only
        // have come from the store: the call that writes is not the call that reads.
        let after = described(&router, row.label).await;
        assert!(
            after.is_ok(),
            "case {case:?}: expected the updated registration to be described, got {after:?}"
        );
        let reported = after.get("connectorConfiguration").clone();
        assert_eq!(
            member(&reported, "connectorDescription"),
            Some(expected_description(row)),
            "case {case:?}: expected the description in force, got {reported:?}"
        );
        assert_eq!(
            reported.get("connectorProvisioningConfig"),
            Some(&json!({ "lambda": { "lambdaArn": expected_lambda(row) } })),
            "case {case:?}: expected the lambda in force, got {reported:?}"
        );
        // The label identifies the registration rather than being changed by the update, and
        // the provisioning type, the instant and the principal are no part of what this call
        // carries — so every one of them stands as the register left it.
        assert_eq!(
            (
                member(&reported, "connectorLabel"),
                member(&reported, "connectorType"),
                member(&reported, "connectorProvisioningType"),
                member(&reported, "connectorArn").map(str::to_string),
            ),
            (
                Some(row.label),
                Some(CONNECTOR_TYPE_CUSTOM_TOKEN),
                Some(LAMBDA),
                Some(expected_arn(row.label)),
            ),
            "case {case:?}: expected the registration's identity unchanged, got {reported:?}"
        );
        assert_eq!(
            (
                reported.get("registeredAt").cloned(),
                reported.get("registeredBy").cloned(),
            ),
            (registered_at.clone(), registered_by.clone()),
            "case {case:?}: expected the register's own record kept, got {reported:?}"
        );
    }
}

/// A retried update carrying the same `@idempotencyToken` is answered without applying it a
/// second time: the token "ensures that your UpdateConnectorRegistration request completes only
/// once".
#[tokio::test]
async fn a_repeated_client_token_applies_the_update_once() {
    let router = appflow();
    let row = &UPDATES[0];
    assert!(
        register(&router, row).await.is_ok(),
        "case {:?}: expected the register to be served",
        row.case
    );

    let mut body = update_body(row);
    body["clientToken"] = json!("a-token-this-account-retries");
    let first = call(&router, UPDATE_CONNECTOR_REGISTRATION, &body).await;
    assert!(
        first.is_ok(),
        "case \"the first update\": expected HTTP 200, got {first:?}"
    );

    // A retry that carries the token AND a different description changes nothing: the token
    // names the update already applied.
    let mut retried_body = body.clone();
    retried_body["description"] = json!("Something the retry would have said");
    let retried = call(&router, UPDATE_CONNECTOR_REGISTRATION, &retried_body).await;
    assert!(
        retried.is_ok(),
        "case \"the retried update\": expected HTTP 200, got {retried:?}"
    );
    let reported = described(&router, row.label)
        .await
        .get("connectorConfiguration")
        .clone();
    assert_eq!(
        member(&reported, "connectorDescription"),
        Some(expected_description(row)),
        "case \"the retried update\": expected the first update's description still in force, \
         got {reported:?}"
    );
}

/// An unregister takes the registration its label addresses away: the label resolves to nothing
/// afterwards, and only that registration is gone.
#[tokio::test]
async fn an_unregister_takes_the_registration_away() {
    let router = appflow();
    for row in UPDATES {
        assert!(
            register(&router, row).await.is_ok(),
            "case {:?}: expected the register to be served",
            row.case
        );
    }

    for row in UPDATES {
        let case = row.case;
        let unregistered = call(
            &router,
            UNREGISTER_CONNECTOR,
            &json!({ "connectorLabel": row.label }),
        )
        .await;
        assert!(
            unregistered.is_ok(),
            "case {case:?}: expected HTTP 200 from the unregister, got {unregistered:?}"
        );
        let gone = described(&router, row.label).await;
        assert_eq!(
            (gone.status, gone.error.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected the label to resolve to nothing, got {gone:?}"
        );
        assert_eq!(
            gone.string("message"),
            no_connector_with_label(row.label),
            "case {case:?}: refused with {:?}",
            gone.string("message")
        );
    }
}

/// Both calls refuse a label the account holds no registration under with the one absence —
/// a label nothing was ever registered under, and one an unregister has already taken away —
/// each stating it in the sentence AppFlow words for that operation.
#[tokio::test]
async fn a_label_that_resolves_to_nothing_is_refused_by_both_calls() {
    let router = appflow();
    let held = &UPDATES[0];
    assert!(
        register(&router, held).await.is_ok(),
        "expected the register to be served"
    );
    assert!(
        call(
            &router,
            UNREGISTER_CONNECTOR,
            &json!({ "connectorLabel": held.label }),
        )
        .await
        .is_ok(),
        "expected the unregister to be served"
    );

    // The rows differ in HOW the label misses: never registered, registered and taken away,
    // and differing from a held label only in case.
    let labels = [
        ("a label nothing was ever registered under", "NotRegistered"),
        ("a label an unregister took away", held.label),
        ("a label differing only in case", "acmecrm"),
    ];
    for (case, label) in labels {
        for uri in [UPDATE_CONNECTOR_REGISTRATION, UNREGISTER_CONNECTOR] {
            let answer = call(&router, uri, &json!({ "connectorLabel": label })).await;
            assert_eq!(
                (answer.status, answer.error.as_str()),
                (404, "ResourceNotFoundException"),
                "case {case:?} on {uri:?}: expected the absence, got {answer:?}"
            );
            // The absence is one; its WORDING is the operation's own — the update states
            // AppFlow's label-free sentence, the unregister the one that carries the label.
            let expected = if uri == UPDATE_CONNECTOR_REGISTRATION {
                DESIRED_RESOURCE_ABSENT.to_string()
            } else {
                connector_with_label_does_not_exist(label)
            };
            assert_eq!(
                answer.string("message"),
                expected,
                "case {case:?} on {uri:?}: refused with {:?}",
                answer.string("message")
            );
        }
    }
}

/// An UNFORCED unregister of a connector a connector profile is an instance of is the conflict,
/// naming the profile in the way; the forced one takes the registration away regardless.
#[tokio::test]
async fn an_unforced_unregister_of_a_connector_in_use_is_a_conflict() {
    let (router, engine) = appflow_with_engine();
    let row = &UPDATES[0];
    assert!(
        register(&router, row).await.is_ok(),
        "expected the register to be served"
    );

    // A profile that is an INSTANCE of the registered connector, seeded rather than created:
    // what decides this case is the profile naming the connector's label, and nothing else
    // about the profile is read here.
    const PROFILE: &str = "acme-crm-profile";
    let state = service_state(&*engine).expect("the AppFlow store is on this engine");
    let credentials_secret_id = new_credentials_secret_id();
    state.lock().connector_profiles.insert(
        PROFILE.to_string(),
        ConnectorProfileRecord {
            connector_profile_arn: connector_profile_arn(REGION, PROFILE),
            connector_profile_name: PROFILE.to_string(),
            connector_type: CONNECTOR_TYPE_CUSTOM.to_string(),
            connector_label: Some(row.label.to_string()),
            connection_mode: "Public".to_string(),
            credentials_arn: connector_profile_credentials_secret_name(&credentials_secret_id),
            connector_profile_properties: ConnectorProfileProperties::default(),
            connector_profile_credentials: None,
            kms_arn: String::new(),
            credentials_secret_id,
            client_token: None,
            last_update_client_token: None,
            created_at: std::time::SystemTime::now(),
            last_updated_at: std::time::SystemTime::now(),
        },
    );

    let refused = call(
        &router,
        UNREGISTER_CONNECTOR,
        &json!({ "connectorLabel": row.label }),
    )
    .await;
    assert_eq!(
        (refused.status, refused.error.as_str()),
        (409, "ConflictException"),
        "case \"the connector is in use\": expected the conflict, got {refused:?}"
    );
    assert_eq!(
        refused.string("message"),
        registered_connector_is_in_use(row.label, PROFILE),
        "case \"the connector is in use\": refused with {:?}",
        refused.string("message")
    );
    // Nothing the refused call asked for happened: the registration is still readable.
    assert!(
        described(&router, row.label).await.is_ok(),
        "case \"the connector is in use\": expected the registration to survive the refusal"
    );

    // The opt-in the refusal names takes it away.
    let forced = call(
        &router,
        UNREGISTER_CONNECTOR,
        &json!({ "connectorLabel": row.label, "forceDelete": true }),
    )
    .await;
    assert!(
        forced.is_ok(),
        "case \"the forced unregister\": expected HTTP 200, got {forced:?}"
    );
    assert_eq!(
        described(&router, row.label).await.status,
        404,
        "case \"the forced unregister\": expected the label to resolve to nothing"
    );
}

/// `ListConnectors` reports the registrations THIS ACCOUNT holds — ordered by the label they are
/// keyed under, after the catalog Amazon Web Services manages, which the account registered
/// nothing of — paged by `maxResults` with a cursor that resumes after the last connector
/// reported, and an unregistered connector drops out of it.
///
/// The rows differ along what the rule generalises over: the page size, from one connector per
/// page to the whole listing at once and the request that states none.
#[tokio::test]
async fn the_listing_pages_over_the_registrations_this_account_holds() {
    let router = appflow();
    for row in UPDATES {
        assert!(
            register(&router, row).await.is_ok(),
            "case {:?}: expected the register to be served",
            row.case
        );
    }
    let mut every_label: Vec<String> = UPDATES.iter().map(|row| row.label.to_string()).collect();
    every_label.sort();

    for page_size in [None, Some(1), Some(2), Some(UPDATES.len() as i64)] {
        let case = format!("maxResults {page_size:?}");
        let mut listed: Vec<String> = Vec::new();
        let mut next_token: Option<String> = None;
        // Follow the cursor to the end rather than assuming one page: the number of pages is
        // what the page size decides, and the listing is the concatenation of them.
        loop {
            let mut body = json!({});
            if let Some(page_size) = page_size {
                body["maxResults"] = json!(page_size);
            }
            if let Some(token) = &next_token {
                body["nextToken"] = json!(token);
            }
            let answer = call(&router, LIST_CONNECTORS, &body).await;
            assert!(
                answer.is_ok(),
                "case {case:?}: expected HTTP 200 from the listing, got {answer:?}"
            );
            let page = answer.get("connectors").as_array().cloned().unwrap_or_default();
            assert!(
                page_size.is_none_or(|size| page.len() as i64 <= size),
                "case {case:?}: expected no more than the page asked for, got {page:?}"
            );
            // Every reported connector is one of the two families: one this account REGISTERED,
            // or one Amazon Web Services publishes — which includes the connectors the provider
            // registered ITSELF, reported as registrations of the provider's. Only this
            // account's own registrations are collected here, because they are what its own
            // calls put in the listing.
            for detail in &page {
                let reported = member(detail, "connectorType");
                let the_providers = member(detail, "registeredBy") == Some(MANAGED_CONNECTOR_OWNER);
                assert!(
                    reported == Some(CONNECTOR_TYPE_CUSTOM)
                        || member(detail, "connectorOwner") == Some(MANAGED_CONNECTOR_OWNER),
                    "case {case:?}: expected a registration or a published connector, got \
                     {detail:?}"
                );
                if reported == Some(CONNECTOR_TYPE_CUSTOM) && !the_providers {
                    listed.extend(member(detail, "connectorLabel").map(str::to_string));
                }
            }
            match answer.get("nextToken").as_str() {
                Some(token) => next_token = Some(token.to_string()),
                None => break,
            }
        }
        assert_eq!(
            listed, every_label,
            "case {case:?}: expected every registration once, in label order"
        );
    }

    // What the listing reports follows the store: an unregistered connector is no longer in it.
    let gone = UPDATES[0].label;
    assert!(
        call(
            &router,
            UNREGISTER_CONNECTOR,
            &json!({ "connectorLabel": gone }),
        )
        .await
        .is_ok(),
        "expected the unregister to be served"
    );
    let answer = call(&router, LIST_CONNECTORS, &json!({})).await;
    let listed: Vec<String> = answer
        .get("connectors")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|detail| {
            member(detail, "connectorType") == Some(CONNECTOR_TYPE_CUSTOM)
                && member(detail, "registeredBy") != Some(MANAGED_CONNECTOR_OWNER)
        })
        .filter_map(|detail| member(detail, "connectorLabel").map(str::to_string))
        .collect();
    assert_eq!(
        listed,
        every_label
            .iter()
            .filter(|label| label.as_str() != gone)
            .cloned()
            .collect::<Vec<String>>(),
        "case \"after an unregister\": expected the listing to drop {gone:?}, got {listed:?}"
    );

    // A cursor this listing did not mint resolves to no position in it, so it is refused rather
    // than silently served from the beginning.
    let refused = call(
        &router,
        LIST_CONNECTORS,
        &json!({ "nextToken": "not-a-cursor-this-listing-issued" }),
    )
    .await;
    assert_eq!(
        (refused.status, refused.error.as_str()),
        (400, "ValidationException"),
        "case \"a foreign cursor\": expected the refusal, got {refused:?}"
    );
}
