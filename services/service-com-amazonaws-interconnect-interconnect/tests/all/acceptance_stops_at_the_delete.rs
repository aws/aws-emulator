// SPDX-License-Identifier: CC0-1.0

//! An `activationKey` whose connection a `DeleteConnection` has been made on names
//! nothing, and keeps naming nothing however long the caller waits.
//!
//! The RULE under test: a partner-portal `activationKey` is a handle whose whole
//! subject is the connectivity one connection provides, so from the moment a
//! `DeleteConnection` is made on that connection the key resolves to no proposal —
//! for EVERY operation whose only handle it is, the acceptance as much as the read —
//! and each is answered with the modelled absent-resource error in the wording an
//! unresolvable key carries. Because the key stopped naming a resource at the delete,
//! whether the store still HOLDS the terminal record (it stays readable by its
//! identifier until its retention elapses) changes nothing a caller can observe: one
//! and the same well-formed request is answered identically before and after the
//! clock-driven pass drops the record and its reverse-index entries.
//!
//! Every assertion is checked over a TABLE whose rows differ in the Region the request
//! is signed for, the environment and bandwidth the proposal was placed on, the gateway
//! the acceptance selects, whether the proposal had already been ACCEPTED before the
//! delete (so the replay path is covered as well as the first acceptance), and the
//! description and tags the acceptance carries — and each row walks its ONE connection
//! through every stage of the tear-down, so the three answers compared for equality come
//! from a byte-identical request.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Map, Value};

use service_com_amazonaws_interconnect_interconnect::state::{
    proposal_not_retrievable_message, service_state,
};

use crate::emulator::{code, message, placements_in, remote_account_for, text, Emulator};

/// The Regions the rows sign their requests for, so the rule holds across the Region a
/// proposal belongs to as well as across the tear-down.
const REGIONS: [&str; 2] = ["us-east-1", "eu-west-1"];

/// The gateways the rows attach to: an attach point IS a Direct Connect gateway of the
/// account, so the suite creates its own and the rows differ in which one the proposal
/// was created on and which one its acceptance selects.
const GATEWAY_ROWS: [(&str, Option<i64>); 2] =
    [("ic-stops-at-delete-a", None), ("ic-stops-at-delete-b", Some(64_513))];

/// The error this service models for a handle that resolves to no resource.
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// The transient `ConnectionState` a `DeleteConnection` hands a connection to the clock
/// in ("deleting: The connection is being deleted").
const DELETING_STATE: &str = "deleting";

/// The terminal `ConnectionState` a settled `DeleteConnection` leaves ("deleted: The
/// connection has been deleted").
const DELETED_STATE: &str = "deleted";

/// A well-formed `activationKey` no portal ever issued: base64 text, because the
/// encoding is what makes a value an activation key at all, so a key that merely names
/// nothing has to be well formed to reach the resolution.
const NEVER_ISSUED_KEY: &str = "bm9Qb3J0YWxFdmVySXNzdWVkVGhpcw";

/// How far the tear-down has run when a row makes its acceptance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// The delete has been made and the clock has not settled it yet: the record is
    /// still held, in the transient tear-down state.
    DeleteMade,
    /// The clock has settled the tear-down: the record is still held, in its terminal
    /// state, and still readable by its identifier.
    TornDown,
    /// The record's retention has elapsed, so the store's own clock-driven pass has
    /// dropped it together with its reverse-index entries.
    Evicted,
}

/// Each stage, in the order one connection passes through them.
const STAGES: [Stage; 3] = [Stage::DeleteMade, Stage::TornDown, Stage::Evicted];

/// One row: the proposal to create, and the acceptance to make on it after the delete.
#[derive(Debug, Clone)]
struct Row {
    region: &'static str,
    /// The `(environmentId, bandwidth)` the proposal was placed on.
    placement: (String, String),
    /// The gateway the proposal's connection was created on.
    created_on: String,
    /// The gateway the acceptance selects.
    accept_on: String,
    /// Whether the proposal was ACCEPTED before the delete was made, so the acceptance
    /// the row then repeats is the replay of one already made rather than a first one.
    accepted_first: bool,
    /// The optional description the acceptance supplies.
    description: Option<String>,
    /// The tags the acceptance asks to associate with the resulting Connection.
    tags: BTreeMap<String, String>,
}

