// SPDX-License-Identifier: CC0-1.0

//! How long the window between a control call and the change its clock owes is, driven
//! over the wire.
//!
//! RULE under test: a change this service's clock owes a record falls due a window after
//! the call that filed it long enough that a caller acting STRAIGHT AFTER that call still
//! reads the transient state — whole seconds, not a sub-second window. A caller reaches
//! the transient state (the `INPROGRESS` operation record, and the
//! `REGISTERING`/`STARTING`/`STOPPING` the application takes while it is moving) by making
//! ANOTHER request, so a window that does not cover one more request being answered — on a
//! host answering many at once, not on an idle one — turns every reading of a transient
//! state into a race against how fast the host runs instead of something the service
//! promises.
//!
//! The window is read off the record the call ITSELF filed: `Operation$StartTime` is the
//! instant the call was accepted and `Operation$EndTime` the instant its work fell due, so
//! each row compares two instants the EMULATOR computed and pins nothing about how fast the
//! host runs. Nothing here sleeps for an instant to pass — every wait looks again for the
//! condition it waits on until a generous deadline passes.
//!
//! The rows span what the rule generalises over: every kind of control call of this
//! service whose outcome the clock owes — a registration, a start, a stop, a re-discovery
//! and a settings update — which differ in what they move about the application (its own
//! `Status`, its `DiscoveryStatus`, its settings) and in which member the call answers the
//! filed record's id in.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_ssmsap_ssmsap::state::{
    APPLICATION_STATUS_REGISTERING, APPLICATION_STATUS_STARTING, APPLICATION_STATUS_STOPPING,
    OPERATION_STATUS_INPROGRESS, TRANSITION_SPAN,
};

use crate::application_lifecycle::{valid_registration, Emulator, Reply};

/// The SHORTEST window this service may place a change its clock owes at.
///
/// The transient state exists to be read, and it is read by a further request: the window
/// therefore has to cover one more request being answered by a host that is answering
/// many at once. A sub-second window does not, which is what makes a reading of a
/// transient state a race; whole seconds do. The service's own span
/// ([`TRANSITION_SPAN`]) is at or above this floor, and no reader of this service waits
/// the span out — every one of them looks again until the change it is owed is reported —
/// so a longer span costs a reader nothing but the wait it was already written to make.
const MIN_OWED_WINDOW: Duration = Duration::from_secs(1);

/// How long a change the clock owes is given to come due before the build is called
/// broken. Generous on purpose: nothing in the emulator sleeps for a due instant, so this
/// only stops a broken build polling forever and pins nothing about how fast the host
/// runs.
fn settle_budget() -> Duration {
    TRANSITION_SPAN + Duration::from_secs(60)
}

/// How long each poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// One row: a control call of this service whose outcome the clock owes.
#[derive(Debug)]
struct Row {
    /// How an assertion names the row.
    name: &'static str,
    /// The application id the row drives, its own so that one row's asynchronous work is
    /// never what another row's call is refused for.
    application: &'static str,
    /// The operation's HTTP path, as the model binds it.
    path: &'static str,
    /// Whether the application has to be registered and settled before the row's call:
    /// the registration row's own call is what creates it.
    needs_application: bool,
    /// The `Application$Status` the call leaves the application in while the clock still
    /// owes it the next one, for a call that moves that status at all.
    transient_status: Option<&'static str>,
}

impl Row {
    /// The request body of the row's call.
    fn body(&self) -> Value {
        if self.path == "/register-application" {
            // A registration carries the members registering an application requires,
            // which the harness' own builder assembles.
            return valid_registration(self.application, "HANA");
        }
        if self.path == "/update-application-settings" {
            // A settings update has to name a setting to update: a credential for another
            // database of the same application, which is a change this service files
            // asynchronously like every other control call here.
            return json!({
                "ApplicationId": self.application,
                "CredentialsToAddOrUpdate": [{
                    "DatabaseName": "TNT1",
                    "CredentialType": "ADMIN",
                    "SecretId": "sap/tnt1/admin",
                }],
            });
        }
        json!({"ApplicationId": self.application})
    }
}

/// Every control call of this service that files work the clock owes an outcome for.
const ROWS: &[Row] = &[
    Row {
        name: "a registration",
        application: "HDB-WINDOW-REGISTER",
        path: "/register-application",
        needs_application: false,
        transient_status: Some(APPLICATION_STATUS_REGISTERING),
    },
    Row {
        name: "a start",
        application: "HDB-WINDOW-START",
        path: "/start-application",
        needs_application: true,
        transient_status: Some(APPLICATION_STATUS_STARTING),
    },
    Row {
        name: "a stop",
        application: "HDB-WINDOW-STOP",
        path: "/stop-application",
        needs_application: true,
        transient_status: Some(APPLICATION_STATUS_STOPPING),
    },
    Row {
        name: "a re-discovery",
        application: "HDB-WINDOW-REFRESH",
        path: "/start-application-refresh",
        needs_application: true,
        // A re-discovery moves the application's `DiscoveryStatus`, not its own `Status`.
        transient_status: None,
    },
    Row {
        name: "a settings update",
        application: "HDB-WINDOW-SETTINGS",
        path: "/update-application-settings",
        needs_application: true,
        // An update files what the settings BECOME and leaves the application up.
        transient_status: None,
    },
];

