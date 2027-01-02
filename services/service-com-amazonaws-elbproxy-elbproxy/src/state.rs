// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-elbproxy-elbproxy service.
//!
//! The service's primary resource is the PROXY, and this module is the one place a proxy
//! lives: `CreateProxy` writes a [`Proxy`] record here, `UpdateProxyConfiguration` and
//! `UpdateProxyNetworkConfiguration` rewrite that same record, and `GetProxy`,
//! `GetProxyConfigurationContents`, `ListProxies` and `DeleteProxy` all render their
//! answers from it rather than from the request that reached them. So a value a write
//! reported is the value every later read reports, and a value no read reports was
//! never stored.
//!
//! These are DERIVED on every read rather than frozen at create time, because the
//! clock, a later write or the address the request reached move them:
//!
//! * a proxy's [`ProxyStatus`] — a create hands back a proxy that is still being built, and
//!   the clock owes it `active` [`PROXY_READY_AFTER`] later whether or not anybody calls
//!   again ([`Proxy::status`]);
//! * a deleted proxy's status, for the same reason in the other direction
//!   ([`DeletedProxy::status`]);
//! * the Availability Zones a proxy's subnets lie in, which are Amazon EC2's facts rather
//!   than this service's (`network_placement`);
//! * the status of each certificate a proxy presents, which the clock owes `active` the same
//!   span after the call that made the association and `disassociated` the same span after
//!   the call that took it away (`certificate_associations`);
//! * how far each update submitted against a proxy has got, which the clock carries on
//!   whether or not anybody reads it, and which a newer update can overtake
//!   (`proxy_updates`);
//! * the value each attribute this service defines reports, which is the one written for it
//!   where a write named it and the attribute's own default everywhere else, so the stored
//!   map holds only what a caller wrote (`proxy_attributes`).
//!
//! The `configurationMetadata` a read reports is derived too, from the configuration the
//! proxy HOLDS ([`Proxy::configuration_metadata`]): each hash is taken over the bytes the
//! reads serve and each instant is the one those bytes were stored at, so a rewrite is
//! reported by every read.
//!
//! The `dnsName` every one of those replies carries is derived too, and from the PROXY: it is a
//! multi-label host composed from the proxy's own `name`, the id and Region its ARN carries and
//! the addressability its network configuration holds, over the zone this emulator may announce
//! a name of its own in (`published_dns_name`). `CreateProxy`, `GetProxy`, `ListProxies` and
//! `UpdateProxyNetworkConfiguration` are all handed that one zone and compose the name the same
//! way, so they cannot disagree.

mod certificate_associations;
mod certificate_consumers;
mod certificate_holder;
mod ip_addressing;
mod network_placement;
mod proxy_attributes;
mod proxy_updates;
mod published_dns_name;
mod published_names;
mod tags;

pub use certificate_associations::*;
pub use certificate_consumers::*;
pub use certificate_holder::*;
pub use ip_addressing::*;
pub use network_placement::*;
pub use proxy_attributes::*;
pub use proxy_updates::*;
pub use published_dns_name::*;
pub use tags::*;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use crate::ops::types::{
    ConfigurationMetadata, CreateProxyOutput, DeleteProxyOutput,
    GetProxyConfigurationContentsOutput, GetProxyOutput, ProxyNetworkConfiguration, ProxyStatus,
    ProxySummary, UpdateProxyNetworkConfigurationOutput,
};

/// The ARN namespace of this service, from `smithy_query(query="service_info")`:
/// `awsService.arnNamespace` = `elasticloadbalancing`, which is also the SigV4 signing name
/// it shares with the two Elastic Load Balancing APIs.
pub const ARN_NAMESPACE: &str = "elasticloadbalancing";

/// The region an ARN is minted in when the request carries no SigV4 credential scope to
/// read one from (an unsigned call in a test, say).
pub const DEFAULT_REGION: &str = "us-east-1";

/// The status code of a proxy that is still being built: `ProxyStatusCode`'s
/// `create-in-progress`, "the proxy is being created"
/// (`smithy_query(query="shape",shape="ProxyStatusCode")`).
pub const STATUS_CREATE_IN_PROGRESS: &str = "create-in-progress";

/// The status code of a proxy that has finished being built: `active`, "the proxy is
/// active".
pub const STATUS_ACTIVE: &str = "active";

/// The status code of a proxy whose delete has been accepted: `delete-in-progress`, "the
/// proxy is being deleted".
pub const STATUS_DELETE_IN_PROGRESS: &str = "delete-in-progress";

/// The status code of a proxy whose delete has finished: `deleted`, "the proxy has been
/// deleted".
pub const STATUS_DELETED: &str = "deleted";

/// How long after the call that starts it a clock-owed proxy transition falls due:
/// `create-in-progress` -> `active` for a create, and `delete-in-progress` -> `deleted`
/// for a delete.
///
/// A span this emulator chooses, not one AWS documents — it is never zero, so a caller
/// that reads a proxy straight after creating it still sees the transient status a real
/// client has to poll through, and it is short enough that a client script does not wait
/// on the emulator. The instant each move falls due is STORED
/// ([`Proxy::ready_at`]), so nothing sleeps for it: a read compares the clock to that
/// instant.
pub const PROXY_READY_AFTER: Duration = Duration::from_secs(3);

/// The most proxies this emulator holds for the account.
///
/// The store grows one record per create, and a record carries the configuration bytes the
/// request submitted, so without a ceiling a caller could grow it until the host ran out of
/// memory. Past it a create is refused with the modelled `ServiceQuotaExceededException`
/// rather than stored; AWS publishes no proxies-per-account quota for this service, so this
/// is the emulator's own bound on its store.
pub const MAX_PROXIES_PER_ACCOUNT: usize = 50;

