// SPDX-License-Identifier: CC0-1.0

//! The COMMANDS one session on an elastic cluster's endpoint may send, and what each is
//! answered with.
//!
//! An elastic cluster speaks the same wire as any other Amazon DocumentDB cluster, so what a
//! session may DO with its documents — insert, find, update, delete, aggregate, index — is the
//! shared command layer's
//! ([`::service_com_amazonaws_docdb_amazonrdsv19::state::cluster_data_plane::commands`]), over
//! the cluster's own volume. This module is what an elastic cluster does DIFFERENTLY, and
//! nothing else:
//!
//! * the HANDSHAKE and the SASL exchange: an elastic cluster offers one mechanism
//!   (`SCRAM-SHA-1`) and reports a sharded topology, because an elastic cluster distributes a
//!   collection over its shards;
//! * the AUTHORIZATION gate: a command outside the handshake is answered for a session that
//!   has not authenticated, or that the credential the cluster holds NOW does not admit, with
//!   this engine's own `AuthorizationFailed`;
//! * SHARDING: `shardCollection`, and the rules every document written to a sharded collection
//!   holds to — that it carries that collection's shard key, that an upsert is targeted by it
//!   and that it is never altered ([`super::sharding`]).
//!
//! Every fact a command is judged by is read from the control-plane STORE on each command
//! rather than captured when the connection was accepted ([`super::ClusterSocket::facts`]), so
//! a change the control plane makes while a session is open — the cluster stopped, the
//! administrator's password changed, the cluster deleted — is in force on the next command
//! that session sends. The CREDENTIAL is one of those facts: a session is authorized by the
//! one the cluster holds at the time of each command, not by the one it presented when it
//! connected.
//!
//! LOCK ORDER inside one command: the control-plane store first (the facts), then this
//! cluster's shard keys, then its documents. Nothing here takes them the other way round.
//!
//! And a command that changes BOTH the shard keys and the documents — `shardCollection`, which
//! creates a collection and records its key, `drop` and `dropDatabase`, which remove one and
//! forget it — makes both changes inside ONE critical section holding both locks, so the pair
//! is never left half-changed: "every sharded namespace is a collection the volume holds" is an
//! invariant for every path that holds both locks at once, including the one that persists what
//! it sees ([`super::ClusterStorage::capture`]).

use ::bson::{Bson, Document};
use ::service_com_amazonaws_docdb_amazonrdsv19::state::cluster_data_plane as document_engine;

use document_engine::auth::{self, AuthFailure, ScramExchange};
use document_engine::commands as engine_commands;
use document_engine::documents;
use document_engine::query;

use super::refusal::{self, Refusal};
use super::session::ClusterSession;
use super::sharded_writes::Screening;
use super::sharding;
use super::{ClusterSocket, EndpointFacts, MONGO_COMPATIBILITY_VERSION};

/// The wire version an elastic cluster's endpoint reports, which is what a driver reads to
/// decide which commands it may send.
///
/// Source: the wire version the MongoDB release an elastic cluster is compatible with
/// ([`MONGO_COMPATIBILITY_VERSION`], 5.0) publishes, which is 13.
const WIRE_VERSION: i32 = 13;

/// How long a logical session a driver opened is kept, in minutes, which the handshake
/// publishes as `logicalSessionTimeoutMinutes`: the engine's own default.
const LOGICAL_SESSION_TIMEOUT_MINUTES: i32 = 30;

/// The conversation id every SASL exchange on this endpoint runs under. One connection runs
/// one exchange at a time, so the id a reply carries and a `saslContinue` names is this.
const CONVERSATION_ID: i32 = 1;

/// The mechanism an elastic cluster authenticates a client with: `SCRAM-SHA-1`, the one it
/// offers. A `saslStart` naming any other is refused ([`refusal::invalid_auth_mechanism`]).
const MECHANISM: &str = auth::SCRAM_SHA_1;

/// What a driver reads out of the handshake to know the topology it is talking to is a SHARDED
/// cluster, which an elastic cluster is: its collections are distributed over its shards.
const SHARDED_TOPOLOGY: &str = "isdbgrid";

/// Answer one command, as the reply document the client reads.
///
/// `database` is the `$db` the message named and `command` the command document itself.
pub fn answer(
    socket: &ClusterSocket,
    session: &mut ClusterSession,
    database: &str,
    command: &Document,
) -> Document {
    let Some((name, argument)) = command.iter().next() else {
        return refusal::failed_to_parse("the command document is empty").to_reply();
    };
    match run(socket, session, database, name, argument, command) {
        Ok(mut reply) => {
            // Every reply carries `ok`, which is what a client reads first.
            if !reply.contains_key("ok") {
                reply.insert("ok".to_string(), Bson::Double(1.0));
            }
            reply
        }
        Err(refused) => refused.to_reply(),
    }
}

