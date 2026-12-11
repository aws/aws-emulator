// SPDX-License-Identifier: CC0-1.0

//! The two CloudWatch reads a LATENCY-BREACH diagnosis blocks on, driven over the `awsQuery`
//! form wire — the wire a client built on an AWS SDK reaches this service through, and the one
//! a deployed estate's diagnosis therefore reads its alarm and its series on.
//!
//! RULES under test, each asserted over a SET of declarations and windows rather than over the
//! one estate a single diagnosis happens to deploy:
//!
//! * **An alarm is reported with the configuration it was declared with.** `DescribeAlarms`
//!   "retrieves the specified alarms" and reports each one's `Namespace`, `MetricName`,
//!   `ExtendedStatistic`, `Period`, `EvaluationPeriods`, `Threshold`, `ComparisonOperator`,
//!   `TreatMissingData`, `Unit` and `Dimensions` — so every member a declaration carries comes
//!   back as declared, a SUB-MINUTE `Period` and a percentile statistic included, with a
//!   `StateValue` that is one of the three values the enumeration publishes. The same stored
//!   configuration reads alike on the JSON wire, so the answer is the store's and not one
//!   protocol's.
//! * **The percentile a window reports is the percentile of the observations published INTO that
//!   window.** `GetMetricStatistics` "aggregates data points based on the length of the period
//!   that you specify" and `ExtendedStatistics` carries "the percentile statistics", so a window
//!   stands above a threshold exactly when its own distribution does — which is what makes a
//!   workload's reading, and not the clock, decide whether the alarmed series is breaching.
//!
//! Member and value sources:
//! `smithy_query(query="shape",shape="MetricAlarm,StateValue,StandardUnit",model_path="services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json")`
//! for the alarm's members, the three states and the units, and
//! `smithy_query(query="operation",operation="GetMetricStatistics,PutMetricData")` for the read
//! of a window and the publish that fills it. `TreatMissingData`: "The valid values are
//! `breaching`, `notBreaching`, `ignore`, and `missing`".

use serde_json::{json, Value};

use crate::harness::{build_router, elements, graded_window_stamp, ok, query_call};

/// The media type an `awsQuery` client sends its form body under, which is what names that
/// protocol for a request of this service.
const FORM: &str = "application/x-www-form-urlencoded";

/// The namespace and metric every alarm below is declared over and every window below is
/// published into.
const NAMESPACE: &str = "Quartz/Flint";
const METRIC: &str = "Time";

/// The dimension a published reading carries the component it was measured on under, so no row
/// below reads another row's series.
const COMPONENT_DIMENSION: &str = "Operation";

/// The unit every reading of a latency series carries.
const UNIT: &str = "Milliseconds";

/// The percentile the series is read at — the statistic a p90 latency alarm is defined over.
const PERCENTILE: &str = "p90";

/// The states `StateValue` enumerates.
const STATE_VALUES: [&str; 3] = ["OK", "ALARM", "INSUFFICIENT_DATA"];

/// The state a DECLARATION leaves an alarm in, and the reason it states: `PutMetricAlarm` "sets
/// the state of the new alarm to `INSUFFICIENT_DATA`" — the alarm has nothing to grade until a
/// datapoint of its metric exists — under the wording CloudWatch words that creation with.
const INITIAL_STATE: &str = "INSUFFICIENT_DATA";
const INITIAL_STATE_REASON: &str = "Unchecked: Initial alarm creation";

/// `secs` as the instant a raw query carries: "the time stamp must be in ISO 8601 UTC format"
/// (`GetMetricStatisticsInput$StartTime`).
fn iso(secs: f64) -> String {
    ::aws_smithy_types::DateTime::from_secs_f64(secs)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("an epoch second renders as an ISO 8601 instant")
}

/// The form fields of one call, as the harness takes them: the owned pairs borrowed in place.
fn borrowed(fields: &[(String, String)]) -> Vec<(&str, &str)> {
    fields
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect()
}

