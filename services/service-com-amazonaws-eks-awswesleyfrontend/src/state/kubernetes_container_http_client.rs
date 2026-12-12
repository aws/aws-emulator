// SPDX-License-Identifier: CC0-1.0

//! The HTTP CLIENT inside a pod's container, and where a request it makes INSIDE the cluster
//! goes.
//!
//! # The rule this module implements
//!
//! A workload reaches another workload of its own cluster by the Service in front of it: a
//! Service "is an abstract way to expose an application running on a set of Pods as a network
//! service", reachable in the cluster at the address it was allocated and by the name the
//! cluster's DNS answers with that address ([`super::kubernetes_cluster_dns`]), and traffic
//! sent there is carried to one of the pods the Service's selector names — "route service
//! traffic to pods with label keys and values matching this selector", which is the set the
//! endpoints controller publishes behind it ([`super::kubernetes_endpoints`]). So a client
//! program inside a pod that fetches `http://<service>.<namespace>.svc.<cluster domain>:<port>/`
//! is answered by the SERVER one of those pods is running ([`super::kubernetes_pod_servers`]),
//! at the port the Service's `targetPort` resolves to on that pod, and a client that fetches a
//! pod's own address reaches that pod directly.
//!
//! Which pod answers is not fixed: a Service spreads the connections it is sent across the
//! backends standing ready behind it, so consecutive requests of one program are carried to
//! consecutive backends — the behaviour a client that fetches the same Service address several
//! times observes.
//!
//! # What is real here, and what is not claimed
//!
//! NOTHING HERE OPENS A SOCKET and no name resolves because it looks like an address. A request
//! is answered in three steps, each out of state this emulator already holds:
//!
//! 1. the host is resolved through the POD's OWN resolver — the same records and the same
//!    search list the lookup client in that container answers out of
//!    ([`super::kubernetes_cluster_dns::PodDns::resolved`]), so a name a program resolves and a
//!    name it fetches cannot point at two different places — and an address written as one is
//!    itself;
//! 2. the `(address, port)` is looked up in the routes the cluster's Services hold
//!    ([`super::kubernetes_endpoints::service_routes`]), which carries the request to one of the
//!    pods standing ready behind that port;
//! 3. the answer is the one the SERVER published at that pod's address gives
//!    ([`::service_common::served_http_addresses`]), computed out of the documents that pod's
//!    own program wrote.
//!
//! An `(address, port)` nothing of the cluster is listening at is a connection that could not be
//! made, reported the way the client reports one — never a body this module invented. A request
//! written in a form the client's own reading does not perform runs nothing, like every other
//! command a container's session cannot perform.
//!
//! What a client asked for the document on its OWN STANDARD OUTPUT writes there is that
//! document's BYTES: the transfer's payload as the server answered it, with nothing added after
//! the last of them, so a document carrying no line terminator of its own is written carrying
//! none — which is what a program that pipes, captures or compares what it fetched reads
//! ([`pieces_of`], [`EnvironmentPrograms::writes_trailing_newline`]). A document written to a
//! FILE of the container instead is that file's content for the same reason.
//!
//! The command line is read by the workspace's ONE reading of these clients' invocations
//! ([`::service_common::instance_metadata_service::Invocation::read_for`]), the same one a
//! node's own metadata read, a container's health probe and an instance guest's fetch are
//! performed through — each client's own option grammar, its own exit statuses and its own
//! diagnostic wording included ([`::service_common::instance_metadata_service::HttpClient`]).
//!
//! # Bounds
//!
//! How many bytes one fetch carries into this process is the workspace's own figure for every
//! guest that fetches ([`::service_common::instance_metadata_service::MAX_FETCHED_BYTES`]): the
//! document is the serving pod's, written by a caller's own program, so what one request moves
//! is bounded there rather than by what that program wrote.

use ::std::collections::BTreeMap;
use ::std::sync::atomic::{AtomicUsize, Ordering};
use ::std::sync::Arc;

use ::service_common::instance_metadata_service::{
    pieces_of, written_out, HttpClient, Invocation, TransferOutcome, FIRST_ERROR_STATUS,
    MAX_FETCHED_BYTES,
};
use ::service_common::posix_shell_session::{
    EnvironmentPrograms, ProgramFiles, ProgramInvocation, ProgramOutcome, ProgramStreams,
};
use ::service_common::served_http_addresses::{AddressAnswer, ServedAddresses};

