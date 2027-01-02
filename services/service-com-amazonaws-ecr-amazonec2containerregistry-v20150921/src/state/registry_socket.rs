// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS one registry of this emulator is reached at — the socket the core opens for it —
//! and the registry's own documented NAME over that socket, which is the AUTHORITY every
//! repository of that registry is PUBLISHED at.
//!
//! # Why a registry has a socket of its own
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for
//! container image `push` and `pull` operations": the value is an ADDRESS a container client
//! splits on the first `/`, DIALS what is ahead of that `/` and asks it for the repository the
//! path names. On AWS that authority is the registry's own DNS name
//! (`aws_account_id.dkr.ecr.region.amazonaws.com`), a name a client RESOLVES and reaches that
//! registry at.
//!
//! What is PUBLISHED is therefore that registry's OWN documented NAME written over an address
//! this emulator answers it at ([`published_registry_name`], [`super::registry_host_in_zone`]):
//! the owning account's registry id, the fixed `dkr` and `ecr` labels and the registry's Region,
//! over the zone the socket the core opened for it is announced in
//! ([`ensure_registry_socket`]) and carrying that socket's own port — then one `/` and EXACTLY
//! the repository's own name, with no scheme and no segment in between. The labels ahead of the
//! zone are what a client READS: they say which account's and which Region's registry holds the
//! repository, which is what a client deciding which registry to authenticate against, or
//! composing a container reference on the value, reads out of it.
//!
//! The zone those labels stand over is one that resolves to the interface the core binds its
//! listeners on
//! (`service_common::data_plane_addressing::announced_zone_of_authority` — the serving host's own
//! name, or the zone RFC 6761 reserves for the loopback interface), and never one AWS serves its
//! own registries in: a resolver answers a name there with genuine Amazon ECR, which would send
//! the next push out of the emulated environment carrying the credential its `docker login` was
//! issued with. So a client handed the value dials it as it stands and is served this registry's
//! registry API ([`addresses_a_published_registry`], [`::service_common::dialable_data_planes`],
//! `crate::service::registry_v2`).
//!
//! The `host:port` of the socket ITSELF, as the core reports it ([`RegistrySocket::address`]), is
//! SERVED beside the published name ([`addresses_a_published_registry`] answers for either), for a
//! client holding the bare address or pointed at it by hand.
//!
//! WHICH registry holds the repository is reported BESIDE the published value by
//! the members modelled for that identity (`Repository$registryId` is the owning account and
//! `Repository$repositoryArn` names the Region), off the same stored record; the address
//! itself serves ONE registry — one socket per Region ([`ensure_registry_socket`]) — so a request
//! that arrives there is answered for that registry
//! ([`ComAmazonawsEcrAmazonec2containerregistryV20150921State::region_served_at`](super::ComAmazonawsEcrAmazonec2containerregistryV20150921State::region_served_at),
//! [`registry_region_served_at`], which is the reading another service resolves a reference
//! written on a published value by), and a reference written on the registry's own name resolves
//! by those labels ([`super::registry_host_parts`], `super::dialled_registry_region`).
//!
//! Nothing is written between the authority and the name, because a client composes a container
//! reference by appending a tag or a digest to the value and a registry client asks the authority
//! it dialled for exactly the path that follows it.
//!
//! What a CALLER stated is never published: a `Host`
//! header is the client's own claim about where it dialled.
//!
//! The socket below is the transport: it is opened through the core, and every spelling of it —
//! the registry's own name over it, which is what is published, and the socket's own `host:port` —
//! is recorded as a plane this emulator serves
//! ([`::service_common::dialable_data_planes`], [`::service_common::published_data_planes`]), so
//! a client INSIDE this process that holds nothing but the published value opens a connection to
//! it and is served this registry's registry API, and a request that arrives with either spelling
//! as its `Host` is answered for the registry it names
//! ([`addresses_a_published_registry`], `super::dialled_registry_region`). Nothing here resolves
//! a name through the machine's resolver and nothing dials out of this process.
//!
//! Two registries are published at two different addresses, by their port,
//! and a request that arrives on one of them addresses that registry
//! ([`ComAmazonawsEcrAmazonec2containerregistryV20150921State::region_served_at`](super::ComAmazonawsEcrAmazonec2containerregistryV20150921State::region_served_at),
//! `super::dialled_registry_region`).
//! A registry of this emulator belongs to one account ([`super::registry_id`]) and serves one
//! Region, so the Region is what identifies one, and the socket is keyed by it.
//!
//! The socket is opened through the core (`engine.listeners()`), which owns the bind
//! interface, the port range and the connection caps, and every request it accepts is handed
//! to the router serving the call that opened it — so the registry API answers a request that
//! arrived here exactly as it answers one that arrived at the emulator's own front door
//! (`crate::service::registry_v2`), and nothing about a pull is decided twice. Only the
//! registry API's own path space is forwarded; this address is that plane's and nothing else's.
//!
//! Opening one is IDEMPOTENT and changes nothing a caller sees: the first socket a Region's
//! registry is given is kept for as long as the store lives, so a URI a client is holding keeps
//! naming the address that serves it, and every later read of that repository reports the same
//! value. An emulator whose engine vends no listener at all has no socket of its own to
//! publish, and then that registry's name is written over the endpoint the caller reached this
//! emulator on ([`super::announced_registry_endpoint`]) instead, which the front door serves this
//! same plane at.
//!
//! That is why a REPORTING operation may open one. A registry is not a resource a caller
//! creates — this account owns one in every Region, which `DescribeRegistry` answers for — so
//! its ADDRESS is owed to whoever asks about it, at the same instant, whether or not anybody had
//! called; and what opening it materialises is this emulator's own serving address rather than
//! anything of the registry's contents. No repository record is touched, nothing is defaulted
//! into one, and the address a later caller reads is the same address: a repository the registry
//! ITSELF minted (a pull through cache mirror, a replication copy) is therefore published
//! exactly where a repository a client created is, which is the property a reader of the member
//! depends on.
//!
//! What a registry is PUBLISHED at is RECORDED for that registry the first time one is published
//! (`ComAmazonawsEcrAmazonec2containerregistryV20150921State::published_registry_authorities`,
//! written by [`published_registry_authority`]) — that registry's name over the socket of its
//! own or, for a registry that was given none, over the endpoint the call that published it
//! reached this emulator on. Every operation that REPORTS a repository reads
//! that record, so a report carries the authority the repository was published at rather than one
//! composed again from the endpoint the report itself arrived on: a repository created through
//! one endpoint and read back through another reads back at the very value its create published.
//!
//! The record's life is the store's: dropping it closes the port and severs every connection on
//! it.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ::aws_smithy_runtime_api::client::http::HttpConnector;
use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_types::body::SdkBody;
use ::bytes::Bytes;
use ::emulator_server::{listener_caps, BrowserVerdict, ListenerConn, RemoteOrigins, TlsUpgrader};
use ::http_body_util::{BodyExt as _, Full, Limited};
use ::smithy_server_runtime::EmbeddedEmulator;
use ::tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// The scheme a client dials a registry address with: a container client talks to a registry
/// over HTTPS, and this socket terminates that half of its address through the core
/// ([`::service_common::in_band_tls`]), so the one address serves both a request made with TLS
/// and one made in the clear.
///
/// A repository's own URI carries NO scheme — the form AWS publishes the member in carries
/// none, and a container client supplies its own — so this is the scheme a forwarded request is
/// re-addressed under and nothing a published value spells.
const REGISTRY_SCHEME: &str = "https";

