// SPDX-License-Identifier: CC0-1.0

//! The GRID of period windows ONE metric alarm's evaluation grades: where the boundaries of
//! those windows fall, and which of them an evaluation reads the series over.
//!
//! "The evaluation window that an alarm uses to select the range of metric data that it
//! evaluates each time it runs. This is a union type. Set exactly one of its members,
//! `SlidingWindow` or `WallClockWindow`. If you don't set `EvaluationWindow`, the alarm uses a
//! `SlidingWindow` by default." (`MetricAlarm$EvaluationWindow`) — so the configuration of an
//! alarm chooses which of two grids its evaluation reads the series over, and an alarm that
//! chooses neither is read over the rolling one:
//!
//! * a SLIDING window "advances each time the alarm is evaluated, forming a rolling time
//!   window" (`SlidingWindow`), so its range ends where the clock has carried it
//!   ([`rolling_range_end`]) and its period boundaries are counted BACK from that end — they lie
//!   wherever the clock has carried them rather than on the calendar, which is why such a range
//!   reaches back ACROSS the boundary the alarm's period repeats at: "the fastest detection";
//! * a WALL CLOCK window "aligns the evaluated range to fixed clock boundaries that match the
//!   alarm's period, such as the top of the hour, midnight, or the start of the calendar week,
//!   optionally in a specific time zone" (`WallClockWindow`), so its range begins at the
//!   boundary the alarm's own period repeats at.
//!
//! What the two windows share is HOW a period is aggregated: "CloudWatch aggregates all data
//! points with time stamps that fall within each one-hour period", so which period a datapoint
//! belongs to is decided by its own time stamp against the boundaries of the grid it is graded on.
//! Where the two differ is where those boundaries fall AND which of the periods they lay an
//! evaluation grades:
//!
//! * an ALIGNED grid lays its periods on the clock boundaries the alarm's period repeats at, so
//!   the newest it grades is the newest of THOSE that has closed;
//! * a ROLLING grid lays its periods back from the end the clock has carried its range to
//!   ([`rolling_range_end`]), which moves a storage granule at a time rather than a period at a
//!   time, so the newest period it grades is the one closing at the newest granule boundary the
//!   clock has PASSED — the window a client chooses "when you need the fastest detection", whose
//!   newest closed period reaches a breach up to a period sooner than an aligned grid's does.
//!
//! NEITHER grid grades a period the clock is still inside: such a period is still being published
//! into, so nothing of it is aggregated into a datapoint until its own boundary has passed and an
//! evaluation can conclude nothing of it — neither that it held nothing, nor that what it holds
//! now is what it will hold. Every period an evaluation grades therefore ends at or before the
//! instant that evaluation ran.
//!
//! ([`EvaluationGrid::newest_graded_period`] is the one reading of both.)
//!
//! The zone the boundaries are the clock's own in is the one the window names, and it shifts
//! them "for all periods, including periods of one hour or shorter"
//! (`WallClockWindow$Timezone`), read in each of the three forms that member documents — an
//! IANA name, a fixed UTC offset, and an offset prefixed with `UTC` — through the same IANA
//! database every other zone of this service is resolved against
//! ([`crate::state::alarm_mute_rules`]). Which clock boundary a period repeats at is the
//! period's own: the top of the minute, the five-minute mark, the top of the hour and midnight
//! are multiples of those periods measured on that clock, while a week-wide period begins where
//! a calendar week does ([`CALENDAR_WEEK_SHIFT_SECS`]).

use ::chrono::{DateTime, FixedOffset, Offset};
use ::chrono_tz::Tz;

use crate::ops::types::{EvaluationWindow, MetricAlarm};

/// The zone an aligned window's boundaries are the clock's own in when its configuration names
/// none: "If you don't specify a time zone, CloudWatch uses `UTC`."
/// (`WallClockWindow$Timezone`) — which is this store's own clock, so its boundaries need no
/// shift at all.
const UTC_SHIFT_SECS: f64 = 0.0;

/// The granularity a datapoint of a REGULAR-resolution series is aggregated at, in seconds.
///
/// "Setting this to 60 specifies this metric as regular resolution, which CloudWatch stores at
/// 1-minute resolution." (`MetricDatum$StorageResolution`,
/// `smithy_query(query="doc",shape="MetricDatum",member="StorageResolution")`) — the finest
/// instant such a series has a value at ([`crate::state::StoredDatum::aggregated_instant`]), and
/// so the granularity the start of a ROLLING range is read at
/// ([`EvaluationGrid::look_back_start`]): a span stated finer than that would name an instant no
/// series this store holds has a value at.
const REGULAR_RESOLUTION_SECS: f64 = 60.0;

/// The prefix an offset-prefixed zone identifier carries: "an offset-prefixed identifier (for
/// example, `UTC+05:30`)" (`WallClockWindow$Timezone`).
const OFFSET_PREFIX: &str = "UTC";

/// The step an offset-stated zone's offset has to be a multiple of: "The offset must be aligned
/// to a multiple of 5 minutes." (`WallClockWindow$Timezone`), in seconds.
const OFFSET_STEP_SECS: i32 = 5 * 60;

