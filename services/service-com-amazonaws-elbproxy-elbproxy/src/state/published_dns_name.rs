// SPDX-License-Identifier: CC0-1.0

//! The DNS NAME a proxy publishes as its `dnsName`, for every reply of this service that
//! carries that member.
//!
//! `CreateProxyResponse$dnsName` is "The DNS name of the proxy", and `GetProxy`, `ListProxies`
//! and `UpdateProxyNetworkConfiguration` report the same value. The model states no further
//! structure, so what the member carries is read off the answers Elastic Load Balancing gives:
//! a MULTI-LABEL host naming the proxy, not an address.
//!
//! RULE: a member that publishes the DNS name of a resource carries a multi-label host composed
//! from that resource's own identity — its `name`, the id its ARN carries, its Region and, for a
//! resource reachable by internal clients only, the prefix word that states that scheme — and
//! never the transport address the request arrived on.
//!
//! THE FORM, label by label:
//!
//! * the FIRST label is `<name>-<id>`, the proxy's own `name` beside the id its ARN carries
//!   ([`super::Proxy::id`], the field after the final `:` of
//!   `arn:<partition>:elasticloadbalancing:<region>:<account>:proxy/<name>:<id>`), with
//!   [`INTERNAL_SCHEME_PREFIX`] ahead of it for a proxy addressable by INTERNAL clients only
//!   ([`super::is_internal`]) and no prefix at all for one internet-facing clients reach too —
//!   which is how a client reads the proxy's addressability scheme off the name;
//! * then the proxy's REGION as a label of its own, the Region its ARN was minted in
//!   ([`super::Proxy::region`]);
//! * then [`ELB_DNS_LABEL`], the label Elastic Load Balancing's own form carries ahead of its
//!   zone;
//! * then the ZONE this emulator may announce a name of its own in ([`announced_proxy_zone`]),
//!   which stands where Elastic Load Balancing's `amazonaws.com` stands in the form its guides
//!   publish.
//!
//! Only the prefix word, the `elb` label and the dots are fixed text; the name, the id and the
//! Region are the stored proxy's own, so no value of one recorded answer is written here.
//!
//! WHY THE ZONE IS NOT AWS'S. A name a service hands a client is a name the client RESOLVES: a
//! name under a zone AWS publishes its own endpoints in resolves nowhere near this process or,
//! worse, at genuine infrastructure, which would send a client out of the emulated environment
//! carrying the credentials it holds. So the last labels are the zone THIS emulator is served
//! under, and for an emulator reached at an address rather than a name that is the zone RFC 6761
//! reserves for the loopback interface the core binds its listeners on
//! (`data_plane_addressing::LOOPBACK_ZONE`) — a zone whose every name, not just its single
//! label, a resolver answers with that interface (RFC 6761 section 6.3), so the composed name
//! names the interface this process answers on.
//!
//! The name is DERIVED on every read rather than frozen onto the stored proxy: its first three
//! labels come from the proxy's own record, which a network update does not move
//! (`UpdateProxyNetworkConfigurationRequest` carries a `vpcConfiguration` and no addressability,
//! `smithy_query(query="operation",operation="UpdateProxyNetworkConfiguration")`), and the zone
//! is the PROCESS's, so nothing persists a zone this emulator may no longer be served under.
//! `CreateProxy`, every read, the listing and the network update all compose it the same way, so
//! they cannot disagree — and nothing of a REQUEST moves the zone, which is read off the endpoint
//! this emulator is SERVED at and not off the host a request stated, so a caller-written `Host`
//! header cannot decide the name this service publishes.

use ::service_common::data_plane_addressing as addressing;
use ::smithy_server_runtime::OperationContext;

use super::Proxy;

/// The fixed text the first label of an INTERNAL proxy's published name begins with: the word
/// that states the proxy is "addressable for internal clients only"
/// (`ProxyIpv4Addressability`'s `internal`), the same prefix Elastic Load Balancing's own
/// internal names carry.
pub const INTERNAL_SCHEME_PREFIX: &str = "internal-";

/// The label every Elastic Load Balancing name carries ahead of its zone — the one part of a
/// published proxy name that is neither the proxy's nor the emulator's.
pub const ELB_DNS_LABEL: &str = "elb";

