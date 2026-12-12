// SPDX-License-Identifier: CC0-1.0

//! The `ConnectorState` values `DeleteEntitlement` resolves its `connectorId` in, end to
//! end over awsJson1_0.
//!
//! The rule under test: a `connectorId` carried by a request that only REPORTS or REMOVES
//! the records that connector tracked resolves against every connector record the
//! environment still holds — anything short of the terminal `DELETED` state — so the two
//! operations that address entitlements through the handle, `ListVmEntitlements` and
//! `DeleteEntitlement`, resolve exactly the same records; only a request that acts THROUGH
//! the connector's connection to its appliance (`CreateEntitlement`,
//! `UpdateEnvironmentConnector`) needs a record whose teardown has not started. Where it
//! comes from:
//!
//! * "A service resource associated with the request could not be found. The resource
//!   might not be specified correctly, or it may have a `state` of `DELETED`"
//!   (`ResourceNotFoundException` doc) — `DELETED` is the state that makes a handle resolve
//!   to nothing, and `ConnectorState` declares `DELETING` beside it
//!   (`smithy_query(query="shape", shape="ConnectorState")`), a state in which
//!   `ListEnvironmentConnectors` still reports the record and in which its connector type
//!   is not free for a new connector.
//! * "Deleting an entitlement stops usage tracking for the specified virtual machines"
//!   (`DeleteEntitlement` doc) and "A list of the deleted entitlements"
//!   (`DeleteEntitlementResponse$entitlements` doc): the call takes records out of this
//!   service's store, so it needs the records the handle selects and not the appliance
//!   those records were tracked through.
//! * An accepted `DeleteEnvironment` moves the environment's connectors to `DELETING` and
//!   stops its entitlements in place, KEEPING the records
//!   (`tests/all/environment_deletion_cascade.rs` owns that cascade), and
//!   `tests/all/list_vm_entitlements_connector.rs` pins that those kept records are still
//!   reported through that connector — so they are still removable through it.
//! * `VmEntitlement$stoppedAt` is "The date and time that the entitlement stopped": a
//!   record that had already stopped keeps the instant it stopped at, because removing it
//!   from the store does not stop tracking a second time.
//!
//! The rows span the whole modelled `ConnectorState` catalog, taken from the catalog this
//! crate generates from the model, so the table and the model cannot drift apart. The
//! harness (`emulator`, `call`, `settle`) is `environment_lifecycle`'s, the
//! environment-with-a-vCenter-connector setup is `entitlement_connector`'s, and the
//! store-seeding helper is `list_vm_entitlements_connector`'s, so every assertion is
//! driven the way a client drives the service: `POST /` with
//! `X-Amz-Target: AmazonElasticVMwareService.<Operation>`.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_evs_amazonelasticvmwareservice as evs;

use crate::delete_entitlement::{delete_request, entitle, entitlements, list_all, vms};
use crate::entitlement_connector::environment_with_vcenter_connector;
use crate::environment_deletion_cascade::epoch_millis;
use crate::environment_lifecycle::{call, emulator, error_type, settle, Emulator};
use crate::list_vm_entitlements_connector::force_connector_state;

/// Every `ConnectorState` the model declares, from the catalog this crate generated from
/// the model (`smithy_query(query="shape", shape="ConnectorState")`) — the whole class the
/// resolution rule is stated over.
const CONNECTOR_STATES: &[&str] = evs::ops::types::CONNECTOR_STATE_VALUES;

/// The only `EntitlementType` the model declares
/// (`smithy_query(query="shape", shape="EntitlementType")`).
const WINDOWS_SERVER: &str = "WINDOWS_SERVER";

/// The status a stopped entitlement is reported in
/// (`smithy_query(query="shape", shape="EntitlementStatus")`).
const DELETED: &str = "DELETED";

/// A `ListVmEntitlements` request for one environment and connector.
fn list_request(environment_id: &str, connector_id: &str) -> Value {
    json!({
        "environmentId": environment_id,
        "connectorId": connector_id,
        "entitlementType": WINDOWS_SERVER,
    })
}