/// The most `clientToken` -> proxy entries the store keeps, so the idempotency index cannot
/// grow without limit from calls that are refused or whose proxy was deleted
/// ([`ComAmazonawsElbproxyElbproxyState::remember_client_token`]).
pub const MAX_CLIENT_TOKENS: usize = 4 * MAX_PROXIES_PER_ACCOUNT;

/// The most deleted-proxy records the store keeps, so a repeat of an `@idempotent`
/// `DeleteProxy` can be answered from state rather than from the identifier the request
/// echoed ([`ComAmazonawsElbproxyElbproxyState::delete_proxy`]).
pub const MAX_DELETED_PROXIES: usize = MAX_PROXIES_PER_ACCOUNT;

/// The page size `ListProxies` uses when the caller sends no `maxResults`, and the ceiling
/// on any page: the maximum the model allows for `maxResults` (range 1..100). So an omitted
/// `maxResults` cannot render the whole store into one response, and the walk under the
/// state lock is bounded by a constant.
pub const MAX_PAGE_SIZE: usize = 100;

/// The most subnets one create may place a proxy in.
///
/// A proxy runs in the Availability Zones its subnets lie in, one node per zone, and the
/// most zones any AWS Region publishes is six (`service_common::aws_availability_zones`), so
/// a placement well past that names more subnets than a proxy can use. `SubnetDetailsList`
/// bounds its length at `min: 1` and nothing else
/// (`smithy_query(query="shape",shape="SubnetDetailsList")`), and this list is both what a
/// create RESOLVES against the account's network and what the stored record carries, so
/// without a ceiling one request could choose how much work a create does and how much it
/// stores.
pub const MAX_SUBNETS_PER_PROXY: usize = 16;

/// The most security groups one create may attach a proxy to, bounded for the same reason
/// [`MAX_SUBNETS_PER_PROXY`] is: `SecurityGroupDetailsList` carries no maximum either, and
/// every id in it is stored on the proxy.
pub const MAX_SECURITY_GROUPS_PER_PROXY: usize = 16;

/// The most updates one proxy's history keeps.
///
/// `UpdateProxyConfiguration` mints an update per call and the record holds what it minted,
/// so without a ceiling a caller could grow one proxy's history until the host ran out of
/// memory. Past it the update submitted longest ago is dropped, which is the one a caller is
/// least likely to still be asking about.
pub const MAX_UPDATES_PER_PROXY: usize = 20;

/// The `ProxyUpdateType` of an update submitted by `UpdateProxyConfiguration`:
/// `update-proxy-configuration`, the only value that enum carries
/// (`smithy_query(query="shape",shape="ProxyUpdateType")`).
pub const UPDATE_TYPE_CONFIGURATION: &str = "update-proxy-configuration";

/// The most attributes one create may set on a proxy. `ProxyAttributeList` carries no
/// maximum, and each entry is a key of up to 1024 and a value of up to 2048 characters that
/// the record holds for as long as the proxy lives.
pub const MAX_ATTRIBUTES_PER_PROXY: usize = 64;

/// The message a request whose list is longer than this service admits is refused with: the
/// member it was carried in and the ceiling it has to fit, in the form AWS words a
/// constraint violation of a member.
pub fn list_too_long_message(member: &str, limit: usize) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         Member must have length less than or equal to {limit}"
    )
}

/// Per-service state for com-amazonaws-elbproxy-elbproxy. A handler reaches it through [`service_state`].
///
/// `BTreeMap` rather than `HashMap` so `ListProxies` iterates in ARN order: the model
/// paginates it with an opaque `nextToken`, which can only resume a page from a stable
/// ordering.
#[derive(Debug, Default)]
pub struct ComAmazonawsElbproxyElbproxyState {
    /// Every proxy the account holds, by ARN — the identifier every other operation names
    /// one by (`ProxyIdentifier`).
    pub proxies: BTreeMap<String, Proxy>,
    /// The ARN of the proxy each NAME is taken by: "the name must be unique within your
    /// account for the Region" (`CreateProxyRequest$name`), so a create whose name is
    /// already here is a conflict.
    pub proxies_by_name: BTreeMap<String, String>,
    /// The ARN the proxy created with each `clientToken` carries, so a replay of that same
    /// create is answered with the proxy the first call made instead of creating a second
    /// one. Bounded by [`MAX_CLIENT_TOKENS`].
    pub client_tokens: BTreeMap<String, String>,
    /// The proxies that have been DELETED, by ARN: what a repeat of the `@idempotent`
    /// `DeleteProxy` is answered from. Bounded by [`MAX_DELETED_PROXIES`].
    pub deleted: BTreeMap<String, DeletedProxy>,
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsElbproxyElbproxyState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsElbproxyElbproxyState>)
}

/// The region the caller signed for, so an ARN this emulator mints carries the same region
/// the client addressed. Falls back to [`DEFAULT_REGION`] when the request carries no SigV4
/// credential scope.
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// A process-unique sequence number, so two proxies created inside the same nanosecond
/// still get distinct ids.
static ID_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// The number of hex characters a proxy's generated id carries.
///
/// The identifier every other operation names a proxy by is
/// `arn:…:proxy/<name>:<id>` with `<id>` matching `[a-zA-Z0-9]+`
/// (`ProxyIdentifier`'s pattern), and the id in the model's own examples is 16 hex
/// characters, so that is the width minted here.
const PROXY_ID_HEX_LENGTH: usize = 16;

/// A fresh id: 16 hex characters, unique BY CONSTRUCTION rather than by chance.
///
/// SHA-256 (the `sha2` crate) over `seed`, the instant the id is minted at and a
/// process-unique counter, truncated to [`PROXY_ID_HEX_LENGTH`] hex characters. The counter
/// is what makes it unique: two ids minted inside the same nanosecond from the same seed
/// still differ.
fn mint_hex_id(seed: &[&str], at: SystemTime) -> String {
    use ::sha2::{Digest, Sha256};

    let nanos = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sequence = ID_SEQUENCE.fetch_add(1, Ordering::Relaxed);

    let mut hasher = Sha256::new();
    for part in seed {
        hasher.update(part.as_bytes());
    }
    hasher.update(nanos.to_be_bytes());
    hasher.update(sequence.to_be_bytes());
    ::hex::encode(hasher.finalize())
        .chars()
        .take(PROXY_ID_HEX_LENGTH)
        .collect()
}

