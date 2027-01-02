// SPDX-License-Identifier: CC0-1.0

//! The SCHEDULE one accepted bulk put's records are applied on, and what a reader sees of
//! the load while it runs.
//!
//! A bulk put is a LONG-RUNNING TASK: the call answers "an operation to watch rather than a
//! result" ([`BULK_OPERATION_STATUS_IN_PROGRESS`] is "DynamoDB is processing the input"), so
//! the records the call read out of its source are not all written under it — they are held
//! here and applied as the clock releases them, which is what makes
//! `ProcessedItemCount`/`ProcessedInputBytes` climb towards the staged total while the
//! operation reports `IN_PROGRESS`, what makes a `CancelBulkOperation` land on work that is
//! still running, and what leaves the records written before a cancel in the table and the
//! rest unwritten.
//!
//! WHAT RELEASES THEM is the rate the request configured: "the maximum write request unit
//! rate configured for the bulk operation" (`BulkOperationDescription$MaxWriteRequestUnits`),
//! read as the write units the task may spend each second. A record costs what a write of its
//! item costs ([`write_request_units_of`]), so the records released by any instant are the
//! longest run of them whose cost fits the units that rate has released by then, and the
//! whole load takes as long as the rate needs for its total ([`bulk_put_load_span`]). A
//! request that configures NO rate configures no ceiling, so nothing bounds how fast its
//! load is applied and every record of it is released at once — the load still reports
//! `IN_PROGRESS` for the span every clock-owed transition of this emulator takes
//! ([`STATUS_TRANSITION`]), measured from the instant the work it did under the call was
//! done, so a caller reading straight after the answer still sees the operation running.
//!
//! NOTHING SLEEPS for any of it: the due instant is stored on the load and the records are
//! applied by whichever later request materialises the transitions the clock has made due
//! ([`ComAmazonawsDynamodbDynamodb20120810State::apply_due_transitions`]), exactly as every
//! other clock-owed transition of this store is.

use super::*;

/// The `FailureCode` a load reports when the TABLE it was writing into stopped being one it
/// could write: "a code that identifies why the bulk operation failed or was cancelled"
/// (`BulkOperationDescription$FailureCode`), and what defeated such a run is the destination
/// it addressed rather than anything in its source — the class the store itself reports that
/// with ([`RequestError::NotFound`]).
pub const BULK_OPERATION_FAILURE_TABLE_UNAVAILABLE: &str = "ResourceNotFoundException";

/// What applying ONE item of `size` bytes costs the load in write request units: "one write
/// capacity unit covers a write of up to 1 KB" ([`WRITE_UNIT_BYTES`]), so the cost is the
/// item's size taken up to the next whole unit, and a write of no bytes still costs the unit
/// it takes.
fn write_request_units_of(size: i64) -> i64 {
    let units = size.max(0).saturating_add(WRITE_UNIT_BYTES - 1) / WRITE_UNIT_BYTES;
    units.max(1)
}

/// How long a load of `units` write request units takes at `rate` units a second — `None`
/// where the request configured no rate, which bounds the load by nothing.
///
/// Never shorter than the span every clock-owed transition of this emulator takes
/// ([`STATUS_TRANSITION`]): a load the configured rate retires faster than that still
/// reports the transient status for one span, so a caller walking a sequence of calls after
/// the one that started it observes the operation running.
///
/// And never longer than [`MAX_BULK_PUT_LOAD_SPAN`], the ceiling every load of this emulator
/// is held to whatever the rate would spread it over.
pub fn bulk_put_load_span(units: i64, rate: Option<i64>) -> Duration {
    let Some(rate) = rate.filter(|rate| *rate > 0) else {
        return STATUS_TRANSITION;
    };
    let millis = u128::from(units.max(0).unsigned_abs())
        .saturating_mul(1000)
        .saturating_div(u128::from(rate.unsigned_abs()));
    Duration::from_millis(u64::try_from(millis).unwrap_or(u64::MAX))
        .clamp(STATUS_TRANSITION, MAX_BULK_PUT_LOAD_SPAN)
}

/// The longest one bulk put's load takes, whatever the rate it configured would spread its
/// source over.
///
/// RECORDED behaviour rather than a figure the model or the documentation states: a client
/// that stages a load whose bytes over the rate it configured come to minutes is answered a
/// settled operation inside the wait it gives its own poll, so the rate the request configured
/// is what SHAPES the load — the records are released over the span it needs for them, with
/// the figures a reader watches climbing as they land — up to this ceiling, at which the
/// records still held are released. It is a span this emulator has chosen, at the top of the
/// band it gives a chosen transition: long enough that a client polling a load observes it
/// running over several of its own calls, and short enough that the load settles inside one
/// wait.
pub const MAX_BULK_PUT_LOAD_SPAN: Duration = Duration::from_secs(5);