/// How wide a WEEK-long period is, the widest an aligned window may carry.
const WEEK_SECS: f64 = 604_800.0;

/// How far the start of a CALENDAR WEEK sits from the epoch's own multiples of a week.
///
/// An aligned range begins at "fixed clock boundaries that match the alarm's period, such as the
/// top of the hour, midnight, or the start of the calendar week" (`WallClockWindow`), so a
/// week-wide period begins where a calendar week does: at midnight on Sunday, the day a calendar
/// week starts on. The epoch itself fell on a Thursday (1 January 1970), so ITS multiples of a
/// week are Thursdays — four days past the Sunday the calendar week containing the epoch began
/// at, which is how far the grid has to move to lay its boundaries on calendar weeks.
///
/// Every shorter period an aligned window may carry divides a day, so for those the multiples of
/// the period already fall on the clock boundary that period repeats at — the top of the minute,
/// the five-minute mark, the top of the hour, midnight — and nothing is moved.
const CALENDAR_WEEK_SHIFT_SECS: f64 = 4.0 * 86_400.0;

/// The grid of period windows ONE alarm's evaluation grades its series over.
///
/// What decides which periods an evaluation covers is where the boundaries between those periods
/// fall, which comes from the alarm's `EvaluationWindow`; which of them it GRADES is the same for
/// either window — the ones that have closed ([`Self::newest_graded_period`]). Everything else
/// about the evaluation is the same for either window too — the statistic over each period, the
/// m-of-n predicate, the missing-data treatment and the explanation — so this is the whole of the
/// difference between them.
#[derive(Debug, Clone, Copy)]
pub struct EvaluationGrid {
    /// How far ahead of UTC the zone an aligned window is read in runs; nothing for a rolling
    /// window, whose boundaries are the ones a metric is aggregated into
    /// ([`Self::boundary_shift_secs`]).
    shift_secs: f64,
    /// Whether the boundaries between the periods are the CALENDAR's own — the clock boundaries
    /// an aligned window's period repeats at — rather than counted back from the end the range
    /// has rolled to.
    aligned: bool,
}

impl EvaluationGrid {
    /// The grid `alarm`'s evaluation grades its periods on, as the clock stands at `now_secs`.
    ///
    /// An alarm whose `EvaluationWindow` is a wall clock window is graded on the boundaries of
    /// the zone that window names; every other alarm — one that names a sliding window, and one
    /// that names no evaluation window at all, which "uses a `SlidingWindow` by default"
    /// (`EvaluationWindow`) — is graded on the rolling grid.
    #[must_use]
    pub fn of(alarm: &MetricAlarm, now_secs: f64) -> Self {
        match alarm.evaluation_window.as_ref() {
            Some(EvaluationWindow::WallClockWindow(window)) => Self {
                shift_secs: zone_shift_secs(window.timezone.as_deref(), now_secs),
                aligned: true,
            },
            _ => Self::rolling(),
        }
    }

    /// The grid an alarm with no aligned window is graded on: the rolling one, whose boundaries
    /// are counted back from the end its range has rolled to rather than laid on the calendar.
    #[must_use]
    pub fn rolling() -> Self {
        Self {
            shift_secs: UTC_SHIFT_SECS,
            aligned: false,
        }
    }

    /// How far this grid's boundaries are shifted from the epoch's own multiples of `period`, for
    /// an evaluation running at `now_secs`.
    ///
    /// An ALIGNED grid's boundaries are the clock's own in the zone the window names, which moves
    /// them by how far ahead of UTC that zone runs, and the ones of a week-wide period are the
    /// starts of calendar weeks rather than the epoch's own Thursdays
    /// ([`CALENDAR_WEEK_SHIFT_SECS`]) — a fixed grid, the same for every evaluation of the alarm.
    ///
    /// A ROLLING grid is not laid on the calendar at all: its range "advances each time the alarm
    /// is evaluated, forming a rolling time window" (`SlidingWindow`), so its boundaries are
    /// counted BACK from the end that range has rolled to ([`rolling_range_end`]) and lie wherever
    /// the clock has carried them. Where the period is no wider than the granularity that end is
    /// read at, the end is itself a multiple of the period and the grid is the one a metric is
    /// aggregated into — "CloudWatch aggregates all data points with time stamps that fall within
    /// each one-hour period" — so nothing is moved for a one-minute or high-resolution alarm.
    fn boundary_shift_secs(self, now_secs: f64, period: f64) -> f64 {
        if !self.aligned {
            return -rolling_range_end(now_secs, period).rem_euclid(period);
        }
        if period == WEEK_SECS {
            return self.shift_secs + CALENDAR_WEEK_SHIFT_SECS;
        }
        self.shift_secs
    }

    /// Which of this grid's periods `instant` falls in, as a count of whole periods, for an
    /// evaluation running at `now_secs`.
    fn period_index(self, now_secs: f64, instant: f64, period: f64) -> f64 {
        ((instant + self.boundary_shift_secs(now_secs, period)) / period).floor()
    }