/// The SigV4 signing name of this service, under which a registry's own address is recorded as
/// a published data plane ([`::service_common::published_data_planes`]) — so an address this
/// service opened for one of its registries resolves to this service rather than to whatever
/// else reads a path on a host that names no service.
const SIGNING_NAME: &str = "ecr";

/// The address this emulator serves ONE registry's registry API at, and the handle that keeps
/// it open.
pub struct RegistrySocket {
    /// The `host:port` the core reports this socket as dialable at — the transport this
    /// registry's registry API is served over, SERVED beside the name every repository of this
    /// registry is PUBLISHED at ([`published_registry_authority`]): a client handed either value
    /// dials it as it stands and is served this registry.
    address: String,
    /// This registry's own documented NAME over that address ([`published_registry_name`]) — the
    /// AUTHORITY every repository of this registry is PUBLISHED at: a client reads the owning
    /// account and the Region off its labels, dials it, and is answered by this socket, and a
    /// reference written in it resolves in the registry its labels name.
    name: String,
    /// The socket itself. Never read: it is held because dropping it closes the port.
    _listener: ::emulator_server::ResourceListener,
    /// The record of this plane as the one answering at the addresses above, held because
    /// dropping it withdraws them exactly as dropping the listener closes the port.
    _dialable: Option<::service_common::dialable_data_planes::OpenedPlanes>,
}

/// Written by hand rather than derived: a core `ResourceListener` is not `Debug`. The socket is
/// reported by the address it answers on, which is what a reader needs.
impl std::fmt::Debug for RegistrySocket {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RegistrySocket")
            .field("address", &self.address)
            .field("name", &self.name)
            .finish()
    }
}

