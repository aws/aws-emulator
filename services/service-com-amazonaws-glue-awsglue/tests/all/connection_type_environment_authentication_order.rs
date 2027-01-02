// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ORDER a `DescribeConnectionType` publishes the authentication types
//! of one COMPUTE ENVIRONMENT's configuration in.
//!
//! The rule under test: a compute environment's configuration publishes the authentication types
//! a connection reached from it may be created with as a set of the MODELLED
//! `AuthenticationType` values, in the order the MODEL declares them — `BASIC`, `OAUTH2`,
//! `CUSTOM`, `IAM` (`smithy_query(query="shape", shape="AuthenticationType")`) — whatever order
//! the connection type's own catalog row publishes them in. The order of that ROW is what the
//! type's `Capabilities` and the `AuthenticationType` descriptor's allowed values follow, so a
//! connector whose catalog leads with the mechanism its provider authenticates an account by
//! still reports the modelled order inside each of its environments, and the two orders are read
//! side by side here.
//!
//! The rows differ along what the rule generalises over: how many types the connection type is
//! published with (one, two, three), whether the row's own order already is the modelled one,
//! which modelled value the set begins with, which environment's configuration is read (`SPARK`,
//! `ATHENA`) and whether the set published there is the type's own or the one that environment's
//! row records for itself.
//!
//! The members read are the modelled ones
//! (`smithy_query(query="operation", operation="DescribeConnectionType")`,
//! `smithy_query(query="shape", shape="ComputeEnvironmentConfiguration,Capabilities")`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok};

/// The modelled `AuthenticationType` values in the order the model declares them, which is the
/// order every assertion below expects an environment's configuration to publish its own set in.
/// Source: `smithy_query(query="shape", shape="AuthenticationType")`, whose values are `BASIC`,
/// `OAUTH2`, `CUSTOM`, `IAM` in that order.
const DECLARED_AUTHENTICATION_TYPES: &[&str] = &["BASIC", "OAUTH2", "CUSTOM", "IAM"];

/// Read one connection type's published catalog, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// The values of one string-list member of `document`, or the empty list where it carries none.
fn list_of(document: &Value, member: &str) -> Vec<String> {
    document[member]
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// One environment of one connection type, the set that environment publishes, and the set the
/// TYPE itself is published with — the two read side by side, so a row states both the order the
/// configuration follows and the order the capabilities follow.
struct EnvironmentOrderRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The environment whose configuration is read.
    environment: &'static str,
    /// The types that environment's configuration publishes, in the order it publishes them.
    published_there: &'static [&'static str],
    /// The types the TYPE is published with, in the order its own catalog row lists them.
    published_by_the_type: &'static [&'static str],
}

/// One row per shape of the set a configuration publishes: a warehouse whose row leads with the
/// mechanism its provider authenticates a user by, a SaaS source whose row leads with its
/// provider's authorization server, a store reached three ways, a warehouse whose federated
/// query records a set of its own, an engine reached one way alone, and a store of this cloud
/// reached with the caller's own identity — the last modelled value, alone.
const ENVIRONMENT_ORDER_ROWS: &[EnvironmentOrderRow] = &[
    EnvironmentOrderRow {
        case: "the federated catalog of a warehouse whose row leads with its own key pair",
        connection_type: "SNOWFLAKE",
        environment: "ATHENA",
        published_there: &["BASIC", "OAUTH2", "CUSTOM"],
        published_by_the_type: &["CUSTOM", "OAUTH2", "BASIC"],
    },
    EnvironmentOrderRow {
        case: "the Spark runtime of that same warehouse",
        connection_type: "SNOWFLAKE",
        environment: "SPARK",
        published_there: &["BASIC", "OAUTH2", "CUSTOM"],
        published_by_the_type: &["CUSTOM", "OAUTH2", "BASIC"],
    },
    EnvironmentOrderRow {
        case: "a SaaS source whose row leads with the provider's authorization server",
        connection_type: "SERVICENOW",
        environment: "SPARK",
        published_there: &["BASIC", "OAUTH2"],
        published_by_the_type: &["OAUTH2", "BASIC"],
    },
    EnvironmentOrderRow {
        case: "a record stream reached three ways, whose row already is the modelled order",
        connection_type: "KAFKA",
        environment: "SPARK",
        published_there: &["BASIC", "CUSTOM", "IAM"],
        published_by_the_type: &["BASIC", "CUSTOM", "IAM"],
    },
    EnvironmentOrderRow {
        case: "a warehouse whose federated query records a set of its own",
        connection_type: "REDSHIFT",
        environment: "ATHENA",
        published_there: &["BASIC"],
        published_by_the_type: &["BASIC", "IAM"],
    },
    EnvironmentOrderRow {
        case: "the Spark runtime of that same warehouse, which reaches it either way",
        connection_type: "REDSHIFT",
        environment: "SPARK",
        published_there: &["BASIC", "IAM"],
        published_by_the_type: &["BASIC", "IAM"],
    },
    EnvironmentOrderRow {
        case: "an engine reached with an account of its own alone",
        connection_type: "MYSQL",
        environment: "ATHENA",
        published_there: &["BASIC"],
        published_by_the_type: &["BASIC"],
    },
    EnvironmentOrderRow {
        case: "a store of this cloud reached with the caller's own identity",
        connection_type: "TIMESTREAM",
        environment: "ATHENA",
        published_there: &["IAM"],
        published_by_the_type: &["IAM"],
    },
];