/// The records ONE accepted bulk put has not applied yet, with the schedule that releases
/// them and what its task has to REPORT once it is done.
///
/// Held beside the operation's own record ([`BulkOperation`]) rather than on it, because
/// this is the task's working set — the staged records, the rows it will report and the
/// caller whose permissions it reports with — and nothing a reader of the operation reports.
#[derive(Debug)]
pub struct PendingBulkPut {
    /// The `BulkOperationArn` of the operation whose task this is: the record every applied
    /// batch is counted into.
    pub arn: String,
    /// The region that operation — and the table it writes into — lives in.
    pub region: String,
    /// The name of the table the records are applied to.
    pub table_name: String,
    /// WHO asked for the operation: the task reports its output objects with that
    /// principal's own permissions, exactly as the call that started it would have
    /// ([`write_bulk_operation_output`]).
    pub caller: authorization::Caller,
    /// The records still to apply, in the order the source was read.
    pub records: ::std::collections::VecDeque<ImportedItem>,
    /// How many records the source staged for application, which is what the share of the
    /// source's bytes a reader reports as processed is measured against.
    pub staged_records: i64,
    /// How many of them have been applied.
    pub applied_records: i64,
    /// The write request units the records applied so far cost.
    pub spent_units: i64,
    /// "The maximum write request unit rate configured for the bulk operation"
    /// (`$MaxWriteRequestUnits`), or `None` where the request configured none.
    pub rate: Option<i64>,
    /// The bytes of the source objects the task read, which is the whole of what a reader
    /// reports as `TotalInputBytes`.
    pub total_input_bytes: i64,
    /// The instant the rate begins releasing records — the instant the load was queued,
    /// which is when its task started work rather than when the request arrived.
    pub released_from: ::std::time::SystemTime,
    /// The instant every remaining record is released by, whatever the rate has released:
    /// one load span after [`Self::released_from`] ([`bulk_put_load_span`]).
    pub releases_by: ::std::time::SystemTime,
    /// The source objects the task read, with how far it got through each: the coverage its
    /// manifest reports.
    pub sources: Vec<ImportedSource>,
    /// The input records it could not process, with the reason each earned: what it reports
    /// under the error output.
    pub dropped: Vec<ImportItemError>,
    /// The writes a record's own condition turned down: what it reports under the other kind
    /// of output.
    pub skipped: Vec<ConditionCheckFailure>,
}

impl PendingBulkPut {
    /// The write request units this load's whole source costs — what its span is computed
    /// from ([`bulk_put_load_span`]).
    pub fn staged_units(records: &[ImportedItem]) -> i64 {
        records.iter().fold(0, |total, record| {
            total.saturating_add(write_request_units_of(item_size(&record.item)))
        })
    }

    /// The write request units the clock has RELEASED to this load by `now`: everything once
    /// the load's own span has elapsed — and everything at once for a load no rate bounds —
    /// and otherwise what the configured rate has released since the task started.
    fn released_units(&self, now: ::std::time::SystemTime) -> i64 {
        let Some(rate) = self.rate.filter(|rate| *rate > 0) else {
            return i64::MAX;
        };
        if now >= self.releases_by {
            return i64::MAX;
        }
        let elapsed = now
            .duration_since(self.released_from)
            .unwrap_or_default()
            .as_millis();
        i64::try_from(
            elapsed
                .saturating_mul(u128::from(rate.unsigned_abs()))
                .saturating_div(1000),
        )
        .unwrap_or(i64::MAX)
    }

    /// The records the clock has released by `now`, taken off the front of the queue: the
    /// longest run of them whose cost fits what the rate has released, so a record is applied
    /// only once the load has the units to pay for it.
    fn take_released(&mut self, now: ::std::time::SystemTime) -> (Vec<ImportedItem>, i64) {
        let released = self.released_units(now);
        let mut due: Vec<ImportedItem> = Vec::new();
        let mut cost: i64 = 0;
        while let Some(next) = self.records.front() {
            let unit = write_request_units_of(item_size(&next.item));
            if self
                .spent_units
                .saturating_add(cost)
                .saturating_add(unit)
                > released
            {
                break;
            }
            cost = cost.saturating_add(unit);
            if let Some(record) = self.records.pop_front() {
                due.push(record);
            }
        }
        (due, cost)
    }

    /// Keep what ONE batch of applied records has to be REPORTED, within what one task's
    /// report may hold: at most [`MAX_LOGGED_IMPORT_ERRORS`] rows of each kind, as the rows of
    /// one batch are themselves bounded — a load is applied over as many batches as the clock
    /// releases it in, so what this process holds for a report has to be bounded over the
    /// whole load and not per batch.
    fn report(&mut self, applied: &AppliedBulkPut) {
        keep_reported(&mut self.dropped, &applied.errors);
        keep_reported(&mut self.skipped, &applied.condition_check_failures);
    }