impl RegistrySocket {
    /// The `host:port` this socket answers at, as the core reports it — SERVED beside the name
    /// every repository of this registry is PUBLISHED at.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// This registry's own documented name over that address ([`published_registry_name`]) — what
    /// every repository of this registry is PUBLISHED at.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// The AUTHORITY every repository of the registry this account owns in `region` is PUBLISHED
/// at: that registry's own documented NAME over the address this emulator answers its registry
/// API on ([`published_registry_name`] over [`ensure_registry_socket`],
/// [`RegistrySocket::name`]).
///
/// A published authority is both READ and DIALLED. A container client splits
/// `Repository$repositoryUri` on the first `/`, takes what precedes it as the registry, reads the
/// owning account's registry id and the Region out of its labels — which is how it decides which
/// registry to authenticate against — and then RESOLVES that host and OPENS A CONNECTION to it.
/// So what is published carries the labels the registry URL format
/// `AuthorizationData$proxyEndpoint` documents
/// (`aws_account_id.dkr.ecr.region.amazonaws.com`) over the zone the serving address is announced
/// in, keeping that address's own port: the zone resolves to the interface the core binds its
/// listeners on, so the value is dialled as it stands. It is never written in a zone AWS serves
/// its own registries at, where a name is answered with genuine Amazon ECR, which would send the
/// next push out of the emulated environment carrying the credential its `docker login` was issued
/// with.
///
/// The `host:port` of that socket itself ([`RegistrySocket::address`]) is SERVED beside it: this
/// socket answers a request addressed to either ([`addresses_a_published_registry`]), a client of
/// this process opens a connection to either ([`::service_common::dialable_data_planes`]) and a
/// reference written on either resolves in the registry it names
/// (`super::registry_pull::parse_reference`).
///
/// It is the WHOLE of what precedes the repository's own name, as AWS's own layout is
/// (`<registry>/<repositoryName>`): nothing is written between the two, so a client appending a
/// tag or a digest to the value reaches the repository it names and the path this address is
/// asked for is exactly that repository's name.
///
/// The value is RECORDED for that registry the first time one is published
/// ([`record_published_registry_authority`]) and READ BACK from that record by every later
/// caller, so what a repository of this registry is reported at is the value it was PUBLISHED at
/// rather than one composed again per call: a repository created through one endpoint and read
/// back through another reads back at the create's own value. What is recorded is a name that
/// socket answers at ([`ensure_registry_socket`]), so an announced address can never drift
/// from an answered one.
///
/// An engine that vends no listener at all leaves a registry with no socket of its own, and then
/// that registry's name is written over the endpoint the CALLER reached this emulator on
/// ([`super::announced_registry_endpoint`]) instead: that endpoint is the one address such a
/// caller is
/// known to reach, and the front door serves this same `/v2` plane there, for any host a request
/// arrives with (`crate::service`). That value is recorded exactly as a socket's is, which is
/// what keeps such a registry's repositories reported at one authority instead of at whichever
/// endpoint each reader arrived on.
pub async fn published_registry_authority<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<super::ComAmazonawsEcrAmazonec2containerregistryV20150921State>,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> String {
    if let Some(published) = state.lock().registry_authority(region) {
        return published.to_string();
    }
    match ensure_registry_socket(engine, state, ctx, region).await {
        // Recorded with the socket it is the name of, under that socket's own guard.
        Some(published) => published,
        // No socket of its own: this registry's name over the endpoint the caller reached this
        // emulator on, which the front door serves this same plane at.
        None => record_published_registry_authority(
            state,
            region,
            published_registry_name(&super::announced_registry_endpoint(ctx), region),
        ),
    }
}

/// Record `published` as the authority the registry of `region` publishes its repositories at,
/// and answer the authority that registry is published at once the record is taken — the one
/// already recorded where another call recorded one first, so a published authority never
/// changes under a client holding a URI composed on it.
///
/// The record is what every later report of a repository reads
/// ([`published_registry_authority`],
/// `ComAmazonawsEcrAmazonec2containerregistryV20150921State::registry_authority`), so a reader
/// re-derives nothing from the endpoint its own call arrived at.
///
/// Bounded by [`MAX_PUBLISHED_REGISTRY_SOCKETS`], the same ceiling the sockets themselves are
/// held to: the Region keying it comes from the credential scope a request carried
/// (`super::request_region`), so the key space is a caller's to choose. Past the ceiling the
/// authority is answered without being recorded, which is the value the caller would have
/// composed anyway.
fn record_published_registry_authority(
    state: &::engine::ServiceState<super::ComAmazonawsEcrAmazonec2containerregistryV20150921State>,
    region: &str,
    published: String,
) -> String {
    let mut store = state.lock();
    if let Some(recorded) = store.registry_authority(region) {
        return recorded.to_string();
    }
    if at_the_published_ceiling(&store) {
        return published;
    }
    store
        .published_registry_authorities
        .insert(region.to_string(), published.clone());
    published
}

/// Whether an authority this registry PUBLISHED is a `host:port` of the interface the core
/// binds its listeners on — the tree's one reading of that question
/// (`service_common::data_plane_addressing::authority_names_a_bound_socket`), re-exported here
/// because this crate is the one a reader of a published registry authority already holds.
///
/// It is the form a socket of this emulator also answers at
/// ([`RegistrySocket::address`], [`::service_common::data_plane_addressing::published_listener_authority`]),
/// SERVED beside the name [`published_registry_authority`] announces, and is read by the reading
/// of a loopback-interface
/// host (`service_common::data_plane_addressing::names_the_loopback_interface`). A consumer that
/// has to tell whether a value it was handed is an address this emulator ANSWERS at reads these
/// rather than re-deriving which hosts and ports name a socket of this process — a reading that
/// drifts the moment the core binds a spelling one copy has not been taught.
pub use ::service_common::data_plane_addressing::authority_names_a_bound_socket;

/// The NAME this emulator PUBLISHES the registry of `region` at, written over `endpoint` — an
/// address this emulator answers that registry at: this registry's own documented labels
/// (the owning account's registry id, the fixed `dkr` and `ecr` labels and the Region,
/// [`super::registry_host_in_zone`]) over the ZONE that address is announced in
/// (`service_common::data_plane_addressing::announced_zone_of_authority`, the tree's one reading
/// of that question: the serving host's own name, or the zone RFC 6761 reserves for the loopback
/// interface the core binds its listeners on, and never a zone AWS publishes its own endpoints
/// in), keeping that address's own PORT.
///
/// It is the AUTHORITY every repository of this registry is published at
/// ([`RegistrySocket::name`], [`published_registry_authority`]), because both halves of what a
/// consumer does with the value are served by it: the labels ahead of the zone say WHICH account's
/// and which Region's registry holds the repository, which is what a client composing a container
/// reference or choosing a registry to authenticate against reads out of the authority, and the
/// zone they stand over resolves to the interface the core binds its listeners on, so the value is
/// DIALLED as it stands — the socket answers a request addressed to it
/// ([`addresses_a_published_registry`]), an in-process client opens a
/// connection to it ([`::service_common::dialable_data_planes`]), the front door answers a
/// request that arrives carrying it (`crate::service`), and a reference written in it
/// resolves in the registry its labels name (`super::registry_pull::parse_reference`). The labels
/// never stand over a zone AWS serves its own registries in, where a name resolves at genuine
/// Amazon ECR instead; the bare address those labels are written over is SERVED beside this name
/// ([`RegistrySocket::address`]), for a client holding it instead.
///
/// The ONE composer of such a name, so the socket's own record and every reader of it cannot
/// spell it two ways.
#[must_use]
pub fn published_registry_name(endpoint: &str, region: &str) -> String {
    use ::service_common::data_plane_addressing as addressing;

    let zone = addressing::announced_zone_of_authority(endpoint);
    let host = super::registry_host_in_zone(super::registry_id(), region, &zone);
    match addressing::addressed_port(Some(endpoint)).and_then(|port| u16::try_from(port).ok()) {
        Some(port) => addressing::host_port_authority(&host, port),
        None => host,
    }
}

/// Every address this emulator serves a registry of this account at — the authority each
/// registry's repositories are PUBLISHED at, as recorded for that registry, and the `host:port`
/// of every socket the core opened for one, read out of the shared engine.
///
/// The reading for ANOTHER service that has to tell whether a container-image reference a
/// caller brought in addresses a repository of this emulator's registry: such a reference is
/// written on what Amazon ECR published for the repository
/// ([`published_registry_authority`]), on the socket's own address or on the registry's own name,
/// so the authority it carries is one of these. A service that holds no such reference asks
/// nothing; an engine carrying no registry store answers the empty list, which names no address
/// at all.
#[must_use]
pub fn published_registry_authorities<Eng: Send + Sync + 'static>(engine: &Eng) -> Vec<String> {
    let Some(state) = super::service_state(engine) else {
        return Vec::new();
    };
    let store = state.lock();
    store
        .published_registry_authorities
        .values()
        .cloned()
        .chain(
            store
                .registry_sockets
                .values()
                .flat_map(|socket| [socket.address().to_string(), socket.name().to_string()]),
        )
        .collect()
}

