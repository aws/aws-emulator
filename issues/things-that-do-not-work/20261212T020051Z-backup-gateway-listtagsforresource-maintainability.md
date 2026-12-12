Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 83c846a1e8a87c73d4a46e2ed95a3297e60a87d2

# Resolve a taggable ARN once: resource_tags and taggable_mut each write out the three-map lookup, and the write half re-implements virtual_machine_as_of inline

_Filed: 2026-12-12T02:00:51Z_
_Operation: ListTagsForResource | Class: maintainability_

> _Note: this issue was identified against the code base at commit `83c846a1e8a87c73d4a46e2ed95a3297e60a87d2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The tagging operations of this service take ONE `ResourceARN`/`ResourceArn` member that may name any of the three resources the store owns, so resolving that member to a record is one rule: try the gateway map, then the hypervisor map, then the virtual-machine map — and for a virtual machine only once the sync that discovered it has fallen due.

`src/state.rs` implements that one rule TWICE, side by side:

* `ComAmazonawsBackupgatewayBackuponpremisesV20210101State::resource_tags` (the read half, reached by `ListTagsForResource`), which resolves the machine through the crate's named helper `virtual_machine_as_of`;
* `ComAmazonawsBackupgatewayBackuponpremisesV20210101State::taggable_mut` (the write half, reached by `TagResource` and `UntagResource`), which re-spells that helper's body inline as `self.virtual_machines.get_mut(arn).filter(|machine| machine.discovered_as_of(now))`.

`taggable_mut`'s own doc already says the two must agree ("The writing half of [`Self::resource_tags`], resolved over the same three maps and against the same clock, so a tag write reaches exactly the resources a tag read reports"), which is exactly the invariant two independent copies can break: adding a fourth taggable resource, reordering the maps, or changing the clock gate has to be done in both places, and only the read copy is wired to the helper that owns the clock gate. The crate elsewhere does the opposite — it states a shared rule once and calls it from every site (`page_limit` for the page size, `resume_page_after` for token resolution, `resolve_resource_arn` for the identifier gate, `MissingResource::refusal` for the not-found answer), each of those having been hoisted after the same kind of drift.

There is no behavioural difference today: the inline filter and `virtual_machine_as_of` compute the same predicate, and because the ARN's resource-type segment is part of the key no ARN can sit in two maps, so the probe order is unobservable. The fix is to resolve the kind (or the record) through one shared path that both halves call, leaving every response and every existing test byte-for-byte unchanged.

## Evidence

The read half — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:2935-2944`:
```
    pub fn resource_tags(&self, arn: &str, now: SystemTime) -> Option<(String, Vec<Tag>)> {
        if let Some(gateway) = self.gateways.get(arn) {
            return Some((gateway.arn.clone(), gateway.tag_list()));
        }
        if let Some(hypervisor) = self.hypervisors.get(arn) {
            return Some((hypervisor.arn.clone(), hypervisor.tag_list()));
        }
        let machine = self.virtual_machine_as_of(arn, now)?;
        Some((machine.arn.clone(), machine.tag_list()))
    }
```

The write half, the same three probes in the same order, with the helper's body re-spelled — `src/state.rs:2994-3010`:
```
    fn taggable_mut(
        &mut self,
        arn: &str,
        now: SystemTime,
    ) -> Option<(String, &mut BTreeMap<String, String>)> {
        if let Some(gateway) = self.gateways.get_mut(arn) {
            return Some((gateway.arn.clone(), &mut gateway.tags));
        }
        if let Some(hypervisor) = self.hypervisors.get_mut(arn) {
            return Some((hypervisor.arn.clone(), &mut hypervisor.tags));
        }
        let machine = self
            .virtual_machines
            .get_mut(arn)
            .filter(|machine| machine.discovered_as_of(now))?;
        Some((machine.arn.clone(), &mut machine.tags))
    }
```