use super::kubernetes_cluster_dns::PodDns;
use super::kubernetes_endpoints::service_routes;
use super::kubernetes_objects::ClusterObjects;

/// The status either client exits with when it fetched what it was asked for.
const FETCHED: i32 = 0;

/// The scheme a request this client performs is made over, and the port a URL that names none
/// is made to — the default port of that scheme.
const HTTP_SCHEME: &str = "http";
const HTTP_PORT: i64 = 80;

/// The destination that names the client's own standard output rather than a file of the
/// container, which is how a program pipes what it fetched into the command after it.
const STANDARD_OUTPUT: &str = "-";

/// The document a client saves what it fetched under when neither the invocation nor the
/// address names one — the name those clients give a document served at a directory.
const DEFAULT_DOCUMENT: &str = "index.html";

/// WHAT one pod's containers can reach inside the cluster: the routes its Services hold, and
/// the register the pods' own servers are published in.
///
/// A SNAPSHOT of the routes, read off the cluster's objects while the store is held and then
/// carried to where a container's program is performed — which happens with no store of this
/// service held ([`super::kubernetes_container_run`]) — beside the register itself, which is
/// read through its own lock when a request is answered.
#[derive(Clone, Default)]
pub struct PodNetwork {
    /// Where traffic for one `(address, port)` of the cluster goes
    /// ([`service_routes`]).
    routes: BTreeMap<(String, i64), Vec<(String, i64)>>,
    /// The servers this emulator's workloads are listening with; `None` on an engine that
    /// vends no register, whose pods then reach nothing.
    addresses: Option<ServedAddresses>,
    /// What this pod RESOLVES a name through, which is its own resolver.
    dns: PodDns,
}

/// Written by hand rather than derived: the register holds no `Debug` of its own, and what is
/// diagnosable here is how many routes the cluster holds — never a workload's addresses in a
/// log line.
impl ::std::fmt::Debug for PodNetwork {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("PodNetwork")
            .field("routes", &self.routes.len())
            .field("register", &self.addresses.is_some())
            .finish()
    }
}

impl PodNetwork {
    /// What a pod of the cluster `objects` reaches, resolving names through `dns` and reading
    /// the servers published in `addresses`.
    #[must_use]
    pub fn of(objects: &ClusterObjects, dns: PodDns, addresses: Option<ServedAddresses>) -> Self {
        Self {
            routes: service_routes(objects),
            addresses,
            dns,
        }
    }

    /// The programs a container of this pod FETCHES with, installed beside the shell's own
    /// catalog ([`super::kubernetes_container_run`]).
    #[must_use]
    pub fn programs(&self) -> Box<dyn EnvironmentPrograms> {
        Box::new(ContainerHttpClient {
            network: self.clone(),
            next: Arc::new(AtomicUsize::new(0)),
        })
    }

    /// Whether a container of this pod runs the program `name`: either client, under the name
    /// `PATH` resolution would find it by.
    #[must_use]
    pub fn performs(&self, name: &str) -> bool {
        HttpClient::invoked(name).is_some()
    }

    /// The `(address, port)` on a POD that one dialled `(address, port)` of the cluster is
    /// carried to, and `None` for one no Service of the cluster routes — which is then dialled
    /// as it stands, because a client may address a pod directly.
    ///
    /// `connection` is which connection of this program's it is, so consecutive requests to one
    /// Service address are carried to consecutive backends, the way a Service spreads the
    /// connections it is sent.
    fn routed(&self, address: &str, port: i64, connection: usize) -> Option<(String, i64)> {
        let behind = self.routes.get(&(address.to_ascii_lowercase(), port))?;
        if behind.is_empty() {
            return None;
        }
        behind.get(connection % behind.len()).cloned()
    }
}

/// The HTTP client of ONE container's session: the requests that container's program makes to
/// the Services and the pods of its own cluster.
///
/// Built per container run and shared with the session performing it; the only state of its own
/// is which connection the next request is, which is what spreads a Service's connections.
#[derive(Debug)]
struct ContainerHttpClient {
    network: PodNetwork,
    /// How many requests this container's program has made, which decides the backend the next
    /// one is carried to ([`PodNetwork::routed`]).
    next: Arc<AtomicUsize>,
}

