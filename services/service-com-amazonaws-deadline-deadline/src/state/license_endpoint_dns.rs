// SPDX-License-Identifier: CC0-1.0

//! Where a license endpoint is ANNOUNCED: the `dnsName` a read of one reports.
//!
//! A license endpoint is an INTERFACE VPC ENDPOINT: the create names the `vpcId`, the
//! `subnetIds` and the `securityGroupIds` the service provisions it into, and behind it sits
//! an endpoint service of this service's own that serves the licence plane.
//! `GetLicenseEndpointResponse$dnsName` is "the DNS name" of that interface endpoint — the
//! REGIONAL name PrivateLink publishes for it — so the member is an IDENTITY of the endpoint,
//! composed out of the identity of the resources behind it, and not a statement of which socket
//! this process listens on.
//!
//! RULE: the announced value is that interface endpoint's regional name, in the label structure
//! PrivateLink publishes such a name in:
//!
//! ```text
//! <vpc-endpoint-id>-<per-endpoint suffix>.<endpoint-service-id>.<region>.vpce.<zone>
//! ```
//!
//! * the `vpce-` and `vpce-svc-` labels and the `vpce` label ahead of the zone are FIXED text;
//! * the two hexadecimal ids and the per-endpoint suffix are this endpoint's own, minted with it
//!   and kept on its record ([`LicenseEndpointInterface`]), so two license endpoints announce two
//!   names and every read of one announces the name its create minted;
//! * the Region label is the Region the call was signed for — the same Region the endpoint's own
//!   ARN names ([`super::request_region`]);
//! * the ZONE the name is composed in is the one this emulator may announce a name of its OWN in
//!   ([`announced_zone_of_base`]) and never the partition DNS suffix PrivateLink publishes under:
//!   a name in a zone Amazon Web Services serves resolves nowhere near this process or, worse, at
//!   genuine infrastructure, so announcing one would send a licence client out of the emulated
//!   environment carrying the credentials it holds.
//!
//! RFC 6761 reserves `localhost` and "any names falling within `.localhost.`" for the loopback
//! interface the core binds its listeners on, so a name composed under the zone this emulator
//! announces in names this process's own interface — and an operator who serves this emulator
//! under a name of their own gets that name as the zone, where their own resolver answers it.
//!
//! The name carries NO port: it is a DNS name, the one member of the reply that can carry an
//! address, and the port a licence client dials is its own protocol's — the same reading the
//! tree takes of every modelled member carrying a bare hostname
//! ([`addressing::announced_dns_host`]).
//!
//! Read off the SERVED base rather than off the host a request stated: which zone this emulator
//! may announce in is a property of the PROCESS, and a caller-written host would otherwise decide
//! the names this service publishes.

use ::service_common::data_plane_addressing as addressing;

use super::ComAmazonawsDeadlineDeadlineState;

/// The id prefix Amazon Web Services gives an interface VPC endpoint (`vpce-…`).
pub const VPC_ENDPOINT_ID_PREFIX: &str = "vpce";

/// The id prefix Amazon Web Services gives the ENDPOINT SERVICE behind such an endpoint
/// (`vpce-svc-…`), which is a different resource from the endpoint itself and carries its own
/// id.
pub const ENDPOINT_SERVICE_ID_PREFIX: &str = "vpce-svc";

/// The label every PrivateLink name carries ahead of the zone it is published in
/// (`…<region>.vpce.<suffix>`).
pub const PRIVATE_LINK_LABEL: &str = "vpce";

/// How many hexadecimal digits the LONG id form of a VPC endpoint and of an endpoint service
/// carries (`vpce-` / `vpce-svc-` followed by 17 digits).
pub const LONG_ID_HEX_DIGITS: usize = 17;

/// How many hexadecimal digits the per-endpoint suffix of a published name carries — the label
/// that follows the endpoint's own id in it (`vpce-<id>-<suffix>.…`).
pub const NAME_SUFFIX_HEX_DIGITS: usize = 8;