/// A fresh proxy id, minted over the proxy's name and the region it is created in.
fn mint_proxy_id(name: &str, region: &str, created_at: SystemTime) -> String {
    mint_hex_id(&[name, region], created_at)
}

/// A fresh id for an update submitted against the proxy `proxy_arn` names.
///
/// `ProxyUpdateIdentifier` is 1..64 characters of `[a-zA-Z0-9-]`, which the minted
/// hexadecimal satisfies.
pub fn mint_update_id(proxy_arn: &str, submitted_at: SystemTime) -> String {
    mint_hex_id(&[proxy_arn], submitted_at)
}

/// `arn:aws:elasticloadbalancing:<region>:<account>:proxy/<name>:<id>` — the form
/// `ProxyIdentifier`'s own pattern requires of the value every other operation names a
/// proxy by.
pub fn proxy_arn(region: &str, name: &str, id: &str) -> String {
    ::engine::emulator_arn(ARN_NAMESPACE, region, &format!("proxy/{name}:{id}"))
}

/// The SHA-256 hash of `bytes`, as the hexadecimal string `ConfigurationMetadata`'s
/// `configFileHash` ("the SHA-256 hash of the configuration file") and `configArchiveHash`
/// carry.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use ::sha2::{Digest, Sha256};

    ::hex::encode(Sha256::digest(bytes))
}

/// `SystemTime` as the modelled `Timestamp` this service reports: the instant cut down to
/// the whole second it falls in.
///
/// Every timestamp member of this service (`GetProxyResponse$createdAt`,
/// `ConfigurationMetadata$configFileLastUpdatedAt`/`$configArchiveLastUpdatedAt` and the
/// copies the other reads carry) is a plain `Timestamp` with no `@timestampFormat`, so
/// `rpcv2Cbor` writes each as an epoch-seconds value and this service reports those instants
/// in whole seconds: a response never carries a sub-second part. A record stamped straight
/// off the host clock has one, so the instant is cut HERE — at the one boundary where a
/// stored instant becomes a reported timestamp — rather than at each read's own call site.
///
/// Only the REPORTED value is cut: what the store measures its owed transitions against
/// keeps every bit of the instant it recorded ([`Proxy::ready_at`]), so a span this service
/// plans is unaffected by how an instant is reported.
///
/// Cut towards the past, never up, so a reported timestamp never names an instant that has
/// not happened yet, and monotonic: of two instants the later one is never reported earlier.
pub fn as_timestamp(instant: SystemTime) -> ::aws_smithy_types::DateTime {
    ::aws_smithy_types::DateTime::from(whole_second(instant))
}

/// The whole second `at` falls in, as an instant.
fn whole_second(at: SystemTime) -> SystemTime {
    match at.duration_since(SystemTime::UNIX_EPOCH) {
        // Past the epoch: drop the sub-second part of the elapsed span.
        Ok(since) => SystemTime::UNIX_EPOCH + Duration::from_secs(since.as_secs()),
        // Before it, which no instant a request reaches this service at is: the cut is still
        // towards the past, so a sub-second part counts as a whole second BACK.
        Err(before) => {
            let since = before.duration();
            let seconds = match since.subsec_nanos() {
                0 => since.as_secs(),
                _ => since.as_secs().saturating_add(1),
            };
            SystemTime::UNIX_EPOCH
                .checked_sub(Duration::from_secs(seconds))
                .unwrap_or(SystemTime::UNIX_EPOCH)
        }
    }
}

/// The pagination cursor for a page that starts at `key`.
///
/// Hex of the key rather than the key itself, so a caller can read no structure into the
/// token and has nothing to build one from: a `nextToken` is opaque and only ever travels
/// back unchanged.
pub fn encode_cursor(key: &str) -> String {
    ::hex::encode(key.as_bytes())
}

/// The inclusive start key a cursor minted by [`encode_cursor`] carries, or `None` when the
/// token was not minted by this service — which a list operation refuses rather than
/// silently treating as a start key.
pub fn decode_cursor(token: &str) -> Option<String> {
    String::from_utf8(::hex::decode(token).ok()?).ok()
}

/// One page of a `@paginated` list operation of this service.
pub struct Page<T> {
    /// The page's items, in key order.
    pub items: Vec<T>,
    /// The opaque cursor the next page resumes from, or `None` when this page is the last.
    pub next_token: Option<String>,
}

/// Read one page out of a key-ordered collection.
///
/// The model paginates `ListProxies` with `@paginated(inputToken: nextToken, outputToken:
/// nextToken, pageSize: maxResults, items: items)`, so: items come back in key order, at
/// most `max_results` of them, and the page resumes at `start` — the key a caller's
/// `nextToken` decoded to, via [`decode_cursor`]. Each operation's own `maxResults` range is
/// refused before a handler runs — `1..100` for `ListProxies`, `50..100` for
/// `ListProxyVersions`
/// (`smithy_query(query="operation",operation="ListProxies,ListProxyVersions")`) — and an
/// absent or larger one is clamped to [`MAX_PAGE_SIZE`], so no response renders more than one
/// page however large the collection is.
/// The returned token is already encoded, and the last page carries none.
///
/// Shared by every list operation of this service, so the one list still scaffolded
/// (`ListProxyUpdates`) pages the same way when it is written.
pub fn page<V, T>(
    source: &BTreeMap<String, V>,
    start: Option<&str>,
    max_results: Option<i32>,
    render: impl Fn(&V) -> T,
) -> Page<T> {
    let cap = max_results
        .filter(|requested| *requested > 0)
        .and_then(|requested| usize::try_from(requested).ok())
        .unwrap_or(MAX_PAGE_SIZE)
        .min(MAX_PAGE_SIZE);
    let start = start.unwrap_or_default().to_string();

    let mut items = Vec::new();
    let mut resume_from = None;
    for (key, value) in source.range(start..) {
        if items.len() >= cap {
            resume_from = Some(encode_cursor(key));
            break;
        }
        items.push(render(value));
    }

    Page {
        items,
        next_token: resume_from,
    }
}

