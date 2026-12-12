// SPDX-License-Identifier: CC0-1.0

//! The INSTANCE METADATA SERVICE one emulated node publishes to the programs running inside
//! it, and the HTTP client those programs read it with.
//!
//! # Why a node needs one
//!
//! A node's own facts are published TO it, at a link-local address only that node can reach,
//! and a program inside it is how they are read: "this document can be found by running the
//! following command from the instance", followed by a `curl` of that address, is how Amazon
//! ECS's `RegisterContainerInstance` documents obtaining the identity document an agent
//! registers with, and the same address publishes the instance's id, its type, its addresses
//! and the zone it is in. A node with no metadata service has no way to answer "which machine
//! am I", so every program inside it — a container agent, a cloud-init script, an Amazon EMR
//! bootstrap action — is stuck.
//!
//! Two kinds of node in this emulator publish one: an Amazon EC2 instance's guest, and a node
//! of an Amazon EMR cluster. WHAT each publishes is its own service's fact
//! ([`PublishedInstanceMetadata`], implemented by the service that holds the node); the wire —
//! the address, the session token a request presents, the STATUS each request is answered with
//! ([`METADATA_OK`] and the refusals beside it), the client's options and the statuses it exits
//! with — is the same for both and is therefore stated HERE rather than once per service.
//!
//! # What a program reads back
//!
//! A program reads the document the service served, and it reads the STATUS the service
//! answered through the format the client was asked to write once the transfer was over
//! (`-w '%{http_code}'`, [`written_out`]) — which is how a script observes the enforcement
//! boundary of this service rather than guessing it from an empty body: a read made without the
//! session token on a node that requires one is answered [`METADATA_UNAUTHORIZED`], a token
//! request stating a lifetime outside the range the service issues a token for is answered
//! [`METADATA_BAD_REQUEST`], and a path the node publishes nothing at is answered
//! [`METADATA_NOT_FOUND`]. The client's own exit status is not that status: a transfer it made
//! is a success however the service answered it, unless it was asked to report an HTTP error as
//! a failure ([`HTTP_RETURNED_ERROR`]).
//!
//! # No network, no host
//!
//! The client below is a PROGRAM OF THE NODE, performed by the same bounded, in-process shell
//! session the node's own programs run in ([`crate::posix_shell_session`]): it opens no socket,
//! resolves no name and reads no host path. NOTHING HERE DIALS ANYTHING — the emulator SERVES
//! this address to its own node — which is why the address is held as its four octets
//! ([`METADATA_ADDRESS_OCTETS`]) and the only thing it is ever used for is comparing the HOST
//! of a URL a program named. An invocation naming any other address is one this client performs
//! nothing of, which the session reports as a command it could not run, because such a node has
//! no network to reach one over.

use ::std::fmt::Debug;

use crate::posix_shell_session::{EnvironmentPrograms, ProgramFiles, ProgramOutcome};

/// The link-local address a node's metadata service is published at, as its four octets: an
/// address in the IPv4 link-local space (RFC 3927), which is where every documented metadata
/// read of a node is addressed.
///
/// Held as octets rather than as text because nothing here DIALS it — this emulator serves it
/// to its own node — and because the one use it has is the host comparison in
/// [`metadata_path`].
pub const METADATA_ADDRESS_OCTETS: [u8; 4] = [169, 254, 169, 254];

/// That address as the HOST of a URL, which is the form a program's URL carries it in.
#[must_use]
pub fn metadata_address() -> String {
    ::std::net::Ipv4Addr::from(METADATA_ADDRESS_OCTETS).to_string()
}

/// The program of the node that reads it: the HTTP client every AWS document spells a metadata
/// read with.
pub const METADATA_CLIENT: &str = "curl";

/// The path a session token is asked for, which is the one PUT the metadata service takes
/// (IMDSv2).
pub const METADATA_TOKEN_PATH: &str = "/latest/api/token";

/// The header a PUT asking for a session token states its lifetime in, which that request has
/// to carry.
pub const METADATA_TOKEN_TTL_HEADER: &str = "x-aws-ec2-metadata-token-ttl-seconds";

/// The header a request presents a session token in.
pub const METADATA_TOKEN_HEADER: &str = "x-aws-ec2-metadata-token";

/// The prefix of every metadata path that publishes a node FACT.
pub const METADATA_PREFIX: &str = "/latest/meta-data";

/// The status the client exits with when it could not connect to the address at all
/// (`CURLE_COULDNT_CONNECT`), which is what a node whose metadata endpoint is turned off
/// answers: there is nothing listening for it.
pub const COULD_NOT_CONNECT: i32 = 7;

/// The status it exits with when the transfer ran out of the time it was allowed
/// (`CURLE_OPERATION_TIMEDOUT`, "28  Operation timeout" in the curl manual's exit codes), which
/// is what a client answers for packets NOTHING CARRIED: no refusal came back, so the attempt
/// ends at the deadline the caller gave it (`-m`/`--max-time`) rather than at an answer. It is
/// the one outcome that tells a dropped packet from a refused connection
/// ([`COULD_NOT_CONNECT`]), which is the difference a probe of a network path is written to
/// find.
pub const OPERATION_TIMED_OUT: i32 = 28;

/// The status it exits with for a response it reports as an error
/// (`CURLE_HTTP_RETURNED_ERROR`), which the client answers only when it was asked to fail on
/// one (`-f`): a path the metadata service publishes nothing at, and a request it will not
/// answer without a session token. Asked for nothing, the client reports a status of success
/// and writes no body, since the body of such a response is the service's own error page,
/// which this metadata service publishes none of.
pub const HTTP_RETURNED_ERROR: i32 = 22;

/// The status it exits with when it could not write the file it was told to write
/// (`CURLE_WRITE_ERROR`).
pub const WRITE_ERROR: i32 = 23;

/// How many bytes one session token is minted out of.
const TOKEN_BYTES: usize = 32;

/// The statuses a node's metadata service ANSWERS a request with, which is what a client asked
/// to report the response code reports and what `-f`/`--fail` decides on. They are the ones the
/// Amazon EC2 User Guide publishes for the service ("Instance metadata and user data", the
/// error codes a metadata request is answered with):
///
/// * the request was served;
/// * a token request that did not state the lifetime it asks for is a bad request;
/// * a read that presented no valid session token where the node requires one is unauthorized;
/// * a path the service publishes nothing at is not found;
/// * a method the addressed path does not take is not allowed;
/// * a request this process could not complete at all — a session token it could not mint —
///   leaves the service unable to serve it.
const SERVED: u16 = 200;
const BAD_REQUEST: u16 = 400;
const UNAUTHORIZED: u16 = 401;
const NOT_FOUND: u16 = 404;
const METHOD_NOT_ALLOWED: u16 = 405;
const SERVICE_UNAVAILABLE: u16 = 503;

/// The lowest status that is an error of the request or of the service, which is the class
/// `-f`/`--fail` reports as the client's own failure rather than serving.
///
/// Read by every client of this reading, so two of them cannot disagree about which statuses
/// that flag reports ([`crate::posix_shell_session`]'s sessions each have one).
pub const FIRST_ERROR_STATUS: u16 = 400;

/// The media type the metadata service serves every value as, which is what a client asked for
/// the media type of the answer reports.
const SERVED_MEDIA_TYPE: &str = "text/plain";

/// The method a read is made with, and the one a session token is asked for with.
const GET_METHOD: &str = "GET";
const PUT_METHOD: &str = "PUT";

/// The lifetimes a token request may state, in seconds: the header's value is "the lifetime of
/// the token, in seconds. The maximum is 21,600 seconds (6 hours)", and the shortest one a
/// token is issued for is one second — so a request stating a lifetime outside that range is a
/// request the service will not answer with a token.
pub const SHORTEST_TOKEN_LIFETIME: i64 = 1;
pub const LONGEST_TOKEN_LIFETIME: i64 = 21_600;

/// What ONE node's metadata service publishes, which is the service holding that node's own
/// fact.
///
/// The implementation answers out of the STORED node and nothing else: no value is echoed from
/// a request, and a path whose value the node has none of is answered by nothing, which the
/// client reports as the metadata service's own `404` rather than as an invented value.
pub trait PublishedInstanceMetadata: Debug + Send + Sync {
    /// The value this node's metadata service publishes at `path`, as the lines it answers
    /// with, and `None` for a path it publishes nothing at.
    fn published(&self, path: &str) -> Option<Vec<String>>;

