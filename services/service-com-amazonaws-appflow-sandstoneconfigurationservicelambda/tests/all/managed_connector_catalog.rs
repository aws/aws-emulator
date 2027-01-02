// SPDX-License-Identifier: CC0-1.0

//! The catalog of AWS-MANAGED connectors `ListConnectors` publishes, end to end over HTTP.
//!
//! RULE: `ListConnectors` publishes every connector a caller can build a flow with — one
//! `ConnectorDetail` per connector Amazon Web Services manages, stating the UPPER-CASE token
//! AppFlow publishes that connector as under `connectorName`, `connectorLabel` and
//! `connectorType`, the application it reaches under `connectorDescription`, `AWS` as both the
//! owner and the registrar, one service-published version, and the connection modes that
//! connector's own capability record says a flow may use it in — merged with the custom
//! connectors this account registered. A managed connector is not one a caller deployed, so the
//! members a REGISTRATION fills (`applicationType`, `connectorProvisioningType`, `registeredAt`,
//! `supportedDataTransferTypes`) are absent from its entry.
//!
//! The rows differ along what the rule generalises over: the DIRECTIONS the connector supports
//! (read only, written only, both), whether AppFlow publishes it under a token that is not the
//! modelled `ConnectorType` spelling, and whether the application's published name is the
//! service's own product name. The table's source is the model's own connector enum
//! (`smithy_query(query="shape", shape="ConnectorType")`) together with the capability record
//! each connector carries in the service's catalog (`state::VENDED_CONNECTORS`), and it includes
//! connectors no divergence was reported against (`SALESFORCE`, `EVENTBRIDGE`, `PARDOT`,
//! `SAPODATA`), so the rule is not asserted only where it was first noticed. The invariant
//! cases then assert it over the WHOLE catalog rather than over these rows alone.
//!
//! The harness (`call`, `Answer`) is the one `flow_lifecycle` drives the service with, so these
//! cases reach the service exactly the way a client does.

use serde_json::{json, Value};
use service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::state::{
    managed_connector_catalog, managed_connector_token, service_state, CONNECTOR_MODE_DESTINATION,
    CONNECTOR_MODE_SOURCE, CONNECTOR_TYPE_CUSTOM, CONNECTOR_TYPE_CUSTOM_TOKEN,
    MANAGED_CONNECTOR_OWNER, MANAGED_CONNECTOR_VERSION, VENDED_CONNECTORS,
};
use smithy_server_runtime::MultiServiceRouter;

use super::flow_lifecycle::{appflow, appflow_with_engine, call, Answer};

/// The HTTP bindings of the operations these cases drive
/// (`smithy_query(query="operation", operation="ListConnectors,RegisterConnector")`: POST, each
/// on its own URI).
const LIST_CONNECTORS: &str = "/list-connectors";
const REGISTER_CONNECTOR: &str = "/register-connector";

/// The one provisioning type the model declares
/// (`smithy_query(query="shape", shape="ConnectorProvisioningType")`: `LAMBDA`).
const LAMBDA: &str = "LAMBDA";

/// One connector Amazon Web Services manages, as the catalog has to publish it.
#[derive(Debug)]
struct Managed {
    case: &'static str,
    /// The token `connectorName`, `connectorLabel` and `connectorType` must all state.
    token: &'static str,
    /// The application the connector reaches, as `connectorDescription` must name it.
    description: &'static str,
    /// The modes the entry must carry, in order.
    modes: &'static [&'static str],
}

/// The rows this suite asserts entry by entry.
const MANAGED: &[Managed] = &[
    // Read only.
    Managed {
        case: "a connector a flow can only read from",
        token: "SLACK",
        description: "Slack",
        modes: &[CONNECTOR_MODE_SOURCE],
    },
    Managed {
        case: "a read-only connector whose application name carries a space",
        token: "GOOGLEANALYTICS",
        description: "Google Analytics",
        modes: &[CONNECTOR_MODE_SOURCE],
    },
    Managed {
        case: "a read-only connector no divergence named",
        token: "PARDOT",
        description: "Salesforce Pardot",
        modes: &[CONNECTOR_MODE_SOURCE],
    },
    // Written only.
    Managed {
        case: "a connector a flow can only write to",
        token: "SNOWFLAKE",
        description: "Snowflake",
        modes: &[CONNECTOR_MODE_DESTINATION],
    },
    Managed {
        case: "a write-only connector of the provider's own",
        token: "REDSHIFT",
        description: "Amazon Redshift",
        modes: &[CONNECTOR_MODE_DESTINATION],
    },
    Managed {
        case: "a write-only connector no divergence named",
        token: "EVENTBRIDGE",
        description: "Amazon EventBridge",
        modes: &[CONNECTOR_MODE_DESTINATION],
    },
    Managed {
        case: "a connector published under a token that is not its modelled spelling",
        token: "LOCKE",
        description: "AWS Locke",
        modes: &[CONNECTOR_MODE_DESTINATION],
    },
    Managed {
        case: "a connector the catalog names as the provider's own product",
        token: "CUSTOMERPROFILES",
        description: "Customer Profiles",
        modes: &[CONNECTOR_MODE_DESTINATION],
    },
    // Read and written.
    Managed {
        case: "a connector a flow can read from and write to",
        token: "S3",
        description: "Amazon S3",
        modes: &[CONNECTOR_MODE_SOURCE, CONNECTOR_MODE_DESTINATION],
    },
    Managed {
        case: "a two-way connector reached over a private link",
        token: "SAPODATA",
        description: "SAP OData",
        modes: &[CONNECTOR_MODE_SOURCE, CONNECTOR_MODE_DESTINATION],
    },
    Managed {
        case: "a two-way connector no divergence named",
        token: "SALESFORCE",
        description: "Salesforce",
        modes: &[CONNECTOR_MODE_SOURCE, CONNECTOR_MODE_DESTINATION],
    },
];

