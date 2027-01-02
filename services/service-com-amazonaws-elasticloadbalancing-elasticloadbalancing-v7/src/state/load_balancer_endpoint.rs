// SPDX-License-Identifier: CC0-1.0

//! The NAME a Classic load balancer PUBLISHES as its `DNSName`, and the socket that answers
//! beside it.
//!
//! `CreateAccessPointOutput$DNSName` is "the DNS name of the load balancer", and
//! `DescribeLoadBalancers` reports the same value under `DNSName` and, where the load balancer
//! has an alias target, `CanonicalHostedZoneName`. It is the ONE address a Classic client is
//! ever handed, and what a client DOES with it is RESOLVE it and then open a connection to
//! each listener's own `LoadBalancerPort`.
//!
//! RULE: a member that publishes an address for a client to resolve and dial carries a DNS HOST
//! NAME — never an authority — so `DNSName` carries the name Elastic Load Balancing's own form
//! gives the load balancer ([`published_dns_name`]) and no port at all: the port is the
//! client's to add, from the listener it means to reach, so `http://<DNSName>/` and
//! `http://<DNSName>:<LoadBalancerPort>/` are both well-formed. A value carrying `:<port>`
//! already is no host name: appending a listener's port to it yields a string that is not a URL,
//! and a client cannot address a second listener through it at all.
//!
//! That name is SERVED at the endpoint this emulator is reached on: a request carrying it as its
//! `Host` is answered by this load balancer's plane on whatever endpoint of this emulator it
//! arrives ([`crate::service::data_plane`]), with the port in that `Host` choosing the listener,
//! so a client that resolves the published name and dials this emulator reaches the listener it
//! addressed. It is also what every resolver of this emulator answers with this load balancer's
//! nodes ([`super::published_names`]) and what `CanonicalHostedZoneName` reports for a load
//! balancer whose scheme gives it an alias target
//! ([`super::LoadBalancer::canonical_hosted_zone_name`]).
//!
//! BESIDE the name, each load balancer is given a socket of its own
//! ([`LoadBalancerEndpoint::dialled_authority`], the `host:port` the core says it bound): an
//! in-process client of this emulator, which resolves no name of its own, dials that address
//! and carries the published name as its `Host`. It is an extra address this emulator answers
//! the load balancer at, never the value the member publishes.
//!
//! That name NAMES the load balancer, which is why it carries its SCHEME: `Scheme` is documented
//! as the choice between "an Internet-facing load balancer with a DNS name that resolves to
//! public IP addresses" and a load balancer "with a DNS name that resolves to private IP
//! addresses", and the fixed [`INTERNAL_NAME_PREFIX`] ahead of the load balancer's own name is
//! what says which — an `internal` load balancer's name carries it, an internet-facing one's
//! does not. It sits in the zone this emulator may announce a name of its own in
//! ([`announced_zone`]) and never in a zone AWS serves its own endpoints in, where a client that
//! resolved it would be sent to genuine AWS infrastructure rather than to this process.
//!
//! A load balancer of an emulator whose engine vends no listener at all is given no socket, and
//! the published name is unaffected: it is served at the endpoint this emulator is reached on
//! either way.
//!
//! WHERE A CLIENT REACHES IT. The socket is opened through the core (`engine.listeners()`,
//! which owns the bind interface, the port range and the connection caps), and every request it
//! accepts is handed to this load balancer's plane ([`crate::service::listener_socket`]), so a
//! client that dials the published address reaches the load balancer that published it. Beside
//! that, the plane claims a request whose host is the published address OR the name kept beside
//! it, on whatever endpoint of this emulator it arrived ([`crate::service::data_plane`]), so a
//! client that carries either value as its `Host` is served by the same load balancer.
//!
//! WHICH STORE ANSWERS. Neither reading resolves a load balancer from its region and name
//! GLOBALLY: the region and the name select a record WITHIN one store, and that store is this
//! service's own on the engine the control plane wrote to
//! ([`crate::state::service_state`], which is engine-scoped). The socket carries the handle
//! into the emulator it was opened by (`ctx.callback()`, an
//! [`::smithy_server_runtime::EmbeddedEmulator`]) and hands the request back to THAT emulator's
//! front door under the reserved data-plane path, so a request it accepts is answered out of
//! the store its own create wrote — never out of another emulator's, whatever names that one
//! holds.
//!
//! The record lives for exactly as long as the load balancer: it is held on the store under
//! the load balancer's region and name, and dropping it closes the port it kept open.

