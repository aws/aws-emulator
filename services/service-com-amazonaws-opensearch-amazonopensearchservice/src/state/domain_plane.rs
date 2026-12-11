// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS one domain's own data plane is SERVED at, and what keeps it open.
//!
//! `DomainStatus$Endpoint` is "the domain-specific endpoint used to submit index, search, and
//! data upload requests to the domain": not a label a caller reads back, but the endpoint a
//! client is CONFIGURED with. AWS publishes a bare HOST NAME there — no scheme, no port and no
//! path — so a client takes that value as a name: it resolves it, it signs it, it hands it to
//! an OpenSearch client as `hosts=[{'host': <endpoint>, …}]`, and it points a `CNAME` at it.
//! What this emulator publishes instead is the address a client of it can really open a
//! connection to ([`super::Domain::published_endpoint`]), and the name AWS's own labels form
//! over the zone this emulator may announce in ([`super::Domain::announced_host`]) is ANSWERED
//! beside it — here, and at the front door, which resolves a request by the host it carries
//! ([`crate::service::domain_rest`]).
//!
//! A domain gets a listener of ITS OWN, opened through the core
//! (`engine.listeners().tcp(..)`, which owns the socket, the bind interface, the TLS, the
//! connection cap and the idle timeout): ONE listener per domain, so the ADDRESS identifies
//! the domain and the whole path of a request stays the client's. The HTTP/1.1 the client then
//! speaks on that connection is framed by the `hyper` server on the decrypted stream
//! ([`http_wire`]), which is what lets this address ADMIT the requests a client sends it
//! concurrently — a bulk load from several threads — rather than shedding them. The address
//! the core assigned it is a SECOND address the same surface answers at, beside the one the
//! control plane publishes, and it is read off the domain's record
//! ([`super::Domain::plane_authority`]) by a caller in this process that opens a connection.
//!
//! The handle lives in
//! [`super::ComAmazonawsOpensearchAmazonopensearchserviceState::domain_planes`] under the
//! domain's name, beside the records that say which domains exist: dropping it closes the
//! port, so a deleted domain stops answering. How many ports one store can hold open is
//! bounded by the resources a caller may create: one per domain, and a store holds at most
//! [`super::DOMAIN_QUOTA`] of those.
//!
//! What the address answers is exactly what the front door's own path-style addressing
//! answers, out of the same records, because both go through
//! [`crate::service::domain_rest::serve_domain`]: the two addressings of one domain cannot
//! diverge in what they serve.
//!
//! An emulator that can open no listener at all (a host driving it on a runtime with no IO)
//! leaves the domain with no socket of its own, and the name it publishes keeps being answered
//! at the front door, so a domain is never left reporting an endpoint nothing serves.
//!
//! # Who answers at the endpoint
//!
//! A client INSIDE this emulator that was handed a domain's endpoint (a running function that
//! read `Endpoint` out of the control plane and sends to it) cannot read WHICH service answers
//! there off the value: the published host's first label is the domain's own, and the socket's
//! `host:port` is an address, so neither names a service. So BOTH are recorded with this
//! service's signing name where every such reader looks
//! ([`::service_common::published_data_planes`]) — for as long as the domain answers there,
//! which is why the handle that keeps the port open is what withdraws the records.

use super::ComAmazonawsOpensearchAmazonopensearchserviceState as ServiceState;

/// The HTTP/1.1 wire this address answers on, and what bounds one request of it: the framing
/// on the connection the core accepted, and the admission of the requests a client sends
/// concurrently.
mod http_wire;

/// One domain's data-plane listener: the address it answers on, and the handle that keeps it
/// open.
pub struct DomainPlane {
    /// The `host:port` a client in this process dials this domain at.
    authority: String,
    /// Every address recorded as ANSWERED by this service for this domain — this socket's own
    /// `host:port` and the host name the control plane publishes ([`Self::announcing`]) — so
    /// the drop below withdraws the very keys the publishes wrote.
    announced: Vec<String>,
    /// Where those records live, for as long as this handle does. `None` on an engine that
    /// vends no such records, where nothing was recorded either.
    published: Option<::service_common::published_data_planes::PublishedPlanes>,
    /// Held only to keep the port open; the core owns the socket and its TLS. Dropping it
    /// closes the port and severs what is in flight.
    _listener: ::emulator_server::ResourceListener,
}