/// The identity a create mints for a proxy: the id that distinguishes it from every other
/// proxy of that name the account ever had, and the ARN that carries that id.
///
/// The published DNS name a proxy answers at is minted from this identity too — its id is the
/// id that name carries — so the name a client resolves and the identifier it names the proxy by
/// state the same proxy (`published_dns_name`).
#[derive(Debug, Clone)]
pub struct ProxyIdentity {
    pub id: String,
    pub arn: String,
}

/// Mint the identity of the proxy `name` being created in `region` at `created_at`.
pub fn mint_identity(region: &str, name: &str, created_at: SystemTime) -> ProxyIdentity {
    let id = mint_proxy_id(name, region, created_at);
    ProxyIdentity {
        arn: proxy_arn(region, name, &id),
        id,
    }
}

/// One half of a proxy's configuration, as stored: the bytes that were submitted, the
/// SHA-256 `ConfigurationMetadata` reports over exactly those bytes, and the instant they
/// were stored.
///
/// The three travel together so a read can never report the hash of bytes it does not serve
/// or date them to an instant other than the one they were written at: a rewrite replaces
/// the whole record ([`StoredConfiguration::stored`]).
#[derive(Debug, Clone)]
pub struct StoredConfiguration {
    /// The bytes as submitted — what `GetProxyConfigurationContents` hands back.
    pub bytes: Vec<u8>,
    /// [`sha256_hex`] of [`StoredConfiguration::bytes`].
    pub hash: String,
    /// When these bytes were stored: the create that submitted them, or the update that
    /// rewrote them.
    pub updated_at: SystemTime,
}

impl StoredConfiguration {
    /// `bytes` as stored at `at`, with the hash taken over them here rather than by the
    /// caller.
    pub fn stored(bytes: Vec<u8>, at: SystemTime) -> Self {
        Self {
            hash: sha256_hex(&bytes),
            bytes,
            updated_at: at,
        }
    }
}

/// One update submitted against a proxy, as stored.
///
/// `UpdateProxyConfiguration` answers with "the ID of the update that was submitted", and
/// this is the update that id names — so the id a caller is handed is one this account
/// really holds rather than a value minted into a response and forgotten.
///
/// Only the SUBMISSION is stored: how far the update has got is derived from the instant it
/// was submitted and the clock on every read (`proxy_updates`), so no stored schedule can
/// disagree with when the update was submitted.
#[derive(Debug, Clone)]
pub struct ProxyUpdate {
    pub update_id: String,
    /// `ProxyUpdateType`, e.g. [`UPDATE_TYPE_CONFIGURATION`].
    pub update_type: String,
    pub submitted_at: SystemTime,
}

/// The `configurationMetadata` of a proxy, derived from the configuration it HOLDS.
///
/// Deliberately not a stored struct: `configFileHash` is "the SHA-256 hash of the
/// configuration file" and `configArchiveHash` "the SHA-256 hash of the configuration
/// archive. This value is absent when the proxy does not have a configuration archive" — so
/// each hash is taken over the bytes the reads SERVE, each is absent exactly when those
/// bytes are, and each instant is the one those bytes were stored at, whether that was the
/// create or a later rewrite.
fn configuration_metadata_of(
    config_file: Option<&StoredConfiguration>,
    config_archive: Option<&StoredConfiguration>,
) -> ConfigurationMetadata {
    ConfigurationMetadata {
        config_file_hash: config_file.map(|stored| stored.hash.clone()),
        config_archive_hash: config_archive.map(|stored| stored.hash.clone()),
        config_file_last_updated_at: config_file.map(|stored| as_timestamp(stored.updated_at)),
        config_archive_last_updated_at: config_archive
            .map(|stored| as_timestamp(stored.updated_at)),
    }
}

/// The message a read of a proxy this account does not hold is refused with.
///
/// Built from the request: the identifier it named is the only thing the caller can act on,
/// and it is reported verbatim — the fixed text is `Proxy not found: ` and the identifier
/// follows it.
///
/// The ONE wording, shared by every operation that resolves a `proxyIdentifier`.
pub fn proxy_not_found_message(identifier: &str) -> String {
    format!("Proxy not found: {identifier}")
}

/// The message a call whose `proxyIdentifier` resolves to no proxy of this account is
/// refused with, worded as this service's own `ValidationException`.
///
/// Built from the request: the identifier it named is the only thing the caller can act on.
/// `DeleteProxy` is the operation that states it — the model declares no not-found error for
/// it, and its output requires the identity of a proxy it deleted, which an identifier this
/// account never held a proxy for names none of.
pub fn proxy_identifier_refusal_message(identifier: &str) -> String {
    format!(
        "1 validation error detected: Value '{identifier}' at 'proxyIdentifier' failed to \
         satisfy constraint: Member must be the ARN of a proxy in this account"
    )
}

