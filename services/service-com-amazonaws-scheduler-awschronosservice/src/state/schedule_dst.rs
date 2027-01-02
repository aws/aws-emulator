// SPDX-License-Identifier: CC0-1.0

//! The local instants a schedule's own ZONE does not have: a `cron(...)` expression whose
//! every occurrence falls in an hour that zone SKIPS.
//!
//! A `ScheduleExpression` names LOCAL times — "the timezone in which the scheduling
//! expression is evaluated" (`CreateSchedule$ScheduleExpressionTimezone`) — and a zone that
//! observes daylight-saving time has, once a year, a local hour that does not happen at all:
//! its clocks jump forward over it. A local time inside that hour names no instant in that
//! zone, so an occurrence stated at one could never be performed; a schedule whose
//! occurrences are ALL stated there would invoke its target never, and the write is refused
//! rather than stored as a schedule that silently does nothing.
//!
//! The rule is the sibling of the never-fires rule beside it
//! ([`super::schedule_definition::schedule_occurrence_violation`]), which asks the same
//! question of the window alone: both say the expression and what it is read WITH have no
//! reachable instant in common. They are worded apart because a caller fixes them
//! differently — a window has to be widened, while an occurrence in a skipped hour has to be
//! moved to an hour the zone has (the next existing one that day, or the same local time in a
//! zone without the transition) — so this one names the ZONE and the transition, and states
//! the window the way the never-fires sentence states it
//! ([`super::schedule_definition::echoed_instant`], shared so the two cannot echo one
//! boundary differently).
//!
//! WHICH instants an expression names is read by the same maintained parser the rest of this
//! service reads them with (the `cron` crate, over
//! [`super::schedule_definition::normalised_cron`]) and WHETHER a local time exists in a zone
//! by the IANA database `chrono-tz` carries, so nothing here holds a table of transitions:
//! the zone answers for its own.
//!
//! One concern, shared by the two operations that WRITE a schedule: both carry the
//! expression, the zone and the window, so an update cannot move a stored schedule onto an
//! expression a create would have refused.
//!
//! The refusal is the 400 `ValidationException` the whole write surface takes for a request
//! it will not store.

use ::std::time::{Duration, SystemTime};

use ::aws_smithy_types::DateTime;
use ::chrono::TimeZone;

use super::schedule_definition::{
    cron_body, documented_cron_fields, echoed_instant, expression_zone, normalised_cron,
    wall_clock,
};

/// How many of an expression's occurrences are examined for a reachable one.
///
/// A zone skips at most one hour a year, so an expression with ANY occurrence outside those
/// hours states one within a few of them: the first occurrence the zone has answers the
/// question, and the budget is what bounds the reading of an expression that has none — a
/// request never sizes the work its validation costs.
const MAX_EXAMINED_OCCURRENCES: usize = 64;

/// How far ahead the occurrences of an expression are examined when the request bounds the
/// window at its far end with nothing.
///
/// Long enough to hold several of a zone's yearly transitions, so an expression that states
/// occurrences only in skipped hours is read as stating them for as long as it recurs, and
/// short enough that the reading stays bounded.
const UNBOUNDED_WINDOW_HORIZON: Duration = Duration::from_secs(4 * 366 * 24 * 60 * 60);

/// How this service states an expression whose occurrences the schedule's zone does not have:
/// the daylight-saving class of the failure, naming the expression, the window it was read
/// with and the zone that skips the local time it names.
fn invocation_does_not_exist_in_the_zone(
    expression: &str,
    start_date: Option<DateTime>,
    end_date: Option<DateTime>,
    timezone: &str,
) -> String {
    format!(
        "The schedule expressions {expression}, with StartDate {} and EndDate {}, is invalid \
         because the scheduled invocation does not exist in the '{timezone}' time zone due to \
         daylight-savings time.",
        echoed_instant(start_date),
        echoed_instant(end_date)
    )
}

