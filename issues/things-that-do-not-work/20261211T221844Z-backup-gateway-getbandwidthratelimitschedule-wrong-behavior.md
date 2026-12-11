Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 9258e57810ca05f8647820b0b8c3a408726d4eef

# The LastSeenTime census claims to span every operation that names a gateway while its table omits four of them (GetBandwidthRateLimitSchedule, ListTagsForResource, TestHypervisorConfiguration, DeleteGateway)

_Filed: 2026-12-11T22:18:44Z_
_Operation: GetBandwidthRateLimitSchedule | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `9258e57810ca05f8647820b0b8c3a408726d4eef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/gateway_last_seen_time.rs` is this crate's census of the `LastSeenTime` rule: which calls move it and which leave it standing. Its table is introduced as "Every operation of this service that names a gateway, on both sides of the rule", and the suite doc repeats that it "spans that class rather than one operation: every operation of this service that names a gateway, on both sides of the rule".

The table under that sentence holds 12 rows naming 9 operations, and the file mentions four further operations that name a gateway NOWHERE at all:

* `GetBandwidthRateLimitSchedule` — a `@readonly` operation whose required input is a `GatewayArn`; it belongs on the `reaches_the_appliance: false` side exactly as the two reads the table does carry (`GetGateway`, `ListGateways`) do;
* `ListTagsForResource` — the third tagging operation, whose `ResourceArn` names a gateway just as the `TagResource`/`UntagResource` rows' `ResourceARN` does;
* `TestHypervisorConfiguration` — required input `GatewayArn`, and the one operation of this service where "does this call reach the appliance?" is genuinely arguable (the gateway is asked to connect to a hypervisor host); its handler decides, in a comment, that it writes nothing, which is precisely the kind of answer this census exists to pin;
* `DeleteGateway` — required input `GatewayArn`.

The behaviour is correct today; what is wrong is the completeness claim. A maintainer who trusts the sentence cannot tell from it which rows have to grow when `mark_seen`'s set of callers changes, and the one operation whose appliance-reaching status the handler settles only in a comment (`TestHypervisorConfiguration`) is the one the census does not pin.

## Evidence

The census sentence — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/gateway_last_seen_time.rs:122-124`:
```
/// Every operation of this service that names a gateway, on both sides of the rule.
fn rows() -> Vec<Row> {
    vec![
```
and the same claim in the suite's module doc — `tests/all/gateway_last_seen_time.rs:19-22`:
```
//! The table below spans that class rather than one operation: every operation of this
//! service that names a gateway, on both sides of the rule, with the two forms of a
//! maintenance window and both a set and a cleared bandwidth schedule
```

The rows the table really holds (`:124-251`): `UpdateGatewaySoftwareNow` (:127), `PutMaintenanceStartTime` (:134, :148), `PutBandwidthRateLimitSchedule` (:162, :184), `UpdateGatewayInformation` (:193), `TagResource` (:202), `UntagResource` (:214), `AssociateGatewayToServer` (:223), `DisassociateGatewayFromServer` (:232), `GetGateway` (:239), `ListGateways` (:246).

That the four others are absent from the whole file: `grep -n 'GetBandwidthRateLimitSchedule\|ListTagsForResource\|TestHypervisorConfiguration\|DeleteGateway' tests/all/gateway_last_seen_time.rs` returns no match.

That all four name a gateway — `OPERATIONS.md:118` (`GetBandwidthRateLimitSchedule`): "**Input:** `GatewayArn` (string, len 50..180, pattern …, required)"; `OPERATIONS.md:98` (`TestHypervisorConfiguration`): "**Input:** `GatewayArn` (…, required), `Host` (…, required), …"; `OPERATIONS.md:67` (`DeleteGateway`): "**Input:** `GatewayArn` (…, required)"; `OPERATIONS.md:29` (`ListTagsForResource`): "**Input:** `ResourceArn` (string, len 50..500, …, required)" — the same member kind the suite's `TagResource` row (`:205` `"ResourceARN": gateway`) uses to name a gateway.

That the omitted `TestHypervisorConfiguration` really is on the rule's `false` side only by a handler comment, with nothing pinning it — `src/ops/test_hypervisor_configuration.rs:220-222`:
```
        // ONE guard spans both lookups, so what the test reports is the pair of records
        // the store really held at one instant. Nothing here writes, so no later caller
        // can tell that a test ran.
```
against the rule the census is of — `src/state.rs:183-186`:
```
//! WHEN the appliance was last heard from ([`StoredGateway::last_seen_time`]) is stamped
//! when the record is minted and moved by every call this service carries out ON that
//! appliance ([`StoredGateway::mark_seen`], the one writer after the mint): a call whose
//! write the appliance itself applies
```

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/gateway_last_seen_time.rs:122` and read the census sentence: "Every operation of this service that names a gateway, on both sides of the rule."
2. Read the `fn rows()` table under it (`:124-251`): 12 rows naming 9 operations.
3. Run `grep -n 'GetBandwidthRateLimitSchedule\|ListTagsForResource\|TestHypervisorConfiguration\|DeleteGateway' tests/all/gateway_last_seen_time.rs` — no match anywhere in the file.
4. Confirm all four belong to the class from `OPERATIONS.md:118`, `:98`, `:67` (required `GatewayArn`) and `:29` (`ResourceArn`, the member the suite's `TagResource` row at `:205` uses to name a gateway).
5. Note that `GetGateway` (:239) and `ListGateways` (:246) are already carried as reads on the `reaches_the_appliance: false` side, so reads of a gateway are in the class the sentence claims to span — yet the two other reads of the same record are not in the table.
6. Note that `src/ops/test_hypervisor_configuration.rs:220-222` settles that operation's side of the rule in a comment alone, with no row pinning it.