/// The commands served whoever the session is: the handshake, the SASL exchange itself, the
/// liveness check and the session bookkeeping a driver sends before it has authenticated
/// anything.
fn served_unauthenticated(name: &str) -> bool {
    matches!(
        name,
        "hello"
            | "ismaster"
            | "isMaster"
            | "ping"
            | "saslStart"
            | "saslContinue"
            | "buildInfo"
            | "buildinfo"
            | "logout"
            | "endSessions"
            | "killSessions"
            | "killAllSessions"
    )
}

fn run(
    socket: &ClusterSocket,
    session: &mut ClusterSession,
    database: &str,
    name: &str,
    argument: &Bson,
    command: &Document,
) -> Result<Document, Refusal> {
    let facts = socket.facts();
    if served_unauthenticated(name) {
        return match name {
            "hello" | "ismaster" | "isMaster" => Ok(hello(session, &facts, command)),
            "buildInfo" | "buildinfo" => Ok(build_info()),
            "saslStart" => sasl_start(session, &facts, command),
            "saslContinue" => sasl_continue(session, &facts, command),
            "logout" => {
                session.forget();
                Ok(Document::new())
            }
            // `ping` and the commands that end the logical sessions a driver opened. This
            // endpoint keeps no state of its own beyond the connection, so there is nothing to
            // end — which is also what the engine answers.
            _ => Ok(Document::new()),
        };
    }
    // The cluster authorizes nothing for a connection that presented no credential, and
    // nothing for one the credential the cluster holds NOW does not admit: the credential is
    // read from the control-plane store on every command like every other fact below, so a
    // change the control plane made while this session was open — the administrator's password
    // changed, or the authentication type switched to one this emulator holds no password for
    // — is in force on this command. Such a session is forgotten, so its client may
    // authenticate again with the credential now in force.
    if !session.is_authenticated() || !facts.still_admits(session.admitted_by) {
        session.forget();
        return Err(refusal::authorization_failed());
    }
    // A command outside the handshake is served only while the cluster is up: one still being
    // created, being changed or stopped has no engine to answer out of yet.
    if !facts.exists || !facts.serving {
        return Err(refusal::illegal_operation(format!(
            "not serving: the elastic cluster behind this endpoint is {}",
            facts.status
        )));
    }
    match name {
        // Sharding a collection is this endpoint's own command: which collections are
        // distributed over the cluster's shards, and on which key, is the cluster's state and
        // not the document engine's.
        "shardCollection" => {
            let mut keys = socket.storage.lock_shard_keys();
            let mut volume = socket.storage.lock_documents();
            sharding::shard_collection(&mut volume, &mut keys, command, argument)
        }
        // A write of a sharded collection is judged against that collection's shard key before
        // any of it is carried out — the documents an `insert` stores, and the statements an
        // `update` applies, each entry on its own — and an entry the key refuses is reported as
        // that entry's write error of a command that otherwise ran ([`super::sharded_writes`]).
        "insert" => {
            let collection = collection_of(argument, name)?;
            let Some(Bson::Array(documents)) = command.get("documents") else {
                // A command carrying no documents array is the shared layer's to refuse.
                return delegate(socket, session, &facts, database, command);
            };
            if !within_the_write_batch(documents) {
                return delegate(socket, session, &facts, database, command);
            }
            let namespace = format!("{database}.{collection}");
            let screening = {
                let keys = socket.storage.lock_shard_keys();
                Screening::of(documents, ordered(command), |document| {
                    sharding::document_carries_the_shard_key(&keys, &namespace, document)
                })
            };
            if screening.admits_everything() {
                return delegate(socket, session, &facts, database, command);
            }
            let narrowed = screening.narrowed(command, "documents", documents);
            let reply = delegate(socket, session, &facts, database, &narrowed)?;
            Ok(screening.report(reply))
        }
        "update" => {
            let collection = collection_of(argument, name)?;
            let Some(Bson::Array(statements)) = command.get("updates") else {
                return delegate(socket, session, &facts, database, command);
            };
            if !within_the_write_batch(statements) {
                return delegate(socket, session, &facts, database, command);
            }
            let namespace = format!("{database}.{collection}");
            // A write the cluster can REPLAY carries a transaction number: that is what a
            // retryable write and a statement of a multi-statement transaction have, and what
            // decides whether a statement may move a document between shards.
            let retryable = command.contains_key("txnNumber");
            let screening = {
                let keys = socket.storage.lock_shard_keys();
                Screening::of(statements, ordered(command), |statement| {
                    // A statement that is not a document at all is the shared layer's to
                    // refuse, as it is for an unsharded collection: that layer refuses the
                    // WHOLE command for it, which is the reply the client reads
                    // ([`Screening::report`]).
                    let Bson::Document(statement) = statement else {
                        return Ok(());
                    };
                    // The members an update statement carries its filter and its change in
                    // (`q` and `u`), read exactly as the shared command layer reads them. A
                    // member that layer will not take as a document at all is the command's
                    // own refusal, not this statement's: nothing here judges it, as nothing
                    // judges it for an unsharded collection.
                    let (Some(filter), Some(change)) = (
                        document_member(statement, "q"),
                        document_member(statement, "u"),
                    ) else {
                        return Ok(());
                    };
                    sharding::statement_respects_the_shard_key(
                        &keys,
                        &namespace,
                        statement.get("upsert").is_some_and(query::truthy),
                        retryable,
                        &filter,
                        &change,
                    )
                })
            };
            if screening.admits_everything() {
                return delegate(socket, session, &facts, database, command);
            }
            let narrowed = screening.narrowed(command, "updates", statements);
            let reply = delegate(socket, session, &facts, database, &narrowed)?;
            Ok(screening.report(reply))
        }
        // A collection that is gone is sharded no longer, and neither is any collection of a
        // database that is gone: the keys are the cluster's record of its own namespaces.
        //
        // Removing the collection and forgetting its key are ONE critical section holding both
        // locks in the declared order, exactly as `shardCollection` creates the collection and
        // records its key in one: a path that holds both locks at once — a snapshot's capture,
        // which PERSISTS what it sees — would otherwise be able to read the keys and the volume
        // between the two and carry away a sharded namespace the volume does not hold.
        "drop" => {
            let collection = collection_of(argument, name)?;
            let mut keys = socket.storage.lock_shard_keys();
            let mut volume = socket.storage.lock_documents();
            let reply = delegate_holding(session, &facts, &mut volume, database, command)?;
            if refusal::served(&reply) {
                keys.forget(&format!("{database}.{collection}"));
            }
            Ok(reply)
        }
        "dropDatabase" => {
            let mut keys = socket.storage.lock_shard_keys();
            let mut volume = socket.storage.lock_documents();
            let reply = delegate_holding(session, &facts, &mut volume, database, command)?;
            if refusal::served(&reply) {
                keys.forget_database(database);
            }
            Ok(reply)
        }
        // Every other command is the document engine's, answered out of this cluster's volume.
        _ => delegate(socket, session, &facts, database, command),
    }
}