use ::smithy_server_runtime::OperationContext;

/// One load balancer's published name, the socket it was given, and the handle that keeps that
/// socket's port open.
pub struct LoadBalancerEndpoint {
    /// The NAME Elastic Load Balancing's own form gives this load balancer
    /// ([`published_dns_name`]) — what the member publishes, what the resolvers of this emulator
    /// answer with its nodes, and what `CanonicalHostedZoneName` reports.
    published_name: String,
    /// The `host:port` the CORE says the socket opened for this load balancer is dialable at —
    /// the address it BOUND — and `None` for a load balancer of an emulator whose engine vends
    /// no listener at all. It is what a NAME of this emulator's own resolves to, which is a
    /// different question from what a caller handed the published value dials.
    dialled_authority: Option<String>,
    /// The socket of its own this load balancer was given. Never read: it is held because
    /// dropping it closes the port.
    _listener: Option<::emulator_server::ResourceListener>,
    /// The record that this SERVICE answers at the addresses published above
    /// ([`::service_common::published_data_planes`]). Never read: it is held because dropping
    /// it withdraws the record, so a load balancer that has been deleted leaves no address
    /// recorded as one this service answers at.
    _announced: Vec<::service_common::published_data_planes::AnnouncedPlane>,
}

impl ::std::fmt::Debug for LoadBalancerEndpoint {
    /// Everything about this record that is not a live socket: the address it publishes and
    /// the address its own socket answers at. `ResourceListener` is not `Debug`.
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        f.debug_struct("LoadBalancerEndpoint")
            .field("published_name", &self.published_name)
            .field("dialled_authority", &self.dialled_authority)
            .finish_non_exhaustive()
    }
}

impl LoadBalancerEndpoint {
    /// The NAME this load balancer publishes as its `DNSName`, which `CanonicalHostedZoneName`
    /// reports and every resolver of this emulator answers with this load balancer's nodes.
    ///
    /// It is stored on the load balancer's own record ([`super::LoadBalancer::dns_name`]), so
    /// every later read reports the value the create handed out rather than recomposing it.
    pub fn published_name(&self) -> &str {
        &self.published_name
    }

    /// The `host:port` a client of this emulator's own dials this load balancer at, and `None`
    /// for a load balancer of an emulator whose engine vends no listener at all. Not what
    /// `DNSName` reports.
    pub fn dialled_authority(&self) -> Option<&str> {
        self.dialled_authority.as_deref()
    }
}

/// The label every Elastic Load Balancing name carries ahead of its zone, from the shape of
/// the names the service's own zone gives a load balancer
/// (`<name>-<id>.<region>.elb.amazonaws.com`).
pub const ELB_DNS_LABEL: &str = "elb";

/// The fixed prefix the name of an `internal` load balancer begins with — the one part of the
/// published name that says whether a load balancer's address resolves to private addresses.
pub const INTERNAL_NAME_PREFIX: &str = "internal-";

/// The NAME a load balancer `load_balancer_name` of `region` carries:
/// `[internal-]<name>-<id>.<region>.elb.<zone>`.
///
/// The name kept beside the published address, and the value the member itself carries where
/// this emulator could open the load balancer no socket (see the module docs). The
/// fixed text is [`INTERNAL_NAME_PREFIX`] — carried only by the `internal` scheme, whose name
/// resolves to private addresses — [`ELB_DNS_LABEL`] and the separating dots; the
/// variable parts are the load balancer's own name, the id generated for it
/// ([`super::dns_suffix`], derived from the ACCOUNT the load balancer belongs to as well as
/// the region and the name, and stable for one record so every read reports the same name),
/// the region it was created in, and `zone`, the zone this emulator may announce a name of its
/// own in ([`announced_zone`]).
///
/// The account is the one this emulator serves
/// (`::emulator_server::emulator_account_id()`, the single source of truth for it): a load
/// balancer name is unique per account per region, so the id a name carries is scoped to the
/// account that holds the record rather than to its name alone.
///
/// The name is written as ONE DNS label per part
/// ([`::service_common::data_plane_addressing::dns_label`] for the caller's own name), so a
/// name carrying a host or path delimiter cannot make the published value name an authority
/// the caller chose.
#[must_use]
pub fn published_dns_name(
    region: &str,
    load_balancer_name: &str,
    scheme: &str,
    zone: &str,
) -> String {
    let label = ::service_common::data_plane_addressing::dns_label(load_balancer_name);
    let id = super::dns_suffix(
        ::emulator_server::emulator_account_id(),
        region,
        load_balancer_name,
    );
    let prefix = match scheme == super::SCHEME_INTERNAL {
        true => INTERNAL_NAME_PREFIX,
        false => "",
    };
    format!("{prefix}{label}-{id}.{region}.{ELB_DNS_LABEL}.{zone}")
}

