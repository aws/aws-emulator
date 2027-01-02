// SPDX-License-Identifier: CC0-1.0

//! The catalog of connectors Amazon Web Services PUBLISHES: the connectors every account can
//! build a flow with without registering anything of its own.
//!
//! A connector is either one the provider publishes — a property of the service, the same for
//! every caller — or one an account registered (`RegisterConnector`, held per account in
//! [`super::ComAmazonawsAppflowSandstoneconfigurationservicelambdaState::registered_connectors`]).
//! This module is the first family as a LISTING of connectors reports it, and the catalog it
//! publishes is a table of its OWN ([`PUBLISHED_CONNECTOR_CATALOG`]) rather than a projection of
//! the modelled `ConnectorType` enum: the provider publishes connectors the enum has no value
//! for, publishes one application under more than one token, and publishes them in an order of
//! its own, none of which a listing derived from the enum can state.
//!
//! A published connector comes in two families, because the provider ships connectors two ways:
//!
//! * one published under a modelled connector type ([`PublishedConnector::Modelled`]), whose
//!   capabilities are projected from that connector's own record ([`super::VendedConnector`]) so
//!   an entry cannot claim a direction the rest of the service denies, and which carries none of
//!   the members a REGISTRATION fills — nobody deployed it;
//! * one the provider REGISTERED itself as a Lambda-provisioned custom connector
//!   ([`PublishedConnector::Provisioned`]), which the provider publishes under the
//!   custom-connector type with the provisioning type of the function behind it and the instant
//!   its registration was made, exactly as a caller's own registration is reported.
//!
//! Recorded behaviour decides what the model does not state about a published entry: the
//! provider is stated as the account that owns and registered it ([`MANAGED_CONNECTOR_OWNER`])
//! at [`MANAGED_CONNECTOR_VERSION`], and it is reported under the token the provider publishes
//! it as rather than under the modelled spelling of its type.

use std::sync::OnceLock;
use std::time::SystemTime;

use crate::ops::types::ConnectorDetail;

/// Who owns a connector the provider publishes, and who registered it: the provider itself,
/// under the name every published entry of a listing carries.
///
/// Recorded behaviour — the model gives `ConnectorDetail$connectorOwner` and
/// `$registeredBy` no value of their own (`smithy_query(query="shape",
/// shape="ConnectorDetail")`: free-form strings) — and the same name for both, because a
/// connector the service publishes was put there by the service.
pub const MANAGED_CONNECTOR_OWNER: &str = "AWS";

/// The `connectorVersion` every published entry of a listing carries.
///
/// Recorded behaviour: a connector the provider publishes is versioned by the service rather
/// than by a caller's deployment, and the service publishes one version for all of them, where a
/// connector an ACCOUNT registered reports whatever version its own Lambda published
/// ([`super::PublishedConnectorContract`]).
pub const MANAGED_CONNECTOR_VERSION: &str = "1.0";

/// The provisioning type a connector the provider deployed as a Lambda function is published
/// under: the one value the model declares (`smithy_query(query="shape",
/// shape="ConnectorProvisioningType")`: `LAMBDA`, "The type of provisioning that the connector
/// supports, such as Lambda").
pub const PROVISIONED_CONNECTOR_PROVISIONING_TYPE: &str = "LAMBDA";

/// Each token a listing publishes a connector under with a `connectorDescription` that is not
/// the name AppFlow publishes for that connector's application elsewhere.
///
/// A published entry's `connectorDescription` is the human name of the application the connector
/// reaches, which for nearly every connector is the name AppFlow publishes for it
/// ([`super::VendedConnector::description`], what a `ConnectorConfiguration` describes it by).
/// Recorded behaviour for the two tokens that differ: the catalog names them as the service's
/// own products rather than as the applications they feed, so a client reading such an entry
/// sees these names. Keyed by the PUBLISHED token rather than by the connector type, because one
/// connector can be published under more than one token and each token carries its own name —
/// the Lookout for Metrics connector is published both under the service's own token for it and
/// under its modelled type, and only the first is named as the service's product.
pub const MANAGED_CONNECTOR_NAMES: [(&str, &str); 2] =
    [("LOCKE", "AWS Locke"), ("CUSTOMERPROFILES", "Customer Profiles")];

/// The prefix of the position a published entry of a listing is ordered and resumed at. Ordered
/// before [`REGISTRATION_POSITION`], so a listing reports the catalog the service publishes and
/// then the registrations the account holds.
const MANAGED_POSITION: &str = "aws-managed:";

/// The prefix of the position one of the account's own registrations is ordered and resumed at
/// (see [`MANAGED_POSITION`]).
const REGISTRATION_POSITION: &str = "registered:";

