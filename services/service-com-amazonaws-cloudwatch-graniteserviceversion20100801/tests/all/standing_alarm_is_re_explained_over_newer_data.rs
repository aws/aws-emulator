// SPDX-License-Identifier: CC0-1.0

//! WHAT a metric alarm REPORTS while it goes on standing in one state and its series goes on
//! being published into, end to end over the wire.
//!
//! ONE rule, asserted over a table: **an alarm's explanation is the record of its LATEST
//! evaluation — an evaluation that grades a datapoint newer than the one the standing record was
//! computed over writes its own `StateReason` and `StateReasonData` and stamps
//! `StateUpdatedTimestamp`, whether or not the state it computed differs from the one the alarm
//! already reports, while `StateTransitionedTimestamp` and the alarm's history move only for a
//! state that really CHANGED.**
//!
//! Sources. `StateReason` is "an explanation for the alarm state, in text format" and
//! `StateReasonData` "an explanation for the alarm state, in JSON format"
//! (`smithy_query(query="doc",shape="MetricAlarm",member="StateReasonData")`) — an explanation of
//! the state names what it rests on, which is the datapoints the evaluation graded. The two state
//! instants beside them say which of them the re-assertion moves:
//! `StateUpdatedTimestamp` is "the time stamp of the last update to the value of either the
//! `StateValue` or `EvaluationState` parameters"
//! (`smithy_query(query="doc",shape="MetricAlarm",member="StateUpdatedTimestamp")`), while
//! `StateTransitionedTimestamp` is "the date and time that the alarm's `StateValue` most recently
//! changed" (`smithy_query(query="doc",shape="MetricAlarm",member="StateTransitionedTimestamp")`)
//! — so an update that re-asserts a state stamps the first and leaves the second. A state a
//! caller forced is temporary for the same reason: "metric alarms returns to their actual state
//! quickly, often within seconds"
//! (`smithy_query(query="operation",operation="SetAlarmState")`), and what takes it back is such
//! an evaluation too — a reading of a period the alarm has not graded yet, `Period` being "the
//! length, in seconds, used each time the metric specified in `MetricName` is evaluated"
//! (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="Period")`) — so the record the
//! reclaim leaves names a datapoint the reading before the force did not.
//!
//! The rows differ along what the rule generalises over: the side of the threshold the series
//! sits on (so the standing state is `OK` for one row and `ALARM` for another) and whether a
//! caller FORCED the alarm into the other state before the evaluation took it back — the recorded
//! scenario being a forced `ALARM` over a below-threshold series. The other direction of the same
//! rule is its own test below: a series nothing publishes into any more leaves the record exactly
//! where the last evaluation that graded a datapoint left it.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    build_router, described_alarm, document_instant_secs, ok, AlarmKind, LOOK_INTERVAL,
};

/// The namespace every alarm in this suite watches.
const NAMESPACE: &str = "Custom/StandingAlarm";

/// The metric every alarm in this suite watches.
const METRIC: &str = "errors";

/// The threshold every alarm here compares its series against.
const THRESHOLD: f64 = 50.0;

/// The period every alarm here is evaluated on: the shortest the model documents ("Valid values
/// are 10, 20, 30, and any multiple of 60", `PutMetricAlarmInput$Period`), so the window the
/// evaluation grades — and therefore the datapoint its explanation cites — advances inside one
/// test run.
const PERIOD: i32 = 10;

/// The `StorageResolution` every datapoint here is published at: "setting this to 1 specifies
/// this metric as a high-resolution metric, so that CloudWatch stores the metric with sub-minute
/// resolution down to one second"
/// (`smithy_query(query="doc",shape="MetricDatum",member="StorageResolution")`) — the granularity
/// a sub-minute period can grade.
const HIGH_RESOLUTION: i32 = 1;

/// How long a phase of this suite waits for the condition it polls for: room enough for several
/// of the alarm's own periods on a loaded host, since every wait here is for a CONDITION rather
/// than for an interval.
const PHASE_BUDGET: Duration = Duration::from_secs(45);

/// One row of the table: the state the alarm stands in, and what put it there.
#[derive(Debug, Clone, Copy)]
struct Row {
    /// The case this row is reported as.
    case: &'static str,
    /// The value its series is published with, which decides the side of the threshold it sits
    /// on.
    value: f64,
    /// The state the alarm's own evaluation computes over that series.
    standing: &'static str,
    /// The state a caller FORCES before the evaluation takes the alarm back, for a row that
    /// drives the documented testing path; `None` for a row whose state only its evaluation
    /// ever wrote.
    forced: Option<&'static str>,
}

