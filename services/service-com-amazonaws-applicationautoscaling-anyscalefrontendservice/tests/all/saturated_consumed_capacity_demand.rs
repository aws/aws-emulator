// SPDX-License-Identifier: CC0-1.0

//! What a target-tracking policy on a PROVISIONED THROUGHPUT resolves when the load has
//! reached the capacity the resource is provisioned for, end to end over the wire.
//!
//! The rule under test: **for a target-tracking policy whose predefined metric COUNTS the
//! capacity units consumed over the alarm's period, the load one period stands for is the
//! load the resource was ASKED for over it — the units it consumed PLUS the requests its
//! current provisioning turned down in the same period, which the owning service publishes
//! beside the consumption — so the capacity the policy resolves is
//! `ceil((consumed + refused) / (TargetValue% * period))`, clamped into the registered
//! `MinCapacity`/`MaxCapacity` window.**
//!
//! Why the served half alone is not the load: a resource serves no more than the capacity it
//! is provisioned for, so once the load reaches that ceiling its consumption series reports
//! the ceiling itself — `TargetValue%` of it being the very threshold the alarm fires on. A
//! loop reading that half alone could therefore never ask for more than the current capacity
//! divided by the target, and a saturated resource would creep up by that one factor per
//! evaluation instead of reaching the capacity its load implies: "Application Auto Scaling
//! […] scales the capacity to keep the metric at, or close to, the specified target value",
//! and "will not scale capacity to values that are outside of the minimum and maximum range"
//! of the registered target (Application Auto Scaling User Guide, target tracking scaling
//! policies).
//!
//! The refusals are the owning service's own series —
//! "`ReadThrottleEvents` — requests to DynamoDB that exceed the provisioned read capacity
//! units for a table or a global secondary index", and the write mirror of it (Amazon
//! CloudWatch metrics for DynamoDB) — dimensioned exactly as the consumption beside them.
//! That a refused request really is counted there, one event per request the ceiling turned
//! down, is pinned in the DynamoDB crate by
//! `tests/all/throttle_and_conditional_write_metric_agreement.rs`; what this suite reaches is
//! what the control loop makes of the two series together.
//!
//! The rows differ along what the rule generalises over: which half of the provisioned
//! throughput is tracked (and so which refusal series the load is read from), the target
//! value, how much of the load was served and how much refused, whether the capacity the two
//! together ask for lands inside the registered window or past its ceiling, and whether the
//! quotient falls between two units. Two rows are negative controls: a window nothing was
//! refused in resolves exactly what the consumption alone asks for, and refusals of the OTHER
//! half of the throughput are no part of this half's load.
//!
//! Only the load is not published over the wire: `PutMetricData` refuses an `AWS/` namespace,
//! so both series are seeded the way the service that owns them writes them
//! ([`crate::emulator::Emulator::seed_metric_data`]). Everything else — the table, the
//! target, the policy, the alarm state, the provisioned capacity and the activity — is a
//! request.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::emulator::{alarm_kind, Emulator};

/// The namespace a `dynamodb:table:*CapacityUnits` target is registered in.
const NAMESPACE: &str = "dynamodb";

/// The namespace the two series a provisioned DynamoDB table's load is read from live in.
const METRIC_NAMESPACE: &str = "AWS/DynamoDB";

/// The alarm period of a consumed-units predefined metric, in seconds: the window the load is
/// summed over.
const PERIOD: f64 = 60.0;

/// How many closed period windows a row seeds its series into.
///
/// The scale-out alarm of a consumed-units metric grades two periods, and a row seeds more
/// than that so the clock crossing a window boundary between the seeding and the fold leaves
/// the graded range carrying the same load.
const SEEDED_WINDOWS: i64 = 6;

/// How long a poll that waits for a clock keeps looking, and how long it sleeps between
/// looks. Generous: both the alarm clock and the scaling clock wake up several times inside
/// this window, and nothing in the emulator sleeps for either.
const CLOCK_WAIT: Duration = Duration::from_secs(10);
/// See [`CLOCK_WAIT`].
const CLOCK_POLL: Duration = Duration::from_millis(100);

