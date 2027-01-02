// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the DETAIL a `DescribeConnectionType` publishes about one connector's
//! own properties, options and per-compute-environment configuration.
//!
//! The rule under test: a read of one connection type answers the catalog entry recorded for
//! THAT connector, so every part of a published descriptor — what the value is, the label it is
//! published under, whether a create has to supply it, the position it is presented at, the
//! page it is documented on, the values it admits, the value it takes when none is supplied,
//! the type of the value, the data operations it applies to and the form it is written in — is
//! the one recorded for that connector and, inside a compute environment's configuration, for
//! that connector and that environment; so two connectors answer differently wherever their own
//! catalogs differ, and a connector the catalog records nothing of its own for carries none of
//! another's detail. Where the catalog records no label for a key, the label is composed from
//! the key's own words, each rendered as the key spells it and an abbreviation in that
//! abbreviation's own capitals.
//!
//! The rows differ along what the rule generalises over: which connector is read (an OData
//! application host, a messaging platform, an exporting warehouse, a federated relational
//! engine, and an engine the catalog records no row for), which member of the answer the
//! detail lands in (`ConnectionProperties`, `ConnectionOptions`,
//! `AuthenticationConfiguration$CustomAuthenticationProperties`, `AthenaConnectionProperties`,
//! `ComputeEnvironmentConfigurations`), and which part of the descriptor is published (prose,
//! label, requiredness, position, documentation page, admitted values, default, data type,
//! scopes, validation form).
//!
//! The members read are the modelled ones
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AllowedValue,ComputeEnvironmentConfiguration")`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok};

/// Read one connection type's published catalog, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// The descriptor a read publishes at `path`, where `path` names the members to walk.
fn descriptor<'a>(read: &'a Value, path: &[&str]) -> &'a Value {
    let mut walked = read;
    for member in path {
        walked = walked.get(*member).unwrap_or_else(|| {
            panic!("the read must publish {}, got {read}", path.join("."))
        });
    }
    walked
}

/// One row of the descriptor table: the connector read, the descriptor read from its answer,
/// and the parts of that descriptor the catalog records for it.
struct DescriptorRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The members walked to reach the descriptor.
    path: &'static [&'static str],
    /// The members of the descriptor the catalog records, each with the value it publishes.
    published: &'static [(&'static str, &'static str)],
}

/// One row per kind of published detail: the prose and the label of a credential a connector's
/// own provider names, the requiredness and the label of a create property, the type, default
/// and label of a counted option, a vendor-named credential label, and the position, label and
/// documentation page of a property an environment's own driver takes.
const DESCRIPTOR_ROWS: &[DescriptorRow] = &[
    DescriptorRow {
        case: "the OData connector's own single sign-on credential",
        connection_type: "SAPODATA",
        path: &[
            "AuthenticationConfiguration",
            "CustomAuthenticationProperties",
            "basicAuthDisableSSO",
        ],
        // The label is composed from the key, so the abbreviation the key spells in capitals is
        // rendered in that abbreviation's own capitals.
        published: &[
            ("DisplayName", "Basic Auth Disable SSO"),
            ("Required", "true"),
            ("PropertyType", "SECRET"),
        ],
    },
    DescriptorRow {
        case: "the OData connector's own logon language",
        connection_type: "SAPODATA",
        path: &["ConnectionProperties", "LOGON_LANGUAGE"],
        published: &[
            ("DisplayName", "Logon language"),
            ("Required", "true"),
            ("Order", "5"),
        ],
    },
    DescriptorRow {
        case: "the OData connector's own page size",
        connection_type: "SAPODATA",
        path: &["ConnectionOptions", "PAGE_SIZE"],
        published: &[
            ("DisplayName", "Page size"),
            ("Description", "Enter the page size."),
            ("DefaultValue", "5000"),
            ("Required", "false"),
        ],
    },
    DescriptorRow {
        case: "the messaging platform's own account credential, named by its vendor",
        connection_type: "TWILIO",
        path: &[
            "AuthenticationConfiguration",
            "CustomAuthenticationProperties",
            "accountSID",
        ],
        published: &[
            ("DisplayName", "Twilio Account SID"),
            ("Description", "Enter a valid Twilio Account SID."),
            ("Required", "true"),
        ],
    },
    DescriptorRow {
        case: "the messaging platform's own edge location",
        connection_type: "TWILIO",
        path: &["ConnectionProperties", "EDGE_LOCATION"],
        published: &[("DisplayName", "Edge Location"), ("Required", "true")],
    },
    DescriptorRow {
        case: "the exporting warehouse's spill key, as its federated query addresses it",
        connection_type: "VERTICA",
        path: &["AthenaConnectionProperties", "spill_kms_key_id"],
        published: &[
            ("DisplayName", "KMS Key ID"),
            ("Description", "KMS Key ID."),
            ("Order", "1"),
            (
                "DocumentationUrl",
                "https://docs.aws.amazon.com/glue/latest/dg/connection-properties.html#connection-properties-vertica",
            ),
        ],
    },
    DescriptorRow {
        case: "the exporting warehouse's export location",
        connection_type: "VERTICA",
        path: &["AthenaConnectionProperties", "export_bucket"],
        published: &[
            ("DisplayName", "Export Bucket"),
            ("Description", "Export bucket."),
            ("Order", "5"),
            ("Required", "false"),
        ],
    },
];