/// Every compute environment publishes the authentication types it admits in the order the model
/// declares the `AuthenticationType` values, while the TYPE's own capabilities keep the order its
/// catalog row lists them in.
#[tokio::test]
async fn a_compute_environment_publishes_its_authentication_types_in_the_modelled_order() {
    let router = emulator();

    for row in ENVIRONMENT_ORDER_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let configuration = &read["ComputeEnvironmentConfigurations"][row.environment];
        let published_there = list_of(configuration, "SupportedAuthenticationTypes");
        assert_eq!(
            published_there,
            row.published_there
                .iter()
                .map(|kind| (*kind).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected {:?} from {}/{}, got {published_there:?}",
            row.published_there,
            row.connection_type,
            row.environment
        );
        // The same set, read as an ORDER: every entry stands where the model declares it, which
        // is what makes the list above the modelled order rather than one spelling of it.
        let positions: Vec<usize> = published_there
            .iter()
            .map(|kind| {
                DECLARED_AUTHENTICATION_TYPES
                    .iter()
                    .position(|declared| declared == kind)
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: {kind:?} is no modelled AuthenticationType, got \
                             {published_there:?}"
                        )
                    })
            })
            .collect();
        assert!(
            positions.windows(2).all(|pair| pair[0] < pair[1]),
            "case {case:?}: the types must follow the modelled declaration order \
             {DECLARED_AUTHENTICATION_TYPES:?}, got {published_there:?}"
        );
        // Nothing an environment publishes is outside what the TYPE is published with.
        let published_by_the_type = list_of(&read["Capabilities"], "SupportedAuthenticationTypes");
        assert!(
            published_there
                .iter()
                .all(|kind| published_by_the_type.contains(kind)),
            "case {case:?}: {published_there:?} must be a set of the type's own \
             {published_by_the_type:?}"
        );
        // The ROW's own order is the one the capabilities keep, so the modelled order above is a
        // property of the environment's configuration alone.
        assert_eq!(
            published_by_the_type,
            row.published_by_the_type
                .iter()
                .map(|kind| (*kind).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: the capabilities keep the order this type's own catalog row lists, \
             expected {:?}, got {published_by_the_type:?}",
            row.published_by_the_type
        );
    }
}

/// The `AuthenticationType` descriptor's allowed values follow the type's own row as well, so the
/// modelled order inside a configuration never reaches the descriptor a client renders its
/// authentication choice from.
#[tokio::test]
async fn the_authentication_descriptor_keeps_the_order_the_catalog_row_lists() {
    let router = emulator();

    for row in ENVIRONMENT_ORDER_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = &read["AuthenticationConfiguration"]["AuthenticationType"];
        let Some(allowed) = descriptor["AllowedValues"].as_array() else {
            continue;
        };
        let values: Vec<String> = allowed
            .iter()
            .filter_map(|value| value["Value"].as_str().map(str::to_string))
            .collect();
        assert_eq!(
            values,
            row.published_by_the_type
                .iter()
                .map(|kind| (*kind).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: the descriptor admits the types in the order this type's own catalog \
             row lists them, expected {:?}, got {values:?}",
            row.published_by_the_type
        );
    }
}
