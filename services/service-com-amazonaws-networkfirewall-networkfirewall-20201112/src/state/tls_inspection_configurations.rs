// SPDX-License-Identifier: CC0-1.0

//! TLS inspection configurations, as persisted, and every projection from one
//! onto a modelled shape.
//!
//! A TLS inspection configuration is a resource of its own: it is created, read,
//! updated, deleted and listed by its own `…TLSInspectionConfiguration`
//! operations, and `TLSInspectionConfigurationResponse$TLSInspectionConfigurationArn`
//! names it, so its ARN carries its own resource type
//! ([`ARN_TYPE_TLS_INSPECTION_CONFIGURATION`]) and its own name space.
//!
//! A firewall policy only POINTS at one — `FirewallPolicy$TLSInspectionConfigurationArn`
//! and `FirewallPolicyV2$TLSInspectionConfigurationArn` are "the Amazon Resource
//! Name (ARN) of the TLS inspection configuration" — so how many policies use a
//! configuration is READ from the policy stores
//! ([`ComAmazonawsNetworkfirewallNetworkfirewall20201112State::tls_inspection_configuration_associations`])
//! rather than kept as a counter beside the record, the same way a rule group's
//! associations are.
//!
//! The certificates a configuration names are Certificate Manager's resources,
//! not this service's: what this service holds is the reference, and the fact
//! that the reference exists is written where the service holding the
//! certificate can read it ([`super::certificate_consumers`]).

use std::time::SystemTime;

use super::{as_date_time, ComAmazonawsNetworkfirewallNetworkfirewall20201112State};
use crate::ops::types::{
    EncryptionConfiguration, ServerCertificateConfiguration, Tag, TLSInspectionConfiguration,
    TLSInspectionConfigurationMetadata, TLSInspectionConfigurationResponse, TlsCertificateData,
};

/// The ARN resource type a TLS inspection configuration carries
/// (`tls-configuration/<name>`), the type its own ARN names and the one a
/// reference to it may carry.
pub const ARN_TYPE_TLS_INSPECTION_CONFIGURATION: &str = "tls-configuration";

/// `arn:aws:network-firewall:<region>:<account>:tls-configuration/<name>`, the
/// ARN of the TLS inspection configuration `name`
/// ([`ARN_TYPE_TLS_INSPECTION_CONFIGURATION`]).
pub fn tls_inspection_configuration_arn(region: &str, name: &str) -> String {
    emulator_server::emulator_arn(
        super::ARN_NAMESPACE,
        region,
        &format!("{ARN_TYPE_TLS_INSPECTION_CONFIGURATION}/{name}"),
    )
}

/// The listing kind
/// [`ListTLSInspectionConfigurations`](crate::ops::list_tls_inspection_configurations)
/// stamps on its cursors. See [`super::PAGE_KIND_FIREWALLS`].
pub const PAGE_KIND_TLS_INSPECTION_CONFIGURATIONS: &str = "tls-inspection-configurations";

/// How many TLS inspection configurations this emulator keeps. See
/// [`super::MAX_STORED_FIREWALLS`].
pub const MAX_STORED_TLS_INSPECTION_CONFIGURATIONS: usize = 1_000;

/// How many entries any one list inside a retained `TLSInspectionConfiguration`
/// document may carry.
///
/// CHOSEN, not an AWS quota: the model puts no length constraint on a server
/// certificate configuration's certificate list, on its scopes, or on a scope's
/// address, port and protocol lists, so one request could otherwise make a single
/// retained record arbitrarily large. The only list the model does bound is a
/// scope's `DomainMatch$Domains` (`@length` 1..50), which the boundary validator
/// already holds. This ceiling is far above any real configuration, and a request
/// past it is refused with the limit the writing operation models.
pub const MAX_TLS_INSPECTION_LIST_ENTRIES: usize = 64;

