// SPDX-License-Identifier: CC0-1.0

//! The HOST a REGIONAL custom domain name publishes for the endpoint that serves it — API
//! Gateway's `DomainName$regionalDomainName` and API Gateway V2's
//! `DomainNameConfiguration$ApiGatewayDomainName` — read once for both API Gateway surfaces.
//!
//! RULE: the member is an endpoint a client RESOLVES and then DIALS. "You set up this
//! association by adding a DNS record that points the custom domain name to this regional
//! domain name" (`DomainName$regionalDomainName`), and the client that follows that record
//! opens a connection to whatever it resolved — so the value has to be one of the hosts THIS
//! emulator answers that custom domain name on, and a NAME, because the record a caller is told
//! to write is a `CNAME` or a Route 53 ALIAS, whose target may be neither an address literal
//! nor carry a port.
//!
//! What satisfies both is the host this emulator was REACHED at ([`served_endpoint_host`]): the
//! name of that host where the request addressed a name, and the name RFC 6761 reserves for the
//! loopback interface the core binds its listeners on where it addressed an address. Every
//! custom domain name of the account is answered there — a request arriving with the name as
//! its `Host` is resolved through that record's own mappings to the api and stage they name,
//! whichever address it arrived at — so the published host really serves the record, which is
//! the whole of what the member promises.
//!
//! What is NOT published is a name of this emulator's own INVENTION: the
//! `d-<id>.execute-api.<region>` labels AWS gives that endpoint, written over a zone this
//! emulator announces in, is a name no resolver on the machine a client runs on answers, so a
//! caller that does exactly what the member documents — point its DNS record at the value and
//! dial it — can be given no address for it at all and reaches nothing. Neither is a host in
//! the zone AWS publishes its OWN endpoints in: a name under that one resolves nowhere near
//! this process or, worse, at genuine API Gateway infrastructure, so a client handed it leaves
//! the emulated environment carrying the credentials it holds.
//!
//! The PORT is no part of the value. The socket a regional custom domain name is served on
//! besides is opened by the core, which assigns its port; that `host:port` stays what the owning
//! service SERVES the record at and is not what the record publishes, because a member the model
//! declares to be a domain name cannot carry a port and still be the target of the DNS record
//! its own documentation tells a caller to write.
//!
//! One surface still publishes the invented name and is to be migrated onto this reading:
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice` composes its
//! `DomainName$regionalDomainName` through [`minted_regional_endpoint_host`], which says what
//! that costs. Nothing new composes a name — call [`served_endpoint_host`].

use crate::data_plane_addressing as addressing;

/// The host a REGIONAL custom domain name PUBLISHES for the endpoint that serves it, for the
/// request that MINTS the record — which stores the value, so every later read of that record
/// reports the same one.
///
/// The host this emulator is reached at, read through [`endpoint_host_reached_at`] from the
/// address this request STATED and the address this emulator is SERVED at: the one host a client
/// that resolved the caller's own DNS record and dialled it arrives at, and the host every custom
/// domain name of the account is answered on.
#[must_use]
pub fn served_endpoint_host(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    let base = ctx.endpoint();
    endpoint_host_reached_at(
        addressing::reached_emulator_endpoint_of_parts(ctx.parts()).as_deref(),
        addressing::served_endpoint_authority(base.as_str()).as_deref(),
    )
}

/// The host this emulator is reached at as a NAME: `reached` is the `host[:port]` the request
/// STATED it reached this emulator at (`None` for a request that stated none of its own), and
/// `served` the address this emulator is served at (`None` for one served on no port at all,
/// which is an in-process router).
///
/// The stated address is taken only where this emulator really ANSWERS there
/// ([`answers_at_the_stated_address`]) — a `Host` is the CLIENT's statement, and the value is
/// published to every later reader of the record, so a host a caller merely stated must not
/// become the host those readers are sent to. Otherwise the address this emulator is served at
/// is, and an emulator served at none binds every listener it opens on the loopback interface, so
/// the name RFC 6761 reserves for that interface is what such a record publishes.
///
/// Which NAME an address gives is the tree's one reading of it
/// ([`addressing::announced_zone_of_authority`]): the host's own name where it is a name, and the
/// loopback name — which a resolver answers with the interface the core binds its listeners on —
/// where it is an address, where it is a host AWS publishes its own endpoints at, or where there
/// is no address at all ([`addressing::LOOPBACK_ZONE`]).
#[must_use]
pub fn endpoint_host_reached_at(reached: Option<&str>, served: Option<&str>) -> String {
    let answering = reached
        .filter(|reached| answers_at_the_stated_address(reached, served))
        .or(served);
    match answering {
        Some(authority) => addressing::announced_zone_of_authority(authority),
        None => addressing::LOOPBACK_ZONE.to_string(),
    }
}

/// Whether this emulator answers at `reached`, the address a request STATED: the loopback
/// interface its listeners are bound on
/// ([`addressing::names_the_loopback_interface`], which is what a client configured with one
/// local endpoint URL dials), or the very host it is SERVED at — the two addresses that are this
/// emulator's own however a client spelled them.
///
/// Anything else a request may state is a host of the CALLER's choosing, which this emulator
/// answers nothing at: publishing one would hand the next reader of the record a host the caller
/// picked, and bound the set of hosts this service records as its own to what callers send.
fn answers_at_the_stated_address(reached: &str, served: Option<&str>) -> bool {
    if addressing::names_the_loopback_interface(reached) {
        return true;
    }
    served.is_some_and(|served| {
        addressing::host_only(served).eq_ignore_ascii_case(addressing::host_only(reached))
    })
}

/// The DNS ZONE this emulator may announce a name of its own in, for the request in `ctx` —
/// which is [`endpoint_host_reached_at`] read as a zone to write labels UNDER.
///
/// Kept for the API Gateway (REST) surface, which still publishes
/// `DomainName$regionalDomainName` as a name of this emulator's own invention written over this
/// zone ([`minted_regional_endpoint_host`]) rather than as a host this emulator answers on. That
/// surface is to be MIGRATED onto [`served_endpoint_host`] with the records its own replay
/// checks read: each of its records publishes a DISTINCT minted name today, which its suites
/// pin. Nothing new writes a name under this zone — call [`served_endpoint_host`].
#[must_use]
pub fn announced_zone(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    served_endpoint_host(ctx)
}

/// The host the API Gateway (REST) surface still MINTS for a regional custom domain name: the
/// `d-<id>.execute-api.<region>` labels AWS gives that endpoint, written over `zone`
/// ([`announced_zone`]), with `endpoint_id` the id that surface minted and stored.
///
/// NOT a host this emulator answers on, which is what [`served_endpoint_host`] reads and what
/// the member has to carry: no resolver on the machine a client runs on answers a name of this
/// emulator's own invention. Kept only for that surface until it is migrated; `endpoint_id`
/// and `region` are folded to single DNS labels ([`addressing::dns_label`]) because they become
/// ones.
#[must_use]
pub fn minted_regional_endpoint_host(endpoint_id: &str, region: &str, zone: &str) -> String {
    let label = addressing::dns_label(endpoint_id);
    let region = addressing::dns_label(region);
    format!("d-{label}.execute-api.{region}.{zone}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the published host is a host this emulator is reached at, as a name, with no port —
    /// a host this emulator itself answers on, and never one of AWS's own nor one a caller merely
    /// stated.
    ///
    /// The rows span what the reading generalises over: the address a request stated it reached
    /// this emulator at (a loopback address, an IPv6 literal, a loopback name, the very host this
    /// emulator is served at, a host AWS publishes its own endpoints at, a host of the CALLER's
    /// choosing), whether that address carried a port, whether this emulator is served at an
    /// address of its own at all, and a request that stated no address.
    #[test]
    fn the_published_host_is_a_host_this_emulator_is_reached_at() {
        // (case, the address the request stated, the address this emulator is served at, the
        // host published)
        let rows: &[(&str, Option<&str>, Option<&str>, &str)] = &[
            (
                "an emulator reached at a loopback address",
                Some("127.0.0.1:9297"),
                Some("127.0.0.1:9297"),
                "localhost",
            ),
            (
                "an emulator reached at an IPv6 loopback literal",
                Some("[::1]:9297"),
                Some("127.0.0.1:9297"),
                "localhost",
            ),
            (
                "an emulator reached at the loopback name itself",
                Some("localhost:9297"),
                Some("127.0.0.1:9297"),
                "localhost",
            ),
            (
                "an emulator reached at the name it is served at",
                Some("emulator.example.test:8443"),
                Some("emulator.example.test:8443"),
                "emulator.example.test",
            ),
            (
                "an emulator reached at the name it is served at, carrying no port",
                Some("emulator.example.test"),
                Some("emulator.example.test:8443"),
                "emulator.example.test",
            ),
            (
                "a request that addressed a host AWS publishes its own endpoints at",
                Some("apigateway.us-west-2.amazonaws.com"),
                Some("127.0.0.1:9297"),
                "localhost",
            ),
            (
                "a request stating a host of the caller's own choosing",
                Some("localhost.chosen-by-the-caller.test"),
                Some("127.0.0.1:9297"),
                "localhost",
            ),
            (
                "a request stating a host of the caller's own choosing, on an emulator served at \
                 a name",
                Some("localhost.chosen-by-the-caller.test"),
                Some("emulator.example.test:8443"),
                "emulator.example.test",
            ),
            (
                "a request that stated no address, on an emulator served at one",
                None,
                Some("127.0.0.1:9297"),
                "localhost",
            ),
            (
                "a request that stated no address, on an emulator served at none",
                None,
                None,
                "localhost",
            ),
        ];
        for (case, reached, served, expected) in rows {
            let published = endpoint_host_reached_at(*reached, *served);
            assert_eq!(
                published, *expected,
                "case {case:?}: expected {expected:?}, got {published:?}"
            );
            assert!(
                !published.contains(':'),
                "case {case:?}: a published domain name carries no port, got {published:?}"
            );
            assert!(
                published.parse::<::std::net::IpAddr>().is_err(),
                "case {case:?}: a published domain name is no address literal, got {published:?}"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(&published),
                "case {case:?}: a published domain name is never a host AWS publishes its own \
                 endpoints at, got {published:?}"
            );
            assert!(
                addressing::names_the_loopback_interface(&published)
                    || served.is_some_and(|served| {
                        addressing::host_only(served).eq_ignore_ascii_case(&published)
                    }),
                "case {case:?}: a published domain name is a host this emulator answers on — the \
                 loopback interface or the address it is served at ({served:?}) — got \
                 {published:?}"
            );
        }
    }
}