    /// The share of the source's bytes the records processed so far came out of: the whole of
    /// it once every staged record has been applied, which is also what a load with nothing
    /// staged read.
    ///
    /// "The number of bytes that DynamoDB has read from the Amazon S3 input objects"
    /// (`$ProcessedInputBytes`) against "the total size of the data to be processed"
    /// (`$TotalInputBytes`): the two figures meet when the task is done, and while it runs
    /// the first is as far through the source as the records it has processed carry it.
    fn processed_input_bytes(&self) -> i64 {
        if self.records.is_empty() || self.staged_records <= 0 {
            return self.total_input_bytes;
        }
        i128::from(self.total_input_bytes)
            .saturating_mul(i128::from(self.applied_records))
            .checked_div(i128::from(self.staged_records))
            .and_then(|share| i64::try_from(share).ok())
            .unwrap_or(self.total_input_bytes)
    }
}

/// Add the rows one batch earned to the rows a task's report already holds, up to the count
/// one report may hold ([`MAX_LOGGED_IMPORT_ERRORS`]) — the same ceiling the rows of a single
/// batch are kept within, held over the whole load.
fn keep_reported<Row: Clone>(held: &mut Vec<Row>, earned: &[Row]) {
    let room = MAX_LOGGED_IMPORT_ERRORS.saturating_sub(held.len());
    held.extend(earned.iter().take(room).cloned());
}

/// One finished task's OUTPUT, waiting to be written into the location the operation reports
/// into: what [`write_due_bulk_operation_outputs`] materialises.
#[derive(Debug)]
pub struct DueBulkOperationOutput {
    /// The operation as its record stands now — the manifest names it and its figures.
    pub operation: BulkOperation,
    /// The principal the write is made with.
    pub caller: authorization::Caller,
    /// The input objects the task read.
    pub sources: Vec<ImportedSource>,
    /// The records it could not process.
    pub dropped: Vec<ImportItemError>,
    /// The writes a condition turned down.
    pub skipped: Vec<ConditionCheckFailure>,
}

impl ComAmazonawsDynamodbDynamodb20120810State {
    /// Hold one accepted bulk put's records until the clock releases them.
    pub fn queue_bulk_put(&mut self, pending: PendingBulkPut) {
        self.pending_bulk_puts.push(pending);
    }

    /// Whether a bulk operation that has not reached a terminal status yet is running on that
    /// table at `now` — what makes a second load of the same table one bulk operation too
    /// many ([`BULK_OPERATION_TABLE_IN_USE_MESSAGE`]).
    ///
    /// An operation whose span has elapsed claims nothing: it has reached its terminal status,
    /// so the table is free for the next load. One a cancel has been asked for is still
    /// stopping ([`BULK_OPERATION_STATUS_CANCELLING`]), which is work in flight on the table
    /// like any other.
    pub fn table_has_running_bulk_operation(
        &self,
        region: &str,
        table_name: &str,
        now: ::std::time::SystemTime,
    ) -> bool {
        self.bulk_operations_in(region)
            .any(|operation| operation.table_name == table_name && operation.is_running(now))
    }

    /// Keep one operation reported as running until at least one transition span after
    /// `from`, which is the instant the work done under the call that started it was done.
    ///
    /// The span a clock-owed transition takes is measured from the work being finished rather
    /// than from the request arriving, so a load whose records were all released at once —
    /// one no rate bounds — still reports `IN_PROGRESS` to a caller that reads straight after
    /// the answer, however long reading and applying its source took.
    pub fn hold_bulk_operation_running(
        &mut self,
        region: &str,
        arn: &str,
        from: ::std::time::SystemTime,
    ) {
        let Some(operation) = self.bulk_operation_in_mut(region, arn) else {
            return;
        };
        if operation.cancelled_at.is_some() {
            return;
        }
        operation.ended_at = operation.ended_at.max(from + STATUS_TRANSITION);
    }

    /// Stop one load: the records it has not applied are dropped, so the items written before
    /// this instant stay exactly as they are and nothing else is written.
    ///
    /// What a `CancelBulkOperation` does to the WORK, beside what it does to the record
    /// ([`BulkOperation::cancel`]): "DynamoDB accepted a cancellation request and is stopping
    /// the operation" (`BulkOperationStatus`, CANCELLING), and an operation that has stopped
    /// has written what it had written when it was asked to stop.
    pub fn stop_bulk_put(&mut self, arn: &str) {
        if let Some(load) = self
            .pending_bulk_puts
            .iter_mut()
            .find(|load| load.arn == arn)
        {
            load.records.clear();
        }
    }