impl EnvironmentPrograms for ContainerHttpClient {
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        let fetched = self.fetched(name, arguments, files)?;
        Some(ProgramOutcome {
            status: fetched.status,
            output: fetched.output,
        })
    }

    fn run_invocation(
        &self,
        invocation: &ProgramInvocation<'_>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        self.fetched(invocation.name, invocation.arguments, files)
    }

    /// What either client writes to its own standard output is the BYTES of the transfer —
    /// the document it fetched, and the format it was asked to write once the transfer is
    /// over — so nothing is added after the last of them
    /// ([`EnvironmentPrograms::writes_trailing_newline`]): a document carrying no line
    /// terminator of its own is written carrying none, and the command written after it
    /// continues on the same line. Those bytes are stated as the pieces they split into on a
    /// line terminator ([`pieces_of`]), so a document that DOES end with one still ends
    /// with it.
    ///
    /// Every other program — another catalog's, and a form of these two this catalog's own
    /// reading does not perform — writes whatever the catalog that performs it writes.
    fn writes_trailing_newline(&self, name: &str, arguments: &[String]) -> bool {
        let Some(client) = HttpClient::invoked(name) else {
            return true;
        };
        Invocation::read_for(client, arguments).is_none()
    }
}

impl ContainerHttpClient {
    /// What one invocation of either client answers — `None` for one this container performs
    /// nothing of: a program that is neither client, a form the clients' own reading does not
    /// read, or a scheme no request of theirs is made over.
    fn fetched(
        &self,
        program: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        let client = HttpClient::invoked(program)?;
        // The command line, read by the workspace's one reading of these clients' invocations
        // — each client's own option grammar included; a form it does not read performs nothing.
        let invocation = Invocation::read_for(client, arguments)?;
        let request = Request::read(&invocation.url)?;
        // WHERE the request goes: the address the pod's own resolver answers the host with, and
        // then the pod the cluster's Services carry that address to. A host the resolver
        // answers with no address at all is a name the client could not resolve, which is a
        // failure of its own rather than a request it made.
        let Some(dialled) = self.dialled(&request) else {
            return Some(could_not_resolve(&invocation, &request, client));
        };
        let connection = self.next.fetch_add(1, Ordering::Relaxed);
        let (address, port) = self
            .network
            .routed(&dialled.0, dialled.1, connection)
            .unwrap_or(dialled);
        let answered = self.network.addresses.as_ref().and_then(|addresses| {
            addresses.serve(
                &address,
                i32::try_from(port).unwrap_or_default(),
                &invocation.method,
                &request.path,
            )
        });
        Some(answer_of(&invocation, &request, client, answered, files))
    }

    /// The `(address, port)` one request is carried to before the Services are asked: the
    /// address the pod's resolver answers the host with — an address written as one is itself —
    /// and the port the URL names.
    fn dialled(&self, request: &Request) -> Option<(String, i64)> {
        if request.host.parse::<::std::net::IpAddr>().is_ok() {
            return Some((request.host.clone(), request.port));
        }
        let resolved = self.network.dns.resolved(&request.host);
        resolved
            .first()
            .map(|address| (address.clone(), request.port))
    }
}

/// WHERE one request goes, as its address states it.
#[derive(Debug)]
struct Request {
    /// The host as the invocation wrote it, which is what the client names in its own
    /// diagnostic.
    host: String,
    /// The port the request is made to.
    port: i64,
    /// The path it asks for, with the query it carries.
    path: String,
}

impl Request {
    /// The request `url` states, or `None` when it names nothing this client makes a request
    /// to: a scheme it does not fetch over, or an address that is no host at all.
    ///
    /// The address is read by the `http` crate's own URI type — the maintained parser this
    /// workspace reads a request line with — rather than by anything written here, so the query
    /// travels with the path and an address written with no scheme is fetched over the one a
    /// client assumes for it.
    fn read(url: &str) -> Option<Self> {
        let written = if url.contains("://") {
            url.to_string()
        } else {
            format!("{HTTP_SCHEME}://{url}")
        };
        let parsed = ::http::Uri::try_from(written.as_str()).ok()?;
        if parsed.scheme_str() != Some(HTTP_SCHEME) {
            return None;
        }
        let host = parsed
            .host()?
            .trim_matches(|bracket| bracket == '[' || bracket == ']');
        Some(Self {
            host: host.to_string(),
            port: parsed.port_u16().map_or(HTTP_PORT, i64::from),
            path: parsed
                .path_and_query()
                .map_or_else(|| "/".to_string(), |path| path.as_str().to_string()),
        })
    }

