// SPDX-License-Identifier: CC0-1.0

//! The ONE step that starts a child record's teardown, driven through every call site that
//! applies it.
//!
//! THE RULE, stated once on the record that carries it
//! (`evs::state::StoredConnector::start_teardown`, and its host counterpart
//! `evs::state::StoredHost::start_teardown`): starting the teardown of a child record of an
//! environment is one state change made of three inseparable moves — the record goes to
//! `DELETING`, its `modifiedAt` is dated through the guard every change a handler APPLIES
//! to a record of its own goes through (`evs::state::applied_change_at_ms`, so the stamp is
//! strictly later than whatever the record carried and the record STATES the change), and
//! the clock is owed the terminal `DELETED` the teardown ends at. A record whose teardown
//! has already started is left exactly as it stands. Every call site hands that one step
//! the owed change and the instant the change was applied, and decides nothing else.
//!
//! What the rule generalises over, and so what this suite spans: the call sites that start
//! a teardown — the delete addressed to one connector, the deletion of the environment that
//! holds it (which starts the teardown of every connector it takes with it), and the delete
//! addressed to one host — crossed with the stamp the record already carries, which is what
//! the middle move decides: a stamp a long while behind the change, one inside the very
//! millisecond the change is applied in, and one standing ahead of the wall clock.
//!
//! Every response member is the one it always was: this suite reads the records a client
//! reads, through the operations a client calls, and the sibling suites
//! (`tests/all/connector_deletion.rs`, `tests/all/environment_deletion_cascade_stamp.rs`,
//! `tests/all/host_deletion.rs`, `tests/all/host_teardown_line.rs`) pin the surrounding
//! behaviour unchanged.

use serde_json::{json, Value};
use service_com_amazonaws_evs_amazonelasticvmwareservice as evs;

use crate::connector_deletion::create_connector;
use crate::environment_health_checks::add_host;
use crate::environment_lifecycle::{
    call, create_settled, emulator, error_type, settle, Emulator, CREDENTIAL_SECRETS,
};

/// The `ConnectorType` the connectors here are created with — one is enough, the rule
/// being about the record's lifecycle and not about which appliance it connects to
/// (`tests/all/connector_deletion.rs` spans the modelled catalog).
const VCENTER: &str = "VCENTER";

/// The instance type the hosts here are built on, one the service offers
/// (`tests/all/host_instance_type_catalogue.rs` spans that catalog).
const HOST_INSTANCE_TYPE: &str = "i4i.metal";

/// Where the stamp a record already carries stands against the instant the teardown is
/// applied, as a millisecond offset from the wall clock the delete reads: the three
/// positions the middle move of the step has to date correctly.
const STAMP_POSITIONS: &[(&str, i64)] = &[
    ("a stamp a long while behind the change", -86_400_000),
    ("a stamp inside the millisecond the change is applied in", 0),
    ("a stamp standing ahead of the wall clock", 2_000),
];

/// What the three moves of the step left on one stored record: the state it is in, the
/// instant it is dated at, and the terminal state the clock is owed for it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Teardown {
    state: String,
    modified_at_ms: i64,
    owed: Option<String>,
}

/// The stored connector's three moves, read out of this service's own store.
fn connector_teardown(router: &Emulator, environment: &str, connector_id: &str) -> Teardown {
    let state = evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let store = state.lock();
    let stored = store
        .environments
        .get(environment)
        .unwrap_or_else(|| panic!("the store holds the environment {environment}"))
        .connectors
        .get(connector_id)
        .unwrap_or_else(|| panic!("the environment holds the connector {connector_id}"));
    Teardown {
        state: stored.state.clone(),
        modified_at_ms: stored.modified_at_ms,
        owed: stored.pending.as_ref().map(|pending| pending.state.to_string()),
    }
}

/// The stored host's three moves, read the same way.
fn host_teardown(router: &Emulator, environment: &str, host_name: &str) -> Teardown {
    let state = evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let store = state.lock();
    let stored = store
        .environments
        .get(environment)
        .unwrap_or_else(|| panic!("the store holds the environment {environment}"))
        .hosts
        .get(host_name)
        .unwrap_or_else(|| panic!("the environment holds the host {host_name}"));
    Teardown {
        state: stored.state.clone(),
        modified_at_ms: stored.modified_at_ms,
        owed: stored
            .pending
            .as_ref()
            .map(|pending| pending.status.to_string()),
    }
}

/// Date the stored connector `offset_ms` from the wall clock, owing nothing, and answer the
/// stamp it now carries — the stamp the step has to date the change past.
fn seed_connector_stamp(
    router: &Emulator,
    environment: &str,
    connector_id: &str,
    offset_ms: i64,
) -> i64 {
    let state = evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let mut store = state.lock();
    let stored = store
        .environments
        .get_mut(environment)
        .unwrap_or_else(|| panic!("the store holds the environment {environment}"))
        .connectors
        .get_mut(connector_id)
        .unwrap_or_else(|| panic!("the environment holds the connector {connector_id}"));
    stored.modified_at_ms = evs::state::now_ms() + offset_ms;
    stored.pending = None;
    stored.modified_at_ms
}

