// SPDX-License-Identifier: CC0-1.0

//! What a report of incurred cost and usage is made OF: the periods a granularity cuts a
//! window into, the unit a metric's amount is given in, and the cost and usage this
//! emulator has recorded.
//!
//! Shared rather than written into one handler because every report over incurred cost and
//! usage answers the same three questions — the cost and usage reports, the resource-level
//! report beside them, and the comparisons — so two of them asked over the same window must
//! not cut it into different periods or report one metric in two units. The WINDOW itself
//! (what a `DateInterval`'s two members name and how far forward a report may reach) is
//! [`super::date_interval`]'s, read before anything here.

use super::Timestamp;
use crate::ops::types::{DateInterval, MetricValue, METRIC_VALUES};

/// The cost and usage this emulator has recorded: NONE.
///
/// A report's figures are the cost and usage accrued over its period. Nothing in this
/// emulator meters usage or prices it — no component writes a charge into any store, and no
/// recorded state prices one — so the amount accrued over every period is zero. Zero is
/// REPORTED as the amount it is rather than withheld or invented: a filter that matches no
/// cost and a window in which nothing was charged are the same answer, which is what the
/// real service answers for a query that selects no cost.
pub const INCURRED_AMOUNT: &str = "0";

/// The unit an amount of MONEY is reported in.
///
/// This service reports its amounts in US dollars — "How much you are forecasted to spend
/// over the forecast period, in USD" (`smithy_query(query="doc",
/// shape="GetCostForecastResponse", member="Total")`, the one place the model names the
/// currency its amounts carry).
pub const BILLING_CURRENCY: &str = "USD";

/// The unit an aggregate of USAGE is reported in.
///
/// A usage metric sums usage records across usage types, and those are measured in
/// different units: "if you return the UsageQuantity metric, the service aggregates all
/// usage numbers without taking into account the units ... because Amazon EC2 compute hours
/// and data transfer are measured in different units" (`smithy_query(query="doc",
/// shape="GetCostAndUsageRequest", member="Metrics")`). So the aggregate has no one unit to
/// be given in.
pub const MIXED_USAGE_UNIT: &str = "N/A";

/// Whether the figures a report answers are ESTIMATED rather than final.
///
/// `ResultByTime$Estimated` "determines whether the result is estimated" — a figure stops
/// being an estimate once the bill for the period it covers has been issued. Nothing in
/// this emulator issues a bill, so no figure it reports is ever drawn from a closed
/// billing period and every period is reported as estimated.
pub const ESTIMATED_FIGURES: bool = true;

/// The metric names whose amount is an aggregate of usage rather than of money, in the
/// catalog's own spelling (`crate::ops::types::METRIC_VALUES`: the two members naming a
/// usage quantity or a usage amount rather than a cost).
const USAGE_METRICS: &[&str] = &["USAGE_QUANTITY", "NORMALIZED_USAGE_AMOUNT"];

/// The periods ONE page of a report carries.
///
/// The report's cursor member documents that a token is provided "when the response from a
/// previous call has more results than the maximum page size"
/// (`smithy_query(query="doc", shape="GetCostAndUsageRequest", member="NextPageToken")`)
/// without publishing that size, so the ceiling is CHOSEN: wide enough that every window a
/// granularity cuts into fewer periods than this — a year of days, a month of hours, a
/// decade of months — is answered in one page, and narrow enough that one response stays
/// bounded however long a window a caller asks for.
pub const MAX_REPORTED_PERIODS_PER_PAGE: usize = 1_000;

/// The FIGURES one page of a report carries, across every period it holds.
///
/// A report states one figure per period per metric, and the metric list a request selects
/// carries no modelled bound of its own (`smithy_query(query="shape", shape="MetricNames")`),
/// so the periods alone do not bound what one response holds: a request naming many metrics
/// would otherwise be answered with their product. This ceiling is CHOSEN for the same reason
/// the period ceiling is, and it cuts the PAGE rather than the request
/// ([`reported_periods_per_page`]): a report asked for more figures than one page holds is
/// answered over fewer periods and resumed, never refused for asking.
pub const MAX_REPORTED_FIGURES_PER_PAGE: usize = 10_000;

/// How many periods one page of a report carries when each period states `metrics` figures:
/// as many as a page of periods holds, and no more than leaves the page inside
/// [`MAX_REPORTED_FIGURES_PER_PAGE`].
///
/// Never zero: a page reports at least one period, so a request selecting more metrics than a
/// page holds figures is answered one period at a time rather than not at all.
pub fn reported_periods_per_page(metrics: usize) -> usize {
    let by_figures = MAX_REPORTED_FIGURES_PER_PAGE / metrics.max(1);
    MAX_REPORTED_PERIODS_PER_PAGE.min(by_figures.max(1))
}