    /// The name a client saves what it fetched under when nothing named one: the last segment
    /// of the path it asked for, else the name those clients give a document served at a
    /// directory.
    fn saved_as(&self) -> String {
        self.path
            .split(['?', '#'])
            .next()
            .unwrap_or(&self.path)
            .rsplit('/')
            .find(|segment| !segment.is_empty())
            .unwrap_or(DEFAULT_DOCUMENT)
            .to_string()
    }
}

/// What the client answers for the response `answered`: the document where the invocation
/// writes it, the format it was asked to write, and the status it exits with.
///
/// `None` is a request that was never answered — nothing of the cluster is listening at the
/// `(address, port)` it was carried to — which is the connection each client reports it could
/// not make.
fn answer_of(
    invocation: &Invocation,
    request: &Request,
    client: HttpClient,
    answered: Option<AddressAnswer>,
    files: &mut dyn ProgramFiles,
) -> ProgramStreams {
    let Some(answered) = answered else {
        let status = client.could_not_connect();
        return ProgramStreams {
            status,
            output: written_output(invocation, &TransferOutcome::default(), ""),
            errors: diagnostic(
                invocation,
                client,
                status,
                &format!(
                    "Failed to connect to {} port {}: Connection refused",
                    request.host, request.port
                ),
            ),
        };
    };
    let outcome = TransferOutcome {
        status: Some(answered.status),
        size: answered.body.len(),
        content_type: answered.content_type.clone(),
    };
    if answered.body.len() > MAX_FETCHED_BYTES {
        let status = client.write_error();
        return ProgramStreams {
            status,
            output: written_output(invocation, &outcome, ""),
            errors: diagnostic(
                invocation,
                client,
                status,
                &format!("{} bytes is more than this emulator carries", outcome.size),
            ),
        };
    }
    // An error response is a failure of the client's own only where that client reports one as
    // such: the downloader always does, and `curl` only when it was asked to (`-f`/`--fail`),
    // which is what the shared reading of each invocation carries. Such a request writes no
    // document.
    if answered.status >= FIRST_ERROR_STATUS && invocation.fail {
        let status = client.http_returned_error();
        return ProgramStreams {
            status,
            output: written_output(invocation, &outcome, ""),
            errors: diagnostic(
                invocation,
                client,
                status,
                &format!("The requested URL returned error: {}", answered.status),
            ),
        };
    }
    // The one invocation that asks only whether the document is THERE writes none of it.
    if invocation.spider {
        return ProgramStreams {
            status: FETCHED,
            output: written_output(invocation, &outcome, ""),
            errors: Vec::new(),
        };
    }
    let body = String::from_utf8_lossy(&answered.body).into_owned();
    // What reaches the client's own standard output, as the BYTES it writes there.
    let mut written = String::new();
    let mut errors: Vec<String> = Vec::new();
    let mut status = FETCHED;
    match written_at(invocation, request) {
        // What was fetched goes in that file, so the client's own output carries nothing of
        // it; a path the container's tree will not take is the client's own write failure.
        Some(path) => {
            if !files.write(&path, &body) {
                status = client.write_error();
                errors = diagnostic(
                    invocation,
                    client,
                    status,
                    &format!("Failure writing output to {path}"),
                );
            }
        }
        // The document itself, byte for byte: a client asked for it on its own output writes
        // what the server answered and nothing else.
        None => written.push_str(&body),
    }
    ProgramStreams {
        status,
        output: written_output(invocation, &outcome, &written),
        errors,
    }
}

/// Where what was fetched is WRITTEN inside the container, and `None` for an invocation that
/// writes it to the client's own output.
///
/// The two clients differ in what they do when an invocation names NOTHING, and the shared
/// reading carries that difference: `curl` writes the document to its own output unless it was
/// told to save it, while the downloader SAVES it under the address's own name — which is what
/// [`Invocation::remote_name`] states for either of them.
fn written_at(invocation: &Invocation, request: &Request) -> Option<String> {
    if let Some(named) = invocation.output.as_deref() {
        return (named != STANDARD_OUTPUT).then(|| named.to_string());
    }
    invocation.remote_name.then(|| request.saved_as())
}