/// How many `ServerCertificateConfigurations` entries a TLS inspection
/// configuration carries: exactly one.
///
/// `TLSInspectionConfiguration$ServerCertificateConfigurations` "lists the server
/// certificate configurations that are associated with the TLS configuration",
/// and one configuration carries the certificates for both directions of
/// inspection at once — "you can configure `ServerCertificates` for inbound
/// SSL/TLS inspection, a `CertificateAuthorityArn` for outbound SSL/TLS
/// inspection, or both"
/// (`smithy_query(query="doc",shape="ServerCertificateConfiguration")`) — so a
/// document carrying none configures no inspection at all and one carrying
/// several says the same thing more than once. The model puts no length
/// constraint on the list, so the writing operations are what hold it to this
/// count.
pub const SERVER_CERTIFICATE_CONFIGURATIONS: usize = 1;

/// What a TLS inspection configuration that does not carry exactly
/// [`SERVER_CERTIFICATE_CONFIGURATIONS`] server certificate configuration is
/// refused with.
///
/// The defect is a property of the submitted document, so the message names the
/// member and the count it has to carry and nothing from the request.
pub const SERVER_CERTIFICATE_CONFIGURATIONS_MESSAGE: &str =
    "Exactly one ServerCertificateConfiguration must be set";

/// Why the server certificate configurations `configuration` carries cannot be
/// served, or `None` when it carries exactly one.
pub fn server_certificate_configurations_breach(
    configuration: &TLSInspectionConfiguration,
) -> Option<String> {
    (server_certificate_configurations(configuration).count() != SERVER_CERTIFICATE_CONFIGURATIONS)
        .then(|| SERVER_CERTIFICATE_CONFIGURATIONS_MESSAGE.to_string())
}

/// What an update that would give a firewall policy a TLS inspection
/// configuration it did not have, or take away the one it had, is refused with.
///
/// The defect is a property of the transition, not of any value in the request,
/// so the text carries nothing from it.
pub const INSPECTION_BINDING_MESSAGE: &str =
    "TLS inspection configuration can't be added or removed when updating your firewall policy";

/// Why the TLS inspection binding the submitted policy document carries cannot
/// be served against the `stored` one, or `None` when the update keeps the
/// binding's PRESENCE as it is.
///
/// "You can't add or remove a TLSInspectionConfiguration after you create a
/// firewall policy. However, you can replace an existing TLS inspection
/// configuration with another TLSInspectionConfiguration"
/// (`UpdateFirewallPolicyRequest$FirewallPolicy`): whether a policy inspects TLS
/// at all is fixed when it is created, so an update may only SWAP one
/// configuration ARN for another. Only presence is compared — an update naming
/// another ARN, or the same one again, proceeds.
pub fn inspection_binding_breach(stored: Option<&str>, submitted: Option<&str>) -> Option<String> {
    (stored.is_some() != submitted.is_some()).then(|| INSPECTION_BINDING_MESSAGE.to_string())
}

/// The first list in `configuration` that exceeds
/// [`MAX_TLS_INSPECTION_LIST_ENTRIES`], named with its length, or `None` when the
/// document is within bounds.
pub fn document_breach(configuration: &TLSInspectionConfiguration) -> Option<String> {
    for entry in server_certificate_configurations(configuration) {
        let lists = [
            (
                "ServerCertificates",
                entry.server_certificates.as_ref().map_or(0, Vec::len),
            ),
            ("Scopes", entry.scopes.as_ref().map_or(0, Vec::len)),
        ];
        if let Some(breach) = first_breach("ServerCertificateConfigurations", lists) {
            return Some(breach);
        }
        for scope in entry.scopes.iter().flatten() {
            let lists = [
                ("Sources", scope.sources.as_ref().map_or(0, Vec::len)),
                (
                    "Destinations",
                    scope.destinations.as_ref().map_or(0, Vec::len),
                ),
                (
                    "SourcePorts",
                    scope.source_ports.as_ref().map_or(0, Vec::len),
                ),
                (
                    "DestinationPorts",
                    scope.destination_ports.as_ref().map_or(0, Vec::len),
                ),
                ("Protocols", scope.protocols.as_ref().map_or(0, Vec::len)),
            ];
            if let Some(breach) = first_breach("ServerCertificateScopes", lists) {
                return Some(breach);
            }
        }
    }
    None
}

