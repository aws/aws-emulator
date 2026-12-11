Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 2cd29d7e62b2a74f655e22a8759b7c92e045fe17

# Minted delivery-option id can duplicate an id a later change of the SAME change set submitted

_Filed: 2026-12-09T00:01:18Z_
_Operation: StartChangeSet | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2cd29d7e62b2a74f655e22a8759b7c92e045fe17`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

When a change set is applied, `apply_changes` walks its changes in submission order and, for each one, asks `identify_delivery_options` to assign an id to every delivery option submitted without one. The set of ids the minter must step past (`delivery_option_ids_in_use`) reads the entities, the assessments and the change sets that are STILL IN FLIGHT (`is_running()` = PREPARING/APPLYING). But `settle` sets the record's status to `SUCCEEDED` BEFORE it calls `apply_changes`, so the change set being applied is not "in flight" at that moment: the delivery-option ids its own NOT-YET-APPLIED changes submitted are invisible to the minter.

Consequence on input the model allows (a change's details are opaque JSON, so a caller may submit any `Id`, as the crate itself notes): change[0] submits an option with no id and is assigned `do-...01`; change[1] of the same change set submits an option whose `Id` is exactly `do-...01` and keeps it. Two delivery options of the catalog then carry ONE id, and the two assessments recorded for them both report that id — so `AMISecuritySummary$DeliveryOptionId` ("The unique ID of the delivery option that was evaluated") names two options, and `ListAssessments` filtered by that id answers assessments of two different entities.

When the two changes reach the SAME entity (directly or through a `$<ChangeName>.Entity.Identifier` reference), stored state is lost instead: `merge_delivery_options` addresses an option by its id, finds the colliding id already carried and overwrites it in place (`carried[index] = option.clone()`), so the option change[0] applied disappears from the entity's details while the assessment recorded for it keeps naming that id.

## Evidence

The write order that hides the change set from its own minter — `src/state.rs:2529-2532`:
```
                record.status = status;
                if record.intent == INTENT_APPLY {
                    self.apply_changes(&id, due);
                }
```
and `src/state.rs:1261-1263`:
```
    pub fn is_running(&self) -> bool {
        self.status == STATUS_PREPARING || self.status == STATUS_APPLYING
    }
```
The in-use scan that therefore skips it — `src/state/delivery_option_ids.rs:126`: `for record in self.change_sets.values().filter(|held| held.is_running()) {`, under its own doc claim at `src/state/delivery_option_ids.rs:111-115`: "a change set still in flight, whose changes submitted ids of their own, which the entities they write will carry when the clock applies them — the same reservation [`Self::mint_entity_id`] skips through [`Self::locking_change_set`], so two runs in flight never name one option either."

The claim the code is supposed to satisfy — `src/state.rs:2735-2738`: "An option submitted WITH an id keeps it: the change is updating the option that id names — and that id is then one of the ids in play, so the id assigned to any option still needing one is never it ([`Self::mint_delivery_option_id`])" — and `src/state.rs:2276-2279`: "A change may submit an option whose own id lies anywhere inside this form, since its details are opaque JSON, so the candidate the counter reaches is checked rather than assumed free."

The minter only consults that set — `src/state.rs:2280-2290`: `if !in_use.contains(&id) { return id; }`, with `in_use` built once per change at `src/state.rs:2761`: `let mut in_use = self.delivery_option_ids_in_use();` (called from `src/state.rs:2674`, once per change).

The id is modelled unique: `smithy_query(query="doc", shape="AMISecuritySummary", member="DeliveryOptionId")` -> "The unique ID of the delivery option that was evaluated."

The in-place overwrite that loses the first option — `src/state/details_merge.rs:70-80`:
```
    for option in options {
        let position = submitted_delivery_option_id(option).and_then(|id| {
            carried.iter().position(|kept| submitted_delivery_option_id(kept) == Some(id))
        });
        match position {
            Some(index) => carried[index] = option.clone(),
```

Test coverage: `tests/all/minted_delivery_option_id_is_unused.rs` pins "an id this catalog assigns a resource is never an id already in play" for ids held by an existing entity (`an_assigned_delivery_option_id_is_never_one_already_in_play`, lines 356-435) and for a SECOND change set in flight (`two_runs_in_flight_never_name_one_delivery_option`, lines 441+) — no row submits the id from another change of the SAME change set, which is the window left open.

## Steps to Reproduce

1. Start a fresh emulator. POST /StartChangeSet with Catalog=AWSMarketplace and one change {ChangeType:"AddDeliveryOptions", Entity:{Type:"AmiProduct@1.0"}, Details:{"DeliveryOptions":[{"Details":{"AmiDeliveryOptionDetails":{}}}]}}; poll DescribeChangeSet until SUCCEEDED, then GET /DescribeEntity for the created entity and read the assigned delivery-option id (e.g. "do-000000000001") — this shows the spelling and the counter position.
2. Start a second, fresh emulator. POST /StartChangeSet with TWO changes: change[0] = {ChangeType:"AddDeliveryOptions", Entity:{Type:"AmiProduct@1.0"}, Details:{"DeliveryOptions":[{"Details":{...}}]}} (no Id, so the catalog assigns one), change[1] = {ChangeType:"AddDeliveryOptions", Entity:{Type:"AmiProduct@1.0"}, Details:{"DeliveryOptions":[{"Id":"do-000000000001", "Details":{...}}]}} (the id the counter is about to reach).
3. Poll DescribeChangeSet until SUCCEEDED, then GET /DescribeEntity for each of the two entity ids in ListChangeSets' EntityIdList: both entities carry a delivery option whose Id is "do-000000000001".
4. POST /ListAssessments with Catalog=AWSMarketplace, FrameworkId="AMISecurity" and FrameworkFilters={"AMISecurityFilters":{"DeliveryOptionId":"do-000000000001"}} — two assessments of two different entities are returned under one id the model documents as unique.
5. Variant showing state loss: make change[1] act on change[0]'s entity (give change[0] ChangeName="a" and set change[1].Entity.Identifier="$a.Entity.Identifier", with a different ChangeType so the pair stays unique). After SUCCEEDED, DescribeEntity shows ONE delivery option — change[1]'s — the option change[0] applied having been overwritten in place.
