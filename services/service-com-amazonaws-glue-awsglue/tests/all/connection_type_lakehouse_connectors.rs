// SPDX-License-Identifier: CC0-1.0

//! The LAKEHOUSE and TABLE-CATALOG connectors, as the connection-type catalog publishes them.
//!
//! The rule under test: `DescribeConnectionType` is a read of the catalog of connectors the
//! SERVICE PUBLISHES, so every connector it publishes is answered HTTP 200 with that
//! connector's own published document — its identity, its capabilities, the descriptors of its
//! properties, its options, its placement and its authentication — and only a name the catalog
//! publishes no connector under is refused. A connector is not published by the shape of its
//! name: a read of a warehouse, of a table catalog read over the Iceberg REST protocol and of
//! a store published long before them is answered the same way, and each answers its own data.
//!
//! The suites are TABLES whose rows differ along what the rule generalises over: which product
//! the connector reaches (a lakehouse warehouse, four table catalogs, two relational engines,
//! a SaaS query API, a store the catalog published before any of them), which credentials it
//! takes (an authorization server's, a vendor token's, an account's own, the caller's IAM
//! identity) and how many of them, and whether this service maintains and documents the
//! connector or the source's own vendor publishes it. The catalog is read back through the
//! service's own reads — the document from `DescribeConnectionType`, the entry set from
//! `ListConnectionTypes` — and never out of the crate's own tables.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok};

/// One row: a connector the catalog publishes, the product name it is published under, the
/// vendor id its connector is published as, the category it is filed in, and the
/// authentication types a connection of it may be created with, in the order the catalog
/// publishes them.
struct ConnectorRow {
    /// The type read, which names the case of every assertion the row makes.
    connection_type: &'static str,
    /// The name the catalog displays the product under.
    display_name: &'static str,
    /// The vendor id the connector is published under: this service's own where it maintains
    /// the connector, and the id the connector is published as where its own vendor does.
    vendor: &'static str,
    /// The category token the type is filed under.
    category: &'static str,
    /// The authentication types published for it.
    authentication_types: &'static [&'static str],
}

/// The vendor id the catalog publishes for a connector THIS SERVICE maintains, which is also
/// what decides whether the type publishes an address in this service's own documentation.
const VENDOR_SELF: &str = "AWS";

/// The connectors this suite reads: the warehouse reached through its vendor's authorization
/// server, the four table catalogs read over the Iceberg REST protocol, the two relational
/// engines, the SaaS query API published under its own vendor id — and `MYSQL`, a store the
/// catalog published long before any of them, so the table spans the class rather than one
/// batch of rows.
const CONNECTORS: &[ConnectorRow] = &[
    ConnectorRow {
        connection_type: "DATABRICKS",
        display_name: "Databricks",
        vendor: VENDOR_SELF,
        category: "DATABASE",
        authentication_types: &["OAUTH2"],
    },
    ConnectorRow {
        connection_type: "DATABRICKSICEBERGRESTCATALOG",
        display_name: "Databricks Iceberg REST Catalog",
        vendor: VENDOR_SELF,
        category: "DATABASE",
        authentication_types: &["OAUTH2", "CUSTOM"],
    },
    ConnectorRow {
        connection_type: "ICEBERGRESTCATALOG",
        display_name: "Iceberg REST Catalog",
        vendor: VENDOR_SELF,
        category: "DATABASE",
        authentication_types: &["OAUTH2", "CUSTOM"],
    },
    ConnectorRow {
        connection_type: "SNOWFLAKEICEBERGRESTCATALOG",
        display_name: "Snowflake Iceberg REST Catalog",
        vendor: VENDOR_SELF,
        category: "DATABASE",
        authentication_types: &["OAUTH2", "CUSTOM"],
    },
    ConnectorRow {
        connection_type: "WORKDAYICEBERGRESTCATALOG",
        display_name: "Workday Iceberg REST Catalog",
        vendor: VENDOR_SELF,
        category: "DATABASE",
        authentication_types: &["OAUTH2"],
    },
    ConnectorRow {
        connection_type: "SNOWFLAKE",
        display_name: "Snowflake",
        vendor: VENDOR_SELF,
        category: "DATABASE",
        // The warehouse is reached with the KEY PAIR of one of its users, through the vendor's
        // authorization server, or with an account of the warehouse itself, in the order its
        // own row publishes them.
        authentication_types: &["CUSTOM", "OAUTH2", "BASIC"],
    },
    ConnectorRow {
        connection_type: "REDSHIFT",
        display_name: "Amazon Redshift",
        vendor: VENDOR_SELF,
        category: "DATABASE",
        authentication_types: &["BASIC", "IAM"],
    },
    ConnectorRow {
        connection_type: "WORKDAYLDQ",
        display_name: "Workday Lightweight Data Query",
        vendor: "WORKDAYLDQ",
        category: "SAAS",
        authentication_types: &["OAUTH2"],
    },
    ConnectorRow {
        connection_type: "MYSQL",
        display_name: "MySQL",
        vendor: VENDOR_SELF,
        category: "DATABASE",
        authentication_types: &["BASIC"],
    },
];