/// The host counterpart of [`seed_connector_stamp`].
fn seed_host_stamp(router: &Emulator, environment: &str, host_name: &str, offset_ms: i64) -> i64 {
    let state = evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let mut store = state.lock();
    let stored = store
        .environments
        .get_mut(environment)
        .unwrap_or_else(|| panic!("the store holds the environment {environment}"))
        .hosts
        .get_mut(host_name)
        .unwrap_or_else(|| panic!("the environment holds the host {host_name}"));
    stored.modified_at_ms = evs::state::now_ms() + offset_ms;
    stored.pending = None;
    stored.modified_at_ms
}

/// A timestamp a response reports, in the epoch milliseconds the record stores — so the
/// record a client reads can be compared with the record the store holds.
fn reported_ms(case: &str, record: &Value) -> i64 {
    let seconds = record["modifiedAt"]
        .as_f64()
        .unwrap_or_else(|| panic!("case {case:?}: no modifiedAt timestamp in {record}"));
    (seconds * 1_000.0).round() as i64
}

/// The three moves the step must have left, whichever call site applied it.
fn assert_step_applied(
    case: &str,
    carried_ms: i64,
    applied: &Teardown,
    deleting: &str,
    deleted: &str,
) {
    assert_eq!(
        applied.state, deleting,
        "case {case:?}: expected the record to move to {deleting}, got {}",
        applied.state
    );
    assert!(
        applied.modified_at_ms > carried_ms,
        "case {case:?}: expected a stamp stating the change, later than the {carried_ms} the \
         record carried, got {}",
        applied.modified_at_ms
    );
    assert_eq!(
        applied.owed.as_deref(),
        Some(deleted),
        "case {case:?}: expected the clock to be owed {deleted}, got {:?}",
        applied.owed
    );
}

/// Create one environment holding one settled connector, and answer both ids.
async fn environment_with_settled_connector(router: &Emulator, case: &str) -> (String, String) {
    let environment = create_settled(router, None).await;
    let created = create_connector(
        router,
        case,
        &environment,
        VCENTER,
        "vcenter.evs.example.com",
        CREDENTIAL_SECRETS[0],
    )
    .await;
    let connector_id = created["connectorId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no connectorId in {created}"))
        .to_string();
    // The connection the create started is established, so the record under test is a
    // settled one owing nothing.
    settle(router);
    (environment, connector_id)
}

#[tokio::test]
async fn the_per_connector_delete_applies_the_shared_teardown_step() {
    let router = emulator();

    for (position, offset_ms) in STAMP_POSITIONS {
        let case = format!("DeleteEnvironmentConnector against {position}");
        let (environment, connector_id) = environment_with_settled_connector(&router, &case).await;
        let carried_ms = seed_connector_stamp(&router, &environment, &connector_id, *offset_ms);

        let request = json!({ "environmentId": &environment, "connectorId": &connector_id });
        let (status, body) = call(&router, "DeleteEnvironmentConnector", &request).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the delete expected HTTP 200, got {status} ({}) {body}",
            error_type(&body)
        );

        let applied = connector_teardown(&router, &environment, &connector_id);
        assert_step_applied(
            &case,
            carried_ms,
            &applied,
            evs::state::CONNECTOR_DELETING,
            evs::state::CONNECTOR_DELETED,
        );
        // And the response reports exactly the record the step left.
        let reported = body["connector"].clone();
        assert_eq!(
            reported["state"],
            json!(evs::state::CONNECTOR_DELETING),
            "case {case:?}: the delete reports the state it left, got {reported}"
        );
        assert_eq!(
            reported_ms(&case, &reported),
            applied.modified_at_ms,
            "case {case:?}: the delete reports the stamp it left, got {reported}"
        );

        // A record whose teardown has started is left exactly as it stands.
        let (status, body) = call(&router, "DeleteEnvironmentConnector", &request).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the repeated delete expected HTTP 200, got {status} ({}) {body}",
            error_type(&body)
        );
        let repeated = connector_teardown(&router, &environment, &connector_id);
        assert_eq!(
            repeated, applied,
            "case {case:?}: a repeat must restart nothing, got {repeated:?} after {applied:?}"
        );

        // The terminal state the step owed the clock is what the record reaches.
        settle(&router);
        let settled = connector_teardown(&router, &environment, &connector_id);
        assert_eq!(
            settled.state,
            evs::state::CONNECTOR_DELETED,
            "case {case:?}: expected the owed {} to come due, got {}",
            evs::state::CONNECTOR_DELETED,
            settled.state
        );
    }
}