    /// The instant the `index`th period of this grid begins at, for an evaluation running at
    /// `now_secs`.
    ///
    /// The periods are the ones this store's readers fold a series into, so where one begins is
    /// the shared definition ([`crate::state::window_start`]) measured from the boundary this
    /// grid puts at the epoch: one definition of a period's start serves the alarm evaluator and
    /// the metric readers.
    fn period_start(self, now_secs: f64, index: f64, period: f64) -> f64 {
        #[allow(clippy::cast_possible_truncation)]
        let index = index as i64;
        crate::state::window_start(-self.boundary_shift_secs(now_secs, period), index, period)
    }

    /// The newest period of this grid an evaluation running at `now_secs` GRADES, as a count of
    /// whole periods.
    ///
    /// The two grids answer this differently, and it is the whole of what a client chooses an
    /// evaluation window for:
    ///
    /// * an ALIGNED grid grades the newest period that has CLOSED — the one before the period the
    ///   evaluation instant falls in. Such a window "aligns the evaluated range to fixed clock
    ///   boundaries that match the alarm's period" (`WallClockWindow`), and the aligned period the
    ///   clock is in is still being published into: "CloudWatch aggregates all data points with
    ///   time stamps that fall within each one-hour period", and that aggregation is not in until
    ///   the period's own boundary has passed, so an evaluation can conclude nothing of it —
    ///   neither that it held nothing, nor that what it holds now is what it will hold;
    /// * a ROLLING grid grades the period that ends where its range ends ([`rolling_range_end`]),
    ///   which is the newest period that has closed on boundaries counted back from the newest
    ///   storage granule the clock has passed. A sliding window "advances each time the alarm is
    ///   evaluated, forming a rolling time window" (`SlidingWindow`) and is what a client chooses
    ///   "when you need the fastest detection": its boundaries do not wait for a calendar boundary
    ///   of the alarm's own period, so its newest closed period reaches a breach up to a period
    ///   sooner than an aligned grid's does. The period the evaluation instant itself falls in is
    ///   graded by neither grid: it is still being published into.
    #[must_use]
    pub fn newest_graded_period(self, now_secs: f64, period: f64) -> f64 {
        if self.aligned {
            return self.period_index(now_secs, now_secs, period) - 1.0;
        }
        // The boundaries of a rolling grid are counted back from the end its range has rolled to,
        // so that end is itself a boundary ([`Self::boundary_shift_secs`]): the period it opens is
        // the one after the newest this evaluation grades.
        self.period_index(now_secs, rolling_range_end(now_secs, period), period) - 1.0
    }

    /// The instant the range an evaluation running at `now_secs` grades ENDS at, the range being
    /// half-open on it: the end of the newest period that evaluation grades.
    #[must_use]
    pub fn range_end(self, now_secs: f64, period: f64) -> f64 {
        self.period_start(
            now_secs,
            self.newest_graded_period(now_secs, period) + 1.0,
            period,
        )
    }

