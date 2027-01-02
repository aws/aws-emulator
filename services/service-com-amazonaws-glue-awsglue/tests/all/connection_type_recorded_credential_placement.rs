// SPDX-License-Identifier: CC0-1.0

//! What a `DescribeConnectionType` answers for the per-connector values the connector registry
//! RECORDS, as against the ones a shared template would compose.
//!
//! The rule under test: every per-property value of the document — the label, the prose, the
//! value a property takes when a create states none, and the key and the template a credential
//! travels under — is the value RECORDED for that connector, or, for a type an account
//! registered, the value that registration declared; a property the catalog records no value for
//! is answered with nothing of that kind rather than with one composed from its key or from a
//! shared default.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the key a
//! credential map is keyed by (underscored, camel-cased), the key a provider takes the
//! credential under (the one an authorization scheme names, a header the provider named itself),
//! the template the value is written into (a scheme the provider named after itself, the bearer
//! scheme, none at all), the kind of type the label belongs to (a connector the catalog
//! catalogues itself, one it publishes by the protocol it speaks, a store reached by a driver of
//! this service's own, a type an account REGISTERED), and whether the catalog records a value for
//! the property at all.
//!
//! Every document is read back through the service's own `DescribeConnectionType` over the wire.
//! The members read (`Property$KeyOverride`, `$Format`, `$PropertyLocation`, `$PropertyType`,
//! `$DisplayName`, `$Description`, `$DefaultValue`, `$Validations`,
//! `AuthConfiguration$CustomAuthenticationProperties`/`$BasicAuthenticationProperties`,
//! `ConnectorProperty$Name`/`$KeyOverride`/`$Format`/`$DefaultValue` and
//! `DescribeConnectionTypeResponse$ConnectorAuthenticationConfiguration`) are the modelled ones
//! and the overlay's additions beside them
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy-model/LOCAL-ADDITIONS.md` for the overlay).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok};

/// A read of one connection type, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// Where in the request a connector reached by calling an API carries a credential.
const HEADER: &str = "HEADER";

/// One connector's recorded credential placement: the key its credential map is keyed by, the
/// key the provider takes the value under, and the template the value is written into.
struct Placement {
    /// What the row is a case of, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The key the credential is addressed by.
    key: &'static str,
    /// The key the provider takes it under.
    key_override: &'static str,
    /// The template the value is written into, or `None` where the provider takes the value as
    /// it issued it.
    format: Option<&'static str>,
}

/// The rows: a header the provider named itself with no template at all, a template the provider
/// named after itself under the one key an authorization scheme names, two headers the provider
/// named itself carrying the value in the bearer scheme's own template, and — as the control —
/// a connector the catalog records no credential of its own for, which is published with the
/// credential every connector reached with a provider-issued key is reached with.
const PLACEMENTS: &[Placement] = &[
    Placement {
        case: "a camel-cased key a provider takes in a header of its own, as issued",
        connection_type: "OCTOPUS",
        key: "apiKey",
        key_override: "X-Octopus-ApiKey",
        format: None,
    },
    Placement {
        case: "a key written into the scheme its provider named after itself",
        connection_type: "OMNISEND",
        key: "api_key",
        key_override: "Authorization",
        format: Some("Omnisend-API-Key {value}"),
    },
    Placement {
        case: "a key written into the scheme another provider names its authorizations by",
        connection_type: "STATUSPAGE",
        key: "api_key",
        key_override: "Authorization",
        format: Some("OAuth {value}"),
    },
    Placement {
        case: "a key a provider takes in a header of its own, in the bearer template",
        connection_type: "PINECONE",
        key: "api_key",
        key_override: "Api-Key",
        format: Some("Bearer {value}"),
    },
    Placement {
        case: "the same placement under another provider's own header",
        connection_type: "POSTMAN",
        key: "api_key",
        key_override: "X-Api-Key",
        format: Some("Bearer {value}"),
    },
    Placement {
        case: "a key written into a scheme its provider named after the key itself",
        connection_type: "GETRESPONSE",
        key: "api_key",
        key_override: "X-Auth-Token",
        format: Some("api-key {value}"),
    },
    Placement {
        case: "a connector the catalog records no credential of its own for",
        connection_type: "CLOSE",
        key: "api_key",
        key_override: "Authorization",
        format: Some("Bearer {value}"),
    },
];

/// A read answers the key and the template the connector's own catalog records for its
/// credential — in the descriptors a create fills in and in the declaration those are composed
/// from, which cannot disagree.
#[tokio::test]
async fn a_credential_is_published_under_the_key_and_template_its_connector_records() {
    let router = emulator();

    for row in PLACEMENTS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let published = &read["AuthenticationConfiguration"]["CustomAuthenticationProperties"];
        let keys: Vec<String> = published
            .as_object()
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        assert_eq!(
            keys,
            vec![row.key.to_string()],
            "case {case:?}: expected the credential keyed as the connector writes it, got \
             {published}"
        );
        let descriptor = &published[row.key];
        assert_eq!(
            descriptor["KeyOverride"].as_str(),
            Some(row.key_override),
            "case {case:?}: expected the key the provider takes the credential under, got \
             {descriptor}"
        );
        assert_eq!(
            descriptor["Format"].as_str(),
            row.format,
            "case {case:?}: expected the template the value is written into, got {descriptor}"
        );
        assert_eq!(
            descriptor["PropertyLocation"].as_str(),
            Some(HEADER),
            "case {case:?}: the connector sends the credential in a request header, got \
             {descriptor}"
        );

        let declared = &read["ConnectorAuthenticationConfiguration"]
            ["CustomAuthenticationProperties"]["AuthenticationParameters"];
        let parameters = declared.as_array().cloned().unwrap_or_default();
        assert_eq!(
            parameters
                .iter()
                .filter_map(|parameter| parameter["Name"].as_str())
                .collect::<Vec<&str>>(),
            vec![row.key],
            "case {case:?}: the declaration names the key the credential map is keyed by, got \
             {declared}"
        );
        let parameter = &parameters[0];
        assert_eq!(
            parameter["KeyOverride"].as_str(),
            Some(row.key_override),
            "case {case:?}: the declaration states the key the credential is sent under, got \
             {parameter}"
        );
        assert_eq!(
            parameter["Format"].as_str(),
            row.format,
            "case {case:?}: the declaration states the template the value is written into, got \
             {parameter}"
        );
    }
}

/// One half of an account's own credential, as a read must label and describe it.
struct Half {
    /// What the row is a case of.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The key the half is addressed by.
    key: &'static str,
    /// The label the read must report for it.
    display_name: &'static str,
    /// The prose it must report beside the label.
    description: &'static str,
}

/// The rows: the two halves of a connector whose own row records what its provider calls each of
/// them, the same pair on a connector the catalog publishes BY THE PROTOCOL it speaks — whose
/// document spells every name as the key spells it — and the pair on a store reached by a driver
/// of this service's own, which is labelled from the words of the key.
const HALVES: &[Half] = &[
    Half {
        case: "the user name a connector's own row records an account of",
        connection_type: "MIXPANEL",
        key: "USERNAME",
        display_name: "Mixpanel Username",
        description: "Mixpanel Basic auth login username.",
    },
    Half {
        case: "the password of that same pair",
        connection_type: "MIXPANEL",
        key: "PASSWORD",
        display_name: "Mixpanel Password",
        description: "Mixpanel Basic auth login password.",
    },
    Half {
        case: "the user name of a connector published by the protocol it speaks",
        connection_type: "CRISP",
        key: "USERNAME",
        display_name: "USERNAME",
        description: "Enter your username.",
    },
    Half {
        case: "the user name of a store reached by a driver of this service's own",
        connection_type: "MYSQL",
        key: "USERNAME",
        display_name: "Username",
        description: "Enter your username.",
    },
];

/// Each half of an account's own credential is labelled and described as the catalog records it
/// for THAT connector, and never from the words of the key where a row records an account of its
/// own.
#[tokio::test]
async fn each_credential_half_is_labelled_as_its_connector_records_it() {
    let router = emulator();

    for row in HALVES {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor =
            &read["AuthenticationConfiguration"]["BasicAuthenticationProperties"][row.key];
        assert_eq!(
            descriptor["DisplayName"].as_str(),
            Some(row.display_name),
            "case {case:?}: expected the label the catalog records, got {descriptor}"
        );
        assert_eq!(
            descriptor["Description"].as_str(),
            Some(row.description),
            "case {case:?}: expected the account the catalog records, got {descriptor}"
        );
    }
}

/// The prefix a custom connection type's name must carry
/// (`RegisterConnectionTypeRequest$ConnectionType`).
const CUSTOM_TYPE: &str = "REST-recorded-placement";

/// The one protocol a custom connector may be registered with (the single value of the modelled
/// `IntegrationType` enum).
const INTEGRATION_TYPE: &str = "REST";

/// A type an account registered, declaring the KIND of credential its connector accepts and
/// nothing else about it, is read back with every descriptor labelled from the name it carries —
/// the registration is what the read answers, and nothing of it spells a label of its own — and
/// with NO form on the entity option, which the registration never declared.
#[tokio::test]
async fn a_registered_type_is_read_back_as_it_was_registered() {
    let router = emulator();
    ok(
        &router,
        "RegisterConnectionType",
        &json!({
            "ConnectionType": CUSTOM_TYPE,
            "IntegrationType": INTEGRATION_TYPE,
            "Description": "A REST connector that declares only the credentials it accepts.",
            "ConnectionProperties": {
                "Url": { "Name": "InstanceUrl", "Required": true, "PropertyType": "USER_INPUT" }
            },
            "ConnectorAuthenticationConfiguration": { "AuthenticationTypes": ["BASIC"] },
            "RestConfiguration": {
                "GlobalSourceConfiguration": { "RequestMethod": "GET", "RequestPath": "/v1" }
            }
        }),
    )
    .await;

    let read = describe(&router, CUSTOM_TYPE).await;
    for (key, label) in [("USERNAME", "Username"), ("PASSWORD", "Password")] {
        let descriptor = &read["AuthenticationConfiguration"]["BasicAuthenticationProperties"][key];
        assert_eq!(
            descriptor["DisplayName"].as_str(),
            Some(label),
            "case {key:?}: a registered type's credential half is labelled from its name, got \
             {descriptor}"
        );
    }
    let entity = &read["ConnectionOptions"]["ENTITY_NAME"];
    assert_eq!(
        entity["Validations"].as_array().map(Vec::len),
        Some(0),
        "case \"the entity option of a registered type\": a registration declares no form its \
         entity names take, so none is published, got {entity}"
    );
}

/// A value a provider's own catalog records as the one its API reads when a create states none is
/// published as that property's default — for a property of the create and for the parameter of
/// the authorization exchange the same catalog records an address for.
#[tokio::test]
async fn a_recorded_default_is_published_for_the_property_it_belongs_to() {
    let router = emulator();

    let read = describe(&router, "CONTENTFUL").await;
    let environment = &read["ConnectionProperties"]["environment"];
    assert_eq!(
        environment["DefaultValue"].as_str(),
        Some("master"),
        "case \"the environment of the space a connection reads\": expected the environment every \
         space is published with, got {environment}"
    );
    let exchange = &read["ConnectorAuthenticationConfiguration"]["OAuth2Properties"]
        ["AuthorizationCodeProperties"];
    assert_eq!(
        exchange["TokenUrl"]["DefaultValue"].as_str(),
        Some("https://be.contentful.com/oauth/token"),
        "case \"the endpoint an authorization code is exchanged at\": expected the address the \
         connector's own catalog records, got {exchange}"
    );
    assert_eq!(
        exchange["AuthorizationCodeUrl"]["DefaultValue"].as_str(),
        Some("https://be.contentful.com/oauth/authorize"),
        "case \"the endpoint a user is sent to for a code\": expected the address the connector's \
         own catalog records, got {exchange}"
    );
}

/// One connector's published base addresses: the type read and, per admitted address, the label
/// the read must publish it under.
struct AdmittedAddresses {
    /// What the row is a case of.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The addresses the provider serves its API at, each with the label it is published under.
    admitted: &'static [(&'static str, &'static str)],
}

/// The rows: a connector whose row records NO label for either address, so each is published
/// under the address as written, and one whose row records the environment each address
/// addresses.
const ADMITTED_ADDRESSES: &[AdmittedAddresses] = &[
    AdmittedAddresses {
        case: "a connector recording no label for its addresses",
        connection_type: "AVALARA",
        admitted: &[
            ("https://rest.avatax.com", "https://rest.avatax.com"),
            (
                "https://sandbox-rest.avatax.com",
                "https://sandbox-rest.avatax.com",
            ),
        ],
    },
    AdmittedAddresses {
        case: "a connector recording the environment each of its addresses addresses",
        connection_type: "BREX",
        admitted: &[
            ("https://platform.brexapis.com", "Production"),
            ("https://platform.staging.brexapis.com", "Staging"),
        ],
    },
];

/// Each address a create may pick is published under the label the connector's own catalog
/// records for it, and under the address as written where its row records none.
#[tokio::test]
async fn an_admitted_address_is_published_under_the_label_its_connector_records() {
    let router = emulator();

    for row in ADMITTED_ADDRESSES {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let address = &read["ConnectionProperties"]["URL"];
        let published: Vec<(String, String)> = address["AllowedValues"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .map(|value| {
                        (
                            value["Value"].as_str().unwrap_or_default().to_string(),
                            value["DisplayName"].as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            published,
            row.admitted
                .iter()
                .map(|(value, label)| ((*value).to_string(), (*label).to_string()))
                .collect::<Vec<(String, String)>>(),
            "case {case:?}: expected each address under the label its connector records, got \
             {address}"
        );
    }
}

/// The prose a read publishes for a connection type is the account the catalog records for THAT
/// type, and the catalog's own entry line over the name it is displayed under for a type it
/// records no account of.
#[tokio::test]
async fn the_published_prose_is_the_account_the_catalog_records() {
    let router = emulator();

    for (case, connection_type, description) in [
        (
            "a connector the catalog records an account of",
            "PINECONE",
            "Pinecone REST connector \u{2014} indexes, collections and backups.",
        ),
        (
            "a connector the catalog records no account of",
            "PORT",
            "Connection Type for Port",
        ),
    ] {
        let read = describe(&router, connection_type).await;
        assert_eq!(
            read["Description"].as_str(),
            Some(description),
            "case {case:?}: expected the prose the catalog records, got {}",
            read["Description"]
        );
    }
}