/// A proxy, as stored.
///
/// Every member each implemented operation reports comes from this record:
/// the identity minted for it, the configuration bytes it holds, the network
/// configuration resolved for it, and the instants its clock-owed status is read against.
#[derive(Debug, Clone)]
pub struct Proxy {
    pub arn: String,
    pub name: String,
    /// `ProxyType`, whose only value is `envoy`.
    pub proxy_type: String,
    pub proxy_version: String,
    pub role_arn: String,
    pub network_configuration: ProxyNetworkConfiguration,
    pub created_at: SystemTime,
    /// When this proxy's `create-in-progress` -> `active` move falls due
    /// ([`PROXY_READY_AFTER`]).
    pub ready_at: SystemTime,
    pub customer_kms_key_arn: Option<String>,
    /// The configuration file the proxy HOLDS: the bytes the create submitted or the last
    /// rewrite stored, with the hash and the instant that go with them. What
    /// `GetProxyConfigurationContents` returns and what `configFileHash` is taken over.
    pub config_file: Option<StoredConfiguration>,
    /// The configuration archive the proxy holds, on the same terms — absent when it has
    /// none, which a rewrite may also make it.
    pub config_archive: Option<StoredConfiguration>,
    /// The updates submitted against this proxy, by update id. Bounded by
    /// [`MAX_UPDATES_PER_PROXY`].
    pub updates: BTreeMap<String, ProxyUpdate>,
    /// The attributes a caller has WRITTEN on this proxy, by key: what a create stored and
    /// `UpdateProxyAttributes` writes. Every attribute this service defines is reported
    /// from it, the ones nobody wrote at their own defaults (`proxy_attributes`).
    pub attributes: BTreeMap<String, String>,
    /// The proxy's tags, by key: what a create stored and `TagResource` writes, and what
    /// `ListTagsForResource` reports — reached through `tags`. Removed with the proxy by
    /// [`ComAmazonawsElbproxyElbproxyState::delete_proxy`].
    pub tags: BTreeMap<String, String>,
    /// The certificates associated with this proxy, by certificate ARN, as
    /// `AssociateCertificate` stored them (`certificate_associations`). Removed with the
    /// proxy too.
    pub certificate_associations: BTreeMap<String, CertificateAssociationRecord>,
    /// The `@idempotencyToken` the create carried, so a replay of that same call can be
    /// recognised ([`Proxy::is_replay_of`]).
    pub client_token: Option<String>,
}

impl Proxy {
    /// A digest of everything a create submitted about this proxy.
    ///
    /// The stored members are plain `#[derive(Debug)]` data, so their rendering is total
    /// and deterministic — enough to tell "the same create, replayed" from "a different
    /// create carrying a token that was already used" without a `PartialEq` bound on the
    /// whole shape closure. The configuration bytes are represented by their SHA-256
    /// hashes, which the record already holds, so a megabyte of configuration is not
    /// formatted to compare two calls.
    ///
    /// The network configuration is in it as the placement the create RESOLVED
    /// (`network_placement`), which is what the record carries: it names the subnets, the
    /// security groups and the IP addressability the request asked for, so a token reused
    /// with a different placement is a different create. Where nothing at all is known
    /// about either placement — an emulator with no EC2 to ask, which reports no subnet and
    /// no VPC — the two creates are indistinguishable in state, and the replay is answered
    /// as one.
    fn submitted_digest(&self) -> String {
        format!(
            "{}|{}|{}|{}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}",
            self.name,
            self.proxy_type,
            self.proxy_version,
            self.role_arn,
            self.customer_kms_key_arn,
            self.config_file.as_ref().map(|stored| &stored.hash),
            self.config_archive.as_ref().map(|stored| &stored.hash),
            self.attributes,
            self.tags,
            self.network_configuration,
        )
    }

    /// Whether `candidate` is a replay of the create that made this record: the same
    /// `clientToken` AND the same submitted proxy.
    ///
    /// `clientToken` is "a unique, case-sensitive identifier that you provide to ensure the
    /// idempotency of the request" (`CreateProxyRequest$clientToken`), so the same token
    /// with the same input is answered with the proxy that token already made; the same
    /// token carrying a DIFFERENT proxy is a conflict rather than a replay.
    pub fn is_replay_of(&self, candidate: &Proxy) -> bool {
        self.client_token.is_some()
            && self.client_token == candidate.client_token
            && self.submitted_digest() == candidate.submitted_digest()
    }

    /// This proxy's status as of `now`.
    ///
    /// DERIVED, not stored: a create hands back a proxy in the non-terminal
    /// `create-in-progress` state, and the clock owes it `active` once
    /// [`PROXY_READY_AFTER`] has passed — whether or not anybody called again. `reasons` is
    /// `@required` and is empty for both: no reason applies to a proxy that is simply being
    /// built or simply serving.
    pub fn status(&self, now: SystemTime) -> ProxyStatus {
        let code = match now < self.ready_at {
            true => STATUS_CREATE_IN_PROGRESS,
            false => STATUS_ACTIVE,
        };
        ProxyStatus {
            code: code.to_string(),
            reasons: Vec::new(),
        }
    }

    /// The VPC this proxy is placed in, which is the `vpcId` of its own network
    /// configuration — the member `ListProxies` reports per proxy.
    pub fn vpc_id(&self) -> Option<String> {
        self.network_configuration.vpc_configuration.vpc_id.clone()
    }

    /// The id this proxy's ARN carries: the trailing field of `arn:…:proxy/<name>:<id>`, which
    /// is what distinguishes it from every other proxy of that name the account ever had.
    ///
    /// Read back off the ARN rather than held a second time, so the id a published name states
    /// is the id the identifier a caller names this proxy by carries.
    pub fn id(&self) -> &str {
        let resource = ::service_common::arn::parse(&self.arn)
            .map(|arn| arn.resource)
            .unwrap_or_default();
        resource.rsplit(':').next().unwrap_or_default()
    }

    /// The Region this proxy was created in, as its own ARN spells it.
    pub fn region(&self) -> &str {
        ::service_common::arn::parse(&self.arn)
            .map(|arn| arn.region)
            .unwrap_or_default()
    }