    /// The instant the `index`th period back from the newest one an evaluation running at
    /// `now_secs` grades BEGINS at, which is the time stamp a datapoint aggregated out of that
    /// period carries.
    #[must_use]
    pub fn window_start(self, now_secs: f64, index: usize, period: f64) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let periods_back = index as f64;
        self.period_start(
            now_secs,
            self.newest_graded_period(now_secs, period) - periods_back,
            period,
        )
    }

    /// The instant the range an evaluation running at `now_secs` READS OVER begins at, for a
    /// look-back of `evaluation_periods` periods `period` seconds wide — the span the state it
    /// computes was decided over, and the one its decision record opens at.
    ///
    /// The start of the OLDEST period of that look-back, on whichever grid the alarm's window
    /// laid those periods: a clock boundary the alarm's period repeats at for an ALIGNED window,
    /// which "aligns the evaluated range to fixed clock boundaries that match the alarm's period"
    /// (`WallClockWindow`), and the look-back's own width behind the end the ROLLING range has
    /// advanced to ([`rolling_range_end`]) for a window that "advances each time the alarm is
    /// evaluated, forming a rolling time window" (`SlidingWindow`) — which is why an alarm whose
    /// period is wider than the granularity that end is read at opens its span INSIDE the aligned
    /// period the clock is in rather than on that period's boundary.
    #[must_use]
    pub fn look_back_start(self, now_secs: f64, evaluation_periods: usize, period: f64) -> f64 {
        self.window_start(now_secs, evaluation_periods.saturating_sub(1), period)
    }

    /// Which of this grid's periods `instant` falls in, counted BACK from the newest period an
    /// evaluation running at `now_secs` grades; `None` for an instant in a period newer than
    /// that one, which a later evaluation grades and this one does not.
    #[must_use]
    pub fn periods_back(self, now_secs: f64, instant: f64, period: f64) -> Option<usize> {
        let periods_back = self.newest_graded_period(now_secs, period)
            - self.period_index(now_secs, instant, period);
        if periods_back < 0.0 {
            return None;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let periods_back = periods_back as usize;
        Some(periods_back)
    }

    /// The instant this grid next yields a period an evaluation running at `now_secs` has NOT
    /// graded yet, for periods `period` seconds wide.
    ///
    /// An alarm reaches one verdict per period it grades — `Period` is "the length, in seconds,
    /// used each time the metric specified in `MetricName` is evaluated"
    /// (`PutMetricAlarmInput$Period`) — so an evaluation run before this instant grades exactly
    /// the windows the last one did and has nothing further to read out of the series, while one
    /// run at or after it reads a window no evaluation of this alarm has seen.
    ///
    /// The range this grid grades ends on its own boundaries and advances one of them at a time
    /// ([`Self::range_end`]): a period at a time for an ALIGNED grid, whose boundaries are the
    /// clock boundaries the alarm's period repeats at, and a storage granule at a time for a
    /// ROLLING one ([`rolling_range_end`]), whose "fastest detection" is exactly that its end does
    /// not wait for a calendar boundary of the alarm's own period.
    #[must_use]
    pub fn next_graded_period_secs(self, now_secs: f64, period: f64) -> f64 {
        let step = if self.aligned {
            period
        } else {
            period.clamp(1.0, REGULAR_RESOLUTION_SECS)
        };
        self.range_end(now_secs, period) + step
    }

    /// How long the end of the range an evaluation running at `now_secs` grades LAGS that    /// instant, for periods `period` seconds wide — the span the evaluation range has to reach
    /// back over on top of the look-back ([`super::evaluation_range_periods`]).
    ///
    /// For an ALIGNED grid, however long the period the clock is in has been open, since nothing
    /// of that period is graded yet: nothing at the boundary, and almost a whole period just
    /// before the next one. A ROLLING range lags it by however long the storage GRANULE the clock
    /// is in has been open — under a minute, and nothing at all at that granule's own boundary —
    /// since its boundaries are counted back from the start of that granule
    /// ([`rolling_range_end`]) rather than from a boundary of the alarm's own period.
    #[must_use]
    pub fn lag_secs(self, now_secs: f64, period: f64) -> f64 {
        (now_secs - self.range_end(now_secs, period)).max(0.0)
    }
}

/// The instant the ROLLING range an evaluation running at `now_secs` reads ENDS at, for periods
/// `period` seconds wide — the end every boundary of that grid is counted back from
/// ([`EvaluationGrid::boundary_shift_secs`]).
///
/// A rolling range "advances each time the alarm is evaluated, forming a rolling time window"
/// (`SlidingWindow`), so where it ends is decided by the clock: it advances WITH the evaluation
/// instant, which is why such a window is the one to choose "when you need the fastest detection
/// and the calendar boundaries of the data don't matter" — the range reaches the newest
/// measurement there is rather than waiting for a calendar boundary to pass.
///
/// It ends on the granularity the series it grades is read at — the minute a regular-resolution
/// datapoint is aggregated into ([`REGULAR_RESOLUTION_SECS`]), or the alarm's own period where
/// that is finer, which is the granularity a high-resolution series is folded at. A range ending
/// between two of those instants would open its span at a boundary no series this store holds has
/// a value at.
///
/// So the end is the newest of those boundaries the clock has PASSED — the START of the granule
/// the clock is in. The granule the clock is in is still being published into: "CloudWatch
/// aggregates all data points with time stamps that fall within each one-hour period", and that
/// aggregation is not in until the granule's own boundary has passed, so a range reaching into it
/// would grade a window that has not closed — neither its absence of data nor the data it holds
/// now is what it will hold. Every period an evaluation grades therefore ends at or before the
/// instant the evaluation ran.
///
/// The end still MOVES with the clock, a granule at a time, and the boundaries counted back from
/// it move with it — which is what makes a rolling range reach back across the boundary the
/// alarm's period repeats at, and what tells it apart from an aligned one: the newest period a
/// sliding window grades ends wherever the clock last carried it rather than at the newest
/// calendar boundary of the alarm's own period, which is the "fastest detection" such a window
/// exists for. Where the period is no wider than that granularity — a one-minute or
/// high-resolution alarm — this end is a multiple of the period itself, so such an alarm's grid is
/// exactly the one its metric is aggregated into.
fn rolling_range_end(now_secs: f64, period: f64) -> f64 {
    let granularity = period.clamp(1.0, REGULAR_RESOLUTION_SECS);
    (now_secs / granularity).floor() * granularity
}

/// The zone an ALIGNED window lays its boundaries on the clock of.
///
/// "You can specify an IANA time zone name (for example, `America/New_York`), a fixed UTC offset
/// (for example, `+05:30`), or an offset-prefixed identifier (for example, `UTC+05:30`). The
/// offset must be aligned to a multiple of 5 minutes. If you don't specify a time zone,
/// CloudWatch uses `UTC`." (`WallClockWindow$Timezone`) — the forms a window may name its zone
/// in, read here once: the write that configures an alarm refuses a value in none of them
/// ([`crate::ops::put_metric_alarm`]) and the evaluation lays the alarm's boundaries on the one
/// it named, so the two cannot disagree about what counts as a zone.
#[derive(Debug, Clone, Copy)]
pub enum AlignmentZone {
    /// The clock a window naming no zone is aligned on, which is this store's own.
    Utc,
    /// A zone named in the IANA database, whose offset that database decides — a zone observing
    /// daylight saving does not keep one offset all year.
    Named(Tz),
    /// A zone stated as a fixed offset ahead of UTC, in seconds.
    Offset(f64),
}