impl Row {
    fn label(&self) -> String {
        format!(
            "{} / {} / {} / accepted first: {}",
            self.placement.0, self.placement.1, self.region, self.accepted_first
        )
    }

    fn attach_point(&self) -> Value {
        json!({ "directConnectGateway": self.accept_on })
    }
}

/// The table, built from the live seeded catalog of each row's own Region: an
/// Environment belongs to the Region whose connections it produces, so a row's
/// placement is taken from the endpoint it signs for.
async fn table(emulator: &Emulator, gateways: &[String]) -> Vec<Row> {
    let mut rows = Vec::new();
    for (seed, region) in REGIONS.iter().enumerate() {
        let placements = placements_in(emulator, region).await;
        for turn in 0..2 {
            let index = (seed + turn) % placements.len();
            rows.push(Row {
                region,
                placement: placements[index].clone(),
                created_on: gateways[turn % gateways.len()].clone(),
                accept_on: gateways[(turn + 1) % gateways.len()].clone(),
                accepted_first: turn == 1,
                description: if turn == 0 {
                    None
                } else {
                    Some(format!("accepted before the delete {seed}"))
                },
                tags: if turn == 0 {
                    BTreeMap::new()
                } else {
                    BTreeMap::from([("stage".to_string(), format!("row-{seed}"))])
                },
            });
        }
    }
    rows
}

/// `CreateConnection` for one row, answering the stored `Connection` — the proposal
/// whose activation key every acceptance below is made with.
async fn create_proposal(emulator: &Emulator, row: &Row) -> Value {
    let mut request = Map::new();
    request.insert("environmentId".to_string(), json!(row.placement.0));
    request.insert("bandwidth".to_string(), json!(row.placement.1));
    request.insert(
        "attachPoint".to_string(),
        json!({ "directConnectGateway": row.created_on }),
    );
    request.insert(
        "description".to_string(),
        json!(format!("proposal on {}", row.created_on)),
    );
    let environment = emulator
        .environment_in(row.region, &row.placement.0)
        .await;
    if let Some(remote_account) = remote_account_for(&environment) {
        request.insert("remoteAccount".to_string(), remote_account);
    }
    let created = emulator
        .ic_ok_in(row.region, "CreateConnection", Value::Object(request))
        .await;
    created["connection"].clone()
}

/// The `AcceptConnectionProposal` body a row sends — the SAME body before and after
/// every stage of the tear-down, so what the stages are compared on is one request.
fn accept_request(activation_key: &str, row: &Row) -> Value {
    let mut request = Map::new();
    request.insert("activationKey".to_string(), json!(activation_key));
    request.insert("attachPoint".to_string(), row.attach_point());
    if let Some(description) = &row.description {
        request.insert("description".to_string(), json!(description));
    }
    if !row.tags.is_empty() {
        request.insert("tags".to_string(), json!(row.tags));
    }
    Value::Object(request)
}

/// What one request was answered with: the triple a client branches on.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Answer {
    status: u16,
    code: String,
    message: String,
}

impl Answer {
    fn of((status, body): (u16, Value)) -> Self {
        Self {
            status,
            code: code(&body),
            message: message(&body),
        }
    }

    /// Whether this answer carries the modelled error shape `shape`, which the wire's
    /// `__type` may name namespace-qualified.
    fn carries(&self, shape: &str) -> bool {
        self.code.contains(shape)
    }

    /// Everything about this answer a caller must be answered identically with,
    /// whatever the clock did to the record in between.
    fn check(&self, case: &str) {
        assert_eq!(
            self.status, 400,
            "case {case:?}: expected HTTP 400 for a key that names no proposal, got {self:?}"
        );
        assert!(
            self.carries(NOT_FOUND_CODE),
            "case {case:?}: expected {NOT_FOUND_CODE}, got {:?}",
            self.code
        );
        assert_eq!(
            self.message,
            proposal_not_retrievable_message(),
            "case {case:?}: expected the unresolvable-key wording, got {:?}",
            self.message
        );
    }
}