/// The interface VPC endpoint this service stood up for ONE license endpoint, and the endpoint
/// service behind it: the identity the announced name is composed out of.
///
/// Minted with the license endpoint ([`ComAmazonawsDeadlineDeadlineState::mint_license_endpoint_interface`])
/// and kept on its record, so the name a read reports is the same for the endpoint's whole
/// lifecycle and differs between two endpoints.
#[derive(Debug, Clone)]
pub struct LicenseEndpointInterface {
    /// The interface VPC endpoint's own id, `vpce-` and [`LONG_ID_HEX_DIGITS`] digits.
    pub vpc_endpoint_id: String,
    /// The id of the endpoint service the interface endpoint connects to, `vpce-svc-` and
    /// [`LONG_ID_HEX_DIGITS`] digits.
    pub endpoint_service_id: String,
    /// The per-endpoint suffix of the published name, [`NAME_SUFFIX_HEX_DIGITS`] digits.
    pub name_suffix: String,
}

impl ComAmazonawsDeadlineDeadlineState {
    /// Mint the interface VPC endpoint and endpoint service a license endpoint is stood up
    /// behind — what `CreateLicenseEndpoint` provisions for the endpoint it stores.
    ///
    /// Every value is minted the way every other server-generated id of this service is
    /// ([`Self::mint_id`]), shortened to the digit count the PrivateLink id forms carry, so no
    /// two endpoints of one deployment are announced under one name.
    pub fn mint_license_endpoint_interface(&mut self) -> LicenseEndpointInterface {
        LicenseEndpointInterface {
            vpc_endpoint_id: format!(
                "{VPC_ENDPOINT_ID_PREFIX}-{}",
                self.minted_hex(VPC_ENDPOINT_ID_PREFIX, LONG_ID_HEX_DIGITS)
            ),
            endpoint_service_id: format!(
                "{ENDPOINT_SERVICE_ID_PREFIX}-{}",
                self.minted_hex(ENDPOINT_SERVICE_ID_PREFIX, LONG_ID_HEX_DIGITS)
            ),
            name_suffix: self.minted_hex(PRIVATE_LINK_LABEL, NAME_SUFFIX_HEX_DIGITS),
        }
    }

    /// `digits` lowercase hexadecimal characters of a freshly minted id, which is how this
    /// service mints every server-generated value ([`Self::mint_id`]) — taken from that id
    /// rather than from a second generator, so one store mints them all.
    fn minted_hex(&mut self, prefix: &str, digits: usize) -> String {
        let minted = self.mint_id(prefix);
        minted
            .rsplit('-')
            .next()
            .unwrap_or_default()
            .chars()
            .take(digits)
            .collect()
    }
}

/// The DNS name a read reports for the license endpoint standing behind `interface`, for a call
/// signed for `region` answered by an emulator served at `served_base`: the regional name of that
/// interface VPC endpoint (the module's RULE).
#[must_use]
pub fn license_endpoint_dns_name(
    interface: &LicenseEndpointInterface,
    region: &str,
    served_base: &str,
) -> String {
    let zone = announced_zone_of_base(served_base);
    format!(
        "{}-{}.{}.{}.{PRIVATE_LINK_LABEL}.{zone}",
        interface.vpc_endpoint_id,
        interface.name_suffix,
        interface.endpoint_service_id,
        region_label(region),
    )
}

/// The DNS zone an emulator served at `served_base` may announce a name of its OWN in.
///
/// The tree's one reading of that question
/// ([`addressing::announced_zone_of_authority`]), which answers the zone RFC 6761 reserves for
/// the interface the core binds its listeners on where the base names an address literal, no
/// endpoint at all, or a host Amazon Web Services publishes its own endpoints at.
#[must_use]
pub fn announced_zone_of_base(served_base: &str) -> String {
    let served = addressing::served_endpoint_authority(served_base).unwrap_or_default();
    addressing::announced_zone_of_authority(&served)
}