/// One alarm declaration: the configuration a row writes, and the text each member of it must be
/// reported with.
struct Declaration {
    case: &'static str,
    /// `MetricAlarm$ExtendedStatistic`: "Specify a value between p0.0 and p100."
    extended_statistic: &'static str,
    /// `MetricAlarm$Period`, in seconds — sub-minute for a high-resolution series.
    period: i32,
    /// `MetricAlarm$EvaluationPeriods`.
    evaluation_periods: i32,
    /// `MetricAlarm$Threshold` as the form body spells it, and as the XML answer renders it: a
    /// `double` leaves an `awsQuery` answer carrying a fractional part.
    threshold: &'static str,
    reported_threshold: &'static str,
    /// `MetricAlarm$ComparisonOperator`.
    comparison_operator: &'static str,
    /// `MetricAlarm$TreatMissingData`, one of the four values that member documents.
    treat_missing_data: &'static str,
    /// `MetricAlarm$Unit`, one of `StandardUnit`'s values.
    unit: &'static str,
    /// `MetricAlarm$Dimensions`, in the order the declaration wrote them.
    dimensions: &'static [(&'static str, &'static str)],
}

/// The declarations the first rule is asserted over. The rows differ along everything the rule
/// generalises over: the percentile (including each published bound of `ExtendedStatistic`), the
/// period (sub-minute, the minute, and a multiple of it), how many periods are evaluated, whether
/// the threshold is whole or fractional, which comparison operator decides a breach, which of the
/// four missing-data treatments is declared, which unit the series carries, and how many
/// dimensions the metric is identified by. The first row is the shape a deployed p90 latency
/// alarm is declared in.
const DECLARATIONS: &[Declaration] = &[
    Declaration {
        case: "a p90 latency alarm over a high-resolution series",
        extended_statistic: "p90",
        period: 30,
        evaluation_periods: 3,
        threshold: "15000",
        reported_threshold: "15000.0",
        comparison_operator: "GreaterThanThreshold",
        treat_missing_data: "notBreaching",
        unit: "Milliseconds",
        dimensions: &[("Camera_name", "ALL"), ("Operation", "FrameQuartzLag")],
    },
    Declaration {
        case: "a tail percentile at the shortest sub-minute period",
        extended_statistic: "p99.9",
        period: 10,
        evaluation_periods: 1,
        threshold: "0.5",
        reported_threshold: "0.5",
        comparison_operator: "GreaterThanOrEqualToThreshold",
        treat_missing_data: "breaching",
        unit: "Seconds",
        dimensions: &[("Operation", "ReportPerson")],
    },
    Declaration {
        case: "the median at the minute, with no dimension at all",
        extended_statistic: "p50",
        period: 60,
        evaluation_periods: 5,
        threshold: "250.75",
        reported_threshold: "250.75",
        comparison_operator: "LessThanThreshold",
        treat_missing_data: "missing",
        unit: "Count",
        dimensions: &[],
    },
    Declaration {
        case: "the lower published bound of the percentile member, over five minutes",
        extended_statistic: "p0.0",
        period: 300,
        evaluation_periods: 2,
        threshold: "1000000",
        reported_threshold: "1000000.0",
        comparison_operator: "LessThanOrEqualToThreshold",
        treat_missing_data: "ignore",
        unit: "None",
        dimensions: &[
            ("Camera_name", "ALL"),
            ("Operation", "HLSStartLag"),
            ("Stage", "prod"),
        ],
    },
    Declaration {
        case: "the upper published bound of the percentile member",
        extended_statistic: "p100",
        period: 30,
        evaluation_periods: 3,
        threshold: "0",
        reported_threshold: "0.0",
        comparison_operator: "GreaterThanThreshold",
        treat_missing_data: "notBreaching",
        unit: "Microseconds",
        dimensions: &[("Operation", "InternalPipelineTime")],
    },
];