/// `AcceptConnectionProposal`, as the triple above.
async fn accept(emulator: &Emulator, row: &Row, activation_key: &str) -> Answer {
    Answer::of(
        emulator
            .ic_in(
                row.region,
                "AcceptConnectionProposal",
                accept_request(activation_key, row),
            )
            .await,
    )
}

/// `DescribeConnectionProposal` for the same key, as the same triple — the sibling
/// operation whose only handle on the proposal is that key.
async fn describe(emulator: &Emulator, region: &str, activation_key: &str) -> Answer {
    Answer::of(
        emulator
            .ic_in(
                region,
                "DescribeConnectionProposal",
                json!({ "activationKey": activation_key }),
            )
            .await,
    )
}

/// Make the terminal record's retention ELAPSED, then let the store's own clock-driven
/// pass act on it, and assert it really has left the store with its activation-key
/// entry.
///
/// The retention is five minutes, which no test waits out: what the store holds is the
/// instant the record falls due, so bringing that instant into the past is the same
/// thing the wall clock does, and the eviction itself is the service's own
/// (`materialise_due_transitions`, run at the top of every connection operation).
async fn evict(
    emulator: &Emulator,
    engine: &engine::InMemoryEngine,
    region: &str,
    identifier: &str,
    activation_key: &str,
    case: &str,
) {
    {
        let state = service_state(engine).expect("the Interconnect store is mounted on this engine");
        let mut store = state.lock();
        let stored = store
            .connections
            .get_mut(identifier)
            .unwrap_or_else(|| panic!("case {case:?}: the terminal record is still held"));
        stored.evict_due = Some(Instant::now());
    }
    // Any connection operation runs the pass; this one touches no record of its own.
    emulator
        .ic_ok_in(region, "ListConnections", json!({ "maxResults": 100 }))
        .await;
    let state = service_state(engine).expect("the Interconnect store is mounted on this engine");
    let store = state.lock();
    assert!(
        !store.connections.contains_key(identifier),
        "case {case:?}: expected the elapsed retention to drop the record, the store still holds it"
    );
    assert!(
        !store.activation_keys.contains_key(activation_key),
        "case {case:?}: expected the record's activation-key entry to go with it"
    );
}

// ---------------------------------------------------------------------------
// The key stops naming a proposal at the delete, not at the eviction
// ---------------------------------------------------------------------------