/// Hand one command to the shared command layer, over this cluster's documents.
///
/// The session it is given is the one opened when this connection authenticated, so the
/// cursors a read leaves open belong to this connection and to nobody else.
fn delegate(
    socket: &ClusterSocket,
    session: &mut ClusterSession,
    facts: &EndpointFacts,
    database: &str,
    command: &Document,
) -> Result<Document, Refusal> {
    let mut volume = socket.storage.lock_documents();
    delegate_holding(session, facts, &mut volume, database, command)
}

/// Hand one command to the shared command layer over a volume the CALLER has locked.
///
/// What needs it is a command of this endpoint that changes the shard keys as well as the
/// documents: such a command holds both locks for as long as it takes to make both changes —
/// the shard keys first, then the documents, the declared order — so the pair is never read
/// half-changed, and it cannot take the documents lock through [`delegate`] while holding the
/// shard keys, because these locks are not reentrant.
fn delegate_holding(
    session: &mut ClusterSession,
    facts: &EndpointFacts,
    volume: &mut documents::Volume,
    database: &str,
    command: &Document,
) -> Result<Document, Refusal> {
    let Some(served) = session.served.as_mut() else {
        return Err(refusal::authorization_failed());
    };
    Ok(engine_commands::execute(
        served, facts, volume, database, command,
    ))
}

/// The collection a command names in its first field.
fn collection_of(argument: &Bson, command_name: &str) -> Result<String, Refusal> {
    match argument {
        Bson::String(name) => Ok(name.clone()),
        _ => Err(refusal::failed_to_parse(format!(
            "{command_name} needs a collection name"
        ))),
    }
}