impl DomainPlane {
    /// The `host:port` a client dials this domain's data plane at.
    #[must_use]
    pub fn authority(&self) -> &str {
        &self.authority
    }

    /// Record `host` — the NAME this emulator ALSO answers this domain at, beside the address
    /// its control plane publishes — as a host this service answers.
    ///
    /// Nothing about such a name says which service answers for it, so it is recorded here
    /// exactly as the address is, and withdrawn with it: a client in this process that
    /// resolves it by other means reaches this domain.
    fn announcing(&mut self, host: &str) {
        if let Some(published) = &self.published {
            published.publish(host, super::ARN_NAMESPACE);
        }
        self.announced.push(host.to_string());
    }
}

/// The record of WHO answers for this domain lasts exactly as long as its plane does: the
/// listener closes as this handle drops (the delete that removes the domain drops it), so the
/// address and the name stop resolving to this service at the same instant rather than naming
/// a service for a domain that is gone.
impl Drop for DomainPlane {
    fn drop(&mut self) {
        if let Some(published) = &self.published {
            for announced in &self.announced {
                published.withdraw(announced);
            }
        }
    }
}

/// Written by hand rather than derived: a [`DomainPlane`] holds a core `ResourceListener`,
/// which is a live socket and carries no `Debug`. What is diagnosable is the address it
/// announced.
impl std::fmt::Debug for DomainPlane {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DomainPlane")
            .field("authority", &self.authority)
            .finish()
    }
}

/// Open the listener the domain `domain_name` is served on and record its address on the
/// stored domain, so a caller in this process can reach the domain at the address this
/// emulator answers it at.
///
/// Called by the create that stored the domain, after the store's lock is released and BEFORE
/// it answers, so the listener exists from the instant the domain does. The descriptors
/// withhold the endpoint until the cluster behind it is up
/// ([`super::Domain::cluster_exists`]), which is when the provisioning the clock owes the
/// domain falls due ([`super::DOMAIN_PROVISIONING`]) — so an endpoint a caller reads is one
/// that already answers. The bind therefore happens with no store held rather than on a task
/// of its own.
///
/// IDEMPOTENT, and checked BEFORE a socket is bound: a domain already served at an address
/// keeps that address, because a client may be dialling it. Nothing is recorded either when
/// no listener can be opened, or when the domain is already gone: the name the domain
/// publishes is then answered at the front door alone.
pub async fn publish<Eng: Send + Sync + 'static>(
    engine: ::std::sync::Arc<Eng>,
    state: &::engine::ServiceState<ServiceState>,
    domain_name: &str,
    callback: ::smithy_server_runtime::EmbeddedEmulator,
) {
    if state.lock().domain_planes.contains_key(domain_name) {
        return;
    }
    let Some(mut plane) = opened(engine, domain_name, callback).await else {
        return;
    };
    let authority = plane.authority().to_string();
    let mut store = state.lock();
    // Checked AGAIN under this guard, because the check above released it for the bind: a
    // second call that got there first has published an address a client may already be
    // dialling, and REPLACING its record would close that port. The address stands, and the
    // plane this call opened closes as it returns.
    if store.domain_planes.contains_key(domain_name) {
        return;
    }
    // The domain may have been deleted while the port was being bound; its address is then
    // nothing to publish, and the listener closes as this returns.
    let Some(record) = store.domains.get_mut(domain_name) else {
        return;
    };
    record.plane_authority = Some(authority);
    // The HOST NAME this emulator ALSO answers this domain at ([`DomainPlane::announcing`]) is
    // recorded as answered by this service, because a client in this process that resolves such
    // a name sends to it — and nothing about the name says which service answers for it. Read
    // off the record itself, so the name recorded is the name answered.
    let announced_host = record.announced_host();
    plane.announcing(&announced_host);
    store.domain_planes.insert(domain_name.to_string(), plane);
}

/// Open one domain's listener on a TASK of its own, so a runtime that cannot open a socket at
/// ALL leaves the domain served at the front door alone instead of taking the create down with
/// it.
///
/// A host may drive this emulator on an executor built with no IO driver — a current-thread
/// runtime a test harness or an embedding host built without one — where binding a socket is
/// not an error the bind reports but a panic the runtime raises. A panic on a task is the
/// task's ([`::tokio::task::JoinError`]), so it is answered here as "no listener could be
/// opened", which leaves the published name answered at the front door.
async fn opened<Eng: Send + Sync + 'static>(
    engine: ::std::sync::Arc<Eng>,
    domain_name: &str,
    callback: ::smithy_server_runtime::EmbeddedEmulator,
) -> Option<DomainPlane> {
    let named = domain_name.to_string();
    let opening = ::tokio::spawn(async move { open(engine, &named, callback).await });
    match opening.await {
        Ok(plane) => plane,
        Err(error) => {
            ::tracing::warn!(
                %error,
                domain_name,
                "a domain's data-plane address could not be opened on this runtime"
            );
            None
        }
    }
}

