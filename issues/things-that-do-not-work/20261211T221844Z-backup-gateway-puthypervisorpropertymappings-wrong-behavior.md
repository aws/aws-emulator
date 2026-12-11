Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 9258e57810ca05f8647820b0b8c3a408726d4eef

# A property-mappings put leaves the serving gateway's LastSeenTime where it stood, although the crate says the appliance is what applies the mappings

_Filed: 2026-12-11T22:18:44Z_
_Operation: PutHypervisorPropertyMappings | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `9258e57810ca05f8647820b0b8c3a408726d4eef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states one rule for `GatewayDetails$LastSeenTime`: it is moved by every call whose write the APPLIANCE itself applies, and it stands still only for a call that writes the cloud-side record alone (display name, server link, tags) or for a read. `crate::state::StoredGateway::mark_seen` is documented as the one writer of that field after the mint, and the three sibling writers that reach an appliance all call it (`update_gateway_software_now`, `set_maintenance_start_time`, `set_bandwidth_rate_limit_schedule`).

`PutHypervisorPropertyMappings` is, by this crate's own account, exactly such a call: its handler doc says the mappings "are applied to its entities by the backup GATEWAY that serves it", and the handler REFUSES the put outright (`GATEWAY_OUT_OF_DATE`) when no gateway is associated, because then "[there is] no appliance that could carry it out". So a successful put only succeeds because a gateway appliance was reached — the very fact `LastSeenTime` states.

Yet the write path never moves it. `ComAmazonawsBackupgatewayBackuponpremisesV20210101State::set_property_mappings` touches `property_mappings` and nothing else, and the handler has the serving gateway in hand at the gate immediately above (`store.gateway_for_hypervisor(&input.hypervisor_arn)`) and discards it rather than marking it seen. The result: a client can put mappings on a hypervisor, the service reports the put succeeded because a gateway served it, and `GetGateway`/`ListGateways` for that very gateway keep reporting the `LastSeenTime` the gateway had before the call — contradicting the field's own documented meaning in this crate. No test pins the current answer with a stated reason: `tests/all/gateway_last_seen_time.rs` censuses only "every operation of this service that names a gateway", and this operation names a hypervisor, so it is outside that table.

## Evidence

The rule, stated in the store's module doc — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:183-195`:
```
//! WHEN the appliance was last heard from ([`StoredGateway::last_seen_time`]) is stamped
//! when the record is minted and moved by every call this service carries out ON that
//! appliance ([`StoredGateway::mark_seen`], the one writer after the mint): a call whose
//! write the appliance itself applies — the software update it installs
//! ... the maintenance window ... and the bandwidth schedule ...
//! — takes effect only because the appliance was reached, which is the fact that field
//! states. A call that writes the CLOUD-side record alone (the display name, the server the
//! gateway is linked to, its tags) reaches no appliance, and a read reports; so neither
//! moves it.
```
and restated on the writer itself — `src/state.rs:1263-1269`:
```
    /// The ONE writer of that field after the record is minted, so every call this service
    /// carries out ON the appliance moves it the same way: a call whose write the appliance
    /// itself applies (its software update, its maintenance window, its bandwidth throttle)
    /// only takes effect because the appliance is reached, which is exactly the fact this
    /// field states. A call that changes the cloud-side record alone — its display name, the
    /// server it is linked to, its tags — reaches no appliance and leaves the field where it
    /// stands, and so does every read.
```

That THIS operation's write is applied by the appliance — `src/ops/put_hypervisor_property_mappings.rs:14-19`:
```
//! For a hypervisor the store DOES hold, the mappings are applied to its entities by the
//! backup GATEWAY that serves it, so a put for one no gateway is associated with
//! ([`crate::state::ComAmazonawsBackupgatewayBackuponpremisesV20210101State::gateway_for_hypervisor`])
//! is refused with HTTP 400 `ValidationException` carrying
//! [`crate::state::GATEWAY_OUT_OF_DATE`] and nothing is written
```
and in the handler body — `src/ops/put_hypervisor_property_mappings.rs:274-279`:
```
        // Only for a hypervisor this store HOLDS is there an appliance to ask about. A
        // property mapping is applied to the hypervisor's entities by the backup gateway
        // appliance associated with it, so a put for a stored hypervisor no gateway is
        // associated with reaches no appliance that could carry it out: that refusal is
        // about the GATEWAY, and it is reached only once the hypervisor itself resolved.
        if store.gateway_for_hypervisor(&input.hypervisor_arn).is_none() {
```

The write that does NOT mark the gateway seen — `src/state.rs:2682-2691`:
```
    /// later one. Nothing else on the record is touched — a put of mappings is not a
    /// metadata sync and does not move the hypervisor's state.
    pub fn set_property_mappings(
        &mut self,
        arn: &str,
        mappings: StoredPropertyMappings,
    ) -> Option<StoredHypervisor> {
        self.hypervisors.get_mut(arn)?.property_mappings = Some(mappings);
        self.hypervisors.get(arn).cloned()
    }
```

The sibling that DOES, for the same reason worded the same way — `src/ops/put_bandwidth_rate_limit_schedule.rs:18-21`:
```
//! The throttle is enforced by the APPLIANCE, so this call reaches the gateway: it also
//! moves the record's `LastSeenTime` to the instant of the call
//! ([`crate::state::StoredGateway::mark_seen`]), which is the one member a second,
//! identical put does move.
```
and `src/state.rs:2316-2319`:
```
        let gateway = self.gateways.get_mut(arn)?;
        gateway.bandwidth_rate_limit_intervals = intervals;
        gateway.mark_seen(now);
```

Test coverage: `tests/all/gateway_last_seen_time.rs:122-251` is the crate's census of the rule, and its table is scoped to "Every operation of this service that names a gateway" — `grep -n 'PutHypervisorPropertyMappings' tests/all/gateway_last_seen_time.rs` returns nothing, so no test states a reason for the current answer. `tests/all/hypervisor_property_mappings.rs` and `tests/all/put_hypervisor_property_mappings.rs` assert the mappings round-trip and the gateway gate, not the gateway's `LastSeenTime`.

## Steps to Reproduce

1. Read `src/state.rs:183-195` and `src/state.rs:1263-1269`: `LastSeenTime` is moved by every call whose write the appliance itself applies, and stands still only for a cloud-side-only write or a read.
2. Read `src/ops/put_hypervisor_property_mappings.rs:14-19` and `:274-279`: this put's write is applied by the backup gateway appliance serving the hypervisor, and the put is refused when no such appliance exists.
3. Read `src/state.rs:2684-2691`: `set_property_mappings` writes `property_mappings` and nothing else; `mark_seen` is never called, and the handler discards the gateway it resolved at `:279`.
4. Over the wire: `CreateGateway`, `ImportHypervisorConfiguration`, `AssociateGatewayToServer`, then `GetGateway` and note `Gateway.LastSeenTime`.
5. Call `PutHypervisorPropertyMappings` for that hypervisor (200), then `GetGateway` again: `LastSeenTime` is unchanged, although the call only succeeded because the serving appliance was reached.
6. Compare with `PutBandwidthRateLimitSchedule` on the same gateway (`src/state.rs:2318`), after which `GetGateway` reports a moved `LastSeenTime`.
