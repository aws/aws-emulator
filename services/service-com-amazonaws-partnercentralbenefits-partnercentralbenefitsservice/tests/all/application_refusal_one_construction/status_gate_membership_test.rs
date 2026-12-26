// SPDX-License-Identifier: CC0-1.0

//! The ONE membership test behind every status gate, driven end to end over the wire
//! through one operation per former hand-rolled predicate.
//!
//! The rule under test: whether a stored benefit application's current
//! `BenefitApplicationStatus` admits a change is decided by a single test —
//! `BenefitApplication::status_is_one_of`, handed the operation's own status set and
//! reached through `crate::state::status_change_refusal` — so each gated operation's
//! served/refused split on the wire is exactly what that one test, read from the live
//! record before the call, answers for that set. No status set in this crate is paired
//! with a membership test of its own.
//!
//! The table spans the class rather than one call: all three operations whose change is
//! admitted only by their own set — `UpdateBenefitApplication` (`UPDATABLE_STATUSES`),
//! `SubmitBenefitApplication` (`SUBMITTABLE_STATUSES`) and `RecallBenefitApplication`
//! (`RECALLABLE_STATUSES`), the three that used to carry a predicate each — crossed with
//! every modelled status (`BENEFIT_APPLICATION_STATUS_VALUES`, so the row set cannot drift
//! from the model) and rotated over the catalogs the service serves, with both sides of
//! each gate in the rows.
//!
//! What the sibling suite `status_gate_one_construction.rs` owns, and this one therefore
//! does not restate: the WORDS of the refusal (the modelled `ConflictException` built by
//! `status_change_refusal` and worded by `status_conflict_message`) and that a refused call
//! persists nothing. This suite asserts only what that construction DECIDES on.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_partnercentralbenefits_partnercentralbenefitsservice::ops::types::BENEFIT_APPLICATION_STATUS_VALUES;
use service_com_amazonaws_partnercentralbenefits_partnercentralbenefitsservice::state::{
    service_state, RECALLABLE_STATUSES, SEEDED_CATALOGS, SUBMITTABLE_STATUSES, UPDATABLE_STATUSES,
};

use crate::application_status_gates::{reach, seed};
use crate::benefit_application_lifecycle::{text, Harness};

/// The three status-gated operations, each with the status set its gate hands the one
/// membership test: the model's name for the operation (also its `X-Amz-Target` suffix),
/// then the set.
const GATES: [(&str, &[&str]); 3] = [
    ("UpdateBenefitApplication", UPDATABLE_STATUSES),
    ("SubmitBenefitApplication", SUBMITTABLE_STATUSES),
    ("RecallBenefitApplication", RECALLABLE_STATUSES),
];

/// What the one membership test answers for `statuses` about the stored application, read
/// out of the harness's own store.
fn admits(harness: &Harness, catalog: &str, id: &str, statuses: &[&str]) -> bool {
    let state = service_state(&**harness.engine())
        .expect("the in-memory engine carries this service's state");
    let store = state.lock();
    let application = store
        .application(catalog, id)
        .unwrap_or_else(|| panic!("{id:?} names no stored application in {catalog:?}"));
    application.status_is_one_of(statuses)
}

/// One well-formed request for `operation`, naming the application through the members that
/// operation binds.
///
/// Every request carries the application's CURRENT `Revision` where the operation binds
/// one, so no row can be refused by the optimistic-concurrency gate instead of the status
/// gate under test, and every `ClientToken` is distinct across rows (a repeated token would
/// make the next row a retry of the previous request).
fn request(operation: &str, catalog: &str, id: &str, revision: &str, token: &str) -> Value {
    match operation {
        "UpdateBenefitApplication" => json!({
            "Catalog": catalog,
            "ClientToken": token,
            "Identifier": id,
            "Revision": revision,
            "Name": "a membership-test probe",
        }),
        "SubmitBenefitApplication" => json!({ "Catalog": catalog, "Identifier": id }),
        "RecallBenefitApplication" => json!({
            "Catalog": catalog,
            "ClientToken": token,
            "Identifier": id,
            "Reason": "the partner took the application back",
        }),
        other => panic!("the table holds no request for {other}"),
    }
}

/// Every status-gated operation serves exactly the statuses the one membership test admits
/// for its own set, and refuses every other one.
#[tokio::test]
async fn each_status_gate_follows_the_one_membership_test() {
    let harness = Harness::new();
    let mut row = 0usize;

    for (operation, allowed) in GATES {
        // What the WIRE served, and what the one membership test said to serve: the rule is
        // that these two sets are equal for every gate.
        let mut served: BTreeSet<&str> = BTreeSet::new();
        let mut admitted: BTreeSet<&str> = BTreeSet::new();

        for &status in BENEFIT_APPLICATION_STATUS_VALUES {
            let catalog = SEEDED_CATALOGS[row % SEEDED_CATALOGS.len()];
            let case = format!("{operation} on a {status} application in {catalog}");
            let id = seed(&harness, &case, catalog, &format!("tok-membership-{row}")).await;
            row += 1;
            reach(&harness, &case, catalog, &id, status).await;

            let admits_change = admits(&harness, catalog, &id, allowed);
            if admits_change {
                admitted.insert(status);
            }
            let revision = text(
                &case,
                &harness.get_in(&case, catalog, &id).await,
                "Revision",
            );
            let body = request(
                operation,
                catalog,
                &id,
                &revision,
                &format!("tok-membership-call-{row}"),
            );

            let (http, out) = harness.call(operation, &body).await;
            let expected = if admits_change { 200 } else { 409 };
            assert_eq!(
                http, expected,
                "case {case:?}: the one membership test answers {admits_change:?} for \
                 {allowed:?}, so expected {expected}, got {http} with {out:?}"
            );
            if http == 200 {
                served.insert(status);
            }
        }

        assert_eq!(
            served, admitted,
            "case {operation:?}: the statuses served on the wire must be exactly the ones the \
             one membership test admits for {allowed:?}, got {served:?} against {admitted:?}"
        );
        // And the set that test is handed is the gate's own declared one, so neither side of
        // the comparison above can drift from the status set the crate publishes.
        let declared: BTreeSet<&str> = allowed.iter().copied().collect();
        assert_eq!(
            served, declared,
            "case {operation:?}: the statuses served on the wire must be exactly the declared \
             status set {declared:?}, got {served:?}"
        );
    }
}
