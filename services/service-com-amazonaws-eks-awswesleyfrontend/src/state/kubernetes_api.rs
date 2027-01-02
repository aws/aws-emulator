// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS a cluster's Kubernetes API server is reached at, and what answers
//! there.
//!
//! `Cluster$endpoint` is "the endpoint for your Kubernetes API server" and
//! `Certificate$data` is "the Base64-encoded certificate data required to
//! communicate with your cluster. Add this to the `certificate-authority-data`
//! section of the kubeconfig file for your cluster". Neither member is a label a
//! caller reads back: the documented thing to do with the pair is to build a
//! kubeconfig out of them and then TALK to the cluster — `POST
//! /api/v1/namespaces/{namespace}/pods`, `POST
//! /api/v1/namespaces/{namespace}/serviceaccounts/{name}/token` and the rest of
//! the Kubernetes API. So the endpoint has to be an address this emulator
//! answers the Kubernetes API on, under a certificate the published authority
//! signed.
//!
//! A name under Amazon EKS's own zone resolves to nothing on the machine this
//! emulator runs on, and the emulator's own front door serves the AWS control
//! plane rather than a cluster's Kubernetes paths — so every cluster gets a
//! listener of the EMULATOR's own, opened through the core
//! (`engine.listeners().tcp_plaintext(..)`, which owns the socket, the bind
//! interface — loopback unless the operator chose otherwise — the port range and
//! the connection caps), and publishes the `host:port` that listener answers on.
//!
//! # What the address serves, and under which certificate
//!
//! The first byte of a connection says what the client opened with
//! ([`::service_common::in_band_tls::TLS_RECORD_FIRST_BYTE`]): a TLS record, or a
//! request in the clear. ONE announced address therefore serves both the
//! `https://` a client of AWS dials and the `http://` a client that verifies
//! nothing dials.
//!
//! A TLS connection is terminated on THIS connection rather than at the core's
//! own TLS listener, because one announced address has to serve both the
//! `https://` a client of AWS dials and the `http://` a client that verifies
//! nothing dials — but the identity it is terminated under is the CORE's, taken
//! through the server side of a handshake the core lends out
//! (`engine.listeners().tls_upgrader()`): the certificate and its key stay in
//! the core, which owns TLS for every address this emulator opens, and that one
//! certificate is what the cluster publishes as the trust material beside this
//! address ([`super::served_endpoint_certificate_pem`]). So a client that
//! installs nothing but `certificateAuthority.data` verifies what it is
//! presented here.
//!
//! # What answers the request
//!
//! The cluster's own state and nothing else. A request is served the way an API
//! server serves one, in that order:
//!
//! 1. the credential the request presents names an IAM principal, and the cluster's
//!    own mapping for that principal — its ACCESS ENTRY, else the `aws-auth`
//!    ConfigMap of a cluster whose mode includes `CONFIG_MAP` — is the Kubernetes
//!    identity the request is served as ([`super::kubernetes_authentication`]); a
//!    principal neither mapping names authenticates as nobody. A bearer token the
//!    cluster itself issued for one of its service accounts is authenticated as that
//!    account instead ([`super::kubernetes_service_account_tokens`]);
//! 2. the cluster's RBAC objects and the access policies its entry associates decide
//!    whether that identity may do what the request addresses
//!    ([`super::kubernetes_rbac`]); one that may not is refused before anything is
//!    read or written;
//! 3. the objects ([`super::kubernetes_objects`]) answer it: every answer is computed
//!    from the namespaces, service accounts, pods and RBAC objects the cluster holds,
//!    and the one write a request makes is the object it creates. A projected service
//!    account token is minted by the EKS Auth plane
//!    ([`super::pod_identity_plane`]), because that plane is what answers for the
//!    token afterwards — the cluster's record of what it issued is what
//!    `AssumeRoleForPodIdentity` resolves a presented token against, so there is one
//!    registry rather than two;
//! 4. the request is RECORDED in the cluster's audit log
//!    ([`super::kubernetes_audit`]) while the `audit` control plane log type is
//!    enabled, naming the identity it was served as and the decision taken on it.
//!
//! Each of those steps takes this service's store for its own read and GIVES IT UP
//! again, deliberately: resolving the credential asks the other services' stores and
//! the audit record is delivered over the in-process callback, and neither may run
//! with this store held. The authorizer therefore decides on the state it read and the
//! routing re-reads it, which is what an API server does with two sequential reads
//! anyway.
//!
//! Dropping the handle closes the port and severs what is in flight, which is what
//! `DeleteCluster` does: a deleted cluster stops answering.

use ::std::future::Future;
use ::std::pin::Pin;
use ::std::sync::{Arc, OnceLock};
use ::std::time::{Duration as StdDuration, SystemTime};

use ::bytes::Bytes;
use ::emulator_server::{listener_caps, ListenerConn, NativeHandler};
use ::http_body_util::{BodyExt as _, Full, Limited};
use ::service_common::in_band_tls::{Prefixed, TLS_RECORD_FIRST_BYTE};
use ::tokio::io::AsyncReadExt as _;
use ::tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::kubernetes_api_services as api_services;
use super::kubernetes_aggregated_discovery as aggregated_discovery;
use super::kubernetes_audit::{AuditDelivery, AuditedRequest, ClusterAuditLog};
use super::kubernetes_authentication::{self as authentication, ApiServerPrincipals, TokenVerdict};
use super::kubernetes_autoscaling::{self as autoscaling, HORIZONTAL_POD_AUTOSCALERS_RESOURCE};
use super::kubernetes_collection_scope as collection_scope;
use super::kubernetes_container_run;
use super::kubernetes_custom_resource_definitions::{
    self as custom_resource_definitions, CUSTOM_RESOURCE_DEFINITIONS_RESOURCE,
};
use super::kubernetes_endpoint_slices::{self as endpoint_slices, ENDPOINT_SLICES_RESOURCE};
use super::kubernetes_endpoints::ENDPOINTS_RESOURCE;
use super::kubernetes_events::{self as events, EVENT_FIELD_SELECTORS};
use super::kubernetes_image_pull;
use super::kubernetes_impersonation as impersonation;
use super::kubernetes_jobs::{self as jobs, JOBS_RESOURCE};
use super::kubernetes_lists::ListRequest;
use super::kubernetes_metrics as metrics;
use super::kubernetes_objects::{
    NAMESPACED_FIELD_SELECTORS, NAMESPACE_FIELD_SELECTORS, POD_FIELD_SELECTORS,
    SERVICE_ACCOUNT_FIELD_SELECTORS,
};
use super::kubernetes_objects::{ApiRefusal, ClusterObjects};
use super::kubernetes_oidc_identity;
use super::kubernetes_openapi;
use super::kubernetes_pod_addressing;
use super::kubernetes_pod_exec::{self, PreparedExec};
use super::kubernetes_pod_logs::{self, LogRequest};
use super::kubernetes_persistent_volumes::{
    self as persistent_volumes, PERSISTENT_VOLUMES_RESOURCE, PERSISTENT_VOLUME_CLAIMS_RESOURCE,
    PERSISTENT_VOLUME_FIELD_SELECTORS,
};
use super::kubernetes_protobuf;
use super::kubernetes_proxy as proxy;
use super::kubernetes_rbac::{self as rbac, RbacResource};
use super::kubernetes_remote_command::{self as remote_command, AgreedUpgrade};
use super::kubernetes_secrets::{SECRETS_RESOURCE, SECRET_KIND};
use super::kubernetes_self_subject_review as self_review;
use super::kubernetes_service_account_tokens as service_account_tokens;
use super::kubernetes_services::SERVICE_FIELD_SELECTORS;
use super::kubernetes_storage_classes::{self as storage_classes, STORAGE_CLASSES_RESOURCE};
use super::kubernetes_subject_access_review as access_review;
use super::kubernetes_version_info;
use super::kubernetes_workloads::{self as workloads, WorkloadResource};
use super::pod_identity_plane::AuthPlane;
use super::ComAmazonawsEksAwswesleyfrontendState as ServiceStore;

/// The path every Kubernetes core-API request is addressed under.
const CORE_API_PREFIX: [&str; 2] = ["api", "v1"];

/// The subresource an object's STATUS is addressed under, which is where a client reads
/// one object's status rather than the whole object.
const STATUS_SUBRESOURCE: &str = "status";

/// The endpoints an API server reports its own health on, and the text each of them
/// answers while the server answers at all.
///
/// "The Kubernetes API server provides three API endpoints (`healthz`, `livez` and
/// `readyz`) to indicate the current status of the API server", each answering `ok` when
/// it is healthy — which is what a client that has just been handed an endpoint polls
/// before it addresses anything.
const HEALTH_ENDPOINTS: [&str; 3] = ["healthz", "livez", "readyz"];
/// See [`HEALTH_ENDPOINTS`].
const HEALTHY_BODY: &str = "ok";

/// The media type those endpoints answer their text with.
const HEALTH_MEDIA_TYPE: &str = "text/plain; charset=utf-8";

/// How many request BODIES this service reads at once across every cluster's
/// Kubernetes API address: the core's own HTTP in-flight cap, one permit per
/// request, taken before a byte of a body is read and released when the answer is
/// written.
///
/// ONE semaphore for the whole service, because a caller chooses how many
/// clusters exist and each one would otherwise raise the peak again. A request
/// that finds no permit is shed with the status the API server answers a request
/// it could not take.
fn in_flight() -> Arc<Semaphore> {
    static IN_FLIGHT: OnceLock<Arc<Semaphore>> = OnceLock::new();
    Arc::clone(
        IN_FLIGHT.get_or_init(|| Arc::new(Semaphore::new(listener_caps::MAX_HTTP_INFLIGHT))),
    )
}

/// How long one request may take, from its first header byte to the answer: the
/// core's own HTTP request deadline, so this address bounds a request exactly as
/// the core's HTTP listeners do.
fn request_deadline() -> StdDuration {
    StdDuration::from_secs(listener_caps::HTTP_REQUEST_DEADLINE_SECS)
}

/// How long a TLS handshake on this address may take, matching the deadline the
/// core puts on a handshake its own TLS server runs: a client that completes TCP
/// and then stalls the handshake cannot hold the connection permit the core
/// issued for it.
const HANDSHAKE_DEADLINE: StdDuration = StdDuration::from_secs(10);

/// The most bytes of ONE request a Kubernetes API server reads: the limit the
/// API server itself puts on a request body ("Request entity too large: limit is
/// 3145728"), under which every object it stores therefore fits.
///
/// It is what bounds the size of an object a create writes into this service's
/// store, beside the per-namespace counts the objects are bounded by
/// ([`super::kubernetes_objects::MAX_PODS_PER_NAMESPACE`] and its neighbours).
pub(super) const MAX_REQUEST_BYTES: usize = 3 * 1024 * 1024;

/// How many bytes of one request this address reads: the API server's own
/// request ceiling, never more than the core's per-connection ceiling.
fn body_ceiling() -> usize {
    usize::try_from(listener_caps::MAX_BYTES_PER_CONN)
        .unwrap_or(usize::MAX)
        .min(MAX_REQUEST_BYTES)
}

/// One answer this address writes, as the BODY a client reads it from: the bytes of a
/// document, and the STREAM a watch is answered with ([`super::kubernetes_watch`]).
///
/// One type for both, because the HTTP server serves one body type per connection and a
/// watch is answered on the same connection every other request is: a document is the
/// whole body at once, while a watch's events are written as they happen and the body
/// ends when the watch does.
#[derive(Debug)]
pub enum ApiBody {
    /// The bytes of one document, which is every answer but a watch's.
    Document(Full<Bytes>),
    /// The events of one watch, written as the cluster changes. Held behind an
    /// indirection: a watch carries the request it serves again and the objects it has
    /// already reported, which is far more than a document's bytes, and every answer this
    /// address writes would otherwise be that size.
    Watched(Box<super::kubernetes_watch::WatchStream>),
}

impl ApiBody {
    /// The body of one answer written whole.
    #[must_use]
    fn document(body: Full<Bytes>) -> Self {
        Self::Document(body)
    }
}

/// What the panic containment this address is served under builds a body from
/// (`::emulator_server::contain_panics`), and what every helper that renders a document
/// answers with.
impl From<Bytes> for ApiBody {
    fn from(bytes: Bytes) -> Self {
        Self::Document(Full::new(bytes))
    }
}

impl ::hyper::body::Body for ApiBody {
    type Data = Bytes;
    type Error = ::std::convert::Infallible;

    fn poll_frame(
        self: Pin<&mut Self>,
        context: &mut ::std::task::Context<'_>,
    ) -> ::std::task::Poll<Option<Result<::hyper::body::Frame<Bytes>, Self::Error>>> {
        // Both bodies can be moved while they are being polled — the document is its own
        // bytes and the watch holds its timer behind a pin of its own — so the body this
        // answer is, is reached without any pin projection.
        match self.get_mut() {
            Self::Document(body) => Pin::new(body).poll_frame(context),
            Self::Watched(stream) => Pin::new(stream.as_mut()).poll_frame(context),
        }
    }

    fn is_end_stream(&self) -> bool {
        match self {
            Self::Document(body) => body.is_end_stream(),
            // A watch ends when its own window passes, which nothing can say in advance.
            Self::Watched(_) => false,
        }
    }

    fn size_hint(&self) -> ::hyper::body::SizeHint {
        match self {
            Self::Document(body) => body.size_hint(),
            Self::Watched(_) => ::hyper::body::SizeHint::default(),
        }
    }
}

/// One cluster's Kubernetes API plane: the objects it holds, the address it is
/// published at, and what keeps that address open.
pub struct KubernetesApiPlane {
    /// The `host:port` a client dials this cluster's API server at, and `None`
    /// for a cluster whose listener could not be opened — which then publishes no
    /// endpoint at all rather than an address nothing serves.
    authority: Option<String>,
    /// The Kubernetes objects this cluster holds.
    pub objects: ClusterObjects,
    /// The registries that answer which IAM principal a credential presented at
    /// this address speaks for.
    principals: ApiServerPrincipals,
    /// Where this cluster's audit records go, which is the cluster's own control
    /// plane log group. Every request is recorded there while the `audit` log type
    /// is enabled, and none while it is not.
    audit: Option<ClusterAuditLog>,
    /// The Amazon ECR registries the kubelet of a node of this cluster pulls a
    /// pod's images from, as the stores that decide a pull
    /// ([`kubernetes_image_pull::settle_due_pulls`]) — and that answer what an image
    /// DECLARES as its own program, for a container whose pod declares none
    /// ([`kubernetes_container_run::settle_due_runs`]).
    pub(super) registry: kubernetes_image_pull::PullRegistries,
    /// The Amazon EC2 records this cluster's networking plugin addresses its pods
    /// out of: a pod's address is a secondary private address of its node's own
    /// elastic network interface
    /// ([`kubernetes_pod_addressing::settle_due_pod_addresses`]).
    addressing: kubernetes_pod_addressing::PodAddressPlane,
    /// The Amazon EC2 records the CSI driver of this cluster creates the storage
    /// behind its persistent volumes in: a dynamically provisioned volume is an
    /// Amazon EBS volume of the account
    /// ([`super::kubernetes_volume_provisioning::settle_due_volume_provisioning`]).
    volumes: super::kubernetes_volume_provisioning::VolumeProvisioningPlane,
    /// The register of the `address:port` pairs this emulator's workloads answer an HTTP
    /// request at, where a SERVER a pod's container starts is published
    /// ([`super::kubernetes_pod_servers`]): a pod's address is what a load balancer reaches
    /// a Kubernetes workload at, so what is listening there is read back through the one
    /// register every workload of this emulator publishes in. `None` for an engine that
    /// vends none, whose pods then serve at no address.
    pub(super) serving: Option<::service_common::served_http_addresses::ServedAddresses>,
    /// The LOG ROUTER of this cluster's Fargate capacity: what a pod a profile
    /// selected wrote is delivered to the destination the cluster's `aws-logging`
    /// ConfigMap names, as that profile's Pod execution role
    /// ([`super::kubernetes_fargate_logging`]).
    pub(super) fargate_logs: super::kubernetes_fargate_logging::FargateLogRouter,
    /// The task driving this cluster's POD CLOCK, and `None` while none is
    /// ([`drive_pod_clock`]): the steps its pods are owed are taken by one task at a time, so a
    /// cluster whose pods are waiting has one pump rather than one per request. Held so the
    /// pump is ABORTED with the cluster rather than outliving it.
    pod_clock: Option<::tokio::task::JoinHandle<()>>,
    /// The registry the service that REDEEMS a web identity token reads, where a
    /// projected service account token this API server issues is recorded: such a
    /// token is the web identity `sts:AssumeRoleWithWebIdentity` exchanges for a
    /// role session ([`super::pod_identity_plane::issue_service_account_token`]).
    pub(super) web_identity: Option<super::pod_identity_plane::WebIdentityRedeemers>,
    /// The EKS Auth plane this cluster's projected service account tokens are MINTED on,
    /// which is the plane that answers for one afterwards: the kubelet of a node projects
    /// a token into a pod's containers when it starts them
    /// ([`kubernetes_container_run::settle_due_runs`]), so the plane is held here as well
    /// as handed to the request the API address serves.
    pub(super) auth: Option<AuthPlane>,
    /// The in-process callback this cluster's DATA plane reaches the account's other
    /// services over: the AWS CLI a pod's container runs makes its credential exchange and
    /// its own call over it ([`super::kubernetes_container_aws_cli`]).
    pub(super) callback: ::smithy_server_runtime::EmbeddedEmulator,
    /// Held only to keep the port open; the core owns the socket. Dropping it
    /// closes the port and severs what is in flight.
    _listener: Option<::emulator_server::ResourceListener>,
}

impl KubernetesApiPlane {
    /// The URL this cluster publishes as its `endpoint`, and `None` for a plane
    /// with no address.
    #[must_use]
    pub fn endpoint_url(&self) -> Option<String> {
        self.authority
            .as_ref()
            .map(|authority| format!("https://{authority}"))
    }

    /// The `host:port` this plane answers on.
    #[must_use]
    pub fn authority(&self) -> Option<&str> {
        self.authority.as_deref()
    }
}

/// Written by hand rather than derived: the plane holds a live socket and a TLS
/// configuration carrying a private key, neither of which renders. What is
/// diagnosable is the address it answers on and how many objects it holds.
impl ::std::fmt::Debug for KubernetesApiPlane {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("KubernetesApiPlane")
            .field("authority", &self.authority)
            .field("namespaces", &self.objects.namespaces.len())
            .finish_non_exhaustive()
    }
}

/// The pump driving this cluster's pod clock dies WITH the cluster: dropping the plane — which
/// is what deleting the cluster does — ends the task that was settling the steps its pods were
/// owed, exactly as it closes the address the plane was answering on.
impl Drop for KubernetesApiPlane {
    fn drop(&mut self) {
        if let Some(pump) = self.pod_clock.take() {
            pump.abort();
        }
    }
}

/// Open the listener the cluster keyed `key` publishes its Kubernetes API at, seed
/// the objects its API server starts with, and PUBLISH the address on the stored
/// record — so every later read of that cluster reports the endpoint this emulator
/// answers it at.
///
/// Called by the create that stored the cluster, after the store's lock is
/// released. IDEMPOTENT, and checked before a socket is bound: a cluster that
/// already has a plane keeps it, because a client may be dialling it.
///
/// A cluster whose listener cannot be opened — an engine that vends none, no
/// runtime to bind a socket on, a port range that is exhausted — keeps its objects
/// and publishes NO endpoint: an address nothing serves is worse than none.
pub async fn publish<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    callback: ::smithy_server_runtime::EmbeddedEmulator,
    now: SystemTime,
) {
    if state.lock().kubernetes_api.contains_key(key) {
        return;
    }
    // The callback is the seam every cross-service call of this cluster's data plane goes
    // over: its audit log's export and its Fargate log router's delivery both hold one.
    let router_callback = callback.clone();
    let auth = super::pod_identity_plane::auth_plane(engine);
    let held_auth = auth.clone();
    let held_callback = callback.clone();
    let listener = open(engine, state, key, auth, callback.clone()).await;
    let authority = listener
        .as_ref()
        .map(::service_common::data_plane_addressing::listener_authority);
    let plane = KubernetesApiPlane {
        authority,
        objects: ClusterObjects::for_new_cluster(now),
        // The identities of the account, as the other services of this same
        // emulator hold them: a credential presented here is resolved against the
        // very records they wrote.
        principals: ApiServerPrincipals::of(engine),
        // The audit log of this cluster, reached over the callback into the emulator
        // the create is running within — the same seam every other cross-service
        // call of this service goes over.
        audit: Some(ClusterAuditLog::new(callback, &key.0, &key.1)),
        registry: kubernetes_image_pull::PullRegistries::of(engine),
        // The records the cluster's networking plugin takes a pod's address out
        // of, taken over the same seam and held for the same reason.
        addressing: kubernetes_pod_addressing::PodAddressPlane::of(engine),
        // The records this cluster's CSI driver creates a claim's volume in, taken
        // over the same seam and held for the same reason.
        volumes: super::kubernetes_volume_provisioning::VolumeProvisioningPlane::of(engine),
        // The register a server one of this cluster's pods starts is published in, taken
        // off the same shared engine and held for the same reason.
        serving: ::service_common::served_http_addresses::ServedAddresses::of(engine),
        // The log router beside the pods this cluster's Fargate profiles run,
        // reached over the same callback and holding the stores each of its own
        // calls is decided by.
        fargate_logs: super::kubernetes_fargate_logging::FargateLogRouter::of(
            engine,
            router_callback,
        ),
        // No pod is owed a step on a cluster that has just been created, so no pump is
        // driving its clock yet.
        pod_clock: None,
        // The registry a redeemer of a web identity reads, so a token this API
        // server issues can be exchanged for the role session a service account's
        // annotated IAM role vends.
        web_identity: super::pod_identity_plane::web_identity_redeemers(engine),
        // The plane a projected service account token of this cluster is minted on, and
        // the seam a pod's own program reaches the account's services over — both held for
        // the same reason the router above is: a pod's containers run at an instant no call
        // of this service is holding the engine at
        // ([`kubernetes_container_run::settle_due_runs`]).
        auth: held_auth,
        callback: held_callback,
        _listener: listener,
    };
    let endpoint = plane.endpoint_url();
    let mut store = state.lock();
    // The cluster may have been deleted while the port was being bound; there is
    // then nothing to publish, and the listener closes as this returns.
    let Some(record) = store.clusters.get_mut(key) else {
        return;
    };
    record.endpoint = endpoint;
    store.kubernetes_api.insert(key.clone(), plane);
}

