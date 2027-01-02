Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: e7d8fd88fe1feeac1bf550ba66516da8cf026db3

# The store's partition-reclamation comment names two causes the code cannot produce, and contradicts is_empty's own doc and the suite that pins the rule

_Filed: 2027-01-02T12:55:53Z_
_Operation: DeregisterApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e7d8fd88fe1feeac1bf550ba66516da8cf026db3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsSsmsapSsmsapState::settle` is the one place the store reclaims a Region partition, and the comment directly above the `retain` states WHY a partition comes to be reclaimable: "Settling a Region can empty it (the last deregistration it held completed)". Neither half of that is something this crate's code can do, and both halves are denied elsewhere in the same crate.

(1) `RegionState::settle` cannot empty a partition. Walk its body: it settles configuration-check runs, applications and operation records, and calls `forget_destroyed`, which only removes `tags_by_arn` / `resource_permissions` entries — and only for ARNs collected from `settle_application`, which requires `self.applications` to be non-empty. Nothing in the pass removes an application, an operation record or a configuration-check record. So `region.settle(now)` can never take a partition from `!is_empty()` to `is_empty()`: the `retain` only ever drops partitions that were ALREADY empty when `settle` ran.

(2) A completed deregistration does not empty a partition either — `RegionState::is_empty`'s own doc says so in so many words ("Ending the registrations of a Region does NOT bring its partition back to it ... a Region whose last application has been deregistered still holds something and keeps its partition"), and `tests/all/region_partition_reclamation.rs` pins exactly that over the wire. A deregistration is also not something `settle` completes: `RegionState::deregister_application`'s doc states "The deregistration is COMPLETE when it is accepted".

The same doc block then offers the escape hatch that makes the `MAX_REGIONS` slot recoverable — "until its record stores empty too, which they do only by eviction once a store passes `MAX_RETAINED_OPERATIONS`" — and that is impossible as well: `evict_oldest` loops `while records.len() > MAX_RETAINED_OPERATIONS`, so a record store shrinks to exactly `MAX_RETAINED_OPERATIONS` (10 000) and never to zero. No record store this crate writes can ever empty by eviction, so a Region that ever held a registration keeps its partition, and its slot against `MAX_REGIONS`, for the life of the process.

Meanwhile the cause that CAN leave an empty partition is spelled out in a third place and denied in a fourth: `RegisterApplication` reaches for `region_entry` (which mints) before the refusable `apply_tags`, and its own comment says "A registration refused below leaves it holding nothing, which is not a partition this store keeps" — while `tests/all/region_partition_reclamation.rs` asserts the opposite as the premise of its planting helper: "no API of this service mints a partition it stores nothing in".

So the crate states the reclamation rule four times: the only true account of when a partition is empty (a registration refused after `region_entry`) is the one the test module denies, while the two causes `settle` names cannot happen and the eviction escape hatch `is_empty` promises cannot fire. A maintainer extending partition accounting — or trying to explain why a 65th Region is refused forever after 64 registrations have all been deregistered — is led by the comment to the wrong place.

## Evidence

False cause #1 and #2, services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:3281-3293:
```
    pub fn settle(&mut self, now: SystemTime) {
        for region in self.regions.values_mut() {
            region.settle(now);
        }
        // Settling a Region can empty it (the last deregistration it held completed), and
        // a partition that holds nothing is not one this store has to keep. This is the ONE
        // place the store reclaims a partition: it runs for every Region on every request,
        ...
        self.regions.retain(|_, region| !region.is_empty());
    }
```

The doc that denies it, services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2422-2430 (`RegionState::is_empty`):
```
    /// Ending the registrations of a Region does NOT bring its partition back to it. What
    /// a deregistration takes with it is the application and what was held FOR it
    /// ([`Self::deregister_application`], [`Self::forget_resource`]); the records of the
    /// calls already made stay, since they are the history each reader resolves by the ids
    /// those calls handed out, and they are something this partition holds. So a Region
    /// whose last application has been deregistered still holds something and keeps its
    /// partition — with its slot against [`MAX_REGIONS`] still spent — until its record
    /// stores empty too, which they do only by eviction once a store passes
    /// [`MAX_RETAINED_OPERATIONS`].