    /// Whether anything answers at the address at all: "indicates whether the HTTP metadata
    /// endpoint on your instances is enabled or disabled"
    /// (`InstanceMetadataOptionsResponse$HttpEndpoint`). A node whose launch turned it off
    /// answers nothing, which is [`COULD_NOT_CONNECT`].
    fn endpoint_enabled(&self) -> bool {
        true
    }

    /// Whether a read has to present the session token: "if the state is `required`, you must
    /// send a session token with any instance metadata retrieval requests"
    /// (`InstanceMetadataOptionsResponse$HttpTokens`).
    fn token_required(&self) -> bool {
        true
    }
}

/// The metadata CLIENT of one node's session: the program [`METADATA_CLIENT`] names, answering
/// out of what `published` publishes.
///
/// Holds the node's own facts and the token of the session they are read in, and nothing
/// else — no store guard, no engine and no host handle is reachable from a program.
#[derive(Debug)]
pub struct MetadataClient {
    /// What this node's metadata service publishes.
    published: Box<dyn PublishedInstanceMetadata>,
    /// The session token this run of the node's metadata service issues, minted once for the
    /// session so a program that asks for one and then presents it is answered, and a program
    /// presenting anything else is not. `None` when this process could not mint one, in which
    /// case the service issues no token and answers no request that needs one.
    token: Option<String>,
}

/// The metadata client of a node publishing `published`, for a session that runs a program of
/// that node.
#[must_use]
pub fn metadata_client(published: Box<dyn PublishedInstanceMetadata>) -> Box<dyn EnvironmentPrograms>
{
    Box::new(MetadataClient {
        published,
        token: minted_token(),
    })
}

/// One session token: random bytes from the OS CSPRNG, base64 as the metadata service publishes
/// a token. Nothing derives it from the node — a token is a credential of the session, not a
/// fact of the node — and `None` is a token that was not minted at all rather than a
/// predictable one.
fn minted_token() -> Option<String> {
    let mut bytes = [0_u8; TOKEN_BYTES];
    ::aws_lc_rs::rand::fill(&mut bytes).ok()?;
    Some(::aws_smithy_types::base64::encode(bytes))
}

impl EnvironmentPrograms for MetadataClient {
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        match name {
            METADATA_CLIENT => self.fetch(arguments, files),
            // Every other program is one this node does not have installed.
            _ => None,
        }
    }
}

/// What a node's metadata service ANSWERED one request: the status it answered with, and the
/// lines it serves for one it served.
///
/// Carries NO debug form: the value a read is answered with is the node's own session token or
/// the credentials of the role it runs as, so there is no formatting of this type for one to
/// reach a log through.
struct Answer {
    /// The status, and `None` for a request nothing answered at all — a node whose metadata
    /// endpoint is turned off, which is a connection the client could not make.
    status: Option<u16>,
    /// The value the service serves, which is empty for every status but [`SERVED`]: the body
    /// of such a response is the service's own error page, which this metadata service
    /// publishes none of.
    body: Vec<String>,
}

impl Answer {
    /// The service serving `body`.
    fn served(body: Vec<String>) -> Self {
        Self {
            status: Some(SERVED),
            body,
        }
    }

    /// The service answering `status` and no document.
    fn refused(status: u16) -> Self {
        Self {
            status: Some(status),
            body: Vec::new(),
        }
    }
}

impl MetadataClient {
    /// Perform one invocation of the client: `None` for an invocation naming anything but this
    /// node's metadata service, or written in a form the client does not perform.
    ///
    /// What the client WRITES is the document the service served, in the file `-o` named or on
    /// the program's own output, and after it the format `-w` asked for — which is how a script
    /// reads the STATUS the service answered ([`written_out`]) beside the document. The status
    /// the program exits with is the client's own: a transfer it made is a success however the
    /// service answered it, unless the invocation asked for an HTTP error to be reported as a
    /// failure (`-f`).
    fn fetch(&self, arguments: &[String], files: &mut dyn ProgramFiles) -> Option<ProgramOutcome> {
        let invocation = Invocation::read(arguments)?;
        let path = metadata_path(&invocation.url)?;
        if !self.published.endpoint_enabled() {
            // Nothing is listening at the address on such a node, so no request was answered at
            // all: the client reports a connection it could not make, and a format it was asked
            // to write reports the code of a transfer that never happened.
            return Some(reported(
                &invocation,
                &Answer {
                    status: None,
                    body: Vec::new(),
                },
                COULD_NOT_CONNECT,
                files,
            ));
        }
        let answered = self.answer(&invocation, &path);
        // `curl` reports an HTTP error as a failure only when it was asked to (`-f`/`--fail`),
        // in which case the document is not served at all; otherwise the request is over with a
        // status of success and the service's answer reported as it stands.
        let failing = invocation.fail
            && answered
                .status
                .is_some_and(|status| status >= FIRST_ERROR_STATUS);
        if failing {
            return Some(reported(
                &invocation,
                &Answer {
                    status: answered.status,
                    body: Vec::new(),
                },
                HTTP_RETURNED_ERROR,
                files,
            ));
        }
        Some(reported(&invocation, &answered, 0, files))
    }

    /// What the metadata service answers `invocation` for `path`: the value it publishes there,
    /// or the status it answers a request it will not serve — a path it publishes nothing at, a
    /// method that path does not take, a token request stating a lifetime it issues none for, or
    /// a read without the session token this node requires.
    fn answer(&self, invocation: &Invocation, path: &str) -> Answer {
        if invocation.method == PUT_METHOD {
            // The token path is the one path a PUT addresses; every other path takes reads
            // alone.
            if path != METADATA_TOKEN_PATH {
                return Answer::refused(METHOD_NOT_ALLOWED);
            }
            // A token request states how long the token is to be good for, and one that states
            // none — or a lifetime outside the range the service issues a token for
            // ([`LONGEST_TOKEN_LIFETIME`]) — is a request the service will not answer.
            let stated = invocation
                .header(METADATA_TOKEN_TTL_HEADER)
                .and_then(|stated| stated.trim().parse::<i64>().ok());
            if stated.is_none_or(|lifetime| {
                !(SHORTEST_TOKEN_LIFETIME..=LONGEST_TOKEN_LIFETIME).contains(&lifetime)
            }) {
                return Answer::refused(BAD_REQUEST);
            }
            return match self.token.clone() {
                Some(token) => Answer::served(vec![token]),
                // This process could not mint one, so the service issues no token: the request
                // is one it could not complete rather than one it answered with a token.
                None => Answer::refused(SERVICE_UNAVAILABLE),
            };
        }
        // A read of the token path is the method that path does not take, and so is every
        // method but a read of a path that publishes a value.
        if invocation.method != GET_METHOD || path == METADATA_TOKEN_PATH {
            return Answer::refused(METHOD_NOT_ALLOWED);
        }
        if self.published.token_required() {
            // "If the state is `required`, you must send a session token with any instance
            // metadata retrieval requests": the read presents the token this service ISSUED,
            // and a process that could not mint one has issued none — so there is no token
            // such a read could be presenting and the service cannot serve it, which is what
            // its own token request answers too. Nothing is served by comparing a presented
            // credential against a token that does not exist.
            let Some(issued) = self.token.as_deref() else {
                return Answer::refused(SERVICE_UNAVAILABLE);
            };
            if invocation.header(METADATA_TOKEN_HEADER).as_deref() != Some(issued) {
                return Answer::refused(UNAUTHORIZED);
            }
        }
        match self.published.published(path) {
            Some(body) => Answer::served(body),
            None => Answer::refused(NOT_FOUND),
        }
    }
}