/// The `Granularity` value that cuts a window into calendar months.
const MONTHLY: &str = "MONTHLY";

/// The `Granularity` value that cuts a window into days.
const DAILY: &str = "DAILY";

/// The `Granularity` value that cuts a window into hours.
const HOURLY: &str = "HOURLY";

/// The seconds in a day, the span `DAILY` steps by in UTC.
const SECONDS_PER_DAY: i64 = 24 * 60 * 60;

/// The seconds in an hour, the span `HOURLY` steps by.
const SECONDS_PER_HOUR: i64 = 60 * 60;

/// One page of the periods a report answers over.
#[derive(Debug)]
pub struct ReportPeriods {
    /// The periods on this page, in ascending order, each half-open as the window itself
    /// is: `Start` inclusive, `End` exclusive.
    pub periods: Vec<DateInterval>,
    /// The start the next page resumes at, present only when a period of the window is
    /// left over — so the last page of a report carries none.
    pub next_start: Option<String>,
}

/// The periods `granularity` cuts the half-open window `from`..`to` into, from the period
/// `resume_at` names, at most `at_most` of them.
///
/// A granularity names the width of one period: a calendar month, a day or an hour. The
/// last period of a window is CLOSED AT THE WINDOW rather than at its own width, so a
/// window that is not a whole number of periods reports the part of one it covers and
/// reaches no further than the caller asked — and a window narrower than one period is one
/// period covering exactly the window.
///
/// The walk starts at the period `resume_at` names rather than at the window's own start,
/// so what one page costs is `at_most` steps rather than the width of the window divided by
/// the width of a period: a caller asking for a decade of hours pays for the page it is
/// answered, not for the decade. A cursor naming an instant before the window simply starts
/// at the window.
///
/// `granularity` is read as the modelled value set declares it, and a request reaching a
/// handler has been checked against that set, so a value outside it names no width and
/// yields no period at all.
pub fn report_periods(
    from: Timestamp,
    to: Timestamp,
    granularity: &str,
    resume_at: Option<Timestamp>,
    at_most: usize,
) -> ReportPeriods {
    let mut cursor = match resume_at {
        Some(at) if at > from => at,
        _ => from,
    };
    let mut periods = Vec::new();
    while cursor < to && periods.len() < at_most {
        let Some(next) = period_after(cursor, granularity) else {
            break;
        };
        // A period whose own end does not advance is no period: nothing is reported for it
        // and the walk stops, so a granularity this reading cannot step by can never loop.
        if next <= cursor {
            break;
        }
        let closes_at = next.min(to);
        periods.push(DateInterval {
            start: reported_instant(cursor, granularity),
            end: reported_instant(closes_at, granularity),
        });
        cursor = next;
    }
    let next_start = (cursor < to && !periods.is_empty())
        .then(|| reported_instant(cursor, granularity));

    ReportPeriods {
        periods,
        next_start,
    }
}

/// The instant the period that STARTS at `at` gives way to the next one.
///
/// A month is shifted through the one month-shift this service shares, so the width of a
/// month is the calendar's rather than a count of days; a day and an hour are fixed spans
/// of seconds in UTC. `None` when the next period would fall outside the calendar an
/// instant can be rendered in, and for a granularity outside the modelled set.
fn period_after(at: Timestamp, granularity: &str) -> Option<Timestamp> {
    match granularity {
        MONTHLY => super::month_start_shifted(at, 1)
            .as_deref()
            .and_then(Timestamp::parse),
        DAILY => at.plus_seconds(SECONDS_PER_DAY),
        HOURLY => at.plus_seconds(SECONDS_PER_HOUR),
        _ => None,
    }
}

/// `at` as a report STATES a period's end of the window, in the form the granularity is
/// asked at.
///
/// `YearMonthDay` admits a bare date as well as a date-time
/// (`smithy_query(query="shape", shape="YearMonthDay")`), and which of the two a period is
/// stated in follows the width of that period: a period a day or a month wide begins and
/// ends on a date, so it is stated as one, while an HOURLY period names a time of day that
/// a bare date cannot carry.
///
/// An instant outside the calendar the formatter can render states nothing, which no request
/// reaches: both ends of the window are READ from a `YearMonthDay` the formatter's own reader
/// accepted, and the window's end is held to the month after the current one
/// ([`super::report_period_window`]), so every period of every window a report is answered for
/// is inside that calendar. It is written as a fallback rather than an `expect` because a
/// handler must never panic.
fn reported_instant(at: Timestamp, granularity: &str) -> String {
    let stated = at.to_zoned_date_time().unwrap_or_default();
    if granularity == HOURLY {
        return stated;
    }
    stated
        .split('T')
        .next()
        .unwrap_or(stated.as_str())
        .to_string()
}