/// Whether a write command's entries are carried out in order, which is what decides whether
/// the entries after a refused one are carried out at all: `ordered` as the command carries it,
/// and in order for a command that carries no answer, which is the member's own default.
fn ordered(command: &Document) -> bool {
    command.get("ordered").is_none_or(query::truthy)
}

/// Whether a write command carries no more entries than one may — the ceiling the endpoint
/// publishes as `maxWriteBatchSize` and the shared command layer holds every write to.
///
/// A command past it is refused THERE, with the sentence that layer words for it, so a command
/// a client sized without limit is never screened entry by entry first: what bounds the work
/// one command drives, and the reply it is answered with, is that one ceiling.
fn within_the_write_batch(entries: &[Bson]) -> bool {
    entries.len() <= engine_commands::MAX_WRITE_BATCH_SIZE as usize
}

/// A document-valued member of a command, as the shared command layer reads it when it runs the
/// command: the document itself, and the empty document for a member that is ABSENT or null,
/// which that layer applies as the empty document too.
///
/// `None` for a member carrying anything else — a value that layer refuses the whole command
/// for ("<member> must be an object"), so nothing here judges the entry it is in: the command is
/// handed on and answered with that refusal, which is also what it is answered for an unsharded
/// collection.
fn document_member(command: &Document, member: &str) -> Option<Document> {
    match command.get(member) {
        None | Some(Bson::Null) => Some(Document::new()),
        Some(Bson::Document(document)) => Some(document.clone()),
        Some(_) => None,
    }
}

/// `hello` (and its former name `isMaster`): what the endpoint is, what it accepts and how big
/// a message may be — the handshake every driver opens with.
///
/// An elastic cluster is reached at ONE endpoint, which every read and every write goes
/// through, so the endpoint always answers as the writable one; and it reports a sharded
/// topology ([`SHARDED_TOPOLOGY`]), because a collection of such a cluster is distributed over
/// its shards.
fn hello(session: &ClusterSession, facts: &EndpointFacts, command: &Document) -> Document {
    let mut reply = ::bson::doc! {
        "helloOk": true,
        // Both spellings, because a driver reads whichever its wire version knows.
        "ismaster": true,
        "isWritablePrimary": true,
        "msg": SHARDED_TOPOLOGY,
        "maxBsonObjectSize": documents::MAX_BSON_OBJECT_SIZE,
        "maxMessageSizeBytes": engine_commands::MAX_MESSAGE_SIZE_BYTES,
        "maxWriteBatchSize": engine_commands::MAX_WRITE_BATCH_SIZE,
        "localTime": ::bson::DateTime::now(),
        "logicalSessionTimeoutMinutes": LOGICAL_SESSION_TIMEOUT_MINUTES,
        "connectionId": session.connection_id,
        "minWireVersion": 0_i32,
        "maxWireVersion": WIRE_VERSION,
        "readOnly": false,
    };
    // A client that asked which mechanisms a user may authenticate with is told, which is what
    // lets it start the exchange without a round trip of its own.
    if command.get("saslSupportedMechs").is_some() && facts.credentials.is_some() {
        reply.insert(
            "saslSupportedMechs".to_string(),
            Bson::Array(vec![Bson::String(MECHANISM.to_string())]),
        );
    }
    reply
}

/// `buildInfo`: which release the endpoint answers as, which a driver and a shell read to
/// decide what the server can do.
fn build_info() -> Document {
    let parts: Vec<Bson> = MONGO_COMPATIBILITY_VERSION
        .split('.')
        .map(|part| Bson::Int32(part.parse::<i32>().unwrap_or_default()))
        .collect();
    ::bson::doc! {
        "version": MONGO_COMPATIBILITY_VERSION,
        "versionArray": parts,
        "maxBsonObjectSize": documents::MAX_BSON_OBJECT_SIZE,
    }
}

/// The payload of a SASL command, which a driver sends as binary and a shell may send as a
/// string.
fn sasl_payload(command: &Document) -> Result<Vec<u8>, Refusal> {
    match command.get("payload") {
        Some(Bson::Binary(binary)) => Ok(binary.bytes.clone()),
        Some(Bson::String(text)) => ::aws_smithy_types::base64::decode(text)
            .map_err(|_| refusal::failed_to_parse("the SASL payload is not base64")),
        _ => Err(refusal::failed_to_parse("the SASL payload is missing")),
    }
}

