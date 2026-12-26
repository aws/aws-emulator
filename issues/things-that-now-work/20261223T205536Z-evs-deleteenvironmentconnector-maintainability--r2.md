Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: 6e6ab205c96a71ef0ddca74caafb3fb3fd7d2642

# The "start this connector's teardown" rule is written out twice — in DeleteEnvironmentConnector and in the environment-deletion cascade — although the cascade's own comment says it is the same change

_Filed: 2026-12-23T20:55:36Z_
_Operation: DeleteEnvironmentConnector | Class: maintainability_

> _Note: this issue was identified against the code base at commit `6e6ab205c96a71ef0ddca74caafb3fb3fd7d2642`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Starting a connector's teardown is one rule made of three inseparable steps: move the record to `CONNECTOR_DELETING`, date it through the `applied_change_at_ms` guard, and owe it `CONNECTOR_DELETED` via a `PendingConnectorState`. That rule is implemented twice over the same record type in this crate: once in `DeleteEnvironmentConnector`'s handler and once in `StoredEnvironment::start_dependent_deletions`, which the environment deletion drives. The cascade's own comment states outright that it is performing "the same move to `DELETING` the per-connector delete applies" — so the crate already names the two bodies as one rule while keeping two copies of it.

The copies have already drifted once: the fixed issue `20261215T092950Z-evs-deleteenvironment-wrong-behavior--r3` ("The environment-deletion cascade raw-assigns each connector's modifiedAt, skipping the applied_change_at_ms guard the per-connector delete applies to the same record") was exactly this pair falling out of step on the middle step, and the repair was to re-type the handler's line into the cascade instead of single-homing it. A third copy of the same shape exists for the host record in `DeleteEnvironmentHost`.

The crate already single-homes the neighbouring pieces of this same teardown — `StoredConnector::is_live` for "this connector is already going away" (itself the subject of fixed issue `20261121T094725Z-evs-deleteenvironmentconnector-maintainability`), `StoredVlan::end_eip_associations` for "take an Elastic IP association off a VLAN", and `StoredEnvironment::add_host` for "materialise one ESX host" — so the state-change triple is the one step of a child record's lifecycle still spelled out per call site. Collapsing it onto `StoredConnector` (a method taking the owed `PendingConnectorState` and the instant the change was applied) is internal only: both call sites already compute exactly those two inputs, no response member changes, and no existing test changes.

## Evidence

Copy 1 — the per-connector delete, services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/delete_environment_connector.rs:299-312:

```
        // Tearing the connection to the appliance down has started but is not finished:
        // the connector is DELETING and the clock owes it DELETED.
        let due_at = if already_going_away {
            None
        } else {
            let pending =
                crate::state::PendingConnectorState::starting_now(crate::state::CONNECTOR_DELETED);
            let due_at = pending.due_at;
            connector.state = crate::state::CONNECTOR_DELETING.to_string();
            connector.modified_at_ms =
                crate::state::applied_change_at_ms(connector.modified_at_ms, modified_at_ms);
            connector.pending = Some(pending);
            Some(due_at)
        };
```

Copy 2 — the environment-deletion cascade, services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:2153-2174:

```
    pub fn start_dependent_deletions(&mut self, deletion: &PendingTransition, now_ms: i64) {
        for connector in self.connectors.values_mut() {
            // The same one predicate every reader and writer of a connector resolves
            // records by ([`StoredConnector::is_live`]): a record whose teardown has
            // already started is left exactly as it stands.
            if !connector.is_live() {
                continue;
            }
            connector.state = CONNECTOR_DELETING.to_string();
            // The connector's own stamp, written through the guard every change a handler
            // APPLIES to a record of its own goes through ([`applied_change_at_ms`]): this
            // is that change — the same move to `DELETING` the per-connector delete
            // applies, dated at the instant the deletion was accepted — so the stamp it
            // leaves STATES it, even when the connector's own transition came due inside
            // that millisecond or left its stamp a millisecond ahead of the wall clock.
            connector.modified_at_ms = applied_change_at_ms(connector.modified_at_ms, now_ms);
            connector.pending = Some(PendingConnectorState {
                due_at: deletion.due_at,
                due_at_ms: deletion.due_at_ms,
                state: CONNECTOR_DELETED,
            });
        }
```