/// The Region the name carries as its third label, as ONE DNS label
/// ([`addressing::dns_label`]): the credential scope a request is signed under is a
/// caller-written value, and here it becomes a label of a host this service publishes, so a
/// value carrying a host or path delimiter cannot move the authority the name states.
///
/// A scope whose Region folds to no label at all leaves the name the Region every other
/// Region-stamped answer of this service falls back to ([`super::request_region`]), so the
/// announced name always carries a Region label.
fn region_label(region: &str) -> String {
    let label = addressing::dns_label(region);
    match label.is_empty() {
        true => addressing::dns_label(
            ::service_com_amazonaws_cloudwatchlogs_logs_20140328::state::DEFAULT_REGION,
        ),
        false => label,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An interface with ids of the form this service mints, for a test that drives the naming
    /// rather than the store.
    fn interface(vpc_endpoint: &str, endpoint_service: &str, suffix: &str) -> LicenseEndpointInterface {
        LicenseEndpointInterface {
            vpc_endpoint_id: format!("{VPC_ENDPOINT_ID_PREFIX}-{vpc_endpoint}"),
            endpoint_service_id: format!("{ENDPOINT_SERVICE_ID_PREFIX}-{endpoint_service}"),
            name_suffix: suffix.to_string(),
        }
    }

    /// Whether `name` is the regional name of an interface VPC endpoint: the endpoint's own id
    /// and a suffix, the endpoint service's id, the Region, the `vpce` label and the zone —
    /// which is the structure the module's RULE states.
    fn names_an_interface_endpoint(name: &str, region: &str, zone: &str) -> bool {
        let labels: Vec<&str> = name.split('.').collect();
        let Some((first, rest)) = labels.split_first() else {
            return false;
        };
        let interface = first
            .strip_prefix(&format!("{VPC_ENDPOINT_ID_PREFIX}-"))
            .unwrap_or_default();
        let Some((id, suffix)) = interface.split_once('-') else {
            return false;
        };
        let hexadecimal =
            |value: &str| !value.is_empty() && value.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase());
        hexadecimal(id)
            && !suffix.is_empty()
            && suffix
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            && rest.first().is_some_and(|service| {
                service
                    .strip_prefix(&format!("{ENDPOINT_SERVICE_ID_PREFIX}-"))
                    .is_some_and(hexadecimal)
            })
            && rest.get(1) == Some(&region)
            && rest.get(2) == Some(&PRIVATE_LINK_LABEL)
            && rest.get(3..).unwrap_or_default().join(".") == zone
    }

    /// RULE: the announced name is the regional DNS name of the interface VPC endpoint behind the
    /// license endpoint — its own id and suffix, the endpoint service's id, the Region the call
    /// was signed for and the `vpce` label — composed in the zone this emulator may announce a
    /// name of its own in, never in one Amazon Web Services serves.
    ///
    /// The rows span the forms a served base takes, which is what decides the zone: a loopback
    /// literal with a port, the loopback name, a name an operator serves this emulator under, a
    /// name with no port, a routable address of another interface, a wildcard bind (which names
    /// no one interface), a bracketed IPv6 literal (which is no hostname), an emulator served on
    /// no endpoint at all, and a base in a zone Amazon Web Services serves.
    #[test]
    fn the_dns_name_is_the_interface_endpoints_regional_name() {
        let loopback = addressing::LOOPBACK_ZONE;
        // (case, the base this emulator is served at, the zone the name is composed in)
        let rows: &[(&str, &str, &str)] = &[
            ("a loopback literal", "https://127.0.0.1:9297", loopback),
            ("the loopback name", "https://localhost:39355", loopback),
            ("a name with no port", "https://emulator-host", "emulator-host"),
            (
                "a name an operator serves it under",
                "https://emulator.test:39355",
                "emulator.test",
            ),
            (
                "a routable address",
                "https://198.51.100.7:8443",
                loopback,
            ),
            ("a wildcard address", "https://0.0.0.0:9297", loopback),
            ("a bracketed IPv6 literal", "https://[::1]:8443", loopback),
            (
                "an emulator served on no port",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                loopback,
            ),
            (
                "a base in a zone Amazon Web Services serves",
                "https://deadline.us-west-2.amazonaws.com",
                loopback,
            ),
        ];

        let interface = interface("0123456789abcdef0", "0fedcba9876543210", "27529dbb");
        // Every Region this emulator answers for is a label of its own: the name states the
        // Region the call was signed for.
        for region in ["us-west-2", "eu-west-1", "ap-southeast-4", "us-gov-west-1"] {
            for (case, base, zone) in rows {
                let case = format!("{case} in {region}");
                let name = license_endpoint_dns_name(&interface, region, base);
                assert!(
                    names_an_interface_endpoint(&name, region, zone),
                    "case {case:?}: expected the interface endpoint's regional name in the zone \
                     {zone:?}, got {name:?}"
                );
                let host = addressing::host_only(&name);
                assert!(
                    addressing::is_announceable_host(host),
                    "case {case:?}: {name:?} must name a host a client can resolve, got {host:?}"
                );
                assert!(
                    !addressing::addresses_an_aws_endpoint(host),
                    "case {case:?}: {name:?} must name no endpoint of Amazon Web Services' own"
                );
                assert!(
                    addressing::addressed_port(Some(&name)).is_none(),
                    "case {case:?}: expected a bare DNS name with no port, got {name:?}"
                );
            }
        }
    }

    /// RULE: a Region that folds to no DNS label at all still leaves a Region label in the name,
    /// so the third label of an announced name always names a Region.
    #[test]
    fn a_region_that_names_no_label_falls_back_to_the_default_one() {
        let interface = interface("0123456789abcdef0", "0fedcba9876543210", "27529dbb");
        for case in ["", "...", "-"] {
            let name = license_endpoint_dns_name(&interface, case, "https://127.0.0.1:9297");
            let region = ::service_com_amazonaws_cloudwatchlogs_logs_20140328::state::DEFAULT_REGION;
            assert!(
                names_an_interface_endpoint(&name, region, addressing::LOOPBACK_ZONE),
                "case {case:?}: expected the fallback Region {region:?} in the name, got {name:?}"
            );
        }
    }

    /// RULE: the name is the ENDPOINT's own, so two endpoints of one deployment announce two
    /// names and one endpoint announces the same name on every read.
    #[test]
    fn two_endpoints_of_one_deployment_announce_two_names() {
        let mut store = ComAmazonawsDeadlineDeadlineState::default();
        let base = "https://127.0.0.1:9297";
        let region = "us-west-2";

        let first = store.mint_license_endpoint_interface();
        let second = store.mint_license_endpoint_interface();
        let first_name = license_endpoint_dns_name(&first, region, base);
        let again = license_endpoint_dns_name(&first, region, base);
        let second_name = license_endpoint_dns_name(&second, region, base);
        assert_eq!(
            first_name, again,
            "expected one endpoint to announce one name, got {first_name:?} then {again:?}"
        );
        assert_ne!(
            first_name, second_name,
            "expected two endpoints to announce two names, got {first_name:?} twice"
        );
        assert!(
            names_an_interface_endpoint(&first_name, region, addressing::LOOPBACK_ZONE)
                && names_an_interface_endpoint(&second_name, region, addressing::LOOPBACK_ZONE),
            "expected minted interfaces to name interface endpoints, got {first_name:?} and \
             {second_name:?}"
        );
        assert_ne!(
            first.endpoint_service_id, second.endpoint_service_id,
            "expected each endpoint its own endpoint service, got {:?} twice",
            first.endpoint_service_id
        );
        for minted in [&first, &second] {
            let id = minted
                .vpc_endpoint_id
                .strip_prefix(&format!("{VPC_ENDPOINT_ID_PREFIX}-"))
                .unwrap_or_default();
            let service = minted
                .endpoint_service_id
                .strip_prefix(&format!("{ENDPOINT_SERVICE_ID_PREFIX}-"))
                .unwrap_or_default();
            assert_eq!(
                (id.len(), service.len(), minted.name_suffix.len()),
                (
                    LONG_ID_HEX_DIGITS,
                    LONG_ID_HEX_DIGITS,
                    NAME_SUFFIX_HEX_DIGITS
                ),
                "expected the minted id forms, got {minted:?}"
            );
        }
    }
}