/// Open one cluster's listener, or `None` when this engine vends none, when there
/// is no runtime to bind a socket on, and when the socket cannot be bound at all.
async fn open<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    auth: Option<AuthPlane>,
    callback: ::smithy_server_runtime::EmbeddedEmulator,
) -> Option<::emulator_server::ResourceListener> {
    let listeners = shared_engine(engine)?.listeners();
    // The core's own TLS server, lent to this plaintext handler for the
    // connections that open with a TLS record: the certificate and the key stay
    // in the core, which is where the one identity every address of this
    // emulator presents lives ([`super::served_endpoint_certificate_pem`]).
    let upgrader = listeners.tls_upgrader().ok();
    if upgrader.is_none() {
        ::tracing::warn!(
            region = %key.0,
            cluster = %key.1,
            "the core's TLS server could not be borrowed, so this cluster's endpoint answers \
             only in the clear"
        );
    }
    let handler = KubernetesApiSocket {
        state: state.clone(),
        key: key.clone(),
        auth,
        callback,
        upgrader,
    };
    // The runtime is asked for rather than assumed, and the bind runs on a task of
    // its OWN: a host driving this emulator in process may poll a request on
    // another executor, or on a runtime built with no IO driver, and neither can
    // open a socket.
    let runtime = ::tokio::runtime::Handle::try_current().ok()?;
    let opened = runtime
        .spawn(async move { listeners.tcp_plaintext(handler).await })
        .await;
    match opened {
        Ok(Ok(listener)) => Some(listener),
        Ok(Err(error)) => {
            ::tracing::warn!(
                %error,
                region = %key.0,
                cluster = %key.1,
                "a cluster's Kubernetes API address could not be opened"
            );
            None
        }
        Err(_cancelled) => None,
    }
}

/// The shared engine behind a handler's `Eng`, which is what vends the core's
/// listeners.
fn shared_engine<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<&::engine::InMemoryEngine> {
    (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()
}

/// Serves ONE cluster's published Kubernetes API address.
///
/// Cheap to clone — both fields are a handle or a key — which is what the core's
/// `'static` per-connection handler contract asks for.
#[derive(Clone)]
struct KubernetesApiSocket {
    /// The ONE shared store the control plane writes, so every connection is
    /// served from the objects and the configuration that store holds.
    state: ::engine::ServiceState<ServiceStore>,
    /// The `(region, cluster name)` this socket serves.
    key: (String, String),
    /// The plane a token this cluster issues is minted on.
    auth: Option<AuthPlane>,
    /// The seam a cross-service call of this address goes over, which is where the
    /// cluster's authenticator ASKS the token service whose signature a presented
    /// bearer token carries
    /// ([`super::kubernetes_authentication::token_cluster`]).
    callback: ::smithy_server_runtime::EmbeddedEmulator,
    /// The core's own TLS server, lent to this plaintext handler for a
    /// connection that opens with a TLS record: the core owns the certificate,
    /// the key and the configuration, and this handler can only run the server
    /// side of a handshake on its own connection. `None` when the core would
    /// lend none, in which case a client that dialled TLS is dropped rather than
    /// answered in the clear.
    upgrader: Option<::emulator_server::TlsUpgrader>,
}

impl NativeHandler for KubernetesApiSocket {
    fn serve(&self, conn: ListenerConn) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        let socket = self.clone();
        Box::pin(async move { socket.serve_connection(conn).await })
    }
}

impl KubernetesApiSocket {
    /// Serve one accepted connection: negotiate what the client opened with, then
    /// speak HTTP/1.1 on it until the client closes it — or until a request asks for
    /// the connection to be SWITCHED to another protocol, which the server completes
    /// once it has written the `101` (`with_upgrades`): a command run inside a pod's
    /// container is carried on the switched connection
    /// ([`super::kubernetes_pod_exec`]).
    async fn serve_connection(&self, conn: ListenerConn) {
        let Some(conn) = self.negotiated(conn).await else {
            return;
        };
        let io = ::hyper_util::rt::TokioIo::new(conn);
        let state = self.state.clone();
        let key = self.key.clone();
        let auth = self.auth.clone();
        let callback = self.callback.clone();
        let service = ::hyper::service::service_fn(move |mut request: ::http::Request<_>| {
            let state = state.clone();
            let key = key.clone();
            let auth = auth.clone();
            let callback = callback.clone();
            async move {
                // A panic anywhere behind this address is CONTAINED here and
                // answered as the protocol-shaped internal failure, exactly as the
                // endpoint a control call arrives on answers one: a single client
                // cannot take the connection, the listener or the process down with
                // it.
                let facts = ::emulator_server::RequestFacts::from_request(&request);
                // The connection itself, for a request that asks for the protocol to
                // be switched: it is handed back once the `101` has been written, and
                // taken HERE because the answer is decided from a request this then
                // consumes.
                let upgraded = ::hyper::upgrade::on(&mut request);
                Ok::<_, ::std::convert::Infallible>(
                    ::emulator_server::contain_panics(
                        facts,
                        answer(state, auth, callback, key, request, upgraded),
                    )
                    .await,
                )
            }
        });
        if let Err(error) = ::hyper::server::conn::http1::Builder::new()
            .timer(::hyper_util::rt::TokioTimer::new())
            .header_read_timeout(request_deadline())
            .serve_connection(io, service)
            .with_upgrades()
            .await
        {
            // A connection the client dropped, or a request this emulator could
            // not frame, ends here and takes nothing else with it.
            ::tracing::debug!(
                %error,
                "a connection to a cluster's Kubernetes API address ended before its response"
            );
        }
    }

    /// Read what the client opened the connection with and hand back the stream
    /// the request is read from: a TLS record is handshaked under the core's own
    /// certificate — the one identity every address this emulator opens presents,
    /// and the one a cluster publishes as its trust material
    /// ([`super::served_endpoint_certificate_pem`]) — and a request in the clear
    /// is read as it stands.
    ///
    /// `None` when there is nothing to serve on the connection: a client that sent
    /// nothing, a read that failed, a handshake that did not complete, and a
    /// connection that opened with TLS where the core lent none.
    async fn negotiated(&self, mut conn: ListenerConn) -> Option<ListenerConn> {
        let mut first = [0u8; 1];
        match ::tokio::time::timeout(HANDSHAKE_DEADLINE, conn.read(&mut first)).await {
            Ok(Ok(1)) => {}
            _ => return None,
        }
        let prefixed: ListenerConn = Box::new(Prefixed::new(first.to_vec(), conn));
        if first[0] != TLS_RECORD_FIRST_BYTE {
            return Some(prefixed);
        }
        // The handshake runs on the connection alone: this service's store is not
        // read for it and is therefore not held across it. No application protocol
        // is named, because what follows is HTTP/1.1 on a connection a client may
        // also have opened in the clear.
        let upgrader = self.upgrader.clone()?;
        match ::tokio::time::timeout(HANDSHAKE_DEADLINE, upgrader.accept(prefixed, None)).await {
            Ok(Ok((stream, _alpn))) => Some(stream),
            Ok(Err(error)) => {
                ::tracing::debug!(
                    %error,
                    "a TLS handshake on a cluster's Kubernetes API address was not completed"
                );
                None
            }
            Err(_) => None,
        }
    }
}

/// Answer one request to a cluster's Kubernetes API address.
///
/// The body is read under ONE in-flight permit and a byte ceiling, and the whole
/// answer under the request deadline, so what the bodies in flight hold at once is
/// the in-flight cap times that ceiling rather than the connection count times it.
async fn answer(
    state: ::engine::ServiceState<ServiceStore>,
    auth: Option<AuthPlane>,
    callback: ::smithy_server_runtime::EmbeddedEmulator,
    key: (String, String),
    request: ::http::Request<::hyper::body::Incoming>,
    upgraded: ::hyper::upgrade::OnUpgrade,
) -> ::http::Response<ApiBody> {
    let method = request.method().clone();
    let path = request.uri().path().to_string();
    // The credential the request presents, the agent that sent it, and the media type
    // it wrote its body in: all three are read off the headers before the body,
    // because the answer is decided by who is asking and how they wrote it as much as
    // by what was asked.
    let header_value = |name: ::http::header::HeaderName| {
        request
            .headers()
            .get(&name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    };
    let authorization = header_value(::http::header::AUTHORIZATION);
    let cluster_id = ::http::header::HeaderName::from_static(
        super::kubernetes_authentication::CLUSTER_ID_HEADER,
    );
    let cluster_id = header_value(cluster_id);
    let user_agent = header_value(::http::header::USER_AGENT);
    let accept = header_value(::http::header::ACCEPT);
    // The identity the request asks to be SERVED AS, which is not the one its
    // credential authenticates ([`super::kubernetes_impersonation`]): the user, and
    // every group the request asks that identity to carry — a header a client may
    // repeat, so all of its values are read.
    let impersonate_user = header_value(::http::header::HeaderName::from_static(
        super::kubernetes_impersonation::IMPERSONATE_USER_HEADER,
    ));
    let impersonate_groups: Vec<String> = request
        .headers()
        .get_all(::http::header::HeaderName::from_static(
            super::kubernetes_impersonation::IMPERSONATE_GROUP_HEADER,
        ))
        .iter()
        .filter_map(|value| value.to_str().ok())
        .map(str::to_string)
        .collect();
    let query = request.uri().query().map(str::to_string);
    // The media type the client wrote its body in, which is what says how the
    // body is read ([`read_manifest`]).
    let content_type = header_value(::http::header::CONTENT_TYPE).unwrap_or_default();
    // WHETHER this client asked for the connection to be SWITCHED, and to which
    // remote-command protocol: the one surface of this API server that is served on a
    // switched connection is the command a client runs inside a pod's container
    // ([`super::kubernetes_pod_exec`]).
    let agreed = remote_command::agreed_upgrade(request.headers());
    // The in-flight permit is WAITED for rather than demanded: an API server queues a
    // request that arrives while it is already serving its maximum and answers
    // `429 Too Many Requests` only when it could not take it at all, which is what
    // this answers when the wait runs out. The cap itself is the core's
    // ([`in_flight`]), so what the bodies in flight hold at once is unchanged.
    let acquired =
        ::tokio::time::timeout(request_deadline(), Arc::clone(&in_flight()).acquire_owned()).await;
    let Ok(Ok(permit)) = acquired else {
        return rendered(&ApiRefusal {
            status: 429,
            reason: "TooManyRequests",
            message: "Too many requests, please try again later.".to_string(),
            resource: None,
        });
    };
    let limited = Limited::new(request.into_body(), body_ceiling());
    let impersonate_groups: Vec<&str> =
        impersonate_groups.iter().map(String::as_str).collect();
    let served = ::tokio::time::timeout(request_deadline(), async move {
        // Held for the whole read and dispatch, and released with it.
        let _permit: OwnedSemaphorePermit = permit;
        let Ok(collected) = limited.collect().await else {
            // The ceiling is the API server's own, so the refusal is the one the API
            // server answers a body past it with, naming that limit.
            return rendered(&ApiRefusal {
                status: 413,
                reason: "RequestEntityTooLarge",
                message: format!("Request entity too large: limit is {}", body_ceiling()),
                resource: None,
            });
        };
        let body = collected.to_bytes();
        // The containers the clock already owes their start: once the kubelet has the
        // images, it creates the containers and runs the programs they declare
        // ([`kubernetes_container_run`]). It is settled HERE rather than inside `serve`
        // because performing a caller's own program is synchronous, CPU-bound work: it
        // goes to the blocking pool, so this worker is released while a program runs and
        // the deadline around this block still has an await point to land on. Every step
        // it settles was due at a stored instant whether or not anybody called.
        //
        // The cluster's own WORKLOADS are materialised first, because the pods they run
        // are among the pods those steps are owed for: an add-on's install applies its
        // workload at the instant the control plane recorded it
        // ([`super::kubernetes_workloads::ManagedWorkload::applied_at`]), so a pod of
        // that workload whose start was already due is pulled and started by this pass
        // and reported as it stands — rather than created by the read that noticed it
        // and left owing a further span to the client that polled until the install
        // settled.
        settle_control_plane(&state, SystemTime::now());
        // The INSTANCES this cluster's node groups run on, where this service holds
        // none for a group that has one: a cluster's nodes are the instances the Auto
        // Scaling group of each of its node groups holds
        // ([`super::register_missing_nodes`]), so they are asked for before an answer
        // that is decided by a node is decided — with no store of this service held,
        // like every other cross-service step of this address. It runs BEFORE the
        // convergence below, because that convergence is what places this cluster's
        // pods ON those nodes: a pass that converged a workload first would answer
        // from the registry as it stood before the instances arrived, and leave the
        // placement to the next request.
        if reports_cluster_nodes(&path) {
            super::register_missing_nodes(&state, &key, &callback).await;
        }
        settle_cluster_workloads(&state, &key, SystemTime::now());
        settle_pod_clock(&state, &key, SystemTime::now()).await;
        // WHAT the bearer token this request presents IS, as the service that owns
        // its credential's secret answers: the request is sent to that service with
        // this cluster's name bound into it
        // ([`authentication::token_verdict`]), which is a cross-service call — so it
        // is made HERE rather than inside `serve`, with no store of this service
        // held, and `serve` decides on the verdict it is handed.
        let token_verdict = match authentication::presented_token(authorization.as_deref()) {
            Some(presented) => {
                authentication::token_verdict(
                    &presented,
                    cluster_id.as_deref(),
                    &key.1,
                    &callback,
                    SystemTime::now(),
                )
                .await
            }
            None => TokenVerdict::Unverified,
        };
        // And WHETHER an ID token of an identity provider this cluster's control plane
        // associated really signed it: the key set that issuer publishes is read over the
        // same in-process seam, which is a cross-service call, so it is made HERE with no
        // store of this service held ([`super::kubernetes_oidc_identity`]).
        let oidc_token_signed =
            oidc_token_signed(&state, &key, authorization.as_deref(), &callback).await;
        let api_request = ApiRequest {
            method: method.as_str(),
            path: &path,
            authorization: authorization.as_deref(),
            cluster_id: cluster_id.as_deref(),
            token_verdict,
            oidc_token_signed,
            user_agent: user_agent.as_deref(),
            query: query.as_deref(),
            accept: accept.as_deref(),
            impersonate_user: impersonate_user.as_deref(),
            impersonate_groups: &impersonate_groups,
            content_type: &content_type,
            body: &body,
            agreed_upgrade: agreed.as_ref(),
        };
        // WHETHER this client asked to be TOLD about the collection's changes rather than
        // answered one document of it ([`super::kubernetes_watch`]): the request is served
        // once either way — which is what decides whether this server answers it at all —
        // and a watch is then answered with the stream of what changes from there.
        let watched = (method == ::http::Method::GET
            && super::kubernetes_watch::asked_for_stream(query.as_deref()))
        .then(|| super::kubernetes_watch::WatchedRequest::of(&api_request));
        let served = serve(&state, auth.as_ref(), &key, &api_request);
        // The audit record goes out once the answer is decided and this service's
        // store is no longer held, which is why it is delivered here rather than
        // inside the routing.
        if let Some(delivery) = served.delivery {
            delivery.deliver().await;
        }
        // The steps this cluster's pods are owed NEXT: the images of a pod this request has
        // just admitted are fetched and its containers started at stored instants, and this
        // client may make no further call to settle them on ([`drive_pod_clock`]).
        drive_pod_clock(&state, &key);
        // And the storage those pods MOUNT: a pod this request has just admitted mounts a
        // claim whose volume has to be attached to the node it was placed on, and a pod it
        // has just given up leaves one to detach. Both are settled for this request rather
        // than left to the next one, because a client that admitted a pod reads the storage
        // behind its claim next ([`settle_owed_storage`]).
        settle_owed_cluster_storage(&state, &key, SystemTime::now());
        // A request the routing prepared a COMMAND for is answered by SWITCHING the
        // connection: the `101` goes out here and the command's descriptors are carried
        // on the connection the server hands back afterwards
        // ([`super::kubernetes_pod_exec::served`]).
        if let (Some(prepared), Some(agreed)) = (served.command, agreed) {
            let terminal = prepared.has_terminal();
            let switched = remote_command::switching_protocols(&agreed).map(ApiBody::document);
            let carried = kubernetes_pod_exec::served(
                state.clone(),
                key.clone(),
                prepared,
                agreed,
                terminal,
                upgraded,
            );
            match ::tokio::runtime::Handle::try_current() {
                Ok(runtime) => {
                    runtime.spawn(carried);
                    return switched;
                }
                // Nothing can carry the command's descriptors on a thread with no
                // runtime to hand the switched connection to, so the connection is not
                // switched at all rather than switched and left silent.
                Err(_) => {
                    return rendered(&ApiRefusal::internal(
                        "the connection could not be switched to carry the command",
                    ));
                }
            }
        }
        // A request that asked for the STREAM rather than for a document is answered with
        // the events of the collection it watches, written as the cluster changes
        // ([`super::kubernetes_watch`]): the document just served said whether the request
        // is one this server answers at all — a refusal is answered as the refusal it is —
        // and the stream carries what changes from there.
        if let Some(watched) =
            watched.filter(|_| served.status == ::http::StatusCode::OK.as_u16())
        {
            return watch_response(super::kubernetes_watch::WatchStream::new(
                state.clone(),
                auth.clone(),
                key.clone(),
                watched,
            ));
        }
        match served.body {
            Some(negotiated) => {
                media_response(served.status, &negotiated.content_type, negotiated.bytes)
            }
            None => json_response(served.status, &served.document),
        }
    })
    .await;
    served.unwrap_or_else(|_| {
        rendered(&ApiRefusal {
            status: 504,
            reason: "Timeout",
            message: "the request did not complete within the server's deadline".to_string(),
            resource: None,
        })
    })
}

/// Whether the value the request presents is an ID token an identity provider the cluster
/// keyed `key` TRUSTS really signed.
///
/// Two steps, in the order every credential of this address is established in: which issuer
/// this cluster trusts for that value, read under this service's store and RELEASED; then
/// the key set that issuer publishes, asked for over this emulator's own in-process seam
/// with no store held — no socket is opened and no name resolved
/// ([`super::kubernetes_oidc_identity::published_key_set`]). `false` for a request
/// presenting no such token, for an issuer no configuration of this cluster carries, for one
/// that publishes no key set this process can read, and for a signature that issuer did not
/// produce.
async fn oidc_token_signed(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    authorization: Option<&str>,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
) -> bool {
    let Some(token) = service_account_tokens::presented_bearer_token(authorization) else {
        return false;
    };
    let issuer = {
        let store = state.lock();
        store
            .clusters
            .get(key)
            .and_then(|cluster| kubernetes_oidc_identity::trusted_issuer(cluster, token))
    };
    let Some(issuer) = issuer else {
        return false;
    };
    let Some(key_set) = kubernetes_oidc_identity::published_key_set(&issuer, callback).await
    else {
        return false;
    };
    kubernetes_oidc_identity::signed_by_the_issuer(token, &key_set)
}

/// The identity an OIDC ID token the request presents names at the cluster keyed `key`,
/// and `None` for a request presenting no token an identity provider this cluster trusts
/// issued ([`super::kubernetes_oidc_identity`]).
///
/// Read under ONE take of this service's store, released with the identity: deciding what
/// that identity may do re-reads it, exactly as the cluster's other authenticators are
/// read. Only a token whose SIGNATURE that issuer's own key set verified reaches it
/// ([`oidc_token_signed`], established before the request was served).
#[must_use]
fn presented_oidc_identity(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    request: &ApiRequest<'_>,
    now: SystemTime,
) -> Option<rbac::SubjectIdentity> {
    if !request.oidc_token_signed {
        return None;
    }
    let token = service_account_tokens::presented_bearer_token(request.authorization)?;
    let store = state.lock();
    let cluster = store.clusters.get(key)?;
    kubernetes_oidc_identity::oidc_identity(cluster, token, now)
}

/// The resource a request addresses the cluster's NODES themselves by, and the one it
/// addresses the pods those nodes take by — the segment each of them is named by in
/// the core API group and in the metrics group alike.
const NODES_RESOURCE: &str = "nodes";
/// See [`NODES_RESOURCE`].
const PODS_RESOURCE: &str = "pods";

/// Whether the answer to a request addressing `path` is decided by the cluster's
/// NODES: the node collection and one node of it, the pods those nodes take, and the
/// WORKLOADS whose replicas those pods are.
///
/// A node is a node group's instance, and everything a node carries is read off it:
/// the scheduler places a pod on a node of the cluster, what a pod reports about
/// where it runs is read off that node, and what a WORKLOAD reports as running,
/// ready and available is counted off the pods the nodes took — a daemon set's
/// desired count IS the node count ([`super::kubernetes_workloads`]), and an
/// autoscaler's reading is taken over the pods of the workload it targets. So a
/// client that polls the workload an add-on installed is asking about the nodes just
/// as much as one that reads the node collection, and is answered against the
/// instances those node groups really hold rather than against a registry only
/// another path would have refreshed.
///
/// It is read off the path alone, before the request is routed, because it decides
/// only whether the instances behind those nodes are asked for
/// ([`super::register_missing_nodes`]): a path this answers `false` for — the
/// configuration, identity, storage and discovery surfaces, which no node decides
/// anything about — is served from what this service already holds, exactly as it
/// was, and costs the request no question to another service. The resources come
/// from the modules that serve them, so a resource renamed there cannot leave this
/// reading behind.
fn reports_cluster_nodes(path: &str) -> bool {
    path.split('/').any(|segment| {
        segment == NODES_RESOURCE
            || segment == PODS_RESOURCE
            || segment == JOBS_RESOURCE
            || segment == HORIZONTAL_POD_AUTOSCALERS_RESOURCE
            || WorkloadResource::from_segment(segment).is_some()
    })
}

/// One request to a cluster's Kubernetes API address, reduced to what deciding it
/// needs: what it addresses, the credential it presents, the agent that sent it, and
/// the media type its body is written in.
///
/// Carried as one value rather than as a parameter each, because every step of the
/// decision reads some of it and an API request is one thing, not six.
#[derive(Debug, Clone, Copy)]
pub struct ApiRequest<'request> {
    pub method: &'request str,
    pub path: &'request str,
    /// The `Authorization` header, which is where the credential travels.
    pub authorization: Option<&'request str>,
    /// The `x-k8s-aws-id` header, which is where a client names the CLUSTER its
    /// bearer token was built for
    /// ([`super::kubernetes_authentication::CLUSTER_ID_HEADER`]).
    pub cluster_id: Option<&'request str>,
    /// WHAT the bearer token this request presents IS, as the service that owns its
    /// credential answered before the request was served
    /// ([`super::kubernetes_authentication::token_verdict`]): a token that service
    /// refused — an unissued credential, or one signed for another cluster — speaks
    /// for nobody here.
    pub token_verdict: TokenVerdict,
    /// Whether the ID token this request presents is one an identity provider this
    /// cluster's control plane ASSOCIATED really signed, established before the request
    /// was served ([`super::kubernetes_oidc_identity`]): the key set that issuer publishes
    /// was read over this emulator's own in-process seam and the token verified against
    /// it. `false` for every request that presents no such token, and for one whose
    /// signature is not that issuer's — a claim set nothing signed authenticates nobody.
    pub oidc_token_signed: bool,
    /// The `User-Agent`, which the audit record names.
    pub user_agent: Option<&'request str>,
    /// The query string, which is where a list states the chunk it asks for.
    pub query: Option<&'request str>,
    /// The `Accept` header: the encodings the client can read, which is what the
    /// published OpenAPI documents are negotiated by
    /// ([`super::kubernetes_openapi::negotiated`]).
    pub accept: Option<&'request str>,
    /// The `Impersonate-User` header: the identity the request asks to be SERVED AS
    /// rather than the one its own credential authenticates
    /// ([`super::kubernetes_impersonation`]).
    pub impersonate_user: Option<&'request str>,
    /// The `Impersonate-Group` headers beside it: the groups that identity is to
    /// carry. A request that names none asks to carry the identity's own.
    pub impersonate_groups: &'request [&'request str],
    /// The media type the client wrote its body in, which is what says how the body is
    /// read.
    pub content_type: &'request str,
    pub body: &'request [u8],
    /// WHAT this client asked the connection to be SWITCHED to, where it asked at all
    /// ([`super::kubernetes_remote_command`]): the one surface served on a switched
    /// connection is the command a client runs inside a pod's container, and a request
    /// to it that asked for no switch is refused.
    pub agreed_upgrade: Option<&'request AgreedUpgrade>,
}