/// The DNS zone this emulator may announce a name of its own in, for the request in `ctx`.
///
/// The workspace's one reading of that question
/// ([`::service_common::data_plane_addressing::announced_zone_of_authority`]), applied to the
/// address this request reached this emulator at: the loopback zone — which a resolver answers
/// with the interface the core binds its listeners on — for a request that reached an address,
/// the reached name itself for a request that reached one of this emulator's own names, and
/// never a zone AWS publishes its own endpoints in.
///
/// An emulator reached on no endpoint of its own has no address to read a zone off, and binds
/// every listener it opens on the loopback interface, so the zone a resolver answers with that
/// interface is the one a name of such a load balancer may sit in
/// ([`::service_common::data_plane_addressing::LOOPBACK_ZONE`]).
#[must_use]
pub fn announced_zone(ctx: &OperationContext<'_>) -> String {
    match endpoint_authority(ctx) {
        Some(authority) => {
            ::service_common::data_plane_addressing::announced_zone_of_authority(&authority)
        }
        None => ::service_common::data_plane_addressing::LOOPBACK_ZONE.to_string(),
    }
}

/// The `host[:port]` of THIS EMULATOR's own endpoint for the request in `ctx` — the address
/// the minted name's zone is read off ([`announced_zone`]) — or `None` for a request this
/// emulator has no endpoint of its own to name.
///
/// In the order the other data planes of this tree read it:
///
/// * a request that addressed the EMULATOR'S OWN endpoint
///   ([`::service_common::data_plane_addressing::reached_emulator_endpoint_of_parts`]) comes
///   from a client that resolves nothing else, so that is the address it reached;
/// * a request on an emulator that IS served on a port
///   ([`::service_common::data_plane_addressing::served_endpoint_authority`]) — a caller that
///   addressed one of AWS's own hosts, including an in-process call of another service — is
///   read off the one address this process answers on.
///
/// `None` is the one case where there is no endpoint of this process to name: an emulator
/// embedded in a host's process, served on no port at all
/// ([`::smithy_server_runtime::UNSERVED_URL_BASE`], a host RFC 6761 reserves so that nothing
/// resolves it), reached by a caller that addressed one of AWS's own hosts.
fn endpoint_authority(ctx: &OperationContext<'_>) -> Option<String> {
    let base = ctx.endpoint();
    ::service_common::data_plane_addressing::reached_emulator_endpoint_of_parts(ctx.parts())
        .or_else(|| ::service_common::data_plane_addressing::served_endpoint_authority(base.as_str()))
}

/// The name the load balancer `load_balancer_name` one create is minting in `region`
/// publishes, and the socket opened beside it (see the module docs).
pub async fn open_load_balancer_endpoint<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    region: &str,
    load_balancer_name: &str,
    scheme: &str,
) -> LoadBalancerEndpoint {
    // A socket of this load balancer's OWN, whatever address this emulator's API is served at:
    // the address a client handed the published value opens its connection to.
    let listener = open_listener(engine, region, load_balancer_name, ctx.callback().clone()).await;
    let dialled_authority = listener
        .as_ref()
        .map(::service_common::data_plane_addressing::listener_authority);
    // The NAME the member itself carries: the `internal-` prefix for the scheme whose name
    // resolves to private addresses, the load balancer's own name and id, the region, the `elb`
    // label and the zone this emulator may announce a name of its own in — and no port at all,
    // because the port is the client's to add from the listener it means to reach (see the
    // module docs).
    let zone = announced_zone(ctx);
    let published_name = published_dns_name(region, load_balancer_name, scheme, &zone);
    // WHOSE resource answers at the name published above and at the socket opened beside it,
    // recorded where every reader of that question looks ([`announce_published_addresses`]).
    let _announced = announce_published_addresses(engine, &published_name, &dialled_authority);
    LoadBalancerEndpoint {
        published_name,
        dialled_authority,
        _listener: listener,
        _announced,
    }
}