    /// This proxy's `configurationMetadata`, derived from the configuration it holds
    /// ([`configuration_metadata_of`]) rather than frozen at create time — so a rewrite is
    /// reported by every read, hash and instant together.
    pub fn configuration_metadata(&self) -> ConfigurationMetadata {
        configuration_metadata_of(self.config_file.as_ref(), self.config_archive.as_ref())
    }

    /// Record `update` against this proxy and answer its id.
    ///
    /// Bounded by [`MAX_UPDATES_PER_PROXY`]: once the history is full the update submitted
    /// longest ago is dropped before the new one is kept.
    pub fn record_update(&mut self, update: ProxyUpdate) -> String {
        let update_id = update.update_id.clone();
        while self.updates.len() >= MAX_UPDATES_PER_PROXY {
            let oldest = self
                .updates
                .values()
                .min_by_key(|held| held.submitted_at)
                .map(|held| held.update_id.clone());
            let Some(oldest) = oldest else {
                break;
            };
            self.updates.remove(&oldest);
        }
        self.updates.insert(update_id.clone(), update);
        update_id
    }

    /// The stored proxy as `CreateProxy`'s own output, publishing the name this proxy carries
    /// over `zone` ([`Proxy::dns_name`]) as its `dnsName`.
    pub fn to_create_output(&self, now: SystemTime, zone: &str) -> CreateProxyOutput {
        CreateProxyOutput {
            arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            r#type: Some(self.proxy_type.clone()),
            proxy_version: Some(self.proxy_version.clone()),
            dns_name: Some(self.dns_name(zone)),
            role_arn: Some(self.role_arn.clone()),
            network_configuration: Some(self.network_configuration.clone()),
            status: Some(self.status(now)),
            configuration_metadata: Some(self.configuration_metadata()),
            created_at: Some(as_timestamp(self.created_at)),
            customer_kms_key_arn: self.customer_kms_key_arn.clone(),
        }
    }

    /// The stored proxy as `GetProxy`'s output — the same members `CreateProxy` reported,
    /// read back out of the record that create wrote, publishing the same name as its
    /// `dnsName`.
    pub fn to_get_output(&self, now: SystemTime, zone: &str) -> GetProxyOutput {
        GetProxyOutput {
            arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            r#type: Some(self.proxy_type.clone()),
            proxy_version: Some(self.proxy_version.clone()),
            dns_name: Some(self.dns_name(zone)),
            role_arn: Some(self.role_arn.clone()),
            network_configuration: Some(self.network_configuration.clone()),
            status: Some(self.status(now)),
            configuration_metadata: Some(self.configuration_metadata()),
            created_at: Some(as_timestamp(self.created_at)),
            customer_kms_key_arn: self.customer_kms_key_arn.clone(),
        }
    }

    /// The stored proxy as `UpdateProxyNetworkConfiguration`'s output: the same members
    /// `GetProxy` reports, read back out of the record the update just wrote, so the call
    /// that changed the placement reports what the next read will report. A network update
    /// carries no addressability, so the name it publishes is the one every other reply
    /// publishes.
    pub fn to_network_update_output(
        &self,
        now: SystemTime,
        zone: &str,
    ) -> UpdateProxyNetworkConfigurationOutput {
        UpdateProxyNetworkConfigurationOutput {
            arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            r#type: Some(self.proxy_type.clone()),
            proxy_version: Some(self.proxy_version.clone()),
            dns_name: Some(self.dns_name(zone)),
            role_arn: Some(self.role_arn.clone()),
            network_configuration: Some(self.network_configuration.clone()),
            status: Some(self.status(now)),
            configuration_metadata: Some(self.configuration_metadata()),
            created_at: Some(as_timestamp(self.created_at)),
            customer_kms_key_arn: self.customer_kms_key_arn.clone(),
        }
    }

    /// The stored proxy as the `ProxySummary` `ListProxies` reports, publishing the same name
    /// as its `dnsName` as every other reply of this service.
    pub fn to_summary(&self, now: SystemTime, zone: &str) -> ProxySummary {
        ProxySummary {
            arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            r#type: Some(self.proxy_type.clone()),
            dns_name: Some(self.dns_name(zone)),
            vpc_id: self.vpc_id(),
            status: Some(self.status(now)),
            created_at: Some(as_timestamp(self.created_at)),
        }
    }

    /// The configuration contents of this proxy, as `GetProxyConfigurationContents` reports
    /// them: the bytes the proxy HOLDS, each included only when the request asked for it.
    ///
    /// "Retrieves the configuration file, the configuration archive, or both for the
    /// specified proxy" — `includeConfigFile` and `includeConfigArchive` select which, so a
    /// member the request did not ask for is absent rather than empty, and one it asked for
    /// that the proxy does not have is absent too.
    pub fn to_configuration_contents(
        &self,
        include_config_file: bool,
        include_config_archive: bool,
    ) -> GetProxyConfigurationContentsOutput {
        GetProxyConfigurationContentsOutput {
            configuration_file_contents: include_config_file
                .then(|| self.config_file.as_ref().map(|stored| stored.bytes.clone()))
                .flatten(),
            configuration_archive_contents: include_config_archive
                .then(|| {
                    self.config_archive
                        .as_ref()
                        .map(|stored| stored.bytes.clone())
                })
                .flatten(),
            configuration_metadata: Some(self.configuration_metadata()),
            customer_kms_key_arn: self.customer_kms_key_arn.clone(),
        }
    }
}

/// A proxy that has been deleted: what the account still knows about it once its record is
/// gone.
///
/// `DeleteProxy` is `@idempotent` and its output carries the `arn` and `name` of the proxy
/// it deleted as `@required` members, so a repeat of the same call has to answer with that
/// same identity — and this is where it comes from. The model declares no
/// `ResourceNotFoundException` for the operation, so the repeat is a success rather than a
/// refusal.
#[derive(Debug, Clone)]
pub struct DeletedProxy {
    pub arn: String,
    pub name: String,
    /// When this proxy's `delete-in-progress` -> `deleted` move falls due
    /// ([`PROXY_READY_AFTER`]).
    pub deleted_due_at: SystemTime,
}