/// What the client ANSWERS for the response `answered`: the document where the invocation writes
/// it, the format it asked the client to write once the transfer was over, and the status it
/// exits with — `status` unless the document could not be written where it was to go.
///
/// The ONE place this client reports a transfer, so what it writes out and where it puts the
/// document cannot disagree about which response they belong to.
fn reported(
    invocation: &Invocation,
    answered: &Answer,
    status: i32,
    files: &mut dyn ProgramFiles,
) -> ProgramOutcome {
    let mut output: Vec<String> = Vec::new();
    let mut status = status;
    let body: String = answered
        .body
        .iter()
        .map(|line| format!("{line}\n"))
        .collect();
    // The response's own HEADERS, for an invocation that asked for them: before the document on
    // the client's own output (`-i`), or in the file `-D` named instead. A request nothing
    // answered at all has no headers to write, which is what a connection that was never made
    // leaves ([`response_header_lines`] is written from a response).
    if let Some(answered_status) = answered.status {
        let headers = response_header_lines(
            answered_status,
            (answered_status == SERVED).then_some(SERVED_MEDIA_TYPE),
            body.len(),
            ::std::time::SystemTime::now(),
        );
        match invocation.dump_header.as_deref() {
            Some(STANDARD_OUTPUT_OPERAND) => output.extend(headers),
            Some(written) => {
                let block: String = headers.iter().map(|line| format!("{line}\n")).collect();
                if !files.write(written, &block) && status == 0 {
                    status = WRITE_ERROR;
                }
            }
            None if invocation.include_headers => output.extend(headers),
            None => {}
        }
    }
    match invocation.output.as_deref() {
        // `-o PATH` writes the answer to the node's own storage instead of its output, so the
        // client's own output carries nothing of it; a path the tree will not take is the
        // client's own write failure — which is the client's status only where the transfer
        // itself left it none, since a connection that was never made is what such a client
        // reports first.
        Some(written) => {
            if !files.write(written, &body) && status == 0 {
                status = WRITE_ERROR;
            }
        }
        None => output.extend(answered.body.iter().cloned()),
    }
    // "-w, --write-out <format>  Make curl display information on stdout after a completed
    // transfer": the variables that format names are what this request came to
    // ([`written_out`]), which is where a script reads the response code the service answered.
    if let Some(format) = &invocation.write_out {
        let mut written = lines_of(&written_out(
            format,
            &TransferOutcome {
                status: answered.status,
                size: body.len(),
                content_type: answered
                    .status
                    .filter(|status| *status == SERVED)
                    .map(|_| SERVED_MEDIA_TYPE.to_string()),
            },
        ))
        .into_iter();
        // AFTER the transfer, which for a client writing both to its own output means on the
        // line the served bytes ENDED on: this metadata service terminates a value with no line
        // break of its own, so a script that asked for the response code beside the value reads
        // the two out of one line, as it does on an instance. A client that wrote the document
        // somewhere else (`-o`) has written nothing to its output yet, so the format starts it.
        if let Some(first) = written.next() {
            match output.last_mut() {
                Some(last) => last.push_str(&first),
                None => output.push(first),
            }
        }
        output.extend(written);
    }
    ProgramOutcome { status, output }
}

/// The lines `written` carries, as a session takes a program's output line by line: a text
/// ending in a line break describes no line after the break, and a text with no break at all is
/// still the one line it wrote.
///
/// The ONE reading of a client's written text this workspace has, beside [`written_out`] whose
/// answer it most often takes, so every guest's client reports what it wrote the same way.
#[must_use]
pub fn lines_of(written: &str) -> Vec<String> {
    let mut lines: Vec<String> = written.split('\n').map(str::to_string).collect();
    if lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

/// The same text as the PIECES a session writes BYTES in: what it splits into on a line
/// terminator, so the bytes the session writes — the pieces joined by that terminator, with
/// nothing after the last — are those bytes exactly, whether or not they end with one.
///
/// The complement of [`lines_of`], and here for the same reason: a program whose output is the
/// bytes it was asked to produce rather than lines of text states what it wrote this way and
/// reports that it ends it with no terminator
/// (`crate::posix_shell_session::EnvironmentPrograms::writes_trailing_newline`), so every
/// guest's client that hands a payload to its own standard output hands over the same bytes.
///
/// A program that wrote NOTHING there writes no piece at all, which is not the same as one that
/// wrote an empty line.
#[must_use]
pub fn pieces_of(written: &str) -> Vec<String> {
    if written.is_empty() {
        return Vec::new();
    }
    written.split('\n').map(str::to_string).collect()
}

/// The protocol version a response of this emulator is answered over, which is what the status
/// line of a header block names.
const HTTP_VERSION: &str = "HTTP/1.1";

/// The form the `Date` header field carries an instant in: "an HTTP-date timestamp" in the
/// IMF-fixdate form RFC 9110 requires of one, which is always written in GMT.
const HTTP_DATE_FORMAT: &str = "%a, %d %b %Y %H:%M:%S GMT";

/// The lines a client writes for the HEADERS of the response it was answered — what `-i`
/// includes before the document, what a headers-only request (`-I`) writes on its own, and what
/// `-D` saves — closed by the empty line that ends a header block.
///
/// Every field is a fact of the response itself: the status the server answered, the instant it
/// answered at (`Date`, which "a server MUST generate" for a response it has a clock for), the
/// media type of the document and its length in bytes. The reason phrase is the one the status
/// code's own registration gives, read off the `http` crate's status type rather than written
/// here, and a response carrying no media type carries no such field.
///
/// The ONE rendering of a response's headers this workspace has, so every guest's client writes
/// one the same way.
#[must_use]
pub fn response_header_lines(
    status: u16,
    content_type: Option<&str>,
    body_bytes: usize,
    at: ::std::time::SystemTime,
) -> Vec<String> {
    let reason = ::http::StatusCode::from_u16(status)
        .ok()
        .and_then(|code| code.canonical_reason())
        .unwrap_or_default();
    let mut lines = vec![
        format!("{HTTP_VERSION} {status} {reason}").trim_end().to_string(),
        format!(
            "Date: {}",
            ::chrono::DateTime::<::chrono::Utc>::from(at).format(HTTP_DATE_FORMAT)
        ),
    ];
    if let Some(media_type) = content_type {
        lines.push(format!("Content-Type: {media_type}"));
    }
    lines.push(format!("Content-Length: {body_bytes}"));
    // The empty line that ends a header block, which is what a script reading the headers off
    // the client's output splits on.
    lines.push(String::new());
    lines
}

/// The path `url` addresses on a node's metadata service, or `None` when it addresses something
/// else: another host, or a form this client does not read.
///
/// The address is read by the `http` crate's own URI type — the maintained parser this
/// workspace already carries for a request line — rather than by anything written here; a query
/// string is therefore not part of the path, and a trailing separator is trimmed off because
/// the documented read of the identity document is written with one.
#[must_use]
pub fn metadata_path(url: &str) -> Option<String> {
    let parsed = ::http::Uri::try_from(url).ok()?;
    if parsed.host() != Some(metadata_address().as_str()) {
        return None;
    }
    let trimmed = parsed.path().trim_end_matches('/');
    Some(if trimmed.is_empty() {
        "/".to_string()
    } else {
        trimmed.to_string()
    })
}

/// One invocation of a node's metadata client, as its arguments state it.
///
/// The ONE reading of that client's command line this workspace has: a node's own metadata
/// read is performed through it, and so is every other request one of this emulator's guests
/// makes with the same client — a container's own health probe
/// (`…ecs…::state::container_http_client`), a pod's own fetch of a Service of its cluster
/// (`…eks…::state::kubernetes_container_http_client`) and an instance guest's request to a
/// server of its own machine (`…ec2…::state::guest_http_client`) — so one command line is read
/// one way whatever answers it.
///
/// The two clients a guest ships state the SAME request in their own option grammars
/// ([`HttpClient`]), and both are read into this one value ([`Invocation::read_for`]).
#[derive(Debug, Default)]
pub struct Invocation {
    /// The method the request is made with, `GET` where the invocation names none: the one
    /// `-X` named, the one the flag asking for the headers alone names, or the one a BODY the
    /// invocation carries asks for.
    pub method: String,
    /// The address it is made to.
    pub url: String,
    /// The headers it carries, by lowercased name.
    pub headers: Vec<(String, String)>,
    /// The path the answer is written to instead of the program's output, for an invocation
    /// that asked for one.
    pub output: Option<String>,
    /// Whether the invocation asked the client to REPORT an HTTP error as its own failure
    /// (`-f`/`--fail`), which is the only thing that makes one a non-zero exit status. The
    /// DOWNLOADER reports every such response as its own failure, having no option to be asked
    /// for one, so an invocation of it carries this set.
    pub fail: bool,
    /// Whether it asked the client to say nothing about itself (`-s`/`--silent`, and the
    /// downloader's own `-q`/`--quiet`), which is what keeps a diagnostic of the client's own
    /// out of a program's error stream.
    pub silent: bool,
    /// Whether it asked for the answer to be saved under the address's own last segment
    /// (`-O`/`--remote-name`) rather than written to the program's output. An invocation of the
    /// DOWNLOADER that named no destination carries this set: that client SAVES what it
    /// fetched — "the output is written to a file whose name corresponds to the URL".
    pub remote_name: bool,
    /// The format the client writes once the transfer is done (`-w`/`--write-out`), where the
    /// invocation named one. The downloader has no such option, so an invocation of it carries
    /// none.
    pub write_out: Option<String>,
    /// Whether the invocation asked only whether the document is THERE, which writes none of it:
    /// "when invoked with this option, Wget will behave as a Web spider, which means that it
    /// will not download the pages, just check that they are there" (`--spider`). The other
    /// client has no such option.
    pub spider: bool,
    /// Whether it asked for the response's own HEADERS to be written before the document:
    /// "-i, --include — Include the HTTP response headers in the output". The headers of a
    /// response are what a script reads the server's own clock and media type off
    /// ([`response_header_lines`]).
    pub include_headers: bool,
    /// The file it asked those headers to be written to INSTEAD: "-D, --dump-header <filename>
    /// — Write the received protocol headers to the specified file", where a destination written
    /// `-` names the client's own standard output.
    pub dump_header: Option<String>,
    /// Whether it asked the DOWNLOADER to report the SERVER's own response beside its progress:
    /// "-S, --server-response — print the headers sent by HTTP servers", which that client
    /// writes to its DIAGNOSTICS rather than to its output — and which its own quiet flag
    /// ([`Self::silent`]) turns off with everything else it says. The other client spells the
    /// same request `-i`/`-D`.
    pub server_response: bool,
}

impl Invocation {
    /// Whether this invocation writes the response's own HEADERS on the client's OWN OUTPUT:
    /// the flag that includes them before the document (`-i`), and a HEADERS-ONLY request
    /// (`-I`/`--head`), whose whole answer is those headers — "fetch the headers only".
    #[must_use]
    pub fn writes_response_headers(&self) -> bool {
        self.include_headers || self.method == HEAD_METHOD
    }
}

/// WHICH of the two HTTP clients a guest of this emulator ships an invocation is written for.
///
/// They state the same request in their own option grammars and they exit with their own
/// statuses for the same outcome, so every reading of one — the command line
/// ([`Invocation::read_for`]), the status a failure answers and the diagnostic it writes — is
/// stated once here and asked of the client the command named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpClient {
    /// The client every documented probe and metadata read is written with.
    Transfer,
    /// The DOWNLOADER the small images that ship no `curl` have instead.
    Downloader,
}