/// Every part of a descriptor a read publishes is the part the catalog records for that
/// connector.
#[tokio::test]
async fn a_read_publishes_the_detail_recorded_for_that_connector() {
    let router = emulator();

    for row in DESCRIPTOR_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let published = descriptor(&read, row.path);
        for (member, expected) in row.published {
            let actual = published
                .get(*member)
                .unwrap_or_else(|| panic!("case {case:?}: the descriptor must publish {member}, got {published}"));
            let rendered = match actual {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            assert_eq!(
                &rendered.as_str(),
                expected,
                "case {case:?}: {member} is the value the catalog records, got {actual:?} in \
                 {published}"
            );
        }
    }
}

/// The values a property admits, as a read answers them: each value with the label it is
/// published under.
fn admitted(published: &Value) -> Vec<(String, String)> {
    published
        .get("AllowedValues")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("the descriptor must publish the values it admits, got {published}"))
        .iter()
        .map(|value| {
            (
                value["Value"].as_str().unwrap_or_default().to_string(),
                value["DisplayName"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// A connector whose own catalog records the values one of its properties admits publishes
/// every one of them, under the label the catalog publishes it by — and a connector reached the
/// same way, whose catalog records none, admits any value.
#[tokio::test]
async fn a_read_publishes_the_values_that_connector_admits() {
    let router = emulator();

    let twilio = describe(&router, "TWILIO").await;
    let edge_locations = admitted(&twilio["ConnectionProperties"]["EDGE_LOCATION"]);
    // The locations the provider's own network is reached through, as its catalog records them.
    for expected in [
        ("ashburn", "Ashburn"),
        ("dublin", "Dublin"),
        ("sao-paulo", "Sao Paulo"),
        ("roaming", "Roaming"),
    ] {
        assert!(
            edge_locations
                .iter()
                .any(|(value, label)| (value.as_str(), label.as_str()) == expected),
            "case \"an edge location the catalog records\": {expected:?} must be admitted, got \
             {edge_locations:?}"
        );
    }
    let api_versions = admitted(&twilio["ConnectionOptions"]["API_VERSION"]);
    assert_eq!(
        api_versions
            .iter()
            .map(|(value, _)| value.as_str())
            .collect::<Vec<&str>>(),
        vec!["v1", "2010-04-01"],
        "case \"the API versions that connector reads through\": the catalog's own versions are \
         published, got {api_versions:?}"
    );
    assert_eq!(
        twilio["ConnectionOptions"]["API_VERSION"]["DefaultValue"].as_str(),
        Some("v1"),
        "case \"the API version a job reads through by default\": got {}",
        twilio["ConnectionOptions"]["API_VERSION"]
    );

    let sapodata = describe(&router, "SAPODATA").await;
    assert!(
        sapodata["ConnectionOptions"]
            .get("API_VERSION")
            .is_some_and(|version| version.get("AllowedValues").is_none()),
        "case \"a connector whose catalog records no API versions\": the option is published \
         without any, got {}",
        sapodata["ConnectionOptions"]
    );
}

/// The form a published value must take is the form the catalog records for it: the pattern a
/// client matches the value against, with what that pattern requires.
#[tokio::test]
async fn a_read_publishes_the_form_the_catalog_records() {
    let router = emulator();

    let sapodata = describe(&router, "SAPODATA").await;
    let single_sign_on = &sapodata["AuthenticationConfiguration"]["CustomAuthenticationProperties"]
        ["basicAuthDisableSSO"];
    assert_eq!(
        single_sign_on["Validations"][0]["Description"].as_str(),
        Some("Entry must be 'true' or 'false' value only"),
        "case \"a credential admitting the two literals\": got {single_sign_on}"
    );
    let page_size = &sapodata["ConnectionOptions"]["PAGE_SIZE"];
    assert_eq!(
        page_size["Validations"][0]["Description"].as_str(),
        Some("Entry must be a whole number"),
        "case \"a counted option\": got {page_size}"
    );
    assert!(
        page_size.get("DataOperationScopes").is_none(),
        "case \"an option that is no part of one data operation\": no scope is published, got \
         {page_size}"
    );

    let vertica = describe(&router, "VERTICA").await;
    let spill_key = &vertica["AthenaConnectionProperties"]["spill_kms_key_id"];
    assert_eq!(
        spill_key["Validations"][0]["Description"].as_str(),
        Some("Entry must be a valid KMS key ID"),
        "case \"the key the spill is encrypted with\": got {spill_key}"
    );
    let pattern = spill_key["Validations"][0]["Patterns"][0]
        .as_str()
        .unwrap_or_else(|| panic!("the form must publish its pattern, got {spill_key}"));
    let compiled = regex::Regex::new(pattern)
        .unwrap_or_else(|error| panic!("the published pattern must compile, got {pattern:?} ({error})"));
    // The ways a KEY is named to the engine that encrypts the spill with it: the key's own
    // identifier and the ARN of a key, and neither an alias of one nor a value that is no key.
    for (value, matches) in [
        ("1234abcd-12ab-34cd-56ef-1234567890ab", true),
        (
            "arn:aws:kms:us-east-1:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab",
            true,
        ),
        ("alias/spill", false),
        ("not a key", false),
    ] {
        assert_eq!(
            compiled.is_match(value),
            matches,
            "case \"the form a spill key is written in\": {value:?} must {} the published \
             pattern {pattern:?}",
            if matches { "match" } else { "not match" }
        );
    }
}

/// The spill a FEDERATED QUERY is configured with is published the same way for every source
/// queried that way — one account of each of its settings — while what the SOURCE's own driver
/// takes stays that connector's own.
#[tokio::test]
async fn the_federated_spill_is_published_the_same_way_for_every_source() {
    let router = emulator();

    let mut answers = Vec::new();
    for connection_type in ["VERTICA", "DB2", "SNOWFLAKE"] {
        let read = describe(&router, connection_type).await;
        let spill = read["AthenaConnectionProperties"].clone();
        for key in ["spill_bucket", "spill_prefix", "spill_kms_key_id", "disable_spill_encryption"] {
            let published = spill.get(key).unwrap_or_else(|| {
                panic!("case {connection_type:?}: the federated query's {key} must be published, got {spill}")
            });
            assert_eq!(
                published["Phase"].as_str(),
                Some("CONNECTION_CREATION"),
                "case {connection_type:?}: {key} is stated when the connection is created, got \
                 {published}"
            );
        }
        answers.push((
            connection_type,
            (
                spill["spill_prefix"]["Description"].clone(),
                spill["spill_kms_key_id"]["DisplayName"].clone(),
                spill["disable_spill_encryption"]["DefaultValue"].clone(),
            ),
        ));
    }
    let (first, published) = &answers[0];
    for (connection_type, other) in &answers[1..] {
        assert_eq!(
            other, published,
            "case {connection_type:?}: the federated query's own spill is published as it is for \
             {first:?}, got {other:?}"
        );
    }
}

/// A compute environment's row is this connector's configuration of THAT environment: the
/// create properties its own driver takes under no key of its own are the ones that row
/// records, and a connector the catalog records no row for publishes none.
#[tokio::test]
async fn a_compute_environment_row_is_that_connectors_own() {
    let router = emulator();

    let federated = describe(&router, "DB2").await;
    let spark = &federated["ComputeEnvironmentConfigurations"]["SPARK"];
    let excluded: Vec<&str> = spark["ConnectionPropertyExclusions"]
        .as_array()
        .unwrap_or_else(|| panic!("the row must record what its driver takes none of, got {spark}"))
        .iter()
        .filter_map(Value::as_str)
        .collect();
    for property in ["PORT", "DATABASE"] {
        assert!(
            excluded.contains(&property),
            "case \"a runtime whose driver connects by the URL alone\": {property} is addressed \
             under no key of its own, got {excluded:?}"
        );
    }

    let warehouse = describe(&router, "VERTICA").await;
    let addressed = &warehouse["ComputeEnvironmentConfigurations"]["SPARK"]
        ["ConnectionPropertyNameOverrides"];
    assert_eq!(
        addressed["db"].as_str(),
        Some("DATABASE"),
        "case \"an engine whose driver names the database itself\": got {addressed}"
    );

    let recorded_nothing = describe(&router, "AZURESQL").await;
    assert!(
        recorded_nothing
            .get("AthenaConnectionProperties")
            .is_none(),
        "case \"an engine no federated connector is recorded for\": no federated query's spill \
         is published, got {recorded_nothing}"
    );
    assert!(
        recorded_nothing["ConnectionProperties"]
            .get("EDGE_LOCATION")
            .is_none(),
        "case \"an engine no edge location is recorded for\": another connector's property is \
         not published, got {}",
        recorded_nothing["ConnectionProperties"]
    );
}