impl DeletedProxy {
    /// This deleted proxy's status as of `now`: `delete-in-progress` until the clock has
    /// made the delete due, `deleted` after. Derived for the same reason
    /// [`Proxy::status`] is.
    pub fn status(&self, now: SystemTime) -> ProxyStatus {
        let code = match now < self.deleted_due_at {
            true => STATUS_DELETE_IN_PROGRESS,
            false => STATUS_DELETED,
        };
        ProxyStatus {
            code: code.to_string(),
            reasons: Vec::new(),
        }
    }

    /// This deleted proxy as `DeleteProxy`'s output.
    pub fn to_delete_output(&self, now: SystemTime) -> DeleteProxyOutput {
        DeleteProxyOutput {
            arn: self.arn.clone(),
            name: self.name.clone(),
            status: Some(self.status(now)),
        }
    }
}

impl ComAmazonawsElbproxyElbproxyState {
    /// The proxy `identifier` names, or `None` when the account holds none.
    pub fn proxy(&self, identifier: &str) -> Option<&Proxy> {
        self.proxies.get(identifier)
    }

    /// The proxy `identifier` names, to be CHANGED by an update operation — the one way a
    /// stored proxy is rewritten, so every read keeps answering from the single record.
    pub fn proxy_mut(&mut self, identifier: &str) -> Option<&mut Proxy> {
        self.proxies.get_mut(identifier)
    }

    /// Store `proxy` and answer the record as stored, so a create reports what a later read
    /// will report and not the value it was about to store.
    ///
    /// The name index and the idempotency index are written with it, so the next create of
    /// that name conflicts and a replay of that token is recognised.
    pub fn insert_proxy(&mut self, proxy: Proxy) -> &Proxy {
        let arn = proxy.arn.clone();
        self.proxies_by_name.insert(proxy.name.clone(), arn.clone());
        if let Some(token) = proxy.client_token.clone() {
            self.remember_client_token(token, arn.clone());
        }
        self.proxies.entry(arn).or_insert(proxy)
    }

    /// Index `token` to `arn`, making room first when the index is full.
    ///
    /// Bounded by [`MAX_CLIENT_TOKENS`]: a caller sends a fresh `clientToken` per attempt,
    /// including attempts that are refused, so the index would otherwise grow with the
    /// number of calls rather than with the number of proxies. A token whose proxy the
    /// account no longer holds is dropped first — it can no longer answer a replay with
    /// anything — and only when none of those is left does the first entry in key order go.
    pub fn remember_client_token(&mut self, token: String, arn: String) {
        while self.client_tokens.len() >= MAX_CLIENT_TOKENS {
            let stale = self
                .client_tokens
                .iter()
                .find(|(_, held)| !self.proxies.contains_key(*held))
                .map(|(token, _)| token.clone())
                .or_else(|| self.client_tokens.keys().next().cloned());
            let Some(stale) = stale else {
                break;
            };
            self.client_tokens.remove(&stale);
        }
        self.client_tokens.insert(token, arn);
    }

    /// The proxy a `clientToken` already created, when that token created one this account
    /// still holds.
    pub fn proxy_of_client_token(&self, token: &str) -> Option<&Proxy> {
        let arn = self.client_tokens.get(token)?;
        self.proxies.get(arn)
    }

