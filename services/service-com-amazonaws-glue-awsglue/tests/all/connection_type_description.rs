// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `DescribeConnectionType`: the full set of options the service
//! serves for one connection type, and the refusal of a name that is no connection type.
//!
//! The rule under test: the connection types this service describes are exactly the types a
//! connection can be CREATED with — the values of the modelled `ConnectionType` enum, the
//! key space of `ConnectionInput$ConnectionType` — each described with the capabilities,
//! properties, options, authentication and compute-environment configuration of the way
//! that type reaches its data source; a name outside that set is refused with 400
//! `InvalidInputException`, and the read mutates nothing.
//!
//! Each suite is a table whose rows differ along what the rule generalises over: which
//! connection type is asked for (the first suite asks for EVERY type the model declares),
//! which way of reaching a source that type is (relational engine, generic JDBC URL,
//! document store, record stream, file transfer, an Amazon Web Services service, a VPC
//! path, a supplied connector, a REST source, a view validation), and — for the refusal —
//! the value, length, casing and character set of a name no connection type has.
//!
//! What the service publishes about one type as opposed to another — its data source and
//! the credentials it takes — is the subject of `connection_type_catalog`; the rows here
//! are about the way a type reaches its source.
//!
//! The enum value lists the suites read (`CONNECTION_TYPE_VALUES`,
//! `CONNECTION_PROPERTY_KEY_VALUES`, `AUTHENTICATION_TYPE_VALUES`, `DATA_OPERATION_VALUES`,
//! `COMPUTE_ENVIRONMENT_VALUES`, `PROPERTY_TYPE_VALUES`, `O_AUTH2_GRANT_TYPE_VALUES`) are
//! the model's own, generated into this crate's types from the Smithy model, so the suites
//! restate no catalogue of their own where the model already carries one.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::ops::types::{
    AUTHENTICATION_TYPE_VALUES, COMPUTE_ENVIRONMENT_VALUES, CONNECTION_PROPERTY_KEY_VALUES,
    CONNECTION_TYPE_VALUES, DATA_OPERATION_VALUES, O_AUTH2_GRANT_TYPE_VALUES,
    PROPERTY_TYPE_VALUES,
};
use service_com_amazonaws_glue_awsglue::state::{connector_profile, is_published_by_protocol};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok};

/// The wording a name in the CUSTOM namespace (one carrying the `REST-` prefix a registration
/// must name its type with) that this account holds no registration under is refused with: the
/// namespace is the account's own registry, so what it holds no record under does not exist.
const DOES_NOT_EXIST: &str = "The connection type does not exist.";

/// The wording a name outside that namespace, which the connectors the service SHIPS have no
/// entry for, is refused with: no connection type is published under it, whatever the account
/// registered. Neither sentence names any part of the request.
const NOT_AVAILABLE: &str = "The connection type is not available.";

/// The key a create of a REST-reached connection states the base address of the provider's API
/// under, which the catalog publishes rather than the modelled create enum.
const BASE_ADDRESS: &str = "URL";

/// The modelled `AuthenticationType` values in the order the MODEL declares them
/// (`smithy_query(query="shape", shape="AuthenticationType")` answers BASIC, OAUTH2, CUSTOM,
/// IAM) — the generated `AUTHENTICATION_TYPE_VALUES` carries the same values sorted, so the
/// declaration order is restated here, and it is the order a compute environment's
/// configuration publishes the types it supports in.
const DECLARED_AUTHENTICATION_TYPES: &[&str] = &["BASIC", "OAUTH2", "CUSTOM", "IAM"];