/// The name a report states the figure for `metric` under: the name this service PUBLISHES
/// for that metric when the catalog holds it, and the name the request gave otherwise.
///
/// The member is modelled as free text rather than as the enumerated type the forecast's own
/// `Metric` member targets, and the service publishes the same metrics under a second
/// spelling there: "Valid values are AmortizedCost, BlendedCost, NetAmortizedCost,
/// NetUnblendedCost, NormalizedUsageAmount, UnblendedCost, and UsageQuantity"
/// (`smithy_query(query="doc", shape="GetCostAndUsageRequest", member="Metrics")`), where the
/// enumerated type spells the same metrics in upper case with underscores
/// (`crate::ops::types::METRIC_VALUES`). A request naming a metric in either spelling names
/// the same metric, so the figure is stated under the published one — read off the catalog
/// rather than listed again here — and a name the catalog does not hold is stated as the
/// request wrote it.
pub fn reported_metric_name(metric: &str) -> String {
    match catalogued(metric) {
        Some(catalogued) => published_name(catalogued),
        None => metric.to_string(),
    }
}

/// The figure a report answers for `metric` over one period: the amount accrued, and the
/// unit that amount is given in.
pub fn reported_metric(metric: &str) -> MetricValue {
    MetricValue {
        amount: Some(INCURRED_AMOUNT.to_string()),
        unit: Some(metric_unit(metric).to_string()),
    }
}

/// The unit `metric`'s amount is given in: [`MIXED_USAGE_UNIT`] for a metric that aggregates
/// usage, and [`BILLING_CURRENCY`] for an amount of money — which every other metric of the
/// catalog is, and which a metric the catalog does not hold is reported as.
fn metric_unit(metric: &str) -> &'static str {
    match catalogued(metric) {
        Some(catalogued) if USAGE_METRICS.contains(&catalogued) => MIXED_USAGE_UNIT,
        _ => BILLING_CURRENCY,
    }
}

/// The catalog entry `metric` names, in the catalog's own spelling, or `None` when the
/// catalog holds no such metric.
///
/// The two spellings differ only in the case of their letters and the `_` between their
/// words, so they are compared with both dropped: one metric is one metric however the
/// request wrote it.
fn catalogued(metric: &str) -> Option<&'static str> {
    let named = compared(metric);
    METRIC_VALUES
        .iter()
        .copied()
        .find(|candidate| compared(candidate) == named)
}

/// A metric name as two spellings of it are COMPARED: its letters in one case, with the
/// separators between its words dropped.
fn compared(metric: &str) -> String {
    metric
        .chars()
        .filter(|character| *character != '_')
        .flat_map(char::to_lowercase)
        .collect()
}