/// The rows, differing along the side of the threshold the series sits on and whether a caller
/// forced the other state first.
const ROWS: &[Row] = &[
    Row {
        case: "a standing OK over a series under the threshold",
        value: 6.0,
        standing: "OK",
        forced: None,
    },
    Row {
        case: "a standing ALARM over a series over the threshold",
        value: 90.0,
        standing: "ALARM",
        forced: None,
    },
    Row {
        // The recorded scenario: the forced ALARM the evaluation takes back to OK, after which
        // what the alarm reports is that evaluation's own reading of the series.
        case: "an OK a caller forced to ALARM first",
        value: 6.0,
        standing: "OK",
        forced: Some("ALARM"),
    },
    Row {
        case: "an ALARM a caller forced to OK first",
        value: 90.0,
        standing: "ALARM",
        forced: Some("OK"),
    },
];

/// The alarm of one row: a static threshold over a series of its own, with the missing-data arm
/// that maintains the state when nothing can be graded ("ignore — the current alarm state is
/// maintained", `MetricAlarm$TreatMissingData`), so nothing but a graded datapoint ever moves it.
fn alarm_request(name: &str) -> Value {
    json!({
        "AlarmName": name,
        "Namespace": NAMESPACE,
        "MetricName": METRIC,
        "Dimensions": [{"Name": "Row", "Value": name}],
        "Statistic": "Maximum",
        "Period": PERIOD,
        "EvaluationPeriods": 1,
        "DatapointsToAlarm": 1,
        "Threshold": THRESHOLD,
        "ComparisonOperator": "GreaterThanThreshold",
        "TreatMissingData": "ignore",
        "ActionsEnabled": false,
    })
}

/// The name of the alarm the row at `index` drives: its own, so every row watches a series of
/// its own and the whole table is driven through one emulator.
fn alarm_name(index: usize) -> String {
    format!("standing-row-{index}")
}

/// Publish one datapoint of the series `name` watches, stamped by the service at the instant the
/// publish arrives ("if you do not specify a time stamp, CloudWatch uses the time that
/// `PutMetricData` was called", `MetricDatum$Timestamp`).
async fn publish(router: &MultiServiceRouter, name: &str, value: f64) {
    ok(
        router,
        "PutMetricData",
        &json!({
            "Namespace": NAMESPACE,
            "MetricData": [{
                "MetricName": METRIC,
                "Dimensions": [{"Name": "Row", "Value": name}],
                "Value": value,
                "StorageResolution": HIGH_RESOLUTION,
            }],
        }),
    )
    .await;
}

/// What one alarm reports about its state: the record, and the two instants beside it.
#[derive(Debug, Clone, PartialEq)]
struct Reported {
    /// `MetricAlarm$StateValue`.
    state: String,
    /// `MetricAlarm$StateReason`.
    reason: String,
    /// `MetricAlarm$StateReasonData`, as the text the member carries.
    reason_data: String,
    /// `MetricAlarm$StateUpdatedTimestamp`, in epoch seconds.
    updated: f64,
    /// `MetricAlarm$StateTransitionedTimestamp`, in epoch seconds.
    transitioned: f64,
}

impl Reported {
    /// The instant the newest datapoint this record rests on was aggregated at, as the decision
    /// record names it ("`evaluatedDatapoints`", the datapoints the verdict rests on); `None` for
    /// a record that names none, such as the one a caller's force leaves behind.
    fn newest_graded_instant(&self) -> Option<f64> {
        let record = serde_json::from_str::<Value>(&self.reason_data).ok()?;
        let datapoints = record.get("evaluatedDatapoints")?.as_array()?.clone();
        datapoints
            .iter()
            .filter_map(|datapoint| datapoint.get("timestamp").and_then(Value::as_str))
            .filter_map(document_instant_secs)
            .fold(None, |newest: Option<f64>, at| {
                Some(newest.map_or(at, |newest| newest.max(at)))
            })
    }
}