/// How a SASL reply carries its payload: binary, which is what every driver reads.
fn binary(bytes: Vec<u8>) -> Bson {
    Bson::Binary(::bson::Binary {
        subtype: ::bson::spec::BinarySubtype::Generic,
        bytes,
    })
}

/// Whether the client asked for the closing empty message of the exchange to be skipped.
fn asks_to_skip_the_empty_exchange(command: &Document) -> bool {
    command
        .get_document("options")
        .ok()
        .and_then(|options| options.get("skipEmptyExchange").cloned())
        .as_ref()
        .is_some_and(query::truthy)
}

/// `saslStart`: begin the exchange that authenticates this session as the cluster's
/// administrator.
///
/// The mechanism is checked FIRST, because a client naming a mechanism this cluster does not
/// offer is told exactly that, whoever it claims to be; a well-formed exchange for a user that
/// is not this cluster's administrator is a user that does not exist.
///
/// An exchange that FAILED to authenticate ends the connection ([`ClusterSession::closing`]):
/// the client presented a credential the cluster does not hold, so it does not get to keep
/// presenting credentials on that connection. A mechanism the cluster does not offer is not
/// such a failure — nothing was presented — and the client may begin an exchange with one the
/// handshake offers instead.
fn sasl_start(
    session: &mut ClusterSession,
    facts: &EndpointFacts,
    command: &Document,
) -> Result<Document, Refusal> {
    let mechanism = command
        .get_str("mechanism")
        .map_err(|_| refusal::failed_to_parse("saslStart needs a mechanism"))?;
    if mechanism != MECHANISM {
        return Err(refusal::invalid_auth_mechanism(mechanism));
    }
    let payload = sasl_payload(command)?;
    // A driver asks for the closing empty message to be skipped when it BEGINS the exchange,
    // so the answer is remembered here and read again when the proof arrives.
    session.skip_empty_exchange = asks_to_skip_the_empty_exchange(command);
    // A cluster whose authentication type names a secret rather than carrying a password has
    // no credential this emulator can check a proof against, so no exchange on it can hold.
    let Some(credentials) = facts.credentials.as_ref() else {
        return Err(failed_to_authenticate(session, refusal::authentication_failed()));
    };
    let started = ScramExchange::start(mechanism, credentials, CONVERSATION_ID, &payload);
    let (exchange, reply) = match started {
        Ok(started) => started,
        // The name the client-first message carried is not this cluster's administrator, which
        // is the one user an elastic cluster has.
        Err(AuthFailure::NotAuthenticated) => {
            return Err(failed_to_authenticate(
                session,
                refusal::user_does_not_exist(),
            ))
        }
        Err(_) => {
            return Err(failed_to_authenticate(
                session,
                refusal::authentication_failed(),
            ))
        }
    };
    session.exchange = Some(exchange);
    Ok(::bson::doc! {
        "conversationId": CONVERSATION_ID,
        "done": false,
        "payload": binary(reply),
    })
}

/// `saslContinue`: carry the exchange on, and record who the session is once the proof holds.
///
/// A proof that did not hold ends the connection, exactly as a `saslStart` naming a user the
/// cluster does not have does ([`sasl_start`]).
fn sasl_continue(
    session: &mut ClusterSession,
    facts: &EndpointFacts,
    command: &Document,
) -> Result<Document, Refusal> {
    let payload = sasl_payload(command)?;
    let skip_empty_exchange =
        session.skip_empty_exchange || asks_to_skip_the_empty_exchange(command);
    // Taken out of the session, and put back only while the conversation carries on: an
    // exchange that did not hold is over, and the connection goes with it.
    let Some(mut exchange) = session.exchange.take() else {
        return Err(failed_to_authenticate(
            session,
            refusal::authentication_failed(),
        ));
    };
    let conversation_id = exchange.conversation_id();
    if command
        .get_i32("conversationId")
        .is_ok_and(|named| named != conversation_id)
    {
        return Err(failed_to_authenticate(
            session,
            refusal::authentication_failed(),
        ));
    }
    let advanced = exchange.advance(&payload, skip_empty_exchange);
    let (reply, done, authenticated) = match advanced {
        Ok(advanced) => advanced,
        Err(_) => {
            return Err(failed_to_authenticate(
                session,
                refusal::authentication_failed(),
            ))
        }
    };
    if let Some(user) = authenticated {
        // The proof holds for the credential this cluster stores; the NAME the client used has
        // to be the cluster's administrator too, which is what this check is.
        let Some(credentials) = facts.credentials.as_ref() else {
            return Err(failed_to_authenticate(
                session,
                refusal::authentication_failed(),
            ));
        };
        if user != credentials.username() {
            return Err(failed_to_authenticate(
                session,
                refusal::authentication_failed(),
            ));
        }
        // The credential the proof held against is what ADMITTED this session, and what every
        // document command of it is re-judged against.
        session.admit(&user, credentials.fingerprint());
    }
    if !done {
        session.exchange = Some(exchange);
    }
    Ok(::bson::doc! {
        "conversationId": conversation_id,
        "done": done,
        "payload": binary(reply),
    })
}

