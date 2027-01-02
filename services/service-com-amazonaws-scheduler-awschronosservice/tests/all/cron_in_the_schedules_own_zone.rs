// SPDX-License-Identifier: CC0-1.0

//! A `cron(...)` `ScheduleExpression` read in the zone the schedule states it in, driven over
//! the real `restJson1` front door on both operations that write a schedule.
//!
//! RULE: a `cron(...)` body states WALL-CLOCK fields — minute, hour, day-of-month, month,
//! day-of-week and year — of "the timezone in which the scheduling expression is evaluated"
//! (`CreateSchedule$ScheduleExpressionTimezone`, UTC when the request states none), so the
//! instant one of them denotes is that local literal mapped to UTC through the zone's own
//! offset. The never-fires refusal therefore applies ONLY to an expression naming no
//! occurrence at or after the window's opening IN THAT ZONE: a body rendered from a client's
//! local wall clock a few minutes ahead is accepted whatever the sign of the zone's offset,
//! and reads back carrying exactly the expression and the zone it was written with, while the
//! same local literal a day behind names nothing and is refused 400 `ValidationException` —
//! `The schedule expression <expression>, with StartDate <start> and EndDate <end>, is invalid
//! because it will never schedule an invocation.`
//!
//! The rows span the class rather than one recorded pair: the zones differ along the SIGN and
//! the size of their current offset — two behind UTC, UTC itself, two ahead of it by whole
//! hours, one ahead by a half hour, and the zone furthest ahead of all — and each zone is
//! driven with the same shared UTC instant rendered in it, so the expressions differ only by
//! the offset the zone applies to one instant.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire_harness::{account_id, call, error_code, error_message, scheduler_router};

/// How far ahead of the clock the accepted rows name their minute, in minutes.
///
/// Generous on purpose: the minute a row names has to still be ahead of the clock when the
/// request reaches the handler, however slowly the host gets there, and nothing here waits
/// for it — what is under test is what the WRITE answers, not a delivery.
const AHEAD_MINUTES: i64 = 10;

/// The zones every row is driven in: the sign of the offset is the thing that differs, since
/// a zone behind UTC is the case whose local literal reads as already past when the fields are
/// read in UTC instead.
const ZONES: &[&str] = &[
    "America/Los_Angeles",
    "America/New_York",
    "UTC",
    "Europe/Berlin",
    "Asia/Kolkata",
    "Australia/Sydney",
    "Pacific/Kiritimati",
];

/// The queue and role every schedule below targets. Both are only SHAPED like resources: this
/// router mounts neither SQS nor IAM, and what is under test is the expression.
fn target() -> Value {
    json!({
        "Arn": format!("arn:aws:sqs:eu-west-2:{}:nightly", account_id()),
        "RoleArn": format!("arn:aws:iam::{}:role/scheduled", account_id())
    })
}

/// A write body stating `expression`, evaluated in `timezone`, with no window at all.
fn write_body(expression: &str, timezone: &str) -> Value {
    json!({
        "ScheduleExpression": expression,
        "ScheduleExpressionTimezone": timezone,
        "FlexibleTimeWindow": { "Mode": "OFF" },
        // DISABLED: what is under test is what the write ACCEPTS, and nothing here watches
        // for an occurrence.
        "State": "DISABLED",
        "Target": target()
    })
}

/// The six documented fields `at` names, as a client renders them from its own local wall
/// clock: minute, hour, day-of-month, month, no specific day-of-week, and the local year — so
/// the expression names that one minute and no other.
fn rendered(at: chrono::NaiveDateTime) -> String {
    format!("cron({})", at.format("%-M %-H %-d %-m ? %Y"))
}

/// The local wall clock of `at` in `zone`, read off the IANA database rather than computed
/// here.
fn local(zone: &str, at: chrono::DateTime<chrono::Utc>) -> chrono::NaiveDateTime {
    let zone: chrono_tz::Tz = zone
        .parse()
        .unwrap_or_else(|_| panic!("the suite's own zone {zone:?} must be an IANA zone"));
    chrono::TimeZone::from_utc_datetime(&zone, &at.naive_utc()).naive_local()
}

/// The sentence a write naming no occurrence at all is refused with.
///
/// Spelled here rather than read from the implementation ON PURPOSE: a suite that took the
/// wording from what serves it would still pass if that wording moved.
fn expected_refusal(expression: &str) -> String {
    format!(
        "The schedule expression {expression}, with StartDate null and EndDate null, is invalid \
         because it will never schedule an invocation."
    )
}

/// One row: the zone, the expression rendered in it, and whether the rule refuses it.
struct Row {
    case: String,
    zone: &'static str,
    expression: String,
    refused: bool,
}