/// What one invocation writes on its own standard output: the bytes `written` carries — the
/// document, where that is where it goes — and after them the format the invocation asked the
/// client to write once the transfer is over, which is nothing for one that asked for no
/// format.
///
/// The format comes AFTER the transfer, which for a client writing both to its own output means
/// on the line the served bytes ENDED on: the document is written as the server answered it, so
/// a script that asked for the response code beside a document carrying no line terminator
/// reads the two out of one line — the same reading the workspace's clients give it elsewhere
/// ([`written_out`]).
fn written_output(
    invocation: &Invocation,
    outcome: &TransferOutcome,
    written: &str,
) -> Vec<String> {
    let mut text = written.to_string();
    if let Some(format) = invocation.write_out.as_deref() {
        text.push_str(&written_out(format, outcome));
    }
    pieces_of(&text)
}

/// What a client answers for a host the pod's own resolver answered with no address: the
/// status it exits with for a name it could not resolve, and the diagnostic it writes for one.
fn could_not_resolve(
    invocation: &Invocation,
    request: &Request,
    client: HttpClient,
) -> ProgramStreams {
    let status = client.could_not_resolve();
    ProgramStreams {
        status,
        output: written_output(invocation, &TransferOutcome::default(), ""),
        errors: diagnostic(
            invocation,
            client,
            status,
            &format!("Could not resolve host: {}", request.host),
        ),
    }
}

