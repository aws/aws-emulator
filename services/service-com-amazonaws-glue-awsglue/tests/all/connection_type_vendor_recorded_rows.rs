// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ROW a `DescribeConnectionType` answers one connector from, read
//! over connectors whose rows disagree with each other.
//!
//! The rule under test: what a read of one connection type publishes about the way that
//! connection is authenticated and about the options a job passes it is recorded PER
//! connection type — the set of authentication types it admits AND the order they are
//! published in, which party supplies each endpoint of the provider's authorization exchange
//! and whether a create has to write it, the form each value the caller writes must take, the
//! prose of each credential key, the values and default of each option, and the grant every
//! conditional requirement of its credentials names. So a read of one type answers that type's
//! own row and never a template shared with the next type, and two types reached the same way
//! differ wherever their rows differ.
//!
//! The rows of each table differ along what the rule generalises over: the number of
//! authentication types a type admits and the order it publishes them in, who supplies an
//! endpoint of the exchange (the service publishing one address, the caller writing the
//! instance's own), whether a form is published for that endpoint, whether the connector
//! itself defines its credential keys, and whether the catalog records the versions of the
//! provider's API a job may read through.
//!
//! The members read (`AuthenticationConfiguration$AuthenticationType`, `$OAuth2Properties`,
//! `$BasicAuthenticationProperties`, `$CustomAuthenticationProperties`,
//! `Capabilities$SupportedAuthenticationTypes`, `ConnectionProperties`, `ConnectionOptions`)
//! and the per-property fields (`Required`, `PropertyTypes`, `Phase`, `DefaultValue`,
//! `AllowedValues`, `Validations`, `DataOperationScopes`, `ConditionallyRequired`) are the
//! modelled ones (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AuthConfiguration,Validation,AllowedValue")`).

use fancy_regex::Regex;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok, string_list};

/// Read one connection type's published catalog, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// The grant the condition of a credential names (`OAuth2Properties$OAuth2GrantType`).
const GRANT_CONDITION: &str = "OAuth2GrantType";

/// One connector's recorded row, as a read of it must answer: the authentication types it
/// admits in the order it publishes them, and the grant its own authorization flow obtains a
/// token by.
struct AuthenticationRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The authentication types the row records, in the order it publishes them.
    authentication_types: &'static [&'static str],
    /// The grant the row records, or `None` for a type that admits none of the OAuth2 grants
    /// at all.
    grant: Option<&'static str>,
}

/// The rows: the six connectors this suite was written for, plus two more whose rows publish
/// the same pair of authentication types in the OTHER order and a single type respectively, so
/// the order cannot be coming from the pair.
const AUTHENTICATION_ROWS: &[AuthenticationRow] = &[
    AuthenticationRow {
        case: "a vendor authorized through its own authorization server alone",
        connection_type: "SALESFORCE",
        authentication_types: &["OAUTH2"],
        grant: Some("AUTHORIZATION_CODE"),
    },
    AuthenticationRow {
        case: "a vendor that authorizes the client application rather than a user",
        connection_type: "SALESFORCECOMMERCECLOUD",
        authentication_types: &["OAUTH2"],
        grant: Some("CLIENT_CREDENTIALS"),
    },
    AuthenticationRow {
        case: "a vendor whose token endpoint each tenant serves itself",
        connection_type: "SALESFORCEMARKETINGCLOUD",
        authentication_types: &["OAUTH2"],
        grant: Some("CLIENT_CREDENTIALS"),
    },
    AuthenticationRow {
        case: "an application server publishing its authorization server before its own logon \
               mode",
        connection_type: "SAPODATA",
        authentication_types: &["OAUTH2", "CUSTOM"],
        grant: Some("AUTHORIZATION_CODE"),
    },
    AuthenticationRow {
        case: "a platform publishing its authorization server before the account's own \
               credentials",
        connection_type: "SERVICENOW",
        authentication_types: &["OAUTH2", "BASIC"],
        grant: Some("AUTHORIZATION_CODE"),
    },
    AuthenticationRow {
        case: "a store reached with a key pair the connector itself defines the keys of",
        connection_type: "WOOCOMMERCE",
        authentication_types: &["CUSTOM"],
        grant: None,
    },
    AuthenticationRow {
        case: "a warehouse publishing the KEY PAIR of one of its users FIRST, then its \
               vendor's authorization server and an account of the warehouse itself",
        connection_type: "SNOWFLAKE",
        authentication_types: &["CUSTOM", "OAUTH2", "BASIC"],
        grant: Some("AUTHORIZATION_CODE"),
    },
    AuthenticationRow {
        case: "a service reached as the caller's own identity",
        connection_type: "TIMESTREAM",
        authentication_types: &["IAM"],
        grant: None,
    },
];

