// SPDX-License-Identifier: CC0-1.0

//! How WIDE a fractional-seconds component each instant this service reports carries.
//!
//! RFC 3339 leaves the fractional-seconds component OPTIONAL and its width to the writer, so
//! `@timestampFormat("date-time")` settles the FORM of a member's text but not its width, and
//! this service does not answer one width for every instant it reports:
//!
//! * the instants that date the RUN of a unit of work — when it started and when it ended,
//!   and the instant a worker's own report about a session action is dated by — are published
//!   at a FIXED millisecond width: three fractional digits, written even for an instant that
//!   falls on a whole second (`2026-12-01T10:00:00.000Z`), and a finer instant truncated to
//!   its milliseconds;
//! * every other instant — a resource's `createdAt`/`updatedAt`, the window a budget's
//!   schedule names, when a queue's scheduling was stopped — is published at the width its own
//!   record carries: the same three digits where the instant has milliseconds, and no
//!   fractional component at all where it falls on the second (`2026-12-17T00:00:00Z`).
//!
//! A run window travels under the members this model binds to its own `StartedAt` and
//! `EndedAt` timestamp shapes — the session, the session action, and the job, step and task
//! whose run those actions are — and a worker's own report is dated by the session action's
//! `workerUpdatedAt`. Those member NAMES are what this module keys the width on, so every
//! read path that projects such a record (the single read, the listing and the batch read
//! alike) publishes one instant one way, and a read path added later is covered by the same
//! rule rather than by a list it has to be added to.
//!
//! `tests/all/date_time_wire_form.rs` holds the names to the model — every member the model
//! binds to `StartedAt` or `EndedAt` is one of them — and both widths to the wire.

use ::service_common::date_time_json::{FractionalSeconds, RecordFractionalSeconds};

/// The member names an instant of the kind above travels under: the two ends of a run window,
/// and the instant the worker's own report about a session action is dated by.
const FIXED_WIDTH_MEMBERS: [&str; 3] = ["startedAt", "endedAt", "workerUpdatedAt"];

/// The widths above, as the resolver this service's protocol settles each date-time's
/// fractional-second component with.
///
/// The resolver the protocol seam takes is handed the absolute id of the member being written
/// (`"<namespace>#<Shape>$<member>"`) and the identity of the record it belongs to; the width
/// this service answers is a property of the MEMBER — which instant of a record it is — so no
/// record is nominated and only the member's own name is read.
#[derive(Debug, Clone, Copy)]
pub(super) struct ReportedInstantWidths;

impl RecordFractionalSeconds for ReportedInstantWidths {
    fn identifies_record(&self, _member: &str) -> bool {
        // No width here is keyed to WHICH record is being written, so no member of one needs
        // to be remembered as its identity.
        false
    }

    fn fraction(&self, _record: Option<&str>, member: &str) -> FractionalSeconds {
        match member.rsplit_once('$') {
            Some((_, name)) if FIXED_WIDTH_MEMBERS.contains(&name) => {
                FractionalSeconds::Milliseconds
            }
            _ => FractionalSeconds::OptionalMilliseconds,
        }
    }
}

#[cfg(test)]
mod tests {
    //! That the resolver answers each width for the members it is about, keyed by the member
    //! and not by the record.

    use super::*;

    /// The service's own namespace, as every member id the codec hands the resolver carries
    /// it.
    const NAMESPACE: &str = "com.amazonaws.deadline";

    /// RULE: the two ends of a run window and a worker's own report instant are answered at a
    /// fixed millisecond width, wherever they are read from; every other date-time member is
    /// answered at the width its record carries.
    ///
    /// The rows differ along what the rule generalises over: which member it is, which record
    /// projects it (a single read's response, a listing's summary, a batch read's item), and
    /// whether a record identity was reached before it.
    #[test]
    fn each_member_is_answered_at_the_width_its_kind_is_published_at() {
        // (case, member id, the width expected)
        let rows: [(&str, &str, FractionalSeconds); 12] = [
            (
                "a session action's start, on the single read",
                "GetSessionActionResponse$startedAt",
                FractionalSeconds::Milliseconds,
            ),
            (
                "a session action's end, on the single read",
                "GetSessionActionResponse$endedAt",
                FractionalSeconds::Milliseconds,
            ),
            (
                "the worker's own report instant",
                "GetSessionActionResponse$workerUpdatedAt",
                FractionalSeconds::Milliseconds,
            ),
            (
                "a session action's start, in a listing's summary",
                "SessionActionSummary$startedAt",
                FractionalSeconds::Milliseconds,
            ),
            (
                "a session action's end, in a batch read's item",
                "BatchGetSessionActionItem$endedAt",
                FractionalSeconds::Milliseconds,
            ),
            (
                "a session's start",
                "GetSessionResponse$startedAt",
                FractionalSeconds::Milliseconds,
            ),
            (
                "a session's end, in a worker's listing",
                "WorkerSessionSummary$endedAt",
                FractionalSeconds::Milliseconds,
            ),
            (
                "a job's run window",
                "GetJobResponse$startedAt",
                FractionalSeconds::Milliseconds,
            ),
            (
                "a task's run window",
                "GetTaskResponse$endedAt",
                FractionalSeconds::Milliseconds,
            ),
            (
                "when a resource was created",
                "GetFarmResponse$createdAt",
                FractionalSeconds::OptionalMilliseconds,
            ),
            (
                "when a session was last updated",
                "GetSessionResponse$updatedAt",
                FractionalSeconds::OptionalMilliseconds,
            ),
            (
                "the window a budget's schedule names",
                "FixedBudgetSchedule$startTime",
                FractionalSeconds::OptionalMilliseconds,
            ),
        ];

        for (case, member, expected) in rows {
            let id = format!("{NAMESPACE}#{member}");
            let answered = ReportedInstantWidths.fraction(None, &id);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {id} to be published at {expected:?}, got {answered:?}"
            );
            // The width is the member's own, so the record a value was reached through cannot
            // change it.
            let keyed = ReportedInstantWidths.fraction(Some("session-00000000000000000000000000000000"), &id);
            assert_eq!(
                keyed, expected,
                "case {case:?}: expected {id} to be published at {expected:?} whichever record \
                 it was reached through, got {keyed:?}"
            );
        }
    }

    /// RULE: no member carries the identity this resolver keys a width by, because none of
    /// its widths is keyed by a record.
    #[test]
    fn no_member_is_nominated_as_a_record_identity() {
        for member in [
            "GetSessionActionResponse$sessionActionId",
            "GetSessionResponse$sessionId",
            "GetFarmResponse$farmId",
        ] {
            let id = format!("{NAMESPACE}#{member}");
            assert!(
                !ReportedInstantWidths.identifies_record(&id),
                "case {member:?}: no member identifies a record for this resolver, got one"
            );
        }
    }
}
