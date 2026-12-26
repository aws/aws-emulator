Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: a0eea0fdb955edf3739b98f02c67b04aa71e6252

# state.rs says a sync start stores the requested instant "and nothing else about the sync's progress", while start_metadata_sync also persists LatestMetadataSyncStatus and its message — writes no reader can ever read back

_Filed: 2026-12-26T12:39:46Z_
_Operation: StartVirtualMachinesMetadataSync | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a0eea0fdb955edf3739b98f02c67b04aa71e6252`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StoredHypervisor` keeps the sync's progress in ONE derived place: `metadata_sync_started` is the instant the sync was requested at, and `latest_metadata_sync_status_as_of` / `latest_metadata_sync_status_message_as_of` compute what a read reports from that instant and the clock. The field's own doc states that rule absolutely: `StartVirtualMachinesMetadataSync` "stores this instant and nothing else about the sync's progress".

The writer under that doc breaks it. `start_metadata_sync` sets `metadata_sync_started = Some(now)` and then ALSO persists `latest_metadata_sync_status` and `latest_metadata_sync_status_message` — two facts about the sync's progress — onto the record.

Those two writes are unreachable state. Both readers short-circuit on `self.metadata_sync_started` being `Some`, and the very same function sets it `Some` unconditionally and nothing ever resets it to `None` (it is initialised `None` by `import_hypervisor` and assigned only here). So from the first sync of a record onward, the persisted `latest_metadata_sync_status` / `latest_metadata_sync_status_message` can never be read by any response path: the handler writes record state that is dead the instant it is written.

The same struct also states the rule the other way: `latest_metadata_sync_status`'s own doc says it is "absent until a metadata sync has been started", implying a start DOES write it — so the crate documents one rule two incompatible ways within one struct, and the code follows the weaker of the two.

This crate's own test harness relies on the stronger reading: `hypervisor_reads.rs` seeds exactly these two fields as a "sync outcome" that NO operation of this API writes, which is false of `start_metadata_sync` as it stands. (The harness only uses that seed on records no sync was started on, so no existing test observes the dead writes — nothing pins them.)

The fix is to make the writer match the single source of truth its field doc states: drop the two `latest_metadata_sync_*` assignments from `start_metadata_sync` (or qualify both field docs). Every response stays identical, because no reader can observe the removed writes.

## Evidence

The rule, on the field the sync start writes — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:1583-1592`:
```
    /// When the metadata sync last started for this hypervisor was REQUESTED, and `None`
    /// for a record no sync has been started on.
    ///
    /// `StartVirtualMachinesMetadataSync` stores this instant and nothing else about the
    /// sync's progress: the clock alone carries the sync from
    /// [`SYNC_METADATA_CREATED`] through [`SYNC_METADATA_RUNNING`] to
    /// [`SYNC_METADATA_SUCCEEDED`], exactly as `online_due` carries the hypervisor's own
    /// state, so what every reader reports is a function of this record and the current
    /// time and no read has to poll for a transition to happen.
    pub metadata_sync_started: Option<SystemTime>,
```

The writer that breaks it — `src/state.rs:2842-2845` (inside `start_metadata_sync`, the one method `StartVirtualMachinesMetadataSync`'s handler calls):
```
        record.metadata_sync_started = Some(now);
        let (status, message) = sync_status_as_of(now, now);
        record.latest_metadata_sync_status = Some(status.to_string());
        record.latest_metadata_sync_status_message = Some(message.to_string());
```

That those two writes are dead — `src/state.rs:1634-1639`:
```
    pub fn latest_metadata_sync_status_as_of(&self, now: SystemTime) -> Option<String> {
        match self.metadata_sync_started {
            Some(started) => Some(sync_status_as_of(started, now).0.to_string()),
            None => self.latest_metadata_sync_status.clone(),
        }
    }
```
and `src/state.rs:1644-1649`:
```
    pub fn latest_metadata_sync_status_message_as_of(&self, now: SystemTime) -> Option<String> {
        match self.metadata_sync_started {
            Some(started) => Some(sync_status_as_of(started, now).1.to_string()),
            None => self.latest_metadata_sync_status_message.clone(),
        }
    }
```
`metadata_sync_started` is only ever written `None` at import (`src/state.rs:2585`: `metadata_sync_started: None,`) and `Some(now)` at `src/state.rs:2842`; nothing restores `None`. `GetHypervisor` / `ListHypervisors` read only through the two `_as_of` helpers (`src/state.rs:1679-1681`).

The same struct stating the opposite — `src/state.rs:1569-1571`:
```
    /// `LatestMetadataSyncStatus` — a `SyncMetadataStatus` value — absent until a
    /// metadata sync has been started.
    pub latest_metadata_sync_status: Option<String>,
```

The crate's own harness premise, contradicted — `tests/all/hypervisor_reads.rs:350-353`:
```
/// The stored record is written to only for what NO operation of this API writes — a state
/// the hypervisor itself reaches out of band and a sync outcome of the same kind
/// ([`SyncHistory::OutOfBand`]) — and to MOVE an instant an earlier call already persisted:
```
and the seed that writes exactly those two fields as out-of-band — `tests/all/hypervisor_reads.rs:429-430`:
```
            record.latest_metadata_sync_status = Some(status.to_string());
            record.latest_metadata_sync_status_message = message.map(str::to_string);
```

Test coverage: `tests/all/hypervisor_reads.rs` drives `SyncHistory::OutOfBand` only on records no sync was started on (`tests/all/hypervisor_reads.rs:396-398`: `if let SyncHistory::Started(_) = seed.sync { start_sync_over_the_wire(...) }`), so no test reads the persisted status of a record with `metadata_sync_started` set; `tests/all/metadata_sync_publication_is_one_instant.rs:80` asserts through `latest_metadata_sync_status_as_of`, never off the stored field. Removing the two writes leaves both suites unchanged.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:1583-1592` and read the doc on `metadata_sync_started`: `StartVirtualMachinesMetadataSync` "stores this instant and nothing else about the sync's progress".
2. Open `src/state.rs:2835-2845` (`start_metadata_sync`, the only method the `StartVirtualMachinesMetadataSync` handler calls, `src/ops/start_virtual_machines_metadata_sync.rs:266-269`) and see it also assign `record.latest_metadata_sync_status` and `record.latest_metadata_sync_status_message`.
3. Open `src/state.rs:1634-1639` and `:1644-1649` and confirm both readers return the clock-derived value whenever `metadata_sync_started` is `Some`, consulting the persisted fields only in the `None` arm.
4. Run `grep -n 'metadata_sync_started = ' src/state.rs` — the only assignments are `None` at import (`:2585`) and `Some(now)` at `:2842`; nothing restores `None`, so after the first sync the two persisted fields are permanently unreadable.
5. Open `src/state.rs:1569-1571` and read `latest_metadata_sync_status`'s own doc ("absent until a metadata sync has been started"), which states the opposite rule from `:1586-1587` in the same struct.
6. Open `tests/all/hypervisor_reads.rs:350-353` and `:429-430`: the harness seeds those two fields as a sync outcome "NO operation of this API writes", while `start_metadata_sync` writes both.