/// What this service's store holds for one environment's entitlements: the status and the
/// instant tracking stopped at, by virtual machine.
///
/// The store rather than the wire, because the rows in which the handle resolves to
/// nothing are exactly the ones no listing can be addressed through — the store is what
/// shows that a refused delete removed nothing.
fn stored_entitlements(
    router: &Emulator,
    case: &str,
    environment_id: &str,
) -> BTreeMap<String, (String, Option<i64>)> {
    let state = evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let store = state.lock();
    store
        .environments
        .get(environment_id)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds the environment {environment_id}"))
        .entitlements
        .values()
        .map(|entitlement| {
            (
                entitlement.vm_id.clone(),
                (entitlement.status.clone(), entitlement.stopped_at_ms),
            )
        })
        .collect()
}

/// Assert `status`/`body` is this service's refusal of a connector handle that resolves to
/// nothing: HTTP 400, a `ResourceNotFoundException`, and the connector the REQUEST named
/// reported as the missing resource.
fn assert_connector_not_found(case: &str, connector_id: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} {body}"
    );
    assert_eq!(
        error_type(body).rsplit(['#', '/']).next().unwrap_or(""),
        "ResourceNotFoundException",
        "case {case:?}: expected a ResourceNotFoundException, got {}",
        error_type(body)
    );
    assert_eq!(
        body["resourceType"],
        json!("connector"),
        "case {case:?}: unexpected resourceType, got {body}"
    );
    assert_eq!(
        body["resourceId"],
        json!(connector_id),
        "case {case:?}: resourceId must echo the handle the request named, got {body}"
    );
    assert!(
        body["entitlements"].is_null(),
        "case {case:?}: a refusal reports no entitlement, got {body}"
    );
}

#[tokio::test]
async fn the_delete_resolves_a_connector_in_every_modelled_state_but_deleted() {
    // One row per modelled `ConnectorState`, so the table spans the whole class the rule
    // is stated over: in every state but the terminal one the handle resolves and the
    // records it selects are removed, and in `DELETED` it resolves to nothing and nothing
    // is removed. Each row also asserts the READ of the same handle answers the same way,
    // which is the parity the two operations owe each other.
    let router = emulator();
    assert!(
        CONNECTOR_STATES.contains(&evs::state::CONNECTOR_DELETED),
        "the modelled catalog must declare the terminal state, got {CONNECTOR_STATES:?}"
    );
    assert!(
        CONNECTOR_STATES.contains(&evs::state::CONNECTOR_DELETING),
        "the modelled catalog must declare the teardown state, got {CONNECTOR_STATES:?}"
    );

    let held = vms(&["vm-1", "vm-2"]);
    for state in CONNECTOR_STATES {
        let case = format!("a connector whose state is {state}");
        let (environment, connector) = environment_with_vcenter_connector(&router, &case).await;
        entitle(&router, &case, &environment, &connector, &held).await;
        // The entitlements' own validation is settled, so each record is tracking before
        // the call under test arrives — settled without sleeping for the span.
        settle(&router);
        force_connector_state(&router, &environment, &connector, state);

        let (list_status, list_body) = call(
            &router,
            "ListVmEntitlements",
            &list_request(&environment, &connector),
        )
        .await;
        let (status, body) = call(
            &router,
            "DeleteEntitlement",
            &delete_request(&environment, &connector, &held),
        )
        .await;

        if *state == evs::state::CONNECTOR_DELETED {
            assert_connector_not_found(&case, &connector, status, &body);
            // The parity: the read refuses the same handle for the same reason.
            assert_connector_not_found(
                &format!("{case}, read"),
                &connector,
                list_status,
                &list_body,
            );
            let stored = stored_entitlements(&router, &case, &environment);
            assert_eq!(
                stored.keys().cloned().collect::<Vec<String>>(),
                held,
                "case {case:?}: a refused delete must remove nothing, got {stored:?}"
            );
            continue;
        }

        assert_eq!(
            list_status, 200,
            "case {case:?}: a record this service still reports resolves for the read, got \
             {list_status} {list_body}"
        );
        assert_eq!(
            entitlements(&case, &list_body).len(),
            held.len(),
            "case {case:?}: the read reports every record the connector tracked, got {list_body}"
        );
        assert_eq!(
            status, 200,
            "case {case:?}: the same record resolves for the delete, got {status} {body}"
        );
        let removed = entitlements(&case, &body);
        assert_eq!(
            removed.len(),
            held.len(),
            "case {case:?}: every record the handle selects is removed, got {body}"
        );
        for entry in &removed {
            assert_eq!(
                entry["status"],
                json!(DELETED),
                "case {case:?}: a removed record is reported stopped, got {entry}"
            );
            assert_eq!(
                entry["connectorId"],
                json!(connector),
                "case {case:?}: a removed record carries the connector it was tracked \
                 through, got {entry}"
            );
        }
        // Round trip: the records are gone from the store, so the read reports none.
        let stored = stored_entitlements(&router, &case, &environment);
        assert!(
            stored.is_empty(),
            "case {case:?}: the delete must take the records out of the store, got {stored:?}"
        );
        let listed = list_all(&router, &case, &environment, &connector).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: nothing is reported through the connector any more, got {listed:?}"
        );
    }
}