    /// Delete the proxy `identifier` names — it and the tags and certificate associations it
    /// holds — and answer what the account now knows about it.
    ///
    /// `None` only when the identifier names no proxy this account ever held. A proxy that
    /// was already deleted answers its stored [`DeletedProxy`], which is what makes a repeat
    /// of this `@idempotent` operation answer the same identity as the first call.
    pub fn delete_proxy(&mut self, identifier: &str, now: SystemTime) -> Option<&DeletedProxy> {
        if let Some(proxy) = self.proxies.remove(identifier) {
            // The name is free again, and the tags, attributes and certificate associations
            // the record carried went with it.
            if self.proxies_by_name.get(&proxy.name) == Some(&proxy.arn) {
                self.proxies_by_name.remove(&proxy.name);
            }
            // Bounded by [`MAX_DELETED_PROXIES`]: the record whose delete fell due
            // longest ago is the one a repeat is least likely to still be asking about.
            while self.deleted.len() >= MAX_DELETED_PROXIES {
                let oldest = self
                    .deleted
                    .values()
                    .min_by_key(|record| record.deleted_due_at)
                    .map(|record| record.arn.clone());
                let Some(oldest) = oldest else {
                    break;
                };
                self.deleted.remove(&oldest);
            }
            self.deleted.insert(
                proxy.arn.clone(),
                DeletedProxy {
                    arn: proxy.arn.clone(),
                    name: proxy.name.clone(),
                    deleted_due_at: now + PROXY_READY_AFTER,
                },
            );
        }
        self.deleted.get(identifier)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a reported timestamp is the whole epoch second its instant falls in, cut
    /// towards the past.
    #[test]
    fn every_reported_timestamp_is_a_whole_number_of_seconds() {
        let at = |seconds: u64, nanos: u32| SystemTime::UNIX_EPOCH + Duration::new(seconds, nanos);
        let rows: &[(&str, SystemTime, i64)] = &[
            ("the epoch", SystemTime::UNIX_EPOCH, 0),
            ("a whole second", at(1_700_000_000, 0), 1_700_000_000),
            (
                "one nanosecond past a second",
                at(1_700_000_000, 1),
                1_700_000_000,
            ),
            (
                "the host clock's microsecond tail",
                at(1_797_449_762, 193_797_000),
                1_797_449_762,
            ),
            ("half a second", at(1_700_000_000, 500_000_000), 1_700_000_000),
            (
                "one nanosecond short of the next second",
                at(1_700_000_000, 999_999_999),
                1_700_000_000,
            ),
            (
                "an instant before the epoch",
                SystemTime::UNIX_EPOCH - Duration::new(2, 500_000_000),
                -3,
            ),
        ];
        for (case, instant, expected_seconds) in rows {
            let reported = as_timestamp(*instant);
            assert_eq!(
                reported.subsec_nanos(),
                0,
                "case {case:?}: a reported timestamp carries no sub-second part, got {reported:?}"
            );
            assert_eq!(
                reported.secs(),
                *expected_seconds,
                "case {case:?}: expected {expected_seconds} epoch seconds, got {reported:?}"
            );
        }
    }

    /// RULE: each half of `configurationMetadata` reports the SHA-256 of the bytes that half
    /// HOLDS and the instant those bytes were stored — so a rewrite of one half re-dates
    /// that half alone, and the proxy's creation instant is not what either half reports.
    #[test]
    fn each_configuration_half_is_hashed_and_dated_from_the_bytes_it_holds() {
        let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let rewritten_at = created_at + Duration::from_secs(900);

        let file = StoredConfiguration::stored(b"listeners: []".to_vec(), created_at);
        let archive = StoredConfiguration::stored(b"PK\x03\x04first".to_vec(), created_at);
        let rows: &[(&str, Option<&StoredConfiguration>, Option<&StoredConfiguration>)] = &[
            ("neither half", None, None),
            ("the file alone", Some(&file), None),
            ("the archive alone", None, Some(&archive)),
            ("both halves", Some(&file), Some(&archive)),
        ];
        for (case, held_file, held_archive) in rows {
            let metadata = configuration_metadata_of(*held_file, *held_archive);
            assert_eq!(
                (
                    metadata.config_file_hash.clone(),
                    metadata.config_archive_hash.clone(),
                ),
                (
                    held_file.map(|stored| sha256_hex(&stored.bytes)),
                    held_archive.map(|stored| sha256_hex(&stored.bytes)),
                ),
                "case {case:?}: each hash is taken over the bytes that half holds, got \
                 {metadata:?}"
            );
            assert_eq!(
                (
                    metadata.config_file_last_updated_at.is_some(),
                    metadata.config_archive_last_updated_at.is_some(),
                ),
                (held_file.is_some(), held_archive.is_some()),
                "case {case:?}: each half is dated exactly when it exists, got {metadata:?}"
            );
        }

        // A rewrite of ONE half re-dates that half and leaves the other where it was.
        let rewritten = StoredConfiguration::stored(b"listeners: [second]".to_vec(), rewritten_at);
        let metadata = configuration_metadata_of(Some(&rewritten), Some(&archive));
        assert_eq!(
            (
                metadata
                    .config_file_last_updated_at
                    .map(|instant| instant.secs()),
                metadata
                    .config_archive_last_updated_at
                    .map(|instant| instant.secs()),
            ),
            (
                Some(as_timestamp(rewritten_at).secs()),
                Some(as_timestamp(created_at).secs()),
            ),
            "case \"a rewrite of the file alone\": expected the file dated at the rewrite and \
             the archive still at the create, got {metadata:?}"
        );
        assert_eq!(
            metadata.config_file_hash.clone(),
            Some(sha256_hex(b"listeners: [second]")),
            "case \"a rewrite of the file alone\": the hash follows the bytes, got {metadata:?}"
        );
    }

    /// RULE: a proxy's update history is bounded — past the ceiling the update submitted
    /// longest ago is dropped, and the newest one is always kept.
    #[test]
    fn a_proxys_update_history_is_bounded() {
        let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut proxy = Proxy {
            arn: proxy_arn("us-west-2", "px", "0123456789abcdef"),
            name: "px".to_string(),
            proxy_type: "envoy".to_string(),
            proxy_version: "1.27".to_string(),
            role_arn: "arn:aws:iam::123456789012:role/elb-proxy".to_string(),
            network_configuration: ProxyNetworkConfiguration::default(),
            created_at,
            ready_at: created_at + PROXY_READY_AFTER,
            customer_kms_key_arn: None,
            config_file: Some(StoredConfiguration::stored(
                b"listeners: []".to_vec(),
                created_at,
            )),
            config_archive: None,
            updates: BTreeMap::new(),
            attributes: BTreeMap::new(),
            tags: BTreeMap::new(),
            certificate_associations: BTreeMap::new(),
            client_token: None,
        };

        let submitted = u64::try_from(MAX_UPDATES_PER_PROXY).unwrap_or(0) + 5;
        let mut recorded = Vec::new();
        for index in 0..submitted {
            let submitted_at = created_at + Duration::from_secs(index);
            recorded.push(proxy.record_update(ProxyUpdate::submitted(
                mint_update_id(&proxy.arn, submitted_at),
                UPDATE_TYPE_CONFIGURATION.to_string(),
                submitted_at,
            )));
            assert!(
                proxy.updates.len() <= MAX_UPDATES_PER_PROXY,
                "case \"update {index}\": expected at most {MAX_UPDATES_PER_PROXY} updates \
                 kept, got {}",
                proxy.updates.len()
            );
        }
        let newest = recorded.last().cloned().unwrap_or_default();
        assert!(
            proxy.updates.contains_key(&newest),
            "case \"more updates than the ceiling\": the newest update {newest:?} is kept, got \
             {:?}",
            proxy.updates.keys().collect::<Vec<&String>>()
        );
        assert_eq!(
            recorded
                .iter()
                .collect::<::std::collections::BTreeSet<&String>>()
                .len(),
            recorded.len(),
            "case \"more updates than the ceiling\": every minted update id is distinct, got \
             {recorded:?}"
        );
    }
}