/// The name each of them is invoked by.
pub const TRANSFER_CLIENT: &str = "curl";
/// See [`TRANSFER_CLIENT`].
pub const DOWNLOADER_CLIENT: &str = "wget";

/// The status the DOWNLOADER exits with for an address it could not reach: "4   Network
/// failure" (the GNU Wget manual's exit-status list), which is also what it answers for a name
/// it could not resolve and for packets nothing carried.
const DOWNLOADER_NETWORK_FAILURE: i32 = 4;

/// The status it exits with for a response it reports as an error: "8   Server issued an error
/// response".
const DOWNLOADER_SERVER_ERROR: i32 = 8;

/// The status it exits with for every other failure of its own: "1   Generic error code", which
/// is what it answers for a document it could not write.
const DOWNLOADER_GENERIC_ERROR: i32 = 1;

/// The status `curl` exits with for a host no resolver answered: "6  Couldn't resolve host"
/// (the curl manual's exit codes).
const TRANSFER_COULD_NOT_RESOLVE: i32 = 6;

/// How many bytes of document ONE fetch of a guest's client carries into this process.
///
/// THE EMULATOR's figure, not a limit of either client: the bytes are a workload's own
/// document and are held in this process while the transfer is performed, so what one request
/// moves is bounded here — once, for every guest that fetches.
pub const MAX_FETCHED_BYTES: usize = 256 * 1024;

impl HttpClient {
    /// WHICH client the command `name` invokes, and `None` for a command that invokes neither.
    ///
    /// A program named by its absolute path is the same program: `/usr/bin/curl` and `curl` are
    /// one, as a shell resolving a name on `PATH` finds.
    #[must_use]
    pub fn invoked(name: &str) -> Option<Self> {
        match name.rsplit('/').next().unwrap_or(name) {
            TRANSFER_CLIENT => Some(Self::Transfer),
            DOWNLOADER_CLIENT => Some(Self::Downloader),
            _ => None,
        }
    }

    /// The name this client is invoked by, which is what it calls itself in a diagnostic.
    #[must_use]
    pub const fn program(self) -> &'static str {
        match self {
            Self::Transfer => TRANSFER_CLIENT,
            Self::Downloader => DOWNLOADER_CLIENT,
        }
    }

    /// The status it exits with for a connection nothing accepted.
    #[must_use]
    pub const fn could_not_connect(self) -> i32 {
        match self {
            Self::Transfer => COULD_NOT_CONNECT,
            Self::Downloader => DOWNLOADER_NETWORK_FAILURE,
        }
    }

    /// The status it exits with for a host no resolver answered.
    #[must_use]
    pub const fn could_not_resolve(self) -> i32 {
        match self {
            Self::Transfer => TRANSFER_COULD_NOT_RESOLVE,
            Self::Downloader => DOWNLOADER_NETWORK_FAILURE,
        }
    }

    /// The status it exits with for packets NOTHING CARRIED, which is what tells a dropped
    /// packet from a refused connection.
    #[must_use]
    pub const fn timed_out(self) -> i32 {
        match self {
            Self::Transfer => OPERATION_TIMED_OUT,
            Self::Downloader => DOWNLOADER_NETWORK_FAILURE,
        }
    }

    /// The status it exits with for a response it reports as an error.
    #[must_use]
    pub const fn http_returned_error(self) -> i32 {
        match self {
            Self::Transfer => HTTP_RETURNED_ERROR,
            Self::Downloader => DOWNLOADER_SERVER_ERROR,
        }
    }

    /// The status it exits with for a document it could not write, and for one past the bytes
    /// this emulator carries ([`MAX_FETCHED_BYTES`]).
    #[must_use]
    pub const fn write_error(self) -> i32 {
        match self {
            Self::Transfer => WRITE_ERROR,
            Self::Downloader => DOWNLOADER_GENERIC_ERROR,
        }
    }

    /// The client's own diagnostic line for `said`, as that client writes one: `curl` names the
    /// status it is exiting with in it (`curl: (7) …`) and the downloader does not.
    #[must_use]
    pub fn diagnostic(self, status: i32, said: &str) -> String {
        match self {
            Self::Transfer => format!("{}: ({status}) {said}", self.program()),
            Self::Downloader => format!("{}: {said}", self.program()),
        }
    }
}

/// The options that carry a VALUE and are read: the method, a header, where the answer is
/// written, and the format the client writes after the transfer.
const VALUED_OPTIONS: &[&str] = &[
    "-X",
    "--request",
    "-H",
    "--header",
    "-o",
    "--output",
    "-w",
    "--write-out",
];

/// The options that carry a BODY, which is what makes the request a POST: "-d, --data … This
/// will cause curl to pass the data to the server using the content-type
/// application/x-www-form-urlencoded". The DATA itself is not kept: what every caller of this
/// reading answers a request out of is its method and its address.
const BODY_OPTIONS: &[&str] = &[
    "-d",
    "--data",
    "--data-raw",
    "--data-ascii",
    "--data-binary",
    "--data-urlencode",
    "-F",
    "--form",
];

/// The options that name a file to UPLOAD, which for HTTP is a PUT: "-T, --upload-file … This
/// transfers the specified local file to the remote URL".
const UPLOAD_OPTIONS: &[&str] = &["-T", "--upload-file"];

/// The method a request carrying a body asks for, and the one an upload asks for.
const BODY_METHOD: &str = "POST";
const UPLOAD_METHOD: &str = "PUT";

/// The method the flag asking for the headers alone names: "-I, --head — fetch the headers
/// only".
const HEAD_METHOD: &str = "HEAD";