/// The zone `timezone` names and the NAME the sentence states it by — the value the request
/// carried, which is the member a caller has to correct.
///
/// The zone itself is resolved by the reading every rule of this service shares
/// ([`expression_zone`]), so `None` for a value no zone answers to, which is the zone rule's
/// own refusal ([`super::schedule_expression_timezone_violation`]) and not this one's.
fn zone_of(timezone: Option<&str>) -> Option<(::chrono_tz::Tz, String)> {
    let zone = expression_zone(timezone)?;
    let named = timezone
        .filter(|named| !named.is_empty())
        .unwrap_or_else(|| zone.name());
    Some((zone, named.to_string()))
}

/// One wire instant as the UTC date and time it names, or `None` for one no calendar reading
/// of this clock covers.
fn utc_instant(at: DateTime) -> Option<::chrono::DateTime<::chrono::Utc>> {
    ::chrono::DateTime::from_timestamp(at.secs(), at.subsec_nanos())
}

/// Whether `zone` HAS the local time `at`: a zone skips the hour its clocks jump over, and a
/// local time inside it names no instant at all.
fn zone_has_the_local_time(zone: ::chrono_tz::Tz, at: ::chrono::NaiveDateTime) -> bool {
    zone.from_local_datetime(&at).earliest().is_some()
}

/// Refuse a `cron(...)` expression whose every occurrence inside the schedule's window names
/// a local time the schedule's zone skips; `None` for an expression with a reachable
/// occurrence, for one that names none at all inside the window (the never-fires rule's own
/// condition and sentence), and for every expression of another form.
///
/// The occurrences are the expression's own local times, read as the zone's wall clock reads
/// them: the window opens at `StartDate` when the request carries one and at the instant of
/// the request otherwise — the same opening the rules beside this one read it at — and closes
/// at `EndDate` when the request carries one, or at the end of the span occurrences are
/// examined over ([`UNBOUNDED_WINDOW_HORIZON`]) when it does not.
pub(crate) fn schedule_dst_violation(
    expression: &str,
    timezone: Option<&str>,
    start_date: Option<DateTime>,
    end_date: Option<DateTime>,
    now: SystemTime,
) -> Option<String> {
    let body = cron_body(expression)?;
    let (zone, named) = zone_of(timezone)?;
    let schedule: ::cron::Schedule = normalised_cron(&documented_cron_fields(body)?)
        .parse()
        .ok()?;
    let opens = match start_date.and_then(utc_instant) {
        Some(start) => start,
        None => ::chrono::DateTime::<::chrono::Utc>::from(now),
    };
    // Every reading of an instant past this one is CHECKED, boundaries and offsets alike:
    // both boundaries are the request's own, so one near the end of what this calendar can
    // name states no window to examine rather than carrying the reading past it.
    let horizon = ::chrono::TimeDelta::from_std(UNBOUNDED_WINDOW_HORIZON).ok()?;
    let closes = match end_date.and_then(utc_instant) {
        Some(end) => end,
        None => opens.checked_add_signed(horizon)?,
    };
    let (opens, closes) = (wall_clock(zone, opens)?, wall_clock(zone, closes)?);
    // The shared grammar's own iterator is strictly after its argument, so an occurrence
    // exactly at the instant the window opens is admitted by probing from the tick before it.
    let probe = ::chrono::Utc
        .from_utc_datetime(&opens)
        .checked_sub_signed(::chrono::TimeDelta::nanoseconds(1))?;
    let mut skipped = 0_usize;
    for occurrence in schedule.after(&probe).take(MAX_EXAMINED_OCCURRENCES) {
        let at = occurrence.naive_utc();
        if at > closes {
            break;
        }
        if zone_has_the_local_time(zone, at) {
            return None;
        }
        skipped += 1;
    }
    (skipped > 0)
        .then(|| invocation_does_not_exist_in_the_zone(expression, start_date, end_date, &named))
}

#[cfg(test)]
mod tests {
    //! The rule this module owns, over a SET of zones, transitions and expressions rather than
    //! the one recorded pair. The same rule is driven through real requests, on both
    //! operations that write a schedule, in `tests/all/skipped_local_hour.rs`.

