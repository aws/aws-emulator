// SPDX-License-Identifier: CC0-1.0

//! The catalog of connectors the PROVIDER publishes, as `ListConnectors` serves it, end to end
//! over HTTP.
//!
//! RULE: the listing publishes the catalog the provider itself publishes — a table of the
//! service's own, not a projection of the modelled `ConnectorType` enum — so it carries every
//! connector the provider ships in the order the provider publishes them, in both the families
//! the provider ships connectors in: a connector published under a modelled connector type
//! reports that token as its `connectorName`, `connectorLabel` and `connectorType` with the
//! directions its capability record states and none of the members a registration fills, while a
//! connector the provider REGISTERED itself reports the custom-connector type, the provisioning
//! type of the function behind it and the instant of its registration, exactly as an account's
//! own registration is reported.
//!
//! The rows differ along what the rule generalises over: the FAMILY an entry belongs to
//! (published under a modelled type, or registered by the provider), the directions it is
//! published for (read only, written only, both), whether its token is the modelled spelling of
//! its type or one the service publishes of its own, and whether the application's published name
//! is one word or several. They include connectors the divergence named (`LOOKOUTMETRICS`,
//! `CircleCI`, `MicrosoftTeams`, `Kustomer`) and connectors it did not (`SALESFORCE`, `SLACK`,
//! `LOCKE`, `ZohoCRM`, `GoogleBigQuery`), so the rule is not asserted only where it was first
//! noticed. The invariant cases then assert it over the WHOLE catalog rather than over these rows
//! alone.
//!
//! The table's source is the catalog the service publishes (`state::PUBLISHED_CONNECTOR_CATALOG`,
//! recorded publication data) together with the member shapes the model declares for an entry
//! (`smithy_query(query="shape", shape="ConnectorDetail,ConnectorProvisioningType")`).
//!
//! The harness (`call`, `Answer`) is the one `flow_lifecycle` drives the service with, so these
//! cases reach the service exactly the way a client does.

use serde_json::{json, Value};
use service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::state::{
    managed_connector_catalog, CONNECTOR_MODE_DESTINATION, CONNECTOR_MODE_SOURCE,
    CONNECTOR_TYPE_CUSTOM, MANAGED_CONNECTOR_OWNER, MANAGED_CONNECTOR_VERSION,
    PROVISIONED_CONNECTOR_PROVISIONING_TYPE, PUBLISHED_CONNECTOR_CATALOG, VENDED_CONNECTORS,
};
use smithy_server_runtime::MultiServiceRouter;

use super::flow_lifecycle::{appflow, call};

/// The HTTP binding of the operation these cases drive
/// (`smithy_query(query="operation", operation="ListConnectors")`: POST /list-connectors).
const LIST_CONNECTORS: &str = "/list-connectors";

/// Which family of the catalog a published connector belongs to, which is what decides the
/// members its entry carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    /// Published under one of the modelled connector types.
    Modelled,
    /// Registered by the provider itself, as a Lambda-provisioned custom connector.
    Provisioned,
}

/// One connector the catalog has to publish.
#[derive(Debug)]
struct Published {
    case: &'static str,
    family: Family,
    /// The token `connectorName` and `connectorLabel` must both state.
    token: &'static str,
    /// The application the connector reaches, as `connectorDescription` must name it.
    description: &'static str,
    /// The modes the entry must carry, in order.
    modes: &'static [&'static str],
}

/// The rows this suite asserts entry by entry.
const PUBLISHED: &[Published] = &[
    // Published under a modelled connector type.
    Published {
        case: "a modelled connector a flow can read from and write to",
        family: Family::Modelled,
        token: "SALESFORCE",
        description: "Salesforce",
        modes: &[CONNECTOR_MODE_SOURCE, CONNECTOR_MODE_DESTINATION],
    },
    Published {
        case: "a modelled connector a flow can only read from",
        family: Family::Modelled,
        token: "SLACK",
        description: "Slack",
        modes: &[CONNECTOR_MODE_SOURCE],
    },
    Published {
        case: "a modelled connector published under its own modelled spelling",
        family: Family::Modelled,
        token: "LOOKOUTMETRICS",
        description: "Amazon Lookout for Metrics",
        modes: &[CONNECTOR_MODE_DESTINATION],
    },
    Published {
        case: "the same application published under a token of the service's own",
        family: Family::Modelled,
        token: "LOCKE",
        description: "AWS Locke",
        modes: &[CONNECTOR_MODE_DESTINATION],
    },
    // Registered by the provider itself.
    Published {
        case: "a connector the provider registered, named by one word",
        family: Family::Provisioned,
        token: "CircleCI",
        description: "CircleCI",
        modes: &[CONNECTOR_MODE_SOURCE],
    },
    Published {
        case: "a connector the provider registered, reaching an application named by two words",
        family: Family::Provisioned,
        token: "MicrosoftTeams",
        description: "Microsoft Teams",
        modes: &[CONNECTOR_MODE_SOURCE],
    },
    Published {
        case: "another connector the provider registered",
        family: Family::Provisioned,
        token: "Kustomer",
        description: "Kustomer",
        modes: &[CONNECTOR_MODE_SOURCE],
    },
    Published {
        case: "a connector the provider registered that no divergence named",
        family: Family::Provisioned,
        token: "ZohoCRM",
        description: "Zoho CRM",
        modes: &[CONNECTOR_MODE_SOURCE],
    },
    Published {
        case: "a provider registration reaching an application named by three words",
        family: Family::Provisioned,
        token: "GoogleBigQuery",
        description: "Google BigQuery",
        modes: &[CONNECTOR_MODE_SOURCE],
    },
];