impl AlignmentZone {
    /// The zone `timezone` names, or `None` for a value in none of the documented forms — which
    /// is no zone at all, so no clock boundary can be resolved for it.
    #[must_use]
    pub fn of(timezone: Option<&str>) -> Option<Self> {
        let Some(named) = timezone.map(str::trim).filter(|named| !named.is_empty()) else {
            return Some(Self::Utc);
        };
        if let Ok(zone) = named.parse::<Tz>() {
            return Some(Self::Named(zone));
        }
        fixed_offset_secs(named).map(Self::Offset)
    }

    /// How far ahead of UTC this zone runs at `now_secs`.
    ///
    /// A named zone's offset is the one the IANA database gives for THAT instant rather than a
    /// fixed figure, so a zone that observes daylight saving aligns its boundaries to the local
    /// clock the evaluation is running under.
    fn shift_secs(self, now_secs: f64) -> f64 {
        match self {
            Self::Utc => UTC_SHIFT_SECS,
            Self::Offset(secs) => secs,
            Self::Named(zone) => named_zone_shift_secs(zone, now_secs),
        }
    }
}

/// How far ahead of UTC the zone an aligned window names runs, at `now_secs`.
///
/// A value in none of the documented forms is refused by the write that configures the alarm, so
/// an alarm this store holds names a zone its boundaries can be laid on; one stored with any
/// other value is aligned on this store's own clock rather than on boundaries nothing resolved.
fn zone_shift_secs(timezone: Option<&str>, now_secs: f64) -> f64 {
    AlignmentZone::of(timezone)
        .unwrap_or(AlignmentZone::Utc)
        .shift_secs(now_secs)
}

/// How far ahead of UTC an IANA zone runs at `now_secs`, which is what the database says for
/// that instant rather than a fixed figure: a zone observing daylight saving runs an hour
/// further ahead over the part of the year it is in.
fn named_zone_shift_secs(zone: Tz, now_secs: f64) -> f64 {
    if !now_secs.is_finite() {
        return UTC_SHIFT_SECS;
    }
    #[allow(clippy::cast_possible_truncation)]
    let Some(at) = DateTime::from_timestamp(now_secs.floor() as i64, 0) else {
        return UTC_SHIFT_SECS;
    };
    f64::from(at.with_timezone(&zone).offset().fix().local_minus_utc())
}

/// How far ahead of UTC a zone stated as an OFFSET runs: `+05:30`, or the same offset prefixed
/// with `UTC`.
///
/// `None` for a value that states no offset at all, and for one "The offset must be aligned to a
/// multiple of 5 minutes" (`WallClockWindow$Timezone`) rules out: an offset no clock boundary of
/// the alarm's period repeats at is not a zone an aligned range can begin in.
fn fixed_offset_secs(named: &str) -> Option<f64> {
    let offset = named.strip_prefix(OFFSET_PREFIX).unwrap_or(named);
    let secs = offset.parse::<FixedOffset>().ok()?.local_minus_utc();
    (secs % OFFSET_STEP_SECS == 0).then(|| f64::from(secs))
}

#[cfg(test)]
mod tests {
    //! The grid's own rule, read off instants chosen here rather than off the wall clock: which
    //! period a range ends with, for either window an alarm may select its range with. The
    //! end-to-end half — what an alarm then reports — is
    //! `tests/all/rolling_evaluation_grades_closed_periods.rs` and its neighbours.

    use super::*;
    use crate::ops::types::{SlidingWindow, WallClockWindow};
    use ::chrono::{Datelike, NaiveDateTime, Timelike, Weekday};

    /// The instant every row below is measured from: a whole number of weeks past the epoch, so it
    /// is a boundary of every period width an alarm may carry and the offsets in the table read as
    /// the phase into the period they are.
    const BASE_SECS: f64 = 1_800_000_000.0;

    /// One row: the alarm's period, how far into the grid the evaluation runs, and how far past
    /// [`BASE_SECS`] the range it reads therefore ENDS — worked out from the storage granule that
    /// end moves in (the minute, or the period itself where that is finer) rather than from the
    /// arithmetic under test.
    struct Row {
        case: &'static str,
        period: f64,
        phase_secs: f64,
        ends_at_offset: f64,
    }