/// The options that carry a value this client has nothing to do with — how long it would wait,
/// how often it would try again, what it would call itself — each of which is read and ignored,
/// together with its value.
///
/// What puts an option here is that it decides HOW the transfer would be made rather than WHAT
/// is answered: the waits and retries above, the bytes a second it would hold itself to, the
/// interface and local port it would go out of, the hosts it would not use a proxy for, and the
/// certificate material a TLS handshake would present. None of them changes the response a
/// server of this emulator gives, so a request that names one is made exactly as the same
/// request without it is.
const IGNORED_VALUED_OPTIONS: &[&str] = &[
    "-m",
    "--max-time",
    "--connect-timeout",
    "--retry",
    "--retry-delay",
    "--retry-max-time",
    "-A",
    "--user-agent",
    "--max-filesize",
    "--noproxy",
    "--interface",
    "--local-port",
    "--limit-rate",
    "--speed-limit",
    "--speed-time",
    "--keepalive-time",
    "--expect100-timeout",
    "--happy-eyeballs-timeout-ms",
    "--cacert",
    "--capath",
    "-E",
    "--cert",
    "--key",
    "--ciphers",
];

/// The flags that carry no value and ask for the response's own HEADERS to be written before
/// the document: "-i, --include — Include the HTTP response headers in the output".
const INCLUDE_FLAGS: &[&str] = &["-i", "--include"];

/// The options that name a file the response's headers are written to instead: "-D,
/// --dump-header <filename> — Write the received protocol headers to the specified file".
const DUMP_HEADER_OPTIONS: &[&str] = &["-D", "--dump-header"];

/// The flags that carry no value and make the client REPORT an HTTP error as a failure of its
/// own, rather than writing the response and exiting with success.
const FAIL_FLAGS: &[&str] = &["-f", "--fail", "--fail-with-body"];

/// The flags that ask the client to say nothing about itself.
const SILENT_FLAGS: &[&str] = &["-s", "--silent"];

/// The flags that ask for everything about the document BUT its body, which is the METHOD the
/// request is made with.
const HEAD_FLAGS: &[&str] = &["-I", "--head"];

/// The word that ends the options: "the first `--` ... shall be accepted as the delimiter
/// indicating the end of options" (POSIX Utility Syntax Guidelines), which is how a program
/// written against an address that could begin with a `-` states it.
const OPERAND_TERMINATOR: &str = "--";

/// The flags that ask for the answer to be saved under the address's own last segment.
const REMOTE_NAME_FLAGS: &[&str] = &["-O", "--remote-name"];

/// The flags that carry no value and change nothing about what is answered here: how much the
/// client would say about itself, whether it would follow a redirection, whether it would check
/// a certificate, which address family it would resolve the host in, what it would show while
/// the transfer runs — and, for the same reason the valued options above are ignored
/// ([`IGNORED_VALUED_OPTIONS`]), how it would make the CONNECTION: the protocol version it
/// would negotiate, whether it would reuse or buffer it, which failures it would try again
/// after, and how it would read the address it was given.
const IGNORED_FLAGS: &[&str] = &[
    "-S",
    "--show-error",
    "-L",
    "--location",
    "--location-trusted",
    "-k",
    "--insecure",
    "--proxy-insecure",
    "-g",
    "--globoff",
    "-q",
    "-v",
    "--verbose",
    "-4",
    "--ipv4",
    "-6",
    "--ipv6",
    "--no-progress-meter",
    "-#",
    "--progress-bar",
    "--retry-connrefused",
    "--retry-all-errors",
    "--keepalive",
    "--no-keepalive",
    "--tcp-nodelay",
    "--no-tcp-nodelay",
    "--tcp-fastopen",
    "--http1.0",
    "--http1.1",
    "--http2",
    "--http2-prior-knowledge",
    "--compressed",
    "-N",
    "--no-buffer",
    "--fail-early",
    "--path-as-is",
    "--raw",
    "--no-alpn",
    "--no-sessionid",
    "--disable",
];

/// Whether `flag` is a valueless flag this client reads: one it acts on, or one it ignores.
fn is_flag(flag: &str) -> bool {
    [
        FAIL_FLAGS,
        SILENT_FLAGS,
        HEAD_FLAGS,
        REMOTE_NAME_FLAGS,
        INCLUDE_FLAGS,
        IGNORED_FLAGS,
    ]
    .iter()
    .any(|flags| flags.contains(&flag))
}

/// Apply the valueless flag `flag` to `invocation`, which is what one it ACTS on states; one
/// it ignores states nothing.
fn applied_flag(invocation: &mut Invocation, flag: &str) {
    if FAIL_FLAGS.contains(&flag) {
        invocation.fail = true;
    }
    if SILENT_FLAGS.contains(&flag) {
        invocation.silent = true;
    }
    if REMOTE_NAME_FLAGS.contains(&flag) {
        invocation.remote_name = true;
    }
    if INCLUDE_FLAGS.contains(&flag) {
        invocation.include_headers = true;
    }
    if HEAD_FLAGS.contains(&flag) {
        // The flag asking for the headers alone IS the method the request is made with; an
        // invocation that named one itself (`-X`) keeps it ([`Invocation::read`]).
        invocation.method = HEAD_METHOD.to_string();
    }
}

impl Invocation {
    /// `arguments` as one invocation, or `None` for a form this client does not perform: an
    /// option it does not read, or more than one address.
    ///
    /// An option's value is read in both spellings the client takes it in: as the next word
    /// (`-H NAME: v`) and joined to a long option (`--header=NAME: v`).
    ///
    /// Fails CLOSED, like every other command a node's session cannot perform: a request
    /// written in a form this does not read runs nothing rather than being answered as though
    /// it had been read.
    #[must_use]
    pub fn read(arguments: &[String]) -> Option<Self> {
        let mut invocation = Self {
            method: String::new(),
            ..Self::default()
        };
        // The method a BODY the invocation carries asks for, where it carries one — kept apart
        // from the method until the end, because a method the invocation NAMED is the one the
        // request is made with.
        let mut carried: Option<&str> = None;
        // Whether the OPERAND TERMINATOR has been read: "the first `--` ... shall be accepted as
        // the delimiter indicating the end of options" (POSIX Utility Syntax Guidelines), after
        // which every word is an operand however it is written.
        let mut operands_only = false;
        let mut arguments = arguments.iter();
        while let Some(argument) = arguments.next() {
            if argument == OPERAND_TERMINATOR && !operands_only {
                operands_only = true;
                continue;
            }
            if operands_only || argument == "-" || !argument.starts_with('-') {
                if !invocation.url.is_empty() {
                    return None;
                }
                invocation.url = argument.clone();
                continue;
            }
            if is_flag(argument) {
                applied_flag(&mut invocation, argument);
                continue;
            }
            // A long option's value joined to it by `=`, which is the other spelling every one
            // of these options is written in.
            let joined = argument
                .starts_with("--")
                .then(|| argument.split_once('='))
                .flatten();
            let (option, value) = match joined {
                Some((option, value)) => (option.to_string(), Some(value.to_string())),
                None => (argument.clone(), None),
            };
            if IGNORED_VALUED_OPTIONS.contains(&option.as_str()) {
                if value.is_none() {
                    arguments.next()?;
                }
                continue;
            }
            if BODY_OPTIONS.contains(&option.as_str())
                || UPLOAD_OPTIONS.contains(&option.as_str())
            {
                // The body itself is not kept; what it decides is the method.
                if value.is_none() {
                    arguments.next()?;
                }
                carried = Some(if UPLOAD_OPTIONS.contains(&option.as_str()) {
                    UPLOAD_METHOD
                } else {
                    BODY_METHOD
                });
                continue;
            }
            if VALUED_OPTIONS.contains(&option.as_str())
                || DUMP_HEADER_OPTIONS.contains(&option.as_str())
            {
                let value = match value {
                    Some(value) => value,
                    None => arguments.next()?.clone(),
                };
                match option.as_str() {
                    "-X" | "--request" => invocation.method = value.to_ascii_uppercase(),
                    "-H" | "--header" => invocation.headers.push(header(&value)?),
                    "-w" | "--write-out" => invocation.write_out = Some(value),
                    "-D" | "--dump-header" => invocation.dump_header = Some(value),
                    _ => invocation.output = Some(value),
                }
                continue;
            }
            // Several valueless flags written as one word, as `-fsS` is.
            if !argument.starts_with("--")
                && argument.len() > 2
                && argument
                    .chars()
                    .skip(1)
                    .all(|flag| is_flag(&format!("-{flag}")))
            {
                for flag in argument.chars().skip(1) {
                    applied_flag(&mut invocation, &format!("-{flag}"));
                }
                continue;
            }
            return None;
        }
        if invocation.url.is_empty() {
            return None;
        }
        if invocation.method.is_empty() {
            // A request carrying a body asks for its own method; one carrying none is the
            // method the client makes a request with by default.
            invocation.method = carried.unwrap_or("GET").to_string();
        }
        Some(invocation)
    }