/// One connector the PROVIDER registered itself, published as a Lambda-provisioned custom
/// connector rather than as a modelled connector type.
#[derive(Debug, Clone, Copy)]
pub struct ProvisionedConnector {
    /// The token this connector is published under, which its `connectorLabel` and
    /// `connectorName` both state — the name a `CreateConnectorProfile` then asks for it by.
    /// Within `ConnectorLabel`'s `^[a-zA-Z0-9][\w!@#.-]+$` pattern
    /// (`smithy_query(query="shape", shape="ConnectorDetail")`), which admits no space.
    pub connector_label: &'static str,
    /// The application this connector reaches, as `connectorDescription` names it. Within
    /// `ConnectorDescription`'s `^[\w!@#\-.?,\s]*$` pattern.
    pub application: &'static str,
    /// The connection modes the provider publishes it for, in the order a listing reports them.
    pub connector_modes: &'static [&'static str],
}

/// What the catalog publishes at one position of a listing of connectors.
#[derive(Debug, Clone, Copy)]
pub enum PublishedConnector {
    /// A connector published under a modelled connector type: the connector whose capability
    /// record the entry is projected from, and the token the entry is published under.
    Modelled {
        /// The `ConnectorType` of the capability record in [`super::VENDED_CONNECTORS`] this
        /// entry reports.
        connector_type: &'static str,
        /// The token `connectorName`, `connectorLabel` and `connectorType` all state.
        published_as: &'static str,
    },
    /// A connector the provider registered itself.
    Provisioned(ProvisionedConnector),
}

/// A connector published under a modelled connector type, for [`PUBLISHED_CONNECTOR_CATALOG`].
const fn modelled(connector_type: &'static str, published_as: &'static str) -> PublishedConnector {
    PublishedConnector::Modelled {
        connector_type,
        published_as,
    }
}

/// A connector the provider registered itself and publishes for READING an application, for
/// [`PUBLISHED_CONNECTOR_CATALOG`] — the direction every connector the provider provisions with
/// a function of its own is published for.
const fn provisioned(connector_label: &'static str, application: &'static str) -> PublishedConnector {
    PublishedConnector::Provisioned(ProvisionedConnector {
        connector_label,
        application,
        connector_modes: &[super::CONNECTOR_MODE_SOURCE],
    })
}