/// Every row: for each zone, the local literal of one shared instant a few minutes ahead of
/// the clock (accepted), and the same local minute a day behind it with its year pinned
/// (refused).
fn rows() -> Vec<Row> {
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    let ahead = now + chrono::TimeDelta::minutes(AHEAD_MINUTES);
    let behind = ahead - chrono::TimeDelta::days(1);
    let mut rows = Vec::new();
    for zone in ZONES {
        rows.push(Row {
            case: format!("{zone}: a local minute still ahead of the clock"),
            zone,
            expression: rendered(local(zone, ahead)),
            refused: false,
        });
        rows.push(Row {
            case: format!("{zone}: the same local minute a day behind it"),
            zone,
            expression: rendered(local(zone, behind)),
            refused: true,
        });
    }
    rows
}

/// `POST /schedules/{name}`.
async fn create(router: &MultiServiceRouter, name: &str, body: Value) -> (u16, Value) {
    call(router, "POST", &format!("/schedules/{name}"), Some(body)).await
}

/// `PUT /schedules/{name}`.
async fn update(router: &MultiServiceRouter, name: &str, body: Value) -> (u16, Value) {
    call(router, "PUT", &format!("/schedules/{name}"), Some(body)).await
}

/// `GET /schedules/{name}`.
async fn read(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    call(router, "GET", &format!("/schedules/{name}"), None).await
}

/// Every row through `CreateSchedule`: an expression whose fields denote a future instant in
/// the zone the request named is accepted and reads back unchanged, whatever the sign of that
/// zone's offset; one whose only occurrence is behind the clock there is refused and stores
/// nothing.
#[tokio::test]
async fn a_cron_naming_a_future_local_minute_is_accepted_in_every_zone() {
    let router = scheduler_router();

    for (index, row) in rows().iter().enumerate() {
        let case = row.case.as_str();
        let name = format!("created-{index}");
        let (status, answer) = create(&router, &name, write_body(&row.expression, row.zone)).await;
        let (read_status, stored) = read(&router, &name).await;

        if row.refused {
            let expected = expected_refusal(&row.expression);
            assert_eq!(
                (status, error_code(&answer).as_str(), error_message(&answer).as_str()),
                (400, "ValidationException", expected.as_str()),
                "case {case:?}: expected the never-fires refusal, got {status} {answer}"
            );
            assert_eq!(
                (read_status, error_code(&stored).as_str()),
                (404, "ResourceNotFoundException"),
                "case {case:?}: a refused create must store nothing, got {read_status} {stored}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: {} must be accepted, got {status} {answer}",
                row.expression
            );
            assert_eq!(
                (
                    read_status,
                    stored["ScheduleExpression"].as_str(),
                    stored["ScheduleExpressionTimezone"].as_str()
                ),
                (200, Some(row.expression.as_str()), Some(row.zone)),
                "case {case:?}: expected the schedule read back as written, got {read_status} \
                 {stored}"
            );
        }
    }
}

/// The same rule on the other write path: an update onto an expression with a future local
/// minute in the zone it states is applied, and one onto an expression that names nothing
/// there is refused and leaves the stored expression alone.
#[tokio::test]
async fn an_update_is_held_to_the_same_reading_of_the_zone() {
    let router = scheduler_router();
    let seeded_expression = "rate(1 day)";

    for (index, row) in rows().iter().enumerate() {
        let case = row.case.as_str();
        let name = format!("updated-{index}");
        let (status, answer) = create(
            &router,
            &name,
            write_body(seeded_expression, "Europe/London"),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup for case {case:?}: the seeded create must succeed, got {status} {answer}"
        );

        let (status, answer) = update(&router, &name, write_body(&row.expression, row.zone)).await;
        let (read_status, stored) = read(&router, &name).await;
        assert_eq!(
            read_status, 200,
            "case {case:?}: the seeded schedule must still be readable, got {read_status} \
             {stored}"
        );

        if row.refused {
            let expected = expected_refusal(&row.expression);
            assert_eq!(
                (status, error_code(&answer).as_str(), error_message(&answer).as_str()),
                (400, "ValidationException", expected.as_str()),
                "case {case:?}: expected the never-fires refusal from the update too, got \
                 {status} {answer}"
            );
            assert_eq!(
                stored["ScheduleExpression"].as_str(),
                Some(seeded_expression),
                "case {case:?}: a refused update must leave the stored expression alone, got \
                 {stored}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: the update must be applied, got {status} {answer}"
            );
            assert_eq!(
                (
                    stored["ScheduleExpression"].as_str(),
                    stored["ScheduleExpressionTimezone"].as_str()
                ),
                (Some(row.expression.as_str()), Some(row.zone)),
                "case {case:?}: expected the applied expression read back, got {stored}"
            );
        }
    }
}