/// What `DescribeAlarms` reports for the metric alarm `name`.
async fn reported(router: &MultiServiceRouter, name: &str) -> Reported {
    let alarm = described_alarm(router, AlarmKind::Metric, name)
        .await
        .unwrap_or_else(|| panic!("{name} is a stored metric alarm"));
    let text = |member: &str| {
        alarm
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let stamp = |member: &str| alarm.get(member).and_then(Value::as_f64).unwrap_or_default();
    Reported {
        state: text("StateValue"),
        reason: text("StateReason"),
        reason_data: text("StateReasonData"),
        updated: stamp("StateUpdatedTimestamp"),
        transitioned: stamp("StateTransitionedTimestamp"),
    }
}

/// How many `StateUpdate` items the history of `name` holds: what a transition records, and a
/// re-assertion of a standing state does not.
async fn state_updates(router: &MultiServiceRouter, name: &str) -> usize {
    let body = ok(
        router,
        "DescribeAlarmHistory",
        &json!({"AlarmName": name, "HistoryItemType": "StateUpdate"}),
    )
    .await;
    body.get("AlarmHistoryItems")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}

/// Force `name` into `state`, with text no evaluation would ever write.
async fn force(router: &MultiServiceRouter, name: &str, state: &str) {
    ok(
        router,
        "SetAlarmState",
        &json!({
            "AlarmName": name,
            "StateValue": state,
            "StateReason": forced_reason(name),
        }),
    )
    .await;
}

/// The caller's own explanation for the force on `name`.
fn forced_reason(name: &str) -> String {
    format!("forced by this suite on {name}")
}

/// Publish one datapoint for every row and look again until `settled` holds for each of them, or
/// the phase budget runs out — the wait is for the CONDITION the rows are driven towards, and the
/// publishing is what drives them.
///
/// Returns what each row reported when its condition held.
async fn until<F>(
    router: &MultiServiceRouter,
    names: &[String],
    values: &[f64],
    what: &str,
    settled: F,
) -> Vec<Reported>
where
    F: Fn(usize, &Reported) -> bool,
{
    let deadline = Instant::now() + PHASE_BUDGET;
    let mut held: Vec<Option<Reported>> = vec![None; names.len()];
    loop {
        for (index, name) in names.iter().enumerate() {
            if held[index].is_some() {
                continue;
            }
            publish(router, name, values[index]).await;
            let now = reported(router, name).await;
            if settled(index, &now) {
                held[index] = Some(now);
            }
        }
        if held.iter().all(Option::is_some) {
            return held.into_iter().flatten().collect();
        }
        let outstanding: Vec<&String> = names
            .iter()
            .enumerate()
            .filter(|(index, _)| held[*index].is_none())
            .map(|(_, name)| name)
            .collect();
        assert!(
            Instant::now() < deadline,
            "waiting for {what}: {outstanding:?} never got there"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

#[tokio::test]
async fn a_standing_state_is_explained_again_over_every_newer_datapoint() {
    let router = build_router();
    let names: Vec<String> = (0..ROWS.len()).map(alarm_name).collect();
    let values: Vec<f64> = ROWS.iter().map(|row| row.value).collect();
    for name in &names {
        ok(&router, "PutMetricAlarm", &alarm_request(name)).await;
    }

    // Every row reaches the state its own series decides, explained by the evaluation that
    // graded it.
    until(&router, &names, &values, "the evaluated state", |index, now| {
        now.state == ROWS[index].standing
    })
    .await;

    // The rows that drive the documented testing path are forced into the other state, which
    // every read inside the forced span reports, and the evaluation then takes them back.
    let mut before_the_force: Vec<Option<Reported>> = vec![None; names.len()];
    for (index, row) in ROWS.iter().enumerate() {
        let Some(state) = row.forced else {
            continue;
        };
        let case = row.case;
        before_the_force[index] = Some(reported(&router, &names[index]).await);
        force(&router, &names[index], state).await;
        let forced = reported(&router, &names[index]).await;
        assert_eq!(
            (forced.state.as_str(), forced.reason.as_str()),
            (state, forced_reason(&names[index]).as_str()),
            "case {case:?}: the caller reading straight after the force must see the state and \
             the reason it forced, got {forced:?}"
        );
    }
    let baseline = until(
        &router,
        &names,
        &values,
        "the state the evaluation computes, reclaimed where it was forced away",
        |index, now| now.state == ROWS[index].standing && now.reason != forced_reason(&names[index]),
    )
    .await;

    // What takes a forced state back is an evaluation, and an evaluation is a reading of
    // something the alarm has not read yet: the record the reclaim leaves names a datapoint of a
    // window graded since the force, so a client can tell the reclaim from the reading the alarm
    // reported before it.
    for (index, row) in ROWS.iter().enumerate() {
        let Some(before) = before_the_force[index].as_ref() else {
            continue;
        };
        let case = row.case;
        let reclaimed = &baseline[index];
        let (graded_before, graded_after) =
            (before.newest_graded_instant(), reclaimed.newest_graded_instant());
        assert!(
            graded_after > graded_before,
            "case {case:?}: the evaluation that took the forced state back must name a datapoint \
             newer than the {graded_before:?} the alarm reported before the force, got \
             {graded_after:?} ({reclaimed:?})"
        );
        assert_ne!(
            reclaimed.reason, before.reason,
            "case {case:?}: the reclaim must be a reading of its own rather than the one the \
             alarm reported before the force, got {reclaimed:?}"
        );
    }

    let mut updates = Vec::with_capacity(names.len());
    for name in &names {
        updates.push(state_updates(&router, name).await);
    }

    // Nothing else is driven: the series goes on being published into, and every row's next
    // evaluation that grades a newer datapoint explains the state it is already in again.
    let refreshed = until(
        &router,
        &names,
        &values,
        "a newer evaluation's own explanation of the standing state",
        |index, now| {
            now.reason != baseline[index].reason && now.updated > baseline[index].updated
        },
    )
    .await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let before = &baseline[index];
        let after = &refreshed[index];
        assert_eq!(
            after.state, before.state,
            "case {case:?}: the alarm must still report {}, got {after:?}",
            before.state
        );
        // The record is the newer evaluation's: it cites a datapoint the standing one did not.
        let (graded_before, graded_after) =
            (before.newest_graded_instant(), after.newest_graded_instant());
        assert!(
            graded_after > graded_before,
            "case {case:?}: the record must name a datapoint newer than {graded_before:?}, got \
             {graded_after:?} ({after:?})"
        );
        assert_ne!(
            after.reason_data, before.reason_data,
            "case {case:?}: the decision record must be the newer evaluation's, got \
             {after:?}"
        );
        // The state did not CHANGE, so the instant that tracks changes, and the history of them,
        // stand exactly where the last real transition left them.
        assert_eq!(
            after.transitioned, before.transitioned,
            "case {case:?}: StateTransitionedTimestamp must stay at {}, got {after:?}",
            before.transitioned
        );
        let items = state_updates(&router, &names[index]).await;
        assert_eq!(
            items, updates[index],
            "case {case:?}: a re-assertion of the standing state records no StateUpdate item, \
             got {items} after {}",
            updates[index]
        );
    }
}

/// How long a quiet series is watched for, in seconds: a whole period of the alarm, so the
/// window the evaluation grades has moved on while nothing was published and every evaluation the
/// clock owed meanwhile has been taken.
const QUIET_WATCH_SECS: u64 = 10;

/// How long the record of a quiet alarm must have stood unchanged before the watch below starts:
/// longer than the span this store owes one alarm's next evaluation, so a record read twice the
/// same way across it is one no pending evaluation is still about to rewrite.
const QUIESCED_FOR: Duration = Duration::from_millis(1_500);

#[tokio::test]
async fn a_series_nothing_publishes_into_leaves_the_record_where_it_stands() {
    // The other direction of the same rule: what a re-assertion rewrites the record over is NEW
    // data, so an alarm nothing has been published for goes on reporting the explanation of the
    // evaluation that last graded a datapoint of its series — for every row, whichever side of
    // the threshold it settled on.
    let router = build_router();
    let names: Vec<String> = (0..ROWS.len())
        .map(|index| format!("quiet-{}", alarm_name(index)))
        .collect();
    let values: Vec<f64> = ROWS.iter().map(|row| row.value).collect();
    for name in &names {
        ok(&router, "PutMetricAlarm", &alarm_request(name)).await;
    }
    until(&router, &names, &values, "the evaluated state", |index, now| {
        now.state == ROWS[index].standing
    })
    .await;

    // Nothing is published from here. The last datapoints to arrive are still owed the
    // evaluation that reads them, so the record each row settles on is the one that has stood
    // unchanged across longer than that evaluation's own span.
    let deadline = Instant::now() + PHASE_BUDGET;
    let mut quiesced: Vec<Option<Reported>> = vec![None; names.len()];
    loop {
        let mut held = Vec::with_capacity(names.len());
        for name in &names {
            held.push(reported(&router, name).await);
        }
        tokio::time::sleep(QUIESCED_FOR).await;
        for (index, name) in names.iter().enumerate() {
            let now = reported(&router, name).await;
            if now == held[index] {
                quiesced[index] = Some(now);
            }
        }
        if quiesced.iter().all(Option::is_some) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "waiting for every quiet alarm's record to stop moving: {quiesced:?}"
        );
    }
    let quiesced: Vec<Reported> = quiesced.into_iter().flatten().collect();

    // From here the record is what every later caller gets, however often the alarm is evaluated
    // meanwhile.
    let until_instant = Instant::now() + Duration::from_secs(QUIET_WATCH_SECS);
    while Instant::now() < until_instant {
        for (index, name) in names.iter().enumerate() {
            let case = ROWS[index].case;
            let now = reported(&router, name).await;
            assert_eq!(
                now, quiesced[index],
                "case {case:?}: with nothing published since, the alarm must go on reporting the \
                 record of the evaluation that graded its series, got {now:?}"
            );
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}