/// The Region of the registry this emulator serves at `authority`, and `None` for an address
/// serving no ONE registry — the emulator's own front door, which answers for every registry it
/// holds — or an engine carrying no registry store at all.
///
/// The other half of the reading above, for a service that has to tell WHICH registry a
/// reference written on a published address names: one of those addresses serves one registry,
/// so a reference carrying it names that registry's Region exactly as the host AWS publishes
/// names it (`super::registry_host_parts`).
#[must_use]
pub fn registry_region_served_at<Eng: Send + Sync + 'static>(
    engine: &Eng,
    authority: &str,
) -> Option<String> {
    let state = super::service_state(engine)?;
    let region = state.lock().region_served_at(authority);
    region
}

/// The most REGISTRIES this service holds an open socket for at once.
///
/// Not an AWS quota: THIS emulator's own ceiling on a store that grows by one bound port per
/// Region a registry of this account has been asked about. The Region comes from the credential
/// scope the request carried (`super::request_region`), so the key space is a caller's to
/// choose and the count is bounded here rather than by what a caller asks for. It is far above
/// the Regions AWS publishes, so no legitimate caller meets it; past it a repository is
/// published on the endpoint the caller reached this emulator on instead
/// ([`published_registry_authority`]), which is the same address an engine vending no listener
/// publishes and which the front door serves the same plane at.
pub const MAX_PUBLISHED_REGISTRY_SOCKETS: usize = 64;

/// Whether this store holds as many PUBLISHED registries as it may — as many bound sockets, or
/// as many recorded authorities, as [`MAX_PUBLISHED_REGISTRY_SOCKETS`] admits.
///
/// Both are keyed by a Region a caller chose (`super::request_region`), so both are held to that
/// one ceiling and neither can be grown past it by presenting Region after Region. Read BEFORE a
/// socket is bound and again before the record is taken, so what is admitted is admitted under
/// the same guard it is written with.
fn at_the_published_ceiling(
    store: &super::ComAmazonawsEcrAmazonec2containerregistryV20150921State,
) -> bool {
    store.registry_sockets.len() >= MAX_PUBLISHED_REGISTRY_SOCKETS
        || store.published_registry_authorities.len() >= MAX_PUBLISHED_REGISTRY_SOCKETS
}