    /// The value this invocation carries for the header `name` names, and `None` when it
    /// carries no such header.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<String> {
        self.headers
            .iter()
            .find(|(carried, _)| carried == name)
            .map(|(_, value)| value.clone())
    }

    /// `arguments` as one invocation of `client`, or `None` for a form that client does not
    /// perform.
    ///
    /// The two clients state the same request in their own option grammars, so each is read in
    /// its own and what comes out is the one [`Invocation`] every caller of this reading
    /// answers against: the DOWNLOADER's grammar is read by [`Self::read_downloader`] and the
    /// other client's by [`Self::read`].
    ///
    /// Fails CLOSED, like every other command a guest's session cannot perform.
    #[must_use]
    pub fn read_for(client: HttpClient, arguments: &[String]) -> Option<Self> {
        match client {
            HttpClient::Transfer => Self::read(arguments),
            HttpClient::Downloader => Self::read_downloader(arguments),
        }
    }

    /// `arguments` as one invocation of the DOWNLOADER, in that client's own option grammar.
    ///
    /// What it spells differently is read here and the rest is left to [`Self::read`], so one
    /// request is read one way whichever client stated it:
    ///
    /// * it SAVES what it fetched — "by default … the output is written to a file whose name
    ///   corresponds to the URL" — so an invocation naming no destination is one that saves it
    ///   under the address's own name ([`Self::remote_name`]), while `-O` NAMES that
    ///   destination (where the other client's `-O` asks for the address's own name) and `-O -`
    ///   asks for the document on standard output itself;
    /// * it takes its own options for how long it would wait, how often it would try again,
    ///   what it would call itself and a header it would send, each of which carries a value
    ///   this reading has nothing to do with;
    /// * it writes its short options as ONE WORD (`-qO-`), each letter an option, the one that
    ///   carries a value taking the rest of the word or the word after it
    ///   ([`read_downloader_cluster`]);
    /// * it names a method with `--method`, asks only whether the document is there with
    ///   `--spider`, and is kept quiet with `-q`;
    /// * it reports every error response as its own failure, having no option to be asked for
    ///   one.
    ///
    /// Fails CLOSED on an option this client does not have: a word the grammar above does not
    /// read is NOT handed to the other client's reading — the real downloader answers
    /// "unrecognized option" for one — so such an invocation performs nothing, like every other
    /// command a guest's session cannot run. The only words handed on are the operands and the
    /// two this client spells differently from the shared reading.
    #[must_use]
    pub fn read_downloader(arguments: &[String]) -> Option<Self> {
        let mut rest: Vec<String> = Vec::new();
        let mut named_output: Option<String> = None;
        let mut spider = false;
        // Whether it was asked to report the SERVER's own response ([`Self::server_response`]).
        let mut server_response = false;
        let mut words = arguments.iter();
        while let Some(word) = words.next() {
            if word == STANDARD_OUTPUT_OPERAND || !word.starts_with('-') {
                rest.push(word.clone());
                continue;
            }
            // A long option's value joined to it by `=`, the other spelling it is written in.
            let (option, value) = match word.starts_with("--").then(|| word.split_once('=')) {
                Some(Some((option, value))) => (option.to_string(), Some(value.to_string())),
                _ => (word.clone(), None),
            };
            if option == DOWNLOADER_SPIDER_FLAG {
                spider = true;
                continue;
            }
            if DOWNLOADER_SERVER_RESPONSE_FLAGS.contains(&option.as_str()) {
                server_response = true;
                continue;
            }
            if DOWNLOADER_FLAGS.contains(&option.as_str()) {
                continue;
            }
            // What this client spells its own way and the shared reading spells another: the
            // flag that keeps it quiet, and the option that names the method.
            if DOWNLOADER_QUIET_FLAGS.contains(&option.as_str()) {
                rest.push(SILENT_FLAGS[0].to_string());
                continue;
            }
            if option == DOWNLOADER_METHOD_OPTION {
                let named = match value {
                    Some(value) => value,
                    None => words.next()?.clone(),
                };
                rest.push(VALUED_OPTIONS[0].to_string());
                rest.push(named);
                continue;
            }
            if DOWNLOADER_VALUED_OPTIONS.contains(&option.as_str()) {
                if value.is_none() {
                    words.next()?;
                }
                continue;
            }
            if DOWNLOADER_OUTPUT_OPTIONS.contains(&option.as_str()) {
                named_output = Some(match value {
                    Some(value) => value,
                    None => words.next()?.clone(),
                });
                continue;
            }
            // A CLUSTER of its short options, read on a COPY of the walk so a word carrying a
            // letter this reading does not read is refused whole rather than half-read.
            if !word.starts_with("--") && word.len() > 1 {
                let mut attempt = words.clone();
                if let Some(cluster) = read_downloader_cluster(&word[1..], &mut attempt) {
                    words = attempt;
                    if cluster.output.is_some() {
                        named_output = cluster.output;
                    }
                    rest.extend(cluster.rest);
                    continue;
                }
            }
            // Every other word is an option this client does not have, which it answers
            // "unrecognized option" for: the invocation performs nothing.
            return None;
        }
        let mut invocation = Self::read(&rest)?;
        // This client reports every error response as its own failure, and SAVES what it
        // fetched unless it was asked for the document on standard output itself.
        invocation.fail = true;
        invocation.spider = spider;
        invocation.write_out = None;
        invocation.server_response = server_response;
        match named_output.as_deref() {
            Some(STANDARD_OUTPUT_OPERAND) => {
                invocation.output = Some(STANDARD_OUTPUT_OPERAND.to_string());
                invocation.remote_name = false;
            }
            Some(_) => {
                invocation.output = named_output;
                invocation.remote_name = false;
            }
            None => {
                invocation.output = None;
                invocation.remote_name = true;
            }
        }
        Some(invocation)
    }
}

/// The operand that asks a client for the document on its own output rather than saving it,
/// which is how both clients spell that.
const STANDARD_OUTPUT_OPERAND: &str = "-";

/// The downloader's valueless flags that change nothing about what it was answered: whether it
/// checks a certificate, whether it keeps a file it has, and how much it reports about itself.
const DOWNLOADER_FLAGS: &[&str] = &[
    "-v",
    "--verbose",
    "--no-check-certificate",
    "-c",
    "--continue",
];

/// Its flags that ask it to say NOTHING about itself: "-q, --quiet — turn off Wget's output",
/// and the one that turns off everything but the errors.
const DOWNLOADER_QUIET_FLAGS: &[&str] = &["-q", "--quiet", "-nv", "--no-verbose"];

/// Its flags that ask it to report the SERVER's own response: "-S, --server-response — print
/// the headers sent by HTTP servers", which is how a program written with this client reads the
/// status a server answered.
const DOWNLOADER_SERVER_RESPONSE_FLAGS: &[&str] = &["-S", "--server-response"];

/// Its flag that asks only whether the document is THERE.
const DOWNLOADER_SPIDER_FLAG: &str = "--spider";

/// The option it names the METHOD with: "--method=HTTP-Method — for the purpose of RESTful
/// scripting, Wget allows sending of other HTTP Methods".
const DOWNLOADER_METHOD_OPTION: &str = "--method";

/// Its options that carry a value this reading has nothing to do with: how long it would wait,
/// how often it would try again, what it would call itself, and a header it would send.
const DOWNLOADER_VALUED_OPTIONS: &[&str] = &[
    "-T",
    "--timeout",
    "--connect-timeout",
    "--read-timeout",
    "--dns-timeout",
    "-t",
    "--tries",
    "-w",
    "--waitretry",
    "--wait",
    "-U",
    "--user-agent",
    "--header",
];