/// Which half of a table's provisioned throughput a row tracks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Half {
    Read,
    Write,
}

impl Half {
    /// The `ScalableDimension` this half is scaled on.
    fn dimension(self) -> &'static str {
        match self {
            Self::Read => "dynamodb:table:ReadCapacityUnits",
            Self::Write => "dynamodb:table:WriteCapacityUnits",
        }
    }

    /// The `PredefinedMetricType` a policy on this half tracks.
    fn metric_type(self) -> &'static str {
        match self {
            Self::Read => "DynamoDBReadCapacityUtilization",
            Self::Write => "DynamoDBWriteCapacityUtilization",
        }
    }

    /// The series that counts the units this half CONSUMED.
    fn consumed_metric(self) -> &'static str {
        match self {
            Self::Read => "ConsumedReadCapacityUnits",
            Self::Write => "ConsumedWriteCapacityUnits",
        }
    }

    /// The `ProvisionedThroughput` member that reports this half's capacity.
    fn throughput_member(self) -> &'static str {
        match self {
            Self::Read => "ReadCapacityUnits",
            Self::Write => "WriteCapacityUnits",
        }
    }

    /// The other half, whose capacity a movement of this one must leave alone.
    fn other(self) -> Self {
        match self {
            Self::Read => Self::Write,
            Self::Write => Self::Read,
        }
    }

    /// The noun a scaling activity's text names this half's capacity by.
    fn noun(self) -> &'static str {
        match self {
            Self::Read => "read capacity units",
            Self::Write => "write capacity units",
        }
    }
}

/// The series that counts the requests a provisioning turned down for `half`.
///
/// The two names AWS publishes, rather than ones read back out of the emulator: "The number of
/// read requests to DynamoDB that exceed the provisioned read capacity units for a table"
/// (`ReadThrottleEvents`) and its write mirror (Amazon CloudWatch metrics for DynamoDB).
fn refused_metric(half: Half) -> &'static str {
    match half {
        Half::Read => "ReadThrottleEvents",
        Half::Write => "WriteThrottleEvents",
    }
}

/// One execution to pin: the capacity the table starts at, the window it is registered with,
/// the policy's target value, what each graded window of the tracked half carries — the units
/// served and the requests refused — what the OTHER half had refused in the same window, and
/// the capacity the movement must land on.
struct Row {
    case: &'static str,
    half: Half,
    starting: i64,
    min: i64,
    max: i64,
    target_value: f64,
    /// The `Sum` of the consumed-units series in each graded window.
    consumed: f64,
    /// The `Sum` of the refusal series of the TRACKED half in each graded window.
    refused: f64,
    /// The `Sum` of the refusal series of the other half, which is no part of this load.
    other_refused: f64,
    capacity: i64,
}