/// The members a read of ONE connection type answers for every connector the catalog
/// publishes: the type's identity and publication, what it supports, and the descriptors of
/// everything a connection of it is configured with.
const PUBLISHED_MEMBERS: &[&str] = &[
    "ConnectionType",
    "Description",
    "DisplayName",
    "Vendor",
    "Categories",
    "Capabilities",
    "LogoUrl",
    "ConnectionProperties",
    "ConnectionOptions",
    "PhysicalConnectionRequirements",
    "AuthenticationConfiguration",
    "ComputeEnvironmentConfigurations",
];

/// A read of one connection type, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// The values a property admits, in the order the descriptor publishes them.
fn admitted(descriptor: &Value) -> Vec<String> {
    descriptor["AllowedValues"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .filter_map(|value| value["Value"].as_str().map(str::to_string))
        .collect()
}

/// A read of each connector the catalog publishes is answered with that connector's own
/// document: every published member is there, the identity is the one the catalog records for
/// THAT type, and the authentication types its capabilities publish are the ones its
/// authentication configuration admits.
#[tokio::test]
async fn a_read_of_a_published_connector_answers_its_own_document() {
    let router = emulator();

    for row in CONNECTORS {
        let case = row.connection_type;
        let read = describe(&router, case).await;

        for member in PUBLISHED_MEMBERS {
            assert!(
                read.get(member).is_some_and(|value| !value.is_null()),
                "case {case}: a read of a published connector answers {member}, got {read}"
            );
        }
        assert_eq!(
            read["ConnectionType"].as_str(),
            Some(case),
            "case {case}: the answer names the type it was asked about, got {read}"
        );
        assert_eq!(
            read["DisplayName"].as_str(),
            Some(row.display_name),
            "case {case}: expected the published product name {:?}, got {read}",
            row.display_name
        );
        assert_eq!(
            read["Vendor"].as_str(),
            Some(row.vendor),
            "case {case}: expected the vendor id {:?}, got {read}",
            row.vendor
        );
        assert_eq!(
            read["Categories"]
                .as_array()
                .map(|categories| categories.iter().filter_map(Value::as_str).collect()),
            Some(vec![row.category]),
            "case {case}: expected the category {:?}, got {}",
            row.category,
            read["Categories"]
        );
        assert!(
            read["Description"]
                .as_str()
                .is_some_and(|description| description.contains(row.display_name)),
            "case {case}: the catalog describes the product it publishes, got {}",
            read["Description"]
        );
        // The logo leads back to this emulator, which is the only host a URL it answers
        // resolves to.
        assert!(
            read["LogoUrl"]
                .as_str()
                .is_some_and(|logo| logo.contains("/connection-types/")),
            "case {case}: the logo is published on this emulator's own endpoint, got {}",
            read["LogoUrl"]
        );
        // The service documents the connectors it maintains and publishes no address of its
        // own for one the source's vendor publishes.
        assert_eq!(
            read["DocumentationUrl"].as_str().is_some(),
            row.vendor == VENDOR_SELF,
            "case {case}: the documentation address is published exactly for a connector this \
             service maintains, got {}",
            read["DocumentationUrl"]
        );

        let supported: Vec<&str> = read["Capabilities"]["SupportedAuthenticationTypes"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case}: the capabilities publish the authentication types, got {read}")
            })
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(
            supported, row.authentication_types,
            "case {case}: expected the published authentication types {:?}, got {supported:?}",
            row.authentication_types
        );
        // And what the capabilities publish is what the authentication configuration admits:
        // one set, reported twice.
        assert_eq!(
            admitted(&read["AuthenticationConfiguration"]["AuthenticationType"]),
            row.authentication_types
                .iter()
                .map(|kind| (*kind).to_string())
                .collect::<Vec<String>>(),
            "case {case}: the authentication configuration admits the types the capabilities \
             publish, got {}",
            read["AuthenticationConfiguration"]["AuthenticationType"]
        );
        // Every connector is published as usable from at least one compute environment, and
        // each of those carries a configuration of its own.
        let published_environments = read["Capabilities"]["SupportedComputeEnvironments"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let environments: Vec<&str> = published_environments
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(
            !environments.is_empty(),
            "case {case}: a published connector names the environments it is usable from, got \
             {read}"
        );
        for environment in environments {
            assert!(
                read["ComputeEnvironmentConfigurations"]
                    .get(environment)
                    .is_some(),
                "case {case}: every supported environment carries its configuration, got {}",
                read["ComputeEnvironmentConfigurations"]
            );
        }
    }
}