/// The SigV4 signing name of this service, which is what a reader of a published address reads
/// back as the service answering there.
///
/// It is the service's own `sigv4Name`, shared with the Application/Network surface, because an
/// address this load balancer answers at is an Elastic Load Balancing address whichever surface
/// created the load balancer — a Route 53 alias naming it is held against the one hosted zone
/// Elastic Load Balancing publishes per Region, not against one of the two APIs.
const SERVICE_SIGNING_NAME: &str = "elasticloadbalancing";

/// Record that THIS service answers at the addresses a load balancer was just published at, for
/// as long as the records are held.
///
/// Nobody can read a service off an address
/// (`::service_common::data_plane_addressing::names_a_service` answers `false` for every one of
/// them), so the service that opened the listener records it
/// ([`::service_common::published_data_planes`]) and whatever has to decide WHOSE resource
/// answers there reads it back — a Route 53 alias target naming this load balancer's published
/// address among them, which is held against the service whose resources the target zone holds.
///
/// EVERY value is recorded: the NAME the control plane published — the one a client that was
/// handed it resolves and addresses — and the address the core says the socket answers at, which
/// a client of the emulator's own may dial directly. They collapse to one entry wherever they
/// agree. Nothing is recorded on an engine that vends no register.
fn announce_published_addresses<Eng: Send + Sync + 'static>(
    engine: &Eng,
    published_name: &str,
    dialled_authority: &Option<String>,
) -> Vec<::service_common::published_data_planes::AnnouncedPlane> {
    let Some(planes) = ::service_common::published_data_planes::PublishedPlanes::of(engine) else {
        return Vec::new();
    };
    let mut addresses: Vec<String> = Vec::new();
    for address in [published_name.to_string()]
        .into_iter()
        .chain(dialled_authority.clone())
        .filter(|address| !address.is_empty())
    {
        if !addresses
            .iter()
            .any(|held| held.eq_ignore_ascii_case(&address))
        {
            addresses.push(address);
        }
    }
    addresses
        .iter()
        .map(|address| planes.announcing(address, SERVICE_SIGNING_NAME))
        .collect()
}

