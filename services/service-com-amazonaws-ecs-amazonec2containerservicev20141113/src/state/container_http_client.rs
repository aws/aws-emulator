// SPDX-License-Identifier: CC0-1.0

//! The HTTP CLIENT a container's session provides: the request one container's program — or the
//! probe Amazon ECS runs inside it — makes to the server that same container is running.
//!
//! # The rule this module implements
//!
//! `ContainerDefinition$healthCheck` is "an object representing a container health check", and
//! `HealthCheck$command` is "the command that the container runs to determine if it is healthy"
//! — a command the agent runs INSIDE the container, whose exit code is the result. The command
//! such a check is written with is an HTTP request to the container's own server: the member's
//! own example is `[ "CMD-SHELL", "curl -f http://localhost/ || exit 1" ]`. So a container whose
//! program is serving answers its own probe, and the probe's exit status is whether that server
//! answered the request.
//!
//! WHERE that request goes is the container's own network namespace: a task that uses the
//! `awsvpc` network mode "is allocated its own elastic network interface", and "containers that
//! belong to the same task can communicate over the `localhost` interface"
//! (`NetworkMode`/`AwsVpcConfiguration`). The loopback inside the task and the address of the
//! task's own interface therefore reach the same servers — the ones the containers of that task
//! started ([`super::container_servers`]).
//!
//! # The task's own metadata endpoint
//!
//! One address inside a task is not a workload's at all: the link-local address Amazon ECS
//! serves the TASK METADATA ENDPOINT at, which every container's environment carries
//! ([`super::task_metadata_endpoint`]). It is in the task's own network namespace, so a request
//! to it is answered by that endpoint rather than by anything the account's network holds, and
//! no security group stands between a container and it.
//!
//! # Another workload's address
//!
//! A program of a container is not confined to its own task: an interface of the account is
//! reachable from another one, and what decides whether a packet arrives there is the security
//! groups on the DESTINATION's interface — the one control over who reaches a task
//! ([`super::task_reachability`]). So a request this client makes to another workload's address
//! is answered by the server published at that address when a rule of those groups names the
//! packet, and a packet no rule names is DROPPED: nothing comes back, and the client reports the
//! request as one that timed out rather than as a connection something refused. The two are
//! what a client tells a filtered destination from a reachable one with nothing listening by.
//!
//! An address no interface of the account holds is on no network this emulator has, which stays
//! a command this session could not run, exactly as a host that is no address at all is.
//!
//! A host written as a NAME is resolved the one way a container's session can resolve one: the
//! account's own DNS, which answers the private hostname each address of its network publishes
//! ([`super::task_reachability::TaskNetwork::resolved`]). The request is then made to that
//! address like any other, so a workload is reached by its name exactly where it is reached by
//! its address — and a name that network publishes for nothing is a command this session could
//! not run either.
//!
//! One other resolver stands in front of it, for a container of a task that is in a SERVICE
//! CONNECT namespace: the names that namespace publishes, which such a task resolves to a task
//! of the service that published them ([`super::service_connect`]). That answer carries the
//! PORT the publishing service answers on beside the address, because the name a client dials
//! is an alias of its own ("each alias (\"endpoint\") is a fully-qualified name and port
//! number that other tasks (\"clients\") can use to connect to this service"), so the request
//! arrives at the port the server's container listens on rather than at the one the client
//! wrote. From there it is a request to another workload's address like any other, which the
//! account's network decides the arrival of.
//!
//! # Where the document GOES
//!
//! Each client has its own default and its own way of being told otherwise, and a probe written
//! as a pipeline depends on which one it asked for:
//!
//! * `curl` writes what it fetched to its standard output unless it was given a file to save it
//!   in ("`-o`, `--output <file>` — write to file instead of stdout");
//! * `wget` SAVES it, "to a file whose name corresponds to the URL", unless it was given a
//!   name — and the name `-` is standard output itself: "if `-` is used as file, documents will
//!   be printed to standard output" (the GNU Wget manual's `-O file` /
//!   `--output-document=file`), which is what [`STANDARD_OUTPUT_OPERAND`] names.
//!
//! So a document asked for on standard output goes through the session's own stream — the pipe
//! the next command of a pipeline reads, the file a redirection names, or the container's own
//! output — and nothing is saved for it; one asked for by NAME is saved under that name and goes
//! nowhere else. Beside the document, a client asked for a WRITE-OUT format (`-w`) writes what
//! that format comes to on its own output once the transfer is over, whatever became of the
//! document — the shape every probe that wants only the status is written in
//! (`-o /dev/null -w '%{http_code}'`), read through the workspace's ONE reading of that format
//! ([`::service_common::instance_metadata_service::written_out`]).
//!
//! # The response's own HEADERS
//!
//! A probe reads the status off the headers as readily as off a write-out format, so an
//! invocation that asked for them is given them: "-i, --include — Include the HTTP response
//! headers in the output" writes them before the document on the client's own output, and "-D,
//! --dump-header <filename> — Write the received protocol headers to the specified file" writes
//! them to that file instead (its `-` being standard output, as it is everywhere else). Each
//! field is a fact of the response itself — the status the server answered, the instant it
//! answered at, the media type of the document and its length — rendered through the
//! workspace's ONE rendering of a response's headers
//! ([`::service_common::instance_metadata_service::response_header_lines`]), the same one an
//! instance guest's own client writes. A request NOTHING answered has no headers to write.
//!
//! # No socket, no host
//!
//! Nothing here dials anything, resolves a name or reads a host path. The servers are the ones
//! the container's own program published in the shared records
//! ([`::service_common::served_http_addresses`]) — the very records an Elastic Load Balancing v2
//! `forward` and each of its health checks read a target's server out of, so what a container
//! answers its own probe is what the load balancer checking it is answered. The only thing an
//! address is ever used for here is comparing the HOST of a URL a program named against the
//! task's own.
//!
//! The command line itself is read by the workspace's ONE reading of these clients' invocations
//! ([`::service_common::instance_metadata_service::Invocation::read_for`]), the same one a node's
//! own metadata read and a pod's own fetch are performed through — each client's own option
//! grammar and its own exit statuses included
//! ([`::service_common::instance_metadata_service::HttpClient`]). A request written in a form
//! that reading does not perform runs nothing, like every other command a container's session
//! cannot perform.
//!
//! # Bounds
//!
//! One request carries at most [`MAX_FETCHED_BYTES`], which is the workspace's bound for every
//! guest that fetches and not a limit of either client: the document is a container's own, so
//! what one fetch takes into this process is bounded there rather than by whatever the server
//! holds.

use ::service_common::instance_metadata_service::{
    response_header_lines, written_out, HttpClient, Invocation, TransferOutcome,
};
pub use ::service_common::instance_metadata_service::MAX_FETCHED_BYTES;
use ::service_common::served_http_addresses::{ServedAddresses, ServesHttp};

use super::container_credentials_endpoint::ContainerCredentialsEndpoint;
use super::service_connect::ServiceConnectNames;
use super::task_metadata_endpoint::{is_task_metadata_host, TaskMetadataEndpoint};
use super::task_reachability::{Reach, TaskNetwork};

/// The HTTP client a container's session provides under its own name, the one every documented
/// container health check is written with.
pub const HTTP_CLIENT: &str = ::service_common::instance_metadata_service::TRANSFER_CLIENT;

/// The other client the same request is written with, which the images that ship no `curl` have
/// instead.
pub const HTTP_DOWNLOADER: &str = ::service_common::instance_metadata_service::DOWNLOADER_CLIENT;

/// The status `curl` exits with for a document past the bytes it was given to carry: "63
/// Maximum file size exceeded" (the curl manual's exit codes).
const CURL_FILESIZE_EXCEEDED: i32 = 63;