/// The keys of a response's map member, or an empty set when the member is absent — an
/// awsJson map with nothing in it and an absent map say the same thing.
///
/// Shared with `crate::connection_type_catalog`, which reads the same member of the same
/// response, so the two suites keep one reading of it.
pub(crate) fn map_keys(body: &Value, member: &str) -> BTreeSet<String> {
    body.get(member)
        .and_then(Value::as_object)
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

/// The strings of a response's list member, or an empty list when the member is absent.
fn list_of(body: &Value, member: &str) -> Vec<String> {
    body.get(member)
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .map(|value| value.as_str().unwrap_or("<not a string>").to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The names of the properties of a map member that the create MUST carry.
fn required_keys(body: &Value, member: &str) -> BTreeSet<String> {
    body.get(member)
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter(|(_, property)| property["Required"].as_bool() == Some(true))
                .map(|(key, _)| key.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// Ask for one connection type's options.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> (u16, Value) {
    call(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// Assert that every property of `member` is well formed: keyed by its own name, carrying
/// at least one of the modelled property types, and — where it narrows itself to some data
/// operations — naming only modelled operations.
///
/// `published_keys` is the keys the type's own connector publishes beside the modelled
/// `ConnectionPropertyKey` values: a catalog `PropertiesMap` is keyed by `PropertyName`, so a
/// connector addressing a tenant of its own product publishes its own key for it, while every
/// other key of a create is one the modelled enum declares.
fn assert_properties(
    case: &str,
    member: &str,
    body: &Value,
    keyed_by_enum: bool,
    published_keys: &BTreeSet<String>,
) {
    let Some(properties) = body.get(member).and_then(Value::as_object) else {
        return;
    };
    for (key, property) in properties {
        assert_eq!(
            property["Name"].as_str(),
            Some(key.as_str()),
            "case {case}: {member} must key each property by its own Name, got {property}"
        );
        if keyed_by_enum {
            assert!(
                CONNECTION_PROPERTY_KEY_VALUES.contains(&key.as_str())
                    || published_keys.contains(key),
                "case {case}: {member} must key properties by a modelled ConnectionPropertyKey \
                 or by a key the connector itself publishes, got {key:?}"
            );
        }
        let description = property["Description"].as_str().unwrap_or("");
        assert!(
            !description.is_empty(),
            "case {case}: {member} property {key:?} must describe itself, got {property}"
        );
        let property_types = list_of(property, "PropertyTypes");
        assert!(
            !property_types.is_empty(),
            "case {case}: {member} property {key:?} must state its PropertyTypes, got {property}"
        );
        for property_type in &property_types {
            assert!(
                PROPERTY_TYPE_VALUES.contains(&property_type.as_str()),
                "case {case}: {member} property {key:?} states PropertyType {property_type:?}, \
                 which the model does not declare"
            );
        }
        for scope in list_of(property, "DataOperationScopes") {
            assert!(
                DATA_OPERATION_VALUES.contains(&scope.as_str()),
                "case {case}: {member} property {key:?} is scoped to {scope:?}, which is no \
                 modelled DataOperation"
            );
        }
        if let Some(allowed) = property.get("AllowedValues").and_then(Value::as_array) {
            for value in allowed {
                assert!(
                    value["Value"].as_str().is_some_and(|value| !value.is_empty()),
                    "case {case}: {member} property {key:?} must state each allowed value, got \
                     {value}"
                );
            }
        }
    }
}

/// Assert everything that must hold of ANY connection type's description, whichever type it
/// is: it names itself, describes itself, states capabilities drawn from the modelled
/// enums, carries one configuration per compute environment it supports, and configures
/// exactly the authentication kinds it says it supports.
fn assert_description(connection_type: &str, body: &Value) {
    let case = connection_type;
    assert_eq!(
        body["ConnectionType"].as_str(),
        Some(connection_type),
        "case {case}: the description must name the type it was asked about, got {body}"
    );
    let description = body["Description"].as_str().unwrap_or("");
    // The keys this type's OWN connector publishes, which a catalog map may be keyed by
    // beside the modelled `ConnectionPropertyKey` values.
    let mut published_keys: BTreeSet<String> = connector_profile(connection_type)
        .map(|profile| {
            profile
                .connection_properties
                .iter()
                .map(|spec| spec.name.to_string())
                .collect()
        })
        .unwrap_or_default();
    // A connector the catalog publishes BY THE PROTOCOL it speaks is reached by CALLING the
    // provider's API, and the base address those calls go to is published under the catalog's own
    // key for it rather than under a key the modelled create enum declares.
    if is_published_by_protocol(connection_type) {
        published_keys.insert(BASE_ADDRESS.to_string());
    }
    assert!(
        !description.is_empty(),
        "case {case}: the description must say what the connection connects to, got {body}"
    );
    // `DescribeConnectionTypeResponse$Description` targets `Description`, length 0..1024
    // (from `smithy_query` on `DescribeConnectionType`).
    assert!(
        description.chars().count() <= 1024,
        "case {case}: Description must fit the modelled 1024 characters, got {} characters",
        description.chars().count()
    );

    let capabilities = body
        .get("Capabilities")
        .unwrap_or_else(|| panic!("case {case}: a description must state its Capabilities, got {body}"));
    let authentication_types = list_of(capabilities, "SupportedAuthenticationTypes");
    for value in &authentication_types {
        assert!(
            AUTHENTICATION_TYPE_VALUES.contains(&value.as_str()),
            "case {case}: SupportedAuthenticationTypes names {value:?}, which is no modelled \
             AuthenticationType"
        );
    }
    for value in list_of(capabilities, "SupportedDataOperations") {
        assert!(
            DATA_OPERATION_VALUES.contains(&value.as_str()),
            "case {case}: SupportedDataOperations names {value:?}, which is no modelled \
             DataOperation"
        );
    }
    let environments = list_of(capabilities, "SupportedComputeEnvironments");
    for value in &environments {
        assert!(
            COMPUTE_ENVIRONMENT_VALUES.contains(&value.as_str()),
            "case {case}: SupportedComputeEnvironments names {value:?}, which is no modelled \
             ComputeEnvironment"
        );
    }

    assert_properties(case, "ConnectionProperties", body, true, &published_keys);
    assert_properties(case, "ConnectionOptions", body, false, &published_keys);
    assert_properties(
        case,
        "PhysicalConnectionRequirements",
        body,
        false,
        &published_keys,
    );

    // Every connection may state where in a VPC it sits, so every type reports that
    // placement's descriptors — the members of the modelled `PhysicalConnectionRequirements`
    // structure (`smithy_query shape=PhysicalConnectionRequirements`).
    assert_eq!(
        map_keys(body, "PhysicalConnectionRequirements"),
        ["AvailabilityZone", "SecurityGroupIdList", "SubnetId"]
            .iter()
            .map(|key| (*key).to_string())
            .collect::<BTreeSet<String>>(),
        "case {case}: every description must report where in a VPC the connection sits, got \
         {body}"
    );

    // One configuration per environment the type supports, and no configuration for an
    // environment it does not — except for a connector the catalog publishes as a REST
    // INTEGRATION, which publishes no per-environment configuration at all, because what
    // reaches its source is the connector the service ships for the protocol rather than a
    // driver each runtime loads for the product.
    let published_by_protocol = is_published_by_protocol(connection_type);
    let configurations = map_keys(body, "ComputeEnvironmentConfigurations");
    let configured: BTreeSet<String> = if published_by_protocol {
        BTreeSet::new()
    } else {
        environments.iter().cloned().collect()
    };
    assert_eq!(
        configurations, configured,
        "case {case}: ComputeEnvironmentConfigurations must cover exactly the supported \
         compute environments, got {body}"
    );
    let options = map_keys(body, "ConnectionOptions");
    for environment in environments.iter().filter(|_| !published_by_protocol) {
        let configuration = &body["ComputeEnvironmentConfigurations"][environment];
        assert_eq!(
            configuration["ComputeEnvironment"].as_str(),
            Some(environment.as_str()),
            "case {case}: the {environment} configuration must name its own environment, got \
             {configuration}"
        );
        // The authentication a connection reached from ONE environment is created with is
        // recorded per connector and per environment — a driver that reaches the source one way
        // alone admits the one type that way takes — and is always a set of the ones the TYPE
        // itself is published with. Which set each connector records is pinned per connector
        // ([`crate::connection_type_federated_query_parameters`]). A configuration publishes that
        // set in the order the MODEL declares the `AuthenticationType` values
        // (`smithy_query(query="shape", shape="AuthenticationType")` answers BASIC, OAUTH2,
        // CUSTOM, IAM) rather than in the order the type's own catalog row lists them.
        let mut supported_there = connector_profile(connection_type)
            .and_then(|profile| profile.environment_profile(environment))
            .map_or_else(
                || authentication_types.clone(),
                |published| published.reported_authentication_types(&authentication_types),
            );
        supported_there.sort_by_key(|kind| {
            DECLARED_AUTHENTICATION_TYPES
                .iter()
                .position(|declared| declared == kind)
                .unwrap_or(DECLARED_AUTHENTICATION_TYPES.len())
        });
        assert_eq!(
            list_of(configuration, "SupportedAuthenticationTypes"),
            supported_there,
            "case {case}: the {environment} configuration must support the kinds that \
             environment's own driver takes, got {configuration}"
        );
        assert!(
            supported_there
                .iter()
                .all(|kind| authentication_types.contains(kind)),
            "case {case}: the {environment} configuration cannot support a kind the type is not \
             published with, got {configuration}"
        );
        // A compute environment carries the type's own options and, where the connector's
        // catalog records a configuration of that environment, the options the driver it
        // loads takes there beside them.
        let published_there: BTreeSet<String> = connector_profile(connection_type)
            .and_then(|profile| profile.environment_profile(environment))
            .into_iter()
            .flat_map(|published| {
                published
                    .connection_options
                    .iter()
                    .map(|spec| spec.name.to_string())
            })
            .collect();
        assert_eq!(
            map_keys(configuration, "ConnectionOptions"),
            options.union(&published_there).cloned().collect(),
            "case {case}: the {environment} configuration must carry the type's connection \
             options and the ones its own driver takes, got {configuration}"
        );
        assert_properties(
            &format!("{case} / {environment}"),
            "ConnectionOptions",
            configuration,
            false,
            &published_keys,
        );
    }

    // A type that authenticates somehow says HOW; a type that takes no credentials at all
    // reports no authentication configuration rather than an empty one.
    let authentication = body.get("AuthenticationConfiguration");
    if authentication_types.is_empty() {
        assert!(
            authentication.is_none(),
            "case {case}: a type that supports no authentication type must report no \
             AuthenticationConfiguration, got {body}"
        );
        assert!(
            !map_keys(body, "ConnectionProperties").contains("SECRET_ID"),
            "case {case}: a type with no credentials must not take a secret, got {body}"
        );
        return;
    }
    let authentication = authentication
        .unwrap_or_else(|| panic!("case {case}: a type with credentials must report how they are supplied, got {body}"));
    let allowed: Vec<String> = authentication["AuthenticationType"]["AllowedValues"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case}: the AuthenticationType property must state the kinds it admits, got {authentication}")
        })
        .iter()
        .map(|value| value["Value"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        allowed, authentication_types,
        "case {case}: the AuthenticationType property must admit exactly the supported \
         authentication types, got {authentication}"
    );

    for (kind, member) in [
        ("OAUTH2", "OAuth2Properties"),
        ("BASIC", "BasicAuthenticationProperties"),
        ("CUSTOM", "CustomAuthenticationProperties"),
    ] {
        let supported = authentication_types.iter().any(|value| value == kind);
        assert_eq!(
            authentication.get(member).is_some(),
            supported,
            "case {case}: {member} must be reported exactly when {kind} is supported, got \
             {authentication}"
        );
        assert_properties(case, member, authentication, false, &published_keys);
    }

    // Credentials that may live in Secrets Manager instead of on the connection are both a
    // property of the create and a member of the authentication configuration, so the two
    // can never disagree.
    assert_eq!(
        authentication.get("SecretArn").is_some(),
        map_keys(body, "ConnectionProperties").contains("SECRET_ID"),
        "case {case}: a secret-held credential must be reported both as SECRET_ID and as \
         SecretArn, got {body}"
    );

    if supports(&authentication_types, "OAUTH2") {
        let grant = &authentication["OAuth2Properties"]["OAuth2GrantType"];
        let grants: Vec<String> = grant["AllowedValues"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: the OAuth2 grant property must state the grants it admits, got {grant}"))
            .iter()
            .map(|value| value["Value"].as_str().unwrap_or_default().to_string())
            .collect();
        for value in &grants {
            assert!(
                O_AUTH2_GRANT_TYPE_VALUES.contains(&value.as_str()),
                "case {case}: the OAuth2 grant property admits {value:?}, which is no modelled \
                 OAuth2GrantType"
            );
        }
        assert!(
            !grants.is_empty(),
            "case {case}: the OAuth2 grant property must admit at least one grant, got {grant}"
        );
    }
}

/// Whether `kind` is one of the authentication types a description states.
fn supports(authentication_types: &[String], kind: &str) -> bool {
    authentication_types.iter().any(|value| value == kind)
}

/// EVERY connection type a connection can be created with is described, and every
/// description satisfies the invariants above.
///
/// The rows are the whole modelled `ConnectionType` enum
/// (`CONNECTION_TYPE_VALUES`), so the suite spans every connector kind the service serves
/// rather than the handful the families below are read through.
#[tokio::test]
async fn every_connection_type_a_connection_can_be_created_with_is_described() {
    let router = emulator();

    for connection_type in CONNECTION_TYPE_VALUES {
        let body = ok(
            &router,
            "DescribeConnectionType",
            &json!({ "ConnectionType": connection_type }),
        )
        .await;
        assert_description(connection_type, &body);
    }
}

/// One row of the family table below: a connection type and what the way it reaches its
/// source means for the description the service answers.
struct FamilyRow {
    /// The type asked about.
    connection_type: &'static str,
    /// The `ConnectionProperties` a create of it must carry.
    required_properties: &'static [&'static str],
    /// The authentication types it takes, in the order they are reported.
    authentication_types: &'static [&'static str],
    /// What a job may do with it, as its own catalog row publishes it.
    data_operations: &'static [&'static str],
    /// The compute environments that can use it, as its own catalog row publishes them.
    compute_environments: &'static [&'static str],
    /// Whether a create of it MUST state where in a VPC it sits, because it is nothing but
    /// that placement.
    placement_required: bool,
}

/// One row per way of reaching a data source, plus a second row of two of those ways.
const FAMILY_ROWS: &[FamilyRow] = &[
    FamilyRow {
        connection_type: "MYSQL",
        // The address of the engine and the database a job reads or writes, which are the
        // three keys this CONNECTOR's own catalog publishes as due of every create.
        required_properties: &["HOST", "PORT", "DATABASE"],
        authentication_types: &["BASIC"],
        data_operations: &["READ", "WRITE"],
        compute_environments: &["SPARK", "ATHENA"],
        placement_required: false,
    },
    FamilyRow {
        connection_type: "POSTGRESQL",
        required_properties: &["HOST", "PORT", "DATABASE"],
        // The engine runs a job's SQL as a database user of its own or as the identity the
        // caller's credentials speak for, which is the pair its own row records.
        authentication_types: &["BASIC", "IAM"],
        data_operations: &["READ", "WRITE"],
        compute_environments: &["SPARK", "ATHENA"],
        placement_required: false,
    },
    FamilyRow {
        connection_type: "JDBC",
        required_properties: &["JDBC_CONNECTION_URL"],
        authentication_types: &["BASIC"],
        data_operations: &["READ", "WRITE"],
        compute_environments: &["SPARK"],
        placement_required: false,
    },
    FamilyRow {
        connection_type: "MONGODB",
        required_properties: &["CONNECTION_URL"],
        authentication_types: &["BASIC"],
        data_operations: &["READ", "WRITE"],
        compute_environments: &["SPARK"],
        placement_required: false,
    },
    FamilyRow {
        connection_type: "KAFKA",
        required_properties: &["KAFKA_BOOTSTRAP_SERVERS"],
        authentication_types: &["BASIC", "CUSTOM", "IAM"],
        data_operations: &["READ", "WRITE"],
        compute_environments: &["SPARK"],
        placement_required: false,
    },
    FamilyRow {
        connection_type: "SFTP",
        required_properties: &["HOST"],
        authentication_types: &["BASIC"],
        data_operations: &["READ", "WRITE"],
        compute_environments: &["SPARK"],
        placement_required: false,
    },
    FamilyRow {
        connection_type: "DYNAMODB",
        required_properties: &[],
        authentication_types: &["IAM"],
        data_operations: &["READ", "WRITE"],
        // The catalog publishes this store for the Spark runtime and for a federated catalog,
        // which queries it through the connector the catalog ships for that environment.
        compute_environments: &["SPARK", "ATHENA"],
        placement_required: false,
    },
    FamilyRow {
        connection_type: "NETWORK",
        required_properties: &[],
        authentication_types: &[],
        data_operations: &[],
        compute_environments: &["SPARK"],
        placement_required: true,
    },
    FamilyRow {
        connection_type: "MARKETPLACE",
        required_properties: &["CONNECTOR_URL", "CONNECTOR_TYPE", "CONNECTOR_CLASS_NAME"],
        authentication_types: &["BASIC", "CUSTOM", "IAM"],
        data_operations: &["READ", "WRITE"],
        compute_environments: &["SPARK"],
        placement_required: false,
    },
    FamilyRow {
        connection_type: "SALESFORCE",
        // The family's own key for the base address of the source, and the two keys this
        // CONNECTOR publishes — the instance it reads and the environment that instance runs
        // in — which are the part of the row that follows the connector rather than the way
        // its source is reached.
        required_properties: &["ENDPOINT", "INSTANCE_URL", "SALESFORCE_ENVIRONMENT"],
        authentication_types: &["OAUTH2"],
        data_operations: &["READ"],
        // The catalog publishes the Spark connector Glue ships for this source, and no other
        // runtime.
        compute_environments: &["SPARK"],
        placement_required: false,
    },
    FamilyRow {
        connection_type: "HUBSPOT",
        required_properties: &["ENDPOINT"],
        authentication_types: &["OAUTH2"],
        data_operations: &["READ"],
        compute_environments: &["SPARK"],
        placement_required: false,
    },
    FamilyRow {
        connection_type: "VIEW_VALIDATION_ATHENA",
        required_properties: &[],
        authentication_types: &["IAM"],
        data_operations: &["READ"],
        compute_environments: &["ATHENA"],
        placement_required: false,
    },
    FamilyRow {
        connection_type: "VIEW_VALIDATION_REDSHIFT",
        required_properties: &[],
        authentication_types: &["BASIC", "IAM"],
        data_operations: &["READ"],
        compute_environments: &[],
        placement_required: false,
    },
];

/// What each WAY of reaching a data source is configured with, one row per family: the
/// properties a create of that type must carry and whether its physical placement is required,
/// beside the credentials, data operations and compute environments that type's own catalog row
/// publishes.
///
/// The rows name types the issue did not cite (`POSTGRESQL`, `HUBSPOT`, `SFTP`,
/// `VIEW_VALIDATION_ATHENA`, …) beside one per remaining family, and two rows of the same
/// family (`MYSQL`/`POSTGRESQL`, `SALESFORCE`/`HUBSPOT`) so the suite shows the
/// configuration follows the way the source is reached, over the keys each connector's own
/// catalog publishes for it.
#[tokio::test]
async fn each_connection_type_is_described_with_the_way_it_reaches_its_source() {
    let router = emulator();

    for row in FAMILY_ROWS {
        let connection_type = row.connection_type;
        let body = ok(
            &router,
            "DescribeConnectionType",
            &json!({ "ConnectionType": connection_type }),
        )
        .await;
        assert_description(connection_type, &body);

        assert_eq!(
            required_keys(&body, "ConnectionProperties"),
            row.required_properties
                .iter()
                .map(|key| (*key).to_string())
                .collect::<BTreeSet<String>>(),
            "case {connection_type}: the properties a create must carry, got {body}"
        );
        assert_eq!(
            list_of(&body["Capabilities"], "SupportedAuthenticationTypes"),
            row.authentication_types,
            "case {connection_type}: the credentials this type takes, got {body}"
        );
        assert_eq!(
            list_of(&body["Capabilities"], "SupportedDataOperations"),
            row.data_operations,
            "case {connection_type}: what a job may do with this type, got {body}"
        );
        assert_eq!(
            list_of(&body["Capabilities"], "SupportedComputeEnvironments"),
            row.compute_environments,
            "case {connection_type}: which compute environments use this type, got {body}"
        );
        // A VPC path is nothing BUT its placement, so every physical requirement of it is
        // required; a source that can also be reached over its own endpoint leaves them
        // optional.
        let required = required_keys(&body, "PhysicalConnectionRequirements");
        let expected = if row.placement_required {
            map_keys(&body, "PhysicalConnectionRequirements")
        } else {
            BTreeSet::new()
        };
        assert_eq!(
            required, expected,
            "case {connection_type}: the physical requirements a create must carry, got {body}"
        );
    }
}

/// A name that is no connection type the service serves is refused with 400
/// `InvalidInputException` and the sentence the namespace that name belongs to states an
/// absence with, however it is spelled — and the refusal is NOT answered for a name the
/// service does serve.
///
/// The rows differ along the axis the refusal generalises over: an unknown name of the
/// fixture's own shape, the lowercase and mixed-case spellings of types the service serves
/// (the modelled values are the uppercase ones), a served type with a trailing space, a
/// custom REST type nothing registered, a single character, and a name at the member's
/// documented 255-character ceiling (`DescribeConnectionTypeRequest$ConnectionType` targets
/// `NameString`, length 1..255, from `smithy_query` on `DescribeConnectionType`).
#[tokio::test]
async fn a_name_that_is_no_connection_type_is_refused() {
    let router = emulator();

    // (case, the name asked about, the wording the absence is stated with)
    let names = vec![
        (
            "unknown name".to_string(),
            "NOT_A_CONNECTION_TYPE".to_string(),
            NOT_AVAILABLE,
        ),
        ("lowercase spelling".to_string(), "mysql".to_string(), NOT_AVAILABLE),
        (
            "mixed case spelling".to_string(),
            "Salesforce".to_string(),
            NOT_AVAILABLE,
        ),
        ("trailing space".to_string(), "JDBC ".to_string(), NOT_AVAILABLE),
        (
            "unregistered custom REST type".to_string(),
            "REST-custom-source".to_string(),
            DOES_NOT_EXIST,
        ),
        // A name of one character can occur inside any ordinary English sentence, so the row
        // at the member's length floor is spelled with a character the service's own wording
        // does not use — what the row is about is the length, not the character.
        ("single character".to_string(), "Z".to_string(), NOT_AVAILABLE),
        ("at the 255 ceiling".to_string(), "T".repeat(255), NOT_AVAILABLE),
    ];

    for (case, name, expected) in &names {
        let (status, body) = describe(&router, name).await;
        assert_eq!(
            status, 400,
            "case {case:?} ({name:?}): expected 400, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case:?} ({name:?}): expected InvalidInputException, got {}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            *expected,
            "case {case:?} ({name:?}): expected Message {expected:?}, got {:?}",
            error_message(&body)
        );
        assert!(
            !error_message(&body).contains(name.as_str()),
            "case {case:?} ({name:?}): the refusal must not carry the requested name, got {:?}",
            error_message(&body)
        );
    }

    // The same read of a type the service DOES serve is answered, so the refusals above are
    // about the requested name alone.
    let served = ok(
        &router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": "MYSQL" }),
    )
    .await;
    assert_eq!(
        served["ConnectionType"].as_str(),
        Some("MYSQL"),
        "a served connection type must still be described, got {served}"
    );
}

/// Describing a connection type reports what the service itself ships, so the answer does
/// not depend on what this account holds and reading it leaves nothing changed: the same
/// read answers the same thing before and after a connection of that type is created, and
/// the connection created in between is still there afterwards.
#[tokio::test]
async fn describing_a_connection_type_changes_nothing_a_later_caller_sees() {
    let router = emulator();

    let before = ok(
        &router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": "POSTGRESQL" }),
    )
    .await;

    ok(
        &router,
        "CreateConnection",
        &json!({
            "ConnectionInput": {
                "Name": "lake-postgres",
                "ConnectionType": "POSTGRESQL",
                "ConnectionProperties": { "HOST": "db.internal", "PORT": "5432" },
            },
        }),
    )
    .await;

    for round in 1..=3 {
        let again = ok(
            &router,
            "DescribeConnectionType",
            &json!({ "ConnectionType": "POSTGRESQL" }),
        )
        .await;
        assert_eq!(
            again, before,
            "case round {round}: the description of a connection type must not change, got \
             {again}"
        );
    }

    let connection = ok(
        &router,
        "GetConnection",
        &json!({ "Name": "lake-postgres" }),
    )
    .await;
    assert_eq!(
        connection["Connection"]["ConnectionType"].as_str(),
        Some("POSTGRESQL"),
        "the connection created of that type must still be reported, got {connection}"
    );
}