/// How long the POD CLOCK waits between wake-ups at least: a step already due is still
/// waited for, which is what keeps the pump below from ever costing a CPU-bound spin, and it
/// hands the runtime back between wake-ups.
const POD_CLOCK_MIN_WAIT: StdDuration = StdDuration::from_millis(50);

/// How long it waits at most, so a pump holding this cluster's clock notices a step another
/// request has since made due.
const POD_CLOCK_MAX_WAIT: StdDuration = StdDuration::from_secs(1);

/// How many wake-ups ONE pump makes before it stands down, leaving the next request to start
/// another.
///
/// CHOSEN, under the rule every bound of this service's data plane follows: a pump releases
/// its claim as soon as no pod of the cluster is owed a step
/// ([`kubernetes_container_run::next_due_pod_step`]), so this is only the backstop that keeps
/// a pod nothing can settle — one whose step stays owed however often it is taken — from
/// holding a task of this process for ever.
const MAX_POD_CLOCK_WAKE_UPS: usize = 1_200;

/// Start the ONE pod clock of the cluster keyed `key`, unless a pump is already driving it or
/// no pod of that cluster is owed a step.
///
/// A pod's steps are owed at STORED instants — its images are fetched and its containers are
/// started once the node that took it has held it for the span this service owes that move —
/// and a client that has created a pod makes no further Kubernetes API call they could be
/// settled on: it watches the pod's effects elsewhere, in the log group its output is
/// delivered to ([`super::kubernetes_fargate_logging`]). So the steps are taken by a pump
/// that waits for the instant the next of them falls due, exactly as they are taken by a
/// request that finds them already due ([`settle_pod_clock`]): the pump materialises only
/// what a stored due instant has already made due, and changes no answer any call gives.
///
/// Returns at once — the pump runs on a task of its own, whose handle the plane keeps so it is
/// ABORTED when the cluster goes ([`KubernetesApiPlane::drop`]) — and does nothing at all on a
/// thread with no async runtime to spawn one onto. Call it with NO store guard held.
pub fn drive_pod_clock(state: &::engine::ServiceState<ServiceStore>, key: &(String, String)) {
    let Ok(runtime) = ::tokio::runtime::Handle::try_current() else {
        return;
    };
    let pumped = state.clone();
    let pumped_key = key.clone();
    // The claim and the spawn are taken under ONE critical section, so two requests cannot
    // start two pumps for one cluster; spawning waits for nothing, and the task's own first
    // read of this store happens after the guard below is released.
    let mut store = state.lock();
    let Some(plane) = store.kubernetes_api.get_mut(key) else {
        return;
    };
    // A pump whose task has ended holds nothing — including one that ended without releasing
    // anything — so the claim cannot be left behind by a task that is gone.
    let driving = plane
        .pod_clock
        .as_ref()
        .is_some_and(|pump| !pump.is_finished());
    if driving || kubernetes_container_run::next_due_pod_step(&plane.objects).is_none() {
        return;
    }
    plane.pod_clock = Some(runtime.spawn(async move {
        for _ in 0..MAX_POD_CLOCK_WAKE_UPS {
            // Read and RELEASED: the settling below takes the other services' stores.
            let due = {
                let store = pumped.lock();
                store
                    .kubernetes_api
                    .get(&pumped_key)
                    .and_then(|plane| kubernetes_container_run::next_due_pod_step(&plane.objects))
            };
            // Nothing more is owed — or the cluster is gone, and there is no plane left to
            // settle anything against.
            let Some(due) = due else {
                return;
            };
            let wait = due
                .duration_since(SystemTime::now())
                .unwrap_or_default()
                .clamp(POD_CLOCK_MIN_WAIT, POD_CLOCK_MAX_WAIT);
            ::tokio::time::sleep(wait).await;
            settle_pod_clock(&pumped, &pumped_key, SystemTime::now()).await;
        }
    }));
}

/// Take every step the clock already owes the pods of the cluster keyed `key`: the images
/// their kubelet fetches, the addresses the cluster's networking plugin gives them, and the
/// programs their containers run — beside the delivery of what those containers wrote.
///
/// The ONE pass the pump above takes, the same steps a request takes for itself before it is
/// routed, so a step settled with a client looking and one settled with nobody looking cannot
/// come out differently. Called with NO store guard held: each of those steps takes another
/// service's lock, and the run awaits.
async fn settle_pod_clock(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    now: SystemTime,
) {
    let planes = {
        let store = state.lock();
        store.kubernetes_api.get(key).map(|plane| {
            (
                plane.registry.clone(),
                plane.addressing.clone(),
                plane.volumes.clone(),
            )
        })
    };
    let Some((registry, addressing, volumes)) = planes else {
        return;
    };
    kubernetes_image_pull::settle_due_pulls(state, &registry, key, now);
    kubernetes_pod_addressing::settle_due_pod_addresses(state, &addressing, key);
    // The storage the clock already owes this cluster's claims: a pod whose claim is
    // not bound has no volume to mount, so this runs BEFORE its containers are
    // started ([`super::kubernetes_volume_provisioning`]).
    settle_owed_storage(state, &volumes, key, now);
    kubernetes_container_run::settle_due_runs(state, key, now).await;
}

/// Materialise the moves the clock already owes this service's CONTROL PLANE: the
/// statuses its clusters, node groups, Fargate profiles and add-ons move through at the
/// instants stored on their own records
/// ([`ServiceStore::materialize_due_transitions`]).
///
/// Taken on every request to a cluster's Kubernetes API address, because that address
/// REPORTS those records: the nodes of a cluster are the instances its ACTIVE node groups
/// registered ([`super::kubernetes_nodes`]), and the add-ons it runs decide the workloads
/// and the credential delivery its pods are admitted with. Each of those moves was owed at
/// the same instant whether or not anybody called and whichever API they called, so a
/// client that talks only to this address reads the same cluster as one that also polls the
/// control plane — and a pod waiting for the capacity a node group was owed is placed by the
/// next request either way.
///
/// Called with no store guard held, like every other settling step of this module, and
/// idempotent: a move already materialised is left exactly as it stands.
fn settle_control_plane(state: &::engine::ServiceState<ServiceStore>, now: SystemTime) {
    let mut store = state.lock();
    store.materialize_due_transitions(now);
}

/// Materialise everything the CLUSTER keyed `key` is owed at `now` ([`settled`]) for a
/// caller that is not routing a request yet: the workloads its installed add-ons own and
/// the pods each of them runs, converged against the nodes it holds.
///
/// Taken before the steps those pods are owed are settled, so that a pod whose start the
/// clock has already made due is pulled and started by the same pass that materialises
/// it rather than by the next call: an install applies its workload at the instant the
/// control plane recorded it
/// ([`super::kubernetes_workloads::ManagedWorkload::applied_at`]), so a client that
/// polled the control plane until the install settled reads a workload that has already
/// converged.
///
/// Called with no store guard held, and idempotent for the same reason [`settled`] is:
/// what it converges to is decided by the records the control plane already holds. A
/// cluster this address no longer serves is nothing to settle here — the request below
/// is answered with the refusal [`settled`] gives for it.
fn settle_cluster_workloads(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    now: SystemTime,
) {
    let mut store = state.lock();
    drop(settled(&mut store, key, now));
}

/// Settle everything this cluster's persistent storage is owed at `now`, for a caller
/// that holds no handle on the plane: the handle is read off the store and released, and
/// the pass runs with no store of this service held ([`settle_owed_storage`]).
fn settle_owed_cluster_storage(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    now: SystemTime,
) {
    let volumes = {
        let store = state.lock();
        store
            .kubernetes_api
            .get(key)
            .map(|plane| plane.volumes.clone())
    };
    if let Some(volumes) = volumes {
        settle_owed_storage(state, &volumes, key, now);
    }
}

/// Settle everything this cluster's persistent storage is owed at `now`: the binding
/// its controllers owe its claims and volumes, and the storage its CSI driver creates
/// for a claim nothing satisfies.
///
/// Called with NO store of this service held, like the other passes beside it: creating
/// the storage takes the store of the component that owns it, and no store of this
/// service may be held across that. The binding half is this store's own and is taken
/// under its lock, exactly as a request that routes a read of a claim takes it
/// ([`settled`]).
fn settle_owed_storage(
    state: &::engine::ServiceState<ServiceStore>,
    volumes: &super::kubernetes_volume_provisioning::VolumeProvisioningPlane,
    key: &(String, String),
    now: SystemTime,
) {
    {
        let mut store = state.lock();
        if let Some(plane) = store.kubernetes_api.get_mut(key) {
            plane.objects.materialize_persistent_volumes();
        }
    }
    super::kubernetes_volume_provisioning::settle_due_volume_provisioning(
        state, volumes, key, now,
    );
    // The volume a provisioner has just created is bound to the claim it was created
    // for by the same controller that binds every other one, so the binding is taken
    // again: a claim bound here is one whose storage exists.
    let mut store = state.lock();
    if let Some(plane) = store.kubernetes_api.get_mut(key) {
        plane.objects.materialize_persistent_volumes();
    }
}

/// One answered Kubernetes API request: what the client reads, and the record the
/// cluster's audit log owes for it.
#[derive(Debug)]
pub struct Served {
    pub status: u16,
    pub document: ::serde_json::Value,
    /// The same answer written in the encoding the client NEGOTIATED, for the one
    /// surface of this API that is negotiated — the published OpenAPI documents
    /// ([`kubernetes_openapi::negotiated_body`]) — and `None` for every answer
    /// written in the JSON a Kubernetes client reads an object in.
    pub body: Option<NegotiatedBody>,
    /// The audit record to deliver once this service's store is released, and `None`
    /// for a cluster that does not have the `audit` log type enabled.
    pub delivery: Option<AuditDelivery>,
    /// The COMMAND this request is to be answered by switching the connection for, and
    /// `None` for every request answered with a document
    /// ([`super::kubernetes_pod_exec`]).
    pub command: Option<PreparedExec>,
}