    /// The table: one row per shape the rule generalises over — the width of the period against the
    /// granule its series is read at, and where in that granule the evaluation runs.
    const ROWS: &[Row] = &[
        Row {
            case: "a ten-second period evaluated on its own boundary",
            period: 10.0,
            phase_secs: 0.0,
            ends_at_offset: 0.0,
        },
        Row {
            case: "a ten-second period evaluated a second into a granule",
            period: 10.0,
            phase_secs: 1.0,
            ends_at_offset: 0.0,
        },
        Row {
            case: "a ten-second period evaluated just short of the next granule",
            period: 10.0,
            phase_secs: 9.9,
            ends_at_offset: 0.0,
        },
        Row {
            case: "a ten-second period evaluated one granule on",
            period: 10.0,
            phase_secs: 10.0,
            ends_at_offset: 10.0,
        },
        Row {
            case: "a twenty-second period two granules and a half on",
            period: 20.0,
            phase_secs: 50.0,
            ends_at_offset: 40.0,
        },
        Row {
            case: "a thirty-second period just short of its second granule",
            period: 30.0,
            phase_secs: 59.0,
            ends_at_offset: 30.0,
        },
        Row {
            case: "a one-minute period evaluated on the minute",
            period: 60.0,
            phase_secs: 0.0,
            ends_at_offset: 0.0,
        },
        Row {
            case: "a one-minute period evaluated just short of the next minute",
            period: 60.0,
            phase_secs: 59.9,
            ends_at_offset: 0.0,
        },
        Row {
            case: "a five-minute period a minute and a second into its range",
            period: 300.0,
            phase_secs: 61.0,
            ends_at_offset: 60.0,
        },
        Row {
            case: "a five-minute period just short of its own boundary",
            period: 300.0,
            phase_secs: 299.0,
            ends_at_offset: 240.0,
        },
        Row {
            case: "an hour-long period two minutes and five seconds in",
            period: 3_600.0,
            phase_secs: 125.0,
            ends_at_offset: 120.0,
        },
        Row {
            case: "an hour-long period just short of the next hour",
            period: 3_600.0,
            phase_secs: 3_599.0,
            ends_at_offset: 3_540.0,
        },
    ];

    /// RULE: a rolling range ends at the newest boundary of the granule its series is read at that
    /// the evaluation instant has PASSED, so the newest period it grades has CLOSED — its end is at
    /// or before that instant — while the period the clock is in is graded by nothing.
    #[test]
    fn a_rolling_range_ends_with_the_newest_period_that_has_closed() {
        let grid = EvaluationGrid::rolling();
        for row in ROWS {
            let case = row.case;
            let now = BASE_SECS + row.phase_secs;
            let expected_end = BASE_SECS + row.ends_at_offset;
            let end = grid.range_end(now, row.period);
            assert!(
                (end - expected_end).abs() < f64::EPSILON,
                "case {case:?}: expected the range to end at {expected_end}, got {end}"
            );
            assert!(
                end <= now,
                "case {case:?}: every period a range grades has closed, so its end must be at or \
                 before the evaluation instant {now}, got {end}"
            );
            let newest_start = grid.window_start(now, 0, row.period);
            assert!(
                (newest_start - (end - row.period)).abs() < f64::EPSILON,
                "case {case:?}: the newest graded period opens one period of {} seconds before the \
                 range's end ({end}), got {newest_start}",
                row.period
            );
            assert_eq!(
                grid.periods_back(now, end, row.period),
                None,
                "case {case:?}: the period opening at the range's end ({end}) is the one the clock \
                 is in, which this evaluation does not grade"
            );
            assert_eq!(
                grid.periods_back(now, newest_start, row.period),
                Some(0),
                "case {case:?}: the period opening at {newest_start} is the newest this evaluation \
                 grades"
            );
            assert_eq!(
                grid.periods_back(now, newest_start - row.period, row.period),
                Some(1),
                "case {case:?}: the period before it is one period back"
            );
            let lag = grid.lag_secs(now, row.period);
            assert!(
                (lag - (now - end)).abs() < f64::EPSILON && lag < row.period.clamp(1.0, 60.0),
                "case {case:?}: a rolling range lags the evaluation instant by however long the \
                 granule it is in has been open ({}), got {lag}",
                now - end
            );
        }
    }

    /// How far apart two instants this grid computes may read and still be the same instant.
    const TOLERANCE_SECS: f64 = 1e-6;

    /// The period widths an alarm may be graded over: "Valid values are 10, 20, 30, and any
    /// multiple of 60."
    /// (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="Period")`) — the three
    /// sub-minute cadences, the minute itself, multiples of it, and the widest span an alarm may
    /// be graded over, up to the week an aligned window lays on the calendar ([`WEEK_SECS`]).
    const EVERY_PERIOD_SECS: &[f64] = &[
        10.0, 20.0, 30.0, 60.0, 120.0, 300.0, 600.0, 3_600.0, 86_400.0, WEEK_SECS,
    ];

    /// How far into a period an evaluation runs, as a fraction of that period: on its boundary,
    /// a hair past it, inside it and a hair short of the next one.
    const PHASE_FRACTIONS: &[f64] = &[0.0, 0.000_01, 0.1, 0.5, 0.9, 0.999_99];

    /// How far into a period an evaluation runs, in seconds: inside the storage granule a rolling
    /// range's end moves in, and past it.
    const PHASE_SECS: &[f64] = &[0.25, 1.0, 9.0, 59.0, 61.0];