/// The rows.
const ROWS: &[Row] = &[
    // The negative control: nothing was refused, so the load is what was served and the
    // capacity is the one the consumption alone asks for — 300 / (0.5 * 60) = 10.
    Row {
        case: "a load the provisioning served in full",
        half: Half::Read,
        starting: 2,
        min: 1,
        max: 50,
        target_value: 50.0,
        consumed: 300.0,
        refused: 0.0,
        other_refused: 0.0,
        capacity: 10,
    },
    // The other half's refusals are the other half's load: a write the provisioning turned
    // down says nothing about the read capacity, so the same read load resolves the same
    // capacity beside a flood of them.
    Row {
        case: "refusals of the other half of the throughput",
        half: Half::Read,
        starting: 2,
        min: 1,
        max: 50,
        target_value: 50.0,
        consumed: 300.0,
        refused: 0.0,
        other_refused: 6_000.0,
        capacity: 10,
    },
    // A table at one read unit serving a minute of its rate while 48 reads were refused: the
    // load asked for is 108 units, and 108 / (0.4 * 60) = 4.5, taken up.
    Row {
        case: "a throttled read inside the registered window",
        half: Half::Read,
        starting: 1,
        min: 1,
        max: 50,
        target_value: 40.0,
        consumed: 60.0,
        refused: 48.0,
        other_refused: 0.0,
        capacity: 5,
    },
    // A quotient a fraction of a unit past a whole one is taken up, refusals and all:
    // (280 + 31) / 30 = 10.37.
    Row {
        case: "a load that lands between two units",
        half: Half::Read,
        starting: 2,
        min: 1,
        max: 50,
        target_value: 50.0,
        consumed: 280.0,
        refused: 31.0,
        other_refused: 0.0,
        capacity: 11,
    },
    // The saturated table: one provisioned unit serves a minute of its rate and everything
    // else is refused, so (60 + 900) / 24 = 40 units are asked for and the registered ceiling
    // pins the movement at 10.
    Row {
        case: "a saturated read pinned at the registered ceiling",
        half: Half::Read,
        starting: 1,
        min: 1,
        max: 10,
        target_value: 40.0,
        consumed: 60.0,
        refused: 900.0,
        other_refused: 0.0,
        capacity: 10,
    },
    // The same rule on the write half, read from the write refusal series:
    // (126 + 294) / (0.7 * 60) = 10.
    Row {
        case: "a throttled write inside the registered window",
        half: Half::Write,
        starting: 2,
        min: 1,
        max: 50,
        target_value: 70.0,
        consumed: 126.0,
        refused: 294.0,
        other_refused: 0.0,
        capacity: 10,
    },
    // And the write half saturated: (126 + 4000) / 42 = 98.2 units, pinned at the ceiling.
    Row {
        case: "a saturated write pinned at the registered ceiling",
        half: Half::Write,
        starting: 2,
        min: 1,
        max: 12,
        target_value: 70.0,
        consumed: 126.0,
        refused: 4_000.0,
        other_refused: 0.0,
        capacity: 12,
    },
];

/// The middle of the `index`-th most recent period window that has already CLOSED.
///
/// A metric is aggregated into periods anchored at multiples of the period and an alarm grades
/// the periods that are complete, so a datapoint meant to decide an alarm now is stamped in a
/// closed window rather than in the one the clock is still in.
fn graded_window_stamp(index: i64) -> f64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64();
    ((now / PERIOD).floor() - index as f64) * PERIOD + PERIOD / 2.0
}

/// Seed one series of `table` into every window a row's alarms grade.
fn seed(emulator: &Emulator, table: &str, metric: &str, value: f64) {
    if value <= 0.0 {
        return;
    }
    for index in 1..=SEEDED_WINDOWS {
        emulator.seed_metric_data(
            METRIC_NAMESPACE,
            metric,
            &[("TableName", table)],
            graded_window_stamp(index),
            &[value],
        );
    }
}

/// The three identity members of the scalable target a row registers.
fn target_of(row: &Row, table: &str) -> Value {
    json!({
        "ServiceNamespace": NAMESPACE,
        "ResourceId": format!("table/{table}"),
        "ScalableDimension": row.half.dimension(),
    })
}