/// The whole catalog the provider publishes, in the order a listing publishes it.
///
/// RECORDED membership and order: the model states nothing about which connectors a listing
/// carries or in what order (`smithy_query(query="operation", operation="ListConnectors")`
/// declares only the shapes), so this table is the catalog the provider publishes — the
/// connectors it ships under a modelled type, then the ones it ships as Lambda-provisioned
/// custom connectors, which are the applications AppFlow publishes support for that the modelled
/// `ConnectorType` enum has no value for. Stable across calls, which is what lets a cursor resume
/// at a position in it.
pub const PUBLISHED_CONNECTOR_CATALOG: &[PublishedConnector] = &[
    // The connectors published under a modelled connector type. The Lookout for Metrics
    // connector is published twice, once under its modelled type and once under the service's
    // own token for it ([`super::PUBLISHED_CONNECTOR_TOKENS`]).
    modelled("Salesforce", "SALESFORCE"),
    modelled("Singular", "SINGULAR"),
    modelled("Slack", "SLACK"),
    modelled("Redshift", "REDSHIFT"),
    modelled("S3", "S3"),
    modelled("Marketo", "MARKETO"),
    modelled("Googleanalytics", "GOOGLEANALYTICS"),
    modelled("Zendesk", "ZENDESK"),
    modelled("Servicenow", "SERVICENOW"),
    modelled("Datadog", "DATADOG"),
    modelled("Trendmicro", "TRENDMICRO"),
    modelled("LookoutMetrics", "LOOKOUTMETRICS"),
    modelled("Snowflake", "SNOWFLAKE"),
    modelled("Dynatrace", "DYNATRACE"),
    modelled("Infornexus", "INFORNEXUS"),
    modelled("Amplitude", "AMPLITUDE"),
    modelled("Veeva", "VEEVA"),
    modelled("EventBridge", "EVENTBRIDGE"),
    modelled("LookoutMetrics", "LOCKE"),
    modelled("Upsolver", "UPSOLVER"),
    modelled("Honeycode", "HONEYCODE"),
    modelled("CustomerProfiles", "CUSTOMERPROFILES"),
    modelled("SAPOData", "SAPODATA"),
    modelled("Pardot", "PARDOT"),
    // The connectors the provider registered itself, each reaching an application AppFlow
    // publishes support for through a function the provider deployed.
    provisioned("CircleCI", "CircleCI"),
    provisioned("MicrosoftTeams", "Microsoft Teams"),
    provisioned("Kustomer", "Kustomer"),
    provisioned("Asana", "Asana"),
    provisioned("DocusignMonitor", "Docusign Monitor"),
    provisioned("Domo", "Domo"),
    provisioned("FacebookAds", "Facebook Ads"),
    provisioned("FacebookPageInsights", "Facebook Page Insights"),
    provisioned("Freshdesk", "Freshdesk"),
    provisioned("Freshsales", "Freshsales"),
    provisioned("GitLab", "GitLab"),
    provisioned("GoogleAds", "Google Ads"),
    provisioned("GoogleAnalytics4", "Google Analytics 4"),
    provisioned("GoogleBigQuery", "Google BigQuery"),
    provisioned("GoogleSearchConsole", "Google Search Console"),
    provisioned("InstagramAds", "Instagram Ads"),
    provisioned("Intercom", "Intercom"),
    provisioned("JiraCloud", "Jira Cloud"),
    provisioned("LinkedInAds", "LinkedIn Ads"),
    provisioned("Mailchimp", "Mailchimp"),
    provisioned("MicrosoftDynamics365", "Microsoft Dynamics 365"),
    provisioned("MicrosoftSharePointOnline", "Microsoft SharePoint Online"),
    provisioned("Mixpanel", "Mixpanel"),
    provisioned("Monday", "monday.com"),
    provisioned("Okta", "Okta"),
    provisioned("PayPal", "PayPal"),
    provisioned("Pendo", "Pendo"),
    provisioned("Pipedrive", "Pipedrive"),
    provisioned("Productboard", "Productboard"),
    provisioned("QuickBooksOnline", "QuickBooks Online"),
    provisioned("SAPConcur", "SAP Concur"),
    provisioned("SalesforceMarketingCloud", "Salesforce Marketing Cloud"),
    provisioned("SendGrid", "Twilio SendGrid"),
    provisioned("Smartsheet", "Smartsheet"),
    provisioned("SnapchatAds", "Snapchat Ads"),
    provisioned("Stripe", "Stripe"),
    provisioned("Twilio", "Twilio"),
    provisioned("Typeform", "Typeform"),
    provisioned("WooCommerce", "WooCommerce"),
    provisioned("ZendeskChat", "Zendesk Chat"),
    provisioned("ZendeskSell", "Zendesk Sell"),
    provisioned("ZendeskSunshine", "Zendesk Sunshine"),
    provisioned("ZohoCRM", "Zoho CRM"),
    provisioned("Zoom", "Zoom"),
];

/// The token AppFlow reports a modelled connector's `connectorName`, `connectorLabel` and
/// `connectorType` under in a listing: the UPPER-CASE spelling of the token AppFlow publishes
/// that connector as ([`super::published_connector_token`], so the connector AppFlow publishes
/// under a token of its own is reported under that token and not under the modelled type).
///
/// Recorded behaviour, and the reason a listing states a token where the modelled
/// `ConnectorType` enum spells the same connector in mixed case: a client that filters a
/// listing for a connector is comparing against this spelling.
#[must_use]
pub fn managed_connector_token(connector_type: &str) -> String {
    super::published_connector_token(connector_type).to_uppercase()
}

/// What an entry published under `published_as` describes the connector as: the override
/// [`MANAGED_CONNECTOR_NAMES`] states for that token, and the name AppFlow publishes for the
/// application it reaches for every other token.
#[must_use]
pub fn managed_connector_name(
    published_as: &str,
    connector: &super::VendedConnector,
) -> &'static str {
    MANAGED_CONNECTOR_NAMES
        .iter()
        .find(|(token, _)| *token == published_as)
        .map_or(connector.description, |(_, name)| *name)
}

/// The connection modes a modelled connector supports, in the order a listing reports them:
/// reading from the application before writing to it, and only the directions that connector's
/// own capability record says a flow can use it in.
#[must_use]
pub fn managed_connector_modes(connector: &super::VendedConnector) -> Vec<String> {
    let mut modes: Vec<String> = Vec::with_capacity(2);
    if connector.can_use_as_source {
        modes.push(super::CONNECTOR_MODE_SOURCE.to_string());
    }
    if connector.can_use_as_destination {
        modes.push(super::CONNECTOR_MODE_DESTINATION.to_string());
    }
    modes
}