/// The status `wget` exits with for the same, which that client reports as its generic failure:
/// "1   Generic error code".
const WGET_GENERIC_ERROR: i32 = 1;

/// The scheme a request this client performs is made over, and the port each of them is made to
/// where the URL names none — the default port of that scheme.
const HTTP_SCHEME: &str = "http";
const HTTPS_SCHEME: &str = "https";
const HTTP_PORT: i32 = 80;
const HTTPS_PORT: i32 = 443;

/// The HOSTS that name the container's own task: the loopback inside it, in the forms a URL
/// carries one, which is where a container reaches the servers of its own task.
const LOOPBACK_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "::1"];

/// The document `wget` saves what it fetched under when the invocation names no path and the
/// address names no segment of its own — the name that client gives a document served at a
/// directory.
const WGET_DEFAULT_DOCUMENT: &str = "index.html";

/// The operand that asks a client to write what it fetched to its own output rather than saving
/// it, which is how both of them spell that.
const STANDARD_OUTPUT_OPERAND: &str = "-";

/// What one request of a container's session answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedDocument {
    /// The status the client exits with, which is what the program around it reads.
    pub status: i32,
    /// The document it fetched, for a request that got one the client writes.
    pub document: Option<String>,
    /// The path the client was told to SAVE it at, and `None` for one that writes it to its own
    /// output.
    pub save_to: Option<String>,
    /// What the client WRITES once the transfer is over, for an invocation that asked for a
    /// write-out format (`-w`/`--write-out`) — the text that format comes to
    /// ([`::service_common::instance_metadata_service::written_out`]). It goes to the client's
    /// own output whatever became of the document, which is what makes `-o /dev/null -w
    /// '%{http_code}'` report the status and nothing else.
    pub written_out: Option<String>,
    /// The response's own PROTOCOL HEADERS, for an invocation that asked for them — `-i`, which
    /// writes them before the document, `-I`, whose whole answer they are, `-D`, which writes
    /// them where it names, and the downloader's `-S`, which reports them beside its own
    /// diagnostics — and `None` for one that asked for none and for a request nothing answered,
    /// which has no headers to write at all.
    pub headers: Option<String>,
    /// WHERE those headers go ([`HeadersTo`]).
    pub headers_to: HeadersTo,
}

/// WHERE the response's own headers go, for an invocation that asked for them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum HeadersTo {
    /// Nowhere: the invocation asked for none.
    #[default]
    Nowhere,
    /// The client's OWN OUTPUT, before the document — `-i`, `-I`, and `-D -`, whose destination
    /// is standard output itself.
    Output,
    /// The client's DIAGNOSTICS, which is where the downloader reports the server's response
    /// (`-S`) — delivered beside the container's output, as every diagnostic of its session is.
    Diagnostics,
    /// The FILE `-D <file>` named.
    File(String),
}

/// One REQUEST a container's session makes, as the words of either client state it.
///
/// The two clients state the same request in their own option grammars, and the workspace's one
/// reading of those grammars answers both
/// ([`::service_common::instance_metadata_service::Invocation::read_for`]); what is CARRIED out
/// of it here is this, which is everything the answer below is read against.
#[derive(Debug, Clone)]
struct Request {
    /// The method the request is made with.
    method: String,
    /// The address it is made to.
    url: String,
    /// The path the document is saved at, and `None` for a request whose document goes to the
    /// client's own output.
    save_to: Option<String>,
    /// Whether the invocation asked for the document on STANDARD OUTPUT ITSELF, which both
    /// clients spell with [`STANDARD_OUTPUT_OPERAND`] as the name of the file to write — "if
    /// `-` is used as file, documents will be printed to standard output" (the GNU Wget
    /// manual).
    ///
    /// It is what tells that request from one naming no file at all: the downloader SAVES what
    /// it fetched under a name of the URL's own when the invocation names none ([`saved_at`]),
    /// so the two cannot be folded together without the document a probe pipes into another
    /// command going to a file instead.
    to_standard_output: bool,
    /// Whether the invocation asked for the document to be SAVED under the address's own name,
    /// which is what an invocation of the downloader naming no path asks for.
    remote_name: bool,
    /// Whether the client reports an HTTP ERROR RESPONSE as a failure of its own.
    report_error: bool,
    /// Whether the client writes the document at all: the one invocation that asks only whether
    /// the document is THERE writes none (`--spider`).
    wants_document: bool,
    /// The format the client writes once the transfer is over, where the invocation asked for
    /// one (`-w`/`--write-out`), and `None` otherwise. The downloader takes no such option, so a
    /// request stated in its grammar never carries one.
    write_out: Option<String>,
    /// Whether the invocation asked for the response's own headers on the client's OWN OUTPUT:
    /// "-i, --include — Include the HTTP response headers in the output", and a HEADERS-ONLY
    /// request (`-I`), whose whole answer they are.
    include_headers: bool,
    /// The file the invocation asked for those headers to be written to instead: "-D,
    /// --dump-header <filename> — Write the received protocol headers to the specified file",
    /// whose `-` is the client's own output as it is everywhere else.
    dump_header: Option<String>,
    /// Whether the DOWNLOADER was asked to report the server's own response (`-S`) and is not
    /// keeping quiet about itself: that client writes those headers to its DIAGNOSTICS.
    server_response: bool,
}

impl Request {
    /// What this invocation WRITES once the transfer is over: the format it asked for with what
    /// the request came to put in it — and `None` for one that asked for no format.
    ///
    /// Read through the workspace's ONE reading of that format
    /// ([`::service_common::instance_metadata_service::written_out`]), the same one an instance
    /// guest's own client writes, so one format is read one way whatever performed the request.
    /// A request that was never ANSWERED reports the status such a transfer has — no status at
    /// all — rather than a status no server gave it.
    fn written_out(&self, outcome: &TransferOutcome) -> Option<String> {
        self.write_out
            .as_deref()
            .map(|format| written_out(format, outcome))
    }

    /// The HEADERS this invocation writes for the response it was answered, and WHERE they go:
    /// [`HeadersTo::Nowhere`] for an invocation that asked for none.
    ///
    /// Rendered through the workspace's ONE rendering of a response's headers
    /// ([`::service_common::instance_metadata_service::response_header_lines`]), the same one an
    /// instance guest's own client writes, so one response's headers are written one way
    /// whatever performed the request. `-D` names the file they are saved in, and its `-` is the
    /// client's own output; `-i` and `-I` ask for them on that output; and the DOWNLOADER's `-S`
    /// reports them among its own diagnostics.
    ///
    /// Every field is a fact of the RESPONSE THIS REQUEST was answered — the status, the media
    /// type and the bytes that came back — so the length is the length of what the server sent
    /// HERE: a headers-only request (`-I`) is answered without a body, exactly as a static
    /// server answers one, and its block therefore reports no bytes rather than the length of
    /// the document a `GET` of the same path would carry.
    fn reported_headers(
        &self,
        answered: &::service_common::served_http_addresses::AddressAnswer,
    ) -> (Option<String>, HeadersTo) {
        let destination = match self.dump_header.as_deref() {
            Some(STANDARD_OUTPUT_OPERAND) => HeadersTo::Output,
            Some(named) => HeadersTo::File(named.to_string()),
            None if self.include_headers => HeadersTo::Output,
            None if self.server_response => HeadersTo::Diagnostics,
            None => return (None, HeadersTo::Nowhere),
        };
        let block: String = response_header_lines(
            answered.status,
            answered.content_type.as_deref(),
            answered.body.len(),
            ::std::time::SystemTime::now(),
        )
        .iter()
        .map(|line| format!("{line}\n"))
        .collect();
        (Some(block), destination)
    }
}