/// Every entry of the listing, following the cursor to the end, so a case judges the listing
/// rather than one page of it.
async fn every_listed(router: &MultiServiceRouter) -> Vec<Value> {
    let mut listed: Vec<Value> = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut body = json!({});
        if let Some(token) = &next_token {
            body["nextToken"] = json!(token);
        }
        let answer = call(router, LIST_CONNECTORS, &body).await;
        assert!(
            answer.is_ok(),
            "expected HTTP 200 from the listing, got {answer:?}"
        );
        listed.extend(
            answer
                .get("connectors")
                .as_array()
                .cloned()
                .unwrap_or_default(),
        );
        // The listing of a bounded catalog ends: a cursor that kept being issued would loop here
        // forever, so the catalog's own length plus a margin bounds it.
        assert!(
            listed.len() <= managed_connector_catalog().len() + 8,
            "the listing did not end, {} entries so far",
            listed.len()
        );
        match answer.get("nextToken").as_str() {
            Some(token) => next_token = Some(token.to_string()),
            None => break,
        }
    }
    listed
}

/// A string member of a reported entry, or `None` when it carries none.
fn member<'a>(reported: &'a Value, member: &str) -> Option<&'a str> {
    reported.get(member).and_then(Value::as_str)
}

/// The modes a reported entry carries, in the order it carries them.
fn modes(reported: &Value) -> Vec<String> {
    reported
        .get("connectorModes")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The entry the listing publishes under `label`, out of the whole listing.
fn entry_for<'a>(listed: &'a [Value], label: &str) -> Option<&'a Value> {
    listed
        .iter()
        .find(|entry| member(entry, "connectorLabel") == Some(label))
}

/// Every `connectorLabel` the listing reports, in the order it reports them.
fn labels(listed: &[Value]) -> Vec<String> {
    listed
        .iter()
        .filter_map(|entry| member(entry, "connectorLabel"))
        .map(ToString::to_string)
        .collect()
}

/// Whether `label` satisfies the modelled `ConnectorLabel` pattern
/// (`smithy_query(query="shape", shape="ConnectorDetail")`: `^[a-zA-Z0-9][\w!@#.-]+$`, which
/// admits no space) — checked character by character rather than with a pattern engine, because
/// the pattern is this short.
fn is_a_modelled_label(label: &str) -> bool {
    let mut characters = label.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    first.is_ascii_alphanumeric()
        && label.chars().count() >= 2
        && characters.all(|character| {
            character.is_alphanumeric()
                || character == '_'
                || character == '!'
                || character == '@'
                || character == '#'
                || character == '.'
                || character == '-'
        })
}