/// WHEN the registrations the provider made itself are reported as made.
///
/// A connector the provider registered carries the instant of its registration, the way an
/// account's own registration carries the instant `RegisterConnector` was served. Nothing in
/// this emulator served those registrations, so the catalog reports the instant it was first
/// published on this engine: one instant for the whole catalog, settled once and reported
/// unchanged afterwards, so reading a listing never changes what a later reader sees.
fn published_catalog_registered_at() -> SystemTime {
    static PUBLISHED_AT: OnceLock<SystemTime> = OnceLock::new();
    *PUBLISHED_AT.get_or_init(SystemTime::now)
}

/// One connector published under a modelled connector type, as a listing reports it.
///
/// Everything is projected from that connector's own record: the application it reaches and the
/// directions a flow may use it in. The members a REGISTRATION fills — `applicationType`,
/// `connectorProvisioningType`, `registeredAt` and `supportedDataTransferTypes` — are left
/// unset, because a connector published under a modelled type is not one anybody deployed and
/// nothing published them.
#[must_use]
pub fn managed_connector_detail(
    connector: &super::VendedConnector,
    published_as: &str,
) -> ConnectorDetail {
    ConnectorDetail {
        connector_description: Some(managed_connector_name(published_as, connector).to_string()),
        connector_name: Some(published_as.to_string()),
        connector_owner: Some(MANAGED_CONNECTOR_OWNER.to_string()),
        connector_version: Some(MANAGED_CONNECTOR_VERSION.to_string()),
        connector_type: Some(published_as.to_string()),
        connector_label: Some(published_as.to_string()),
        connector_modes: Some(managed_connector_modes(connector)),
        registered_by: Some(MANAGED_CONNECTOR_OWNER.to_string()),
        ..ConnectorDetail::default()
    }
}

/// One connector the provider registered itself, as a listing reports it: the custom-connector
/// family it belongs to, the provisioning type of the function behind it, the instant its
/// registration was made and the provider as both its owner and its registrar — the same members
/// an account's own registration is reported with, because that is what it is.
#[must_use]
pub fn provisioned_connector_detail(connector: &ProvisionedConnector) -> ConnectorDetail {
    ConnectorDetail {
        connector_description: Some(connector.application.to_string()),
        connector_name: Some(connector.connector_label.to_string()),
        connector_owner: Some(MANAGED_CONNECTOR_OWNER.to_string()),
        connector_version: Some(MANAGED_CONNECTOR_VERSION.to_string()),
        connector_type: Some(super::CONNECTOR_TYPE_CUSTOM.to_string()),
        connector_label: Some(connector.connector_label.to_string()),
        registered_at: Some(super::to_date_time(published_catalog_registered_at())),
        registered_by: Some(MANAGED_CONNECTOR_OWNER.to_string()),
        connector_provisioning_type: Some(PROVISIONED_CONNECTOR_PROVISIONING_TYPE.to_string()),
        connector_modes: Some(
            connector
                .connector_modes
                .iter()
                .map(|mode| (*mode).to_string())
                .collect(),
        ),
        ..ConnectorDetail::default()
    }
}

/// One entry of the published catalog, as a listing reports it — or `None` for an entry
/// published under a modelled type no capability record describes, which the service vends
/// nothing for and so publishes nothing about.
#[must_use]
pub fn published_connector_detail(published: &PublishedConnector) -> Option<ConnectorDetail> {
    match published {
        PublishedConnector::Modelled {
            connector_type,
            published_as,
        } => super::vended_connector(connector_type)
            .map(|connector| managed_connector_detail(connector, published_as)),
        PublishedConnector::Provisioned(connector) => Some(provisioned_connector_detail(connector)),
    }
}

/// The whole catalog the provider publishes, in the order a listing publishes it: one entry per
/// row of [`PUBLISHED_CONNECTOR_CATALOG`], in the order that table publishes them.
#[must_use]
pub fn managed_connector_catalog() -> Vec<ConnectorDetail> {
    PUBLISHED_CONNECTOR_CATALOG
        .iter()
        .filter_map(published_connector_detail)
        .collect()
}

/// The position the `index`th published entry of a listing is ordered and resumed at.
///
/// Zero padded, so the positions sort in the order the catalog publishes its entries however
/// many entries it holds, the way a fixture label is padded to sort in the order it is
/// numbered.
#[must_use]
pub fn managed_connector_position(index: usize) -> String {
    format!("{MANAGED_POSITION}{index:04}")
}

/// The position the registration held under `connector_label` is ordered and resumed at: after
/// every published entry, and among the registrations in the order of the label each is keyed
/// under.
#[must_use]
pub fn registered_connector_position(connector_label: &str) -> String {
    format!("{REGISTRATION_POSITION}{connector_label}")
}