/// The catalog's own data per connector: a warehouse is reached on the port its engine listens
/// on and through the token endpoint its own workspace publishes, a table catalog names the
/// warehouse it serves and the key its bearer token is supplied under, and the account-keyed
/// SaaS product publishes the keys its provider addresses the account by. None of it follows
/// from the way the source is reached, which is why two rows reached the same way differ.
#[tokio::test]
async fn each_published_connector_answers_the_data_its_own_catalog_records() {
    let router = emulator();

    // The warehouse: the engine's own port as the value the create's `PORT` takes when none is
    // stated, and the token endpoint addressed on the workspace the create names.
    let warehouse = describe(&router, "DATABRICKS").await;
    assert_eq!(
        warehouse["ConnectionProperties"]["PORT"]["DefaultValue"].as_str(),
        Some("443"),
        "case DATABRICKS: the engine's own port is published as the default, got {}",
        warehouse["ConnectionProperties"]
    );
    assert!(
        warehouse["ConnectionProperties"]["HTTP_PATH"]["Required"]
            .as_bool()
            .unwrap_or_default(),
        "case DATABRICKS: the warehouse path is a property every create states, got {}",
        warehouse["ConnectionProperties"]
    );
    let token_url = &warehouse["AuthenticationConfiguration"]["OAuth2Properties"]["TokenUrl"];
    assert_eq!(
        token_url["Validations"][0]["Patterns"][0]
            .as_str()
            .map(|pattern| pattern.contains("oidc/v1/token")),
        Some(true),
        "case DATABRICKS: the token endpoint is the workspace's own, so the create writes it \
         and the catalog publishes the form a workspace's endpoint takes, got {token_url}"
    );

    // The relational engines reached the same way publish their own engines' ports.
    for (case, port) in [("REDSHIFT", "5439"), ("SNOWFLAKE", "443"), ("MYSQL", "3306")] {
        let read = describe(&router, case).await;
        assert_eq!(
            read["ConnectionProperties"]["PORT"]["DefaultValue"].as_str(),
            Some(port),
            "case {case}: expected the engine's own port {port:?}, got {}",
            read["ConnectionProperties"]
        );
    }

    // A table catalog: the warehouse it serves, and — for a catalog reached with a token of the
    // vendor's as well as through an authorization server — the key its own credential map is
    // keyed by.
    for case in [
        "ICEBERGRESTCATALOG",
        "DATABRICKSICEBERGRESTCATALOG",
        "SNOWFLAKEICEBERGRESTCATALOG",
        "WORKDAYICEBERGRESTCATALOG",
    ] {
        let read = describe(&router, case).await;
        assert!(
            read["ConnectionProperties"]["WAREHOUSE"]["Required"]
                .as_bool()
                .unwrap_or_default(),
            "case {case}: a table catalog names the warehouse it serves, got {}",
            read["ConnectionProperties"]
        );
        if case == "WORKDAYICEBERGRESTCATALOG" {
            // This one is reached through the catalog server's own token exchange alone, which
            // is called with the credential and the realm in the headers it posts — each a
            // value the SERVICE fills in for that exchange and the caller only reads, so each
            // is published as read-only, carrying the stand-in the catalog records for it, and
            // as a value no later update rewrites.
            let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
            for key in ["Authorization", "Polaris-Realm"] {
                let descriptor = &oauth2[key];
                assert_eq!(
                    descriptor["PropertyType"].as_str(),
                    Some("READ_ONLY"),
                    "case {case}: {key} is published as READ_ONLY, got {descriptor}"
                );
                assert_eq!(
                    descriptor["PropertyLocation"].as_str(),
                    Some("HEADER"),
                    "case {case}: {key} travels in a header of the token exchange, got \
                     {descriptor}"
                );
                assert_eq!(
                    descriptor["Updatable"].as_bool(),
                    Some(false),
                    "case {case}: {key} is not rewritten by a later update, got {descriptor}"
                );
            }
            continue;
        }
        let credentials = &read["AuthenticationConfiguration"]["CustomAuthenticationProperties"]
            ["BEARER_TOKEN"];
        assert_eq!(
            credentials["PropertyType"].as_str(),
            Some("SECRET"),
            "case {case}: the bearer token is published as a credential, got {}",
            read["AuthenticationConfiguration"]["CustomAuthenticationProperties"]
        );
    }

    // The marketing product whose provider addresses the account by its own id: both keys are
    // published, in the positions the catalog presents them at.
    let account_keyed = describe(&router, "MARKETO").await;
    for (property, order) in [("MUNCHKIN_ID", 1), ("INSTANCE_URL", 2)] {
        let descriptor = &account_keyed["ConnectionProperties"][property];
        assert_eq!(
            descriptor["Name"].as_str(),
            Some(property),
            "case MARKETO: expected the published property {property}, got {}",
            account_keyed["ConnectionProperties"]
        );
        assert_eq!(
            descriptor["Order"].as_i64(),
            Some(order),
            "case MARKETO: expected {property} at position {order}, got {descriptor}"
        );
    }
}