/// `arguments` as the request they state, for the client `program` names — `None` for a form
/// that client's reading does not read, which fails closed like every other command a
/// container's session cannot perform.
///
/// Both grammars are read by the workspace's one reading of them, so what this container
/// performs and what another guest of this emulator performs for the same command line cannot
/// differ.
fn read_request(program: &str, arguments: &[String]) -> Option<Request> {
    let client = HttpClient::invoked(program)?;
    let invocation = Invocation::read_for(client, arguments)?;
    let named = invocation.output.as_deref();
    Some(Request {
        method: invocation.method.clone(),
        url: invocation.url.clone(),
        save_to: named
            .filter(|named| *named != STANDARD_OUTPUT_OPERAND)
            .map(ToString::to_string),
        to_standard_output: named == Some(STANDARD_OUTPUT_OPERAND),
        remote_name: invocation.remote_name,
        report_error: invocation.fail,
        wants_document: !invocation.spider,
        write_out: invocation.write_out.clone(),
        include_headers: invocation.writes_response_headers(),
        dump_header: invocation.dump_header.clone(),
        // "-S, --server-response": the headers the server sent, which that client's own quiet
        // flag turns off with everything else it would say.
        server_response: invocation.server_response && !invocation.silent,
    })
}

/// The HTTP client of ONE container's session: the requests that container's program and probe
/// make to the servers of its own task.
///
/// Built per container run and per health-check probe, and shared with the session performing
/// it, which is why it holds no mutable state of its own.
#[derive(Debug, Clone)]
pub struct ContainerHttpClient {
    /// The address the task is reached at — the interface it was allocated, else the container
    /// instance that hosts it ([`super::host_port_bindings`]) — which is both the host a request
    /// of this container reaches its own task's servers by and the SOURCE address a request to
    /// another workload comes from. `None` for a task this emulator holds no address for, whose
    /// containers reach no workload at all.
    address: Option<String>,
    /// The port each CONTAINER port of this container is reached at on that address: the host
    /// port the placement published it on, for a task that shares its host's networking
    /// ([`super::published_host_ports`]). A request this container makes to a port of its OWN
    /// task is answered by the server published under that port, so the two sides read one map;
    /// empty for a task reached at an interface of its own, whose container ports are reached as
    /// they stand.
    published_ports: ::std::collections::BTreeMap<i32, i32>,
    /// The TASK METADATA ENDPOINT of the container this client belongs to, which answers the
    /// requests it makes to the address that endpoint answers at
    /// ([`super::task_metadata_endpoint`]) —
    /// `None` for a client given none, which then reaches that address no more than any other
    /// client reaches an address nothing serves.
    metadata: Option<TaskMetadataEndpoint>,
    /// The CONTAINER CREDENTIALS ENDPOINT of the task this container belongs to, which answers
    /// the one path under that same address that is its task's credentials
    /// ([`super::container_credentials_endpoint`]) — `None` for a client given none, whose
    /// requests to that path are then answered by the endpoint beside it as a path it holds no
    /// document for.
    credentials: Option<ContainerCredentialsEndpoint>,
    /// The records the servers of this task's containers are published in.
    addresses: ServedAddresses,
    /// The account's own network, which decides whether a request to ANOTHER workload's
    /// address arrives ([`super::task_reachability`]) — `None` for a session on an engine that
    /// vends none, where no address resolves to an interface and so no other workload is
    /// addressable at all.
    network: Option<TaskNetwork>,
    /// The SERVICE CONNECT names the task this client belongs to can resolve, which are the
    /// ones published in its own namespace ([`super::service_connect`]) — `None` for a client
    /// given none, whose requests then resolve a name only through the account's own DNS.
    service_connect: Option<ServiceConnectNames>,
    /// Where the bytes this client's requests move are accounted for
    /// ([`super::container_consumption`]) — the accounting of the container's RUN, which the
    /// collections that report its network traffic sample. A client given none counts into a
    /// reading of its own, which nothing samples: the probes the agent runs in a container are
    /// the agent's requests rather than the container's program's.
    accounting: ::std::sync::Arc<super::container_consumption::ContainerConsumption>,
}

impl ContainerHttpClient {
    /// The client of a container whose task is reached at `address`, reading the servers
    /// published in `addresses`.
    #[must_use]
    pub fn new(address: String, addresses: ServedAddresses) -> Self {
        Self {
            address: Some(address),
            published_ports: ::std::collections::BTreeMap::new(),
            metadata: None,
            credentials: None,
            addresses,
            network: None,
            service_connect: None,
            accounting: ::std::sync::Arc::new(
                super::container_consumption::ContainerConsumption::new(),
            ),
        }
    }

    /// The client of a container whose task this emulator holds NO address for: a task that was
    /// allocated no interface of its own. Its requests reach no workload — neither the servers
    /// of its own task nor another's — and its container's own task metadata endpoint, which is
    /// in the task's network namespace rather than on the account's network.
    #[must_use]
    pub fn unaddressed(addresses: ServedAddresses) -> Self {
        Self {
            address: None,
            published_ports: ::std::collections::BTreeMap::new(),
            metadata: None,
            credentials: None,
            addresses,
            network: None,
            service_connect: None,
            accounting: ::std::sync::Arc::new(
                super::container_consumption::ContainerConsumption::new(),
            ),
        }
    }

    /// This client reaching each port of its OWN task under the host port `published` maps it to
    /// — the bindings the placement recorded for the container ([`super::published_host_ports`]),
    /// which is where the servers of that container are published
    /// ([`super::container_servers::ContainerServing::publishing`]).
    #[must_use]
    pub fn publishing(mut self, published: ::std::collections::BTreeMap<i32, i32>) -> Self {
        self.published_ports = published;
        self
    }

    /// This client with the TASK METADATA ENDPOINT of its own container on it, which is what
    /// answers its requests to the address it is served at ([`super::task_metadata_endpoint`]).
    #[must_use]
    pub fn with_task_metadata(mut self, metadata: TaskMetadataEndpoint) -> Self {
        self.metadata = Some(metadata);
        self
    }

    /// This client with the CONTAINER CREDENTIALS ENDPOINT of its own task on it, which is what
    /// answers its requests to the path that task's credentials are served at
    /// ([`super::container_credentials_endpoint`]).
    #[must_use]
    pub fn with_task_role_credentials(
        mut self,
        credentials: ContainerCredentialsEndpoint,
    ) -> Self {
        self.credentials = Some(credentials);
        self
    }

    /// This client on `network` — the account's own, which decides whether a request it makes
    /// to another workload's address arrives ([`super::task_reachability`]).
    #[must_use]
    pub fn on_network(mut self, network: Option<TaskNetwork>) -> Self {
        self.network = network;
        self
    }

    /// This client resolving the SERVICE CONNECT names its own task's namespace publishes
    /// ([`super::service_connect`]) — the names a task of a service that uses Service Connect
    /// reaches its siblings by.
    #[must_use]
    pub fn resolving_service_connect(mut self, names: Option<ServiceConnectNames>) -> Self {
        self.service_connect = names;
        self
    }

    /// This client accounting the bytes its requests move into `accounting` — the accounting of
    /// the container's run ([`super::container_consumption`]).
    #[must_use]
    pub fn accounting_into(
        mut self,
        accounting: ::std::sync::Arc<super::container_consumption::ContainerConsumption>,
    ) -> Self {
        self.accounting = accounting;
        self
    }