    use super::*;

    /// One instant, written as the UTC date and time it names.
    fn at(text: &str) -> ::chrono::DateTime<::chrono::Utc> {
        let naive = ::chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S")
            .unwrap_or_else(|error| panic!("the test's own instant {text:?} reads: {error}"));
        ::chrono::Utc.from_utc_datetime(&naive)
    }

    /// The same instant as the clock this service reads.
    fn clock(text: &str) -> SystemTime {
        SystemTime::from(at(text))
    }

    /// The same instant as a window boundary the request carries.
    fn boundary(text: &str) -> DateTime {
        DateTime::from(clock(text))
    }

    /// One spring-forward transition: the zone, the local date its clocks jump on, and the
    /// local time inside the hour it skips.
    struct Transition {
        case: &'static str,
        zone: &'static str,
        /// The cron fields naming the skipped local time: minute, hour, day, month.
        skipped: (u32, u32, u32, u32),
        /// The hour that day the zone DOES have, reached by the same minute an hour later.
        existing_hour: u32,
    }

    /// Transitions on three continents, so the rule is the zone's and not one zone's: the
    /// northern-hemisphere spring (March), the southern-hemisphere one (October), and a zone
    /// whose jump is at a different local hour from the others.
    const TRANSITIONS: &[Transition] = &[
        Transition {
            case: "a zone whose clocks jump 02:00 -> 03:00 in March",
            zone: "America/Los_Angeles",
            skipped: (30, 2, 14, 3),
            existing_hour: 3,
        },
        Transition {
            case: "a zone whose clocks jump 01:00 -> 02:00 in March",
            zone: "Europe/London",
            skipped: (30, 1, 28, 3),
            existing_hour: 2,
        },
        Transition {
            case: "a zone whose clocks jump 02:00 -> 03:00 in October",
            zone: "Australia/Sydney",
            skipped: (30, 2, 3, 10),
            existing_hour: 3,
        },
    ];

    /// The year every row's transition falls in, and a clock well before all of them.
    const TRANSITION_YEAR: u32 = 2027;
    const BEFORE_EVERY_TRANSITION: &str = "2027-01-01T00:00:00";

    /// The cron expression naming one local time of `TRANSITION_YEAR`.
    fn cron(minute: u32, hour: u32, day: u32, month: u32) -> String {
        format!("cron({minute} {hour} {day} {month} ? {TRANSITION_YEAR})")
    }

