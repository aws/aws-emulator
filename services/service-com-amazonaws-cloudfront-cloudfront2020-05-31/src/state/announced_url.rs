// SPDX-License-Identifier: CC0-1.0

//! The ONE reading of the absolute URI this service ANNOUNCES for a resource — the address
//! a caller is handed to address that resource with afterwards.
//!
//! Every create on this surface that binds an output member to the `Location` header reports
//! such a URI: "the fully qualified URI of the new distribution resource just created"
//! (`CreateDistribution`'s `Location`) and the same member on each of the other creates. It
//! is the address an SDK's redirect handling, a CLI or any client that hands the value on
//! DIALS next, so it has to lead back to the endpoint this emulator answered the create on.
//! AWS's own published control-plane host ([`SERVICE_ENDPOINT`]) resolves away from this
//! process on the machine it runs on: a client that follows a URI rooted there leaves the
//! emulator for public AWS, where the resource does not exist, or reaches nothing at all.
//!
//! So the SCHEME and the HOST are the ones the CALLER reached this emulator at, and only the
//! PATH beneath them is the resource's own ([`location_uri`]). A caller that resolves AWS's own
//! hostnames on an emulator served at no address of its own is the one case where there is no
//! endpoint of this process to name, and it is answered the service's published host — the
//! address such a caller is already resolving.

use ::service_common::data_plane_addressing as addressing;

use super::SERVICE_ENDPOINT;

/// The `scheme://host[:port]` — no path — every URI this service announces is rooted on:
/// the endpoint the caller reached THIS request's answer at.
///
/// The whole composition is the tree's one reading of the base an emulator announces an
/// address of its own at (`service_common::data_plane_addressing::announced_emulator_base`),
/// so this service writes no second rule for where a client is talking to this process:
///
/// * the address a forwarding FRONT END states the client dialled IT at, over the scheme that
///   front end presents — a hop that re-addresses a request to the socket this process is
///   served on replaces the `Host` the client wrote with its own upstream, so that statement is
///   then the only surviving account of the address the client is holding, and a URI rooted at
///   the upstream socket instead names an address that client never dialled and cannot reach;
/// * else the emulator's own endpoint the REQUEST itself states, port included — a client
///   configured with one local endpoint URL resolves nothing else, so it is handed back the
///   very address it is already talking to;
/// * else this process's own host carrying the PORT such a request was dialled at on one of
///   AWS's own endpoint hosts, which is the front door that caller reached through its own
///   resolution of that name;
/// * else the address this process is SERVED at
///   ([`::smithy_server_runtime::OperationContext::endpoint`], "the base URL a later request
///   addresses… Callers send normally signed requests to it"), which is the answer for a caller
///   that addressed one of AWS's own hosts and for a resource created through an in-process
///   call of another service, so that caller's own client can reach the resource too.
///
/// An emulator served on no port at all ([`::smithy_server_runtime::UNSERVED_URL_BASE`]) has
/// no address of its own to name, and the caller that reached it on a service host resolves
/// AWS's own hostnames: that one is answered this service's published endpoint.
#[must_use]
pub fn announced_base(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    let endpoint = ctx.endpoint();
    // Without the trailing slash, which would double the separator in front of the path.
    let base = endpoint.as_str().trim_end_matches('/');
    match has_an_address_of_its_own(ctx.parts(), base) {
        true => addressing::announced_emulator_base(ctx.parts(), base),
        false => format!("https://{SERVICE_ENDPOINT}"),
    }
}

/// The `host[:port]` of THIS EMULATOR's own endpoint, for the request `ctx` is serving — the
/// address every value this service announces for a caller to dial is rooted at — or `None`
/// for a request this emulator has no address of its own to name to.
///
/// The authority half of [`announced_base`], read the same way and in the same order, so every
/// URI this service announces for a caller to follow is rooted at the one endpoint that caller
/// reached: what a forwarding front end states the client dialled it at, then the endpoint the
/// request states itself, then the port it was dialled at on one of AWS's own hosts, and behind
/// all three the address this process is served at.
///
/// A distribution's `DomainName` is NOT rooted here: it is a DNS name rather than a URI, so it
/// names no address of this emulator at all, and what decides whether a listener is opened for
/// that distribution to be dialled at is read here only for that
/// ([`crate::state::opened_edge_endpoint`]).
///
/// `None` is the one case where there is no endpoint of this process to name: a caller that
/// resolves AWS's own hostnames, reaching an emulator served on no port at all
/// ([`::smithy_server_runtime::UNSERVED_URL_BASE`]).
#[must_use]
pub fn announced_endpoint_authority(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Option<String> {
    let endpoint = ctx.endpoint();
    let base = endpoint.as_str().trim_end_matches('/');
    has_an_address_of_its_own(ctx.parts(), base)
        .then(|| addressing::announced_emulator_authority(ctx.parts(), base))
}

/// Whether this emulator has an address of ITS OWN to name to the request `parts`, on a process
/// served at `served_base` — the one question both readings above branch on.
///
/// It has one when the request reached it at an address of this emulator rather than at a host
/// that names some service (`addressing::reached_emulator_endpoint_of_parts`, which reads what a
/// forwarding front end states ahead of what the request states itself), and it has one whenever
/// this process is SERVED somewhere. Only a caller that resolves AWS's own hostnames, reaching a
/// process served on no port at all, leaves this emulator with no address to name.
fn has_an_address_of_its_own(parts: &::http::request::Parts, served_base: &str) -> bool {
    addressing::reached_emulator_endpoint_of_parts(parts).is_some()
        || addressing::served_endpoint_authority(served_base).is_some()
}

/// The fully qualified URI a `Location` header reports for `path`: the resource's own path
/// under the endpoint this request reached ([`announced_base`]), so following the header
/// reaches the resource that was just created rather than a host this emulator does not
/// serve.
#[must_use]
pub fn location_uri(ctx: &::smithy_server_runtime::OperationContext<'_>, path: &str) -> String {
    format!("{}{path}", announced_base(ctx))
}