/// The authority the registry of `region` is PUBLISHED at — the `host:port`
/// of the socket serving it ([`RegistrySocket::address`]) — opening
/// that socket
/// when this emulator has published nothing for that registry yet, or `None` for an engine that
/// vends no listener at all and for a
/// Region past [`MAX_PUBLISHED_REGISTRY_SOCKETS`] — cases in which the caller publishes the
/// endpoint it reached this emulator on instead.
///
/// Idempotent, and SETTLED ONCE: a registry this emulator has already published an authority for
/// keeps it, whether that is a socket of its own or — for a registry
/// that was given none — the endpoint the publishing call reached this emulator at,
/// so a
/// published authority never changes under a client holding a URI composed on it. A socket-less
/// record therefore suppresses any later bind for that registry deliberately: the plane a client
/// dials at that address is the one the front door serves, for any host a request arrives with
/// (`crate::service`), and binding a socket afterwards would announce nothing new while moving
/// the address away from the value already handed out.
///
/// The store guard is taken
/// and released around the bind rather than held across it, because a lock held across an await
/// would make this future non-`Send`.
pub async fn ensure_registry_socket<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<super::ComAmazonawsEcrAmazonec2containerregistryV20150921State>,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Option<String> {
    let callback = ctx.callback();
    let region = region.to_string();
    {
        let store = state.lock();
        if let Some(open) = store.registry_authority(&region) {
            return Some(open.to_string());
        }
        // The ceiling is read BEFORE the bind, so a caller presenting Region after Region
        // cannot make this process hold more ports — or record more published authorities — than
        // this ([`MAX_PUBLISHED_REGISTRY_SOCKETS`]) of either.
        if at_the_published_ceiling(&store) {
            return None;
        }
    }
    let shared = (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()?;
    let listeners = shared.listeners();
    // Behind an `Arc`, because the same handler answers at both ends of this plane: the socket
    // the core accepts connections on, and the connections an in-process client opens to the
    // address this registry is published at ([`::service_common::dialable_data_planes`]).
    let handler = Arc::new(RegistryFrontDoor {
        callback: callback.clone(),
        // The core's own TLS server, lent to this plaintext socket so the `https://` a
        // container client dials this address with is terminated by the core rather than here.
        // An emulator that could prepare none serves the request made in the clear alone.
        upgrader: listeners.tls_upgrader().ok(),
    });
    let shared_handler =
        ::service_common::dialable_data_planes::SharedHandler(Arc::clone(&handler));
    // Opened on a task of its OWN, so a runtime that cannot bind a socket at all — one built
    // with no IO driver, which is what a host driving this emulator in process may hand a
    // request — leaves this call without an address of its own instead of taking the request
    // down with it: the join answers `Err` and this answers `None`.
    let opened =
        ::tokio::spawn(async move { listeners.tcp_plaintext(shared_handler).await.ok() }).await;
    let listener = opened.ok().flatten()?;
    let address = ::service_common::data_plane_addressing::listener_authority(&listener);
    // The socket just bound, in the spelling the caller that provisioned it can open a connection
    // to (the workspace's one reading of that question): a host that is not an address of the
    // interface the core bound reaches no socket of this emulator at all. It is SERVED beside the
    // name below, which is what is PUBLISHED for every repository of this registry.
    let authority =
        ::service_common::data_plane_addressing::published_listener_authority(&listener, ctx.parts());
    // This registry's own documented name, written over that very address
    // ([`published_registry_name`]) — the owning account's registry id, the fixed `dkr` and `ecr`
    // labels and the registry's Region, over the zone this emulator answers that address in and
    // on that address's own port. This socket answers a request addressed to it
    // ([`addresses_a_published_registry`]), a client inside this process opens a connection to it
    // and a reference written in it resolves here.
    let name = published_registry_name(&authority, &region);
    // What is PUBLISHED is that NAME: a consumer of the value reads the registry holding the
    // repository off the labels ahead of its zone — which account's and which Region's — and the
    // zone they stand over is one that resolves to the interface the core bound this socket on, so
    // the value is dialled as it stands. The bare address is served beside it.
    let published_at = name.clone();

    let mut store = state.lock();
    // Another request may have opened one for this registry while this one was binding, or
    // filled the last slot the ceiling admits; keep what is there, so a published authority
    // never changes under a client. Dropping the loser closes its port.
    if let Some(open) = store.registry_authority(&region) {
        return Some(open.to_string());
    }
    if at_the_published_ceiling(&store) {
        return None;
    }
    if let Some(planes) = ::service_common::published_data_planes::PublishedPlanes::of(shared) {
        // Every spelling of this socket, so an in-process request addressing any of them
        // resolves to this service.
        planes.publish(&address, SIGNING_NAME);
        planes.publish(&authority, SIGNING_NAME);
        planes.publish(&name, SIGNING_NAME);
    }
    // The addresses this plane answers at: the authority this registry is published at, the
    // `host:port` the core bound its socket on and this registry's own name — so a client of this
    // process that opens a connection to any of them is served this registry's own registry API,
    // with no socket in between.
    let dialable =
        ::service_common::dialable_data_planes::DialablePlanes::of(shared).map(|planes| {
            let plane = ::service_common::dialable_data_planes::served_in_process(handler, None);
            planes.opening(
                [authority.clone(), address.clone(), name.clone()],
                SIGNING_NAME,
                &plane,
            )
        });
    // The authority this registry is PUBLISHED at, recorded under the same guard the socket is
    // kept under so the record and the socket serving it are taken together: every later report
    // of a repository of this registry reads it ([`published_registry_authority`]) rather than
    // composing one of its own. It is this registry's own name over the socket serving it, which
    // that socket answers a request addressed to and an in-process client opens a connection to,
    // both recorded just above.
    store
        .published_registry_authorities
        .insert(region.clone(), published_at.clone());
    store.registry_sockets.insert(
        region,
        RegistrySocket {
            address,
            name,
            _listener: listener,
            _dialable: dialable,
        },
    );
    Some(published_at)
}

/// Serves one registry's published address: every request addressing the registry API is handed
/// to the router that answered the call which opened this socket, and answered with what that
/// router answered.
struct RegistryFrontDoor {
    /// The emulator the call that opened this socket was served by — the same router, the same
    /// engine, the same state. It is an IN-PROCESS handle: a request this socket accepts is
    /// dispatched inside this process and nothing here dials out, so the only address involved
    /// is the one the core bound.
    callback: EmbeddedEmulator,
    upgrader: Option<TlsUpgrader>,
}

impl ::emulator_server::NativeHandler for RegistryFrontDoor {
    /// One call per accepted connection. The handles are cloned into the connection's own
    /// future, which is what the core's `'static` handler contract asks for.
    fn serve(&self, conn: ListenerConn) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        let callback = self.callback.clone();
        let upgrader = self.upgrader.clone();
        Box::pin(serve_connection(callback, upgrader, conn))
    }
}

/// Speak HTTP/1.1 on one accepted connection until the client closes it, answering each request
/// from this emulator's router.
///
/// HTTP/1.1 only, as a container client's registry requests and the emulator's own front door
/// both speak: every request is fully buffered, so nothing relies on HTTP/2 streaming. The
/// header-read deadline and the body ceiling are the core's, so a client that dribbles a request
/// line, or sends more than one connection may carry, cannot hold the connection permit the core
/// issued for it.
async fn serve_connection(
    callback: EmbeddedEmulator,
    upgrader: Option<TlsUpgrader>,
    conn: ListenerConn,
) {
    let Some(conn) = ::service_common::in_band_tls::negotiated(conn, upgrader).await else {
        return;
    };
    let io = ::hyper_util::rt::TokioIo::new(conn);
    let service = ::hyper::service::service_fn(move |request: ::http::Request<_>| {
        let callback = callback.clone();
        async move {
            // A panic anywhere behind this address — in the dispatch machinery or in the
            // registry route the forwarded request reaches — is CONTAINED here and answered as
            // the protocol-shaped internal failure, exactly as the endpoint a control call
            // arrives on answers the same request: one client cannot take the connection, the
            // listener or the process down with it.
            let facts = ::emulator_server::RequestFacts::from_request(&request);
            Ok::<_, ::std::convert::Infallible>(
                ::emulator_server::contain_panics(facts, answer(callback, request)).await,
            )
        }
    });
    if let Err(error) = ::hyper::server::conn::http1::Builder::new()
        .timer(::hyper_util::rt::TokioTimer::new())
        .header_read_timeout(request_deadline())
        .serve_connection(io, service)
        .await
    {
        // A connection the client dropped, or a request this emulator could not frame, ends
        // here and takes nothing else with it: the next connection is served normally.
        ::tracing::debug!(%error, "a connection to a published registry address ended before its response");
    }
}