    /// What one invocation of `program` answers — `None` for an invocation this client performs
    /// nothing of: a form that client's reading does not read, a scheme it does not make a
    /// request over, or a host on no network this emulator holds, which such a session cannot
    /// reach at all.
    ///
    /// WHERE the document goes is each client's own (see this module's header): the answer
    /// carries the path it is SAVED at, and none for the one that is written to the session's
    /// standard output.
    ///
    /// A READ: asking a server for a document moves nothing of the container, of the task, of
    /// the account's network or of the records the server is published in. What it does move is
    /// BYTES, which are counted into the container's run as they are sent and received
    /// ([`super::container_consumption`]).
    #[must_use]
    pub fn fetch(&self, program: &str, arguments: &[String]) -> Option<FetchedDocument> {
        let client = HttpClient::invoked(program)?;
        let request = read_request(program, arguments)?;
        let (destination, port, path) = self.addressed(&request.url)?;
        // WHERE the request is answered from: the task's own endpoints for the link-local
        // address they are served at inside the task, this task's own servers for
        // its own address and the loopback inside it, and the server published at another
        // workload's address for a packet the account's network delivers there.
        let served_at = match &destination {
            // Those endpoints are in the task's own network namespace, so one of them answers
            // the request itself rather than through the records the account's workloads
            // publish servers in.
            Destination::TaskLinkLocal => {
                // TWO endpoints are served at that one address inside the task, each answering
                // its own paths: the task's credentials, and the metadata of the container and
                // its task. The credentials endpoint answers nothing for a path that is not its
                // task's own, so the metadata endpoint beside it answers that request — as the
                // agent does, which holds no credential document at any other path.
                if self.credentials.is_none() && self.metadata.is_none() {
                    return None;
                }
                // The request line this client puts on the connection, which is what it sends.
                self.accounting
                    .record_network_sent(request.method.len().saturating_add(path.len()));
                let answered = self
                    .credentials
                    .as_ref()
                    .and_then(|credentials| credentials.serve(&request.method, &path))
                    .or_else(|| {
                        self.metadata
                            .as_ref()
                            .and_then(|metadata| metadata.serve(&request.method, &path))
                    });
                return Some(self.answered(&request, &path, answered, client));
            }
            // A task this emulator holds no address for is on no network of this emulator, so
            // its containers reach no workload at all: the request is one this session could
            // not make, exactly as a host that is no address at all is.
            Destination::OwnTask => self.address.clone()?,
            Destination::Peer(address) => {
                match self
                    .network
                    .as_ref()
                    .zip(self.address.as_deref())
                    .map_or(Reach::OffNetwork, |(network, own)| {
                        network.reach(own, address, port)
                    })
                {
                    Reach::Admitted => address.clone(),
                    Reach::Dropped => {
                        // The request line went out and nothing came back: no security group
                        // on the destination's interface names this packet, so the client is
                        // left waiting for an answer that never arrives.
                        self.accounting
                            .record_network_sent(request.method.len().saturating_add(path.len()));
                        return Some(FetchedDocument {
                            status: client.timed_out(),
                            document: None,
                            save_to: None,
                            written_out: request.written_out(&TransferOutcome::default()),
                            // Nothing came back, so there is no response to write the headers
                            // of.
                            headers: None,
                            headers_to: HeadersTo::Nowhere,
                        });
                    }
                    // An address no interface of the account holds is on no network this
                    // session has, which is a command it could not run.
                    Reach::OffNetwork => return None,
                }
            }
        };
        // The request line this client puts on the connection, which is what it sends.
        self.accounting
            .record_network_sent(request.method.len().saturating_add(path.len()));
        // A port of the container's OWN task is reached at the port it was PUBLISHED under: a
        // task that shares its host's networking is reached at the host, so the server its
        // program started on a container port is listening at the host port that mapping bound
        // ([`super::published_host_ports`]) — the very pair the server was published at
        // ([`super::container_servers::ContainerServing::publishing`]). A request naming that
        // host port itself names no container port of the map and is read as it stands, which is
        // how a container reaches its own task at the address the rest of the account reaches it
        // at. A task reached at an interface of its own publishes no mapping, so its container
        // ports are reached as they stand.
        let port = match &destination {
            Destination::OwnTask => self.published_ports.get(&port).copied().unwrap_or(port),
            _ => port,
        };
        let answered = self
            .addresses
            .serve(&served_at, port, &request.method, &path);
        Some(self.answered(&request, &path, answered, client))
    }

    /// What one invocation ANSWERS, given what the server it addressed answered: the status the
    /// client exits with, the document it writes and where that document goes.
    ///
    /// Read the same way whatever answered the request — a server of the container's own task,
    /// one of another workload, or the task's own metadata endpoint — so one answer comes to one
    /// thing on each client's own terms.
    fn answered(
        &self,
        request: &Request,
        path: &str,
        answered: Option<::service_common::served_http_addresses::AddressAnswer>,
        client: HttpClient,
    ) -> FetchedDocument {
        let downloader = client == HttpClient::Downloader;
        let Some(answered) = answered else {
            // Nothing is listening there, so the request was never answered: the connection
            // could not be made.
            return FetchedDocument {
                status: client.could_not_connect(),
                document: None,
                save_to: None,
                written_out: request.written_out(&TransferOutcome::default()),
                headers: None,
                headers_to: HeadersTo::Nowhere,
            };
        };
        // The bytes the server really answered with, whatever the client then does with them.
        self.accounting.record_network_received(answered.body.len());
        // What this request came to, as the variables a write-out format names stand for.
        let outcome = TransferOutcome {
            status: Some(answered.status),
            size: answered.body.len(),
            content_type: answered.content_type.clone(),
        };
        // The response's own headers, for an invocation that asked for them: a response ARRIVED,
        // so there are headers to write ([`Request::reported_headers`]).
        let (headers, headers_to) = request.reported_headers(&answered);
        if answered.body.len() > MAX_FETCHED_BYTES {
            return FetchedDocument {
                status: if downloader {
                    WGET_GENERIC_ERROR
                } else {
                    CURL_FILESIZE_EXCEEDED
                },
                document: None,
                save_to: None,
                written_out: request.written_out(&outcome),
                headers: headers.clone(),
                headers_to: headers_to.clone(),
            };
        }
        // An error response is a failure of the client's own only where that client reports one
        // as such: the downloader always does, and `curl` only when it was asked to
        // (`-f`/`--fail`). Such a request writes no document.
        if answered.status >= 400 && request.report_error {
            return FetchedDocument {
                status: client.http_returned_error(),
                document: None,
                save_to: None,
                written_out: request.written_out(&outcome),
                headers: headers.clone(),
                headers_to: headers_to.clone(),
            };
        }
        // The bytes a server answered with, as the text a session carries. A document that is
        // not text is one this session holds nothing of, so nothing of it is written — and nor
        // is one the invocation did not ask for at all.
        let document = request
            .wants_document
            .then(|| String::from_utf8(answered.body).ok())
            .flatten();
        FetchedDocument {
            status: 0,
            document,
            // The downloader SAVES what it fetched, so an invocation of it that named no path
            // still names where the document goes — while one that named standard output
            // itself asked for the document on this session's own stream, which is the pipe,
            // the redirection or the container's output, and saves nothing.
            save_to: match (&request.save_to, request.wants_document) {
                (Some(named), _) => Some(named.clone()),
                (None, true) if request.remote_name && !request.to_standard_output => {
                    Some(saved_at(path))
                }
                (None, _) => None,
            },
            written_out: request.written_out(&outcome),
            headers,
            headers_to,
        }
    }