/// Open one domain's listener, or `None` when this engine vends none and when the socket
/// cannot be bound at all. Either leaves the domain answered at the front door rather than
/// taking the request down with it.
///
/// It runs with no store held, which is what keeps the bind off any lock: a host driving this
/// emulator in process may poll a request on another executor, or on a runtime built with no
/// IO driver, and neither can open a socket — which is why this answers `None` rather than
/// assuming one.
async fn open<Eng: Send + Sync + 'static>(
    engine: ::std::sync::Arc<Eng>,
    domain_name: &str,
    callback: ::smithy_server_runtime::EmbeddedEmulator,
) -> Option<DomainPlane> {
    let listeners = shared_engine(&*engine)?.listeners();
    // Where the address this listener is opened at is recorded, read before the engine is
    // handed to the handler below. `None` on an engine that vends no such records, which
    // records nothing and withdraws nothing.
    let published = ::service_common::published_data_planes::PublishedPlanes::of(&*engine);
    let handler = DomainRestServer {
        engine,
        domain_name: domain_name.to_string(),
        callback,
    };
    let listener = match listeners.tcp(handler).await {
        Ok(listener) => listener,
        // Reported rather than discarded, so a port range or a descriptor table that is
        // exhausted is told apart from a runtime that opens no sockets at all.
        Err(error) => {
            ::tracing::warn!(
                %error,
                domain_name,
                "a domain's data-plane address could not be opened"
            );
            return None;
        }
    };
    // The core's OWN reading of the address a client dials, which names the loopback interface
    // for a wildcard bind — where the bound address would be `0.0.0.0`, an address no client
    // dials — and brackets an IPv6 one, so the address parses wherever the operator bound it.
    let authority = ::service_common::data_plane_addressing::listener_authority(&listener);
    // Recorded as the port opens, under this service's own signing name — which is the
    // credential scope a client signs a request to this address with — so a client inside this
    // emulator that was handed the address can be routed to this service (see the module
    // docs). Withdrawn when the handle above is dropped.
    if let Some(published) = &published {
        published.publish(&authority, super::ARN_NAMESPACE);
    }
    Some(DomainPlane {
        announced: vec![authority.clone()],
        authority,
        published,
        _listener: listener,
    })
}

/// The shared engine behind a handler's `Eng`, which is what vends the core's listeners.
fn shared_engine<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<&::engine::InMemoryEngine> {
    (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()
}

/// Serves ONE domain's published address. The core owns the socket and the TLS on it; this
/// frames the HTTP/1.1 a client speaks on the decrypted stream ([`http_wire`]) and answers
/// each request out of the domain's own records.
///
/// The shared engine is held because the decisions this plane takes are not this service's
/// alone: WHO a request speaks for is a question about the account's identity records, which
/// live in that engine beside this service's own store
/// (`crate::service::domain_rest::serve_published`).
///
/// The CALLBACK is held for the same reason: what a request accepted here does is not this
/// service's alone either — a monitor run whose trigger fires publishes its action's
/// notification to another service's topic — and reaching that service in process is what this
/// handle is. It is the handle of the call that opened this listener, and it stays usable for
/// as long as the emulator does, so every request served at this address can hand over what it
/// owes just as one served at the front door can.
struct DomainRestServer<Eng> {
    engine: ::std::sync::Arc<Eng>,
    domain_name: String,
    callback: ::smithy_server_runtime::EmbeddedEmulator,
}

impl<Eng: Send + Sync + 'static> ::emulator_server::NativeHandler for DomainRestServer<Eng> {
    fn serve(&self, conn: ::emulator_server::ListenerConn) -> http_wire::Served {
        let engine = ::std::sync::Arc::clone(&self.engine);
        let domain_name = self.domain_name.clone();
        let callback = self.callback.clone();
        Box::pin(async move { http_wire::serve(engine, domain_name, callback, conn).await })
    }
}