/// One answer written in an encoding the client chose: the content type it is
/// written with, and the bytes of it.
#[derive(Debug)]
pub struct NegotiatedBody {
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// Serve one Kubernetes API request against the cluster keyed `key`.
///
/// The ONE place a Kubernetes request is served, so the published address and any
/// later in-process caller answer identically. It is the API server's own sequence:
/// the credential names an IAM principal, the cluster's own mapping for that
/// principal — its access entry, else its `aws-auth` ConfigMap — is the Kubernetes
/// identity the request is served as ([`authentication::authenticate`]), the RBAC
/// objects and access policies decide whether that identity may do what the request
/// addresses ([`rbac::admits`]), the request is routed only then, and the whole thing
/// is recorded in the cluster's audit log.
///
/// Nothing but the cluster's own state decides an answer; the only write is the
/// object a create makes.
pub fn serve(
    state: &::engine::ServiceState<ServiceStore>,
    auth: Option<&AuthPlane>,
    key: &(String, String),
    request: &ApiRequest<'_>,
) -> Served {
    let received_at = SystemTime::now();
    let attributes = rbac::request_attributes(request.method, request.path);
    // The COMMAND a request to a pod's `exec` subresource prepared, which is answered by
    // switching the connection rather than with a document
    // ([`super::kubernetes_pod_exec`]).
    let mut command: Option<PreparedExec> = None;
    // The BODY a request the routing carried to a workload inside the cluster is answered
    // with, which is that workload's own rather than a document of this API server
    // ([`super::kubernetes_proxy`]).
    let mut carried: Option<NegotiatedBody> = None;
    // The CONTROL PLANE's own clock-owed moves, taken before anything of this cluster is
    // read ([`settle_control_plane`]).
    settle_control_plane(state, received_at);
    // The pulls the clock already owes this cluster's pods: the kubelet of the node
    // that took a pod fetches the images its containers run, which the registry each
    // reference names decides ([`kubernetes_image_pull`]). It runs here, before the
    // request is routed, because the verdict is taken with no store of this service
    // held — and every pull it settles was due at a stored instant whether or not
    // anybody called.
    let registry = {
        let store = state.lock();
        store.kubernetes_api.get(key).map(|plane| {
            (
                plane.registry.clone(),
                plane.addressing.clone(),
                plane.volumes.clone(),
            )
        })
    };
    if let Some((registry, addressing, volumes)) = registry {
        kubernetes_image_pull::settle_due_pulls(state, &registry, key, received_at);
        // The addresses the cluster's networking plugin owes the pods it has
        // placed, and the ones it has to give back: taken on the node's own
        // elastic network interface, with no store of this service held, for the
        // same reason the pulls above are
        // ([`kubernetes_pod_addressing::settle_due_pod_addresses`]).
        kubernetes_pod_addressing::settle_due_pod_addresses(state, &addressing, key);
        // The storage the clock already owes this cluster's claims, created in the
        // component that owns it for the same reason and with the same lock order
        // ([`settle_owed_storage`]).
        settle_owed_storage(state, &volumes, key, received_at);
    }
    // The plane's own handles, read and RELEASED: resolving the credential asks the
    // other services' stores, which is never done with this one's lock held.
    let plane_handles = {
        let store = state.lock();
        store
            .kubernetes_api
            .get(key)
            .map(|plane| (plane.principals.clone(), plane.audit.clone()))
    };
    let Some((principals, audit)) = plane_handles else {
        // The cluster has been deleted while a client was dialling it: there is no
        // API server behind this address any more, and no audit log to record in.
        let refusal = ApiRefusal::not_found("clusters", &key.1);
        return Served {
            status: refusal.status,
            document: refusal.to_status_json(),
            body: None,
            delivery: None,
            command: None,
        };
    };
    // WHO the request speaks for: the credential its bearer token was built from,
    // resolved against the registries the other services of this emulator wrote.
    //
    // A token the service that owns its credential REFUSED speaks for nobody here:
    // the signature on the presigned request it carries is not the one that
    // credential's secret produces over the request as this cluster sends it, which
    // is both how a credential this emulator never issued is refused and how a token
    // built for ANOTHER cluster is — the plugin signs the cluster's name into that
    // request, and a client that names the cluster beside the token sends it under
    // the same name. The verdict was taken before this request was served
    // ([`authentication::token_verdict`]), because asking for it reaches the token
    // service and no store of this service may be held for that.
    let caller = authentication::presented_token(request.authorization).and_then(|presented| {
        // Matched EXHAUSTIVELY, so what each verdict admits is stated rather than left to
        // a fall-through: a verdict this server does not yet know is a compile error here
        // rather than a silent admission.
        match request.token_verdict {
            // The token service accepted the presigned request the token carries, signed
            // for this cluster: the credential is one this emulator issued.
            TokenVerdict::Verified => {}
            // It refused it, or the token's own text names another cluster.
            TokenVerdict::Refused => return None,
            // NOTHING could be established about the token: this emulator verifies no
            // signature at all (`--auth off` hands out no credential to verify against),
            // and such an emulator accepts a request whatever signed it on every one of
            // its surfaces — this address must not be its single exception. A token
            // service that ANSWERED is one of the two verdicts above.
            TokenVerdict::Unverified => {}
        }
        principals.caller(&presented.access_key_id, received_at)
    });

    let authenticated = match caller {
        Some(caller) => {
            let store = state.lock();
            authentication::authenticate(&store, key, &caller)
        }
        // A bearer token that is not the AWS form presents the cluster's OWN
        // credential: a service account token this cluster's API server issued, whose
        // identity is the service account it was issued for
        // ([`super::kubernetes_service_account_tokens`]). The account has to be one
        // this cluster still HOLDS — a token issued for an account that has since
        // been deleted names an identity the cluster no longer has. Failing that, it
        // may be an ID token of an identity provider the cluster's control plane
        // ASSOCIATED ([`super::kubernetes_oidc_identity`]), which is the other
        // credential a Kubernetes API server authenticates. A request that presents
        // none of them — no token at all, a credential this server cannot read, one
        // naming a session that has run out — speaks for nobody.
        None => service_account_tokens::presented_bearer_token(request.authorization)
            .and_then(|token| {
                service_account_tokens::issued_service_account(
                    auth,
                    &key.1,
                    token,
                    received_at,
                )
            })
            .filter(|(namespace, account)| {
                let store = state.lock();
                plane(&store, key)
                    .is_ok_and(|plane| plane.objects.holds_service_account(namespace, account))
            })
            .map(|(namespace, account)| {
                service_account_tokens::service_account_identity(&namespace, &account)
            })
            .or_else(|| presented_oidc_identity(state, key, request, received_at))
            .ok_or_else(ApiRefusal::unauthorized),
    };
    let (identity, admitted, answer) = match authenticated {
        Err(refusal) => (None, false, Err(refusal)),
        Ok(identity) => {
            // The identity the request asks to be SERVED AS, which the requester has
            // to be permitted to act as ([`super::kubernetes_impersonation`]): the
            // request is decided and answered as that identity, and a requester whose
            // rules do not admit acting as it is refused before anything is read.
            let acting = match impersonation::requested(
                request.impersonate_user,
                request.impersonate_groups,
            ) {
                None => Ok(identity.clone()),
                Some(requested) => {
                    let store = state.lock();
                    plane(&store, key).and_then(|plane| {
                        impersonation::impersonated(&plane.objects, &identity, &requested)
                    })
                }
            };
            let acting = match acting {
                Ok(acting) => acting,
                // The refusal names the REQUESTER, because it is the requester that
                // may not act as the identity it asked for — and so does the record.
                Err(refusal) => return answered(
                    state,
                    key,
                    request,
                    audit,
                    attributes,
                    Some(identity),
                    false,
                    Err(refusal),
                    received_at,
                    None,
                    None,
                ),
            };
            // The decision, or the `Status` a cluster this store no longer holds is
            // answered with — the same refusal the handles read above answers, so a
            // cluster deleted at either instant is answered alike rather than as a
            // request the authorizer refused.
            //
            // What the decision COSTS is bounded by the store it walks rather than by
            // the request: at most
            // [`rbac::MAX_RBAC_OBJECTS_PER_SCOPE`] bindings of a scope, each with at
            // most [`rbac::MAX_SUBJECTS_PER_BINDING`] subjects, resolving to a role of
            // at most [`rbac::MAX_RULES_PER_ROLE`] rules whose lists hold at most
            // [`rbac::MAX_ENTRIES_PER_RULE`] entries each — every one of them refused
            // at the create (`rbac::stored_objects`) rather than trimmed here. A
            // subject is matched against the identity's groups through the SET those
            // groups are held in (`rbac::SubjectIdentity::groups`), so however many
            // groups the access entry was created with they are walked once when the
            // identity is built and never multiply the product above. The walk matches
            // strings and indexes nothing, which is also why this short read may hold
            // the store: it cannot grow with what a caller sends.
            let decided = {
                let store = state.lock();
                plane(&store, key).map(|plane| rbac::admits(&plane.objects, &acting, &attributes))
            };
            match decided {
                Ok(true) => {
                    let answer =
                        route(state, auth, key, request, &acting, &mut command, &mut carried);
                    (Some(acting), true, answer)
                }
                Ok(false) => {
                    let refusal = attributes.forbidden(&acting.username);
                    (Some(acting), false, Err(refusal))
                }
                Err(refusal) => (Some(acting), false, Err(refusal)),
            }
        }
    };
    answered(
        state,
        key,
        request,
        audit,
        attributes,
        identity,
        admitted,
        answer,
        received_at,
        command,
        carried,
    )
}

/// One decided request, written as the answer the client reads and the record the
/// cluster's audit log owes for it.
///
/// The tail of [`serve`], shared by the decisions that end it: the answer is the
/// `Status` of a refusal or the document the routing produced, the record names the
/// identity the request was served as and whether it was admitted, and the body is
/// written in the encoding the client negotiated where this API negotiates one.
#[allow(clippy::too_many_arguments)]
fn answered(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    request: &ApiRequest<'_>,
    audit: Option<ClusterAuditLog>,
    attributes: rbac::RequestAttributes,
    identity: Option<rbac::SubjectIdentity>,
    admitted: bool,
    answer: Result<(u16, ::serde_json::Value), ApiRefusal>,
    received_at: SystemTime,
    command: Option<PreparedExec>,
    carried: Option<NegotiatedBody>,
) -> Served {
    let (status, mut document) = match answer {
        Ok((status, document)) => (status, document),
        Err(refusal) => (refusal.status, refusal.to_status_json()),
    };
    // WHERE IN THE STORE'S HISTORY a COLLECTION answer stands, carried on every one of
    // them in the one place every answer of this API is written
    // ([`super::kubernetes_lists::carry_collection_revision`]): a client that lists a
    // collection resumes its WATCH of that collection from exactly that member, so a
    // collection answered without it leaves such a client no revision to watch from.
    if status == ::http::StatusCode::OK.as_u16() {
        let revision = {
            let store = state.lock();
            plane(&store, key)
                .ok()
                .map(|plane| plane.objects.versions.current())
        };
        if let Some(revision) = revision {
            super::kubernetes_lists::carry_collection_revision(&mut document, revision);
        }
    }
    // The body a request this routing CARRIED to a workload is answered with is that
    // workload's own ([`super::kubernetes_proxy`]), and only for the answer it really
    // carried: a request refused anywhere after it carries none.
    let carried = carried.filter(|_| status < 400);
    let answered_at = SystemTime::now();
    // A create names its object in the manifest rather than in the path, and a
    // `generateName` is named by the server; the object the answer carries is the one
    // the request really acted on, so that is the name the record names.
    let answered_object_name = document
        .get("metadata")
        .and_then(|metadata| metadata.get("name"))
        .and_then(::serde_json::Value::as_str)
        .map(str::to_string);
    let delivery = audit.and_then(|log| {
        let store = state.lock();
        log.delivery(
            &store,
            key,
            &AuditedRequest {
                identity,
                attributes,
                answered_object_name,
                status,
                admitted,
                user_agent: request.user_agent.map(str::to_string),
                received_at,
                answered_at,
            },
        )
    });
    // The one surface of this API whose encoding the client chooses: a published
    // OpenAPI document the request asked for in another encoding is written in that
    // encoding rather than in JSON. Beside it, the one answer of this API that is not
    // an object at all — the lines a container of a pod wrote, which the `log`
    // subresource answers as text ([`kubernetes_pod_logs::text_body`]).
    let body = carried
        .or_else(|| {
            kubernetes_openapi::negotiated_body(request.path, request.accept, status, &document)
                .or_else(|| kubernetes_pod_logs::text_body(request.path, status, &document))
                .map(|(content_type, bytes)| NegotiatedBody {
                    content_type: content_type.to_string(),
                    bytes,
                })
        });
    // WHAT THE CLIENT ASKED TO BE HANDED: a read that asked for the `Table`
    // representation is answered the table this server PRINTS for the kind it read
    // ([`super::kubernetes_tables`]) rather than the object itself, which is where a
    // client reading a collection for a person to look at takes every column it prints
    // from.
    //
    // It is the LAST thing done to the answer, so everything decided from the object is
    // still decided from the object: the record the audit log owes names the object the
    // request acted on, and an answer written in an encoding the client negotiated is that
    // answer. A read that asked for no table, a request that is not a read, and the stream
    // a watch is answered with are all answered with the object exactly as before — a
    // watch's events carry the objects themselves.
    if body.is_none()
        && status == ::http::StatusCode::OK.as_u16()
        && request.method == ::http::Method::GET.as_str()
        && !super::kubernetes_watch::asked_for_stream(request.query)
        && super::kubernetes_tables::asked_for_table(request.accept)
    {
        if let Some(table) =
            super::kubernetes_tables::table_of(&document, request.query, answered_at)
        {
            document = table;
        }
    }
    Served {
        status,
        document,
        body,
        delivery,
        // A command is carried only for the answer that really is the switch the
        // routing prepared it for: a request refused anywhere after it carries none.
        command: command.filter(|_| status == ::http::StatusCode::SWITCHING_PROTOCOLS.as_u16()),
    }
}

/// Route one request the authorizer admitted to the objects that answer it: the HTTP
/// status and the document, or the `Status` the API server refuses it with.
///
/// A collection a client asks for WITHOUT naming a namespace is the collection of every
/// namespace: a namespaced resource is served at the group's own path as well as under
/// each namespace, and the wider answer is the narrower one run over every namespace the
/// cluster holds ([`super::kubernetes_collection_scope`]). Which resources that covers
/// is not a list kept here: a collection is namespaced exactly when this routing answers
/// it under a namespace, so the wide path is served by serving the narrow one and a
/// resource no namespace answers for stays the not-found it was.
fn route(
    state: &::engine::ServiceState<ServiceStore>,
    auth: Option<&AuthPlane>,
    key: &(String, String),
    request: &ApiRequest<'_>,
    identity: &rbac::SubjectIdentity,
    command: &mut Option<PreparedExec>,
    carried: &mut Option<NegotiatedBody>,
) -> Result<(u16, ::serde_json::Value), ApiRefusal> {
    let answered = route_addressed(state, auth, key, request, identity, command, carried);
    // Only a GET of a path this routing serves nothing at can be the cluster-wide
    // reading of a collection: every other answer is this request's own.
    match answered {
        Err(refusal)
            if refusal.status == 404 && request.method == ::http::Method::GET.as_str() =>
        {
            route_every_namespace(state, auth, key, request, identity, command, carried, refusal)
        }
        answered => answered,
    }
}

/// Serve the collection `request` asks for ACROSS every namespace of the cluster: the
/// per-namespace collection is read once per namespace and the answers are merged into
/// the one list the client reads ([`super::kubernetes_collection_scope::merged_list`]).
///
/// One request, so one authorization decision: the reads below are this request being
/// answered, not requests of their own, and the client was admitted to the path it sent.
/// What they cost is BOUNDED by the namespaces a cluster may hold
/// ([`super::kubernetes_objects::MAX_NAMESPACES_PER_CLUSTER`]) and the answer by the bytes
/// one list may carry, so neither grows with what a caller sends.
/// `refused` is what the addressed path answered, which is what a collection no namespace
/// serves is still answered with.
#[allow(clippy::too_many_arguments)]
fn route_every_namespace(
    state: &::engine::ServiceState<ServiceStore>,
    auth: Option<&AuthPlane>,
    key: &(String, String),
    request: &ApiRequest<'_>,
    identity: &rbac::SubjectIdentity,
    command: &mut Option<PreparedExec>,
    carried: &mut Option<NegotiatedBody>,
    refused: ApiRefusal,
) -> Result<(u16, ::serde_json::Value), ApiRefusal> {
    if collection_scope::namespaced_path(request.path, "probe").is_none() {
        return Err(refused);
    }
    let namespaces: Vec<String> = {
        let store = state.lock();
        match plane(&store, key) {
            Ok(plane) => plane.objects.namespaces.keys().cloned().collect(),
            Err(_) => return Err(refused),
        }
    };
    let chunking = ListRequest::from_query(request.query)?;
    let query = collection_scope::without_chunking(request.query);
    let mut answers: Vec<::serde_json::Value> = Vec::new();
    for namespace in &namespaces {
        let Some(path) = collection_scope::namespaced_path(request.path, namespace) else {
            return Err(refused);
        };
        let addressed = ApiRequest {
            path: &path,
            query: query.as_deref(),
            ..*request
        };
        // A namespace whose collection is refused carries none of this answer; a
        // REQUEST that cannot be read at all — an unparsable selector — is refused as
        // the narrow path refuses it, because the client sent one request.
        match route_addressed(state, auth, key, &addressed, identity, command, carried) {
            Ok((200, document)) => answers.push(document),
            Ok(_) => {}
            Err(refusal) if refusal.status == 400 => return Err(refusal),
            Err(_) => {}
        }
    }
    collection_scope::merged_list(&answers, &chunking)
        .map(|document| (200, document))
        .ok_or(refused)
}

/// Route one request to the resource its path ADDRESSES: the HTTP status and the
/// document, or the `Status` the API server refuses it with.
///
/// `identity` is who the request is served as, which one resource answers WITH:
/// a `SelfSubjectReview` is the user information the API server has about the
/// client that asked ([`super::kubernetes_self_subject_review`]).
fn route_addressed(
    state: &::engine::ServiceState<ServiceStore>,
    auth: Option<&AuthPlane>,
    key: &(String, String),
    request: &ApiRequest<'_>,
    identity: &rbac::SubjectIdentity,
    command: &mut Option<PreparedExec>,
    carried: &mut Option<NegotiatedBody>,
) -> Result<(u16, ::serde_json::Value), ApiRefusal> {
    let ApiRequest {
        method,
        path,
        query,
        content_type,
        body,
        ..
    } = *request;
    let segments: Vec<&str> = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    let now = SystemTime::now();

    // The discovery documents a Kubernetes client reads before anything else.
    match segments.as_slice() {
        // Whether the API server is HEALTHY, which is the first thing a client that has
        // just been handed an endpoint asks: "the /healthz endpoint ... /livez ...
        // /readyz", each answering the text `ok` while the server answers at all. The
        // answer is the server's own liveness rather than a verdict about the cluster:
        // this address answering is what it reports.
        [endpoint] if HEALTH_ENDPOINTS.contains(endpoint) => {
            if method != ::http::Method::GET.as_str() {
                return Err(ApiRefusal::method_not_allowed(method, path));
            }
            // The cluster still has to be one this store holds: a deleted cluster's
            // address answers nothing, as every other path on it does.
            let store = state.lock();
            plane(&store, key)?;
            // The answer is TEXT, as the endpoint answers it, rather than an object:
            // the bytes travel beside the document the same way a workload's own answer
            // does ([`super::kubernetes_proxy`]).
            *carried = Some(NegotiatedBody {
                content_type: HEALTH_MEDIA_TYPE.to_string(),
                bytes: HEALTHY_BODY.as_bytes().to_vec(),
            });
            return Ok((200, ::serde_json::Value::String(HEALTHY_BODY.to_string())));
        }
        ["version"] => {
            return Ok((200, version_document(state, key)));
        }
        ["api"] => {
            // The aggregated surface, for a client that asked for it: the core group with
            // every resource of it, in ONE answer
            // ([`super::kubernetes_aggregated_discovery`]).
            if let Some(version) = aggregated_discovery::asked(request.accept) {
                let document =
                    aggregated_discovery::document(version, &[core_api_resource_list()]);
                *carried = Some(NegotiatedBody {
                    content_type: aggregated_discovery::media_type(version),
                    bytes: document.to_string().into_bytes(),
                });
                return Ok((200, document));
            }
            return Ok((
                200,
                ::serde_json::json!({
                    "kind": "APIVersions",
                    "versions": [super::kubernetes_objects::CORE_API_VERSION],
                }),
            ));
        }
        ["apis"] => {
            // The groups beside the core API this server serves. The METRICS group is
            // DISCOVERABLE on every cluster — a client resolves a group once and caches
            // what it resolved, so a group that appeared only after an add-on was
            // installed would be one such a client never finds — while the FIGURES under
            // it are served only by a cluster that runs the add-on which takes them
            // ([`super::kubernetes_metrics`]).
            //
            // A client that asked for the AGGREGATED document reads the same groups with
            // every resource of every one of their versions in this one answer, rather
            // than reading a document per group version after it
            // ([`super::kubernetes_aggregated_discovery`]).
            if let Some(version) = aggregated_discovery::asked(request.accept) {
                let document = aggregated_discovery::document(
                    version,
                    &[
                        workloads::api_resource_list_document(),
                        jobs::api_resource_list_document(),
                        autoscaling::api_resource_list_document(),
                        endpoint_slices::api_resource_list_document(),
                        events::api_resource_list_document(),
                        storage_classes::api_resource_list_document(),
                        custom_resource_definitions::api_resource_list_document(),
                        rbac::api_resource_list_document(),
                        self_review::api_resource_list_document(),
                        access_review::api_resource_list_document(),
                        metrics::api_resource_list_document(),
                        api_services::api_resource_list_document(),
                    ],
                );
                *carried = Some(NegotiatedBody {
                    content_type: aggregated_discovery::media_type(version),
                    bytes: document.to_string().into_bytes(),
                });
                return Ok((200, document));
            }
            return Ok((
                200,
                ::serde_json::json!({
                    "kind": "APIGroupList",
                    "apiVersion": super::kubernetes_objects::CORE_API_VERSION,
                    "groups": [
                        workloads::api_group_entry(),
                        jobs::api_group_entry(),
                        autoscaling::api_group_entry(),
                        endpoint_slices::api_group_entry(),
                        events::api_group_entry(),
                        storage_classes::api_group_entry(),
                        custom_resource_definitions::api_group_entry(),
                        rbac::api_group_entry(),
                        self_review::api_group_entry(),
                        access_review::api_group_entry(),
                        metrics::api_group_entry(),
                        api_services::api_group_entry(),
                    ],
                }),
            ));
        }
        // The OpenAPI documents a client validates a manifest against before it
        // sends one ([`super::kubernetes_openapi`]). A client that cannot read them
        // sends nothing, whatever this server serves.
        [segment, version] if *segment == kubernetes_openapi::OPENAPI_V3_SEGMENT => {
            if method != ::http::Method::GET.as_str() {
                return Err(ApiRefusal::method_not_allowed(method, path));
            }
            // A path under the OpenAPI segment that addresses no published document
            // is not found, whatever the client can read.
            let Some(published) = kubernetes_openapi::published_at(path) else {
                return Err(ApiRefusal::no_such_path(path));
            };
            unacceptable(published, request.accept)?;
            let kubernetes_version = cluster_kubernetes_version(state, key);
            return match *version {
                kubernetes_openapi::OPENAPI_V3_VERSION => {
                    Ok((200, kubernetes_openapi::v3_index(&kubernetes_version)))
                }
                kubernetes_openapi::OPENAPI_V2_VERSION => {
                    Ok((200, kubernetes_openapi::v2_document(&kubernetes_version)))
                }
                // A version `published_at` publishes a document for and this
                // routing has none for is not found rather than answered with
                // another version's document.
                _ => Err(ApiRefusal::no_such_path(path)),
            };
        }
        [segment, version, document @ ..]
            if *segment == kubernetes_openapi::OPENAPI_V3_SEGMENT
                && *version == kubernetes_openapi::OPENAPI_V3_VERSION =>
        {
            if method != ::http::Method::GET.as_str() {
                return Err(ApiRefusal::method_not_allowed(method, path));
            }
            unacceptable(kubernetes_openapi::V3_MEDIA_TYPES, request.accept)?;
            let kubernetes_version = cluster_kubernetes_version(state, key);
            return kubernetes_openapi::v3_document(&kubernetes_version, &document.join("/"))
                .map(|document| (200, document))
                .ok_or_else(|| ApiRefusal::no_such_path(path));
        }
        // The discovery documents of the groups beside the core API this server
        // serves: a client reads them before it addresses a group at all.
        ["apis", group] if *group == workloads::APPS_API_GROUP => {
            return Ok((200, workloads::api_group_document()));
        }
        ["apis", group, version]
            if *group == workloads::APPS_API_GROUP
                && *version == workloads::APPS_GROUP_VERSION =>
        {
            return Ok((200, workloads::api_resource_list_document()));
        }
        ["apis", group, version, rest @ ..]
            if *group == workloads::APPS_API_GROUP
                && *version == workloads::APPS_GROUP_VERSION =>
        {
            return route_apps(state, key, request, rest, now);
        }
        // The JOBS a client — or a service of this account that submits work to the
        // cluster — runs to completion in a namespace ([`super::kubernetes_jobs`]).
        ["apis", group] if *group == jobs::BATCH_API_GROUP => {
            return Ok((200, jobs::api_group_document()));
        }
        ["apis", group, version]
            if *group == jobs::BATCH_API_GROUP && *version == jobs::BATCH_GROUP_VERSION =>
        {
            return Ok((200, jobs::api_resource_list_document()));
        }
        ["apis", group, version, rest @ ..]
            if *group == jobs::BATCH_API_GROUP && *version == jobs::BATCH_GROUP_VERSION =>
        {
            return route_batch(state, key, request, rest, now);
        }
        // The autoscalers a client hands a workload's replica count to
        // ([`super::kubernetes_autoscaling`]).
        ["apis", group] if *group == autoscaling::AUTOSCALING_API_GROUP => {
            return Ok((200, autoscaling::api_group_document()));
        }
        ["apis", group, version]
            if *group == autoscaling::AUTOSCALING_API_GROUP
                && *version == autoscaling::AUTOSCALING_GROUP_VERSION =>
        {
            return Ok((200, autoscaling::api_resource_list_document()));
        }
        ["apis", group, version, rest @ ..]
            if *group == autoscaling::AUTOSCALING_API_GROUP
                && *version == autoscaling::AUTOSCALING_GROUP_VERSION =>
        {
            return route_autoscaling(state, key, request, rest, now);
        }
        // The METRICS of the cluster's pods and nodes, which the metrics server add-on
        // takes ([`super::kubernetes_metrics`]): the group's own documents are
        // discoverable on every cluster, and the FIGURES are served only by a cluster
        // that runs the add-on — one that does not answers nothing there, which is what a
        // client reads as the metrics API being unavailable.
        ["apis", group] if *group == metrics::METRICS_API_GROUP => {
            return Ok((200, metrics::api_group_document()));
        }
        ["apis", group, version]
            if *group == metrics::METRICS_API_GROUP
                && *version == metrics::METRICS_GROUP_VERSION =>
        {
            return Ok((200, metrics::api_resource_list_document()));
        }
        ["apis", group, version, rest @ ..]
            if *group == metrics::METRICS_API_GROUP
                && *version == metrics::METRICS_GROUP_VERSION =>
        {
            // A figure is the add-on's own reading: a cluster that does not run it holds
            // none, so there is nothing there to read.
            if !serves_metrics(state, key, now) {
                return Err(ApiRefusal::no_such_path(path));
            }
            return route_metrics(state, key, request, rest, now);
        }
        // The API SERVICES this server registers: one per group version it serves and
        // the aggregated one of an add-on's API ([`super::kubernetes_api_services`]),
        // which is what a client reads to find out whether that API works at all.
        ["apis", group] if *group == api_services::API_REGISTRATION_GROUP => {
            return Ok((200, api_services::api_group_document()));
        }
        ["apis", group, version]
            if *group == api_services::API_REGISTRATION_GROUP
                && *version == api_services::API_REGISTRATION_GROUP_VERSION =>
        {
            return Ok((200, api_services::api_resource_list_document()));
        }
        ["apis", group, version, resource]
            if *group == api_services::API_REGISTRATION_GROUP
                && *version == api_services::API_REGISTRATION_GROUP_VERSION
                && *resource == api_services::API_SERVICES_RESOURCE =>
        {
            if method != ::http::Method::GET.as_str() {
                return Err(ApiRefusal::method_not_allowed(method, path));
            }
            return Ok((
                200,
                api_services::registration_list_json(
                    serves_metrics(state, key, now),
                    &ListRequest::from_query(query)?,
                    now,
                ),
            ));
        }
        ["apis", group, version, resource, name]
            if *group == api_services::API_REGISTRATION_GROUP
                && *version == api_services::API_REGISTRATION_GROUP_VERSION
                && *resource == api_services::API_SERVICES_RESOURCE =>
        {
            if method != ::http::Method::GET.as_str() {
                return Err(ApiRefusal::method_not_allowed(method, path));
            }
            return api_services::registration_json(
                serves_metrics(state, key, now),
                name,
                now,
            )
            .map(|document| (200, document));
        }
        // The ENDPOINT SLICES of the cluster's Services, which is the resource a
        // current client reads a Service's backends through
        // ([`super::kubernetes_endpoint_slices`]).
        ["apis", group] if *group == endpoint_slices::DISCOVERY_API_GROUP => {
            return Ok((200, endpoint_slices::api_group_document()));
        }
        ["apis", group, version]
            if *group == endpoint_slices::DISCOVERY_API_GROUP
                && *version == endpoint_slices::DISCOVERY_GROUP_VERSION =>
        {
            return Ok((200, endpoint_slices::api_resource_list_document()));
        }
        ["apis", group, version, rest @ ..]
            if *group == endpoint_slices::DISCOVERY_API_GROUP
                && *version == endpoint_slices::DISCOVERY_GROUP_VERSION =>
        {
            return route_discovery(state, key, request, rest, now);
        }
        // The EVENTS of the cluster in the group they have had their own resource in
        // since they were moved out of the core group, which is the one a current client
        // reads them through ([`super::kubernetes_events`]).
        ["apis", group] if *group == events::EVENTS_API_GROUP => {
            return Ok((200, events::api_group_document()));
        }
        ["apis", group, version]
            if *group == events::EVENTS_API_GROUP
                && *version == events::EVENTS_API_VERSION =>
        {
            return Ok((200, events::api_resource_list_document()));
        }
        ["apis", group, version, rest @ ..]
            if *group == events::EVENTS_API_GROUP
                && *version == events::EVENTS_API_VERSION =>
        {
            return route_events(state, key, request, rest, now);
        }
        // The STORAGE CLASSES a claim on persistent storage names, which is the entry
        // point of every dynamic-provisioning flow
        // ([`super::kubernetes_storage_classes`]).
        ["apis", group] if *group == storage_classes::STORAGE_API_GROUP => {
            return Ok((200, storage_classes::api_group_document()));
        }
        ["apis", group, version]
            if *group == storage_classes::STORAGE_API_GROUP
                && *version == storage_classes::STORAGE_GROUP_VERSION =>
        {
            return Ok((200, storage_classes::api_resource_list_document()));
        }
        ["apis", group, version, rest @ ..]
            if *group == storage_classes::STORAGE_API_GROUP
                && *version == storage_classes::STORAGE_GROUP_VERSION =>
        {
            return route_storage(state, key, request, rest, now);
        }
        // The CUSTOM RESOURCE DEFINITIONS the cluster holds: the resource types its API
        // server serves beyond the built-in ones, among them the ones the controllers of
        // a managed capability register
        // ([`super::kubernetes_custom_resource_definitions`]). The group is part of every
        // Kubernetes API server rather than of anything installed in it, so it is served
        // on every cluster — a cluster holding no definition answers the collection with
        // an empty list.
        ["apis", group] if *group == custom_resource_definitions::APIEXTENSIONS_API_GROUP => {
            return Ok((200, custom_resource_definitions::api_group_document()));
        }
        ["apis", group, version]
            if *group == custom_resource_definitions::APIEXTENSIONS_API_GROUP
                && *version == custom_resource_definitions::APIEXTENSIONS_GROUP_VERSION =>
        {
            return Ok((200, custom_resource_definitions::api_resource_list_document()));
        }
        ["apis", group, version, rest @ ..]
            if *group == custom_resource_definitions::APIEXTENSIONS_API_GROUP
                && *version == custom_resource_definitions::APIEXTENSIONS_GROUP_VERSION =>
        {
            return route_apiextensions(state, key, request, rest, now);
        }
        ["apis", group] if *group == rbac::RBAC_API_GROUP => {
            return Ok((200, rbac::api_group_document()));
        }
        ["apis", group, version]
            if *group == rbac::RBAC_API_GROUP && *version == rbac::RBAC_GROUP_VERSION =>
        {
            return Ok((200, rbac::api_resource_list_document()));
        }
        ["apis", group, version, rest @ ..]
            if *group == rbac::RBAC_API_GROUP && *version == rbac::RBAC_GROUP_VERSION =>
        {
            return route_rbac(state, key, request, rest, now);
        }
        ["apis", group] if *group == self_review::AUTHENTICATION_API_GROUP => {
            return Ok((200, self_review::api_group_document()));
        }
        ["apis", group, version]
            if *group == self_review::AUTHENTICATION_API_GROUP
                && *version == self_review::AUTHENTICATION_GROUP_VERSION =>
        {
            return Ok((200, self_review::api_resource_list_document()));
        }
        // A client asks the API server which identity it is being served as by
        // CREATING a self subject review, and the answer is that identity.
        ["apis", group, version, resource]
            if *group == self_review::AUTHENTICATION_API_GROUP
                && *version == self_review::AUTHENTICATION_GROUP_VERSION
                && *resource == self_review::SELF_SUBJECT_REVIEWS_RESOURCE =>
        {
            if method != ::http::Method::POST.as_str() {
                return Err(ApiRefusal::method_not_allowed(method, path));
            }
            // The body is read as a manifest like every other create's, so a body
            // this server cannot read is refused the way one is anywhere else;
            // nothing in it decides the answer.
            read_manifest(content_type, body)?;
            let store = state.lock();
            plane(&store, key)?;
            return Ok((201, self_review::self_subject_review(identity)));
        }
        ["apis", group] if *group == access_review::AUTHORIZATION_API_GROUP => {
            return Ok((200, access_review::api_group_document()));
        }
        ["apis", group, version]
            if *group == access_review::AUTHORIZATION_API_GROUP
                && *version == access_review::AUTHORIZATION_GROUP_VERSION =>
        {
            return Ok((200, access_review::api_resource_list_document()));
        }
        // A client asks the API server whether it MAY do something by creating a
        // self subject access review, and the answer is the decision the same
        // authorizer takes on the request it describes.
        ["apis", group, version, resource]
            if *group == access_review::AUTHORIZATION_API_GROUP
                && *version == access_review::AUTHORIZATION_GROUP_VERSION
                && *resource == access_review::SELF_SUBJECT_ACCESS_REVIEWS_RESOURCE =>
        {
            if method != ::http::Method::POST.as_str() {
                return Err(ApiRefusal::method_not_allowed(method, path));
            }
            let review = read_manifest(content_type, body)?;
            let reviewed = access_review::reviewed_attributes(&review)
                .ok_or_else(|| ApiRefusal::invalid(access_review::NO_ATTRIBUTES_MESSAGE))?;
            let store = state.lock();
            let objects = &plane(&store, key)?.objects;
            return Ok((
                201,
                access_review::self_subject_access_review(
                    objects, identity, &review, &reviewed,
                ),
            ));
        }
        // And it asks WHAT it may do in a namespace by creating a self subject
        // rules review, whose answer is the rules the same two sources of
        // permissions put in force for it there.
        ["apis", group, version, resource]
            if *group == access_review::AUTHORIZATION_API_GROUP
                && *version == access_review::AUTHORIZATION_GROUP_VERSION
                && *resource == access_review::SELF_SUBJECT_RULES_REVIEWS_RESOURCE =>
        {
            if method != ::http::Method::POST.as_str() {
                return Err(ApiRefusal::method_not_allowed(method, path));
            }
            let review = read_manifest(content_type, body)?;
            let namespace = access_review::reviewed_namespace(&review)
                .ok_or_else(|| ApiRefusal::bad_request(access_review::NO_NAMESPACE_MESSAGE))?
                .to_string();
            let store = state.lock();
            // Whether the authorizer Amazon EKS serves this cluster's access
            // entries by is in its chain, which is what decides whether the
            // listing can be the whole of what the identity may do.
            let access_entry_authorizer = store
                .clusters
                .get(key)
                .is_some_and(super::ClusterRecord::serves_access_entries);
            let objects = &plane(&store, key)?.objects;
            return Ok((
                201,
                access_review::self_subject_rules_review(
                    objects,
                    identity,
                    &review,
                    &namespace,
                    access_entry_authorizer,
                ),
            ));
        }
        _ => {}
    }

    let Some(rest) = segments.strip_prefix(&CORE_API_PREFIX[..]) else {
        return Err(ApiRefusal::no_such_path(path));
    };

    // The resource list of the core group, which is what a client reads to learn
    // which resources this API server serves and how each one is addressed. A
    // client that cannot read it addresses nothing, whatever the server holds.
    if rest.is_empty() {
        if method != ::http::Method::GET.as_str() {
            return Err(ApiRefusal::method_not_allowed(method, path));
        }
        return Ok((200, core_api_resource_list()));
    }

    // The cluster's NODES. They are not objects a client creates: they are the
    // instances this cluster's node groups launched, so they are READ from the
    // node groups the control plane holds ([`super::kubernetes_nodes`]).
    match (method, rest) {
        (method, ["nodes"]) if method == ::http::Method::GET.as_str() => {
            let store = state.lock();
            // A cluster this store no longer holds answers nothing, as every
            // other path on this address does.
            plane(&store, key)?;
            // The collection is chunked and label-selected like every other one
            // this server lists ([`super::kubernetes_lists`]), which is how a
            // client asks for the nodes of ONE node group.
            let nodes = store.cluster_nodes(&key.0, &key.1);
            let names: Vec<String> = nodes
                .iter()
                .filter_map(|node| {
                    node.get("metadata")
                        .and_then(|metadata| metadata.get("name"))
                        .and_then(::serde_json::Value::as_str)
                        .map(str::to_string)
                })
                .collect();
            let listing = selected(
                ListRequest::from_query(query)?,
                super::kubernetes_nodes::NODE_FIELD_SELECTORS,
            )?;
            return Ok((
                200,
                super::kubernetes_lists::listed("NodeList", &names, &listing, |name| {
                    nodes
                        .iter()
                        .find(|node| {
                            node.get("metadata")
                                .and_then(|metadata| metadata.get("name"))
                                .and_then(::serde_json::Value::as_str)
                                == Some(name)
                        })
                        .cloned()
                }),
            ));
        }
        (method, ["nodes", name]) if method == ::http::Method::GET.as_str() => {
            let store = state.lock();
            plane(&store, key)?;
            return match store.cluster_node(&key.0, &key.1, name) {
                Some(node) => Ok((200, node)),
                None => Err(ApiRefusal::not_found("nodes", name)),
            };
        }
        (method, ["nodes", ..]) => {
            return Err(ApiRefusal::method_not_allowed(method, path));
        }
        _ => {}
    }

    // The token subresource is the one request that reaches beyond this service's
    // own objects: the token is minted by the EKS Auth plane, which is what
    // answers for it afterwards.
    if let ["namespaces", namespace, "serviceaccounts", account, "token"] = rest {
        if method != ::http::Method::POST.as_str() {
            return Err(ApiRefusal::method_not_allowed(method, path));
        }
        let document = read_manifest(content_type, body)?;
        // The plan and the registry a redeemer reads are both taken while the store
        // is locked, and the lock is RELEASED before the token is minted: minting
        // takes the EKS Auth plane's lock, and this service's store is never held
        // across it.
        let (plan, redeemers) = {
            let store = state.lock();
            let cluster = plane(&store, key)?;
            let redeemers = cluster.web_identity.clone();
            (
                cluster
                    .objects
                    .plan_token(namespace, account, &document, now)?,
                redeemers,
            )
        };
        let token = super::pod_identity_plane::issue_service_account_token(
            auth,
            &key.1,
            &plan,
            redeemers.as_ref(),
        )
        .ok_or_else(|| ApiRefusal::internal("the service account token could not be issued"))?;
        return Ok((201, plan.to_response(&token)));
    }

    // The `exec` subresource of a pod: a command a client runs INSIDE one of its
    // containers, which is answered by SWITCHING the connection rather than with a
    // document ([`super::kubernetes_pod_exec`]). It is routed here, before the store is
    // locked, for the reason the token subresource above is: preparing the command takes
    // this store under its own lock and the command itself is performed holding none.
    if let ["namespaces", namespace, "pods", pod_name, subresource] = rest {
        if *subresource == kubernetes_pod_exec::EXEC_SUBRESOURCE {
            return kubernetes_pod_exec::routed(
                state,
                key,
                request,
                namespace,
                pod_name,
                command,
            );
        }
    }

    let mut store = state.lock();

    // Everywhere this cluster can run a pod: the pod the request creates is placed
    // on it, and so is any pod that was admitted while the cluster had nowhere to
    // run it. It is read from the control plane's own records before the objects
    // are borrowed to write them.
    let capacity = settled(&mut store, key, now)?;
    // The block this cluster allocates its Service addresses out of, read from the
    // record the create wrote ([`super::kubernetes_services`]) — so an address a
    // Service reports is one inside the CIDR `DescribeCluster` publishes.
    let network = store.service_network(&key.0, &key.1);
    // The register this cluster's pods publish the servers their containers started in,
    // which is what answers a request this server CARRIES to a workload
    // ([`super::kubernetes_proxy`]). Read before the objects are borrowed, and read
    // through its own lock when a request is answered.
    let serving = plane(&store, key)?.serving.clone();

    let objects = &mut plane_mut(&mut store, key)?.objects;
    // The chunk a list asks for, read once: every collection below answers one
    // chunk of itself ([`super::kubernetes_lists`]).
    let list_request = ListRequest::from_query(query);
    match (method, rest) {
        (method, ["namespaces"]) if method == ::http::Method::POST.as_str() => {
            let document = read_manifest(content_type, body)?;
            Ok((201, objects.create_namespace(&document, now)?))
        }
        (method, ["namespaces"]) if method == ::http::Method::GET.as_str() => {
            Ok((
                200,
                objects.namespace_list_json(&selected(list_request?, NAMESPACE_FIELD_SELECTORS)?),
            ))
        }
        (method, ["namespaces", namespace]) if method == ::http::Method::GET.as_str() => {
            Ok((200, objects.namespace_json(namespace)?))
        }
        // A delete of a namespace is a delete of everything inside it, which is
        // work rather than an instant: the namespace is answered in the phase a
        // namespace being torn down is in, and it and its objects are given up once
        // that work is due ([`super::kubernetes_objects::NamespaceObject`]).
        (method, ["namespaces", namespace]) if method == ::http::Method::DELETE.as_str() => {
            Ok((200, objects.delete_namespace(namespace, now)?))
        }
        (method, ["namespaces", namespace, "pods"]) if method == ::http::Method::POST.as_str() => {
            let document = read_manifest(content_type, body)?;
            Ok((201, objects.create_pod(namespace, &document, now, &capacity)?))
        }
        (method, ["namespaces", namespace, "pods"]) if method == ::http::Method::GET.as_str() => {
            Ok((
                200,
                objects.pod_list_json(
                    namespace,
                    &selected(list_request?, POD_FIELD_SELECTORS)?,
                )?,
            ))
        }
        (method, ["namespaces", namespace, "pods", name])
            if method == ::http::Method::GET.as_str() =>
        {
            Ok((200, objects.pod_json(namespace, name)?))
        }
        (method, ["namespaces", namespace, "pods", name])
            if method == ::http::Method::DELETE.as_str() =>
        {
            Ok((200, objects.delete_pod(namespace, name, now)?))
        }
        // The LOG of one container of a pod: the lines the node's log file holds for
        // it ([`super::kubernetes_pod_logs`]). GET is the verb this subresource
        // routes, and the answer is the text a client reads rather than an object.
        (method, ["namespaces", namespace, "pods", name, subresource])
            if *subresource == kubernetes_pod_logs::LOG_SUBRESOURCE
                && method == ::http::Method::GET.as_str() =>
        {
            let asked_for = LogRequest::from_query(query)?;
            Ok((
                200,
                ::serde_json::Value::String(objects.pod_log(namespace, name, &asked_for)?),
            ))
        }
        // The STATUS subresource of an object this server holds: `GET <object>/status`
        // answers that object, which is what a client that reads one object's status
        // reads. The status of every object of this server is COMPUTED from the cluster's
        // own state — the pods a workload runs, the decision an autoscaler's controller
        // took — so a WRITE of one is refused rather than taken: there is nothing of a
        // computed status for a client's write to store.
        (method, ["namespaces", namespace, "pods", name, subresource])
            if *subresource == STATUS_SUBRESOURCE && method == ::http::Method::GET.as_str() =>
        {
            Ok((200, objects.pod_json(namespace, name)?))
        }
        (method, ["namespaces", namespace, "services", name, subresource])
            if *subresource == STATUS_SUBRESOURCE && method == ::http::Method::GET.as_str() =>
        {
            Ok((200, objects.service_json(namespace, name, &network)?))
        }
        (method, ["namespaces", namespace, "resourcequotas", name, subresource])
            if *subresource == STATUS_SUBRESOURCE && method == ::http::Method::GET.as_str() =>
        {
            Ok((200, objects.resource_quota_json(namespace, name)?))
        }
        (method, ["namespaces", namespace, resource, name, subresource])
            if *resource == PERSISTENT_VOLUME_CLAIMS_RESOURCE
                && *subresource == STATUS_SUBRESOURCE
                && method == ::http::Method::GET.as_str() =>
        {
            Ok((200, objects.persistent_volume_claim_json(namespace, name)?))
        }
        (method, [resource, name, subresource])
            if *resource == PERSISTENT_VOLUMES_RESOURCE
                && *subresource == STATUS_SUBRESOURCE
                && method == ::http::Method::GET.as_str() =>
        {
            Ok((200, objects.persistent_volume_json(name)?))
        }
        (method, ["namespaces", namespace, subresource])
            if *subresource == STATUS_SUBRESOURCE && method == ::http::Method::GET.as_str() =>
        {
            Ok((200, objects.namespace_json(namespace)?))
        }
        // The PROXY subresource of a Service and of a Pod: a request a client makes
        // THROUGH this API server to a workload inside the cluster
        // ([`super::kubernetes_proxy`]). The answer is the workload's own — its status,
        // its media type and its bytes — so the body travels beside the document rather
        // than as one.
        (method, ["namespaces", namespace, kind, target, subresource, asked @ ..])
            if *subresource == proxy::PROXY_SUBRESOURCE
                && (*kind == "services" || *kind == "pods") =>
        {
            let proxied = match *kind {
                "services" => proxy::Proxied::Service,
                _ => proxy::Proxied::Pod,
            };
            let target = proxy::ProxyTarget::read(target)?;
            let answered = proxy::proxied(
                objects,
                serving.as_ref(),
                proxied,
                namespace,
                &target,
                method,
                &asked.join("/"),
            )?;
            *carried = Some(NegotiatedBody {
                content_type: answered
                    .content_type
                    .unwrap_or_else(|| JSON_MEDIA_TYPE.to_string()),
                bytes: answered.body,
            });
            // The document is the one a client that reads this answer as an object would
            // read; the bytes above are what it is written with.
            Ok((answered.status, ::serde_json::Value::Null))
        }
        (method, ["namespaces", namespace, "configmaps"])
            if method == ::http::Method::POST.as_str() =>
        {
            let document = read_manifest(content_type, body)?;
            Ok((201, objects.create_config_map(namespace, &document, now)?))
        }
        (method, ["namespaces", namespace, "configmaps"])
            if method == ::http::Method::GET.as_str() =>
        {
            Ok((
                200,
                objects.config_map_list_json(
                    namespace,
                    &selected(list_request?, &NAMESPACED_FIELD_SELECTORS)?,
                )?,
            ))
        }
        (method, ["namespaces", namespace, "configmaps", name])
            if method == ::http::Method::GET.as_str() =>
        {
            Ok((200, objects.config_map_json(namespace, name)?))
        }
        (method, ["namespaces", namespace, "configmaps", name])
            if method == ::http::Method::PUT.as_str() =>
        {
            let document = read_manifest(content_type, body)?;
            Ok((
                200,
                objects.replace_config_map(namespace, name, &document)?,
            ))
        }
        (method, ["namespaces", namespace, "configmaps", name])
            if method == ::http::Method::PATCH.as_str() =>
        {
            let patch = read_write_document(method, content_type, body)?;
            let stored = objects.config_map_json(namespace, name)?;
            Ok((
                200,
                objects.replace_config_map(
                    namespace,
                    name,
                    &patched(&stored, &patch, content_type),
                )?,
            ))
        }
        (method, ["namespaces", namespace, "configmaps", name])
            if method == ::http::Method::DELETE.as_str() =>
        {
            Ok((200, objects.delete_config_map(namespace, name)?))
        }
        // The SECRETS of a namespace: the sensitive half of the same configuration
        // surface, served with the same verbs ([`super::kubernetes_secrets`]). What a
        // caller may do to one is RBAC's decision, and it is the distinction the
        // Kubernetes `view` and `admin` roles differ on.
        (method, ["namespaces", namespace, resource])
            if *resource == SECRETS_RESOURCE && method == ::http::Method::POST.as_str() =>
        {
            let document = read_manifest(content_type, body)?;
            Ok((201, objects.create_secret(namespace, &document, now)?))
        }
        (method, ["namespaces", namespace, resource])
            if *resource == SECRETS_RESOURCE && method == ::http::Method::GET.as_str() =>
        {
            Ok((
                200,
                objects.secret_list_json(
                    namespace,
                    &selected(list_request?, &NAMESPACED_FIELD_SELECTORS)?,
                )?,
            ))
        }
        (method, ["namespaces", namespace, resource, name])
            if *resource == SECRETS_RESOURCE && method == ::http::Method::GET.as_str() =>
        {
            Ok((200, objects.secret_json(namespace, name)?))
        }
        (method, ["namespaces", namespace, resource, name])
            if *resource == SECRETS_RESOURCE && method == ::http::Method::PUT.as_str() =>
        {
            let document = read_manifest(content_type, body)?;
            Ok((200, objects.replace_secret(namespace, name, &document)?))
        }
        (method, ["namespaces", namespace, resource, name])
            if *resource == SECRETS_RESOURCE && method == ::http::Method::PATCH.as_str() =>
        {
            let patch = read_write_document(method, content_type, body)?;
            let stored = objects.secret_json(namespace, name)?;
            Ok((
                200,
                objects.replace_secret(namespace, name, &patched(&stored, &patch, content_type))?,
            ))
        }
        (method, ["namespaces", namespace, resource, name])
            if *resource == SECRETS_RESOURCE && method == ::http::Method::DELETE.as_str() =>
        {
            Ok((200, objects.delete_secret(namespace, name)?))
        }
        // The SERVICES of a namespace: the objects that name a workload inside the
        // cluster, each on an address allocated out of the cluster's own service
        // CIDR ([`super::kubernetes_services`]).
        (method, ["namespaces", namespace, "services"])
            if method == ::http::Method::POST.as_str() =>
        {
            let document = read_manifest(content_type, body)?;
            Ok((
                201,
                objects.create_service(namespace, &document, now, &network)?,
            ))
        }
        (method, ["namespaces", namespace, "services"])
            if method == ::http::Method::GET.as_str() =>
        {
            Ok((
                200,
                objects.service_list_json(
                    namespace,
                    &selected(list_request?, SERVICE_FIELD_SELECTORS)?,
                    &network,
                )?,
            ))
        }
        (method, ["namespaces", namespace, "services", name])
            if method == ::http::Method::GET.as_str() =>
        {
            Ok((200, objects.service_json(namespace, name, &network)?))
        }
        (method, ["namespaces", namespace, "services", name])
            if method == ::http::Method::DELETE.as_str() =>
        {
            Ok((200, objects.delete_service(namespace, name)?))
        }
        // The ENDPOINTS behind those Services: the addresses of the pods each
        // Service's selector names ([`super::kubernetes_endpoints`]). They are the
        // cluster's endpoints controller's objects rather than a client's, so the
        // collection is READ.
        (method, ["namespaces", namespace, resource])
            if *resource == ENDPOINTS_RESOURCE && method == ::http::Method::GET.as_str() =>
        {
            Ok((
                200,
                objects.endpoints_list_json(
                    namespace,
                    &selected(list_request?, &NAMESPACED_FIELD_SELECTORS)?,
                )?,
            ))
        }
        (method, ["namespaces", namespace, resource, name])
            if *resource == ENDPOINTS_RESOURCE && method == ::http::Method::GET.as_str() =>
        {
            Ok((200, objects.endpoints_json(namespace, name)?))
        }
        (method, ["namespaces", namespace, "serviceaccounts"])
            if method == ::http::Method::POST.as_str() =>
        {
            let document = read_manifest(content_type, body)?;
            Ok((
                201,
                objects.create_service_account(namespace, &document, now)?,
            ))
        }
        (method, ["namespaces", namespace, "serviceaccounts"])
            if method == ::http::Method::GET.as_str() =>
        {
            Ok((
                200,
                objects.service_account_list_json(
                    namespace,
                    &selected(list_request?, SERVICE_ACCOUNT_FIELD_SELECTORS)?,
                )?,
            ))
        }
        (method, ["namespaces", namespace, "serviceaccounts", name])
            if method == ::http::Method::GET.as_str() =>
        {
            Ok((200, objects.service_account_json(namespace, name)?))
        }
        (method, ["namespaces", namespace, "serviceaccounts", name])
            if method == ::http::Method::DELETE.as_str() =>
        {
            Ok((200, objects.delete_service_account(namespace, name)?))
        }
        // The EVENTS of a namespace: what the cluster's own components recorded
        // about its objects ([`super::kubernetes_events`]). They are not objects a
        // client creates — the cluster records them — so the collection is read.
        (method, ["namespaces", namespace, "events"]) if method == ::http::Method::GET.as_str() => {
            Ok((
                200,
                objects.event_list_json(
                    namespace,
                    &selected(list_request?, EVENT_FIELD_SELECTORS)?,
                )?,
            ))
        }
        (method, ["namespaces", namespace, "events", name])
            if method == ::http::Method::GET.as_str() =>
        {
            Ok((200, objects.event_json(namespace, name)?))
        }
        // The QUOTAS of a namespace: the limits it is held to, which a client
        // creates, reads and removes like any other object of the namespace
        // ([`super::kubernetes_resource_quotas`]).
        (method, ["namespaces", namespace, "resourcequotas"])
            if method == ::http::Method::POST.as_str() =>
        {
            let document = read_manifest(content_type, body)?;
            Ok((
                201,
                objects.create_resource_quota(namespace, &document, now)?,
            ))
        }
        (method, ["namespaces", namespace, "resourcequotas"])
            if method == ::http::Method::GET.as_str() =>
        {
            Ok((
                200,
                objects.resource_quota_list_json(
                    namespace,
                    &selected(list_request?, &NAMESPACED_FIELD_SELECTORS)?,
                )?,
            ))
        }
        (method, ["namespaces", namespace, "resourcequotas", name])
            if method == ::http::Method::GET.as_str() =>
        {
            Ok((200, objects.resource_quota_json(namespace, name)?))
        }
        (method, ["namespaces", namespace, "resourcequotas", name])
            if method == ::http::Method::PUT.as_str() =>
        {
            let document = read_manifest(content_type, body)?;
            Ok((
                200,
                objects.replace_resource_quota(namespace, name, &document)?,
            ))
        }
        (method, ["namespaces", namespace, "resourcequotas", name])
            if method == ::http::Method::PATCH.as_str() =>
        {
            let patch = read_write_document(method, content_type, body)?;
            let stored = objects.resource_quota_json(namespace, name)?;
            Ok((
                200,
                objects.replace_resource_quota(
                    namespace,
                    name,
                    &patched(&stored, &patch, content_type),
                )?,
            ))
        }
        (method, ["namespaces", namespace, "resourcequotas", name])
            if method == ::http::Method::DELETE.as_str() =>
        {
            Ok((200, objects.delete_resource_quota(namespace, name)?))
        }
        (method, ["namespaces", namespace, resource])
            if *resource == PERSISTENT_VOLUME_CLAIMS_RESOURCE
                && method == ::http::Method::POST.as_str() =>
        {
            let document = read_manifest(content_type, body)?;
            Ok((
                201,
                objects.create_persistent_volume_claim(namespace, &document, now)?,
            ))
        }
        (method, ["namespaces", namespace, resource])
            if *resource == PERSISTENT_VOLUME_CLAIMS_RESOURCE
                && method == ::http::Method::GET.as_str() =>
        {
            Ok((
                200,
                objects.persistent_volume_claim_list_json(
                    namespace,
                    &selected(list_request?, &NAMESPACED_FIELD_SELECTORS)?,
                )?,
            ))
        }
        (method, ["namespaces", namespace, resource, name])
            if *resource == PERSISTENT_VOLUME_CLAIMS_RESOURCE
                && method == ::http::Method::GET.as_str() =>
        {
            Ok((200, objects.persistent_volume_claim_json(namespace, name)?))
        }
        (method, ["namespaces", namespace, resource, name])
            if *resource == PERSISTENT_VOLUME_CLAIMS_RESOURCE
                && method == ::http::Method::DELETE.as_str() =>
        {
            Ok((
                200,
                objects.delete_persistent_volume_claim(namespace, name)?,
            ))
        }
        // The PERSISTENT VOLUMES behind those claims, which belong to no namespace:
        // the ones the cluster's provisioner created and the ones an administrator
        // created itself ([`super::kubernetes_persistent_volumes`]).
        (method, [resource])
            if *resource == PERSISTENT_VOLUMES_RESOURCE
                && method == ::http::Method::POST.as_str() =>
        {
            let document = read_manifest(content_type, body)?;
            Ok((201, objects.create_persistent_volume(&document, now)?))
        }
        (method, [resource])
            if *resource == PERSISTENT_VOLUMES_RESOURCE
                && method == ::http::Method::GET.as_str() =>
        {
            Ok((
                200,
                objects.persistent_volume_list_json(&selected(
                    list_request?,
                    PERSISTENT_VOLUME_FIELD_SELECTORS,
                )?),
            ))
        }
        (method, [resource, name])
            if *resource == PERSISTENT_VOLUMES_RESOURCE
                && method == ::http::Method::GET.as_str() =>
        {
            Ok((200, objects.persistent_volume_json(name)?))
        }
        (method, [resource, name])
            if *resource == PERSISTENT_VOLUMES_RESOURCE
                && method == ::http::Method::DELETE.as_str() =>
        {
            Ok((200, objects.delete_persistent_volume(name)?))
        }
        (method, [resource, ..]) if *resource == PERSISTENT_VOLUMES_RESOURCE => {
            Err(ApiRefusal::method_not_allowed(method, path))
        }
        // A path this API server does serve, asked for with a method that
        // addresses nothing, is told apart from a path it does not serve at all:
        // everything under a namespace is a resource it serves.
        (method, ["namespaces", ..]) => Err(ApiRefusal::method_not_allowed(method, path)),
        _ => Err(ApiRefusal::no_such_path(path)),
    }
}

/// Settle everything this cluster is owed before any of its objects is reported,
/// and hand back everywhere a pod of it can run.
///
/// Two kinds of work are owed here, and both were owed at this instant whether or
/// not anybody called: the clock-owed moves of the cluster's own objects (a pending
/// pod placed on capacity that has appeared, a pod whose containers were owed their
/// start), and the workloads its installed add-ons own
/// ([`super::kubernetes_workloads::managed_workloads`]) — one per add-on the
/// control plane reports as installed, converged against the nodes the cluster
/// holds. So two callers read the same cluster, and a read changes nothing a later
/// caller would not have seen.
fn settled(
    store: &mut ServiceStore,
    key: &(String, String),
    now: SystemTime,
) -> Result<super::kubernetes_fargate::ClusterCapacity, ApiRefusal> {
    let capacity = store.cluster_capacity(&key.0, &key.1);
    let managed = workloads::managed_workloads(store, &key.0, &key.1, now);
    // What this cluster's mutating admission writes onto a pod it admits, read from
    // the control plane's own records — the associations it holds and whether the
    // add-on that delivers their credentials is applied
    // ([`super::kubernetes_pod_identity`]) — before the objects are borrowed to
    // create any pod.
    let admission =
        super::kubernetes_pod_identity::PodIdentityAdmission::of(store, &key.0, &key.1, &managed);
    // Whether this cluster serves the METRICS API its autoscaler controller reads a
    // resource metric from, which is an add-on's API rather than the API server's
    // ([`super::kubernetes_metrics`]): read from the same control-plane records, before
    // the objects are borrowed.
    let metrics_api = super::kubernetes_metrics::cluster_serves_metrics(store, key, now);
    // The CUSTOM RESOURCE DEFINITIONS the controllers of this cluster's managed
    // capabilities have registered, read from the same control-plane records before the
    // objects are borrowed: a capability's software registers them as it starts
    // ([`super::kubernetes_custom_resource_definitions::installed_ack_crds`]).
    let installed_definitions =
        custom_resource_definitions::installed_ack_crds(store, &key.0, &key.1, now);
    let network = store.service_network(&key.0, &key.1);
    let objects = &mut plane_mut(store, key)?.objects;
    objects.pod_identity = admission;
    objects.materialize_due_transitions(now, &capacity);
    objects.materialize_managed_workloads(&managed, now);
    // The resource types those controllers register, applied the way the workloads above
    // are: a definition the cluster already holds stays as it stands, and one whose
    // service has since been turned off stays installed.
    objects.materialize_installed_definitions(&installed_definitions);
    // The autoscalers DECIDE before the workloads are converged, because what each
    // of them decides is a workload's replica count and the convergence is what
    // creates the pods that count needs ([`super::kubernetes_autoscaling`]) — and
    // they decide on the metrics API this cluster serves, which is the add-on's and
    // not the API server's ([`super::kubernetes_metrics`]), read from the control
    // plane's own records above.
    objects.reconcile_autoscalers(now, metrics_api);
    objects.reconcile_workloads(now, &capacity);
    // What the cluster's binding controllers owe its CLAIMS on persistent storage:
    // the claim a free volume satisfies is bound to it, and a claim whose class
    // provisions one is given the instant that provisioning falls due
    // ([`super::kubernetes_persistent_volumes`]). It runs after the pods above have
    // been placed, because the pod that asks for a claim is what a class binding on
    // its first consumer waits for.
    objects.materialize_persistent_volumes();
    // The Service the cluster's own API server is reached by inside the cluster,
    // which every Kubernetes cluster holds from the instant it was created
    // ([`super::kubernetes_services`]).
    objects.materialize_api_server_service(&network, now);
    // The Service the cluster's pods resolve names through, which a cluster running the
    // add-on that serves cluster DNS holds from the instant that add-on was installed
    // ([`super::kubernetes_cluster_dns`]).
    objects.materialize_cluster_dns_service(&network, &managed, now);
    // The ENDPOINTS behind every Service that selects pods, published after the pods
    // above have been placed and converged: the controller owed them from the instant
    // each Service was created, and owes one a new revision whenever the addresses
    // behind it change ([`super::kubernetes_endpoints`]).
    objects.materialize_service_endpoints();
    // The ENDPOINT SLICES of those same Services, computed from the same backends:
    // the EndpointSlice controller owed them from the instant each Service was
    // created, exactly as the endpoints controller owed its objects
    // ([`super::kubernetes_endpoint_slices`]).
    objects.materialize_service_endpoint_slices();
    // The capacity is re-read: placing the cluster's pods may have provisioned
    // Fargate capacity for them, which is capacity the cluster now holds.
    Ok(store.cluster_capacity(&key.0, &key.1))
}

/// Route one request to `apps/v1`: the workload resources the group serves, each of
/// them in a namespace.
///
/// `rest` is the path under the group version, so a workload is addressed as
/// `["namespaces", ns, resource]` or `["namespaces", ns, resource, name]`. A
/// workload resource addressed outside a namespace is a path the group does not
/// serve, because both its resources are namespaced.
fn route_apps(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    request: &ApiRequest<'_>,
    rest: &[&str],
    now: SystemTime,
) -> Result<(u16, ::serde_json::Value), ApiRefusal> {
    let (method, path, body) = (request.method, request.path, request.body);
    let (namespace, addressed) = match rest {
        ["namespaces", namespace, addressed @ ..] if !addressed.is_empty() => {
            (*namespace, addressed)
        }
        _ => return Err(ApiRefusal::no_such_path(path)),
    };
    let (Some(resource), name) = (
        addressed
            .first()
            .and_then(|segment| WorkloadResource::from_segment(segment)),
        addressed.get(1).copied(),
    ) else {
        return Err(ApiRefusal::no_such_path(path));
    };
    // The SUBRESOURCES this group serves: a workload's scale, addressed under the
    // workload it is the scale of ([`workloads::SCALE_SUBRESOURCE`]), and its STATUS,
    // which a client reads the workload's own convergence off. A resource that has no
    // scale at all has no such path, and neither has any other third segment.
    let subresource = match addressed.get(2).copied() {
        None => None,
        Some(segment)
            if (segment == workloads::SCALE_SUBRESOURCE && resource.has_scale()
                || segment == STATUS_SUBRESOURCE)
                && addressed.len() == 3 =>
        {
            Some(segment)
        }
        Some(_) => return Err(ApiRefusal::no_such_path(path)),
    };
    let mut store = state.lock();
    let capacity = settled(&mut store, key, now)?;
    let list_request = ListRequest::from_query(request.query);
    let objects = &mut plane_mut(&mut store, key)?.objects;
    if let (Some(subresource), Some(name)) = (subresource, name) {
        // The STATUS a client reads the workload's convergence off: the workload itself,
        // whose status this server COMPUTES from the pods it runs, so a write of one is
        // refused rather than taken.
        if subresource == STATUS_SUBRESOURCE {
            return match method {
                method if method == ::http::Method::GET.as_str() => Ok((
                    200,
                    objects.workload_json(resource, namespace, name, &capacity)?,
                )),
                method => Err(ApiRefusal::method_not_allowed(method, path)),
            };
        }
        // A scale is READ and WRITTEN, and the write a client makes is the replica
        // count: `kubectl scale` sends it as a merge patch, and the scale client's
        // own update sends the whole `Scale` object.
        return match method {
            method if method == ::http::Method::GET.as_str() => Ok((
                200,
                objects.workload_scale_json(resource, namespace, name, &capacity)?,
            )),
            method
                if method == ::http::Method::PUT.as_str()
                    || method == ::http::Method::PATCH.as_str() =>
            {
                let manifest = read_write_document(method, request.content_type, body)?;
                Ok((
                    200,
                    objects.scale_workload_to(
                        resource, namespace, name, &manifest, now, &capacity,
                    )?,
                ))
            }
            method => Err(ApiRefusal::method_not_allowed(method, path)),
        };
    }
    match (method, name) {
        (method, None) if method == ::http::Method::POST.as_str() => {
            let manifest = read_manifest(request.content_type, body)?;
            Ok((
                201,
                objects.create_workload(resource, namespace, &manifest, now, &capacity)?,
            ))
        }
        (method, None) if method == ::http::Method::GET.as_str() => Ok((
            200,
            objects.workload_list_json(
                resource,
                namespace,
                &selected(list_request?, &NAMESPACED_FIELD_SELECTORS)?,
                &capacity,
            )?,
        )),
        (method, Some(name)) if method == ::http::Method::GET.as_str() => Ok((
            200,
            objects.workload_json(resource, namespace, name, &capacity)?,
        )),
        (method, Some(name)) if method == ::http::Method::PUT.as_str() => {
            let manifest = read_manifest(request.content_type, body)?;
            Ok((
                200,
                objects.replace_workload(resource, namespace, name, &manifest, now, &capacity)?,
            ))
        }
        (method, Some(name)) if method == ::http::Method::PATCH.as_str() => {
            let patch = read_write_document(method, request.content_type, body)?;
            let stored = objects.workload_json(resource, namespace, name, &capacity)?;
            Ok((
                200,
                objects.replace_workload(
                    resource,
                    namespace,
                    name,
                    &patched(&stored, &patch, request.content_type),
                    now,
                    &capacity,
                )?,
            ))
        }
        (method, Some(name)) if method == ::http::Method::DELETE.as_str() => Ok((
            200,
            objects.delete_workload(resource, namespace, name, &capacity)?,
        )),
        (method, _) => Err(ApiRefusal::method_not_allowed(method, path)),
    }
}

/// Route one request to `batch/v1`: the Jobs the group serves, each of them in a
/// namespace.
///
/// `rest` is the path under the group version, so a Job is addressed as
/// `["namespaces", ns, "jobs"]` or `["namespaces", ns, "jobs", name]`. A Job addressed
/// outside a namespace is a path the group does not serve, because its one resource is
/// namespaced.
fn route_batch(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    request: &ApiRequest<'_>,
    rest: &[&str],
    now: SystemTime,
) -> Result<(u16, ::serde_json::Value), ApiRefusal> {
    let (method, path, body) = (request.method, request.path, request.body);
    let (namespace, name) = match rest {
        ["namespaces", namespace, resource] if *resource == JOBS_RESOURCE => (*namespace, None),
        ["namespaces", namespace, resource, name] if *resource == JOBS_RESOURCE => {
            (*namespace, Some(*name))
        }
        _ => return Err(ApiRefusal::no_such_path(path)),
    };
    let mut store = state.lock();
    let capacity = settled(&mut store, key, now)?;
    let list_request = ListRequest::from_query(request.query);
    let objects = &mut plane_mut(&mut store, key)?.objects;
    match (method, name) {
        (method, None) if method == ::http::Method::POST.as_str() => {
            let manifest = read_manifest(request.content_type, body)?;
            Ok((201, objects.create_job(namespace, &manifest, now, &capacity)?))
        }
        (method, None) if method == ::http::Method::GET.as_str() => Ok((
            200,
            objects.job_list_json(
                namespace,
                &selected(list_request?, &NAMESPACED_FIELD_SELECTORS)?,
            )?,
        )),
        (method, Some(name)) if method == ::http::Method::GET.as_str() => {
            Ok((200, objects.job_json(namespace, name)?))
        }
        (method, Some(name)) if method == ::http::Method::DELETE.as_str() => {
            Ok((200, objects.delete_job(namespace, name)?))
        }
        (method, _) => Err(ApiRefusal::method_not_allowed(method, path)),
    }
}

/// Whether the cluster keyed `key` serves the METRICS API at `now`: whether it runs the
/// add-on that serves it ([`metrics::cluster_serves_metrics`]).
///
/// Read under its own short lock and released, like every other read this routing takes
/// before it borrows the cluster's objects.
fn serves_metrics(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    now: SystemTime,
) -> bool {
    let store = state.lock();
    metrics::cluster_serves_metrics(&store, key, now)
}

/// Route one request to `metrics.k8s.io/v1beta1`: the usage of the cluster's pods and of
/// its nodes, which the metrics server add-on serves ([`super::kubernetes_metrics`]).
///
/// `rest` is the path under the group version: the pods of one namespace or of every
/// namespace, one pod of a namespace, the nodes, or one node. The figures are READ — a
/// verb that would write one is a verb this group does not serve.
fn route_metrics(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    request: &ApiRequest<'_>,
    rest: &[&str],
    now: SystemTime,
) -> Result<(u16, ::serde_json::Value), ApiRefusal> {
    let (method, path) = (request.method, request.path);
    if method != ::http::Method::GET.as_str() {
        return Err(ApiRefusal::method_not_allowed(method, path));
    }
    let listing = ListRequest::from_query(request.query);
    let mut store = state.lock();
    // Everything this cluster is owed first, the starts of its pods among them: a figure
    // is read off the run state those pods report, so what the clock already owes them is
    // settled before anything is measured.
    settled(&mut store, key, now)?;
    // The cluster's NODES are the instances its node groups registered, read from the
    // control plane's own records before the objects are borrowed
    // ([`super::kubernetes_nodes`]).
    let nodes: Vec<String> = store
        .cluster_nodes(&key.0, &key.1)
        .iter()
        .filter_map(|node| {
            node.get("metadata")
                .and_then(|metadata| metadata.get("name"))
                .and_then(::serde_json::Value::as_str)
                .map(str::to_string)
        })
        .collect();
    let objects = &plane_mut(&mut store, key)?.objects;
    match rest {
        [resource] if *resource == metrics::POD_METRICS_RESOURCE => {
            Ok((200, objects.all_pod_metrics_list_json(&listing?, now)))
        }
        ["namespaces", namespace, resource] if *resource == metrics::POD_METRICS_RESOURCE => {
            Ok((
                200,
                objects.pod_metrics_list_json(
                    namespace,
                    &selected(listing?, &NAMESPACED_FIELD_SELECTORS)?,
                    now,
                )?,
            ))
        }
        ["namespaces", namespace, resource, name]
            if *resource == metrics::POD_METRICS_RESOURCE =>
        {
            Ok((200, objects.pod_metrics_json(namespace, name, now)?))
        }
        [resource] if *resource == metrics::NODE_METRICS_RESOURCE => Ok((
            200,
            metrics::node_metrics_list(&nodes, &listing?, now, |node| objects.node_usage(node, now)),
        )),
        [resource, name] if *resource == metrics::NODE_METRICS_RESOURCE => {
            if !nodes.iter().any(|held| held == name) {
                return Err(ApiRefusal::not_found_in(
                    metrics::NODE_METRICS_RESOURCE,
                    Some(metrics::METRICS_API_GROUP),
                    name,
                ));
            }
            Ok((
                200,
                metrics::node_metrics(name, &objects.node_usage(name, now), now),
            ))
        }
        _ => Err(ApiRefusal::no_such_path(path)),
    }
}

/// Route one request to `autoscaling/v2`: the autoscalers the group serves, each of
/// them in a namespace.
///
/// `rest` is the path under the group version, so an autoscaler is addressed as
/// `["namespaces", ns, "horizontalpodautoscalers"]` or with its name after that. The
/// resource is namespaced, so one addressed outside a namespace is a path the group
/// does not serve.
fn route_autoscaling(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    request: &ApiRequest<'_>,
    rest: &[&str],
    now: SystemTime,
) -> Result<(u16, ::serde_json::Value), ApiRefusal> {
    let (method, path, body) = (request.method, request.path, request.body);
    let (namespace, name) = match rest {
        ["namespaces", namespace, resource]
            if *resource == HORIZONTAL_POD_AUTOSCALERS_RESOURCE =>
        {
            (*namespace, None)
        }
        ["namespaces", namespace, resource, name]
            if *resource == HORIZONTAL_POD_AUTOSCALERS_RESOURCE =>
        {
            (*namespace, Some(*name))
        }
        // The STATUS subresource of one autoscaler: what the controller last decided,
        // which is what a client that waits for its decision reads. The status is the
        // controller's own, computed from the target's live replica count and the metrics
        // this cluster measures, so a WRITE of it is refused rather than taken.
        ["namespaces", namespace, resource, name, subresource]
            if *resource == HORIZONTAL_POD_AUTOSCALERS_RESOURCE
                && *subresource == STATUS_SUBRESOURCE =>
        {
            if method != ::http::Method::GET.as_str() {
                return Err(ApiRefusal::method_not_allowed(method, path));
            }
            let mut store = state.lock();
            settled(&mut store, key, now)?;
            let objects = &mut plane_mut(&mut store, key)?.objects;
            return Ok((200, objects.autoscaler_json(namespace, name)?));
        }
        _ => return Err(ApiRefusal::no_such_path(path)),
    };
    let mut store = state.lock();
    // Everything this cluster is owed first, the autoscalers' own decisions among
    // them: what a read reports is the decision the controller last took.
    settled(&mut store, key, now)?;
    let list_request = ListRequest::from_query(request.query);
    let objects = &mut plane_mut(&mut store, key)?.objects;
    match (method, name) {
        (method, None) if method == ::http::Method::POST.as_str() => {
            let manifest = read_manifest(request.content_type, body)?;
            Ok((201, objects.create_autoscaler(namespace, &manifest, now)?))
        }
        (method, None) if method == ::http::Method::GET.as_str() => Ok((
            200,
            objects.autoscaler_list_json(
                namespace,
                &selected(list_request?, &NAMESPACED_FIELD_SELECTORS)?,
            )?,
        )),
        (method, Some(name)) if method == ::http::Method::GET.as_str() => {
            Ok((200, objects.autoscaler_json(namespace, name)?))
        }
        (method, Some(name)) if method == ::http::Method::PUT.as_str() => {
            let manifest = read_manifest(request.content_type, body)?;
            Ok((
                200,
                objects.replace_autoscaler(namespace, name, &manifest, now)?,
            ))
        }
        (method, Some(name)) if method == ::http::Method::PATCH.as_str() => {
            let patch = read_write_document(method, request.content_type, body)?;
            let stored = objects.autoscaler_json(namespace, name)?;
            Ok((
                200,
                objects.replace_autoscaler(
                    namespace,
                    name,
                    &patched(&stored, &patch, request.content_type),
                    now,
                )?,
            ))
        }
        (method, Some(name)) if method == ::http::Method::DELETE.as_str() => {
            Ok((200, objects.delete_autoscaler(namespace, name)?))
        }
        (method, _) => Err(ApiRefusal::method_not_allowed(method, path)),
    }
}

/// Route one request to `discovery.k8s.io/v1`: the endpoint slices of the cluster's
/// Services, each of them in a namespace.
///
/// `rest` is the path under the group version, so a slice is addressed as
/// `["namespaces", ns, "endpointslices"]` or with its name after that. The slices are
/// the EndpointSlice controller's objects rather than a client's, so the collection
/// is READ: a verb that would write one is a verb this resource does not serve.
fn route_discovery(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    request: &ApiRequest<'_>,
    rest: &[&str],
    now: SystemTime,
) -> Result<(u16, ::serde_json::Value), ApiRefusal> {
    let (method, path) = (request.method, request.path);
    let (namespace, name) = match rest {
        ["namespaces", namespace, resource] if *resource == ENDPOINT_SLICES_RESOURCE => {
            (*namespace, None)
        }
        ["namespaces", namespace, resource, name] if *resource == ENDPOINT_SLICES_RESOURCE => {
            (*namespace, Some(*name))
        }
        _ => return Err(ApiRefusal::no_such_path(path)),
    };
    if method != ::http::Method::GET.as_str() {
        return Err(ApiRefusal::method_not_allowed(method, path));
    }
    let list_request = ListRequest::from_query(request.query);
    let mut store = state.lock();
    // Everything this cluster is owed first, the slices of its Services among them:
    // what a read reports is the backends the controller last published.
    settled(&mut store, key, now)?;
    let objects = &plane_mut(&mut store, key)?.objects;
    match name {
        None => Ok((
            200,
            objects.endpoint_slice_list_json(
                namespace,
                &selected(list_request?, &NAMESPACED_FIELD_SELECTORS)?,
            )?,
        )),
        Some(name) => Ok((200, objects.endpoint_slice_json(namespace, name)?)),
    }
}

/// Route one request to `events.k8s.io/v1`: the EVENTS of the cluster, each of them in a
/// namespace.
///
/// `rest` is the path under the group version, so an event is addressed as
/// `["namespaces", ns, "events"]` or with its name after that. They are the cluster's own
/// record of what its components did rather than a client's objects, so the collection is
/// READ: a verb that would write one is a verb this resource does not serve. What is
/// answered is the same recorded event the core group's own resource answers
/// ([`super::kubernetes_events`]), rendered in this group's vocabulary.
fn route_events(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    request: &ApiRequest<'_>,
    rest: &[&str],
    now: SystemTime,
) -> Result<(u16, ::serde_json::Value), ApiRefusal> {
    let (method, path) = (request.method, request.path);
    let (namespace, name) = match rest {
        ["namespaces", namespace, resource] if *resource == events::EVENTS_RESOURCE => {
            (*namespace, None)
        }
        ["namespaces", namespace, resource, name] if *resource == events::EVENTS_RESOURCE => {
            (*namespace, Some(*name))
        }
        _ => return Err(ApiRefusal::no_such_path(path)),
    };
    if method != ::http::Method::GET.as_str() {
        return Err(ApiRefusal::method_not_allowed(method, path));
    }
    let list_request = ListRequest::from_query(request.query);
    let mut store = state.lock();
    // Everything this cluster is owed first, the scheduling and kubelet events its own
    // components recorded among them: what a read reports is what the cluster has done.
    settled(&mut store, key, now)?;
    let objects = &plane_mut(&mut store, key)?.objects;
    match name {
        None => Ok((
            200,
            objects.events_api_event_list_json(
                namespace,
                &selected(list_request?, events::EVENTS_API_FIELD_SELECTORS)?,
            )?,
        )),
        Some(name) => Ok((200, objects.events_api_event_json(namespace, name)?)),
    }
}

/// Route one request to `rbac.authorization.k8s.io/v1`: the four resources the group
/// serves, namespaced or cluster-scoped as each of them is.
///
/// `rest` is the path under the group version, so `["namespaces", ns, resource, ..]`
/// addresses a namespaced object and `[resource, ..]` a cluster-scoped one. A
/// resource addressed in the scope it does not belong to — a `Role` without a
/// namespace, a `ClusterRole` under one — is a path the group does not serve.
fn route_rbac(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    request: &ApiRequest<'_>,
    rest: &[&str],
    now: SystemTime,
) -> Result<(u16, ::serde_json::Value), ApiRefusal> {
    let (method, path, body) = (request.method, request.path, request.body);
    let (namespace, addressed) = match rest {
        ["namespaces", namespace, addressed @ ..] if !addressed.is_empty() => {
            (Some(*namespace), addressed)
        }
        _ => (None, rest),
    };
    let (Some(resource), name) = (
        addressed.first().and_then(|segment| RbacResource::from_segment(segment)),
        addressed.get(1).copied(),
    ) else {
        return Err(ApiRefusal::no_such_path(path));
    };
    if addressed.len() > 2 || resource.is_namespaced() != namespace.is_some() {
        return Err(ApiRefusal::no_such_path(path));
    }
    let mut store = state.lock();
    let objects = &mut plane_mut(&mut store, key)?.objects;
    // What a write RETAINS is bounded by the creating call itself, before anything is
    // stored: `rbac::MAX_RBAC_OBJECTS_PER_SCOPE` objects of one resource per scope,
    // `rbac::MAX_RULES_PER_ROLE` rules, `rbac::MAX_SUBJECTS_PER_BINDING` subjects and
    // `rbac::MAX_ENTRIES_PER_RULE` entries per rule list — each refused with the
    // validation `Status` past the bound by `rbac::stored_objects`, which these calls
    // enter.
    match (method, name) {
        (method, None) if method == ::http::Method::POST.as_str() => {
            let manifest = read_manifest(request.content_type, body)?;
            Ok((
                201,
                objects.create_rbac_object(resource, namespace, &manifest, now)?,
            ))
        }
        (method, None) if method == ::http::Method::GET.as_str() => {
            Ok((200, objects.rbac_list_json(resource, namespace)?))
        }
        (method, Some(name)) if method == ::http::Method::GET.as_str() => {
            Ok((200, objects.rbac_object_json(resource, namespace, name)?))
        }
        (method, Some(name)) if method == ::http::Method::PUT.as_str() => {
            let manifest = read_manifest(request.content_type, body)?;
            Ok((
                200,
                objects.replace_rbac_object(resource, namespace, name, &manifest)?,
            ))
        }
        (method, Some(name)) if method == ::http::Method::PATCH.as_str() => {
            let patch = read_write_document(method, request.content_type, body)?;
            let stored = objects.rbac_object_json(resource, namespace, name)?;
            Ok((
                200,
                objects.replace_rbac_object(
                    resource,
                    namespace,
                    name,
                    &patched(&stored, &patch, request.content_type),
                )?,
            ))
        }
        (method, Some(name)) if method == ::http::Method::DELETE.as_str() => {
            Ok((200, objects.delete_rbac_object(resource, namespace, name)?))
        }
        (method, _) => Err(ApiRefusal::method_not_allowed(method, path)),
    }
}

/// Route one request to `storage.k8s.io/v1`: the storage classes the group serves,
/// which belong to no namespace.
///
/// `rest` is the path under the group version, so a class is addressed as
/// `["storageclasses"]` or with its name after that. The resource is cluster-scoped, so
/// one addressed inside a namespace is a path the group does not serve.
fn route_storage(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    request: &ApiRequest<'_>,
    rest: &[&str],
    now: SystemTime,
) -> Result<(u16, ::serde_json::Value), ApiRefusal> {
    let (method, path, body) = (request.method, request.path, request.body);
    let name = match rest {
        [resource] if *resource == STORAGE_CLASSES_RESOURCE => None,
        [resource, name] if *resource == STORAGE_CLASSES_RESOURCE => Some(*name),
        _ => return Err(ApiRefusal::no_such_path(path)),
    };
    let mut store = state.lock();
    // Everything this cluster is owed first, as every other read of its objects does:
    // a class a claim names is read by the pass that provisions that claim.
    settled(&mut store, key, now)?;
    let list_request = ListRequest::from_query(request.query);
    let objects = &mut plane_mut(&mut store, key)?.objects;
    match (method, name) {
        (method, None) if method == ::http::Method::POST.as_str() => {
            let manifest = read_manifest(request.content_type, body)?;
            Ok((201, objects.create_storage_class(&manifest, now)?))
        }
        (method, None) if method == ::http::Method::GET.as_str() => Ok((
            200,
            objects.storage_class_list_json(&selected(
                list_request?,
                // A class belongs to no namespace, so the one field it is selected
                // by is its own name.
                &NAMESPACED_FIELD_SELECTORS[..1],
            )?),
        )),
        (method, Some(name)) if method == ::http::Method::GET.as_str() => {
            Ok((200, objects.storage_class_json(name)?))
        }
        (method, Some(name)) if method == ::http::Method::DELETE.as_str() => {
            Ok((200, objects.delete_storage_class(name)?))
        }
        (method, _) => Err(ApiRefusal::method_not_allowed(method, path)),
    }
}

/// Route one request to `apiextensions.k8s.io/v1`: the custom resource definitions the
/// group serves, which belong to no namespace.
///
/// `rest` is the path under the group version, so a definition is addressed as
/// `["customresourcedefinitions"]` or with its name after that. The resource is
/// cluster-scoped, so one addressed inside a namespace is a path the group does not
/// serve.
fn route_apiextensions(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    request: &ApiRequest<'_>,
    rest: &[&str],
    now: SystemTime,
) -> Result<(u16, ::serde_json::Value), ApiRefusal> {
    let (method, path, body) = (request.method, request.path, request.body);
    let name = match rest {
        [resource] if *resource == CUSTOM_RESOURCE_DEFINITIONS_RESOURCE => None,
        [resource, name] if *resource == CUSTOM_RESOURCE_DEFINITIONS_RESOURCE => Some(*name),
        _ => return Err(ApiRefusal::no_such_path(path)),
    };
    let mut store = state.lock();
    // Everything this cluster is owed first, as every other read of its objects does:
    // the definitions the controllers of its managed capabilities have registered are
    // part of what it is owed ([`settled`]).
    settled(&mut store, key, now)?;
    let list_request = ListRequest::from_query(request.query);
    let objects = &mut plane_mut(&mut store, key)?.objects;
    match (method, name) {
        (method, None) if method == ::http::Method::POST.as_str() => {
            let manifest = read_manifest(request.content_type, body)?;
            Ok((
                201,
                objects.create_custom_resource_definition(&manifest, now)?,
            ))
        }
        (method, None) if method == ::http::Method::GET.as_str() => Ok((
            200,
            objects.custom_resource_definition_list_json(&selected(
                list_request?,
                // A definition belongs to no namespace, so the one field it is
                // selected by is its own name.
                &NAMESPACED_FIELD_SELECTORS[..1],
            )?),
        )),
        (method, Some(name)) if method == ::http::Method::GET.as_str() => {
            Ok((200, objects.custom_resource_definition_json(name)?))
        }
        (method, Some(name)) if method == ::http::Method::DELETE.as_str() => {
            Ok((200, objects.delete_custom_resource_definition(name)?))
        }
        (method, _) => Err(ApiRefusal::method_not_allowed(method, path)),
    }
}

/// The resource list of the core API group: every resource this API server serves
/// under `/api/v1`, the verbs it serves on each and whether the resource is
/// namespaced.
///
/// A Kubernetes client resolves the kind it was asked for against THIS document
/// before it addresses anything — a resource the list does not name is one the
/// client reports the server as not having — so the list names exactly the
/// resources the routing above serves, and no others.
fn core_api_resource_list() -> ::serde_json::Value {
    /// One row of the list: the resource's path, its kind, whether it lives in a
    /// namespace, the short name a client may address it by, and the verbs served.
    fn resource(
        name: &str,
        kind: &str,
        namespaced: bool,
        short_names: &[&str],
        verbs: &[&str],
    ) -> ::serde_json::Value {
        let mut row = ::serde_json::json!({
            "name": name,
            "singularName": kind.to_ascii_lowercase(),
            "namespaced": namespaced,
            "kind": kind,
            "verbs": verbs,
        });
        if !short_names.is_empty() {
            row["shortNames"] = ::serde_json::json!(short_names);
        }
        row
    }

    let read = ["get", "list"];
    // A Service is also DELETED through this server: its address goes back to the
    // cluster's block when it is ([`super::kubernetes_services`]).
    let read_create_delete = ["create", "delete", "get", "list"];
    // A ConfigMap is also UPDATED through this server: the mapping a cluster
    // authenticates through is kept in one (`super::kubernetes_aws_auth`), and a
    // client maintains it by replacing the object.
    let read_create_update_delete = ["create", "delete", "get", "list", "update"];
    ::serde_json::json!({
        "kind": "APIResourceList",
        "apiVersion": super::kubernetes_objects::CORE_API_VERSION,
        "groupVersion": super::kubernetes_objects::CORE_API_VERSION,
        "resources": [
            resource("namespaces", "Namespace", false, &["ns"], &read_create_delete),
            resource("nodes", "Node", false, &["no"], &read),
            resource("pods", "Pod", true, &["po"], &read_create_delete),
            // The LOG of one container of a pod, addressed under the pod it belongs
            // to ([`super::kubernetes_pod_logs`]): a client READS it, which is the one
            // verb the subresource serves.
            resource(
                &format!("pods/{}", kubernetes_pod_logs::LOG_SUBRESOURCE),
                "Pod",
                true,
                &[],
                &["get"],
            ),
            // A command a client RUNS inside one of a pod's containers, addressed under
            // the pod it runs in ([`super::kubernetes_pod_exec`]): a client CREATES one,
            // and the API server also serves the request made as a read, so both verbs
            // are advertised. The answer is the switched connection the command's
            // descriptors travel on rather than an object.
            resource(
                &format!("pods/{}", kubernetes_pod_exec::EXEC_SUBRESOURCE),
                "PodExecOptions",
                true,
                &[],
                &["create", "get"],
            ),
            resource(
                "configmaps",
                "ConfigMap",
                true,
                &["cm"],
                &read_create_update_delete,
            ),
            // The sensitive half of the same surface, served with the same verbs
            // ([`super::kubernetes_secrets`]). The resource is its own plural and
            // Kubernetes publishes no short name for it.
            resource(
                SECRETS_RESOURCE,
                SECRET_KIND,
                true,
                &[],
                &read_create_update_delete,
            ),
            resource("services", "Service", true, &["svc"], &read_create_delete),
            // The addresses behind those Services, which the cluster's endpoints
            // controller publishes ([`super::kubernetes_endpoints`]): a client
            // READS them, so the row names the verbs this server serves. The
            // resource is its own plural, which is the name `Endpoints` is
            // addressed by.
            resource(ENDPOINTS_RESOURCE, "Endpoints", true, &["ep"], &read),
            // The limits a namespace is held to, which a client applies as part of
            // its namespace bootstrap and maintains by replacing the object
            // ([`super::kubernetes_resource_quotas`]).
            resource(
                "resourcequotas",
                "ResourceQuota",
                true,
                &["quota"],
                &read_create_update_delete,
            ),
            // The events the cluster's own components record about its objects:
            // a client READS them, so the row names the verbs this server serves.
            resource("events", "Event", true, &["ev"], &read),
            resource(
                "serviceaccounts",
                "ServiceAccount",
                true,
                &["sa"],
                &read_create_delete,
            ),
            // The subresource a client CREATES to mint a token, addressed under the
            // service account it mints one for.
            resource(
                "serviceaccounts/token",
                "TokenRequest",
                true,
                &[],
                &["create"],
            ),
            // The CLAIMS on persistent storage a workload makes, and the VOLUMES
            // behind them ([`super::kubernetes_persistent_volumes`]): a client
            // creates, reads and deletes both — a volume is created by an
            // administrator that provisioned storage itself, while the cluster's own
            // provisioner creates the rest.
            resource(
                PERSISTENT_VOLUME_CLAIMS_RESOURCE,
                persistent_volumes::PERSISTENT_VOLUME_CLAIM_KIND,
                true,
                &[persistent_volumes::PERSISTENT_VOLUME_CLAIM_SHORT_NAME],
                &read_create_delete,
            ),
            resource(
                PERSISTENT_VOLUMES_RESOURCE,
                persistent_volumes::PERSISTENT_VOLUME_KIND,
                false,
                &[persistent_volumes::PERSISTENT_VOLUME_SHORT_NAME],
                &read_create_delete,
            ),
        ],
    })
}

/// The plane of the cluster keyed `key`, or the `Status` a request to a cluster
/// this store no longer holds is answered with — a cluster that has been deleted
/// while a client was dialling it.
fn plane<'store>(
    store: &'store ServiceStore,
    key: &(String, String),
) -> Result<&'store KubernetesApiPlane, ApiRefusal> {
    store
        .kubernetes_api
        .get(key)
        .ok_or_else(|| ApiRefusal::not_found("clusters", &key.1))
}