    /// RULE: an expression whose only occurrence names a local time its zone SKIPS is
    /// refused, and the same expression is accepted wherever the local time exists — in a
    /// zone with no such transition, at the next hour that zone does have, and on a day
    /// outside the transition.
    ///
    /// The rows differ along the zone, along the transition's own local hour, along the
    /// hemisphere (so along the month), and along which of the three the expression names.
    #[test]
    fn an_occurrence_in_a_skipped_local_hour_is_refused_and_an_existing_one_is_not() {
        let now = clock(BEFORE_EVERY_TRANSITION);
        for transition in TRANSITIONS {
            let (minute, hour, day, month) = transition.skipped;
            let zone: ::chrono_tz::Tz = transition
                .zone
                .parse()
                .unwrap_or_else(|_| panic!("case {:?}: the zone reads", transition.case));
            // The row's own data, proved against the zone rather than asserted: the local
            // time it names does not exist there, and the one an hour later does.
            let skipped_local = at(&format!(
                "{TRANSITION_YEAR}-{month:02}-{day:02}T{hour:02}:{minute:02}:00"
            ))
            .naive_utc();
            assert!(
                !zone_has_the_local_time(zone, skipped_local),
                "case {:?}: the test's own local time {skipped_local} must be one \
                 {} skips",
                transition.case,
                transition.zone
            );

            // (case, the expression, the zone it is read in, whether it is refused)
            let rows: [(String, String, Option<&str>, bool); 5] = [
                (
                    format!("{}: the skipped local time", transition.case),
                    cron(minute, hour, day, month),
                    Some(transition.zone),
                    true,
                ),
                (
                    format!("{}: the same local time in UTC", transition.case),
                    cron(minute, hour, day, month),
                    Some("UTC"),
                    false,
                ),
                (
                    format!("{}: the same local time in no zone at all", transition.case),
                    cron(minute, hour, day, month),
                    None,
                    false,
                ),
                (
                    format!("{}: the next hour the zone has", transition.case),
                    cron(minute, transition.existing_hour, day, month),
                    Some(transition.zone),
                    false,
                ),
                (
                    format!("{}: the same local time a day later", transition.case),
                    cron(minute, hour, day + 1, month),
                    Some(transition.zone),
                    false,
                ),
            ];

            for (case, expression, timezone, refused) in rows {
                let stated = schedule_dst_violation(&expression, timezone, None, None, now);
                let expected = refused.then(|| {
                    invocation_does_not_exist_in_the_zone(
                        &expression,
                        None,
                        None,
                        timezone.unwrap_or_default(),
                    )
                });
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected {expected:?}, got {stated:?}"
                );
            }
        }
    }

    /// RULE: only an expression whose EVERY occurrence in the window is unreachable is
    /// refused — one that also names an hour the zone has is a schedule that fires, and so is
    /// one whose series simply recurs past the transition.
    #[test]
    fn an_expression_that_also_names_a_reachable_occurrence_is_admitted() {
        let now = clock(BEFORE_EVERY_TRANSITION);
        let zone = Some("America/Los_Angeles");
        // (case, the expression)
        let rows: [(&str, &str); 4] = [
            (
                "the skipped local time on every day of the month",
                "cron(30 2 * 3 ? 2027)",
            ),
            (
                "the skipped local time every year the expression recurs",
                "cron(30 2 14 3 ? *)",
            ),
            (
                "the skipped local time beside an hour the zone has",
                "cron(30 2,4 14 3 ? 2027)",
            ),
            ("a series that is not local-time bound at all", "cron(0 * * * ? 2027)"),
        ];
        for (case, expression) in rows {
            let stated = schedule_dst_violation(expression, zone, None, None, now);
            assert!(
                stated.is_none(),
                "case {case:?}: expected the expression admitted, got {stated:?}"
            );
        }
    }

    /// RULE: the window is what the occurrences are examined inside — an occurrence in a
    /// skipped hour is refused while the window holds it, and the expression is left to the
    /// never-fires rule once the window holds no occurrence of it at all.
    #[test]
    fn the_window_bounds_which_occurrences_are_examined() {
        let expression = cron(30, 2, 14, 3);
        let now = clock(BEFORE_EVERY_TRANSITION);
        let zone = Some("America/Los_Angeles");
        // (case, StartDate, EndDate, whether it is refused)
        let rows: [(&str, Option<DateTime>, Option<DateTime>, bool); 4] = [
            ("a window the request leaves open", None, None, true),
            (
                "a window opening before the occurrence and closing after it",
                Some(boundary("2027-03-01T00:00:00")),
                Some(boundary("2027-04-01T00:00:00")),
                true,
            ),
            (
                "a window closing before the occurrence",
                None,
                Some(boundary("2027-02-01T00:00:00")),
                false,
            ),
            (
                "a window opening after the occurrence",
                Some(boundary("2027-06-01T00:00:00")),
                None,
                false,
            ),
        ];
        for (case, start_date, end_date, refused) in rows {
            let stated =
                schedule_dst_violation(&expression, zone, start_date, end_date, now);
            assert_eq!(
                stated.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {stated:?}"
            );
        }
    }

    /// RULE: the sentence names the expression, the window as this service echoes it and the
    /// zone the request stated, with a boundary the request left out stated as the absent
    /// instant.
    #[test]
    fn the_sentence_states_the_expression_the_window_and_the_zone() {
        let expression = cron(30, 2, 14, 3);
        let now = clock(BEFORE_EVERY_TRANSITION);
        let zone = "America/Los_Angeles";
        let start = boundary("2027-01-02T07:30:00");
        let stated = schedule_dst_violation(&expression, Some(zone), Some(start), None, now);
        let expected = format!(
            "The schedule expressions {expression}, with StartDate 2027-01-02T07:30 and EndDate \
             null, is invalid because the scheduled invocation does not exist in the \
             '{zone}' time zone due to daylight-savings time."
        );
        assert_eq!(
            stated.as_deref(),
            Some(expected.as_str()),
            "case \"a window stating only its start\": expected {expected:?}, got {stated:?}"
        );
    }

    /// RULE: both window boundaries are the REQUEST's own, so one at the very end of what a
    /// date can name is read like any other — the reading answers rather than carrying past
    /// what the calendar holds, in a zone ahead of UTC and in one behind it alike (a zone's
    /// offset moves such an instant either way).
    #[test]
    fn a_window_boundary_at_the_end_of_the_calendar_is_read_like_any_other() {
        let now = clock(BEFORE_EVERY_TRANSITION);
        let expression = cron(30, 2, 14, 3);
        // The ends of the range a wire instant can name at all, read off the calendar itself.
        let extremes = [
            (
                "the last instant a date can name",
                ::chrono::NaiveDateTime::MAX.and_utc().timestamp(),
            ),
            (
                "the first instant a date can name",
                ::chrono::NaiveDateTime::MIN.and_utc().timestamp(),
            ),
        ];
        for (instant_case, seconds) in extremes {
            let boundary = DateTime::from_secs(seconds);
            // One zone ahead of UTC and one behind it, so the offset is added in both
            // directions.
            for zone in ["Australia/Sydney", "America/Los_Angeles"] {
                for (member, start_date, end_date) in [
                    ("StartDate", Some(boundary), None),
                    ("EndDate", None, Some(boundary)),
                    ("both boundaries", Some(boundary), Some(boundary)),
                ] {
                    let case = format!("{instant_case} as {member} in {zone}");
                    let stated =
                        schedule_dst_violation(&expression, Some(zone), start_date, end_date, now);
                    let sentence = invocation_does_not_exist_in_the_zone(
                        &expression,
                        start_date,
                        end_date,
                        zone,
                    );
                    assert!(
                        stated.is_none() || stated.as_deref() == Some(sentence.as_str()),
                        "case {case:?}: expected either no refusal or this rule's own \
                         sentence, got {stated:?}"
                    );
                }
            }
        }
    }

    /// RULE: nothing but a `cron(...)` expression is read for a skipped local time — an
    /// `at(...)` instant and a `rate(...)` period name no local time of a zone's clock this
    /// rule is about — and neither is an expression, a zone or a body this service cannot read
    /// at all, each of which carries its own refusal.
    #[test]
    fn only_a_cron_expression_is_read_for_a_skipped_local_time() {
        let now = clock(BEFORE_EVERY_TRANSITION);
        let zone = Some("America/Los_Angeles");
        let rows: [(&str, &str); 6] = [
            ("a one-time instant inside the skipped hour", "at(2027-03-14T02:30:00)"),
            ("a period", "rate(5 minutes)"),
            ("text stating no documented form", "every night"),
            ("a cron body carrying too few fields", "cron(30 2 14)"),
            (
                "a cron body in the service's own dialect",
                "cron(30 2 ? 3 2#2 2027)",
            ),
            ("an empty expression", ""),
        ];
        for (case, expression) in rows {
            let stated = schedule_dst_violation(expression, zone, None, None, now);
            assert!(
                stated.is_none(),
                "case {case:?}: expected nothing stated about {expression:?}, got {stated:?}"
            );
        }
        // ...and a zone no IANA zone answers to is the zone rule's refusal, not this one's.
        let stated = schedule_dst_violation(&cron(30, 2, 14, 3), Some("Mars/Olympus"), None, None, now);
        assert!(
            stated.is_none(),
            "case \"a value naming no zone\": expected nothing stated, got {stated:?}"
        );
    }
}