/// `GetApplication` for `id`, required to answer 200.
async fn get_application(emulator: &Emulator, case: &str, id: &str) -> Reply {
    let reply = emulator
        .send("/get-application", json!({"ApplicationId": id}))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from GetApplication, got {reply:?}"
    );
    reply
}

/// `GetOperation` for `operation_id`, required to answer 200.
async fn get_operation(emulator: &Emulator, case: &str, operation_id: &str) -> Reply {
    let reply = emulator
        .send("/get-operation", json!({"OperationId": operation_id}))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from GetOperation, got {reply:?}"
    );
    reply
}

/// Register a HANA application under `id` and look again until the clock owes its
/// registration nothing, so the row's own call is the only work in flight on it.
async fn register_settled(emulator: &Emulator, case: &str, id: &str) {
    let reply = emulator
        .send("/register-application", valid_registration(id, "HANA"))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from RegisterApplication, got {reply:?}"
    );
    let deadline = Instant::now() + settle_budget();
    loop {
        let application = get_application(emulator, case, id).await;
        let status = application.app_str("Status").to_string();
        let discovery = application.app_str("DiscoveryStatus").to_string();
        if status == "ACTIVATED" && discovery == "SUCCESS" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the registration of {id} must settle, it reports \
             {status:?}/{discovery:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Make the row's call and answer the id of the ONE operation record it filed, whichever
/// member the operation models for it (`OperationId` for a registration, a start, a stop
/// and a re-discovery, `OperationIds` for a settings update).
async fn file(emulator: &Emulator, row: &Row) -> String {
    let case = row.name;
    let reply = emulator.send(row.path, row.body()).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from the call that files the work, got {reply:?}"
    );
    if let Some(id) = reply.member("OperationId").and_then(Value::as_str) {
        return id.to_string();
    }
    let ids = reply
        .member("OperationIds")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        ids.len(),
        1,
        "case {case:?}: the call must file one operation record, got {reply:?}"
    );
    ids[0].as_str().unwrap_or_default().to_string()
}

/// One instant the record reports, as restJson1 serializes an epoch timestamp.
fn instant(case: &str, reply: &Reply, member: &str) -> f64 {
    reply
        .op(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case:?}: expected an Operation {member}, got {reply:?}"))
}

/// Look again for the record `operation_id` to report the terminal status the clock owes
/// it, and answer the record reported then.
async fn await_ended(emulator: &Emulator, case: &str, operation_id: &str) -> Reply {
    let deadline = Instant::now() + settle_budget();
    loop {
        let record = get_operation(emulator, case, operation_id).await;
        if record.op_str("Status") != OPERATION_STATUS_INPROGRESS && record.op("EndTime").is_some()
        {
            return record;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the clock owed {operation_id} a terminal status, got {record:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The window between a control call and the change its clock owes is whole seconds wide,
/// measured on the record the call filed: a caller that acts straight after the call is
/// inside it.
#[tokio::test]
async fn an_owed_change_is_due_whole_seconds_after_the_call_that_filed_it() {
    for row in ROWS {
        let case = row.name;
        let emulator = Emulator::new();
        if row.needs_application {
            register_settled(&emulator, case, row.application).await;
        }
        let operation_id = file(&emulator, row).await;
        let ended = await_ended(&emulator, case, &operation_id).await;
        let started_at = instant(case, &ended, "StartTime");
        let ended_at = instant(case, &ended, "EndTime");
        let window = ended_at - started_at;
        assert!(
            window >= MIN_OWED_WINDOW.as_secs_f64(),
            "case {case:?}: expected the filed work to fall due at least {:?} after the call \
             that filed it, got a window of {window} s from {ended:?}",
            MIN_OWED_WINDOW
        );
    }
}

/// The transient state is still there for the request that follows the call: the record
/// the call filed is `INPROGRESS` with no `EndTime`, and an application whose own `Status`
/// the call moves reports the transient one.
#[tokio::test]
async fn the_request_after_a_control_call_still_reads_the_transient_state() {
    for row in ROWS {
        let case = row.name;
        let emulator = Emulator::new();
        if row.needs_application {
            register_settled(&emulator, case, row.application).await;
        }
        let operation_id = file(&emulator, row).await;

        let running = get_operation(&emulator, case, &operation_id).await;
        assert_eq!(
            running.op_str("Status"),
            OPERATION_STATUS_INPROGRESS,
            "case {case:?}: the record of work the clock still owes an outcome is {:?}, got \
             {running:?}",
            OPERATION_STATUS_INPROGRESS
        );
        assert!(
            running.op("EndTime").is_none(),
            "case {case:?}: work that has not ended reports no EndTime, got {running:?}"
        );

        if let Some(expected) = row.transient_status {
            let application = get_application(&emulator, case, row.application).await;
            assert_eq!(
                application.app_str("Status"),
                expected,
                "case {case:?}: expected the transient {expected}, got {application:?}"
            );
        }
    }
}