/// A catalog entry as this service PUBLISHES it: each word capitalised and the `_` between
/// them dropped (`UNBLENDED_COST` -> `UnblendedCost`), which is the spelling the member's own
/// documentation lists.
fn published_name(catalogued: &str) -> String {
    catalogued
        .split('_')
        .map(|word| {
            let mut characters = word.chars();
            match characters.next() {
                None => String::new(),
                Some(first) => {
                    first.to_uppercase().collect::<String>()
                        + &characters.flat_map(char::to_lowercase).collect::<String>()
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window `start`..`end` as two instants, both given as the bare dates a report's
    /// period members carry.
    fn window(start: &str, end: &str) -> (Timestamp, Timestamp) {
        (
            super::super::parse_year_month_day(start).expect("a readable start"),
            super::super::parse_year_month_day(end).expect("a readable end"),
        )
    }

    /// The periods of a whole window, as `(start, end)` pairs.
    fn periods(start: &str, end: &str, granularity: &str) -> Vec<(String, String)> {
        let (from, to) = window(start, end);
        let cut = report_periods(from, to, granularity, None, MAX_REPORTED_PERIODS_PER_PAGE);
        assert!(
            cut.next_start.is_none(),
            "case {start}..{end} at {granularity}: the whole window fits one page, got \
             {cut:?}"
        );
        cut.periods
            .into_iter()
            .map(|period| (period.start, period.end))
            .collect()
    }

    /// One row of the table below: the case, the window's two ends, the granularity, and the
    /// periods that window must be cut into as `(start, end)`.
    type PeriodCase = (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        Vec<(&'static str, &'static str)>,
    );

    /// RULE: a granularity cuts a window into periods of its own width, the last of them
    /// closed at the window rather than at that width.
    ///
    /// The table spans what the rule generalises over: the three widths the modelled set
    /// declares, a window of exactly one period, of several, of a part of one, and one whose
    /// last period is partial.
    #[test]
    fn a_window_is_cut_into_the_periods_its_granularity_names() {
        let cases: [PeriodCase; 7] = [
            (
                "one whole month",
                "2026-01-01",
                "2026-02-01",
                MONTHLY,
                vec![("2026-01-01", "2026-02-01")],
            ),
            (
                "three months, one of them short",
                "2026-01-01",
                "2026-04-01",
                MONTHLY,
                vec![
                    ("2026-01-01", "2026-02-01"),
                    ("2026-02-01", "2026-03-01"),
                    ("2026-03-01", "2026-04-01"),
                ],
            ),
            (
                "a month window asked at a day's width",
                "2026-01-01",
                "2026-01-04",
                DAILY,
                vec![
                    ("2026-01-01", "2026-01-02"),
                    ("2026-01-02", "2026-01-03"),
                    ("2026-01-03", "2026-01-04"),
                ],
            ),
            (
                "a leap day",
                "2024-02-28",
                "2024-03-01",
                DAILY,
                vec![("2024-02-28", "2024-02-29"), ("2024-02-29", "2024-03-01")],
            ),
            (
                "two hours",
                "2026-01-01T00:00:00Z",
                "2026-01-01T02:00:00Z",
                HOURLY,
                vec![
                    ("2026-01-01T00:00:00Z", "2026-01-01T01:00:00Z"),
                    ("2026-01-01T01:00:00Z", "2026-01-01T02:00:00Z"),
                ],
            ),
            (
                "a window narrower than one period",
                "2026-01-01",
                "2026-01-02",
                MONTHLY,
                vec![("2026-01-01", "2026-01-02")],
            ),
            (
                "a window whose last period is partial",
                "2026-01-15",
                "2026-03-01",
                MONTHLY,
                vec![("2026-01-15", "2026-02-01"), ("2026-02-01", "2026-03-01")],
            ),
        ];
        for (case, start, end, granularity, expected) in cases {
            let actual = periods(start, end, granularity);
            let expected: Vec<(String, String)> = expected
                .into_iter()
                .map(|(start, end)| (start.to_string(), end.to_string()))
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a page carries at most the periods one page holds and names where the next one
    /// resumes, and resuming there reports the rest of the window exactly once.
    #[test]
    fn a_window_longer_than_one_page_resumes_where_the_page_ended() {
        let (from, to) = window("2026-01-01", "2026-01-11");
        let first = report_periods(from, to, DAILY, None, 4);
        assert_eq!(
            first.periods.len(),
            4,
            "case \"the first page\": expected four periods, got {first:?}"
        );
        assert_eq!(
            first.next_start.as_deref(),
            Some("2026-01-05"),
            "case \"the first page\": expected the cursor at the fifth day, got {first:?}"
        );

        let resume_at = super::super::parse_year_month_day(
            first.next_start.as_deref().expect("a cursor"),
        );
        let rest = report_periods(from, to, DAILY, resume_at, MAX_REPORTED_PERIODS_PER_PAGE);
        assert_eq!(
            rest.periods.len(),
            6,
            "case \"the rest\": expected the remaining six periods, got {rest:?}"
        );
        assert_eq!(
            rest.periods.first().map(|period| period.start.as_str()),
            Some("2026-01-05"),
            "case \"the rest\": expected it to open where the first page ended, got {rest:?}"
        );
        assert!(
            rest.next_start.is_none(),
            "case \"the rest\": expected no further cursor, got {rest:?}"
        );
    }

    /// RULE: a window that is no window at all — one a cursor has already run past, or one
    /// the granularity names no width for — is reported over no period and resumes nowhere.
    #[test]
    fn a_window_with_nothing_left_reports_no_period() {
        let (from, to) = window("2026-01-01", "2026-02-01");
        let cases = [
            ("a cursor at the end of the window", MONTHLY, Some(to)),
            ("a cursor past the end of the window", MONTHLY, {
                to.plus_seconds(SECONDS_PER_DAY)
            }),
            ("a granularity outside the modelled set", "WEEKLY", None),
        ];
        for (case, granularity, resume_at) in cases {
            let cut = report_periods(from, to, granularity, resume_at, MAX_REPORTED_PERIODS_PER_PAGE);
            assert!(
                cut.periods.is_empty() && cut.next_start.is_none(),
                "case {case:?}: expected no period and no cursor, got {cut:?}"
            );
        }
    }

    /// RULE: a page carries as many periods as it holds figures, so a report selecting many
    /// metrics is answered over fewer periods rather than with their product — and always
    /// over at least one period.
    ///
    /// The rows span the metric count either side of the point the figures bound the page: one
    /// metric, the most that still leaves a full page of periods, one past it, and a count
    /// past the figures of a whole page.
    #[test]
    fn a_page_holds_as_many_periods_as_it_holds_figures() {
        let per_page = MAX_REPORTED_FIGURES_PER_PAGE / MAX_REPORTED_PERIODS_PER_PAGE;
        let cases = [
            ("one metric", 1, MAX_REPORTED_PERIODS_PER_PAGE),
            ("no metric at all", 0, MAX_REPORTED_PERIODS_PER_PAGE),
            (
                "the most that still fills a page of periods",
                per_page,
                MAX_REPORTED_PERIODS_PER_PAGE,
            ),
            (
                "one metric past it",
                per_page + 1,
                MAX_REPORTED_FIGURES_PER_PAGE / (per_page + 1),
            ),
            (
                "more metrics than a page holds figures",
                MAX_REPORTED_FIGURES_PER_PAGE * 2,
                1,
            ),
        ];
        for (case, metrics, expected) in cases {
            let periods = reported_periods_per_page(metrics);
            assert_eq!(
                periods, expected,
                "case {case:?}: expected {expected} periods per page, got {periods}"
            );
            assert!(
                periods >= 1
                    && (periods == 1
                        || periods.saturating_mul(metrics) <= MAX_REPORTED_FIGURES_PER_PAGE),
                "case {case:?}: expected a page of at least one period and, past one period, \
                 at most {MAX_REPORTED_FIGURES_PER_PAGE} figures, got {periods}"
            );
        }
    }

    /// RULE: a metric is reported under the name this service publishes for it, in the unit
    /// its own figure is given in — whichever of the two spellings the request named it in.
    ///
    /// The table spans the catalog: a cost metric in each spelling, every metric whose
    /// amount is usage rather than money, a metric of the catalog the issue did not cite,
    /// and a name the catalog does not hold at all.
    #[test]
    fn a_metric_is_reported_under_its_published_name_and_unit() {
        let cases = [
            ("the published spelling", "UnblendedCost", "UnblendedCost", BILLING_CURRENCY),
            ("the enumerated spelling", "UNBLENDED_COST", "UnblendedCost", BILLING_CURRENCY),
            ("a metric of several words", "NET_AMORTIZED_COST", "NetAmortizedCost", BILLING_CURRENCY),
            (
                "a metric the catalog holds beyond the published list",
                "PUBLIC_ON_DEMAND_COST",
                "PublicOnDemandCost",
                BILLING_CURRENCY,
            ),
            ("a usage quantity", "UsageQuantity", "UsageQuantity", MIXED_USAGE_UNIT),
            (
                "a normalized usage amount",
                "NORMALIZED_USAGE_AMOUNT",
                "NormalizedUsageAmount",
                MIXED_USAGE_UNIT,
            ),
            ("a name the catalog does not hold", "SomeOtherCost", "SomeOtherCost", BILLING_CURRENCY),
        ];
        for (case, requested, name, unit) in cases {
            let stated = reported_metric_name(requested);
            assert_eq!(
                stated, name,
                "case {case:?}: expected the figure stated under {name}, got {stated}"
            );
            let figure = reported_metric(requested);
            assert_eq!(
                (figure.amount.as_deref(), figure.unit.as_deref()),
                (Some(INCURRED_AMOUNT), Some(unit)),
                "case {case:?}: expected {INCURRED_AMOUNT} {unit}, got {figure:?}"
            );
        }
    }

    /// RULE: every metric the catalog holds is reported under a published name of its own,
    /// so no two metrics of one report collide and none is reported under an empty name.
    #[test]
    fn every_catalogued_metric_has_a_published_name_of_its_own() {
        let mut published: Vec<String> = METRIC_VALUES
            .iter()
            .map(|metric| reported_metric_name(metric))
            .collect();
        for (metric, name) in METRIC_VALUES.iter().zip(&published) {
            assert!(
                !name.is_empty() && name.chars().all(char::is_alphanumeric),
                "case {metric}: expected a published name of letters and digits, got {name:?}"
            );
        }
        let count = published.len();
        published.sort_unstable();
        published.dedup();
        assert_eq!(
            published.len(),
            count,
            "case \"the published names\": expected one per metric, got {published:?}"
        );
    }
}