#[tokio::test]
async fn the_environment_deletion_cascade_applies_the_shared_teardown_step() {
    let router = emulator();

    for (position, offset_ms) in STAMP_POSITIONS {
        let case = format!("DeleteEnvironment holding a connector with {position}");
        let (environment, connector_id) = environment_with_settled_connector(&router, &case).await;
        let carried_ms = seed_connector_stamp(&router, &environment, &connector_id, *offset_ms);

        let request = json!({ "environmentId": &environment });
        let (status, body) = call(&router, "DeleteEnvironment", &request).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the environment delete expected HTTP 200, got {status} ({}) {body}",
            error_type(&body)
        );

        let applied = connector_teardown(&router, &environment, &connector_id);
        assert_step_applied(
            &case,
            carried_ms,
            &applied,
            evs::state::CONNECTOR_DELETING,
            evs::state::CONNECTOR_DELETED,
        );
        // And a client reading that connector back sees the record the step left.
        let (status, body) = call(
            &router,
            "ListEnvironmentConnectors",
            &json!({ "environmentId": &environment }),
        )
        .await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the list expected HTTP 200, got {status} ({}) {body}",
            error_type(&body)
        );
        let listed = body["connectors"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no connectors list in {body}"))
            .iter()
            .find(|connector| connector["connectorId"] == json!(connector_id))
            .unwrap_or_else(|| panic!("case {case:?}: no connector {connector_id} in {body}"))
            .clone();
        assert_eq!(
            listed["state"],
            json!(evs::state::CONNECTOR_DELETING),
            "case {case:?}: the list reports the state the cascade left, got {listed}"
        );
        assert_eq!(
            reported_ms(&case, &listed),
            applied.modified_at_ms,
            "case {case:?}: the list reports the stamp the cascade left, got {listed}"
        );

        // A second deletion of the same environment restarts nothing.
        let (status, body) = call(&router, "DeleteEnvironment", &request).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the repeated environment delete expected HTTP 200, got {status} ({}) \
             {body}",
            error_type(&body)
        );
        let repeated = connector_teardown(&router, &environment, &connector_id);
        assert_eq!(
            repeated, applied,
            "case {case:?}: a repeat must restart nothing, got {repeated:?} after {applied:?}"
        );

        settle(&router);
        let settled = connector_teardown(&router, &environment, &connector_id);
        assert_eq!(
            settled.state,
            evs::state::CONNECTOR_DELETED,
            "case {case:?}: expected the owed {} to come due, got {}",
            evs::state::CONNECTOR_DELETED,
            settled.state
        );
    }
}

#[tokio::test]
async fn the_per_host_delete_applies_the_shared_teardown_step() {
    let router = emulator();

    for (index, (position, offset_ms)) in STAMP_POSITIONS.iter().enumerate() {
        let case = format!("DeleteEnvironmentHost against {position}");
        let environment = create_settled(&router, None).await;
        // A DNS hostname is unique across this service's environments, so each case builds
        // its own host.
        let host_name = format!("esx-step-{index}");
        add_host(&router, &case, &environment, &host_name, HOST_INSTANCE_TYPE).await;
        // The ESX host the create started building has joined the environment, so the
        // record under test is a settled one owing nothing.
        settle(&router);
        let carried_ms = seed_host_stamp(&router, &environment, &host_name, *offset_ms);

        let request = json!({ "environmentId": &environment, "hostName": &host_name });
        let (status, body) = call(&router, "DeleteEnvironmentHost", &request).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the delete expected HTTP 200, got {status} ({}) {body}",
            error_type(&body)
        );

        let applied = host_teardown(&router, &environment, &host_name);
        assert_step_applied(
            &case,
            carried_ms,
            &applied,
            evs::state::HOST_DELETING,
            evs::state::HOST_DELETED,
        );
        let reported = body["host"].clone();
        assert_eq!(
            reported["hostState"],
            json!(evs::state::HOST_DELETING),
            "case {case:?}: the delete reports the state it left, got {reported}"
        );
        assert_eq!(
            reported_ms(&case, &reported),
            applied.modified_at_ms,
            "case {case:?}: the delete reports the stamp it left, got {reported}"
        );

        let (status, body) = call(&router, "DeleteEnvironmentHost", &request).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the repeated delete expected HTTP 200, got {status} ({}) {body}",
            error_type(&body)
        );
        let repeated = host_teardown(&router, &environment, &host_name);
        assert_eq!(
            repeated, applied,
            "case {case:?}: a repeat must restart nothing, got {repeated:?} after {applied:?}"
        );

        settle(&router);
        let settled = host_teardown(&router, &environment, &host_name);
        assert_eq!(
            settled.state,
            evs::state::HOST_DELETED,
            "case {case:?}: expected the owed {} to come due, got {}",
            evs::state::HOST_DELETED,
            settled.state
        );
    }
}