    /// WHAT one request addresses: the destination, the port and the path it asks for — `None`
    /// for a URL this client makes no request to at all.
    ///
    /// The address is read by the `http` crate's own URI type — the maintained parser this
    /// workspace already carries for a request line — rather than by anything written here, so a
    /// query string is not part of the path and a URL written without a scheme is read as the
    /// scheme a client assumes for one.
    ///
    /// A host that is the loopback inside the task, or the address the task itself is reached at,
    /// is this task's own; every other host is another workload's, reached across the account's
    /// network at the address that host names — the address itself where it is written as one,
    /// and otherwise the address the account's own DNS publishes that NAME for
    /// ([`super::task_reachability::TaskNetwork::resolved`]). Nothing else of a container's
    /// session resolves a name, so a name that network publishes for no address is a request this
    /// session does not make.
    fn addressed(&self, url: &str) -> Option<(Destination, i32, String)> {
        let written = if url.contains("://") {
            url.to_string()
        } else {
            format!("{HTTP_SCHEME}://{url}")
        };
        let parsed = ::http::Uri::try_from(written).ok()?;
        let scheme = parsed.scheme_str().unwrap_or(HTTP_SCHEME);
        let default_port = match scheme {
            HTTP_SCHEME => HTTP_PORT,
            HTTPS_SCHEME => HTTPS_PORT,
            // Every other scheme is one no request of this client is made over.
            _ => return None,
        };
        let host = parsed.host()?.trim_matches(|bracket| bracket == '[' || bracket == ']');
        let dialled = parsed.port_u16().map_or(default_port, i32::from);
        let mut port = dialled;
        let destination = if is_task_metadata_host(host) && port == HTTP_PORT {
            // The one address inside a task that is no workload's: the link-local address
            // Amazon ECS serves the task's own endpoints at — its metadata
            // ([`super::task_metadata_endpoint`]) and its credentials
            // ([`super::container_credentials_endpoint`]). They answer on the port the addresses
            // a container's environment carries name and on no other, so that address on
            // another port is read below like any other address no workload of this emulator
            // holds.
            Destination::TaskLinkLocal
        } else if LOOPBACK_HOSTS
            .iter()
            .any(|loopback| host.eq_ignore_ascii_case(loopback))
        {
            Destination::OwnTask
        } else {
            // WHICH address this host names: the one it is written as, else a name its own
            // task's Service Connect namespace publishes — which carries the PORT the service
            // that published it answers on beside the address — else the one the account's own
            // DNS publishes the name for.
            let address = if host.parse::<::std::net::IpAddr>().is_ok() {
                host.to_string()
            } else if let Some(endpoint) = self
                .service_connect
                .as_ref()
                .and_then(|names| names.endpoint(host, dialled))
            {
                port = endpoint.port;
                endpoint.address
            } else {
                self.network.as_ref()?.resolved(host)?
            };
            // The address the TASK is reached at is its own however it was addressed, so a name
            // of it reaches the servers of its own containers exactly as its loopback does.
            if self
                .address
                .as_deref()
                .is_some_and(|own| own.eq_ignore_ascii_case(&address))
            {
                Destination::OwnTask
            } else {
                Destination::Peer(address)
            }
        };
        let path = parsed.path();
        Some((
            destination,
            port,
            if path.is_empty() {
                "/".to_string()
            } else {
                path.to_string()
            },
        ))
    }
}

/// WHICH workload a request addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Destination {
    /// This container's OWN task: the loopback inside it, and the address of the interface the
    /// task was allocated. Both reach the servers the task's containers started, and no
    /// security group stands between a container and its own task's namespace.
    OwnTask,
    /// The LINK-LOCAL address Amazon ECS serves the task's own endpoints at — its metadata
    /// ([`super::task_metadata_endpoint`]) and the credentials of its task role
    /// ([`super::container_credentials_endpoint`]) — which is in that same namespace and is no
    /// workload's address at all.
    TaskLinkLocal,
    /// Another workload, at the address written here — reached across the account's network,
    /// which decides whether the packet arrives ([`super::task_reachability`]).
    Peer(String),
}

/// Where the DOWNLOADER saves a document the invocation named no path for: the last segment of
/// the address it fetched, else the name that client gives a document served at a directory
/// ([`WGET_DEFAULT_DOCUMENT`]).
fn saved_at(path: &str) -> String {
    path.rsplit('/')
        .find(|segment| !segment.is_empty())
        .unwrap_or(WGET_DEFAULT_DOCUMENT)
        .to_string()
}