    /// The instants an evaluation of an alarm carrying `period` is run at here.
    fn phases(period: f64) -> Vec<f64> {
        PHASE_FRACTIONS
            .iter()
            .map(|fraction| BASE_SECS + fraction * period)
            .chain(PHASE_SECS.iter().map(|secs| BASE_SECS + secs))
            .collect()
    }

    /// The clock an ALIGNED window's boundaries are read on in one case below, named here so the
    /// boundary a range ends on is checked against the CALENDAR rather than against the shift
    /// arithmetic under test.
    #[derive(Debug, Clone, Copy)]
    enum Clock {
        /// The zone a window naming none is read in: "If you don't specify a time zone, CloudWatch
        /// uses `UTC`." (`WallClockWindow$Timezone`).
        Utc,
        /// A zone of the IANA database, read through that database.
        Named(Tz),
        /// A zone the case's identifier spells an offset out in, in seconds east of UTC — read off
        /// that identifier here rather than parsed.
        Offset(i32),
    }

    impl Clock {
        /// What this clock reads at `secs`, as a local date and time the calendar can be asked
        /// about.
        fn reading(self, secs: f64) -> NaiveDateTime {
            #[allow(clippy::cast_possible_truncation)]
            let at = DateTime::from_timestamp(secs as i64, 0).expect("an instant the calendar holds");
            match self {
                Self::Utc => at.naive_utc(),
                Self::Named(zone) => at.with_timezone(&zone).naive_local(),
                Self::Offset(east) => at
                    .with_timezone(&FixedOffset::east_opt(east).expect("a zone offset"))
                    .naive_local(),
            }
        }
    }