/// How many registry request BODIES this address reads at once: the core's own HTTP in-flight
/// cap, one permit per request, taken before a byte of a body is read and released when the
/// answer is written.
///
/// What one in-flight request may buffer is capped by [`body_ceiling`], so what the bodies in
/// flight hold at once is this count times that ceiling — the product the core's own HTTP
/// listeners bound — rather than the connection count times it. ONE semaphore for every
/// registry address of this service, because a client chooses how many connections exist. A
/// request that finds no permit is shed, which is what the core's own HTTP listener answers such
/// a request.
fn in_flight() -> Arc<Semaphore> {
    static IN_FLIGHT: OnceLock<Arc<Semaphore>> = OnceLock::new();
    Arc::clone(IN_FLIGHT.get_or_init(|| Arc::new(Semaphore::new(listener_caps::MAX_HTTP_INFLIGHT))))
}

/// How long one request on this address may take, from its first field byte to the answer: the
/// core's own HTTP request deadline, so this address bounds a request exactly as the core's HTTP
/// listeners do.
fn request_deadline() -> Duration {
    Duration::from_secs(listener_caps::HTTP_REQUEST_DEADLINE_SECS)
}

/// How many bytes of one request this address reads: the core's per-connection ceiling.
fn body_ceiling() -> usize {
    usize::try_from(listener_caps::MAX_BYTES_PER_CONN).unwrap_or(usize::MAX)
}

/// Answer one request to a published registry address from this emulator's router.
async fn answer(
    callback: EmbeddedEmulator,
    request: ::http::Request<::hyper::body::Incoming>,
) -> ::http::Response<Full<Bytes>> {
    let (parts, body) = request.into_parts();
    if let Some(refused) = refused_before_dispatch(&parts) {
        return refused;
    }
    // One permit per request IN FLIGHT, taken BEFORE a byte of the body is read: what the bodies
    // being read hold at once is then the in-flight cap times the ceiling below, rather than the
    // connection cap times it.
    let Ok(permit) = in_flight().try_acquire_owned() else {
        return plain(503, SERVER_BUSY);
    };
    let limited = Limited::new(body, body_ceiling());
    let served = ::tokio::time::timeout(request_deadline(), async move {
        // Held for the whole read and dispatch, and released with it.
        let _permit: OwnedSemaphorePermit = permit;
        let Ok(collected) = limited.collect().await else {
            return plain(413, BODY_TOO_LARGE);
        };
        let Some(forwarded) = forwarded(parts, collected.to_bytes()) else {
            return plain(400, NOT_A_REQUEST);
        };
        match callback.http_connector().call(forwarded).await {
            Ok(response) => {
                let status = response.status().as_u16();
                let mut answer = ::http::Response::builder().status(status);
                for (name, value) in response.headers().iter() {
                    answer = answer.header(name, value);
                }
                // A body this leg cannot frame is answered as an answer this address could not
                // produce rather than as that status with no bytes: an empty 200 would read to a
                // registry client as a manifest or a blob of length zero.
                let Some(body) = response.into_body().bytes().map(<[u8]>::to_vec) else {
                    return plain(502, NOT_SERVED);
                };
                let body = Bytes::from(body);
                answer
                    .body(Full::new(body.clone()))
                    .unwrap_or_else(|_| ::http::Response::new(Full::new(body)))
            }
            // The router is this same process, so this is no answer about a repository; it is
            // reported as an answer this address could not produce.
            Err(_) => plain(502, NOT_SERVED),
        }
    })
    .await;
    served.unwrap_or_else(|_| plain(504, REQUEST_TIMED_OUT))
}

/// The request the router is handed: the same method, path, query, body and fields — the `Host`
/// among them, so this service claims the request by its path exactly as it does at the front
/// door, and the registry the request addressed is read off the address it arrived on.
///
/// `None` for a request that does not render as one at all, which addresses nothing.
fn forwarded(parts: ::http::request::Parts, body: Bytes) -> Option<RtRequest> {
    let host = parts
        .headers
        .get(::http::header::HOST)
        .and_then(|value| value.to_str().ok())
        .or_else(|| parts.uri.host())?;
    let query = parts
        .uri
        .query()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    let uri = format!("{REGISTRY_SCHEME}://{host}{}{query}", parts.uri.path());
    let mut builder = ::http::Request::builder()
        .method(parts.method.clone())
        .uri(uri);
    for (name, value) in parts.headers.iter() {
        // The two framing fields describe a body this leg re-frames itself.
        if name == ::http::header::CONTENT_LENGTH || name == ::http::header::TRANSFER_ENCODING {
            continue;
        }
        builder = builder.header(name, value);
    }
    let built = builder.body(SdkBody::from(body)).ok()?;
    RtRequest::try_from(built).ok()
}