The crate's own statement that these are ONE rule is the comment quoted above, state.rs:2164-2166: "this is that change — the same move to `DELETING` the per-connector delete applies".

The third, same-shaped copy for the host record — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/delete_environment_host.rs:272-278:

```
        if !already_going_away {
            let pending = crate::state::PendingStatus::starting_now(crate::state::HOST_DELETED);
            due_at = Some(pending.due_at);
            host.state = crate::state::HOST_DELETING.to_string();
            host.modified_at_ms =
                crate::state::applied_change_at_ms(host.modified_at_ms, modified_at_ms);
            host.pending = Some(pending);
```

That the copies can drift, already demonstrated: fixed issue `20261215T092950Z-evs-deleteenvironment-wrong-behavior--r3`, "The environment-deletion cascade raw-assigns each connector's modifiedAt, skipping the applied_change_at_ms guard the per-connector delete applies to the same record".

The precedent for single-homing the neighbouring step of this very handler: fixed issue `20261121T094725Z-evs-deleteenvironmentconnector-maintainability`, "The 'this connector is already going away' predicate is spelled out in DeleteEnvironmentConnector instead of the StoredConnector::is_live the crate single-homes".

Test coverage that pins both sides and must stay green unchanged:
* `tests/all/connector_deletion.rs` — drives `DeleteEnvironmentConnector` end to end and itself constructs `evs::state::PendingConnectorState::starting_now(evs::state::CONNECTOR_DELETED)` (connector_deletion.rs:828), so it exercises the handler copy and the owed terminal state.
* `tests/all/environment_deletion_cascade.rs` and `tests/all/environment_deletion_cascade_stamp.rs` — the latter drives `evs::state::PendingTransition::starting_now(...)` into `start_dependent_deletions` (environment_deletion_cascade_stamp.rs:329) and asserts the cascade "states the change on every connector it moves" and "dates a connector past whatever stamp it carries", i.e. the cascade copy.
* `tests/all/record_stamp_monotonicity.rs` and `tests/all/record_stamp_backwards_guard.rs` — pin the `applied_change_at_ms` / `note_modified_at` stamping behaviour the shared step would keep.
* `tests/all/connector_shared_appliance_deletion.rs`, `tests/all/host_teardown_line.rs`, `tests/all/host_deletion.rs` — the surrounding delete behaviour, including the host copy.

## Steps to Reproduce

1. Open services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/delete_environment_connector.rs and read lines 299-312: the handler sets `connector.state = CONNECTOR_DELETING`, stamps via `crate::state::applied_change_at_ms(connector.modified_at_ms, modified_at_ms)`, and sets `connector.pending = Some(PendingConnectorState::starting_now(CONNECTOR_DELETED))`.
2. Open services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs and read `start_dependent_deletions` at lines 2153-2174: the same three assignments on the same `StoredConnector` field set, differing only in which due instant the pending carries.
3. Read the comment at state.rs:2164-2166, which names the second body as "the same move to `DELETING` the per-connector delete applies" — the crate itself asserting the two bodies implement one rule.
4. Read fixed issue 20261215T092950Z-evs-deleteenvironment-wrong-behavior--r3: the two copies had already drifted on the middle assignment (raw stamp vs. `applied_change_at_ms`) and were repaired by copying the handler's line into the cascade rather than by single-homing the step.
5. Read services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/delete_environment_host.rs:272-278 for the third instance of the same triple on `StoredHost`.
6. Confirm the fix is internal: both connector call sites already compute the owed `PendingConnectorState` and the instant the change is applied, so a `StoredConnector` method taking those two leaves every response member and every test named above untouched.