/// The first of `lists` that is over the ceiling, named under `owner` with its
/// length — the same shape the firewall policy's own document bound is reported
/// in ([`super::policy_document_breach`]).
fn first_breach<const N: usize>(owner: &str, lists: [(&str, usize); N]) -> Option<String> {
    lists
        .into_iter()
        .find(|(_, length)| *length > MAX_TLS_INSPECTION_LIST_ENTRIES)
        .map(|(member, length)| {
            format!(
                "{owner}.{member} has {length} entries; at most \
                 {MAX_TLS_INSPECTION_LIST_ENTRIES} are allowed."
            )
        })
}

/// The server certificate configurations `configuration` carries.
fn server_certificate_configurations(
    configuration: &TLSInspectionConfiguration,
) -> impl Iterator<Item = &ServerCertificateConfiguration> {
    configuration
        .server_certificate_configurations
        .iter()
        .flatten()
}

/// Every Certificate Manager certificate ARN `configuration` references: the
/// server certificates it presents for inbound inspection and the CA certificate
/// it signs with for outbound inspection.
///
/// Both members name an ACM certificate — `ServerCertificate$ResourceArn` is the
/// certificate presented, and `ServerCertificateConfiguration$CertificateAuthorityArn`
/// is "the Amazon Resource Name (ARN) of the imported certificate authority (CA)
/// certificate within Certificate Manager (ACM)" — so they are the references the
/// service that HOLDS those certificates has to see
/// ([`super::certificate_consumers`]).
pub fn referenced_certificate_arns(configuration: &TLSInspectionConfiguration) -> Vec<String> {
    let mut referenced = Vec::new();
    for entry in server_certificate_configurations(configuration) {
        referenced.extend(
            entry
                .server_certificates
                .iter()
                .flatten()
                .filter_map(|certificate| certificate.resource_arn.clone()),
        );
        referenced.extend(entry.certificate_authority_arn.clone());
    }
    referenced
}

/// The certificates a TLS inspection configuration presents for INBOUND
/// inspection, as `TLSInspectionConfigurationResponse$Certificates` reports them.
///
/// `TlsCertificateData` "contains metadata about an Certificate Manager
/// certificate", of which the ARN is the part this service holds: the
/// certificate's serial and status are facts of the service that issued and holds
/// it, so neither is reported here rather than being invented.
fn presented_certificates(
    configuration: &TLSInspectionConfiguration,
) -> Option<Vec<TlsCertificateData>> {
    let presented: Vec<TlsCertificateData> = server_certificate_configurations(configuration)
        .flat_map(|entry| entry.server_certificates.iter().flatten())
        .filter_map(|certificate| certificate.resource_arn.as_ref())
        .map(|arn| TlsCertificateData {
            certificate_arn: Some(arn.clone()),
            ..TlsCertificateData::default()
        })
        .collect();
    (!presented.is_empty()).then_some(presented)
}

/// The CA certificate a TLS inspection configuration signs OUTBOUND traffic
/// with, as `TLSInspectionConfigurationResponse$CertificateAuthority` reports it.
/// See [`presented_certificates`] for why only the ARN is reported.
fn certificate_authority(
    configuration: &TLSInspectionConfiguration,
) -> Option<TlsCertificateData> {
    server_certificate_configurations(configuration)
        .find_map(|entry| entry.certificate_authority_arn.as_ref())
        .map(|arn| TlsCertificateData {
            certificate_arn: Some(arn.clone()),
            ..TlsCertificateData::default()
        })
}

/// A TLS inspection configuration, as persisted. Every member
/// `TLSInspectionConfigurationResponse` reports is read back from here.
#[derive(Debug, Clone)]
pub struct TLSInspectionConfigurationRecord {
    /// `TLSInspectionConfigurationResponse.TLSInspectionConfigurationName`.
    pub configuration_name: String,
    /// `TLSInspectionConfigurationResponse.TLSInspectionConfigurationArn`.
    pub configuration_arn: String,
    /// `TLSInspectionConfigurationResponse.TLSInspectionConfigurationId`.
    pub configuration_id: String,
    /// The configuration document itself, as `DescribeTLSInspectionConfiguration`
    /// returns it.
    pub configuration: TLSInspectionConfiguration,
    /// `TLSInspectionConfigurationResponse.Description`.
    pub description: Option<String>,
    /// `TLSInspectionConfigurationResponse.Tags`.
    pub tags: Option<Vec<Tag>>,
    /// `TLSInspectionConfigurationResponse.EncryptionConfiguration`.
    pub encryption_configuration: Option<EncryptionConfiguration>,
    /// A `ResourceStatus` member.
    pub status: String,
    /// The optimistic-locking token; re-minted on every mutation.
    pub update_token: String,
    /// `TLSInspectionConfigurationResponse.LastModifiedTime`.
    pub last_modified_time: SystemTime,
}