/// The data operations a property applies to, or the empty list where the answer reports none
/// — a key that applies to every operation of the type reports no scopes at all. Shared with the
/// suites beside this one, so one read of that member is written once.
pub(crate) fn scopes_of(descriptor: &Value) -> Vec<String> {
    descriptor["DataOperationScopes"]
        .as_array()
        .map(|scopes| {
            scopes
                .iter()
                .map(|scope| scope.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The values a property admits, in the order they are published.
fn admitted(descriptor: &Value) -> Vec<String> {
    descriptor["AllowedValues"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .map(|value| value["Value"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The authentication types a read publishes, and the order it publishes them in, are the
/// row's own: the same order in the capability the brief carries and in the values the
/// `AuthenticationType` property admits, since the two name one list.
#[tokio::test]
async fn the_authentication_types_are_published_in_the_order_the_row_records() {
    let router = emulator();

    for row in AUTHENTICATION_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let expected: Vec<String> = row
            .authentication_types
            .iter()
            .map(|kind| (*kind).to_string())
            .collect();
        assert_eq!(
            string_list(&read["Capabilities"], "SupportedAuthenticationTypes"),
            expected,
            "case {case:?}: {} publishes the authentication types its row records, in that \
             order, got {}",
            row.connection_type,
            read["Capabilities"]
        );
        let descriptor = &read["AuthenticationConfiguration"]["AuthenticationType"];
        assert_eq!(
            admitted(descriptor),
            expected,
            "case {case:?}: {} admits the same list in the same order, got {descriptor}",
            row.connection_type
        );
        // A type reached with credentials the connector itself defines the keys of publishes
        // those keys, and a type reached with an account's own credentials publishes the pair
        // of halves: the member a read answers follows the types the row records.
        for (kind, member) in [
            ("OAUTH2", "OAuth2Properties"),
            ("BASIC", "BasicAuthenticationProperties"),
            ("CUSTOM", "CustomAuthenticationProperties"),
        ] {
            let published = read["AuthenticationConfiguration"].get(member).is_some();
            assert_eq!(
                published,
                row.authentication_types.contains(&kind),
                "case {case:?}: {member} is published exactly where the row records {kind}, got \
                 {}",
                read["AuthenticationConfiguration"]
            );
        }
    }
}

/// The grants a descriptor states it is due for, as the answer carries them.
fn grants_required_for(descriptor: &Value) -> Vec<String> {
    descriptor["ConditionallyRequired"]
        .as_array()
        .map(|conditions| {
            conditions
                .iter()
                .filter_map(|condition| {
                    condition
                        .get(GRANT_CONDITION)
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Every credential the provider's own token endpoint RETURNS is due of the creates that state
/// the grant the exchange returning it uses — the row's own grant — and not of a grant named
/// after the credential: the access token and the refresh token come back from one exchange, so
/// they carry one condition.
#[tokio::test]
async fn the_tokens_the_exchange_returns_name_the_rows_own_grant() {
    let router = emulator();

    for row in AUTHENTICATION_ROWS {
        let Some(grant) = row.grant else {
            continue;
        };
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
        if !oauth2.is_object() {
            continue;
        }
        for key in ["ACCESS_TOKEN", "REFRESH_TOKEN"] {
            let descriptor = &oauth2[key];
            assert_eq!(
                grants_required_for(descriptor),
                vec![grant.to_string()],
                "case {case:?}: {key} of {} is due of a create that states {grant} and of no \
                 other grant, got {descriptor}",
                row.connection_type
            );
        }
        // A token the CALLER presents instead of running that exchange belongs to the grant
        // that presents it, whichever row carries it.
        assert_eq!(
            grants_required_for(&oauth2["JWT_TOKEN"]),
            vec!["JWT_BEARER".to_string()],
            "case {case:?}: the JSON Web Token is due of the grant that presents it, got {}",
            oauth2["JWT_TOKEN"]
        );
    }
}

/// One endpoint of a provider's authorization exchange, as the connector's row records it.
struct EndpointRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The member of the OAuth2 configuration the endpoint is published under.
    member: &'static str,
    /// Who supplies the value (the modelled `Property$PropertyType`).
    supplied_by: &'static str,
    /// Whether a create of such a connection has to write it.
    required: bool,
    /// An address the published form must admit, or `None` where the row records no form —
    /// which is what an address the SERVICE supplies carries, there being nothing for a caller
    /// to match, and what an address picked from the published ones carries, the value being
    /// one of those addresses rather than one the caller writes.
    admits: Option<&'static str>,
    /// An address that same form must reject.
    rejects: Option<&'static str>,
}

/// The rows: the endpoints of the six connectors, differing in who supplies each of them. A
/// connector that publishes SEVERAL addresses leaves the choice to the create; one whose
/// tenant serves the endpoint itself is written by the create; one whose provider runs a
/// single endpoint for everyone supplies it itself — unless that connector's own row records
/// that the caller writes it, matched against the form that one address takes.
const ENDPOINT_ROWS: &[EndpointRow] = &[
    EndpointRow {
        case: "an authorization server the create picks between the product's environments, \
               which carries no form of its own",
        connection_type: "SALESFORCE",
        member: "AuthorizationCodeUrl",
        supplied_by: "USER_INPUT",
        required: false,
        admits: None,
        rejects: None,
    },
    EndpointRow {
        case: "an authorization server the organization's own domain serves",
        connection_type: "OKTA",
        member: "AuthorizationCodeUrl",
        supplied_by: "USER_INPUT",
        required: false,
        admits: Some("https://dev-12345.okta.com/oauth2/v1/authorize"),
        rejects: Some("https://dev-12345.example.com/oauth2/v1/authorize"),
    },
    EndpointRow {
        case: "a token endpoint the provider runs one of for every realm",
        connection_type: "SALESFORCECOMMERCECLOUD",
        member: "TokenUrl",
        supplied_by: "USER_INPUT",
        required: true,
        admits: Some("https://account.demandware.com/dwsso/oauth2/access_token"),
        rejects: Some("https://account.demandware.com/dwsso/oauth2/token"),
    },
    EndpointRow {
        case: "a token endpoint each tenant of the product serves itself",
        connection_type: "SALESFORCEMARKETINGCLOUD",
        member: "TokenUrl",
        supplied_by: "USER_INPUT",
        required: true,
        admits: Some("https://mcabcdefghijklmnopqrstuvwxyz.auth.marketingcloudapis.com/v2/token"),
        rejects: Some("https://example.auth.marketingcloudapis.com/v2/token"),
    },
    EndpointRow {
        case: "an authorization server the tenant's own instance serves",
        connection_type: "SERVICENOW",
        member: "AuthorizationCodeUrl",
        supplied_by: "USER_INPUT",
        required: true,
        admits: Some("https://dev12345.service-now.com/oauth_auth.do"),
        rejects: Some("https://dev12345.service-now.com/oauth_token.do"),
    },
    EndpointRow {
        case: "the token endpoint of that same instance",
        connection_type: "SERVICENOW",
        member: "TokenUrl",
        supplied_by: "USER_INPUT",
        required: true,
        admits: Some("https://dev12345.service-now.com/oauth_token.do"),
        rejects: Some("https://example.com/oauth_token.do"),
    },
    EndpointRow {
        case: "an authorization server the provider runs one of for everyone, matched against \
               the form that one address is written in",
        connection_type: "ZOOM",
        member: "AuthorizationCodeUrl",
        supplied_by: "USER_INPUT",
        required: false,
        admits: Some("https://zoom.us/oauth/authorize"),
        rejects: Some("https://zoom.us/oauth/token"),
    },
    EndpointRow {
        case: "the token endpoint of that same server, without which no token can be obtained",
        connection_type: "ZOOM",
        member: "TokenUrl",
        supplied_by: "USER_INPUT",
        required: true,
        admits: Some("https://zoom.us/oauth/token"),
        rejects: Some("https://zoom.us/oauth/authorize"),
    },
];

/// Each endpoint of the exchange is published the way the connector's own row records it: who
/// supplies the value, whether a create has to write it, and the form a value the caller writes
/// must take — a published address the SERVICE supplies carrying no form at all.
#[tokio::test]
async fn each_endpoint_is_published_the_way_its_own_row_records_it() {
    let router = emulator();

    for row in ENDPOINT_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = &read["AuthenticationConfiguration"]["OAuth2Properties"][row.member];
        assert_eq!(
            string_list(descriptor, "PropertyTypes"),
            vec![row.supplied_by.to_string()],
            "case {case:?}: {}.{} is supplied as {}, got {descriptor}",
            row.connection_type,
            row.member,
            row.supplied_by
        );
        assert_eq!(
            descriptor["Required"].as_bool(),
            Some(row.required),
            "case {case:?}: {}.{} is due of every create: {}, got {descriptor}",
            row.connection_type,
            row.member,
            row.required
        );
        // Whichever party supplies it, the catalog publishes the address itself: a client
        // prefills the field with it.
        assert!(
            descriptor["DefaultValue"].as_str().is_some(),
            "case {case:?}: {}.{} publishes the address the row records, got {descriptor}",
            row.connection_type,
            row.member
        );
        let validations = descriptor["Validations"].as_array().cloned().unwrap_or_default();
        let Some(admits) = row.admits else {
            assert!(
                validations.is_empty(),
                "case {case:?}: an address the service supplies states no form for a caller to \
                 match, got {descriptor}"
            );
            continue;
        };
        assert_eq!(
            validations.len(),
            1,
            "case {case:?}: an address the create writes carries the form such an address takes, \
             got {descriptor}"
        );
        let pattern = validations[0]["Patterns"][0].as_str().unwrap_or_default();
        let form = Regex::new(pattern).unwrap_or_else(|error| {
            panic!("case {case:?}: the published pattern must compile, got {pattern:?}: {error}")
        });
        assert!(
            form.is_match(admits).unwrap_or(false),
            "case {case:?}: the published form must admit {admits:?}, got {pattern:?}"
        );
        if let Some(rejects) = row.rejects {
            assert!(
                !form.is_match(rejects).unwrap_or(true),
                "case {case:?}: the published form must reject {rejects:?}, got {pattern:?}"
            );
        }
    }
}

/// One option or create property whose catalog a row reads.
struct CatalogRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The member of the answer the descriptor lives in.
    member: &'static str,
    /// The key it is addressed by.
    key: &'static str,
    /// The values the row records it admits, in order, or the empty list for a key that admits
    /// any value.
    admits: &'static [&'static str],
    /// The value it takes when none is supplied, where the row records one.
    default_value: Option<&'static str>,
    /// The data operations it applies to, or the empty list for a key that reports none.
    scopes: &'static [&'static str],
    /// Whether the row records a form the value must take.
    has_form: bool,
}

/// The rows: the per-connector option catalogs the six connectors record, over keys their
/// FAMILY publishes a shared descriptor for (`API_VERSION`, `ENTITY_NAME`) and keys only one
/// connector carries at all (the environment of the product, the realm's own identifiers), plus
/// a connector whose row records no version catalog so the family's shared descriptor is what
/// it answers.
const CATALOG_ROWS: &[CatalogRow] = &[
    CatalogRow {
        case: "the versions of a vendor's API one connector records",
        connection_type: "SALESFORCE",
        member: "ConnectionOptions",
        key: "API_VERSION",
        admits: &[
            "v52.0", "v53.0", "v54.0", "v55.0", "v56.0", "v57.0", "v58.0", "v59.0", "v60.0",
            "v61.0", "v62.0",
        ],
        default_value: Some("v60.0"),
        scopes: &["READ"],
        has_form: false,
    },
    CatalogRow {
        case: "the versions ANOTHER connector records for the same key",
        connection_type: "WOOCOMMERCE",
        member: "ConnectionOptions",
        key: "API_VERSION",
        admits: &["v3"],
        default_value: Some("v3"),
        scopes: &["READ", "WRITE"],
        has_form: false,
    },
    CatalogRow {
        case: "the same key on a connector whose row records no version catalog",
        connection_type: "SERVICENOW",
        member: "ConnectionOptions",
        key: "API_VERSION",
        admits: &[],
        default_value: None,
        scopes: &[],
        has_form: false,
    },
    CatalogRow {
        case: "the entity of the store a job reads or writes, matched against the form such a \
               name takes",
        connection_type: "WOOCOMMERCE",
        member: "ConnectionOptions",
        key: "ENTITY_NAME",
        admits: &[],
        default_value: None,
        scopes: &["READ", "WRITE"],
        has_form: true,
    },
    CatalogRow {
        case: "the environment of the product a connection is created against",
        connection_type: "SALESFORCE",
        member: "ConnectionProperties",
        key: "SALESFORCE_ENVIRONMENT",
        admits: &["Production", "Sandbox"],
        default_value: Some("Production"),
        scopes: &[],
        has_form: false,
    },
    CatalogRow {
        case: "the realm identifier only one connector is addressed by",
        connection_type: "SALESFORCECOMMERCECLOUD",
        member: "ConnectionProperties",
        key: "SHORT_CODE",
        admits: &[],
        default_value: None,
        scopes: &[],
        has_form: true,
    },
    CatalogRow {
        case: "the address of the instance a platform's own connection reads",
        connection_type: "SERVICENOW",
        member: "ConnectionProperties",
        key: "INSTANCE_URL",
        admits: &[],
        default_value: Some("https://{SUBDOMAIN}.service-now.com"),
        scopes: &[],
        has_form: true,
    },
    CatalogRow {
        case: "the address of the store ANOTHER connector reads, which records no default",
        connection_type: "WOOCOMMERCE",
        member: "ConnectionProperties",
        key: "INSTANCE_URL",
        admits: &[],
        default_value: None,
        scopes: &[],
        has_form: true,
    },
];

/// Every option and create property is answered from its own connector's row: the values it
/// admits and their order, the value it takes when none is supplied, the operations it applies
/// to and whether a form is published for it are that row's, so one key answers differently
/// under two connection types.
#[tokio::test]
async fn each_published_key_is_answered_from_its_own_connectors_row() {
    let router = emulator();

    for row in CATALOG_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = &read[row.member][row.key];
        assert_eq!(
            descriptor["Name"].as_str(),
            Some(row.key),
            "case {case:?}: {} publishes {} under its own key, got {descriptor}",
            row.connection_type,
            row.key
        );
        assert_eq!(
            admitted(descriptor),
            row.admits
                .iter()
                .map(|value| (*value).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: {}.{} admits the values its row records, in that order, got \
             {descriptor}",
            row.connection_type,
            row.key
        );
        assert_eq!(
            descriptor["DefaultValue"].as_str(),
            row.default_value,
            "case {case:?}: {}.{} takes the value its row records when none is supplied, got \
             {descriptor}",
            row.connection_type,
            row.key
        );
        assert_eq!(
            scopes_of(descriptor),
            row.scopes
                .iter()
                .map(|scope| (*scope).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: {}.{} applies to the operations its row records, got {descriptor}",
            row.connection_type,
            row.key
        );
        let forms = descriptor["Validations"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            !forms.is_empty(),
            row.has_form,
            "case {case:?}: {}.{} publishes a form its value must take: {}, got {descriptor}",
            row.connection_type,
            row.key,
            row.has_form
        );
        for form in &forms {
            let pattern = form["Patterns"][0].as_str().unwrap_or_default();
            Regex::new(pattern).unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: {}.{} publishes a pattern that compiles, got {pattern:?}: \
                     {error}",
                    row.connection_type, row.key
                )
            });
        }
    }
}

/// A value the CONNECTOR itself publishes is never due of every create: a create that states
/// none is authorized with the value the catalog publishes, so the key it would state the value
/// under is published as one the caller MAY state. What every create of an OAuth2 connection
/// does have to state is the grant the token is obtained by — and, where the row records that
/// the tenant's own instance serves an endpoint of the exchange, that address.
#[tokio::test]
async fn a_value_the_connector_publishes_is_not_due_of_every_create() {
    let router = emulator();

    for row in AUTHENTICATION_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
        if !oauth2.is_object() {
            continue;
        }
        assert_eq!(
            oauth2["OAuth2GrantType"]["Required"].as_bool(),
            Some(true),
            "case {case:?}: the grant the token is obtained by is due of every create, got {}",
            oauth2["OAuth2GrantType"]
        );
        // The scopes, the prompt the provider shows and the client application this service
        // registered are all values the connector publishes, under the member of the OAuth2
        // structures that carries each and under the key a create would state it by. Whether a
        // create has to state the scopes under that KEY is recorded per connector, so it is
        // read where each connector's own catalog is.
        for key in [
            "Scope",
            "Prompt",
            "AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID",
            "AWSManagedClientApplicationReference",
        ] {
            let descriptor = &oauth2[key];
            assert_eq!(
                descriptor["Required"].as_bool(),
                Some(false),
                "case {case:?}: {key} of {} is a value the connector publishes, so no create has \
                 to state it, got {descriptor}",
                row.connection_type
            );
        }
    }
}

/// A credential key the catalog records the connector's own account of carries THAT account,
/// not the sentence every data source shares: two connectors reached with an account's own user
/// name and password still say what the user is on each of them.
#[tokio::test]
async fn a_credential_key_carries_its_own_connectors_account_of_the_value() {
    let router = emulator();

    // (the type, the member, the keys the row publishes, whether its row records prose of its
    // own for them)
    let rows: &[(&str, &str, &[&str], bool)] = &[
        (
            "SERVICENOW",
            "BasicAuthenticationProperties",
            &["USERNAME", "PASSWORD"],
            true,
        ),
        (
            "SNOWFLAKE",
            "BasicAuthenticationProperties",
            &["USERNAME", "PASSWORD"],
            false,
        ),
        (
            "WOOCOMMERCE",
            "CustomAuthenticationProperties",
            &["consumerKey", "consumerSecret"],
            true,
        ),
        (
            "SAPODATA",
            "CustomAuthenticationProperties",
            &[
                "basicAuthUsername",
                "basicAuthPassword",
                "basicAuthDisableSSO",
                "customAuthenticationType",
            ],
            true,
        ),
    ];
    // The sentence every family states for a half of an account's own credential, which a
    // connector recording prose of its own does NOT answer.
    let shared = ["Enter your username.", "Enter your password."];

    for (connection_type, member, keys, records_its_own) in rows {
        let read = describe(&router, connection_type).await;
        let published = &read["AuthenticationConfiguration"][*member];
        for key in *keys {
            let descriptor = &published[*key];
            let description = descriptor["Description"].as_str().unwrap_or_default();
            assert!(
                !description.is_empty(),
                "case {connection_type}: {member}.{key} says what the credential is, got \
                 {descriptor}"
            );
            assert_eq!(
                !shared.contains(&description),
                *records_its_own,
                "case {connection_type}: {member}.{key} carries its own row's account of the \
                 value: {records_its_own}, got {descriptor}"
            );
        }
    }
}