#[tokio::test]
async fn the_entitlements_an_environment_deletion_stopped_are_removable_through_its_connector() {
    // The same rule reached the way a caller reaches it, with no state seeded: an accepted
    // environment deletion moves the connector to DELETING and stops the entitlements in
    // place, KEEPING them. The read reports those kept records, so the delete that removes
    // them resolves the very same handle — and reports the instant they stopped at, which
    // the deletion stamped, not a fresh one.
    let router = emulator();
    let case = "an environment whose deletion has been accepted";
    let (environment, connector) = environment_with_vcenter_connector(&router, case).await;
    let held = vms(&["vm-1", "vm-2"]);
    entitle(&router, case, &environment, &connector, &held).await;
    settle(&router);

    let (status, body) = call(
        &router,
        "DeleteEnvironment",
        &json!({ "environmentId": &environment }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the environment delete expected 200, got {status} {body}"
    );
    assert_eq!(
        body["environment"]["environmentState"],
        json!("DELETING"),
        "case {case:?}: the deletion is accepted and in flight, got {body}"
    );

    // What the read reports through the DELETING connector: both records, stopped in place.
    let reported = list_all(&router, case, &environment, &connector).await;
    let stops: BTreeMap<String, i64> = reported
        .iter()
        .map(|entry| {
            let vm_id = entry["vmId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no vmId in {entry}"))
                .to_string();
            assert_eq!(
                entry["status"],
                json!(DELETED),
                "case {case:?}: the deletion stopped every entitlement in place, got {entry}"
            );
            (vm_id, epoch_millis(&entry["stoppedAt"]))
        })
        .collect();
    assert_eq!(
        stops.keys().cloned().collect::<Vec<String>>(),
        held,
        "case {case:?}: the stopped records are kept and reported, got {reported:?}"
    );

    // The delete of ONE of them: the handle resolves, exactly as it did for the read.
    let named = vms(&["vm-1"]);
    let (status, body) = call(
        &router,
        "DeleteEntitlement",
        &delete_request(&environment, &connector, &named),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the delete of a kept record expected 200, got {status} {body}"
    );
    let removed = entitlements(case, &body);
    assert_eq!(
        removed.len(),
        1,
        "case {case:?}: the record the request named is the one removed, got {body}"
    );
    assert_eq!(
        removed[0]["vmId"],
        json!("vm-1"),
        "case {case:?}: the removal reports the record the request named, got {body}"
    );
    assert_eq!(
        epoch_millis(&removed[0]["stoppedAt"]),
        stops["vm-1"],
        "case {case:?}: a record that had already stopped keeps the instant it stopped at \
         ({}), got {}",
        stops["vm-1"],
        removed[0]
    );

    // It is gone from the store, and the record the delete did not name is still there.
    let stored = stored_entitlements(&router, case, &environment);
    assert_eq!(
        stored.keys().cloned().collect::<Vec<String>>(),
        vms(&["vm-2"]),
        "case {case:?}: the delete removed exactly the record it named, got {stored:?}"
    );
    assert_eq!(
        stored["vm-2"].1,
        Some(stops["vm-2"]),
        "case {case:?}: the record left behind keeps the stop the deletion stamped, got \
         {stored:?}"
    );

    // And the repeat removes nothing: the end state it asks for already holds.
    let (status, body) = call(
        &router,
        "DeleteEntitlement",
        &delete_request(&environment, &connector, &named),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the repeat expected 200, got {status} {body}"
    );
    assert!(
        entitlements(case, &body).is_empty(),
        "case {case:?}: the repeat removes nothing, got {body}"
    );
}