/// The client's own diagnostic line, which it writes unless it was asked to say nothing —
/// worded as that client words one ([`HttpClient::diagnostic`]).
fn diagnostic(
    invocation: &Invocation,
    client: HttpClient,
    status: i32,
    said: &str,
) -> Vec<String> {
    if invocation.silent {
        return Vec::new();
    }
    vec![client.diagnostic(status, said)]
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::service_common::posix_shell_session::{OutputLimits, SessionConfig, ShellSession};
    use ::service_common::served_http_addresses::ServesHttp;

    use super::super::kubernetes_container_run::written_bytes;

    /// The address and port a pod of the rows below is listening at, and the path its server
    /// answers the document at.
    const ADDRESS: &str = "10.0.4.11";
    const PORT: i32 = 8080;
    const PATH: &str = "/index.html";

    /// Where a row that asks the client to SAVE what it fetched has it saved.
    const SAVED_AT: &str = "/tmp/fetched";

    /// How much of what the client wrote the session keeps, which is far above any document a
    /// row below serves.
    fn config() -> SessionConfig {
        SessionConfig {
            output: Some(OutputLimits {
                lines: 64,
                line_bytes: 4 * 1024,
            }),
            ..SessionConfig::default()
        }
    }

    /// The server one pod of the rows below is listening with: it answers [`PATH`] with the
    /// document the row serves, and nothing for any other path.
    #[derive(Debug)]
    struct Serving {
        document: &'static str,
    }

    impl ServesHttp for Serving {
        fn serve(&self, _method: &str, path: &str) -> Option<AddressAnswer> {
            (path == PATH).then(|| AddressAnswer {
                status: 200,
                content_type: Some("text/plain".to_string()),
                body: self.document.as_bytes().to_vec(),
            })
        }
    }

    /// What one command of a container run against a pod serving `document` wrote on its own
    /// standard output, and the files its container's tree holds afterwards.
    ///
    /// The bytes are read the way the kubelet reads what a container's program wrote
    /// ([`written_bytes`]), so a row asserts the bytes a client of that container really
    /// carries rather than the lines the session kept.
    fn ran(document: &'static str, line: &str) -> (i32, String, Vec<(String, String)>) {
        let engine = ::engine::InMemoryEngine::new();
        let addresses =
            ServedAddresses::of(&engine).expect("the shared engine vends the register");
        let _listening = addresses.publish(ADDRESS, PORT, Arc::new(Serving { document }));
        let network = PodNetwork {
            routes: BTreeMap::new(),
            addresses: Some(addresses),
            dns: PodDns::default(),
        };
        let mut session = ShellSession::new(BTreeMap::new(), config())
            .with_file_utilities()
            .with_environment_programs(network.programs());
        let status = session.run(line);
        let written = written_bytes(session.output(), session.output_ends_with_newline());
        let held = session
            .tree_files()
            .into_iter()
            .map(|(path, contents)| (path.to_string(), contents.to_string()))
            .collect();
        (
            status,
            String::from_utf8_lossy(&written).into_owned(),
            held,
        )
    }

    /// The address every row fetches.
    fn url() -> String {
        format!("http://{ADDRESS}:{PORT}{PATH}")
    }

    /// RULE: a client that writes the document it fetched to its own standard output writes
    /// exactly the bytes the server answered — nothing is added after the last of them — so a
    /// document carrying no line terminator is written carrying none.
    ///
    /// The rows span what the rule generalises over: a document ending with a terminator and
    /// one ending with none, one line and several, a document whose last line is blank, a
    /// one-byte document and an empty one — and each of them through BOTH clients a container
    /// of this emulator fetches with.
    #[test]
    fn a_fetched_document_reaches_standard_output_byte_for_byte() {
        // The two clients, each asked for the document on its own standard output in that
        // client's own spelling.
        let clients: &[(&str, &str)] = &[
            ("the downloader asked for standard output", "wget -q -O- {url}"),
            ("the transfer client, which writes it there by default", "curl -s {url}"),
        ];
        let documents: &[(&str, &str)] = &[
            ("a document carrying no line terminator", "payload backend-one"),
            ("a document ending with a line terminator", "payload backend-one\n"),
            ("several lines, the last carrying no terminator", "first\nsecond\nthird"),
            ("several lines, the last ending with one", "first\nsecond\nthird\n"),
            ("a document whose last line is blank", "first\n\n"),
            ("a document of one byte", "x"),
            ("an empty document", ""),
        ];
        for (client, invocation) in clients {
            for (document, served) in documents {
                let case = format!("{client}, {document}");
                let line = invocation.replace("{url}", &url());
                let (status, written, _held) = ran(served, &line);
                assert_eq!(
                    status, 0,
                    "case {case:?}: expected the fetch to succeed, got the status {status}"
                );
                assert_eq!(
                    &written, served,
                    "case {case:?}: expected the bytes {served:?}, got {written:?}"
                );
            }
        }
    }

    /// RULE: where the document goes is what the invocation named — a client asked to SAVE it
    /// writes it into that file byte for byte and writes none of it on its own output, and the
    /// format an invocation asks for once the transfer is over continues on the line the
    /// document's bytes ended on.
    #[test]
    fn a_saved_document_and_a_write_out_format_carry_the_same_bytes() {
        let document = "payload backend-one";
        let terminated = "payload backend-one\n";
        // Each row: the command, the bytes it writes on its own standard output, and what the
        // container's tree holds at the path the row saved to.
        let rows: &[(&str, String, String, Option<&str>)] = &[
            (
                "the downloader saving it under the name it was given",
                format!("wget -q -O {SAVED_AT} {}", url()),
                String::new(),
                Some(document),
            ),
            (
                "the transfer client saving it under the name it was given",
                format!("curl -s -o {SAVED_AT} {}", url()),
                String::new(),
                Some(document),
            ),
            (
                "the response code written after a document carrying no terminator",
                format!("curl -s -w '%{{http_code}}' {}", url()),
                format!("{document}200"),
                None,
            ),
            (
                "the response code written on its own line",
                format!("curl -s -w '\\n%{{http_code}}\\n' {}", url()),
                format!("{document}\n200\n"),
                None,
            ),
            (
                "the response code for a document the client saved instead",
                format!("curl -s -o {SAVED_AT} -w '%{{http_code}}' {}", url()),
                "200".to_string(),
                Some(document),
            ),
        ];
        for (case, line, expected, saved) in rows {
            let (status, written, held) = ran(document, line);
            assert_eq!(
                status, 0,
                "case {case:?}: expected the fetch to succeed, got the status {status}"
            );
            assert_eq!(
                &written, expected,
                "case {case:?}: expected the bytes {expected:?} on standard output, got \
                 {written:?}"
            );
            let kept = held
                .iter()
                .find(|(path, _)| path == SAVED_AT)
                .map(|(_, contents)| contents.as_str());
            assert_eq!(
                kept, *saved,
                "case {case:?}: expected the file to hold {saved:?}, got {kept:?}"
            );
        }
        // A document that DOES end with a terminator is saved with it, which is the same
        // reading of the transfer's bytes on the other destination.
        let (_, _, held) = ran(
            terminated,
            &format!("wget -q -O {SAVED_AT} {}", url()),
        );
        let kept = held
            .iter()
            .find(|(path, _)| path == SAVED_AT)
            .map(|(_, contents)| contents.as_str());
        assert_eq!(
            kept,
            Some(terminated),
            "case \"a saved document ending with a terminator\": expected it kept whole, got \
             {kept:?}"
        );
    }
}