/// RULE: once a `DeleteConnection` has been made on a connection, its `activationKey`
/// resolves to no proposal, so `AcceptConnectionProposal` answers the modelled
/// absent-resource error in the wording an unresolvable key carries — the same answer
/// the sibling read of that key gives, the same answer a key no portal ever issued
/// gets, and the same answer before and after the store drops the terminal record.
#[tokio::test]
async fn an_activation_key_names_no_proposal_once_the_delete_has_been_made() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let emulator = Emulator::on_engine(Arc::clone(&engine));
    let gateways = emulator.ready_gateways(&GATEWAY_ROWS).await;
    let rows = table(&emulator, &gateways).await;
    assert!(
        rows.len() >= REGIONS.len() * 2,
        "the table must cover both Regions with and without a prior acceptance, got {} rows",
        rows.len()
    );

    for row in &rows {
        let label = row.label();
        let proposal = create_proposal(&emulator, row).await;
        let activation_key = text(&proposal, "activationKey");
        let identifier = text(&proposal, "id");

        if row.accepted_first {
            let made = emulator
                .ic_in(
                    row.region,
                    "AcceptConnectionProposal",
                    accept_request(&activation_key, row),
                )
                .await;
            assert_eq!(
                made.0, 200,
                "setup {label:?}: expected the first acceptance to be made, got {} with {:?}",
                made.0, made.1
            );
        }

        emulator
            .ic_ok_in(
                row.region,
                "DeleteConnection",
                json!({ "identifier": identifier }),
            )
            .await;

        // One connection, walked through every stage of the tear-down, answering the
        // very same request at each of them.
        let mut answers: Vec<(Stage, Answer)> = Vec::new();
        for stage in STAGES {
            let case = format!("{label} / {stage:?}");
            let held = match stage {
                Stage::DeleteMade => Some(
                    // The delete has been made; whether the clock has settled it yet is
                    // not this row's business, so the record is read as it is.
                    emulator
                        .ic_ok_in(
                            row.region,
                            "GetConnection",
                            json!({ "identifier": identifier }),
                        )
                        .await["connection"]
                        .clone(),
                ),
                Stage::TornDown => Some(
                    // The harness's own poll for a state the clock owes, which waits for
                    // the condition rather than for a span.
                    emulator
                        .connection_in_state(row.region, &identifier, DELETED_STATE)
                        .await,
                ),
                Stage::Evicted => {
                    evict(
                        &emulator,
                        &engine,
                        row.region,
                        &identifier,
                        &activation_key,
                        &case,
                    )
                    .await;
                    None
                }
            };
            if let Some(held) = &held {
                let state = text(held, "state");
                assert!(
                    state == DELETING_STATE || state == DELETED_STATE,
                    "case {case:?}: expected the record to report a tear-down state, got {state:?}"
                );
            }

            let answered = accept(&emulator, row, &activation_key).await;
            answered.check(&case);
            // The refusal reproduces neither the `@sensitive` key nor the connection it
            // used to name: the key names no resource, so there is none to report.
            assert!(
                !answered.message.contains(&activation_key)
                    && !answered.message.contains(&identifier),
                "case {case:?}: expected the refusal to name neither the key nor the connection, got {:?}",
                answered.message
            );

            // The sibling operation whose only handle is the same key answers
            // identically: one key, one resolution.
            let described = describe(&emulator, row.region, &activation_key).await;
            assert_eq!(
                described, answered,
                "case {case:?}: expected the read of the same key to answer as the acceptance did, got {described:?}"
            );

            // And the refused acceptance wrote nothing: the record the store still
            // holds is exactly as it was read.
            if let Some(held) = held {
                let after = emulator
                    .ic_ok_in(
                        row.region,
                        "GetConnection",
                        json!({ "identifier": identifier }),
                    )
                    .await["connection"]
                    .clone();
                assert_eq!(
                    after["attachPoint"], held["attachPoint"],
                    "case {case:?}: expected the refused acceptance to apply no attach point, got {:?}",
                    after["attachPoint"]
                );
                assert_eq!(
                    after["tags"], held["tags"],
                    "case {case:?}: expected the refused acceptance to write no tags, got {:?}",
                    after["tags"]
                );
            }

            answers.push((stage, answered));
        }

        // The whole point: the answer did not move as the clock carried the record out
        // of the store.
        let first = answers[0].1.clone();
        for (stage, answered) in &answers {
            assert_eq!(
                *answered, first,
                "case {label:?}: expected {stage:?} to answer as the delete's own stage did ({first:?}), got {answered:?}"
            );
        }
    }

    // The baseline the rule equates a deleted proposal's key with: a well-formed key no
    // portal ever issued, answered by both operations the same way.
    for region in REGIONS {
        let row = Row {
            region,
            placement: ("unused".to_string(), "unused".to_string()),
            created_on: gateways[0].clone(),
            accept_on: gateways[0].clone(),
            accepted_first: false,
            description: None,
            tags: BTreeMap::new(),
        };
        let case = format!("{region} / a key no portal issued");
        let answered = accept(&emulator, &row, NEVER_ISSUED_KEY).await;
        answered.check(&case);
        let described = describe(&emulator, region, NEVER_ISSUED_KEY).await;
        assert_eq!(
            described, answered,
            "case {region:?} / a key no portal issued: expected the read to answer as the acceptance did, got {described:?}"
        );
    }
}