/// Mark this connection as ENDING with the refusal it is about to be answered: the reply goes
/// out and the endpoint then closes the connection
/// (`document_engine::wire::WireEndpoint::carries_on`), which is what a client that presented a
/// credential the cluster does not hold is answered with.
fn failed_to_authenticate(session: &mut ClusterSession, refused: Refusal) -> Refusal {
    session.closing = true;
    refused
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use ::bson::doc;

    use super::super::{credentials_for, ClusterStorage, AUTH_PLAIN_TEXT};

    /// The database the collections of these tests live in.
    const DATABASE: &str = "shop";

    /// The field every collection here is sharded on.
    const SHARD_FIELD: &str = "tenant";

    /// The administrator the cluster behind the socket under test authenticates.
    const ADMIN_USER: &str = "clusteradmin";

    /// Its password, which only this module and the credential derived from it ever see.
    const ADMIN_PASSWORD: &str = "a-Secret-99";

    /// How long a look-again loop keeps looking before it reports that the condition never held.
    /// Generous on purpose: it bounds nothing the code under test waits for, it only turns a
    /// command that makes no progress into a failed assertion instead of a hung test.
    const DEADLINE: Duration = Duration::from_secs(60);

    /// How long a look-again loop pauses between two looks at the condition.
    const LOOK_AGAIN: Duration = Duration::from_millis(5);

    /// Look again until `condition` holds, and answer whether it ever did.
    fn poll_until(mut condition: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + DEADLINE;
        loop {
            if condition() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(LOOK_AGAIN);
        }
    }

    /// A socket on a cluster that is ACTIVE and authenticates [`ADMIN_USER`], serving `storage`.
    fn serving_socket(storage: ClusterStorage) -> ClusterSocket {
        storage.set_credentials(credentials_for(
            None,
            AUTH_PLAIN_TEXT,
            ADMIN_USER,
            ADMIN_PASSWORD,
        ));
        let reported = storage.clone();
        ClusterSocket {
            facts: Arc::new(move || EndpointFacts {
                exists: true,
                serving: true,
                status: crate::state::STATUS_ACTIVE.to_string(),
                is_writer: true,
                engine_version: MONGO_COMPATIBILITY_VERSION.to_string(),
                credentials: reported.credentials(),
            }),
            storage,
            next_connection_id: Arc::new(AtomicI64::new(1)),
        }
    }

    /// One session that has authenticated as the cluster's administrator, as a client's is once
    /// its SASL exchange held.
    fn authenticated_session(socket: &ClusterSocket) -> ClusterSession {
        let credentials = socket
            .storage
            .credentials()
            .expect("the cluster under test holds a credential");
        let mut session = ClusterSession::new(socket.take_connection_id());
        session.admit(credentials.username(), credentials.fingerprint());
        session
    }

    /// Send one command on a session of its own, as a client does.
    fn send(socket: &ClusterSocket, command: Document) -> Document {
        let mut session = authenticated_session(socket);
        answer(socket, &mut session, DATABASE, &command)
    }

    /// The namespace of the `index`th collection of a case.
    fn namespace(index: usize) -> String {
        format!("{DATABASE}.c{index}")
    }

    /// Shard one collection and store a document in it, through the commands a client sends.
    fn shard_and_fill(socket: &ClusterSocket, case: &str, namespace: &str) {
        let sharded = send(
            socket,
            doc! { "shardCollection": namespace, "key": { SHARD_FIELD: "hashed" } },
        );
        assert!(
            refusal::served(&sharded),
            "case {case}: expected {namespace} to be sharded, got {sharded:?}"
        );
        let collection = namespace
            .split_once('.')
            .map(|(_database, collection)| collection.to_string())
            .unwrap_or_default();
        let written = send(
            socket,
            doc! {
                "insert": collection,
                "documents": [ doc! { SHARD_FIELD: "acme" } ],
            },
        );
        assert!(
            refusal::served(&written),
            "case {case}: expected the write to {namespace} to be taken, got {written:?}"
        );
    }

    /// A socket on a cluster holding `collections` sharded collections of one document each.
    fn prepared(case: &str, collections: usize) -> ClusterSocket {
        let socket = serving_socket(ClusterStorage::default());
        for index in 0..collections {
            shard_and_fill(&socket, case, &namespace(index));
        }
        socket
    }

    /// Whether the volume `storage` holds carries the collection `namespace`.
    fn volume_holds(storage: &ClusterStorage, namespace: &str) -> bool {
        let Some((database, collection)) = namespace.split_once('.') else {
            return false;
        };
        storage
            .lock_documents()
            .collection(database, collection)
            .is_some()
    }

    /// One row of the removal table: the command a client sends, whether the cluster carries it
    /// out, and which of the cluster's namespaces it leaves sharded.
    struct Removal {
        case: &'static str,
        /// How many sharded collections the cluster holds when the command arrives.
        collections: usize,
        /// The command itself, built over those collections.
        command: Document,
        /// Whether the reply reports the command as carried out.
        served: bool,
        /// The indexes of the collections still sharded afterwards.
        still_sharded: &'static [usize],
    }

    fn removals() -> Vec<Removal> {
        vec![
            Removal {
                case: "dropping a sharded collection",
                collections: 2,
                command: doc! { "drop": "c0" },
                served: true,
                still_sharded: &[1],
            },
            Removal {
                case: "dropping a collection nobody sharded",
                collections: 1,
                command: doc! { "drop": "unsharded" },
                served: false,
                still_sharded: &[0],
            },
            Removal {
                case: "dropping a collection the cluster does not hold",
                collections: 1,
                command: doc! { "drop": "absent" },
                served: false,
                still_sharded: &[0],
            },
            Removal {
                case: "dropping a database of several sharded collections",
                collections: 3,
                command: doc! { "dropDatabase": 1_i32 },
                served: true,
                still_sharded: &[],
            },
            Removal {
                case: "dropping a database holding nothing",
                collections: 0,
                command: doc! { "dropDatabase": 1_i32 },
                served: true,
                still_sharded: &[],
            },
        ]
    }

    /// RULE: a command that removes a collection changes the shard keys and the documents inside
    /// ONE critical section holding both locks, in the declared order — the shard keys first,
    /// then the documents — so no path that holds both at once can read the keys and the volume
    /// between the removal and the forgetting.
    ///
    /// Pinned without a race: with the documents lock held, such a command can be seen holding
    /// the shard-key lock while it waits for the documents; one that takes the documents first
    /// and the shard keys only afterwards holds no shard-key lock at all while so blocked, which
    /// is the window a capture can read a sharded namespace the volume no longer holds in.
    ///
    /// The rows span what the rule generalises over: which command removes the collection (one
    /// collection, a whole database), whether what it names is sharded, unsharded or absent
    /// altogether, how many collections the cluster holds, and whether the cluster carries the
    /// command out at all.
    #[test]
    fn a_removal_holds_the_shard_keys_across_the_removal_from_the_volume() {
        for Removal {
            case,
            collections,
            command,
            served,
            still_sharded,
        } in removals()
        {
            let socket = prepared(case, collections);
            let storage = socket.storage.clone();
            // The documents lock, held by this thread for as long as the probe needs it.
            let held_documents = storage.lock_documents();
            let runner = {
                let socket = socket.clone();
                let command = command.clone();
                std::thread::spawn(move || send(&socket, command))
            };
            // The command is blocked on the documents lock this thread holds. It took the shard
            // keys FIRST, and holds them across the removal, exactly when it holds the shard-key
            // lock while so blocked.
            let keys_held_across = poll_until(|| storage.shard_keys.try_lock().is_err());
            assert!(
                keys_held_across,
                "case {case}: expected {command:?} to hold the shard-key lock while it waits for \
                 the documents lock, got one that forgets the shard key in a critical section of \
                 its own — so a capture between the two carries a sharded namespace the volume \
                 does not hold"
            );
            drop(held_documents);

            let reply = runner
                .join()
                .unwrap_or_else(|_| panic!("case {case}: the command must complete"));
            assert_eq!(
                refusal::served(&reply),
                served,
                "case {case}: expected the reply to report the command as carried out {served}, \
                 got {reply:?}"
            );
            // And what it left behind is one consistent pair: every namespace still sharded is a
            // collection the volume holds, and no other is sharded.
            for index in 0..collections {
                let namespace = namespace(index);
                let sharded = storage.lock_shard_keys().key_of(&namespace).is_some();
                assert_eq!(
                    sharded,
                    still_sharded.contains(&index),
                    "case {case}: expected {namespace} to be sharded {}, got {sharded}",
                    still_sharded.contains(&index)
                );
                assert!(
                    !sharded || volume_holds(&storage, &namespace),
                    "case {case}: expected the volume to hold every sharded namespace, got \
                     {namespace} sharded and absent"
                );
            }
        }
    }

    /// One row of the concurrency table: which command removes the collection, and how many
    /// paths run against how many captures.
    struct Load {
        case: &'static str,
        /// The command a removing path sends, over the collection it owns.
        removes_the_database: bool,
        /// Paths that drop and re-shard a collection of their own.
        removers: usize,
        /// Paths that take a snapshot of the cluster.
        takers: usize,
        /// How many times each of them does so.
        rounds: usize,
    }

    /// RULE (the same one, observed from the path that PERSISTS what it sees): a capture holds
    /// both locks at once, so every snapshot it takes carries a consistent cluster — a namespace
    /// its shard keys name is a collection its documents hold — whatever removals run beside it.
    ///
    /// The rows span what the rule generalises over: which command removes the collection, and
    /// how many paths contend in which role.
    #[test]
    fn every_capture_beside_a_removal_carries_a_consistent_cluster() {
        let rows = [
            Load {
                case: "one dropping client against one snapshot caller",
                removes_the_database: false,
                removers: 1,
                takers: 1,
                rounds: 40,
            },
            Load {
                case: "several dropping clients against several snapshot callers",
                removes_the_database: false,
                removers: 3,
                takers: 3,
                rounds: 15,
            },
            Load {
                case: "a client dropping the whole database against snapshot callers",
                removes_the_database: true,
                removers: 1,
                takers: 3,
                rounds: 20,
            },
        ];
        for Load {
            case,
            removes_the_database,
            removers,
            takers,
            rounds,
        } in rows
        {
            let socket = prepared(case, removers);
            let finished = Arc::new(AtomicUsize::new(0));
            // Every capture whose shard keys name a namespace its documents do not hold — none
            // of which one critical section per removal admits.
            let inconsistent = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
            let mut threads = Vec::new();
            for remover in 0..removers {
                let socket = socket.clone();
                let finished = Arc::clone(&finished);
                threads.push(std::thread::spawn(move || {
                    let owned = namespace(remover);
                    let collection = format!("c{remover}");
                    for _ in 0..rounds {
                        let command = match removes_the_database {
                            true => doc! { "dropDatabase": 1_i32 },
                            false => doc! { "drop": collection.clone() },
                        };
                        send(&socket, command);
                        shard_and_fill(&socket, case, &owned);
                    }
                    finished.fetch_add(1, Ordering::SeqCst);
                }));
            }
            for _ in 0..takers {
                let socket = socket.clone();
                let finished = Arc::clone(&finished);
                let inconsistent = Arc::clone(&inconsistent);
                threads.push(std::thread::spawn(move || {
                    for _ in 0..rounds {
                        let captured = socket.storage.capture();
                        for index in 0..removers {
                            let namespace = namespace(index);
                            let (database, collection) = namespace
                                .split_once('.')
                                .expect("the namespaces of this test carry both halves");
                            if captured.shard_keys.key_of(&namespace).is_some()
                                && captured.documents.collection(database, collection).is_none()
                            {
                                inconsistent
                                    .lock()
                                    .unwrap_or_else(::std::sync::PoisonError::into_inner)
                                    .push(namespace);
                            }
                        }
                    }
                    finished.fetch_add(1, Ordering::SeqCst);
                }));
            }
            let all_finished = poll_until(|| finished.load(Ordering::SeqCst) == removers + takers);
            assert!(
                all_finished,
                "case {case}: expected all {} paths to complete, got {} of them",
                removers + takers,
                finished.load(Ordering::SeqCst)
            );
            for thread in threads {
                thread
                    .join()
                    .unwrap_or_else(|_| panic!("case {case}: every path must complete"));
            }

            let seen = inconsistent
                .lock()
                .unwrap_or_else(::std::sync::PoisonError::into_inner)
                .clone();
            assert!(
                seen.is_empty(),
                "case {case}: every capture carries one instant of the cluster, so every sharded \
                 namespace it names is a collection its documents hold, got {seen:?}"
            );
        }
    }
}
