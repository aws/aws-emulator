Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: b35a37ebf3037bac33d4ac2bf4f63727ff6140fe

# ModifyReportDefinition overwrites next_delivery_due without materialising the delivery the clock had already made due, so that delivery is silently discarded

_Filed: 2026-12-08T22:54:11Z_
_Operation: ModifyReportDefinition | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b35a37ebf3037bac33d4ac2bf4f63727ff6140fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every report this service accepts carries one scheduled instant, `StoredReport::next_delivery_due`, and the crate states that a delivery the clock has made due is performed by `materialise_due_deliveries`. That helper is called from exactly ONE place in the crate — the `DescribeReportDefinitions` handler. `ModifyReportDefinition` does not call it, yet it is the one other path that OVERWRITES the stored due instant: after replacing the definition it calls `schedule_delivery(delivery_due)` with a fresh instant read from the clock before the lock.

So when a report's due instant has already passed and the next call a client makes is `ModifyReportDefinition` rather than a read, the owed delivery is erased without ever being performed: no manifest is written into the destination bucket, no `LastStatus`/`lastDelivery` is recorded, and nothing in the store remembers a delivery was owed. `StoredReport::record_delivery` cannot repair this afterwards, because it refuses to record anything once the schedule has moved on (`if self.next_delivery_due != Some(due_at) { return; }`).

The result is that WHETHER a delivery happens at all becomes a function of which call the client makes next, which is the opposite of the rule the delivery module states for itself ("WHEN a delivery happens is the CLOCK's, not a caller's"). A client that updates a definition more often than `DELIVERY_INTERVAL` never gets a delivery performed for that report, even with a destination bucket whose policy grants the write; the report keeps reporting `{lastDelivery: "", lastStatus: ""}` and the bucket stays empty. The create path has no such problem (it refuses a duplicate name, so it never overwrites an existing schedule) and the delete path legitimately drops the report altogether — the update path is the only one that destroys an owed delivery while keeping the report.

## Evidence

The rule the crate states for itself — services/.../src/state/delivery.rs:16-20:
```
//! WHEN a delivery happens is the CLOCK's, not a caller's: the operations that accept a
//! definition record the instant the next delivery falls due
//! ([`StoredReport::next_delivery_due`]) and [`materialise_due_deliveries`] performs
//! whatever that stored instant has already made due, against the clock of the emulator the
//! store belongs to ([`::service_common::clock`]).
```
and src/state/delivery.rs:3-14: "a delivery is work this service OWES every definition it accepts".

The only call site of that helper — services/.../src/ops/describe_report_definitions.rs:180:
```
        crate::state::materialise_due_deliveries(&*self.engine);
```
(grep over the crate for `materialise_due_deliveries` returns only its definition at src/state/delivery.rs:151, doc references at src/state.rs:285,325 and src/state/delivery_grant.rs:32, and this one call.)

The update path overwriting the stored instant without performing it — services/.../src/ops/modify_report_definition.rs:178 and :214-219:
```
        let delivery_due = crate::state::delivery_falls_due(&*self.engine);
...
        store.reports[at].definition = input.report_definition;
        // The replacement names the destination the next delivery has to be judged against,
        // so the report's DELIVERY SCHEDULE restarts from this call: the next delivery falls
        // due a span after the update rather than at an instant the previous definition
        // earned (`crate::state::delivery`).
        store.reports[at].schedule_delivery(delivery_due);
```
Nothing between the lock (line 180) and this write performs the delivery the previous instant had already made due.

Why it cannot be recovered later — services/.../src/state/delivery.rs:115-121:
```
    /// A report whose schedule has moved on since `due_at` records nothing: that delivery
    /// has already been performed, so two passes racing on one due delivery leave exactly
    /// what one pass would have.
    pub fn record_delivery(&mut self, due_at: Instant, status: &str, now: Instant) {
        if self.next_delivery_due != Some(due_at) {
            return;
        }
```

Test coverage: tests/all/delivery_schedule_one_rule.rs:276-300 is the only suite that modifies a definition against the schedule, and it deliberately calls `ModifyReportDefinition` only `row.part` (strictly less than one span) after the previously performed delivery — "The update's span: it starts at the update, PART of the span after that delivery" — so no row has a delivery overdue at the instant of the update. The overdue-at-update case is unpinned by any test.

## Steps to Reproduce

1. Mount this service and Amazon S3 on one shared engine and stop the emulator clock (`service_common::clock::stop`), as tests/all/delivery_schedule_one_rule.rs:61-64 does.
2. Create the destination bucket and put on it a policy granting `billingreports.amazonaws.com` s3:GetBucketAcl, s3:GetBucketPolicy and s3:PutObject (the grant src/state/delivery_grant.rs:48-55 checks).
3. PutReportDefinition with a definition naming that bucket — HTTP 200; the first delivery is now due one DELIVERY_INTERVAL later (src/ops/put_report_definition.rs:238).
4. Advance the emulator clock by DELIVERY_INTERVAL (or more) WITHOUT calling DescribeReportDefinitions, so the delivery is due but not yet materialised.
5. Call ModifyReportDefinition for that report with the same (or any valid) definition — HTTP 200; src/ops/modify_report_definition.rs:219 replaces the due instant with now+DELIVERY_INTERVAL.
6. Call DescribeReportDefinitions immediately: the report still reports ReportStatus {lastDelivery: "", lastStatus: ""}, and S3 GetObject of `<S3Prefix>/<ReportName>/<ReportName>-Manifest.json` answers 404 — the delivery the clock had already made due was never performed and is now unrecoverable (src/state/delivery.rs:119-121).
