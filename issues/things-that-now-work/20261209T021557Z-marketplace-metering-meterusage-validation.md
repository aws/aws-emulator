Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 5749753baca115c029a91d844c3ad312b933d254

# MeterUsage's DryRun path returns before the ClientToken check, so a reused ClientToken with different parameters is answered 200 instead of IdempotencyConflictException

_Filed: 2026-12-09T02:15:57Z_
_Operation: MeterUsage | Class: validation_

> _Note: this issue was identified against the code base at commit `5749753baca115c029a91d844c3ad312b933d254`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`MeterUsage` implements the `ClientToken` contract in one place: it hashes every other member of the request into a fingerprint, looks the token up in `state.idempotency`, and answers either the stored `MeteringRecordId` (fingerprint equal) or `IdempotencyConflictException` / HTTP 409 (fingerprint different). The `DryRun` branch returns BEFORE that code runs (`src/ops/meter_usage.rs:375-379`, the token lookup is at `:388-406`), so the token check is skipped entirely on a dry run.

Two observable consequences, both on input the model allows:

1. A request carrying a `ClientToken` that an earlier successful call already consumed, with DIFFERENT other parameters and `DryRun: true`, is answered 200 success — never the `IdempotencyConflictException` the model states for exactly that retry. `DryRun` itself is one of the operation's parameters, so even a dry-run retry whose other members are identical differs from the recorded request in that member and should take the same refusal path.
2. A dry-run request carrying a token whose stored request matched is answered 200 with NO `MeteringRecordId`, although the handler's own rule for a token "seen before" is to replay the stored id.

This is the handler's own stated rule for the token being applied on one path and skipped on another: the non-dry-run path consults `state.idempotency`, the dry-run path does not, even though reading the idempotency ledger writes nothing and so cannot conflict with the dry run's "nothing is written" promise.

## Evidence

The handler states the ClientToken rule unconditionally — services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/ops/meter_usage.rs:21-22:

    //! * A `ClientToken` seen before replays its stored id when every other member
    //!   matches, and is an `IdempotencyConflictException` (HTTP 409) when one does not.

But the dry-run branch returns before the token is ever looked up — src/ops/meter_usage.rs:372-379:

        // `DryRun` checks the request and stops: nothing is written, so neither this
        // operation's de-duplication nor `BatchMeterUsage` can ever see it, and there is
        // no stored record to name a `MeteringRecordId` for.
        if input.dry_run.unwrap_or(false) {
            return Ok(MeterUsageOutput {
                metering_record_id: None,
            });
        }

while the check it skips lives below it — src/ops/meter_usage.rs:381-402:

        let fingerprint = crate::state::meter_usage_fingerprint(
            &input.product_code,
            &input.usage_dimension,
            timestamp_secs,
            quantity,
            &allocations,
        );
        if let Some(entry) = input
            .client_token
            .as_deref()
            .and_then(|token| state.idempotency.get(token))
        {
            if entry.request_fingerprint != fingerprint {
                return Err(MeterUsageErrorModeled::IdempotencyConflictException(

What the model states for that retry — `smithy_query(query="shape", shape="MeterUsageRequest")`, member `ClientToken`: "Passing the same value to a later call to an operation requires that you also pass the same value for all other parameters." and "If you retry the operation with the same <code>ClientToken</code>, but with different parameters, the retry fails with an <code>IdempotencyConflictException</code> error." The crate quotes the first of those sentences itself as the reason the fingerprint exists — src/state.rs:514-520:

    /// A hash over everything a `MeterUsage` request carries apart from its
    /// `ClientToken`.
    ///
    /// `MeterUsageRequest$ClientToken`: "Passing the same value to a later call to an
    /// operation requires that you also pass the same value for all other parameters" —
    /// so this is what a replay is compared against.

Test coverage: the two behaviours are tested in isolation and never together, so nothing pins the combination. `tests/all/metering_loop.rs:1070-1115` (`meter_usage_client_token_replays_or_conflicts`) builds every request without `DryRun` (`:1087-1093`), and `tests/all/metering_loop.rs:1121-1165` (`meter_usage_dry_run_persists_nothing`) builds every request without `ClientToken` (`:1129-1135`).

## Steps to Reproduce

1. Seed the engine as tests/all/metering_loop.rs::seeded does (product PRODUCT published with dimension "Users" and the caller's account entitled).
2. POST `/` with `X-Amz-Target: AWSMPMeteringService.MeterUsage` and body `{"ProductCode": "<PRODUCT>", "UsageDimension": "Users", "UsageQuantity": 11, "Timestamp": <now-60>, "ClientToken": "e4f0c1a2-0000-4000-8000-000000000001"}` (signed with a temporary credential, as the platform gate requires). Observe 200 with a `MeteringRecordId` and the token recorded in `state.idempotency`.
3. POST the same target with the SAME `ClientToken` but a different parameter and a dry run: `{"ProductCode": "<PRODUCT>", "UsageDimension": "Users", "UsageQuantity": 12, "Timestamp": <now-60>, "ClientToken": "e4f0c1a2-0000-4000-8000-000000000001", "DryRun": true}`.
4. Observe HTTP 200 with an empty body instead of HTTP 409 `IdempotencyConflictException`: the handler returned at src/ops/meter_usage.rs:375-379 before reaching the token lookup at :388.
5. Repeat step 3 with `"UsageQuantity": 11` (every other member identical) and observe 200 with no `MeteringRecordId`, where the handler's own rule at src/ops/meter_usage.rs:21-22 is that a token seen before replays its stored id.
6. Drop `"DryRun": true` from either request and observe the documented answers (409, and the replayed id), showing the check exists and is only bypassed by the dry-run branch.