/// Every entry of the listing, following the cursor to the end, so a case judges the listing
/// rather than one page of it.
async fn every_listed(router: &MultiServiceRouter, max_results: Option<i64>) -> Vec<Value> {
    let mut listed: Vec<Value> = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut body = json!({});
        if let Some(max_results) = max_results {
            body["maxResults"] = json!(max_results);
        }
        if let Some(token) = &next_token {
            body["nextToken"] = json!(token);
        }
        let answer = call(router, LIST_CONNECTORS, &body).await;
        assert!(
            answer.is_ok(),
            "case maxResults={max_results:?}: expected HTTP 200 from the listing, got {answer:?}"
        );
        listed.extend(
            answer
                .get("connectors")
                .as_array()
                .cloned()
                .unwrap_or_default(),
        );
        // The listing of a bounded catalog and a bounded store ends: a cursor that kept being
        // issued would loop here forever, so one answer per connector plus the last bounds it.
        assert!(
            listed.len() <= managed_connector_catalog().len() + 8,
            "case maxResults={max_results:?}: the listing did not end, {} entries so far",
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

/// Register one custom connector under `label`, as a client deploying one does.
async fn register(router: &MultiServiceRouter, label: &str) -> Answer {
    call(
        router,
        REGISTER_CONNECTOR,
        &json!({
            "connectorLabel": label,
            "connectorProvisioningType": LAMBDA,
            "connectorProvisioningConfig": {
                "lambda": {
                    "lambdaArn": format!("arn:aws:lambda:us-east-1:000000000000:function:{label}"),
                },
            },
            "description": "a connector this suite registered",
        }),
    )
    .await
}

/// A request naming no paging argument is served the catalog of managed connectors: every row
/// is published, with the token, the application name, the owner, the version and the modes the
/// rule states, and with none of the members a registration fills.
#[tokio::test]
async fn the_listing_publishes_the_catalog_amazon_web_services_manages() {
    let router = appflow();
    let listed = every_listed(&router, None).await;

    for case in MANAGED {
        let Some(entry) = entry_for(&listed, case.token) else {
            panic!(
                "case {case:?}: expected the catalog to publish this connector, got {:?}",
                listed
                    .iter()
                    .filter_map(|entry| member(entry, "connectorLabel"))
                    .collect::<Vec<&str>>()
            );
        };
        // One token, stated by every member that names the connector.
        for named_by in ["connectorName", "connectorLabel", "connectorType"] {
            assert_eq!(
                member(entry, named_by),
                Some(case.token),
                "case {case:?}: expected {named_by} to state the published token, got {entry:?}"
            );
        }
        assert_eq!(
            member(entry, "connectorDescription"),
            Some(case.description),
            "case {case:?}: expected the application's published name, got {entry:?}"
        );
        assert_eq!(
            member(entry, "connectorOwner"),
            Some(MANAGED_CONNECTOR_OWNER),
            "case {case:?}: expected the provider as the owner, got {entry:?}"
        );
        assert_eq!(
            member(entry, "registeredBy"),
            Some(MANAGED_CONNECTOR_OWNER),
            "case {case:?}: expected the provider as the registrar, got {entry:?}"
        );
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
            "case {:?}: expected the modes {} supports, got {entry:?}",
            case.case,
            case.token
        );
        // Nobody registered a managed connector, so nothing a registration fills is stated.
        for unregistered in [
            "applicationType",
            "connectorProvisioningType",
            "registeredAt",
            "supportedDataTransferTypes",
        ] {
            assert!(
                entry.get(unregistered).is_none(),
                "case {case:?}: a managed connector states no {unregistered}, got {entry:?}"
            );
        }
    }
}

/// The whole catalog, not only the rows above: the listing publishes one entry per connector the
/// service's capability records describe, each under the upper-case token AppFlow publishes it
/// as, with the modes that connector's own record states — and no entry for the
/// custom-connector family, which names a connector a caller registers rather than a managed
/// one.
#[tokio::test]
async fn every_managed_connector_is_published_once_and_agrees_with_its_capabilities() {
    let router = appflow();
    let listed = every_listed(&router, None).await;

    for connector in &VENDED_CONNECTORS {
        let case = connector.connector_type;
        let token = managed_connector_token(case);
        let Some(entry) = entry_for(&listed, &token) else {
            panic!("case {case:?}: expected {token:?} in the listing, got {listed:?}");
        };
        assert_eq!(
            token,
            token.to_uppercase(),
            "case {case:?}: expected an upper-case token, got {token:?}"
        );
        let reported = modes(entry);
        assert_eq!(
            reported.contains(&CONNECTOR_MODE_SOURCE.to_string()),
            connector.can_use_as_source,
            "case {case:?}: the published modes {reported:?} disagree with {connector:?}"
        );
        assert_eq!(
            reported.contains(&CONNECTOR_MODE_DESTINATION.to_string()),
            connector.can_use_as_destination,
            "case {case:?}: the published modes {reported:?} disagree with {connector:?}"
        );
        assert_eq!(
            listed
                .iter()
                .filter(|entry| member(entry, "connectorLabel") == Some(token.as_str()))
                .count(),
            1,
            "case {case:?}: expected {token:?} published once, got {listed:?}"
        );
    }

    assert_eq!(
        listed.len(),
        managed_connector_catalog().len(),
        "expected the whole catalog and nothing else on a fresh account, got {listed:?}"
    );
    for family in [CONNECTOR_TYPE_CUSTOM, CONNECTOR_TYPE_CUSTOM_TOKEN] {
        assert!(
            entry_for(&listed, family).is_none(),
            "case {family:?}: the family of a caller's own connectors is no managed connector, \
             got {listed:?}"
        );
    }
}

/// The listing is the two families together: the connectors this account registered are
/// published beside the managed catalog, each family stating its own type, and reading the
/// listing changes nothing in the store.
#[tokio::test]
async fn the_listing_merges_the_catalog_with_this_accounts_registrations() {
    let (router, engine) = appflow_with_engine();
    let labels = ["AcmeCrm", "BetaWarehouse"];
    for label in labels {
        let registered = register(&router, label).await;
        assert!(
            registered.is_ok(),
            "case {label:?}: expected the register to be served, got {registered:?}"
        );
    }

    let listed = every_listed(&router, None).await;
    for label in labels {
        let Some(entry) = entry_for(&listed, label) else {
            panic!("case {label:?}: expected the registration in the listing, got {listed:?}");
        };
        assert_eq!(
            member(entry, "connectorType"),
            Some(CONNECTOR_TYPE_CUSTOM),
            "case {label:?}: expected a registration to state its own family, got {entry:?}"
        );
    }
    assert!(
        entry_for(&listed, "S3").is_some(),
        "expected the managed catalog beside the registrations, got {listed:?}"
    );
    assert_eq!(
        listed.len(),
        managed_connector_catalog().len() + labels.len(),
        "expected the catalog and both registrations, got {listed:?}"
    );

    // Reading the listing is a report, not a change: the store still holds exactly the two
    // registrations, and nothing of the catalog was written into it.
    let state = service_state(&*engine).expect("the AppFlow store is on this engine");
    let stored: Vec<String> = state.lock().registered_connectors.keys().cloned().collect();
    assert_eq!(
        stored,
        labels.map(str::to_string).to_vec(),
        "after listing the connectors the store holds {stored:?}"
    );
}

/// Paging cuts the merged listing and nothing else: whatever page size is asked for, following
/// the cursors reports every connector of both families exactly once, in the order the listing
/// publishes them.
#[tokio::test]
async fn paging_reports_the_merged_listing_exactly_once() {
    let router = appflow();
    let label = "AcmeCrm";
    assert!(
        register(&router, label).await.is_ok(),
        "case {label:?}: expected the register to be served"
    );

    let whole: Vec<Option<String>> = every_listed(&router, None)
        .await
        .iter()
        .map(|entry| member(entry, "connectorLabel").map(ToString::to_string))
        .collect();
    // The published bounds of `MaxResults` (range 1..100), one page between them, and one that
    // cuts the catalog at its last entry.
    for page_size in [1, 7, VENDED_CONNECTORS.len() as i64, 100] {
        let paged: Vec<Option<String>> = every_listed(&router, Some(page_size))
            .await
            .iter()
            .map(|entry| member(entry, "connectorLabel").map(ToString::to_string))
            .collect();
        assert_eq!(
            paged, whole,
            "case maxResults={page_size}: expected the same listing as an unpaged request, got \
             {paged:?}"
        );
    }
}