/// The provisioned capacity of one half of `table`'s throughput, read where a client reads it.
async fn provisioned(emulator: &Emulator, table: &str, half: Half, case: &str) -> i64 {
    let (status, body) = emulator
        .call_dynamodb("DescribeTable", json!({"TableName": table}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeTable to answer 200, got {status} {body:?}"
    );
    body["Table"]["ProvisionedThroughput"][half.throughput_member()]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: expected a provisioned throughput, got {body:?}"))
}

/// Wait for that capacity to reach `expected`, answering what it last read.
async fn await_provisioned(
    emulator: &Emulator,
    table: &str,
    half: Half,
    expected: i64,
    case: &str,
) -> i64 {
    let deadline = Instant::now() + CLOCK_WAIT;
    let mut last = provisioned(emulator, table, half, case).await;
    while last != expected && Instant::now() < deadline {
        tokio::time::sleep(CLOCK_POLL).await;
        last = provisioned(emulator, table, half, case).await;
    }
    last
}

/// Wait for the alarm of `kind` to be evaluated into `ALARM`, answering its `AlarmName`.
///
/// The poll is the TEST waiting for CloudWatch's own alarm clock to grade the seeded series.
async fn await_alarm(emulator: &Emulator, kind: &str, case: &str) -> String {
    let deadline = Instant::now() + CLOCK_WAIT;
    loop {
        let alarms = emulator.target_tracking_alarms().await;
        let breaching = alarms
            .iter()
            .find(|alarm| alarm_kind(alarm) == kind && alarm["StateValue"].as_str() == Some("ALARM"));
        if let Some(alarm) = breaching {
            return alarm["AlarmName"].as_str().unwrap_or_default().to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the {kind} alarm to be evaluated into ALARM, got {alarms:?}"
        );
        tokio::time::sleep(CLOCK_POLL).await;
    }
}

/// The scaling activities recorded for one target, newest first.
async fn activities(emulator: &Emulator, target: &Value, case: &str) -> Vec<Value> {
    let (status, body) = emulator
        .call("DescribeScalingActivities", target.clone())
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeScalingActivities to answer 200, got {status} {body:?}"
    );
    body["ScalingActivities"].as_array().cloned().unwrap_or_default()
}

/// Register the target a row describes and put its target-tracking policy, with both cooldowns
/// at zero so no row waits for a previous activity.
async fn given_policy(emulator: &Emulator, row: &Row, target: &Value, policy_name: &str) {
    let case = row.case;
    let mut registration = target.clone();
    registration["MinCapacity"] = json!(row.min);
    registration["MaxCapacity"] = json!(row.max);
    let (status, body) = emulator.call("RegisterScalableTarget", registration).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected RegisterScalableTarget to answer 200, got {status} {body:?}"
    );

    let mut request = target.clone();
    request["PolicyName"] = json!(policy_name);
    request["PolicyType"] = json!("TargetTrackingScaling");
    request["TargetTrackingScalingPolicyConfiguration"] = json!({
        "TargetValue": row.target_value,
        "ScaleOutCooldown": 0,
        "ScaleInCooldown": 0,
        "PredefinedMetricSpecification": {"PredefinedMetricType": row.half.metric_type()},
    });
    let (status, body) = emulator.call("PutScalingPolicy", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutScalingPolicy to answer 200, got {status} {body:?}"
    );
}