/// What a published endpoint answers about the value it takes: an address the catalog records
/// as the SERVICE's own to supply is answered as the value the property takes when a create
/// states none and with no form for a caller to match — there is nothing for a caller to
/// write. An endpoint the catalog publishes no address for is the tenant's own, so the create
/// writes it and the form its value takes is published instead. WHICH of the two a connector's
/// endpoint is, is recorded per connector: an address served by the tenant's own instance is
/// written by the create even where the catalog publishes what it looks like, and so is one a
/// connector's own row matches against the form that single address takes.
#[tokio::test]
async fn a_published_endpoint_answers_the_form_its_value_takes() {
    let router = emulator();

    // (the type, the endpoint member, whether the catalog publishes an address for it, whether
    // it writes that address out in full, whether the connector's row records a form for it)
    let rows = [
        ("ZOOM", "AuthorizationCodeUrl", true, true, true),
        ("ZOOM", "TokenUrl", true, true, true),
        ("HUBSPOT", "AuthorizationCodeUrl", true, true, false),
        (
            "SALESFORCEMARKETINGCLOUD",
            "AuthorizationCodeUrl",
            true,
            false,
            false,
        ),
        // The endpoints the catalog publishes no address for: the workspace's own and the
        // subscription's own, each written by the create and matched against the form the
        // connector's catalog records for it.
        ("DATABRICKS", "TokenUrl", false, false, true),
        ("MARKETO", "TokenUrl", false, false, true),
    ];
    for (connection_type, member, published, written_out, records_a_form) in rows {
        let case = format!("{connection_type} {member}");
        let read = describe(&router, connection_type).await;
        let descriptor = &read["AuthenticationConfiguration"]["OAuth2Properties"][member];
        let validations = descriptor["Validations"].as_array().unwrap_or_else(|| {
            panic!("case {case}: every descriptor carries its validations, got {descriptor}")
        });
        if published {
            let default_value = descriptor["DefaultValue"].as_str().unwrap_or_else(|| {
                panic!("case {case}: the connector publishes the address, got {descriptor}")
            });
            assert_eq!(
                !default_value.contains('{'),
                written_out,
                "case {case}: expected the address to be written out in full: {written_out}, got \
                 {default_value:?}"
            );
        }
        if !records_a_form {
            assert!(
                validations.is_empty(),
                "case {case}: a row that records no form for the address publishes none, got \
                 {descriptor}"
            );
            continue;
        }
        assert_eq!(
            validations.len(),
            1,
            "case {case}: an address the create writes carries the form such an address takes, \
             got {descriptor}"
        );
        assert_eq!(
            validations[0]["ValidationType"].as_str(),
            Some("REGEX"),
            "case {case}: a published form is a pattern the value is matched against, got \
             {descriptor}"
        );
        let pattern = validations[0]["Patterns"][0].as_str().unwrap_or_else(|| {
            panic!("case {case}: a published form states its pattern, got {descriptor}")
        });
        regex::Regex::new(pattern).unwrap_or_else(|error| {
            panic!("case {case}: the published pattern must compile, got {pattern:?}: {error}")
        });
    }
}