/// [`plane`], for the request that creates an object.
fn plane_mut<'store>(
    store: &'store mut ServiceStore,
    key: &(String, String),
) -> Result<&'store mut KubernetesApiPlane, ApiRefusal> {
    store
        .kubernetes_api
        .get_mut(key)
        .ok_or_else(|| ApiRefusal::not_found("clusters", &key.1))
}

/// The media type a client states when it wrote the body as a JSON document,
/// which is also the one a request that states none is read as.
pub const JSON_MEDIA_TYPE: &str = "application/json";

/// The media type a client states when it wrote the body as a YAML document.
pub const YAML_MEDIA_TYPE: &str = "application/yaml";

/// The media types this API server reads a manifest in: a client states the one it
/// wrote the body in on `Content-Type`, and a body in any other media type is one
/// this server cannot read.
///
/// The three encodings a Kubernetes object travels in — the JSON document, the
/// YAML document that is the same object written as YAML, and the Kubernetes
/// protobuf encoding, in which the object is the bytes of its own generated
/// message behind the envelope that names its kind
/// ([`super::kubernetes_protobuf`]).
pub const READ_MEDIA_TYPES: [&str; 3] = [
    JSON_MEDIA_TYPE,
    YAML_MEDIA_TYPE,
    kubernetes_protobuf::PROTOBUF_MEDIA_TYPE,
];