#[tokio::test]
async fn a_declared_alarm_is_reported_with_every_member_of_its_declaration() {
    for row in DECLARATIONS {
        // A fresh emulator per row, so the alarm each read reports is the one this row declared.
        let router = build_router();
        let name = "service-latency-alarm";

        let mut written: Vec<(String, String)> = vec![
            ("AlarmName".to_string(), name.to_string()),
            ("Namespace".to_string(), NAMESPACE.to_string()),
            ("MetricName".to_string(), METRIC.to_string()),
            (
                "ExtendedStatistic".to_string(),
                row.extended_statistic.to_string(),
            ),
            ("Period".to_string(), row.period.to_string()),
            (
                "EvaluationPeriods".to_string(),
                row.evaluation_periods.to_string(),
            ),
            ("Threshold".to_string(), row.threshold.to_string()),
            (
                "ComparisonOperator".to_string(),
                row.comparison_operator.to_string(),
            ),
            (
                "TreatMissingData".to_string(),
                row.treat_missing_data.to_string(),
            ),
            ("Unit".to_string(), row.unit.to_string()),
        ];
        for (position, (dimension, value)) in row.dimensions.iter().enumerate() {
            let at = position + 1;
            written.push((
                format!("Dimensions.member.{at}.Name"),
                (*dimension).to_string(),
            ));
            written.push((
                format!("Dimensions.member.{at}.Value"),
                (*value).to_string(),
            ));
        }
        let (status, _content_type, body) = query_call(
            &router,
            FORM,
            &[],
            "PutMetricAlarm",
            &borrowed(&written),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the declaration to be accepted, got {status} / {body}",
            row.case
        );

        let (status, content_type, read) = query_call(
            &router,
            FORM,
            &[],
            "DescribeAlarms",
            &[("AlarmNames.member.1", name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the alarm read to be served, got {status} / {read}",
            row.case
        );
        assert!(
            content_type.starts_with("text/xml"),
            "case {:?}: expected the query answer in text/xml, got {content_type:?}",
            row.case
        );

        let period = row.period.to_string();
        let evaluation_periods = row.evaluation_periods.to_string();
        let expected: [(&str, &str); 9] = [
            ("Namespace", NAMESPACE),
            ("MetricName", METRIC),
            ("ExtendedStatistic", row.extended_statistic),
            ("Period", period.as_str()),
            ("EvaluationPeriods", evaluation_periods.as_str()),
            ("Threshold", row.reported_threshold),
            ("ComparisonOperator", row.comparison_operator),
            ("TreatMissingData", row.treat_missing_data),
            ("Unit", row.unit),
        ];
        for (member, wanted) in expected {
            let rendered = elements(&read, member);
            assert_eq!(
                rendered,
                vec![wanted.to_string()],
                "case {:?}: expected {member} to be reported as declared ({wanted:?}), got \
                 {rendered:?} in {read}",
                row.case
            );
        }

        let reported_dimensions = reported_dimensions(&read);
        let declared_dimensions: Vec<(String, String)> = row
            .dimensions
            .iter()
            .map(|(dimension, value)| ((*dimension).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            reported_dimensions, declared_dimensions,
            "case {:?}: expected the declared dimensions, got {reported_dimensions:?} in {read}",
            row.case
        );

        let state = elements(&read, "StateValue");
        assert!(
            state.len() == 1 && STATE_VALUES.contains(&state[0].as_str()),
            "case {:?}: expected one modelled StateValue, got {state:?} in {read}",
            row.case
        );
        // ...and the state a DECLARATION leaves behind is the one a new alarm is created in,
        // with the reason that creation states: a read taken before any datapoint exists
        // reports that there is nothing to grade rather than a verdict over no data.
        assert_eq!(
            state,
            vec![INITIAL_STATE.to_string()],
            "case {:?}: expected a newly declared alarm to report {INITIAL_STATE}, got \
             {state:?} in {read}",
            row.case
        );
        let reason = elements(&read, "StateReason");
        assert_eq!(
            reason,
            vec![INITIAL_STATE_REASON.to_string()],
            "case {:?}: expected the reason a newly declared alarm states, got {reason:?} in \
             {read}",
            row.case
        );

        // ...and the same stored configuration reads alike on this service's other wire: what the
        // diagnosis reads is the alarm the store holds, not a rendering one protocol invented.
        let described = ok(&router, "DescribeAlarms", &json!({"AlarmNames": [name]})).await;
        let alarm = described["MetricAlarms"][0].clone();
        let on_json: [(&str, Value); 6] = [
            ("ExtendedStatistic", json!(row.extended_statistic)),
            ("Period", json!(row.period)),
            ("EvaluationPeriods", json!(row.evaluation_periods)),
            (
                "Threshold",
                json!(row
                    .threshold
                    .parse::<f64>()
                    .expect("the row's threshold is a number")),
            ),
            ("TreatMissingData", json!(row.treat_missing_data)),
            ("Unit", json!(row.unit)),
        ];
        for (member, wanted) in on_json {
            assert_eq!(
                alarm.get(member),
                Some(&wanted),
                "case {:?}: expected the JSON wire to report {member} as {wanted}, got {:?} in \
                 {alarm}",
                row.case,
                alarm.get(member)
            );
        }
    }
}

/// The dimension pairs the first reported alarm of an XML answer carries, in document order.
///
/// Read off the `<Dimensions>` subtree alone, so the `<Name>`/`<Value>` pairs of a dimension set
/// are not confused with any other member of the answer.
fn reported_dimensions(body: &str) -> Vec<(String, String)> {
    let Some(opens) = body.find("<Dimensions>") else {
        return Vec::new();
    };
    let rest = &body[opens..];
    let subtree = rest
        .find("</Dimensions>")
        .map_or(rest, |closes| &rest[..closes]);
    elements(subtree, "Name")
        .into_iter()
        .zip(elements(subtree, "Value"))
        .collect()
}

/// One window of a published series: the observations a workload put into it, the threshold the
/// alarmed series is watched against, and whether the window's own percentile stands above it.
struct Window {
    case: &'static str,
    /// The component dimension this row's series is published under, so no row reads another's.
    component: &'static str,
    /// The readings published into the one window, in milliseconds.
    readings: &'static [f64],
    /// The threshold the window is held against.
    threshold: f64,
    /// Whether the window's own `p90` must stand ABOVE that threshold.
    breaching: bool,
    /// `MetricDatum$StorageResolution`: 1 for a high-resolution series, 60 for a regular one.
    storage_resolution: i32,
    /// The `Period`, in seconds, the window is read back at.
    period: i32,
}

/// The windows the second rule is asserted over. The rows differ along what the rule generalises
/// over: whether the readings are above or below the threshold, how the distribution is MIXED
/// (nine breaching readings against one healthy one, and the reverse — the case that tells a
/// percentile from a maximum), the storage resolution the series is published at, the period it
/// is read back at, and the magnitude of the threshold.
const WINDOWS: &[Window] = &[
    Window {
        case: "a degraded window of a high-resolution series at the alarm's own period",
        component: "FrameQuartzLag",
        readings: &[19_500.0, 19_100.0, 18_700.0, 19_900.0, 18_200.0, 19_400.0],
        threshold: 15_000.0,
        breaching: true,
        storage_resolution: 1,
        period: 30,
    },
    Window {
        case: "a healthy window of the same series at the same period",
        component: "FrameQuartzLagHealthy",
        readings: &[1_200.0, 1_450.0, 980.0, 1_310.0, 1_090.0, 1_500.0],
        threshold: 15_000.0,
        breaching: false,
        storage_resolution: 1,
        period: 30,
    },
    Window {
        case: "a window whose readings are nearly all breaching",
        component: "MostlyDegraded",
        readings: &[
            19_500.0, 19_100.0, 18_700.0, 19_900.0, 18_200.0, 19_400.0, 18_800.0, 19_200.0,
            19_700.0, 1_200.0,
        ],
        threshold: 15_000.0,
        breaching: true,
        storage_resolution: 1,
        period: 30,
    },
    Window {
        case: "a window holding ONE breaching reading among healthy ones",
        component: "MostlyHealthy",
        readings: &[
            1_200.0, 1_450.0, 980.0, 1_310.0, 1_090.0, 1_500.0, 1_020.0, 1_380.0, 1_240.0,
            19_500.0,
        ],
        threshold: 15_000.0,
        breaching: false,
        storage_resolution: 1,
        period: 30,
    },
    Window {
        case: "a degraded window of a regular-resolution series read at the minute",
        component: "HLSStartLag",
        readings: &[2_400.0, 2_900.0, 3_100.0, 2_750.0],
        threshold: 2_000.0,
        breaching: true,
        storage_resolution: 60,
        period: 60,
    },
    Window {
        case: "a window held against a FRACTIONAL threshold inside its own readings",
        component: "InternalPipelineTime",
        readings: &[0.25, 0.5, 0.75, 1.0],
        threshold: 0.9,
        breaching: true,
        storage_resolution: 60,
        period: 60,
    },
];

#[tokio::test]
async fn a_windows_percentile_is_the_percentile_of_the_readings_published_into_it() {
    for row in WINDOWS {
        let router = build_router();
        let period = f64::from(row.period);
        // The middle of the newest window that has already closed, so the window the row reads is
        // the one it published into whatever instant of a period this run started in.
        let stamp = graded_window_stamp(period);
        let window_start = (stamp / period).floor() * period;

        let mut published: Vec<(String, String)> =
            vec![("Namespace".to_string(), NAMESPACE.to_string())];
        for (position, reading) in row.readings.iter().enumerate() {
            let at = position + 1;
            published.extend([
                (
                    format!("MetricData.member.{at}.MetricName"),
                    METRIC.to_string(),
                ),
                (
                    format!("MetricData.member.{at}.Dimensions.member.1.Name"),
                    COMPONENT_DIMENSION.to_string(),
                ),
                (
                    format!("MetricData.member.{at}.Dimensions.member.1.Value"),
                    row.component.to_string(),
                ),
                (format!("MetricData.member.{at}.Timestamp"), iso(stamp)),
                (format!("MetricData.member.{at}.Value"), reading.to_string()),
                (format!("MetricData.member.{at}.Unit"), UNIT.to_string()),
                (
                    format!("MetricData.member.{at}.StorageResolution"),
                    row.storage_resolution.to_string(),
                ),
            ]);
        }
        let (status, _content_type, body) = query_call(
            &router,
            FORM,
            &[],
            "PutMetricData",
            &borrowed(&published),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the publish to be accepted, got {status} / {body}",
            row.case
        );

        let read = vec![
            ("Namespace".to_string(), NAMESPACE.to_string()),
            ("MetricName".to_string(), METRIC.to_string()),
            (
                "Dimensions.member.1.Name".to_string(),
                COMPONENT_DIMENSION.to_string(),
            ),
            (
                "Dimensions.member.1.Value".to_string(),
                row.component.to_string(),
            ),
            ("StartTime".to_string(), iso(window_start)),
            ("EndTime".to_string(), iso(window_start + period)),
            ("Period".to_string(), row.period.to_string()),
            ("Unit".to_string(), UNIT.to_string()),
            (
                "ExtendedStatistics.member.1".to_string(),
                PERCENTILE.to_string(),
            ),
        ];
        let (status, _content_type, answer) = query_call(
            &router,
            FORM,
            &[],
            "GetMetricStatistics",
            &borrowed(&read),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the series read to be served, got {status} / {answer}",
            row.case
        );

        let statistics = elements(&answer, "key");
        assert_eq!(
            statistics,
            vec![PERCENTILE.to_string()],
            "case {:?}: expected exactly the window the readings were published into, reported \
             under {PERCENTILE:?}, got {statistics:?} in {answer}",
            row.case
        );
        let rendered = elements(&answer, "value");
        let reported: Vec<f64> = rendered
            .iter()
            .filter_map(|value| value.parse::<f64>().ok())
            .collect();
        assert_eq!(
            reported.len(),
            1,
            "case {:?}: expected one percentile value, got {rendered:?} in {answer}",
            row.case
        );
        let percentile = reported[0];
        assert_eq!(
            percentile > row.threshold,
            row.breaching,
            "case {:?}: expected the window's {PERCENTILE} to stand {} the threshold {}, got \
             {percentile} over the readings {:?}",
            row.case,
            if row.breaching { "above" } else { "under" },
            row.threshold,
            row.readings
        );
        // ...and the reported percentile is one of the readings' own span: a percentile is a
        // point of the published distribution, never a number outside it.
        let lowest = row
            .readings
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min);
        let highest = row
            .readings
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(
            percentile >= lowest && percentile <= highest,
            "case {:?}: expected the {PERCENTILE} to lie inside the readings' span \
             [{lowest}, {highest}], got {percentile}",
            row.case
        );
    }
}