The helper the read half calls and the write half inlines — `src/state.rs:2865-2872`:
```
    pub fn virtual_machine_as_of(
        &self,
        arn: &str,
        now: SystemTime,
    ) -> Option<&StoredVirtualMachine> {
        self.virtual_machine(arn)
            .filter(|machine| machine.discovered_as_of(now))
    }
```

The doc on the write half that states the invariant the two copies have to keep by hand — `src/state.rs:2989-2993`:
```
    /// The ARN `arn` is stored under and the tag map of the resource it names, to WRITE.
    ///
    /// The writing half of [`Self::resource_tags`], resolved over the same three maps and
    /// against the same clock, so a tag write reaches exactly the resources a tag read
    /// reports and neither operation has to know which map holds which kind.
```

The three call sites, one per tagging operation, all of which would be unaffected by the hoist — `src/ops/list_tags_for_resource.rs:179` `let resolved = state.resource_tags(&input.resource_arn, ::std::time::SystemTime::now());`; `src/ops/tag_resource.rs:211-215` `let written = state.merge_resource_tags(&input.resource_arn, &input.tags, ::std::time::SystemTime::now());`; `src/ops/untag_resource.rs:193-197` `let removed = state.remove_resource_tags(&input.resource_arn, &input.tag_keys, ::std::time::SystemTime::now());` — the latter two reaching `taggable_mut` through `merge_resource_tags` (`src/state.rs:2958`) and `remove_resource_tags` (`src/state.rs:2980`).

The crate's own precedent for stating such a rule once rather than per call site — `src/state.rs:1036-1040` (`page_limit`: "Every list operation of this service pages by this one rule, so it is computed here … rather than restated by each listing handler") and `src/state.rs:3060-3064` (`resume_page_after`: "Every listing of this service answers a client-supplied token by this one rule, so it is stated here rather than restated by each listing handler").

Test coverage that pins the behaviour the hoist must not change: `tests/all/resource_tagging_spans_every_resource.rs:11-16` ("the tagging operations carry ONE `ResourceARN` member, so they resolve it against every resource this service reports — a gateway, a hypervisor and a virtual machine of a hypervisor's inventory alike"), run over `KINDS` (`:53`) = `["gateway", "hypervisor", "virtual machine"]`; `tests/all/resource_untagging.rs`; `tests/all/aws_assigned_system_tags.rs` (the system-tag ordering the read half adds through `tag_list()`); and the clock gate on a machine pinned by `tests/all/virtual_machine_inventory_sync.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:2935-2944` (`resource_tags`) and `:2994-3010` (`taggable_mut`) side by side.
2. Observe the identical rule in both: probe `self.gateways` by ARN, then `self.hypervisors`, then the virtual machines gated on `discovered_as_of(now)` — written out twice, once per direction.
3. Observe that the read half calls the named helper `virtual_machine_as_of` (`:2865-2872`) while the write half re-spells that helper's body as `self.virtual_machines.get_mut(arn).filter(|machine| machine.discovered_as_of(now))`, so the clock gate exists in two places.
4. Read `taggable_mut`'s own doc at `:2989-2993`: it states that the two halves must resolve "over the same three maps and against the same clock" — an invariant nothing but hand-synchronisation enforces.
5. Compare with the rules this crate does state once and call from every site: `page_limit` (`:1036-1040`) and `resume_page_after` (`:3055-3064`), both of which were hoisted out of per-handler copies.
6. Confirm the hoist is response-neutral: no ARN can appear in two of the three maps (the resource-type segment is part of the key and is checked by `resolve_resource_arn` before either function is reached), so the probe order is unobservable, and both halves already return the store's own ARN plus the resolved record's tag map.
7. Run `cargo test -p service-com-amazonaws-backupgateway-backuponpremises-v20210101` before and after: `resource_tagging_spans_every_resource`, `resource_untagging`, `aws_assigned_system_tags` and `virtual_machine_inventory_sync` must pass unchanged.