/// The options it names the path it writes the document at with.
const DOWNLOADER_OUTPUT_OPTIONS: &[&str] = &["-O", "--output-document"];

/// The SHORT spellings of the flags above, as the letters of a cluster carry them.
const DOWNLOADER_SHORT_FLAGS: &[char] = &['v', 'c', 'S'];
/// The letters that keep it quiet ([`DOWNLOADER_QUIET_FLAGS`]).
const DOWNLOADER_SHORT_QUIET: &[char] = &['q'];
/// The letter that names where the document is written ([`DOWNLOADER_OUTPUT_OPTIONS`]).
const DOWNLOADER_SHORT_OUTPUT: char = 'O';
/// The letters whose value this reading has nothing to do with
/// ([`DOWNLOADER_VALUED_OPTIONS`]).
const DOWNLOADER_SHORT_VALUED: &[char] = &['T', 't', 'w', 'U'];

/// What ONE cluster of the downloader's short options stated.
#[derive(Debug, Default)]
struct DownloaderCluster {
    /// The path it named the document written at, where one of its letters did.
    output: Option<String>,
    /// The words the rest of the reading is to be given for the letters this client spells
    /// another way.
    rest: Vec<String>,
}

/// Read ONE cluster of the downloader's short options — the letters of a word like `-qO-`, past
/// its leading `-` — and `None` for a letter this reading does not read, which is an option
/// this client does not have: the whole invocation then performs nothing.
///
/// An option that carries a VALUE takes the rest of the word where there is one and the next
/// word otherwise, which is how this client reads both `-O file` and `-Ofile`; the rest of the
/// word is then that value rather than more letters, so the cluster ends there.
fn read_downloader_cluster(
    cluster: &str,
    words: &mut ::std::slice::Iter<'_, String>,
) -> Option<DownloaderCluster> {
    let mut read = DownloaderCluster::default();
    for (at, letter) in cluster.char_indices() {
        if DOWNLOADER_SHORT_FLAGS.contains(&letter) {
            continue;
        }
        if DOWNLOADER_SHORT_QUIET.contains(&letter) {
            read.rest.push(SILENT_FLAGS[0].to_string());
            continue;
        }
        let remainder = &cluster[at + letter.len_utf8()..];
        let value = if remainder.is_empty() {
            words.next()?.clone()
        } else {
            remainder.to_string()
        };
        if letter == DOWNLOADER_SHORT_OUTPUT {
            read.output = Some(value);
        } else if !DOWNLOADER_SHORT_VALUED.contains(&letter) {
            return None;
        }
        // The value took the rest of the word, so this cluster is over.
        return Some(read);
    }
    Some(read)
}

/// What ONE request this client made came to, as the variables a write-out format name it.
///
/// The counterpart of [`Invocation`] on the answer's side: one reading of the command line, one
/// reading of what the format it asked for then says about the transfer, whichever of this
/// emulator's guests performed it.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TransferOutcome {
    /// The status the server answered, and `None` for a request that was never answered at all
    /// — a connection nothing accepted, or packets nothing carried.
    pub status: Option<u16>,
    /// How many bytes of document came back.
    pub size: usize,
    /// The media type the server served them as, where it named one.
    pub content_type: Option<String>,
}

/// The variables a write-out format carries that this client answers, each as the name the
/// format names it by.
///
/// The ONE a script reads to learn the status is the response code, which curl publishes under
/// two names for the same value ("`http_code`  The numerical response code … `response_code`
/// The numerical response code"); beside it, how many bytes came back and the media type they
/// came as.
const WRITE_OUT_STATUS: &[&str] = &["http_code", "response_code"];
const WRITE_OUT_SIZE: &str = "size_download";
const WRITE_OUT_CONTENT_TYPE: &str = "content_type";

/// How many digits the response code is written in: "`http_code`  The numerical response code
/// … in a 3-digit form", which is also what makes the value a request that was NEVER answered
/// reports (`000`) tell itself from any status a server could answer.
const WRITE_OUT_STATUS_DIGITS: usize = 3;

/// The format `format` asked for, with the variables it names replaced by what `outcome` came
/// to and the escapes it carries read as the characters they name.
///
/// A variable this client answers nothing for is left out, which is what the client itself
/// writes for one it has no value for.
#[must_use]
pub fn written_out(format: &str, outcome: &TransferOutcome) -> String {
    let mut written = String::new();
    let mut rest = format;
    while let Some(at) = rest.find("%{") {
        written.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let Some(end) = after.find('}') else {
            written.push_str(&rest[at..]);
            rest = "";
            break;
        };
        let named = &after[..end];
        if WRITE_OUT_STATUS.contains(&named) {
            // Written into the buffer rather than through a String of its own, as every other
            // variable of this format is.
            let _ = ::std::fmt::Write::write_fmt(
                &mut written,
                format_args!(
                    "{:0width$}",
                    outcome.status.unwrap_or_default(),
                    width = WRITE_OUT_STATUS_DIGITS
                ),
            );
        } else if named == WRITE_OUT_SIZE {
            written.push_str(&outcome.size.to_string());
        } else if named == WRITE_OUT_CONTENT_TYPE {
            written.push_str(outcome.content_type.as_deref().unwrap_or_default());
        }
        rest = &after[end + 1..];
    }
    written.push_str(rest);
    // The format is read for its escapes, which is what lets `-w '%{http_code}\n'` end its own
    // line.
    written.replace("\\n", "\n").replace("\\t", "\t")
}