/// The registered window the target reports right now.
async fn registered_window(emulator: &Emulator, target: &Value, case: &str) -> (i64, i64) {
    let (status, body) = emulator
        .call(
            "DescribeScalableTargets",
            json!({
                "ServiceNamespace": target["ServiceNamespace"],
                "ResourceIds": [target["ResourceId"]],
                "ScalableDimension": target["ScalableDimension"],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeScalableTargets to answer 200, got {status} {body:?}"
    );
    let reported = &body["ScalableTargets"][0];
    (
        reported["MinCapacity"].as_i64().unwrap_or_default(),
        reported["MaxCapacity"].as_i64().unwrap_or_default(),
    )
}

#[tokio::test]
async fn the_capacity_resolved_covers_the_load_the_provisioning_refused() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::empty();
        let table = "saturated";
        emulator
            .create_provisioned_table(table, row.starting, row.starting)
            .await;
        let target = target_of(row, table);
        given_policy(&emulator, row, &target, "tracker").await;

        seed(&emulator, table, row.half.consumed_metric(), row.consumed);
        seed(&emulator, table, refused_metric(row.half), row.refused);
        seed(
            &emulator,
            table,
            refused_metric(row.half.other()),
            row.other_refused,
        );

        let alarm_name = await_alarm(&emulator, "AlarmHigh", case).await;
        let moved = await_provisioned(&emulator, table, row.half, row.capacity, case).await;
        assert_eq!(
            moved, row.capacity,
            "case {case:?}: expected the provisioned {} to reach {}, got {moved}",
            row.half.noun(),
            row.capacity
        );

        // The movement is of the half the policy tracks: the other half of the throughput is
        // left exactly where it was.
        let untouched = provisioned(&emulator, table, row.half.other(), case).await;
        assert_eq!(
            untouched,
            row.starting,
            "case {case:?}: expected the {} to stay at {}, got {untouched}",
            row.half.other().noun(),
            row.starting
        );

        // The clamp reads the registered window; it does not move it.
        let window = registered_window(&emulator, &target, case).await;
        assert_eq!(
            window,
            (row.min, row.max),
            "case {case:?}: expected the registered window to stay at {:?}, got {window:?}",
            (row.min, row.max)
        );

        // And the movement is reported as the activity that names the capacity it set.
        let listed = activities(&emulator, &target, case).await;
        let newest = listed
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected a scaling activity, got {listed:?}"));
        let expected_description =
            format!("Setting {} to {}.", row.half.noun(), row.capacity);
        assert_eq!(
            newest["Description"],
            json!(expected_description),
            "case {case:?}: expected Description {expected_description:?}, got {newest:?}"
        );
        let expected_cause =
            format!("monitor alarm {alarm_name} in state ALARM triggered policy tracker");
        assert_eq!(
            newest["Cause"],
            json!(expected_cause),
            "case {case:?}: expected Cause {expected_cause:?}, got {newest:?}"
        );
    }
}

#[tokio::test]
async fn a_period_that_served_nothing_at_all_is_the_load_it_refused() {
    // The limit of the same rule: a provisioning that admitted NOTHING in the period publishes
    // no consumption for it at all, so the load that period stands for is the refusals alone —
    // 240 requests the ceiling turned down at a 40% target ask for 240 / 24 = 10 units. The
    // alarm is driven by hand here because a period with no consumed datapoint is one no
    // consumption threshold could be breached over, and what is under test is the capacity the
    // loop resolves rather than what put the alarm in ALARM.
    let case = "a period whose load was refused in full";
    let row = Row {
        case,
        half: Half::Read,
        starting: 1,
        min: 1,
        max: 50,
        target_value: 40.0,
        consumed: 0.0,
        refused: 240.0,
        other_refused: 0.0,
        capacity: 10,
    };
    let emulator = Emulator::empty();
    let table = "refused";
    emulator.create_provisioned_table(table, row.starting, row.starting).await;
    let target = target_of(&row, table);
    given_policy(&emulator, &row, &target, "tracker").await;

    seed(&emulator, table, refused_metric(row.half), row.refused);

    let alarms = emulator.target_tracking_alarms().await;
    let high = alarms
        .iter()
        .find(|alarm| alarm_kind(alarm) == "AlarmHigh")
        .unwrap_or_else(|| panic!("case {case:?}: expected an AlarmHigh alarm, got {alarms:?}"));
    let alarm_name = high["AlarmName"].as_str().unwrap_or_default().to_string();
    emulator.set_alarm_state(&alarm_name, "ALARM").await;

    let moved = await_provisioned(&emulator, table, row.half, row.capacity, case).await;
    assert_eq!(
        moved, row.capacity,
        "case {case:?}: expected the provisioned {} to reach {}, got {moved}",
        row.half.noun(),
        row.capacity
    );
    let listed = activities(&emulator, &target, case).await;
    let newest = listed
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected a scaling activity, got {listed:?}"));
    let expected_description = format!("Setting {} to {}.", row.half.noun(), row.capacity);
    assert_eq!(
        newest["Description"],
        json!(expected_description),
        "case {case:?}: expected Description {expected_description:?}, got {newest:?}"
    );
}