/// Every connector the catalog publishes is carried by the LISTING of the connection types and
/// is a type a connection can be CREATED with: one catalog behind both reads and the create.
#[tokio::test]
async fn every_published_connector_is_listed_and_can_be_created_with() {
    let router = emulator();

    // The listing, read page by page: the catalog is wider than one page can be.
    let mut listed: Vec<String> = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut request = json!({ "MaxResults": 50 });
        if let Some(token) = next_token.as_ref() {
            request["NextToken"] = json!(token);
        }
        let page = ok(&router, "ListConnectionTypes", &request).await;
        for brief in page["ConnectionTypes"].as_array().unwrap_or(&Vec::new()) {
            if let Some(connection_type) = brief["ConnectionType"].as_str() {
                listed.push(connection_type.to_string());
            }
        }
        match page["NextToken"].as_str() {
            Some(token) => next_token = Some(token.to_string()),
            None => break,
        }
    }

    for row in CONNECTORS {
        let case = row.connection_type;
        assert!(
            listed.iter().any(|connection_type| connection_type == case),
            "case {case}: the listing must carry every connector the catalog publishes, got \
             {listed:?}"
        );

        // And a create may name it: the type resolves against the catalog, so a connection of
        // it is stored rather than refused on a value set. The create states no credentials, so
        // this suite needs nothing mounted beside Glue.
        let name = format!("created-{}", case.to_lowercase());
        let created = ok(
            &router,
            "CreateConnection",
            &json!({
                "ConnectionInput": {
                    "Name": name,
                    "ConnectionType": case,
                    "ConnectionProperties": {},
                }
            }),
        )
        .await;
        assert_eq!(
            created["CreateConnectionStatus"].as_str(),
            Some("READY"),
            "case {case}: the create must report the status the stored connection carries, got \
             {created}"
        );
        let read = ok(&router, "GetConnection", &json!({ "Name": name })).await;
        assert_eq!(
            read["Connection"]["ConnectionType"].as_str(),
            Some(case),
            "case {case}: the stored connection must be of the type the create named, got {read}"
        );
    }
}

/// And only a name the catalog publishes NO connector under is refused — worded for the
/// namespace the name was resolved in, which is what decides which absence the refusal states.
#[tokio::test]
async fn a_name_no_connector_is_published_under_is_refused() {
    let router = emulator();

    // (the case, the name read, the sentence the refusal carries)
    let rows = [
        (
            "a name the catalog publishes nothing under",
            "LAKEHOUSE",
            "The connection type is not available.",
        ),
        (
            "a product named as its own vendor writes it",
            "Databricks",
            "The connection type is not available.",
        ),
        (
            "a name in this account's own registry that holds no record",
            "REST-TABLECATALOG",
            "The connection type does not exist.",
        ),
    ];
    for (case, connection_type, sentence) in rows {
        let (status, body) = call(
            &router,
            "DescribeConnectionType",
            &json!({ "ConnectionType": connection_type }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a name no connector is published under is refused, got {status} \
             {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case:?}: expected the modelled refusal, got {}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            sentence,
            "case {case:?}: expected the refusal worded for the namespace the name was resolved \
             in, got {body}"
        );
    }
}