/// The DNS ZONE this emulator may announce a name of its own in, for the emulator serving `ctx`
/// — the zone the name a proxy publishes is written over (see the module docs).
#[must_use]
pub fn announced_proxy_zone(ctx: &OperationContext<'_>) -> String {
    announced_proxy_zone_of_base(ctx.endpoint().as_str())
}

/// [`announced_proxy_zone`] for an emulator whose own endpoint is `served_base` — the base URL
/// [`OperationContext::endpoint`] reports ("the base URL a later request addresses… Callers send
/// normally signed requests to it").
///
/// The workspace's one reading of that question
/// ([`addressing::announced_zone_of_authority`]): the served host's own name for an emulator an
/// operator serves under a name, and the zone reserved for the loopback interface the core binds
/// its listeners on for one reached at an address, at a host AWS publishes its own endpoints at,
/// or on no endpoint at all.
#[must_use]
pub fn announced_proxy_zone_of_base(served_base: &str) -> String {
    match addressing::served_endpoint_authority(served_base) {
        Some(authority) => addressing::announced_zone_of_authority(&authority),
        None => addressing::LOOPBACK_ZONE.to_string(),
    }
}

/// The DNS name of the proxy `name`, created in `region` and carrying `proxy_id` in its ARN,
/// addressable by internal clients only where `internal`, published over `zone` — the form the
/// module docs state.
///
/// Each part is written as ONE DNS label ([`addressing::dns_label_as_written`], which keeps the
/// letters in the case they were submitted in because a DNS name is compared without regard to
/// case), so a value carrying a host or path delimiter cannot make the published name address an
/// authority the caller chose.
#[must_use]
pub fn proxy_dns_name(
    name: &str,
    proxy_id: &str,
    region: &str,
    internal: bool,
    zone: &str,
) -> String {
    let prefix = match internal {
        true => INTERNAL_SCHEME_PREFIX,
        false => "",
    };
    let name = addressing::dns_label_as_written(name);
    let proxy_id = addressing::dns_label_as_written(proxy_id);
    let region = addressing::dns_label(region);
    format!("{prefix}{name}-{proxy_id}.{region}.{ELB_DNS_LABEL}.{zone}")
}