/// The refusals this address decides itself, before any request reaches the router: the
/// transport-safety checks the core applies to its OWN HTTP listeners, taken from the core's own
/// predicates so this address and a core listener decide them alike, and the plane this socket is
/// the address OF. `None` lets the request through to the router.
fn refused_before_dispatch(
    parts: &::http::request::Parts,
) -> Option<::http::Response<Full<Bytes>>> {
    let sent = |name: &str| parts.headers.get(name).and_then(|value| value.to_str().ok());

    // HTTP/1.1 requires a `Host`, and without an authority the rebinding guard cannot be run at
    // all, so a request carrying none is refused rather than served: this fails CLOSED, exactly
    // as the core's own HTTP listener does.
    let Some(host) = sent("host").or_else(|| parts.uri.host()) else {
        return Some(plain(421, HOST_REQUIRED));
    };
    // The hosts this address answers for: an ADDRESS of the interface this emulator's listeners
    // are bound on, which is the interface this socket itself is bound on (the loopback
    // interface by any of its spellings, or the address an operator bound this emulator on), and
    // the NAME this registry is published at — a registry authority of this account in a zone
    // that resolves to that same interface ([`addresses_a_published_registry`]), which is what a
    // client holding a repository's URI dials. Any other host is one somebody else's resolver
    // decides, which is what the rebinding guard refuses.
    if !::emulator_server::is_loopback_host(
        ::service_common::data_plane_addressing::host_only(host),
    ) && !::service_common::data_plane_addressing::host_names_the_bound_interface(host)
        && !addresses_a_published_registry(host)
    {
        return Some(plain(421, HOST_NOT_ALLOWED));
    }
    if ::emulator_server::is_websocket_upgrade(
        sent("connection"),
        sent("upgrade"),
        sent(":protocol"),
    ) {
        return Some(plain(501, NO_WEBSOCKETS));
    }
    if let BrowserVerdict::Forbid(reason) = ::emulator_server::classify_browser_request(
        sent("origin"),
        sent("sec-fetch-site"),
        // This address is the emulator's own, reached from the machine it runs on: the same
        // default a core HTTP listener carries, which admits no remote origin.
        &RemoteOrigins::SameOriginOnly,
        false,
    ) {
        return Some(plain(403, reason));
    }
    // A target that resolves out of the path space the registry API is served under names
    // another path entirely, and the path is the only thing that says which repository and which
    // content must answer.
    let path = parts.uri.path();
    if ::service_common::data_plane_addressing::carries_a_dot_segment(path) {
        return Some(plain(400, NOT_A_REQUEST));
    }
    // This socket is the address of ONE plane: this registry's own registry API. A request
    // addressing anything else is not forwarded at all — the control plane is reached at the
    // emulator's own endpoint.
    if !crate::service::addresses_the_registry_api(path) {
        return Some(plain(404, NO_SUCH_PATH));
    }
    None
}

/// Whether `host` is a NAME this registry is SERVED at: a registry authority of the account
/// this emulator serves ([`super::registry_host_parts`], held to [`super::registry_id`]) written
/// over a zone that resolves to the interface the core binds its listeners on
/// (`service_common::data_plane_addressing::names_the_loopback_interface`, which admits every
/// name RFC 6761 reserves under the loopback zone).
///
/// That is the form a repository's authority is PUBLISHED in
/// ([`published_registry_name`]), beside the bare address this socket also serves
/// ([`RegistrySocket::address`]). A name somebody else's resolver decides — a zone AWS serves
/// among them — or one naming another account's registry is refused by the guard above.
fn addresses_a_published_registry(host: &str) -> bool {
    ::service_common::data_plane_addressing::names_the_loopback_interface(host)
        && super::registry_host_parts(host)
            .is_some_and(|parts| parts.registry_id == super::registry_id())
}

/// One answer of this address's own, for a request the router never saw. Plain text rather than
/// a registry error document: which envelope an answer belongs in is the claiming service's to
/// decide, and no service was asked about this one.
fn plain(status: u16, message: &str) -> ::http::Response<Full<Bytes>> {
    let body = Bytes::from(message.to_string());
    ::http::Response::builder()
        .status(status)
        .header("content-type", "text/plain; charset=utf-8")
        .header("content-length", body.len().to_string())
        .body(Full::new(body.clone()))
        // Every argument is this function's own, so the builder cannot fail; answer a bare
        // status rather than panicking if it ever does.
        .unwrap_or_else(|_| {
            let mut response = ::http::Response::new(Full::new(body));
            *response.status_mut() = ::http::StatusCode::INTERNAL_SERVER_ERROR;
            response
        })
}

/// What this address answers a request whose `Host` is not the address it serves.
const HOST_NOT_ALLOWED: &str = "This address does not serve that host.\n";

/// What it answers a request that names no host at all, which no HTTP/1.1 request may.
const HOST_REQUIRED: &str = "This address requires the host it is addressed by.\n";

/// What it answers a WebSocket upgrade, which this address does not serve.
const NO_WEBSOCKETS: &str = "This address does not serve WebSocket connections.\n";

/// What it answers a request carrying more than one connection may.
const BODY_TOO_LARGE: &str = "This request is larger than this address accepts.\n";

/// What it answers a request that did not finish within one request deadline.
const REQUEST_TIMED_OUT: &str = "This request took longer than this address allows.\n";

/// What it answers a request that arrived while this address was already reading as many bodies
/// as it reads at once.
const SERVER_BUSY: &str = "This address is serving as many requests as it can. Try again.\n";

/// What it answers a request it could not read as one at all.
const NOT_A_REQUEST: &str = "This request could not be read.\n";

/// What it answers a request addressing something other than the registry API this address is
/// published for.
const NO_SUCH_PATH: &str = "This address serves the registry API of this registry.\n";

/// What it answers a request the router did not answer.
const NOT_SERVED: &str = "This request was not served.\n";

#[cfg(test)]
mod tests {
    use ::service_common::data_plane_addressing as addressing;

    /// The Regions the rows name a registry of: the `region` label of the registry URL format
    /// `AuthorizationData$proxyEndpoint` documents
    /// (`https://aws_account_id.dkr.ecr.region.amazonaws.com`), taken across partitions — two
    /// commercial Regions, one whose partition publishes its own DNS suffix, and a GovCloud
    /// Region — because the Region is a VARIABLE part of the published value and a reader
    /// recovers it from the label.
    const REGIONS: [&str; 4] = ["us-east-1", "eu-west-1", "cn-north-1", "us-gov-west-1"];

    /// The repository names the rows publish a URI for, which are forms `RepositoryName`'s
    /// pattern admits
    /// (`smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")`):
    /// the shortest the length bound allows, a plain name, a namespaced one, and the
    /// `<cachePrefix>/<upstream path>` form a repository held under a pull through cache rule
    /// carries — whose own `/` separators all follow the FIRST one, which is the split a
    /// container client makes.
    const NAMES: [&str; 4] = ["ab", "app", "team/app", "ptc-mirror/docker/library/busybox"];