/// Every row is published, in its own family's shape: the token under every member that names
/// the connector, the application it reaches, the provider as owner and registrar, the service's
/// version and the modes it is published for — with the provisioning type and the registration
/// instant exactly on the entries the provider registered itself.
#[tokio::test]
async fn the_listing_publishes_the_catalog_the_provider_publishes() {
    let router = appflow();
    let listed = every_listed(&router).await;

    for case in PUBLISHED {
        let Some(entry) = entry_for(&listed, case.token) else {
            panic!(
                "case {case:?}: expected the catalog to publish this connector, got {:?}",
                labels(&listed)
            );
        };
        for named_by in ["connectorName", "connectorLabel"] {
            assert_eq!(
                member(entry, named_by),
                Some(case.token),
                "case {case:?}: expected {named_by} to state the published token, got {entry:?}"
            );
        }
        // A connector published under a modelled type names that type; one the provider
        // registered belongs to the family of registered connectors, whatever it is named.
        let expected_type = match case.family {
            Family::Modelled => case.token,
            Family::Provisioned => CONNECTOR_TYPE_CUSTOM,
        };
        assert_eq!(
            member(entry, "connectorType"),
            Some(expected_type),
            "case {case:?}: expected the family's own connectorType, got {entry:?}"
        );
        assert_eq!(
            member(entry, "connectorDescription"),
            Some(case.description),
            "case {case:?}: expected the application's published name, got {entry:?}"
        );
        for stated_as_the_provider in ["connectorOwner", "registeredBy"] {
            assert_eq!(
                member(entry, stated_as_the_provider),
                Some(MANAGED_CONNECTOR_OWNER),
                "case {case:?}: expected {stated_as_the_provider} to state the provider, got \
                 {entry:?}"
            );
        }
        assert_eq!(
            member(entry, "connectorVersion"),
            Some(MANAGED_CONNECTOR_VERSION),
            "case {case:?}: expected the service-published version, got {entry:?}"
        );
        assert_eq!(
            modes(entry),
            case.modes
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<String>>(),
            "case {:?}: expected the modes {} is published for, got {entry:?}",
            case.case,
            case.token
        );
        // What a REGISTRATION fills is stated exactly where there was one: the provider's own
        // registrations carry the provisioning type of the function behind them and the instant
        // they were made, and a connector published under a modelled type carries neither.
        let provisioning = member(entry, "connectorProvisioningType");
        let registered_at = entry.get("registeredAt");
        match case.family {
            Family::Modelled => {
                assert_eq!(
                    provisioning, None,
                    "case {case:?}: nobody provisioned this connector, got {entry:?}"
                );
                assert!(
                    registered_at.is_none(),
                    "case {case:?}: nobody registered this connector, got {entry:?}"
                );
            }
            Family::Provisioned => {
                assert_eq!(
                    provisioning,
                    Some(PROVISIONED_CONNECTOR_PROVISIONING_TYPE),
                    "case {case:?}: expected the provisioning type of the function behind it, got \
                     {entry:?}"
                );
                assert!(
                    registered_at.is_some_and(|at| at.as_f64().is_some_and(|at| at > 0.0)
                        || at.as_str().is_some_and(|at| !at.is_empty())),
                    "case {case:?}: expected the instant its registration was made, got {entry:?}"
                );
            }
        }
        // Nothing published these members for either family: no caller's connector declared an
        // application type or the data transfer types it handles.
        for undeclared in ["applicationType", "supportedDataTransferTypes"] {
            assert!(
                entry.get(undeclared).is_none(),
                "case {case:?}: nothing declared {undeclared}, got {entry:?}"
            );
        }
    }
}

/// The whole catalog, not the rows above: the listing publishes every row of the published
/// catalog exactly once, in the order that catalog publishes them, under a label the model
/// admits — and it is not the modelled connector enum, because it carries connectors the
/// provider registered itself, which that enum has no value for.
#[tokio::test]
async fn the_whole_published_catalog_is_listed_once_each_in_its_published_order() {
    let router = appflow();
    let listed = every_listed(&router).await;

    let published = labels(&listed);
    let expected: Vec<String> = managed_connector_catalog()
        .into_iter()
        .filter_map(|detail| detail.connector_label)
        .collect();
    assert_eq!(
        published, expected,
        "expected the catalog in its published order, got {published:?}"
    );
    assert_eq!(
        published.len(),
        PUBLISHED_CONNECTOR_CATALOG.len(),
        "expected one entry per row of the published catalog, got {published:?}"
    );

    for label in &published {
        assert!(
            is_a_modelled_label(label),
            "case {label:?}: expected a label the model admits, got {label:?}"
        );
        assert_eq!(
            published.iter().filter(|held| *held == label).count(),
            1,
            "case {label:?}: expected it published once, got {published:?}"
        );
        let entry = entry_for(&listed, label).expect("a label the listing just reported");
        assert!(
            !modes(entry).is_empty(),
            "case {label:?}: expected the directions it is published for, got {entry:?}"
        );
    }

    // The catalog is the provider's own, not the modelled enum: it carries connectors of the
    // registered family, so it is longer than the table of modelled connectors.
    let provider_registered: Vec<&String> = published
        .iter()
        .filter(|label| {
            entry_for(&listed, label).is_some_and(|entry| {
                member(entry, "connectorType") == Some(CONNECTOR_TYPE_CUSTOM)
                    && member(entry, "connectorProvisioningType")
                        == Some(PROVISIONED_CONNECTOR_PROVISIONING_TYPE)
            })
        })
        .collect();
    assert!(
        !provider_registered.is_empty(),
        "expected the connectors the provider registered itself, got {published:?}"
    );
    assert!(
        published.len() > VENDED_CONNECTORS.len(),
        "expected a catalog longer than the modelled connector table, got {published:?}"
    );
}

/// Listing the connectors is a report: the catalog a later reader sees is the one the first
/// reader saw, instant of registration included, however many times it is read and whichever
/// engine serves it.
#[tokio::test]
async fn reading_the_listing_leaves_the_catalog_as_it_found_it() {
    let router = appflow();
    let first = every_listed(&router).await;
    let again = every_listed(&router).await;
    assert_eq!(
        first, again,
        "expected the same catalog on a second read, got {again:?}"
    );

    // A second service on a second engine publishes the same catalog: it is a property of the
    // service, so nothing an account did to the first store can have written it.
    let elsewhere = every_listed(&appflow()).await;
    assert_eq!(
        labels(&elsewhere),
        labels(&first),
        "expected the same catalog from a second store, got {elsewhere:?}"
    );
}