    /// Apply every record the clock has released to a running load by `now`, counting each
    /// batch into the operation's own record.
    ///
    /// One of the transitions a reporting operation may materialise
    /// ([`Self::apply_due_transitions`] calls it): the records were owed at this instant
    /// whether or not anybody called, so a client that only polls
    /// `DescribeBulkOperation` sees the same load advance as one that writes to the table
    /// while it runs.
    pub fn apply_due_bulk_put_records(&mut self, now: ::std::time::SystemTime) {
        if self.pending_bulk_puts.is_empty() {
            return;
        }
        let mut loads = ::std::mem::take(&mut self.pending_bulk_puts);
        for load in loads.iter_mut() {
            let (due, cost) = load.take_released(now);
            if due.is_empty() {
                continue;
            }
            let processed = i64::try_from(due.len()).unwrap_or(i64::MAX);
            let applied = self.apply_bulk_put_records(&load.region, &load.table_name, now, due);
            load.spent_units = load.spent_units.saturating_add(cost);
            load.applied_records = load.applied_records.saturating_add(processed);
            let reached = load.processed_input_bytes();
            match applied {
                Ok(applied) => {
                    load.report(&applied);
                    if let Some(operation) = self.bulk_operations.get_mut(&load.arn) {
                        operation.counted(processed, reached, &applied);
                    }
                }
                // The TABLE stopped being one the records could be written into, which is the
                // run's own failure rather than any record's: the rest of the load is dropped
                // and the operation settles reporting why.
                Err(refused) => {
                    load.records.clear();
                    if let Some(operation) = self.bulk_operations.get_mut(&load.arn) {
                        operation.failed_by(ImportFailure {
                            code: BULK_OPERATION_FAILURE_TABLE_UNAVAILABLE.to_string(),
                            message: refused.message().to_string(),
                        });
                    }
                }
            }
        }
        // A load whose records are all applied is no longer work in flight; its OUTPUT is
        // still owed, which is what keeps the entry until the report has been written
        // ([`Self::take_due_bulk_operation_outputs`]).
        self.pending_bulk_puts = loads;
    }

    /// The output every task that has FINISHED its records still owes, taken out of the
    /// queue: the entry is removed here, so the objects are written once however many
    /// readers observe the load finish.
    pub fn take_due_bulk_operation_outputs(&mut self) -> Vec<DueBulkOperationOutput> {
        if !self
            .pending_bulk_puts
            .iter()
            .any(|load| load.records.is_empty())
        {
            return Vec::new();
        }
        let mut due: Vec<DueBulkOperationOutput> = Vec::new();
        let mut waiting: Vec<PendingBulkPut> = Vec::new();
        for load in ::std::mem::take(&mut self.pending_bulk_puts) {
            if !load.records.is_empty() {
                waiting.push(load);
                continue;
            }
            let Some(operation) = self.bulk_operations.get(&load.arn).cloned() else {
                continue;
            };
            due.push(DueBulkOperationOutput {
                operation,
                caller: load.caller,
                sources: load.sources,
                dropped: load.dropped,
                skipped: load.skipped,
            });
        }
        self.pending_bulk_puts = waiting;
        due
    }
}

/// Write the output objects of every bulk-operation task that has finished its records, and
/// record on the operation a destination its task could not report into.
///
/// What the TASK reports is part of its work — "the name of the Amazon S3 bucket where
/// DynamoDB writes output records" (`OutputS3Configuration$S3Bucket`) — so the objects are
/// materialised when the records are done rather than when the call that started the load
/// returned, and with the permissions of the principal that asked for the operation
/// ([`write_bulk_operation_output`]). The records the clock has released are applied first,
/// so a reader that finds the load finished finds its output written too.
///
/// LOCKING: takes this service's guard itself and holds NONE of it while it writes, because
/// the write takes the object store's own guard.
pub fn write_due_bulk_operation_outputs<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<ComAmazonawsDynamodbDynamodb20120810State>,
    now: ::std::time::SystemTime,
) {
    let due = {
        let mut store = state.lock();
        store.apply_due_transitions(now);
        store.take_due_bulk_operation_outputs()
    };
    for report in due {
        let refused = write_bulk_operation_output(
            engine,
            &report.caller,
            &report.operation,
            &report.sources,
            &report.dropped,
            &report.skipped,
        );
        let Some(refused) = refused else {
            continue;
        };
        // The output IS the task's work, so a destination it could not report into is the
        // task failing — recorded on the operation, which is where every reader of it then
        // reports the reason from.
        let mut store = state.lock();
        if let Some(recorded) =
            store.bulk_operation_in_mut(&report.operation.region, &report.operation.arn)
        {
            recorded.failed_by(ImportFailure {
                code: refused.code,
                message: refused.message,
            });
        }
    }
}