    /// Whether `local` falls on a boundary a `period`-wide window repeats at on the clock that read
    /// it, asked of the CALENDAR: an aligned range begins at "fixed clock boundaries that match the
    /// alarm's period, such as the top of the hour, midnight, or the start of the calendar week"
    /// (`WallClockWindow`), so a period that divides a day repeats at its own multiples of the
    /// local day and a week-wide one begins where a calendar week does — midnight on Sunday.
    fn on_a_clock_boundary(local: NaiveDateTime, period: f64) -> bool {
        if period == WEEK_SECS {
            return local.weekday() == Weekday::Sun && local.num_seconds_from_midnight() == 0;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let period = period as u32;
        local.num_seconds_from_midnight().is_multiple_of(period)
    }

    /// The windows an alarm may select its evaluated range with, and the clock each ALIGNED one
    /// lays its boundaries on (`None` for a window that lays them on no calendar at all): "Set
    /// exactly one of its members, `SlidingWindow` or `WallClockWindow`. If you don't set
    /// `EvaluationWindow`, the alarm uses a `SlidingWindow` by default." (`EvaluationWindow`), each
    /// aligned one naming its zone in one of the three forms `WallClockWindow$Timezone` documents —
    /// an IANA name (including one observing daylight saving and one half an hour off the hour), a
    /// fixed offset, and an offset-prefixed identifier.
    fn windows() -> Vec<(&'static str, Option<EvaluationWindow>, Option<Clock>)> {
        let zone = |timezone: Option<&str>| {
            Some(EvaluationWindow::WallClockWindow(WallClockWindow {
                timezone: timezone.map(str::to_string),
            }))
        };
        vec![
            ("no evaluation window named", None, None),
            (
                "a sliding window named",
                Some(EvaluationWindow::SlidingWindow(SlidingWindow {})),
                None,
            ),
            (
                "an aligned window naming no zone",
                zone(None),
                Some(Clock::Utc),
            ),
            (
                "an aligned window in a zone that observes daylight saving",
                zone(Some("America/New_York")),
                Some(Clock::Named(Tz::America__New_York)),
            ),
            (
                "an aligned window in a zone half an hour off the hour",
                zone(Some("Asia/Kolkata")),
                Some(Clock::Named(Tz::Asia__Kolkata)),
            ),
            (
                "an aligned window stated as a fixed offset",
                zone(Some("+05:30")),
                Some(Clock::Offset(5 * 3_600 + 30 * 60)),
            ),
            (
                "an aligned window stated as an offset-prefixed identifier",
                zone(Some("UTC-08:00")),
                Some(Clock::Offset(-8 * 3_600)),
            ),
        ]
    }

    /// RULE: NEITHER window grades a period the clock is still in, whatever width that period has
    /// and wherever in it the evaluation runs. The range an evaluation reads ends at the NEWEST
    /// boundary at or before the evaluation instant — the newest multiple of the storage granule
    /// the series is read at for a rolling range, and the newest boundary its own period repeats at
    /// on the window's clock for an aligned one — and the newest period graded, with the whole
    /// look-back, is counted back from THAT end, never from the evaluation instant itself.
    ///
    /// The end is pinned to the clock here rather than to the grid: each case says where the
    /// boundary lies independently of the arithmetic under test, so a range carried to the
    /// evaluation instant fails its case.
    #[test]
    fn no_evaluation_window_grades_a_period_that_has_not_closed() {
        for (window_case, window, clock) in windows() {
            let alarm = MetricAlarm {
                evaluation_window: window,
                ..MetricAlarm::default()
            };
            for &period in EVERY_PERIOD_SECS {
                for now in phases(period) {
                    let case =
                        format!("{window_case}, a {period}-second period evaluated at {now}");
                    let grid = EvaluationGrid::of(&alarm, now);
                    let end = grid.range_end(now, period);
                    assert!(
                        end <= now,
                        "case {case:?}: the newest period graded has to end at or before the \
                         evaluation instant, got a range ending {end}"
                    );
                    if let Some(clock) = clock {
                        // An ALIGNED range ends on the newest boundary its period repeats at on
                        // the window's own clock that the evaluation instant has passed: a
                        // boundary of the calendar, and the newest one, since the next falls after
                        // that instant.
                        let local = clock.reading(end);
                        assert!(
                            on_a_clock_boundary(local, period),
                            "case {case:?}: an aligned range ends on a boundary a {period}-second \
                             period repeats at on its own clock, got {end}, which reads {local} \
                             there"
                        );
                        assert!(
                            now < end + period,
                            "case {case:?}: and on the NEWEST such boundary the evaluation instant \
                             has passed, so the next one ({}) must follow that instant, got a \
                             range ending {end}",
                            end + period
                        );
                    } else {
                        // A ROLLING range ends at the newest boundary of the granule its series is
                        // read at — the minute, or the alarm's own period where that is finer —
                        // that the evaluation instant has passed, worked out from the clock rather
                        // than from the grid.
                        let granule = period.clamp(1.0, REGULAR_RESOLUTION_SECS);
                        let expected = (now / granule).floor() * granule;
                        assert!(
                            (end - expected).abs() < TOLERANCE_SECS,
                            "case {case:?}: a rolling range ends at the newest {granule}-second \
                             granule boundary the evaluation instant has passed ({expected}), got \
                             {end}"
                        );
                        assert!(
                            now < end + granule,
                            "case {case:?}: and at the NEWEST of them, so the next granule \
                             boundary ({}) must follow the evaluation instant, got a range ending \
                             {end}",
                            end + granule
                        );
                    }
                    // The newest period graded, and the whole look-back, are counted back from
                    // that end.
                    let newest_start = grid.window_start(now, 0, period);
                    assert!(
                        (newest_start + period - end).abs() < TOLERANCE_SECS,
                        "case {case:?}: the newest period graded is one whole period wide, ending \
                         at {end}, so it opens at {}, got {newest_start}",
                        end - period
                    );
                    for evaluation_periods in 1..=4_usize {
                        let start = grid.look_back_start(now, evaluation_periods, period);
                        #[allow(clippy::cast_precision_loss)]
                        let periods = evaluation_periods as f64;
                        let expected = end - periods * period;
                        assert!(
                            (start - expected).abs() < TOLERANCE_SECS,
                            "case {case:?}: a look-back of {evaluation_periods} periods is counted \
                             back from the end of the newest period graded ({end}), so it opens at \
                             {expected}, got {start}"
                        );
                    }
                }
            }
        }
    }

    /// RULE: the instant a grid next yields a period it has not graded yet is the FIRST instant
    /// past the evaluation instant whose range ends later — so an evaluation run before it grades
    /// exactly the periods this one did, and one run at it reads a period no earlier evaluation of
    /// the alarm has seen. Asserted for both windows, every period width an alarm may carry and
    /// every phase into that width.
    #[test]
    fn the_next_graded_period_is_the_first_instant_whose_range_ends_later() {
        for (window_case, window, _) in windows() {
            let alarm = MetricAlarm {
                evaluation_window: window,
                ..MetricAlarm::default()
            };
            for &period in EVERY_PERIOD_SECS {
                for now in phases(period) {
                    let case =
                        format!("{window_case}, a {period}-second period evaluated at {now}");
                    let grid = EvaluationGrid::of(&alarm, now);
                    let end = grid.range_end(now, period);
                    let next = grid.next_graded_period_secs(now, period);
                    assert!(
                        next > now,
                        "case {case:?}: a period the evaluation at {now} has not graded yet opens \
                         after it, got {next}"
                    );
                    assert!(
                        grid.range_end(next, period) > end,
                        "case {case:?}: the range of an evaluation at {next} must end later than \
                         the {end} this one's did, got {}",
                        grid.range_end(next, period)
                    );
                    // And it is the FIRST such instant: a hair before it, the range still ends
                    // exactly where this evaluation's did.
                    let hair = (period / 1_000.0).clamp(TOLERANCE_SECS, 1.0);
                    let before = next - hair;
                    if before > now {
                        assert!(
                            (grid.range_end(before, period) - end).abs() < TOLERANCE_SECS,
                            "case {case:?}: an evaluation at {before}, a hair before {next}, still \
                             grades the periods this one did, so its range must end at {end}, got \
                             {}",
                            grid.range_end(before, period)
                        );
                    }
                }
            }
        }
    }
}