impl Proxy {
    /// This proxy's `dnsName`, published over `zone` ([`announced_proxy_zone`]): composed from
    /// the record this proxy IS — its `name`, the id and Region its own ARN carries, and the
    /// addressability its network configuration holds ([`proxy_dns_name`]).
    #[must_use]
    pub fn dns_name(&self, zone: &str) -> String {
        proxy_dns_name(
            &self.name,
            self.id(),
            self.region(),
            super::is_internal(
                &self
                    .network_configuration
                    .ip_configuration
                    .ip_addressing_configuration,
            ),
            zone,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the zone a proxy's name is published over is the zone this emulator is served
    /// under, and the zone reserved for the loopback interface wherever the address it is served
    /// at names no zone of this emulator's own.
    ///
    /// The rows span the forms the served base takes: a loopback literal with a port (the form a
    /// bind address is written in), the loopback name with another port, a dotted name an
    /// operator serves this emulator under, a single-label name with no port, a routable address
    /// (the one spelling a client off this machine reaches), a wildcard bind (the address of no
    /// single interface), a bracketed IPv6 literal (no hostname at all), a base in a zone AWS
    /// publishes its own endpoints in, and the base of an emulator served on no port at all.
    #[test]
    fn the_published_zone_is_the_zone_this_emulator_is_served_under() {
        let loopback = addressing::LOOPBACK_ZONE;
        // (case, the base this emulator is served at, the zone a proxy's name sits in)
        let rows: &[(&str, &str, &str)] = &[
            ("a loopback literal", "https://127.0.0.1:9297", loopback),
            ("the loopback name", "https://localhost:39355", loopback),
            (
                "a dotted name an operator serves it under",
                "https://emulator.test:39355",
                "emulator.test",
            ),
            (
                "a single-label name",
                "https://emulator-host",
                "emulator-host",
            ),
            ("a routable address", "https://198.51.100.7:8443", loopback),
            ("the IPv4 wildcard bind", "https://0.0.0.0:9297", loopback),
            ("a bracketed IPv6 literal", "https://[::1]:8443", loopback),
            (
                "a base in a zone AWS serves",
                "https://elb-proxy.us-west-2.on.aws",
                loopback,
            ),
            (
                "an emulator served on no port",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                loopback,
            ),
        ];
        for (case, base, want) in rows {
            let zone = announced_proxy_zone_of_base(base);
            assert_eq!(
                zone, *want,
                "case {case:?}: expected the zone {want:?}, got {zone:?}"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(&zone),
                "case {case:?}: {zone:?} must name no zone AWS publishes its endpoints in"
            );
        }
    }

    /// RULE: a published proxy name's first label is the proxy's own name beside the id its ARN
    /// carries, prefixed with the internal scheme word exactly when the proxy is addressable by
    /// internal clients only, followed by the Region as a label of its own, the `elb` label and
    /// the zone.
    ///
    /// The rows span what the form generalises over: the scheme (internal or not), the Region,
    /// the proxy's name and id, and the zone the emulator publishes in.
    #[test]
    fn a_published_name_is_composed_from_the_proxys_own_identity() {
        // (case, name, id, region, internal, zone, the published name)
        let rows: &[(&str, &str, &str, &str, bool, &str, &str)] = &[
            (
                "an internal proxy",
                "my-proxy",
                "0123456789abcdef",
                "us-west-2",
                true,
                "localhost",
                "internal-my-proxy-0123456789abcdef.us-west-2.elb.localhost",
            ),
            (
                "an internet-facing proxy",
                "my-proxy",
                "0123456789abcdef",
                "us-west-2",
                false,
                "localhost",
                "my-proxy-0123456789abcdef.us-west-2.elb.localhost",
            ),
            (
                "another Region and id",
                "edge",
                "fedcba9876543210",
                "eu-central-1",
                true,
                "localhost",
                "internal-edge-fedcba9876543210.eu-central-1.elb.localhost",
            ),
            (
                "a zone an operator serves this emulator under",
                "edge",
                "fedcba9876543210",
                "eu-central-1",
                false,
                "emulator.test",
                "edge-fedcba9876543210.eu-central-1.elb.emulator.test",
            ),
            (
                "a name carrying the case it was submitted in",
                "MyProxy",
                "0123456789abcdef",
                "ap-southeast-2",
                true,
                "localhost",
                "internal-MyProxy-0123456789abcdef.ap-southeast-2.elb.localhost",
            ),
        ];
        for (case, name, id, region, internal, zone, want) in rows {
            let published = proxy_dns_name(name, id, region, *internal, zone);
            assert_eq!(
                published, *want,
                "case {case:?}: expected {want:?}, got {published:?}"
            );
            let labels: Vec<&str> = published.split('.').collect();
            assert!(
                labels.len() > 1,
                "case {case:?}: a DNS name carries more than one label, got {published:?}"
            );
            assert!(
                labels.contains(region),
                "case {case:?}: the Region must be a label of its own, got {published:?}"
            );
            assert_eq!(
                labels[0].starts_with(INTERNAL_SCHEME_PREFIX),
                *internal,
                "case {case:?}: only an internal proxy carries the scheme prefix, got \
                 {published:?}"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(&published),
                "case {case:?}: {published:?} must name no endpoint of AWS's own"
            );
            assert!(
                addressing::addressed_port(Some(published.as_str())).is_none(),
                "case {case:?}: {published:?} must carry no port"
            );
        }
    }

    /// RULE: a value carrying a host or path delimiter cannot move the authority the published
    /// name addresses — every part is folded into ONE label.
    #[test]
    fn no_part_of_a_published_name_can_move_the_authority() {
        // (case, the name as submitted, the label it is written as)
        let rows: &[(&str, &str, &str)] = &[
            ("a port delimiter", "proxy:9999", "proxy-9999"),
            ("a path delimiter", "proxy/../other", "proxy----other"),
            ("a label delimiter", "proxy.example", "proxy-example"),
        ];
        for (case, name, label) in rows {
            let published = proxy_dns_name(name, "0123456789abcdef", "us-west-2", true, "localhost");
            let want = format!(
                "{INTERNAL_SCHEME_PREFIX}{label}-0123456789abcdef.us-west-2.{ELB_DNS_LABEL}.\
                 localhost"
            );
            assert_eq!(
                published, want,
                "case {case:?}: expected {want:?}, got {published:?}"
            );
        }
    }
}