/// How deeply a manifest written in YAML may nest before this server stops
/// reading it.
///
/// CHOSEN, not published: the bound is on the loader rather than on the object,
/// because a YAML loader builds the whole tree before anything inspects it. It is
/// far above what any Kubernetes manifest nests, and it is the one pre-parse
/// nesting bound this tree states
/// ([`::service_common::yaml_nesting::nesting_depth_bound`]), the same reading the
/// other YAML a caller hands this service is bounded by.
const MAX_MANIFEST_DEPTH: usize = 64;

/// The media type a client states when it wrote the body as a MERGE patch: "a JSON
/// document of the members to change", which is how `kubectl` writes the one member
/// a scale carries. The strategic form is the same document for a member holding a
/// scalar, which is what a `Scale` holds, so both are read alike.
pub const MERGE_PATCH_MEDIA_TYPE: &str = "application/merge-patch+json";
/// See [`MERGE_PATCH_MEDIA_TYPE`].
pub const STRATEGIC_MERGE_PATCH_MEDIA_TYPE: &str = "application/strategic-merge-patch+json";

/// The patch media types this API server reads, which are the ones a patch of the
/// members an object holds is written in.
const PATCH_MEDIA_TYPES: [&str; 2] = [MERGE_PATCH_MEDIA_TYPE, STRATEGIC_MERGE_PATCH_MEDIA_TYPE];