```

That a deregistration does not "complete" at settle — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2329 (`deregister_application`): "The deregistration is COMPLETE when it is accepted"; and services/service-com-amazonaws-ssmsap-ssmsap/src/ops/deregister_application.rs:185-189: "The deregistration takes effect NOW rather than at a later instant the clock owes".

That `RegionState::settle` removes no record — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2187-2251: the whole body is `due_runs` / `owed` checkpoint walking, `Self::settle_application`, `Self::settle_configuration_check`, `self.forget_destroyed(destroyed)` and `operation.settle(now)`; `forget_resource` (state.rs:2412-2415) removes only `tags_by_arn` and `resource_permissions`:
```
    fn forget_resource(&mut self, arn: &str) {
        self.tags_by_arn.remove(arn);
        self.resource_permissions.remove(arn);
    }
```

The eviction escape hatch that cannot fire — services/service-com-amazonaws-ssmsap-ssmsap/src/state/retention.rs:100-112:
```
pub(super) fn evict_oldest<T: RetainedRecord>(records: &mut BTreeMap<String, T>) {
    while records.len() > MAX_RETAINED_OPERATIONS {
```
with services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:474: `pub const MAX_RETAINED_OPERATIONS: usize = 10_000;` — so `records` floors at 10 000 entries and `is_empty()` can never become true again for a Region that filed one record.

The cause that really does leave an empty partition — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/register_application.rs:477-496:
```
        // This Region's partition, created when this is its first registration. A
        // registration refused below leaves it holding nothing, which is not a partition
        // this store keeps ([`crate::state::ComAmazonawsSsmsapSsmsapState::settle`]
        // reclaims it) and nothing a caller can observe.
        let region_state = state.region_entry(&region);
        ...
        if let Some(tags) = input.tags.as_ref() {
            region_state
                .apply_tags(&arn, tags)
                .map_err(RegisterApplicationErrorModeled::ValidationException)?;
        }
```

...denied by services/service-com-amazonaws-ssmsap-ssmsap/tests/all/region_partition_reclamation.rs:28-30:
```
//! `tests/all/application_lifecycle.rs` owns), so the restJson1 routing, the boundary
//! ... The ONE thing done through `crate::state` is PLANTING a bare
//! partition and counting the partitions held: no API of this service mints a partition
//! it stores nothing in, and no response reports how many partitions the store keeps.
```

Test coverage of the behaviour (all of which keeps passing — the `retain` itself is correct): tests/all/region_partition_reclamation.rs (`an_empty_partition_is_dropped_by_the_next_request_whatever_it_is`, `only_regions_that_hold_something_count_against_the_partition_ceiling`, whose last assertion is that the deregistered Region still holds `MAX_REGIONS` partitions) and tests/all/store_maintenance_pass.rs. None of them asserts WHICH cause empties a partition, so the contradiction is invisible to them.

## Steps to Reproduce

1. Read services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:3285 — `settle` says "Settling a Region can empty it (the last deregistration it held completed)".
2. Read state.rs:2422-2427 — `is_empty` says "Ending the registrations of a Region does NOT bring its partition back to it ... a Region whose last application has been deregistered still holds something and keeps its partition".
3. Read state.rs:2329 and ops/deregister_application.rs:185-189 — a deregistration takes effect when it is accepted, so nothing about it "completes" inside `settle`.
4. Read `RegionState::settle` (state.rs:2187-2251) and `forget_resource` (state.rs:2412-2415) — the pass removes only tag sets and permission grants, and only for an application that still exists, so it can never take a partition from non-empty to empty.
5. Read state.rs:2428-2430 — the only route back to an empty partition is "eviction once a store passes MAX_RETAINED_OPERATIONS"; then read src/state/retention.rs:101 (`while records.len() > MAX_RETAINED_OPERATIONS`) with state.rs:474 (`MAX_RETAINED_OPERATIONS: usize = 10_000`) — eviction floors the store at 10 000 records and never empties it.
6. Read ops/register_application.rs:481-496 — `region_entry` mints the partition before the refusable `apply_tags`, which is the one path that really does leave an empty partition; then read tests/all/region_partition_reclamation.rs:29-30, which states "no API of this service mints a partition it stores nothing in".
