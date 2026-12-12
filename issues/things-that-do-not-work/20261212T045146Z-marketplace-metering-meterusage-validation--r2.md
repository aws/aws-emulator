Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: 8a26d9cee238bf0c403eb859fbc390fc764ae7e7

# MeterUsage's DryRun branch returns before the de-duplication read, so a dry run of an hour already metered with a DIFFERENT quantity is answered 200 instead of DuplicateRequestException

_Filed: 2026-12-12T04:51:46Z_
_Operation: MeterUsage | Class: validation_

> _Note: this issue was identified against the code base at commit `8a26d9cee238bf0c403eb859fbc390fc764ae7e7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`MeterUsage` answers two ledger-derived refusals: `IdempotencyConflictException` (from `state.idempotency`) and `DuplicateRequestException` (from `state.dedup_index`, via `state.dedup_entry`). Both are decided by a pure READ of the ledger, and the handler itself states that a read-only ledger decision must be answered whatever mode the call runs in — which is exactly why the `ClientToken` lookup was placed ABOVE the dry-run return (src/ops/meter_usage.rs:374-380). The de-duplication read was left BELOW it (src/ops/meter_usage.rs:411-442), so the dry run skips it.

Consequences on input the model allows:

1. A report for a (product, customer, dimension, hour) already stored with a DIFFERENT quantity, sent with `DryRun: true`, is answered HTTP 200 (`MeteringRecordId` omitted) — a success claiming "this would work" for a request the identical non-dry-run call refuses with `DuplicateRequestException`. The handler's own module doc states that rule with no dry-run exception: "and with a DIFFERENT quantity is a `DuplicateRequestException`".
2. A dry run repeating an hour already stored with the SAME quantity never sees the stored record either, so the replay half of the same rule is skipped too.

The comment that sits on the dry-run return justifies only that nothing is WRITTEN ("nothing is written, so neither this operation's de-duplication nor `BatchMeterUsage` can ever see it"); it gives no reason for skipping the READ, and the sibling read three lines above it is explicitly argued to be unaffected by the mode. This is distinct from the already-fixed `ClientToken`/DryRun ordering issue (20261209T021557Z-marketplace-metering-meterusage-validation), which moved the idempotency lookup above the return and left the dedup lookup below; fixing this one does not reverse anything that fix introduced (in particular `DryRun` stays out of the fingerprint).

## Evidence

The rule, stated unconditionally in the handler's own module doc — services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/ops/meter_usage.rs:11-14:

    //! * The same (product, customer, dimension, hour) reported again with the SAME
    //!   quantity replays the stored id — "The Timestamp request parameter is rounded
    //!   down to the hour and used to enforce this once-per-hour rule for idempotency" —
    //!   and with a DIFFERENT quantity is a `DuplicateRequestException`.

The reason the crate gives for answering a read-only ledger decision regardless of the mode — src/ops/meter_usage.rs:22-26:

    //! * A `ClientToken` seen before replays its stored id when every member describing the
    //!   reported usage matches, and is an `IdempotencyConflictException` (HTTP 409) when one
    //!   does not. The ledger is only READ there, so the answer does not depend on whether
    //!   this call goes on to write: a `DryRun` retry carrying a consumed token takes those
    //!   same two answers.

and again at the call site — src/ops/meter_usage.rs:374-380:

        // What a `ClientToken` already stands for is READ from the ledger, so it answers
        // every call carrying one, whatever mode that call runs in: looking a token up
        // writes nothing, ... hence this runs
        // ABOVE the dry-run return, and a dry-run retry is refused or replayed exactly as
        // the retry that would write.

The dry-run return, whose stated reason covers only the WRITE — src/ops/meter_usage.rs:408-415:

        // `DryRun` checks the request and stops: nothing is written, so neither this
        // operation's de-duplication nor `BatchMeterUsage` can ever see it, and there is
        // no stored record to name a `MeteringRecordId` for.
        if input.dry_run.unwrap_or(false) {
            return Ok(MeterUsageOutput {
                metering_record_id: None,
            });
        }

The read it skips, which writes nothing — src/ops/meter_usage.rs:420-442:

        let already_metered = state
            .dedup_entry(
                &input.product_code,
                "",
                &customer,
                &input.usage_dimension,
                timestamp_secs,
            )
            .cloned();
        let metering_record_id = match already_metered {
            Some(entry) if entry.quantity != quantity => {
                return Err(MeterUsageErrorModeled::DuplicateRequestException(

Test coverage: nothing pins the combination. `tests/all/metering_loop.rs:1296` `meter_usage_dry_run_persists_nothing` only ever dry-runs an hour that is NOT yet in the ledger and then meters it for real (`:1328-1331` sends `DryRun: false` with `quantity + 5`), and `tests/all/metering_loop.rs:1150` `meter_usage_deduplicates_within_the_reported_hour` sends no `DryRun` at all. `tests/all/metering_loop.rs:1349` `meter_usage_client_token_answers_a_dry_run_retry_the_same` pins only the idempotency half, and its rows are each placed in their own hour (`:1356-1357` "Each row reports in its own hour, so no two rows share a de-duplication bucket"), so the dedup read is never exercised under `DryRun`.

## Steps to Reproduce

1. Seed the engine as tests/all/metering_loop.rs::seeded does (PRODUCT published with dimension "Users", the caller's account entitled), and sign every call with a temporary credential (the platform gate at src/ops/meter_usage.rs:301 requires an x-amz-security-token).
2. POST / with X-Amz-Target: AWSMPMeteringService.MeterUsage and body {"ProductCode": "<PRODUCT>", "UsageDimension": "Users", "UsageQuantity": 5, "Timestamp": <now-30>} — observe 200 and a MeteringRecordId; the record is now in state.metering_records and state.dedup_index.
3. POST the same target with {"ProductCode": "<PRODUCT>", "UsageDimension": "Users", "UsageQuantity": 9, "Timestamp": <now-30>, "DryRun": true} — observe HTTP 200 with no MeteringRecordId.
4. Drop "DryRun": true from the step-3 body and resend — observe HTTP 400 DuplicateRequestException, proving the check exists and only the dry-run branch bypasses it (the return at src/ops/meter_usage.rs:411 precedes the dedup read at :420).
5. Repeat step 3 with "UsageQuantity": 5 (the stored quantity) and observe 200 with no MeteringRecordId, where the module doc at src/ops/meter_usage.rs:11-14 says the same report replays the stored id.