/// Which HTTP client the command `name` invokes, and `None` for a command that invokes neither.
///
/// A program named by its absolute path is the same program: `/usr/bin/curl` and `curl` are one,
/// as a shell resolving a name on `PATH` finds — the same reading a container's own command gets
/// ([`super::container_servers::server_started_by`]).
#[must_use]
pub fn http_client_invoked(name: &str) -> Option<&'static str> {
    match name.rsplit('/').next().unwrap_or(name) {
        HTTP_CLIENT => Some(HTTP_CLIENT),
        HTTP_DOWNLOADER => Some(HTTP_DOWNLOADER),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use ::std::sync::Arc;

    use ::service_common::served_http_addresses::{AddressAnswer, ServesHttp};

    use super::*;

    /// The statuses each of the two clients exits with for the outcomes the rows below drive,
    /// as the workspace's one reading of those clients states them
    /// ([`::service_common::instance_metadata_service::HttpClient`]): a connection nothing
    /// accepted, a response the client reports as an error, and packets nothing carried.
    const COULD_NOT_CONNECT: i32 = HttpClient::Transfer.could_not_connect();
    const HTTP_RETURNED_ERROR: i32 = HttpClient::Transfer.http_returned_error();
    const CURL_OPERATION_TIMEOUT: i32 = HttpClient::Transfer.timed_out();
    const WGET_NETWORK_FAILURE: i32 = HttpClient::Downloader.could_not_connect();
    const WGET_SERVER_ERROR: i32 = HttpClient::Downloader.http_returned_error();
    const WGET_TIMEOUT: i32 = HttpClient::Downloader.timed_out();

    /// The address the task below is reached at, and the port its container serves on.
    const TASK_ADDRESS: &str = "10.4.1.9";
    const SERVED_PORT: i32 = 80;

    /// The server the container of that task is running: it answers its root and one more path,
    /// refuses a third, and answers nothing at all for a fourth — and a `HEAD` of a document it
    /// serves carries everything about it but its body, as a static server answers one.
    #[derive(Debug)]
    struct Serving;

    impl ServesHttp for Serving {
        fn serve(&self, method: &str, path: &str) -> Option<AddressAnswer> {
            let body_wanted = method == "GET";
            let answered = |status: u16, body: &str| {
                Some(AddressAnswer {
                    status,
                    content_type: Some("text/html".to_string()),
                    body: if body_wanted {
                        body.as_bytes().to_vec()
                    } else {
                        Vec::new()
                    },
                })
            };
            if method != "GET" && method != "HEAD" {
                return None;
            }
            match path {
                "/" => answered(200, "the index"),
                "/ping" => answered(200, "pong"),
                "/gone" => answered(404, "not found"),
                _ => None,
            }
        }
    }

    /// One client of a container whose task holds [`TASK_ADDRESS`], with that server listening.
    fn client() -> (ContainerHttpClient, ::service_common::served_http_addresses::ServedAddressHandle)
    {
        let engine = ::engine::InMemoryEngine::new();
        let addresses = ServedAddresses::of(&engine).expect("the engine vends the records");
        let handle = addresses.publish(TASK_ADDRESS, SERVED_PORT, Arc::new(Serving));
        (
            ContainerHttpClient::new(TASK_ADDRESS.to_string(), addresses),
            handle,
        )
    }

    /// The words of one command line, as the session hands them over.
    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    /// One row of the table below: the case, the client the request is written with, its command
    /// line, the status that client must exit with, and the document it must carry.
    type Row = (
        &'static str,
        &'static str,
        &'static str,
        Option<i32>,
        Option<&'static str>,
    );

    /// RULE: a request a container makes to its OWN task — the loopback inside it or the address
    /// of its own interface — is answered by the server that task's container is running, and the
    /// client exits with what it was answered; a host on no network this emulator holds is one
    /// such a session cannot reach at all.
    ///
    /// The rows span what the rule generalises over: which client the request is written with,
    /// which form of the task's own address it names, the port it names, the path it asks for,
    /// whether the client was asked to report an error response, and the hosts that are neither
    /// this task's nor on a network it has — a name nothing resolves, an address of a workload
    /// this engine holds no interface for, and a scheme no request is made over.
    #[test]
    fn a_container_reaches_the_server_of_its_own_task_and_nothing_else() {
        let (client, _listening) = client();
        let rows: &[Row] = &[
            (
                "the documented health-check request",
                HTTP_CLIENT,
                "-f http://localhost/",
                Some(0),
                Some("the index"),
            ),
            (
                "the loopback address",
                HTTP_CLIENT,
                "-fsS http://127.0.0.1/ping",
                Some(0),
                Some("pong"),
            ),
            (
                "the address of the task's own interface",
                HTTP_CLIENT,
                "http://10.4.1.9/ping",
                Some(0),
                Some("pong"),
            ),
            (
                "the port the server listens on, named",
                HTTP_CLIENT,
                "-f http://localhost:80/",
                Some(0),
                Some("the index"),
            ),
            (
                "a URL written without a scheme",
                HTTP_CLIENT,
                "-f localhost/ping",
                Some(0),
                Some("pong"),
            ),
            (
                "an error response, with the client asked to report one",
                HTTP_CLIENT,
                "-f http://localhost/gone",
                Some(HTTP_RETURNED_ERROR),
                None,
            ),
            (
                "an error response, with the client asked for nothing",
                HTTP_CLIENT,
                "http://localhost/gone",
                Some(0),
                Some("not found"),
            ),
            (
                "a path the server answers nothing for",
                HTTP_CLIENT,
                "-f http://localhost/nothing-here",
                Some(COULD_NOT_CONNECT),
                None,
            ),
            (
                "a port nothing of the task listens on",
                HTTP_CLIENT,
                "-f http://localhost:8080/",
                Some(COULD_NOT_CONNECT),
                None,
            ),
            (
                "the other client, writing to its own output",
                HTTP_DOWNLOADER,
                "-q -O - http://localhost/ping",
                Some(0),
                Some("pong"),
            ),
            (
                "the other client on an error response",
                HTTP_DOWNLOADER,
                "-q -O - http://localhost/gone",
                Some(WGET_SERVER_ERROR),
                None,
            ),
            (
                "the other client where nothing is listening",
                HTTP_DOWNLOADER,
                "-q -O - http://localhost:8080/",
                Some(WGET_NETWORK_FAILURE),
                None,
            ),
            (
                "the other client asked only whether the document is there",
                HTTP_DOWNLOADER,
                "-q --spider http://localhost/",
                Some(0),
                None,
            ),
            (
                "the other client with its destination joined to the option",
                HTTP_DOWNLOADER,
                "-q -O- http://localhost/ping",
                Some(0),
                Some("pong"),
            ),
            (
                "the other client naming the method",
                HTTP_DOWNLOADER,
                "-q -O - --method=GET http://localhost/ping",
                Some(0),
                Some("pong"),
            ),
            (
                "the other client with a timeout and a retry count",
                HTTP_DOWNLOADER,
                "-q -T 2 --tries=1 -O - http://localhost/ping",
                Some(0),
                Some("pong"),
            ),
            (
                "the other client in a form this reading does not read",
                HTTP_DOWNLOADER,
                "--post-data=probe http://localhost/ping",
                None,
                None,
            ),
            (
                "the other client's options written as one cluster",
                HTTP_DOWNLOADER,
                "-qO- http://localhost/ping",
                Some(0),
                Some("pong"),
            ),
            (
                "the other client's timeout written as one cluster",
                HTTP_DOWNLOADER,
                "-qT 2 -O - http://localhost/ping",
                Some(0),
                Some("pong"),
            ),
            (
                "the headers of the document alone",
                HTTP_CLIENT,
                "-f -I http://localhost/ping",
                Some(0),
                Some(""),
            ),
            (
                "the headers of a document the server answers nothing for",
                HTTP_CLIENT,
                "-f --head http://localhost/nothing-here",
                Some(COULD_NOT_CONNECT),
                None,
            ),
            ("another host", HTTP_CLIENT, "-f http://example.invalid/", None, None),
            (
                "another address of the account",
                HTTP_CLIENT,
                "-f http://10.4.1.10/",
                None,
                None,
            ),
            (
                "a scheme no request is made over",
                HTTP_CLIENT,
                "-f ftp://localhost/",
                None,
                None,
            ),
        ];
        for (case, program, line, status, document) in rows {
            let fetched = client.fetch(program, &words(line));
            let reported = fetched.as_ref().map(|fetched| fetched.status);
            assert_eq!(
                reported, *status,
                "case {case:?}: expected status {status:?}, got {fetched:?}"
            );
            let carried = fetched
                .as_ref()
                .and_then(|fetched| fetched.document.clone());
            assert_eq!(
                carried.as_deref(),
                *document,
                "case {case:?}: expected document {document:?}, got {carried:?}"
            );
        }
    }

    /// RULE: a client told to SAVE what it fetched names the path it saves at — the one the
    /// invocation named, and for the downloader the address's own last segment where it named
    /// none — while one asked for its own output names none.
    #[test]
    fn a_saved_document_names_the_path_the_invocation_asked_for() {
        let (client, _listening) = client();
        // (case, program, arguments, the path it must save at)
        let rows: &[(&str, &str, &str, Option<&str>)] = &[
            (
                "the client asked to write its own output",
                HTTP_CLIENT,
                "-f http://localhost/ping",
                None,
            ),
            (
                "the client asked to save it",
                HTTP_CLIENT,
                "-f -o /tmp/page http://localhost/ping",
                Some("/tmp/page"),
            ),
            (
                "the client asked for its own output explicitly",
                HTTP_CLIENT,
                "-f -o - http://localhost/ping",
                None,
            ),
            (
                "the downloader, which saves what it fetched",
                HTTP_DOWNLOADER,
                "-q http://localhost/ping",
                Some("ping"),
            ),
            (
                "the downloader on a document served at a directory",
                HTTP_DOWNLOADER,
                "-q http://localhost/",
                Some(WGET_DEFAULT_DOCUMENT),
            ),
            (
                "the downloader asked to save it elsewhere",
                HTTP_DOWNLOADER,
                "-q -O /tmp/held http://localhost/ping",
                Some("/tmp/held"),
            ),
            (
                "the downloader asked for standard output itself",
                HTTP_DOWNLOADER,
                "-q -O - http://localhost/ping",
                None,
            ),
            (
                "the downloader asked for it with the operand joined to the option",
                HTTP_DOWNLOADER,
                "-qO- http://localhost/",
                None,
            ),
            (
                "the downloader asked only whether the document is there",
                HTTP_DOWNLOADER,
                "-q --spider http://localhost/ping",
                None,
            ),
        ];
        for (case, program, line, expected) in rows {
            let fetched = client.fetch(program, &words(line));
            let saved = fetched.as_ref().and_then(|fetched| fetched.save_to.clone());
            assert_eq!(
                saved.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {fetched:?}"
            );
        }
    }

    /// RULE: a program named by its absolute path is the same program a bare name invokes, and
    /// every other name invokes neither client.
    #[test]
    fn a_client_is_invoked_under_its_own_name_however_it_is_written() {
        // (case, the command name, the client it invokes)
        let rows: [(&str, &str, Option<&str>); 6] = [
            ("the client's own name", "curl", Some(HTTP_CLIENT)),
            ("its absolute path", "/usr/bin/curl", Some(HTTP_CLIENT)),
            ("the downloader's name", "wget", Some(HTTP_DOWNLOADER)),
            ("the downloader's path", "/usr/bin/wget", Some(HTTP_DOWNLOADER)),
            ("another program", "nc", None),
            ("a name that only ends in one of them", "mycurl", None),
        ];
        for (case, name, expected) in rows {
            let invoked = http_client_invoked(name);
            assert_eq!(
                invoked, expected,
                "case {case:?}: expected {expected:?}, got {invoked:?}"
            );
        }
    }

    /// RULE: a container whose task has nothing listening at all reaches no server: the client
    /// reports the connection it could not make, which is what a probe of a container that is
    /// not serving yet finds.
    #[test]
    fn nothing_listening_is_a_connection_that_could_not_be_made() {
        let engine = ::engine::InMemoryEngine::new();
        let addresses = ServedAddresses::of(&engine).expect("the engine vends the records");
        let client = ContainerHttpClient::new(TASK_ADDRESS.to_string(), addresses);
        let fetched = client.fetch(HTTP_CLIENT, &words("-f http://localhost/"));
        assert_eq!(
            fetched,
            Some(FetchedDocument {
                status: COULD_NOT_CONNECT,
                document: None,
                save_to: None,
                written_out: None,
                headers: None,
                headers_to: HeadersTo::Nowhere,
            }),
            "expected the connection the client could not make, got {fetched:?}"
        );
    }

    /// RULE: a client asked for a WRITE-OUT format writes what that format comes to on its own
    /// output once the transfer is over, whatever became of the document — the status the server
    /// answered, how many bytes came back and the media type they came as — and the status of a
    /// request that was never answered at all is the one such a transfer has.
    ///
    /// The rows span what the rule generalises over: which variable the format names, a format
    /// carrying text and an escape of its own, a request whose document was saved elsewhere, a
    /// request nothing answered, and a variable this client has no value for.
    #[test]
    fn a_write_out_format_is_written_with_what_the_transfer_came_to() {
        let (client, _listening) = client();
        // (case, the command line, the text the client must write)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "the status of a document the server serves",
                "-s -o /dev/null -w %{http_code} http://localhost/ping",
                Some("200"),
            ),
            (
                "the same status under the other name for it",
                "-s -o /dev/null -w %{response_code} http://localhost/ping",
                Some("200"),
            ),
            (
                "the status of a path the server answers an error for",
                "-s -o /dev/null -w %{http_code} http://localhost/gone",
                Some("404"),
            ),
            (
                "how many bytes came back, beside text of the format's own",
                "-s -o /dev/null -w bytes=%{size_download} http://localhost/ping",
                Some("bytes=4"),
            ),
            (
                "the media type the server served them as",
                "-s -o /dev/null -w %{content_type} http://localhost/ping",
                Some("text/html"),
            ),
            (
                "a request nothing of the task answered at all",
                "-s -o /dev/null -w %{http_code} http://localhost:8080/ping",
                Some("000"),
            ),
            (
                "a variable this client has no value for",
                "-s -o /dev/null -w [%{time_total}] http://localhost/ping",
                Some("[]"),
            ),
            (
                "an invocation that asked for no format at all",
                "-s -o /dev/null http://localhost/ping",
                None,
            ),
        ];
        for (case, line, expected) in rows {
            let fetched = client.fetch(HTTP_CLIENT, &words(line));
            let written = fetched
                .as_ref()
                .and_then(|fetched| fetched.written_out.clone());
            assert_eq!(
                written.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?} written out, got {fetched:?}"
            );
        }
        // The format is read for its escapes, which is what lets a probe end its own line.
        let fetched = client.fetch(
            HTTP_CLIENT,
            &words("-s -o /dev/null -w %{http_code}\\n http://localhost/ping"),
        );
        let written = fetched
            .as_ref()
            .and_then(|fetched| fetched.written_out.clone());
        assert_eq!(
            written.as_deref(),
            Some("200\n"),
            "case \"a format ending its own line\": expected the escape read, got {fetched:?}"
        );
    }

    /// RULE: a client asked for the response's own PROTOCOL HEADERS is given them — on its own
    /// output (`-i`, and `-I`, whose whole answer they are), in the file `-D` names, or among the
    /// DOWNLOADER's own diagnostics where that client was asked to report the server's response
    /// (`-S`) — and a request nothing answered has none to give.
    ///
    /// The rows span what the rule generalises over: the flag that includes them, a headers-only
    /// request, the option that saves them (by name and as standard output itself), their long
    /// spellings, the status of a path the server answers an error for, the downloader's own
    /// flag with and without its quiet flag, a request nothing answered at all, and an
    /// invocation that asked for no headers.
    #[test]
    fn a_client_asked_for_the_responses_headers_is_given_them() {
        let (client, _listening) = client();
        // (case, program, the command line, the status line it must write, where the block goes)
        let rows: &[(&str, &str, &str, Option<&str>, HeadersTo)] = &[
            (
                "the flag that includes them before the document",
                HTTP_CLIENT,
                "-s -i http://localhost/ping",
                Some("HTTP/1.1 200 OK"),
                HeadersTo::Output,
            ),
            (
                "its long spelling",
                HTTP_CLIENT,
                "-s --include http://localhost/ping",
                Some("HTTP/1.1 200 OK"),
                HeadersTo::Output,
            ),
            (
                "a headers-only request, whose whole answer they are",
                HTTP_CLIENT,
                "-s -I http://localhost/ping",
                Some("HTTP/1.1 200 OK"),
                HeadersTo::Output,
            ),
            (
                "the option that saves them in a file",
                HTTP_CLIENT,
                "-s -o /dev/null -D /tmp/headers http://localhost/ping",
                Some("HTTP/1.1 200 OK"),
                HeadersTo::File("/tmp/headers".to_string()),
            ),
            (
                "the same option naming standard output itself",
                HTTP_CLIENT,
                "-s -o /dev/null -D - http://localhost/ping",
                Some("HTTP/1.1 200 OK"),
                HeadersTo::Output,
            ),
            (
                "its long spelling, with the file joined to it",
                HTTP_CLIENT,
                "-s -o /dev/null --dump-header=/tmp/headers http://localhost/ping",
                Some("HTTP/1.1 200 OK"),
                HeadersTo::File("/tmp/headers".to_string()),
            ),
            (
                "the status of a path the server answers an error for",
                HTTP_CLIENT,
                "-s -i http://localhost/gone",
                Some("HTTP/1.1 404 Not Found"),
                HeadersTo::Output,
            ),
            (
                "the downloader asked to report the server's response",
                HTTP_DOWNLOADER,
                "-S -O /dev/null http://localhost/ping",
                Some("HTTP/1.1 200 OK"),
                HeadersTo::Diagnostics,
            ),
            (
                "its long spelling",
                HTTP_DOWNLOADER,
                "--server-response -O /dev/null http://localhost/ping",
                Some("HTTP/1.1 200 OK"),
                HeadersTo::Diagnostics,
            ),
            (
                "the same, kept quiet about everything it says",
                HTTP_DOWNLOADER,
                "-q -S -O /dev/null http://localhost/ping",
                None,
                HeadersTo::Nowhere,
            ),
            (
                "a request nothing of the task answered at all",
                HTTP_CLIENT,
                "-s -i http://localhost:8080/ping",
                None,
                HeadersTo::Nowhere,
            ),
            (
                "an invocation that asked for no headers",
                HTTP_CLIENT,
                "-s http://localhost/ping",
                None,
                HeadersTo::Nowhere,
            ),
        ];
        for (case, program, line, expected, written_to) in rows {
            let fetched = client.fetch(program, &words(line));
            let block = fetched
                .as_ref()
                .and_then(|fetched| fetched.headers.clone());
            let first = block
                .as_deref()
                .and_then(|block| block.lines().next().map(str::to_string));
            assert_eq!(
                first.as_deref(),
                *expected,
                "case {case:?}: expected the status line {expected:?}, got {fetched:?}"
            );
            let destination = fetched
                .as_ref()
                .map(|fetched| fetched.headers_to.clone())
                .unwrap_or_default();
            assert_eq!(
                destination, *written_to,
                "case {case:?}: expected the headers written to {written_to:?}, got {fetched:?}"
            );
        }
        // Every field of the block is a fact of the response: the media type the server served
        // the document as and how many bytes of it came back, closed by the empty line that ends
        // a header block.
        let fetched = client
            .fetch(HTTP_CLIENT, &words("-s -i http://localhost/ping"))
            .and_then(|fetched| fetched.headers)
            .unwrap_or_default();
        for expected in ["Content-Type: text/html", "Content-Length: 4", "Date: "] {
            assert!(
                fetched.lines().any(|line| line.starts_with(expected)),
                "case \"the fields of the block\": expected a {expected:?} field, got {fetched:?}"
            );
        }
        assert!(
            fetched.ends_with("\n\n"),
            "case \"the end of the block\": expected the empty line that ends it, got {fetched:?}"
        );
        // The length is the length of what the server sent for THIS request: a headers-only
        // request is answered without a body, so its block reports no bytes.
        let headers_only = client
            .fetch(HTTP_CLIENT, &words("-s -I http://localhost/ping"))
            .and_then(|fetched| fetched.headers)
            .unwrap_or_default();
        assert!(
            headers_only
                .lines()
                .any(|line| line == "Content-Length: 0"),
            "case \"a headers-only request\": expected the bytes it was answered, got \
             {headers_only:?}"
        );
    }

    /// The port the OTHER workload's server listens on in the rows below.
    const PEER_PORT: i32 = 8080;
    /// RULE: a request a container makes to ANOTHER workload's address is answered by the
    /// server published there when a security group on that workload's interface names the
    /// packet; a packet no rule names is dropped, which the client reports as a request that
    /// timed out — not as a connection something refused, which is what a reachable address
    /// with nothing listening on the port answers.
    ///
    /// The rows span what the rule generalises over: the rule admitting the packet and no rule
    /// admitting it, which client the request is written with, a reachable address with nothing
    /// listening on the port asked for, and an address no interface of the account holds.
    #[test]
    fn another_workloads_address_is_reached_only_where_its_groups_admit_the_request() {
        use super::super::task_reachability::fixtures::{
            permission, two_workloads, CLIENT_ADDRESS, SERVER_ADDRESS, SUBNET_CIDR,
        };

        // One row: what it is, the PORT the destination's one inbound rule admits the client on
        // — and none for a destination carrying no rule at all — the client the request is
        // written with, its command line, the status it exits with, and the document it carries.
        type Row = (
            &'static str,
            Option<i32>,
            &'static str,
            &'static str,
            Option<i32>,
            Option<&'static str>,
        );
        let rows: &[Row] = &[
            (
                "a rule admitting the client on the port it asks for",
                Some(PEER_PORT),
                HTTP_CLIENT,
                "-fsS http://10.70.1.12:8080/ping",
                Some(0),
                Some("pong"),
            ),
            (
                "the other client, where that rule admits it",
                Some(PEER_PORT),
                HTTP_DOWNLOADER,
                "-q -O - http://10.70.1.12:8080/ping",
                Some(0),
                Some("pong"),
            ),
            (
                "no rule naming the packet at all",
                None,
                HTTP_CLIENT,
                "-fsS http://10.70.1.12:8080/ping",
                Some(CURL_OPERATION_TIMEOUT),
                None,
            ),
            (
                "the other client, where no rule names the packet",
                None,
                HTTP_DOWNLOADER,
                "-q -O - http://10.70.1.12:8080/ping",
                Some(WGET_TIMEOUT),
                None,
            ),
            (
                "an admitted port nothing of the destination listens on",
                Some(9999),
                HTTP_CLIENT,
                "-fsS http://10.70.1.12:9999/ping",
                Some(COULD_NOT_CONNECT),
                None,
            ),
            (
                "an address no interface of the account holds",
                Some(PEER_PORT),
                HTTP_CLIENT,
                "-fsS http://10.70.9.9:8080/ping",
                None,
                None,
            ),
        ];
        for (case, admits_port, program, line, status, document) in rows {
            let rules = admits_port
                .map(|port| vec![permission("tcp", Some((port, port)), Some(SUBNET_CIDR), None)])
                .unwrap_or_default();
            let engine = two_workloads(rules, true);
            let addresses = ServedAddresses::of(&engine).expect("the engine vends the records");
            // The server the OTHER workload's container is running, published at that
            // workload's own address.
            let _listening = addresses.publish(SERVER_ADDRESS, PEER_PORT, Arc::new(Serving));
            let client = ContainerHttpClient::new(CLIENT_ADDRESS.to_string(), addresses)
                .on_network(TaskNetwork::of(&engine));
            let fetched = client.fetch(program, &words(line));
            let reported = fetched.as_ref().map(|fetched| fetched.status);
            assert_eq!(
                reported, *status,
                "case {case:?}: expected status {status:?}, got {fetched:?}"
            );
            let carried = fetched
                .as_ref()
                .and_then(|fetched| fetched.document.clone());
            assert_eq!(
                carried.as_deref(),
                *document,
                "case {case:?}: expected document {document:?}, got {carried:?}"
            );
        }
    }

    /// RULE: WHICH destination a URL addresses — the task's own metadata endpoint at the address
    /// it is served at on the port that address names, the task's own servers for the loopback
    /// inside it and its own address, and another workload for every other address.
    ///
    /// The rows span what the reading generalises over: the endpoint's address with and without
    /// its port written out, that same address on ANOTHER port (which the endpoint does not
    /// answer on, so it is read as an address no workload of this emulator holds), each form of
    /// the loopback, the task's own address, a peer's, and a host that is a name rather than an
    /// address.
    #[test]
    fn a_url_addresses_the_destination_its_host_and_port_name() {
        let (client, _listening) = client();
        let metadata_host = super::super::task_metadata_endpoint::task_metadata_host();
        let peer = "10.9.9.9".to_string();
        // (case, the URL a program named, the destination it addresses)
        let rows: &[(&str, String, Option<Destination>)] = &[
            (
                "the metadata endpoint's own address",
                format!("http://{metadata_host}/v4/t-1"),
                Some(Destination::TaskLinkLocal),
            ),
            (
                "the same address with its port written out",
                format!("http://{metadata_host}:80/v4/t-1/task"),
                Some(Destination::TaskLinkLocal),
            ),
            (
                "that address on a port the endpoint does not answer on",
                format!("http://{metadata_host}:8080/v4/t-1"),
                Some(Destination::Peer(metadata_host.clone())),
            ),
            (
                "the loopback inside the task",
                "http://localhost/ping".to_string(),
                Some(Destination::OwnTask),
            ),
            (
                "the loopback written as an address",
                "http://127.0.0.1:8080/ping".to_string(),
                Some(Destination::OwnTask),
            ),
            (
                "the task's own address",
                format!("http://{TASK_ADDRESS}/ping"),
                Some(Destination::OwnTask),
            ),
            (
                "another workload's address",
                format!("http://{peer}/ping"),
                Some(Destination::Peer(peer.clone())),
            ),
            (
                "a host that is a name rather than an address",
                "http://service.internal/ping".to_string(),
                None,
            ),
        ];
        for (case, url, expected) in rows {
            let addressed = client
                .addressed(url)
                .map(|(destination, _, _)| destination);
            assert_eq!(
                addressed, *expected,
                "case {case:?}: expected {expected:?}, got {addressed:?}"
            );
        }
    }
}
