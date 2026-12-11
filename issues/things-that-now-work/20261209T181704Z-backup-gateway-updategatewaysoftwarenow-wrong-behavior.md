Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: a7bdb4e62b4c1f16474d4559dac92c47685fb61e

# LastSeenTime is written once at create and never moved again, although the stored field's own doc says it is moved by a call that really contacts the gateway

_Filed: 2026-12-09T18:17:04Z_
_Operation: UpdateGatewaySoftwareNow | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a7bdb4e62b4c1f16474d4559dac92c47685fb61e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StoredGateway::last_seen_time` is the field `GetGateway` and `ListGateways` report as `LastSeenTime`. Its own doc in `crate::state` states the rule for the field in two halves: it is "Set when the record is minted" AND "moved only by a call that really contacts the gateway", with "a read never advances it" as a separate clause. Only the first and third halves are implemented.

Grepping the whole crate finds exactly ONE assignment to the field — `create_gateway`, at the creation instant. No mutating handler moves it: `UpdateGatewaySoftwareNow`, whose own module doc says "The update is triggered IMMEDIATELY and the install takes time" (i.e. the call reaches the appliance and schedules an install on it), goes through `update_gateway_software_now`, whose doc explicitly ends "Nothing else on the record is touched". `PutMaintenanceStartTime` and `PutBandwidthRateLimitSchedule` — the two calls that push appliance configuration — say the same thing about their own writes. `TestHypervisorConfiguration`, which asks the gateway to reach a host, writes nothing at all by design.

So for the whole life of a gateway record, `GetGateway`/`ListGateways` report a `LastSeenTime` equal to the `CreateGateway` instant, however many calls have since contacted that appliance. The crate asserts only the read half of the rule in its tests (`a read must not move LastSeenTime`), which is the half a write-less field satisfies trivially; the write half the field's doc promises has no implementation and nothing pins it either way.

## Evidence

The rule the stored field's own doc states — services/.../src/state.rs:1165-1168:

```rust
    /// `LastSeenTime` — when the appliance last communicated with the cloud. Set when
    /// the record is minted and moved only by a call that really contacts the gateway;
    /// a read never advances it.
    pub last_seen_time: SystemTime,
```

The only assignment in the crate — services/.../src/state.rs:2085 (inside `create_gateway`):

```rust
            last_seen_time: creation.at,
```

(`grep -n last_seen_time src/` yields exactly four hits: the field declaration at state.rs:1168, the two readers at state.rs:1268 and state.rs:1284, and this one write at state.rs:2085.)

The call the crate itself describes as reaching the appliance — services/.../src/ops/update_gateway_software_now.rs:7-9:

```
//! The update is triggered IMMEDIATELY and the install takes time, so the record keeps
//! the instant the install falls due and a read reports the version the appliance runs as
//! of the clock (`crate::state::StoredGateway::software_version_as_of`).
```

…and the state method it calls, which rules the write out — services/.../src/state.rs:2195-2196:

```
    /// Nothing else on the record is touched — an update is not an association, a window,
    /// a schedule or a tagging call.
```

The two readers that surface the stale value — services/.../src/state.rs:1268 (`details_as_of`, what `GetGateway` returns) and state.rs:1284 (`summary`, what `ListGateways` returns):

```rust
            last_seen_time: Some(date_time(self.last_seen_time)),
```

Test coverage: only the read half is pinned — tests/all/gateway_lifecycle.rs:1081-1085:

```rust
    assert_eq!(
        stored.last_seen_time, stored.created_time,
        "a read must not move LastSeenTime, got {:?} against a created time of {:?}",
        stored.last_seen_time, stored.created_time
    );
```

That assertion is made only after `GetGateway` / `ListGateways` / `ListTagsForResource` (tests/all/gateway_lifecycle.rs:1045-1053); no suite drives a mutating call and then inspects `last_seen_time`, so the write half of the documented rule is unpinned as well as unimplemented.

## Steps to Reproduce

1. Issue an activation key through the activation handshake and `CreateGateway` a gateway; note the `LastSeenTime` that `GetGateway` reports.
2. Call `UpdateGatewaySoftwareNow` for that `GatewayArn` (200 OK) — the call the crate's own doc says immediately triggers the appliance software update.
3. Call `PutMaintenanceStartTime` and `PutBandwidthRateLimitSchedule` for the same gateway (both 200 OK).
4. Call `GetGateway` again (and `ListGateways`): `LastSeenTime` is byte-for-byte the value from step 1, i.e. the `CreateGateway` instant, so no call that the crate describes as contacting the gateway moved it, contradicting state.rs:1165-1168.