/// Open the socket a load balancer is dialled at, or `None` when this engine vends no
/// listeners at all.
///
/// `callback` is the handle into the emulator this request is running within
/// (`ctx.callback()`), which is how a request the socket accepts reaches the data plane: the
/// socket is not a second emulator, it is a second ADDRESS of this one. It is also what makes
/// the region and name this handler carries a key within ONE store rather than a global one —
/// the request is handed back to THIS emulator, so it is answered out of the store its own
/// create wrote (see the module docs).
async fn open_listener<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    load_balancer_name: &str,
    callback: ::smithy_server_runtime::EmbeddedEmulator,
) -> Option<::emulator_server::ResourceListener> {
    let shared = (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()?;
    let listeners = shared.listeners();
    let handler = crate::service::listener_socket::ListenerSocket::new(
        region.to_string(),
        load_balancer_name.to_string(),
        callback,
        // The core's own TLS server, for a client that dials this address with `https://` —
        // which is what a client of an HTTPS or SSL listener does. The service never touches a
        // key or a certificate of its own.
        listeners.tls_upgrader().ok(),
    );
    // Opened on a task of its OWN, so a runtime that cannot bind a socket at all — one built
    // with no IO driver, which is what a host that drives this emulator in process may hand a
    // request — leaves this create without a socket instead of taking the request down with
    // it: the join answers `Err` and this answers `None`.
    ::tokio::spawn(async move { listeners.tcp_plaintext(handler).await.ok() })
        .await
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the NAME minted for a load balancer — kept beside the address it publishes — is
    /// one DNS label per part, carrying no port, the fixed `internal-` prefix when and only
    /// when `Scheme` is `internal`, then the load balancer's own name, a generated id, the
    /// region and the `elb` label ahead of a zone this emulator may announce in, and never a
    /// zone AWS serves.
    ///
    /// The rows span what the minting generalises over: the scheme (`internal`, the explicit
    /// `internet-facing`, and a name that itself begins with the `internal-` text, so the
    /// prefix is shown to come from the scheme rather than from the name), the form of
    /// `LoadBalancerName` (short, hyphenated, mixed case, and the 32 characters
    /// `AccessPointName` allows at most), the region, and the zone the name sits in.
    #[test]
    fn a_load_balancer_publishes_the_name_minted_for_it() {
        // (what the row exercises, region, name, scheme, zone)
        let rows: &[(&str, &str, &str, &str, &str)] = &[
            (
                "an internal load balancer",
                "us-west-2",
                "sim2real-behav-clb",
                super::super::SCHEME_INTERNAL,
                "localhost",
            ),
            (
                "an internet-facing load balancer with a short name",
                "eu-west-1",
                "clb",
                super::super::SCHEME_INTERNET_FACING,
                "localhost",
            ),
            (
                "a name in mixed case, in a zone this emulator is served under",
                "ap-southeast-2",
                "Mixed-Case-CLB",
                super::super::SCHEME_INTERNET_FACING,
                "emulator.example",
            ),
            (
                "the longest name a create accepts",
                "us-gov-west-1",
                "a-load-balancer-name-of-32-chars",
                super::super::SCHEME_INTERNAL,
                "localhost",
            ),
            (
                "a load balancer whose own name begins with the internal- text",
                "us-east-1",
                "internal-named-elb",
                super::super::SCHEME_INTERNET_FACING,
                "localhost",
            ),
        ];
        let mut minted: Vec<String> = Vec::new();
        for (case, region, name, scheme, zone) in rows {
            let published = published_dns_name(region, name, scheme, zone);
            let internal = *scheme == super::super::SCHEME_INTERNAL;
            let label = ::service_common::data_plane_addressing::dns_label(name);
            let expected_start = match internal {
                true => format!("{INTERNAL_NAME_PREFIX}{label}-"),
                false => format!("{label}-"),
            };
            assert!(
                published.starts_with(&expected_start),
                "case {case:?}: expected a name beginning {expected_start:?}, got {published:?}"
            );
            if !internal {
                // A name that itself begins with the text is not a load balancer carrying the
                // prefix: what an internal one would publish is the prefix AHEAD of this very
                // start.
                assert!(
                    !published.starts_with(&format!("{INTERNAL_NAME_PREFIX}{expected_start}")),
                    "case {case:?}: only an internal load balancer carries the \
                     {INTERNAL_NAME_PREFIX:?} prefix, got {published:?}"
                );
            }
            let expected_end = format!(".{region}.{ELB_DNS_LABEL}.{zone}");
            assert!(
                published.ends_with(&expected_end),
                "case {case:?}: expected a name ending {expected_end:?}, got {published:?}"
            );
            // One DNS label per part, and no port, scheme or path: a host name carries none.
            assert!(
                ::service_common::data_plane_addressing::addressed_port(Some(&published))
                    .is_none(),
                "case {case:?}: a published DNS name carries no port, got {published:?}"
            );
            for part in published.split('.') {
                assert!(
                    !part.is_empty()
                        && part.len() <= 63
                        && part
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'),
                    "case {case:?}: every label is a DNS label, got {part:?} in {published:?}"
                );
            }
            for suffix in ::service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES {
                assert!(
                    !published.ends_with(suffix),
                    "case {case:?}: the minted name must not sit in a zone AWS serves, got \
                     {published:?}"
                );
            }
            // The same inputs mint the same name, so every read of one record reports one
            // value.
            let again = published_dns_name(region, name, scheme, zone);
            assert_eq!(
                published, again,
                "case {case:?}: the minted name must be stable for one load balancer"
            );
            minted.push(published);
        }
        let distinct: ::std::collections::BTreeSet<&String> = minted.iter().collect();
        assert_eq!(
            distinct.len(),
            rows.len(),
            "each load balancer must mint a name of its own, got {minted:?}"
        );
    }
}