impl TLSInspectionConfigurationRecord {
    /// The `TLSInspectionConfigurationResponse` shape for this record.
    ///
    /// `associations` is how many firewall policies use this configuration; it is
    /// read from the policy stores, so it is passed in rather than held on the
    /// record (see
    /// [`ComAmazonawsNetworkfirewallNetworkfirewall20201112State::tls_inspection_configuration_associations`]).
    pub fn to_response(&self, associations: i32) -> TLSInspectionConfigurationResponse {
        TLSInspectionConfigurationResponse {
            tls_inspection_configuration_arn: self.configuration_arn.clone(),
            tls_inspection_configuration_name: self.configuration_name.clone(),
            tls_inspection_configuration_id: self.configuration_id.clone(),
            tls_inspection_configuration_status: Some(self.status.clone()),
            description: self.description.clone(),
            tags: self.tags.clone(),
            last_modified_time: Some(as_date_time(self.last_modified_time)),
            number_of_associations: Some(associations),
            encryption_configuration: self.encryption_configuration.clone(),
            certificates: presented_certificates(&self.configuration),
            certificate_authority: certificate_authority(&self.configuration),
        }
    }

    /// The `TLSInspectionConfigurationMetadata` entry
    /// `ListTLSInspectionConfigurations` reports.
    pub fn to_metadata(&self) -> TLSInspectionConfigurationMetadata {
        TLSInspectionConfigurationMetadata {
            name: Some(self.configuration_name.clone()),
            arn: Some(self.configuration_arn.clone()),
        }
    }
}

impl ComAmazonawsNetworkfirewallNetworkfirewall20201112State {
    /// The `TLSInspectionConfigurationName` the given name and/or ARN identifies.
    ///
    /// Every operation that identifies a TLS inspection configuration takes the
    /// same pair — "you must specify the ARN or the name, and you can specify
    /// both" (`DescribeTLSInspectionConfigurationRequest$TLSInspectionConfigurationArn`)
    /// — so the read, the update and the delete resolve it the one way.
    pub fn resolve_tls_inspection_configuration(
        &self,
        name: Option<&str>,
        arn: Option<&str>,
    ) -> Result<String, super::ResolveError> {
        super::resolve(
            &self.tls_inspection_configuration_arn_index,
            name,
            name,
            arn,
            &[ARN_TYPE_TLS_INSPECTION_CONFIGURATION],
            |key| self.tls_inspection_configurations.contains_key(key),
        )
    }

    /// How many stored firewall policies use the TLS inspection configuration
    /// `configuration_arn` names.
    ///
    /// `TLSInspectionConfigurationResponse$NumberOfAssociations` is "the number of
    /// firewall policies that use this TLS inspection configuration", and a policy
    /// uses one by naming its ARN — in `FirewallPolicy.TLSInspectionConfigurationArn`
    /// or in the Next Generation document's member of the same name — so the count
    /// is READ from the policy stores rather than kept as a counter beside the
    /// record: a policy created, updated or deleted changes which configuration it
    /// names, and a derived count cannot drift from the documents it is derived
    /// from.
    ///
    /// READ ONLY: it reports what the policy writes left behind and changes
    /// nothing a later caller sees.
    pub fn tls_inspection_configuration_associations(&self, configuration_arn: &str) -> i32 {
        let using = self
            .firewall_policies
            .values()
            .filter(|record| {
                record.policy.tls_inspection_configuration_arn.as_deref()
                    == Some(configuration_arn)
            })
            .count()
            + self
                .firewall_policies_v2
                .values()
                .filter(|record| {
                    record.policy.tls_inspection_configuration_arn.as_deref()
                        == Some(configuration_arn)
                })
                .count();
        i32::try_from(using).unwrap_or(i32::MAX)
    }
}