/// The document a write request carries: the MANIFEST of a replacing write
/// ([`read_manifest`]), and the PATCH of one that changes the members it names.
///
/// A patch is a document of exactly the members it changes, so it is read as the
/// object document it is written as — and a patch written in a media type this
/// server does not read (an operation list rather than a document of members) is the
/// API server's own `415`, naming the ones it does.
fn read_write_document(
    method: &str,
    content_type: &str,
    body: &[u8],
) -> Result<::serde_json::Value, ApiRefusal> {
    if method != ::http::Method::PATCH.as_str() {
        return read_manifest(content_type, body);
    }
    let stated = content_type.split(';').next().unwrap_or_default().trim();
    if !PATCH_MEDIA_TYPES
        .iter()
        .any(|read| stated.eq_ignore_ascii_case(read))
    {
        return Err(ApiRefusal::unsupported_media_type(&PATCH_MEDIA_TYPES));
    }
    read_manifest(JSON_MEDIA_TYPE, body)
}

/// The object a PATCH of the stored object `stored` leaves behind: the merge of `patch`
/// into it, in the form the client stated it wrote the patch in
/// ([`super::kubernetes_patch`]).
///
/// The merged object is then STORED by the ordinary replace of that resource, so an
/// object a patch produced is validated, versioned and answered exactly as the same
/// object sent whole would be — and a patch that changes nothing replaces the object with
/// itself.
fn patched(
    stored: &::serde_json::Value,
    patch: &::serde_json::Value,
    content_type: &str,
) -> ::serde_json::Value {
    let stated = content_type.split(';').next().unwrap_or_default().trim();
    let strategic = stated.eq_ignore_ascii_case(STRATEGIC_MERGE_PATCH_MEDIA_TYPE);
    super::kubernetes_patch::patched(stored, patch, strategic)
}