/// One `Name: value` header as the pair it states, or `None` for a word that is not one.
///
/// The field line is split at its colon, as HTTP defines one, and both halves are then read by
/// the `http` crate's own header types, so a name or a value that is not a header's is refused
/// by that maintained parser rather than by anything written here. The name is answered
/// lowercased, which is how that type holds one.
fn header(written: &str) -> Option<(String, String)> {
    let (name, value) = written.split_once(':')?;
    let name = ::http::HeaderName::try_from(name.trim()).ok()?;
    let value = ::http::HeaderValue::try_from(value.trim()).ok()?;
    Some((name.as_str().to_string(), value.to_str().ok()?.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The address of a node's own metadata service, which every row below is written against:
    /// what the invocation addresses is not what these rules are about, so it is the address this
    /// module itself holds ([`metadata_address`]) rather than one written again here.
    fn address() -> String {
        format!("http://{}{METADATA_PREFIX}/instance-id", metadata_address())
    }

    /// `asked` as the argument vector a command line hands a client, closed by the address the
    /// request is made to.
    fn words(asked: &[&str]) -> Vec<String> {
        let mut words: Vec<String> = asked.iter().map(|word| (*word).to_string()).collect();
        words.push(address());
        words
    }

    /// RULE: the options that ask for the response's own HEADERS are read, in both spellings
    /// each of them is written in — the headers before the document, or in the file named
    /// instead.
    #[test]
    fn the_options_asking_for_the_response_s_headers_are_read() {
        // (case, the option words a command line carried, whether the headers come before the
        // document, where they are written instead)
        let rows: [(&str, &[&str], bool, Option<&str>); 7] = [
            ("the headers before the document", &["-i"], true, None),
            ("the same, by its long name", &["--include"], true, None),
            (
                "the headers in a file of the machine",
                &["-D", "/tmp/headers"],
                false,
                Some("/tmp/headers"),
            ),
            (
                "the same, joined to the long name",
                &["--dump-header=/tmp/headers"],
                false,
                Some("/tmp/headers"),
            ),
            (
                "the headers on the client's own output",
                &["-D", "-"],
                false,
                Some("-"),
            ),
            (
                "both, as a client that saves them and shows them",
                &["-i", "-D", "/tmp/headers"],
                true,
                Some("/tmp/headers"),
            ),
            ("an invocation asking for neither", &["-s"], false, None),
        ];
        for (case, asked, included, dumped) in rows {
            let read = Invocation::read(&words(asked))
                .unwrap_or_else(|| panic!("case {case:?}: this client reads that invocation"));
            assert_eq!(
                read.include_headers, included,
                "case {case:?}: expected include_headers == {included}, got {read:?}"
            );
            assert_eq!(
                read.dump_header.as_deref(),
                dumped,
                "case {case:?}: expected the headers written at {dumped:?}, got {read:?}"
            );
        }
    }

    /// RULE: an option that decides HOW a transfer would be made — the retry policy, the proxy
    /// exclusion, the protocol version, the connection's buffering and the certificate material
    /// — changes nothing about what a server answers, so the invocation carrying it is READ and
    /// states the same request as the one without it; the first `--` ends the options, whatever
    /// follows it being the address; and an option neither client has is still an invocation
    /// this reading performs nothing of.
    ///
    /// The rows span what the rule generalises over: a flag of each of those kinds, an option
    /// whose VALUE is read and ignored (as the next word and joined to the long name), several
    /// of them at once, the operand terminator, and a word no option of either client is.
    #[test]
    fn the_options_that_decide_only_how_a_transfer_is_made_are_read() {
        // (case, the option words a command line carried, whether the invocation is performed)
        let rows: &[(&str, &[&str], bool)] = &[
            ("the retry policy a probe waiting for a server names", &["--retry-connrefused"], true),
            ("the same for every failure", &["--retry-all-errors"], true),
            ("the protocol version it would negotiate", &["--http1.1"], true),
            ("a connection it would not reuse", &["--no-keepalive"], true),
            ("a connection it would not buffer", &["--no-buffer"], true),
            ("the same, in its short spelling", &["-N"], true),
            ("a transfer it would not delay", &["--tcp-nodelay"], true),
            ("a document it would take compressed", &["--compressed"], true),
            ("the hosts it would not proxy, as the next word", &["--noproxy", "*"], true),
            ("the same, joined to the option", &["--noproxy=*"], true),
            ("the rate it would hold itself to", &["--limit-rate", "100k"], true),
            ("the certificate material a handshake would present", &["--cacert", "/ca.pem"], true),
            (
                "several of them at once, as a probe written to wait carries them",
                &[
                    "-s",
                    "--retry",
                    "3",
                    "--retry-delay",
                    "1",
                    "--retry-connrefused",
                    "--noproxy",
                    "*",
                    "--http1.1",
                ],
                true,
            ),
            ("an option neither client has", &["--no-such-option"], false),
        ];
        for (case, asked, performed) in rows {
            let read = Invocation::read(&words(asked));
            assert_eq!(
                read.is_some(),
                *performed,
                "case {case:?}: expected the invocation performed == {performed}, got {read:?}"
            );
            if let Some(read) = read {
                assert_eq!(
                    read.url,
                    address(),
                    "case {case:?}: expected the address the command line named, got {read:?}"
                );
            }
        }
        // The first `--` ends the options: every word after it is an operand, so an address that
        // begins with one is still the address.
        let terminated = Invocation::read(&words(&["-s", "-o", "/dev/null", "--"]))
            .expect("the operand terminator is read");
        assert_eq!(
            terminated.url,
            address(),
            "case \"the operand terminator\": expected the address after it, got {terminated:?}"
        );
    }

    /// RULE: the DOWNLOADER asked to report the server's own response carries that request
    /// ("-S, --server-response — print the headers sent by HTTP servers"), and an invocation
    /// that did not ask carries none.
    #[test]
    fn the_downloader_asked_for_the_servers_response_carries_that_request() {
        // (case, the option words a command line carried, whether it asked)
        let rows: &[(&str, &[&str], bool)] = &[
            ("the flag that asks for it", &["-S"], true),
            ("its long spelling", &["--server-response"], true),
            ("the same, kept quiet about everything it says", &["-q", "-S"], true),
            ("an invocation that did not ask", &["-q"], false),
        ];
        for (case, asked, requested) in rows {
            let read = Invocation::read_downloader(&words(asked))
                .unwrap_or_else(|| panic!("case {case:?}: this client reads that invocation"));
            assert_eq!(
                read.server_response, *requested,
                "case {case:?}: expected server_response == {requested}, got {read:?}"
            );
        }
        // The quiet flag is read beside it, which is what turns that report off with everything
        // else the client would say.
        let quiet = Invocation::read_downloader(&words(&["-q", "-S"]))
            .expect("this client reads that invocation");
        assert!(
            quiet.silent,
            "case \"the quiet flag beside it\": expected the client kept quiet, got {quiet:?}"
        );
    }

    /// RULE: the header block states the response's OWN facts — the status it was answered with,
    /// the instant it was answered at, the media type of the document and its length — and ends
    /// with the empty line that closes one.
    #[test]
    fn the_header_block_states_the_response_s_own_facts() {
        // That instant on the civil calendar is 2023-11-14T22:13:20Z, which the field carries in
        // the one form an HTTP date is written in.
        let at = ::std::time::SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(1_700_000_000);
        // (case, the status, the media type, the bytes of the document, the status line)
        let rows: [(&str, u16, Option<&str>, usize, &str); 4] = [
            (
                "a document served",
                200,
                Some("text/plain"),
                11,
                "HTTP/1.1 200 OK",
            ),
            (
                "a refusal carrying a document",
                400,
                Some("text/xml;charset=UTF-8"),
                137,
                "HTTP/1.1 400 Bad Request",
            ),
            (
                "a refusal carrying none",
                404,
                None,
                0,
                "HTTP/1.1 404 Not Found",
            ),
            (
                "a status no registration names",
                599,
                None,
                0,
                "HTTP/1.1 599",
            ),
        ];
        for (case, status, media_type, bytes, status_line) in rows {
            let lines = response_header_lines(status, media_type, bytes, at);
            assert_eq!(
                lines.first().map(String::as_str),
                Some(status_line),
                "case {case:?}: expected the status line {status_line:?}, got {lines:?}"
            );
            assert!(
                lines
                    .iter()
                    .any(|line| line == "Date: Tue, 14 Nov 2023 22:13:20 GMT"),
                "case {case:?}: expected the instant the response was answered at, got {lines:?}"
            );
            assert!(
                lines
                    .iter()
                    .any(|line| line == &format!("Content-Length: {bytes}")),
                "case {case:?}: expected the document's own length, got {lines:?}"
            );
            let carried = lines
                .iter()
                .find_map(|line| line.strip_prefix("Content-Type: "));
            assert_eq!(
                carried, media_type,
                "case {case:?}: expected the media type {media_type:?}, got {lines:?}"
            );
            assert_eq!(
                lines.last().map(String::as_str),
                Some(""),
                "case {case:?}: a header block ends with an empty line, got {lines:?}"
            );
        }
    }

    /// RULE: a text read as LINES describes no line after a closing terminator, while the same
    /// text read as the PIECES a session writes bytes in carries one more piece for that
    /// terminator — so the pieces joined by it, with nothing after the last, are the text
    /// itself whether or not it ends with one.
    ///
    /// The rows span what the two readings generalise over: a text ending with a terminator and
    /// one ending with none, one line and several, a text whose own last line is blank, a
    /// one-byte text and an empty one.
    #[test]
    fn a_written_text_is_read_as_lines_or_as_the_pieces_of_its_bytes() {
        // (case, the text, its lines, its pieces)
        let rows: &[(&str, &str, &[&str], &[&str])] = &[
            ("a text ending with no terminator", "one two", &["one two"], &["one two"]),
            ("a text ending with one", "one two\n", &["one two"], &["one two", ""]),
            (
                "several lines, the last with none",
                "first\nsecond",
                &["first", "second"],
                &["first", "second"],
            ),
            (
                "several lines, the last with one",
                "first\nsecond\n",
                &["first", "second"],
                &["first", "second", ""],
            ),
            (
                "a text whose own last line is blank",
                "first\n\n",
                &["first", ""],
                &["first", "", ""],
            ),
            ("a text of one byte", "x", &["x"], &["x"]),
            ("a text of no bytes at all", "", &[], &[]),
        ];
        for (case, written, lines, pieces) in rows {
            let read = lines_of(written);
            assert_eq!(
                read, *lines,
                "case {case:?}: expected the lines {lines:?}, got {read:?}"
            );
            let read = pieces_of(written);
            assert_eq!(
                read, *pieces,
                "case {case:?}: expected the pieces {pieces:?}, got {read:?}"
            );
            // The pieces are the text: joined by the terminator, with nothing after the last.
            assert_eq!(
                read.join("\n"),
                *written,
                "case {case:?}: expected the pieces to carry the text itself, got {read:?}"
            );
        }
    }
}