    /// One address this emulator answers a registry at — the socket opened for that registry, or
    /// the endpoint the caller reached this emulator on where it has none — which is what the
    /// NAME served for that registry is written over.
    struct Endpoint {
        case: &'static str,
        /// The `host[:port]` that address is reported as.
        address: &'static str,
        /// The port it carries, which the served name keeps so the value is an ADDRESS and
        /// not only a name, and `None` for an address carrying none.
        port: Option<u16>,
        /// Whether a request addressed to the served NAME is answered by this registry's own
        /// socket: a name whose zone a resolver answers with the interface the core binds its
        /// listeners on. A name in a zone of an operator's own is not that interface's to claim,
        /// and such a client reaches the registry by the address the core recorded instead.
        answered_by_name: bool,
    }

    /// The addresses the rows write a registry's name over: the spellings the core reports a
    /// bound socket at, an address carrying no port, a host an operator serves this emulator
    /// under, and a host AWS publishes its OWN endpoints at — which is never a zone this
    /// emulator announces a name in.
    const ENDPOINTS: &[Endpoint] = &[
        Endpoint {
            case: "an IPv4 loopback socket",
            address: "127.0.0.1:38189",
            port: Some(38189),
            answered_by_name: true,
        },
        Endpoint {
            case: "another port of that interface",
            address: "127.0.0.1:9297",
            port: Some(9297),
            answered_by_name: true,
        },
        Endpoint {
            case: "a bracketed IPv6 loopback socket",
            address: "[::1]:9443",
            port: Some(9443),
            answered_by_name: true,
        },
        Endpoint {
            case: "the loopback zone itself, carrying no port",
            address: "localhost",
            port: None,
            answered_by_name: true,
        },
        Endpoint {
            case: "a host an operator serves this emulator under",
            address: "registry.emulator.test:8443",
            port: Some(8443),
            answered_by_name: false,
        },
        Endpoint {
            case: "a host AWS publishes its own endpoints at",
            address: "api.ecr.us-east-1.amazonaws.com",
            port: None,
            answered_by_name: true,
        },
    ];

    #[test]
    fn a_published_registry_name_is_a_registry_host_over_the_address_it_answers_at() {
        // RULE: the NAME this emulator SERVES a registry under — beside the address every
        // repository of it is published at — is that registry's own documented host layout: the
        // owning account's 12-digit registry id, the fixed `dkr` and `ecr` labels and the
        // registry's Region, in that order, followed by the zone this emulator answers that
        // registry in and that address's own port, and never a zone AWS serves its own registries
        // in. A repository's URI is an authority, one `/`, and exactly the repository's own name,
        // so a consumer that splits the value on the first `/` reads the repository off the path.
        // The rows cross the addresses this emulator answers a
        // registry at with the Regions a registry of this account serves and the repository-name
        // forms the model admits, the `<cachePrefix>/<upstream path>` name a pull through cache
        // repository carries among them.
        for row in ENDPOINTS {
            for region in REGIONS {
                let case = format!("{} ({}), registry of {region}", row.case, row.address);
                let authority = super::published_registry_name(row.address, region);

                // It is an AUTHORITY: no scheme and no path, so everything after the first `/`
                // of a published URI is the repository's own name.
                assert!(
                    !authority.contains("://") && !authority.contains('/'),
                    "case {case:?}: expected a host, not a URL, got {authority:?}"
                );
                assert!(
                    addressing::is_host_shaped(&authority),
                    "case {case:?}: expected an address a client can dial, got {authority:?}"
                );

                // The labels a consumer reads back, through this service's one reading of a
                // registry host: the owning account and the Region of the registry holding the
                // repository.
                let parts = crate::state::registry_host_parts(&authority).unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the owning account's registry id, the fixed \
                         `dkr` and `ecr` labels, the Region and the zone it is served in in \
                         {authority:?}"
                    )
                });
                assert_eq!(
                    (parts.registry_id, parts.region),
                    (crate::state::registry_id(), region),
                    "case {case:?}: expected the labels of {authority:?} to name this account's \
                     registry in {region:?}, got {parts:?}"
                );

                // The zone those labels are written over is one this emulator may announce a
                // name in, and never one AWS publishes its own endpoints in — a name there
                // resolves nowhere near this process, or at genuine Amazon ECR.
                assert!(
                    !parts.zone.is_empty()
                        && !addressing::addresses_an_aws_endpoint(
                            addressing::host_only(&authority)
                        ),
                    "case {case:?}: expected a zone this emulator answers in, got {authority:?}"
                );

                // And the PORT of the address it is written over is kept, so the value is an
                // address of this process rather than a name alone.
                assert_eq!(
                    addressing::addressed_port(Some(&authority)),
                    row.port.map(i32::from),
                    "case {case:?}: expected the port of {:?} in {authority:?}",
                    row.address
                );

                // A request addressed to the name is answered by the socket serving that
                // registry wherever the zone announced is the interface the core binds on.
                assert_eq!(
                    super::addresses_a_published_registry(&authority),
                    row.answered_by_name,
                    "case {case:?}: expected this registry's socket to answer {authority:?} \
                     ({}), got the opposite",
                    row.answered_by_name
                );

                // What a repository of that registry is published at, read the way a container
                // client reads it: the authority it dials, then exactly the repository's name.
                for name in NAMES {
                    let uri = crate::state::repository_uri(&authority, name);
                    let (dialled, path) = uri.split_once('/').unwrap_or_else(|| {
                        panic!("case {case:?}: expected <authority>/<name>, got {uri:?}")
                    });
                    assert_eq!(
                        (dialled, path),
                        (authority.as_str(), name),
                        "case {case:?}: expected {authority:?} to be addressed for {name:?}, got \
                         {uri:?}"
                    );
                }
            }
        }
    }
}