/// The manifest a write request carries, read out of the encoding the client
/// stated it wrote the body in.
///
/// An empty body is the empty object, which is what a request that carries no
/// manifest sends. A client that states no media type at all is read as the JSON
/// one, which is the encoding a Kubernetes client writes by default. A body in a
/// media type this server does not read is the API server's own `415`, naming the
/// media types it does; one in a media type it does read but cannot decode an
/// object out of is its `400`, reporting that the kind could not be read out of it
/// — as opposed to a manifest it read and found invalid, which is the `422` above.
fn read_manifest(content_type: &str, body: &[u8]) -> Result<::serde_json::Value, ApiRefusal> {
    // A media type carries parameters (`application/json; charset=utf-8`); the
    // type itself is what says how the body is encoded.
    let stated = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim();
    let media_type = if stated.is_empty() {
        JSON_MEDIA_TYPE
    } else {
        stated
    };
    let Some(read_as) = READ_MEDIA_TYPES
        .into_iter()
        .find(|read| media_type.eq_ignore_ascii_case(read))
    else {
        return Err(ApiRefusal::unsupported_media_type(&READ_MEDIA_TYPES));
    };
    if body.is_empty() {
        return Ok(::serde_json::json!({}));
    }
    match read_as {
        kubernetes_protobuf::PROTOBUF_MEDIA_TYPE => kubernetes_protobuf::read_object(body),
        YAML_MEDIA_TYPE => read_yaml_manifest(body),
        _ => match ::serde_json::from_slice::<::serde_json::Value>(body) {
            Ok(document @ ::serde_json::Value::Object(_)) => Ok(document),
            Ok(_) => Err(ApiRefusal::bad_request(
                "couldn't get version/kind; json parse error: the body is not a JSON object",
            )),
            Err(error) => Err(ApiRefusal::bad_request(format!(
                "couldn't get version/kind; json parse error: {error}"
            ))),
        },
    }
}

/// The manifest a body written as a YAML document carries, as the same object
/// document the JSON form of it reads as — YAML's scalars, mappings and sequences
/// are JSON's ([`super::addon_catalog::yaml_as_json`], the one reading of
/// caller-supplied YAML this service has).
///
/// BOUNDED before the loader is handed the text, as every other reading of
/// caller-supplied YAML here is: a document past [`MAX_MANIFEST_DEPTH`] and one
/// that references a YAML anchor — which a loader resolves by COPYING the anchored
/// node into every alias position, so a shallow document can expand
/// multiplicatively while it is being loaded — are bodies this server does not
/// read at all.
fn read_yaml_manifest(body: &[u8]) -> Result<::serde_json::Value, ApiRefusal> {
    let unreadable = |detail: &str| {
        ApiRefusal::bad_request(format!(
            "couldn't get version/kind; yaml parse error: {detail}"
        ))
    };
    let text = ::std::str::from_utf8(body).map_err(|_| unreadable("the body is not text"))?;
    if ::service_common::yaml_nesting::nesting_depth_bound(text, MAX_MANIFEST_DEPTH)
        > MAX_MANIFEST_DEPTH
    {
        return Err(unreadable("the document nests deeper than the server reads"));
    }
    if super::addon_catalog::references_an_anchor(text) {
        return Err(unreadable("the document references a YAML anchor"));
    }
    let documents = ::yaml_rust2::YamlLoader::load_from_str(text)
        .map_err(|error| unreadable(&error.to_string()))?;
    // A stream with nothing in it (comments alone) carries no manifest, which is
    // what a body that carries none is.
    let Some(first) = documents.first() else {
        return Ok(::serde_json::json!({}));
    };
    match super::addon_catalog::yaml_as_json(first, MAX_MANIFEST_DEPTH) {
        document @ ::serde_json::Value::Object(_) => Ok(document),
        _ => Err(unreadable("the document is not a mapping")),
    }
}

/// The `/version` document, naming the Kubernetes version of the CLUSTER this plane
/// serves — the `version` its own record carries, which `DescribeCluster` reports, so the
/// two answers about one cluster cannot disagree.
///
/// A record that carries none (or a value that is not `<major>.<minor>`) is reported as
/// the version the cluster was created at by default
/// ([`super::DEFAULT_KUBERNETES_VERSION`]), which is what the control plane would have
/// stored.
///
/// The patch level and the release day are the published calendar's for that version
/// — the same values `DescribeClusterVersions` reports — so the build this document
/// names is the build of the version the control plane says the cluster runs
/// ([`super::kubernetes_version_info`]).
fn version_document(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
) -> ::serde_json::Value {
    let (version, patch_version, released_at) = {
        let store = state.lock();
        let version = store
            .clusters
            .get(key)
            .and_then(|record| record.version.clone())
            .unwrap_or_else(|| super::DEFAULT_KUBERNETES_VERSION.to_string());
        let row = store
            .cluster_versions
            .iter()
            .find(|row| row.cluster_version == version);
        let patch_version = row.map_or_else(
            // A version the published calendar does not carry still reports a
            // patch-level build, at the initial patch level of its own minor
            // version — the level the calendar publishes every version it carries
            // at.
            || format!("{version}.0"),
            super::ClusterVersionRecord::kubernetes_patch_version,
        );
        (version, patch_version, row.map(|row| row.release_date))
    };
    kubernetes_version_info::version_document(&version, &patch_version, released_at)
}

/// `Ok(())` when `accept` admits one of the encodings the document the request
/// addresses is `published` in, else the `Status` the API server refuses an
/// unacceptable `Accept` with: a client that can read only an encoding this server
/// does not write is told so, naming the encodings that document IS published in,
/// rather than handed a body it cannot decode ([`kubernetes_openapi::negotiated`]).
fn unacceptable(
    published: &'static [&'static str],
    accept: Option<&str>,
) -> Result<(), ApiRefusal> {
    if kubernetes_openapi::negotiated(accept, published).is_some() {
        return Ok(());
    }
    Err(ApiRefusal {
        status: 406,
        reason: "NotAcceptable",
        message: kubernetes_openapi::unacceptable_message(published),
        resource: None,
    })
}

/// One list request held to the fields the collection it addresses is SELECTABLE by
/// ([`ListRequest::fields_limited_to`]): a `fieldSelector` naming a field that
/// collection's registry does not index is refused rather than answered with a list
/// narrowed by a field nothing indexes.
fn selected(
    mut listing: ListRequest,
    served: &[(&str, &str)],
) -> Result<ListRequest, ApiRefusal> {
    listing.fields_limited_to(served)?;
    Ok(listing)
}

/// The Kubernetes version the cluster keyed `key` runs, which every document this
/// server publishes about itself reports — the record's own version, so the version
/// a client reads from the API and from `DescribeCluster` is one value.
fn cluster_kubernetes_version(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
) -> String {
    let store = state.lock();
    store
        .clusters
        .get(key)
        .and_then(|record| record.version.clone())
        .unwrap_or_else(|| super::DEFAULT_KUBERNETES_VERSION.to_string())
}

/// One object document as the HTTP answer a Kubernetes client reads.
fn json_response(status: u16, document: &::serde_json::Value) -> ::http::Response<ApiBody> {
    media_response(
        status,
        kubernetes_openapi::DOCUMENT_MEDIA_TYPE,
        document.to_string().into_bytes(),
    )
}

/// One answer as the HTTP response a client reads it from, stating the media type it
/// is written in — which is what tells a client that negotiated an encoding that it
/// got the one it asked for.
fn media_response(status: u16, media_type: &str, bytes: Vec<u8>) -> ::http::Response<ApiBody> {
    let body = Bytes::from(bytes);
    let built = ::http::Response::builder()
        .status(status)
        .header(::http::header::CONTENT_TYPE, media_type)
        .body(ApiBody::from(body.clone()));
    built.unwrap_or_else(|_| ::http::Response::new(ApiBody::from(body)))
}

/// One WATCH as the HTTP response a client reads its events from: the stream itself, under
/// the media type each event is written in — the document media type, because every event
/// of it is one.
///
/// The response carries no length: the events are written as the cluster changes, so how
/// many bytes the stream will carry is not known when the headers go out, which is what
/// makes it a stream.
fn watch_response(stream: super::kubernetes_watch::WatchStream) -> ::http::Response<ApiBody> {
    let built = ::http::Response::builder()
        .status(::http::StatusCode::OK)
        .header(
            ::http::header::CONTENT_TYPE,
            kubernetes_openapi::DOCUMENT_MEDIA_TYPE,
        )
        .body(ApiBody::Watched(Box::new(stream)));
    built.unwrap_or_else(|_| {
        json_response(
            ::http::StatusCode::INTERNAL_SERVER_ERROR.as_u16(),
            &ApiRefusal::internal("the watch could not be answered").to_status_json(),
        )
    })
}

/// One refusal as the HTTP answer a Kubernetes client reads: the status it names,
/// carrying its own `Status` object.
fn rendered(refusal: &ApiRefusal) -> ::http::Response<ApiBody> {
    json_response(refusal.status, &refusal.to_status_json())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a request whose answer the cluster's NODES decide asks for the instances
    /// its node groups' Auto Scaling groups hold, and one no node decides anything
    /// about does not ([`reports_cluster_nodes`]).
    ///
    /// The rows differ along what the rule generalises over: WHICH resource the path
    /// addresses (the nodes themselves, the pods they took, each of the workloads
    /// whose replicas those pods are, a Job, an autoscaler, and the metrics read off
    /// a node and off a pod), whether it addresses the collection, one object, or a
    /// subresource of one — and, on the other side, the configuration, identity,
    /// storage, namespace and discovery surfaces, whose answers hold no reading of a
    /// node at all.
    ///
    /// The resource names are the ones the modules that serve them publish
    /// (`kubernetes_workloads::WorkloadResource::from_segment`,
    /// `kubernetes_jobs::JOBS_RESOURCE`,
    /// `kubernetes_autoscaling::HORIZONTAL_POD_AUTOSCALERS_RESOURCE`), so a resource
    /// renamed there cannot leave this reading behind.
    #[test]
    fn every_answer_a_node_decides_asks_for_the_node_groups_instances() {
        // (the path a client addresses, whether its answer is decided by the nodes).
        let rows: &[(&str, bool)] = &[
            ("/api/v1/nodes", true),
            ("/api/v1/nodes/ip-10-0-1-11.us-west-2.compute.internal", true),
            ("/api/v1/namespaces/default/pods", true),
            ("/api/v1/namespaces/default/pods/web-0/log", true),
            (
                "/apis/apps/v1/namespaces/kube-system/deployments/metrics-server",
                true,
            ),
            (
                "/apis/apps/v1/namespaces/kube-system/deployments/metrics-server/scale",
                true,
            ),
            (
                "/apis/apps/v1/namespaces/kube-system/deployments/metrics-server/status",
                true,
            ),
            ("/apis/apps/v1/namespaces/kube-system/daemonsets/kube-proxy", true),
            ("/apis/apps/v1/namespaces/default/replicasets/web-6d9f", true),
            ("/apis/apps/v1/deployments", true),
            ("/apis/batch/v1/namespaces/default/jobs/nightly", true),
            (
                "/apis/autoscaling/v2/namespaces/default/horizontalpodautoscalers/web",
                true,
            ),
            ("/apis/metrics.k8s.io/v1beta1/nodes", true),
            ("/apis/metrics.k8s.io/v1beta1/namespaces/default/pods", true),
            ("/api/v1/namespaces", false),
            ("/api/v1/namespaces/kube-system/configmaps/aws-auth", false),
            ("/api/v1/namespaces/default/secrets/builder", false),
            ("/api/v1/namespaces/default/serviceaccounts/default", false),
            ("/api/v1/namespaces/default/services/web", false),
            ("/api/v1/persistentvolumes", false),
            ("/apis/storage.k8s.io/v1/storageclasses", false),
            (
                "/apis/rbac.authorization.k8s.io/v1/namespaces/default/rolebindings/view",
                false,
            ),
            ("/apis/apps/v1", false),
            ("/openapi/v3", false),
            ("/healthz", false),
        ];
        for (path, decided) in rows {
            let asks = reports_cluster_nodes(path);
            assert_eq!(
                asks, *decided,
                "case {path:?}: expected the instances behind the cluster's nodes to be asked \
                 for: {decided}, got {asks}"
            );
        }
    }
}
